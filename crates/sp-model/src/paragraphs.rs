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

use crate::{Align, BoxStyle, LineTransform, ListStyle, MarkPicture, Rgba};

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
    /// The sign before the line in place of the round dot, where it has a dot; where it has a number,
    /// how a list's first one is written in place of "1.": "1)", "(1)", "a.", "A)", "i.", "I".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker: Option<String>,
    /// The small picture in place of its dot, where it has a dot: as high as the dot's letters would be.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::mark_picture::read")]
    pub marker_picture: Option<MarkPicture>,
    /// The mark's colour, where it isn't the one of the first word after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker_color: Option<Rgba>,
    /// How large its dot or number is against the words after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker_size: Option<f32>,
    /// The number a numbered list starts with here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
    /// A numbered list begins here, also where the number would go on from the lines above.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub anew: bool,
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
            && within(self.marker_size, 0.25, 4.0)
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

/// Whether a paragraph shows, of those that show so much each ([`crate::Object::shown_paragraphs`]). One
/// past them all, of words that grew since, goes with the last.
pub fn is_shown(shown: Option<&[f32]>, paragraph: usize) -> bool {
    shown.is_none_or(|shown| shown.get(paragraph).or(shown.last()).is_none_or(|amount| *amount > 0.0))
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
    // (From the line on whose picture is one too many, lines have their dots. This counts one box. A slide
    // with several full ones, made by copying them, may be too large for a room's message, which the room
    // then says.)
    let mut letters = 0;
    for own in &mut paragraphs {
        letters += own.marker_picture.as_ref().map_or(0, |picture| picture.saved().len());
        if letters > crate::mark_picture::MOST_LETTERS_TOGETHER {
            own.marker_picture = None;
        }
    }
    // (The first line of all goes on from nothing.)
    paragraphs[0].continued = false;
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
    // The first line of the paragraph a line is in.
    let head = |line: usize| (0..=line).rev().find(|at| !paragraphs[*at].continued).unwrap_or(0);
    let mut new = vec![paragraphs[first].clone(); added + 1];
    // The words after the change keep the look they had where they are still a line of their own.
    let more = fresh || text.chars().nth(end).is_some_and(|c| c != '\n');
    let keeps = last > first && (added > 0 || (whole && with.is_empty() && more));
    if keeps {
        // (A paragraph whose first line goes begins with the next: it is still that paragraph.)
        let gone = head(last) > first || (head(last) == first && added == 0);
        new[added] = paragraphs[if gone { head(last) } else { last }].clone();
    } else if added > 0 {
        new[added].continued = false;
    }
    // A list that begins at the first of these lines begins at the first of them that has words, or
    // at the line after where that line goes.
    let begins = match with.split('\n').position(|line| !line.trim().is_empty()) {
        Some(at) => at,
        None if whole => added,
        None => 0,
    };
    let begins = if whole { begins } else { 0 };
    let own = if keeps { &mut new[..added] } else { &mut new[..] };
    own.iter_mut().enumerate().filter(|(at, _)| *at != begins).for_each(|(_, own)| own.anew = false);
    if keeps && begins == added && paragraphs[first].anew && !new[added].anew {
        (new[added].anew, new[added].start) = (true, new[added].start.or(paragraphs[first].start));
    }
    // The same where the lines above go with the break before them, and nothing of them is left.
    let left = text.chars().nth(end).is_some_and(|c| c != '\n');
    if !keeps
        && !left
        && last > first
        && paragraphs.get(last + 1).is_some_and(|own| own.continued)
        && head(last) > first
    {
        paragraphs[last + 1] = paragraphs[head(last)].clone();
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

/// The settings of a box that its lines may have for themselves: which of them were set for all of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WholeBox {
    pub align: bool,
    pub list: bool,
    pub line_height: bool,
    pub spacing: bool,
    /// The words' colour: a mark of another then has theirs.
    pub color: bool,
}

impl WholeBox {
    /// Another look altogether, pasted or the theme's.
    pub const ALL: WholeBox = WholeBox { align: true, list: true, line_height: true, spacing: true, color: true };

    /// What differs between two looks **as the box comes to have them**, over its theme's: a setting
    /// said as the theme has it is no other than one left to the theme.
    pub fn changed(before: &BoxStyle, after: &BoxStyle) -> WholeBox {
        WholeBox {
            align: before.align != after.align,
            list: before.list != after.list,
            line_height: before.line_height != after.line_height,
            spacing: before.paragraph_spacing != after.paragraph_spacing,
            color: before.fill != after.fill,
        }
    }

    /// What a change of a look sets, also where the box has it already: "right" for a box that stands
    /// right is still said of every line.
    pub fn set_by(look: &BoxStyle, change: impl Fn(&mut BoxStyle)) -> WholeBox {
        let said = |align, list, line_height, paragraph_spacing, fill| {
            let before = BoxStyle { align, list, line_height, paragraph_spacing, fill, ..look.clone() };
            let mut after = before.clone();
            change(&mut after);
            WholeBox::changed(&before, &after)
        };
        // (Two looks that differ in all five: what is set to one of them isn't the other.)
        let (one, other) = (Rgba::rgb(1, 2, 3), Rgba::rgb(3, 2, 1));
        said(Align::Left, ListStyle::None, 0.75, 1.0, one).or(said(Align::Right, ListStyle::Bullets, 3.75, 3.0, other))
    }

    pub fn or(self, other: WholeBox) -> WholeBox {
        WholeBox {
            align: self.align || other.align,
            list: self.list || other.list,
            line_height: self.line_height || other.line_height,
            spacing: self.spacing || other.spacing,
            color: self.color || other.color,
        }
    }
}

/// A look given to the whole box, whose list is now `list`: what was set for all of it is no longer
/// set line by line. With its marks gone, the lines aren't set in for them either.
pub fn follow_box(paragraphs: &mut Vec<ParagraphStyle>, set: WholeBox, list: ListStyle) {
    if paragraphs.is_empty() || set == WholeBox::default() {
        return;
    }
    for own in paragraphs.iter_mut() {
        if set.align {
            own.align = None;
        }
        if set.list {
            (own.list, own.marker, own.start, own.anew) = (None, None, None, false);
            (own.marker_size, own.marker_picture) = (None, None);
            if list == ListStyle::None {
                (own.indent, own.hang) = (None, None);
            }
        }
        if set.line_height {
            own.line_height = None;
        }
        if set.spacing {
            (own.before, own.after) = (None, None);
        }
        if set.color || set.list {
            own.marker_color = None;
        }
    }
    if paragraphs.iter().all(|own| *own == ParagraphStyle::default()) {
        paragraphs.clear();
    }
}

/// A number as a list writes it whose first one is written as `first`.
fn numbered(first: Option<&str>, number: u32) -> String {
    let written = |kind: char| match kind {
        // (After z comes aa, then bb.)
        'a' | 'A' if (1..=78).contains(&number) => {
            let letter = char::from(b'a' + ((number - 1) % 26) as u8);
            letter.to_string().repeat((number as usize - 1) / 26 + 1)
        }
        'i' | 'I' if (1..=3999).contains(&number) => {
            let (mut left, mut roman) = (number, String::new());
            for (worth, sign) in [
                (1000, "m"),
                (900, "cm"),
                (500, "d"),
                (400, "cd"),
                (100, "c"),
                (90, "xc"),
                (50, "l"),
                (40, "xl"),
                (10, "x"),
                (9, "ix"),
                (5, "v"),
                (4, "iv"),
                (1, "i"),
            ] {
                while left >= worth {
                    left -= worth;
                    roman += sign;
                }
            }
            roman
        }
        _ => number.to_string(),
    };
    let kind = |c: &char| matches!(c, '1' | 'a' | 'A' | 'i' | 'I');
    match first.and_then(|first| Some((first, first.chars().find(kind)?))) {
        Some((first, kind)) => {
            let own = written(kind);
            let own = if kind.is_ascii_uppercase() { own.to_ascii_uppercase() } else { own };
            first.replacen(kind, &own, 1)
        }
        None => format!("{number}."),
    }
}

/// Counts the numbered lines of a box, from its first line on.
///
/// Numbers count for each indent by itself, and start again after a line further out, or after one
/// at the same indent that isn't numbered or is counted another way; and where a line says so.
#[derive(Clone, Debug, Default)]
pub struct Counter {
    /// The numbered lists that are open, from the outermost in.
    open: Vec<Counting>,
}

/// A numbered list that is being counted.
#[derive(Clone, Debug, PartialEq)]
struct Counting {
    indent: f32,
    /// How its numbers are written.
    marker: Option<String>,
    first: u32,
    last: u32,
}

impl Counter {
    /// The number of the next line, which has this look and this kind of list. (One that goes on from
    /// the line above, and one with no words, isn't counted: don't ask for it.)
    pub fn next(&mut self, own: &ParagraphStyle, kind: ListStyle) -> Option<u32> {
        let indent = own.indent.unwrap_or(0.0);
        self.open.retain(|list| list.indent < indent + 0.5);
        let here = self.open.last().is_some_and(|list| (list.indent - indent).abs() < 0.5);
        if kind != ListStyle::Numbers {
            if here {
                self.open.pop();
            }
            return None;
        }
        // (The same first number on each line is how one list is written.)
        let goes_on = |list: &Counting| {
            !own.anew && list.marker == own.marker && own.start.is_none_or(|start| start == list.first)
        };
        if let Some(list) = self.open.last_mut().filter(|list| here && goes_on(list)) {
            list.last = list.last.saturating_add(1);
            return Some(list.last);
        }
        if here {
            self.open.pop();
        }
        let first = own.start.unwrap_or(1);
        self.open.push(Counting { indent, marker: own.marker.clone(), first, last: first });
        Some(first)
    }
}

/// The mark each line of `text` has, for a box whose own list is `list`: none for a line with no
/// words, one that goes on from the line above, and one that has none.
pub fn marks(paragraphs: &[ParagraphStyle], text: &str, list: ListStyle) -> Vec<Option<String>> {
    let mut counter = Counter::default();
    text.split('\n')
        .zip(paragraphs)
        .map(|(line, own)| {
            if own.continued || line.trim().is_empty() {
                return None;
            }
            let kind = own.list.unwrap_or(list);
            match counter.next(own, kind) {
                Some(number) => Some(numbered(own.marker.as_deref(), number)),
                None if kind == ListStyle::Bullets => Some(own.marker.clone().unwrap_or_else(|| "\u{2022}".to_owned())),
                None => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Object, ObjectKind, Role};

    #[test]
    fn lines_past_the_most_pictures_a_box_may_have_have_dots() {
        let picture =
            MarkPicture::new(30, 30, &(0..3600_u32).map(|at| ((at * at * 7) >> 3) as u8).collect::<Vec<_>>()).unwrap();
        let most = crate::mark_picture::MOST_LETTERS_TOGETHER / picture.saved().len();
        assert!(most + 1 < MOST_PARAGRAPHS, "{most}");
        let own = ParagraphStyle { marker_picture: Some(picture), indent: Some(5.0), ..Default::default() };
        let kept = |count: usize| normalize(vec![own.clone(); count], &"\n".repeat(count - 1));
        assert!(kept(most).iter().all(|line| *line == own));
        // Those before them keep theirs: a box grown too long by typing doesn't lose them all.
        let long = kept(most + 3);
        assert!(long[..most].iter().all(|line| *line == own));
        assert!(long[most..].iter().all(|line| line.marker_picture.is_none() && line.indent == own.indent));
    }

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
            let mut own = vec![at(&[1])[0].clone(), ParagraphStyle { continued: true, ..at(&[2])[0].clone() }];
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
        let theme = crate::Theme::builtin();
        let look = theme.templates[0].style_for(&Role::primary()).unwrap().clone();
        let after = |change: fn(&mut BoxStyle)| {
            let mut own = vec![own.clone(), ParagraphStyle::default()];
            let mut now = look.clone();
            change(&mut now);
            follow_box(&mut own, WholeBox::changed(&look, &now), now.list);
            own
        };
        assert_eq!(after(|look| look.size = 50.0)[0], own);
        assert_eq!(after(|look| look.align = Align::Left)[0], ParagraphStyle { align: None, ..own.clone() });
        let without = ParagraphStyle { list: None, start: None, ..own.clone() };
        assert_eq!(after(|look| look.list = ListStyle::Bullets)[0], without);
        assert_eq!(after(|look| look.paragraph_spacing = 5.0)[0], ParagraphStyle { before: None, ..own.clone() });
        assert_eq!(after(|look| look.line_height = 1.0)[0], ParagraphStyle { line_height: None, ..own.clone() });
        let mut all = vec![own.clone(), ParagraphStyle::default()];
        follow_box(&mut all, WholeBox::ALL, ListStyle::Bullets);
        assert!(all.is_empty(), "nothing left of them");
        // Without a list nothing is set in for its marks; with another kind of list it still is.
        let set_in = ParagraphStyle { indent: Some(40.0), hang: Some(40.0), ..own.clone() };
        for (list, left) in [(ListStyle::Numbers, Some(40.0)), (ListStyle::None, None)] {
            let mut own = vec![set_in.clone()];
            follow_box(&mut own, WholeBox { list: true, ..WholeBox::default() }, list);
            assert_eq!((own[0].indent, own[0].hang, own[0].align), (left, left, set_in.align), "{list:?}");
        }
        // A look pasted over the box is all its lines have.
        let mut object = Object::text(Role::primary(), "x\ny");
        let ObjectKind::Text { paragraphs, .. } = &mut object.kind else { panic!("text") };
        *paragraphs = vec![set_in.clone(), own.clone()];
        let pasted = crate::TextStyle { weight: Some(400), ..Default::default() };
        object.wear(pasted.clone());
        assert_eq!((object.text_style(), object.paragraphs().len()), (Some(&pasted), 0));
        // What a change sets, whether or not the box has it already.
        let set = |change: fn(&mut BoxStyle)| WholeBox::set_by(&look, change);
        assert_eq!(set(|look| look.weight = 400), WholeBox::default());
        for align in [Align::Left, Align::Center, Align::Right] {
            let set = WholeBox::set_by(&look, |look| look.align = align);
            assert_eq!(set, WholeBox { align: true, ..WholeBox::default() });
        }
        assert!(set(|look| look.list = ListStyle::None).list && set(|look| look.list = ListStyle::Bullets).list);
        assert!(set(|look| look.line_height = 0.75).line_height && set(|look| look.line_height += 0.5).line_height);
        assert!(set(|look| look.paragraph_spacing = 1.0).spacing && set(|look| look.paragraph_spacing = 3.0).spacing);
        assert!(set(|look| look.fill = Rgba::rgb(1, 2, 3)).color && set(|look| look.fill = Rgba::WHITE).color);
        // A colour for the box is its marks' too, and a new list has none of the old one's.
        let red = ParagraphStyle {
            marker_color: Some(Rgba::rgb(255, 0, 0)),
            marker_size: Some(0.5),
            indent: Some(40.0),
            ..Default::default()
        };
        for (color, list) in [(true, false), (false, true), (false, false)] {
            let mut own = vec![red.clone(); 2];
            follow_box(&mut own, WholeBox { color, list, align: true, ..WholeBox::default() }, ListStyle::Bullets);
            assert_eq!(own[1].marker_color.is_none(), color || list);
            assert_eq!(own[1].marker_size.is_none(), list);
        }
    }

    #[test]
    fn a_paragraph_whose_first_line_goes_begins_with_the_next() {
        // A / B, which goes on over C and D / E.
        let own = |indent: f32, continued| ParagraphStyle { indent: Some(indent), continued, ..Default::default() };
        let all = [own(1.0, false), own(2.0, false), own(2.0, true), own(2.0, true), own(5.0, false)];
        let after = |start, end, with: &str| {
            let (mut text, mut own) = ("A\nB\nC\nD\nE".to_owned(), all.to_vec());
            crate::edit_text(&mut text, &mut Vec::new(), &mut own, start, end, with);
            (text, told(&own), own.iter().map(|own| own.continued).collect::<Vec<_>>())
        };
        let is = |text: &str, told: &[u16], on: &[bool]| (text.to_owned(), told.to_vec(), on.to_vec());
        let without_b = is("A\nC\nD\nE", &[1, 2, 2, 5], &[false, false, true, false]);
        assert_eq!(after(2, 4, ""), without_b, "with the break after it");
        assert_eq!(after(1, 3, ""), without_b, "with the break before it");
        let without_c = is("A\nD\nE", &[1, 2, 5], &[false, false, false]);
        assert_eq!(after(2, 6, ""), without_c, "and the next");
        assert_eq!(after(1, 5, ""), without_c);
        assert_eq!(after(0, 4, ""), is("C\nD\nE", &[2, 2, 5], &[false, true, false]), "and the one above");
        assert_eq!(after(0, 4, "x\n"), is("x\nC\nD\nE", &[1, 2, 2, 5], &[false, false, true, false]));
        assert_eq!(after(1, 7, ""), is("A\nE", &[1, 5], &[false, false]), "all of it");
        // Where some of it is left, the rest still goes on from there.
        assert_eq!(after(4, 6, ""), is("A\nB\nD\nE", &[1, 2, 2, 5], &[false, false, true, false]));
        assert_eq!(after(1, 2, ""), is("AB\nC\nD\nE", &[1, 2, 2, 5], &[false, true, true, false]), "joined");
        assert_eq!(after(2, 3, "x"), is("A\nx\nC\nD\nE", &[1, 2, 2, 2, 5], &[false, false, true, true, false]));
        // The whole text set anew.
        let mut object = Object::text(Role::primary(), "A\nB\nC");
        let ObjectKind::Text { paragraphs, .. } = &mut object.kind else { panic!("text") };
        *paragraphs = all[..3].to_vec();
        object.set_text("A\nC");
        assert_eq!(object.paragraphs(), [own(1.0, false), own(2.0, false)]);
        // From a file, the first line goes on from nothing.
        assert_eq!(normalize(vec![own(1.0, true), own(1.0, true)], "x\ny"), [own(1.0, false), own(1.0, true)]);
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
    fn a_list_counts_as_its_first_number_is_written() {
        let of = |first: &str, numbers: &[u32]| {
            numbers.iter().map(|number| numbered(Some(first), *number)).collect::<Vec<_>>()
        };
        assert_eq!(numbered(None, 12), "12.");
        assert_eq!(of("1)", &[1, 12]), ["1)", "12)"]);
        assert_eq!(of("(1)", &[3]), ["(3)"]);
        assert_eq!(of("a.", &[1, 26, 27, 53, 79, 0]), ["a.", "z.", "aa.", "aaa.", "79.", "0."]);
        assert_eq!(of("A)", &[2]), ["B)"]);
        assert_eq!(of("i.", &[1, 4, 9, 14, 40, 1999, 4000]), ["i.", "iv.", "ix.", "xiv.", "xl.", "mcmxcix.", "4000."]);
        assert_eq!(of("I", &[6, u32::MAX]), ["VI", "4294967295"]);
        assert_eq!(of("\u{2013}", &[2]), ["2."], "a sign that isn't a number is none");
        let own = |marker: &str| ParagraphStyle {
            list: Some(ListStyle::Numbers),
            marker: Some(marker.to_owned()),
            start: Some(2),
            ..ParagraphStyle::default()
        };
        let marks = marks(&[own("a)"), own("a)")], "x\ny", ListStyle::None);
        assert_eq!(marks, [Some("b)".to_owned()), Some("c)".to_owned())]);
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
        let letter = ParagraphStyle { marker: Some("a.".to_owned()), ..numbered(0.0) };
        assert_eq!(of(&[numbered(0.0), letter.clone(), letter]), "1. a. b.", "one written another way is another");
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
        *paragraphs = vec![Default::default(), ParagraphStyle { continued: true, ..at(&[40])[0].clone() }];
        let saved = serde_json::to_string(&object).unwrap();
        assert!(saved.contains(r#""paragraphs":[{},{"indent":40.0,"continued":true}]"#), "{saved}");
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

    /// A list that begins anew keeps its numbers as its lines are parted, joined and taken out.
    #[test]
    fn a_list_that_begins_anew_goes_on_doing_so() {
        let numbered = |anew| ParagraphStyle { list: Some(ListStyle::Numbers), anew, ..ParagraphStyle::default() };
        let after = |start: usize, end: usize, with: &str| {
            let mut own = vec![numbered(false), numbered(false), numbered(true), numbered(false)];
            let text = "aa\nbb\ncc\ndd";
            edit(&mut own, text, start, end, with);
            let all: Vec<char> = text.chars().collect();
            let now: String =
                all[..start].iter().copied().chain(with.chars()).chain(all[end..].iter().copied()).collect();
            let marks = marks(&own, &now, ListStyle::None);
            marks.into_iter().map(Option::unwrap_or_default).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(after(0, 0, ""), "1. 2. 1. 2.");
        assert_eq!(after(8, 8, "\nx"), "1. 2. 1. 2. 3.", "Enter after its first line");
        assert_eq!(after(7, 7, "\n"), "1. 2. 1. 2. 3.", "and within it");
        assert_eq!(after(6, 6, "\n"), "1. 2.  1. 2.", "and before it");
        assert_eq!(after(6, 6, "x\n"), "1. 2. 1. 2. 3.", "a line put in before it");
        assert_eq!(after(6, 9, ""), "1. 2. 1.", "its first line taken out");
        assert_eq!(after(5, 6, ""), "1. 2. 3.", "joined with the one above");
        let mut own = vec![numbered(false), numbered(true)];
        follow_box(&mut own, WholeBox { list: true, ..WholeBox::default() }, ListStyle::Numbers);
        assert_eq!(own, []);
        assert_eq!(serde_json::to_string(&ParagraphStyle::default()).unwrap(), "{}");
    }
}
