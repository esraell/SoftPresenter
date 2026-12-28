//! Draws old Windows pictures ([`sp_model::metafile`]), as large as asked, on nothing.

use std::sync::Arc;

use parley::PositionedLayoutItem;
use sp_model::metafile::{Across, Corners, Cut, Down, Drawing, Ends, Fill as Filled, Go, High, Line, Step, Words};
use sp_model::{Align, BoxStyle, TextStyle, Theme};
use vello::kurbo::{Affine, BezPath, Cap, Join, Rect, Shape as _, Stroke};
use vello::peniko::{Color, Fill};
use vello::{Glyph, Scene};

use crate::scene::lay_out_within;
use crate::{Fonts, Picture};

/// The scene of a drawing `wide` by `high` dots. `None` where one of its bitmaps isn't whole.
pub fn draw_old_picture(fonts: &mut Fonts, drawing: &Drawing, wide: u32, high: u32) -> Option<Scene> {
    let size = [f64::from(wide), f64::from(high)];
    let mut scene = Scene::new();
    let mut within: Cut = None;
    // (All of it is in one layer: a line that leaves the frame ends there.)
    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &Rect::new(0.0, 0.0, size[0], size[1]));
    for step in &drawing.steps {
        let (Step::Bitmap { cut, .. } | Step::Form { cut, .. } | Step::Words(Words { cut, .. })) = step;
        cut_to(&mut scene, &mut within, cut, size);
        match step {
            Step::Bitmap { at: [x0, y0, x1, y1], bitmap, .. } => {
                let picture = Picture::from_rgba(bitmap.width, bitmap.height, bitmap.dots.clone())?;
                let across = (x1 - x0) * size[0] / f64::from(bitmap.width);
                let down = (y1 - y0) * size[1] / f64::from(bitmap.height);
                let place = Affine::translate((x0 * size[0], y0 * size[1])) * Affine::scale_non_uniform(across, down);
                scene.draw_image(&picture.image, place);
            }
            Step::Form { path, fill, line, .. } => form(&mut scene, path, *fill, line.as_ref(), size),
            Step::Words(words) => write(&mut scene, fonts, words, size),
        }
    }
    cut_to(&mut scene, &mut within, &None, size);
    scene.pop_layer();
    Some(scene)
}

/// Goes from one cut to another; steps with the same one share it.
fn cut_to(scene: &mut Scene, now: &mut Cut, next: &Cut, size: [f64; 2]) {
    let same = match (&*now, next) {
        (None, None) => true,
        (Some(now), Some(next)) => Arc::ptr_eq(now, next),
        _ => false,
    };
    if same {
        return;
    }
    if now.is_some() {
        scene.pop_layer();
    }
    if let Some(boxes) = next {
        let mut path = BezPath::new();
        for [x0, y0, x1, y1] in boxes.iter() {
            path.extend(Rect::new(x0 * size[0], y0 * size[1], x1 * size[0], y1 * size[1]).path_elements(0.1));
        }
        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &path);
    }
    now.clone_from(next);
}

fn ink([red, green, blue]: [u8; 3]) -> Color {
    Color::from_rgb8(red, green, blue)
}

fn form(scene: &mut Scene, path: &[Go], fill: Option<Filled>, line: Option<&Line>, size: [f64; 2]) {
    let at = |[x, y]: [f64; 2]| (x * size[0], y * size[1]);
    let mut drawn = BezPath::new();
    for go in path {
        match *go {
            Go::To(to) => drawn.move_to(at(to)),
            // (One that doesn't say where it starts has no line.)
            _ if drawn.elements().is_empty() => {}
            Go::Line(to) => drawn.line_to(at(to)),
            Go::Curve([one, two, to]) => drawn.curve_to(at(one), at(two), at(to)),
            Go::Close => drawn.close_path(),
        }
    }
    if let Some(fill) = fill {
        let rule = if fill.winding { Fill::NonZero } else { Fill::EvenOdd };
        scene.fill(rule, Affine::IDENTITY, ink(fill.colour), None, &drawn);
    }
    if let Some(line) = line {
        // The thinnest line was a dot of a screen, about a thousandth of the picture.
        let thinnest = (size[0].max(size[1]) / 1000.0).max(1.0);
        let width = (line.width * size[0]).max(thinnest);
        let cap = match line.ends {
            Ends::Round => Cap::Round,
            Ends::Square => Cap::Square,
            Ends::Flat => Cap::Butt,
        };
        let join = match line.corners {
            Corners::Round => Join::Round,
            Corners::Cut => Join::Bevel,
            Corners::Pointed => Join::Miter,
        };
        // (Longer ends would close the gaps.)
        let cap = if line.dashes.is_empty() { cap } else { Cap::Butt };
        let mut stroke = Stroke::new(width).with_caps(cap).with_join(join).with_miter_limit(10.0);
        if !line.dashes.is_empty() {
            let one = width.max(thinnest * 3.0);
            stroke = stroke.with_dashes(0.0, line.dashes.iter().map(|long| long * one).collect::<Vec<_>>());
        }
        scene.stroke(&stroke, Affine::IDENTITY, ink(line.colour), None, &drawn);
    }
}

fn write(scene: &mut Scene, fonts: &mut Fonts, words: &Words, size: [f64; 2]) {
    let Some(plain) = Theme::builtin().text_style(None, &TextStyle::default()) else { return };
    let family = if words.face.is_empty() { plain.font_family.clone() } else { words.face.clone() };
    let style = BoxStyle {
        font_family: family,
        weight: words.weight,
        italic: words.italic,
        letter_spacing: 0.0,
        align: Align::Left,
        ..plain
    };
    // How far the typeface goes above its line and below it, in sizes of its letters.
    const TRY: f32 = 100.0;
    let reach = lay_out_within(fonts, "x", &[], &style, TRY, None).lines().next().and_then(|line| {
        line.items().find_map(|item| match item {
            PositionedLayoutItem::GlyphRun(run) => {
                let metrics = run.run().font_metrics();
                Some([metrics.ascent / TRY, metrics.descent.abs() / TRY])
            }
            PositionedLayoutItem::InlineBox(_) => None,
        })
    });
    let [above, below] = reach.unwrap_or([0.8, 0.2]).map(f64::from);
    let letters = match words.high {
        High::Letters(high) => high * size[1],
        High::Line(high) => high * size[1] / (above + below).max(0.1),
    };
    if !(0.1..=1e5).contains(&letters) {
        return;
    }
    let (above, below) = (above * letters, below * letters);
    // Its letters: all together, or each at the place it has.
    let mut laid = Vec::new();
    let mut long = 0.0;
    let mut narrower = 1.0;
    match &words.steps {
        None => {
            let layout = lay_out_within(fonts, &words.words, &[], &style, letters as f32, None);
            long = f64::from(layout.full_width());
            laid.push((0.0, layout));
        }
        Some(steps) => {
            let (mut wide, mut room) = (0.0, 0.0);
            for (letter, step) in words.words.chars().zip(steps) {
                let step = step * size[0];
                if !letter.is_whitespace() {
                    let one = lay_out_within(fonts, &letter.to_string(), &[], &style, letters as f32, None);
                    wide += f64::from(one.full_width());
                    room += step;
                    laid.push((long, one));
                }
                long += step;
            }
            // (A typeface that stands in for the file's own may have wider letters than there is room for:
            // they are made narrower then, and don't run into each other.)
            if room > 0.0 && wide > room * 1.03 {
                narrower = (room / wide).max(0.5);
            }
        }
    }
    let left = match words.across {
        Across::Left => 0.0,
        Across::Middle => -long / 2.0,
        Across::Right => -long,
    };
    let baseline = match words.down {
        Down::Top => above,
        Down::Baseline => 0.0,
        Down::Bottom => -below,
    };
    let place = Affine::translate((words.at[0] * size[0], words.at[1] * size[1])) * Affine::rotate(words.turned);
    let bar = |y: f64, thick: f64| Rect::new(left, y, left + long, y + thick);
    if let Some(behind) = words.behind {
        scene.fill(Fill::NonZero, place, ink(behind), None, &bar(baseline - above, above + below));
    }
    for (from, layout) in &laid {
        for item in layout.lines().flat_map(|line| line.items().collect::<Vec<_>>()) {
            let PositionedLayoutItem::GlyphRun(run) = item else { continue };
            let coords: Vec<i16> = run.run().normalized_coords().iter().map(|c| c.to_bits()).collect();
            let y = baseline as f32 - run.baseline();
            let place = place * Affine::translate((left + from, 0.0)) * Affine::scale_non_uniform(narrower, 1.0);
            scene
                .draw_glyphs(run.run().font())
                .font_size(run.run().font_size())
                .transform(place)
                .normalized_coords(&coords)
                .brush(ink(words.colour))
                .draw(Fill::NonZero, run.positioned_glyphs().map(|g| Glyph { id: g.id, x: g.x, y: g.y + y }));
        }
    }
    let thick = (letters / 16.0).max(1.0);
    if words.underline {
        scene.fill(Fill::NonZero, place, ink(words.colour), None, &bar(baseline + letters * 0.1, thick));
    }
    if words.strike {
        scene.fill(Fill::NonZero, place, ink(words.colour), None, &bar(baseline - letters * 0.28, thick));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sp_model::metafile::Bitmap;

    const RED: [u8; 3] = [255, 0, 0];
    const BLUE: [u8; 3] = [0, 0, 255];

    fn drawn(steps: Vec<Step>) -> impl Fn(usize, usize) -> [u8; 4] {
        let drawing = Drawing { steps, shape: 2.0, work: 1.0 };
        let scene = draw_old_picture(&mut Fonts::bundled_only(), &drawing, 200, 100).unwrap();
        let dots = crate::ProcessorPainter::new().paint(&scene, 200, 100, true, &[]).unwrap().to_vec();
        move |x, y| *dots[(y * 200 + x) * 4..].first_chunk().unwrap()
    }

    fn square([x0, y0, x1, y1]: [f64; 4]) -> Vec<Go> {
        vec![Go::To([x0, y0]), Go::Line([x1, y0]), Go::Line([x1, y1]), Go::Line([x0, y1]), Go::Close]
    }

    #[test]
    fn forms_lines_cuts_and_bitmaps_are_where_they_should_be() {
        let red = Some(Filled { colour: RED, winding: false });
        let line = Line { colour: BLUE, width: 0.05, dashes: Vec::new(), ends: Ends::Flat, corners: Corners::Round };
        // One within the other, each the same way round: a hole.
        let ring = [square([0.05, 0.1, 0.45, 0.9]), square([0.15, 0.3, 0.35, 0.7])].concat();
        let half = Some(Arc::new(vec![[0.5, 0.0, 0.75, 1.0]]));
        let bitmap = Bitmap { width: 1, height: 1, dots: vec![0, 255, 0, 255] };
        let at = drawn(vec![
            Step::Form { path: ring, fill: red, line: None, cut: None },
            Step::Form { path: square([0.5, 0.0, 1.0, 0.5]), fill: red, line: None, cut: half },
            Step::Form {
                path: vec![Go::To([0.5, 0.8]), Go::Line([1.0, 0.8])],
                fill: None,
                line: Some(line),
                cut: None,
            },
            Step::Bitmap { at: [0.8, 0.0, 0.9, 0.2], bitmap, cut: None },
        ]);
        assert_eq!([at(20, 50), at(80, 50)], [[255, 0, 0, 255]; 2], "the ring");
        assert_eq!(at(50, 50)[3], 0, "its hole");
        assert_eq!((at(120, 25), at(155, 25)[3]), ([255, 0, 0, 255], 0), "the cut");
        assert_eq!((at(150, 80), at(150, 90)[3]), ([0, 0, 255, 255], 0), "ten dots of line");
        assert_eq!((at(170, 10), at(170, 30)[3]), ([0, 255, 0, 255], 0), "the bitmap");
    }

    #[test]
    fn words_stand_where_they_are_written_and_as_far_apart_as_said() {
        let words = |across, down, steps| Words {
            at: [0.5, 0.5],
            words: "II".to_owned(),
            steps,
            high: High::Letters(0.4),
            across,
            down,
            turned: 0.0,
            face: String::new(),
            weight: 400,
            italic: false,
            underline: false,
            strike: false,
            colour: RED,
            behind: None,
            cut: None,
        };
        let inked = |words: Words| {
            let at = drawn(vec![Step::Words(words)]);
            let on = |x: usize, y: usize| at(x, y)[3] > 128;
            let columns: Vec<usize> = (0..200).filter(|x| (0..100).any(|y| on(*x, y))).collect();
            let rows: Vec<usize> = (0..100).filter(|y| (0..200).any(|x| on(x, *y))).collect();
            [columns[0], *columns.last().unwrap(), rows[0], *rows.last().unwrap()]
        };
        let [left, right, top, bottom] = inked(words(Across::Left, Down::Baseline, None));
        assert!((100..106).contains(&left) && right < 140, "{left} {right}");
        assert!((48..=50).contains(&bottom) && (15..35).contains(&top), "{top} {bottom}");
        let [left, right, ..] = inked(words(Across::Right, Down::Baseline, None));
        assert!(left > 60 && (94..=100).contains(&right), "{left} {right}");
        let [left, right, ..] = inked(words(Across::Middle, Down::Baseline, None));
        assert!((left + right).abs_diff(200) <= 4, "{left} {right}");
        assert!(inked(words(Across::Left, Down::Top, None))[2] >= 50);
        assert!(inked(words(Across::Left, Down::Bottom, None))[3] <= 50);
        let [left, right, ..] = inked(words(Across::Left, Down::Baseline, Some(vec![0.25, 0.25])));
        assert!((100..106).contains(&left) && right >= 152, "{left} {right}");
        // Less room than its letters need: narrower ones, each within its own, and as high as before.
        let mut wide = words(Across::Left, Down::Baseline, None);
        wide.words = "HH".to_owned();
        let [_, free, top, _] = inked(wide.clone());
        wide.steps = Some(vec![0.08, 0.08]);
        let [left, right, squeezed, _] = inked(wide);
        assert!(free > 124 && left >= 100 && right <= 132, "{free}: {left} {right}");
        assert_eq!(squeezed, top);
    }
}
