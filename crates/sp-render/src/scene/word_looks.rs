//! Raised letters and the colour behind words ([`sp_model::SpanStyle`]).

use parley::{BaselineShift, Layout, Line, PositionedLayoutItem, RangedBuilder, StyleProperty, VerticalAlign};
use sp_model::{RAISED_SIZE, Rgba, SpanStyle};
use vello::Scene;
use vello::kurbo::{Affine, Rect};
use vello::peniko::Fill;

use super::Ink;

/// Sets how large a span's letters are and how high they stand. `size` is the box's own size as it is
/// drawn, `scale` how much smaller or larger than set that is.
pub(super) fn push_size(
    builder: &mut RangedBuilder<'_, Ink>,
    range: std::ops::Range<usize>,
    own: &SpanStyle,
    size: f32,
    scale: f32,
) {
    let around = own.size.map_or(size, |own| own * scale);
    if let Some(share) = own.raised.filter(|share| *share != 0.0) {
        builder.push(StyleProperty::FontSize(around * RAISED_SIZE), range.clone());
        let shift = BaselineShift::Length(share * around);
        builder.push(StyleProperty::VerticalAlign(VerticalAlign { shift, ..VerticalAlign::BASELINE }), range);
    } else if own.size.is_some() {
        builder.push(StyleProperty::FontSize(around), range);
    }
}

/// Whether any words have a colour behind them.
pub(super) fn any_highlight(layout: &Layout<Ink>) -> bool {
    layout.styles().iter().any(|style| style.brush.highlight.is_some())
}

/// The colour behind the words of a line, as high as the letters of their size reach: one piece for
/// neighbours that are alike, so no seam shows between them.
pub(super) fn highlights(line: &Line<'_, Ink>) -> Vec<(Rgba, Rect)> {
    let mut pieces: Vec<(Rgba, Rect)> = Vec::new();
    // The space a line ends with stands outside it.
    let mut end = f64::INFINITY;
    for item in line.items() {
        let PositionedLayoutItem::GlyphRun(run) = item else { continue };
        let (left, metrics) = (f64::from(run.offset()), run.run().font_metrics());
        let right = left + f64::from(run.advance());
        end = if run.run().is_rtl() { f64::INFINITY } else { right - f64::from(line.metrics().hanging_advance) };
        let Some(colour) = run.style().brush.highlight else { continue };
        let baseline = f64::from(run.baseline());
        let (top, bottom) = (baseline - f64::from(metrics.ascent), baseline + f64::from(metrics.descent));
        match pieces.last_mut() {
            Some((last, piece))
                if *last == colour
                    && (piece.x1 - left).abs() < 0.01
                    && (piece.y0 - top).abs() < 0.01
                    && (piece.y1 - bottom).abs() < 0.01 =>
            {
                piece.x1 = right;
            }
            _ => pieces.push((colour, Rect::new(left, top, right, bottom))),
        }
    }
    pieces.iter_mut().for_each(|(_, piece)| piece.x1 = piece.x1.min(end));
    pieces.retain(|(_, piece)| piece.width() > 0.0);
    pieces
}

/// Draws the colour behind the words of a line.
pub(super) fn draw_highlights(scene: &mut Scene, origin: Affine, line: &Line<'_, Ink>) {
    for (colour, piece) in highlights(line) {
        scene.fill(Fill::NonZero, origin, super::color(colour), None, &piece);
    }
}

#[cfg(test)]
mod tests {
    use sp_model::{Align, BoxStyle, Capitals, ObjectKind, Scaling, Slide, SlideRect, TextSpan, TextStyle, Theme};

    use super::super::{Placed, place_text};
    use super::*;
    use crate::Fonts;

    fn look() -> BoxStyle {
        let base = Theme::builtin().text_style(None, &TextStyle::default()).unwrap();
        BoxStyle { size: 90.0, min_size: 10.0, align: Align::Left, scaling: Scaling::None, ..base }
    }

    const PLACE: SlideRect = SlideRect { x: 0.0, y: 0.0, w: 900.0, h: 600.0 };

    fn placed(text: &str, own: SpanStyle, over: std::ops::Range<usize>, look: &BoxStyle, rect: SlideRect) -> Placed {
        let spans = [TextSpan::new(over.start, over.end, own)];
        place_text(&mut Fonts::bundled_only(), (text, &spans, &[]), look, rect, 0.0)
    }

    /// Each run of letters of the first line: its size and how high it stands over the line.
    fn runs(placed: &Placed) -> Vec<(f32, f32)> {
        let line = placed.layout.get(0).unwrap();
        line.items()
            .filter_map(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => {
                    Some((run.run().font_size(), line.metrics().baseline - run.baseline()))
                }
                PositionedLayoutItem::InlineBox(_) => None,
            })
            .collect()
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1.1
    }

    #[test]
    fn raised_and_lowered_letters_are_smaller_and_stand_higher_or_lower() {
        for share in [0.3, -0.25] {
            let made = placed("Holy2", SpanStyle { raised: Some(share), ..Default::default() }, 4..5, &look(), PLACE);
            let [(size, on_it), (smaller, up)] = runs(&made)[..] else { panic!("{:?}", runs(&made)) };
            assert_eq!((size, on_it), (90.0, 0.0));
            assert!(near(smaller, 60.0) && near(up, 90.0 * share), "{smaller} {up}");
            let line = made.layout.get(0).unwrap();
            let last = line.items().last().unwrap();
            let PositionedLayoutItem::GlyphRun(run) = last else { panic!("letters") };
            assert!(run.positioned_glyphs().all(|glyph| near(glyph.y, run.baseline())));
        }
    }

    #[test]
    fn raised_letters_shrink_with_the_words_and_make_no_line_higher() {
        let text = "Praise the Lord1 all the earth and sing\nto him a new song";
        let own = SpanStyle { raised: Some(0.3), ..Default::default() };
        let small = SlideRect { h: 160.0, ..PLACE };
        let shrinks = BoxStyle { scaling: Scaling::TextDown, ..look() };
        let made = placed(text, own.clone(), 15..16, &shrinks, small);
        assert!(!made.overflow && made.size < 80.0, "{}", made.size);
        let up: Vec<_> = runs(&made).into_iter().map(|(size, up)| (size / made.size, up / made.size)).collect();
        assert!(up.iter().any(|(size, up)| (size - RAISED_SIZE).abs() < 0.02 && (up - 0.3).abs() < 0.05), "{up:?}");
        let plain = placed(text, SpanStyle { italic: Some(false), ..Default::default() }, 15..16, &look(), PLACE);
        let raised = placed(text, own, 15..16, &look(), PLACE);
        assert!((plain.layout.height() - raised.layout.height()).abs() < 0.5);
    }

    #[test]
    fn the_colour_behind_words_ends_with_them_on_each_line() {
        let yellow = Rgba::rgb(255, 255, 0);
        let own = SpanStyle { highlight: Some(yellow), ..Default::default() };
        let text = "One marked word and more of them here";
        let made = placed(text, own, 4..37, &look(), PLACE);
        assert!(made.layout.len() > 1 && any_highlight(&made.layout));
        for line in made.layout.lines() {
            let [(colour, piece)] = highlights(&line)[..] else { panic!("one piece a line") };
            let m = line.metrics();
            let end = f64::from(m.offset + m.advance - m.hanging_advance);
            assert!(colour == yellow && (piece.x1 - end).abs() < 0.5, "{piece:?} {end}");
            assert!(piece.y0 < f64::from(m.baseline) - 45.0 && piece.y1 > f64::from(m.baseline));
        }
        let first = made.layout.get(0).unwrap();
        assert!(highlights(&first)[0].1.x0 > 100.0, "not behind the first word");
        assert!(!any_highlight(&placed(text, SpanStyle::default(), 0..1, &look(), PLACE).layout));
    }

    #[test]
    fn small_capitals_stand_on_the_line_and_a_caret_goes_among_them() {
        let own = SpanStyle { capitals: Some(Capitals::Small), ..Default::default() };
        let made = placed("Light", own.clone(), 0..5, &look(), PLACE);
        assert_eq!(made.text, "LIGHT");
        assert_eq!(runs(&made), [(90.0, 0.0), (72.0, 0.0)]);

        let mut object = sp_model::Object::text(sp_model::Role::primary(), "Straße 7");
        if let ObjectKind::Text { spans, .. } = &mut object.kind {
            *spans = vec![TextSpan::new(0, 6, own)];
        }
        let (id, slide) = (object.id, Slide::new(vec![object]));
        let place = crate::text_place(&mut Fonts::bundled_only(), &slide, &Theme::builtin(), id).unwrap();
        let [line] = place.lines()[..] else { panic!("one line") };
        assert_eq!((line.from, line.to), (0, 8));
        // One step over the letter drawn as two, and every place is found again by a press on it.
        assert_eq!(place.step(4, true), 5);
        for at in 0..=8 {
            let caret = place.caret(at, false);
            assert_eq!(place.hit(caret.x, (caret.top + caret.bottom) / 2.0).0, at);
        }
        let [picked] = place.selection(1, 5)[..] else { panic!("one line picked") };
        assert!((picked.x - place.caret(1, false).x).abs() < 0.5);
        assert!((picked.x + picked.w - place.caret(5, false).x).abs() < 0.5);
    }
}
