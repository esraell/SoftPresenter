//! Old Windows pictures (WMF, EMF) in a deck ([`crate::pptx::metafiles`]), made up here.

use super::*;

/// A WMF that is one bitmap: red over blue, two dots of each.
fn wmf() -> Vec<u8> {
    let rows = [[255, 0, 0, 255, 0, 0, 0, 0], [0, 0, 255, 0, 0, 255, 0, 0]].concat();
    let longs = |all: &[u32]| all.iter().flat_map(|word| word.to_le_bytes()).collect::<Vec<u8>>();
    let words = |all: &[u16]| all.iter().flat_map(|word| word.to_le_bytes()).collect::<Vec<u8>>();
    let picture = [longs(&[40, 2, 2, 24 << 16 | 1, 0, 0, 0, 0, 0, 0]), rows].concat();
    // The rows go from the lowest up: blue, then red.
    let laid = [longs(&[0x00CC_0020]), words(&[0, 2, 2, 0, 0, 50, 100, 0, 0]), picture].concat();
    let mut made = words(&[1, 9, 0x0300, 0, 0, 0, 0, 0, 0]);
    for (kind, inside) in [(0x020B, words(&[0, 0])), (0x020C, words(&[50, 100])), (0x0F43, laid), (0, vec![])] {
        made.extend(longs(&[inside.len() as u32 / 2 + 3]));
        made.extend(words(&[kind]));
        made.extend(inside);
    }
    made
}

/// What a slide with this file as a picture comes to: the picture kept, with its ending, and the marks.
fn came(name: &str, file: Vec<u8>) -> (Vec<(Vec<u8>, String)>, Vec<String>) {
    let picture = format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"4\" name=\"Old\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId2\"/>\
         <a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst=\"rect\"/></p:spPr></p:pic>",
        xfrm(0, 0, 2_000_000, 1_000_000)
    );
    let link = format!("../media/{name}");
    let slides = [0, 1].map(|_| (String::new(), slide("", "", &picture), vec![("rId2", "image", link.as_str())]));
    let deck = frame(&slides, vec![(format!("ppt/media/{name}"), file)]);
    let kept = RefCell::new(Vec::new());
    let mut save = |bytes: &[u8], ending: &str, _: Option<[f32; 4]>| {
        kept.borrow_mut().push((bytes.to_vec(), ending.to_owned()));
        Ok((format!("{}.{ending}", kept.borrow().len()), 1))
    };
    let read = read(&deck, "D.pptx", 300, &mut save, &on).unwrap();
    let marks = read.check.into_iter().flat_map(|(_, why)| why).collect();
    (kept.into_inner(), marks)
}

#[test]
fn an_old_picture_that_is_one_bitmap_comes_in_as_a_png_once() {
    // (The name says EMF: what counts is what is in it.)
    for name in ["old.wmf", "old.emf", "OLD.WMF"] {
        let (kept, marks) = came(name, wmf());
        assert_eq!(marks, Vec::<String>::new(), "{name}");
        let [(png, ending)] = &kept[..] else { panic!("kept once for both slides: {}", kept.len()) };
        assert_eq!(ending, "png");
        let picture = image::load_from_memory(png).unwrap().into_rgba8();
        assert_eq!(picture.dimensions(), (2, 2));
        assert_eq!((picture.get_pixel(0, 0).0, picture.get_pixel(1, 1).0), ([255, 0, 0, 255], [0, 0, 255, 255]));
    }
}

#[test]
fn another_picture_under_such_a_name_comes_in_as_what_it_is() {
    let (kept, marks) = came("clip.emf", picture_bytes());
    assert_eq!((kept, marks), (vec![(picture_bytes(), "png".to_owned())], vec![]));
}

#[test]
fn one_that_cant_be_drawn_or_is_too_large_leaves_the_mark_and_not_more() {
    let unread = vec!["a picture couldn't be read".to_owned(); 2];
    let mut drawn_on = wmf();
    let end = drawn_on.len() - 6;
    // Something after the bitmap that isn't drawn: a flood of colour.
    drawn_on.splice(end..end, [7, 0, 0, 0, 0x48, 0x05, 9, 0, 9, 0, 0, 0, 0, 0]);
    let huge = vec![1; sp_model::metafile::LARGEST + 1];
    for file in [drawn_on, wmf()[..60].to_vec(), Vec::new(), huge] {
        assert_eq!(came("old.wmf", file), (vec![], unread.clone()));
    }
}

#[test]
fn one_of_lines_and_forms_comes_in_drawn_on_nothing() {
    let mut drawn_on = wmf();
    let end = drawn_on.len() - 6;
    let bitmap = 18 + 10 + 10;
    // An ellipse in place of the bitmap: white, with a black line.
    drawn_on.splice(bitmap..end, [7, 0, 0, 0, 0x18, 0x04, 50, 0, 100, 0, 0, 0, 0, 0]);
    let (kept, marks) = came("old.wmf", drawn_on);
    assert_eq!((kept.len(), &kept[0].1[..], marks), (1, "png", vec![]));
    let png = image::load_from_memory(&kept[0].0).unwrap().to_rgba8();
    assert_eq!(png.dimensions(), (1920, 960));
    assert_eq!((png.get_pixel(960, 480).0, png.get_pixel(5, 5).0[3]), ([255; 4], 0));
}
