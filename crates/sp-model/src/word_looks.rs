//! Looks only words have, never a whole box: capitals of their own, raised or lowered letters and a
//! colour behind them. They come in with a file; the editor keeps them and has no keys for them.

use serde::{Deserialize, Serialize};

use crate::spans::{MOST_SPANS, SpanStyle, TextSpan};

/// How words that are drawn in capitals are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capitals {
    /// Every letter as high as a capital.
    All,
    /// What was typed as a small letter is a smaller capital.
    Small,
}

/// How large a small capital is, of the size of the letters around it.
const SMALL: f32 = 0.8;

/// How large raised and lowered letters are, of the size of the letters around them.
pub const RAISED_SIZE: f32 = 2.0 / 3.0;

impl SpanStyle {
    /// Whether the looks only words have are ones a file may hold.
    pub(crate) fn has_sound_word_looks(&self) -> bool {
        self.raised.is_none_or(|share| (-1.0..=1.0).contains(&share))
    }

    /// This style with the looks only words have taken from `other`.
    pub(crate) fn with_word_looks_of(self, other: &SpanStyle) -> SpanStyle {
        SpanStyle { raised: other.raised, capitals: other.capitals, highlight: other.highlight, ..self }
    }

    /// This style as the mark before a line takes it from the words after it.
    pub fn without_word_looks(&self) -> SpanStyle {
        self.clone().with_word_looks_of(&SpanStyle::default())
    }
}

/// The letters of words with capitals of their own, as they are drawn.
pub(crate) fn capitals(chars: Vec<(char, Option<u32>)>, spans: &[TextSpan]) -> Vec<(char, Option<u32>)> {
    if spans.iter().all(|span| span.style.capitals.is_none()) {
        return chars;
    }
    let mut out = Vec::with_capacity(chars.len());
    for (letter, origin) in chars {
        let at = |place: u32| spans.partition_point(|span| span.end <= place as usize);
        let own = origin.and_then(|place| spans.get(at(place)).filter(|span| span.start <= place as usize));
        match own.and_then(|span| span.style.capitals) {
            Some(_) => out.extend(letter.to_uppercase().map(|capital| (capital, origin))),
            None => out.push((letter, origin)),
        }
    }
    out
}

/// The spans of a box's words as they are kept, those in small capitals cut into the letters that are
/// drawn smaller and those that are not. `size` is the box's own.
pub(crate) fn small_capitals<'a>(text: &str, spans: &'a [TextSpan], size: f32) -> std::borrow::Cow<'a, [TextSpan]> {
    let small = |span: &TextSpan| span.style.capitals == Some(Capitals::Small);
    if !spans.iter().any(small) {
        return spans.into();
    }
    let mut out: Vec<TextSpan> = Vec::with_capacity(spans.len());
    let mut letters = text.chars().enumerate().peekable();
    for span in spans {
        // (More pieces than any words have: the rest are capitals of one size.)
        if !small(span) || out.len() > MOST_SPANS * 4 {
            out.push(span.clone());
            continue;
        }
        while letters.next_if(|(at, _)| *at < span.start).is_some() {}
        let smaller =
            SpanStyle { size: Some((span.style.size.unwrap_or(size) * SMALL).max(1.0)), ..span.style.clone() };
        let first = out.len();
        while let Some((at, letter)) = letters.next_if(|(at, _)| *at < span.end) {
            let last = out.get_mut(first..).and_then(<[TextSpan]>::last_mut);
            // A space goes with the letters before it.
            let is_small =
                letter.is_lowercase() || (letter.is_whitespace() && last.as_ref().is_some_and(|l| l.style == smaller));
            let style = if is_small { &smaller } else { &span.style };
            match last {
                Some(last) if last.style == *style => last.end = at + 1,
                _ => out.push(TextSpan::new(at, at + 1, style.clone())),
            }
        }
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BoxStyle, Caps, ListStyle, Rgba, TextStyle, Theme, restyle_range};

    fn look() -> BoxStyle {
        BoxStyle { size: 100.0, ..Theme::builtin().text_style(None, &TextStyle::default()).unwrap() }
    }

    fn capitals_of(kind: Capitals) -> SpanStyle {
        SpanStyle { capitals: Some(kind), ..SpanStyle::default() }
    }

    /// What is drawn of `text`, each piece with its size.
    fn drawn(look: &BoxStyle, text: &str, spans: &[TextSpan]) -> Vec<(String, f32)> {
        let made = look.drawn(text, spans, false);
        let letters: Vec<char> = made.text.chars().collect();
        assert_eq!(look.drawn_map(text, spans, false).text, made.text, "the caret goes among the words drawn");
        let piece = |s: &TextSpan| (letters[s.start..s.end].iter().collect(), s.style.size.unwrap_or(look.size));
        made.spans.iter().map(piece).collect()
    }

    fn pieces(of: &[(&str, f32)]) -> Vec<(String, f32)> {
        of.iter().map(|(words, size)| ((*words).to_owned(), *size)).collect()
    }

    #[test]
    fn small_capitals_are_smaller_where_a_small_letter_was_typed() {
        let spans = [TextSpan::new(4, 18, capitals_of(Capitals::Small))];
        assert_eq!(
            drawn(&look(), "The Light of Dawn 7 on", &spans),
            pieces(&[("L", 100.0), ("IGHT OF ", 80.0), ("D", 100.0), ("AWN ", 80.0)])
        );
        // A size of its own, a letter that becomes two, and a dot put in before the line.
        let sized = SpanStyle { size: Some(50.0), ..capitals_of(Capitals::Small) };
        let dotted = BoxStyle { list: ListStyle::Bullets, ..look() };
        let made = drawn(&dotted, "Straße", &[TextSpan::new(0, 6, sized)]);
        assert_eq!(made, pieces(&[("\u{2022}  ", 50.0), ("S", 50.0), ("TRASSE", 40.0)]));
        let map = dotted.drawn_map("Straße", &[TextSpan::new(0, 6, capitals_of(Capitals::Small))], false);
        assert_eq!(map.origins[7..], [Some(4), Some(4), Some(5)]);
    }

    #[test]
    fn capitals_of_some_words_leave_the_others_and_go_over_the_boxs_own() {
        let spans = [TextSpan::new(4, 9, capitals_of(Capitals::All))];
        assert_eq!(look().drawn("the light rises", &spans, false).text, "the LIGHT rises");
        let lower = BoxStyle { caps: Caps::Lowercase, ..look() };
        assert_eq!(lower.drawn("The Light Rises", &spans, false).text, "the LIGHT rises");
    }

    #[test]
    fn a_lines_mark_is_not_raised_with_its_first_word() {
        let up = SpanStyle { raised: Some(0.3), highlight: Some(Rgba::WHITE), ..SpanStyle::default() };
        let list = BoxStyle { list: crate::ListStyle::Bullets, ..look() };
        let drawn = |own: &SpanStyle| list.drawn("1st", &[TextSpan::new(0, 1, own.clone())], false).spans.into_owned();
        assert_eq!(drawn(&up), [TextSpan::new(3, 4, up.clone())]);
        let bold = SpanStyle { weight: Some(700), ..up };
        let mark = SpanStyle { weight: Some(700), ..SpanStyle::default() };
        assert_eq!(drawn(&bold), [TextSpan::new(0, 3, mark), TextSpan::new(3, 4, bold.clone())]);
    }

    #[test]
    fn letters_of_ever_changing_height_make_a_bounded_number_of_pieces() {
        let text = "aB".repeat(20_000);
        let spans: Vec<TextSpan> =
            (0..100).map(|n| TextSpan::new(n * 400, (n + 1) * 400, capitals_of(Capitals::Small))).collect();
        let made = look().drawn(&text, &spans, false);
        assert!(made.spans.len() < MOST_SPANS * 5, "{}", made.spans.len());
        assert_eq!(made.text.to_lowercase(), text.to_lowercase());
    }

    #[test]
    fn making_a_word_bigger_keeps_the_looks_only_words_have() {
        let own = SpanStyle { raised: Some(0.3), highlight: Some(Rgba::WHITE), ..capitals_of(Capitals::Small) };
        let mut spans = vec![TextSpan::new(0, 4, own.clone())];
        restyle_range(&mut spans, 0, 6, 8, &look(), |look| look.size = 120.0);
        let bigger = SpanStyle { size: Some(120.0), ..Default::default() };
        assert_eq!(spans, [TextSpan::new(0, 4, own.over(&bigger)), TextSpan::new(4, 6, bigger)]);
    }

    #[test]
    fn they_are_saved_only_where_set_and_an_unsound_one_is_dropped() {
        let plain = serde_json::to_string(&TextSpan::new(0, 2, SpanStyle { size: Some(9.0), ..Default::default() }));
        assert_eq!(plain.unwrap(), r#"{"start":0,"end":2,"size":9.0}"#);
        let own = SpanStyle { raised: Some(-0.25), highlight: Some(Rgba::WHITE), ..capitals_of(Capitals::Small) };
        let span = TextSpan::new(0, 2, own);
        let saved = serde_json::to_string(&span).unwrap();
        assert_eq!(serde_json::from_str::<TextSpan>(&saved).unwrap(), span);
        for share in [f32::NAN, 2.0, -1.5, f32::INFINITY] {
            let unsound = SpanStyle { raised: Some(share), ..Default::default() };
            assert!(TextSpan::normalize(vec![TextSpan::new(0, 2, unsound)], 5).is_empty(), "{share}");
        }
    }
}
