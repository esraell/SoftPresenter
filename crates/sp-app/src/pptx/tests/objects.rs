//! Embedded objects, which come in as the picture the file keeps of them ([`crate::pptx::objects`]).

use super::*;

const BOX: [i64; 4] = [1_000_000, 500_000, 2_000_000, 1_000_000];

/// An object in the box of every test, with this in its element.
fn object(attributes: &str, inside: &str) -> String {
    let [x, y, w, h] = BOX;
    format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"5\" name=\"Budget\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>\
         <p:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></p:xfrm><a:graphic>\
         <a:graphicData uri=\"http://schemas.openxmlformats.org/presentationml/2006/ole\">\
         <p:oleObj {attributes} progId=\"Sheet.8\"><p:embed/>{inside}</p:oleObj></a:graphicData></a:graphic></p:graphicFrame>"
    )
}

/// The picture kept inside an object's element.
fn inside(x: i64, look: &str) -> String {
    let [_, y, w, h] = BOX;
    let place = xfrm(x, y, w, h);
    format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"0\" name=\"\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId2\"/>\
         <a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{place}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>{look}</p:spPr></p:pic>"
    )
}

/// An older drawing with one shape, `_s7`, with these attributes and this in it.
fn drawing(attributes: &str, inside: &str) -> String {
    format!(
        "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\">\
         <v:shapetype id=\"_t75\" filled=\"f\" stroked=\"f\"/><v:shape id=\"_s7\" type=\"#_t75\" {attributes}>{inside}</v:shape></xml>"
    )
}

const IMAGE: &str = "<v:imagedata o:relid=\"rId1\"/>";

/// A slide of these shapes, with a picture (`rId2`) and an older drawing beside it.
fn deck(shapes: &str, picture: &str, drawing: &str) -> Vec<u8> {
    let picture = format!("../media/{picture}");
    let links = vec![("rId2", "image", picture.as_str()), ("rId3", "vmlDrawing", "../drawings/vmlDrawing1.vml")];
    frame(
        &[(String::new(), slide("", "", shapes), links)],
        vec![
            ("ppt/media/image1.png".to_owned(), picture_bytes()),
            ("ppt/media/image2.emf".to_owned(), b"\x01\0\0\0".to_vec()),
            ("ppt/drawings/vmlDrawing1.vml".to_owned(), drawing.as_bytes().to_vec()),
            rels("ppt/drawings/vmlDrawing1.vml", &[("rId1", "image", "../media/image1.png")]),
        ],
    )
}

/// The pictures on the slide by their names, and the slide's marks.
fn came(deck: &[u8]) -> (Vec<String>, Vec<String>) {
    let read = read(deck, "D.pptx", 300, &mut numbered_saver(), &on).unwrap();
    let pictures = read.slides[0].objects.iter().filter(|object| matches!(object.kind, ObjectKind::Image { .. }));
    let unit = 1920.0 / 9_144_000.0;
    let names = pictures
        .map(|picture| {
            let frame = picture.frame.unwrap();
            for (side, emu) in [frame.x, frame.y, frame.w, frame.h].into_iter().zip(BOX) {
                assert!((side - emu as f32 * unit).abs() < 0.01, "{frame:?}");
            }
            picture.name.clone()
        })
        .collect();
    (names, read.check.into_iter().flat_map(|(_, why)| why).collect())
}

const LEFT_OUT: &str = "an embedded object couldn't come in";
const AS_PICTURE: &str = "an embedded object came in as its picture";

#[test]
fn an_object_comes_in_as_the_picture_kept_in_it_with_nothing_to_check() {
    let [x, ..] = BOX;
    let of = |look: &str, picture: &str| came(&deck(&object("", &inside(x, look)), picture, "<xml/>"));
    assert_eq!(of("<a:noFill/>", "image1.png"), (vec!["Budget".to_owned()], vec![]));
    // The newer form has no picture in it, and the older one beside it has.
    let both = object("spid=\"_s1\"", "").replace(
        "</p:oleObj>",
        &format!("</p:oleObj><mc:Fallback><p:oleObj>{}</p:oleObj></mc:Fallback>", inside(x, "")),
    );
    assert_eq!(came(&deck(&both, "image1.png", "<xml/>")), (vec!["Budget".to_owned()], vec![]));
    // One on a colour, which isn't drawn.
    let filled = of("<a:solidFill><a:srgbClr val=\"FFFF00\"/></a:solidFill>", "image1.png");
    assert_eq!(filled.1, [AS_PICTURE]);
    assert_eq!(filled.0.len(), 1);
    // One in a form that isn't read is said once, as what it is.
    assert_eq!(of("", "image2.emf"), (vec![], vec![LEFT_OUT.to_owned()]));
}

#[test]
fn an_object_whose_picture_lies_somewhere_else_is_named() {
    let (names, why) = came(&deck(&object("", &inside(BOX[0] + 9, "")), "image1.png", "<xml/>"));
    assert_eq!((names.len(), why), (1, vec![AS_PICTURE.to_owned()]));
}

#[test]
fn an_object_of_an_older_file_has_its_picture_from_the_drawing_beside_the_slide() {
    let of = |id: &str, drawing: &str| came(&deck(&object(&format!("spid=\"{id}\""), ""), "image1.png", drawing));
    let whole = (vec!["Budget".to_owned()], vec![]);
    let left_out = (vec![], vec![LEFT_OUT.to_owned()]);
    assert_eq!(of("_s7", &drawing("", IMAGE)), whole);
    assert_eq!(of("_s7", &drawing("fillcolor=\"yellow\" stroked=\"false\"", IMAGE)), whole);
    // Another shape's picture, none, one the drawing has no link for, and only a part of one.
    assert_eq!(of("_s8", &drawing("", IMAGE)), left_out);
    assert_eq!(of("_s7", &drawing("", "")), left_out);
    assert_eq!(of("_s7", &drawing("", "<v:imagedata o:relid=\"rId9\"/>")), left_out);
    assert_eq!(of("_s7", &drawing("", "<v:imagedata o:relid=\"rId1\" cropleft=\"9f\"/>")), left_out);
    // A drawing that can't be read.
    assert_eq!(of("_s7", "<xml><br></xml>"), left_out);
    // What wouldn't look so here.
    for (attributes, inside) in [
        ("stroked=\"t\"", IMAGE.to_owned()),
        ("filled=\"t\"", IMAGE.to_owned()),
        ("style=\"rotation:90\"", IMAGE.to_owned()),
        ("", format!("{IMAGE}<v:shadow on=\"t\"/>")),
        ("", "<v:imagedata o:relid=\"rId1\" grayscale=\"t\"/>".to_owned()),
    ] {
        let (names, why) = of("_s7", &drawing(attributes, &inside));
        assert_eq!((names.len(), why), (1, vec![AS_PICTURE.to_owned()]), "{attributes} {inside}");
    }
}

#[test]
fn an_older_drawing_is_read_once_and_one_too_large_leaves_the_deck_whole() {
    let old = object("spid=\"_s7\"", "");
    let long = |bytes: usize| drawing("", IMAGE).replace("</xml>", &format!("<!--{}--></xml>", "x".repeat(bytes)));
    let (read, held) = read_counted(&deck(&old.repeat(20), "image1.png", &long(1_000_000)), MOST, &on);
    let pictures = |read: &Read| {
        read.slides[0].objects.iter().filter(|object| matches!(object.kind, ObjectKind::Image { .. })).count()
    };
    assert_eq!(pictures(&read.unwrap()), 20);
    assert!((1_000_000..2_000_000).contains(&held.bytes), "{}", held.bytes);
    let (names, why) = came(&deck(&old, "image1.png", &long(LARGEST_PART)));
    assert_eq!((names.len(), why), (0, vec![LEFT_OUT.to_owned()]));
}
