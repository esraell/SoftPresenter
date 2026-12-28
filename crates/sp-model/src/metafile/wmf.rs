//! WMF, the older of the two: records of 16-bit numbers. Its frame is the window the drawing sets, or
//! the box in the head some programs put before it.

use super::bitmap::Head;
use super::canvas::{Brush, Canvas, Font, Part, Pen, Place, Tool, colour, corners, dashes_of, round, rounded, through};
use super::{MOST_RECORDS, Read, Why, i16_at, letters, u16_at, u32_at};

const PLACED: u32 = 0x9AC6_CDD7;
/// How long the head with the box is, and the file's own.
const PLACED_HEAD: usize = 22;
const HEAD: usize = 18;

/// Where the file's own head starts.
fn head_at(bytes: &[u8]) -> usize {
    if u32_at(bytes, 0) == Some(PLACED) { PLACED_HEAD } else { 0 }
}

pub(super) fn is_one(bytes: &[u8]) -> bool {
    let at = head_at(bytes);
    let word = |from: usize| u16_at(bytes, at + from);
    matches!(word(0), Some(1 | 2)) && word(2) == Some(9) && matches!(word(4), Some(0x0100 | 0x0300))
}

/// Where the numbers of the drawing are in its frame: the frame's first corner, and how far it goes.
#[derive(Clone, Copy, Default)]
struct Window {
    from: [f64; 2],
    size: Option<[f64; 2]>,
}

impl Window {
    fn place(&self) -> Result<Place, Why> {
        let [wide, high] = self.size.filter(|size| size.iter().all(|side| *side != 0.0)).ok_or(Why::Damaged)?;
        Ok(Place {
            across: [1.0 / wide, 0.0],
            down: [0.0, 1.0 / high],
            from: [-self.from[0] / wide, -self.from[1] / high],
            wide: 1.0 / wide.abs(),
            high: 1.0 / high.abs(),
            turned: 0.0,
        })
    }
}

pub(super) fn read(bytes: &[u8], stop: &dyn Fn() -> bool) -> Read {
    let mut window = Window::default();
    let mut at = head_at(bytes);
    if at > 0 {
        let side = |from: usize| i16_at(bytes, from).map(f64::from).ok_or((None, Why::Damaged));
        let [left, top, right, bottom] = [side(6)?, side(8)?, side(10)?, side(12)?];
        window = Window { from: [left, top], size: Some([right - left, bottom - top]) };
    }
    // (The box in the head says the shape; without one, the first window does.)
    let mut frame = window.size;
    at += HEAD;
    let mut canvas = Canvas::new(window);
    for _ in 0..MOST_RECORDS {
        if stop() {
            return Err((None, Why::Stopped));
        }
        let (Some(size), Some(kind)) = (u32_at(bytes, at), u16_at(bytes, at + 4)) else {
            return Err((None, Why::Damaged));
        };
        let refused = |why: Why| (Some(u32::from(kind)), why);
        if kind == 0 {
            let [wide, high] = frame.unwrap_or([1.0; 2]);
            return Ok((canvas.done().map_err(refused)?, (wide / high).abs()));
        }
        let end = (size as usize).checked_mul(2).filter(|long| *long >= 6).and_then(|long| long.checked_add(at));
        let all = end.and_then(|end| bytes.get(at + 6..end)).ok_or(refused(Why::Damaged))?;
        at += all.len() + 6;
        record(&mut canvas, kind, Numbers(all)).map_err(refused)?;
        frame = frame.or(canvas.place.size);
    }
    Err((None, Why::TooMuch))
}

/// The inside of a record.
#[derive(Clone, Copy)]
struct Numbers<'b>(&'b [u8]);

impl<'b> Numbers<'b> {
    fn number(self, at: usize) -> Result<i16, Why> {
        i16_at(self.0, at * 2).ok_or(Why::Damaged)
    }

    fn word(self, at: usize) -> Result<u16, Why> {
        u16_at(self.0, at * 2).ok_or(Why::Damaged)
    }

    fn long(self, at: usize) -> Result<u32, Why> {
        u32_at(self.0, at * 2).ok_or(Why::Damaged)
    }

    /// A place: these files write how far down first.
    fn place(self, at: usize) -> Result<[f64; 2], Why> {
        Ok([self.number(at + 1)?.into(), self.number(at)?.into()])
    }

    /// A box, written from its last corner to its first.
    fn sides(self, at: usize) -> Result<[f64; 4], Why> {
        let ([x1, y1], [x0, y0]) = (self.place(at)?, self.place(at + 2)?);
        Ok([x0, y0, x1, y1])
    }

    fn bytes(self, from: usize, long: usize) -> Result<&'b [u8], Why> {
        from.checked_add(long).and_then(|end| self.0.get(from..end)).ok_or(Why::Damaged)
    }

    /// So many places, across first.
    fn points(self, at: usize, count: usize) -> Result<Vec<[f64; 2]>, Why> {
        let bytes = self.bytes(at * 2, count.checked_mul(4).ok_or(Why::Damaged)?)?;
        let side = |of: &[u8]| f64::from(i16::from_le_bytes([of[0], of[1]]));
        Ok(bytes.as_chunks::<4>().0.iter().map(|point| [side(&point[..2]), side(&point[2..])]).collect())
    }
}

fn record(canvas: &mut Canvas<Window>, kind: u16, all: Numbers) -> Result<(), Why> {
    match kind {
        // SetWindowOrg, SetWindowExt.
        0x020B => canvas.place.from = all.place(0)?,
        0x020C => canvas.place.size = Some(all.place(0)?),
        // SetMapMode: with the two others that fill the frame, the window says the size.
        0x0103 if matches!(all.number(0)?, 7 | 8) => {}
        // SaveDC, RestoreDC.
        0x001E => canvas.save()?,
        0x0127 => canvas.restore(all.number(0)?.into())?,
        // SelectClipRegion: none.
        0x012C if all.number(0)? == 0 => canvas.set.cut = None,
        // SetLayout: from the left.
        0x0149 if all.number(0)? == 0 => {}
        // SetBkMode, SetROP2, SetPolyFillMode, SetBkColor, SetTextColor, SetTextAlign.
        0x0102 => canvas.set.solid = all.word(0)? == 2,
        0x0104 => canvas.set.mixing = all.word(0)?.into(),
        0x0106 => canvas.set.winding = all.word(0)? == 2,
        0x0201 => canvas.set.behind = colour(all.long(0)?)?,
        0x0209 => canvas.set.words = colour(all.long(0)?)?,
        0x012E => canvas.set.align = all.word(0)?.into(),
        // SetTextCharExtra, SetTextJustification: no more room than there is.
        0x0108 if all.number(0)? == 0 => {}
        0x020A if all.number(0)? == 0 || all.number(1)? == 0 => {}
        // CreatePenIndirect: its kind, width and colour.
        0x02FA => {
            let (style, width) = (u32::from(all.word(0)?), f64::from(all.number(1)?).abs());
            // (One wider than a dot is whole, whatever it says.)
            let dashes = dashes_of(style & 15).filter(|_| width <= 1.0).unwrap_or_default();
            let colour = if style & 15 == 5 { None } else { Some(colour(all.long(3)?)?) };
            canvas.keep(Tool::Pen(Pen { colour, width, dashes, round: style & 0xF00 == 0 }))?;
        }
        // CreateBrushIndirect.
        0x02FC => {
            let brush = match all.word(0)? {
                0 => Brush::Colour(colour(all.long(1)?)?),
                1 => Brush::Nothing,
                _ => Brush::Pattern,
            };
            canvas.keep(Tool::Brush(brush))?;
        }
        0x02FB => canvas.keep(Tool::Font(font(all)?))?,
        // CreatePatternBrush, DIBCreatePatternBrush, CreateRegion, CreatePalette.
        0x01F9 | 0x0142 => canvas.keep(Tool::Brush(Brush::Pattern))?,
        0x06FF => canvas.keep(Tool::Region)?,
        0x00F7 => canvas.keep(Tool::Palette)?,
        // SelectObject, DeleteObject.
        0x012D => canvas.choose(all.word(0)?.into())?,
        0x01F0 => canvas.delete(all.word(0)?.into()),
        // MoveTo, LineTo.
        0x0214 => canvas.set.at = all.place(0)?,
        0x0213 => {
            let (place, to) = (canvas.place.place()?, all.place(0)?);
            let path = through([place.of(canvas.set.at), place.of(to)], false);
            canvas.form(path, false, true, place.wide)?;
            canvas.set.at = to;
        }
        // Polygon, Polyline.
        0x0324 | 0x0325 => {
            let (place, closed) = (canvas.place.place()?, kind == 0x0324);
            let points = all.points(1, all.word(0)?.into())?;
            canvas.form(through(points.into_iter().map(|at| place.of(at)), closed), closed, true, place.wide)?;
        }
        // PolyPolygon: how many places each has, then the places of all.
        0x0538 => {
            let place = canvas.place.place()?;
            let count = usize::from(all.word(0)?);
            let (mut from, mut path) = (1 + count, Vec::new());
            for one in 0..count {
                let long = usize::from(all.word(1 + one)?);
                canvas.room_for(path.len() + long)?;
                path.extend(through(all.points(from, long)?.into_iter().map(|at| place.of(at)), true));
                from += long * 2;
            }
            canvas.form(path, true, true, place.wide)?;
        }
        // Rectangle, RoundRect, Ellipse.
        0x041B => {
            let place = canvas.place.place()?;
            canvas.form(through(corners(all.sides(0)?).map(|at| place.of(at)), true), true, true, place.wide)?;
        }
        0x061C => {
            let place = canvas.place.place()?;
            canvas.form(rounded(&place, all.sides(2)?, all.place(0)?), true, true, place.wide)?;
        }
        0x0418 => {
            let place = canvas.place.place()?;
            canvas.form(round(&place, all.sides(0)?, Part::Whole, None, false), true, true, place.wide)?;
        }
        // Arc, Pie, Chord: where it ends, where it starts, and the ellipse's box.
        0x0817 | 0x081A | 0x0830 => {
            let place = canvas.place.place()?;
            let (part, filled) = match kind {
                0x0817 => (Part::Arc, false),
                0x081A => (Part::Pie, true),
                _ => (Part::Chord, true),
            };
            let ends = Some([all.place(2)?, all.place(0)?]);
            canvas.form(round(&place, all.sides(4)?, part, ends, false), filled, true, place.wide)?;
        }
        // PatBlt: a box in the brush, in black or in white.
        0x061D => {
            let place = canvas.place.place()?;
            let ([wide, high], [x, y]) = (all.place(2)?, all.place(4)?);
            let ([x0, y0], [x1, y1]) = (place.of([x, y]), place.of([x + wide, y + high]));
            let colour = match all.long(0)? {
                0x00F0_0021 => match canvas.set.brush {
                    Brush::Colour(colour) => colour,
                    Brush::Nothing => return Ok(()),
                    Brush::Pattern => return Err(Why::NotDrawn),
                },
                0x0000_0042 => [0; 3],
                0x00FF_0062 => [255; 3],
                mixing => return Err(Why::Mixing(mixing)),
            };
            canvas.fill_box([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)], colour)?;
        }
        // IntersectClipRect.
        0x0416 => {
            let within = placed(&canvas.place.place()?, all.sides(0)?);
            canvas.cut_within(&[within])?;
        }
        // TextOut: the words, then where. They fill whole groups of two bytes.
        0x0521 => {
            let long = usize::from(all.word(0)?);
            let at = all.place(1 + long.div_ceil(2))?;
            words(canvas, all.bytes(2, long)?, None, at)?;
        }
        0x0A32 => words_in_a_box(canvas, all)?,
        // StretchDIB, DIBStretchBlt, DIBBitBlt: a bitmap over a box. The first says how its colours are
        // named besides; the last has no other size than the bitmap's.
        0x0F43 | 0x0B41 | 0x0940 => bitmap(canvas, kind, all)?,
        _ if draws_nothing(kind) => {}
        _ => return Err(Why::NotDrawn),
    }
    Ok(())
}

/// A box of the file's numbers in the frame, from its first corner to its last.
fn placed(place: &Place, [x0, y0, x1, y1]: [f64; 4]) -> [f64; 4] {
    let ([x0, y0], [x1, y1]) = (place.of([x0, y0]), place.of([x1, y1]));
    [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
}

fn font(all: Numbers) -> Result<Font, Why> {
    let looks = all.bytes(10, 4)?;
    // (Its name ends at the first nothing, or with the record.)
    let name = all.0.get(18..).unwrap_or_default();
    let name = &name[..name.iter().position(|byte| *byte == 0).unwrap_or(name.len()).min(32)];
    let charset = looks[3];
    let face = letters::read(name, if charset == 204 { 204 } else { 0 }, "").unwrap_or_default();
    Ok(Font {
        height: all.number(0)?.into(),
        turned: all.number(2)?.into(),
        weight: all.word(4)?,
        italic: looks[0] != 0,
        underline: looks[1] != 0,
        strike: looks[2] != 0,
        charset,
        face: face.trim_start_matches('@').to_owned(),
    })
}

/// Writes words, at `at` or where the pen is, which then goes on.
fn words(canvas: &mut Canvas<Window>, bytes: &[u8], steps: Option<Vec<f64>>, at: [f64; 2]) -> Result<(), Why> {
    if bytes.is_empty() {
        return Ok(());
    }
    // (256: from the right.)
    if canvas.set.align & 256 != 0 {
        return Err(Why::Letters);
    }
    let place = canvas.place.place()?;
    let words = letters::read(bytes, canvas.set.font.charset, &canvas.set.font.face).ok_or(Why::Letters)?;
    let from_the_pen = canvas.set.align & 1 != 0;
    let at = if from_the_pen { canvas.set.at } else { at };
    // (How far words go in a typeface isn't known here, so only those that say it can move the pen.)
    let far = steps.as_ref().map(|steps| steps.iter().sum::<f64>());
    canvas.write(place.of(at), words, steps, &place)?;
    if from_the_pen {
        canvas.set.at[0] += far.filter(|_| canvas.set.align & 6 == 0).ok_or(Why::Letters)?;
    }
    Ok(())
}

/// ExtTextOut: where, how many bytes, what of the box is wanted, the box if any, the words, and how far
/// on each goes.
fn words_in_a_box(canvas: &mut Canvas<Window>, all: Numbers) -> Result<(), Why> {
    const SOLID: u16 = 2;
    const CUT: u16 = 4;
    let (at, long, wanted) = (all.place(0)?, usize::from(all.word(2)?), all.word(3)?);
    // (16: numbers of a typeface's letters, not words; 128: from the right.)
    if wanted & (16 | 128) != 0 {
        return Err(Why::Letters);
    }
    let boxed = wanted & (SOLID | CUT) != 0;
    let from = if boxed { 16 } else { 8 };
    let bytes = all.bytes(from, long)?;
    let after = from + long.next_multiple_of(2);
    let steps = all.0.get(after..after + long * 2).filter(|_| long > 0);
    let steps =
        steps.map(|steps| steps.as_chunks::<2>().0.iter().map(|step| i16::from_le_bytes(*step).into()).collect());
    if !boxed {
        return words(canvas, bytes, steps, at);
    }
    // (This box is written from its first corner, across first.)
    let side = |of: usize| all.number(4 + of).map(f64::from);
    let within = placed(&canvas.place.place()?, [side(0)?, side(1)?, side(2)?, side(3)?]);
    if wanted & SOLID != 0 {
        canvas.fill_box(within, canvas.set.behind)?;
    }
    let (cut, solid) = (canvas.set.cut.clone(), canvas.set.solid);
    if wanted & CUT != 0 {
        canvas.cut_within(&[within])?;
    }
    canvas.set.solid &= wanted & SOLID == 0;
    let made = words(canvas, bytes, steps, at);
    (canvas.set.cut, canvas.set.solid) = (cut, solid);
    made
}

fn bitmap(canvas: &mut Canvas<Window>, kind: u16, all: Numbers) -> Result<(), Why> {
    let mixing = all.long(0)?;
    if kind == 0x0F43 && all.number(2)? != 0 {
        return Err(Why::NotDrawn);
    }
    // Which part of it: how high, how wide, from where. Then the box: how high, how wide, where.
    let (part, over, picture) = match kind {
        0x0F43 => (Some([3, 4, 5, 6]), [7, 8, 9, 10], 11),
        0x0B41 => (Some([2, 3, 4, 5]), [6, 7, 8, 9], 10),
        _ => (None, [4, 5, 6, 7], 8),
    };
    let numbers = |at: [usize; 4]| -> Result<[i16; 4], Why> {
        Ok([all.number(at[0])?, all.number(at[1])?, all.number(at[2])?, all.number(at[3])?])
    };
    let over = numbers(over)?;
    let [high, wide, top, left] = match part {
        Some(part) => numbers(part)?,
        None => [over[0], over[1], all.number(2)?, all.number(3)?],
    }
    .map(i64::from);
    let bytes = all.0.get(picture * 2..).ok_or(Why::Damaged)?;
    let head = Head::read(bytes)?;
    canvas.count_dots(head.dots())?;
    let mut bitmap = head.bitmap(bytes, &bytes[head.length..])?;
    let fills = match head.fills([left, top, wide, high]) {
        Some(fills) => fills,
        // An icon's mask is twice as high as the icon, and its upper half is the one meant. (These two
        // records count from the top; the third from the lowest row, and has only been seen whole.)
        None if kind != 0x0F43 => {
            bitmap = bitmap.part([left, top, wide, high]).ok_or(Why::NotDrawn)?;
            1.0
        }
        None => return Err(Why::NotDrawn),
    };
    let [down, across, y, x] = over.map(f64::from);
    let place = canvas.place.place()?;
    let ([x0, y0], [x1, y1]) = (place.of([x, y]), place.of([x + across * fills, y + down]));
    canvas.lay([x0, y0, x1, y1], bitmap, mixing)
}

/// The records that change nothing here: they speak to a printer, or to a screen of few colours.
fn draws_nothing(kind: u16) -> bool {
    matches!(
        kind,
        0x0105 // SetRelAbs
            | 0x0107 // SetStretchBltMode
            | 0x0231 // SetMapperFlags
            | 0x0626 // Escape
            | 0x0234 // SelectPalette
            | 0x0035 // RealizePalette
            | 0x0037 // SetPalEntries
            | 0x0139 // ResizePalette
            | 0x0436 // AnimatePalette
    )
}
