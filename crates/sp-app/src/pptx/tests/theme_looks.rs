use super::*;

/// A shape of this look on a slide whose theme has these formats.
fn themed(formats: &str, turns: &str, own: &str, style: &str) -> Object {
    let place = xfrm(1000000, 1000000, 4000000, 1000000).replace("<a:xfrm>", &format!("<a:xfrm {turns}>"));
    let shape = format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"S\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{place}\
         <a:prstGeom prst=\"rect\"/>{own}</p:spPr><p:style>{style}</p:style></p:sp>"
    );
    let deck = one_slide(&shape);
    let theme = unzip_all(&deck).into_iter().find(|(name, _)| name == "ppt/theme/theme1.xml").unwrap().1;
    let theme = String::from_utf8(theme).unwrap();
    let theme = theme.replace("<a:fmtScheme name=\"x\">", &format!("<a:fmtScheme name=\"x\">{formats}"));
    let deck = with_part(&deck, "ppt/theme/theme1.xml", &theme);
    let read = read(&deck, "F.pptx", 300, &mut numbered_saver(), &on).unwrap();
    assert!(read.check.is_empty(), "{:?}", read.check);
    read.slides[0].objects.iter().find(|object| object.name == "S").unwrap().clone()
}

/// PowerPoint's own shapes have a line a little darker than their colour: the theme's line says so.
#[test]
fn a_line_of_the_themes_has_the_colour_and_the_dashes_the_theme_makes_of_it() {
    let lines = "<a:lnStyleLst>\
        <a:ln w=\"9525\"><a:solidFill><a:schemeClr val=\"phClr\"><a:shade val=\"95000\"/><a:satMod val=\"105000\"/></a:schemeClr></a:solidFill><a:prstDash val=\"solid\"/></a:ln>\
        <a:ln w=\"25400\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:prstDash val=\"dash\"/></a:ln>\
        <a:ln w=\"25400\"><a:noFill/></a:ln></a:lnStyleLst>";
    let line = |idx: u32, own: &str| {
        let style = format!("<a:lnRef idx=\"{idx}\"><a:srgbClr val=\"4F81BD\"/></a:lnRef>");
        let object = themed(lines, "", own, &style);
        (object.stroke.map(|line| line.color), object.line_look.map_or(0, |look| look.dashes.len()))
    };
    // What PowerPoint makes of the blue of its theme of 2007.
    let (Some(made), 0) = line(1, "") else { panic!("a line") };
    let wanted = [0x4A, 0x7E, 0xBB];
    assert!([made.r, made.g, made.b].iter().zip(wanted).all(|(is, was)| is.abs_diff(was) <= 1), "{made:?}");
    let blue = Some(Rgba::rgb(0x4F, 0x81, 0xBD));
    assert_eq!(line(2, ""), (blue, 2));
    assert_eq!(line(2, "<a:ln><a:prstDash val=\"solid\"/></a:ln>"), (blue, 0), "the shape says it isn't dashed");
    assert_eq!(line(3, RED_FILL), (None, 0));
    let own = "<a:ln><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></a:ln>";
    assert_eq!(line(1, own).0, Some(Rgba::rgb(255, 0, 0)));
}

/// PowerPoint writes the colour alone where only the colour of a line was changed.
#[test]
fn a_line_that_says_its_colour_only_is_as_wide_as_its_styles() {
    let lines =
        "<a:lnStyleLst><a:ln w=\"6350\"/><a:ln w=\"25400\"/><a:ln w=\"38100\"><a:noFill/></a:ln><a:ln/></a:lnStyleLst>";
    let wide = |style: &str, width: &str| {
        let own = format!("<a:ln{width}><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></a:ln>");
        let line = themed(lines, "", &own, style).stroke.unwrap();
        assert_eq!(line.color, Rgba::rgb(255, 0, 0));
        line.width
    };
    let style = |idx: u32| format!("<a:lnRef idx=\"{idx}\"><a:srgbClr val=\"4F81BD\"/></a:lnRef>");
    let of = |width: u32| wide("", &format!(" w=\"{width}\""));
    assert_eq!([1, 2, 3].map(|idx| wide(&style(idx), "")), [6_350, 25_400, 38_100].map(of));
    // Its own width goes first, and without one anywhere it is three quarters of a point.
    assert_eq!(wide(&style(2), " w=\"12700\""), of(12_700));
    assert_eq!([wide("", ""), wide(&style(0), ""), wide(&style(4), ""), wide(&style(9), "")], [of(9_525); 4]);
}

/// Some gradient from black on the left to white, `more` about it.
fn run(angle: u32, scaled: bool, more: &str) -> String {
    format!(
        "<a:gradFill{more}><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"000000\"/></a:gs><a:gs pos=\"50000\">\
         <a:srgbClr val=\"404040\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"FFFFFF\"/></a:gs></a:gsLst>\
         <a:lin ang=\"{angle}\" scaled=\"{}\"/></a:gradFill>",
        u8::from(scaled)
    )
}

#[test]
fn a_gradient_of_the_themes_is_turned_to_the_box_as_the_shapes_own_is() {
    let style = "<a:fillRef idx=\"2\"><a:srgbClr val=\"FF0000\"/></a:fillRef>";
    for scaled in [true, false] {
        let gradient = run(2_700_000, scaled, "");
        let formats = format!("<a:fillStyleLst>{RED_FILL}{gradient}</a:fillStyleLst>");
        let theirs = themed(&formats, "", "", style).gradient.unwrap();
        let own = themed("", "", &gradient, "").gradient.unwrap();
        assert_eq!(theirs, own);
        assert_eq!(own.angle == 45.0, !scaled);
    }
}

/// One that doesn't turn with its shape runs over the slide as before: at the left it is black.
#[test]
fn a_gradient_that_stays_as_its_shape_turns_runs_the_same_way_over_the_slide() {
    // Where on the slide the gradient is black and where white, across and down from the middle.
    let ends = |turns: &str, more: &str| {
        let object = themed("", turns, &run(0, false, more), "");
        let gradient = object.gradient.unwrap();
        let (down, across) = gradient.angle.to_radians().sin_cos();
        let from = object.fill.unwrap().r;
        let way = if from < gradient.to.r { 1.0 } else { -1.0 };
        let (across, down) = (across * way, down * way);
        let across = if object.flip_h { -across } else { across };
        let (sin, cos) = object.rotation.to_radians().sin_cos();
        [(across * cos - down * sin).round(), (across * sin + down * cos).round()]
    };
    let stays = " rotWithShape=\"0\"";
    assert_eq!(ends("", stays), [1.0, 0.0]);
    for turns in ["rot=\"5400000\"", "rot=\"10800000\"", "flipH=\"1\""] {
        assert_eq!(ends(turns, stays), [1.0, 0.0], "{turns}");
        assert_ne!(ends(turns, " rotWithShape=\"1\""), [1.0, 0.0], "{turns}");
    }
    // One that isn't turned is as it was.
    assert_eq!(themed("", "", &run(0, false, stays), "").gradient, themed("", "", &run(0, false, ""), "").gradient);
}
