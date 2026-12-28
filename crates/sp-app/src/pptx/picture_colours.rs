//! Pictures whose colours the file changes, grey or in two tones, and fills of a small pattern:
//! both made into a picture as they come in, so that every version draws them.

use image::RgbaImage;

use super::*;

/// The most changes to one picture's colours: there are five kinds.
const MOST_CHANGES: usize = 5;

/// What is done to a picture's colours, in the order the file has it.
pub(super) type Changes = [Option<Change>; MOST_CHANGES];

/// Shares are in thousandths of a percent, as the file has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Change {
    Grey,
    /// White from this brightness on, and black below it.
    BlackAndWhite(i32),
    /// From the first colour, where the picture is black, to the second.
    TwoTones([u8; 3], [u8; 3]),
    /// Every dot of the first colour is of the second.
    Replaced([u8; 3], [u8; 4]),
    /// Brighter and with more contrast, or less.
    Lit(i32, i32),
}

/// The changes a `blip` has.
pub(super) fn changes(blip: Option<Node>, colours: &Colours) -> Changes {
    let mut all = Changes::default();
    let elements = blip.into_iter().flat_map(|blip| blip.children()).filter(Node::is_element).take(MOST_LEVELS);
    let share =
        |node: Node, name: &str, usual: f64| num(node, name).unwrap_or(usual).clamp(-100_000.0, 100_000.0) as i32;
    let read = elements.filter_map(|change| match change.tag_name().name() {
        "grayscl" => Some(Change::Grey),
        "biLevel" => Some(Change::BlackAndWhite(share(change, "thresh", 50_000.0))),
        "duotone" => {
            let mut two = change.children().filter(Node::is_element).filter_map(|node| colours.of(node));
            let (dark, light) = (two.next()?, two.next()?);
            Some(Change::TwoTones([dark.r, dark.g, dark.b], [light.r, light.g, light.b]))
        }
        "clrChange" => {
            let from = colours.inside(child(change, "clrFrom")?)?;
            let to = colours.inside(child(change, "clrTo")?)?;
            Some(Change::Replaced([from.r, from.g, from.b], [to.r, to.g, to.b, to.a]))
        }
        "lum" => Some(Change::Lit(share(change, "bright", 0.0), share(change, "contrast", 0.0)))
            .filter(|lit| *lit != Change::Lit(0, 0)),
        _ => None,
    });
    for (place, change) in all.iter_mut().zip(read) {
        *place = Some(change);
    }
    all
}

/// Whether a change makes some of a picture clear.
pub(super) fn clears(changes: &Changes) -> bool {
    changes.iter().flatten().any(|change| matches!(change, Change::Replaced(_, [.., alpha]) if *alpha < 255))
}

/// How bright a colour is, from 0 to 255.
fn brightness([r, g, b]: [u8; 3]) -> u8 {
    ((u32::from(r) * 77 + u32::from(g) * 151 + u32::from(b) * 28) >> 8) as u8
}

/// How each brightness looks once lit so.
fn lit(bright: i32, contrast: i32) -> [u8; 256] {
    let (bright, contrast) = (f64::from(bright) / 100_000.0, f64::from(contrast) / 100_000.0);
    let steep = if contrast > 0.0 { 1.0 / (1.0 - contrast).max(0.004) } else { 1.0 + contrast };
    // Paled, a picture is brighter by less: washed out (70 and -70) its black is the light grey (204)
    // PowerPoint shows, and its white stays white.
    let up = if contrast < 0.0 { bright * (1.0 + steep) / 2.0 } else { bright };
    std::array::from_fn(|at| (((at as f64 / 255.0 - 0.5) * steep + 0.5 + up) * 255.0).round().clamp(0.0, 255.0) as u8)
}

pub(super) fn change_all(picture: &mut RgbaImage, changes: &Changes) {
    for change in changes.iter().flatten() {
        let table = if let Change::Lit(bright, contrast) = change { lit(*bright, *contrast) } else { [0; 256] };
        for dot in picture.pixels_mut() {
            let [r, g, b, a] = dot.0;
            let colour = match change {
                Change::Grey => [brightness([r, g, b]); 3],
                Change::BlackAndWhite(from) => {
                    let white = i32::from(brightness([r, g, b])) * 100_000 >= *from * 255;
                    [if white { 255 } else { 0 }; 3]
                }
                Change::TwoTones(dark, light) => {
                    let share = u32::from(brightness([r, g, b]));
                    std::array::from_fn(|at| {
                        ((u32::from(dark[at]) * (255 - share) + u32::from(light[at]) * share + 127) / 255) as u8
                    })
                }
                Change::Replaced(from, to) => {
                    if [r, g, b] == *from {
                        dot.0 = [to[0], to[1], to[2], (u16::from(to[3]) * u16::from(a) / 255) as u8];
                    }
                    continue;
                }
                Change::Lit(..) => [r, g, b].map(|part| table[usize::from(part)]),
            };
            dot.0 = [colour[0], colour[1], colour[2], a];
        }
    }
}

/// A picture with its colours changed, as a file and its ending. `None` when it can't be read or
/// is too large.
pub(super) fn changed(bytes: &[u8], changes: &Changes) -> Option<(Vec<u8>, &'static str)> {
    let bounds = Bounds { pixels: crate::deck::MOST_PIXELS, ..Bounds::default() };
    let way = crate::picture_reading::Way::Stored;
    let picture = crate::picture_reading::pixels(std::io::Cursor::new(bytes), 0, way, &bounds).ok()?;
    let mut picture = picture.into_rgba8();
    change_all(&mut picture, changes);
    let mut file = std::io::Cursor::new(Vec::new());
    // A photo stays one: as a PNG it would be many times as large.
    if bytes.starts_with(b"\xff\xd8") && !clears(changes) {
        let photo = image::DynamicImage::ImageRgba8(picture).into_rgb8();
        photo.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 95)).ok()?;
        return Some((file.into_inner(), "jpg"));
    }
    picture.write_to(&mut file, image::ImageFormat::Png).ok()?;
    Some((file.into_inner(), "png"))
}

/// How large one dot of a pattern is, in slide units.
const DOT: u32 = 2;

/// The fill of small dots (`pattFill`) that a shape or a background has: which, and its two colours.
pub(super) fn pattern<'a>(holder: Node<'a, '_>, colours: &Colours) -> Option<(&'a str, Rgba, Rgba)> {
    let fill = child(holder, "pattFill")?;
    let front = colours.inside(child(fill, "fgClr")?)?;
    let behind = child(fill, "bgClr").and_then(|c| colours.inside(c)).unwrap_or(Rgba::WHITE);
    let name = fill.attribute("prst").filter(|name| rows(name).is_some())?;
    Some((name, front, behind))
}

/// A pattern's eight rows of eight dots, the first dot the highest bit: drawn from what its name
/// says.
fn rows(name: &str) -> Option<[u8; 8]> {
    // Which dots come first as a shade gets darker, spread as evenly as can be.
    let turn = |x: u32, y: u32| {
        (0..3).fold(0, |sum, bit| sum + ((((x ^ y) >> bit & 1) * 2 + (y >> bit & 1)) << (2 * (2 - bit))))
    };
    let at = |on: &dyn Fn(u32, u32) -> bool| {
        Some(std::array::from_fn(|y| (0..8).fold(0, |row, x| row << 1 | u8::from(on(x, y as u32)))))
    };
    if let Some(share) = name.strip_prefix("pct") {
        let share = share.parse::<u32>().ok().filter(|share| (1..=99).contains(share))?;
        return at(&|x, y| turn(x, y) * 100 < share * 64);
    }
    let (up, down) = (|x: u32, y: u32| (x + y) % 8, |x: u32, y: u32| (x + 8 - y) % 8);
    match name {
        "horz" => at(&|_, y| y == 0),
        "ltHorz" => at(&|_, y| y % 4 == 0),
        "narHorz" => at(&|_, y| y % 2 == 0),
        "dkHorz" => at(&|_, y| y % 4 < 2),
        "vert" => at(&|x, _| x == 0),
        "ltVert" => at(&|x, _| x % 4 == 0),
        "narVert" => at(&|x, _| x % 2 == 0),
        "dkVert" => at(&|x, _| x % 4 < 2),
        "dashHorz" => at(&|x, y| y % 4 == 0 && (x / 4 + y / 4) % 2 == 0),
        "dashVert" => at(&|x, y| x % 4 == 0 && (x / 4 + y / 4) % 2 == 0),
        "upDiag" => at(&|x, y| up(x, y) == 0),
        "dnDiag" => at(&|x, y| down(x, y) == 0),
        "ltUpDiag" => at(&|x, y| up(x, y) % 4 == 0),
        "ltDnDiag" => at(&|x, y| down(x, y) % 4 == 0),
        "dkUpDiag" => at(&|x, y| up(x, y) % 4 < 2),
        "dkDnDiag" => at(&|x, y| down(x, y) % 4 < 2),
        "wdUpDiag" => at(&|x, y| up(x, y) < 3),
        "wdDnDiag" => at(&|x, y| down(x, y) < 3),
        "dashUpDiag" => at(&|x, y| up(x, y) % 4 == 0 && y < 4),
        "dashDnDiag" => at(&|x, y| down(x, y) % 4 == 0 && y < 4),
        "cross" | "lgGrid" => at(&|x, y| x == 0 || y == 0),
        "smGrid" => at(&|x, y| x % 4 == 0 || y % 4 == 0),
        "dotGrid" => at(&|x, y| (x == 0 && y % 2 == 0) || (y == 0 && x % 2 == 0)),
        "diagCross" | "openDmnd" => at(&|x, y| up(x, y) == 0 || down(x, y) == 0),
        "dotDmnd" => at(&|x, y| (up(x, y) == 0 || down(x, y) == 0) && x % 2 == 0),
        "solidDmnd" => at(&|x, y| x.abs_diff(4) + y.abs_diff(4) < 4),
        "smCheck" => at(&|x, y| (x / 2 + y / 2) % 2 == 0),
        "lgCheck" => at(&|x, y| (x / 4 + y / 4) % 2 == 0),
        "horzBrick" => at(&|x, y| y % 4 == 0 || x == y / 4 * 4),
        "diagBrick" => at(&|x, y| up(x, y) == 0 || (down(x, y) == 0 && y < 4)),
        "zigZag" => at(&|x, y| y % 4 == x.min(7 - x)),
        "wave" => at(&|x, y| y % 4 == [1, 0, 0, 1, 2, 3, 3, 2][x as usize]),
        "trellis" => at(&|x, y| y % 2 == 0 || (x + y / 2 * 2) % 4 < 2),
        "weave" => at(&|x, y| up(x, y) % 4 == 0 || matches!(down(x, y), 1 | 2)),
        "plaid" => at(&|x, y| if y < 4 { (x + y) % 2 == 0 } else { x < 4 }),
        "sphere" => at(&|x, y| (x / 4 + y / 4) % 2 == 0 && (x % 4, y % 4) != (1, 1)),
        "shingle" => at(&|x, y| up(x, y) == 0 || (down(x, y) == 0 && x < 4)),
        "divot" => at(&|x, y| matches!((x, y), (3, 1) | (4, 2) | (3, 3) | (0, 5) | (7, 6) | (0, 7))),
        "smConfetti" => at(&|x, y| [0, 4, 1, 6, 3, 7, 2, 5][y as usize] == x),
        "lgConfetti" => at(&|x, y| {
            let near = |(left, top): &(u32, u32)| (x + 8 - left) % 8 < 2 && (y + 8 - top) % 8 < 2;
            [(0, 0), (4, 1), (6, 4), (2, 5)].iter().any(near)
        }),
        _ => None,
    }
}

impl SlideCx<'_, '_> {
    /// A box all over in a pattern, as a picture.
    pub(super) fn pattern_object(&mut self, name: &str, frame: SlideRect, of: (&str, Rgba, Rgba)) -> Option<Object> {
        if !(1.0..=WIDEST_REPEATED).contains(&frame.w) || !(1.0..=WIDEST_REPEATED).contains(&frame.h) {
            return None;
        }
        let (pattern, front, behind) = of;
        let size = [frame.w.round() as u32, frame.h.round() as u32];
        let bits = |colour: Rgba| u32::from_be_bytes([colour.r, colour.g, colour.b, colour.a]);
        // (No part of a package is called so.)
        let parts = [bits(front), bits(behind), 0, 0];
        let key = (format!("pattern:{pattern}"), parts, size, [[0; 2]; 3], [false; 2], Changes::default());
        let known = self.reader.repeated.borrow().get(&key).cloned();
        let mut make = || {
            let counts = self.reader.counts;
            let dots = (size[0] as usize * size[1] as usize).div_ceil(1_000);
            if !counts.add(|now| &mut now.cut, 1) || !counts.add(|now| &mut now.unpacked, dots) {
                return None;
            }
            let rows = rows(pattern)?;
            let [front, behind] = [front, behind].map(|c| image::Rgba([c.r, c.g, c.b, c.a]));
            let all = RgbaImage::from_fn(size[0], size[1], |x, y| {
                let on = (rows[(y / DOT % 8) as usize] >> (7 - x / DOT % 8)) & 1 == 1;
                if on { front } else { behind }
            });
            let mut png = std::io::Cursor::new(Vec::new());
            all.write_to(&mut png, image::ImageFormat::Png).ok()?;
            let kept = (self.save)(png.get_ref(), "png", None).ok()?;
            counts.add(|now| &mut now.cut_size, kept.1 as usize);
            Some(kept)
        };
        let kept = known.unwrap_or_else(&mut make);
        self.reader.repeated.borrow_mut().insert(key, kept.clone());
        let mut object = base_object(name, frame);
        object.kind = ObjectKind::image(kept?.0, None, ImageFit::Stretch);
        Some(object)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dot(changes: &[Change], colour: [u8; 4]) -> [u8; 4] {
        let mut all = Changes::default();
        for (place, change) in all.iter_mut().zip(changes) {
            *place = Some(*change);
        }
        let mut picture = RgbaImage::from_pixel(1, 1, image::Rgba(colour));
        change_all(&mut picture, &all);
        picture.get_pixel(0, 0).0
    }

    #[test]
    fn a_pictures_colours_are_changed_and_its_clear_parts_stay_clear() {
        assert_eq!(dot(&[Change::Grey], [255, 0, 0, 128]), [76, 76, 76, 128]);
        assert_eq!(dot(&[Change::BlackAndWhite(50_000)], [128, 128, 128, 0]), [255, 255, 255, 0]);
        assert_eq!(dot(&[Change::BlackAndWhite(75_000)], [128, 128, 128, 255]), [0, 0, 0, 255]);
        let two = Change::TwoTones([0, 0, 100], [200, 255, 255]);
        assert_eq!(dot(&[two], [0, 0, 0, 255]), [0, 0, 100, 255]);
        assert_eq!(dot(&[two], [255, 255, 255, 255]), [200, 255, 255, 255]);
        let cleared = Change::Replaced([255, 255, 255], [255, 255, 255, 0]);
        assert_eq!((dot(&[cleared], [255; 4])[3], dot(&[cleared], [254, 255, 255, 255])[3]), (0, 255));
        // Washed out; brighter; all the contrast there is.
        assert_eq!(dot(&[Change::Lit(70_000, -70_000)], [0, 100, 255, 255]), [205, 235, 255, 255]);
        assert_eq!(dot(&[Change::Lit(20_000, 0)], [0, 100, 255, 255]), [51, 151, 255, 255]);
        assert_eq!(dot(&[Change::Lit(0, 100_000)], [120, 135, 255, 255]), [0, 255, 255, 255]);
        // One after another.
        assert_eq!(dot(&[Change::Grey, two], [255, 0, 0, 255])[0], 60);
    }

    #[test]
    fn every_pattern_has_two_colours_and_a_shade_is_as_dark_as_its_name_says() {
        let on = |name: &str| rows(name).unwrap().iter().map(|row| row.count_ones()).sum::<u32>();
        for share in [5, 10, 20, 25, 30, 40, 50, 60, 70, 75, 80, 90] {
            let dots = on(&format!("pct{share}"));
            assert!((dots * 100).abs_diff(share * 64) <= 100, "{share}: {dots}");
        }
        let names = "horz vert ltHorz ltVert dkHorz dkVert narHorz narVert dashHorz dashVert cross dnDiag upDiag \
                     ltDnDiag ltUpDiag dkDnDiag dkUpDiag wdDnDiag wdUpDiag dashDnDiag dashUpDiag diagCross smCheck \
                     lgCheck smGrid lgGrid dotGrid smConfetti lgConfetti horzBrick diagBrick solidDmnd openDmnd \
                     dotDmnd plaid sphere weave divot shingle wave trellis zigZag";
        for name in names.split_whitespace() {
            assert!((1..64).contains(&on(name)), "{name}");
        }
        assert_eq!((rows("pct"), rows("pct0"), rows("other")), (None, None, None));
    }
}
