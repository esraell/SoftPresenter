//! A small picture that stands before a line in place of its dot.
//!
//! It is kept in the line's own look, not in a file beside the song: it goes along by itself wherever the
//! words go (a copy, Undo, a pack, a room's screens), and a version that knows nothing of it shows the dot.
//! So it is small: a picture before a line is drawn about as high as its letters.
//!
//! Saved as letters: its width and height, a byte each, then its pixels (red, green, blue and how solid,
//! a byte each, row by row), packed (zlib), as base64.

use std::io::{Read as _, Write as _};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The longest side of one, in dots.
pub const MOST_SIDE: u32 = 96;
/// The most letters one is saved as.
pub const MOST_LETTERS: usize = 6_000;
/// The most letters all of a slide's are saved as. (A room's message, of 1 MiB at the most, holds a slide
/// and the one after it.)
pub const MOST_LETTERS_TOGETHER: usize = 128 * 1024;

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// A small picture before a line. It holds the letters it is saved as, which its copies share, and no
/// pixels: a song may have thousands of such lines.
#[derive(Clone, PartialEq, Eq)]
pub struct MarkPicture(Arc<Inside>);

#[derive(PartialEq, Eq)]
struct Inside {
    width: u32,
    height: u32,
    saved: String,
}

impl std::fmt::Debug for MarkPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MarkPicture({}x{})", self.0.width, self.0.height)
    }
}

impl MarkPicture {
    /// One of these pixels: red, green, blue and how solid, row by row. `None` when it is larger than
    /// one may be, as it is or as it is saved.
    pub fn new(width: u32, height: u32, pixels: &[u8]) -> Option<MarkPicture> {
        if !fits(width, height, pixels) {
            return None;
        }
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        packed.write_all(&[width as u8, height as u8]).ok()?;
        packed.write_all(pixels).ok()?;
        let saved = to_letters(&packed.finish().ok()?);
        (saved.len() <= MOST_LETTERS).then(|| MarkPicture(Arc::new(Inside { width, height, saved })))
    }

    /// One as it was saved, with those letters: they are unpacked to see that they are a picture, and
    /// never packed anew. `None` for letters that are none, or say another size than they hold.
    fn from_saved(saved: &str) -> Option<MarkPicture> {
        let ([width, height], pixels) = unpacked(saved)?;
        fits(width, height, &pixels).then(|| MarkPicture(Arc::new(Inside { width, height, saved: saved.to_owned() })))
    }

    pub fn width(&self) -> u32 {
        self.0.width
    }

    pub fn height(&self) -> u32 {
        self.0.height
    }

    /// Red, green, blue and how solid, a byte each, row by row: unpacked each time it is asked.
    pub fn pixels(&self) -> Vec<u8> {
        unpacked(&self.0.saved).map(|(_, pixels)| pixels).unwrap_or_default()
    }

    /// The letters it is saved as: those of another picture are others.
    pub fn saved(&self) -> &str {
        &self.0.saved
    }
}

impl Serialize for MarkPicture {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(self.saved())
    }
}

/// Reads one with care: anything that is none leaves the line its dot, and the file it is in whole.
pub(crate) fn read<'de, D: Deserializer<'de>>(from: D) -> Result<Option<MarkPicture>, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(value.as_str().and_then(MarkPicture::from_saved))
}

/// Whether these are the pixels of a picture of that size, and it is no larger than one may be.
fn fits(width: u32, height: u32, pixels: &[u8]) -> bool {
    let sides = 1..=MOST_SIDE;
    sides.contains(&width) && sides.contains(&height) && pixels.len() == (width * height * 4) as usize
}

/// The size and the pixels in the letters of a saved one, as they say them.
fn unpacked(saved: &str) -> Option<([u32; 2], Vec<u8>)> {
    if saved.len() > MOST_LETTERS {
        return None;
    }
    let packed = from_letters(saved)?;
    // (Never more than the largest one, whatever it would unpack to.)
    let most = 2 + u64::from(MOST_SIDE * MOST_SIDE * 4);
    let mut plain = Vec::new();
    flate2::read::ZlibDecoder::new(&packed[..]).take(most + 1).read_to_end(&mut plain).ok()?;
    let [width, height] = *plain.first_chunk()?;
    plain.drain(..2);
    Some(([width.into(), height.into()], plain))
}

fn to_letters(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let at = |place: usize| u32::from(chunk.get(place).copied().unwrap_or(0));
        let three = at(0) << 16 | at(1) << 8 | at(2);
        for place in 0..4 {
            let letter = LETTERS[(three >> (18 - 6 * place) & 63) as usize];
            out.push(if place <= chunk.len() { char::from(letter) } else { '=' });
        }
    }
    out
}

fn from_letters(letters: &str) -> Option<Vec<u8>> {
    let letters = letters.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(letters.len() * 3 / 4);
    for chunk in letters.chunks(4) {
        let mut four = 0;
        for place in 0..4 {
            let value = chunk.get(place).map_or(Some(0), |own| LETTERS.iter().position(|letter| letter == own))?;
            four = four << 6 | value as u32;
        }
        out.extend_from_slice(&four.to_be_bytes()[1..chunk.len().max(1)]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ParagraphStyle;

    fn checked(side: u32) -> MarkPicture {
        let dots = (0..side * side).flat_map(|at| if at % 3 == 0 { [200, 10, 30, 255] } else { [0; 4] });
        MarkPicture::new(side, side, &dots.collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn a_picture_before_a_line_is_saved_with_it_and_read_back() {
        for side in [1, 2, 3, 15, 96] {
            let own = ParagraphStyle { marker_picture: Some(checked(side)), ..Default::default() };
            let saved = serde_json::to_string(&own).unwrap();
            assert_eq!(serde_json::from_str::<ParagraphStyle>(&saved).unwrap(), own, "{side}");
        }
        assert_eq!(serde_json::to_string(&ParagraphStyle::default()).unwrap(), "{}");
        for bytes in [&b""[..], b"a", b"ab", b"abc", b"abcd"] {
            assert_eq!(from_letters(&to_letters(bytes)).unwrap(), bytes);
        }
    }

    /// Whatever packed it: reading a song packs nothing, and saving it again changes nothing.
    #[test]
    fn a_saved_picture_keeps_the_letters_it_came_with() {
        let own = checked(96);
        let plain = [&[96, 96][..], &own.pixels()].concat();
        let mut others = 0;
        for level in 1..=9 {
            let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(level));
            packed.write_all(&plain).unwrap();
            let line = format!("{{\"marker_picture\":\"{}\"}}", to_letters(&packed.finish().unwrap()));
            let read: ParagraphStyle = serde_json::from_str(&line).unwrap();
            assert_eq!(serde_json::to_string(&read).unwrap(), line, "{level}");
            let read = read.marker_picture.unwrap();
            assert_eq!((read.width(), read.height(), read.pixels()), (96, 96, own.pixels()), "{level}");
            others += usize::from(read != own);
        }
        assert!(others > 0, "some of them were packed otherwise");
    }

    #[test]
    fn letters_that_are_no_picture_leave_the_line_its_dot() {
        let packed = |plain: &[u8]| {
            let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
            packed.write_all(plain).unwrap();
            to_letters(&packed.finish().unwrap())
        };
        let huge = packed(&vec![0; 4_000_000]);
        assert!(huge.len() <= MOST_LETTERS, "short, and long once unpacked: {}", huge.len());
        let mut large = vec![97, 1];
        large.resize(2 + 97 * 4, 9);
        for saved in [
            String::new(),
            "?".to_owned(),
            "AAAA".to_owned(),
            "A".repeat(MOST_LETTERS + 1),
            packed(&[]),
            packed(&[1]),
            packed(&[0, 0]),
            packed(&[2, 2, 1, 1, 1, 1]),
            packed(&large),
            huge,
        ] {
            let line = format!("{{\"indent\":5.0,\"marker_picture\":\"{saved}\"}}");
            let own: ParagraphStyle = serde_json::from_str(&line).unwrap();
            assert_eq!((own.indent, own.marker_picture), (Some(5.0), None), "{saved:.20}");
        }
        for other in ["7", "null", "{\"a\":[1]}"] {
            let own: ParagraphStyle = serde_json::from_str(&format!("{{\"marker_picture\":{other}}}")).unwrap();
            assert_eq!(own, ParagraphStyle::default());
        }
    }

    #[test]
    fn one_too_large_is_none() {
        assert!(MarkPicture::new(97, 1, &[0; 97 * 4]).is_none());
        assert!(MarkPicture::new(0, 1, &[]).is_none());
        assert!(MarkPicture::new(2, 2, &[0; 15]).is_none());
        // One of noise, which can't be packed.
        let mut now = 1_u32;
        let mut noise = || {
            now = now.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (now >> 24) as u8
        };
        assert!(MarkPicture::new(96, 96, &(0..96 * 96 * 4).map(|_| noise()).collect::<Vec<_>>()).is_none());
    }
}
