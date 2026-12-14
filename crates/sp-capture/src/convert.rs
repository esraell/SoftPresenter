//! Capture pixel layouts and CPU pixels for diagnostics and RGB fallback.

/// How a device's luma and chroma become colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matrix {
    /// Standard definition's (BT.601).
    Bt601,
    /// High definition's (BT.709).
    Bt709,
}

impl Matrix {
    /// The matrix a picture of this height has when its device doesn't say: high definition's
    /// from 720 rows up.
    pub fn for_height(height: u32) -> Matrix {
        if height >= 720 { Matrix::Bt709 } else { Matrix::Bt601 }
    }

    /// Red from Cr, green from Cb and from Cr, blue from Cb, each in 256ths.
    fn parts(self, full_range: bool) -> [i32; 4] {
        match (self, full_range) {
            (Matrix::Bt601, false) => [409, 100, 208, 516],
            (Matrix::Bt709, false) => [459, 55, 136, 541],
            (Matrix::Bt601, true) => [359, 88, 183, 454],
            (Matrix::Bt709, true) => [403, 48, 120, 475],
        }
    }
}

/// A device's pixels as it gives them, borrowed for one call.
#[derive(Clone, Copy, Debug)]
pub enum Pixels<'a> {
    /// Two pixels in four bytes: Y0 Cb Y1 Cr (`YUY2`), or with `chroma_first` Cb Y0 Cr Y1
    /// (`UYVY`). Each row starts `pitch` after the last.
    Packed { rows: &'a [u8], pitch: usize, chroma_first: bool },
    /// A plane of luma, then one of Cb Cr pairs at half the size each way (`NV12`).
    TwoPlanes { luma: &'a [u8], luma_pitch: usize, chroma: &'a [u8], chroma_pitch: usize },
    /// Blue, green, red and a byte to ignore; with `bottom_up` the last row comes first.
    Bgrx { rows: &'a [u8], pitch: usize, bottom_up: bool },
    /// An IOSurface-backed BGRA picture, kept alive through the GPU's last use.
    #[cfg(target_os = "macos")]
    Surface(&'a crate::Surface),
}

/// The largest side a picture may have: anything larger is a device talking nonsense.
const MAX_SIDE: u32 = 8192;

/// What a pair of chroma samples adds to red, green and blue, for every pixel that shares it.
#[inline(always)]
fn tint(cb: u8, cr: u8, [rv, gu, gv, bu]: [i32; 4]) -> [i32; 3] {
    let (cb, cr) = (i32::from(cb) - 128, i32::from(cr) - 128);
    [rv * cr, -gu * cb - gv * cr, bu * cb]
}

#[inline(always)]
fn colour(luma: u8, [red, green, blue]: [i32; 3], full_range: bool) -> [u8; 4] {
    let y = if full_range { 256 * i32::from(luma) } else { 298 * (i32::from(luma) - 16) } + 128;
    let part = |value: i32| (value >> 8).clamp(0, 255) as u8;
    [part(y + red), part(y + green), part(y + blue), 255]
}

/// Two pixels side by side that share a tint.
#[inline(always)]
fn two(first: u8, second: u8, tint: [i32; 3], full_range: bool) -> [u8; 8] {
    let ([r0, g0, b0, a0], [r1, g1, b1, a1]) = (colour(first, tint, full_range), colour(second, tint, full_range));
    [r0, g0, b0, a0, r1, g1, b1, a1]
}

/// How many bands a picture is converted in, each on a thread of its own: a small picture in
/// one, a large one in up to four, leaving half the processors alone.
fn bands(height: usize) -> usize {
    if height < 480 {
        return 1;
    }
    std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 4)
}

/// Fills `out` (rows of `width` four-byte pixels) by `row`, which writes row `y`, in bands.
/// `step` is how many rows a band must be a multiple of.
fn fill(out: &mut [u8], width: usize, height: usize, step: usize, row: impl Fn(usize, &mut [u8]) + Sync) {
    let line = width * 4;
    let count = bands(height);
    let tall = (height.div_ceil(count)).next_multiple_of(step).max(step);
    if count == 1 {
        out.chunks_exact_mut(line).enumerate().for_each(|(y, into)| row(y, into));
        return;
    }
    std::thread::scope(|scope| {
        for (band, part) in out.chunks_mut(tall * line).enumerate() {
            let row = &row;
            scope.spawn(move || {
                part.chunks_exact_mut(line).enumerate().for_each(|(y, into)| row(band * tall + y, into))
            });
        }
    });
}

/// The picture as rows of red, green, blue and a full fourth byte; `None` when the device's
/// bytes are too few for the size it says, or the size is nonsense.
pub fn to_rgba(pixels: Pixels<'_>, width: u32, height: u32, matrix: Matrix) -> Option<Vec<u8>> {
    rgba(pixels, width, height, matrix, false)
}

pub(crate) fn rgba(pixels: Pixels<'_>, width: u32, height: u32, matrix: Matrix, full_range: bool) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    if let Pixels::Surface(surface) = pixels {
        return surface
            .with_rows(|rows, pitch| {
                rgba(Pixels::Bgrx { rows, pitch, bottom_up: false }, width, height, matrix, full_range)
            })
            .flatten();
    }
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    let (w, h) = (width as usize, height as usize);
    let parts = matrix.parts(full_range);
    let mut out = vec![0u8; w * h * 4];
    match pixels {
        Pixels::Packed { rows, pitch, chroma_first } => {
            let pairs = w.div_ceil(2);
            if pitch < pairs * 4 || rows.len() < pitch * (h - 1) + pairs * 4 {
                return None;
            }
            fill(&mut out, w, h, 1, |y, into| {
                let from = &rows[y * pitch..y * pitch + pairs * 4];
                let read = |pair: &[u8; 4]| {
                    let [a, b, c, d] = *pair;
                    if chroma_first { (b, a, d, c) } else { (a, b, c, d) }
                };
                // Whole pairs, eight bytes out for four in; then an odd last pixel.
                let (whole, last) = into.as_chunks_mut::<8>();
                for (pair, out) in from.as_chunks::<4>().0.iter().zip(whole) {
                    let (y0, cb, y1, cr) = read(pair);
                    *out = two(y0, y1, tint(cb, cr, parts), full_range);
                }
                if let (Some(pair), 4) = (from.as_chunks::<4>().0.last(), last.len()) {
                    let (y0, cb, _, cr) = read(pair);
                    last.copy_from_slice(&colour(y0, tint(cb, cr, parts), full_range));
                }
            });
        }
        Pixels::TwoPlanes { luma, luma_pitch, chroma, chroma_pitch } => {
            let pairs = w.div_ceil(2);
            if luma_pitch < w
                || chroma_pitch < pairs * 2
                || luma.len() < luma_pitch * (h - 1) + w
                || chroma.len() < chroma_pitch * (h.div_ceil(2) - 1) + pairs * 2
            {
                return None;
            }
            fill(&mut out, w, h, 2, |y, into| {
                let lumas = &luma[y * luma_pitch..y * luma_pitch + w];
                let chromas = &chroma[(y / 2) * chroma_pitch..(y / 2) * chroma_pitch + pairs * 2];
                let (whole, last) = into.as_chunks_mut::<8>();
                let (pairs_of_luma, odd) = lumas.as_chunks::<2>();
                let chromas = chromas.as_chunks::<2>().0;
                for ((luma, chroma), out) in pairs_of_luma.iter().zip(chromas).zip(whole) {
                    *out = two(luma[0], luma[1], tint(chroma[0], chroma[1], parts), full_range);
                }
                if let (Some(luma), Some(chroma), 4) = (odd.first(), chromas.last(), last.len()) {
                    last.copy_from_slice(&colour(*luma, tint(chroma[0], chroma[1], parts), full_range));
                }
            });
        }
        Pixels::Bgrx { rows, pitch, bottom_up } => {
            if pitch < w * 4 || rows.len() < pitch * (h - 1) + w * 4 {
                return None;
            }
            fill(&mut out, w, h, 1, |y, into| {
                let y = if bottom_up { h - 1 - y } else { y };
                let from = &rows[y * pitch..y * pitch + w * 4];
                for (pixel, four) in from.as_chunks::<4>().0.iter().zip(into.as_chunks_mut::<4>().0) {
                    *four = [pixel[2], pixel[1], pixel[0], 255];
                }
            });
        }
        #[cfg(target_os = "macos")]
        Pixels::Surface(_) => unreachable!("handled before allocating"),
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Video-range white, black and the three primaries of BT.709, as Y Cb Cr.
    const WHITE: [u8; 3] = [235, 128, 128];
    const BLACK: [u8; 3] = [16, 128, 128];
    const RED_709: [u8; 3] = [63, 102, 240];
    const BLUE_709: [u8; 3] = [32, 240, 118];

    fn near(got: &[u8], want: [u8; 4]) -> bool {
        got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 3)
    }

    #[test]
    fn packed_pixels_become_their_colours_in_either_byte_order() {
        // One row: white, black, then a pair of reds.
        let [wy, wcb, wcr] = WHITE;
        let [ry, rcb, rcr] = RED_709;
        let yuy2 = [wy, wcb, BLACK[0], wcr, ry, rcb, ry, rcr];
        let rgba =
            to_rgba(Pixels::Packed { rows: &yuy2, pitch: 8, chroma_first: false }, 4, 1, Matrix::Bt709).expect("a row");
        assert!(near(&rgba[0..4], [255, 255, 255, 255]), "{rgba:?}");
        assert!(near(&rgba[4..8], [0, 0, 0, 255]), "{rgba:?}");
        assert!(near(&rgba[8..12], [255, 0, 0, 255]) && near(&rgba[12..16], [255, 0, 0, 255]), "{rgba:?}");
        let uyvy = [wcb, wy, wcr, BLACK[0], rcb, ry, rcr, ry];
        let other = to_rgba(Pixels::Packed { rows: &uyvy, pitch: 8, chroma_first: true }, 4, 1, Matrix::Bt709);
        assert_eq!(other.as_deref(), Some(&rgba[..]));
    }

    #[test]
    fn two_planes_share_a_chroma_pair_between_four_pixels_and_rows_may_be_padded() {
        // 2 × 2 of blue, its rows padded to 5 bytes.
        let [y, cb, cr] = BLUE_709;
        let luma = [y, y, 0, 0, 0, y, y];
        let chroma = [cb, cr];
        let pixels = Pixels::TwoPlanes { luma: &luma, luma_pitch: 5, chroma: &chroma, chroma_pitch: 2 };
        let rgba = to_rgba(pixels, 2, 2, Matrix::Bt709).expect("four pixels");
        assert!(rgba.chunks(4).all(|pixel| near(pixel, [0, 0, 255, 255])), "{rgba:?}");
    }

    #[test]
    fn a_tall_picture_converted_in_bands_is_the_same_as_row_by_row() {
        let (w, h) = (6usize, 1080usize);
        let rows: Vec<u8> = (0..w * 2 * h).map(|at| (at * 7 % 251) as u8).collect();
        let whole = to_rgba(
            Pixels::Packed { rows: &rows, pitch: w * 2, chroma_first: false },
            w as u32,
            h as u32,
            Matrix::Bt709,
        )
        .expect("a picture");
        for y in [0, 269, 270, 539, 540, 1079] {
            let row = &rows[y * w * 2..(y + 1) * w * 2];
            let one =
                to_rgba(Pixels::Packed { rows: row, pitch: w * 2, chroma_first: false }, w as u32, 1, Matrix::Bt709)
                    .expect("a row");
            assert_eq!(&whole[y * w * 4..(y + 1) * w * 4], &one[..], "row {y}");
        }
        // Two planes, with an odd height: the last row has its own chroma row.
        let luma: Vec<u8> = (0..4 * 481).map(|at| (at % 200) as u8 + 16).collect();
        let chroma: Vec<u8> = (0..4 * 241).map(|at| (at % 100) as u8 + 60).collect();
        let planes = Pixels::TwoPlanes { luma: &luma, luma_pitch: 4, chroma: &chroma, chroma_pitch: 4 };
        assert_eq!(to_rgba(planes, 4, 481, Matrix::Bt709).map(|rgba| rgba.len()), Some(4 * 481 * 4));
    }

    /// An odd width: the last pixel of a row has half a pair, and is still its colour.
    #[test]
    fn an_odd_last_pixel_takes_its_pairs_chroma() {
        let [ry, rcb, rcr] = RED_709;
        let yuy2 = [WHITE[0], 128, WHITE[0], 128, ry, rcb, 0, rcr];
        let rgba = to_rgba(Pixels::Packed { rows: &yuy2, pitch: 8, chroma_first: false }, 3, 1, Matrix::Bt709);
        let rgba = rgba.expect("three pixels");
        assert_eq!(rgba.len(), 12);
        assert!(near(&rgba[0..4], [255, 255, 255, 255]) && near(&rgba[8..12], [255, 0, 0, 255]), "{rgba:?}");
        let (luma, chroma) = ([WHITE[0], WHITE[0], ry], [128, 128, rcb, rcr]);
        let planes = Pixels::TwoPlanes { luma: &luma, luma_pitch: 3, chroma: &chroma, chroma_pitch: 4 };
        assert_eq!(to_rgba(planes, 3, 1, Matrix::Bt709).as_deref(), Some(&rgba[..]));
    }

    /// How long a full-size picture takes to be made colours: printed, for the notes.
    /// `cargo test -p sp-capture --release -- --ignored --nocapture timing`
    #[test]
    #[ignore = "a timing, to read"]
    fn timing_of_a_1080_row_picture() {
        let (w, h) = (1920usize, 1080usize);
        let luma: Vec<u8> = (0..w * h).map(|at| (at * 7 % 220) as u8 + 16).collect();
        let chroma: Vec<u8> = (0..w * h / 2).map(|at| (at * 5 % 224) as u8 + 16).collect();
        let packed: Vec<u8> = (0..w * h * 2).map(|at| (at * 3 % 220) as u8 + 16).collect();
        let time = |pixels: Pixels<'_>| {
            let mut took: Vec<f64> = (0..60)
                .map(|_| {
                    let start = std::time::Instant::now();
                    std::hint::black_box(to_rgba(pixels, w as u32, h as u32, Matrix::Bt709));
                    start.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            took.sort_by(f64::total_cmp);
            (took[0], took[30], took[59])
        };
        let planes = Pixels::TwoPlanes { luma: &luma, luma_pitch: w, chroma: &chroma, chroma_pitch: w };
        println!("1920 x 1080 NV12 to colours, ms least/middle/most: {:?}", time(planes));
        let packed = Pixels::Packed { rows: &packed, pitch: w * 2, chroma_first: false };
        println!("1920 x 1080 YUY2 to colours, ms least/middle/most: {:?}", time(packed));
    }

    #[test]
    fn blue_first_rows_are_put_in_order_and_the_right_way_up() {
        let rows = [1, 2, 3, 0, 10, 20, 30, 0];
        let down = to_rgba(Pixels::Bgrx { rows: &rows, pitch: 4, bottom_up: false }, 1, 2, Matrix::Bt709);
        assert_eq!(down.as_deref(), Some(&[3, 2, 1, 255, 30, 20, 10, 255][..]));
        let up = to_rgba(Pixels::Bgrx { rows: &rows, pitch: 4, bottom_up: true }, 1, 2, Matrix::Bt709);
        assert_eq!(up.as_deref(), Some(&[30, 20, 10, 255, 3, 2, 1, 255][..]));
    }

    #[test]
    fn too_few_bytes_or_a_nonsense_size_gives_no_picture() {
        let short = [0u8; 7];
        assert!(to_rgba(Pixels::Packed { rows: &short, pitch: 8, chroma_first: false }, 4, 1, Matrix::Bt601).is_none());
        assert!(to_rgba(Pixels::Bgrx { rows: &short, pitch: 4, bottom_up: false }, 1, 2, Matrix::Bt601).is_none());
        assert!(to_rgba(Pixels::Bgrx { rows: &short, pitch: 4, bottom_up: false }, 0, 1, Matrix::Bt601).is_none());
        assert!(to_rgba(Pixels::Bgrx { rows: &short, pitch: 4, bottom_up: false }, 9000, 1, Matrix::Bt601).is_none());
        let planes = Pixels::TwoPlanes { luma: &short, luma_pitch: 2, chroma: &short[..1], chroma_pitch: 2 };
        assert!(to_rgba(planes, 2, 2, Matrix::Bt601).is_none());
        assert_eq!((Matrix::for_height(1080), Matrix::for_height(480)), (Matrix::Bt709, Matrix::Bt601));
    }
}
