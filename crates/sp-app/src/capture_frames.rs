//! The latest capture frame for each source, and an AirPlay device's for the boxes of a slide. The
//! receiver owns the copy of the NV12 planes, or keeps Core Video's buffer alive. The screens borrow it just as they borrow video planes.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

use sp_capture::{Matrix, Pixels};
use sp_render::Picture;
use sp_video::{Chroma, Colours, Planes};

static FRAMES: LazyLock<Mutex<HashMap<Arc<str>, Arc<Frame>>>> = LazyLock::new(Mutex::default);

/// Counts the AirPlay devices let in, one at a time ([`next_device`]).
static DEVICE: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Frame {
    pub arrived: Instant,
    /// Which AirPlay device's it is ([`shows`]); 0 for a camera's.
    pub device: u64,
    pub fallback: Option<&'static str>,
    pub pixels: FramePixels,
}

pub(crate) enum FramePixels {
    Nv12(Nv12),
    Rows(Picture),
    #[cfg(target_os = "macos")]
    Surface(sp_capture::Surface),
}

pub(crate) struct Nv12 {
    width: u32,
    height: u32,
    bytes: Vec<u8>,
    colours: Colours,
}

impl Nv12 {
    pub(crate) fn planes(&self) -> Planes<'_> {
        let (luma, chroma) = self.bytes.split_at(self.width as usize * self.height as usize);
        Planes {
            width: self.width,
            height: self.height,
            luma,
            chroma: Chroma::Interleaved(chroma),
            colours: self.colours,
            room: None,
        }
    }
}

/// Copies just the pixels, excluding padding at the end of each row.
fn copy_plane(out: &mut Vec<u8>, rows: &[u8], pitch: usize, row: usize, height: usize) -> Option<()> {
    let end = pitch.checked_mul(height.checked_sub(1)?)?.checked_add(row)?;
    let rows = rows.get(..end)?;
    if pitch < row {
        return None;
    }
    if pitch == row {
        out.extend_from_slice(rows);
    } else {
        for line in rows.chunks(pitch) {
            out.extend_from_slice(&line[..row]);
        }
    }
    Some(())
}

impl Frame {
    pub(crate) fn new(video: &sp_capture::Picture<'_>) -> Option<Self> {
        let (width, height) = (video.width, video.height);
        if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
            return None;
        }
        let pixels = match video.pixels {
            Pixels::TwoPlanes { luma, luma_pitch, chroma, chroma_pitch } => {
                let mut bytes = Vec::with_capacity(Planes::bytes(width, height));
                copy_plane(&mut bytes, luma, luma_pitch, width as usize, height as usize)?;
                copy_plane(
                    &mut bytes,
                    chroma,
                    chroma_pitch,
                    width.div_ceil(2) as usize * 2,
                    height.div_ceil(2) as usize,
                )?;
                let matrix = match video.matrix {
                    Matrix::Bt601 => sp_video::Matrix::Bt601,
                    Matrix::Bt709 => sp_video::Matrix::Bt709,
                };
                let colours = Colours { matrix, full_range: video.full_range };
                FramePixels::Nv12(Nv12 { width, height, bytes, colours })
            }
            #[cfg(target_os = "macos")]
            Pixels::Surface(surface) => FramePixels::Surface(surface.clone()),
            Pixels::Bgrx { .. } => FramePixels::Rows(Picture::from_rgba(width, height, video.rgba()?)?),
            // Media Foundation repacks this before delivering a frame.
            Pixels::Packed { .. } => return None,
        };
        Some(Self { arrived: video.arrived, device: 0, fallback: video.fallback, pixels })
    }

    /// A copy of an AirPlay device's picture, which comes as a video's two planes (NV12).
    pub(crate) fn of_planes(planes: &Planes<'_>) -> Option<Self> {
        let Chroma::Interleaved(chroma) = planes.chroma else { return None };
        let (width, height) = (planes.width, planes.height);
        let bright = width as usize * height as usize;
        let mut bytes = Vec::with_capacity(Planes::bytes(width, height));
        bytes.extend_from_slice(planes.luma.get(..bright)?);
        bytes.extend_from_slice(chroma.get(..Planes::bytes(width, height) - bright)?);
        let pixels = FramePixels::Nv12(Nv12 { width, height, bytes, colours: planes.colours });
        Some(Self { arrived: Instant::now(), device: DEVICE.load(Ordering::Acquire), fallback: None, pixels })
    }

    /// The operator's tiles and editor use small CPU pictures. Sample at the thumbnail's
    /// resolution, so their worker only converts as many pixels as it needs.
    pub(crate) fn thumbnail(&self) -> Option<Picture> {
        match &self.pixels {
            FramePixels::Nv12(frame) => {
                let planes = frame.planes();
                let Chroma::Interleaved(chroma) = planes.chroma else { return None };
                let colours = crate::output::yuv_colours(planes.colours);
                sampled(planes.width, planes.height, |x, y| {
                    let luma = planes.luma[y * planes.width as usize + x];
                    let at = y / 2 * planes.chroma_row() + x / 2 * 2;
                    let [r, g, b] = colours.rgb(luma, chroma[at], chroma[at + 1]);
                    [r, g, b, 255]
                })
            }
            #[cfg(target_os = "macos")]
            FramePixels::Surface(surface) => {
                let (width, height) = surface.size();
                surface
                    .with_rows(|rows, pitch| {
                        sampled(width, height, |x, y| {
                            let at = y * pitch + x * 4;
                            [rows[at + 2], rows[at + 1], rows[at], 255]
                        })
                    })
                    .flatten()
            }
            FramePixels::Rows(picture) => Some(picture.shrunk(320)),
        }
    }
}

fn sampled(width: u32, height: u32, pixel: impl Fn(usize, usize) -> [u8; 4]) -> Option<Picture> {
    let most = width.max(height).max(320);
    let (w, h) = ((width * 320).div_ceil(most), (height * 320).div_ceil(most));
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend(pixel((x * width / w) as usize, (y * height / h) as usize));
        }
    }
    Picture::from_rgba(w, h, rgba)
}

pub(crate) fn publish(source: Arc<str>, frame: Arc<Frame>) {
    let replaced = FRAMES.lock().ok().and_then(|mut frames| frames.insert(source, frame));
    drop(replaced);
}

pub(crate) fn newest(source: &str) -> Option<Arc<Frame>> {
    FRAMES.lock().ok()?.get(source).cloned()
}

pub(crate) fn forget(source: &str) {
    let removed = FRAMES.lock().ok().and_then(|mut frames| frames.remove(source));
    drop(removed);
}

/// Another AirPlay device is let in: nothing of the one before is shown from now on, neither what
/// is kept here nor what the screens made of it, whichever of them draws next ([`shows`]).
pub(crate) fn next_device() {
    DEVICE.fetch_add(1, Ordering::AcqRel);
    forget(sp_model::AIRPLAY_SOURCE);
}

/// Whether what was made of a [`Frame`] of this source and device may still be drawn: a camera's
/// always, an AirPlay device's until another is let in.
pub(crate) fn shows(source: &str, device: u64) -> bool {
    !crate::ndi_in::is_airplay(source) || device == DEVICE.load(Ordering::Acquire)
}

/// The AirPlay input is one source for the whole program: its tests take turns.
#[cfg(test)]
pub(crate) static AIRPLAY_TEST: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_capture_reaches_the_screens_as_nv12() {
        // A made-up camera with odd dimensions, padded strides and an explicit matrix/range.
        let source: Arc<str> = sp_model::capture_source("usb", "Padded", "test-padded").into();
        for (matrix, expected) in [(Matrix::Bt601, sp_video::Matrix::Bt601), (Matrix::Bt709, sp_video::Matrix::Bt709)] {
            for full_range in [false, true] {
                let mut picture = sp_capture::Picture {
                    width: 3,
                    height: 3,
                    pixels: Pixels::TwoPlanes {
                        luma: &[20, 21, 22, 0, 30, 31, 32, 0, 40, 41, 42],
                        luma_pitch: 4,
                        chroma: &[90, 150, 92, 152, 0, 94, 154, 96, 156],
                        chroma_pitch: 5,
                    },
                    matrix,
                    full_range,
                    fallback: None,
                    rate: None,
                    arrived: Instant::now(),
                    age: None,
                    format: "NV12",
                };
                publish(Arc::clone(&source), Arc::new(Frame::new(&picture).expect("valid padded planes")));
                let frame = newest(&source).expect("the screen's next frame");
                let FramePixels::Nv12(nv12) = &frame.pixels else { panic!("capture must arrive as NV12") };
                let planes = nv12.planes();
                assert_eq!((planes.width, planes.height, planes.chroma_row()), (3, 3, 4));
                assert_eq!(planes.luma, [20, 21, 22, 30, 31, 32, 40, 41, 42]);
                let Chroma::Interleaved(chroma) = planes.chroma else { panic!("NV12 chroma must be interleaved") };
                assert_eq!(chroma, [90, 150, 92, 152, 94, 154, 96, 156]);
                assert_eq!(planes.colours, Colours { matrix: expected, full_range });
                picture.pixels = Pixels::TwoPlanes { luma: &[0; 8], luma_pitch: 3, chroma: &[0; 8], chroma_pitch: 4 };
                assert!(Frame::new(&picture).is_none(), "a truncated plane can't be sent to the GPU");
            }
        }
        forget(&source);
    }
}
