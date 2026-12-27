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

fn at(slide: &Slide, row: usize, column: usize) -> &Object {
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
    // A margin is on the side it is named for.
    let one = cell("", "<a:tcPr marL=\"0\" marR=\"228600\"/>", "One");
    let (slide, _) = read_one(&table("rtl=\"1\"", "", 1, &[one]));
    assert_eq!(text_of(at(&slide, 1, 1)).1.margins.map(|m| [m[0].round(), m[2].round()]), Some([0.0, 48.0]));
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

/// Whether all the words of a slide fit their boxes as they are drawn.
fn all_fit(slide: &Slide) -> bool {
    let mut fonts = sp_render::Fonts::new();
    !sp_render::measure_words(&mut fonts, slide, &sp_model::Theme::builtin(), &mut |_, words| words.overflow)
}

const SMALL: &str = "some words in a table came in very small";

#[test]
fn a_word_too_long_for_its_column_is_made_smaller_until_it_fits() {
    for (word, small) in
        [("Gemeinden", false), ("Donaudampfschifffahrtsgesellschaft", true), ("Достопримечательность", true)]
    {
        let (slide, check) = read_one(&table("", USUAL, 2, &[plain(&[word, "Beside"]), plain(&["Below", ""])]));
        let long = at(&slide, 1, 1);
        assert!(all_fit(&slide), "{word}: {:?}", text_of(long).1.size);
        assert_eq!((text_of(long).0, whole(long)), (word, [210, 105, 210, 105]), "the row stays");
        assert!(text_of(long).1.size < text_of(at(&slide, 1, 2)).1.size);
        assert_eq!(check, if small { vec![SMALL.to_owned()] } else { Vec::new() }, "{word}");
    }
    // With other words, which then need a higher row all the same.
    let more = format!("Gottesdienst{}", " um zehn Uhr".repeat(20));
    let (mut slide, _) = read_one(&table("", USUAL, 1, &[plain(&[&more])]));
    assert!(whole(at(&slide, 1, 1))[3] > 300, "{:?}", whole(at(&slide, 1, 1)));
    // (Its place is in whole units, so it may be half of one lower than the words.)
    slide.objects.iter_mut().filter_map(|object| object.frame.as_mut()).for_each(|frame| frame.h += 1.0);
    assert!(all_fit(&slide));
}

#[test]
fn long_words_up_a_cells_side_fit_it_too() {
    let up = cell("", "<a:tcPr vert=\"vert270\"/>", "Donaudampfschifffahrtsgesellschaft");
    let (slide, check) = read_one(&table("", USUAL, 1, &[up]));
    assert!(all_fit(&slide));
    assert_eq!((whole(at(&slide, 1, 1)), check), ([263, 53, 105, 210], vec![SMALL.to_owned()]));
}

#[test]
fn words_no_more_can_be_measured_of_still_fit_their_cells() {
    let deck =
        one_slide(&table("", USUAL, 2, &[plain(&["Donaudampfschifffahrtsgesellschaft", &"Many words ".repeat(9)])]));
    let (read, held) = read_counted(&deck, Amounts { measured: 0, ..MOST }, &on);
    let read = read.unwrap();
    assert!(held.measured > 0 && all_fit(&read.slides[0]));
    assert_eq!(whole(at(&read.slides[0], 1, 1))[3], 105);
    assert_eq!(read.check[0].1, [SMALL]);
    // Words with room enough keep their size.
    let (read, _) =
        read_counted(&one_slide(&table("", "", 1, &[plain(&["Day"])])), Amounts { measured: 0, ..MOST }, &on);
    let read = read.unwrap();
    assert_eq!(text_of(at(&read.slides[0], 1, 1)).1.size.map(f32::round), Some(48.0));
}

#[test]
fn a_size_no_letters_have_gives_heights_a_slide_can_have() {
    for odd in ["1e60", "-1e60", "1e300", "0"] {
        let words = format!(
            "<a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:rPr sz=\"{odd}\"/><a:t>Word</a:t></a:r></a:p></a:txBody></a:tc>"
        );
        let empty = format!("<a:tc><a:txBody><a:bodyPr/><a:p><a:endParaRPr sz=\"{odd}\"/></a:p></a:txBody></a:tc>");
        let (slide, _) = read_one(&framed(2_000_000, "", USUAL, 1, &[(500_000, words), (500_000, empty)]));
        assert_eq!(words_on(&slide), ["Word"], "{odd}");
        assert!(text_of(at(&slide, 1, 1)).1.size.unwrap().is_finite(), "{odd}");
        assert!(slide.objects.iter().filter_map(|o| o.frame).all(|f| f.h.is_finite() && f.y.is_finite()), "{odd}");
    }
}

/// The same deck, its theme with these fills and lines among its styles.
fn with_theme(deck: &[u8], lists: &str) -> Vec<u8> {
    let mut parts = unzip_all(deck);
    let theme = parts.iter_mut().find(|(name, _)| name == "ppt/theme/theme1.xml").unwrap();
    let written = String::from_utf8(theme.1.clone()).unwrap();
    let start = "<a:fmtScheme name=\"x\">";
    assert!(written.contains(start));
    theme.1 = written.replace(start, &format!("{start}{lists}")).into_bytes();
    zipped(&parts)
}

#[test]
fn a_style_takes_the_themes_own_lines_and_fills() {
    // "Light Style 2 - Accent 1": the theme's first line around it, and its first fill in the first row.
    let id = "<a:tableStyleId>{69012ECD-51FC-41F1-AA8D-1B2483CD663E}</a:tableStyleId>";
    let table = table("firstRow=\"1\"", id, 1, &[plain(&["Head"]), plain(&["Body"])]);
    let theme = "<a:fillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"><a:satMod val=\"50000\"/></a:schemeClr></a:solidFill></a:fillStyleLst>\
                 <a:lnStyleLst><a:ln w=\"50800\"/><a:ln w=\"12700\"/></a:lnStyleLst>";
    let (slide, _) = read_deck(&with_theme(&one_slide(&table), theme));
    // The accent with half its strength of colour.
    let fill = at(&slide, 1, 1).fill.unwrap();
    let near = |is: u8, wanted: u8| is.abs_diff(wanted) <= 1;
    assert!(near(fill.r, 0x6B) && near(fill.g, 0x84) && near(fill.b, 0xA2), "{fill:?}");
    assert_eq!(at(&slide, 2, 1).fill, None);
    let lines = lines(&slide);
    assert_eq!(lines.len(), 4);
    assert!(lines.iter().all(|([_, _, w, h], colour)| (*w.min(h), *colour) == (11, ACCENT)), "{lines:?}");
}

#[test]
fn a_theme_line_that_says_no_width_keeps_its_place_and_none_is_endless() {
    let theme = |lines: &str| {
        let written = format!("<theme><lnStyleLst>{lines}</lnStyleLst></theme>");
        read_theme(&parse(&written).unwrap()).lines
    };
    assert_eq!(theme("<ln/><ln w=\"25400\"/><ln w=\"1e11\"/><ln w=\"-5\"/>"), [9_525.0, 25_400.0, 1e8, 0.0]);
    // Past all numbers it says no width.
    assert_eq!(theme("<ln w=\"1e60\"/><ln w=\"25400\"/>"), [9_525.0, 25_400.0]);
}

#[test]
fn the_last_row_other_columns_and_corners_have_the_look_the_style_gives_them() {
    let rows = |count: usize| (0..count).map(|_| plain(&["A", "B", "C"])).collect::<Vec<_>>();
    let (slide, _) = read_one(&table("firstRow=\"1\" lastRow=\"1\" bandCol=\"1\"", USUAL, 3, &rows(4)));
    let fill = |row, column| at(&slide, row, column).fill.unwrap();
    let (dark, light) = (Rgba::rgb(0xD0, 0xD8, 0xE8), Rgba::rgb(0xE9, 0xED, 0xF4));
    assert_eq!([fill(2, 1), fill(2, 2), fill(2, 3), fill(3, 1)], [dark, light, dark, dark]);
    assert_eq!((fill(4, 2), text_of(at(&slide, 4, 2)).1.weight), (ACCENT, Some(700)));
    // "Medium Style 3 - Accent 1": the words of the last row's corners are black, not white like those
    // of the columns they are in.
    let id = "<a:tableStyleId>{6E25E649-3F16-4E02-A733-19D2CDBF48F0}</a:tableStyleId>";
    let asked = "firstRow=\"1\" lastRow=\"1\" firstCol=\"1\" lastCol=\"1\"";
    let (slide, _) = read_one(&table(asked, id, 3, &rows(3)));
    let words = |row, column| text_of(at(&slide, row, column)).1.fill.unwrap();
    assert_eq!([words(2, 1), words(2, 3), words(1, 1)], [Rgba::WHITE; 3]);
    assert_eq!([words(3, 1), words(3, 3)], [Rgba::BLACK; 2]);
    // Each corner has its own.
    let corner = |name: &str, colour: &str| {
        format!(
            "<a:{name}><a:tcStyle><a:fill><a:solidFill><a:srgbClr val=\"{colour}\"/></a:solidFill></a:fill></a:tcStyle></a:{name}>"
        )
    };
    let own = [("nwCell", "010000"), ("neCell", "020000"), ("swCell", "030000"), ("seCell", "040000")];
    let own: String = own.iter().map(|(name, colour)| corner(name, colour)).collect();
    let own = format!("<a:tblStyle styleId=\"{{A}}\">{own}</a:tblStyle>");
    let table = table(asked, "<a:tableStyleId>{A}</a:tableStyleId>", 3, &rows(3));
    let (slide, _) = read_deck(&with_styles(&table, &own));
    let red = |row, column| at(&slide, row, column).fill.map(|fill| fill.r);
    assert_eq!([red(1, 1), red(1, 3), red(3, 1), red(3, 3), red(2, 2)], [Some(1), Some(2), Some(3), Some(4), None]);
}

#[test]
fn a_styles_picture_is_one_of_the_links_of_the_part_it_is_in() {
    let picture = |path: &str| (path.to_owned(), picture_bytes());
    let links = |target: &str| {
        format!("<Relationships><Relationship Id=\"rId7\" Type=\"{REL}/image\" Target=\"{target}\"/></Relationships>")
    };
    let pictured = format!("<a:blipFill><a:blip xmlns:r=\"{R_NS}\" r:embed=\"rId7\"/></a:blipFill>");
    // The file's own style.
    let own = format!(
        "<a:tblStyle styleId=\"{{A}}\"><a:wholeTbl><a:tcStyle><a:fill>{pictured}</a:fill></a:tcStyle></a:wholeTbl></a:tblStyle>"
    );
    let one = table("", "<a:tableStyleId>{A}</a:tableStyleId>", 1, &[plain(&["A"])]);
    let mut parts = unzip_all(&with_styles(&one, &own));
    parts.push(part("ppt/_rels/tableStyles.xml.rels", &links("media/a.png")));
    parts.push(picture("ppt/media/a.png"));
    let (slide, check) = read_deck(&zipped(&parts));
    assert!(check.is_empty(), "{check:?}");
    assert!(matches!(slide.objects[1].kind, ObjectKind::Image { .. }));
    // One of the theme's, in the first row of "Light Style 2 - Accent 1".
    let id = "<a:tableStyleId>{69012ECD-51FC-41F1-AA8D-1B2483CD663E}</a:tableStyleId>";
    let one = table("firstRow=\"1\"", id, 1, &[plain(&["A"])]);
    let deck = with_theme(&one_slide(&one), &format!("<a:fillStyleLst>{pictured}</a:fillStyleLst>"));
    let mut parts = unzip_all(&deck);
    parts.push(part("ppt/theme/_rels/theme1.xml.rels", &links("../media/a.png")));
    parts.push(picture("ppt/media/a.png"));
    let (slide, check) = read_deck(&zipped(&parts));
    assert!(check.is_empty(), "{check:?}");
    assert!(matches!(slide.objects[1].kind, ObjectKind::Image { .. }));
}

#[test]
fn words_an_older_table_hides_do_not_stand_for_others_that_are_missing() {
    let sum = "<a14:m xmlns:a14=\"a14\"><m:oMathPara xmlns:m=\"m\"><m:oMath><m:r><m:t>x=3</m:t></m:r></m:oMath></m:oMathPara></a14:m>";
    let with_sum = format!("<a:tc><a:txBody><a:bodyPr/><a:p>{sum}</a:p></a:txBody></a:tc>");
    let pictured = cell("", "<a:tcPr><a:blipFill><a:blip r:embed=\"rId2\"/></a:blipFill></a:tcPr>", " ");
    let form = |last: &str| {
        let hidden = cell("gridSpan=\"2\"", "", "Across") + &cell("hMerge=\"1\"", "", "Inner");
        table("", "", 2, &[hidden, plain(&["Sum"]) + last])
    };
    let both = format!(
        "<mc:AlternateContent><mc:Choice Requires=\"a14\">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
        form(&with_sum),
        form(&pictured)
    );
    let read_all = |shapes: &str| {
        let slides = [(String::new(), slide("", "", shapes), vec![("rId2", "image", "../media/a.png")])];
        read_deck(&frame(&slides, vec![("ppt/media/a.png".to_owned(), picture_bytes())]))
    };
    let as_picture = "an equation came in as its picture";
    let (slide, check) = read_all(&both);
    assert_eq!((words_on(&slide), check), (vec!["Across", "Sum"], vec![as_picture.to_owned()]));
    // The same word is missing elsewhere on the slide: it is in a table within a cell.
    let inner = "<a:tbl><a:tr><a:tc><a:txBody><a:p><a:r><a:t>Inner</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl>";
    let outer = format!("<a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Outer</a:t></a:r></a:p>{inner}</a:txBody></a:tc>");
    let (_, check) = read_all(&(both + &table("", "", 1, &[outer])));
    assert_eq!(check, [as_picture, "some words couldn't come in"]);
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
fn a_style_is_read_once_for_all_the_tables_of_a_slide() {
    let junk = "<a:band2H/>".repeat(1_000);
    let style = format!("<a:tblStyle styleId=\"{{A}}\">{junk}</a:tblStyle>");
    let one = table("", "<a:tableStyleId>{A}</a:tableStyleId>", 1, &[plain(&["A"])]);
    let held = |tables: usize| read_counted(&with_styles(&one.repeat(tables), &style), MOST, &on).1;
    let (few, many) = (held(1), held(11));
    assert_eq!(few.kept, many.kept);
    // (Each cell looks a few levels of its words' look up again.)
    assert!(many.again - few.again < 100, "{few:?} {many:?}");
    let without = read_counted(&with_styles("", &style), MOST, &on).1;
    assert!(few.again - without.again >= 1_000, "{few:?} {without:?}");
    // And a built-in one.
    let one = table("", USUAL, 1, &[plain(&["A"])]);
    let again = |tables: usize| read_counted(&one_slide(&one.repeat(tables)), MOST, &on).1.again;
    let style = parse(&table_styles::built_in(&USUAL[16..54]).unwrap()).unwrap().descendants().len();
    assert!(again(1) - again(0) >= style && again(11) - again(1) < 2 * style, "{style}");
}

#[test]
fn measuring_words_ends_and_rows_then_stay_as_the_file_has_them() {
    let package = Package { xml: HashMap::new(), media: HashMap::new() };
    let counts = Counts::new(MOST, &on);
    let reader = Reader::new(&package, &counts);
    let long = "x".repeat(MOST.measured / 2);
    assert!(reader.may_measure(&long));
    assert!(!reader.may_measure(&long));
    let mut object = Object::shape(Shape::Rectangle);
    object.kind = ObjectKind::Text {
        text: "Word".to_owned(),
        style: TextStyle::default(),
        spans: Vec::new(),
        paragraphs: Vec::new(),
    };
    assert!(reader.measured(&object, Scaling::None, |_, _| ()).is_none());
    assert!(reader.tables.measure.borrow().is_none(), "no typefaces are looked for");
}

#[test]
fn a_long_id_in_a_style_is_not_kept_for_each_cell() {
    let long = "x".repeat(1_000_000);
    let own = format!(
        "<a:tblStyle styleId=\"{{A}}\"><a:wholeTbl><a:tcStyle><a:fill><a:blipFill><a:blip r:embed=\"{long}\"/></a:blipFill></a:fill></a:tcStyle></a:wholeTbl></a:tblStyle>"
    );
    let rows = vec![cell("", "", "").repeat(100); 100];
    let table = table("", "<a:tableStyleId>{A}</a:tableStyleId>", 100, &rows);
    let deck = with_styles(&table, &own);
    let (slide, check) = read_deck(&deck);
    assert_eq!((slide.objects.len(), check), (1, vec!["a picture couldn't be read".to_owned()]));
}

#[test]
fn a_picture_with_an_endless_path_is_not_kept_for_each_cell() {
    let pictured = |long: usize| {
        let path = format!("media/{}.png", "a".repeat(long));
        let own = "<a:tcPr><a:blipFill><a:blip r:embed=\"rId7\"/></a:blipFill></a:tcPr>";
        let mut parts = unzip_all(&one_slide(&table("", "", 1, &[cell("", own, "A")])));
        let link = format!("<Relationship Id=\"rId7\" Type=\"{REL}/image\" Target=\"../{path}\"/></Relationships>");
        let links = parts.iter_mut().find(|(name, _)| name == "ppt/slides/_rels/slide1.xml.rels").unwrap();
        links.1 = String::from_utf8(links.1.clone()).unwrap().replace("</Relationships>", &link).into_bytes();
        parts.push((format!("ppt/{path}"), picture_bytes()));
        read_deck(&zipped(&parts)).1
    };
    assert!(pictured(10).is_empty(), "{:?}", pictured(10));
    assert_eq!(pictured(2_000), ["a picture couldn't be read"]);
}

#[test]
fn stopping_ends_the_reading_within_a_table() {
    let deck = one_slide(&table("", USUAL, 20, &vec![plain(&["Several words that take more lines"; 20]); 20]));
    let asked = Cell::new(0);
    let (read, whole) = read_counted(&deck, MOST, &|| {
        asked.set(asked.get() + 1);
        false
    });
    assert!(read.is_ok());
    let half = asked.get() / 2;
    asked.set(0);
    let (stopped, held) = read_counted(&deck, MOST, &|| {
        asked.set(asked.get() + 1);
        asked.get() > half
    });
    assert_eq!(stopped.unwrap_err(), "Stopped: nothing came in from Deck.pptx.");
    assert_eq!(asked.get(), half + 1, "it ends the first time it is told to");
    assert!(held.measured > 0 && held.measured < whole.measured, "while its words are measured: {held:?}");
}

/// Where a cell's words stand is said of the cell, not of its words.
#[test]
fn empty_lines_under_a_cells_words_move_them_up_from_its_middle_and_bottom() {
    let words = |anchor: &str| {
        let two = format!("<a:tcPr{anchor}/>");
        let cell = cell("", &two, "Grace").replace("</a:p></a:txBody>", "</a:p><a:p/><a:p/></a:txBody>");
        let (slide, _) = read_one(&table("", "", 1, &[cell]));
        text_of(at(&slide, 1, 1)).0.to_owned()
    };
    assert_eq!(words(""), "Grace");
    assert_eq!(words(" anchor=\"ctr\""), "Grace\n\n");
    assert_eq!(words(" anchor=\"b\""), "Grace\n\n");
}
