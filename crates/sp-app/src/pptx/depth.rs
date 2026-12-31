//! Shapes the file draws in three dimensions, which come in flat.

use super::*;

/// The line round a 3-D shape (`contourW`), for one that has no other: its width in EMU and its
/// colour.
pub(super) fn contour(chain: &[Node], colours: &Colours) -> Option<(f64, Rgba)> {
    let solid = chain.iter().find_map(|n| child(child(*n, "spPr")?, "sp3d"))?;
    let width = num(solid, "contourW").filter(|width| *width > 0.0)?;
    Some((width, child(solid, "contourClr").and_then(|colour| colours.inside(colour))?))
}

/// Whether what holds a scene (`scene3d`) is seen from a side, and so looks otherwise than flat. (What
/// is only turned as it lies we draw so, where we can: [`turned_by_camera`].)
pub(super) fn seen_from_a_side(holder: Node) -> bool {
    if turned_by_camera(holder) != 0.0 {
        return false;
    }
    let Some(camera) = child(holder, "scene3d").and_then(|scene| child(scene, "camera")) else { return false };
    let front = ["orthographicFront", "perspectiveFront", "legacyObliqueFront", "legacyPerspectiveFront"];
    let turned = |turn: Node| {
        ["lat", "lon", "rev"].iter().any(|way| num(turn, way).is_some_and(|by| by.rem_euclid(21_600_000.0) != 0.0))
    };
    match child(camera, "rot") {
        // (Its own turn stands for the camera's.)
        Some(turn) => turned(turn),
        None => camera.attribute("prst").is_some_and(|prst| !front.contains(&prst)),
    }
}

/// How far what holds a scene is turned by its camera when that looks straight at it, in degrees and
/// clockwise: `rev` counts the other way. 0 when it is seen from a side, and where we don't know how the
/// turned one stands or looks: then it stays flat and is marked.
pub(super) fn turned_by_camera(holder: Node) -> f32 {
    let camera = child(holder, "scene3d").and_then(|scene| child(scene, "camera"));
    let front = |prst: &str| matches!(prst, "orthographicFront" | "perspectiveFront");
    let Some(turn) = camera.filter(|c| c.attribute("prst").is_some_and(front)).and_then(|c| child(c, "rot")) else {
        return 0.0;
    };
    let by = |way: &str| num(turn, way).unwrap_or(0.0).rem_euclid(21_600_000.0);
    if by("lat") != 0.0 || by("lon") != 0.0 || by("rev") == 0.0 {
        return 0.0;
    }
    if known_when_turned(holder) { (360.0 - by("rev") / 60_000.0) as f32 } else { 0.0 }
}

/// Whether a shape or a picture, or its words, look only turned when their camera turns them.
fn known_when_turned(holder: Node) -> bool {
    let Some(shape) = holder.ancestors().find(|node| is(*node, "sp") || is(*node, "pic")) else { return false };
    // A mirrored group mirrors what is in it: whether after the camera or before it we don't know.
    let mirrored = |group: Node| {
        let mirrored = |xfrm| ["flipH", "flipV"].iter().any(|way| flag(xfrm, way) == Some(true));
        is(group, "grpSp") && xfrm_of(group).is_some_and(mirrored)
    };
    if shape.ancestors().any(mirrored) {
        return false;
    }
    if is(holder, "bodyPr") {
        // (Nor how two cameras go together, or where bent words have their middle.)
        let bent = child(holder, "prstTxWarp").and_then(|form| form.attribute("prst"));
        let own = child(shape, "spPr").is_some_and(|own| child(own, "scene3d").is_some_and(is_turned));
        return !own && bent.is_none_or(|form| form == "textNoShape");
    }
    // The colours of its group, and a shadow that stays where it is when the shape is turned. (One from the
    // theme or of its words is marked where it is read.)
    let shadow = child(holder, "effectLst").and_then(|all| child(all, "outerShdw"));
    is(holder, "spPr")
        && child(holder, "grpFill").is_none()
        && shadow.is_none_or(|cast| flag(cast, "rotWithShape") != Some(false))
}

/// Whether a scene's camera has a turn of its own.
fn is_turned(scene: Node) -> bool {
    let turn = child(scene, "camera").and_then(|camera| child(camera, "rot"));
    turn.is_some_and(|turn| ["lat", "lon", "rev"].iter().any(|way| num(turn, way).is_some_and(|by| by != 0.0)))
}

impl SlideCx<'_, '_> {
    /// Marks a slide with a shape, a picture, a group or words seen from a side.
    pub(super) fn flag_turned_in_depth(&mut self, shape: Node) {
        let own = child(shape, "spPr").or_else(|| child(shape, "grpSpPr"));
        let words = child(shape, "txBody").and_then(|body| child(body, "bodyPr")).filter(|_| has_words(shape));
        if [own, words].into_iter().flatten().any(seen_from_a_side) {
            self.flag_flat();
        }
    }

    /// Marks a slide with something whose 3-D look, or how it would stand with it, we don't have.
    pub(super) fn flag_flat(&mut self) {
        self.flag(t("notices.pptx.three_d_flat", "a 3-D shape came in flat"));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    #[test]
    fn a_3_d_shape_has_its_contour_and_is_marked_only_when_seen_from_a_side() {
        let read = |look: &str, words: &str| {
            let place = xfrm(0, 0, 2000000, 1000000);
            let shape = text_shape(
                "Box",
                "",
                &format!("{place}<a:prstGeom prst=\"rect\"/>{look}"),
                "<a:p><a:r><a:t>Word</a:t></a:r></a:p>",
            );
            let shape = shape.replace("<a:bodyPr/>", &format!("<a:bodyPr>{words}</a:bodyPr>"));
            let deck = one_slide(&shape);
            let read = super::super::read(&deck, "D.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let line = read.slides[0].objects.iter().find_map(|object| object.stroke);
            (line, check_of(&deck) == ["a 3-D shape came in flat"])
        };
        let scene = |camera: &str| format!("<a:scene3d><a:camera {camera}</a:camera></a:scene3d>");
        let front = scene("prst=\"orthographicFront\"><a:rot lat=\"0\" lon=\"0\" rev=\"0\"/>");
        let side = scene("prst=\"isometricRightUp\">");
        let solid = "<a:sp3d extrusionH=\"76200\" contourW=\"12700\"><a:contourClr><a:srgbClr val=\"0000FF\"/></a:contourClr></a:sp3d>";
        let (line, marked) = read(&format!("{front}{solid}"), "");
        assert_eq!((line.unwrap().color, marked), (Rgba::rgb(0, 0, 255), false));
        // A line of its own stays.
        let own = "<a:ln w=\"25400\"><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></a:ln>";
        assert_eq!(read(&format!("{own}{front}{solid}"), "").0.unwrap().color, Rgba::rgb(255, 0, 0));
        assert_eq!(read(&side, ""), (None, true));
        assert_eq!(read("", &side), (None, true));
        assert_eq!(
            read(&scene("prst=\"orthographicFront\"><a:rot lat=\"0\" lon=\"3000000\" rev=\"0\"/>"), ""),
            (None, true)
        );
    }

    /// A camera that looks straight at a shape turns it as it lies, against the clock, and its words with
    /// it; one that looks at its words turns only them, round their own middle.
    #[test]
    fn a_camera_that_looks_straight_on_only_turns_what_it_sees() {
        let scene = |rev: u32| {
            format!(
                "<a:scene3d><a:camera prst=\"orthographicFront\"><a:rot lat=\"0\" lon=\"0\" rev=\"{rev}\"/></a:camera></a:scene3d>"
            )
        };
        let come = |turn: &str, look: &str, words: &str| {
            let place = xfrm(2000000, 1000000, 3000000, 2000000).replace("<a:xfrm>", &format!("<a:xfrm {turn}>"));
            let look = format!("{place}<a:prstGeom prst=\"rect\"/>{RED_FILL}{look}");
            let shape = text_shape("Box", "", &look, "<a:p><a:r><a:rPr sz=\"2000\"/><a:t>Word</a:t></a:r></a:p>");
            let shape =
                shape.replace("<a:bodyPr/>", &format!("<a:bodyPr wrap=\"none\" anchor=\"t\">{words}</a:bodyPr>"));
            let deck = one_slide(&shape);
            assert_eq!(check_of(&deck), Vec::<String>::new());
            let read = super::super::read(&deck, "D.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let [.., under, words] = &read.slides[0].objects[..] else { panic!("two") };
            assert!(matches!(words.kind, ObjectKind::Text { .. }) && under.fill == Some(Rgba::rgb(255, 0, 0)));
            [under, words].map(|object| (object.frame.unwrap(), object.rotation.rem_euclid(360.0)))
        };
        let plain = come("", "", "");
        assert_eq!(come("", &scene(5_400_000), "").map(|(_, turn)| turn), [270.0, 270.0]);
        assert_eq!(come("rot=\"1800000\"", &scene(18_300_000), "").map(|(_, turn)| turn), [85.0, 85.0]);
        let [under, words] = come("", "", &scene(5_400_000));
        assert_eq!((under, words.1), (plain[0], 270.0));
        // They began at the box's upper left, and go up through where their middle was: near the top of
        // the box, not of its left side.
        let middle = |frame: SlideRect| (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
        let (was, now) = (middle(plain[1].0), middle(words.0));
        // The words' middle in a box turned a quarter back: what was left of the middle is below it.
        let (left, up) = (plain[1].0.w / 2.0, plain[1].0.h / 2.0);
        assert!(now.0 > was.0 - left && now.0 < was.0 + left, "{was:?} {now:?}");
        assert!(now.1 < was.1 - up / 2.0, "{was:?} {now:?}");
    }

    /// The objects of a slide with these shapes, and whether it is marked as come in flat.
    fn come(shapes: &str) -> (Vec<Object>, bool) {
        let deck = one_slide(shapes);
        let read = super::super::read(&deck, "D.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let flat = check_of(&deck).iter().any(|mark| mark == "a 3-D shape came in flat");
        (read.slides[0].objects.clone(), flat)
    }

    const TURNED: &str = "<a:scene3d><a:camera prst=\"orthographicFront\"><a:rot lat=\"0\" lon=\"0\" rev=\"5400000\"/></a:camera></a:scene3d>";

    /// A box with a word in it: its fill and effects, its `bodyPr`'s settings, and what is in that.
    fn word_in_a_box(look: &str, settings: &str, inside: &str) -> String {
        let look = format!("{}<a:prstGeom prst=\"rect\"/>{look}", xfrm(2000000, 1000000, 3000000, 1000000));
        let shape = text_shape("Box", "", &look, "<a:p><a:r><a:rPr sz=\"2000\"/><a:t>Word</a:t></a:r></a:p>");
        shape.replace("<a:bodyPr/>", &format!("<a:bodyPr anchor=\"t\" {settings}>{inside}</a:bodyPr>"))
    }

    fn the_words((objects, _): &(Vec<Object>, bool)) -> (SlideRect, f32) {
        let words = objects.iter().find(|object| matches!(object.kind, ObjectKind::Text { .. })).unwrap();
        (words.frame.unwrap(), words.rotation.rem_euclid(360.0))
    }

    /// It turns the finished shape: a gradient that stays as it is when the shape is turned goes with it.
    #[test]
    fn a_camera_turns_a_shapes_colours_with_it() {
        let stops = "<a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"FFFF00\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"0000FF\"/></a:gs></a:gsLst>";
        let fill = format!("<a:gradFill rotWithShape=\"0\">{stops}<a:lin ang=\"0\" scaled=\"0\"/></a:gradFill>");
        let own = |look: &str| {
            let (objects, flat) = come(&word_in_a_box(look, "", ""));
            assert!(!flat);
            objects.into_iter().find_map(|o| Some((o.fill?, o.gradient?))).expect("the shape has its gradient")
        };
        assert_eq!(own(&format!("{fill}{TURNED}")), own(&fill));
    }

    /// Margins wider than the box: the words' one row turns where it is, in a box no larger than itself.
    #[test]
    fn words_whose_margins_leave_no_room_turn_where_they_are() {
        let settings = "wrap=\"none\" lIns=\"0\" tIns=\"0\" rIns=\"3100000\"";
        let shape = come(&word_in_a_box(RED_FILL, settings, TURNED));
        let (frame, turn) = the_words(&shape);
        assert_eq!((turn, shape.1), (270.0, false));
        // The word begins at the box's upper left corner, and is wider than high.
        let corner = the_words(&come(&word_in_a_box(RED_FILL, settings, ""))).0;
        let middle = (frame.x + frame.w / 2.0 - corner.x, frame.y + frame.h / 2.0 - corner.y);
        assert!(frame.w > frame.h && frame.w < corner.w / 4.0, "{frame:?} {corner:?}");
        assert!(
            (middle.0 - frame.w / 2.0).abs() < 4.0 && (middle.1 - frame.h / 2.0).abs() < 4.0,
            "{middle:?} {frame:?}"
        );
        // A margin below nothing is none.
        let below = |left: &str| {
            let settings = format!("wrap=\"none\" lIns=\"{left}\"");
            the_words(&come(&word_in_a_box(RED_FILL, &settings, TURNED)))
        };
        assert_eq!(below("-10000000000"), below("0"));
    }

    /// Where we don't know how the turned one looks, it stays as it lies and is marked.
    #[test]
    fn what_a_camera_turns_in_a_way_we_dont_know_stays_flat_and_is_marked() {
        let flat = |shapes: &str| {
            let read = come(shapes);
            assert!(read.1 && the_words(&read).1 % 180.0 == 0.0, "{shapes}");
        };
        let in_group = |place: &str, shape: &str| {
            let place = xfrm(0, 0, 9000000, 5000000).replace("<a:xfrm>", &format!("<a:xfrm {place}>"));
            let place = place
                .replace("</a:xfrm>", "<a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"9000000\" cy=\"5000000\"/></a:xfrm>");
            format!("<p:grpSp><p:nvGrpSpPr/><p:grpSpPr>{place}{RED_FILL}</p:grpSpPr>{shape}</p:grpSp>")
        };
        let words = word_in_a_box(RED_FILL, "wrap=\"none\"", TURNED);
        let whole = word_in_a_box(&format!("{RED_FILL}{TURNED}"), "", "");
        for shape in [&words, &whole] {
            flat(&in_group("flipH=\"1\"", shape));
            flat(&in_group("flipV=\"1\"", shape));
            let read = come(&in_group("", shape));
            assert_eq!((the_words(&read).1, read.1), (270.0, false));
        }
        flat(&in_group("", &word_in_a_box(&format!("<a:grpFill/>{TURNED}"), "", "")));
        let still = "<a:effectLst><a:outerShdw dist=\"25400\" rotWithShape=\"0\"><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst>";
        flat(&word_in_a_box(&format!("{RED_FILL}{still}{TURNED}"), "", ""));
        // Words that don't fit their box, which are drawn smaller.
        let many = words.replace("wrap=\"none\"", "").replace("Word", &"Many words ".repeat(60));
        flat(&many);
        // Its words' shadow stays where it is: turned, and marked.
        let cast = format!("<a:rPr sz=\"2000\">{still}</a:rPr>");
        let letters = word_in_a_box(&format!("{RED_FILL}{TURNED}"), "", "").replace("<a:rPr sz=\"2000\"/>", &cast);
        assert!(letters.contains("rotWithShape") && come(&letters).1);
        // Bent words.
        let bend = format!("<a:prstTxWarp prst=\"textArchUp\"/>{TURNED}");
        assert!(come(&word_in_a_box(RED_FILL, "", &bend)).1);
        // Two cameras: the shape's is followed, the words' is not, and the slide is marked.
        let both = come(&word_in_a_box(&format!("{RED_FILL}{TURNED}"), "", TURNED));
        assert_eq!((the_words(&both).1, both.1), (270.0, true));
    }

    /// A picture that takes its place from the layout has no turn of its own, but its camera's.
    #[test]
    fn a_picture_in_the_layouts_place_is_turned_by_its_camera() {
        let turn = |look: &str| {
            let picture = format!(
                "<p:pic><p:nvPicPr><p:cNvPr id=\"4\" name=\"P\"/><p:cNvPicPr/><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId2\"/></p:blipFill><p:spPr>{look}</p:spPr></p:pic>"
            );
            let slide = (String::new(), slide("", "", &picture), vec![("rId2", "image", "../media/image1.png")]);
            let deck = frame(&[slide], vec![("ppt/media/image1.png".to_owned(), picture_bytes())]);
            let read = super::super::read(&deck, "D.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let there = |object: &&Object| matches!(object.kind, ObjectKind::Image { .. });
            read.slides[0].objects.iter().find(there).expect("the picture is there").rotation.rem_euclid(360.0)
        };
        assert_eq!((turn(""), turn(TURNED)), (0.0, 270.0));
    }
}
