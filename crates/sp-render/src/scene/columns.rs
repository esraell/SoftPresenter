//! Words in columns ([`sp_model::Columns`]): laid out as one long column, whose lines are then shared
//! out, each column filled to the foot of the box before the next is begun.

use sp_model::{BoxStyle, SlideRect};

use super::Block;

/// One column of a box's words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Column {
    /// Where its first line starts in the drawn text, in bytes.
    pub from: usize,
    /// How far right of the first column it stands.
    pub across: f32,
    /// How much higher its lines lie than in one long column.
    pub up: f32,
}

/// The column the line that starts at `line_start` is in; without columns, the only one.
pub(crate) fn column_of(columns: &[Column], line_start: usize) -> Column {
    let past = columns.partition_point(|column| column.from <= line_start);
    let first = Column { from: 0, across: 0.0, up: 0.0 };
    past.checked_sub(1).and_then(|at| columns.get(at)).copied().unwrap_or(first)
}

/// How wide a box's words may be: the box inside its margins, or one column of it.
pub(crate) fn width_of(style: &BoxStyle, whole: f32) -> f32 {
    style.columns.map_or(whole, |columns| columns.width(whole))
}

/// How high words may come out in a box this high. (A line may pass a column's foot by a hair, so that
/// one that just fits doesn't begin the next, and the words are not too high for the box by it either.)
pub(crate) fn height_of(style: &BoxStyle, high: f32) -> f32 {
    if style.columns.is_some() { high + 0.5 } else { high }
}

/// Shares the lines of words laid out as wide as one column out over the box's, each as high as `rect`;
/// what the last has no room for runs on below it. `gap` is how much lower than the layout says a line
/// lies for each line break above it. A box without columns has its words back as they are.
pub(super) fn share_out(mut block: Block, text: &str, gap: f32, style: &BoxStyle, rect: SlideRect) -> Block {
    let Some(look) = style.columns else { return block };
    let step = look.width(rect.w) + f32::from(look.gap);
    let (mut across, mut up, mut from, mut highest) = (0.0, 0.0, 0, 0.0_f32);
    let mut columns = vec![Column { from, across, up }];
    for line in block.layout.lines() {
        let (start, metrics) = (line.text_range().start, line.metrics());
        let down = gap * super::paragraph_of(text, start) as f32;
        let (top, bottom) = (metrics.block_min_coord + down, metrics.block_max_coord + down);
        if bottom - up > height_of(style, rect.h) && start > from && columns.len() < usize::from(look.count()) {
            (across, up, from) = (step * columns.len() as f32, top, start);
            columns.push(Column { from, across, up });
        }
        highest = highest.max(bottom - up);
    }
    let mut starts = text.split_inclusive('\n').scan(0, |at, line| Some(std::mem::replace(at, *at + line.len())));
    let mut line = 0;
    for mark in &mut block.marks {
        let start = starts.nth(mark.line.saturating_sub(line)).unwrap_or(text.len());
        line = mark.line + 1;
        let column = column_of(&columns, start);
        (mark.x, mark.baseline) = (mark.x + column.across, mark.baseline - column.up);
    }
    Block { height: highest, columns, ..block }
}

#[cfg(test)]
mod tests {
    use sp_model::{Align, Columns, ListStyle, Object, ObjectKind, ParagraphStyle, Scaling, Slide, TextStyle, Theme};

    use super::super::{Placed, VAlign, place_text};
    use super::*;
    use crate::Fonts;

    const PLACE: SlideRect = SlideRect { x: 100.0, y: 50.0, w: 1000.0, h: 330.0 };

    fn look() -> BoxStyle {
        let base = Theme::builtin().text_style(None, &TextStyle::default()).unwrap();
        let (align, valign, scaling) = (Align::Left, VAlign::Top, Scaling::None);
        let set = BoxStyle { size: 80.0, min_size: 10.0, line_height: 1.25, margins: [0.0; 4], ..base };
        BoxStyle { align, valign, scaling, paragraph_spacing: 0.0, columns: Columns::new(3, 50.0), ..set }
    }

    fn placed(text: &str, look: &BoxStyle) -> Placed {
        place_text(&mut Fonts::bundled_only(), (text, &[], &[]), look, PLACE, 0.0)
    }

    /// Each line: its words, how far right of the box it stands and its top below the box's.
    fn lines(placed: &Placed) -> Vec<(String, f64, f64)> {
        let lines = placed.layout.lines().map(|line| {
            let range = line.text_range();
            let top = placed.top + f64::from(line.metrics().block_min_coord) + placed.gap_before(range.start);
            (placed.text[range.clone()].trim().to_owned(), placed.across(range.start), top - f64::from(PLACE.y))
        });
        lines.collect()
    }

    #[test]
    fn words_that_fill_a_column_to_its_foot_fit() {
        // (Three lines of 100, a hair higher than the box.)
        let place = SlideRect { h: 299.7, ..PLACE };
        let look = BoxStyle { scaling: Scaling::TextDown, ..look() };
        let placed = |text| place_text(&mut Fonts::bundled_only(), (text, &[], &[]), &look, place, 0.0);
        let (full, one_more) = (placed("a\nb\nc\nd"), placed("a\nb\nc\nd\ne\nf\ng\nh\ni\nj"));
        assert!(!full.overflow);
        let top = |placed: &Placed, line: usize| lines(placed)[line].2;
        assert!((top(&full, 2) - 200.0).abs() < 1.0, "as large as the file says: {}", top(&full, 2));
        assert!(top(&one_more, 2) < 199.0, "smaller where there are too many");
    }

    #[test]
    fn a_column_is_filled_before_the_next() {
        let look = look();
        // (Three lines of 100 fit into each.)
        let got = lines(&placed("a\nb\nc\nd\ne", &look));
        let (step, wanted) = (350.0, [("a", 0, 0), ("b", 0, 1), ("c", 0, 2), ("d", 1, 0), ("e", 1, 1)]);
        assert_eq!(got.len(), wanted.len());
        for ((words, across, top), (letter, column, row)) in got.iter().zip(wanted) {
            assert_eq!(words, letter);
            assert!((across - step * f64::from(column)).abs() < 0.1, "{letter} {across}");
            assert!((top - 100.0 * f64::from(row)).abs() < 1.0, "{letter} {top}");
        }
        // What the last has no room for runs on below it, and is known not to fit.
        let much = placed("a\nb\nc\nd\ne\nf\ng\nh\ni\nj", &look);
        assert!(much.overflow && !placed("a\nb\nc\nd\ne\nf\ng\nh\ni", &look).overflow);
        assert_eq!(lines(&much).last().map(|(_, across, _)| *across), Some(700.0));
        // One column more than the words fill changes nothing; no columns, one long one.
        let one = BoxStyle { columns: None, ..look };
        assert!(placed("a\nb\nc\nd\ne", &one).columns.is_empty());
    }

    #[test]
    fn words_wrap_at_the_columns_width_and_shrink_only_once_all_are_full() {
        let long = "Holy, holy, holy is the Lord God almighty, who was, and is, and is to come";
        let look = BoxStyle { scaling: Scaling::TextDown, size: 60.0, ..look() };
        let fits = placed(long, &look);
        assert_eq!((fits.size, fits.overflow), (60.0, false));
        assert!(fits.columns.len() > 1 && fits.layout.width() <= 300.5);
        let one = BoxStyle { columns: None, ..look.clone() };
        assert!(placed(long, &one).layout.len() < fits.layout.len());
        let much = [long; 4].join("\n");
        let smaller = placed(&much, &look);
        assert!(smaller.size < 60.0 && !smaller.overflow && smaller.columns.len() == 3, "{}", smaller.size);
        // Also where the box's own size is the least others would have, but not without end.
        let small = BoxStyle { min_size: 60.0, ..look.clone() };
        assert_eq!(placed(&much, &small).size, smaller.size);
        let endless = placed(&[long; 40].join("\n"), &small);
        assert!(endless.overflow && endless.size == 30.0, "{}", endless.size);
    }

    #[test]
    fn spacing_lists_and_the_middle_count_the_highest_column() {
        let spaced = BoxStyle { paragraph_spacing: 30.0, ..look() };
        let got = lines(&placed("a\nb\nc\nd", &spaced));
        // Two and their spacing fit; the next column starts at the top, without the spacing before it.
        assert!((got[1].2 - 130.0).abs() < 1.0 && got[2].1 == 350.0 && got[2].2.abs() < 1.0, "{got:?}");
        let middle = BoxStyle { valign: VAlign::Middle, ..look() };
        let got = lines(&placed("a\nb\nc\nd", &middle));
        assert!((got[0].2 - 15.0).abs() < 1.0 && (got[3].2 - 15.0).abs() < 1.0, "{got:?}");
        let numbered = BoxStyle { list: ListStyle::Numbers, ..look() };
        assert_eq!(lines(&placed("a\nb\nc\nd", &numbered)).len(), 4);
    }

    #[test]
    fn lines_with_looks_of_their_own_keep_them_and_their_marks_go_with_them() {
        let dot = ParagraphStyle {
            list: Some(ListStyle::Bullets),
            indent: Some(60.0),
            hang: Some(60.0),
            before: Some(30.0),
            ..Default::default()
        };
        let own = vec![dot; 4];
        let placed = place_text(&mut Fonts::bundled_only(), ("a\nb\nc\nd", &[], &own), &look(), PLACE, 0.0);
        let got = lines(&placed);
        assert!(got[1].1 == 0.0 && (got[1].2 - 130.0).abs() < 1.0, "{got:?}");
        assert!(got[2].1 == 350.0 && got[2].2.abs() < 1.0 && (got[3].2 - 130.0).abs() < 1.0, "{got:?}");
        let marks: Vec<(f32, f32)> = placed.marks.iter().map(|mark| (mark.x, mark.baseline)).collect();
        assert!(marks.len() == 4 && marks[0].0 == 0.0 && marks[2].0 == 350.0 && marks[3].0 == 350.0, "{marks:?}");
        assert!((marks[0].1 - marks[2].1).abs() < 1.0 && (marks[1].1 - marks[3].1).abs() < 1.0, "{marks:?}");
    }

    #[test]
    fn a_numbered_list_goes_on_in_the_next_column() {
        let numbered = |indent, hang| ParagraphStyle {
            list: Some(ListStyle::Numbers),
            indent: Some(indent),
            hang: Some(hang),
            ..Default::default()
        };
        let (outer, inner) = (numbered(120.0, 120.0), numbered(240.0, 120.0));
        let own = vec![outer.clone(), outer.clone(), outer.clone(), inner, outer];
        let look = BoxStyle { columns: Columns::new(2, 50.0), ..look() };
        // (Two columns of 475, the third paragraph in two rows: the second begins the next column.)
        let text = "a\nb\ncccc ccccc\nd\ne";
        let fonts = &mut Fonts::bundled_only();
        let placed = place_text(fonts, (text, &[], &own), &look, SlideRect { h: 330.0, ..PLACE }, 0.0);
        let glyphs = |layout: &parley::Layout<super::super::Ink>| {
            let mut found = Vec::new();
            for item in layout.lines().flat_map(|line| line.items().collect::<Vec<_>>()) {
                let parley::PositionedLayoutItem::GlyphRun(run) = item else { continue };
                found.extend(run.glyphs().map(|glyph| glyph.id));
            }
            found
        };
        let rows: Vec<(f64, f64)> = placed
            .layout
            .lines()
            .zip(lines(&placed))
            .map(|(line, (_, across, top))| {
                let first = line.items().find_map(|item| match item {
                    parley::PositionedLayoutItem::GlyphRun(run) => Some(f64::from(run.offset())),
                    parley::PositionedLayoutItem::InlineBox(_) => None,
                });
                (first.expect("letters") + across, top)
            })
            .collect();
        let near = |got: f64, wanted: f64| (got - wanted).abs() < 1.0;
        let wanted = [(120.0, 0.0), (120.0, 100.0), (120.0, 200.0), (645.0, 0.0), (765.0, 100.0), (645.0, 200.0)];
        assert_eq!(rows.len(), wanted.len(), "{rows:?}");
        for (got, wanted) in rows.iter().zip(wanted) {
            assert!(near(got.0, wanted.0) && near(got.1, wanted.1), "each row at its own indent: {rows:?}");
        }
        // Each paragraph's one mark beside its first row, the numbers going on past the inner list's.
        let marks = [("1.", 0, 0.0), ("2.", 1, 0.0), ("3.", 2, 0.0), ("1.", 4, 645.0), ("4.", 5, 525.0)];
        assert_eq!(placed.marks.len(), marks.len());
        for (mark, (says, row, x)) in placed.marks.iter().zip(marks) {
            let number = super::super::lay_out_within(fonts, says, &[], &look, look.size, None);
            assert_eq!(glyphs(&mark.layout), glyphs(&number), "{says}");
            assert!(near(f64::from(mark.x), x), "{says} at {}", mark.x);
            let line = placed.layout.get(row).expect("its row");
            let start = line.text_range().start;
            let baseline = f64::from(line.metrics().baseline) + placed.gap_before(start);
            assert!(near(f64::from(mark.baseline), baseline), "{says} at {} not {baseline}", mark.baseline);
        }
        assert!(!placed.overflow);
    }

    #[test]
    fn the_caret_and_a_click_follow_the_columns() {
        let kind = ObjectKind::Text {
            text: "aa\nbb\ncc\ndd\nee".to_owned(),
            style: TextStyle::all(&look()),
            spans: Vec::new(),
            paragraphs: Vec::new(),
        };
        let mut object = Object::text(sp_model::Role::primary(), "aa\nbb\ncc\ndd\nee");
        (object.kind, object.frame) = (kind, Some(PLACE));
        let (id, slide) = (object.id, Slide::new(vec![object]));
        let theme = Theme::builtin();
        let place = crate::text_place(&mut Fonts::bundled_only(), &slide, &theme, id).unwrap();
        for at in 0..=14 {
            let caret = place.caret(at, false);
            let column = (at / 3 / 3) as f32;
            assert!((100.0 + 350.0 * column..200.0 + 350.0 * column).contains(&caret.x), "{at} at {}", caret.x);
            let point = (caret.x, (caret.top + caret.bottom) / 2.0);
            assert_eq!(place.hit(point.0, point.1).0, at, "a press on the caret's place");
        }
        // Down from the last line of a column goes to the first of the next, as far along; and back.
        let (at, _, x) = place.up_or_down(7, false, None, true);
        assert_eq!(at, 10);
        assert_eq!(place.up_or_down(at, false, Some(x), false).0, 7);
        let covered = place.selection(6, 11);
        assert!(
            covered.len() == 2 && covered[1].x - covered[0].x == 350.0 && covered[1].y < covered[0].y,
            "{covered:?}"
        );
    }
}
