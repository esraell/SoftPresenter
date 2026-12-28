//! A title or text box with a style of its own (`p:style`): it goes over what the layout and the master say.

use super::*;

const STYLE: &str = "<p:style><a:lnRef idx=\"3\"><a:srgbClr val=\"00FF00\"/></a:lnRef><a:fillRef idx=\"1\"><a:schemeClr val=\"accent1\"/></a:fillRef>\
     <a:effectRef idx=\"0\"/><a:fontRef idx=\"minor\"><a:schemeClr val=\"lt1\"/></a:fontRef></p:style>";
const WORDS: &str = "<a:p><a:r><a:t>Welcome</a:t></a:r></a:p>";

/// The slide's title, with this style, and with this in its own properties. The master's title has this
/// look; its words are dark blue and in Georgia.
fn title(style: &str, own: &str, words: &str, masters: &str) -> Vec<Object> {
    let shape = text_shape("Own title", "<p:ph type=\"title\"/>", own, words)
        .replace("<p:txBody>", &format!("{style}<p:txBody>"));
    let mut parts = unzip_all(&one_slide(&shape));
    let master = parts.iter_mut().find(|(name, _)| name == "ppt/slideMasters/slideMaster1.xml").unwrap();
    let place = xfrm(457_200, 205_979, 8_229_600, 857_250);
    let xml = String::from_utf8(master.1.clone()).unwrap();
    assert_eq!(xml.matches(&place).count(), 1);
    master.1 = xml.replace(&place, &format!("{place}{masters}")).into_bytes();
    let read = read(&zipped(&parts), "D.pptx", 300, &mut numbered_saver(), &on).unwrap();
    read.slides[0].objects.iter().filter(|object| object.name == "Own title").cloned().collect()
}

const NONE: &str = "<a:noFill/><a:ln><a:noFill/></a:ln>";
const ACCENT: Rgba = Rgba::rgb(0x4F, 0x81, 0xBD);

#[test]
fn a_titles_own_style_goes_over_the_masters_look() {
    for masters in ["", NONE, "<a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill>"] {
        let came = title(STYLE, "", WORDS, masters);
        let [box_with_words] = &came[..] else { panic!("{came:?}") };
        assert_eq!(box_with_words.fill, Some(ACCENT), "{masters}");
        assert_eq!(box_with_words.stroke.as_ref().map(|line| line.color), Some(Rgba::rgb(0, 255, 0)), "{masters}");
        let style = text_of(box_with_words).1;
        assert_eq!((style.fill, style.font_family.as_deref()), (Some(Rgba::WHITE), Some("Verdana")), "{masters}");
    }
}

#[test]
fn what_a_title_says_itself_goes_over_its_style() {
    let own = "<a:solidFill><a:srgbClr val=\"0000FF\"/></a:solidFill><a:ln><a:noFill/></a:ln>";
    let red =
        "<a:p><a:r><a:rPr><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></a:rPr><a:t>Welcome</a:t></a:r></a:p>";
    let came = title(STYLE, own, red, NONE);
    assert_eq!((came[0].fill, came[0].stroke.is_none()), (Some(Rgba::rgb(0, 0, 255)), true));
    assert_eq!(text_of(&came[0]).1.fill, Some(Rgba::rgb(255, 0, 0)));
    // Its own line without a colour has its style's.
    let came = title(STYLE, "<a:ln w=\"12700\"/>", WORDS, NONE);
    assert_eq!(came[0].stroke.as_ref().map(|line| line.color), Some(Rgba::rgb(0, 255, 0)));
}

#[test]
fn a_style_that_names_nothing_leaves_the_masters_look() {
    let nothing = "<p:style><a:lnRef idx=\"0\"><a:srgbClr val=\"00FF00\"/></a:lnRef><a:fillRef idx=\"0\"><a:srgbClr val=\"00FF00\"/></a:fillRef>\
         <a:effectRef idx=\"0\"/><a:fontRef idx=\"none\"/></p:style>";
    let masters = "<a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill><a:ln w=\"25400\"><a:solidFill><a:srgbClr val=\"0000FF\"/></a:solidFill></a:ln>";
    for style in ["", nothing] {
        let came = title(style, "", WORDS, masters);
        assert_eq!(came[0].fill, Some(Rgba::rgb(255, 0, 0)), "{style}");
        assert_eq!(came[0].stroke.as_ref().map(|line| line.color), Some(Rgba::rgb(0, 0, 255)), "{style}");
        let look = text_of(&came[0]).1;
        assert_eq!(look.fill, Some(Rgba::rgb(0x1F, 0x49, 0x7D)), "{style}");
        assert_eq!(look.font_family.as_deref(), Some("Georgia"), "{style}");
    }
}
