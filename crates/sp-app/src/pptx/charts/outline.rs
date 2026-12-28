//! The outlines a chart is made of, worked out from numbers alone: lines through points, the band
//! under a line, the slice of a pie or a ring. In slide units.

use std::f64::consts::{FRAC_PI_2, TAU};

pub type Point = (f64, f64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(Point),
    Line(Point),
    /// Two points that pull the line, and where it ends.
    Curve(Point, Point, Point),
    Close,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path(pub Vec<Step>);

/// The points that pull a smooth line on its way from `b` to `c`, with the points before and after.
fn pulled(a: Point, b: Point, c: Point, d: Point) -> (Point, Point) {
    ((b.0 + (c.0 - a.0) / 6.0, b.1 + (c.1 - a.1) / 6.0), (c.0 - (d.0 - b.0) / 6.0, c.1 - (d.1 - b.1) / 6.0))
}

fn onward(points: &[Point], smooth: bool, steps: &mut Vec<Step>) {
    for at in 1..points.len() {
        let (b, c) = (points[at - 1], points[at]);
        steps.push(if smooth && points.len() > 2 {
            let (first, second) = pulled(points[at.saturating_sub(2)], b, c, points.get(at + 1).copied().unwrap_or(c));
            Step::Curve(first, second, c)
        } else {
            Step::Line(c)
        });
    }
}

/// A line through points, straight from one to the next or smooth.
pub fn through(points: &[Point], smooth: bool) -> Path {
    let Some(first) = points.first() else { return Path::default() };
    let mut steps = vec![Step::Move(*first)];
    onward(points, smooth, &mut steps);
    Path(steps)
}

/// What is between a line and the one under it, each from left to right, as far as it is in a box
/// between these corners.
pub fn between(over: &[Point], under: &[Point], (from, to): (Point, Point)) -> Path {
    let mut around = over.to_vec();
    around.extend(under.iter().rev());
    // Cut off along each side in turn, where one of the edges crosses it.
    for (at, end, more) in [(0, from.0, true), (0, to.0, false), (1, from.1, true), (1, to.1, false)] {
        let of = |point: Point| if at == 0 { point.0 } else { point.1 };
        let inside = |point: Point| if more { of(point) >= end } else { of(point) <= end };
        let mut kept = Vec::with_capacity(around.len() + 2);
        for (nth, point) in around.iter().enumerate() {
            let before = around[(nth + around.len() - 1) % around.len()];
            if inside(before) != inside(*point) {
                let share = (end - of(before)) / (of(*point) - of(before));
                let other = |a: f64, b: f64| a + (b - a) * share;
                kept.push(if at == 0 { (end, other(before.1, point.1)) } else { (other(before.0, point.0), end) });
            }
            if inside(*point) {
                kept.push(*point);
            }
        }
        around = kept;
    }
    let mut path = through(&around, false);
    if !path.0.is_empty() {
        path.0.push(Step::Close);
    }
    path
}

/// Where a point is on a circle: turned by `angle` clockwise from its top.
pub fn on_circle((x, y): Point, radius: f64, angle: f64) -> Point {
    (x + radius * angle.sin(), y - radius * angle.cos())
}

/// Along a circle, from one angle to another.
fn arc(middle: Point, radius: f64, from: f64, to: f64, steps: &mut Vec<Step>) {
    let pieces = ((to - from).abs() / FRAC_PI_2 - 1e-9).ceil().clamp(1.0, 4.0);
    let turn = (to - from) / pieces;
    let pull = 4.0 / 3.0 * (turn / 4.0).tan() * radius;
    for piece in 0..pieces as usize {
        let (a, b) = (from + turn * piece as f64, from + turn * (piece + 1) as f64);
        let (start, end) = (on_circle(middle, radius, a), on_circle(middle, radius, b));
        let first = (start.0 + pull * a.cos(), start.1 + pull * a.sin());
        let second = (end.0 - pull * b.cos(), end.1 - pull * b.sin());
        steps.push(Step::Curve(first, second, end));
    }
}

/// A slice of a pie, or of a ring when `inner` is more than nothing, from one angle to another
/// (clockwise from the top, a whole turn at most).
pub fn slice(middle: Point, radius: f64, inner: f64, from: f64, to: f64) -> Path {
    let to = to.clamp(from, from + TAU);
    let whole = to - from > TAU - 1e-6;
    let mut steps = vec![Step::Move(on_circle(middle, radius, from))];
    arc(middle, radius, from, to, &mut steps);
    if inner > 0.0 {
        if whole {
            steps.push(Step::Close);
            steps.push(Step::Move(on_circle(middle, inner, to)));
        } else {
            steps.push(Step::Line(on_circle(middle, inner, to)));
        }
        arc(middle, inner, to, from, &mut steps);
    } else if !whole {
        steps.push(Step::Line(middle));
    }
    steps.push(Step::Close);
    Path(steps)
}

/// A path as straight lines, each curve in `pieces`.
pub fn straight(path: &Path, pieces: usize) -> Vec<(Point, Point)> {
    let mut lines = Vec::new();
    let (mut start, mut at) = ((0.0, 0.0), (0.0, 0.0));
    for step in &path.0 {
        match *step {
            Step::Move(to) => (start, at) = (to, to),
            Step::Line(to) => {
                lines.push((at, to));
                at = to;
            }
            Step::Curve(first, second, end) => {
                let from = at;
                for piece in 1..=pieces {
                    let t = piece as f64 / pieces as f64;
                    let u = 1.0 - t;
                    let mix = |a: f64, b: f64, c: f64, d: f64| {
                        u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                    };
                    let to = (mix(from.0, first.0, second.0, end.0), mix(from.1, first.1, second.1, end.1));
                    lines.push((at, to));
                    at = to;
                }
            }
            Step::Close => {
                lines.push((at, start));
                at = start;
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How large what is inside a path is.
    fn area(path: &Path) -> f64 {
        straight(path, 32).iter().map(|((ax, ay), (bx, by))| ax * by - bx * ay).sum::<f64>().abs() / 2.0
    }

    #[test]
    fn a_slice_is_as_large_as_its_share_of_the_circle() {
        let whole = std::f64::consts::PI * 100.0 * 100.0;
        for share in [0.01, 0.25, 0.5, 0.8, 1.0] {
            let pie = slice((500.0, 500.0), 100.0, 0.0, 1.0, 1.0 + TAU * share);
            assert!((area(&pie) - whole * share).abs() < whole * 0.005, "{share}: {}", area(&pie));
            let ring = slice((500.0, 500.0), 100.0, 50.0, 1.0, 1.0 + TAU * share);
            assert!((area(&ring) - whole * share * 0.75).abs() < whole * 0.005, "{share}: {}", area(&ring));
        }
        assert_eq!(slice((0.0, 0.0), 10.0, 0.0, 0.0, FRAC_PI_2).0[0], Step::Move((0.0, -10.0)));
    }

    #[test]
    fn a_smooth_line_goes_through_every_point() {
        let points = [(0.0, 0.0), (10.0, 20.0), (20.0, 5.0), (30.0, 5.0)];
        let ends = |path: &Path| -> Vec<Point> {
            path.0
                .iter()
                .map(|step| match step {
                    Step::Move(to) | Step::Line(to) | Step::Curve(_, _, to) => *to,
                    Step::Close => unreachable!(),
                })
                .collect()
        };
        assert_eq!(ends(&through(&points, true)), points);
        assert_eq!(ends(&through(&points, false)), points);
        assert!(through(&[], true).0.is_empty());
        assert_eq!(straight(&through(&points, true), 8).len(), 24);
    }

    #[test]
    fn a_band_is_closed_and_as_large_as_what_is_between_the_lines() {
        let band = between(&[(0.0, 0.0), (10.0, 0.0)], &[(0.0, 5.0), (10.0, 5.0)], ((0.0, 0.0), (10.0, 10.0)));
        assert!((area(&band) - 50.0).abs() < 1e-9);
        assert_eq!(band.0.last(), Some(&Step::Close));
    }
}
