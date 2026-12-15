//! The waiting screen of a copy that runs its screens only (SoftPresenter Room): what a room's
//! TV shows while nothing is on it. The room's name, a code a phone scans to run the screen (or
//! the figures to type at the main computer, or why no phone can join), and the mark.
//!
//! It is a scene like any slide's, so every painter draws it: filled rectangles, one rounded
//! slab, a circle, text in SoftPresenter Sans laid out by the slides' own text layout
//! ([`crate::scene::lay_out`], drawn by [`crate::scene::draw_text_box`]), and the code's
//! modules. Unlike a slide it is laid out for the screen's own size, not for a 16:9 slide
//! fitted inside it.
//!
//! # The grid
//!
//! Every number is a fraction of the screen's height (the unit). A screen at least 1.6 times as
//! wide as it is tall takes the wide numbers, a narrower one the 4:3 numbers; a screen narrower
//! than 4:3 (a 5:4 one, one standing on its side) is laid out as a 4:3 one as wide as it is,
//! in the middle of its height, the dark half and the band running from top to bottom.
//!
//! - The band is the right half of the screen, and the code is centred in it.
//! - The code's modules are whole pixels, so the code is a little smaller than its box and is
//!   centred in it (to the pixel). The code's own edges are the grid's lines: the top line (the
//!   caption's capitals hang from it), the bottom line (the small lines on the dark half stand
//!   on it, and the room's name right over them) and the band's left edge for text.
//! - The foot line, a row under the code, has the mark at the left and one line on the band.
//!
//! Text is made smaller in steps of a thousandth of the unit, from its size to its floor, until
//! it fits its box on no more lines than it may take; it wraps inside its box, left-aligned.
//! A letter's own ink is not put on the edge: the text layout gives no glyph's bounds, so a
//! bold capital stands its side bearing to the right of its edge.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use parley::{Layout, PositionedLayoutItem};
use sp_model::{Align, BoxStyle, Rgba, Scaling, SlideRect, VAlign};
use vello::Scene;
use vello::kurbo::{Affine, BezPath, Circle, Rect, RoundedRect};
use vello::peniko::{Color, Fill};

use crate::Fonts;
use crate::scene::{Ink, draw_text_box, lay_out, lay_out_within};

const BACKGROUND: Rgba = Rgba::rgb(0x0C, 0x0C, 0x0C);
const INK: Rgba = Rgba::rgb(0xF3, 0xF3, 0xEF);
const DIM: Rgba = Rgba::rgb(0xB9, 0xB9, 0xB2);
const FAINT: Rgba = Rgba::rgb(0x8F, 0x8F, 0x88);
const PAPER: Rgba = Rgba::rgb(0xF3, 0xF3, 0xEF);
const DARK: Rgba = Rgba::rgb(0x11, 0x11, 0x11);
const MID: Rgba = Rgba::rgb(0x55, 0x55, 0x4F);
const SIGNAL: Rgba = Rgba::rgb(0xFF, 0x4A, 0x1A);

/// The words beside the mark: the product's name, the same in every language.
const MARK_WORDS: &str = "SoftPresenter Room";

/// The modules of the code the Ready screen shows when none has been shown yet (a version 3
/// code's), for the grid of the screens without a code.
pub const WAITING_MODULES: usize = 29;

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
    /// A phone can join: the code to scan, what to do under it, the line about the network and,
    /// while a phone's browser warns about the page, the line about that.
    Ready { code: WaitingCode, what_to_do: String, wifi: String, warning: Option<String> },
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
    pub state: WaitingState,
    /// How many modules across the code last shown was ([`WAITING_MODULES`] if none was): a
    /// screen without a code keeps that code's lines, so nothing moves when the code gives way.
    pub last_modules: usize,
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
}

impl Waiting {
    pub fn new(words: WaitingWords) -> Waiting {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Waiting { id: NEXT.fetch_add(1, Ordering::Relaxed), words, made: Mutex::new(Vec::new()) }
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
        let mut made = self.made.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, scene)) = made.iter().find(|(size, _)| *size == (w, h)) {
            return scene.clone();
        }
        // Only the bundled fonts: the same letters on every computer, and no font is looked for.
        let mut scene = Scene::new();
        compose(&self.words, w, h, &mut Fonts::bundled_only(), Some(&mut scene));
        // A screen has few sizes (its window's, the preview's); a window dragged through many
        // keeps only the last few.
        if made.len() >= 6 {
            made.remove(0);
        }
        made.push(((w, h), scene.clone()));
        scene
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
    /// The left margin of the dark half: where its text starts.
    pub margin: f64,
    /// How wide the dark half's text may be.
    pub text_width: f64,
    /// The band's left edge: the middle of the screen.
    pub band_left: f64,
    /// The code's box: its left and top edges and its size.
    pub box_left: f64,
    pub box_top: f64,
    pub box_size: f64,
    /// How many modules the code is across, and one module's size.
    pub modules: usize,
    pub module: f64,
    /// The code itself, whole modules centred in its box: its left and top edges and its size.
    /// Its top is the top line, its bottom the bottom line, its left the band's edge for text.
    pub code_left: f64,
    pub code_top: f64,
    pub code_size: f64,
    /// The foot line: the middle of the mark, and of the line under the code.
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

/// The grid for a screen `w` by `h` pixels and a code `modules` across.
pub fn waiting_grid(w: u32, h: u32, modules: usize) -> WaitingGrid {
    let (w, h) = (f64::from(w.max(1)), f64::from(h.max(1)));
    let wide = w / h >= 1.6;
    // Narrower than 4:3: a 4:3 screen as wide as this one, in the middle of its height.
    let unit = if w * 3.0 >= h * 4.0 { h } else { w * 3.0 / 4.0 };
    let down = ((h - unit) / 2.0).round();
    let across = w / unit;
    let px = |part: f64| (part * unit).round();
    let margin = 0.05 * across;
    let band = across / 2.0;
    let (size, top, foot, gutter) = if wide { (0.62, 0.11, 0.865, 0.07) } else { (0.48, 0.13, 0.80, 0.05) };
    let box_size = px(size);
    let modules = modules.clamp(21, 177);
    let module = (box_size / modules as f64).floor().max(1.0);
    let code_size = module * modules as f64;
    let inset = ((box_size - code_size) / 2.0).floor();
    let (box_left, box_top) = (px(band + (band - size) / 2.0), down + px(top));
    WaitingGrid {
        wide,
        unit,
        down,
        margin: px(margin),
        text_width: px(band - margin - gutter),
        band_left: px(band),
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
    Mark,
    WhatToDo,
    Wifi,
    Warning,
    Caption,
    Figures,
    Expiry,
    Line,
    Headline,
}

/// A text as it was laid out, in pixels: the size it came to (a fraction of the unit), how many
/// lines it took, whether it fits its box at that size, the room its lines take (their own
/// height, the space between lines with them), and where its first line's capitals' tops and
/// its last line's baseline lie.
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
    pub last_baseline: f64,
}

/// The waiting screen laid out for a size: its grid, its texts, and the rectangles of the band
/// (left, top, right, bottom), the code and the mark's slab, where it has them.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitingLaid {
    pub grid: WaitingGrid,
    pub texts: Vec<WaitingText>,
    pub band: Option<[f64; 4]>,
    pub code: Option<[f64; 4]>,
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
    /// Its lines' bottom on the box's bottom.
    Bottom,
    /// In the middle of the box.
    Middle,
    /// Its first line's capitals' tops on this line.
    CapitalsOn(f64),
    /// Its last line's baseline on this line.
    BaselineOn(f64),
}

/// A text to lay out: its box in pixels, its size and floor as fractions of the unit.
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
    colour: Rgba,
    lines: usize,
    line_height: f32,
    stand: Stand,
}

fn colour(c: Rgba) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

/// The look of a text of the waiting screen: SoftPresenter Sans, left-aligned from the top of
/// its box, at the size given and no other, with nothing a slide's box may add.
fn look(bold: bool, fill: Rgba, line_height: f32, size: f32) -> BoxStyle {
    BoxStyle {
        role: sp_model::Role("room".to_owned()),
        name: None,
        rect: SlideRect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 },
        font_family: sp_model::DEFAULT_FONT_FAMILY.to_owned(),
        weight: if bold { 700 } else { 400 },
        italic: false,
        size,
        min_size: size,
        fill,
        background: None,
        background_gradient: None,
        align: Align::Left,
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
        line_height,
        letter_spacing: 0.0,
        margins: [0.0; 4],
        line_fill: sp_model::LineFill::default(),
        list: sp_model::ListStyle::None,
        scroll: sp_model::Scroll::None,
        paragraph_spacing: 0.0,
        baseline: 0.0,
        gradient: sp_model::Gradient::default(),
    }
}

/// How far a size goes down at each try, as a fraction of the unit.
const STEP: f64 = 0.001;

/// Lays a text out at its size, or at the largest size down to its floor at which it fits its
/// box on no more lines than it may take: the layout, the size (a fraction of the unit) and
/// whether it fits. A text of one line is never wrapped.
fn fitted(fonts: &mut Fonts, words: &Words, unit: f64) -> (Layout<Ink>, f64, bool) {
    let mut size = words.size.max(words.floor);
    loop {
        let letters = (size * unit) as f32;
        let style = look(words.bold, words.colour, words.line_height, letters);
        let layout = if words.lines <= 1 {
            lay_out_within(fonts, words.text, &[], &style, letters, None)
        } else {
            lay_out(fonts, words.text, &[], &style, letters, words.width as f32)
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
    let (layout, size, fits) = fitted(fonts, words, unit);
    let letters = (size * unit) as f32;
    let (first, last) = (layout.lines().next()?.metrics().to_owned(), layout.lines().last()?.metrics().to_owned());
    let block = f64::from(layout.height());
    let capitals = capitals(&layout, letters);
    let top = match words.stand {
        Stand::Bottom => words.top + words.height - block,
        Stand::Middle => words.top + (words.height - block) / 2.0,
        Stand::CapitalsOn(line) => line - (f64::from(first.baseline) - capitals),
        Stand::BaselineOn(line) => line - f64::from(last.baseline),
    };
    let (mut from, mut to) = (f64::MAX, f64::MIN);
    for line in layout.lines() {
        let metrics = line.metrics();
        from = from.min(f64::from(metrics.offset));
        // (Not the space a wrapped line ends with.)
        to = to.max(f64::from(metrics.offset + metrics.advance - metrics.hanging_advance));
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
        last_baseline: top + f64::from(last.baseline),
    };
    if let Some(scene) = scene {
        // Drawn as a slide's box is, at the size it came to: the box as wide as the text was
        // wrapped at (one line: wider than the line, so it is never wrapped here either).
        let width = if words.lines <= 1 { words.width.max(f64::from(layout.width())) + 2.0 } else { words.width };
        let rect = SlideRect { x: words.left as f32, y: top as f32, w: width as f32, h: block.max(1.0) as f32 };
        let style = look(words.bold, words.colour, words.line_height, letters);
        draw_text_box(scene, fonts, Affine::IDENTITY, (words.text, &[]), &style, rect, 0.0, None);
    }
    Some(laid)
}

/// The code's dark modules as one outline: each row's runs of dark modules, a rectangle each,
/// on whole pixels.
fn modules_path(code: &WaitingCode, grid: &WaitingGrid) -> BezPath {
    let mut path = BezPath::new();
    let m = grid.module;
    for row in 0..code.modules() {
        let y = grid.code_top + row as f64 * m;
        let mut column = 0;
        while column < code.modules() {
            if !code.dark(column, row) {
                column += 1;
                continue;
            }
            let start = column;
            while column < code.modules() && code.dark(column, row) {
                column += 1;
            }
            let (x0, x1) = (grid.code_left + start as f64 * m, grid.code_left + column as f64 * m);
            path.move_to((x0, y));
            path.line_to((x1, y));
            path.line_to((x1, y + m));
            path.line_to((x0, y + m));
            path.close_path();
        }
    }
    path
}

/// Lays the whole screen out and, with a scene, draws it.
fn compose(words: &WaitingWords, w: u32, h: u32, fonts: &mut Fonts, mut scene: Option<&mut Scene>) -> WaitingLaid {
    let grid = waiting_grid(w, h, words.grid_modules());
    let (wide, px) = (grid.wide, |part: f64| grid.px(part));
    let (screen_w, screen_h) = (f64::from(w), f64::from(h));
    let on_band = !matches!(words.state, WaitingState::Notice { .. });
    // The dark half's text is as wide as the half leaves it; with no band, as the screen does.
    let text_width = if on_band { grid.text_width } else { screen_w - 2.0 * grid.margin };
    let band = on_band.then_some([grid.band_left, 0.0, screen_w, screen_h]);
    if let Some(scene) = scene.as_deref_mut() {
        let whole = Rect::new(0.0, 0.0, screen_w, screen_h);
        scene.fill(Fill::NonZero, Affine::IDENTITY, colour(BACKGROUND), None, &whole);
        if let Some([x0, y0, x1, y1]) = band {
            scene.fill(Fill::NonZero, Affine::IDENTITY, colour(PAPER), None, &Rect::new(x0, y0, x1, y1));
        }
    }
    let mut texts = Vec::new();
    let mut put = |scene: Option<&mut Scene>, spec: Words| {
        texts.extend(place(scene, fonts, &spec, grid.unit));
    };
    // The top line as a fraction of the unit, and the bottom line, the code's box's edges.
    let (top, size) = if wide { (0.11, 0.62) } else { (0.13, 0.48) };
    let bottom = top + size;
    // How far above its box's bottom edge the code's own bottom edge is: what stands on the
    // bottom line stands that much higher than its box says.
    let lift = grid.y(bottom) - grid.bottom_line();
    // A small line standing on the bottom line, or over the one that does: its box's top and
    // height as fractions of the unit.
    let standing = |part, text, y: f64, height: f64, size, floor, bold, colour, lines, line_height| Words {
        part,
        text,
        left: grid.margin,
        top: grid.y(y),
        width: text_width,
        height: px(height),
        size,
        floor,
        bold,
        colour,
        lines,
        line_height,
        stand: Stand::BaselineOn(grid.y(y + height) - lift),
    };
    // The one line on the band, under the code: in the middle of its row, on the code's left.
    let under_code = |part, text, size, floor, bold, colour| Words {
        part,
        text,
        left: grid.code_left,
        top: grid.y(if wide { 0.865 - 0.065 } else { 0.80 - 0.1 }),
        width: grid.box_size,
        height: px(if wide { 0.13 } else { 0.2 }),
        size,
        floor,
        bold,
        colour,
        lines: if wide { 2 } else { 3 },
        line_height: 1.15,
        stand: Stand::Middle,
    };
    // Where the lines under the name start: the name's box ends a little above them.
    let lines_top;
    let mut code_at = None;
    match &words.state {
        WaitingState::Ready { code, what_to_do, wifi, warning } => {
            if let Some(scene) = scene.as_deref_mut() {
                let path = modules_path(code, &grid);
                scene.fill(Fill::NonZero, Affine::IDENTITY, Color::BLACK, None, &path);
            }
            code_at =
                Some([grid.code_left, grid.code_top, grid.code_left + grid.code_size, grid.code_top + grid.code_size]);
            let small = if wide { 2 } else { 3 };
            put(
                scene.as_deref_mut(),
                under_code(WaitingPart::WhatToDo, what_to_do, if wide { 0.054 } else { 0.045 }, 0.034, true, DARK),
            );
            let wifi_height = if wide { 0.11 } else { 0.12 };
            match warning {
                Some(warning) => {
                    let height = 0.13;
                    put(
                        scene.as_deref_mut(),
                        standing(
                            WaitingPart::Warning,
                            warning,
                            bottom - height,
                            height,
                            0.034,
                            0.024,
                            false,
                            FAINT,
                            3,
                            1.25,
                        ),
                    );
                    lines_top = bottom - wifi_height - (height + 0.02);
                }
                None => lines_top = bottom - wifi_height,
            }
            put(
                scene.as_deref_mut(),
                standing(WaitingPart::Wifi, wifi, lines_top, wifi_height, 0.04, 0.028, false, DIM, small, 1.25),
            );
        }
        WaitingState::Attaching { line, caption, figures, expiry } => {
            put(
                scene.as_deref_mut(),
                Words {
                    part: WaitingPart::Caption,
                    text: caption,
                    left: grid.code_left,
                    top: grid.y(top),
                    width: grid.box_size,
                    height: px(0.06),
                    size: 0.04,
                    floor: 0.028,
                    bold: false,
                    colour: MID,
                    lines: 1,
                    line_height: 1.15,
                    stand: Stand::CapitalsOn(grid.code_top),
                },
            );
            put(
                scene.as_deref_mut(),
                Words {
                    part: WaitingPart::Figures,
                    text: figures,
                    left: grid.code_left,
                    top: grid.y(top + size / 2.0 - 0.12),
                    width: grid.box_size,
                    height: px(0.24),
                    size: if wide { 0.18 } else { 0.14 },
                    floor: 0.12,
                    bold: true,
                    colour: DARK,
                    lines: 1,
                    line_height: 1.15,
                    stand: Stand::Middle,
                },
            );
            put(
                scene.as_deref_mut(),
                under_code(WaitingPart::Expiry, expiry, if wide { 0.04 } else { 0.036 }, 0.026, false, MID),
            );
            lines_top = bottom - 0.18;
            put(
                scene.as_deref_mut(),
                standing(WaitingPart::Line, line, lines_top, 0.18, 0.045, 0.03, false, INK, 3, 1.2),
            );
        }
        WaitingState::Notice { headline, line } => {
            let (line_height, headline_height) = if wide { (0.06, 0.1) } else { (0.11, 0.15) };
            let lines = if wide { 1 } else { 2 };
            put(
                scene.as_deref_mut(),
                standing(
                    WaitingPart::Line,
                    line,
                    bottom - line_height,
                    line_height,
                    0.042,
                    0.03,
                    false,
                    DIM,
                    lines,
                    1.25,
                ),
            );
            lines_top = bottom - headline_height - (line_height + 0.02);
            let size = if wide { 0.07 } else { 0.06 };
            put(
                scene.as_deref_mut(),
                standing(
                    WaitingPart::Headline,
                    headline,
                    lines_top,
                    headline_height,
                    size,
                    0.045,
                    true,
                    INK,
                    lines,
                    1.15,
                ),
            );
        }
    }
    // The room's name stands right over the small lines: its box runs from the top line down
    // to a little above them, and the name is at the bottom of it.
    put(
        scene.as_deref_mut(),
        Words {
            part: WaitingPart::Name,
            text: &words.name,
            left: grid.margin,
            top: grid.y(top),
            width: text_width,
            height: (grid.y(lines_top - 0.035) - grid.y(top)).max(1.0),
            size: if wide { 0.11 } else { 0.075 },
            floor: if wide { 0.058 } else { 0.045 },
            bold: true,
            colour: INK,
            lines: if wide { 3 } else { 4 },
            line_height: 1.08,
            stand: Stand::Bottom,
        },
    );
    // The mark, in the same place on every screen: the slab with its dot, in the middle of the
    // foot line, and the product's name beside it.
    let (slab_w, slab_h) = (px(0.048), px(0.03));
    let slab_top = grid.foot - px(0.015);
    let slab = [grid.margin, slab_top, grid.margin + slab_w, slab_top + slab_h];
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
            part: WaitingPart::Mark,
            text: MARK_WORDS,
            left: mark_left,
            top: slab_top,
            width: (grid.band_left - mark_left).max(1.0),
            height: slab_h,
            size: 0.026,
            floor: 0.026,
            bold: false,
            colour: FAINT,
            lines: 1,
            line_height: 1.0,
            stand: Stand::Middle,
        },
    );
    WaitingLaid { grid, texts, band, code: code_at, slab }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(u32, u32); 4] = [(1920, 1080), (3840, 2160), (1024, 768), (1080, 1920)];

    /// The words of every screen in a language, as the design's drafts have them.
    struct Said {
        what_to_do: &'static str,
        wifi: &'static str,
        warning: &'static str,
        off: [&'static str; 2],
        no_network: [&'static str; 2],
        attach: [&'static str; 3],
        names: [&'static str; 2],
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
        },
    ];

    /// A code of a size with a pattern of its own: every third module dark, and its corners.
    fn code(modules: usize) -> WaitingCode {
        let dark = (0..modules * modules).map(|at| at % 3 == 0 || at < 7 || at >= modules * modules - 7).collect();
        WaitingCode::new(modules, dark).expect("a code")
    }

    /// Every screen in a language with a name: Ready, Ready with the warning, off, no network,
    /// attaching.
    fn screens(said: &Said, name: &str) -> Vec<WaitingWords> {
        let ready = |warning: Option<&str>| WaitingState::Ready {
            code: code(33),
            what_to_do: said.what_to_do.to_owned(),
            wifi: said.wifi.to_owned(),
            warning: warning.map(str::to_owned),
        };
        let notice =
            |[headline, line]: [&str; 2]| WaitingState::Notice { headline: headline.to_owned(), line: line.to_owned() };
        let [line, caption, expiry] = said.attach;
        let attaching = WaitingState::Attaching {
            line: line.to_owned(),
            caption: caption.to_owned(),
            figures: "482 917".to_owned(),
            expiry: expiry.to_owned(),
        };
        [ready(None), ready(Some(said.warning)), notice(said.off), notice(said.no_network), attaching]
            .into_iter()
            .map(|state| WaitingWords { name: name.to_owned(), state, last_modules: 33 })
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

    /// Where a text's letters are, from its capitals' tops to its last baseline.
    fn letters(text: &WaitingText) -> [f64; 4] {
        [text.left, text.capitals_top, text.right, text.last_baseline]
    }

    fn overlap(one: [f64; 4], other: [f64; 4]) -> bool {
        one[0] < other[2] && other[0] < one[2] && one[1] < other[3] && other[1] < one[3]
    }

    fn room(text: &WaitingText) -> [f64; 4] {
        [text.left, text.top, text.right, text.bottom]
    }

    #[test]
    fn the_codes_modules_are_whole_pixels_as_the_designs_table_has_them() {
        // Screen, the box, then for versions 3, 4 and 5: a module's pixels and the code's.
        let table = [
            ((1920, 1080), 670.0, [(23.0, 667.0), (20.0, 660.0), (18.0, 666.0)]),
            ((3840, 2160), 1339.0, [(46.0, 1334.0), (40.0, 1320.0), (36.0, 1332.0)]),
            ((1024, 768), 369.0, [(12.0, 348.0), (11.0, 363.0), (9.0, 333.0)]),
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
            }
        }
    }

    #[test]
    fn the_grids_lines_are_where_the_design_puts_them() {
        // 16:9: the band is the right half, the code's box 0.62 of the height, centred in it.
        let grid = waiting_grid(1920, 1080, 29);
        assert!(grid.wide);
        assert_eq!((grid.margin, grid.band_left, grid.text_width), (96.0, 960.0, 788.0));
        assert_eq!((grid.box_left, grid.box_top, grid.box_size), (1105.0, 119.0, 670.0));
        assert_eq!(grid.foot, 934.0);
        // The lines are the code's own edges: within a pixel of the box's edge and the inset
        // (a version 3 code's is a pixel and a half) as the design works them out.
        for (line, designed) in [
            (grid.code_top, 0.11 * 1080.0 + 1.5),
            (grid.bottom_line(), 0.73 * 1080.0 - 1.5),
            (grid.code_left, 1.0233 * 1080.0 + 1.5),
        ] {
            assert!((line - designed).abs() < 1.0, "{line} for {designed}");
        }
        // 4K is the same picture twice the size.
        let large = waiting_grid(3840, 2160, 29);
        assert_eq!((large.margin, large.band_left, large.box_size), (192.0, 1920.0, 1339.0));
        // 4:3 takes its own numbers.
        let grid = waiting_grid(1024, 768, 29);
        assert!(!grid.wide);
        assert_eq!((grid.margin, grid.band_left, grid.text_width), (51.0, 512.0, 422.0));
        assert_eq!((grid.box_left, grid.box_top, grid.box_size, grid.foot), (584.0, 100.0, 369.0, 614.0));
        // 16:10 is wide, 3:2 is not; both are laid out for their own width.
        assert!(waiting_grid(1920, 1200, 29).wide && !waiting_grid(1500, 1000, 29).wide);
        assert_eq!(waiting_grid(1920, 1200, 29).band_left, 960.0);
        // A screen on its side is a 4:3 one as wide as it is, in the middle of its height.
        let tall = waiting_grid(1080, 1920, 29);
        assert!(!tall.wide);
        assert_eq!((tall.unit, tall.down, tall.band_left), (810.0, 555.0, 540.0));
        assert_eq!(tall.box_top, 555.0 + (0.13f64 * 810.0).round());
    }

    #[test]
    fn nothing_overlaps_and_all_text_keeps_clear_of_the_edges_at_every_size_in_every_language() {
        for (w, h) in SIZES {
            for words in every_screen() {
                let laid = waiting_laid(&words, w, h);
                let about = format!("{w}x{h} {:?} {}", words.name, said_of(&words.state));
                let (screen_w, screen_h) = (f64::from(w), f64::from(h));
                for text in &laid.texts {
                    assert!(text.fits, "{:?} is cut at its floor: {about}", text.part);
                    assert!(text.left >= 0.05 * screen_w - 0.5, "{:?} left of the margin: {about}", text.part);
                    assert!(text.right <= 0.95 * screen_w + 0.5, "{:?} right of the margin: {about}", text.part);
                    assert!(text.top >= 0.06 * screen_h - 0.5, "{:?} above the margin: {about}", text.part);
                    assert!(text.bottom <= 0.94 * screen_h + 0.5, "{:?} under the margin: {about}", text.part);
                }
                // No two texts overlap, nor a text and the code or the mark's slab.
                let mut rooms: Vec<(String, [f64; 4])> =
                    laid.texts.iter().map(|text| (format!("{:?}", text.part), room(text))).collect();
                rooms.extend(laid.code.map(|code| ("the code".to_owned(), code)));
                rooms.push(("the slab".to_owned(), laid.slab));
                for (at, (one, first)) in rooms.iter().enumerate() {
                    for (other, second) in &rooms[at + 1..] {
                        assert!(!overlap(*first, *second), "{one} and {other} overlap: {about}");
                    }
                }
                // The dark half's text stays on the dark half, the band's on the band.
                if let Some(band) = laid.band {
                    for text in &laid.texts {
                        let on_band = matches!(
                            text.part,
                            WaitingPart::WhatToDo | WaitingPart::Caption | WaitingPart::Figures | WaitingPart::Expiry
                        );
                        assert!(
                            if on_band { text.left >= band[0] } else { text.right <= band[0] },
                            "{:?}: {about}",
                            text.part
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_code_keeps_four_clear_modules_on_the_band_even_on_a_tv_that_crops_its_edges() {
        for (w, h) in SIZES {
            for modules in [29, 33, 37] {
                for words in every_screen() {
                    let WaitingState::Ready { what_to_do, wifi, warning, .. } = words.state.clone() else { continue };
                    let state = WaitingState::Ready { code: code(modules), what_to_do, wifi, warning };
                    let laid = waiting_laid(&WaitingWords { state, ..words }, w, h);
                    let (band, code) = (laid.band.expect("a band"), laid.code.expect("a code"));
                    let quiet = 4.0 * laid.grid.module;
                    let clear = [code[0] - quiet, code[1] - quiet, code[2] + quiet, code[3] + quiet];
                    // On the band, inside a screen with 2.5% cropped from every edge.
                    let (crop_x, crop_y) = (0.025 * f64::from(w), 0.025 * f64::from(h));
                    assert!(clear[0] >= band[0] && clear[2] <= f64::from(w) - crop_x, "{w}x{h} {modules}: across");
                    assert!(clear[1] >= crop_y && clear[3] <= f64::from(h) - crop_y, "{w}x{h} {modules}: down");
                    for text in &laid.texts {
                        assert!(!overlap(clear, letters(text)), "{w}x{h} {modules}: {:?} in the quiet zone", text.part);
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
                // What stands on the bottom line has its last baseline on it.
                let standing = match &words.state {
                    WaitingState::Ready { warning: Some(_), .. } => WaitingPart::Warning,
                    WaitingState::Ready { .. } => WaitingPart::Wifi,
                    _ => WaitingPart::Line,
                };
                let stands = of(standing).expect("a line on the bottom line");
                assert!(near(stands.last_baseline, grid.bottom_line()), "{about}: {stands:?}");
                assert!(near(stands.left, grid.margin), "{about}: on the left margin");
                // The name is over the lines, under the top line, on the same margin.
                let name = of(WaitingPart::Name).expect("the name");
                assert!(near(name.left, grid.margin) && name.capitals_top >= grid.box_top, "{about}: {name:?}");
                assert!(name.bottom <= stands.top + 0.5, "{about}: the name over the lines");
                // The band's texts start on the code's left edge; the caption hangs from the top.
                for part in [WaitingPart::WhatToDo, WaitingPart::Caption, WaitingPart::Figures, WaitingPart::Expiry] {
                    if let Some(text) = of(part) {
                        assert!(near(text.left, grid.code_left), "{about}: {part:?} on the code's edge");
                    }
                }
                if let Some(caption) = of(WaitingPart::Caption) {
                    assert!(near(caption.capitals_top, grid.code_top), "{about}: {caption:?}");
                }
                // The mark and the line under the code share the foot line.
                let mark = of(WaitingPart::Mark).expect("the mark's words");
                assert!(
                    ((laid.slab[1] + laid.slab[3]) / 2.0 - grid.foot).abs() <= 1.0 && near(laid.slab[0], grid.margin)
                );
                assert!(((mark.top + mark.bottom) / 2.0 - grid.foot).abs() <= 1.0, "{about}: {mark:?}");
                if let Some(text) = of(WaitingPart::WhatToDo).or(of(WaitingPart::Expiry)) {
                    assert!(((text.top + text.bottom) / 2.0 - grid.foot).abs() <= 1.5, "{about}: {text:?}");
                }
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
        assert_eq!((short.size, short.lines), (0.11, 1));
        // A name of several words wraps inside its box, on no more lines than it may take.
        let wrapped = name_of("Fellowship Hall, Lower Level (South End)");
        assert!(wrapped.lines > 1 && wrapped.lines <= 3 && wrapped.fits, "{wrapped:?}");
        // One long word can't wrap: it is made smaller until it fits, never under its floor.
        let long = name_of("Untergeschossraum");
        assert!(long.size < 0.11 && long.size >= 0.058 && long.lines == 1 && long.fits, "{long:?}");
        let longest = name_of("GemeinschaftsraumuntergeschossGemeinschaft");
        assert!(longest.size == 0.058 && !longest.fits, "{longest:?}");
        // All stand on the same line: the name grows upwards.
        for name in [wrapped, long] {
            // (To the pixel: the layout puts each line on a whole one.)
            assert!((short.bottom - name.bottom).abs() < 1.0, "{name:?}");
        }
        assert!(wrapped.top < short.top);
    }

    #[test]
    fn the_scene_draws_the_code_it_is_given_and_is_kept_for_its_size() {
        let said = &SAID[0];
        let ready = |code: WaitingCode| WaitingWords {
            name: "Hall".to_owned(),
            state: WaitingState::Ready {
                code,
                what_to_do: said.what_to_do.to_owned(),
                wifi: said.wifi.to_owned(),
                warning: None,
            },
            last_modules: WAITING_MODULES,
        };
        let one = Waiting::new(ready(code(29)));
        let mut other_code: Vec<bool> = (0..29 * 29).map(|at| at % 3 == 0).collect();
        other_code[5] = true;
        let other = Waiting::new(ready(WaitingCode::new(29, other_code).expect("a code")));
        assert_ne!(one.id(), other.id());
        let drawn = |waiting: &Waiting| waiting.scene(640, 360).encoding().path_data.clone();
        assert_eq!(drawn(&one), drawn(&one), "the same scene again");
        assert_ne!(drawn(&one), drawn(&other), "another code, another picture");
        assert!(WaitingCode::new(29, vec![true; 5]).is_none() && WaitingCode::new(20, vec![true; 400]).is_none());
    }

    /// The way a screen draws it: as a layer under everything (`Layers::waiting`), through the
    /// same `build_layers` as a slide. Painted on the processor, the band is light and the
    /// rest dark; without it the picture is black.
    #[test]
    fn the_layers_draw_the_waiting_screen() {
        use crate::{Fonts, Layers, ProcessorPainter, build_layers};
        let attaching = |words: &WaitingWords| matches!(words.state, WaitingState::Attaching { .. });
        let waiting =
            Waiting::new(screens(&SAID[0], "Hall").into_iter().find(attaching).expect("a screen with a band"));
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
                waiting,
            }
        }
        let mut painted = |waiting: Option<&Waiting>| {
            let scene = build_layers(&mut fonts, &layers(waiting), &theme, w, h).scene;
            let pixels = ProcessorPainter::new().paint(&scene, w, h, false, &[]).expect("painted").to_vec();
            let at = |x: usize, y: usize| pixels[(y * w as usize + x) * 4];
            (at(500, 250), at(100, 30))
        };
        let (band, dark) = painted(Some(&waiting));
        assert!(band > 200 && dark < 40, "the band {band}, the dark half {dark}");
        assert_eq!(painted(None), (0, 0), "no waiting screen: black");
    }
}
