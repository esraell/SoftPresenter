//! A made-up deck with a slide for each thing a `.pptx` can hold, and what becomes of each when it
//! is read. Every slide has words of its own that say what they are in, so a word that is missing
//! names its feature. Each case says what happens to it today ([`Came`]): a change of the reader
//! that brings something in, marks it, or loses it, has to say so here.
//!
//! `SP_WRITE_EVERYTHING_PPTX=<folder>` writes the decks as files; `the_table_of_everything` prints
//! the whole table.

use std::path::Path;

use super::*;

/// What became of one feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Came {
    /// It is all there, and right.
    In,
    /// Something is missing or different, and the slide (or a notice) says so.
    Marked,
    /// Something is missing and nothing says so.
    Lost,
    /// It is there, but looks or reads differently, and nothing says so.
    Wrong,
}

/// What is wrong with a slide, as a look at it found.
enum Bad {
    Lost(&'static str),
    Wrong(&'static str),
}
use Bad::{Lost, Wrong};

type Look = fn(&Seen) -> Result<(), Bad>;

/// A slide as it came in.
struct Seen<'a> {
    slide: &'a Slide,
    folder: &'a Path,
}

impl Seen<'_> {
    /// The slide's words, but for the caption that names the feature.
    fn words(&self) -> String {
        self.slide
            .objects
            .iter()
            .filter(|o| o.name != "Caption")
            .filter_map(|o| match &o.kind {
                ObjectKind::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn with(&self, word: &str) -> Option<&Object> {
        self.slide.objects.iter().find(|o| matches!(&o.kind, ObjectKind::Text { text, .. } if text.contains(word)))
    }

    fn style(&self, word: &str) -> Option<&TextStyle> {
        self.with(word).map(|o| text_of(o).1)
    }

    /// What the line with this word sets over its box, with the box's own look and its mark.
    fn line(&self, word: &str) -> Option<(ParagraphStyle, &TextStyle, Option<String>)> {
        let object = self.with(word)?;
        let (text, style) = text_of(object);
        let at = text.split('\n').position(|line| line.contains(word))?;
        let marks = sp_model::paragraphs::marks(object.paragraphs(), text, style.list?);
        Some((object.paragraphs().get(at).cloned().unwrap_or_default(), style, marks.get(at).cloned().flatten()))
    }

    fn mark(&self, word: &str) -> Option<String> {
        self.line(word)?.2
    }

    /// What is set for the first letter of a word and not for its whole box.
    fn looks_of(&self, word: &str) -> Option<&sp_model::SpanStyle> {
        let ObjectKind::Text { text, spans, .. } = &self.with(word)?.kind else { return None };
        sp_model::style_at(spans, text[..text.find(word)?].chars().count())
    }

    /// The pictures on the slide, but for a background: each with the colour in its middle.
    fn pictures(&self) -> Vec<(&Object, [u8; 3])> {
        self.slide.objects.iter().filter_map(|o| Some((o, self.colour_of(o)?))).collect()
    }

    fn colour_of(&self, object: &Object) -> Option<[u8; 3]> {
        let ObjectKind::Image { file, .. } = &object.kind else { return None };
        let picture = image::open(self.folder.join(file)).ok()?.to_rgb8();
        Some(picture.get_pixel(picture.width() / 2, picture.height() / 2).0)
    }

    fn filled(&self, colour: Rgba) -> bool {
        self.slide.objects.iter().any(|o| o.fill == Some(colour))
    }
}

fn wrong_unless(right: bool, why: &'static str) -> Result<(), Bad> {
    if right { Ok(()) } else { Err(Wrong(why)) }
}

fn lost_unless(there: bool, why: &'static str) -> Result<(), Bad> {
    if there { Ok(()) } else { Err(Lost(why)) }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 2.0
}

/// One feature, on a slide of its own.
struct Case {
    id: &'static str,
    what: &'static str,
    words: Vec<&'static str>,
    shapes: String,
    background: &'static str,
    /// What follows the slide's shapes: its animation.
    after: String,
    links: Vec<(&'static str, &'static str, &'static str)>,
    look: Option<Look>,
    today: Came,
}

impl Case {
    fn new(id: &'static str, what: &'static str, words: &[&'static str], shapes: String, today: Came) -> Case {
        Case {
            id,
            what,
            words: words.to_vec(),
            shapes,
            background: "",
            after: String::new(),
            links: Vec::new(),
            look: None,
            today,
        }
    }

    fn links(mut self, links: &[(&'static str, &'static str, &'static str)]) -> Case {
        self.links = links.to_vec();
        self
    }

    fn look(mut self, look: Look) -> Case {
        self.look = Some(look);
        self
    }
}

// ---- pieces of slides --------------------------------------------------------------------

const FULL_NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
    xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
    xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" \
    xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" \
    xmlns:a14=\"http://schemas.microsoft.com/office/drawing/2010/main\" \
    xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\" \
    xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"";

fn red() -> Rgba {
    Rgba::rgb(0xCC, 0x22, 0x22)
}
const RED: &str = "<a:solidFill><a:srgbClr val=\"CC2222\"/></a:solidFill>";

/// A paragraph: its properties, its run's properties (attributes, then elements) and its words.
fn p(ppr: &str, rpr: (&str, &str), words: &str) -> String {
    format!("<a:p>{ppr}<a:r><a:rPr lang=\"en-US\" {}>{}</a:rPr><a:t>{words}</a:t></a:r></a:p>", rpr.0, rpr.1)
}

fn plain(words: &str) -> String {
    p("", ("", ""), words)
}

/// A shape with a form of its own: what its properties hold after its place, and its words.
fn sp(id: u32, name: &str, at: &str, geometry: &str, look: &str, body: &str) -> String {
    let words =
        if body.is_empty() { String::new() } else { format!("<p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody>") };
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>\
         <p:spPr>{at}{geometry}{look}</p:spPr>{words}</p:sp>"
    )
}

fn form(preset: &str) -> String {
    format!("<a:prstGeom prst=\"{preset}\"><a:avLst/></a:prstGeom>")
}

/// A box of words in the middle of the slide.
fn text_box(id: u32, y: i64, body_pr: &str, body: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Words {id}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr>\
         <p:spPr>{}{}<a:noFill/></p:spPr><p:txBody>{body_pr}<a:lstStyle/>{body}</p:txBody></p:sp>",
        xfrm(1_000_000, y, 6_000_000, 700_000),
        form("rect")
    )
}

fn words(body: &str) -> String {
    text_box(10, 1_500_000, "<a:bodyPr/>", body)
}

fn picture(id: u32, link: &str, inside_blip: &str, geometry: &str) -> String {
    format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Picture {id}\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>\
         <p:blipFill><a:blip r:embed=\"{link}\">{inside_blip}</a:blip><a:stretch><a:fillRect/></a:stretch></p:blipFill>\
         <p:spPr>{}{geometry}</p:spPr></p:pic>",
        xfrm(1_000_000, 1_500_000, 2_000_000, 2_000_000)
    )
}

fn graphic(id: u32, name: &str, uri: &str, inside: &str) -> String {
    format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvGraphicFramePr/><p:nvPr/>\
         </p:nvGraphicFramePr><p:xfrm><a:off x=\"1000000\" y=\"1200000\"/><a:ext cx=\"6000000\" cy=\"3000000\"/></p:xfrm>\
         <a:graphic><a:graphicData uri=\"{uri}\">{inside}</a:graphicData></a:graphic></p:graphicFrame>"
    )
}

/// A group: its own place with what turns it, the same coordinates inside, and what is in it.
fn group(turned: &str, look: &str, inside: &str) -> String {
    format!(
        "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"40\" name=\"Group\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>\
         <a:xfrm {turned}><a:off x=\"2000000\" y=\"1500000\"/><a:ext cx=\"4000000\" cy=\"2000000\"/>\
         <a:chOff x=\"2000000\" y=\"1500000\"/><a:chExt cx=\"4000000\" cy=\"2000000\"/></a:xfrm>{look}</p:grpSpPr>{inside}</p:grpSp>"
    )
}

fn cell(attributes: &str, properties: &str, words: &str) -> String {
    let words = if words.is_empty() { "<a:p><a:endParaRPr lang=\"en-US\"/></a:p>".to_owned() } else { plain(words) };
    format!(
        "<a:tc {attributes}><a:txBody><a:bodyPr/><a:lstStyle/>{words}</a:txBody><a:tcPr>{properties}</a:tcPr></a:tc>"
    )
}

fn table(rows: &[String]) -> String {
    let rows: String = rows.iter().map(|row| format!("<a:tr h=\"600000\">{row}</a:tr>")).collect();
    graphic(
        20,
        "Table",
        "http://schemas.openxmlformats.org/drawingml/2006/table",
        &format!(
            "<a:tbl><a:tblPr firstRow=\"1\" bandRow=\"1\"/><a:tblGrid><a:gridCol w=\"3000000\"/><a:gridCol w=\"3000000\"/></a:tblGrid>{rows}</a:tbl>"
        ),
    )
}

const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";

fn chart_frame(link: &str) -> String {
    graphic(21, "Chart", CHART, &format!("<c:chart xmlns:c=\"{CHART}\" r:id=\"{link}\"/>"))
}

/// A chart's part: a title, one series with two values, and (for bars and lines) axes with a title.
fn chart(kind: &str, tag: &str) -> String {
    let title = |words: &str| {
        format!(
            "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>{words}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title>"
        )
    };
    let series = format!(
        "<c:ser><c:idx val=\"0\"/><c:order val=\"0\"/><c:tx><c:strRef><c:f>S!$B$1</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>{tag}Series</c:v></c:pt></c:strCache></c:strRef></c:tx><c:dLbls><c:showVal val=\"1\"/></c:dLbls>\
         <c:cat><c:strRef><c:f>S!$A$2:$A$3</c:f><c:strCache><c:ptCount val=\"2\"/><c:pt idx=\"0\"><c:v>{tag}CatOne</c:v></c:pt><c:pt idx=\"1\"><c:v>{tag}CatTwo</c:v></c:pt></c:strCache></c:strRef></c:cat>\
         <c:val><c:numRef><c:f>S!$B$2:$B$3</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val=\"2\"/><c:pt idx=\"0\"><c:v>731</c:v></c:pt><c:pt idx=\"1\"><c:v>942</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>"
    );
    let (before, after, axes) = match kind {
        "barChart" => (
            "<c:barDir val=\"col\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/>",
            "<c:axId val=\"1\"/><c:axId val=\"2\"/>",
            true,
        ),
        "lineChart" => {
            ("<c:grouping val=\"standard\"/><c:varyColors val=\"0\"/>", "<c:axId val=\"1\"/><c:axId val=\"2\"/>", true)
        }
        _ => ("<c:varyColors val=\"1\"/>", "", false),
    };
    let axes = if axes {
        format!(
            "<c:catAx><c:axId val=\"1\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/>{}<c:crossAx val=\"2\"/></c:catAx>\
             <c:valAx><c:axId val=\"2\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/><c:crossAx val=\"1\"/></c:valAx>",
            title(&format!("{tag}Axis"))
        )
    } else {
        String::new()
    };
    format!(
        "<c:chartSpace xmlns:c=\"{CHART}\" {FULL_NS}><c:chart>{}<c:autoTitleDeleted val=\"0\"/><c:plotArea><c:layout/><c:{kind}>{before}{series}{after}</c:{kind}>{axes}</c:plotArea><c:legend><c:legendPos val=\"r\"/></c:legend><c:plotVisOnly val=\"1\"/></c:chart></c:chartSpace>",
        title(&format!("{tag}Title"))
    )
}

/// Whether the bars of the made-up chart are as high as its numbers say.
fn as_high_as_731_and_942(seen: &Seen) -> bool {
    let bars = seen.slide.objects.iter().filter(|o| o.name.starts_with("Chart, BarSeries, "));
    let high: Vec<f32> = bars.filter_map(|o| Some(o.frame?.h)).collect();
    matches!(high[..], [one, two] if one > 50.0 && (one / two - 731.0 / 942.0).abs() < 0.01)
}

const DIAGRAM: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
const DRAWN: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";
const DRAWN_LINK: &str = "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing";

fn diagram_frame() -> String {
    graphic(
        22,
        "Diagram",
        DIAGRAM,
        &format!("<dgm:relIds xmlns:dgm=\"{DIAGRAM}\" r:dm=\"rId2\" r:lo=\"rId3\" r:qs=\"rId4\" r:cs=\"rId5\"/>"),
    )
}

/// A diagram's words: two points beside each other, the first with one under it.
fn diagram_data(tag: &str, drawn: bool) -> String {
    let point = |id: &str, words: &str| {
        format!(
            "<dgm:pt modelId=\"{id}\"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/>{}</dgm:t></dgm:pt>",
            plain(words)
        )
    };
    let link = |id: &str, from: &str, to: &str, at: u32| {
        format!("<dgm:cxn modelId=\"{id}\" srcId=\"{from}\" destId=\"{to}\" srcOrd=\"{at}\" destOrd=\"0\"/>")
    };
    let kept = if drawn {
        format!(
            "<dgm:extLst><a:ext uri=\"http://schemas.microsoft.com/office/drawing/2008/diagram\"><dsp:dataModelExt xmlns:dsp=\"{DRAWN}\" relId=\"rId6\" minVer=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\"/></a:ext></dgm:extLst>"
        )
    } else {
        String::new()
    };
    format!(
        "<dgm:dataModel xmlns:dgm=\"{DIAGRAM}\" {FULL_NS}><dgm:ptLst><dgm:pt modelId=\"1\" type=\"doc\"><dgm:prSet/><dgm:spPr/></dgm:pt>{}{}{}</dgm:ptLst>\
         <dgm:cxnLst>{}{}{}</dgm:cxnLst><dgm:bg/><dgm:whole/>{kept}</dgm:dataModel>",
        point("2", &format!("{tag}First")),
        point("3", &format!("{tag}Second")),
        point("4", &format!("{tag}Under")),
        link("5", "1", "2", 0),
        link("6", "1", "3", 1),
        link("7", "2", "4", 0),
    )
}

/// The words of a diagram without a drawing, with the shapes its layout is to be followed for.
fn laid_out_data() -> String {
    let (mut points, mut links) = (
        String::from(
            "<dgm:pt modelId=\"all\" type=\"pres\"><dgm:prSet presAssocID=\"1\" presName=\"all\"/><dgm:spPr/></dgm:pt>",
        ),
        String::new(),
    );
    for (nth, words) in ["LaidFirst", "LaidSecond", "LaidThird"].iter().enumerate() {
        points += &format!(
            "<dgm:pt modelId=\"m{nth}\"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/>{}</dgm:t></dgm:pt>\
             <dgm:pt modelId=\"p{nth}\" type=\"pres\"><dgm:prSet presAssocID=\"m{nth}\" presName=\"box\" presStyleLbl=\"node1\"/><dgm:spPr/></dgm:pt>",
            plain(words)
        );
        links += &format!(
            "<dgm:cxn modelId=\"a{nth}\" srcId=\"1\" destId=\"m{nth}\" srcOrd=\"{nth}\" destOrd=\"0\"/>\
             <dgm:cxn modelId=\"b{nth}\" type=\"presOf\" srcId=\"m{nth}\" destId=\"p{nth}\" srcOrd=\"0\" destOrd=\"0\"/>\
             <dgm:cxn modelId=\"c{nth}\" type=\"presParOf\" srcId=\"all\" destId=\"p{nth}\" srcOrd=\"{nth}\" destOrd=\"0\"/>"
        );
    }
    format!(
        "<dgm:dataModel xmlns:dgm=\"{DIAGRAM}\" {FULL_NS}><dgm:ptLst><dgm:pt modelId=\"1\" type=\"doc\"><dgm:prSet/><dgm:spPr/></dgm:pt>{points}</dgm:ptLst>\
         <dgm:cxnLst>{links}</dgm:cxnLst><dgm:bg/><dgm:whole/></dgm:dataModel>"
    )
}

/// The picture a program keeps of a diagram it drew: shapes with words.
fn diagram_drawing(tag: &str) -> String {
    let shape = |id: u32, x: i64, words: &str| {
        format!(
            "<dsp:sp modelId=\"{{{id}}}\"><dsp:nvSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr>{}{}{RED}</dsp:spPr>\
             <dsp:txBody><a:bodyPr/><a:lstStyle/>{}</dsp:txBody><dsp:txXfrm><a:off x=\"{x}\" y=\"0\"/><a:ext cx=\"1800000\" cy=\"1000000\"/></dsp:txXfrm></dsp:sp>",
            xfrm(x, 0, 1_800_000, 1_000_000),
            form("roundRect"),
            plain(words)
        )
    };
    format!(
        "<dsp:drawing xmlns:dsp=\"{DRAWN}\" {FULL_NS}><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>{}{}{}</dsp:spTree></dsp:drawing>",
        shape(1, 0, &format!("{tag}First")),
        shape(2, 2_000_000, &format!("{tag}Second")),
        shape(3, 4_000_000, &format!("{tag}Under")),
    )
}

/// Objects that take each other's place at a click: `gone` leaves, then `came` appears.
fn replaced(gone: u32, came: u32) -> String {
    let effect = |id: u32, class: &str, shape: u32, shown: &str| {
        format!(
            "<p:par><p:cTn id=\"{id}\" presetID=\"1\" presetClass=\"{class}\" presetSubtype=\"0\" fill=\"hold\" nodeType=\"withEffect\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst>\
             <p:childTnLst><p:set><p:cBhvr><p:cTn id=\"{}\" dur=\"1\" fill=\"hold\"/><p:tgtEl><p:spTgt spid=\"{shape}\"/></p:tgtEl><p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr>\
             <p:to><p:strVal val=\"{shown}\"/></p:to></p:set></p:childTnLst></p:cTn></p:par>",
            id + 1
        )
    };
    format!(
        "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"indefinite\" restart=\"never\" nodeType=\"tmRoot\"><p:childTnLst><p:seq concurrent=\"1\" nextAc=\"seek\">\
         <p:cTn id=\"2\" dur=\"indefinite\" nodeType=\"mainSeq\"><p:childTnLst><p:par><p:cTn id=\"3\" fill=\"hold\"><p:stCondLst><p:cond delay=\"indefinite\"/></p:stCondLst><p:childTnLst>\
         <p:par><p:cTn id=\"4\" fill=\"hold\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst><p:childTnLst>{}{}</p:childTnLst></p:cTn></p:par>\
         </p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>",
        effect(5, "exit", gone, "hidden"),
        effect(7, "entr", came, "visible"),
    )
}

// ---- pictures ----------------------------------------------------------------------------

/// A picture of one colour, in a format the `image` library writes.
fn of_colour(colour: [u8; 3], format: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(16, 16, image::Rgb(colour)))
        .write_to(&mut out, format)
        .unwrap();
    out.into_inner()
}

/// A plain TIFF: 2 by 2, red, green and blue in bytes, one strip.
fn tiff() -> Vec<u8> {
    let mut out = b"II*\0\x08\0\0\0".to_vec();
    let entries: [(u16, u16, u32, u32); 9] = [
        (256, 3, 1, 2),
        (257, 3, 1, 2),
        (258, 3, 3, 8 + 2 + 9 * 12 + 4),
        (259, 3, 1, 1),
        (262, 3, 1, 2),
        (273, 4, 1, 8 + 2 + 9 * 12 + 4 + 6),
        (277, 3, 1, 3),
        (278, 3, 1, 2),
        (279, 4, 1, 12),
    ];
    out.extend((entries.len() as u16).to_le_bytes());
    for (tag, kind, count, value) in entries {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend(value.to_le_bytes());
    }
    out.extend([0; 4]);
    out.extend([8, 0, 8, 0, 8, 0]);
    out.extend([200; 12]);
    out
}

/// An enhanced metafile with nothing drawn in it: its header and its end.
fn emf() -> Vec<u8> {
    let mut words = vec![1u32, 88, 0, 0, 100, 100, 0, 0, 2540, 2540, 0x464D_4520, 0x0001_0000, 108, 2, 1, 0, 0, 0];
    words.extend([1024, 768, 270, 203, 14, 20, 0, 20, 20]);
    words.truncate(27);
    words[18..22].copy_from_slice(&[1024, 768, 270, 203]);
    words.truncate(22);
    words.extend([14, 20, 0, 0, 20]);
    words.into_iter().flat_map(u32::to_le_bytes).collect()
}

/// A metafile with the header that says its size, and nothing drawn in it.
fn wmf() -> Vec<u8> {
    let placed: [u16; 10] = [0xCDD7, 0x9AC6, 0, 0, 0, 100, 100, 96, 0, 0];
    let check = placed.iter().fold(0, |all, word| all ^ word);
    let rest: [u16; 12] = [1, 9, 0x300, 12, 0, 0, 3, 0, 0, 3, 0, 0];
    placed.into_iter().chain([check]).chain(rest).flat_map(u16::to_le_bytes).collect()
}

const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\"><rect width=\"16\" height=\"16\" fill=\"#22CC22\"/></svg>";

const GREEN: [u8; 3] = [0x22, 0xCC, 0x22];
const BLUE: [u8; 3] = [0x22, 0x22, 0xCC];

/// The parts the slides below point at.
fn their_parts() -> Vec<(String, Vec<u8>)> {
    let mut all = vec![
        ("ppt/media/green.png".to_owned(), of_colour(GREEN, image::ImageFormat::Png)),
        ("ppt/media/blue.png".to_owned(), of_colour(BLUE, image::ImageFormat::Png)),
        ("ppt/media/photo.jpeg".to_owned(), of_colour(GREEN, image::ImageFormat::Jpeg)),
        ("ppt/media/drawing.gif".to_owned(), of_colour(GREEN, image::ImageFormat::Gif)),
        ("ppt/media/old.bmp".to_owned(), of_colour(GREEN, image::ImageFormat::Bmp)),
        ("ppt/media/scan.tiff".to_owned(), tiff()),
        ("ppt/media/clip.emf".to_owned(), emf()),
        ("ppt/media/clip.wmf".to_owned(), wmf()),
        ("ppt/media/drawing.svg".to_owned(), SVG.as_bytes().to_vec()),
        ("ppt/media/film.mp4".to_owned(), b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom".to_vec()),
        (
            "ppt/media/sound.wav".to_owned(),
            b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\0\0\0\0".to_vec(),
        ),
        part(
            "ppt/ink/ink1.xml",
            "<inkml:ink xmlns:inkml=\"http://www.w3.org/2003/InkML\"><inkml:trace>0 0, 100 100</inkml:trace></inkml:ink>",
        ),
        part("ppt/charts/chart1.xml", &chart("barChart", "Bar")),
        part("ppt/charts/chart2.xml", &chart("lineChart", "Line")),
        part("ppt/charts/chart3.xml", &chart("pieChart", "Pie")),
        part(
            "ppt/diagrams/layout1.xml",
            &format!(
                "<dgm:layoutDef xmlns:dgm=\"{DIAGRAM}\" {FULL_NS} uniqueId=\"urn:softpresenter/test\"><dgm:title val=\"\"/><dgm:desc val=\"\"/><dgm:catLst/><dgm:layoutNode name=\"all\"/></dgm:layoutDef>"
            ),
        ),
        part("ppt/diagrams/data4.xml", &laid_out_data()),
        part(
            "ppt/diagrams/layout2.xml",
            &format!(
                "<dgm:layoutDef xmlns:dgm=\"{DIAGRAM}\" {FULL_NS} uniqueId=\"urn:softpresenter/layout/default\"><dgm:title val=\"\"/><dgm:desc val=\"\"/><dgm:catLst/>\
                 <dgm:layoutNode name=\"all\"><dgm:alg type=\"lin\"/><dgm:shape/><dgm:constrLst><dgm:constr type=\"w\" for=\"ch\" forName=\"box\" refType=\"w\"/>\
                 <dgm:constr type=\"primFontSz\" for=\"ch\" forName=\"box\" op=\"equ\" val=\"65\"/></dgm:constrLst><dgm:forEach axis=\"ch\" ptType=\"node\">\
                 <dgm:layoutNode name=\"box\"><dgm:alg type=\"tx\"/><dgm:shape type=\"rect\"/><dgm:presOf axis=\"self\"/></dgm:layoutNode></dgm:forEach></dgm:layoutNode></dgm:layoutDef>"
            ),
        ),
        part(
            "ppt/diagrams/quickStyle1.xml",
            &format!(
                "<dgm:styleDef xmlns:dgm=\"{DIAGRAM}\" {FULL_NS} uniqueId=\"urn:softpresenter/style\"><dgm:title val=\"\"/><dgm:desc val=\"\"/><dgm:catLst/></dgm:styleDef>"
            ),
        ),
        part(
            "ppt/diagrams/colors1.xml",
            &format!(
                "<dgm:colorsDef xmlns:dgm=\"{DIAGRAM}\" {FULL_NS} uniqueId=\"urn:softpresenter/colours\"><dgm:title val=\"\"/><dgm:desc val=\"\"/><dgm:catLst/></dgm:colorsDef>"
            ),
        ),
    ];
    for (at, tag, drawn) in [(1, "Drawn", true), (2, "Undrawn", false), (3, "Grouped", true)] {
        all.push(part(&format!("ppt/diagrams/data{at}.xml"), &diagram_data(tag, drawn)));
        if drawn {
            all.push(part(&format!("ppt/diagrams/drawing{at}.xml"), &diagram_drawing(tag)));
        }
    }
    all
}

// ---- the slides --------------------------------------------------------------------------

/// What today's reader loses that the plan's first section names: with a mark, as it should be.
fn left_out() -> Vec<Case> {
    let diagram = |data, drawing: Option<&'static str>| {
        let mut links = vec![
            ("rId2", "diagramData", data),
            ("rId3", "diagramLayout", "../diagrams/layout1.xml"),
            ("rId4", "diagramQuickStyle", "../diagrams/quickStyle1.xml"),
            ("rId5", "diagramColors", "../diagrams/colors1.xml"),
        ];
        links.extend(drawing.map(|drawing| ("rId6", DRAWN_LINK, drawing)));
        links
    };
    let choice = |needs: &str, new: &str, old: &str| {
        format!(
            "<mc:AlternateContent><mc:Choice Requires=\"{needs}\">{new}</mc:Choice><mc:Fallback>{old}</mc:Fallback></mc:AlternateContent>"
        )
    };
    let mut all = vec![
        Case::new("A1a", "diagram, with its drawing kept", &["DrawnFirst", "DrawnSecond", "DrawnUnder"], diagram_frame(), Came::In)
            .links(&diagram("../diagrams/data1.xml", Some("../diagrams/drawing1.xml"))),
        Case::new("A1b", "diagram, no drawing kept", &["UndrawnFirst", "UndrawnSecond", "UndrawnUnder"], diagram_frame(), Came::Marked)
            .links(&diagram("../diagrams/data2.xml", None)),
        Case::new("A1d", "diagram, no drawing kept, with a layout to follow", &["LaidFirst", "LaidSecond", "LaidThird"], diagram_frame(), Came::In)
            .links(&[
                ("rId2", "diagramData", "../diagrams/data4.xml"),
                ("rId3", "diagramLayout", "../diagrams/layout2.xml"),
                ("rId4", "diagramQuickStyle", "../diagrams/quickStyle1.xml"),
                ("rId5", "diagramColors", "../diagrams/colors1.xml"),
            ])
            .look(|seen| {
                let place = |word| seen.with(word).and_then(|o| o.frame).unwrap_or(sp_model::WHOLE_SLIDE);
                let [first, second, third] = ["LaidFirst", "LaidSecond", "LaidThird"].map(place);
                let beside = |a: sp_model::SlideRect, b: sp_model::SlideRect| near(a.x + a.w, b.x) && near(a.y, b.y);
                wrong_unless(beside(first, second) && beside(second, third), "the points aren't in a row")
            }),
        Case::new("A1c", "diagram in a group", &["GroupedFirst", "GroupedSecond", "GroupedUnder"], group("", "", &diagram_frame()), Came::In)
            .links(&diagram("../diagrams/data3.xml", Some("../diagrams/drawing3.xml"))),
        Case::new(
            "A2a",
            "table",
            &["CellOneOne", "CellOneTwo", "CellTwoOne", "CellTwoTwo"],
            table(&[
                cell("", RED, "CellOneOne") + &cell("", "", "CellOneTwo"),
                cell("", "", "CellTwoOne") + &cell("", "", "CellTwoTwo"),
            ]),
            Came::In,
        )
        .look(|seen| {
            wrong_unless(seen.with("CellOneOne").is_some_and(|o| o.fill == Some(red())), "the cell isn't red")?;
            let place = |word| seen.with(word).and_then(|o| o.frame).unwrap_or(sp_model::WHOLE_SLIDE);
            let (first, last) = (place("CellOneOne"), place("CellTwoTwo"));
            wrong_unless(near(first.x + first.w, last.x) && near(first.y + first.h, last.y), "the cells aren't in their places")
        }),
        Case::new(
            "A2b",
            "table with merged cells",
            &["CellAcross", "CellDown", "CellBeside", "CellBelow"],
            table(&[
                cell("gridSpan=\"2\"", "", "CellAcross") + &cell("hMerge=\"1\"", "", ""),
                cell("rowSpan=\"2\"", "", "CellDown") + &cell("", "", "CellBeside"),
                cell("vMerge=\"1\"", "", "") + &cell("", "", "CellBelow"),
            ]),
            Came::In,
        )
        .look(|seen| {
            let size = |word| seen.with(word).and_then(|o| o.frame).map_or((0.0, 0.0), |f| (f.w, f.h));
            let (across, down, below) = (size("CellAcross"), size("CellDown"), size("CellBelow"));
            wrong_unless(near(across.0, 2.0 * below.0) && near(down.1, 2.0 * below.1), "the merged cells aren't as large")
        }),
        Case::new("A3a", "bar chart", &["BarTitle", "BarSeries", "BarCatOne", "BarCatTwo", "BarAxis", "731"], chart_frame("rId2"), Came::In)
            .links(&[("rId2", "chart", "../charts/chart1.xml")])
            .look(|seen| wrong_unless(as_high_as_731_and_942(seen), "the bars aren't as high as their numbers")),
        Case::new("A3b", "line chart", &["LineTitle", "LineSeries", "LineCatOne", "LineCatTwo", "LineAxis", "731"], chart_frame("rId2"), Came::In)
            .links(&[("rId2", "chart", "../charts/chart2.xml")])
            .look(|seen| lost_unless(seen.slide.objects.iter().any(|o| o.name == "Chart, LineSeries"), "the line")),
        Case::new("A3c", "pie chart", &["PieTitle", "PieCatOne", "PieCatTwo", "731"], chart_frame("rId2"), Came::In)
            .links(&[("rId2", "chart", "../charts/chart3.xml")])
            .look(|seen| lost_unless(seen.slide.objects.iter().filter(|o| o.outline.is_some()).count() == 2, "the slices")),
        Case::new("A3d", "chart with a picture kept", &["BarTitle", "BarCatOne"], choice("c14", &chart_frame("rId2"), &picture(23, "rId3", "", &form("rect"))), Came::In)
            .links(&[("rId2", "chart", "../charts/chart1.xml"), ("rId3", "image", "../media/green.png")])
            .look(|seen| wrong_unless(as_high_as_731_and_942(seen) && seen.pictures().is_empty(), "drawn, with no picture")),
        Case::new(
            "A4a",
            "shape drawn by hand (custGeom)",
            &["OwnOutline"],
            sp(
                30,
                "Own outline",
                &xfrm(1_000_000, 1_500_000, 3_000_000, 1_500_000),
                "<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l=\"0\" t=\"0\" r=\"r\" b=\"b\"/><a:pathLst><a:path w=\"100\" h=\"100\"><a:moveTo><a:pt x=\"0\" y=\"0\"/></a:moveTo>\
                 <a:lnTo><a:pt x=\"100\" y=\"30\"/></a:lnTo><a:lnTo><a:pt x=\"40\" y=\"100\"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>",
                RED,
                &plain("OwnOutline"),
            ),
            Came::In,
        )
        .look(|seen| lost_unless(seen.slide.objects.iter().any(|o| o.fill == Some(red()) && o.outline.is_some()), "the outline")),
    ];
    for (id, what, preset, word) in [
        ("A4b", "speech bubble", "wedgeRectCallout", "BubbleWords"),
        ("A4c", "block arrow down", "downArrow", "ArrowDownWords"),
        ("A4d", "chevron", "chevron", "ChevronWords"),
        ("A4e", "circular arrow", "circularArrow", "ArrowRoundWords"),
        ("A4f", "arrow box (homePlate)", "homePlate", "PlateWords"),
        ("A4g", "cloud", "cloud", "CloudWords"),
        ("A4h", "arrow left", "leftArrow", "ArrowLeftWords"),
    ] {
        let shape = sp(31, what, &xfrm(1_000_000, 1_500_000, 3_000_000, 1_500_000), &form(preset), RED, &plain(word));
        all.push(
            Case::new(id, what, &[word], shape, if id == "A4e" { Came::Marked } else { Came::In })
                .look(|seen| lost_unless(seen.filled(red()), "the shape")),
        );
    }
    for (id, what, link, today) in [
        ("A5a", "EMF picture", "../media/clip.emf", Came::Marked),
        ("A5b", "WMF picture", "../media/clip.wmf", Came::Marked),
        ("A5c", "TIFF picture", "../media/scan.tiff", Came::Marked),
        ("A5d", "JPEG picture", "../media/photo.jpeg", Came::In),
        ("A5e", "GIF picture", "../media/drawing.gif", Came::In),
        ("A5f", "BMP picture", "../media/old.bmp", Came::In),
    ] {
        all.push(
            Case::new(id, what, &[], picture(24, "rId2", "", &form("rect")), today)
                .links(&[("rId2", "image", link)])
                .look(|seen| lost_unless(!seen.pictures().is_empty(), "the picture")),
        );
    }
    let svg = "<a:extLst><a:ext uri=\"{96DAC541-7B7A-43D3-8B79-37D633B846F1}\"><asvg:svgBlip xmlns:asvg=\"http://schemas.microsoft.com/office/drawing/2016/SVG/main\" r:embed=\"rId3\"/></a:ext></a:extLst>";
    all.push(
        Case::new("A5g", "SVG picture with its PNG", &[], picture(24, "rId2", svg, &form("rect")), Came::In)
            .links(&[("rId2", "image", "../media/green.png"), ("rId3", "image", "../media/drawing.svg")])
            .look(|seen| lost_unless(!seen.pictures().is_empty(), "the picture")),
    );
    let with_media = |tag: &str| {
        picture(25, "rId2", "", &form("rect"))
            .replace("<p:nvPr/>", &format!("<p:nvPr><a:{tag} r:link=\"rId3\"/></p:nvPr>"))
    };
    all.push(
        Case::new("A6a", "video in the file", &[], with_media("videoFile"), Came::Marked)
            .links(&[("rId2", "image", "../media/green.png"), ("rId3", "video", "../media/film.mp4")])
            .look(|seen| lost_unless(!seen.pictures().is_empty(), "the video's picture")),
    );
    all.push(
        Case::new("A6b", "sound in the file", &[], with_media("audioFile"), Came::Marked)
            .links(&[("rId2", "image", "../media/green.png"), ("rId3", "audio", "../media/sound.wav")]),
    );
    all
}

/// What the plan's second section names: no mark may be missing here.
fn unsaid() -> Vec<Case> {
    let at = || xfrm(1_000_000, 1_500_000, 3_000_000, 1_500_000);
    let equation = |word: &str| {
        format!("<a14:m><m:oMathPara><m:oMath><m:r><m:t>{word}</m:t></m:r></m:oMath></m:oMathPara></a14:m>")
    };
    let choice = |needs: &str, new: &str, old: &str| {
        format!(
            "<mc:AlternateContent><mc:Choice Requires=\"{needs}\">{new}</mc:Choice><mc:Fallback>{old}</mc:Fallback></mc:AlternateContent>"
        )
    };
    let pictured = "<a:blipFill><a:blip r:embed=\"rId2\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>";
    let gradient = "<a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"CC2222\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"2222CC\"/></a:gs></a:gsLst><a:lin ang=\"0\" scaled=\"0\"/></a:gradFill>";
    let connector = |line: &str| {
        format!(
            "<p:cxnSp><p:nvCxnSpPr><p:cNvPr id=\"33\" name=\"Line\"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>{}{}<a:ln w=\"38100\">{line}</a:ln></p:spPr></p:cxnSp>",
            xfrm(1_000_000, 2_000_000, 4_000_000, 0),
            form("line")
        )
    };
    let left_in_group = |look: &str, word: &str| {
        sp(41, "Left", &xfrm(2_000_000, 1_500_000, 1_000_000, 2_000_000), &form("rect"), look, &plain(word))
    };
    let green: &[(&str, &str, &str)] = &[("rId2", "image", "../media/green.png")];
    let has_green: Look =
        |seen| lost_unless(seen.pictures().iter().any(|(_, c)| *c == GREEN), "the picture in the shape");
    let mut all = vec![
        Case::new(
            "B1a",
            "equation in a line of words",
            &["BeforeEquation", "InsideEquation"],
            choice(
                "a14",
                &words(&format!(
                    "<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>BeforeEquation </a:t></a:r>{}</a:p>",
                    equation("InsideEquation")
                )),
                &sp(10, "Equation", &at(), &form("rect"), pictured, ""),
            ),
            Came::Marked,
        )
        .links(green),
        Case::new(
            "B1b",
            "equation alone in its box",
            &["AloneEquation"],
            choice(
                "a14",
                &words(&format!("<a:p>{}</a:p>", equation("AloneEquation"))),
                &sp(10, "Equation", &at(), &form("rect"), pictured, ""),
            ),
            Came::Marked,
        )
        .links(green),
        Case::new(
            "B1c",
            "newer form of words within a paragraph",
            &["BeforeNewer", "InsideNewer"],
            words(&format!(
                "<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>BeforeNewer </a:t></a:r>{}</a:p>",
                choice(
                    "a14",
                    "<a:r><a:rPr lang=\"en-US\"/><a:t>InsideNewer</a:t></a:r>",
                    "<a:r><a:rPr lang=\"en-US\"/><a:t>InsideNewer</a:t></a:r>"
                )
            )),
            Came::In,
        ),
        Case::new(
            "B2a",
            "shape filled with a picture",
            &["OnThePicture"],
            sp(32, "Filled", &at(), &form("diamond"), pictured, &plain("OnThePicture")),
            Came::In,
        )
        .links(green)
        .look(|seen| {
            lost_unless(seen.pictures().iter().any(|(_, c)| *c == GREEN), "the picture in the shape")?;
            wrong_unless(seen.pictures().iter().any(|(o, _)| o.outline.is_some()), "the picture has its corners")
        }),
        Case::new(
            "B2d",
            "shape filled with a picture under other colours",
            &[],
            sp(
                32,
                "Filled",
                &at(),
                &form("diamond"),
                &format!("{pictured}<a:effectLst><a:fillOverlay blend=\"mult\">{RED}</a:fillOverlay></a:effectLst>"),
                "",
            ),
            Came::In,
        )
        .links(green)
        .look(|seen| wrong_unless(seen.pictures().iter().any(|(_, c)| *c == [27, 27, 5]), "both colours multiplied")),
        Case::new(
            "B2b",
            "text box filled with a picture",
            &["BoxOnPicture"],
            words(&plain("BoxOnPicture")).replace("<a:noFill/>", pictured),
            Came::In,
        )
        .links(green)
        .look(has_green),
        Case::new(
            "B2c",
            "outlined shape filled with a picture",
            &[],
            sp(32, "Filled", &at(), &form("rect"), &format!("{pictured}<a:ln w=\"12700\">{RED}</a:ln>"), ""),
            Came::In,
        )
        .links(green)
        .look(|seen| {
            lost_unless(seen.pictures().iter().any(|(_, c)| *c == GREEN), "the picture in the shape")?;
            lost_unless(seen.slide.objects.iter().any(|o| o.stroke.is_some()), "the outline")
        }),
        Case::new(
            "B3a",
            "fill taken from the group",
            &["GroupFillWords"],
            group("", RED, &left_in_group("<a:grpFill/>", "GroupFillWords")),
            Came::In,
        )
        .look(|seen| lost_unless(seen.filled(red()), "the shape's fill")),
        Case::new(
            "B3b",
            "shape with a gradient outline",
            &[],
            sp(32, "Outlined", &at(), &form("rect"), &format!("<a:noFill/><a:ln w=\"38100\">{gradient}</a:ln>"), ""),
            Came::In,
        )
        .look(|seen| {
            lost_unless(seen.slide.objects.iter().any(|o| o.stroke.is_some()), "the outline")?;
            let runs = |o: &Object| o.line_look.as_ref().is_some_and(|look| look.gradient.is_some());
            wrong_unless(seen.slide.objects.iter().any(runs), "the outline has one colour")
        }),
        Case::new("B3c", "line with a gradient", &[], connector(gradient), Came::In).look(|seen| {
            lost_unless(seen.slide.objects.iter().any(|o| o.name == "Line"), "the line")?;
            let runs = |o: &Object| o.name == "Line" && o.gradient.is_some();
            wrong_unless(seen.slide.objects.iter().any(runs), "the line has one colour")
        }),
        Case::new("B3d", "plain line", &[], connector(RED), Came::In)
            .look(|seen| lost_unless(seen.slide.objects.iter().any(|o| o.name == "Line"), "the line")),
        Case::new(
            "B3e",
            "connector with an elbow",
            &[],
            connector(RED).replace("prst=\"line\"", "prst=\"bentConnector3\"").replace("cy=\"0\"", "cy=\"1000000\""),
            Came::In,
        )
        .look(|seen| match seen.slide.objects.iter().find(|o| o.name == "Line") {
            None => Err(Lost("the line")),
            Some(o) => wrong_unless(
                o.outline.as_ref().is_some_and(|outline| outline.paths()[0].steps.len() == 4),
                "the line has no turns",
            ),
        }),
        Case::new(
            "B3f",
            "line with an arrowhead",
            &[],
            connector(&format!("{RED}<a:tailEnd type=\"triangle\"/>")),
            Came::In,
        )
        .look(|seen| match seen.slide.objects.iter().find(|o| o.name == "Line") {
            None => Err(Lost("the line")),
            Some(o) => wrong_unless(
                o.outline.as_ref().and_then(|outline| outline.look()).is_some_and(|look| look.end.is_some()),
                "no arrowhead",
            ),
        }),
        Case::new(
            "B4a",
            "group turned a quarter",
            &["TurnedGroup"],
            group("rot=\"5400000\"", "", &left_in_group(RED, "TurnedGroup")),
            Came::In,
        )
        .look(|seen| {
            // What was on the left of the group is now at its top, in its middle.
            let unit = 1920.0 / 9_144_000.0;
            let middle = seen.with("TurnedGroup").and_then(|o| o.frame).map(|f| (f.x + f.w / 2.0, f.y + f.h / 2.0));
            let turned = seen.with("TurnedGroup").is_some_and(|o| near(o.rotation, 90.0));
            wrong_unless(
                turned && middle.is_some_and(|(x, y)| near(x, 4_000_000.0 * unit) && near(y, 1_000_000.0 * unit)),
                "the group isn't turned",
            )
        }),
        Case::new(
            "B4b",
            "group mirrored",
            &["MirroredGroup"],
            group("flipH=\"1\"", "", &left_in_group(RED, "MirroredGroup")),
            Came::In,
        )
        .look(|seen| {
            let unit = 1920.0 / 9_144_000.0;
            let middle = seen.with("MirroredGroup").and_then(|o| o.frame).map(|f| f.x + f.w / 2.0);
            wrong_unless(middle.is_some_and(|x| near(x, 5_500_000.0 * unit)), "the group isn't mirrored")
        }),
    ];
    let background = "<p:bg><p:bgRef idx=\"1003\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg>";
    let blue_behind: Look = |seen| match seen.slide.objects.first().and_then(|o| seen.colour_of(o)) {
        Some(BLUE) => Ok(()),
        Some(_) => Err(Wrong("another picture is the background")),
        None => Err(Lost("the background picture")),
    };
    let mut plain_link = Case::new(
        "B5a",
        "background picture of the theme",
        &["OnThemePicture"],
        words(&plain("OnThemePicture")),
        Came::In,
    )
    .look(blue_behind);
    plain_link.background = background;
    let mut same_link = Case::new(
        "B5b",
        "the same, the slide has a picture with the same id",
        &["OnThemeSame"],
        words(&plain("OnThemeSame")),
        Came::In,
    )
    .links(&[("rId1", "image", "../media/green.png")])
    .look(blue_behind);
    same_link.background = background;
    all.extend([plain_link, same_link]);
    let ink = "<p:contentPart r:id=\"rId3\"><p14:nvContentPartPr><p14:cNvPr id=\"34\" name=\"Ink\"/><p14:cNvContentPartPr/><p14:nvPr/></p14:nvContentPartPr><p14:xfrm><a:off x=\"1000000\" y=\"1500000\"/><a:ext cx=\"1000000\" cy=\"1000000\"/></p14:xfrm></p:contentPart>";
    let ink_links: &[(&str, &str, &str)] =
        &[("rId2", "image", "../media/green.png"), ("rId3", "customXml", "../ink/ink1.xml")];
    all.push(
        Case::new(
            "B6a",
            "ink with its picture",
            &[],
            choice("p14", ink, &picture(34, "rId2", "", &form("rect"))),
            Came::Marked,
        )
        .links(ink_links)
        .look(|seen| lost_unless(!seen.pictures().is_empty(), "the ink")),
    );
    all.push(
        Case::new("B6b", "ink alone", &[], ink.to_owned(), Came::Marked)
            .links(ink_links)
            .look(|seen| lost_unless(seen.slide.objects.len() > 2, "the ink")),
    );
    all.push(Case::new(
        "B6c",
        "a kind of object nobody knows yet",
        &["FromTheFuture"],
        format!(
            "<p:future><p:spPr>{}</p:spPr><p:txBody><a:bodyPr/>{}</p:txBody></p:future>",
            at(),
            plain("FromTheFuture")
        ),
        Came::Marked,
    ));
    let mut animated = Case::new(
        "B7",
        "two boxes in one place, one after the other",
        &["ShownFirst", "ShownAfter"],
        text_box(10, 1_500_000, "<a:bodyPr/>", &plain("ShownFirst"))
            + &text_box(11, 1_500_000, "<a:bodyPr/>", &plain("ShownAfter")),
        Came::In,
    )
    .look(|seen| {
        let leaves = |word: &str| {
            let of = seen.slide.objects.iter().find(|o| o.as_text().is_some_and(|text| text.contains(word)))?;
            of.moments.iter().map(|moment| (moment.click, moment.leaves)).next()
        };
        let right = (leaves("ShownFirst"), leaves("ShownAfter")) == (Some((1, true)), Some((1, false)));
        if right { Ok(()) } else { Err(Wrong("both show at once, on top of each other")) }
    });
    animated.after = replaced(10, 11);
    all.push(animated);
    all.push(Case::new(
        "B8a",
        "words in a box that has no place",
        &["NoPlaceWords"],
        sp(35, "No place", "", &form("rect"), RED, &plain("NoPlaceWords")),
        Came::Marked,
    ));
    all.push(
        Case::new(
            "B8b",
            "picture in a placeholder its layout doesn't have",
            &[],
            picture(36, "rId2", "", "")
                .replace(&xfrm(1_000_000, 1_500_000, 2_000_000, 2_000_000), "")
                .replace("<p:nvPr/>", "<p:nvPr><p:ph type=\"pic\" idx=\"77\"/></p:nvPr>"),
            Came::Marked,
        )
        .links(green)
        .look(|seen| lost_unless(!seen.pictures().is_empty(), "the picture")),
    );
    all
}

/// What the plan's third section names: the words are there, their look may not be.
fn looks() -> Vec<Case> {
    let two = |first: String, second: String| words(&(first + &second));
    let run = |attributes: &str, inside: &str, word: &str| words(&p("", (attributes, inside), word));
    let listed = |bullet: &str, attributes: &str| format!("<a:pPr {attributes}>{bullet}</a:pPr>");
    let dot = "<a:buChar char=\"&#8226;\"/>";
    let shape_with =
        |look: &str| sp(37, "Look", &xfrm(1_000_000, 1_500_000, 3_000_000, 1_500_000), &form("rect"), look, "");
    let three = "<a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"CC2222\"/></a:gs><a:gs pos=\"50000\"><a:srgbClr val=\"22CC22\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"2222CC\"/></a:gs></a:gsLst><a:lin ang=\"0\" scaled=\"0\"/></a:gradFill>";
    let two_colours = three.replace("<a:gs pos=\"50000\"><a:srgbClr val=\"22CC22\"/></a:gs>", "");
    let shadow = "<a:effectLst><a:outerShdw blurRad=\"50800\" dist=\"38100\" dir=\"2700000\"><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst>";
    let green: &[(&str, &str, &str)] = &[("rId2", "image", "../media/green.png")];
    fn named<'a>(seen: &'a Seen, name: &str) -> Option<&'a Object> {
        seen.slide.objects.iter().find(|o| o.name == name)
    }
    vec![
        Case::new(
            "C1",
            "two paragraphs, one left and one right",
            &["LeftPart", "RightPart"],
            two(p("<a:pPr algn=\"l\"/>", ("", ""), "LeftPart"), p("<a:pPr algn=\"r\"/>", ("", ""), "RightPart")),
            Came::In,
        )
        .look(|seen| {
            let align = |word| seen.line(word).and_then(|(own, style, _)| own.align.or(style.align));
            wrong_unless(
                (align("LeftPart"), align("RightPart")) == (Some(Align::Left), Some(Align::Right)),
                "both stand the same way",
            )
        }),
        Case::new(
            "C2a",
            "a plain line over two points",
            &["PlainLine", "PointOne", "PointTwo"],
            words(&(plain("PlainLine") + &p(&listed(dot, ""), ("", ""), "PointOne") + &p(&listed(dot, ""), ("", ""), "PointTwo"))),
            Came::In,
        )
        .look(|seen| {
            let dot = Some("\u{2022}".to_owned());
            wrong_unless(
                [seen.mark("PlainLine"), seen.mark("PointOne"), seen.mark("PointTwo")] == [None, dot.clone(), dot],
                "the plain line and the points are listed alike",
            )
        }),
        Case::new(
            "C2b",
            "a point under a point",
            &["LevelOne", "LevelTwo"],
            two(
                p(&listed(dot, "marL=\"342900\" indent=\"-342900\""), ("", ""), "LevelOne"),
                p(&listed(dot, "marL=\"742950\" lvl=\"1\" indent=\"-285750\""), ("", ""), "LevelTwo"),
            ),
            Came::In,
        )
        .look(|seen| {
            let indent = |word| seen.line(word).and_then(|(own, ..)| own.indent);
            wrong_unless(indent("LevelTwo") > indent("LevelOne") && indent("LevelOne").is_some(), "the second level isn't set in")
        }),
        Case::new("C2c", "a bullet of its own", &["ArrowPoint"], words(&p(&listed("<a:buChar char=\"&#10148;\"/>", ""), ("", ""), "ArrowPoint")), Came::In)
            .look(|seen| wrong_unless(seen.mark("ArrowPoint").as_deref() == Some("\u{25b6}"), "the bullet is a plain dot")),
        Case::new(
            "C2d",
            "numbers that start at 5",
            &["FifthPoint", "SixthPoint"],
            two(
                p(&listed("<a:buAutoNum type=\"arabicPeriod\" startAt=\"5\"/>", ""), ("", ""), "FifthPoint"),
                p(&listed("<a:buAutoNum type=\"arabicPeriod\" startAt=\"5\"/>", ""), ("", ""), "SixthPoint"),
            ),
            Came::In,
        )
        .look(|seen| wrong_unless(seen.mark("SixthPoint").as_deref() == Some("6."), "the numbers start at 1")),
        Case::new(
            "C3",
            "raised and lowered letters",
            &["BaseLetters", "RaisedLetters", "LoweredLetters"],
            words("<a:p><a:r><a:t>BaseLetters</a:t></a:r><a:r><a:rPr baseline=\"30000\"/><a:t>RaisedLetters</a:t></a:r><a:r><a:rPr baseline=\"-25000\"/><a:t>LoweredLetters</a:t></a:r></a:p>"),
            Came::In,
        )
        .look(|seen| {
            let raised = |word| seen.looks_of(word).and_then(|look| look.raised);
            let right = raised("RaisedLetters") == Some(0.3) && raised("LoweredLetters") == Some(-0.25);
            wrong_unless(right && raised("BaseLetters").is_none(), "they are as large and as high as the rest")
        }),
        Case::new("C4a", "words bent along a curve", &["BentWords"], text_box(10, 1_500_000, "<a:bodyPr><a:prstTxWarp prst=\"textArchUp\"><a:avLst/></a:prstTxWarp></a:bodyPr>", &plain("BentWords")), Came::In)
            .look(|seen| wrong_unless(seen.with("BentWords").is_some_and(|o| o.words_along.is_some()), "the words are straight")),
        Case::new("C4b", "words bent in a form we have no lines for", &["OddWords"], text_box(10, 1_500_000, "<a:bodyPr><a:prstTxWarp prst=\"textSpiral\"/></a:bodyPr>", &plain("OddWords")), Came::Marked),
        Case::new("C4", "words turned by their box (vert)", &["UpwardWords"], text_box(10, 1_500_000, "<a:bodyPr vert=\"vert270\"/>", &plain("UpwardWords")), Came::In)
            .look(|seen| wrong_unless(seen.with("UpwardWords").is_some_and(|o| near(o.rotation, 270.0)), "the words don't run up")),
        Case::new(
            "C5",
            "words in two columns",
            &["ColumnOne", "ColumnTwo"],
            text_box(10, 1_500_000, "<a:bodyPr numCol=\"2\"/>", &(plain("ColumnOne") + &plain("ColumnTwo"))),
            Came::In,
        )
        .look(|seen| {
            // (Two short lines both stand in the first: it is filled before the second.)
            let columns = seen.with("ColumnTwo").and_then(|object| match &object.kind {
                ObjectKind::Text { style, .. } => style.columns,
                _ => None,
            });
            wrong_unless(columns.is_some_and(|columns| columns.count() == 2), "one column")
        }),
        Case::new("C6", "a tab between words", &["BeforeTab", "AfterTab"], words(&plain("BeforeTab\tAfterTab")), Came::In)
            .look(|seen| {
                // A tab itself has no letter in the slide's font: it is drawn as an empty box.
                let words = seen.words();
                let apart = !words.contains("BeforeTabAfterTab");
                wrong_unless(apart && !words.contains('\t'), "the tab shows as an empty box")
            }),
        Case::new("C7", "space between letters", &["SpacedLetters"], run("spc=\"600\"", "", "SpacedLetters"), Came::In)
            .look(|seen| wrong_unless(seen.style("SpacedLetters").and_then(|s| s.letter_spacing).is_some_and(|s| s > 0.0), "no space between the letters")),
        Case::new("C8", "highlighted words", &["MarkedWords"], run("", "<a:highlight><a:srgbClr val=\"FFFF00\"/></a:highlight>", "MarkedWords"), Came::In)
            .look(|seen| wrong_unless(seen.looks_of("MarkedWords").and_then(|s| s.highlight) == Some(Rgba::rgb(255, 255, 0)), "no colour behind the words")),
        Case::new("C9a", "words with a shadow", &["ShadowWords"], run("", shadow, "ShadowWords"), Came::In)
            .look(|seen| wrong_unless(seen.style("ShadowWords").and_then(|s| s.shadow) == Some(true), "no shadow")),
        Case::new("C9b", "words with an outline", &["OutlineWords"], run("", &format!("<a:ln w=\"12700\">{RED}</a:ln>"), "OutlineWords"), Came::In)
            .look(|seen| wrong_unless(seen.style("OutlineWords").and_then(|s| s.outline_width).is_some_and(|w| w > 0.0), "no outline")),
        Case::new("C9c", "shape with a shadow", &[], shape_with(&format!("{RED}{shadow}")), Came::In)
            .look(|seen| wrong_unless(named(seen, "Look").is_some_and(|o| o.shadow.is_some()), "no shadow")),
        Case::new("C9f", "words in a gradient of three colours", &["ThreeColours"], run("", three, "ThreeColours"), Came::In)
            .look(|seen| {
                let middle = Rgba::rgb(0x22, 0xCC, 0x22);
                let has = |g: &sp_model::Gradient| g.stops.iter().any(|stop| stop.color == middle);
                wrong_unless(seen.style("ThreeColours").and_then(|s| s.gradient.as_ref()).is_some_and(has), "the colour in the middle is gone")
            }),
        Case::new("C9d", "words in a gradient", &["GradientWords"], run("", &two_colours, "GradientWords"), Came::In)
            .look(|seen| wrong_unless(seen.style("GradientWords").is_some_and(|s| s.gradient.is_some()), "the words are black")),
        Case::new("C9e", "small capitals", &["SmallCapitals"], run("cap=\"small\"", "", "SmallCapitals"), Came::In)
            .look(|seen| wrong_unless(seen.looks_of("SmallCapitals").and_then(|s| s.capitals) == Some(sp_model::Capitals::Small), "capitals of the full size")),
        Case::new("C10a", "half see-through picture", &[], picture(24, "rId2", "<a:alphaModFix amt=\"50000\"/>", &form("rect")), Came::In)
            .links(green)
            .look(|seen| wrong_unless(seen.pictures().iter().any(|(o, _)| (o.opacity - 0.5).abs() < 0.01), "the picture isn't half see-through")),
        Case::new("C10b", "picture made grey", &[], picture(24, "rId2", "<a:grayscl/>", &form("rect")), Came::In)
            .links(green)
            .look(|seen| wrong_unless(seen.pictures().iter().any(|(_, [r, g, b])| r == g && g == b), "the picture keeps its colours")),
        Case::new("C10c", "picture cut to a circle", &[], picture(24, "rId2", "", &form("ellipse")), Came::In)
            .links(green)
            .look(|seen| {
                let cut = |o: &Object| matches!(&o.kind, ObjectKind::Image { mask, .. } if *mask != sp_model::ImageMask::None);
                wrong_unless(seen.pictures().iter().any(|(o, _)| cut(o)), "the picture has its corners")
            }),
        Case::new("C10d", "picture cut to an oval", &[], picture(24, "rId2", "", &form("ellipse")).replace("cx=\"2000000\"", "cx=\"3000000\""), Came::In)
            .links(green)
            .look(|seen| {
                wrong_unless(seen.pictures().iter().any(|(o, _)| o.outline.is_some()), "the picture has its corners")
            }),
        Case::new("C11", "gradient of three colours", &[], shape_with(three), Came::In)
            .look(|seen| {
                let middle = Rgba::rgb(0x22, 0xCC, 0x22);
                let has = |o: &Object| o.fill == Some(middle) || o.gradient.as_ref().is_some_and(|g| g.stops.iter().any(|stop| stop.color == middle));
                wrong_unless(seen.slide.objects.iter().any(has), "the colour in the middle is gone")
            }),
        Case::new(
            "C12",
            "pattern fill",
            &[],
            shape_with("<a:pattFill prst=\"dkUpDiag\"><a:fgClr><a:srgbClr val=\"CC2222\"/></a:fgClr><a:bgClr><a:srgbClr val=\"FFFFFF\"/></a:bgClr></a:pattFill>"),
            Came::In,
        )
        .look(|seen| {
            let drawn = |o: &Object| o.fill.is_none() && matches!(o.kind, ObjectKind::Image { .. });
            wrong_unless(named(seen, "Look").is_some_and(drawn), "one colour all over")
        }),
        Case::new("C13", "a font this computer doesn't have", &["StrangeFont"], run("", "<a:latin typeface=\"No Such Font\"/>", "StrangeFont"), Came::In)
            .look(|seen| wrong_unless(seen.style("StrangeFont").and_then(|s| s.font_family.as_deref()) == Some("No Such Font"), "the font's name is gone")),
        Case::new("C14", "words that are a link", &["LinkedWords"], run("", "<a:hlinkClick r:id=\"rId2\"/>", "LinkedWords"), Came::In)
            .links(&[("rId2", "hyperlink", "https://example.org/")])
            .look(|seen| {
                let look = seen.style("LinkedWords").map(|s| (s.underline, s.fill));
                wrong_unless(look == Some((Some(true), Some(Rgba::rgb(0, 0, 255)))), "drawn as plain words")
            }),
        Case::new("C15", "dashed outline", &[], shape_with(&format!("<a:noFill/><a:ln w=\"38100\">{RED}<a:prstDash val=\"dash\"/></a:ln>")), Came::In)
            .look(|seen| {
                let dashed = |o: &Object| o.line_look.as_ref().is_some_and(|look| look.dashes == [4.0, 3.0]);
                wrong_unless(named(seen, "Look").is_some_and(dashed), "the outline is one line")
            }),
        Case::new("C16", "words turned with their shape", &["TiltedWords"], words(&plain("TiltedWords")).replace("<a:xfrm>", "<a:xfrm rot=\"2700000\">"), Came::In)
            .look(|seen| wrong_unless(seen.with("TiltedWords").is_some_and(|o| near(o.rotation, 45.0)), "not turned")),
    ]
}

fn everything() -> Vec<Case> {
    [left_out(), unsaid(), looks()].into_iter().flatten().collect()
}

// ---- whole files -------------------------------------------------------------------------

/// What differs between the files.
struct How {
    size: (i64, i64),
    /// Follows the size in the presentation's own part.
    listed: &'static str,
    extra: Vec<(String, Vec<u8>)>,
}

impl How {
    fn wide() -> How {
        How { size: (9_144_000, 5_143_500), listed: "", extra: Vec::new() }
    }
}

fn linked(of: &str, links: &[(&str, &str, &str)]) -> (String, Vec<u8>) {
    let (folder, file) = of.rsplit_once('/').unwrap_or(("", of));
    let list: String = links
        .iter()
        .map(|(id, kind, target)| {
            let kind = if kind.contains("://") { (*kind).to_owned() } else { format!("{REL}/{kind}") };
            let outside = if target.contains("://") { " TargetMode=\"External\"" } else { "" };
            format!("<Relationship Id=\"{id}\" Type=\"{kind}\" Target=\"{target}\"{outside}/>")
        })
        .collect();
    let name = format!("{folder}/_rels/{file}.rels");
    part(
        name.trim_start_matches('/'),
        &format!(
            "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{list}</Relationships>"
        ),
    )
}

/// The list of what each part is, which a program that opens the file needs.
fn kinds(parts: &[(String, Vec<u8>)]) -> (String, Vec<u8>) {
    let own = |name: &str| {
        let office = "application/vnd.openxmlformats-officedocument";
        let file = name.rsplit('/').next().unwrap_or(name);
        let kind = match file.trim_end_matches(".xml").trim_end_matches(char::is_numeric) {
            "presentation" => "presentationml.presentation.main",
            "slide" => "presentationml.slide",
            "slideLayout" => "presentationml.slideLayout",
            "slideMaster" => "presentationml.slideMaster",
            "notesSlide" => "presentationml.notesSlide",
            "comment" => "presentationml.comments",
            "commentAuthors" => "presentationml.commentAuthors",
            "theme" => "theme",
            "chart" => "drawingml.chart",
            "data" => "drawingml.diagramData",
            "layout" => "drawingml.diagramLayout",
            "quickStyle" => "drawingml.diagramStyle",
            "colors" => "drawingml.diagramColors",
            "drawing" => return Some("application/vnd.ms-office.drawingml.diagramDrawing+xml".to_owned()),
            "ink" => return Some("application/inkml+xml".to_owned()),
            _ => return None,
        };
        Some(format!("{office}.{kind}+xml"))
    };
    let mut list: String = [
        ("rels", "application/vnd.openxmlformats-package.relationships+xml"),
        ("xml", "application/xml"),
        ("png", "image/png"),
        ("jpeg", "image/jpeg"),
        ("gif", "image/gif"),
        ("bmp", "image/bmp"),
        ("tiff", "image/tiff"),
        ("emf", "image/x-emf"),
        ("wmf", "image/x-wmf"),
        ("svg", "image/svg+xml"),
        ("mp4", "video/mp4"),
        ("wav", "audio/wav"),
    ]
    .iter()
    .map(|(ending, kind)| format!("<Default Extension=\"{ending}\" ContentType=\"{kind}\"/>"))
    .collect();
    for (name, _) in parts.iter().filter(|(name, _)| name.ends_with(".xml")) {
        if let Some(kind) = own(name) {
            list.push_str(&format!("<Override PartName=\"/{name}\" ContentType=\"{kind}\"/>"));
        }
    }
    part(
        "[Content_Types].xml",
        &format!("<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">{list}</Types>"),
    )
}

/// The parts of a whole file with these slides, made to be opened by any program that opens a
/// `.pptx`: a master, a layout and a theme, whose third background is a picture.
fn deck_parts(cases: &[Case], how: How) -> Vec<(String, Vec<u8>)> {
    let tree = |shapes: &str| {
        format!(
            "<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree>"
        )
    };
    let colours: String = [
        ("dk1", "000000"),
        ("lt1", "FFFFFF"),
        ("dk2", "1F497D"),
        ("lt2", "EEECE1"),
        ("accent1", "4F81BD"),
        ("accent2", "C0504D"),
        ("accent3", "9BBB59"),
        ("accent4", "8064A2"),
        ("accent5", "4BACC6"),
        ("accent6", "F79646"),
        ("hlink", "0000FF"),
        ("folHlink", "800080"),
    ]
    .iter()
    .map(|(name, colour)| format!("<a:{name}><a:srgbClr val=\"{colour}\"/></a:{name}>"))
    .collect();
    let face = "<a:latin typeface=\"Verdana\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/>";
    let of_colour = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = format!("<a:ln w=\"9525\">{of_colour}</a:ln>");
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    let styles = "<a:lvl1pPr><a:defRPr sz=\"1800\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl1pPr>";
    let title = text_shape(
        "Title",
        "<p:ph type=\"title\"/>",
        &xfrm(457_200, 205_979, 8_229_600, 700_000),
        "<a:p><a:endParaRPr lang=\"en-US\"/></a:p>",
    );
    let body = text_shape(
        "Body",
        "<p:ph type=\"body\" idx=\"1\"/>",
        &xfrm(457_200, 1_200_150, 8_229_600, 3_394_472),
        "<a:p><a:endParaRPr lang=\"en-US\"/></a:p>",
    )
    .replace("id=\"2\"", "id=\"3\"");
    let shown = tree(&(title + &body));
    let count = cases.len();
    let ids: String = (0..count).map(|n| format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 256 + n, n + 10)).collect();
    let mut parts = vec![
        part(
            "ppt/presentation.xml",
            &format!(
                "<p:presentation {FULL_NS}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst>\
                 <p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/><p:defaultTextStyle>{styles}</p:defaultTextStyle>{}</p:presentation>",
                how.size.0, how.size.1, how.listed
            ),
        ),
        part(
            "ppt/slideMasters/slideMaster1.xml",
            &format!(
                "<p:sldMaster {FULL_NS}><p:cSld><p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg>{shown}</p:cSld>\
                 <p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>\
                 <p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst>\
                 <p:txStyles><p:titleStyle>{styles}</p:titleStyle><p:bodyStyle>{styles}</p:bodyStyle><p:otherStyle>{styles}</p:otherStyle></p:txStyles></p:sldMaster>"
            ),
        ),
        linked(
            "ppt/slideMasters/slideMaster1.xml",
            &[("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"), ("rId2", "theme", "../theme/theme1.xml")],
        ),
        part(
            "ppt/slideLayouts/slideLayout1.xml",
            &format!(
                "<p:sldLayout {FULL_NS} type=\"obj\"><p:cSld name=\"One\">{shown}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"
            ),
        ),
        linked("ppt/slideLayouts/slideLayout1.xml", &[("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")]),
        part(
            "ppt/theme/theme1.xml",
            &format!(
                "<a:theme {FULL_NS} name=\"Made up\"><a:themeElements><a:clrScheme name=\"Made up\">{colours}</a:clrScheme>\
                 <a:fontScheme name=\"Made up\"><a:majorFont>{face}</a:majorFont><a:minorFont>{face}</a:minorFont></a:fontScheme>\
                 <a:fmtScheme name=\"Made up\"><a:fillStyleLst>{of_colour}{of_colour}{of_colour}</a:fillStyleLst><a:lnStyleLst>{line}{line}{line}</a:lnStyleLst>\
                 <a:effectStyleLst>{effect}{effect}{effect}</a:effectStyleLst><a:bgFillStyleLst>{of_colour}{of_colour}<a:blipFill><a:blip r:embed=\"rId1\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></a:bgFillStyleLst>\
                 </a:fmtScheme></a:themeElements></a:theme>"
            ),
        ),
        linked("ppt/theme/theme1.xml", &[("rId1", "image", "../media/blue.png")]),
        linked("", &[("rId1", "officeDocument", "ppt/presentation.xml")]),
    ];
    let names: Vec<(String, String)> =
        (0..count).map(|n| (format!("rId{}", n + 10), format!("slides/slide{}.xml", n + 1))).collect();
    let mut links = vec![("rId1", "slideMaster", "slideMasters/slideMaster1.xml")];
    links.extend(names.iter().map(|(id, path)| (id.as_str(), "slide", path.as_str())));
    if how.extra.iter().any(|(name, _)| name == "ppt/commentAuthors.xml") {
        links.push(("rId2", "commentAuthors", "commentAuthors.xml"));
    }
    parts.push(linked("ppt/presentation.xml", &links));
    for (n, case) in cases.iter().enumerate() {
        let caption = text_shape(
            "Caption",
            "",
            &xfrm(200_000, 100_000, 8_700_000, 400_000),
            &plain(&format!("{}: {}", case.id, case.what)),
        )
        .replace("id=\"2\"", "id=\"9\"");
        let name = format!("ppt/slides/slide{}.xml", n + 1);
        let hidden = if case.id == "D5b" { "show=\"0\"" } else { "" };
        parts.push(part(
            &name,
            &format!(
                "<p:sld {FULL_NS} {hidden}><p:cSld>{}{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{}</p:sld>",
                case.background,
                tree(&(caption + &case.shapes)),
                case.after
            ),
        ));
        let mut links = vec![("rIdL", "slideLayout", "../slideLayouts/slideLayout1.xml")];
        links.extend(case.links.iter().copied());
        parts.push(linked(&name, &links));
    }
    parts.extend(their_parts());
    parts.extend(how.extra);
    let kinds = kinds(&parts);
    parts.insert(0, kinds);
    parts
}

/// Looks at what was read, and says what is wrong with it.
type LookAtRead = fn(&Read) -> Result<(), Bad>;

/// A file of its own, for what is about the file and not a slide.
struct Whole {
    id: &'static str,
    what: &'static str,
    file: &'static str,
    bytes: Vec<u8>,
    words: Vec<&'static str>,
    look: Option<LookAtRead>,
    /// What the notice has to say, for a file that can't come in.
    says: Option<&'static str>,
    today: Came,
}

/// The same text in every part, changed.
fn each_part(mut parts: Vec<(String, Vec<u8>)>, change: impl Fn(&str, String) -> Vec<u8>) -> Vec<(String, Vec<u8>)> {
    for (name, bytes) in parts.iter_mut().filter(|(name, _)| name.ends_with(".xml") || name.ends_with(".rels")) {
        *bytes = change(name, String::from_utf8(std::mem::take(bytes)).unwrap());
    }
    parts
}

fn whole_files() -> Vec<Whole> {
    let simple = |id, word: &'static str| Case::new(id, "words", &[], words(&plain(word)), Came::In);
    let deck = |id, word, how| deck_parts(&[simple(id, word)], how);
    let of = |id, what, file, bytes, words: &[&'static str], today| Whole {
        id,
        what,
        file,
        bytes,
        words: words.to_vec(),
        look: None,
        says: None,
        today,
    };
    let strict = each_part(deck("D1", "StrictWords", How::wide()), |_, text| {
        text.replace("http://schemas.openxmlformats.org/drawingml/2006/", "http://purl.oclc.org/ooxml/drawingml/")
            .replace(
                "http://schemas.openxmlformats.org/presentationml/2006/",
                "http://purl.oclc.org/ooxml/presentationml/",
            )
            .replace(
                "http://schemas.openxmlformats.org/officeDocument/2006/",
                "http://purl.oclc.org/ooxml/officeDocument/",
            )
            .into_bytes()
    });
    let rooted = each_part(deck("D2a", "RootedWords", How::wide()), |name, text| {
        if !name.ends_with(".rels") || name.starts_with("_rels") {
            return text.into_bytes();
        }
        text.replace("Target=\"../", "Target=\"/ppt/").replace("Target=\"slide", "Target=\"/ppt/slide").into_bytes()
    });
    let marked = each_part(deck("D2b", "MarkedOrder", How::wide()), |_, text| format!("\u{feff}{text}").into_bytes());
    let wide_letters = each_part(deck("D2c", "WideLetters", How::wide()), |name, text| {
        if name.contains("slides/slide") && name.ends_with(".xml") {
            let text = text.replace("<?xml version=\"1.0\"?>", "<?xml version=\"1.0\" encoding=\"UTF-16\"?>");
            [0xFEFF].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect()
        } else {
            text.into_bytes()
        }
    });
    let mut other_case = deck("D2d", "OtherCase", How::wide());
    for (name, _) in &mut other_case {
        *name = name.replace("ppt/slides/slide1.xml", "ppt/Slides/Slide1.xml");
    }
    // What is left of a file with a password: another container, with the package locked inside.
    let mut locked = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    locked.resize(1024, 0);
    locked.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
    locked.resize(4096, 0);

    let said = part(
        "ppt/commentAuthors.xml",
        &format!(
            "<p:cmAuthorLst {FULL_NS}><p:cmAuthor id=\"0\" name=\"Somebody\" initials=\"S\" lastIdx=\"1\" clrIdx=\"0\"/></p:cmAuthorLst>"
        ),
    );
    let comment = part(
        "ppt/comments/comment1.xml",
        &format!(
            "<p:cmLst {FULL_NS}><p:cm authorId=\"0\" dt=\"2026-12-27T10:00:00.000\" idx=\"1\"><p:pos x=\"10\" y=\"10\"/><p:text>CommentWords</p:text></p:cm></p:cmLst>"
        ),
    );
    let notes = |body: &str| {
        part(
            "ppt/notesSlides/notesSlide1.xml",
            &format!(
                "<p:notes {FULL_NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}</p:spTree></p:cSld></p:notes>",
                text_shape("Notes", "<p:ph type=\"body\" idx=\"1\"/>", "", body)
            ),
        )
    };
    let with_notes: &[(&str, &str, &str)] = &[("rIdN", "notesSlide", "../notesSlides/notesSlide1.xml")];
    let noted = |id, word, body: &str| {
        deck_parts(&[simple(id, word).links(with_notes)], How { extra: vec![notes(body)], ..How::wide() })
    };
    let sections = "<p:extLst><p:ext uri=\"{521415D9-36F7-43E2-AB2F-B90AF26B5E84}\"><p14:sectionLst><p14:section name=\"SectionName\" id=\"{6F9619FF-8B86-D011-B42D-00CF4FC964FF}\"><p14:sldIdLst><p14:sldId id=\"256\"/></p14:sldIdLst></p14:section></p14:sectionLst></p:ext></p:extLst>";

    // The words' box is as high for its width as it was, and on the slide.
    let in_shape: LookAtRead = |read| {
        let frame =
            read.slides.first().and_then(|s| s.objects.iter().find(|o| o.name == "Words 10")).and_then(|o| o.frame);
        let right = frame.is_some_and(|f| {
            near(f.w / f.h * 100.0, 6_000_000.0 / 700_000.0 * 100.0) && f.x >= 0.0 && f.x + f.w <= 1920.0
        });
        wrong_unless(right, "the words' box is out of shape")
    };
    let sized = |id, word, size| deck(id, word, How { size, ..How::wide() });
    let mut all = vec![
        of("D1", "strict file", "strict.pptx", zipped(&strict), &["StrictWords"], Came::In),
        of("D2a", "links from the root of the file", "rooted.pptx", zipped(&rooted), &["RootedWords"], Came::In),
        of("D2b", "parts that start with a byte order mark", "bom.pptx", zipped(&marked), &["MarkedOrder"], Came::In),
        of("D2c", "slide written in UTF-16", "utf16.pptx", zipped(&wide_letters), &["WideLetters"], Came::In),
        of(
            "D2d",
            "part named in other capitals than its link",
            "capitals.pptx",
            zipped(&other_case),
            &["OtherCase"],
            Came::In,
        ),
        of("D4", "file with a password", "locked.pptx", locked, &[], Came::Marked),
        of(
            "D5a",
            "sections",
            "sections.pptx",
            zipped(&deck("D5a", "InSection", How { listed: sections, ..How::wide() })),
            &["InSection"],
            Came::Lost,
        ),
        of(
            "D5b",
            "hidden slide",
            "hidden.pptx",
            zipped(&deck("D5b", "HiddenSlide", How::wide())),
            &["HiddenSlide"],
            Came::In,
        ),
        of(
            "D5c",
            "notes",
            "notes.pptx",
            zipped(&noted("D5c", "NotedSlide", &(plain("NoteOne") + &plain("NoteTwo")))),
            &["NotedSlide"],
            Came::In,
        ),
        of(
            "D5d",
            "notes with a line break in a paragraph",
            "notes-break.pptx",
            zipped(&noted(
                "D5d",
                "BrokenNotes",
                "<a:p><a:r><a:t>NoteOver</a:t></a:r><a:br/><a:r><a:t>NoteUnder</a:t></a:r></a:p>",
            )),
            &["BrokenNotes"],
            Came::In,
        ),
        of(
            "D5e",
            "comments",
            "comments.pptx",
            zipped(&deck_parts(
                &[simple("D5e", "CommentedSlide").links(&[("rIdC", "comments", "../comments/comment1.xml")])],
                How { extra: vec![said, comment], ..How::wide() },
            )),
            &["CommentedSlide"],
            Came::Lost,
        ),
        of(
            "D6a",
            "4:3 slides",
            "four-three.pptx",
            zipped(&sized("D6a", "FourByThree", (9_144_000, 6_858_000))),
            &["FourByThree"],
            Came::In,
        ),
        of(
            "D6b",
            "16:10 slides",
            "sixteen-ten.pptx",
            zipped(&sized("D6b", "SixteenByTen", (9_144_000, 5_715_000))),
            &["SixteenByTen"],
            Came::In,
        ),
        of(
            "D6c",
            "upright slides",
            "upright.pptx",
            zipped(&sized("D6c", "UprightSlide", (6_858_000, 12_192_000))),
            &["UprightSlide"],
            Came::In,
        ),
        of(
            "D7a",
            "Cyrillic words",
            "cyrillic.pptx",
            zipped(&deck("D7a", "ПробаСлова Ёжик Їжак", How::wide())),
            &["ПробаСлова Ёжик Їжак"],
            Came::In,
        ),
        of(
            "D7b",
            "words from right to left",
            "right-to-left.pptx",
            zipped(&deck_parts(
                &[Case::new(
                    "D7b",
                    "words",
                    &[],
                    words(&p("<a:pPr algn=\"r\" rtl=\"1\"/>", ("", ""), "מילהאחת")),
                    Came::In,
                )],
                How::wide(),
            )),
            &["מילהאחת"],
            Came::In,
        ),
    ];
    let mut look = |id: &str, look: LookAtRead| all.iter_mut().find(|w| w.id == id).unwrap().look = Some(look);
    look("D5a", |read| lost_unless(format!("{read:?}").contains("SectionName"), "the section's name"));
    look("D5b", |read| wrong_unless(read.slides.iter().all(|s| !s.enabled), "the slide isn't hidden"));
    look("D5c", |read| wrong_unless(read.slides[0].notes.as_deref() == Some("NoteOne\nNoteTwo"), "the notes"));
    look("D5d", |read| {
        wrong_unless(
            read.slides[0].notes.as_deref() == Some("NoteOver\nNoteUnder"),
            "two lines run together in the notes",
        )
    });
    look("D5e", |read| lost_unless(format!("{read:?}").contains("CommentWords"), "the comment"));
    for id in ["D6a", "D6b", "D6c"] {
        look(id, in_shape);
    }
    look("D7b", |read| {
        let right = read.slides[0]
            .objects
            .iter()
            .any(|o| matches!(&o.kind, ObjectKind::Text { style, .. } if style.align == Some(Align::Right)));
        wrong_unless(right, "the words don't stand at the right")
    });
    all.iter_mut().find(|w| w.id == "D4").unwrap().says = Some("password");
    all
}

// ---- the table ---------------------------------------------------------------------------

/// One line of the table: the feature, what became of it, what it is today, and why.
struct Line {
    id: &'static str,
    what: &'static str,
    came: Came,
    today: Came,
    why: String,
}

/// What became of a slide or a file: words that are missing, what a look at it found, and whether
/// the slide says it is to be checked.
fn judged(missing: Vec<&str>, found: Result<(), Bad>, flags: &str) -> (Came, String) {
    let mut why = Vec::new();
    let mut came = Came::In;
    if let Err(bad) = found {
        let (what, said) = match bad {
            Lost(said) => (Came::Lost, format!("lost: {said}")),
            Wrong(said) => (Came::Wrong, said.to_owned()),
        };
        came = what;
        why.push(said);
    }
    if !missing.is_empty() {
        came = Came::Lost;
        why.push(format!("no {}", missing.join(", ")));
    }
    if !flags.is_empty() {
        came = Came::Marked;
        why.push(format!("says: {flags}"));
    }
    (came, why.join("; "))
}

/// A folder for the pictures of one test, deleted when it is done.
struct Kept(std::path::PathBuf);

impl Kept {
    fn new() -> Kept {
        let folder = crate::test_folder::folder().join(format!("sp-everything-{}", sp_model::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        Kept(folder)
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn slides_table() -> Vec<Line> {
    let kept = Kept::new();
    let cases = everything();
    let read =
        crate::deck::read_pptx(&zipped(&deck_parts(&cases, How::wide())), "Everything.pptx", &kept.0, &on).unwrap();
    assert_eq!(read.slides.len(), cases.len());
    let mut lines = Vec::new();
    for (at, (case, slide)) in cases.iter().zip(&read.slides).enumerate() {
        let seen = Seen { slide, folder: &kept.0 };
        let words = seen.words();
        let missing = case.words.iter().copied().filter(|word| !words.contains(word)).collect();
        let flags = read.check.iter().find(|(n, _)| *n == at + 1).map(|(_, why)| why.join(", ")).unwrap_or_default();
        let (came, why) = judged(missing, case.look.map_or(Ok(()), |look| look(&seen)), &flags);
        lines.push(Line { id: case.id, what: case.what, came, today: case.today, why });
    }
    lines
}

fn files_table() -> Vec<Line> {
    let kept = Kept::new();
    let mut lines = Vec::new();
    for whole in whole_files() {
        let (came, why) = match crate::deck::read_pptx(&whole.bytes, whole.file, &kept.0, &on) {
            Err(said) => match whole.says {
                Some(word) if !said.contains(word) => (Came::Wrong, format!("the notice doesn't say why: {said}")),
                _ => (Came::Marked, format!("says: {said}")),
            },
            Ok(read) => {
                let words: String = read
                    .slides
                    .iter()
                    .map(|slide| Seen { slide, folder: &kept.0 }.words())
                    .collect::<Vec<_>>()
                    .join("\n");
                let missing: Vec<&str> = whole.words.iter().copied().filter(|word| !words.contains(word)).collect();
                let flags = read.check.iter().map(|(_, why)| why.join(", ")).collect::<Vec<_>>().join(", ");
                let found = whole.look.filter(|_| !read.slides.is_empty()).map_or(Ok(()), |look| look(&read));
                judged(missing, found, &flags)
            }
        };
        lines.push(Line { id: whole.id, what: whole.what, came, today: whole.today, why });
    }
    // The other endings the same kind of file is saved under.
    for (id, what, file, today) in [
        ("D3a", "show (.ppsx)", "a.ppsx", Came::In),
        ("D3b", "deck with macros (.pptm)", "a.pptm", Came::In),
        ("D3c", "show with macros (.ppsm)", "a.ppsm", Came::In),
        ("D3d", "template (.potx)", "a.potx", Came::In),
    ] {
        let taken = crate::deck::is_presentation_file(Path::new(file)) && crate::deck::reads_as_slides(Path::new(file));
        let (came, why) = if taken { (Came::In, "") } else { (Came::Marked, "not taken as a presentation") };
        lines.push(Line { id, what, came, today, why: why.to_owned() });
    }
    lines
}

/// What the slide or the file says of each thing that is marked: another mark on the same slide
/// says nothing of it.
#[rustfmt::skip]
const SAID: &[(&str, &str)] = &[
    ("A1b", "a diagram's points came in as boxes, not in its own form"),
    ("A4e", "a shape couldn't be drawn"),
    ("A5a", "a picture couldn't be read"),
    ("A5b", "a picture couldn't be read"),
    ("A5c", "a picture couldn't be read"),
    ("A6a", "embedded sound or video didn't come in"),
    ("A6b", "embedded sound or video didn't come in"),
    ("B1a", "an equation came in as its picture"),
    ("B1b", "an equation came in as its picture"),
    ("B6a", "an embedded object came in as its picture"),
    ("B6b", "something couldn't come in"),
    ("B6c", "something couldn't come in, some words couldn't come in"),
    ("B8a", "some words couldn't come in"),
    ("B8b", "a picture has no place on its slide"),
    ("C4b", "bent words came in straight"),
    ("D4", "locked.pptx has a password. Save a copy without one, then import that."),
];

/// Each thing a deck can hold comes to what the lists above say it does. When a change of the
/// reader makes this fail for the better, the list is what to change.
#[test]
fn everything_a_deck_can_hold_comes_to_what_is_written_here() {
    let changed: Vec<String> = slides_table()
        .iter()
        .chain(&files_table())
        .filter(|line| line.came != line.today)
        .map(|line| format!("{} {}: {:?}, not {:?} ({})", line.id, line.what, line.came, line.today, line.why))
        .collect();
    assert!(changed.is_empty(), "\n{}", changed.join("\n"));
    let said: Vec<(&str, String)> = slides_table()
        .iter()
        .chain(&files_table())
        .filter(|line| line.came == Came::Marked)
        .filter_map(|line| Some((line.id, line.why.split_once("says: ")?.1.to_owned())))
        .collect();
    let said: Vec<(&str, &str)> = said.iter().map(|(id, why)| (*id, why.as_str())).collect();
    assert_eq!(said, SAID);
}

/// Testing aid: prints the whole table.
#[test]
#[ignore = "prints what becomes of everything a deck can hold"]
fn the_table_of_everything() {
    for line in slides_table().iter().chain(&files_table()) {
        eprintln!("| {} | {} | {:?} | {} |", line.id, line.what, line.came, line.why);
    }
}

/// Testing aid: `SP_WRITE_EVERYTHING_PPTX=<folder>` writes the decks as files.
#[test]
#[ignore = "writes the decks to try programs with; needs SP_WRITE_EVERYTHING_PPTX"]
fn write_the_everything_decks() {
    let Some(folder) = std::env::var_os("SP_WRITE_EVERYTHING_PPTX").map(std::path::PathBuf::from) else { return };
    std::fs::write(folder.join("everything.pptx"), zipped(&deck_parts(&everything(), How::wide()))).unwrap();
    for whole in whole_files() {
        std::fs::write(folder.join(whole.file), whole.bytes).unwrap();
    }
}

/// Testing aid: `SP_SURVEY_PPTX=<file>` prints what one deck comes to as a line of JSON, for a
/// survey of many: each in a process of its own, so one that is broken stops no other.
#[test]
#[ignore = "reads the deck SP_SURVEY_PPTX names and prints what it came to"]
fn survey_a_deck() {
    let Some(file) = std::env::var_os("SP_SURVEY_PPTX") else { return };
    let bytes = std::fs::read(&file).unwrap();
    let kept = Kept::new();
    let started = std::time::Instant::now();
    let read = crate::deck::read_pptx(&bytes, "Deck.pptx", &kept.0, &on);
    let ms = started.elapsed().as_millis() as u64;
    let line = match read {
        Err(said) => serde_json::json!({ "ms": ms, "error": said }),
        Ok(read) => {
            let slides: Vec<_> = read
                .slides
                .iter()
                .enumerate()
                .map(|(at, slide)| {
                    let count = |of: fn(&ObjectKind) -> bool| slide.objects.iter().filter(|o| of(&o.kind)).count();
                    let flags = read.check.iter().find(|(n, _)| *n == at + 1).map(|(_, why)| why.clone());
                    serde_json::json!({
                        "words": Seen { slide, folder: &kept.0 }.words(),
                        "images": count(|kind| matches!(kind, ObjectKind::Image { .. })),
                        "shapes": count(|kind| matches!(kind, ObjectKind::Shape { .. })),
                        "flags": flags.unwrap_or_default(),
                        "notes": slide.notes,
                    })
                })
                .collect();
            serde_json::json!({ "ms": ms, "all": read.all, "slides": slides })
        }
    };
    println!("\nSURVEY {line}");
}
