//! Shapes the file draws in three dimensions, which come in flat.

use super::*;

/// The line round a 3-D shape (`contourW`), for one that has no other: its width in EMU and its
/// colour.
pub(super) fn contour(chain: &[Node], colours: &Colours) -> Option<(f64, Rgba)> {
    let solid = chain.iter().find_map(|n| child(child(*n, "spPr")?, "sp3d"))?;
    let width = num(solid, "contourW").filter(|width| *width > 0.0)?;
    Some((width, child(solid, "contourClr").and_then(|colour| colours.inside(colour))?))
}

/// Whether what holds a scene (`scene3d`) is seen from a side, and so looks otherwise than flat.
pub(super) fn seen_from_a_side(holder: Node) -> bool {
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
}
