//! EMF, the newer of the two: records of 32-bit numbers. Its head says the frame, in hundredths of a
//! millimetre, and how large the dots were of the screen it was made on.

use super::bitmap::Head;
use super::{At, COPY, MOST_DOTS, MOST_RECORDS, MOST_SAVED, Read, Why, bitmap_step, i32_at, u16_at, u32_at};

/// " EMF"
pub(super) const SIGNATURE: u32 = 0x464D_4520;
/// "EMF+": in a remark, a second drawing of the newer kind.
const PLUS: u32 = 0x2B46_4D45;

/// How the numbers of the drawing come to be dots of its screen.
#[derive(Clone, Copy)]
struct Map {
    /// SetMapMode: 1 is a dot for each number, 7 and 8 go from the window to the viewport, 7 with
    /// both sides alike.
    mode: u32,
    window: [[f64; 2]; 2],
    view: [[f64; 2]; 2],
}

impl Map {
    fn dot(&self, at: [f64; 2]) -> Option<[f64; 2]> {
        let mut by = [1.0; 2];
        if self.mode != 1 {
            by = [0, 1].map(|side| self.view[1][side] / self.window[1][side]);
            if self.mode == 7 {
                let least = by[0].abs().min(by[1].abs());
                by = by.map(|by| least.copysign(by));
            }
        }
        let made: [f64; 2] =
            std::array::from_fn(|side| (at[side] - self.window[0][side]) * by[side] + self.view[0][side]);
        made.iter().all(|side| side.is_finite()).then_some(made)
    }
}

/// The frame in dots of the screen: its first corner and how far it goes.
fn frame(bytes: &[u8]) -> Option<[[f64; 2]; 2]> {
    let number = |from: usize| i32_at(bytes, from).map(f64::from);
    // (Hundredths of a millimetre, of a screen so many dots and so many millimetres wide.)
    let dots = [number(72)? / number(80)? / 100.0, number(76)? / number(84)? / 100.0];
    let [from, to] = [[number(24)?, number(28)?], [number(32)?, number(36)?]];
    let size = [(to[0] - from[0]) * dots[0], (to[1] - from[1]) * dots[1]];
    let right = size.iter().all(|side| side.is_finite() && *side > 0.0);
    right.then_some([[from[0] * dots[0], from[1] * dots[1]], size])
}

pub(super) fn read(bytes: &[u8], stop: &dyn Fn() -> bool) -> Read {
    let [corner, size] = frame(bytes).ok_or((None, Why::Damaged))?;
    let mut map = Map { mode: 1, window: [[0.0; 2], [1.0; 2]], view: [[0.0; 2], [1.0; 2]] };
    let mut saved: Vec<Map> = Vec::new();
    let mut steps = Vec::new();
    let mut dots = 0;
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
        at += all.len();
        let number = |from: usize| i32_at(all, from).ok_or(refused(Why::Damaged));
        let word = |from: usize| u32_at(all, from).ok_or(refused(Why::Damaged));
        let pair = || Ok::<_, At>([f64::from(number(8)?), f64::from(number(12)?)]);
        match kind {
            1 if at == all.len() => {}
            14 => return Ok((steps, size[0] / size[1])),
            // SetWindowExtEx, SetWindowOrgEx, SetViewportExtEx, SetViewportOrgEx.
            9 => map.window[1] = pair()?,
            10 => map.window[0] = pair()?,
            11 => map.view[1] = pair()?,
            12 => map.view[0] = pair()?,
            17 if matches!(word(8)?, 1 | 7 | 8) => map.mode = word(8)?,
            // SaveDC, RestoreDC (so many back).
            33 if saved.len() < MOST_SAVED => saved.push(map),
            33 => return Err(refused(Why::TooMuch)),
            34 => {
                let back = usize::try_from(-i64::from(number(8)?)).ok().filter(|back| *back > 0);
                let which = back.and_then(|back| saved.len().checked_sub(back)).ok_or(refused(Why::Damaged))?;
                map = saved[which];
                saved.truncate(which);
            }
            // A remark: the newer kind of drawing, where the plain records aren't a whole one too, or
            // other forms of the picture.
            70 if u32_at(all, 12) == Some(PLUS) => {
                let whole = u16_at(all, 16) != Some(0x4001) || u16_at(all, 18).is_some_and(|flags| flags & 1 == 1);
                if !whole {
                    return Err(refused(Why::NotDrawn));
                }
            }
            70 if u32_at(all, 12) == Some(0x4349_4447) && u32_at(all, 16) == Some(0x4000_0004) => {
                return Err(refused(Why::NotDrawn));
            }
            // ExtSelectClipRgn: none.
            75 if word(8)? == 0 && word(12)? == 5 => {}
            // SetLayout: from the left.
            115 if word(8)? == 0 => {}
            // StretchDIBits: a bitmap over a box.
            81 => {
                if word(68)? != COPY {
                    return Err(refused(Why::Mixing(word(68)?)));
                }
                if word(64)? != 0 {
                    return Err(refused(Why::NotDrawn));
                }
                let part = |from: usize| -> Result<&[u8], At> {
                    let (start, long) = (word(from)? as usize, word(from + 4)? as usize);
                    start.checked_add(long).and_then(|end| all.get(start..end)).ok_or(refused(Why::Damaged))
                };
                let (picture, rows) = (part(48)?, part(56)?);
                let head = Head::read(picture).map_err(refused)?;
                let part = [number(32)?, number(36)?, number(40)?, number(44)?].map(i64::from);
                let fills = head.fills(part).ok_or(refused(Why::NotDrawn))?;
                dots += head.dots();
                if dots > MOST_DOTS {
                    return Err(refused(Why::TooMuch));
                }
                let bitmap = head.bitmap(picture, rows).map_err(refused)?;
                let [x, y, across, down] = [number(24)?, number(28)?, number(72)?, number(76)?].map(f64::from);
                let corners = map.dot([x, y]).zip(map.dot([x + across * fills, y + down]));
                let ([x0, y0], [x1, y1]) = corners.ok_or(refused(Why::Damaged))?;
                let across = |x: f64| (x - corner[0]) / size[0];
                let down = |y: f64| (y - corner[1]) / size[1];
                steps.push(bitmap_step([across(x0), down(y0), across(x1), down(y1)], bitmap).map_err(refused)?);
            }
            _ if draws_nothing(kind) => {}
            _ => return Err(refused(Why::NotDrawn)),
        }
    }
    Err((None, Why::TooMuch))
}

/// The records that say how lines, forms and words are drawn, which are refused themselves, or that
/// speak to a screen of few colours; and other remarks.
fn draws_nothing(kind: u32) -> bool {
    matches!(
        kind,
        13 // SetBrushOrgEx
            | 16 // SetMapperFlags
            | 18 // SetBkMode
            | 19 // SetPolyFillMode
            | 20 // SetROP2
            | 21 // SetStretchBltMode
            | 22 // SetTextAlign
            | 24 // SetTextColor
            | 25 // SetBkColor
            | 27 // MoveToEx
            | 37 // SelectObject
            | 38 // CreatePen
            | 39 // CreateBrushIndirect
            | 40 // DeleteObject
            | 48 // SelectPalette
            | 49 // CreatePalette
            | 50 // SetPaletteEntries
            | 51 // ResizePalette
            | 52 // RealizePalette
            | 57 // SetArcDirection
            | 58 // SetMiterLimit
            | 70 // Comment
            | 82 // ExtCreateFontIndirectW
            | 93 // CreateMonoBrush
            | 94 // CreateDIBPatternBrushPt
            | 95 // ExtCreatePen
            | 98 // SetICMMode
    )
}
