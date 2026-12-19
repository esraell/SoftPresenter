//! What a key looks like, and its picture for the deck.
//!
//! A key's face is a small slide ([`slide`]): a square of the key's colour in the middle of the
//! slide, its picture, its words, and a white bar along the bottom while it is "on". The app's
//! own painter draws it as it draws a thumbnail (`Thumbs::draw_alone`), so the words are laid
//! out and drawn by the one text path the app has, in its own font. [`key_jpeg`] then cuts the
//! square out of the drawing, makes it the key's size, turns it the way the deck wants it and
//! writes the JPEG.

use std::hash::{Hash, Hasher};

use sp_model::{Align, Object, ObjectKind, Rgba, Role, Shape, Slide, SlideRect, TextStyle, VAlign};

use super::layout::{Key, color_of};

/// The colour of a key that has none of its own, and of an empty key.
const USUAL: [u8; 3] = [0x3a, 0x3f, 0x47];
/// How much of its colour a key shows while it isn't "on".
const DIMMED: f32 = 0.55;

/// The square of the slide a key's face is drawn in: the middle, as high as the slide.
const SQUARE: SlideRect = SlideRect {
    x: (sp_model::SLIDE_WIDTH - sp_model::SLIDE_HEIGHT) / 2.0,
    y: 0.0,
    w: sp_model::SLIDE_HEIGHT,
    h: sp_model::SLIDE_HEIGHT,
};

/// Everything that decides a key's picture: two keys with the same face share one drawing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Face {
    pub label: String,
    pub color: [u8; 3],
    pub picture: Option<String>,
    pub on: bool,
    /// A key with nothing on it: black.
    pub empty: bool,
}

impl Face {
    /// A key's face, "on" or not.
    pub fn of(key: &Key, on: bool) -> Face {
        Face {
            label: key.label.clone(),
            color: color_of(&key.color).unwrap_or(USUAL),
            picture: key.picture.clone(),
            on,
            empty: false,
        }
    }

    /// The face of a key with nothing on it.
    pub fn empty() -> Face {
        Face { empty: true, ..Face::default() }
    }

    /// A number that stands for this face among those a deck has been sent.
    pub fn number(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }

    /// The colour the key is filled with: its own while "on", dimmed while not.
    pub fn fill(&self) -> Rgba {
        if self.empty {
            return Rgba::BLACK;
        }
        let share = if self.on { 1.0 } else { DIMMED };
        let part = |value: u8| (f32::from(value) * share).round() as u8;
        Rgba::rgb(part(self.color[0]), part(self.color[1]), part(self.color[2]))
    }
}

fn inset(rect: SlideRect, by: f32) -> SlideRect {
    SlideRect { x: rect.x + by, y: rect.y + by, w: rect.w - 2.0 * by, h: rect.h - 2.0 * by }
}

/// The face as a slide, for the app's painter.
pub fn slide(face: &Face) -> Slide {
    let mut ground = Object::shape(Shape::Rectangle);
    ground.frame = Some(SQUARE);
    ground.fill = Some(face.fill());
    let mut objects = vec![ground];
    if face.empty {
        return Slide::new(objects);
    }
    let words = !face.label.trim().is_empty();
    // With words under it a picture has the upper part of the key, the words the rest.
    let split = SQUARE.h * 0.58;
    if let Some(file) = &face.picture {
        let place = if words { SlideRect { h: split, ..SQUARE } } else { SQUARE };
        let mut picture = Object::image(file.clone(), String::new(), 1, 1);
        picture.frame = Some(inset(place, 70.0));
        objects.push(picture);
    }
    if words {
        let place = match face.picture {
            Some(_) => SlideRect { y: split - 40.0, h: SQUARE.h - split, ..SQUARE },
            None => SQUARE,
        };
        let mut look = sp_model::Theme::builtin().templates[0].boxes[0].clone();
        look.size = 250.0;
        look.min_size = 90.0;
        look.weight = 700;
        look.fill = Rgba::WHITE;
        look.align = Align::Center;
        look.valign = VAlign::Middle;
        look.outline_width = 0.0;
        look.shadow = false;
        let mut text = Object::text(Role("key".to_owned()), face.label.clone());
        text.frame = Some(inset(place, 70.0));
        if let ObjectKind::Text { style, .. } = &mut text.kind {
            *style = TextStyle::all(&look);
        }
        objects.push(text);
    }
    if face.on {
        let mut bar = Object::shape(Shape::Rectangle);
        bar.frame = Some(SlideRect { x: SQUARE.x + 110.0, y: SQUARE.h - 120.0, w: SQUARE.w - 220.0, h: 56.0 });
        bar.fill = Some(Rgba::WHITE);
        objects.push(bar);
    }
    Slide::new(objects)
}

/// The key's picture for the deck, from the painter's drawing of [`slide`] (`width` by `height`
/// pixels of RGBA): the middle square, `size` pixels a side, mirrored as the deck wants
/// (`flip`: left to right, top to bottom), as a JPEG. `None` for pixels that aren't a drawing.
pub fn key_jpeg(rgba: Vec<u8>, width: u32, height: u32, size: u32, flip: (bool, bool)) -> Option<Vec<u8>> {
    let drawn = image::RgbaImage::from_raw(width, height, rgba)?;
    let side = width.min(height);
    let square = image::imageops::crop_imm(&drawn, (width - side) / 2, (height - side) / 2, side, side).to_image();
    let mut key = image::imageops::resize(&square, size, size, image::imageops::FilterType::CatmullRom);
    if flip.0 {
        image::imageops::flip_horizontal_in_place(&mut key);
    }
    if flip.1 {
        image::imageops::flip_vertical_in_place(&mut key);
    }
    let key = image::DynamicImage::ImageRgba8(key).into_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 92).encode_image(&key).ok()?;
    Some(jpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(label: &str, color: &str) -> Key {
        Key { label: label.to_owned(), color: color.to_owned(), ..Key::default() }
    }

    #[test]
    fn a_face_is_its_words_colour_picture_and_whether_it_is_on() {
        let off = Face::of(&key("Logo", "#1f8a4c"), false);
        let on = Face::of(&key("Logo", "#1f8a4c"), true);
        assert_ne!(off.number(), on.number(), "on is another picture");
        assert_eq!(off.number(), Face::of(&key("Logo", "#1F8A4C"), false).number(), "the same face, the same picture");
        assert_ne!(off.number(), Face::of(&key("Logo 2", "#1f8a4c"), false).number());
        assert_ne!(Face::empty().number(), Face::of(&Key::default(), false).number());
        // Its own colour while on, darker while not; a colour that can't be read is the usual one.
        assert_eq!(on.fill(), Rgba::rgb(0x1f, 0x8a, 0x4c));
        assert_eq!(off.fill(), Rgba::rgb(17, 76, 42));
        assert_eq!(Face::of(&key("x", "green"), true).fill(), Rgba::rgb(USUAL[0], USUAL[1], USUAL[2]));
        assert_eq!(Face::empty().fill(), Rgba::BLACK);
    }

    #[test]
    fn a_face_is_drawn_as_a_square_slide() {
        let inside = |object: &Object| {
            let frame = object.frame.expect("a place of its own");
            frame.x >= SQUARE.x
                && frame.y >= 0.0
                && frame.x + frame.w <= SQUARE.x + SQUARE.w
                && frame.y + frame.h <= SQUARE.h
        };
        let plain = slide(&Face::of(&key("Next", "#2f6fb5"), false));
        assert_eq!(plain.objects.len(), 2, "the ground and the words");
        assert_eq!(plain.objects[0].frame, Some(SQUARE));
        assert_eq!((SQUARE.x, SQUARE.w, SQUARE.h), (420.0, 1080.0, 1080.0));
        assert!(matches!(&plain.objects[1].kind, ObjectKind::Text { text, style, .. }
            if text == "Next" && style.fill == Some(Rgba::WHITE) && style.align == Some(Align::Center)));
        // On: a white bar is added along the bottom.
        let on = slide(&Face::of(&key("Next", "#2f6fb5"), true));
        assert_eq!(on.objects.len(), 3);
        assert_eq!(on.objects[2].fill, Some(Rgba::WHITE));
        // A picture goes over the words, or has the whole key when there are none.
        let mut with_picture = key("Logo", "");
        with_picture.picture = Some("logo.png".to_owned());
        let both = slide(&Face::of(&with_picture, false));
        assert!(matches!(&both.objects[1].kind, ObjectKind::Image { file, .. } if file == "logo.png"));
        let (picture, words) = (both.objects[1].frame.expect("placed"), both.objects[2].frame.expect("placed"));
        assert!(picture.y + picture.h <= words.y + 1.0, "the words are under the picture");
        with_picture.label.clear();
        let alone = slide(&Face::of(&with_picture, false));
        assert_eq!(alone.objects.len(), 2);
        for drawn in [&plain, &on, &both, &alone] {
            assert!(drawn.objects.iter().all(inside));
        }
        assert_eq!(slide(&Face::empty()).objects.len(), 1, "an empty key is its ground alone");
    }

    #[test]
    fn the_drawing_becomes_the_decks_jpeg() {
        // A drawing 480 by 270: grey outside the middle square; inside it red, with the top left
        // quarter of the square green.
        let (width, height) = (480u32, 270u32);
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let pixel = match x {
                    x if !(105..375).contains(&x) => [90, 90, 90, 255],
                    x if x < 240 && y < 135 => [0, 255, 0, 255],
                    _ => [255, 0, 0, 255],
                };
                rgba.extend_from_slice(&pixel);
            }
        }
        let read = |jpeg: &[u8]| image::load_from_memory(jpeg).expect("a JPEG").into_rgb8();
        let green = |pixel: &image::Rgb<u8>| pixel[1] > 200 && pixel[0] < 60;
        let red = |pixel: &image::Rgb<u8>| pixel[0] > 200 && pixel[1] < 60;
        let upright = read(&key_jpeg(rgba.clone(), width, height, 96, (false, false)).expect("a key"));
        assert_eq!(upright.dimensions(), (96, 96));
        assert!(green(upright.get_pixel(20, 20)) && red(upright.get_pixel(75, 20)) && red(upright.get_pixel(20, 75)));
        assert!(red(upright.get_pixel(2, 90)) && red(upright.get_pixel(93, 5)), "nothing from outside the square");
        // An XL wants it turned half round: the green quarter is at the bottom right.
        let turned = read(&key_jpeg(rgba.clone(), width, height, 96, (true, true)).expect("a key"));
        assert!(green(turned.get_pixel(75, 75)) && red(turned.get_pixel(20, 20)) && red(turned.get_pixel(75, 20)));
        // Another deck's size.
        assert_eq!(
            read(&key_jpeg(rgba.clone(), width, height, 72, (true, true)).expect("a key")).dimensions(),
            (72, 72)
        );
        // Pixels that aren't a whole drawing make none.
        assert_eq!(key_jpeg(rgba[..100].to_vec(), width, height, 96, (false, false)), None);
    }
}
