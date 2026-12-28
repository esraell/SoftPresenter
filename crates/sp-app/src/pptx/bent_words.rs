//! Words the file bends along a curve or pulls into a shape (`a:prstTxWarp`).

use super::*;

/// How the first of these that says something about it bends its words.
fn bent_by<'a, 'i>(chain: &[Node<'a, 'i>]) -> Option<Node<'a, 'i>> {
    let form = chain.iter().find_map(|n| child(child(child(*n, "txBody")?, "bodyPr")?, "prstTxWarp"))?;
    let bends = match form.attribute("prst") {
        None | Some("textNoShape") => false,
        // A straight one, unless its handle was moved: then it leans.
        Some("textPlain") => child(form, "avLst").is_some_and(|handles| {
            let moved = |handle: Node| handle.attribute("fmla").is_some_and(|at| at.trim() != "val 50000");
            handles.children().any(moved)
        }),
        Some(_) => true,
    };
    bends.then_some(form)
}

/// Whether a deck of the older kind bent these words, before it was saved as a `.pptx`.
fn of_the_older_kind(form: Node) -> bool {
    form.parent().is_some_and(|body| flag(body, "fromWordArt") == Some(true))
}

/// Whether the words are more than bent and coloured: solid, or filled with a picture or a pattern.
fn looks_of_their_own(chain: &[Node]) -> bool {
    let Some(body) = chain.first().and_then(|shape| child(*shape, "txBody")) else { return false };
    let solid = child(body, "bodyPr").and_then(|own| child(own, "sp3d"));
    solid.is_some_and(|solid| num(solid, "extrusionH").is_some_and(|deep| deep > 0.0))
        || body.descendants().any(|n| is(n, "rPr") && n.children().any(|f| is(f, "blipFill") || is(f, "pattFill")))
}

impl SlideCx<'_, '_> {
    /// Bends a shape's words as the file has them, and says whether it did: then they keep their box and
    /// their size. The shape is the first of the chain, before what it takes its look from; `form_sides`
    /// is how far in from each side its form keeps its words, and `on_side` whether they are written down
    /// or up its side. The slide is marked where they stay straight, and where they may look different.
    pub(super) fn bend_words(
        &mut self,
        chain: &[Node],
        words: &mut Object,
        form_sides: [f32; 4],
        on_side: bool,
    ) -> bool {
        let Some(form) = bent_by(chain).filter(|_| has_words(chain[0])) else { return false };
        let lines = if on_side { None } else { self.lines_to_go_by(form, words, form_sides) };
        let found = lines.and_then(|lines| Some((self.reader.words_bend(words, &lines)?, lines)));
        let Some((largest, lines)) = found else {
            self.flag(t("notices.pptx.words_bent", "bent words came in straight"));
            return false;
        };
        // (Of a button only the arch over it was seen: further lines go through it and under it.)
        let below = lines.paths().len() == 3
            && matches!(&words.kind, ObjectKind::Text { text, .. } if text.trim().contains('\n'));
        if forms::is_an_unseen_warp(form) || below || looks_of_their_own(chain) {
            self.flag(t("notices.pptx.words_bent_nearly", "bent words may look a little different"));
        }
        words.words_along = Some(lines);
        // Words from a deck of the older kind fill their line whatever their size.
        if of_the_older_kind(form) {
            tables::resize_words(words, largest.min(100.0) as f32);
        }
        if let ObjectKind::Text { style, .. } = &mut words.kind {
            (style.scaling, style.columns) = (Some(Scaling::None), None);
        }
        true
    }

    /// The lines a form bends words by in the box of these, counted as an outline is. Those words run
    /// along are laid inside the box's margins, and those they fill the room between reach its sides.
    fn lines_to_go_by(&self, form: Node, words: &Object, form_sides: [f32; 4]) -> Option<sp_model::Outline> {
        let ObjectKind::Text { style, .. } = &words.kind else { return None };
        let frame = words.frame?;
        let kept_in = forms::is_a_warp_to_run_along(form) && !of_the_older_kind(form);
        let margins = style.margins.filter(|_| kept_in).unwrap_or(form_sides);
        let [left, top, right, bottom] = margins.map(f64::from);
        let (w, h) = (f64::from(frame.w), f64::from(frame.h));
        let size = ((w - left - right).max(1.0), (h - top - bottom).max(1.0));
        let work = form.descendants().len() + FORMULA_NODES + forms::warp_formulas(form);
        if !self.reader.counts.add(|now| &mut now.again, work) {
            return None;
        }
        let inside = forms::warp(form, size)?;
        let place = |[x, y]: [f32; 2]| {
            [((left + f64::from(x) * size.0) / w) as f32, ((top + f64::from(y) * size.1) / h) as f32]
        };
        let lines = sp_model::Outline::new(inside.paths().iter().map(|path| path.moved(place)).collect())?;
        let steps = lines.paths().iter().map(|path| path.steps.len() + PATH_STEPS).sum();
        self.steps_fit(steps).then_some(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    const WORD: &str = "<a:r><a:t>Word</a:t></a:r>";

    fn form(name: &str, handles: &str) -> String {
        format!("<a:prstTxWarp prst=\"{name}\"><a:avLst>{handles}</a:avLst></a:prstTxWarp>")
    }

    fn handle(name: &str, at: &str) -> String {
        format!("<a:gd name=\"{name}\" fmla=\"val {at}\"/>")
    }

    /// A slide with a box of 2000000 by 1000000, its words bent this way.
    fn read_box(form: &str, about: &str, words: &str) -> Read {
        let place = xfrm(0, 0, 2000000, 1000000);
        let shape =
            text_shape("Box", "", &format!("{place}<a:prstGeom prst=\"rect\"/>"), &format!("<a:p>{words}</a:p>"));
        assert!(shape.contains("<a:bodyPr/>"));
        let shape = shape.replace("<a:bodyPr/>", &format!("<a:bodyPr {about}>{form}</a:bodyPr>"));
        read_counted(&one_slide(&shape), MOST, &on).0.unwrap()
    }

    fn said(form: &str, words: &str) -> Vec<String> {
        read_box(form, "", words).check.into_iter().flat_map(|(_, said)| said).collect()
    }

    fn the_box(read: &Read) -> &Object {
        read.slides[0].objects.iter().find(|object| object.name == "Box").unwrap()
    }

    #[test]
    fn a_slide_is_marked_only_where_bent_words_are_not_as_they_were() {
        for bent in [
            form("textArchUp", ""),
            form("textArchUp", &handle("adj", "12795000")),
            "<a:prstTxWarp prst=\"textCircle\"/>".to_owned(),
            form("textPlain", &handle("adj", "30000")),
            form("textInflate", &handle("adj", "20000")),
        ] {
            assert!(said(&bent, WORD).is_empty(), "{bent}: {:?}", said(&bent, WORD));
            assert!(the_box(&read_box(&bent, "", WORD)).words_along.is_some(), "{bent}");
        }
        for straight in
            [String::new(), form("textNoShape", ""), form("textPlain", ""), form("textPlain", &handle("adj", "50000"))]
        {
            assert!(said(&straight, WORD).is_empty(), "{straight}");
            assert!(the_box(&read_box(&straight, "", WORD)).words_along.is_none(), "{straight}");
        }
        assert!(said(&form("textArchUp", ""), "").is_empty(), "no words, nothing to bend");
        let nearly = ["bent words may look a little different"];
        assert_eq!(said(&form("textWave1", &handle("adj1", "12500")), WORD), nearly, "one never seen");
        let filled = "<a:r><a:rPr><a:blipFill><a:blip/></a:blipFill></a:rPr><a:t>Word</a:t></a:r>";
        assert_eq!(said(&form("textArchUp", ""), filled), nearly);
    }

    /// What can't be bent comes in straight, every letter of it, and the slide says so.
    #[test]
    fn what_cannot_be_bent_comes_in_straight_and_marked() {
        let bent = ["bent words came in straight"];
        let long = format!("<a:r><a:t>{}</a:t></a:r>", "Word ".repeat(100));
        let arch = form("textArchUp", "");
        for (form, about, words) in [
            (form("textSpiral", ""), "", WORD),
            (form("textArchUp", &handle("adj", "many")), "", WORD),
            (form("textArchUp", &handle("adj7", "5")), "", WORD),
            (arch.clone(), "vert=\"vert\"", WORD),
            (arch.clone(), "", long.as_str()),
        ] {
            let read = read_box(&form, about, words);
            let said: Vec<_> = read.check.iter().flat_map(|(_, said)| said.clone()).collect();
            assert_eq!(said, bent, "{form} {about} {words}");
            let object = the_box(&read);
            assert!(object.words_along.is_none());
            let letters = words.replace("<a:r><a:t>", "").replace("</a:t></a:r>", "");
            assert!(matches!(&object.kind, ObjectKind::Text { text, .. } if text.trim() == letters.trim()));
        }
    }

    /// A letter that is a picture leaves its words straight, on a computer that has it, and is never lost.
    #[test]
    fn words_with_a_picture_for_a_letter_are_all_there() {
        let read = read_box(&form("textArchUp", ""), "", "<a:r><a:t>Word \u{1f600}</a:t></a:r>");
        let object = the_box(&read);
        assert!(matches!(&object.kind, ObjectKind::Text { text, .. } if text.trim() == "Word \u{1f600}"));
        assert_eq!(object.words_along.is_none(), !read.check.is_empty(), "straight and marked, or bent");
    }

    /// Only the arch of a button was held against a picture.
    #[test]
    fn a_button_with_more_than_one_line_is_marked() {
        let two = "<a:r><a:t>Word</a:t></a:r></a:p><a:p><a:r><a:t>more</a:t></a:r>";
        assert!(said(&form("textButton", ""), WORD).is_empty());
        assert_eq!(said(&form("textButton", ""), two), ["bent words may look a little different"]);
    }

    /// Words along a line keep inside the box's margins; those that fill it reach its sides.
    #[test]
    fn margins_count_only_for_words_along_a_line() {
        let starts = |name: &str| {
            let read = read_box(&form(name, ""), "lIns=\"500000\" tIns=\"0\" rIns=\"500000\" bIns=\"0\"", WORD);
            match the_box(&read).words_along.as_ref().unwrap().paths()[0].steps[0] {
                sp_model::OutlineStep::Move(at) => at,
                step => panic!("{step:?}"),
            }
        };
        let (arch, filled) = (starts("textArchUp"), starts("textInflate"));
        assert!((arch[0] - 0.25).abs() < 0.001 && (arch[1] - 0.5).abs() < 0.001, "{arch:?}");
        assert!(filled[0].abs() < 0.001, "{filled:?}");
    }

    /// Words of an older deck are as large as their line has room for, whatever their size.
    #[test]
    fn words_of_an_older_deck_fill_their_line() {
        let size = |about: &str| text_of(the_box(&read_box(&form("textArchUp", ""), about, WORD))).1.size.unwrap();
        assert!(size("fromWordArt=\"1\"") > 1.5 * size(""), "{} {}", size("fromWordArt=\"1\""), size(""));
        assert_eq!(size("fromWordArt=\"0\""), size(""));
    }

    /// Bent words keep the box the file gives them, however long a line is: they fill it, or run along it.
    #[test]
    fn bent_words_keep_their_box() {
        let long = "<a:r><a:t>Amazing Grace how sweet the sound that saved a wretch like me</a:t></a:r>";
        for about in ["", "wrap=\"none\""] {
            for name in ["textInflate", "textArchUp"] {
                let read = read_box(&form(name, ""), about, long);
                let object = the_box(&read);
                let frame = object.frame.unwrap();
                assert!((frame.w / frame.h - 2.0).abs() < 0.01 && frame.x.abs() < 0.01, "{name} {about}: {frame:?}");
                assert_eq!(text_of(object).1.scaling, Some(Scaling::None));
            }
        }
    }
}
