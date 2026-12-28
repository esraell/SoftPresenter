//! Gradients, drawn: through all their colours, along a line, or out from a place as circles or
//! rectangles.

use sp_model::{Gradient, GradientForm, GradientKind, GradientPath, Rgba};
use vello::Scene;
use vello::kurbo::{Affine, BezPath, Point, Rect, Shape};
use vello::peniko::{self, Brush, Color, ColorStop, Fill};

/// A gradient over a box, as a brush, from `from` to the gradient's own colour. (One that runs out
/// as rectangles is no brush: as one, for words, it runs out as circles. [`fill`] draws it.)
pub(crate) fn brush(gradient: &Gradient, from: Rgba, area: Rect) -> Brush {
    let made = match (gradient.kind, &gradient.path) {
        (GradientKind::Radial, Some(path)) => {
            let [left, top, right, bottom] = within(path.from, area);
            let middle = Point::new((left + right) / 2.0, (top + bottom) / 2.0);
            let [left, top, right, bottom] = within(path.to, area);
            let away = |at: f64, one: f64, other: f64| (at - one).abs().max((at - other).abs());
            let radius = away(middle.x, left, right).hypot(away(middle.y, top, bottom));
            peniko::Gradient::new_radial(middle, radius.max(1.0) as f32)
        }
        (GradientKind::Radial, None) => {
            let radius = (area.width().max(area.height()) / 2.0) as f32;
            peniko::Gradient::new_radial(area.center(), radius.max(1.0))
        }
        _ => {
            let angle = f64::from(gradient.angle).to_radians();
            let (dx, dy) = (angle.cos(), angle.sin());
            // Half the box's extent along the way the gradient runs.
            let half = (area.width() * dx.abs() + area.height() * dy.abs()) / 2.0;
            let centre = area.center();
            peniko::Gradient::new_linear(
                (centre.x - dx * half, centre.y - dy * half),
                (centre.x + dx * half, centre.y + dy * half),
            )
        }
    };
    Brush::Gradient(made.with_stops(&*stops(gradient, from)))
}

/// Fills a form with a gradient that runs over the box `area`.
pub(crate) fn fill(
    scene: &mut Scene,
    rule: Fill,
    placed: Affine,
    (gradient, from): (&Gradient, Rgba),
    area: Rect,
    form: &impl Shape,
) {
    let path = gradient.path.as_deref().filter(|path| path.form == GradientForm::Rectangle);
    match path.filter(|_| gradient.kind == GradientKind::Radial) {
        Some(path) => {
            scene.push_clip_layer(rule, placed, form);
            rectangles(scene, placed, (gradient, from), path, area);
            scene.pop_layer();
        }
        None => scene.fill(rule, placed, &brush(gradient, from, area), None, form),
    }
}

/// The four sides out from the rectangle a gradient starts at, each a gradient of its own up to
/// the lines between their corners.
fn rectangles(scene: &mut Scene, placed: Affine, (gradient, from): (&Gradient, Rgba), path: &GradientPath, area: Rect) {
    let (inner, outer) = (within(path.from, area), within(path.to, area));
    let across = both_ways(gradient, from, [outer[0], inner[0], inner[2], outer[2]], |x| Point::new(x, 0.0));
    let down = both_ways(gradient, from, [outer[1], inner[1], inner[3], outer[3]], |y| Point::new(0.0, y));
    // A corner of the inner rectangle, and one past the outer one, so that no edge of a side shows
    // at the edge of the form.
    let corner = |x: usize, y: usize, out: bool| {
        let past = |side: usize| if out { inner[side] + (outer[side] - inner[side]) * 1.5 } else { inner[side] };
        Point::new(past(x), past(y))
    };
    let side = |(x0, y0): (usize, usize), (x1, y1): (usize, usize)| {
        let mut side = BezPath::new();
        side.move_to(corner(x0, y0, false));
        side.line_to(corner(x0, y0, true));
        side.line_to(corner(x1, y1, true));
        side.line_to(corner(x1, y1, false));
        side.close_path();
        side
    };
    let mut paint = |brush: &Brush, form: &BezPath| scene.fill(Fill::NonZero, placed, brush, None, form);
    if gradient.colours(from).all(|(_, colour)| colour.a == 255) {
        // The sides above and below lie over the other two, so that nothing shows between them.
        paint(&across, &area.inflate(2.0, 2.0).to_path(0.1));
    } else {
        paint(&across, &side((0, 1), (0, 3)));
        paint(&across, &side((2, 1), (2, 3)));
        let middle = Rect::new(inner[0], inner[1], inner[2], inner[3]);
        paint(&Brush::Solid(colour(from)), &middle.to_path(0.1));
    }
    if outer[1] < inner[1] {
        paint(&down, &side((0, 1), (2, 1)));
    }
    if outer[3] > inner[3] {
        paint(&down, &side((0, 3), (2, 3)));
    }
}

/// A gradient from the middle two of four places out to the first and to the last, along a line.
fn both_ways(gradient: &Gradient, from: Rgba, [left, near, far, right]: [f64; 4], at: fn(f64) -> Point) -> Brush {
    // (A side that lies the wrong way round isn't seen: the start is outside the box there.)
    let (first, last) = (left.min(near), right.max(far));
    let long = (last - first).max(1e-6);
    let place = |x: f64| ((x - first) / long) as f32;
    let stop = |x: f64, colour: Rgba| ColorStop::from((place(x), self::colour(colour)));
    let mut stops: Vec<ColorStop> = Vec::new();
    if left < near {
        stops.extend(
            gradient
                .drawn(from)
                .into_iter()
                .map(|(share, colour)| stop(near + (left - near) * f64::from(share), colour)),
        );
        stops.reverse();
    }
    if right > far {
        stops.extend(
            gradient
                .drawn(from)
                .into_iter()
                .map(|(share, colour)| stop(far + (right - far) * f64::from(share), colour)),
        );
    }
    if stops.is_empty() {
        stops.push(stop(near, from));
    }
    Brush::Gradient(peniko::Gradient::new_linear(at(first), at(last)).with_stops(&*stops))
}

fn stops(gradient: &Gradient, from: Rgba) -> Vec<ColorStop> {
    gradient.drawn(from).into_iter().map(|(at, made)| ColorStop::from((at, colour(made)))).collect()
}

/// Sides given as shares of a box, on the slide.
fn within([left, top, right, bottom]: [f32; 4], area: Rect) -> [f64; 4] {
    let across = |share: f32| area.x0 + f64::from(share) * area.width();
    let down = |share: f32| area.y0 + f64::from(share) * area.height();
    [across(left), down(top), across(right), down(bottom)]
}

fn colour(c: Rgba) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}
