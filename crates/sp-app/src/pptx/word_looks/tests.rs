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
    let read = read(&one_slide(&boxed(body)), "Looks.pptx", 300, &mut numbered_saver(), &on).unwrap();
    let texts = read.slides[0].objects.iter().filter_map(|o| match &o.kind {
        ObjectKind::Text { text, style, spans, .. } => Some((text.clone(), style.clone(), spans.clone())),
        _ => None,
    });
    texts.last().unwrap()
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
