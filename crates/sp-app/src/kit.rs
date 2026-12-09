//! The dashboard's kit: the few parts the right column and the top bar are made of, drawn as a
//! piece of equipment. Every control is one of four things.
//!
//! - **Panel**: the matte surface. It carries no meaning; nothing here draws it.
//! - **Key**: a raised cap ([`key`], with a [`Key`] for its look). A momentary key goes down
//!   under the press and springs back; a latching key stays down while it is the one in use
//!   ([`Key::held`]). The top bar's keys don't move ([`bar_key`]).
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
        Pace::Screens(transition_seconds.clamp(0.0, LAMP_MAX))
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

/// Whether the computer is set to reduce motion: then nothing springs, fades or grows. The app
/// doesn't read the systems' own settings yet, so this is false but for the testing aid.
pub fn reduce_motion() -> bool {
    // Testing aid: SOFTPRESENTER_REDUCE_MOTION=1 draws the kit as with the system's reduce
    // motion setting on: every lamp, key and fold changes at once.
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| crate::testing_aids::capture_set("SOFTPRESENTER_REDUCE_MOTION"))
}

/// The value kept under `id`, sent on to `to` (in `lasts` seconds, eased by `ease`) and read
/// now. A value seen for the first time starts where it is going: nothing fades in when a
/// window opens. Asks for the window to be drawn again only while the value is moving.
pub fn glide(ctx: &egui::Context, id: egui::Id, to: f32, lasts: f32, ease: Ease) -> f32 {
    let now = ctx.input(|input| input.time);
    let lasts = if reduce_motion() { 0.0 } else { lasts };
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

/// How lit the thing kept under `id` is now, from 0 (dark) to 1, as it follows `lit` at `pace`.
pub fn lit_amount(ctx: &egui::Context, id: egui::Id, lit: bool, pace: Pace) -> f32 {
    let (lasts, ease) = pace.of(lit);
    glide(ctx, id.with("lit"), if lit { 1.0 } else { 0.0 }, lasts, ease).clamp(0.0, 1.0)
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

/// The outline of `rect` with its corners rounded, as points going round.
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

/// `rect` filled from `top` at its head to `bottom` at its foot, its corners rounded. The
/// toolkit fills with one colour, so the edge is drawn in the colour between the two, and the
/// rest as a mesh just inside it.
fn graded(rect: Rect, corner: CornerRadius, [top, bottom]: [Color32; 2]) -> Vec<Shape> {
    if top == bottom {
        return vec![Shape::rect_filled(rect, corner, top)];
    }
    let inside = rect.shrink(0.5);
    let mut mesh = egui::Mesh::default();
    let colour_at = |y: f32| mixed(bottom, top, (y - inside.min.y) / inside.height().max(1.0));
    mesh.colored_vertex(inside.center(), colour_at(inside.center().y));
    let outline = rounded(inside, corner);
    for point in &outline {
        mesh.colored_vertex(*point, colour_at(point.y));
    }
    let count = outline.len() as u32;
    for at in 0..count {
        mesh.add_triangle(0, 1 + at, 1 + (at + 1) % count);
    }
    vec![Shape::rect_filled(rect, corner, mixed(bottom, top, 0.5)), Shape::mesh(mesh)]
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
    let radius = size / 2.0;
    if amount > 0.0 {
        painter.circle_filled(centre, radius + 5.0, colour.gamma_multiply(0.10 * amount));
        painter.circle_filled(centre, radius + 2.5, colour.gamma_multiply(0.26 * amount));
    }
    painter.circle_filled(centre, radius, mixed(colour, SOCKET, amount));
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

/// A key. `rect` is its face at rest; its lower edge is drawn under that, [`Key::depth`] deep,
/// so leave that much room below. The press is drawn, not laid out: the face moves down inside
/// its own slot and nothing round it moves. Returns the response and where the face is this
/// frame, to draw its lamp and its words on.
pub fn key(ui: &egui::Ui, rect: Rect, id: egui::Id, look: &Key) -> (egui::Response, Rect) {
    let sense = if look.enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect.with_max_y(rect.max.y + look.depth), id, sense);
    let face = paint_key(ui, rect, id, look, response.is_pointer_button_down_on(), response.hovered());
    (response, face)
}

/// Draws a key whose press and hover are known (see [`key`]). Returns where its face is.
pub fn paint_key(ui: &egui::Ui, rect: Rect, id: egui::Id, look: &Key, down: bool, hovered: bool) -> Rect {
    let pressed = pressed_amount(ui.ctx(), id, down && look.enabled);
    // A latching key in use rests at its held depth, and the press takes it on from there: it
    // never rises when the pointer leaves it.
    let offset = (look.held + (look.travel - look.held).max(0.0) * pressed).min(look.depth);
    let face = rect.translate(vec2(0.0, offset));
    let corner = round(look.corner);
    let faded = |colour: Color32| if look.enabled { colour } else { colour.gamma_multiply(0.4) };
    let painter = ui.painter();
    if look.shadow {
        let under = rect.translate(vec2(0.0, look.depth + 1.5)).expand2(vec2(0.5, 0.0));
        painter.rect_filled(under, corner, Color32::from_black_alpha(70));
    }
    // The edge it stands on: what shows of it under the face.
    let edge = Rect::from_min_max(pos2(rect.min.x, face.min.y + look.corner), rect.max + vec2(0.0, look.depth));
    painter.rect_filled(edge, CornerRadius { nw: 0, ne: 0, ..corner }, faded(look.edge));
    painter.rect_filled(face, corner, faded(if hovered && look.enabled { look.hover } else { look.fill }));
    if let Some(glow) = look.glow {
        // A glow from inside: two soft rings, stronger toward the rim.
        painter.rect_stroke(face.shrink(1.0), corner, Stroke::new(4.0, glow.gamma_multiply(0.05)), StrokeKind::Inside);
        painter.rect_stroke(face.shrink(1.0), corner, Stroke::new(9.0, glow.gamma_multiply(0.04)), StrokeKind::Inside);
    }
    if look.held > 0.0 {
        painter.rect_stroke(face, corner, Stroke::new(1.0, light(0.1)), StrokeKind::Inside);
    } else {
        painter.add(top_light(face, corner, if look.enabled { look.top_light } else { 0.0 }));
    }
    face
}

/// A small key with words on it (Show, Hide, Run, Take off), in `rect`. `on` holds it down as
/// a latching key in use.
pub fn word_key(ui: &egui::Ui, rect: Rect, id: egui::Id, words: &str, on: bool, enabled: bool) -> egui::Response {
    let look = Key::small().latched(on).enabled(enabled);
    let (response, face) = key(ui, rect, id, &look);
    let ink = match (enabled, on || response.hovered()) {
        (false, _) => TEXT_FAINT,
        (true, true) => TEXT,
        (true, false) => TEXT_DIM,
    };
    ui.painter().text(face.center(), Align2::CENTER_CENTER, words, FontId::proportional(12.5), ink);
    response
}

/// How wide a [`word_key`] is that may say any of `wordings`: the widest, with room either
/// side, so it keeps one width whatever it says.
pub fn word_key_width(ui: &egui::Ui, wordings: &[&str]) -> f32 {
    crate::studio::widest(ui, wordings, &FontId::proportional(12.5)) + 26.0
}

/// A small key with a mark on it (play, pause, reset, +), in `rect`; `dim` draws the mark a
/// little dimmer until the pointer is over it.
pub fn mark_key(ui: &egui::Ui, rect: Rect, id: egui::Id, icon: Icon, glyph: f32, dim: bool) -> egui::Response {
    let (response, face) = key(ui, rect, id, &Key::small());
    let ink = if dim && !response.hovered() { TEXT_DIM } else { TEXT };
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
        let glow = |strength: f32| colour.gamma_multiply(strength * amount);
        painter.rect_stroke(rect.shrink(1.0), corner, Stroke::new(4.0, glow(0.05)), StrokeKind::Inside);
        painter.rect_stroke(rect.shrink(1.0), corner, Stroke::new(8.0, glow(0.04)), StrokeKind::Inside);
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
    let off_rect = Rect::from_min_size(min, vec2(off_wide, ROCKER - 2.0));
    let on_rect = Rect::from_min_size(pos2(off_rect.max.x + 3.0, min.y), vec2(on_wide, ROCKER - 2.0));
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

// ───────────────────────────── choices and menus ─────────────────────────────

/// How a [`choice`] is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceLook {
    /// In a fold: a window, as a field is.
    Window,
    /// On a page (which playlist, which stage screen): a small key.
    Key,
}

/// A choice: a field in `rect` that says the one in use (`words`), with a chevron at its right.
/// It opens the app's own menu under it: give the response to [`menu`], and draw each choice
/// with [`menu_row`], the one in use ticked. Words wider than the field are cut short with "…".
pub fn choice(ui: &egui::Ui, rect: Rect, id: egui::Id, words: &str, look: ChoiceLook) -> egui::Response {
    let (response, face) = match look {
        ChoiceLook::Window => {
            let response = ui.interact(rect, id, Sense::click());
            window(ui.painter(), rect, 6.0);
            (response, rect)
        }
        ChoiceLook::Key => key(ui, rect.with_max_y(rect.max.y - 2.0), id, &Key::small().corner(7.0)),
    };
    let chevron = Rect::from_center_size(pos2(face.max.x - 15.0, face.center().y), vec2(11.0, 11.0));
    icons::paint(ui.painter(), Icon::ChevronDown, chevron, if response.hovered() { TEXT } else { TEXT_DIM });
    let room = chevron.min.x - 6.0 - (face.min.x + 10.0);
    let line = crate::studio::spaced_within(ui, words, FontId::proportional(12.5), TEXT, 0.0, room);
    let at = pos2(face.min.x + 10.0, face.center().y - line.size().y / 2.0);
    ui.painter().galley(at, line, TEXT);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, words));
    response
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
    let top = ui.max_rect().expand2(vec2(5.0, 5.0));
    ui.painter().add(top_light(top, round(10.0), 0.07));
    contents(ui)
}

/// One row of a [`menu`]: 28 tall, lighter under the pointer. `ticked` is `Some` in a menu of
/// choices, which keeps room for the tick at its left: `Some(true)` for the one in use, with a
/// white tick. `swatch` draws a round dot of that colour before the words (a macro's colours).
pub fn menu_row(ui: &mut egui::Ui, ticked: Option<bool>, swatch: Option<Color32>, words: &str) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(words.to_owned(), font, TEXT);
    let before = if ticked.is_some() { 26.0 } else { 10.0 } + if swatch.is_some() { 21.0 } else { 0.0 };
    let wide = (before + galley.size().x + 14.0).max(ui.available_width());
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
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::MenuItemRadio, true, ticked == Some(true), words));
    if response.clicked() {
        ui.close();
    }
    response
}

/// A line parting two groups of a [`menu`]'s rows.
pub fn menu_line(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y - 0.5, Stroke::new(1.0, Color32::from_black_alpha(128)));
    ui.painter().hline(rect.x_range(), rect.center().y + 0.5, Stroke::new(1.0, light(0.05)));
}

// ───────────────────────────── fields ─────────────────────────────

/// A field to type in: a window `rect`, with egui's own text box in it. `faint` is said while it
/// is empty. Returns the text box's response: keep what was typed when it `lost_focus()`
/// (leaving it, or Return), and leave things as they were when Escape was what left it.
pub fn text_field(ui: &mut egui::Ui, rect: Rect, id: egui::Id, text: &mut String, faint: &str) -> egui::Response {
    text_field_in(ui, rect, id, text, faint, FontId::proportional(13.0))
}

/// The same window with a particular face, such as the fixed-width face for a time.
pub fn text_field_in(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    text: &mut String,
    faint: &str,
    font: FontId,
) -> egui::Response {
    window(ui.painter(), rect, 6.0);
    let inner = Rect::from_min_max(pos2(rect.min.x + 9.0, rect.min.y + 1.0), pos2(rect.max.x - 9.0, rect.max.y - 1.0));
    let field = egui::TextEdit::singleline(text)
        .id(id)
        .hint_text(egui::RichText::new(faint).font(font.clone()).color(TEXT_FAINT))
        .font(font)
        .background_color(Color32::TRANSPARENT)
        .frame(egui::Frame::new())
        .align(Align2::LEFT_CENTER)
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
}

/// What [`Card::show`] gives back.
pub struct CardShown<R> {
    /// What the head's contents returned.
    pub inner: R,
    /// The card's own response: a click on it away from its keys (or Return or Space while it
    /// has the keyboard) opens its fold, or closes it. Add its hint and its right-click menu.
    pub head: egui::Response,
}

impl Card {
    /// A card for the thing `id` stands for (its item's id, so its lamp and fold stay its own
    /// when the list changes).
    pub fn new(id: egui::Id) -> Card {
        Card { id, open: false, lamp: None, tall: CARD_TALL, folds: true }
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

    /// A card taller than the usual (a name on three lines), or slimmer (a track, 34).
    // No page is built on the kit yet (the tabs are rebuilt on it one by one); the Audio tab's
    // tracks are the first to need this.
    #[cfg_attr(not(test), allow(dead_code))]
    #[must_use]
    pub fn tall(self, tall: f32) -> Card {
        Card { tall, ..self }
    }

    /// A card with nothing to fold out: a click on it does whatever the caller makes of
    /// `head.clicked()`, and it is not lighter under the pointer unless it takes clicks.
    #[must_use]
    pub fn plain(self) -> Card {
        Card { folds: false, ..self }
    }

    /// Draws the card across the width there is. `head` is given the row inside the card's
    /// padding, right of its lamp, to place the name, the readout and the keys in (keys lie over
    /// the card, so a click on one is that key's alone). `fold` draws the settings, top down,
    /// while the card is open: use [`fold_row`] for each. The fold grows down over
    /// [`FOLD_GROWS`] and closes at once.
    pub fn show<R>(
        self,
        ui: &mut egui::Ui,
        head: impl FnOnce(&mut egui::Ui, Rect) -> R,
        fold: impl FnOnce(&mut egui::Ui),
    ) -> CardShown<R> {
        self.show_with_underlay(ui, |_, _| {}, head, fold)
    }

    /// Like [`Self::show`], but registers a drag grip under the card's own click target.
    pub fn show_with_underlay<R>(
        self,
        ui: &mut egui::Ui,
        underlay: impl FnOnce(&egui::Ui, Rect),
        head: impl FnOnce(&mut egui::Ui, Rect) -> R,
        fold: impl FnOnce(&mut egui::Ui),
    ) -> CardShown<R> {
        let Card { id, open, lamp: card_lamp, tall, folds } = self;
        let width = ui.available_width();
        let slot = ui.painter().add(Shape::Noop);
        let (top, _) = ui.allocate_exact_size(vec2(width, tall), Sense::hover());
        let mut row =
            Rect::from_min_max(pos2(top.min.x + 11.0, top.min.y + 7.0), pos2(top.max.x - 8.0, top.max.y - 7.0));
        if let Some(lit) = card_lamp {
            lamp(ui, pos2(row.min.x + 3.0, top.center().y), 6.0, id.with("card lamp"), lit, Pace::Lamp);
            row.min.x += 6.0 + 8.0;
        }
        underlay(ui, row);
        // The card takes clicks over its drag grip, and its keys take clicks over the card.
        let back = ui.interact(top, id.with("card"), Sense::click());
        let inner = head(ui, row);
        // The fold: laid out in full under the card, shown as far as it has grown.
        let grown_id = id.with("fold height");
        let mut whole = top;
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
            fold(&mut child);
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
        let hovered = folds && back.hovered();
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
            ui.painter().rect_stroke(whole.expand(2.0), CARD_CORNER + 2.0, Stroke::new(2.0, TEXT), StrokeKind::Outside);
        }
        CardShown { inner, head: back }
    }
}

/// One row of a card's fold: `caption` in capitals, [`CAPTION`] wide, then a field [`FIELD`]
/// tall, which `field` draws in the rectangle it is given (a [`text_field`], a [`choice`], a
/// key). Every change is kept on leaving the field or pressing Return: a fold has no Done key.
pub fn fold_row<R>(ui: &mut egui::Ui, caption: &str, field: impl FnOnce(&mut egui::Ui, Rect) -> R) -> R {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), FIELD), Sense::hover());
    let font = fixed_semibold(10.5);
    let words = crate::studio::spaced_within(ui, &caption.to_uppercase(), font, TEXT_DIM, 0.6, CAPTION);
    ui.painter().galley(pos2(row.min.x, row.center().y - words.size().y / 2.0), words, TEXT_DIM);
    field(ui, row.with_min_x(row.min.x + CAPTION + 8.0))
}

/// A row of a fold for an on/off setting: what it is (`name`) and what it does (`about`, small
/// and faint) at the left, [`off_on`] at the right. Returns the pair's responses and the
/// choice, when a click changed it.
pub fn fold_switch(
    ui: &mut egui::Ui,
    id: egui::Id,
    name: &str,
    about: &str,
    on: bool,
) -> ([egui::Response; 2], Option<bool>) {
    let pair = off_on_width(ui);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let room = row.width() - pair - 8.0;
    let name = crate::studio::spaced_within(ui, name, crate::studio::semibold(12.5), TEXT, 0.0, room);
    let about = crate::studio::spaced_within(ui, about, FontId::proportional(11.0), TEXT_FAINT, 0.0, room);
    let block = name.size().y + about.size().y;
    let top = row.center().y - block / 2.0;
    let name_tall = name.size().y;
    ui.painter().galley(pos2(row.min.x, top), name, TEXT);
    ui.painter().galley(pos2(row.min.x, top + name_tall), about, TEXT_FAINT);
    off_on(ui, pos2(row.max.x - pair, row.center().y - ROCKER / 2.0), id, on)
}

// ───────────────────────────── pages ─────────────────────────────

/// What a page keeps while it is drawn, for its heading and its fades.
#[derive(Clone, Copy, Debug)]
struct PageNow {
    /// What shows of the page.
    view: Rect,
    /// Whether anything of the page has been drawn yet: its first heading stays put.
    begun: bool,
    /// Where the heading that stays put ends.
    heading_ends: Option<f32>,
}

fn page_id() -> egui::Id {
    egui::Id::unique("kit page being drawn")
}

/// A tab's page: `contents`, scrolled when it is longer than its room, with no scroll bar.
/// Its first [`heading`] stays put and the cards pass under it, fading over the 24 pt below
/// it; a page that starts with a plate fades over its top 26 pt instead. At the foot the last
/// 26 pt fade. Each fade shows only while there is more that way. `scrolled` puts the page
/// that far down (a testing aid's). Returns what `contents` did.
pub fn page<R>(
    ui: &mut egui::Ui,
    salt: &'static str,
    scrolled: Option<f32>,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let view = ui.available_rect_before_wrap();
    ui.data_mut(|data| data.insert_temp(page_id(), PageNow { view, begun: false, heading_ends: None }));
    let mut area = egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(down) = scrolled {
        area = area.vertical_scroll_offset(down);
    }
    let shown = area.show(ui, contents);
    let now: Option<PageNow> = ui.data(|data| data.get_temp(page_id()));
    ui.data_mut(|data| data.remove::<PageNow>(page_id()));
    let view = shown.inner_rect;
    let (above, below) = more_each_way(shown.state.clamped_offset().y, shown.content_size.y, view.height());
    let fade = |ui: &egui::Ui, band: Rect, toward_foot: bool| {
        let (solid, clear) = (PANEL, Color32::TRANSPARENT);
        let (top, foot) = if toward_foot { (clear, solid) } else { (solid, clear) };
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(band.left_top(), top);
        mesh.colored_vertex(band.right_top(), top);
        mesh.colored_vertex(band.left_bottom(), foot);
        mesh.colored_vertex(band.right_bottom(), foot);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        ui.painter().with_clip_rect(view).add(Shape::mesh(mesh));
    };
    if above {
        let (from, tall) = match now.and_then(|now| now.heading_ends) {
            Some(ends) => (ends, 24.0),
            None => (view.min.y, 26.0),
        };
        fade(ui, Rect::from_min_max(pos2(view.min.x, from), pos2(view.max.x, from + tall)), false);
    }
    if below {
        fade(ui, Rect::from_min_max(pos2(view.min.x, view.max.y - 26.0), view.max), true);
    }
    shown.inner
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
/// (`add`), a small + key at the right. The first one on a [`page`] is [`HEADING`] tall (the
/// row it gives back is the lower [`SUBHEADING`] of that, where its words stand) and stays put
/// while the page scrolls; a later one is [`SUBHEADING`] tall and scrolls with the cards. After the first heading, and whatever else is placed in its row, call
/// [`under_heading`], so the cards pass under it.
pub fn heading(ui: &mut egui::Ui, title: &str, add: bool) -> Heading {
    let now: Option<PageNow> = ui.data(|data| data.get_temp(page_id()));
    let first = now.is_some_and(|now| !now.begun);
    let tall = if first { HEADING } else { SUBHEADING };
    if !first {
        ui.add_space(4.0);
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
    let name = sample.name.clone();
    let shown = card.show(
        ui,
        |ui, row| {
            let key_at = |place: f32| {
                Rect::from_min_size(
                    pos2(row.max.x - 30.0 - place * 42.0 - 36.0, row.center().y - 17.0),
                    vec2(36.0, 32.0),
                )
            };
            let readout =
                Rect::from_min_size(pos2(key_at(1.0).min.x - 8.0 - 96.0, row.center().y - 14.0), vec2(96.0, 28.0));
            ui.painter().text(row.left_center(), Align2::LEFT_CENTER, &name, crate::studio::semibold(13.0), TEXT);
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
        |ui| {
            fold_row(ui, "Name", |ui, rect| {
                text_field(ui, rect, id.with("name"), &mut sample.name, "Name").hint("Sample: a field.");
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
        },
    );
    if shown.head.hint("Sample: a click on a card opens its fold.").clicked() {
        sample.open = if open { None } else { Some(0) };
        if !open {
            // Opened, its name is ready to type over.
            select_all(ui, id.with("name"), &sample.name);
        }
    }
    // A card as a message's: lamp, name, and a latching key that says Hide while it is up.
    let lit = sample.shown.then_some(HOT);
    let shown = Card::new(id.with(1)).lamp(lit).plain().show(
        ui,
        |ui, row| {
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
        |_| {},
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
    ui.data_mut(|data| data.insert_temp(id, sample));
}

#[cfg(test)]
mod tests {
    use super::*;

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
                page(ui, "kit sample", None, sample_page);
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
            page(ui, "no heading", None, |ui| {
                no_heading(ui);
                for at in 0..2 {
                    let id = egui::Id::unique(("slim card", at));
                    let shown = Card::new(id).plain().tall(34.0).show(ui, |_, row| row, |_| {});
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
}
