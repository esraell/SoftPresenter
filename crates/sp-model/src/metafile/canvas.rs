//! What both kinds of file draw with: the pens, brushes and fonts they make and choose, where their
//! numbers are in the frame, and the steps that come of it.

use std::sync::Arc;

use super::bitmap::Bitmap;
use super::{Across, COPY, Corners, Down, Ends, Fill, Go, High, Line, MOST_DOTS, MOST_SAVED, Step, Why, Words};

const MOST_TOOLS: usize = 4096;
pub(super) const MOST_POINTS: usize = 1_000_000;
const MOST_LETTERS: usize = 20_000;
/// How many frames away something may be.
const FURTHEST: f64 = 1e6;
/// How many frames wide a line may be: its round corners and ends take more room the wider it is.
const WIDEST: f64 = 10.0;
/// The boxes a cut may be made of.
const MOST_BOXES: usize = 4096;

/// The other ways of laying a bitmap that are read, two and two: a mask first (`and`), and what shows of
/// the picture over the hole it made (`xor`); or a white hole (`or`), and the picture into it (`and`).
const AND: u32 = 0x0088_00C6;
const XOR: u32 = 0x0066_0046;
const OR: u32 = 0x00EE_0086;

pub(super) type Point = [f64; 2];

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Pen {
    /// `None` draws no line.
    pub colour: Option<[u8; 3]>,
    /// In the file's numbers; 0 is the thinnest line there is.
    pub width: f64,
    /// Lines and gaps, in widths of the line.
    pub dashes: Vec<f64>,
    pub ends: Ends,
    pub corners: Corners,
    /// Made the older way: dashed only where it is no wider than a dot, with what is behind words in its
    /// gaps too.
    pub plain: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Brush {
    Nothing,
    Colour([u8; 3]),
    /// Hatched, or with a pattern: what is filled with it isn't drawn.
    Pattern,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Font {
    /// Above nothing the height of a line, below it that of the letters.
    pub height: f64,
    /// How wide its letters are made, about; 0 is as the typeface has them.
    pub width: f64,
    /// Tenths of a degree, against the clock.
    pub turned: f64,
    pub weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub charset: u8,
    pub face: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Tool {
    Pen(Pen),
    Brush(Brush),
    Font(Font),
    /// Colours for screens of few, which mean nothing here.
    Palette,
    /// A cut: drawing with one is refused.
    Region,
}

/// Where the file's numbers are in the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    /// Across and down in the frame are `x * across[0] + y * down[0] + from[0]`, and the same with 1.
    pub across: Point,
    pub down: Point,
    pub from: Point,
    /// How much of the frame's width and height one of the file's numbers is.
    pub wide: f64,
    pub high: f64,
    /// How far words are turned with it, in radians, with the clock.
    pub turned: f64,
}

impl Place {
    pub fn of(&self, [x, y]: Point) -> Point {
        [0, 1].map(|side| x * self.across[side] + y * self.down[side] + self.from[side])
    }

    /// Whether across stays across, and down down.
    pub fn straight(&self) -> bool {
        let least = |of: f64, beside: f64| of.abs() <= beside.abs() * 1e-4;
        least(self.across[1], self.across[0]) && least(self.down[0], self.down[1])
    }

    /// A box of the file's numbers in the frame, from its first corner to its last; refused where it
    /// is turned or slanted there.
    pub fn boxed(&self, [x0, y0, x1, y1]: [f64; 4]) -> Result<[f64; 4], Why> {
        if !self.straight() {
            return Err(Why::NotDrawn);
        }
        let ([x0, y0], [x1, y1]) = (self.of([x0, y0]), self.of([x1, y1]));
        Ok([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
    }
}

/// What is set as the file goes on, and saved and put back together.
#[derive(Clone, Debug)]
pub(super) struct Set {
    pub pen: Pen,
    pub brush: Brush,
    pub font: Font,
    pub words: [u8; 3],
    pub behind: [u8; 3],
    /// Words and the gaps of lines have what is behind them filled.
    pub solid: bool,
    pub align: u32,
    /// How lines and fills are mixed with what is there: 13 is not at all.
    pub mixing: u32,
    pub winding: bool,
    /// Pointed corners are cut off that ours leave pointed.
    pub blunt: bool,
    /// Where the pen is, in the file's numbers; not numbers where that can't be told.
    pub at: Point,
    /// What is drawn within: boxes that don't lie on each other; `None` is all.
    pub cut: Option<Arc<Vec<[f64; 4]>>>,
}

impl Default for Set {
    fn default() -> Set {
        Set {
            pen: Pen { colour: Some([0; 3]), ..Pen::default() },
            brush: Brush::Colour([255; 3]),
            // (Until one is chosen it is the screen's own.)
            font: Font { weight: 400, charset: super::letters::OF_NOBODY, ..Font::default() },
            words: [0; 3],
            behind: [255; 3],
            solid: true,
            align: 0,
            mixing: 13,
            winding: false,
            blunt: false,
            at: [0.0; 2],
            cut: None,
        }
    }
}

/// `P` is what the kind of file knows besides of where its numbers are.
pub(super) struct Canvas<P> {
    pub set: Set,
    pub place: P,
    /// How many dots the frame is wide, where the file says it.
    pub dots_wide: Option<f64>,
    saved: Vec<(Set, P)>,
    tools: Vec<Option<Tool>>,
    steps: Vec<Step>,
    points: usize,
    letters: usize,
    dots: usize,
    /// A mask laid down, which the next bitmap has to be the picture for.
    mask: Option<(u32, [f64; 4], Bitmap)>,
}

pub(super) fn colour(word: u32) -> Result<[u8; 3], Why> {
    // (One by its number in a table of colours has none here.)
    let [red, green, blue, how] = word.to_le_bytes();
    if how == 1 { Err(Why::NotDrawn) } else { Ok([red, green, blue]) }
}

impl<P: Clone> Canvas<P> {
    pub fn new(place: P) -> Canvas<P> {
        Canvas {
            set: Set::default(),
            place,
            dots_wide: None,
            saved: Vec::new(),
            tools: Vec::new(),
            steps: Vec::new(),
            points: 0,
            letters: 0,
            dots: 0,
            mask: None,
        }
    }

    /// The steps, at the file's end.
    pub fn done(self) -> Result<Vec<Step>, Why> {
        self.mask.map_or(Ok(self.steps), |(mixing, ..)| Err(Why::Mixing(mixing)))
    }

    pub fn save(&mut self) -> Result<(), Why> {
        if self.saved.len() >= MOST_SAVED {
            return Err(Why::TooMuch);
        }
        self.saved.push((self.set.clone(), self.place.clone()));
        Ok(())
    }

    /// Goes back to a saved state: below nothing so many back, above it the one of that number.
    pub fn restore(&mut self, which: i32) -> Result<(), Why> {
        let all = i64::try_from(self.saved.len()).unwrap_or(i64::MAX);
        let which = if which < 0 { all + i64::from(which) } else { i64::from(which) - 1 };
        let which = usize::try_from(which).ok().filter(|which| *which < self.saved.len()).ok_or(Why::Damaged)?;
        (self.set, self.place) = self.saved[which].clone();
        self.saved.truncate(which);
        Ok(())
    }

    /// Keeps a tool at the first free number, as WMF counts them.
    pub fn keep(&mut self, tool: Tool) -> Result<(), Why> {
        self.keep_at(self.tools.iter().position(Option::is_none).unwrap_or(self.tools.len()), tool)
    }

    /// Keeps a tool at this number.
    pub fn keep_at(&mut self, at: usize, tool: Tool) -> Result<(), Why> {
        if at >= MOST_TOOLS {
            return Err(Why::TooMuch);
        }
        if at >= self.tools.len() {
            self.tools.resize(at + 1, None);
        }
        self.tools[at] = Some(tool);
        Ok(())
    }

    pub fn choose(&mut self, at: usize) -> Result<(), Why> {
        self.take_up(self.tools.get(at).cloned().flatten().ok_or(Why::Damaged)?)
    }

    /// Draws with this tool from here on.
    pub fn take_up(&mut self, tool: Tool) -> Result<(), Why> {
        match tool {
            Tool::Pen(pen) => self.set.pen = pen,
            Tool::Brush(brush) => self.set.brush = brush,
            Tool::Font(font) => self.set.font = font,
            Tool::Palette => {}
            Tool::Region => return Err(Why::NotDrawn),
        }
        Ok(())
    }

    pub fn delete(&mut self, at: usize) {
        if let Some(tool) = self.tools.get_mut(at) {
            *tool = None;
        }
    }

    fn cut_to(&mut self, boxes: Vec<[f64; 4]>) -> Result<(), Why> {
        if boxes.len() > MOST_BOXES {
            return Err(Why::TooMuch);
        }
        self.set.cut = Some(Arc::new(boxes));
        Ok(())
    }

    /// Draws from here on only where it did and within one of these boxes too.
    pub fn cut_within(&mut self, boxes: &[[f64; 4]]) -> Result<(), Why> {
        if boxes.iter().flatten().any(|at| at.is_nan()) {
            return Err(Why::Damaged);
        }
        // (As far out as anything is drawn: a cut may be far larger than the picture.)
        let boxes: Vec<_> = boxes.iter().map(|sides| sides.map(|at| at.clamp(-FURTHEST, FURTHEST))).collect();
        let Some(old) = &self.set.cut else { return self.cut_to(boxes) };
        // (Each with each: counted, so that a file can't ask for that again and again.)
        self.points += old.len().saturating_mul(boxes.len());
        if self.points > MOST_POINTS {
            return Err(Why::TooMuch);
        }
        let both = |a: &[f64; 4], b: &[f64; 4]| {
            let made = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
            (made[0] < made[2] && made[1] < made[3]).then_some(made)
        };
        let made = old.iter().flat_map(|a| boxes.iter().filter_map(move |b| both(a, b))).collect();
        self.cut_to(made)
    }

    /// Whether something drawn now is seen; it is refused where it is mixed with what is there.
    fn seen(&self) -> Result<bool, Why> {
        if let Some((mixing, ..)) = &self.mask {
            return Err(Why::Mixing(*mixing));
        }
        Ok(self.set.cut.as_ref().is_none_or(|boxes| !boxes.is_empty()))
    }

    /// Whether so many places more are still to be had: asked before they are read.
    pub fn room_for(&self, points: usize) -> Result<(), Why> {
        if self.points.saturating_add(points) > MOST_POINTS { Err(Why::TooMuch) } else { Ok(()) }
    }

    pub fn count(&mut self, points: usize) -> Result<(), Why> {
        self.points = self.points.saturating_add(points);
        if self.points > MOST_POINTS { Err(Why::TooMuch) } else { Ok(()) }
    }

    /// Draws a path of the frame, filled, with its line, or both, with what is chosen.
    pub fn form(&mut self, path: Vec<Go>, filled: bool, lined: bool, wide: f64) -> Result<(), Why> {
        self.count(path.len())?;
        let brush = if filled { self.set.brush } else { Brush::Nothing };
        let fill = match brush {
            Brush::Nothing => None,
            Brush::Colour(colour) => Some(Fill { colour, winding: self.set.winding }),
            Brush::Pattern => return Err(Why::NotDrawn),
        };
        let pen = &self.set.pen;
        let width = pen.width * wide;
        let within_a_dot = self.dots_wide.map_or(pen.width <= 1.0, |dots| width * dots <= 1.5);
        let dashes = if pen.plain && !within_a_dot { Vec::new() } else { pen.dashes.clone() };
        // (Only a wide pen made the newer way has ends at each of its dashes.)
        let ends = if dashes.is_empty() || !pen.plain && pen.width > 0.0 { pen.ends } else { Ends::Flat };
        let line = pen.colour.filter(|_| lined);
        let line = line.map(|colour| Line { colour, width, dashes, ends, corners: pen.corners });
        let gaps = line.as_ref().filter(|line| pen.plain && self.set.solid && !line.dashes.is_empty());
        let gaps = gaps.map(|line| Line { colour: self.set.behind, dashes: Vec::new(), ..line.clone() });
        // (11 leaves everything as it is.)
        if path.is_empty() || (fill.is_none() && line.is_none()) || self.set.mixing == 11 || !self.seen()? {
            return Ok(());
        }
        if self.set.mixing != 13 {
            return Err(Why::Mixing(self.set.mixing));
        }
        if !path.iter().flat_map(Go::points).flatten().all(|at| at.is_finite() && at.abs() <= FURTHEST) {
            return Err(Why::Damaged);
        }
        // (Two places have no corner between them.)
        if self.set.blunt && path.len() > 2 && line.as_ref().is_some_and(|line| line.corners == Corners::Pointed) {
            return Err(Why::NotDrawn);
        }
        if line.as_ref().is_some_and(|line| line.width.is_nan() || line.width > WIDEST) {
            return Err(Why::Damaged);
        }
        let mut fill = fill;
        if gaps.is_some() {
            self.count(path.len())?;
            self.steps.push(Step::Form {
                path: path.clone(),
                fill: fill.take(),
                line: gaps,
                cut: self.set.cut.clone(),
            });
        }
        self.steps.push(Step::Form { path, fill, line, cut: self.set.cut.clone() });
        Ok(())
    }

    /// Fills a path as PatBlt mixes it: with the brush, in black, or in white.
    pub fn fill_with(&mut self, path: Vec<Go>, mixing: u32) -> Result<(), Why> {
        let colour = match mixing {
            0x00F0_0021 => match self.set.brush {
                Brush::Colour(colour) => colour,
                Brush::Nothing => return Ok(()),
                Brush::Pattern => return Err(Why::NotDrawn),
            },
            0x0000_0042 => [0; 3],
            0x00FF_0062 => [255; 3],
            mixing => return Err(Why::Mixing(mixing)),
        };
        self.fill(path, colour)
    }

    /// Fills a path with one colour.
    fn fill(&mut self, path: Vec<Go>, colour: [u8; 3]) -> Result<(), Why> {
        self.count(path.len())?;
        if !path.iter().flat_map(Go::points).flatten().all(|at| at.is_finite() && at.abs() <= FURTHEST) {
            return Err(Why::Damaged);
        }
        if self.seen()? {
            let fill = Some(Fill { colour, winding: false });
            self.steps.push(Step::Form { path, fill, line: None, cut: self.set.cut.clone() });
        }
        Ok(())
    }

    /// Writes words at `at` in the file's numbers, or where the pen is, which then goes on.
    pub fn say(&mut self, words: String, steps: Option<Vec<f64>>, at: Point, place: &Place) -> Result<(), Why> {
        if words.is_empty() {
            return Ok(());
        }
        // (256: from the right.)
        if self.set.align & 256 != 0 {
            return Err(Why::Letters);
        }
        let from_the_pen = self.set.align & 1 != 0;
        let at = if from_the_pen { self.set.at } else { at };
        if at[0].is_nan() {
            return Err(Why::Letters);
        }
        // (How far words go in a typeface isn't known here, only that of those that say it, and turned ones
        // take the pen along the way they run. Where it is then isn't known: whatever goes on from there is
        // refused, until it is put somewhere.)
        let far = steps.as_ref().map(|steps| steps.iter().sum::<f64>());
        let far = far.filter(|_| self.set.align & 6 == 0 && self.set.font.turned == 0.0);
        self.write(place.of(at), words, steps, place)?;
        if from_the_pen {
            self.set.at[0] += far.unwrap_or(f64::NAN);
        }
        Ok(())
    }

    /// The same with a box of the frame, if there is one: filled first (`solid`), and the words cut to
    /// it (`cut`).
    pub fn say_within(
        &mut self,
        words: String,
        steps: Option<Vec<f64>>,
        at: Point,
        place: &Place,
        within: Option<[f64; 4]>,
        [solid, cut]: [bool; 2],
    ) -> Result<(), Why> {
        let Some(within) = within else { return self.say(words, steps, at, place) };
        if solid {
            self.fill(through(corners(within), true), self.set.behind)?;
        }
        let before = (self.set.cut.clone(), self.set.solid);
        if cut {
            self.cut_within(&[within])?;
        }
        self.set.solid &= !solid;
        let made = self.say(words, steps, at, place);
        (self.set.cut, self.set.solid) = before;
        made
    }

    /// Writes words from a place of the frame. `steps` is how far each letter goes on, in the file's
    /// numbers.
    pub fn write(&mut self, at: Point, words: String, steps: Option<Vec<f64>>, place: &Place) -> Result<(), Why> {
        let count = words.chars().count();
        self.letters = self.letters.saturating_add(count);
        if self.letters > MOST_LETTERS {
            return Err(Why::TooMuch);
        }
        let font = &self.set.font;
        // (Of blanks only what is behind them and the lines on them show, as large as the typeface has them.)
        let blank = words.trim().is_empty();
        if blank && !(self.set.solid || font.underline || font.strike) || !self.seen()? {
            return Ok(());
        }
        if blank && super::letters::wide(&[u16::from(b'a')], font.charset, &font.face).is_none() {
            return Err(Why::Letters);
        }
        // (How far letters of another width go only their steps say, and ours aren't made wider. Those of most
        // typefaces are a little less than half as wide as high.)
        let made_wide = font.width.abs() > font.height.abs() * 0.5;
        if font.width != 0.0 && (steps.is_none() || made_wide) {
            return Err(Why::Letters);
        }
        // (Letters that join, or run the other way, aren't placed one by one.)
        let joined = |c: char| matches!(u32::from(c), 0x0300..=0x036F | 0x0590..=0x109F | 0x1780..=0x17FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFE);
        if words.chars().any(joined) {
            return Err(Why::Letters);
        }
        let high = if font.height == 0.0 { 16.0 } else { font.height };
        let high = if high < 0.0 { High::Letters(-high * place.high) } else { High::Line(high * place.high) };
        let across = match self.set.align & 6 {
            2 => Across::Right,
            6 => Across::Middle,
            _ => Across::Left,
        };
        let down = match self.set.align & 24 {
            8 => Down::Bottom,
            24 => Down::Baseline,
            _ => Down::Top,
        };
        let steps = steps.map(|steps| steps.iter().map(|step| step * place.wide).collect::<Vec<_>>());
        if !at.iter().chain(steps.iter().flatten()).all(|at| at.is_finite() && at.abs() <= FURTHEST) {
            return Err(Why::Damaged);
        }
        self.steps.push(Step::Words(Words {
            at,
            words,
            steps,
            high,
            across,
            down,
            turned: place.turned - (font.turned / 10.0).to_radians(),
            face: font.face.clone(),
            weight: if font.weight == 0 { 400 } else { font.weight.clamp(100, 900) },
            italic: font.italic,
            underline: font.underline,
            strike: font.strike,
            colour: self.set.words,
            behind: self.set.solid.then_some(self.set.behind),
            cut: self.set.cut.clone(),
        }));
        Ok(())
    }

    /// Counts the dots of a bitmap before it is unpacked.
    pub fn count_dots(&mut self, dots: usize) -> Result<(), Why> {
        self.dots = self.dots.saturating_add(dots);
        if self.dots > MOST_DOTS { Err(Why::TooMuch) } else { Ok(()) }
    }

    /// Lays a bitmap over a box. `corners` are where its first and last corner come to be in the frame:
    /// one that runs the other way is mirrored.
    pub fn lay(&mut self, corners: [f64; 4], mut bitmap: Bitmap, mixing: u32) -> Result<(), Why> {
        let [x0, y0, x1, y1] = corners;
        if !corners.iter().all(|at| at.abs() <= 1e6) || x0 == x1 || y0 == y1 {
            return Err(Why::Damaged);
        }
        bitmap.mirror(x1 < x0, y1 < y0);
        let at = [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)];
        match (mixing, self.mask.take()) {
            (COPY, None) => {}
            (AND | OR, None) => {
                self.mask = Some((mixing, at, bitmap));
                return Ok(());
            }
            (XOR, Some((AND, over, mask))) if over == at => {
                bitmap = bitmap.through(&mask, 0).ok_or(Why::Mixing(XOR))?;
            }
            (AND, Some((OR, over, mask))) if over == at => {
                bitmap = bitmap.through(&mask, 255).ok_or(Why::Mixing(AND))?;
            }
            _ => return Err(Why::Mixing(mixing)),
        }
        if self.seen()? {
            self.steps.push(Step::Bitmap { at, bitmap, cut: self.set.cut.clone() });
        }
        Ok(())
    }
}

/// A box's corners in turn.
pub(super) fn corners([x0, y0, x1, y1]: [f64; 4]) -> [Point; 4] {
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// The path through these places.
pub(super) fn through(points: impl IntoIterator<Item = Point>, closed: bool) -> Vec<Go> {
    let mut path: Vec<Go> =
        points.into_iter().enumerate().map(|(at, to)| if at == 0 { Go::To(to) } else { Go::Line(to) }).collect();
    if closed && !path.is_empty() {
        path.push(Go::Close);
    }
    path
}

/// Which part of an ellipse is drawn, and how it is closed.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Part {
    Whole,
    Arc,
    Pie,
    Chord,
}

/// An ellipse in a box of the file's numbers, or the part from where `from` lies to where `to` does,
/// seen from its middle, against the clock on the screen (`clockwise`: with it).
pub(super) fn round(
    place: &Place,
    [x0, y0, x1, y1]: [f64; 4],
    part: Part,
    ends: Option<[Point; 2]>,
    clockwise: bool,
) -> Vec<Go> {
    use std::f64::consts::TAU;
    let middle = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
    let half = [(x1 - x0).abs() / 2.0, (y1 - y0).abs() / 2.0];
    // Its two half sides as they are in the frame; angles go from the first to the second.
    let at = |angle: f64| place.of([middle[0] + half[0] * angle.cos(), middle[1] + half[1] * angle.sin()]);
    // (On a screen down is more: the second side comes after the first with the clock, unless one of
    // them runs the other way.)
    let with_clock = place.across[0] * place.down[1] - place.across[1] * place.down[0] >= 0.0;
    let angle = |to: Point| ((to[1] - middle[1]) / half[1]).atan2((to[0] - middle[0]) / half[0]);
    let (start, sweep) = match ends {
        Some([from, to]) if part != Part::Whole && half.iter().all(|half| *half > 0.0) => {
            let (from, to) = (angle(from), angle(to));
            let more = if with_clock == clockwise { 1.0 } else { -1.0 };
            let sweep = ((to - from) * more).rem_euclid(TAU);
            (from, more * if sweep == 0.0 { TAU } else { sweep })
        }
        _ => (0.0, TAU),
    };
    let pieces = (sweep.abs() / (TAU / 4.0)).ceil().max(1.0) as usize;
    let step = sweep / pieces as f64;
    let reach = 4.0 / 3.0 * (step / 4.0).tan();
    let mut path = vec![Go::To(at(start))];
    for piece in 0..pieces {
        let (from, to) = (start + step * piece as f64, start + step * (piece + 1) as f64);
        let off = |angle: f64, by: f64| {
            let (sin, cos) = angle.sin_cos();
            place.of([middle[0] + half[0] * (cos - by * sin), middle[1] + half[1] * (sin + by * cos)])
        };
        path.push(Go::Curve([off(from, reach), off(to, -reach), at(to)]));
    }
    if part == Part::Pie {
        path.push(Go::Line(place.of(middle)));
    }
    if part != Part::Arc {
        path.push(Go::Close);
    }
    path
}

/// A box with round corners `across` and `down` large.
pub(super) fn rounded(place: &Place, [x0, y0, x1, y1]: [f64; 4], [across, down]: Point) -> Vec<Go> {
    let (x0, x1, y0, y1) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
    let (rx, ry) = ((across.abs() / 2.0).min((x1 - x0) / 2.0), (down.abs() / 2.0).min((y1 - y0) / 2.0));
    let k = 0.552_284_75;
    let p = |x: f64, y: f64| place.of([x, y]);
    let corner = |a: Point, b: Point, c: Point| Go::Curve([p(a[0], a[1]), p(b[0], b[1]), p(c[0], c[1])]);
    let (kx, ky) = (rx * (1.0 - k), ry * (1.0 - k));
    vec![
        Go::To(p(x0 + rx, y0)),
        Go::Line(p(x1 - rx, y0)),
        corner([x1 - kx, y0], [x1, y0 + ky], [x1, y0 + ry]),
        Go::Line(p(x1, y1 - ry)),
        corner([x1, y1 - ky], [x1 - kx, y1], [x1 - rx, y1]),
        Go::Line(p(x0 + rx, y1)),
        corner([x0 + kx, y1], [x0, y1 - ky], [x0, y1 - ry]),
        Go::Line(p(x0, y0 + ry)),
        corner([x0, y0 + ky], [x0 + kx, y0], [x0 + rx, y0]),
        Go::Close,
    ]
}

/// The ends of a pen's lines, by its kind.
pub(super) fn ends_of(style: u32) -> Ends {
    match style & 0xF00 {
        0 => Ends::Round,
        0x100 => Ends::Square,
        _ => Ends::Flat,
    }
}

pub(super) fn corners_of(style: u32) -> Corners {
    match style & 0xF000 {
        0 => Corners::Round,
        0x1000 => Corners::Cut,
        _ => Corners::Pointed,
    }
}

/// The lines and gaps of a pen's kind, in widths.
pub(super) fn dashes_of(style: u32) -> Option<Vec<f64>> {
    Some(match style {
        0 | 6 => Vec::new(),
        1 => vec![3.0, 1.0],
        2 => vec![1.0, 1.0],
        3 => vec![3.0, 1.0, 1.0, 1.0],
        4 => vec![3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        _ => return None,
    })
}
