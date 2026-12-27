//! Character references in plain text.

use std::borrow::Cow;
use std::ops::Range;

use crate::{ObjectKind, Presentation, TextSpan};

/// Decodes one layer of complete HTML character references, borrowing unchanged text.
pub fn decode_html_references(text: &str) -> Cow<'_, str> {
    decode(text, |_| {})
}

fn decode(text: &str, mut replaced: impl FnMut(Range<usize>)) -> Cow<'_, str> {
    let mut out = None;
    let mut copied = 0;
    for (range, letter) in references(text) {
        let out = out.get_or_insert_with(|| String::with_capacity(text.len()));
        out.push_str(&text[copied..range.start]);
        out.push(letter);
        copied = range.end;
        replaced(range);
    }
    match out {
        Some(mut out) => {
            out.push_str(&text[copied..]);
            Cow::Owned(out)
        }
        None => Cow::Borrowed(text),
    }
}

fn references(text: &str) -> impl Iterator<Item = (Range<usize>, char)> + '_ {
    text.match_indices('&').filter_map(move |(start, _)| {
        let rest = &text[start + 1..];
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '#')?;
        if rest.as_bytes()[end] != b';' {
            return None;
        }
        Some((start..start + end + 2, reference(&rest[..end])?))
    })
}

fn reference(code: &str) -> Option<char> {
    Some(match code {
        "amp" => '&',
        "quot" => '"',
        "apos" => '\'',
        "lt" => '<',
        "gt" => '>',
        "nbsp" => ' ',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "sbquo" => '‚',
        "bdquo" => '„',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "laquo" => '«',
        "raquo" => '»',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        _ => {
            let digits = code.strip_prefix('#')?;
            let value = if let Some(hex) = digits.strip_prefix(['x', 'X']) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                digits.parse::<u32>().ok()?
            };
            char::from_u32(value).filter(|&letter| letter != '\0')?
        }
    })
}

impl Presentation {
    /// Decodes the title and text boxes, returning whether anything changed.
    pub fn decode_lyric_references(&mut self) -> bool {
        let mut changed = false;
        if let Cow::Owned(title) = decode_html_references(&self.title) {
            self.title = title;
            changed = true;
        }
        for slide in self.groups.iter_mut().flat_map(|group| &mut group.slides) {
            for object in &mut slide.objects {
                if let ObjectKind::Text { text, spans, paragraphs, .. } = &mut object.kind {
                    changed |= decode_box(text, spans);
                    // A reference may stand for a line break: then nobody knows which line had which look.
                    if crate::paragraphs::sound(paragraphs, text).is_empty() {
                        paragraphs.clear();
                    }
                }
            }
        }
        changed
    }

    pub(crate) fn lyrics_have_references(&self) -> bool {
        references(&self.title).next().is_some()
            || self.slides().any(|(_, slide)| {
                slide.objects.iter().filter_map(|object| object.as_text()).any(|text| references(text).next().is_some())
            })
    }
}

fn decode_box(text: &mut String, spans: &mut Vec<TextSpan>) -> bool {
    if spans.is_empty() {
        if let Cow::Owned(decoded) = decode_html_references(text) {
            *text = decoded;
            return true;
        }
        return false;
    }

    // Every reference is ASCII. Count the characters between references to put the edits in
    // the same units as the spans, even when the surrounding lyrics contain multibyte letters.
    let mut edits = Vec::new();
    let mut byte = 0;
    let mut chars = 0;
    let decoded = decode(text, |range| {
        chars += text[byte..range.start].chars().count();
        edits.push(chars..chars + range.len());
        chars += range.len();
        byte = range.end;
    });
    let Cow::Owned(decoded) = decoded else { return false };

    let mut edits = edits.into_iter().peekable();
    let mut removed = 0;
    let mut move_offset = |offset| {
        while let Some(edit) = edits.next_if(|edit| edit.end <= offset) {
            removed += edit.len() - 1;
        }
        // The decoded character takes the style of the ampersand. Any boundary inside the
        // reference moves just past that character.
        let inside = edits.peek().filter(|edit| edit.start < offset).map_or(0, |edit| offset - edit.start - 1);
        offset - removed - inside
    };
    for span in spans.iter_mut() {
        span.start = move_offset(span.start);
        span.end = move_offset(span.end);
    }
    *spans = TextSpan::normalize(std::mem::take(spans), decoded.chars().count());
    *text = decoded;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_complete_references_once() {
        for (encoded, decoded) in [
            ("you&#39;re", "you're"),
            ("&#x27;&#X27;&#039;&apos;&rsquo;", "''''’"),
            ("Tom &amp; Jerry", "Tom & Jerry"),
            ("&quot;&lt;&gt;&nbsp;", "\"<> "),
            ("&lsquo;&ldquo;&rdquo;&sbquo;&bdquo;&ndash;&mdash;&hellip;", "‘“”‚„–—…"),
            ("&laquo;&raquo;&copy;&reg;&trade;", "«»©®™"),
            ("&#x1F642;", "🙂"),
            ("&amp;#39;", "&#39;"),
            ("R&B &nosuch;&apos;", "R&B &nosuch;'"),
        ] {
            assert_eq!(decode_html_references(encoded), decoded);
        }
        for text in ["R&B", "&nosuch;", "&#39", "&#0;", "&#xD800;", "&#x110000;", "&#;", "&AMP;", "&", "&#＋39;"] {
            assert!(matches!(decode_html_references(text), Cow::Borrowed(s) if s == text));
        }
    }
}
