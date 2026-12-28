//! Words bent along a line or pulled into a shape ([`sp_model::Object::words_along`]).
//!
//! The words are laid out as ever, each paragraph on one line, and their letters' outlines are taken
//! from the font. With an odd number of lines to go by, the letters stand on them, each turned as a
//! whole and as large as it is set, or as the line has room for. With an even number, the ink of the words fills the room between
//! each line and the next, from left to right, whatever size it is set at.

use std::sync::Arc;

use parley::{Layout, PositionedLayoutItem};
use sp_model::{Align, BoxStyle, Outline, Rgba, Scroll, SlideRect};
use vello::kurbo::{
    Affine, BezPath, CubicBez, Join, Line, ParamCurve as _, PathEl, PathSeg, Point, QuadBez, Rect, Shape as _, Stroke,
    Vec2,
};
use vello::low_level::vello_encoding::{PathSegmentType, PathTag, Resolver};
use vello::peniko::{Brush, Fill, FontData};
use vello::{Glyph, Scene};

use super::{Ink, Wording, color, gradients, own_path, shadow_offset, shadow_strokes, word_looks};
use crate::Fonts;

/// The most letters bent: a longer text is drawn straight, whole.
const MOST_LETTERS: usize = 400;
/// The most lines to go by, and the most steps of one.
const MOST_GUIDES: usize = 6;
const MOST_STEPS: usize = 64;
/// The most steps the bent letters of a box may come to.
const MOST_PIECES: usize = 200_000;
/// How finely a letter's outline is cut before it is pulled: into pieces no wider than this share of
/// the words.
const FINEST: f64 = 1.0 / 64.0;

/// The lines an object's words are to be bent by: none where they are too many, or move. (Words with a
/// letter that has no outline, a picture of a face, are straight all the same.)
pub(crate) fn wanted<'a>(along: Option<&'a Outline>, text: &str, style: &BoxStyle) -> Option<&'a Outline> {
    along.filter(|along| {
        let paths = along.paths();
        style.scroll == Scroll::None
            && !text.trim().is_empty()
            && text.chars().nth(MOST_LETTERS).is_none()
            && paths.len() <= MOST_GUIDES
            && paths.iter().all(|path| path.steps.len() <= MOST_STEPS)
    })
}

/// Words bent: each run of one colour, where it stands in a box whose corner is at 0, 0.
#[derive(Debug, PartialEq)]
pub(crate) struct Bent {
    runs: Vec<Run>,
    /// What all the letters reach, for a gradient across them.
    bounds: Rect,
    /// How many times as large they could be set before the longest is too long for its line.
    pub(super) largest: f64,
}

#[derive(Debug, PartialEq)]
struct Run {
    /// Which line of the words it is on.
    line: usize,
    /// Its own colour, or the box's.
    ink: Option<Rgba>,
    letters: BezPath,
    /// Its underline and the line through it.
    bars: BezPath,
    /// The colour behind it (and, on the first run of a line, behind the rest of the line).
    behind: Vec<(Rgba, BezPath)>,
}

/// A box's words bent, as they were before or worked out now. `None` where they are drawn straight.
pub(crate) fn bent(
    fonts: &mut Fonts,
    words: Wording,
    style: &BoxStyle,
    (w, h): (f32, f32),
    along: &Outline,
) -> Option<Arc<Bent>> {
    if let Some(found) = fonts.bent_before(words, style, (w, h), along) {
        return found;
    }
    let made = bend(fonts, words, style, (w, h), along).map(Arc::new);
    fonts.remember_bent(words, style, (w, h), along, made.clone());
    made
}

/// A line to go by, straight from point to point, with how far along it each point lies.
struct Guide {
    points: Vec<(f64, Point)>,
}

impl Guide {
    fn new(points: impl IntoIterator<Item = Point>) -> Option<Guide> {
        let mut kept: Vec<(f64, Point)> = Vec::new();
        for point in points {
            match kept.last() {
                Some(&(at, last)) => {
                    let further = at + last.distance(point);
                    if further > at {
                        kept.push((further, point));
                    }
                }
                None => kept.push((0.0, point)),
            }
        }
        (kept.len() > 1 && kept.iter().all(|(at, _)| at.is_finite())).then_some(Guide { points: kept })
    }

    /// The first run of a path as a line to go by.
    fn of(path: &BezPath) -> Option<Guide> {
        let size = path.control_box();
        let tolerance = (size.width().max(size.height()) / 10_000.0).max(0.05);
        let (mut points, mut over) = (Vec::new(), false);
        vello::kurbo::flatten(path, tolerance, |step| match step {
            PathEl::MoveTo(to) if points.is_empty() => points.push(to),
            PathEl::LineTo(to) if !over => points.push(to),
            PathEl::ClosePath if !over => points.extend(points.first().copied()),
            _ => over = true,
        });
        Guide::new(points)
    }

    fn length(&self) -> f64 {
        self.points.last().map_or(0.0, |(at, _)| *at)
    }

    /// The point this far along, and which way the line runs there. Before its start and past its end
    /// it goes on straight.
    fn at(&self, along: f64) -> (Point, Vec2) {
        let next = self.points.partition_point(|(at, _)| *at <= along).clamp(1, self.points.len() - 1);
        let ((from, a), (to, b)) = (self.points[next - 1], self.points[next]);
        (a.lerp(b, (along - from) / (to - from)), (b - a) / (to - from))
    }

    /// Whether it turns more to the left than to the right: words on it stand with their heads together.
    fn turns_left(&self) -> bool {
        let ways = self.points.windows(2).map(|two| two[1].1 - two[0].1).collect::<Vec<_>>();
        ways.windows(2).map(|two| two[0].cross(two[1]).atan2(two[0].dot(two[1]))).sum::<f64>() < -0.01
    }

    /// The line beside this one, `away` below it as its words stand.
    fn beside(&self, away: f64) -> Option<Guide> {
        let (points, last) = (&self.points, self.points.len() - 1);
        let way = |n: usize| (points[n + 1].1 - points[n].1).normalize();
        // One that goes all the way round has no ends.
        let round = points[0].1.distance(points[last].1) < 0.01;
        Guide::new((0..=last).map(|n| {
            let before = match n {
                0 if round => way(last - 1),
                0 => way(0),
                _ => way(n - 1),
            };
            let after = match n {
                n if n < last => way(n),
                _ if round => way(0),
                _ => before,
            };
            let way = before + after;
            let way = if way.hypot() < 1e-6 { before } else { way.normalize() };
            points[n].1 + Vec2::new(-way.y, way.x) * away
        }))
    }
}

/// Where the points of one line of words go.
enum Pull {
    /// Onto a line: the baseline's place in the layout, how far along the line the layout's own left
    /// edge comes, and how much smaller the words are made to end with it.
    On { guide: Guide, baseline: f64, start: f64, share: f64 },
    /// Into the room between two lines: the ink of all the words there, and how far right this line's is
    /// moved to be aligned.
    Between { guides: Arc<(Guide, Guide)>, ink: Rect, aside: f64 },
}

impl Pull {
    fn place(&self, at: Point) -> Point {
        match self {
            Pull::On { guide, baseline, start, share } => {
                let (point, way) = guide.at(start + at.x * share);
                point + Vec2::new(-way.y, way.x) * (at.y - baseline) * *share
            }
            Pull::Between { guides, ink, aside } => {
                let across = (at.x + aside - ink.x0) / ink.width();
                let down = (at.y - ink.y0) / ink.height();
                let (upper, _) = guides.0.at(across * guides.0.length());
                let (lower, _) = guides.1.at(across * guides.1.length());
                upper.lerp(lower, down)
            }
        }
    }

    /// A letter's outline, pulled into place.
    fn letter(&self, letter: &Letter, into: &mut BezPath) {
        match self {
            // As it is, turned about its own middle.
            Pull::On { guide, baseline, start, share } => {
                let (point, way) = guide.at(start + letter.middle * share);
                let turned = Affine::new([way.x, way.y, -way.y, way.x, point.x, point.y])
                    * Affine::scale(*share)
                    * Affine::translate((-letter.middle, -baseline));
                into.extend((turned * &letter.outline).iter());
            }
            Pull::Between { .. } => self.pull(&letter.outline, into),
        }
    }

    /// An outline pulled, piece by piece. (Straight up and down a pull is even: only how wide a piece is
    /// counts.)
    fn pull(&self, outline: &BezPath, into: &mut BezPath) {
        let finest = FINEST
            * match self {
                Pull::On { guide, share, .. } => guide.length() / share,
                Pull::Between { ink, .. } => ink.width(),
            };
        let (mut first, mut last) = (Point::ZERO, Point::ZERO);
        let go = |into: &mut BezPath, segment: PathSeg| {
            let whole = segment.to_cubic();
            let xs = [whole.p0.x, whole.p1.x, whole.p2.x, whole.p3.x];
            let wide = xs.iter().copied().fold(f64::MIN, f64::max) - xs.iter().copied().fold(f64::MAX, f64::min);
            let pieces = (wide / finest).ceil().clamp(1.0, 256.0);
            for n in 0..pieces as usize {
                let piece = whole.subsegment(n as f64 / pieces..(n + 1) as f64 / pieces);
                if matches!(segment, PathSeg::Line(_)) {
                    into.line_to(self.place(piece.p3));
                } else {
                    into.curve_to(self.place(piece.p1), self.place(piece.p2), self.place(piece.p3));
                }
            }
        };
        for step in outline.elements() {
            match *step {
                PathEl::MoveTo(to) => {
                    into.move_to(self.place(to));
                    (first, last) = (to, to);
                }
                PathEl::LineTo(to) => {
                    go(into, PathSeg::Line(Line::new(last, to)));
                    last = to;
                }
                PathEl::QuadTo(by, to) => {
                    go(into, PathSeg::Quad(QuadBez::new(last, by, to)));
                    last = to;
                }
                PathEl::CurveTo(by, then, to) => {
                    go(into, PathSeg::Cubic(CubicBez::new(last, by, then, to)));
                    last = to;
                }
                PathEl::ClosePath => {
                    if last != first {
                        go(into, PathSeg::Line(Line::new(last, first)));
                    }
                    into.close_path();
                    last = first;
                }
            }
        }
    }
}

/// One line of the words as they are laid out.
struct Row {
    baseline: f64,
    left: f64,
    right: f64,
    /// What its letters reach, if there are any.
    ink: Option<Rect>,
    align: Align,
    runs: Vec<SetRun>,
    behind: Vec<(Rgba, Rect)>,
}

struct SetRun {
    ink: Option<Rgba>,
    letters: Vec<Letter>,
    bars: Vec<Rect>,
}

struct Letter {
    outline: BezPath,
    /// The middle of its room on the line, about which it is turned.
    middle: f64,
}

/// Works out the bent words.
fn bend(fonts: &mut Fonts, words: Wording, style: &BoxStyle, (w, h): (f32, f32), along: &Outline) -> Option<Bent> {
    let room = Rect::new(0.0, 0.0, f64::from(w), f64::from(h));
    let guides = along.paths().iter().map(|path| Guide::of(&own_path(&path.steps, room)));
    let guides: Vec<Guide> = guides.collect::<Option<_>>()?;
    let own = sp_model::paragraphs::drawn(words.2, words.0, style);
    let look = sp_model::paragraphs::look_of_words(own, style);
    // Each paragraph on one line, however long.
    let drawn = look.drawn(words.0, words.1, false);
    let layout = super::lay_out_within(fonts, &drawn.text, &drawn.spans, style, style.size, None);
    let rows = rows(&layout, |line| own.get(line).and_then(|own| own.align).unwrap_or(style.align))?;
    let (pulls, largest) = pulls(guides, &rows)?;
    let (mut runs, mut bounds, mut pieces) = (Vec::new(), None::<Rect>, 0);
    for (line, (row, pull)) in rows.iter().zip(pulls).enumerate() {
        let Some(pull) = pull else { continue };
        let pulled = |rect: &Rect| {
            let mut path = BezPath::new();
            pull.pull(&rect.to_path(0.1), &mut path);
            path
        };
        let mut behind: Vec<_> = row.behind.iter().map(|(colour, rect)| (*colour, pulled(rect))).collect();
        for run in &row.runs {
            let mut letters = BezPath::new();
            for letter in &run.letters {
                pull.letter(letter, &mut letters);
                if pieces + letters.elements().len() > MOST_PIECES {
                    return None;
                }
            }
            pieces += letters.elements().len();
            if !letters.is_empty() {
                let reach = letters.bounding_box();
                bounds = Some(bounds.map_or(reach, |bounds| bounds.union(reach)));
            }
            let bars = run.bars.iter().flat_map(&pulled).collect();
            runs.push(Run { line, ink: run.ink, letters, bars, behind: std::mem::take(&mut behind) });
        }
    }
    let bounds = bounds.filter(|bounds| bounds.is_finite())?;
    Some(Bent { runs, bounds, largest })
}

/// The lines of a layout with their letters' outlines. `None` if a letter has no outline to bend.
fn rows(layout: &Layout<Ink>, align: impl Fn(usize) -> Align) -> Option<Vec<Row>> {
    let mut resolver = Resolver::new();
    let mut rows = Vec::new();
    for (n, line) in layout.lines().enumerate() {
        let metrics = line.metrics();
        let left = f64::from(metrics.inline_min_coord + metrics.offset);
        let right = left + f64::from(metrics.advance - metrics.hanging_advance);
        let mut row = Row {
            baseline: f64::from(metrics.baseline),
            left,
            right,
            ink: None,
            align: align(n),
            runs: Vec::new(),
            behind: word_looks::highlights(&line),
        };
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else { continue };
            let coords: Vec<i16> = run.run().normalized_coords().iter().map(|c| c.to_bits()).collect();
            let set: Vec<_> = run.positioned_glyphs().collect();
            let glyphs: Vec<Glyph> = set.iter().map(|g| Glyph { id: g.id, x: g.x, y: g.y }).collect();
            let outlines = outlines(&mut resolver, run.run().font(), run.run().font_size(), &coords, &glyphs)?;
            // An accent that takes no room of its own turns with the letter it is on.
            let middle = |n: usize| {
                let with_room = |at: &usize| set[*at].advance.abs() > 0.01;
                let of = (0..=n).rev().find(with_room).or_else(|| (n..set.len()).find(with_room)).unwrap_or(n);
                f64::from(set[of].x) + f64::from(set[of].advance) / 2.0
            };
            let letters = outlines.into_iter().enumerate().filter(|(_, outline)| !outline.is_empty());
            let letters: Vec<_> = letters.map(|(n, outline)| Letter { outline, middle: middle(n) }).collect();
            for letter in &letters {
                let reach = letter.outline.bounding_box();
                row.ink = Some(row.ink.map_or(reach, |ink| ink.union(reach)));
            }
            let font = run.run().font_metrics();
            let (from, baseline) = (f64::from(run.offset()), f64::from(run.baseline()));
            let to = (from + f64::from(run.advance())).min(right.max(from));
            let bars = [
                (run.style().underline.is_some(), font.underline_offset, font.underline_size),
                (run.style().strikethrough.is_some(), font.strikethrough_offset, font.strikethrough_size),
            ];
            let bars = bars.into_iter().filter(|(wanted, ..)| *wanted).map(|(_, offset, thick)| {
                let y = baseline - f64::from(offset);
                Rect::new(from, y, to, y + f64::from(thick.max(1.0)))
            });
            row.runs.push(SetRun { ink: run.style().brush.fill, letters, bars: bars.collect() });
        }
        rows.push(row);
    }
    Some(rows)
}

/// How much of the room a line leaves lies before it.
fn before(align: Align, spare: f64) -> f64 {
    match align {
        Align::Left | Align::Justify => 0.0,
        Align::Center => spare / 2.0,
        Align::Right => spare,
    }
}

/// How each line of the words is pulled: none for one with no ink. They are shared out among the
/// lines (or the rooms) to go by, as many to each, the last ones getting what is left. Then how many
/// times as large they could be.
fn pulls(guides: Vec<Guide>, rows: &[Row]) -> Option<(Vec<Option<Pull>>, f64)> {
    let along = guides.len() % 2 == 1;
    let places = if along { guides.len() } else { guides.len() / 2 };
    let each = rows.len().div_ceil(places.max(1)).max(1);
    let mut pulls = Vec::with_capacity(rows.len());
    // Words too long for their line are all made as much smaller.
    let shares = rows.chunks(each).zip(&guides).flat_map(|(rows, guide)| {
        rows.iter().filter(|row| row.ink.is_some()).map(|row| guide.length() / (row.right - row.left).max(1.0))
    });
    let largest = if along { shares.fold(f64::MAX, f64::min) } else { 1.0 };
    let share = largest.min(1.0);
    // The widest line fills its room from side to side, and the others stand as they are aligned.
    let wide = rows.iter().filter_map(|row| Some(row.ink?.width())).fold(0.0, f64::max);
    let mut guides = guides.into_iter();
    for rows in rows.chunks(each) {
        let guide = guides.next()?;
        if along {
            // The line innermost in the bend stands on it, and the others round that one.
            let on_it = if guide.turns_left() { rows.first()? } else { rows.last()? };
            for row in rows {
                let guide = guide.beside((row.baseline - on_it.baseline) * share)?;
                let start = before(row.align, guide.length() - (row.right - row.left) * share) - row.left * share;
                pulls.push(row.ink.map(|_| Pull::On { guide, baseline: row.baseline, start, share }));
            }
            continue;
        }
        let guides = Arc::new((guide, guides.next()?));
        let inks = rows.iter().filter_map(|row| row.ink);
        let Some(all) = inks.reduce(|all, ink| all.union(ink)) else {
            pulls.extend(rows.iter().map(|_| None));
            continue;
        };
        if wide < 0.01 || all.height() < 0.01 {
            return None;
        }
        let ink = Rect::new(0.0, all.y0, wide, all.y1);
        pulls.extend(rows.iter().map(|row| {
            row.ink.map(|own| {
                let aside = before(row.align, wide - own.width()) - own.x0;
                Pull::Between { guides: guides.clone(), ink, aside }
            })
        }));
    }
    Some((pulls, largest))
}

/// The outlines of a run's letters where they stand in the layout, one for each (empty for a space).
/// They are read as the renderer would be handed them. `None` if any of them isn't an outline.
fn outlines(
    resolver: &mut Resolver,
    font: &FontData,
    size: f32,
    coords: &[i16],
    glyphs: &[Glyph],
) -> Option<Vec<BezPath>> {
    if glyphs.is_empty() {
        return Some(Vec::new());
    }
    let mut scene = Scene::new();
    scene.draw_glyphs(font).font_size(size).normalized_coords(coords).draw(Fill::NonZero, glyphs.iter().copied());
    let encoding = scene.encoding();
    // A coloured letter is drawn as a picture or as several shapes.
    if encoding.draw_tags.len() != 1 || encoding.resources.glyph_runs.len() != 1 {
        return None;
    }
    let mut packed = Vec::new();
    let (layout, ..) = resolver.resolve(encoding, &mut packed);
    let numbers = layout.path_data(&packed).as_chunks::<4>().0.iter();
    let mut numbers = numbers.map(|bytes| f64::from(f32::from_ne_bytes(*bytes)));
    let mut outlines: Vec<BezPath> = Vec::with_capacity(glyphs.len() + 1);
    let mut under_way = false;
    for tag in layout.path_tags(&packed) {
        match *tag {
            PathTag::PATH => break,
            PathTag::STYLE => {}
            // Each letter starts with its place, and the run ends with one more.
            PathTag::TRANSFORM => outlines.push(BezPath::new()),
            tag if tag.is_path_segment() && tag.is_f32() => {
                let glyph = glyphs.get(outlines.len().checked_sub(1)?)?;
                let outline = outlines.last_mut()?;
                // A font's letters stand up from the baseline, and the slide's y runs down.
                let mut point = || {
                    let (x, y) = (numbers.next()?, numbers.next()?);
                    Some(Point::new(f64::from(glyph.x) + x, f64::from(glyph.y) - y))
                };
                if !under_way {
                    outline.move_to(point()?);
                    under_way = true;
                }
                match tag.path_segment_type() {
                    PathSegmentType::LINE_TO => outline.line_to(point()?),
                    PathSegmentType::QUAD_TO => outline.quad_to(point()?, point()?),
                    PathSegmentType::CUBIC_TO => outline.curve_to(point()?, point()?, point()?),
                    _ => return None,
                }
                if tag.is_subpath_end() {
                    outline.close_path();
                    under_way = false;
                }
            }
            _ => return None,
        }
    }
    let ended = outlines.pop()?.is_empty();
    (ended && !under_way && outlines.len() == glyphs.len()).then_some(outlines)
}

/// Draws bent words as straight ones are: their shadow, their outline, then their fill. `rect` is the
/// box, whose margins don't count; `paragraphs` how much of each shows, if not all.
pub(crate) fn draw(
    scene: &mut Scene,
    to_target: Affine,
    bent: &Bent,
    words: Wording,
    style: &BoxStyle,
    rect: SlideRect,
    paragraphs: Option<&[f32]>,
) {
    let own = sp_model::paragraphs::drawn(words.2, words.0, style);
    let reached = |line| sp_model::paragraphs::is_shown(paragraphs, sp_model::paragraphs::paragraph_of(own, line));
    let runs: Vec<&Run> = bent.runs.iter().filter(|run| reached(run.line)).collect();
    let origin = to_target * Affine::translate((f64::from(rect.x), f64::from(rect.y)));
    for (colour, piece) in runs.iter().flat_map(|run| &run.behind) {
        scene.fill(Fill::NonZero, origin, color(*colour), None, piece);
    }
    let shadow = origin * shadow_offset(style.shadow_look);
    let shadow_ink = color(Rgba { a: 255, ..style.shadow_look.color });
    let layers = shadow_strokes(style);
    for run in &runs {
        // Letters one sees through, with no outline, cast as much less of a shadow.
        let filled = run.ink.or((!style.gradient.on()).then_some(style.fill));
        let own = filled.filter(|_| style.outline_width <= 0.0).map_or(1.0, |ink| f32::from(ink.a) / 255.0);
        for (stroke, alpha) in layers.iter().filter(|_| own > 0.0) {
            let ink = shadow_ink.multiply_alpha(alpha * own);
            if stroke.width > 0.0 {
                scene.stroke(stroke, shadow, ink, None, &run.letters);
            } else {
                scene.fill(Fill::NonZero, shadow, ink, None, &run.letters);
            }
        }
    }
    let outline_width = f64::from(style.outline_width);
    if outline_width > 0.0 {
        let outline = Stroke::new(outline_width * 2.0).with_join(Join::Round);
        for run in &runs {
            scene.stroke(&outline, origin, color(style.outline_color), None, &run.letters);
        }
    }
    let fill: Brush = if style.gradient.on() {
        gradients::brush(&style.gradient, style.fill, bent.bounds)
    } else {
        color(style.fill).into()
    };
    for run in &runs {
        let own: Option<Brush> = run.ink.map(|ink| color(ink).into());
        for path in [&run.letters, &run.bars] {
            scene.fill(Fill::NonZero, origin, own.as_ref().unwrap_or(&fill), None, path);
        }
    }
}

#[cfg(test)]
mod tests;
