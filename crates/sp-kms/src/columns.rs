//! A picture laid out in columns, as a Raspberry Pi's HEVC decoder writes it and its display
//! shows it (the kernel's `NV12_COL128` and `NV12_10_COL128`, DRM's NV12 and P030 with the
//! modifier `BROADCOM_SAND128`): the picture is cut into columns 128 bytes wide, and each
//! column's lines of brightness are followed by its lines of colour pairs, before the next
//! column starts. Nothing but that display reads it so, so whoever reads its pixels on the
//! processor (a still for a phone's page, a fade mixed by the painter) has it made plain
//! first.

/// Bytes across one column.
const ACROSS: usize = 128;

/// How a picture in columns is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Columns {
    /// Lines from one column's start to the next's.
    pub height: u32,
    /// Lines of brightness before a column's lines of colour pairs.
    pub chroma_line: u32,
    /// Ten bits a value, three values in four bytes (the two top bits unused), not eight
    /// bits a value in a byte.
    pub ten_bit: bool,
}

impl Columns {
    /// DRM's format for the picture: NV12, or P030.
    pub(crate) fn format(self) -> u32 {
        u32::from_le_bytes(if self.ten_bit { *b"P030" } else { *b"NV12" })
    }

    /// DRM's modifier for it: `DRM_FORMAT_MOD_BROADCOM_SAND128_COL_HEIGHT(height)`.
    pub(crate) fn modifier(self) -> u64 {
        (0x07 << 56) | (u64::from(self.height) << 8) | 4
    }

    /// Values across one column.
    fn values(self) -> usize {
        if self.ten_bit { ACROSS / 4 * 3 } else { ACROSS }
    }

    /// The bytes a picture `width` values wide takes.
    pub fn bytes(self, width: u32) -> usize {
        (width as usize).div_ceil(self.values()) * ACROSS * self.height as usize
    }

    /// Whether a picture of `size` laid out so lies within `len` bytes, its colour pairs after
    /// its lines of brightness in each column.
    fn holds(self, size: (u32, u32), len: usize) -> bool {
        let (width, height) = size;
        width > 0
            && height > 0
            && width.is_multiple_of(2)
            && height.is_multiple_of(2)
            && height <= self.chroma_line
            && self.chroma_line.checked_add(height / 2).is_some_and(|lines| lines <= self.height)
            && self.bytes(width) <= len
    }

    /// The picture of `size` in `bytes` as plain NV12 in `into`, eight bits a value (of ten,
    /// the top eight). False, with `into` as it was, when `bytes` does not hold such a
    /// picture.
    pub fn unpack(self, bytes: &[u8], size: (u32, u32), into: &mut Vec<u8>) -> bool {
        if !self.holds(size, bytes.len()) {
            return false;
        }
        let width = size.0 as usize;
        into.clear();
        into.resize(width * size.1 as usize * 3 / 2, 0);
        self.lines(bytes, size, |from, line, at, count| {
            self.eight_bits(from, &mut into[line * width + at..][..count]);
        });
        true
    }

    /// One line of the picture of `size` in `bytes`, plain, eight bits a value (of ten, the top
    /// eight): its brightness in `luma`, and in `pairs` the colour pairs that go with it, each as
    /// long as the picture is wide. For whoever needs a few of a picture's lines (a small still),
    /// without the whole picture made plain. False outside the picture, or when `bytes` does not
    /// hold it.
    ///
    /// `bytes` is memory the processor reads slowly, and as slowly for one byte as for many: each
    /// column's piece of the line is copied whole before it is looked at. (Read a value at a time,
    /// a still for a phone's page kept a Raspberry Pi's screens waiting for 50 to 90 ms.)
    pub fn line(self, bytes: &[u8], size: (u32, u32), y: u32, luma: &mut [u8], pairs: &mut [u8]) -> bool {
        let width = size.0 as usize;
        if y >= size.1 || luma.len() != width || pairs.len() != width || !self.holds(size, bytes.len()) {
            return false;
        }
        for (line, into) in [(y, luma), (self.chroma_line + y / 2, pairs)] {
            for (column, to) in into.chunks_mut(self.values()).enumerate() {
                let from = (column * self.height as usize + line as usize) * ACROSS;
                let mut near = [0; ACROSS];
                near.copy_from_slice(&bytes[from..][..ACROSS]);
                self.eight_bits(&near, to);
            }
        }
        true
    }

    /// The first values of a column's line, eight bits a value (of ten, the top eight).
    fn eight_bits(self, from: &[u8], to: &mut [u8]) {
        if self.ten_bit {
            for (three, word) in to.chunks_mut(3).zip(from.as_chunks::<4>().0) {
                let word = u32::from_le_bytes(*word);
                for (value, shift) in three.iter_mut().zip([2, 12, 22]) {
                    *value = (word >> shift) as u8;
                }
            }
        } else {
            to.copy_from_slice(&from[..to.len()]);
        }
    }

    /// [`Columns::unpack`] for a picture of ten bits a value, each value whole, in sixteen bits. False
    /// for a picture of eight bits, or one `bytes` does not hold.
    pub fn unpack_wide(self, bytes: &[u8], size: (u32, u32), into: &mut Vec<u16>) -> bool {
        if !self.ten_bit || !self.holds(size, bytes.len()) {
            return false;
        }
        let width = size.0 as usize;
        into.clear();
        into.resize(width * size.1 as usize * 3 / 2, 0);
        self.lines(bytes, size, |from, line, at, count| {
            let to = &mut into[line * width + at..][..count];
            for (three, word) in to.chunks_mut(3).zip(from.as_chunks::<4>().0) {
                let word = u32::from_le_bytes(*word);
                for (value, shift) in three.iter_mut().zip([0, 10, 20]) {
                    *value = ((word >> shift) & 0x3ff) as u16;
                }
            }
        });
        true
    }

    /// Calls `each` for every piece of every line of the picture that lies in one column: the
    /// column's bytes from the piece's start to the column's edge, which line of the plain
    /// picture it is of (the lines of brightness, then the lines of colour pairs), at which
    /// value of that line it starts, and how many values of it are the picture's. (`holds`
    /// was asked first.)
    fn lines(self, bytes: &[u8], size: (u32, u32), mut each: impl FnMut(&[u8], usize, usize, usize)) {
        let (width, height) = (size.0 as usize, size.1 as usize);
        let (values, column_bytes) = (self.values(), ACROSS * self.height as usize);
        for (column, from) in bytes.chunks_exact(column_bytes).take(width.div_ceil(values)).enumerate() {
            let at = column * values;
            let count = (width - at).min(values);
            for line in 0..height + height / 2 {
                let source = if line < height { line } else { self.chroma_line as usize + line - height };
                each(&from[source * ACROSS..][..ACROSS], line, at, count);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture in columns whose every value says where it is: brightness `x + 3 * y`, and
    /// colour pairs `x + 5 * y` (for the pair's line `y`), in ten bits or the low eight.
    fn picture(columns: Columns, size: (u32, u32)) -> Vec<u8> {
        let mut bytes = vec![0xaa; columns.bytes(size.0)];
        let values = columns.values();
        let mut put = |x: usize, line: usize, value: u32| {
            let from = (x / values) * ACROSS * columns.height as usize + line * ACROSS;
            if columns.ten_bit {
                let at = from + (x % values) / 3 * 4;
                let mut word = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
                let shift = 10 * ((x % values) % 3) as u32;
                word = (word & !(0x3ff << shift)) | ((value & 0x3ff) << shift);
                bytes[at..at + 4].copy_from_slice(&word.to_le_bytes());
            } else {
                bytes[from + x % values] = value as u8;
            }
        };
        for y in 0..size.1 as usize {
            for x in 0..size.0 as usize {
                put(x, y, (x + 3 * y) as u32);
                if y % 2 == 0 {
                    put(x, columns.chroma_line as usize + y / 2, (x + 5 * (y / 2)) as u32);
                }
            }
        }
        bytes
    }

    #[test]
    fn a_picture_in_columns_is_made_plain() {
        // 300 wide: two whole columns and part of a third; 20 lines decoded 24 tall.
        let columns = Columns { height: 40, chroma_line: 24, ten_bit: false };
        let size = (300, 20);
        let bytes = picture(columns, size);
        assert_eq!(bytes.len(), 3 * 128 * 40);
        let mut plain = vec![7; 3];
        assert!(columns.unpack(&bytes, size, &mut plain));
        assert_eq!(plain.len(), 300 * 20 * 3 / 2);
        for y in 0..20 {
            for x in 0..300 {
                assert_eq!(plain[y * 300 + x], (x + 3 * y) as u8, "brightness at {x}, {y}");
            }
        }
        for y in 0..10 {
            for x in 0..300 {
                assert_eq!(plain[300 * 20 + y * 300 + x], (x + 5 * y) as u8, "colour at {x}, {y}");
            }
        }
        let mut wide = Vec::new();
        assert!(!columns.unpack_wide(&bytes, size, &mut wide), "not a picture of ten bits");
    }

    #[test]
    fn a_picture_of_ten_bits_is_made_plain_whole_or_by_its_top_eight() {
        // 200 wide: two whole columns of 96 values and eight of a third (two words and two
        // values of a word).
        let columns = Columns { height: 16, chroma_line: 8, ten_bit: true };
        let size = (200, 8);
        let bytes = picture(columns, size);
        assert_eq!(bytes.len(), 3 * 128 * 16);
        let (mut wide, mut plain) = (Vec::new(), Vec::new());
        assert!(columns.unpack_wide(&bytes, size, &mut wide) && columns.unpack(&bytes, size, &mut plain));
        for y in 0..8 {
            for x in 0..200 {
                assert_eq!(wide[y * 200 + x], (x + 3 * y) as u16, "brightness at {x}, {y}");
                assert_eq!(plain[y * 200 + x], ((x + 3 * y) >> 2) as u8);
            }
        }
        for y in 0..4 {
            for x in 0..200 {
                assert_eq!(wide[200 * 8 + y * 200 + x], (x + 5 * y) as u16, "colour at {x}, {y}");
            }
        }
    }

    #[test]
    fn a_line_of_a_picture_in_columns_is_the_line_of_the_plain_one() {
        let eight = (Columns { height: 40, chroma_line: 24, ten_bit: false }, (300, 20));
        let ten = (Columns { height: 16, chroma_line: 8, ten_bit: true }, (200, 8));
        for (columns, size) in [eight, ten] {
            let (bytes, mut plain, width) = (picture(columns, size), Vec::new(), size.0 as usize);
            assert!(columns.unpack(&bytes, size, &mut plain));
            let (brightness, colours) = plain.split_at(width * size.1 as usize);
            let (mut luma, mut pairs) = (vec![0; width], vec![0; width]);
            for y in 0..size.1 {
                assert!(columns.line(&bytes, size, y, &mut luma, &mut pairs));
                assert_eq!(luma, brightness[y as usize * width..][..width], "brightness of line {y}");
                assert_eq!(pairs, colours[y as usize / 2 * width..][..width], "colours of line {y}");
            }
            assert!(!columns.line(&bytes, size, size.1, &mut luma, &mut pairs), "below the picture");
            assert!(!columns.line(&bytes, size, 0, &mut luma[1..], &mut pairs), "too little room");
            assert!(!columns.line(&bytes[1..], size, 0, &mut luma, &mut pairs), "cut short");
        }
    }

    #[test]
    fn a_picture_the_bytes_do_not_hold_is_refused() {
        let columns = Columns { height: 40, chroma_line: 24, ten_bit: false };
        let bytes = vec![0; 3 * 128 * 40];
        let mut plain = vec![1, 2, 3];
        assert!(!columns.unpack(&bytes[..bytes.len() - 1], (300, 20), &mut plain), "cut short");
        assert!(!columns.unpack(&bytes, (400, 20), &mut plain), "a fourth column");
        assert!(!columns.unpack(&bytes, (300, 26), &mut plain), "taller than its lines of brightness");
        assert!(!columns.unpack(&bytes, (300, 21), &mut plain) && !columns.unpack(&bytes, (0, 20), &mut plain));
        let tight = Columns { height: 33, chroma_line: 24, ten_bit: false };
        assert!(!tight.unpack(&bytes, (300, 20), &mut plain), "its colour pairs run past the column");
        assert_eq!(plain, [1, 2, 3]);
        assert_eq!(columns.modifier(), 0x0700_0000_0000_2804);
        assert_eq!(Columns { ten_bit: true, ..columns }.format(), 0x3033_3050);
    }
}
