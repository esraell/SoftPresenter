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
/// is only turned as it lies we draw so, but for a group.)
pub(super) fn seen_from_a_side(holder: Node) -> bool {
    if turned_by_camera(holder) != 0.0 {
        return is(holder, "grpSpPr");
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
/// clockwise: `rev` counts the other way. 0 when it is seen from a side.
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
    (360.0 - by("rev") / 60_000.0) as f32
}

impl SlideCx<'_, '_> {
    /// Marks a slide with a shape, a picture, a group or words seen from a side.
    pub(super) fn flag_turned_in_depth(&mut self, shape: Node) {
        let own = child(shape, "spPr").or_else(|| child(shape, "grpSpPr"));
        let words = child(shape, "txBody").and_then(|body| child(body, "bodyPr")).filter(|_| has_words(shape));
        if [own, words].into_iter().flatten().any(seen_from_a_side) {
            self.flag(t("notices.pptx.three_d_flat", "a 3-D shape came in flat"));
        }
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

    /// It turns the finished shape: a gradient that stays as it is when the shape is turned goes with it.
    /// And words with a margin wider than their box stay where they were.
    #[test]
    fn a_camera_turns_a_shapes_colours_and_leaves_its_words_in_their_place() {
        let scene = "<a:scene3d><a:camera prst=\"orthographicFront\"><a:rot lat=\"0\" lon=\"0\" rev=\"5400000\"/></a:camera></a:scene3d>";
        let come = |look: &str, words: &str| {
            let look = format!("{}<a:prstGeom prst=\"rect\"/>{look}", xfrm(2000000, 1000000, 3000000, 1000000));
            let shape = text_shape("Box", "", &look, "<a:p><a:r><a:rPr sz=\"2000\"/><a:t>Word</a:t></a:r></a:p>");
            let body = format!("<a:bodyPr wrap=\"none\" anchor=\"t\" lIns=\"0\" rIns=\"2900000\">{words}</a:bodyPr>");
            let deck = one_slide(&shape.replace("<a:bodyPr/>", &body));
            super::super::read(&deck, "D.pptx", 300, &mut numbered_saver(), &on).unwrap().slides[0].objects.clone()
        };
        let stops = "<a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"FFFF00\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"0000FF\"/></a:gs></a:gsLst>";
        let fill = format!("<a:gradFill rotWithShape=\"0\">{stops}<a:lin ang=\"0\" scaled=\"0\"/></a:gradFill>");
        let own = |objects: Vec<Object>| {
            objects.into_iter().find_map(|o| Some((o.fill?, o.gradient?))).expect("the shape has its gradient")
        };
        assert_eq!(own(come(&format!("{fill}{scene}"), "")), own(come(&fill, "")));
        let words = |objects: Vec<Object>| {
            let words = objects.into_iter().find(|o| matches!(o.kind, ObjectKind::Text { .. })).unwrap();
            let frame = words.frame.unwrap();
            (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0, frame.w)
        };
        let (turned, plain) = (words(come("", scene)), words(come("", "")));
        // The word stands at the box's upper left, and stays there: turned, its box goes up from it.
        let left = plain.0 - plain.2 / 2.0;
        assert!((left - 5.0..left + 120.0).contains(&turned.0) && turned.1 < plain.1 + 60.0, "{turned:?} {plain:?}");
    }
}
