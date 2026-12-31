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
    assert_eq!(marked, ["a diagram's points came in as boxes, not in its own form"]);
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
    assert_eq!(marked, ["a diagram's points came in as boxes, not in its own form"], "nothing is missing");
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
    assert_eq!(marked, ["a diagram's points came in as boxes, not in its own form"]);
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

/// A drawing without words is taken off the slide again. What was noted of its shapes, by their place
/// among the slide's objects, isn't said of the boxes that then stand there.
#[test]
fn what_is_noted_of_a_drawing_goes_with_it() {
    let shape = drawn(&xfrm(0, 0, 2000000, 800000), "<a:prstGeom prst=\"rect\"/>", "", "");
    let as_behind = shape.replace("<dsp:sp>", "<dsp:sp useBgFill=\"1\">");
    let deck = |shape: &str| {
        let deck = diagram_deck(1, vec![diagram_data(1, "rIdS1"), self::drawing(1, shape)]);
        let name = "ppt/slides/slide1.xml";
        let slide = unzip_all(&deck).into_iter().find(|(at, _)| at == name).unwrap().1;
        let fading = "<p:bg><p:bgPr><a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"FF0000\"/></a:gs>\
                      <a:gs pos=\"100000\"><a:srgbClr val=\"0000FF\"/></a:gs></a:gsLst><a:lin ang=\"0\"/></a:gradFill>\
                      <a:effectLst/></p:bgPr></p:bg><p:spTree>";
        with_part(&deck, name, &String::from_utf8(slide).unwrap().replacen("<p:spTree>", fading, 1))
    };
    let fills = |shape: &str| {
        let read = read(&deck(shape), "Plan.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let texts = read.slides[0].objects.iter().filter(|o| matches!(o.kind, ObjectKind::Text { .. }));
        texts.map(|o| (o.fill, o.gradient.clone())).collect::<Vec<_>>()
    };
    let boxes = fills(&as_behind);
    assert!(boxes.len() == 2 && boxes.iter().all(|(fill, fading)| fill.is_some() && fading.is_none()), "{boxes:?}");
    assert_eq!(boxes, fills(&shape));
}

/// The boxes of a diagram in a turned group stand where the group's turn puts them, turned with it.
#[test]
fn a_diagram_in_a_turned_group_turns_with_it() {
    let name = "ppt/slides/slide1.xml";
    let deck = diagram_deck(1, vec![diagram_data(1, "none")]);
    let slide = String::from_utf8(unzip_all(&deck).into_iter().find(|(at, _)| at == name).unwrap().1).unwrap();
    let texts = |slide: &str| {
        let read = read(&with_part(&deck, name, slide), "Plan.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let texts = read.slides[0].objects.iter().filter(|o| matches!(o.kind, ObjectKind::Text { .. }));
        texts.map(|o| (o.frame.unwrap(), o.rotation)).collect::<Vec<_>>()
    };
    let grouped = |turn: &str| {
        let at = "<a:off x=\"1000000\" y=\"500000\"/><a:ext cx=\"4000000\" cy=\"2000000\"/>\
                  <a:chOff x=\"1000000\" y=\"500000\"/><a:chExt cx=\"4000000\" cy=\"2000000\"/>";
        let group =
            format!("<p:grpSp><p:nvGrpSpPr/><p:grpSpPr><a:xfrm {turn}>{at}</a:xfrm></p:grpSpPr><p:graphicFrame>");
        let slide = slide.replacen("<p:graphicFrame>", &group, 1);
        texts(&slide.replacen("</p:graphicFrame>", "</p:graphicFrame></p:grpSp>", 1))
    };
    let upright = texts(&slide);
    assert_eq!((upright.len(), &upright), (2, &grouped("")));
    let turned = grouped("rot=\"5400000\"");
    // The middle of the group, which a quarter turn goes round.
    let unit = 1920.0 / 9_144_000.0;
    let (x, y) = (3_000_000.0 * unit, 1_500_000.0 * unit);
    let middle = |f: SlideRect| (f.x + f.w / 2.0, f.y + f.h / 2.0);
    for ((from, _), (to, turn)) in upright.iter().zip(&turned) {
        let (from_x, from_y) = middle(*from);
        let (to_x, to_y) = middle(*to);
        assert!((to_x - (x - (from_y - y))).abs() < 0.5 && (to_y - (y + (from_x - x))).abs() < 0.5, "{turned:?}");
        assert_eq!((to.w, to.h, *turn), (from.w, from.h, 90.0));
    }
}

#[test]
fn letters_somebody_gave_a_size_keep_it() {
    let points: [(&str, &[&str]); 2] = [("Large", &[]), ("Small", &["Under it"])];
    let (name, data) = data_of(&points, "", "");
    let given = |words: &str, size: &str| format!("<a:rPr sz=\"{size}\"/><a:t>{words}</a:t>");
    let data = String::from_utf8(data).unwrap().replace("<a:t>Small</a:t>", &given("Small", "1400"));
    let data = data.replace("<dgm:pt modelId=\"m1\">", "<dgm:pt modelId=\"m1\"><dgm:prSet custT=\"1\"/>");
    let (boxes, _) = objects_of(vec![(name.clone(), data.clone().into_bytes())]);
    assert!(sizes(&boxes[0])[0] > 20, "the other has the room there is: {:?}", sizes(&boxes[0]));
    assert!(sizes(&boxes[1]).contains(&14), "{:?}", sizes(&boxes[1]));
    // A size nobody gave is only what the letters last came out as.
    let (boxes, _) = objects_of(vec![(name.clone(), data.replace(" custT=\"1\"", "").into_bytes())]);
    assert!(!sizes(&boxes[1]).contains(&14), "{:?}", sizes(&boxes[1]));
    // One far too large for its box is as large as the others.
    let huge = data.replace("sz=\"1400\"", "sz=\"30000\"");
    let (boxes, _) = objects_of(vec![(name, huge.into_bytes())]);
    assert!(sizes(&boxes[1]).contains(&sizes(&boxes[0])[0]), "{:?}", sizes(&boxes[1]));
}

/// A diagram with these main points, a shape for each named "box" and one named "gap" between them, in
/// one named "all", as the points of a diagram's data are; and its layout part.
fn laid_out(words: &[&str], layout: &str) -> Vec<u8> {
    let (mut points, mut links) = (String::new(), String::new());
    let mut nth = 0;
    let mut inside = |name: &str, of: &str| {
        nth += 1;
        points += &format!(
            "<dgm:pt modelId=\"p{nth}\" type=\"pres\"><dgm:prSet presAssocID=\"{of}\" presName=\"{name}\" presStyleLbl=\"node1\"/><dgm:spPr/></dgm:pt>"
        );
        links += &format!("<dgm:cxn type=\"presParOf\" srcId=\"all\" destId=\"p{nth}\" srcOrd=\"{nth}\"/>");
        if name == "box" {
            links += &format!("<dgm:cxn type=\"presOf\" srcId=\"{of}\" destId=\"p{nth}\"/>");
        }
    };
    for at in 0..words.len() {
        if at > 0 {
            inside("gap", &format!("m{}", at - 1));
        }
        inside("box", &format!("m{at}"));
    }
    points += "<dgm:pt modelId=\"all\" type=\"pres\"><dgm:prSet presAssocID=\"0\" presName=\"all\"/></dgm:pt>";
    let main: Vec<(&str, &[&str])> = words.iter().map(|words| (*words, &[][..])).collect();
    with_layout(data_of(&main, &points, &links), layout)
}

/// A deck with a diagram of this data and this layout.
fn with_layout(data: (String, Vec<u8>), layout: &str) -> Vec<u8> {
    let layout = format!("<dgm:layoutDef {NS} xmlns:dgm=\"d\" uniqueId=\"urn:x/layout/test\">{layout}</dgm:layoutDef>");
    let deck = diagram_deck(1, vec![data, part("ppt/diagrams/layout1.xml", &layout)]);
    let text =
        |name: &str| String::from_utf8(unzip_all(&deck).into_iter().find(|(at, _)| at == name).unwrap().1).unwrap();
    let (slide, links) = ("ppt/slides/slide1.xml", "ppt/slides/_rels/slide1.xml.rels");
    let named = text(slide).replace("r:cs=\"rIdC1\"", "r:cs=\"rIdC1\" r:lo=\"rIdL1\"");
    let link = format!(
        "<Relationship Id=\"rIdL1\" Type=\"{REL}/diagramLayout\" Target=\"../diagrams/layout1.xml\"/></Relationships>"
    );
    let linked = text(links).replace("</Relationships>", &link);
    with_part(&with_part(&deck, slide, &named), links, &linked)
}

fn layout_part(deck: &[u8]) -> String {
    let part = unzip_all(deck).into_iter().find(|(at, _)| at == "ppt/diagrams/layout1.xml");
    String::from_utf8(part.unwrap().1).unwrap()
}

/// The boxes with words of the only slide, by their words, and what is marked on it.
fn boxes_of(deck: &[u8]) -> (Vec<(String, SlideRect)>, Vec<String>) {
    let read = read(deck, "Plan.pptx", 300, &mut numbered_saver(), &on).unwrap();
    let texts = read.slides[0].objects.iter().filter(|o| matches!(o.kind, ObjectKind::Text { .. }));
    let boxes = texts.map(|o| (text_of(o).0.to_owned(), o.frame.unwrap())).collect();
    (boxes, read.check.into_iter().flat_map(|(_, why)| why).collect())
}

const IN_BOXES: &str = "a diagram's points came in as boxes, not in its own form";
const ITS_WORDS: &str = "<dgm:alg type=\"tx\"/><dgm:shape type=\"rect\"/><dgm:presOf axis=\"self\"/>";

/// A row or column of boxes, with gaps a fifth as wide or high.
fn row(param: &str, side: &str) -> String {
    format!(
        "<dgm:layoutNode name=\"all\"><dgm:alg type=\"lin\"><dgm:param type=\"linDir\" val=\"{param}\"/></dgm:alg><dgm:shape/>\
         <dgm:constrLst><dgm:constr type=\"{side}\" for=\"ch\" forName=\"box\" refType=\"{side}\"/>\
         <dgm:constr type=\"{side}\" for=\"ch\" forName=\"gap\" refType=\"{side}\" refFor=\"ch\" refForName=\"box\" fact=\"0.2\"/>\
         <dgm:constr type=\"primFontSz\" for=\"ch\" forName=\"box\" op=\"equ\" val=\"65\"/></dgm:constrLst>\
         <dgm:forEach axis=\"ch\" ptType=\"node\"><dgm:layoutNode name=\"box\">{ITS_WORDS}</dgm:layoutNode>\
         <dgm:forEach axis=\"followSib\" ptType=\"sibTrans\" cnt=\"1\"><dgm:layoutNode name=\"gap\"><dgm:alg type=\"sp\"/></dgm:layoutNode></dgm:forEach>\
         </dgm:forEach></dgm:layoutNode>"
    )
}

#[test]
fn a_row_or_a_column_is_laid_out_as_its_layout_says() {
    let words = ["One", "Two", "Three"];
    let unit = 1920.0 / 9_144_000.0;
    let (x, y, w, h) = (1e6 * unit, 5e5 * unit, 4e6 * unit, 2e6 * unit);
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    let (across, marked) = boxes_of(&laid_out(&words, &row("fromL", "w")));
    assert_eq!(marked, ["a diagram may look a little different"]);
    // Three boxes and two gaps: 3.4 boxes wide, and all of it high.
    for (nth, (its, at)) in across.iter().enumerate() {
        assert_eq!(its, words[nth]);
        assert!(near(at.w, w / 3.4) && near(at.h, h) && near(at.y, y), "{across:?}");
        assert!(near(at.x, x + nth as f32 * 1.2 * w / 3.4), "{across:?}");
    }
    let (down, _) = boxes_of(&laid_out(&words, &row("fromT", "h")));
    for (nth, (_, at)) in down.iter().enumerate() {
        assert!(near(at.h, h / 3.4) && near(at.w, w) && near(at.y, y + nth as f32 * 1.2 * h / 3.4), "{down:?}");
    }
    let (back, _) = boxes_of(&laid_out(&words, &row("fromR", "w")));
    assert!(back[0].1.x > back[1].1.x && back[1].1.x > back[2].1.x, "{back:?}");
}

/// Only a layout that was set beside PowerPoint's own pictures and found right leaves the slide unmarked,
/// and one that goes from right to left is marked too.
#[test]
fn a_layout_known_to_come_out_right_leaves_no_mark() {
    let deck = laid_out(&["One", "Two"], &row("fromL", "w"));
    let with = |name: &str, from: &str, to: &str| {
        let part = unzip_all(&deck).into_iter().find(|(at, _)| at == name).unwrap().1;
        let part = String::from_utf8(part).unwrap();
        assert!(part.contains(from));
        boxes_of(&with_part(&deck, name, &part.replace(from, to))).1
    };
    let layout = "ppt/diagrams/layout1.xml";
    assert_eq!(boxes_of(&deck).1, ["a diagram may look a little different"]);
    assert!(with(layout, "layout/test", "layout/default").is_empty());
    assert!(with(layout, "layout/test", "layout/default#2").is_empty());
    assert_eq!(with(layout, "layout/test", "layout/defaults"), ["a diagram may look a little different"]);
    let all = "presName=\"all\"/>";
    let back = "presName=\"all\"><dgm:presLayoutVars><dgm:dir val=\"rev\"/></dgm:presLayoutVars></dgm:prSet>";
    let data = "ppt/diagrams/data1.xml";
    assert_eq!(with(data, all, back), ["a diagram may look a little different"]);
    // Even with a layout known to come out right.
    let known = text_of_part(&deck, layout).replace("layout/test", "layout/default");
    let backwards = text_of_part(&deck, data).replace(all, back);
    let deck = with_part(&with_part(&deck, layout, &known), data, &backwards);
    assert_eq!(boxes_of(&deck).1, ["a diagram may look a little different"]);
}

fn text_of_part(deck: &[u8], name: &str) -> String {
    String::from_utf8(unzip_all(deck).into_iter().find(|(at, _)| at == name).unwrap().1).unwrap()
}

/// An arrow between the points that we can't draw is missing and said; a shape the words stand on that we
/// can't draw leaves them to the boxes, or they could be white on white.
#[test]
fn a_shape_without_words_that_cannot_be_drawn_leaves_the_diagram_its_form() {
    let arrows =
        |form: &str| row("fromL", "w").replace("type=\"sp\"/>", &format!("type=\"sp\"/><dgm:shape type=\"{form}\"/>"));
    let known = boxes_of(&laid_out(&["One", "Two"], &arrows("rightArrow")));
    assert_eq!(known.1, ["a diagram may look a little different"]);
    let unknown = boxes_of(&laid_out(&["One", "Two"], &arrows("swooshArrow")));
    let mut marks = unknown.1;
    marks.sort();
    assert_eq!(marks, ["a diagram may look a little different", "a shape couldn't be drawn"]);
    assert_eq!(unknown.0, known.0);
    let under = row("fromL", "w").replace("type=\"rect\"", "type=\"swooshArrow\"");
    assert!(under.contains("swooshArrow"));
    assert_eq!(boxes_of(&laid_out(&["One", "Two"], &under)).1, [IN_BOXES]);
    // Words without a shape of their own, on one that has none.
    let on_a_plate = |form: &str| {
        let hidden = arrows(form).replace("type=\"rect\"/>", "type=\"rect\" hideGeom=\"1\"/>");
        assert!(hidden.contains("hideGeom"));
        let stack = hidden.replace("type=\"lin\"", "type=\"composite\"").replace("fact=\"0.2\"", "fact=\"1\"");
        let high = ["box", "gap"]
            .map(|name| format!("<dgm:constr type=\"h\" for=\"ch\" forName=\"{name}\" refType=\"h\"/>"))
            .concat();
        stack.replace("<dgm:constrLst>", &format!("<dgm:constrLst>{high}"))
    };
    let plated = |form: &str| boxes_of(&laid_out(&["", "One"], &on_a_plate(form))).1;
    assert_eq!(plated("rightArrow"), ["a diagram may look a little different"]);
    assert_eq!(plated("swooshArrow"), [IN_BOXES]);
}

/// A pyramid: layers as high as each other, each as wide as the triangle is at its foot, with the first
/// at the top. With points beside a layer it is left to the boxes.
#[test]
fn a_pyramid_has_its_layers_over_each_other() {
    let shape = |id: &str, name: &str, of: &str| {
        format!(
            "<dgm:pt modelId=\"{id}\" type=\"pres\"><dgm:prSet presAssocID=\"{of}\" presName=\"{name}\" presStyleLbl=\"node1\"/><dgm:spPr/></dgm:pt>"
        )
    };
    let inside = |of: &str, id: &str, nth: usize| {
        format!("<dgm:cxn type=\"presParOf\" srcId=\"{of}\" destId=\"{id}\" srcOrd=\"{nth}\"/>")
    };
    let words = ["One", "Two", "Three"];
    let (mut points, mut links) = (shape("all", "all", "0"), String::new());
    for nth in 0..3 {
        let [row, layer, its] = ["r", "l", "w"].map(|kind| format!("{kind}{nth}"));
        let of = format!("m{nth}");
        points += &(shape(&row, "row", &of) + &shape(&layer, "level", &of) + &shape(&its, "words", &of));
        links += &(inside("all", &row, nth) + &inside(&row, &layer, 0) + &inside(&row, &its, 1));
        links += &format!("<dgm:cxn type=\"presOf\" srcId=\"{of}\" destId=\"{its}\"/>");
    }
    let layout = |to: &str, beside: &str| {
        let own = ["ctrX", "ctrY", "w", "h"];
        let first =
            own.map(|what| format!("<dgm:constr type=\"{what}\" for=\"ch\" forName=\"level\" val=\"1\"/>")).concat();
        let as_that = own.map(|what| {
            format!("<dgm:constr type=\"{what}\" for=\"ch\" forName=\"words\" refType=\"{what}\" refFor=\"ch\" refForName=\"level\"/>")
        });
        format!(
            "<dgm:layoutNode name=\"all\"><dgm:alg type=\"pyra\"><dgm:param type=\"linDir\" val=\"{to}\"/><dgm:param type=\"txDir\" val=\"fromT\"/>\
             <dgm:param type=\"pyraLvlNode\" val=\"level\"/><dgm:param type=\"pyraAcctTxNode\" val=\"{beside}\"/></dgm:alg>\
             <dgm:layoutNode name=\"row\"><dgm:alg type=\"composite\"/><dgm:constrLst>{first}{}</dgm:constrLst>\
             <dgm:layoutNode name=\"level\"><dgm:alg type=\"sp\"/><dgm:shape type=\"trapezoid\"/></dgm:layoutNode>\
             <dgm:layoutNode name=\"words\">{ITS_WORDS}</dgm:layoutNode></dgm:layoutNode></dgm:layoutNode>",
            as_that.concat()
        )
    };
    let data = || data_of(&words.map(|words| (words, &[][..])), &points, &links);
    let unit = 1920.0 / 9_144_000.0;
    let (x, y, w, h) = (1e6 * unit, 5e5 * unit, 4e6 * unit, 2e6 * unit);
    for (to, parts) in [("fromB", [1.0, 2.0, 3.0]), ("fromT", [3.0, 2.0, 1.0])] {
        let (boxes, marked) = boxes_of(&with_layout(data(), &layout(to, "beside")));
        assert_eq!(marked, ["a diagram may look a little different"]);
        for (nth, (its, at)) in boxes.iter().enumerate() {
            let near = |a: f32, b: f32| (a - b).abs() < 0.5;
            assert_eq!(its, words[nth]);
            assert!(near(at.w, w * parts[nth] / 3.0) && near(at.h, h / 3.0), "{to} {boxes:?}");
            assert!(near(at.x + at.w / 2.0, x + w / 2.0) && near(at.y, y + h / 3.0 * nth as f32), "{to} {boxes:?}");
        }
    }
    assert_eq!(boxes_of(&with_layout(data(), &layout("fromB", "words"))).1, [IN_BOXES]);
}

/// A ring whose shapes are turned to its middle: each stands turned at its place, and its words lean as
/// little as quarter turns let them, or as the layout says.
#[test]
fn a_ring_turns_its_shapes_and_keeps_their_words_as_upright_as_may_be() {
    let turns = |count: usize, words_turn: &str| {
        let words: Vec<String> = (0..count).map(|nth| format!("W{nth}")).collect();
        let layout = format!(
            "<dgm:layoutNode name=\"all\"><dgm:alg type=\"cycle\"><dgm:param type=\"rotPath\" val=\"alongPath\"/></dgm:alg>\
             <dgm:constrLst><dgm:constr type=\"w\" for=\"ch\" forName=\"box\" refType=\"w\"/>\
             <dgm:constr type=\"h\" for=\"ch\" forName=\"box\" refType=\"w\" refFor=\"ch\" refForName=\"box\"/></dgm:constrLst>\
             <dgm:forEach axis=\"ch\" ptType=\"node\"><dgm:layoutNode name=\"box\"><dgm:alg type=\"tx\">{words_turn}</dgm:alg>\
             <dgm:shape type=\"rect\"/><dgm:presOf axis=\"self\"/></dgm:layoutNode><dgm:layoutNode name=\"gap\"><dgm:alg type=\"sp\"/></dgm:layoutNode></dgm:forEach></dgm:layoutNode>"
        );
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let deck = laid_out(&words, &layout);
        let read = read(&deck, "Plan.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert_eq!(read.check[0].1, ["a diagram may look a little different"]);
        let texts = read.slides[0].objects.iter().filter(|o| matches!(o.kind, ObjectKind::Text { .. }));
        texts.map(|o| (o.frame.unwrap(), o.rotation.rem_euclid(360.0).round())).collect::<Vec<_>>()
    };
    let turned = |all: &[(SlideRect, f32)]| all.iter().map(|(_, turn)| *turn).collect::<Vec<_>>();
    let four = turns(4, "");
    assert_eq!(turned(&four), [0.0; 4]);
    // At the top, the right, the foot and the left of the frame, which is 4 by 2 millions.
    let unit = 1920.0 / 9_144_000.0;
    let (x, y, high) = (3e6 * unit, 1.5e6 * unit, 2e6 * unit);
    let middle = |f: SlideRect| (f.x + f.w / 2.0 - x, f.y + f.h / 2.0 - y);
    let side = four[0].0.w;
    let far = (high - side) / 2.0;
    for ((at, _), (dx, dy)) in four.iter().zip([(0.0, -far), (far, 0.0), (0.0, far), (-far, 0.0)]) {
        let (to_x, to_y) = middle(*at);
        assert!((to_x - dx).abs() < 0.5 && (to_y - dy).abs() < 0.5, "{four:?}");
    }
    assert_eq!(turned(&turns(3, "")), [0.0, 30.0, 330.0]);
    let with = |how: &str| format!("<dgm:param type=\"autoTxRot\" val=\"{how}\"/>");
    assert_eq!(turned(&turns(3, &with("none"))), [0.0, 120.0, 240.0]);
    assert_eq!(turned(&turns(3, &with("grav"))), [0.0, 300.0, 60.0]);
}

/// Words the file puts into a shape again and again are there once, and words shown by many shapes are
/// counted each time before they are written: a small file can ask for more than there is memory.
#[test]
fn words_shown_again_and_again_are_counted_before_they_are_written() {
    let long = "Amen ".repeat(200);
    let link = "<dgm:cxn type=\"presOf\" srcId=\"m0\" destId=\"p1\"/>";
    let deck = |of: &str, more: usize| {
        let shapes: String = (0..more).map(|nth| format!("<dgm:pt modelId=\"p{nth}\" type=\"pres\"><dgm:prSet presAssocID=\"m0\" presName=\"box\"/><dgm:spPr/></dgm:pt>")).collect();
        let inside: String = (0..more).map(|nth| format!("<dgm:cxn type=\"presParOf\" srcId=\"all\" destId=\"p{nth}\" srcOrd=\"{nth}\"/><dgm:cxn type=\"presOf\" srcId=\"m0\" destId=\"p{nth}\"/>")).collect();
        let all =
            "<dgm:pt modelId=\"all\" type=\"pres\"><dgm:prSet presAssocID=\"0\" presName=\"all\"/><dgm:spPr/></dgm:pt>";
        with_layout(data_of(&[(of, &[])], &format!("{all}{shapes}"), &inside), &row("fromL", "w"))
    };
    let equal = deck("One", 2);
    let data = "ppt/diagrams/data1.xml";
    let text = unzip_all(&equal).into_iter().find(|(at, _)| at == data).unwrap().1;
    let text = String::from_utf8(text).unwrap();
    let many = text.replace("</dgm:cxnLst>", &format!("{}</dgm:cxnLst>", link.repeat(20_000)));
    let (read, held) = read_counted(&with_part(&equal, data, &many), MOST, &on);
    let slide = &read.unwrap().slides[0];
    let words: Vec<&str> =
        slide.objects.iter().filter(|o| matches!(o.kind, ObjectKind::Text { .. })).map(|o| text_of(o).0).collect();
    assert_eq!(words, ["One", "One"]);
    assert!(held.text < 10_000, "{}", held.text);
    // A hundred shapes with the same thousand letters: there is no room for that, but for the boxes.
    let deck = deck(&long, 100);
    let (read, held) = read_counted(&deck, Amounts { text: 50_000, ..MOST }, &on);
    let read = read.unwrap();
    assert_eq!(read.check[0].1, [IN_BOXES]);
    let texts = read.slides[0].objects.iter().filter(|o| matches!(o.kind, ObjectKind::Text { .. }));
    assert_eq!(texts.count(), 1);
    assert!(held.text <= 50_000, "{}", held.text);
}

/// What a layout says of a shape is counted before it is copied for it.
#[test]
fn rules_are_counted_before_they_are_copied() {
    let rule = "<dgm:constr type=\"w\" for=\"ch\" forName=\"none\" val=\"1\"/>";
    let deck = |rules: usize| {
        let words: Vec<String> = (0..20).map(|nth| format!("W{nth}")).collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let layout = row("fromL", "w")
            .replace(ITS_WORDS, &format!("{ITS_WORDS}<dgm:constrLst>{}</dgm:constrLst>", rule.repeat(rules)));
        laid_out(&words, &layout)
    };
    for (rules, most) in [(2_000, 100_000), (100_000, MOST.laid_out)] {
        layout::HELD.with(|held| held.set(0));
        let (read, _) = read_counted(&deck(rules), Amounts { laid_out: most, ..MOST }, &on);
        assert_eq!(read.unwrap().check[0].1, [IN_BOXES]);
        let held = layout::HELD.with(|held| held.get());
        assert!(held < 50_000, "{held} of {rules}");
    }
}

/// Each question a layout asks costs steps, and so does each setting or point looked at for its answer.
#[test]
fn the_questions_of_a_layout_are_counted() {
    let deck = |question: &str, questions: usize, settings: usize, points: usize| {
        let ifs = format!("<dgm:if name=\"i\" {question}/>").repeat(questions);
        let layout = row("fromL", "w")
            .replace(ITS_WORDS, &format!("<dgm:choose name=\"c\">{ifs}<dgm:else name=\"e\"/></dgm:choose>{ITS_WORDS}"));
        let deck = laid_out(&["One", "Two"], &layout);
        let data = "ppt/diagrams/data1.xml";
        let text = unzip_all(&deck).into_iter().find(|(at, _)| at == data).unwrap().1;
        let more: String = (0..points).map(|nth| format!("<dgm:pt modelId=\"e{nth}\"/>")).collect();
        let links: String =
            (0..points).map(|nth| format!("<dgm:cxn srcId=\"0\" destId=\"e{nth}\" srcOrd=\"9\"/>")).collect();
        let settings = format!(
            "presName=\"box\" presStyleLbl=\"node1\"><dgm:presLayoutVars>{}</dgm:presLayoutVars></dgm:prSet>",
            "<dgm:other/>".repeat(settings)
        );
        let text = String::from_utf8(text)
            .unwrap()
            .replace("presName=\"box\" presStyleLbl=\"node1\"/>", &settings)
            .replace("</dgm:ptLst>", &format!("{more}</dgm:ptLst>"))
            .replace("</dgm:cxnLst>", &format!("{links}</dgm:cxnLst>"));
        with_part(&deck, data, &text)
    };
    let check = |deck: Vec<u8>, most: usize| {
        let (read, _) = read_counted(&deck, Amounts { laid_out: most, ..MOST }, &on);
        read.unwrap().check[0].1.clone()
    };
    let setting = "func=\"var\" arg=\"chMax\" op=\"equ\" val=\"7\"";
    let before = "axis=\"precedSib\" ptType=\"node\" func=\"cnt\" op=\"equ\" val=\"9999\"";
    let few = ["a diagram may look a little different"];
    for (question, settings, points) in [(setting, 1_000, 0), (before, 0, 1_000)] {
        assert_eq!(check(deck(question, 3, settings, points), 200_000), few);
        assert_eq!(check(deck(question, 1_000, settings, points), 200_000), [IN_BOXES], "{question}");
    }
    assert_eq!(check(deck(setting, 100_000, 100_000, 0), MOST.laid_out), [IN_BOXES]);
}

/// A tree of seventeen has small letters, and is a tree all the same: in even boxes nobody would see who
/// is under whom.
#[test]
fn a_large_tree_stays_a_tree_with_small_letters() {
    let shape = |id: &str, name: &str, of: &str| {
        format!(
            "<dgm:pt modelId=\"{id}\" type=\"pres\"><dgm:prSet presAssocID=\"{of}\" presName=\"{name}\" presStyleLbl=\"node1\"/><dgm:spPr/></dgm:pt>"
        )
    };
    let (mut points, mut links, mut nth) = (shape("all", "tree", "0"), String::new(), 0);
    let mut inside = |id: &str, name: &str, of: &str, into: &str| {
        nth += 1;
        points += &shape(id, name, of);
        links += &format!("<dgm:cxn type=\"presParOf\" srcId=\"{into}\" destId=\"{id}\" srcOrd=\"{nth}\"/>");
        if name == "box" {
            links += &format!("<dgm:cxn type=\"presOf\" srcId=\"{of}\" destId=\"{id}\"/>");
        }
    };
    let mut own = |of: &str, into: &str, level: usize| {
        let id = |kind: &str| format!("{kind}{of}");
        if level > 0 {
            inside(&id("line"), &format!("line{level}"), of, into);
        }
        inside(&id("root"), &format!("root{level}"), of, into);
        inside(&id("box"), "box", of, &id("root"));
        inside(&id("under"), &format!("under{level}"), of, &id("root"));
    };
    let mut joined = Vec::new();
    let mut people = String::new();
    let mut person = |id: &str, words: &str, above: &str, nth: usize| {
        people += &format!(
            "<dgm:pt modelId=\"{id}\"><dgm:t><a:bodyPr/><a:p><a:r><a:t>{words}</a:t></a:r></a:p></dgm:t></dgm:pt>"
        );
        format!("<dgm:cxn srcId=\"{above}\" destId=\"{id}\" srcOrd=\"{nth}\"/>")
    };
    let mut ways = person("t", "T", "0", 0);
    own("t", "all", 0);
    for lead in 0..4 {
        let (id, words) = (format!("l{lead}"), format!("L{lead}"));
        ways += &person(&id, &words, "t", lead);
        own(&id, "undert", 1);
        joined.push((words.clone(), "T".to_owned()));
        for one in 0..3 {
            let (its, name) = (format!("{id}o{one}"), format!("{lead}{one}"));
            ways += &person(&its, &name, &id, one);
            own(&its, &format!("under{id}"), 2);
            joined.push((name, words.clone()));
        }
    }
    let line = |level: usize| {
        format!(
            "<dgm:layoutNode name=\"line{level}\"><dgm:alg type=\"conn\"><dgm:param type=\"connRout\" val=\"bend\"/><dgm:param type=\"begPts\" val=\"bCtr\"/><dgm:param type=\"endPts\" val=\"tCtr\"/></dgm:alg><dgm:shape type=\"conn\"/></dgm:layoutNode>"
        )
    };
    let mut layout = String::new();
    for level in (0..3).rev() {
        let line = if level > 0 { line(level) } else { String::new() };
        layout = format!(
            "<dgm:forEach axis=\"ch\" ptType=\"node\">{line}<dgm:layoutNode name=\"root{level}\"><dgm:alg type=\"hierRoot\"/>\
             <dgm:layoutNode name=\"box\">{ITS_WORDS}</dgm:layoutNode>\
             <dgm:layoutNode name=\"under{level}\"><dgm:alg type=\"hierChild\"/>{layout}</dgm:layoutNode></dgm:layoutNode></dgm:forEach>"
        );
    }
    let apart: String = (0..3)
        .map(|level| {
            format!(
                "<dgm:constr type=\"sibSp\" for=\"des\" forName=\"under{level}\" refType=\"w\" fact=\"0.1\"/><dgm:constr type=\"sp\" for=\"des\" forName=\"root{level}\" refType=\"w\" fact=\"0.25\"/>"
            )
        })
        .collect();
    let layout = format!(
        "<dgm:layoutNode name=\"tree\"><dgm:alg type=\"hierChild\"/><dgm:shape/><dgm:constrLst>\
         <dgm:constr type=\"w\" for=\"des\" forName=\"box\" refType=\"w\"/><dgm:constr type=\"h\" for=\"des\" forName=\"box\" refType=\"w\" fact=\"0.5\"/>{apart}\
         <dgm:constr type=\"primFontSz\" for=\"des\" forName=\"box\" op=\"equ\" val=\"65\"/></dgm:constrLst>{layout}</dgm:layoutNode>"
    );
    let deck = with_layout(data_of(&[], &(people + &points), &(ways + &links)), &layout);
    let (boxes, marked) = boxes_of(&deck);
    assert_eq!(marked, ["a diagram may look a little different"]);
    // (Also with a layout that is known to come out right: letters this small are to be checked.)
    let named = layout_part(&deck).replace("layout/test", "layout/orgChart1");
    assert_eq!(boxes_of(&with_part(&deck, "ppt/diagrams/layout1.xml", &named)).1, marked);
    assert_eq!(boxes.len(), 17, "{boxes:?}");
    for (nth, (_, a)) in boxes.iter().enumerate() {
        for (_, b) in &boxes[..nth] {
            let beside = a.x >= b.x + b.w || b.x >= a.x + a.w;
            assert!(beside || a.y >= b.y + b.h || b.y >= a.y + a.h, "{a:?} {b:?}");
        }
    }
    // One line to each from the middle of the box it is under.
    let lines = lines_of(&deck);
    assert_eq!(lines.len(), 16);
    let at = |words: &str| boxes.iter().find(|(its, _)| its == words).unwrap().1;
    let middle = |f: SlideRect| f.x + f.w / 2.0;
    let near = |a: f32, b: f32| (a - b).abs() < 1.0;
    for (under, above) in joined {
        let (to, from) = (at(&under), at(&above));
        let (left, right) = (middle(to).min(middle(from)), middle(to).max(middle(from)));
        let is_it = |f: &SlideRect| {
            near(f.x, left) && near(f.x + f.w, right) && near(f.y, from.y + from.h) && near(f.y + f.h, to.y)
        };
        assert_eq!(
            lines.iter().filter(|(f, _)| is_it(f)).count(),
            1,
            "{under} under {above}: {from:?} {to:?} {lines:?}"
        );
    }
    let read = read(&deck, "Plan.pptx", 300, &mut numbered_saver(), &on).unwrap();
    let texts = read.slides[0].objects.iter().filter(|o| matches!(o.kind, ObjectKind::Text { .. }));
    let letters: Vec<i32> = texts.flat_map(sizes).collect();
    assert!(letters.len() >= 17 && letters.iter().all(|size| (5..12).contains(size)), "{letters:?}");
}

/// Rows in rows, as deep as a layout may go and each too long for the one around it, are laid out again
/// at each depth. All that work is counted, for the diagram and for the whole file.
#[test]
fn a_layout_of_rows_in_rows_ends() {
    let deep = 36;
    let (mut points, mut links) = (String::new(), String::new());
    for level in 0..deep {
        points += &format!(
            "<dgm:pt modelId=\"n{level}\" type=\"pres\"><dgm:prSet presAssocID=\"m0\" presName=\"n{level}\"/><dgm:spPr/></dgm:pt>"
        );
        if level > 0 {
            links +=
                &format!("<dgm:cxn type=\"presParOf\" srcId=\"n{}\" destId=\"n{level}\" srcOrd=\"0\"/>", level - 1);
        }
        for more in 1..if level + 1 < deep { 10 } else { 1 } {
            points += &format!(
                "<dgm:pt modelId=\"n{level}-{more}\" type=\"pres\"><dgm:prSet presAssocID=\"m0\" presName=\"gap\"/><dgm:spPr/></dgm:pt>"
            );
            links += &format!(
                "<dgm:cxn type=\"presParOf\" srcId=\"n{level}\" destId=\"n{level}-{more}\" srcOrd=\"{more}\"/>"
            );
        }
    }
    links += &format!("<dgm:cxn type=\"presOf\" srcId=\"m0\" destId=\"n{}\"/>", deep - 1);
    let mut layout = format!("<dgm:layoutNode name=\"n{}\">{ITS_WORDS}</dgm:layoutNode>", deep - 1);
    for level in (0..deep - 1).rev() {
        let next = level + 1;
        layout = format!(
            "<dgm:layoutNode name=\"n{level}\"><dgm:alg type=\"lin\"/><dgm:shape/><dgm:constrLst>\
             <dgm:constr type=\"w\" for=\"ch\" forName=\"n{next}\" refType=\"w\" fact=\"2\"/>\
             <dgm:constr type=\"h\" for=\"ch\" forName=\"n{next}\" refType=\"h\" fact=\"2\"/></dgm:constrLst>\
             <dgm:layoutNode name=\"gap\"><dgm:alg type=\"sp\"/></dgm:layoutNode>{layout}</dgm:layoutNode>"
        );
    }
    let deck = with_layout(data_of(&[("One", &[])], &points, &links), &layout);
    let work = || layout::LOOKED_AT.with(|looked| looked.replace(0));
    work();
    let (read, held) = read_counted(&deck, MOST, &on);
    let words = |read: Result<super::super::Read, String>| read.unwrap().check;
    assert_eq!(words(read), [(1, vec![IN_BOXES.to_owned()])]);
    let looked = work();
    assert!((1_000_000..1_010_000).contains(&held.laid_out), "{}", held.laid_out);
    assert!((50_000..held.laid_out).contains(&looked), "{looked}");
    // A stop is heard while it is laid out, not after.
    let (read, _) = read_counted(&deck, MOST, &|| layout::LOOKED_AT.with(|looked| looked.get() > 20_000));
    let looked = work();
    assert!(read.is_err() && (20_000..40_000).contains(&looked), "{looked}");
    // As many shapes as there may be, each of a tree: every one looks for the tree around it.
    let shape = |id: &str, name: &str| {
        format!(
            "<dgm:pt modelId=\"{id}\" type=\"pres\"><dgm:prSet presAssocID=\"m0\" presName=\"{name}\"/><dgm:spPr/></dgm:pt>"
        )
    };
    let (mut points, mut links) = (shape("all", "all") + &shape("w", "words"), String::new());
    links += "<dgm:cxn type=\"presParOf\" srcId=\"all\" destId=\"w\" srcOrd=\"0\"/><dgm:cxn type=\"presOf\" srcId=\"m0\" destId=\"w\"/>";
    for nth in 1..390 {
        points += &shape(&format!("k{nth}"), "kid");
        links += &format!("<dgm:cxn type=\"presParOf\" srcId=\"all\" destId=\"k{nth}\" srcOrd=\"{nth}\"/>");
    }
    let layout = format!(
        "<dgm:layoutNode name=\"all\"><dgm:alg type=\"hierChild\"/><dgm:layoutNode name=\"words\">{ITS_WORDS}</dgm:layoutNode>\
         <dgm:layoutNode name=\"kid\"><dgm:alg type=\"hierChild\"/></dgm:layoutNode></dgm:layoutNode>"
    );
    let wide = with_layout(data_of(&[("One", &[])], &points, &links), &layout);
    let (read, held) = read_counted(&wide, MOST, &on);
    let looked = work();
    assert!(read.is_ok() && looked > 390 * 389 && held.laid_out > looked, "{} {looked}", held.laid_out);
    // The diagrams of a file share what there is.
    let (read, held) = read_counted(&deck, Amounts { laid_out: 5_000, ..MOST }, &on);
    assert_eq!(words(read), [(1, vec![IN_BOXES.to_owned()])]);
    assert!(held.laid_out < 10_000 && work() < 10_000, "{}", held.laid_out);
    let good = laid_out(&["One", "Two"], &row("fromL", "w"));
    let (read, held) = read_counted(&good, MOST, &on);
    assert_eq!(words(read)[0].1, ["a diagram may look a little different"]);
    let (read, _) = read_counted(&good, Amounts { laid_out: held.laid_out - 1, ..MOST }, &on);
    assert_eq!(words(read)[0].1, [IN_BOXES]);
}

/// A layout that is damaged, endless or too large is not followed; the deck still comes in, with the
/// diagram's points in boxes.
#[test]
fn a_layout_that_cannot_be_followed_leaves_the_boxes() {
    let good = row("fromL", "w");
    let nested = |n: usize, open: &str, close: &str, body: &str| open.repeat(n) + body + &close.repeat(n);
    let one = format!("<dgm:layoutNode name=\"box\">{ITS_WORDS}</dgm:layoutNode>");
    let whole = |body: &str| format!("<dgm:layoutNode name=\"all\"><dgm:alg type=\"lin\"/>{body}</dgm:layoutNode>");
    let deep = nested(200, "<dgm:forEach axis=\"self\">", "</dgm:forEach>", &one);
    let round = "<dgm:forEach name=\"a\" ref=\"b\"/><dgm:forEach name=\"b\" ref=\"a\"/>";
    let many = "<dgm:forEach axis=\"des des des des des des\"><dgm:choose><dgm:if axis=\"root des par des par des par des\" func=\"cnt\" op=\"equ\" val=\"-1\"/></dgm:choose></dgm:forEach>".repeat(50);
    let layouts = [
        String::new(),
        "<dgm:layoutNode name=\"all\"/>".to_owned(),
        good.replace("type=\"lin\"", "type=\"nonsense\""),
        good.replace("fact=\"0.2\"", "fact=\"-9\""),
        good.replace(
            "type=\"w\" for=\"ch\" forName=\"box\" refType=\"w\"",
            "type=\"w\" for=\"ch\" forName=\"box\" val=\"0\"",
        ),
        whole(&deep),
        whole(round),
    ];
    for layout in layouts {
        let (boxes, marked) = boxes_of(&laid_out(&["One", "Two", "Three"], &layout));
        assert_eq!((boxes.len(), &marked[..]), (3, &[IN_BOXES.to_owned()][..]), "{}", &layout[..layout.len().min(400)]);
    }
    // A shape without words that is drawn over the words, and the same one behind them.
    let plate = |at: &str| {
        let box_and_gap = good.replace("type=\"sp\"/>", "type=\"sp\"/><dgm:shape type=\"rect\"/>");
        let stack = box_and_gap.replace("type=\"lin\"", "type=\"composite\"").replace("fact=\"0.2\"", "fact=\"1\"");
        let high = "<dgm:constr type=\"h\" for=\"ch\" forName=\"box\" refType=\"h\"/><dgm:constr type=\"h\" for=\"ch\" forName=\"gap\" refType=\"h\"/>";
        let high = stack.replace("<dgm:constrLst>", &format!("<dgm:constrLst>{high}"));
        high.replace(
            "<dgm:shape type=\"rect\"/></dgm:layoutNode></dgm:forEach>",
            &format!("<dgm:shape type=\"rect\"{at}/></dgm:layoutNode></dgm:forEach>"),
        )
    };
    assert_eq!(boxes_of(&laid_out(&["", "One"], &plate(""))).1, ["a diagram may look a little different"]);
    assert_eq!(boxes_of(&laid_out(&["", "One"], &plate(" zOrderOff=\"5\""))).1, [IN_BOXES]);
    // Endless questions about the points end.
    let (boxes, _) = boxes_of(&laid_out(&["One", "Two", "Three"], &whole(&(many + &one))));
    assert_eq!(boxes.len(), 3);
    // More shapes than any diagram has.
    let plain = laid_out(&["One", "Two", "Three"], &good.replace("fact=\"0.2\"", "fact=\"0\""));
    let (name, data) = unzip_all(&plain).into_iter().find(|(at, _)| at == "ppt/diagrams/data1.xml").unwrap();
    let data = String::from_utf8(data).unwrap();
    let with_more = |count: usize| {
        let more = (0..count).map(|n| {
            format!(
                "<dgm:pt modelId=\"e{n}\" type=\"pres\"><dgm:prSet presAssocID=\"m0\" presName=\"gap\"/><dgm:spPr/></dgm:pt>"
            )
        });
        let links = (0..count)
            .map(|n| format!("<dgm:cxn type=\"presParOf\" srcId=\"all\" destId=\"e{n}\" srcOrd=\"{}\"/>", n + 10));
        let data = data.replace("</dgm:ptLst>", &(more.collect::<String>() + "</dgm:ptLst>"));
        let data = data.replace("</dgm:cxnLst>", &(links.collect::<String>() + "</dgm:cxnLst>"));
        assert_eq!(data.matches("\"gap\"").count(), count + 2);
        assert_eq!(data.matches("destId=\"e").count(), count);
        boxes_of(&with_part(&plain, &name, &data)).1
    };
    assert_eq!(with_more(100), ["a diagram may look a little different"]);
    assert_eq!(with_more(500), [IN_BOXES]);
    // Shapes that are in each other.
    let loops = "<dgm:cxn type=\"presParOf\" srcId=\"p1\" destId=\"all\"/><dgm:cxn type=\"presParOf\" srcId=\"all\" destId=\"p1\"/>";
    let points = "<dgm:pt modelId=\"all\" type=\"pres\"><dgm:prSet presName=\"all\"/></dgm:pt>\
                  <dgm:pt modelId=\"p1\" type=\"pres\"><dgm:prSet presName=\"box\"/></dgm:pt>";
    let (boxes, marked) = boxes_of(&with_layout(data_of(&[("One", &[])], points, loops), &good));
    assert_eq!((boxes.len(), marked), (1, vec![IN_BOXES.to_owned()]));
}

/// The lines on the only slide: the box each goes through, and how many steps it has.
fn lines_of(deck: &[u8]) -> Vec<(SlideRect, usize)> {
    let read = read(deck, "Plan.pptx", 300, &mut numbered_saver(), &on).unwrap();
    let outlined = read.slides[0].objects.iter().filter_map(|o| Some((o.frame?, o.outline.as_ref()?)));
    outlined.map(|(frame, outline)| (frame, outline.paths()[0].steps.len())).collect()
}

/// A tree: each point's box over those of the points under it, with a line to each.
#[test]
fn a_tree_has_each_box_over_those_under_it() {
    let shape = |id: &str, name: &str, of: &str| {
        format!(
            "<dgm:pt modelId=\"{id}\" type=\"pres\"><dgm:prSet presAssocID=\"{of}\" presName=\"{name}\" presStyleLbl=\"node1\"/><dgm:spPr/></dgm:pt>"
        )
    };
    let points = [
        shape("all", "tree", "0"),
        shape("r0", "top", "m0"),
        shape("b0", "box", "m0"),
        shape("u0", "under", "m0"),
        shape("j1", "line", "m0-0"),
        shape("r1", "next", "m0-0"),
        shape("b1", "box", "m0-0"),
        shape("j2", "line", "m0-1"),
        shape("r2", "next", "m0-1"),
        shape("b2", "box", "m0-1"),
    ];
    let inside = [
        ("all", "r0"),
        ("r0", "b0"),
        ("r0", "u0"),
        ("u0", "j1"),
        ("u0", "r1"),
        ("r1", "b1"),
        ("u0", "j2"),
        ("u0", "r2"),
        ("r2", "b2"),
    ];
    let mut links: String = inside
        .iter()
        .enumerate()
        .map(|(nth, (from, to))| {
            format!("<dgm:cxn type=\"presParOf\" srcId=\"{from}\" destId=\"{to}\" srcOrd=\"{nth}\"/>")
        })
        .collect();
    for (of, to) in [("m0", "b0"), ("m0-0", "b1"), ("m0-1", "b2")] {
        links += &format!("<dgm:cxn type=\"presOf\" srcId=\"{of}\" destId=\"{to}\"/>");
    }
    let its_box = format!("<dgm:layoutNode name=\"box\">{ITS_WORDS}</dgm:layoutNode>");
    let size = |name: &str| {
        format!(
            "<dgm:constr type=\"w\" for=\"des\" forName=\"{name}\" refType=\"w\"/><dgm:constr type=\"h\" for=\"des\" forName=\"{name}\" refType=\"w\" fact=\"0.5\"/>"
        )
    };
    let layout = format!(
        "<dgm:layoutNode name=\"tree\"><dgm:alg type=\"hierChild\"/><dgm:shape/><dgm:constrLst>{}\
         <dgm:constr type=\"sibSp\" for=\"des\" forName=\"under\" refType=\"w\" fact=\"0.2\"/><dgm:constr type=\"sp\" for=\"des\" forName=\"top\" refType=\"w\" fact=\"0.25\"/></dgm:constrLst>\
         <dgm:forEach axis=\"ch\" ptType=\"node\"><dgm:layoutNode name=\"top\"><dgm:alg type=\"hierRoot\"/>{its_box}\
         <dgm:layoutNode name=\"under\"><dgm:alg type=\"hierChild\"/><dgm:forEach axis=\"ch\" ptType=\"node\">\
         <dgm:layoutNode name=\"line\"><dgm:alg type=\"conn\"><dgm:param type=\"connRout\" val=\"bend\"/><dgm:param type=\"begPts\" val=\"bCtr\"/><dgm:param type=\"endPts\" val=\"tCtr\"/></dgm:alg><dgm:shape type=\"conn\"/></dgm:layoutNode>\
         <dgm:layoutNode name=\"next\"><dgm:alg type=\"hierRoot\"/>{its_box}</dgm:layoutNode>\
         </dgm:forEach></dgm:layoutNode></dgm:layoutNode></dgm:forEach></dgm:layoutNode>",
        size("box")
    );
    let deck = with_layout(data_of(&[("Top", &["Left", "Right"])], &points.concat(), &links), &layout);
    let (boxes, marked) = boxes_of(&deck);
    assert_eq!(marked, ["a diagram may look a little different"]);
    let at = |words: &str| boxes.iter().find(|(its, _)| its == words).unwrap().1;
    let (top, left, right) = (at("Top"), at("Left"), at("Right"));
    let middle = |f: SlideRect| f.x + f.w / 2.0;
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    assert!(near(middle(top), (middle(left) + middle(right)) / 2.0) && near(left.y, right.y), "{boxes:?}");
    assert!(
        near(left.y - (top.y + top.h), top.w * 0.25) && near(right.x - (left.x + left.w), top.w * 0.2),
        "{boxes:?}"
    );
    assert!(near(top.h, top.w * 0.5) && near(top.w, left.w), "{boxes:?}");
    // From the middle of the box above, down, across and down to the middle of each.
    let lines = lines_of(&deck);
    assert_eq!(lines.len(), 2, "{lines:?}");
    for ((frame, steps), under) in lines.iter().zip([left, right]) {
        assert_eq!(*steps, 4);
        assert!(near(frame.w, (middle(top) - middle(under)).abs()) && near(frame.h, top.w * 0.25), "{lines:?}");
    }
}
