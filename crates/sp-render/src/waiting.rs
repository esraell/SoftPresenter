//! The waiting screen of a copy that runs its screens only (SoftPresenter Room): what a room's
//! TV shows while nothing is on it. The room's name, a lamp with one word for its state, a code
//! a phone scans to run the screen with the address under it (or the figures to type at the
//! main computer, or why no phone can join), and the mark.
//!
//! It is a scene like any slide's, so every painter draws it: filled rectangles with rounded
//! corners, circles, text laid out by the slides' own text layout ([`crate::scene::lay_out`],
//! drawn by [`crate::scene::draw_text_box`]), and the code's modules. Unlike a slide it is laid
//! out for the screen's own size, not for a 16:9 slide fitted inside it.
//!
//! Every word is in the slides' own face (SoftPresenter Sans), regular or bold: the same letters
//! on every computer, and no font is looked for.
//!
//! # The grid
//!
//! Every number is a fraction of the screen's height (the unit). A screen at least 1.6 times as
//! wide as it is tall takes the wide numbers, a narrower one the 4:3 numbers; a screen narrower
//! than 4:3 (a 5:4 one, one standing on its side) is laid out as a 4:3 one as wide as it is,
//! in the middle of its height, on the background.
//!
//! - On the background are two shapes with rounded corners, side by side: a dark panel for the
//!   room and a light card for the code. With no code to show there is the panel alone, across
//!   the screen.
//! - The code's box is centred in the card. The code's modules are whole pixels, so the code is
//!   a little smaller than its box and is centred in it (to the pixel). The code's own edges
//!   are the grid's lines: the top line (the lamp's word and the caption hang from it by their
//!   capitals) and the bottom line (the small lines on the panel stand on it, and the room's
//!   name right over them).
//! - Under the code, centred on it: what to do, its capitals' tops a set way under the code's
//!   last row, and the address right under those words, however many lines they take.
//! - The mark is centred on the foot line.
//!
//! Text is made smaller in steps of a thousandth of the unit, from its size to its floor, until
//! it fits its box on no more lines than it may take; it wraps inside its box. A letter's own
//! ink is not put on the edge: the text layout gives no glyph's bounds, so a heavy capital
//! stands its side bearing to the right of its edge.
//!
//! # The corner card
//!
//! While a phone may join over what the screens show (the room phone has been away long
//! enough, [`WaitingWords::corner`]), a screen showing something has the Ready screen's code
//! small in its bottom right corner, over everything ([`Waiting::corner_scene`]): a light card
//! with a dark rim, the code at the card's full height with four clear modules around it, and
//! beside it one short line hanging from the code's top edge and the room's code standing on
//! its bottom edge. It is a fifth of the unit tall, and made of filled shapes and text alone, so
//! the processor's painter draws it as it draws the rest.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use parley::{Layout, PositionedLayoutItem};
use sp_model::{Align, BoxStyle, Rgba, Scaling, SlideRect, VAlign};
use vello::Scene;
use vello::kurbo::{Affine, BezPath, Circle, Rect, RoundedRect, RoundedRectRadii};
use vello::peniko::{Color, Fill};

use crate::Fonts;
use crate::scene::{Ink, draw_text_box, lay_out, lay_out_within};

const BACKGROUND: Rgba = Rgba::rgb(0x0C, 0x0C, 0x0C);
const PANEL: Rgba = Rgba::rgb(0x19, 0x19, 0x19);
const CARD: Rgba = Rgba::rgb(0xF3, 0xF3, 0xEF);
const INK: Rgba = Rgba::rgb(0xF3, 0xF3, 0xEF);
const DIM: Rgba = Rgba::rgb(0xB9, 0xB9, 0xB2);
const FAINT: Rgba = Rgba::rgb(0x8F, 0x8F, 0x88);
const DARK: Rgba = Rgba::rgb(0x11, 0x11, 0x11);
const MID: Rgba = Rgba::rgb(0x55, 0x55, 0x4F);
const SIGNAL: Rgba = Rgba::rgb(0xFF, 0x4A, 0x1A);
const GREEN: Rgba = Rgba::rgb(0x2F, 0xD3, 0x6B);
const AMBER: Rgba = Rgba::rgb(0xFF, 0xC4, 0x00);
const GREY: Rgba = Rgba::rgb(0x50, 0x50, 0x50);

/// The words beside the mark: the product's name, the same in every language.
const MARK_WORDS: &str = "SoftPresenter Room";

/// The modules of the code the Ready screen shows when none has been shown yet (a version 3
/// code's), for the grid of the screens without a code.
pub const WAITING_MODULES: usize = 29;

/// How much of a module the code's four outer corners are rounded by. Not more: a code rounded
/// by a whole module was read less surely.
const CODE_CORNER: f64 = 0.75;

/// A square code of dark and light modules (a QR code's), row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingCode {
    modules: usize,
    dark: Vec<bool>,
}

impl WaitingCode {
    /// A code `modules` across and down, `dark` saying row by row which are dark. `None` unless
    /// it is a QR code's size (21 to 177) and every module is said.
    pub fn new(modules: usize, dark: Vec<bool>) -> Option<WaitingCode> {
        ((21..=177).contains(&modules) && dark.len() == modules * modules).then_some(WaitingCode { modules, dark })
    }

    /// How many modules it is across.
    pub fn modules(&self) -> usize {
        self.modules
    }

    /// Whether the module in column `x` of row `y` is dark.
    pub fn dark(&self, x: usize, y: usize) -> bool {
        x < self.modules && self.dark.get(y * self.modules + x).copied().unwrap_or(false)
    }
}

/// Which of its screens the waiting screen is, with its words in the language they are shown in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaitingState {
    /// A phone can join: the code to scan, what to do under it, the address the code holds (to
    /// type on a laptop), the line about the network and, while a phone's browser warns about
    /// the page, the line about that.
    Ready { code: WaitingCode, what_to_do: String, address: String, wifi: String, warning: Option<String> },
    /// The room is being attached to a main computer: the figures to type there (as they are
    /// shown, "482 917"), their caption, the line that says what to do and how long they work.
    Attaching { line: String, caption: String, figures: String, expiry: String },
    /// No phone can join (phone control is off, or there is no network): a headline and a line.
    Notice { headline: String, line: String },
}

/// Everything the waiting screen says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingWords {
    /// The room's name.
    pub name: String,
    /// The one word beside the lamp ("Ready"), drawn in capitals.
    pub lamp: String,
    pub state: WaitingState,
    /// How many modules across the code last shown was ([`WAITING_MODULES`] if none was): a
    /// screen without a code keeps that code's lines, so nothing moves when the code gives way.
    pub last_modules: usize,
    /// While a phone may join over what the screens show: the words of the small card a screen
    /// showing something has in its corner, with the Ready screen's code. `None`: a screen
    /// showing something shows nothing of the room. (Boxed: most screens have none.)
    pub corner: Option<Box<WaitingCorner>>,
}

/// What the corner card says beside the code ([`WaitingWords::corner`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingCorner {
    /// One short line ("Scan to run the screens").
    pub line: String,
    /// The room's code as it is typed ("K7M2-Q9XW"), or nothing.
    pub code: String,
}

/// How a screen shows the waiting screen ([`crate::Layers::waiting`]).
#[derive(Clone, Copy)]
pub enum WaitingShown<'a> {
    /// All of it, under everything: on a screen with nothing on it.
    Whole(&'a Waiting),
    /// Its corner card alone, over everything: on a screen showing something, while a phone may
    /// join over it ([`Waiting::has_corner`]).
    Corner(&'a Waiting),
}

impl<'a> WaitingShown<'a> {
    /// The waiting screen shown, either way.
    pub fn waiting(self) -> &'a Waiting {
        match self {
            WaitingShown::Whole(waiting) | WaitingShown::Corner(waiting) => waiting,
        }
    }

    /// The waiting screen, when it is shown whole.
    pub fn whole(self) -> Option<&'a Waiting> {
        match self {
            WaitingShown::Whole(waiting) => Some(waiting),
            WaitingShown::Corner(_) => None,
        }
    }
}

impl WaitingWords {
    /// The modules of the code the grid is drawn for: the code's own, or the last shown.
    fn grid_modules(&self) -> usize {
        match &self.state {
            WaitingState::Ready { code, .. } => code.modules(),
            _ => self.last_modules.clamp(21, 177),
        }
    }
}

/// The waiting screen, ready to be drawn at any size: its words, and the scenes made of them so
/// far (one for each size asked for), so a screen drawn again lays nothing out again.
pub struct Waiting {
    id: u64,
    words: WaitingWords,
    made: Mutex<Vec<((u32, u32), Scene)>>,
    /// The corner card's scenes, the same way.
    corners: Mutex<Vec<((u32, u32), Scene)>>,
}

/// The scene kept in `made` for a size, or one `make` draws, then kept: a screen has few sizes
/// (its window's, the preview's); a window dragged through many keeps only the last few.
fn kept_scene(made: &Mutex<Vec<((u32, u32), Scene)>>, w: u32, h: u32, make: impl FnOnce(&mut Scene)) -> Scene {
    let mut made = made.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, scene)) = made.iter().find(|(size, _)| *size == (w, h)) {
        return scene.clone();
    }
    let mut scene = Scene::new();
    make(&mut scene);
    if made.len() >= 6 {
        made.remove(0);
    }
    made.push(((w, h), scene.clone()));
    scene
}

impl Waiting {
    pub fn new(words: WaitingWords) -> Waiting {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Waiting {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            words,
            made: Mutex::new(Vec::new()),
            corners: Mutex::new(Vec::new()),
        }
    }

    /// Whether a screen showing something has the corner card: while a phone may join over it
    /// ([`WaitingWords::corner`]), and only with a code to scan.
    pub fn has_corner(&self) -> bool {
        self.words.corner.is_some() && matches!(self.words.state, WaitingState::Ready { .. })
    }

    /// The corner card as a scene for a target `w` by `h` pixels: the card alone, in the
    /// bottom right corner, with nothing drawn anywhere else, to lie over what the screen
    /// shows. Empty without a corner card ([`Waiting::has_corner`]).
    pub fn corner_scene(&self, w: u32, h: u32) -> Scene {
        // Only the program's own fonts, as the whole screen.
        kept_scene(&self.corners, w, h, |scene| {
            compose_corner(&self.words, w, h, &mut Fonts::bundled_only(), Some(scene));
        })
    }

    /// Where the corner card lies on a target `w` by `h` pixels, its rim with it (left, top,
    /// right, bottom): [`Waiting::corner_scene`] draws nothing outside it. Worked out by what
    /// lays the card out, with no text laid out. `None` without a corner card.
    pub fn corner_place(&self, w: u32, h: u32) -> Option<[f64; 4]> {
        let WaitingState::Ready { code, .. } = &self.words.state else { return None };
        self.has_corner().then(|| corner_card(code.modules(), w, h).outer())
    }

    /// A number no other waiting screen of this run has: two pictures with the same one show
    /// the same waiting screen.
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn words(&self) -> &WaitingWords {
        &self.words
    }

    /// The screen as a scene for a target `w` by `h` pixels, covering all of it.
    pub fn scene(&self, w: u32, h: u32) -> Scene {
        // Only the program's own fonts: the same letters on every computer, and no font is
        // looked for.
        kept_scene(&self.made, w, h, |scene| {
            compose(&self.words, w, h, &mut Fonts::bundled_only(), Some(scene));
        })
    }
}

/// Where the waiting screen's lines are for a screen of a size, in pixels from its top left
/// corner (see the module's notes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaitingGrid {
    /// Whether the wide (16:9) numbers are used, or the 4:3 ones.
    pub wide: bool,
    /// The height everything is a fraction of, in pixels: the screen's, or three quarters of
    /// its width on a screen narrower than 4:3.
    pub unit: f64,
    /// How far down the laid-out area starts: 0, unless the screen is narrower than 4:3.
    pub down: f64,
    /// The panel and the card (left, top, right, bottom), side by side.
    pub panel: [f64; 4],
    pub card: [f64; 4],
    /// The panel alone, across the screen, on a screen with no card.
    pub panel_alone: [f64; 4],
    /// Where the panel's text starts, and how wide it may be beside the card and alone.
    pub text_left: f64,
    pub text_width: f64,
    pub text_width_alone: f64,
    /// The code's box: its left and top edges and its size.
    pub box_left: f64,
    pub box_top: f64,
    pub box_size: f64,
    /// How many modules the code is across, and one module's size.
    pub modules: usize,
    pub module: f64,
    /// The code itself, whole modules centred in its box: its left and top edges and its size.
    /// Its top is the top line, its bottom the bottom line.
    pub code_left: f64,
    pub code_top: f64,
    pub code_size: f64,
    /// The foot line: the middle of the mark.
    pub foot: f64,
}

impl WaitingGrid {
    /// A fraction of the unit as whole pixels.
    fn px(&self, part: f64) -> f64 {
        (part * self.unit).round()
    }

    /// The same, as far down the screen as it lies.
    fn y(&self, part: f64) -> f64 {
        self.down + self.px(part)
    }

    /// The bottom line: the code's bottom edge.
    pub fn bottom_line(&self) -> f64 {
        self.code_top + self.code_size
    }
}

/// The two shapes' top edge and their gap, the radius of their corners, and how far under the
/// code's last row the capitals of the words under it start: fractions of the unit.
const SHAPES_TOP: f64 = 0.07;
const SHAPES_GAP: f64 = 0.02;
const SHAPES_CORNER: f64 = 0.035;
const UNDER_CODE: f64 = 0.028;

/// The numbers that differ between the wide layout and the 4:3 one: the panel's padding, the
/// code's box, the top line and the foot line.
fn numbers(wide: bool) -> (f64, f64, f64, f64) {
    if wide { (0.06, 0.54, 0.166, 0.815) } else { (0.045, 0.47, 0.15, 0.77) }
}

/// The grid for a screen `w` by `h` pixels and a code `modules` across.
pub fn waiting_grid(w: u32, h: u32, modules: usize) -> WaitingGrid {
    let (w, h) = (f64::from(w.max(1)), f64::from(h.max(1)));
    let wide = w / h >= 1.6;
    // Narrower than 4:3: a 4:3 screen as wide as this one, in the middle of its height.
    let unit = if w * 3.0 >= h * 4.0 { h } else { w * 3.0 / 4.0 };
    let down = ((h - unit) / 2.0).round();
    let across = w / unit;
    let px = |part: f64| (part * unit).round();
    let (pad, size, top, foot) = numbers(wide);
    let margin = 0.05 * across;
    let shape = (across - 2.0 * margin - SHAPES_GAP) / 2.0;
    let card = margin + shape + SHAPES_GAP;
    let (shapes_top, shapes_bottom) = (down + px(SHAPES_TOP), down + px(1.0 - SHAPES_TOP));
    let box_size = px(size);
    let modules = modules.clamp(21, 177);
    let module = (box_size / modules as f64).floor().max(1.0);
    let code_size = module * modules as f64;
    let inset = ((box_size - code_size) / 2.0).floor();
    let (box_left, box_top) = (px(card + (shape - size) / 2.0), down + px(top));
    WaitingGrid {
        wide,
        unit,
        down,
        panel: [px(margin), shapes_top, px(margin + shape), shapes_bottom],
        card: [px(card), shapes_top, px(card + shape), shapes_bottom],
        panel_alone: [px(margin), shapes_top, px(across - margin), shapes_bottom],
        text_left: px(margin + pad),
        text_width: px(shape - 2.0 * pad),
        text_width_alone: px(across - 2.0 * margin - 2.0 * pad),
        box_left,
        box_top,
        box_size,
        modules,
        module,
        code_left: box_left + inset,
        code_top: box_top + inset,
        code_size,
        foot: down + px(foot),
    }
}

/// A text of the waiting screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitingPart {
    Name,
    Lamp,
    Mark,
    WhatToDo,
    Address,
    Wifi,
    Warning,
    Caption,
    Figures,
    Expiry,
    Line,
    Headline,
    /// The corner card's line, and its room's code.
    CornerLine,
    CornerCode,
}

/// A text as it was laid out, in pixels: the size it came to (a fraction of the unit), how many
/// lines it took, whether it fits its box at that size, the room its lines take (their own
/// height, the space between lines with them), where its first line's capitals' tops and its
/// last line's baseline lie, and how tall its capitals are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaitingText {
    pub part: WaitingPart,
    pub size: f64,
    pub lines: usize,
    pub fits: bool,
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub capitals_top: f64,
    pub capitals: f64,
    pub last_baseline: f64,
}

/// The waiting screen laid out for a size: its grid, its texts, and the rectangles (left, top,
/// right, bottom) of the panel, the card and the code, where it has them, the lamp and the
/// mark's slab.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitingLaid {
    pub grid: WaitingGrid,
    pub texts: Vec<WaitingText>,
    pub panel: [f64; 4],
    pub card: Option<[f64; 4]>,
    pub code: Option<[f64; 4]>,
    pub lamp: [f64; 4],
    pub slab: [f64; 4],
}

/// Lays the waiting screen out for a target `w` by `h` pixels, drawing nothing: where
/// [`Waiting::scene`] draws everything.
pub fn waiting_laid(words: &WaitingWords, w: u32, h: u32) -> WaitingLaid {
    compose(words, w, h, &mut Fonts::bundled_only(), None)
}

/// How a text stands in its box, top to bottom.
#[derive(Clone, Copy)]
enum Stand {
    /// Its lines' top on the box's top.
    Top,
    /// Its lines' bottom on the box's bottom.
    Bottom,
    /// In the middle of the box.
    Middle,
    /// Its first line's capitals' tops on this line.
    CapitalsOn(f64),
    /// Its last line's baseline on this line.
    BaselineOn(f64),
}

/// A text to lay out: its box in pixels, its size and floor as fractions of the unit, its
/// letter spacing as a part of its size.
struct Words<'a> {
    part: WaitingPart,
    text: &'a str,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    size: f64,
    floor: f64,
    bold: bool,
    spacing: f32,
    capitals: bool,
    centred: bool,
    colour: Rgba,
    lines: usize,
    line_height: f32,
    stand: Stand,
}

fn colour(c: Rgba) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

/// The look of a text of the waiting screen: the slides' own face, regular or bold, from the top of its
/// box, at the size given and no other, with nothing a slide's box may add.
fn look(words: &Words, size: f32) -> BoxStyle {
    BoxStyle {
        role: sp_model::Role("room".to_owned()),
        name: None,
        rect: SlideRect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 },
        font_family: sp_model::DEFAULT_FONT_FAMILY.to_owned(),
        weight: if words.bold { 700 } else { 400 },
        italic: false,
        size,
        min_size: size,
        fill: words.colour,
        background: None,
        background_gradient: None,
        align: if words.centred { Align::Center } else { Align::Left },
        outline_width: 0.0,
        outline_color: Rgba::BLACK,
        shadow: false,
        shadow_look: sp_model::Shadow::default(),
        valign: VAlign::Top,
        caps: sp_model::Caps::None,
        underline: false,
        strike: false,
        scaling: Scaling::None,
        line_transform: sp_model::LineTransform::None,
        line_height: words.line_height,
        letter_spacing: words.spacing * size,
        margins: [0.0; 4],
        line_fill: sp_model::LineFill::default(),
        list: sp_model::ListStyle::None,
        scroll: sp_model::Scroll::None,
        paragraph_spacing: 0.0,
        baseline: 0.0,
        gradient: sp_model::Gradient::default(),
        columns: None,
    }
}

/// How far a size goes down at each try, as a fraction of the unit.
const STEP: f64 = 0.001;

/// Lays a text out at its size, or at the largest size down to its floor at which it fits its
/// box on no more lines than it may take: the layout, the size (a fraction of the unit) and
/// whether it fits. A text of one line is never wrapped.
fn fitted(fonts: &mut Fonts, words: &Words, text: &str, unit: f64) -> (Layout<Ink>, f64, bool) {
    let mut size = words.size.max(words.floor);
    loop {
        let letters = (size * unit) as f32;
        let style = look(words, letters);
        let layout = if words.lines <= 1 {
            lay_out_within(fonts, text, &[], &style, letters, None)
        } else {
            lay_out(fonts, text, &[], &style, letters, words.width as f32)
        };
        let fits = layout.len() <= words.lines.max(1)
            && f64::from(layout.height()) <= words.height + 1.0
            && f64::from(layout.width()) <= words.width + 1.0;
        if fits || size <= words.floor + 1e-9 {
            return (layout, size, fits);
        }
        size = (size - STEP).max(words.floor);
    }
}

/// How far above its baseline a line's capitals reach: the font's own figure, at the size the
/// line's first letters are drawn.
fn capitals(layout: &Layout<Ink>, letters: f32) -> f64 {
    let from_font = layout.lines().next().and_then(|line| {
        line.items().find_map(|item| match item {
            PositionedLayoutItem::GlyphRun(run) => run.run().font_metrics().cap_height,
            _ => None,
        })
    });
    f64::from(from_font.unwrap_or(letters * 0.7))
}

/// Lays one text out and, with a scene, draws it. `None` for no words.
fn place(scene: Option<&mut Scene>, fonts: &mut Fonts, words: &Words, unit: f64) -> Option<WaitingText> {
    if words.text.trim().is_empty() {
        return None;
    }
    let upper;
    let text = if words.capitals {
        upper = words.text.to_uppercase();
        upper.as_str()
    } else {
        words.text
    };
    let (layout, size, fits) = fitted(fonts, words, text, unit);
    let letters = (size * unit) as f32;
    let (first, last) = (layout.lines().next()?.metrics().to_owned(), layout.lines().last()?.metrics().to_owned());
    let block = f64::from(layout.height());
    let capitals = capitals(&layout, letters);
    let top = match words.stand {
        Stand::Top => words.top,
        Stand::Bottom => words.top + words.height - block,
        Stand::Middle => words.top + (words.height - block) / 2.0,
        Stand::CapitalsOn(line) => line - (f64::from(first.baseline) - capitals),
        Stand::BaselineOn(line) => line - f64::from(last.baseline),
    };
    // Each line's own width (not the space a wrapped line ends with), from the box's left edge
    // or about its middle.
    let (mut from, mut to) = (f64::MAX, f64::MIN);
    for line in layout.lines() {
        let metrics = line.metrics();
        let width = f64::from(metrics.advance - metrics.hanging_advance);
        let start = if words.centred { (words.width - width) / 2.0 } else { 0.0 };
        from = from.min(start);
        to = to.max(start + width);
    }
    let laid = WaitingText {
        part: words.part,
        size,
        lines: layout.len(),
        fits,
        left: words.left + from,
        top: top + f64::from(first.block_min_coord),
        right: words.left + to,
        bottom: top + f64::from(last.block_max_coord),
        capitals_top: top + f64::from(first.baseline) - capitals,
        capitals,
        last_baseline: top + f64::from(last.baseline),
    };
    if let Some(scene) = scene {
        // Drawn as a slide's box is, at the size it came to: the box as wide as the text was
        // wrapped at (one line: a little wider than the line, on both sides alike, so it is
        // never wrapped here either).
        let spare = if words.lines <= 1 { (f64::from(layout.width()) - words.width).max(0.0) / 2.0 + 1.0 } else { 0.0 };
        let rect = SlideRect {
            x: (words.left - if words.centred { spare } else { 0.0 }) as f32,
            y: top as f32,
            w: (words.width + 2.0 * spare) as f32,
            h: block.max(1.0) as f32,
        };
        let style = look(words, letters);
        draw_text_box(scene, fonts, Affine::IDENTITY, (text, &[], &[]), &style, rect, 0.0, None);
    }
    Some(laid)
}

/// Whether a module is one of the code's four outer corners, and which (left, top).
fn corner_of(code: &WaitingCode, column: usize, row: usize) -> Option<(bool, bool)> {
    let last = code.modules() - 1;
    ((column == 0 || column == last) && (row == 0 || row == last)).then_some((column == 0, row == 0))
}

/// Where a code is drawn: its left and top edges, and one module's size, in whole pixels.
#[derive(Clone, Copy)]
struct CodeAt {
    left: f64,
    top: f64,
    module: f64,
}

/// Draws a code's dark modules in black: every screen's code, the whole screen's and the corner
/// card's, is drawn here.
fn draw_code(scene: &mut Scene, code: &WaitingCode, at: CodeAt) {
    let path = modules_path(code, at);
    scene.fill(Fill::NonZero, Affine::IDENTITY, Color::BLACK, None, &path);
    for corner in corner_modules(code, at) {
        scene.fill(Fill::NonZero, Affine::IDENTITY, Color::BLACK, None, &corner);
    }
}

/// The code's dark modules as one outline: each row's runs of dark modules, a rectangle each,
/// on whole pixels. The four corner modules are left out: they are drawn rounded.
fn modules_path(code: &WaitingCode, at: CodeAt) -> BezPath {
    let mut path = BezPath::new();
    let m = at.module;
    let square = |column: usize, row: usize| code.dark(column, row) && corner_of(code, column, row).is_none();
    for row in 0..code.modules() {
        let y = at.top + row as f64 * m;
        let mut column = 0;
        while column < code.modules() {
            if !square(column, row) {
                column += 1;
                continue;
            }
            let start = column;
            while column < code.modules() && square(column, row) {
                column += 1;
            }
            let (x0, x1) = (at.left + start as f64 * m, at.left + column as f64 * m);
            path.move_to((x0, y));
            path.line_to((x1, y));
            path.line_to((x1, y + m));
            path.line_to((x0, y + m));
            path.close_path();
        }
    }
    path
}

/// The code's dark corner modules, each with its outer corner rounded: the modules stay square
/// and whole, and only the finished code's four corners are rounded ([`CODE_CORNER`]).
fn corner_modules(code: &WaitingCode, at: CodeAt) -> Vec<RoundedRect> {
    let (m, last) = (at.module, code.modules() - 1);
    let radius = CODE_CORNER * m;
    let mut corners = Vec::new();
    for (column, row) in [(0, 0), (last, 0), (last, last), (0, last)] {
        let Some((left, top)) = corner_of(code, column, row).filter(|_| code.dark(column, row)) else { continue };
        let (x, y) = (at.left + column as f64 * m, at.top + row as f64 * m);
        let at = |is: bool| if is { radius } else { 0.0 };
        let radii = RoundedRectRadii::new(at(left && top), at(!left && top), at(!left && !top), at(left && !top));
        corners.push(RoundedRect::new(x, y, x + m, y + m, radii));
    }
    corners
}

/// Lays the whole screen out and, with a scene, draws it.
fn compose(words: &WaitingWords, w: u32, h: u32, fonts: &mut Fonts, mut scene: Option<&mut Scene>) -> WaitingLaid {
    let grid = waiting_grid(w, h, words.grid_modules());
    let (wide, px) = (grid.wide, |part: f64| grid.px(part));
    let two = !matches!(words.state, WaitingState::Notice { .. });
    let panel = if two { grid.panel } else { grid.panel_alone };
    let card = two.then_some(grid.card);
    let text_width = if two { grid.text_width } else { grid.text_width_alone };
    if let Some(scene) = scene.as_deref_mut() {
        let whole = Rect::new(0.0, 0.0, f64::from(w), f64::from(h));
        scene.fill(Fill::NonZero, Affine::IDENTITY, colour(BACKGROUND), None, &whole);
        let corner = px(SHAPES_CORNER);
        for ([x0, y0, x1, y1], fill) in
            [(Some(panel), PANEL), (card, CARD)].into_iter().filter_map(|(at, fill)| Some((at?, fill)))
        {
            let shape = RoundedRect::new(x0, y0, x1, y1, corner);
            scene.fill(Fill::NonZero, Affine::IDENTITY, colour(fill), None, &shape);
        }
    }
    let mut texts: Vec<WaitingText> = Vec::new();
    let mut put = |scene: Option<&mut Scene>, spec: Words| -> Option<WaitingText> {
        let laid = place(scene, fonts, &spec, grid.unit);
        texts.extend(laid);
        laid
    };
    // The top line as a fraction of the unit, and the bottom line, the code's box's edges.
    let (_, size, top, _) = numbers(wide);
    let bottom = top + size;
    // How far above its box's bottom edge the code's own bottom edge is: what stands on the
    // bottom line stands that much higher than its box says.
    let lift = grid.y(bottom) - grid.bottom_line();
    // A text on the panel, left-aligned in the sans.
    let on_panel = |part, text, y: f64, height: f64, stand| Words {
        part,
        text,
        left: grid.text_left,
        top: grid.y(y),
        width: text_width,
        height: px(height),
        size: 0.036,
        floor: 0.026,
        bold: false,
        spacing: 0.0,
        capitals: false,
        centred: false,
        colour: INK,
        lines: 1,
        line_height: 1.3,
        stand,
    };
    // A small line standing on the bottom line, or over the one that does: its box's top and
    // height as fractions of the unit.
    let standing =
        |part, text, y: f64, height: f64| on_panel(part, text, y, height, Stand::BaselineOn(grid.y(y + height) - lift));
    // A text on the card, centred on the code.
    let on_card = |part, text, y: f64, height: f64, stand| Words {
        left: grid.box_left,
        width: grid.box_size,
        centred: true,
        line_height: 1.15,
        colour: DARK,
        ..on_panel(part, text, y, height, stand)
    };
    // The words under the code: their capitals' tops a set way under its last row.
    let under_code = |part, text| Words {
        lines: if wide { 2 } else { 3 },
        ..on_card(
            part,
            text,
            bottom + UNDER_CODE,
            if wide { 0.11 } else { 0.15 },
            Stand::CapitalsOn(grid.bottom_line() + px(UNDER_CODE)),
        )
    };
    // The small capitals of the lamp's word and of a caption.
    fn capitals_on<'a>(line: f64, spec: Words<'a>) -> Words<'a> {
        Words {
            size: 0.026,
            floor: 0.02,
            bold: true,
            spacing: 0.06,
            capitals: true,
            lines: 1,
            line_height: 1.15,
            stand: Stand::CapitalsOn(line),
            ..spec
        }
    }
    let small_capitals = |spec| capitals_on(grid.code_top, spec);
    // The lamp and its word hang from the top line; the lamp is centred on the word's capitals.
    let (lamp_colour, word_colour) = match words.state {
        WaitingState::Ready { .. } => (GREEN, GREEN),
        WaitingState::Attaching { .. } => (AMBER, AMBER),
        WaitingState::Notice { .. } => (GREY, FAINT),
    };
    let lamp_size = px(0.02);
    let word_left = grid.text_left + lamp_size + px(0.014);
    let word = put(
        scene.as_deref_mut(),
        small_capitals(Words {
            left: word_left,
            width: (grid.text_left + text_width - word_left).max(1.0),
            colour: word_colour,
            ..on_panel(WaitingPart::Lamp, &words.lamp, top, 0.05, Stand::Top)
        }),
    );
    let lamp_middle = word.map_or(grid.code_top + lamp_size / 2.0, |word| word.capitals_top + word.capitals / 2.0);
    let lamp_top = (lamp_middle - lamp_size / 2.0).round();
    let lamp = [grid.text_left, lamp_top, grid.text_left + lamp_size, lamp_top + lamp_size];
    if let Some(scene) = scene.as_deref_mut() {
        let centre = (lamp[0] + lamp_size / 2.0, lamp[1] + lamp_size / 2.0);
        scene.fill(Fill::NonZero, Affine::IDENTITY, colour(lamp_colour), None, &Circle::new(centre, lamp_size / 2.0));
    }
    // Where the lines under the name start: the name's box ends a little above them.
    let lines_top;
    let mut code_at = None;
    match &words.state {
        WaitingState::Ready { code, what_to_do, address, wifi, warning } => {
            if let Some(scene) = scene.as_deref_mut() {
                draw_code(scene, code, CodeAt { left: grid.code_left, top: grid.code_top, module: grid.module });
            }
            code_at =
                Some([grid.code_left, grid.code_top, grid.code_left + grid.code_size, grid.code_top + grid.code_size]);
            let what = put(
                scene.as_deref_mut(),
                Words {
                    size: if wide { 0.046 } else { 0.04 },
                    floor: 0.03,
                    bold: true,
                    spacing: -0.01,
                    ..under_code(WaitingPart::WhatToDo, what_to_do)
                },
            );
            // The address, right under the last line of those words, as wide as the card lets it.
            let address_top = what.map_or(grid.y(bottom + UNDER_CODE + 0.06), |what| what.bottom.round() + px(0.012));
            let card_pad = px(0.03);
            put(
                scene.as_deref_mut(),
                Words {
                    left: grid.card[0] + card_pad,
                    top: address_top,
                    width: grid.card[2] - grid.card[0] - 2.0 * card_pad,
                    size: if wide { 0.026 } else { 0.022 },
                    floor: 0.018,
                    bold: false,
                    colour: MID,
                    ..on_card(WaitingPart::Address, address, 0.0, 0.04, Stand::Top)
                },
            );
            let small = if wide { 2 } else { 3 };
            let wifi_height = if wide { 0.1 } else { 0.12 };
            match warning {
                Some(warning) => {
                    let height = 0.13;
                    put(
                        scene.as_deref_mut(),
                        Words {
                            size: 0.03,
                            floor: 0.022,
                            colour: FAINT,
                            lines: 3,
                            ..standing(WaitingPart::Warning, warning, bottom - height, height)
                        },
                    );
                    lines_top = bottom - wifi_height - (height + 0.02);
                }
                None => lines_top = bottom - wifi_height,
            }
            put(
                scene.as_deref_mut(),
                Words { colour: DIM, lines: small, ..standing(WaitingPart::Wifi, wifi, lines_top, wifi_height) },
            );
        }
        WaitingState::Attaching { line, caption, figures, expiry } => {
            put(
                scene.as_deref_mut(),
                small_capitals(Words { colour: MID, ..on_card(WaitingPart::Caption, caption, top, 0.05, Stand::Top) }),
            );
            put(
                scene.as_deref_mut(),
                Words {
                    size: if wide { 0.13 } else { 0.105 },
                    floor: 0.09,
                    bold: true,
                    ..on_card(WaitingPart::Figures, figures, top + size / 2.0 - 0.1, 0.2, Stand::Middle)
                },
            );
            put(
                scene.as_deref_mut(),
                Words {
                    size: if wide { 0.036 } else { 0.032 },
                    floor: 0.024,
                    spacing: -0.01,
                    colour: MID,
                    ..under_code(WaitingPart::Expiry, expiry)
                },
            );
            lines_top = bottom - 0.17;
            put(
                scene.as_deref_mut(),
                Words {
                    size: 0.04,
                    floor: 0.028,
                    lines: 3,
                    line_height: 1.25,
                    ..standing(WaitingPart::Line, line, lines_top, 0.17)
                },
            );
        }
        WaitingState::Notice { headline, line } => {
            let (line_height, headline_height) = if wide { (0.06, 0.09) } else { (0.11, 0.13) };
            let lines = if wide { 1 } else { 2 };
            put(
                scene.as_deref_mut(),
                Words {
                    size: 0.038,
                    floor: 0.028,
                    colour: DIM,
                    lines,
                    ..standing(WaitingPart::Line, line, bottom - line_height, line_height)
                },
            );
            lines_top = bottom - headline_height - (line_height + 0.02);
            put(
                scene.as_deref_mut(),
                Words {
                    size: if wide { 0.06 } else { 0.05 },
                    floor: 0.04,
                    bold: true,
                    lines,
                    line_height: 1.15,
                    ..standing(WaitingPart::Headline, headline, lines_top, headline_height)
                },
            );
        }
    }
    // The room's name stands right over the small lines: its box runs from a little under the
    // lamp down to a little above them, and the name is at the bottom of it.
    let name_top = top + 0.07;
    put(
        scene.as_deref_mut(),
        Words {
            height: (grid.y(lines_top - 0.03) - grid.y(name_top)).max(1.0),
            size: if wide { 0.092 } else { 0.07 },
            floor: if wide { 0.052 } else { 0.042 },
            bold: true,
            spacing: -0.02,
            lines: if wide { 3 } else { 4 },
            line_height: 1.06,
            ..on_panel(WaitingPart::Name, &words.name, name_top, 0.3, Stand::Bottom)
        },
    );
    // The mark, in the same place on every screen: the slab with its dot, in the middle of the
    // foot line, and the product's name beside it.
    let (slab_w, slab_h) = (px(0.048), px(0.03));
    let slab_top = grid.foot - px(0.015);
    let slab = [grid.text_left, slab_top, grid.text_left + slab_w, slab_top + slab_h];
    if let Some(scene) = scene.as_deref_mut() {
        let rounded = RoundedRect::new(slab[0], slab[1], slab[2], slab[3], px(0.0075));
        scene.fill(Fill::NonZero, Affine::IDENTITY, colour(INK), None, &rounded);
        let radius = px(0.00975) / 2.0;
        let centre = (slab[2] - px(0.0055) - radius, slab[1] + px(0.005) + radius);
        scene.fill(Fill::NonZero, Affine::IDENTITY, colour(SIGNAL), None, &Circle::new(centre, radius));
    }
    let mark_left = slab[2] + px(0.012);
    put(
        scene,
        Words {
            left: mark_left,
            top: slab_top,
            width: (grid.text_left + text_width - mark_left).max(1.0),
            height: slab_h,
            size: 0.026,
            floor: 0.026,
            bold: false,
            colour: FAINT,
            line_height: 1.0,
            ..on_panel(WaitingPart::Mark, MARK_WORDS, 0.0, 0.03, Stand::Middle)
        },
    );
    WaitingLaid { grid, texts, panel, card, code: code_at, lamp, slab }
}

/// The corner card's height and its margin from the screen's bottom edge, fractions of the unit;
/// its margin from the right edge is that, or a part of the screen's width if more (a TV crops
/// up to 2.5% of each edge).
const CORNER_HEIGHT: f64 = 0.2;
const CORNER_MARGIN: f64 = 0.04;
const CORNER_RIGHT: f64 = 0.03;
/// The dark rim around the card (so a light card stands out on a light slide), its corners'
/// radius and the width of the text beside the code: fractions of the unit.
const CORNER_RIM: f64 = 0.006;
const CORNER_RADIUS: f64 = 0.018;
const CORNER_TEXT: f64 = 0.27;

/// The corner card laid out for a size, in pixels: the card (left, top, right, bottom, inside
/// its rim), the code's square, one module's size and the texts.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitingCornerLaid {
    pub card: [f64; 4],
    pub code: [f64; 4],
    pub module: f64,
    pub texts: Vec<WaitingText>,
}

/// Lays the corner card out for a target `w` by `h` pixels, drawing nothing: where
/// [`Waiting::corner_scene`] draws it. `None` without a corner card.
pub fn waiting_corner_laid(words: &WaitingWords, w: u32, h: u32) -> Option<WaitingCornerLaid> {
    compose_corner(words, w, h, &mut Fonts::bundled_only(), None)
}

/// The corner card's shapes on a target, in pixels: the unit, the card (left, top, right, bottom,
/// inside its rim), where its code is drawn and how large, the space around the code, the width
/// of the text beside it, the rim's width and the card's corners' radius.
struct CornerCard {
    unit: f64,
    card: [f64; 4],
    at: CodeAt,
    code_size: f64,
    pad: f64,
    text_width: f64,
    rim: f64,
    radius: f64,
}

impl CornerCard {
    /// The card with its rim: everything the corner card draws is inside.
    fn outer(&self) -> [f64; 4] {
        let [left, top, right, bottom] = self.card;
        [left - self.rim, top - self.rim, right + self.rim, bottom + self.rim]
    }
}

/// Where the corner card of a code `modules` across lies on a target `w` by `h` pixels: the one
/// place that says so, for drawing it ([`compose_corner`]) and for whoever must know where it
/// is ([`Waiting::corner_place`]).
fn corner_card(modules: usize, w: u32, h: u32) -> CornerCard {
    let (screen_w, screen_h) = (f64::from(w.max(1)), f64::from(h.max(1)));
    // The unit as the whole screen has it: the height, or on a screen narrower than 4:3, three
    // quarters of its width.
    let unit = if screen_w * 3.0 >= screen_h * 4.0 { screen_h } else { screen_w * 3.0 / 4.0 };
    let px = |part: f64| (part * unit).round();
    // The code takes the card's height, whole pixels a module, four clear modules around it.
    let height = px(CORNER_HEIGHT);
    let module = (height / (modules + 8) as f64).floor().max(1.0);
    let code_size = module * modules as f64;
    let pad = ((height - code_size) / 2.0).floor();
    let text_width = px(CORNER_TEXT);
    let width = pad + code_size + pad + text_width + pad;
    let right = screen_w - px(CORNER_MARGIN).max((CORNER_RIGHT * screen_w).round());
    let bottom = screen_h - px(CORNER_MARGIN);
    let card = [right - width, bottom - height, right, bottom];
    let at = CodeAt { left: card[0] + pad, top: card[1] + pad, module };
    CornerCard { unit, card, at, code_size, pad, text_width, rim: px(CORNER_RIM), radius: px(CORNER_RADIUS) }
}

/// Lays the corner card out and, with a scene, draws it (see the module's notes). `None`, and
/// nothing drawn, without a corner card.
fn compose_corner(
    words: &WaitingWords,
    w: u32,
    h: u32,
    fonts: &mut Fonts,
    mut scene: Option<&mut Scene>,
) -> Option<WaitingCornerLaid> {
    let (WaitingState::Ready { code, .. }, Some(corner)) = (&words.state, &words.corner) else { return None };
    let laid = corner_card(code.modules(), w, h);
    let [left, top, right, bottom] = laid.outer();
    let CornerCard { unit, card, at, code_size, pad, text_width, rim, radius } = laid;
    let px = |part: f64| (part * unit).round();
    let code_bottom = at.top + code_size;
    if let Some(scene) = scene.as_deref_mut() {
        let outer = RoundedRect::new(left, top, right, bottom, radius + rim);
        scene.fill(Fill::NonZero, Affine::IDENTITY, colour(BACKGROUND), None, &outer);
        let inner = RoundedRect::new(card[0], card[1], card[2], card[3], radius);
        scene.fill(Fill::NonZero, Affine::IDENTITY, colour(CARD), None, &inner);
        draw_code(scene, code, at);
    }
    // Beside the code: the line hangs from its top edge by its capitals, the room's code stands
    // on its bottom edge, and the line's box ends a little above the room's code.
    let text_left = at.left + code_size + pad;
    let code_text = 0.044;
    let line_height = (code_size - px(code_text * 1.2) - px(0.012)).max(1.0);
    let beside = |part, text, size: f64, floor: f64, bold: bool, stand| Words {
        part,
        text,
        left: text_left,
        top: at.top,
        width: text_width,
        height: line_height,
        size,
        floor,
        bold,
        spacing: 0.0,
        capitals: false,
        centred: false,
        colour: DARK,
        lines: 1,
        line_height: 1.1,
        stand,
    };
    let mut texts = Vec::new();
    texts.extend(place(
        scene.as_deref_mut(),
        fonts,
        &Words {
            lines: 3,
            ..beside(WaitingPart::CornerLine, &corner.line, 0.028, 0.02, false, Stand::CapitalsOn(at.top))
        },
        unit,
    ));
    texts.extend(place(
        scene,
        fonts,
        &Words {
            top: code_bottom - px(code_text * 1.2),
            height: px(code_text * 1.2),
            spacing: 0.02,
            ..beside(WaitingPart::CornerCode, &corner.code, code_text, 0.03, true, Stand::BaselineOn(code_bottom))
        },
        unit,
    ));
    let code = [at.left, at.top, at.left + code_size, code_bottom];
    Some(WaitingCornerLaid { card, code, module: at.module, texts })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(u32, u32); 4] = [(1920, 1080), (3840, 2160), (1024, 768), (1080, 1920)];

    /// The longest address a room has: an IPv4 address and a port of five figures each way.
    const ADDRESS: &str = "https://192.168.100.200:14316/join/K7M2-Q9XW";

    /// The words of every screen in a language, as the design's drafts have them.
    struct Said {
        what_to_do: &'static str,
        wifi: &'static str,
        warning: &'static str,
        off: [&'static str; 2],
        no_network: [&'static str; 2],
        attach: [&'static str; 3],
        names: [&'static str; 2],
        /// The lamp's word: ready, attaching, off, no network.
        lamps: [&'static str; 4],
    }

    const SAID: [Said; 3] = [
        Said {
            what_to_do: "Scan to run this screen",
            wifi: "Your phone must be on the church Wi-Fi.",
            warning: "If your phone says the page is not private, choose to continue. That is expected here.",
            off: ["Phone control is off", "Ask the admin to turn it on."],
            no_network: ["No network", "Check the network connection on the box behind this screen."],
            attach: [
                "To connect this room, type this code at the main computer.",
                "Code",
                "The code works for 2 minutes.",
            ],
            names: ["Fellowship Hall", "Fellowship Hall, Lower Level (South End)"],
            lamps: ["Ready", "Connecting", "Off", "No network"],
        },
        Said {
            what_to_do: "Наведите камеру, чтобы управлять экраном",
            wifi: "Телефон должен быть в сети Wi-Fi церкви.",
            warning: "Если телефон сообщит, что страница не защищена, выберите «продолжить». Здесь это нормально.",
            off: ["Управление с телефона выключено", "Попросите администратора включить его."],
            no_network: ["Нет сети", "Проверьте сетевое подключение устройства за этим экраном."],
            attach: [
                "Чтобы подключить этот зал, введите этот код на главном компьютере.",
                "Код",
                "Код действует 2 минуты.",
            ],
            names: ["Малый зал", "Зал молодёжного служения, нижний этаж"],
            lamps: ["Готово", "Подключение", "Выключено", "Нет сети"],
        },
        Said {
            what_to_do: "Scannen, um diesen Bildschirm zu steuern",
            wifi: "Das Handy muss im WLAN der Gemeinde sein.",
            warning: "Meldet das Handy, die Seite sei nicht privat, wähle „Fortfahren“. Das ist hier normal.",
            off: ["Die Steuerung per Handy ist aus", "Bitte den Administrator, sie einzuschalten."],
            no_network: ["Kein Netzwerk", "Netzwerkverbindung am Gerät hinter diesem Bildschirm prüfen."],
            attach: [
                "Um diesen Raum zu verbinden, diesen Code am Hauptcomputer eingeben.",
                "Code",
                "Der Code gilt 2 Minuten.",
            ],
            names: ["Jugendraum", "Gemeinschaftsraum im Untergeschoss (Süd)"],
            lamps: ["Bereit", "Verbinden", "Aus", "Kein Netz"],
        },
    ];

    /// A code of a size with a pattern of its own: every third module dark, and its corners.
    fn code(modules: usize) -> WaitingCode {
        let dark = (0..modules * modules).map(|at| at % 3 == 0 || at < 7 || at >= modules * modules - 7).collect();
        WaitingCode::new(modules, dark).expect("a code")
    }

    fn ready(said: &Said, code: WaitingCode, warning: Option<&str>) -> WaitingState {
        WaitingState::Ready {
            code,
            what_to_do: said.what_to_do.to_owned(),
            address: ADDRESS.to_owned(),
            wifi: said.wifi.to_owned(),
            warning: warning.map(str::to_owned),
        }
    }

    /// Every screen in a language with a name: Ready, Ready with the warning, off, no network,
    /// attaching.
    fn screens(said: &Said, name: &str) -> Vec<WaitingWords> {
        let notice =
            |[headline, line]: [&str; 2]| WaitingState::Notice { headline: headline.to_owned(), line: line.to_owned() };
        let [line, caption, expiry] = said.attach;
        let attaching = WaitingState::Attaching {
            line: line.to_owned(),
            caption: caption.to_owned(),
            figures: "482 917".to_owned(),
            expiry: expiry.to_owned(),
        };
        let [is_ready, connecting, off, no_network] = said.lamps;
        [
            (is_ready, ready(said, code(33), None)),
            (is_ready, ready(said, code(33), Some(said.warning))),
            (off, notice(said.off)),
            (no_network, notice(said.no_network)),
            (connecting, attaching),
        ]
        .into_iter()
        .map(|(lamp, state)| WaitingWords {
            name: name.to_owned(),
            lamp: lamp.to_owned(),
            state,
            last_modules: 33,
            corner: None,
        })
        .collect()
    }

    fn every_screen() -> Vec<WaitingWords> {
        SAID.iter().flat_map(|said| said.names.iter().flat_map(|name| screens(said, name))).collect()
    }

    /// A state's first words, to say which screen a check failed on.
    fn said_of(state: &WaitingState) -> String {
        match state {
            WaitingState::Ready { wifi, warning, .. } => format!("ready ({wifi}, warning: {})", warning.is_some()),
            WaitingState::Attaching { line, .. } => format!("attaching ({line})"),
            WaitingState::Notice { headline, .. } => format!("notice ({headline})"),
        }
    }

    fn overlap(one: [f64; 4], other: [f64; 4]) -> bool {
        one[0] < other[2] && other[0] < one[2] && one[1] < other[3] && other[1] < one[3]
    }

    fn inside(one: [f64; 4], other: [f64; 4]) -> bool {
        one[0] >= other[0] - 0.5 && one[1] >= other[1] - 0.5 && one[2] <= other[2] + 0.5 && one[3] <= other[3] + 0.5
    }

    fn room(text: &WaitingText) -> [f64; 4] {
        [text.left, text.top, text.right, text.bottom]
    }

    fn on_card(part: WaitingPart) -> bool {
        use WaitingPart::{Address, Caption, Expiry, Figures, WhatToDo};
        matches!(part, WhatToDo | Address | Caption | Figures | Expiry)
    }

    /// The corner card's place is the card with its rim around it, on the screen, and its code
    /// and its texts are inside it, at every size; a screen without the card has no place.
    #[test]
    fn the_corner_cards_place_holds_all_of_the_card() {
        for (modules, (w, h)) in [29, 33].into_iter().flat_map(|modules| SIZES.map(|size| (modules, size))) {
            let words = WaitingWords {
                name: "Hall".to_owned(),
                lamp: "Ready".to_owned(),
                state: ready(&SAID[0], code(modules), None),
                last_modules: modules,
                corner: Some(Box::new(WaitingCorner {
                    line: "Scan to run the screens".to_owned(),
                    code: "K7M2-Q9XW".to_owned(),
                })),
            };
            let waiting = Waiting::new(words.clone());
            let place = waiting.corner_place(w, h).expect("the card's place");
            let laid = waiting_corner_laid(&words, w, h).expect("a corner card");
            let at = format!("{modules} modules at {w} x {h}: {place:?}, {laid:?}");
            assert!(inside(place, [0.0, 0.0, f64::from(w), f64::from(h)]), "on the screen: {at}");
            assert!(inside(laid.card, place) && place[0] < laid.card[0] && place[3] > laid.card[3], "{at}");
            assert!(inside(laid.code, laid.card), "the code: {at}");
            assert!(laid.texts.len() == 2 && laid.texts.iter().all(|text| inside(room(text), place)), "{at}");
            let bare = Waiting::new(WaitingWords { corner: None, ..words });
            assert_eq!(bare.corner_place(w, h), None);
        }
    }

    #[test]
    fn the_codes_modules_are_whole_pixels_as_the_designs_table_has_them() {
        // Screen, the box, then for versions 3, 4 and 5: a module's pixels and the code's.
        let table = [
            ((1920, 1080), 583.0, [(20.0, 580.0), (17.0, 561.0), (15.0, 555.0)]),
            ((3840, 2160), 1166.0, [(40.0, 1160.0), (35.0, 1155.0), (31.0, 1147.0)]),
            ((1024, 768), 361.0, [(12.0, 348.0), (10.0, 330.0), (9.0, 333.0)]),
        ];
        for ((w, h), box_size, versions) in table {
            for (modules, (module, code_size)) in [29, 33, 37].into_iter().zip(versions) {
                let grid = waiting_grid(w, h, modules);
                assert_eq!(
                    (grid.box_size, grid.module, grid.code_size),
                    (box_size, module, code_size),
                    "{w}x{h} {modules}"
                );
                // Whole pixels, in the middle of the box to the pixel.
                let inset = grid.code_left - grid.box_left;
                assert_eq!(inset, ((box_size - code_size) / 2.0).floor());
                assert_eq!(grid.code_top - grid.box_top, inset);
                assert_eq!(grid.code_left.fract(), 0.0);
                // The card around the code is its quiet zone: four clear modules above it and on
                // both sides, and the card itself inside what a TV crops (2.5% of each edge).
                let quiet = 4.0 * module;
                assert!(grid.code_top - grid.card[1] >= quiet, "{w}x{h} {modules}: above");
                assert!(grid.code_left - grid.card[0] >= quiet, "{w}x{h} {modules}: on the left");
                assert!(grid.card[2] - (grid.code_left + code_size) >= quiet, "{w}x{h} {modules}: on the right");
                assert!(grid.card[2] <= 0.975 * f64::from(w) && grid.card[1] >= 0.025 * f64::from(h));
            }
        }
    }

    #[test]
    fn the_grids_lines_are_where_the_design_puts_them() {
        // 16:9: the panel and the card side by side, the code's box 0.54 of the height.
        let grid = waiting_grid(1920, 1080, 29);
        assert!(grid.wide);
        assert_eq!(grid.panel, [96.0, 76.0, 949.0, 1004.0]);
        assert_eq!(grid.card, [971.0, 76.0, 1824.0, 1004.0]);
        assert_eq!(grid.panel_alone, [96.0, 76.0, 1824.0, 1004.0]);
        assert_eq!((grid.text_left, grid.text_width, grid.text_width_alone), (161.0, 724.0, 1598.0));
        assert_eq!((grid.box_left, grid.box_top, grid.box_size), (1106.0, 179.0, 583.0));
        assert_eq!(grid.foot, 880.0);
        // The lines are the code's own edges: within a pixel of the box's edge and the inset
        // (a version 3 code's is a pixel and a half) as the design works them out.
        for (line, designed) in [(grid.code_top, 0.166 * 1080.0 + 1.5), (grid.bottom_line(), 0.706 * 1080.0 - 1.5)] {
            assert!((line - designed).abs() < 1.0, "{line} for {designed}");
        }
        // 4K is the same picture twice the size.
        let large = waiting_grid(3840, 2160, 29);
        assert_eq!((large.panel[0], large.card[0], large.box_size), (192.0, 1942.0, 1166.0));
        // 4:3 takes its own numbers.
        let grid = waiting_grid(1024, 768, 29);
        assert!(!grid.wide);
        assert_eq!(grid.panel, [51.0, 54.0, 504.0, 714.0]);
        assert_eq!(grid.card, [520.0, 54.0, 973.0, 714.0]);
        assert_eq!((grid.text_left, grid.text_width), (86.0, 384.0));
        assert_eq!((grid.box_left, grid.box_top, grid.box_size, grid.foot), (566.0, 115.0, 361.0, 591.0));
        // 16:10 is wide, 3:2 is not; both are laid out for their own width.
        assert!(waiting_grid(1920, 1200, 29).wide && !waiting_grid(1500, 1000, 29).wide);
        assert_eq!(waiting_grid(1920, 1200, 29).card[2], 1824.0);
        // A screen on its side is a 4:3 one as wide as it is, in the middle of its height.
        let tall = waiting_grid(1080, 1920, 29);
        assert!(!tall.wide);
        assert_eq!((tall.unit, tall.down, tall.panel[0], tall.card[2]), (810.0, 555.0, 54.0, 1026.0));
        assert_eq!(tall.box_top, 555.0 + (0.15f64 * 810.0).round());
    }

    #[test]
    fn nothing_overlaps_and_every_text_is_inside_its_shape_at_every_size_in_every_language() {
        for (w, h) in SIZES {
            for words in every_screen() {
                let laid = waiting_laid(&words, w, h);
                let about = format!("{w}x{h} {:?} {}", words.name, said_of(&words.state));
                for text in &laid.texts {
                    assert!(text.fits, "{:?} is cut at its floor: {about}", text.part);
                    // The panel's text is on the panel, the card's on the card.
                    let shape = if on_card(text.part) { laid.card.expect("a card") } else { laid.panel };
                    assert!(inside(room(text), shape), "{:?} is outside its shape: {about}: {text:?}", text.part);
                }
                // The shapes are inside 5% of the width and 7% of the height.
                let (screen_w, screen_h) = (f64::from(w), f64::from(h));
                for shape in [Some(laid.panel), laid.card].into_iter().flatten() {
                    assert!(shape[0] >= 0.05 * screen_w - 0.5 && shape[2] <= 0.95 * screen_w + 0.5, "{about}");
                    assert!(shape[1] >= 0.07 * screen_h - 0.5 && shape[3] <= 0.93 * screen_h + 0.5, "{about}");
                }
                // No two texts overlap, nor a text and the code, the lamp or the mark's slab.
                let mut rooms: Vec<(String, [f64; 4])> =
                    laid.texts.iter().map(|text| (format!("{:?}", text.part), room(text))).collect();
                rooms.extend(laid.code.map(|code| ("the code".to_owned(), code)));
                rooms.push(("the lamp".to_owned(), laid.lamp));
                rooms.push(("the slab".to_owned(), laid.slab));
                for (at, (one, first)) in rooms.iter().enumerate() {
                    for (other, second) in &rooms[at + 1..] {
                        assert!(!overlap(*first, *second), "{one} and {other} overlap: {about}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_texts_hang_from_and_stand_on_the_grids_lines() {
        for (w, h) in SIZES {
            for words in every_screen() {
                let laid = waiting_laid(&words, w, h);
                let (grid, about) = (laid.grid, format!("{w}x{h} {:?} {}", words.name, said_of(&words.state)));
                let of = |part| laid.texts.iter().find(|text| text.part == part);
                let near = |one: f64, other: f64| (one - other).abs() < 0.01;
                // The lamp's word hangs from the top line by its capitals, and the lamp is in
                // the middle of their height (to the pixel).
                let word = of(WaitingPart::Lamp).expect("the lamp's word");
                assert!(near(word.capitals_top, grid.code_top), "{about}: {word:?}");
                let middle = word.capitals_top + word.capitals / 2.0;
                assert!(((laid.lamp[1] + laid.lamp[3]) / 2.0 - middle).abs() <= 0.5, "{about}: the lamp");
                assert!(near(laid.lamp[0], grid.text_left) && word.left > laid.lamp[2]);
                // What stands on the bottom line has its last baseline on it.
                let standing = match &words.state {
                    WaitingState::Ready { warning: Some(_), .. } => WaitingPart::Warning,
                    WaitingState::Ready { .. } => WaitingPart::Wifi,
                    _ => WaitingPart::Line,
                };
                let stands = of(standing).expect("a line on the bottom line");
                assert!(near(stands.last_baseline, grid.bottom_line()), "{about}: {stands:?}");
                assert!(near(stands.left, grid.text_left), "{about}: on the text's left edge");
                // The name is over the lines, under the lamp, on the same edge.
                let name = of(WaitingPart::Name).expect("the name");
                assert!(near(name.left, grid.text_left) && name.top >= word.bottom, "{about}: {name:?}");
                assert!(name.bottom <= stands.top + 0.5, "{about}: the name over the lines");
                // The card's texts are centred on the code; the caption hangs from the top line.
                let centre = grid.box_left + grid.box_size / 2.0;
                for text in laid.texts.iter().filter(|text| on_card(text.part)) {
                    assert!(((text.left + text.right) / 2.0 - centre).abs() <= 1.0, "{about}: {text:?}");
                }
                if let Some(caption) = of(WaitingPart::Caption) {
                    assert!(near(caption.capitals_top, grid.code_top), "{about}: {caption:?}");
                }
                // Under the code: the words' capitals a set way under its last row, and the
                // address right under the words' last line, however many lines they take.
                let under = grid.bottom_line() + (0.028 * grid.unit).round();
                if let Some(text) = of(WaitingPart::WhatToDo).or(of(WaitingPart::Expiry)) {
                    assert!(near(text.capitals_top, under), "{about}: {text:?}");
                }
                if let (Some(what), Some(address)) = (of(WaitingPart::WhatToDo), of(WaitingPart::Address)) {
                    let gap = address.top - what.bottom;
                    assert!((gap - (0.012 * grid.unit).round()).abs() <= 1.0, "{about}: {gap} under the words");
                    assert_eq!(address.lines, 1);
                }
                // The mark is centred on the foot line.
                let mark = of(WaitingPart::Mark).expect("the mark's words");
                assert!(
                    ((laid.slab[1] + laid.slab[3]) / 2.0 - grid.foot).abs() <= 1.0
                        && near(laid.slab[0], grid.text_left)
                );
                assert!(((mark.top + mark.bottom) / 2.0 - grid.foot).abs() <= 1.5, "{about}: {mark:?}");
            }
        }
    }

    #[test]
    fn a_text_too_long_for_its_box_is_made_smaller_down_to_its_floor_and_wraps() {
        let said = &SAID[0];
        let name_of = |name: &str| {
            let laid = waiting_laid(&screens(said, name).remove(0), 1920, 1080);
            *laid.texts.iter().find(|text| text.part == WaitingPart::Name).expect("the name")
        };
        let short = name_of("Hall");
        assert_eq!((short.size, short.lines), (0.092, 1));
        // A name of several words wraps inside its box, on no more lines than it may take.
        let wrapped = name_of("Fellowship Hall, Lower Level (South End)");
        assert!(wrapped.lines > 1 && wrapped.lines <= 3 && wrapped.fits, "{wrapped:?}");
        // One long word can't wrap: it is made smaller until it fits, never under its floor.
        let long = name_of("Untergeschossraum");
        assert!(long.size < 0.092 && long.size >= 0.052 && long.lines == 1 && long.fits, "{long:?}");
        let longest = name_of("GemeinschaftsraumuntergeschossGemeinschaft");
        assert!(longest.size == 0.052 && !longest.fits, "{longest:?}");
        // All stand on the same line: the name grows upwards.
        for name in [wrapped, long] {
            // (To the pixel: the layout puts each line on a whole one.)
            assert!((short.bottom - name.bottom).abs() < 1.0, "{name:?}");
        }
        assert!(wrapped.top < short.top);
    }

    /// An address by name is longer than one by figures (56 letters here): it stays on one
    /// line under the code, wholly on the card, and is hardly made smaller to do so.
    #[test]
    fn a_long_address_by_name_fits_on_one_line() {
        let address = "https://fellowship.softpresenter.com:4316/join/K7M2-Q9XW";
        assert_eq!(address.len(), 56);
        for (w, h) in SIZES {
            let WaitingState::Ready { code, what_to_do, wifi, warning, .. } = ready(&SAID[0], code(37), None) else {
                unreachable!()
            };
            let state = WaitingState::Ready { code, what_to_do, address: address.to_owned(), wifi, warning };
            let words = WaitingWords {
                name: "Hall".to_owned(),
                lamp: "Ready".to_owned(),
                state,
                last_modules: 37,
                corner: None,
            };
            let laid = waiting_laid(&words, w, h);
            let line = laid.texts.iter().find(|text| text.part == WaitingPart::Address).expect("the address");
            println!("{w}x{h}: the address at {:.3}, {:.0} px wide", line.size, line.right - line.left);
            assert!(line.fits && line.lines == 1, "{w}x{h}: {line:?}");
            assert!(inside(room(line), laid.card.expect("a card")), "{w}x{h}: {line:?}");
            // At its own size on a wide screen; a little under it on a 4:3 one, well over its floor.
            let least = if laid.grid.wide { 0.026 } else { 0.02 };
            assert!(line.size >= least - 1e-9, "{w}x{h}: small, at {}", line.size);
        }
    }

    /// The screen painted on the processor, as a Raspberry Pi paints it: the red part of the
    /// pixel at a place.
    fn painted(waiting: &Waiting, w: u32, h: u32) -> impl Fn(f64, f64) -> u8 {
        let scene = waiting.scene(w, h);
        let pixels = crate::ProcessorPainter::new().paint(&scene, w, h, false, &[]).expect("painted").to_vec();
        move |x: f64, y: f64| pixels[(y as usize * w as usize + x as usize) * 4]
    }

    #[test]
    fn the_scene_draws_the_code_it_is_given_and_is_kept_for_its_size() {
        let said = &SAID[0];
        let words = |code: WaitingCode| WaitingWords {
            name: "Hall".to_owned(),
            lamp: "Ready".to_owned(),
            state: ready(said, code, None),
            last_modules: WAITING_MODULES,
            corner: None,
        };
        let one = Waiting::new(words(code(29)));
        let mut other_code: Vec<bool> = (0..29 * 29).map(|at| at % 3 == 0).collect();
        other_code[5] = true;
        let other = Waiting::new(words(WaitingCode::new(29, other_code).expect("a code")));
        assert_ne!(one.id(), other.id());
        let drawn = |waiting: &Waiting| waiting.scene(640, 360).encoding().path_data.clone();
        assert_eq!(drawn(&one), drawn(&one), "the same scene again");
        assert_ne!(drawn(&one), drawn(&other), "another code, another picture");
        assert!(WaitingCode::new(29, vec![true; 5]).is_none() && WaitingCode::new(20, vec![true; 400]).is_none());
    }

    /// The modules are square and whole; only the finished code's four outer corners are
    /// rounded, by three quarters of a module.
    #[test]
    fn only_the_codes_four_outer_corners_are_rounded() {
        let said = &SAID[0];
        let all_dark = WaitingCode::new(29, vec![true; 29 * 29]).expect("a code");
        let words = WaitingWords {
            name: "Hall".to_owned(),
            lamp: "Ready".to_owned(),
            state: ready(said, all_dark, None),
            last_modules: WAITING_MODULES,
            corner: None,
        };
        let (w, h) = (1920, 1080);
        let grid = waiting_grid(w, h, 29);
        let waiting = Waiting::new(words);
        let at = painted(&waiting, w, h);
        let (left, top, m) = (grid.code_left, grid.code_top, grid.module);
        let (right, bottom) = (left + grid.code_size - 1.0, top + grid.code_size - 1.0);
        // The very corner pixels are the card's; a module in from each corner the code is dark.
        for (x, y) in [(left, top), (right, top), (left, bottom), (right, bottom)] {
            assert!(at(x, y) > 200, "the corner at {x},{y} is rounded off");
        }
        for (x, y) in [(left + m, top), (right - m, top), (left, bottom - m), (right, top + m)] {
            assert!(at(x, y) < 40, "the edge at {x},{y} is square");
        }
        // The middle of each corner module is dark: it is trimmed, not left out.
        for (x, y) in [(left + m / 2.0, top + m / 2.0), (right - m / 2.0, bottom - m / 2.0)] {
            assert!(at(x, y) < 40, "the corner module at {x},{y}");
        }
        // Three quarters of a module in along the edge, the edge is whole again.
        assert!(at(left + 0.8 * m, top) < 40 && at(left, top + 0.8 * m) < 40);
    }

    /// The way a screen draws it: as a layer under everything (`Layers::waiting`), through the
    /// same `build_layers` as a slide. Painted on the processor, the card is light and the
    /// panel dark; without it the picture is black.
    #[test]
    fn the_layers_draw_the_waiting_screen() {
        use crate::{Fonts, Layers, ProcessorPainter, build_layers};
        let attaching = |words: &WaitingWords| matches!(words.state, WaitingState::Attaching { .. });
        let words = screens(&SAID[0], "Hall").into_iter().find(attaching).expect("a screen with a card");
        let waiting = Waiting::new(words);
        let (mut fonts, theme) = (Fonts::bundled_only(), sp_model::Theme::builtin());
        let (w, h) = (640, 360);
        fn layers(waiting: Option<&Waiting>) -> Layers<'_> {
            Layers {
                media_fit: sp_model::ImageFit::Fill,
                media: None,
                slide: None,
                overlay: None,
                time: 0.0,
                backdrop: None,
                backdrop_picture: None,
                mask: [0.0; 4],
                ndi_media: None,
                announcement: None,
                waiting: waiting.map(crate::WaitingShown::Whole),
                placement: crate::Placement::default(),
            }
        }
        let mut painted = |waiting: Option<&Waiting>| {
            let scene = build_layers(&mut fonts, &layers(waiting), &theme, w, h).scene;
            let pixels = ProcessorPainter::new().paint(&scene, w, h, false, &[]).expect("painted").to_vec();
            let at = |x: usize, y: usize| pixels[(y * w as usize + x) * 4];
            (at(500, 250), at(100, 100))
        };
        let (card, panel) = painted(Some(&waiting));
        assert!(card > 200 && (20..40).contains(&panel), "the card {card}, the panel {panel}");
        assert_eq!(painted(None), (0, 0), "no waiting screen: black");
    }
}
