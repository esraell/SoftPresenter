//! Lines with looks of their own ([`crate::pptx::lines`]).

use super::*;

/// The words of the first box of a slide, the look of the box and those of its lines.
fn lines_of(body: &str) -> (String, TextStyle, Vec<ParagraphStyle>) {
    let shape = text_shape("T", "", &xfrm(0, 0, 4000000, 2000000), body);
    let read = read(&one_slide(&shape), "D.pptx", 300, &mut numbered_saver(), &on).unwrap();
    let ObjectKind::Text { text, style, paragraphs, .. } = read.slides[0].objects[1].kind.clone() else {
        panic!("no words")
    };
    assert_eq!(sp_model::paragraphs::normalize(paragraphs.clone(), &text), paragraphs, "a file may hold them");
    (text, style, paragraphs)
}

fn paragraph(attributes: &str, inside: &str, words: &str) -> String {
    format!("<a:p><a:pPr {attributes}>{inside}</a:pPr><a:r><a:t>{words}</a:t></a:r></a:p>")
}

/// What stands before each line.
fn marks_of(body: &str) -> Vec<String> {
    let (text, style, mut own) = lines_of(body);
    // (With no looks of their own, all lines are as the box has them.)
    own.resize(text.lines().count().max(own.len()), ParagraphStyle::default());
    let marks = sp_model::paragraphs::marks(&own, &text, style.list.unwrap());
    marks.into_iter().map(Option::unwrap_or_default).collect()
}

const ROUND_DOT: &str = "<a:buChar char=\"\u{2022}\"/>";

#[test]
fn only_the_lines_with_a_dot_have_one() {
    let (faith, hope) = (paragraph("", ROUND_DOT, "Faith"), paragraph("", ROUND_DOT, "Hope"));
    // Where all have one it is the box's list, empty lines or not.
    let (text, style, own) = lines_of(&format!("{faith}<a:p><a:pPr>{ROUND_DOT}</a:pPr></a:p>{hope}"));
    assert_eq!((text.as_str(), style.list, own.len()), ("Faith\n\nHope", Some(ListStyle::Bullets), 0));
    // Where only some do, the others say so. An older version gives those a dot: none is lost.
    let title = paragraph("", "<a:buNone/>", "Three things");
    let body = format!("{title}{faith}{hope}");
    let (text, style, own) = lines_of(&body);
    assert_eq!((text.as_str(), style.list, own.len()), ("Three things\nFaith\nHope", Some(ListStyle::Bullets), 3));
    assert_eq!(marks_of(&body), ["", "\u{2022}", "\u{2022}"]);
    // A line broken within its paragraph has one dot, and goes on under its words.
    let broken = format!(
        "<a:p><a:pPr marL=\"127000\" indent=\"-127000\">{ROUND_DOT}</a:pPr><a:r><a:t>Faith</a:t></a:r><a:br/><a:r><a:t>and hope</a:t></a:r></a:p>"
    );
    let (text, _, own) = lines_of(&broken);
    assert_eq!((text.as_str(), own.len()), ("Faith\nand hope", 2));
    assert_eq!((own[0].continued, own[1].continued, own[1].indent), (false, true, own[0].indent));
    assert_eq!(marks_of(&broken), ["\u{2022}", ""]);
    // A break written into a run is one too.
    assert_eq!(lines_of(&paragraph("", ROUND_DOT, "Faith\nand hope")).2.len(), 2);
    // None has one: there is none, and nothing to say.
    let (text, style, own) = lines_of(&title);
    assert_eq!((text.as_str(), style.list, own.len()), ("Three things", Some(ListStyle::None), 0));
    // A blank as the sign shows nothing.
    assert_eq!(lines_of(&paragraph("", "<a:buChar char=\" \"/>", "Faith")).1.list, Some(ListStyle::None));
}

#[test]
fn a_line_keeps_its_own_sign_and_number() {
    let sign = |font: &str, sign: &str| {
        let font = if font.is_empty() { String::new() } else { format!("<a:buFont typeface=\"{font}\"/>") };
        marks_of(&(paragraph("", &format!("{font}<a:buChar char=\"{sign}\"/>"), "Faith") + "<a:p/>")).swap_remove(0)
    };
    assert_eq!(sign("Arial", "\u{2013}"), "\u{2013}");
    assert_eq!(sign("", "\u{bb}"), "\u{bb}");
    assert_eq!(sign("Wingdings", "\u{a7}"), "\u{25aa}");
    assert_eq!(sign("Wingdings", "\u{f0a7}"), "\u{25aa}", "the same, out of the way of real letters");
    assert_eq!(sign("Wingdings", "q"), "\u{25a1}");
    assert_eq!(sign("Wingdings 3", "\u{f075}"), "\u{25b6}");
    // One we don't know is the round dot, and never the letter it is written as.
    for (own, shown) in
        [("\u{2756}", "\u{25c6}"), ("\u{2713}", "\u{221a}"), ("\u{27a4}", "\u{25b6}"), ("\u{25aa}", "\u{25aa}")]
    {
        assert_eq!(sign("Arial", own), shown, "one there is on every computer");
    }
    for own in ["\u{1f600}", "\u{2b50}", "\u{2602}"] {
        assert_eq!(sign("Arial", own), "\u{2022}", "{own}");
    }
    for (font, own) in
        [("Wingdings", "J"), ("Wingdings 2", "J"), ("Webdings", "J"), ("Symbol", "\u{b7}"), ("Odd", "\u{f04a}")]
    {
        assert_eq!(sign(font, own), "\u{2022}", "{font}");
    }
    // Another dot over the one it would have had, and a picture as one.
    let own = marks_of(&(paragraph("", "<a:buBlip/>", "x") + &paragraph("", "<a:buNone/>", "y")));
    assert_eq!(own, ["\u{2022}", ""]);

    let number = |kind: &str| format!("<a:buAutoNum type=\"{kind}\"/>");
    let two = |inside: &str| marks_of(&(paragraph("", inside, "One") + &paragraph("", inside, "Two")));
    assert_eq!(two(&number("alphaLcParenR")), ["a)", "b)"]);
    assert_eq!(two(&number("romanUcPeriod")), ["I.", "II."]);
    assert_eq!(two("<a:buAutoNum type=\"arabicPeriod\" startAt=\"5\"/>"), ["5.", "6."]);
    assert_eq!(two(&number("hebrew2Minus")), ["1.", "2."], "scripts we don't count in");
    assert_eq!(lines_of(&paragraph("", &number("hebrew2Minus"), "One")).1.list, Some(ListStyle::Numbers));
    // A list goes on past what is deeper, however far in that is set; one counted another way is new.
    let deep = |lvl: u8, margin: u32, inside: &str| paragraph(&format!("lvl=\"{lvl}\" marL=\"{margin}\""), inside, "x");
    let (arabic, letter) = (number("arabicPeriod"), number("alphaLcPeriod"));
    let nested = [
        deep(0, 514_350, &arabic),
        deep(0, 514_350, &arabic),
        deep(1, 971_550, &letter),
        deep(1, 457_200, "<a:buNone/>"),
        deep(1, 914_400, &letter),
        deep(0, 457_200, &arabic),
        deep(0, 457_200, &arabic),
        deep(1, 914_400, &letter),
    ];
    assert_eq!(marks_of(&nested.concat()), ["1.", "2.", "a.", "", "a.", "3.", "4.", "a."]);
    assert_eq!(marks_of(&[deep(0, 0, &arabic), deep(0, 0, &letter)].concat()), ["1.", "a."]);
    // Fewer lines with a number than without, and one with a dot.
    let mixed = [paragraph("", "", "a"), paragraph("", "", "b"), paragraph("", &number("arabicPeriod"), "c")].concat();
    assert_eq!(marks_of(&mixed), ["", "", "1."]);
    assert_eq!(marks_of(&(mixed + &paragraph("", ROUND_DOT, "d"))), ["", "", "1.", "\u{2022}"]);
}

#[test]
fn a_line_keeps_its_indent_its_room_its_height_and_its_side() {
    // A slide 720 points wide is 1920 of our units: a point is 2.67 of them, 12,700 EMU too.
    let point = 1920.0 / 720.0;
    let near = |own: Option<f32>, points: f32| own.is_some_and(|own| (own - points * point).abs() < 0.6);
    let two = |first: &str, inside: &str| lines_of(&(paragraph(first, inside, "One") + &paragraph("", "", "Two")));
    let (_, _, own) = two("marL=\"342900\" indent=\"-342900\"", ROUND_DOT);
    assert!(near(own[0].indent, 27.0) && near(own[0].hang, 27.0), "{own:?}");
    assert_eq!((own[1].indent, own[1].hang, own[1].list), (None, None, Some(ListStyle::None)));
    // Its first row further in, and never out of the box.
    assert!(near(two("indent=\"127000\"", "").2[0].hang, -10.0));
    let out = two("marL=\"127000\" indent=\"-254000\"", "").2;
    assert!(near(out[0].hang, 10.0) && near(out[0].indent, 10.0), "{out:?}");
    assert!(two("marL=\"1e11\" indent=\"-1e11\"", "").2[0].indent == Some(4000.0));
    // Room between three lines: 12 points under the first, half a line of 18 points over the last.
    let (_, style, own) = lines_of(&format!(
        "{}{}{}",
        paragraph("", "<a:spcAft><a:spcPts val=\"1200\"/></a:spcAft>", "One"),
        paragraph("", "", "Two"),
        paragraph("", "<a:spcBef><a:spcPct val=\"50000\"/></a:spcBef>", "Three"),
    ));
    assert!(near(own[0].after, 12.0) && near(own[2].before, 0.5 * 18.0 * 1.2), "{own:?}");
    assert_eq!((own[0].before, own[1].before, own[1].after), (Some(0.0), Some(0.0), Some(0.0)));
    assert!(near(style.paragraph_spacing, (12.0 + 10.8) / 2.0), "the box has their middle");
    // The same room everywhere is the box's, whichever side of the lines it is on, and goes by the
    // letters there are.
    let spaced = "<a:spcBef><a:spcPct val=\"100000\"/></a:spcBef>";
    let large = |words: &str| paragraph("", spaced, words).replace("<a:r>", "<a:r><a:rPr sz=\"3600\"/>");
    let (_, style, own) = lines_of(&(large("One") + &large("Two")));
    assert!(own.is_empty() && near(style.paragraph_spacing, 36.0 * 1.2), "{:?}", style.paragraph_spacing);
    // Lines closer together, by a share and by points.
    let high = |inside: &str| two("", &format!("<a:lnSpc>{inside}</a:lnSpc>"));
    let (_, style, own) = high("<a:spcPct val=\"90000\"/>");
    assert_eq!((style.line_height, own[0].line_height, own[1].line_height), (Some(1.08), None, Some(1.2)));
    assert_eq!(high("<a:spcPts val=\"3600\"/>").1.line_height, Some(2.0));
    assert_eq!(high("<a:spcPct val=\"9000000\"/>").2.len(), 2);
    // Its side.
    let (_, style, own) = two("algn=\"r\"", "");
    assert_eq!((style.align, own[0].align, own[1].align), (Some(Align::Right), None, Some(Align::Left)));
}

#[test]
fn a_box_of_very_many_lines_has_one_look() {
    let own = |many: usize| {
        let (text, style, own) =
            lines_of(&(paragraph("marL=\"127000\"", ROUND_DOT, "x") + &paragraph("", "", "y").repeat(many - 1)));
        (text.matches('\n').count() + 1, style.list, own.len())
    };
    assert_eq!(own(MOST_PARAGRAPHS), (512, Some(ListStyle::Bullets), 512));
    assert_eq!(own(MOST_PARAGRAPHS + 1), (513, Some(ListStyle::Bullets), 0));
}

#[test]
fn lines_left_out_take_their_looks_along() {
    let own = |indent: f32, continued: bool| ParagraphStyle { indent: Some(indent), continued, ..Default::default() };
    let all = [own(1.0, false), own(2.0, true), own(3.0, false), own(4.0, false)];
    let (text, _, kept) = without_lines_around(" \nFaith\nHope\n", &[], &all).unwrap();
    assert_eq!((text.as_str(), kept), ("Faith\nHope", vec![own(2.0, false), own(3.0, false)]));
    assert_eq!(without_lines_around("\nFaith", &[], &[]).unwrap().2, []);
}
