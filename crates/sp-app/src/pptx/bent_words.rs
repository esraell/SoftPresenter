//! Words the file bends along a curve or pulls into a shape, which come in straight.

use super::*;

/// Whether the first of these that says something about it bends its words.
fn bends(chain: &[Node]) -> bool {
    let Some(form) = chain.iter().find_map(|n| child(child(child(*n, "txBody")?, "bodyPr")?, "prstTxWarp")) else {
        return false;
    };
    match form.attribute("prst") {
        None | Some("textNoShape") => false,
        // A straight one, unless its handle was moved: then it leans.
        Some("textPlain") => child(form, "avLst").is_some_and(|handles| {
            let moved = |handle: Node| handle.attribute("fmla").is_some_and(|at| at.trim() != "val 50000");
            handles.children().any(moved)
        }),
        Some(_) => true,
    }
}

impl SlideCx<'_, '_> {
    /// Marks a slide with words that are bent there: the shape is the first of the chain, before what it
    /// takes its look from.
    pub(super) fn flag_bent_words(&mut self, chain: &[Node]) {
        if chain.first().is_some_and(|shape| has_words(*shape)) && bends(chain) {
            self.flag(t("notices.pptx.words_bent", "bent words came in straight"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    #[test]
    fn a_slide_with_bent_words_is_marked_and_one_with_straight_ones_is_not() {
        let said = |form: &str, words: &str| {
            let place = xfrm(0, 0, 2000000, 1000000);
            let words = format!("<a:p>{words}</a:p>");
            let shape = text_shape("Box", "", &format!("{place}<a:prstGeom prst=\"rect\"/>"), &words);
            assert!(shape.contains("<a:bodyPr/>"));
            check_of(&one_slide(&shape.replace("<a:bodyPr/>", &format!("<a:bodyPr>{form}</a:bodyPr>"))))
        };
        let word = "<a:r><a:t>Word</a:t></a:r>";
        let form = |name: &str, handles: &str| {
            format!("<a:prstTxWarp prst=\"{name}\"><a:avLst>{handles}</a:avLst></a:prstTxWarp>")
        };
        let handle = |at: &str| format!("<a:gd name=\"adj\" fmla=\"val {at}\"/>");
        let bent = ["bent words came in straight"];
        assert_eq!(said(&form("textArchUp", ""), word), bent);
        assert_eq!(said(&form("textWave1", &handle("12500")), word), bent);
        assert_eq!(said("<a:prstTxWarp prst=\"textCircle\"/>", word), bent, "without a list of handles");
        assert_eq!(said(&form("textPlain", &handle("30000")), word), bent, "one that leans");
        for straight in ["", &form("textNoShape", ""), &form("textPlain", ""), &form("textPlain", &handle("50000"))] {
            assert!(said(straight, word).is_empty(), "{straight}");
        }
        assert!(said(&form("textArchUp", ""), "").is_empty(), "no words, nothing to bend");
    }
}
