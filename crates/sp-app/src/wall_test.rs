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

/// How large a number is, as a share of its square's side.
const NUMBER: f64 = 0.2;

/// How far the bar moves in a second, in pixels: eight at each refresh of a 60 Hz display.
const BAR_SPEED: f64 = 480.0;

/// The most numbered squares: their numbers can still be read out, and are soon drawn.
const MOST_SQUARES: u32 = 500;

/// The side of the numbered squares on a screen of a size: three of them the short way or more,
/// but on a long narrow strip, where that would be too many.
fn square(w: u32, h: u32) -> u32 {
    let most = w.min(h) / 3;
    let mut side =
        [1536, 1024, 768, 512, 384, 256, 192, 128, 96, 64, 32].into_iter().find(|side| *side <= most).unwrap_or(16);
    while w.div_ceil(side) * h.div_ceil(side) > MOST_SQUARES {
        side *= 2;
    }
    side
}

/// A place on the picture, in its pixels: left, top, width, height.
type Place = [f64; 4];

/// Whether two places meet, or come nearer to each other than `gap`.
fn meet(a: Place, b: Place, gap: f64) -> bool {
    a[0] - gap < b[0] + b[2] && a[0] + a[2] + gap > b[0] && a[1] - gap < b[1] + b[3] && a[1] + a[3] + gap > b[1]
}

/// Where what stands in the middle of the picture is. Their sizes and places leave room beside
/// them for the number of every square they stand on, on screens of the usual shapes
/// ([`numbers`]).
struct Marks {
    /// The lines one pixel wide: upright, then lying.
    lines: [Place; 2],
    /// All eleven steps of grey, without the white line round them.
    greys: Place,
    /// The black card with the screen's name.
    card: Place,
    /// The cross: its upright line, then its lying one. On the pixel: two wide where the size is
    /// even, one where it is odd.
    cross: [Place; 2],
    /// The circle's radius, and how wide its line is.
    round: (f64, f64),
}

impl Marks {
    fn of((w, h): (u32, u32)) -> Marks {
        let (wide, high) = (f64::from(w), f64::from(h));
        let short = wide.min(high);
        let middle = |size: u32| (f64::from((size - 1) / 2), if size.is_multiple_of(2) { 2.0 } else { 1.0 });
        let ((x, thick_x), (y, thick_y)) = (middle(w), middle(h));
        let patch = ((short * 0.11) / 2.0).floor() * 2.0;
        let patch_top = (high * 0.5 - short * 0.365).floor();
        let step = (short * 0.37 / 11.0).floor().max(1.0);
        let card = (short * 0.8).floor();
        Marks {
            lines: [x - 4.0 - patch, x + thick_x + 4.0].map(|left| [left, patch_top, patch, patch]),
            greys: [
                ((wide - step * 11.0) / 2.0).floor(),
                (high * 0.5 + short * 0.312).floor(),
                step * 11.0,
                (short * 0.06).floor(),
            ],
            card: [((wide - card) / 2.0).floor(), (high * 0.5 + short * 0.066).ceil(), card, (short * 0.168).floor()],
            cross: [[x, 0.0, thick_x, high], [0.0, y, wide, thick_y]],
            round: (short * 0.47, (short / 200.0).max(2.0)),
        }
    }

    /// Whether the lines, the greys or the card stand on `place`, or nearer to it than `gap`.
    fn on(&self, place: Place, gap: f64) -> bool {
        let [x, y, w, h] = self.greys;
        let framed = [x - 1.0, y - 1.0, w + 2.0, h + 2.0];
        self.lines.into_iter().chain([framed, self.card]).any(|mark| meet(place, mark, gap))
    }

    /// Whether the cross or the circle goes through `place`, or nearer to it than `gap`.
    fn through(&self, place: Place, gap: f64) -> bool {
        let [x, y, w, h] = place;
        let middle = (self.cross[1][2] / 2.0, self.cross[0][3] / 2.0);
        // From the circle's middle to the nearest and to the furthest of the place.
        let near = (x - middle.0).max(middle.0 - x - w).max(0.0).hypot((y - middle.1).max(middle.1 - y - h).max(0.0));
        let far = (x - middle.0)
            .abs()
            .max((x + w - middle.0).abs())
            .hypot((y - middle.1).abs().max((y + h - middle.1).abs()));
        let (radius, thick) = self.round;
        self.cross.into_iter().any(|line| meet(place, line, gap))
            || (near - gap < radius + thick / 2.0 && far + gap > radius - thick / 2.0)
    }
}

/// A square's number, and where it stands.
#[derive(Clone, Debug, PartialEq)]
struct Number {
    number: u32,
    /// All of its figures are in here.
    place: Place,
    /// How large its figures are, in pixels.
    size: f64,
    /// The cross or the circle goes through here: it stands on black of its own.
    ground: bool,
}

/// The squares' numbers, each where it is read whole: people name a wall's faulty panel by it.
/// In its square's top left corner, or as near to that as nothing else of the picture is; made
/// smaller where only that fits; and only where even that doesn't, over a line of the cross or
/// the circle. Left out in a square of which less than a small number's room is on the screen.
fn numbers((w, h): (u32, u32), marks: &Marks) -> Vec<Number> {
    const TRIED: u32 = 12;
    let side = square(w, h);
    let across = w.div_ceil(side);
    let full = f64::from(side);
    let one = |row: u32, column: u32| {
        let number = row * across + column + 1;
        let (x, y) = (f64::from(column * side), f64::from(row * side));
        let (wide, high) = (full.min(f64::from(w) - x), full.min(f64::from(h) - y));
        [(false, 1.0), (false, 0.75), (false, 0.5), (true, 1.0), (true, 0.75), (true, 0.5)].into_iter().find_map(
            |(ground, share)| {
                let size = full * NUMBER * share;
                let figures = f64::from(number.ilog10() + 1);
                let (number_wide, number_high) = ((figures * 0.6 + 0.2) * size, size * 0.9);
                let margin = (full * 0.03 * share).max(2.0);
                let (room_x, room_y) = (wide - margin * 2.0 - number_wide, high - margin * 2.0 - number_high);
                if room_x < 0.0 || room_y < 0.0 {
                    return None;
                }
                let from_corner = |place: &Place| {
                    (place[0] + number_wide / 2.0 - x - full * 0.25)
                        .hypot(place[1] + number_high / 2.0 - y - full * 0.2)
                };
                (0..=TRIED)
                    .flat_map(|down| (0..=TRIED).map(move |along| (along, down)))
                    .map(|(along, down)| {
                        let part = |room: f64, at: u32| room * f64::from(at) / f64::from(TRIED);
                        [x + margin + part(room_x, along), y + margin + part(room_y, down), number_wide, number_high]
                    })
                    .filter(|place| !marks.on(*place, margin / 2.0) && (ground || !marks.through(*place, margin / 2.0)))
                    .min_by(|a, b| from_corner(a).total_cmp(&from_corner(b)))
                    .map(|place| Number { number, place, size, ground })
            },
        )
    };
    (0..h.div_ceil(side)).flat_map(|row| (0..across).filter_map(move |column| one(row, column))).collect()
}

/// The numbers as words, for [`sp_render::build_overlay`].
fn numbers_said(numbers: &[Number], place: (f64, f64, f64)) -> Slide {
    let said = |number: &Number| {
        let [x, y, w, h] = number.place;
        // (A box with room to spare round the same middle, so that nothing is made smaller.)
        let (wide, high) = (number.size * 3.0, number.size * 2.0);
        let around = [x + (w - wide) / 2.0, y + (h - high) / 2.0, wide, high];
        words(&number.number.to_string(), around, number.size, place)
    };
    Slide::new(numbers.iter().map(said).collect())
}

/// Where a slide lies on a picture of a size, and how much smaller: for [`words`].
fn slide_place(w: u32, h: u32) -> (f64, f64, f64) {
    let (left, top, fitted, _) = sp_render::fit_rect(w, h);
    (left, top, fitted / f64::from(sp_model::SLIDE_WIDTH))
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
    // (It would darken what stands beside the words.)
    look.shadow = false;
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
    let marks = Marks::of((w, h));
    let place = slide_place(w, h);
    fill(&mut scene, [0.0, 0.0, wide, high], DARK);
    // The squares count from the top left; one cut short at the right or the bottom is where
    // the screen really ends.
    let side = square(w, h);
    for row in 0..h.div_ceil(side) {
        for column in (0..w.div_ceil(side)).filter(|column| (row + column) % 2 == 1) {
            let (x, y, size) = (f64::from(column * side), f64::from(row * side), f64::from(side));
            fill(&mut scene, [x, y, size.min(wide - x), size.min(high - y)], LIGHTER);
        }
    }
    for line in marks.cross {
        fill(&mut scene, line, LINE);
    }
    let (radius, thick) = marks.round;
    let round = Circle::new((wide / 2.0, high / 2.0), radius);
    scene.stroke(&Stroke::new(thick), Affine::IDENTITY, ROUND, None, &round);
    // The true edge: the outermost pixels, and nothing else.
    fill(&mut scene, [0.0, 0.0, wide, 1.0], LINE);
    fill(&mut scene, [0.0, high - 1.0, wide, 1.0], LINE);
    fill(&mut scene, [0.0, 0.0, 1.0, high], LINE);
    fill(&mut scene, [wide - 1.0, 0.0, 1.0, high], LINE);
    // Lines one pixel wide with one pixel between them, upright and lying, beside the cross.
    let [upright, lying] = marks.lines;
    for patch in marks.lines {
        fill(&mut scene, patch, Color::BLACK);
    }
    for line in 0..(upright[2] / 2.0) as u32 {
        let along = f64::from(line) * 2.0;
        fill(&mut scene, [upright[0] + along, upright[1], 1.0, upright[3]], LINE);
        fill(&mut scene, [lying[0], lying[1] + along, lying[2], 1.0], LINE);
    }
    // Grey from black to white in eleven steps.
    let [left, top, greys, tall] = marks.greys;
    fill(&mut scene, [left - 1.0, top - 1.0, greys + 2.0, tall + 2.0], LINE);
    let step = greys / 11.0;
    for at in 0..11u32 {
        let grey = ((at * 255 + 5) / 10) as u8;
        let color = Color::from_rgb8(grey, grey, grey);
        fill(&mut scene, [left + f64::from(at) * step, top, step, tall], color);
    }
    // Its name, size and rate, between the middle and the greys: all inside the circle, which
    // is seen whole, as is the middle of the cross.
    let size = short * 0.08;
    let [card_left, card_top, card, _] = marks.card;
    fill(&mut scene, marks.card, Color::BLACK);
    let said = vec![
        words(name, [card_left, card_top, card, size * 1.25], size, place),
        words(about, [card_left, card_top + size * 1.2, card, size * 0.85], size * 0.6, place),
    ];
    scene.append(&sp_render::build_overlay(fonts, &Slide::new(said), theme, w, h), None);
    // The numbers last: nothing but the moving bar ever covers one.
    let numbers = numbers((w, h), &marks);
    for number in numbers.iter().filter(|number| number.ground) {
        fill(&mut scene, number.place, Color::BLACK);
    }
    scene.append(&sp_render::build_overlay(fonts, &numbers_said(&numbers, place), theme, w, h), None);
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
        assert_eq!(square(3840, 2160), 512, "as many squares as at 1920 by 1080");
    }

    #[test]
    fn it_covers_every_screen_or_the_one_asked_for() {
        let (one, other) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert!(WallTest::All.covers(one) && WallTest::All.covers(other));
        assert!(WallTest::One(one).covers(one) && !WallTest::One(one).covers(other));
    }

    /// The sizes the picture is looked at in: ordinary screens and walls, wide and tall.
    const LOOKED_AT: [(u32, u32); 7] =
        [(1920, 1080), (1920, 384), (2432, 640), (3840, 1080), (2688, 1152), (256, 1152), (641, 361)];

    /// Every square has its number, in the square, where no other mark of the picture is: on the
    /// walls and screens people have. (By a wall's numbers they say which panel is faulty.)
    #[test]
    fn every_square_has_its_number_and_nothing_stands_on_it() {
        let usual = [(3840, 2160), (1280, 720), (1080, 1920), (1024, 768), (2560, 1440), (512, 512), (960, 320)];
        for (w, h) in LOOKED_AT.into_iter().chain(usual) {
            let (marks, side) = (Marks::of((w, h)), square(w, h));
            let numbers = numbers((w, h), &marks);
            let across = w.div_ceil(side);
            let all: Vec<u32> = (1..=across * h.div_ceil(side)).collect();
            assert_eq!(numbers.iter().map(|number| number.number).collect::<Vec<_>>(), all, "{w}x{h}");
            for Number { number, place, ground, .. } in numbers {
                let what = format!("{w}x{h}: {number}");
                let (column, row) = (f64::from((number - 1) % across), f64::from((number - 1) / across));
                let [x, y, wide, high] = place;
                let side = f64::from(side);
                assert!(x > column * side && x + wide < ((column + 1.0) * side).min(f64::from(w)), "{what}");
                assert!(y > row * side && y + high < ((row + 1.0) * side).min(f64::from(h)), "{what}");
                assert!(!ground && !marks.on(place, 0.0) && !marks.through(place, 0.0), "{what} is covered");
            }
        }
        // Of any other shape, a line may go behind a number, but nothing larger ever does.
        for (w, h) in (0..400u32).map(|at| (100 + at * 7919 % 4000, 100 + at * 104_729 % 2200)) {
            let marks = Marks::of((w, h));
            for number in numbers((w, h), &marks) {
                assert!(!marks.on(number.place, 0.0), "{w}x{h}: {number:?}");
                assert!(number.ground || !marks.through(number.place, 0.0), "{w}x{h}: {number:?}");
            }
        }
    }

    /// As painted: each number is seen whole. All of its figures are in the place kept for it,
    /// and look in the picture as they do when nothing else is drawn.
    #[test]
    fn every_number_is_painted_whole() {
        let (mut fonts, theme) = (Fonts::bundled_only(), Theme::builtin());
        let mut painter = sp_render::ProcessorPainter::new();
        for (w, h) in LOOKED_AT {
            let numbers = numbers((w, h), &Marks::of((w, h)));
            let mut alone = Scene::new();
            fill(&mut alone, [0.0, 0.0, f64::from(w), f64::from(h)], Color::BLACK);
            let said = numbers_said(&numbers, slide_place(w, h));
            alone.append(&sp_render::build_overlay(&mut fonts, &said, &theme, w, h), None);
            let alone = painter.paint(&alone, w, h, false, &[]).expect("painted").to_vec();
            let scene = still(&mut fonts, &theme, "Wall", "60 Hz", (w, h));
            let whole = painter.paint(&scene, w, h, false, &[]).expect("painted").to_vec();
            let mut seen = vec![0u32; numbers.len()];
            for y in 0..h {
                for x in 0..w {
                    let at = ((y * w + x) * 4) as usize;
                    if alone[at] < 0x40 {
                        continue;
                    }
                    let inside = numbers.iter().position(|Number { place: [left, top, wide, high], .. }| {
                        let (x, y) = (f64::from(x), f64::from(y));
                        x + 1.0 > *left && x < left + wide && y + 1.0 > *top && y < top + high
                    });
                    let Some(inside) = inside else { panic!("{w}x{h}: a figure at {x}, {y} is in no number's place") };
                    seen[inside] += 1;
                    // (White where it is white alone, and never darker at its edges.)
                    assert!(whole[at] >= alone[at], "{w}x{h}: {} is covered at {x}, {y}", numbers[inside].number);
                }
            }
            for (number, seen) in numbers.iter().zip(seen) {
                assert!(seen > 6, "{w}x{h}: {} is not painted", number.number);
            }
        }
    }

    /// As painted: the outermost pixels are the edge and the next ones not, the cross is on the
    /// middle, every other line is white and the ones between black, and the bar is where it
    /// should be. With `SP_WALL_PICTURES=<folder>` the pictures are kept, to look at.
    #[test]
    fn its_edge_middle_and_lines_are_on_the_very_pixels() {
        let (mut fonts, theme) = (Fonts::bundled_only(), Theme::builtin());
        let mut painter = sp_render::ProcessorPainter::new();
        for (w, h) in LOOKED_AT {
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
            let radius = Marks::of((w, h)).round.0;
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
            let [_, [_, top, _, lines]] = Marks::of((w, h)).lines;
            let (x, top, lines) = (w / 2 + 8, top as u32, lines as u32);
            for line in 0..lines {
                let expected = if line % 2 == 0 { white } else { [0, 0, 0] };
                assert_eq!(at(x, top + line), expected, "{w}x{h}: line {line}");
            }
        }
    }
}
