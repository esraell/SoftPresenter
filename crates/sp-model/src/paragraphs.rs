//! Lines of a text box that are laid out differently from the rest of it: their alignment, mark
//! (a dot, a number, a sign), indent, spacing and line height.
//!
//! A box keeps them beside its words: **one entry for each line of the words, or none at all**.
//! What an entry doesn't set is as the box has it. A list that isn't as long as the words have lines
//! is no list ([`sound`]): a program that knows nothing of it may have changed the words, and a look
//! on another line than its own is worse than none. Every change of the words goes through
//! [`crate::edit_text`], which keeps the two in step.
//!
//! Lengths are in slide units at the box's own letter size, and shrink and grow with it.

use serde::{Deserialize, Serialize};

use crate::{Align, BoxStyle, LineTransform, ListStyle, TextStyle};

/// The most lines a box may have entries for.
pub const MOST_PARAGRAPHS: usize = 512;
/// The longest mark of its own, in characters.
const LONGEST_MARKER: usize = 3;
/// The longest an indent or a gap may be, in slide units.
const LONGEST: f32 = 4000.0;

/// What one line sets over its box. Every `None` is "as the box has it".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ParagraphStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<ListStyle>,
    /// The sign before the line in place of the round dot, where it has a dot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker: Option<String>,
    /// The number a numbered list starts with here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
    /// How far in from the box's side the words start, on every row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indent: Option<f32>,
    /// How far back from there the mark stands, or the first row where there is no mark. Less than
    /// nothing sets the first row further in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hang: Option<f32>,
    /// The room above the paragraph and below it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f32>,
    /// The line goes on with the paragraph of the line above it: no mark, no number and no room
    /// between the two.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub continued: bool,
}

impl ParagraphStyle {
    /// Whether every setting it carries is one a file may hold.
    fn is_sound(&self) -> bool {
        let within = |value: Option<f32>, least: f32, most: f32| {
            value.is_none_or(|value| value.is_finite() && (least..=most).contains(&value))
        };
        let marker = |sign: &String| {
            !sign.trim().is_empty()
                && sign.chars().count() <= LONGEST_MARKER
                && !sign.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        };
        self.marker.as_ref().is_none_or(marker)
            && [self.indent, self.before, self.after].into_iter().all(|length| within(length, 0.0, LONGEST))
            && within(self.hang, -LONGEST, LONGEST)
            && within(self.line_height, 0.5, 4.0)
    }
}

/// How many lines words have: each has an entry, the empty ones too.
fn lines(text: &str) -> usize {
    text.matches('\n').count() + 1
}

/// The entries as they may be used for `text`: all of them, or none where they aren't as many as
/// its lines.
pub fn sound<'a>(paragraphs: &'a [ParagraphStyle], text: &str) -> &'a [ParagraphStyle] {
    if !paragraphs.is_empty() && paragraphs.len() == lines(text) { paragraphs } else { &[] }
}

/// The entries as the words are drawn with this look: none where the lines drawn aren't the lines
/// kept (words that run past sideways, or whose lines are changed), or where the words break at more
/// than line breaks. Such a box is drawn as the box has it, its own list included.
pub fn drawn<'a>(paragraphs: &'a [ParagraphStyle], text: &str, look: &BoxStyle) -> &'a [ParagraphStyle] {
    let own = sound(paragraphs, text);
    let other = |c: char| matches!(c, '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}');
    let as_kept = !look.scroll.sideways() && look.line_transform == LineTransform::None;
    if own.is_empty() || !as_kept || text.is_empty() || text.contains(other) { &[] } else { own }
}

/// Which paragraph `line` belongs to, both counted from 0: a line that goes on with the paragraph
/// above it is none of its own.
pub fn paragraph_of(paragraphs: &[ParagraphStyle], line: usize) -> usize {
    line - paragraphs.iter().take(line + 1).skip(1).filter(|own| own.continued).count()
}

/// The look to change the words with as they are drawn ([`BoxStyle::drawn`]): with entries, their
/// marks aren't put into the words.
pub fn look_of_words<'a>(own: &[ParagraphStyle], look: &'a BoxStyle) -> std::borrow::Cow<'a, BoxStyle> {
    if own.is_empty() || look.list == ListStyle::None {
        std::borrow::Cow::Borrowed(look)
    } else {
        std::borrow::Cow::Owned(BoxStyle { list: ListStyle::None, ..look.clone() })
    }
}

/// Entries as a file may hold them, made fit to keep with `text`: one that sets what a file may not
/// hold sets nothing; none are kept if they are too many, not as many as the lines, or all set
/// nothing.
pub fn normalize(mut paragraphs: Vec<ParagraphStyle>, text: &str) -> Vec<ParagraphStyle> {
    if paragraphs.is_empty() || paragraphs.len() > MOST_PARAGRAPHS || paragraphs.len() != lines(text) {
        return Vec::new();
    }
    for own in &mut paragraphs {
        if !own.is_sound() {
            *own = ParagraphStyle::default();
        }
    }
    if paragraphs.iter().all(|own| *own == ParagraphStyle::default()) {
        return Vec::new();
    }
    paragraphs
}

/// Reads entries from a file, one by one: one that isn't shaped right sets nothing, and the rest
/// keep their lines. Anything but a list is none.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<ParagraphStyle>, D::Error> {
    let serde_json::Value::Array(raw) = serde_json::Value::deserialize(from)? else { return Ok(Vec::new()) };
    if raw.len() > MOST_PARAGRAPHS {
        return Ok(Vec::new());
    }
    Ok(raw.into_iter().map(|own| serde_json::from_value(own).unwrap_or_default()).collect())
}

/// The same words to take away as from `start` to `end`, beginning at the start of a line where there
/// are such: taking a line out from above one that begins alike then takes that line's look, not half
/// of each.
pub(crate) fn whole_lines(text: &str, start: usize, end: usize) -> (usize, usize) {
    let words: Vec<char> = text.chars().take(end).collect();
    let line = words[..start].iter().rposition(|c| *c == '\n').map_or(0, |at| at + 1);
    let back = start - line;
    let within = words.get(start).is_some_and(|c| *c != '\n');
    if within && back <= end - start && words[start..].contains(&'\n') && words[line..start] == words[end - back..end] {
        (line, end - back)
    } else {
        (start, end)
    }
}

/// Moves the entries of `text` as [`crate::edit_text`] is about to change it: the characters from
/// `start` to `end` replaced by `with`. A line that is parted leaves its look on both halves; lines
/// that are joined have the first's, unless nothing of the first is left; a line put in looks as the
/// one it is put into.
pub(crate) fn edit(paragraphs: &mut Vec<ParagraphStyle>, text: &str, start: usize, end: usize, with: &str) {
    if paragraphs.is_empty() {
        return;
    }
    if paragraphs.len() != lines(text) {
        paragraphs.clear();
        return;
    }
    // The line each end of the change is on, and whether it stands right at that line's start.
    let place = |at: usize| {
        let (mut line, mut fresh) = (0, true);
        for c in text.chars().take(at) {
            fresh = c == '\n';
            line += usize::from(fresh);
        }
        (line, fresh)
    };
    let ((first, whole), (last, fresh)) = (place(start), place(end));
    let added = with.matches('\n').count();
    let mut new = vec![paragraphs[first].clone(); added + 1];
    // The words after the change keep the look they had where they are still a line of their own.
    let more = fresh || text.chars().nth(end).is_some_and(|c| c != '\n');
    if last > first && (added > 0 || (whole && with.is_empty() && more)) {
        new[added] = paragraphs[last].clone();
    } else if added > 0 {
        new[added].continued = false;
    }
    // Each line put in is a paragraph of its own, and the first line of all goes on from nothing.
    new[..added].iter_mut().skip(1).for_each(|own| own.continued = false);
    paragraphs.splice(first..=last, new);
    paragraphs[0].continued = false;
    if paragraphs.len() > MOST_PARAGRAPHS || paragraphs.iter().all(|own| *own == ParagraphStyle::default()) {
        paragraphs.clear();
    }
}

/// Makes every length `share` of what it is, as where the words' own size is made so.
pub fn scale(paragraphs: &mut [ParagraphStyle], share: f32) {
    for own in paragraphs {
        for length in [&mut own.indent, &mut own.hang, &mut own.before, &mut own.after].into_iter().flatten() {
            *length *= share;
        }
    }
}

/// A look given to the whole box: what it changed is no longer set line by line.
pub fn follow_box(paragraphs: &mut Vec<ParagraphStyle>, before: &TextStyle, after: &TextStyle) {
    let align = before.align != after.align;
    let list = before.list != after.list;
    let height = before.line_height != after.line_height;
    let spacing = before.paragraph_spacing != after.paragraph_spacing;
    for own in paragraphs.iter_mut() {
        if align {
            own.align = None;
        }
        if list {
            (own.list, own.marker, own.start) = (None, None, None);
        }
        if height {
            own.line_height = None;
        }
        if spacing {
            (own.before, own.after) = (None, None);
        }
    }
    if paragraphs.iter().all(|own| *own == ParagraphStyle::default()) {
        paragraphs.clear();
    }
}

/// The mark each line of `text` has, for a box whose own list is `list`: none for a line with no
/// words, one that goes on from the line above, and one that has none.
///
/// Numbers count for each indent by itself, and start again after a line further out, or after one
/// at the same indent that isn't numbered.
pub fn marks(paragraphs: &[ParagraphStyle], text: &str, list: ListStyle) -> Vec<Option<String>> {
    // The numbered lists that are open, from the outermost in: indent, first number, last number.
    let mut open: Vec<(f32, u32, u32)> = Vec::new();
    text.split('\n')
        .zip(paragraphs)
        .map(|(line, own)| {
            if own.continued || line.trim().is_empty() {
                return None;
            }
            let indent = own.indent.unwrap_or(0.0);
            let kind = own.list.unwrap_or(list);
            open.retain(|(at, ..)| *at < indent + 0.5);
            let here = open.last().is_some_and(|(at, ..)| (at - indent).abs() < 0.5);
            if kind != ListStyle::Numbers {
                if here {
                    open.pop();
                }
                return (kind == ListStyle::Bullets)
                    .then(|| own.marker.clone().unwrap_or_else(|| "\u{2022}".to_owned()));
            }
            match open.last_mut() {
                // The same first number on each line is how one list is written.
                Some((_, first, number)) if here && own.start.is_none_or(|start| start == *first) => {
                    *number = number.saturating_add(1);
                }
                last => {
                    let start = own.start.unwrap_or(1);
                    match last {
                        Some(last) if here => *last = (indent, start, start),
                        _ => open.push((indent, start, start)),
                    }
                }
            }
            open.last().map(|(.., number)| format!("{number}."))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Object, ObjectKind, Role};

    /// Entries told apart by their indent.
    fn at(indents: &[u16]) -> Vec<ParagraphStyle> {
        indents.iter().map(|i| ParagraphStyle { indent: Some(f32::from(*i)), ..Default::default() }).collect()
    }

    fn told(paragraphs: &[ParagraphStyle]) -> Vec<u16> {
        paragraphs.iter().map(|own| own.indent.unwrap_or(0.0) as u16).collect()
    }

    fn edited(text: &str, start: usize, end: usize, with: &str) -> (String, Vec<u16>) {
        let mut words = text.to_owned();
        let mut own = at(&(1..=lines(text) as u16).collect::<Vec<_>>());
        crate::edit_text(&mut words, &mut Vec::new(), &mut own, start, end, with);
        assert_eq!(own.len(), lines(&words), "{words:?}");
        (words, told(&own))
    }

    #[test]
    fn the_looks_of_lines_follow_an_edit() {
        let after = |start, end, with| edited("ab\ncd\nef", start, end, with).1;
        assert_eq!(after(4, 4, "x"), [1, 2, 3], "typing in a line");
        assert_eq!(after(4, 4, "\n"), [1, 2, 2, 3], "a line parted");
        assert_eq!(after(3, 3, "\n"), [1, 2, 2, 3], "a line put in above it");
        assert_eq!(after(8, 8, "\n"), [1, 2, 3, 3], "and at the very end");
        assert_eq!(after(4, 4, "x\ny\nz"), [1, 2, 2, 2, 3], "lines pasted into it");
        assert_eq!(after(2, 3, ""), [1, 3], "two lines joined have the first's");
        assert_eq!(after(3, 6, ""), [1, 3], "a whole line, with the break after it");
        assert_eq!(after(2, 5, ""), [1, 3], "a whole line, with the break before it");
        assert_eq!(after(0, 6, ""), [3], "the first two");
        assert_eq!(after(0, 3, "x\n"), [1, 2, 3], "a line written anew");
        assert_eq!(after(1, 7, "x\ny"), [1, 3], "from the middle of one to the middle of another");
        assert_eq!(after(0, 8, "new"), [1], "all of it");
        assert_eq!(after(0, 8, ""), [1], "and nothing in its place");
        assert_eq!(after(99, 200, "?"), [1, 2, 3], "past the end");
        // A line broken inside a paragraph goes on from it; a new one under it doesn't.
        let continued = |start, end, with: &str| {
            let mut own = vec![ParagraphStyle::default(), ParagraphStyle { continued: true, ..at(&[2])[0].clone() }];
            crate::edit_text(&mut "ab\ncd".to_owned(), &mut Vec::new(), &mut own, start, end, with);
            own.iter().map(|own| own.continued).collect::<Vec<_>>()
        };
        assert_eq!(continued(4, 4, "\n"), [false, true, false]);
        assert_eq!(continued(4, 4, "\nx\n"), [false, true, false, false]);
        assert_eq!(continued(0, 3, ""), [false], "the first line of all");
    }

    #[test]
    fn the_whole_text_set_anew_keeps_each_lines_look() {
        let set = |old: &str, new: &str| {
            let mut object = Object::text(Role::primary(), old);
            let ObjectKind::Text { paragraphs, .. } = &mut object.kind else { panic!("text") };
            *paragraphs = at(&(1..=lines(old) as u16).collect::<Vec<_>>());
            object.set_text(new);
            assert_eq!(object.as_text(), Some(new));
            told(object.paragraphs())
        };
        assert_eq!(set("ab\ncd\nef", "ab\nef"), [1, 3]);
        assert_eq!(set("x\nab\nac", "x\nac"), [1, 3], "lines that start alike");
        assert_eq!(set("x\nab\nac", "x\nab"), [1, 2]);
        assert_eq!(set("one\none\none", "one\none"), [1, 2], "lines that are the same");
        assert_eq!(set("ab\ncd", "abXcd"), [1], "as many characters, not as many lines");
        assert_eq!(set("ab cd", "ab\ncd"), [1, 1]);
        assert_eq!(set("ab\ncd", "AB\nCD"), [1, 2]);
    }

    #[test]
    fn a_look_for_the_whole_box_takes_that_look_from_its_lines() {
        let own = ParagraphStyle {
            align: Some(Align::Right),
            list: Some(ListStyle::Numbers),
            start: Some(3),
            before: Some(10.0),
            line_height: Some(2.0),
            ..Default::default()
        };
        let after = |change: fn(&mut TextStyle)| {
            let mut own = vec![own.clone(), ParagraphStyle::default()];
            let mut style = TextStyle::default();
            change(&mut style);
            follow_box(&mut own, &TextStyle::default(), &style);
            own
        };
        assert_eq!(after(|style| style.size = Some(50.0))[0], own);
        assert_eq!(after(|style| style.align = Some(Align::Center))[0], ParagraphStyle { align: None, ..own.clone() });
        let without = ParagraphStyle { list: None, start: None, ..own.clone() };
        assert_eq!(after(|style| style.list = Some(ListStyle::Bullets))[0], without);
        assert_eq!(
            after(|style| style.paragraph_spacing = Some(5.0))[0],
            ParagraphStyle { before: None, ..own.clone() }
        );
        assert_eq!(
            after(|style| style.line_height = Some(1.0))[0],
            ParagraphStyle { line_height: None, ..own.clone() }
        );
        let all = after(|style| {
            (style.align, style.list) = (Some(Align::Left), Some(ListStyle::Bullets));
            (style.line_height, style.paragraph_spacing) = (Some(1.0), Some(1.0));
        });
        assert!(all.is_empty(), "nothing left of them");
    }

    #[test]
    fn a_line_that_goes_on_belongs_to_the_paragraph_above_it() {
        let on = |continued| ParagraphStyle { continued, ..ParagraphStyle::default() };
        let own = [on(false), on(true), on(false), on(true), on(true), on(false)];
        let of: Vec<usize> = (0..own.len()).map(|line| paragraph_of(&own, line)).collect();
        assert_eq!(of, [0, 0, 1, 1, 1, 2]);
        assert_eq!(paragraph_of(&[], 4), 4, "with no entries each line is a paragraph");
    }

    #[test]
    fn lengths_shrink_and_nothing_else() {
        let was = ParagraphStyle {
            indent: Some(80.0),
            hang: Some(-40.0),
            before: Some(20.0),
            after: Some(10.0),
            line_height: Some(1.2),
            start: Some(3),
            ..ParagraphStyle::default()
        };
        let mut own = [was.clone()];
        scale(&mut own, 0.5);
        let half =
            ParagraphStyle { indent: Some(40.0), hang: Some(-20.0), before: Some(10.0), after: Some(5.0), ..was };
        assert_eq!(own, [half]);
    }

    #[test]
    fn numbers_count_for_each_indent() {
        let numbered = |indent: f32| ParagraphStyle {
            list: Some(ListStyle::Numbers),
            indent: Some(indent),
            ..ParagraphStyle::default()
        };
        let plain = |indent: f32| ParagraphStyle { list: Some(ListStyle::None), ..numbered(indent) };
        let of = |own: &[ParagraphStyle]| {
            let text = vec!["Amen"; own.len()].join("\n");
            marks(own, &text, ListStyle::None).into_iter().map(Option::unwrap_or_default).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(
            of(&[numbered(0.0), numbered(40.0), numbered(40.0), numbered(0.0), numbered(40.0)]),
            "1. 1. 2. 2. 1."
        );
        assert_eq!(of(&[numbered(0.0), plain(0.0), numbered(0.0)]), "1.  1.", "a plain line between");
        assert_eq!(of(&[numbered(0.0), plain(40.0), numbered(0.0)]), "1.  2.", "one further in belongs to it");
        let on = ParagraphStyle { continued: true, ..numbered(0.0) };
        assert_eq!(of(&[numbered(0.0), on, numbered(0.0)]), "1.  2.", "a line broken inside a point");
        let from = |start| ParagraphStyle { start: Some(start), ..numbered(0.0) };
        assert_eq!(of(&[from(3), from(3), numbered(0.0), from(7)]), "3. 4. 5. 7.");
        assert_eq!(of(&[from(u32::MAX), numbered(0.0)]), format!("{0}. {0}.", u32::MAX));
        let dash = ParagraphStyle { marker: Some("\u{2013}".to_owned()), ..Default::default() };
        let bullets =
            marks(&[dash, plain(0.0), Default::default(), Default::default()], "a\nb\n \nc", ListStyle::Bullets);
        assert_eq!(bullets, [Some("\u{2013}".to_owned()), None, None, Some("\u{2022}".to_owned())]);
    }

    #[test]
    fn a_file_with_other_lines_than_looks_opens_without_them() {
        let read = |text: &str, own: &str| {
            let file = format!(r#"{{"kind":"text","text":{},"paragraphs":{own}}}"#, serde_json::json!(text));
            let ObjectKind::Text { text: words, paragraphs, .. } = serde_json::from_str(&file).unwrap() else {
                panic!("text")
            };
            assert_eq!(words, text);
            paragraphs
        };
        let two = r#"[{"align":"right"},{"list":"bullets","marker":"\u2713","indent":40.0,"hang":30.0}]"#;
        let kept = read("a\nb", two);
        assert_eq!((kept[0].align, kept[1].marker.as_deref()), (Some(Align::Right), Some("\u{2713}")));
        for (text, own) in [
            ("a", two),
            ("a\nb\nc", two),
            ("a\nb", "[{},{}]"),
            ("a\nb", "{}"),
            ("a\nb", "null"),
            ("a\nb", "7"),
            ("a\nb", r#"["x",[1]]"#),
        ] {
            assert!(read(text, own).is_empty(), "{text:?} {own}");
        }
        // What isn't fit to keep goes from its own line only.
        for bad in [
            r#"{"indent":-1.0}"#,
            r#"{"before":1e30}"#,
            r#"{"after":1e300}"#,
            r#"{"line_height":0.0}"#,
            r#"{"marker":""}"#,
            r#"{"marker":"abcd"}"#,
            r#"{"marker":"a\nb"}"#,
            r#"{"start":-3}"#,
            r#"{"align":"sideways"}"#,
            r#"{"list":["bullets"]}"#,
        ] {
            let kept = read("a\nb", &format!(r#"[{bad},{{"align":"right"}}]"#));
            assert_eq!(
                kept,
                [Default::default(), ParagraphStyle { align: Some(Align::Right), ..Default::default() }],
                "{bad}"
            );
        }
        let many = vec![r#"{"align":"right"}"#; MOST_PARAGRAPHS + 1].join(",");
        assert!(read(&"\n".repeat(MOST_PARAGRAPHS), &format!("[{many}]")).is_empty());
        let most = vec![r#"{"align":"right"}"#; MOST_PARAGRAPHS].join(",");
        assert_eq!(read(&"\n".repeat(MOST_PARAGRAPHS - 1), &format!("[{most}]")).len(), MOST_PARAGRAPHS);
    }

    #[test]
    fn looks_of_lines_save_only_where_there_are_some() {
        let mut object = Object::text(Role::primary(), "a\nb");
        assert!(!serde_json::to_string(&object).unwrap().contains("paragraphs"));
        let ObjectKind::Text { paragraphs, .. } = &mut object.kind else { panic!("text") };
        *paragraphs = vec![ParagraphStyle { continued: true, ..at(&[40])[0].clone() }, Default::default()];
        let saved = serde_json::to_string(&object).unwrap();
        assert!(saved.contains(r#""paragraphs":[{"indent":40.0,"continued":true},{}]"#), "{saved}");
        assert_eq!(serde_json::from_str::<Object>(&saved).unwrap(), object);
    }

    #[test]
    fn looks_that_are_not_one_a_line_are_not_used() {
        let mut object = Object::text(Role::primary(), "a\nb");
        let ObjectKind::Text { paragraphs, .. } = &mut object.kind else { panic!("text") };
        *paragraphs = at(&[1, 2]);
        assert_eq!(object.paragraphs().len(), 2);
        let ObjectKind::Text { text, .. } = &mut object.kind else { panic!("text") };
        text.push_str("\nc");
        assert!(object.paragraphs().is_empty(), "words written past the way that keeps them in step");
        object.replace_text(0, 0, "x");
        assert!(matches!(&object.kind, ObjectKind::Text { paragraphs, .. } if paragraphs.is_empty()));
    }
}
