//! Pictures before lines ([`crate::pptx::signs`]).

use super::*;

fn png(side: u32, dot: impl Fn(u32) -> [u8; 4]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let dots = (0..side * side).flat_map(dot).collect();
    image::RgbaImage::from_raw(side, side, dots).unwrap().write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn flat(colour: [u8; 4]) -> Vec<u8> {
    png(12, |_| colour)
}

const UNREAD: &str = "a picture couldn't be read";
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn line(inside: &str, words: &str) -> String {
    format!("<a:p><a:pPr>{inside}</a:pPr><a:r><a:t>{words}</a:t></a:r></a:p>")
}

const BLIP: &str = "<a:buBlip><a:blip r:embed=\"rId2\"/></a:buBlip>";

/// A slide with these words in a box, on which `rId2` is this picture.
fn deck(words: &str, picture: Vec<u8>) -> Vec<u8> {
    let shape = text_shape("T", "", &xfrm(0, 0, 4_000_000, 2_000_000), words);
    frame(
        &[(String::new(), slide("", "", &shape), vec![("rId2", "image", "../media/image1.png")])],
        vec![("ppt/media/image1.png".to_owned(), picture)],
    )
}

/// The first dot of the picture before each line of the slide's boxes, and how large it is.
fn before(deck: &[u8]) -> Vec<Option<([u8; 4], u32)>> {
    before_with(deck, &[])
}

/// The same of a deck whose slide is named for this.
fn before_with(deck: &[u8], check: &[&str]) -> Vec<Option<([u8; 4], u32)>> {
    let read = read(deck, "D.pptx", 300, &mut numbered_saver(), &on).unwrap();
    assert_eq!(read.check.iter().flat_map(|(_, why)| why).collect::<Vec<_>>(), check);
    let lines = read.slides[0].objects.iter().flat_map(|object| object.paragraphs());
    let pictures = lines.map(|own| own.marker_picture.as_ref());
    pictures.map(|own| own.map(|own| (own.pixels()[..4].try_into().unwrap(), own.width()))).collect()
}

#[test]
fn a_picture_stands_before_its_line_and_no_other() {
    let words = [line(BLIP, "One"), line("<a:buNone/>", "Two"), line(BLIP, "Three")].concat();
    assert_eq!(before(&deck(&words, flat(RED))), [Some((RED, 12)), None, Some((RED, 12))]);
    // One with no link, one that can't be read: a dot, and the slide is named. A number has none to lose.
    let none = |inside: &str, picture: Vec<u8>, check: &[&str]| {
        let came = before_with(&deck(&(line(inside, "One") + &line("<a:buNone/>", "Two")), picture), check);
        assert!(came.iter().all(Option::is_none), "{inside}: {came:?}");
    };
    none("<a:buBlip><a:blip r:embed=\"rId9\"/></a:buBlip>", flat(RED), &[UNREAD]);
    none("<a:buBlip/>", flat(RED), &[UNREAD]);
    none(BLIP, b"no picture".to_vec(), &[UNREAD]);
    none("<a:buAutoNum type=\"arabicPeriod\"/>", flat(RED), &[]);
    // (A line without words has no dot to see.)
    let empty = deck(&(line("<a:buNone/>", "One") + "<a:p><a:pPr><a:buBlip/></a:pPr></a:p>"), flat(RED));
    before_with(&empty, &[]);
}

/// A master's list names its picture by an id of the master's own, which on the slide is another one's.
#[test]
fn a_picture_the_masters_list_names_is_the_masters() {
    let body = text_shape("B", "<p:ph type=\"body\" idx=\"1\"/>", &xfrm(0, 0, 4_000_000, 2_000_000), &line("", "One"));
    let mut parts = unzip_all(&frame(
        &[(String::new(), slide("", "", &body), vec![("rId2", "image", "../media/image1.png")])],
        vec![("ppt/media/image1.png".to_owned(), flat(RED)), ("ppt/media/image2.png".to_owned(), flat(BLUE))],
    ));
    let mut of = |name: &str, change: &dyn Fn(String) -> String| {
        let part = &mut parts.iter_mut().find(|(at, _)| at == name).unwrap_or_else(|| panic!("{name}")).1;
        *part = change(String::from_utf8(part.clone()).unwrap()).into_bytes();
    };
    of("ppt/slideMasters/slideMaster1.xml", &|xml| {
        assert!(xml.contains("<a:buChar char=\"&#8226;\"/>"));
        xml.replace("<a:buChar char=\"&#8226;\"/>", BLIP)
    });
    of("ppt/slideMasters/_rels/slideMaster1.xml.rels", &|xml| {
        assert!(!xml.contains("\"rId2\""), "{xml}");
        let own =
            format!("<Relationship Id=\"rId2\" Type=\"{REL}/image\" Target=\"../media/image2.png\"/></Relationships>");
        xml.replace("</Relationships>", &own)
    });
    assert_eq!(before(&zipped(&parts)), [Some((BLUE, 12))]);
}

#[test]
fn a_large_picture_comes_in_small_and_is_read_once() {
    let came = before(&deck(&line(BLIP, "One"), png(300, |_| RED)));
    assert_eq!(came, [Some((RED, 96))]);
    // One of noise is made smaller until it is short enough.
    let noise = |at: u32| at.wrapping_mul(2_654_435_761).rotate_left(at % 31).to_le_bytes();
    let came = before(&deck(&line(BLIP, "One"), png(300, noise)));
    assert!(matches!(came[..], [Some((_, 16..96))]), "{came:?}");
    let many = line(BLIP, "One").repeat(40);
    let (read, held) = read_counted(&deck(&many, flat(RED)), MOST, &on);
    assert!(read.unwrap().slides[0].objects[1].paragraphs().iter().all(|own| own.marker_picture.is_some()));
    assert_eq!(held.cut, 1);
}

#[test]
fn a_slide_with_too_many_has_dots_in_the_box_past_them() {
    let noise = |at: u32| at.wrapping_mul(2_654_435_761).rotate_left(at % 31).to_le_bytes();
    let shape = text_shape("T", "", &xfrm(0, 0, 4_000_000, 2_000_000), &line(BLIP, "One").repeat(15));
    let deck = frame(
        &[(String::new(), slide("", "", &shape.repeat(6)), vec![("rId2", "image", "../media/image1.png")])],
        vec![("ppt/media/image1.png".to_owned(), png(40, noise))],
    );
    let read = read(&deck, "D.pptx", 300, &mut numbered_saver(), &on).unwrap();
    assert_eq!(read.check, [(1, vec![UNREAD.to_owned()])]);
    let pictures = |own: &&ParagraphStyle| own.marker_picture.is_some();
    let of_boxes: Vec<usize> =
        read.slides[0].objects[1..].iter().map(|object| object.paragraphs().iter().filter(pictures).count()).collect();
    assert_eq!(of_boxes.len(), 6);
    assert!(of_boxes[0] == 15 && of_boxes[5] == 0 && of_boxes.iter().all(|n| [0, 15].contains(n)), "{of_boxes:?}");
    let saved = serde_json::to_string(&read.slides[0]).unwrap().len();
    assert!(saved < 200 * 1024, "{saved}: a room's message holds two of them");
}
