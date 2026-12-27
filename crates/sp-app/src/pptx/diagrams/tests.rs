use super::super::tests::*;
use super::*;

/// The first diagram's data, with one more point for each of these: a shape's id and its part in the
/// diagram.
fn data_with(shapes: &[(&str, &str)]) -> (String, Vec<u8>) {
    let points: String = shapes
        .iter()
        .map(|(id, part)| {
            format!("<dgm:pt modelId=\"{id}\" type=\"pres\"><dgm:prSet presStyleLbl=\"{part}\"/></dgm:pt>")
        })
        .collect();
    let (name, data) = diagram_data(1, "rIdS1");
    let data = String::from_utf8(data).unwrap().replace("</dgm:ptLst>", &format!("{points}</dgm:ptLst>"));
    (name, data.into_bytes())
}

/// A shape of the drawing filled with the theme's light colour, with this id.
fn light(id: &str, words: &str) -> String {
    let filled = "<a:prstGeom prst=\"rect\"/><a:solidFill><a:schemeClr val=\"lt1\"/></a:solidFill>";
    drawn(&xfrm(0, 0, 2000000, 800000), filled, words, "").replace("<dsp:sp>", &format!("<dsp:sp modelId=\"{id}\">"))
}

/// The diagram's colours: the text colours of each of its parts.
fn colours(parts: &[(&str, &str)]) -> (String, Vec<u8>) {
    let parts: String = parts
        .iter()
        .map(|(name, list)| {
            format!(
                "<dgm:styleLbl name=\"{name}\"><dgm:fillClrLst><a:schemeClr val=\"lt1\"/></dgm:fillClrLst>\
                 <dgm:txFillClrLst meth=\"repeat\">{list}</dgm:txFillClrLst></dgm:styleLbl>"
            )
        })
        .collect();
    let body = format!("<dgm:colorsDef {NS} xmlns:dgm=\"d\">{parts}</dgm:colorsDef>");
    part("ppt/diagrams/colors1.xml", &body)
}

/// The words on the only slide of a deck, each with its colour.
fn coloured(deck: &[u8]) -> Vec<(String, Rgba)> {
    let read = read(deck, "Plan.pptx", 300, &mut numbered_saver(), &on).unwrap();
    let texts = read.slides[0].objects.iter().filter(|o| matches!(o.kind, ObjectKind::Text { .. }));
    texts.map(|o| (text_of(o).0.to_owned(), text_of(o).1.fill.unwrap())).collect()
}

const DARK: &str = "<a:schemeClr val=\"dk1\"/>";

#[test]
fn a_diagrams_words_have_the_colour_its_colours_give_them() {
    let shapes = [("{A}", "node1"), ("{B}", "node2"), ("{C}", "nowhere"), ("{E}", "node1")];
    let own = light("{E}", "Own")
        .replace("<a:rPr sz=\"3100\"/>", "<a:rPr><a:solidFill><a:srgbClr val=\"00FF00\"/></a:solidFill></a:rPr>");
    let drawing = [("{A}", "Dark"), ("{B}", "Empty"), ("{C}", "No such part"), ("{D}", "No such point")]
        .map(|(id, words)| light(id, words))
        .concat()
        + &own;
    let of = |more: Vec<(String, Vec<u8>)>| {
        let parts = vec![data_with(&shapes), self::drawing(1, &drawing)];
        coloured(&diagram_deck(1, [parts, more].concat())).into_iter().map(|(_, colour)| colour).collect::<Vec<_>>()
    };
    let (dark, light, green) = (Rgba::BLACK, Rgba::WHITE, Rgba::rgb(0, 0xFF, 0));
    let given = colours(&[("node0", "<a:srgbClr val=\"FF0000\"/>"), ("node1", DARK), ("node2", "")]);
    assert_eq!(of(vec![given]), [dark, light, light, light, green]);
    // Without the colours, or with colours that can't be read, the drawing's own stand.
    assert_eq!(of(vec![]), [light, light, light, light, green]);
    let unread = part("ppt/diagrams/colors1.xml", "<!DOCTYPE x []><x/>");
    assert_eq!(of(vec![unread]), [light, light, light, light, green]);
}

/// A colour in the list is read as any other: with its changes, and by the slide's own names for the
/// theme's colours, which a dark slide turns round.
#[test]
fn a_diagrams_colour_has_its_changes_and_the_slides_names() {
    let parts = [
        ("node1", "<a:srgbClr val=\"808080\"><a:lumMod val=\"50000\"/></a:srgbClr>"),
        ("node2", "<a:srgbClr val=\"102030\"><a:alpha val=\"40000\"/></a:srgbClr>"),
        ("node3", "<a:schemeClr val=\"dk1\"><a:tint val=\"0\"/></a:schemeClr>"),
        ("node4", "<a:schemeClr val=\"bg1\"/>"),
        ("node5", DARK),
    ];
    let shapes = parts.map(|(name, _)| (name, name));
    let drawing = parts.map(|(name, _)| light(name, name)).concat();
    let deck = diagram_deck(1, vec![data_with(&shapes), self::drawing(1, &drawing), colours(&parts)]);
    let found = |deck: &[u8]| coloured(deck).into_iter().map(|(_, colour)| colour).collect::<Vec<_>>();
    let changed = [Rgba::rgb(0x40, 0x40, 0x40), Rgba { r: 0x10, g: 0x20, b: 0x30, a: 102 }, Rgba::WHITE];
    assert_eq!(found(&deck), [&changed[..], &[Rgba::WHITE, Rgba::BLACK]].concat());
    let master = "ppt/slideMasters/slideMaster1.xml";
    let as_it_is = unzip_all(&deck).into_iter().find(|(name, _)| name == master).unwrap().1;
    let as_it_is = String::from_utf8(as_it_is).unwrap();
    let turned = as_it_is.replace("bg1=\"lt1\" tx1=\"dk1\"", "bg1=\"dk1\" tx1=\"lt1\"");
    assert_ne!(turned, as_it_is);
    // (`dk1` is the theme's own dark colour whichever way they are turned.)
    assert_eq!(found(&with_part(&deck, master, &turned)), [&changed[..], &[Rgba::BLACK, Rgba::BLACK]].concat());
}

/// The first diagram's data with this background.
fn data_on(background: &str) -> (String, Vec<u8>) {
    let (name, data) = diagram_data(1, "rIdS1");
    let data = String::from_utf8(data).unwrap();
    (name, data.replace("<dgm:cxnLst>", &format!("<dgm:bg>{background}</dgm:bg><dgm:whole/><dgm:cxnLst>")).into_bytes())
}

/// All the words of [`diagram_data`].
const ALL: &str = "First &amp; last Under it Second";

/// The objects of the only slide, less the slide's own background, and what is marked on it.
fn objects_of(parts: Vec<(String, Vec<u8>)>) -> (Vec<Object>, Vec<String>) {
    let read = read(&diagram_deck(1, parts), "Plan.pptx", 300, &mut numbered_saver(), &on).unwrap();
    let marked = read.check.into_iter().flat_map(|(_, why)| why).collect();
    (read.slides[0].objects[1..].to_vec(), marked)
}

#[test]
fn a_diagrams_background_is_behind_it_over_its_whole_box() {
    let green = "<a:solidFill><a:srgbClr val=\"339933\"/></a:solidFill>";
    // (The shape takes a part of the box only.)
    let shape = || self::drawing(1, &light("{A}", ALL));
    let unit = 1920.0 / 9_144_000.0;
    let whole =
        |o: &Object| o.frame.map(|f| [f.x, f.y, f.w, f.h].map(|v| (f64::from(v) / unit).round() as i64)).unwrap();
    let (drawn, marked) = objects_of(vec![data_on(green), shape()]);
    assert_eq!((drawn.len(), &marked[..]), (3, &[][..]), "the background, a shape and its words: {drawn:?}");
    assert_eq!(whole(&drawn[0]), [1000000, 500000, 4000000, 2000000]);
    assert_eq!((drawn[0].fill, drawn[0].name.as_str()), (Some(Rgba::rgb(0x33, 0x99, 0x33)), "Plan 1"));
    assert!(matches!(drawn[0].kind, ObjectKind::Shape { shape: Shape::Rectangle, .. }));
    // Behind the words too, when there is no drawing.
    let (words, _) = objects_of(vec![data_on(green)]);
    assert_eq!(words.len(), 2);
    assert_eq!((words[0].fill, text_of(&words[1]).0), (drawn[0].fill, "First & last\nUnder it\nSecond"));
    // One without a fill has none, whatever else it says.
    for none in ["", "<a:noFill/>", "<a:effectLst><a:glow rad=\"9\"><a:srgbClr val=\"339933\"/></a:glow></a:effectLst>"]
    {
        assert_eq!(objects_of(vec![data_on(none), shape()]).0.len(), 2, "{none}");
    }
    let (fading, _) = objects_of(vec![
        data_on(
            "<a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"339933\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"FFFFFF\"/></a:gs></a:gsLst></a:gradFill>",
        ),
        shape(),
    ]);
    assert_eq!((fading[0].fill, fading[0].gradient.map(|g| g.to)), (drawn[0].fill, Some(Rgba::WHITE)));
}

#[test]
fn a_picture_behind_a_diagram_comes_from_its_datas_own_links() {
    let filled = "<a:blipFill><a:blip r:embed=\"rIdB\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>";
    let shape = || self::drawing(1, &light("{A}", ALL));
    let with = vec![
        data_on(filled),
        shape(),
        rels("ppt/diagrams/data1.xml", &[("rIdB", "image", "../media/behind.png")]),
        ("ppt/media/behind.png".to_owned(), picture_bytes()),
    ];
    let (objects, marked) = objects_of(with);
    assert!(matches!(objects[0].kind, ObjectKind::Image { .. }) && marked.is_empty(), "{objects:?} {marked:?}");
    let (objects, marked) = objects_of(vec![data_on(filled), shape()]);
    assert_eq!((objects.len(), &marked[..]), (2, &["a background picture couldn't be read".to_owned()][..]));
}

/// Nothing of the diagram but its background came: the diagram is still named as missing, and the
/// background doesn't stand there by itself.
#[test]
fn a_background_does_not_stand_for_a_diagram_that_is_missing() {
    let data = format!(
        "<dgm:dataModel {NS} xmlns:dgm=\"d\"><dgm:ptLst/><dgm:bg><a:solidFill><a:srgbClr val=\"339933\"/></a:solidFill></dgm:bg></dgm:dataModel>"
    );
    let (objects, marked) = objects_of(vec![part("ppt/diagrams/data1.xml", &data)]);
    assert_eq!((objects.len(), &marked[..]), (0, &["a diagram couldn't come in".to_owned()][..]));
}
