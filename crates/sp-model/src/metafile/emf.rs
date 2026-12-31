//! EMF, the newer of the two: records of 32-bit numbers. Its head says the frame, in hundredths of a
//! millimetre, and how large the dots were of the screen it was made on.

use super::bitmap::Head;
use super::canvas::{
    Brush, Canvas, Font, Part, Pen, Place, Point, Tool, colour, corners, corners_of, dashes_of, ends_of, round,
    rounded, through,
};
use super::{Cut, Go, MOST_RECORDS, Read, Why, i32_at, letters, u16_at, u32_at};

/// " EMF"
pub(super) const SIGNATURE: u32 = 0x464D_4520;
/// "EMF+": in a remark, a second drawing of the newer kind.
const PLUS: u32 = 0x2B46_4D45;
/// "GDIC": in a remark, other forms of the picture.
const GDIC: u32 = 0x4349_4447;

/// How the numbers of the drawing come to be dots of its screen, and dots its frame.
#[derive(Clone)]
struct Map {
    /// Where the frame starts, and how far it goes, in dots.
    frame: [Point; 2],
    /// SetMapMode: 1 is a dot for each number, 7 and 8 go from the window to the viewport, 7 with
    /// both sides alike.
    mode: u32,
    window: [Point; 2],
    view: [Point; 2],
    /// What the numbers go through before: across and down are `x * [0] + y * [2] + [4]`, and the same
    /// with 1, 3 and 5.
    world: [f64; 6],
    /// What SetMetaRgn keeps: a new cut is made within it.
    kept: Cut,
    /// SetArcDirection.
    clockwise: bool,
}

const AS_IT_IS: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

impl Map {
    /// How many dots one is, across and down, after the world's.
    fn by(&self) -> Point {
        if self.mode == 1 {
            return [1.0; 2];
        }
        let by = [0, 1].map(|side| self.view[1][side] / self.window[1][side]);
        if self.mode == 8 {
            return by;
        }
        let least = by[0].abs().min(by[1].abs());
        by.map(|by| least.copysign(by))
    }

    fn place(&self) -> Result<Place, Why> {
        let (by, world, [corner, size]) = (self.by(), self.world, self.frame);
        let dots = |from: usize| [world[from] * by[0], world[from + 1] * by[1]];
        let (across, down) = (dots(0), dots(2));
        let from: Point = std::array::from_fn(|side| {
            (world[4 + side] - self.window[0][side]) * by[side] + self.view[0][side] - corner[side]
        });
        let part = |of: Point| [of[0] / size[0], of[1] / size[1]];
        let made = Place {
            across: part(across),
            down: part(down),
            from: part(from),
            wide: across[0].hypot(across[1]) / size[0],
            high: down[0].hypot(down[1]) / size[1],
            // (Words stand upright however the window runs; only the world turns them.)
            turned: (world[1] * by[1].abs()).atan2(world[0] * by[0].abs()),
        };
        let all = [made.across, made.down, made.from].concat();
        all.iter().all(|side| side.is_finite()).then_some(made).ok_or(Why::Damaged)
    }

    /// Whether words come out as they are written: neither mirrored nor slanted. `with_all` is for words
    /// that go through the window as lines do.
    fn writes(&self, with_all: bool) -> bool {
        let [a, b, c, d, ..] = self.world;
        let slant = (a * c + b * d).abs() <= 0.01 * a.hypot(b) * c.hypot(d);
        // (Turned, and then not as wide as high: slanted too.)
        let [across, down] = self.by().map(f64::abs);
        let even = (b == 0.0 && c == 0.0) || (across - down).abs() <= 0.01 * across.max(down);
        a * d - b * c > 0.0 && slant && even && (!with_all || self.by().iter().all(|by| *by > 0.0))
    }

    /// A box of the screen's dots in the frame.
    fn of_dots(&self, [x0, y0, x1, y1]: [f64; 4]) -> [f64; 4] {
        let [corner, size] = self.frame;
        let at = |x: f64, side: usize| (x - corner[side]) / size[side];
        [at(x0, 0), at(y0, 1), at(x1, 0), at(y1, 1)]
    }
}

/// First through one, then through the other.
fn then(one: [f64; 6], other: [f64; 6]) -> [f64; 6] {
    let of = |x: f64, y: f64| [x * other[0] + y * other[2], x * other[1] + y * other[3]];
    let ([a, b], [c, d], [x, y]) = (of(one[0], one[1]), of(one[2], one[3]), of(one[4], one[5]));
    [a, b, c, d, x + other[4], y + other[5]]
}

/// The frame in dots of the screen: its first corner and how far it goes.
fn frame(bytes: &[u8]) -> Option<[Point; 2]> {
    let number = |from: usize| i32_at(bytes, from).map(f64::from);
    // (Hundredths of a millimetre, of a screen so many dots and so many millimetres wide.)
    let dots = [number(72)? / number(80)? / 100.0, number(76)? / number(84)? / 100.0];
    let [from, to] = [[number(24)?, number(28)?], [number(32)?, number(36)?]];
    let size = [(to[0] - from[0]) * dots[0], (to[1] - from[1]) * dots[1]];
    let right = size.iter().all(|side| side.is_finite() && *side > 0.0);
    right.then_some([[from[0] * dots[0], from[1] * dots[1]], size])
}

/// Lines and forms put together before they are drawn, from BeginPath on.
#[derive(Default)]
struct Path {
    all: Vec<Go>,
    /// Between BeginPath and EndPath: what is drawn goes in here.
    open: bool,
    /// Whether the next line goes on from the last one, or starts where the pen is.
    goes_on: bool,
}

struct Reader {
    canvas: Canvas<Map>,
    path: Option<Path>,
}

pub(super) fn read(bytes: &[u8], stop: &dyn Fn() -> bool) -> Read {
    let frame = frame(bytes).ok_or((None, Why::Damaged))?;
    let nothing = [[0.0; 2], [1.0; 2]];
    let map = Map { frame, mode: 1, window: nothing, view: nothing, world: AS_IT_IS, kept: None, clockwise: false };
    let mut reader = Reader { canvas: Canvas::new(map), path: None };
    reader.canvas.dots_wide = Some(frame[1][0]);
    let mut at = 0;
    for _ in 0..MOST_RECORDS {
        if stop() {
            return Err((None, Why::Stopped));
        }
        let (Some(kind), Some(long)) = (u32_at(bytes, at), u32_at(bytes, at + 4)) else {
            return Err((None, Why::Damaged));
        };
        let refused = |why: Why| (Some(kind), why);
        let end = (long as usize).checked_add(at).filter(|_| long >= 8 && long % 4 == 0);
        let all = end.and_then(|end| bytes.get(at..end)).ok_or(refused(Why::Damaged))?;
        if kind == 14 {
            let [_, size] = frame;
            return Ok((reader.canvas.done().map_err(refused)?, size[0] / size[1]));
        }
        if kind != 1 || at > 0 {
            reader.record(kind, Numbers(all)).map_err(refused)?;
        }
        at += all.len();
    }
    Err((None, Why::TooMuch))
}

/// A record, its kind and length with it: places in it are counted from its start.
#[derive(Clone, Copy)]
struct Numbers<'b>(&'b [u8]);

impl<'b> Numbers<'b> {
    fn number(self, at: usize) -> Result<i32, Why> {
        i32_at(self.0, at).ok_or(Why::Damaged)
    }

    fn word(self, at: usize) -> Result<u32, Why> {
        u32_at(self.0, at).ok_or(Why::Damaged)
    }

    fn part(self, at: usize) -> Result<f64, Why> {
        self.word(at).map(|word| f64::from(f32::from_bits(word)))
    }

    fn place(self, at: usize) -> Result<Point, Why> {
        Ok([self.number(at)?.into(), self.number(at + 4)?.into()])
    }

    fn sides(self, at: usize) -> Result<[f64; 4], Why> {
        let ([x0, y0], [x1, y1]) = (self.place(at)?, self.place(at + 8)?);
        Ok([x0, y0, x1, y1])
    }

    /// SetWorldTransform's six numbers.
    fn world(self, at: usize) -> Result<[f64; 6], Why> {
        let mut made = [0.0; 6];
        for (side, made) in made.iter_mut().enumerate() {
            *made = Some(self.part(at + side * 4)?).filter(|part| part.is_finite()).ok_or(Why::Damaged)?;
        }
        Ok(made)
    }

    fn bytes(self, from: usize, long: usize) -> Result<&'b [u8], Why> {
        from.checked_add(long).and_then(|end| self.0.get(from..end)).ok_or(Why::Damaged)
    }

    /// So many places, in numbers of two bytes (`short`) or four.
    fn points(self, at: usize, count: usize, short: bool) -> Result<Vec<Point>, Why> {
        let bytes = self.bytes(at, count.checked_mul(if short { 4 } else { 8 }).ok_or(Why::Damaged)?)?;
        Ok(if short {
            let side = |low: u8, high: u8| f64::from(i16::from_le_bytes([low, high]));
            bytes.as_chunks::<4>().0.iter().map(|b| [side(b[0], b[1]), side(b[2], b[3])]).collect()
        } else {
            let side = |b: &[u8; 4]| f64::from(i32::from_le_bytes(*b));
            let sides: Vec<f64> = bytes.as_chunks::<4>().0.iter().map(side).collect();
            sides.as_chunks::<2>().0.to_vec()
        })
    }
}

/// The curves through these places after the first: each three are two that pull it and its end.
fn curves(points: &[Point], place: &Place) -> Result<Vec<Go>, Why> {
    let (threes, []) = points.as_chunks::<3>() else { return Err(Why::Damaged) };
    Ok(threes.iter().map(|three| Go::Curve(three.map(|at| place.of(at)))).collect())
}

impl Reader {
    fn place(&self) -> Result<Place, Why> {
        self.canvas.place.place()
    }

    /// Draws something of its own, or puts it into the path that is being made.
    fn draw(&mut self, made: Vec<Go>, filled: bool, place: &Place) -> Result<(), Why> {
        match &mut self.path {
            Some(path) if path.open => {
                self.canvas.count(made.len())?;
                path.goes_on = false;
                path.all.extend(made);
                Ok(())
            }
            _ => self.canvas.form(made, filled, true, place.wide),
        }
    }

    /// Goes on from where the pen is, which is at `to` then.
    fn go_on(&mut self, more: Vec<Go>, to: Point, place: &Place) -> Result<(), Why> {
        let from = Go::To(place.of(self.canvas.set.at));
        self.canvas.set.at = to;
        match &mut self.path {
            Some(path) if path.open => {
                self.canvas.count(more.len() + 1)?;
                if !path.goes_on {
                    path.all.push(from);
                }
                path.goes_on = true;
                path.all.extend(more);
                Ok(())
            }
            _ => self.canvas.form([vec![from], more].concat(), false, true, place.wide),
        }
    }

    /// Whether a path is being made: words and bitmaps aren't drawn into one.
    fn not_in_a_path(&self) -> Result<(), Why> {
        if self.path.as_ref().is_some_and(|path| path.open) { Err(Why::NotDrawn) } else { Ok(()) }
    }

    /// The path that was made, to be drawn; it is gone then.
    fn made(&mut self) -> Result<Vec<Go>, Why> {
        self.path.take().filter(|path| !path.open).map(|path| path.all).ok_or(Why::Damaged)
    }

    fn record(&mut self, kind: u32, all: Numbers) -> Result<(), Why> {
        let canvas = &mut self.canvas;
        match kind {
            // SetWindowExtEx, SetWindowOrgEx, SetViewportExtEx, SetViewportOrgEx.
            9 => canvas.place.window[1] = all.place(8)?,
            10 => canvas.place.window[0] = all.place(8)?,
            11 => canvas.place.view[1] = all.place(8)?,
            12 => canvas.place.view[0] = all.place(8)?,
            17 if matches!(all.word(8)?, 1 | 7 | 8) => canvas.place.mode = all.word(8)?,
            // SetWorldTransform, ModifyWorldTransform: none, before what there is, after it, instead of it.
            35 => canvas.place.world = all.world(8)?,
            36 => {
                let now = canvas.place.world;
                canvas.place.world = match all.word(32)? {
                    1 => AS_IT_IS,
                    2 => then(all.world(8)?, now),
                    3 => then(now, all.world(8)?),
                    4 => all.world(8)?,
                    _ => return Err(Why::Damaged),
                };
            }
            // SaveDC, RestoreDC. (A path is saved with the rest: not seen, and not drawn.)
            33 | 34 if self.path.is_some() => return Err(Why::NotDrawn),
            33 => canvas.save()?,
            34 => canvas.restore(all.number(8)?)?,
            // SetBkMode, SetPolyFillMode, SetROP2, SetTextAlign, SetTextColor, SetBkColor.
            18 => canvas.set.solid = all.word(8)? == 2,
            19 => canvas.set.winding = all.word(8)? == 2,
            20 => canvas.set.mixing = all.word(8)?,
            // SetMiterLimit: how pointed a corner may be. Ours are cut off at 10. (Told in one form or the
            // other, whatever the kind of number is said to be.)
            58 => {
                let limit = all.word(8)?;
                let limit = if limit < 0x1_0000 { limit as f32 } else { f32::from_bits(limit) };
                canvas.set.blunt = limit.is_nan() || limit < 10.0;
            }
            22 => canvas.set.align = all.word(8)?,
            24 => canvas.set.words = colour(all.word(8)?)?,
            25 => canvas.set.behind = colour(all.word(8)?)?,
            // SetLayout: from the left.
            115 if all.word(8)? == 0 => {}
            // SetArcDirection.
            57 => canvas.place.clockwise = all.word(8)? == 2,
            37..=40 | 49 | 82 | 93..=95 => self.tool(kind, all)?,
            // SetMetaRgn.
            28 => canvas.place.kept = canvas.set.cut.clone(),
            // IntersectClipRect.
            30 => {
                let within = canvas.place.place()?.boxed(all.sides(8)?)?;
                canvas.cut_within(&[within])?;
            }
            75 => self.region(all)?,
            2..=8 | 27 | 42..=47 | 54 | 55 | 85..=91 => self.lines(kind, all)?,
            // BeginPath, EndPath, CloseFigure.
            59 => self.path = Some(Path { open: true, ..Path::default() }),
            60 | 61 => {
                let path = self.path.as_mut().filter(|path| path.open).ok_or(Why::Damaged)?;
                path.goes_on = false;
                if kind == 60 {
                    path.open = false;
                } else if !path.all.is_empty() {
                    path.all.push(Go::Close);
                }
            }
            // FillPath, StrokeAndFillPath, StrokePath: the second closes every figure.
            62..=64 => {
                let (made, wide) = (self.made()?, self.place()?.wide);
                let made = if kind == 63 { closed(made) } else { made };
                self.canvas.form(made, kind != 64, kind != 62, wide)?;
            }
            // AbortPath.
            68 => self.path = None,
            84 => self.words(all)?,
            76 | 77 | 81 => self.bitmap(kind, all)?,
            // A remark: the newer kind of drawing, where the plain records aren't a whole one too, or
            // other forms of the picture.
            70 if u32_at(all.0, 12) == Some(PLUS) => {
                let whole = u16_at(all.0, 16) != Some(0x4001) || u16_at(all.0, 18).is_some_and(|flags| flags & 1 == 1);
                if !whole {
                    return Err(Why::NotDrawn);
                }
            }
            70 if u32_at(all.0, 12) == Some(GDIC) && u32_at(all.0, 16) == Some(0x4000_0004) => {
                return Err(Why::NotDrawn);
            }
            _ if draws_nothing(kind) => {}
            _ => return Err(Why::NotDrawn),
        }
        Ok(())
    }

    /// The records that make tools, choose them and put them away. Each says its own number.
    fn tool(&mut self, kind: u32, all: Numbers) -> Result<(), Why> {
        let which = all.word(8)?;
        let made = match kind {
            // SelectObject: one made before, or one that is always there.
            37 if which & 0x8000_0000 != 0 => {
                let always = always_there(which & 0x7FFF_FFFF).ok_or(Why::NotDrawn)?;
                return self.canvas.take_up(always);
            }
            37 => return self.canvas.choose(which as usize),
            40 => {
                self.canvas.delete(which as usize);
                return Ok(());
            }
            38 => {
                let (style, width) = (all.word(12)?, f64::from(all.number(16)?).abs());
                let dashes = dashes_of(style & 15).unwrap_or_default();
                let colour = if style & 15 == 5 { None } else { Some(colour(all.word(24)?)?) };
                Tool::Pen(Pen { colour, width, dashes, ends: ends_of(style), corners: corners_of(style), plain: true })
            }
            95 => pen(all)?,
            39 => Tool::Brush(match all.word(12)? {
                0 => Brush::Colour(colour(all.word(16)?)?),
                1 => Brush::Nothing,
                _ => Brush::Pattern,
            }),
            93 | 94 => Tool::Brush(Brush::Pattern),
            49 => Tool::Palette,
            _ => Tool::Font(font(all)?),
        };
        self.canvas.keep_at(which as usize, made)
    }

    /// ExtSelectClipRgn: a cut of boxes, in dots of the screen, within the one there is or instead of it.
    fn region(&mut self, all: Numbers) -> Result<(), Why> {
        let (long, how) = (all.word(8)?, all.word(12)?);
        let canvas = &mut self.canvas;
        match (how, long) {
            (5, 0) => {
                canvas.set.cut.clone_from(&canvas.place.kept);
                return Ok(());
            }
            (1 | 5, _) => {}
            _ => return Err(Why::NotDrawn),
        }
        let (head, count) = (all.word(16)?, all.word(24)? as usize);
        if head != 32 {
            return Err(Why::Damaged);
        }
        let bytes = all.bytes(48, count.checked_mul(16).ok_or(Why::Damaged)?)?;
        let boxes = bytes.as_chunks::<16>().0.iter().map(|one| Numbers(one).sides(0));
        let boxes = boxes.collect::<Result<Vec<_>, _>>()?;
        let right = |[x0, y0, x1, y1]: &[f64; 4]| x0 < x1 && y0 < y1;
        let boxes: Vec<_> = boxes.into_iter().filter(right).map(|one| canvas.place.of_dots(one)).collect();
        if how == 5 {
            canvas.set.cut.clone_from(&canvas.place.kept);
        }
        canvas.cut_within(&boxes)
    }

    fn lines(&mut self, kind: u32, all: Numbers) -> Result<(), Why> {
        let place = self.place()?;
        match kind {
            // MoveToEx, LineTo.
            27 => {
                self.canvas.set.at = all.place(8)?;
                if let Some(path) = &mut self.path {
                    path.goes_on = false;
                }
                Ok(())
            }
            54 => {
                let to = all.place(8)?;
                self.go_on(vec![Go::Line(place.of(to))], to, &place)
            }
            // PolyBezier, Polygon, Polyline, PolyBezierTo, PolylineTo; then the same in short numbers.
            2..=6 | 85..=89 => {
                let (short, kind) = (kind >= 85, if kind >= 85 { kind - 83 } else { kind });
                let count = all.word(24)? as usize;
                self.canvas.room_for(count)?;
                let points = all.points(28, count, short)?;
                let (Some(first), Some(last)) = (points.first(), points.last()) else { return Ok(()) };
                let on = |points: &[Point]| points.iter().map(|at| Go::Line(place.of(*at))).collect();
                match kind {
                    2 => {
                        let made = [vec![Go::To(place.of(*first))], curves(&points[1..], &place)?].concat();
                        self.draw(made, false, &place)
                    }
                    5 => self.go_on(curves(&points, &place)?, *last, &place),
                    6 => self.go_on(on(&points), *last, &place),
                    _ => {
                        let made = through(points.iter().map(|at| place.of(*at)), kind == 3);
                        self.draw(made, kind == 3, &place)
                    }
                }
            }
            // PolyPolyline, PolyPolygon, and in short numbers: how many places each has, then all of them.
            7 | 8 | 90 | 91 => {
                let (short, closed) = (kind >= 90, matches!(kind, 8 | 91));
                let count = all.word(24)? as usize;
                let counts = all.bytes(32, count.checked_mul(4).ok_or(Why::Damaged)?)?;
                let (mut from, mut made) = (32 + counts.len(), Vec::new());
                for one in counts.as_chunks::<4>().0 {
                    let long = u32::from_le_bytes(*one) as usize;
                    self.canvas.room_for(made.len().saturating_add(long))?;
                    let points = all.points(from, long, short)?;
                    from += points.len() * if short { 4 } else { 8 };
                    made.extend(through(points.into_iter().map(|at| place.of(at)), closed));
                }
                self.draw(made, closed, &place)
            }
            // Ellipse, Rectangle, RoundRect.
            42 => self.draw(round(&place, all.sides(8)?, Part::Whole, None, false), true, &place),
            43 => self.draw(through(corners(all.sides(8)?).map(|at| place.of(at)), true), true, &place),
            44 => self.draw(rounded(&place, all.sides(8)?, all.place(24)?), true, &place),
            // Arc, Chord, Pie, ArcTo.
            _ => {
                // (The last goes on from the pen, and moves it: not seen, and not drawn.)
                let (part, filled) = match kind {
                    45 => (Part::Arc, false),
                    46 => (Part::Chord, true),
                    47 => (Part::Pie, true),
                    _ => return Err(Why::NotDrawn),
                };
                let ends = Some([all.place(24)?, all.place(32)?]);
                let clockwise = self.canvas.place.clockwise;
                self.draw(round(&place, all.sides(8)?, part, ends, clockwise), filled, &place)
            }
        }
    }

    /// ExtTextOutW: the words in two bytes a letter, where, what of the box is wanted, and how far on
    /// each goes.
    fn words(&mut self, all: Numbers) -> Result<(), Why> {
        const SOLID: u32 = 2;
        const CUT: u32 = 4;
        self.not_in_a_path()?;
        let (with_all, at, long) = (all.word(24)? == 2, all.place(36)?, all.word(44)? as usize);
        let (from, wanted, steps) = (all.word(48)? as usize, all.word(52)?, all.word(72)? as usize);
        // (16: numbers of a typeface's letters, not words; 128: from the right; 0x2000: up and down too.)
        if wanted & (16 | 128 | 0x2000) != 0 {
            return Err(Why::Letters);
        }
        let place = self.place()?;
        let bytes = all.bytes(from, long.checked_mul(2).ok_or(Why::Damaged)?)?;
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|two| u16::from_le_bytes(*two)).collect();
        let (font, map) = (&self.canvas.set.font, &self.canvas.place);
        let words = letters::wide(&units, font.charset, &font.face).ok_or(Why::Letters)?;
        if !units.is_empty() && !map.writes(with_all) {
            return Err(Why::NotDrawn);
        }
        let steps = if steps == 0 { None } else { Some(all.bytes(steps, long * 4)?) };
        let steps = steps.map(|steps| {
            let each = steps.as_chunks::<4>().0.iter().map(|step| f64::from(i32::from_le_bytes(*step)));
            // (A letter of two pairs of bytes has two.)
            let mut made: Vec<f64> = Vec::with_capacity(units.len());
            for (step, unit) in each.zip(&units) {
                match made.last_mut().filter(|_| (0xDC00..0xE000).contains(unit)) {
                    Some(last) => *last += step,
                    None => made.push(step),
                }
            }
            made
        });
        let within = if wanted & (SOLID | CUT) == 0 { None } else { Some(place.boxed(all.sides(56)?)?) };
        self.canvas.say_within(words, steps, at, &place, within, [wanted & SOLID != 0, wanted & CUT != 0])
    }

    /// BitBlt, StretchBlt, StretchDIBits: a bitmap over a box, or without one, a box in one colour.
    fn bitmap(&mut self, kind: u32, all: Numbers) -> Result<(), Why> {
        self.not_in_a_path()?;
        let place = self.place()?;
        let [x, y] = all.place(24)?;
        let ([wide, high], mixing, parts) = match kind {
            81 => (all.place(72)?, all.word(68)?, 48),
            _ => (all.place(32)?, all.word(40)?, 84),
        };
        let over = [x, y, x + wide, y + high];
        // (This one leaves everything as it is.)
        if mixing == 0x00AA_0029 {
            return Ok(());
        }
        if all.word(parts)? == 0 || all.word(parts + 4)? == 0 {
            let path = through(corners(over).map(|at| place.of(at)), true);
            return self.canvas.fill_with(path, mixing);
        }
        // (Colours by their numbers in a table of the screen's; and a bitmap that is turned or slanted.)
        if all.word(if kind == 81 { 64 } else { 80 })? != 0 || !place.straight() {
            return Err(Why::NotDrawn);
        }
        let wanted = match kind {
            81 => [all.number(32)?, all.number(36)?, all.number(40)?, all.number(44)?],
            76 => [all.number(44)?, all.number(48)?, all.number(32)?, all.number(36)?],
            _ => [all.number(44)?, all.number(48)?, all.number(100)?, all.number(104)?],
        };
        if kind != 81 && all.world(52)? != AS_IT_IS {
            return Err(Why::NotDrawn);
        }
        let part = |from: usize| all.bytes(all.word(from)? as usize, all.word(from + 4)? as usize);
        let (picture, rows) = (part(parts)?, part(parts + 8)?);
        let head = Head::read(picture)?;
        let fills = head.fills(wanted.map(i64::from)).ok_or(Why::NotDrawn)?;
        self.canvas.count_dots(head.dots())?;
        let bitmap = head.bitmap(picture, rows)?;
        let ([x0, y0], [x1, y1]) = (place.of([x, y]), place.of([x + wide * fills, y + high]));
        self.canvas.lay([x0, y0, x1, y1], bitmap, mixing)
    }
}

/// A path whose figures all end where they start.
fn closed(path: Vec<Go>) -> Vec<Go> {
    let mut made: Vec<Go> = Vec::with_capacity(path.len() + 1);
    for go in path {
        if matches!(go, Go::To(_)) && made.last().is_some_and(|last| *last != Go::Close) {
            made.push(Go::Close);
        }
        made.push(go);
    }
    if made.last().is_some_and(|last| *last != Go::Close) {
        made.push(Go::Close);
    }
    made
}

/// ExtCreatePen: one as wide as it says in the file's numbers, or a dot wide.
fn pen(all: Numbers) -> Result<Tool, Why> {
    let (style, width, brush) = (all.word(28)?, all.word(32)?, all.word(36)?);
    let wide = style & 0xF0000 == 0x10000;
    let width = if wide { f64::from(width) } else { 0.0 };
    let dashes = match style & 15 {
        // (Its own lines and gaps, as long as they say.)
        7 if wide && width > 0.0 => {
            let count = all.word(48)? as usize;
            let long = all.bytes(52, count.checked_mul(4).filter(|long| *long <= 64).ok_or(Why::Damaged)?)?;
            long.as_chunks::<4>().0.iter().map(|one| f64::from(u32::from_le_bytes(*one)) / width).collect()
        }
        5 => Vec::new(),
        kind => dashes_of(kind).ok_or(Why::NotDrawn)?,
    };
    // (All gaps, or none that end, would be dashed for ever.)
    if !dashes.is_empty() && dashes.iter().sum::<f64>() < 0.01 {
        return Err(Why::Damaged);
    }
    // (One of no length is a dot where its ends are round, which the painter leaves out. With an odd
    // number of them each is a dash in its turn.)
    let each = if dashes.len() % 2 == 0 { 2 } else { 1 };
    if dashes.iter().step_by(each).any(|long| *long == 0.0) {
        return Err(Why::NotDrawn);
    }
    let colour = match brush {
        _ if style & 15 == 5 => None,
        0 => Some(colour(all.word(40)?)?),
        1 => None,
        _ => return Err(Why::NotDrawn),
    };
    Ok(Tool::Pen(Pen { colour, width, dashes, ends: ends_of(style), corners: corners_of(style), plain: false }))
}

fn font(all: Numbers) -> Result<Font, Why> {
    let looks = all.bytes(32, 4)?;
    let name = all.bytes(40, 64)?.as_chunks::<2>().0.iter().map(|two| u16::from_le_bytes(*two));
    let name: Vec<u16> = name.take_while(|unit| *unit != 0).collect();
    let face = String::from_utf16_lossy(&name);
    Ok(Font {
        height: all.number(12)?.into(),
        width: all.number(16)?.into(),
        turned: all.number(20)?.into(),
        weight: u16::try_from(all.number(28)?).unwrap_or(0),
        italic: looks[0] != 0,
        underline: looks[1] != 0,
        strike: looks[2] != 0,
        charset: looks[3],
        face: face.trim_start_matches('@').to_owned(),
    })
}

/// The tools every Windows has, by their numbers.
fn always_there(which: u32) -> Option<Tool> {
    let brush = |of: u8| Some(Tool::Brush(Brush::Colour([of; 3])));
    let pen = |colour| Some(Tool::Pen(Pen { colour, ..Pen::default() }));
    match which {
        0 | 18 => brush(255),
        1 => brush(0xC0),
        2 => brush(0x80),
        3 => brush(0x40),
        4 => brush(0),
        5 => Some(Tool::Brush(Brush::Nothing)),
        6 => pen(Some([255; 3])),
        7 | 19 => pen(Some([0; 3])),
        8 => pen(None),
        // The screen's own typefaces, which nobody else has: chosen again when others are put away.
        // Words written with one are refused.
        10..=14 | 16 | 17 => Some(Tool::Font(Font { charset: letters::OF_NOBODY, ..Font::default() })),
        15 => Some(Tool::Palette),
        _ => None,
    }
}

/// The records that change nothing here: they speak to a printer or to a screen of few colours, or are
/// other remarks.
fn draws_nothing(kind: u32) -> bool {
    matches!(
        kind,
        13 // SetBrushOrgEx
            | 16 // SetMapperFlags
            | 21 // SetStretchBltMode
            | 23 // SetColorAdjustment
            | 48 // SelectPalette
            | 50 // SetPaletteEntries
            | 51 // ResizePalette
            | 52 // RealizePalette
            | 70 // Comment
            | 98 // SetICMMode
    )
}
