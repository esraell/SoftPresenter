//! Gradient fills: their colours, and what they run over.

use sp_model::{GradientForm, GradientPath};

use super::*;

/// The most colours of a gradient looked at: four times what can be set by hand, and few enough to
/// be read for every shape.
const MOST_COLOURS: usize = 40;

/// A `gradFill`.
pub(super) fn gradient(element: Node, colours: &Colours) -> Fill {
    let list = child(element, "gsLst");
    let stop = |g: Node| Some(((num(g, "pos")? / 100_000.0) as f32, colours.inside(g)?));
    let stops: Vec<(f32, Rgba)> =
        list.into_iter().flat_map(|list| children(list, "gs")).take(MOST_COLOURS).filter_map(stop).collect();
    let path = child(element, "path");
    let kind = if path.is_some() { GradientKind::Radial } else { GradientKind::Linear };
    let angle = child(element, "lin").and_then(|line| num(line, "ang")).unwrap_or(5_400_000.0) / 60_000.0;
    let Some((from, mut gradient)) = Gradient::through(kind, angle.rem_euclid(360.0) as f32, &stops) else {
        return Fill::None;
    };
    if gradient.colours(from).all(|(_, colour)| colour == from) {
        return Fill::Solid(from);
    }
    // PowerPoint draws one of two colours smoothly, and one there and back; others colour by colour.
    gradient.smooth = match stops.len() {
        2 => true,
        3 => from == gradient.to && gradient.stops.iter().any(|stop| stop.at == 0.5),
        _ => false,
    };
    gradient.path = path.and_then(|path| {
        // How far in from each side what it starts from lies. With nothing said: the middle.
        let starts = child(path, "fillToRect");
        let share = |name: &str| starts.map_or(0.5, |starts| num(starts, name).unwrap_or(0.0) / 100_000.0);
        let (left, top) = (share("l"), share("t"));
        let (right, bottom) = (1.0 - share("r"), 1.0 - share("b"));
        // (Where the sides pass each other it starts from between them.)
        let between =
            |one: f64, other: f64| if one <= other { (one, other) } else { ((one + other) / 2.0, (one + other) / 2.0) };
        let ((left, right), (top, bottom)) = (between(left, right), between(top, bottom));
        let form =
            if path.attribute("path") == Some("circle") { GradientForm::Circle } else { GradientForm::Rectangle };
        GradientPath::new(form, [left, top, right, bottom].map(|side| side as f32), [0.0, 0.0, 1.0, 1.0]).map(Box::new)
    });
    Fill::Gradient(from, gradient)
}

/// Turns the gradient a shape or a background has itself as far as its box asks (`scaled`): at 45
/// degrees the colour halfway runs from corner to corner, however long the box is. (The standard
/// says it otherwise; this is what PowerPoint draws.)
pub(super) fn turn_to_box(fill: &mut Fill, said: Option<Node>, frame: SlideRect) {
    let line = said.and_then(|own| child(own, "lin"));
    if let (Fill::Gradient(_, gradient), Some(true)) = (fill, line.and_then(|line| flag(line, "scaled"))) {
        let (down, across) = gradient.angle.to_radians().sin_cos();
        let (down, across) = (down * frame.w, across * frame.h);
        if gradient.kind == GradientKind::Linear && (down != 0.0 || across != 0.0) {
            gradient.angle = down.atan2(across).to_degrees().rem_euclid(360.0);
        }
    }
}

/// A gradient (`said` in the file) as a shape in this box has it, turned and mirrored so: turned to
/// the box, and where it doesn't turn with the shape, the part of it that is there.
pub(super) fn settled(fill: &Fill, said: Node, frame: SlideRect, turned: (f32, bool, bool)) -> Fill {
    let mut fill = fill.clone();
    let stays = flag(said, "rotWithShape") == Some(false) && turned != (0.0, false, false);
    let Fill::Gradient(from, gradient) = &fill else { return fill };
    if !stays || frame.w <= 0.0 || frame.h <= 0.0 {
        turn_to_box(&mut fill, Some(said), frame);
        return fill;
    }
    // It runs over the upright box the turned shape stands in.
    let (sin, cos) = turned.0.to_radians().sin_cos();
    let (w, h) = (frame.w * cos.abs() + frame.h * sin.abs(), frame.w * sin.abs() + frame.h * cos.abs());
    let whole = SlideRect { x: frame.x + (frame.w - w) / 2.0, y: frame.y + (frame.h - h) / 2.0, w, h };
    let mut upright = Fill::Gradient(*from, gradient.clone());
    turn_to_box(&mut upright, Some(said), whole);
    let mut object = base_object("", frame);
    (object.rotation, object.flip_h, object.flip_v) = turned;
    match &upright {
        Fill::Gradient(from, gradient) => part_of(*from, gradient, whole, &object, frame),
        _ => fill,
    }
}

/// The part of a gradient over `whole` that is behind an object in it, as the object's own, which
/// turns and is mirrored with it.
pub(super) fn part_of(from: Rgba, gradient: &Gradient, whole: SlideRect, object: &Object, frame: SlideRect) -> Fill {
    let middle = |rect: SlideRect| [rect.x + rect.w / 2.0, rect.y + rect.h / 2.0];
    let (all, own) = (middle(whole), middle(frame));
    if gradient.kind == GradientKind::Radial {
        let Some(path) = gradient.path.as_deref() else { return Fill::Gradient(from, gradient.clone()) };
        let seen = seen_from(path, whole, object, frame).filter(|_| frame.w.min(frame.h) >= 1.0);
        return match seen {
            Some(path) => Fill::Gradient(from, Gradient { path: Some(Box::new(path)), ..gradient.clone() }),
            // (Too thin a shape to say it by: one colour, that at its middle.)
            None => Fill::Solid(gradient.colour_at(from, way_out(path, whole, own))),
        };
    }
    let away = [own[0] - all[0], own[1] - all[1]];
    let angle = gradient.angle - object.rotation;
    let angle = if object.flip_h { 180.0 - angle } else { angle };
    let angle = if object.flip_v { -angle } else { angle }.rem_euclid(360.0);
    let half = |angle: f32, w: f32, h: f32| {
        let (down, across) = angle.to_radians().sin_cos();
        (w * across.abs() + h * down.abs()) / 2.0
    };
    let (down, across) = gradient.angle.to_radians().sin_cos();
    let all = half(gradient.angle, whole.w, whole.h);
    let (middle, own) = (away[0] * across + away[1] * down, half(angle, frame.w, frame.h));
    let share = |place: f32| (place + all) / (2.0 * all);
    let (from, part) = gradient.part(from, share(middle - own), share(middle + own));
    if part.colours(from).all(|(_, colour)| colour == from) {
        return Fill::Solid(from);
    }
    Fill::Gradient(from, Gradient { angle, ..part })
}

/// How far a place is on the way out of a gradient over `whole`: 0 where it starts, 1 at its end.
fn way_out(path: &GradientPath, whole: SlideRect, [x, y]: [f32; 2]) -> f32 {
    let (x, y) = ((x - whole.x) / whole.w.max(1.0), (y - whole.y) / whole.h.max(1.0));
    let (from, to) = (path.from, path.to);
    if path.form == GradientForm::Circle {
        let start = [(from[0] + from[2]) / 2.0, (from[1] + from[3]) / 2.0];
        let away = |x: f32, y: f32| ((x - start[0]) * whole.w).hypot((y - start[1]) * whole.h);
        let corner = |x: f32, y: f32| away(x, y).max(1.0);
        let far = corner(to[0], to[1]).max(corner(to[2], to[1])).max(corner(to[0], to[3])).max(corner(to[2], to[3]));
        return away(x, y) / far;
    }
    let side = |at: f32, near: f32, end: f32| if near == end { 0.0 } else { (at - near) / (end - near) };
    let ways = [side(x, from[0], to[0]), side(y, from[1], to[1]), side(x, from[2], to[2]), side(y, from[3], to[3])];
    ways.into_iter().fold(0.0, f32::max)
}

/// Where a gradient over `whole` starts and ends, as an object in it has it: shares of its box
/// before it is turned and mirrored. (Turned by less than a quarter, one of rectangles is as
/// turned by the nearest.)
fn seen_from(path: &GradientPath, whole: SlideRect, object: &Object, frame: SlideRect) -> Option<GradientPath> {
    let on_slide = |[left, top, right, bottom]: [f32; 4]| {
        [left * whole.w + whole.x, top * whole.h + whole.y, right * whole.w + whole.x, bottom * whole.h + whole.y]
    };
    let (start, mut end) = (on_slide(path.from), on_slide(path.to));
    let circle = path.form == GradientForm::Circle;
    if circle {
        // As far out as its furthest corner, which a turn doesn't change.
        let (x, y) = ((start[0] + start[2]) / 2.0, (start[1] + start[3]) / 2.0);
        let away = |at: f32, one: f32, other: f32| (at - one).abs().max((at - other).abs());
        let half = away(x, end[0], end[2]).hypot(away(y, end[1], end[3])) * std::f32::consts::FRAC_1_SQRT_2;
        end = [x - half, y - half, x + half, y + half];
    }
    let (x, y) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    let turn = if circle { object.rotation } else { (object.rotation / 90.0).round() * 90.0 };
    let (sin, cos) = (-turn).to_radians().sin_cos();
    let own = |[left, top, right, bottom]: [f32; 4], square: bool| {
        let (ax, ay) = ((left + right) / 2.0 - x, (top + bottom) / 2.0 - y);
        let (ax, ay) = (ax * cos - ay * sin, ax * sin + ay * cos);
        let ax = if object.flip_h { -ax } else { ax };
        let ay = if object.flip_v { -ay } else { ay };
        let (w, h) = ((right - left) / 2.0, (bottom - top) / 2.0);
        let (w, h) = if square { (w, h) } else { (w * cos.abs() + h * sin.abs(), w * sin.abs() + h * cos.abs()) };
        let share = |at: f32, long: f32| at / long.max(1.0) + 0.5;
        [share(ax - w, frame.w), share(ay - h, frame.h), share(ax + w, frame.w), share(ay + h, frame.h)]
    };
    GradientPath::new(path.form, own(start, false), own(end, circle))
}

/// From how wide a line's corners are seen to be sharp or round, in slide units: two points.
const CORNERS_SEEN: f32 = 4.0;

/// The corners a line (`a:ln`) says it has.
fn join_of(line: Node) -> Option<sp_model::LineJoin> {
    use sp_model::LineJoin::{Bevel, Miter, Round};
    [("miter", Miter), ("bevel", Bevel), ("round", Round)]
        .iter()
        .find_map(|(name, join)| child(line, name).map(|_| *join))
}

/// Gives an object's line its look: beside its outline where it has one of its own.
pub(super) fn give_line_look(object: &mut Object, look: &sp_model::LineLook) {
    if object.stroke.is_none() {
        return;
    }
    match object.outline.take() {
        Some(outline) => object.outline = Some(outline.with_look(look.clone())),
        // (Only an open line has ends.)
        None => object.set_line_look(sp_model::LineLook { start: None, end: None, ..look.clone() }),
    }
}

impl SlideCx<'_, '_> {
    /// How the line of a shape is dashed, ended, joined and coloured along: as its own says, or its
    /// placeholder's, and its corners as the theme's line has them when it doesn't say.
    pub(super) fn line_look(&self, chain: &[Node], stroke: Option<&StrokeLook>) -> sp_model::LineLook {
        let thin = stroke.map_or(1.0, |stroke| self.geometry.units(25_400.0) / stroke.width);
        let line = chain.iter().find_map(|n| child(child(*n, "spPr")?, "ln"));
        let mut look = line.map(|line| crate::pptx_outline::line_look(line, thin)).unwrap_or_default();
        let own = line.and_then(|line| read_fill(line, &self.colours()));
        // (The theme's line has its dashes, and few have any. Its gradients are drawn as one colour.)
        let says = |name: &str| line.is_some_and(|line| child(line, name).is_some());
        if stroke.is_some() && !says("prstDash") && !says("custDash") {
            let reference = chain.first().and_then(|n| child(child(*n, "style")?, "lnRef"));
            let theirs = reference.and_then(|reference| num(reference, "idx")).and_then(|idx| {
                self.theme_style("lnStyleLst", idx, |style| Some(crate::pptx_outline::line_look(style, thin)))
            });
            if let Some(theirs) = theirs.filter(|theirs| !theirs.dashes.is_empty()) {
                (look.dashes, look.cap) = (theirs.dashes, theirs.cap);
            }
        }
        if let Some(Fill::Gradient(_, gradient)) = own {
            look.gradient = Some(gradient);
        }
        if stroke.is_some_and(|stroke| stroke.width >= CORNERS_SEEN) {
            let theirs = || {
                let reference = child(child(*chain.first()?, "style")?, "lnRef")?;
                self.theme_style("lnStyleLst", num(reference, "idx")?, join_of)
            };
            look.join = line.and_then(join_of).or_else(theirs).unwrap_or_default();
        }
        look
    }

    /// What the group a shape is in is filled with, as the shape has it: the part of a gradient over
    /// all of the group that is behind the shape.
    pub(super) fn part_of_groups(&self, fill: Fill, shape: &Object, frame: SlideRect) -> Fill {
        match (&fill, &self.group_fill) {
            (Fill::Gradient(from, gradient), Some((_, whole))) if whole.w > 0.0 && whole.h > 0.0 => {
                part_of(*from, gradient, *whole, shape, frame)
            }
            _ => fill,
        }
    }
}
