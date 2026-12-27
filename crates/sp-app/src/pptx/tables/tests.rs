use super::super::tests::*;
use super::*;

const ACCENT: Rgba = Rgba::rgb(0x4F, 0x81, 0xBD);
/// "Medium Style 2 - Accent 1", which a new table has.
const USUAL: &str = "<a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId>";

fn cell(attributes: &str, properties: &str, words: &str) -> String {
    let run = if words.is_empty() { String::new() } else { format!("<a:r><a:t>{words}</a:t></a:r>") };
    format!("<a:tc {attributes}><a:txBody><a:bodyPr/><a:p>{run}</a:p></a:txBody>{properties}</a:tc>")
}

fn plain(words: &[&str]) -> String {
    words.iter().map(|words| cell("", "", words)).collect()
}

/// A table at (1000000, 500000) in a frame this high, with columns a million wide.
fn framed(high: i64, asked: &str, id: &str, columns: usize, rows: &[(i64, String)]) -> String {
    let grid = "<a:gridCol w=\"1000000\"/>".repeat(columns);
    let rows: String = rows.iter().map(|(h, cells)| format!("<a:tr h=\"{h}\">{cells}</a:tr>")).collect();
    format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"5\" name=\"Prices\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>\
         <p:xfrm><a:off x=\"1000000\" y=\"500000\"/><a:ext cx=\"{}\" cy=\"{high}\"/></p:xfrm><a:graphic><a:graphicData uri=\"t\">\
         <a:tbl><a:tblPr {asked}>{id}</a:tblPr><a:tblGrid>{grid}</a:tblGrid>{rows}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>",
        columns * 1_000_000
    )
}

/// The same, as high as its rows say.
fn table(asked: &str, id: &str, columns: usize, rows: &[String]) -> String {
    let rows: Vec<(i64, String)> = rows.iter().map(|cells| (500_000, cells.clone())).collect();
    framed(500_000 * rows.len() as i64, asked, id, columns, &rows)
}

fn read_one(shapes: &str) -> (Slide, Vec<String>) {
    read_deck(&one_slide(shapes))
}

fn read_deck(deck: &[u8]) -> (Slide, Vec<String>) {
    let mut read = read(deck, "Deck.pptx", 300, &mut numbered_saver(), &on).unwrap();
    let check = read.check.pop().map(|(_, why)| why).unwrap_or_default();
    (read.slides.remove(0), check)
}

fn at<'a>(slide: &'a Slide, row: usize, column: usize) -> &'a Object {
    let name = format!("Prices, row {row}, column {column}");
    slide.objects.iter().find(|object| object.name == name).unwrap_or_else(|| panic!("no {name}"))
}

/// Each line's place in whole units, and its colour.
fn lines(slide: &Slide) -> Vec<([i32; 4], Rgba)> {
    let lines = slide.objects.iter().filter(|object| object.name.starts_with("Prices, line"));
    lines.map(|line| (whole(line), line.fill.unwrap())).collect()
}

fn whole(object: &Object) -> [i32; 4] {
    let place = object.frame.unwrap();
    [place.x, place.y, place.w, place.h].map(|side| side.round() as i32)
}

/// Whether lines go upright (as many as said) and across.
fn counted(slide: &Slide) -> (usize, usize) {
    let (flat, upright): (Vec<_>, Vec<_>) = lines(slide).into_iter().partition(|([_, _, w, h], _)| w > h);
    (flat.len(), upright.len())
}

#[test]
fn a_table_comes_in_as_boxes_of_words_with_its_borders_on_top() {
    let rows = [plain(&["Day", "Time"]), plain(&["Sunday", "10:00"]), plain(&["Friday", ""])];
    let (slide, check) = read_one(&table("firstRow=\"1\" bandRow=\"1\"", USUAL, 2, &rows));
    assert!(check.is_empty(), "{check:?}");
    // A million is 210 units, and half of one 105.
    let head = at(&slide, 1, 1);
    assert_eq!((whole(head), head.fill), ([210, 105, 210, 105], Some(ACCENT)));
    assert_eq!(whole(at(&slide, 2, 2)), [420, 210, 210, 105]);
    let (words, style) = text_of(head);
    assert_eq!((words, style.weight, style.fill), ("Day", Some(700), Some(Rgba::WHITE)));
    let (words, style) = text_of(at(&slide, 2, 1));
    assert_eq!((words, style.weight, style.fill), ("Sunday", Some(400), Some(Rgba::BLACK)));
    // Every other row, in the colours PowerPoint draws them in.
    assert_eq!(at(&slide, 2, 1).fill, Some(Rgba::rgb(0xD0, 0xD8, 0xE8)));
    assert_eq!(at(&slide, 3, 1).fill, Some(Rgba::rgb(0xE9, 0xED, 0xF4)));
    // A cell without words is its fill alone.
    assert!(matches!(at(&slide, 3, 2).kind, ObjectKind::Shape { .. }));
    // Four lines across and three upright, all after the words; the one under the header is thicker.
    assert_eq!(counted(&slide), (4, 3));
    assert_eq!(lines(&slide)[1].0[3], 8);
    assert!(slide.objects.iter().rev().take(7).all(|object| object.name.contains("line")));
    // The background, six cells, and the lines.
    assert_eq!(slide.objects.len(), 1 + 6 + 7);
}

#[test]
fn a_cell_over_others_takes_their_place_and_no_line_goes_through_it() {
    let rows = [
        cell("gridSpan=\"2\"", "", "Across") + &cell("hMerge=\"1\"", "", "Under") + &plain(&["One"]),
        cell("rowSpan=\"2\"", "", "Down") + &plain(&["Two", "Three"]),
        cell("vMerge=\"1\"", "", "") + &plain(&["Four", "Five"]),
    ];
    let (slide, check) = read_one(&table("", "", 3, &rows));
    // (Words under another cell aren't seen in PowerPoint either.)
    assert!(check.is_empty(), "{check:?}");
    assert_eq!(whole(at(&slide, 1, 1)), [210, 105, 420, 105]);
    assert_eq!(whole(at(&slide, 2, 1)), [210, 210, 210, 210]);
    assert_eq!(whole(at(&slide, 2, 2)), [420, 210, 210, 105]);
    assert_eq!(words_on(&slide), ["Across", "One", "Down", "Two", "Three", "Four", "Five"]);
    // The line under "Two" starts at the second column, the one beside it under the first row.
    let lines = lines(&slide);
    assert_eq!(lines.len(), 8);
    assert!(lines.iter().any(|(at, _)| *at == [419, 314, 423, 3]), "{lines:?}");
    assert!(lines.iter().any(|(at, _)| *at == [419, 210, 3, 210]), "{lines:?}");
}

#[test]
fn a_cell_that_only_says_how_far_it_goes_moves_the_next_ones_on() {
    let rows = [cell("rowSpan=\"2\"", "", "Down") + &plain(&["One"]), plain(&["Two"])];
    let (slide, check) = read_one(&table("", "", 2, &rows));
    assert!(check.is_empty(), "{check:?}");
    assert_eq!(text_of(at(&slide, 2, 2)).0, "Two");
    // One that is said to be part of another, with none there, keeps its words.
    let (slide, _) = read_one(&table("", "", 2, &[cell("hMerge=\"1\"", "", "Alone") + &plain(&["One"])]));
    assert_eq!(words_on(&slide), ["Alone", "One"]);
}

#[test]
fn what_a_cell_says_goes_before_the_style() {
    let red = "<a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill>";
    let properties = format!(
        "<a:tcPr marL=\"0\" marT=\"0\" marR=\"228600\" marB=\"0\" anchor=\"ctr\"><a:lnL w=\"25400\">{red}</a:lnL><a:lnT><a:noFill/></a:lnT>\
         <a:lnTlToBr w=\"12700\">{red}</a:lnTlToBr><a:solidFill><a:srgbClr val=\"00FF00\"/></a:solidFill></a:tcPr>"
    );
    let own = "<a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:rPr b=\"0\"><a:solidFill><a:srgbClr val=\"0000FF\"/></a:solidFill></a:rPr><a:t>Own</a:t></a:r></a:p></a:txBody>";
    let clear = cell("", "<a:tcPr><a:noFill/></a:tcPr>", "Clear");
    let (slide, _) = read_one(&table("firstRow=\"1\"", USUAL, 2, &[format!("{own}{properties}</a:tc>{clear}")]));
    let object = at(&slide, 1, 1);
    let (_, style) = text_of(object);
    assert_eq!(object.fill, Some(Rgba::rgb(0, 255, 0)));
    assert_eq!((style.weight, style.fill), (Some(400), Some(Rgba::rgb(0, 0, 255))));
    assert_eq!(
        (style.valign, style.margins.map(|m| m.map(f32::round))),
        (Some(VAlign::Middle), Some([0.0, 0.0, 48.0, 0.0]))
    );
    assert_eq!(at(&slide, 1, 2).fill, None);
    let lines = lines(&slide);
    let of = |colour| lines.iter().filter(|(_, c)| *c == colour).map(|(at, _)| *at).collect::<Vec<_>>();
    // Its left line and the one across it (turned: as long as it is from corner to corner).
    let (left, across) = (of(Rgba::rgb(255, 0, 0))[0], of(Rgba::rgb(255, 0, 0))[1]);
    assert_eq!((left[2], left[3], across[2]), (5, 105, 235));
    // None over it, and the style's over the cell beside it.
    let over: Vec<_> = of(Rgba::WHITE).into_iter().filter(|[_, y, w, h]| w > h && *y < 120).collect();
    assert!(over.len() == 1 && over[0][0] > 400, "{over:?}");
}

/// A deck with one table, and these styles of its own.
fn with_styles(shapes: &str, styles: &str) -> Vec<u8> {
    let mut parts = unzip_all(&one_slide(shapes));
    let links = parts.iter_mut().find(|(name, _)| name == "ppt/_rels/presentation.xml.rels").unwrap();
    let all = String::from_utf8(links.1.clone()).unwrap();
    let more =
        format!("<Relationship Id=\"rIdT\" Type=\"{REL}/tableStyles\" Target=\"tableStyles.xml\"/></Relationships>");
    links.1 = all.replace("</Relationships>", &more).into_bytes();
    parts.push(part("ppt/tableStyles.xml", &format!("<a:tblStyleLst {NS}>{styles}</a:tblStyleLst>")));
    zipped(&parts)
}

#[test]
fn a_table_has_the_files_own_style_or_a_built_in_one_or_plain_lines() {
    let rows = [plain(&["A", "B"]), plain(&["C", "D"])];
    let fill = |colour: &str| format!("<a:fill><a:solidFill><a:srgbClr val=\"{colour}\"/></a:solidFill></a:fill>");
    let ln = |side: &str, w: u32| {
        format!("<a:{side}><a:ln w=\"{w}\"><a:solidFill><a:srgbClr val=\"112233\"/></a:solidFill></a:ln></a:{side}>")
    };
    let own = format!(
        "<a:tblStyle styleId=\"{{00000000-0000-0000-0000-00000000000a}}\" styleName=\"Own\">\
         <a:wholeTbl><a:tcTxStyle i=\"on\"><a:font><a:latin typeface=\"Tahoma\"/></a:font><a:srgbClr val=\"445566\"/></a:tcTxStyle>\
         <a:tcStyle><a:tcBdr>{}{}</a:tcBdr>{}</a:tcStyle></a:wholeTbl>\
         <a:lastCol><a:tcTxStyle i=\"off\" b=\"on\"/><a:tcStyle><a:tcBdr/>{}</a:tcStyle></a:lastCol></a:tblStyle>",
        ln("top", 12700),
        ln("insideV", 25400),
        fill("AAAAAA"),
        fill("BBBBBB"),
    );
    let id = "<a:tableStyleId>{00000000-0000-0000-0000-00000000000A}</a:tableStyleId>";
    let (slide, _) = read_deck(&with_styles(&table("lastCol=\"1\"", id, 2, &rows), &own));
    let (_, words) = text_of(at(&slide, 2, 1));
    assert_eq!(at(&slide, 2, 1).fill, Some(Rgba::rgb(0xAA, 0xAA, 0xAA)));
    assert_eq!((words.font_family.as_deref(), words.italic), (Some("Tahoma"), Some(true)));
    let (_, words) = text_of(at(&slide, 1, 2));
    assert_eq!(at(&slide, 1, 2).fill, Some(Rgba::rgb(0xBB, 0xBB, 0xBB)));
    assert_eq!((words.italic, words.weight, words.fill), (Some(false), Some(700), Some(Rgba::rgb(0x44, 0x55, 0x66))));
    // The line over the table is over its first row only, and the one inside is between the columns.
    assert_eq!(counted(&slide), (1, 1));
    // No style, and one nobody knows: plain lines, as PowerPoint draws them.
    for id in ["", "<a:tableStyleId>{4C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId>"] {
        let (slide, check) = read_one(&table("firstRow=\"1\"", id, 2, &rows));
        assert!(check.is_empty() && at(&slide, 1, 1).fill.is_none());
        assert_eq!(counted(&slide), (3, 3));
        assert!(lines(&slide).iter().all(|(_, colour)| *colour == Rgba::BLACK));
    }
    // One said to have neither lines nor fills.
    let none = "<a:tableStyleId>{2D5ABB26-0587-4C30-8999-92F81FD0307C}</a:tableStyleId>";
    assert_eq!(counted(&read_one(&table("", none, 2, &rows)).0), (0, 0));
}

#[test]
fn a_background_shows_through_cells_that_have_no_fill() {
    let blue = "<a:solidFill><a:srgbClr val=\"0070C0\"/></a:solidFill>";
    let clear = cell("", "<a:tcPr><a:noFill/></a:tcPr>", "Clear");
    let (slide, _) = read_one(&table("", &format!("{blue}{USUAL}"), 2, &[clear + &plain(&["Filled"])]));
    let under = &slide.objects[1];
    assert_eq!((under.name.as_str(), whole(under)), ("Prices, background", [210, 105, 420, 105]));
    assert_eq!(under.fill, Some(Rgba::rgb(0, 0x70, 0xC0)));
    // Not where nothing of it is to be seen.
    let (slide, _) = read_one(&table("", &format!("{blue}{USUAL}"), 1, &[plain(&["Filled"])]));
    assert_eq!(slide.objects[1].name, "Prices, row 1, column 1");
}

#[test]
fn a_cell_filled_with_a_picture_shows_it_behind_its_words() {
    let filled = cell("", "<a:tcPr><a:blipFill><a:blip r:embed=\"rId2\"/></a:blipFill></a:tcPr>", "Over");
    let slides =
        [(String::new(), slide("", "", &table("", "", 1, &[filled])), vec![("rId2", "image", "../media/a.png")])];
    let (slide, check) = read_deck(&frame(&slides, vec![("ppt/media/a.png".to_owned(), picture_bytes())]));
    assert!(check.is_empty(), "{check:?}");
    assert!(matches!(slide.objects[1].kind, ObjectKind::Image { .. }));
    assert_eq!((whole(&slide.objects[1]), text_of(&slide.objects[2]).0), ([210, 105, 210, 105], "Over"));
}

#[test]
fn a_table_from_right_to_left_starts_at_the_right() {
    let grid = table("rtl=\"1\" firstCol=\"1\"", USUAL, 2, &[plain(&["First", "Second"])]).replacen(
        "<a:gridCol w=\"1000000\"/>",
        "<a:gridCol w=\"2000000\"/>",
        1,
    );
    let (slide, _) = read_one(&grid);
    assert_eq!((whole(at(&slide, 1, 1))[0], whole(at(&slide, 1, 1))[2]), (420, 420));
    assert_eq!(whole(at(&slide, 1, 2))[0], 210);
    assert_eq!(at(&slide, 1, 1).fill, Some(ACCENT));
    assert_eq!(counted(&slide), (2, 3));
}

#[test]
fn words_written_down_a_cells_side_are_turned_in_its_place() {
    for (way, turn, margins) in [
        ("vert", 90.0, [2.0, 3.0, 4.0, 1.0]),
        ("wordArtVert", 90.0, [2.0, 3.0, 4.0, 1.0]),
        ("vert270", 270.0, [4.0, 1.0, 2.0, 3.0]),
    ] {
        let properties = format!("<a:tcPr vert=\"{way}\" marL=\"4763\" marT=\"9525\" marR=\"14288\" marB=\"19050\"/>");
        let (slide, _) = read_one(&table("", USUAL, 1, &[cell("", &properties, "Up")]));
        let object = at(&slide, 1, 1);
        assert_eq!((object.rotation, whole(object)), (turn, [263, 53, 105, 210]), "{way}");
        assert_eq!(text_of(object).1.margins.map(|m| m.map(f32::round)), Some(margins), "{way}");
    }
}

#[test]
fn a_table_in_a_group_is_as_large_as_the_group_makes_it() {
    let inside = table("", USUAL, 2, &[plain(&["A", "B"])]);
    let group = format!(
        "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"9\" name=\"G\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm>\
         <a:off x=\"2000000\" y=\"1000000\"/><a:ext cx=\"4000000\" cy=\"1500000\"/><a:chOff x=\"1000000\" y=\"500000\"/><a:chExt cx=\"2000000\" cy=\"500000\"/>\
         </a:xfrm></p:grpSpPr>{inside}</p:grpSp>"
    );
    let (slide, check) = read_one(&group);
    assert!(check.is_empty(), "{check:?}");
    assert_eq!(whole(at(&slide, 1, 1)), [420, 210, 420, 315]);
    assert_eq!(whole(at(&slide, 1, 2)), [840, 210, 420, 315]);
}

#[test]
fn a_table_with_an_older_form_beside_it_comes_in_from_the_newer() {
    let table = table("", "", 1, &[plain(&["Newer"])]);
    let both = format!(
        "<mc:AlternateContent><mc:Choice Requires=\"a14\">{table}</mc:Choice><mc:Fallback><p:pic/></mc:Fallback></mc:AlternateContent>"
    );
    let (slide, check) = read_one(&both);
    assert_eq!((words_on(&slide), check.len()), (vec!["Newer"], 0));
}

#[test]
fn a_table_with_an_equation_in_a_cell_is_still_a_table() {
    let sum = "<a14:m xmlns:a14=\"a14\"><m:oMathPara xmlns:m=\"m\"><m:oMath><m:r><m:t>x=3</m:t></m:r></m:oMath></m:oMathPara></a14:m>";
    let with_sum = format!("<a:tc><a:txBody><a:bodyPr/><a:p>{sum}</a:p></a:txBody></a:tc>");
    let newer = table("", "", 2, &[plain(&["Sum"]) + &with_sum]);
    let as_letters = (vec!["Sum", "x=3"], vec!["an equation came in as plain letters".to_owned()]);
    let (slide, check) = read_one(&newer);
    assert_eq!((words_on(&slide), check), as_letters);
    let read_both = |older: &str| {
        let both = format!(
            "<mc:AlternateContent><mc:Choice Requires=\"a14\">{newer}</mc:Choice><mc:Fallback>{older}</mc:Fallback></mc:AlternateContent>"
        );
        let slides =
            [(String::new(), super::super::tests::slide("", "", &both), vec![("rId2", "image", "../media/a.png")])];
        read_deck(&frame(&slides, vec![("ppt/media/a.png".to_owned(), picture_bytes())]))
    };
    // A picture of the whole table beside it doesn't stand for its cells.
    let picture = "<p:pic><p:nvPicPr><p:cNvPr id=\"5\" name=\"P\"/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId2\"/></p:blipFill><p:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"9000\" cy=\"9000\"/></a:xfrm></p:spPr></p:pic>";
    let (slide, check) = read_both(picture);
    assert_eq!((words_on(&slide), check), as_letters);
    // As PowerPoint saves it: the same table, with a picture in the cell the equation is in.
    let pictured = cell("", "<a:tcPr><a:blipFill><a:blip r:embed=\"rId2\"/></a:blipFill></a:tcPr>", " ");
    let (slide, check) = read_both(&table("", "", 2, &[plain(&["Sum"]) + &pictured]));
    assert_eq!((words_on(&slide), check), (vec!["Sum"], vec!["an equation came in as its picture".to_owned()]));
    let shown = slide.objects.iter().find(|object| matches!(object.kind, ObjectKind::Image { .. })).unwrap();
    assert_eq!(whole(shown), [420, 105, 210, 105]);
}

#[test]
fn what_a_frame_has_more_goes_to_the_rows_whose_words_need_it() {
    let one = |row: usize, need: f32| (row..row + 1, need);
    // As high as said.
    assert_eq!(row_heights(&[50.0, 50.0], 100.0, &[one(0, 80.0)]), [50.0, 50.0]);
    // Higher, by just what one row needs; and by a little more or less than was measured.
    assert_eq!(row_heights(&[50.0, 50.0], 130.0, &[one(0, 20.0), one(1, 80.0)]), [50.0, 80.0]);
    assert_eq!(row_heights(&[50.0, 50.0], 140.0, &[one(1, 80.0)]), [50.0, 90.0]);
    assert_eq!(row_heights(&[50.0, 50.0], 120.0, &[one(0, 60.0), one(1, 80.0)])[0], 55.0);
    // Much higher than the words are: by what they need.
    assert_eq!(row_heights(&[50.0, 50.0], 500.0, &[one(1, 80.0)]), [50.0, 80.0]);
    // Nothing says why: the rows are right. No height at all: they share it.
    assert_eq!(row_heights(&[50.0, 50.0], 300.0, &[]), [50.0, 50.0]);
    assert_eq!(row_heights(&[0.0, 0.0], 300.0, &[]), [150.0, 150.0]);
    // A cell over two rows makes the last of them higher.
    assert_eq!(row_heights(&[50.0, 50.0], 130.0, &[(0..2, 130.0)]), [50.0, 80.0]);
}

#[test]
fn a_row_grows_when_its_words_need_much_more_than_the_file_gives_it() {
    let line = "<a:p><a:r><a:t>Line</a:t></a:r></a:p>";
    let tall = format!("<a:tc><a:txBody><a:bodyPr/>{}</a:txBody></a:tc>", line.repeat(8));
    let rows = [(500_000, tall), (500_000, plain(&["Below"]))];
    // As a program that lays nothing out writes it, and as PowerPoint does, with the height it came to.
    for high in [1_000_000, 2_800_000] {
        let (slide, _) = read_one(&framed(high, "", "", 1, &rows));
        let (first, below) = (whole(at(&slide, 1, 1)), whole(at(&slide, 2, 1)));
        // Eight lines of 18 points, with a fifth between them and the margins.
        assert!((478..488).contains(&first[3]), "{first:?}");
        assert_eq!((below[1], below[3]), (first[1] + first[3], 105));
        assert_eq!(text_of(at(&slide, 1, 1)).1.scaling, Some(Scaling::None));
    }
    // An empty cell is as high as the letters it is set to.
    let empty = "<a:tc><a:txBody><a:bodyPr/><a:p><a:endParaRPr sz=\"9600\"/></a:p></a:txBody></a:tc>".to_owned();
    let (slide, _) = read_one(&framed(2_000_000, "", USUAL, 1, &[(500_000, empty), (500_000, plain(&["Below"]))]));
    assert_eq!((whole(at(&slide, 1, 1))[3], whole(at(&slide, 2, 1))[3]), (315, 105));
}

#[test]
fn words_a_little_too_large_for_their_cell_are_made_smaller() {
    // One line of 18 points needs 365760 with its margins.
    let word = "<a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Bigger</a:t></a:r><a:r><a:rPr sz=\"900\"/><a:t> x</a:t></a:r></a:p></a:txBody></a:tc>";
    let rows = [(320_000, word.to_owned()), (320_000, plain(&["Below"]))];
    let (slide, _) = read_one(&framed(640_000, "", "", 1, &rows));
    let object = at(&slide, 1, 1);
    assert_eq!(whole(object)[3], 67);
    // (Not left to the drawing of them, which makes none smaller than 40 units.)
    let ObjectKind::Text { style, spans, .. } = &object.kind else { panic!("words") };
    let size = style.size.unwrap();
    assert!((38.4..40.0).contains(&size) && style.scaling == Some(Scaling::None), "{style:?}");
    assert_eq!(spans[0].style.size, Some(size / 2.0), "all by the same share");
}

#[test]
fn words_up_a_cells_side_are_made_smaller_and_the_row_stays() {
    let up = cell(
        "",
        "<a:tcPr vert=\"vert270\"/>",
        "Words written up the side of a cell, more than there is room for in it",
    );
    let (slide, _) = read_one(&table("", "", 1, &[up]));
    let object = at(&slide, 1, 1);
    assert_eq!(whole(object)[2..], [105, 210]);
    assert!(text_of(object).1.size.unwrap() < 47.0);
}

// ---- limits ------------------------------------------------------------------------------

#[test]
fn a_table_that_is_too_large_is_left_out_and_named() {
    let wide = table("", "", MOST_CELLS + 1, &[plain(&["Word"])]);
    let (read, held) = read_counted(&one_slide(&wide), MOST, &on);
    let read = read.unwrap();
    assert_eq!(read.check[0].1, ["a table couldn't come in", "some words couldn't come in"]);
    let without = read_counted(&one_slide(""), MOST, &on).1;
    assert_eq!((read.slides[0].objects.len(), held.shapes), (1, without.shapes + 1), "nothing was made for it");
    // Rows and columns that are few letters each and many cells together.
    let many = table("", "", 1_000, &vec![String::new(); 1_000]);
    assert_eq!(check_of(&one_slide(&many)), ["a table couldn't come in"]);
}

#[test]
fn the_places_of_all_tables_are_counted_before_they_are_made() {
    let hollow = table("", "", 100, &vec![String::new(); 100]);
    let deck = one_slide(&hollow.repeat(3));
    let (read, held) = read_counted(&deck, MOST, &on);
    assert!(read.is_ok());
    let without = read_counted(&one_slide(""), MOST, &on).1;
    assert_eq!(held.shapes, without.shapes + 3 * (1 + 10_000));
    let (refused, held) = read_counted(&deck, Amounts { shapes: 15_000, ..MOST }, &on);
    assert_eq!(refused.unwrap_err(), TOO_MUCH);
    assert_eq!(held.objects, 1, "it ends before the second one is made");
}

#[test]
fn cells_that_ask_for_a_billion_places_get_those_there_are() {
    let greedy = |words: &str| cell("gridSpan=\"1000000000\" rowSpan=\"1000000000\"", "", words);
    let (slide, check) = read_one(&table("", "", 3, &[plain(&["A"]) + &greedy("B"), plain(&["C"])]));
    assert!(check.is_empty(), "{check:?}");
    assert_eq!(whole(at(&slide, 1, 2)), [420, 105, 420, 210]);
    for odd in ["-5", "NaN", "inf", "1e999", "0", ""] {
        let odd = cell(&format!("gridSpan=\"{odd}\" rowSpan=\"{odd}\""), "", "A");
        assert_eq!(words_on(&read_one(&table("", "", 1, &[odd])).0), ["A"]);
    }
}

#[test]
fn the_work_for_cells_over_others_is_no_more_than_their_places() {
    // Each asks for everything to its right and below, and finds the row under it taken from the first.
    let (rows, cols) = (100, 100);
    let mut grid = Grid {
        rows,
        cols,
        cells: Vec::new(),
        of: vec![None; rows * cols],
        lines: vec![Default::default(); rows * cols],
    };
    grid.of[cols..].fill(Some(usize::MAX));
    for col in 0..cols {
        assert_eq!(grid.take((0, col), (rows, 1)), (0..1, col..col + 1));
        grid.of[col] = Some(col);
    }
    grid.of.fill(None);
    assert_eq!(grid.take((1, 1), (usize::MAX, usize::MAX)), (1..rows, 1..cols));
    assert_eq!(grid.of.iter().filter(|place| place.is_some()).count(), 99 * 99);
}

#[test]
fn odd_sizes_give_places_a_slide_can_have() {
    for odd in ["NaN", "inf", "-1e300", "1e308", "", "x"] {
        let odd = table("", USUAL, 2, &[plain(&["A", "B"])])
            .replace("w=\"1000000\"", &format!("w=\"{odd}\""))
            .replace("h=\"500000\"", &format!("h=\"{odd}\""));
        let (slide, _) = read_one(&odd);
        assert_eq!(words_on(&slide), ["A", "B"]);
        for place in slide.objects.iter().filter_map(|object| object.frame) {
            assert!([place.x, place.y, place.w, place.h].iter().all(|side| side.is_finite()), "{place:?}");
        }
    }
}

#[test]
fn a_table_within_a_cell_is_not_followed_but_named() {
    let inner = format!(
        "<a:tbl><a:tr><a:tc><a:txBody>{}</a:txBody></a:tc></a:tr></a:tbl>",
        "<a:p><a:r><a:t>Inner</a:t></a:r></a:p>"
    );
    let outer = format!("<a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Outer</a:t></a:r></a:p>{inner}</a:txBody></a:tc>");
    let (slide, check) = read_one(&table("", "", 1, &[outer]));
    assert_eq!((words_on(&slide), check), (vec!["Outer"], vec!["some words couldn't come in".to_owned()]));
}

#[test]
fn a_decks_styles_are_read_once_and_each_use_of_one_is_counted() {
    let junk = "<a:band2H/>".repeat(1_000);
    let style = format!("<a:tblStyle styleId=\"{{A}}\">{junk}</a:tblStyle>");
    let one = table("", "<a:tableStyleId>{A}</a:tableStyleId>", 1, &[plain(&["A"])]);
    let held = |tables: usize| read_counted(&with_styles(&one.repeat(tables), &style), MOST, &on).1;
    let (few, many) = (held(1), held(11));
    assert_eq!(few.kept, many.kept);
    assert!(many.again - few.again >= 10 * 1_000, "{few:?} {many:?}");
}

#[test]
fn measuring_words_ends_and_rows_then_stay_as_the_file_has_them() {
    let package = Package { xml: HashMap::new(), media: HashMap::new() };
    let counts = Counts::new(MOST, &on);
    let reader = Reader::new(&package, &counts);
    let long = "x".repeat(MOST_MEASURED / 2);
    assert!(reader.may_measure(&long));
    assert!(!reader.may_measure(&long));
    let mut object = Object::shape(Shape::Rectangle);
    object.kind = ObjectKind::Text { text: "Word".to_owned(), style: TextStyle::default(), spans: Vec::new() };
    assert!(reader.measured(&object, Scaling::None, |_, _| ()).is_none());
    assert!(reader.tables.measure.borrow().is_none(), "no typefaces are looked for");
}
