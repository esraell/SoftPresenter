use std::sync::{Arc, Mutex, PoisonError, Weak};

use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

/// A decoded picture, ready to draw. Cheap to clone: the pixels are shared.
#[derive(Clone)]
pub struct Picture {
    pub(crate) image: ImageData,
}

/// The order of the four bytes of a pixel: red first, or blue first (as the system's video
/// player decodes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelOrder {
    Rgba,
    Bgra,
}

impl PixelOrder {
    pub(crate) fn format(self) -> ImageFormat {
        match self {
            PixelOrder::Rgba => ImageFormat::Rgba8,
            PixelOrder::Bgra => ImageFormat::Bgra8,
        }
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}x{})", self.image.width, self.image.height)
    }
}

impl Picture {
    /// True when both are the same picture: the same pixels, shared (a moving picture is the
    /// same picture whatever pixels it has been sent).
    pub fn same_as(&self, other: &Picture) -> bool {
        self.image.data.id() == other.image.data.id()
    }

    /// Makes a picture from rows of RGBA pixels with straight (not premultiplied) alpha.
    /// Returns `None` if either side is zero or the pixel count does not match the size.
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Picture> {
        Picture::from_pixels(width, height, rgba, ImageFormat::Rgba8)
    }

    fn from_pixels(width: u32, height: u32, pixels: Vec<u8>, format: ImageFormat) -> Option<Picture> {
        let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if width == 0 || height == 0 || pixels.len() != expected {
            return None;
        }
        let data = Blob::new(Arc::new(pixels));
        Some(Picture { image: ImageData { data, format, alpha_type: ImageAlphaType::Alpha, width, height } })
    }

    /// Makes a picture by copying rows of four-byte pixels, each row starting `bytes_per_row`
    /// after the last (which may be more than its pixels fill), in either order of bytes. The
    /// colours are copied as they are, not put in another order: the GPU reads either. With
    /// `opaque`, the copy is opaque whatever the fourth bytes say; otherwise they are its
    /// straight alpha. Returns `None` if either side is zero or there are too few bytes.
    pub fn from_rows(
        width: u32,
        height: u32,
        rows: &[u8],
        bytes_per_row: usize,
        order: PixelOrder,
        opaque: bool,
    ) -> Option<Picture> {
        let row = (width as usize).checked_mul(4)?;
        if !rows_hold(width, height, rows.len(), bytes_per_row) {
            return None;
        }
        let mut pixels = Vec::with_capacity(row.checked_mul(height as usize)?);
        if bytes_per_row == row && !opaque {
            pixels.extend_from_slice(&rows[..row * height as usize]);
        } else {
            for line in rows.chunks(bytes_per_row).take(height as usize) {
                pixels.extend_from_slice(&line[..row]);
            }
        }
        if opaque {
            let alpha = u32::from_ne_bytes([0, 0, 0, 255]);
            for pixel in pixels.as_chunks_mut::<4>().0 {
                *pixel = (u32::from_ne_bytes(*pixel) | alpha).to_ne_bytes();
            }
        }
        Picture::from_pixels(width, height, pixels, order.format())
    }

    /// True when both are the same picture (not merely alike).
    pub fn same(&self, other: &Picture) -> bool {
        self.image.data.id() == other.image.data.id()
    }

    /// A copy no larger than `max_side` on its longer side, each pixel the average of those it
    /// covers. A picture already small enough is handed back as it is (its pixels shared).
    pub fn shrunk(&self, max_side: u32) -> Picture {
        let (w, h) = (self.image.width, self.image.height);
        if w.max(h) <= max_side || max_side == 0 {
            return self.clone();
        }
        let scale = f64::from(max_side) / f64::from(w.max(h));
        let (nw, nh) = (((f64::from(w) * scale).round() as u32).max(1), ((f64::from(h) * scale).round() as u32).max(1));
        let source = self.image.data.data();
        let mut out = Vec::with_capacity((nw * nh * 4) as usize);
        for y in 0..nh {
            let (y0, y1) = (y * h / nh, ((y + 1) * h / nh).max(y * h / nh + 1));
            for x in 0..nw {
                let (x0, x1) = (x * w / nw, ((x + 1) * w / nw).max(x * w / nw + 1));
                let mut sum = [0u32; 4];
                for sy in y0..y1 {
                    let row = (sy * w) as usize * 4;
                    for sx in x0..x1 {
                        let at = row + sx as usize * 4;
                        for (total, value) in sum.iter_mut().zip(&source[at..at + 4]) {
                            *total += u32::from(*value);
                        }
                    }
                }
                let count = (y1 - y0) * (x1 - x0);
                out.extend(sum.map(|total| ((total + count / 2) / count) as u8));
            }
        }
        // Each channel is averaged where it stands, so the copy's bytes are in the same order.
        Picture::from_pixels(nw, nh, out, self.image.format).unwrap_or_else(|| self.clone())
    }

    /// The pixels, four bytes each, row after row, in the picture's own order of bytes.
    pub fn pixels(&self) -> &[u8] {
        self.image.data.data()
    }

    /// Whether a pixel's four bytes have blue first (red first otherwise).
    pub fn blue_first(&self) -> bool {
        self.image.format == ImageFormat::Bgra8
    }

    pub fn width(&self) -> u32 {
        self.image.width
    }

    pub fn height(&self) -> u32 {
        self.image.height
    }
}

/// Some of a block of clear pixels that many pictures share: as many bytes as one of them has.
struct ClearPixels {
    zeros: Arc<Vec<u8>>,
    len: usize,
}

impl AsRef<[u8]> for ClearPixels {
    fn as_ref(&self) -> &[u8] {
        &self.zeros[..self.len]
    }
}

/// The pixels of a picture of that size that is clear all over, for a picture whose real pixels
/// are in a texture (a [`MovingPicture`](crate::MovingPicture)): four zero bytes a pixel, as a
/// picture must have, so that whatever reads them (a renderer that doesn't have the texture)
/// reads a clear picture of the right size. Each call gives pixels with a name of their own
/// (the renderer tells pictures apart, and finds a picture's texture, by that name, never by
/// the bytes), and nothing else holds them. The bytes themselves are shared: every clear
/// picture alive reads from one block as long as the largest of them, where each having its own
/// took 33 MB for a 3840 x 2160 texture and 59 MB for a 5120 x 2880 one. `None` when the size
/// is more than memory can count.
pub(crate) fn clear_pixels(width: u32, height: u32) -> Option<Blob<u8>> {
    // The block the last call used, for as long as any picture reads from it.
    static SHARED: Mutex<Weak<Vec<u8>>> = Mutex::new(Weak::new());
    let len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    let zeros = match shared.upgrade().filter(|zeros| zeros.len() >= len) {
        Some(zeros) => zeros,
        // None yet, or too short: a longer one, which the next pictures share. The shorter
        // one goes with the last picture that reads from it.
        None => {
            let zeros = Arc::new(vec![0u8; len]);
            *shared = Arc::downgrade(&zeros);
            zeros
        }
    };
    Some(Blob::new(Arc::new(ClearPixels { zeros, len })))
}

/// True when `len` bytes hold `height` rows of `width` four-byte pixels, each row starting
/// `bytes_per_row` after the last, and neither side is zero.
pub(crate) fn rows_hold(width: u32, height: u32, len: usize, bytes_per_row: usize) -> bool {
    let needed = (|| {
        let row = (width as usize).checked_mul(4)?;
        if width == 0 || height == 0 || bytes_per_row < row {
            return None;
        }
        bytes_per_row.checked_mul(height as usize - 1)?.checked_add(row)
    })();
    needed.is_some_and(|needed| len >= needed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_and_pixel_count_must_agree() {
        assert!(Picture::from_rgba(2, 2, vec![0; 16]).is_some());
        assert!(Picture::from_rgba(2, 2, vec![0; 15]).is_none());
        assert!(Picture::from_rgba(0, 2, vec![]).is_none());
        assert!(Picture::from_rgba(2, 0, vec![]).is_none());
        let p = Picture::from_rgba(3, 1, vec![0; 12]).unwrap();
        assert_eq!((p.width(), p.height()), (3, 1));
    }

    /// The stand-in pixels of textures kept on the GPU: each its own picture, of its own size,
    /// all reading one block of memory. (The one test that asks for them here: the block is
    /// shared by the whole process, and another test asking meanwhile would change which.)
    #[test]
    fn clear_pixels_are_shared_but_each_is_its_own_picture() {
        // A 3840 x 2160 texture's: the whole 33 MB, clear.
        let (w, h) = (3840u32, 2160u32);
        let first = clear_pixels(w, h).unwrap();
        assert_eq!(first.len(), w as usize * h as usize * 4);
        assert!(first.data().iter().all(|byte| *byte == 0));
        // Nine more (a fade's two sides on four windows, and a video): no more memory, since
        // each reads the very bytes the first does, and each a picture of its own.
        let more: Vec<_> = (0..9).map(|_| clear_pixels(w, h).unwrap()).collect();
        let mut names = vec![first.id()];
        for clear in &more {
            assert_eq!(clear.len(), first.len());
            assert_eq!(clear.data().as_ptr(), first.data().as_ptr(), "the same memory");
            assert!(!names.contains(&clear.id()), "a name of its own");
            names.push(clear.id());
            // The painter lets a texture go by counting who holds its picture: only this.
            assert_eq!(clear.strong_count(), 1);
        }
        assert_eq!(first.strong_count(), 1);
        // A smaller one reads the start of the same block, and is as long as its own size.
        let small = clear_pixels(8, 4).unwrap();
        assert_eq!(small.len(), 8 * 4 * 4);
        assert_eq!(small.data().as_ptr(), first.data().as_ptr());
        assert_ne!(small.id(), first.id());
        // A larger one (5120 x 2880) has a longer block, which those after it share; the
        // ones made before go on reading theirs.
        let large = clear_pixels(5120, 2880).unwrap();
        assert_eq!(large.len(), 5120 * 2880 * 4);
        assert!(large.data().iter().all(|byte| *byte == 0));
        assert_ne!(large.data().as_ptr(), first.data().as_ptr());
        let after = clear_pixels(w, h).unwrap();
        assert_eq!(after.data().as_ptr(), large.data().as_ptr());
        assert_eq!(after.len(), first.len());
        assert_eq!(first.data().as_ptr(), more[0].data().as_ptr());
        // With every picture gone the block goes too: the next is made anew, and clear.
        drop((first, more, small, large, after));
        let again = clear_pixels(2, 2).unwrap();
        assert_eq!(again.data(), [0u8; 16]);
        // A size of nothing (the painter never asks for one) has no pixels, and one too large
        // to count is refused.
        assert_eq!(clear_pixels(0, 4).unwrap().len(), 0);
        if usize::BITS == 32 {
            assert!(clear_pixels(u32::MAX, u32::MAX).is_none());
        }
    }

    #[test]
    fn rows_are_copied_without_their_padding_in_the_order_they_came() {
        // Two pixels a row, two rows, three bytes of padding after the first row.
        let rows = [1, 2, 3, 0, 4, 5, 6, 77, 99, 99, 99, 7, 8, 9, 0, 10, 11, 12, 200];
        let opaque = Picture::from_rows(2, 2, &rows, 11, PixelOrder::Bgra, true).unwrap();
        assert_eq!(opaque.image.format, ImageFormat::Bgra8);
        assert_eq!(opaque.image.data.data(), [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255]);
        let clear = Picture::from_rows(2, 2, &rows, 11, PixelOrder::Rgba, false).unwrap();
        assert_eq!(clear.image.format, ImageFormat::Rgba8);
        assert_eq!(clear.image.data.data(), [1, 2, 3, 0, 4, 5, 6, 77, 7, 8, 9, 0, 10, 11, 12, 200]);
        // Rows with no padding, taken whole.
        let tight = Picture::from_rows(1, 2, &[1, 2, 3, 4, 5, 6, 7, 8], 4, PixelOrder::Rgba, false).unwrap();
        assert_eq!(tight.image.data.data(), [1, 2, 3, 4, 5, 6, 7, 8]);
        // Too few bytes, rows closer together than their pixels, or no size: no picture.
        assert!(Picture::from_rows(2, 2, &rows[..18], 11, PixelOrder::Bgra, true).is_none());
        assert!(Picture::from_rows(2, 2, &rows, 7, PixelOrder::Bgra, true).is_none());
        assert!(Picture::from_rows(0, 2, &rows, 11, PixelOrder::Bgra, true).is_none());
        assert!(Picture::from_rows(2, 0, &rows, 11, PixelOrder::Bgra, true).is_none());
    }

    #[test]
    fn a_shrunk_copy_keeps_the_order_of_its_bytes() {
        let rows: Vec<u8> = [[10, 20, 30, 255], [30, 40, 50, 255]].concat().repeat(2);
        let picture = Picture::from_rows(4, 1, &rows, 16, PixelOrder::Bgra, true).unwrap();
        let small = picture.shrunk(2);
        assert_eq!(small.image.format, ImageFormat::Bgra8);
        assert_eq!(small.image.data.data(), [20, 30, 40, 255, 20, 30, 40, 255]);
    }

    #[test]
    fn a_shrunk_copy_keeps_the_shape_and_averages_the_pixels() {
        // Four pixels across, two down: black and white columns, which average to grey.
        let rgba: Vec<u8> =
            (0..8).flat_map(|i| if i % 2 == 0 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }).collect();
        let picture = Picture::from_rgba(4, 2, rgba).unwrap();
        let small = picture.shrunk(2);
        assert_eq!((small.width(), small.height()), (2, 1));
        assert_eq!(&small.image.data.data()[..4], &[128, 128, 128, 255]);
        // Small enough already: the same pixels, not a copy.
        assert!(picture.shrunk(10).same(&picture));
    }
}
