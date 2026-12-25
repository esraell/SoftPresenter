//! How large words must be for the last row to read them: from the size of a screen's picture and
//! how far away the last row sits.
//!
//! Small letters are what is measured, since running words are mostly those. A letter is seen as
//! large as the angle it takes up; [`READABLE_ANGLE`] is the least that is still read well.

use serde::{Deserialize, Serialize};

use crate::{Placing, SLIDE_HEIGHT, SLIDE_WIDTH};

/// The angle a small letter must take up to be read, in degrees. Reading slows for nearly
/// everybody below 0.15 degrees (Legge and Bigelow 2011, "Does print size matter for reading?").
pub const READABLE_ANGLE: f32 = 0.15;

/// The picture sizes and distances a room can have, in metres.
const MEASURES: std::ops::RangeInclusive<f32> = 0.1..=1000.0;

/// How the size of a screen's picture is given: a TV is known by its diagonal, a projection by
/// its width.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PictureSize {
    /// Metres from corner to corner.
    Diagonal(f32),
    /// Metres from side to side.
    Width(f32),
}

/// What a screen's room is like: how large its lit picture is, and how far from it, in metres,
/// the last row sits.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LastRow {
    pub picture: PictureSize,
    pub distance: f32,
}

impl LastRow {
    /// The height of a whole slide on the screen, in metres. `shape` is the picture's width and
    /// height in pixels, `placing` how it shows a slide of another shape than its own. `None` for
    /// sizes no screen has.
    pub fn slide_height(&self, shape: (u32, u32), placing: Placing) -> Option<f32> {
        let (across, down) = (shape.0 as f32, shape.1 as f32);
        if across < 1.0 || down < 1.0 {
            return None;
        }
        let width = match self.picture {
            PictureSize::Diagonal(diagonal) => diagonal * across / across.hypot(down),
            PictureSize::Width(width) => width,
        };
        let height = width * down / across;
        let as_wide = width * SLIDE_HEIGHT / SLIDE_WIDTH;
        let slide = match placing {
            Placing::Whole => height.min(as_wide),
            Placing::Fill(_) => height.max(as_wide),
        };
        (slide.is_finite() && slide > 0.0).then_some(slide)
    }

    /// How high a small letter must be, in slide units, for the last row to read it on this
    /// screen. `None` when something it is worked out from can't be.
    pub fn letter_height(&self, shape: (u32, u32), placing: Placing) -> Option<f32> {
        if !self.is_real() {
            return None;
        }
        let unit = self.slide_height(shape, placing)? / SLIDE_HEIGHT;
        let height = self.distance * READABLE_ANGLE.to_radians().tan() / unit;
        height.is_finite().then_some(height)
    }

    /// The smallest size of words, in slide units, that the last row can read on this screen.
    /// `small_letter` is the height of the font's x as a share of its size.
    pub fn least_size(&self, shape: (u32, u32), placing: Placing, small_letter: f32) -> Option<f32> {
        let size = self.letter_height(shape, placing)? / small_letter;
        (size.is_finite() && size > 0.0).then_some(size)
    }

    /// Whether they are measures a room can have. A file changed by hand may hold any.
    pub fn is_real(&self) -> bool {
        let (PictureSize::Diagonal(picture) | PictureSize::Width(picture)) = self.picture;
        [picture, self.distance].iter().all(|metres| MEASURES.contains(metres))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Keep;

    /// The height of an x in SoftPresenter Sans, as a share of its size.
    const SANS: f32 = 0.432;
    const HD: (u32, u32) = (1920, 1080);

    fn tv(inches: f32, distance: f32) -> LastRow {
        LastRow { picture: PictureSize::Diagonal(inches * 0.0254), distance }
    }

    fn least(room: LastRow) -> f32 {
        room.least_size(HD, Placing::Whole, SANS).expect("a size")
    }

    #[test]
    fn a_hall_needs_the_size_worked_out_by_hand() {
        // 75 inches is a picture 0.934 m high; 10 m x tan(0.15 degrees) is a letter of 26.2 mm.
        assert!((least(tv(75.0, 10.0)) - 70.1).abs() < 0.2);
        let projection = LastRow { picture: PictureSize::Width(4.0), distance: 25.0 };
        assert!((least(projection) - 72.7).abs() < 0.2);
    }

    #[test]
    fn twice_as_far_needs_twice_the_size_and_a_screen_twice_as_large_half() {
        let near = least(tv(75.0, 6.0));
        assert!((least(tv(75.0, 12.0)) / near - 2.0).abs() < 0.001);
        assert!((least(tv(150.0, 6.0)) / near - 0.5).abs() < 0.001);
    }

    #[test]
    fn a_font_with_smaller_letters_needs_a_larger_size() {
        let room = tv(75.0, 10.0);
        let small = room.least_size(HD, Placing::Whole, SANS / 2.0).expect("a size");
        assert!((small / least(room) - 2.0).abs() < 0.001);
    }

    #[test]
    fn a_slide_with_bars_is_smaller_than_the_picture_and_one_that_fills_it_larger() {
        // 4:3, 4 m wide and 3 m high: the whole slide is 2.25 m high there.
        let room = LastRow { picture: PictureSize::Width(4.0), distance: 10.0 };
        let height = |placing| room.slide_height((1024, 768), placing).expect("a height");
        assert!((height(Placing::Whole) - 2.25).abs() < 0.001);
        assert!((height(Placing::Fill(Keep::Middle)) - 3.0).abs() < 0.001);
        // Wider than a slide, 4 m by 1 m.
        let height = |placing| room.slide_height((4000, 1000), placing).expect("a height");
        assert!((height(Placing::Whole) - 1.0).abs() < 0.001);
        assert!((height(Placing::Fill(Keep::Middle)) - 2.25).abs() < 0.001);
    }

    #[test]
    fn measures_no_room_has_give_no_size() {
        for (picture, distance) in [
            (PictureSize::Width(0.0), 10.0),
            (PictureSize::Width(-4.0), 10.0),
            (PictureSize::Diagonal(f32::NAN), 10.0),
            (PictureSize::Width(4.0), 0.0),
            (PictureSize::Width(4.0), -1.0),
            (PictureSize::Width(4.0), f32::NAN),
            (PictureSize::Width(4.0), f32::INFINITY),
            (PictureSize::Width(4.0), 1e30),
            (PictureSize::Width(1e-30), 10.0),
            (PictureSize::Diagonal(1e30), 10.0),
        ] {
            let room = LastRow { picture, distance };
            assert!(!room.is_real(), "{room:?}");
            assert_eq!(room.least_size(HD, Placing::Whole, SANS), None, "{room:?}");
        }
        assert_eq!(tv(75.0, 10.0).least_size((0, 1080), Placing::Whole, SANS), None);
        assert_eq!(tv(75.0, 10.0).least_size(HD, Placing::Whole, 0.0), None);
    }
}
