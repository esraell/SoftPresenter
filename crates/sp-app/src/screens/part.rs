//! A screen that uses only a part of its display: an LED wall's processor is often sent an
//! ordinary picture and shows a part of it, at a place its installer set. The picture is drawn
//! at that part's own size and put there pixel for pixel, with black everywhere else.

use serde::{Deserialize, Serialize};

/// The smallest part drawn, in pixels each way: anything smaller is a number still being typed
/// or a mistake, and would leave the screen as good as empty.
pub const SMALLEST: u32 = 32;
/// The largest number taken for a size or a place: wider than any display.
pub const LARGEST: u32 = 16_384;

/// The part of a display a screen uses, in the display's own pixels. The numbers are kept as
/// they were given, also while the whole display is used; [`Part::on`] says what is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub used: bool,
    pub wide: u32,
    pub high: u32,
    pub left: u32,
    pub top: u32,
}

impl Part {
    /// The whole of a display of a size: what a part starts as, so that nothing the audience
    /// sees changes until a number does.
    pub fn whole((wide, high): (u32, u32)) -> Part {
        Part { used: true, wide, high, left: 0, top: 0 }
    }

    /// Where its picture goes on a display of a size: left, top, width and height. Always a part
    /// of the display that is really there: one too large is made smaller, and one that would
    /// stand over an edge is moved in, so that no number leaves the audience without a picture.
    pub fn on(&self, (w, h): (u32, u32)) -> [u32; 4] {
        let along = |size: u32, from: u32, of: u32| {
            let size = size.max(SMALLEST).min(of);
            (from.min(of - size), size)
        };
        let (left, wide) = along(self.wide, self.left, w);
        let (top, high) = along(self.high, self.top, h);
        [left, top, wide, high]
    }

    /// Whether a display of a size has room for it just as it was given.
    pub fn fits(&self, size: (u32, u32)) -> bool {
        self.on(size) == [self.left, self.top, self.wide, self.high]
    }

    /// What a command's four numbers ask for: "1920,384,0,348".
    pub fn parse(words: &str) -> Result<Part, String> {
        let not =
            || format!("part is off, on, or four numbers in the display's pixels: wide,high,left,top, not {words}.");
        let numbers: Vec<u32> =
            words.split(',').map(|word| word.trim().parse()).collect::<Result<_, _>>().map_err(|_| not())?;
        let [wide, high, left, top] = numbers[..] else { return Err(not()) };
        if wide < SMALLEST || high < SMALLEST {
            return Err(format!("A part is at least {SMALLEST} pixels wide and high."));
        }
        if numbers.iter().any(|number| *number > LARGEST) {
            return Err(format!("A part's numbers are at most {LARGEST}."));
        }
        Ok(Part { used: true, wide, high, left, top })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(wide: u32, high: u32, left: u32, top: u32) -> Part {
        Part { used: true, wide, high, left, top }
    }

    #[test]
    fn a_part_that_fits_is_put_where_it_was_asked_for() {
        for (asked, display) in [
            (part(1920, 384, 0, 348), (1920, 1080)),
            (part(768, 128, 1152, 952), (1920, 1080)),
            (part(2432, 640, 704, 760), (3840, 2160)),
            (part(1920, 1080, 0, 0), (1920, 1080)),
        ] {
            assert_eq!(asked.on(display), [asked.left, asked.top, asked.wide, asked.high]);
            assert!(asked.fits(display));
        }
    }

    #[test]
    fn no_numbers_put_any_of_a_part_off_the_display_or_leave_nothing() {
        let numbers = [0, 1, 31, 32, 384, 1080, 1920, 5000, LARGEST, u32::MAX];
        for display in [(1920, 1080), (3840, 2160), (256, 1152), (20, 10), (1, 1)] {
            for wide in numbers {
                for high in numbers {
                    for left in numbers {
                        for top in numbers {
                            let asked = part(wide, high, left, top);
                            let [x, y, w, h] = asked.on(display);
                            assert!(w >= SMALLEST.min(display.0) && h >= SMALLEST.min(display.1), "{asked:?}");
                            assert!(x + w <= display.0 && y + h <= display.1, "{asked:?} on {display:?}");
                        }
                    }
                }
            }
        }
        assert_eq!(part(2432, 640, 0, 0).on((1920, 1080)), [0, 0, 1920, 640]);
        assert_eq!(part(768, 128, 1800, 1000).on((1920, 1080)), [1152, 952, 768, 128]);
        assert!(!part(768, 128, 1800, 1000).fits((1920, 1080)));
    }

    #[test]
    fn a_parts_numbers_are_read_and_wrong_ones_refused() {
        let wall = part(1920, 384, 0, 348);
        assert_eq!(Part::parse("1920,384,0,348"), Ok(wall));
        for wrong in ["", "1920", "1920,384", "1920,384,0", "1920,384,0,-1", "a,b,c,d", "1920,384,0,0,0", "10,384,0,0"]
        {
            assert!(Part::parse(wrong).is_err(), "{wrong}");
        }
        assert!(Part::parse("99999,384,0,0").is_err());
    }
}
