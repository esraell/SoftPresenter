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
    // One on a colour, and one on a pattern, which isn't drawn.
    let yellow = "<a:solidFill><a:srgbClr val=\"FFFF00\"/></a:solidFill>";
    assert_eq!(of(yellow, "image1.png"), (vec!["Budget".to_owned()], vec![]));
    let filled = of("<a:pattFill prst=\"pct50\"/>", "image1.png");
    assert_eq!(filled.1, [AS_PICTURE]);
    assert_eq!(filled.0.len(), 1);
    // One in a form that isn't read is said once, as what it is.
    assert_eq!(of("", "image2.emf"), (vec![], vec![LEFT_OUT.to_owned()]));
}

#[test]
fn a_picture_with_clear_parts_lies_on_its_own_colour() {
    let mut clear = Vec::new();
    let mut encoder = png::Encoder::new(&mut clear, 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&[0; 16]).unwrap();
    let of = |picture: Vec<u8>, blip: &str, look: &str| {
        let shape = inside(BOX[0], look).replace("<a:blip r:embed=\"rId2\"/>", blip);
        let links = vec![("rId2", "image", "../media/image1.png")];
        let deck =
            frame(&[(String::new(), slide("", "", &shape), links)], vec![("ppt/media/image1.png".to_owned(), picture)]);
        let read = read(&deck, "D.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert!(read.check.is_empty(), "{:?}", read.check);
        let mut objects = read.slides[0].objects.iter();
        let object = objects.find(|object| matches!(object.kind, ObjectKind::Image { .. })).unwrap().clone();
        (object.fill, object.gradient.map(|gradient| gradient.angle), object.shadow.map(|shadow| shadow.opacity))
    };
    let plain = "<a:blip r:embed=\"rId2\"/>";
    let yellow = "<a:solidFill><a:srgbClr val=\"FFFF00\"/></a:solidFill>";
    let on_yellow = Some(Rgba::rgb(255, 255, 0));
    assert_eq!(of(clear.clone(), plain, yellow), (on_yellow, None, None));
    assert_eq!(of(clear.clone(), plain, "<a:noFill/>"), (None, None, None));
    let stops =
        "<a:gs pos=\"0\"><a:srgbClr val=\"FFFF00\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"0000FF\"/></a:gs>";
    let running = format!("<a:gradFill><a:gsLst>{stops}</a:gsLst><a:lin ang=\"0\"/></a:gradFill>");
    let (from, runs, _) = of(clear.clone(), plain, &running);
    assert!(from.is_some() && runs == Some(0.0), "{runs:?}");
    // One that goes with its box, which is twice as wide as high, is turned as a shape's is.
    let scaled = running.replace("ang=\"0\"", "ang=\"2700000\" scaled=\"1\"");
    let turned = of(clear.clone(), plain, &scaled).1.unwrap();
    assert!((turned - 2_f32.atan2(1.0).to_degrees()).abs() < 0.1, "{turned}");
    // Its box is full then, and casts the shadow.
    let cast = "<a:effectLst><a:outerShdw dist=\"50000\"><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst>";
    assert_eq!(of(clear.clone(), plain, cast).2, None);
    assert!(of(clear.clone(), plain, &format!("{yellow}{cast}")).2.is_some());
    // Behind one without clear parts nothing is seen; a faint one would make its colour faint too.
    assert_eq!(of(picture_bytes(), plain, yellow).0, None);
    let faint = "<a:blip r:embed=\"rId2\"><a:alphaModFix amt=\"50000\"/></a:blip>";
    assert_eq!(of(clear, faint, yellow).0, None);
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
    // A shape with a name of its own, and its number beside that.
    let named = drawing("", IMAGE).replacen("id=\"_s7\"", "id=\"Object_x0020_2\" o:spid=\"_s7\"", 1);
    assert_eq!(of("_s7", &named), whole);
    assert_eq!(of("Object_x0020_2", &named), left_out);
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

#[test]
fn a_damaged_older_drawing_costs_its_picture_and_not_the_deck() {
    let old = object("spid=\"_s7\"", "");
    let mark = "a drawing that is kept as it is written";
    let long = drawing("", IMAGE).replace("</xml>", &format!("<!--{mark}--></xml>"));
    let parts = unzip_all(&deck(&old, "image1.png", &long));
    // (Not packed, so that a letter of it can be changed, which its checksum then tells.)
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in &parts {
        writer.start_file(name.as_str(), options).unwrap();
        writer.write_all(bytes).unwrap();
    }
    let mut whole = writer.finish().unwrap().into_inner();
    assert_eq!(came(&whole), (vec!["Budget".to_owned()], vec![]));
    let at = whole.windows(mark.len()).position(|at| at == mark.as_bytes()).unwrap();
    whole[at] ^= 1;
    assert_eq!(came(&whole), (vec![], vec![LEFT_OUT.to_owned()]));
}

#[test]
fn an_object_is_looked_for_in_every_older_drawing_of_its_slide() {
    let old = object("spid=\"_s7\"", "");
    let other = drawing("", IMAGE).replace("_s7", "_s8");
    let mut parts = unzip_all(&deck(&old, "image1.png", &other));
    let named = "ppt/drawings/vmlDrawing2.vml";
    parts.push((named.to_owned(), drawing("", IMAGE).into_bytes()));
    parts.push(rels(named, &[("rId1", "image", "../media/image1.png")]));
    let links = [
        ("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"),
        ("rId3", "vmlDrawing", "../drawings/vmlDrawing1.vml"),
        ("rId4", "vmlDrawing", "../drawings/vmlDrawing2.vml"),
    ];
    let (name, body) = rels("ppt/slides/slide1.xml", &links);
    parts.iter_mut().find(|(at, _)| *at == name).unwrap().1 = body;
    // (Which one a map gives first differs from run to run.)
    for _ in 0..20 {
        assert_eq!(came(&zipped(&parts)), (vec!["Budget".to_owned()], vec![]));
    }
}
