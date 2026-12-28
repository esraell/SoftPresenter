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
    assert_eq!(words.len(), 3, "the background and two boxes");
    assert_eq!((words[0].fill, text_of(&words[2]).0), (drawn[0].fill, "Second"));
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
    assert_eq!((fading[0].fill, fading[0].gradient.as_ref().map(|g| g.to)), (drawn[0].fill, Some(Rgba::WHITE)));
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

/// A diagram's data with these main points, each with those under it, and `more` in its lists.
fn data_of(points: &[(&str, &[&str])], more_points: &str, more_links: &str) -> (String, Vec<u8>) {
    let point = |id: &str, words: &str| {
        format!("<dgm:pt modelId=\"{id}\"><dgm:t><a:bodyPr/><a:p><a:r><a:t>{words}</a:t></a:r></a:p></dgm:t></dgm:pt>")
    };
    let link =
        |from: &str, to: &str, nth: usize| format!("<dgm:cxn srcId=\"{from}\" destId=\"{to}\" srcOrd=\"{nth}\"/>");
    let (mut list, mut links) = (String::new(), String::new());
    for (nth, (main, under)) in points.iter().enumerate() {
        let id = format!("m{nth}");
        list += &point(&id, main);
        links += &link("0", &id, nth);
        for (at, words) in under.iter().enumerate() {
            let its = format!("{id}-{at}");
            list += &point(&its, words);
            links += &link(&id, &its, at);
        }
    }
    let data = format!(
        "<dgm:dataModel {NS} xmlns:dgm=\"d\"><dgm:ptLst><dgm:pt modelId=\"0\" type=\"doc\"/>{list}{more_points}</dgm:ptLst>\
         <dgm:cxnLst>{links}{more_links}</dgm:cxnLst></dgm:dataModel>"
    );
    part("ppt/diagrams/data1.xml", &data)
}

/// The shape the diagram has for a point, and the link between them.
fn shape_for(point: &str, more: &str, look: &str) -> (String, String) {
    (
        format!("<dgm:pt modelId=\"s{point}\" type=\"pres\"><dgm:prSet {more}/><dgm:spPr>{look}</dgm:spPr></dgm:pt>"),
        format!("<dgm:cxn type=\"presOf\" srcId=\"{point}\" destId=\"s{point}\"/>"),
    )
}

/// The sizes of the letters in points, the box's own and those of its spans.
fn sizes(object: &Object) -> Vec<i32> {
    let ObjectKind::Text { style, spans, .. } = &object.kind else { panic!("{object:?}") };
    let point = 1920.0 / 720.0;
    let all = style.size.into_iter().chain(spans.iter().filter_map(|span| span.style.size));
    all.map(|size| (size / point).round() as i32).collect()
}

#[test]
fn a_diagram_without_a_drawing_has_its_points_in_boxes_that_can_be_read() {
    let points: [(&str, &[&str]); 5] = [("A", &[]), ("B", &[]), ("C", &[]), ("D", &[]), ("E", &[])];
    let (boxes, marked) = objects_of(vec![data_of(&points, "", "")]);
    assert_eq!(marked, ["a diagram came in as its words only"]);
    assert_eq!(boxes.iter().map(|o| text_of(o).0).collect::<Vec<_>>(), points.map(|(words, _)| words));
    let unit = 1920.0 / 9_144_000.0;
    let (left, top) = (1_000_000.0 * unit, 500_000.0 * unit);
    let (right, bottom) = (left + 4_000_000.0 * unit, top + 2_000_000.0 * unit);
    let frames: Vec<SlideRect> = boxes.iter().map(|o| o.frame.unwrap()).collect();
    for (nth, f) in frames.iter().enumerate() {
        assert!(f.x >= left - 0.1 && f.x + f.w <= right + 0.1 && f.y >= top - 0.1 && f.y + f.h <= bottom + 0.1);
        assert!((f.w - frames[0].w).abs() < 0.1 && (f.h - frames[0].h).abs() < 0.1, "all as large");
        for other in &frames[..nth] {
            let apart = f.x >= other.x + other.w || other.x >= f.x + f.w || f.y >= other.y + other.h;
            assert!(apart, "none over another: {frames:?}");
        }
    }
    // Three beside each other and two in the middle under them, which leaves the largest boxes.
    assert!((frames[0].y - frames[2].y).abs() < 0.1 && frames[3].y > frames[0].y + frames[0].h);
    let middle = (frames[3].x + frames[4].x + frames[4].w) / 2.0;
    assert!((middle - (left + right) / 2.0).abs() < 0.1, "{frames:?}");
    for one in &boxes {
        assert_eq!(sizes(one), sizes(&boxes[0]), "one size for all");
        let letters = text_of(one).1.fill.unwrap();
        assert!(super::colours::contrast(letters, one.fill.unwrap()) >= 3.0, "{one:?}");
    }
    assert!(sizes(&boxes[0])[0] >= 12, "{:?}", sizes(&boxes[0]));
    // One that is read from right to left has the first on the right.
    let backwards = "<dgm:pt modelId=\"p\" type=\"pres\"><dgm:prSet><dgm:presLayoutVars><dgm:dir val=\"rev\"/></dgm:presLayoutVars></dgm:prSet></dgm:pt>";
    let (turned, _) = objects_of(vec![data_of(&points, backwards, "")]);
    assert_eq!(turned[0].frame, boxes[2].frame);
    assert_eq!((turned[2].frame, text_of(&turned[2]).0), (boxes[0].frame, "C"));
}

#[test]
fn what_is_under_a_point_is_in_its_box_and_no_word_is_lost() {
    let long = "so we have the word confirmed";
    let points: [(&str, &[&str]); 3] = [("Word", &["Read it", long]), ("Prayer", &[]), ("", &["Without a head"])];
    let (boxes, marked) = objects_of(vec![data_of(&points, "", "")]);
    assert_eq!(marked, ["a diagram came in as its words only"], "nothing is missing");
    let words: Vec<&str> = boxes.iter().map(|o| text_of(o).0).collect();
    assert_eq!(words, [&format!("Word\nRead it\n{long}"), "Prayer", "Without a head"]);
    let ObjectKind::Text { text, style, paragraphs, .. } = &boxes[0].kind else { panic!() };
    let marks = sp_model::paragraphs::marks(paragraphs, text, style.list.unwrap());
    assert_eq!(marks, [None, Some("\u{2022}".to_owned()), Some("\u{2022}".to_owned())], "a dot for what is under it");
    // Its rows are in line after the dot, at any size of the letters.
    assert!(paragraphs.iter().all(|own| own.hang.is_none() && own.indent.is_none()), "{paragraphs:?}");
    let weights = |o: &Object| match &o.kind {
        ObjectKind::Text { style, spans, .. } => {
            (style.weight, spans.iter().map(|s| s.style.weight).collect::<Vec<_>>())
        }
        _ => panic!(),
    };
    assert_eq!(weights(&boxes[0]), (Some(400), vec![Some(700)]));
    assert_eq!(weights(&boxes[1]), (Some(700), vec![]), "a point alone looks as the others' heads");
    let (under, main) = (sizes(&boxes[0])[0], sizes(&boxes[0])[1]);
    assert_eq!(sizes(&boxes[1]), [main]);
    assert!(under <= main && main >= 12, "{under} {main}");
}

#[test]
fn a_box_has_the_colour_of_the_diagrams_shape_and_letters_that_show_on_it() {
    let points: [(&str, &[&str]); 5] = [("A", &[]), ("B", &[]), ("C", &[]), ("D", &[]), ("E", &[])];
    let own = "<a:solidFill><a:srgbClr val=\"FFE000\"/></a:solidFill>";
    let shapes = [
        shape_for("m0", "presStyleLbl=\"some\" presStyleIdx=\"0\" presStyleCnt=\"3\"", ""),
        shape_for("m1", "presStyleLbl=\"some\" presStyleIdx=\"1\" presStyleCnt=\"3\"", ""),
        shape_for("m2", "presStyleLbl=\"some\" presStyleIdx=\"2\" presStyleCnt=\"3\"", own),
        shape_for("m3", "presStyleLbl=\"clear\"", ""),
        shape_for("m4", "presStyleLbl=\"white\"", ""),
    ];
    let (more, links): (String, String) = shapes.into_iter().unzip();
    let part_of = |name: &str, fills: &str, line: &str| {
        format!(
            "<dgm:styleLbl name=\"{name}\"><dgm:fillClrLst meth=\"repeat\">{fills}</dgm:fillClrLst>\
             <dgm:linClrLst meth=\"repeat\"><a:srgbClr val=\"{line}\"/></dgm:linClrLst></dgm:styleLbl>"
        )
    };
    let body = [
        part_of("some", "<a:srgbClr val=\"203040\"/><a:srgbClr val=\"C0FFC0\"/>", "FFFFFF"),
        part_of("clear", "<a:srgbClr val=\"FFFFFF\"><a:alpha val=\"0\"/></a:srgbClr>", "FFFFFF"),
        part_of("white", "<a:srgbClr val=\"FFFFFF\"/>", "FFFFFF"),
        part_of("node1", "<a:srgbClr val=\"800000\"/>", "00FF00"),
    ];
    let colours = part(
        "ppt/diagrams/colors1.xml",
        &format!("<dgm:colorsDef {NS} xmlns:dgm=\"d\">{}</dgm:colorsDef>", body.concat()),
    );
    let (boxes, _) = objects_of(vec![data_of(&points, &more, &links), colours]);
    let looks: Vec<_> =
        boxes.iter().map(|o| (o.fill.unwrap(), o.stroke.unwrap().color, text_of(o).1.fill.unwrap())).collect();
    let (white, black) = (Rgba::WHITE, Rgba::BLACK);
    assert_eq!(looks[0], (Rgba::rgb(0x20, 0x30, 0x40), white, white));
    assert_eq!(looks[1], (Rgba::rgb(0xC0, 0xFF, 0xC0), black, black), "hardly seen on white: a line");
    assert_eq!(looks[2], (Rgba::rgb(0xFF, 0xE0, 0), white, black), "its own");
    assert_eq!(looks[3], (Rgba::rgb(0x80, 0, 0), Rgba::rgb(0, 0xFF, 0), white), "one that shows nothing: the usual");
    assert_eq!(looks[4], (white, black, black), "white on white has a line");
}

#[test]
fn a_diagram_of_very_many_points_comes_in_one_box() {
    let many: Vec<String> = (0..500).map(|n| format!("Point {n}")).collect();
    let points: Vec<(&str, &[&str])> = many.iter().map(|words| (words.as_str(), &[][..])).collect();
    let (boxes, marked) = objects_of(vec![data_of(&points, "", "")]);
    assert_eq!((boxes.len(), text_of(&boxes[0]).0), (1, many.join("\n").as_str()));
    assert_eq!(marked, ["a diagram came in as its words only"]);
}

#[test]
fn colours_are_spread_over_the_shapes_as_their_list_says() {
    let of = |meth: &str, count: usize| -> Vec<String> {
        let list = format!(
            "<c {NS}><styleLbl name=\"a\"><fillClrLst {meth}><a:srgbClr val=\"FF0000\"/><a:srgbClr val=\"00FF00\"/></fillClrLst></styleLbl></c>"
        );
        let (theme, map) = (Theme::default(), HashMap::new());
        let given = Colours { theme: &theme, map: &map, placeholder: None };
        let parts = super::colours::PartColours::read(Some(&parse(&list).unwrap()), &given);
        assert_eq!((parts.fill("b", 0, 1), parts.line("a", 0, 1)), (None, None));
        (0..count)
            .map(|nth| parts.fill("a", nth, count).unwrap())
            .map(|c| format!("{:02X}{:02X}{:02X}", c.r, c.g, c.b))
            .collect()
    };
    assert_eq!(of("", 3), ["FF0000", "FFFF00", "00FF00"]);
    assert_eq!(of("meth=\"span\"", 1), ["FF0000"]);
    assert_eq!(of("meth=\"cycle\"", 4), ["FF0000", "FFFF00", "00FF00", "FFFF00"]);
    assert_eq!(of("meth=\"repeat\"", 3), ["FF0000", "00FF00", "FF0000"]);
}

#[test]
fn what_is_deeper_under_a_point_is_set_in_further() {
    let deeper = [("m0", "a", "One"), ("a", "b", "Two"), ("b", "c", "Three")];
    let points: String = deeper
        .iter()
        .map(|(_, id, words)| {
            format!("<dgm:pt modelId=\"{id}\"><dgm:t><a:p><a:r><a:t>{words}</a:t></a:r></a:p></dgm:t></dgm:pt>")
        })
        .collect();
    let links: String = deeper
        .iter()
        .map(|(from, to, _)| format!("<dgm:cxn srcId=\"{from}\" destId=\"{to}\" srcOrd=\"0\"/>"))
        .collect();
    // With a main point over them, and without.
    for (head, skip) in [("Word", 1), ("", 0)] {
        let (boxes, _) = objects_of(vec![data_of(&[(head, &[])], &points, &links)]);
        let ObjectKind::Text { text, style, paragraphs, .. } = &boxes[0].kind else { panic!() };
        assert_eq!(text.lines().skip(skip).collect::<Vec<_>>(), ["One", "Two", "Three"]);
        let further: Vec<f32> = paragraphs.iter().skip(skip).map(|own| own.indent.unwrap_or(0.0)).collect();
        let letters = style.size.unwrap();
        assert_eq!(further, [0.0, letters, 2.0 * letters], "{head:?}");
    }
}
