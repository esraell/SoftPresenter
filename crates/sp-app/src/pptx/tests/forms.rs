//! A deck's named forms (`a:prstGeom`) through the whole reading: where their words stand, and what
//! is said of them.

use super::*;

/// What becomes of a shape of this form, 3 by 1 cm and red, with words in it.
fn come(form: &str, set: &str, place: &str, group: bool) -> Read {
    let shape = format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Flag\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>\
         <a:xfrm {place}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"3000000\" cy=\"1000000\"/></a:xfrm>\
         <a:prstGeom prst=\"{form}\"><a:avLst>{set}</a:avLst></a:prstGeom>{RED_FILL}</p:spPr>\
         <p:txBody><a:bodyPr lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"/><a:p><a:r><a:t>Grace</a:t></a:r></a:p></p:txBody></p:sp>"
    );
    let grouped = format!(
        "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"9\" name=\"Group\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>\
         <a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"6000000\" cy=\"4000000\"/><a:chOff x=\"0\" y=\"0\"/>\
         <a:chExt cx=\"3000000\" cy=\"1000000\"/></a:xfrm></p:grpSpPr>{shape}</p:grpSp>"
    );
    read_counted(&one_slide(if group { &grouped } else { &shape }), MOST, &on).0.unwrap()
}

/// How far in the words stand from each side of the shape, as shares of its width and height.
fn sides(read: &Read) -> [f32; 4] {
    let words = read.slides[0].objects.iter().find(|object| matches!(object.kind, ObjectKind::Text { .. })).unwrap();
    let ([left, top, right, bottom], rect) = (text_of(words).1.margins.unwrap(), words.frame.unwrap());
    [left / rect.w, top / rect.h, right / rect.w, bottom / rect.h]
}

fn near(found: [f32; 4], expected: [f32; 4]) {
    let near = found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-3);
    assert!(near, "{found:?}, not {expected:?}");
}

#[test]
fn words_stand_where_their_form_has_them() {
    // Half the head of an arrow box is left free at its tip.
    let plate = |place: &str, group: bool| sides(&come("homePlate", "", place, group));
    near(plate("", false), [0.0, 0.0, 1.0 / 12.0, 0.0]);
    near(plate("", true), [0.0, 0.0, 1.0 / 12.0, 0.0]);
    near(plate("flipH=\"1\"", false), [1.0 / 12.0, 0.0, 0.0, 0.0]);
    // (Its words are turned with it, so that their right is at its left.)
    near(plate("flipV=\"1\"", false), [1.0 / 12.0, 0.0, 0.0, 0.0]);
    near(plate("flipH=\"1\" flipV=\"1\"", false), [0.0, 0.0, 1.0 / 12.0, 0.0]);
    near(sides(&come("foldedCorner", "", "flipV=\"1\"", false)), [0.0, 0.0, 0.0, 0.166_67]);
    // A box has them all over.
    near(sides(&come("rect", "", "", false)), [0.0; 4]);
}

#[test]
fn a_shape_on_its_side_is_stretched_by_its_group_the_other_way() {
    // The group is twice as wide and four times as high as what it holds.
    let frame = |place: &str| {
        let read = come("homePlate", "", place, true);
        read.slides[0].objects.iter().find(|object| object.outline.is_some()).unwrap().frame.unwrap()
    };
    let (upright, side) = (frame("rot=\"1200000\""), frame("rot=\"4800000\""));
    near([upright.w / upright.h, side.w / side.h, side.w / upright.w, side.h / upright.h], [1.5, 6.0, 2.0, 0.5]);
    let middle = |of: SlideRect| [of.x + of.w / 2.0, of.y + of.h / 2.0, 0.0, 0.0];
    near(middle(upright), middle(side));
}

#[test]
fn a_solid_shape_drawn_flat_is_named() {
    let said = |look: &str| {
        let solid = format!("</a:avLst></a:prstGeom>{look}<a:prstGeom prst=\"rect\"><a:avLst>");
        come("homePlate", &solid, "", false).check.into_iter().flat_map(|(_, said)| said).collect::<Vec<_>>()
    };
    let camera = |view: &str| format!("<a:scene3d><a:camera {view}</a:scene3d>");
    let turn = "<a:rot lat=\"0\" lon=\"0\" rev=\"5400000\"/></a:camera>";
    // (One turned as it lies is drawn so.)
    for flat in
        [String::new(), camera("prst=\"orthographicFront\"/>"), camera(&format!("prst=\"orthographicFront\">{turn}"))]
    {
        assert!(said(&flat).is_empty(), "{flat}");
    }
    for turned in [
        camera("prst=\"isometricRightUp\"/>"),
        camera(&format!("prst=\"isometricRightUp\">{turn}")),
        camera("prst=\"orthographicFront\"><a:rot lat=\"600000\" lon=\"0\" rev=\"5400000\"/></a:camera>"),
    ] {
        assert_eq!(said(&turned), ["a 3-D shape came in flat"], "{turned}");
    }
    for solid in [
        "<a:sp3d extrusionH=\"457200\"/>".to_owned(),
        "<a:effectLst><a:innerShdw blurRad=\"114300\"/></a:effectLst>".to_owned(),
    ] {
        assert_eq!(said(&solid), ["a shape may look a little different"], "{solid}");
    }
}

#[test]
fn a_form_we_are_not_sure_of_is_drawn_and_named() {
    let said = |form: &str, set: &str| -> Vec<String> {
        come(form, set, "", false).check.into_iter().flat_map(|(_, said)| said).collect()
    };
    assert!(said("chevron", "").is_empty() && said("wedgeRoundRectCallout", "").is_empty());
    let read = come("sun", "", "", false);
    assert_eq!(said("sun", ""), ["a shape may look a little different"]);
    assert!(read.slides[0].objects.iter().any(|object| object.outline.is_some()));
    // One we don't have, and a number we don't know.
    assert_eq!(said("swooshArrow", ""), ["a shape couldn't be drawn"]);
    assert_eq!(said("chevron", "<a:gd name=\"adj9\" fmla=\"val 5\"/>"), ["a shape couldn't be drawn"]);
}
