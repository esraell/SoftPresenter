//! The wall test picture: what an installer needs to see on an LED wall, or on any screen,
//! drawn at the screen's own size and never as a slide. Its true edge, one pixel wide; numbered
//! squares, a cross through the middle and a circle that must look round; grey steps; lines one
//! pixel wide, which blur where anything scales the picture; a bar that moves; and the
//! screen's name, size and refresh in words. Shown only when somebody asks for it.

use sp_model::{Align, Object, Rgba, Role, Slide, SlideRect, TextStyle, Theme, Uuid};
use sp_render::Fonts;
use sp_render::vello::Scene;
use sp_render::vello::kurbo::{Affine, Circle, Rect, Stroke};
use sp_render::vello::peniko::{Color, Fill};

/// Which screens show the wall test picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallTest {
    /// Every screen that goes out, audience and stage.
    All,
    One(Uuid),
}

impl WallTest {
    pub fn covers(self, screen: Uuid) -> bool {
        self == WallTest::All || self == WallTest::One(screen)
    }
}

/// A screen that shows it, as the screens' thread is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tested {
    pub id: Uuid,
    /// The screen whose size it has: itself, or the room's for "What the room sees" (nil).
    pub of: Uuid,
    pub name: String,
    /// The display's refresh or the rate it is sent at, in words; empty where it isn't known.
    pub rate: String,
}

const DARK: Color = Color::from_rgb8(0x18, 0x18, 0x18);
const LIGHTER: Color = Color::from_rgb8(0x38, 0x38, 0x38);
const LINE: Color = Color::from_rgb8(0xff, 0xff, 0xff);
const ROUND: Color = Color::from_rgb8(0xff, 0xc8, 0x00);
const MOVING: Color = Color::from_rgb8(0x00, 0xd0, 0xff);

/// How far above the middle the one-pixel lines begin, as a share of the screen's short side.
const LINES_ABOVE: f64 = 0.42;

/// How far the bar moves in a second, in pixels: eight at each refresh of a 60 Hz display.
const BAR_SPEED: f64 = 480.0;

/// The most numbered squares: their numbers can still be read out, and are soon drawn.
const MOST_SQUARES: u32 = 500;

/// The side of the numbered squares on a screen of a size: three of them the short way or more,
/// but on a long narrow strip, where that would be too many.
fn square(w: u32, h: u32) -> u32 {
    let most = w.min(h) / 3;
    let mut side = [384, 256, 192, 128, 96, 64, 32].into_iter().find(|side| *side <= most).unwrap_or(16);
    while w.div_ceil(side) * h.div_ceil(side) > MOST_SQUARES {
        side *= 2;
    }
    side
}

fn fill(scene: &mut Scene, [x, y, w, h]: [f64; 4], color: Color) {
    scene.fill(Fill::NonZero, Affine::IDENTITY, color, None, &Rect::new(x, y, x + w, y + h));
}

/// Words in a box of the picture's own pixels, for a slide laid over it.
fn words(text: &str, [x, y, w, h]: [f64; 4], size: f64, (left, top, scale): (f64, f64, f64)) -> Object {
    let mut look = Theme::builtin().templates[0].boxes[0].clone();
    look.size = (size / scale) as f32;
    look.min_size = (size / scale / 4.0) as f32;
    look.weight = 600;
    look.fill = Rgba::WHITE;
    look.align = Align::Center;
    look.outline_width = 0.0;
    let mut object = Object::text(Role("wall test".to_owned()), text);
    object.frame = Some(SlideRect {
        x: ((x - left) / scale) as f32,
        y: ((y - top) / scale) as f32,
        w: (w / scale) as f32,
        h: (h / scale) as f32,
    });
    if let Some(style) = object.text_style_mut() {
        *style = TextStyle::all(&look);
    }
    object
}

/// All of the picture that stands still, `w` by `h` pixels.
pub fn still(fonts: &mut Fonts, theme: &Theme, name: &str, about: &str, (w, h): (u32, u32)) -> Scene {
    let mut scene = Scene::new();
    let (wide, high) = (f64::from(w), f64::from(h));
    let short = wide.min(high);
    fill(&mut scene, [0.0, 0.0, wide, high], DARK);
    let (left, top, fitted, _) = sp_render::fit_rect(w, h);
    let place = (left, top, fitted / f64::from(sp_model::SLIDE_WIDTH));
    let mut said = Vec::new();
    // The squares count from the top left; one cut short at the right or the bottom is where
    // the screen really ends.
    let side = square(w, h);
    let across = w.div_ceil(side);
    for row in 0..h.div_ceil(side) {
        for column in 0..across {
            let (x, y) = (f64::from(column * side), f64::from(row * side));
            let size = f64::from(side);
            if (row + column) % 2 == 1 {
                fill(&mut scene, [x, y, size.min(wide - x), size.min(high - y)], LIGHTER);
            }
            if x + size * 0.5 <= wide && y + size * 0.4 <= high {
                let number = (row * across + column + 1).to_string();
                said.push(words(&number, [x, y, size * 0.5, size * 0.4], size * 0.2, place));
            }
        }
    }
    // (Their numbers lie under all that follows, which may stand over a square's corner.)
    scene.append(&sp_render::build_overlay(fonts, &Slide::new(said), theme, w, h), None);
    // The middle, on the pixel: two wide where the size is even, one where it is odd.
    let middle = |size: u32| (f64::from((size - 1) / 2), if size.is_multiple_of(2) { 2.0 } else { 1.0 });
    let ((x, thick_x), (y, thick_y)) = (middle(w), middle(h));
    fill(&mut scene, [x, 0.0, thick_x, high], LINE);
    fill(&mut scene, [0.0, y, wide, thick_y], LINE);
    let round = Circle::new((wide / 2.0, high / 2.0), short * 0.48);
    scene.stroke(&Stroke::new((short / 200.0).max(2.0)), Affine::IDENTITY, ROUND, None, &round);
    // The true edge: the outermost pixels, and nothing else.
    fill(&mut scene, [0.0, 0.0, wide, 1.0], LINE);
    fill(&mut scene, [0.0, high - 1.0, wide, 1.0], LINE);
    fill(&mut scene, [0.0, 0.0, 1.0, high], LINE);
    fill(&mut scene, [wide - 1.0, 0.0, 1.0, high], LINE);
    // Lines one pixel wide with one pixel between them, upright and lying, beside the cross.
    let patch = ((short * 0.14) / 2.0).floor() * 2.0;
    let patch_top = (high * 0.5 - short * LINES_ABOVE).floor();
    let left_patch = x - 4.0 - patch;
    let right_patch = x + thick_x + 4.0;
    for from in [left_patch, right_patch] {
        fill(&mut scene, [from, patch_top, patch, patch], Color::BLACK);
    }
    for line in 0..(patch / 2.0) as u32 {
        let along = f64::from(line) * 2.0;
        fill(&mut scene, [left_patch + along, patch_top, 1.0, patch], LINE);
        fill(&mut scene, [right_patch, patch_top + along, patch, 1.0], LINE);
    }
    // Grey from black to white in eleven steps.
    let step = (short * 0.5 / 11.0).floor().max(1.0);
    let steps_left = ((wide - step * 11.0) / 2.0).floor();
    let (steps_top, steps_high) = ((high * 0.5 + short * 0.3).floor(), (short * 0.1).floor());
    fill(&mut scene, [steps_left - 1.0, steps_top - 1.0, step * 11.0 + 2.0, steps_high + 2.0], LINE);
    for at in 0..11u32 {
        let grey = ((at * 255 + 5) / 10) as u8;
        let color = Color::from_rgb8(grey, grey, grey);
        fill(&mut scene, [steps_left + f64::from(at) * step, steps_top, step, steps_high], color);
    }
    // Its name, size and rate, between the middle and the greys: all inside the circle, which
    // is seen whole, as is the middle of the cross.
    let size = short * 0.095;
    let card = (short * 0.8).floor();
    let (card_left, card_top) = (((wide - card) / 2.0).floor(), (high * 0.5 + short * 0.04).ceil());
    fill(&mut scene, [card_left, card_top, card, (size * 2.3).floor()], Color::BLACK);
    let said = vec![
        words(name, [card_left, card_top, card, size * 1.3], size, place),
        words(about, [card_left, card_top + size * 1.3, card, size * 0.9], size * 0.6, place),
    ];
    scene.append(&sp_render::build_overlay(fonts, &Slide::new(said), theme, w, h), None);
    scene
}

/// The bar, `seconds` after the picture went up: it goes across and begins again, a whole
/// number of pixels at a time, so that it is always sharp.
pub fn bar(scene: &mut Scene, seconds: f64, (w, h): (u32, u32)) {
    let (wide, high) = (f64::from(w), f64::from(h));
    let across = (wide.min(high) / 80.0).floor().max(2.0);
    let from = (seconds * BAR_SPEED).rem_euclid(wide).floor();
    fill(scene, [from, 0.0, across.min(wide - from), high], MOVING);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Of every shape a wall may have, and the oddest: it is built, its squares are numbered,
    /// and there are never so many that it could not be drawn.
    #[test]
    fn it_is_built_for_any_size() {
        let (mut fonts, theme) = (Fonts::bundled_only(), Theme::builtin());
        for (w, h) in [
            (1920, 1080),
            (3840, 2160),
            (1920, 384),
            (2432, 640),
            (3840, 1080),
            (2688, 1152),
            (256, 1152),
            (32, 32),
            (1, 1),
            (7680, 64),
            (16384, 32),
            (32, 16384),
        ] {
            let mut scene = still(&mut fonts, &theme, "Wall", "1 × 1, 60 Hz", (w, h));
            bar(&mut scene, 1.25, (w, h));
            let side = square(w, h);
            assert!(w.div_ceil(side) * h.div_ceil(side) <= MOST_SQUARES, "{w}x{h}: too many squares");
        }
        assert_eq!((square(1920, 384), square(1920, 1080), square(256, 1152)), (128, 256, 64));
    }

    #[test]
    fn it_covers_every_screen_or_the_one_asked_for() {
        let (one, other) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert!(WallTest::All.covers(one) && WallTest::All.covers(other));
        assert!(WallTest::One(one).covers(one) && !WallTest::One(one).covers(other));
    }
    /// As painted: the outermost pixels are the edge and the next ones not, the cross is on the
    /// middle, every other line is white and the ones between black, and the bar is where it
    /// should be. With `SP_WALL_PICTURES=<folder>` the pictures are kept, to look at.
    #[test]
    fn its_edge_middle_and_lines_are_on_the_very_pixels() {
        let (mut fonts, theme) = (Fonts::bundled_only(), Theme::builtin());
        let mut painter = sp_render::ProcessorPainter::new();
        for (w, h) in
            [(1920u32, 1080u32), (1920, 384), (2432, 640), (3840, 1080), (2688, 1152), (256, 1152), (641, 361)]
        {
            let about = format!("{w} \u{d7} {h}, 60 Hz");
            let mut scene = still(&mut fonts, &theme, "Wall", &about, (w, h));
            // 20 frames of a 60 Hz display after it went up.
            bar(&mut scene, 20.0 / 60.0 + 0.001, (w, h));
            let pixels = painter.paint(&scene, w, h, false, &[]).expect("painted").to_vec();
            if let Some(folder) = std::env::var_os("SP_WALL_PICTURES") {
                let file =
                    std::fs::File::create(std::path::Path::new(&folder).join(format!("test-picture-{w}x{h}.png")));
                let mut png = png::Encoder::new(std::io::BufWriter::new(file.expect("file")), w, h);
                png.set_color(png::ColorType::Rgba);
                png.set_depth(png::BitDepth::Eight);
                png.write_header().and_then(|mut to| to.write_image_data(&pixels)).expect("written");
            }
            let at = |x: u32, y: u32| {
                let from = ((y * w + x) * 4) as usize;
                [pixels[from], pixels[from + 1], pixels[from + 2]]
            };
            let (white, bar_at) = ([255, 255, 255], 160 % w);
            let clear_of_bar = |x: u32| x + 40 < bar_at || x > bar_at + 40;
            for x in (0..w).filter(|x| clear_of_bar(*x)) {
                assert_eq!((at(x, 0), at(x, h - 1)), (white, white), "{w}x{h}: the edge at {x}");
            }
            for y in 0..h {
                assert_eq!((at(0, y), at(w - 1, y)), (white, white), "{w}x{h}: the edge at row {y}");
            }
            assert_ne!(at(w / 2 + 7, 1), white, "{w}x{h}: the edge is one pixel");
            assert_ne!(at(1, h / 2 + 7), white, "{w}x{h}: the edge is one pixel");
            assert_eq!((at((w - 1) / 2, 3), at(w / 2, 3)), (white, white), "{w}x{h}: the middle");
            assert_eq!((at(3, (h - 1) / 2), at(3, h / 2)), (white, white), "{w}x{h}: the middle");
            assert_eq!(at((w - 1) / 2, (h - 1) / 2), white, "{w}x{h}: where the cross meets");
            // The circle is whole: seen all round, but where the bar or the cross stands on it.
            let radius = f64::from(w.min(h)) * 0.48;
            for degrees in (0..360).filter(|degrees| degrees % 90 > 3 && degrees % 90 < 87) {
                let (down, across) = f64::from(degrees).to_radians().sin_cos();
                let (x, y) = (f64::from(w) / 2.0 + across * radius, f64::from(h) / 2.0 + down * radius);
                // (Its yellow, or some of it: the line may cover the pixel only in part.)
                let [red, _, blue] = at(x as u32, y as u32);
                if clear_of_bar(x as u32) {
                    assert!(red > blue.saturating_add(60), "{w}x{h}: the circle at {degrees} degrees");
                }
            }
            assert_eq!(at(bar_at, 5), [0x00, 0xd0, 0xff], "{w}x{h}: the bar");
            // Down the middle of the lying lines, white and black take turns.
            let short = f64::from(w.min(h));
            let top = (f64::from(h) * 0.5 - short * LINES_ABOVE).floor() as u32;
            let (x, lines) = (w / 2 + 8, ((short * 0.14 / 2.0).floor() * 2.0) as u32);
            for line in 0..lines {
                let expected = if line % 2 == 0 { white } else { [0, 0, 0] };
                assert_eq!(at(x, top + line), expected, "{w}x{h}: line {line}");
            }
        }
    }
}
