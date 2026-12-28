//! Lines that have looks of their own ([`sp_model::paragraphs`]): where they and their marks lie.

use sp_model::{Caps, LineTransform, ListStyle, Object, ParagraphStyle, Role, Scaling, Scroll};

use super::*;
use crate::edit::{TextLine, TextPlace, text_place};

const BOX: SlideRect = SlideRect { x: 160.0, y: 140.0, w: 1600.0, h: 800.0 };
const LONG: &str = "Morning light is rising over every hill and every valley of the land \
    and all the rivers run to meet the sea while we stand and sing together";

/// The built-in theme, its main box at [`BOX`] with nothing round the words, from the top left.
fn themed(change: impl Fn(&mut BoxStyle)) -> Theme {
    let mut theme = Theme::builtin();
    for look in theme.templates.iter_mut().flat_map(|template| &mut template.boxes) {
        if look.role == Role::primary() {
            look.rect = BOX;
            (look.scaling, look.align, look.valign) = (Scaling::None, Align::Left, VAlign::Top);
            (look.size, look.line_height, look.paragraph_spacing) = (50.0, 1.0, 0.0);
            change(look);
        }
    }
    theme
}

fn slide_of(words: &str, own: &[ParagraphStyle]) -> Slide {
    let mut object = Object::text(Role::primary(), words);
    if let ObjectKind::Text { paragraphs, .. } = &mut object.kind {
        *paragraphs = own.to_vec();
    }
    Slide::new(vec![object])
}

fn laid(theme: &Theme, words: &str, own: &[ParagraphStyle]) -> TextPlace {
    let slide = slide_of(words, own);
    text_place(&mut Fonts::bundled_only(), &slide, theme, slide.objects[0].id).expect("the words are placed")
}

/// The rows, and each mark: which line it is before, where it starts and its baseline, on the slide.
fn rows_and_marks(theme: &Theme, words: &str, own: &[ParagraphStyle]) -> (Vec<TextLine>, Vec<(usize, f32, f32)>) {
    let slide = slide_of(words, own);
    let mut fonts = Fonts::bundled_only();
    let (placed, ..) = place_object_words(&mut fonts, &slide, theme, slide.objects[0].id, 0.0).expect("words");
    let (left, top) = (placed.left as f32, placed.top as f32);
    let marks = placed.marks.iter().map(|mark| (mark.line, left + mark.x, top + mark.baseline)).collect();
    (laid(theme, words, own).lines(), marks)
}

/// What a slide comes to when drawn, to the last letter and place.
fn drawn(slide: &Slide, theme: &Theme) -> (Vec<u32>, Vec<u32>, String, String) {
    let built = build_scene(&mut Fonts::bundled_only(), Some(slide), theme, 1920, 1080);
    let encoding = built.scene.encoding();
    let places = format!("{:?}", encoding.transforms);
    (encoding.path_data.clone(), encoding.draw_data.clone(), format!("{:?}", encoding.resources.glyphs), places)
}

fn plain() -> ParagraphStyle {
    ParagraphStyle::default()
}

#[track_caller]
fn near(a: f32, b: f32, said: &str) {
    assert!((a - b).abs() < 0.1, "{said}: {a}, not {b}");
}

/// Entries that set nothing leave every row where the box alone puts it, whatever its look.
#[test]
fn entries_that_set_nothing_change_nothing() {
    let words = format!("One\n{LONG}\n\nThree and four\n");
    for align in [Align::Left, Align::Center, Align::Right, Align::Justify] {
        for (height, spacing, valign) in
            [(1.0, 0.0, VAlign::Top), (1.3, 24.0, VAlign::Middle), (0.8, 7.0, VAlign::Bottom)]
        {
            let theme = themed(|look| {
                (look.align, look.line_height, look.paragraph_spacing, look.valign) = (align, height, spacing, valign);
            });
            let (without, with) = (laid(&theme, &words, &[]).lines(), laid(&theme, &words, &vec![plain(); 5]).lines());
            assert_eq!(without.len(), with.len(), "{align:?}");
            for (a, b) in without.iter().zip(&with) {
                assert_eq!((a.from, a.to), (b.from, b.to), "{align:?}");
                for (said, a, b) in [
                    ("left", a.left, b.left),
                    ("right", a.right, b.right),
                    ("top", a.top, b.top),
                    ("bottom", a.bottom, b.bottom),
                ] {
                    near(b, a, &format!("{align:?} {height} {said}"));
                }
            }
        }
    }
}

#[test]
fn the_rows_of_a_paragraph_start_at_its_indent_and_its_mark_hangs_back() {
    let dot = ParagraphStyle { list: Some(ListStyle::Bullets), indent: Some(200.0), hang: Some(80.0), ..plain() };
    let further = ParagraphStyle { list: None, indent: Some(100.0), hang: Some(-60.0), ..plain() };
    let back = ParagraphStyle { indent: Some(100.0), hang: Some(40.0), ..plain() };
    let words = format!("{LONG}\n{LONG}\n{LONG}");
    let (rows, marks) = rows_and_marks(&themed(|_| {}), &words, &[dot, further, back]);
    let ends: Vec<usize> =
        rows.iter().enumerate().filter(|(_, row)| row.to % (LONG.len() + 1) == LONG.len()).map(|(at, _)| at).collect();
    let [one, two, three] = ends[..] else { panic!("three paragraphs: {rows:?}") };
    assert!(one > 0 && two > one + 1 && three > two + 1, "each wraps: {ends:?}");
    for row in &rows[..=one] {
        near(row.left, BOX.x + 200.0, "every row of the first");
    }
    near(rows[one + 1].left, BOX.x + 160.0, "the second's first row is further in");
    near(rows[one + 2].left, BOX.x + 100.0, "and its next at the indent");
    near(rows[two + 1].left, BOX.x + 60.0, "the third's first row hangs out");
    near(rows[two + 2].left, BOX.x + 100.0, "and its next at the indent");
    // (The space a row wraps at hangs over its end.)
    assert!(rows.iter().all(|row| row.right <= BOX.x + BOX.w + 15.0), "within the box: {rows:?}");
    let [(0, x, baseline)] = marks[..] else { panic!("one mark: {marks:?}") };
    near(x, BOX.x + 120.0, "the mark");
    assert!(rows[0].top < baseline && baseline < rows[0].bottom, "on the first row: {baseline} in {:?}", rows[0]);
}

/// A mark with no room said for it stands at the indent and all the words start after it; one with
/// too little room pushes its own row, and no words are ever written on it.
#[test]
fn words_never_start_on_their_mark() {
    let numbered = |hang| ParagraphStyle { list: Some(ListStyle::Numbers), indent: Some(100.0), hang, ..plain() };
    let theme = themed(|_| {});
    let (rows, marks) = rows_and_marks(&theme, LONG, &[numbered(None)]);
    near(marks[0].1, BOX.x + 100.0, "the mark at the indent");
    assert!(rows[0].left > marks[0].1 + 40.0, "{rows:?}");
    near(rows[1].left, rows[0].left, "the next row under the words");
    let after_mark = rows[0].left - marks[0].1;
    // Room for the mark and hardly more is room enough: the words stay in line with the next row's.
    let (rows, _) = rows_and_marks(&theme, LONG, &[numbered(Some(after_mark * 0.8))]);
    near(rows[0].left, BOX.x + 100.0, "in line");
    for hang in [0.0, 5.0, -30.0] {
        let (rows, marks) = rows_and_marks(&theme, LONG, &[numbered(Some(hang))]);
        assert!(rows[0].left >= marks[0].1 + after_mark - 0.1, "{hang}: {rows:?} {marks:?}");
        near(rows[1].left, BOX.x + 100.0, "the next row at the indent");
    }
}

#[test]
fn a_line_set_to_a_side_goes_there_with_its_mark() {
    let to = |align| ParagraphStyle {
        align: Some(align),
        list: Some(ListStyle::Bullets),
        hang: Some(60.0),
        indent: Some(60.0),
        ..plain()
    };
    let own = [
        to(Align::Left),
        to(Align::Center),
        to(Align::Right),
        ParagraphStyle { align: Some(Align::Justify), ..plain() },
    ];
    let words = format!("Hope\nHope\nHope\n{LONG}");
    let (rows, marks) = rows_and_marks(&themed(|_| {}), &words, &own);
    near(rows[0].left, BOX.x + 60.0, "left");
    near((rows[1].left + rows[1].right) / 2.0, BOX.x + 60.0 + (BOX.w - 60.0) / 2.0, "in the middle");
    near(rows[2].right, BOX.x + BOX.w, "right");
    for (at, mark) in marks.iter().enumerate() {
        near(rows[at].left - mark.1, 60.0, "the mark goes with its words");
    }
    near(rows[3].left, BOX.x, "spread from the left");
    let end = laid(&themed(|_| {}), &words, &own).caret(rows[3].to - 1, false);
    near(end.x, BOX.x + BOX.w, "to the right");
    let last = rows[rows.len() - 1];
    assert!(rows.len() > 4 && last.right < BOX.x + BOX.w - 10.0, "but for the last row: {last:?}");
}

/// The room between two paragraphs is what the upper asks for under it and the lower above it; none
/// above the first or under the last, and none before a line that goes on.
#[test]
fn room_is_between_paragraphs_only() {
    let of = |before, after| ParagraphStyle { before: Some(before), after: Some(after), ..plain() };
    let on = ParagraphStyle { continued: true, ..of(500.0, 500.0) };
    let own = [of(30.0, 10.0), on, of(20.0, 7.0), ParagraphStyle { after: Some(90.0), ..plain() }];
    let theme = themed(|look| look.paragraph_spacing = 5.0);
    let (rows, _) = rows_and_marks(&theme, "One\nTwo\nThree\nFour", &own);
    near(rows[0].top, BOX.y, "nothing above the first");
    let gaps: Vec<f32> = rows.windows(2).map(|two| two[1].top - two[0].bottom).collect();
    for (gap, wanted) in gaps.iter().zip([0.0, 30.0, 12.0]) {
        near(*gap, wanted, &format!("the gaps {gaps:?}"));
    }
    let low = themed(|look| (look.paragraph_spacing, look.valign) = (5.0, VAlign::Bottom));
    let (rows, _) = rows_and_marks(&low, "One\nTwo\nThree\nFour", &own);
    near(rows[3].bottom, BOX.y + BOX.h, "nothing under the last");
}

/// A line is as high as it says, whatever the box or another line has; also under the box's own.
#[test]
fn each_line_has_its_own_height() {
    let high = |line_height| ParagraphStyle { line_height: Some(line_height), ..plain() };
    let theme = themed(|look| look.line_height = 1.5);
    let (rows, _) = rows_and_marks(&theme, "One\nTwo\nThree", &[high(0.8), high(2.0), plain()]);
    for (row, wanted) in rows.iter().zip([40.0, 100.0, 75.0]) {
        near(row.bottom - row.top, wanted, "a row's height");
    }
}

/// A row of smaller words is as high as they are, not as the box's size would have it.
#[test]
fn a_row_of_small_words_is_a_low_row() {
    let mut slide = slide_of("One\nTwo", &[ParagraphStyle { indent: Some(10.0), ..plain() }, plain()]);
    if let ObjectKind::Text { spans, .. } = &mut slide.objects[0].kind {
        *spans = vec![TextSpan::new(4, 7, SpanStyle { size: Some(20.0), ..SpanStyle::default() })];
    }
    let place = text_place(&mut Fonts::bundled_only(), &slide, &themed(|_| {}), slide.objects[0].id).expect("placed");
    let heights: Vec<f32> = place.lines().iter().map(|row| row.bottom - row.top).collect();
    assert_eq!(heights, [50.0, 20.0]);
}

/// Only the paragraph that is spread out is: the rows of the others keep their words together.
#[test]
fn one_paragraph_spread_out_leaves_the_others_alone() {
    let to = |align| ParagraphStyle { align: Some(align), ..plain() };
    let words = format!("{LONG}\n{LONG}");
    let theme = themed(|_| {});
    let (alone, beside) = (laid(&theme, LONG, &[]), laid(&theme, &words, &[to(Align::Left), to(Align::Justify)]));
    assert!(alone.lines().len() > 1, "it wraps");
    for at in 0..LONG.len() {
        near(beside.caret(at, false).x, alone.caret(at, false).x, "each letter where it is by itself");
    }
}

/// The box's own list marks the lines that say nothing else, once: with a mark beside the words, and
/// none in them.
#[test]
fn the_boxs_own_list_marks_its_lines_once() {
    let hung = |list| ParagraphStyle { list, indent: Some(70.0), hang: Some(70.0), ..plain() };
    let dotted = themed(|look| look.list = ListStyle::Bullets);
    let by_the_box = drawn(&slide_of("One\nTwo", &[hung(None), hung(None)]), &dotted);
    let own = hung(Some(ListStyle::Bullets));
    assert_eq!(by_the_box, drawn(&slide_of("One\nTwo", &[own.clone(), own]), &themed(|_| {})));
}

/// Where the lines drawn aren't the lines kept, a box looks as it does with no entries, its own
/// marks included, and says every word in the same order.
#[test]
fn a_box_that_cannot_use_its_entries_looks_as_the_box_has_it() {
    let own = |lines| {
        vec![
            ParagraphStyle { align: Some(Align::Right), list: Some(ListStyle::None), indent: Some(90.0), ..plain() };
            lines
        ]
    };
    let sideways = themed(|look| (look.list, look.scroll) = (ListStyle::Bullets, Scroll::Left));
    let joined =
        themed(|look| (look.list, look.line_transform) = (ListStyle::Bullets, LineTransform::RemoveLineReturns));
    let dotted = themed(|look| look.list = ListStyle::Bullets);
    for (theme, words, lines) in [
        (&sideways, "One\nTwo", 2),
        (&joined, "One\nTwo", 2),
        (&dotted, "One\u{2028}more\nTwo", 2),
        (&dotted, "One\u{b}more\nTwo", 2),
        (&dotted, "One\nTwo\nThree", 2),
    ] {
        assert_eq!(drawn(&slide_of(words, &own(lines)), theme), drawn(&slide_of(words, &[]), theme), "{words:?}");
    }
    // The same entries on a box that can use them do change it.
    assert_ne!(drawn(&slide_of("One\nTwo", &own(2)), &dotted), drawn(&slide_of("One\nTwo", &[]), &dotted));
}

/// Words made smaller to fit take their indents, their marks and the room between them along.
#[test]
fn lengths_shrink_with_the_words() {
    let dot = ParagraphStyle {
        list: Some(ListStyle::Bullets),
        indent: Some(200.0),
        hang: Some(80.0),
        before: Some(40.0),
        ..plain()
    };
    let words = [LONG; 6].join("\n");
    let theme = themed(|look| look.scaling = Scaling::TextDown);
    let place = laid(&theme, &words, &vec![dot.clone(); 6]);
    let scale = place.size() / 50.0;
    assert!(scale < 0.9, "made smaller: {scale}");
    let (rows, marks) = rows_and_marks(&theme, &words, &vec![dot; 6]);
    near(rows[0].left, BOX.x + 200.0 * scale, "the indent");
    near(marks[0].1, BOX.x + 120.0 * scale, "the mark");
    let second = rows.iter().position(|row| row.from == LONG.len() + 1).expect("the second paragraph");
    // (A row stands on a whole unit.)
    let room = rows[second].top - rows[second - 1].bottom;
    assert!((room - 40.0 * scale).abs() <= 1.0, "the room between: {room}");
    assert!(rows[rows.len() - 1].bottom <= BOX.y + BOX.h + 0.1, "all of it fits");
}

/// A caret stands and is found again on every place of words whose lines all look different.
#[test]
fn a_press_finds_every_place_among_lines_of_their_own() {
    let words = "One two\nПесня новая\n\nThree\nand four";
    let own = [
        ParagraphStyle { list: Some(ListStyle::Bullets), indent: Some(150.0), hang: Some(60.0), ..plain() },
        ParagraphStyle { align: Some(Align::Right), before: Some(60.0), line_height: Some(1.6), ..plain() },
        ParagraphStyle { after: Some(30.0), ..plain() },
        ParagraphStyle { align: Some(Align::Center), list: Some(ListStyle::Numbers), ..plain() },
        ParagraphStyle { align: Some(Align::Center), continued: true, ..plain() },
    ];
    let place = laid(&themed(|look| look.caps = Caps::AllCaps), words, &own);
    assert_eq!(place.lines().len(), 5);
    for at in 0..=words.chars().count() {
        let caret = place.caret(at, false);
        assert_eq!(place.hit(caret.x, (caret.top + caret.bottom) / 2.0).0, at, "the place {at}");
    }
    let row = place.lines()[1];
    let chosen = place.selection(row.from, row.to);
    near(chosen[0].x, row.left, "the words chosen are covered where they lie");
}

/// A build shows a paragraph with all of its lines and its mark, and no mark before its time.
#[test]
fn a_build_brings_a_paragraph_in_with_its_mark_and_its_lines() {
    let dot = ParagraphStyle { list: Some(ListStyle::Bullets), ..plain() };
    let own = [dot.clone(), ParagraphStyle { continued: true, ..plain() }, dot];
    let shown = |words: &str, own: &[ParagraphStyle], count| {
        let mut slide = slide_of(words, own);
        slide.objects[0].shown_paragraphs = count;
        drawn(&slide, &themed(|_| {}))
    };
    assert_eq!(shown("One\ngoes on\nTwo", &own, Some(vec![1.0, 0.0])), shown("One\ngoes on", &own[..2], None));
    assert_eq!(shown("One\ngoes on\nTwo", &own, Some(vec![1.0, 1.0])), shown("One\ngoes on\nTwo", &own, None));
}

/// Hostile or odd numbers never leave a row without a place.
#[test]
fn no_length_puts_a_row_nowhere() {
    let wide = ParagraphStyle {
        indent: Some(4000.0),
        hang: Some(-4000.0),
        before: Some(4000.0),
        after: Some(4000.0),
        list: Some(ListStyle::Numbers),
        start: Some(u32::MAX),
        line_height: Some(4.0),
        ..plain()
    };
    for align in [Align::Left, Align::Center, Align::Right, Align::Justify] {
        let own = vec![ParagraphStyle { align: Some(align), ..wide.clone() }; 3];
        for scaling in [Scaling::None, Scaling::TextDown, Scaling::TextUp] {
            let (rows, marks) = rows_and_marks(&themed(|look| look.scaling = scaling), "One two\n\nThree", &own);
            assert!(rows.len() >= 3, "{rows:?}");
            assert!(rows.iter().all(|row| [row.left, row.right, row.top, row.bottom].iter().all(|v| v.is_finite())));
            assert!(marks.iter().all(|mark| mark.1.is_finite() && mark.2.is_finite()));
        }
    }
}

/// The same words in the same box are fitted afresh when their lines look different.
#[test]
fn a_fit_is_remembered_with_the_looks_of_its_lines() {
    let theme = themed(|look| look.scaling = Scaling::TextDown);
    let words = [LONG; 6].join("\n");
    let mut fonts = Fonts::bundled_only();
    let size = |fonts: &mut Fonts, before: f32| {
        let slide = slide_of(&words, &vec![ParagraphStyle { before: Some(before), ..plain() }; 6]);
        text_place(fonts, &slide, &theme, slide.objects[0].id).expect("placed").size()
    };
    let (close, apart) = (size(&mut fonts, 0.0), size(&mut fonts, 90.0));
    assert!(apart < close * 0.95, "{apart} with room between, {close} without");
    assert_eq!((size(&mut fonts, 0.0), size(&mut fonts, 90.0)), (close, apart));
}

/// What is said of words before a service goes by the looks of their lines too: whether they would
/// fit at a size, and how wide the longest line is.
#[test]
fn words_are_measured_with_the_looks_of_their_lines() {
    let own = ParagraphStyle { indent: Some(300.0), ..plain() };
    let measured = |words: &str, own: &[ParagraphStyle], said: &mut dyn FnMut(&mut Fonts, MeasuredWords)| {
        let theme = themed(|look| look.scaling = Scaling::TextDown);
        measure_words(&mut Fonts::bundled_only(), &slide_of(words, own), &theme, &mut |fonts, words| {
            said(fonts, words);
            true
        })
    };
    // Four rows of 50 and three gaps of 190 are 770 of the box's 800. A tenth larger the rows alone
    // would fit, and not with the gaps.
    let apart = ParagraphStyle { before: Some(190.0), ..plain() };
    assert!(measured("One\nTwo\nThree\nFour", &vec![apart; 4], &mut |fonts, words| {
        assert_eq!((words.size, words.overflow), (50.0, false));
        for (size, fits) in [(25.0, true), (50.0, true), (55.0, false), (75.0, false)] {
            assert_eq!(words_fit_at(fonts, &words, size), fits, "at {size}");
        }
    }));
    let mut wide = [0.0; 2];
    for (wide, own) in wide.iter_mut().zip([vec![], vec![own]]) {
        assert!(measured("Hope", &own, &mut |fonts, words| *wide = longest_line(fonts, &words)));
    }
    near(wide[1] - wide[0], 300.0, "the indent is part of the line");
}

/// Words that run from right to left have their mark on the right of them, wherever they stand.
#[test]
fn a_mark_is_on_the_side_its_words_start_at() {
    let theme = themed(|_| {});
    let words = "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5dc}\u{5d9}\u{5db}\u{5dd}";
    let place = |align, indent| {
        let own = ParagraphStyle {
            align: Some(align),
            list: Some(ListStyle::Bullets),
            indent: Some(indent),
            hang: Some(60.0),
            ..plain()
        };
        let (rows, marks) = rows_and_marks(&theme, words, &[own]);
        (rows[0].left, rows[0].right, marks[0].1)
    };
    let (left, right, mark) = place(Align::Right, 100.0);
    assert!(right > left + 50.0 && mark > right, "{left} {right} {mark}");
    near(right, BOX.x + BOX.w - 100.0, "set in from the right");
    assert!(mark > right + 30.0 && mark < BOX.x + BOX.w - 40.0, "in the room it has: {right} {mark}");
    let (left, right, mark) = place(Align::Left, 100.0);
    near(left, BOX.x, "at the left");
    assert!(mark > right + 30.0);
}

/// A mark is as the first word after it, but never underlined or struck through with it, and in a
/// colour of its own where it has one.
#[test]
fn a_mark_has_its_own_colour_and_no_line_along_it() {
    let (red, blue) = (Rgba::rgb(255, 0, 0), Rgba::rgb(0, 0, 255));
    let mark = |marker_color, spans: &[TextSpan]| {
        let own = [ParagraphStyle { list: Some(ListStyle::Bullets), marker_color, ..plain() }];
        let theme = themed(|look| (look.underline, look.strike) = (true, true));
        let look = theme.templates[0].text_style(Some(&Role::primary()), &Default::default()).expect("the box");
        let placed = place_text(&mut Fonts::bundled_only(), ("Words", spans, &own), &look, BOX, 0.0);
        let row = placed.marks[0].layout.get(0).expect("the mark's row");
        let mut looks = row.items().filter_map(|item| match item {
            PositionedLayoutItem::GlyphRun(run) => Some(run.style().clone()),
            PositionedLayoutItem::InlineBox(_) => None,
        });
        let look = looks.next().expect("the mark");
        assert!(look.underline.is_none() && look.strikethrough.is_none());
        look.brush.fill
    };
    let blue_word = [TextSpan::new(0, 5, SpanStyle { fill: Some(blue), ..SpanStyle::default() })];
    assert_eq!(mark(None, &[]), None);
    assert_eq!(mark(None, &blue_word), Some(blue));
    assert_eq!(mark(Some(red), &blue_word), Some(red));
    assert_eq!(mark(Some(red), &[]), Some(red));
}

/// Where a line of the box has a look of its own, each line is as high as its own letters: an empty one
/// among large words can be low.
#[test]
fn an_empty_line_can_be_lower_than_the_words_around_it() {
    let theme = themed(|_| {});
    let heights = |own: &[ParagraphStyle]| {
        let mut slide = slide_of("One\n\n\nTwo", own);
        let ObjectKind::Text { spans, .. } = &mut slide.objects[0].kind else { panic!("no words") };
        *spans = vec![TextSpan::new(4, 6, SpanStyle { size: Some(10.0), ..SpanStyle::default() })];
        let place = text_place(&mut Fonts::bundled_only(), &slide, &theme, slide.objects[0].id).expect("placed");
        place.lines().iter().map(|row| row.bottom - row.top).collect::<Vec<_>>()
    };
    let low = ParagraphStyle { line_height: Some(1.0), ..plain() };
    assert_eq!(heights(&[plain(), low.clone(), low, plain()]), [50.0, 10.0, 10.0, 50.0]);
    assert_eq!(heights(&[]), [50.0; 4], "as it has been for boxes without");
}

/// A mark's own colour and size are its alone: the words stay where they are and as they are.
#[test]
fn a_mark_has_its_own_colour_and_size() {
    let theme = themed(|_| {});
    let own = ParagraphStyle { list: Some(ListStyle::Bullets), indent: Some(100.0), hang: Some(90.0), ..plain() };
    let looks = |own: &ParagraphStyle| {
        let (text, own) = ("One and two", std::slice::from_ref(own));
        let style = theme.templates[0].style_for(&Role::primary()).expect("the main box");
        let lines = Lines::new(&mut Fonts::bundled_only(), (text, &[], own), style);
        let sign = lines.marks[0].as_ref().expect("a mark");
        (sign.look.first().map(|span| (span.style.fill, span.style.size)), sign.alone, laid(&theme, text, own).lines())
    };
    let red = Rgba::rgb(255, 0, 0);
    let (_, wide, rows) = looks(&own);
    let (look, same, there) = looks(&ParagraphStyle { marker_color: Some(red), ..own.clone() });
    assert_eq!((look, same), (Some((Some(red), None)), wide));
    assert_eq!(format!("{there:?}"), format!("{rows:?}"));
    let (look, half, there) = looks(&ParagraphStyle { marker_size: Some(0.5), ..own.clone() });
    assert_eq!(look, Some((None, Some(25.0))));
    near(half, wide / 2.0, "half as wide");
    assert_eq!(format!("{there:?}"), format!("{rows:?}"));
    // An arrow is taken from the slides' own typeface.
    let arrow = [ParagraphStyle { marker: Some("\u{2192}".to_owned()), ..own }];
    let style = theme.templates[0].style_for(&Role::primary()).expect("the main box");
    let lines = Lines::new(&mut Fonts::bundled_only(), ("One", &[], &arrow), style);
    let family = lines.marks[0].as_ref().and_then(|sign| sign.look[0].style.font_family.clone());
    assert_eq!(family.as_deref(), Some(sp_model::DEFAULT_FONT_FAMILY));
}

/// A picture in place of a dot: 0.7 of the letters' size high, on their baseline, as wide as its own shape
/// says, and the words after it where they would be after a dot, or right after a wider picture.
#[test]
fn a_picture_stands_on_the_line_in_place_of_the_dot() {
    let theme = themed(|_| {});
    let picture = |wide: u32, high: u32| {
        let dots = [255, 0, 0, 255].repeat((wide * high) as usize);
        Some(sp_model::MarkPicture::new(wide, high, &dots).unwrap())
    };
    let placed = |own: &ParagraphStyle| {
        let slide = slide_of("Rock\nHill", &[own.clone(), plain()]);
        place_object_words(&mut Fonts::bundled_only(), &slide, &theme, slide.objects[0].id, 0.0).expect("words").0
    };
    let dot = ParagraphStyle { list: Some(ListStyle::Bullets), indent: Some(60.0), hang: Some(60.0), ..plain() };
    let own = ParagraphStyle { marker_picture: picture(10, 20), marker_size: Some(2.0), ..dot.clone() };
    let (with, without) = (placed(&own), placed(&dot));
    let [wide, high] = with.marks[0].picture.as_ref().expect("a picture").1;
    near(high, 0.7 * 2.0 * 50.0, "high");
    near(wide, high / 2.0, "wide");
    near(with.marks[0].x, without.marks[0].x, "where the dot starts");
    let starts = |own: &ParagraphStyle| laid(&theme, "Rock\nHill", &[own.clone(), plain()]).lines()[0].left;
    near(starts(&own), starts(&dot), "the words after it");
    let broad = ParagraphStyle { marker_picture: picture(40, 10), ..dot.clone() };
    near(starts(&broad) - starts(&dot), 0.7 * 50.0 * 4.0 - 60.0, "right after a broad one");
    // Drawn as a picture, and the dot isn't.
    use vello::low_level::vello_encoding::Patch;
    let scene = |own: &ParagraphStyle| {
        let slide = slide_of("Rock\nHill", &[own.clone(), plain()]);
        let built = build_scene(&mut Fonts::bundled_only(), Some(&slide), &theme, 1920, 1080);
        let resources = &built.scene.encoding().resources;
        let picture = |patch: &&Patch| matches!(patch, Patch::Image { .. });
        (resources.patches.iter().filter(picture).count(), resources.glyphs.len())
    };
    let ((pictures, letters), (none, all)) = (scene(&own), scene(&dot));
    assert_eq!((pictures, none), (1, 0));
    assert!(letters < all, "{letters} glyphs, {all} with the dot");
    // A number keeps its number.
    let number = ParagraphStyle { list: Some(ListStyle::Numbers), marker_picture: picture(9, 9), ..dot };
    assert!(placed(&number).marks[0].picture.is_none());
}
