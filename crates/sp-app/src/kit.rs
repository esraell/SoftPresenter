//! The dashboard's kit: the few parts the right column and the top bar are made of, drawn as a
//! piece of equipment. Every control is one of four things.
//!
//! - **Panel**: the matte surface. It carries no meaning; nothing here draws it.
//! - **Key**: a raised cap ([`key`], with a [`Key`] for its look). A momentary key goes down
//!   under the press and springs back; a latching key stays down while it is the one in use
//!   ([`Key::held`]). Top bar keys and worded action keys stay in place ([`bar_key`], [`worded_key`]).
//! - **Lamp**: a small round light in a dark socket ([`lamp`]). Orange is on screen, green is
//!   running or an output switched on.
//! - **Window**: a black recess for anything read or typed ([`window`], [`text_field`]).
//!
//! Built from those: the card plate with its fold ([`Card`], [`fold_row`]), the OFF/ON pair
//! ([`off_on`]), a choice that opens the app's own menu ([`choice`], [`menu`], [`menu_row`]),
//! a page with its heading that stays put and its fades ([`page`], [`heading`],
//! [`under_heading`]), and three small rules: how keys wrap when a name doesn't fit
//! ([`wrap_keys`]), how a name shrinks ([`fitting_size`]) and what a new thing is called
//! ([`fresh_name`]).
//!
//! **Nothing here is new to the toolkit**: a key is `ui.interact` and the painter, a menu is
//! egui's own pop-up, a field is egui's `TextEdit`.
//!
//! **Keys and lamps keep their own state.** The window is drawn afresh every frame, so a lamp
//! can only fade, and a key only spring back, from a value kept between frames: a lit amount
//! and a pressed amount, by the control's `egui::Id` ([`Glide`]). Give each key and lamp an id
//! that stays the same while the thing it stands for does (its item's id, not its place in a
//! list). The window is drawn again only while one of them is moving.
//!
//! **A kit widget returns its bare `Response`.** The caller adds what it says
//! (`quick_help::Hint`) and reads it through `studio::clicked_by_pointer` when it changes what
//! the screens show.
//!
//! [`sample_page`] draws one of each, for a picture (`SOFTPRESENTER_LIVE_TAB=kit`).

use egui::epaint::{BandPoint, BandShape};
use egui::{Align2, Color32, CornerRadius, FontId, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2};

use crate::icons::{self, Icon};
use crate::studio::{
    BUTTON, BUTTON_HOVER, KEY_EDGE, PANEL, READY, SELECTED, TALLY, TEXT, TEXT_DIM, TEXT_FAINT, fixed_semibold,
    paint_spaced, spaced,
};

/// A key's face, and the same under the pointer.
pub const KEY: Color32 = BUTTON;
pub const KEY_HI: Color32 = BUTTON_HOVER;
/// A latching key in use.
pub const SEL: Color32 = SELECTED;
/// On screen, and nothing else.
pub const HOT: Color32 = TALLY;
/// Running, or an output switched on.
pub const OK: Color32 = READY;
/// A lamp's socket, dark.
pub const SOCKET: Color32 = Color32::from_rgb(0x0c, 0x0c, 0x0c);
/// A window: what is read or typed.
pub const WINDOW: Color32 = Color32::from_rgb(0x07, 0x07, 0x07);
/// A card's plate, from its top to its foot, and the same under the pointer.
pub const PLATE: [Color32; 2] = [Color32::from_rgb(0x27, 0x27, 0x27), Color32::from_rgb(0x22, 0x22, 0x22)];
pub const PLATE_HI: [Color32; 2] = [Color32::from_rgb(0x2b, 0x2b, 0x2b), Color32::from_rgb(0x25, 0x25, 0x25)];
/// A sliding switch's cap (Service, Bible, Edit; Audience, Stage), from its top to its foot.
pub const CAP: [Color32; 2] = [Color32::from_rgb(0x45, 0x45, 0x45), Color32::from_rgb(0x39, 0x39, 0x39)];
/// A menu's plate.
pub const MENU: Color32 = Color32::from_rgb(0x27, 0x27, 0x27);

/// A card's corner, and its least height: every card is as tall, "like a 1u rack unit".
pub const CARD_CORNER: f32 = 10.0;
pub const CARD_TALL: f32 = 48.0;
/// The room between a page's cards.
pub const CARD_APART: f32 = 7.0;
/// A page's heading row, the same on every tab, and a later heading down the page.
pub const HEADING: f32 = 36.0;
pub const SUBHEADING: f32 = 28.0;
/// A fold's field, and the width of the caption before it.
pub const FIELD: f32 = 28.0;
pub const CAPTION: f32 = 62.0;
/// An OFF or ON key.
pub const ROCKER: f32 = 26.0;

// ───────────────────────────── what moves, and how fast ─────────────────────────────

/// How long a lamp takes to light, and to die away: every lamp but the screens'.
pub const LAMP_ON: f32 = 0.11;
pub const LAMP_OFF: f32 = 0.42;
/// A lamp that speaks for the screens is never slower than this, however long the transition:
/// past it a lamp half lit would leave a key press looking unanswered.
pub const LAMP_MAX: f32 = 2.0;
/// A key goes down in this long and springs back in that.
pub const PRESS_DOWN: f32 = 0.04;
pub const PRESS_BACK: f32 = 0.16;
/// A fold grows down over this long. It closes at once.
pub const FOLD_GROWS: f32 = 0.16;

/// How a lamp gets from dark to lit and back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    /// Lights in [`LAMP_ON`] and dies away over [`LAMP_OFF`]: tab keys, cards, outputs, Notices.
    Lamp,
    /// Follows the transition in use, the same on and off, in a straight line: the layer keys,
    /// Clear All, the lamp and the ring of the preview. Built with [`Pace::screens`].
    Screens(f32),
}

impl Pace {
    /// The pace of the lamps that speak for the screens, from how long the transition in use
    /// takes (nothing for a cut): never slower than [`LAMP_MAX`].
    pub fn screens(transition_seconds: f32) -> Pace {
        // A length that is no number (a transition read wrongly) counts as none.
        let seconds = if transition_seconds.is_finite() { transition_seconds } else { 0.0 };
        Pace::Screens(seconds.clamp(0.0, LAMP_MAX))
    }

    /// How long a change to `lit` takes, and how it eases.
    fn of(self, lit: bool) -> (f32, Ease) {
        match (self, lit) {
            (Pace::Lamp, true) => (LAMP_ON, Ease::In),
            (Pace::Lamp, false) => (LAMP_OFF, Ease::Out),
            (Pace::Screens(seconds), _) => (seconds, Ease::Linear),
        }
    }
}

/// How a value gets from one end to the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Linear,
    /// Slow, then fast (CSS `ease-in`).
    In,
    /// Fast, then slow (CSS `ease-out`).
    Out,
    /// A key springing back: past its place, then home (`cubic-bezier(.3, 1.7, .5, 1)`).
    Spring,
    /// A fold growing (`cubic-bezier(.2, .8, .2, 1)`).
    Settle,
}

impl Ease {
    /// How far along the value is, `part` of the way through its time (0 to 1). A spring goes
    /// past 1 on its way.
    pub fn at(self, part: f32) -> f32 {
        let part = part.clamp(0.0, 1.0);
        match self {
            Ease::Linear => part,
            Ease::In => bezier(0.42, 0.0, 1.0, 1.0, part),
            Ease::Out => bezier(0.0, 0.0, 0.58, 1.0, part),
            Ease::Spring => bezier(0.3, 1.7, 0.5, 1.0, part),
            Ease::Settle => bezier(0.2, 0.8, 0.2, 1.0, part),
        }
    }
}

/// A CSS `cubic-bezier(x1, y1, x2, y2)` timing curve at `x` (0 to 1): the curve's height where
/// it is `x` across.
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let along = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    // The curve never turns back across, so halving finds where it is `x` across.
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        let middle = (low + high) / 2.0;
        if along(x1, x2, middle) < x {
            low = middle;
        } else {
            high = middle;
        }
    }
    along(y1, y2, (low + high) / 2.0)
}

/// A value on its way from one amount to another: where it started, where it is going, when it
/// set out (on the window's clock) and how long it takes. Kept between frames by a control's
/// id, so a lamp fades and a key springs back though the window is drawn afresh each time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    from: f32,
    to: f32,
    since: f64,
    lasts: f32,
    ease: Ease,
}

impl Glide {
    /// A value at rest at `at`.
    pub fn resting(at: f32) -> Glide {
        Glide { from: at, to: at, since: 0.0, lasts: 0.0, ease: Ease::Linear }
    }

    /// Where the value is at `now`.
    pub fn at(&self, now: f64) -> f32 {
        if self.lasts <= 0.0 {
            return self.to;
        }
        let part = ((now - self.since) / f64::from(self.lasts)) as f32;
        if part >= 1.0 {
            return self.to;
        }
        self.from + (self.to - self.from) * self.ease.at(part)
    }

    /// Whether it has arrived by `now`.
    pub fn arrived(&self, now: f64) -> bool {
        self.lasts <= 0.0 || now - self.since >= f64::from(self.lasts)
    }

    /// The same value sent on to `to` at `now`, from wherever it has got to, in `lasts` seconds
    /// (at once when that is nothing). Going where it already goes changes nothing, so a lamp
    /// told every frame that it is lit lights once.
    #[must_use]
    pub fn toward(self, now: f64, to: f32, lasts: f32, ease: Ease) -> Glide {
        if to == self.to {
            return self;
        }
        Glide { from: self.at(now), to, since: now, lasts, ease }
    }
}

/// Whether the computer is set to reduce motion: then nothing springs, fades or grows. On a
/// Mac it is System Settings › Accessibility › Display › Reduce motion; on Windows, Settings ›
/// Accessibility › Visual effects › Animation effects switched off. Asked again every two
/// seconds, so a change is followed while the app runs. On Linux nothing is asked yet (the
/// desktops keep it in settings the app has no reader for), so it is off there.
pub fn reduce_motion() -> bool {
    // Testing aid: SOFTPRESENTER_REDUCE_MOTION=1 draws the kit as with the system's reduce
    // motion setting on (every lamp, key and fold changes at once), and =0 as with it off,
    // whatever the computer is set to.
    static ASKED: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    let asked = *ASKED.get_or_init(|| {
        crate::testing_aids::capture_var("SOFTPRESENTER_REDUCE_MOTION").map(|value| reduce_motion_asked(&value))
    });
    asked.unwrap_or_else(system_reduces_motion)
}

/// What the testing aid's value asks for: "0" (or nothing) is off, anything else on.
fn reduce_motion_asked(value: &str) -> bool {
    !matches!(value.trim(), "" | "0")
}

/// The system's own setting, kept for two seconds at a time. The tests never ask the computer
/// they run on.
fn system_reduces_motion() -> bool {
    if cfg!(test) {
        return false;
    }
    static KEPT: std::sync::Mutex<Option<(std::time::Instant, bool)>> = std::sync::Mutex::new(None);
    let Ok(mut kept) = KEPT.lock() else { return false };
    match *kept {
        Some((asked, reduce)) if asked.elapsed() < std::time::Duration::from_secs(2) => reduce,
        _ => {
            #[cfg(windows)]
            let reduce = sp_winapi::reduce_motion();
            #[cfg(not(windows))]
            let reduce = sp_video::reduce_motion();
            let reduce = reduce.unwrap_or(false);
            *kept = Some((std::time::Instant::now(), reduce));
            reduce
        }
    }
}

/// The value kept under `id`, sent on to `to` (in `lasts` seconds, eased by `ease`) and read
/// now. A value seen for the first time starts where it is going: nothing fades in when a
/// window opens. Asks for the window to be drawn again only while the value is moving.
pub fn glide(ctx: &egui::Context, id: egui::Id, to: f32, lasts: f32, ease: Ease) -> f32 {
    let now = ctx.input(|input| input.time);
    let lasts = glide_lasts(lasts, reduce_motion());
    let kept: Option<Glide> = ctx.data(|data| data.get_temp(id));
    let next = kept.unwrap_or_else(|| Glide::resting(to)).toward(now, to, lasts, ease);
    if kept != Some(next) {
        ctx.data_mut(|data| data.insert_temp(id, next));
    }
    if !next.arrived(now) {
        ctx.request_repaint();
    }
    next.at(now)
}

/// How long a glide asked to last `lasts` seconds takes: no time at all with reduce motion, or
/// for a length that is no number.
fn glide_lasts(lasts: f32, reduce: bool) -> f32 {
    if reduce || !lasts.is_finite() { 0.0 } else { lasts }
}

/// How lit the thing kept under `id` is now, from 0 (dark) to 1, as it follows `lit` at `pace`.
///
/// A lamp that was not drawn on the pass before this one (its tab was closed, its card scrolled
/// out of the list) is at its target at once: it never plays a fade left over from when it was
/// last seen.
pub fn lit_amount(ctx: &egui::Context, id: egui::Id, lit: bool, pace: Pace) -> f32 {
    let (lasts, ease) = pace.of(lit);
    let to = if lit { 1.0 } else { 0.0 };
    let id = id.with("lit");
    let seen_id = id.with("pass");
    let pass = ctx.cumulative_pass_nr();
    let seen: Option<u64> = ctx.data(|data| data.get_temp(seen_id));
    if seen.is_some_and(|seen| pass.saturating_sub(seen) > 1) {
        ctx.data_mut(|data| data.insert_temp(id, Glide::resting(to)));
    }
    if seen != Some(pass) {
        ctx.data_mut(|data| data.insert_temp(seen_id, pass));
    }
    glide(ctx, id, to, lasts, ease).clamp(0.0, 1.0)
}

/// How far down the key kept under `id` is, from 0 (at rest) to 1 (down), while the pointer
/// presses it or not: down in [`PRESS_DOWN`], back with a spring (which takes it a little past
/// its place, below 0) in [`PRESS_BACK`].
pub fn pressed_amount(ctx: &egui::Context, id: egui::Id, down: bool) -> f32 {
    let (to, lasts, ease) = if down { (1.0, PRESS_DOWN, Ease::Linear) } else { (0.0, PRESS_BACK, Ease::Spring) };
    glide(ctx, id.with("pressed"), to, lasts, ease)
}

// ───────────────────────────── colours and plain shapes ─────────────────────────────

/// `over` mixed into `under`, `part` of the way (as CSS `color-mix`).
pub fn mixed(over: Color32, under: Color32, part: f32) -> Color32 {
    let part = part.clamp(0.0, 1.0);
    let mix = |over: u8, under: u8| (f32::from(over) * part + f32::from(under) * (1.0 - part)).round() as u8;
    Color32::from_rgb(mix(over.r(), under.r()), mix(over.g(), under.g()), mix(over.b(), under.b()))
}

/// White at `part` of full strength, for the hairline of light on a top edge.
fn light(part: f32) -> Color32 {
    Color32::from_white_alpha((part * 255.0).round() as u8)
}

/// `rect` filled from `top` at its head to `bottom` at its foot, its corners rounded. The
/// toolkit fills with one colour, so the edge is drawn in the colour between the two, and the
/// rest as a mesh just inside it: rows across it ([`rows`]), each of one colour, so the colour
/// changes only down it.
fn graded(rect: Rect, corner: CornerRadius, [top, bottom]: [Color32; 2]) -> Vec<Shape> {
    if top == bottom {
        return vec![Shape::rect_filled(rect, corner, top)];
    }
    let inside = rect.shrink(0.5);
    let mut mesh = egui::Mesh::default();
    let colour_at = |y: f32| mixed(bottom, top, (y - inside.min.y) / inside.height().max(1.0));
    for row in rows(inside, corner) {
        let colour = colour_at(row.y);
        mesh.colored_vertex(pos2(row.left, row.y), colour);
        mesh.colored_vertex(pos2(row.right, row.y), colour);
    }
    add_rows(&mut mesh, 0, 2, 1);
    vec![Shape::rect_filled(rect, corner, mixed(bottom, top, 0.5)), Shape::mesh(mesh)]
}

/// The triangles between each row of `mesh` and the next. A row is `stride` vertices, from the
/// one at `first`: its left end first, and its right end `across` after it. Both ends of a row
/// are at one height and of one colour, so nothing changes along it.
fn add_rows(mesh: &mut egui::Mesh, first: u32, stride: u32, across: u32) {
    let count = (mesh.vertices.len() as u32 - first) / stride;
    for row in 1..count {
        let (above, below) = (first + (row - 1) * stride, first + row * stride);
        mesh.add_triangle(above, above + across, below);
        mesh.add_triangle(above + across, below + across, below);
    }
}

/// A row across a rounded rectangle ([`rows`]): how far down it is, and where it starts and ends.
#[derive(Clone, Copy)]
struct Row {
    y: f32,
    left: f32,
    right: f32,
}

/// `rect` with its corners rounded, as rows from its head to its foot: one at each height its
/// corners are drawn through (nine to a corner), and so one only at each end of its straight
/// sides.
fn rows(rect: Rect, corner: CornerRadius) -> Vec<Row> {
    let limit = rect.width().min(rect.height()) / 2.0;
    let radius = |corner: u8| Some(f32::from(corner).min(limit)).filter(|radius| *radius > 0.25).unwrap_or(0.0);
    let (nw, ne, se, sw) = (radius(corner.nw), radius(corner.ne), radius(corner.se), radius(corner.sw));
    // How far in from a side the outline is, `off` from the end of a corner of `radius`.
    let inset = |radius: f32, off: f32| radius - (radius * radius - off * off).max(0.0).sqrt();
    let mut heights = Vec::with_capacity(36);
    for step in 0..=8 {
        let rise = (std::f32::consts::FRAC_PI_2 * step as f32 / 8.0).sin();
        heights.extend([rect.min.y + nw * (1.0 - rise), rect.min.y + ne * (1.0 - rise)]);
        heights.extend([rect.max.y - sw * (1.0 - rise), rect.max.y - se * (1.0 - rise)]);
    }
    heights.sort_by(f32::total_cmp);
    heights.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let side = |y: f32, above: f32, below: f32| {
        inset(above, (rect.min.y + above - y).max(0.0)).max(inset(below, (y - (rect.max.y - below)).max(0.0)))
    };
    heights
        .into_iter()
        .map(|y| Row { y, left: rect.min.x + side(y, nw, sw), right: rect.max.x - side(y, ne, se) })
        .collect()
}

/// The hairline of light just inside the top edge of `rect`, between its corners.
fn top_light(rect: Rect, corner: CornerRadius, strength: f32) -> Shape {
    let (left, right) = (f32::from(corner.nw) * 0.7, f32::from(corner.ne) * 0.7);
    Shape::hline((rect.min.x + left)..=(rect.max.x - right), rect.min.y + 0.5, Stroke::new(1.0, light(strength)))
}

/// A corner radius, the same at every corner.
fn round(corner: f32) -> CornerRadius {
    CornerRadius::same(corner.round().clamp(0.0, 255.0) as u8)
}

/// A window: a black recess for anything read or typed (a timer's time, a field, the clock),
/// with the faint line of light under its lower edge.
pub fn window(painter: &egui::Painter, rect: Rect, corner: f32) {
    painter.rect_filled(rect.translate(vec2(0.0, 1.0)), corner, light(0.06));
    painter.rect_filled(rect, corner, WINDOW);
    // The shadow inside its top edge.
    let inner = (rect.min.x + corner * 0.6)..=(rect.max.x - corner * 0.6);
    painter.hline(inner, rect.min.y + 0.5, Stroke::new(1.0, Color32::BLACK));
}

/// The dark module for a dashboard sheet: its corners are 18 inside the 1 pt line round it.
pub fn sheet_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_gray(0x15))
        .stroke(Stroke::new(1.0, Color32::from_gray(0x2a)))
        .corner_radius(19.0)
        .inner_margin(egui::Margin { left: 18, right: 18, top: 14, bottom: 16 })
        .shadow(egui::Shadow { offset: [0, 30], blur: 80, spread: 0, color: Color32::from_black_alpha(153) })
}

/// What a dashboard sheet puts over the page behind it: 60% black.
pub const SHEET_DIM: Color32 = Color32::from_black_alpha(153);

/// A dashboard sheet: the dark module in the middle of the operator's window, moved by `offset`,
/// over the whole of the window behind it (its top bar too) dimmed with [`SHEET_DIM`]. While it
/// is shown the pointer does nothing outside it, and a click there doesn't close it: the sheet
/// closes itself (Escape, its close key, its own keys). The dim is drawn with the sheet's own
/// frames, at once: nothing fades and nothing asks for another frame. Only this window is
/// dimmed; no output is touched.
pub fn sheet<R>(ctx: &egui::Context, id: egui::Id, offset: egui::Vec2, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let area = egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER, offset).fade_in(false);
    egui::Modal::new(id).area(area).backdrop_color(SHEET_DIM).frame(sheet_frame()).show(ctx, contents).inner
}

/// A dashboard sheet over a window that goes on working: nothing behind it is dimmed or held, so
/// what is beside it can be clicked, and the show runs on. Only the sheet itself takes the pointer.
pub fn sheet_beside<R>(ctx: &egui::Context, id: egui::Id, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .sense(Sense::click())
        .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .fade_in(false);
    // It is placed by the size it had: with another now, it is drawn again in its middle.
    let size = |rect: Option<Rect>| rect.map(|rect| rect.size());
    let before = size(ctx.memory(|memory| memory.area_rect(id)));
    let shown = area.show(ctx, |ui| sheet_frame().show(ui, contents).inner);
    if size(ctx.memory(|memory| memory.area_rect(id))) != before {
        ctx.request_repaint();
    }
    crate::quick_help::Hint::no_hint(shown.response);
    shown.inner
}

/// The title of a dashboard sheet, in the column headings' type.
pub fn sheet_title(ui: &egui::Ui, at: egui::Pos2, title: &str) {
    paint_spaced(ui, at, Align2::LEFT_CENTER, &title.to_uppercase(), fixed_semibold(11.0), TEXT_DIM, 1.1);
}

/// The key that closes a dashboard sheet, in `rect` (30 × 30): a small key with the design's
/// mark on it, 7 across in a 1.6 pt line.
pub fn sheet_close(ui: &egui::Ui, rect: Rect, id: egui::Id) -> egui::Response {
    let (response, face) = key(ui, rect, id, &Key::small());
    let (centre, pen) = (face.center(), Stroke::new(1.6, TEXT));
    for across in [1.0, -1.0] {
        let reach = vec2(3.5 * across, 3.5);
        ui.painter().line_segment([centre - reach, centre + reach], pen);
    }
    response
}

/// The inset field used in dashboard sheets, with a light rim while it has the keyboard.
pub fn sheet_well(painter: &egui::Painter, rect: Rect, focused: bool) {
    let rim = if focused { Stroke::new(1.5, TEXT_DIM) } else { Stroke::new(1.0, Color32::from_gray(0x26)) };
    painter.rect_filled(rect, 8.0, SOCKET);
    painter.rect_stroke(rect, 8.0, rim, StrokeKind::Inside);
}

/// The colour in the middle of a plate's face, hovered or not: what a test looks for to see
/// that a card is lighter under the pointer.
#[cfg(test)]
pub fn plate_face(hovered: bool) -> Color32 {
    let [top, bottom] = if hovered { PLATE_HI } else { PLATE };
    mixed(bottom, top, 0.5)
}

/// The plate every card is drawn on, as a shape, to put in a place kept for it behind what a card holds
/// (`painter.add(Shape::Noop)` before its contents, `painter.set` after).
pub fn plate_shape(rect: Rect, corner: f32, hovered: bool) -> Shape {
    Shape::Vec(plate_shapes(rect, round(corner), if hovered { PLATE_HI } else { PLATE }))
}

fn plate_shapes(rect: Rect, corner: CornerRadius, face: [Color32; 2]) -> Vec<Shape> {
    let mut shapes = vec![Shape::rect_filled(rect.translate(vec2(0.0, 1.0)), corner, Color32::BLACK)];
    shapes.extend(graded(rect, corner, face));
    shapes.push(top_light(rect, corner, 0.06));
    shapes
}

/// A sliding switch's raised cap (the one in use), pill-shaped, in `cell`.
pub fn cap(painter: &egui::Painter, cell: Rect) {
    let corner = round(cell.height() / 2.0);
    painter.rect_filled(cell.translate(vec2(0.0, 2.0)).expand(1.0), corner, Color32::from_black_alpha(60));
    painter.rect_filled(cell.translate(vec2(0.0, 1.0)), corner, Color32::BLACK);
    painter.extend(graded(cell, corner, CAP));
    painter.add(top_light(cell, corner, 0.14));
}

// ───────────────────────────── faders ─────────────────────────────

/// How wide a fader's cap is. It stands between the groove's ends, as a range keeps its thumb.
pub const FADER_CAP: f32 = 12.0;

/// A fader's cap as the design draws a range's thumb (12 × 18, corners of 4): a face from
/// `face[0]` at its head to `face[1]` at its foot, `light` along its top edge (`inset 0 1px 0`),
/// `foot` along its foot (`inset 0 -7px 0 -6px`), standing on `edge` 2 deep (`0 2px 0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaderCap {
    pub face: [Color32; 2],
    pub light: Color32,
    pub foot: Color32,
    pub edge: Color32,
}

impl FaderCap {
    /// The playing video's faders: `#6a6a6a` to `#474747`, its top edge lit at .3.
    pub const VIDEO: FaderCap = FaderCap {
        face: [Color32::from_gray(0x6a), Color32::from_gray(0x47)],
        light: Color32::from_rgba_premultiplied(77, 77, 77, 77),
        foot: Color32::from_black_alpha(128),
        edge: Color32::BLACK,
    };
    /// The Audio tab's: `#5a5a5a` to `#3c3c3c`, lit at .25.
    pub const AUDIO: FaderCap = FaderCap {
        face: [Color32::from_gray(0x5a), Color32::from_gray(0x3c)],
        light: Color32::from_rgba_premultiplied(64, 64, 64, 64),
        ..FaderCap::VIDEO
    };

    /// The cap seen through at `opacity` over `ground`, as the design shows a range that can't be
    /// used (`opacity: .4`).
    pub fn seen_through(self, ground: Color32, opacity: f32) -> FaderCap {
        let tone = |colour| seen_through(colour, ground, opacity);
        FaderCap { face: self.face.map(tone), light: tone(self.light), foot: tone(self.foot), edge: tone(self.edge) }
    }
}

/// `colour`, its own alpha kept, as it comes out when what it is part of is seen at `opacity`
/// over `ground`: drawn over each other, such colours give what the whole would, seen through.
pub fn seen_through(colour: Color32, ground: Color32, opacity: f32) -> Color32 {
    let alpha = f32::from(colour.a()) / 255.0;
    let tone = |own: u8, under: u8| {
        (f32::from(under) * (1.0 - opacity) * alpha + f32::from(own) * opacity).round().clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_premultiplied(
        tone(colour.r(), ground.r()),
        tone(colour.g(), ground.g()),
        tone(colour.b(), ground.b()),
        colour.a(),
    )
}

/// A fader's cap in `cell` (12 × 18), as `look` has it, on whole pixels of the display as a
/// browser draws a range's thumb: its edges sharp wherever it stands.
pub fn fader_cap(painter: &egui::Painter, cell: Rect, look: &FaderCap) {
    use egui::emath::GuiRounding as _;
    const CORNER: f32 = 4.0;
    let pixels = painter.pixels_per_point();
    let cell = Rect::from_min_size(cell.min.round_to_pixels(pixels), cell.size());
    // Each part with its corners exactly 4 round (a plain rect fill rounds them a little more).
    let part = |rect: Rect, colours: [Color32; 2]| graded_exactly(rect, cell, CORNER, colours, pixels);
    painter.add(part(cell.translate(vec2(0.0, 2.0)), [look.edge; 2]));
    painter.add(part(cell, look.face));
    // The light shows where the face would leave its place moved 1 down: over its head as far
    // down as its corners go, lit, and the face again 1 lower.
    let head = painter.clip_rect().intersect(cell.with_max_y(cell.min.y + CORNER));
    if head.is_positive() {
        let lit = painter.with_clip_rect(head);
        lit.add(part(cell, [look.light; 2]));
        lit.add(part(cell.translate(vec2(0.0, 1.0)), look.face));
    }
    let foot = painter.clip_rect().intersect(cell.with_min_y(cell.max.y - 1.0));
    if foot.is_positive() {
        painter.with_clip_rect(foot).add(part(cell, [look.foot; 2]));
    }
}

/// `rect` with corners of exactly `corner`, filled from `top` to `bottom` down `ground` (where
/// the colours are counted from: `rect` may be `ground` moved; one colour may be seen through),
/// with the toolkit's soft edge half a pixel either side of its outline and no edge in another
/// colour round it.
fn graded_exactly(rect: Rect, ground: Rect, corner: f32, [top, bottom]: [Color32; 2], pixels_per_point: f32) -> Shape {
    let colour_at =
        |y: f32| if top == bottom { top } else { mixed(bottom, top, (y - ground.min.y) / ground.height().max(1.0)) };
    let half = 0.5 / pixels_per_point.max(0.1);
    let radius = corner.min(rect.width() / 2.0).min(rect.height() / 2.0);
    // Rows from its head to its foot, at the heights its corners are drawn through. Each is four
    // points: where its face ends at the left and, past the soft edge, where nothing is left of
    // it; and the same at the right. The face's colour changes only down it.
    let mut mesh = egui::Mesh::default();
    let mut row = |centre_y: f32, angle: f32, down: f32| {
        let (across, along) = (angle.cos(), angle.sin() * down);
        let inside_y = centre_y + (radius - half) * along;
        let colour = colour_at(inside_y);
        for (centre_x, out) in [(rect.min.x + radius, -across), (rect.max.x - radius, across)] {
            mesh.colored_vertex(pos2(centre_x + (radius - half) * out, inside_y), colour);
            mesh.colored_vertex(
                pos2(centre_x + (radius + half) * out, centre_y + (radius + half) * along),
                Color32::TRANSPARENT,
            );
        }
    };
    let turn = |step: u32| std::f32::consts::FRAC_PI_2 * step as f32 / 8.0;
    (0..=8).rev().for_each(|step| row(rect.min.y + radius, turn(step), -1.0));
    (0..=8).for_each(|step| row(rect.max.y - radius, turn(step), 1.0));
    // The face, row to row.
    add_rows(&mut mesh, 0, 4, 2);
    // The soft edge: down each side, and across the head and the foot.
    let rows = mesh.vertices.len() as u32 / 4;
    let mut edge = |inside: u32, outside: u32, next_inside: u32, next_outside: u32| {
        mesh.add_triangle(inside, outside, next_outside);
        mesh.add_triangle(inside, next_outside, next_inside);
    };
    for row in 1..rows {
        let (above, below) = (4 * (row - 1), 4 * row);
        edge(above, above + 1, below, below + 1);
        edge(above + 2, above + 3, below + 2, below + 3);
    }
    let foot = 4 * (rows - 1);
    edge(0, 1, 2, 3);
    edge(foot, foot + 1, foot + 2, foot + 3);
    Shape::mesh(mesh)
}

/// The shade inside a groove cut in, as the design's `inset 0 1px 2px` in `shade` (black at its
/// strength): dark under the top edge and fading over 2 points, and a little over the foot.
/// Drawn over `groove` (corners of `corner`) a row of the display's pixels at a time.
pub fn groove_shade(painter: &egui::Painter, groove: Rect, corner: f32, shade: Color32) {
    let pixels = painter.pixels_per_point().max(0.1);
    let (first, last) = ((groove.min.y * pixels).floor() as i32, (groove.max.y * pixels).ceil() as i32);
    for row in first..last {
        let (top, bottom) = (row as f32 / pixels, (row + 1) as f32 / pixels);
        // The blur (1 point either way) about the groove's edges moved 1 down, at the row's middle.
        let depth = ((top + bottom) / 2.0 - groove.min.y).clamp(0.0, groove.height());
        let part = normal_below(1.0 - depth) + normal_below(depth - groove.height() - 1.0);
        let band = painter.clip_rect().intersect(Rect::from_x_y_ranges(groove.x_range(), top..=bottom));
        if part >= 0.004 && band.is_positive() {
            painter.with_clip_rect(band).rect_filled(groove, corner, shade.gamma_multiply(part.min(1.0)));
        }
    }
}

/// How much of a normal spread of 1 lies below `x`.
fn normal_below(x: f32) -> f32 {
    // erf by Abramowitz and Stegun 7.1.26, to within 1.5e-7.
    let z = x.abs() / std::f32::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591 * z);
    let poly = ((((1.061_405 * t - 1.453_152) * t + 1.421_414) * t - 0.284_497) * t + 0.254_83) * t;
    let erf = 1.0 - poly * (-z * z).exp();
    0.5 * (1.0 + erf.copysign(x))
}

/// Where a fader's cap (`cap` wide) stands for `fraction` along `groove`: between its ends.
pub fn fader_x(groove: Rect, fraction: f32, cap: f32) -> f32 {
    groove.min.x + cap / 2.0 + fraction.clamp(0.0, 1.0) * (groove.width() - cap).max(0.0)
}

/// How far along `bar` the pointer at `x` puts a fader's cap (`cap` wide), from 0 to 1.
pub fn fader_fraction(bar: Rect, x: f32, cap: f32) -> f32 {
    ((x - bar.min.x - cap / 2.0) / (bar.width() - cap).max(1.0)).clamp(0.0, 1.0)
}

/// How a fader is held, while what the press is for isn't settled, or once it isn't the fader's.
#[derive(Clone, Copy)]
enum FaderHeld {
    /// Pressed on its cap, here, and not moved since.
    OnCap(egui::Pos2),
    /// A finger came down here, and may yet be tapping it, moving it or swiping past it.
    Finger(egui::Pos2),
    /// That finger went up or down: it was scrolling, and moves nothing until it is lifted.
    Swipe,
}

/// How far a finger goes, in points, before it is moving and not tapping: as far as the toolkit
/// lets a click go.
const FINGER_MOVES: f32 = 6.0;

/// Where a fader's cap goes for the pointer, as a range's thumb does: pressed on the groove, its
/// middle goes to the pointer at once; pressed on the cap itself (`cap`, where it stands), it
/// stays until the pointer moves, and then its middle follows the pointer. The pointer's x while
/// it moves the cap, from the press to the frame it is let go in; None otherwise, and when it is
/// let go on the cap without having moved.
///
/// A finger on a touch screen begins to scroll the same way it begins to move a fader, so its
/// coming down moves nothing: the cap follows it once it goes sideways, and goes there when a tap
/// is lifted. One that goes up or down first is scrolling, and never moves the cap.
pub fn fader_pointer(ui: &egui::Ui, response: &egui::Response, cap: Rect) -> Option<f32> {
    let id = response.id.with("how it is held");
    let kept: Option<FaderHeld> = ui.data(|data| data.get_temp(id));
    let at = response.interact_pointer_pos();
    let pressed = response.is_pointer_button_down_on();
    let (just_pressed, origin, let_go, finger) = ui.input(|input| {
        let pointer = &input.pointer;
        (pointer.any_pressed(), pointer.press_origin(), pointer.any_released(), input.any_touches())
    });
    // A press begins afresh: what was kept is of one whose fader went before it was let go.
    let kept = kept.filter(|_| !just_pressed);
    let (held, to) = match (at, kept) {
        (None, _) => (None, None),
        (Some(at), Some(FaderHeld::OnCap(there))) if at == there => (kept, None),
        (Some(at), Some(FaderHeld::Finger(from))) => {
            let moved = at - from;
            if moved.length() <= FINGER_MOVES {
                (kept, (!pressed && !cap.contains(from)).then_some(at.x))
            } else if moved.y.abs() > moved.x.abs() {
                (Some(FaderHeld::Swipe), None)
            } else {
                (None, Some(at.x))
            }
        }
        (Some(_), Some(FaderHeld::Swipe)) => (kept, None),
        (Some(at), None) if just_pressed && pressed && finger => (Some(FaderHeld::Finger(origin.unwrap_or(at))), None),
        // Pressed on the cap and not moved in the same frame, or pressed and let go on it in one
        // frame (a quick tap).
        (Some(at), None) if just_pressed && cap.contains(at) && if pressed { origin == Some(at) } else { let_go } => {
            (Some(FaderHeld::OnCap(at)), None)
        }
        (Some(at), _) => (None, Some(at.x)),
    };
    ui.data_mut(|data| match held.filter(|_| pressed) {
        Some(held) => {
            data.insert_temp(id, held);
        }
        None => data.remove::<FaderHeld>(id),
    });
    to
}

// ───────────────────────────── lamps ─────────────────────────────

/// A lamp `size` across (6 on a card or a tab key, 7 on a layer key or in the top bar) centred
/// on `centre`: dark in its socket, or lit in `lit` with a halo. It follows `lit` at `pace`,
/// from the amount kept under `id`, and goes on showing its last colour while it dies away.
/// Returns how lit it is now (0 to 1), for whatever lights with it (a key's face, a readout).
pub fn lamp(ui: &egui::Ui, centre: egui::Pos2, size: f32, id: egui::Id, lit: Option<Color32>, pace: Pace) -> f32 {
    let amount = lit_amount(ui.ctx(), id, lit.is_some(), pace);
    let colour_id = id.with("lamp colour");
    if let Some(colour) = lit
        && ui.data(|data| data.get_temp::<Color32>(colour_id)) != Some(colour)
    {
        ui.data_mut(|data| data.insert_temp(colour_id, colour));
    }
    let colour = lit.or_else(|| ui.data(|data| data.get_temp(colour_id))).unwrap_or(HOT);
    paint_lamp(ui.painter(), centre, size, colour, amount);
    amount
}

/// A lamp `amount` lit (0 to 1) in `colour`, for one whose amount is kept elsewhere.
pub fn paint_lamp(painter: &egui::Painter, centre: egui::Pos2, size: f32, colour: Color32, amount: f32) {
    paint_halo(painter, centre, size, colour, amount);
    painter.circle_filled(centre, size / 2.0, mixed(colour, SOCKET, amount));
}

/// The light round a lamp `size` across, `amount` strong (0 to 1): the design's two shadows of
/// the lamp's colour ([`Halo`]). Its glow, a blur fading evenly to nothing, and on that its ring,
/// one strength to its own crisp rim.
fn paint_halo(painter: &egui::Painter, centre: egui::Pos2, size: f32, colour: Color32, amount: f32) {
    if amount > 0.0 {
        let halo = Halo::of(size);
        painter.add(halo_glow(centre, size, colour, amount));
        painter.circle_filled(centre, size / 2.0 + halo.ring, colour.gamma_multiply(halo.ring_strength * amount));
    }
}

/// The light round a lit lamp, as the design's CSS gives it: a ring `ring` wide of the lamp's
/// colour at `ring_strength` (`0 0 0 3px` at 25%), and under it a glow: the lamp's disc grown by
/// `grown`, at `glow` of its colour, blurred by a normal spread of `spread` (half the CSS blur:
/// `0 0 9px 2px` at 55% is grown 2, spread 4.5).
struct Halo {
    ring: f32,
    ring_strength: f32,
    grown: f32,
    spread: f32,
    glow: f32,
}

impl Halo {
    /// A lamp 7 across or more: a layer key's, an output's, the Notices key's, a slide's.
    const KEY: Halo = Halo { ring: 3.0, ring_strength: 0.25, grown: 2.0, spread: 4.5, glow: 0.55 };
    /// A lamp 6 across: a card's, a tab key's (`0 0 0 2px` at 25%, `0 0 7px 1px` at 50%).
    const CARD: Halo = Halo { ring: 2.0, ring_strength: 0.25, grown: 1.0, spread: 3.5, glow: 0.50 };

    fn of(size: f32) -> &'static Halo {
        if size < 6.5 { &Halo::CARD } else { &Halo::KEY }
    }
}

/// How far out the rings of a lamp's glow are, in spreads from just inside the lamp's rim, to
/// where under half a level of any colour is left of it. Between two of them it changes evenly,
/// and they are close enough that it stays within a level of the blur's own curve.
const HALO_RINGS: [f32; 8] = [0.0, 0.4, 0.8, 1.25, 1.75, 2.3, 2.9, 3.6];
/// The points round each ring of a lamp's glow.
const HALO_AROUND: u32 = 24;

/// How much is left of a disc of `radius`, blurred by a normal spread of `spread`, `out` from
/// its centre (0 to 1): the disc summed in strips across the line to the point, each strip what
/// a normal spread leaves of its length, weighed by how far it is from the point.
fn blurred_disc(radius: f32, spread: f32, out: f32) -> f32 {
    const STRIPS: u32 = 32;
    let wide = 2.0 * radius / STRIPS as f32;
    let whole: f32 = (0..STRIPS)
        .map(|strip| {
            let x = -radius + (strip as f32 + 0.5) * wide;
            let half = (radius * radius - x * x).max(0.0).sqrt();
            let along = (2.0 * normal_below(half / spread) - 1.0).max(0.0);
            let off = (x - out) / spread;
            along * (-0.5 * off * off).exp()
        })
        .sum();
    whole * wide / (spread * std::f32::consts::TAU.sqrt())
}

/// The rings of the glow round a lamp `size` across: how far each is from the lamp's centre, and
/// how much of the glow's strength is there (none at the last). Worked out once for each size.
fn halo_rings(size: f32) -> [(f32, f32); HALO_RINGS.len()] {
    type Rings = [(f32, f32); HALO_RINGS.len()];
    thread_local! {
        static WORKED_OUT: std::cell::RefCell<Vec<(u32, Rings)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    WORKED_OUT.with_borrow_mut(|worked_out| {
        if let Some((_, rings)) = worked_out.iter().find(|(of, _)| *of == size.to_bits()) {
            return *rings;
        }
        let halo = Halo::of(size);
        let last = HALO_RINGS.len() - 1;
        let rings: Rings = std::array::from_fn(|ring| {
            let out = (size / 2.0 - 0.5).max(0.0) + halo.spread * HALO_RINGS[ring];
            (out, if ring == last { 0.0 } else { blurred_disc(size / 2.0 + halo.grown, halo.spread, out) })
        });
        // A lamp's size is one of a few written in the code: no more than those are kept.
        if worked_out.len() < 16 {
            worked_out.push((size.to_bits(), rings));
        }
        rings
    })
}

/// The glow round a lamp ([`Halo`]): rings from just inside the lamp's rim (the lamp is drawn
/// on it) out to nothing ([`halo_rings`]), each of one strength and joined to the next, so
/// there is no step anywhere in it.
fn halo_glow(centre: egui::Pos2, size: f32, colour: Color32, amount: f32) -> Shape {
    let strength = Halo::of(size).glow * amount;
    let ways: [egui::Vec2; HALO_AROUND as usize] = std::array::from_fn(|step| {
        let angle = std::f32::consts::TAU * step as f32 / HALO_AROUND as f32;
        vec2(angle.cos(), angle.sin())
    });
    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(HALO_RINGS.len() * ways.len());
    mesh.indices.reserve((HALO_RINGS.len() - 1) * ways.len() * 6);
    for (out, part) in halo_rings(size) {
        let colour = colour.gamma_multiply(strength * part);
        for way in ways {
            mesh.colored_vertex(centre + out * way, colour);
        }
    }
    add_rings(&mut mesh, HALO_AROUND);
    Shape::mesh(mesh)
}

/// The triangles between each ring of `mesh` and the next, each ring `around` points in order
/// round the same middle.
fn add_rings(mesh: &mut egui::Mesh, around: u32) {
    let rings = mesh.vertices.len() as u32 / around;
    for ring in 1..rings {
        let (outer, inner) = ((ring - 1) * around, ring * around);
        for at in 0..around {
            let next = (at + 1) % around;
            mesh.add_triangle(outer + at, outer + next, inner + next);
            mesh.add_triangle(outer + at, inner + next, inner + at);
        }
    }
}

/// How wide a slide's lamp is, in its strip between the number and the name.
pub const SLIDE_LAMP: f32 = 7.0;
/// The room at each side of a slide's lamp.
pub const SLIDE_LAMP_ROOM: f32 = 2.0;
/// How strong the light round a slide's lamp in its group's colour is, beside a lit layer key's
/// (a ring at 22% for the key's 25%).
pub const SLIDE_LAMP_OWN: f32 = 0.88;

/// The colour of a slide's lamp and how strong the light round it is: `own` is its group's
/// colour (none for a slide in no group, whose lamp is dark with no light round it), and `live`
/// how far the slide is on screen (0 to 1), where the lamp is a lit layer key's.
pub fn slide_lamp_look(own: Option<Color32>, live: f32) -> (Color32, f32) {
    let live = live.clamp(0.0, 1.0);
    let colour = mixed(HOT, own.unwrap_or(KEY_EDGE), live);
    let resting = if own.is_some() { SLIDE_LAMP_OWN } else { 0.0 };
    (colour, resting + (1.0 - resting) * live)
}

/// A slide's lamp centred on `centre` ([`slide_lamp_look`]).
pub fn paint_slide_lamp(painter: &egui::Painter, centre: egui::Pos2, own: Option<Color32>, live: f32) {
    let (colour, light) = slide_lamp_look(own, live);
    paint_halo(painter, centre, SLIDE_LAMP, colour, light);
    painter.circle_filled(centre, SLIDE_LAMP / 2.0, colour);
}

// ───────────────────────────── keys ─────────────────────────────

/// How a key is drawn. Start from one of the kinds ([`Key::layer`], [`Key::tab`],
/// [`Key::small`]) and change what differs.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    /// Its face, and the edge it stands on.
    pub fill: Color32,
    pub edge: Color32,
    /// Its face under the pointer (the same as `fill` for a key that doesn't lighten).
    pub hover: Color32,
    pub corner: f32,
    /// How deep its lower edge is at rest, and how far it goes down under the press.
    pub depth: f32,
    pub travel: f32,
    /// A latching key in use stays this far down (2 for a tab key, 1 for a small key), with the
    /// lighter face and a hairline inside its rim; 0 for a key at rest.
    pub held: f32,
    /// How strong the hairline of light on its top edge is.
    pub top_light: f32,
    /// The soft shadow under its lower edge (the layer keys, Clear All, the tab keys).
    pub shadow: bool,
    /// A faint glow of this colour inside the face (a lit layer key, an output that is on).
    pub glow: Option<Color32>,
    /// Whether it takes clicks: one that doesn't is drawn at 40%.
    pub enabled: bool,
}

impl Key {
    /// A layer key or Clear All: 3 deep, goes down 2, with a soft shadow.
    pub fn layer() -> Key {
        Key {
            fill: KEY,
            edge: KEY_EDGE,
            hover: KEY,
            corner: 11.0,
            depth: 3.0,
            travel: 2.0,
            held: 0.0,
            top_light: 0.08,
            shadow: true,
            glow: None,
            enabled: true,
        }
    }

    /// A tab key: as a layer key, smaller in the corner; the chosen one stays down 2.
    pub fn tab(chosen: bool) -> Key {
        let key = Key { corner: 9.0, edge: Color32::BLACK, ..Key::layer() };
        if chosen { key.held(2.0) } else { key }
    }

    /// A small key (on a card, in a fold, a page's +): 2 deep, goes down 2, lighter under the
    /// pointer.
    pub fn small() -> Key {
        Key {
            fill: KEY,
            edge: Color32::BLACK,
            hover: KEY_HI,
            corner: 8.0,
            depth: 2.0,
            travel: 2.0,
            held: 0.0,
            top_light: 0.09,
            shadow: false,
            glow: None,
            enabled: true,
        }
    }

    /// The same key, latching and in use: held `down`, the lighter grey, the same hovered or
    /// not.
    #[must_use]
    pub fn held(self, down: f32) -> Key {
        Key { held: down, fill: SEL, hover: SEL, ..self }
    }

    /// The same key, in use or not: a small latching key (Hide, a play mode, OFF and ON) is held
    /// 1 down while it is.
    #[must_use]
    pub fn latched(self, on: bool) -> Key {
        if on { self.held(1.0) } else { self }
    }

    #[must_use]
    pub fn corner(self, corner: f32) -> Key {
        Key { corner, ..self }
    }

    /// The same key with another face and edge, the same under the pointer.
    #[must_use]
    pub fn coloured(self, fill: Color32, edge: Color32) -> Key {
        Key { fill, hover: fill, edge, ..self }
    }

    #[must_use]
    pub fn glowing(self, glow: Option<Color32>) -> Key {
        Key { glow, ..self }
    }

    #[must_use]
    pub fn enabled(self, enabled: bool) -> Key {
        Key { enabled, ..self }
    }
}

/// The ring round whatever has the keyboard (a key, a card), just outside it.
pub fn focus_ring(painter: &egui::Painter, rect: Rect, corner: f32) {
    painter.rect_stroke(rect.expand(2.0), corner + 2.0, Stroke::new(2.0, TEXT), StrokeKind::Outside);
}

/// A key. `rect` is its face at rest; its lower edge is drawn under that, [`Key::depth`] deep,
/// so leave that much room below. The press is drawn, not laid out: the face moves down inside
/// its own slot and nothing round it moves. While it has the keyboard a ring is drawn round it. Returns the response and where the face is this
/// frame, to draw its lamp and its words on.
pub fn key(ui: &egui::Ui, rect: Rect, id: egui::Id, look: &Key) -> (egui::Response, Rect) {
    let sense = if look.enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect.with_max_y(rect.max.y + look.depth), id, sense);
    let face = paint_key(ui, rect, id, look, response.is_pointer_button_down_on(), response.hovered());
    if response.has_focus() {
        focus_ring(ui.painter(), face.with_max_y(rect.max.y + look.depth), look.corner);
    }
    (response, face)
}

/// How strong a greyed key is drawn: the design's `opacity: .4`.
const GREYED: f32 = 0.4;

/// Draws a key whose press and hover are known (see [`key`]). Returns where its face is.
pub fn paint_key(ui: &egui::Ui, rect: Rect, id: egui::Id, look: &Key, down: bool, hovered: bool) -> Rect {
    let pressed = pressed_amount(ui.ctx(), id, down && look.enabled);
    // A latching key in use rests at its held depth, and the press takes it on from there: it
    // never rises when the pointer leaves it.
    let offset = (look.held + (look.travel - look.held).max(0.0) * pressed).min(look.depth);
    paint_key_at(ui.painter(), rect, look, offset, hovered)
}

fn paint_key_at(painter: &egui::Painter, rect: Rect, look: &Key, offset: f32, hovered: bool) -> Rect {
    let face = rect.translate(vec2(0.0, offset));
    let corner = round(look.corner);
    let faded = |colour: Color32| if look.enabled { colour } else { colour.gamma_multiply(GREYED) };
    let fill = faded(if hovered && look.enabled { look.hover } else { look.fill });
    let shadow = faded(Color32::BLACK.gamma_multiply(KEY_SHADOW));
    let see_through = !look.enabled || painter.opacity() < 1.0;
    if !see_through {
        if look.shadow {
            // The face and its edge are drawn on whole pixels, over the shadow's inner rim.
            painter.add(key_shadow(rect, look.corner, look.depth, shadow, 0.75));
        }
        // The edge it stands on: what shows of it under the face.
        let edge = Rect::from_min_max(pos2(rect.min.x, face.min.y + look.corner), rect.max + vec2(0.0, look.depth));
        painter.rect_filled(edge, CornerRadius { nw: 0, ne: 0, ..corner }, look.edge);
        painter.rect_filled(face, corner, fill);
    } else {
        // See-through: greyed, or in a part of the window drawn faded. Each part is faded by
        // itself, so an edge under the face would show through it as a line across the key.
        // The design fades the key as one picture (CSS `opacity`): here the face, only what
        // shows of the edge below it, and the shadow round both, side by side and never on one
        // another.
        let columns = |rect: Rect| columns(rect, f32::from(corner.sw));
        // What shows below an outline, `deep`: along its level foot, and round its corners only
        // where it is at least a pixel and a half thick. Where the outline curves up toward a
        // key's sides the strip under it grows thinner than the blending along its edges, which
        // would lay it on itself: a dark tick.
        let pixel = 1.0 / painter.pixels_per_point();
        let below = |rect: Rect, deep: f32, colour: Color32| {
            let points = columns(rect)
                .into_iter()
                .filter(|column| column.level > 0.999 || deep * column.level >= 1.5 * pixel)
                .map(|column| BandPoint::new(column.x, column.foot..=column.foot + deep));
            Shape::Band(BandShape::filled(points.collect(), colour))
        };
        if look.shadow {
            painter.add(key_shadow(rect, look.corner, look.depth, shadow, 0.0));
        }
        let showing = rect.max.y + look.depth - face.max.y;
        if showing > 0.0 {
            painter.add(below(face, showing, faded(look.edge)));
        }
        let points = columns(face).into_iter().map(|column| BandPoint::new(column.x, column.top..=column.foot));
        painter.add(Shape::Band(BandShape::filled(points.collect(), fill)));
    }
    // A ring inside the face. A see-through face is drawn where it falls, between the screen's
    // pixels too, and so is its ring, so it stays on the face's rim.
    let ring = |rect: Rect, stroke: Stroke| {
        let ring = egui::epaint::RectShape::stroke(rect, corner, stroke, StrokeKind::Inside);
        painter.add(if see_through { ring.with_round_to_pixels(false) } else { ring });
    };
    if let Some(glow) = look.glow {
        // A plain face is drawn on whole pixels, and its glow with it.
        use egui::emath::GuiRounding as _;
        let lit = if see_through { face } else { face.round_to_pixels(painter.pixels_per_point()) };
        painter.add(glow_inside(lit, look.corner, faded(glow), GLOW_KEY, painter.pixels_per_point()));
    }
    if look.held > 0.0 {
        ring(face, Stroke::new(1.0, faded(light(0.1))));
    } else {
        painter.add(top_light(face, corner, if look.enabled { look.top_light } else { 0.0 }));
    }
    face
}

/// How strong the glow inside a lit layer key is at its strongest (the design's
/// `inset 0 0 16px` of the orange at 22%), and inside a top bar key that is lit (an output that
/// is on, at 18%; a notice waiting has 20%, which looks the same).
const GLOW_KEY: f32 = 0.22;
const GLOW_BAR_KEY: f32 = 0.18;
/// How far the glow spreads: the design's blur of 16, which is a normal spread of half that.
const GLOW_SPREAD: f32 = 8.0;
/// How far in from the rim the glow's rings are, to where nothing is left of it. Between two
/// of them it changes evenly, and they are close enough that it bends smoothly.
const GLOW_DEPTHS: [f32; 8] = [0.0, 3.0, 6.0, 9.0, 12.0, 15.5, 19.5, 24.0];

/// How much of the glow there is `depth` in from the rim of a face whose middle is `deepest`
/// in, from 0 to 1: what a blur of [`GLOW_SPREAD`] brings in over the rim, as CSS draws an inset
/// shadow with no offset: half at the rim; and in a face not tall enough for it to die away, what
/// comes from the rim across the middle as well.
fn glow_in(depth: f32, deepest: f32) -> f32 {
    let over = |from_rim: f32| 1.0 - normal_below(from_rim / GLOW_SPREAD);
    (over(depth) + over(2.0 * deepest - depth)).clamp(0.0, 1.0)
}

/// The glow inside a lit key's face (`rect`, corners of `corner`): `colour`, `strength` of it at
/// the most, strongest at the rim and fading evenly to nothing toward the middle, as the
/// design's `inset 0 0 16px`. Drawn as rings from the rim in ([`GLOW_DEPTHS`]), each of one
/// strength ([`glow_in`]) and each joined to the next, so there is no step anywhere in it; and
/// at the rim the toolkit's soft edge, half a pixel either side.
fn glow_inside(rect: Rect, corner: f32, colour: Color32, strength: f32, pixels_per_point: f32) -> Shape {
    /// The points of each corner of a ring, less one.
    const ROUND: u32 = 6;
    let half = 0.5 / pixels_per_point.max(0.1);
    let deepest = rect.width().min(rect.height()) / 2.0;
    let corner = corner.min(deepest).max(0.0);
    let mut mesh = egui::Mesh::default();
    // A ring `depth` in from the rim: the outline moved in, its corners rounded that much less.
    let mut ring = |depth: f32, colour: Color32| {
        let radius = (corner - depth).max(0.0);
        let inner = rect.shrink(depth + radius);
        let turns =
            [(inner.left_top(), 2), (inner.right_top(), 3), (inner.right_bottom(), 0), (inner.left_bottom(), 1)];
        for (centre, quarter) in turns {
            for step in 0..=ROUND {
                let angle = std::f32::consts::FRAC_PI_2 * (quarter as f32 + step as f32 / ROUND as f32);
                mesh.colored_vertex(centre + radius * vec2(angle.cos(), angle.sin()), colour);
            }
        }
    };
    let lit = |depth: f32| colour.gamma_multiply(strength * glow_in(depth, deepest));
    ring(-half, Color32::TRANSPARENT);
    let mut drawn = half.min(deepest);
    ring(drawn, lit(drawn));
    for depth in GLOW_DEPTHS {
        let depth = depth.min(deepest);
        if depth > drawn {
            ring(depth, lit(depth));
            drawn = depth;
        }
    }
    add_rings(&mut mesh, 4 * (ROUND + 1));
    Shape::mesh(mesh)
}

/// How strong the shadow under a key is (the design's `0 4px 3px` of black at 35%), and how far
/// it spreads: its blur of 3, which is a normal spread of half that. It lies 1 lower than the
/// edge the key stands on (the design's edge is 3 deep).
const KEY_SHADOW: f32 = 0.35;
const KEY_SHADOW_SPREAD: f32 = 1.5;
/// How far out from the key the shadow's rings are, to where nothing is left of it.
const KEY_SHADOW_RINGS: [f32; 8] = [0.0, 0.75, 1.5, 2.25, 3.0, 4.0, 5.25, 6.5];

/// How far `at` is outside `rect` with its corners rounded `corner` (inside it, less than 0).
fn outside_rounded(rect: Rect, corner: f32, at: egui::Pos2) -> f32 {
    let corner = corner.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let off = at - rect.center();
    let past = vec2(off.x.abs(), off.y.abs()) - (rect.size() / 2.0 - egui::Vec2::splat(corner));
    past.max(egui::Vec2::ZERO).length() + past.x.max(past.y).min(0.0) - corner
}

/// How much of a key's shadow there is at `at` (0 to 1): the key's outline at rest (`rect`,
/// corners of `corner`) moved 1 below its edge, `depth` deep, and blurred.
fn key_shadow_at(rect: Rect, corner: f32, depth: f32, at: egui::Pos2) -> f32 {
    let fallen = rect.translate(vec2(0.0, depth + 1.0));
    1.0 - normal_below(outside_rounded(fallen, corner, at) / KEY_SHADOW_SPREAD)
}

/// The shadow under a key (`rect` at rest, corners of `corner`, on an edge `depth` deep), in
/// `colour` at its strongest: what shows of it round the key and its edge, soft under the foot
/// and fainter up the sides, as the design's blurred shadow. Drawn as rings round the key
/// ([`key_shadow_points`]), each point as strong as the shadow is there and each ring joined to
/// the next, so there is no step in it; none of it lies on the key but `under` of its rim (for a
/// key drawn on whole pixels over it; nothing for one seen through).
fn key_shadow(rect: Rect, corner: f32, depth: f32, colour: Color32, under: f32) -> Shape {
    let points = key_shadow_points(rect.size(), corner, depth, under);
    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(points.len());
    mesh.indices.reserve(points.len() * 6);
    for (from_corner, part) in points.iter() {
        mesh.colored_vertex(rect.min + *from_corner, colour.gamma_multiply(*part));
    }
    add_rings(&mut mesh, KEY_SHADOW_AROUND);
    Shape::mesh(mesh)
}

/// The points of each corner of a ring of a key's shadow, less one; and the points of a ring:
/// its four corners, and two down each side.
const KEY_SHADOW_ROUND: u32 = 6;
const KEY_SHADOW_AROUND: u32 = 4 * (KEY_SHADOW_ROUND + 1) + 4;

/// The points of the shadow of a key of `size` ([`key_shadow`]): where each is from the key's
/// top left corner, and how much of the shadow is there (0 to 1), ring by ring from the key
/// out. Worked out once for a key of each size and kept: the keys of a window are of a few.
fn key_shadow_points(size: egui::Vec2, corner: f32, depth: f32, under: f32) -> std::rc::Rc<[(egui::Vec2, f32)]> {
    type Points = std::rc::Rc<[(egui::Vec2, f32)]>;
    thread_local! {
        static WORKED_OUT: std::cell::RefCell<Vec<([u32; 5], Points)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let of = [size.x, size.y, corner, depth, under].map(f32::to_bits);
    WORKED_OUT.with_borrow_mut(|worked_out| {
        if let Some((_, points)) = worked_out.iter().find(|(kept, _)| *kept == of) {
            return points.clone();
        }
        let points: Points = key_shadow_worked_out(size, corner, depth, under).into();
        // A window being resized has keys of a new width at every size: the oldest go.
        if worked_out.len() >= 32 {
            worked_out.remove(0);
        }
        worked_out.push((of, points.clone()));
        points
    })
}

fn key_shadow_worked_out(size: egui::Vec2, corner: f32, depth: f32, under: f32) -> Vec<(egui::Vec2, f32)> {
    let rect = Rect::from_min_size(pos2(0.0, 0.0), size);
    // The key with its edge: one outline, the edge's corners being the face's.
    let whole = rect.with_max_y(rect.max.y + depth);
    let corner = corner.min(whole.width() / 2.0).min(whole.height() / 2.0).max(0.0);
    let inner = whole.shrink(corner);
    let last = KEY_SHADOW_RINGS[KEY_SHADOW_RINGS.len() - 1];
    let mut points = Vec::with_capacity((KEY_SHADOW_RINGS.len() + 1) * KEY_SHADOW_AROUND as usize);
    let mut ring = |out: f32| {
        let radius = (corner + out).max(0.0);
        let mut point = |at: egui::Pos2| {
            let part = if out < last { key_shadow_at(rect, corner, depth, at) } else { 0.0 };
            points.push((at.to_vec2(), part));
        };
        let turn = |centre: egui::Pos2, quarter: u32, point: &mut dyn FnMut(egui::Pos2)| {
            for step in 0..=KEY_SHADOW_ROUND {
                let angle = std::f32::consts::FRAC_PI_2 * (quarter as f32 + step as f32 / KEY_SHADOW_ROUND as f32);
                point(centre + radius * vec2(angle.cos(), angle.sin()));
            }
        };
        // Down a straight side the shadow grows to its full strength where the fallen
        // outline's upper corner ends: a point there, and one halfway to it.
        let side = |part: f32| (inner.min.y + (depth + 1.0) * part).min(inner.max.y);
        turn(inner.left_top(), 2, &mut point);
        turn(inner.right_top(), 3, &mut point);
        point(pos2(whole.max.x + out, side(0.5)));
        point(pos2(whole.max.x + out, side(1.0)));
        turn(inner.right_bottom(), 0, &mut point);
        turn(inner.left_bottom(), 1, &mut point);
        point(pos2(whole.min.x - out, side(1.0)));
        point(pos2(whole.min.x - out, side(0.5)));
    };
    if under > 0.0 {
        ring(-under.min(corner));
    }
    KEY_SHADOW_RINGS.into_iter().for_each(&mut ring);
    points
}

/// A column of a rounded rectangle ([`columns`]): where it is across, its top and its foot, and
/// how level the outline is there, from 0 (straight down, at a side) to 1 (across, at the foot).
#[derive(Clone, Copy)]
struct Column {
    x: f32,
    top: f32,
    foot: f32,
    level: f32,
}

/// `rect` with its corners rounded `corner` (its lower ones', the same all round on a key), as
/// columns from left to right, at the points its corners are drawn through. Two bands
/// ([`BandShape`]) made from the same columns meet along the outline they share without lying
/// on one another.
fn columns(rect: Rect, corner: f32) -> Vec<Column> {
    let radius = corner.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let mut columns: Vec<Column> = Vec::with_capacity(20);
    let mut add = |x: f32, level: f32| {
        // Each a little further across than the last: a column across nothing is no column.
        if columns.last().is_none_or(|last| x > last.x + 0.01) {
            let rise = radius * level;
            columns.push(Column { x, top: rect.min.y + radius - rise, foot: rect.max.y - radius + rise, level });
        }
    };
    // Round the left corners from the side in, then the right ones from inside out. Square
    // corners are level from side to side.
    if radius <= 0.25 {
        add(rect.min.x, 1.0);
        add(rect.max.x, 1.0);
        return columns;
    }
    for step in 0..=8 {
        let angle = std::f32::consts::FRAC_PI_2 * step as f32 / 8.0;
        add(rect.min.x + radius - radius * angle.cos(), angle.sin());
    }
    for step in (0..=8).rev() {
        let angle = std::f32::consts::FRAC_PI_2 * step as f32 / 8.0;
        add(rect.max.x - radius + radius * angle.cos(), angle.sin());
    }
    columns
}

/// A small key with words on it (Show, Hide, Run, Take off), in `rect`. `on` holds it down as
/// a latching key in use.
pub fn word_key(ui: &egui::Ui, rect: Rect, id: egui::Id, words: &str, on: bool, enabled: bool) -> egui::Response {
    let look = Key::small().latched(on).enabled(enabled);
    let (response, face) = key(ui, rect, id, &look);
    let ink = if enabled { TEXT } else { TEXT_FAINT };
    ui.painter().text(face.center(), Align2::CENTER_CENTER, words, crate::studio::medium(12.5), ink);
    response
}

/// How wide a [`word_key`] is that may say any of `wordings`: the widest, with room either
/// side, so it keeps one width whatever it says.
pub fn word_key_width(ui: &egui::Ui, wordings: &[&str]) -> f32 {
    crate::studio::widest(ui, wordings, &crate::studio::medium(12.5)) + 26.0
}

/// A full-width action key inset on both sides, with an icon, a name and what the action does.
/// It grows with the words and takes the chosen colour while pressed.
pub fn worded_key(
    ui: &mut egui::Ui,
    salt: &str,
    inset: f32,
    icon: Icon,
    name: &str,
    description: &str,
) -> egui::Response {
    let mut look = Key::small().corner(crate::studio::RADIUS_CARD);
    let (pad_x, pad_y, mark_side, gap) = (10.0, 8.0, 30.0, 11.0);
    let width = ui.available_width();
    let words_width = (width - 2.0 * (inset + pad_x) - mark_side - gap).max(1.0);
    let name_galley = ui.painter().layout(name.to_owned(), crate::studio::medium(13.5), TEXT, words_width);
    let description = ui.painter().layout(description.to_owned(), FontId::proportional(11.5), TEXT_DIM, words_width);
    let words_height = name_galley.size().y + description.size().y;
    let height = words_height.max(mark_side) + 2.0 * pad_y + look.depth;
    let (_, slot) = ui.allocate_space(vec2(width, height));
    let rect = slot.shrink2(vec2(inset, 0.0));
    let response = ui.interact(rect, ui.scope_id().with(salt), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, response.enabled(), name));
    if response.is_pointer_button_down_on() {
        look = look.coloured(SEL, look.edge);
    }
    let face = rect.with_max_y(rect.max.y - look.depth);
    let painter = ui.painter();
    paint_key_at(painter, face, &look, 0.0, response.hovered());
    if response.has_focus() {
        focus_ring(painter, rect, look.corner);
    }
    let mark = Rect::from_center_size(
        pos2(face.min.x + pad_x + mark_side / 2.0, face.center().y),
        egui::Vec2::splat(mark_side),
    );
    painter.rect_filled(mark, 8.0, Color32::from_black_alpha(77));
    icons::paint(painter, icon, Rect::from_center_size(mark.center(), egui::Vec2::splat(16.0)), TEXT);
    let words = pos2(mark.max.x + gap, face.center().y - words_height / 2.0);
    let description_at = words + vec2(0.0, name_galley.size().y);
    let painter = painter.with_clip_rect(face);
    painter.galley(words, name_galley, TEXT);
    painter.galley(description_at, description, TEXT_DIM);
    response
}

/// A small key with a mark on it (play, pause, reset, +), in `rect`; `dim` draws the mark a
/// little dimmer until the pointer is over it.
pub fn mark_key(ui: &egui::Ui, rect: Rect, id: egui::Id, icon: Icon, glyph: f32, dim: bool) -> egui::Response {
    mark_key_enabled(ui, rect, id, icon, glyph, dim, true)
}

/// A [`mark_key`] that is greyed while it is not `enabled`, as a greyed [`word_key`] is: drawn
/// at 40%, its mark faint, and taking no clicks.
pub fn mark_key_enabled(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    icon: Icon,
    glyph: f32,
    dim: bool,
    enabled: bool,
) -> egui::Response {
    let (response, face) = key(ui, rect, id, &Key::small().enabled(enabled));
    let ink = match (enabled, dim && !response.hovered()) {
        (false, _) => TEXT_FAINT,
        (true, true) => TEXT_DIM,
        (true, false) => TEXT,
    };
    icons::paint(ui.painter(), icon, Rect::from_center_size(face.center(), egui::Vec2::splat(glyph)), ink);
    response
}

/// A key of the top bar, 32 tall: the key face with a highlight on its top edge and a black
/// hairline under it. Nothing in the bar moves when pressed: it dims slightly instead. `on`
/// draws it as one that is on (the lighter grey with a hairline); `tint` mixes a colour into
/// its face with a glow of it inside (an output that is on, a notice waiting), `tint.1` of the
/// way. Returns the response; the face is `rect`.
pub fn bar_key(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    corner: f32,
    on: bool,
    tint: Option<(Color32, f32, f32)>,
) -> egui::Response {
    let response = ui.interact(rect, id, Sense::click());
    paint_bar_key(ui.painter(), rect, corner, on, tint, response.hovered(), response.is_pointer_button_down_on());
    if response.has_focus() {
        focus_ring(ui.painter(), rect, corner);
    }
    response
}

/// Draws a top bar key whose hover and press are known (see [`bar_key`]). `tint` is the colour,
/// how much of it is mixed into the face, and how lit it is now (0 to 1).
pub fn paint_bar_key(
    painter: &egui::Painter,
    rect: Rect,
    corner: f32,
    on: bool,
    tint: Option<(Color32, f32, f32)>,
    hovered: bool,
    down: bool,
) {
    let corner = round(corner);
    let base = match (on, hovered) {
        (true, _) => SEL,
        (false, true) => KEY_HI,
        (false, false) => KEY,
    };
    let fill = match tint {
        Some((colour, part, amount)) => mixed(colour, base, part * amount),
        None => base,
    };
    let fill = if down { fill.gamma_multiply(0.92) } else { fill };
    painter.rect_filled(rect.translate(vec2(0.0, 1.0)), corner, Color32::BLACK);
    painter.rect_filled(rect, corner, fill);
    if let Some((colour, _, amount)) = tint.filter(|(_, _, amount)| *amount > 0.0) {
        use egui::emath::GuiRounding as _;
        let (lit, pixels) = (rect.round_to_pixels(painter.pixels_per_point()), painter.pixels_per_point());
        painter.add(glow_inside(lit, f32::from(corner.nw), colour.gamma_multiply(amount), GLOW_BAR_KEY, pixels));
    }
    if on {
        painter.rect_stroke(rect, corner, Stroke::new(1.0, light(0.14)), StrokeKind::Inside);
    } else {
        painter.add(top_light(rect, corner, 0.08));
    }
}

// ───────────────────────────── the OFF/ON pair ─────────────────────────────

/// How wide [`off_on`] is.
pub fn off_on_width(ui: &egui::Ui) -> f32 {
    let (off, on) = off_on_cells(ui);
    off + 3.0 + on
}

fn off_on_words() -> (String, String) {
    let (on, off) = (crate::i18n::t("topbar.screens.on", "On"), crate::i18n::t("topbar.screens.off", "Off"));
    (off.to_uppercase(), on.to_uppercase())
}

fn off_on_cells(ui: &egui::Ui) -> (f32, f32) {
    let (off, on) = off_on_words();
    let wide = |words: &str| spaced(ui, words, fixed_semibold(10.0), TEXT, 0.5).size().x;
    ((wide(&off) + 18.0).max(44.0), (wide(&on) + 18.0 + 12.0).max(44.0))
}

/// An on/off setting: two keys side by side, **OFF** and **ON** ([`ROCKER`] tall), with their
/// top left corner at `min`. The one in use is held down 1; ON has a lamp that is green when
/// on. Returns the two responses (OFF's, ON's) and what was chosen, when a click changed it.
pub fn off_on(ui: &egui::Ui, min: egui::Pos2, id: egui::Id, on: bool) -> ([egui::Response; 2], Option<bool>) {
    let (off_wide, on_wide) = off_on_cells(ui);
    let (off_words, on_words) = off_on_words();
    let off_rect = Rect::from_min_size(min, vec2(off_wide, ROCKER));
    let on_rect = Rect::from_min_size(pos2(off_rect.max.x + 3.0, min.y), vec2(on_wide, ROCKER));
    let font = fixed_semibold(10.0);
    let ink = |chosen: bool, response: &egui::Response| if chosen || response.hovered() { TEXT } else { TEXT_DIM };
    let (off_key, face) = key(ui, off_rect, id.with("off"), &Key::small().corner(6.0).latched(!on));
    paint_spaced(ui, face.center(), Align2::CENTER_CENTER, &off_words, font.clone(), ink(!on, &off_key), 0.5);
    let (on_key, face) = key(ui, on_rect, id.with("on"), &Key::small().corner(6.0).latched(on));
    let words = spaced(ui, &on_words, font, ink(on, &on_key), 0.5);
    let left = face.center().x - (6.0 + 6.0 + words.size().x) / 2.0;
    lamp(ui, pos2(left + 3.0, face.center().y), 6.0, id.with("on lamp"), on.then_some(OK), Pace::Lamp);
    let ink = ink(on, &on_key);
    ui.painter().galley(pos2(left + 12.0, face.center().y - words.size().y / 2.0), words, ink);
    let chosen = if off_key.clicked() && on {
        Some(false)
    } else if on_key.clicked() && !on {
        Some(true)
    } else {
        None
    };
    ([off_key, on_key], chosen)
}

// ───────────────────── joined strips, lamp keys, small-capital keys ─────────────────────

/// How tall a joined strip ([`strip`]) and a lamp key ([`lamp_key`]) are.
pub const STRIP: f32 = 34.0;

/// The dark well the parts of a joined strip stand in: corners 9, a hairline inside its rim.
pub fn strip_well(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 9.0, SOCKET);
    painter.rect_stroke(rect, 9.0, Stroke::new(1.0, Color32::from_gray(0x26)), StrokeKind::Inside);
}

/// One part of a joined strip, in `cell` (28 tall, inside the well's 34): its words in the dim
/// colour, ink on a lighter ground under the pointer; the `chosen` one is raised (the lighter
/// key face on a black line, a line of light along its top) with its words in ink. Words wider
/// than the part are cut short with "…".
pub fn strip_part(ui: &egui::Ui, cell: Rect, id: egui::Id, words: &str, chosen: bool) -> egui::Response {
    let response = ui.interact(cell, id, Sense::click());
    let painter = ui.painter();
    let hot = response.hovered();
    if chosen {
        painter.rect_filled(cell.translate(vec2(0.0, 1.0)), 6.0, Color32::BLACK);
        painter.rect_filled(cell, 6.0, KEY_HI);
        painter.hline((cell.min.x + 4.0)..=(cell.max.x - 4.0), cell.min.y + 0.5, Stroke::new(1.0, light(0.12)));
    } else if hot {
        painter.rect_filled(cell, 6.0, Color32::from_gray(0x1c));
    }
    let ink = if chosen || hot { TEXT } else { TEXT_DIM };
    let line = crate::studio::spaced_within(ui, words, crate::studio::semibold(12.0), ink, 0.0, cell.width() - 8.0);
    painter.galley(cell.center() - line.size() / 2.0, line, ink);
    if response.has_focus() {
        focus_ring(painter, cell, 6.0);
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, chosen, words));
    response
}

/// A joined strip: a choice of one among `parts`, each as wide as the others, across `rect`
/// ([`STRIP`] tall). The one in use (`chosen`) is raised; it has no lamp. Returns each part's
/// response, in order, for its hint and its click.
pub fn strip(ui: &egui::Ui, rect: Rect, id: egui::Id, parts: &[&str], chosen: usize) -> Vec<egui::Response> {
    strip_well(ui.painter(), rect);
    let inside = rect.shrink(3.0);
    let count = parts.len().max(1) as f32;
    let wide = (inside.width() - 2.0 * (count - 1.0)) / count;
    parts
        .iter()
        .enumerate()
        .map(|(place, words)| {
            let min = pos2(inside.min.x + place as f32 * (wide + 2.0), inside.min.y);
            strip_part(
                ui,
                Rect::from_min_size(min, vec2(wide, inside.height())),
                id.with(place),
                words,
                place == chosen,
            )
        })
        .collect()
}

/// A lamp key: an on/off as one wide key ([`STRIP`] tall; `rect` is its face, with 2 under it
/// for its edge), a lamp at its left and its words in small capitals. On, the lamp is lit in
/// the hot colour and the words are ink; off, the lamp is dark in its socket and they are dim.
pub fn lamp_key(ui: &egui::Ui, rect: Rect, id: egui::Id, words: &str, on: bool) -> egui::Response {
    let (response, face) = key(ui, rect, id, &Key::small());
    let centre = pos2(face.min.x + 13.5, face.center().y);
    let amount = lamp(ui, centre, 7.0, id.with("lamp"), on.then_some(HOT), Pace::Lamp);
    let ink = mixed(TEXT, TEXT_DIM, amount);
    let left = centre.x + 3.5 + 8.0;
    let caps = words.to_uppercase();
    let line =
        crate::studio::spaced_within(ui, &caps, crate::studio::fixed_bold(10.5), ink, 0.63, face.max.x - 10.0 - left);
    ui.painter().galley(pos2(left, face.center().y - line.size().y / 2.0), line, ink);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, words));
    response
}

/// How a [`caps_key`] is set: the size of its small capitals, the room between their letters,
/// its corners, and the room at each side of its words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CapsKey {
    pub size: f32,
    pub spacing: f32,
    pub corner: f32,
    pub side: f32,
    pub bold: bool,
}

impl CapsKey {
    /// On a card (CHANGE…, REMOVE): 28 tall, capitals at 10, corners 7, 12 at the sides.
    pub fn card() -> CapsKey {
        CapsKey { size: 10.0, spacing: 0.6, corner: 7.0, side: 12.0, bold: true }
    }

    /// At the foot of a dashboard sheet (CANCEL): 32 tall, capitals at 11, 16 at the sides.
    pub fn sheet() -> CapsKey {
        CapsKey { size: 11.0, spacing: 0.88, corner: 8.0, side: 16.0, bold: false }
    }

    fn font(self) -> FontId {
        if self.bold { crate::studio::fixed_bold(self.size) } else { fixed_semibold(self.size) }
    }
}

/// How wide a [`caps_key`] saying `words` is.
pub fn caps_key_width(ui: &egui::Ui, words: &str, look: CapsKey) -> f32 {
    spaced(ui, &words.to_uppercase(), look.font(), TEXT, look.spacing).size().x + 2.0 * look.side
}

/// A small raised key with its words in small capitals, in `rect` (its face; 2 under it for its
/// edge).
pub fn caps_key(ui: &egui::Ui, rect: Rect, id: egui::Id, words: &str, look: CapsKey) -> egui::Response {
    let (response, face) = key(ui, rect, id, &Key::small().corner(look.corner));
    paint_spaced(ui, face.center(), Align2::CENTER_CENTER, &words.to_uppercase(), look.font(), TEXT, look.spacing);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
    response
}

// ───────────────────────────── choices and menus ─────────────────────────────

/// How a [`choice`] is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChoiceLook {
    /// In a fold: a window, as a field is.
    Window,
    /// A dark well with an outline, in a dashboard sheet.
    Sheet,
    /// A window in a row that can be dragged by its number or its field.
    DraggableWindow { reach: Rect, ink: Color32 },
    /// On a page (which playlist, which stage screen): a small key.
    Key,
}

/// A choice: a field in `rect` that says the one in use (`words`), with a chevron at its right.
/// It opens the app's own menu under it: give the response to [`menu`], and draw each choice
/// with [`menu_row`], the one in use ticked. Words wider than the field are cut short with "…",
/// and then the whole of them shows on hover (the caller's own hint is added to that).
pub fn choice(ui: &egui::Ui, rect: Rect, id: egui::Id, words: &str, look: ChoiceLook) -> egui::Response {
    let (response, face) = match look {
        ChoiceLook::Window | ChoiceLook::Sheet | ChoiceLook::DraggableWindow { .. } => {
            let (reach, sense) = match look {
                ChoiceLook::DraggableWindow { reach, .. } => (reach, Sense::click_and_drag()),
                _ => (rect, Sense::click()),
            };
            let response = ui.interact(reach, id, sense);
            if look == ChoiceLook::Sheet {
                sheet_well(ui.painter(), rect, response.has_focus());
            } else {
                window(ui.painter(), rect, 6.0);
                if response.has_focus() {
                    ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, SEL), StrokeKind::Inside);
                }
            }
            (response, rect)
        }
        ChoiceLook::Key => key(ui, rect.with_max_y(rect.max.y - 2.0), id, &Key::small().corner(7.0)),
    };
    let chevron = Rect::from_center_size(pos2(face.max.x - 15.0, face.center().y), vec2(11.0, 11.0));
    icons::paint(ui.painter(), Icon::ChevronDown, chevron, if response.hovered() { TEXT } else { TEXT_DIM });
    let room = chevron.min.x - 6.0 - (face.min.x + 10.0);
    let ink = match look {
        ChoiceLook::DraggableWindow { ink, .. } => ink,
        _ => TEXT,
    };
    let line = crate::studio::spaced_within(ui, words, crate::studio::medium(12.5), ink, 0.0, room);
    let at = pos2(face.min.x + 10.0, face.center().y - line.size().y / 2.0);
    let cut = line.elided;
    ui.painter().galley(at, line, ink);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, words));
    // Cut short, the whole of it shows on hover, with Quick Help on or off.
    if cut { crate::quick_help::Hint::full_name(response, words.to_owned()) } else { response }
}

/// The plate a menu is drawn on.
pub fn menu_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(MENU)
        .corner_radius(10.0)
        .inner_margin(5.0)
        .stroke(Stroke::new(1.0, Color32::BLACK))
        .shadow(egui::Shadow { offset: [0, 10], blur: 28, spread: 0, color: Color32::from_black_alpha(140) })
}

/// The app's own menu, opened by a click on `opener` (a [`choice`], a card's ⋯), drawn as a
/// plate. Its rows are [`menu_row`]s; a click on one closes it.
pub fn menu<R>(opener: &egui::Response, contents: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    egui::Popup::menu(opener).frame(menu_frame()).gap(4.0).show(|ui| menu_body(ui, contents)).map(|shown| shown.inner)
}

/// The same plate for a menu a right-click on `opener` opens.
pub fn context_menu<R>(opener: &egui::Response, contents: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    egui::Popup::context_menu(opener).frame(menu_frame()).show(|ui| menu_body(ui, contents)).map(|shown| shown.inner)
}

fn menu_body<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    ui.set_min_width(150.0);
    // The highlight on the plate's top edge.
    let slot = ui.painter().add(Shape::Noop);
    let inner = contents(ui);
    let top = ui.min_rect().expand2(vec2(5.0, 5.0));
    ui.painter().set(slot, top_light(top, round(10.0), 0.07));
    inner
}

/// One row of a [`menu`]: 28 tall, lighter under the pointer. `ticked` is `Some` in a menu of
/// choices, which keeps room for the tick at its left: `Some(true)` for the one in use, with a
/// white tick. `swatch` draws a round dot of that colour before the words (a macro's colours).
pub fn menu_row(ui: &mut egui::Ui, ticked: Option<bool>, swatch: Option<Color32>, words: &str) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(words.to_owned(), font, TEXT);
    let before = if ticked.is_some() { 26.0 } else { 10.0 } + if swatch.is_some() { 21.0 } else { 0.0 };
    let wide = before + galley.size().x + 14.0;
    let wide = if ui.is_sizing_pass() { wide } else { wide.max(ui.available_width()) };
    let (rect, response) = ui.allocate_exact_size(vec2(wide, 28.0), Sense::click());
    let painter = ui.painter();
    if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 6.0, SEL);
    }
    if ticked == Some(true) {
        let tick = Rect::from_center_size(pos2(rect.min.x + 14.0, rect.center().y), vec2(12.0, 12.0));
        icons::paint(painter, Icon::Check, tick, TEXT);
    }
    if let Some(colour) = swatch {
        let centre = pos2(rect.min.x + before - 15.0, rect.center().y);
        painter.circle_filled(centre, 6.5, Color32::from_black_alpha(128));
        painter.circle_filled(centre, 6.0, colour);
    }
    painter.galley(pos2(rect.min.x + before, rect.center().y - galley.size().y / 2.0), galley, TEXT);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::MenuItemRadio, response.enabled(), ticked == Some(true), words)
    });
    if response.clicked() {
        ui.close();
    }
    response
}

/// A line parting two groups of a [`menu`]'s rows.
pub fn menu_line(ui: &mut egui::Ui) {
    let wide = if ui.is_sizing_pass() { 0.0 } else { ui.available_width() };
    let (rect, _) = ui.allocate_exact_size(vec2(wide, 9.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y - 0.5, Stroke::new(1.0, Color32::from_black_alpha(128)));
    ui.painter().hline(rect.x_range(), rect.center().y + 0.5, Stroke::new(1.0, light(0.05)));
}

/// A row of a [`menu`] that can't be chosen now (Move Earlier on the first tile): its words
/// faint, nothing under the pointer, no click. `ticks` keeps the room for a tick at its left.
/// The caller says why (`quick_help::Hint::greyed`).
pub fn menu_row_greyed(ui: &mut egui::Ui, ticks: bool, words: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(words.to_owned(), FontId::proportional(13.0), TEXT_FAINT);
    let before = if ticks { 26.0 } else { 10.0 };
    let wide = before + galley.size().x + 14.0;
    let wide = if ui.is_sizing_pass() { wide } else { wide.max(ui.available_width()) };
    let (rect, response) = ui.allocate_exact_size(vec2(wide, 28.0), Sense::hover());
    ui.painter().galley(pos2(rect.min.x + before, rect.center().y - galley.size().y / 2.0), galley, TEXT_FAINT);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, false, words));
    response
}

/// How tall a [`menu_heading`] is.
pub const MENU_HEADING: f32 = 20.0;

/// A small heading over a group of a [`menu`]'s rows ("Slides go on with"): faint capitals in
/// the fixed-width face, nearer the rows under it than those over it. Nothing to click.
pub fn menu_heading(ui: &mut egui::Ui, words: &str) {
    let said = words.to_uppercase();
    let galley = spaced(ui, &said, fixed_semibold(9.5), TEXT_FAINT, 0.665);
    let wide = 8.0 + galley.size().x + 14.0;
    let wide = if ui.is_sizing_pass() { wide } else { wide.max(ui.available_width()) };
    let (rect, response) = ui.allocate_exact_size(vec2(wide, MENU_HEADING), Sense::hover());
    let at = pos2(rect.min.x + 8.0, rect.min.y + 6.0 + (12.0 - galley.size().y) / 2.0);
    ui.painter().galley(at, galley, TEXT_FAINT);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &said));
}

/// A row of a [`menu`] that opens another menu beside it (Scaling, At the End): as a
/// [`menu_row`], with a small arrow at its right. `ticks` keeps the room for a tick at its
/// left, as the rows of a menu of choices do. The menu it opens is a plate too, and its rows
/// are [`menu_row`]s. Returns the row's response, and what `contents` returned while it is open.
pub fn menu_sub<R>(
    ui: &mut egui::Ui,
    ticks: bool,
    words: &str,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> (egui::Response, Option<R>) {
    use egui::containers::menu::{MenuConfig, SubMenu};
    let galley = ui.painter().layout_no_wrap(words.to_owned(), FontId::proportional(13.0), TEXT);
    let before = if ticks { 26.0 } else { 10.0 };
    let wide = before + galley.size().x + 14.0 + 18.0;
    let wide = if ui.is_sizing_pass() { wide } else { wide.max(ui.available_width()) };
    let (rect, response) = ui.allocate_exact_size(vec2(wide, 28.0), Sense::click());
    // Under the words, which are drawn once it is known whether its menu is open.
    let ground = ui.painter().add(Shape::Noop);
    let config = MenuConfig::new().style(|style: &mut egui::Style| {
        egui::containers::menu::menu_style(style);
        style.visuals.window_fill = MENU;
        style.visuals.window_stroke = Stroke::new(1.0, Color32::BLACK);
        style.visuals.menu_corner_radius = round(10.0);
        style.spacing.menu_margin = egui::Margin::same(5);
    });
    let shown = SubMenu::new().config(config).show(ui, &response, |ui| menu_body(ui, contents));
    let painter = ui.painter();
    if response.hovered() || response.has_focus() || shown.is_some() {
        painter.set(ground, Shape::rect_filled(rect, 6.0, SEL));
    }
    painter.galley(pos2(rect.min.x + before, rect.center().y - galley.size().y / 2.0), galley, TEXT);
    let arrow = Rect::from_center_size(pos2(rect.max.x - 13.0, rect.center().y), vec2(11.0, 11.0));
    icons::paint(painter, Icon::ChevronRight, arrow, TEXT_DIM);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, response.enabled(), words));
    (response, shown.map(|shown| shown.inner))
}

// ───────────────────────────── fields ─────────────────────────────

/// Where the control `id` was last drawn, in this pass or the one before. Only looks: the
/// toolkit's `Context::read_response` acts on the control as well, and takes the keyboard from one
/// that has it at a click anywhere else, before the control is drawn. A field with a list under it
/// keeps the keyboard at a click in the list, and could no longer.
pub fn drawn_at(ctx: &egui::Context, id: egui::Id) -> Option<Rect> {
    ctx.viewport(|viewport| {
        let drawn = viewport.this_pass.widgets.get(id).or_else(|| viewport.prev_pass.widgets.get(id));
        drawn.map(|control| control.rect)
    })
}

/// A field to type in, whose text the caller keeps while it is typed (a message to show, a
/// search): a window `rect`, with egui's own text box in it. `faint` is said while it is empty.
/// For a setting that is kept on leaving the field, use [`edit_field`], which keeps the draft.
pub fn text_field(ui: &mut egui::Ui, rect: Rect, id: egui::Id, text: &mut String, faint: &str) -> egui::Response {
    field_in_window(ui, rect, id, text, faint, FontId::proportional(13.0), Align2::LEFT_CENTER)
}

fn field_in_window(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    text: &mut String,
    faint: &str,
    font: FontId,
    align: Align2,
) -> egui::Response {
    window(ui.painter(), rect, 6.0);
    let inner = Rect::from_min_max(pos2(rect.min.x + 9.0, rect.min.y + 1.0), pos2(rect.max.x - 9.0, rect.max.y - 1.0));
    let field = egui::TextEdit::singleline(text)
        .id(id)
        .hint_text(egui::RichText::new(faint).color(TEXT_FAINT).font(font.clone()))
        .font(font)
        .background_color(Color32::TRANSPARENT)
        .frame(egui::Frame::new())
        .align(align)
        .desired_width(inner.width());
    let response = ui.put(inner, field);
    if response.has_focus() {
        ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, SEL), StrokeKind::Inside);
    }
    response
}

/// Gives the field `id` the keyboard with all of its text selected, to type over: a new thing's
/// name, the moment + made it.
pub fn select_all(ui: &egui::Ui, id: egui::Id, text: &str) {
    ui.memory_mut(|memory| memory.request_focus(id));
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let whole =
        egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
    state.cursor.set_char_range(Some(whole));
    egui::TextEdit::store_state(ui.ctx(), id, state);
}

/// What [`EditField::show`] gives back.
pub struct Edited {
    /// The text box's response: give it its hint.
    pub response: egui::Response,
    /// What was typed, once, on the pass the field is left with something new to keep.
    pub kept: Option<String>,
}

/// A field for a setting kept where it stands (a name, a length of time): it shows `current`,
/// keeps what is typed as a draft while it has the keyboard, and gives the new text back once:
/// on Return or on leaving the field. Escape drops the draft and the old text stays. The text
/// is trimmed; one that is empty is not taken (the old one stays) unless
/// [`EditField::takes_empty`] says an empty field means something; one the same as `current`
/// gives nothing. No tab keeps a draft of its own.
#[derive(Clone, Copy, Debug)]
pub struct EditField<'a> {
    id: egui::Id,
    current: &'a str,
    faint: &'a str,
    takes_empty: bool,
    fixed_width: bool,
    centred: bool,
}

impl<'a> EditField<'a> {
    /// The field `id` (made from its item's id), showing `current`.
    pub fn new(id: egui::Id, current: &'a str) -> EditField<'a> {
        EditField { id, current, faint: "", takes_empty: false, fixed_width: false, centred: false }
    }

    /// What it says, faintly, while it is empty.
    #[must_use]
    pub fn faint(self, faint: &'a str) -> EditField<'a> {
        EditField { faint, ..self }
    }

    /// Emptied, it gives the empty text back (a timer's "Stops at", emptied, means never).
    #[must_use]
    pub fn takes_empty(self) -> EditField<'a> {
        EditField { takes_empty: true, ..self }
    }

    /// Set in the fixed-width face, as figures are (a length of time, seconds).
    #[must_use]
    pub fn fixed_width(self) -> EditField<'a> {
        EditField { fixed_width: true, ..self }
    }

    /// Centres the text in the field.
    #[must_use]
    pub fn centred(self) -> EditField<'a> {
        EditField { centred: true, ..self }
    }

    /// Draws it in the window `rect`.
    pub fn show(self, ui: &mut egui::Ui, rect: Rect) -> Edited {
        let EditField { id, current, faint, takes_empty, fixed_width, centred } = self;
        let draft_id = id.with("draft");
        let mut text = ui.data(|data| data.get_temp::<String>(draft_id)).unwrap_or_else(|| current.to_owned());
        let font = if fixed_width { crate::studio::fixed(13.0) } else { FontId::proportional(13.0) };
        let align = if centred { Align2::CENTER_CENTER } else { Align2::LEFT_CENTER };
        let response = field_in_window(ui, rect, id, &mut text, faint, font, align);
        let mut kept = None;
        if response.lost_focus() {
            let dropped = ui.input(|input| input.key_pressed(egui::Key::Escape));
            let typed = text.trim();
            if !dropped && typed != current.trim() && (takes_empty || !typed.is_empty()) {
                kept = Some(typed.to_owned());
            }
            ui.data_mut(|data| data.remove::<String>(draft_id));
            ui.ctx().request_repaint();
        } else if response.has_focus() {
            ui.data_mut(|data| data.insert_temp(draft_id, text));
        } else if ui.data(|data| data.get_temp::<String>(draft_id)).is_some() {
            ui.data_mut(|data| data.remove::<String>(draft_id));
        }
        Edited { response, kept }
    }
}

/// An [`EditField`] for a name: `current` in the window `rect`, `faint` while it is empty; an
/// empty name is not taken.
pub fn edit_field(ui: &mut egui::Ui, rect: Rect, id: egui::Id, current: &str, faint: &str) -> Edited {
    EditField::new(id, current).faint(faint).show(ui, rect)
}

// ───────────────────────────── cards ─────────────────────────────

/// A card: one plate for every row in every tab, [`CARD_TALL`] at least. Left to right it holds
/// a lamp, the name in the user's words, a readout in a [`window`] if there is one, its keys,
/// and ⋯. A click on the card away from its keys folds its settings out below it.
#[derive(Clone, Copy, Debug)]
pub struct Card {
    id: egui::Id,
    open: bool,
    lamp: Option<Option<Color32>>,
    tall: f32,
    folds: bool,
    clicks: bool,
}

/// What [`Card::show`] gives back.
pub struct CardShown<R, F> {
    /// What the head's contents returned.
    pub inner: R,
    /// What the fold's contents returned, while the card is open.
    pub fold: Option<F>,
    /// The card's own response: add its hint and its right-click menu. Ask [`Self::toggled`],
    /// not `head.clicked()`, whether to open or close the fold.
    pub head: egui::Response,
    toggled: bool,
}

impl<R, F> CardShown<R, F> {
    /// Whether the card was asked to open its fold, or close it (or, a card with no fold, to do
    /// what a click on it does): a click on it away from its keys, or Return or Space while it
    /// has the keyboard. Only a click on its own: the later clicks of a double-click or a
    /// triple-click (as those used to opening settings so give) ask nothing, since their first
    /// has done it.
    pub fn toggled(&self) -> bool {
        self.toggled
    }
}

impl Card {
    const HEAD_LEFT: f32 = 11.0;
    const HEAD_RIGHT: f32 = 8.0;
    const LAMP_ROOM: f32 = 6.0 + 8.0;

    /// The width given to the card header after its insets and lamp.
    pub fn head_width(&self, width: f32) -> f32 {
        width - Self::HEAD_LEFT - Self::HEAD_RIGHT - if self.lamp.is_some() { Self::LAMP_ROOM } else { 0.0 }
    }

    /// A card for the thing `id` stands for (its item's id, so its lamp and fold stay its own
    /// when the list changes).
    pub fn new(id: egui::Id) -> Card {
        Card { id, open: false, lamp: None, tall: CARD_TALL, folds: true, clicks: true }
    }

    /// Whether its fold is open.
    #[must_use]
    pub fn open(self, open: bool) -> Card {
        Card { open, ..self }
    }

    /// A lamp at its left, centred on its height: dark for `None`, else lit in that colour
    /// (orange on screen, green running).
    #[must_use]
    pub fn lamp(self, lit: Option<Color32>) -> Card {
        Card { lamp: Some(lit), ..self }
    }

    /// A card taller than the usual (a saved message with two lines under its name), or slimmer (a track).
    #[must_use]
    pub fn tall(self, tall: f32) -> Card {
        Card { tall, ..self }
    }

    /// A card with nothing to fold out, which does nothing itself: it takes no click and never
    /// the keyboard, and is not lighter under the pointer. Its keys are what it does.
    #[must_use]
    pub fn plain(self) -> Card {
        Card { folds: false, clicks: false, ..self }
    }

    /// A [`Card::plain`] card that does something when clicked (a caption screen's puts its
    /// captions on): it takes the click and the keyboard, and the caller acts on
    /// [`CardShown::toggled`].
    // The Translation tab's cards are the first to need this; it is not rebuilt on the kit yet.
    #[cfg_attr(not(test), allow(dead_code))]
    #[must_use]
    pub fn pressed(self) -> Card {
        Card { clicks: true, ..self }
    }

    /// Draws the card across the width there is. `head` is given the row inside the card's
    /// padding, right of its lamp, to place the name, the readout and the keys in (keys lie over
    /// the card, so a click on one is that key's alone). `fold` draws the settings, top down,
    /// while the card is open: use [`fold_row`] for each. The fold grows down over
    /// [`FOLD_GROWS`] and closes at once.
    ///
    /// `cx` is whatever both need to read and change (the tab's state, what was asked of the
    /// card): it is lent to `head`, then to `fold`, so the two never hold it at once and
    /// neither has to capture it.
    pub fn show<C: ?Sized, R, F>(
        self,
        ui: &mut egui::Ui,
        cx: &mut C,
        head: impl FnOnce(&mut egui::Ui, Rect, &mut C) -> R,
        fold: impl FnOnce(&mut egui::Ui, &mut C) -> F,
    ) -> CardShown<R, F> {
        self.show_with_underlay(ui, cx, |_, _, _| {}, head, fold)
    }

    /// Like [`Self::show`], with something that takes the pointer under the card's own click:
    /// `underlay` is given the same row as `head`, before the card's click is made, so what it
    /// makes there (the grip a timer or a macro is dragged by) lies under the card, which lies
    /// under its keys. A click is the card's; a drag reaches the grip.
    pub fn show_with_underlay<C: ?Sized, R, F>(
        self,
        ui: &mut egui::Ui,
        cx: &mut C,
        underlay: impl FnOnce(&egui::Ui, Rect, &mut C),
        head: impl FnOnce(&mut egui::Ui, Rect, &mut C) -> R,
        fold: impl FnOnce(&mut egui::Ui, &mut C) -> F,
    ) -> CardShown<R, F> {
        let Card { id, open, lamp: card_lamp, tall, folds, clicks } = self;
        let width = ui.available_width();
        let slot = ui.painter().add(Shape::Noop);
        let (top, _) = ui.allocate_exact_size(vec2(width, tall), Sense::hover());
        let mut row = Rect::from_min_max(
            pos2(top.min.x + Self::HEAD_LEFT, top.min.y + 7.0),
            pos2(top.max.x - Self::HEAD_RIGHT, top.max.y - 7.0),
        );
        if let Some(lit) = card_lamp {
            lamp(ui, pos2(row.min.x + 3.0, top.center().y), 6.0, id.with("card lamp"), lit, Pace::Lamp);
            row.min.x += Self::LAMP_ROOM;
        }
        underlay(ui, row, cx);
        // The card takes clicks over its underlay, and its keys, made after it, over the card.
        let back = ui.interact(top, id.with("card"), if clicks { Sense::click() } else { Sense::hover() });
        let inner = head(ui, row, cx);
        // The fold: laid out in full under the card, shown as far as it has grown.
        let grown_id = id.with("fold height");
        let mut whole = top;
        let mut folded = None;
        if open && folds {
            let full: Option<f32> = ui.data(|data| data.get_temp(grown_id));
            let part = match full {
                Some(_) => glide(ui.ctx(), id.with("fold"), 1.0, FOLD_GROWS, Ease::Settle),
                None => {
                    // Not measured yet: it starts closed, and grows from the next frame.
                    ui.data_mut(|data| data.insert_temp(id.with("fold"), Glide::resting(0.0)));
                    ui.ctx().request_repaint();
                    0.0
                }
            };
            let shown = full.unwrap_or(0.0) * part.clamp(0.0, 1.0);
            let room = Rect::from_min_size(top.left_bottom(), vec2(width, f32::INFINITY));
            let inside = Rect::from_min_max(room.min + vec2(11.0, 10.0), pos2(room.max.x - 11.0, room.max.y));
            let mut child =
                ui.new_child(egui::UiBuilder::new().max_rect(inside).layout(egui::Layout::top_down(egui::Align::Min)));
            let shows = Rect::from_min_size(room.min, vec2(width, shown));
            child.set_clip_rect(shows.intersect(ui.clip_rect()));
            child.spacing_mut().item_spacing = vec2(8.0, 7.0);
            folded = Some(fold(&mut child, cx));
            let measured = child.min_rect().max.y + 11.0 - room.min.y;
            if full != Some(measured) {
                ui.data_mut(|data| data.insert_temp(grown_id, measured));
                ui.ctx().request_repaint();
            }
            ui.allocate_rect(shows, Sense::hover());
            whole = top.union(shows);
        } else if ui.data(|data| data.get_temp::<f32>(grown_id)).is_some() {
            ui.data_mut(|data| {
                data.remove::<f32>(grown_id);
                data.remove::<Glide>(id.with("fold"));
            });
        }
        // The plate, behind all of it: the card's face, and under it the fold as the same plate
        // grown longer, with a dark hairline where the card ended.
        let corner = round(CARD_CORNER);
        let hovered = clicks && back.hovered();
        let mut shapes = vec![Shape::rect_filled(whole.translate(vec2(0.0, 1.0)), corner, Color32::BLACK)];
        let below = whole.max.y - top.max.y;
        if below > 0.0 {
            shapes.push(Shape::rect_filled(whole, corner, PLATE[1]));
            shapes.extend(graded(top, CornerRadius { sw: 0, se: 0, ..corner }, if hovered { PLATE_HI } else { PLATE }));
            shapes.push(Shape::hline(top.x_range(), top.max.y + 0.5, Stroke::new(1.0, Color32::from_black_alpha(140))));
            shapes.push(Shape::hline(top.x_range(), top.max.y + 1.5, Stroke::new(1.0, light(0.04))));
        } else {
            shapes.extend(graded(top, corner, if hovered { PLATE_HI } else { PLATE }));
        }
        shapes.push(top_light(top, corner, 0.06));
        ui.painter().set(slot, Shape::Vec(shapes));
        if back.has_focus() {
            focus_ring(ui.painter(), whole, CARD_CORNER);
        }
        let toggled = back.clicked() && !back.double_clicked() && !back.triple_clicked();
        CardShown { inner, fold: folded, head: back, toggled }
    }
}

/// Words drawn in `cell` say the whole of themselves on hover while they are cut short
/// (`whole`), with Quick Help on or off; not cut, the cell says nothing.
fn whole_on_hover(ui: &egui::Ui, cell: Rect, id: egui::Id, whole: Option<&str>) {
    use crate::quick_help::Hint;
    let Some(whole) = whole else { return };
    ui.interact(cell, id, Sense::hover()).full_name(whole.to_owned());
}

/// One row of a card's fold: `caption` in capitals, [`CAPTION`] wide (cut short with "…" when
/// it is longer, and then said whole on hover), then a field [`FIELD`]
/// tall, which `field` draws in the rectangle it is given (a [`text_field`], a [`choice`], a
/// key). Every change is kept on leaving the field or pressing Return: a fold has no Done key.
pub fn fold_row<R>(ui: &mut egui::Ui, caption: &str, field: impl FnOnce(&mut egui::Ui, Rect) -> R) -> R {
    fold_row_with_caption_size(ui, caption, FIELD, 10.5, field)
}

/// A fold row whose caption uses the given type size in the same 62-point space.
pub fn fold_row_with_caption_size<R>(
    ui: &mut egui::Ui,
    caption: &str,
    tall: f32,
    caption_size: f32,
    field: impl FnOnce(&mut egui::Ui, Rect) -> R,
) -> R {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
    let font = fixed_semibold(caption_size);
    let words = crate::studio::spaced_within(ui, &caption.to_uppercase(), font, TEXT_DIM, 0.6, CAPTION);
    let cell = Rect::from_min_size(row.min, vec2(CAPTION, row.height()));
    whole_on_hover(ui, cell, ui.scope_id().with(("fold caption", caption)), words.elided.then_some(caption));
    ui.painter().galley(pos2(row.min.x, row.center().y - words.size().y / 2.0), words, TEXT_DIM);
    field(ui, row.with_min_x(row.min.x + CAPTION + 8.0))
}

/// A row of a fold for an on/off setting: what it is (`name`) and what it does (`about`, small
/// and faint) at the left, [`off_on`] at the right. Words too long for their room are cut short
/// with "…" and said whole on hover. Returns the pair's responses and the choice, when a click
/// changed it.
pub fn fold_switch(
    ui: &mut egui::Ui,
    id: egui::Id,
    name: &str,
    about: &str,
    on: bool,
) -> ([egui::Response; 2], Option<bool>) {
    let (keys, chosen, _) = fold_switch_with_field(ui, id, name, about, on, None);
    (keys, chosen)
}

/// A fold switch with room for an optional field just to the left of the keys.
pub fn fold_switch_with_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    name: &str,
    about: &str,
    on: bool,
    field_width: Option<f32>,
) -> ([egui::Response; 2], Option<bool>, Option<Rect>) {
    let pair = off_on_width(ui);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let field = field_width.map(|width| {
        Rect::from_min_size(pos2(row.max.x - pair - 8.0 - width, row.center().y - ROCKER / 2.0), vec2(width, ROCKER))
    });
    let room = row.width() - pair - 8.0 - field_width.map_or(0.0, |width| width + 8.0);
    let name_line = crate::studio::spaced_within(ui, name, crate::studio::semibold(12.5), TEXT, 0.0, room);
    let about_line = crate::studio::spaced_within(ui, about, FontId::proportional(11.0), TEXT_FAINT, 0.0, room);
    let (name_tall, block) = (name_line.size().y, name_line.size().y + about_line.size().y);
    let top = row.center().y - block / 2.0;
    // Either line cut short, both are said whole on hover.
    let whole = (name_line.elided || about_line.elided).then(|| format!("{name}\n{about}"));
    let cell = Rect::from_min_size(pos2(row.min.x, top), vec2(room.max(0.0), block));
    whole_on_hover(ui, cell, id.with("words"), whole.as_deref());
    ui.painter().galley(pos2(row.min.x, top), name_line, TEXT);
    ui.painter().galley(pos2(row.min.x, top + name_tall), about_line, TEXT_FAINT);
    let (keys, chosen) = off_on(ui, pos2(row.max.x - pair, row.center().y - ROCKER / 2.0), id, on);
    (keys, chosen, field)
}

// ───────────────────────────── pages ─────────────────────────────

/// What a page keeps while it is drawn, for its heading and its fades.
#[derive(Clone, Copy, Debug)]
struct PageNow {
    /// What shows of the page.
    view: Rect,
    /// Whether a heading has been drawn, or the page said it begins without one.
    begun: bool,
    /// Where the page's contents begin (it moves with the scrolling): only a heading that
    /// starts there stays put.
    top: f32,
    /// Where the heading that stays put ends.
    heading_ends: Option<f32>,
}

fn page_id() -> egui::Id {
    egui::Id::unique("kit page being drawn")
}

/// A tab's page: `contents`, where `ui` has got to, as tall as they are. It doesn't scroll itself:
/// it is part of the page `ui` scrolls in, and shows from the top of `ui`'s clip, or from its own
/// top once that is under it, to the clip's foot.
/// A [`heading`] it starts with stays put there and the cards pass under it, fading over the 24 pt
/// below it; a page that starts with anything else (a plate, a notice) scrolls whole, and fades
/// over its top 26 pt instead. At the foot the last 26 pt fade. Each fade shows only while there is
/// more that way. Returns what `contents` did.
pub fn page<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let room = ui.available_rect_before_wrap();
    let clip = ui.clip_rect();
    let view = Rect::from_min_max(pos2(room.min.x, room.min.y.max(clip.min.y)), pos2(room.max.x, clip.max.y));
    let begins = PageNow { view, begun: false, top: room.min.y, heading_ends: None };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(room));
    child.set_clip_rect(view.intersect(clip));
    ui.data_mut(|data| data.insert_temp(page_id(), begins));
    let did = contents(&mut child);
    let now: Option<PageNow> = ui.data(|data| data.get_temp(page_id()));
    ui.data_mut(|data| data.remove::<PageNow>(page_id()));
    let whole = child.min_rect();
    ui.advance_cursor_after_rect(whole);
    if !view.is_positive() {
        return did;
    }
    let (above, below) = more_each_way(view.min.y - whole.min.y, whole.height(), view.height());
    let painter = ui.painter().with_clip_rect(view.intersect(clip));
    if above {
        let (from, tall) = match now.and_then(|now| now.heading_ends) {
            Some(ends) => (ends, 24.0),
            None => (view.min.y, 26.0),
        };
        fade(&painter, Rect::from_min_max(pos2(view.min.x, from), pos2(view.max.x, from + tall)), false);
    }
    if below {
        fade(&painter, view.with_min_y(view.max.y - 26.0), true);
    }
    did
}

/// What lies under `band` goes over into the panel's colour, toward its foot or toward its top.
pub fn fade(painter: &egui::Painter, band: Rect, toward_foot: bool) {
    let (solid, clear) = (PANEL, Color32::TRANSPARENT);
    let (top, foot) = if toward_foot { (clear, solid) } else { (solid, clear) };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(band.left_top(), top);
    mesh.colored_vertex(band.right_top(), top);
    mesh.colored_vertex(band.left_bottom(), foot);
    mesh.colored_vertex(band.right_bottom(), foot);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}

/// Whether a page scrolled `offset` down, `content` tall in a view `view` tall, has more above
/// what shows, and more below it.
pub fn more_each_way(offset: f32, content: f32, view: f32) -> (bool, bool) {
    (offset > 1.0, content - offset - view > 1.0)
}

/// What [`heading`] gives back.
pub struct Heading {
    /// The row, to place anything else in it (left of the +).
    pub row: Rect,
    /// The + key, when the heading has one: add its hint, and make the thing on its click.
    pub add: Option<egui::Response>,
}

/// A heading row: `title` in small capitals at the left and, where things can be added
/// (`add`), a small + key at the right. One that a [`page`] starts with is [`HEADING`] tall
/// (the row it gives back is the lower [`SUBHEADING`] of that, where its words stand) and stays
/// put while the page scrolls; any other (a later one, or the first after a notice or a plate)
/// is [`SUBHEADING`] tall and scrolls with the cards. After a page's first heading, and
/// whatever else is placed in its row, call [`under_heading`], so the cards pass under it
/// (it does nothing after a heading that scrolls).
pub fn heading(ui: &mut egui::Ui, title: &str, add: bool) -> Heading {
    let now: Option<PageNow> = ui.data(|data| data.get_temp(page_id()));
    // Only the heading the page starts with stays put: one that comes after anything else (a
    // notice, a plate) scrolls with it, and so never covers what is above it.
    let first = now.is_some_and(|now| !now.begun && (ui.cursor().min.y - now.top).abs() < 0.5);
    let tall = if first { HEADING } else { SUBHEADING };
    if !first {
        ui.add_space(4.0);
        if let Some(mut now) = now.filter(|now| !now.begun) {
            now.begun = true;
            ui.data_mut(|data| data.insert_temp(page_id(), now));
        }
    }
    let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
    // The first heading is drawn where the page's view begins, wherever the page has scrolled.
    let row = match now.filter(|_| first) {
        Some(mut now) => {
            // Its room above is part of the row: what is in it stands in the lower 28 points.
            let top = now.view.min.y + (HEADING - SUBHEADING);
            let row = Rect::from_min_size(pos2(place.min.x, top), vec2(place.width(), SUBHEADING));
            now.begun = true;
            now.heading_ends = Some(row.max.y);
            ui.data_mut(|data| data.insert_temp(page_id(), now));
            row
        }
        None => place,
    };
    let font = fixed_semibold(11.5);
    paint_spaced(ui, row.left_center(), Align2::LEFT_CENTER, &title.to_uppercase(), font, TEXT_DIM, 0.6);
    let add = add.then(|| {
        let plus = Rect::from_min_size(pos2(row.max.x - 28.0, row.center().y - 13.0), vec2(28.0, 24.0));
        let id = egui::Id::unique(("tab heading +", title));
        let (response, face) = key(ui, plus, id, &Key::small().corner(7.0));
        icons::paint(ui.painter(), Icon::Plus, Rect::from_center_size(face.center(), egui::Vec2::splat(12.0)), TEXT);
        response
    });
    Heading { row, add }
}

/// Marks a page as begun without a heading (it starts with a plate): nothing stays put, and
/// its top fades while there is more above. A page whose first thing is a [`heading`] doesn't
/// call this.
// The Messages tab is the one page that starts so, and it is not rebuilt on the kit yet.
#[cfg_attr(not(test), allow(dead_code))]
pub fn no_heading(ui: &egui::Ui) {
    if let Some(mut now) = ui.data(|data| data.get_temp::<PageNow>(page_id())) {
        now.begun = true;
        ui.data_mut(|data| data.insert_temp(page_id(), now));
    }
}

/// From here on down, what the page draws passes under its first heading: nothing of it is
/// drawn, or takes the pointer, over the heading's row. Call it once the heading's row is
/// complete.
pub fn under_heading(ui: &mut egui::Ui) {
    if let Some(ends) = ui.data(|data| data.get_temp::<PageNow>(page_id())).and_then(|now| now.heading_ends) {
        let clip = ui.clip_rect();
        ui.set_clip_rect(clip.with_min_y(clip.min.y.max(ends)));
    }
}

/// A note on a page (nothing here yet; what a tab is for): plain small text, not capitals.
pub fn note(ui: &mut egui::Ui, words: &str) {
    ui.label(egui::RichText::new(words).size(12.0).color(TEXT_FAINT));
}

// ───────────────────────────── names ─────────────────────────────

/// What a new thing is called: `base` ("Timer"), or the first of "Timer 2", "Timer 3"… that
/// none of `taken` has. + makes the thing at once under this name, open, with the name
/// selected to type over.
pub fn fresh_name<'a>(taken: impl IntoIterator<Item = &'a str>, base: &str) -> String {
    let taken: std::collections::HashSet<&str> = taken.into_iter().collect();
    let mut name = base.to_owned();
    let mut next = 2_u64;
    while taken.contains(name.as_str()) {
        name = format!("{base} {next}");
        next += 1;
    }
    name
}

/// The size a name is set at so it fits `room`: `usual` when it fits, else smaller in half
/// point steps down to `least` (8.5 for a layer key). `width_at` says how wide the name is at a
/// size. `None` when it doesn't fit even at `least`: say something shorter then, never cut it.
pub fn fitting_size(width_at: impl Fn(f32) -> f32, usual: f32, least: f32, room: f32) -> Option<f32> {
    let mut size = usual;
    loop {
        if width_at(size) <= room {
            return Some(size);
        }
        if size <= least {
            return None;
        }
        size = (size - 0.5).max(least);
    }
}

/// How a block of keys shares `width`, in rows `apart` from one another along a row. `needs`
/// is how wide each key's name makes it (its words and the room round them). While every name
/// fits, the keys stand in the rows `usual` gives (four, then three), each row's keys sharing
/// its width evenly. When one doesn't (another language: "Temporizadores"), each key takes the
/// width its word needs and they wrap as they fall, each row's keys then growing by the same
/// amount to fill it. No name is ever cut: a key alone in its row that still doesn't fit takes
/// the whole row. Returns each row's widths.
pub fn wrap_keys(needs: &[f32], usual: &[usize], width: f32, apart: f32) -> Vec<Vec<f32>> {
    let room = |count: usize| width - apart * count.saturating_sub(1) as f32;
    // The usual rows, when every name fits its even share.
    let mut rows = Vec::new();
    let mut at = 0;
    let mut fits = true;
    for &count in usual {
        let count = count.min(needs.len() - at);
        if count == 0 {
            break;
        }
        let even = room(count) / count as f32;
        fits &= needs[at..at + count].iter().all(|need| *need <= even);
        rows.push(vec![even; count]);
        at += count;
    }
    if fits && at == needs.len() {
        return rows;
    }
    // Otherwise as they fall: a key joins the row while its need still fits there.
    let mut rows: Vec<Vec<f32>> = Vec::new();
    let mut row: Vec<f32> = Vec::new();
    for &need in needs {
        let used: f32 = row.iter().sum::<f32>() + apart * row.len() as f32;
        if !row.is_empty() && used + need > width {
            rows.push(std::mem::take(&mut row));
        }
        row.push(need);
    }
    if !row.is_empty() {
        rows.push(row);
    }
    for row in &mut rows {
        let spare = room(row.len()) - row.iter().sum::<f32>();
        let each = spare / row.len() as f32;
        for wide in row.iter_mut() {
            *wide = (*wide + each).max(1.0);
        }
    }
    rows
}

// ───────────────────────────── one of each, for a picture ─────────────────────────────

/// What the sample page keeps between frames.
#[derive(Clone, Default)]
struct Sample {
    open: Option<usize>,
    running: bool,
    shown: bool,
    over: bool,
    counts: usize,
    name: String,
    stops_at: String,
    made: Vec<String>,
}

/// Testing aid: one of each part of the kit on a page, as a tab would use them, for a picture
/// (`SOFTPRESENTER_LIVE_TAB=kit` draws it in place of the open tab). It changes nothing but its
/// own sample, kept in the window's memory. It is also the worked example for a tab's page:
/// the heading and its +, a card with a lamp, a readout and keys, its fold with a field, a
/// choice and an OFF/ON pair, and a latching key.
pub fn sample_page(ui: &mut egui::Ui) {
    use crate::quick_help::Hint;
    let id = egui::Id::unique("kit sample");
    let mut sample: Sample = ui.data(|data| data.get_temp(id)).unwrap_or_else(|| Sample {
        open: Some(0),
        running: true,
        name: "Sermon".to_owned(),
        made: vec!["Timer".to_owned(), "Timer 2".to_owned()],
        ..Sample::default()
    });
    let head = heading(ui, "Kit", true);
    if let Some(add) = head.add
        && add.hint("Sample: + makes a thing at once, with a name of its own.").clicked()
    {
        let name = fresh_name(sample.made.iter().map(String::as_str), "Timer");
        sample.made.push(name);
    }
    under_heading(ui);
    ui.spacing_mut().item_spacing.y = CARD_APART;
    let kinds = ["Down from a length", "Down to a time of day", "Up"];
    // A card as a timer's: lamp, name, readout, two keys, ⋯, and its fold.
    let open = sample.open == Some(0);
    let lit = sample.running.then_some(OK);
    let card = Card::new(id.with(0)).open(open).lamp(lit);
    let shown = card.show(
        ui,
        &mut sample,
        |ui, row, sample| {
            let key_at = |place: f32| {
                Rect::from_min_size(
                    pos2(row.max.x - 30.0 - place * 42.0 - 36.0, row.center().y - 17.0),
                    vec2(36.0, 32.0),
                )
            };
            let readout =
                Rect::from_min_size(pos2(key_at(1.0).min.x - 8.0 - 96.0, row.center().y - 14.0), vec2(96.0, 28.0));
            let name = crate::studio::semibold(13.0);
            ui.painter().text(row.left_center(), Align2::LEFT_CENTER, &sample.name, name, TEXT);
            window(ui.painter(), readout, 6.0);
            let amount = lit_amount(ui.ctx(), id.with("readout"), sample.running, Pace::Lamp);
            let ink = mixed(OK, TEXT_FAINT, amount);
            paint_spaced(ui, readout.center(), Align2::CENTER_CENTER, "00:29:59", crate::studio::fixed(16.0), ink, 0.0);
            mark_key(ui, key_at(1.0), id.with("reset"), Icon::Back, 14.0, true).hint("Sample: a momentary key.");
            let icon = if sample.running { Icon::Pause } else { Icon::Play };
            if mark_key(ui, key_at(0.0), id.with("start"), icon, 12.0, false).hint("Sample: a momentary key.").clicked()
            {
                sample.running = !sample.running;
            }
            let more = Rect::from_center_size(pos2(row.max.x - 13.0, row.center().y), vec2(26.0, 26.0));
            let more =
                crate::studio::quiet_icon(ui, more, id.with("more"), Icon::More, 16.0, 0.6, None).hint("Sample: ⋯.");
            menu(&more, |ui| {
                menu_row(ui, None, None, "Duplicate").hint("Sample: a menu row.");
                menu_line(ui);
                menu_row(ui, None, None, "Delete").hint("Sample: a menu row.");
            });
        },
        |ui, sample| {
            fold_row(ui, "Name", |ui, rect| {
                let edited = edit_field(ui, rect, id.with("name"), &sample.name, "Name");
                edited.response.hint("Sample: a field that keeps what is typed when it is left.");
                if let Some(name) = edited.kept {
                    sample.name = name;
                }
            });
            fold_row(ui, "Counts", |ui, rect| {
                let field = choice(ui, rect, id.with("counts"), kinds[sample.counts], ChoiceLook::Window)
                    .hint("Sample: a choice that opens the app's menu.");
                menu(&field, |ui| {
                    for (at, kind) in kinds.iter().enumerate() {
                        if menu_row(ui, Some(at == sample.counts), None, kind).hint("Sample: a choice.").clicked() {
                            sample.counts = at;
                        }
                    }
                });
            });
            let (keys, chosen) = fold_switch(ui, id.with("over"), "Runs over", "Counts on past the end", sample.over);
            for key in keys {
                key.hint("Sample: an on/off setting.");
            }
            if let Some(on) = chosen {
                sample.over = on;
            }
            // A field of figures, which may be emptied: then it means never.
            fold_row(ui, "Stops at", |ui, rect| {
                let field = EditField::new(id.with("stops at"), &sample.stops_at).faint("Never");
                let edited = field.takes_empty().fixed_width().show(ui, rect);
                edited.response.hint("Sample: a field of figures, which may be left empty.");
                let changed = edited.kept.is_some();
                if let Some(typed) = edited.kept {
                    sample.stops_at = typed;
                }
                changed
            })
        },
    );
    // What the fold gives back: here, whether its last field changed, which stops the count.
    if shown.fold == Some(true) {
        sample.running = false;
    }
    let toggled = shown.toggled();
    shown.head.hint("Sample: a click on a card opens its fold.");
    if toggled {
        sample.open = if open { None } else { Some(0) };
        if !open {
            // Opened, its name is ready to type over.
            select_all(ui, id.with("name"), &sample.name);
        }
    }
    // A card as a message's: lamp, name, and a latching key that says Hide while it is up. It
    // has nothing to fold out, and takes a click for its right-click menu only.
    let lit = sample.shown.then_some(HOT);
    let shown = Card::new(id.with(1)).lamp(lit).plain().pressed().show(
        ui,
        &mut sample,
        |ui, row, sample| {
            ui.painter().text(row.left_center(), Align2::LEFT_CENTER, "Welcome", crate::studio::semibold(13.0), TEXT);
            let wide = word_key_width(ui, &["Show", "Hide"]);
            let rect = Rect::from_min_size(pos2(row.max.x - wide, row.center().y - 16.0), vec2(wide, 30.0));
            let words = if sample.shown { "Hide" } else { "Show" };
            if word_key(ui, rect, id.with("show"), words, sample.shown, true).hint("Sample: a latching key.").clicked()
            {
                sample.shown = !sample.shown;
            }
            sample.shown
        },
        |_, _| {},
    );
    let up = shown.inner;
    context_menu(&shown.head.no_hint(), |ui| {
        menu_row(ui, None, None, if up { "Hide" } else { "Show" }).hint("Sample: a right-click menu's row.");
    });
    let pick = heading(ui, "Made", false);
    let field = Rect::from_min_size(pos2(pick.row.max.x - 150.0, pick.row.center().y - 13.0), vec2(150.0, 26.0));
    let last = sample.made.last().cloned().unwrap_or_default();
    let field = choice(ui, field, id.with("made"), &last, ChoiceLook::Key).hint("Sample: a choice on a page.");
    menu(&field, |ui| {
        for name in &sample.made {
            menu_row(ui, Some(*name == last), None, name).hint("Sample: a choice.");
        }
    });
    note(ui, "A note under the cards is plain small text.");
    // The parts of a settings card: a joined strip, a lamp key, and keys of small capitals.
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), STRIP), Sense::hover());
    let half = (row.width() - 10.0) / 2.0;
    let parts = ["Fill", "Fit"];
    let strip_rect = Rect::from_min_size(row.min, vec2(half, STRIP));
    for (at, part) in strip(ui, strip_rect, id.with("strip"), &parts, usize::from(sample.over)).into_iter().enumerate()
    {
        if part.hint("Sample: one of a joined strip's parts.").clicked() {
            sample.over = at == 1;
        }
    }
    let lamp_rect = Rect::from_min_size(pos2(row.max.x - half, row.min.y), vec2(half, STRIP));
    if lamp_key(ui, lamp_rect, id.with("lamp key"), "Stays up", sample.shown)
        .hint("Sample: a key with a lamp, lit while its setting is on.")
        .clicked()
    {
        sample.shown = !sample.shown;
    }
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let mut x = row.min.x;
    for (salt, look, tall) in [("card key", CapsKey::card(), 28.0), ("sheet key", CapsKey::sheet(), 32.0)] {
        let wide = caps_key_width(ui, "Change\u{2026}", look);
        let rect = Rect::from_min_size(pos2(x, row.min.y), vec2(wide, tall));
        caps_key(ui, rect, id.with(salt), "Change\u{2026}", look).hint("Sample: a key of small capitals.");
        x += wide + 8.0;
    }
    ui.data_mut(|data| data.insert_temp(id, sample));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asking where a field was drawn, at a click elsewhere, leaves it the keyboard; the field gives it
    /// up as it is drawn, as ever.
    #[test]
    fn asking_where_a_field_was_drawn_takes_no_keyboard_from_it() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("a field");
        let mut words = String::new();
        let mut frame = |events: Vec<egui::Event>, focus: bool| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
                events,
                ..egui::RawInput::default()
            };
            let mut seen = (None, false);
            ctx.run_ui(input, |ui| {
                let at = super::drawn_at(ui.ctx(), id);
                seen = (at, ui.memory(|memory| memory.has_focus(id)));
                let field = ui.put(
                    Rect::from_min_size(pos2(10.0, 10.0), vec2(100.0, 20.0)),
                    egui::TextEdit::singleline(&mut words).id(id),
                );
                if focus {
                    field.request_focus();
                }
            })
            .drop_without_applying_deltas();
            seen
        };
        assert_eq!(frame(vec![], true).0, None, "not drawn yet");
        frame(vec![], false);
        let away = pos2(300.0, 200.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: away,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(away)], false);
        frame(vec![button(true)], false);
        let (at, kept) = frame(vec![button(false)], false);
        assert!(at.is_some_and(|at| at.contains(pos2(20.0, 20.0))), "{at:?}");
        assert!(kept, "asked in the frame of the click");
        assert!(!frame(vec![], false).1, "the field itself gave it up");
    }

    #[test]
    fn a_new_thing_takes_the_first_name_nothing_has() {
        // As the design's `freshName`: the base, then "base 2", "base 3"…
        assert_eq!(fresh_name([], "Timer"), "Timer");
        assert_eq!(fresh_name(["Sermon"], "Timer"), "Timer");
        assert_eq!(fresh_name(["Timer"], "Timer"), "Timer 2");
        assert_eq!(fresh_name(["Timer", "Timer 2"], "Timer"), "Timer 3");
        // A gap is filled: the first free one, not one past the highest.
        assert_eq!(fresh_name(["Timer", "Timer 3"], "Timer"), "Timer 2");
        // Only a whole name counts, to the letter.
        assert_eq!(fresh_name(["Timer 2", "timer", "Timers"], "Timer"), "Timer");
        assert_eq!(fresh_name(["Playlist", "Playlist 2", "Playlist 3"], "Playlist"), "Playlist 4");
        // In another language the base is that language's word.
        assert_eq!(fresh_name(["Temporizador"], "Temporizador"), "Temporizador 2");
    }

    fn lamp_after(pace: Pace, lit: bool, seconds: f64) -> f32 {
        let (lasts, ease) = pace.of(lit);
        let (from, to) = if lit { (0.0, 1.0) } else { (1.0, 0.0) };
        Glide::resting(from).toward(10.0, to, lasts, ease).at(10.0 + seconds)
    }

    #[test]
    fn the_screens_lamps_follow_the_transition_and_never_take_longer_than_two_seconds() {
        // A cut: at once.
        assert_eq!(lamp_after(Pace::screens(0.0), true, 0.0), 1.0);
        assert_eq!(lamp_after(Pace::screens(0.0), false, 0.0), 0.0);
        // A dissolve of 0.4 s: over 0.4 s, in a straight line, the same on and off.
        let pace = Pace::screens(0.4);
        assert!((lamp_after(pace, true, 0.2) - 0.5).abs() < 1e-4);
        assert!((lamp_after(pace, false, 0.2) - 0.5).abs() < 1e-4);
        assert_eq!(lamp_after(pace, true, 0.4), 1.0);
        // A dissolve of 1 s: Clear All is half-way at 500 ms and grey at 1 s.
        let pace = Pace::screens(1.0);
        assert!((lamp_after(pace, false, 0.5) - 0.5).abs() < 1e-4);
        assert!((lamp_after(pace, false, 0.25) - 0.75).abs() < 1e-4);
        assert_eq!(lamp_after(pace, false, 1.0), 0.0);
        // With 5 s set it is grey at 2 s, and half-way at 1 s.
        let pace = Pace::screens(5.0);
        assert_eq!(pace, Pace::Screens(LAMP_MAX));
        assert!((lamp_after(pace, false, 1.0) - 0.5).abs() < 1e-4);
        assert_eq!(lamp_after(pace, false, 2.0), 0.0);
    }

    #[test]
    fn every_other_lamp_lights_fast_and_dies_away_slowly() {
        assert_eq!(lamp_after(Pace::Lamp, true, f64::from(LAMP_ON)), 1.0);
        assert!(lamp_after(Pace::Lamp, true, 0.05) > 0.0 && lamp_after(Pace::Lamp, true, 0.05) < 1.0);
        assert!(lamp_after(Pace::Lamp, false, 0.2) > 0.0, "still dying away after 0.2 s");
        assert_eq!(lamp_after(Pace::Lamp, false, f64::from(LAMP_OFF)), 0.0);
        // Never brighter than lit, never darker than dark, all the way.
        for step in 0..=42 {
            let amount = lamp_after(Pace::Lamp, false, f64::from(step) / 100.0);
            assert!((0.0..=1.0).contains(&amount), "{step}: {amount}");
        }
    }

    #[test]
    fn a_value_sent_on_starts_from_where_it_has_got_to() {
        // Lit half-way and then cleared: it goes dark from half, not from full.
        let rising = Glide::resting(0.0).toward(0.0, 1.0, 1.0, Ease::Linear);
        let falling = rising.toward(0.5, 0.0, 1.0, Ease::Linear);
        assert!((falling.at(0.5) - 0.5).abs() < 1e-4);
        assert!((falling.at(1.0) - 0.25).abs() < 1e-4);
        assert_eq!(falling.at(1.5), 0.0);
        // Told again where it is going, it doesn't start over.
        assert_eq!(rising.toward(0.5, 1.0, 1.0, Ease::Linear), rising);
        // Nothing to take: at once.
        assert_eq!(Glide::resting(0.0).toward(3.0, 1.0, 0.0, Ease::Linear).at(3.0), 1.0);
        assert!(Glide::resting(1.0).arrived(0.0));
    }

    #[test]
    fn the_timing_curves_are_the_designs() {
        for ease in [Ease::Linear, Ease::In, Ease::Out, Ease::Spring, Ease::Settle] {
            assert!(ease.at(0.0).abs() < 1e-3, "{ease:?} starts at 0");
            assert!((ease.at(1.0) - 1.0).abs() < 1e-3, "{ease:?} ends at 1");
        }
        // ease-in is behind a straight line, ease-out ahead of it.
        assert!(Ease::In.at(0.5) < 0.5 && Ease::Out.at(0.5) > 0.5);
        // CSS's ease-in at half its time is 0.3154, ease-out 0.6846.
        assert!((Ease::In.at(0.5) - 0.3154).abs() < 2e-3, "{}", Ease::In.at(0.5));
        assert!((Ease::Out.at(0.5) - 0.6846).abs() < 2e-3, "{}", Ease::Out.at(0.5));
        // The spring goes past its place on the way home.
        let most = (0..=100).map(|step| Ease::Spring.at(step as f32 / 100.0)).fold(0.0, f32::max);
        assert!(most > 1.05 && most < 1.5, "{most}");
        // The fold's curve never does.
        assert!((0..=100).all(|step| Ease::Settle.at(step as f32 / 100.0) <= 1.0 + 1e-3));
    }

    #[test]
    fn keys_keep_four_and_three_while_every_name_fits() {
        let rows = wrap_keys(&[50.0, 70.0, 45.0, 60.0, 50.0, 48.0, 90.0], &[4, 3], 340.0, 5.0);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], vec![(340.0 - 15.0) / 4.0; 4]);
        assert_eq!(rows[1], vec![(340.0 - 10.0) / 3.0; 3]);
        // Six keys (no seventh tab): four, then two.
        let rows = wrap_keys(&[50.0; 6], &[4, 3], 340.0, 5.0);
        assert_eq!((rows[0].len(), rows[1].len()), (4, 2));
        assert_eq!(rows[1], vec![(340.0 - 5.0) / 2.0; 2]);
    }

    #[test]
    fn keys_wrap_as_they_fall_when_a_name_does_not_fit() {
        // One name wider than a quarter of the row: each key takes what its word needs.
        let needs = [130.0, 86.0, 84.0, 60.0, 96.0, 60.0, 104.0];
        let rows = wrap_keys(&needs, &[4, 3], 340.0, 5.0);
        assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), [3, 4], "three, then four");
        let mut at = 0;
        for row in &rows {
            let across: f32 = row.iter().sum::<f32>() + 5.0 * (row.len() - 1) as f32;
            assert!((across - 340.0).abs() < 0.01, "each row fills the width: {across}");
            for wide in row {
                assert!(*wide >= needs[at], "no name is cut: {wide} for {}", needs[at]);
                at += 1;
            }
        }
        // The keys of a row grow by the same amount.
        let grown: Vec<f32> = rows[0].iter().zip(&needs).map(|(wide, need)| wide - need).collect();
        assert!(grown.windows(2).all(|pair| (pair[0] - pair[1]).abs() < 0.01), "{grown:?}");
        // Four, then three, when that is how they fall.
        let rows = wrap_keys(&[90.0, 100.0, 60.0, 70.0, 60.0, 60.0, 80.0], &[4, 3], 340.0, 5.0);
        assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), [4, 3]);
        // A name wider than the whole row still gets a row to itself.
        let rows = wrap_keys(&[400.0, 50.0], &[4, 3], 340.0, 5.0);
        assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1]);
        assert!(wrap_keys(&[], &[4, 3], 340.0, 5.0).is_empty());
    }

    #[test]
    fn a_name_shrinks_in_half_points_and_no_further_than_its_least() {
        // Six points wide for each point of size.
        let wide = |size: f32| size * 6.0;
        assert_eq!(fitting_size(wide, 11.0, 8.5, 70.0), Some(11.0), "fits as it is");
        assert_eq!(fitting_size(wide, 11.0, 8.5, 64.0), Some(10.5));
        assert_eq!(fitting_size(wide, 11.0, 8.5, 57.5), Some(9.5));
        assert_eq!(fitting_size(wide, 11.0, 8.5, 51.0), Some(8.5), "8.5 at the least");
        assert_eq!(fitting_size(wide, 11.0, 8.5, 50.0), None, "smaller than that it is never set");
    }

    #[test]
    fn a_page_fades_only_where_there_is_more() {
        assert_eq!(more_each_way(0.0, 100.0, 200.0), (false, false), "all of it shows");
        assert_eq!(more_each_way(0.0, 300.0, 200.0), (false, true));
        assert_eq!(more_each_way(40.0, 300.0, 200.0), (true, true));
        assert_eq!(more_each_way(100.0, 300.0, 200.0), (true, false), "at its foot");
    }

    #[test]
    fn colours_mix_as_the_design_mixes_them() {
        assert_eq!(mixed(HOT, KEY, 0.0), KEY);
        assert_eq!(mixed(HOT, KEY, 1.0), HOT);
        // 22% of the on-screen orange in the key's grey: a lit layer key's face.
        assert_eq!(mixed(HOT, KEY, 0.22), Color32::from_rgb(0x5e, 0x36, 0x2b));
    }

    /// Draws one frame of `contents` in a window of its own at `time`, after `events`.
    fn frame(ctx: &egui::Context, time: f64, events: Vec<egui::Event>, contents: &mut dyn FnMut(&mut egui::Ui)) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(360.0, 600.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| contents(ui)).drop_without_applying_deltas();
    }

    #[test]
    fn counts_menu_fits_its_longest_row() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("counts menu opener");
        let field = Rect::from_min_size(pos2(25.0, 30.0), vec2(140.0, FIELD));
        let rows = ["Down from a length", "Down to a time of day", "Up"];
        let mut widest = 0.0_f32;
        let popup = id.with("popup");
        for step in 0..4 {
            frame(&ctx, f64::from(step) * 0.1, Vec::new(), &mut |ui| {
                let opener = ui.interact(field, id, Sense::click());
                if step == 0 {
                    egui::Popup::open_id(&ctx, egui::Popup::default_response_id(&opener));
                }
                menu(&opener, |ui| {
                    for words in rows {
                        widest = widest.max(
                            ui.painter().layout_no_wrap(words.to_owned(), FontId::proportional(13.0), TEXT).size().x,
                        );
                        menu_row(ui, Some(false), None, words);
                    }
                });
            });
        }
        let plate = ctx.memory(|memory| memory.area_rect(popup)).expect("menu plate");
        assert!((150.0..=widest + 60.0).contains(&plate.width()), "{plate:?}, longest text {widest}");
        assert!((plate.min.x - field.min.x).abs() <= 1.0 && plate.min.y >= field.max.y);
    }

    #[test]
    fn word_keys_paint_enabled_words_light_and_disabled_words_faint() {
        let ctx = egui::Context::default();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for (index, (words, enabled)) in [("Enabled", true), ("Disabled", false)].into_iter().enumerate() {
                let rect = Rect::from_min_size(pos2(10.0, 30.0 + index as f32 * 40.0), vec2(80.0, FIELD));
                let response = word_key(ui, rect, egui::Id::unique(words), words, false, enabled);
                assert!(!response.hovered());
            }
        });
        for (words, ink) in [("Enabled", TEXT), ("Disabled", TEXT_FAINT)] {
            assert!(output.shapes.iter().any(|clipped| {
                matches!(&clipped.shape, Shape::Text(text) if text.galley.text() == words && text.fallback_color == ink)
            }), "{words} is drawn in {ink:?}");
        }
        output.drop_without_applying_deltas();
    }

    /// The colour at `at` once `primitives` are drawn on `under`, as the GPU blends them:
    /// every triangle over the point, its vertices' premultiplied colours mixed where it lies.
    fn colour_at(primitives: &[egui::ClippedPrimitive], at: egui::Pos2, under: Color32) -> [f32; 3] {
        let mut colour = [under.r(), under.g(), under.b()].map(f32::from);
        for primitive in primitives {
            let egui::epaint::Primitive::Mesh(mesh) = &primitive.primitive else { continue };
            if !primitive.clip_rect.contains(at) {
                continue;
            }
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = triangle.map(|index| &mesh.vertices[index as usize]);
                let area = |p: egui::Pos2, q: egui::Pos2, r: egui::Pos2| (q - p).x * (r - p).y - (q - p).y * (r - p).x;
                let whole = area(a.pos, b.pos, c.pos);
                let weights =
                    [area(at, b.pos, c.pos), area(a.pos, at, c.pos), area(a.pos, b.pos, at)].map(|part| part / whole);
                if whole.abs() < 1e-6 || weights.iter().any(|weight| *weight < 0.0) {
                    continue;
                }
                let part = |channel: usize| {
                    weights[0] * f32::from(a.color.to_array()[channel])
                        + weights[1] * f32::from(b.color.to_array()[channel])
                        + weights[2] * f32::from(c.color.to_array()[channel])
                };
                let cover = part(3) / 255.0;
                for (channel, value) in colour.iter_mut().enumerate() {
                    *value = part(channel) + *value * (1.0 - cover);
                }
            }
        }
        colour
    }

    /// `colour` at `strength` (premultiplied, as the kit fades it) on `under`.
    fn faded_on(colour: Color32, strength: f32, under: Color32) -> [f32; 3] {
        let over = colour.gamma_multiply(strength);
        let cover = f32::from(over.a()) / 255.0;
        [(over.r(), under.r()), (over.g(), under.g()), (over.b(), under.b())]
            .map(|(over, under)| f32::from(over) + f32::from(under) * (1.0 - cover))
    }

    /// The mesh among `shapes`.
    fn mesh_of(shapes: &[Shape]) -> &egui::Mesh {
        shapes
            .iter()
            .find_map(|shape| if let Shape::Mesh(mesh) = shape { Some(&**mesh) } else { None })
            .expect("a mesh")
    }

    #[test]
    fn a_graded_fill_changes_colour_only_down_it() {
        // The owner, 11 December: "that gradient is kinda choppy". The fills were fans of
        // triangles from the middle, whose colour could change along a row; they are rows now.
        let rect = Rect::from_min_size(pos2(20.0, 30.0), vec2(300.0, 34.0));
        let card = round(CARD_CORNER);
        let head = CornerRadius { sw: 0, se: 0, ..card };
        let pill = Rect::from_min_size(pos2(20.0, 30.0), vec2(64.0, 22.0));
        let cap = Rect::from_min_size(pos2(20.5, 30.0), vec2(FADER_CAP, 18.0));
        let face = FaderCap::VIDEO.face;
        let moved = cap.translate(vec2(0.0, 1.0));
        // Each with where its colours are counted from, and the room its face takes.
        let fills = [
            ("a card's plate", graded(rect, card, PLATE), rect.shrink(0.5), rect.shrink(0.5), PLATE),
            ("an open card's head", graded(rect, head, PLATE_HI), rect.shrink(0.5), rect.shrink(0.5), PLATE_HI),
            ("a switch's cap", graded(pill, round(11.0), CAP), pill.shrink(0.5), pill.shrink(0.5), CAP),
            ("a fader's cap", vec![graded_exactly(cap, cap, 4.0, face, 2.0)], cap, cap.shrink(0.25), face),
            ("a fader's cap moved", vec![graded_exactly(moved, cap, 4.0, face, 1.25)], cap, moved.shrink(0.4), face),
        ];
        // How many vertices each takes (a fan took 37, and a fader's cap 73).
        let vertices = [36, 20, 34, 72, 72];
        for ((what, shapes, ground, room, [top, bottom]), vertices) in fills.iter().zip(vertices) {
            let mesh = mesh_of(shapes);
            let colour_at = |y: f32| mixed(*bottom, *top, (y - ground.min.y) / ground.height().max(1.0));
            // Its face: the vertices with all of their colour (a soft edge's outer ones have none).
            let face = |index: &u32| mesh.vertices[*index as usize].color != Color32::TRANSPARENT;
            let mut rows: Vec<(f32, Color32)> = Vec::new();
            for vertex in mesh.vertices.iter().filter(|vertex| vertex.color != Color32::TRANSPARENT) {
                assert_eq!(
                    vertex.color,
                    colour_at(vertex.pos.y),
                    "{what}: the colour of its own height, at {:?}",
                    vertex.pos
                );
                match rows.iter().find(|(y, _)| *y == vertex.pos.y) {
                    Some((_, colour)) => assert_eq!(*colour, vertex.color, "{what}: one colour along a row"),
                    None => rows.push((vertex.pos.y, vertex.color)),
                }
            }
            assert!(rows.len() >= 3 && rows.len() <= 18, "{what}: {} rows", rows.len());
            assert_eq!(mesh.vertices.len(), vertices, "{what}");
            // Every triangle of the face lies between two rows: two of its corners on one of
            // them, so the colour it mixes changes down it and never along it.
            let mut triangles = 0;
            for triangle in mesh.indices.as_chunks::<3>().0.iter().filter(|triangle| triangle.iter().all(face)) {
                let [a, b, c] = triangle.map(|index| mesh.vertices[index as usize].pos.y);
                assert!(a == b || b == c || a == c, "{what}: a triangle across three heights ({a}, {b}, {c})");
                triangles += 1;
            }
            assert_eq!(triangles, 2 * (rows.len() - 1), "{what}: two triangles between each row and the next");
            // And it fills the room it did.
            let points: Vec<egui::Pos2> = mesh
                .vertices
                .iter()
                .filter(|vertex| vertex.color != Color32::TRANSPARENT)
                .map(|vertex| vertex.pos)
                .collect();
            let filled = Rect::from_points(&points);
            assert!(
                (filled.min - room.min).length() < 0.001 && (filled.max - room.max).length() < 0.001,
                "{what}: {filled:?}"
            );
        }
    }

    /// The outline of `rect` with its corners rounded, as points going round: what the fills went
    /// round while they were fans.
    fn rounded(rect: Rect, corner: CornerRadius) -> Vec<egui::Pos2> {
        let limit = rect.width().min(rect.height()) / 2.0;
        let mut points = Vec::with_capacity(44);
        let mut arc = |centre: egui::Pos2, radius: f32, from: f32| {
            if radius <= 0.25 {
                points.push(centre);
                return;
            }
            for step in 0..=8 {
                let angle = from + std::f32::consts::FRAC_PI_2 * step as f32 / 8.0;
                points.push(centre + radius * vec2(angle.cos(), angle.sin()));
            }
        };
        use std::f32::consts::PI;
        let (nw, ne, se, sw) = (
            f32::from(corner.nw).min(limit),
            f32::from(corner.ne).min(limit),
            f32::from(corner.se).min(limit),
            f32::from(corner.sw).min(limit),
        );
        arc(pos2(rect.min.x + nw, rect.min.y + nw), nw, PI);
        arc(pos2(rect.max.x - ne, rect.min.y + ne), ne, 1.5 * PI);
        arc(pos2(rect.max.x - se, rect.max.y - se), se, 0.0);
        arc(pos2(rect.min.x + sw, rect.max.y - sw), sw, 0.5 * PI);
        points
    }

    #[test]
    fn a_graded_fill_keeps_its_outline() {
        // The rows end on the outline the fan went round: the same points, for corners alike.
        let rect = Rect::from_min_size(pos2(20.0, 30.0), vec2(300.0, 34.0));
        for corner in [round(CARD_CORNER), CornerRadius { sw: 0, se: 0, ..round(CARD_CORNER) }, round(17.0), round(0.0)]
        {
            let outline = rounded(rect, corner);
            let rows = rows(rect, corner);
            for point in &outline {
                let row =
                    rows.iter().find(|row| (row.y - point.y).abs() < 0.001).unwrap_or_else(|| panic!("{point:?}"));
                let end = if point.x < rect.center().x { row.left } else { row.right };
                assert!((end - point.x).abs() < 0.001, "{corner:?}: {point:?} is at a row's end, not {end}");
            }
            assert!(rows.windows(2).all(|pair| pair[0].y < pair[1].y), "from the head down");
            assert_eq!((rows[0].y, rows[rows.len() - 1].y), (rect.min.y, rect.max.y));
        }
        // Corners that differ: each row ends on each side's own outline.
        let odd = CornerRadius { nw: 12, ne: 4, se: 0, sw: 8 };
        let rows = rows(rect, odd);
        let at = |y: f32| rows.iter().find(|row| (row.y - y).abs() < 0.001).unwrap_or_else(|| panic!("{y}"));
        assert_eq!((at(30.0).left, at(30.0).right), (32.0, 316.0));
        assert_eq!((at(42.0).left, at(42.0).right), (20.0, 320.0));
        assert_eq!((at(64.0).left, at(64.0).right), (28.0, 320.0));
    }

    /// A lit layer key 104 × 44 at (20, 30) drawn at `scale`, as triangles, with its face.
    fn lit_layer_key(scale: f32) -> (Vec<egui::ClippedPrimitive>, Rect) {
        use crate::studio::{KEY_LIT, KEY_LIT_EDGE};
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        let mut face = Rect::NOTHING;
        let output = ctx.run_ui(input, |ui| {
            let look = Key::layer().coloured(KEY_LIT, KEY_LIT_EDGE).glowing(Some(TALLY));
            let rect = Rect::from_min_size(pos2(20.0, 30.0), vec2(104.0, 44.0));
            face = paint_key(ui, rect, egui::Id::unique("lit layer key"), &look, false, false);
        });
        let shapes = output.shapes.clone();
        output.drop_without_applying_deltas();
        (ctx.tessellate(shapes, scale), face)
    }

    #[test]
    fn the_glow_inside_a_lit_key_fades_evenly_from_its_rim_with_no_step() {
        // The owner, 11 December, on a Retina Mac: "it has this gradeint on the button to make it
        // look like a button, that gradient is kinda choppy". The glow was two rings, each of
        // one strength: a step 5 in from the rim and another 10 in. The design's is a blur
        // (`inset 0 0 16px` of the orange at 22%): half of that at the rim, fading evenly.
        use crate::studio::KEY_LIT;
        let under = PANEL;
        let plain = [KEY_LIT.r(), KEY_LIT.g(), KEY_LIT.b()].map(f32::from);
        for scale in [1.0, 1.25, 1.75, 2.0, 3.0] {
            use egui::emath::GuiRounding as _;
            let (primitives, face) = lit_layer_key(scale);
            // (a plain face is drawn on whole pixels)
            let face = face.round_to_pixels(scale);
            // In from its top edge (under the hairline of light) and from its left, near the
            // middle of each, and never along a line the triangles meet on.
            let lines = [
                ("down", pos2(face.center().x + 7.31, face.min.y), vec2(0.0, 1.0), face.height() / 2.0),
                ("across", pos2(face.min.x, face.center().y + 3.17), vec2(1.0, 0.0), face.width() / 2.0),
            ];
            for (way, from, step, to_middle) in lines {
                let seen = |depth: f32| colour_at(&primitives, from + step * depth, under);
                let (mut depth, mut last) = (2.53, seen(2.53));
                while depth + 0.25 <= to_middle {
                    depth += 0.25;
                    let now = seen(depth);
                    for channel in 0..3 {
                        let change = last[channel] - now[channel];
                        // The orange is redder and less blue than the lit face: less of it further in
                        // (but for a ripple far under one level, from each ring's colour being whole numbers).
                        let fades = if channel == 2 { -change } else { change };
                        assert!(fades >= -0.1, "{scale}× {way}: the glow grows again {depth} in: {last:?} to {now:?}");
                        assert!(change.abs() < 0.7, "{scale}× {way}: a step {depth} in: {last:?} to {now:?}");
                    }
                    last = now;
                }
                // As strong there as the design's blur is.
                for depth in [2.53, 4.03, 7.03, 12.03] {
                    let part = GLOW_KEY * glow_in(depth, face.height() / 2.0);
                    let glow = [TALLY.r(), TALLY.g(), TALLY.b()].map(f32::from);
                    let now = seen(depth);
                    for channel in 0..3 {
                        let expected = glow[channel] * part + plain[channel] * (1.0 - part);
                        assert!(
                            (now[channel] - expected).abs() < 1.0,
                            "{scale}× {way} {depth} in: {now:?}, not {expected}"
                        );
                    }
                }
            }
            // None of it reaches the middle of a layer key, and none lies outside its face.
            let middle = colour_at(&primitives, face.center(), under);
            assert!((0..3).all(|channel| (middle[channel] - plain[channel]).abs() < 0.5), "{scale}×: {middle:?}");
            // (above it, where the key's shadow does not reach)
            let outside = colour_at(&primitives, pos2(face.center().x, face.min.y - 1.5), under);
            assert_eq!(outside, [under.r(), under.g(), under.b()].map(f32::from), "{scale}×");
        }
    }

    #[test]
    fn the_glow_is_the_designs_blur() {
        // `inset 0 0 16px`: a normal spread of 8. Half of it is inside at the rim, and what a
        // normal spread leaves beyond 1 and 2 spreads further in.
        for (depth, part) in [(0.0, 0.5), (8.0, 0.158_66), (16.0, 0.022_75), (40.0, 0.0)] {
            assert!((glow_in(depth, 500.0) - part).abs() < 0.0005, "{depth} in: {}", glow_in(depth, 500.0));
        }
        // A key 32 tall: at its middle the glow from above meets the glow from below.
        assert!((glow_in(16.0, 16.0) - 2.0 * 0.022_75).abs() < 0.0005);
        // Where the rings end, less than half a level of any colour is left: it ends in nothing.
        for deepest in [16.0, 19.5, 20.0, 22.0, 24.0, 25.0, 60.0] {
            let last = GLOW_DEPTHS[GLOW_DEPTHS.len() - 1].min(deepest);
            let left = TALLY.gamma_multiply(GLOW_KEY * glow_in(last, deepest));
            assert!(last == deepest || left == Color32::TRANSPARENT, "a face {deepest} deep: {left:?}");
        }
    }

    #[test]
    fn a_glow_costs_no_more_to_draw_than_the_two_rings_it_replaced() {
        let face = Rect::from_min_size(pos2(20.0, 30.0), vec2(104.0, 44.0));
        let Shape::Mesh(glow) = glow_inside(face, 11.0, TALLY, GLOW_KEY, 2.0) else { panic!("a mesh") };
        // The rings as they were, as the toolkit makes them into triangles.
        let ring = |wide: f32| {
            let stroke = Stroke::new(wide, TALLY.gamma_multiply(0.05));
            Shape::Rect(egui::epaint::RectShape::stroke(face.shrink(1.0), round(11.0), stroke, StrokeKind::Inside))
        };
        let ctx = egui::Context::default();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.painter().add(ring(4.0));
            ui.painter().add(ring(9.0));
        });
        let shapes = output.shapes.clone();
        output.drop_without_applying_deltas();
        let rings = ctx.tessellate(shapes, 2.0);
        let before: usize = rings
            .iter()
            .map(|primitive| match &primitive.primitive {
                egui::epaint::Primitive::Mesh(mesh) => mesh.vertices.len(),
                egui::epaint::Primitive::Callback(_) | egui::epaint::Primitive::Clear(_) => 0,
            })
            .sum();
        assert_eq!(glow.vertices.len(), 252, "nine rings of 28");
        assert!(glow.vertices.len() <= before, "{} vertices where the two rings took {before}", glow.vertices.len());
        // A top bar key, 32 tall: the glow from above meets the glow from below, and the rings
        // stop at its middle.
        let bar = Rect::from_min_size(pos2(20.0, 30.0), vec2(120.0, 32.0));
        let Shape::Mesh(glow) = glow_inside(bar, 9.0, OK, GLOW_BAR_KEY, 2.0) else { panic!("a mesh") };
        assert_eq!(glow.vertices.len(), 224, "eight rings");
        assert!(glow.vertices.iter().all(|vertex| bar.expand(0.26).contains(vertex.pos)));
    }

    /// What `contents` draws at `scale`, as triangles (every circle too, none as a picture of one).
    fn drawn_at(scale: f32, contents: impl FnMut(&mut egui::Ui)) -> Vec<egui::ClippedPrimitive> {
        let ctx = egui::Context::default();
        ctx.tessellation_options_mut(|options| options.prerasterized_discs = false);
        let mut input = egui::RawInput::default();
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        let output = ctx.run_ui(input, contents);
        let shapes = output.shapes.clone();
        output.drop_without_applying_deltas();
        ctx.tessellate(shapes, scale)
    }

    /// `colour` at `strength` on `under`, as the design mixes them.
    fn lit_on(colour: Color32, strength: f32, under: Color32) -> [f32; 3] {
        [(colour.r(), under.r()), (colour.g(), under.g()), (colour.b(), under.b())]
            .map(|(colour, under)| f32::from(colour) * strength + f32::from(under) * (1.0 - strength))
    }

    #[test]
    fn a_blurred_disc_is_the_disc_summed_under_the_blur() {
        // Each of the design's glows (a key's lamp: a disc of 5.5 blurred by 4.5; a card's: 4
        // by 3.5), against the plain sum of the disc's every small square under the blur.
        for (radius, spread) in [(5.5_f32, 4.5_f32), (6.0, 4.5), (4.0, 3.5)] {
            for out in [0.0_f32, 2.0, 3.5, 5.0, 6.5, 8.0, 10.0, 13.0, 17.0] {
                let (cells, reach) = (400, radius + 0.01);
                let cell = 2.0 * reach / cells as f32;
                let mut sum = 0.0_f64;
                for row in 0..cells {
                    for column in 0..cells {
                        let (x, y) = (-reach + (column as f32 + 0.5) * cell, -reach + (row as f32 + 0.5) * cell);
                        if x * x + y * y <= radius * radius {
                            sum += f64::from((-((x - out).powi(2) + y * y) / (2.0 * spread * spread)).exp());
                        }
                    }
                }
                let summed = sum as f32 * cell * cell / (std::f32::consts::TAU * spread * spread);
                let worked_out = blurred_disc(radius, spread, out);
                assert!(
                    (worked_out - summed).abs() < 0.002,
                    "a disc of {radius} blurred by {spread}, {out} out: {worked_out}, not {summed}"
                );
            }
        }
        // Well under all of it is left even at the middle: the disc is no wider than the blur.
        assert!((blurred_disc(5.5, 4.5, 0.0) - 0.526).abs() < 0.003, "{}", blurred_disc(5.5, 4.5, 0.0));
    }

    #[test]
    fn the_light_round_a_lamp_is_the_designs_ring_and_blur_with_no_step_but_the_rings_rim() {
        // Lane G's report, 13 December: "A lamp's light is two discs (26% and 10%) where the
        // design has a ring and a blur". Two flat discs are two steps of colour, 2.5 and 5 out
        // from the lamp. The design's light is a ring of one strength with a crisp rim, on a
        // glow that fades evenly to nothing: for a key's lamp `0 0 0 3px` at 25% and
        // `0 0 9px 2px` at 55%, for a card's `0 0 0 2px` at 25% and `0 0 7px 1px` at 50%.
        let under = KEY;
        let centre = pos2(60.3, 50.7);
        for scale in [1.0, 1.25, 1.75, 2.0, 3.0] {
            for (size, ring, ring_strength, grown, spread, glow) in [
                (7.0_f32, 3.0_f32, 0.25_f32, 2.0_f32, 4.5_f32, 0.55_f32),
                (8.0, 3.0, 0.25, 2.0, 4.5, 0.55),
                (6.0, 2.0, 0.25, 1.0, 3.5, 0.50),
            ] {
                let primitives = drawn_at(scale, |ui| paint_lamp(ui.painter(), centre, size, TALLY, 1.0));
                let rim = size / 2.0 + ring;
                // What the design leaves `out` from the lamp's middle: the ring on the glow.
                let designed = |out: f32| {
                    let glow = glow * blurred_disc(size / 2.0 + grown, spread, out);
                    if out < rim { ring_strength + (1.0 - ring_strength) * glow } else { glow }
                };
                // Out along three lines, none along a line the triangles meet on.
                for angle in [0.37_f32, 2.11, 4.6] {
                    let way = vec2(angle.cos(), angle.sin());
                    let seen = |out: f32| colour_at(&primitives, centre + way * out, under);
                    // From outside the lamp itself (and the blending along its rim).
                    let mut out = size / 2.0 + 1.0 / scale + 0.1;
                    let mut last = (out, seen(out));
                    let end = size / 2.0 + spread * HALO_RINGS[HALO_RINGS.len() - 1] + 1.5;
                    while out + 0.25 <= end {
                        out += 0.25;
                        // The ring's rim is crisp in the design too: the one step there is.
                        let on_rim = |out: f32| (out - rim).abs() < 1.0 / scale + 0.1;
                        let now = seen(out);
                        if on_rim(out) {
                            continue;
                        }
                        let expected = lit_on(TALLY, designed(out), under);
                        for channel in 0..3 {
                            assert!(
                                (now[channel] - expected[channel]).abs() < 1.5,
                                "{scale}× a lamp of {size}, {out} out: {now:?}, not {expected:?}"
                            );
                        }
                        let across_the_rim = (last.0 < rim) != (out < rim);
                        if !across_the_rim {
                            let before = lit_on(TALLY, designed(last.0), under);
                            for channel in 0..3 {
                                let (change, fades) =
                                    (now[channel] - last.1[channel], expected[channel] - before[channel]);
                                assert!(
                                    (change - fades).abs() < 0.7,
                                    "{scale}× a lamp of {size}: a step {out} out: {:?} to {now:?}",
                                    last.1
                                );
                            }
                            // The orange is redder than the key: less of it further out.
                            assert!(now[0] <= last.1[0] + 0.1, "{scale}× {size}: it grows again {out} out");
                        }
                        last = (out, now);
                    }
                    // Past its last ring nothing is left.
                    let past = seen(end + 0.5);
                    assert_eq!(past, [under.r(), under.g(), under.b()].map(f32::from), "{scale}× {size}");
                }
            }
        }
        // Half lit (a lamp fading), each of the two is half as strong.
        let primitives = drawn_at(2.0, |ui| paint_lamp(ui.painter(), centre, 7.0, TALLY, 0.5));
        for (out, on_ring) in [(5.0_f32, true), (9.0, false)] {
            let glow = 0.5 * 0.55 * blurred_disc(5.5, 4.5, out);
            let strength = if on_ring { 0.125 + (1.0 - 0.125) * glow } else { glow };
            let (now, expected) =
                (colour_at(&primitives, centre + vec2(out, 0.3), under), lit_on(TALLY, strength, under));
            assert!(
                (0..3).all(|channel| (now[channel] - expected[channel]).abs() < 1.5),
                "{out} out: {now:?}, not {expected:?}"
            );
        }
        // A dark lamp has no light round it: only the lamp itself is drawn.
        let dark = drawn_at(2.0, |ui| paint_lamp(ui.painter(), centre, 7.0, TALLY, 0.0));
        assert_eq!(colour_at(&dark, centre + vec2(5.0, 0.3), under), [under.r(), under.g(), under.b()].map(f32::from));
    }

    #[test]
    fn the_shadow_under_a_key_is_the_designs_blur_with_no_step() {
        // Lane G's report, 13 December: "The shadow under a layer key is one strip (black at
        // 27%) where the design has `0 4px 3px` at 35%, blurred." The design's shadow is the
        // key's outline 4 down, blurred by a normal spread of 1.5, and shows round the key and
        // its edge (3 deep): soft under the foot, half as strong at the sides, none above.
        // On a light ground, where a step would show most.
        let under = Color32::from_gray(200);
        let ground = [200.0_f32; 3];
        let rect = Rect::from_min_size(pos2(20.0, 30.0), vec2(104.0, 44.0));
        let foot = rect.max.y + 3.0;
        // How much of the blurred outline is left `past` its own rim.
        let left = |past: f32| 1.0 - normal_below(past / 1.5);
        for scale in [1.0, 1.25, 1.75, 2.0, 3.0] {
            for (what, look, strength) in [
                ("a layer key", Key::layer(), 0.35_f32),
                ("a greyed layer key", Key::layer().enabled(false), 0.35 * GREYED),
            ] {
                let primitives = drawn_at(scale, |ui| {
                    paint_key(ui, rect, egui::Id::unique("a key with its shadow"), &look, false, false);
                });
                // Down from under its edge, out from its left side and from its right, clear of
                // the corners; from past the blending along the key's own rim.
                let lines = [
                    ("under it", pos2(rect.center().x + 7.31, foot), vec2(0.0, 1.0), 1.0_f32),
                    ("left of it", pos2(rect.min.x, rect.center().y + 3.17), vec2(-1.0, 0.0), 0.0),
                    ("right of it", pos2(rect.max.x, rect.center().y - 2.71), vec2(1.0, 0.0), 0.0),
                ];
                for (way, from, step, inside) in lines {
                    let seen = |out: f32| colour_at(&primitives, from + step * out, under);
                    let designed = |out: f32| lit_on(Color32::BLACK, strength * left(out - inside), under);
                    let mut out = 1.0 / scale + 0.1;
                    let mut last = (out, seen(out));
                    while out + 0.25 <= 8.0 {
                        out += 0.25;
                        let (now, expected) = (seen(out), designed(out));
                        assert!(
                            (now[0] - expected[0]).abs() < 1.5,
                            "{scale}× {what}, {out} {way}: {now:?}, not {expected:?}"
                        );
                        let (change, fades) = (now[0] - last.1[0], expected[0] - designed(last.0)[0]);
                        assert!(
                            (change - fades).abs() < 0.7,
                            "{scale}× {what}: a step {out} {way}: {:?} to {now:?}",
                            last.1
                        );
                        assert!(now[0] >= last.1[0] - 0.1, "{scale}× {what}: it darkens again {out} {way}");
                        last = (out, now);
                    }
                    assert_eq!(seen(8.0), ground, "{scale}× {what}: nothing is left 8 {way}");
                }
                // None above the key, and under its foot it is at its strongest in the middle.
                let above = colour_at(&primitives, pos2(rect.center().x + 7.31, rect.min.y - 1.0 / scale - 0.3), under);
                assert!((above[0] - ground[0]).abs() < 0.5, "{scale}× {what}: {above:?} above it");
                // Round a lower corner it is as strong as the blurred outline is there.
                let corner = pos2(rect.min.x + 11.0, foot - 11.0);
                for (angle, out) in [(2.3_f32, 1.9_f32), (2.6, 3.1), (1.9, 2.4), (2.9, 1.3)] {
                    let at = corner + (11.0 + out) * vec2(angle.cos(), angle.sin());
                    let (now, expected) = (
                        colour_at(&primitives, at, under),
                        lit_on(Color32::BLACK, strength * key_shadow_at(rect, 11.0, 3.0, at), under),
                    );
                    assert!(
                        (now[0] - expected[0]).abs() < 1.0,
                        "{scale}× {what} round its corner at {at:?}: {now:?}, not {expected:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_keys_shadow_is_its_outline_fallen_and_blurred() {
        // `0 4px 3px`: against the plain sum of the fallen outline's every small square under
        // the blur, under the foot, beside the key and round a lower corner.
        let rect = Rect::from_min_size(pos2(20.0, 30.0), vec2(104.0, 44.0));
        let fallen = rect.translate(vec2(0.0, 4.0));
        let places = [
            pos2(70.0, 78.0),
            pos2(70.0, 79.5),
            pos2(70.0, 81.0),
            pos2(18.5, 55.0),
            pos2(126.0, 60.0),
            pos2(21.5, 76.5),
            pos2(23.0, 78.5),
            pos2(27.0, 79.5),
            pos2(120.5, 78.0),
        ];
        for at in places {
            let (cells, reach) = (240, 7.5_f32);
            let cell = 2.0 * reach / cells as f32;
            let mut sum = 0.0_f64;
            for row in 0..cells {
                for column in 0..cells {
                    let off = vec2(-reach + (column as f32 + 0.5) * cell, -reach + (row as f32 + 0.5) * cell);
                    if outside_rounded(fallen, 11.0, at + off) <= 0.0 {
                        sum += f64::from((-off.length_sq() / (2.0 * 1.5 * 1.5)).exp());
                    }
                }
            }
            let summed = sum as f32 * cell * cell / (std::f32::consts::TAU * 1.5 * 1.5);
            let worked_out = key_shadow_at(rect, 11.0, 3.0, at);
            assert!((worked_out - summed).abs() < 0.02, "at {at:?}: {worked_out}, not {summed}");
        }
        // How far outside a rounded outline a point is.
        let outline = Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 20.0));
        for (at, outside) in [
            (pos2(20.0, -3.0), 3.0),
            (pos2(44.0, 10.0), 4.0),
            (pos2(20.0, 10.0), -10.0),
            (pos2(20.0, 18.0), -2.0),
            (pos2(0.0, 0.0), 5.0 * (std::f32::consts::SQRT_2 - 1.0)),
            (pos2(-1.0, -3.0), 10.0 - 5.0),
        ] {
            assert!(
                (outside_rounded(outline, 5.0, at) - outside).abs() < 0.001,
                "{at:?}: {}",
                outside_rounded(outline, 5.0, at)
            );
        }
    }

    #[test]
    fn a_lamps_light_and_a_keys_shadow_take_few_points_to_draw() {
        // A lamp's glow: eight rings of 24, whatever its size.
        for size in [6.0, 7.0, 8.0] {
            let Shape::Mesh(glow) = halo_glow(pos2(60.0, 50.0), size, TALLY, 1.0) else { panic!("a mesh") };
            assert_eq!(glow.vertices.len(), 192, "a lamp of {size}");
            let reach = size / 2.0 - 0.5 + Halo::of(size).spread * 3.6;
            assert!(glow.vertices.iter().all(|vertex| (vertex.pos - pos2(60.0, 50.0)).length() <= reach + 0.01));
        }
        // A key's shadow: nine rings of 32 under a key drawn whole, eight under one seen through.
        let rect = Rect::from_min_size(pos2(20.0, 30.0), vec2(104.0, 44.0));
        let shadow = |under: f32| {
            let Shape::Mesh(shadow) = key_shadow(rect, 11.0, 3.0, Color32::BLACK.gamma_multiply(KEY_SHADOW), under)
            else {
                panic!("a mesh")
            };
            shadow
        };
        assert_eq!((shadow(0.75).vertices.len(), shadow(0.0).vertices.len()), (288, 256));
        // None of a seen-through key's shadow lies on the key or its edge.
        let whole = rect.with_max_y(rect.max.y + 3.0);
        assert!(shadow(0.0).vertices.iter().all(|vertex| outside_rounded(whole, 11.0, vertex.pos) > -0.001));
    }

    /// Testing aid: how long 2000 lit lamps and 2000 layer keys take to draw and to make into
    /// triangles. `cargo test -p sp-app --bins -- --ignored --nocapture how_long_lamps`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn how_long_lamps_and_keys_take_to_draw() {
        let ctx = egui::Context::default();
        // A window that holds them all: what lies outside one is not made into triangles.
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))),
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(2.0);
        let mut best = [f64::MAX; 4];
        let mut points = [0; 2];
        for _ in 0..40 {
            for (which, lamps) in [(0, true), (2, false)] {
                let started = std::time::Instant::now();
                let output = ctx.run_ui(input.clone(), |ui| {
                    for index in 0..2000_u16 {
                        let at = pos2(30.0 + f32::from(index % 50) * 24.0, 30.0 + f32::from(index / 50) * 20.0);
                        if lamps {
                            paint_lamp(ui.painter(), at, 7.0, TALLY, 1.0);
                        } else {
                            let rect = Rect::from_min_size(at, vec2(104.0, 44.0));
                            paint_key_at(ui.painter(), rect, &Key::layer(), 0.0, false);
                        }
                    }
                });
                let painted = started.elapsed().as_secs_f64();
                let shapes = output.shapes.clone();
                output.drop_without_applying_deltas();
                let started = std::time::Instant::now();
                let primitives = ctx.tessellate(shapes, 2.0);
                let made = started.elapsed().as_secs_f64();
                points[which / 2] = primitives
                    .iter()
                    .map(|primitive| match &primitive.primitive {
                        egui::epaint::Primitive::Mesh(mesh) => mesh.vertices.len(),
                        egui::epaint::Primitive::Callback(_) | egui::epaint::Primitive::Clear(_) => 0,
                    })
                    .sum::<usize>()
                    / 2000;
                best[which] = best[which].min(painted);
                best[which + 1] = best[which + 1].min(made);
            }
        }
        let each = best.map(|seconds| seconds * 1e6 / 2000.0);
        println!(
            "TIMES (microseconds each, the best of 40): a lit lamp {:.2} to draw + {:.2} into triangles ({} points); a layer key {:.2} + {:.2} ({} points)",
            each[0], each[1], points[0], each[2], each[3], points[1]
        );
    }

    #[test]
    fn a_greyed_key_is_faded_as_one_with_nothing_across_its_face() {
        // The owner, 10 December: greyed Show and Take off had "a line through the buttons".
        // The edge each key stands on was drawn under the whole face, from a corner's depth
        // down, and showed through the faded face. The design fades the whole key as one
        // (`opacity: .4`): its face one colour from top to foot, the edge only below it.
        let under = PLATE[0];
        // Drawn afresh at each scale: what is left out at a key's sides depends on the pixel.
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.5] {
            let ctx = egui::Context::default();
            let mut input = egui::RawInput::default();
            input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
            let mut faces = Vec::new();
            let output = ctx.run_ui(input, |ui| {
                assert_eq!(ui.painter().pixels_per_point(), scale);
                let at = |row: f32, size: egui::Vec2| Rect::from_min_size(pos2(10.0, 20.0 + row * 60.0), size);
                // Take off with nothing up (its words are in the middle, away from where it is looked at).
                let rect = at(0.0, vec2(160.0, FIELD));
                let key = word_key(ui, rect, egui::Id::unique("greyed take off"), "Take off", false, false);
                assert!(!key.sense.senses_click(), "a greyed key takes no clicks");
                faces.push(("a word key", rect, KEY, Color32::BLACK, GREYED));
                // A latching key in use, greyed.
                let look = Key::small().latched(true).enabled(false);
                let face =
                    paint_key(ui, at(1.0, vec2(90.0, 26.0)), egui::Id::unique("greyed held"), &look, false, false);
                faces.push(("a held key", face, SEL, Color32::BLACK, GREYED));
                // A slider's cap, 1 deep (the audio player's, with nothing to play).
                let look = Key { depth: 1.0, travel: 0.0, ..Key::small().corner(3.0).coloured(KEY_HI, Color32::BLACK) };
                let face = paint_key(
                    ui,
                    at(2.0, vec2(12.0, 18.0)),
                    egui::Id::unique("greyed cap"),
                    &look.enabled(false),
                    false,
                    false,
                );
                faces.push(("a slider's cap", face, KEY_HI, Color32::BLACK, GREYED));
                // A layer key, with its shadow.
                let face = paint_key(
                    ui,
                    at(3.0, vec2(110.0, 40.0)),
                    egui::Id::unique("greyed layer"),
                    &Key::layer().enabled(false),
                    false,
                    false,
                );
                faces.push(("a layer key", face, KEY, KEY_EDGE, GREYED));
                // The audio player's previous, play and next, with nothing to play.
                let rect = at(4.0, vec2(40.0, 32.0));
                let key = mark_key_enabled(ui, rect, egui::Id::unique("greyed mark"), Icon::Play, 12.0, false, false);
                assert!(!key.sense.senses_click(), "a greyed key takes no clicks");
                faces.push(("a mark key", rect, KEY, Color32::BLACK, GREYED));
                // Any key drawn where the window greys everything itself.
                let rect = at(5.0, vec2(40.0, 32.0));
                let greyed = ui.new_child(egui::UiBuilder::new().max_rect(rect).disabled());
                paint_key(&greyed, rect, egui::Id::unique("key in a greyed place"), &Key::small(), false, false);
                faces.push(("a key in a greyed place", rect, KEY, Color32::BLACK, greyed.visuals().disabled_alpha()));
            });
            let shapes = output.shapes.clone();
            output.drop_without_applying_deltas();
            let primitives = ctx.tessellate(shapes, scale);
            for (what, face, fill, edge, strength) in &faces {
                // Down the face, left of anything written on it, clear of its rim and corners.
                let x = face.min.x + 6.31_f32.min(face.width() / 2.0) + 0.07;
                let expected = faded_on(*fill, *strength, under);
                let mut y = face.min.y + 2.13;
                while y < face.max.y - 2.0 {
                    let seen = colour_at(&primitives, pos2(x, y), under);
                    let off =
                        seen.iter().zip(expected).map(|(seen, expected)| (seen - expected).abs()).fold(0.0, f32::max);
                    assert!(
                        off <= 1.0,
                        "{what} at {scale}x, {:.1} below its top: {seen:?}, not {expected:?}",
                        y - face.min.y
                    );
                    y += 0.5;
                }
                // Under the face, the edge it stands on (1 deep or more), faded the same: looked at
                // just off the line where its blending ends, so no triangle is counted twice.
                let seen = colour_at(&primitives, pos2(face.center().x + 0.07, face.max.y + 0.501), under);
                let expected = faded_on(*edge, *strength, under);
                let off = seen.iter().zip(expected).map(|(seen, expected)| (seen - expected).abs()).fold(0.0, f32::max);
                assert!(off <= 1.5, "{what}'s edge at {scale}x: {seen:?}, not {expected:?}");
                // Round its lower corners, nothing lies on anything else: nowhere darker than
                // its edge, the darkest part of it.
                for (side, inward) in [(face.min.x, 1.0), (face.max.x, -1.0)] {
                    for across in 0..40_u8 {
                        for down in 0..40_u8 {
                            let x = side + inward * (f32::from(across) * 0.33 - 1.0);
                            let y = face.max.y - 10.0 + f32::from(down) * 0.37;
                            let seen = colour_at(&primitives, pos2(x, y), under);
                            assert!(
                                seen[0] >= expected[0] - 1.0,
                                "{what} at {scale}x is darker than its edge at {:.2}, {:.2} from its lower corner: {seen:?}",
                                x - side,
                                y - face.max.y
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn both_off_on_keys_are_rocker_height() {
        let ctx = egui::Context::default();
        frame(&ctx, 0.0, Vec::new(), &mut |ui| {
            let (keys, _) = off_on(ui, pos2(10.0, 30.0), egui::Id::unique("rocker height"), true);
            assert_eq!(keys.map(|key| key.rect.height() - Key::small().depth), [ROCKER, ROCKER]);
        });
    }

    #[test]
    fn a_lamp_fades_from_the_amount_kept_under_its_id_though_it_is_drawn_afresh() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("lamp under test");
        let mut lit = true;
        let mut seen = 0.0;
        let draw = |ctx: &egui::Context, time: f64, lit: bool, seen: &mut f32| {
            frame(ctx, time, Vec::new(), &mut |ui| {
                *seen = lamp(ui, pos2(20.0, 20.0), 6.0, id, lit.then_some(HOT), Pace::screens(1.0));
            });
        };
        draw(&ctx, 0.0, lit, &mut seen);
        assert_eq!(seen, 1.0, "first seen lit, it is lit: nothing fades in when a window opens");
        lit = false;
        draw(&ctx, 1.0, lit, &mut seen);
        assert_eq!(seen, 1.0, "the change starts now");
        draw(&ctx, 1.5, lit, &mut seen);
        assert!((seen - 0.5).abs() < 1e-3, "half-way at 500 ms: {seen}");
        assert!(ctx.has_requested_repaint(), "drawn again while it moves");
        draw(&ctx, 2.0, lit, &mut seen);
        assert_eq!(seen, 0.0, "dark at 1 s");
        draw(&ctx, 2.1, lit, &mut seen);
        assert!(!ctx.has_requested_repaint(), "and at rest it asks for nothing");
    }

    #[test]
    fn a_latching_key_in_use_stays_down_and_a_press_moves_only_the_face() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(80.0, 30.0));
        let id = egui::Id::unique("key under test");
        let mut face = Rect::NOTHING;
        let draw = |ctx: &egui::Context, time: f64, events: Vec<egui::Event>, look: Key, face: &mut Rect| {
            frame(ctx, time, events, &mut |ui| *face = key(ui, rect, id, &look).1);
        };
        draw(&ctx, 0.0, Vec::new(), Key::tab(false), &mut face);
        assert_eq!(face, rect, "at rest it is in its place");
        draw(&ctx, 0.1, Vec::new(), Key::tab(true), &mut face);
        assert_eq!(face, rect.translate(vec2(0.0, 2.0)), "the chosen tab key stays down 2");
        // The pointer comes and goes: it must not rise.
        let moved = |x: f32, y: f32| vec![egui::Event::PointerMoved(pos2(x, y))];
        draw(&ctx, 0.2, moved(40.0, 20.0), Key::tab(true), &mut face);
        draw(&ctx, 0.3, moved(300.0, 300.0), Key::tab(true), &mut face);
        draw(&ctx, 0.9, Vec::new(), Key::tab(true), &mut face);
        assert_eq!(face, rect.translate(vec2(0.0, 2.0)), "nor when the pointer leaves it");
        // A small latching key is held 1 down; a momentary one goes down 2 under the press.
        let small = egui::Id::unique("small key under test");
        let mut small_face = Rect::NOTHING;
        frame(&ctx, 1.0, Vec::new(), &mut |ui| small_face = key(ui, rect, small, &Key::small().latched(true)).1);
        assert_eq!(small_face, rect.translate(vec2(0.0, 1.0)));
        let momentary = egui::Id::unique("momentary key under test");
        let press = |pressed: bool| egui::Event::PointerButton {
            pos: pos2(40.0, 20.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut at = Rect::NOTHING;
        let draw = |ctx: &egui::Context, time: f64, events: Vec<egui::Event>, at: &mut Rect| {
            frame(ctx, time, events, &mut |ui| *at = key(ui, rect, momentary, &Key::small()).1);
        };
        draw(&ctx, 2.0, moved(40.0, 20.0), &mut at);
        draw(&ctx, 2.1, vec![press(true)], &mut at);
        draw(&ctx, 2.1 + f64::from(PRESS_DOWN) + 0.01, Vec::new(), &mut at);
        assert_eq!(at, rect.translate(vec2(0.0, 2.0)), "down 2 under the press, in its own slot");
        draw(&ctx, 2.3, vec![press(false)], &mut at);
        draw(&ctx, 2.3 + f64::from(PRESS_BACK) + 0.01, Vec::new(), &mut at);
        assert_eq!(at, rect, "and back: it is never left down");
    }

    #[test]
    fn the_sample_page_draws_every_part_and_its_fold_grows() {
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let mut heights = Vec::new();
        for step in 0..12 {
            frame(&ctx, f64::from(step) * 0.03, Vec::new(), &mut |ui| {
                let before = ui.cursor().min.y;
                page(ui, sample_page);
                heights.push(ui.min_rect().max.y - before);
            });
        }
        assert!(heights.iter().all(|tall| *tall > 0.0));
    }

    #[test]
    fn a_page_without_a_heading_holds_cards_of_any_height() {
        // As the Messages page starts (a plate, no heading), holding a card as slim as a track.
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let mut drawn = Vec::new();
        frame(&ctx, 0.0, Vec::new(), &mut |ui| {
            page(ui, |ui| {
                no_heading(ui);
                for at in 0..2 {
                    let id = egui::Id::unique(("slim card", at));
                    let shown = Card::new(id).plain().tall(34.0).show(ui, &mut (), |_, row, ()| row, |_, ()| {});
                    assert_eq!(shown.head.sense, Sense::hover(), "a plain card takes no click and no keyboard");
                    assert!(shown.fold.is_none() && !shown.toggled());
                    drawn.push((shown.head.rect, shown.inner));
                }
                // With no heading there is nothing to pass under: the clip is left alone.
                let clip = ui.clip_rect();
                under_heading(ui);
                assert_eq!(ui.clip_rect(), clip);
            });
        });
        assert_eq!(drawn.len(), 2);
        for (card, row) in &drawn {
            assert_eq!(card.height(), 34.0);
            assert!(card.contains_rect(*row), "the row for its contents is inside the card");
        }
        assert!(drawn[1].0.min.y >= drawn[0].0.max.y, "one under the other");
    }
    #[test]
    fn only_a_heading_the_page_starts_with_stays_put() {
        // As the Stage tab with a notice above its heading: the heading scrolls with the page,
        // under the notice, and never covers it.
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let seen = std::cell::Cell::new((Rect::NOTHING, Rect::NOTHING, Rect::NOTHING, Rect::NOTHING));
        let draw = |scrolled: f32, after_a_notice: bool| {
            frame(&ctx, 0.0, Vec::new(), &mut |ui| {
                // As the right column scrolls it: begun `scrolled` over the top of what shows.
                let view = ui.available_rect_before_wrap();
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(view.with_min_y(view.min.y - scrolled)));
                ui.set_clip_rect(view);
                page(&mut ui, |ui| {
                    let notice = if after_a_notice {
                        ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover()).0
                    } else {
                        Rect::NOTHING
                    };
                    let clip = ui.clip_rect();
                    let row = heading(ui, "Stage", false).row;
                    under_heading(ui);
                    let clipped = ui.clip_rect() != clip;
                    ui.allocate_exact_size(vec2(ui.available_width(), 2000.0), Sense::hover());
                    seen.set((view, notice, row, if clipped { ui.clip_rect() } else { Rect::NOTHING }));
                });
            });
        };
        // The page starts with the heading: it stays at the top of the view however far the
        // page has scrolled, and what follows passes under it.
        for scrolled in [0.0, 300.0] {
            draw(scrolled, false);
            draw(scrolled, false);
            let (view, _, row, clip) = seen.get();
            assert_eq!(row.min.y, view.min.y + (HEADING - SUBHEADING), "scrolled {scrolled}");
            assert_eq!(clip.min.y, row.max.y);
        }
        // After a notice it is an ordinary row under the notice, wherever the page is.
        for scrolled in [0.0, 30.0] {
            draw(scrolled, true);
            draw(scrolled, true);
            let (view, notice, row, clip) = seen.get();
            assert_eq!(notice.min.y, view.min.y - scrolled, "the notice scrolls");
            assert!(row.min.y >= notice.max.y, "the heading is under the notice: {row:?} {notice:?}");
            assert_eq!(row.height(), SUBHEADING);
            assert_eq!(clip, Rect::NOTHING, "nothing is clipped for a heading that scrolls");
        }
    }

    #[test]
    fn a_lamp_not_drawn_on_the_last_pass_is_at_its_target_at_once() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("lamp that comes and goes");
        let mut seen = 0.0;
        let draw = |ctx: &egui::Context, time: f64, lit: Option<bool>, seen: &mut f32| {
            frame(ctx, time, Vec::new(), &mut |ui| {
                if let Some(lit) = lit {
                    *seen = lit_amount(ui.ctx(), id, lit, Pace::Lamp);
                }
            });
        };
        draw(&ctx, 0.0, Some(true), &mut seen);
        assert_eq!(seen, 1.0);
        // It goes dark while it is drawn: it fades.
        draw(&ctx, 1.0, Some(false), &mut seen);
        draw(&ctx, 1.0 + f64::from(LAMP_OFF) / 2.0, Some(false), &mut seen);
        assert!(seen > 0.0 && seen < 1.0, "half way through its fade: {seen}");
        // Its tab is closed for a pass, and it is lit meanwhile: opened again, it is lit, with
        // no fade left over from before and none played now.
        draw(&ctx, 1.3, None, &mut seen);
        draw(&ctx, 1.31, Some(true), &mut seen);
        assert_eq!(seen, 1.0);
        // The same going dark while away.
        draw(&ctx, 2.0, None, &mut seen);
        draw(&ctx, 2.01, Some(false), &mut seen);
        assert_eq!(seen, 0.0);
    }

    #[test]
    fn a_pace_that_is_no_number_counts_as_nothing() {
        assert_eq!(Pace::screens(f32::NAN), Pace::Screens(0.0));
        assert_eq!(Pace::screens(f32::INFINITY), Pace::Screens(0.0));
        assert_eq!(Pace::screens(-1.0), Pace::Screens(0.0));
        assert_eq!(Pace::screens(9.0), Pace::Screens(LAMP_MAX));
        // And a glide handed one is where it is going at once, and asks for no repaint.
        let ctx = egui::Context::default();
        let id = egui::Id::unique("glide with no number");
        let mut seen = 0.0;
        frame(&ctx, 0.0, Vec::new(), &mut |ui| seen = glide(ui.ctx(), id, 0.0, f32::NAN, Ease::Linear));
        frame(&ctx, 0.1, Vec::new(), &mut |ui| seen = glide(ui.ctx(), id, 1.0, f32::NAN, Ease::Linear));
        assert_eq!(seen, 1.0);
    }

    #[test]
    fn a_slides_lamp_is_its_groups_colour_dark_in_no_group_and_a_lit_keys_red_on_screen() {
        let blue = Color32::from_rgb(0x3b, 0x82, 0xf6);
        assert_eq!((SLIDE_LAMP, SLIDE_LAMP_ROOM), (7.0, 2.0));
        // In a group: its colour, with a light a little under a lit layer key's (22% for 25%).
        assert_eq!(slide_lamp_look(Some(blue), 0.0), (blue, 0.88));
        // In no group: dark, with no light round it.
        assert_eq!(slide_lamp_look(None, 0.0), (KEY_EDGE, 0.0));
        // On screen: the red of a lit layer key and its whole light, whatever the group.
        assert_eq!(slide_lamp_look(Some(blue), 1.0), (HOT, 1.0));
        assert_eq!(slide_lamp_look(None, 1.0), (HOT, 1.0));
        // On the way, between the two.
        let (colour, light) = slide_lamp_look(Some(blue), 0.5);
        assert_eq!(colour, mixed(HOT, blue, 0.5));
        assert!((light - 0.94).abs() < 1e-6, "{light}");
        let (_, light) = slide_lamp_look(None, 0.5);
        assert_eq!(light, 0.5);
    }

    #[test]
    fn a_slides_lamp_changes_over_the_transition_and_at_once_with_reduce_motion() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("a slide's lamp");
        let mut seen = 0.0;
        let mut draw = |time: f64, lit: bool, pace: Pace| {
            frame(&ctx, time, Vec::new(), &mut |ui| seen = lit_amount(ui.ctx(), id, lit, pace));
            seen
        };
        // Over a transition of 0.6 seconds, in a straight line, the same on and off.
        let pace = Pace::screens(0.6);
        assert_eq!(draw(0.0, false, pace), 0.0);
        assert_eq!(draw(1.0, true, pace), 0.0, "it starts from dark");
        assert!((draw(1.3, true, pace) - 0.5).abs() < 0.01, "half way at half the time");
        assert_eq!(draw(1.7, true, pace), 1.0);
        assert_eq!(draw(2.0, false, pace), 1.0);
        assert!((draw(2.15, false, pace) - 0.75).abs() < 0.01);
        assert_eq!(draw(2.7, false, pace), 0.0);
        // With a cut it is there at once.
        assert_eq!(draw(3.0, true, Pace::screens(0.0)), 1.0);
        // With reduce motion every glide lasts no time, whatever the transition.
        assert_eq!(glide_lasts(0.6, true), 0.0);
        assert_eq!(glide_lasts(0.6, false), 0.6);
    }

    #[test]
    fn the_reduce_motion_aid_reads_0_as_off() {
        assert!(!reduce_motion_asked("0"));
        assert!(!reduce_motion_asked(""));
        assert!(reduce_motion_asked("1"));
        assert!(reduce_motion_asked("yes"));
        assert!(!system_reduces_motion(), "the tests never ask the computer");
    }

    /// Clicks at `at` (a press and a release), as events.
    fn click_events(at: egui::Pos2) -> Vec<egui::Event> {
        let button = |pressed: bool| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![egui::Event::PointerMoved(at), button(true), button(false)]
    }

    #[test]
    fn a_card_is_toggled_by_a_click_on_its_own_and_not_by_the_rest_of_a_double_click() {
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let id = egui::Id::unique("card under test");
        // What the head and the fold both change: one state, lent to each in turn.
        let state = std::cell::RefCell::new((0_u32, 0_u32, false));
        let toggles = std::cell::Cell::new(0);
        let draw = |time: f64, events: Vec<egui::Event>| {
            frame(&ctx, time, events, &mut |ui| {
                let mut state = state.borrow_mut();
                let open = state.2;
                let shown = Card::new(id).open(open).show(
                    ui,
                    &mut *state,
                    |_, _, state| state.0 += 1,
                    |_, state| {
                        state.1 += 1;
                        "fold"
                    },
                );
                assert_eq!(shown.fold, open.then_some("fold"));
                if shown.toggled() {
                    toggles.set(toggles.get() + 1);
                    state.2 = !state.2;
                }
            });
        };
        let at = pos2(100.0, 20.0);
        draw(0.0, Vec::new());
        draw(1.0, click_events(at));
        draw(1.01, Vec::new());
        assert_eq!(toggles.get(), 1, "one click opens it");
        // The second click of a double-click, and the third of a triple, change nothing.
        draw(1.1, click_events(at));
        draw(1.2, click_events(at));
        assert_eq!(toggles.get(), 1);
        // A click later on closes it.
        draw(3.0, click_events(at));
        assert_eq!(toggles.get(), 2);
        let state = state.borrow();
        assert!(state.0 >= 5 && state.1 >= 2, "the head and the fold both changed the one state: {state:?}");
    }

    #[test]
    fn an_edit_field_keeps_a_draft_and_gives_it_back_once_when_left() {
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let id = egui::Id::unique("field under test");
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(200.0, FIELD));
        let mut name = "Sermon".to_owned();
        let kept = std::cell::RefCell::new(Vec::new());
        let draw = |time: f64, events: Vec<egui::Event>, name: &mut String, takes_empty: bool| {
            frame(&ctx, time, events, &mut |ui| {
                let field = EditField::new(id, name).faint("Name");
                let field = if takes_empty { field.takes_empty() } else { field };
                if let Some(typed) = field.show(ui, rect).kept {
                    kept.borrow_mut().push(typed.clone());
                    *name = typed;
                }
            });
        };
        let key = |key: egui::Key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let typed = |text: &str| vec![egui::Event::Text(text.to_owned())];
        let select_all_key = || {
            vec![egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }]
        };
        // Typed into, it keeps a draft and changes nothing until it is left.
        draw(0.0, Vec::new(), &mut name, false);
        draw(1.0, click_events(rect.center()), &mut name, false);
        draw(1.1, typed(" 2"), &mut name, false);
        draw(1.2, Vec::new(), &mut name, false);
        // Return keeps it, once.
        draw(1.3, vec![key(egui::Key::Enter)], &mut name, false);
        draw(1.4, Vec::new(), &mut name, false);
        // Escape drops what was typed.
        draw(2.0, click_events(rect.center()), &mut name, false);
        draw(2.1, typed("zzz"), &mut name, false);
        draw(2.2, vec![key(egui::Key::Escape)], &mut name, false);
        draw(2.3, Vec::new(), &mut name, false);
        // Emptied, a name is not taken.
        draw(3.0, click_events(rect.center()), &mut name, false);
        draw(3.1, select_all_key(), &mut name, false);
        draw(3.2, vec![key(egui::Key::Backspace)], &mut name, false);
        draw(3.3, vec![key(egui::Key::Enter)], &mut name, false);
        draw(3.4, Vec::new(), &mut name, false);
        let after_names = kept.borrow().len();
        // Unless the field says an empty one means something.
        draw(4.0, click_events(rect.center()), &mut name, true);
        draw(4.1, select_all_key(), &mut name, true);
        draw(4.2, vec![key(egui::Key::Backspace)], &mut name, true);
        draw(4.3, vec![key(egui::Key::Enter)], &mut name, true);
        let kept = kept.borrow();
        assert_eq!(kept.len(), after_names + 1, "{kept:?}");
        assert_eq!(kept.last().map(String::as_str), Some(""));
        assert_eq!(after_names, 1, "kept once, by Return alone: {kept:?}");
        assert!(kept[0].contains('2') && kept[0].contains("Sermon"), "{kept:?}");
    }

    #[test]
    fn words_cut_short_in_a_fold_say_the_whole_on_hover_and_others_say_nothing() {
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let mut ids = Vec::new();
        frame(&ctx, 0.0, Vec::new(), &mut |ui| {
            ui.set_width(220.0);
            for caption in ["Name", "A caption far too long for its room"] {
                ids.push(ui.scope_id().with(("fold caption", caption)));
                fold_row(ui, caption, |_, _| {});
            }
            // A field whose text the caller keeps says nothing of its own.
            let mut typed = String::new();
            let field = Rect::from_min_size(pos2(10.0, 120.0), vec2(200.0, FIELD));
            text_field(ui, field, egui::Id::unique("field the caller keeps"), &mut typed, "Type a message");
            let rect = Rect::from_min_size(pos2(10.0, 200.0), vec2(90.0, FIELD));
            for (at, words) in ["Up", "Down to a time of day, which is long"].into_iter().enumerate() {
                let id = egui::Id::unique(("choice under test", at));
                crate::quick_help::tests::forget();
                choice(ui, rect.translate(vec2(0.0, 40.0 * at as f32)), id, words, ChoiceLook::Window);
                let said = crate::quick_help::tests::has_said(id);
                assert_eq!(said, at == 1, "only the choice that is cut says its whole name");
            }
        });
        assert!(ctx.read_response(ids[0]).is_none(), "a caption that fits takes no pointer");
        assert!(ctx.read_response(ids[1]).is_some(), "a caption cut short says the whole on hover");
    }
}
