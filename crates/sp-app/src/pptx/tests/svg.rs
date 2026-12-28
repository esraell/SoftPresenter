//! Icons kept as SVG only ([`crate::pptx::svg`]), made up here.

use super::*;

/// A slide with a picture whose blip is this, and the files it may name: what is kept, with its ending, and
/// the marks.
fn came(blip: &str, files: Vec<(&str, Vec<u8>)>) -> (Vec<(Vec<u8>, String)>, Vec<String>) {
    let picture = format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"4\" name=\"Icon\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill>{blip}\
         <a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst=\"rect\"/></p:spPr></p:pic>",
        xfrm(0, 0, 1_000_000, 1_000_000)
    );
    let links = vec![("rId2", "image", "../media/a.svg"), ("rId3", "image", "../media/image1.png")];
    let parts = files.into_iter().map(|(name, file)| (format!("ppt/media/{name}"), file)).collect();
    let deck = frame(&[(String::new(), slide("", "", &picture), links)], parts);
    let kept = RefCell::new(Vec::new());
    let mut save = |bytes: &[u8], ending: &str, _: Option<[f32; 4]>| {
        kept.borrow_mut().push((bytes.to_vec(), ending.to_owned()));
        Ok((format!("{}.{ending}", kept.borrow().len()), 1))
    };
    let read = read(&deck, "D.pptx", 300, &mut save, &on).unwrap();
    let marks = read.check.into_iter().flat_map(|(_, why)| why).collect();
    (kept.into_inner(), marks)
}

const ALONE: &str = "<a:blip><a:extLst><a:ext><v:svgBlip xmlns:v=\"v\" r:embed=\"rId2\"/></a:ext></a:extLst></a:blip>";

fn svg(inside: &str) -> Vec<u8> {
    format!("<svg viewBox=\"0 0 96 96\" xmlns=\"http://www.w3.org/2000/svg\">{inside}</svg>").into_bytes()
}

/// The dots of an icon, asked for in its own numbers; `None` for one that isn't drawn.
fn drawn(file: Vec<u8>) -> Option<impl Fn(u32, u32) -> [u8; 4]> {
    let (kept, marks) = came(ALONE, vec![("a.svg", file)]);
    let Some((png, ending)) = kept.first() else {
        assert_eq!(marks, ["a picture couldn't be read"]);
        return None;
    };
    assert_eq!((&ending[..], marks), ("png", vec![]));
    let dots = image::load_from_memory(png).unwrap().to_rgba8();
    assert_eq!(dots.dimensions(), (1920, 1920));
    Some(move |x: u32, y: u32| dots.get_pixel(x * 20, y * 20).0)
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

#[test]
fn an_icon_that_is_only_an_svg_comes_in_drawn_in_the_colours_of_its_classes() {
    // As presentation programs write them: the class goes over the attribute beside it.
    let at = drawn(svg("<style>\n.Fill_v2 {\n fill:#FF0000; \n}\n.Line_v2 { stroke:#00F; }\n</style>\
         <path d=\"M10 10 50 10 50 50 10 50ZM20 20 40 20 40 40 20 40Z\" class=\"Fill_v2 Line_v2\" fill=\"#123456\" \
         fill-rule=\"evenodd\" stroke=\"#123456\" stroke-width=\"4\"/>"))
    .unwrap();
    assert_eq!([at(15, 15), at(10, 30), at(20, 30)], [RED, BLUE, BLUE]);
    assert_eq!([at(30, 30)[3], at(70, 70)[3]], [0, 0], "its hole, and beside it");
}

#[test]
fn a_png_beside_an_icon_is_taken_as_it_is() {
    let both = ALONE.replace("<a:blip>", "<a:blip r:embed=\"rId3\">");
    let files = vec![("a.svg", svg("<rect width=\"9\" height=\"9\"/>")), ("image1.png", picture_bytes())];
    assert_eq!(came(&both, files), (vec![(picture_bytes(), "png".to_owned())], vec![]));
}

#[test]
fn forms_groups_places_and_looks_are_drawn() {
    let at = drawn(svg("<title>Two</title><defs><linearGradient id=\"unused\"/></defs>\
         <g fill=\"red\" transform=\"translate(10, 10) scale(2)\">\
         <rect x=\"0\" y=\"0\" width=\"10\" height=\"10\" rx=\"5\"/>\
         <circle cx=\"30\" cy=\"5\" r=\"5\" style=\"fill: blue\"/></g>\
         <ellipse cx=\"20\" cy=\"60\" rx=\"10\" ry=\"5\" fill=\"rgb(255, 0, 0)\" opacity=\"0.5\"/>\
         <polygon points=\"40,50 60,50 60,70\" fill=\"#00f\"/>\
         <line x1=\"70\" y1=\"50\" x2=\"90\" y2=\"50\" stroke=\"red\" stroke-width=\"6\"/>\
         <path d=\"M70 80a10 10 0 0120 0z\" fill=\"red\"/>\
         <rect width=\"96\" height=\"96\" display=\"none\"/><rect width=\"96\" height=\"96\" fill=\"none\"/>"))
    .unwrap();
    assert_eq!((at(20, 20), at(11, 11)[3], at(70, 20)), (RED, 0, BLUE));
    let faint = at(20, 60);
    assert!(faint[0] > 250 && faint[3].abs_diff(128) <= 1, "{faint:?}");
    assert_eq!((at(55, 55), at(45, 65)[3]), (BLUE, 0));
    assert_eq!((at(80, 51), at(80, 55)[3]), (RED, 0));
    assert_eq!((at(80, 75), at(80, 85)[3]), (RED, 0), "half a circle, its two flags written together");
}

#[test]
fn a_form_that_says_nothing_is_black_and_the_frame_need_not_start_at_nought() {
    let only = |root: &str, inside: &str| {
        let file = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" {root}>{inside}</svg>").into_bytes();
        let (kept, _) = came(ALONE, vec![("a.svg", file)]);
        image::load_from_memory(&kept[0].0).unwrap().to_rgba8()
    };
    // Its left half, in a frame that starts at 100 and at -50.
    let half = "<rect x=\"100\" y=\"-50\" width=\"20\" height=\"20\"/>";
    let dots = only("viewBox=\"100 -50 40 20\"", half);
    assert_eq!(dots.dimensions(), (1920, 960));
    let at = |x, y| dots.get_pixel(x, y).0;
    assert_eq!((at(10, 10), at(950, 950), at(970, 480)[3]), ([0, 0, 0, 255], [0, 0, 0, 255], 0));
    // Of another shape than its picture: whole, in the middle; or drawn out over it.
    let dots = only("viewBox=\"100 -50 40 20\" width=\"20\" height=\"20\"", half);
    assert_eq!(dots.dimensions(), (1920, 1920));
    let at = |x, y| dots.get_pixel(x, y).0[3];
    assert_eq!([at(480, 470), at(480, 490), at(480, 1430), at(480, 1450), at(970, 960)], [0, 255, 255, 0, 0]);
    let dots = only("viewBox=\"100 -50 40 20\" width=\"20\" height=\"20\" preserveAspectRatio=\"none\"", half);
    let at = |x, y| dots.get_pixel(x, y).0[3];
    assert_eq!([at(480, 5), at(480, 1910), at(970, 960)], [255, 255, 0]);
}

#[test]
fn the_colour_named_current_is_the_one_where_it_is_used() {
    let at = drawn(svg("<g fill=\"currentColor\" color=\"lime\"><rect width=\"20\" height=\"20\" color=\"red\"/>\
         <rect x=\"30\" width=\"20\" height=\"20\" style=\"color: blue\"/><rect x=\"60\" width=\"20\" height=\"20\"/></g>"))
    .unwrap();
    assert_eq!((at(10, 10), at(40, 10), at(70, 10)), (RED, BLUE, [0, 255, 0, 255]));
}

#[test]
fn an_icon_has_an_end_to_its_lines_and_a_deck_to_the_icons_it_keeps() {
    let lines = |many: usize| svg(&format!("<path d=\"M0 0{}\"/>", "L96 96 0 96".repeat(many / 2)));
    assert!(drawn(lines(4_000)).is_some());
    assert!(drawn(lines(5_000)).is_none(), "with where it starts, one more than there may be");
    let two = lines(3_000);
    let two = String::from_utf8(two).unwrap().replace("<path", "<path d=\"M0 0\"/><path").replacen(
        "d=\"M0 0\"",
        &format!("d=\"M0 0{}\"", "L96 96 0 96".repeat(1_500)),
        1,
    );
    assert!(drawn(two.into_bytes()).is_none(), "its forms together");

    let mut kept = crate::pptx::drawn::Pictures::default();
    let large = || Some((Rc::new(vec![0; 40 * 1024 * 1024]), "png"));
    kept.keep("not drawn", None);
    kept.keep("a", large());
    assert!(kept.of("a").flatten().is_some());
    kept.keep("b", large());
    assert!(kept.of("a").is_none() && kept.of("b").flatten().is_some() && kept.of("not drawn").is_some());
}

#[test]
fn an_icon_in_other_colours_is_drawn_and_then_coloured() {
    let grey = ALONE.replace("<a:blip>", "<a:blip><a:grayscl/>");
    let (kept, marks) = came(&grey, vec![("a.svg", svg("<rect width=\"48\" height=\"96\" fill=\"red\"/>"))]);
    assert_eq!(marks, Vec::<String>::new());
    let dots = image::load_from_memory(&kept[0].0).unwrap().to_rgba8();
    let [red, green, blue, solid] = dots.get_pixel(480, 960).0;
    assert!(red == green && green == blue && red < 200 && solid == 255, "{red} {green} {blue} {solid}");
    assert_eq!(dots.get_pixel(1440, 960).0[3], 0);
}

#[test]
fn an_icon_with_anything_else_keeps_its_mark() {
    let square = "<rect width=\"9\" height=\"9\"/>";
    assert!(drawn(svg(square)).is_some());
    for more in [
        "<text>Words</text>",
        "<image href=\"http://example.com/a.png\"/>",
        "<use href=\"#a\"/>",
        "<script>1</script>",
        "<rect width=\"9\" height=\"9\" fill=\"url(#a)\"/>",
        "<g clip-path=\"url(#a)\"/>",
        "<g mask=\"url(#a)\"/>",
        "<g style=\"filter: blur(2px)\"/>",
        "<g opacity=\"0.5\"/>",
        "<rect width=\"9\" height=\"9\" stroke=\"red\" stroke-dasharray=\"2\"/>",
        "<rect width=\"50%\" height=\"9\"/>",
        "<path d=\"M0 0 L\"/>",
        "<path d=\"M0 0A1e30 1e30 0 0 1 9 9\"/>",
        "<path d=\"M0 0A99999999 9 0 0 1 9 9\"/>",
        "<style>rect { fill: red }</style>",
        "<style media=\"print\">.a { fill: red }</style>",
        "<style>@media print { .a { fill: red } }</style>",
        "<style>.a { fill: red !important }</style>",
        "<g transform=\"scale(1000000)\"><rect width=\"9\" height=\"9\"/></g>",
        "<g transform=\"rotate(1\"/>",
        "<blink/>",
    ] {
        assert!(drawn(svg(&format!("{square}{more}"))).is_none(), "{more}");
    }
    let named = b"<!DOCTYPE svg [<!ENTITY a \"b\">]><svg viewBox=\"0 0 9 9\" xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"9\" height=\"9\"/></svg>";
    let other = b"<svg viewBox=\"0 0 9 9\"><rect width=\"9\" height=\"9\"/></svg>";
    let flat = String::from_utf8(svg(square)).unwrap().replace("0 0 96 96", "0 0 96 0").into_bytes();
    let deep = svg(&("<g>".repeat(5_000) + square + &"</g>".repeat(5_000)));
    let many = svg(&square.repeat(1_001));
    let large = svg(&format!("{square}<!--{}-->", " ".repeat(1024 * 1024)));
    let unseen = svg("<rect width=\"9\" height=\"9\" fill=\"none\"/><g display=\"none\"><path d=\"M0 0H9V9z\"/></g>");
    for file in [svg(""), unseen, Vec::new(), named.to_vec(), other.to_vec(), flat, deep, many, large] {
        assert!(drawn(file).is_none());
    }
}
