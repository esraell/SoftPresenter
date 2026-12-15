//! The decisions, apart from the hardware: which mode a display is driven at, which pixel
//! format a plane is given, and what a step of a fade is in plane alphas. Plain functions, so
//! they are tested on every system.

/// A mode a display offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeFacts {
    pub w: u32,
    pub h: u32,
    /// Refreshes a second, rounded as the kernel gives it.
    pub refresh: u32,
    /// The mode the display says it is made for.
    pub preferred: bool,
    pub interlaced: bool,
}

/// Which of a display's modes it is driven at: 1920 x 1080 at 60 when it offers that (a slide
/// is painted on the processor at the mode's size, and one at 4K is four times the work and
/// the memory, which a Pi has for neither), else the mode it says it is made for, else its
/// first. Never an interlaced one while another is offered.
pub fn choose_mode(modes: &[ModeFacts]) -> Option<usize> {
    let find = |wanted: &dyn Fn(&ModeFacts) -> bool| modes.iter().position(|mode| !mode.interlaced && wanted(mode));
    find(&|mode| (mode.w, mode.h, mode.refresh) == (1920, 1080, 60))
        .or_else(|| find(&|mode| mode.preferred))
        .or_else(|| find(&|_| true))
        .or(if modes.is_empty() { None } else { Some(0) })
}

/// A pixel format's four-letter code, as DRM numbers it.
pub const fn fourcc(code: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*code)
}

/// The painter's own bytes (red, green, blue, then a byte not looked at).
pub const XBGR8888: u32 = fourcc(b"XB24");
/// Blue, green, red, then a byte not looked at: what every driver takes.
pub const XRGB8888: u32 = fourcc(b"XR24");

/// How a whole picture's pixels (red, green, blue, alpha in memory) go into a plane's buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WholeFormat {
    pub fourcc: u32,
    /// Red and blue change places on the way in.
    pub swap: bool,
}

/// The format a whole picture is given to a plane in, of those the plane takes: the painter's
/// own byte order where it can be had (one plain copy), else the one every driver takes, with
/// red and blue swapped during that copy. `None` when the plane takes neither.
pub fn whole_format(offered: &[u32]) -> Option<WholeFormat> {
    if offered.contains(&XBGR8888) {
        Some(WholeFormat { fourcc: XBGR8888, swap: false })
    } else if offered.contains(&XRGB8888) {
        Some(WholeFormat { fourcc: XRGB8888, swap: true })
    } else {
        None
    }
}

/// Copies a picture's rows (`w` pixels of four bytes, no padding) into a buffer whose rows
/// are `pitch` bytes apart, swapping red and blue when the buffer's format asks for it.
/// Nothing is copied when either is too small for the picture.
pub fn copy_rows(from: &[u8], into: &mut [u8], w: usize, h: usize, pitch: usize, swap: bool) {
    let row = w * 4;
    if row == 0 || pitch < row || from.len() < row * h || into.len() < pitch * h.saturating_sub(1) + row {
        return;
    }
    if !swap && pitch == row {
        into[..row * h].copy_from_slice(&from[..row * h]);
        return;
    }
    for (source, dest) in from.chunks_exact(row).zip(into.chunks_mut(pitch)).take(h) {
        let dest = &mut dest[..row];
        if swap {
            for (source, dest) in source.as_chunks::<4>().0.iter().zip(dest.as_chunks_mut::<4>().0) {
                *dest = [source[2], source[1], source[0], source[3]];
            }
        } else {
            dest.copy_from_slice(source);
        }
    }
}

/// A plane's alpha as DRM counts it: 0 is clear, this is solid.
pub const SOLID: u16 = u16::MAX;

/// A step of a fade between two whole pictures as the alphas of two planes over black: the
/// picture it starts from on the lower plane, the one it goes to on the upper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alphas {
    pub from: u16,
    pub to: u16,
}

/// The plane alphas that show `from_weight * from + to_weight * to` (each colour value, as
/// the app's own blend works it out: `sp_render::Weights`), or `None` when two planes over
/// black can't show that sum: something is added to it (a fade through white), or it is
/// brighter than either picture.
///
/// The hardware shows `to * a_to + (1 - a_to) * (from * a_from)`, so `a_to` is the upper
/// picture's weight and `a_from` the lower's, divided by what the upper leaves of it.
pub fn alphas(from_weight: f32, to_weight: f32, plus: [f32; 3]) -> Option<Alphas> {
    if plus != [0.0; 3] || !(0.0..=1.0).contains(&from_weight) || !(0.0..=1.0).contains(&to_weight) {
        return None;
    }
    let left = 1.0 - to_weight;
    let from = if left <= 0.0 {
        // The upper picture covers the lower whole: nothing of the lower may be asked for.
        if from_weight > 0.0 {
            return None;
        }
        0.0
    } else {
        from_weight / left
    };
    // (A rounding's worth over one is one.)
    if from > 1.0 + 1e-4 {
        return None;
    }
    let step = |share: f32| (share.clamp(0.0, 1.0) * f32::from(SOLID)).round() as u16;
    Some(Alphas { from: step(from), to: step(to_weight) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(w: u32, h: u32, refresh: u32) -> ModeFacts {
        ModeFacts { w, h, refresh, preferred: false, interlaced: false }
    }

    #[test]
    fn a_display_runs_at_1080p60_when_it_offers_it_else_at_its_own_mode() {
        let preferred = |facts: ModeFacts| ModeFacts { preferred: true, ..facts };
        // A 4K television: 1080p60, not the 4K it is made for.
        let tv = [preferred(mode(3840, 2160, 60)), mode(1920, 1080, 50), mode(1920, 1080, 60)];
        assert_eq!(choose_mode(&tv), Some(2));
        // A small panel that has no 1080p: its own mode, wherever it is in the list.
        let panel = [mode(800, 600, 60), preferred(mode(1024, 768, 60))];
        assert_eq!(choose_mode(&panel), Some(1));
        // None marked: the first.
        assert_eq!(choose_mode(&[mode(1280, 720, 60), mode(640, 480, 60)]), Some(0));
        assert_eq!(choose_mode(&[]), None);
    }

    #[test]
    fn an_interlaced_mode_is_taken_only_when_there_is_no_other() {
        let interlaced = |facts: ModeFacts| ModeFacts { interlaced: true, ..facts };
        let old_tv = [interlaced(mode(1920, 1080, 60)), mode(1280, 720, 60)];
        assert_eq!(choose_mode(&old_tv), Some(1));
        assert_eq!(choose_mode(&[interlaced(mode(1920, 1080, 60))]), Some(0));
    }

    #[test]
    fn a_plane_is_given_the_painters_bytes_as_they_are_where_it_takes_them() {
        assert_eq!(whole_format(&[XRGB8888, XBGR8888]), Some(WholeFormat { fourcc: XBGR8888, swap: false }));
        assert_eq!(whole_format(&[XRGB8888]), Some(WholeFormat { fourcc: XRGB8888, swap: true }));
        assert_eq!(whole_format(&[fourcc(b"NV12")]), None);
    }

    #[test]
    fn rows_are_copied_to_the_buffers_pitch_and_swapped_when_asked() {
        // Two pixels a row, two rows; the buffer's rows are twelve bytes apart.
        let picture = [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
        let mut buffer = [0u8; 24];
        copy_rows(&picture, &mut buffer, 2, 2, 12, false);
        assert_eq!(buffer[..8], picture[..8]);
        assert_eq!(buffer[12..20], picture[8..]);
        assert_eq!(buffer[8..12], [0; 4], "the padding is left alone");
        copy_rows(&picture, &mut buffer, 2, 2, 12, true);
        assert_eq!(buffer[..8], [3, 2, 1, 255, 6, 5, 4, 255]);
        // A buffer too small for the picture is left as it was.
        let mut small = [9u8; 12];
        copy_rows(&picture, &mut small, 2, 2, 8, false);
        assert_eq!(small, [9; 12]);
        // The last row needs no padding after it.
        let mut tight = [0u8; 20];
        copy_rows(&picture, &mut tight, 2, 2, 12, false);
        assert_eq!(tight[12..], picture[8..]);
    }

    /// What two planes over black show of a pixel, as the hardware mixes them.
    fn shown(alphas: Alphas, from: f32, to: f32) -> f32 {
        let (a_from, a_to) = (f32::from(alphas.from) / 65535.0, f32::from(alphas.to) / 65535.0);
        to * a_to + (1.0 - a_to) * from * a_from
    }

    #[test]
    fn plane_alphas_show_the_apps_own_sum_of_the_two_pictures() {
        for step in 0..=20 {
            let a = step as f32 / 20.0;
            // A dissolve, and a fade (each over black): `sp_render::blend_weights`.
            for (from_weight, to_weight) in [(1.0 - a, a), ((1.0 - a) * (1.0 - a), a)] {
                let alphas = alphas(from_weight, to_weight, [0.0; 3]).expect("two planes show it");
                for (from, to) in [(1.0, 0.0), (0.0, 1.0), (0.3, 0.8), (1.0, 1.0)] {
                    let wanted = from_weight * from + to_weight * to;
                    assert!((shown(alphas, from, to) - wanted).abs() < 1e-3, "at {a}: {alphas:?}");
                }
            }
        }
        // Through black: one picture at a time.
        assert_eq!(alphas(0.5, 0.0, [0.0; 3]), Some(Alphas { from: 32768, to: 0 }));
        assert_eq!(alphas(0.0, 1.0, [0.0; 3]), Some(Alphas { from: 0, to: SOLID }));
    }

    #[test]
    fn a_step_two_planes_cannot_show_is_refused() {
        // Through white adds white.
        assert_eq!(alphas(0.5, 0.0, [0.5; 3]), None);
        // More of the lower picture than the upper leaves.
        assert_eq!(alphas(0.8, 0.6, [0.0; 3]), None);
        assert_eq!(alphas(0.2, 1.0, [0.0; 3]), None);
        assert_eq!(alphas(1.2, 0.0, [0.0; 3]), None);
    }
}
