//! The bitmaps in old Windows pictures: a head, a table of colours, and rows of dots from the lowest up.

use super::{Why, i32_at, u16_at, u32_at};

/// Red, green, blue and how solid, a byte each, row by row from the top.
#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub dots: Vec<u8>,
}

impl std::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Bitmap({} x {})", self.width, self.height)
    }
}

/// Where the parts of a bitmap are, and what its head says of it.
pub(super) struct Head {
    pub width: u32,
    pub height: u32,
    from_the_top: bool,
    bits: u16,
    /// Its colours, for one of few: blue, green, red and nothing.
    colours: std::ops::Range<usize>,
    /// How long head and colours are together: a packed one's dots come next.
    pub length: usize,
}

impl Head {
    pub fn read(bytes: &[u8]) -> Result<Head, Why> {
        let size = u32_at(bytes, 0).ok_or(Why::Damaged)? as usize;
        // (The first ones, of 12 bytes, are older than these files.)
        if !(40..=124).contains(&size) || bytes.len() < size {
            return Err(Why::Damaged);
        }
        let word = |from: usize| u32_at(bytes, from).ok_or(Why::Damaged);
        let (width, height) = (i32_at(bytes, 4).ok_or(Why::Damaged)?, i32_at(bytes, 8).ok_or(Why::Damaged)?);
        let bits = u16_at(bytes, 14).ok_or(Why::Damaged)?;
        let packing = word(16)?;
        if packing != 0 || !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32) {
            return Err(Why::Bits { bits, packing });
        }
        let width = u32::try_from(width).ok().filter(|wide| *wide > 0).ok_or(Why::Damaged)?;
        if height == 0 {
            return Err(Why::Damaged);
        }
        // (None said is all there can be. One of many colours may name some too, for screens of few.)
        let named = word(32)? as usize;
        let most = if bits <= 8 { 1_usize << bits } else { 0 };
        let colours = match named {
            0 => most,
            _ if bits <= 8 && named > most => return Err(Why::Damaged),
            _ => named,
        };
        let length = colours.checked_mul(4).and_then(|long| long.checked_add(size)).ok_or(Why::Damaged)?;
        if length > bytes.len() {
            return Err(Why::Damaged);
        }
        let (height, from_the_top) = (height.unsigned_abs(), height < 0);
        Ok(Head { width, height, from_the_top, bits, colours: size..length, length })
    }

    /// How much of its box, across, a bitmap fills of which this part is wanted (left, top, wide, high):
    /// some ask for a few dots more across than there are, and have nothing there. `None` for less than
    /// the whole bitmap.
    pub fn fills(&self, [left, top, wide, high]: [i64; 4]) -> Option<f64> {
        let whole = [left, top, high] == [0, 0, i64::from(self.height)] && wide >= i64::from(self.width);
        whole.then(|| f64::from(self.width) / wide as f64)
    }

    pub fn dots(&self) -> usize {
        (self.width as usize).saturating_mul(self.height as usize)
    }

    /// The bitmap of this head, whose bytes start with it; `rows` are its dots.
    pub fn bitmap(&self, bytes: &[u8], rows: &[u8]) -> Result<Bitmap, Why> {
        let (width, height, bits) = (self.width as usize, self.height as usize, usize::from(self.bits));
        // (Each row fills whole groups of four bytes.)
        let long = width.checked_mul(bits).ok_or(Why::Damaged)?.div_ceil(32) * 4;
        let all = long.checked_mul(height).and_then(|all| rows.get(..all)).ok_or(Why::Damaged)?;
        let colours: Vec<[u8; 4]> =
            bytes[self.colours.clone()].as_chunks::<4>().0.iter().map(|c| [c[2], c[1], c[0], 255]).collect();
        let named = |at: u8| colours.get(usize::from(at)).copied().unwrap_or([0, 0, 0, 255]);
        let five = |of: u16| ((of & 31) * 255 / 31) as u8;
        let mut dots = Vec::with_capacity(width * height * 4);
        let mut add = |row: &[u8]| {
            for at in 0..width {
                dots.extend_from_slice(&match bits {
                    1 => named(row[at / 8] >> (7 - at % 8) & 1),
                    4 => named(row[at / 2] >> (4 - at % 2 * 4) & 15),
                    8 => named(row[at]),
                    16 => {
                        let of = u16::from_le_bytes([row[at * 2], row[at * 2 + 1]]);
                        [five(of >> 10), five(of >> 5), five(of), 255]
                    }
                    // (The fourth byte of one of 32 bits means nothing here.)
                    _ => {
                        let from = at * bits / 8;
                        [row[from + 2], row[from + 1], row[from], 255]
                    }
                });
            }
        };
        match self.from_the_top {
            true => all.chunks_exact(long).for_each(&mut add),
            false => all.chunks_exact(long).rev().for_each(&mut add),
        }
        Ok(Bitmap { width: self.width, height: self.height, dots })
    }
}

impl Bitmap {
    /// This one over a mask: where the mask is `hole` (0 for black, 255 for white), its own dots; where it
    /// is the other of the two and this is `hole`, what is behind shows. `None` where the two would mix
    /// with what is behind in another way.
    pub(super) fn through(mut self, mask: &Bitmap, hole: u8) -> Option<Bitmap> {
        if [self.width, self.height] != [mask.width, mask.height] {
            return None;
        }
        for (dot, mask) in self.dots.as_chunks_mut::<4>().0.iter_mut().zip(mask.dots.as_chunks::<4>().0) {
            if mask[..3] == [hole; 3] {
                continue;
            }
            if mask[..3] != [255 - hole; 3] || dot[..3] != [hole; 3] {
                return None;
            }
            *dot = [0; 4];
        }
        Some(self)
    }

    /// The part from this place (from the left, from the top), so wide and so high; `None` where it isn't
    /// all in the bitmap.
    pub(super) fn part(&self, [left, top, wide, high]: [i64; 4]) -> Option<Bitmap> {
        let [left, top, wide, high] = [left, top, wide, high].map(|side| u32::try_from(side).ok());
        let (left, top, wide, high) = (left?, top?, wide?, high?);
        let inside = left.checked_add(wide)? <= self.width && top.checked_add(high)? <= self.height;
        if !inside || wide == 0 || high == 0 {
            return None;
        }
        let from = left as usize * 4;
        let rows = self.dots.chunks_exact(self.width as usize * 4).skip(top as usize).take(high as usize);
        let dots = rows.flat_map(|row| &row[from..from + wide as usize * 4]).copied().collect();
        Some(Bitmap { width: wide, height: high, dots })
    }

    pub(super) fn mirror(&mut self, across: bool, down: bool) {
        let long = self.width as usize * 4;
        if across {
            for row in self.dots.chunks_exact_mut(long) {
                row.as_chunks_mut::<4>().0.reverse();
            }
        }
        if down {
            let rows = self.height as usize;
            for at in 0..rows / 2 {
                let (above, below) = self.dots.split_at_mut((rows - 1 - at) * long);
                above[at * long..][..long].swap_with_slice(&mut below[..long]);
            }
        }
    }
}
