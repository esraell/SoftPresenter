use super::super::tests::*;
use super::*;

/// A text box with these paragraphs.
pub(super) fn boxed(body: &str) -> String {
    let place = xfrm(0, 0, 4_000_000, 2_000_000);
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"T\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>\
         <p:spPr>{place}</p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody></p:sp>"
    )
}

/// The words of a slide's one text box, its own look, and those of its words that have another.
pub(super) fn came(body: &str) -> (String, TextStyle, Vec<sp_model::TextSpan>) {
    in_box(&boxed(body))
}

/// The same of a box as given.
fn in_box(shape: &str) -> (String, TextStyle, Vec<sp_model::TextSpan>) {
    let read = read(&one_slide(shape), "Looks.pptx", 300, &mut numbered_saver(), &on).unwrap();
    let mut texts = read.slides[0].objects.iter().filter_map(|o| match &o.kind {
        ObjectKind::Text { text, style, spans, .. } => Some((text.clone(), style.clone(), spans.clone())),
        _ => None,
    });
    texts.next_back().unwrap()
}

/// A run of words with these run properties.
pub(super) fn run(attrs: &str, inside: &str, words: &str) -> String {
    format!("<a:r><a:rPr {attrs}>{inside}</a:rPr><a:t>{words}</a:t></a:r>")
}

const BLUE: Rgba = Rgba::rgb(0, 0, 255);
const GREEN: &str = "<a:solidFill><a:srgbClr val=\"00FF00\"/></a:solidFill>";

#[test]
fn a_link_is_underlined_in_the_themes_colour_whatever_colour_its_words_have() {
    let link = "<a:hlinkClick r:id=\"rId9\"/>";
    let kept = "<a:hlinkClick r:id=\"rId9\"><a:extLst><a:ext uri=\"{A}\"><h:hlinkClr xmlns:h=\"h\" val=\"tx\"/></a:ext></a:extLst></a:hlinkClick>";
    let jump = "<a:hlinkClick r:id=\"\" action=\"ppaction://hlinkshowjump?jump=nextslide\"/>";
    let nowhere = "<a:hlinkClick r:id=\"\"/>";
    let look = |inside: &str| {
        let (words, style, spans) =
            came(&format!("<a:p>{}{}</a:p>", run("", "", "Longer plain words "), run("u=\"none\"", inside, "linked")));
        assert_eq!((words.as_str(), style.underline), ("Longer plain words linked", Some(false)));
        spans.first().map(|span| (span.start, span.end, span.style.fill, span.style.underline))
    };
    assert_eq!(look(link), Some((19, 25, Some(BLUE), Some(true))));
    assert_eq!(look(&format!("{GREEN}{link}")), Some((19, 25, Some(BLUE), Some(true))));
    assert_eq!(look(&format!("{GREEN}{kept}")), Some((19, 25, Some(Rgba::rgb(0, 255, 0)), Some(true))));
    assert_eq!(look(jump), Some((19, 25, Some(BLUE), Some(true))));
    assert_eq!(look(nowhere), None, "a link taken away is none");
}

#[test]
fn raised_letters_capitals_and_the_colour_behind_words_are_each_runs_own() {
    let marked = "<a:highlight><a:schemeClr val=\"accent1\"/></a:highlight>";
    let body = [
        run("", "", "Plain words and more "),
        run("baseline=\"30000\"", "", "up"),
        run("baseline=\"-25000\"", "", "down"),
        run("baseline=\"0\"", "", "level"),
        run("cap=\"small\"", "", "Small"),
        run("cap=\"all\"", "", "all"),
        run("", marked, "marked"),
    ];
    let (words, style, spans) = came(&format!("<a:p>{}</a:p>", body.concat()));
    assert_eq!((words.as_str(), style.caps), ("Plain words and more updownlevelSmallallmarked", Some(Caps::None)));
    let none = sp_model::SpanStyle::default;
    let accent = Rgba::rgb(0x4F, 0x81, 0xBD);
    assert_eq!(
        spans.iter().map(|span| (span.start, span.end, span.style.clone())).collect::<Vec<_>>(),
        [
            (21, 23, sp_model::SpanStyle { raised: Some(0.3), ..none() }),
            (23, 27, sp_model::SpanStyle { raised: Some(-0.25), ..none() }),
            (32, 37, sp_model::SpanStyle { capitals: Some(sp_model::Capitals::Small), ..none() }),
            (37, 40, sp_model::SpanStyle { capitals: Some(sp_model::Capitals::All), ..none() }),
            (40, 46, sp_model::SpanStyle { highlight: Some(accent), ..none() }),
        ]
    );
    // A whole box in capitals is set for the box, as it can be by hand; past all reason is not kept.
    let (_, style, spans) = came(&format!("<a:p>{}</a:p>", run("cap=\"all\" baseline=\"0\"", "", "Loud")));
    assert_eq!((style.caps, spans.len()), (Some(Caps::AllCaps), 0));
    let (_, _, spans) = came(&format!("<a:p>{}</a:p>", run("baseline=\"99000000\"", "", "Far")));
    assert_eq!(spans[0].style.raised, Some(1.0));
}

#[test]
fn words_in_columns_keep_them_and_the_room_between() {
    let of = |attrs: &str| {
        let words = "<a:p><a:r><a:rPr/><a:t>Words</a:t></a:r></a:p>";
        in_box(&boxed(words).replace("<a:bodyPr/>", &format!("<a:bodyPr {attrs}/>"))).1.columns
    };
    let two = of("numCol=\"2\"").unwrap();
    assert_eq!((two.count(), two.gap), (2, 0), "none between them unless the file says so");
    let three = of("numCol=\"3\" spcCol=\"127000\"").unwrap();
    assert!(three.count() == 3 && three.gap > 0);
    for none in ["", "numCol=\"1\"", "numCol=\"-4\"", "numCol=\"900\"", "numCol=\"2\" wrap=\"none\""] {
        assert_eq!(of(none), None, "{none}");
    }
}

#[test]
fn the_mark_of_a_line_that_starts_with_a_link_is_no_link() {
    let link = "<a:hlinkClick r:id=\"rId9\"/>";
    let line = |inside: &str, words: &str| {
        format!("<a:p><a:pPr><a:buChar char=\"\u{2022}\"/></a:pPr>{}</a:p>", run("", inside, words))
    };
    let marks = |body: &str| {
        let read = read(&one_slide(&boxed(body)), "Looks.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let words = read.slides[0].objects.iter().find(|object| matches!(object.kind, ObjectKind::Text { .. }));
        words.unwrap().paragraphs().iter().map(|own| own.marker_color).collect::<Vec<_>>()
    };
    let green = Rgba::rgb(0, 255, 0);
    // Also where every word is a link, so that the whole box is as they are.
    assert_eq!(marks(&(line(link, "One") + &line(link, "Two"))), [Some(Rgba::BLACK); 2]);
    let some = line("", "One") + &line(&format!("{GREEN}{link}"), "Two");
    assert_eq!(marks(&some), [None, Some(green)]);
    // A colour the file gives the mark is before that one, also where it is the link's.
    let own = |colour: &str| line(link, "One").replacen("<a:pPr>", &format!("<a:pPr><a:buClr>{colour}</a:buClr>"), 1);
    assert_eq!(marks(&own("<a:srgbClr val=\"FF0000\"/>")), [Some(Rgba::rgb(255, 0, 0))]);
    let as_words = own("<a:srgbClr val=\"FF0000\"/>").replacen("</a:buClr>", "</a:buClr><a:buClrTx/>", 1);
    assert_eq!(marks(&as_words), [Some(Rgba::BLACK)]);
    let links = one_slide(&boxed(&own("<a:schemeClr val=\"hlink\"/>")));
    let read = read(&links, "Looks.pptx", 300, &mut numbered_saver(), &on).unwrap();
    let words = read.slides[0].objects.iter().find(|object| matches!(object.kind, ObjectKind::Text { .. })).unwrap();
    let ObjectKind::Text { style, .. } = &words.kind else { panic!() };
    assert_eq!(words.paragraphs()[0].marker_color, style.fill, "as the link");
    let later = format!(
        "<a:p><a:pPr><a:buChar char=\"\u{2022}\"/></a:pPr>{}{}</a:p>",
        run("", "", "See "),
        run("", link, "it")
    );
    assert!(marks(&later).is_empty(), "the first word is none");
    assert!(marks(&format!("<a:p>{}</a:p>", run("", link, "One"))).is_empty(), "no list, no mark");
}
