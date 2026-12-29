//! The look of the app and the parts of the main window drawn in it: the top bar, the song
//! list, the Program panel and the media strip.
//!
//! The look is of a piece of equipment: near-black surfaces in steps with almost no lines, a
//! lighter grey for "on" and "chosen", and one colour, orange, kept only for what is on screen
//! right now.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Rect, Sense, Stroke, StrokeKind,
    TextureId, pos2, vec2,
};
use sp_engine::{Command, Layer, Show, SlideRef};

use crate::editor::EditDraft;
use crate::file_window::{self, Look, Place};
use crate::home::{HomeState, ThumbOf, matches_filter};
use crate::i18n::{t, tf, tk, tn, ts};
use crate::icons::{self, Icon};
use crate::kit;
use crate::quick_help::Hint;
use crate::small_window::{BETWEEN_KEYS, CLEAR_ALL, LAYER_KEY, OVER_TABS, RIGHT_INSET};
pub use crate::song_search::listed_songs;
use crate::timers::Timer;

// A dark, quiet window built like a piece of equipment: greys in steps, each thing that sits on
// another a step lighter than it, and one colour, orange, kept for what is on screen.

/// The window behind the panels.
pub const BG: Color32 = Color32::from_rgb(0x0c, 0x0c, 0x0c);
/// The three columns, and bars.
pub const PANEL: Color32 = Color32::from_rgb(0x19, 0x19, 0x19);
/// A region set into a panel: the dock under the slides, the objects shelf in Edit.
#[allow(dead_code)] // Used as each page of the new design lands.
pub const SHELF: Color32 = Color32::from_rgb(0x15, 0x15, 0x15);
/// Things that sit on a panel: cards, rows that are chosen, fields.
pub const CARD: Color32 = Color32::from_rgb(0x23, 0x23, 0x23);
/// A row or cell under the pointer: lighter than what it lies on, never darker.
pub const HOVER: Color32 = Color32::from_rgb(0x2b, 0x2b, 0x2b);
/// The rare line between two areas.
pub const LINE: Color32 = Color32::from_rgb(0x33, 0x33, 0x33);
pub const TEXT: Color32 = Color32::from_rgb(0xf3, 0xf3, 0xef);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0xb9, 0xb9, 0xb2);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x8f, 0x8f, 0x88);
/// Chosen, in focus: outlines, lines and marks in light grey (and, faded, a lighter row).
pub const ACCENT: Color32 = Color32::from_rgb(0xb9, 0xb9, 0xb2);
/// Switched on or chosen: the fill of a chosen tab or button. A lighter grey, never white.
pub const SELECTED: Color32 = Color32::from_rgb(0x50, 0x50, 0x50);
/// On screen right now; and, for a moment, the row of an item just dropped into the playlist
/// (see [`drop_flash`]). Used for nothing else.
pub const TALLY: Color32 = Color32::from_rgb(0xff, 0x4a, 0x1a);
/// Take care; the tags that show an action's key.
pub const CARE: Color32 = Color32::from_rgb(0xff, 0xc4, 0x00);
/// The output is on and ready.
pub const READY: Color32 = Color32::from_rgb(0x2f, 0xd3, 0x6b);
/// The corner of rows, small buttons and fields.
pub const RADIUS: f32 = 7.0;
/// The corner of keys, cards and sheets.
pub const RADIUS_CARD: f32 = 11.0;
/// The corner of the three columns.
pub const RADIUS_PANEL: f32 = 18.0;
/// The room between the three columns, and between them and the window's edges.
pub const GAP: f32 = 10.0;
/// How wide the left and the right column are; the middle takes the rest.
pub const LEFT_WIDTH: f32 = 244.0;
pub const RIGHT_WIDTH: f32 = 360.0;
/// How tall the bar along the top of the window is.
pub const TOP_BAR: f32 = 52.0;
/// A button: its fill, and lighter under the pointer. Buttons are flat, with no outline (the
/// edge is the fill's own colour, kept so that nothing changes size where one was drawn).
pub const BUTTON: Color32 = Color32::from_rgb(0x30, 0x30, 0x30);
pub const BUTTON_HOVER: Color32 = Color32::from_rgb(0x3b, 0x3b, 0x3b);
pub const BUTTON_EDGE: Color32 = BUTTON;
const BUTTON_EDGE_HOVER: Color32 = BUTTON_HOVER;
/// The edge under a raised key (the layer keys and Clear All).
pub const KEY_EDGE: Color32 = Color32::from_rgb(0x05, 0x05, 0x05);
/// A layer key while its layer shows: the orange mixed 22% into a button's grey, and under it
/// the orange mixed 30% into the edge.
pub const KEY_LIT: Color32 = Color32::from_rgb(0x5e, 0x36, 0x2b);
pub const KEY_LIT_EDGE: Color32 = Color32::from_rgb(0x50, 0x1a, 0x0b);
/// The edge under Clear All while anything shows: the orange, 40% darker.
pub const CLEAR_ALL_EDGE: Color32 = Color32::from_rgb(0x99, 0x2c, 0x10);
/// Small words on the preview block's black.
pub const SCREEN_DIM: Color32 = Color32::from_rgb(0xa3, 0xa3, 0x9c);

/// A layer key's word and the size it is set in, for `room`. It is never cut and never ends
/// in "...": too wide, it is set smaller, in half points down to its least; where the
/// language's usual word is too long even then, its short form stands in, and shrinks the same
/// way (at the least if it must). The least is 10 points in a right column narrower than the
/// usual one, which is never narrower than these words need ([`right_least`]); in a column of
/// the usual width (`usual_width`) it is the 8.5 it always was, so nothing changes there (a
/// long word that is whole at 8.5 stays whole).
fn layer_name(ui: &egui::Ui, key: &'static str, english: &'static str, room: f32, usual_width: bool) -> (String, f32) {
    let (set_at, least) = layer_name_sizes(ui, usual_width);
    let fits = |words: &str| {
        let wide_at = |size: f32| spaced(ui, words, fixed_bold(size), TEXT, 0.6).size().x;
        kit::fitting_size(wide_at, set_at, least, room)
    };
    let usual = t(key, english).to_uppercase();
    if let Some(size) = fits(&usual) {
        return (usual, size);
    }
    let short = ts(key, english).to_uppercase();
    let size = fits(&short).unwrap_or(least);
    (short, size)
}

/// The size a layer key's name is usually set at, and the least: as large on the screen in a
/// window drawn smaller as they are at 100% (`small_window::key_text`).
fn layer_name_sizes(ui: &egui::Ui, usual_width: bool) -> (f32, f32) {
    let set = |size: f32| crate::small_window::key_text(ui.ctx(), size);
    (set(LAYER_NAME), set(if usual_width { LAYER_NAME_LEAST_USUAL } else { LAYER_NAME_LEAST }))
}

/// How Clear All is drawn, by how lit it is (1 while anything shows): its face and the edge it
/// stands on fade together between the orange and a plain key's grey, so the edge that shows
/// under a press is grey whenever the key is grey, and neither changes under the pointer.
fn clear_all_look(amount: f32) -> kit::Key {
    kit::Key::layer().coloured(kit::mixed(TALLY, BUTTON, amount), kit::mixed(CLEAR_ALL_EDGE, KEY_EDGE, amount))
}

/// Paints a button's block, as every button is drawn: its fill, lighter under the pointer (or
/// while it is on), and its outline.
pub fn paint_button(painter: &egui::Painter, rect: Rect, lit: bool) {
    painter.rect_filled(rect, RADIUS, if lit { BUTTON_HOVER } else { BUTTON });
    let edge = if lit { BUTTON_EDGE_HOVER } else { BUTTON_EDGE };
    painter.rect_stroke(rect, RADIUS, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
}

/// One of the window's three columns.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Left,
    Middle,
    Right,
}

/// The room a column keeps clear around itself: the side columns on both sides (so the middle,
/// which takes what is left, needs none), and all three at the foot of the window.
pub fn column_margin(column: Column) -> egui::Margin {
    let gap = GAP as i8;
    match column {
        Column::Left | Column::Right => egui::Margin { left: gap, right: gap, top: 0, bottom: gap },
        Column::Middle => egui::Margin { left: 0, right: 0, top: 0, bottom: gap },
    }
}

/// The frame of one of the three columns: a panel with round corners, standing clear of the
/// others and of the window's edges. Give it the inner margin its contents want.
pub fn column_frame(column: Column) -> Frame {
    Frame::new().fill(PANEL).corner_radius(RADIUS_PANEL as u8).outer_margin(column_margin(column))
}

/// How much of the window a side column takes: itself and the room on both sides of it.
pub fn column_outer(width: f32) -> f32 {
    width + 2.0 * GAP
}

/// The panel inside what a column's frame took up (`outer`, the frame's rectangle).
pub fn column_panel(outer: Rect, column: Column) -> Rect {
    outer - column_margin(column)
}

/// Rounds a panel's corners after its contents are drawn: whatever they painted into the four
/// corners (a bar's fill, a list's row) is painted over in the window's colour. The toolkit
/// cuts drawing off only at straight edges, so this is how a panel of several parts keeps
/// round corners.
pub fn round_corners(ui: &egui::Ui, panel: Rect) {
    // An outline outside the round shape, kept to the panel's own rectangle: only the corners.
    // 8 wide covers the whole of a corner of 18 (the corner's point is 7.5 from the curve).
    ui.painter().with_clip_rect(panel).rect_stroke(panel, RADIUS_PANEL, Stroke::new(8.0, BG), StrokeKind::Outside);
}

/// One line of words in a face with room added between its letters, as the small capital
/// labels and the numbers in the fixed-width face are set.
pub fn spaced(ui: &egui::Ui, text: &str, font: FontId, ink: Color32, spacing: f32) -> Arc<egui::Galley> {
    spaced_in(ui.ctx(), text, font, ink, spacing)
}

/// [`spaced`] with only the context, to measure a line before there is a place to draw it.
fn spaced_in(ctx: &egui::Context, text: &str, font: FontId, ink: Color32, spacing: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    let format = egui::TextFormat { font_id: font, color: ink, extra_letter_spacing: spacing, ..Default::default() };
    job.append(text, 0.0, format);
    ctx.fonts_mut(|fonts| fonts.layout_job(job))
}

/// [`spaced`] on one line at most `room` wide: words that are wider are cut short with "…"
/// after the last letter that fits, never in the middle of one, and the galley says so
/// (`elided`), so the whole of them can be shown on hover.
pub fn spaced_within(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    ink: Color32,
    spacing: f32,
    room: f32,
) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    let format = egui::TextFormat { font_id: font, color: ink, extra_letter_spacing: spacing, ..Default::default() };
    job.append(text, 0.0, format);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    ui.ctx().fonts_mut(|fonts| fonts.layout_job(job))
}

/// The words of a place with a fixed room (a layer key, a bar's one line): the language's usual
/// words when they fit in `room`, otherwise their short form (`key.short` in the table), so
/// nothing shrinks and nothing ends in "...". `capitals` sets them in capitals, as the small
/// labels are.
pub fn within(
    ui: &egui::Ui,
    key: &'static str,
    english: &'static str,
    font: FontId,
    spacing: f32,
    room: f32,
    capitals: bool,
) -> String {
    let set = |words: &str| if capitals { words.to_uppercase() } else { words.to_owned() };
    let usual = set(t(key, english));
    if spaced(ui, &usual, font, TEXT, spacing).size().x <= room {
        return usual;
    }
    set(ts(key, english))
}

/// How wide the widest of `wordings` is in `font`: for a place that must keep one width
/// whatever it says (Show and Hide, On and Off) in whichever language is set.
pub fn widest(ui: &egui::Ui, wordings: &[&str], font: &FontId) -> f32 {
    wordings
        .iter()
        .map(|words| ui.painter().layout_no_wrap((*words).to_owned(), font.clone(), TEXT).size().x)
        .fold(0.0, f32::max)
}

/// Paints one line set with [`spaced`], anchored at `at`. Returns where it was drawn.
pub fn paint_spaced(
    ui: &egui::Ui,
    at: egui::Pos2,
    anchor: Align2,
    text: &str,
    font: FontId,
    ink: Color32,
    spacing: f32,
) -> Rect {
    let galley = spaced(ui, text, font, ink, spacing);
    let rect = anchor.anchor_size(at, galley.size());
    ui.painter().galley(rect.min, galley, ink);
    rect
}

/// A small round light with a halo round it while it is lit, as the layer keys and the
/// Audience and Stage keys carry. Unlit it is a dark dot.
pub fn paint_light(painter: &egui::Painter, centre: egui::Pos2, lit: Option<Color32>) {
    match lit {
        Some(colour) => {
            painter.circle_filled(centre, 6.5, colour.gamma_multiply(0.24));
            painter.circle_filled(centre, 3.5, colour);
        }
        None => {
            painter.circle_filled(centre, 3.5, KEY_EDGE);
        }
    }
}

/// The faint inner edge of every chosen control (a pill, a key, a flat or menu button that is
/// on): white at 14%, as the design has it.
pub const ON_EDGE: Color32 = Color32::from_rgba_premultiplied(36, 36, 36, 36);

/// The pill of a segmented switch or of a row of tabs: the chosen one is the lighter grey
/// with a faint inner edge, the others are only their words. In a slider (`raised`) the chosen
/// one is a raised cap.
fn paint_pill(painter: &egui::Painter, cell: Rect, on: bool, raised: bool) {
    if on && raised {
        crate::kit::cap(painter, cell);
    } else if on {
        let round = cell.height() / 2.0;
        painter.rect_filled(cell, round, SELECTED);
        painter.rect_stroke(cell, round, Stroke::new(1.0, ON_EDGE), StrokeKind::Inside);
    }
}

/// How a segmented switch is set: its face, the room between its letters, the room either side
/// of each word, how tall a pill is, the room round the pills, and the track's colour. With an
/// `edge` it is a slider: the track has that hairline round it, and the one in use is a raised
/// cap.
pub struct SwitchLook {
    pub font: FontId,
    pub spacing: f32,
    pub pad: f32,
    pub height: f32,
    pub inset: f32,
    pub track: Color32,
    pub idle: Color32,
    pub edge: Option<Color32>,
}

impl SwitchLook {
    /// The slider between the views, in the bar along the top: 32 points tall, as every piece
    /// of the bar.
    pub fn views() -> SwitchLook {
        SwitchLook {
            font: medium(12.5),
            spacing: 0.0,
            pad: 15.0,
            height: 26.0,
            inset: 3.0,
            track: PANEL,
            idle: TEXT_DIM,
            edge: Some(LINE),
        }
    }

    /// The face of the chosen side: ordinary words are set heavier there; a switch in the
    /// fixed-width face keeps its one cut.
    fn chosen_font(&self) -> FontId {
        match &self.font.family {
            FontFamily::Proportional => semibold(self.font.size),
            FontFamily::Name(name) if name.as_ref() == MEDIUM => semibold(self.font.size),
            _ => self.font.clone(),
        }
    }

    /// The small slider in the preview block's head, in capitals: the top bar's slider, 24
    /// points tall.
    pub fn small_capitals() -> SwitchLook {
        SwitchLook {
            font: fixed_semibold(10.0),
            spacing: 0.7,
            pad: 9.0,
            height: 20.0,
            inset: 2.0,
            track: Color32::from_rgb(0x11, 0x11, 0x11),
            idle: SCREEN_DIM,
            edge: Some(Color32::from_rgba_premultiplied(23, 23, 23, 23)),
        }
    }
}

/// The least height of anything that can be clicked: a smaller thing drawn keeps its size and
/// takes clicks from this much room.
pub const LEAST_CLICK: f32 = 26.0;

/// A segmented switch: a dark, fully round track with a pill for each choice, each as wide as
/// its words, the chosen one the lighter grey. Its top left corner goes at `min`. `hints` are
/// the tooltips, one for each choice (or none at all). Returns the room it took and the choice
/// clicked.
pub fn pill_switch(
    ui: &egui::Ui,
    salt: &str,
    min: egui::Pos2,
    labels: &[&str],
    hints: &[&str],
    chosen: Option<usize>,
    look: &SwitchLook,
) -> (Rect, Option<usize>) {
    let height = look.height + 2.0 * look.inset;
    // Laid out twice (once to measure, once to draw); the toolkit keeps each line it has set.
    let track = Rect::from_min_size(min, vec2(pill_switch_width(ui, labels, look), height));
    ui.painter().rect_filled(track, height / 2.0, look.track);
    if let Some(edge) = look.edge {
        ui.painter().rect_stroke(track, height / 2.0, Stroke::new(1.0, edge), StrokeKind::Inside);
    }
    let reach = ((LEAST_CLICK - look.height) / 2.0).max(0.0);
    let mut clicked = None;
    let mut x = track.min.x + look.inset;
    for (index, label) in labels.iter().enumerate() {
        let cell =
            Rect::from_min_size(pos2(x, track.min.y + look.inset), vec2(pill_width(ui, label, look), look.height));
        x += cell.width() + PILL_BETWEEN;
        let mut response =
            ui.interact(cell.expand2(vec2(0.0, reach)), ui.scope_id().with((salt, index)), Sense::click());
        let on = chosen == Some(index);
        paint_pill(ui.painter(), cell, on, look.edge.is_some());
        let ink = if on || response.hovered() { TEXT } else { look.idle };
        let font = if on { look.chosen_font() } else { look.font.clone() };
        paint_spaced(ui, cell.center(), Align2::CENTER_CENTER, label, font, ink, look.spacing);
        if let Some(hint) = hints.get(index) {
            response = response.hint(*hint);
        }
        if response.clicked() {
            clicked = Some(index);
        }
    }
    (track, clicked)
}

/// The room between two pills of a segmented switch.
const PILL_BETWEEN: f32 = 2.0;

/// How wide one choice of a segmented switch is: its words and the padding either side. The
/// words are measured in the chosen side's heavier cut too, and the wider kept, so a choice is
/// as wide chosen as not and nothing moves when it is chosen.
fn pill_width(ui: &egui::Ui, label: &str, look: &SwitchLook) -> f32 {
    let wide = |font: FontId| spaced(ui, label, font, look.idle, look.spacing).size().x;
    wide(look.font.clone()).max(wide(look.chosen_font())) + 2.0 * look.pad
}

/// How wide a segmented switch with these choices is, as [`pill_switch`] draws it, to place it
/// before it is drawn.
pub fn pill_switch_width(ui: &egui::Ui, labels: &[&str], look: &SwitchLook) -> f32 {
    labels.iter().map(|label| pill_width(ui, label, look)).sum::<f32>()
        + PILL_BETWEEN * labels.len().saturating_sub(1) as f32
        + 2.0 * look.inset
}

/// A small segmented switch of icons, as the Bible page's Keypad | Lists: a dark, fully round
/// track with a pill 26 × 18 for each icon, the chosen one the lighter grey. Its top left
/// corner goes at `min`. Returns the room it took and the choice clicked.
pub fn icon_switch(
    ui: &egui::Ui,
    salt: &str,
    min: egui::Pos2,
    icons: &[Icon],
    hints: &[&str],
    chosen: Option<usize>,
) -> (Rect, Option<usize>) {
    const CELL: egui::Vec2 = vec2(26.0, 18.0);
    const INSET: f32 = 3.0;
    const BETWEEN: f32 = 2.0;
    let count = icons.len() as f32;
    let track = Rect::from_min_size(
        min,
        vec2(2.0 * INSET + CELL.x * count + BETWEEN * (count - 1.0).max(0.0), CELL.y + 2.0 * INSET),
    );
    ui.painter().rect_filled(track, track.height() / 2.0, CARD);
    let reach = ((LEAST_CLICK - CELL.y) / 2.0).max(0.0);
    let mut clicked = None;
    for (index, icon) in icons.iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(track.min.x + INSET + (CELL.x + BETWEEN) * index as f32, track.min.y + INSET),
            CELL,
        );
        let mut response =
            ui.interact(cell.expand2(vec2(0.0, reach)), ui.scope_id().with((salt, index)), Sense::click());
        let on = chosen == Some(index);
        paint_pill(ui.painter(), cell, on, false);
        let ink = if on || response.hovered() { TEXT } else { TEXT_DIM };
        icons::paint(ui.painter(), *icon, Rect::from_center_size(cell.center(), egui::Vec2::splat(12.0)), ink);
        if let Some(hint) = hints.get(index) {
            response = response.hint(*hint);
        }
        if response.clicked() {
            clicked = Some(index);
        }
    }
    (track, clicked)
}

/// Where each pill of a [`pill_switch`] with its top left corner at `min` stands.
pub fn pill_cells(ui: &egui::Ui, min: egui::Pos2, labels: &[&str], look: &SwitchLook) -> Vec<Rect> {
    let mut x = min.x + look.inset;
    labels
        .iter()
        .map(|label| {
            let wide = spaced(ui, label, look.font.clone(), look.idle, look.spacing).size().x + 2.0 * look.pad;
            let cell = Rect::from_min_size(pos2(x, min.y + look.inset), vec2(wide, look.height));
            x += wide + 2.0;
            cell
        })
        .collect()
}

/// How tall a block of tabs made by [`tab_switch`] is.
pub fn tab_switch_height(tabs: &Tabs) -> f32 {
    let rows = tabs.labels.len().div_ceil(TABS_IN_A_ROW).max(1) as f32;
    6.0 + rows * tabs.tall + (rows - 1.0) * 2.0
}

/// The tabs of a [`tab_switch`]: their names, their tooltips (one each, or none at all), and
/// for each the colour of the small dot after its name while its thing is active.
#[derive(Clone, Copy)]
pub struct Tabs<'a> {
    pub labels: &'a [&'a str],
    pub hints: &'a [&'a str],
    pub dots: &'a [Option<Color32>],
    /// A key's tag for each tab, while the modifier is held (none otherwise).
    pub tags: &'a [String],
    /// The tabs that cannot be chosen now (none, when empty): drawn faint, and not clickable.
    pub off: &'a [bool],
    /// How tall a tab is drawn (it takes clicks from at least [`LEAST_CLICK`]), and the size
    /// of its words.
    pub tall: f32,
    pub size: f32,
}

impl<'a> Tabs<'a> {
    /// Tabs of the usual size with nothing but their names.
    pub fn plain(labels: &'a [&'a str]) -> Tabs<'a> {
        Tabs { labels, hints: &[], dots: &[], tags: &[], off: &[], tall: 26.9, size: 12.5 }
    }
}

/// How many tabs stand in one row; more go on to a second row and share it evenly.
const TABS_IN_A_ROW: usize = 4;

/// Tabs as one block of pills `width` wide with its top left corner at `min`: four to a row,
/// the tabs of each row sharing its width evenly, the open one the lighter grey. `dots` gives
/// a tab a small dot after its name while its thing is active (in that colour). Returns the
/// room it took and the tab clicked.
pub fn tab_switch(
    ui: &egui::Ui,
    salt: &str,
    min: egui::Pos2,
    width: f32,
    tabs: &Tabs,
    chosen: Option<usize>,
) -> (Rect, Option<usize>) {
    let Tabs { labels, hints, dots, tags, off, tall, size } = *tabs;
    const BETWEEN: f32 = 2.0;
    const INSET: f32 = 3.0;
    let block = Rect::from_min_size(min, vec2(width, tab_switch_height(tabs)));
    // One row is fully round; two rows are a block with a rounder corner than a card's.
    let round = if labels.len() > TABS_IN_A_ROW { 14.0 } else { block.height() / 2.0 };
    ui.painter().rect_filled(block, round, CARD);
    let font = FontId::proportional(size);
    let reach = ((LEAST_CLICK - tall) / 2.0).clamp(0.0, INSET);
    let mut clicked = None;
    for (row, names) in labels.chunks(TABS_IN_A_ROW).enumerate() {
        // The tabs of a row share its width evenly, except that a tab whose words need more
        // than its share takes it from the tabs that have room to spare (no width comes from
        // English: Temporizadores is wider than Timers).
        let room = width - 2.0 * INSET - BETWEEN * (names.len() - 1) as f32;
        let widths = shared_widths(
            room,
            &names.iter().map(|label| widest(ui, &[*label], &font) + 2.0 * TAB_PAD).collect::<Vec<f32>>(),
        );
        let mut across = block.min.x + INSET;
        for (place, label) in names.iter().enumerate() {
            let index = row * TABS_IN_A_ROW + place;
            let corner = pos2(across, block.min.y + INSET + (tall + BETWEEN) * row as f32);
            across += widths[place] + BETWEEN;
            let cell = Rect::from_min_size(corner, vec2(widths[place], tall));
            let is_off = off.get(index).copied().unwrap_or(false);
            let sense = if is_off { Sense::hover() } else { Sense::click() };
            let mut response = ui.interact(cell.expand2(vec2(0.0, reach)), ui.scope_id().with((salt, index)), sense);
            let on = chosen == Some(index);
            paint_pill(ui.painter(), cell, on, false);
            let ink = match (is_off, on || response.hovered()) {
                (true, _) => TEXT_FAINT,
                (false, true) => TEXT,
                (false, false) => TEXT_DIM,
            };
            // With a key's tag, the name and the tag stand together in the middle.
            let tag_wide = tags.get(index).map_or(0.0, |tag| crate::keys::tag_width(ui.painter(), tag) + 5.0);
            let centre = cell.center() - vec2(tag_wide / 2.0, 0.0);
            let words = ui.painter().text(centre, Align2::CENTER_CENTER, *label, font.clone(), ink);
            if let Some(Some(colour)) = dots.get(index) {
                ui.painter().circle_filled(pos2(words.max.x + 6.5, cell.center().y), 2.5, *colour);
            }
            if let Some(tag) = tags.get(index) {
                crate::keys::tag(ui.painter(), words.max.x + tag_wide, cell.center().y, tag);
            }
            if let Some(hint) = hints.get(index) {
                response = response.hint(*hint);
            }
            if response.clicked() {
                clicked = Some(index);
            }
        }
    }
    (block, clicked)
}

/// The room either side of a tab's words.
const TAB_PAD: f32 = 8.0;

/// How a row of `needs.len()` tabs shares `room`: evenly, unless a tab needs more than its even
/// share, which it then takes from the tabs with room to spare, in proportion to what they have
/// spare. When the words need more than the whole row, each gets its need, scaled to fit.
pub fn shared_widths(room: f32, needs: &[f32]) -> Vec<f32> {
    let count = needs.len().max(1) as f32;
    let even = room / count;
    let short: f32 = needs.iter().map(|need| (need - even).max(0.0)).sum();
    let spare: f32 = needs.iter().map(|need| (even - need).max(0.0)).sum();
    if short <= 0.0 {
        return needs.iter().map(|_| even).collect();
    }
    if short > spare {
        let total: f32 = needs.iter().sum();
        return needs.iter().map(|need| room * need / total).collect();
    }
    needs.iter().map(|need| if *need > even { *need } else { even - (even - need) * short / spare }).collect()
}

/// Whether a control that changes what the screens show was pressed by the pointer alone: by a
/// click, never by Return or Space on it while it has the keyboard (Tab gives a key that), since
/// during a service those go on to the next slide, and a press meant for the show must not clear
/// or blank the screens, show a message or a prop, run a macro or start the announcements. The
/// app's own keys still work as before: a number that picks the card, a key of Settings › Keys,
/// Return in a text box. (The toolkit counts a screen reader's Click with Return and Space, so
/// that is not taken either.) Every key that clears a layer, Clear All, the Audience and Stage
/// keys, a card's Show, Hide and Run and the announcements' Play are read through this.
pub fn clicked_by_pointer(response: &egui::Response) -> bool {
    response.clicked_by(egui::PointerButton::Primary)
}

/// How a flat button is drawn: plain (the button grey), on (the lighter grey of a choice that
/// is on, with a faint inner edge), the one main action of its place (the ink, with dark
/// words), or amber, which marks what is new (the key that brings an update in): amber mixed
/// 26% into the button grey, with an inner edge of amber at 55%, and the usual words.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Flat {
    Plain,
    On,
    Main,
    Amber,
}

/// `over` mixed into `under`, `part` of the way.
fn mixed(over: Color32, under: Color32, part: f32) -> Color32 {
    let mix = |over: u8, under: u8| (f32::from(over) * part + f32::from(under) * (1.0 - part)).round() as u8;
    Color32::from_rgb(mix(over.r(), under.r()), mix(over.g(), under.g()), mix(over.b(), under.b()))
}

/// The foot of `area` fading into `ground`, the colour it stands on, over the last `height` of
/// it: what is cut off there reads as "more below", as there are no scroll bars.
pub fn fade_below(painter: &egui::Painter, area: Rect, height: f32, ground: Color32) {
    let band = Rect::from_min_max(pos2(area.min.x, area.max.y - height), area.max);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(band.left_top(), Color32::TRANSPARENT);
    mesh.colored_vertex(band.right_top(), Color32::TRANSPARENT);
    mesh.colored_vertex(band.left_bottom(), ground);
    mesh.colored_vertex(band.right_bottom(), ground);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// The dimmed window, the soft shadow and the panel of a sheet shown over a window (the list
/// of keys, What's new, Install NDI): `sheet` is where the panel stands in the window `screen`.
pub fn paint_sheet(painter: &egui::Painter, screen: Rect, sheet: Rect) {
    painter.rect_filled(screen, 0.0, Color32::from_black_alpha(153));
    painter.rect_filled(sheet.translate(vec2(0.0, 30.0)).expand(30.0), 48.0, Color32::from_black_alpha(40));
    painter.rect_filled(sheet, 18.0, Color32::from_rgb(0x1f, 0x1f, 0x1f));
    painter.rect_stroke(sheet, 18.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
}

/// Paints a flat button's block in `rect` with corners of `corner`, lighter under the pointer.
pub fn paint_flat(painter: &egui::Painter, rect: Rect, corner: f32, look: Flat, hovered: bool) {
    match look {
        Flat::Plain => {
            painter.rect_filled(rect, corner, if hovered { BUTTON_HOVER } else { BUTTON });
        }
        Flat::On => {
            painter.rect_filled(rect, corner, SELECTED);
            painter.rect_stroke(rect, corner, Stroke::new(1.0, ON_EDGE), StrokeKind::Inside);
        }
        Flat::Main => {
            painter.rect_filled(rect, corner, if hovered { Color32::WHITE } else { TEXT });
        }
        Flat::Amber => {
            painter.rect_filled(rect, corner, mixed(CARE, BUTTON, if hovered { 0.34 } else { 0.26 }));
            painter.rect_stroke(rect, corner, Stroke::new(1.0, CARE.gamma_multiply(0.55)), StrokeKind::Inside);
        }
    }
}

/// How wide a flat button with words is: the longest of the wordings it can show, with `pad`
/// either side, so it keeps one width whatever it says (Show and Hide, Start and Stop).
pub fn flat_button_width(ui: &egui::Ui, wordings: &[&str], font: &FontId, pad: f32) -> f32 {
    let widest = wordings
        .iter()
        .map(|words| ui.painter().layout_no_wrap((*words).to_owned(), font.clone(), TEXT).size().x)
        .fold(0.0, f32::max);
    widest + 2.0 * pad
}

/// A flat button with words in the middle of `rect`. One that is not `enabled` is drawn faint
/// and takes no clicks. One less tall than [`LEAST_CLICK`] takes clicks from that much room.
pub fn flat_button(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    words: &str,
    font: FontId,
    look: Flat,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let reach = ((LEAST_CLICK - rect.height()) / 2.0).max(0.0);
    let response = ui.interact(rect.expand2(vec2(0.0, reach)), id, sense);
    let corner = if rect.height() < 28.0 { RADIUS } else { 9.0 };
    let painter = ui.painter();
    if enabled {
        paint_flat(painter, rect, corner, look, response.hovered());
    } else {
        painter.rect_filled(rect, corner, BUTTON.gamma_multiply(0.5));
    }
    let ink = match (enabled, look) {
        (false, _) => TEXT_FAINT,
        (true, Flat::Main) => PANEL,
        (true, _) => TEXT,
    };
    painter.text(rect.center(), Align2::CENTER_CENTER, words, font, ink);
    response
}

/// How long, in seconds, a key that has just changed what it says or does takes no press:
/// longer than a computer's double-click, so the rest of the clicks that changed it never press
/// what it is now.
pub const NEW_WORDS_WAIT: f64 = 0.6;

/// Whether a press of the key `id`, which is `is` (what it says, and what it does where two of
/// its states say the same: Cancel the question, then Cancel the download), is taken
/// (`clicked`: it was clicked, or pressed from the keyboard, this frame). Only a press on its
/// own is: never the second or third click of a double- or triple-click, and never one within
/// [`NEW_WORDS_WAIT`] of the key first being `is`. A press refused then starts the wait again,
/// so a run of quick clicks never gets through. A key seen for the first time has been what it
/// is all along. For a key that, pressed, asks a question it then answers itself (Update and
/// Restart, then Clear and Restart): the click after the one that asked never answers it.
pub fn press_taken(ui: &egui::Ui, id: egui::Id, is: impl std::hash::Hash, clicked: bool) -> bool {
    let said = {
        use std::hash::Hasher;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        is.hash(&mut hasher);
        hasher.finish()
    };
    let kept = id.with("said since");
    let (now, more) = ui.input(|input| {
        let primary = egui::PointerButton::Primary;
        (input.time, input.pointer.button_double_clicked(primary) || input.pointer.button_triple_clicked(primary))
    });
    let since = match ui.data(|data| data.get_temp::<(u64, f64)>(kept)) {
        Some((before, since)) if before == said => since,
        Some(_) => now,
        None => f64::NEG_INFINITY,
    };
    let taken = clicked && !more && now - since >= NEW_WORDS_WAIT;
    let since = if clicked && !taken { now } else { since };
    ui.data_mut(|data| data.insert_temp(kept, (said, since)));
    taken
}

/// A flat key that is only an icon, as a card's start and reset keys are: the button grey,
/// lighter under the pointer, with the icon `glyph` wide in the middle.
pub fn icon_key(ui: &egui::Ui, rect: Rect, id: egui::Id, icon: Icon, glyph: f32, enabled: bool) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, id, sense);
    let corner = if rect.height() > 30.0 { 9.0 } else { RADIUS };
    paint_flat(ui.painter(), rect, corner, Flat::Plain, enabled && response.hovered());
    let ink = if enabled { TEXT } else { TEXT_FAINT };
    icons::paint(ui.painter(), icon, Rect::from_center_size(rect.center(), egui::Vec2::splat(glyph)), ink);
    response
}

/// A quiet button that is only an icon, as ⋯ and + are: no block of its own, its icon faded
/// until the pointer is over it. `hover_fill` is drawn under it then, when given.
pub fn quiet_icon(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    icon: Icon,
    glyph: f32,
    faded: f32,
    hover_fill: Option<Color32>,
) -> egui::Response {
    let response = ui.interact(rect, id, Sense::click());
    let hovered = response.hovered() || response.is_pointer_button_down_on();
    if let Some(fill) = hover_fill.filter(|_| hovered) {
        ui.painter().rect_filled(rect, RADIUS, fill);
    }
    let ink = if hovered { TEXT } else { TEXT.gamma_multiply(faded) };
    icons::paint(ui.painter(), icon, Rect::from_center_size(rect.center(), egui::Vec2::splat(glyph)), ink);
    response
}

/// Sets the whole window's colours, sizes and font.
pub fn apply_style(ctx: &egui::Context) {
    load_fonts(ctx);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.window_stroke = Stroke::new(1.0, LINE);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD as u8);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_CARD as u8);
    visuals.extreme_bg_color = BG;
    visuals.faint_bg_color = CARD;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = SELECTED;
    visuals.selection.stroke = Stroke::new(1.0, TEXT);
    visuals.hyperlink_color = ACCENT;
    let radius = CornerRadius::same(RADIUS as u8);
    // Buttons, menus and fields are lighter than the panels and outlined, so they stand out.
    for (widget, fill, edge) in [
        (&mut visuals.widgets.noninteractive, PANEL, Color32::TRANSPARENT),
        (&mut visuals.widgets.inactive, BUTTON, BUTTON_EDGE),
        (&mut visuals.widgets.hovered, BUTTON_HOVER, BUTTON_EDGE_HOVER),
        (&mut visuals.widgets.active, BUTTON_HOVER, BUTTON_EDGE_HOVER),
        (&mut visuals.widgets.open, BUTTON_HOVER, BUTTON_EDGE_HOVER),
    ] {
        widget.corner_radius = radius;
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0, edge);
        widget.fg_stroke = Stroke::new(1.0, TEXT);
        // Nothing grows or moves under the pointer or when pressed.
        widget.expansion = 0.0;
    }
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM);
    // The app is always dark, whatever the computer's light or dark setting: egui would otherwise
    // follow the system and draw menus and dropdowns in its own light look when the Mac is light.
    ctx.set_theme(egui::ThemePreference::Dark);
    // How large everything is drawn is the Interface size setting's alone (`interface_size`):
    // the toolkit's own Command-plus, minus and 0 would change it behind the setting (and
    // Command-plus and minus make a slide's words bigger and smaller).
    ctx.options_mut(|options| options.zoom_with_keyboard = false);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals);
    ctx.all_styles_mut(|style| {
        use egui::TextStyle::{Body, Button, Heading, Monospace, Small};
        style.text_styles.insert(Body, FontId::new(13.0, FontFamily::Proportional));
        style.text_styles.insert(Button, medium(13.0));
        style.text_styles.insert(Small, FontId::new(11.5, FontFamily::Proportional));
        style.text_styles.insert(Heading, FontId::new(18.0, FontFamily::Proportional));
        style.text_styles.insert(Monospace, FontId::new(12.5, FontFamily::Monospace));
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.interact_size.y = 26.0;
        // No scroll bars anywhere, egui's own lists and menus included: everything scrolls by
        // the trackpad, the wheel or the keys, and no strip at the edge takes room or clicks.
        style.spacing.scroll = egui::style::ScrollStyle {
            floating: true,
            bar_width: 0.0,
            floating_width: 0.0,
            floating_allocated_width: 0.0,
            bar_inner_margin: 0.0,
            bar_outer_margin: 0.0,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            dormant_handle_opacity: 0.0,
            active_handle_opacity: 0.0,
            interact_handle_opacity: 0.0,
            ..egui::style::ScrollStyle::floating()
        };
    });
}

/// The name of the heavier cut of the interface font, for names set heavier and the chosen side
/// of a switch.
const SEMIBOLD: &str = "semibold";

/// The name of the interface font's cut for buttons with ordinary words and menu keys.
const MEDIUM: &str = "medium";

/// The name of the interface font's cut for titles: the app's name, a song's name over its
/// slides, the playlist's name.
const TITLE: &str = "title";

/// The name of the interface font's heaviest cut, Clear All's.
const BOLD: &str = "bold";

/// The fixed-width face at a size.
pub fn fixed(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// The name of the fixed-width face's cut for the slide count's big figure and a video's times.
const FIXED_MEDIUM: &str = "fixed medium";

/// The name of the heavier cut of the fixed-width face, for small capital labels.
const FIXED_SEMIBOLD: &str = "fixed semibold";

/// The name of the fixed-width face's heaviest cut, for the layer keys, the keys with a lamp
/// and the readout's first line.
const FIXED_BOLD: &str = "fixed bold";

/// The fixed-width face a step heavier than plain, at a size: the slide count's big figure and
/// a video's times.
pub fn fixed_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FIXED_MEDIUM.into()))
}

/// The heavier cut of the fixed-width face at a size: small capital headings, pills and the tab
/// keys.
pub fn fixed_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FIXED_SEMIBOLD.into()))
}

/// The heaviest cut of the fixed-width face at a size: the layer keys, the keys with a lamp and
/// the readout's first line.
pub fn fixed_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FIXED_BOLD.into()))
}

/// The interface font's cut for buttons with ordinary words and menu keys, at a size.
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}

/// The heavier cut of the interface font at a size.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// The interface font's cut for titles, at a size.
pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(TITLE.into()))
}

/// The interface font's heaviest cut, at a size.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// The name of the face a page of the Bible is read in.
const READING: &str = "reading";

/// The face a page of the Bible is read in, at a size: a book face with serifs where the
/// computer has one (Georgia, Times New Roman), otherwise the interface font.
pub fn reading(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(READING.into()))
}

/// The name of the face the marks for the end of a song are written in.
const MARKS: &str = "marks";

/// The face the marks for the end of a song are written in, at a size: SoftPresenter Sans, the
/// slides' own face, which the app carries and which has all seven, so the window shows on
/// every computer the mark the screens draw. In a window whose fonts were never set (a test's),
/// the interface font.
pub fn marks(ctx: &egui::Context, size: f32) -> FontId {
    let loaded = ctx.data(|data| data.get_temp::<bool>(egui::Id::unique(MARKS)).unwrap_or(false));
    if loaded { FontId::new(size, FontFamily::Name(MARKS.into())) } else { FontId::proportional(size) }
}

/// The interface's own two faces, carried in the program so every computer draws the same
/// letters, as wide and as high in a key: Inter 4.1 for ordinary words and JetBrains Mono 2.304
/// for numbers, clocks, key labels and small capital headings. Both are under the SIL Open Font
/// License 1.1; the licences are beside the files in `crates/sp-app/fonts`.
static INTER: &[u8] = include_bytes!("../fonts/InterVariable.ttf");
static JETBRAINS_MONO: &[u8] = include_bytes!("../fonts/JetBrainsMono[wght].ttf");

/// Which of the two carried faces a cut is drawn from.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Face {
    Words,
    Fixed,
}

/// One cut of a carried face: the family the code asks for it by, the name its font entry
/// goes by, its weight, and the entry of the other face that stands behind it for the marks
/// this one lacks (the fixed-width face has the small triangles the words' face doesn't).
struct Cut {
    family: fn() -> FontFamily,
    entry: &'static str,
    face: Face,
    weight: f32,
    lighter: f32,
    behind: &'static str,
}

impl Cut {
    /// The weight the cut's font entry is set to: the design's, less the step the toolkit's
    /// drawing adds back (see [`CUTS`]).
    fn drawn(&self) -> f32 {
        self.weight - self.lighter
    }
}

/// The size the words' face is told it is drawn at (its optical size, which it has from 14 to
/// 32): the toolkit holds one setting for a font entry, so each cut has the size it is mostly
/// drawn at, held within that range. Rows, buttons and names are set at 11 to 14 points, which
/// is 14 held within the range; the titles are 14 to 19 (the app's name 15.5, a song's 14, the
/// playlist's 19); Clear All is 15.
fn optical_size(cut: &Cut) -> f32 {
    match cut.entry {
        "interface title" => 16.0,
        "interface bold" => 15.0,
        _ => 14.0,
    }
}

/// Every cut of the two faces, with the weight the design gives it (`weight`) and how much
/// lighter its font entry is set (`lighter`). The fixed-width face is drawn thinner, weight for
/// weight, than the one the design was first drawn with, so its heavy cut is a step up (700
/// where a page asks for 600). The layer keys, lamp keys and the readout's first line keep a
/// family of their own (`fixed bold`), at the same weight as the tab keys: the owner's choice
/// (11 December 2026) between the design's table (a step heavier) and its pictures (the same).
///
/// The entries are set a step lighter than the design's weights because the toolkit draws light
/// letters on dark heavier than a web page does: it brightens the edges of each letter (its
/// dark look's `FontColorTransferFunction`), which thickens every stroke by about the same
/// amount, so small letters gain most. Measured on the mini-server at 1.75 pixels to the point against the design's
/// pictures (`faces-keys.png`, `faces-whole.png`), by how much of a word's height its ink fills:
/// set at the design's own weights the app drew 400 as about 450 to 590, 600 as 705, 700 as 745
/// to 780; a step lighter it draws close to the design's. The slide count's big figure is the
/// one cut left as it is: at 26 points the gain is small, and it measured the same as the
/// picture's.
const CUTS: [Cut; 9] = [
    Cut {
        family: || FontFamily::Proportional,
        entry: "interface",
        face: Face::Words,
        weight: 400.0,
        lighter: 100.0,
        behind: "fixed",
    },
    Cut {
        family: || FontFamily::Name(MEDIUM.into()),
        entry: "interface medium",
        face: Face::Words,
        weight: 500.0,
        lighter: 100.0,
        behind: "fixed medium",
    },
    Cut {
        family: || FontFamily::Name(SEMIBOLD.into()),
        entry: "interface heavy",
        face: Face::Words,
        weight: 600.0,
        lighter: 100.0,
        behind: "fixed heavy",
    },
    Cut {
        family: || FontFamily::Name(TITLE.into()),
        entry: "interface title",
        face: Face::Words,
        weight: 650.0,
        lighter: 50.0,
        behind: "fixed heavy",
    },
    Cut {
        family: || FontFamily::Name(BOLD.into()),
        entry: "interface bold",
        face: Face::Words,
        weight: 700.0,
        lighter: 50.0,
        behind: "fixed bold",
    },
    Cut {
        family: || FontFamily::Monospace,
        entry: "fixed",
        face: Face::Fixed,
        weight: 400.0,
        lighter: 100.0,
        behind: "interface",
    },
    Cut {
        family: || FontFamily::Name(FIXED_MEDIUM.into()),
        entry: "fixed medium",
        face: Face::Fixed,
        weight: 500.0,
        lighter: 0.0,
        behind: "interface medium",
    },
    Cut {
        family: || FontFamily::Name(FIXED_SEMIBOLD.into()),
        entry: "fixed heavy",
        face: Face::Fixed,
        weight: 700.0,
        lighter: 100.0,
        behind: "interface heavy",
    },
    Cut {
        family: || FontFamily::Name(FIXED_BOLD.into()),
        entry: "fixed bold",
        face: Face::Fixed,
        weight: 700.0,
        lighter: 100.0,
        behind: "interface bold",
    },
];

/// The settings a cut's font entry is drawn with: its weight, and for the words' face its
/// optical size.
fn cut_coords(cut: &Cut) -> egui::epaint::text::VariationCoords {
    use egui::epaint::text::VariationCoords;
    match cut.face {
        Face::Words => VariationCoords::new([(b"opsz", optical_size(cut)), (b"wght", cut.drawn())]),
        Face::Fixed => VariationCoords::new([(b"wght", cut.drawn())]),
    }
}

/// The window's fonts: the two carried faces first in every family of the interface, on every
/// computer, each cut at its weight; behind them the toolkit's own fonts, and last the
/// computer's own interface font (`system`) and its wide-coverage font (`wide`, where it has
/// one), for letters the two lack, so song titles and Bibles' names in any script show as
/// letters. The Bible page's book face (`serif`, the computer's)
/// and the slides' own face for the marks at the end of a song keep their own first place.
fn font_definitions(system: Option<Vec<u8>>, wide: Option<Vec<u8>>, serif: Option<Vec<u8>>) -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let own_proportional = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let own_fixed = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    for cut in &CUTS {
        let (bytes, own) = match cut.face {
            Face::Words => (INTER, &own_proportional),
            Face::Fixed => (JETBRAINS_MONO, &own_fixed),
        };
        let tweak = egui::FontTweak { coords: cut_coords(cut), ..egui::FontTweak::default() };
        fonts.font_data.insert(cut.entry.to_owned(), Arc::new(egui::FontData::from_static(bytes).tweak(tweak)));
        let mut family = vec![cut.entry.to_owned(), cut.behind.to_owned()];
        family.extend(own.iter().cloned());
        fonts.families.insert((cut.family)(), family);
    }
    // Without a book face, the page is read in the interface font.
    let mut book = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Some(bytes) = serif {
        fonts.font_data.insert(READING.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
        book.insert(0, READING.to_owned());
    }
    fonts.families.insert(FontFamily::Name(READING.into()), book);
    // The marks for the end of a song: the slides' own face first, then the interface's.
    let mut marks = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    fonts.font_data.insert(MARKS.to_owned(), Arc::new(egui::FontData::from_static(sp_render::bundled_regular())));
    marks.insert(0, MARKS.to_owned());
    fonts.families.insert(FontFamily::Name(MARKS.into()), marks);
    for (name, bytes) in [("system", system), ("wide", wide)] {
        let Some(bytes) = bytes else { continue };
        fonts.font_data.insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
        for family in fonts.families.values_mut() {
            family.push(name.to_owned());
        }
    }
    fonts
}

/// Sets the window's fonts ([`font_definitions`]): the interface's own two faces, with the
/// computer's own interface font, its wide-coverage font and its book face read from where
/// each system keeps them.
fn load_fonts(ctx: &egui::Context) {
    // The computer's own interface font, which the window was set in before it carried its own:
    // now only for letters the carried faces lack (Segoe UI and DejaVu Sans have Hebrew, Arabic,
    // Armenian and Georgian, which a Bible's name may be written in).
    const SYSTEM: [&str; 4] = [
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/HelveticaNeue.ttc",
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    // Windows 10 and 11 have no Arial Unicode; Segoe UI Symbol has the arrows and shapes.
    const WIDE: [&str; 3] = [
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        "C:\\Windows\\Fonts\\arialuni.ttf",
        "C:\\Windows\\Fonts\\seguisym.ttf",
    ];
    // The book face the Bible page is read in; each has Cyrillic as well as Latin letters.
    const SERIF: [&str; 5] = [
        "/System/Library/Fonts/Supplemental/Georgia.ttf",
        "/System/Library/Fonts/Supplemental/Times New Roman.ttf",
        "C:\\Windows\\Fonts\\georgia.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSerif-Regular.ttf",
    ];
    let read = |paths: &[&str]| paths.iter().find_map(|path| std::fs::read(path).ok());
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(MARKS), true));
    ctx.set_fonts(font_definitions(read(&SYSTEM), read(&WIDE), read(&SERIF)));
}

/// How a line of words is set where it is shown: its face (the heavier cut, or the fixed-width
/// face, where it uses them), its colour, the room added between its letters (as [`spaced`]
/// adds it), whether it is shown in capitals (as [`cap`] shows it) and the height of its line,
/// where that is set rather than the face's own (a playlist row's title). A field that retypes
/// the words sets them the same way.
#[derive(Clone)]
pub struct Lettering {
    pub font: FontId,
    pub ink: Color32,
    pub spacing: f32,
    pub capitals: bool,
    pub line: Option<f32>,
}

impl Lettering {
    /// Words in a face and a colour, nothing more.
    pub fn plain(font: FontId, ink: Color32) -> Lettering {
        Lettering { font, ink, spacing: 0.0, capitals: false, line: None }
    }

    /// Words set as [`cap`] sets them.
    pub fn cap(ink: Color32) -> Lettering {
        Lettering { font: fixed_semibold(11.5), ink, spacing: 0.6, capitals: true, line: None }
    }

    /// The words on one line, as they are shown. In capitals each letter stands for one letter
    /// typed (a letter whose capital is two, such as ß, stays as it is), so the cursor keeps
    /// its place.
    fn lay_out(&self, ui: &egui::Ui, words: &str) -> Arc<egui::Galley> {
        let shown = if self.capitals {
            words
                .chars()
                .map(|letter| {
                    let mut capital = letter.to_uppercase();
                    match (capital.next(), capital.next()) {
                        (Some(one), None) => one,
                        _ => letter,
                    }
                })
                .collect()
        } else {
            words.to_owned()
        };
        let format = egui::TextFormat {
            font_id: self.font.clone(),
            color: self.ink,
            extra_letter_spacing: self.spacing,
            line_height: self.line,
            ..Default::default()
        };
        let mut job = egui::text::LayoutJob::single_section(shown, format);
        job.break_on_newline = false;
        // A space typed at the end is shown, so the cursor moves when one is typed.
        job.keep_trailing_whitespace = true;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    }
}

/// Retypes a name where it is shown. The words stay as they were drawn, set as `look` says, on
/// the same pixels: no box, no other padding; only the thin inner edge a field has while it
/// takes the keyboard, drawn round them, and the lighter grey of a selection. `start` is where
/// the words begin, at the middle of their line; the field reaches `right`, and words longer
/// than that scroll inside it. It takes no room in the layout, so nothing around it moves.
///
/// `what` is the kind of thing named, of which one at a time is retyped: the field is known by it,
/// and not by its place, so it keeps the keyboard and the cursor when its row moves in the list.
/// `starts` as the typing begins: the field takes the keyboard, with nothing left of the name typed
/// before it.
pub fn rename_field_at(
    ui: &mut egui::Ui,
    what: &'static str,
    starts: bool,
    text: &mut String,
    look: &Lettering,
    start: egui::Pos2,
    right: f32,
) -> egui::Response {
    // At least as tall as the words laid out (which the name drawn is centred on) and a line of
    // the face, as a field is, and centred on the name's line; the words are centred in it, so
    // they stay where they were. The toolkit puts a widget's edges on its grid, so the room
    // reaches out to the grid line round the words rather than being moved onto it.
    let line = ui.fonts_mut(|fonts| fonts.row_height(&look.font));
    let tall = look.lay_out(ui, text).size().y.max(line);
    let grid = egui::emath::GUI_ROUNDING;
    let top = ((start.y - tall / 2.0) / grid).floor() * grid;
    let words = Rect::from_min_max(pos2(start.x, top), pos2(right.max(start.x), 2.0 * start.y - top));
    // The edge goes round the words, in room of its own outside them.
    let frame = Frame::new()
        .inner_margin(egui::Margin::symmetric(3, 1))
        .stroke(Stroke::new(1.5, TEXT_FAINT))
        .corner_radius(RADIUS as u8);
    let layout = Layout::left_to_right(Align::Center).with_main_justify(true).with_cross_justify(true);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(words + frame.total_margin()).layout(layout));
    // The theme gives fields a least height taller than a line of words; not here.
    child.spacing_mut().interact_size = egui::Vec2::ZERO;
    // The cursor in the words' own colour, not the toolkit's blue; a selection the lighter grey
    // wherever the field is.
    child.visuals_mut().text_cursor.stroke.color = look.ink;
    child.visuals_mut().selection.bg_fill = SELECTED;
    let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _wrap: f32| look.lay_out(ui, text.as_str());
    let id = egui::Id::unique(("name retyped", what));
    if starts {
        egui::TextEdit::store_state(child.ctx(), id, Default::default());
    }
    let field = child.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .font(look.font.clone())
            .frame(frame)
            .layouter(&mut layouter)
            .text_color(look.ink)
            .align(Align2::LEFT_CENTER)
            .desired_width(f32::INFINITY),
    );
    if starts {
        field.request_focus();
    }
    field
}

/// Notes the field of a name typed in the Service view, once drawn, for [`name_field_gone`]. The Edit
/// view's names aren't noted: leaving that view, by a key of the menu bar too, is the operator's own.
pub fn name_typed(field: &egui::Response) {
    if field.has_focus() {
        let drawn = (field.id, field.ctx.cumulative_pass_nr());
        field.ctx.data_mut(|data| data.insert_temp(egui::Id::unique("name typed"), drawn));
    }
}

/// Whether the name field ([`name_typed`]) that had the keyboard is not drawn in this pass, asked at its end: what it
/// named was taken away or scrolled out of sight. One ended with Return, Escape, Tab or a click was
/// drawn as it lost the keyboard, and one whose keyboard another field took no longer has it.
pub fn name_field_gone(ctx: &egui::Context) -> bool {
    let typed = ctx.data(|data| data.get_temp::<(egui::Id, u64)>(egui::Id::unique("name typed")));
    typed.is_some_and(|(id, pass)| ctx.memory(|memory| memory.has_focus(id)) && pass != ctx.cumulative_pass_nr())
}

/// A small heading in capitals, as each section starts with.
pub fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(semibold(10.5)).color(TEXT_FAINT).extra_letter_spacing(0.8));
}

/// A button drawn as a rounded block with its words in the middle. `emphasis` picks its
/// colours.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Emphasis {
    Plain,
    /// Nothing to do: drawn faint, and not clickable.
    Idle,
}

pub fn block_button(ui: &mut egui::Ui, size: egui::Vec2, text: &str, key: &str, emphasis: Emphasis) -> egui::Response {
    let sense = if emphasis == Emphasis::Idle { Sense::hover() } else { Sense::click() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let hovered = response.hovered() && emphasis != Emphasis::Idle;
    let painter = ui.painter();
    let ink = match emphasis {
        Emphasis::Plain => {
            paint_button(painter, rect, hovered);
            TEXT
        }
        Emphasis::Idle => {
            painter.rect_filled(rect, RADIUS, CARD.gamma_multiply(0.7));
            TEXT_FAINT
        }
    };
    painter.text(rect.center(), Align2::CENTER_CENTER, text, semibold(13.5), ink);
    if !key.is_empty() {
        // The key that does the same thing, small at the right.
        painter.text(
            rect.right_center() - vec2(10.0, 0.0),
            Align2::RIGHT_CENTER,
            key,
            FontId::proportional(10.5),
            ink.gamma_multiply(0.7),
        );
    }
    response
}

/// Where the top bar keeps whether its name ("SoftPresenter", beside the mark) is shown.
fn bar_name_id() -> egui::Id {
    egui::Id::unique("top bar name shown")
}

/// The find box in the bar along the top: its id, so that Find can hand it the keyboard and a
/// search that ends can take the keyboard away again.
pub fn find_box_id() -> egui::Id {
    egui::Id::unique("find box")
}

/// One of the two keys that switch the screens on and off: a lamp, the name in capitals, and
/// ON or OFF (which keeps the room of the longer word, so the key is always as wide). On: a
/// green lamp, a green tint and inner glow on the face, and a green ON. Off: a plain key, a dark
/// lamp and a grey OFF. Its right edge goes at `right`. Returns the key's response and its left
/// edge.
fn screens_key(ui: &egui::Ui, bar: Rect, right: f32, id: &str, name: &str, on: bool) -> (egui::Response, f32) {
    const LEFT: f32 = 11.0;
    const LAMP: f32 = 7.0;
    const BETWEEN: f32 = 8.0;
    const RIGHT: f32 = 12.0;
    let font = fixed_bold(crate::small_window::key_text(ui.ctx(), 11.0));
    let name = name.to_uppercase();
    let name_wide = spaced(ui, &name, font.clone(), TEXT, 0.66).size().x;
    let (on_word, off_word) =
        (t("topbar.screens.on", "On").to_uppercase(), t("topbar.screens.off", "Off").to_uppercase());
    let state_wide = spaced(ui, &on_word, font.clone(), TEXT, 0.66)
        .size()
        .x
        .max(spaced(ui, &off_word, font.clone(), TEXT, 0.66).size().x);
    let wide = LEFT + LAMP + BETWEEN + name_wide + BETWEEN + state_wide + RIGHT;
    let rect = Rect::from_min_size(pos2(right - wide, bar.center().y - BAR_PIECE / 2.0), vec2(wide, BAR_PIECE));
    let id = egui::Id::unique(("screens key", id));
    let response = ui.interact(rect, id, Sense::click());
    // The tint comes and goes with the lamp.
    let amount = kit::lit_amount(ui.ctx(), id.with("tint"), on, kit::Pace::Lamp);
    let (hovered, down) = (response.hovered(), response.is_pointer_button_down_on());
    kit::paint_bar_key(ui.painter(), rect, 9.0, false, Some((kit::OK, 0.20, amount)), hovered, down);
    let y = rect.center().y;
    let lamp = pos2(rect.min.x + LEFT + LAMP / 2.0, y);
    kit::lamp(ui, lamp, LAMP, id.with("lamp"), on.then_some(kit::OK), kit::Pace::Lamp);
    let at = pos2(lamp.x + LAMP / 2.0 + BETWEEN, y);
    paint_spaced(ui, at, Align2::LEFT_CENTER, &name, font.clone(), TEXT, 0.66);
    // The word changes at once; only the lamp and the tint fade.
    let (word, ink) = if on { (on_word, READY) } else { (off_word, TEXT_FAINT) };
    paint_spaced(ui, pos2(rect.max.x - RIGHT - state_wide, y), Align2::LEFT_CENTER, &word, font, ink, 0.66);
    (response, rect.min.x)
}

/// The key that stops AI assistants, shown while they have full control: its words in capitals
/// on a face tinted red, and no lamp (it does a thing; it isn't on or off). Its right edge goes at `right`. Returns the key's
/// response and its left edge.
fn stop_assistants_key(ui: &egui::Ui, bar: Rect, right: f32) -> (egui::Response, f32) {
    const SIDE: f32 = 12.0;
    let font = fixed_bold(11.0);
    let words = t("topbar.stop_assistants", "Stop assistants").to_uppercase();
    let words_wide = spaced(ui, &words, font.clone(), TEXT, 0.66).size().x;
    let wide = SIDE + words_wide + SIDE;
    let rect = Rect::from_min_size(pos2(right - wide, bar.center().y - BAR_PIECE / 2.0), vec2(wide, BAR_PIECE));
    let id = stop_assistants_id();
    let response = ui.interact(rect, id, Sense::click());
    let (hovered, down) = (response.hovered(), response.is_pointer_button_down_on());
    kit::paint_bar_key(ui.painter(), rect, 9.0, false, Some((TALLY, 0.26, 1.0)), hovered, down);
    paint_spaced(ui, pos2(rect.min.x + SIDE, rect.center().y), Align2::LEFT_CENTER, &words, font, TEXT, 0.66);
    (response, rect.min.x)
}

/// The id of the top bar's Stop assistants key.
pub fn stop_assistants_id() -> egui::Id {
    egui::Id::unique("stop assistants key")
}

/// How tall every piece of the bar along the top is: the slider, the search, the clock and
/// the keys stand on one line.
pub const BAR_PIECE: f32 = 32.0;

fn pick_running_timer<'a>(
    timers: &'a [Timer],
    on_screen: &HashSet<sp_model::Uuid>,
    now: Instant,
    into_day: Duration,
) -> Option<&'a Timer> {
    timers
        .iter()
        .filter_map(|timer| timer.run.started.map(|started| (timer, started)))
        .min_by_key(|(timer, started)| {
            let remaining = timer.countdown_remaining(now, into_day);
            (!on_screen.contains(&timer.id), remaining.is_none(), remaining.unwrap_or_default(), *started)
        })
        .map(|(timer, _)| timer)
}

/// The timer a box shown on a screen shows: the one it is linked to, or the first one running
/// for a box linked to that (a stage's Timer item too).
pub(crate) fn linked_timer(object: &sp_model::Object, timers: &[Timer]) -> Option<sp_model::Uuid> {
    match object.link {
        Some(sp_model::TextLink::Timer { id, .. }) if !object.hidden && object.as_text().is_some() => {
            id.or_else(|| crate::links::timer_for(timers, None).map(|timer| timer.id))
        }
        _ => None,
    }
}

/// Timer references in the current content routed to active outputs.
pub(crate) fn timers_on_screen(show: &Show, state: &HomeState) -> HashSet<sp_model::Uuid> {
    use crate::screens::Kind;
    use crate::stage;

    let mut ids = HashSet::new();
    if state.output_stopped {
        return ids;
    }
    // The layers some screen shows.
    let (mut messages, mut props, mut slides, mut announced) = (false, false, false, false);
    let captions = show.live().is_some_and(|at| Some(at.presentation) == state.voxlive_slot);
    for (screen, (_, shown)) in state.screens.iter().zip(&state.screen_status) {
        if !shown || screen.is_off() {
            continue;
        }
        match screen.kind {
            Kind::Stage if state.stage_on => {
                let layout = stage::layout_for(&state.stage_layouts, screen.stage_layout);
                ids.extend(stage::objects(&layout).iter().filter_map(|object| linked_timer(object, &state.timers)));
            }
            Kind::Audience if show.output_enabled() && !state.test_covers_all() && screen.look.key_of.is_none() => {
                messages |= screen.look.messages;
                props |= screen.look.props;
                slides |= screen.look.slides && (screen.look.voxlive || !captions);
                announced |= state
                    .announcement_slide
                    .as_ref()
                    .is_some_and(|(_, over_slides)| crate::output::announcements_on(&screen.look, *over_slides));
            }
            _ => {}
        }
    }
    ids.extend(timers_in(show, state, messages, props, slides && !show.words_hidden()));
    if let Some((slide, _)) = state.announcement_slide.as_ref().filter(|_| announced) {
        ids.extend(slide.objects.iter().filter_map(|object| linked_timer(object, &state.timers)));
    }
    ids
}

/// The timers in what is up, on whatever screens: the message, the props, the slide and the
/// Announcements layer's (`announced`), and what the stage screens show.
pub(crate) fn timers_up(
    show: &Show,
    state: &HomeState,
    announced: Option<&sp_model::Slide>,
) -> HashSet<sp_model::Uuid> {
    let mut ids = timers_on_screen(show, state);
    ids.extend(timers_in(show, state, true, true, true));
    let objects = announced.into_iter().flat_map(|slide| &slide.objects);
    ids.extend(objects.filter_map(|object| linked_timer(object, &state.timers)));
    ids
}

/// The timers in the message up, in the props up and on the slide on screen, of those asked for.
fn timers_in(show: &Show, state: &HomeState, messages: bool, props: bool, slides: bool) -> HashSet<sp_model::Uuid> {
    let mut ids = HashSet::new();
    if messages && let Some((message, _)) = state.message_live.as_ref() {
        ids.extend(timers_said(message, &state.timers));
    }
    if props {
        let objects = state.props_live.iter().map(|(prop, _)| prop);
        ids.extend(
            objects.flat_map(|prop| &prop.slide.objects).filter_map(|object| linked_timer(object, &state.timers)),
        );
    }
    if slides && let Some((_, slide)) = show.live_slide() {
        // (Not one whose box has left the slide after its zero.)
        let gone = state.slide_up.as_ref().filter(|up| up.slide == slide.id).map(|up| &up.gone);
        let on = slide.objects.iter().filter_map(|object| linked_timer(object, &state.timers));
        ids.extend(on.filter(|id| gone.is_none_or(|gone| !gone.contains_key(id))));
    }
    ids
}

/// The timers a message's words show.
pub(crate) fn timers_said<'a>(
    message: &'a crate::messages::Message,
    timers: &'a [Timer],
) -> impl Iterator<Item = sp_model::Uuid> + 'a {
    crate::messages::timers_shown(&message.text, timers).into_iter().map(move |at| timers[at].id)
}

fn timer_name(timer: &Timer) -> String {
    timer.name.replace(['\r', '\n'], " ")
}

fn running_timer_hint(timers: &[Timer], now: Instant, seconds_into_day: u32, key: &str) -> String {
    let lines = timers
        .iter()
        .filter(|timer| timer.running())
        .map(|timer| format!("{} {}", timer_name(timer), timer.text(now, seconds_into_day)))
        .collect::<Vec<_>>();
    let (several, lines) = (lines.len() > 1, lines.join("\n"));
    let words = [("timers", lines.as_str()), ("key", key)];
    if several {
        tf("topbar.timer.hint.several", "{timers}\nA click shows the next running timer\nTimers tab ({key})", &words)
    } else {
        tf("topbar.timer.hint", "{timers}\nTimers tab ({key})", &words)
    }
}

/// The first timer running after the one at `at`, in the Timers tab's order, round to the
/// first and on up to it: `None` when no other runs.
fn running_after(timers: &[Timer], at: usize) -> Option<sp_model::Uuid> {
    timers[at + 1..].iter().chain(&timers[..at]).find(|timer| timer.running()).map(|timer| timer.id)
}

/// Which running timer the top bar shows, and the choice it keeps: the one `chosen` there by a
/// click, for as long as it runs. Once that one stops, the next one running after it in the
/// Timers tab takes its place and is the choice from then on (the bar doesn't jump back when
/// the first is started again). With no choice, or once the timer chosen is deleted, it is
/// `usual` (one on screen first, then the one with the least time left) and no choice is kept.
fn top_bar_timer(
    timers: &[Timer],
    chosen: Option<sp_model::Uuid>,
    usual: impl FnOnce() -> Option<sp_model::Uuid>,
) -> (Option<sp_model::Uuid>, Option<sp_model::Uuid>) {
    match chosen.and_then(|id| timers.iter().position(|timer| timer.id == id)) {
        Some(at) if timers[at].running() => (chosen, chosen),
        Some(at) => {
            let next = running_after(timers, at);
            (next, next)
        }
        None => (usual(), None),
    }
}

/// The running timer a click on the top bar's timer moves to from `shown`: the next one in the
/// Timers tab's order, and after the last the first again. `None` when no other runs.
fn next_running_timer(timers: &[Timer], shown: sp_model::Uuid) -> Option<sp_model::Uuid> {
    running_after(timers, timers.iter().position(|timer| timer.id == shown)?)
}

/// Which of the running timers `shown` is, and how many run: "2/3", said small before the top
/// bar's timer while more than one runs. Counted in the Timers tab's order.
fn running_timer_place(timers: &[Timer], shown: sp_model::Uuid) -> Option<String> {
    let running: Vec<_> = timers.iter().filter(|timer| timer.running()).collect();
    let at = running.iter().position(|timer| timer.id == shown)?;
    (running.len() > 1).then(|| format!("{}/{}", at + 1, running.len()))
}

/// What the top bar's timer goes by.
fn running_timer_id() -> egui::Id {
    egui::Id::unique("top bar running timer")
}

/// How far the place among the running timers ("2/3") is from the timer's name.
const RUNNING_TIMER_PLACE_APART: f32 = 8.0;

const RUNNING_TIMER_MIN_WIDTH: f32 = 48.0;
/// The room the search leaves before the clock for a running timer: its time ("00:10:00" is
/// about 62 points wide) and the space either side.
const TIMER_ROOM: f32 = 12.0 + 66.0 + 10.0 - 14.0;
const RUNNING_TIMER_MAX_WIDTH: f32 = 280.0;
/// The least the search field is wide: room for its short words and its "/" key. With less
/// room than this between the views and the clock, it is left out.
const FIND_LEAST: f32 = 100.0;

/// Paints the timer's name and time at the right end of `room`. Whether the name was cut
/// short, and where what was painted begins.
fn paint_running_timer(ui: &egui::Ui, room: Rect, timer: &Timer, time: &str) -> (bool, f32) {
    let font = fixed(12.0);
    let name = timer_name(timer).to_uppercase();
    let lay = |line: &str| spaced(ui, line, font.clone(), READY, 0.6);
    let words = format!("{name} {time}");
    let label = lay(&words);
    let cut = label.size().x > room.width();
    let painter = ui.painter().with_clip_rect(room);
    let mut begins = room.max.x;
    let mut paint = |left: f32, galley: Arc<egui::Galley>| {
        begins = begins.min(left);
        painter.galley(pos2(left, room.center().y - galley.size().y / 2.0), galley, READY);
    };
    if cut {
        // Keep the time readable for as long as it fits.
        let figures = lay(time);
        let name_right = room.max.x - figures.size().x - lay(" ").size().x;
        if name_right > room.min.x {
            let short = spaced_within(ui, &name, font, READY, 0.6, name_right - room.min.x);
            paint(name_right - short.size().x, short);
        }
        // When even the figures are too wide, clip their end so the minus sign stays visible.
        paint((room.max.x - figures.size().x).max(room.min.x), figures);
    } else {
        paint(room.max.x - label.size().x, label);
    }
    (cut, begins)
}

/// The bar along the top, lying on the window itself: the mark and the name; the slider
/// between the views; the search; and at the right the clock, the NOTICES key, the AUDIENCE
/// and STAGE keys, Quick Help's ? and Settings. Every piece is 32 points tall on one line.
/// Nothing in the bar moves when pressed: a key here dims slightly instead.
pub fn toolbar(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, commands: &mut Vec<Command>) {
    toolbar_at(ui, show, state, commands, crate::when::now().time());
}

fn toolbar_at(
    ui: &mut egui::Ui,
    show: &Show,
    state: &mut HomeState,
    commands: &mut Vec<Command>,
    now: jiff::civil::Time,
) {
    let panel = egui::Panel::top("toolbar").resizable(false).show_separator_line(false).exact_size(TOP_BAR);
    panel.frame(Frame::new().fill(BG)).show(ui, |ui| {
        let bar = ui.max_rect();
        ui.allocate_rect(bar, Sense::hover());
        let middle = bar.center().y;

        // The mark, a light slab with the orange light in its corner, and the name.
        let mark = Rect::from_min_size(pos2(bar.min.x + 14.0, middle - 7.0), vec2(20.0, 14.0));
        ui.painter().rect_filled(mark, 4.0, TEXT);
        ui.painter().circle_filled(pos2(mark.max.x - 5.0, mark.min.y + 5.0), 2.0, TALLY);
        // The name gives way before the search does: in a window too narrow for both (the
        // views and the keys are wider in some languages), the mark stands alone. Whether
        // there is room is known once the rest of the bar is laid out, so it follows the
        // drawing before this one (see `name_fits` below).
        let name_shown = ui.data(|data| data.get_temp::<bool>(bar_name_id())).unwrap_or(true);
        let name = ui.painter().layout_no_wrap("SoftPresenter".to_owned(), title(15.5), TEXT);
        let name_room = 9.0 + name.size().x;
        let mut name_ends = mark.max.x;
        if name_shown {
            ui.painter().galley(pos2(mark.max.x + 9.0, middle - name.size().y / 2.0), name, TEXT);
            name_ends += name_room;
        }

        // The views. They are numbered as the View menu and the command line number them (Show,
        // Edit, Bible, and Themes, which is a kind of the Edit view), and stand in the switch
        // as Show, Bible, Edit.
        const ORDER: [usize; 3] = [0, 2, 1];
        use crate::home::EditKind;
        // A slide, a theme or a prop opened some other way takes the stage layouts' place.
        let other_draft = state.editing.as_ref().is_some_and(|draft| !crate::stage_editor::is_stage(draft));
        if other_draft || state.theme_edit.is_some() {
            state.stage_editor_open = false;
        }
        // A prop made or opened, or another kind, takes the empty props list's place.
        if state.editing.is_some() || state.theme_edit.is_some() || state.stage_editor_open {
            state.props_editor_open = false;
        }
        let kind = state.edit_kind();
        let view = if kind.is_some() {
            1
        } else if state.bible_open {
            2
        } else {
            0
        };
        let hints = [
            crate::keys::hint(t("topbar.view.service.hint", "Service"), "1", false),
            tf(
                "topbar.view.bible.hint",
                "{bible}; {key} too",
                &[
                    (
                        "bible",
                        &crate::keys::hint(t("topbar.view.bible.ready", "Bible, ready for a reference"), "2", false),
                    ),
                    ("key", &crate::keys::hint_key("B")),
                ],
            ),
            crate::keys::hint(t("topbar.view.edit.hint", "Edit"), "3", false),
        ];
        let hints: Vec<&str> = hints.iter().map(String::as_str).collect();
        let at = pos2(name_ends + 14.0, middle - BAR_PIECE / 2.0);
        // Nine letters at most: the mode tabs have a budget (Culto, Biblia, Editar).
        let views =
            [t("topbar.view.service", "Service"), t("topbar.view.bible", "Bible"), t("topbar.view.edit", "Edit")];
        let (switch, clicked) = pill_switch(
            ui,
            "views",
            at,
            &views,
            &hints,
            ORDER.iter().position(|shown| !state.preferences_open && *shown == view),
            &SwitchLook::views(),
        );
        // With Show Keys on Buttons: each view's key beside it (Command-1, 2 and 3; Ctrl
        // elsewhere).
        if crate::keys::tags_shown(state) {
            let cells = pill_cells(ui, at, &views, &SwitchLook::views());
            for (cell, key) in cells.iter().zip(["1", "2", "3"]) {
                crate::keys::corner_tag(ui.painter(), *cell, &crate::keys::with_modifier(key));
            }
        }
        // A click on the view that is open does nothing. Asked for by name (the View menu, the
        // command line), Edit is the slide editor and Themes the Theme Editor, whichever kind
        // of the Edit view is open.
        let clicked = clicked.map(|place| ORDER[place]).filter(|to| state.preferences_open || *to != view);
        let requested = clicked.or(state.view_request.take());
        if requested.is_some() || state.edit_kind_request.is_some() {
            state.close_settings();
        }
        match requested {
            Some(1) if kind != Some(EditKind::Slides) => state.edit_kind_request = Some(EditKind::Slides),
            Some(3) if kind != Some(EditKind::Themes) => state.edit_kind_request = Some(EditKind::Themes),
            Some(to @ (0 | 2)) if to != view || kind.is_some() => {
                state.edit_kind_request = None;
                // Leaving the Theme Editor goes through the app, which saves the theme.
                match state.theme_edit.as_mut() {
                    Some(edit) => edit.leave = true,
                    None => {
                        state.editing = None;
                        state.stage_editor_open = false;
                        state.props_editor_open = false;
                    }
                }
                state.bible_open = to == 2;
            }
            _ => {}
        }
        open_edit_kind(show, state);

        // From the right: Settings, Quick Help's key, Stage, Audience, the notices and the
        // clock. Settings and ? are square keys; one that is on (Settings open, Quick Help on)
        // is the lighter grey with a hairline.
        let side = vec2(BAR_PIECE, BAR_PIECE);
        let gear = Rect::from_min_size(pos2(bar.max.x - 14.0 - BAR_PIECE, middle - BAR_PIECE / 2.0), side);
        let open = state.preferences_open;
        let response = kit::bar_key(ui, gear, egui::Id::unique("settings key"), 9.0, open, None);
        let ink = if open || response.hovered() { TEXT } else { TEXT_DIM };
        icons::paint(ui.painter(), Icon::Sliders, Rect::from_center_size(gear.center(), vec2(16.0, 16.0)), ink);
        let hint = crate::keys::hint(t("topbar.settings", "Settings"), ",", false);
        if response.hint(hint).clicked() {
            if open {
                state.close_settings();
            } else {
                state.preferences_open = true;
            }
            ui.ctx().request_repaint();
        }

        // Quick Help: on, each control says what it does under the pointer; the key is lit while
        // it is. The list of every key is the keyboard's ? (and the Help menu on a Mac), not
        // this key.
        let keys = Rect::from_min_size(pos2(gear.min.x - 10.0 - BAR_PIECE, gear.min.y), side);
        let response = kit::bar_key(ui, keys, ui.scope_id().with("keys"), 9.0, state.quick_help, None);
        let ink = if state.quick_help || response.hovered() { TEXT } else { TEXT_DIM };
        ui.painter().text(keys.center(), Align2::CENTER_CENTER, "?", fixed_bold(13.0), ink);
        let hint = if state.quick_help {
            t(
                "topbar.quick_help.on",
                "Quick Help is on: point at anything to see what it does. This switches it off. For every key, press ?",
            )
        } else {
            t(
                "topbar.quick_help",
                "Quick Help: switch it on, then point at anything to see what it does. For every key, press ?",
            )
        };
        if response.always(hint).clicked() {
            state.quick_help = !state.quick_help;
        }

        let stage_on = state.stage_on;
        let (response, left) =
            screens_key(ui, bar, keys.min.x - 10.0, "Stage", t("topbar.screens.stage", "Stage"), stage_on);
        if crate::keys::tags_shown(state) {
            crate::keys::corner_tag(ui.painter(), response.rect, &crate::keys::stage_key());
        }
        // Each is pressed by the pointer alone: never Return or Space on it while it has the
        // keyboard (its key, Shift-Command-1 and -2, still switches it).
        let pressed =
            response.hint(crate::keys::hint(t("topbar.screens.stage.hint", "Stage screens on or off"), "2", true));
        if clicked_by_pointer(&pressed) {
            state.stage_on = !stage_on;
        }
        let on = show.output_enabled();
        let (response, left) =
            screens_key(ui, bar, left - 10.0, "Audience", t("topbar.screens.audience", "Audience"), on);
        if crate::keys::tags_shown(state) {
            crate::keys::corner_tag(ui.painter(), response.rect, &crate::keys::audience_key());
        }
        let pressed = response.hint(crate::keys::hint(
            t("topbar.screens.audience.hint", "Audience screens on or off"),
            "1",
            true,
        ));
        if clicked_by_pointer(&pressed) {
            commands.push(Command::SetOutputEnabled(!on));
        }
        crate::home::point_out(ui, state, crate::ready::Control::Audience, pressed.rect, 9.0);

        // Stop assistants, left of Audience, only while AI assistants have full control (Settings
        // › AI assistants): one press ends it for every assistant at once, as Revoke does there.
        // Pressed by the pointer alone.
        let left = if state.mcp.shows_full() {
            let (response, left) = stop_assistants_key(ui, bar, left - 10.0);
            let pressed = response.hint(t(
                "topbar.stop_assistants.hint",
                "AI assistants have full control. This ends it for every assistant at once",
            ));
            if clicked_by_pointer(&pressed) {
                state.mcp.stop();
                ui.ctx().request_repaint();
            }
            left
        } else {
            left
        };

        // The NOTICES key, between the clock and Audience: always there and always as wide,
        // whatever it shows, so nothing moves when a notice comes or goes.
        let in_front = ui.input(|input| input.focused);
        state.clock.drawn_in(ui.ctx());
        let form = state.clock.form(in_front).clone();
        let wide = crate::notices::key_width(ui);
        let notices = Rect::from_min_size(pos2(left - 10.0 - wide, middle - BAR_PIECE / 2.0), vec2(wide, BAR_PIECE));
        crate::notices::button(ui, state, notices, &form);

        // The clock: the time of day to the second (without the seconds where the window is drawn
        // in software: `clock::shows_seconds`), in a black window of its own, on a 12-hour or
        // a 24-hour clock as the computer is set, the figures alone (no AM or PM, as the design
        // has it). Its window is as wide as its widest time (two figures for the hour), so
        // nothing moves as time passes. It is drawn again when the next second starts, or the
        // next minute while nobody can see the window (it is drawn at once as it shows again;
        // the minute is for a desktop that doesn't tell). Nothing else may count on that
        // drawing: each thing that changes by itself asks for its own.
        let [hour, minute, second] = crate::when::hms(now);
        let seconds = state.clock_seconds;
        let written = |hour, minute, second| {
            if seconds { form.figures(hour, minute, second) } else { form.hours_minutes(hour, minute) }
        };
        let font = fixed(14.0);
        let figures = spaced(ui, &written(hour, minute, second), font.clone(), TEXT, 0.6);
        let figures_wide = spaced(ui, &written(0, 0, 0).replace('1', "0"), font.clone(), TEXT, 0.6)
            .size()
            .x
            .max(spaced(ui, &written(10, 0, 0).replace('1', "0"), font, TEXT, 0.6).size().x);
        let wide = figures_wide + 24.0;
        let clock =
            Rect::from_min_size(pos2(notices.min.x - 10.0 - wide, middle - BAR_PIECE / 2.0), vec2(wide, BAR_PIECE));
        kit::window(ui.painter(), clock, 8.0);
        // The figures are in the middle of the window (the owner: "for the clock that shows, can
        // you center it to the box its in"); it keeps its width, so nothing around it moves,
        // and the time moves half a figure only when the hour gains or loses one.
        let at = pos2(clock.center().x - figures.size().x / 2.0, middle - figures.size().y / 2.0);
        ui.painter().galley(at, figures, TEXT);
        // It takes no click; pointed at with Quick Help on, it says what it is.
        ui.interact(clock, egui::Id::unique("top bar clock"), Sense::hover())
            .status(t("quickhelp.topbar.clock", "The time of day on this computer."));
        ui.ctx().request_repaint_after(if seconds && !state.window_hidden {
            crate::clock::until_next_second(now)
        } else {
            crate::clock::until_next_minute(now)
        });

        // The search takes the room between the views and the clock, up to its full width. As
        // the room runs out it shrinks, saying its short words ("Find") where the usual ones
        // no longer fit, down to FIND_LEAST; only with less room than that is it left out.
        // It leaves room before the clock for a running timer's time, while it can and still be
        // 140 points wide; it is as wide whether a timer runs or not, so nothing moves when one
        // starts.
        let room = clock.min.x - 14.0 - (switch.max.x + 14.0);
        // The name is shown while the search has its least room beside it, and again where
        // the search has no room even without it; but with Stop assistants in the bar it stays
        // away where the views would otherwise reach the clock (a long language).
        let (with_name, without) = if name_shown { (room, room + name_room) } else { (room - name_room, room) };
        let reaches_clock = state.mcp.shows_full() && with_name < 0.0;
        let name_fits = with_name >= FIND_LEAST || (without < FIND_LEAST && !reaches_clock);
        if name_fits != name_shown {
            ui.data_mut(|data| data.insert_temp(bar_name_id(), name_fits));
            ui.ctx().request_repaint();
        }
        let mut free_from = switch.max.x + 14.0;
        if room >= FIND_LEAST {
            let wide = if room - TIMER_ROOM >= 140.0 { room - TIMER_ROOM } else { room };
            let size = vec2(wide.min(300.0), BAR_PIECE);
            let find = Rect::from_min_size(pos2(switch.max.x + 14.0, middle - BAR_PIECE / 2.0), size);
            find_box(ui, state, find);
            free_from = find.max.x + 12.0;
        } else {
            state.find_rect = None;
        }
        // A running timer, just before the clock: it takes only room nobody else uses, so
        // nothing moves when one starts or stops, and none is kept for it while none runs. Up
        // to RUNNING_TIMER_MAX_WIDTH, so a name such as "30 min countdown" shows whole. While
        // several run, which of them it is goes before it, small ("2/3"), and a click moves to
        // the next one running, round to the first again; the one clicked to stays while it
        // runs (`top_bar_timer`).
        // One that counts because it is its day is here only while a screen shows it: nobody
        // started it, and the bar would be drawn each second for hours.
        let timers = if state.timers.iter().any(Timer::by_clock) {
            let shown = timers_on_screen(show, state);
            let here = |timer: &&Timer| !timer.by_clock() || shown.contains(&timer.id);
            std::borrow::Cow::Owned(state.timers.iter().filter(here).cloned().collect::<Vec<_>>())
        } else {
            std::borrow::Cow::Borrowed(state.timers.as_slice())
        };
        let mut running = timers.iter().filter(|timer| timer.running());
        if let Some(first) = running.next() {
            let several = running.next().is_some();
            let right = clock.min.x - 10.0;
            let timer_now = Instant::now();
            let seconds_into_day = crate::when::seconds_into_day(now);
            let into_day = crate::when::into_day(now);
            crate::timers::draw_again(ui.ctx(), &timers, timer_now, into_day);
            let (shown, kept) = top_bar_timer(&timers, state.top_timer, || {
                if !several {
                    return Some(first.id);
                }
                pick_running_timer(&timers, &timers_on_screen(show, state), timer_now, into_day).map(|timer| timer.id)
            });
            state.top_timer = kept;
            let timer = shown.and_then(|id| timers.iter().find(|timer| timer.id == id)).unwrap_or(first);
            // The place among them takes room of its own, left of the name, and only room the
            // time doesn't need: as the room runs out the name is cut short first, then the
            // place goes, and the time is the last to be cut.
            let time = timer.text(timer_now, seconds_into_day);
            let time_wide = spaced(ui, &time, fixed(12.0), READY, 0.6).size().x.max(RUNNING_TIMER_MIN_WIDTH);
            let place = running_timer_place(&timers, timer.id)
                .map(|place| spaced(ui, &place, fixed(11.0), TEXT_FAINT, 0.6))
                .filter(|place| right - free_from >= time_wide + place.size().x + RUNNING_TIMER_PLACE_APART);
            let place_wide = place.as_ref().map_or(0.0, |place| place.size().x + RUNNING_TIMER_PLACE_APART);
            let wide = (right - free_from).min(RUNNING_TIMER_MAX_WIDTH + place_wide);
            if wide >= RUNNING_TIMER_MIN_WIDTH {
                let room = Rect::from_min_max(pos2(right - wide, bar.min.y), pos2(right, bar.max.y));
                let words = Rect::from_min_max(pos2(room.min.x + place_wide, room.min.y), room.max);
                let (cut, begins) = paint_running_timer(ui, words, timer, &time);
                if let Some(place) = place {
                    let at = pos2(begins - place_wide, room.center().y - place.size().y / 2.0);
                    ui.painter().with_clip_rect(room).galley(at, place, TEXT_FAINT);
                }
                let sense = if several { Sense::click() } else { Sense::hover() };
                let shown = ui.interact(room, running_timer_id(), sense);
                if several {
                    let name = format!("{} {time}", timer_name(timer));
                    shown.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                }
                let said = running_timer_hint(&timers, timer_now, seconds_into_day, &crate::keys::with_modifier("1"));
                let shown = if cut { shown.full_name(said) } else { shown.hint(said) };
                if several && shown.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    let next = next_running_timer(&timers, timer.id);
                    state.top_timer = next.or(state.top_timer);
                }
            }
        } else if let Some(words) = state.canva.quiet.clone() {
            // Otherwise, in the same room, what Canva Sync is doing (an export, a download); how
            // it ended goes in the notices. A click opens its page.
            let right = clock.min.x - 10.0;
            let wide = (right - free_from).min(220.0);
            if wide >= 60.0 {
                let room = Rect::from_min_max(pos2(right - wide, bar.min.y), pos2(right, bar.max.y));
                let colour = TEXT_DIM;
                let galley = spaced(ui, &words.to_uppercase(), fixed(11.0), colour, 0.5);
                // Cut off by its room, the whole of it always shows.
                let cut = galley.size().x > wide;
                let at = pos2((right - galley.size().x).max(room.min.x), middle - galley.size().y / 2.0);
                let shown = ui.interact(room, ui.scope_id().with("canva sync line"), Sense::click());
                ui.painter().with_clip_rect(room).galley(at, galley, colour);
                let detail = state.canva.said.as_ref().map_or_else(|| words.clone(), |(said, _)| said.clone());
                let said =
                    tf("topbar.canva.hint", "{detail} (Settings › Integrations › Canva Sync)", &[("detail", &detail)]);
                let shown = if cut { shown.full_name(said) } else { shown.hint(said) };
                if shown.clicked() {
                    state.open_settings_at(crate::home::Pane::Integrations);
                    state.canva.open = true;
                }
            }
        } else if state.remote.on {
            // Otherwise, while Remote Control is on, that it is and how many pages are connected.
            // A click opens its page in Settings.
            let words = match state.remote.pages.len() {
                0 => t("topbar.remote.on", "Remote on").to_owned(),
                pages => tn(
                    "topbar.remote.connected",
                    pages as u64,
                    "Remote on \u{b7} {n} connected",
                    "Remote on \u{b7} {n} connected",
                    &[],
                ),
            };
            // Wrong passwords are said in Notices only, never here in red (the owner, 15 Dec: "stuff like
            // that should go into notices not on the screen").
            let ink = TEXT_DIM;
            let right = clock.min.x - 10.0;
            let wide = (right - free_from).min(320.0);
            if wide >= 60.0 {
                let room = Rect::from_min_max(pos2(right - wide, bar.min.y), pos2(right, bar.max.y));
                let galley = spaced(ui, &words.to_uppercase(), fixed(11.0), ink, 0.5);
                let at = pos2((right - galley.size().x).max(room.min.x), middle - galley.size().y / 2.0);
                let shown = ui.interact(room, ui.scope_id().with("remote control line"), Sense::click());
                ui.painter().with_clip_rect(room).galley(at, galley, ink);
                let hint = state.remote.address.as_ref().map_or_else(
                    || t("topbar.remote.settings", "Settings › Phone remote").to_owned(),
                    |address| {
                        tf(
                            "topbar.remote.open",
                            "Open {address} on another device (Settings › Phone remote)",
                            &[("address", address)],
                        )
                    },
                );
                if shown.hint(hint).clicked() {
                    state.open_settings_at(crate::home::Pane::PhoneRemote);
                }
            }
        }
    });
}

/// Carries out a request for one of the Edit view's kinds (from the switch at the top of its
/// left column, the View menu, the command line, the Stage tab or a testing switch). The Theme
/// Editor is left through the app, which saves the theme, so a request made while it is open
/// waits a frame for that. With no song, a word says why; with no prop, the props' list opens
/// empty, with Add.
fn open_edit_kind(show: &Show, state: &mut HomeState) {
    use crate::home::EditKind;
    let Some(kind) = state.edit_kind_request else { return };
    let now = state.edit_kind();
    if now == Some(kind) {
        state.edit_kind_request = None;
        return;
    }
    if let Some(edit) = state.theme_edit.as_mut() {
        edit.leave = true;
        return;
    }
    state.edit_kind_request = None;
    state.props_editor_open = false;
    match kind {
        // Never nothing: a song that can be edited (see `song_to_edit`), or a word on why not.
        EditKind::Slides => match song_to_edit(show, state).and_then(|at| EditDraft::of(show, at)) {
            Some(draft) => state.editing = Some(draft),
            None => state.notices.refuse(no_song_to_edit()),
        },
        EditKind::Themes => state.theme_request = Some(crate::home::ThemeRequest::Edit(state.theme_for_songs)),
        // With no props yet, their list, empty, with Add.
        EditKind::Props => match prop_draft(state, 0) {
            Some(draft) => state.editing = Some(draft),
            None => {
                state.editing = None;
                state.stage_editor_open = false;
                state.props_editor_open = true;
            }
        },
        // The open layout's draft is made by the Edit view while this says it is open.
        EditKind::Stage => {
            state.editing = None;
            state.stage_editor_open = true;
        }
    }
}

/// Why there are no slides to edit: said when the Edit view is asked for slides, and the hover
/// of the Slides switch, greyed.
fn no_song_to_edit() -> String {
    tf(
        "edit.no_song",
        "There is nothing to edit yet. Make a song with New Song ({key}), or import songs or slides.",
        &[("key", &crate::keys::hint_key("N"))],
    )
}

/// A prop opened in the editor, as a slide of its own.
pub fn prop_draft(state: &HomeState, index: usize) -> Option<EditDraft> {
    let mut draft = EditDraft::of_slide(state.props.get(index)?.slide.clone(), index);
    draft.at.presentation = crate::props::PROP_SLOT;
    Some(draft)
}

/// The switch at the top of the Edit view's left column: what is being edited, slides, themes,
/// props or stage layouts. It takes the column's width, less 10 either side, 12 down.
pub fn edit_kinds(ui: &mut egui::Ui, show: &Show, state: &mut HomeState) {
    use crate::home::EditKind;
    const KINDS: [EditKind; 4] = [EditKind::Slides, EditKind::Themes, EditKind::Props, EditKind::Stage];
    let open = state.edit_kind().and_then(|kind| KINDS.iter().position(|each| *each == kind));
    // With no song that can be edited, Slides is greyed, and says why.
    let no_song = open != Some(0) && song_to_edit(show, state).is_none();
    let why = no_song_to_edit();
    let hints: [&str; 4] = [
        if no_song { why.as_str() } else { t("edit.kind.slides.hint", "Edit a presentation's slides") },
        t("edit.kind.themes.hint", "Edit the themes and their templates"),
        t("edit.kind.props.hint", "Make and edit the props"),
        t("edit.kind.stage.hint", "Edit the stage screens' layouts"),
    ];
    let width = ui.available_width() - 20.0;
    // The four names with room round each, or their short forms where they don't fit the row.
    let usual = [
        t("edit.kind.slides", "Slides"),
        t("edit.kind.themes", "Themes"),
        t("edit.kind.props", "Props"),
        t("edit.kind.stage", "Stage"),
    ];
    let font = FontId::proportional(11.5);
    let needs: f32 = usual.iter().map(|label| widest(ui, &[*label], &font) + 2.0 * TAB_PAD).sum();
    let labels = if needs <= width - 6.0 - 3.0 * 2.0 {
        usual
    } else {
        [
            ts("edit.kind.slides", "Slides"),
            ts("edit.kind.themes", "Themes"),
            ts("edit.kind.props", "Props"),
            ts("edit.kind.stage", "Stage"),
        ]
    };
    let tabs = Tabs {
        labels: &labels,
        hints: &hints,
        dots: &[],
        tags: &[],
        off: &[no_song, false, false, false],
        tall: 23.5,
        size: 11.5,
    };
    let (place, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), 12.0 + tab_switch_height(&tabs)), Sense::hover());
    let (_, clicked) = tab_switch(ui, "edit kinds", place.min + vec2(10.0, 12.0), width, &tabs, open);
    if let Some(clicked) = clicked.filter(|clicked| Some(*clicked) != open) {
        state.edit_kind_request = Some(KINDS[clicked]);
    }
}

// Every kind of the Edit view lists what it edits in the left column the same way: what it is
// picked from, when there is a choice (the songs), as plain rows with an icon; a heading in
// small capitals, a row of keys (Add, Duplicate, Delete, ↑, ↓) that act on the one open, then
// each one as a picture with a strip under it (its number and name), the one open on the well
// with a ring round it, dragged to another place as slides are. A picture's other choices are on
// its right-click menu. Its caller draws the picture itself, and the menu. Delete with nothing
// picked on the canvas is the list's Delete key.

/// The heading of a list in the Edit view's left column, in small capitals: 14 under what is
/// above it and 8 in, with 8 under it.
pub fn list_heading(ui: &mut egui::Ui, text: &str) {
    const ABOVE: f32 = 14.0;
    const TALL: f32 = 15.5;
    let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), ABOVE + TALL + 8.0), Sense::hover());
    cap(ui, pos2(place.min.x + 8.0, place.min.y + ABOVE + TALL / 2.0), Align2::LEFT_CENTER, text, TEXT_DIM);
}

/// A list's heading with a + at its right, as THEME has: `hint` says what the + makes.
/// Returns the +.
pub fn list_heading_with_add(ui: &mut egui::Ui, text: &str, hint: &str) -> egui::Response {
    let top = ui.cursor().min.y;
    list_heading(ui, text);
    let middle = top + 14.0 + 15.5 / 2.0;
    let right = ui.max_rect().max.x - 8.0;
    let plus = Rect::from_center_size(pos2(right - ICON_BUTTON / 2.0, middle), egui::Vec2::splat(ICON_BUTTON));
    icon_button(ui, plus, ui.scope_id().with(("list heading add", text)), Icon::Plus, 0.6, false).hint(hint)
}

/// How tall a [`plain_row`] is.
pub const PLAIN_ROW: f32 = 34.0;

/// What a plain row of the Edit view's left column shows: an icon, a name (none while a field
/// retypes it in its place), and a small word in faint capitals at the right (MAIN).
pub struct PlainRow<'a> {
    pub icon: Icon,
    pub name: Option<&'a str>,
    pub tag: Option<&'a str>,
    /// The one open: the chosen grey, and its name heavier and brighter.
    pub on: bool,
    /// Nothing to open in it: its name faint, and it takes no click (only a hover, for the
    /// reason).
    pub greyed: bool,
}

/// Draws a plain row, 34 high, as songs and themes are listed above their pictures. Returns its
/// response, where its name starts (at the middle of its line) and how far right the name may
/// reach, for a field that retypes it.
pub fn plain_row(ui: &mut egui::Ui, look: &PlainRow) -> (egui::Response, egui::Pos2, f32) {
    plain_row_sensing(ui, look, if look.greyed { Sense::hover() } else { Sense::click() })
}

/// A [`plain_row`] that senses what `sense` says: clicks and drags for a row that can be dragged
/// to another place (the themes).
pub fn plain_row_sensing(ui: &mut egui::Ui, look: &PlainRow, sense: Sense) -> (egui::Response, egui::Pos2, f32) {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), PLAIN_ROW), sense);
    if look.on {
        ui.painter().rect_filled(row, RADIUS, CARD);
    } else if response.hovered() && !look.greyed {
        ui.painter().rect_filled(row, RADIUS, ROW_HOVER);
    }
    let middle = row.center().y;
    let icon = Rect::from_min_size(pos2(row.min.x + 10.0, middle - 6.5), egui::Vec2::splat(13.0));
    icons::paint(ui.painter(), look.icon, icon, if look.on { TEXT_DIM } else { TEXT_FAINT });
    let mut right = row.max.x - 10.0;
    if let Some(tag) = look.tag {
        let drawn = paint_spaced(
            ui,
            pos2(right, middle),
            Align2::RIGHT_CENTER,
            &tag.to_uppercase(),
            fixed_semibold(10.5),
            TEXT_FAINT,
            0.5,
        );
        right = drawn.min.x - 8.0;
    }
    let start = pos2(row.min.x + 35.0, middle);
    if let Some(name) = look.name {
        let (font, ink) = match (look.on, look.greyed) {
            (true, _) => (semibold(13.5), TEXT),
            (false, true) => (FontId::proportional(13.5), TEXT_FAINT),
            (false, false) => (FontId::proportional(13.5), TEXT_DIM),
        };
        let clip = Rect::from_min_max(pos2(start.x, row.min.y), pos2(right.max(start.x), row.max.y));
        ui.painter().with_clip_rect(clip).text(start, Align2::LEFT_CENTER, name, font, ink);
    }
    (response, start, right)
}

/// What a greyed ↑ or ↓ (Move Up, Move Down) says when hovered: what it would move is at that
/// end of the list already.
pub fn at_top() -> &'static str {
    t("left.at_top", "Already at the top")
}
pub fn at_bottom() -> &'static str {
    t("left.at_bottom", "Already at the bottom")
}

/// One of the keys over a list of pictures in the Edit view's left column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKey {
    Add,
    Copy,
    Delete,
    Up,
    Down,
}

impl ListKey {
    /// The five, in the order they stand.
    pub const ALL: [ListKey; 5] = [ListKey::Add, ListKey::Copy, ListKey::Delete, ListKey::Up, ListKey::Down];

    fn words(self) -> &'static str {
        match self {
            ListKey::Add => t("edit.list.add", "Add"),
            ListKey::Copy => t("edit.list.duplicate", "Duplicate"),
            ListKey::Delete => t("edit.list.delete", "Delete"),
            ListKey::Up => "\u{2191}",
            ListKey::Down => "\u{2193}",
        }
    }

    /// What it is called: its words, and for the arrows what they do.
    fn name(self) -> &'static str {
        match self {
            ListKey::Up => t("edit.slide.up", "Move Up"),
            ListKey::Down => t("edit.slide.down", "Move Down"),
            other => other.words(),
        }
    }

    /// Its picture, where the keys are pictures only.
    fn picture(self) -> Icon {
        match self {
            ListKey::Add => Icon::Plus,
            ListKey::Copy => Icon::Stack,
            ListKey::Delete => Icon::Trash,
            ListKey::Up => Icon::ChevronUp,
            ListKey::Down => Icon::ChevronDown,
        }
    }
}

/// How much room the row of [`list_keys`] leaves under its keys. The list of pictures under it
/// starts with [`LIST_TOP`] of its own, room for the ring of the one open, which would be cut
/// off at the top of the list's scrolling area.
const LIST_KEYS_UNDER: f32 = 10.0;
pub const LIST_TOP: f32 = 2.0;

/// The face of the words on the [`list_keys`]: the app's key size, never smaller.
pub fn list_key_font() -> FontId {
    FontId::proportional(12.5)
}

/// How big a list key that is only its picture is.
pub const LIST_PICTURE_KEY: f32 = 28.0;

/// Where the five [`list_keys`] go in a row starting at `min`, `across` wide, and whether they
/// have their names: Add, Duplicate and Delete with their words where all three fit at the
/// app's key size with their least padding (3 either side), each as wide as its words with 3 to
/// 6 either side and any more shared 1 : 1 : 1.2, then ↑ and ↓, 26 wide; and where they don't
/// fit (longer words in another language), all five as 28-point squares, each its picture
/// alone. Never some of each, and the words are never set smaller to fit: which it is follows
/// the width and the language only.
pub fn list_key_places(ui: &egui::Ui, min: egui::Pos2, across: f32) -> ([Rect; 5], bool) {
    const TALL: f32 = 30.0;
    const ARROW: f32 = 26.0;
    const BETWEEN: f32 = 4.0;
    let room = across - 16.0 - 2.0 * ARROW - 4.0 * BETWEEN;
    let words = [ListKey::Add, ListKey::Copy, ListKey::Delete]
        .map(|key| ui.painter().layout_no_wrap(key.words().to_owned(), list_key_font(), TEXT).size().x);
    let all_words: f32 = words.iter().sum();
    let named = all_words + 6.0 * 3.0 <= room;
    let widths = if named {
        let pad = ((room - all_words) / 6.0).clamp(3.0, 6.0);
        let spare = (room - all_words - 6.0 * pad).max(0.0) / 3.2;
        [words[0] + 2.0 * pad + spare, words[1] + 2.0 * pad + spare, words[2] + 2.0 * pad + 1.2 * spare, ARROW, ARROW]
    } else {
        [LIST_PICTURE_KEY; 5]
    };
    let (tall, top) = if named { (TALL, min.y) } else { (LIST_PICTURE_KEY, min.y + (TALL - LIST_PICTURE_KEY) / 2.0) };
    let mut left = min.x + 8.0;
    let places = widths.map(|wide| {
        let rect = Rect::from_min_size(pos2(left, top), vec2(wide, tall));
        left = rect.max.x + BETWEEN;
        rect
    });
    (places, named)
}

/// For the tests that measure a drawn frame: where the frame's list keys went and whether they
/// had their names are kept under this.
#[cfg(test)]
pub fn list_keys_drawn_id() -> egui::Id {
    egui::Id::unique("list keys drawn")
}

/// The row of keys under a list's heading: Add, Duplicate and Delete, then ↑ and ↓ to move the
/// one open, laid out by [`list_key_places`]: with their words, or all five as pictures whose
/// names are their tooltips and what a screen reader says. `can` says which of the five can be
/// pressed (in that order), `hints` what each does, and `why` why each can't be: a key that
/// can't be pressed is greyed, with the reason as its hover (a control is greyed rather than
/// made to refuse). Returns the one pressed.
pub fn list_keys(ui: &mut egui::Ui, salt: &str, can: [bool; 5], hints: [&str; 5], why: [&str; 5]) -> Option<ListKey> {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0 + LIST_KEYS_UNDER), Sense::hover());
    let (places, named) = list_key_places(ui, row.min, row.width());
    #[cfg(test)]
    ui.data_mut(|data| data.insert_temp(list_keys_drawn_id(), (places, named, row.width())));
    let mut pressed = None;
    for (at, key) in ListKey::ALL.into_iter().enumerate() {
        let (rect, id) = (places[at], ui.scope_id().with((salt, at)));
        let response = if named {
            flat_button(ui, rect, id, key.words(), list_key_font(), Flat::Plain, can[at])
        } else {
            icon_key(ui, rect, id, key.picture(), 14.0, can[at])
        };
        let name = key.name();
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can[at], name));
        // A greyed key still senses the pointer, so it takes a hover: the reason. A key that
        // is only its picture says its name.
        // One that is greyed as a picture says both: its name, and why it can't be pressed.
        // Quick Help: the reason always shows on a greyed key; a key that is only its picture
        // always says its name (its words cut short to a picture), and what it does with Quick
        // Help on.
        let response = match (can[at], named) {
            (false, true) => response.greyed(why[at]),
            (false, false) => {
                response.greyed(tf("edit.list.greyed", "{name}: {why}", &[("name", name), ("why", why[at])]))
            }
            (true, true) => response.hint(hints[at]),
            (true, false) => response.name_or_hint(name, hints[at]),
        };
        if response.clicked() {
            pressed = Some(key);
        }
    }
    pressed
}

/// What one picture of a list in the Edit view's left column says in the strip under it.
pub struct ListPicture<'a> {
    /// Its place in the list, from 1, shown as two figures.
    pub number: usize,
    pub name: &'a str,
    /// What it is, after its name and a dot ("Two languages · Songs", a template's kind): never
    /// shortened; a name too long for the strip ends in "…" before it.
    pub kind: Option<&'a str>,
    /// A dot between the number and the name, in this colour (a slide's group).
    pub dot: Option<Color32>,
    /// The one open: on the well, with a ring round it.
    pub open: bool,
    /// On the screens now: its strip is orange.
    pub live: bool,
    /// Its name is being retyped: the caller puts a field where the name was (see
    /// [`ListPlaces`]), so the name isn't drawn.
    pub renaming: bool,
    /// What a click on it does, for Quick Help.
    pub hint: &'a str,
}

/// Where a picture of the list was drawn: the picture's room, for the caller to paint it in
/// (black, with corners of [`LIST_PICTURE_CORNER`]); and where its name starts, at the middle
/// of its line, and how far it may reach, for [`rename_field_at`] with [`list_name_look`].
pub struct ListPlaces {
    pub picture: Rect,
    pub name: egui::Pos2,
    pub name_right: f32,
}

/// The corners of a list's pictures.
pub const LIST_PICTURE_CORNER: f32 = 7.0;
/// The room round a list's picture, at its sides and top, inside the well of the one open.
const LIST_PICTURE_INSET: f32 = 5.0;
/// How tall the strip under a list's picture is.
const LIST_STRIP: f32 = 24.0;
/// Between one picture of the list and the next.
pub const LIST_BETWEEN: f32 = 6.0;

fn list_picture_height(width: f32) -> f32 {
    LIST_PICTURE_INSET + (width - 2.0 * LIST_PICTURE_INSET) * 9.0 / 16.0 + LIST_STRIP
}

/// Starts drawing at the requested offset, clearing any motion left from the previous content.
pub fn scroll_at(ui: &egui::Ui, id: egui::Id, area: egui::ScrollArea, offset: f32) -> egui::ScrollArea {
    egui::scroll_area::State::default().store(ui.ctx(), id);
    area.vertical_scroll_offset(offset)
}

/// The Edit picture lists have fixed-height rows, so the open row can be placed before drawing.
pub fn picture_list(
    ui: &egui::Ui,
    salt: impl egui::AsIdSalt + Copy,
    side: egui::Margin,
    count: usize,
    open: Option<usize>,
) -> egui::ScrollArea {
    let area = egui::ScrollArea::vertical()
        .id_salt(salt)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .min_scrolled_height(0.0)
        .auto_shrink([false, false]);
    let id = ui.make_persistent_id(egui::IdSalt::new(salt));
    let last = id.with("open picture");
    if ui.data(|data| data.get_temp::<usize>(last)) == open {
        return area;
    }
    let Some(open) = open.filter(|open| *open < count) else {
        ui.data_mut(|data| data.remove::<usize>(last));
        return area;
    };
    ui.data_mut(|data| data.insert_temp(last, open));
    let height = ui.available_height();
    let row = list_picture_height(ui.available_width() - f32::from(side.left) - f32::from(side.right));
    let step = row + LIST_BETWEEN;
    let total = f32::from(side.top) + count as f32 * step - LIST_BETWEEN + f32::from(side.bottom);
    let offset = egui::scroll_area::State::load(ui.ctx(), id).map_or(0.0, |state| state.clamped_offset().y);
    let top = f32::from(side.top) + open as f32 * step;
    let bottom = top + row;
    let to = offset.max(bottom - height).min(top).clamp(0.0, (total - height).max(0.0));
    scroll_at(ui, id, area, to)
}

/// How a list picture's name is set: the fixed-width face, heavier, in capitals, with half a
/// point between the letters, as a slide tile's strip is set.
pub fn list_name_look(ink: Color32) -> Lettering {
    Lettering { font: fixed_semibold(12.0), ink, spacing: 0.5, capitals: true, line: None }
}

/// A list picture's caption: its name, then a dot and its kind if it has one, on one line that
/// `fits` (as it says). When the whole is too long the name ends in "…", never cut off without
/// it, and the kind is never shortened. Also whether the name was shortened, so the whole caption
/// can go in the picture's hover text.
fn list_caption(name: &str, kind: Option<&str>, fits: impl Fn(&str) -> bool) -> (String, bool) {
    let tail = kind.map_or_else(String::new, |kind| format!(" \u{b7} {kind}"));
    let shortened = crate::media::ellipsize(name, |part| fits(&format!("{part}{tail}")));
    let cut = shortened != name;
    (format!("{shortened}{tail}"), cut)
}

/// One picture of a list in the Edit view's left column, as wide as the room there is, 16 to 9
/// with a strip under it: its number, its dot if it has one, its name and its kind
/// ([`list_caption`]: a name too long ends in "…", and the picture's hover text has it whole).
/// `list` names the list, and `which` the picture in it: by its thing's id where it has one, so a
/// menu open on it, or a drag, stays on it when a command moves it. Returns what the pointer did
/// on it, and where its parts are; the response's rect is the whole tile.
///
/// It takes clicks and drags. A list whose pictures can be dragged to another place moves them
/// as the playlist's items are moved, with [`drag_let_go`], [`drop_slot`], [`paint_rows_moving`]
/// and [`paint_carried`] over the tiles' rects (the slides of the Edit view do this). In a list
/// that doesn't, a drag does nothing.
pub fn list_picture(
    ui: &mut egui::Ui,
    list: egui::Id,
    which: impl std::hash::Hash + std::fmt::Debug,
    look: &ListPicture,
) -> (egui::Response, ListPlaces) {
    let width = ui.available_width();
    let inner = width - 2.0 * LIST_PICTURE_INSET;
    let size = vec2(inner, inner * 9.0 / 16.0);
    let (tile, _) = ui.allocate_exact_size(vec2(width, list_picture_height(width)), Sense::hover());
    let mut response = ui.interact(tile, list.with(("picture", which)), Sense::click_and_drag());
    if look.open {
        ui.painter().rect_filled(tile, 9.0, CARD);
        ui.painter().rect_stroke(tile, 9.0, Stroke::new(2.0, SELECTED), StrokeKind::Outside);
    } else if response.hovered() {
        ui.painter().rect_filled(tile, 9.0, ROW_HOVER);
    }
    let picture = Rect::from_min_size(tile.min + vec2(LIST_PICTURE_INSET, LIST_PICTURE_INSET), size);
    let middle = picture.max.y + LIST_STRIP / 2.0;
    let ink = if look.live { TALLY } else { TEXT };
    let number = format!("{:02}", look.number);
    let drawn = paint_spaced(
        ui,
        pos2(picture.min.x + 3.0, middle),
        Align2::LEFT_CENTER,
        &number,
        fixed_semibold(12.0),
        ink,
        0.5,
    );
    let mut start = drawn.max.x + 7.0;
    if let Some(dot) = look.dot {
        // As wide as a slide's lamp in the Show view, with the same room at its sides.
        let room = kit::SLIDE_LAMP_ROOM;
        ui.painter().circle_filled(pos2(start + room + kit::SLIDE_LAMP / 2.0, middle), kit::SLIDE_LAMP / 2.0, dot);
        start += room + kit::SLIDE_LAMP + room + 7.0;
    }
    let right = picture.max.x - 3.0;
    // Only a strip in sight is measured (a name too long is measured once for each letter cut).
    // A line fits when its letters do, up to where their ink ends.
    let mut whole = None;
    if !look.renaming && ui.is_rect_visible(tile) {
        let lettering = list_name_look(ink);
        let (caption, cut) =
            list_caption(look.name, look.kind, |line| lettering.lay_out(ui, line).mesh_bounds.max.x <= right - start);
        let words = lettering.lay_out(ui, &caption);
        let room = Rect::from_min_max(pos2(start, picture.max.y), pos2(right, tile.max.y));
        ui.painter().with_clip_rect(room).galley(pos2(start, middle - words.size().y / 2.0), words, ink);
        if cut {
            whole = Some(look.kind.map_or_else(|| look.name.to_owned(), |kind| format!("{} \u{b7} {kind}", look.name)));
        }
    }
    response = response.full_name_and_hint(look.hint, whole.as_deref());
    (response, ListPlaces { picture, name: pos2(start, middle), name_right: right })
}

/// Asks for a picture of a slide; see [`ThumbOf`].
pub type Thumb<'t> = dyn FnMut(ThumbOf) -> Option<(TextureId, bool)> + 't;

/// A number that changes when any of `parts` does, to tell when a picture must be drawn again.
pub fn signature(parts: &[&str]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    parts.hash(&mut hasher);
    hasher.finish()
}

/// A small picture of a slide drawn with a theme of its own, in `rect` with round corners: a
/// prop's, or a stage layout's. `key` keeps it apart from other pictures of the same slide, `of` is what
/// the editor's picture of it goes by ([`crate::thumbs::canvas_is_of`]);
/// it is drawn again only when `said` (a [`signature`] of what it shows) is not what it was
/// when it was last drawn, and is black until it is ready.
#[allow(clippy::too_many_arguments)]
pub fn own_picture(
    ui: &egui::Ui,
    thumb: &mut Thumb,
    rect: Rect,
    corner: f32,
    (key, of): (sp_model::Uuid, sp_model::Uuid),
    slide: &sp_model::Slide,
    theme: &sp_model::Theme,
    said: u64,
) {
    let drawn = egui::Id::unique(("own picture drawn", key));
    let again = ui.data(|data| data.get_temp::<u64>(drawn)) != Some(said);
    let kept = sp_model::Slide { id: key, ..slide.clone() };
    ui.painter().rect_filled(rect, corner, Color32::BLACK);
    let shown = thumb(ThumbOf::Own(&kept, of, theme, again));
    // (With none yet it is forgotten already: it is drawn from fresh.)
    ui.data_mut(|data| data.insert_temp(drawn, said));
    if let Some((texture, _)) = shown {
        egui::Image::from_texture((texture, rect.size())).corner_radius(corner).paint_at(ui, rect);
    }
}

/// The find box: typing in it searches the song library (titles first, then the words of the
/// songs) and the Bibles in use (a reference gives its passage, words give verses), with what
/// it finds listed under it by `library_search` in `home.rs`. It holds the
/// search's own words, so Find in the menu, its shortcut and the box are one thing.
fn find_box(ui: &mut egui::Ui, state: &mut HomeState, find: Rect) {
    let id = find_box_id();
    let focused = ui.memory(|memory| memory.has_focus(id));
    // The same pill as the slider's track beside it, so the two match.
    let round = find.height() / 2.0;
    ui.painter().rect_filled(find, round, PANEL);
    let edge = if focused { SELECTED } else { LINE };
    ui.painter().rect_stroke(find, round, Stroke::new(1.0, edge), StrokeKind::Inside);
    // While a search is open the box holds its words; otherwise it is empty.
    let mut none = String::new();
    let open = state.library_search.is_some();
    // A search opened from the menu, by its shortcut, by `/` or by a click types here: the box
    // takes the keyboard before it reads the keys, so what was typed straight after `/`, before
    // the box had drawn with the keyboard, goes into it (the app keeps those keys from the show,
    // `show_key_held_back` in `main.rs`). Asked only when it hasn't the keyboard, as asking
    // interrupts a composition being typed.
    if open && !focused && !state.search_resting && !state.preferences_open {
        ui.memory_mut(|memory| memory.request_focus(id));
    }
    let text = state.library_search.as_mut().map_or(&mut none, |(words, _)| words);
    let inner =
        Rect::from_min_max(pos2(find.min.x + 16.0, find.min.y + 2.0), pos2(find.max.x - 44.0, find.max.y - 2.0));
    // What it says while empty: the usual words, the language's short form where those don't
    // fit, and one word where the language has no short form of its own that fits.
    let find_words = tk("topbar.find", "Find a song, a line, or a verse");
    let font = FontId::proportional(13.0);
    let mut says = within(ui, find_words.0, find_words.1, font.clone(), 0.0, inner.width(), false);
    if spaced(ui, &says, font, TEXT, 0.0).size().x > inner.width() {
        says = t("dash.find_word", "Find").to_owned();
    }
    let field = egui::TextEdit::singleline(text)
        .id(id)
        .hint_text(egui::RichText::new(says).color(TEXT_FAINT))
        .font(FontId::proportional(13.0))
        // At rest after a drop (the keyboard given back to the show) its words step back.
        .text_color_opt(state.search_resting.then_some(TEXT_DIM))
        .background_color(Color32::TRANSPARENT)
        .frame(Frame::new())
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    let response = ui.put(inner, field);
    if !open && response.has_focus() {
        state.library_search = Some((none, 0));
    }
    // A click on the box gives it the keyboard again, with its words, after a drop gave it back.
    if response.has_focus() {
        if response.clicked() {
            state.close_settings();
        }
        state.search_resting = false;
    }
    // The key that finds, at the right end, until the box has the keyboard (and again while it
    // rests after a drop, when `/` gives it the keyboard back).
    if !focused && (!open || state.search_resting) {
        // A small key cap: the key's face, lit along its top, on a black hairline.
        let cap = Rect::from_min_size(pos2(find.max.x - 28.0, find.center().y - 10.0), vec2(20.0, 20.0));
        kit::paint_bar_key(ui.painter(), cap, 5.0, false, None, false, false);
        ui.painter().text(cap.center(), Align2::CENTER_CENTER, "/", fixed(11.0), TEXT_DIM);
    }
    let hint = tf(
        "topbar.find.hint",
        "Find a song by its title or a line of its words, or a Bible passage or verse (press /, or {key})",
        &[("key", &crate::keys::hint_key("F"))],
    );
    response.hint(hint);
    state.find_rect = Some(find);
}

/// The tints of the playlist's and the library's marks in the left column; nothing else has
/// these colours.
const PLAYLIST_TINT: Color32 = Color32::from_rgb(0x8f, 0xb4, 0xff);
const LIBRARY_TINT: Color32 = Color32::from_rgb(0xc3, 0xa6, 0xff);
/// Only these two tints mark a kind, by where a thing lives: songs take the libraries' tint, as
/// songs live in libraries. The Bible and live captions take the ink, so a colour means one
/// thing and the mark's shape and the tag's word say what it is. All read at 11 points on the
/// panel and on a picked row (contrast 7:1 or more).
pub const SONG_TINT: Color32 = LIBRARY_TINT;

/// The mark and tint of a result in the find box: an open book in ink for the Bible, a note in
/// the songs' tint for a song (or a slide of one), and a note in a quieter ink for a song of the
/// song catalog, which lives in no library until it joins one.
pub fn found_look(kind: FoundKind) -> (Icon, Color32) {
    match kind {
        FoundKind::Song => (Icon::Note, SONG_TINT),
        FoundKind::Catalog => (Icon::Note, TEXT_DIM),
        FoundKind::Bible => (Icon::Book, TEXT),
    }
}

/// What a result of the find box is: a song of the library, a song of the song catalog (not
/// the church's until it joins the library), or a Bible passage or verse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoundKind {
    Song,
    Catalog,
    Bible,
}
/// A row under the pointer: a little lighter than the panel, darker than a chosen row.
pub const ROW_HOVER: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x1f);
/// The side of a button that is only its icon, and of the "more" button at the end of a row.
pub const ICON_BUTTON: f32 = 28.0;
pub const MORE_BUTTON: f32 = 26.0;
/// How tall a row of the left column's list is at least (one line of title), and a row of the
/// chooser.
const LIST_ROW: f32 = 42.0;
const CHOOSER_ROW: f32 = 36.0;
/// How far a "more" button's edge stands from the end of its row, and from what is before it.
pub const MORE_EDGE: f32 = 4.0;

/// A small capital label in the fixed-width face, as sections and strips are headed.
pub fn cap(ui: &egui::Ui, at: egui::Pos2, anchor: Align2, text: &str, ink: Color32) -> Rect {
    let look = Lettering::cap(ink);
    paint_spaced(ui, at, anchor, &text.to_uppercase(), look.font, ink, look.spacing)
}

/// A button that is only its icon: lighter under the pointer, and drawn at `strength` (1 for
/// full) until the pointer is on it. `on` gives it the lighter grey of a choice that is on.
pub fn icon_button(ui: &egui::Ui, rect: Rect, id: egui::Id, icon: Icon, strength: f32, on: bool) -> egui::Response {
    let response = ui.interact(rect, id, Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let hot = response.hovered() || open;
    if on {
        ui.painter().rect_filled(rect, RADIUS, SELECTED);
    } else if hot {
        ui.painter().rect_filled(rect, RADIUS, BUTTON);
    }
    let ink = if hot || on { TEXT } else { TEXT_DIM.gamma_multiply(strength) };
    icons::paint(ui.painter(), icon, Rect::from_center_size(rect.center(), egui::Vec2::splat(14.0)), ink);
    response
}

/// The "more" button at the end of a row, a strip or a bar: three dots, always there at half
/// strength and full when the pointer is `near` (over its row). It opens what a right-click
/// on the row opens.
pub fn more_button(ui: &egui::Ui, rect: Rect, id: egui::Id, near: bool) -> egui::Response {
    icon_button(ui, rect, id, Icon::More, if near { 1.0 } else { 0.5 }, false).hint(t("left.more", "More"))
}

/// The dot that says a thing is on the screens: orange, with a faint ring round it.
pub fn paint_tally(painter: &egui::Painter, centre: egui::Pos2) {
    painter.circle_filled(centre, 7.0, TALLY.gamma_multiply(0.25));
    painter.circle_filled(centre, 4.0, TALLY);
}

/// The room a labelled button's mark takes before its words.
const LABEL_MARK: f32 = 12.0 + 7.0;

/// A labelled button's words, as it sets them.
fn labelled_button_words(ui: &egui::Ui, label: &str) -> Arc<egui::Galley> {
    ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(12.5), TEXT)
}

/// A flat button with its words in the middle and an icon before them if one is given. `on`
/// gives it the lighter grey of a choice that is on.
pub fn labelled_button(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    label: &str,
    icon: Option<Icon>,
    on: bool,
) -> egui::Response {
    let response = ui.interact(rect, id, Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, 9.0, SELECTED);
        painter.rect_stroke(rect, 9.0, Stroke::new(1.0, ON_EDGE), StrokeKind::Inside);
    } else {
        painter.rect_filled(rect, 9.0, if response.hovered() || open { BUTTON_HOVER } else { BUTTON });
    }
    let words = labelled_button_words(ui, label);
    let mark = if icon.is_some() { LABEL_MARK } else { 0.0 };
    let left = rect.center().x - (words.size().x + mark) / 2.0;
    if let Some(icon) = icon {
        icons::paint(painter, icon, Rect::from_center_size(pos2(left + 6.0, rect.center().y), vec2(12.0, 12.0)), TEXT);
    }
    painter.galley(pos2(left + mark, rect.center().y - words.size().y / 2.0), words, TEXT);
    response
}

/// A segmented switch whose pills share `track`'s width evenly, the chosen one the lighter
/// grey. Returns the choice clicked.
pub fn even_switch(
    ui: &egui::Ui,
    salt: &str,
    track: Rect,
    labels: &[&str],
    hints: &[&str],
    chosen: Option<usize>,
    font: FontId,
) -> Option<usize> {
    const BETWEEN: f32 = 2.0;
    const INSET: f32 = 3.0;
    ui.painter().rect_filled(track, track.height() / 2.0, CARD);
    // Evenly shared, unless a choice's words need more than their share (as with tab_switch).
    let room = track.width() - 2.0 * INSET - BETWEEN * labels.len().saturating_sub(1) as f32;
    let widths = shared_widths(room, &even_switch_needs(ui, labels, &font));
    let reach = ((LEAST_CLICK - (track.height() - 2.0 * INSET)) / 2.0).max(0.0);
    let mut clicked = None;
    let mut across = track.min.x + INSET;
    for (index, label) in labels.iter().enumerate() {
        let corner = pos2(across, track.min.y + INSET);
        across += widths[index] + BETWEEN;
        let cell = Rect::from_min_size(corner, vec2(widths[index], track.height() - 2.0 * INSET));
        let mut response =
            ui.interact(cell.expand2(vec2(0.0, reach)), ui.scope_id().with((salt, index)), Sense::click());
        let on = chosen == Some(index);
        paint_pill(ui.painter(), cell, on, false);
        let ink = if on || response.hovered() { TEXT } else { TEXT_DIM };
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, *label, font.clone(), ink);
        if let Some(hint) = hints.get(index) {
            response = response.hint(*hint);
        }
        if response.clicked() {
            clicked = Some(index);
        }
    }
    clicked
}

/// What each choice of an [`even_switch`] needs: its words and the room either side of them.
fn even_switch_needs(ui: &egui::Ui, labels: &[&str], font: &FontId) -> Vec<f32> {
    labels.iter().map(|label| widest(ui, &[*label], font) + 2.0 * TAB_PAD).collect()
}

/// Whether `labels` fit an [`even_switch`] in `track` with the room either side of each, so a
/// place can use its short forms when they don't.
pub fn even_switch_fits(ui: &egui::Ui, track: Rect, labels: &[&str], font: &FontId) -> bool {
    let room = track.width() - 2.0 * 3.0 - 2.0 * labels.len().saturating_sub(1) as f32;
    even_switch_needs(ui, labels, font).iter().sum::<f32>() <= room
}

/// What one row of the left column's list shows.
#[derive(Default)]
struct ListRow<'a> {
    /// The item's number in the playlist, in the fixed-width face at the left.
    number: Option<usize>,
    title: &'a str,
    /// The title is being retyped in place: the row keeps the height its title gives it, but
    /// the title is not drawn (the field is).
    renaming: bool,
    /// A small word after the title, in capitals (the library a song is in).
    tag: Option<&'a str>,
    /// The open item or song: the lighter row, its title heavier.
    chosen: bool,
    /// One of several picked out: the lighter row of what is chosen (never orange), the title
    /// as it was.
    lit: bool,
    /// On the screens now: its number is orange and the tally dot shows.
    live: bool,
    /// What it names has gone, or it is a place kept for something to come.
    faint: bool,
    /// The mark of its kind, at the right (a passage, a video…), where the tally dot goes.
    icon: Option<Icon>,
    /// A small number at the right (how many slides a song has).
    count: Option<usize>,
    /// The theme version a playlist item shows in, as a small pill on a second line under its
    /// title, and whether it is lit: the item on screen in that version.
    version: Option<(&'a str, bool)>,
    /// Just dropped into: how its flash looks now, over the row and under its words.
    flash: Option<Flash>,
    /// What a click on it does, for Quick Help (under its whole title when that is cut short).
    hint: &'a str,
    /// A line of its words, said under its title while the pointer rests on it: where the filter
    /// found what is typed.
    line: Option<&'a str>,
}

/// How far apart a title's lines are, and the room above and below them in a row.
const TITLE_LINE: f32 = 17.0;
const ROW_PAD: f32 = 7.0;
/// The most lines a title takes.
const TITLE_LINES: usize = 2;
/// The version's pill under the title block: the gap, then the pill.
const PILL_GAP: f32 = 3.0;
const PILL_HEIGHT: f32 = 15.0;
/// A one-line row with a version's pill keeps the height it had before titles could take two
/// lines (the design measures it so); two lines with a pill are built from their parts.
const ROW_WITH_PILL: f32 = 46.2;

/// Where a row's small tag goes, after the title.
#[derive(Clone, Copy, Debug, PartialEq)]
enum TagPlace {
    /// After the title's last line, this far from the title's left.
    After(f32),
    /// On a line of its own under a title of one line.
    OwnLine,
    /// Nowhere on the row: in its hover text, after the title.
    Hover,
}

/// How a row's title and tag lie in the room it has, worked out once for both measuring the row
/// and drawing it.
struct RowShape {
    /// The title as the row shows it: in the heavier face when it is the open one, otherwise in
    /// the plain face broken at the places the heavier face breaks it, so choosing a row never
    /// moves a word.
    title: Arc<egui::Galley>,
    /// The lines of the title as the heavy face breaks them.
    lines: Vec<String>,
    tag: Option<(Arc<egui::Galley>, TagPlace)>,
    /// What the row says when the pointer rests on it, if its words don't all show.
    hover: Option<String>,
    /// Where the title starts, from the row's left, and how much room it has.
    left: f32,
    room: f32,
    /// The row's height.
    height: f32,
}

impl RowShape {
    /// How many lines the title block has, a tag on its own line included.
    fn block_lines(&self) -> usize {
        self.lines.len() + usize::from(matches!(self.tag, Some((_, TagPlace::OwnLine))))
    }

    /// The title block's height, the version's pill under it included.
    fn block_height(&self, pill: bool) -> f32 {
        self.block_lines() as f32 * TITLE_LINE + if pill { PILL_GAP + PILL_HEIGHT } else { 0.0 }
    }
}

/// How wide and high the mark of a row's kind is, at its right.
const KIND_MARK: f32 = 16.0;

/// The mark of a service list's row, by what the row is: none for a song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    Song,
    Passage,
    Video,
    Picture,
    MediaPlaylist,
    Place,
}

fn kind_mark(kind: RowKind) -> Option<Icon> {
    match kind {
        RowKind::Song => None,
        RowKind::Passage => Some(Icon::KindPassage),
        RowKind::Video => Some(Icon::KindVideo),
        RowKind::Picture => Some(Icon::KindPicture),
        RowKind::MediaPlaylist => Some(Icon::KindPlaylist),
        RowKind::Place => Some(Icon::KindPlace),
    }
}

/// What a kind's mark says when the pointer rests on it (nothing for a mark of another list).
fn kind_words(mark: Icon) -> &'static str {
    match mark {
        Icon::KindPassage => t("left.mark.passage", "A Bible passage"),
        Icon::KindVideo => t("left.mark.video", "A video"),
        Icon::KindPicture => t("left.mark.picture", "A picture"),
        Icon::KindPlaylist => t("left.mark.media_playlist", "A media playlist, played in turn"),
        Icon::KindPlace => t("left.mark.place", "An empty place"),
        _ => "",
    }
}

/// The colour of a row's kind mark: the dim ink, the full ink on the open row and on the row on
/// screen, and fainter when what the row names has gone.
fn kind_ink(look: &ListRow) -> Color32 {
    if look.chosen || look.live {
        TEXT
    } else if look.faint && look.icon != Some(Icon::KindPlace) {
        TEXT_DIM.gamma_multiply(0.45)
    } else {
        TEXT_DIM
    }
}

/// Lays out a row's words for a row `width` wide: the room for the title is what is left between
/// the number at the left, and the "more" button and the kind's mark, the dot or the count at
/// the right.
fn row_shape(ctx: &egui::Context, look: &ListRow, width: f32) -> RowShape {
    let left = 10.0 + if look.number.is_some() { 28.0 + 10.0 } else { 0.0 };
    let mut right = width - MORE_EDGE - MORE_BUTTON - MORE_EDGE;
    // A row without a number has the dot where a count goes; its room is the same either way,
    // so the title breaks where it did when the song goes on screen.
    let reserve = if look.number.is_none() && look.count.is_some_and(|count| count > 0) {
        let count = look.count.unwrap_or(0).to_string();
        let words = ctx.fonts_mut(|fonts| fonts.layout_no_wrap(count, fixed(11.0), Color32::WHITE));
        (words.size().x + 8.0).max(16.0)
    } else if look.number.is_none() && look.live {
        16.0
    } else if look.icon.is_some() {
        14.0 + 8.0
    } else {
        0.0
    };
    right -= reserve;
    let room = (right - left).max(10.0);
    let (heavy_face, ink) = if look.faint {
        (false, TEXT_FAINT.gamma_multiply(0.7))
    } else if look.chosen {
        (true, TEXT)
    } else {
        (false, TEXT_DIM)
    };
    let mut job = egui::text::LayoutJob::single_section(
        look.title.to_owned(),
        egui::TextFormat { font_id: semibold(13.5), color: ink, line_height: Some(TITLE_LINE), ..Default::default() },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: room,
        max_rows: TITLE_LINES,
        break_anywhere: false,
        overflow_character: Some('\u{2026}'),
    };
    let heavy = ctx.fonts_mut(|fonts| fonts.layout_job(job));
    let lines: Vec<String> = if heavy.rows.is_empty() {
        vec![String::new()]
    } else {
        heavy.rows.iter().map(|row| row.text().trim_end().to_owned()).collect()
    };
    let cut = heavy.elided;
    // The same lines in the plain face, each ending where the heavy face ends it.
    let mut plain_job = egui::text::LayoutJob::single_section(
        lines.join("\n"),
        egui::TextFormat {
            font_id: FontId::proportional(13.5),
            color: ink,
            line_height: Some(TITLE_LINE),
            ..Default::default()
        },
    );
    plain_job.wrap.max_width = f32::INFINITY;
    let title_galley = if heavy_face { heavy.clone() } else { ctx.fonts_mut(|fonts| fonts.layout_job(plain_job)) };
    let last_width = heavy.rows.last().map_or(0.0, |row| row.row.size.x);
    let tag = look.tag.filter(|_| !look.renaming).map(|tag| {
        let galley = spaced_in(ctx, &tag.to_uppercase(), fixed_semibold(11.0), TEXT_FAINT, 0.6);
        let place = if last_width + 8.0 + galley.size().x <= room {
            TagPlace::After(last_width + 8.0)
        } else if lines.len() < TITLE_LINES {
            TagPlace::OwnLine
        } else {
            TagPlace::Hover
        };
        (galley, place)
    });
    let hover = match (&tag, look.tag) {
        (Some((_, TagPlace::Hover)), Some(tag)) => Some(format!("{} \u{b7} {tag}", look.title)),
        _ if cut => Some(look.title.to_owned()),
        _ => None,
    };
    let hover = match look.line {
        Some(line) => Some(format!("{}\n{line}", hover.as_deref().unwrap_or(look.title))),
        None => hover,
    };
    let mut shape = RowShape { title: title_galley, lines, tag, hover, left, room, height: LIST_ROW };
    let pill = look.version.is_some();
    shape.height = if pill && shape.block_lines() == 1 {
        ROW_WITH_PILL
    } else {
        LIST_ROW.max(2.0 * ROW_PAD + shape.block_height(pill))
    };
    shape
}

/// Where a row's title block (its lines, a tag on a line of its own, the version's pill),
/// `block` high, starts: in the middle of the row, a half pixel high. The field that renames a
/// placeholder puts its words where this puts the title's.
fn title_top(row: Rect, block: f32) -> f32 {
    row.center().y - block / 2.0 - 0.5
}

/// Draws one row of the left column's list: 42 high with a title of one line, 48 with two (or
/// a tag on its own line), taller with a version's pill. Returns its response and where its
/// "more" button goes (the caller makes the button after, so that it takes its own clicks).
fn list_row(ui: &mut egui::Ui, look: &ListRow) -> (egui::Response, Rect) {
    let shape = row_shape(ui.ctx(), look, ui.available_width());
    let (row, mut response) = ui.allocate_exact_size(vec2(ui.available_width(), shape.height), Sense::click_and_drag());
    let more = Rect::from_center_size(
        pos2(row.max.x - MORE_EDGE - MORE_BUTTON / 2.0, row.center().y),
        egui::Vec2::splat(MORE_BUTTON),
    );
    if !ui.is_rect_visible(row) {
        return (response, more);
    }
    response = response.full_name_and_hint(look.hint, shape.hover.as_deref());
    let painter = ui.painter();
    if look.chosen || look.lit {
        painter.rect_filled(row, RADIUS, CARD);
    } else if response.hovered() {
        painter.rect_filled(row, RADIUS, ROW_HOVER);
    }
    if let Some(flash) = look.flash {
        painter.add(egui::epaint::RectShape::new(row, RADIUS, flash.fill, flash.edge, StrokeKind::Inside));
    }
    if let Some(number) = look.number {
        let cell = Rect::from_min_size(pos2(row.min.x + 10.0, row.center().y - 12.8), vec2(28.0, 25.6));
        painter.rect_filled(cell, 4.0, CARD);
        let ink = if look.live {
            TALLY
        } else if look.chosen {
            TEXT
        } else {
            TEXT_FAINT
        };
        paint_spaced(ui, cell.center(), Align2::CENTER_CENTER, &format!("{number:02}"), fixed(19.0), ink, -0.8);
    }
    let left = row.min.x + shape.left;
    // From the right: the "more" button, then the tally dot, the kind's mark or the count. A
    // numbered row (a playlist's item) says it is on screen by its orange number alone, so it
    // keeps its kind's mark; a row without a number has the dot.
    let right = more.min.x - MORE_EDGE;
    if look.live && look.number.is_none() {
        paint_tally(ui.painter(), pos2(right - 4.0, row.center().y));
    } else if let Some(icon) = look.icon {
        let mark = Rect::from_center_size(pos2(right - KIND_MARK / 2.0, row.center().y), egui::Vec2::splat(KIND_MARK));
        icons::paint(ui.painter(), icon, mark, kind_ink(look));
        // Only hovering: a click on the mark is still a click on the row.
        ui.interact(mark, response.id.with("kind"), Sense::hover()).status(kind_words(icon));
    } else if let Some(count) = look.count.filter(|count| *count > 0) {
        ui.painter().text(
            pos2(right, row.center().y),
            Align2::RIGHT_CENTER,
            count.to_string(),
            fixed(11.0),
            TEXT_FAINT,
        );
    }
    let ink = if look.faint {
        TEXT_FAINT.gamma_multiply(0.7)
    } else if look.chosen {
        TEXT
    } else {
        TEXT_DIM
    };
    let pill = look.version.is_some();
    let top = title_top(row, shape.block_height(pill));
    let painter = ui.painter().with_clip_rect(row);
    if !look.renaming {
        painter.galley(pos2(left, top), shape.title.clone(), ink);
    }
    let lines = shape.lines.len() as f32;
    if let Some((galley, place)) = &shape.tag {
        let at = match place {
            TagPlace::After(x) => Some(pos2(left + x, top + (lines - 0.5) * TITLE_LINE - galley.size().y / 2.0)),
            TagPlace::OwnLine => Some(pos2(left, top + (lines + 0.5) * TITLE_LINE - galley.size().y / 2.0)),
            TagPlace::Hover => None,
        };
        if let Some(at) = at {
            painter.galley(at, galley.clone(), TEXT_FAINT);
        }
    }
    if let Some((name, lit)) = look.version {
        let (ink, fill, edge) = if lit {
            (TALLY, TALLY.gamma_multiply(0.16), TALLY.gamma_multiply(0.45))
        } else {
            (TEXT_DIM, Color32::TRANSPARENT, LINE)
        };
        let galley = spaced(ui, &name.to_uppercase(), fixed_semibold(10.0), ink, 0.5);
        let pill = Rect::from_min_size(
            pos2(left, top + shape.block_lines() as f32 * TITLE_LINE + PILL_GAP),
            vec2((galley.size().x + 10.0).min(shape.room), PILL_HEIGHT),
        );
        painter.rect_filled(pill, 4.0, fill);
        painter.rect_stroke(pill, 4.0, Stroke::new(1.0, edge), StrokeKind::Inside);
        painter.galley(pos2(pill.min.x + 5.0, pill.center().y - galley.size().y / 2.0), galley, ink);
    }
    (response, more)
}

/// How tall each song's row is in the song list and where each starts, kept from frame to
/// frame. Only the rows in view are laid out to know it: one that hasn't been in view since the
/// list took its width counts as a row of one line, until it comes into view.
#[derive(Default, Clone)]
struct SongRowHeights {
    width: f32,
    list: Option<Arc<crate::kept::SongList>>,
    /// The height of each song's row laid out so far, by the song's place among the songs.
    known: HashMap<usize, f32>,
    /// Where each row starts, from the top of the list, and at the end where the list ends.
    tops: Vec<f32>,
}

impl SongRowHeights {
    /// The heights of this list's rows, this wide.
    fn follow(&mut self, list: &Arc<crate::kept::SongList>, width: f32) {
        let same_width = self.width.to_bits() == width.to_bits();
        if !same_width {
            self.width = width;
            self.known.clear();
        }
        if !same_width || !self.list.as_ref().is_some_and(|had| Arc::ptr_eq(had, list)) {
            self.list = Some(Arc::clone(list));
            self.place();
        }
    }

    /// Works out where each row starts.
    fn place(&mut self) {
        self.tops.clear();
        let mut at = 0.0;
        for song in self.list.iter().flat_map(|list| &list.shown) {
            self.tops.push(at);
            at += self.known.get(song).copied().unwrap_or(LIST_ROW);
        }
        self.tops.push(at);
    }

    /// Lays out the rows that show with the list scrolled to `offset` in `high`, and says whether
    /// any was of another height than counted: the rows after it have then moved.
    fn lay_out(&mut self, ctx: &egui::Context, show: &Show, offset: f32, high: f32) -> bool {
        let Some(list) = self.list.clone() else { return false };
        let (first, end) = self.in_view(offset, high);
        let mut moved = false;
        for (row, at) in list.shown.iter().enumerate().take(end).skip(first) {
            let Some(song) = show.presentations().get(*at) else { continue };
            let look = ListRow {
                title: song.title.as_str(),
                tag: list.tag(row),
                count: Some(song.slide_count()),
                ..ListRow::default()
            };
            let height = row_shape(ctx, &look, self.width).height;
            let counted = self.known.insert(*at, height).unwrap_or(LIST_ROW);
            moved |= counted.to_bits() != height.to_bits();
        }
        if moved {
            self.place();
        }
        moved
    }

    /// The rows that show with the list scrolled to `offset` in `high` (see [`rows_in_view`]).
    fn in_view(&self, offset: f32, high: f32) -> (usize, usize) {
        rows_in_view(&self.tops, Rect::from_min_size(pos2(0.0, offset), vec2(1.0, high)))
    }

    /// Where a row starts and ends.
    fn row(&self, row: usize) -> (f32, f32) {
        let at = |row: usize| self.tops.get(row).copied().unwrap_or_default();
        (at(row), at(row + 1))
    }

    /// Where to scroll the list, which is at `offset` now, with the rows that show there laid out:
    /// to have the row `to` in sight, or, with none, so that the rows in view stay where they are
    /// when the one partly above them turns out taller.
    fn settle(&mut self, ctx: &egui::Context, show: &Show, offset: f32, high: f32, to: Option<usize>) -> f32 {
        let mut offset = offset;
        // Each turn lays out rows not laid out before, or is the last.
        loop {
            if let Some(row) = to {
                let (top, bottom) = self.row(row);
                if top < offset {
                    offset = top;
                } else if bottom > offset + high {
                    offset = bottom - high;
                }
            }
            let (first, _) = self.in_view(offset, high);
            let (top, bottom) = self.row(first);
            if !self.lay_out(ctx, show, offset, high) {
                return offset;
            }
            if to.is_none() && top < offset {
                offset += self.row(first).1 - bottom;
            }
        }
    }
}

/// The rows of a list (starting at `tops`, with where the last ends after them) that a scroll
/// area's `viewport` shows: from the first to the one before the end.
pub(crate) fn rows_in_view(tops: &[f32], viewport: Rect) -> (usize, usize) {
    let rows = tops.len().saturating_sub(1);
    let first = tops.partition_point(|top| *top <= viewport.min.y).saturating_sub(1).min(rows);
    let end = tops[..rows].partition_point(|top| *top < viewport.max.y).max(first);
    (first, end)
}

/// Songs being dragged from the library, by their places among the songs.
#[derive(Clone)]
struct SongDrag(Vec<usize>);

/// Something carried in the window that the left column can take: songs from the song list, a
/// picture or video from the media strip, or a result of the find box. Each lands where files
/// of its kind dropped from the Finder would (`file_drop::DropTarget::takes`), shown the same
/// way: an ink line where it goes in a playlist, an ink outline round a row it goes onto.
#[derive(Clone)]
enum Carried {
    Songs(Vec<usize>),
    Media(usize),
    Found(crate::home::FoundDrag),
}

impl Carried {
    /// What is being carried now, if anything the left column could take.
    fn now(ctx: &egui::Context) -> Option<Carried> {
        use egui::DragAndDrop;
        if let Some(songs) = DragAndDrop::payload::<SongDrag>(ctx) {
            return Some(Carried::Songs(songs.0.clone()));
        }
        if let Some(media) = DragAndDrop::payload::<crate::home::MediaDrag>(ctx) {
            return Some(Carried::Media(media.primary));
        }
        DragAndDrop::payload::<crate::home::FoundDrag>(ctx).map(|found| Carried::Found((*found).clone()))
    }

    /// What it is, for the places it could land.
    fn kind(&self) -> crate::file_drop::Kind {
        use crate::file_drop::Kind;
        match self {
            Carried::Songs(_) => Kind::Song,
            Carried::Media(_) => Kind::Media,
            Carried::Found(found) if found.song.is_some() || found.catalog.is_some() => Kind::Song,
            Carried::Found(_) => Kind::Passage,
        }
    }

    /// Whether it can land on `target`: as a file of its kind can, but not in All Songs, which
    /// has every song already.
    fn lands_on(&self, target: &crate::file_drop::DropTarget) -> bool {
        !matches!(target, crate::file_drop::DropTarget::Library(None)) && target.takes(self.kind())
    }

    /// What a playlist keeps for it, in order.
    fn items(&self, show: &Show, state: &HomeState) -> Vec<crate::service::Item> {
        use crate::service::Item;
        match self {
            Carried::Songs(songs) => songs
                .iter()
                .filter_map(|at| {
                    let (key, song) = (state.song_keys.get(*at)?, show.presentations().get(*at)?);
                    Some(Item::song(key.clone(), song.title.clone()))
                })
                .collect(),
            Carried::Media(at) => show
                .media()
                .get(*at)
                .map(|media| Item::Media { id: media.id, name: media.name.clone() })
                .into_iter()
                .collect(),
            Carried::Found(found) => vec![found.item.clone()],
        }
    }

    /// The songs a library takes from it, by the names they are kept by: a song found with the
    /// find box by the name its item keeps (a catalog song's, the one it is filed under).
    fn song_keys(&self, state: &HomeState) -> Vec<String> {
        match self {
            Carried::Songs(songs) => songs.iter().filter_map(|at| state.song_keys.get(*at).cloned()).collect(),
            Carried::Found(found) => match &found.item {
                crate::service::Item::Song { key, .. } => vec![key.clone()],
                _ => Vec::new(),
            },
            Carried::Media(_) => Vec::new(),
        }
    }

    /// A result of the find box: dropped where it lands, it ends the search.
    fn found(&self) -> Option<&crate::home::FoundDrag> {
        match self {
            Carried::Found(found) => Some(found),
            _ => None,
        }
    }
}

/// Whether what is carried is let go over `area` this frame.
fn let_go_over(ctx: &egui::Context, area: Rect) -> bool {
    ctx.input(|input| input.pointer.any_released() && input.pointer.interact_pos().is_some_and(|at| area.contains(at)))
}

fn media_on_song_row(ui: &egui::Ui, show: &Show, state: &mut HomeState, song: usize, row: Rect) {
    if let Some(drag) = egui::DragAndDrop::payload::<crate::home::MediaDrag>(ui.ctx())
        && !state.app_made(song)
        && ui.rect_contains_pointer(row)
    {
        ui.painter().rect_stroke(row, RADIUS, Stroke::new(2.0, TEXT), StrokeKind::Inside);
        if let_go_over(ui.ctx(), row) {
            egui::DragAndDrop::clear_payload(ui.ctx());
            crate::home::append_media_slides(state, show, song, &drag);
        }
    }
}

/// What is carried over `response` (a row it could be dropped on): `Some(true)` when it lands
/// there, which an ink outline shows, `Some(false)` when it doesn't, which the pointer shows;
/// `None` with nothing carried, or the pointer elsewhere.
fn carried_over(response: &egui::Response, target: &crate::file_drop::DropTarget) -> Option<bool> {
    let carried = Carried::now(&response.ctx).filter(|_| response.contains_pointer())?;
    let lands = carried.lands_on(target);
    if !lands {
        response.ctx.set_cursor_icon(egui::CursorIcon::NoDrop);
    }
    Some(lands)
}

/// What is let go over `response` (a row) this frame, when it lands there. It is taken: nothing
/// else can take it after.
fn dropped_on(response: &egui::Response, target: &crate::file_drop::DropTarget) -> Option<Carried> {
    let carried = Carried::now(&response.ctx).filter(|carried| carried.lands_on(target))?;
    let released = response.contains_pointer() && response.ctx.input(|input| input.pointer.any_released());
    released.then(|| {
        egui::DragAndDrop::clear_payload(&response.ctx);
        carried
    })
}

/// Adds songs (by the names they are kept by) to a library, each once. Returns how many were
/// not in it already.
fn add_to_library(state: &mut HomeState, id: sp_model::Uuid, keys: &[String]) -> usize {
    let Some(library) = state.libraries.iter_mut().find(|library| library.id == id) else { return 0 };
    let mut added = 0;
    for key in keys {
        if !library.has(key) {
            library.toggle(key);
            added += 1;
        }
    }
    if added > 0 {
        state.libraries_changed = true;
    }
    added
}

/// A result of the find box (`found`) has been dropped on a playlist in the chooser (`index`
/// among the playlists) and added at its end, `again` when it was in it already. The search
/// stays, for the next one (its box has given the keyboard back), and nothing is opened: with
/// the chooser over the list, the notices say where it went ("Added Joy to Sunday again." when it
/// was there already). A song of the song catalog that went in joins the library.
fn found_added_to_playlist(state: &mut HomeState, index: usize, again: bool, found: &crate::home::FoundDrag) {
    crate::home::found_placed(state, found);
    let name = found.name.as_str();
    let Some(playlist) = state.services.list.get(index) else { return };
    let list = playlist.name.clone();
    let said = match said_again(&[name], 1, &list).filter(|_| again) {
        Some(again) => again,
        None => tf("left.added", "Added {item} to {list}.", &[("item", name), ("list", &list)]),
    };
    state.notices.info(said);
}

/// A song found with the find box (`found`) has been dropped on a library (`added` to it, or
/// there already): the search stays, for the next one (its box has given the keyboard back),
/// and the notices say where it went (or a cue that it was there). A song of the song catalog that went in joins the library.
fn found_added_to_library(state: &mut HomeState, id: sp_model::Uuid, added: bool, found: &crate::home::FoundDrag) {
    if added {
        crate::home::found_placed(state, found);
    }
    let name = found.name.as_str();
    let library = state.libraries.iter().find(|library| library.id == id).map_or_else(String::new, |l| l.name.clone());
    if added {
        state.notices.info(tf("left.added", "Added {item} to {list}.", &[("item", name), ("list", &library)]));
    } else {
        state.notices.refuse(tf(
            "left.already_in",
            "{item} is already in {list}.",
            &[("item", name), ("list", &library)],
        ));
    }
}

/// How the row of an item just dropped into looks at a moment of its flash: what lies over the
/// row, the line inside its edge, and in how many seconds it changes next (0: at every frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flash {
    pub fill: Color32,
    pub edge: Stroke,
    pub again: f64,
}

/// How long the row of an item just dropped into flashes, and for how long of that it holds
/// before it fades.
const FLASH_FOR: f64 = 1.2;
const FLASH_HOLD: f64 = 0.4;

/// How the row looks `age` seconds after the drop; `None` once it is over. The orange at 30%
/// over the row with a 1-point orange line inside its edge, held, then fading out evenly. (It
/// has no form for less motion until the app has such a setting.)
pub fn drop_flash(age: f64) -> Option<Flash> {
    if !(0.0..FLASH_FOR).contains(&age) {
        return None;
    }
    let (strength, again) =
        if age < FLASH_HOLD { (1.0, FLASH_HOLD - age) } else { ((FLASH_FOR - age) / (FLASH_FOR - FLASH_HOLD), 0.0) };
    let strength = strength as f32;
    Some(Flash {
        fill: TALLY.gamma_multiply(0.3 * strength),
        edge: Stroke::new(1.0, TALLY.gamma_multiply(strength)),
        again,
    })
}

/// What is carried beside the pointer while it is dragged: its name (or how many), on a small
/// grey chip, until it is dropped. Long words are cut short with …, and near the window's right
/// edge the chip goes on the pointer's left, so all of it shows.
pub fn paint_carried(ctx: &egui::Context, words: &str) {
    let Some(at) = ctx.pointer_latest_pos() else { return };
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("carried")));
    let format = egui::TextFormat { font_id: semibold(12.5), color: Color32::WHITE, ..Default::default() };
    let mut job = egui::text::LayoutJob::single_section(words.to_owned(), format);
    job.wrap =
        egui::text::TextWrapping {
            max_width: 300.0, max_rows: 1, break_anywhere: true, overflow_character: Some('…')
        };
    let text = painter.layout_job(job);
    let mut chip = Rect::from_min_size(at + vec2(14.0, 10.0), text.size() + vec2(18.0, 10.0));
    if chip.max.x > ctx.content_rect().max.x - 4.0 {
        chip = chip.translate(vec2(-(chip.width() + 28.0), 0.0));
    }
    painter.rect_filled(chip, 8.0, SELECTED);
    painter.rect_stroke(chip, 8.0, Stroke::new(1.0, Color32::from_white_alpha(30)), StrokeKind::Inside);
    painter.galley(chip.min + vec2(9.0, 5.0), text, Color32::WHITE);
}

/// Where among a list's `rows` (top to bottom) a row dragged with the pointer at `y` would go:
/// how many rows are above that place, by which half of a row the pointer is over.
pub fn drop_slot(rows: &[Rect], y: f32) -> usize {
    rows.iter().filter(|row| row.center().y < y).count()
}

/// Whether a row dragged in a list was let go this frame, to go where the ink line is. A drag
/// that Escape stopped was not: egui ends it without the button being let go, and nothing moves.
pub fn drag_let_go(response: &egui::Response) -> bool {
    response.drag_stopped() && response.ctx.input(|input| input.pointer.any_released())
}

/// While rows of a list are dragged to another place in it, as the playlist's items are: those
/// being moved (`moving`, by their place among `rows`) go faint where they are, washed with the
/// colour the list lies on (`ground`), and an ink line shows where they would go (`slot`, from
/// `drop_slot`), midway between two rows.
pub fn paint_rows_moving(
    painter: &egui::Painter,
    rows: &[Rect],
    moving: impl Fn(usize) -> bool,
    slot: usize,
    ground: Color32,
) {
    paint_moving(painter, rows, moving, slot, ground);
}

/// Where among tiles laid in rows (left to right, row under row) one dragged with the pointer
/// at `at` would go, and where the ink line stands for it. The row is the one the pointer is
/// in (the nearest, above the first or below the last); the place in it is by which half of a
/// tile the pointer is over. At a wrap the same place can be shown two ways, after the last
/// tile of a row or before the first of the next: the line is on whichever the pointer is over.
/// Returns how many tiles are before that place, and the line (none with no tiles).
pub fn drop_slot_in_rows(tiles: &[Rect], at: egui::Pos2) -> (usize, Option<Rect>) {
    let Some(first) = tiles.first() else { return (0, None) };
    // Each row: where it starts among the tiles, and how many it has (rows share their tops).
    let mut rows: Vec<(usize, usize)> = Vec::new();
    for (place, tile) in tiles.iter().enumerate() {
        match rows.last_mut() {
            Some((start, count)) if (tiles[*start].min.y - tile.min.y).abs() < 0.5 => *count += 1,
            _ => rows.push((place, 1)),
        }
    }
    let middle = |row: &(usize, usize)| tiles[row.0].center().y;
    let (start, count) = rows
        .iter()
        .copied()
        .min_by(|a, b| (middle(a) - at.y).abs().total_cmp(&(middle(b) - at.y).abs()))
        .unwrap_or((0, tiles.len()));
    let row = &tiles[start..start + count];
    let before = row.iter().filter(|tile| tile.center().x < at.x).count();
    let x = match (before.checked_sub(1).and_then(|left| row.get(left)), row.get(before)) {
        (Some(left), Some(right)) => (left.max.x + right.min.x) / 2.0,
        (None, Some(right)) => right.min.x - MEDIA_TILE_APART / 2.0,
        (Some(left), None) => left.max.x + MEDIA_TILE_APART / 2.0,
        (None, None) => first.min.x,
    };
    let line =
        Rect::from_min_max(pos2(x - TILE_INK_LINE / 2.0, row[0].min.y), pos2(x + TILE_INK_LINE / 2.0, row[0].max.y));
    (start + before, Some(line))
}

/// The tiles being moved in the media section show at 35%, and the ink line stands where they
/// would go (`line`, from [`drop_slot_in_rows`]).
pub fn paint_tiles_moving_in_rows(
    painter: &egui::Painter,
    tiles: &[Rect],
    moving: impl Fn(usize) -> bool,
    line: Option<Rect>,
    ground: Color32,
) {
    for (at, tile) in tiles.iter().enumerate() {
        if moving(at) {
            painter.rect_filled(tile.expand(3.0), RADIUS, ground.gamma_multiply(1.0 - TILE_MOVING_SHOWS));
        }
    }
    if let Some(line) = line {
        painter.rect_filled(line, 2.0, TEXT);
    }
}

/// How wide the ink line between the media section's tiles is, and how much of a tile being
/// moved still shows.
pub const TILE_INK_LINE: f32 = 3.0;
const TILE_MOVING_SHOWS: f32 = 0.35;

/// The rows being moved go faint, and the ink line goes between the two either side of `slot`.
fn paint_moving(painter: &egui::Painter, rows: &[Rect], moving: impl Fn(usize) -> bool, slot: usize, ground: Color32) {
    for (at, row) in rows.iter().enumerate() {
        if moving(at) {
            painter.rect_filled(*row, RADIUS, ground.gamma_multiply(0.6));
        }
    }
    let at = match (slot.checked_sub(1).and_then(|before| rows.get(before)), rows.get(slot)) {
        (Some(before), Some(after)) => (before.max.y + after.min.y) / 2.0,
        (None, Some(after)) => after.min.y,
        (Some(before), None) => before.max.y,
        (None, None) => return,
    };
    let Some(first) = rows.first() else { return };
    painter.line_segment([pos2(first.min.x + 4.0, at), pos2(first.max.x - 4.0, at)], Stroke::new(2.0, TEXT));
}

/// The left column: a small label saying whether a playlist or a library is listed, the name
/// of the one that is (which opens the chooser of playlists and libraries), its items or
/// songs, and at the foot what adds to it and a filter.
pub fn library(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, commands: &mut Vec<Command>) {
    let frame = column_frame(Column::Left).inner_margin(egui::Margin { left: 10, right: 10, top: 16, bottom: 12 });
    let panel = egui::Panel::left("library")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(column_outer(LEFT_WIDTH))
        .frame(frame);
    let shown = panel.show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let width = ui.available_width();
        // The label, with the button that brings songs and slides in.
        let (head, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
        let label = if state.playlist_open { t("left.playlist", "Playlist") } else { t("left.library", "Library") };
        cap(ui, pos2(head.min.x + 8.0, head.min.y + 14.0), Align2::LEFT_CENTER, label, TEXT_DIM);
        let place =
            Rect::from_min_size(pos2(head.max.x - 8.0 - ICON_BUTTON, head.min.y), egui::Vec2::splat(ICON_BUTTON));
        if icon_button(ui, place, ui.scope_id().with("import"), Icon::Import, 1.0, false)
            .hint(t("left.import", "Import files"))
            .clicked()
        {
            state.menu_asked = Some(crate::menubar::Action::Import);
        }
        // The name of what is listed: a click opens the chooser, or puts it away.
        let (row, name) = ui.allocate_exact_size(vec2(width, 39.6), Sense::click());
        let middle = row.min.y + 16.8;
        let (icon, tint) =
            if state.playlist_open { (Icon::Playlist, PLAYLIST_TINT) } else { (Icon::Library, LIBRARY_TINT) };
        icons::paint(
            ui.painter(),
            icon,
            Rect::from_center_size(pos2(row.min.x + 16.0, middle), vec2(16.0, 16.0)),
            tint,
        );
        let chevron = Rect::from_center_size(pos2(row.max.x - 8.0 - 6.5, middle), vec2(13.0, 13.0));
        let arrow = if state.chooser_open { Icon::ChevronUp } else { Icon::ChevronDown };
        icons::paint(ui.painter(), arrow, chevron, if name.hovered() { TEXT } else { TEXT_FAINT });
        let ink = if state.chooser_open { TEXT_DIM } else { TEXT };
        let clip = Rect::from_min_max(pos2(row.min.x + 32.0, row.min.y), pos2(chevron.min.x - 8.0, row.max.y));
        // All Songs is the app's own words, so in a language where they are long it has a short
        // form; a library or playlist is a name of content and is cut short with "…" to fit,
        // and shown whole on hover.
        let title = if !state.playlist_open
            && state.library_shown.and_then(|id| state.libraries.iter().find(|library| library.id == id)).is_none()
        {
            within(ui, "left.all_presentations", "All Presentations", title(19.0), -0.38, clip.width(), false)
        } else {
            source_name(state)
        };
        let galley = spaced_within(ui, &title, self::title(19.0), ink, -0.38, clip.width());
        let cut = galley.elided;
        ui.painter().with_clip_rect(clip).galley(pos2(clip.min.x, middle - galley.size().y / 2.0), galley, ink);
        if crate::keys::tags_shown(state) {
            let tag_at = Rect::from_min_max(pos2(chevron.min.x - 30.0, name.rect.min.y + 6.0), chevron.max);
            crate::keys::corner_tag(ui.painter(), tag_at, &crate::keys::with_modifier("P"));
        }
        let hint = crate::keys::hint(t("left.choose", "Choose a playlist or a library"), "P", false);
        if name.full_name_and_hint(hint, cut.then_some(title.as_str())).clicked() {
            state.chooser_open = !state.chooser_open;
        }
        // Escape puts it away, unless it ends retyping a name in it, or is for a menu or
        // something else over the window; it clears nothing.
        let retyping = state.renaming_service.is_some() || state.renaming_library.is_some();
        if state.chooser_open
            && !retyping
            && !state.escape_taken_above(ui.ctx())
            && ui.input(|input| input.key_pressed(egui::Key::Escape))
        {
            state.chooser_open = false;
        }
        if state.chooser_open {
            // Only things to open: the list and the foot are put away.
            egui::ScrollArea::vertical().id_salt("chooser").auto_shrink([false, false]).show(ui, |ui| {
                chooser(ui, show, state);
            });
            return;
        }
        left_foot(ui, show, state, commands);
        // While songs from the song list are carried (or song files dragged in from the Finder)
        // the chooser shows above the list, so they can be dropped on a playlist or a library.
        // A result of the find box goes only into the list shown: someone wanting it elsewhere
        // opens that list first (the owner, 2026-11-23).
        let carrying = egui::DragAndDrop::has_payload_of_type::<SongDrag>(ui.ctx());
        if carrying || crate::file_drop::wants_chooser(state) {
            let most = ui.available_height() * 0.6;
            egui::ScrollArea::vertical().id_salt("chooser").max_height(most).show(ui, |ui| {
                chooser(ui, show, state);
            });
            let (line, _) = ui.allocate_exact_size(vec2(width, 9.0), Sense::hover());
            ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1.0, LINE));
        }
        if state.playlist_open {
            playlist_items(ui, show, state, commands);
        } else {
            library_songs(ui, show, state, commands);
        }
    });
    round_corners(ui, column_panel(shown.response.rect, Column::Left));
}

/// The name of what the left column lists: the playlist in front, the library shown, or All
/// Songs.
fn source_name(state: &HomeState) -> String {
    if state.playlist_open {
        return state.services.front().name.clone();
    }
    let library = state.library_shown.and_then(|id| state.libraries.iter().find(|library| library.id == id));
    match library {
        Some(library) if library.name.trim().is_empty() => t("left.untitled", "Untitled").to_owned(),
        Some(library) => library.name.clone(),
        None => t("left.all_presentations", "All Presentations").to_owned(),
    }
}

/// The foot of the left column: for a library the order its songs are listed in, New Song and New
/// Slides, for a playlist Add to playlist; then the filter.
fn left_foot(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, commands: &mut Vec<Command>) {
    let library = !state.playlist_open;
    // With songs and presentations that aren't songs both listed, one kind can be listed alone;
    // with only one kind there is nothing to choose, and the row isn't there.
    let kinds = library && {
        let list = listed_songs(show, state);
        list.songs > 0 && list.songs < list.total
    };
    if !kinds && !state.song_lists.waiting {
        state.list_kind = crate::kept::ListKind::All;
    }
    let row_high = |there: bool| if there { 26.8 + 8.0 } else { 0.0 };
    // A playlist's row for "Ready for the service?" is as tall as a library's Order row, so the
    // foot keeps its height from one to the other.
    let height = 8.0 + row_high(kinds) + row_high(true) + 30.0 + 10.0 + 32.0;
    let foot = egui::Panel::bottom("left foot")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(height)
        .frame(Frame::new());
    foot.show(ui, |ui| {
        let area = ui.max_rect();
        let mut top = area.min.y + 8.0;
        if kinds {
            let row = Rect::from_min_size(pos2(area.min.x, top), vec2(area.width(), 26.8));
            let label =
                cap(ui, pos2(row.min.x, row.center().y), Align2::LEFT_CENTER, t("left.kind", "Show"), TEXT_DIM);
            let track = Rect::from_min_max(pos2(label.max.x + 8.0, row.min.y), row.max);
            let all = crate::kept::ListKind::ALL;
            let chosen = all.iter().position(|kind| *kind == state.list_kind);
            let labels =
                [t("left.kind.all", "All"), t("left.kind.songs", "Songs"), t("left.kind.other", "Other")];
            let hints = [
                t("left.kind.all.hint", "Every presentation in the library"),
                t("left.kind.songs.hint", "Only the songs: the presentations with words to sing"),
                t(
                    "left.kind.other.hint",
                    "Only what isn\u{2019}t a song: pictures, a PDF\u{2019}s pages, a presentation file\u{2019}s slides, blank slides",
                ),
            ];
            if let Some(at) = even_switch(ui, "list kind", track, &labels, &hints, chosen, FontId::proportional(11.0)) {
                state.list_kind = all[at];
            }
            top += 26.8 + 8.0;
        }
        if library {
            let row = Rect::from_min_size(pos2(area.min.x, top), vec2(area.width(), 26.8));
            let label =
                cap(ui, pos2(row.min.x, row.center().y), Align2::LEFT_CENTER, t("left.order", "Order"), TEXT_DIM);
            let track = Rect::from_min_max(pos2(label.max.x + 8.0, row.min.y), row.max);
            let orders = crate::kept::SongOrder::ALL;
            let chosen = orders.iter().position(|order| *order == state.song_order);
            let hints = [
                t("left.order.listed.hint", "As the library has them"),
                t("left.order.az.hint", "By title"),
                t("left.order.longest.hint", "Those with the most slides first"),
            ];
            let font = FontId::proportional(11.0);
            let usual = [
                t("left.order.listed", "As listed"),
                t("left.order.az", "A\u{2013}Z"),
                t("left.order.longest", "Longest"),
            ];
            // Too long for the row with room round each: the short forms.
            let labels = if even_switch_fits(ui, track, &usual, &font) {
                usual
            } else {
                [
                    ts("left.order.listed", "As listed"),
                    ts("left.order.az", "A\u{2013}Z"),
                    ts("left.order.longest", "Longest"),
                ]
            };
            if let Some(at) = even_switch(ui, "song order", track, &labels, &hints, chosen, font) {
                state.song_order = orders[at];
            }
            top += 26.8 + 8.0;
        }
        let add = Rect::from_min_size(pos2(area.min.x, top), vec2(area.width(), 30.0));
        if library {
            new_keys(ui, add, state);
        } else {
            let button = labelled_button(
                ui,
                add,
                ui.scope_id().with("add to playlist"),
                t("left.add_to_playlist", "Add to playlist"),
                Some(Icon::Plus),
                false,
            );
            let button = button.hint(t(
                "quickhelp.left.add_to_playlist",
                "Add a presentation, a Bible passage, a header, a placeholder or media to this playlist.",
            ));
            egui::Popup::menu(&button).show(|ui| add_to_playlist_menu(ui, show, state, commands));
            let ready = Rect::from_min_size(pos2(area.min.x, top + 30.0 + 8.0), vec2(area.width(), 26.8));
            let id = ui.scope_id().with("ready for the service");
            let button = labelled_button(ui, ready, id, crate::home::ready_name(), Some(Icon::Check), false);
            if button.hint(crate::home::ready_hint()).clicked() {
                state.ready_sheet = crate::home::ReadySheet::open(state, state.services.front_at());
            }
            top += 26.8 + 8.0;
        }
        // The filter: a round field, a step lighter than the panel.
        let field = Rect::from_min_size(pos2(area.min.x, top + 30.0 + 10.0), vec2(area.width(), 32.0));
        ui.painter().rect_filled(field, 16.0, CARD);
        let inner = field.shrink2(vec2(12.0, 0.0));
        let typed = ui
            .scope_builder(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.filter)
                        .hint_text(t("left.filter", "Filter"))
                        .frame(Frame::NONE)
                        .background_color(Color32::TRANSPARENT)
                        .margin(egui::Margin::ZERO)
                        .min_size(vec2(inner.width(), inner.height()))
                        .align(Align2::LEFT_CENTER)
                        .desired_width(inner.width()),
                )
            })
            .inner
            .hint(t(
                "quickhelp.left.filter",
                "Type a number, or words of a title or a song in any order. In a playlist, only titles are searched.",
            ));
        if typed.has_focus() {
            ui.painter().rect_stroke(field, 16.0, Stroke::new(1.5, TEXT_FAINT), StrokeKind::Inside);
        }
    });
}

/// The room either side of the words in the two keys under a library's list, at the least.
const NEW_KEY_PAD: f32 = 5.0;

/// The two keys under a library's list, New Song and New Slides, each as wide as its words ask.
fn new_keys(ui: &egui::Ui, row: Rect, state: &mut HomeState) {
    use crate::home::NewStart;
    const BETWEEN: f32 = 8.0;
    let (song, slides) = (crate::home::new_song_words(), t("left.new_slides", "New Slides"));
    let wide = |words: &str| labelled_button_words(ui, words).size().x + 2.0 * NEW_KEY_PAD;
    // The song's mark is before its words; the rest of the row is shared.
    let needs = [LABEL_MARK + wide(song), wide(slides)];
    let spare = (row.width() - BETWEEN - needs[0] - needs[1]) / 2.0;
    let first = Rect::from_min_size(row.min, vec2(needs[0] + spare, row.height()));
    let second = Rect::from_min_max(pos2(first.max.x + BETWEEN, row.min.y), row.max);
    let id = ui.scope_id();
    let hint = t("left.new_song.hint", "Type or paste the words of a song, a reading or a prayer");
    let key = labelled_button(ui, first, id.with("new song"), song, Some(Icon::Plus), false);
    if key.hint(crate::keys::hint(hint, "N", false)).clicked() {
        state.new_song = Some(NewStart::Words);
    }
    let hint = t("left.new_slides.hint", "Blank slides, or slides from pictures, a PDF or a presentation file");
    if labelled_button(ui, second, id.with("new slides"), slides, None, false).hint(hint).clicked() {
        state.new_song = Some(NewStart::Blank);
    }
}

/// What Add to playlist offers: a new song, one there is, a Bible passage (looked up on the Bible
/// page), a header, a placeholder, a picture or video, a media playlist, and the VoxLive item once
/// VoxLive is connected. What is added goes after the open item, or at the end.
fn add_to_playlist_menu(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, commands: &mut Vec<Command>) {
    use crate::service::Item;
    let mut made: Option<(Item, bool)> = None;
    // It goes into this playlist once it is made, as any made while a playlist is listed.
    if ui
        .button(t("menubar.file.new_song", "New Song\u{2026}"))
        .hint(crate::keys::hint(t("left.add.new_song.hint", "Make a song and put it in this playlist"), "N", false))
        .clicked()
    {
        state.new_song = Some(crate::home::NewStart::Words);
        ui.close();
    }
    ui.menu_button(t("left.add.song", "A Presentation"), |ui| {
        if let Some(song) = song_picker(ui, show, state)
            && let (Some(key), Some(found)) = (state.song_keys.get(song), show.presentations().get(song))
        {
            made = Some((Item::song(key.clone(), found.title.clone()), false));
            ui.close();
        }
    });
    if ui
        .button(t("left.add.bible", "A Bible Passage\u{2026}"))
        .hint(t("left.add.bible.hint", "Opens the Bible page: look the passage up there, then Add to the playlist"))
        .clicked()
    {
        state.bible_open = true;
        state.bible.focus_lookup = true;
        ui.close();
    }
    if ui
        .button(t("left.add.header", "A Header"))
        .hint(t("left.add.header.hint", "A heading over the items under it"))
        .clicked()
    {
        made = Some((Item::Header { name: t("left.add.header.name", "Header").to_owned() }, true));
        ui.close();
    }
    if ui
        .button(t("left.add.placeholder", "A Placeholder"))
        .hint(t("left.add.placeholder.hint", "A place kept for something to come, such as the sermon slides"))
        .clicked()
    {
        made = Some((Item::Placeholder { name: t("left.add.placeholder.name", "Placeholder").to_owned() }, true));
        ui.close();
    }
    ui.menu_button(t("left.add.media", "A Picture or Video"), |ui| {
        if show.media().is_empty() {
            ui.label(egui::RichText::new(t("left.add.media.empty", "The media bin is empty.")).color(TEXT_DIM));
        }
        for media in show.media() {
            if ui.button(media.name.as_str()).clicked() {
                made = Some((Item::Media { id: media.id, name: media.name.clone() }, false));
                ui.close();
            }
        }
    });
    ui.menu_button(t("left.add.media_playlist", "A Media Playlist"), |ui| {
        if state.media_playlists.is_empty() {
            ui.label(
                egui::RichText::new(t(
                    "left.add.media_playlist.empty",
                    "No media playlists yet. Make one from the menu beside Media.",
                ))
                .color(TEXT_DIM),
            );
        }
        for playlist in &state.media_playlists {
            if ui.button(playlist.name.as_str()).clicked() {
                made = Some((Item::MediaPlaylist { id: playlist.id, name: playlist.name.clone() }, false));
                ui.close();
            }
        }
    });
    // The VoxLive item: the church's VoxLive screens, a slide each.
    let screens =
        state.voxlive_slot.and_then(|slot| show.presentations().get(slot)).map_or(0, |item| item.slide_count());
    if screens > 0
        && ui
            .button("VoxLive")
            .hint(t(
                "left.add.voxlive.hint",
                "Your VoxLive screens, a slide each: a click on one puts its captions on the screens",
            ))
            .clicked()
    {
        made = Some((Item::song(crate::voxlive::ITEM_KEY.to_owned(), "VoxLive".to_owned()), false));
        ui.close();
    }
    let Some((item, rename)) = made else { return };
    // As every add: after the open item, which it becomes.
    let added = add_items(state, state.services.front_at(), vec![item]) > 0;
    if added
        && rename
        && let Some(at) = state.services.chosen
    {
        // A header or a placeholder is named as it is made.
        state.rename_item(at);
    }
    let _ = commands;
}

/// One row of the chooser, for a playlist or a library (`target`, where what is carried in the
/// window can land: an ink outline shows it will). Returns the row's response, its "more"
/// button's place when it has one, and where its name starts and ends (for a field to retype
/// it).
#[allow(clippy::too_many_arguments)]
fn chooser_row(
    ui: &mut egui::Ui,
    icon: Icon,
    tint: Color32,
    name: &str,
    count: usize,
    counted: &dyn Fn(u64) -> String,
    on: bool,
    menu: bool,
    reorder: bool,
    target: &crate::file_drop::DropTarget,
) -> (egui::Response, Option<Rect>, egui::Pos2, f32) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), CHOOSER_ROW), Sense::hover());
    let button = if menu { Rect::from_min_max(row.min, pos2(row.max.x - ICON_BUTTON, row.max.y)) } else { row };
    let sense = if reorder { Sense::click_and_drag() } else { Sense::click() };
    let response = ui.interact(button, ui.scope_id().with("chooser row"), sense);
    let carried = carried_over(&response, target) == Some(true);
    let painter = ui.painter();
    if on {
        painter.rect_filled(button, RADIUS, CARD);
    } else if response.hovered() || carried {
        painter.rect_filled(button, RADIUS, ROW_HOVER);
    }
    if carried {
        painter.rect_stroke(button, RADIUS, Stroke::new(2.0, TEXT), StrokeKind::Inside);
    }
    let middle = row.center().y;
    icons::paint(painter, icon, Rect::from_center_size(pos2(row.min.x + 16.0, middle), vec2(16.0, 16.0)), tint);
    // From the right: the tick on the one that is open, then how much is in it.
    let mut right = button.max.x - 8.0;
    if on {
        let tick = Rect::from_center_size(pos2(right - 6.5, middle), vec2(13.0, 13.0));
        icons::paint(painter, Icon::Check, tick, TEXT);
        right -= 13.0 + 10.0;
    }
    let number = painter.text(pos2(right, middle), Align2::RIGHT_CENTER, count.to_string(), fixed(12.0), TEXT_FAINT);
    right = number.min.x - 8.0;
    let start = pos2(row.min.x + 34.0, middle);
    let font = if on { semibold(14.0) } else { FontId::proportional(14.0) };
    let clip = Rect::from_min_max(pos2(start.x, row.min.y), pos2(right, row.max.y));
    painter.with_clip_rect(clip).text(start, Align2::LEFT_CENTER, name, font, TEXT);
    let more = menu
        .then(|| Rect::from_center_size(pos2(row.max.x - ICON_BUTTON / 2.0, middle), egui::Vec2::splat(ICON_BUTTON)));
    (response.status(counted(count as u64)), more, start, right)
}

#[derive(Default)]
struct ChooserRows {
    rows: Vec<Rect>,
    held: Option<(usize, bool)>,
}

impl ChooserRows {
    /// A short movement within the row still opens it, even if egui already picked up the drag.
    fn row(&mut self, response: &egui::Response, more: Option<Rect>, reorder: bool) -> bool {
        let index = self.rows.len();
        self.rows.push(more.map_or(response.rect, |more| response.rect.union(more)));
        let id = response.id.with("reorder");
        let ctx = &response.ctx;
        let held: Option<(f32, bool)> = ctx.data_mut(|data| data.remove_temp(id));
        if !reorder {
            return response.clicked();
        }
        let held = if response.drag_started() {
            ctx.input(|input| input.pointer.press_origin().filter(|_| input.pointer.primary_down()))
                .map(|at| (at.y, false))
        } else {
            held
        };
        let Some((start, crossed)) = held else { return response.clicked() };
        let Some(at) = ctx.input(|input| input.pointer.interact_pos()) else { return response.clicked() };
        let crossed = crossed || (at.y - start).abs() > response.rect.height() / 2.0;
        if response.dragged() {
            ctx.data_mut(|data| data.insert_temp(id, (start, crossed)));
        }
        let released =
            response.drag_stopped() && ctx.input(|input| input.pointer.button_released(egui::PointerButton::Primary));
        if crossed && (response.dragged() || released) {
            self.held = Some((index, released));
        }
        response.clicked() || (released && !crossed && response.contains_pointer())
    }

    /// Only this section's rows are destinations. Use the item list's insertion line and slot.
    fn move_to(self, ui: &egui::Ui) -> Option<(usize, usize)> {
        let (from, released) = self.held?;
        let at = ui.input(|input| input.pointer.interact_pos())?;
        let area = self.rows.first()?.union(*self.rows.last()?).intersect(ui.clip_rect());
        if !area.contains(at) {
            return None;
        }
        let slot = drop_slot(&self.rows, at.y);
        if !released {
            paint_rows_moving(ui.painter(), &self.rows, |index| index == from, slot, PANEL);
            return None;
        }
        let to = slot - usize::from(slot > from);
        (from != to).then_some((from, to))
    }
}

/// A heading of the chooser with a + at its right; `second` sets it apart from the rows above
/// with a line. Returns whether + was clicked.
fn chooser_head(ui: &mut egui::Ui, text: &str, add_hint: &str, second: bool) -> bool {
    let height = if second { 43.0 + 10.0 } else { 36.0 };
    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let top = if second {
        ui.painter().hline(head.x_range(), head.min.y + 10.0, Stroke::new(1.0, LINE));
        head.min.y + 10.0 + 12.0
    } else {
        head.min.y + 4.0
    };
    let place = Rect::from_min_size(pos2(head.max.x - 8.0 - ICON_BUTTON, top), egui::Vec2::splat(ICON_BUTTON));
    cap(ui, pos2(head.min.x + 8.0, place.center().y), Align2::LEFT_CENTER, text, TEXT_DIM);
    icon_button(ui, place, ui.scope_id().with(("chooser add", second)), Icon::Plus, 1.0, false).hint(add_hint).clicked()
}

/// The chooser: only things to open. The playlists first, then the song libraries under a
/// line (All Songs, then each library); the one that is open has the lighter row, a heavier
/// name and a tick. Songs carried from the list, a picture or video from the media bin, and a
/// result of the find box can be dropped on a row that takes them (see `Carried`).
fn chooser(ui: &mut egui::Ui, show: &Show, state: &mut HomeState) {
    use crate::service::Item;
    ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
    let reorder = Carried::now(ui.ctx()).is_none() && !state.drop_hover;
    if chooser_head(ui, t("left.playlists", "Playlists"), t("left.playlists.new", "New playlist"), false) {
        state.services.add_service();
        state.playlist_open = true;
        state.renaming_service = Some((state.services.front_at(), state.services.front().name.clone()));
        state.rename_started = true;
    }
    let playlists: Vec<(String, usize)> = state
        .services
        .list
        .iter()
        .map(|playlist| {
            (playlist.name.clone(), playlist.items.iter().filter(|item| !matches!(item, Item::Header { .. })).count())
        })
        .collect();
    let mut delete = None;
    let mut playlist_rows = ChooserRows::default();
    for (index, (name, count)) in playlists.iter().enumerate() {
        let front = index == state.services.current;
        let renaming = state.renaming_service.as_ref().is_some_and(|(at, _)| *at == index);
        let on = state.playlist_open && front;
        let shown = if renaming { "" } else { name.as_str() };
        let target = crate::file_drop::DropTarget::Playlist { index, after: None };
        let (response, more, start, right) = ui
            .push_id(("playlist", index, name), |ui| {
                let items = |n| tn("left.items", n, "{n} item", "{n} items", &[]);
                chooser_row(
                    ui,
                    Icon::Playlist,
                    PLAYLIST_TINT,
                    shown,
                    *count,
                    &items,
                    on,
                    true,
                    reorder && !renaming,
                    &target,
                )
            })
            .inner;
        let clicked = playlist_rows.row(&response, more, reorder && !renaming);
        crate::file_drop::offer(ui, state, crate::file_drop::Place::onto(response.rect, target.clone()));
        if renaming && let Some((_, typed)) = state.renaming_service.as_mut() {
            // Set as the row sets the name.
            let look = Lettering::plain(if on { semibold(14.0) } else { FontId::proportional(14.0) }, TEXT);
            let field =
                rename_field_at(ui, "playlist", std::mem::take(&mut state.rename_started), typed, &look, start, right);
            name_typed(&field);
            let (enter, escape) =
                ui.input(|input| (input.key_pressed(egui::Key::Enter), input.key_pressed(egui::Key::Escape)));
            if escape {
                state.renaming_service = None;
            } else if enter || field.lost_focus() {
                let typed = typed.clone();
                state.services.rename_at(index, &typed);
                state.renaming_service = None;
            }
            // The row's ⋯ stays where it was.
            if let Some(place) = more {
                more_button(ui, place, ui.scope_id().with(("playlist more", index)), false);
            }
            continue;
        }
        if clicked {
            state.open_playlist(index);
            state.chooser_open = false;
            state.filter.clear();
        }
        if response.double_clicked() {
            state.services.show(index);
            state.chooser_open = true;
            state.renaming_service = Some((index, name.clone()));
            state.rename_started = true;
        }
        // Songs, a picture or video, or a result of the find box go at the playlist's end.
        if let Some(carried) = dropped_on(&response, &target) {
            let items = carried.items(show, state);
            state.item_picks.check(&state.services);
            // One the playlist has already goes in again, and a quiet notice says so.
            let again = there_already(state, index, &items);
            let titles: Vec<String> = items.iter().map(|item| item.title().to_owned()).collect();
            for item in items {
                state.services.add_to(index, item);
            }
            if let Some(found) = carried.found() {
                // At the end, under every item picked out, which stay picked.
                state.item_picks.kept_across(None, &state.services);
                crate::home::rest_search(ui.ctx(), state);
                found_added_to_playlist(state, index, again == [true], found);
            } else {
                let again: Vec<&str> =
                    titles.iter().zip(&again).filter(|(_, again)| **again).map(|(t, _)| t.as_str()).collect();
                if let Some(said) = said_again(&again, titles.len(), &state.services.list[index].name) {
                    state.notices.info(said);
                }
            }
        }
        let several = playlists.len() > 1;
        let mut menu = |ui: &mut egui::Ui| {
            // Renamed where it is: the playlist in front stays in front.
            if ui.button(t("left.rename", "Rename")).clicked() {
                state.chooser_open = true;
                state.renaming_service = Some((index, name.clone()));
                state.rename_started = true;
                ui.close();
            }
            if ui
                .button(t("left.playlist.take", "Take to Another Computer\u{2026}"))
                .hint(t("left.export.hint", "Save the playlist and its songs as a song pack"))
                .clicked()
            {
                state.export_request = Some(crate::home::ExportRequest::Playlist(index));
                ui.close();
            }
            if ui.button(crate::home::ready_name()).hint(crate::home::ready_hint()).clicked() {
                state.ready_sheet = crate::home::ReadySheet::open(state, index);
                ui.close();
            }
            ui.separator();
            let delete_playlist =
                ui.add_enabled(several, egui::Button::new(t("left.playlist.delete", "Delete Playlist")));
            if delete_playlist.reason(t("left.playlist.last", "There is always one playlist")).clicked() {
                delete = Some(index);
                ui.close();
            }
        };
        if let Some(place) = more {
            let button = more_button(ui, place, ui.scope_id().with(("playlist more", index)), response.hovered());
            egui::Popup::menu(&button).show(&mut menu);
        }
        response.context_menu(&mut menu);
    }
    // Deleted where it is, at once (Undo puts it back): the playlist in front stays in front,
    // unless it is the one deleted.
    if let Some(index) = delete {
        state.delete_playlist(index);
    } else if let Some((from, to)) = playlist_rows.move_to(ui) {
        state.move_playlist(from, to);
    }
    if chooser_head(ui, t("left.libraries", "Libraries"), t("left.libraries.new", "New library"), true) {
        let made = crate::libraries::Library::new(crate::libraries::new_name(&state.libraries));
        state.renaming_library = Some((made.id, made.name.clone()));
        state.rename_started = true;
        state.library_shown = Some(made.id);
        state.playlist_open = false;
        state.libraries.push(made);
        state.libraries_changed = true;
    }
    let hidden = state.hidden_slots();
    let songs =
        (0..show.presentations().len()).filter(|at| !hidden.contains(at) && !state.removed_songs.contains(at)).count();
    let on = !state.playlist_open && state.library_shown.is_none();
    let everything = crate::file_drop::DropTarget::Library(None);
    let (all, ..) = ui
        .push_id("all songs", |ui| {
            let songs_in = |n| tn("left.songs", n, "{n} presentation", "{n} presentations", &[]);
            chooser_row(
                ui,
                Icon::Library,
                LIBRARY_TINT,
                t("left.all_presentations", "All Presentations"),
                songs,
                &songs_in,
                on,
                false,
                false,
                &everything,
            )
        })
        .inner;
    crate::file_drop::offer_library_row(ui, state, all.rect, None);
    if all.clicked() {
        state.library_shown = None;
        state.playlist_open = false;
        state.chooser_open = false;
        state.filter.clear();
    }
    let mut delete = None;
    let mut library_rows = ChooserRows::default();
    let counts = library_counts(show, state);
    let libraries: Vec<(sp_model::Uuid, String, usize)> = state
        .libraries
        .iter()
        .zip(counts.iter())
        .map(|(library, count)| (library.id, library.name.clone(), *count))
        .collect();
    for (id, name, count) in libraries {
        let renaming = state.renaming_library.as_ref().is_some_and(|(have, _)| *have == id);
        let on = !state.playlist_open && state.library_shown == Some(id);
        let shown = if renaming {
            ""
        } else if name.trim().is_empty() {
            t("left.untitled", "Untitled")
        } else {
            name.as_str()
        };
        let target = crate::file_drop::DropTarget::Library(Some(id));
        let (response, more, start, right) = ui
            .push_id(("library", id), |ui| {
                let songs_in = |n| tn("left.songs", n, "{n} presentation", "{n} presentations", &[]);
                chooser_row(
                    ui,
                    Icon::Library,
                    LIBRARY_TINT,
                    shown,
                    count,
                    &songs_in,
                    on,
                    true,
                    reorder && !renaming,
                    &target,
                )
            })
            .inner;
        let clicked = library_rows.row(&response, more, reorder && !renaming);
        crate::file_drop::offer_library_row(ui, state, response.rect, Some(id));
        if renaming && let Some((_, typed)) = state.renaming_library.as_mut() {
            // Set as the row sets the name.
            let look = Lettering::plain(if on { semibold(14.0) } else { FontId::proportional(14.0) }, TEXT);
            let field =
                rename_field_at(ui, "library", std::mem::take(&mut state.rename_started), typed, &look, start, right);
            name_typed(&field);
            let (enter, escape) =
                ui.input(|input| (input.key_pressed(egui::Key::Enter), input.key_pressed(egui::Key::Escape)));
            if escape {
                state.renaming_library = None;
            } else if enter || field.lost_focus() {
                let typed = typed.trim().to_owned();
                if let Some(library) = state.libraries.iter_mut().find(|library| library.id == id)
                    && !typed.is_empty()
                {
                    library.name = typed;
                    state.libraries_changed = true;
                }
                state.renaming_library = None;
            }
            // The row's ⋯ stays where it was.
            if let Some(place) = more {
                more_button(ui, place, ui.scope_id().with(("library more", id)), false);
            }
            continue;
        }
        if clicked {
            state.library_shown = Some(id);
            state.playlist_open = false;
            state.chooser_open = false;
            state.filter.clear();
        }
        if response.double_clicked() {
            state.chooser_open = true;
            state.renaming_library = Some((id, name.clone()));
            state.rename_started = true;
        }
        // Songs carried from the list, or a song found with the find box (never a passage).
        if let Some(carried) = dropped_on(&response, &target) {
            let added = add_to_library(state, id, &carried.song_keys(state));
            if let Some(found) = carried.found() {
                crate::home::rest_search(ui.ctx(), state);
                found_added_to_library(state, id, added > 0, found);
            }
        }
        let mut menu = |ui: &mut egui::Ui| {
            if ui.button(t("left.rename", "Rename")).clicked() {
                state.chooser_open = true;
                state.renaming_library = Some((id, name.clone()));
                state.rename_started = true;
                ui.close();
            }
            ui.separator();
            if ui
                .button(t("left.library.delete", "Delete Library"))
                .hint(t("left.library.delete.hint", "They stay in All Presentations"))
                .clicked()
            {
                delete = Some(id);
                ui.close();
            }
        };
        if let Some(place) = more {
            let button = more_button(ui, place, ui.scope_id().with(("library more", id)), response.hovered());
            egui::Popup::menu(&button).show(&mut menu);
        }
        response.context_menu(&mut menu);
    }
    // At once: Undo puts it back.
    if let Some(id) = delete {
        state.delete_library(id);
    } else if let Some((from, to)) = library_rows.move_to(ui) {
        state.move_library(from, to);
    }
    if state.chooser_open {
        let inset = 8.0;
        let spacing = ui.spacing().item_spacing.y;
        let above = 14.0 - spacing;
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), above + 14.0 + 22.0), Sense::hover());
        let rule_y = head.min.y + above;
        ui.painter().hline(head.x_range(), rule_y, Stroke::new(1.0, LINE));
        cap(
            ui,
            pos2(head.min.x + inset, rule_y + 14.0 + 11.0),
            Align2::LEFT_CENTER,
            t("left.add_songs.heading", "Add Songs"),
            TEXT_DIM,
        );

        let import = kit::worded_key(
            ui,
            "import folder",
            inset,
            Icon::ImportFolder,
            t("left.import.folder", "Import Folder…"),
            t("left.add_songs.folder_description", "Folders become libraries"),
        )
        .hint(t("left.import.folder.hint", "A folder of song documents; each folder in it becomes a library"));
        ui.add_space(8.0 - spacing);
        let songbooks = kit::worded_key(
            ui,
            "free songbooks",
            inset,
            Icon::SongbookDownload,
            t("freesongbooks.menu", "Free Songbooks…"),
            t("left.add_songs.songbooks_description", "Shared by churches"),
        )
        .hint(t("freesongbooks.menu.hint", "Free songbooks shared by churches, to download"));
        if import.clicked() {
            state.chooser_open = false;
            state.menu_asked = Some(crate::menubar::Action::ImportLibraryFolder);
        } else if songbooks.clicked() {
            state.chooser_open = false;
            state.free_songbooks.open = true;
        }
    }
    ui.add_space(8.0);
}

/// How many presentations each library lists: its songs that are here, with those whose file can't be
/// read. It may name others, whose files went as the app was ended while deleting them, or that
/// another computer hasn't sent yet: it keeps their names, and has them again once their files come.
fn library_counts(show: &Show, state: &mut HomeState) -> std::sync::Arc<Vec<usize>> {
    let epoch = state.lists.songs.epoch();
    let unreadable: Vec<String> = state.unreadable_songs.iter().filter_map(|song| song.key()).collect();
    let libraries = &state.libraries;
    let kept = state.lists.library_counts.get(|(made_in, unread, made_of)| {
        *made_in == epoch && *unread == unreadable && made_of.iter().eq(libraries.iter().map(|library| &library.songs))
    });
    if let Some(counts) = kept {
        return counts;
    }
    let hidden = state.hidden_slots();
    let removed: std::collections::HashSet<usize> = state.removed_songs.iter().copied().collect();
    let here = 0..show.presentations().len();
    let here = here.filter(|at| !hidden.contains(at) && !removed.contains(at));
    let counts = {
        let mut keys: std::collections::HashSet<&str> =
            here.filter_map(|at| state.song_keys.get(at)).map(String::as_str).collect();
        keys.extend(unreadable.iter().map(String::as_str));
        let is_here = |key: &&String| keys.contains(key.as_str());
        state.libraries.iter().map(|library| library.songs.iter().filter(is_here).count()).collect()
    };
    let made_of = state.libraries.iter().map(|library| library.songs.clone()).collect();
    state.lists.library_counts.keep((epoch, unreadable, made_of), counts)
}

/// The name of the first library a song is in, shown at the right of its row in a playlist.
fn library_of<'a>(state: &'a HomeState, key: &str) -> Option<&'a str> {
    state.libraries.iter().find(|library| library.has(key)).map(|library| library.name.as_str())
}

/// What a song's menu asked for that changes a playlist: songs (by their places among the
/// songs: this one, or those picked with it) added to the playlist in front, or to another
/// playlist (`None` for a new one).
#[derive(Default)]
pub struct SongAsks {
    pub add: Vec<usize>,
    pub add_to: Option<(Vec<usize>, Option<usize>)>,
}

impl SongAsks {
    /// Carries out what was asked, as every add does (see [`add_items`]).
    pub fn carry_out(self, show: &Show, state: &mut HomeState) {
        use crate::service::Item;
        let items = |state: &HomeState, songs: &[usize]| -> Vec<Item> {
            songs
                .iter()
                .filter_map(|at| {
                    Some(Item::song(state.song_keys.get(*at)?.clone(), show.presentations().get(*at)?.title.clone()))
                })
                .collect()
        };
        if !self.add.is_empty() {
            let made = items(state, &self.add);
            add_items(state, state.services.front_at(), made);
        }
        // To the playlist chosen, or to a new one, which is then shown with its name ready to type.
        if let Some((songs, playlist)) = self.add_to {
            let made = items(state, &songs);
            match playlist {
                Some(at) => {
                    add_items(state, at, made);
                }
                None => {
                    state.services.add_service();
                    let at = state.services.front_at();
                    state.services.put_in(at, None, made);
                    state.playlist_open = true;
                    state.chooser_open = true;
                    state.renaming_service = Some((at, state.services.front().name.clone()));
                    state.rename_started = true;
                }
            }
        }
    }
}

/// Whether a playlist (by its place) is in sight: the one in front, listed in the left column
/// (not the chooser, not a library, not the Bible page).
pub fn playlist_in_sight(state: &HomeState, playlist: usize) -> bool {
    playlist == state.services.front_at() && state.playlist_open && !state.chooser_open && !state.bible_open
}

/// Adds items to a playlist (by its place), as every add does (a song's menu, the find box's
/// Command-Return, the Bible page's Add): in the playlist in front just after the open item (or
/// at the end, with none open), in their order, the last of them becoming the open one; in
/// another playlist at its end. A song or passage the playlist has already goes in again, as
/// another item (a song sung again later in the service). A notice when they went out of sight
/// (another playlist, or the one in front while it isn't listed), and a quiet one when any was
/// in it already, so a second click by mistake is noticed ([`said_again`]). Returns how many
/// went in.
pub fn add_items(state: &mut HomeState, playlist: usize, items: Vec<crate::service::Item>) -> usize {
    use crate::service::Item;
    let Some(name) = state.services.list.get(playlist).map(|list| list.name.clone()) else { return 0 };
    let front = playlist == state.services.front_at();
    let count = state.services.front().items.len();
    let after = front.then(|| state.services.chosen.or(count.checked_sub(1))).flatten();
    let songs = items.iter().all(|item| matches!(item, Item::Song { .. }));
    let titles: Vec<String> = items.iter().map(|item| item.title().to_owned()).collect();
    let again = there_already(state, playlist, &items);
    let Some(went) = state.services.put_in(playlist, after, items) else { return 0 };
    // Into the playlist in front after an item, those that went in went one after another just
    // after it: everything that names one of its items by its place moves down past each
    // ([`HomeState::item_put_in`]), so the item on screen below, and the one a theme version is
    // on for, are still known as themselves, and Next keeps the version. The last one put in is
    // open now, so the items picked out are let go first, as whenever the playlist changes
    // under them ([`crate::home::ItemPicks::check`]).
    if let (true, Some(_)) = (front, after) {
        state.item_picks.check(&state.services);
        went.clone().for_each(|at| state.item_put_in(at));
    }
    // Into an empty playlist in front, the last one put in is the open one too.
    if front && after.is_none() && !went.is_empty() {
        state.services.chosen = state.services.front().items.len().checked_sub(1);
    }
    let out_of_sight = match titles.as_slice() {
        [] => None,
        _ if playlist_in_sight(state, playlist) => None,
        [one] => Some(tf("left.added", "Added {item} to {list}.", &[("item", one), ("list", &name)])),
        many if songs => Some(tn(
            "left.added_songs",
            many.len() as u64,
            "Added {n} presentation to {list}.",
            "Added {n} presentations to {list}.",
            &[("list", &name)],
        )),
        many => Some(tn(
            "left.added_items",
            many.len() as u64,
            "Added {n} item to {list}.",
            "Added {n} items to {list}.",
            &[("list", &name)],
        )),
    };
    let again: Vec<&str> = titles.iter().zip(&again).filter(|(_, again)| **again).map(|(t, _)| t.as_str()).collect();
    match (said_again(&again, titles.len(), &name), out_of_sight) {
        (Some(again), Some(added)) if titles.len() > 1 => state.notices.info(format!("{added} {again}")),
        (Some(again), _) => state.notices.info(again),
        (None, Some(added)) => state.notices.info(added),
        (None, None) => {}
    }
    went.len()
}

/// For each of `items`, whether the playlist (by its place) has it already: the same song, or the
/// same passage in the same translations ([`crate::service::Services::place_of`]); and each also
/// counts the ones before it in `items`, which go in first.
fn there_already(state: &HomeState, playlist: usize, items: &[crate::service::Item]) -> Vec<bool> {
    (0..items.len())
        .map(|at| {
            state.services.place_of(playlist, &items[at]).is_some()
                || items[..at].iter().any(|before| before.same_as(&items[at]))
        })
        .collect()
}

/// What a quiet notice says when a song or passage a playlist (`list`) had already went in again,
/// so a second click by mistake is noticed: "Added Amazing Grace to Sunday again." for the one
/// item added, or how many of those added (`added` in all) it had already. `None` when none of
/// them was there.
pub fn said_again(again: &[&str], added: usize, list: &str) -> Option<String> {
    match again {
        [] => None,
        [one] if added == 1 => {
            Some(tf("left.added_again", "Added {item} to {list} again.", &[("item", one), ("list", list)]))
        }
        many => Some(tn(
            "left.some_added_again",
            many.len() as u64,
            "{n} of those added was already in {list}.",
            "{n} of those added were already in {list}.",
            &[("list", list)],
        )),
    }
}

/// The library's song files that couldn't be read at start, after the songs of the list: those
/// the library shown has (all of them in All Songs) that the filter lets through, each a faint
/// row marked "can't be read". Pointing at one says why, always; a click says it in a cue under
/// it. Nothing opens, nothing is dragged and nothing is on its menu: the song isn't in the show.
/// How many were listed.
fn unreadable_song_rows(ui: &mut egui::Ui, state: &mut HomeState) -> usize {
    let keys: Option<&[String]> = state
        .library_shown
        .and_then(|id| state.libraries.iter().find(|library| library.id == id))
        .map(|library| library.songs.as_slice());
    let listed: Vec<(String, String)> = state
        .unreadable_songs
        .iter()
        .filter(|song| keys.is_none_or(|keys| song.key().is_some_and(|key| keys.contains(&key))))
        .filter(|song| matches_filter(&song.title, &state.filter))
        .map(|song| (song.title.clone(), song.why()))
        .collect();
    for (title, why) in &listed {
        let look = ListRow {
            title,
            tag: Some(t("left.unreadable", "can't be read")),
            faint: true,
            hint: t(
                "quickhelp.left.unreadable",
                "This presentation's file can't be read. It stays listed so it isn't lost, and its file is never written over.",
            ),
            ..ListRow::default()
        };
        let (response, _) = list_row(ui, &look);
        if response.greyed(why.as_str()).clicked() {
            state.notices.refuse(why.clone());
        }
    }
    listed.len()
}

/// Lets go of the songs picked out that are no longer listed (`shown`); the others stay in the
/// order they were picked in. Done at every drawing of the list, and Select All picks every song
/// of it: the list is gone through once, not once for each song picked.
fn keep_listed(picked: &mut Vec<usize>, shown: &[usize]) {
    if picked.is_empty() {
        return;
    }
    let mut listed = vec![false; shown.iter().max().map_or(0, |last| last + 1)];
    for at in shown {
        listed[*at] = true;
    }
    picked.retain(|at| listed.get(*at).is_some_and(|listed| *listed));
}

/// The songs of the library chosen (or every song): a click opens a song, its "more" button
/// (or a right-click) opens its menu, and it can be dragged onto a playlist or a library in
/// the chooser, which shows while songs are carried.
fn library_songs(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, commands: &mut Vec<Command>) {
    let list_of_songs = listed_songs(show, state);
    let (total, shown) = (list_of_songs.total, &list_of_songs.shown);
    let in_library = state.library_shown.is_some();
    let live_in = show.live().map(|at| at.presentation);
    let mut asks = SongAsks::default();
    let list = ui.available_rect_before_wrap();
    let target = crate::file_drop::DropTarget::Library(state.library_shown);
    crate::file_drop::offer(ui, state, crate::file_drop::Place::onto(list, target.clone()).where_songs_land());
    let (pointer, mods, down) =
        ui.input(|input| (input.pointer.interact_pos(), input.modifiers, input.pointer.primary_down()));
    state.song_lists.place = Some(list);
    // A list on its way: what waits to be picked or gone to may be in that one only.
    let waiting = state.song_lists.waiting;
    // Songs picked out lose the ones no longer listed.
    if !waiting {
        keep_listed(&mut state.picked_songs, shown);
    }
    // ↑ and ↓ open the song above or below in the list, as a click on it does; with Shift they
    // pick out the songs on the way, as the Finder does. Not while typing, with the song search
    // open, editing, or on the Bible page.
    let gone_to = if waiting { None } else { state.song_scroll_to.take() };
    let mut scroll_to = gone_to.and_then(|song| shown.iter().position(|at| *at == song));
    if list_keys_work(ui, state) && !shown.is_empty() {
        let (up, down, shift) = ui.input(|input| {
            (input.key_pressed(egui::Key::ArrowUp), input.key_pressed(egui::Key::ArrowDown), input.modifiers.shift)
        });
        let last = shown.len() - 1;
        let current = shown.iter().position(|at| *at == show.selected());
        let next = match current {
            Some(at) if up && at > 0 => Some(at - 1),
            Some(at) if down && at < last => Some(at + 1),
            None if up => Some(last),
            None if down => Some(0),
            _ => None,
        };
        // Never one deleted since the list was made.
        if let Some(next) = next.filter(|next| !state.removed_songs.contains(&shown[*next])) {
            let song = shown[next];
            if shift {
                let mods = egui::Modifiers::SHIFT;
                if state.song_anchor.is_none() {
                    state.song_anchor = Some(show.selected());
                }
                crate::home::pick(&mut state.picked_songs, &mut state.song_anchor, shown, song, mods);
            } else {
                state.picked_songs = vec![song];
                state.song_anchor = Some(song);
            }
            state.picking = crate::home::Picking::Songs;
            commands.push(Command::Select(song));
            state.services.chosen = None;
            scroll_to = Some(next);
        }
    }
    // Command-A (Ctrl elsewhere) picks every song listed, with nothing being typed.
    if list_keys_work(ui, state) && ui.input(|input| crate::home::command_key(input, egui::Key::A, false)) {
        state.picked_songs = shown.clone();
        state.picking = crate::home::Picking::Songs;
    }
    // Only the rows in view are laid out, so thousands of songs cost no more to draw than a few.
    // Rows are as tall as their titles make them, so those coming into view are laid out first.
    let heights_id = ui.make_persistent_id("song row heights");
    let mut heights: SongRowHeights = ui.data_mut(|data| data.remove_temp(heights_id)).unwrap_or_default();
    heights.follow(&list_of_songs, list.width());
    let mut scroll = egui::ScrollArea::vertical().id_salt("song list").auto_shrink([false, false]);
    let id = ui.make_persistent_id("song list");
    let offset = egui::scroll_area::State::load(ui.ctx(), id).map_or(0.0, |state| state.clamped_offset().y);
    let scroll_to = scroll_to.filter(|row| *row < shown.len());
    let settled = heights.settle(ui.ctx(), show, offset, list.height(), scroll_to);
    if settled.to_bits() != offset.to_bits() {
        scroll = scroll.vertical_scroll_offset(settled);
    }
    let tops = std::mem::take(&mut heights.tops);
    scroll.show_viewport(ui, |ui, viewport| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let (first, end) = rows_in_view(&tops, viewport);
        // Never past the list, whatever the heights say.
        let end = end.min(shown.len());
        let first = first.min(end);
        ui.add_space(tops.get(first).copied().unwrap_or_default());
        let in_view = first..end;
        let several = state.picked_songs.len() > 1;
        let mut rows: Vec<(usize, Rect)> = Vec::new();
        for row in in_view {
            let index = shown[row];
            // One deleted since the list was made waits for the next list with its room empty.
            if state.removed_songs.contains(&index) {
                ui.add_space(tops[row + 1] - tops[row]);
                continue;
            }
            let Some(song) = show.presentations().get(index) else { continue };
            // Several picked out are lit together; otherwise the song shown is.
            let chosen = if several {
                state.picked_songs.contains(&index)
            } else {
                index == show.selected() && !state.bible_open
            };
            // A song the filter found by its words says where, with the pointer on it.
            let here = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), tops[row + 1] - tops[row]));
            let pointed = row + list_of_songs.by_words >= shown.len() && pointer.is_some_and(|at| here.contains(at));
            let wanted = if pointed { crate::song_search::Wanted::new(&state.filter) } else { None };
            let look = ListRow {
                title: song.title.as_str(),
                // In All Songs, the first library a song is in is named after its title.
                tag: list_of_songs.tag(row),
                line: wanted.and_then(|wanted| wanted.line(song)).map(|(_, line)| line.trim()),
                chosen,
                live: live_in == Some(index),
                count: Some(song.slide_count()),
                hint: t(
                    "quickhelp.left.song",
                    "Open this presentation. Its slides show in the middle; nothing changes on screen.",
                ),
                ..ListRow::default()
            };
            let (response, more) = list_row(ui, &look);
            rows.push((index, response.rect));
            media_on_song_row(ui, show, state, index, response.rect);
            // A drag starting on a song picks out the songs it passes over, and carries them
            // once it leaves the list; on one of several already picked, it carries them all.
            if response.drag_started()
                && let Some(start) = pointer
            {
                let keeps = several && state.picked_songs.contains(&index);
                if !keeps && !mods.command && !mods.shift {
                    state.picked_songs = vec![index];
                    state.song_anchor = Some(index);
                }
                state.picking = crate::home::Picking::Songs;
                state.sweep = Some(crate::home::Sweep {
                    list: crate::home::Picking::Songs,
                    from: Some(index),
                    start,
                    keeps,
                    carried: false,
                });
            }
            if response.clicked() {
                state.picking = crate::home::Picking::Songs;
                crate::home::pick(&mut state.picked_songs, &mut state.song_anchor, shown, index, mods);
                // A plain click opens the song; with Command or Shift only the picking changes,
                // unless one song is left picked.
                let open = if mods.command || mods.shift {
                    (state.picked_songs.len() == 1).then(|| state.picked_songs[0])
                } else {
                    Some(index)
                };
                if let Some(open) = open {
                    commands.push(Command::Select(open));
                    state.bible_open = false;
                    state.services.chosen = None;
                }
            }
            // The "more" button opens what a right-click on the row does.
            let near = response.hovered() || ui.rect_contains_pointer(more);
            let button = more_button(ui, more, ui.scope_id().with(("song more", index)), near);
            egui::Popup::menu(&button).show(|ui| song_menu(ui, show, state, commands, index, &mut asks, None));
            response.context_menu(|ui| song_menu(ui, show, state, commands, index, &mut asks, None));
        }
        ui.add_space(tops[shown.len()] - tops[end]);
        let unreadable_listed = unreadable_song_rows(ui, state);
        let ctx = ui.ctx().clone();
        sweep_rows(ui, state, crate::home::Picking::Songs, &rows, shown, list, pointer, down, |picked| {
            egui::DragAndDrop::set_payload(&ctx, SongDrag(picked));
        });
        if state.song_lists.failed {
            ui.add_space(12.0);
            let failed = t("find.failed.library", "Couldn't search the library");
            ui.label(egui::RichText::new(failed).size(12.5).color(TEXT_FAINT));
        } else if total == 0 && waiting {
            // The first list is on its way: nothing is said of the library yet.
        } else if total == 0 && unreadable_listed == 0 {
            let empty = if in_library {
                t(
                    "left.empty.library",
                    "Nothing here yet. Make a song, import some, or drag them onto this library\u{2019}s name.",
                )
            } else {
                t("left.empty.all", "Nothing here yet.")
            };
            ui.add_space(12.0);
            ui.label(egui::RichText::new(empty).size(12.5).color(TEXT_FAINT));
        } else if shown.is_empty() && unreadable_listed == 0 {
            ui.add_space(12.0);
            ui.label(egui::RichText::new(t("left.empty.filter", "Nothing matches.")).size(12.5).color(TEXT_FAINT));
        }
    });
    heights.tops = tops;
    ui.data_mut(|data| data.insert_temp(heights_id, heights));
    asks.carry_out(show, state);
    // A song found with the find box goes into the library listed (not All Songs, which has
    // it already, and never a passage or verse): the list is outlined in ink while it would.
    if let Some(carried) = Carried::now(ui.ctx()).filter(|carried| carried.found().is_some())
        && pointer.is_some_and(|at| list.contains(at))
    {
        if carried.lands_on(&target) {
            ui.painter().rect_stroke(list, RADIUS, Stroke::new(2.0, TEXT), StrokeKind::Inside);
        } else {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NoDrop);
        }
        if let (true, Some(id), Some(found)) = (let_go_over(ui.ctx(), list), state.library_shown, carried.found())
            && carried.lands_on(&target)
        {
            egui::DragAndDrop::clear_payload(ui.ctx());
            // Nothing is picked or opened: the slides stay on what they show.
            let added = add_to_library(state, id, &carried.song_keys(state));
            crate::home::rest_search(ui.ctx(), state);
            found_added_to_library(state, id, added > 0, found);
        }
    }
    // Songs being dragged say what they are beside the pointer from the first move, and until
    // they are dropped: while the drag is still in the list, the songs it has picked out; once
    // it has left, the songs it carries (and the chooser is up to drop them on).
    let dragging = if let Some(carried) = egui::DragAndDrop::payload::<SongDrag>(ui.ctx()) {
        Some(carried.0.clone())
    } else {
        state
            .sweep
            .filter(|sweep| sweep.list == crate::home::Picking::Songs && !sweep.carried)
            .filter(|sweep| down && pointer.is_some_and(|at| at.distance(sweep.start) >= 3.0))
            .map(|sweep| {
                if state.picked_songs.is_empty() {
                    sweep.from.into_iter().collect()
                } else {
                    state.picked_songs.clone()
                }
            })
    };
    if let Some(songs) = dragging {
        let words = match songs.as_slice() {
            [] => String::new(),
            [one] => show.presentations().get(*one).map_or_else(String::new, |song| song.title.clone()),
            many => tn("left.songs", many.len() as u64, "{n} presentation", "{n} presentations", &[]),
        };
        paint_carried(ui.ctx(), &words);
    }
}
/// [`playlist_song`] for many keys at once: the songs are looked through once, when it is made,
/// instead of once for each key (a library of thousands of songs would take the square of that).
/// It finds what `playlist_song` finds.
pub struct SongFinder<'a> {
    /// The first place each key is at, listed or not (as `playlist_song` takes the first).
    by_key: HashMap<&'a str, usize>,
    /// The first listed song each id belongs to.
    by_id: HashMap<sp_model::Uuid, usize>,
    /// Each title of a listed song: where the first is, and whether a second has it too.
    by_title: HashMap<&'a str, (usize, bool)>,
    listed: Vec<bool>,
}

impl<'a> SongFinder<'a> {
    pub fn new(show: &'a Show, state: &'a HomeState) -> SongFinder<'a> {
        let hidden = state.bible.places();
        Self::with_keys(show, &state.song_keys, |index| {
            !hidden.contains(&index) && !state.catalog.holds(index) && !state.removed_songs.contains(&index)
        })
    }

    pub(crate) fn with_keys(show: &'a Show, keys: &'a [String], listed: impl FnMut(usize) -> bool) -> Self {
        let songs = show.presentations();
        let listed: Vec<bool> = (0..songs.len()).map(listed).collect();
        let mut by_key = HashMap::new();
        for (at, key) in keys.iter().enumerate() {
            by_key.entry(key.as_str()).or_insert(at);
        }
        let (mut by_id, mut by_title) = (HashMap::new(), HashMap::<&str, (usize, bool)>::new());
        for (at, song) in songs.iter().enumerate().filter(|(at, _)| listed[*at]) {
            by_id.entry(song.id).or_insert(at);
            by_title.entry(song.title.as_str()).and_modify(|(_, several)| *several = true).or_insert((at, false));
        }
        SongFinder { by_key, by_id, by_title, listed }
    }

    /// Whether the song at this place is in the song list.
    pub fn lists(&self, index: usize) -> bool {
        self.listed.get(index).copied().unwrap_or(false)
    }

    pub fn find(&self, key: &str) -> Option<usize> {
        let listed = |index: usize| self.lists(index);
        self.by_key
            .get(key)
            .copied()
            .filter(|index| listed(*index))
            .or_else(|| sp_model::Uuid::parse_str(key).ok().and_then(|id| self.by_id.get(&id).copied()))
            .or_else(|| {
                let (first, several) = *self.by_title.get(key.strip_prefix("title:")?)?;
                (!several).then_some(first)
            })
            .filter(|index| listed(*index))
    }
}

/// Updates every playlist together, using the same lookup as opening an item.
pub(crate) fn refresh_playlist_song_titles(show: &Show, state: &mut HomeState) -> usize {
    let hidden = state.bible.places();
    let keys = state.song_keys.as_slice();
    let catalog = &state.catalog;
    let removed = &state.removed_songs;
    let voxlive = state.voxlive_slot;
    state.item_picks.check(&state.services);
    let front = state.services.front_at();
    let mut finder = None;
    let mut updated = 0;
    let mut front_updated = false;
    for (at, playlist) in state.services.list.iter_mut().enumerate() {
        let count = playlist.refresh_song_titles(|key| {
            finder
                .get_or_insert_with(|| {
                    SongFinder::with_keys(show, keys, |index| {
                        !hidden.contains(&index) && !catalog.holds(index) && !removed.contains(&index)
                    })
                })
                .find(key)
                .filter(|at| Some(*at) != voxlive)
                .map(|at| show.presentations()[at].title.as_str())
        });
        updated += count;
        front_updated |= at == front && count != 0;
    }
    if front_updated {
        state.item_picks.kept_across(None, &state.services);
    }
    state.services.changed |= updated != 0;
    updated
}

/// Whether a playlist may name the song at this place: never a Bible passage or a catalog song being
/// looked at (the VoxLive item has a key of its own, which playlists name), nor one taken out.
pub fn playlist_may_name(state: &HomeState, index: usize) -> bool {
    !state.bible.places().contains(&index) && !state.catalog.holds(index) && !state.removed_songs.contains(&index)
}

/// The song a playlist names, among the open songs: found by the name its file gave it, or by
/// its title for one saved before it had a file. `None` when it isn't open (or is hidden).
pub fn playlist_song(show: &Show, state: &HomeState, key: &str) -> Option<usize> {
    let listed = |index: usize| playlist_may_name(state, index);
    let by_title = key.strip_prefix("title:");
    // An id finds its song even where the song is known by another key (the built-in sample,
    // which has no file, is known by its title).
    let by_id = sp_model::Uuid::parse_str(key).ok();
    state
        .song_keys
        .iter()
        .position(|have| have == key)
        .filter(|index| listed(*index))
        .or_else(|| {
            by_id.and_then(|id| {
                show.presentations().iter().enumerate().position(|(at, song)| song.id == id && listed(at))
            })
        })
        // A title only when one song has it: with several, which one is meant can't be told.
        .or_else(|| {
            let title = by_title?;
            let mut with_it =
                (0..show.presentations().len()).filter(|at| listed(*at) && show.presentations()[*at].title == title);
            let first = with_it.next()?;
            with_it.next().is_none().then_some(first)
        })
        .filter(|index| listed(*index))
}

/// The slide Edit opens: in the song chosen in the Service view (never another song that happens
/// to be on screen, or on the Announcements layer), the slide picked out with a right-click,
/// or else the slide on screen if it is in that song, or else the song's first slide.
pub fn slide_to_edit(show: &Show, state: &HomeState) -> SlideRef {
    let song = show.selected();
    state
        .selected_slide
        .filter(|at| at.presentation == song)
        .or_else(|| show.cursor().filter(|at| at.presentation == song))
        .unwrap_or(SlideRef { presentation: song, slide: 0 })
}

/// The slide Edit opens on, so that Edit (Command-3, its key in the top bar, View › Edit)
/// always opens something when there is a song: [`slide_to_edit`] when the song chosen can be
/// edited; when it can't (it has no slides, or it is a Bible passage or the VoxLive item, which
/// the app makes), the slide on screen or last on screen when that is in a song that can, then
/// the first song of the playlist in front, then the first song there is. `None` with no song
/// that has a slide.
pub fn song_to_edit(show: &Show, state: &HomeState) -> Option<SlideRef> {
    let editable = |at: SlideRef| {
        !state.app_made(at.presentation)
            && !state.removed_songs.contains(&at.presentation)
            && show.presentations().get(at.presentation).is_some_and(|song| song.slide(at.slide).is_some())
    };
    let first = |song: usize| Some(SlideRef { presentation: song, slide: 0 }).filter(|at| editable(*at));
    let playlist = state.services.front().items.iter().filter_map(|item| match item {
        crate::service::Item::Song { key, .. } => playlist_song(show, state, key),
        _ => None,
    });
    Some(slide_to_edit(show, state))
        .filter(|at| editable(*at))
        .or_else(|| show.live().or(show.cursor()).filter(|at| editable(*at)))
        .or_else(|| playlist.into_iter().find_map(first))
        .or_else(|| (0..show.presentations().len()).find_map(first))
}

/// A question asked before something is deleted, drawn as a macOS alert: a small rounded panel
/// in the middle of the window over a dimmed app, an icon at the top, the question in bold and
/// what it means under it, centred, and two buttons side by side. Return answers with
/// `confirm` (drawn in red, as macOS draws a destructive button); Escape cancels. `None` until
/// it is answered.
pub fn alert(ctx: &egui::Context, id: &str, icon: Icon, title: &str, message: &str, confirm: &str) -> Option<bool> {
    let cancel = t("left.alert.cancel", "Cancel");
    choose_with(ctx, id, icon, title, message, &[cancel, confirm], 1, true, 268.0).map(|answer| answer == 1)
}

/// An alert with any number of buttons side by side, the first of which is Cancel (Escape
/// answers with it): the place of the button picked, or `None` until one is. `default` is the
/// one Return gives, with a faint ring.
#[allow(clippy::too_many_arguments)]
fn choose_with(
    ctx: &egui::Context,
    id: &str,
    icon: Icon,
    title: &str,
    message: &str,
    labels: &[&str],
    default: usize,
    destructive: bool,
    width: f32,
) -> Option<usize> {
    let width_of_alert = width;
    let red = Color32::from_rgb(255, 99, 88);
    // It fades and settles in quickly, as a macOS alert does.
    let shown = ctx.animate_bool_with_time(egui::Id::unique(("alert shown", id)), true, 0.14);
    let frame = Frame::new()
        .fill(Color32::from_rgb(44, 44, 46))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(22)))
        .corner_radius(14.0)
        .inner_margin(egui::Margin { left: 18, right: 18, top: 20, bottom: 16 })
        .shadow(egui::Shadow { offset: [0, 14], blur: 44, spread: 0, color: Color32::from_black_alpha(150) });
    let area = egui::Modal::default_area(egui::Id::unique(("alert", id)))
        .anchor(Align2::CENTER_CENTER, vec2(0.0, -30.0 + 8.0 * (1.0 - shown)));
    let response = egui::Modal::new(egui::Id::unique(("alert", id)))
        .area(area)
        .backdrop_color(Color32::from_black_alpha((80.0 * shown) as u8))
        .frame(frame)
        .show(ctx, |ui| {
            ui.multiply_opacity(shown);
            ui.set_width(width_of_alert - 36.0);
            let mut answer: Option<usize> = None;
            ui.vertical_centered(|ui| {
                // The icon, in a rounded tile as an app's icon is.
                let (tile, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                ui.painter().rect_filled(tile, 13.0, Color32::from_rgb(68, 68, 72));
                ui.painter().rect_stroke(
                    tile,
                    13.0,
                    Stroke::new(1.0, Color32::from_white_alpha(18)),
                    StrokeKind::Inside,
                );
                icons::paint(ui.painter(), icon, Rect::from_center_size(tile.center(), vec2(30.0, 30.0)), TEXT);
                ui.add_space(12.0);
                ui.add(
                    egui::Label::new(egui::RichText::new(title).font(semibold(13.5)).color(Color32::WHITE))
                        .halign(Align::Center)
                        .wrap(),
                );
                if !message.is_empty() {
                    ui.add_space(5.0);
                    ui.add(
                        egui::Label::new(egui::RichText::new(message).size(11.5).color(TEXT_DIM))
                            .halign(Align::Center)
                            .wrap(),
                    );
                }
                ui.add_space(16.0);
            });
            // The buttons side by side, each the same width: Cancel first, then the answers.
            let gap = 8.0;
            let size = vec2((ui.available_width() - gap * (labels.len() as f32 - 1.0)) / labels.len() as f32, 28.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (at, label) in labels.iter().enumerate() {
                    let yes = at == default;
                    let (place, button) = ui.allocate_exact_size(size, Sense::click());
                    let fill = match (yes, button.is_pointer_button_down_on(), button.hovered()) {
                        (_, true, _) => Color32::from_white_alpha(52),
                        (true, _, _) | (_, _, true) => Color32::from_white_alpha(34),
                        _ => Color32::from_white_alpha(22),
                    };
                    ui.painter().rect_filled(place, 8.0, fill);
                    // The answer Return gives has a faint ring, as the default button does.
                    if yes {
                        ui.painter().rect_stroke(
                            place,
                            8.0,
                            Stroke::new(1.0, Color32::from_white_alpha(30)),
                            StrokeKind::Inside,
                        );
                    }
                    let ink = if yes && destructive { red } else { Color32::WHITE };
                    let font = if yes { semibold(13.0) } else { FontId::proportional(13.0) };
                    ui.painter().text(place.center(), Align2::CENTER_CENTER, label, font, ink);
                    if button.clicked() {
                        answer = Some(at);
                    }
                }
            });
            answer
        });
    let (enter, escape) =
        ctx.input(|input| (input.key_pressed(egui::Key::Enter), input.key_pressed(egui::Key::Escape)));
    if shown < 1.0 {
        ctx.request_repaint();
    }
    let answer = response.inner.or(if escape {
        Some(0)
    } else if enter {
        Some(default)
    } else {
        None
    });
    if answer.is_some() {
        // The next alert fades in again.
        ctx.animate_bool_with_time(egui::Id::unique(("alert shown", id)), false, 0.0);
    }
    answer
}

/// Carries on a drag across a list's rows (see `Sweep`): while the pointer is in the list,
/// everything from the row it started on to the row under the pointer is picked out, and the
/// list scrolls when the pointer nears its top or bottom; once the pointer leaves the list,
/// what is picked is handed to `carry`. The drag ends when the button is let go.
#[allow(clippy::too_many_arguments)]
fn sweep_rows(
    ui: &mut egui::Ui,
    state: &mut HomeState,
    which: crate::home::Picking,
    rows: &[(usize, Rect)],
    order: &[usize],
    list: Rect,
    pointer: Option<egui::Pos2>,
    down: bool,
    carry: impl FnOnce(Vec<usize>),
) {
    let Some(mut sweep) = state.sweep.filter(|sweep| sweep.list == which) else { return };
    if !down {
        state.sweep = None;
        return;
    }
    let Some(at) = pointer else { return };
    if sweep.carried {
        return;
    }
    if !list.contains(at) {
        let picked = if state.picked_songs.is_empty() || which != crate::home::Picking::Songs {
            sweep.from.into_iter().collect()
        } else {
            // In the list's order, whatever order they were picked in.
            let picked: std::collections::HashSet<usize> = state.picked_songs.iter().copied().collect();
            order.iter().copied().filter(|at| picked.contains(at)).collect()
        };
        carry(picked);
        sweep.carried = true;
        state.sweep = Some(sweep);
        return;
    }
    if sweep.keeps || at.distance(sweep.start) < 3.0 {
        return;
    }
    // The row under the pointer, or the first or last in view when it is above or below them
    // all. `rows` are the rows in view; `order` is every row of the list, in order, so a sweep
    // goes on picking when the row it started on has scrolled out of view.
    let under = rows.iter().find(|(_, row)| at.y < row.max.y + 1.0).or(rows.last()).map(|(index, _)| *index);
    if let (Some(from), Some(to)) = (sweep.from.and_then(|f| order.iter().position(|i| *i == f)), under)
        && let Some(to) = order.iter().position(|i| *i == to)
    {
        let (a, b) = (from.min(to), from.max(to));
        state.picked_songs = order[a..=b].to_vec();
    }
    // Near the top or bottom, the list scrolls on.
    let edge = 24.0;
    if at.y < list.min.y + edge {
        ui.scroll_with_delta(vec2(0.0, 8.0));
        ui.ctx().request_repaint();
    } else if at.y > list.max.y - edge {
        ui.scroll_with_delta(vec2(0.0, -8.0));
        ui.ctx().request_repaint();
    }
}

/// The playlists a song's menu offers to add it to, by their places: all of them, except the
/// playlist in front when the menu is for one of its items (the song is in it already).
fn playlists_to_add_to(state: &HomeState, in_playlist: bool) -> Vec<usize> {
    let front = state.services.front_at();
    (0..state.services.list.len()).filter(|at| !(in_playlist && *at == front)).collect()
}

/// The songs a song's menu acts on (Export…, Delete…): in a library, the songs picked out with
/// it when it is one of them, else this song alone; from a playlist (an item or its title bar),
/// this song alone, whatever was picked out in a library before.
fn songs_menu_acts_on(state: &HomeState, index: usize, in_playlist: bool) -> Vec<usize> {
    if !in_playlist && state.picked_songs.contains(&index) { state.picked_songs.clone() } else { vec![index] }
}

/// The songs a song's menu adds to a playlist (Add to the playlist in front, Add to Playlist ▸),
/// as dragging them does: in a library, the songs picked out with it when it is one of them;
/// from a playlist, the songs of the items picked out with its item when that is one of several
/// picked, in the playlist's order; else this song alone. `item` is the item's place, from a
/// playlist.
fn songs_menu_adds(show: &Show, state: &HomeState, index: usize, item: Option<usize>) -> Vec<usize> {
    use crate::service::Item;
    let Some(place) = item else { return songs_menu_acts_on(state, index, false) };
    let items = &state.services.front().items;
    let picks = &state.item_picks;
    if !(picks.several() && picks.places.contains(&place)) {
        return vec![index];
    }
    let mut places = picks.places.clone();
    places.sort_unstable();
    places
        .iter()
        .filter_map(|at| match items.get(*at) {
            Some(Item::Song { key, .. }) => playlist_song(show, state, key).filter(|song| !state.app_made(*song)),
            _ => None,
        })
        .collect()
}

/// What says that a slide, or something on it, comes and goes as the file it came from has it.
pub(crate) fn as_in_the_file() -> &'static str {
    t("left.song.animation.file", "As in the File")
}

/// A song's right-click menu, in the library or for an item of the playlist in front (`item`,
/// its place there), which then isn't offered as a playlist to add it to, and acts on this song
/// alone but for Add to Playlist. From a playlist its Delete is "Delete from Library…", at
/// the foot of the item's menu (see [`delete_song_from_library`]), so it is never taken for
/// Remove from Playlist.
pub fn song_menu(
    ui: &mut egui::Ui,
    show: &Show,
    state: &mut HomeState,
    commands: &mut Vec<Command>,
    index: usize,
    asks: &mut SongAsks,
    item: Option<usize>,
) {
    let in_playlist = item.is_some();
    let front = state.services.front().name.clone();
    // The songs an add takes: this one, or those picked with it, as a drag would carry them.
    let adds = songs_menu_adds(show, state, index, item);
    if !in_playlist && ui.button(tf("left.song.add_to", "Add to {list}", &[("list", &front)])).clicked() {
        asks.add = adds.clone();
        ui.close();
    }
    // Another playlist, or a new one; with no other playlist to offer, a new one straight away.
    let others = playlists_to_add_to(state, in_playlist);
    if others.is_empty() {
        if ui
            .button(t("left.song.add_to_new", "Add to New Playlist\u{2026}"))
            .hint(t("left.song.add_to_new.hint", "A new playlist with this in it"))
            .clicked()
        {
            asks.add_to = Some((adds, None));
            ui.close();
        }
    } else {
        // A playlist that has the song already says so.
        let item = state.song_keys.get(index).map(|key| crate::service::Item::song(key.clone(), String::new()));
        ui.menu_button(t("left.song.add_to_playlist", "Add to Playlist"), |ui| {
            for at in others {
                let Some(playlist) = state.services.list.get(at) else { continue };
                let has = item.as_ref().is_some_and(|item| state.services.place_of(at, item).is_some());
                let label = if has {
                    tf("left.song.in_it_already", "{list} \u{b7} in it already", &[("list", &playlist.name)])
                } else {
                    playlist.name.clone()
                };
                if ui.button(label).clicked() {
                    asks.add_to = Some((adds.clone(), Some(at)));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button(t("left.song.new_playlist", "New Playlist\u{2026}")).clicked() {
                asks.add_to = Some((adds.clone(), None));
                ui.close();
            }
        });
    }
    // The libraries the song is in.
    if let Some(key) = state.song_keys.get(index).cloned() {
        ui.menu_button(t("left.song.libraries", "Libraries"), |ui| {
            if state.libraries.is_empty() {
                ui.label(
                    egui::RichText::new(t(
                        "left.song.libraries.none",
                        "No libraries yet. Make one where playlists and libraries are chosen.",
                    ))
                    .color(TEXT_DIM),
                );
            }
            for library in &mut state.libraries {
                if ui.add(egui::Button::selectable(library.has(&key), library.name.as_str())).clicked() {
                    library.toggle(&key);
                    state.libraries_changed = true;
                }
            }
        });
    }
    ui.separator();
    if ui.button(t("left.rename", "Rename")).clicked() {
        commands.push(Command::Select(index));
        state.bible_open = false;
        state.editing = None;
        state.renaming_song = show.presentations().get(index).map(|song| (song.id, song.title.clone()));
        state.rename_started = true;
        ui.close();
    }
    // A copy beside it: from a playlist's item, a new item just after it too. Command-D does
    // the same to the song open in a library, or to the playlist's item open, so the key is
    // written only on the menu of the one it copies.
    let keyed = match item {
        Some(item) => state.services.chosen == Some(item),
        None => index == show.selected(),
    };
    let duplicate = egui::Button::new(t("left.song.duplicate", "Duplicate"));
    let duplicate = if keyed { duplicate.shortcut_text(crate::keys::with_modifier("D")) } else { duplicate };
    if ui.add(duplicate).clicked() {
        state.song_request = Some((index, crate::home::SongRequest::Duplicate { item }));
        ui.close();
    }
    if ui
        .button(t("left.export", "Export\u{2026}"))
        .hint(t("left.song.export.hint", "Save as a song pack, to open on another computer"))
        .clicked()
    {
        state.export_request = Some(crate::home::ExportRequest::Songs(songs_menu_acts_on(state, index, in_playlist)));
        ui.close();
    }
    let file = Place::of_song(&state.song_keys, &state.song_files_given, index);
    file_window::row(ui, Look::Buttons, file, false, &mut state.show_file_request);
    // Next on the last slide goes back to the first.
    let loops = show.presentations().get(index).is_some_and(|song| song.loops);
    if ui
        .add(egui::Button::selectable(loops, t("left.song.loop", "Loop to First Slide")))
        .hint(t("left.song.loop.hint", "Next on the last slide goes back to the first, for a loop of announcements"))
        .clicked()
    {
        state.song_loop_request = Some(index);
        ui.close();
    }
    // The Announcements layer: the song's slides go round by themselves over everything else
    // (only those that are on).
    let none_on = !show.presentations().get(index).is_some_and(|song| song.slides().any(|(_, slide)| slide.enabled));
    announce_button(
        ui,
        state,
        crate::announcements::Announce::Song(index),
        t(
            "left.song.announce.hint",
            "Its slides go round by themselves over the slides (each for its Go to Next time, or 8 seconds)",
        ),
        none_on.then_some(no_slide_on()),
    );
    // How its slides give way to each other, unless a slide has its own.
    let own_transition = show.presentations().get(index).and_then(|song| song.transition);
    ui.menu_button(t("left.song.transition", "Transition"), |ui| {
        if ui
            .add(egui::Button::selectable(own_transition.is_none(), usual_transition(state.transition)))
            .hint(t("left.song.transition.usual.hint", "The transition chosen under the slides"))
            .clicked()
        {
            state.song_transition_request = Some((index, None));
            ui.close();
        }
        ui.separator();
        let mut look = own_transition.unwrap_or(state.transition);
        let before = look;
        transition_picker(ui, &mut look, "song");
        if look != before
            || (own_transition.is_none()
                && ui.button(t("left.song.transition.use", "Use This for the Presentation")).clicked())
        {
            state.song_transition_request = Some((index, Some(look)));
        }
    });
    // Whether its slides come click by click, as their file has them, or whole.
    if let Some(song) = show.presentations().get(index)
        && song.slides().any(|(_, slide)| slide.has_clicks())
    {
        let now = song.all_at_once();
        ui.menu_button(t("left.song.animation", "Animation"), |ui| {
            let as_in_file = egui::Button::selectable(now == Some(false), as_in_the_file());
            if ui.add(as_in_file).clicked() {
                state.song_at_once_request = Some((index, false));
                ui.close();
            }
            let words = t("left.song.animation.at_once", "Everything at Once");
            let hint =
                t("left.song.animation.at_once.hint", "Every slide comes whole. What leaves at a step still leaves.");
            if ui.add(egui::Button::selectable(now == Some(true), words)).hint(hint).clicked() {
                state.song_at_once_request = Some((index, true));
                ui.close();
            }
        });
    }
    // The theme this song is drawn with.
    let own = show.presentations().get(index).and_then(|song| song.theme);
    ui.menu_button(t("left.song.theme", "Theme"), |ui| {
        let blank = Some(crate::theme_store::BLANK_THEME_ID);
        if ui
            .add(egui::Button::selectable(own == blank, crate::theme_store::blank_theme_name()))
            .hint(t("left.song.theme.blank.hint", "Draw with the built-in text styles on plain black."))
            .clicked()
        {
            state.song_theme_request = Some((index, blank));
            ui.close();
        }
        ui.separator();
        if ui
            .add(egui::Button::selectable(own.is_none(), t("left.song.theme.main", "Main Theme")))
            .hint(t("left.song.theme.main.hint", "The theme presentations use unless they set their own"))
            .clicked()
        {
            state.song_theme_request = Some((index, None));
            ui.close();
        }
        ui.separator();
        for (&id, name) in state.theme_ids.iter().zip(state.themes_shown()) {
            if ui.add(egui::Button::selectable(own == Some(id), name)).clicked() {
                state.song_theme_request = Some((index, Some(id)));
                ui.close();
            }
        }
    });
    if ui.button(t("left.song.edit_words", "Edit Words")).clicked()
        && let Some(song) = show.presentations().get(index)
    {
        commands.push(Command::Select(index));
        state.bible_open = false;
        state.editing = None;
        state.open_words(index, || sp_model::to_song_text(song));
        ui.close();
    }
    // In a library, Delete deletes every song picked out, when this is one of them.
    if !in_playlist && ui.button(t("left.song.delete", "Delete\u{2026}")).clicked() {
        state.confirm_delete_songs = songs_menu_acts_on(state, index, in_playlist);
        ui.close();
    }
}

/// The last choice of a playlist item's menu when the item is a song: deletes the song itself
/// (from the library, every playlist and every library), after asking. After Remove from
/// Playlist, which only takes the item out.
fn delete_song_from_library(ui: &mut egui::Ui, state: &mut HomeState, song: usize) {
    let hint =
        t("left.song.delete_from_library.hint", "Deletes the presentation itself, not just this item, after asking");
    if ui.button(t("left.song.delete_from_library", "Delete from Library\u{2026}")).hint(hint).clicked() {
        state.confirm_delete_songs = songs_menu_acts_on(state, song, true);
        ui.close();
    }
}

/// A field over a row, for retyping its name. Returns `Some(Some(name))` when Return is pressed
/// or the field is left, and `Some(None)` on Escape.
fn rename_in_row(
    ui: &mut egui::Ui,
    typed: &mut String,
    look: &Lettering,
    at: egui::Pos2,
    right: f32,
    starts: bool,
) -> Option<Option<String>> {
    let field = rename_field_at(ui, "playlist item", starts, typed, look, at, right);
    name_typed(&field);
    let (enter, escape) = ui.input(|input| (input.key_pressed(egui::Key::Enter), input.key_pressed(egui::Key::Escape)));
    if escape {
        Some(None)
    } else if enter || field.lost_focus() {
        Some(Some(typed.clone()))
    } else {
        None
    }
}

/// A search field and the songs it finds, as the find box does (`song_search`), to choose one
/// (to fill a placeholder); with nothing typed, the first songs there are. Returns the song
/// clicked, by its place among the songs.
pub fn song_picker(ui: &mut egui::Ui, show: &Show, state: &mut HomeState) -> Option<usize> {
    let id = ui.make_persistent_id("song picker");
    let mut typed = ui.data_mut(|data| data.get_temp::<String>(id)).unwrap_or_default();
    let field = ui.add(
        egui::TextEdit::singleline(&mut typed)
            .hint_text(t("left.song_picker.search", "Search the library"))
            .desired_width(220.0),
    );
    if typed.is_empty() && !field.has_focus() {
        field.request_focus();
    }
    let (epoch, hidden) = (state.lists.songs.epoch(), state.hidden_slots());
    let picker = &mut state.song_picker;
    let picking = picker.waiting && crate::song_search::picking(ui.ctx(), picker.place);
    let removed = &state.removed_songs;
    let wanted = typed.trim();
    let found = picker.finder.rows(wanted, epoch, show, hidden, removed, None, &state.song_keys, ui.ctx());
    let failed = found.is_err();
    picker.waiting = false;
    match found {
        Ok(_) if wanted.is_empty() => {
            let songs = 0..show.presentations().len().min(state.song_keys.len());
            let offered = songs.filter(|at| !hidden.contains(at) && !removed.contains(at));
            picker.found = offered.take(crate::home::SongPicker::LISTED).map(|at| (at, 0, None)).collect();
        }
        Ok(Some(rows)) if !picking => picker.found = rows.to_vec(),
        // The songs there were stay until the newest are there, and under a press.
        Ok(_) => {
            picker.waiting = true;
            if picking && !ui.input(|input| input.pointer.primary_down()) {
                ui.ctx().request_repaint();
            }
        }
        Err(_) => picker.found.clear(),
    }
    let waiting = picker.waiting;
    ui.data_mut(|data| data.insert_temp(id, typed));
    let mut picked = None;
    let list = egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
        for (index, _, line) in &state.song_picker.found {
            let Some(song) = show.presentations().get(*index).filter(|_| !state.removed_songs.contains(index)) else {
                continue;
            };
            // A song the playlist in front has already says so, at its right.
            let mut button = egui::Button::new(song.title.as_str()).frame(false);
            let key = state.song_keys.get(*index).cloned().unwrap_or_default();
            if state.services.place_of(state.services.front_at(), &crate::service::Item::song(key, "")).is_some() {
                button = button.shortcut_text(t("left.song_picker.in_playlist", "In this playlist"));
            }
            let mut clicked = ui.add(button).clicked();
            // The line of its words found, or its first: a click on it is one on the song.
            let line = line.as_deref().unwrap_or_else(|| crate::song_search::first_line(song)).trim();
            if !line.is_empty() {
                let line = egui::RichText::new(line).size(11.5).color(TEXT_DIM);
                let line = egui::Label::new(line).truncate().selectable(false).sense(Sense::click());
                clicked |= ui.add(line).no_hint().clicked();
            }
            if clicked {
                picked = Some(*index);
            }
        }
        if state.song_picker.found.is_empty() {
            let nothing = if failed {
                t("find.failed.library", "Couldn't search the library")
            } else if waiting {
                t("find.looking.library", "Looking in the library\u{2026}")
            } else {
                t("find.nothing", "Nothing found")
            };
            ui.label(egui::RichText::new(nothing).color(TEXT_DIM));
        }
    });
    state.song_picker.place = Some(list.inner_rect);
    if picked.is_some() {
        ui.data_mut(|data| data.remove::<String>(id));
    }
    picked
}

/// What a playlist item's row, its bar over the slides or its menu asks for, carried out
/// once the frame is drawn.
pub enum ItemAsk {
    /// Open the item: it becomes the open one and the slides scroll to it. Nothing changes on
    /// the screens.
    Open(usize),
    Earlier(usize),
    Later(usize),
    Remove(usize),
    Rename(usize),
    /// A placeholder filled with a song, by its place among the songs.
    Fill(usize, usize),
    /// A Bible passage opened on the Bible page, with the translations and options it was
    /// kept with, to change it or to read round it.
    Bible(usize),
}

/// A playlist item's one menu, wherever it is opened: its row's ⋯ or a right-click on the row
/// (a header's too), and the ⋯ or a right-click on its title bar over the slides. For a song,
/// Add Slide and the song's own menu under Song; Play on Announcements Layer for a picture, a
/// video or a media playlist; the Version section; then what [`item_moves`] offers (filling a
/// placeholder, renaming, the moves, Remove); for a song, Delete from Library… last.
#[allow(clippy::too_many_arguments)]
pub fn item_menu(
    ui: &mut egui::Ui,
    show: &Show,
    state: &mut HomeState,
    commands: &mut Vec<Command>,
    index: usize,
    ask: &mut Option<ItemAsk>,
    asks: &mut SongAsks,
) {
    use crate::service::Item;
    let song = match state.services.front().items.get(index) {
        Some(Item::Song { key, .. }) => playlist_song(show, state, key).filter(|at| !state.app_made(*at)),
        _ => None,
    };
    if let Some(song) = song {
        if ui
            .button(t("slides.add_slide", "Add Slide"))
            .hint(t("slides.add_slide.hint", "Add a slide laid out like the last one"))
            .clicked()
        {
            state.add_slide = Some(song);
            ui.close();
        }
        ui.menu_button(t("left.item.song", "Presentation"), |ui| {
            song_menu(ui, show, state, commands, song, asks, Some(index))
        });
        ui.separator();
    }
    let announced = match state.services.front().items.get(index) {
        Some(Item::Media { id, .. }) => Some(crate::announcements::Announce::Media(*id)),
        Some(Item::MediaPlaylist { id, .. }) => Some(crate::announcements::Announce::MediaPlaylist(*id)),
        _ => None,
    };
    if let Some(what) = announced {
        // A media playlist with nothing in it to play (every item off, or none in the bin): Play
        // is greyed, saying so.
        let empty = match what {
            crate::announcements::Announce::MediaPlaylist(id) => playlist_has_nothing_on(state, show.media(), id),
            _ => false,
        };
        let hint = t("left.item.announce.hint", "It goes round by itself over the slides until it is cleared");
        announce_button(ui, state, what, hint, empty.then_some(nothing_to_play()));
        if let crate::announcements::Announce::Media(id) = what
            && let Some(item) = show.media().iter().find(|item| item.id == id)
        {
            let missing = state.files.unavailable(&item.path) == Some(crate::media::Unavailable::Missing);
            file_window::row(ui, Look::Buttons, Place::of_media(item), missing, &mut state.show_file_request);
        }
        ui.separator();
    }
    version_section(ui, state, index);
    item_moves(ui, show, state, index, ask);
    if let Some(song) = song {
        delete_song_from_library(ui, state, song);
    }
}

/// A Version section in a playlist item's menu, once some theme has a version: every version,
/// the one it shows in marked, picked with one click, then a separator. Nothing otherwise.
pub fn version_section(ui: &mut egui::Ui, state: &mut HomeState, index: usize) {
    if can_show_with(state, index) {
        crate::live_tabs::menu_heading(ui, t("left.item.version", "Version"));
        show_with_menu(ui, state, index, false);
        ui.separator();
    }
}

/// Whether a playlist item (by its place in the playlist in front) can be shown in a theme
/// version: a song or a passage, once some theme has a version.
pub fn can_show_with(state: &HomeState, index: usize) -> bool {
    !state.versions.is_empty()
        && state.services.front().items.get(index).is_some_and(crate::service::Item::can_show_with)
}

/// What a playlist item shows in when it goes on screen: the usual look or one of the themes'
/// versions, and whether that version stays on after it. It is the playlist's own; the song
/// itself doesn't change. The menu of the item's version button (`heading`, with a line saying
/// it applies in this playlist only), and the Version section of its menus.
pub fn show_with_menu(ui: &mut egui::Ui, state: &mut HomeState, index: usize, heading: bool) {
    use crate::service::ShowWith;
    let Some(item) = state.services.front().items.get(index) else { return };
    let now = item.show_with().filter(|wanted| state.versions.iter().any(|version| version.id == wanted.version));
    if heading {
        crate::live_tabs::menu_heading(ui, t("left.item.version.heading", "When this item goes on screen, show it in"));
    }
    let mut chosen = None;
    if ui.add(egui::Button::selectable(now.is_none(), t("dock.version.the_usual", "The usual look"))).clicked() {
        chosen = Some(None);
    }
    for version in &state.versions {
        let on = now.is_some_and(|wanted| wanted.version == version.id);
        let words = tf("dock.version.the", "The {name} version", &[("name", &version.name)]);
        if ui.add(egui::Button::selectable(on, words)).clicked() {
            chosen = Some(Some(ShowWith { version: version.id, keep: now.is_some_and(|wanted| wanted.keep) }));
        }
    }
    ui.separator();
    let keep = now.is_some_and(|wanted| wanted.keep);
    let kept = ui
        .add_enabled(
            now.is_some(),
            egui::Button::selectable(keep, t("left.item.version.keep", "Keep It After This Item")),
        )
        .hint(t(
            "left.item.version.keep.hint",
            "The version stays on when the next item goes on screen, until it is switched back",
        ));
    if kept.clicked() {
        chosen = Some(now.map(|wanted| ShowWith { keep: !keep, ..wanted }));
    }
    if heading {
        ui.add_enabled(
            false,
            egui::Button::new(t(
                "left.item.version.only_here",
                "It applies in this playlist only; the presentation itself doesn\u{2019}t change",
            )),
        );
    }
    if let Some(chosen) = chosen {
        state.services.set_show_with(index, chosen);
        ui.close();
    }
}

/// Play on Announcements Layer, for a song, a picture, a video or a media playlist; Stop
/// Announcements while it plays there. `nothing` says why there is nothing to play (a media
/// playlist with nothing in it, a song with every slide off): then Play is greyed, with that as
/// its hover.
pub fn announce_button(
    ui: &mut egui::Ui,
    state: &mut HomeState,
    what: crate::announcements::Announce,
    hint: &str,
    nothing: Option<&str>,
) {
    let announcing = state.announcement_live.as_ref().is_some_and(|(live, _)| *live == what);
    let (label, hint) = if announcing {
        (
            t("media.announce.stop", "Stop Announcements"),
            t("media.announce.stop.hint", "Take it off the Announcements layer"),
        )
    } else {
        (t("media.announce.play", "Play on Announcements Layer"), hint)
    };
    let can = announcing || nothing.is_none();
    let button = ui.add_enabled(can, egui::Button::new(label)).hint(hint);
    // Only the pointer's click starts or stops them: never Return or Space on it while it has
    // the keyboard.
    if clicked_by_pointer(&button.reason(nothing.unwrap_or_default())) {
        state.announcement_request = Some((!announcing).then_some(what));
        ui.close();
    }
}

/// Why a media playlist's Play is greyed, in the words the app refuses with.
pub fn nothing_to_play() -> &'static str {
    t("media.nothing_to_play", "That media playlist has nothing in it to play")
}

/// Why a song's Play on Announcements Layer is greyed, in the words the app refuses with.
fn no_slide_on() -> &'static str {
    t("left.song.no_slide_on", "That presentation has no slide that is on")
}

/// The part of a playlist item's menu that is about its place in the playlist: filling a
/// placeholder, renaming a header or a placeholder, moving it up or down, taking it out.
fn item_moves(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, index: usize, ask: &mut Option<ItemAsk>) {
    use crate::service::Item;
    if matches!(state.services.front().items.get(index), Some(Item::Placeholder { .. })) {
        ui.menu_button(t("left.item.fill", "Fill from the Library"), |ui| {
            if let Some(song) = song_picker(ui, show, state) {
                *ask = Some(ItemAsk::Fill(index, song));
                ui.close();
            }
        });
    }
    let items = &state.services.front().items;
    let item = items.get(index);
    if matches!(item, Some(Item::Passage(_))) {
        if ui
            .button(t("left.item.open_bible", "Open on the Bible Page"))
            .hint(t("left.item.open_bible.hint", "With the translations and options it was kept with"))
            .clicked()
        {
            *ask = Some(ItemAsk::Bible(index));
            ui.close();
        }
        ui.separator();
    }
    if matches!(item, Some(Item::Placeholder { .. } | Item::Header { .. })) {
        if ui.button(t("left.rename", "Rename")).clicked() {
            *ask = Some(ItemAsk::Rename(index));
            ui.close();
        }
        ui.separator();
    }
    // With several picked out, this one among them, they all move (one place each, together)
    // and they all go.
    let picks = &state.item_picks;
    let these = items_acted_on(state, index);
    let (first, last) = (these.first().copied().unwrap_or(index), these.last().copied().unwrap_or(index));
    let (up, down) = match these.len() {
        1 => (t("left.move_up", "Move Up").to_owned(), t("left.move_down", "Move Down").to_owned()),
        many => {
            let n = crate::i18n::count(many as u64);
            (
                tf("left.item.move_up_many", "Move {n} Up", &[("n", &n)]),
                tf("left.item.move_down_many", "Move {n} Down", &[("n", &n)]),
            )
        }
    };
    let up = ui.add_enabled(first > 0, egui::Button::new(up));
    if up.reason(t("left.at_top", "Already at the top")).clicked() {
        *ask = Some(ItemAsk::Earlier(index));
        ui.close();
    }
    let down = ui.add_enabled(last + 1 < items.len(), egui::Button::new(down));
    if down.reason(t("left.at_bottom", "Already at the bottom")).clicked() {
        *ask = Some(ItemAsk::Later(index));
        ui.close();
    }
    ui.separator();
    let label = if picks.several() && picks.places.contains(&index) {
        let n = crate::i18n::count(picks.places.len() as u64);
        tf("left.item.remove_many", "Remove {n} Items from Playlist", &[("n", &n)])
    } else {
        t("left.item.remove", "Remove from Playlist").to_owned()
    };
    if ui.button(label).hint(t("left.item.remove.hint", "Takes it out of this playlist only")).clicked() {
        *ask = Some(ItemAsk::Remove(index));
        ui.close();
    }
}

/// The playlist items Delete takes out: those picked out, or else the one open.
pub fn items_to_take_out(state: &mut HomeState) -> Vec<usize> {
    state.item_picks.check(&state.services);
    if state.item_picks.places.is_empty() {
        state.services.chosen.into_iter().collect()
    } else {
        state.item_picks.places.clone()
    }
}

/// The song chosen once this drawing's commands are carried out.
pub fn to_be_selected(show: &Show, commands: &[Command]) -> usize {
    let asked = commands.iter().rev().find_map(|command| match command {
        Command::Select(song) => Some(*song),
        _ => None,
    });
    asked.unwrap_or(show.selected())
}

/// Carries out what a playlist item's row, bar or menu asked for.
pub fn carry_out_item_ask(show: &Show, state: &mut HomeState, commands: &mut Vec<Command>, ask: ItemAsk) {
    use crate::service::Item;
    match ask {
        ItemAsk::Rename(index) => state.rename_item(index),
        ItemAsk::Open(index) => {
            let Some(item) = state.services.front().items.get(index).cloned() else { return };
            let song = match &item {
                Item::Song { key, .. } => playlist_song(show, state, key),
                _ => None,
            };
            let selected = song.unwrap_or_else(|| to_be_selected(show, commands));
            state.open_the_item(index, Some(selected), show.live());
            // Opened again, it counts as chosen too: Next goes by it, not by what a command put up.
            state.opened_here();
            // Delete then takes it (or the items picked with it) out of the playlist.
            state.picking = crate::home::Picking::Items;
            // The slides scroll to it, even if it was the one last scrolled to.
            state.slides_jump_to = Some(index);
            match item {
                Item::Song { .. } => {
                    if let Some(at) = song {
                        commands.push(Command::Select(at));
                        state.bible_open = false;
                    }
                }
                // Shown with the rest of the playlist: a passage as its slides, a picture, a
                // video or a media playlist as a tile to click to put it on the screens (a
                // placeholder shows nothing). Opening changes nothing on the screens, and
                // nothing on the Bible page.
                Item::Passage(_) | Item::Media { .. } | Item::MediaPlaylist { .. } | Item::Placeholder { .. } => {
                    state.bible_open = false;
                }
                Item::Header { .. } => {}
            }
        }
        ItemAsk::Bible(index) => {
            if let Some(Item::Passage(saved)) = state.services.front().items.get(index).cloned() {
                state.open_the_item(index, Some(to_be_selected(show, commands)), show.live());
                state.opened_here();
                state.bible_open = true;
                state.bible.open_saved(&saved, show.live().map(|at| at.presentation), crate::home::SlidesOf::Page);
            }
        }
        ItemAsk::Fill(index, song) => {
            if let (Some(key), Some(found)) = (state.song_keys.get(song), show.presentations().get(song)) {
                let item = Item::song(key.clone(), found.title.clone());
                if fill_placeholder(state, index, item) {
                    commands.push(Command::Select(song));
                    state.bible_open = false;
                }
            }
        }
        // With several picked out, this one among them, they all move together and stay picked.
        ItemAsk::Earlier(index) | ItemAsk::Later(index) => {
            let earlier = matches!(ask, ItemAsk::Earlier(_));
            let these = items_acted_on(state, index);
            if these.len() == 1 {
                state.move_items_with(|services| services.nudge(index, earlier));
            } else if let Some(now) = state.move_items_with(|services| services.nudge_many(&these, earlier)) {
                state.item_picks.places = now;
                state.item_picks.made_in(&state.services);
            }
        }
        // With several picked out, this one among them, they all go.
        ItemAsk::Remove(index) => {
            let places = items_acted_on(state, index);
            state.take_out_items(state.services.current, &places);
        }
    }
}

/// Fills a placeholder of the playlist in front (by its place) with an item, as its menu's Fill
/// with Song, its tile and a drop onto it do; it becomes the open item. A song (or passage) the
/// playlist has already, elsewhere, goes in all the same (sung again), the one there staying
/// where it is, and a quiet notice says so ("Added Harbour Lights to Sunday again."). True when
/// it was filled.
pub fn fill_placeholder(state: &mut HomeState, index: usize, item: crate::service::Item) -> bool {
    let front = state.services.front_at();
    let title = item.title().to_owned();
    let again = state.services.place_of(front, &item).is_some_and(|was| was != index);
    let filled = state.services.fill(index, item);
    if filled
        && again
        && let Some(said) = said_again(&[title.as_str()], 1, &state.services.front().name)
    {
        state.notices.info(said);
    }
    filled
}

/// A result of the find box (`found`, as `item`) has been let go over the playlist in front:
/// onto the placeholder at `onto`, or else between rows, `slot` items above it. It goes in
/// without being opened, and the search stays for the next one, its box giving the keyboard
/// back to the show: the open item stays open, what is picked stays picked, and the slides stay
/// on what they show. Its row flashes, and is brought into view. A song or passage the playlist
/// has already goes in again, and a quiet notice says so. A song of the song catalog that went
/// in joins the library.
fn found_dropped_in_playlist(
    ctx: &egui::Context,
    state: &mut HomeState,
    onto: Option<usize>,
    slot: usize,
    item: crate::service::Item,
    found: &crate::home::FoundDrag,
) {
    crate::home::rest_search(ctx, state);
    state.item_picks.check(&state.services);
    let front = state.services.front_at();
    let top_before = state.slides_top.map(|(top, _)| top);
    let again = state.services.place_of(front, &item).is_some();
    // Where it went, and where the items under it moved down from (none for a placeholder).
    let (went, pushed) = match onto {
        Some(onto) => (state.services.fill_in(front, onto, item), None),
        None => {
            let at = state.services.put_at(slot, item);
            (Some(at), Some(at))
        }
    };
    let Some(at) = went else { return };
    // In the playlist already, it goes in again (sung again later), and a quiet notice says so.
    if again && let Some(said) = said_again(&[found.name.as_str()], 1, &state.services.front().name) {
        state.notices.info(said);
    }
    match pushed {
        Some(pushed) => state.item_put_in(pushed),
        None => state.item_picks.kept_across(None, &state.services),
    }
    crate::home::found_placed(state, found);
    // Put in above the item at the top of the slides, or into a placeholder above it, it would
    // push that item down: the slides keep it where it is (`slides_top` names it by its place
    // now).
    let above = |top: usize| pushed.is_some_and(|pushed| pushed <= top) || onto.is_some_and(|onto| onto < top);
    if let (Some(before), Some((top, into))) = (top_before, state.slides_top)
        && above(before)
    {
        state.slides_hold = Some((top, into, crate::home::SLIDES_HOLD_PASSES));
    }
    let uid = state.services.front().uids().get(at).copied();
    state.drop_flash = uid.map(|uid| (uid, ctx.input(|input| input.time)));
    state.playlist_scroll_to = Some(at);
    ctx.request_repaint();
}

/// The items of the playlist in front a menu opened on the item at `index` acts on: those
/// picked out, in order, when it is one of several picked; else it alone.
fn items_acted_on(state: &HomeState, index: usize) -> Vec<usize> {
    let picks = &state.item_picks;
    let mut places = if picks.several() && picks.places.contains(&index) { picks.places.clone() } else { vec![index] };
    places.sort_unstable();
    places.dedup();
    places
}

/// A drag starting on a playlist row: on one of several picked out it moves them all; on any
/// other row it picks that row alone, as the Finder does.
fn picked_to_move(state: &mut HomeState, index: usize) {
    if !state.item_picks.places.contains(&index) {
        state.item_picks.places = vec![index];
        state.item_picks.anchor = Some(index);
        state.item_picks.made_in(&state.services);
    }
}

/// Whether ↑ and ↓ go through the song list or the playlist: in the Service view, with nothing
/// being typed and the find box not being typed in (a search left open after a drop gave the
/// keys back doesn't count).
pub fn list_keys_work(ui: &egui::Ui, state: &HomeState) -> bool {
    // Not under an open menu, where the arrows move between its choices, nor under the list of
    // keys.
    !ui.ctx().text_edit_focused()
        && !state.typing_in_find()
        && state.edit_kind().is_none()
        && !state.bible_open
        && !state.key_sheet
        && !egui::Popup::is_any_open(ui.ctx())
}

/// The items of the playlist in front, in running order: each with its number, its title, a
/// small mark for a Bible passage, a video or picture, a media playlist or a placeholder, the
/// tally dot on the one on screen, and a "more" button; headers are small capital lines. Rows
/// are dragged up and down to change the order.
fn playlist_items(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, commands: &mut Vec<Command>) {
    use crate::service::Item;
    let hidden = state.bible.places();
    let removed = state.removed_songs.clone();
    let listed = |index: usize| !hidden.contains(&index) && !removed.contains(&index);
    // A song in a playlist is found by the name its file gave it; one saved before it had a
    // file is found by its title.
    let song_at = |keys: &[String], key: &str| {
        let by_title = key.strip_prefix("title:");
        keys.iter()
            .position(|have| have == key)
            .or_else(|| by_title.and_then(|title| show.presentations().iter().position(|song| song.title == title)))
            .filter(|index| listed(*index))
    };
    let items = state.services.front().items.clone();
    // Each song item's song and library, looked up again only when the songs, the items or
    // the libraries change, not for every row on every frame.
    let epoch = state.lists.songs.epoch();
    let kept = state
        .lists
        .playlist_rows
        .get(|(made_in, made_of, libraries)| *made_in == epoch && *made_of == items && *libraries == state.libraries);
    let looked_up = match kept {
        Some(looked_up) => looked_up,
        None => {
            let looked_up = items
                .iter()
                .map(|item| match item {
                    Item::Song { key, .. } => {
                        (song_at(&state.song_keys, key), library_of(state, key).map(str::to_owned))
                    }
                    _ => (None, None),
                })
                .collect();
            state.lists.playlist_rows.keep((epoch, items.clone(), state.libraries.clone()), looked_up)
        }
    };
    let live_in = show.live().map(|at| at.presentation);
    // The passage on screen, by its slides' title and as its place keeps it (see `holds_kept`).
    // One a command put there is the open item's, or no item's.
    let reading = live_in.and_then(|at| state.reading_item(at, state.open_item()));
    let from_page = |at: &usize| hidden.contains(at) && !state.bible.for_commands(*at);
    let live_passage = live_in.filter(from_page).and_then(|at| {
        let title = show.presentations().get(at)?.title.clone();
        let kept = state.bible.passage_held(at, &title).0;
        Some((title, kept))
    });
    let shows_passage =
        |lookup: &str| live_passage.as_ref().is_some_and(|(title, kept)| lookup == title || lookup == kept);
    // The item the slide on screen is from: of a song or passage the playlist has twice, only
    // the copy it went on screen from is marked ([`HomeState::item_on_screen`]).
    let slide_holds: Vec<usize> = (0..items.len())
        .filter(|index| match &items[*index] {
            Item::Song { .. } => live_in.is_some() && looked_up.get(*index).and_then(|(found, _)| *found) == live_in,
            Item::Passage(saved) => shows_passage(&saved.lookup) || reading == Some(*index),
            _ => false,
        })
        .collect();
    let slide_live = state.item_on_screen(&slide_holds);
    let filtering = !state.filter.trim().is_empty();
    // Items picked out let go once the playlist has changed under them.
    state.item_picks.check(&state.services);
    let mods = ui.input(|input| input.modifiers);
    // The row of an item just dropped into flashes, by its place now; the window is drawn
    // again only while it does.
    let flash_at = match state.drop_flash {
        Some((uid, since)) => match drop_flash(ui.input(|input| input.time) - since) {
            Some(flash) => {
                if flash.again > 0.0 {
                    ui.ctx().request_repaint_after_secs(flash.again as f32);
                } else {
                    ui.ctx().request_repaint();
                }
                state.services.front().place_of_uid(uid).map(|at| (at, flash))
            }
            None => {
                state.drop_flash = None;
                None
            }
        },
        None => None,
    };

    // What a click on a row asks for, carried out after the list is drawn.
    let mut ask: Option<ItemAsk> = None;
    let mut asks = SongAsks::default();
    // Rows can be dragged up and down to change the order (not while the list is filtered).
    let mut rows: Vec<Rect> = Vec::new();
    // The item each row is, in step with `rows`.
    let mut row_items: Vec<usize> = Vec::new();
    let mut dragging = None;
    let mut dropped = None;
    // The row clicked, picked out once every row is known (a Shift-click picks a run of them).
    let mut clicked = None;
    let mut renamed: Option<Option<String>> = None;
    // The header or placeholder whose name is being typed.
    let renaming_at = state.renaming_header.as_ref().and_then(|(uid, _)| state.services.front().place_of_uid(*uid));
    let mut rename_started = std::mem::take(&mut state.rename_started);
    // The row of the item on screen is brought into view when another item goes on screen.
    let on_screen = items.iter().enumerate().position(|(index, item)| match item {
        Item::Song { .. } | Item::Passage(_) => Some(index) == slide_live,
        Item::Media { id, .. } => {
            show.live_media().and_then(|at| show.media().get(at)).is_some_and(|m| m.id == *id)
                || crate::announcements::shows_item(state, *id)
        }
        Item::MediaPlaylist { id, .. } => {
            state.media_playing == Some(*id) || crate::announcements::plays_playlist(state, *id)
        }
        Item::Header { .. } | Item::Placeholder { .. } => false,
    });
    let follow = if on_screen != state.live_row_seen {
        state.live_row_seen = on_screen;
        on_screen
    } else {
        None
    };
    let list = egui::ScrollArea::vertical().id_salt("playlist items").auto_shrink([false, false]).show(ui, |ui| {
        if items.is_empty() {
            ui.add_space(12.0);
            ui.label(
                egui::RichText::new(t(
                    "left.empty.playlist",
                    "Nothing yet. Use Add to playlist below, drag presentations here from a library, or drag a \
                         picture or video here from the media strip.",
                ))
                .size(12.5)
                .color(TEXT_FAINT),
            );
        }
        let mut number = 0;
        for (index, item) in items.iter().enumerate() {
            let is_header = matches!(item, Item::Header { .. });
            if !is_header {
                number += 1;
            }
            if filtering && !matches_filter(item.title(), &state.filter) {
                continue;
            }
            // What the row's menu offers, from its "more" button or a right-click.
            let song = looked_up.get(index).and_then(|(found, _)| *found);
            let mut menu =
                |ui: &mut egui::Ui, state: &mut HomeState, ask: &mut Option<ItemAsk>, asks: &mut SongAsks| {
                    item_menu(ui, show, state, commands, index, ask, asks);
                };
            // A header: a small capital line, renamed in place.
            if let Item::Header { name } = item {
                let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.5), Sense::click_and_drag());
                rows.push(row);
                row_items.push(index);
                if state.item_picks.several() && state.item_picks.places.contains(&index) {
                    ui.painter().rect_filled(row, RADIUS, CARD);
                }
                let at = pos2(row.min.x + 10.0, row.min.y + 21.75);
                // Its ⋯ at the right, as every other row has, level with its name.
                let more = Rect::from_center_size(
                    pos2(row.max.x - MORE_EDGE - MORE_BUTTON / 2.0, at.y),
                    egui::Vec2::splat(MORE_BUTTON),
                );
                match state.renaming_header.as_mut().filter(|_| renaming_at == Some(index)) {
                    Some((_, typed)) => {
                        let starts = std::mem::take(&mut rename_started);
                        let look = Lettering::cap(TEXT_DIM);
                        if let Some(done) = rename_in_row(ui, typed, &look, at, more.min.x - 8.0, starts) {
                            renamed = Some(done);
                        }
                    }
                    None => {
                        cap(ui, at, Align2::LEFT_CENTER, name, TEXT_DIM);
                    }
                }
                if response.drag_started() && !filtering {
                    picked_to_move(state, index);
                }
                if response.dragged() && !filtering {
                    dragging = Some(index);
                }
                if drag_let_go(&response) && !filtering {
                    dropped = Some(index);
                }
                if response.double_clicked() {
                    ask = Some(ItemAsk::Rename(index));
                } else if response.clicked() {
                    clicked = Some(index);
                }
                let near = response.hovered() || ui.rect_contains_pointer(more);
                let button = more_button(ui, more, ui.scope_id().with(("item more", index)), near);
                egui::Popup::menu(&button).show(|ui| menu(ui, state, &mut ask, &mut asks));
                response.context_menu(|ui| menu(ui, state, &mut ask, &mut asks));
                continue;
            }
            // Each kind's mark; whether what it names is still here, and on screen now.
            let (icon, missing, live, gone) = match item {
                Item::Song { .. } => {
                    let live = Some(index) == slide_live;
                    (
                        kind_mark(RowKind::Song),
                        song.is_none(),
                        live,
                        t("left.item.gone.song", "This presentation is not open in the library"),
                    )
                }
                Item::Passage(_) => {
                    let live = Some(index) == slide_live;
                    (kind_mark(RowKind::Passage), false, live, "")
                }
                Item::Media { id, .. } => {
                    let found = show.media().iter().position(|media| media.id == *id);
                    let video = found.is_some_and(|at| crate::media::is_video(&show.media()[at].path));
                    let icon = kind_mark(if video { RowKind::Video } else { RowKind::Picture });
                    let live =
                        found.is_some() && found == show.live_media() || crate::announcements::shows_item(state, *id);
                    let gone = t("left.item.gone.media", "This picture or video is no longer in the media bin");
                    (icon, found.is_none(), live, gone)
                }
                Item::MediaPlaylist { id, .. } => {
                    let found = state.media_playlists.iter().any(|playlist| playlist.id == *id);
                    let live = state.media_playing == Some(*id) || crate::announcements::plays_playlist(state, *id);
                    (
                        kind_mark(RowKind::MediaPlaylist),
                        !found,
                        live,
                        t("left.item.gone.media_playlist", "This media playlist has been deleted"),
                    )
                }
                // Not missing, but faint: a place kept for something to come.
                Item::Placeholder { .. } => (kind_mark(RowKind::Place), true, false, ""),
                Item::Header { .. } => continue,
            };
            let chosen = state.services.chosen == Some(index);
            let renaming = renaming_at == Some(index) && matches!(item, Item::Placeholder { .. });
            // The version it shows in, lit while it is on screen in it.
            let version = item.show_with().and_then(|wanted| {
                let found = state.versions.iter().find(|version| version.id == wanted.version)?;
                Some((found.name.as_str(), live && state.version_switch.lights(index, found.id)))
            });
            // A picture or video goes by its name without the ending (the mark says which it is).
            let media_label = match item {
                Item::Media { name, .. } => Some(crate::media::label(name, show.media())),
                _ => None,
            };
            let look = ListRow {
                number: Some(number),
                title: media_label.as_deref().unwrap_or_else(|| item.title()),
                renaming,
                chosen,
                lit: state.item_picks.several() && state.item_picks.places.contains(&index),
                live,
                faint: missing,
                icon,
                version,
                flash: flash_at.filter(|(at, _)| *at == index).map(|(_, flash)| flash),
                // A placeholder says what it is for below.
                hint: if matches!(item, Item::Placeholder { .. }) {
                    ""
                } else {
                    t(
                        "quickhelp.left.item",
                        "Open this item. Its slides show in the middle; nothing changes on screen.",
                    )
                },
                ..ListRow::default()
            };
            let (mut response, more) = list_row(ui, &look);
            if let Some(song) = song {
                // Leave room between rows for inserting media as a playlist item.
                media_on_song_row(ui, show, state, song, response.rect.shrink2(vec2(0.0, 4.0)));
            }
            // A placeholder is renamed in place, as a header is. The words are set as the row
            // sets its title, in a line as high as the title's and on the middle of it, so they
            // stay on the same pixels whatever the face (the system's, whose own line may be
            // taller or shorter than the title's).
            if renaming && let Some((_, typed)) = state.renaming_header.as_mut() {
                let row = response.rect;
                let starts = std::mem::take(&mut rename_started);
                let at = pos2(row.min.x + 48.0, title_top(row, TITLE_LINE) + TITLE_LINE / 2.0);
                // Faint, as a placeholder's name is, and short of its mark at the right.
                let look = Lettering {
                    line: Some(TITLE_LINE),
                    ..Lettering::plain(FontId::proportional(13.5), TEXT_FAINT.gamma_multiply(0.7))
                };
                let right = more.min.x - MORE_EDGE - 14.0 - 8.0;
                if let Some(done) = rename_in_row(ui, typed, &look, at, right, starts) {
                    renamed = Some(done);
                }
            }
            rows.push(response.rect);
            row_items.push(index);
            if response.drag_started() && !filtering {
                picked_to_move(state, index);
            }
            if response.dragged() && !filtering {
                dragging = Some(index);
            }
            if drag_let_go(&response) && !filtering {
                dropped = Some(index);
            }
            // The library a song is in is said when the pointer rests on its row.
            if let Some(library) = looked_up.get(index).and_then(|(_, library)| library.as_deref()) {
                response =
                    response.status(tf("left.item.in_library", "In the library {library}", &[("library", library)]));
            }
            if missing && !gone.is_empty() {
                response = response.greyed(gone);
            }
            if matches!(item, Item::Placeholder { .. }) {
                response = response.hint(t(
                    "left.item.placeholder.hint",
                    "A place kept for something to come: fill it with a presentation from its menu, or drag a \
                     picture or video onto it",
                ));
            }
            if response.double_clicked() && matches!(item, Item::Placeholder { .. }) {
                ask = Some(ItemAsk::Rename(index));
            }
            if response.clicked() {
                clicked = Some(index);
            }
            // Gone to with ↑ or ↓, or just gone on screen: kept in sight, at once.
            if state.playlist_scroll_to == Some(index) || follow == Some(index) {
                response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                if state.playlist_scroll_to == Some(index) {
                    state.playlist_scroll_to = None;
                }
            }
            let near = response.hovered() || ui.rect_contains_pointer(more);
            let button = more_button(ui, more, ui.scope_id().with(("item more", index)), near);
            egui::Popup::menu(&button).show(|ui| menu(ui, state, &mut ask, &mut asks));
            response.context_menu(|ui| menu(ui, state, &mut ask, &mut asks));
        }
    });
    asks.carry_out(show, state);
    // Picked out as in the Finder: a click picks the item alone, and opens it (a header opens
    // nothing; the slides go to it); Command-click adds or takes away one, Shift-click picks
    // every row from the one last clicked to it. With Command or Shift, only the picking
    // changes, unless one item is left picked. (A click comes when the button is let go, so a
    // drag of several picked items keeps them all.)
    if let Some(index) = clicked {
        let picks = &mut state.item_picks;
        if picks.anchor.is_none() {
            picks.anchor = state.services.chosen;
        }
        crate::home::pick(&mut picks.places, &mut picks.anchor, &row_items, index, mods);
        picks.made_in(&state.services);
        let several = mods.command || mods.shift;
        let open = if several { (picks.places.len() == 1).then(|| picks.places[0]) } else { Some(index) };
        match open {
            Some(open) if matches!(items.get(open), Some(Item::Header { .. })) => state.slides_jump_to = Some(open),
            Some(open) => ask = Some(ItemAsk::Open(open)),
            None => {}
        }
        if several {
            state.picking = crate::home::Picking::Items;
        }
    }
    // Command-A (Ctrl elsewhere) picks every item listed, with nothing being typed.
    if list_keys_work(ui, state) && ui.input(|input| crate::home::command_key(input, egui::Key::A, false)) {
        state.item_picks.places = row_items.clone();
        state.item_picks.made_in(&state.services);
        state.picking = crate::home::Picking::Items;
    }
    // Files dragged from the Finder: the open playlist and its rows are drop targets.
    let (area, current) = (list.inner_rect, state.services.current);
    let target = |after| crate::file_drop::DropTarget::Playlist { index: current, after };
    crate::file_drop::offer(ui, state, crate::file_drop::Place::onto(area, target(None)).where_songs_land());
    for (row, item) in rows.iter().zip(&row_items) {
        let place = crate::file_drop::Place::onto(row.intersect(area), target(Some(*item)));
        crate::file_drop::offer(ui, state, place.outlining(area).line_at(row.max.y.min(area.max.y)));
    }
    // Where a dragged row would land: a line between rows, and on release the move.
    let pointer = ui.input(|input| input.pointer.interact_pos());
    let slot = pointer.map(|at| drop_slot(&rows, at.y));
    // A picture or video carried from the media bin, or a result of the find box (a song, or a
    // Bible passage or verse): dropped on a placeholder it takes its place; dropped between
    // rows it goes there, above or below the row by which half of it the pointer is over.
    if let Some(carried) = Carried::now(ui.ctx()).filter(|carried| carried.lands_on(&target(None)))
        && let Some(at) = pointer.filter(|at| list.inner_rect.contains(*at) && !filtering)
        && let made = carried.items(show, state)
        && let [item] = made.as_slice()
    {
        let onto = rows
            .iter()
            .zip(&row_items)
            .find(|(row, item)| row.contains(at) && matches!(items.get(**item), Some(Item::Placeholder { .. })));
        let slot = drop_slot(&rows, at.y);
        let line = |rows: &[Rect]| {
            rows.get(slot)
                .map_or_else(|| rows.last().map_or(list.inner_rect.min.y + 4.0, |row| row.max.y), |row| row.min.y)
        };
        match onto {
            Some((row, _)) => {
                ui.painter().rect_stroke(*row, RADIUS, Stroke::new(2.0, TEXT), StrokeKind::Inside);
            }
            None => {
                let (left, right) = (list.inner_rect.min.x, list.inner_rect.max.x);
                let y = line(&rows);
                ui.painter().line_segment([pos2(left + 4.0, y), pos2(right - 4.0, y)], Stroke::new(2.0, TEXT));
            }
        }
        if ui.input(|input| input.pointer.any_released()) {
            egui::DragAndDrop::clear_payload(ui.ctx());
            // `slot` counts rows shown, which are every item while nothing filters.
            let place = row_items.get(slot).copied().unwrap_or(items.len());
            let onto = onto.map(|(_, place)| *place);
            match carried.found() {
                Some(found) => found_dropped_in_playlist(ui.ctx(), state, onto, place, item.clone(), found),
                // A picture or video from the media bin is the chosen item where it goes.
                None => match onto {
                    Some(onto) => {
                        fill_placeholder(state, onto, item.clone());
                    }
                    None => {
                        let at = state.services.insert(place, item.clone());
                        state.item_put_in(at);
                    }
                },
            }
        }
    }
    // A row dragged by itself moves alone; one of several picked out moves them all, in their
    // order, to the one line.
    let moving: Vec<usize> = match dragging.or(dropped) {
        Some(held) if state.item_picks.several() && state.item_picks.places.contains(&held) => {
            let mut picked = state.item_picks.places.clone();
            picked.sort_unstable();
            picked
        }
        Some(held) => vec![held],
        None => Vec::new(),
    };
    if let (Some(_), Some(slot)) = (dragging, slot) {
        paint_rows_moving(ui.painter(), &rows, |at| moving.contains(&row_items[at]), slot, PANEL);
    }
    if let (Some(index), Some(slot)) = (dropped, slot) {
        if let [_, _, ..] = moving.as_slice() {
            // Still picked out where they have gone.
            if let Some(now) = state.move_items_with(|services| services.move_items(&moving, slot)) {
                let count = state.services.front().items.len();
                let to = now.get(moving[0]).copied().unwrap_or_default();
                crate::applog::event("playlist", &crate::service::moved_words(&moving, to, count));
                let picks = &mut state.item_picks;
                picks.places = picks.places.iter().filter_map(|at| now.get(*at).copied()).collect();
                picks.anchor = picks.anchor.and_then(|at| now.get(at).copied());
                picks.made_in(&state.services);
            }
        } else if state.move_items_with(|services| services.move_item(index, slot)) {
            let (count, to) = (state.services.front().items.len(), state.services.chosen.unwrap_or_default());
            crate::applog::event("playlist", &crate::service::moved_words(&[index], to, count));
            state.item_picks.places = state.services.chosen.into_iter().collect();
            state.item_picks.anchor = state.services.chosen;
            state.item_picks.made_in(&state.services);
        }
    }
    state.rename_started = rename_started;
    if let Some(done) = renamed
        && let Some((uid, _)) = state.renaming_header.take()
        && let Some(name) = done
    {
        state.services.rename_header(uid, &name);
    }
    // ↑ and ↓ open the item above or below, passing over headers (and items the filter hides).
    if ask.is_none() && list_keys_work(ui, state) {
        let (up, down, shift) = ui.input(|input| {
            (input.key_pressed(egui::Key::ArrowUp), input.key_pressed(egui::Key::ArrowDown), input.modifiers.shift)
        });
        let openable: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, item)| !matches!(item, Item::Header { .. }))
            .filter(|(_, item)| !filtering || matches_filter(item.title(), &state.filter))
            .map(|(index, _)| index)
            .collect();
        if (up || down) && !openable.is_empty() {
            let last = openable.len() - 1;
            let current = state.services.chosen.and_then(|chosen| openable.iter().position(|at| *at == chosen));
            let next = match current {
                Some(at) if up && at > 0 => Some(at - 1),
                Some(at) if down && at < last => Some(at + 1),
                None if up => Some(last),
                None if down => Some(0),
                _ => None,
            };
            // At either end of the playlist nothing opens, with no notice.
            if let Some(next) = next {
                ask = Some(ItemAsk::Open(openable[next]));
                state.playlist_scroll_to = Some(openable[next]);
                // With Shift, the items on the way are picked out too, as in the Finder.
                let picks = &mut state.item_picks;
                if shift {
                    if picks.anchor.is_none() {
                        picks.anchor = state.services.chosen;
                    }
                    let mods = egui::Modifiers::SHIFT;
                    crate::home::pick(&mut picks.places, &mut picks.anchor, &row_items, openable[next], mods);
                } else {
                    picks.places = vec![openable[next]];
                    picks.anchor = Some(openable[next]);
                }
                picks.made_in(&state.services);
            }
        }
    }
    if let Some(ask) = ask {
        carry_out_item_ask(show, state, commands, ask);
    }
}
/// The height kept under the preview's readout for its last line (see [`next_line`]), always, so
/// nothing moves when it says nothing.
const NEXT_LINE: f32 = 16.0;
/// How far one line of the readout stands under the one before it, beside the figure.
const READOUT_LINE: f32 = 17.0;
/// How wide the readout's figure is kept, whatever it says: a slide's place, a video's time
/// left, a video input's time on screen.
const READOUT_FIGURE: f32 = 64.0;
/// How tall the figure's own line is in the preview block's narrow form.
const NARROW_FIGURE_LINE: f32 = 30.0;
/// The room between the preview's picture and that line; and between the picture and the readout's
/// foot in the usual form, over the room for its last line.
const NARROW_OVER_FIGURE: f32 = 6.0;
const READOUT_BLOCK: f32 = 44.0;
/// The size of a layer key's name, and the least it is set at to fit its key: in a right
/// column narrower than the usual one, and in one of the usual width ([`layer_name`]).
const LAYER_NAME: f32 = 11.0;
const LAYER_NAME_LEAST: f32 = 10.0;
const LAYER_NAME_LEAST_USUAL: f32 = 8.5;
/// Where a layer key's name begins on its face (after the lamp), and what is kept clear after
/// it; and the room between two layer keys.
const LAYER_NAME_AT: f32 = 23.0;
const LAYER_NAME_AFTER: f32 = 8.0;
const LAYER_BETWEEN: f32 = 7.0;
/// The preview block's head: where its switch begins (after the lamp), the arrow key that
/// looks at one screen with the room before it, the room kept between the switch and the
/// words at the right, and those words' room to the edge.
const HEAD_SWITCH_AT: f32 = 18.0;
const HEAD_ARROW: f32 = 6.0 + 26.0;
const HEAD_BETWEEN: f32 = 10.0;
const HEAD_WORDS_AFTER: f32 = 3.0;
/// The six layers' names, in the order their keys stand.
const LAYER_NAMES: [(&str, &str); 6] = [
    tk("right.layer.media", "Media"),
    tk("right.layer.slide", "Slide"),
    tk("right.layer.announce", "Announce"),
    tk("right.layer.props", "Props"),
    tk("right.layer.messages", "Messages"),
    tk("right.layer.audio", "Audio"),
];

/// Whether anything is on the audience screens: one of the five layers they show (a slide, held
/// even with its words hidden; media; props; a message; an announcement). The sixth layer, the
/// sound, is heard, not shown. What the screens' lamp says, and what a phone joining the room
/// is asked of (`App::audience_screens_in_use`).
pub(crate) fn on_audience_screens(show: &Show, state: &HomeState) -> bool {
    show.live().is_some()
        || show.live_media().is_some()
        || !state.props_live.is_empty()
        || state.message_live.is_some()
        || state.announcement_live.is_some()
}

/// The right column's panel, `width` wide, as round in every view.
fn right_panel(width: f32) -> egui::Panel {
    egui::Panel::right("live")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(column_outer(width))
        .frame(column_frame(Column::Right))
}

/// The preview block's switch as it is set: its words as large on the screen in a window drawn
/// smaller as at 100% (`small_window::key_text`), as ON SCREEN across from it is.
fn preview_switch_look(ui: &egui::Ui) -> SwitchLook {
    SwitchLook { font: fixed_semibold(crate::small_window::key_text(ui.ctx(), 10.0)), ..SwitchLook::small_capitals() }
}

/// The preview block's switch's two choices.
fn preview_switch_words() -> [String; 2] {
    [t("right.preview.audience", "Audience").to_uppercase(), t("right.preview.stage", "Stage").to_uppercase()]
}

/// What the preview block's head says at the right, each with its colour: with the output off,
/// with something on screen, with words over a video ([`words_over_video`]), with nothing.
fn preview_head_words() -> [(&'static str, Color32); 4] {
    [
        (t("right.preview.output_off", "Output off"), CARE),
        (t("right.preview.on_screen", "On screen"), TALLY),
        (t("right.preview.words_video", "Words + video"), TALLY),
        (t("right.preview.clear", "Clear"), SCREEN_DIM),
    ]
}

/// Whether the audience's picture, as the preview shows it, has words lying over a video that is
/// heard: a slide or verse put up while a film plays, say, which nobody may have meant. Not over
/// a picture, or a video with no sound or with its sound off, as a background is; nor where one
/// of the two isn't seen: on the stage's picture, and where no audience screen (or not the one
/// looked at) shows both, for a layer it leaves out or for what lies over them: the
/// announcements, a test picture or Identify.
fn words_over_video(show: &Show, state: &HomeState) -> bool {
    let heard = |video: &crate::home::VideoLive| video.sound && !video.muted && state.video_level > 0;
    let captions = show.live().is_some_and(|at| Some(at.presentation) == state.voxlive_slot);
    let shows_both = |screen: &crate::screens::Screen| {
        let look = &screen.look;
        let announced = state
            .announcement_slide
            .as_ref()
            .is_some_and(|(_, over_slides)| crate::output::announcements_on(look, *over_slides));
        screen.kind == crate::screens::Kind::Audience
            && !screen.is_off()
            && look.slides
            && look.media
            && (look.voxlive || !captions)
            && look.see_through.is_none()
            && look.key_of.is_none()
            && !announced
            && !state.wall_test.is_some_and(|test| test.covers(screen.id))
    };
    let seen = looked_at(state).map_or_else(|| state.screens.iter().any(shows_both), shows_both);
    state.video_live.as_ref().is_some_and(heard)
        && seen
        && !state.identify
        && !state.test_covers_all()
        && !state.preview_stage
        && !show.words_hidden()
        && show.live_slide().is_some_and(|(_, slide)| {
            let has_words = |object: &sp_model::Object| object.as_text().is_some_and(|words| !words.trim().is_empty());
            slide.objects.iter().any(|object| !object.hidden && has_words(object))
        })
}

/// How wide the widest of those words is: their room keeps one place whichever is said.
fn preview_head_words_wide(ui: &egui::Ui) -> f32 {
    let (font, spacing) = preview_head_font(ui);
    preview_head_words()
        .iter()
        .map(|(words, _)| spaced(ui, &words.to_uppercase(), font.clone(), TEXT, spacing).size().x)
        .fold(0.0, f32::max)
}

/// The font the preview block's head says them in, and its letter spacing.
fn preview_head_font(ui: &egui::Ui) -> (FontId, f32) {
    (fixed_semibold(crate::small_window::key_text(ui.ctx(), 11.0)), 0.9)
}

/// The least width of the Service and Bible views' right column: what the words that stand in
/// it need whole, measured in the language in use and at the size the window is drawn.
///
/// - The six layer keys, three in a row: each as wide as the widest of their names at its least
///   size (10 points on the screen, [`layer_name`]), where a name is the language's usual word,
///   or its short form if that is narrower.
/// - The preview block's head: the lamp, the switch, the arrow key while there are more than
///   two screens to look at, and the widest of the words at its right.
///
/// - The keys of the six tool tabs that are always there, in no more rows than the usual width
///   gives them (`live_tabs::tab_keys_least`; the Translation tab's comes and goes with VoxLive,
///   and changes nothing here).
///
/// `screens` is how many screens are set up.
pub fn right_least(ui: &egui::Ui, screens: usize) -> f32 {
    right_least_of(ui, screens, false)
}

/// The least width of the right column in its narrow form (`small_window::is_small`):
/// the layer keys two in a row, the preview block's head with its switch alone (what it says
/// at its right stands in the readout), the tool tabs' keys as in [`right_least`]; and never
/// under the left column's width.
pub fn right_least_narrow(ui: &egui::Ui, screens: usize) -> f32 {
    right_least_of(ui, screens, true).max(LEFT_WIDTH)
}

fn right_least_of(ui: &egui::Ui, screens: usize, narrow: bool) -> f32 {
    let (_, least) = layer_name_sizes(ui, false);
    let wide = |words: &str| spaced(ui, &words.to_uppercase(), fixed_bold(least), TEXT, 0.6).size().x;
    let name =
        LAYER_NAMES.iter().map(|&(key, english)| wide(t(key, english)).min(wide(ts(key, english)))).fold(0.0, f32::max);
    let in_a_row = if narrow { 2.0 } else { 3.0 };
    let keys =
        in_a_row * (LAYER_NAME_AT + name + LAYER_NAME_AFTER) + (in_a_row - 1.0) * LAYER_BETWEEN + 2.0 * RIGHT_INSET;
    let [audience, stage] = preview_switch_words();
    let switch = pill_switch_width(ui, &[&audience, &stage], &preview_switch_look(ui));
    let arrow = if screens > 2 { HEAD_ARROW } else { 0.0 };
    let said = if narrow { 0.0 } else { HEAD_BETWEEN + preview_head_words_wide(ui) };
    let head = HEAD_SWITCH_AT + switch + arrow + said + HEAD_WORDS_AFTER;
    let tabs = crate::live_tabs::tab_keys_least(ui, RIGHT_WIDTH - 2.0 * RIGHT_INSET) + 2.0 * RIGHT_INSET;
    keys.max(head + crate::small_window::ROUND_PICTURE).max(tabs).ceil()
}

/// How wide the Service and Bible views' right column is in this window, and whether it has
/// its narrow form.
#[derive(Clone, Copy)]
struct RightShape {
    width: f32,
    narrow: bool,
}

/// The right column's width and form in this window: the narrow form in a small one
/// (`small_window::is_small`), and `small_window::right_width` of the layout's width, with the
/// form's least width and [`RIGHT_WIDTH`].
fn right_shape(ui: &egui::Ui, screens: usize) -> RightShape {
    use crate::small_window as small;
    let narrow = small::is_small(ui.ctx());
    // What the left column and the room between and round the three columns take.
    let others = LEFT_WIDTH + 4.0 * GAP;
    let (least, share) = if narrow {
        (right_least_narrow(ui, screens), small::RIGHT_SHARE_NARROW)
    } else {
        (right_least(ui, screens), small::RIGHT_SHARE)
    };
    let width = small::right_width(ui.ctx().content_rect().width(), least, RIGHT_WIDTH, others, share);
    RightShape { width, narrow }
}

/// The right column of the Service and Bible views: the preview block (what the screens show,
/// the slide's number and name, the video transport and its fold), the six layer keys, Clear
/// All, and under them `body`, the tool tabs. The transport and handle keep their room while
/// folded. The Edit view's right column is [`edit_column`] instead.
///
/// All of it is one page (`small_window::RightPage`) in one scroll area. Where the column is too
/// low for the page it scrolls, and Clear All never leaves the column: it stands at the foot until
/// its own place comes into sight, and stops at the top. The tab keys stop under it
/// (`live_tabs::live_tabs`), so from there on what scrolls is the open tab's list. What is over
/// Clear All is cut off above it and the tools under it, as drawn and as pressed: nothing is
/// pressed through anything.
pub fn right_column(
    ui: &mut egui::Ui,
    show: &Show,
    state: &mut HomeState,
    preview: crate::home::Preview,
    commands: &mut Vec<Command>,
    body: impl FnOnce(&mut egui::Ui, &mut HomeState),
) {
    // Only as wide as what stands in it needs (`small_window::right_width`).
    let shape = right_shape(ui, state.screens.len());
    let shown = right_panel(shape.width).show(ui, |ui| {
        let column = ui.max_rect();
        // Three layer keys in a row, in two rows; in the narrow form two, in three rows.
        let in_a_row = if shape.narrow { 2 } else { 3 };
        // The open box under a video's row moves what is under it down by its height, and nothing
        // over it.
        let wide = column.width() - 2.0 * RIGHT_INSET - VIDEO_ROWS_IN;
        let fold = video_fold_room(ui.ctx(), state, wide);
        let block = preview_block_height(column.width(), shape.narrow);
        let page = crate::small_window::RightPage::new(block, fold, 6 / in_a_row);
        note_row(ui, row_holds(show, state));
        let mut area = egui::ScrollArea::vertical()
            .id_salt("right side")
            .auto_shrink([false, false])
            .min_scrolled_height(0.0)
            .content_margin(0.0);
        let id = ui.make_persistent_id(egui::IdSalt::new("right side"));
        let asked = std::mem::take(&mut state.tools_asked);
        if let Some(at) = caught_press_scrolls(ui.ctx(), id) {
            area = scroll_at(ui, id, area, at);
        }
        if let Some(to) = settle_page(ui, &page, fold, column, state.live_tab, asked) {
            area = scroll_at(ui, id, area, to);
        }
        if let Some(to) = scrolled_for_a_picture() {
            area = area.vertical_scroll_offset(to);
        }
        // The page has fades of its own, where Clear All and the tab keys stand: egui's would lie
        // over them. (Areas in the page keep theirs.)
        let fades = std::mem::take(&mut ui.spacing_mut().scroll.fade.strength);
        let shown = area.show_viewport(ui, |ui, seen| {
            ui.spacing_mut().scroll.fade.strength = fades;
            // (On whole pixels, where egui has put it.)
            let top = ui.max_rect().min.y;
            let clear_top = column.min.y + page.clear_stands(column.min.y - top, column.height());
            let keys = column_page(
                ui,
                show,
                state,
                preview,
                commands,
                ColumnPlaces { column, top, page, clear_top, block, fold, in_a_row, narrow: shape.narrow },
                body,
            );
            let place = (top, top + page.tools);
            keys_moved_catch(ui, column, place, clear_top + CLEAR_ALL + OVER_TABS, fold, &keys, commands);
            focused_into_sight(ui, column, top + page.clear);
            seen.min.y
        });
        // What it is scrolled to now is what is drawn next.
        let scrolled = shown.state.clamped_offset().y;
        let tall = shown.content_size.y;
        if (scrolled - shown.inner).abs() > 0.5 {
            ui.ctx().request_repaint();
        }
        ui.data_mut(|data| {
            if let Some(mut kept) = data.get_temp::<ColumnKept>(column_kept_id()) {
                (kept.scrolled, kept.stops_at) = (scrolled, page.stops_at());
                if let Some(tab) = kept.tab_tall.get_mut(kept.tab) {
                    *tab = Some(tall - page.tools);
                }
                data.insert_temp(column_kept_id(), kept);
            }
        });
    });
    round_corners(ui, column_panel(shown.response.rect, Column::Right));
}

/// How tall the preview block is in a column `wide` across: the picture fills its width, and the
/// readout and the rows for a video always have their own room. In the narrow form the readout's
/// lines stand under one another.
fn preview_block_height(wide: f32, narrow: bool) -> f32 {
    let stacked = if narrow { NARROW_OVER_FIGURE + NARROW_FIGURE_LINE + READOUT_LINE - READOUT_BLOCK } else { 0.0 };
    PREVIEW_HEIGHT + NEXT_LINE + stacked - (crate::small_window::PICTURE - crate::small_window::picture(wide))
}

/// Testing aid: `SOFTPRESENTER_TAB_SCROLL` holds the right column's page scrolled this far down, to
/// take a picture of what is there in a window too low to show all of it.
fn scrolled_for_a_picture() -> Option<f32> {
    static SCROLLED: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *SCROLLED.get_or_init(|| crate::testing_aids::var("SOFTPRESENTER_TAB_SCROLL")?.parse().ok())
}

/// Where the parts of the right column's page are in the window: the column, where the page's top
/// is now it is scrolled, its parts from there, and where Clear All stands.
#[derive(Clone, Copy)]
struct ColumnPlaces {
    column: Rect,
    top: f32,
    page: crate::small_window::RightPage,
    clear_top: f32,
    /// How tall the preview block is, and the open box that hangs from it.
    block: f32,
    fold: f32,
    in_a_row: usize,
    narrow: bool,
}

/// Draws the right column's page ([`right_column`]) in `ui`, its scroll area. Where the six layer
/// keys and Clear All can be pressed.
fn column_page(
    ui: &mut egui::Ui,
    show: &Show,
    state: &mut HomeState,
    preview: crate::home::Preview,
    commands: &mut Vec<Command>,
    places: ColumnPlaces,
    body: impl FnOnce(&mut egui::Ui, &mut HomeState),
) -> ColumnKeys {
    let ColumnPlaces { column, top, page, clear_top, block, fold, in_a_row, narrow } = places;
    const SIDE: f32 = RIGHT_INSET;
    let left = column.min.x + SIDE;
    let width = column.width() - 2.0 * SIDE;
    let block = Rect::from_min_size(pos2(left, top + SIDE), vec2(width, block));
    // What is over Clear All ends above it where it doesn't stand in its own place.
    let away = (clear_top - (top + page.clear)).abs() > 0.01;
    let mut over = ui.new_child(egui::UiBuilder::new().max_rect(column));
    if away {
        let foot = (clear_top - SIDE).max(column.min.y);
        over.set_clip_rect(ui.clip_rect().intersect(column.with_max_y(foot)));
    }
    // What shows, layer by layer. The screens show five of the layers; the sixth is heard.
    // A slide whose words are hidden (Hide the Words) is still held, to show again: its
    // key is dark, as the audience sees no words, and still clears it.
    let slide = show.live().is_some();
    let slide_lit = slide && !show.words_hidden();
    let media = show.live_media().is_some();
    let props = !state.props_live.is_empty();
    let message = state.message_live.is_some();
    let audio = state.audio_playing.track.is_some();
    let announcing = state.announcement_live.is_some();
    let on_screen = on_audience_screens(show, state);
    // The screens' lamps follow the transition in use: a layer takes that long to come or
    // go, and its lamp with it (at once with a cut, never slower than two seconds).
    let with_slides = kit::Pace::screens(crate::slide_transition(show, state.transition).duration());
    let with_media = kit::Pace::screens(state.media_transition.duration());
    let room = PreviewRoom { block, picture: crate::small_window::picture(column.width()), narrow, fold: Some(fold) };
    preview_block(&mut over, show, state, commands, preview, room, on_screen, with_slides);

    // The six layer keys: each is lit while its layer shows, and clears that layer alone. They
    // stand in the order the screens stack the layers, from the back: the media, the slide,
    // the announcements, the props, the message on top; then the audio, which is heard.
    let keys_top = top + page.keys;
    let each = (width - (in_a_row - 1) as f32 * LAYER_BETWEEN) / in_a_row as f32;
    // Each key's hint names the keys that clear its layer now, as Settings › Keys has them.
    let table = state.keys.clone();
    use crate::key_table::KeyAction;
    let hint = |what: &str, action: KeyAction| crate::keys::action_hint(&table, what, action);
    let layers = [
        (
            LAYER_NAMES[0],
            Layer::Media,
            media,
            hint(
                t("right.layer.media.clear", "Clear the media: take the picture or video off the screens"),
                KeyAction::ClearMedia,
            ),
        ),
        (
            LAYER_NAMES[1],
            Layer::Slides,
            slide,
            hint(
                t("right.layer.slide.clear", "Clear the slide: take the words off the screens"),
                KeyAction::ClearSlide,
            ),
        ),
        (
            LAYER_NAMES[2],
            Layer::Announcements,
            announcing,
            t("right.layer.announce.clear", "Clear the announcements: take them off the screens").to_owned(),
        ),
        (
            LAYER_NAMES[3],
            Layer::Props,
            props,
            hint(t("right.layer.props.clear", "Clear the props: take them off the screens"), KeyAction::ClearProps),
        ),
        (
            LAYER_NAMES[4],
            Layer::Messages,
            message,
            hint(
                t("right.layer.messages.clear", "Clear the message: take it off the screens"),
                KeyAction::ClearMessages,
            ),
        ),
        (
            LAYER_NAMES[5],
            Layer::Audio,
            audio,
            hint(t("right.layer.audio.clear", "Clear the audio: stop it playing"), KeyAction::ClearAudio),
        ),
    ];
    let mut keys: ColumnKeys = [(Rect::NOTHING, Command::ClearAll); 7];
    for (place, ((name_key, name_english), layer, held, hint)) in layers.into_iter().enumerate() {
        // Lit while its layer shows; a layer with something on it has something to clear.
        let lit = if layer == Layer::Slides { slide_lit } else { held };
        let row = keys_top + (LAYER_KEY + BETWEEN_KEYS) * (place / in_a_row) as f32;
        let rect = Rect::from_min_size(
            pos2(left + (each + LAYER_BETWEEN) * (place % in_a_row) as f32, row),
            vec2(each, LAYER_KEY),
        );
        let id = egui::Id::unique(("layer key", place));
        let pace = match layer {
            Layer::Media => with_media,
            // Heard, not seen: its lamp lights as any other lamp does.
            Layer::Audio => kit::Pace::Lamp,
            _ => with_slides,
        };
        // Lit: the orange mixed into the face and the edge, a faint orange glow inside, and
        // the lamp at the left.
        let amount = kit::lit_amount(over.ctx(), id, lit, pace);
        let look = kit::Key::layer()
            .coloured(kit::mixed(KEY_LIT, BUTTON, amount), kit::mixed(KEY_LIT_EDGE, KEY_EDGE, amount))
            .glowing((amount > 0.0).then(|| TALLY.gamma_multiply(amount)));
        let (response, face) = kit::key(&over, rect, id, &look);
        keys[place] = (in_sight(&response), Command::Clear(layer));
        // The lamp shows the amount the face has: one value under the key's id, read once.
        kit::paint_lamp(over.painter(), pos2(face.min.x + 12.5, face.center().y), 7.0, TALLY, amount);
        let ink = kit::mixed(TEXT, TEXT_FAINT, amount);
        let at = pos2(face.min.x + LAYER_NAME_AT, face.center().y);
        let room = face.max.x - LAYER_NAME_AFTER - at.x;
        let usual_width = column.width() >= RIGHT_WIDTH - 0.01;
        let (name, size) = layer_name(&over, name_key, name_english, room, usual_width);
        paint_spaced(&over, at, Align2::LEFT_CENTER, &name, fixed_bold(size), ink, 0.6);
        // Only the pointer's click clears: never Return or Space on a key that has the
        // keyboard (its own key, Settings › Keys has it, still clears).
        let pressed =
            response.hint_or_greyed(hint.as_str(), (!held).then_some(t("right.layer.idle", "Nothing showing")));
        if clicked_by_pointer(&pressed) {
            commands.push(Command::Clear(layer));
        }
        pressed.context_menu(|ui| {
            if ui.button(t("menubar.screens.configure", "Configure Screens…")).clicked() {
                let selected =
                    state.preview_screen.and_then(|id| state.screens.iter().position(|screen| screen.id == id));
                state.configure_screens(selected);
                ui.close();
            }
        });
    }

    // Clear All: the one orange key, orange while anything shows or plays (a message on the
    // stage screens too, which it takes off with the rest), a plain grey key when nothing
    // does, always in its place. Pressed, what is left of its edge keeps its own colour:
    // grey when it is grey, dark orange when it is orange.
    let any_live = on_screen || audio || state.stage_message_live;
    let rect = Rect::from_min_size(pos2(left, clear_top), vec2(width, CLEAR_ALL));
    // Standing at the column's foot over the layer keys, those fade out towards it.
    if clear_top < top + page.clear - 0.01 {
        let foot = over.clip_rect().max.y;
        let band = Rect::from_min_max(pos2(column.min.x, foot - FADE_OVER_CLEAR), pos2(column.max.x, foot));
        kit::fade(over.painter(), band, true);
    }
    let id = egui::Id::unique("clear all");
    let amount = kit::lit_amount(ui.ctx(), id, any_live, with_slides);
    let (response, face) = kit::key(ui, rect, id, &clear_all_look(amount));
    keys[6] = (in_sight(&response), Command::ClearAll);
    let ink = kit::mixed(Color32::WHITE, TEXT_FAINT, amount);
    ui.painter().text(face.center(), Align2::CENTER_CENTER, t("right.clear_all", "Clear All"), bold(15.0), ink);
    let pressed = response
        .hint(hint(t("right.clear_all.hint", "Clear All: take everything off the screens"), KeyAction::ClearAll));
    if clicked_by_pointer(&pressed) {
        commands.push(Command::ClearAll);
    }
    crate::home::point_out(ui, state, crate::ready::Control::ClearAll, rect, 11.0);

    // Under Clear All: the tabs and the open one's contents, from their own place in the page, with
    // room to the column's foot as it stands unscrolled. The tab keys stop under Clear All.
    let from = top + page.tools;
    let room = Rect::from_min_max(pos2(left, from), pos2(left + width, (top + column.height() - SIDE).max(from)));
    let foot = column.max.y - SIDE;
    let stops = (clear_top + CLEAR_ALL + OVER_TABS).max(from).min(foot);
    let ends = column_body(ui, room, room.with_min_y(stops).with_max_y(foot), state, body);
    // The page is as long as what is in it, and no longer.
    ui.expand_to_include_rect(Rect::from_min_max(pos2(column.min.x, top), pos2(column.max.x, ends + SIDE)));
    keys
}

/// How tall the band is where the layer keys fade out over a Clear All that stands at the column's
/// foot, over them.
const FADE_OVER_CLEAR: f32 = 26.0;

/// Where a key can be pressed: what of it is in sight.
fn in_sight(key: &egui::Response) -> Rect {
    if key.interact_rect.is_positive() { key.interact_rect } else { Rect::NOTHING }
}

/// The Edit view's right column, in each of its kinds (slides, themes, props, stage layouts):
/// `body`, the inspector, alone, from the top of the column to its foot. It has no preview,
/// layer keys or Clear All; there the keyboard clears the screens (Escape once nothing is
/// picked, typed or open, and off a Mac F1 to F6: `home_key_command` in `main.rs`).
///
/// It keeps its full width in every window: the inspector's fields are made for it, and are
/// not squeezed.
pub fn edit_column(ui: &mut egui::Ui, state: &mut HomeState, body: impl FnOnce(&mut egui::Ui, &mut HomeState)) {
    let shown = right_panel(RIGHT_WIDTH).show(ui, |ui| {
        let column = ui.max_rect();
        ui.allocate_rect(column, Sense::hover());
        let room = column.shrink(RIGHT_INSET);
        column_body(ui, room, room, state, body);
    });
    round_corners(ui, column_panel(shown.response.rect, Column::Right));
}

/// What a right column holds under its fixed part, or in all of it: `body`, drawn top down in `room`
/// and shown in `seen` alone. Where it ends.
fn column_body(
    ui: &mut egui::Ui,
    room: Rect,
    seen: Rect,
    state: &mut HomeState,
    body: impl FnOnce(&mut egui::Ui, &mut HomeState),
) -> f32 {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(seen.intersect(ui.clip_rect()));
    body(&mut child, state);
    child.min_rect().max.y
}

/// The last line of the preview's readout, which says what Next will put on screen ("Next:
/// Verse 2", `HomeState::next_line`, which the app works out when what it depends on changes),
/// dimmed and in capitals as the readout's second line is, cut short with "…" where it is wider
/// than `rect` (the whole of it shows on hover). It stands in `rect`, beside the figure and under
/// the readout's other lines. Its room (`room`, [`NEXT_LINE`] added to the readout's height) is
/// kept when it says nothing, so nothing under it moves. The owner may take it away: this
/// function, its one call in [`preview_block`], `NEXT_LINE`, and `App::refresh_next_line` with
/// what it keeps.
fn next_line(ui: &egui::Ui, state: &mut HomeState, room: Rect, rect: Rect, words: Option<&str>) {
    // A key's refusal is said under this line's room, not over it (`notices::paint_cue`).
    if let Some(readout) = state.notices.readout.as_mut() {
        *readout = readout.union(room);
    }
    let Some(words) = words else { return };
    let line = spaced_within(ui, &words.to_uppercase(), fixed(12.0), TEXT_FAINT, 0.7, rect.width());
    let cut = line.elided;
    ui.painter().galley(pos2(rect.min.x, rect.center().y - line.size().y / 2.0), line, TEXT_FAINT);
    let response = ui.interact(rect, ui.scope_id().with("next line"), Sense::hover());
    if cut {
        response.full_name(words);
    }
}

/// Where the preview block stands, how tall its picture is (`small_window::picture`), whether it has
/// its narrow form (the head with its switch alone, and the readout's lines under one another:
/// `small_window::is_small`), and the room its open box has under it (`fold`, all it wants when
/// `None`).
#[derive(Clone, Copy)]
struct PreviewRoom {
    block: Rect,
    picture: f32,
    narrow: bool,
    fold: Option<f32>,
}

impl PreviewRoom {
    /// The block with all its room, as in any window high enough.
    #[cfg(test)]
    fn whole(block: Rect) -> Self {
        let picture = block.height() - (PREVIEW_HEIGHT + NEXT_LINE - crate::small_window::PICTURE);
        Self { block, picture, narrow: false, fold: None }
    }
}

/// The preview block, in `room.block` (`anything_shows` says whether any layer the screens show has
/// something on it): black, with a head (the on-screen light, the switch between
/// the audience's picture and the stage's, and ON SCREEN or CLEAR), the picture, the readout
/// (the slide's number large, and beside it its group and song, or the announcements playing,
/// with the line saying what Next will put on screen under them, [`next_line`]), and the fixed
/// room for the video transport and its handle. That room is empty but while a video, a video
/// input, a test pattern or Identify is on: every key under the block stays where it is when a
/// video starts and when it ends.
#[allow(clippy::too_many_arguments)]
fn preview_block(
    ui: &mut egui::Ui,
    show: &Show,
    state: &mut HomeState,
    commands: &mut Vec<Command>,
    preview: crate::home::Preview,
    room: PreviewRoom,
    anything_shows: bool,
    pace: kit::Pace,
) {
    let PreviewRoom { block, picture: picture_tall, narrow, fold } = room;
    let on = show.output_enabled();
    let on_screen = anything_shows && on;
    let fold = fold.unwrap_or_else(|| video_fold_room(ui.ctx(), state, block.width() - VIDEO_ROWS_IN));
    let whole = block.with_max_y(block.max.y + fold);
    ui.painter().rect_filled(whole, 13.0, Color32::BLACK);
    let inner = block.shrink(10.0);

    // The head.
    let head = block.min.y + 24.0;
    // The lamp: orange while anything is on screen. It and the ring round the picture come
    // and go with the transition, as the picture does; the words at the right change at once.
    let light = pos2(inner.min.x + 6.5, head);
    let lamp_id = egui::Id::unique("preview lamp");
    let lit = kit::lamp(ui, light, 7.0, lamp_id, on_screen.then_some(TALLY), pace);
    let [audience, stage] = preview_switch_words();
    let (switch, picked) = pill_switch(
        ui,
        "preview of",
        pos2(inner.min.x + HEAD_SWITCH_AT, head - 12.0),
        &[&audience, &stage],
        &[
            t("right.preview.audience.hint", "Show what the audience screens show"),
            t("right.preview.stage.hint", "Show what the stage screens show"),
        ],
        Some(usize::from(state.preview_stage)),
        &preview_switch_look(ui),
    );
    // Audience or Stage goes back to what all of them see.
    if let Some(picked) = picked {
        state.preview_stage = picked == 1;
        state.preview_screen = None;
    }
    // A screen looked at that has gone from the list: back to what all see.
    if state.preview_screen.is_some_and(|id| !state.screens.iter().any(|screen| screen.id == id)) {
        state.preview_screen = None;
    }
    // With more than two screens, a small arrow key opens a menu to look at one of them; it
    // stays down while one is looked at.
    let mut head_used = switch.max.x;
    if state.screens.len() > 2 {
        let arrow = Rect::from_min_size(pos2(switch.max.x + 6.0, head - 13.0), vec2(26.0, 24.0));
        head_used = arrow.max.x;
        let looking = state.preview_screen.is_some();
        let look = kit::Key::small().corner(7.0).latched(looking);
        let (response, face) = kit::key(ui, arrow, ui.scope_id().with("look at one screen"), &look);
        let ink = if looking || response.hovered() { TEXT } else { SCREEN_DIM };
        icons::paint(ui.painter(), Icon::ChevronDown, Rect::from_center_size(face.center(), vec2(12.0, 12.0)), ink);
        let response = response.hint(t("right.preview.look_at", "Look at one screen, as it draws the show"));
        egui::Popup::menu(&response).show(|ui| look_at_menu(ui, state));
    }
    // Set from the right, so the longer wording takes its room to the left and nothing moves.
    let [off, showing, words_and_video, clear] = preview_head_words();
    let (words, ink) = match (on, on_screen) {
        (false, _) => off,
        (true, true) if words_over_video(show, state) => words_and_video,
        (true, true) => showing,
        (true, false) => clear,
    };
    let words = words.to_uppercase();
    let (font, spacing) = preview_head_font(ui);
    // The column is as wide as these words need ([`right_least`]); only where a window too
    // narrow for that holds it narrower are they cut short, never drawn over the switch.
    // In the narrow form the head has its switch alone, and these words stand in the readout.
    let head_said = (words, font, ink, spacing);
    if !narrow {
        let (words, font, ink, spacing) = head_said.clone();
        let words_room = inner.max.x - HEAD_WORDS_AFTER - head_used - HEAD_BETWEEN;
        let said = spaced_within(ui, &words, font, ink, spacing, words_room);
        let said_at = pos2(inner.max.x - HEAD_WORDS_AFTER - said.size().x, head - said.size().y / 2.0);
        ui.painter().galley(said_at, said, ink);
    }

    // The picture: as wide as the block allows, 16 to 9, in the middle of its room, which is as
    // tall as that makes it (`small_window::picture`).
    let room = Rect::from_min_size(pos2(inner.min.x, block.min.y + 46.0), vec2(inner.width(), picture_tall));
    let tall = room.height().min(room.width() * 9.0 / 16.0);
    let picture = Rect::from_center_size(room.center(), vec2((tall * 16.0 / 9.0).round(), tall));
    // Scrolled out of sight, neither the picture nor what is under it has the window drawn again.
    state.preview_in_view = true;
    state.preview_painted = ui.is_rect_visible(picture);
    state.preview_words_painted = ui.is_rect_visible(whole.with_min_y(room.max.y));
    const CORNER: f32 = 6.0;
    ui.painter().rect_filled(picture, CORNER, Color32::BLACK);
    // While the output fades from one picture to the next, so does this.
    let fading = preview.amount < 1.0;
    if let Some(before) = preview.before.filter(|_| fading) {
        egui::Image::from_texture((before, picture.size())).corner_radius(CORNER).paint_at(ui, picture);
    }
    if let Some(texture) = preview.now {
        let veil = if fading { Color32::WHITE.gamma_multiply(preview.amount.clamp(0.0, 1.0)) } else { Color32::WHITE };
        egui::Image::from_texture((texture, picture.size())).corner_radius(CORNER).tint(veil).paint_at(ui, picture);
    }
    if fading && state.preview_painted {
        ui.ctx().request_repaint();
    }
    // What the operator must know is said over the picture, so nothing under it moves.
    let over_picture = |ui: &egui::Ui, words: &str, ink: Color32| {
        ui.painter().rect_filled(picture, CORNER, Color32::from_black_alpha(200));
        let galley = ui.painter().layout(words.to_owned(), FontId::proportional(12.5), ink, picture.width() - 28.0);
        ui.painter().galley(picture.center() - galley.size() / 2.0, galley, ink);
    };
    if state.output_stopped {
        over_picture(
            ui,
            t("right.preview.stopped", "The output has stopped. Restart SoftPresenter to bring it back."),
            CARE,
        );
    } else if let Some(undrawn) = preview.undrawn.filter(|_| on) {
        // A screen that could not draw what is live shows the picture before it, whatever the
        // preview shows: the operator must know.
        over_picture(ui, undrawn.in_words(), CARE);
    } else if let Some(said) = looked_at(state).and_then(|screen| screen_not_showing(state, screen)) {
        over_picture(ui, &said, TEXT_DIM);
    } else if !on && !state.preview_stage {
        over_picture(ui, t("right.preview.audience_off", "The audience screens are off"), TEXT_DIM);
    }
    // The ring: a grey hairline, and over it the orange one, as lit as the lamp is.
    let ring = Stroke::new(1.0, Color32::from_rgb(0x2a, 0x2a, 0x2a));
    ui.painter().rect_stroke(picture, CORNER, ring, StrokeKind::Outside);
    if lit > 0.0 {
        let ring = Stroke::new(2.0, TALLY.gamma_multiply(lit));
        ui.painter().rect_stroke(picture, CORNER, ring, StrokeKind::Outside);
    }

    // The readout: where the song is, large, then the slide's group and the song. In the narrow
    // form its lines stand under one another, each as wide as the block: the figure, with what
    // the head says elsewhere at its right; the group and the song; and the last line.
    let readout = if narrow {
        let top = room.max.y + NARROW_OVER_FIGURE;
        Rect::from_min_max(
            pos2(inner.min.x + 3.0, top),
            pos2(inner.max.x - 3.0, top + NARROW_FIGURE_LINE + READOUT_LINE),
        )
    } else {
        Rect::from_min_max(
            pos2(inner.min.x + 3.0, room.max.y + 10.0),
            pos2(inner.max.x - 3.0, room.max.y + READOUT_BLOCK),
        )
    };
    // A key refused is said under the readout (see `notices::paint_cue`), while it is in sight.
    state.notices.readout = Some(readout).filter(|readout| ui.clip_rect().contains_rect(*readout));
    let at = show.live();
    let song = at.and_then(|at| show.presentations().get(at.presentation));
    // The place in the song's play order, which an arrangement can make longer.
    let place = match (show.position(), at, song) {
        (Some((step, length)), Some(_), _) => Some((step + 1, length)),
        (_, Some(at), Some(song)) => Some((at.slide + 1, song.slide_count())),
        _ => None,
    };
    // Media on screen by itself (no slide, no announcements) has the readout: its figure is the
    // one number that matters for it, and its second line goes where "Next:" goes.
    let now = std::time::Instant::now();
    let media = crate::media_readout::of(show, state, now);
    if let Some(wake) = media.as_ref().and_then(|media| media.wake).filter(|_| state.preview_words_painted) {
        // A video input's time on screen counts on once a second.
        ui.ctx().request_repaint_after(wake);
    }
    let (number, of) = match (place, &media) {
        (Some((number, of)), _) => (format!("{number:02}"), format!("/{of:02}")),
        (None, Some(media)) => media.figure.words(),
        (None, None) => ("--".to_owned(), "/--".to_owned()),
    };
    let big = fixed_medium(26.0);
    let small = fixed(12.0);
    // Two dashes stand a little apart, so they do not run into one line.
    let number = spaced(ui, &number, big.clone(), TEXT, if number == "--" { 2.0 } else { -1.0 });
    let of = spaced(ui, &of, small.clone(), SCREEN_DIM, 0.0);
    // Room is kept for the figure ([`READOUT_FIGURE`], and never less than two figures each),
    // so the words beside it stay where they are for a slide, a video, an input and a picture.
    let kept = spaced(ui, "00", big, TEXT, -1.0).size().x + spaced(ui, "/00", small, SCREEN_DIM, 0.0).size().x;
    let kept = kept.max(READOUT_FIGURE);
    let figures = number.size().x + of.size().x;
    // The figure stands at the middle of all the readout's room, the last line's too, so the
    // lines beside it stand evenly about it; in the narrow form, in its own line at the top.
    let middle = if narrow {
        readout.min.y + NARROW_FIGURE_LINE / 2.0
    } else {
        readout.min.y + (readout.height() + NEXT_LINE) / 2.0
    };
    let base = middle + number.size().y * 0.36;
    let (number_wide, of_tall) = (number.size().x, of.size().y);
    ui.painter().galley(pos2(readout.min.x, middle - number.size().y / 2.0), number, TEXT);
    ui.painter().galley(pos2(readout.min.x + number_wide, base - of_tall + 1.0), of, SCREEN_DIM);
    let words = if narrow {
        // What the head says in any other form, at the figure's right: whether anything is on
        // screen, in a word (cut short only where a long figure leaves it too little room).
        let (said, font, ink, spacing) = head_said;
        let said_room = readout.width() - figures.max(kept) - 10.0;
        let said = spaced_within(ui, &said, font, ink, spacing, said_room);
        ui.painter().galley(pos2(readout.max.x - said.size().x, middle - said.size().y / 2.0), said, ink);
        Rect::from_min_max(pos2(readout.min.x, readout.min.y + NARROW_FIGURE_LINE), readout.max)
    } else {
        Rect::from_min_max(pos2(readout.min.x + figures.max(kept) + 10.0, readout.min.y), readout.max)
    };
    // The second line is there only when there is something to say: that the slide's words are
    // hidden (it is up without them), the one screen looked at, or at which of its steps the
    // slide is.
    let builds = show.live_slide().map_or(0, |(_, slide)| slide.click_steps().len());
    // Show All, at the right of the lines, while the slide has steps left. A slide with steps
    // keeps its room when none are, so no line changes as the last one comes.
    let show_all = t("right.preview.show_all", "Show All");
    let (words, show_all_at) = if builds > 0 {
        let wide = kit::word_key_width(ui, &[show_all]);
        let centre = if narrow { words.center().y + READOUT_LINE / 2.0 } else { middle };
        let at = Rect::from_center_size(pos2(words.max.x - wide / 2.0, centre), vec2(wide, LEAST_CLICK));
        (words.with_max_x((at.min.x - 8.0).max(words.min.x)), Some(at))
    } else {
        (words, None)
    };
    let second = match looked_at(state) {
        _ if show.words_hidden() => Some(t("program.words_hidden", "Words hidden").to_uppercase()),
        Some(screen) => {
            Some(tf("right.preview.looking_at", "Looking at {screen}", &[("screen", &screen.name)]).to_uppercase())
        }
        None if builds > 0 => Some(
            tf(
                "right.preview.build",
                "Step {step} of {of}",
                &[("step", &show.build_step().to_string()), ("of", &builds.to_string())],
            )
            .to_uppercase(),
        ),
        None => None,
    };
    let has_second = second.is_some();
    let first_y = if has_second && !narrow { words.center().y - 8.0 } else { words.center().y };
    // (In the narrow form the second line stands where the last line would, under the first.)
    let clip = if narrow { words.with_max_y(words.max.y + NEXT_LINE) } else { words };
    let painter = ui.painter().with_clip_rect(clip);
    let label = fixed(12.0);
    // What shows, bright, then whose it is, dim: the slide's group and its song, or the
    // announcements and what plays there. Too long for the room, they are cut short with "…"
    // (whose it is in what room the first leaves), and the whole line is given back to show on
    // hover. A slide in a group with no name (an imported deck's) has whose it is alone, with no
    // dot before it.
    let what_and_whose = |what: &str, whose: &str| -> Option<String> {
        let room = words.width();
        let shown = spaced_within(ui, &what.to_uppercase(), fixed_bold(12.0), TEXT, 0.7, room);
        let (wide, mut cut) = (shown.size().x, shown.elided);
        painter.galley(pos2(words.min.x, first_y - shown.size().y / 2.0), shown, TEXT);
        let dot = if what.is_empty() { "" } else { " \u{b7} " };
        let after = format!("{dot}{}", whose.to_uppercase());
        if !cut {
            let shown = spaced_within(ui, &after, label.clone(), SCREEN_DIM, 0.7, room - wide);
            cut = shown.elided;
            painter.galley(pos2(words.min.x + wide, first_y - shown.size().y / 2.0), shown, SCREEN_DIM);
        }
        cut.then(|| format!("{what}{dot}{whose}"))
    };
    let whole = match (at, song, &state.announcement_live) {
        // Media by itself: what it is, and its name.
        _ if let Some(media) = &media => what_and_whose(&media.what, &media.name),
        (Some(at), Some(song), _) => {
            let group = song.slides().nth(at.slide).map(|(group, _)| group.name.as_str()).unwrap_or_default();
            what_and_whose(group, &song.title)
        }
        // With no slide on screen, the announcements are what the audience sees: the song, or the
        // picture or video on now (by its name in the media strip, a media playlist's too).
        (_, _, Some((_, playing))) => {
            let item =
                state.announcement_media.as_ref().and_then(|shown| show.media().iter().find(|m| m.id == shown.item));
            let playing = item.map_or_else(|| playing.clone(), |item| crate::media::label(&item.name, show.media()));
            what_and_whose(t("right.preview.announcements", "Announcements"), &playing)
        }
        // Nothing on screen, and a Backdrop stands where the audience screens would be black
        // (never the stage's, and not one whose picture is missing): it is named.
        _ if !anything_shows
            && !state.preview_stage
            && !state.backdrop_missing
            && let Some(backdrop) = &state.backdrop =>
        {
            what_and_whose(t("right.preview.backdrop", "Backdrop"), &backdrop.bare_name())
        }
        _ => {
            let words_now = if anything_shows {
                t("right.preview.no_slide", "No slide on screen")
            } else {
                t("right.preview.nothing", "Nothing on screen")
            };
            let line = spaced(ui, &words_now.to_uppercase(), label.clone(), SCREEN_DIM, 0.7);
            painter.galley(pos2(words.min.x, first_y - line.size().y / 2.0), line, SCREEN_DIM);
            None
        }
    };
    // A click on it goes to the slide on screen: opens its item and brings the slide into view
    // (the menu bar's Go to the Slide on Screen, for every system).
    let id = ui.scope_id().with("readout go");
    if at.is_some() {
        let go_live = t("right.preview.go_live", "Go to the slide on screen");
        let lines = show_all_at.map_or(readout, |key| readout.with_max_x(key.min.x - 4.0));
        let go = ui.interact(lines, id, Sense::click());
        let go = go.full_name_and_hint(go_live, whole.as_deref()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if go.clicked() {
            state.menu_asked = Some(crate::menubar::Action::ShowLiveSong);
        }
    } else if let Some(whole) = whole {
        ui.interact(readout, id, Sense::hover()).full_name(whole);
    }
    if let Some(second) = second {
        let line = spaced_within(ui, &second, label, SCREEN_DIM, 0.7, words.width());
        painter.galley(pos2(words.min.x, first_y + READOUT_LINE - line.size().y / 2.0), line, TEXT_FAINT);
    }
    // Under them, beside the figure, what Next will put on screen; for media by itself, its
    // second line (there is no "Next:" then, but for a media playlist and a video set to go on).
    // It stands one line under the first; with the second line there, one line under that, at
    // the foot of its room.
    let under = match &media {
        // The narrow form has one line there: the second line, when there is one, has it.
        _ if narrow && has_second => None,
        Some(media) => media.second.clone(),
        None => state.next_line.clone(),
    };
    let under_room = Rect::from_min_size(pos2(readout.min.x, readout.max.y), vec2(readout.width(), NEXT_LINE));
    let under_y = if has_second { under_room.center().y } else { first_y + READOUT_LINE };
    let under_line =
        Rect::from_min_max(pos2(words.min.x, under_y - NEXT_LINE / 2.0), pos2(words.max.x, under_y + NEXT_LINE / 2.0));
    next_line(ui, state, under_room, under_line, under.as_deref());
    if let Some(key) = show_all_at.filter(|_| show.builds_left()) {
        let id = ui.scope_id().with("show all");
        let hint = t("right.preview.show_all.hint", "Show the slide as after its last step");
        if kit::word_key(ui, key, id, show_all, false, true).hint(hint).clicked() {
            commands.push(Command::ShowAll);
        }
    }

    let row = Rect::from_min_max(
        pos2(inner.min.x + 2.0, readout.max.y + NEXT_LINE + 6.0),
        pos2(inner.max.x - 2.0, readout.max.y + NEXT_LINE + 6.0 + VIDEO_ROW),
    );
    preview_rows(ui, show, state, row, fold);
}

/// The preview block's two rows: what plays in `row`, its handle under it, and the fold that
/// hangs from the handle, `fold` tall, when it is open.
///
/// The rows stay where they are as the box opens and closes, and answer at once then. A press as
/// what they hold changes ([`meant_for_row`]), or on the box as it comes where other keys were
/// ([`meant_for_box`]), asks nothing; but VOLUME, once held, is held until it is let go
/// ([`meant_for_volume`]).
fn preview_rows(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, row: Rect, fold: f32) {
    let (for_row, for_box, for_volume) = (meant_for_row(ui), meant_for_box(ui), meant_for_volume(ui));
    // Identify first: it covers every screen the room sees, so it can be stopped from here
    // whatever else plays, however it was started.
    if state.identify {
        if playing_line(
            ui,
            state,
            row,
            t("right.playing.identify", "Identifying the screens:"),
            t("right.playing.identify_room", "the room sees it"),
            t("right.playing.stop", "Stop"),
            t("right.playing.identify_stop", "Take each screen's name and colour off it"),
        ) && for_row
        {
            state.identify = false;
        }
    } else if let Some((of, video)) = row_video(state) {
        let handle = Rect::from_min_size(pos2(row.min.x, row.max.y + VIDEO_GAP), vec2(row.width(), VIDEO_HANDLE));
        let open = fold > 0.0;
        let mut asked = video_row(ui, video, row).filter(|_| for_row);
        let form = video_box_form(ui.ctx(), row.width());
        let toggled = video_handle(ui, video, of.then(video.end_action), video_shown_at(ui, video), handle, open);
        if open {
            let panel = Rect::from_min_size(handle.left_bottom(), vec2(handle.width(), fold - VIDEO_FOLD_BELOW));
            let level = state.video_level;
            asked = video_controls(ui, video, level, panel, form)
                .filter(|asked| for_box || (for_volume && matches!(asked, crate::home::VideoRequest::Volume(_))))
                .or(asked);
        }
        if toggled {
            state.video_controls_open = !state.video_controls_open;
            ui.ctx().request_repaint();
        }
        if let Some(asked) = asked {
            of.ask(state, asked);
        }
    } else if let Some(live) = state.input_live.clone().filter(|_| state.test_picture().is_none()) {
        // A video input on the Media layer has the video's two rows: its sound meter and its
        // SOUND key, then the bar its stats hang from.
        let handle = Rect::from_min_size(pos2(row.min.x, row.max.y + VIDEO_GAP), vec2(row.width(), VIDEO_HANDLE));
        let open = fold > 0.0;
        if crate::video_inputs::row(ui, &live, row) && for_row {
            state.media_request = Some(crate::home::MediaRequest::NdiMute(live.item, !live.muted));
        }
        if crate::video_inputs::handle(ui, &live, handle, open) {
            state.input_stats_open = !state.input_stats_open;
            ui.ctx().request_repaint();
        }
        if open {
            let panel = Rect::from_min_size(handle.left_bottom(), vec2(handle.width(), fold - VIDEO_FOLD_BELOW));
            let moved = crate::video_inputs::stats(ui, &live, state.video_level, panel);
            if let Some(level) = moved.filter(|_| for_volume) {
                state.set_video_level(level);
            }
        }
    } else {
        // A test pattern has its line in the row; a video input on the Media layer under it
        // keeps its SOUND key at the row's end.
        let mut rest = row;
        if let Some(item) = show.live_media().and_then(|at| show.media().get(at))
            && let Some(ndi) = item.ndi.as_ref()
        {
            let hint = crate::video_inputs::sound_hint();
            let (sound, clicked) = media_sound_key(ui, row, ndi.muted, hint);
            if clicked && for_row {
                state.media_request = Some(crate::home::MediaRequest::NdiMute(item.id, !ndi.muted));
            }
            rest.max.x = sound.min.x - 8.0;
        }
        if let Some(test) = state.wall_test {
            let one = state.screens.iter().find(|screen| test == crate::wall_test::WallTest::One(screen.id));
            let on = one.map_or_else(
                || t("right.playing.wall_all", "on every screen").to_owned(),
                |screen| screen.name.clone(),
            );
            if playing_line(
                ui,
                state,
                rest,
                t("right.playing.wall", "Wall test picture:"),
                &on,
                t("right.playing.off", "Off"),
                t("right.playing.wall_off", "Take the wall test picture off"),
            ) && for_row
            {
                state.wall_test = None;
            }
        } else if let Some(pattern) = state.test_pattern {
            let name = match pattern {
                crate::props::TestPattern::ColorBars => t("right.playing.bars", "Colour bars"),
                crate::props::TestPattern::Grid => t("right.playing.grid", "Grid"),
                crate::props::TestPattern::White => t("right.playing.white", "White"),
            };
            if playing_line(
                ui,
                state,
                rest,
                t("right.playing.pattern", "Test pattern:"),
                name,
                t("right.playing.off", "Off"),
                t("right.playing.pattern_off", "Take the test pattern off the audience screens"),
            ) && for_row
            {
                state.test_pattern = None;
            }
        }
    }
}

/// The six layer keys and Clear All of the right column: where each is, and what it asks.
type ColumnKeys = [(Rect, Command); 7];

/// How many tool tabs there are at most.
const COLUMN_TABS: usize = 7;

/// What is kept of the right column from one frame to the next.
#[derive(Clone, Copy)]
struct ColumnKept {
    /// The room its open box had, and when the box last came, went or changed under a press.
    fold: f32,
    box_changed: Option<f64>,
    /// How far the page is scrolled, and how far it was as Clear All stops at the top.
    scrolled: f32,
    stops_at: f32,
    /// The open tab; how far each tab's list was scrolled as it was left; and how much of the page
    /// each tab took, from the tab keys to the page's foot, when it was drawn last.
    tab: usize,
    lists: [f32; COLUMN_TABS],
    tab_tall: [Option<f32>; COLUMN_TABS],
    /// Where its keys could be pressed, and where Clear All was in the last moment.
    keys: ColumnKeys,
    clear_was: ClearWas,
    /// Where the page's top and the tools' were in the window, and how far the page has gone since that
    /// last counted as moving ([`PAGE_MOVES`]).
    place: Option<(f32, f32)>,
    gone: f32,
    /// The last time the box's room moved the keys, and the last time the page or a list moved.
    moved: Option<KeysMoved>,
    motion: Option<InMotion>,
    /// While a press that [`keys_moved_catch`] took is held: the key it was meant for, if any.
    pressed: Option<Option<Command>>,
    /// What had the keyboard.
    focus: Option<egui::Id>,
}

/// How long after the keys moved a click may still be meant for what stood there before: as long as
/// a double-click takes.
const KEYS_SETTLE: f64 = 0.4;

fn keys_fresh(at: f64, now: f64) -> bool {
    (0.0..KEYS_SETTLE).contains(&(now - at))
}

/// Whether the pointer, now at `now`, is where it was `then` (but for a hand's tremble).
fn pointer_still(then: Option<egui::Pos2>, now: Option<egui::Pos2>) -> bool {
    const TREMBLE: f32 = 6.0;
    then.zip(now).is_some_and(|(then, now)| then.distance(now) <= TREMBLE)
}

/// The same with no pointer both times, as between a finger's touches.
fn pointer_same(then: Option<egui::Pos2>, now: Option<egui::Pos2>) -> bool {
    pointer_still(then, now) || (then.is_none() && now.is_none())
}

/// The box's room moved what is under it at `at`, however it came to (its bar pressed, a video
/// begun, ended or cleared): the pointer was at `pointer` then, if there was one (a finger is none until
/// it touches), and the keys had been at `keys`.
#[derive(Clone, Copy)]
struct KeysMoved {
    at: f64,
    pointer: Option<egui::Pos2>,
    keys: ColumnKeys,
    /// What is over the box moved too: the page got shorter than what it was scrolled.
    all: bool,
}

impl KeysMoved {
    /// Whether a press at `at` means what stood there before: under the pointer that was there and
    /// hasn't moved, and wherever a finger (`finger`) comes down, which had its place in mind already. A
    /// mouse that has come into the window since means what is there now.
    fn meant_before(&self, at: Option<egui::Pos2>, finger: bool) -> bool {
        pointer_still(self.pointer, at) || (self.pointer.is_none() && finger)
    }
}

/// Whether a finger is on the screen, or was in this frame: a quick tap comes and goes in one.
fn by_finger(input: &egui::InputState) -> bool {
    input.any_touches() || input.events.iter().any(|event| matches!(event, egui::Event::Touch { .. }))
}

/// Where Clear All's top was in the last half second or so and when, the latest last: some twentieths of
/// a second apart.
#[derive(Clone, Copy)]
struct ClearWas([(f64, f32); 10]);

impl ClearWas {
    fn note(&mut self, now: f64, top: f32) {
        if now - self.0[9].0 >= 0.05 {
            self.0.rotate_left(1);
            self.0[9] = (now, top);
        }
    }

    /// Whether it, now at `clear`, has stood still for `long` seconds: a press on its face then would
    /// have been on it all that time, but for half its height.
    fn stood(&self, now: f64, clear: Rect, long: f64) -> bool {
        for (at, top) in self.0.iter().rev() {
            if (top - clear.min.y).abs() >= clear.height() / 2.0 {
                return false;
            }
            if now - at >= long {
                break;
            }
        }
        true
    }
}

/// What is in the column moves, or did until `at`: the page is scrolled or running out, or a list's cards
/// took another shape (`jumped`, [`column_jumped`]). The pointer was at `pointer` as it began, on `under`.
#[derive(Clone, Copy)]
struct InMotion {
    at: f64,
    jumped: bool,
    pointer: Option<egui::Pos2>,
    under: Option<egui::Id>,
}

fn column_kept_id() -> egui::Id {
    egui::Id::unique("right column kept")
}

/// How far to scroll the right column's `page` for what has changed since it was drawn last, before
/// anything of it is drawn; `None` to leave it as it is.
///
/// - The box came, went or changed its room over the column's top edge: the page goes along, so what
///   is in sight stays where it is. In sight, what is under the box moves, and that is noted for
///   [`keys_moved_catch`]. Changed again within a moment, under a pointer that hasn't moved, what
///   stood there first counts (one video ending and the next beginning).
/// - Another tab is open: with Clear All at the top its list is where it was left; else the page
///   stays.
/// - The tools were asked for (`asked`: a tab opened by anything but its own key): the page goes only as
///   far as it takes to have the tab's first nine cards in sight, those that can be numbered, and the list
///   is at its top.
/// - Never past the page's foot.
fn settle_page(
    ui: &egui::Ui,
    page: &crate::small_window::RightPage,
    fold: f32,
    column: Rect,
    tab: usize,
    asked: bool,
) -> Option<f32> {
    let (now, pointer) = ui.input(|input| (input.time, input.pointer.interact_pos()));
    let kept: Option<ColumnKept> = ui.data(|data| data.get_temp(column_kept_id()));
    let mut kept = kept.unwrap_or(ColumnKept {
        fold,
        box_changed: None,
        scrolled: 0.0,
        stops_at: page.stops_at(),
        tab,
        lists: [0.0; COLUMN_TABS],
        tab_tall: [None; COLUMN_TABS],
        keys: [(Rect::NOTHING, Command::ClearAll); 7],
        clear_was: ClearWas([(f64::NEG_INFINITY, f32::NAN); 10]),
        place: None,
        gone: 0.0,
        moved: None,
        motion: None,
        pressed: None,
        focus: None,
    });
    let before = kept.scrolled;
    let grown = page.stops_at() - kept.stops_at;
    let box_over_the_top = before > page.open_box;
    let mut to = if box_over_the_top { before + grown } else { before };
    let another_tab = kept.tab != tab;
    if another_tab {
        if let Some(list) = kept.lists.get_mut(kept.tab) {
            *list = (before - kept.stops_at).max(0.0);
        }
        if before >= kept.stops_at - 0.5 {
            to = page.stops_at() + kept.lists.get(tab).copied().unwrap_or_default();
        }
        kept.tab = tab;
    }
    if asked {
        let tall = kept.tab_tall.get(tab).copied().flatten().unwrap_or(TOOLS_NUMBERED).min(TOOLS_NUMBERED);
        to = to.max(page.tools + tall - column.height()).min(page.stops_at());
    }
    if (another_tab || asked || grown.abs() > 0.01)
        && let Some(Some(tall)) = kept.tab_tall.get(tab)
    {
        to = to.min(page.tools + tall - column.height());
    }
    let to = to.max(0.0);
    let turned = fold - kept.fold;
    if turned.abs() > 0.5 {
        // (The points' line comes and goes at the box's foot: nothing else in the box moves.)
        let line_alone = fold > 0.0 && kept.fold > 0.0 && (turned.abs() - VIDEO_RESET_LINE).abs() <= 0.5;
        if !line_alone {
            kept.box_changed = Some(now);
        }
        // Part of the box was in sight, its bar over the top edge: what is over the bar comes there.
        let in_part = box_over_the_top && !line_alone && before < page.open_box + kept.fold;
        if (before + grown - to).abs() > 0.5 || in_part {
            let first = kept.moved.filter(|moved| keys_fresh(moved.at, now) && pointer_same(moved.pointer, pointer));
            let moved = first.unwrap_or(KeysMoved { at: now, pointer, keys: kept.keys, all: false });
            let all = moved.all || box_over_the_top || (to - before).abs() > 0.5;
            kept.moved = Some(KeysMoved { at: now, all, ..moved });
        }
        kept.fold = fold;
    }
    ui.data_mut(|data| data.insert_temp(column_kept_id(), kept));
    ((to - before).abs() > 0.01).then_some(to)
}

/// What the preview block's row has the keys of, as [`preview_rows`] draws it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RowHolds {
    Nothing,
    Identify,
    /// The video of this item on this layer.
    Video(RowVideo, Option<sp_model::Uuid>),
    Input(sp_model::Uuid),
    WallTest,
    Pattern,
}

fn row_holds(show: &Show, state: &HomeState) -> RowHolds {
    let on_media = show.live_media().and_then(|at| show.media().get(at));
    if state.identify {
        RowHolds::Identify
    } else if let Some((of, _)) = row_video(state) {
        let item = match of {
            RowVideo::Media => on_media.map(|item| item.id),
            RowVideo::Announcement => state.announcement_media.as_ref().map(|shown| shown.item),
        };
        RowHolds::Video(of, item)
    } else if state.wall_test.is_some() {
        RowHolds::WallTest
    } else if state.test_pattern.is_some() {
        RowHolds::Pattern
    } else if let Some(live) = &state.input_live {
        RowHolds::Input(live.item)
    } else {
        on_media.filter(|item| item.ndi.is_some()).map_or(RowHolds::Nothing, |item| RowHolds::Input(item.id))
    }
}

/// What is kept of the row from one frame to the next: what it holds, when that last changed,
/// when the pointer was last pressed, and whether that press was meant for the open box as it
/// was then.
#[derive(Clone, Copy)]
struct RowKept {
    holds: RowHolds,
    changed: Option<f64>,
    pressed: Option<f64>,
    pressed_for_box: bool,
}

fn row_kept(ui: &egui::Ui) -> Option<RowKept> {
    ui.data(|data| data.get_temp(egui::Id::unique("preview row kept")))
}

/// Notes what the row holds and when the pointer was pressed, before anything of the column is
/// drawn. What comes where nothing was takes the place of nothing, so a press is meant for it at
/// once.
fn note_row(ui: &egui::Ui, holds: RowHolds) {
    let (now, pressed) = ui.input(|input| (input.time, input.pointer.any_pressed()));
    let mut kept = row_kept(ui).unwrap_or(RowKept { holds, changed: None, pressed: None, pressed_for_box: true });
    if kept.holds != holds {
        if kept.holds != RowHolds::Nothing {
            kept.changed = Some(now);
        }
        kept.holds = holds;
    }
    let keep = |kept| ui.data_mut(|data| data.insert_temp(egui::Id::unique("preview row kept"), kept));
    if pressed {
        kept.pressed = Some(now);
        keep(kept);
        kept.pressed_for_box = meant_for_box(ui);
    }
    keep(kept);
}

/// Whether what is asked in this frame is asked with the pointer: held, or let go in it. The
/// keyboard and a screen reader ask with no press, of what is there now.
fn by_pointer(ui: &egui::Ui) -> bool {
    ui.input(|input| input.pointer.any_down() || input.pointer.any_released())
}

/// Whether the pointer's last press came once what changed at `changed` had settled: one before
/// that was meant for what stood there before, whenever it is let go. True of what isn't asked
/// with the pointer ([`by_pointer`]).
fn pressed_since(ui: &egui::Ui, changed: Option<f64>) -> bool {
    let pressed = row_kept(ui).and_then(|kept| kept.pressed);
    let since = pressed.zip(changed).is_none_or(|(pressed, changed)| pressed - changed >= KEYS_SETTLE);
    since || !by_pointer(ui)
}

/// Whether the last press on the row was meant for what is there now: for the video, the input or
/// the line it holds.
fn meant_for_row(ui: &egui::Ui) -> bool {
    pressed_since(ui, row_kept(ui).and_then(|kept| kept.changed))
}

/// Whether the last press on the open box was meant for it: it had been there for a moment, and
/// for what the row holds now.
fn meant_for_box(ui: &egui::Ui) -> bool {
    let kept: Option<ColumnKept> = ui.data(|data| data.get_temp(column_kept_id()));
    meant_for_row(ui) && pressed_since(ui, kept.and_then(|kept| kept.box_changed))
}

/// Whether the pointer that moves VOLUME was meant for it as it was pressed. It is one level for
/// every video and input, so it stays in the hand as the next video begins or the box changes.
fn meant_for_volume(ui: &egui::Ui) -> bool {
    row_kept(ui).is_none_or(|kept| kept.pressed_for_box) || !by_pointer(ui)
}

/// How long after the page last counted as moving a finger's tap still only stops it. What a tap is for
/// is seen, so no longer than that.
const FINGER_SETTLE: f64 = 0.1;
/// How far the page goes before it counts as moving, and again before it still does. The end of a
/// run-out, or of a trackpad's, creeps its last few points for a second and more: that is a page at rest
/// to the eye, and what is on it is pressed.
const PAGE_MOVES: f32 = 6.0;

fn column_jumped_id() -> egui::Id {
    egui::Id::unique("right column jumped")
}

/// Says that a list in the right column has just put its cards elsewhere, by itself, with the page where
/// it was: [`keys_moved_catch`] then keeps presses from what came under the pointer.
pub(crate) fn column_jumped(ui: &egui::Ui) {
    ui.data_mut(|data| data.insert_temp(column_jumped_id(), true));
}

/// The pieces of the catch over the moving column, round the at most two places left open in it.
const CATCHES: usize = 16;

fn catch_id(piece: usize) -> egui::Id {
    egui::Id::unique(("right column catch", piece))
}

fn moved_catch_id() -> egui::Id {
    egui::Id::unique("right column keys moved")
}

/// A finger that comes down on a catch over the column holds the page, as anywhere else in it: it
/// stops, goes along with the finger, and runs on as that is lifted. `page` is its scroll area. (The
/// catch takes drags too, so that no fader or card under it does.)
///
/// A tap that came and went since the last drawing holds nothing any more: where the page is to stop then.
fn caught_press_scrolls(ctx: &egui::Context, page: egui::Id) -> Option<f32> {
    if !ctx.input(|input| input.pointer.any_pressed() && by_finger(input)) {
        return None;
    }
    let catches = || (0..CATCHES).map(catch_id).chain([moved_catch_id()]).filter_map(|id| ctx.read_response(id));
    if catches().any(|catch| catch.is_pointer_button_down_on()) {
        ctx.set_dragged_id(page.with("area"));
        None
    } else if catches().any(|catch| catch.clicked()) {
        ctx.data(|data| data.get_temp::<ColumnKept>(column_kept_id())).map(|kept| kept.scrolled)
    } else {
        None
    }
}

/// What a press at `at` in the column (drawn in `ui`) would reach, and where that is: as drawn last
/// (`before`), or as drawn now.
fn pressable_at(ui: &egui::Ui, before: bool, at: egui::Pos2) -> Option<(egui::Id, Rect)> {
    let layer = ui.layer_id();
    let a_catch = |id: egui::Id| id == moved_catch_id() || (0..CATCHES).any(|piece| id == catch_id(piece));
    ui.ctx().viewport(|viewport| {
        let pass = if before { &viewport.prev_pass } else { &viewport.this_pass };
        let there = |widget: &&egui::WidgetRect| {
            widget.sense.senses_click() && widget.interact_rect.contains(at) && !a_catch(widget.id)
        };
        pass.widgets.get_layer(layer).filter(there).last().map(|widget| (widget.id, widget.interact_rect))
    })
}

/// What is left of `pieces` with `hole` cut out of them.
fn cut_out(pieces: Vec<Rect>, hole: Rect) -> Vec<Rect> {
    let round = |piece: Rect| {
        let hole = piece.intersect(hole);
        if !hole.is_positive() {
            return vec![piece];
        }
        let row = piece.with_min_y(hole.min.y).with_max_y(hole.max.y);
        let parts = [
            piece.with_max_y(hole.min.y),
            piece.with_min_y(hole.max.y),
            row.with_max_x(hole.min.x),
            row.with_min_x(hole.max.x),
        ];
        parts.into_iter().filter(|part| part.is_positive()).collect()
    };
    pieces.into_iter().flat_map(round).collect()
}

/// While what is in the column moves, and for a moment after, keeps a press from what has come under the
/// pointer, or the finger, meanwhile. The keys work all along for a pointer that has moved to them since.
///
/// **As the page scrolls or runs out, or a list's cards jump** ([`column_jumped`]), one catch lies over
/// the whole column, whatever is in it: a press there does nothing, and a finger's stops the page
/// ([`caught_press_scrolls`]). Two places are left open in it: what the resting pointer was on as the
/// motion began, while that is still under it; and Clear All wherever it stands still, which always works
/// at once. (Where Clear All has just come under a resting pointer it doesn't yet stand still.)
///
/// **As the open box moves the keys** ([`settle_page`]), takes the pointer's presses on the tools (from
/// `tools_top`, under Clear All): they do nothing. Under a pointer that hasn't moved since, and wherever
/// a finger comes down, a press goes to the key that stood there before, so a double-click on Clear All
/// is Clear All twice, one on MEDIA never reaches the key that took its place, and a click aimed at Clear
/// All as a video ends by itself still clears; and one on a tool that starts a video never reaches Clear
/// All. Which key is meant is settled as the pointer is pressed, and a press taken stays taken until it is
/// let go, however long that is and wherever the pointer slips to.
///
/// Only the pointer: the keyboard, `sp`, the phones and a screen reader go past it. And only its
/// presses: the wheel, and a finger that scrolls, go past it too.
///
/// `place` is where the page's top and the tools' are now.
fn keys_moved_catch(
    ui: &egui::Ui,
    column: Rect,
    place: (f32, f32),
    tools_top: f32,
    fold: f32,
    keys: &ColumnKeys,
    commands: &mut Vec<Command>,
) {
    let (now, there, origin, finger) =
        ui.input(|input| (input.time, input.pointer.interact_pos(), input.pointer.press_origin(), by_finger(input)));
    let jumped = ui.data_mut(|data| data.remove_temp::<bool>(column_jumped_id())).is_some();
    let Some(before) = ui.data(|data| data.get_temp::<ColumnKept>(column_kept_id())) else { return };
    // The page moved, and what is in it with it: where the box comes or goes over the top edge, the page
    // goes along so that nothing in sight moves.
    let scrolled = before.place.map_or(0.0, |(top, tools)| {
        let (top, tools) = (place.0 - top, place.1 - tools);
        if top.abs() < tools.abs() { top } else { tools }
    });
    let gone = before.gone + scrolled;
    let moves = gone.abs() >= PAGE_MOVES;
    let motion = if moves || jumped {
        let first = before
            .motion
            .filter(|motion| keys_fresh(motion.at, now) && pointer_same(motion.pointer, there))
            .unwrap_or_else(|| {
                let under = there.and_then(|at| pressable_at(ui, true, at)).map(|(id, _)| id);
                InMotion { at: now, jumped: false, pointer: there, under }
            });
        Some(InMotion { at: now, jumped: jumped || first.jumped, ..first })
    } else {
        before.motion.filter(|motion| keys_fresh(motion.at, now))
    };
    let clear = keys[6].0;
    let mut clear_was = before.clear_was;
    clear_was.note(now, clear.min.y);
    let gone = if moves { 0.0 } else { gone };
    let mut kept =
        ColumnKept { fold, keys: *keys, clear_was, place: Some(place), gone, motion, pressed: None, ..before };

    if let Some(motion) = motion {
        // How long a press is kept back, by whether there is a pointer: a finger's tap once the page has as
        // good as come to rest is for what is seen there.
        let settle = if there.is_some() || motion.jumped { KEYS_SETTLE } else { FINGER_SETTLE };
        let left = settle - (now - motion.at);
        if left > 0.0 {
            if pointer_same(motion.pointer, there) {
                let same = there
                    .and_then(|at| pressable_at(ui, false, at))
                    .filter(|(id, _)| motion.under == Some(*id))
                    .map(|(_, rect)| rect);
                // Clear All that stands still: under a resting pointer for as long as a double-click takes.
                let comes_there = there.is_some_and(|at| clear.contains(at));
                let still = if comes_there { KEYS_SETTLE } else { FINGER_SETTLE };
                let clear = clear_was.stood(now, clear, still).then_some(clear);
                let pieces = [same, clear].into_iter().flatten().fold(vec![column], cut_out);
                for (piece, rect) in pieces.into_iter().enumerate().take(CATCHES) {
                    ui.interact(rect, catch_id(piece), Sense::CLICK | Sense::DRAG);
                }
            }
            // Drawn again without it as soon as the moment is over.
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
    }

    let key_at = |keys: &ColumnKeys, at: egui::Pos2| keys.iter().position(|(key, _)| key.contains(at));
    let id = moved_catch_id();
    let held =
        ui.ctx().read_response(id).is_some_and(|response| response.is_pointer_button_down_on() || response.clicked());
    let fresh = before.moved.filter(|moved| keys_fresh(moved.at, now));
    if let Some(moved) = before.moved.filter(|_| fresh.is_some() || held) {
        // (With no pointer about, what presses next may be a finger.)
        let still = moved.meant_before(there, finger || there.is_none());
        let mut over = column.with_min_y(tools_top.min(column.max.y));
        if still && moved.all {
            over = column;
        } else if still {
            over.min.y = moved.keys.iter().chain(keys).fold(over.min.y, |top, (key, _)| top.min(key.min.y));
        }
        let response = ui.interact(over, id, Sense::CLICK | Sense::DRAG);
        if held || response.is_pointer_button_down_on() || response.clicked() {
            // As it was settled at the press; now, when this is the press.
            let meant = before.pressed.unwrap_or_else(|| {
                let at = origin.or(there)?;
                let keys = if moved.meant_before(Some(at), finger) { &moved.keys } else { keys };
                key_at(keys, at).map(|key| keys[key].1)
            });
            if clicked_by_pointer(&response) {
                commands.extend(meant);
            } else {
                kept.pressed = Some(meant);
            }
        }
        // Drawn again without it as soon as the moment is over: until then it takes the presses.
        let left = if fresh.is_some() { KEYS_SETTLE - (now - moved.at) } else { 0.05 };
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
    ui.data_mut(|data| data.insert_temp(column_kept_id(), kept));
}

/// What stands over the open tab's list while Clear All is at the top (it, the tab keys and the
/// tab's heading), and what a Clear All at the column's foot takes there.
const TOOLS_HEAD: f32 = RIGHT_INSET + CLEAR_ALL + OVER_TABS + 77.0 + 36.0;
const CLEAR_ALL_FOOT: f32 = CLEAR_ALL + 2.0 * RIGHT_INSET;
/// How much of the page the tab keys, the tab's heading and nine of its tallest cards take.
const TOOLS_NUMBERED: f32 = 77.0 + 36.0 + 9.0 * 85.0 + RIGHT_INSET;

/// Scrolls the right column so that `rect`, in an open tab's page, stands in the middle of what
/// shows of the list there, unless it is in sight.
pub(crate) fn tool_into_sight(ui: &egui::Ui, rect: Rect) {
    if !ui.clip_rect().contains_rect(rect) {
        ui.scroll_to_rect(rect.translate(vec2(0.0, -TOOLS_HEAD / 2.0)), Some(Align::Center));
    }
}

/// Scrolls the right column (drawn in `ui`, its scroll area) so that what the keyboard, or a screen
/// reader, has just gone to in it is in sight, clear of Clear All, whose own place is at `clear`.
/// What the pointer has pressed is in sight.
fn focused_into_sight(ui: &egui::Ui, column: Rect, clear: f32) {
    let focus = ui.memory(|memory| memory.focused());
    let before = ui.data_mut(|data| {
        let mut kept = data.get_temp::<ColumnKept>(column_kept_id())?;
        let before = std::mem::replace(&mut kept.focus, focus);
        data.insert_temp(column_kept_id(), kept);
        Some(before)
    });
    let Some(id) = focus.filter(|_| before != Some(focus) && !by_pointer(ui)) else { return };
    let Some(there) = ui.ctx().read_response(id) else { return };
    let rect = there.rect;
    let all_of_it = there.interact_rect.is_positive() && there.interact_rect.height() >= rect.height() - 0.5;
    if all_of_it || there.layer_id != ui.layer_id() || !column.x_range().contains(rect.center().x) {
        return;
    }
    let by = if rect.min.y < clear { CLEAR_ALL_FOOT / 2.0 } else { -TOOLS_HEAD / 2.0 };
    ui.scroll_to_rect(rect.translate(vec2(0.0, by)), Some(Align::Center));
}

/// The one screen the preview looks at, if it looks at one.
fn looked_at(state: &HomeState) -> Option<&crate::screens::Screen> {
    let id = state.preview_screen?;
    state.screens.iter().find(|screen| screen.id == id)
}

/// Why a screen shows nothing in the room, if it doesn't: switched off, or its display not
/// connected.
fn screen_not_showing(state: &HomeState, screen: &crate::screens::Screen) -> Option<String> {
    use crate::screens::Output;
    if screen.is_off() {
        return Some(tf("right.screen.off", "{screen} is switched off", &[("screen", &screen.name)]));
    }
    match &screen.output {
        Output::Display(name) if !state.displays.iter().any(|display| &display.name == name) => {
            Some(tf("right.screen.gone", "{screen} is not connected", &[("screen", &screen.name)]))
        }
        _ => None,
    }
}

/// The menu of screens to look at in the preview: what the room sees, each audience screen, then
/// the stage screens. A screen that shows nothing says so beside its name.
fn look_at_menu(ui: &mut egui::Ui, state: &mut HomeState) {
    use crate::screens::Kind;
    ui.set_min_width(232.0);
    let mut chosen: Option<(Option<sp_model::Uuid>, bool)> = None;
    let heading = |ui: &mut egui::Ui, words: &str| {
        ui.label(egui::RichText::new(words).size(11.5).color(TEXT_FAINT));
    };
    heading(ui, t("right.look_at.audience", "Audience"));
    let everyone = state.preview_screen.is_none() && !state.preview_stage;
    if ui.add(egui::Button::selectable(everyone, t("right.look_at.room", "What the room sees"))).clicked() {
        chosen = Some((None, false));
    }
    for stage in [false, true] {
        if stage {
            ui.separator();
            heading(ui, t("right.look_at.stage", "Stage"));
        }
        for screen in state.screens.iter().filter(|screen| (screen.kind == Kind::Stage) == stage) {
            let words = match screen_not_showing(state, screen) {
                Some(_) if screen.is_off() => {
                    tf("right.look_at.off", "{screen} \u{b7} off", &[("screen", &screen.name)])
                }
                Some(_) => tf("right.look_at.gone", "{screen} \u{b7} not connected", &[("screen", &screen.name)]),
                None => screen.name.clone(),
            };
            let on = state.preview_screen == Some(screen.id);
            if ui.add(egui::Button::selectable(on, words)).clicked() {
                chosen = Some((Some(screen.id), stage));
            }
        }
    }
    if let Some((screen, stage)) = chosen {
        state.preview_screen = screen;
        state.preview_stage = stage;
        ui.close();
    }
}

/// One line in the preview block's row for what is playing: what it is, its name, and a small
/// key at the right that stops it. Returns true when the key was clicked.
fn playing_line(
    ui: &egui::Ui,
    state: &mut HomeState,
    row: Rect,
    what: &str,
    name: &str,
    key: &str,
    hint: &str,
) -> bool {
    let font = FontId::proportional(12.0);
    let key_wide = ui.painter().layout_no_wrap(key.to_owned(), font.clone(), TEXT).size().x + 18.0;
    let button = Rect::from_min_size(pos2(row.max.x - key_wide, row.center().y - 13.0), vec2(key_wide, 26.0));
    let response = ui.interact(button, egui::Id::unique(("playing line", what)), Sense::click());
    let fill = if response.hovered() { BUTTON_HOVER } else { Color32::from_rgb(0x1e, 0x1e, 0x1e) };
    ui.painter().rect_filled(button, 13.0, fill);
    ui.painter().text(button.center(), Align2::CENTER_CENTER, key, font.clone(), TEXT);
    // The person just sent here sees it.
    let playing = crate::ready::Control::Playing;
    if state.pointed.is_some_and(|(at, _)| at == playing) && !ui.clip_rect().contains_rect(button) {
        ui.scroll_to_rect(button, Some(Align::Center));
    }
    crate::home::point_out(ui, state, playing, button, 13.0);
    let words = Rect::from_min_max(row.min, pos2(button.min.x - 8.0, row.max.y));
    let painter = ui.painter().with_clip_rect(words);
    let said = painter.text(words.left_center(), Align2::LEFT_CENTER, what, font, SCREEN_DIM);
    painter.text(pos2(said.max.x + 5.0, words.center().y), Align2::LEFT_CENTER, name, semibold(12.0), TEXT);
    // Only the pointer's click takes it off the screens: never Return or Space on the key while
    // it has the keyboard.
    clicked_by_pointer(&response.hint(hint))
}

const VIDEO_ROW: f32 = 32.0;
const VIDEO_GAP: f32 = 7.0;
const VIDEO_HANDLE: f32 = 26.0;
pub(crate) const VIDEO_ROOM: f32 = VIDEO_ROW + VIDEO_GAP + VIDEO_HANDLE;
/// How much more the video's rows take than the one 30-point row before them.
pub(crate) const VIDEO_ROOM_ADDED: f32 = VIDEO_ROOM - 30.0;
const PREVIEW_HEIGHT: f32 = 316.0 + VIDEO_ROOM_ADDED;
/// The room inside the box's edge, and between its rows, as the design has them.
const VIDEO_FOLD_PADDING: f32 = 9.0;
const VIDEO_FOLD_GAP: f32 = 7.0;
/// The box's rows, as the design has them: FILE and GONE a line of words each; a row of keys,
/// their 26 points and the edge 2 deep under them; VOLUME, its fader.
const VIDEO_FILE_ROW: f32 = 17.0;
const VIDEO_GONE_ROW: f32 = 15.0;
const VIDEO_KEYS_ROW: f32 = 28.0;
const VIDEO_VOLUME_ROW: f32 = 20.0;
/// The box with its six rows: FILE, GONE, AT THE END, JUMP, VOLUME, and STARTS AT with ENDS AT
/// on one row.
const VIDEO_FOLD_HEIGHT: f32 = 2.0 * VIDEO_FOLD_PADDING
    + VIDEO_FILE_ROW
    + VIDEO_GONE_ROW
    + 3.0 * VIDEO_KEYS_ROW
    + VIDEO_VOLUME_ROW
    + 5.0 * VIDEO_FOLD_GAP;
/// In a column narrower than the usual one, the captions of AT THE END, JUMP and the points stand on a
/// line of their own over their keys ([`VideoBoxForm::Narrow`]).
const VIDEO_CAPTION_ROW: f32 = 12.0;
/// The line a point's time has of its own in [`VideoBoxForm::Narrowest`].
const VIDEO_TIME_LINE: f32 = 13.0;
const VIDEO_CAPTION_OVER: f32 = VIDEO_CAPTION_ROW + 3.0;
/// The line at the box's foot while a point is set, with the key that plays the whole video again.
const VIDEO_RESET_LINE: f32 = VIDEO_FOLD_GAP + VIDEO_KEYS_ROW;
/// The least room a key of the narrow box leaves either side of its words.
const VIDEO_KEY_CLEAR: f32 = 3.0;
/// How much narrower the video's rows and its box are than the preview block: its inset and 2
/// more on each side.
const VIDEO_ROWS_IN: f32 = 24.0;
/// The least length of the place bar in the video's row. Where the time left would leave it
/// less, that stands on the bar under the row, in place of VIDEO ([`video_left_in_row`]).
const VIDEO_BAR_LEAST: f32 = 70.0;
/// The room under the box, inside the preview's black panel.
const VIDEO_FOLD_BELOW: f32 = 2.0;
/// The outline of the bar under the video's row and of the box that hangs from it.
pub(crate) const VIDEO_EDGE: Color32 = Color32::from_rgb(0x26, 0x26, 0x26);
/// The edge the keys of the video's row stand on, on the preview's black.
const VIDEO_KEY_EDGE: Color32 = Color32::from_rgb(0x1a, 0x1a, 0x1a);
/// The lit part of a fader of the video's, and VOLUME's while the video's sound is off.
const FADER_LIT: Color32 = Color32::from_rgb(0xc4, 0xc4, 0xbe);
const FADER_LIT_OFF: Color32 = Color32::from_rgb(0x5a, 0x5a, 0x57);

/// How the box's rows stand, in the design's order in either form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VideoBoxForm {
    /// Each caption beside its keys, and the two points on one row.
    Design,
    /// In a column narrower than the usual one: a name stands beside a value or a fader, and over a
    /// row of keys, those as wide as each other.
    Narrow,
    /// In one so narrow that a point's caption and a time of hours don't fit over its key side by
    /// side: that time has a line of its own under its caption.
    Narrowest,
}

/// How tall the box is for `video` in this form: without AT THE END while a media playlist
/// decides how the video ends, and with the line for the whole video while a point is set.
fn video_fold_height(video: &crate::home::VideoLive, form: VideoBoxForm) -> f32 {
    let over = if form == VideoBoxForm::Design { 0.0 } else { VIDEO_CAPTION_OVER };
    let times = if form == VideoBoxForm::Narrowest { VIDEO_TIME_LINE } else { 0.0 };
    let end = if video.in_playlist { -VIDEO_KEYS_ROW - VIDEO_FOLD_GAP } else { over };
    let reset = if video_points_set(video) { VIDEO_RESET_LINE } else { 0.0 };
    VIDEO_FOLD_HEIGHT + end + 2.0 * over + times + reset
}

/// Whether the video starts or ends anywhere but at its own start and end.
fn video_points_set(video: &crate::home::VideoLive) -> bool {
    video.settings.starts_at.is_some() || video.settings.ends_at.is_some()
}

/// The box's captions and the words on its keys, row by row: at the end, jump, and the points.
fn video_end_words() -> (&'static str, [&'static str; 4]) {
    (
        t("videocontrols.at_the_end", "AT THE END"),
        [
            t("videocontrols.stop", "STOP"),
            t("videocontrols.clear", "CLEAR"),
            t("videocontrols.loop", "LOOP"),
            t("videocontrols.next", "NEXT"),
        ],
    )
}

fn video_jump_words() -> (&'static str, [&'static str; 5]) {
    (
        t("videocontrols.jump", "JUMP"),
        [
            t("videocontrols.start", "START"),
            t("videocontrols.back_ten", "−10 S"),
            t("videocontrols.back_one", "−1 S"),
            t("videocontrols.ahead_one", "+1 S"),
            t("videocontrols.ahead_ten", "+10 S"),
        ],
    )
}

/// The same in a box too narrow for them ([`video_jump_short`]): the caption says that the steps are
/// seconds, and the keys the figures alone.
fn video_jump_words_short() -> (&'static str, [&'static str; 5]) {
    let start = video_jump_words().1[0];
    (t("videocontrols.jump.seconds", "JUMP, SECONDS"), [start, "\u{2212}10", "\u{2212}1", "+1", "+10"])
}

/// Whether JUMP's five keys, their usual words clear of their sides, are too wide for a row of the
/// narrow box `room` wide. By the width and the language alone.
fn video_jump_short(ctx: &egui::Context, room: f32) -> bool {
    let (gap, padding) = video_keys_apart(VIDEO_JUMP_KEYS, true);
    let keys = video_jump_words().1.map(|words| {
        spaced_in(ctx, &words.to_uppercase(), video_key_font(), TEXT, VIDEO_KEY_SPACING).size().x + 2.0 * padding
    });
    keys.iter().sum::<f32>() + gap * (keys.len() - 1) as f32 > room
}

fn video_point_words() -> ([&'static str; 2], [&'static str; 2]) {
    (
        [t("videocontrols.starts_at", "STARTS AT"), t("videocontrols.ends_at", "ENDS AT")],
        [t("videocontrols.start_here", "START HERE"), t("videocontrols.end_here", "END HERE")],
    )
}

/// The form of the video's box, `wide` across: by the width and the captions' words alone, so a video
/// starting, ending or changing never changes it.
fn video_box_form(ctx: &egui::Context, wide: f32) -> VideoBoxForm {
    let usual = RIGHT_WIDTH - 2.0 * RIGHT_INSET - VIDEO_ROWS_IN;
    if wide >= usual - 0.01 {
        return VideoBoxForm::Design;
    }
    let half = (wide - 2.0 * VIDEO_FOLD_PADDING - VIDEO_POINT_GAP) / 2.0;
    let time = spaced_in(ctx, "00:00:00", fixed(VIDEO_POINT_TIME), TEXT_DIM, 0.0).size().x;
    let fits = |caption: &str| {
        let caption = spaced_in(ctx, &caption.to_uppercase(), video_point_font(), TEXT_FAINT, 0.6);
        caption.size().x + VIDEO_POINT_GAP + time <= half
    };
    if video_point_words().0.into_iter().all(fits) { VideoBoxForm::Narrow } else { VideoBoxForm::Narrowest }
}

/// How much room the open box wants under the preview: the box whole, `wide` across, and the
/// room under it.
fn video_fold_room(ctx: &egui::Context, state: &HomeState, wide: f32) -> f32 {
    match (row_video(state), &state.input_live) {
        (Some((_, video)), _) if state.video_controls_open && !state.identify => {
            video_fold_height(video, video_box_form(ctx, wide)) + VIDEO_FOLD_BELOW
        }
        // A video input's stats box, in the same place.
        (None, Some(live)) if state.input_stats_open && !state.identify && state.test_picture().is_none() => {
            crate::video_inputs::stats_height(live) + VIDEO_FOLD_BELOW
        }
        _ => 0.0,
    }
}

/// Which layer's video the preview block's row has the keys of (and `sp video … --layer`
/// names).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowVideo {
    Media,
    Announcement,
}

impl RowVideo {
    pub(crate) fn ask(self, state: &mut HomeState, request: crate::home::VideoRequest) {
        match (self, request) {
            // One level for all video, whichever layer's video it was moved on.
            (_, crate::home::VideoRequest::Volume(level)) => state.set_video_level(level),
            (Self::Media, _) => state.video_request = Some(request),
            (Self::Announcement, _) => state.announcement_video_request = Some(request),
        }
    }

    /// What a video on this layer does at its end, set to `chosen`: on the Announcements layer
    /// NEXT stops, as STOP does, so the show behind the layer isn't moved by it.
    pub(crate) fn then(self, chosen: sp_model::VideoEnd) -> sp_model::VideoEnd {
        match (self, chosen) {
            (Self::Announcement, sp_model::VideoEnd::Next) => sp_model::VideoEnd::Stop,
            _ => chosen,
        }
    }
}

/// The video whose keys the preview block's row has: the announcement's while the layer shows
/// it over the slides (it covers the media), then the one on the media layer, then the
/// announcement's that a lobby screen alone shows.
pub(crate) fn row_video(state: &HomeState) -> Option<(RowVideo, &crate::home::VideoLive)> {
    let announced =
        state.announcement_media.as_ref().and_then(|shown| Some((shown.video.as_ref()?, shown.over_slides)));
    match (announced, state.video_live.as_ref()) {
        (Some((video, true)), _) => Some((RowVideo::Announcement, video)),
        (_, Some(video)) => Some((RowVideo::Media, video)),
        (Some((video, false)), None) => Some((RowVideo::Announcement, video)),
        (None, None) => None,
    }
}

/// Whether the row under the preview has the test picture's line while one is on: Identify and a
/// video take the row first.
pub(crate) fn pattern_line_shows(state: &HomeState) -> bool {
    !state.identify && row_video(state).is_none()
}

fn video_clock(seconds: f64) -> String {
    crate::audio::clock(std::time::Duration::try_from_secs_f64(seconds.max(0.0)).unwrap_or_default())
}

/// The time left's colour: amber in the last 30 seconds and orange in the last 10 while the
/// video plays, never while it loops.
fn video_left_ink(left: Option<f64>, looping: bool, playing: bool) -> Color32 {
    match left.filter(|_| playing && !looping) {
        Some(left) if left <= 10.0 => TALLY,
        Some(left) if left <= 30.0 => CARE,
        _ => SCREEN_DIM,
    }
}

/// The time left as the design writes it: a minus and the time, or a dash while the video's
/// length isn't known yet.
fn video_left_words(left: Option<f64>) -> String {
    left.map_or_else(|| "–".to_owned(), |left| format!("-{}", video_clock(left.ceil())))
}

/// The words on a key of the video's row or box, as the design sets them: capitals in the mono
/// face, a little apart.
fn video_key_words(ui: &egui::Ui, words: &str, ink: Color32) -> Arc<egui::Galley> {
    spaced(ui, &words.to_uppercase(), video_key_font(), ink, VIDEO_KEY_SPACING)
}

/// The face of the words on the box's keys, and the room between their letters.
fn video_key_font() -> FontId {
    fixed_semibold(10.0)
}
const VIDEO_KEY_SPACING: f32 = 0.5;

/// A key of the video's box, as the design draws them: a small key with its words in capitals
/// in the mono face, held down while `on` (a latching key in use).
fn video_key(ui: &egui::Ui, rect: Rect, id: egui::Id, words: &str, on: bool, enabled: bool) -> egui::Response {
    let (response, face) = kit::key(ui, rect, id, &kit::Key::small().latched(on).enabled(enabled));
    let ink = if enabled { TEXT } else { TEXT_FAINT };
    let galley = video_key_words(ui, words, ink);
    ui.painter().galley(face.center() - galley.size() / 2.0, galley, ink);
    response
}

/// How wide each of a row of the video's keys is, as the design's rows share their room (unlike
/// [`shared_widths`], in unequal parts): what `room` leaves after the gaps between them, in
/// parts (`shares`), but none narrower than its words need (`least`), the others sharing what
/// those leave. If even the least each needs is more than there is, each gives up the same part
/// of it.
fn flex_widths(room: f32, gap: f32, shares: &[f32], least: &[f32]) -> Vec<f32> {
    let free = (room - gap * shares.len().saturating_sub(1) as f32).max(0.0);
    let mut held = vec![false; shares.len()];
    loop {
        let taken: f32 = least.iter().zip(&held).filter(|(_, held)| **held).map(|(least, _)| least).sum();
        let parts: f32 = shares.iter().zip(&held).filter(|(_, held)| !**held).map(|(share, _)| share).sum();
        let widths: Vec<f32> = shares
            .iter()
            .zip(least)
            .zip(&held)
            .map(|((share, least), held)| if *held { *least } else { (free - taken) * share / parts })
            .collect();
        let short: Vec<usize> = (0..shares.len()).filter(|&at| !held[at] && widths[at] < least[at]).collect();
        if short.is_empty() {
            return widths;
        }
        short.into_iter().for_each(|at| held[at] = true);
        if held.iter().all(|held| *held) {
            let all: f32 = least.iter().sum();
            return least.iter().map(|least| least * (free / all.max(1.0)).min(1.0)).collect();
        }
    }
}

/// A caption of the box, as the design sets them: capitals in the mono face, faint, in at least
/// a fold's caption room ([`kit::CAPTION`]). Returns where what follows it starts, 6 after it.
pub(crate) fn video_caption(ui: &egui::Ui, row: Rect, words: &str) -> f32 {
    video_caption_in(ui, row, words, kit::CAPTION)
}

/// A caption's words, laid out.
fn video_caption_words(ui: &egui::Ui, words: &str) -> Arc<egui::Galley> {
    spaced(ui, &words.to_uppercase(), fixed_semibold(9.5), TEXT_FAINT, 0.57)
}

/// [`video_caption`] in at least `least`.
fn video_caption_in(ui: &egui::Ui, row: Rect, words: &str, least: f32) -> f32 {
    let caption = video_caption_words(ui, words);
    let wide = caption.size().x.max(least);
    ui.painter().galley(pos2(row.min.x, row.center().y - caption.size().y / 2.0), caption, TEXT_FAINT);
    row.min.x + wide + 6.0
}

/// A caption of the box that says, under Quick Help, what its row is for (`about`).
pub(crate) fn video_caption_about(ui: &egui::Ui, row: Rect, id: egui::Id, words: &str, about: &str) -> f32 {
    video_caption_said(ui, row, id, words, about, kit::CAPTION)
}

/// [`video_caption_about`] in at least `least`.
fn video_caption_said(ui: &egui::Ui, row: Rect, id: egui::Id, words: &str, about: &str, least: f32) -> f32 {
    let after = video_caption_in(ui, row, words, least);
    ui.interact(row.with_max_x(after - 6.0), id.with(("caption", words)), Sense::hover()).status(about);
    after
}

/// Where a row of the box's keys is, its caption drawn: beside it, or on a line of its own over it
/// (`over`).
fn video_keys_field(ui: &egui::Ui, row: Rect, id: egui::Id, over: bool, words: &str, about: &str) -> Rect {
    if over {
        video_caption_about(ui, row.with_max_y(row.min.y + VIDEO_CAPTION_ROW), id, words, about);
        row.with_min_y(row.min.y + VIDEO_CAPTION_OVER)
    } else {
        row.with_min_x(video_caption_about(ui, row, id, words, about))
    }
}

/// Where the parts of the video's row are, as the design has them: Play or Pause at the left
/// (40 × 26), SOUND at the right as wide as its words, the time left before it (`left`, at
/// least 40 wide), and the place in the video between, 10 from each. In a narrow column the
/// time left isn't there ([`video_left_in_row`]), and the place has its room.
struct VideoRowParts {
    play: Rect,
    bar: Rect,
    left: Option<Rect>,
}

/// Whether the time left stands in the video's row: not where that would leave the place bar
/// less than [`VIDEO_BAR_LEAST`], and then it stands on the bar under the row. By the row's width
/// and the language alone, never by how long the time is.
fn video_left_in_row(ui: &egui::Ui, row: Rect) -> bool {
    media_sound_rect(ui, row).min.x - 8.0 - 40.0 - 10.0 - (row.min.x + 40.0 + 10.0) >= VIDEO_BAR_LEAST
}

fn video_row_parts(ui: &egui::Ui, row: Rect, left: &str) -> VideoRowParts {
    let play = Rect::from_min_size(pos2(row.min.x, row.min.y + 2.0), vec2(40.0, 26.0));
    let sound = media_sound_rect(ui, row);
    let left = video_left_in_row(ui, row).then(|| {
        let wide = spaced(ui, left, fixed_medium(12.0), TEXT, 0.0).size().x.max(40.0);
        Rect::from_min_max(pos2(sound.min.x - 8.0 - wide, row.min.y), pos2(sound.min.x - 8.0, row.max.y))
    });
    let y = row.center().y;
    let until = left.map_or(sound.min.x, |left| left.min.x) - 10.0;
    let bar = Rect::from_x_y_ranges(play.max.x + 10.0..=until, y - 10.0..=y + 10.0);
    VideoRowParts { play, bar, left }
}

/// Where the SOUND key is in the preview's row: at its right end, as wide as its words with
/// its lamp before them.
fn media_sound_rect(ui: &egui::Ui, row: Rect) -> Rect {
    let words = video_key_words(ui, t("videocontrols.sound", "SOUND"), TEXT);
    let wide = 10.0 + 6.0 + 6.0 + words.size().x + 10.0;
    Rect::from_min_size(pos2(row.max.x - wide, row.min.y + 2.0), vec2(wide, 26.0))
}

/// The SOUND key at the right end of the preview's row, shared by a video and a video input:
/// latched with its green lamp lit while the sound plays; `hint` says whose sound. Returns
/// where it is and whether a pointer's click asked for the other.
pub(crate) fn media_sound_key(ui: &mut egui::Ui, row: Rect, muted: bool, hint: &str) -> (Rect, bool) {
    let sound = media_sound_rect(ui, row);
    let sound_id = ui.scope_id().with("video sound");
    let look = kit::Key { edge: VIDEO_KEY_EDGE, ..kit::Key::small() }.latched(!muted);
    let (response, face) = kit::key(ui, sound, sound_id, &look);
    let y = face.center().y;
    kit::lamp(ui, pos2(face.min.x + 13.0, y), 6.0, sound_id, (!muted).then_some(kit::OK), kit::Pace::Lamp);
    let words = video_key_words(ui, t("videocontrols.sound", "SOUND"), TEXT);
    ui.painter().galley(pos2(face.min.x + 22.0, y - words.size().y / 2.0), words, TEXT);
    (sound, clicked_by_pointer(&response.hint(hint)))
}

/// The time left before the video ends, from `shown` seconds in, with its left middle at `at`:
/// amber and then orange, with a glow, near the end. Returns where it is.
fn paint_video_left(ui: &egui::Ui, video: &crate::home::VideoLive, shown: f64, at: egui::Pos2) -> Rect {
    let left = video.bounds().1.map(|end| (end - shown).max(0.0));
    let words = video_left_words(left);
    let ink = video_left_ink(left, video.looping, video.playing);
    let font = fixed_medium(12.0);
    if ink == TALLY {
        for offset in [vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, -1.0), vec2(0.0, 1.0)] {
            ui.painter().text(at + offset, Align2::LEFT_CENTER, &words, font.clone(), ink.gamma_multiply(0.22));
        }
    }
    ui.painter().text(at, Align2::LEFT_CENTER, words, font, ink)
}

/// The place in the video its row shows, once [`video_bar`] has drawn it in this frame: where
/// its cap is held, or where the player is.
fn video_shown_at(ui: &egui::Ui, video: &crate::home::VideoLive) -> f64 {
    let held: Option<(f64, u64)> = ui.data(|data| data.get_temp(ui.scope_id().with("video bar").with("held at")));
    let now = ui.ctx().cumulative_frame_nr();
    held.filter(|(_, drawn)| *drawn == now).map_or_else(|| video.clamp(video.position), |(at, _)| at)
}

/// The transport stays in the same place as videos come and go.
fn video_row(ui: &mut egui::Ui, video: &crate::home::VideoLive, row: Rect) -> Option<crate::home::VideoRequest> {
    use crate::home::VideoRequest;
    let id = ui.scope_id();
    let left_at = |at: f64| video.bounds().1.map(|end| (end - at).max(0.0));
    let parts = video_row_parts(ui, row, &video_left_words(left_at(video.clamp(video.position))));
    let (glyph, words) = if video.playing {
        (Icon::Pause, t("right.video.pause", "Pause"))
    } else {
        (Icon::Play, t("right.video.play", "Play"))
    };
    // The widest key, the lighter face.
    let look = kit::Key { fill: kit::KEY_HI, hover: kit::SEL, edge: VIDEO_KEY_EDGE, ..kit::Key::small() };
    let (play, face) = kit::key(ui, parts.play, id.with("video play"), &look);
    icons::paint(ui.painter(), glyph, Rect::from_center_size(face.center(), egui::Vec2::splat(12.0)), TEXT);
    let mut asked = clicked_by_pointer(&play.hint(words)).then_some(VideoRequest::TogglePause);

    let hint = t("videocontrols.sound.hint", "The video's sound, on or off");
    let (_, clicked) = media_sound_key(ui, row, video.muted, hint);
    if clicked {
        asked = Some(VideoRequest::Muted(!video.muted));
    }

    let (shown, on_bar) = video_bar(ui, video, parts.bar);
    if let Some(left) = parts.left {
        paint_video_left(ui, video, shown, left.left_center());
        ui.interact(left, id.with("video left"), Sense::hover())
            .status(t("videocontrols.left.hint", "The time left before the video ends"));
    }
    on_bar.or(asked)
}

/// The bar under the video's row: its lamp, VIDEO (or the time left from `shown` seconds in,
/// where the row has no room for it, [`video_left_in_row`]), what happens at its end (`then`), and
/// at the right what a click does, CONTROLS or HIDE, with its arrow. A flat bar, lighter under
/// the pointer and while the box hangs open from it.
fn video_handle(
    ui: &egui::Ui,
    video: &crate::home::VideoLive,
    then: sp_model::VideoEnd,
    shown: f64,
    row: Rect,
    open: bool,
) -> bool {
    use sp_model::VideoEnd;
    let id = egui::Id::unique("video controls");
    let response = ui
        .interact(row, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .hint(t("videocontrols.controls.hint", "Show or put away the deeper control of the video"));
    let hovered = response.hovered();
    let corner = egui::CornerRadius { nw: 8, ne: 8, sw: if open { 0 } else { 8 }, se: if open { 0 } else { 8 } };
    let fill = if open || hovered { Color32::from_gray(0x1c) } else { Color32::from_gray(0x15) };
    ui.painter().rect(row, corner, fill, Stroke::new(1.0, VIDEO_EDGE), StrokeKind::Inside);
    let y = row.center().y;
    kit::lamp(ui, pos2(row.min.x + 12.0, y), 6.0, id, video.playing.then_some(kit::OK), kit::Pace::Lamp);
    let font = fixed_semibold(9.5);
    let name_at = pos2(row.min.x + 23.0, y);
    let name = if video_left_in_row(ui, row) {
        let words = t("videocontrols.video", "VIDEO").to_uppercase();
        paint_spaced(ui, name_at, Align2::LEFT_CENTER, &words, font.clone(), TEXT, 0.57)
    } else {
        paint_video_left(ui, video, shown, name_at)
    };
    let (words, icon) = if open {
        (t("videocontrols.hide", "HIDE"), Icon::ChevronUp)
    } else {
        (t("videocontrols.controls", "CONTROLS"), Icon::ChevronDown)
    };
    let ink = if hovered { TEXT } else { TEXT_DIM };
    let arrow = Rect::from_min_size(pos2(row.max.x - 9.0 - 13.0, y - 6.5), vec2(13.0, 13.0));
    icons::paint(ui.painter(), icon, arrow, ink);
    let said = paint_spaced(
        ui,
        pos2(arrow.min.x - 8.0, y),
        Align2::RIGHT_CENTER,
        &words.to_uppercase(),
        font.clone(),
        ink,
        0.57,
    );
    if !video.in_playlist {
        let words = match then {
            VideoEnd::Stop => t("videocontrols.then_stops", "Then stops"),
            VideoEnd::Clear => t("videocontrols.then_clears", "Then clears"),
            VideoEnd::Loop => t("videocontrols.loops", "Loops"),
            VideoEnd::Next => t("videocontrols.then_next", "Then next"),
        };
        let dot = paint_spaced(ui, pos2(name.max.x + 8.0, y), Align2::LEFT_CENTER, "·", font.clone(), TEXT_FAINT, 0.57);
        let room = said.min.x - 8.0 - (dot.max.x + 8.0);
        let then = spaced_within(ui, &words.to_uppercase(), font, TEXT_FAINT, 0.57, room);
        ui.painter().galley(pos2(dot.max.x + 8.0, y - then.size().y / 2.0), then, TEXT_FAINT);
    }
    clicked_by_pointer(&response)
}

/// Where the box's rows are in `panel`, top to bottom, as the design has them; AT THE END only
/// with `at_the_end`, and the line for the whole video only with `reset`.
struct VideoBoxRows {
    file: Rect,
    gone: Rect,
    at_the_end: Option<Rect>,
    jump: Rect,
    volume: Rect,
    points: Rect,
    reset: Option<Rect>,
}

fn video_box_rows(panel: Rect, at_the_end: bool, reset: bool, form: VideoBoxForm) -> VideoBoxRows {
    let inside = panel.shrink(VIDEO_FOLD_PADDING);
    let mut top = inside.min.y;
    let mut next = |tall: f32| {
        let row = Rect::from_min_size(pos2(inside.min.x, top), vec2(inside.width(), tall));
        top += tall + VIDEO_FOLD_GAP;
        row
    };
    let keys = VIDEO_KEYS_ROW + if form == VideoBoxForm::Design { 0.0 } else { VIDEO_CAPTION_OVER };
    let times = if form == VideoBoxForm::Narrowest { VIDEO_TIME_LINE } else { 0.0 };
    VideoBoxRows {
        file: next(VIDEO_FILE_ROW),
        gone: next(VIDEO_GONE_ROW),
        at_the_end: at_the_end.then(|| next(keys)),
        jump: next(keys),
        volume: next(VIDEO_VOLUME_ROW),
        points: next(keys + times),
        reset: reset.then(|| next(VIDEO_KEYS_ROW)),
    }
}

/// A file's name in `room`: cut short with "…" when long, or with its middle left out (`ending`), so
/// its ending shows. And whether it was cut.
fn video_file_name(ui: &egui::Ui, name: &str, room: f32, ending: bool) -> (Arc<egui::Galley>, bool) {
    use crate::home::settings::find_card::{cut_middle, most_that_fits};
    let laid = |name: &str, room: f32| spaced_within(ui, name, semibold(12.5), TEXT, 0.0, room);
    let whole = laid(name, room);
    if !ending || !whole.elided {
        let cut = whole.elided;
        return (whole, cut);
    }
    let keep = most_that_fits(name.chars().count(), |keep| {
        spaced(ui, &cut_middle(name, keep), semibold(12.5), TEXT, 0.0).size().x <= room
    });
    (laid(&cut_middle(name, keep), room), true)
}

/// A row of the box's keys in `field`, `gap` apart, sharing it as [`flex_widths`] does, none
/// narrower than its words and `padding` either side: each its words, what it asks for, its
/// hint and its share; `on` the one held down. What a click asked for.
fn video_keys<T: Copy>(
    ui: &egui::Ui,
    field: Rect,
    id: egui::Id,
    (gap, padding): (f32, f32),
    keys: &[(&str, T, &str, f32)],
    on: impl Fn(T) -> bool,
    enabled: bool,
) -> Option<T> {
    let least: Vec<f32> =
        keys.iter().map(|(words, ..)| video_key_words(ui, words, TEXT).size().x + 2.0 * padding).collect();
    let shares: Vec<f32> = keys.iter().map(|(.., share)| *share).collect();
    let widths = flex_widths(field.width(), gap, &shares, &least);
    let mut x = field.min.x;
    let mut asked = None;
    for (&(words, value, hint, _), wide) in keys.iter().zip(widths) {
        let key = Rect::from_min_size(pos2(x, field.min.y), vec2(wide, 26.0));
        if clicked_by_pointer(&video_key(ui, key, id.with(words), words, on(value), enabled).hint(hint)) {
            asked = Some(value);
        }
        x = key.max.x + gap;
    }
    asked
}

/// The box under the video's bar: its file, its time, what happens at its end (not while a media
/// playlist decides it), jumps, VOLUME (`level`, how loud every video plays) and its points.
fn video_controls(
    ui: &egui::Ui,
    video: &crate::home::VideoLive,
    level: u8,
    panel: Rect,
    form: VideoBoxForm,
) -> Option<crate::home::VideoRequest> {
    use crate::home::VideoRequest;
    use sp_model::VideoEnd;
    let corner = egui::CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 };
    ui.painter().rect(panel, corner, Color32::from_gray(16), Stroke::new(1.0, VIDEO_EDGE), StrokeKind::Inside);
    let id = ui.scope_id().with("video fold");
    let narrow = form != VideoBoxForm::Design;
    let rows = video_box_rows(panel, !video.in_playlist, video_points_set(video), form);
    // In the narrow form what stands beside FILE, GONE and VOLUME begins at one place.
    let captions = if narrow {
        [t("videocontrols.file", "FILE"), t("videocontrols.gone", "GONE"), t("videocontrols.volume", "VOLUME")]
            .iter()
            .map(|words| video_caption_words(ui, words).size().x)
            .fold(kit::CAPTION, f32::max)
    } else {
        kit::CAPTION
    };
    let (start, end) = video.bounds();
    let time = |at: Option<f64>| at.map_or_else(|| "–".to_owned(), video_clock);

    // FILE: its name, said whole on hover when it is cut.
    let field = rows.file.with_min_x(video_caption_in(ui, rows.file, t("videocontrols.file", "FILE"), captions));
    let (name, cut) = video_file_name(ui, &video.name, field.width(), narrow);
    ui.interact(rows.file, id.with("file"), Sense::hover()).full_name_and_hint(
        t("videocontrols.file.hint", "The file of the video playing"),
        cut.then_some(video.name.as_str()),
    );
    ui.painter().galley(pos2(field.min.x, field.center().y - name.size().y / 2.0), name, TEXT);

    // GONE at the left, LENGTH and its time at the right; a time so long that LENGTH has no room
    // beside it stands alone.
    let y = rows.gone.center().y;
    // (In the narrowest column GONE takes no more than its words, for LENGTH to have its room.)
    let caption = video_caption_words(ui, t("videocontrols.length", "LENGTH"));
    let usual_time = spaced(ui, "00:00", fixed_medium(13.0), TEXT, 0.0).size().x;
    let both = captions + 6.0 + usual_time + 6.0 + caption.size().x + 6.0 + usual_time;
    let gone_least = if narrow && both > rows.gone.width() { 0.0 } else { captions };
    let gone_at = video_caption_in(ui, rows.gone, t("videocontrols.gone", "GONE"), gone_least);
    let painter = ui.painter();
    let gone = painter.text(
        pos2(gone_at, y),
        Align2::LEFT_CENTER,
        video_clock(video.position - start),
        fixed_medium(13.0),
        TEXT_DIM,
    );
    let length = painter.text(
        pos2(rows.gone.max.x, y),
        Align2::RIGHT_CENTER,
        time(end.map(|end| end - start)),
        fixed_medium(13.0),
        TEXT_DIM,
    );
    let caption_at = pos2(length.min.x - 6.0 - caption.size().x, y - caption.size().y / 2.0);
    let mut length_place = rows.gone.with_min_x(length.min.x);
    if caption_at.x >= gone.max.x + 6.0 {
        length_place.min.x = caption_at.x;
        painter.galley(caption_at, caption, TEXT_FAINT);
    }
    ui.interact(rows.gone.with_max_x(length_place.min.x - 1.0), id.with("gone"), Sense::hover())
        .status(t("videocontrols.gone.hint", "How long the video has played, from where it starts"));
    ui.interact(length_place, id.with("length"), Sense::hover())
        .status(t("videocontrols.length.hint", "How long the video plays, from where it starts to where it ends"));

    // AT THE END: four keys sharing the row, the one in use held down.
    let end_action = rows.at_the_end.and_then(|row| {
        let (caption, [stop, clear, looping, next]) = video_end_words();
        let about = t("videocontrols.at_the_end.hint", "What the video does when it ends");
        let field = video_keys_field(ui, row, id, narrow, caption, about);
        video_keys(
            ui,
            field,
            id,
            video_keys_apart(VIDEO_END_KEYS, narrow),
            &[
                (stop, VideoEnd::Stop, t("videocontrols.stop.hint", "Stay on the last picture"), 1.0),
                (clear, VideoEnd::Clear, t("videocontrols.clear.hint", "Take the video off the screen"), 1.0),
                (looping, VideoEnd::Loop, t("videocontrols.loop.hint", "Start again from the beginning"), 1.0),
                (next, VideoEnd::Next, t("videocontrols.next.hint", "Go to the next item"), 1.0),
            ],
            |end| end == video.end_action,
            true,
        )
        .map(VideoRequest::EndAction)
    });

    // JUMP: START a little wider than the steps (but in the narrow form), never past the points.
    let short = narrow && video_jump_short(ui.ctx(), rows.jump.width());
    let words = if short { video_jump_words_short() } else { video_jump_words() };
    let (caption, [restart, back_ten, back_one, ahead_one, ahead_ten]) = words;
    let about = t("videocontrols.jump.hint", "Move back or forward in the video");
    let field = video_keys_field(ui, rows.jump, id, narrow, caption, about);
    let restart_share = if narrow { 1.0 } else { 1.2 };
    let skip = |by| VideoRequest::Seek(video.clamp(video.position + by));
    let jump = video_keys(
        ui,
        field,
        id,
        video_keys_apart(VIDEO_JUMP_KEYS, narrow),
        &[
            (
                restart,
                VideoRequest::Restart,
                t("videocontrols.start.hint", "Back to where the video starts"),
                restart_share,
            ),
            (back_ten, skip(-10.0), t("videocontrols.back_ten.hint", "Back 10 seconds"), 1.0),
            (back_one, skip(-1.0), t("videocontrols.back_one.hint", "Back 1 second"), 1.0),
            (ahead_one, skip(1.0), t("videocontrols.ahead_one.hint", "Forward 1 second"), 1.0),
            (ahead_ten, skip(10.0), t("videocontrols.ahead_ten.hint", "Forward 10 seconds"), 1.0),
        ],
        |_| false,
        end.is_some(),
    );

    // VOLUME: the level for every video.
    let caption = t("videocontrols.volume", "VOLUME");
    let about = t("settings.sound.video_level.hint", "How loud every video plays: one level for them all");
    let field = rows.volume.with_min_x(video_caption_said(ui, rows.volume, id, caption, about, captions));
    let volume = video_volume(ui, level, video.muted, field).map(VideoRequest::Volume);

    // STARTS AT and ENDS AT, each with its key.
    let ([starts_at, ends_at], [start_here, end_here]) = video_point_words();
    let points = video_points(
        ui,
        rows.points,
        id,
        form,
        [
            (
                starts_at,
                time(Some(start)),
                t("videocontrols.starts_at.hint", "Where the video starts each time it plays"),
            ),
            (ends_at, time(end), t("videocontrols.ends_at.hint", "Where the video ends each time it plays")),
        ],
        [
            (
                start_here,
                t("videocontrols.start_here.hint", "Start the video from where it is now, every time"),
                end.is_some_and(|end| video.position < end),
            ),
            (
                end_here,
                t("videocontrols.end_here.hint", "End the video where it is now, every time"),
                end.is_some() && video.position > start,
            ),
        ],
    );

    // While either is set, the key that plays the whole video again, in words, under them.
    let reset = rows.reset.and_then(|row| {
        let words = t("videocontrols.reset_points", "The whole video again");
        let key = row.with_max_y(row.min.y + 26.0);
        let key = video_key(ui, key, id.with("video points reset"), &words.to_uppercase(), false, true);
        clicked_by_pointer(&key.hint(words)).then_some(VideoRequest::ResetPoints)
    });
    end_action.or(jump).or(volume).or(points).or(reset)
}

/// Settings › Sound's row for video sound, as the design's routing strip draws it, with what the
/// app can do now: its lamp, lit while a video plays; its name and what it is; and the level for
/// all video, the one VOLUME under the preview moves, as the strip's level and its numbers. (The
/// design's Goes to, Channels, Mute and Test are for when sound can be sent elsewhere.)
pub(crate) fn video_sound_settings(ui: &mut egui::Ui, state: &mut HomeState) {
    // The design's strip: 14 above, 24 below, a line across its top; the source 150 wide, the
    // level at most 130 and its numbers 40, with 10 between.
    const SOURCE: f32 = 150.0;
    const LEVEL: f32 = 130.0;
    const NUMBERS: f32 = 40.0;
    let playing = row_video(state).is_some_and(|(_, video)| video.playing);
    let width = ui.available_width();
    let (strip, _) = ui.allocate_exact_size(vec2(width, 14.0 + 36.0 + 24.0), Sense::hover());
    ui.painter().hline(strip.x_range(), strip.min.y + 0.5, Stroke::new(1.0, LINE));
    let middle = strip.min.y + 14.0 + 18.0;
    let id = ui.scope_id().with("video sound");
    kit::lamp(ui, pos2(strip.min.x + 4.0, middle), 8.0, id, playing.then_some(kit::OK), kit::Pace::Lamp);
    let words_at = strip.min.x + 18.0;
    let room = (SOURCE - 18.0).max(1.0);
    let name = crate::home::settings::parts::one_line(
        ui,
        t("settings.sound.video", "Video sound"),
        semibold(13.0),
        TEXT,
        room,
    );
    let note = crate::home::settings::parts::one_line(
        ui,
        t("settings.sound.video_note", "A video on the screens"),
        egui::FontId::proportional(12.0),
        TEXT_FAINT,
        room,
    );
    let tall = name.size().y + 1.0 + note.size().y;
    let top = middle - tall / 2.0;
    ui.painter().galley(pos2(words_at, top), name.clone(), TEXT);
    ui.painter().galley(pos2(words_at, top + name.size().y + 1.0), note, TEXT_FAINT);
    let level_room = (width - SOURCE - 10.0 - NUMBERS - 10.0).clamp(1.0, LEVEL);
    let field = Rect::from_min_max(
        pos2(strip.max.x - NUMBERS - 10.0 - level_room, middle - 11.0),
        pos2(strip.max.x, middle + 11.0),
    );
    if let Some(level) = settings_video_level(ui, state.video_level, field, NUMBERS + 10.0) {
        state.set_video_level(level);
    }
}

/// Settings › Sound's level for all video (`level`, 0 to 100) in `field`, as the design's
/// routing strip draws a level: a thin groove lit as far as a round cap, then its numbers, in
/// the last `numbers` of the field. The level it was moved to.
fn settings_video_level(ui: &egui::Ui, level: u8, field: Rect, numbers: f32) -> Option<u8> {
    const CAP: f32 = 14.0;
    let volume = level.min(100);
    let bar = field.with_max_x(field.max.x - numbers);
    let interact = ui
        .interact(bar, ui.scope_id().with("video volume"), Sense::click_and_drag())
        .hint(t("settings.sound.video_level.hint", "How loud every video plays: one level for them all"));
    let was = f32::from(volume) / 100.0;
    let cap = Rect::from_center_size(pos2(kit::fader_x(bar, was, CAP), bar.center().y), egui::Vec2::splat(CAP));
    let shown = kit::fader_pointer(ui, &interact, cap).map_or(was, |x| kit::fader_fraction(bar, x, CAP));
    if interact.hovered() || interact.is_pointer_button_down_on() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let groove = Rect::from_center_size(bar.center(), vec2(bar.width(), 5.0));
    let painter = ui.painter();
    painter.rect_filled(groove, 2.5, kit::KEY_HI);
    painter.rect_filled(groove.with_max_x(groove.min.x + groove.width() * shown), 2.5, TEXT);
    painter.circle_filled(pos2(kit::fader_x(groove, shown, CAP), groove.center().y), CAP / 2.0, TEXT);
    let now = (shown * 100.0).round() as u8;
    painter.text(field.right_center(), Align2::RIGHT_CENTER, format!("{now}%"), fixed(12.0), TEXT_DIM);
    (now != volume).then_some(now)
}

/// VOLUME in the box: the level for all video (`level`, 0 to 100) as a fader in `field`, with
/// its numbers at the right. While the video's sound is off (`muted`) its lit part is dim, and
/// it still moves. The level it was moved to.
pub(crate) fn video_volume(ui: &egui::Ui, level: u8, muted: bool, field: Rect) -> Option<u8> {
    let volume = level.min(100);
    let numbers = spaced(ui, "100%", fixed(11.0), TEXT, 0.0).size().x.max(34.0);
    let bar = Rect::from_min_max(pos2(field.min.x + 4.0, field.min.y), pos2(field.max.x - numbers - 10.0, field.max.y));
    // (One id wherever it is drawn: the box may begin to scroll while it is held.)
    let interact = ui
        .interact(bar, egui::Id::unique("video volume"), Sense::click_and_drag())
        .hint(t("settings.sound.video_level.hint", "How loud every video plays: one level for them all"));
    let was = f32::from(volume) / 100.0;
    let shown = kit::fader_pointer(ui, &interact, video_fader_cap(bar, was))
        .map_or(was, |x| kit::fader_fraction(bar, x, kit::FADER_CAP));
    paint_video_fader(ui, bar, shown, (0.0, 1.0), if muted { FADER_LIT_OFF } else { FADER_LIT });
    let now = (shown * 100.0).round() as u8;
    ui.painter().text(field.right_center(), Align2::RIGHT_CENTER, format!("{now}%"), fixed(11.0), TEXT_DIM);
    (now != volume).then_some(now)
}

/// The room between the keys of AT THE END and either side of their words, and JUMP's.
const VIDEO_END_KEYS: (f32, f32) = (5.0, 9.0);
const VIDEO_JUMP_KEYS: (f32, f32) = (6.0, 4.0);
/// The room between the parts of the points' row.
const VIDEO_POINT_GAP: f32 = 6.0;
/// How large a point's time is set in a narrow box.
const VIDEO_POINT_TIME: f32 = 11.0;

/// The room between a row's keys and either side of their words (`usual`): in the narrow form, the
/// least that leaves the words clear, so that the keys are as wide as each other.
fn video_keys_apart((gap, padding): (f32, f32), narrow: bool) -> (f32, f32) {
    (gap, if narrow { VIDEO_KEY_CLEAR } else { padding })
}

/// The font of a point's caption: STARTS AT or ENDS AT.
fn video_point_font() -> FontId {
    fixed_semibold(8.5)
}

/// The box's row for the video's points, as the design has it: STARTS AT over its time, START HERE,
/// ENDS AT over its time, END HERE (`points`: each caption and time; `keys`: each key's words, its
/// hint and whether it can be used). The two keys share the room the rest leaves. In the narrow forms
/// each has half the row: its caption and time over its key, on one line or on two.
fn video_points(
    ui: &egui::Ui,
    row: Rect,
    id: egui::Id,
    form: VideoBoxForm,
    points: [(&str, String, &str); 2],
    keys: [(&str, &str, bool); 2],
) -> Option<crate::home::VideoRequest> {
    use crate::home::VideoRequest;
    const GAP: f32 = VIDEO_POINT_GAP;
    let half = (row.width() - GAP) / 2.0;
    let narrow = form != VideoBoxForm::Design;
    // The caption and its time on one line; else the time under it.
    let one_line = form == VideoBoxForm::Narrow;
    let parts = points.map(|(caption, time, about)| {
        let time = spaced(ui, &time, fixed(if narrow { VIDEO_POINT_TIME } else { 13.0 }), TEXT_DIM, 0.0);
        let caption = spaced(ui, &caption.to_uppercase(), video_point_font(), TEXT_FAINT, 0.6);
        (caption, time, about)
    });
    // Where each point's caption and time are, and its key.
    let places: [(Rect, Rect); 2] = if narrow {
        let time_line = if one_line { 0.0 } else { VIDEO_TIME_LINE };
        [row.min.x, row.max.x - half].map(|x| {
            let part = Rect::from_min_size(pos2(x, row.min.y), vec2(half, row.height()));
            let key = Rect::from_min_size(pos2(x, row.min.y + VIDEO_CAPTION_OVER + time_line), vec2(half, 26.0));
            (part.with_max_y(row.min.y + VIDEO_CAPTION_ROW + time_line), key)
        })
    } else {
        let wide = [0, 1].map(|at| parts[at].0.size().x.max(parts[at].1.size().x));
        let least = keys.map(|(words, ..)| video_key_words(ui, words, TEXT).size().x + 18.0);
        // Between: 6 after each time, 12 before the second.
        let widths = flex_widths(row.width() - wide[0] - wide[1] - 4.0 * GAP, 0.0, &[1.0, 1.0], &least);
        let second = row.min.x + wide[0] + widths[0] + 3.0 * GAP;
        [(row.min.x, 0), (second, 1)].map(|(x, at)| {
            let part = Rect::from_min_size(pos2(x, row.min.y), vec2(wide[at], row.height()));
            (part, Rect::from_min_size(pos2(part.max.x + GAP, row.min.y), vec2(widths[at], 26.0)))
        })
    };
    let mut asked = None;
    for ((((caption, time, about), (part, key)), (words, hint, can_set)), set) in
        parts.into_iter().zip(places).zip(keys).zip([VideoRequest::MarkStart, VideoRequest::MarkEnd])
    {
        let middle = part.center().y;
        if one_line {
            let after = pos2(part.min.x + caption.size().x + GAP, middle - time.size().y / 2.0);
            ui.painter().galley(pos2(part.min.x, middle - caption.size().y / 2.0), caption, TEXT_FAINT);
            ui.painter().galley(after, time, TEXT_DIM);
        } else {
            let top = middle - (caption.size().y + time.size().y) / 2.0;
            let under = pos2(part.min.x, top + caption.size().y);
            ui.painter().galley(pos2(part.min.x, top), caption, TEXT_FAINT);
            ui.painter().galley(under, time, TEXT_DIM);
        }
        ui.interact(part, id.with(("point", about)), Sense::hover()).status(about);
        if clicked_by_pointer(&video_key(ui, key, id.with(words), words, false, can_set).hint(hint)) {
            asked = Some(set);
        }
    }
    asked
}

/// Where the cap of a fader of the video's in `bar` stands for `fraction`.
fn video_fader_cap(bar: Rect, fraction: f32) -> Rect {
    Rect::from_center_size(
        pos2(kit::fader_x(bar, fraction, kit::FADER_CAP), bar.center().y),
        vec2(kit::FADER_CAP, 18.0),
    )
}

/// What of the convex `outline` is on the side of a line where `side` is 0 or more.
fn clip_outline(outline: &[egui::Pos2], side: impl Fn(egui::Pos2) -> f32) -> Vec<egui::Pos2> {
    let mut kept = Vec::with_capacity(outline.len() + 2);
    for (at, &point) in outline.iter().enumerate() {
        let next = outline[(at + 1) % outline.len()];
        let (here, there) = (side(point), side(next));
        if here >= 0.0 {
            kept.push(point);
        }
        if (here > 0.0 && there < 0.0) || (here < 0.0 && there > 0.0) {
            kept.push(point + (next - point) * (here / (here - there)));
        }
    }
    distinct(kept)
}

/// `outline` without a point that is where the one before it is (the last against the first
/// too): a side of no length has no direction to draw its soft edge along.
fn distinct(mut outline: Vec<egui::Pos2>) -> Vec<egui::Pos2> {
    outline.dedup_by(|this, before| this.distance(*before) < 0.01);
    while outline.len() > 1 && outline[0].distance(outline[outline.len() - 1]) < 0.01 {
        outline.pop();
    }
    outline
}

/// A fader of the video's, as the design draws them: a groove 6 deep in a ring, lit (`lit`)
/// from its start to `fraction`, hatched outside `points` (where the video starts and ends, as
/// parts of the whole), shaded inside as if cut in, and its cap.
fn paint_video_fader(ui: &egui::Ui, bar: Rect, fraction: f32, (from, to): (f32, f32), lit: Color32) {
    // The stripes run up to the right, 3 across and 3 apart, counted from the groove's top left.
    const STRIPE: f32 = 3.0 * std::f32::consts::SQRT_2;
    let painter = ui.painter();
    // On whole pixels, as a browser draws a range's groove.
    let groove = egui::emath::GuiRounding::round_to_pixels(
        Rect::from_center_size(bar.center(), vec2(bar.width(), 6.0)),
        painter.pixels_per_point(),
    );
    // The groove's shape, filled in `colour` as far as `part` of it shows.
    let fill = |part: Rect, colour: Color32| {
        let part = part.intersect(groove);
        if part.width() > 0.0 && part.height() > 0.0 {
            painter.with_clip_rect(part.intersect(painter.clip_rect())).rect_filled(groove, 3.0, colour);
        }
    };
    painter.rect_filled(groove.expand(1.0), 4.0, Color32::from_rgb(0x3a, 0x3a, 0x3a));
    fill(groove, Color32::from_rgb(0x2e, 0x2e, 0x2e));
    let along = |fraction: f32| groove.min.x + groove.width() * fraction.clamp(0.0, 1.0);
    let outline = crate::home::settings::parts::rounded_outline(groove, 3.0);
    let first = groove.min.x + groove.min.y;
    for (hatch, inside) in [
        (groove.with_max_x(along(from)), clip_outline(&outline, |at| along(from) - at.x)),
        (groove.with_min_x(along(to)), clip_outline(&outline, |at| at.x - along(to))),
    ] {
        if hatch.width() <= 0.0 {
            continue;
        }
        fill(hatch, Color32::from_rgb(0x1a, 0x0e, 0x0b));
        // The stripes' soft edges kept inside the hatched part too.
        let striped = painter.with_clip_rect(hatch.intersect(painter.clip_rect()));
        let (low, high) = (hatch.min.x + hatch.min.y, hatch.max.x + hatch.max.y);
        let mut start = first + ((low - first) / (2.0 * STRIPE)).floor() * 2.0 * STRIPE;
        while start < high {
            let stripe =
                clip_outline(&clip_outline(&inside, |at| at.x + at.y - start), |at| start + STRIPE - at.x - at.y);
            // A sliver too thin to see is left out: its soft edges would cross.
            let twice_area: f32 = (0..stripe.len())
                .map(|at| {
                    let (this, next) = (stripe[at], stripe[(at + 1) % stripe.len()]);
                    this.x * next.y - next.x * this.y
                })
                .sum();
            if stripe.len() >= 3 && twice_area.abs() > 1.0 {
                striped.add(egui::Shape::convex_polygon(stripe, Color32::from_rgb(0x5a, 0x2a, 0x1c), Stroke::NONE));
            }
            start += 2.0 * STRIPE;
        }
    }
    fill(groove.with_max_x(along(fraction)), lit);
    // Cut in: the design's `inset 0 1px 2px rgba(0,0,0,.8)`.
    kit::groove_shade(painter, groove, 3.0, Color32::from_black_alpha(204));
    kit::fader_cap(painter, video_fader_cap(bar, fraction), &kit::FaderCap::VIDEO);
}

/// The place in the video, as the design's groove (a range): from the moment it is pressed its
/// cap is where the pointer is (pressed on the cap itself, from when the pointer first moves),
/// and follows the pointer until it is let go, drawn from the pointer and not from where the
/// player last said it was; the video goes there as the pointer moves (where the player can
/// follow a scrub) and where it is let go. After that the cap is where the player is. The wheel
/// does nothing here, as on a range. Returns the place shown, and what was asked.
fn video_bar(ui: &mut egui::Ui, video: &crate::home::VideoLive, bar: Rect) -> (f64, Option<crate::home::VideoRequest>) {
    use crate::home::VideoRequest;
    let length = video.duration.filter(|length| *length > 0.0);
    let id = ui.scope_id().with("video bar");
    let response = ui
        .interact(bar, id, Sense::click_and_drag())
        .hint(t("videocontrols.bar.hint", "Move to another place in the video"));
    let seconds_at = |x: f32, length: f64| video.clamp(f64::from(kit::fader_fraction(bar, x, kit::FADER_CAP)) * length);
    let (start, end) = video.bounds();
    let fraction = |seconds: f64| length.map_or(0.0, |length| (seconds / length) as f32);
    let player = video.clamp(video.position);
    // Where it is held, and in which frame, kept from frame to frame: let go of with no click or
    // drag said for it (held still for long, with nothing drawn in between), it still goes
    // there. Only when it is let go in the frame after one it was drawn held in, though: with
    // the row gone meanwhile (the video taken off or ended, Identify on) the press is over, and
    // the next video shown here must not be sent to the old one's place, even when some other
    // press happens to be let go in its first frame.
    let held_id = id.with("held at");
    let frame = ui.ctx().cumulative_frame_nr();
    let held: Option<(f64, u64)> = ui.data(|data| data.get_temp(held_id));
    let let_go = ui.input(|input| input.pointer.any_released());
    let pressed = response.is_pointer_button_down_on();
    // Some from the press to the frame it is let go in (a click or the end of a drag).
    let pointed = length
        .zip(kit::fader_pointer(ui, &response, video_fader_cap(bar, fraction(player))))
        .map(|(length, x)| seconds_at(x, length));
    let asked = match pointed {
        Some(to) if pressed => (held.map(|(at, _)| at) != Some(to)).then_some(VideoRequest::Scrub(to)),
        Some(to) => Some(VideoRequest::Seek(to)),
        None => held.filter(|(_, drawn)| let_go && drawn + 1 == frame).map(|(at, _)| VideoRequest::Seek(at)),
    };
    ui.data_mut(|data| match pointed.filter(|_| pressed) {
        Some(to) => {
            data.insert_temp(held_id, (to, frame));
        }
        None => data.remove::<(f64, u64)>(held_id),
    });
    let shown = pointed.unwrap_or(player);
    paint_video_fader(ui, bar, fraction(shown), (fraction(start), end.map_or(1.0, fraction)), FADER_LIT);
    // The pointer stays an arrow over it, as over the design's range.
    if let Some(length) = length
        && let Some(hover) = response.hover_pos().filter(|_| !pressed)
    {
        let tip = video_clock(seconds_at(hover.x, length) - start);
        let at = pos2(hover.x.clamp(bar.min.x + 16.0, bar.max.x - 16.0), bar.min.y - 9.0);
        let galley = ui.painter().layout_no_wrap(tip, FontId::proportional(11.0), TEXT);
        let pill = Rect::from_center_size(at, galley.size() + vec2(10.0, 4.0));
        ui.painter().rect_filled(pill, 4.0, Color32::from_black_alpha(200));
        ui.painter().galley(pill.min + vec2(5.0, 2.0), galley, TEXT);
    }
    (shown, asked)
}

/// How tall the open media strip is: its top margin, its head, the room under that, a picture
/// with the room round it for its ring, its name, and the room under them.
/// A media tile's picture: 16 by 9.
pub const MEDIA_PICTURE: egui::Vec2 = vec2(128.0, 72.0);
/// A media tile: its picture, with its name under it.
pub const MEDIA_TILE: egui::Vec2 = vec2(MEDIA_PICTURE.x, MEDIA_PICTURE.y + 22.2);
/// How far apart tiles are in a row, and from one row's top to the next row's.
const MEDIA_TILE_APART: f32 = 10.0;
pub const MEDIA_ROW: f32 = 104.0;
/// How near the section's top or bottom edge a dragged tile is held for its rows to scroll.
pub const MEDIA_SCROLL_EDGE: f32 = 14.0;
/// The fewest and the most whole rows the media section shows (with half of the next).
pub const MEDIA_ROWS: std::ops::RangeInclusive<u8> = 1..=3;

/// How tall the part of the media section its tiles are in is, showing `rows` whole rows and
/// some of the next, which says there is more: a row and a half is 148.
pub fn media_bin_height(rows: u8) -> f32 {
    f32::from(rows.clamp(*MEDIA_ROWS.start(), *MEDIA_ROWS.end())) * MEDIA_ROW + 44.0
}

/// The room the line over the tiles takes that says where a media playlist's clicks go: out of
/// what shows of the row after the last whole one, so the section is as tall with it.
const MEDIA_SAYS: f32 = 18.0;

/// The room over the media section's row of keys, under its tiles, and at its sides (the
/// tiles keep 3 more inside that for their rings, so they and the keys start 20 from the edge,
/// and 14 is under the tiles' own room).
const MEDIA_ABOVE: f32 = 11.0;
const MEDIA_UNDER: f32 = 11.0;
const MEDIA_SIDE: f32 = 17.0;

/// How tall the media section is: its row of keys, then its tiles.
fn media_strip_height(rows: u8) -> f32 {
    MEDIA_ABOVE + crate::media_row::ROW + 6.0 + media_bin_height(rows) + MEDIA_UNDER
}

/// How tall the media section is while it is hidden: its row of keys alone, with the room
/// the design leaves under it.
pub const MEDIA_FOLDED: f32 = MEDIA_ABOVE + crate::media_row::ROW + 9.0 + 14.0;

/// The least room the slides keep over the media section, about two rows of them: the section
/// never shows more rows than leave it.
pub const MEDIA_SLIDES_KEEP: f32 = 224.0;

/// The most whole rows the media section can show in a middle column `column` high and leave
/// the slides their room: three and a half where there is room, down to a row and a half, which
/// it always has.
pub fn media_rows_that_fit(column: f32) -> u8 {
    MEDIA_ROWS
        .rev()
        .find(|rows| column - media_strip_height(*rows) - GAP >= MEDIA_SLIDES_KEEP)
        .unwrap_or(*MEDIA_ROWS.start())
}

/// How many tiles go in a row `width` wide (never none), each its own size, with the room
/// round the row that keeps a ring from being cut off.
pub fn media_columns(width: f32) -> usize {
    (((width - 6.0 + MEDIA_TILE_APART) / (MEDIA_TILE.x + MEDIA_TILE_APART)).floor() as usize).max(1)
}

/// How many whole rows the media section shows once its top edge, at `rows` when the drag
/// began, has been dragged `up` (down: less than nothing): a whole row for each row's height.
pub fn media_rows_dragged(rows: u8, up: f32) -> u8 {
    let now = i32::from(rows) + (up / MEDIA_ROW).round() as i32;
    now.clamp(i32::from(*MEDIA_ROWS.start()), i32::from(*MEDIA_ROWS.end())) as u8
}

/// The ring round media items picked out to change several at once.
const PICKED: Color32 = Color32::from_rgb(0x6a, 0xa5, 0xff);

/// A video's length on its picture (`picture`, a tile in the media strip or a playlist), in the
/// lower right corner: small fixed-width figures, white on a dark plate, so the picture keeps its
/// room and the width doesn't jump as the figures change. A picture has none.
pub fn length_chip(painter: &egui::Painter, picture: Rect, seconds: f64) {
    corner_chip(painter, picture, crate::media::length_words(seconds), false);
}

/// A few words on a media tile's picture, as a video's length is: small fixed-width figures,
/// white on a dark plate, in the lower right corner, or (`left`) the lower left one (the upper
/// corners are the menu's button's and, while the numbers show, the number's).
fn corner_chip(painter: &egui::Painter, picture: Rect, words: String, left: bool) -> Rect {
    let galley = painter.layout_no_wrap(words, fixed(9.0), Color32::WHITE);
    let size = galley.size() + vec2(10.0, 4.0);
    let min = if left {
        pos2(picture.min.x + 6.0, picture.max.y - 6.0 - size.y)
    } else {
        picture.max - vec2(6.0, 6.0) - size
    };
    let chip = Rect::from_min_size(min, size);
    painter.rect_filled(chip, 3.0, Color32::from_black_alpha(178));
    painter.galley(chip.min + vec2(5.0, 2.0), galley, Color32::WHITE);
    chip
}

/// What a media playlist's own view says on a tile of what the playlist keeps of it: one
/// switched off is dimmed and says OFF (it is passed over when the playlist plays, and stays
/// where it is, so nobody wonders where it went), and a picture with a time of its own says
/// it where a video says its length (a video with a time of its own says both there:
/// [`video_chip`]). While the playlist plays (`playing`), every picture that
/// is on says the time it gets, the playlist's too.
/// The tag of the picture that is the Backdrop, on its tile's picture at the bottom left (the
/// place across from a video's length): BACKDROP in black small capitals on a white plate.
/// `raised` stands it over a media playlist's OFF tag, which has that corner. Under the
/// pointer it says what a backdrop is.
fn backdrop_tag(ui: &egui::Ui, picture: Rect, item: sp_model::Uuid, raised: bool) {
    let words = t("mediarow.backdrop.tag", "Backdrop").to_uppercase();
    let galley = spaced(ui, &words, fixed_bold(9.0), Color32::BLACK, 0.55);
    let size = galley.size() + vec2(10.0, 4.0);
    let up = if raised { size.y + 4.0 } else { 0.0 };
    let plate = Rect::from_min_size(pos2(picture.min.x + 6.0, picture.max.y - 6.0 - size.y - up), size);
    ui.painter().rect_filled(plate, 4.0, TEXT);
    ui.painter().galley(plate.min + vec2(5.0, 2.0), galley, Color32::BLACK);
    ui.interact(plate, ui.scope_id().with(("backdrop tag", item)), Sense::hover())
        .hint(t("quickhelp.backdrop.tag", "The screens show this picture where they would be black."));
}

/// The words in the middle of a tile that has no picture, on more lines than one if they need them.
fn tile_words(ui: &egui::Ui, image: Rect, words: &str, color: Color32) {
    let font = FontId::proportional(12.0);
    let mut job = egui::text::LayoutJob::simple(words.to_owned(), font, color, image.width() - 16.0);
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    let at = pos2(image.center().x, image.center().y + 7.0 - galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
}

/// What is wrong on this computer with a video that plays (it may stutter, or has no sound here),
/// at the left of its tile's picture over the plates in the lower corners, in the amber of what
/// needs a look. Under the pointer it says it in full.
fn check_tag(ui: &egui::Ui, picture: Rect, item: &sp_model::MediaItem, marks: &crate::media_check::Marks) {
    let galley = spaced_within(ui, marks.word(), fixed_semibold(10.0), CARE, 0.0, picture.width() - 22.0);
    let size = galley.size() + vec2(10.0, 4.0);
    let plate = Rect::from_min_size(pos2(picture.min.x + 6.0, picture.max.y - 26.0 - size.y), size);
    ui.painter().rect_filled(plate, 4.0, Color32::from_black_alpha(199));
    ui.painter().galley(plate.min + vec2(5.0, 2.0), galley, CARE);
    ui.interact(plate, ui.scope_id().with(("check tag", item.id)), Sense::hover()).hint(marks.said(&item.name));
}

/// That a tile's file is being copied into the library, or waits to be, at the top left of its picture, across
/// from its ⋯, on more lines than one if it needs them. Under the pointer it says what that means for its drive.
fn copy_tag(ui: &egui::Ui, picture: Rect, item: sp_model::Uuid, words: &str, hint: &'static str) {
    let room = picture.width() - 22.0 - MORE_BUTTON - 5.0;
    let galley = ui.painter().layout(words.to_owned(), fixed_semibold(10.0), Color32::WHITE, room);
    let plate = Rect::from_min_size(picture.min + vec2(6.0, 6.0), galley.size() + vec2(10.0, 4.0));
    ui.painter().rect_filled(plate, 4.0, Color32::from_black_alpha(199));
    ui.painter().galley(plate.min + vec2(5.0, 2.0), galley, Color32::WHITE);
    ui.interact(plate, ui.scope_id().with(("copy tag", item)), Sense::hover()).hint(hint);
}

fn playlist_marks(
    painter: &egui::Painter,
    picture: Rect,
    playlist: &crate::media::Playlist,
    item: &sp_model::MediaItem,
    playing: bool,
    counting_down: bool,
) {
    let off = playlist.is_off(&item.path);
    if off {
        painter.rect_filled(picture, RADIUS, PANEL.gamma_multiply(0.65));
    }
    // A video's corner has its length: one with a time of its own says the time before it
    // (`video_chip`), so the tile has one plate there.
    let video = crate::media::is_video(&item.path);
    let shown = playing && !off && !video;
    let time = playlist.own_seconds(&item.path).or_else(|| shown.then(|| playlist.picture_seconds(&item.path)));
    if let Some(seconds) = time.filter(|_| !video && !counting_down) {
        corner_chip(painter, picture, seconds_chip(seconds), false);
    }
    if off {
        corner_chip(painter, picture, t("slides.tag.off", "Off").to_uppercase(), true);
    }
}

/// What a video's tile says in its corner: its length ("1:12"), or nothing until that is known;
/// in a media playlist's own view where it has a time of its own (`own`), that time first and
/// then its length ("30 s · 1:12"), since the playlist goes on at whichever comes first.
fn video_chip(length: Option<f64>, own: Option<u32>) -> Option<String> {
    let length = length.map(crate::media::length_words);
    match (own.map(seconds_chip), length) {
        (Some(own), Some(length)) => Some(format!("{own} \u{b7} {length}")),
        (own, length) => own.or(length),
    }
}

/// A picture's time in a media playlist, as its tile says it: "5 s".
fn seconds_chip(seconds: u32) -> String {
    tf("media.seconds_chip", "{n} s", &[("n", &seconds.to_string())])
}

/// Puts a picture or video of the media bin on screen, as a click on it does (in the media strip
/// or a playlist): on the Announcements layer when it belongs to the announcements (see
/// `announcements::for_media`), otherwise behind the words.
pub fn show_media_item(show: &Show, state: &mut HomeState, index: usize, commands: &mut Vec<Command>) {
    let announced = show.media().get(index).and_then(|item| crate::announcements::for_media(state, item));
    show_media_or_announce(show, state, index, announced, commands);
}

/// The same for one clicked in the media strip, which goes by the media playlist shown there too
/// (see `announcements::in_the_strip`).
fn show_from_strip(show: &Show, state: &mut HomeState, index: usize, commands: &mut Vec<Command>) {
    let announced = show.media().get(index).and_then(|item| crate::announcements::in_the_strip(state, item));
    show_media_or_announce(show, state, index, announced, commands);
}

/// Shows an item of the media bin behind the words, or plays it on the Announcements layer as
/// `announced` says.
fn show_media_or_announce(
    show: &Show,
    state: &mut HomeState,
    index: usize,
    announced: Option<(crate::announcements::Announce, Option<sp_model::Uuid>)>,
    commands: &mut Vec<Command>,
) {
    let Some(item) = show.media().get(index) else { return };
    // A video input with no input chosen has nothing to show: the click opens the window that
    // chooses one.
    if item.ndi.is_some() && item.ndi_source().is_none() {
        state.choosing_input = Some(crate::video_inputs::Choosing { item: Some(item.id) });
        return;
    }
    // One that can't be shown goes nowhere (the media layer or the announcements): a cue says why,
    // and the screens stay as they are.
    let refused = if announced.is_some() { state.announcement_refusal(item) } else { state.media_refusal(item) };
    if let Some(why) = refused {
        // AirPlay switched off with its tile left: a click switches it on again.
        let off = state.ndi.airplay.as_ref().is_some_and(|airplay| !airplay.on);
        if off && item.ndi_source().is_some_and(crate::ndi_in::is_airplay) {
            state.mirror.request = Some(crate::mirror::Request::Switch(true));
        } else {
            state.asked_for_refused(item);
            state.notices.refuse(why);
        }
        return;
    }
    if item.ndi_source().is_some_and(crate::ndi_in::is_device) {
        state.camera.asked_for();
    }
    match announced {
        Some(click) => state.announcement_click = Some(click),
        None => commands.push(Command::ShowMedia(index)),
    }
}

/// Plays a media playlist, as a click on it in a playlist does: round on the Announcements layer
/// when it belongs to the announcements, otherwise on the media layer.
pub fn play_media_playlist(state: &mut HomeState, id: sp_model::Uuid) {
    match crate::announcements::for_media_playlist(state, id) {
        Some(click) => state.announcement_click = Some(click),
        None => state.media_request = Some(crate::home::MediaRequest::PlayPlaylist(Some(id))),
    }
}

/// The media section, the foot of the middle column: its one row of keys (`media_row`), then
/// the pictures, videos and inputs with their names, and after the last the Add tile. The one
/// showing is ringed in orange. Hidden, it is its row of keys alone.
pub fn media_strip(
    ui: &mut egui::Ui,
    show: &Show,
    state: &mut HomeState,
    thumb: &mut dyn FnMut(ThumbOf) -> Option<(TextureId, bool)>,
    commands: &mut Vec<Command>,
) {
    // Hidden (with its key, or from the View menu), it is the row alone; opened by itself
    // while a file is being dropped.
    let folded = state.media_hidden && !crate::file_drop::media_coming(state);
    let empty = show.media().is_empty();
    state.ndi_media_discovery |= !folded && show.media().iter().any(|item| item.ndi.is_some());
    // As many rows as were chosen, but never more than leave the slides their room in this
    // window: a choice the window can't afford is shown as what fits, and comes back in a taller
    // window.
    let column = ui.available_height();
    state.media_rows_fit = media_rows_that_fit(column);
    let rows = state.media_rows.min(state.media_rows_fit);
    let height = if folded { MEDIA_FOLDED } else { media_strip_height(rows) } + GAP;
    let side = MEDIA_SIDE as i8;
    let margin = egui::Margin { left: side, right: side, top: MEDIA_ABOVE as i8, bottom: MEDIA_UNDER as i8 };
    // The foot of the middle column: its lower corners are the column's.
    let corner = RADIUS_PANEL as u8;
    let frame = Frame::new()
        .fill(SHELF)
        .corner_radius(CornerRadius { nw: 0, ne: 0, sw: corner, se: corner })
        .inner_margin(margin)
        .outer_margin(column_margin(Column::Middle));
    let panel =
        egui::Panel::bottom("media bin").resizable(false).show_separator_line(false).exact_size(height).frame(frame);
    panel.show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let inner = ui.max_rect();
        let area = Rect::from_min_max(
            inner.min - vec2(MEDIA_SIDE, MEDIA_ABOVE),
            inner.max + vec2(MEDIA_SIDE, MEDIA_UNDER),
        );
        if crate::file_drop::media_coming(state) {
            crate::file_drop::offer(
                ui,
                state,
                crate::file_drop::Place::onto(area, crate::file_drop::DropTarget::MediaStrip),
            );
        }
        if !folded {
            media_grip(ui, state, area);
        }
        // The row of keys, which starts where the tiles do: they keep 3 for their rings.
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), crate::media_row::ROW), Sense::hover());
        crate::media_row::row(ui, show, state, head.shrink2(vec2(3.0, 0.0)), folded);
        if folded {
            return;
        }
        ui.add_space(6.0);
        let add_hint = t("media.empty", "Click or drag pictures and videos here to add them");
        // Nothing in it yet: a big place to click, or to drop files on, and beside it a smaller
        // one that adds the sample backgrounds.
        if empty && !crate::file_drop::media_coming(state) {
            empty_media_place(ui, show, state, add_hint);
        }
        if !empty {
            // A media playlist whose clicks go over the words says so, always, above its tiles.
            let announces = state
                .media_playlist_shown
                .is_some_and(|id| state.media_playlists.iter().any(|playlist| playlist.id == id && playlist.announce));
            if announces {
                let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), MEDIA_SAYS), Sense::hover());
                // A camera or another video input in it can't play there, so the line says where it goes.
                let inputs = state.media_playlist_shown.is_some_and(|id| {
                    let list = state.media_playlists.iter().find(|playlist| playlist.id == id);
                    list.is_some_and(|list| show.media().iter().any(|item| item.ndi.is_some() && list.has(&item.path)))
                });
                let words = match inputs {
                    true => t(
                        "mediarow.clicks_announce.line_inputs",
                        "Clicks here play on Announcements; video inputs go behind the words",
                    ),
                    false => t("mediarow.clicks_announce.line", "Clicks here play on the Announcements layer"),
                };
                let words = spaced_within(ui, words, fixed_semibold(12.0), TEXT, 0.0, line.width() - 6.0);
                ui.painter().galley(line.min + vec2(3.0, 0.0), words, TEXT);
            }
            let image_size = MEDIA_PICTURE;
            // The strip the items sit in: a drag that starts between them draws a box, and
            // picks out every item it touches, as in the Finder; a click there picks nothing.
            let bin = ui.available_rect_before_wrap();
            let (pointer, mods, down) =
                ui.input(|input| (input.pointer.interact_pos(), input.modifiers, input.pointer.primary_down()));
            let background =
                ui.interact(bin, ui.scope_id().with("media background"), Sense::click_and_drag()).no_hint();
            if background.clicked() {
                state.picked_media.clear();
                state.picking = crate::home::Picking::Media;
            }
            if background.drag_started()
                && let Some(start) = pointer
            {
                if !mods.command && !mods.shift {
                    state.picked_media.clear();
                }
                state.picking = crate::home::Picking::Media;
                state.sweep = Some(crate::home::Sweep {
                    list: crate::home::Picking::Media,
                    from: None,
                    start,
                    keeps: false,
                    carried: false,
                });
            }
            // A media playlist shows only its own files, in the order it plays them. All Media
            // and a playlist put together by hand (not following a folder) are reordered by
            // dragging their tiles.
            let shown = state
                .media_playlist_shown
                .and_then(|id| state.media_playlists.iter().find(|playlist| playlist.id == id))
                .cloned();
            let order: Vec<usize> = match &shown {
                Some(playlist) => crate::media::playlist_places(&playlist.files, show.media()),
                None => (0..show.media().len()).collect(),
            };
            let reorders = shown.as_ref().is_none_or(crate::media::Playlist::arranged_by_hand);
            // While the playlist shown plays (on either layer), every picture's tile says its time.
            let playing = shown.as_ref().is_some_and(|playlist| {
                state.media_playing == Some(playlist.id) || crate::announcements::plays_playlist(state, playlist.id)
            });
            let countdown_wake = state.media_countdown_wake.take();
            state.picked_media.retain(|at| order.contains(at));
            // Tiles keep their size and wrap into rows from the left (the right edge is ragged:
            // none is stretched). The section shows whole rows and some of the next, and scrolls
            // up and down by the wheel or a swipe; the window has no scroll bars.
            let scroll = egui::scroll_area::ScrollSource::MOUSE_WHEEL | egui::scroll_area::ScrollSource::SCROLL_BAR;
            egui::ScrollArea::vertical().id_salt("media rows").scroll_source(scroll).auto_shrink([false, false]).show(
                ui,
                |ui| {
                    let mut placed: Vec<(usize, Rect)> = Vec::new();
                    let columns = media_columns(ui.available_width());
                    // The two Add tiles have the places after the last tile.
                    let rows = (order.len() + 2).div_ceil(columns);
                    // Room round the rows, so the ring of an item on screen or picked out is
                    // not cut off at the edges.
                    let tall = 6.0 + rows as f32 * MEDIA_ROW - (MEDIA_ROW - MEDIA_TILE.y);
                    let (whole, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
                    let tile_rect = |place: usize| {
                        let at = vec2(
                            3.0 + (place % columns) as f32 * (MEDIA_TILE.x + MEDIA_TILE_APART),
                            3.0 + (place / columns) as f32 * MEDIA_ROW,
                        );
                        Rect::from_min_size(whole.min + at, MEDIA_TILE)
                    };
                    {
                        let several = state.picked_media.len() > 1;
                        for (place, (index, item)) in order.iter().map(|at| (*at, &show.media()[*at])).enumerate() {
                            // A tile, its ⋯ and the menus they open go by the item, not by its
                            // place: a menu open while the bin is put in another order from
                            // elsewhere (the phone, `sp`, a folder followed) stays with its
                            // picture, and closes if the picture leaves the bin.
                            let rect = tile_rect(place);
                            let response = ui.interact(rect, media_tile_id(item.id), Sense::click_and_drag());
                            placed.push((index, rect));
                            // Its number, after Shift-modifier-M: the number shows it.
                            let numbers = &state.numbers;
                            if crate::keys::Numbers::picked(numbers, crate::keys::NumbersOf::Media, placed.len() - 1) {
                                show_from_strip(show, state, index, commands);
                            }
                            // A drag starting on an item moves it to another place in the strip
                            // (in a media playlist that follows a folder, whose order is the
                            // folder's, it picks out the items it passes over). Dragged out of
                            // the strip, it can go into a song or playlist.
                            if response.drag_started()
                                && let Some(start) = pointer
                            {
                                let keeps = several && state.picked_media.contains(&index);
                                if !keeps && !mods.command && !mods.shift {
                                    state.picked_media = vec![index];
                                    state.media_anchor = Some(index);
                                }
                                state.picking = crate::home::Picking::Media;
                                state.sweep = Some(crate::home::Sweep {
                                    list: crate::home::Picking::Media,
                                    from: Some(index),
                                    start,
                                    keeps,
                                    carried: false,
                                });
                            }
                            // A click shows it behind the words (or on the Announcements layer,
                            // when it is one of the announcements); with Command or Shift it is only
                            // picked out (to delete several at once).
                            if clicked_by_pointer(&response) {
                                state.picking = crate::home::Picking::Media;
                                crate::home::pick(
                                    &mut state.picked_media,
                                    &mut state.media_anchor,
                                    &order,
                                    index,
                                    mods,
                                );
                                if !mods.command && !mods.shift {
                                    show_from_strip(show, state, index, commands);
                                }
                            }
                            // A tile just added: the strip scrolls to it, once.
                            if state.media_scroll_to == Some(item.id) {
                                state.media_scroll_to = None;
                                ui.scroll_to_rect(rect.expand(6.0), None);
                            }
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let image = Rect::from_min_size(rect.min, image_size);
                            ui.painter().rect_filled(image, RADIUS, Color32::BLACK);
                            // One that can't be shown now (missing, or can't be read): what it is,
                            // in place of its picture, in amber so a file gone before a service
                            // stands out, and Locate… to find its file.
                            let unavailable = state.files.unavailable(&item.path);
                            // A video input's badge, and whether it has a picture (its lamp).
                            let badge = crate::video_inputs::badge(&state.ndi, item);
                            let dark = badge.as_ref().is_some_and(|(_, lit)| !lit);
                            if item.ndi.is_some() {
                                state.ndi_media_tiles.push(item.id);
                            }
                            let texture = if unavailable.is_none() && !dark { thumb(ThumbOf::Media(index)) } else { None };
                            let capture = item.ndi_source().filter(|source| crate::ndi_in::is_device(source));
                            match (unavailable, texture) {
                                // Its file is there and can't be played: the words have the
                                // tile, and Locate… is in its menu.
                                (Some(crate::media::Unavailable::Unreadable), _)
                                    if state.files.cant(&item.path).is_some() =>
                                {
                                    let words = state.files.marks(&item.path).map_or("", |marks| marks.word());
                                    tile_words(ui, image, words, CARE);
                                }
                                // Nothing to do but wait for it.
                                (Some(_), _) if state.files.unchecked(&item.path) => {
                                    tile_words(ui, image, crate::media_check::checking(), TEXT_DIM);
                                }
                                (Some(why @ crate::media::Unavailable::Copying), _) => {
                                    tile_words(ui, image, why.word(), TEXT_DIM);
                                }
                                (Some(why), _) => {
                                    // Beside the tile's "..." key, not under it.
                                    let room = image.width() - 6.0 - 34.0;
                                    let words = spaced_within(ui, why.word(), FontId::proportional(12.0), CARE, 0.0, room);
                                    let at = pos2(image.min.x + 6.0 + room / 2.0, image.min.y + 22.0) - words.size() / 2.0;
                                    ui.painter().galley(at, words, CARE);
                                    let key = Rect::from_center_size(
                                        pos2(image.center().x, image.max.y - 19.0),
                                        vec2(image.width() - 28.0, 24.0),
                                    );
                                    let id = ui.scope_id().with(("media locate", item.id));
                                    let locate = labelled_button(ui, key, id, t("media.locate", "Locate\u{2026}"), None, false)
                                        .hint(t(
                                            "quickhelp.media.locate",
                                            "Choose where this picture or video is now. The slides and playlists that show it go on showing it.",
                                        ));
                                    if locate.clicked() {
                                        state.media_request = Some(crate::home::MediaRequest::Locate(item.id));
                                    }
                                }
                                (None, Some((texture, _))) => {
                                    egui::Image::from_texture((texture, image_size))
                                        .corner_radius(RADIUS)
                                        .paint_at(ui, image);
                                }
                                (None, None) => {}
                            }
                            // With no picture it is dimmed, and its badge says why.
                            if let Some((words, lit)) = &badge
                                && (capture.is_none() || texture.is_some() || capture.and_then(|s| state.ndi.why(s)).is_some())
                            {
                                if !lit {
                                    ui.painter().rect_filled(image, RADIUS, Color32::from_gray(0x0c));
                                }
                                crate::video_inputs::paint_badge(ui.painter(), image, words, *lit);
                            }
                            // AirPlay with nobody showing a screen says how to.
                            if let Some(airplay) = state.ndi.airplay.as_ref().filter(|airplay| {
                                airplay.on && airplay.device.is_none() && item.ndi_source() == Some(&airplay.source)
                            }) {
                                crate::video_inputs::paint_how(ui, image, &airplay.how());
                            }
                            if let Some(source) = capture
                                && texture.is_none()
                            {
                                let name = spaced_within(
                                    ui, sp_model::ndi_short_name(source), fixed(12.0), TEXT_DIM, 0.0, image.width() - 12.0,
                                );
                                ui.painter().galley(image.center() - name.size() / 2.0, name, TEXT_DIM);
                            }
                            // A video says how long it is in its corner (and before that, in a
                            // media playlist's own view, the time it has of its own there); a
                            // countdown takes that corner while this item plays.
                            let countdown = state
                                .media_countdown
                                .filter(|_| {
                                    state.media_playing.is_some()
                                        && state.media_playing == state.media_playlist_shown
                                        && show.live_media() == Some(index)
                                })
                                .and_then(|countdown| countdown.reading(Instant::now()));
                            let own = shown.as_ref().and_then(|playlist| playlist.own_seconds(&item.path));
                            let own = own.filter(|_| crate::media::is_video(&item.path));
                            if countdown.is_none()
                                && let Some(words) = video_chip(state.media_lengths.get(&item.id).copied(), own)
                            {
                                let loops = crate::media_row::video_end(item) == sp_model::VideoEnd::Loop;
                                crate::media_row::video_badge(ui.painter(), image, &words, loops);
                            }
                            // In a media playlist's own view: one switched off in it is dimmed
                            // and says so, and a picture with a time of its own says it.
                            if let Some(playlist) = &shown {
                                playlist_marks(ui.painter(), image, playlist, item, playing, countdown.is_some());
                            }
                            // The picture that is the Backdrop says so.
                            if state.backdrop.as_ref().is_some_and(|backdrop| backdrop.is_item(item.id)) {
                                let off = shown.as_ref().is_some_and(|playlist| playlist.is_off(&item.path));
                                backdrop_tag(ui, image, item.id, off);
                            }
                            // A video that plays with something wrong on this computer says what.
                            if unavailable.is_none()
                                && let Some(marks) = state.files.marks(&item.path)
                            {
                                check_tag(ui, image, item, marks);
                            }
                            // One being copied into the library, or waiting to be, says so until it is.
                            if unavailable.is_none()
                                && let Some((words, hint)) = state.library_copies.on_tile(item.id)
                            {
                                copy_tag(ui, image, item.id, words, hint);
                            }
                            if let Some((seconds, due)) = countdown {
                                let words = crate::audio::clock(Duration::from_secs(seconds));
                                let chip = corner_chip(ui.painter(), image, words, false);
                                if ui.is_rect_visible(chip) {
                                    // A video clock can stall or move after a seek. Keep countdown
                                    // wakes at least a second apart even if its estimate changes.
                                    let now = Instant::now();
                                    let due = countdown_wake.filter(|(id, _)| *id == item.id).map_or(due, |(_, before)| {
                                        due.max(if now < before { before } else { before + Duration::from_secs(1) })
                                    });
                                    state.media_countdown_wake = Some((item.id, due));
                                    ui.ctx().request_repaint_after(due.saturating_duration_since(now));
                                }
                            }
                            let live =
                                show.live_media() == Some(index) || crate::announcements::shows_item(state, item.id);
                            let picked = state.picked_media.contains(&index);
                            // On screen, the orange ring alone says so, picked out or not.
                            if live {
                                ui.painter().rect_stroke(image, RADIUS, Stroke::new(3.0, TALLY), StrokeKind::Outside);
                            } else if picked {
                                ui.painter().rect_stroke(image, RADIUS, Stroke::new(3.0, PICKED), StrokeKind::Outside);
                            }
                            let label = Rect::from_min_max(pos2(rect.min.x, image.max.y + 6.0), rect.max);
                            let (font, ink) =
                                if live { (fixed_semibold(12.0), TALLY) } else { (fixed(12.0), TEXT_DIM) };
                            let name = tile_name(ui.ctx(), &item.name, show.media(), label.width(), font, ink);
                            let cut = name.text().ends_with('\u{2026}');
                            // While its name is typed (Rename…), the name is the field.
                            if !crate::video_inputs::rename_field(ui, state, item, label) {
                                ui.painter().with_clip_rect(label).galley(
                                    pos2(label.min.x, label.center().y - name.size().y / 2.0),
                                    name,
                                    ink,
                                );
                            }
                            // While its own time is typed (Show For, Another Time…), its corner is the field.
                            crate::media_row::time_field(ui, state, item, image);
                            // The "more" button, on the picture: what a right-click opens.
                            let near = ui.rect_contains_pointer(rect);
                            let place = Rect::from_min_size(
                                pos2(image.max.x - 5.0 - MORE_BUTTON, image.min.y + 5.0),
                                egui::Vec2::splat(MORE_BUTTON),
                            );
                            ui.painter().rect_filled(place, 6.0, Color32::from_black_alpha(178));
                            let more = more_button(ui, place, ui.scope_id().with(("media more", item.id)), near);
                            // Testing aid: SOFTPRESENTER_CAPTURE_MEDIA_ITEM_MENU=N opens the menu
                            // of the strip's Nth tile once, for a capture.
                            static ITEM_MENU_OPENED: std::sync::atomic::AtomicBool =
                                std::sync::atomic::AtomicBool::new(false);
                            let asked = crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_MEDIA_ITEM_MENU");
                            if asked.and_then(|n| n.parse::<usize>().ok()) == Some(placed.len())
                                && !ITEM_MENU_OPENED.swap(true, std::sync::atomic::Ordering::Relaxed)
                            {
                                egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&more));
                            }
                            // Its menu, under the design's three headings. Show, in it, is a
                            // click on the tile.
                            let mut asked = false;
                            let menu = |ui: &mut egui::Ui| crate::media_row::item_menu(ui, show, state, index, item);
                            asked |= kit::menu(&more, menu).unwrap_or(false);
                            let chosen = item.ndi.is_none() || item.ndi_source().is_some();
                            let hint = if !chosen {
                                t("inputs.tile.none_chosen", "No input chosen. Click to choose one.")
                            } else if item.ndi.is_some() {
                                t("inputs.tile.hint", "Show this video input on the media layer, behind the words.")
                            } else if announces {
                                t(
                                    "mediarow.clicks_announce.tile",
                                    "Play this playlist on the Announcements layer, over the slides, from this one",
                                )
                            } else {
                                t("quickhelp.media.tile", "Show this picture or video on the media layer, behind the words.")
                            };
                            let response = response.full_name_and_hint(hint, cut.then_some(item.name.as_str()));
                            // Why it can't be shown, always, on one that can't: an input with no
                            // picture says that it comes back by itself.
                            let why = if item.ndi.is_some() {
                                crate::video_inputs::dark_hint(&state.ndi, item).filter(|_| chosen).map(std::borrow::Cow::into_owned)
                            } else {
                                state.media_refusal(item)
                            };
                            let response = match why {
                                Some(why) => response.greyed(why),
                                None => response,
                            };
                            let menu = |ui: &mut egui::Ui| crate::media_row::item_menu(ui, show, state, index, item);
                            asked |= kit::context_menu(&response, menu).unwrap_or(false);
                            if asked {
                                show_from_strip(show, state, index, commands);
                            }
                        }
                    }
                    // The Add tile stands where the next tile would, in a media playlist's own
                    // view too (what is chosen goes into the playlist shown).
                    crate::media_row::add_tile(ui, state, tile_rect(order.len()), add_hint);
                    crate::video_inputs::add_tile(ui, state, tile_rect(order.len() + 1));
                    if crate::keys::Numbers::showing(&state.numbers, crate::keys::NumbersOf::Media) {
                        for (place, (_, rect)) in placed.iter().take(9).enumerate() {
                            crate::keys::number_badge(ui.painter(), *rect, place + 1);
                        }
                    }
                    state.media_tiles = placed.iter().map(|(_, rect)| *rect).collect();
                    sweep_media(ui, state, (&placed, show), bin, pointer, down, reorders);
                },
            );
        }
        if crate::file_drop::strip_lit(state) {
            let painter = ui.painter();
            painter.rect_filled(area, 0.0, TEXT.gamma_multiply(0.08));
            painter.rect_stroke(area.shrink(4.0), RADIUS, Stroke::new(2.0, TEXT), StrokeKind::Inside);
            painter.text(
                area.center(),
                Align2::CENTER_CENTER,
                t("media.drop", "Drop to add"),
                FontId::proportional(15.0),
                Color32::WHITE,
            );
        }
    });
}
/// The media section's top edge is a grip: a short bar shows while the pointer is on it, and
/// dragging it up or down gives the section a row more or a row fewer, a whole row at a time,
/// between a row and a half and three and a half, or as many as leave the slides their room in
/// this window. `area` is the section.
fn media_grip(ui: &egui::Ui, state: &mut HomeState, area: Rect) {
    let grip = Rect::from_min_max(pos2(area.min.x, area.min.y - 3.0), pos2(area.max.x, area.min.y + 6.0));
    let response = ui
        .interact(grip, ui.scope_id().with("media grip"), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeVertical)
        .hint(t("media.grip", "Drag to give the media more rows, or fewer"));
    let at = ui.input(|input| input.pointer.interact_pos());
    if response.drag_started()
        && let Some(at) = at
    {
        state.media_grip = Some((at.y, state.media_rows.min(state.media_rows_fit)));
    }
    if response.dragged()
        && let (Some((from, rows)), Some(at)) = (state.media_grip, at)
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        // (Rows the window can't afford aren't offered.)
        state.media_rows = media_rows_dragged(rows, from - at.y).min(state.media_rows_fit);
    }
    if response.drag_stopped() {
        state.media_grip = None;
    }
    state.media_grip_place = Some(grip);
    if response.hovered() || response.dragged() {
        let bar = Rect::from_center_size(pos2(grip.center().x, grip.min.y + 4.5), vec2(36.0, 3.0));
        ui.painter().rect_filled(bar, 2.0, BUTTON_HOVER);
    }
}

/// What a media strip tile's clicks, drags and right-click menu go by: the item itself, wherever
/// it is in the bin.
fn media_tile_id(item: sp_model::Uuid) -> egui::Id {
    egui::Id::unique(("media tile", item))
}

/// Which dashes go round `rect` with corners of `radius`: the outline's points (closed, the
/// corners' arcs among them), then how long a dash is and the gap after it. Near 7 and 5, made
/// a little longer or shorter so that a whole number of them goes round: the dashes follow the
/// corners, as far apart all the way round and where the outline closes.
fn dashed_outline(rect: Rect, radius: f32) -> (Vec<egui::Pos2>, f32, f32) {
    let (dash, gap) = (7.0, 5.0);
    let mut outline = crate::home::settings::parts::rounded_outline(rect, radius);
    outline.extend(outline.first().copied());
    let round: f32 = outline.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
    let dashes = (round / (dash + gap)).round().max(1.0);
    let fit = round / (dashes * (dash + gap));
    (outline, dash * fit, gap * fit)
}

/// A dashed outline round `rect`, its dashes following corners of `radius`.
fn dashed_rect(painter: &egui::Painter, rect: Rect, radius: f32, stroke: Stroke) {
    let (outline, dash, gap) = dashed_outline(rect, radius);
    painter.extend(egui::Shape::dashed_line(&outline, stroke, dash, gap));
}

/// Carries on a drag across the media bin (see `Sweep`): while the pointer is in the bin, a box
/// from where it started to the pointer picks out every item it touches, and the row scrolls
/// at its ends; once a drag that started on an item leaves the bin, the items picked with it
/// are carried in bin order. With `reorders` (All Media, or a media playlist put together by hand, is
/// shown), a drag that started on an item moves it instead, with the others picked out with it:
/// they go faint, an ink line shows where they would go, no tile moves meanwhile, and letting go
/// in the strip puts them there. What is on screen stays on screen.
fn sweep_media(
    ui: &mut egui::Ui,
    state: &mut HomeState,
    (placed, show): (&[(usize, Rect)], &Show),
    bin: Rect,
    pointer: Option<egui::Pos2>,
    down: bool,
    reorders: bool,
) {
    let Some(mut sweep) = state.sweep.filter(|sweep| sweep.list == crate::home::Picking::Media) else { return };
    let picked_with = |from| {
        let several = state.picked_media.contains(&from);
        let picked = |index: &usize| if several { state.picked_media.contains(index) } else { *index == from };
        placed.iter().map(|(index, _)| *index).filter(picked).collect::<Vec<usize>>()
    };
    let moving = sweep.from.filter(|_| reorders).map(&picked_with);
    let tiles: Vec<Rect> = placed.iter().map(|(_, rect)| *rect).collect();
    let moved = |at: egui::Pos2| !sweep.carried && bin.contains(at) && at.distance(sweep.start) >= 3.0;
    if !down {
        if let (Some(moving), Some(at)) = (moving, pointer)
            && moved(at)
        {
            let (slot, _) = drop_slot_in_rows(&tiles, at);
            move_in_strip(state, show, placed, &moving, slot);
        }
        state.sweep = None;
        return;
    }
    let Some(at) = pointer else { return };
    if sweep.carried {
        return;
    }
    if !bin.contains(at) {
        if let Some(from) = sweep.from {
            egui::DragAndDrop::set_payload(
                ui.ctx(),
                crate::home::MediaDrag { primary: from, items: picked_with(from) },
            );
            sweep.carried = true;
            state.sweep = Some(sweep);
        }
        return;
    }
    if let Some(moving) = moving {
        if moved(at) {
            let (_, line) = drop_slot_in_rows(&tiles, at);
            paint_tiles_moving_in_rows(ui.painter(), &tiles, |place| moving.contains(&placed[place].0), line, SHELF);
            let words = match moving.as_slice() {
                [one] => show.media().get(*one).map(|item| item.name.clone()).unwrap_or_default(),
                many => tn("media.items", many.len() as u64, "{n} item", "{n} items", &[]),
            };
            paint_carried(ui.ctx(), &words);
            scroll_strip_at_ends(ui, bin, at);
        }
        return;
    }
    if sweep.keeps || at.distance(sweep.start) < 3.0 {
        return;
    }
    let band = Rect::from_two_pos(sweep.start, at);
    state.picked_media = placed.iter().filter(|(_, rect)| rect.intersects(band)).map(|(index, _)| *index).collect();
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("media band")));
    painter.rect_filled(band, 2.0, ACCENT.gamma_multiply(0.12));
    painter.rect_stroke(band, 2.0, Stroke::new(1.0, ACCENT.gamma_multiply(0.8)), StrokeKind::Inside);
    scroll_strip_at_ends(ui, bin, at);
}

/// Puts `moving` (bin places, in the order shown) at `slot` among the items the strip shows
/// (`placed`, in its order), and keeps the change: in the media playlist shown, its own order;
/// in All Media, the bin's (the app is asked, since places in the bin change with it).
fn move_in_strip(state: &mut HomeState, show: &Show, placed: &[(usize, Rect)], moving: &[usize], slot: usize) {
    move_shown_media(state, show, &placed.iter().map(|(index, _)| *index).collect::<Vec<_>>(), moving, slot);
}

/// As [`move_in_strip`], by the bin places the strip shows, in its order (`shown`).
fn move_shown_media(state: &mut HomeState, show: &Show, shown: &[usize], moving: &[usize], slot: usize) {
    let path = |index: &usize| show.media().get(*index).map(|item| item.path.clone());
    let carried: Vec<std::path::PathBuf> = moving.iter().filter_map(path).collect();
    let Some(playlist) =
        state.media_playlist_shown.and_then(|id| state.media_playlists.iter_mut().find(|playlist| playlist.id == id))
    else {
        // All Media shows the whole bin, in the bin's order.
        let order = crate::media::moved_order(show.media().len(), moving, slot);
        if order.iter().enumerate().any(|(now, was)| now != *was) {
            state.media_request = Some(crate::home::MediaRequest::Move(moving.to_vec(), slot));
        }
        return;
    };
    if !playlist.arranged_by_hand() {
        return;
    }
    let shown: Vec<std::path::PathBuf> = shown.iter().filter_map(path).collect();
    let files = crate::media::moved_files(&playlist.files, &shown, &carried, slot);
    if files != playlist.files {
        playlist.files = files;
        state.media_playlists_changed = true;
    }
}

/// The bin places the media strip shows, in its order: the media playlist shown's files, or in
/// All Media the whole bin.
fn media_shown(show: &Show, state: &HomeState) -> Vec<usize> {
    match state.media_playlist_shown.and_then(|id| state.media_playlists.iter().find(|p| p.id == id)) {
        Some(playlist) => crate::media::playlist_places(&playlist.files, show.media()),
        None => (0..show.media().len()).collect(),
    }
}

/// Where Move Earlier and Move Later in a tile's menu would put the bin's item `index`, as the
/// place among the strip's items [`move_shown_media`] takes: none for the one that can't be
/// chosen (the first has nothing earlier, the last nothing later; a media playlist that follows a folder
/// has neither).
pub(crate) fn media_moves(show: &Show, state: &HomeState, index: usize) -> (Option<usize>, Option<usize>) {
    let by_hand = state
        .media_playlist_shown
        .and_then(|id| state.media_playlists.iter().find(|p| p.id == id))
        .is_none_or(crate::media::Playlist::arranged_by_hand);
    let shown = media_shown(show, state);
    let Some(at) = shown.iter().position(|place| *place == index).filter(|_| by_hand) else { return (None, None) };
    (at.checked_sub(1), (at + 1 < shown.len()).then_some(at + 2))
}

/// Why nothing in the strip can be moved, when the media playlist shown follows a folder: what
/// its greyed Move Earlier and Move Later say under the pointer. None when things can be moved.
pub(crate) fn media_order_fixed(state: &HomeState) -> Option<&'static str> {
    let shown = state.media_playlist_shown.and_then(|id| state.media_playlists.iter().find(|p| p.id == id))?;
    (!shown.arranged_by_hand())
        .then(|| t("media.move.follows_a_folder", "This playlist follows a folder; its order is the folder\u{2019}s."))
}

/// Move Earlier (or, `right`, Move Later) for the bin's item `index`, as its menu does it; whether
/// there was a place to go.
pub(crate) fn move_media_one(state: &mut HomeState, show: &Show, index: usize, right: bool) -> bool {
    let (left, to_right) = media_moves(show, state, index);
    let Some(slot) = (if right { to_right } else { left }) else { return false };
    move_shown_media(state, show, &media_shown(show, state), &[index], slot);
    true
}

/// While something is dragged in the media section, its rows scroll when the pointer is near
/// its top or bottom edge: a narrow band, and slowly, since the part of the next row that shows
/// at the foot is itself a place to drop on, and is not much taller.
fn scroll_strip_at_ends(ui: &mut egui::Ui, bin: Rect, at: egui::Pos2) {
    let (edge, step) = (MEDIA_SCROLL_EDGE, 4.0);
    if at.y < bin.min.y + edge {
        ui.scroll_with_delta(vec2(0.0, step));
        ui.ctx().request_repaint();
    } else if at.y > bin.max.y - edge {
        ui.scroll_with_delta(vec2(0.0, -step));
        ui.ctx().request_repaint();
    }
}

/// A transition's name, in the language that is set.
pub fn transition_name(kind: sp_model::TransitionKind) -> &'static str {
    use sp_model::TransitionKind as K;
    match kind {
        K::Cut => t("dock.transition.cut", "Cut"),
        K::Dissolve => t("dock.transition.dissolve", "Dissolve"),
        K::Fade => t("dock.transition.fade", "Fade"),
        K::FadeBlack => t("dock.transition.fade_black", "Fade Black"),
        K::FadeWhite => t("dock.transition.fade_white", "Fade White"),
        K::Push => t("dock.transition.push", "Push"),
        K::MoveIn => t("dock.transition.move_in", "Move In"),
        K::Reveal => t("dock.transition.reveal", "Reveal"),
        K::FlyIn => t("dock.transition.fly_in", "Fly In"),
        K::ZoomIn => t("dock.transition.zoom_in", "Zoom In"),
        K::Door => t("dock.transition.door", "Door"),
        K::Flip => t("dock.transition.flip", "Flip"),
        K::Swap => t("dock.transition.swap", "Swap"),
        K::Wipe => t("dock.transition.wipe", "Wipe"),
        K::Split => t("dock.transition.split", "Split"),
        K::Blinds => t("dock.transition.blinds", "Blinds"),
        K::Iris => t("dock.transition.iris", "Iris"),
        K::Clock => t("dock.transition.clock", "Clock"),
        K::Checkerboard => t("dock.transition.checkerboard", "Checkerboard"),
    }
}

/// The way a moving transition comes in, in the language that is set.
pub fn direction_name(direction: sp_model::Direction) -> &'static str {
    use sp_model::Direction as D;
    match direction {
        D::FromLeft => t("dock.from_left", "From Left"),
        D::FromRight => t("dock.from_right", "From Right"),
        D::FromTop => t("dock.from_top", "From Top"),
        D::FromBottom => t("dock.from_bottom", "From Bottom"),
    }
}

/// The choice in a Transition menu that follows what is set above it, naming what that is:
/// "Usual (Dissolve, 0.4 s)", or "Usual (Cut)".
pub fn usual_transition(look: sp_model::Transition) -> String {
    if look.kind == sp_model::TransitionKind::Cut {
        tf("dock.usual.cut", "Usual ({kind})", &[("kind", transition_name(look.kind))])
    } else {
        tf(
            "dock.usual",
            "Usual ({kind}, {time})",
            &[("kind", transition_name(look.kind)), ("time", &crate::i18n::seconds(f64::from(look.seconds)))],
        )
    }
}

/// The transition picker: every transition, in its group, with the
/// chosen one's settings under them.
pub fn transition_picker(ui: &mut egui::Ui, look: &mut sp_model::Transition, id: &str) {
    use sp_model::TransitionKind as K;
    ui.set_width(330.0);
    for category in ["Dissolves", "Movements", "Objects", "Wipes", "None"] {
        let shown = match category {
            "Dissolves" => t("dock.category.dissolves", "Dissolves"),
            "Movements" => t("dock.category.movements", "Movements"),
            "Objects" => t("dock.category.objects", "Objects"),
            "Wipes" => t("dock.category.wipes", "Wipes"),
            _ => t("dock.category.none", "None"),
        };
        caption(ui, &shown.to_uppercase());
        ui.horizontal_wrapped(|ui| {
            for kind in K::ALL.into_iter().filter(|kind| kind.category() == category) {
                let on = look.kind == kind;
                if ui.add(egui::Button::selectable(on, transition_name(kind)).min_size(vec2(100.0, 28.0))).clicked()
                    && !on
                {
                    // A newly chosen kind keeps the direction, and takes its usual time.
                    *look = sp_model::Transition { direction: look.direction, ..sp_model::Transition::of(kind) };
                }
            }
        });
        ui.add_space(4.0);
    }
    ui.separator();
    transition_settings(ui, look, id);
}

/// The chosen transition's settings: its direction, if it moves, and how long it takes.
fn transition_settings(ui: &mut egui::Ui, look: &mut sp_model::Transition, id: &str) {
    if look.kind == sp_model::TransitionKind::Cut {
        ui.label(egui::RichText::new(t("dock.cut_at_once", "Cut switches at once.")).color(TEXT_DIM));
        return;
    }
    egui::Grid::new(("transition settings", id)).num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
        if look.kind.has_direction() {
            ui.label(egui::RichText::new(t("dock.direction", "Direction")).color(TEXT_DIM));
            egui::ComboBox::from_id_salt(("transition direction", id))
                .selected_text(direction_name(look.direction))
                .show_ui(ui, |ui| {
                    for direction in sp_model::Direction::ALL {
                        ui.selectable_value(&mut look.direction, direction, direction_name(direction));
                    }
                });
            ui.end_row();
        }
        ui.label(egui::RichText::new(t("dock.duration", "Duration")).color(TEXT_DIM));
        ui.add(
            egui::Slider::new(&mut look.seconds, 0.0..=5.0)
                .suffix(format!(" {}", t("common.seconds_unit", "s")))
                .max_decimals(1),
        );
        ui.end_row();
    });
    if ui.button(t("dock.reset_parameters", "Reset to Default Parameters")).clicked() {
        *look = sp_model::Transition::of(look.kind);
    }
}

/// A media tile's label: the file's name without its ending (see `media::label`), in capitals, on
/// one line that ends in "…" when it is too long for the tile. The tile's hover text has the
/// whole file name.
fn tile_name(
    ctx: &egui::Context,
    name: &str,
    bin: &[sp_model::MediaItem],
    width: f32,
    font: FontId,
    ink: Color32,
) -> Arc<egui::Galley> {
    let words = crate::media::label(name, bin).to_uppercase();
    let fits = |text: &str| spaced_in(ctx, text, font.clone(), ink, 0.6).size().x <= width;
    spaced_in(ctx, &crate::media::ellipsize(&words, fits), font.clone(), ink, 0.6)
}

/// Where the id of the empty bin's button for the sample backgrounds is kept, so a test finds it.
pub(crate) fn samples_button_id() -> egui::Id {
    egui::Id::unique("use the sample backgrounds")
}

/// The outline (with corners of `radius`), hint and file picker shared by both places to add
/// media.
fn add_media_place(
    ui: &egui::Ui,
    state: &mut HomeState,
    response: egui::Response,
    radius: f32,
    label: &str,
    hint: &'static str,
) -> (egui::Painter, Color32) {
    let place = response.rect;
    let hot = response.hovered() || response.has_focus();
    let painter = ui.painter().with_clip_rect(place);
    painter.rect_filled(place, radius, if hot { CARD } else { PANEL });
    dashed_rect(&painter, place.shrink(1.0), radius - 1.0, Stroke::new(1.5, if hot { TEXT_DIM } else { LINE }));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, response.enabled(), label));
    if response.hint(hint).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        state.media_request = Some(crate::home::MediaRequest::Choose);
    }
    (painter, if hot { TEXT } else { TEXT_DIM })
}

/// The least room on each side of the words of a key beside the empty media bin's place.
const SIDE_KEY_PAD: f32 = 12.0;

/// The empty media bin: a big place to click for the file picker (or to drop files on), and beside
/// it a key that adds an NDI source and, while the sample backgrounds are not in it, one that adds
/// them.
fn empty_media_place(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, add_hint: &'static str) {
    let room = ui.available_size() - vec2(0.0, 2.0);
    let (whole, _) = ui.allocate_exact_size(room, Sense::hover());
    let samples = crate::samples::offered(show.media());
    let words = t("media.samples", "Or use the sample backgrounds");
    let (apart, pad) = (10.0, 22.0);
    let ndi_words = t("inputs.add_tile", "Add Video Input");
    let word_width = |label: &str| ui.painter().layout_no_wrap(label.to_owned(), semibold(13.0), TEXT).size().x;
    let samples_width = if samples { word_width(words) } else { 0.0 };
    // The keys beside it are as wide as their words want, but leave the place to click more than
    // half of a narrow strip (a small window), so its words are never cut off: the sample
    // backgrounds' words wrap then. Never narrower than the video input's key needs, nor than
    // the longest single word of the sample backgrounds' key, so no word is broken in two.
    let wanted = word_width(ndi_words).max(samples_width) + 2.0 * pad + apart;
    let longest_word = if samples { words.split_whitespace().map(word_width).fold(0.0, f32::max) } else { 0.0 };
    let least = word_width(ndi_words).max(longest_word + 1.0) + 2.0 * SIDE_KEY_PAD + apart;
    let beside = wanted.min((whole.width() * 0.45).max(least));
    let place = Rect::from_min_max(whole.min, pos2((whole.max.x - beside).max(whole.min.x), whole.max.y));
    let response = ui.interact(place, ui.scope_id().with("add media place"), Sense::click());
    let (painter, ink) =
        add_media_place(ui, state, response, RADIUS_CARD, t("media.add", "Add pictures or videos"), add_hint);
    // The icon, and beside it what to do and what comes after, centred together; in a narrow
    // place the icon goes and the words wrap, so none is cut off.
    let (icon_side, gap) = (28.0, 14.0);
    let (title_words, hint_words) = (
        add_hint.to_owned(),
        t("media.empty.then", "Then click one to put it behind the words, or drag it onto a slide").to_owned(),
    );
    let wide = |painter: &egui::Painter| {
        let title = painter.layout_no_wrap(title_words.clone(), semibold(13.0), ink);
        let hint = painter.layout_no_wrap(hint_words.clone(), FontId::proportional(11.5), TEXT_FAINT);
        title.size().x.max(hint.size().x)
    };
    let room_for_words = place.width() - 28.0;
    let with_icon = wide(&painter) + icon_side + gap <= room_for_words;
    let words_room = if with_icon { room_for_words - icon_side - gap } else { room_for_words };
    let title = painter.layout(title_words, semibold(13.0), ink, words_room);
    let hint = painter.layout(hint_words, FontId::proportional(11.5), TEXT_FAINT, words_room);
    let text_width = title.size().x.max(hint.size().x);
    let text_height = title.size().y + 3.0 + hint.size().y;
    let shown = if with_icon { icon_side + gap } else { 0.0 };
    let left = place.center().x - (shown + text_width) / 2.0;
    let middle = place.center().y;
    if with_icon {
        icons::paint(
            &painter,
            Icon::Picture,
            Rect::from_center_size(pos2(left + icon_side / 2.0, middle), vec2(icon_side, icon_side)),
            ink,
        );
    }
    let text_left = left + shown;
    let top = middle - text_height / 2.0;
    let title_height = title.size().y;
    painter.galley(pos2(text_left, top), title, ink);
    painter.galley(pos2(text_left, top + title_height + 3.0), hint, TEXT_FAINT);
    let side = Rect::from_min_max(pos2(place.max.x + apart, whole.min.y), whole.max);
    let (button, ndi_button) = if samples {
        (
            Rect::from_min_max(side.min, pos2(side.max.x, side.center().y - 3.0)),
            Rect::from_min_max(pos2(side.min.x, side.center().y + 3.0), side.max),
        )
    } else {
        (Rect::NOTHING, side)
    };
    if labelled_button(ui, ndi_button, ui.scope_id().with("add video input"), ndi_words, None, false)
        .hint(crate::video_inputs::add_hint())
        .clicked()
    {
        state.choosing_input = Some(crate::video_inputs::Choosing { item: None });
    }
    if !samples {
        return;
    }
    let response = ui.interact(button, samples_button_id(), Sense::click());
    let hot = response.hovered();
    let painter = ui.painter();
    painter.rect_filled(button, RADIUS_CARD, if hot { CARD } else { PANEL });
    dashed_rect(painter, button.shrink(1.0), RADIUS_CARD - 1.0, Stroke::new(1.5, if hot { TEXT_DIM } else { LINE }));
    let ink = if hot { TEXT } else { TEXT_DIM };
    let mut job =
        egui::text::LayoutJob::simple(words.to_owned(), semibold(13.0), ink, button.width() - 2.0 * SIDE_KEY_PAD);
    job.halign = Align::Center;
    let line = painter.layout_job(job);
    painter.galley(pos2(button.center().x, button.center().y - line.size().y / 2.0), line, ink);
    if response
        .hint(t(
            "media.samples.hint",
            "Seven pictures and a video to put behind the words, in a media playlist of their own",
        ))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        state.media_request = Some(crate::home::MediaRequest::AddSamples);
    }
}

/// Whether a media playlist has nothing to play: no item of it that is in the bin and on.
pub(crate) fn nothing_on(playlist: &crate::media::Playlist, bin: &[sp_model::MediaItem]) -> bool {
    !playlist.files_on().any(|file| bin.iter().any(|item| &item.path == file))
}

/// The same for the media playlist `id`, by its id (as a playlist's item names it): one
/// deleted has nothing to play either.
fn playlist_has_nothing_on(state: &HomeState, bin: &[sp_model::MediaItem], id: sp_model::Uuid) -> bool {
    state.media_playlists.iter().find(|playlist| playlist.id == id).is_none_or(|playlist| nothing_on(playlist, bin))
}

/// "5 Seconds", as the menus of a media playlist's times say it.
pub(crate) fn seconds_words(seconds: u32) -> String {
    tf("media.seconds", "{n} Seconds", &[("n", &seconds.to_string())])
}

/// Why nothing is taken out of, or moved in, a media playlist that follows a folder.
pub(crate) fn follows_a_folder() -> &'static str {
    t("media.follows_a_folder", "It follows a folder: what is in the folder is in it, by name")
}

/// What taking items out of a media playlist is called: "Remove from “Loop”", or with several
/// "Remove 2 Items from “Loop”".
pub(crate) fn remove_words(these: &[usize], playlist: &str) -> String {
    let name = crate::i18n::quoted(playlist);
    match these.len() {
        1 => tf("media.remove", "Remove from {name}", &[("name", &name)]),
        many => tf(
            "media.remove_some",
            "Remove {n} Items from {name}",
            &[("n", &crate::i18n::count(many as u64)), ("name", &name)],
        ),
    }
}

/// Takes media bin items (by place) out of the media playlist shown, at once: they stay in the
/// bin and in any other playlist, and Undo puts them back. Nothing is taken out of one that
/// follows a folder.
pub fn remove_from_media_playlist(show: &Show, state: &mut HomeState, these: &[usize]) {
    let paths: Vec<&std::path::Path> =
        these.iter().filter_map(|at| show.media().get(*at)).map(|item| item.path.as_path()).collect();
    let Some(playlist) = state
        .media_playlist_shown
        .and_then(|id| state.media_playlists.iter_mut().find(|p| p.id == id))
        .filter(|playlist| playlist.arranged_by_hand())
    else {
        return;
    };
    let files: Vec<(usize, std::path::PathBuf)> = playlist
        .files
        .iter()
        .enumerate()
        .filter(|(_, file)| paths.contains(&file.as_path()))
        .map(|(at, file)| (at, file.clone()))
        .collect();
    if files.is_empty() {
        return;
    }
    playlist.files.retain(|file| !paths.contains(&file.as_path()));
    let (id, name) = (playlist.id, playlist.name.clone());
    state.media_playlists_changed = true;
    state.picked_media.retain(|at| !these.contains(at));
    state.removed.push(crate::removed::Removed::MediaPlaylistFiles { playlist: id, name, files });
}

#[cfg(test)]
pub mod tests {
    use std::sync::Arc;

    use egui::{Event, Modifiers, PointerButton, RawInput, pos2};

    use super::*;
    use crate::home::{Picking, Sweep};

    /// The song list as it is made for what the window has now, with nothing kept.
    fn song_list(show: &Show, state: &HomeState, library: Option<&crate::libraries::Library>) -> crate::kept::SongList {
        use crate::song_search::{ListAsked, ListFrom, SongWords};
        let listed = library.and_then(|library| state.libraries.iter().position(|have| have.id == library.id));
        let from = ListFrom::now(show, state, listed, None);
        crate::song_search::song_list(&from, &SongWords::default(), &ListAsked::now(state))
    }

    #[test]
    fn top_bar_prefers_a_running_timer_on_screen() {
        let now = Instant::now();
        let mut countdown = Timer::new("Countdown".to_owned());
        countdown.start(now);
        let mut elapsed =
            Timer { kind: crate::timers::Kind::Elapsed { start: 0, end: None }, ..Timer::new("Talk".to_owned()) };
        elapsed.start(now);
        let stopped = Timer::new("Stopped".to_owned());
        let on_screen = HashSet::from([stopped.id, elapsed.id]);
        let wanted = elapsed.id;
        let timers = [stopped, countdown, elapsed];
        assert_eq!(pick_running_timer(&timers, &on_screen, now, Duration::ZERO).map(|timer| timer.id), Some(wanted));
    }

    #[test]
    fn top_bar_picks_the_countdown_that_will_reach_zero_first() {
        use crate::timers::Kind;

        let start = Instant::now();
        let now = start + Duration::from_millis(2500);
        let mut elapsed = Timer { kind: Kind::Elapsed { start: 0, end: None }, ..Timer::new("Talk".to_owned()) };
        let mut overrun =
            Timer { kind: Kind::Countdown { seconds: 1 }, allow_overrun: true, ..Timer::new("Late".to_owned()) };
        let mut countdown = Timer { kind: Kind::Countdown { seconds: 5 }, ..Timer::new("Offering".to_owned()) };
        let mut to =
            Timer { kind: Kind::CountdownTo { hour: 10, minute: 0, second: 0 }, ..Timer::new("Start".to_owned()) };
        for timer in [&mut elapsed, &mut overrun, &mut countdown, &mut to] {
            timer.start(start);
        }
        let wanted = to.id;
        let timers = [elapsed, overrun, countdown, to];
        let into_day = Duration::from_secs(10 * 3600) - Duration::from_millis(2250);
        assert_eq!(pick_running_timer(&timers, &HashSet::new(), now, into_day).map(|timer| timer.id), Some(wanted));
    }

    #[test]
    fn top_bar_falls_back_to_the_earliest_start() {
        use crate::timers::Kind;

        let start = Instant::now();
        let now = start + Duration::from_secs(1);
        let mut later = Timer { kind: Kind::Elapsed { start: 0, end: None }, ..Timer::new("Second".to_owned()) };
        let mut earlier = Timer { kind: later.kind, ..Timer::new("First".to_owned()) };
        let wanted = earlier.id;
        let on_screen = HashSet::new();
        assert!(pick_running_timer(&[], &on_screen, now, Duration::ZERO).is_none());
        assert!(pick_running_timer(std::slice::from_ref(&later), &on_screen, now, Duration::ZERO).is_none());
        later.start(now);
        earlier.start(start);
        assert_eq!(
            pick_running_timer(&[later, earlier], &on_screen, now, Duration::ZERO).map(|timer| timer.id),
            Some(wanted)
        );
    }

    #[test]
    fn top_bar_hover_lists_every_running_timer_on_its_own_line() {
        use crate::timers::Kind;

        let start = Instant::now();
        let now = start + Duration::from_secs(5);
        let mut countdown = Timer::new("Welcome".to_owned());
        countdown.start(start);
        let paused = Timer::new("Paused".to_owned());
        let mut elapsed = Timer { kind: Kind::Elapsed { start: 0, end: None }, ..Timer::new("Talk\ntime".to_owned()) };
        elapsed.start(start);
        let timers = [countdown, paused, elapsed];
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let hint = running_timer_hint(&timers, now, 0, "Ctrl+1");
            assert_eq!(
                hint.lines().collect::<Vec<_>>(),
                [
                    "Welcome 00:04:55",
                    "Talk time 00:00:05",
                    "A click shows the next running timer",
                    "Timers tab (Ctrl+1)"
                ]
            );
            // One alone: nothing to click to.
            let hint = running_timer_hint(&timers[..1], now, 0, "Ctrl+1");
            assert_eq!(hint.lines().count(), 2, "{hint}");
        });
    }

    /// Timers named in order, each running or not.
    fn timers_running(running: &[(&str, bool)]) -> Vec<Timer> {
        let now = Instant::now();
        let timers = running.iter().map(|(name, runs)| {
            let mut timer = Timer::new((*name).to_owned());
            if *runs {
                timer.start(now);
            }
            timer
        });
        timers.collect()
    }

    #[test]
    fn a_click_on_the_top_bars_timer_goes_round_the_running_ones_in_the_tabs_order() {
        let timers = timers_running(&[("A", true), ("B", false), ("C", true), ("D", true)]);
        let id = |name: &str| timers.iter().find(|timer| timer.name == name).map(|timer| timer.id);
        let next = |name: &str| next_running_timer(&timers, id(name).expect("a timer"));
        // The next one running, past one that is stopped, and after the last the first again.
        assert_eq!(next("A"), id("C"));
        assert_eq!(next("C"), id("D"));
        assert_eq!(next("D"), id("A"));
        assert_eq!(next("B"), id("C"), "from a stopped one, the next running after it");
        assert_eq!(next_running_timer(&timers, sp_model::Uuid::new_v4()), None, "none after one that is gone");
        // Which of them is shown, said in the same order.
        let place = |name: &str| running_timer_place(&timers, id(name).expect("a timer"));
        assert_eq!(place("A").as_deref(), Some("1/3"));
        assert_eq!(place("C").as_deref(), Some("2/3"));
        assert_eq!(place("D").as_deref(), Some("3/3"));
        assert_eq!(place("B"), None, "a stopped one has no place");
        // One alone: nothing to go to, and no place said.
        let alone = timers_running(&[("A", false), ("B", true)]);
        assert_eq!(next_running_timer(&alone, alone[1].id), None);
        assert_eq!(running_timer_place(&alone, alone[1].id), None);
    }

    #[test]
    fn the_top_bars_timer_stays_the_one_clicked_to_while_it_runs_and_moves_on_when_it_stops() {
        let mut timers = timers_running(&[("A", true), ("B", true), ("C", true)]);
        let ids: Vec<_> = timers.iter().map(|timer| timer.id).collect();
        let (a, b, c) = (Some(ids[0]), Some(ids[1]), Some(ids[2]));
        // No choice: what the bar picks by itself, and none is kept.
        assert_eq!(top_bar_timer(&timers, None, || c), (c, None));
        // Clicked to B: B, whatever the bar would pick.
        assert_eq!(top_bar_timer(&timers, b, || c), (b, b));
        // B stops: the next one running after it, which is the choice from then on, so the bar
        // doesn't go back when B is started again.
        timers[1].stop(Instant::now(), 0);
        assert_eq!(top_bar_timer(&timers, b, || a), (c, c));
        timers[1].start(Instant::now());
        assert_eq!(top_bar_timer(&timers, c, || a), (c, c));
        // The last one stops: round to the first.
        timers[2].stop(Instant::now(), 0);
        assert_eq!(top_bar_timer(&timers, c, || b), (a, a));
        // The only one left stops: nothing is shown, and no choice is kept.
        timers[1].stop(Instant::now(), 0);
        timers[0].stop(Instant::now(), 0);
        assert_eq!(top_bar_timer(&timers, a, || None), (None, None));
        // The one clicked to is deleted: the bar picks by itself again.
        let timers = timers_running(&[("A", true), ("C", true)]);
        let c = Some(timers[1].id);
        assert_eq!(top_bar_timer(&timers, b, || c), (c, None));
    }

    #[test]
    fn the_top_bar_says_which_running_timer_it_shows_and_a_click_moves_to_the_next() {
        use crate::timers::Kind;
        // What the top bar drew of the timers: the place ("2/3") if any and where; where the
        // timer's own words are (its name, where there is room for it, and its time); and which
        // of the three it is, by its time (they count up from 10, 20 and 30 minutes).
        type Drawn = (Option<(String, Rect)>, Rect, usize);
        type Words = Vec<(String, Rect, Color32)>;
        fn draw(ctx: &egui::Context, state: &mut HomeState, wide: f32, events: Vec<Event>) -> Words {
            fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect, Color32)>) {
                match shape {
                    egui::Shape::Text(text) => {
                        let ink =
                            text.galley.job.sections.first().map_or(Color32::PLACEHOLDER, |part| part.format.color);
                        let ink = if ink == Color32::PLACEHOLDER { text.fallback_color } else { ink };
                        let place = Rect::from_min_size(text.pos, text.galley.size());
                        into.push((text.galley.text().to_owned(), place, ink));
                    }
                    egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                    _ => {}
                }
            }
            let show = Show::new(Vec::new());
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(wide, 800.0))),
                events,
                ..RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| toolbar(ui, &show, state, &mut Vec::new()));
            let mut words = Vec::new();
            output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut words));
            output.drop_without_applying_deltas();
            words
        }
        fn frame(ctx: &egui::Context, state: &mut HomeState, wide: f32, events: Vec<Event>) -> Drawn {
            let words = draw(ctx, state, wide, events);
            let room = ctx.read_response(running_timer_id()).expect("the timer's place").rect.expand(0.5);
            let is_place = |said: &str| {
                said.split_once('/').is_some_and(|(at, of)| at.parse::<u8>().is_ok() && of.parse::<u8>().is_ok())
            };
            let place = words.iter().find(|(said, _, _)| is_place(said)).map(|(said, place, _)| (said.clone(), *place));
            let own: Vec<_> =
                words.iter().filter(|(_, place, ink)| *ink == READY && room.contains_rect(*place)).collect();
            // The timer's words are whole in its room: no figure of the time is cut off.
            assert!(!own.is_empty(), "a timer shown whole in {room:?}: {words:?}");
            let label = own.iter().fold(Rect::NOTHING, |all, (_, place, _)| all.union(*place));
            let shown = ["00:10:", "00:20:", "00:30:"]
                .iter()
                .position(|time| own.iter().any(|(said, _, _)| said.contains(time)))
                .unwrap_or_else(|| panic!("one of the three: {own:?}"));
            (place, label, shown)
        }
        fn click(ctx: &egui::Context, state: &mut HomeState, wide: f32) -> Drawn {
            let at = ctx.read_response(running_timer_id()).expect("the timer's place").rect.center();
            for events in [vec![Event::PointerMoved(at)], vec![press(at, true)], vec![press(at, false)]] {
                frame(ctx, state, wide, events);
            }
            frame(ctx, state, wide, vec![])
        }
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ctx = styled();
            let mut timers = timers_running(&[("One", false), ("Two", false), ("Three", false)]);
            for (timer, start) in timers.iter_mut().zip([600, 1200, 1800]) {
                timer.kind = Kind::Elapsed { start, end: None };
                timer.reset(0);
                timer.start(Instant::now());
            }
            let mut state = HomeState { timers, ..HomeState::default() };
            // A window with little room before the clock: the time is whole (`frame` looks),
            // the place is said only if it and the time both fit, and a click still moves on.
            // The narrowest leaves about 76 points: room for the time ("00:10:00" is 60 to 62
            // points with each system's fonts) but not for the place as well, with a margin
            // either way, so no system's text widths decide the result.
            for narrow in [1296.0, 1320.0, 1360.0, 1440.0] {
                state.top_timer = None;
                // The bar takes two frames to find its sizes in a window of another width.
                draw(&ctx, &mut state, narrow, vec![]);
                draw(&ctx, &mut state, narrow, vec![]);
                let before = frame(&ctx, &mut state, narrow, vec![]);
                if let Some((_, place)) = &before.0 {
                    assert!(place.max.x < before.1.min.x, "at {narrow}: {place:?} before {:?}", before.1);
                }
                let after = click(&ctx, &mut state, narrow);
                assert_eq!(after.2, (before.2 + 1) % 3, "at {narrow}");
            }
            state.top_timer = None;
            let wide = 1700.0;
            let click = |ctx: &egui::Context, state: &mut HomeState| click(ctx, state, wide);
            let frame = |ctx: &egui::Context, state: &mut HomeState, events| frame(ctx, state, wide, events);
            draw(&ctx, &mut state, wide, vec![]);
            draw(&ctx, &mut state, wide, vec![]);
            let first = frame(&ctx, &mut state, vec![]);
            let start = first.2;
            assert_eq!(state.top_timer, None, "no choice until it is clicked");
            let said = |drawn: &Drawn| drawn.0.as_ref().map(|(said, _)| said.clone());
            assert_eq!(said(&first), Some(format!("{}/3", start + 1)));
            // The place is small, before the timer's words, apart from them, on their line, and
            // both are in the timer's room; the time ends where the room does, as with one timer.
            let room = ctx.read_response(running_timer_id()).expect("the timer's place").rect;
            let (place, label) = (first.0.clone().expect("a place").1, first.1);
            assert!(place.max.x < label.min.x, "{place:?} before {label:?}");
            assert!((label.min.x - place.max.x - RUNNING_TIMER_PLACE_APART).abs() < 1.0, "{place:?}, {label:?}");
            assert!(place.height() < label.height(), "smaller than the timer's words");
            assert!((place.center().y - label.center().y).abs() < 1.0, "on their line");
            assert!(room.min.x <= place.min.x + 0.01 && label.max.x <= room.max.x + 0.01, "{place:?}, {label:?}");
            assert!((label.max.x - room.max.x).abs() < 0.01, "the time ends at the room's end");
            // Each click: the next one in the tab's order, round to the first; it is kept.
            let mut at = start;
            for _ in 0..4 {
                let now = click(&ctx, &mut state);
                at = (at + 1) % 3;
                assert_eq!(now.2, at);
                assert_eq!(said(&now), Some(format!("{}/3", at + 1)));
                assert_eq!(state.top_timer, Some(state.timers[at].id));
                assert!((now.1.max.x - room.max.x).abs() < 0.01, "nothing at the room's end moves");
            }
            // The one shown stops: the next one running is shown, and counted among two.
            state.timers[at].stop(Instant::now(), 0);
            let now = frame(&ctx, &mut state, vec![]);
            let next = (at + 1) % 3;
            assert_eq!(now.2, next);
            let among_two = if next < at { next + 1 } else { next };
            assert_eq!(said(&now), Some(format!("{among_two}/2")));
            // One alone: no place is said, a click changes nothing, and the time ends where it did.
            state.timers[(at + 2) % 3].stop(Instant::now(), 0);
            let alone = frame(&ctx, &mut state, vec![]);
            assert_eq!((said(&alone), alone.2), (None, next));
            let kept = state.top_timer;
            let after = click(&ctx, &mut state);
            assert_eq!((said(&after), after.2, state.top_timer), (None, next, kept));
            assert!((after.1.max.x - room.max.x).abs() < 0.01);
        });
    }

    #[test]
    fn a_usual_timer_name_fits_the_top_bar_whole() {
        // The owner's "30min countdown" was cut to "30MIN COU…" when the top bar kept only
        // 150 points for the timer.
        let ctx = styled();
        let time = crate::timers::clock_text(-(59 * 60 + 59));
        let output = drawn(&ctx, Vec::new(), |ui| {
            for name in ["30min countdown", "Sermon countdown", "Offering timer"] {
                let words = format!("{} {time}", name.to_uppercase());
                let width = spaced(ui, &words, fixed(12.0), READY, 0.6).size().x;
                assert!(width <= RUNNING_TIMER_MAX_WIDTH, "{words}: {width}");
            }
        });
        output.drop_without_applying_deltas();
    }

    #[test]
    fn top_bar_shows_one_time_and_clips_the_end_of_an_overrun() {
        let ctx = styled();
        let timer = Timer::new("Talk".to_owned());
        let time = crate::timers::clock_text(-12);
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let words = format!("TALK {time}");
            for (fits, expected) in [(true, words.as_str()), (false, time.as_str())] {
                let mut room = Rect::NOTHING;
                let output = drawn(&ctx, Vec::new(), |ui| {
                    let width = if fits {
                        spaced(ui, expected, fixed(12.0), READY, 0.6).size().x.ceil()
                    } else {
                        RUNNING_TIMER_MIN_WIDTH
                    };
                    room = Rect::from_min_size(pos2(100.0, 100.0), vec2(width, TOP_BAR));
                    let (cut, begins) = paint_running_timer(ui, room, &timer, &time);
                    assert_eq!(cut, !fits);
                    assert!(begins >= room.min.x && begins < room.max.x, "{begins} in {room:?}");
                });
                let texts: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|clipped| match &clipped.shape {
                        egui::Shape::Text(text) => Some((text, clipped.clip_rect)),
                        _ => None,
                    })
                    .collect();
                assert_eq!(texts.len(), 1, "one line in {room:?}");
                let (text, clip) = texts[0];
                assert_eq!(text.galley.text(), expected, "in {room:?}");
                assert_eq!(clip, room);
                if !fits {
                    let row = &text.galley.rows[0];
                    let sign = &row.row.glyphs[0];
                    assert_eq!(sign.chr, '-');
                    let sign_left = text.pos.x + row.pos.x + sign.pos.x;
                    assert!(sign_left >= clip.min.x && sign_left + sign.advance_width <= clip.max.x);
                    assert!(text.pos.x + text.galley.size().x > clip.max.x, "the end of the time is clipped");
                }
                output.drop_without_applying_deltas();
            }
        });
    }

    #[test]
    fn top_bar_finds_timers_in_active_stage_layouts_and_messages() {
        use crate::screens::{Kind, Output, Screen};

        let now = Instant::now();
        let mut first = Timer::new("First".to_owned());
        first.start(now);
        let other = Timer::new("Other".to_owned());
        let (first_id, other_id) = (first.id, other.id);
        let mut message = crate::messages::Message::new("Notice".to_owned());
        message.text = crate::messages::timer_token(&other.name);
        let mut stage = Screen::new("Stage".to_owned(), Output::Window);
        stage.kind = Kind::Stage;
        let audience = Screen::new("Audience".to_owned(), Output::Window);
        let show = Show::new(Vec::new());
        let mut state = HomeState {
            screens: vec![stage, audience],
            screen_status: vec![(String::new(), true); 2],
            timers: vec![first, other],
            messages: vec![message.clone()],
            message_live: Some((message, now)),
            ..HomeState::default()
        };
        assert_eq!(timers_on_screen(&show, &state), HashSet::from([first_id, other_id]));
        let item = state.stage_layouts[0]
            .objects
            .iter_mut()
            .find(|object| crate::stage::item_of(object) == Some(crate::stage::TIMER))
            .expect("the first built-in stage layout has a timer box");
        item.link = Some(sp_model::TextLink::Timer { id: Some(other_id), format: sp_model::TimerFormat::Automatic });
        state.screens[1].look.messages = false;
        assert_eq!(timers_on_screen(&show, &state), HashSet::from([other_id]));
        state.stage_on = false;
        assert!(timers_on_screen(&show, &state).is_empty());
    }

    #[test]
    fn menus_and_dropdowns_stay_dark_when_the_computer_is_light() {
        let ctx = egui::Context::default();
        apply_style(&ctx);
        // Pinned to dark, so the computer's light or dark setting is never followed...
        assert_eq!(ctx.options(|options| options.theme_preference), egui::ThemePreference::Dark);
        // ...and both of egui's looks are the app's own, so a menu or dropdown is dark either way.
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let visuals = ctx.style_of(theme).visuals.clone();
            assert!(visuals.dark_mode, "{theme:?}");
            assert_eq!(visuals.window_fill, PANEL, "{theme:?}");
        }
    }

    #[test]
    fn a_row_just_dropped_into_flashes_orange_holds_then_fades_evenly_and_is_gone_at_1_2_seconds() {
        let look = |age| drop_flash(age).map(|flash| (flash.fill, flash.edge));
        // The orange at 30% over the row, with a 1-point orange line inside its edge.
        let full = (TALLY.gamma_multiply(0.3), Stroke::new(1.0, TALLY));
        assert_eq!(look(0.0), Some(full), "at once");
        assert_eq!(look(0.4), Some(full), "held for the first 0.4 seconds");
        let half = (TALLY.gamma_multiply(0.15), Stroke::new(1.0, TALLY.gamma_multiply(0.5)));
        assert_eq!(look(0.8), Some(half), "half way through an even fade");
        assert_eq!(look(1.2), None, "gone at 1.2 seconds");
        assert_eq!(look(3.0), None, "and after");
        // The window is drawn again only while it runs: once when the fade starts, then for
        // every frame of the fade.
        let again = |age| drop_flash(age).map(|flash| flash.again);
        assert_eq!(again(0.0), Some(0.4));
        assert_eq!(again(0.4), Some(0.0));
        assert_eq!(again(0.8), Some(0.0));
        assert_eq!(again(1.2), None);
    }

    #[test]
    fn the_playlist_is_drawn_again_for_a_flash_only_when_its_fade_starts_and_while_it_fades() {
        use crate::service::Item;
        use std::time::Duration;
        let ctx = styled();
        let show = Show::new(Vec::new());
        let mut state = HomeState { playlist_open: true, ..HomeState::default() };
        let place = |name: &str| Item::Placeholder { name: name.to_owned() };
        state.services.list[0].items = vec![place("Offering"), place("Sermon")];
        let uid = state.services.front().uids()[1];
        let mut commands = Vec::new();
        // How soon the list asks to be drawn again at a time, and whether a row was orange.
        let mut frame = |state: &mut HomeState, time: f64| {
            let raw = RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(LEFT_WIDTH, 800.0))),
                ..RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| playlist_items(ui, &show, state, &mut commands));
            let again = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            let orange = output.shapes.iter().any(|clipped| {
                matches!(&clipped.shape, egui::Shape::Rect(rect) if rect.fill.r() > rect.fill.g().saturating_mul(2))
            });
            output.drop_without_applying_deltas();
            (again, orange)
        };
        frame(&mut state, 9.0);
        let near = |again: Duration, secs: f64| (again.as_secs_f64() - secs).abs() < 0.001;
        state.drop_flash = Some((uid, 10.0));
        // Held: drawn again once, when the fade starts...
        let (again, orange) = frame(&mut state, 10.1);
        assert!(orange && near(again, 0.3), "{again:?}");
        // ...then at every frame while it fades...
        assert_eq!(frame(&mut state, 10.5), (Duration::ZERO, true));
        assert_eq!(frame(&mut state, 11.1), (Duration::ZERO, true));
        // ...and not for it once it is over (after the one frame more that egui draws after it
        // was last asked to).
        let (_, orange) = frame(&mut state, 11.3);
        assert!(!orange && state.drop_flash.is_none());
        let (again, _) = frame(&mut state, 11.4);
        assert!(again > Duration::from_secs(1), "{again:?}");
    }

    fn rows() -> Vec<(usize, Rect)> {
        (0..3).map(|n| (5 + n, Rect::from_min_size(pos2(0.0, n as f32 * 32.0), vec2(200.0, 30.0)))).collect()
    }

    /// Every row of the list the tests' rows are in, in order.
    fn order() -> Vec<usize> {
        rows().iter().map(|(index, _)| *index).collect()
    }

    #[test]
    fn a_media_tile_names_the_file_without_its_ending_on_one_line_that_ends_in_an_ellipsis() {
        let ctx = egui::Context::default();
        ctx.run_ui(RawInput::default(), |_| {
            let bin: Vec<sp_model::MediaItem> = crate::backgrounds::FILES
                .iter()
                .map(|name| sp_model::MediaItem::new((*name).to_owned(), std::path::PathBuf::from("/m").join(name)))
                .collect();
            let shown: Vec<String> = bin
                .iter()
                .map(|item| tile_name(&ctx, &item.name, &bin, 128.0, fixed(12.0), TEXT_DIM).text().to_owned())
                .collect();
            assert_eq!(
                shown,
                [
                    "STILL",
                    "FIRST LIGHT",
                    "NIGHT BLUE",
                    "EVENING HILLS",
                    "OLIVE",
                    "ROOM OUT OF FOC\u{2026}",
                    "DRIFTING LIGHT"
                ]
            );
            // The same name in two formats keeps both endings.
            let pair = [
                sp_model::MediaItem::new("Logo.png".to_owned(), "/m/Logo.png".into()),
                sp_model::MediaItem::new("logo.JPG".to_owned(), "/m/logo.JPG".into()),
            ];
            assert_eq!(tile_name(&ctx, "Logo.png", &pair, 128.0, fixed(12.0), TEXT_DIM).text(), "LOGO.PNG");
        })
        .drop_without_applying_deltas();
        // Menus keep the whole file name, as the tile's hover text does.
        assert_eq!(crate::backgrounds::FILES[5], "Room Out of Focus.jpg");
    }

    #[test]
    fn a_list_pictures_caption_shortens_the_name_with_an_ellipsis_and_never_the_kind() {
        let within = |room: usize| move |line: &str| line.chars().count() <= room;
        let caption = |name: &str, kind: Option<&str>, room: usize| list_caption(name, kind, within(room));
        // Room for it all: as it is.
        assert_eq!(caption("Dos idiomas", Some("Canciones"), 30), ("Dos idiomas \u{b7} Canciones".to_owned(), false));
        // Too long: the name ends in "…", never cut without it, and the kind stays whole, the
        // longest kind too.
        assert_eq!(
            caption("Dos idiomas", Some("Canciones"), 21),
            ("Dos idio\u{2026} \u{b7} Canciones".to_owned(), true)
        );
        assert_eq!(
            caption("Dos idiomas", Some("Canciones y Biblia"), 25),
            ("Dos\u{2026} \u{b7} Canciones y Biblia".to_owned(), true)
        );
        assert_eq!(
            caption("Two languages", Some("Songs and Bible"), 10),
            ("\u{2026} \u{b7} Songs and Bible".to_owned(), true),
            "with no room even for the kind, only the name goes"
        );
        // With no kind, the name alone.
        assert_eq!(caption("Verse 1", None, 7), ("Verse 1".to_owned(), false));
        assert_eq!(caption("Pre-chorus", None, 5), ("Pre-\u{2026}".to_owned(), true));
    }

    #[test]
    fn usual_in_a_transition_menu_names_what_it_follows() {
        let dissolve =
            sp_model::Transition { seconds: 0.4, ..sp_model::Transition::of(sp_model::TransitionKind::Dissolve) };
        assert_eq!(usual_transition(dissolve), "Usual (Dissolve, 0.4 s)");
        let cut = sp_model::Transition::of(sp_model::TransitionKind::Cut);
        assert_eq!(usual_transition(cut), "Usual (Cut)");
    }

    #[test]
    fn a_library_lists_every_presentation_its_songs_or_what_is_not_a_song() {
        // A song, a presentation just made (one empty box for words) and slides made from
        // pictures: only the first is a song.
        let pictures = {
            let mut deck = sp_model::parse_song_text("Welcome slides", "");
            let picture = sp_model::Object::image("one.png".to_owned(), "one".to_owned(), 16, 9);
            deck.groups = vec![sp_model::Group {
                id: sp_model::Uuid::new_v4(),
                name: String::new(),
                color: sp_model::group_color(""),
                slides: vec![sp_model::Slide::new(vec![picture]), sp_model::Slide::new(Vec::new())],
            }];
            deck.arrangements.clear();
            deck
        };
        let empty_song = {
            let mut song = sp_model::parse_song_text("New", "");
            let words = sp_model::Object::text(sp_model::Role::primary(), "");
            song.groups = vec![sp_model::Group {
                id: sp_model::Uuid::new_v4(),
                name: "Verse 1".to_owned(),
                color: sp_model::group_color("Verse 1"),
                slides: vec![sp_model::Slide::new(vec![words])],
            }];
            song.arrangements.clear();
            song
        };
        assert!(!crate::kept::is_song(&pictures) && !crate::kept::is_song(&empty_song));
        let hymn = sp_model::parse_song_text("Hymn", "[Verse 1]\nLines\n");
        let show = Show::new(vec![Arc::new(hymn), Arc::new(pictures.clone()), Arc::new(empty_song)]);
        let mut state = HomeState::default();
        let all = song_list(&show, &state, None);
        assert_eq!((all.total, all.songs, all.shown.as_slice()), (3, 1, [0, 1, 2].as_slice()));
        state.list_kind = crate::kept::ListKind::Songs;
        let songs = song_list(&show, &state, None);
        assert_eq!((songs.total, songs.songs, songs.shown.as_slice()), (3, 1, [0].as_slice()));
        state.list_kind = crate::kept::ListKind::Other;
        assert_eq!(song_list(&show, &state, None).shown, [1, 2]);
        // The filter still applies within the kind.
        state.filter = "wel".to_owned();
        assert_eq!(song_list(&show, &state, None).shown, [1]);
        state.list_kind = crate::kept::ListKind::Songs;
        assert!(song_list(&show, &state, None).shown.is_empty());
        // A song's details make a song of slides without a box for words.
        let mut credited = pictures;
        credited.copyright.author = "Someone".to_owned();
        assert!(crate::kept::is_song(&credited));
    }

    #[test]
    fn a_number_in_the_filter_lists_that_song_first_then_the_numbers_that_begin_with_it() {
        let titles = ["1059 Evening", "Psalm 105", "1105 Grace", "105. The first Noel", "1050 Rock of Ages", "Amen"];
        let show =
            Show::new(titles.iter().map(|title| Arc::new(sp_model::parse_song_text(title, "Words\n"))).collect());
        let listed = |state: &HomeState| -> Vec<&str> {
            song_list(&show, state, None).shown.iter().map(|at| titles[*at]).collect()
        };
        let mut state = HomeState { filter: "105".to_owned(), ..HomeState::default() };
        let numbers_first = ["105. The first Noel", "1050 Rock of Ages", "1059 Evening", "Psalm 105", "1105 Grace"];
        assert_eq!(listed(&state), numbers_first);
        state.filter = "105.".to_owned();
        assert_eq!(listed(&state), numbers_first);
        // In any order chosen, the numbers come first; the other matches keep that order.
        state.song_order = crate::kept::SongOrder::AZ;
        assert_eq!(listed(&state)[..3], numbers_first[..3]);
        assert_eq!(listed(&state)[3..], ["1105 Grace", "Psalm 105"]);
        // Words are filtered as before.
        state.filter = "noel".to_owned();
        assert_eq!(listed(&state), ["105. The first Noel"]);
    }

    #[test]
    fn the_song_list_is_in_the_order_chosen_and_the_filter_still_applies() {
        let song = |title: &str, slides: usize| {
            let words = (0..slides).map(|n| format!("Line {n}\n")).collect::<Vec<_>>().join("\n");
            Arc::new(sp_model::parse_song_text(title, &words))
        };
        let show = Show::new(vec![song("Morning", 2), song("Evening", 5), song("Noon", 3)]);
        let mut state = HomeState::default();
        assert_eq!(song_list(&show, &state, None).shown, [0, 1, 2]);
        state.song_order = crate::kept::SongOrder::AZ;
        assert_eq!(song_list(&show, &state, None).shown, [1, 0, 2]);
        state.song_order = crate::kept::SongOrder::Longest;
        assert_eq!(song_list(&show, &state, None).shown, [1, 2, 0]);
        state.filter = "n".to_owned();
        let list = song_list(&show, &state, None);
        assert_eq!((list.total, list.shown.as_slice()), (3, &[1, 2, 0][..]), "every title has an n");
        state.filter = "noon".to_owned();
        assert_eq!(song_list(&show, &state, None).shown, [2]);
        // A–Z follows the alphabets: Ґ after Г, Є after Е, І and Ї after И, Ё with Е, Ñ after N,
        // Á with A, where code points put every one of them after the rest.
        let titles = ["Їжак", "Ґанок", "Гора", "Іній", "Ирій", "Ёлка", "Ель", "Ñandú", "Nube", "Ángel", "Amor"];
        let show = Show::new(titles.iter().map(|title| song(title, 1)).collect());
        let mut state = HomeState { song_order: crate::kept::SongOrder::AZ, ..HomeState::default() };
        let listed = |state: &HomeState| -> Vec<&str> {
            song_list(&show, state, None).shown.iter().map(|at| titles[*at]).collect()
        };
        assert_eq!(
            listed(&state),
            ["Amor", "Ángel", "Nube", "Ñandú", "Гора", "Ґанок", "Ёлка", "Ель", "Ирій", "Іній", "Їжак"]
        );
        // And the filter folds as the search does.
        state.filter = "елка".to_owned();
        assert_eq!(listed(&state), ["Ёлка"]);
    }

    #[test]
    fn the_filter_finds_songs_by_their_words_after_those_found_by_their_titles() {
        let songs = [
            ("Zebra", "The river\nof the morning\n"),
            ("Morning river", "Words\n"),
            ("Evening", "A river\n"),
            ("Amen", "Morning by\nthe river\n"),
        ];
        let show =
            Show::new(songs.iter().map(|(title, words)| Arc::new(sp_model::parse_song_text(title, words))).collect());
        let mut state = HomeState {
            filter: "river morning".to_owned(),
            song_keys: ["z", "m", "e", "a"].map(str::to_owned).to_vec(),
            ..HomeState::default()
        };
        // A row says the first library its song is in.
        for name in ["First", "Second"] {
            let mut library = crate::libraries::Library::new(name.to_owned());
            library.songs = vec!["m".to_owned()];
            state.libraries.push(library);
        }
        let list = song_list(&show, &state, None);
        assert_eq!((list.total, list.shown.as_slice(), list.by_words), (4, [1, 0, 3].as_slice(), 2));
        assert_eq!((list.tag(0), list.tag(1)), (Some("First"), None));
        // Each of the two in the order chosen.
        state.song_order = crate::kept::SongOrder::AZ;
        assert_eq!(song_list(&show, &state, None).shown, [1, 3, 0]);
        // In a library, only its songs; with nothing typed, all of them.
        assert_eq!(song_list(&show, &state, Some(&state.libraries[0])).shown, [1]);
        state.filter = "  ".to_owned();
        let list = song_list(&show, &state, None);
        assert_eq!((list.shown.len(), list.by_words), (4, 0));
    }

    /// The list comes from a thread of its own: typing looks at no song on the window's, the
    /// list shown stays until the newest is there, and one for words typed before is never shown.
    #[test]
    fn typing_in_the_filter_looks_at_no_song_on_the_windows_thread_and_lists_only_the_newest() {
        use crate::song_search::SONGS_EXAMINED;
        let song = |n: usize| Arc::new(sp_model::parse_song_text(&format!("Song {n}"), "Words\n"));
        let show = Show::new((0..300).map(song).collect());
        let mut state = HomeState::default();
        state.song_lists.window = Some(styled());
        assert_eq!(listed_songs(&show, &mut state).shown.len(), 300);
        let mut answer = state.song_lists.hold_worker();
        SONGS_EXAMINED.with(|examined| examined.set(0));
        for typed in ["2", "29", "299"] {
            state.filter = typed.to_owned();
            assert_eq!(listed_songs(&show, &mut state).shown.len(), 300, "{typed}: the list there was stays");
            assert!(state.song_lists.waiting);
        }
        assert_eq!(SONGS_EXAMINED.with(std::cell::Cell::get), 0);
        for _ in ["2", "29"] {
            answer();
            assert_eq!(listed_songs(&show, &mut state).shown.len(), 300, "out of date: dropped");
            assert!(state.song_lists.waiting);
        }
        answer();
        assert_eq!(listed_songs(&show, &mut state).shown, [299]);
        assert!(!state.song_lists.waiting);
    }

    #[test]
    fn only_the_songs_in_view_are_laid_out_and_the_rows_stay_as_heights_are_learnt() {
        let ctx = styled();
        let title = |n: usize| format!("{n} A title long enough that a narrow list gives it a second line of words");
        let show = Show::new((0..2_000).map(|n| Arc::new(sp_model::parse_song_text(&title(n), "Words\n"))).collect());
        let list = Arc::new(crate::kept::SongList {
            total: 2_000,
            shown: (0..2_000).collect(),
            ..crate::kept::SongList::default()
        });
        let high = 10.0 * LIST_ROW;
        let mut heights = SongRowHeights::default();
        heights.follow(&list, 160.0);
        assert_eq!(heights.settle(&ctx, &show, 0.0, high, None), 0.0);
        assert!((1..=11).contains(&heights.known.len()), "{} rows laid out", heights.known.len());
        // Scrolled to where the first row in view is partly above: it may be taller than counted,
        // and the row under it stays where it was.
        let offset = heights.row(1_000).0 + 20.0;
        let under = heights.row(1_001).0 - offset;
        let settled = heights.settle(&ctx, &show, offset, high, None);
        assert!((heights.row(1_001).0 - settled - under).abs() < 0.5);
        // A song gone to is in sight, wherever it is, and the rows between are left alone.
        for row in [1_999, 1_500, 0] {
            let settled = heights.settle(&ctx, &show, settled, high, Some(row));
            let (top, bottom) = heights.row(row);
            assert!(top > settled - 0.5 && bottom < settled + high + 0.5, "{row}: {top} to {bottom} from {settled}");
        }
        assert!(heights.known.len() < 100, "{} rows laid out", heights.known.len());
        // Another width: learnt again.
        heights.follow(&list, 300.0);
        assert!(heights.known.is_empty());
        assert_eq!(heights.tops.len(), 2_001);
    }

    #[test]
    fn a_library_read_at_start_up_is_listed_in_its_own_order_not_the_order_songs_were_loaded_in() {
        // A songbook's songs, numbered, loaded in another order than their library's: by title as
        // text, so 10 comes before 2. Each is known by its id, as a song in the Songs folder is.
        let numbers = [1, 2, 3, 10, 20, 100];
        let mut songs: Vec<sp_model::Presentation> = numbers
            .iter()
            .map(|n| {
                let slides = (0..*n % 7 + 1).map(|line| format!("Line {line}\n")).collect::<Vec<_>>().join("\n");
                sp_model::parse_song_text(&format!("{n}. Song {n}"), &slides)
            })
            .collect();
        songs.sort_by_key(|song| song.title.to_lowercase());
        let loaded: Vec<&str> = songs.iter().map(|song| song.title.as_str()).collect();
        assert_eq!(loaded, ["1. Song 1", "10. Song 10", "100. Song 100", "2. Song 2", "20. Song 20", "3. Song 3"]);
        let keys: Vec<String> = songs.iter().map(|song| song.id.to_string()).collect();
        let key_of = |n: usize| {
            let at = songs.iter().position(|song| song.title == format!("{n}. Song {n}")).unwrap();
            serde_json::Value::String(keys[at].clone())
        };
        // The library, read from its file, lists them by number, as the songbook has them.
        let file = serde_json::json!({
            "format": crate::libraries::FORMAT,
            "version": crate::libraries::VERSION,
            "libraries": [{
                "id": sp_model::Uuid::new_v4(),
                "name": "Songbook",
                "songs": numbers.iter().map(|n| key_of(*n)).collect::<Vec<_>>(),
            }],
        });
        let libraries = crate::libraries::from_json(&file.to_string()).unwrap();
        let show = Show::new(songs.iter().cloned().map(Arc::new).collect());
        let mut state = HomeState { song_keys: keys, libraries, ..HomeState::default() };
        let titles = |state: &HomeState| -> Vec<String> {
            song_list(&show, state, Some(&state.libraries[0]))
                .shown
                .iter()
                .map(|at| show.presentations()[*at].title.clone())
                .collect()
        };
        // As listed: the library's order, as right after it was installed.
        assert_eq!(
            titles(&state),
            ["1. Song 1", "2. Song 2", "3. Song 3", "10. Song 10", "20. Song 20", "100. Song 100"]
        );
        let numbered = titles(&state);
        // Its own order, whatever that is: not one the numbers give.
        state.libraries[0].songs.reverse();
        assert_eq!(titles(&state), numbered.iter().rev().cloned().collect::<Vec<_>>());
        state.libraries[0].songs.reverse();
        // The other orders: by title, a number in it as a number (2 before 10), and the most slides
        // first (songs with as many in the library's order).
        state.song_order = crate::kept::SongOrder::AZ;
        assert_eq!(titles(&state), numbered);
        state.song_order = crate::kept::SongOrder::Longest;
        assert_eq!(
            titles(&state),
            ["20. Song 20", "3. Song 3", "10. Song 10", "2. Song 2", "100. Song 100", "1. Song 1"]
        );
        // The filter still applies, in the library's order.
        state.song_order = crate::kept::SongOrder::Listed;
        state.filter = "0".to_owned();
        // Those whose titles have it, then those whose words do ("Line 0").
        assert_eq!(
            titles(&state),
            ["10. Song 10", "20. Song 20", "100. Song 100", "1. Song 1", "2. Song 2", "3. Song 3"]
        );
        // All Songs is as the songs were loaded.
        assert_eq!(song_list(&show, &state, None).shown, [1, 2, 4, 0, 3, 5]);
    }

    #[test]
    fn a_sweep_goes_on_picking_when_the_row_it_started_on_has_scrolled_out_of_view() {
        let list = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 300.0));
        let mut state = HomeState {
            sweep: Some(Sweep {
                list: Picking::Songs,
                from: Some(1),
                start: pos2(10.0, 15.0),
                keeps: false,
                carried: false,
            }),
            ..HomeState::default()
        };
        // Rows 5 to 7 are in view; the sweep started on row 1, now scrolled away above them.
        let all: Vec<usize> = (0..10).collect();
        in_frame(|ui| {
            sweep_rows(ui, &mut state, Picking::Songs, &rows(), &all, list, Some(pos2(10.0, 40.0)), true, |_| {})
        });
        assert_eq!(state.picked_songs, vec![1, 2, 3, 4, 5, 6]);
    }

    /// Songs picked out lose the ones no longer listed, and keep the order they were picked in,
    /// whatever order the list is in.
    #[test]
    fn songs_picked_out_lose_the_ones_no_longer_listed() {
        let left = |picked: &[usize], shown: &[usize]| {
            let mut picked = picked.to_vec();
            keep_listed(&mut picked, shown);
            picked
        };
        assert_eq!(left(&[7, 2, 9, 40, 4], &[9, 0, 4, 7, 12]), [7, 9, 4]);
        assert_eq!(left(&[3, 1, 2], &[1, 2, 3]), [3, 1, 2], "all of them listed");
        assert_eq!(left(&[5], &[]), [0; 0], "nothing listed");
        assert_eq!(left(&[], &[1, 2]), [0; 0]);
    }

    /// Runs `body` once in a frame, with nothing pressed.
    fn in_frame(body: impl FnOnce(&mut egui::Ui)) {
        let ctx = egui::Context::default();
        let mut body = Some(body);
        let output = ctx.run_ui(RawInput::default(), |ui| {
            if let Some(body) = body.take() {
                body(ui);
            }
        });
        output.drop_without_applying_deltas();
    }

    #[test]
    fn edit_opens_the_song_chosen_not_the_one_last_on_screen() {
        let song = |title: &str| Arc::new(sp_model::parse_song_text(title, "One\n\nTwo\n\nThree\n"));
        let mut show = Show::new(vec![song("New Song"), song("Sample song")]);
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
        show.apply(Command::Select(1));
        let mut state = HomeState::default();
        assert_eq!(slide_to_edit(&show, &state), SlideRef { presentation: 1, slide: 0 });
        // A slide of the chosen song picked out with a right-click is the one opened.
        state.selected_slide = Some(SlideRef { presentation: 1, slide: 1 });
        assert_eq!(slide_to_edit(&show, &state), SlideRef { presentation: 1, slide: 1 });
        // In the song on screen, Edit opens the slide on screen.
        state.selected_slide = None;
        show.apply(Command::Select(0));
        assert_eq!(slide_to_edit(&show, &state), SlideRef { presentation: 0, slide: 2 });
    }

    #[test]
    fn a_drag_down_the_song_list_picks_the_songs_it_passes_and_carries_them_out_of_it() {
        let list = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 300.0));
        let mut state = HomeState {
            sweep: Some(Sweep {
                list: Picking::Songs,
                from: Some(5),
                start: pos2(10.0, 15.0),
                keeps: false,
                carried: false,
            }),
            ..HomeState::default()
        };
        let mut carried = None;
        in_frame(|ui| {
            sweep_rows(ui, &mut state, Picking::Songs, &rows(), &order(), list, Some(pos2(10.0, 75.0)), true, |_| {});
            assert_eq!(state.picked_songs, vec![5, 6, 7], "from the first row to the one under the pointer");
            sweep_rows(ui, &mut state, Picking::Songs, &rows(), &order(), list, Some(pos2(10.0, 40.0)), true, |_| {});
            assert_eq!(state.picked_songs, vec![5, 6], "moving back up picks fewer");
            // Out of the list: the songs picked are carried, once.
            sweep_rows(
                ui,
                &mut state,
                Picking::Songs,
                &rows(),
                &order(),
                list,
                Some(pos2(10.0, 420.0)),
                true,
                |picked| {
                    carried = Some(picked);
                },
            );
            sweep_rows(ui, &mut state, Picking::Songs, &rows(), &order(), list, Some(pos2(10.0, 430.0)), true, |_| {
                panic!("carried twice")
            });
            sweep_rows(ui, &mut state, Picking::Songs, &rows(), &order(), list, Some(pos2(10.0, 430.0)), false, |_| {});
        });
        assert_eq!(carried, Some(vec![5, 6]));
        assert!(state.sweep.is_none(), "letting go ends the drag");
    }

    #[test]
    fn a_drag_on_one_of_several_picked_songs_carries_them_all_without_repicking() {
        let list = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 300.0));
        let mut state = HomeState {
            picked_songs: vec![7, 5],
            sweep: Some(Sweep {
                list: Picking::Songs,
                from: Some(7),
                start: pos2(10.0, 80.0),
                keeps: true,
                carried: false,
            }),
            ..HomeState::default()
        };
        let mut carried = None;
        in_frame(|ui| {
            sweep_rows(ui, &mut state, Picking::Songs, &rows(), &order(), list, Some(pos2(10.0, 20.0)), true, |_| {});
            assert_eq!(state.picked_songs, vec![7, 5]);
            sweep_rows(
                ui,
                &mut state,
                Picking::Songs,
                &rows(),
                &order(),
                list,
                Some(pos2(-30.0, 20.0)),
                true,
                |picked| {
                    carried = Some(picked);
                },
            );
        });
        assert_eq!(carried, Some(vec![5, 7]), "in the list's order, not the order picked");
    }

    /// Draws the media bin alone in a 1280 × 800 window for each frame of pointer events, as the
    /// app does, keeping `state` between them.
    fn media_frames(show: &Show, state: &mut HomeState, frames: &[Vec<Event>]) {
        let ctx = egui::Context::default();
        for (n, events) in frames.iter().enumerate() {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                time: Some(n as f64 * 0.1),
                events: events.clone(),
                ..RawInput::default()
            };
            let output = ctx.run_ui(input, |ui| {
                let mut commands = Vec::new();
                media_strip(ui, show, state, &mut |_| None, &mut commands);
            });
            output.drop_without_applying_deltas();
        }
    }

    /// Draws the left column in a 1280 x 800 window for each frame of pointer events, keeping
    /// `state` and the context between them; gives what the last frame drew.
    fn left_frames(show: &Show, state: &mut HomeState, frames: &[Vec<Event>]) -> (egui::Context, Vec<String>) {
        let ctx = styled();
        let mut last = None;
        for (n, events) in frames.iter().enumerate() {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                time: Some(n as f64 * 0.1),
                events: events.clone(),
                ..RawInput::default()
            };
            let output = ctx.run_ui(input, |ui| library(ui, show, state, &mut Vec::new()));
            if let Some(before) = last.replace(output) {
                before.drop_without_applying_deltas();
            }
        }
        let last = last.expect("at least one frame");
        let words = texts(&last);
        last.drop_without_applying_deltas();
        (ctx, words)
    }

    fn texts(output: &egui::FullOutput) -> Vec<String> {
        fn walk(shape: &egui::Shape, into: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => into.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let mut into = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut into));
        into
    }

    /// The three songs the drag tests list.
    fn three_songs() -> Show {
        let song = |title: &str| Arc::new(sp_model::parse_song_text(title, "One\n\nTwo\n"));
        Show::new(vec![song("Morning Song"), song("Evening Song"), song("Noon Song")])
    }

    /// A state with those songs kept under keys, and a library holding them all, shown or not.
    fn state_with_a_library(shown: bool) -> HomeState {
        let keys = ["a", "b", "c"].map(str::to_owned).to_vec();
        let mut library = crate::libraries::Library::new("Hymns".to_owned());
        library.songs = keys.clone();
        HomeState {
            song_keys: keys,
            library_shown: shown.then_some(library.id),
            libraries: vec![library],
            ..HomeState::default()
        }
    }

    /// Where the left column's first song row is: the first place a press starts a drag.
    fn first_song_row(show: &Show, shown: bool) -> egui::Pos2 {
        for y in (60..400).step_by(6) {
            let mut probe = state_with_a_library(shown);
            let at = pos2(120.0, y as f32);
            let frames =
                [vec![Event::PointerMoved(at)], vec![press(at, true)], vec![Event::PointerMoved(at + vec2(8.0, 0.0))]];
            left_frames(show, &mut probe, &frames);
            if probe.sweep.is_some() {
                return at;
            }
        }
        panic!("no song row to press on");
    }

    /// Drags the first song row to `to` and says whether the song is carried and what the last
    /// frame drew.
    fn drag_first_song(shown: bool, to: egui::Pos2) -> (bool, Vec<String>) {
        let show = three_songs();
        let mut state = state_with_a_library(shown);
        let at = first_song_row(&show, shown);
        let frames = [
            vec![Event::PointerMoved(at)],
            vec![press(at, true)],
            vec![Event::PointerMoved(at + vec2(8.0, 0.0))],
            vec![Event::PointerMoved((at + to.to_vec2()) / 2.0)],
            vec![Event::PointerMoved(to)],
            vec![Event::PointerMoved(to + vec2(1.0, 0.0))],
        ];
        let (ctx, words) = left_frames(&show, &mut state, &frames);
        (egui::DragAndDrop::has_payload_of_type::<SongDrag>(&ctx), words)
    }

    #[test]
    fn a_song_dragged_in_all_songs_is_carried_with_its_name_and_the_chooser_comes_up() {
        let (carried, words) = drag_first_song(false, pos2(700.0, 200.0));
        assert!(carried, "the song is carried once it leaves the list");
        let chips = words.iter().filter(|text| text.as_str() == "Morning Song").count();
        assert_eq!(chips, 2, "the row and the chip beside the pointer: {words:?}");
        assert!(words.iter().any(|text| text == "LIBRARIES"), "the chooser is up: {words:?}");
    }

    #[test]
    fn a_song_dragged_in_a_library_is_carried_with_its_name_and_the_chooser_comes_up() {
        let (carried, words) = drag_first_song(true, pos2(700.0, 200.0));
        assert!(carried, "the song is carried once it leaves the list");
        let chips = words.iter().filter(|text| text.as_str() == "Morning Song").count();
        assert_eq!(chips, 2, "the row and the chip beside the pointer: {words:?}");
        assert!(words.iter().any(|text| text == "LIBRARIES"), "the chooser is up: {words:?}");
    }

    #[test]
    fn a_song_dragged_inside_the_list_shows_its_name_beside_the_pointer_at_once() {
        let show = three_songs();
        let mut state = state_with_a_library(false);
        let at = first_song_row(&show, false);
        let frames = [
            vec![Event::PointerMoved(at)],
            vec![press(at, true)],
            vec![Event::PointerMoved(at + vec2(8.0, 2.0))],
            vec![Event::PointerMoved(at + vec2(12.0, 3.0))],
        ];
        let (ctx, words) = left_frames(&show, &mut state, &frames);
        assert!(!egui::DragAndDrop::has_payload_of_type::<SongDrag>(&ctx), "still in the list");
        let chips = words.iter().filter(|text| text.as_str() == "Morning Song").count();
        assert_eq!(chips, 2, "the row and the chip");
    }

    #[test]
    fn a_list_too_long_for_its_room_shows_no_scroll_bar_and_its_right_edge_takes_clicks() {
        let ctx = styled();
        let style = ctx.global_style();
        assert_eq!(style.spacing.scroll.allocated_width(), 0.0, "no room is kept for a bar");
        assert_eq!(style.spacing.scroll.bar_width, 0.0, "no strip at the edge senses the pointer");
        // Forty rows in a list 200 high and 300 wide: a click 1 point in from its right edge,
        // where a bar would be, still reaches the first row.
        let (mut clicked, mut width) = (false, 0.0);
        let first_row = pos2(299.0, 12.0);
        let frames =
            [vec![Event::PointerMoved(first_row)], vec![press(first_row, true)], vec![press(first_row, false)], vec![]];
        for (n, events) in frames.into_iter().enumerate() {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 400.0))),
                time: Some(n as f64 * 0.1),
                events,
                ..RawInput::default()
            };
            let output = ctx.run_ui(input, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                egui::Frame::NONE.inner_margin(0.0).show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                        width = ui.available_width();
                        for row in 0..40 {
                            let response =
                                ui.add_sized([ui.available_width(), 24.0], egui::Button::new(format!("Row {row}")));
                            clicked |= row == 0 && response.clicked();
                        }
                    });
                });
            });
            output.drop_without_applying_deltas();
        }
        assert!(clicked, "the row under the right edge took the click");
        assert!(width >= 299.0, "the rows have the list's whole width, {width}");
    }

    #[test]
    fn a_songs_menu_for_a_playlists_item_doesnt_offer_that_playlist() {
        let mut state = HomeState::default();
        state.services.add_service();
        state.services.add_service();
        let front = state.services.front_at();
        let all: Vec<usize> = (0..state.services.list.len()).collect();
        assert_eq!(playlists_to_add_to(&state, false), all, "from the library, every playlist");
        let offered = playlists_to_add_to(&state, true);
        assert!(!offered.contains(&front), "not the playlist the song is in");
        assert_eq!(offered.len(), all.len() - 1, "the others");
    }

    #[test]
    fn a_songs_menu_from_a_playlist_acts_on_that_song_alone_and_deletes_it_last() {
        use crate::service::Item;
        // Songs Command-clicked in a library earlier are still picked out.
        let mut state = HomeState { picked_songs: vec![0, 1, 2], ..HomeState::default() };
        assert_eq!(songs_menu_acts_on(&state, 1, false), [0, 1, 2], "in the library, the songs picked with it");
        assert_eq!(songs_menu_acts_on(&state, 4, false), [4], "or this one, when it isn't among them");
        assert_eq!(songs_menu_acts_on(&state, 1, true), [1], "from a playlist, this song alone");
        // The item's menu: Delete is the last choice, named for what it does.
        fn words(shape: &egui::Shape, into: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => into.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| words(shape, into)),
                _ => {}
            }
        }
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("One", "Words\n"))]);
        state.song_keys = vec!["one".to_owned()];
        state.services.list[0].items = vec![Item::song("one", "One"), Item::song("two", "Two")];
        let ctx = styled();
        let mut drawn_words = Vec::new();
        let output = drawn(&ctx, vec![], |ui| {
            item_menu(ui, &show, &mut state, &mut Vec::new(), 0, &mut None, &mut SongAsks::default());
        });
        output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut drawn_words));
        output.drop_without_applying_deltas();
        let last: Vec<&str> = drawn_words.iter().rev().take(2).rev().map(String::as_str).collect();
        assert_eq!(last, ["Remove from Playlist", "Delete from Library\u{2026}"]);
        // The song's own part, from a playlist, has no Delete of its own.
        let mut drawn_words = Vec::new();
        let output = drawn(&ctx, vec![], |ui| {
            song_menu(ui, &show, &mut state, &mut Vec::new(), 0, &mut SongAsks::default(), Some(0));
        });
        output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut drawn_words));
        output.drop_without_applying_deltas();
        assert!(drawn_words.iter().all(|words| !words.starts_with("Delete")), "{drawn_words:?}");
        // Its file is shown from the row after Export…; a song with no file has no such row.
        let export = drawn_words.iter().position(|words| words == "Export\u{2026}").expect("Export…");
        assert_eq!(drawn_words[export + 1], file_window::label());
        // With no other playlist to add it to, a new one is offered straight away, not a
        // submenu with only New Playlist… in it.
        assert!(drawn_words.iter().any(|words| words == "Add to New Playlist\u{2026}"), "{drawn_words:?}");
        assert!(!drawn_words.iter().any(|words| words == "Add to Playlist"), "{drawn_words:?}");
        state.services.add_service();
        state.services.show(0);
        let mut drawn_words = Vec::new();
        let output = drawn(&ctx, vec![], |ui| {
            song_menu(ui, &show, &mut state, &mut Vec::new(), 0, &mut SongAsks::default(), Some(0));
        });
        output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut drawn_words));
        output.drop_without_applying_deltas();
        assert!(drawn_words.iter().any(|words| words == "Add to Playlist"), "another playlist: {drawn_words:?}");
        // Command-D's key is written beside Duplicate only on the menu of what it copies: the
        // playlist's item open, or in a library the song open.
        let key = crate::keys::with_modifier("D");
        let keyed = |state: &mut HomeState, item: Option<usize>| {
            let mut drawn_words = Vec::new();
            let output = drawn(&ctx, vec![], |ui| {
                song_menu(ui, &show, state, &mut Vec::new(), 0, &mut SongAsks::default(), item);
            });
            output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut drawn_words));
            output.drop_without_applying_deltas();
            drawn_words.contains(&key)
        };
        state.services.chosen = Some(0);
        assert!(keyed(&mut state, Some(0)), "the item open");
        state.services.chosen = Some(1);
        assert!(!keyed(&mut state, Some(0)), "another item open: Command-D wouldn't copy this one");
        assert!(keyed(&mut state, None), "in a library, the song open");
    }

    #[test]
    fn a_playlist_items_one_menu_offers_what_its_kind_has() {
        use crate::service::Item;
        let drawn_words = |state: &mut HomeState, show: &Show, index: usize| {
            fn words(shape: &egui::Shape, into: &mut Vec<String>) {
                match shape {
                    egui::Shape::Text(text) => into.push(text.galley.text().to_owned()),
                    egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| words(shape, into)),
                    _ => {}
                }
            }
            let mut said = Vec::new();
            let output = drawn(&styled(), vec![], |ui| {
                item_menu(ui, show, state, &mut Vec::new(), index, &mut None, &mut SongAsks::default());
            });
            output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut said));
            output.drop_without_applying_deltas();
            said
        };
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("One", "Words\n"))]);
        let mut state = HomeState { song_keys: vec!["one".to_owned()], ..HomeState::default() };
        let picture = sp_model::Uuid::new_v4();
        state.services.list[0].items = vec![
            Item::song("one", "One"),
            Item::Media { id: picture, name: "Welcome.png".to_owned() },
            Item::Header { name: "Worship".to_owned() },
        ];
        let song = drawn_words(&mut state, &show, 0);
        assert_eq!(song[..2], ["Add Slide", "Presentation"], "a song: Add Slide, then Presentation ▸");
        let media = drawn_words(&mut state, &show, 1);
        assert_eq!(media[0], "Play on Announcements Layer");
        assert!(!media.iter().any(|words| words == "Add Slide" || words == "Presentation"));
        // Its file can be shown while the bin has it, and nothing can for what has none.
        let shows_file = |said: &[String]| said.iter().any(|words| words == file_window::label());
        assert!(!shows_file(&media), "not in the bin: {media:?}");
        let mut with_picture = Show::new(show.presentations().to_vec());
        with_picture.add_media(sp_model::MediaItem {
            id: picture,
            ..sp_model::MediaItem::new("Welcome.png".into(), "/m/Welcome.png".into())
        });
        let media = drawn_words(&mut state, &with_picture, 1);
        assert_eq!(media[1], file_window::label(), "after the Announcements layer's row");
        let header = drawn_words(&mut state, &show, 2);
        assert_eq!(header, ["Rename", "Move Up", "Move Down", "Remove from Playlist"]);
        // With several picked, the clicked one among them, the menu acts on them all.
        state.item_picks.places = vec![2, 1];
        state.item_picks.made_in(&state.services);
        let header = drawn_words(&mut state, &show, 2);
        assert_eq!(header, ["Rename", "Move 2 Up", "Move 2 Down", "Remove 2 Items from Playlist"]);
        let song = drawn_words(&mut state, &show, 0);
        assert!(song.iter().any(|words| words == "Move Up"), "not among them: just it {song:?}");
    }

    /// A media playlist item's Play on Announcements Layer is greyed when the playlist has
    /// nothing to play: every item switched off counts, as in the media strip's menu.
    #[test]
    fn a_media_playlist_with_every_item_off_has_nothing_to_play() {
        let bin = vec![
            sp_model::MediaItem::new("Red.png".to_owned(), "/m/Red.png".into()),
            sp_model::MediaItem::new("Blue.png".to_owned(), "/m/Blue.png".into()),
        ];
        let mut playlist = crate::media::Playlist::new("Loop".to_owned());
        playlist.files = vec!["/m/Red.png".into(), "/m/Blue.png".into()];
        let id = playlist.id;
        let mut state = HomeState { media_playlists: vec![playlist], ..HomeState::default() };
        assert!(!playlist_has_nothing_on(&state, &bin, id));
        state.media_playlists[0].set_off(std::path::Path::new("/m/Red.png"), true);
        assert!(!playlist_has_nothing_on(&state, &bin, id), "Blue is still on");
        state.media_playlists[0].set_off(std::path::Path::new("/m/Blue.png"), true);
        assert!(playlist_has_nothing_on(&state, &bin, id), "every item off");
        assert!(playlist_has_nothing_on(&state, &[], id), "none of them in the bin");
        assert!(playlist_has_nothing_on(&state, &bin, sp_model::Uuid::new_v4()), "a playlist deleted since");
    }

    #[test]
    fn the_song_picker_marks_songs_in_this_playlist_and_a_placeholder_takes_one_again() {
        use crate::service::Item;
        let titles = ["One", "Two", "Three"];
        let show =
            Show::new(titles.iter().map(|title| Arc::new(sp_model::parse_song_text(title, "Words\n"))).collect());
        let mut state = HomeState {
            song_keys: titles.iter().map(|title| title.to_lowercase()).collect(),
            playlist_open: true,
            ..HomeState::default()
        };
        state.services.list[0].items = vec![Item::song("two", "Two"), Item::Placeholder { name: "Sermon".to_owned() }];
        // The picker (A Presentation, Fill from the Library) marks Two, which the playlist has.
        let ctx = styled();
        let output = drawn(&ctx, vec![], |ui| {
            song_picker(ui, &show, &mut state);
        });
        let mut said = Vec::new();
        fn words(shape: &egui::Shape, into: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => into.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| words(shape, into)),
                _ => {}
            }
        }
        output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut said));
        output.drop_without_applying_deltas();
        assert_eq!(said.iter().filter(|words| *words == "In this playlist").count(), 1, "{said:?}");
        let two = said.iter().position(|words| words == "Two").expect("Two is offered");
        assert_eq!(said[two + 1], "In this playlist", "beside Two: {said:?}");
        // Fill from the Library: Two, which the playlist has already, goes into the placeholder all
        // the same (sung again), and is opened; the one there stays, and a quiet notice says so.
        let mut commands = Vec::new();
        carry_out_item_ask(&show, &mut state, &mut commands, ItemAsk::Fill(1, 1));
        assert_eq!(state.services.front().items, [Item::song("two", "Two"), Item::song("two", "Two")]);
        assert_eq!((state.services.chosen, commands), (Some(1), vec![Command::Select(1)]));
        assert!(state.notices.refused().is_none());
        assert_eq!(state.notices.take_newest().as_deref(), Some("Added Two to Service again."));
        // Another song fills a placeholder, and is opened, with nothing said.
        state.services.list[0].items.push(Item::Placeholder { name: "Closing".to_owned() });
        let mut commands = Vec::new();
        carry_out_item_ask(&show, &mut state, &mut commands, ItemAsk::Fill(2, 2));
        assert_eq!(state.services.front().items[2], Item::song("three", "Three"));
        assert_eq!((state.services.chosen, commands), (Some(2), vec![Command::Select(2)]));
        assert!(state.notices.newest().is_none());
    }

    /// The picker searches as the find box does, on a thread of its own: the songs there were stay
    /// until the newest come, and a press takes the song it was made on.
    #[test]
    fn the_song_picker_finds_songs_by_their_words_and_keeps_its_rows_under_a_press() {
        let songs = [("One", "Alpha\n"), ("Two", "The river of\nthe morning\n"), ("Morning river", "Omega\n")];
        let show =
            Show::new(songs.iter().map(|(title, words)| Arc::new(sp_model::parse_song_text(title, words))).collect());
        let mut state =
            HomeState { song_keys: ["one", "two", "three"].map(str::to_owned).to_vec(), ..HomeState::default() };
        let ctx = styled();
        let mut picked = None;
        let mut frame = |state: &mut HomeState, typed: &str, events: Vec<Event>| {
            let output = drawn(&ctx, events, |ui| {
                let id = ui.make_persistent_id("song picker");
                ui.data_mut(|data| data.insert_temp(id, typed.to_owned()));
                picked = song_picker(ui, &show, state);
            });
            output.drop_without_applying_deltas();
            picked
        };
        frame(&mut state, "", vec![]);
        assert_eq!(state.song_picker.found, [(0, 0, None), (1, 0, None), (2, 0, None)]);
        // Typed: looked for on the picker's thread, the songs there were still listed.
        let mut answer = state.song_picker.finder.hold_worker();
        frame(&mut state, "river morning", vec![]);
        assert!(state.song_picker.waiting && state.song_picker.found.len() == 3);
        // Pressed on the first song; the answer comes before the button is let go.
        let at = state.song_picker.place.expect("drawn").left_top() + vec2(8.0, 8.0);
        let [moved, down, up, _] = click_frames(at, PointerButton::Primary);
        frame(&mut state, "river morning", moved);
        frame(&mut state, "river morning", down);
        answer();
        frame(&mut state, "river morning", vec![]);
        assert_eq!(state.song_picker.found.len(), 3, "the songs stay under the press");
        assert_eq!(frame(&mut state, "river morning", up), Some(0), "the song pressed");
        // Then the best first, each once, the other with the line that was found.
        frame(&mut state, "river morning", vec![]);
        assert_eq!(state.song_picker.found, [(2, 0, None), (1, 0, Some("The river of".to_owned()))]);
        assert!(!state.song_picker.waiting);
    }

    #[test]
    fn the_song_picker_lists_a_title_with_the_words_together_before_all_with_only_their_letters() {
        let titles = (1..=45).map(|n| format!("{n}. The God of Love")).chain(["52. O God, Our Help".to_owned()]);
        let show = Show::new(titles.map(|title| Arc::new(sp_model::parse_song_text(&title, "Words\n"))).collect());
        let mut state = HomeState { song_keys: (0..46).map(|n| n.to_string()).collect(), ..HomeState::default() };
        let output = drawn(&styled(), vec![], |ui| {
            let id = ui.make_persistent_id("song picker");
            ui.data_mut(|data| data.insert_temp(id, "o god".to_owned()));
            song_picker(ui, &show, &mut state);
        });
        output.drop_without_applying_deltas();
        assert_eq!(state.song_picker.found.len(), crate::home::SongPicker::LISTED);
        assert_eq!(state.song_picker.found[0], (45, 0, None));
    }

    #[test]
    fn a_duplicate_goes_beside_its_original_in_the_list_its_libraries_and_the_playlist() {
        use crate::service::Item;
        // One, Two and Three, and Two's copy made last (at the end of the show).
        let titles = ["One", "Two", "Three", "Two copy"];
        let show =
            Show::new(titles.iter().map(|title| Arc::new(sp_model::parse_song_text(title, "Words\n"))).collect());
        let mut state = HomeState {
            song_keys: titles[..3].iter().map(|title| title.to_lowercase()).collect(),
            playlist_open: true,
            ..HomeState::default()
        };
        let mut library = crate::libraries::Library::new("Hymns".to_owned());
        library.songs = vec!["three".to_owned(), "two".to_owned(), "one".to_owned()];
        state.libraries = vec![library, crate::libraries::Library::new("Other".to_owned())];
        state.services.list[0].items =
            vec![Item::song("one", "One"), Item::song("two", "Two"), Item::song("three", "Three")];
        // Two's item is shown in a theme version: so is its copy's.
        let lower = crate::service::ShowWith { version: sp_model::Uuid::new_v4(), keep: false };
        if let Some(show_with) = state.services.list[0].items[1].show_with_mut() {
            *show_with = Some(lower);
        }
        state.song_keys.push("two copy".to_owned());
        // Three on screen, from its item, under the new one.
        state.live_item = Some(2);
        assert!(state.copy_beside(1, 3, "two copy", Some(1), "Two copy", false), "not on screen: it opens");
        assert_eq!(state.live_item, Some(3), "Three, on screen, is known where it is now");
        // Next in the song list, as long as it is in its own order.
        assert_eq!(song_list(&show, &state, None).shown, [0, 1, 3, 2]);
        state.song_order = crate::kept::SongOrder::AZ;
        assert_eq!(song_list(&show, &state, None).shown, [0, 2, 1, 3], "A to Z sorts it with the rest");
        state.song_order = crate::kept::SongOrder::Listed;
        // In the library it is in, just after it; not in the other.
        assert_eq!(state.libraries[0].songs, ["three", "two", "two copy", "one"]);
        assert!(state.libraries[1].songs.is_empty() && state.libraries_changed);
        // Listed there in the library's own order: Three, Two, its copy, One.
        assert_eq!(song_list(&show, &state, Some(&state.libraries[0])).shown, [2, 1, 3, 0]);
        // A new item just after Two's, open, so the left column stays on the playlist.
        let names: Vec<&str> = state.services.front().items.iter().map(Item::title).collect();
        assert_eq!(names, ["One", "Two", "Two copy", "Three"]);
        assert_eq!(state.services.chosen, Some(2));
        assert_eq!(state.services.front().items[2].show_with(), Some(lower), "in the same version");
        // From the item on screen (Two's again): its copy goes in just after it, unopened, and
        // Two's item stays the open one.
        state.services.chosen = Some(1);
        state.live_item = Some(1);
        state.song_keys.push("two copy 2".to_owned());
        assert!(!state.copy_beside(1, 4, "two copy 2", Some(1), "Two copy", true), "on screen: it doesn't open");
        assert_eq!(state.live_item, Some(1), "Two's item, on screen above its copy, is still itself");
        let names: Vec<&str> = state.services.front().items.iter().map(Item::title).collect();
        assert_eq!(names, ["One", "Two", "Two copy", "Two copy", "Three"]);
        assert_eq!(state.services.chosen, Some(1));
        assert_eq!(state.services.front().items[2].show_with(), Some(lower));
    }

    #[test]
    fn with_several_picked_move_and_add_act_on_them_all() {
        use crate::service::Item;
        let titles = ["One", "Two", "Three", "Four"];
        let show =
            Show::new(titles.iter().map(|title| Arc::new(sp_model::parse_song_text(title, "Words\n"))).collect());
        let mut state = HomeState {
            song_keys: titles.iter().map(|title| title.to_lowercase()).collect(),
            playlist_open: true,
            ..HomeState::default()
        };
        state.services.list[0].items = titles.iter().map(|title| Item::song(title.to_lowercase(), *title)).collect();
        let names = |state: &HomeState, at: usize| -> Vec<String> {
            state.services.list[at].items.iter().map(|item| item.title().to_owned()).collect()
        };
        // Two and Four picked: Move 2 Up takes both one place up, and they stay picked.
        state.item_picks.places = vec![1, 3];
        state.item_picks.made_in(&state.services);
        carry_out_item_ask(&show, &mut state, &mut Vec::new(), ItemAsk::Earlier(3));
        assert_eq!(names(&state, 0), ["Two", "One", "Four", "Three"]);
        assert_eq!(state.item_picks.places, [0, 2]);
        // Song ▸ Add to Playlist from one of them adds every picked song, in order.
        state.services.list.push(crate::service::Service {
            name: "Evening".to_owned(),
            items: Vec::new(),
            uids: Default::default(),
            origin: None,
        });
        assert_eq!(songs_menu_adds(&show, &state, 3, Some(2)), [1, 3], "Two and Four");
        assert_eq!(songs_menu_adds(&show, &state, 0, Some(1)), [0], "One isn't picked: just it");
        SongAsks { add_to: Some((vec![1, 3], Some(1))), ..SongAsks::default() }.carry_out(&show, &mut state);
        assert_eq!(names(&state, 1), ["Two", "Four"]);
        let said = state.notices.take_newest();
        assert_eq!(said.as_deref(), Some("Added 2 presentations to Evening."), "out of sight, so it says where");
        // In a library: the songs picked with the one clicked; Add to the playlist in front puts
        // them after the open item, the last of them opened, and says nothing while it is listed.
        state.picked_songs = vec![2, 0];
        assert_eq!(songs_menu_adds(&show, &state, 2, None), [2, 0]);
        state.services.list[1].items.clear();
        state.services.show(1);
        state.services.list[1].items = vec![Item::song("four", "Four"), Item::song("two", "Two")];
        state.services.chosen = Some(0);
        SongAsks { add: vec![2, 0], ..SongAsks::default() }.carry_out(&show, &mut state);
        assert_eq!(names(&state, 1), ["Four", "Three", "One", "Two"]);
        assert_eq!(state.services.chosen, Some(2));
        assert!(
            state.notices.refused().is_none() && state.notices.newest().is_none(),
            "added where it is seen: nothing said"
        );
        // Out of sight (the library listed), one there already goes in again, after the open
        // item, and a quiet notice says so: never a refusal.
        state.playlist_open = false;
        SongAsks { add: vec![1], ..SongAsks::default() }.carry_out(&show, &mut state);
        assert_eq!(names(&state, 1), ["Four", "Three", "One", "Two", "Two"]);
        assert!(state.notices.refused().is_none());
        assert_eq!(state.notices.take_newest().as_deref(), Some("Added Two to Evening again."));
        // Several, some of them there already: where they went, and how many were there.
        SongAsks { add: vec![0, 2], ..SongAsks::default() }.carry_out(&show, &mut state);
        assert_eq!(names(&state, 1), ["Four", "Three", "One", "Two", "One", "Three", "Two"]);
        assert_eq!(
            state.notices.take_newest().as_deref(),
            Some("Added 2 presentations to Evening. 2 of those added were already in Evening.")
        );
    }

    fn press(at: egui::Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    /// The video's row as the tests draw it, at (20, 20), and its box under it.
    const TEST_VIDEO_ROW: Rect = Rect { min: pos2(20.0, 20.0), max: pos2(336.0, 50.0) };

    fn test_video_box(video: &crate::home::VideoLive) -> Rect {
        Rect::from_min_size(pos2(20.0, 50.0), vec2(316.0, video_fold_height(video, VideoBoxForm::Design)))
    }

    /// Runs the video's row and its box through frames of input, and returns what each frame
    /// asked of the video.
    fn video_frames(video: &crate::home::VideoLive, frames: &[Vec<Event>]) -> Vec<Option<crate::home::VideoRequest>> {
        let ctx = egui::Context::default();
        let mut asked = Vec::new();
        for (n, events) in frames.iter().enumerate() {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
                time: Some(n as f64 * 0.1),
                events: events.clone(),
                ..RawInput::default()
            };
            let mut this = None;
            let output = ctx.run_ui(input, |ui| {
                let transport = video_row(ui, video, TEST_VIDEO_ROW);
                this = video_controls(ui, video, 100, test_video_box(video), VideoBoxForm::Design).or(transport);
            });
            output.drop_without_applying_deltas();
            asked.push(this);
        }
        asked
    }

    /// Where a part of the video's row or box is as [`video_frames`] draws them: `name` is its id
    /// in the row ("video play", "video bar", "video sound", "video volume") or in the box (a
    /// key's words, as "STOP" or "START HERE", or "video points reset").
    fn video_place(video: &crate::home::VideoLive, name: &str) -> Rect {
        video_drawn(video, name).unwrap_or_else(|| panic!("{name} is drawn"))
    }

    /// Where [`video_place`] finds `name`, if it is drawn.
    fn video_drawn(video: &crate::home::VideoLive, name: &str) -> Option<Rect> {
        let ctx = egui::Context::default();
        let mut ids = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
            ..RawInput::default()
        };
        let output = ctx.run_ui(input, |ui| {
            video_row(ui, video, TEST_VIDEO_ROW);
            video_controls(ui, video, 100, test_video_box(video), VideoBoxForm::Design);
            ids = Some((ui.scope_id().with(name), ui.scope_id().with("video fold").with(name)));
        });
        output.drop_without_applying_deltas();
        let (in_row, in_box) = ids.expect("drawn");
        [in_row, in_box, egui::Id::unique(name)]
            .into_iter()
            .find_map(|id| ctx.read_response(id))
            .map(|drawn| drawn.rect)
    }

    /// A click (pointer moved there, pressed, let go) at `at`, and the first thing it asked.
    fn video_click(video: &crate::home::VideoLive, at: egui::Pos2) -> Option<crate::home::VideoRequest> {
        let frames = [vec![Event::PointerMoved(at)], vec![press(at, true)], vec![press(at, false)], vec![]];
        video_frames(video, &frames).into_iter().flatten().last()
    }

    /// Where the groove puts `fraction` of the way along it: its cap stays between its ends.
    fn on_the_groove(bar: Rect, fraction: f32) -> egui::Pos2 {
        pos2(kit::fader_x(bar, fraction, kit::FADER_CAP), bar.center().y)
    }

    fn seek_near(asked: Option<crate::home::VideoRequest>, to: f64) -> bool {
        matches!(asked, Some(crate::home::VideoRequest::Seek(at)) if (at - to).abs() < 0.05)
    }

    #[test]
    fn the_playhead_follows_a_drag_and_the_video_goes_where_it_is_let_go() {
        use crate::home::VideoRequest;
        let video = crate::home::VideoLive {
            position: 58.0,
            duration: Some(100.0),
            looping: false,
            end_action: sp_model::VideoEnd::Stop,
            ..announced_video("Walk-in")
        };
        let bar = video_place(&video, "video bar");
        let (from, on, to) = (on_the_groove(bar, 0.3), on_the_groove(bar, 0.45), on_the_groove(bar, 0.6));
        // A drag along the bar, in the middle of the row's height.
        let frames = vec![
            vec![Event::PointerMoved(from)],
            vec![press(from, true)],
            vec![Event::PointerMoved(on)],
            vec![Event::PointerMoved(to)],
            vec![press(to, false)],
            vec![],
        ];
        let asked = video_frames(&video, &frames);
        let scrubs: Vec<f64> =
            asked.iter().filter_map(|a| if let Some(VideoRequest::Scrub(at)) = a { Some(*at) } else { None }).collect();
        assert!(!scrubs.is_empty(), "a drag along the bar scrubs: {asked:?}");
        let landed = asked.iter().find_map(|a| if let Some(VideoRequest::Seek(at)) = a { Some(*at) } else { None });
        let landed = landed.expect("letting go goes there");
        assert!(scrubs.windows(2).all(|w| w[0] < w[1]), "dragging right moves on: {scrubs:?}");
        assert!((scrubs[0] - 30.0).abs() < 0.05, "the press itself goes there: {scrubs:?}");
        assert!((landed - 60.0).abs() < 0.05, "{landed} after {scrubs:?}");
    }

    /// The owner, 10 December: dragging the place in the video, its cap didn't follow the
    /// pointer. From the press it is where the pointer is, in that same frame and before any
    /// drag is decided, and goes with the pointer however little it moves; let go, the video goes
    /// there and the cap is where the player says it is. It needs no new picture of the video,
    /// only the pointer's own frames; the wheel over it does nothing, as over the design's range.
    #[test]
    fn the_videos_cap_is_under_the_pointer_from_the_press_and_where_the_player_is_after() {
        use crate::home::VideoRequest;
        let mut video = crate::home::VideoLive {
            position: 20.0,
            duration: Some(100.0),
            looping: false,
            end_action: sp_model::VideoEnd::Stop,
            ..announced_video("Walk-in")
        };
        let bar = video_place(&video, "video bar");
        let ctx = egui::Context::default();
        // One frame at `time`: what it asked, and where the cap was drawn (its black edge, the
        // one 12 × 18 black shape, with its soft edge half a pixel round it).
        let frame = |video: &crate::home::VideoLive, events: Vec<Event>, time: f64| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
                time: Some(time),
                events,
                ..RawInput::default()
            };
            let mut asked = None;
            let output = ctx.run_ui(input, |ui| asked = video_row(ui, video, TEST_VIDEO_ROW));
            let caps: Vec<f32> = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Mesh(edge)
                        if edge.vertices.first().is_some_and(|face| face.color == Color32::BLACK)
                            && (edge.calc_bounds().size() - vec2(13.0, 19.0)).length() < 0.01 =>
                    {
                        Some(edge.calc_bounds().center().x)
                    }
                    _ => None,
                })
                .collect();
            output.drop_without_applying_deltas();
            assert_eq!(caps.len(), 1, "one cap: {caps:?}");
            (asked, caps[0])
        };
        // To the nearest pixel: the cap is drawn on whole pixels.
        let near = |x: f32, at: egui::Pos2| (x - at.x).abs() <= 0.5;
        let player = on_the_groove(bar, 0.2);
        let there = on_the_groove(bar, 0.7);
        let a_little_on = there + vec2(2.0, 0.0);
        let (asked, cap) = frame(&video, vec![Event::PointerMoved(there)], 0.1);
        assert!(asked.is_none() && near(cap, player), "pointed at: {asked:?} {cap}");
        let (asked, cap) = frame(&video, vec![press(there, true)], 0.2);
        assert!(near(cap, there), "pressed, the cap is under the pointer at once: {cap} {there:?}");
        assert!(matches!(asked, Some(VideoRequest::Scrub(at)) if (at - 70.0).abs() < 0.05), "{asked:?}");
        let (asked, cap) = frame(&video, vec![Event::PointerMoved(a_little_on)], 0.3);
        assert!(near(cap, a_little_on), "moved less than a drag needs, it still follows: {cap}");
        assert!(matches!(asked, Some(VideoRequest::Scrub(at)) if at > 70.0), "{asked:?}");
        let (asked, cap) = frame(&video, vec![], 0.4);
        assert!(asked.is_none() && near(cap, a_little_on), "held still: {asked:?} {cap}");
        let (asked, cap) = frame(&video, vec![press(a_little_on, false)], 0.5);
        let landed = match asked {
            Some(VideoRequest::Seek(at)) => at,
            other => panic!("let go, the video goes there: {other:?}"),
        };
        assert!(near(cap, a_little_on));
        // Then the cap is where the player says it is.
        let (asked, cap) = frame(&video, vec![], 0.6);
        assert!(asked.is_none() && near(cap, player), "{asked:?} {cap}");
        video.position = landed;
        let (_, cap) = frame(&video, vec![], 0.7);
        assert!(near(cap, a_little_on), "{cap}");
        // Pressed and held still for long with nothing drawn in between, then let go (neither a
        // click nor a drag by then): the video still goes there.
        let held = on_the_groove(bar, 0.4);
        frame(&video, vec![Event::PointerMoved(held)], 0.8);
        let (asked, _) = frame(&video, vec![press(held, true)], 0.9);
        assert!(matches!(asked, Some(VideoRequest::Scrub(_))), "{asked:?}");
        let (asked, _) = frame(&video, vec![press(held, false)], 3.0);
        assert!(seek_near(asked, 40.0), "{asked:?}");
        // The wheel over the groove asks nothing and moves nothing.
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -120.0),
            modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        };
        let (asked, cap) = frame(&video, vec![wheel], 3.1);
        assert!(asked.is_none() && near(cap, a_little_on), "{asked:?} {cap}");
    }

    /// As a range's thumb: pressed on the cap itself, a fader of the video's stays where it is
    /// until the pointer moves, and a click there asks nothing; moved, the cap's middle goes
    /// under the pointer, and the video or its level goes there.
    #[test]
    fn a_press_on_a_video_faders_cap_moves_it_only_when_the_pointer_moves() {
        use crate::home::VideoRequest;
        let video = crate::home::VideoLive {
            position: 20.0,
            duration: Some(100.0),
            looping: false,
            end_action: sp_model::VideoEnd::Stop,
            ..announced_video("Walk-in")
        };
        let drag = |from: egui::Pos2, to: egui::Pos2| {
            let frames = [
                vec![Event::PointerMoved(from)],
                vec![press(from, true)],
                vec![Event::PointerMoved(to)],
                vec![press(to, false)],
                vec![],
            ];
            video_frames(&video, &frames)
        };
        // A tap: pressed and let go in one frame.
        let tap = |at: egui::Pos2| {
            video_frames(&video, &[vec![Event::PointerMoved(at)], vec![press(at, true), press(at, false)], vec![]])
        };
        let bar = video_place(&video, "video bar");
        let on_cap = on_the_groove(bar, 0.2) + vec2(4.0, 0.0);
        assert_eq!(video_click(&video, on_cap), None, "a click on the cap asks nothing");
        assert!(tap(on_cap).iter().all(Option::is_none), "nor a tap");
        let moved = on_cap + vec2(10.0, 0.0);
        let asked = drag(on_cap, moved);
        assert_eq!(asked[1], None, "pressed on the cap, it stays: {asked:?}");
        let to = f64::from(kit::fader_fraction(bar, moved.x, kit::FADER_CAP)) * 100.0;
        assert!(matches!(asked[2], Some(VideoRequest::Scrub(at)) if (at - to).abs() < 0.05), "{asked:?}");
        assert!(seek_near(asked[3], to), "{asked:?}");
        // VOLUME, at 100: its cap at the groove's end.
        let volume = video_place(&video, "video volume");
        let on_cap = pos2(kit::fader_x(volume, 1.0, kit::FADER_CAP) - 4.0, volume.center().y);
        assert_eq!(video_click(&video, on_cap), None, "a click on the cap asks nothing");
        assert!(tap(on_cap).iter().all(Option::is_none), "nor a tap");
        let moved = on_cap - vec2(20.0, 0.0);
        let level = (kit::fader_fraction(volume, moved.x, kit::FADER_CAP) * 100.0).round() as u8;
        let asked = drag(on_cap, moved);
        assert_eq!(asked[1], None, "pressed on the cap, it stays: {asked:?}");
        assert_eq!(asked[2], Some(VideoRequest::Volume(level)), "{asked:?}");
    }

    /// On a touch screen a swipe that began on VOLUME, to scroll the box it is in, set the level
    /// where the finger came down, for every later video too. (Found by reading, after a tester's
    /// VOLUME stood at 0; whether it was this isn't known.) A swipe up or down moves nothing now,
    /// however it goes on; a finger that goes sideways, or taps, still sets the level, and the
    /// wheel never does.
    #[test]
    fn a_swipe_that_begins_on_a_video_fader_moves_nothing() {
        use crate::home::VideoRequest;
        let video = crate::home::VideoLive { duration: Some(100.0), ..announced_video("Walk-in") };
        // As the window system's touches reach the window: each with the pointer it stands for.
        let finger = |at: egui::Pos2, phase: egui::TouchPhase| {
            let touch =
                Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(1), phase, pos: at, force: None };
            match phase {
                egui::TouchPhase::Start => vec![touch, Event::PointerMoved(at), press(at, true)],
                egui::TouchPhase::Move => vec![touch, Event::PointerMoved(at)],
                _ => vec![touch, press(at, false), Event::PointerGone],
            }
        };
        let swipe = |way: &[egui::Pos2]| {
            let mut frames = vec![vec![], finger(way[0], egui::TouchPhase::Start)];
            frames.extend(way[1..].iter().map(|at| finger(*at, egui::TouchPhase::Move)));
            frames.extend([finger(way[way.len() - 1], egui::TouchPhase::End), vec![]]);
            video_frames(&video, &frames)
        };
        for name in ["video volume", "video bar"] {
            let from = on_the_groove(video_place(&video, name), 0.3);
            for down in [-1.0, 1.0] {
                let way = [vec2(0.0, 0.0), vec2(1.0, 4.0 * down), vec2(3.0, 30.0 * down), vec2(80.0, 40.0 * down)];
                let asked = swipe(&way.map(|by| from + by));
                assert!(asked.iter().all(Option::is_none), "{name}, {down}: {asked:?}");
            }
        }
        let volume = video_place(&video, "video volume");
        let (from, to) = (on_the_groove(volume, 0.3), on_the_groove(volume, 0.6));
        let asked = swipe(&[from, to]);
        assert_eq!(asked[1], None, "it may be a swipe yet: {asked:?}");
        assert_eq!(asked[2], Some(VideoRequest::Volume(60)), "sideways, the cap follows: {asked:?}");
        let asked: Vec<_> = swipe(&[from]).into_iter().flatten().collect();
        assert_eq!(asked, [VideoRequest::Volume(30)], "a tap, once it is lifted");
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -120.0),
            modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        };
        let asked = video_frames(&video, &[vec![], vec![Event::PointerMoved(from)], vec![wheel], vec![]]);
        assert!(asked.iter().all(Option::is_none), "the wheel: {asked:?}");
    }

    /// The groove held, then its row gone (the video ended with CLEAR or NEXT, cleared from a
    /// phone or a key, Identify on) and let go of meanwhile: the next video whose row is drawn
    /// is not sent to the old video's place, nor when another press is let go in its first frame.
    #[test]
    fn a_groove_held_as_its_row_goes_sends_no_later_video_to_its_place() {
        use crate::home::VideoRequest;
        let first = crate::home::VideoLive {
            position: 20.0,
            duration: Some(100.0),
            looping: false,
            end_action: sp_model::VideoEnd::Clear,
            ..announced_video("Walk-in")
        };
        let next = crate::home::VideoLive { position: 0.0, duration: Some(30.0), ..announced_video("Offering") };
        let bar = video_place(&first, "video bar");
        let ctx = egui::Context::default();
        let mut time = 0.0;
        // One frame, with the row of `video` drawn or none: what it asked.
        let mut frame = |video: Option<&crate::home::VideoLive>, events: Vec<Event>| {
            time += 0.1;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
                time: Some(time),
                events,
                ..RawInput::default()
            };
            let mut asked = None;
            let output = ctx.run_ui(input, |ui| {
                if let Some(video) = video {
                    asked = video_row(ui, video, TEST_VIDEO_ROW);
                }
            });
            output.drop_without_applying_deltas();
            asked
        };
        let there = on_the_groove(bar, 0.7);
        let elsewhere = pos2(380.0, 280.0);
        for other_press_let_go_as_it_comes in [false, true] {
            assert!(frame(Some(&first), vec![Event::PointerMoved(there)]).is_none());
            let asked = frame(Some(&first), vec![press(there, true)]);
            assert!(matches!(asked, Some(VideoRequest::Scrub(at)) if (at - 70.0).abs() < 0.05), "{asked:?}");
            // The video goes, the button still down; it is let go with no row drawn.
            frame(None, vec![]);
            frame(None, vec![press(there, false)]);
            let mut first_frame = vec![];
            if other_press_let_go_as_it_comes {
                frame(None, vec![Event::PointerMoved(elsewhere), press(elsewhere, true)]);
                first_frame.push(press(elsewhere, false));
            }
            let asked = frame(Some(&next), first_frame);
            assert!(asked.is_none(), "the next video stays where it is ({other_press_let_go_as_it_comes}): {asked:?}");
            assert!(frame(Some(&next), vec![]).is_none());
        }
        // Held and let go with the row drawn, it still goes there.
        let held = on_the_groove(bar, 0.4);
        frame(Some(&first), vec![Event::PointerMoved(held)]);
        frame(Some(&first), vec![press(held, true)]);
        assert!(seek_near(frame(Some(&first), vec![press(held, false)]), 40.0));
    }

    /// The parts clipped from the groove's outline (its hatching's stripes) have no side of no
    /// length, which would leave a soft edge with no direction.
    #[test]
    fn the_grooves_clipped_parts_have_no_repeated_points() {
        let groove = Rect::from_min_size(pos2(10.0, 10.0), vec2(140.0, 6.0));
        let lone = |points: &[egui::Pos2]| {
            points.len() < 2 || (0..points.len()).all(|at| points[at].distance(points[(at + 1) % points.len()]) >= 0.01)
        };
        let outline = crate::home::settings::parts::rounded_outline(groove, 3.0);
        for x in [10.0, 13.0, 80.0, 147.0, 150.0] {
            let left = clip_outline(&outline, |at| x - at.x);
            let right = clip_outline(&outline, |at| at.x - x);
            assert!(lone(&left) && lone(&right), "{x}: {left:?} {right:?}");
        }
        let band = clip_outline(&clip_outline(&outline, |at| at.y - 10.0), |at| 11.0 - at.y);
        assert!(lone(&band) && band.len() >= 4, "{band:?}");
    }

    #[test]
    fn the_videos_keys_ask_for_what_they_say() {
        use crate::home::VideoRequest;
        let video = crate::home::VideoLive {
            duration: Some(100.0),
            looping: false,
            end_action: sp_model::VideoEnd::Stop,
            ..announced_video("Walk-in")
        };
        let click = |name: &str| video_click(&video, video_place(&video, name).center());
        assert_eq!(click("video play"), Some(VideoRequest::TogglePause));
        assert_eq!(click("START"), Some(VideoRequest::Restart));
        assert_eq!(click("+10 S"), Some(VideoRequest::Seek(15.0)));
        assert_eq!(click("−10 S"), Some(VideoRequest::Seek(0.0)));
        assert_eq!(click("+1 S"), Some(VideoRequest::Seek(6.0)));
        assert_eq!(click("LOOP"), Some(VideoRequest::EndAction(sp_model::VideoEnd::Loop)));
        assert_eq!(click("CLEAR"), Some(VideoRequest::EndAction(sp_model::VideoEnd::Clear)));
        assert_eq!(click("video sound"), Some(VideoRequest::Muted(true)));
        assert_eq!(click("START HERE"), Some(VideoRequest::MarkStart));
        assert_eq!(click("END HERE"), Some(VideoRequest::MarkEnd));
        assert!(seek_near(click("video bar"), 50.0));
    }

    /// The box as the design has it: its six rows in 189 points (and a line more while a point is set), its keys 26 tall, AT THE END
    /// left out while a media playlist decides how the video ends, and the keys of a row in one
    /// line inside the box.
    #[test]
    fn the_videos_box_has_the_designs_rows() {
        let mut video = crate::home::VideoLive { duration: Some(100.0), ..announced_video("Walk-in") };
        assert_eq!(video_fold_height(&video, VideoBoxForm::Design), 189.0);
        let inside = test_video_box(&video).shrink(VIDEO_FOLD_PADDING);
        let rows: Vec<Vec<&str>> = vec![
            vec!["STOP", "CLEAR", "LOOP", "NEXT"],
            vec!["START", "−10 S", "−1 S", "+1 S", "+10 S"],
            vec!["START HERE", "END HERE"],
        ];
        for keys in &rows {
            let places: Vec<Rect> = keys.iter().map(|key| video_place(&video, key)).collect();
            for place in &places {
                assert!(inside.contains_rect(*place), "{place:?} inside {inside:?}");
                assert_eq!(place.min.y, places[0].min.y, "{keys:?} on one line");
                assert_eq!(place.height(), 26.0 + kit::Key::small().depth, "{keys:?}");
            }
            assert!(places.windows(2).all(|two| two[1].min.x > two[0].max.x), "{keys:?} side by side");
        }
        // Each row of keys reaches the box's right inside edge, and JUMP's START is a little
        // wider than a step (the keys' widths otherwise follow the computer's fixed-width font).
        for keys in &rows {
            let last = video_place(&video, keys[keys.len() - 1]);
            assert!((last.max.x - inside.max.x).abs() < 0.01, "{keys:?} end at {last:?}");
        }
        let (start, step) = (video_place(&video, "START").width(), video_place(&video, "+1 S").width());
        assert!(start > step, "{start} {step}");
        // The whole video again, in words on a line of its own, only while a point is set.
        assert!(video_drawn(&video, "video points reset").is_none());
        let ends_here = video_place(&video, "END HERE");
        video.settings.ends_at = Some(50.0);
        assert_eq!(video_fold_height(&video, VideoBoxForm::Design), 189.0 + 7.0 + 28.0);
        let whole = video_place(&video, "video points reset");
        assert_eq!(video_place(&video, "END HERE"), ends_here, "nothing in the box moves for it");
        assert_eq!((whole.min.x, whole.max.x), (inside.min.x, inside.max.x));
        assert!(
            whole.min.y > ends_here.max.y && test_video_box(&video).shrink(VIDEO_FOLD_PADDING).contains_rect(whole)
        );
        video.settings.ends_at = None;
        video.in_playlist = true;
        assert_eq!(video_fold_height(&video, VideoBoxForm::Design), 189.0 - 28.0 - 7.0);
        assert!(video_drawn(&video, "STOP").is_none(), "no AT THE END in a media playlist");
        assert!(video_drawn(&video, "START").is_some());
    }

    /// VOLUME is one level for every video: moved on one video (on either layer), the next
    /// video shows it and plays at it, and it is kept with the app's settings (a file from
    /// before has none: 100).
    #[test]
    fn volume_is_one_level_that_the_next_video_keeps() {
        use crate::home::VideoRequest;
        let first = announced_video("Walk-in.mp4");
        let volume = video_place(&first, "video volume");
        let at = pos2(volume.min.x + volume.width() / 4.0, volume.center().y);
        let frames = [vec![Event::PointerMoved(at)], vec![press(at, true)], vec![press(at, false)], vec![]];
        let Some(Some(VideoRequest::Volume(level))) = video_frames(&first, &frames).into_iter().find(Option::is_some)
        else {
            panic!("VOLUME wasn't moved")
        };
        assert!(level < 100, "{level}");
        let mut state = HomeState { video_live: Some(first), ..HomeState::default() };
        RowVideo::Media.ask(&mut state, VideoRequest::Volume(level));
        assert_eq!((state.video_level, state.video_level_moved), (level, true));
        assert!(state.video_request.is_none(), "nothing asked of that video alone");
        // The next video, the box open: it shows the level.
        state.video_live = Some(announced_video("Sermon clip.mp4"));
        state.video_controls_open = true;
        let show = Show::new(Vec::new());
        let words = preview_frames(&show, &mut state, &[vec![], vec![], vec![], vec![], vec![]]);
        assert!(words.contains(&format!("{level}%")), "{words:?}");
        // Moved on the Announcements layer's video, it is the same level.
        RowVideo::Announcement.ask(&mut state, VideoRequest::Volume(30));
        assert_eq!(state.video_level, 30);
        assert!(state.announcement_video_request.is_none());
        assert_eq!(
            state.video_live.as_ref().map(|video| video.points_json(state.video_level)["volume"].clone()),
            Some(30.into())
        );
        // Kept with the settings.
        let prefs: crate::service::Prefs =
            serde_json::from_str(&serde_json::to_string(&state.prefs()).unwrap()).unwrap();
        assert_eq!(prefs.video_level, 30);
        let mut fresh = HomeState::default();
        fresh.apply_prefs(&prefs);
        assert_eq!(fresh.video_level, 30);
        let before: crate::service::Prefs = serde_json::from_str("{}").unwrap();
        fresh.apply_prefs(&before);
        assert_eq!(fresh.video_level, 100, "a file from before");
        fresh.apply_prefs(&crate::service::Prefs { video_level: 250, ..before });
        assert_eq!(fresh.video_level, 100);
    }

    /// Settings › Sound's Video sound row: its lamp, its name and what it is, and the level for
    /// all video, which moves with no video playing.
    #[test]
    fn settings_sound_sets_the_level_with_no_video_playing() {
        let ctx = egui::Context::default();
        let mut state = HomeState::default();
        let mut drawn = Vec::new();
        let at = pos2(470.0, 42.0);
        let frames = [vec![], vec![Event::PointerMoved(at)], vec![press(at, true)], vec![press(at, false)], vec![]];
        for (n, events) in frames.iter().enumerate() {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 200.0))),
                time: Some(n as f64 * 0.1),
                events: events.clone(),
                ..RawInput::default()
            };
            let output = ctx.run_ui(input, |ui| {
                let place = Rect::from_min_size(pos2(10.0, 10.0), vec2(600.0, 120.0));
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place));
                video_sound_settings(&mut ui, &mut state);
            });
            if n == 0 {
                fn words(shape: &egui::Shape, into: &mut Vec<String>) {
                    match shape {
                        egui::Shape::Text(text) => into.push(text.galley.text().to_owned()),
                        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| words(shape, into)),
                        _ => {}
                    }
                }
                output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut drawn));
            }
            output.drop_without_applying_deltas();
        }
        for word in ["Video sound", "A video on the screens", "100%"] {
            assert!(drawn.iter().any(|w| w == word), "{word}: {drawn:?}");
        }
        assert!(state.video_level < 100 && state.video_level_moved, "{}", state.video_level);
    }

    #[test]
    fn video_jumps_and_clicks_stay_between_the_points() {
        use crate::home::VideoRequest;
        let video = crate::home::VideoLive {
            duration: Some(100.0),
            position: 15.0,
            settings: sp_model::VideoSettings { starts_at: Some(12.0), ends_at: Some(20.0), ..Default::default() },
            ..announced_video("Walk-in")
        };
        let click = |name: &str| video_click(&video, video_place(&video, name).center());
        assert_eq!(click("−10 S"), Some(VideoRequest::Seek(12.0)));
        assert_eq!(click("+10 S"), Some(VideoRequest::Seek(20.0)));
        let bar = video_place(&video, "video bar");
        assert!(seek_near(video_click(&video, on_the_groove(bar, 0.0)), 12.0));
        assert!(seek_near(video_click(&video, on_the_groove(bar, 1.0)), 20.0));
        assert_eq!(click("video points reset"), Some(VideoRequest::ResetPoints));
        // A start point past its last picture holds nothing back.
        let video = crate::home::VideoLive { start_past: Some(12.0), ..video };
        assert_eq!(video_click(&video, video_place(&video, "−10 S").center()), Some(VideoRequest::Seek(5.0)));
    }

    #[test]
    fn video_time_left_changes_colour_at_thirty_and_ten_seconds_unless_looping() {
        for (left, expected) in [(30.001, SCREEN_DIM), (30.0, CARE), (10.001, CARE), (10.0, TALLY), (0.0, TALLY)] {
            assert_eq!(video_left_ink(Some(left), false, true), expected);
            assert_eq!(video_left_ink(Some(left), true, true), SCREEN_DIM);
            // Paused, it warns of nothing: as the design, only while it plays.
            assert_eq!(video_left_ink(Some(left), false, false), SCREEN_DIM);
        }
        assert_eq!(video_left_ink(None, false, true), SCREEN_DIM);
        assert_eq!(video_left_words(Some(41.2)), "-0:42");
        assert_eq!(video_left_words(None), "–");
    }

    #[test]
    fn the_video_handle_only_names_the_end_action_until_the_fold_is_opened() {
        let show = Show::new(Vec::new());
        let name = "A rather distinctive video.mp4";
        let mut state = HomeState { video_live: Some(announced_video(name)), ..Default::default() };
        let folded = preview_frames(&show, &mut state, &[vec![]]);
        assert!(folded.iter().any(|word| word == "VIDEO"));
        assert!(folded.iter().any(|word| word == "CONTROLS"));
        assert!(folded.iter().any(|word| word == "LOOPS"));
        assert!(folded.iter().any(|word| word == "·"));
        assert!(!folded.iter().any(|word| word.contains(name) || word == "FILE"));
        if let Some(video) = state.video_live.as_mut() {
            video.in_playlist = true;
        }
        let in_playlist = preview_frames(&show, &mut state, &[vec![]]);
        assert!(!in_playlist.iter().any(|word| word == "LOOPS"));
        state.video_controls_open = true;
        let open = preview_frames(&show, &mut state, &[vec![]]);
        assert!(open.iter().any(|word| word == "HIDE"));
        assert!(open.iter().any(|word| word == "FILE"));
        assert!(open.iter().any(|word| word.starts_with("A rat") && word.ends_with(".mp4")));
    }

    /// Draws the preview block, 320 wide and as tall as in a tall window, at (10, 10), with what
    /// `state` says plays, through frames of input, and returns the words drawn in the last one.
    fn preview_frames(show: &Show, state: &mut HomeState, frames: &[Vec<Event>]) -> Vec<String> {
        fn words(shape: &egui::Shape, into: &mut Vec<String>) {
            match shape {
                // As drawn: a line cut short ends in "…".
                egui::Shape::Text(text) => into.push(text.galley.rows.iter().map(|row| row.text()).collect()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| words(shape, into)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let block = Rect::from_min_size(pos2(10.0, 10.0), vec2(320.0, PREVIEW_HEIGHT + NEXT_LINE));
        let mut drawn = Vec::new();
        for (n, events) in frames.iter().enumerate() {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 700.0))),
                time: Some(n as f64 * 0.1),
                events: events.clone(),
                ..RawInput::default()
            };
            let preview = crate::home::Preview { amount: 1.0, ..Default::default() };
            let output = ctx.run_ui(input, |ui| {
                crate::quick_help::set_on(ui.ctx(), state.quick_help);
                preview_block(
                    ui,
                    show,
                    state,
                    &mut Vec::new(),
                    preview,
                    PreviewRoom::whole(block),
                    true,
                    kit::Pace::Lamp,
                )
            });
            drawn.clear();
            output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut drawn));
            output.drop_without_applying_deltas();
        }
        drawn
    }

    /// The words the preview block draws in one frame, each with where it stands.
    fn preview_placed(show: &Show, state: &mut HomeState) -> Vec<(String, egui::Pos2)> {
        fn words(shape: &egui::Shape, into: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::Shape::Text(text) => {
                    into.push((text.galley.rows.iter().map(|row| row.text()).collect(), text.pos));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| words(shape, into)),
                _ => {}
            }
        }
        // In the window's own faces, which the app carries: the same on every computer, and the
        // figure's width is the real one.
        let ctx = styled();
        let block = Rect::from_min_size(pos2(10.0, 10.0), vec2(320.0, PREVIEW_HEIGHT + NEXT_LINE));
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 700.0))),
            ..RawInput::default()
        };
        let preview = crate::home::Preview { amount: 1.0, ..Default::default() };
        let output = ctx.run_ui(input, |ui| {
            preview_block(ui, show, state, &mut Vec::new(), preview, PreviewRoom::whole(block), true, kit::Pace::Lamp)
        });
        let mut drawn = Vec::new();
        output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut drawn));
        output.drop_without_applying_deltas();
        drawn
    }

    /// A song whose first slide has two clicks (one brings a box, one takes it away); the second none.
    fn song_with_clicks() -> sp_model::Presentation {
        let mut song = sp_model::parse_song_text("Sermon slides", "[Verse 1]\nThe Lord\n\n[Verse 2]\nHe leadeth me\n");
        let build = sp_model::Build { on_click: true, ..sp_model::Build::of(sp_model::BuildEffect::Dissolve) };
        let words = &mut song.groups[0].slides[0].objects[0];
        (words.build_in, words.build_out) = (Some(build), Some(build));
        song
    }

    #[test]
    fn show_all_stands_beside_the_steps_while_some_are_left_and_moves_nothing() {
        use crate::i18n::{Language, with_language};
        fn words(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => {
                    let said = text.galley.rows.iter().map(|row| row.text()).collect();
                    into.push((said, Rect::from_min_size(text.pos, text.galley.size())));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| words(shape, into)),
                _ => {}
            }
        }
        // The key's place, the words with theirs, and what a click on the key asks for.
        let drawn = |show: &Show, narrow: bool, press: Option<Rect>| {
            let ctx = styled();
            let mut state = HomeState { next_line: Some("Next: step 2 of 2".to_owned()), ..HomeState::default() };
            let mut room = PreviewRoom::whole(Rect::from_min_size(
                pos2(10.0, 10.0),
                vec2(if narrow { 244.0 } else { 320.0 }, PREVIEW_HEIGHT + NEXT_LINE),
            ));
            room.narrow = narrow;
            let (mut key, mut said, mut asked) = (None, Vec::new(), Vec::new());
            let button = |at: Rect, pressed| Event::PointerButton {
                pos: at.center(),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let frames = match press {
                None => vec![vec![]],
                Some(at) => {
                    vec![
                        vec![],
                        vec![Event::PointerMoved(at.center())],
                        vec![button(at, true)],
                        vec![button(at, false)],
                    ]
                }
            };
            for (n, events) in frames.into_iter().enumerate() {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 700.0))),
                    time: Some(n as f64 * 0.1),
                    events,
                    ..RawInput::default()
                };
                let preview = crate::home::Preview { amount: 1.0, ..Default::default() };
                let output = ctx.run_ui(input, |ui| {
                    preview_block(ui, show, &mut state, &mut asked, preview, room, true, kit::Pace::Lamp);
                    key = ui.ctx().read_response(ui.scope_id().with("show all")).map(|response| response.rect);
                });
                said.clear();
                output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut said));
                output.drop_without_applying_deltas();
            }
            (key, said, asked)
        };
        for language in Language::ALL {
            with_language(language, || {
                for narrow in [false, true] {
                    let what = format!("{language:?}, narrow {narrow}");
                    let mut show = Show::new(vec![Arc::new(song_with_clicks())]);
                    show.apply(Command::Next);
                    show.apply(Command::Next);
                    let step = tf("right.preview.build", "Step {step} of {of}", &[("step", "1"), ("of", "2")]);
                    let (key, left, _) = drawn(&show, narrow, None);
                    let key = key.unwrap_or_else(|| panic!("{what}: no key with a step left"));
                    assert!(key.height() >= LEAST_CLICK, "{what}: {key:?}");
                    let line = left.iter().find(|(said, _)| *said == step.to_uppercase());
                    let line = line.unwrap_or_else(|| panic!("{what}: the step is not said whole: {left:?}")).1;
                    for (said, at) in &left {
                        let own = *said == t("right.preview.show_all", "Show All");
                        assert!(own || !at.intersects(key), "{what}: {said:?} at {at:?} runs under {key:?}");
                    }
                    let (_, _, asked) = drawn(&show, narrow, Some(key));
                    assert_eq!(asked, [Command::ShowAll], "{what}");
                    // None left: the key goes, and the lines stay as they were.
                    show.apply(Command::ShowAll);
                    let (gone, done, _) = drawn(&show, narrow, None);
                    assert_eq!(gone, None, "{what}");
                    let first =
                        |all: &[(String, Rect)]| all.iter().find(|(said, _)| said.starts_with("VERSE 1")).cloned();
                    assert_eq!(first(&left), first(&done), "{what}");
                    assert!(done.iter().any(|(_, at)| at.min == line.min), "{what}");
                    // A slide without steps has no key and no step.
                    show.apply(Command::Next);
                    let (none, plain, _) = drawn(&show, narrow, None);
                    assert_eq!(none, None, "{what}");
                    assert!(plain.iter().any(|(said, _)| said == "VERSE 2"), "{what}: {plain:?}");
                }
            });
        }
    }

    #[test]
    fn a_presentations_menu_offers_everything_at_once_only_when_its_slides_have_clicks() {
        fn words(shape: &egui::Shape, into: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => into.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| words(shape, into)),
                _ => {}
            }
        }
        let offered = |song: sp_model::Presentation| {
            let show = Show::new(vec![Arc::new(song)]);
            let mut state = HomeState { song_keys: vec!["one".to_owned()], ..HomeState::default() };
            let mut said = Vec::new();
            let output = drawn(&styled(), vec![], |ui| {
                song_menu(ui, &show, &mut state, &mut Vec::new(), 0, &mut SongAsks::default(), None);
            });
            output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut said));
            output.drop_without_applying_deltas();
            said.iter().any(|said| said.starts_with("Animation"))
        };
        assert!(offered(song_with_clicks()));
        assert!(offered(song_with_clicks().with_all_at_once(true)), "to take it back");
        assert!(!offered(sp_model::parse_song_text("One", "Words\n")));
    }

    #[test]
    fn the_readout_stands_at_the_same_place_for_a_slide_a_video_an_input_and_a_picture() {
        use sp_engine::Command;
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "[Verse 1]\nWords\n"))]);
        show.add_media(sp_model::MediaItem::new("Countdown.mp4".into(), "/media/Countdown.mp4".into()));
        show.add_media(sp_model::MediaItem::new("Graphite.png".into(), "/media/Graphite.png".into()));
        let source = "STREAM-PC (Camera 1)".to_owned();
        let settings = sp_model::NdiMedia { source: Some(source.clone()), muted: false };
        show.add_media(sp_model::MediaItem::ndi(sp_model::Uuid::new_v4(), "Camera 1".to_owned(), settings));
        let mut state = HomeState { next_line: Some("Next: Chorus".to_owned()), ..HomeState::default() };
        state.ndi.sources = vec![source.clone()];
        state.ndi.looked = true;
        // Where the figure, the first line and the line under them stand: found by their words.
        let places = |show: &Show, state: &mut HomeState, figure: &str, first: &str, under: &str| {
            let drawn = preview_placed(show, state);
            let at = |words: &str| {
                let found = drawn.iter().find(|(drawn, _)| drawn == words);
                found.unwrap_or_else(|| panic!("{words:?} is not among {drawn:?}")).1
            };
            assert!(!drawn.iter().any(|(words, _)| words == "NO SLIDE ON SCREEN"), "{drawn:?}");
            (at(figure), at(first), at(under))
        };
        // A slide on screen: its place, its group, and what Next brings.
        show.apply(Command::GoTo(sp_engine::SlideRef { presentation: 0, slide: 0 }));
        let slide = places(&show, &mut state, "01", "VERSE 1", "NEXT: CHORUS");
        // The line that says what Next brings stands beside the figure, under the first line and
        // from the same left edge, one line down: never under the figure.
        let (figure, first, under) = slide;
        assert!(first.x >= figure.x + READOUT_FIGURE, "the figure keeps its room: {slide:?}");
        assert_eq!(under.x, first.x, "the last line starts where the first does: {slide:?}");
        assert_eq!(under.y - first.y, READOUT_LINE, "and stands one line under it: {slide:?}");
        // With a line between them (the words are hidden), the three stand one under the other,
        // and the last is at the foot of the readout's room, so nothing under it moves.
        show.apply(Command::HideWords);
        let drawn = preview_placed(&show, &mut state);
        let at = |words: &str| drawn.iter().find(|(drawn, _)| drawn == words).expect(words).1;
        let (top, between, last) = (at("VERSE 1"), at("WORDS HIDDEN"), at("NEXT: CHORUS"));
        assert_eq!((top.x, between.x, last.x), (first.x, first.x, first.x), "{drawn:?}");
        assert_eq!(between.y - top.y, READOUT_LINE, "{drawn:?}");
        assert!(last.y > between.y && last.y >= under.y, "{drawn:?}");
        assert_eq!(at("01"), figure, "the figure stays where it is");
        show.apply(Command::ShowAgain);
        // A video by itself.
        show.apply(Command::Clear(sp_engine::Layer::Slides));
        show.apply(Command::ShowMedia(0));
        state.video_live = Some(crate::home::VideoLive { position: 4.0, ..announced_video("Countdown.mp4") });
        let video = places(&show, &mut state, "0:32", "VIDEO", "0:36 LONG \u{b7} LOOPS");
        assert_eq!(video, slide, "a video's readout stands where a slide's does");
        // A picture.
        state.video_live = None;
        show.apply(Command::ShowMedia(1));
        let picture = places(&show, &mut state, "--", "PICTURE", "SCALE TO FILL");
        assert_eq!(picture, slide, "and a picture's");
        // A video input that isn't sending (so it has a line under it), then sending.
        show.apply(Command::ShowMedia(2));
        state.ndi.stopped = vec![source];
        let input = places(&show, &mut state, "--", "VIDEO INPUT", "NOT SENDING");
        assert_eq!(input, slide, "and a video input's");
        state.ndi.stopped.clear();
        state.input_live = Some(crate::video_inputs::Live {
            item: show.media()[2].id,
            source: state.ndi.sources[0].clone(),
            muted: false,
            signal: crate::video_inputs::Signal::Live,
            since: Some(std::time::Instant::now()),
            seconds: 0,
            stream: crate::ndi_in::Stream::default(),
            meter: crate::ndi_in::Meter::default(),
        });
        let drawn = preview_placed(&show, &mut state);
        let figure = drawn.iter().find(|(words, _)| words == "0:00").expect("its time on screen");
        assert_eq!(figure.1, slide.0);
        assert!(!drawn.iter().any(|(words, _)| words.starts_with("NEXT")), "no Next line: {drawn:?}");
    }

    fn announced_video(name: &str) -> crate::home::VideoLive {
        crate::home::VideoLive {
            name: name.to_owned(),
            position: 5.0,
            duration: Some(36.0),
            playing: true,
            looping: true,
            sound: true,
            muted: false,
            end_action: sp_model::VideoEnd::Loop,
            in_playlist: false,
            settings: Default::default(),
            start_past: None,
        }
    }

    #[test]
    fn an_announcement_video_has_the_video_keys_under_the_preview_and_its_name_in_the_readout() {
        use crate::announcements::{Announce, Shown};
        use crate::home::VideoRequest;
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "Words\n"))]);
        show.add_media(sp_model::MediaItem::new("Notices.mp4".into(), "/media/Notices.mp4".into()));
        let item = show.media()[0].id;
        let mut state = HomeState {
            announcement_live: Some((Announce::Media(item), "Notices.mp4".to_owned())),
            announcement_media: Some(Shown { item, video: Some(announced_video("Notices.mp4")), over_slides: true }),
            ..HomeState::default()
        };
        // Play or Pause, at the left of the row under the readout and the Next line.
        let play = pos2(36.0, 317.0);
        let frames = vec![vec![Event::PointerMoved(play)], vec![press(play, true)], vec![press(play, false)], vec![]];
        let words = preview_frames(&show, &mut state, &frames);
        assert!(words.iter().any(|w| w == "ANNOUNCEMENTS"), "named in the readout: {words:?}");
        assert!(words.iter().any(|w| w.ends_with("\u{b7} NOTICES")), "by its name in the media strip: {words:?}");
        assert!(!words.iter().any(|w| w.contains("NO SLIDE")), "{words:?}");
        assert!(words.iter().any(|w| w == "-0:31"), "its own time left: {words:?}");
        assert!(!words.iter().any(|w| w == "Clear"), "the Announce key clears it, not a key of its own: {words:?}");
        assert_eq!(state.announcement_video_request, Some(VideoRequest::TogglePause), "asked of its own player");
        assert_eq!(state.video_request, None, "not of the media layer's");
    }

    /// NEXT on the Announcements layer stops, as STOP does (the show behind the layer isn't
    /// moved by it), and its bar says so; on the media layer it says Then next.
    #[test]
    fn an_announcement_video_set_to_next_says_it_stops() {
        use crate::announcements::{Announce, Shown};
        let mut show = Show::new(Vec::new());
        show.add_media(sp_model::MediaItem::new("Notices.mp4".into(), "/media/Notices.mp4".into()));
        let item = show.media()[0].id;
        let next = crate::home::VideoLive { end_action: sp_model::VideoEnd::Next, ..announced_video("Notices.mp4") };
        let mut state = HomeState {
            announcement_live: Some((Announce::Media(item), "Notices.mp4".to_owned())),
            announcement_media: Some(Shown { item, video: Some(next.clone()), over_slides: true }),
            ..HomeState::default()
        };
        let words = preview_frames(&show, &mut state, &[vec![]]);
        assert!(words.iter().any(|w| w == "THEN STOPS"), "{words:?}");
        assert!(!words.iter().any(|w| w == "THEN NEXT"), "{words:?}");
        let mut state = HomeState { video_live: Some(next), ..HomeState::default() };
        let words = preview_frames(&show, &mut state, &[vec![]]);
        assert!(words.iter().any(|w| w == "THEN NEXT"), "{words:?}");
    }

    #[test]
    fn a_long_library_name_and_song_in_the_readout_end_in_an_ellipsis_and_show_whole_on_hover() {
        // Every line a frame drew: its words in full, as drawn (one cut short ends in "…"), and
        // where.
        fn lines(output: egui::FullOutput) -> Vec<(String, String, Rect)> {
            fn walk(shape: &egui::Shape, into: &mut Vec<(String, String, Rect)>) {
                match shape {
                    egui::Shape::Text(text) => into.push((
                        text.galley.text().to_owned(),
                        text.galley.rows.iter().map(|row| row.text()).collect(),
                        text.visual_bounding_rect(),
                    )),
                    egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                    _ => {}
                }
            }
            let mut into = Vec::new();
            output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut into));
            output.drop_without_applying_deltas();
            into
        }
        // The left column's heading: a library's name too long for it.
        let long = "Songs for the Evening Service and Every Sunday Morning";
        let show = three_songs();
        let mut state = state_with_a_library(true);
        state.libraries[0].name = long.to_owned();
        let ctx = styled();
        ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
        let frame = |state: &mut HomeState, events: Vec<Event>| {
            lines(drawn(&ctx, events, |ui| library(ui, &show, state, &mut Vec::new())))
        };
        let drawn_lines = frame(&mut state, vec![]);
        let (_, heading, place) = drawn_lines.iter().find(|(whole, ..)| whole == long).expect("the name").clone();
        let kept =
            heading.strip_suffix('\u{2026}').unwrap_or_else(|| panic!("cut short with an ellipsis: {heading:?}"));
        assert!(
            long.starts_with(kept) && kept.len() > 8 && kept.len() < long.len(),
            "after whole letters: {heading:?}"
        );
        // Hovered, the whole name shows, Quick Help off as on; on, over what a click does.
        let choose = crate::keys::hint("Choose a playlist or a library", "P", false);
        let hover = |state: &mut HomeState| {
            (0..3).flat_map(|_| frame(state, vec![Event::PointerMoved(place.center())])).collect::<Vec<_>>()
        };
        let hovered = hover(&mut state);
        assert!(hovered.iter().any(|(whole, ..)| whole == long), "{hovered:?}");
        assert!(!hovered.iter().any(|(whole, ..)| whole.contains(&choose)), "{hovered:?}");
        crate::quick_help::set_on(&ctx, true);
        let hovered = hover(&mut state);
        assert!(hovered.iter().any(|(whole, ..)| *whole == format!("{long}\n{choose}")), "{hovered:?}");
        // A name that fits is as it was: whole, and its hover only says what a click does, and
        // only with Quick Help on.
        state.libraries[0].name = "Hymns".to_owned();
        let drawn_lines = frame(&mut state, vec![]);
        assert!(drawn_lines.iter().any(|(whole, shown, _)| whole == "Hymns" && shown == "Hymns"), "{drawn_lines:?}");
        let hovered = hover(&mut state);
        assert!(hovered.iter().any(|(whole, ..)| *whole == choose), "{hovered:?}");
        assert!(!hovered.iter().any(|(whole, ..)| whole.starts_with("Hymns\n")), "{hovered:?}");
        crate::quick_help::set_on(&ctx, false);
        let hovered = hover(&mut state);
        assert!(!hovered.iter().any(|(whole, ..)| whole.contains(&choose)), "off, nothing: {hovered:?}");

        // The readout under the preview: the slide's group, then a song too long for the room.
        let title = "The Long Road Home Through the Quiet Valley";
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text(title, "[Verse 1]\nOne\n\nTwo\n"))]);
        show.apply(Command::GoTo(sp_engine::SlideRef { presentation: 0, slide: 0 }));
        let group = show.presentations()[0].slides().next().map(|(group, _)| group.name.clone()).expect("a group");
        let mut state = HomeState::default();
        let words = preview_frames(&show, &mut state, &[vec![]]);
        let whose = words.iter().find(|w| w.starts_with(" \u{b7} THE LONG")).expect("the song's name");
        assert!(whose.ends_with('\u{2026}') && !whose.contains("VALLEY"), "cut short with an ellipsis: {whose:?}");
        assert!(words.iter().any(|w| *w == group.to_uppercase()), "the group whole: {words:?}");
        // Resting the pointer on it says the whole of it, over what a click does (that with Quick
        // Help on).
        state.quick_help = true;
        let over = pos2(200.0, 263.0);
        let mut frames = vec![vec![Event::PointerMoved(over)]];
        frames.extend((0..9).map(|_| vec![]));
        let words = preview_frames(&show, &mut state, &frames);
        let said = format!("{group} \u{b7} {title}");
        assert!(
            words.iter().any(|w| w.starts_with(&said) && w.ends_with("Go to the slide on screen")),
            "{said:?} on hover: {words:?}"
        );
        // A short one fits: whole, with no ellipsis, and its hover only says what a click does.
        let show = {
            let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Evening", "[Verse 1]\nOne\n\nTwo\n"))]);
            show.apply(Command::GoTo(sp_engine::SlideRef { presentation: 0, slide: 0 }));
            show
        };
        let words = preview_frames(&show, &mut state, &frames);
        assert!(words.iter().any(|w| w == " \u{b7} EVENING"), "{words:?}");
        assert!(words.iter().any(|w| w == "Go to the slide on screen"), "{words:?}");
    }

    #[test]
    fn a_slide_in_a_group_with_no_name_has_its_title_alone_in_the_readout() {
        // An imported deck's slides are in a group with no name. Its title fits, or is cut short
        // and shown whole on hover: no dot stands before it.
        for title in ["Sermon", "The Long Road Home Through the Quiet Valley and Over Every Hill"] {
            let mut deck = sp_model::parse_song_text(title, "One\n\nTwo\n");
            deck.groups.iter_mut().for_each(|group| group.name.clear());
            let mut show = Show::new(vec![Arc::new(deck)]);
            show.apply(Command::GoTo(sp_engine::SlideRef { presentation: 0, slide: 0 }));
            let mut state = HomeState::default();
            let mut frames = vec![vec![Event::PointerMoved(pos2(200.0, 263.0))]];
            frames.extend((0..9).map(|_| vec![]));
            let words = preview_frames(&show, &mut state, &frames);
            let start = &title.to_uppercase()[..6];
            assert!(words.iter().any(|w| w.starts_with(start)), "the title is there: {words:?}");
            assert!(!words.iter().any(|w| w.trim_start().starts_with('\u{b7}')), "no dot before it: {words:?}");
            if title.len() > 6 {
                assert!(words.iter().any(|w| w.starts_with(title)), "whole on hover: {words:?}");
            }
        }
    }

    #[test]
    fn the_line_under_the_readout_says_what_next_will_put_on_screen() {
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        show.apply(Command::GoTo(sp_engine::SlideRef { presentation: 0, slide: 0 }));
        let mut state = HomeState { next_line: Some("Next: Verse 2".to_owned()), ..HomeState::default() };
        let words = preview_frames(&show, &mut state, &[vec![]]);
        assert!(words.iter().any(|w| w == "NEXT: VERSE 2"), "in capitals, as the readout's lines: {words:?}");
        // A refusal's cue goes under it, not over it.
        let readout = state.notices.readout.expect("the readout's place");
        // (the block's foot is at 10 + 316 + NEXT_LINE; the line ends 46 above it)
        assert!(readout.max.y >= 10.0 + 316.0 + NEXT_LINE - 46.0 - 0.5, "{readout:?}");
        // Too long for the column: cut short with "…".
        state.next_line = Some(format!("Next: {}, slide 1", "A Very Long Song Title ".repeat(4)));
        let words = preview_frames(&show, &mut state, &[vec![]]);
        let line = words.iter().find(|w| w.starts_with("NEXT: A VERY")).expect("the line");
        assert!(line.ends_with('\u{2026}') && !line.contains("SLIDE 1"), "{line}");
        // Nothing to say: no line, and the row under it stays where it is.
        state.next_line = None;
        let words = preview_frames(&show, &mut state, &[vec![]]);
        assert!(!words.iter().any(|w| w.starts_with("NEXT")), "{words:?}");
    }

    /// The words the right column draws in one frame, each with its ink.
    fn right_column_words(show: &Show, state: &mut HomeState) -> Vec<(String, Color32)> {
        let (drawn, _) = right_column_frames(show, state, &[vec![]]);
        drawn.into_iter().map(|(words, ink, _)| (words, ink)).collect()
    }

    /// The right column drawn over `frames` (a tenth of a second apart, each with its events):
    /// the words of the last one, each with its ink and its place, and what the column asked for.
    fn right_column_frames(
        show: &Show,
        state: &mut HomeState,
        frames: &[Vec<Event>],
    ) -> (Vec<(String, Color32, egui::Pos2)>, Vec<Command>) {
        fn words(shape: &egui::Shape, into: &mut Vec<(String, Color32, egui::Pos2)>) {
            match shape {
                egui::Shape::Text(text) => {
                    let said = text.galley.rows.iter().map(|row| row.text()).collect();
                    into.push((said, text.fallback_color, text.pos));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| words(shape, into)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let preview = crate::home::Preview { amount: 1.0, ..Default::default() };
        let (mut drawn, mut commands) = (Vec::new(), Vec::new());
        for (n, events) in frames.iter().enumerate() {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                time: Some(n as f64 * 0.1),
                events: events.clone(),
                ..RawInput::default()
            };
            let output = ctx.run_ui(input, |ui| right_column(ui, show, state, preview, &mut commands, |_, _| {}));
            drawn.clear();
            output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut drawn));
            output.drop_without_applying_deltas();
        }
        (drawn, commands)
    }

    /// The Backdrop is no layer. With only it up the readout names it where it said Nothing on
    /// screen, and every other word of the column, in its ink, is as with black screens: the
    /// lamp's CLEAR, the dark MEDIA key, the grey Clear All. Media goes over it, and Clear All
    /// comes back to it. The stage's preview, and a backdrop whose picture is missing, say
    /// nothing of it.
    #[test]
    fn with_only_the_backdrop_up_the_readout_names_it_and_the_lamps_and_keys_are_as_for_black() {
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        show.add_media(sp_model::MediaItem::new("Graphite.png".into(), "/media/Graphite.png".into()));
        let mut state = HomeState::default();
        let has = |drawn: &[(String, Color32)], words: &str| drawn.iter().any(|(said, _)| said == words);
        let named = ["NOTHING ON SCREEN", "BACKDROP", " \u{b7} CANDLE LIGHT"];
        let rest = |drawn: &[(String, Color32)]| -> Vec<(String, Color32)> {
            drawn.iter().filter(|(said, _)| !named.contains(&said.as_str())).cloned().collect()
        };
        let black = right_column_words(&show, &mut state);
        assert!(has(&black, "NOTHING ON SCREEN") && has(&black, "CLEAR") && !has(&black, "BACKDROP"), "{black:?}");
        state.backdrop = Some(crate::backdrop::Backdrop {
            id: sp_model::Uuid::new_v4(),
            file: "copy.jpg".to_owned(),
            name: "Candle light.jpg".to_owned(),
            item: None,
            fit: sp_model::ImageFit::Fill,
            keep: true,
        });
        let backdrop = right_column_words(&show, &mut state);
        assert!(has(&backdrop, "BACKDROP") && has(&backdrop, " \u{b7} CANDLE LIGHT"), "{backdrop:?}");
        assert!(!has(&backdrop, "NOTHING ON SCREEN") && !has(&backdrop, "ON SCREEN"), "{backdrop:?}");
        assert_eq!(rest(&backdrop), rest(&black), "everything else is as with black screens");
        assert!(!show.anything_live(), "and nothing is on screen for the keys, macros and sp status");
        // A picture from the bin goes over it: the readout is the picture's, the lamp is lit.
        show.apply(Command::ShowMedia(0));
        let media = right_column_words(&show, &mut state);
        assert!(has(&media, "PICTURE") && has(&media, "ON SCREEN") && !has(&media, "BACKDROP"), "{media:?}");
        // Clear All comes back to it.
        show.apply(Command::ClearAll);
        assert_eq!(right_column_words(&show, &mut state), backdrop);
        // The stage never has it, and a backdrop whose picture is missing leaves the screens black.
        state.preview_stage = true;
        let stage = right_column_words(&show, &mut state);
        assert!(has(&stage, "NOTHING ON SCREEN") && !has(&stage, "BACKDROP"), "{stage:?}");
        state.preview_stage = false;
        state.backdrop_missing = true;
        let missing = right_column_words(&show, &mut state);
        assert!(has(&missing, "NOTHING ON SCREEN") && !has(&missing, "BACKDROP"), "{missing:?}");
    }

    #[test]
    fn with_the_words_hidden_the_preview_says_so_and_the_slide_key_is_dark_until_they_show_again() {
        use crate::key_table::{KeyAction, KeyStyle, KeyTable, ShowKey};
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        show.add_media(sp_model::MediaItem::new("Loop.mp4".into(), "/media/Loop.mp4".into()));
        show.apply(Command::GoTo(sp_engine::SlideRef { presentation: 0, slide: 0 }));
        let mut state = HomeState::default();
        let ink_of = |drawn: &[(String, Color32)], words: &str| {
            drawn.iter().find(|(said, _)| said == words).map(|(_, ink)| *ink).unwrap_or_else(|| panic!("{words}"))
        };
        let drawn = right_column_words(&show, &mut state);
        assert!(!drawn.iter().any(|(said, _)| said == "WORDS HIDDEN"), "{drawn:?}");
        assert_eq!(ink_of(&drawn, "SLIDE"), TEXT, "lit while the slide is up");
        assert_eq!(ink_of(&drawn, "MEDIA"), TEXT_FAINT, "(an unlit key, to compare)");

        // The slide is still held while its words are hidden.
        show.apply(Command::HideWords);
        let drawn = right_column_words(&show, &mut state);
        assert!(drawn.iter().any(|(said, _)| said == "WORDS HIDDEN"), "the readout's second line: {drawn:?}");
        assert_eq!(ink_of(&drawn, "SLIDE"), TEXT_FAINT, "its words are hidden: dark, as when cleared");
        assert_eq!(ink_of(&drawn, "Clear All"), Color32::WHITE, "there is still a slide to clear");

        // With a video on the media layer at the same time, as the owner had: MEDIA stays lit.
        show.apply(Command::ShowMedia(0));
        let drawn = right_column_words(&show, &mut state);
        assert_eq!((ink_of(&drawn, "MEDIA"), ink_of(&drawn, "SLIDE")), (TEXT, TEXT_FAINT));

        show.apply(Command::ShowAgain);
        let drawn = right_column_words(&show, &mut state);
        assert!(!drawn.iter().any(|(said, _)| said == "WORDS HIDDEN"), "{drawn:?}");
        assert_eq!((ink_of(&drawn, "MEDIA"), ink_of(&drawn, "SLIDE")), (TEXT, TEXT), "shown again: lit again");
        show.apply(Command::Clear(Layer::Slides));
        let drawn = right_column_words(&show, &mut state);
        assert_eq!((ink_of(&drawn, "MEDIA"), ink_of(&drawn, "SLIDE")), (TEXT, TEXT_FAINT), "cleared: unlit");

        // SoftPresenter's own keys: Escape clears everything, and both keys go dark.
        assert_eq!(KeyTable::default_action(KeyStyle::SoftPresenter, ShowKey::Escape), KeyAction::ClearAll);
        show.apply(Command::GoTo(sp_engine::SlideRef { presentation: 0, slide: 0 }));
        show.apply(Command::ClearAll);
        let drawn = right_column_words(&show, &mut state);
        assert_eq!((ink_of(&drawn, "MEDIA"), ink_of(&drawn, "SLIDE")), (TEXT_FAINT, TEXT_FAINT));
        assert_eq!(ink_of(&drawn, "Clear All"), TEXT_FAINT, "nothing left to clear");
    }

    #[test]
    fn escape_and_period_clear_the_slide_and_f4_restores_it() {
        use crate::key_table::{KeyStyle, Pressed};
        use winit::keyboard::{Key, NamedKey};

        let mut state = HomeState::default();
        state.keys.set_style(KeyStyle::SoftProjector);
        let command_for = |key: Key| {
            crate::show_key_action(&Pressed::from(key), &state.keys, true)
                .and_then(crate::action_command)
                .expect("a show command")
        };
        let restore = command_for(Key::Named(NamedKey::F4));
        let clear_keys = [Key::Named(NamedKey::Escape), Key::Character(".".into())].map(command_for);
        let slide = sp_engine::SlideRef { presentation: 0, slide: 0 };

        for clear in clear_keys {
            let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
            let video = show.add_media(sp_model::MediaItem::new("Loop.mp4".into(), "/media/Loop.mp4".into()));
            let input = show.add_media(sp_model::MediaItem::ndi(
                sp_model::Uuid::new_v4(),
                "Camera".into(),
                sp_model::NdiMedia { source: Some("Test (Camera)".into()), muted: false },
            ));
            for media in [None, Some(video), Some(input)] {
                if let Some(index) = media {
                    show.apply(Command::ShowMedia(index));
                }
                show.apply(Command::GoTo(slide));
                let changes = show.apply(clear);
                assert!(changes.slides && !changes.media);
                assert_eq!(show.live(), None);
                assert!(show.live_slide().is_none());
                assert_eq!(show.live_media(), media);
                let drawn = right_column_words(&show, &mut state);
                assert!(drawn.contains(&("SLIDE".to_owned(), TEXT_FAINT)), "{drawn:?}");
                assert!(!drawn.iter().any(|(said, _)| said == "WORDS HIDDEN"), "{drawn:?}");
                if media.is_some() {
                    assert!(drawn.contains(&("MEDIA".to_owned(), TEXT)), "{drawn:?}");
                    assert!(drawn.contains(&("ON SCREEN".to_owned(), TALLY)), "{drawn:?}");
                    assert!(drawn.contains(&("Clear All".to_owned(), Color32::WHITE)), "{drawn:?}");
                } else {
                    assert!(drawn.contains(&("CLEAR".to_owned(), SCREEN_DIM)), "{drawn:?}");
                    assert!(!drawn.iter().any(|(said, _)| said == "ON SCREEN"), "{drawn:?}");
                    assert!(drawn.contains(&("Clear All".to_owned(), TEXT_FAINT)), "{drawn:?}");
                }

                assert!(show.apply(restore).slides);
                assert_eq!(show.live(), Some(slide));
                assert_eq!(show.live_media(), media);
                assert!(!show.words_hidden());
                let drawn = right_column_words(&show, &mut state);
                assert!(drawn.contains(&("SLIDE".to_owned(), TEXT)), "{drawn:?}");
            }
        }
    }

    #[test]
    fn the_slide_key_still_clears_the_slide_while_its_words_are_hidden() {
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        show.apply(Command::GoTo(sp_engine::SlideRef { presentation: 0, slide: 0 }));
        show.apply(Command::HideWords);
        let mut state = HomeState::default();
        let (drawn, _) = right_column_frames(&show, &mut state, &[vec![]]);
        let key = drawn.iter().find(|(said, ..)| said == "SLIDE").expect("the key").2 + vec2(10.0, 0.0);
        // Under the pointer it doesn't say there is nothing to clear: the slide is still held.
        let mut hover = vec![vec![Event::PointerMoved(key)]];
        hover.extend((0..9).map(|_| vec![]));
        let (drawn, commands) = right_column_frames(&show, &mut state, &hover);
        assert!(!drawn.iter().any(|(said, ..)| said == "Nothing showing"), "{drawn:?}");
        assert!(commands.is_empty(), "looking clears nothing");
        // A click takes the slide off, as it does while the words show.
        let (_, commands) = right_column_frames(&show, &mut state, &click_frames(key, PointerButton::Primary));
        assert!(matches!(commands.as_slice(), [Command::Clear(Layer::Slides)]), "{}", commands.len());
        for command in commands {
            show.apply(command);
        }
        assert!(show.live().is_none() && !show.words_hidden());
        // Cleared, the dark key says why it is dark.
        let (drawn, _) = right_column_frames(&show, &mut state, &hover);
        assert!(drawn.iter().any(|(said, ..)| said == "Nothing showing"), "{drawn:?}");
    }

    #[test]
    fn a_song_on_the_announcements_layer_is_named_in_the_readout_with_no_keys_under_it() {
        use crate::announcements::Announce;
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Welcome", "Words\n"))]);
        let mut state =
            HomeState { announcement_live: Some((Announce::Song(0), "Welcome".to_owned())), ..HomeState::default() };
        let words = preview_frames(&show, &mut state, &[vec![]]);
        assert!(words.iter().any(|w| w == "ANNOUNCEMENTS"), "{words:?}");
        assert!(words.iter().any(|w| w.ends_with("WELCOME")), "{words:?}");
        assert!(
            !words.iter().any(|w| w == "Clear" || w == "SOUND" || w == "VIDEO"),
            "nothing to play or clear: {words:?}"
        );
    }

    #[test]
    fn the_row_has_the_keys_of_the_video_the_audience_sees_in_front() {
        use crate::announcements::Shown;
        let item = sp_model::Uuid::new_v4();
        let shown = |video: bool, over_slides: bool| {
            Some(Shown { item, video: video.then(|| announced_video("Notices")), over_slides })
        };
        let of = |state: &HomeState| row_video(state).map(|(of, video)| (of, video.name.clone()));
        let mut state = HomeState {
            video_live: Some(announced_video("Walk-in")),
            announcement_media: shown(true, true),
            ..HomeState::default()
        };
        // Over the slides, the announcement covers the media.
        assert_eq!(of(&state), Some((RowVideo::Announcement, "Notices".to_owned())));
        // Taken off the slide screens by a slide (a lobby screen alone shows it): the media's.
        state.announcement_media = shown(true, false);
        assert_eq!(of(&state), Some((RowVideo::Media, "Walk-in".to_owned())));
        // With no video behind the words, the one the lobby screen shows.
        state.video_live = None;
        assert_eq!(of(&state), Some((RowVideo::Announcement, "Notices".to_owned())));
        // A picture on the layer has no keys.
        state.announcement_media = shown(false, true);
        assert_eq!(of(&state), None);
        state.video_live = Some(announced_video("Walk-in"));
        assert_eq!(of(&state), Some((RowVideo::Media, "Walk-in".to_owned())));
    }

    /// The media strip, with three pictures in the bin, and a media playlist of them in its own
    /// order, shown.
    fn strip_with_a_playlist(files: &[&str]) -> (Show, HomeState) {
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "Words\n"))]);
        for name in ["a.png", "b.png", "c.png"] {
            show.add_media(sp_model::MediaItem::new(name.into(), name.into()));
        }
        let mut playlist = crate::media::Playlist::new("Loop".to_owned());
        playlist.files = files.iter().map(std::path::PathBuf::from).collect();
        let state = HomeState {
            media_playlist_shown: Some(playlist.id),
            media_playlists: vec![playlist],
            ..HomeState::default()
        };
        (show, state)
    }

    /// Every piece of words the media strip draws in a window `wide` points wide, with its room.
    fn words_in_strip(show: &Show, state: &mut HomeState, wide: f32) -> Vec<(String, Rect)> {
        fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => {
                    into.push((text.galley.text().to_owned(), Rect::from_min_size(text.pos, text.galley.size())))
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let mut words = Vec::new();
        for n in 0..2 {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(wide, 800.0))),
                time: Some(f64::from(n) * 0.1),
                ..RawInput::default()
            };
            let output = ctx.run_ui(input, |ui| media_strip(ui, show, state, &mut |_| None, &mut Vec::new()));
            words.clear();
            output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut words));
            output.drop_without_applying_deltas();
        }
        words
    }

    /// Where the strip drew each item's name, left to right.
    fn names_in_strip(show: &Show, state: &mut HomeState) -> Vec<(String, egui::Pos2)> {
        let mut names: Vec<(String, egui::Pos2)> = words_in_strip(show, state, 1280.0)
            .into_iter()
            .filter(|(text, _)| matches!(text.as_str(), "A" | "B" | "C"))
            .map(|(text, place)| (text, place.min))
            .collect();
        names.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        names
    }

    /// The media section drawn frame after frame in one window `wide` wide, for the tests of
    /// its row of keys and their menus.
    struct Strip {
        ctx: egui::Context,
        show: Show,
        wide: f32,
        clock: f64,
    }

    impl Strip {
        fn new(show: Show, wide: f32) -> Strip {
            Strip { ctx: styled(), show, wide, clock: 0.0 }
        }

        /// One frame with these events: every piece of words it drew, with its room, top to
        /// bottom, and the commands it asked for.
        fn frame(&mut self, state: &mut HomeState, events: Vec<Event>) -> (Vec<(String, Rect)>, Vec<Command>) {
            fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
                match shape {
                    egui::Shape::Text(text) => {
                        into.push((text.galley.text().to_owned(), Rect::from_min_size(text.pos, text.galley.size())))
                    }
                    egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                    _ => {}
                }
            }
            self.clock += 0.1;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(self.wide, 800.0))),
                time: Some(self.clock),
                events,
                ..RawInput::default()
            };
            let mut commands = Vec::new();
            let output = self.ctx.run_ui(input, |ui| media_strip(ui, &self.show, state, &mut |_| None, &mut commands));
            let mut words = Vec::new();
            output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut words));
            output.drop_without_applying_deltas();
            (words, commands)
        }

        /// A click at `at` with `button`, and what the frame after it drew.
        fn click(&mut self, state: &mut HomeState, at: egui::Pos2, button: PointerButton) -> Vec<(String, Rect)> {
            let mut commands = Vec::new();
            for events in click_frames(at, button) {
                commands.extend(self.frame(state, events).1);
            }
            assert!(commands.is_empty(), "nothing goes on screen: {}", commands.len());
            self.frame(state, vec![]).0
        }

        /// Where a key of the row was drawn last.
        fn key(&self, key: crate::media_row::RowKey) -> Option<Rect> {
            self.ctx.read_response(crate::media_row::key_id(key)).map(|response| response.rect)
        }

        /// Opens the menu of a key of the row, and gives its lines, top to bottom.
        fn menu(&mut self, state: &mut HomeState, key: crate::media_row::RowKey) -> Vec<(String, Rect)> {
            self.frame(state, vec![]);
            let before = self.frame(state, vec![]).0;
            let at = self.key(key).expect("the key").center();
            let mut lines: Vec<(String, Rect)> = self.click(state, at, PointerButton::Primary);
            // What the window had already is not the menu's.
            lines.retain(|line| !before.contains(line));
            lines.sort_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y));
            lines
        }

        /// Clicks the line `said` of the menu that is open.
        fn choose(&mut self, state: &mut HomeState, lines: &[(String, Rect)], said: &str) {
            let at = lines.iter().rev().find(|(text, _)| text == said).unwrap_or_else(|| panic!("no {said}")).1;
            self.click(state, at.center(), PointerButton::Primary);
        }
    }

    fn said(lines: &[(String, Rect)]) -> Vec<&str> {
        lines.iter().map(|(text, _)| text.as_str()).collect()
    }

    /// The row over the media is one line, in the design's order, at the middle column's width
    /// in a window 1280 wide and in the smallest (1100): which media, Hide, Undo and Redo where
    /// there is room for them, Transitions and View; no key over another or past the section's
    /// edge. Nothing in it moves when a playlist is chosen or the strip is hidden.
    #[test]
    fn the_row_over_the_media_is_one_line_and_nothing_in_it_moves() {
        use crate::media_row::RowKey as K;
        crate::i18n::with_language(crate::i18n::Language::English, || {
            for wide in [456.0, 636.0] {
                let (show, mut state) = strip_with_a_playlist(&["c.png", "a.png"]);
                let playlist = state.media_playlist_shown.take();
                let mut strip = Strip::new(show, wide);
                let keys = |strip: &mut Strip, state: &mut HomeState| {
                    strip.frame(state, vec![]);
                    strip.frame(state, vec![]);
                    [K::Picker, K::Fold, K::Undo, K::Redo, K::Transitions, K::View].map(|key| strip.key(key))
                };
                // Where a key is from side to side, and how tall: the panel is shorter hidden.
                let across =
                    |keys: &[Option<Rect>; 6]| keys.map(|key| key.map(|key| (key.min.x, key.max.x, key.height())));
                let all = keys(&mut strip, &mut state);
                let there: Vec<Rect> = all.iter().flatten().copied().collect();
                for pair in there.windows(2) {
                    assert!(pair[0].max.x + 7.9 <= pair[1].min.x, "at {wide}: in order, 8 apart: {pair:?}");
                    assert!((pair[0].center().y - pair[1].center().y).abs() < 1.6, "at {wide}: on one line: {pair:?}");
                }
                assert!(there[0].min.x >= 19.9 && there[there.len() - 1].max.x <= wide - 19.9, "at {wide}: {there:?}");
                // Which media, Hide, Transitions and View are always there; Undo and Redo are
                // the first to go, both or neither.
                for at in [0, 1, 4, 5] {
                    assert!(all[at].is_some(), "at {wide}: key {at}");
                }
                assert_eq!(all[2].is_some(), all[3].is_some());
                assert!(wide < 600.0 || all[2].is_some(), "Undo and Redo have room in a window 1280 wide");
                // A playlist chosen, and the strip hidden: every key is where it was, as wide.
                state.media_playlist_shown = playlist;
                assert_eq!(keys(&mut strip, &mut state), all, "at {wide}: a playlist chosen");
                state.media_hidden = true;
                assert_eq!(across(&keys(&mut strip, &mut state)), across(&all), "at {wide}: hidden");
                // Hidden, the key says Show and the tiles are gone; the row stays.
                let words = strip.frame(&mut state, vec![]).0;
                assert!(said(&words).contains(&"Show") && !said(&words).contains(&"Hide"));
                assert!(!said(&words).contains(&"A") && !said(&words).contains(&"ADD"));
                let at = strip.key(K::Fold).expect("Show").center();
                strip.click(&mut state, at, PointerButton::Primary);
                assert!(!state.media_hidden, "Show opens it again");
            }
        });
    }

    /// The first key's menu: All Media and each media playlist, New Media Playlist…, and while
    /// a playlist is shown its own jobs under its name. Play This Playlist asks for it to play
    /// on the media layer, never over the words; with nothing in it to play the line takes no
    /// click.
    #[test]
    fn the_first_keys_menu_has_the_playlists_and_the_shown_ones_jobs() {
        use crate::home::MediaRequest;
        use crate::media_row::RowKey as K;
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (show, mut state) = strip_with_a_playlist(&["a.png", "b.png"]);
            let id = state.media_playlists[0].id;
            let mut strip = Strip::new(show, 1280.0);
            let lines = strip.menu(&mut state, K::Picker);
            let wanted = [
                "All Media",
                "Loop",
                "New Media Playlist\u{2026}",
                "\u{201c}LOOP\u{201d}",
                "Play This Playlist",
                "Play on Announcements Layer",
                "Rename",
                "Follow a Folder\u{2026}",
                "Delete",
            ];
            let mut from = 0;
            for line in wanted {
                let at = said(&lines)[from..].iter().position(|text| *text == line);
                from += at.unwrap_or_else(|| panic!("no {line} after line {from} of {:?}", said(&lines))) + 1;
            }
            strip.choose(&mut state, &lines, "Play This Playlist");
            assert_eq!(state.media_request.take(), Some(MediaRequest::PlayPlaylist(Some(id))));
            assert_eq!((state.announcement_click.take(), state.announcement_request.take()), (None, None));
            // While it plays the line stops it.
            state.media_playing = Some(id);
            let lines = strip.menu(&mut state, K::Picker);
            assert!(!said(&lines).contains(&"Play This Playlist"));
            strip.choose(&mut state, &lines, "Stop This Playlist");
            assert_eq!(state.media_request.take(), Some(MediaRequest::PlayPlaylist(None)));
            // Every item off: nothing to play, and the line takes no click.
            state.media_playing = None;
            for file in ["a.png", "b.png"] {
                state.media_playlists[0].set_off(std::path::Path::new(file), true);
            }
            let lines = strip.menu(&mut state, K::Picker);
            strip.choose(&mut state, &lines, "Play This Playlist");
            assert_eq!(state.media_request, None, "greyed: nothing in it to play");
            strip.frame(&mut state, vec![key(egui::Key::Escape)]);
            // All Media shows everything, and then the menu has no playlist's jobs.
            let lines = strip.menu(&mut state, K::Picker);
            strip.choose(&mut state, &lines, "All Media");
            assert_eq!(state.media_playlist_shown, None);
            let lines = strip.menu(&mut state, K::Picker);
            assert!(!said(&lines).contains(&"Rename") && !said(&lines).contains(&"Play This Playlist"));
            // A new playlist is shown, with its name ready to type over in the key.
            strip.choose(&mut state, &lines, "New Media Playlist\u{2026}");
            assert_eq!(state.media_playlists.len(), 2);
            assert_eq!(state.media_playlist_shown, Some(state.media_playlists[1].id));
            strip.frame(&mut state, vec![]);
            let typed = vec![Event::Text("Walk-in".to_owned())];
            strip.frame(&mut state, typed);
            strip.frame(&mut state, vec![key(egui::Key::Enter)]);
            strip.frame(&mut state, vec![]);
            assert_eq!(state.media_playlists[1].name, "Walk-in", "typed over the name it was given");
            assert!(strip.key(K::Picker).is_some(), "the key is a key again");
        });
    }

    /// The Transitions menu has its three headed parts, and Continuous is reached from it; the
    /// View menu has the three ways to draw the slides and the three sizes.
    #[test]
    fn the_transitions_and_view_menus_have_their_headed_parts() {
        use crate::media_row::RowKey as K;
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (show, mut state) = strip_with_a_playlist(&["a.png"]);
            let mut strip = Strip::new(show, 1280.0);
            let lines = strip.menu(&mut state, K::Transitions);
            assert_eq!(
                said(&lines),
                [
                    "SLIDES GO ON WITH",
                    "Cut",
                    "Dissolve",
                    "Another\u{2026}",
                    "MEDIA GOES ON WITH",
                    "Cut",
                    "Dissolve, 0.4 s",
                    "Dissolve, 1 s",
                    "Fade, 1 s",
                    "AT THE END OF A SONG, NEXT",
                    "Goes On to the Next Song",
                    "Stays on the Last Slide",
                ]
            );
            assert!(!state.continuous);
            strip.choose(&mut state, &lines, "Goes On to the Next Song");
            assert!(state.continuous, "Continuous, from Transitions");
            let lines = strip.menu(&mut state, K::Transitions);
            strip.choose(&mut state, &lines, "Stays on the Last Slide");
            assert!(!state.continuous);
            let lines = strip.menu(&mut state, K::Transitions);
            strip.choose(&mut state, &lines, "Fade, 1 s");
            assert_eq!(
                (state.media_transition.kind, state.media_transition.seconds),
                (sp_model::TransitionKind::Fade, 1.0)
            );
            // Another kind in use for the slides is named on the third line.
            state.transition = sp_model::Transition::of(sp_model::TransitionKind::Wipe);
            let lines = strip.menu(&mut state, K::Transitions);
            assert!(said(&lines).contains(&"Wipe, and Others\u{2026}"), "{:?}", said(&lines));
            // The first Cut is the slides': it leaves the media's as it is.
            let cut = lines.iter().find(|(text, _)| text == "Cut").expect("Cut").1.center();
            strip.click(&mut state, cut, PointerButton::Primary);
            assert_eq!(state.transition.kind, sp_model::TransitionKind::Cut);
            assert_eq!(state.media_transition.kind, sp_model::TransitionKind::Fade);

            let lines = strip.menu(&mut state, K::View);
            assert_eq!(
                said(&lines),
                ["SHOW THE SLIDES AS", "Pictures", "Words Only", "A Table", "SIZE", "Small", "Medium", "Large"]
            );
            strip.choose(&mut state, &lines, "A Table");
            assert_eq!(state.slide_view, crate::home::SlideView::Table);
            for (words, size) in [("Small", 150), ("Medium", 210), ("Large", 280)] {
                let lines = strip.menu(&mut state, K::View);
                strip.choose(&mut state, &lines, words);
                assert_eq!(state.slide_size, Some(size));
            }
        });
    }

    /// The Add tile stands after the strip's last tile, in a media playlist's own view too:
    /// a frame as big as a picture with "ADD" under it where a name goes. A click, or Return on
    /// it, opens the file picker; it isn't counted as media, has no menu, and a drag from it
    /// moves and picks nothing.
    #[test]
    fn the_add_media_tile_follows_the_last_item_and_opens_the_file_picker() {
        use crate::home::MediaRequest;
        use crate::media_row::add_tile_id;

        let (show, mut state) = strip_with_a_playlist(&["b.png"]);
        let playlist = state.media_playlist_shown.take();
        state.picked_media = vec![1];
        state.media_anchor = Some(1);
        let ctx = styled();
        let frame = |state: &mut HomeState, events| {
            drawn(&ctx, events, |ui| {
                let mut commands = Vec::new();
                media_strip(ui, &show, state, &mut |_| None, &mut commands);
                assert!(commands.is_empty(), "the Add tile never shows media");
            })
        };
        frame(&mut state, vec![]).drop_without_applying_deltas();
        let output = frame(&mut state, vec![]);
        let add = ctx.read_response(add_tile_id()).expect("an Add tile after the media").rect;
        let label = place_of(&output, &t("inputs.add_media", "Add Media").to_uppercase()).expect("an Add label");
        output.drop_without_applying_deltas();
        assert_eq!(state.media_tiles.len(), show.media().len(), "it isn't counted as media");
        // It is a tile's size and stands beside the last: its frame is the picture's, 16 by 9,
        // and its word is under that, where the last tile's name is.
        let last = *state.media_tiles.last().expect("a media tile");
        let beside = last.translate(vec2(MEDIA_TILE.x + MEDIA_TILE_APART, 0.0));
        assert!((add.min - beside.min).length() < 0.01 && (add.max - beside.max).length() < 0.01, "{add:?}");
        assert!(add.contains(label) && label.y > add.min.y + MEDIA_PICTURE.y, "{label:?} in {add:?}");

        let at = add.min + MEDIA_PICTURE / 2.0;
        for events in [vec![Event::PointerMoved(at)], vec![press(at, true)], vec![press(at, false)]] {
            frame(&mut state, events).drop_without_applying_deltas();
        }
        assert_eq!(state.media_request.take(), Some(MediaRequest::Choose));
        ctx.memory_mut(|memory| memory.request_focus(add_tile_id()));
        frame(&mut state, vec![key(egui::Key::Enter)]).drop_without_applying_deltas();
        assert_eq!(state.media_request.take(), Some(MediaRequest::Choose));

        let to = state.media_tiles[0].center();
        for events in [vec![press(at, true)], vec![Event::PointerMoved(to)], vec![press(to, false)]] {
            frame(&mut state, events).drop_without_applying_deltas();
        }
        assert!(state.media_request.is_none() && state.sweep.is_none());
        assert_eq!(state.picked_media, [1]);
        assert_eq!(state.media_anchor, Some(1));

        // In a media playlist's own view it follows that playlist's last tile.
        state.media_playlist_shown = playlist;
        state.picked_media.clear();
        for _ in 0..2 {
            frame(&mut state, vec![]).drop_without_applying_deltas();
        }
        let add = ctx.read_response(add_tile_id()).expect("an Add tile in a playlist's view").rect;
        assert_eq!(state.media_tiles.len(), 1);
        let beside = state.media_tiles[0].translate(vec2(MEDIA_TILE.x + MEDIA_TILE_APART, 0.0));
        assert!((add.min - beside.min).length() < 0.01, "{add:?}");
    }

    /// A picture's menu is under the design's three headings, and a video's has At the End
    /// under This video; Show, in it, puts the item on screen as a click on its tile does.
    #[test]
    fn a_tiles_menu_is_under_three_headings_and_a_videos_has_at_the_end() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (mut show, mut state) = strip_with_a_playlist(&["a.png"]);
            show.add_media(sp_model::MediaItem::new("d.mp4".into(), "d.mp4".into()));
            state.media_playlist_shown = None;
            let mut strip = Strip::new(show, 1280.0);
            strip.frame(&mut state, vec![]);
            let before = strip.frame(&mut state, vec![]).0;
            let tiles = state.media_tiles.clone();
            let menu = |strip: &mut Strip, state: &mut HomeState, tile: Rect| {
                let mut lines = strip.click(state, tile.min + MEDIA_PICTURE / 2.0, PointerButton::Secondary);
                lines.retain(|line| !before.contains(line));
                lines.sort_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y));
                lines
            };
            let lines = menu(&mut strip, &mut state, tiles[0]);
            let front = format!("Add to Playlist \u{201c}{}\u{201d}", state.services.front().name);
            assert_eq!(
                said(&lines),
                [
                    "PUT IT ON SCREEN",
                    "Show",
                    "Play on Announcements Layer",
                    "USE IT IN",
                    front.as_str(),
                    "Add to \u{201c}Song\u{201d} as a Slide",
                    "Media Playlists",
                    "THIS PICTURE",
                    "Scaling",
                    "Use as Backdrop",
                    file_window::label(),
                    "Copy into the Library",
                    "Move Earlier",
                    "Move Later",
                    "Delete\u{2026}",
                ]
            );
            strip.frame(&mut state, vec![key(egui::Key::Escape)]);
            let lines = menu(&mut strip, &mut state, tiles[3]);
            let heading = said(&lines).iter().position(|text| *text == "THIS VIDEO").expect("This video");
            assert_eq!(said(&lines)[heading + 1..heading + 3], ["Scaling", "At the End"]);
            assert!(!said(&lines).contains(&"Loop"), "Loop is At the End \u{203a} Loop");
            // Show puts it on screen.
            let at = lines.iter().find(|(text, _)| text == "Show").expect("Show").1.center();
            let mut commands = Vec::new();
            for events in click_frames(at, PointerButton::Primary) {
                commands.extend(strip.frame(&mut state, events).1);
            }
            assert!(matches!(commands.as_slice(), [Command::ShowMedia(3)]), "{}", commands.len());
        });
    }

    /// A click on a tile that can't be shown says why and shows nothing, and has the file looked at
    /// again, whatever was wrong with it: another may have been saved under its name. A missing one is
    /// looked for by itself.
    #[test]
    fn a_click_on_a_refused_tile_has_its_file_looked_at_again() {
        use crate::media::Unavailable;
        let mut show = Show::new(Vec::new());
        for name in ["a.mp4", "b.png", "c.mp4", "d.png", "e.png"] {
            show.add_media(sp_model::MediaItem::new(name.into(), name.into()));
        }
        let path = |at: usize| show.media()[at].path.clone();
        let mut state = HomeState::default();
        state.files.no_picture(&path(0), Unavailable::Unreadable);
        let marks = crate::media_check::Marks {
            cant: Some(crate::media_check::Cant::NoDecoder("AV1".to_owned())),
            ..Default::default()
        };
        state.files.checked(&path(0), marks);
        state.files.no_picture(&path(1), Unavailable::Unreadable);
        state.files.play_failed(&path(2), "c.mp4: it failed.".to_owned());
        state.files.no_picture(&path(3), Unavailable::Missing);
        for (at, looked_at) in [(0, true), (1, true), (2, true), (3, false), (4, false)] {
            let mut commands = Vec::new();
            let refused = state.media_refusal(&show.media()[at]);
            assert_eq!(refused.is_some(), at != 4, "{at}: {refused:?}");
            show_media_item(&show, &mut state, at, &mut commands);
            assert_eq!(commands.is_empty(), refused.is_some(), "{at}");
            assert_eq!(state.look_again.take(), looked_at.then(|| path(at)), "{at}");
        }
        // One of the announcements that only failed as it played is tried by the click itself.
        for (at, plays) in [(0, false), (2, true)] {
            let id = show.media()[at].id;
            let what = crate::announcements::Announce::Media(id);
            state.announced_last = Some(what);
            show_media_item(&show, &mut state, at, &mut Vec::new());
            assert_eq!(state.announcement_click.take(), plays.then_some((what, Some(id))), "{at}");
        }
    }

    /// A media playlist that always plays on the Announcements layer says so over its tiles, at the
    /// middle column's width in the smallest window too, and nowhere else; a click on a tile asks
    /// for it there and puts nothing behind the words. Its menu's line switches that on and off.
    #[test]
    fn a_media_playlist_says_that_its_clicks_are_announced() {
        use crate::announcements::Announce;
        use crate::media_row::RowKey as K;
        const SAID: &str = "Clicks here play on the Announcements layer";
        const INPUTS: &str = "Clicks here play on Announcements; video inputs go behind the words";
        const LINE: &str = "Always Play on Announcements Layer";
        crate::i18n::with_language(crate::i18n::Language::English, || {
            for wide in [456.0, 1280.0] {
                let (show, mut state) = strip_with_a_playlist(&["b.png", "a.png"]);
                let (id, picture) = (state.media_playlists[0].id, show.media()[1].id);
                let mut strip = Strip::new(show, wide);
                let lines = strip.menu(&mut state, K::Picker);
                strip.choose(&mut state, &lines, LINE);
                assert!(state.media_playlists[0].announce && std::mem::take(&mut state.media_playlists_changed));
                let words = strip.frame(&mut state, vec![]).0;
                assert!(said(&words).contains(&SAID), "at {wide}: {:?}", said(&words));
                let tile = words.iter().find(|(text, _)| text == "B").expect("the first tile's name").1;
                let line = words.iter().find(|(text, _)| text == SAID).expect("the line").1;
                assert!(line.max.y <= tile.min.y - MEDIA_PICTURE.y, "at {wide}: over the tiles");
                strip.click(&mut state, tile.center() - vec2(0.0, 40.0), PointerButton::Primary);
                let asked = state.announcement_click.take();
                assert_eq!(asked, Some((Announce::MediaPlaylist(id), Some(picture))), "at {wide}");
                // A video input in the playlist goes behind the words all the same: the line says so.
                let settings = sp_model::NdiMedia { source: Some("PC (Camera)".to_owned()), muted: false };
                let camera = sp_model::MediaItem::ndi(sp_model::Uuid::new_v4(), "Camera".to_owned(), settings);
                state.media_playlists[0].files.push(camera.path.clone());
                strip.show.add_media(camera);
                assert!(said(&strip.frame(&mut state, vec![]).0).contains(&INPUTS), "at {wide}");
                state.media_playlists[0].files.pop();
                // All Media has no such line, and a click there goes behind the words.
                state.media_playlist_shown = None;
                assert!(!said(&strip.frame(&mut state, vec![]).0).contains(&SAID));
                state.media_playlist_shown = Some(id);
                let lines = strip.menu(&mut state, K::Picker);
                strip.choose(&mut state, &lines, LINE);
                assert!(!state.media_playlists[0].announce && state.media_playlists_changed);
                assert!(!said(&strip.frame(&mut state, vec![]).0).contains(&SAID));
            }
        });
    }

    /// At the End offers the four choices of the playing video's controls, in their order.
    #[test]
    fn at_the_end_offers_the_four_choices_of_the_video_controls() {
        use sp_model::VideoEnd as E;
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let choices = crate::media_row::end_choices();
            assert_eq!(choices.map(|(end, _)| end), [E::Stop, E::Clear, E::Loop, E::Next]);
            assert_eq!(
                choices.map(|(_, words)| words),
                [
                    "Stop: stay on the last picture",
                    "Clear: take the video off the screen",
                    "Loop: start again from the beginning",
                    "Next: go to the next item",
                ]
            );
        });
    }

    /// In a media playlist's own view a picture with a time of its own always says it, and
    /// while the playlist plays every picture says the time it gets (the playlist's too); a
    /// video says no time.
    #[test]
    fn while_a_media_playlist_plays_every_picture_says_its_time() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (mut show, mut state) = strip_with_a_playlist(&["a.png", "b.png", "c.png", "d.mp4"]);
            show.add_media(sp_model::MediaItem::new("d.mp4".into(), "d.mp4".into()));
            let id = state.media_playlists[0].id;
            state.media_playlists[0].seconds = Some(10);
            assert!(state.media_playlists[0].set_own_seconds(std::path::Path::new("b.png"), Some(5)));
            let times = |state: &mut HomeState| {
                let mut said: Vec<String> = words_in_strip(&show, state, 1280.0)
                    .into_iter()
                    .map(|(text, _)| text)
                    .filter(|text| text.ends_with(" s") && text.len() <= 5)
                    .collect();
                said.sort();
                said
            };
            assert_eq!(times(&mut state), ["5 s"], "only the one with a time of its own");
            state.media_playing = Some(id);
            assert_eq!(times(&mut state), ["10 s", "10 s", "5 s"], "each picture's time, and none for the video");
            state.media_playing = None;
            state.announcement_live = Some((crate::announcements::Announce::MediaPlaylist(id), "Loop".to_owned()));
            assert_eq!(times(&mut state), ["10 s", "10 s", "5 s"], "on the Announcements layer too");
            // One switched off is passed over, so it says no time it would get; its own it keeps.
            assert!(state.media_playlists[0].set_off(std::path::Path::new("c.png"), true));
            assert_eq!(times(&mut state), ["10 s", "5 s"]);
            assert!(state.media_playlists[0].set_off(std::path::Path::new("b.png"), true));
            assert_eq!(times(&mut state), ["10 s", "5 s"], "a time of its own is still said");
            // A video given a time of its own says it too (before its length, once that is known).
            assert!(state.media_playlists[0].set_own_seconds(std::path::Path::new("d.mp4"), Some(30)));
            assert_eq!(times(&mut state), ["10 s", "30 s", "5 s"]);
            assert_eq!(video_chip(Some(72.0), Some(30)).as_deref(), Some("30 s \u{b7} 1:12"));
            assert_eq!(video_chip(Some(72.0), None).as_deref(), Some("1:12"), "as in All Media");
            assert_eq!((video_chip(None, Some(30)).as_deref(), video_chip(None, None)), (Some("30 s"), None));
        });
    }

    /// Asked for on a tile that isn't drawn then, as another view was opened, the field doesn't come,
    /// and take the keyboard, when that view is back.
    #[test]
    fn a_time_asked_for_as_the_view_changed_is_not_typed_later() {
        let (show, mut state) = strip_with_a_playlist(&["a.png", "b.png"]);
        let (id, item) = (state.media_playlists[0].id, show.media()[0].id);
        let mut strip = Strip::new(show, 1280.0);
        for away in [0, 5] {
            crate::media_row::type_time(&strip.ctx, id, item, vec!["a.png".into()]);
            state.media_playlist_shown = None;
            for _ in 0..away {
                strip.frame(&mut state, vec![]);
            }
            state.media_playlist_shown = Some(id);
            strip.frame(&mut state, vec![]);
            strip.frame(&mut state, vec![]);
            assert_eq!(strip.ctx.text_edit_focused(), away == 0, "away for {away} frames");
            strip.frame(&mut state, vec![key(egui::Key::Escape)]);
            strip.frame(&mut state, vec![]);
        }
    }

    /// A picture's own time is typed on its tile, any whole number of seconds: Return keeps it and
    /// the tile says it, Escape doesn't, and nothing or 0 gives it the playlist's time again. The
    /// playlist's own time is typed in the first key the same way.
    #[test]
    fn a_time_of_its_own_is_typed_on_the_tile_and_the_playlists_in_the_key() {
        use crate::media_row::RowKey as K;
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (show, mut state) = strip_with_a_playlist(&["a.png", "b.png"]);
            let (id, item) = (state.media_playlists[0].id, show.media()[0].id);
            let files: Vec<std::path::PathBuf> = ["a.png", "b.png"].iter().map(std::path::PathBuf::from).collect();
            let mut strip = Strip::new(show, 1280.0);
            // Opens the field for the first `n` files, does `events`, and leaves by `end`.
            let mut typed = |state: &mut HomeState, n: usize, events: Vec<Event>, end: egui::Key| {
                crate::media_row::type_time(&strip.ctx, id, item, files[..n].to_vec());
                strip.frame(state, vec![]);
                strip.frame(state, vec![]);
                assert!(strip.ctx.text_edit_focused(), "ready to type in");
                strip.frame(state, events);
                strip.frame(state, vec![key(end)]);
                let words = strip.frame(state, vec![]).0;
                assert!(!strip.ctx.text_edit_focused(), "the field is gone");
                let own = [0, 1].map(|at| state.media_playlists[0].own_seconds(&files[at]));
                (own, said(&words).contains(&"7 s"))
            };
            let text = |text: &str| vec![Event::Text(text.to_owned())];
            assert_eq!(typed(&mut state, 1, text("7"), egui::Key::Enter), ([Some(7), None], true));
            assert!(std::mem::take(&mut state.media_playlists_changed));
            assert_eq!(typed(&mut state, 1, text("9"), egui::Key::Escape), ([Some(7), None], true));
            assert_eq!(typed(&mut state, 1, text("5000"), egui::Key::Enter), ([Some(7), None], true));
            assert!(state.notices.refused().is_some(), "refused, and it says why");
            assert!(!state.media_playlists_changed);
            // Two picked out that differ: the field is empty, and the time typed is for both.
            assert_eq!(typed(&mut state, 2, text("7"), egui::Key::Enter), ([Some(7), Some(7)], true));
            // They have the same one now: all of it is picked, so one key empties the field.
            assert_eq!(typed(&mut state, 2, vec![key(egui::Key::Backspace)], egui::Key::Enter), ([None, None], false));
            assert_eq!(typed(&mut state, 1, text("7"), egui::Key::Enter), ([Some(7), None], true));
            assert_eq!(typed(&mut state, 1, text("0"), egui::Key::Enter), ([None, None], false));
            // The playlist's own time, for every picture without one.
            for (words, kept) in [("7", Some(7)), ("8", None), ("12", Some(12)), ("0", None)] {
                let lines = strip.menu(&mut state, K::Picker);
                strip.choose(&mut state, &lines, "Each Picture");
                let lines = strip.frame(&mut state, vec![]).0;
                let row = lines
                    .iter()
                    .rev()
                    .find(|(text, _)| text.ends_with("Another\u{2026}") || text == "Another Time\u{2026}");
                let row = row.expect("the last of the times").0.clone();
                strip.choose(&mut state, &lines, &row);
                strip.frame(&mut state, vec![]);
                strip.frame(&mut state, text(words));
                strip.frame(&mut state, vec![key(egui::Key::Enter)]);
                strip.frame(&mut state, vec![]);
                assert_eq!(state.media_playlists[0].seconds, kept, "{words}");
                assert!(strip.key(K::Picker).is_some(), "the key is a key again");
            }
        });
    }

    #[test]
    fn paused_media_playlist_has_no_countdown_or_wake() {
        let (mut show, mut state) = strip_with_a_playlist(&["a.png", "b.png"]);
        show.apply(Command::ShowMedia(0));
        state.media_playing = state.media_playlist_shown;
        let start = Instant::now();
        state.media_countdown = Some(crate::media::Countdown::picture(start, 12));
        let has_countdown =
            |state: &mut HomeState| words_in_strip(&show, state, 1280.0).iter().any(|(text, _)| text.starts_with("0:"));
        assert!(has_countdown(&mut state));
        let (_, wake) = state.media_countdown_wake.expect("a visible countdown sets a wake");
        assert_eq!(wake.duration_since(start).subsec_nanos(), 0);
        state.media_playing = None;
        assert!(!has_countdown(&mut state));
        assert!(state.media_countdown_wake.is_none());
    }

    #[test]
    fn a_media_playlists_view_shows_its_items_in_the_order_they_play() {
        let (show, mut state) = strip_with_a_playlist(&["c.png", "a.png"]);
        let names: Vec<String> = names_in_strip(&show, &mut state).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["C", "A"], "the playlist's order, not the bin's");
        state.media_playlist_shown = None;
        let names: Vec<String> = names_in_strip(&show, &mut state).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["A", "B", "C"], "All Media is the bin's order");
        // What the menu offers there in place of Delete…, for one or several picked.
        assert_eq!(remove_words(&[2], "Loop"), "Remove from \u{201c}Loop\u{201d}");
        assert_eq!(remove_words(&[2, 0], "Loop"), "Remove 2 Items from \u{201c}Loop\u{201d}");
    }

    #[test]
    fn a_dashed_outline_follows_the_corners_with_even_dashes_all_the_way_round() {
        fn segments(shape: &egui::Shape, into: &mut Vec<[egui::Pos2; 2]>) {
            match shape {
                egui::Shape::LineSegment { points, .. } => into.push(*points),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| segments(shape, into)),
                _ => {}
            }
        }
        // The Add tile's, the empty bin's place, and one smaller than its corners would be.
        for (size, radius) in [(MEDIA_PICTURE, RADIUS), (vec2(900.0, 96.0), RADIUS_CARD), (vec2(10.0, 30.0), 11.0)] {
            let rect = Rect::from_min_size(pos2(40.0, 20.0), size).shrink(1.0);
            let (outline, dash, gap) = dashed_outline(rect, radius - 1.0);
            assert_eq!(outline.first(), outline.last(), "the outline closes");
            assert!(outline.iter().all(|point| rect.expand(0.01).contains(*point)), "inside {rect:?}");
            // No point is at a corner of the rectangle: the outline goes round them.
            let corner = (radius - 1.0).min(rect.width() / 2.0).min(rect.height() / 2.0);
            for sharp in [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()] {
                let nearest = outline.iter().map(|point| point.distance(sharp)).fold(f32::MAX, f32::min);
                assert!(nearest > 0.4 * corner, "{nearest} from a corner of {radius}");
            }
            // A whole number of dashes and gaps, near 7 and 5, goes round.
            let round: f32 = outline.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
            let dashes = round / (dash + gap);
            assert!((dashes - dashes.round()).abs() < 0.01, "{dashes} dashes round {round}");
            assert!((dash / gap - 1.4).abs() < 0.001);
            if round > 100.0 {
                assert!((6.0..8.0).contains(&dash), "a dash of {dash}");
            }
            // Dashes are drawn within every corner, not only along the sides.
            let mut drawn = Vec::new();
            segments(
                &egui::Shape::Vec(egui::Shape::dashed_line(&outline, Stroke::new(1.5, LINE), dash, gap)),
                &mut drawn,
            );
            let inner = rect.shrink(corner);
            let corners = [
                |at: egui::Pos2, inner: Rect| at.x < inner.min.x && at.y < inner.min.y,
                |at: egui::Pos2, inner: Rect| at.x > inner.max.x && at.y < inner.min.y,
                |at: egui::Pos2, inner: Rect| at.x > inner.max.x && at.y > inner.max.y,
                |at: egui::Pos2, inner: Rect| at.x < inner.min.x && at.y > inner.max.y,
            ];
            if size.x > 4.0 * radius && size.y > 4.0 * radius {
                for (which, within) in corners.iter().enumerate() {
                    let ink: f32 = drawn
                        .iter()
                        .filter(|ends| within(ends[0], inner) && within(ends[1], inner))
                        .map(|ends| ends[0].distance(ends[1]))
                        .sum();
                    assert!(ink > 1.0, "corner {which} of {size:?} has dashes: {ink}");
                }
            }
            // And as much is drawn as the dashes' share of the way round.
            let ink: f32 = drawn.iter().map(|ends| ends[0].distance(ends[1])).sum();
            assert!((ink - round * dash / (dash + gap)).abs() < 0.5, "{ink} drawn of {round}");
        }
    }

    #[test]
    fn an_item_dragged_in_a_media_playlists_view_moves_there() {
        let (show, mut state) = strip_with_a_playlist(&["a.png", "b.png", "c.png"]);
        let names = names_in_strip(&show, &mut state);
        // From the middle of the first item's picture to the right half of the last.
        let from = names[0].1 + vec2(40.0, -40.0);
        let to = names[2].1 + vec2(110.0, -40.0);
        let frames = vec![
            vec![Event::PointerMoved(from)],
            vec![press(from, true)],
            vec![Event::PointerMoved(from + vec2(20.0, 0.0))],
            vec![Event::PointerMoved(to)],
            vec![Event::PointerMoved(to)],
            vec![press(to, false)],
            vec![],
        ];
        media_frames(&show, &mut state, &frames);
        let files: Vec<&str> = state.media_playlists[0].files.iter().filter_map(|file| file.to_str()).collect();
        assert_eq!(files, ["b.png", "c.png", "a.png"]);
        assert!(state.media_playlists_changed);
        // In All Media a drag from an item picks; nothing moves.
        let (show, mut state) = strip_with_a_playlist(&["a.png", "b.png", "c.png"]);
        state.media_playlist_shown = None;
        media_frames(&show, &mut state, &frames);
        assert!(!state.media_playlists_changed);
        // A playlist that follows a folder keeps the folder's order.
        let (show, mut state) = strip_with_a_playlist(&["a.png", "b.png", "c.png"]);
        state.media_playlists[0].folder = Some("/a".into());
        media_frames(&show, &mut state, &frames);
        assert!(!state.media_playlists_changed);
    }

    #[test]
    fn a_drag_between_media_items_draws_a_box_that_picks_every_item_it_touches() {
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "Words\n"))]);
        for name in ["a.png", "b.png", "c.png"] {
            show.add_media(sp_model::MediaItem::new(name.into(), name.into()));
        }
        let mut state = HomeState::default();
        // Pressed in the empty part of the first row, right of the items, then dragged left over
        // them (the section is a row and a half high: the first row is 48 higher than the one
        // row was).
        let start = pos2(1000.0, 692.0);
        let frames = vec![
            vec![Event::PointerMoved(start)],
            vec![press(start, true)],
            vec![Event::PointerMoved(pos2(900.0, 690.0))],
            vec![Event::PointerMoved(pos2(100.0, 682.0))],
            vec![Event::PointerMoved(pos2(100.0, 682.0))],
        ];
        media_frames(&show, &mut state, &frames);
        assert_eq!(state.picked_media, vec![0, 1, 2], "the box from x 1000 to x 100 touches all three");
        assert_eq!(state.picking, Picking::Media, "Delete now deletes from the media bin");
        let frames = vec![vec![press(pos2(100.0, 682.0), false)], vec![]];
        media_frames(&show, &mut state, &frames);
        assert!(state.sweep.is_none(), "letting go ends the box");
    }

    /// A context set up as the window is, with its fonts and look.
    pub fn styled() -> egui::Context {
        let ctx = egui::Context::default();
        apply_style(&ctx);
        // The fonts are taken up at the start of the next frame.
        ctx.run_ui(RawInput::default(), |_| {}).drop_without_applying_deltas();
        ctx
    }

    /// Runs one frame in a window 1280 by 800, with these events, and gives what it drew.
    pub fn drawn(ctx: &egui::Context, events: Vec<Event>, body: impl FnOnce(&mut egui::Ui)) -> egui::FullOutput {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
            events,
            ..RawInput::default()
        };
        let mut body = Some(body);
        ctx.run_ui(raw, |ui| {
            if let Some(body) = body.take() {
                body(ui);
            }
        })
    }

    /// How a line of words was set, and where each of its letters was drawn: the face, the room
    /// between letters and the colour, then each letter's place in the window.
    pub type Letters = ((FontId, f32, Color32), Vec<(char, egui::Pos2)>);

    /// The letters of the line `words` a frame drew, each where it is drawn: a line's place is
    /// put on a whole pixel as it is drawn (the tessellator's `round_text_to_pixels`, which the
    /// app leaves on), and a text field puts its line on one itself before that, so the places
    /// are compared as drawn, not as handed over.
    pub fn letters(output: egui::FullOutput, words: &str) -> Letters {
        use egui::emath::GuiRounding as _;
        fn walk(shape: &egui::Shape, into: &mut Vec<egui::epaint::TextShape>) {
            match shape {
                egui::Shape::Text(text) => into.push(text.clone()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let mut texts = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut texts));
        let pixels_per_point = output.pixels_per_point;
        output.drop_without_applying_deltas();
        let text = texts.into_iter().find(|text| text.galley.job.text == words).expect(words);
        let format = &text.galley.job.sections[0].format;
        let row = &text.galley.rows[0];
        let drawn_at = text.pos.round_to_pixels(pixels_per_point);
        let places = row.row.glyphs.iter().map(|glyph| (glyph.chr, drawn_at + row.pos.to_vec2() + glyph.pos.to_vec2()));
        ((format.font_id.clone(), format.extra_letter_spacing, format.color), places.collect())
    }

    /// Where a frame drew the line `words` (in a menu too), at its middle; `None` if it didn't.
    pub fn place_of(output: &egui::FullOutput, words: &str) -> Option<egui::Pos2> {
        output.shapes.iter().find_map(|clipped| text_place(&clipped.shape, words))
    }

    /// The middle of the list key called `words` ("Add", "Duplicate", "Delete", or an arrow) in
    /// the frame `ctx` drew last, for a click on it whether the keys show their names or, on a
    /// computer whose letters are wider, their pictures.
    pub fn list_key_place(ctx: &egui::Context, words: &str) -> Option<egui::Pos2> {
        let at = ListKey::ALL.into_iter().position(|key| key.words() == words)?;
        let drawn = ctx.data(|data| data.get_temp::<([Rect; 5], bool, f32)>(list_keys_drawn_id()))?;
        Some(drawn.0[at].center())
    }

    /// Where a frame drew `words` last, on top of the rest (in an open menu, say, when the same
    /// words are under it too); `None` if it didn't.
    pub fn place_on_top(output: &egui::FullOutput, words: &str) -> Option<egui::Pos2> {
        output.shapes.iter().rev().find_map(|clipped| text_place(&clipped.shape, words))
    }

    /// The middle of `words` in a shape, when it draws them.
    fn text_place(shape: &egui::Shape, words: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.job.text == words => {
                Some(text.pos + text.galley.rect.center().to_vec2())
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| text_place(shape, words)),
            _ => None,
        }
    }

    /// Where the last of `words` drawn was: in an open menu, which is drawn over what is under it,
    /// when the same words are also in the window (Duplicate is a list key and a menu's choice).
    pub fn last_place_of(output: &egui::FullOutput, words: &str) -> Option<egui::Pos2> {
        fn walk(shape: &egui::Shape, words: &str, into: &mut Vec<egui::Pos2>) {
            match shape {
                egui::Shape::Text(text) if text.galley.job.text == words => {
                    into.push(text.pos + text.galley.rect.center().to_vec2());
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, words, into)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, words, &mut found));
        found.pop()
    }

    /// The frames of a drag from `from` to `to`: the pointer presses there, goes in four steps,
    /// is held a frame, lets go, and one frame more.
    pub fn drag_frames(from: egui::Pos2, to: egui::Pos2) -> Vec<Vec<Event>> {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut frames = vec![vec![Event::PointerMoved(from)], vec![button(from, true)]];
        for step in 1..=4 {
            frames.push(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 4.0))]);
        }
        frames.extend([vec![], vec![button(to, false)], vec![]]);
        frames
    }

    /// The frames of a click at `at` with a button: the pointer goes there, presses, lets go,
    /// and one frame more for what the click opens.
    pub fn click_frames(at: egui::Pos2, button: PointerButton) -> [Vec<Event>; 4] {
        let press = |pressed| Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE };
        [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)], Vec::new()]
    }

    /// Two lines' letters are set the same way, each on the same spot.
    pub fn same_letters(shown: &Letters, typed: &Letters, what: &str) {
        assert_eq!(shown.0, typed.0, "{what}: set differently");
        assert_eq!(shown.1.len(), typed.1.len(), "{what}: other letters");
        for ((was, at), (now, to)) in shown.1.iter().zip(&typed.1) {
            assert_eq!(was, now, "{what}");
            assert!(
                at.distance(*to) < 0.001,
                "{what}: {was} moved from {:.5} {:.5} to {:.5} {:.5}",
                at.x,
                at.y,
                to.x,
                to.y
            );
        }
    }

    /// A key pressed, with nothing held.
    pub fn key(key: egui::Key) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
    }

    /// A context with only the toolkit's own fonts under the window's family names, as on a
    /// computer that has none of the fonts the window looks for.
    fn styled_without_the_computers_fonts() -> egui::Context {
        let ctx = styled();
        let mut fonts = egui::FontDefinitions::default();
        let plain = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        let fixed = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
        for cut in &CUTS {
            let own = if cut.face == Face::Words { &plain } else { &fixed };
            fonts.families.insert((cut.family)(), own.clone());
        }
        ctx.set_fonts(fonts);
        ctx.run_ui(RawInput::default(), |_| {}).drop_without_applying_deltas();
        ctx
    }

    /// A context with the window's fonts as [`font_definitions`] gives them for a computer with
    /// this interface font and this wide-coverage font of the computer's, and no book face.
    fn with_fonts(system: Option<Vec<u8>>, wide: Option<Vec<u8>>) -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(font_definitions(system, wide, None));
        ctx.run_ui(RawInput::default(), |_| {}).drop_without_applying_deltas();
        ctx
    }

    #[test]
    fn the_two_carried_faces_come_first_in_every_family_of_the_interface_on_every_computer() {
        // Nothing here is read from the computer, so this is every system's answer: with and
        // without a wide-coverage font and a book face.
        let stand_in = || Some(sp_render::bundled_regular().to_vec());
        for (system, wide, serif) in [
            (None, None, None),
            (stand_in(), None, None),
            (None, stand_in(), None),
            (None, None, stand_in()),
            (stand_in(), stand_in(), stand_in()),
        ] {
            let (has_system, has_wide) = (system.is_some(), wide.is_some());
            let fonts = font_definitions(system, wide, serif);
            // The computer's own fonts are last in every family, its interface font before its
            // wide one.
            let last: Vec<&str> = [("system", has_system), ("wide", has_wide)]
                .into_iter()
                .filter_map(|(name, there)| there.then_some(name))
                .collect();
            for (family, entries) in &fonts.families {
                let ends: Vec<&str> = entries[entries.len() - last.len()..].iter().map(String::as_str).collect();
                assert_eq!(ends, last, "{family:?}");
                assert!(!entries[..entries.len() - last.len()].iter().any(|name| name == "system" || name == "wide"));
            }
            for cut in &CUTS {
                let family = &fonts.families[&(cut.family)()];
                let bytes = |entry: &str| AsRef::<[u8]>::as_ref(&*fonts.font_data[entry].font).as_ptr();
                let (own, other) = match cut.face {
                    Face::Words => (INTER.as_ptr(), JETBRAINS_MONO.as_ptr()),
                    Face::Fixed => (JETBRAINS_MONO.as_ptr(), INTER.as_ptr()),
                };
                assert_eq!(family[0], cut.entry);
                assert_eq!(bytes(&family[0]), own, "{}: its own face first", cut.entry);
                assert_eq!(bytes(&family[1]), other, "{}: then the other carried face", cut.entry);
            }
            // The Bible page's book face and the slides' face for the marks keep their own
            // first place, with the interface's family behind them.
            let plain = &fonts.families[&FontFamily::Proportional];
            for (name, own) in [(READING, fonts.font_data.contains_key(READING)), (MARKS, true)] {
                let family = &fonts.families[&FontFamily::Name(name.into())];
                let behind = if own { &family[1..] } else { &family[..] };
                assert_eq!(own, family[0] == name, "{name}");
                assert_eq!(behind, &plain[..], "{name}: the interface's family behind it");
            }
        }
    }

    #[test]
    fn each_family_is_drawn_at_the_weight_the_design_gives_it() {
        let asked: Vec<(FontId, Face, f32)> = vec![
            (FontId::proportional(13.0), Face::Words, 400.0),
            (medium(13.0), Face::Words, 500.0),
            (semibold(13.0), Face::Words, 600.0),
            (title(13.0), Face::Words, 650.0),
            (bold(13.0), Face::Words, 700.0),
            (fixed(13.0), Face::Fixed, 400.0),
            (fixed_medium(13.0), Face::Fixed, 500.0),
            (fixed_semibold(13.0), Face::Fixed, 700.0),
            (fixed_bold(13.0), Face::Fixed, 700.0),
        ];
        assert_eq!(asked.len(), CUTS.len(), "a family the table lacks, or one no helper asks for");
        let fonts = font_definitions(None, None, None);
        for (font, face, weight) in asked {
            // The table has the design's weight for the family, and sets its entry one step
            // lighter (see `CUTS`), but for the big figure's cut.
            let cut = CUTS.iter().find(|cut| (cut.family)() == font.family).expect("in the table");
            assert_eq!((cut.face, cut.weight), (face, weight), "{:?}", font.family);
            let step = match (face, weight as u32) {
                (Face::Fixed, 500) => 0.0,
                (Face::Words, 650 | 700) => 50.0,
                _ => 100.0,
            };
            assert_eq!(cut.lighter, step, "{:?}", font.family);
            let weight = cut.drawn();
            let first = &fonts.font_data[&fonts.families[&font.family][0]];
            let coords: &[_] = first.tweak.coords.as_ref();
            let of = |tag: &[u8; 4]| {
                let mut found = coords.iter().filter(|(axis, _)| axis.to_be_bytes() == *tag).map(|(_, value)| *value);
                (found.next(), found.next())
            };
            assert_eq!(of(b"wght"), (Some(weight), None), "{:?}", font.family);
            let carried = if face == Face::Words { INTER } else { JETBRAINS_MONO };
            assert_eq!(AsRef::<[u8]>::as_ref(&*first.font).as_ptr(), carried.as_ptr(), "{:?}", font.family);
            // The words' face is told a size it has (14 to 32); the fixed-width face has no
            // such setting.
            match (face, of(b"opsz")) {
                (Face::Words, (Some(size), None)) => assert!((14.0..=32.0).contains(&size), "{:?}", font.family),
                (Face::Fixed, (None, None)) => {}
                (_, other) => panic!("{:?}: optical size {other:?}", font.family),
            }
        }
        // A button of the toolkit's own is set in the cut for buttons.
        let ctx = styled();
        assert_eq!(ctx.global_style().text_styles[&egui::TextStyle::Button], medium(13.0));
    }

    #[test]
    fn the_chosen_side_of_a_switch_is_set_heavier_and_no_wider_than_its_room() {
        // Ordinary words are heavier on the chosen side; capitals in the fixed-width face keep
        // their one cut.
        assert_eq!(SwitchLook::views().chosen_font(), semibold(12.5));
        assert_eq!(SwitchLook::small_capitals().chosen_font(), SwitchLook::small_capitals().font);
        let ctx = styled();
        drawn(&ctx, vec![], |ui| {
            let look = SwitchLook::views();
            for words in ["Service", "Bible", "Edit", "\u{411}\u{438}\u{431}\u{43b}\u{438}\u{44f}"] {
                // A choice's room holds its words in either cut, with the padding either side.
                let room = pill_width(ui, words, &look) - 2.0 * look.pad;
                for font in [look.font.clone(), look.chosen_font()] {
                    assert!(spaced(ui, words, font, TEXT, look.spacing).size().x <= room, "{words}");
                }
            }
        })
        .textures_delta
        .clear();
    }

    #[test]
    fn the_carried_faces_are_the_versions_named_and_draw_the_interfaces_letters() {
        // The version each file names itself (its name table says "Version 4.001" and "Version
        // 2.304", in two-byte letters).
        let named = |bytes: &[u8], words: &str| {
            let wide: Vec<u8> = words.encode_utf16().flat_map(u16::to_be_bytes).collect();
            bytes.windows(wide.len()).any(|part| part == wide)
        };
        assert!(named(INTER, "Version 4.001"));
        assert!(named(JETBRAINS_MONO, "Version 2.304"));
        // Latin and Cyrillic letters, figures, and the marks the window draws as letters come
        // from the carried faces alone, in every family: none is left to the computer.
        let ctx = with_fonts(None, None);
        let fonts = font_definitions(None, None, None);
        let letters =
            "AaZz09\u{416}\u{44f}\u{407}\u{491}\u{d1}\u{df}:/%\u{b7}\u{2026}\u{2014}\u{25be}\u{25b8}\u{2713}\u{d7}";
        for cut in &CUTS {
            let family = (cut.family)();
            let carried: Vec<&String> = fonts.families[&family].iter().take(2).collect();
            ctx.fonts_mut(|fonts| {
                let has = fonts.characters(&family);
                for letter in letters.chars() {
                    let from = has.get(&letter).unwrap_or_else(|| panic!("{family:?} has no {letter:?}"));
                    assert!(
                        from.iter().any(|name| carried.contains(&name)),
                        "{family:?} draws {letter:?} from {from:?}"
                    );
                }
            });
        }
    }

    #[test]
    fn a_letter_neither_carried_face_has_is_drawn_from_the_computers_fonts() {
        // The slides' face stands in for the computer's own interface font or its wide-coverage
        // font, so this holds on a computer with neither: it has this letter and neither carried
        // face (nor the toolkit's own fonts) does.
        let letter = '\u{255}';
        let stand_in = || Some(sp_render::bundled_regular().to_vec());
        let without = with_fonts(None, None);
        for with in [with_fonts(stand_in(), None), with_fonts(None, stand_in())] {
            for cut in &CUTS {
                let font = FontId::new(13.0, (cut.family)());
                assert!(!without.fonts_mut(|fonts| fonts.has_glyph(&font, letter)), "{:?}", font.family);
                assert!(with.fonts_mut(|fonts| fonts.has_glyph(&font, letter)), "{:?}", font.family);
                assert!(with.fonts_mut(|fonts| fonts.glyph_width(&font, letter)) > 0.0, "{:?}", font.family);
            }
        }
        // A Bible's name in Hebrew or Arabic is letters in the window as it is set up, on a Mac
        // (from Arial Unicode), Windows (Segoe UI) and Linux (DejaVu Sans, where it is installed).
        let ctx = styled();
        let own = ctx.fonts(|fonts| {
            let data = &fonts.definitions().font_data;
            data.contains_key("system") || data.contains_key("wide")
        });
        if own {
            for letter in ['\u{5d1}', '\u{639}'] {
                assert!(ctx.fonts_mut(|fonts| fonts.has_glyph(&FontId::proportional(13.0), letter)), "{letter:?}");
            }
        }
        // Where this computer has a wide-coverage font, a Chinese character is a letter in the
        // window as it is set up.
        let ctx = styled();
        let wide = ctx.fonts(|fonts| fonts.definitions().font_data.contains_key("wide"));
        let chinese = ctx.fonts_mut(|fonts| fonts.has_glyph(&FontId::proportional(13.0), '\u{4e2d}'));
        if cfg!(target_os = "macos") {
            assert!(wide && chinese, "a Mac has Arial Unicode");
        }
    }

    #[test]
    fn a_label_stands_at_the_same_height_in_a_key_in_both_faces() {
        // A key's label is centred on its line (the face's own ascent and descent). In both
        // carried faces a capital's height is centred in that line to within a twentieth of the
        // size, so capitals stand in the middle of a key with nothing measured on one computer.
        let ctx = with_fonts(None, None);
        for cut in &CUTS {
            for size in [10.0, 11.0, 12.5, 15.0] {
                let font = FontId::new(size, (cut.family)());
                let galley = ctx.fonts_mut(|fonts| fonts.layout_no_wrap("H".to_owned(), font.clone(), TEXT));
                let glyph = &galley.rows[0].glyphs[0];
                let ink = glyph.uv_rect;
                let top = glyph.pos.y + ink.offset.y;
                let bottom = top + ink.size.y;
                let off = (top + bottom) / 2.0 - galley.size().y / 2.0;
                assert!(off.abs() <= 0.05 * size + 0.5, "{:?} at {size}: {off} off the middle", font.family);
            }
        }
    }

    #[test]
    fn a_name_retyped_in_place_keeps_its_letters_where_and_as_they_were_and_the_room_it_was_given() {
        // The faces and sizes the window's names are set in, the capitals of a heading, and a
        // name with letters only the wide face has (where the computer has one).
        let mut looks = vec![(Lettering::cap(TEXT_DIM), "Worship \u{793c}\u{62dd}")];
        for size in [11.5, 12.0, 12.5, 13.0, 13.5, 14.0] {
            looks.push((Lettering::plain(FontId::proportional(size), TEXT_DIM), "Evening"));
            looks.push((Lettering::plain(semibold(size), TEXT), "Sunday Morning"));
            looks.push((Lettering::plain(fixed(size), TEXT_FAINT), "Kids 10:30"));
        }
        // Where names start: the toolkit lays the window out on a grid of 1/32 of a point, and
        // so does the field; a name starts on it wherever it is drawn.
        let starts = [pos2(40.0, 30.0), pos2(40.25, 30.5), pos2(46.3125, 21.75), pos2(52.59375, 47.09375)];
        let cases: Vec<_> = looks.iter().flat_map(|look| starts.map(|start| (start, look))).collect();
        for ctx in [styled(), styled_without_the_computers_fonts()] {
            for &(start, (look, words)) in &cases {
                let what = format!("{words} in {:?} at {start:?}", look.font);
                let shown = if look.capitals { words.to_uppercase() } else { (*words).to_owned() };
                let label = drawn(&ctx, vec![], |ui| {
                    if look.capitals {
                        cap(ui, start, Align2::LEFT_CENTER, words, look.ink);
                    } else {
                        ui.painter().text(start, Align2::LEFT_CENTER, words, look.font.clone(), look.ink);
                    }
                });
                let shown_letters = letters(label, &shown);
                let mut typed = (*words).to_owned();
                let mut place = Rect::NOTHING;
                let mut field = |ctx: &egui::Context| {
                    drawn(ctx, vec![], |ui| {
                        let response = rename_field_at(ui, "test", true, &mut typed, look, start, 300.0);
                        place = response.rect;
                    })
                };
                field(&ctx).drop_without_applying_deltas();
                let typed_letters = letters(field(&ctx), &shown);
                same_letters(&shown_letters, &typed_letters, &what);
                assert!(ctx.memory(|memory| memory.focused().is_some()), "{what}: it has the keyboard");
                let height = ctx.fonts_mut(|fonts| {
                    let laid = fonts.layout_no_wrap(shown.clone(), look.font.clone(), look.ink).size().y;
                    laid.max(fonts.row_height(&look.font))
                });
                // The edge goes round the room given, 4.5 out at the sides and 2.5 above and
                // below the line, centred on it (taller by at most the toolkit's grid).
                let across = (place.min.x - (start.x - 4.5)).abs().max((place.max.x - 304.5).abs());
                assert!(across < 0.001, "{what}: {place:?} is not the room given");
                assert!((place.center().y - start.y).abs() < 0.001, "{what}: {place:?} is not centred on the line");
                let extra = place.height() - 5.0 - height;
                let grid = egui::emath::GUI_ROUNDING;
                assert!((-0.001..=2.0 * grid + 0.001).contains(&extra), "{what}: {place:?} is {extra} taller");
            }
        }
    }

    /// A name goes on being typed when its row moves, as a phone or a command changes the list, and the
    /// next name of that kind is typed at its own end.
    #[test]
    fn a_name_being_retyped_keeps_the_keyboard_when_its_row_moves() {
        let ctx = styled();
        let look = Lettering::plain(FontId::proportional(13.0), TEXT);
        let field = |above: usize, starts: bool, typed: &mut String, events: Vec<Event>| {
            let output = drawn(&ctx, events, |ui| {
                for row in 0..above {
                    ui.label(format!("Row {row}"));
                }
                rename_field_at(ui, "test", starts, typed, &look, pos2(40.0, 30.0 + 20.0 * above as f32), 300.0);
            });
            output.drop_without_applying_deltas();
        };
        let letters = |words: &str| vec![Event::Text(words.to_owned())];
        let mut typed = "Sunday".to_owned();
        field(1, true, &mut typed, vec![]);
        field(1, false, &mut typed, letters(" at"));
        field(3, false, &mut typed, letters(" 10"));
        field(0, false, &mut typed, letters("!"));
        assert_eq!(typed, "Sunday at 10!");
        let mut next = "Youth on Friday evening".to_owned();
        field(2, true, &mut next, vec![]);
        field(2, false, &mut next, letters("!"));
        assert_eq!(next, "Youth on Friday evening!");
    }

    #[test]
    fn chooser_drags_move_within_sections_and_a_short_drag_opens_the_row() {
        use crate::service::Item;
        let ctx = styled();
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("River", "Words\n"))]);
        let mut state = HomeState {
            playlist_open: true,
            chooser_open: true,
            song_keys: vec!["river".into()],
            ..HomeState::default()
        };
        state.services.list[0].name = "Morning".into();
        state.services.add_service();
        state.services.rename_at(1, "Evening");
        state.services.add(Item::song("one", "One"));
        state.services.chosen = Some(0);
        state.libraries = ["Hymns", "Youth"].map(|name| crate::libraries::Library::new(name.into())).to_vec();
        let frame = |state: &mut HomeState, events| drawn(&ctx, events, |ui| chooser(ui, &show, state));
        let at = |state: &mut HomeState, name| {
            let output = frame(state, vec![]);
            let place = place_on_top(&output, name).expect(name);
            output.drop_without_applying_deltas();
            place
        };
        let drag = |state: &mut HomeState, from, to| {
            for events in drag_frames(from, to) {
                frame(state, events).drop_without_applying_deltas();
            }
        };

        let evening = at(&mut state, "Evening");
        let hymns = at(&mut state, "Hymns");
        state.services.changed = false;
        drag(&mut state, evening, hymns);
        assert!(!state.services.changed, "a playlist cannot land in the libraries");
        assert_eq!((state.services.current, state.services.chosen), (1, Some(0)));

        let morning = at(&mut state, "Morning");
        drag(&mut state, evening, morning - vec2(0.0, 8.0));
        assert_eq!(state.services.list[0].name, "Evening");
        assert_eq!((state.services.current, state.services.chosen), (0, Some(0)));
        assert!(state.chooser_open && state.playlist_open);

        let youth = at(&mut state, "Youth");
        let all = at(&mut state, t("left.all_presentations", "All Presentations"));
        drag(&mut state, youth, all);
        assert!(!state.libraries_changed, "All Presentations is outside the library rows");
        drag(&mut state, youth, hymns - vec2(0.0, 8.0));
        assert!(state.libraries_changed);
        assert_eq!(state.libraries[0].name, "Youth");
        assert!(all.y < at(&mut state, "Youth").y, "All Presentations stays first");

        let morning = at(&mut state, "Morning");
        drag(&mut state, morning, morning + vec2(0.0, 10.0));
        assert_eq!(state.services.front().name, "Morning");
        assert!(state.playlist_open && !state.chooser_open);

        state.chooser_open = true;
        let evening = at(&mut state, "Evening");
        for (step, events) in drag_frames(pos2(evening.x, 650.0), evening).into_iter().enumerate() {
            if step == 2 {
                egui::DragAndDrop::set_payload(&ctx, SongDrag(vec![0]));
            }
            frame(&mut state, events).drop_without_applying_deltas();
        }
        assert_eq!(state.services.list[0].items, [Item::song("one", "One"), Item::song("river", "River")]);
        assert_eq!(state.services.front().name, "Morning");
    }

    /// A library that names songs whose files are gone (the app was ended while deleting them) counts
    /// the ones it lists, and keeps the others' names for when their files come back.
    #[test]
    fn a_library_counts_the_songs_that_are_here() {
        let song = |title: &str| std::sync::Arc::new(sp_model::parse_song_text(title, "Words"));
        let mut show = Show::new(vec![song("One"), song("Two"), song("Three")]);
        let mut hymns = crate::libraries::Library::new("Hymns".into());
        hymns.songs = ["one", "gone", "two", "later"].map(str::to_owned).to_vec();
        let mut state = HomeState {
            song_keys: ["one", "two", "three"].map(str::to_owned).to_vec(),
            libraries: vec![hymns.clone(), crate::libraries::Library::new("Empty".into())],
            ..HomeState::default()
        };
        assert_eq!(*library_counts(&show, &mut state), [2, 0]);
        assert_eq!(state.libraries[0], hymns, "it still names them");
        // Drawn on its row in the chooser, All Presentations' three on its own.
        let ctx = styled();
        let output = drawn(&ctx, vec![], |ui| chooser(ui, &show, &mut state));
        let row = place_of(&output, "Hymns").expect("the library's row").y;
        let number = place_of(&output, "2").expect("the number of its presentations").y;
        assert!((number - row).abs() < CHOOSER_ROW / 2.0, "{number} beside {row}");
        assert_eq!(place_of(&output, "4"), None, "nor those it only names");
        output.drop_without_applying_deltas();
        // The file of one of them came, from another computer.
        show.add_presentation(song("Later"));
        state.song_keys.push("later".to_owned());
        state.lists.songs.check(&show, &state.song_keys, state.hidden_slots(), &state.removed_songs);
        assert_eq!(*library_counts(&show, &mut state), [3, 0]);
        state.removed_songs.push(0);
        state.lists.songs.check(&show, &state.song_keys, state.hidden_slots(), &state.removed_songs);
        assert_eq!(*library_counts(&show, &mut state), [2, 0]);
    }

    #[test]
    fn chooser_row_menus_keep_their_existing_actions() {
        for (name, delete, export) in [("Morning", "Delete Playlist", true), ("Hymns", "Delete Library", false)] {
            let ctx = styled();
            let show = Show::new(Vec::new());
            let mut state = HomeState::default();
            state.services.list[0].name = "Morning".into();
            state.services.add_service();
            state.libraries.push(crate::libraries::Library::new("Hymns".into()));
            let mut frame = |events| drawn(&ctx, events, |ui| chooser(ui, &show, &mut state));
            let output = frame(vec![]);
            let at = place_on_top(&output, name).expect(name);
            output.drop_without_applying_deltas();
            for events in click_frames(at, PointerButton::Secondary) {
                frame(events).drop_without_applying_deltas();
            }
            let output = frame(vec![]);
            assert!(place_on_top(&output, "Rename").is_some());
            assert!(place_on_top(&output, delete).is_some());
            assert_eq!(place_on_top(&output, "Take to Another Computer\u{2026}").is_some(), export);
            assert!(place_on_top(&output, "Move Up").is_none());
            assert!(place_on_top(&output, "Move Down").is_none());
            output.drop_without_applying_deltas();
        }
    }

    #[test]
    fn the_chooser_ends_with_two_inset_add_songs_keys() {
        let ctx = styled();
        let show = Show::new(Vec::new());
        let mut state = HomeState { chooser_open: true, ..HomeState::default() };
        let mut frame = || {
            drawn(&ctx, vec![], |ui| {
                ui.set_max_width(LEFT_WIDTH);
                chooser(ui, &show, &mut state);
            })
        };
        for _ in 0..3 {
            frame().drop_without_applying_deltas();
        }
        let output = frame();
        assert!(output.viewport_output[&egui::ViewportId::ROOT].repaint_delay > std::time::Duration::from_secs(1));

        let names = ["Import Folder…", "Free Songbooks…"];
        let descriptions = ["Folders become libraries", "Shared by churches"];
        let mut words = Vec::new();
        let mut faces = Vec::new();
        let mut edges = Vec::new();
        let mut library_row = None;
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::Text(text) => words.push(text.galley.text()),
                egui::Shape::Rect(rect) if rect.fill == kit::KEY => faces.push(rect.rect),
                egui::Shape::Rect(rect) if rect.fill == Color32::BLACK => edges.push(rect.rect),
                egui::Shape::Rect(rect) if rect.fill == CARD => library_row = Some(rect.rect),
                _ => {}
            }
        }
        assert!(words.ends_with(&["ADD SONGS", names[0], descriptions[0], names[1], descriptions[1]]), "{words:?}");
        let row = library_row.expect("the chosen All Presentations row");
        assert_eq!(faces.len(), 2);
        assert_eq!(edges.len(), 2);
        for (index, (face, edge)) in faces.iter().zip(&edges).enumerate() {
            assert_eq!(face.min.x, row.min.x + 8.0);
            assert_eq!(face.max.x, row.max.x - 8.0);
            assert_eq!(edge.max.y, face.max.y + 2.0);
            let name = place_of(&output, names[index]).expect("the key's name");
            let description = place_of(&output, descriptions[index]).expect("the key's description");
            assert!(face.contains(name) && face.contains(description) && name.y < description.y);
        }
        assert_eq!(faces[1].min.y, edges[0].max.y + 8.0);
        output.drop_without_applying_deltas();
    }

    #[test]
    fn another_playlist_renamed_in_the_chooser_leaves_the_one_in_front_open() {
        use crate::service::{Item, Service};
        let ctx = styled();
        let show = Show::new(Vec::new());
        let mut state = HomeState { playlist_open: true, chooser_open: true, ..HomeState::default() };
        state.services.list[0].name = "Morning".to_owned();
        state.services.list.push(Service {
            name: "Evening".to_owned(),
            items: vec![Item::song("a", "A")],
            uids: Default::default(),
            origin: None,
        });
        state.services.current = 1;
        state.services.chosen = Some(0);
        let frame = |state: &mut HomeState, events: Vec<Event>| {
            drawn(&ctx, events, |ui| chooser(ui, &show, state)).drop_without_applying_deltas();
        };
        state.renaming_service = Some((0, "Morning".to_owned()));
        state.rename_started = true;
        frame(&mut state, vec![]);
        frame(&mut state, vec![Event::Text(" Service".to_owned())]);
        frame(&mut state, vec![key(egui::Key::Enter)]);
        assert!(state.renaming_service.is_none());
        assert_eq!(state.services.list[0].name, "Morning Service", "renamed where it is");
        assert_eq!(state.services.list[1].name, "Evening");
        assert_eq!((state.services.current, state.services.chosen), (1, Some(0)), "Evening stays open, its item too");
    }

    #[test]
    fn a_playlist_or_library_renamed_in_the_chooser_stays_put_return_keeps_it_and_escape_puts_it_back() {
        let ctx = styled();
        let show = Show::new(Vec::new());
        let mut state = HomeState { playlist_open: true, ..HomeState::default() };
        state.services.list[0].name = "Sunday Morning".to_owned();
        state.libraries.push(crate::libraries::Library::new("Hymns".to_owned()));
        let library = state.libraries[0].id;
        let height = std::cell::Cell::new(0.0);
        let chooser_frame = |state: &mut HomeState, events: Vec<Event>| {
            drawn(&ctx, events, |ui| {
                chooser(ui, &show, state);
                height.set(ui.min_rect().height());
            })
        };
        let playlist = letters(chooser_frame(&mut state, vec![]), "Sunday Morning");
        let hymns = letters(chooser_frame(&mut state, vec![]), "Hymns");
        let tall = height.get();
        // The open playlist's name is set heavier; a library not open, plainly.
        assert_eq!(playlist.0.0, semibold(14.0));
        assert_eq!(hymns.0.0, FontId::proportional(14.0));
        for which in ["playlist", "library"] {
            let (words, before) = if which == "playlist" { ("Sunday Morning", &playlist) } else { ("Hymns", &hymns) };
            for (press, kept) in [(egui::Key::Enter, true), (egui::Key::Escape, false)] {
                if which == "playlist" {
                    state.renaming_service = Some((0, words.to_owned()));
                } else {
                    state.renaming_library = Some((library, words.to_owned()));
                }
                state.rename_started = true;
                chooser_frame(&mut state, vec![]).drop_without_applying_deltas();
                same_letters(before, &letters(chooser_frame(&mut state, vec![]), words), which);
                assert_eq!(height.get(), tall, "{which}: the chooser is as tall as it was");
                chooser_frame(&mut state, vec![Event::Text(" Two".to_owned())]).drop_without_applying_deltas();
                chooser_frame(&mut state, vec![key(press)]).drop_without_applying_deltas();
                let name = if which == "playlist" {
                    state.services.front().name.clone()
                } else {
                    state.libraries[0].name.clone()
                };
                assert!(state.renaming_service.is_none() && state.renaming_library.is_none(), "{which}: done");
                assert_eq!(name, if kept { format!("{words} Two") } else { words.to_owned() }, "{which}");
                // Back as it was, for the next round.
                state.services.list[0].name = "Sunday Morning".to_owned();
                state.libraries[0].name = "Hymns".to_owned();
            }
        }
    }

    #[test]
    fn a_header_or_placeholder_renamed_in_the_playlist_keeps_its_capitals_spacing_and_place() {
        use crate::service::Item;
        let ctx = styled();
        let show = Show::new(Vec::new());
        let mut state = HomeState { playlist_open: true, ..HomeState::default() };
        state.services.list[0].items =
            vec![Item::Header { name: "Worship".to_owned() }, Item::Placeholder { name: "Offering".to_owned() }];
        let mut commands = Vec::new();
        let mut items_frame = |state: &mut HomeState, events: Vec<Event>| {
            drawn(&ctx, events, |ui| playlist_items(ui, &show, state, &mut commands))
        };
        let header = letters(items_frame(&mut state, vec![]), "WORSHIP");
        let placeholder = letters(items_frame(&mut state, vec![]), "Offering");
        assert_eq!(header.0, (fixed_semibold(11.5), 0.6, TEXT_DIM), "as a small capital label");
        for (at, words, before) in [(0, "WORSHIP", &header), (1, "Offering", &placeholder)] {
            state.rename_item(at);
            items_frame(&mut state, vec![]).drop_without_applying_deltas();
            same_letters(before, &letters(items_frame(&mut state, vec![]), words), words);
            items_frame(&mut state, vec![key(egui::Key::Escape)]).drop_without_applying_deltas();
            assert!(state.renaming_header.is_none(), "{words}: Escape ends it");
        }
        assert_eq!(state.services.front().items[0].title(), "Worship", "Escape keeps the name it had");
    }

    const ROW_WIDTH: f32 = 224.0;

    /// A title that takes two lines of a row, whole, in each system's interface face (SF on a
    /// Mac, Segoe UI on Windows, DejaVu Sans on Linux, a wide face or a narrow one): a longer
    /// one is cut in a wide face, a shorter one fits a line of a narrow face.
    fn two_title() -> &'static str {
        "Blessed Be the Tie That Binds"
    }

    /// A row of a playlist's items, numbered, with this title.
    fn item_look(title: &str) -> ListRow<'_> {
        ListRow { number: Some(1), title, ..ListRow::default() }
    }

    #[test]
    fn a_row_is_42_high_for_one_line_of_title_and_48_for_two() {
        let ctx = styled();
        let one = row_shape(&ctx, &item_look("Blessed Assurance"), ROW_WIDTH);
        let two = row_shape(&ctx, &item_look(two_title()), ROW_WIDTH);
        assert_eq!((one.lines.len(), one.height), (1, 42.0));
        assert_eq!((two.lines.len(), two.height), (2, 48.0), "{:?}", two.lines);
        // A version's pill adds its gap and its height under the title block.
        let pilled = |title| ListRow { version: Some(("Youth", false)), ..item_look(title) };
        assert_eq!(row_shape(&ctx, &pilled(two_title()), ROW_WIDTH).height, 7.0 + 34.0 + 3.0 + 15.0 + 7.0);
        assert_eq!(row_shape(&ctx, &pilled("Blessed Assurance"), ROW_WIDTH).height, ROW_WITH_PILL, "as before");
    }

    #[test]
    fn the_room_for_a_title_is_142_and_120_after_a_kinds_mark() {
        let ctx = styled();
        let passage = ListRow { icon: Some(Icon::Book), ..item_look("Psalm 23") };
        assert_eq!(row_shape(&ctx, &item_look("Blessed Assurance"), ROW_WIDTH).room, 142.0);
        assert_eq!(row_shape(&ctx, &passage, ROW_WIDTH).room, 120.0);
    }

    #[test]
    fn each_kind_of_row_has_its_mark_and_a_song_has_none() {
        assert_eq!(kind_mark(RowKind::Song), None);
        let kinds = [
            (RowKind::Passage, Icon::KindPassage, "A Bible passage"),
            (RowKind::Video, Icon::KindVideo, "A video"),
            (RowKind::Picture, Icon::KindPicture, "A picture"),
            (RowKind::MediaPlaylist, Icon::KindPlaylist, "A media playlist, played in turn"),
            (RowKind::Place, Icon::KindPlace, "An empty place"),
        ];
        for (kind, mark, words) in kinds {
            assert_eq!(kind_mark(kind), Some(mark));
            // Each says what it is when the pointer rests on it.
            assert_eq!(kind_words(mark), words);
        }
        assert_eq!(kind_words(Icon::Book), "", "a mark of another list says nothing here");
    }

    #[test]
    fn a_kinds_mark_is_dim_and_in_full_ink_on_the_open_row_and_the_row_on_screen() {
        let video = || ListRow { icon: Some(Icon::KindVideo), ..item_look("Welcome") };
        assert_eq!(kind_ink(&video()), TEXT_DIM);
        assert_eq!(kind_ink(&ListRow { chosen: true, ..video() }), TEXT);
        assert_eq!(kind_ink(&ListRow { live: true, ..video() }), TEXT);
        // What the row names has gone: fainter. An empty place is faint by its words alone.
        assert_eq!(kind_ink(&ListRow { faint: true, ..video() }), TEXT_DIM.gamma_multiply(0.45));
        let place = ListRow { icon: Some(Icon::KindPlace), faint: true, ..item_look("Sermon") };
        assert_eq!(kind_ink(&place), TEXT_DIM);
        // The mark is 16 across, and the room for the title is what it was.
        assert_eq!(KIND_MARK, 16.0);
    }

    #[test]
    fn choosing_a_row_keeps_its_height_and_the_plain_face_breaks_where_the_heavy_one_does() {
        let ctx = styled();
        for title in [
            "Showers of Blessing",
            "Tell Me the Story of Jesus",
            two_title(),
            "When I Survey the Wondrous Cross and Every Blessing Besides",
            "Слушайте повесть любви в простоте,",
            "Благословений потоки",
        ] {
            let chosen = row_shape(&ctx, &ListRow { chosen: true, ..item_look(title) }, ROW_WIDTH);
            let unchosen = row_shape(&ctx, &item_look(title), ROW_WIDTH);
            assert_eq!((chosen.height, &chosen.lines), (unchosen.height, &unchosen.lines), "{title}");
            let plain: Vec<String> = unchosen.title.rows.iter().map(|row| row.text()).collect();
            assert_eq!(plain, unchosen.lines, "the plain face breaks where the heavy one does: {title}");
            assert!(unchosen.title.size().x <= unchosen.room + 1.0, "{title}: plain is no wider than the room");
        }
    }

    #[test]
    fn a_word_longer_than_a_line_is_cut_by_letters_and_a_title_cut_after_two_lines_says_it_whole_on_hover() {
        let ctx = styled();
        let word = "Supercalifragilisticexpialidocious";
        let shape = row_shape(&ctx, &item_look(word), ROW_WIDTH);
        assert_eq!(shape.lines.len(), 2, "{:?}", shape.lines);
        assert!(shape.lines[0].len() > 5 && !shape.lines[0].ends_with('\u{2026}'));
        assert!(shape.hover.is_none(), "{word} fits in two lines whole");
        let title =
            "When I Survey the Wondrous Cross on Which the Prince of Glory Died, My Richest Gain I Count But Loss";
        let cut = row_shape(&ctx, &item_look(title), ROW_WIDTH);
        assert_eq!(cut.lines.len(), 2);
        assert!(cut.lines[1].ends_with('\u{2026}'), "{:?}", cut.lines);
        assert_eq!(cut.hover.as_deref(), Some(title));
        let whole = row_shape(&ctx, &item_look(two_title()), ROW_WIDTH);
        assert!(whole.hover.is_none(), "a title that shows whole needs no hover text");
    }

    #[test]
    fn a_tag_never_shortens_a_title_it_follows_it_or_takes_a_line_or_goes_to_the_hover_text() {
        let ctx = styled();
        let song = |title, tag| {
            let look = ListRow { tag: Some(tag), count: Some(3), title, ..ListRow::default() };
            row_shape(&ctx, &look, ROW_WIDTH)
        };
        let place = |shape: &RowShape| shape.tag.as_ref().map(|tag| tag.1);
        // A short title: the tag follows it on its line.
        let short = song("Grace", "Youth");
        assert!(matches!(place(&short), Some(TagPlace::After(_))), "{:?}", place(&short));
        assert_eq!(short.height, 42.0);
        // Titles that fill their lines whatever the face (the interface is drawn in the
        // system's, and a title that fills a line on a Mac leaves room on Windows): the most of
        // these words a row shows whole in so many lines. The words after the first are short,
        // so a full line has less room left than the tag needs.
        let words: Vec<&str> =
            "Showers of joy for all of us to see and to be in now as we go on day by day so we may see His way"
                .split(' ')
                .collect();
        let bare = |title: &str| row_shape(&ctx, &ListRow { count: Some(3), title, ..ListRow::default() }, ROW_WIDTH);
        let fullest = |lines: usize| {
            (1..=words.len())
                .map(|count| words[..count].join(" "))
                .take_while(|title| {
                    let shape = bare(title);
                    shape.lines.len() <= lines && shape.hover.is_none()
                })
                .last()
                .expect("a title that fits")
        };
        // A title of one line that fills it: the tag has a line of its own, and the row is 48.
        let title = fullest(1);
        let full = song(&title, "Youth");
        assert_eq!(full.lines.len(), 1, "{:?}", full.lines);
        assert_eq!(place(&full), Some(TagPlace::OwnLine), "{title}");
        assert_eq!(full.height, 48.0);
        assert!(full.hover.is_none());
        // Two lines, the second too full for the tag: it goes into the hover text.
        let title = fullest(2);
        let two = song(&title, "Youth");
        assert_eq!(two.lines.len(), 2, "{:?}", two.lines);
        assert_eq!(place(&two), Some(TagPlace::Hover), "{title}");
        assert_eq!(two.hover, Some(format!("{title} \u{b7} Youth")));
        assert_eq!(two.height, 48.0);
        // The title breaks the same with or without the tag.
        assert_eq!(bare(&title).lines, two.lines);
    }

    #[test]
    fn the_more_button_stands_4_from_the_rows_end_and_the_row_is_as_tall_as_its_title() {
        let ctx = styled();
        for (title, height) in [("Blessed Assurance", 42.0), (two_title(), 48.0)] {
            let mut found = None;
            let output = drawn(&ctx, vec![], |ui| {
                ui.set_max_width(ROW_WIDTH);
                let (response, more) = list_row(ui, &item_look(title));
                found = Some((response.rect, more));
            });
            output.drop_without_applying_deltas();
            let (row, more) = found.expect("drawn");
            assert_eq!(row.height(), height, "{title}");
            assert_eq!(more.size(), vec2(26.0, 26.0));
            assert_eq!(more.max.x, row.max.x - 4.0);
            assert_eq!(more.center().y, row.center().y);
            // Its dots sit 17 from the end less the button's half: 4 + 13.
            assert_eq!(row.max.x - more.center().x, 4.0 + 13.0);
        }
    }

    #[test]
    fn the_visible_rows_of_a_list_of_different_heights_are_found_by_where_each_starts() {
        // Rows 48, 42, 48, 42 high.
        let tops = [0.0, 48.0, 90.0, 138.0, 180.0];
        let view = |from: f32, to: f32| rows_in_view(&tops, Rect::from_min_max(pos2(0.0, from), pos2(10.0, to)));
        assert_eq!(view(0.0, 40.0), (0, 1));
        assert_eq!(view(47.0, 50.0), (0, 2), "a row is in view while any of it is");
        assert_eq!(view(48.0, 90.0), (1, 2));
        assert_eq!(view(100.0, 400.0), (2, 4));
        assert_eq!(rows_in_view(&[0.0], Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 50.0))), (0, 0));
    }

    #[test]
    fn the_song_finder_finds_what_playlist_song_finds() {
        let songs: Vec<Arc<sp_model::Presentation>> = ["Alpha", "Beta", "Beta", "Gamma", "Delta", "Alpha"]
            .iter()
            .map(|title| Arc::new(sp_model::parse_song_text(title, "Words\n")))
            .collect();
        let show = Show::new(songs.clone());
        let mut keys: Vec<String> = ["alpha.txt", "beta.txt", "beta-2.txt", "gamma.txt", "delta.txt"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        keys.push("alpha.txt".to_owned());
        let mut state = HomeState { song_keys: keys, ..HomeState::default() };
        let mut asked: Vec<String> = ["alpha.txt", "beta.txt", "gamma.txt", "delta.txt", "nothing.txt", "title:Alpha"]
            .iter()
            .map(|key| (*key).to_owned())
            .collect();
        asked.extend(["title:Beta", "title:Gamma", "title:Delta", "title:Nobody", "", "title:"].map(str::to_owned));
        asked.extend(songs.iter().map(|song| song.id.to_string()));
        asked.push(sp_model::Uuid::new_v4().to_string());
        // Delta is taken out, with its key, id and title.
        state.removed_songs.push(4);
        let finder = SongFinder::new(&show, &state);
        for key in &asked {
            assert_eq!(finder.find(key), playlist_song(&show, &state, key), "key {key:?}");
        }
        assert_eq!(finder.find("title:Gamma"), Some(3));
        assert_eq!(finder.find("title:Beta"), None, "two songs have it");
        assert_eq!(finder.find("delta.txt"), None, "taken out");
        // The first of two songs that share a key is taken out: the key finds neither, as
        // `playlist_song` has it (the first song is the one the key names).
        state.removed_songs = vec![0];
        let finder = SongFinder::new(&show, &state);
        for key in &asked {
            assert_eq!(finder.find(key), playlist_song(&show, &state, key), "key {key:?}");
        }
        assert_eq!(finder.find("alpha.txt"), None, "the first song of the key is taken out");
    }

    /// Draws the right column, as the home window does in a window 1280 by 800, with these events
    /// at this time, and what it asked.
    fn right_column_frame(
        ctx: &egui::Context,
        show: &Show,
        state: &mut HomeState,
        events: Vec<Event>,
        time: f64,
    ) -> Vec<Command> {
        right_column_in(ctx, show, state, events, time, vec2(1280.0, 800.0)).0
    }

    /// The same in a window of `size`, with its tool tabs: what it asked, and how soon it asked
    /// to be drawn again (nothing for "not until something happens").
    fn right_column_in(
        ctx: &egui::Context,
        show: &Show,
        state: &mut HomeState,
        events: Vec<Event>,
        time: f64,
        size: egui::Vec2,
    ) -> (Vec<Command>, Option<std::time::Duration>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
            time: Some(time),
            events,
            ..RawInput::default()
        };
        let preview = crate::home::Preview { amount: 1.0, ..Default::default() };
        let mut commands = Vec::new();
        let mut thumb = |_: ThumbOf| None;
        let output = ctx.run_ui(raw, |ui| {
            right_column(ui, show, state, preview, &mut commands, |ui, state| {
                crate::live_tabs::live_tabs(ui, show, state, &mut thumb);
            });
        });
        let again = drawn_again_in(&output);
        output.drop_without_applying_deltas();
        (commands, again)
    }

    /// How soon a drawing asked to be drawn again: `None` when only once something happens.
    fn drawn_again_in(output: &egui::FullOutput) -> Option<std::time::Duration> {
        let delay = output.viewport_output.get(&egui::ViewportId::ROOT)?.repaint_delay;
        (delay < std::time::Duration::from_secs(3600)).then_some(delay)
    }

    /// Draws the top bar in a window `wide`, and gives how soon it asked to be drawn again.
    fn toolbar_in(
        ctx: &egui::Context,
        show: &Show,
        state: &mut HomeState,
        time: f64,
        wide: f32,
    ) -> Option<std::time::Duration> {
        // Keep the wall clock away from the next minute while egui's animation time advances.
        toolbar_when(ctx, show, state, time, wide, jiff::civil::time(12, 0, 0, 0)).0
    }

    /// [`toolbar_in`] at a time of day (`now`), with the words it drew.
    fn toolbar_when(
        ctx: &egui::Context,
        show: &Show,
        state: &mut HomeState,
        time: f64,
        wide: f32,
        now: jiff::civil::Time,
    ) -> (Option<std::time::Duration>, Vec<String>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(wide, 700.0))),
            time: Some(time),
            ..RawInput::default()
        };
        let mut commands = Vec::new();
        let output = ctx.run_ui(raw, |ui| toolbar_at(ui, show, state, &mut commands, now));
        let again = drawn_again_in(&output);
        let words = texts(&output);
        output.drop_without_applying_deltas();
        (again, words)
    }

    /// The clock in the bar has the hour, the minutes and the seconds, on a 12-hour and on a
    /// 24-hour clock, or no seconds where the computer's rule leaves them out, and its window is as wide whatever the time.
    #[test]
    fn the_bars_clock_has_its_seconds_in_a_window_that_keeps_its_width() {
        let show = Show::new(Vec::new());
        let day = crate::clock::TimeForm::default();
        let half = crate::clock::TimeForm { twelve: true, pad_hour: false, ..day.clone() };
        for (form, clock_seconds, wanted) in [
            (day.clone(), true, "15:04:05"),
            (half.clone(), true, "3:04:05"),
            (day, false, "15:04"),
            (half, false, "3:04"),
        ] {
            let ctx = styled();
            let clock = crate::clock::SystemClock::answered(form);
            let mut state = HomeState { clock, clock_seconds, ..HomeState::default() };
            let mut at = |time: f64, now| {
                let (_, words) = toolbar_when(&ctx, &show, &mut state, time, 1280.0, now);
                let place = ctx.read_response(egui::Id::unique("top bar clock")).expect("the clock is drawn").rect;
                (words, place)
            };
            let (words, place) = at(0.0, jiff::civil::time(15, 4, 5, 0));
            assert!(words.iter().any(|word| word == wanted), "{wanted}: {words:?}");
            for (n, now) in [(1, (11, 11, 11)), (2, (0, 0, 0)), (3, (22, 58, 48))] {
                let (_, there) = at(f64::from(n), jiff::civil::time(now.0, now.1, now.2, 0));
                assert_eq!(there, place, "at {now:?}");
            }
        }
    }

    /// With nothing running, the bar asks to be drawn again as the next second begins, and as the
    /// next minute begins while nobody can see the window: not a moment before it, and not much
    /// after.
    #[test]
    fn the_bar_at_rest_asks_for_the_next_second_and_hidden_for_the_next_minute() {
        let show = Show::new(Vec::new());
        let ms = std::time::Duration::from_millis;
        for (clock_seconds, window_hidden, second, into, left) in [
            (true, false, 0, 0, 1_000),
            (true, false, 20, 250, 750),
            (true, false, 59, 999, 1),
            (true, true, 0, 0, 60_000),
            (true, true, 20, 250, 39_750),
            (true, true, 59, 999, 1),
            (false, false, 20, 250, 39_750),
        ] {
            let ctx = styled();
            let mut state = HomeState { clock_seconds, window_hidden, ..HomeState::default() };
            let now = jiff::civil::time(12, 0, second, into * 1_000_000);
            let wait = (0..30)
                .fold(None, |_, n| toolbar_when(&ctx, &show, &mut state, f64::from(n) * 0.1, 1280.0, now).0)
                .expect("the clock asks");
            assert!(
                wait >= ms(left) && wait <= ms(left + 50),
                "seconds {clock_seconds}, hidden {window_hidden}, :{second}.{into}: {wait:?}, not {left} ms"
            );
        }
    }

    /// The bar with a running timer in it is drawn again when the timer's time next changes, by
    /// the timer's own asking: within the second, for a length of time and for a time of day.
    #[test]
    fn a_running_timer_has_the_bar_drawn_again_at_its_next_second() {
        let show = Show::new(Vec::new());
        let second = Duration::from_secs(1);
        for kind in [
            crate::timers::Kind::Countdown { seconds: 600 },
            crate::timers::Kind::Elapsed { start: 0, end: None },
            // (The bar is drawn as at noon.)
            crate::timers::Kind::CountdownTo { hour: 12, minute: 30, second: 0 },
        ] {
            let ctx = styled();
            let mut state = HomeState::default();
            let mut timer = Timer { kind, ..Timer::new("Sermon".to_owned()) };
            timer.start(Instant::now());
            state.timers.push(timer);
            let again = (0..30).fold(None, |_, n| toolbar_in(&ctx, &show, &mut state, f64::from(n) * 0.1, 1280.0));
            assert!(again.is_some_and(|wait| wait <= second + crate::clock::LATE), "{kind:?}: {again:?}");
        }
    }

    /// One that counts because it is its day is in the bar only while a screen shows it, and on no
    /// screen it doesn't have the bar drawn each second.
    #[test]
    fn a_timer_counting_on_its_day_is_in_the_bar_only_while_a_screen_shows_it() {
        let show = Show::new(Vec::new());
        let mut timer: Timer = serde_json::from_value(serde_json::json!({
            "id": sp_model::Uuid::from_u128(1), "name": "Doors", "days": ["sun"],
            "kind": {"type": "countdown_to", "hour": 12, "minute": 30, "second": 0},
        }))
        .unwrap();
        let sunday = jiff::civil::date(2026, 12, 20).at(12, 0, 0, 0);
        crate::timers::keep_days(std::slice::from_mut(&mut timer), Instant::now(), || sunday);
        assert!(timer.by_clock());
        let mut message = crate::messages::Message::new("Notice".to_owned());
        message.text = crate::messages::timer_token(&timer.name);
        let mut state = HomeState {
            screens: vec![crate::screens::Screen::new("Room".to_owned(), crate::screens::Output::Window)],
            screen_status: vec![(String::new(), true)],
            timers: vec![timer],
            // (The bar's own clock doesn't ask each second then.)
            window_hidden: true,
            ..HomeState::default()
        };
        let drawn = |state: &mut HomeState| {
            let ctx = styled();
            let mut last = (None, Vec::new());
            for n in 0..30 {
                last = toolbar_when(&ctx, &show, state, f64::from(n) * 0.1, 1280.0, sunday.time());
            }
            // (The bar cuts a timer's name short before its time.)
            (last.1.iter().any(|words| words.contains("30:00")), last.0, last.1)
        };
        let (there, again, words) = drawn(&mut state);
        assert!(!there, "{words:?}");
        assert!(again.is_none_or(|wait| wait > Duration::from_secs(2)), "{again:?}");
        assert!(timers_up(&show, &state, None).is_empty());
        state.message_live = Some((message, Instant::now()));
        assert_eq!(timers_up(&show, &state, None), HashSet::from([state.timers[0].id]));
        let (there, _, words) = drawn(&mut state);
        assert!(there, "on a screen, it is in the bar: {words:?}");
        // Its box on a slide counts as up until it has left the slide after its zero.
        let id = state.timers[0].id;
        state.message_live = None;
        let mut song = sp_model::parse_song_text("Welcome", "Words\n");
        let mut slide = song.slide(0).expect("a slide").1.clone();
        slide.objects[0].link =
            Some(sp_model::TextLink::Timer { id: Some(id), format: sp_model::TimerFormat::Automatic });
        song.groups[0].slides[0] = slide.clone();
        let mut show = Show::new(vec![std::sync::Arc::new(song)]);
        show.apply(sp_engine::Command::GoTo(sp_engine::SlideRef { presentation: 0, slide: 0 }));
        assert_eq!(timers_up(&show, &state, None), HashSet::from([id]));
        let since = Instant::now();
        let gone = HashMap::from([(id, crate::timers::Gone { at: since, kind: state.timers[0].kind })]);
        state.slide_up = Some(crate::timers::SlideUp { slide: slide.id, since, gone });
        assert!(timers_up(&show, &state, None).is_empty());
        // On the Announcements layer, while a screen shows that: a lobby screen, once a slide has
        // taken it off the others.
        state.announcement_slide = Some((std::sync::Arc::new(slide), true));
        assert_eq!(timers_on_screen(&show, &state), HashSet::from([id]));
        assert!(drawn(&mut state).0, "and it is in the bar");
        if let Some((_, over_slides)) = &mut state.announcement_slide {
            *over_slides = false;
        }
        assert!(timers_on_screen(&show, &state).is_empty());
        state.screens[0].look.slides = false;
        assert_eq!(timers_on_screen(&show, &state), HashSet::from([id]));
        state.screens[0].look.announcements = false;
        assert!(timers_on_screen(&show, &state).is_empty());
    }

    #[test]
    fn clear_all_is_lit_while_only_a_stage_message_is_up() {
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        let id = egui::Id::unique("clear all");
        // How lit Clear All was left by the last drawing: asked to go dark very slowly, it has
        // not moved from where it was.
        let lit = |ctx: &egui::Context| kit::lit_amount(ctx, id, false, kit::Pace::Screens(1.0e6));
        for (stage_message, expected) in [(false, 0.0), (true, 1.0)] {
            let ctx = egui::Context::default();
            let mut state = HomeState {
                stage_message_live: stage_message,
                stage_message: "Two more songs".to_owned(),
                ..HomeState::default()
            };
            right_column_frame(&ctx, &show, &mut state, Vec::new(), 0.0);
            right_column_frame(&ctx, &show, &mut state, Vec::new(), 0.1);
            assert!((lit(&ctx) - expected).abs() < 0.01, "stage message up: {stage_message}");
        }
    }

    #[test]
    fn the_column_and_the_bar_come_to_rest_after_a_change() {
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let mut state = HomeState::default();
        let size = vec2(1280.0, 800.0);
        let soon = std::time::Duration::from_millis(50);
        let mut time = 0.0;
        let mut settle = |state: &mut HomeState, what: &str| {
            // Drawn every 50 ms for as long as the slowest lamp takes, and a little more.
            let mut again = None;
            for _ in 0..((kit::LAMP_MAX + 0.3) / 0.05) as usize {
                time += 0.05;
                again = right_column_in(&ctx, &show, state, Vec::new(), time, size).1;
            }
            assert!(again.is_none_or(|delay| delay > soon), "{what}: still asking to be drawn in {again:?}");
        };
        settle(&mut state, "at the start");
        // A message goes up on the stage: Clear All and the Messages tab's lamp light.
        state.stage_message_live = true;
        settle(&mut state, "a stage message up");
        // Clear All takes it off again.
        state.stage_message_live = false;
        settle(&mut state, "the stage message off");
        // A prop's layer lights and dies.
        state.props_live.push((crate::props::Prop::new("Logo".to_owned()), std::time::Instant::now()));
        settle(&mut state, "a prop up");
        state.props_live.clear();
        settle(&mut state, "the prop off");
        // The top bar: a notice arrives and its lamp lights; the screens' key goes dark. Only
        // the clock's next second is asked for.
        let mut bar = |state: &mut HomeState, what: &str| {
            let mut again = None;
            for _ in 0..16 {
                time += 0.05;
                again = toolbar_in(&ctx, &show, state, time, 1280.0);
            }
            assert!(again.is_none_or(|delay| delay > soon), "{what}: still asking to be drawn in {again:?}");
        };
        bar(&mut state, "at the start");
        state.notices.warning("Somebody may be guessing the password.");
        bar(&mut state, "a warning waiting");
        state.stage_on = !state.stage_on;
        bar(&mut state, "the stage screens switched");
    }

    #[test]
    fn video_rows_keep_the_keys_in_place_and_the_fold_stays_open_for_the_next_video() {
        let ctx = styled();
        let show = Show::new(Vec::new());
        let mut state = HomeState::default();
        let draw = |state: &mut HomeState, time, events| {
            let raw = RawInput {
                // (As wide as the column is at its usual width.)
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 1000.0))),
                events,
                time: Some(time),
                ..RawInput::default()
            };
            let preview = crate::home::Preview { amount: 1.0, ..Default::default() };
            let output = ctx.run_ui(raw, |ui| {
                right_column(ui, &show, state, preview, &mut Vec::new(), |ui, state| {
                    crate::live_tabs::live_tabs(ui, &show, state, &mut |_| None);
                });
            });
            // The painted labels give the positions from this frame, even when the pointer's
            // stored widget responses still have the positions they were hit-tested against.
            let media = t("right.layer.media", "Media").to_uppercase();
            let clear = t("right.clear_all", "Clear All");
            let places = (place_of(&output, &media).expect(&media), place_of(&output, clear).expect(clear));
            output.drop_without_applying_deltas();
            places
        };
        let no_video = draw(&mut state, 0.0, vec![]);
        state.video_live = Some(announced_video("First.mp4"));
        let folded = draw(&mut state, 0.1, vec![]);
        assert_eq!(no_video, folded);
        assert!(!state.video_controls_open);
        let handle = ctx.read_response(egui::Id::unique("video controls")).expect("handle drawn").rect.center();
        draw(&mut state, 0.2, vec![Event::PointerMoved(handle)]);
        draw(&mut state, 0.3, vec![press(handle, true)]);
        draw(&mut state, 0.4, vec![press(handle, false)]);
        assert!(state.video_controls_open);
        // The box, and the 2 under it in the preview's black.
        let open = draw(&mut state, 0.5, vec![]);
        assert_eq!(open.0.y - folded.0.y, 191.0);
        assert_eq!(open.1.y - folded.1.y, 191.0);
        state.video_live = None;
        assert_eq!(draw(&mut state, 0.6, vec![]), no_video);
        state.video_live = Some(announced_video("Second.mp4"));
        assert_eq!(draw(&mut state, 0.7, vec![]), open);
    }

    /// New Song and New Slides, side by side under a library's list: each has its words whole
    /// with room at both sides, in every language, and opens the window at its own start.
    #[test]
    fn the_two_new_keys_have_their_words_whole_in_every_language() {
        use crate::home::NewStart;
        use crate::i18n::{Language, with_language};
        fn texts(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => {
                    into.push((text.galley.text().to_owned(), Rect::from_min_size(text.pos, text.galley.size())));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, into)),
                _ => {}
            }
        }
        let row = Rect::from_min_size(pos2(10.0, 10.0), vec2(LEFT_WIDTH - 20.0, 30.0));
        for language in Language::ALL {
            with_language(language, || {
                let ctx = egui::Context::default();
                apply_style(&ctx);
                let mut state = HomeState::default();
                let frame = |state: &mut HomeState, events: Vec<egui::Event>| {
                    let raw = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
                        events,
                        ..Default::default()
                    };
                    let output = ctx.run_ui(raw, |ui| new_keys(ui, row, state));
                    let mut drawn = Vec::new();
                    output.shapes.iter().for_each(|clipped| texts(&clipped.shape, &mut drawn));
                    output.drop_without_applying_deltas();
                    drawn
                };
                frame(&mut state, Vec::new());
                let drawn = frame(&mut state, Vec::new());
                let at = |words: &str| {
                    let found = drawn.iter().find(|(said, _)| said == words);
                    found.unwrap_or_else(|| panic!("{language:?}: {words} is drawn: {drawn:?}")).1
                };
                let (song, slides) = (at(crate::home::new_song_words()), at(t("left.new_slides", "New Slides")));
                assert!(song.min.x - LABEL_MARK - NEW_KEY_PAD >= row.min.x - 0.1, "{language:?}: {song:?} in {row:?}");
                assert!(slides.max.x + NEW_KEY_PAD <= row.max.x + 0.1, "{language:?}: {slides:?} in {row:?}");
                // Their two paddings and the 8 between the keys.
                assert!(
                    slides.min.x - song.max.x >= 2.0 * NEW_KEY_PAD + 8.0 - 0.1,
                    "{language:?}: {song:?} {slides:?}"
                );
                for (place, start) in [(song, NewStart::Words), (slides, NewStart::Blank)] {
                    let pos = place.center();
                    let press = |pressed| egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    };
                    frame(&mut state, vec![egui::Event::PointerMoved(pos)]);
                    frame(&mut state, vec![press(true)]);
                    frame(&mut state, vec![press(false)]);
                    assert_eq!(state.new_song.take(), Some(start), "{language:?}");
                }
            });
        }
    }

    /// The owner, of the small window's pictures: "the right side is too big, it can be smaller,
    /// giving more space for the center window to display whats needed". In every language, in
    /// windows low, narrow and both (as they are laid out, and at the factor they are drawn
    /// at): the column is never wider than a quarter of the layout unless its words need it,
    /// the middle column is the wider of the two, and every key in it is whole, with its name
    /// at 10 points or more, none touching another.
    #[test]
    fn the_right_column_is_only_as_wide_as_what_stands_in_it_needs_in_every_language() {
        use crate::i18n::{Language, with_language};
        fn texts(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => {
                    let said: String = text.galley.rows.iter().map(|row| row.text()).collect();
                    into.push((said, Rect::from_min_size(text.pos, text.galley.size())));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, into)),
                _ => {}
            }
        }
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        // 800 × 480, 920 × 428, 951 × 540, 1054 × 502, 1232 × 600 and 1366 × 768 at 150% as they
        // are laid out at 90%; 1366 × 768 and 1440 × 900 as they are.
        let windows = [
            (0.9, vec2(889.0, 533.0)),
            (0.9, vec2(1022.0, 476.0)),
            (0.9, vec2(1057.0, 600.0)),
            (0.9, vec2(1171.0, 558.0)),
            (0.9, vec2(1369.0, 667.0)),
            (0.9, vec2(1012.0, 569.0)),
            (1.0, vec2(1366.0, 768.0)),
            (1.0, vec2(1440.0, 900.0)),
        ];
        for language in Language::ALL {
            with_language(language, || {
                for (zoom, size) in windows {
                    let what = format!("{language:?} {size:?} at {zoom}");
                    let ctx = egui::Context::default();
                    crate::studio::apply_style(&ctx);
                    ctx.options_mut(|options| options.zoom_factor = zoom);
                    let mut state = HomeState::default();
                    let (mut least, mut names, mut drawn) = ((0.0, 0.0), Vec::new(), Vec::new());
                    for step in 0..3 {
                        let raw = RawInput {
                            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
                            time: Some(f64::from(step) * 0.1),
                            ..Default::default()
                        };
                        let output = ctx.run_ui(raw, |ui| {
                            let mut commands = Vec::new();
                            toolbar(ui, &show, &mut state, &mut commands);
                            least = (right_least(ui, state.screens.len()), right_least_narrow(ui, state.screens.len()));
                            let preview = crate::home::Preview { amount: 1.0, ..Default::default() };
                            right_column(ui, &show, &mut state, preview, &mut commands, |ui, state| {
                                crate::live_tabs::live_tabs(ui, &show, state, &mut |_| None);
                            });
                            // Each layer key's name as it is set in the key it has.
                            let key = ctx.read_response(egui::Id::unique(("layer key", 0usize))).map(|key| key.rect);
                            if let Some(key) = key {
                                let room = key.width() - LAYER_NAME_AT - LAYER_NAME_AFTER;
                                names = LAYER_NAMES
                                    .iter()
                                    .map(|&(key, english)| {
                                        let (name, size) = layer_name(ui, key, english, room, size.x >= 1440.0);
                                        let wide = spaced(ui, &name, fixed_bold(size), TEXT, 0.6).size().x;
                                        (name, size, wide, room)
                                    })
                                    .collect();
                            }
                        });
                        drawn.clear();
                        output.shapes.iter().for_each(|clipped| texts(&clipped.shape, &mut drawn));
                        output.drop_without_applying_deltas();
                    }
                    let place = |id: egui::Id| ctx.read_response(id).unwrap_or_else(|| panic!("{what}: {id:?}")).rect;
                    let layers: Vec<Rect> = (0..6usize).map(|at| place(egui::Id::unique(("layer key", at)))).collect();
                    let tabs: Vec<Rect> = (0..6usize).map(|at| place(egui::Id::unique(("live tab key", at)))).collect();
                    let clear = place(egui::Id::unique("clear all"));
                    // Three keys in a row, or two in the narrow form: a small window's, with its own
                    // least width and share.
                    let in_a_row = layers.iter().filter(|key| key.min.y == layers[0].min.y).count();
                    let narrow = in_a_row == 2;
                    assert!(in_a_row == 3 || narrow, "{what}: {layers:?}");
                    let on_screen = size * zoom;
                    assert_eq!(narrow, crate::small_window::small(on_screen), "{what}");
                    let (least, share) = if narrow {
                        (least.1, crate::small_window::RIGHT_SHARE_NARROW)
                    } else {
                        (least.0, crate::small_window::RIGHT_SHARE)
                    };
                    // The column: Clear All spans it, less the inset on each side.
                    let column = clear.width() + 2.0 * RIGHT_INSET;
                    let quarter = size.x * share;
                    // A window narrower than the app keeps its own (the first here) may have no
                    // room for the words' least beside a wider middle: the middle wins there.
                    let held = (size.x - LEFT_WIDTH - 4.0 * GAP) / 2.0 - 1.0 < least;
                    assert!(!held || size.x < 1000.0, "{what}: {least} is held in a window the app keeps");
                    // (egui sets a panel's edge to the nearest 1/32 of a point.)
                    assert!(column <= RIGHT_WIDTH + 0.04 && column <= quarter.max(least) + 0.04, "{what}: {column}");
                    assert!(held || column >= least.min(RIGHT_WIDTH) - 0.01, "{what}: {column} of {least}");
                    assert!((clear.max.x - (size.x - GAP - RIGHT_INSET)).abs() < 0.01, "{what}: {clear:?}");
                    // The middle column has more of the window than the right one.
                    let middle = size.x - LEFT_WIDTH - 4.0 * GAP - column;
                    assert!(middle > column, "{what}: {middle} beside {column}");
                    // Six layer keys in rows, whole, apart, inside the column, each tall enough to
                    // press; Clear All under them, or at the column's foot while its place is lower.
                    let rows: Vec<&[Rect]> = layers.chunks(in_a_row).collect();
                    for (at, row) in rows.iter().enumerate() {
                        assert!(row.iter().all(|key| key.min.y == row[0].min.y), "{what}: {row:?}");
                        assert!(row.windows(2).all(|pair| pair[0].max.x < pair[1].min.x), "{what}: {row:?}");
                        assert!(row[0].min.x >= clear.min.x - 0.01, "{what}: {row:?}");
                        assert!(row[in_a_row - 1].max.x <= clear.max.x + 0.01, "{what}: {row:?}");
                        assert!(row.iter().all(|key| key.height() >= LEAST_CLICK), "{what}: {row:?}");
                        assert!(at == 0 || row[0].min.y >= rows[at - 1][0].max.y, "{what}: {row:?}");
                    }
                    let at_the_foot = (clear.min.y - (size.y - GAP - RIGHT_INSET - CLEAR_ALL)).abs() < 0.01;
                    assert!(at_the_foot || clear.min.y >= layers[5].max.y, "{what}");
                    // Each name is whole in its key, at 10 points on the screen or more.
                    assert_eq!(names.len(), 6, "{what}");
                    for (name, set, wide, room) in &names {
                        // (At the usual width a long name is whole at 8.5, as it always was.)
                        let least = if column >= RIGHT_WIDTH - 0.01 { 8.5 } else { 10.0 };
                        assert!(set * zoom >= least - 0.001, "{what}: {name} at {set}");
                        assert!(held || wide <= &(room + 0.01), "{what}: {name} is {wide} wide in {room}");
                        assert!(!name.contains('\u{2026}'), "{what}: {name}");
                    }
                    // The tab keys: inside the column, those of a row apart, each holding its name.
                    for (at, tab) in tabs.iter().enumerate() {
                        assert!(tab.min.x >= clear.min.x - 0.01 && tab.max.x <= clear.max.x + 0.01, "{what}: {tab:?}");
                        assert!(tab.min.y >= clear.max.y, "{what}: {tab:?}");
                        for other in &tabs[at + 1..] {
                            assert!(!tab.shrink(0.01).intersects(other.shrink(0.01)), "{what}: {tab:?} {other:?}");
                        }
                    }
                    // The preview's head: the switch's words end before the words at its right.
                    // In the narrow form those words stand in the readout, under the picture.
                    let [_, stage] = preview_switch_words();
                    let head: Vec<String> =
                        preview_head_words().iter().map(|(words, _)| words.to_uppercase()).collect();
                    // (The top bar's key of the stage says the same word further up, and a tab further down.)
                    let stage = drawn
                        .iter()
                        .filter(|(said, rect)| *said == stage && rect.max.y < layers[0].min.y)
                        .max_by(|(_, one), (_, other)| one.min.y.total_cmp(&other.min.y))
                        .unwrap_or_else(|| panic!("{what}: {stage}"))
                        .1;
                    assert!(stage.max.x <= clear.max.x - RIGHT_INSET, "{what}: the switch ends at {stage:?}");
                    if narrow {
                        let (_, said_at) = drawn
                            .iter()
                            .find(|(said, rect)| head.contains(said) && rect.min.y > stage.max.y)
                            .unwrap_or_else(|| panic!("{what}: the readout says whether anything is on screen"));
                        assert!(said_at.min.x >= clear.min.x && said_at.max.x <= clear.max.x, "{what}: {said_at:?}");
                        assert!(said_at.max.y < layers[0].min.y, "{what}: {said_at:?}");
                    } else {
                        let after =
                            |rect: &Rect| rect.min.x > stage.max.x && (rect.center().y - stage.center().y).abs() < 6.0;
                        // (Other words may stand on that line further right, in the top bar of
                        // a narrow window: the head's are its own three wordings, or one cut short.)
                        let on_line: Vec<&(String, Rect)> = drawn.iter().filter(|(_, rect)| after(rect)).collect();
                        let (said, said_at) = on_line
                            .iter()
                            .find(|(said, _)| head.contains(said) || said.ends_with('\u{2026}'))
                            .unwrap_or_else(|| panic!("{what}: the head's words among {on_line:?}"));
                        assert!(held || head.contains(said), "{what}: the head says {said}, whole");
                        assert!(said_at.min.x >= stage.max.x + HEAD_BETWEEN - 0.01, "{what}: {stage:?}, {said_at:?}");
                        assert!(said_at.max.x <= clear.max.x, "{what}: {said_at:?}");
                    }
                }
            });
        }
    }

    /// The windows of the right column's narrow form that the pictures were taken in: 1232 × 600,
    /// 951 × 540 and 1054 × 502, as they are laid out at 90%.
    const NARROW_FORMS: [egui::Vec2; 3] = [vec2(1369.0, 667.0), vec2(1057.0, 600.0), vec2(1171.0, 558.0)];

    /// The window's own faces, at the factor a small window is drawn at.
    fn styled_small() -> egui::Context {
        let ctx = styled();
        ctx.options_mut(|options| options.zoom_factor = 0.9);
        ctx
    }

    /// Every piece of text a frame drew, as it is set (cut short, it ends in "…"), and where.
    fn texts_of(output: &egui::FullOutput) -> Vec<(String, Rect)> {
        fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => {
                    into.push((text.galley.rows.iter().map(|row| row.text()).collect(), text.visual_bounding_rect()));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let mut texts = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut texts));
        texts
    }

    /// One frame of the top bar and the right column with its tool tabs in a window laid out at
    /// `size`, `later` seconds after the last: what it drew.
    fn column_frame(
        ctx: &egui::Context,
        show: &Show,
        state: &mut HomeState,
        size: egui::Vec2,
        later: f64,
        events: Vec<Event>,
    ) -> Vec<(String, Rect)> {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
            time: Some(ctx.input(|input| input.time) + later),
            events,
            ..RawInput::default()
        };
        let output = ctx.run_ui(raw, |ui| {
            let mut commands = Vec::new();
            toolbar(ui, show, state, &mut commands);
            let preview = crate::home::Preview { amount: 1.0, ..Default::default() };
            right_column(ui, show, state, preview, &mut commands, |ui, state| {
                crate::live_tabs::live_tabs(ui, show, state, &mut |_| None);
            });
        });
        let drawn = texts_of(&output);
        output.drop_without_applying_deltas();
        drawn
    }

    /// Three frames of it: what the last one drew.
    fn column_texts(ctx: &egui::Context, show: &Show, state: &mut HomeState, size: egui::Vec2) -> Vec<(String, Rect)> {
        (0..3).map(|_| column_frame(ctx, show, state, size, 0.1, vec![])).last().expect("three frames")
    }

    /// VoxLive's first answer, or the first screen made there, brings a seventh tab key in the
    /// middle of a service: the column keeps its width, and nothing over the tab keys moves.
    #[test]
    fn voxlives_tab_coming_and_going_moves_nothing_over_the_tab_keys() {
        use crate::i18n::{Language, with_language};
        let screens = vec![crate::voxlive::Screen {
            id: "abc2345".to_owned(),
            name: "Spanish".to_owned(),
            language: "es".to_owned(),
            mode: "captions".to_owned(),
            url: "https://voxlive.app/listen/grace/screen/abc2345".to_owned(),
            ..Default::default()
        }];
        let show = Show::new(vec![
            Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n")),
            Arc::new(crate::voxlive::item(&screens)),
        ]);
        for language in Language::ALL {
            with_language(language, || {
                // (And the wider form: 1280 × 800 and 1366 × 768, at 100%.)
                let wider = [(1.0, vec2(1280.0, 800.0)), (1.0, vec2(1366.0, 768.0))];
                for (zoom, size) in NARROW_FORMS.map(|size| (0.9, size)).into_iter().chain(wider) {
                    let what = format!("{language:?} {size:?}");
                    let ctx = styled();
                    ctx.options_mut(|options| options.zoom_factor = zoom);
                    let mut state = HomeState::default();
                    let places = |state: &mut HomeState, tabs: usize| {
                        column_texts(&ctx, &show, state, size);
                        let place =
                            |id: egui::Id| ctx.read_response(id).unwrap_or_else(|| panic!("{what}: {id:?}")).rect;
                        let over: Vec<Rect> = (0..6usize)
                            .map(|at| place(egui::Id::unique(("layer key", at))))
                            .chain([place(egui::Id::unique("clear all"))])
                            .collect();
                        let keys: Vec<Rect> =
                            (0..tabs).map(|at| place(egui::Id::unique(("live tab key", at)))).collect();
                        (over, keys)
                    };
                    let (six_over, _) = places(&mut state, 6);
                    state.voxlive_slot = Some(1);
                    state.voxlive.screens.clone_from(&screens);
                    let (seven_over, keys) = places(&mut state, 7);
                    assert_eq!(six_over, seven_over, "{what}: with VoxLive's tab");
                    let clear = seven_over[6];
                    for (at, key) in keys.iter().enumerate() {
                        assert!(key.min.x >= clear.min.x - 0.01 && key.max.x <= clear.max.x + 0.01, "{what}: {key:?}");
                        assert!(key.min.y >= clear.max.y, "{what}: {key:?}");
                        for other in &keys[at + 1..] {
                            assert!(!key.shrink(0.01).intersects(other.shrink(0.01)), "{what}: {key:?} {other:?}");
                        }
                    }
                    state.voxlive_slot = None;
                    assert_eq!(places(&mut state, 6).0, six_over, "{what}: without it again");
                }
            });
        }
    }

    /// While a video is on in a small window, whether anything is on screen is said once over its
    /// rows, whole, and how long the video has left.
    #[test]
    fn a_small_window_says_on_screen_and_the_time_left_while_a_video_is_on() {
        use crate::i18n::{Language, with_language};
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        for language in Language::ALL {
            with_language(language, || {
                for (size, open, words) in NARROW_FORMS.into_iter().flat_map(|size| {
                    [(size, false, false), (size, true, false), (size, false, true), (size, true, true)]
                }) {
                    let what = format!("{language:?} {size:?}, the box open: {open}, under words: {words}");
                    let slide = sp_engine::SlideRef { presentation: 0, slide: 0 };
                    show.apply(if words { Command::GoTo(slide) } else { Command::Clear(Layer::Slides) });
                    let ctx = styled_small();
                    let mut state = HomeState {
                        video_live: Some(announced_video("Walk-in.mp4")),
                        video_controls_open: open,
                        ..HomeState::default()
                    };
                    let drawn = column_texts(&ctx, &show, &mut state, size);
                    let place = |id: egui::Id| ctx.read_response(id).unwrap_or_else(|| panic!("{what}")).rect;
                    let keys = place(egui::Id::unique(("layer key", 0usize)));
                    let handle = place(egui::Id::unique("video controls"));
                    let head: Vec<String> =
                        preview_head_words().iter().map(|(words, _)| words.to_uppercase()).collect();
                    // (The top bar is over the column; its keys' words are not the head's.)
                    let over_the_rows =
                        |rect: &Rect| rect.min.x >= keys.min.x && rect.min.y >= TOP_BAR && rect.max.y < handle.min.y;
                    let said: Vec<&(String, Rect)> =
                        drawn.iter().filter(|(said, rect)| head.contains(said) && over_the_rows(rect)).collect();
                    assert_eq!(said.len(), 1, "{what}: said once, whole: {drawn:?}");
                    assert_eq!(said[0].0 == head[2], words, "{what}: {said:?}");
                    // 36 seconds, 5 of them gone.
                    let left = drawn.iter().find(|(said, _)| said == "-0:31");
                    assert!(left.is_some_and(|(_, at)| at.min.x >= keys.min.x), "{what}: the time left: {drawn:?}");
                }
            });
        }
    }

    /// The mark over the preview is there only while words lie over a video that is heard, and
    /// both are seen: never for a quiet background, a picture, words alone or a video alone.
    #[test]
    fn words_over_a_video_with_sound_are_said_over_the_preview_and_nothing_else_is() {
        use crate::home::VideoLive;
        let mut blank = sp_model::parse_song_text("Blank", "One\n");
        blank.groups[0].slides[0].objects.clear();
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n")), Arc::new(blank)]);
        let film = announced_video("Testimony.mp4");
        let mut state = HomeState { video_live: Some(film.clone()), ..HomeState::default() };
        let said = |show: &Show, state: &mut HomeState| {
            let drawn = right_column_words(show, state);
            let marks = ["WORDS + VIDEO", "ON SCREEN"].map(|mark| drawn.contains(&(mark.to_owned(), TALLY)));
            assert!(!(marks[0] && marks[1]), "one of the two: {drawn:?}");
            marks[0]
        };
        assert!(!said(&show, &mut state), "the video alone");
        show.apply(Command::GoTo(sp_engine::SlideRef { presentation: 0, slide: 0 }));
        assert!(said(&show, &mut state));
        for quiet in [VideoLive { sound: false, ..film.clone() }, VideoLive { muted: true, ..film.clone() }] {
            state.video_live = Some(quiet);
            assert!(!said(&show, &mut state), "a quiet background");
        }
        state.video_live = None;
        assert!(!said(&show, &mut state), "a picture, or nothing, under the words");
        state.video_live = Some(film);
        state.video_level = 0;
        assert!(!said(&show, &mut state), "with all video turned down");
        state.video_level = 100;
        state.preview_stage = true;
        assert!(!said(&show, &mut state), "the stage's picture");
        state.preview_stage = false;
        state.identify = true;
        assert!(!said(&show, &mut state), "Identify covers both");
        state.identify = false;
        // One screen looked at: only where it shows both.
        let mut stream = crate::screens::Screen { look: Default::default(), ..state.screens[0].clone() };
        stream.kind = crate::screens::Kind::Audience;
        state.preview_screen = Some(stream.id);
        for (media, marked) in [(true, true), (false, false)] {
            stream.look.media = media;
            state.screens = vec![stream.clone()];
            assert_eq!(words_over_video(&show, &state), marked, "media on it: {media}");
        }
        state.preview_screen = None;
        // With none looked at, one screen that shows both is enough, and none is not.
        assert!(!words_over_video(&show, &state), "the only screen leaves the media out");
        let mut hall = crate::screens::Screen { id: sp_model::Uuid::new_v4(), ..stream.clone() };
        hall.look.media = true;
        state.screens.push(hall.clone());
        assert!(words_over_video(&show, &state));
        state.screens[1].on = false;
        assert!(!words_over_video(&show, &state), "that one is off");
        state.screens[1].on = true;
        // An announcement covers them only on the screens that show it.
        state.announcement_slide = Some((Arc::new(show.live_slide().expect("a slide").1.clone()), true));
        assert!(!words_over_video(&show, &state), "covered in the hall");
        state.screens[1].look.announcements = false;
        assert!(words_over_video(&show, &state), "the announcement is elsewhere");
        state.preview_screen = Some(hall.id);
        assert!(words_over_video(&show, &state), "nor is it on the one looked at");
        state.preview_screen = None;
        state.announcement_slide = None;
        show.apply(Command::HideWords);
        assert!(!said(&show, &mut state), "the words are hidden");
        show.apply(Command::GoTo(sp_engine::SlideRef { presentation: 1, slide: 0 }));
        assert!(show.live_slide().is_some() && !show.words_hidden());
        assert!(!said(&show, &mut state), "a slide with no words");
    }

    /// The open box of a video, in every language, at the widths the column has: each key at
    /// least [`LEAST_CLICK`] wide and high with its words inside it, none over another, no words
    /// running into others, all of it inside the box, whose height counts every row; and the
    /// place bar long enough to aim at.
    #[test]
    fn the_open_video_box_can_be_read_and_pressed_in_every_width_of_the_column() {
        use crate::i18n::{Language, with_language};
        let looping = announced_video("Walk-in.mp4");
        // An ordinary one of 25 minutes with a point set (so with the key for the whole video), one of over an hour, and
        // one in a media playlist (without AT THE END).
        let mut ordinary = crate::home::VideoLive {
            looping: false,
            end_action: sp_model::VideoEnd::Stop,
            duration: Some(1500.0),
            position: 754.0,
            ..announced_video("The whole of last Sunday's sermon, with its music.mp4")
        };
        ordinary.settings.starts_at = Some(12.0);
        let long = crate::home::VideoLive { duration: Some(4000.0), position: 3700.0, ..ordinary.clone() };
        let in_playlist = crate::home::VideoLive { in_playlist: true, ..looping.clone() };
        for language in Language::ALL {
            with_language(language, || {
                let ctx = styled_small();
                let mut narrow = 0.0;
                ctx.run_ui(RawInput::default(), |ui| narrow = right_least_narrow(ui, 2)).drop_without_applying_deltas();
                // The narrow form's column, then the wider form's at 1280 and 1366, and the usual.
                for column in [narrow, 302.0, 320.0, 341.5, RIGHT_WIDTH] {
                    let wide = column - 2.0 * RIGHT_INSET - VIDEO_ROWS_IN;
                    let mut forms = Vec::new();
                    for (video, name) in [
                        (&looping, "looping"),
                        (&ordinary, "ordinary"),
                        (&long, "long"),
                        (&in_playlist, "in a playlist"),
                    ] {
                        let what = format!("{language:?}, the column {column} wide, {name}");
                        let row = Rect::from_min_size(pos2(20.0, 20.0), vec2(wide, VIDEO_ROW));
                        let (mut panel, mut ids, mut form) = (Rect::NOTHING, None, VideoBoxForm::Design);
                        let mut texts = Vec::new();
                        for _ in 0..2 {
                            let raw = RawInput {
                                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 500.0))),
                                ..RawInput::default()
                            };
                            let output = ctx.run_ui(raw, |ui| {
                                video_row(ui, video, row);
                                form = video_box_form(ui.ctx(), wide);
                                let tall = video_fold_height(video, form);
                                panel = Rect::from_min_size(pos2(20.0, 60.0), vec2(wide, tall));
                                video_controls(ui, video, 100, panel, form);
                                ids = Some((ui.scope_id(), ui.scope_id().with("video fold")));
                            });
                            texts = texts_of(&output);
                            output.drop_without_applying_deltas();
                        }
                        forms.push(form);
                        let (in_row, in_box) = ids.expect("drawn");
                        let place = |id: egui::Id| ctx.read_response(id).unwrap_or_else(|| panic!("{what}")).rect;
                        let bar = place(in_row.with("video bar"));
                        assert!(bar.width() >= VIDEO_BAR_LEAST - 0.01, "{what}: the place bar {bar:?}");
                        // A video over an hour squeezes the usual box's points, as it always did.
                        if name == "long" && form == VideoBoxForm::Design {
                            continue;
                        }
                        let short =
                            form != VideoBoxForm::Design && video_jump_short(&ctx, wide - 2.0 * VIDEO_FOLD_PADDING);
                        let jump = if short { video_jump_words_short() } else { video_jump_words() }.1;
                        let (end, points) = (video_end_words().1, video_point_words().1);
                        let mut words: Vec<&str> = jump.into_iter().chain(points).collect();
                        if !video.in_playlist {
                            words.extend(end);
                        }
                        if video.settings.starts_at.is_some() {
                            words.push("video points reset");
                        }
                        let keys: Vec<Rect> = words.iter().map(|words| place(in_box.with(*words))).collect();
                        let inside = panel.shrink(VIDEO_FOLD_PADDING - 0.01);
                        for (at, key) in keys.iter().enumerate() {
                            assert!(inside.contains_rect(*key), "{what}: {} {key:?} in {inside:?}", words[at]);
                            assert!(key.width() >= LEAST_CLICK && key.height() >= LEAST_CLICK, "{what}: {key:?}");
                            for other in &keys[at + 1..] {
                                assert!(!key.shrink(0.01).intersects(other.shrink(0.01)), "{what}: {key:?} {other:?}");
                            }
                        }
                        let texts: Vec<&(String, Rect)> =
                            texts.iter().filter(|(_, at)| at.is_positive() && at.min.y >= panel.min.y).collect();
                        // Every key's words are drawn, whole.
                        for words in &words {
                            let words = if *words == "video points reset" {
                                t("videocontrols.reset_points", "The whole video again")
                            } else {
                                words
                            };
                            assert!(texts.iter().any(|(said, _)| *said == words.to_uppercase()), "{what}: {words}");
                        }
                        // So are STARTS AT and ENDS AT, and their times, though of hours: over each
                        // other or side by side, never cut.
                        let (from, to) = video.bounds();
                        let times = [from, to.expect("its length")].map(video_clock);
                        for words in video_point_words().0.map(str::to_uppercase).iter().chain(&times) {
                            assert!(texts.iter().any(|(said, _)| said == words), "{what}: {words}: {texts:?}");
                        }
                        for (at, (said, place)) in texts.iter().enumerate() {
                            assert!(panel.contains_rect(*place), "{what}: {said} {place:?} in {panel:?}");
                            for key in &keys {
                                assert!(
                                    key.contains_rect(*place) || !key.shrink(0.01).intersects(*place),
                                    "{what}: {said} {place:?} runs over the edge of {key:?}"
                                );
                            }
                            for (other, over) in &texts[at + 1..] {
                                assert!(
                                    !place.shrink(0.5).intersects(over.shrink(0.5)),
                                    "{what}: {said} {place:?} runs into {other} {over:?}"
                                );
                            }
                        }
                    }
                    // One form for every video, and the design's in the usual column.
                    assert!(forms.iter().all(|form| *form == forms[0]), "{language:?} {column}: {forms:?}");
                    let design = column < RIGHT_WIDTH || forms[0] == VideoBoxForm::Design;
                    assert!(design, "{language:?}: the usual column keeps the design's box");
                }
            });
        }
    }

    /// The two rows of keys in the open box as narrow as it gets, at 1057 by 600, in every language: every
    /// word whole and 3 points or more from its key's sides, the keys 5 apart or more. JUMP's steps say
    /// their figures alone there, and the caption that they are seconds; a screen reader hears the whole.
    /// In the wider narrow box, at 1280, the steps keep their S.
    #[test]
    fn the_keys_of_the_narrowest_video_box_have_room_for_their_words_and_between_them() {
        use crate::i18n::{Language, with_language};
        let video = crate::home::VideoLive { position: 30.0, ..announced_video("Walk-in.mp4") };
        for language in Language::ALL {
            with_language(language, || {
                let ctx = styled_small();
                ctx.enable_accesskit();
                let mut narrow = 0.0;
                ctx.run_ui(RawInput::default(), |ui| narrow = right_least_narrow(ui, 2)).drop_without_applying_deltas();
                for column in [narrow, 302.0] {
                    let wide = column - 2.0 * RIGHT_INSET - VIDEO_ROWS_IN;
                    let short = video_jump_short(&ctx, wide - 2.0 * VIDEO_FOLD_PADDING);
                    assert!(short || column > LEFT_WIDTH, "{language:?}: the figures alone, {column} wide");
                    assert!(!short || column < 302.0, "{language:?}: the usual words, {column} wide");
                    let (mut texts, mut ids, mut spoken) = (Vec::new(), None, Vec::new());
                    for _ in 0..2 {
                        let output = ctx.run_ui(RawInput::default(), |ui| {
                            let form = video_box_form(ui.ctx(), wide);
                            let size = vec2(wide, video_fold_height(&video, form));
                            video_controls(ui, &video, 100, Rect::from_min_size(pos2(20.0, 60.0), size), form);
                            ids = Some(ui.scope_id().with("video fold"));
                        });
                        texts = texts_of(&output);
                        let update = output.platform_output.accesskit_update.as_ref().expect("a screen reader's tree");
                        spoken = update.nodes.iter().filter_map(|(_, node)| node.label().map(str::to_owned)).collect();
                        output.drop_without_applying_deltas();
                    }
                    let what = format!("{language:?}, the column {column} wide");
                    let (caption, jump) = if short { video_jump_words_short() } else { video_jump_words() };
                    assert!(
                        texts.iter().any(|(said, _)| *said == caption.to_uppercase()),
                        "{what}: {caption}: {texts:?}"
                    );
                    for row in [&video_end_words().1[..], &jump[..]] {
                        let keys: Vec<Rect> = row
                            .iter()
                            .map(|words| ctx.read_response(ids.expect("drawn").with(*words)).expect("a key").rect)
                            .collect();
                        for (words, key) in row.iter().zip(&keys) {
                            let (_, at) = texts
                                .iter()
                                .find(|(said, at)| *said == words.to_uppercase() && key.contains(at.center()))
                                .unwrap_or_else(|| panic!("{what}: {words} whole on its key: {texts:?}"));
                            // (To a quarter of a point: words and keys stand on whole pixels.)
                            let clear = (at.min.x - key.min.x).min(key.max.x - at.max.x);
                            assert!(clear >= VIDEO_KEY_CLEAR - 0.25, "{what}: {words} {at:?} in {key:?}");
                        }
                        for two in keys.windows(2) {
                            assert!(two[1].min.x - two[0].max.x >= 5.0 - 0.01, "{what}: {two:?}");
                            assert!((two[1].min.y - two[0].min.y).abs() < 0.01, "{what}: one row: {two:?}");
                        }
                    }
                    let said = t("videocontrols.back_ten.hint", "Back 10 seconds");
                    assert!(spoken.iter().any(|words| words == said), "{what}: {said}: {spoken:?}");
                }
            });
        }
    }

    /// Clear All is whole and inside the window without scrolling, with a video's box open as with it
    /// closed, and no layer key can be pressed through it: in every language, in the windows people
    /// have and in the least the app allows (1056 × 600 as it is laid out, at 80, 90 and 100%), with
    /// six tabs and with VoxLive's. The box moves the keys' own places down by all its height.
    #[test]
    fn clear_all_is_in_sight_with_the_video_box_open_in_every_window() {
        use crate::i18n::{Language, with_language};
        let screens = vec![crate::voxlive::Screen {
            id: "abc2345".to_owned(),
            name: "Spanish".to_owned(),
            url: "https://voxlive.app/listen/grace/screen/abc2345".to_owned(),
            ..Default::default()
        }];
        let show = Show::new(vec![
            Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n")),
            Arc::new(crate::voxlive::item(&screens)),
        ]);
        let looping = announced_video("Walk-in.mp4");
        let mut ordinary = crate::home::VideoLive {
            looping: false,
            end_action: sp_model::VideoEnd::Stop,
            duration: Some(1500.0),
            ..announced_video("Sermon.mp4")
        };
        ordinary.settings.starts_at = Some(1.0);
        let windows = [
            (0.8, vec2(1056.0, 600.0)),
            (0.9, vec2(1056.0, 600.0)),
            (1.0, vec2(1056.0, 600.0)),
            (0.9, vec2(889.0, 533.0)),
            (0.9, vec2(1022.0, 476.0)),
            (0.9, vec2(1057.0, 600.0)),
            (0.9, vec2(1171.0, 558.0)),
            (0.9, vec2(1369.0, 667.0)),
            (0.9, vec2(1012.0, 569.0)),
            (1.0, vec2(1280.0, 800.0)),
            (1.0, vec2(1366.0, 768.0)),
            (1.0, vec2(1440.0, 738.0)),
            (1.0, vec2(1440.0, 780.0)),
            (1.0, vec2(1440.0, 900.0)),
        ];
        for language in Language::ALL {
            with_language(language, || {
                for (zoom, size) in windows {
                    for (video, name) in [(&looping, "looping"), (&ordinary, "ordinary")] {
                        let ctx = styled();
                        ctx.options_mut(|options| options.zoom_factor = zoom);
                        let mut state = HomeState { video_live: Some(video.clone()), ..HomeState::default() };
                        let mut opened = Vec::new();
                        for tabs in [6, 7] {
                            if tabs == 7 {
                                state.voxlive_slot = Some(1);
                                state.voxlive.screens.clone_from(&screens);
                            }
                            let mut tops = Vec::new();
                            for open in [false, true] {
                                let what =
                                    format!("{language:?} {size:?} at {zoom}, {name}, {tabs} tabs, open: {open}");
                                state.video_controls_open = open;
                                column_texts(&ctx, &show, &mut state, size);
                                let response = |id: egui::Id| {
                                    ctx.read_response(id).unwrap_or_else(|| panic!("{what}: {id:?} isn't drawn"))
                                };
                                let clear = response(egui::Id::unique("clear all"));
                                let rect = clear.rect;
                                assert!(rect.max.y <= size.y - GAP && rect.min.y >= TOP_BAR, "{what}: {rect:?}");
                                assert!(clear.interact_rect.expand(0.01).contains_rect(rect), "{what}: cut: {rect:?}");
                                let keys: Vec<egui::Response> =
                                    (0..6usize).map(|at| response(egui::Id::unique(("layer key", at)))).collect();
                                for key in keys.iter().map(|key| key.interact_rect).filter(Rect::is_positive) {
                                    assert!(key.max.y < rect.min.y, "{what}: {key:?} under Clear All, {rect:?}");
                                }
                                let first = keys[0].rect;
                                let handle = response(egui::Id::unique("video controls")).rect;
                                assert!(handle.max.y <= first.min.y, "{what}: {handle:?} over {first:?}");
                                tops.push(first.min.y);
                            }
                            let moved = tops[1] - tops[0];
                            let wide = ctx.read_response(egui::Id::unique("clear all")).expect("drawn").rect.width();
                            let fold = video_fold_height(video, video_box_form(&ctx, wide - VIDEO_ROWS_IN));
                            let fold = fold + VIDEO_FOLD_BELOW;
                            assert!((moved - fold).abs() < 0.01, "{language:?} {size:?}: moved {moved}, not {fold}");
                            opened.push(tops[1]);
                        }
                        assert_eq!(opened[0], opened[1], "{language:?} {size:?}: the seventh tab moves nothing");
                    }
                }
            });
        }
    }

    /// The box under a video's bar, or a video input's, opens and closes with the preview's picture
    /// and the bar where they were and as large, at any size of the window; it is always as tall as
    /// all its rows; each line of it can be scrolled into sight; and Clear All stays whole and in
    /// sight all the while.
    #[test]
    fn the_preview_and_the_bar_stand_still_as_the_box_opens_at_every_window_size() {
        use crate::i18n::{Language, with_language};
        /// What a frame drew: the picture, the box, and the box's words with whether each is in sight.
        #[derive(Default)]
        struct Drawn {
            picture: Option<Rect>,
            sheet: Option<Rect>,
            words: Vec<(String, bool)>,
        }
        fn frame(
            ctx: &egui::Context,
            show: &Show,
            state: &mut HomeState,
            size: egui::Vec2,
            events: Vec<Event>,
        ) -> Drawn {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
                time: Some(ctx.input(|input| input.time) + 0.1),
                events,
                ..RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| {
                let mut commands = Vec::new();
                toolbar(ui, show, state, &mut commands);
                let preview = crate::home::Preview { amount: 1.0, ..Default::default() };
                right_column(ui, show, state, preview, &mut commands, |ui, state| {
                    crate::live_tabs::live_tabs(ui, show, state, &mut |_| None);
                });
            });
            let (mut drawn, mut clip) = (Drawn::default(), Rect::NOTHING);
            for clipped in &output.shapes {
                match &clipped.shape {
                    egui::Shape::Rect(rect) if rect.stroke.color == Color32::from_rgb(0x2a, 0x2a, 0x2a) => {
                        drawn.picture = Some(rect.rect);
                    }
                    egui::Shape::Rect(rect)
                        if rect.fill == Color32::from_gray(16) && rect.stroke.color == VIDEO_EDGE =>
                    {
                        drawn.sheet = Some(rect.rect);
                        clip = clipped.clip_rect;
                    }
                    egui::Shape::Text(text) => {
                        let at = text.visual_bounding_rect();
                        let in_box = drawn.sheet.is_some_and(|whole| whole.contains_rect(at));
                        if in_box && clipped.clip_rect == clip {
                            let words = text.galley.rows.iter().map(|row| row.text()).collect();
                            drawn.words.push((words, clipped.clip_rect.contains_rect(at)));
                        }
                    }
                    _ => {}
                }
            }
            output.drop_without_applying_deltas();
            drawn
        }
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        // With all five of its stats' rows, and VOLUME under them.
        let stream = crate::ndi_in::Stream {
            size: Some((1920, 1080)),
            rate: Some((60000, 1001)),
            pictures: Some((1234, 5)),
            sound: Some((2, 48000)),
            format: None,
        };
        let input = crate::video_inputs::Live { stream, ..a_video_input() };
        assert_eq!(crate::video_inputs::stat_rows(&input).len(), 5);
        // (Those between the windows people have in English alone, for the time it takes.)
        let windows = windows_of_the_right_side();
        let of_people = 29;
        for language in Language::ALL {
            with_language(language, || {
                let windows = if language == Language::English { &windows[..] } else { &windows[..of_people] };
                for (zoom, size) in windows {
                    for of_input in [false, true] {
                        let ctx = styled();
                        ctx.options_mut(|options| options.zoom_factor = *zoom);
                        let mut state = HomeState::default();
                        if of_input {
                            state.input_live = Some(input.clone());
                        } else {
                            state.video_live = Some(announced_video("Walk-in.mp4"));
                        }
                        let bar = egui::Id::unique(if of_input { "input stats" } else { "video controls" });
                        let place = |id: egui::Id| ctx.read_response(id).expect("drawn").rect;
                        let mut look = |open: bool, events: Vec<Event>| {
                            state.video_controls_open = open;
                            state.input_stats_open = open;
                            let mut drawn = frame(&ctx, &show, &mut state, *size, events);
                            for _ in 0..8 {
                                drawn = frame(&ctx, &show, &mut state, *size, vec![]);
                            }
                            drawn
                        };
                        let what = format!("{language:?} {size:?} at {zoom}, an input: {of_input}");
                        let closed = look(false, vec![]);
                        let (picture, at) = (closed.picture.expect("the picture"), place(bar));
                        assert!(closed.sheet.is_none(), "{what}");
                        let drawn = look(true, vec![]);
                        assert_eq!((drawn.picture, place(bar)), (Some(picture), at), "{what}: open");
                        let sheet = drawn.sheet.expect("the box");
                        let rows = if of_input {
                            crate::video_inputs::stats_height(&input)
                        } else {
                            video_fold_height(&announced_video("Walk-in.mp4"), video_box_form(&ctx, at.width()))
                        };
                        assert!((sheet.height() - rows).abs() < 0.01, "{what}: {sheet:?} for {rows}");
                        let closed = look(false, vec![]);
                        assert_eq!((closed.picture, place(bar)), (Some(picture), at), "{what}: closed again");
                        // Each line of the box comes into sight as the page scrolls.
                        let mut drawn = look(true, vec![]);
                        let all: Vec<String> = drawn.words.iter().map(|(words, _)| words.clone()).collect();
                        assert!(all.len() > 5, "{what}: {all:?}");
                        let mut read = std::collections::HashSet::new();
                        for _ in 0..7 {
                            read.extend(drawn.words.iter().filter(|(_, seen)| *seen).map(|(words, _)| words.clone()));
                            let key = ctx.read_response(egui::Id::unique("clear all")).expect("drawn");
                            let inside = Rect::from_min_max(pos2(0.0, TOP_BAR), pos2(size.x, size.y - GAP));
                            assert!(inside.contains_rect(key.rect), "{what}: {:?}", key.rect);
                            assert!(key.interact_rect.expand(0.01).contains_rect(key.rect), "{what}: cut");
                            let beside = pos2(at.min.x - VIDEO_ROWS_IN / 2.0, size.y / 2.0);
                            drawn = look(true, vec![Event::PointerMoved(beside), RightSide::wheel(90.0)]);
                        }
                        assert!(all.iter().all(|words| read.contains(words)), "{what}: {all:?}, read {read:?}");
                    }
                }
            });
        }
    }

    /// The second click of a double-click on the bar that opens the box, or closes it, falls on the
    /// bar again, which stays where it is: the box is as it was, and nothing is asked of the video.
    #[test]
    fn a_double_click_on_the_video_boxs_bar_asks_nothing_of_the_video() {
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        for size in [vec2(1056.0, 600.0), vec2(1280.0, 800.0), vec2(1366.0, 768.0)] {
            for open in [false, true] {
                let ctx = styled();
                let mut state = HomeState {
                    video_live: Some(announced_video("Walk-in.mp4")),
                    video_controls_open: open,
                    ..HomeState::default()
                };
                let mut time = 0.0;
                let mut draw = |state: &mut HomeState, events: Vec<Event>| {
                    time += 0.05;
                    let (commands, _) = right_column_in(&ctx, &show, state, events, time, size);
                    assert!(commands.is_empty(), "{size:?}: {commands:?}");
                };
                draw(&mut state, vec![]);
                draw(&mut state, vec![]);
                let handle = ctx.read_response(egui::Id::unique("video controls")).expect("drawn").rect;
                for at in
                    [handle.center(), handle.left_center() + vec2(12.0, 0.0), handle.right_center() - vec2(12.0, 0.0)]
                {
                    state.video_controls_open = open;
                    (0..12).for_each(|_| draw(&mut state, vec![]));
                    draw(&mut state, vec![Event::PointerMoved(at)]);
                    for pressed in [true, false, true, false] {
                        draw(&mut state, vec![press(at, pressed)]);
                    }
                    assert!(state.video_request.is_none(), "{size:?}, open: {open}: {:?}", state.video_request);
                    assert_eq!(state.video_controls_open, open, "{size:?}: opened and closed again, or the other way");
                    assert_eq!(state.video_level, 100, "{size:?}, open: {open}");
                    assert!(state.menu_asked.is_none(), "{size:?}, open: {open}: the view stays where it is");
                }
            }
        }
    }

    /// One more frame of the right column, 50 ms after the last.
    fn column_frame_after(ctx: &egui::Context, show: &Show, state: &mut HomeState, size: egui::Vec2, on: Vec<Event>) {
        column_frame(ctx, show, state, size, 0.05, on);
    }

    /// A click at `at`: the pointer there, pressed, and let go.
    fn click_the_column(ctx: &egui::Context, show: &Show, state: &mut HomeState, size: egui::Vec2, at: egui::Pos2) {
        for events in [vec![Event::PointerMoved(at)], vec![press(at, true)], vec![press(at, false)]] {
            column_frame_after(ctx, show, state, size, events);
        }
    }

    fn a_video_input() -> crate::video_inputs::Live {
        crate::video_inputs::Live {
            item: sp_model::Uuid::new_v4(),
            source: "STREAM-PC (Camera 1)".to_owned(),
            muted: false,
            signal: crate::video_inputs::Signal::Live,
            since: None,
            seconds: 3,
            stream: crate::ndi_in::Stream::default(),
            meter: crate::ndi_in::Meter::default(),
        }
    }

    /// Identify's Stop brings back the row of the video, or the video input, under it, with SOUND
    /// where Stop was: the second click of a double-click, and a press begun a moment after it
    /// however late it is let go, ask nothing of that. Soon after, SOUND works.
    #[test]
    fn a_press_as_the_row_under_the_preview_changes_never_reaches_what_came_there() {
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        for size in [vec2(1056.0, 600.0), vec2(1280.0, 800.0), vec2(1440.0, 900.0), vec2(1440.0, 1000.0)] {
            for (open, of_input, held) in (0..8).map(|case| (case & 1 == 1, case & 2 == 2, case & 4 == 4)) {
                let what = format!("{size:?}, the box open: {open}, an input: {of_input}, held: {held}");
                let ctx = styled();
                let mut state = HomeState {
                    identify: true,
                    video_controls_open: open,
                    input_stats_open: open,
                    ..HomeState::default()
                };
                if of_input {
                    state.input_live = Some(a_video_input());
                } else {
                    state.video_live = Some(announced_video("Walk-in.mp4"));
                }
                (0..12).for_each(|_| column_frame_after(&ctx, &show, &mut state, size, vec![]));
                let stop = egui::Id::unique(("playing line", "Identifying the screens:"));
                let at = ctx.read_response(stop).expect("Stop").rect.center();
                click_the_column(&ctx, &show, &mut state, size, at);
                assert!(!state.identify, "{what}");
                column_frame_after(&ctx, &show, &mut state, size, vec![]);
                column_frame_after(&ctx, &show, &mut state, size, vec![press(at, true)]);
                (0..if held { 10 } else { 0 }).for_each(|_| column_frame_after(&ctx, &show, &mut state, size, vec![]));
                column_frame_after(&ctx, &show, &mut state, size, vec![press(at, false)]);
                column_frame_after(&ctx, &show, &mut state, size, vec![]);
                assert!(state.video_request.is_none() && state.media_request.is_none(), "{what}: the second click");
                (0..12).for_each(|_| column_frame_after(&ctx, &show, &mut state, size, vec![]));
                click_the_column(&ctx, &show, &mut state, size, at);
                assert!(state.video_request.is_some() || state.media_request.is_some(), "{what}: SOUND is there");
            }
        }
    }

    /// The box comes where the layer keys were: a press on its keys right after CONTROLS asks
    /// nothing, nor does one begun then and let go later. The video's row stays where it was, and
    /// answers at once, in a low window too.
    #[test]
    fn after_controls_the_row_answers_at_once_and_the_boxs_keys_a_moment_later() {
        use crate::home::VideoRequest;
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        for size in [vec2(1056.0, 600.0), vec2(1280.0, 800.0), vec2(1440.0, 1000.0)] {
            let ctx = styled();
            let mut state = HomeState {
                video_live: Some(announced_video("Walk-in.mp4")),
                video_controls_open: true,
                ..HomeState::default()
            };
            let stop = video_end_words().1[0];
            let drawn = column_texts(&ctx, &show, &mut state, size);
            let bar = ctx.read_response(egui::Id::unique("video controls")).expect("the bar").rect;
            let stop = drawn.iter().find(|(said, at)| said == stop && at.min.y > bar.max.y).expect("STOP").1.center();
            let play = pos2(bar.min.x + 20.0, bar.min.y - VIDEO_GAP - VIDEO_ROW / 2.0);
            let open_again = |state: &mut HomeState| {
                state.video_controls_open = false;
                (0..12).for_each(|_| column_frame_after(&ctx, &show, state, size, vec![]));
                state.video_request = None;
                click_the_column(&ctx, &show, state, size, bar.center());
                assert!(state.video_controls_open, "{size:?}");
                // (The box is drawn, and the pointer still on the bar.)
                column_frame_after(&ctx, &show, state, size, vec![]);
            };
            open_again(&mut state);
            click_the_column(&ctx, &show, &mut state, size, play);
            assert_eq!(state.video_request, Some(VideoRequest::TogglePause), "{size:?}: Pause, at once");
            if size.y < 700.0 {
                continue; // (STOP is under the box's edge there.)
            }
            open_again(&mut state);
            click_the_column(&ctx, &show, &mut state, size, stop);
            assert_eq!(state.video_request, None, "{size:?}: STOP, at once");
            open_again(&mut state);
            column_frame_after(&ctx, &show, &mut state, size, vec![Event::PointerMoved(stop)]);
            column_frame_after(&ctx, &show, &mut state, size, vec![press(stop, true)]);
            (0..10).for_each(|_| column_frame_after(&ctx, &show, &mut state, size, vec![]));
            column_frame_after(&ctx, &show, &mut state, size, vec![press(stop, false)]);
            assert_eq!(state.video_request, None, "{size:?}: STOP, let go later");
            click_the_column(&ctx, &show, &mut state, size, stop);
            assert_eq!(state.video_request, Some(VideoRequest::EndAction(sp_model::VideoEnd::Stop)), "{size:?}");
        }
    }

    /// A show with two videos in its media, and one of them on the Media layer.
    fn two_videos(live: usize) -> Show {
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        for name in ["Walk-in.mp4", "Sermon clip.mp4"] {
            show.add_media(sp_model::MediaItem {
                id: sp_model::Uuid::from_u128(name.len() as u128),
                ..sp_model::MediaItem::new(name.into(), format!("/m/{name}").into())
            });
        }
        show.apply(Command::ShowMedia(live));
        show
    }

    /// Where VOLUME's level is written in the open box.
    fn volume_words(ctx: &egui::Context, show: &Show, state: &mut HomeState, size: egui::Vec2, level: u8) -> Rect {
        let drawn = column_texts(ctx, show, state, size);
        drawn.iter().find(|(said, _)| *said == format!("{level}%")).expect("VOLUME").1
    }

    /// VOLUME is one level for every video and input: held as a media playlist goes on to its
    /// next video, or as an input's box becomes higher, it goes on setting the level. Pressed as
    /// the video changes, it does nothing, however long it is held.
    #[test]
    fn volume_stays_in_the_hand_as_the_next_video_begins_or_the_box_changes() {
        let size = vec2(1440.0, 1000.0);
        let shows = [two_videos(0), two_videos(1)];
        for of_input in [false, true] {
            let ctx = styled();
            let mut state = HomeState { video_controls_open: true, input_stats_open: true, ..HomeState::default() };
            if of_input {
                state.input_live = Some(a_video_input());
            } else {
                state.video_live = Some(announced_video("Walk-in.mp4"));
            }
            (0..12).for_each(|_| column_frame_after(&ctx, &shows[0], &mut state, size, vec![]));
            let at = volume_words(&ctx, &shows[0], &mut state, size, 100).left_center() - vec2(40.0, 0.0);
            let to = |by: f32| Event::PointerMoved(at - vec2(by, 0.0));
            column_frame_after(&ctx, &shows[0], &mut state, size, vec![to(0.0)]);
            column_frame_after(&ctx, &shows[0], &mut state, size, vec![press(at, true)]);
            column_frame_after(&ctx, &shows[0], &mut state, size, vec![to(10.0)]);
            let first = state.video_level;
            assert!(first < 100, "an input: {of_input}");
            let next = if of_input {
                let live = state.input_live.as_mut().expect("an input");
                let rows = crate::video_inputs::stat_rows(live).len();
                live.stream.size = Some((1920, 1080));
                live.stream.pictures = Some((1234, 5));
                assert!(crate::video_inputs::stat_rows(live).len() > rows);
                &shows[0]
            } else {
                state.video_live = Some(announced_video("Sermon clip.mp4"));
                &shows[1]
            };
            column_frame_after(&ctx, next, &mut state, size, vec![to(25.0)]);
            let second = state.video_level;
            assert!(second < first, "an input: {of_input}: {second}, {first}");
            column_frame_after(&ctx, next, &mut state, size, vec![to(40.0)]);
            let third = state.video_level;
            assert!(third < second, "an input: {of_input}: {third}, {second}");
            column_frame_after(&ctx, next, &mut state, size, vec![press(at - vec2(40.0, 0.0), false)]);
            (0..12).for_each(|_| column_frame_after(&ctx, next, &mut state, size, vec![]));
            assert_eq!(state.video_level, third, "an input: {of_input}: let go");
            if of_input {
                continue;
            }
            // Back to the first video, and pressed at once.
            let there = at - vec2(70.0, 0.0);
            column_frame_after(&ctx, &shows[0], &mut state, size, vec![Event::PointerMoved(there)]);
            column_frame_after(&ctx, &shows[0], &mut state, size, vec![press(there, true)]);
            (0..12)
                .for_each(|step| column_frame_after(&ctx, &shows[0], &mut state, size, vec![to(70.0 + step as f32)]));
            column_frame_after(&ctx, &shows[0], &mut state, size, vec![press(there, false)]);
            assert_eq!(state.video_level, third, "pressed as the video changed");
        }
    }

    /// Whether a press on VOLUME counts is settled as it begins, and holds through the frame it is
    /// let go in, though that is the first to ask for a level (a finger's tap): after the box has
    /// stood for a moment it sets the level, even as the next video begins; begun as the box
    /// opens, it doesn't.
    #[test]
    fn a_level_first_asked_for_as_the_press_ends_counts_as_the_press_did() {
        let size = vec2(1440.0, 1000.0);
        let shows = [two_videos(0), two_videos(1)];
        for (early, goes_on) in [(false, false), (false, true), (true, false)] {
            let what = format!("as the box opens: {early}, the next video begins: {goes_on}");
            let ctx = styled();
            let mut state = HomeState {
                video_live: Some(announced_video("Walk-in.mp4")),
                video_controls_open: true,
                ..HomeState::default()
            };
            (0..12).for_each(|_| column_frame_after(&ctx, &shows[0], &mut state, size, vec![]));
            // On its cap, which doesn't move until the pointer does.
            let bar = ctx.read_response(egui::Id::unique("video volume")).expect("VOLUME").rect;
            let cap = video_fader_cap(bar, 1.0).center();
            if early {
                state.video_controls_open = false;
                (0..12).for_each(|_| column_frame_after(&ctx, &shows[0], &mut state, size, vec![]));
                state.video_controls_open = true;
                column_frame_after(&ctx, &shows[0], &mut state, size, vec![]);
            }
            column_frame_after(&ctx, &shows[0], &mut state, size, vec![Event::PointerMoved(cap)]);
            column_frame_after(&ctx, &shows[0], &mut state, size, vec![press(cap, true)]);
            let mut show = &shows[0];
            if goes_on {
                state.video_live = Some(announced_video("Sermon clip.mp4"));
                show = &shows[1];
            }
            (0..if goes_on { 2 } else { 12 }).for_each(|_| column_frame_after(&ctx, show, &mut state, size, vec![]));
            assert_eq!(state.video_level, 100, "{what}: nothing asked while it is held");
            // (Near enough to be a click still.)
            let to = cap - vec2(5.0, 0.0);
            column_frame_after(&ctx, show, &mut state, size, vec![Event::PointerMoved(to), press(to, false)]);
            assert_eq!(state.video_level < 100, !early, "{what}: {}", state.video_level);
        }
    }

    /// A finger on VOLUME in the whole column: a tap sets the level once it is lifted, also with the
    /// next video begun under it, but not a tap as the box opens; sideways the level follows, into
    /// the next video too; and a swipe up or down leaves it.
    #[test]
    fn a_finger_on_volume_in_the_open_box_taps_moves_and_swipes() {
        use egui::TouchPhase::{End, Move, Start};
        let size = vec2(1440.0, 1000.0);
        let shows = [two_videos(0), two_videos(1)];
        let finger = |at: egui::Pos2, phase: egui::TouchPhase| {
            let touch =
                Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(1), phase, pos: at, force: None };
            match phase {
                Start => vec![touch, Event::PointerMoved(at), press(at, true)],
                Move => vec![touch, Event::PointerMoved(at)],
                _ => vec![touch, press(at, false), Event::PointerGone],
            }
        };
        // (How far the finger goes, whether it comes down as the box opens, whether the next video
        // begins under it, and the level then.)
        let cases = [
            (vec2(0.0, 0.0), false, false, 50),
            (vec2(0.0, 0.0), false, true, 50),
            (vec2(0.0, 0.0), true, false, 100),
            (vec2(-60.0, 0.0), false, false, 0),
            (vec2(-60.0, 0.0), false, true, 0),
            (vec2(2.0, 40.0), false, false, 100),
            (vec2(2.0, -40.0), false, true, 100),
        ];
        for (by, early, goes_on, level) in cases {
            let what = format!("by {by:?}, as the box opens: {early}, the next video begins: {goes_on}");
            let ctx = styled();
            let mut state = HomeState {
                video_live: Some(announced_video("Walk-in.mp4")),
                video_controls_open: true,
                ..HomeState::default()
            };
            (0..12).for_each(|_| column_frame_after(&ctx, &shows[0], &mut state, size, vec![]));
            let at = on_the_groove(ctx.read_response(egui::Id::unique("video volume")).expect("VOLUME").rect, 0.5);
            if early {
                state.video_controls_open = false;
                (0..12).for_each(|_| column_frame_after(&ctx, &shows[0], &mut state, size, vec![]));
                state.video_controls_open = true;
                column_frame_after(&ctx, &shows[0], &mut state, size, vec![]);
            }
            column_frame_after(&ctx, &shows[0], &mut state, size, finger(at, Start));
            assert_eq!(state.video_level, 100, "{what}: its coming down sets nothing");
            let mut show = &shows[0];
            if goes_on {
                state.video_live = Some(announced_video("Sermon clip.mp4"));
                show = &shows[1];
            }
            for part in [0.0, 0.5, 1.0] {
                column_frame_after(&ctx, show, &mut state, size, finger(at + by * part, Move));
            }
            column_frame_after(&ctx, show, &mut state, size, finger(at + by, End));
            (0..3).for_each(|_| column_frame_after(&ctx, show, &mut state, size, vec![]));
            if level == 0 {
                // (How far a sideways move takes it is the groove's length's to say.)
                assert!(state.video_level < 50, "{what}: {}", state.video_level);
            } else {
                assert_eq!(state.video_level, level, "{what}");
            }
        }
    }

    /// VOLUME stays in the hand as an input's box becomes higher all at once, at every height of the
    /// window.
    #[test]
    fn volume_stays_in_the_hand_as_an_inputs_box_grows_in_every_window() {
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        for tall in (700..=1000).step_by(10) {
            let size = vec2(1440.0, tall as f32);
            let ctx = styled();
            let mut state =
                HomeState { input_live: Some(a_video_input()), input_stats_open: true, ..HomeState::default() };
            (0..12).for_each(|_| column_frame_after(&ctx, &show, &mut state, size, vec![]));
            let volume = egui::Id::unique("video volume");
            let bar = ctx.read_response(volume).expect("VOLUME");
            if bar.interact_rect.height() < bar.rect.height() {
                continue; // (Out of sight under Clear All.)
            }
            let at = bar.rect.center();
            column_frame_after(&ctx, &show, &mut state, size, vec![Event::PointerMoved(at)]);
            column_frame_after(&ctx, &show, &mut state, size, vec![press(at, true)]);
            let first = state.video_level;
            assert!(first < 100, "{tall}");
            let stream = &mut state.input_live.as_mut().expect("an input").stream;
            stream.size = Some((1920, 1080));
            stream.pictures = Some((1234, 5));
            stream.sound = Some((2, 48000));
            for by in [15.0, 30.0] {
                let to = Event::PointerMoved(at - vec2(by, 0.0));
                column_frame_after(&ctx, &show, &mut state, size, vec![to]);
            }
            assert!(state.video_level < first, "{tall}: {}, {first}", state.video_level);
        }
    }

    /// The keyboard and a screen reader click with no press of the pointer, so its last press,
    /// long before a video ended by itself, says nothing of them: the readout
    /// goes to the slide on screen.
    #[test]
    fn the_keyboard_presses_the_readout_after_a_video_ended_by_itself() {
        let size = vec2(1056.0, 600.0);
        let ctx = styled();
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        let mut state = HomeState { video_live: Some(announced_video("Walk-in.mp4")), ..HomeState::default() };
        (0..12).for_each(|_| column_frame_after(&ctx, &show, &mut state, size, vec![]));
        // (In the picture, which asks nothing.)
        let bar = ctx.read_response(egui::Id::unique("video controls")).expect("the bar").rect;
        click_the_column(&ctx, &show, &mut state, size, bar.center() - vec2(0.0, 170.0));
        (0..12).for_each(|_| column_frame_after(&ctx, &show, &mut state, size, vec![]));
        state.menu_asked = None;
        state.video_live = None;
        column_frame_after(&ctx, &show, &mut state, size, vec![]);
        let readout = state.notices.readout.expect("the readout");
        let its_id = ctx.viewport(|viewport| {
            let mut drawn = viewport.prev_pass.widgets.layers().flat_map(|(_, widgets)| widgets);
            drawn
                // (Its place has the line under it too.)
                .find(|widget| widget.sense.senses_click() && readout.contains_rect(widget.rect))
                .map(|widget| widget.id)
        });
        ctx.memory_mut(|memory| memory.request_focus(its_id.expect("the readout can be clicked")));
        column_frame_after(&ctx, &show, &mut state, size, vec![]);
        let key = |pressed: bool| Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        column_frame_after(&ctx, &show, &mut state, size, vec![key(true), key(false)]);
        assert!(matches!(state.menu_asked, Some(crate::menubar::Action::ShowLiveSong)));
    }

    /// The rows have their own place, so a video that begins comes where nothing was: Pause works at
    /// once, in a low window too.
    #[test]
    fn a_video_that_begins_where_nothing_was_can_be_paused_at_once() {
        use crate::home::VideoRequest;
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        for size in [vec2(1056.0, 600.0), vec2(1280.0, 800.0), vec2(1440.0, 1000.0)] {
            let ctx = styled();
            let mut state = HomeState { video_live: Some(announced_video("Walk-in.mp4")), ..HomeState::default() };
            (0..12).for_each(|_| column_frame_after(&ctx, &show, &mut state, size, vec![]));
            let bar = ctx.read_response(egui::Id::unique("video controls")).expect("the bar").rect;
            let play = pos2(bar.min.x + 20.0, bar.min.y - VIDEO_GAP - VIDEO_ROW / 2.0);
            state.video_live = None;
            (0..12).for_each(|_| column_frame_after(&ctx, &show, &mut state, size, vec![]));
            state.video_live = Some(announced_video("Walk-in.mp4"));
            column_frame_after(&ctx, &show, &mut state, size, vec![]);
            click_the_column(&ctx, &show, &mut state, size, play);
            assert_eq!(state.video_request, Some(VideoRequest::TogglePause), "{size:?}");
        }
    }

    /// A double-click on a test picture's Off takes it off, and its second click asks nothing of
    /// what is there then: a video input's row, or the readout.
    #[test]
    fn a_double_click_on_a_test_pictures_off_asks_nothing_more() {
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        let live = a_video_input();
        let source = sp_model::NdiMedia { source: Some(live.source.clone()), muted: false };
        show.add_media(sp_model::MediaItem::ndi(live.item, "Camera".to_owned(), source));
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        for size in [vec2(1056.0, 600.0), vec2(1280.0, 800.0), vec2(1440.0, 1000.0)] {
            for (wall, of_input) in [(false, false), (false, true), (true, false), (true, true)] {
                let what = format!("{size:?}, the wall's: {wall}, an input: {of_input}");
                show.apply(if of_input { Command::ShowMedia(0) } else { Command::Clear(Layer::Media) });
                let ctx = styled();
                let mut state = HomeState {
                    wall_test: wall.then_some(crate::wall_test::WallTest::All),
                    test_pattern: (!wall).then_some(crate::props::TestPattern::Grid),
                    input_live: of_input.then(|| live.clone()),
                    ..HomeState::default()
                };
                (0..12).for_each(|_| column_frame_after(&ctx, &show, &mut state, size, vec![]));
                let off = if wall { "Wall test picture:" } else { "Test pattern:" };
                let at = ctx.read_response(egui::Id::unique(("playing line", off))).expect("Off").rect.center();
                click_the_column(&ctx, &show, &mut state, size, at);
                assert!(state.test_picture().is_none(), "{what}");
                column_frame_after(&ctx, &show, &mut state, size, vec![]);
                click_the_column(&ctx, &show, &mut state, size, at);
                column_frame_after(&ctx, &show, &mut state, size, vec![]);
                assert!(state.media_request.is_none() && state.video_request.is_none(), "{what}");
                assert!(state.menu_asked.is_none(), "{what}: the view stays where it is");
            }
        }
    }

    /// The windows the right column is tried in, as they are laid out, each with its factor: the least
    /// window, the lower ones of a display with less room than that, the small ones people have, and
    /// (from the 30th on) every height from there to a large window's.
    fn windows_of_the_right_side() -> Vec<(f32, egui::Vec2)> {
        let mut windows: Vec<(f32, egui::Vec2)> =
            [vec2(1056.0, 600.0), vec2(889.0, 533.0), vec2(1022.0, 476.0), vec2(1171.0, 600.0), vec2(1369.0, 667.0)]
                .map(|size| (0.9, size))
                .into();
        for wide in [1100.0, 1280.0, 1440.0, 1920.0] {
            windows.extend([700.0, 768.0, 800.0, 848.0, 900.0, 1010.0].map(|tall| (1.0, vec2(wide, tall))));
        }
        for wide in [1100.0, 1280.0, 1440.0, 1920.0] {
            windows.extend((1..=16).map(|step| (1.0, vec2(wide, 700.0 + 31.0 * step as f32))));
        }
        windows
    }

    /// The right column with its tool tabs in a window, tried by hand: 50 ms from frame to frame.
    struct RightSide {
        ctx: egui::Context,
        show: Show,
        state: HomeState,
        size: egui::Vec2,
        time: f64,
        /// The seconds from one frame to the next.
        step: f64,
        /// What was asked since it was last read, and how soon the last frame asked for another.
        commands: Vec<Command>,
        again: Option<std::time::Duration>,
        /// Whether the screens are in the middle of a fade.
        fading: bool,
        /// What the last frame drew: the preview's picture, the open box whole, and every piece of
        /// text with whether all of it is in sight.
        picture: Option<Rect>,
        sheet: Option<Rect>,
        texts: Vec<(String, Rect, bool)>,
        /// What it drew of each layer key. (Asked between two frames, egui gives where a key was in the
        /// one before the last: the same, unless it moves.)
        layers: [Rect; 6],
    }

    impl RightSide {
        /// With twenty timers and twenty messages, so both lists are longer than any window.
        fn new(zoom: f32, size: egui::Vec2) -> Self {
            let ctx = styled();
            ctx.options_mut(|options| options.zoom_factor = zoom);
            let state = HomeState {
                timers: (1..=20).map(|at| Timer::new(format!("Timer {at}"))).collect(),
                messages: (1..=20).map(|at| crate::messages::Message::new(format!("Message {at}"))).collect(),
                ..HomeState::default()
            };
            let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
            Self {
                ctx,
                show,
                state,
                size,
                time: 0.0,
                step: 0.05,
                commands: vec![],
                again: None,
                fading: false,
                picture: None,
                sheet: None,
                texts: vec![],
                layers: [Rect::NOTHING; 6],
            }
        }

        /// With a video on, and its box open or not.
        fn with_video(zoom: f32, size: egui::Vec2, open: bool) -> Self {
            let mut side = Self::new(zoom, size);
            side.state.video_live = Some(announced_video("Walk-in.mp4"));
            side.state.video_controls_open = open;
            side.rest();
            side
        }

        fn draw(&mut self, events: Vec<Event>) {
            fn walk(shape: &egui::Shape, clip: Rect, side: &mut RightSide) {
                match shape {
                    egui::Shape::Rect(rect) if rect.stroke.color == Color32::from_rgb(0x2a, 0x2a, 0x2a) => {
                        side.picture = Some(rect.rect);
                    }
                    egui::Shape::Rect(rect)
                        if rect.fill == Color32::from_gray(16) && rect.stroke.color == VIDEO_EDGE =>
                    {
                        side.sheet = Some(rect.rect);
                    }
                    egui::Shape::Text(text) => {
                        let at = text.visual_bounding_rect();
                        let said = text.galley.rows.iter().map(|row| row.text()).collect();
                        side.texts.push((said, at, clip.contains_rect(at)));
                    }
                    egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, clip, side)),
                    _ => {}
                }
            }
            self.time += self.step;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size)),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let mut asked = Vec::new();
            let output = self.ctx.run_ui(raw, |ui| {
                // (At a time of its own: the clock asks for its next second, which may be near.)
                let now = jiff::civil::time(11, 0, 20, 0);
                toolbar_at(ui, &self.show, &mut self.state, &mut asked, now);
                let amount = if self.fading { 0.5 } else { 1.0 };
                let preview = crate::home::Preview { amount, ..Default::default() };
                right_column(ui, &self.show, &mut self.state, preview, &mut asked, |ui, state| {
                    crate::live_tabs::live_tabs(ui, &self.show, state, &mut |_| None);
                });
                self.layers = [0, 1, 2, 3, 4, 5usize].map(|at| {
                    let key = ui.ctx().read_response(egui::Id::unique(("layer key", at)));
                    key.map_or(Rect::NOTHING, |key| key.interact_rect)
                });
            });
            (self.picture, self.sheet, self.again) = (None, None, drawn_again_in(&output));
            self.texts.clear();
            for clipped in &output.shapes {
                walk(&clipped.shape, clipped.clip_rect, self);
            }
            output.drop_without_applying_deltas();
            self.commands.extend(asked);
        }

        /// Until everything has come to rest, and no key is guarded any more.
        fn rest(&mut self) {
            (0..16).for_each(|_| self.draw(vec![]));
        }

        fn key(&self, id: egui::Id) -> egui::Response {
            self.ctx.read_response(id).unwrap_or_else(|| panic!("{:?}: {id:?} is drawn", self.size))
        }

        fn layer(&self, at: usize) -> egui::Response {
            self.key(egui::Id::unique(("layer key", at)))
        }

        fn clear_all(&self) -> egui::Response {
            self.key(egui::Id::unique("clear all"))
        }

        fn tab(&self, at: usize) -> egui::Response {
            self.key(egui::Id::unique(("live tab key", at)))
        }

        fn wheel(by: f32) -> Event {
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -by),
                modifiers: Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
            }
        }

        /// The wheel turned down by `by` points (up, less than 0) with the pointer where it is, and
        /// the page as it stands then, a moment after it has stopped.
        fn turn(&mut self, by: f32) {
            self.draw(vec![Self::wheel(by)]);
            (0..6).for_each(|_| self.draw(vec![]));
        }

        /// The pointer at rest in the column, clear of the keys: in the gap at its left.
        fn point_beside(&mut self) {
            let x = self.clear_all().rect.min.x - 4.0;
            self.draw(vec![Event::PointerMoved(pos2(x, self.size.y / 2.0))]);
        }

        /// As far down, or up, as the page goes.
        fn scroll_to_end(&mut self, down: bool) {
            (0..12).for_each(|_| self.turn(if down { 400.0 } else { -400.0 }));
            self.rest();
        }

        /// A press and its end where the pointer is already, and what it asked.
        fn press_here(&mut self, at: egui::Pos2) -> Vec<Command> {
            self.commands.clear();
            self.draw(vec![press(at, true)]);
            self.draw(vec![press(at, false)]);
            std::mem::take(&mut self.commands)
        }

        fn click(&mut self, at: egui::Pos2) -> Vec<Command> {
            self.draw(vec![Event::PointerMoved(at)]);
            self.press_here(at)
        }

        /// The part of the window the column shows itself in.
        fn column(&self) -> Rect {
            Rect::from_min_max(pos2(0.0, TOP_BAR), pos2(self.size.x, self.size.y - GAP))
        }
    }

    /// The whole right side is one page, in every window: the preview's picture is as large as its
    /// column lets it be, whatever the window's height, however far the page is scrolled and whether
    /// the video's box is open; the keys have their full height; Clear All is whole and in sight at
    /// every step, and stops at the top with the tab keys under it, from where only the open tab's list
    /// goes on; the open box is whole, and each line of it can be read. And all the way back: first the
    /// list to its top, then the page.
    #[test]
    fn the_whole_right_side_scrolls_and_clear_all_stops_at_the_top_in_every_window() {
        for (at, (zoom, size)) in windows_of_the_right_side().into_iter().enumerate() {
            for open in [false, true] {
                // (Those between the windows people have, with the box open alone, for the time it takes.)
                if at >= 29 && !open {
                    continue;
                }
                let what = format!("{size:?} at {zoom}, the box open: {open}");
                let mut side = RightSide::with_video(zoom, size, open);
                let column = side.column();
                let wide = side.clear_all().rect.width();
                let (first_picture, first_layer) = (side.picture.expect("the picture"), side.layer(0).rect);
                assert!((first_picture.width() - (wide - 20.0)).abs() <= 1.0, "{what}: {first_picture:?} in {wide}");
                let all: Vec<String> = side.texts.iter().map(|(said, ..)| said.clone()).collect();
                side.point_beside();
                let mut read = std::collections::HashSet::new();
                let mut places = Vec::new();
                for step in 0..60 {
                    let what = format!("{what}, step {step}");
                    let clear = side.clear_all();
                    let depth = kit::Key::layer().depth;
                    assert_eq!(clear.rect.height(), 50.0 + depth, "{what}");
                    assert!(column.contains_rect(clear.rect), "{what}: {:?}", clear.rect);
                    assert!(clear.interact_rect.expand(0.01).contains_rect(clear.rect), "{what}: cut");
                    assert!((0..6).all(|key| side.layer(key).rect.height() == 44.0 + depth), "{what}");
                    if let Some(picture) = side.picture {
                        assert!((picture.size() - first_picture.size()).length() < 0.01, "{what}: {picture:?}");
                    }
                    read.extend(side.texts.iter().filter(|(.., seen)| *seen).map(|(said, ..)| said.clone()));
                    let timer = side.texts.iter().find(|(said, ..)| said == "Timer 1").map(|(_, at, _)| at.min.y);
                    places.push((clear.rect.min.y, side.layer(0).rect.min.y, side.tab(0).rect.min.y, timer));
                    if places.len() > 1 && places[places.len() - 2] == places[places.len() - 1] {
                        break;
                    }
                    side.turn(110.0);
                }
                let top = column.min.y + RIGHT_INSET;
                let last = *places.last().expect("a step");
                assert!((last.0 - top).abs() < 0.51, "{what}: Clear All ends at {last:?}");
                assert!((last.2 - (top + 50.0 + 18.0)).abs() < 0.51, "{what}: the tab keys under it: {last:?}");
                // Clear All only ever goes up, and once it is at the top the tab keys stay with it.
                assert!(places.windows(2).all(|two| two[1].0 <= two[0].0 + 0.01), "{what}: {places:?}");
                let stopped: Vec<_> = places.iter().filter(|place| (place.0 - top).abs() < 0.51).collect();
                assert!(stopped.len() > 2, "{what}: the list goes on by itself: {places:?}");
                assert!(stopped.iter().all(|place| (place.2 - last.2).abs() < 0.51), "{what}: {places:?}");
                if open {
                    // (In the narrowest box JUMP's keys are the figures alone.)
                    let ahead = ["+10 S", "+10"].into_iter().find(|ahead| all.iter().any(|said| said == ahead));
                    let sheet_words = ["VOLUME", "START HERE", "END HERE", "LOOP", ahead.expect("JUMP's last key")];
                    for words in sheet_words {
                        assert!(all.iter().any(|said| said == words), "{what}: {words}: {all:?}");
                        assert!(read.contains(words), "{what}: {words} comes into sight");
                    }
                }
                // Back up: while the list isn't at its top, Clear All stays where it is.
                let list = |side: &RightSide| {
                    let timer = side.texts.iter().find(|(said, ..)| said == "Timer 1");
                    timer.map(|(_, at, _)| at.min.y - side.tab(0).rect.min.y)
                };
                let at_top = places[0].3.map(|timer| timer - places[0].2);
                for _ in 0..60 {
                    side.turn(-110.0);
                    if side.clear_all().rect.min.y > top + 0.51 {
                        let now = list(&side).expect("the first timer is drawn");
                        // (Each is put on a whole pixel by itself, 1.1 points at this factor.)
                        let at_its_top = at_top.is_none_or(|at_top| (now - at_top).abs() < 1.2);
                        assert!(at_its_top, "{what}: {now}, not {at_top:?}: the list goes to its top first");
                        break;
                    }
                }
                side.scroll_to_end(false);
                assert_eq!(side.layer(0).rect, first_layer, "{what}: and all is where it was");
                assert_eq!(side.picture, Some(first_picture), "{what}");
            }
        }
    }

    /// CONTROLS opens the box where it always was, whole: nothing over it moves, and the box is as
    /// tall in a low window as in a high one of the same width.
    #[test]
    fn the_open_box_is_as_tall_in_a_low_window_as_in_a_high_one() {
        for wide in [1280.0, 1366.0, 1440.0, 1920.0] {
            let mut boxes = Vec::new();
            for tall in [700.0, 800.0, 900.0, 1300.0] {
                let size = vec2(wide, tall);
                let mut side = RightSide::with_video(1.0, size, false);
                let bar = side.key(egui::Id::unique("video controls")).rect;
                let picture = side.picture;
                side.state.video_controls_open = true;
                side.rest();
                assert_eq!(side.key(egui::Id::unique("video controls")).rect, bar, "{size:?}");
                assert_eq!(side.picture, picture, "{size:?}");
                let sheet = side.sheet.expect("the box");
                assert!((sheet.min.y - bar.max.y).abs() < 0.01, "{size:?}: {sheet:?} under {bar:?}");
                boxes.push(sheet.size());
            }
            assert!(boxes.iter().all(|size| (*size - boxes[3]).length() < 0.01), "{wide}: {boxes:?}");
        }
    }

    /// In a window high enough for all of it nothing scrolls, by the wheel or a trackpad.
    #[test]
    fn a_window_high_enough_for_everything_does_not_scroll() {
        for size in [vec2(1440.0, 1100.0), vec2(1920.0, 1010.0)] {
            let mut side = RightSide::with_video(1.0, size, false);
            side.state.timers.truncate(2);
            side.rest();
            let places = |side: &RightSide| {
                let keys: Vec<Rect> = (0..6).flat_map(|at| [side.layer(at).rect, side.tab(at).rect]).collect();
                (side.picture, side.clear_all().rect, keys)
            };
            let before = places(&side);
            side.point_beside();
            for by in [200.0, -200.0] {
                side.turn(by);
                assert_eq!(places(&side), before, "{size:?}: turned by {by}");
            }
            // Clear All says only its own name: SLIDE is said once.
            side.show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
            side.rest();
            assert_eq!(side.texts.iter().filter(|(said, ..)| said == "SLIDE").count(), 1, "the layer key alone");
        }
    }

    /// The page scrolled under a pointer that rests, a press just then never reaches the key that came
    /// under it: Clear All, or a layer key. A moment later it does.
    #[test]
    fn a_press_as_the_page_scrolls_never_reaches_a_key_that_came_under_the_pointer() {
        let size = vec2(1280.0, 800.0);
        // Clear All comes to where MESSAGES was; then, back, MESSAGES to where Clear All was.
        let mut side = RightSide::with_video(1.0, size, false);
        let at = side.layer(4).rect.center();
        let by = side.clear_all().rect.center().y - at.y;
        side.draw(vec![Event::PointerMoved(at)]);
        side.turn(by);
        assert!(side.clear_all().rect.contains(at), "{:?} under {at:?}", side.clear_all().rect);
        assert_eq!(side.press_here(at), vec![], "Clear All as it comes");
        side.rest();
        assert_eq!(side.press_here(at), vec![Command::ClearAll], "a moment later");
        side.rest();
        side.turn(-by);
        assert!(side.layer(4).rect.contains(at));
        assert_eq!(side.press_here(at), vec![], "MESSAGES as it comes back");
        side.rest();
        assert_eq!(side.press_here(at), vec![Command::Clear(Layer::Messages)], "a moment later");
        // Down and back at once: the key that was there all the time is meant.
        side.rest();
        side.turn(by);
        side.turn(-by);
        assert_eq!(side.press_here(at), vec![Command::Clear(Layer::Messages)], "there and back");
    }

    /// Clear All pressed on purpose always clears: where it has stopped, as the list goes on under it;
    /// at the foot; and by a pointer that has just moved to it as the page scrolled.
    #[test]
    fn clear_all_meant_is_clear_all_however_the_page_moves() {
        let size = vec2(1280.0, 800.0);
        let mut side = RightSide::with_video(1.0, size, false);
        side.point_beside();
        side.scroll_to_end(true);
        let at = side.clear_all().rect.center();
        assert!((side.clear_all().rect.min.y - (TOP_BAR + RIGHT_INSET)).abs() < 0.51, "it has stopped at the top");
        side.draw(vec![Event::PointerMoved(at)]);
        side.turn(-60.0);
        assert_eq!(side.press_here(at), vec![Command::ClearAll], "the list goes on under it");
        // The page comes down, and the pointer goes to where Clear All is now.
        side.point_beside();
        side.scroll_to_end(true);
        for _ in 0..60 {
            side.turn(-60.0);
            if side.clear_all().rect.min.y > TOP_BAR + RIGHT_INSET + 0.51 {
                break;
            }
        }
        let at = side.clear_all().rect.center();
        assert_eq!(side.click(at), vec![Command::ClearAll], "moved to on purpose");
        // At the foot, with the box open, as the page begins to scroll.
        let mut side = RightSide::with_video(1.0, size, true);
        let at = side.clear_all().rect.center();
        assert!((side.clear_all().rect.min.y - (size.y - GAP - RIGHT_INSET - 50.0)).abs() < 0.51, "at the foot");
        side.draw(vec![Event::PointerMoved(at)]);
        side.turn(20.0);
        assert_eq!(side.press_here(at), vec![Command::ClearAll], "at the foot");
    }

    /// Clear All at the column's foot stands over layer keys: a press on it is Clear All and nothing
    /// else, one on what shows of such a key is that key, and one between the two is neither.
    #[test]
    fn nothing_is_pressed_through_a_clear_all_that_stands_over_layer_keys() {
        let mut side = RightSide::with_video(1.0, vec2(1280.0, 800.0), true);
        let (clear, props) = (side.clear_all().rect, side.layer(3));
        assert!(props.rect.min.y < clear.min.y && props.rect.max.y > clear.min.y, "{props:?} under {clear:?}");
        assert!(props.interact_rect.max.y <= clear.min.y - RIGHT_INSET + 0.01, "{:?}", props.interact_rect);
        let x = props.rect.center().x;
        assert_eq!(side.click(pos2(x, clear.min.y + 8.0)), vec![Command::ClearAll]);
        side.rest();
        assert_eq!(side.click(pos2(x, props.interact_rect.center().y)), vec![Command::Clear(Layer::Props)]);
        // (egui gives a press just beside a key to it, within a few points.)
        side.rest();
        let between = side.click(pos2(x, clear.min.y - 3.0));
        assert!(between.is_empty() || between == [Command::ClearAll], "never the key under it: {between:?}");
    }

    /// CONTROLS and HIDE move Clear All between its own place and the foot, over what was at rest
    /// there: a press just then on what came under the pointer does nothing.
    #[test]
    fn a_press_as_controls_opens_or_hides_never_reaches_what_came_under_the_pointer() {
        let size = vec2(1280.0, 800.0);
        let foot = RightSide::with_video(1.0, size, true).clear_all().rect.center();
        // In the list at the foot; the box opens.
        let mut side = RightSide::with_video(1.0, size, false);
        side.draw(vec![Event::PointerMoved(foot)]);
        side.state.video_controls_open = true;
        side.draw(vec![]);
        side.draw(vec![]);
        assert!(side.clear_all().rect.contains(foot));
        assert_eq!(side.press_here(foot), vec![], "Clear All as it comes to the foot");
        side.rest();
        assert_eq!(side.press_here(foot), vec![Command::ClearAll], "a moment later");
        // On Clear All in its own place, the box open since; it closes under the pointer.
        let own = RightSide::with_video(1.0, size, false).clear_all().rect.center();
        let mut side = RightSide::with_video(1.0, size, true);
        side.draw(vec![Event::PointerMoved(own)]);
        side.state.video_controls_open = false;
        side.draw(vec![]);
        side.draw(vec![]);
        assert!(side.clear_all().rect.contains(own));
        assert_eq!(side.press_here(own), vec![], "Clear All as it comes back to its place");
    }

    /// The line for the whole video comes and goes at the box's foot, over the layer keys: a press just
    /// then is the one that was meant, never what came under the pointer.
    #[test]
    fn the_line_for_the_whole_video_is_never_pressed_as_it_comes_nor_a_layer_key_as_it_goes() {
        use crate::home::VideoRequest;
        let mut side = RightSide::with_video(1.0, vec2(1440.0, 1000.0), true);
        let points = |side: &mut RightSide, at: Option<f64>| {
            side.state.video_live.as_mut().expect("the video").settings.starts_at = at;
            side.draw(vec![]);
            side.draw(vec![]);
        };
        let media = side.layer(0).rect;
        // In the part of MEDIA where the line's key comes.
        let at = pos2(media.center().x, media.min.y + 5.0);
        side.draw(vec![Event::PointerMoved(at)]);
        points(&mut side, Some(2.0));
        assert!((side.layer(0).rect.min.y - media.min.y - VIDEO_RESET_LINE).abs() < 0.01);
        assert_eq!(side.press_here(at), vec![Command::Clear(Layer::Media)], "MEDIA was meant");
        assert_eq!(side.state.video_request, None, "as the line comes");
        side.rest();
        assert_eq!(side.press_here(at), vec![]);
        assert_eq!(side.state.video_request.take(), Some(VideoRequest::ResetPoints), "a moment later");
        points(&mut side, None);
        assert_eq!(side.press_here(at), vec![], "MEDIA as the line goes");
        assert_eq!(side.state.video_request, None);
    }

    /// Scrolled past the box, a video that ends takes nothing in sight with it: the page goes along.
    #[test]
    fn a_video_that_ends_out_of_sight_moves_nothing_in_sight() {
        let mut side = RightSide::with_video(1.0, vec2(1280.0, 800.0), true);
        side.point_beside();
        side.scroll_to_end(true);
        side.turn(-200.0);
        side.rest();
        let places = |side: &RightSide| {
            let timers = side.texts.iter().filter(|(said, _, seen)| *seen && said.starts_with("Timer "));
            let timers: Vec<_> = timers.map(|(said, at, _)| (said.clone(), at.min.y.round())).collect();
            (side.clear_all().rect, side.tab(0).rect, timers)
        };
        let before = places(&side);
        assert!(before.2.len() > 2, "{before:?}");
        for video in [None, Some(announced_video("Next.mp4"))] {
            side.state.video_live = video;
            side.draw(vec![]);
            side.draw(vec![]);
            assert_eq!(places(&side), before);
        }
    }

    /// A shorter tab opened as the page is scrolled brings the keys down under the pointer that has
    /// just pressed its key: a second click asks nothing of them.
    #[test]
    fn a_double_click_on_a_tab_key_never_reaches_a_key_that_came_there() {
        let mut side = RightSide::with_video(1.0, vec2(1280.0, 800.0), false);
        side.state.messages.clear();
        side.point_beside();
        side.scroll_to_end(true);
        for tab in [1, 2, 3] {
            side.state.live_tab = 0;
            side.rest();
            side.point_beside();
            side.scroll_to_end(true);
            let at = side.tab(tab).rect.center();
            let mut asked = side.click(at);
            side.draw(vec![]);
            asked.extend(side.press_here(at));
            assert_eq!(asked, vec![], "tab {tab}");
        }
    }

    /// The page keeps its place when the tab changes, and each tab's list its own.
    #[test]
    fn each_tabs_list_keeps_its_place_and_the_page_its_own() {
        let mut side = RightSide::with_video(1.0, vec2(1280.0, 800.0), false);
        let place = |side: &RightSide, words: &str| {
            side.texts.iter().find(|(said, ..)| said == words).unwrap_or_else(|| panic!("{words}")).1.min.y
        };
        let open = |side: &mut RightSide, tab: usize| {
            side.state.live_tab = tab;
            side.rest();
        };
        side.point_beside();
        side.scroll_to_end(true);
        let (clear, timer) = (side.clear_all().rect, place(&side, "Timer 20"));
        open(&mut side, 1);
        assert_eq!(side.clear_all().rect, clear, "the page stays");
        side.turn(80.0);
        side.rest();
        let message = place(&side, "Message 5");
        open(&mut side, 0);
        assert!((place(&side, "Timer 20") - timer).abs() < 0.51, "the timers are where they were");
        open(&mut side, 1);
        assert!((place(&side, "Message 5") - message).abs() < 0.51, "and the messages");
        // With the page part of the way: it stays there.
        side.scroll_to_end(false);
        side.turn(120.0);
        side.rest();
        let clear = side.clear_all().rect;
        open(&mut side, 0);
        assert_eq!(side.clear_all().rect, clear, "part of the way");
    }

    /// What the keyboard goes to comes into sight, clear of Clear All: a layer key scrolled away or
    /// under a Clear All at the foot, a tab key under the foot, a timer's key far down the list.
    #[test]
    fn what_the_keyboard_goes_to_comes_into_sight() {
        for open in [false, true] {
            let mut side = RightSide::with_video(1.0, vec2(1280.0, 800.0), open);
            side.point_beside();
            let last = egui::Id::unique(("timer start", side.state.timers[15].id));
            let ids = [
                last,
                egui::Id::unique(("layer key", 4usize)),
                egui::Id::unique(("live tab key", 5usize)),
                egui::Id::unique("video controls"),
                last,
                egui::Id::unique(("layer key", 0usize)),
            ];
            for id in ids {
                side.ctx.memory_mut(|memory| memory.request_focus(id));
                (0..30).for_each(|_| side.draw(vec![]));
                let key = side.key(id);
                assert!(key.interact_rect.expand(0.6).contains_rect(key.rect), "{id:?}: {key:?}, open: {open}");
                let clear = side.clear_all().rect;
                assert!(!key.rect.shrink(1.0).intersects(clear), "{id:?} under Clear All, open: {open}");
            }
        }
    }

    /// Clear All says its name and nothing else, in the middle of the key, in every language: with
    /// media and a slide up, at the column's foot, at its own place and stopped at the top.
    #[test]
    fn clear_all_says_only_its_name_wherever_it_stands() {
        use crate::i18n::{Language, with_language};
        for language in Language::ALL {
            with_language(language, || {
                for (zoom, size, open) in [
                    (1.0, vec2(1440.0, 900.0), false),
                    (1.0, vec2(1280.0, 800.0), true),
                    (0.9, vec2(1057.0, 600.0), true),
                ] {
                    let mut side = RightSide::new(zoom, size);
                    side.show = two_videos(0);
                    side.show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
                    side.state.video_live = Some(announced_video("Walk-in.mp4"));
                    side.state.video_controls_open = open;
                    side.rest();
                    assert!(side.show.live().is_some() && side.show.live_media().is_some());
                    side.point_beside();
                    let says_its_name = |side: &RightSide, place: &str| {
                        let clear = side.clear_all().rect;
                        let what = format!("{language:?} {size:?} {place}, {clear:?}");
                        let inside: Vec<_> =
                            side.texts.iter().filter(|(_, at, seen)| *seen && clear.contains(at.center())).collect();
                        assert_eq!(inside.len(), 1, "{what}: {inside:?}");
                        let (said, at, _) = inside[0];
                        assert_eq!(said, t("right.clear_all", "Clear All"), "{what}");
                        assert!((at.center().x - clear.center().x).abs() < 2.0, "{what}: {at:?}");
                        assert!((at.center().y - clear.center().y).abs() < 3.5, "{what}: {at:?}");
                    };
                    let foot = size.y - GAP - RIGHT_INSET - CLEAR_ALL;
                    let stands = side.clear_all().rect.min.y;
                    assert!(!open || (stands - foot).abs() < 0.51, "{size:?}: at the foot, {stands}");
                    says_its_name(&side, "as it opens");
                    side.scroll_to_end(true);
                    let stands = side.clear_all().rect.min.y;
                    assert!(!open || (stands - TOP_BAR - RIGHT_INSET).abs() < 0.51, "{size:?}: at the top, {stands}");
                    says_its_name(&side, "scrolled to the end");
                }
            });
        }
    }

    /// A finger that flicks the page and taps while it runs out presses no key that is moving; a swipe
    /// that begins on Clear All or a layer key scrolls, and clears nothing.
    #[test]
    fn a_tap_as_the_page_runs_out_and_a_swipe_over_the_keys_clear_nothing() {
        let touch = |phase, at: egui::Pos2| Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(1),
            phase,
            pos: at,
            force: None,
        };
        let size = vec2(1280.0, 800.0);
        for (from, what) in [(0, "MEDIA"), (6, "Clear All"), (7, "the picture")] {
            let mut side = RightSide::with_video(1.0, size, false);
            // (That there is a touch screen is known from the first touch.)
            let away = pos2(400.0, 400.0);
            side.draw(vec![touch(egui::TouchPhase::Start, away), touch(egui::TouchPhase::End, away)]);
            side.rest();
            // As often as a screen draws: at a third of that, egui sees no speed to run out with.
            side.step = 1.0 / 60.0;
            let start = match from {
                6 => side.clear_all().rect.center(),
                7 => side.picture.expect("the picture").center(),
                key => side.layer(key).rect.center(),
            };
            side.draw(vec![touch(egui::TouchPhase::Start, start), Event::PointerMoved(start), press(start, true)]);
            let mut at = start;
            for _ in 0..8 {
                at.y -= 12.0;
                side.draw(vec![touch(egui::TouchPhase::Move, at), Event::PointerMoved(at)]);
            }
            let lifted = [touch(egui::TouchPhase::End, at), press(at, false), Event::PointerGone];
            side.draw(lifted.into());
            assert_eq!(side.commands, vec![], "the swipe from {what}");
            let before = side.layers[0].min.y;
            side.draw(vec![]);
            assert!(side.layers[0].min.y < before - 1.0, "from {what}: it runs out");
            // On the first layer key that is still in sight.
            let target = side.layers.iter().find(|key| key.height() > 30.0);
            let Some(target) = target.map(|key| key.center()) else { panic!("{what}: no layer key in sight") };
            side.draw(vec![touch(egui::TouchPhase::Start, target), Event::PointerMoved(target), press(target, true)]);
            side.draw(vec![touch(egui::TouchPhase::End, target), press(target, false), Event::PointerGone]);
            assert_eq!(side.commands, vec![], "a tap as it runs out, from {what}");
        }
    }

    fn touch(phase: egui::TouchPhase, at: egui::Pos2) -> Event {
        Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(1), phase, pos: at, force: None }
    }

    impl RightSide {
        /// The column with an open video box and twenty cards on each tab that has cards of its own, one
        /// tab open.
        fn full(tab: usize) -> Self {
            let mut side = Self::with_video(1.0, vec2(1280.0, 800.0), true);
            let names = (1..=20).map(|at| format!("Card {at}"));
            side.state.props = names.clone().map(crate::props::Prop::new).collect();
            side.state.macros = names.map(crate::macros::Macro::new).collect();
            side.state.live_tab = tab;
            side.rest();
            side
        }

        fn scrolled(&self) -> f32 {
            self.ctx.data(|data| data.get_temp::<ColumnKept>(column_kept_id())).expect("drawn").scrolled
        }

        /// Where Pause is, at the left of the row over the box's bar.
        fn pause(&self) -> egui::Pos2 {
            let bar = self.key(egui::Id::unique("video controls")).rect;
            pos2(bar.min.x + 20.0, bar.min.y - VIDEO_GAP - VIDEO_ROW / 2.0)
        }

        /// A finger that comes and goes at `at`, between two drawings and the next.
        fn tap(&mut self, at: egui::Pos2) {
            self.commands.clear();
            self.draw(vec![touch(egui::TouchPhase::Start, at), Event::PointerMoved(at), press(at, true)]);
            self.draw(vec![touch(egui::TouchPhase::End, at), press(at, false), Event::PointerGone]);
        }

        /// A finger's flick in the gap at the column's left, up or down; the page runs on as it ends.
        fn flick(&mut self, up: bool) {
            self.flick_by(if up { -12.0 } else { 12.0 });
        }

        /// The same, `by` points in each drawing.
        fn flick_by(&mut self, by: f32) {
            // As often as a screen draws: at a third of that, egui sees no speed to run out with.
            self.step = 1.0 / 60.0;
            let mut at = pos2(self.clear_all().rect.min.x - 6.0, 400.0);
            self.draw(vec![touch(egui::TouchPhase::Start, at), Event::PointerMoved(at), press(at, true)]);
            for _ in 0..8 {
                at.y += by;
                self.draw(vec![touch(egui::TouchPhase::Move, at), Event::PointerMoved(at)]);
            }
            self.draw(vec![touch(egui::TouchPhase::End, at), press(at, false), Event::PointerGone]);
            self.draw(vec![]);
        }

        /// What the last drawing took a click on, but for the catch.
        fn clicked(&self) -> Option<egui::Id> {
            let clicked = self.ctx.viewport(|viewport| viewport.interact_widgets.clicked);
            clicked.filter(|id| (0..CATCHES).all(|piece| *id != catch_id(piece)) && *id != moved_catch_id())
        }

        /// Places all over the column, on every kind of key and card in it.
        fn places(&self) -> Vec<egui::Pos2> {
            let (left, right) = (self.clear_all().rect.min.x, self.clear_all().rect.max.x);
            let across = [0.12, 0.5, 0.78, 0.95].map(|part| left + (right - left) * part);
            let down = (0..9).map(|step| TOP_BAR + 30.0 + 78.0 * step as f32);
            down.flat_map(|y| across.map(|x| pos2(x, y))).collect()
        }
    }

    /// A tap while the page or a tab's list runs on from a flick only stops it, wherever it lands: on the
    /// video's keys, its faders, a layer key, a tab key or a card. Only Clear All standing still is
    /// pressed.
    #[test]
    fn a_tap_as_the_right_side_runs_out_only_stops_it_whatever_is_there() {
        for tab in 0..6 {
            let mut side = RightSide::full(tab);
            side.draw(vec![touch(egui::TouchPhase::Start, pos2(400.0, 400.0))]);
            side.draw(vec![touch(egui::TouchPhase::End, pos2(400.0, 400.0)), Event::PointerGone]);
            let (mut up, mut tapped) = (true, 0);
            for at in side.places() {
                let from = side.scrolled();
                side.flick(up);
                let going = side.scrolled();
                side.draw(vec![]);
                if (side.scrolled() - going).abs() < 1.0 {
                    // It has come to an end of the page.
                    up = !up;
                    (0..30).for_each(|_| side.draw(vec![]));
                    continue;
                }
                let clear = side.clear_all().rect;
                side.tap(at);
                let what = format!("tab {tab}, {at:?}, scrolled {going} from {from}");
                if clear.expand(6.0).contains(at) {
                    let asked = side.commands.as_slice();
                    assert!(asked.is_empty() || *asked == [Command::ClearAll], "{what}: {asked:?}");
                } else {
                    assert_eq!((side.clicked(), side.commands.as_slice()), (None, &[][..]), "{what}");
                    let quiet = side.state.video_request.is_none() && side.state.timers.iter().all(|t| !t.running());
                    assert!(quiet && side.state.live_tab == tab, "{what}");
                    let stopped = side.scrolled();
                    (0..5).for_each(|_| side.draw(vec![]));
                    assert!((side.scrolled() - stopped).abs() < 1.0, "{what}: it has stopped");
                }
                tapped += 1;
                (0..30).for_each(|_| side.draw(vec![]));
            }
            assert!(tapped >= 12, "tab {tab}: {tapped} taps as it moved");
        }
    }

    /// The offsets of a run-out from `side`'s place after a gentle flick up, drawing by drawing, to its end.
    fn run_out(side: &mut RightSide) -> Vec<f32> {
        side.flick_by(-3.0);
        let mut offsets = vec![side.scrolled()];
        for _ in 0..400 {
            side.draw(vec![]);
            offsets.push(side.scrolled());
        }
        offsets
    }

    /// The end of a run-out creeps for a second and more: a page at rest to the eye. A tap on Pause then
    /// pauses, and one on Clear All in the middle of the page clears, at every moment of it.
    #[test]
    fn a_tap_as_a_run_out_creeps_to_its_end_presses_what_is_there() {
        let ready = |down: f32| {
            let mut side = RightSide::full(0);
            side.draw(vec![touch(egui::TouchPhase::Start, pos2(400.0, 400.0))]);
            side.draw(vec![touch(egui::TouchPhase::End, pos2(400.0, 400.0)), Event::PointerGone]);
            if down > 0.0 {
                side.point_beside();
                side.turn(down);
                side.draw(vec![Event::PointerGone]);
            }
            side.rest();
            side
        };
        // The drawings from where it has less than `PAGE_MOVES` to go to where it stops.
        let creep = |offsets: &[f32]| {
            let end = *offsets.last().expect("drawn");
            let from = offsets.iter().position(|at| (end - at).abs() < PAGE_MOVES).expect("an end");
            let to = offsets.iter().position(|at| (end - at).abs() < 0.01).expect("an end");
            assert!(to > from + 30, "it creeps: {from} to {to}");
            (from, to)
        };
        let (from, to) = creep(&run_out(&mut ready(0.0)));
        assert!(to > from + 18, "still creeping after 0.3 s");
        let mut side = ready(0.0);
        side.flick_by(-3.0);
        (0..from + 18).for_each(|_| side.draw(vec![]));
        let pause = side.pause();
        side.tap(pause);
        assert!(side.state.video_request.is_some(), "Pause, {pause:?}");

        let stops = {
            let side = ready(0.0);
            side.ctx.data(|data| data.get_temp::<ColumnKept>(column_kept_id())).expect("drawn").stops_at
        };
        let mut side = ready(stops - 170.0);
        let before = side.clear_all().rect;
        let (from, to) = creep(&run_out(&mut side));
        let after = side.clear_all().rect;
        assert!(before.min.y - after.min.y > 30.0 && side.scrolled() < stops, "in mid-page: {before:?}, {after:?}");
        for at in (from..to).step_by(4) {
            for part in [0.1, 0.5, 0.9] {
                let mut side = ready(stops - 170.0);
                side.flick_by(-3.0);
                (0..at).for_each(|_| side.draw(vec![]));
                let clear = side.clear_all().rect;
                side.tap(clear.lerp_inside(vec2(0.5, part)));
                assert_eq!(side.commands, vec![Command::ClearAll], "drawing {at} of {from} to {to}, at {part}");
            }
        }
    }

    /// The last of a trackpad's momentum, a fraction of a point at a time, keeps no click from what is
    /// under the mouse.
    #[test]
    fn a_trackpads_last_momentum_keeps_no_click_back() {
        let mut side = RightSide::full(0);
        side.step = 1.0 / 60.0;
        side.point_beside();
        side.turn(60.0);
        side.rest();
        let pause = side.pause();
        side.draw(vec![Event::PointerMoved(pause + vec2(0.0, 30.0))]);
        side.draw(vec![RightSide::wheel(-30.0)]);
        for _ in 0..60 {
            side.draw(vec![RightSide::wheel(-0.08)]);
        }
        let from = side.scrolled();
        side.draw(vec![RightSide::wheel(-0.08), press(pause + vec2(0.0, 30.0), true)]);
        side.draw(vec![RightSide::wheel(-0.08), press(pause + vec2(0.0, 30.0), false)]);
        assert!((side.scrolled() - from).abs() > 0.05, "it still creeps");
        assert!(side.state.video_request.is_some(), "Pause");
    }

    /// A tap so quick that it comes and goes between two drawings presses nothing as the page runs out, and
    /// stops it.
    #[test]
    fn a_tap_within_one_drawing_stops_a_run_out() {
        for tab in [0, 2] {
            let mut side = RightSide::full(tab);
            side.draw(vec![touch(egui::TouchPhase::Start, pos2(400.0, 400.0))]);
            side.draw(vec![touch(egui::TouchPhase::End, pos2(400.0, 400.0)), Event::PointerGone]);
            side.flick(true);
            let going = side.scrolled();
            side.draw(vec![]);
            assert!(side.scrolled() - going > 3.0, "tab {tab}: it runs out");
            let at = pos2(side.clear_all().rect.center().x, 300.0);
            side.commands.clear();
            let at_once = [touch(egui::TouchPhase::Start, at), Event::PointerMoved(at), press(at, true)];
            let lifted = [touch(egui::TouchPhase::End, at), press(at, false), Event::PointerGone];
            side.draw(at_once.into_iter().chain(lifted).collect());
            assert_eq!((side.clicked(), side.commands.as_slice()), (None, &[][..]), "tab {tab}");
            let stopped = side.scrolled();
            (0..10).for_each(|_| side.draw(vec![]));
            assert!((side.scrolled() - stopped).abs() < 0.5, "tab {tab}: it has stopped");
        }
    }

    /// A mouse that comes into the window just after the video's box has gone is no finger: its click is
    /// for what is there now.
    #[test]
    fn a_mouse_that_comes_in_as_the_video_box_goes_presses_what_is_there() {
        for at_once in [false, true] {
            let mut side = RightSide::with_video(1.0, vec2(1440.0, 1000.0), true);
            let was = side.layer(1).rect;
            side.state.video_live = None;
            (0..3).for_each(|_| side.draw(vec![]));
            let clear = side.clear_all().rect;
            assert!(!side.layer(1).rect.intersects(was), "it has moved");
            let at = clear.center();
            let asked = if at_once {
                side.commands.clear();
                side.draw(vec![Event::PointerMoved(at), press(at, true)]);
                side.draw(vec![press(at, false)]);
                side.commands.clone()
            } else {
                side.click(at)
            };
            assert_eq!(asked, vec![Command::ClearAll], "moved and pressed at once: {at_once}");
        }
    }

    /// The wheel turned under a mouse that rests, and clicked: only what was under it before, and is
    /// still, takes the click.
    #[test]
    fn a_click_as_the_wheel_turns_reaches_only_what_was_under_the_mouse() {
        for tab in 0..6 {
            let mut side = RightSide::full(tab);
            for (n, at) in side.places().into_iter().enumerate() {
                side.draw(vec![Event::PointerMoved(at)]);
                side.rest();
                let under = side.ctx.viewport(|viewport| viewport.hits.click.map(|widget| widget.id));
                let from = side.scrolled();
                side.draw(vec![RightSide::wheel(if from < 200.0 || n % 3 == 0 { 70.0 } else { -70.0 })]);
                (0..3).for_each(|_| side.draw(vec![]));
                if (side.scrolled() - from).abs() < 1.0 {
                    continue;
                }
                side.press_here(at);
                let clicked = side.clicked();
                assert!(clicked.is_none() || clicked == under, "tab {tab}, {at:?}: {clicked:?}, before {under:?}");
                // (Whatever was pressed on purpose is put back.)
                (side.state.live_tab, side.state.video_controls_open) = (tab, true);
                side.state.timers.iter_mut().for_each(|timer| timer.reset(0));
                side.draw(vec![Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]);
            }
        }
    }

    /// Clear All that stands still clears at once in the middle of a scroll: at the foot and stopped at the
    /// top, tapped as the page runs on, and clicked by a mouse that rests on it as the wheel turns.
    #[test]
    fn clear_all_standing_still_clears_in_the_middle_of_a_scroll() {
        for at_the_top in [false, true] {
            let mut side = RightSide::full(0);
            side.draw(vec![touch(egui::TouchPhase::Start, pos2(400.0, 400.0))]);
            side.draw(vec![touch(egui::TouchPhase::End, pos2(400.0, 400.0)), Event::PointerGone]);
            if at_the_top {
                let stops =
                    side.ctx.data(|data| data.get_temp::<ColumnKept>(column_kept_id())).expect("drawn").stops_at;
                side.point_beside();
                side.turn(stops + 40.0);
                side.draw(vec![Event::PointerGone]);
                side.rest();
            }
            let clear = side.clear_all().rect;
            // Short of what would move it from the foot.
            side.step = 1.0 / 60.0;
            let mut at = pos2(clear.min.x - 6.0, 400.0);
            side.draw(vec![touch(egui::TouchPhase::Start, at), Event::PointerMoved(at), press(at, true)]);
            for _ in 0..6 {
                at.y -= 2.0;
                side.draw(vec![touch(egui::TouchPhase::Move, at), Event::PointerMoved(at)]);
            }
            side.draw(vec![touch(egui::TouchPhase::End, at), press(at, false), Event::PointerGone]);
            let before = side.scrolled();
            side.draw(vec![]);
            assert!((side.scrolled() - before).abs() > 0.5, "it runs on, at the top: {at_the_top}");
            assert_eq!(side.clear_all().rect, clear, "at the top: {at_the_top}");
            side.tap(clear.center());
            assert_eq!(side.commands, vec![Command::ClearAll], "tapped, at the top: {at_the_top}");
            // The mouse.
            side.step = 0.05;
            side.rest();
            side.draw(vec![Event::PointerMoved(clear.center())]);
            side.rest();
            for _ in 0..3 {
                side.draw(vec![RightSide::wheel(2.0)]);
            }
            assert_eq!(side.clear_all().rect, clear, "at the top: {at_the_top}");
            assert_eq!(side.press_here(clear.center()), vec![Command::ClearAll], "clicked, at the top: {at_the_top}");
        }
    }

    /// A finger has no place until it touches: as the video's box goes by itself, a tap where SLIDE stood
    /// is SLIDE, wherever a finger was last, and never the key that moved there.
    #[test]
    fn a_tap_as_the_video_box_goes_is_judged_by_where_the_keys_were() {
        for last in [None, Some(pos2(400.0, 400.0))] {
            let mut side = RightSide::with_video(1.0, vec2(1440.0, 1000.0), true);
            if let Some(last) = last {
                side.tap(last);
                side.rest();
            }
            let slide = side.layer(1).rect.center();
            side.state.video_live = None;
            side.draw(vec![]);
            side.draw(vec![]);
            assert!(!side.layer(1).rect.contains(slide), "it has moved");
            side.tap(slide);
            assert_eq!(side.commands, vec![Command::Clear(Layer::Slides)], "{last:?}");
            side.rest();
            // A moment later a tap is for what is there.
            let slide = side.layer(1).rect.center();
            side.tap(slide);
            assert_eq!(side.commands, vec![Command::Clear(Layer::Slides)], "{last:?}: a moment later");
        }
    }

    /// A timer's name kept that gives every card another height, by whatever keeps it, or a timer deleted,
    /// moves other timers' keys under a resting pointer: a click just then, or a tap, starts none of them.
    #[test]
    fn a_press_as_the_timers_cards_change_their_height_starts_no_other_timer() {
        let long = "Предупреждение".to_owned();
        for finger in [false, true] {
            for change in ["taller", "shorter", "deleted"] {
                let mut side = RightSide::new(1.0, vec2(1440.0, 1000.0));
                side.state.timers.truncate(5);
                if change == "shorter" {
                    side.state.timers[0].name.clone_from(&long);
                }
                side.rest();
                let start = |side: &RightSide, at: usize| {
                    side.key(egui::Id::unique(("timer start", side.state.timers[at].id))).rect
                };
                let at = start(&side, 2).center();
                side.draw(if finger { vec![] } else { vec![Event::PointerMoved(at)] });
                match change {
                    "taller" => side.state.timers[0].name.clone_from(&long),
                    "shorter" => side.state.timers[0].name = "Sermon".to_owned(),
                    _ => drop(side.state.timers.remove(0)),
                }
                side.draw(vec![]);
                side.draw(vec![]);
                if finger {
                    side.tap(at);
                } else {
                    side.press_here(at);
                }
                let running = |side: &RightSide| side.state.timers.iter().filter(|timer| timer.running()).count();
                assert_eq!(running(&side), 0, "{change}, finger: {finger}");
                side.rest();
                let now_at = start(&side, 1).center();
                if finger {
                    side.tap(now_at);
                } else {
                    side.click(now_at);
                }
                assert!(side.state.timers[1].running(), "{change}, finger: {finger}: a moment later");
            }
        }
    }

    /// A tab opened by a key, the View menu or the ready sheet comes into sight with its first cards, also
    /// when it was open already; the page goes no further than that takes, and not at all where they are in
    /// sight.
    #[test]
    fn a_tab_opened_by_anything_but_its_key_comes_into_sight() {
        let seen = |side: &RightSide, words: &str| side.texts.iter().any(|(said, _, seen)| said == words && *seen);
        let mut side = RightSide::full(0);
        assert!(!seen(&side, "Timer 1"), "under the foot");
        for (tab, first) in [(0, "Timer 1"), (0, "Timer 1"), (2, "Card 1"), (1, "Message 1")] {
            side.point_beside();
            side.scroll_to_end(false);
            side.state.open_tab(tab);
            side.rest();
            assert!(seen(&side, first), "tab {tab}");
            let key = side.tab(tab);
            assert!(key.interact_rect.height() >= key.rect.height() - 0.5, "tab {tab}: its key");
            // From far down its list too.
            side.scroll_to_end(true);
            side.state.open_tab(tab);
            side.rest();
            assert!(seen(&side, first), "tab {tab}, from its list's foot");
        }
        // All of a short list in sight: nothing moves.
        let mut side = RightSide::new(1.0, vec2(1440.0, 1000.0));
        side.state.timers.truncate(2);
        side.rest();
        side.state.open_tab(0);
        side.rest();
        assert_eq!(side.scrolled(), 0.0);
    }

    /// Scrolled out of sight, the preview's picture doesn't have the window drawn for it, not in the
    /// middle of a fade either; nor do the time left and the meters under it, once those are.
    #[test]
    fn a_preview_scrolled_out_of_sight_asks_for_no_drawing() {
        let mut side = RightSide::with_video(1.0, vec2(1280.0, 800.0), true);
        side.state.preview_in_view = false;
        side.draw(vec![]);
        let painted = |side: &RightSide| (side.state.preview_painted, side.state.preview_words_painted);
        assert_eq!(painted(&side), (true, true));
        side.point_beside();
        // Down to the box's own top: the picture is over the edge, the box in sight.
        let bar = side.key(egui::Id::unique("video controls")).rect;
        side.turn(bar.min.y - TOP_BAR);
        side.rest();
        assert_eq!(painted(&side), (false, true), "the box alone");
        side.scroll_to_end(true);
        assert_eq!(painted(&side), (false, false), "the list alone");
        assert!(side.state.preview_in_view, "the view has it all the same, for the cameras");
        side.fading = true;
        (0..30).for_each(|_| side.draw(vec![]));
        assert!(side.again.is_none_or(|again| again > Duration::from_millis(50)), "a fade: {:?}", side.again);
        side.scroll_to_end(false);
        assert_eq!(painted(&side), (true, true), "back");
        assert!(side.again.is_some_and(|again| again <= Duration::from_millis(50)), "the fade is drawn");
    }

    /// The box in sight in part, its bar over the top edge: as its video ends, what is over the bar
    /// comes where its keys were, and a press just then asks nothing of it.
    #[test]
    fn a_video_that_ends_with_its_box_in_sight_in_part_leaves_nothing_to_press_there() {
        let mut side = RightSide::with_video(1.0, vec2(1280.0, 800.0), true);
        side.show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        side.rest();
        side.point_beside();
        for by in [15.0, 45.0, 75.0, 105.0, 135.0] {
            side.state.video_live = Some(announced_video("Walk-in.mp4"));
            side.point_beside();
            side.scroll_to_end(false);
            let bar = side.key(egui::Id::unique("video controls")).rect;
            side.turn(bar.max.y - TOP_BAR + 40.0);
            side.rest();
            let at = pos2(bar.center().x, TOP_BAR + by);
            side.draw(vec![Event::PointerMoved(at)]);
            (side.state.menu_asked, side.state.video_request) = (None, None);
            side.state.video_live = None;
            side.draw(vec![]);
            side.draw(vec![]);
            assert_eq!(side.press_here(at), vec![], "{by}");
            assert!(side.state.menu_asked.is_none() && side.state.video_request.is_none(), "{by}");
        }
    }

    /// Scrolled anywhere and left alone, the column asks for nothing more: the next drawing is for the
    /// clock's next second.
    #[test]
    fn a_scrolled_right_side_comes_to_rest() {
        for (zoom, size) in [(1.0, vec2(1280.0, 800.0)), (0.9, vec2(1057.0, 600.0))] {
            let mut side = RightSide::new(zoom, size);
            side.rest();
            side.point_beside();
            for _ in 0..12 {
                side.turn(77.0);
                (0..30).for_each(|_| side.draw(vec![]));
                assert!(
                    side.again.is_none_or(|again| again > Duration::from_millis(900)),
                    "{size:?}: {:?}",
                    side.again
                );
            }
        }
    }

    /// When a video goes, its open box goes with it and the keys move up under the pointer; when
    /// one comes, they move down. A click just then is the one that was meant: a double-click on
    /// Clear All or MEDIA never presses a tool or another key, one on a tool never presses Clear
    /// All, and Clear All and the layer keys work all along.
    #[test]
    fn a_click_as_the_video_box_comes_or_goes_never_presses_what_moved_under_the_pointer() {
        struct Column {
            ctx: egui::Context,
            show: Show,
            state: HomeState,
            size: egui::Vec2,
            time: f64,
            commands: Vec<Command>,
            tools: usize,
            /// Clear All and MEDIA, where the last frame drew them.
            keys: [(egui::Id, egui::Pos2); 2],
        }
        impl Column {
            fn new(zoom: f32, size: egui::Vec2, video: bool) -> Self {
                let ctx = styled();
                ctx.options_mut(|options| options.zoom_factor = zoom);
                let state = HomeState {
                    video_live: video.then(|| announced_video("Walk-in.mp4")),
                    video_controls_open: true,
                    ..HomeState::default()
                };
                let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
                let keys = [egui::Id::unique("clear all"), egui::Id::unique(("layer key", 0usize))];
                let keys = keys.map(|id| (id, egui::Pos2::ZERO));
                let mut column = Self { ctx, show, state, size, time: 0.0, commands: vec![], tools: 0, keys };
                column.wait(3);
                column
            }

            /// One frame, 50 ms after the last. The tools are one key over all their room, which
            /// starts a video; Clear All and MEDIA take it off, as they do in the app.
            fn draw(&mut self, events: Vec<Event>) {
                self.time += 0.05;
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size)),
                    time: Some(self.time),
                    events,
                    ..RawInput::default()
                };
                let preview = crate::home::Preview { amount: 1.0, ..Default::default() };
                let (mut asked, mut tool) = (Vec::new(), false);
                let output = self.ctx.run_ui(raw, |ui| {
                    right_column(ui, &self.show, &mut self.state, preview, &mut asked, |ui, _| {
                        tool = ui.interact(ui.max_rect(), egui::Id::unique("tools"), Sense::click()).clicked();
                    });
                    // (Asked here: between two frames egui gives where a key was in the one before the last.)
                    for (id, at) in &mut self.keys {
                        *at = ui.ctx().read_response(*id).expect("drawn").rect.center();
                    }
                });
                output.drop_without_applying_deltas();
                if tool {
                    self.tools += 1;
                    self.state.video_live = Some(announced_video("Walk-in.mp4"));
                }
                if asked.iter().any(|asked| matches!(asked, Command::ClearAll | Command::Clear(Layer::Media))) {
                    self.state.video_live = None;
                }
                self.commands.extend(asked);
            }

            fn wait(&mut self, frames: usize) {
                (0..frames).for_each(|_| self.draw(vec![]));
            }

            fn key(&self, id: egui::Id) -> egui::Pos2 {
                self.keys.iter().find(|(key, _)| *key == id).expect("one of the two").1
            }

            fn click(&mut self, at: egui::Pos2) {
                self.draw(vec![Event::PointerMoved(at)]);
                self.draw(vec![press(at, true)]);
                self.draw(vec![press(at, false)]);
            }
        }
        let (clear_all, media) = (egui::Id::unique("clear all"), egui::Id::unique(("layer key", 0usize)));
        // (In lower ones Clear All stands at the foot with the box open and closed, and doesn't move.)
        for (zoom, size) in [(1.0, vec2(1280.0, 800.0)), (1.0, vec2(1440.0, 900.0)), (1.0, vec2(1440.0, 1000.0))] {
            // A double-click on Clear All, and on MEDIA: the same key twice.
            for (id, command) in [(clear_all, Command::ClearAll), (media, Command::Clear(Layer::Media))] {
                let mut column = Column::new(zoom, size, true);
                let at = column.key(id);
                column.click(at);
                assert!(column.state.video_live.is_none(), "{size:?}");
                column.wait(1);
                let up = at.y - column.key(id).y;
                // A tool comes to stand where Clear All was. (Half of Clear All, and the room over the
                // tools, take 43 at most.)
                assert!(up > 44.0, "{size:?}: the keys moved up by {up}: no tool stands where Clear All was");
                column.click(at);
                assert_eq!((column.commands, column.tools), (vec![command; 2], 0), "{size:?}: {command:?} twice");
            }

            // The video ends by itself just before the click on Clear All, the pointer at rest on it.
            let mut column = Column::new(zoom, size, true);
            let at = column.key(clear_all);
            column.draw(vec![Event::PointerMoved(at)]);
            column.state.video_live = None;
            column.wait(2);
            column.click(at);
            assert_eq!((column.commands, column.tools), (vec![Command::ClearAll], 0), "{size:?}: as it ends");

            // Pressed a little off where the pointer was, and let go a little further off: the key
            // is the one the press was meant for.
            let mut column = Column::new(zoom, size, true);
            let at = column.key(media);
            column.draw(vec![Event::PointerMoved(at)]);
            column.state.video_live = None;
            column.wait(2);
            let (pressed, let_go) = (at + vec2(5.0, 0.0), at + vec2(7.0, 0.0));
            column.draw(vec![Event::PointerMoved(pressed)]);
            column.draw(vec![press(pressed, true)]);
            column.draw(vec![Event::PointerMoved(let_go)]);
            column.draw(vec![press(let_go, false)]);
            let asked = (column.commands, column.tools);
            assert_eq!(asked, (vec![Command::Clear(Layer::Media)], 0), "{size:?}: slipped");

            // A tap where Clear All was, the pointer last seen elsewhere: a tool is there now, and
            // it takes nothing yet.
            let mut column = Column::new(zoom, size, true);
            let at = column.key(clear_all);
            column.draw(vec![Event::PointerMoved(pos2(100.0, 300.0))]);
            column.state.video_live = None;
            column.wait(2);
            column.draw(vec![Event::PointerMoved(at), press(at, true)]);
            column.draw(vec![press(at, false)]);
            assert_eq!((column.commands, column.tools), (vec![], 0), "{size:?}: a tap from elsewhere");

            // The pointer moved to where Clear All is now: it works at once. A tool waits a moment.
            let mut column = Column::new(zoom, size, true);
            let at = column.key(clear_all);
            column.draw(vec![Event::PointerMoved(at)]);
            column.state.video_live = None;
            column.wait(2);
            let now_at = column.key(clear_all);
            column.click(now_at);
            assert_eq!((column.commands.as_slice(), column.tools), (&[Command::ClearAll][..], 0), "{size:?}: moved");
            column.wait(12);
            column.click(at);
            assert_eq!((column.commands.len(), column.tools), (1, 1), "{size:?}: the tools again");

            // A tool that starts a video, where Clear All comes to be: the second click of a
            // double-click takes nothing off the screens.
            let there = {
                let column = Column::new(zoom, size, true);
                column.key(clear_all)
            };
            let mut column = Column::new(zoom, size, false);
            column.click(there);
            assert_eq!(column.tools, 1, "{size:?}: a tool stands there");
            column.wait(1);
            assert!(column.key(clear_all).distance(there) < 1.0, "{size:?}: Clear All stands there now");
            column.click(there);
            assert_eq!((column.commands, column.tools), (vec![], 1), "{size:?}: a video started");
        }
    }

    #[test]
    fn preview_arrow_is_26_by_24_with_three_screens() {
        use crate::screens::{Output, Screen};
        let ctx = egui::Context::default();
        let show = Show::new(Vec::new());
        let mut state = HomeState {
            screens: ["Room", "Lobby", "Stream"].map(|name| Screen::new(name.to_owned(), Output::Window)).into(),
            ..HomeState::default()
        };
        let block = Rect::from_min_size(pos2(10.0, 10.0), vec2(320.0, 316.0 + NEXT_LINE));
        let output = ctx.run_ui(RawInput::default(), |ui| {
            preview_block(
                ui,
                &show,
                &mut state,
                &mut Vec::new(),
                crate::home::Preview::default(),
                PreviewRoom::whole(block),
                false,
                kit::Pace::Lamp,
            );
            let arrow = ctx.read_response(ui.scope_id().with("look at one screen")).expect("preview arrow");
            assert_eq!(arrow.rect.size() - vec2(0.0, kit::Key::small().depth), vec2(26.0, 24.0));
            assert_eq!(arrow.rect.min.y, block.min.y + 24.0 - 13.0);
        });
        output.drop_without_applying_deltas();
    }

    #[test]
    fn the_search_field_shrinks_and_the_name_gives_way_before_the_search_is_ever_left_out() {
        use crate::i18n::{Language, with_language};
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        let name_shown = |ctx: &egui::Context| ctx.data(|data| data.get_temp::<bool>(bar_name_id())).unwrap_or(true);
        for language in Language::ALL {
            with_language(language, || {
                let ctx = egui::Context::default();
                crate::studio::apply_style(&ctx);
                let mut state = HomeState::default();
                for wide in [1440.0, 1280.0, 1100.0] {
                    // The name follows the drawing before: the second drawing has settled.
                    for time in [0.0, 0.1, 0.2] {
                        toolbar_in(&ctx, &show, &mut state, time, wide);
                    }
                    let find = state.find_rect.unwrap_or_else(|| panic!("{language:?} at {wide}: no search field"));
                    assert!(find.width() >= FIND_LEAST, "{language:?} at {wide}: {find:?}");
                    if wide >= 1440.0 {
                        assert!(name_shown(&ctx), "{language:?}: a wide window shows the name");
                    }
                }
                // With Stop assistants in the bar too (AI assistants have full control), the
                // search is still there.
                let mut stopping = HomeState::default();
                stopping.mcp.stage(crate::mcp::pane::Staged::Full);
                for wide in [1440.0, 1280.0, 1100.0] {
                    for time in [0.0, 0.1, 0.2] {
                        toolbar_in(&ctx, &show, &mut stopping, time, wide);
                    }
                    let find =
                        stopping.find_rect.unwrap_or_else(|| panic!("{language:?} at {wide}, stopping: no search"));
                    assert!(find.width() >= FIND_LEAST, "{language:?} at {wide}, stopping: {find:?}");
                }
                // Too narrow for the search even alone, the name is back in its place.
                for time in [0.5, 0.6, 0.7] {
                    toolbar_in(&ctx, &show, &mut state, time, 700.0);
                }
                assert!(state.find_rect.is_none(), "{language:?}");
                assert!(name_shown(&ctx), "{language:?}");
                // Wider again, the name comes back.
                for time in [1.0, 1.1, 1.2] {
                    toolbar_in(&ctx, &show, &mut state, time, 1440.0);
                }
                assert!(name_shown(&ctx), "{language:?}");
            });
        }
    }

    /// Draws the top bar the same way, and what it asked.
    fn toolbar_frame(
        ctx: &egui::Context,
        show: &Show,
        state: &mut HomeState,
        events: Vec<Event>,
        time: f64,
    ) -> Vec<Command> {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
            time: Some(time),
            events,
            ..RawInput::default()
        };
        let mut commands = Vec::new();
        let output = ctx.run_ui(raw, |ui| toolbar(ui, show, state, &mut commands));
        output.drop_without_applying_deltas();
        commands
    }

    /// A key that changes what the screens show is never pressed by Return or Space while it has
    /// the keyboard (Tab gives it that), only by the pointer: `id` is given the keyboard, Return
    /// and then Space are pressed on it, and `unchanged` must hold of the state and of what was
    /// asked after each; then it is clicked, and `changed` must hold. As a VoxLive card's Show
    /// (`live_tabs::tests`). `frame` draws the state with these events at this time.
    fn pressed_only_by_the_pointer<S>(
        ctx: &egui::Context,
        state: &mut S,
        id: egui::Id,
        mut frame: impl FnMut(&mut S, Vec<Event>, f64) -> Vec<Command>,
        unchanged: impl Fn(&S, &[Command]) -> bool,
        changed: impl FnOnce(&S, &[Command]) -> bool,
    ) {
        let mut time = ctx.input(|input| input.time) + 0.1;
        let mut draw = |state: &mut S, events: Vec<Event>| {
            time += 0.1;
            frame(state, events, time)
        };
        draw(state, vec![]);
        for pressed in [egui::Key::Enter, egui::Key::Space] {
            ctx.memory_mut(|memory| memory.request_focus(id));
            draw(state, vec![]);
            assert!(ctx.memory(|memory| memory.has_focus(id)), "the keyboard is on {id:?}");
            let asked = draw(state, vec![key(pressed)]);
            assert!(unchanged(state, &asked), "{pressed:?} on {id:?} changes nothing: {asked:?}");
        }
        // The pointer's click on it does.
        let at = ctx.read_response(id).expect("drawn").rect.center();
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut asked = Vec::new();
        for events in [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
            asked.extend(draw(state, events));
        }
        assert!(changed(state, &asked), "a click on {id:?}: {asked:?}");
    }

    /// Pressed, what shows of Clear All's edge is grey whenever the key is grey (a fault of the
    /// design's first draft, kept fixed).
    #[test]
    fn clear_alls_edge_is_grey_whenever_its_face_is_grey() {
        let idle = clear_all_look(0.0);
        assert_eq!((idle.fill, idle.hover, idle.edge), (BUTTON, BUTTON, KEY_EDGE), "nothing shows: a plain key");
        let lit = clear_all_look(1.0);
        assert_eq!((lit.fill, lit.hover, lit.edge), (TALLY, TALLY, CLEAR_ALL_EDGE), "something shows: the orange");
        // Part way through its fade neither is at an end, and they go together.
        let part = clear_all_look(0.5);
        assert!(part.fill != BUTTON && part.fill != TALLY && part.edge != KEY_EDGE && part.edge != CLEAR_ALL_EDGE);
    }

    /// The six layer keys and Clear All clear by the pointer's click alone: Return or Space on one
    /// while it has the keyboard (Tab gives it that) asks for nothing, since during a service those
    /// go on to the next slide. Their own keys (Settings › Keys) are read before the column draws.
    #[test]
    fn the_layer_keys_and_clear_all_clear_by_a_click_never_by_return_or_space_on_a_focused_key() {
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        let ctx = egui::Context::default();
        let mut state = HomeState::default();
        let column =
            |state: &mut HomeState, events: Vec<Event>, time: f64| right_column_frame(&ctx, &show, state, events, time);
        for (place, layer) in [
            (0usize, Layer::Media),
            (1, Layer::Slides),
            (2, Layer::Announcements),
            (3, Layer::Props),
            (4, Layer::Messages),
            (5, Layer::Audio),
        ] {
            pressed_only_by_the_pointer(
                &ctx,
                &mut state,
                egui::Id::unique(("layer key", place)),
                column,
                |_, asked| asked.is_empty(),
                |_, asked| asked == [Command::Clear(layer)],
            );
        }
        pressed_only_by_the_pointer(
            &ctx,
            &mut state,
            egui::Id::unique("clear all"),
            column,
            |_, asked| asked.is_empty(),
            |_, asked| asked == [Command::ClearAll],
        );
    }

    /// The Audience and Stage keys of the top bar switch the screens by the pointer's click alone:
    /// Return or Space on one while it has the keyboard blanks nothing. (Their own keys,
    /// Shift-Command-1 and -2, are read by `keys::frame` before the bar draws.)
    #[test]
    fn the_audience_and_stage_keys_switch_by_a_click_never_by_return_or_space_on_a_focused_key() {
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        let ctx = egui::Context::default();
        let mut state = HomeState::default();
        let bar =
            |state: &mut HomeState, events: Vec<Event>, time: f64| toolbar_frame(&ctx, &show, state, events, time);
        pressed_only_by_the_pointer(
            &ctx,
            &mut state,
            egui::Id::unique(("screens key", "Stage")),
            bar,
            |state, asked| state.stage_on && asked.is_empty(),
            |state, _| !state.stage_on,
        );
        pressed_only_by_the_pointer(
            &ctx,
            &mut state,
            egui::Id::unique(("screens key", "Audience")),
            bar,
            |_, asked| asked.is_empty(),
            |_, asked| asked == [Command::SetOutputEnabled(false)],
        );
    }

    /// Play on Announcements Layer, and Stop Announcements once they play, are pressed by the
    /// pointer's click alone: Return or Space on the key while it has the keyboard asks for
    /// nothing. Drawn as the first thing in its window, the key is the toolkit's next id.
    #[test]
    fn the_announcements_start_and_stop_by_a_click_never_by_return_or_space_on_the_focused_key() {
        use crate::announcements::Announce;
        let ctx = egui::Context::default();
        let mut state = HomeState::default();
        let drawn = std::cell::Cell::new(None);
        let menu = |state: &mut HomeState, events: Vec<Event>, time: f64| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
                time: Some(time),
                events,
                ..RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| {
                drawn.set(Some(ui.next_auto_id()));
                announce_button(ui, state, Announce::Song(0), "It goes round until it is cleared", None);
            });
            output.drop_without_applying_deltas();
            Vec::new()
        };
        menu(&mut state, vec![], 0.1);
        let id = drawn.get().expect("drawn once");
        pressed_only_by_the_pointer(
            &ctx,
            &mut state,
            id,
            menu,
            |state, _| state.announcement_request.is_none(),
            |state, _| state.announcement_request == Some(Some(Announce::Song(0))),
        );
        // Once they play, the same key reads Stop Announcements and is just as pointer-only.
        state.announcement_request = None;
        state.announcement_live = Some((Announce::Song(0), "Welcome".to_owned()));
        pressed_only_by_the_pointer(
            &ctx,
            &mut state,
            id,
            menu,
            |state, _| state.announcement_request.is_none(),
            |state, _| state.announcement_request == Some(None),
        );
    }

    #[test]
    fn live_video_keys_ignore_enter_and_space_when_focused() {
        use crate::home::VideoRequest;
        let ctx = egui::Context::default();
        let mut video = announced_video("Walk-in");
        video.position = 5.0;
        video.duration = Some(100.0);
        let row = Rect::from_min_size(pos2(20.0, 20.0), vec2(316.0, 30.0));
        let scope = std::cell::Cell::new(None);
        let fold_scope = std::cell::Cell::new(None);
        let frame = |asked: &mut Vec<VideoRequest>, events: Vec<Event>, time: f64| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
                time: Some(time),
                events,
                ..RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| {
                scope.set(Some(ui.scope_id()));
                asked.extend(video_row(ui, &video, row));
                let panel = Rect::from_min_size(pos2(20.0, 50.0), vec2(316.0, VIDEO_FOLD_HEIGHT));
                asked.extend(video_controls(ui, &video, 100, panel, VideoBoxForm::Design));
                fold_scope.set(Some(ui.scope_id().with("video fold")));
            });
            output.drop_without_applying_deltas();
            Vec::new()
        };
        frame(&mut Vec::new(), vec![], 0.1);
        let scope_id = scope.get().expect("the video keys were drawn");
        let fold_id = fold_scope.get().expect("the fold was drawn");
        for (id, request) in [
            (scope_id.with("video play"), VideoRequest::TogglePause),
            (fold_id.with("START"), VideoRequest::Restart),
            (fold_id.with("+10 S"), VideoRequest::Seek(15.0)),
            (fold_id.with("STOP"), VideoRequest::EndAction(sp_model::VideoEnd::Stop)),
            (scope_id.with("video sound"), VideoRequest::Muted(!video.muted)),
        ] {
            pressed_only_by_the_pointer(
                &ctx,
                &mut Vec::new(),
                id,
                frame,
                |asked, _| asked.is_empty(),
                |asked, _| asked.as_slice() == [request],
            );
        }
        // The groove goes where it is pressed at once, and there when let go.
        pressed_only_by_the_pointer(
            &ctx,
            &mut Vec::new(),
            scope_id.with("video bar"),
            frame,
            |asked, _| asked.is_empty(),
            |asked, _| {
                matches!(asked[..], [VideoRequest::Scrub(on), VideoRequest::Seek(at)]
                    if (on - 50.0).abs() < 0.05 && (at - 50.0).abs() < 0.05)
            },
        );
    }

    #[test]
    fn a_media_strip_tile_ignores_enter_and_space_when_focused() {
        let (show, mut state) = strip_with_a_playlist(&["b.png"]);
        let ctx = egui::Context::default();
        let frame = |state: &mut HomeState, events: Vec<Event>, time: f64| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                time: Some(time),
                events,
                ..RawInput::default()
            };
            let mut commands = Vec::new();
            let output = ctx.run_ui(raw, |ui| media_strip(ui, &show, state, &mut |_| None, &mut commands));
            output.drop_without_applying_deltas();
            commands
        };
        pressed_only_by_the_pointer(
            &ctx,
            &mut state,
            media_tile_id(show.media()[1].id),
            frame,
            |state, asked| asked.is_empty() && state.picked_media.is_empty(),
            |_, asked| asked == [Command::ShowMedia(1)],
        );
    }

    /// The row under the preview holds the wall test picture's line while it is up.
    #[test]
    fn the_wall_test_picture_has_its_row() {
        use crate::wall_test::WallTest;
        let show = Show::new(Vec::new());
        let mut state = HomeState::default();
        assert!(row_holds(&show, &state) == RowHolds::Nothing);
        for test in [WallTest::All, WallTest::One(sp_model::Uuid::new_v4())] {
            state.wall_test = Some(test);
            assert!(row_holds(&show, &state) == RowHolds::WallTest, "{test:?}");
        }
    }

    /// The keys that take Identify and the test pattern off the screens, under the preview, are
    /// pressed by the pointer's click alone.
    #[test]
    fn identify_and_the_test_pattern_are_taken_off_by_a_click_never_by_return_or_space_on_the_focused_key() {
        use crate::props::TestPattern;
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        let ctx = egui::Context::default();
        let mut state = HomeState { test_pattern: Some(TestPattern::ColorBars), ..HomeState::default() };
        let column =
            |state: &mut HomeState, events: Vec<Event>, time: f64| right_column_frame(&ctx, &show, state, events, time);
        pressed_only_by_the_pointer(
            &ctx,
            &mut state,
            egui::Id::unique(("playing line", t("right.playing.pattern", "Test pattern:"))),
            column,
            |state, asked| state.test_pattern.is_some() && asked.is_empty(),
            |state, _| state.test_pattern.is_none(),
        );
        state.identify = true;
        pressed_only_by_the_pointer(
            &ctx,
            &mut state,
            egui::Id::unique(("playing line", t("right.playing.identify", "Identifying the screens:"))),
            column,
            |state, asked| state.identify && asked.is_empty(),
            |state, _| !state.identify,
        );
    }

    /// With an NDI item on the Media layer, the row under the preview has its Sound key, and the
    /// test pattern's line beside it while that is on: each works, and neither covers the other.
    #[test]
    fn the_test_pattern_line_shows_beside_an_ndi_items_sound_key() {
        use crate::props::TestPattern;
        let mut show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        let ndi = sp_model::NdiMedia { source: Some("PC (Camera)".into()), muted: false };
        let item = sp_model::MediaItem::ndi(sp_model::Uuid::new_v4(), "Camera".into(), ndi);
        let id = item.id;
        let at = show.add_media(item);
        show.apply(Command::ShowMedia(at));
        let ctx = egui::Context::default();
        let mut state = HomeState { test_pattern: Some(TestPattern::Grid), ..HomeState::default() };
        let column =
            |state: &mut HomeState, events: Vec<Event>, time: f64| right_column_frame(&ctx, &show, state, events, time);
        let line = egui::Id::unique(("playing line", t("right.playing.pattern", "Test pattern:")));
        column(&mut state, vec![], 0.1);
        let off = ctx.read_response(line).expect("the test pattern's line is drawn").rect;
        // The Sound key, 26 points round, is the row's last 26 points, 8 after the line's key.
        let sound = Rect::from_center_size(pos2(off.max.x + 8.0 + 13.0, off.center().y), vec2(26.0, 26.0));
        assert!(!off.intersects(sound.shrink(0.5)), "{off:?} covers {sound:?}");
        let click = |at: egui::Pos2| {
            let press = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]]
        };
        let mut time = 0.2;
        for events in click(sound.center()) {
            time += 0.1;
            column(&mut state, events, time);
        }
        assert!(
            matches!(state.media_request, Some(crate::home::MediaRequest::NdiMute(muted, true)) if muted == id),
            "the Sound key mutes the item: {:?}",
            state.media_request
        );
        assert!(state.test_pattern.is_some(), "and leaves the test pattern on");
        for events in click(off.center()) {
            time += 0.1;
            column(&mut state, events, time);
        }
        assert!(state.test_pattern.is_none(), "Off takes the test pattern off");
    }
}
