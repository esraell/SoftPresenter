//! Where a caret goes among a box's words, for typing them on the slide itself: the words are
//! fitted and placed by the code that draws them ([`crate::scene::place_text`]), and the caret,
//! the selection and a press of the pointer are worked out from that same layout. Nothing here
//! draws, and nothing needs a GPU.
//!
//! Places in the words are counted in the characters of the words as they are kept (as spans
//! are), whatever the box's look makes of them when it draws them (capitals, bullets, lines
//! joined): [`sp_model::DrawnMap`] says where each drawn character came from.

use parley::{Affinity, Cluster, Cursor, Selection};
use sp_model::{Align, Slide, SlideRect, Theme, Uuid, VAlign};

use crate::Fonts;
use crate::scene::{Placed, place_object_words};

/// The words of one text object as they lie on the slide. Everything it says is in slide units,
/// in the box's own upright space: for a box that is turned or flipped, [`TextPlace::to_box`]
/// and [`TextPlace::on_slide`] go between that space and the slide.
pub struct TextPlace {
    placed: Placed,
    /// Where each drawn character starts in the drawn text, in bytes, and the text's length.
    starts: Vec<usize>,
    /// Where each drawn character came from in the kept words.
    origins: Vec<Option<u32>>,
    /// How many characters the kept words have.
    length: usize,
    frame: SlideRect,
    rotation: f32,
    flips: (bool, bool),
    /// For a caret in a box with no words: how tall a line is, and where the words would go.
    line: f32,
    align: Align,
    valign: VAlign,
}

/// A caret: a line from `top` to `bottom` at `x`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaretLine {
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
}

/// One drawn line of the words: the characters of the kept words it holds (`from` to `to`, its
/// line break not counted), and where its words lie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLine {
    pub from: usize,
    pub to: usize,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

/// Where the words of the text object `id` lie on `slide`, drawn in `theme` as the Edit view's
/// picture draws them. `None` when the slide has no such text object, or it isn't drawn there.
pub fn text_place(fonts: &mut Fonts, slide: &Slide, theme: &Theme, id: Uuid) -> Option<TextPlace> {
    let (placed, look, frame, object) = place_object_words(fonts, slide, theme, id, 0.0)?;
    let kept = object.as_text().unwrap_or_default();
    let own = sp_model::paragraphs::drawn(object.paragraphs(), kept, &look);
    let map = sp_model::paragraphs::look_of_words(own, &look).drawn_map(kept, object.spans(), look.scroll.sideways());
    let length = kept.chars().count();
    // The map is made by the same changes as the words drawn; should the two ever differ, a
    // caret is placed character for character rather than by a map of other words.
    let origins = if map.text == placed.text {
        map.origins
    } else {
        (0..placed.text.chars().count()).map(|at| Some(at.min(length.saturating_sub(1)) as u32)).collect()
    };
    let mut starts: Vec<usize> = placed.text.char_indices().map(|(at, _)| at).collect();
    starts.push(placed.text.len());
    Some(TextPlace {
        line: placed.size * look.line_height.clamp(0.5, 4.0),
        placed,
        starts,
        origins,
        length,
        frame,
        rotation: object.rotation,
        flips: (object.flip_h, object.flip_v),
        align: look.align,
        valign: look.valign,
    })
}

impl TextPlace {
    /// The box the words are drawn in, as the slide's picture has it (fitted to its text when
    /// the box is set so).
    pub fn frame(&self) -> SlideRect {
        self.frame
    }

    /// The size the words are drawn at, in slide units.
    pub fn size(&self) -> f32 {
        self.placed.size
    }

    /// How many characters the kept words have.
    pub fn length(&self) -> usize {
        self.length
    }

    fn centre(&self) -> (f32, f32) {
        (self.frame.x + self.frame.w / 2.0, self.frame.y + self.frame.h / 2.0)
    }

    fn mirrored(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let (cx, cy) = self.centre();
        (if self.flips.0 { 2.0 * cx - x } else { x }, if self.flips.1 { 2.0 * cy - y } else { y })
    }

    fn turned(&self, (x, y): (f32, f32), by: f32) -> (f32, f32) {
        let (cx, cy) = self.centre();
        let (sin, cos) = by.to_radians().sin_cos();
        let (dx, dy) = (x - cx, y - cy);
        (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
    }

    /// A point of the slide, in the box's own upright space (the box turned back and flipped
    /// back about its middle).
    pub fn to_box(&self, point: (f32, f32)) -> (f32, f32) {
        self.mirrored(self.turned(point, -self.rotation))
    }

    /// A point of the box's own upright space, where it is drawn on the slide.
    pub fn on_slide(&self, point: (f32, f32)) -> (f32, f32) {
        self.turned(self.mirrored(point), self.rotation)
    }

    /// The byte of the drawn text a caret at `at` (a character of the kept words) sits before.
    fn byte_of(&self, at: usize) -> usize {
        let at = at.min(self.length) as u32;
        let is = |wanted: u32| move |origin: &Option<u32>| *origin == Some(wanted);
        // After the character before it, where that one is drawn; else before its own.
        let after = at.checked_sub(1).and_then(|before| self.origins.iter().rposition(is(before))).map(|d| d + 1);
        let drawn = after
            .or_else(|| self.origins.iter().position(is(at)))
            .or_else(|| self.origins.iter().rposition(|origin| origin.is_some_and(|o| o < at)).map(|d| d + 1))
            .or_else(|| self.origins.iter().position(|origin| origin.is_some_and(|o| o > at)))
            .unwrap_or(self.origins.len());
        self.starts[drawn.min(self.starts.len() - 1)]
    }

    /// The character of the kept words a caret before `byte` of the drawn text is at.
    fn char_of(&self, byte: usize) -> usize {
        let drawn = self.starts.partition_point(|start| *start < byte).min(self.origins.len());
        let before = drawn.checked_sub(1).and_then(|d| self.origins[d]).map(|o| o as usize + 1);
        let here = self.origins.get(drawn).copied().flatten().map(|o| o as usize);
        let ahead = || self.origins[drawn..].iter().flatten().next().map(|o| *o as usize);
        let behind = || self.origins[..drawn].iter().flatten().next_back().map(|o| *o as usize + 1);
        // At the very end of the words drawn, the end of the words kept (a line break left
        // undrawn at their end is before it).
        if drawn == self.origins.len() {
            return self.length;
        }
        before.or(here).or_else(ahead).or_else(behind).unwrap_or(0).min(self.length)
    }

    fn cursor(&self, at: usize, upstream: bool) -> Cursor {
        let affinity = if upstream { Affinity::Upstream } else { Affinity::Downstream };
        Cursor::from_byte_index(&self.placed.layout, self.byte_of(at), affinity)
    }

    /// Which line of the layout holds `y` (the layout's own, paragraph gaps not counted).
    fn line_at(&self, y: f32) -> usize {
        let lines = self.placed.layout.len();
        (0..lines)
            .find(|at| self.placed.layout.get(*at).is_some_and(|line| y < line.metrics().block_max_coord))
            .unwrap_or(lines.saturating_sub(1))
    }

    fn gap(&self, line: usize) -> f32 {
        self.placed.layout.get(line).map_or(0.0, |line| self.placed.gap_before(line.text_range().start) as f32)
    }

    /// How far right of where the layout says a line lies: that of its column.
    fn across(&self, line: usize) -> f32 {
        self.placed.layout.get(line).map_or(0.0, |line| self.placed.across(line.text_range().start) as f32)
    }

    /// A caret in the layout's own space: where it is across, and the line it is on.
    fn caret_in_layout(&self, at: usize, upstream: bool) -> Option<(f32, usize)> {
        let found = self.cursor(at, upstream).geometry(&self.placed.layout, 0.0);
        (found.y1 > found.y0).then(|| (found.x0 as f32, self.line_at(((found.y0 + found.y1) / 2.0) as f32)))
    }

    /// The caret at `at`. Where the words wrap, one place in them has two on the slide: the end
    /// of one line (`upstream`) and the start of the next.
    pub fn caret(&self, at: usize, upstream: bool) -> CaretLine {
        let (left, top) = (self.placed.left as f32, self.placed.top as f32);
        let line = self.caret_in_layout(at, upstream).and_then(|(x, line)| {
            let metrics = *self.placed.layout.get(line)?.metrics();
            let gap = self.gap(line);
            let from = metrics.block_min_coord.min(metrics.content_block_min_coord);
            let to = metrics.block_max_coord.max(metrics.content_block_max_coord);
            Some(CaretLine { x: left + self.across(line) + x, top: top + from + gap, bottom: top + to + gap })
        });
        // No words, and no line to stand on: where the first letter typed will go.
        line.unwrap_or_else(|| {
            let rect = self.placed.rect;
            let x = match self.align {
                Align::Left | Align::Justify => rect.x,
                Align::Center => rect.x + rect.w / 2.0,
                Align::Right => rect.x + rect.w,
            };
            let from = match self.valign {
                VAlign::Top => top,
                VAlign::Middle => top - self.line / 2.0,
                VAlign::Bottom => top - self.line,
            };
            CaretLine { x, top: from, bottom: from + self.line }
        })
    }

    /// A point of the box's space, in the layout's own: on the line it is on or nearest to.
    fn in_layout(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let (x, y) = (x - self.placed.left as f32, y - self.placed.top as f32);
        // The lines of the column it is in or, between two, right of.
        let lines = 0..self.placed.layout.len();
        let column = lines.clone().map(|at| self.across(at)).filter(|across| *across <= x.max(0.0)).fold(0.0, f32::max);
        let mut column = lines.filter(|at| self.across(*at) == column);
        let mut last = 0;
        let on = column
            .find(|at| {
                last = *at;
                self.placed.layout.get(*at).is_some_and(|line| y < line.metrics().block_max_coord + self.gap(*at))
            })
            .unwrap_or(last);
        let y = self.placed.layout.get(on).map_or(0.0, |line| {
            let metrics = line.metrics();
            let middle = (metrics.block_min_coord + metrics.block_max_coord) / 2.0;
            // Inside the line, clear of its edges, so the line found is this one.
            (y - self.gap(on)).min((metrics.block_max_coord - 0.01).max(middle)).max(metrics.block_min_coord)
        });
        (x - self.across(on), y)
    }

    fn at_point(&self, point: (f32, f32)) -> (usize, bool) {
        if self.placed.layout.is_empty() {
            return (self.length, false);
        }
        let (x, y) = self.in_layout(point);
        let found = Cursor::from_point(&self.placed.layout, x, y);
        (self.char_of(found.index()), found.affinity() == Affinity::Upstream)
    }

    /// The place in the words nearest a point of the box's space, and whether it is the end of
    /// a wrapped line (see [`TextPlace::caret`]).
    pub fn hit(&self, x: f32, y: f32) -> (usize, bool) {
        self.at_point((x, y))
    }

    /// The word at a point of the box's space: its first character, and one past its last.
    pub fn word_at(&self, x: f32, y: f32) -> (usize, usize) {
        if self.placed.layout.is_empty() {
            return (self.length, self.length);
        }
        let (x, y) = self.in_layout((x, y));
        let range = Selection::word_from_point(&self.placed.layout, x, y).text_range();
        let (from, to) = (self.char_of(range.start), self.char_of(range.end));
        (from.min(to), from.max(to))
    }

    /// The caret one line up or down from `at`, keeping to `x` across (the caret's own without
    /// one): the place, whether it is the end of a wrapped line, and the `x` kept to. Up from
    /// the first line is the start of the words, down from the last their end.
    pub fn up_or_down(&self, at: usize, upstream: bool, x: Option<f32>, down: bool) -> (usize, bool, f32) {
        let left = self.placed.left as f32;
        let Some((own_x, line)) = self.caret_in_layout(at, upstream) else {
            return (at.min(self.length), false, x.unwrap_or(left));
        };
        // (Counted in its column, so that it goes on at the same place in the next.)
        let x = x.map_or(left + own_x, |x| x - self.across(line));
        let target = if down { line + 1 } else { line.wrapping_sub(1) };
        let Some(metrics) = self.placed.layout.get(target).map(|line| *line.metrics()) else {
            return (if down { self.length } else { 0 }, false, x + self.across(line));
        };
        let middle = (metrics.block_min_coord + metrics.block_max_coord) / 2.0;
        let found = Cursor::from_point(&self.placed.layout, x - left, middle);
        (self.char_of(found.index()), found.affinity() == Affinity::Upstream, x + self.across(target))
    }

    /// The start (or the `end`) of the drawn line the caret at `at` is on.
    pub fn line_edge(&self, at: usize, upstream: bool, end: bool) -> (usize, bool) {
        let Some((_, line)) = self.caret_in_layout(at, upstream) else { return (at.min(self.length), false) };
        let Some(metrics) = self.placed.layout.get(line).map(|line| *line.metrics()) else {
            return (at.min(self.length), false);
        };
        let middle = (metrics.block_min_coord + metrics.block_max_coord) / 2.0;
        let far = if end { 1.0e7 } else { -1.0e7 };
        let found = Cursor::from_point(&self.placed.layout, far, middle);
        (self.char_of(found.index()), found.affinity() == Affinity::Upstream)
    }

    /// Whether a caret may stand before `byte` of the drawn text: not inside a letter made of
    /// several characters (a letter with its accent, a flag).
    fn between_letters(&self, byte: usize) -> bool {
        byte >= self.placed.text.len()
            || Cluster::from_byte_index(&self.placed.layout, byte).is_none_or(|c| c.text_range().start == byte)
    }

    /// The next place a caret can stand after `at` (`forward`) or before it: one letter on,
    /// past anything the box's look doesn't draw.
    pub fn step(&self, at: usize, forward: bool) -> usize {
        let at = at.min(self.length);
        let here = self.byte_of(at);
        let stands = |to: &usize| {
            let byte = self.byte_of(*to);
            byte != here && self.between_letters(byte)
        };
        if forward {
            (at + 1..self.length).find(stands).unwrap_or(self.length)
        } else {
            (1..at).rev().find(stands).unwrap_or(0)
        }
    }

    /// The rectangles that cover the words from `from` to `to`, a line at a time.
    pub fn selection(&self, from: usize, to: usize) -> Vec<SlideRect> {
        let (from, to) = (from.min(to), from.max(to));
        let picked = Selection::new(self.cursor(from, false), self.cursor(to, true));
        let (left, top) = (self.placed.left, self.placed.top);
        picked
            .geometry(&self.placed.layout)
            .into_iter()
            .map(|(rect, line)| {
                let gap = f64::from(self.gap(line));
                SlideRect {
                    x: (left + rect.x0) as f32 + self.across(line),
                    y: (top + rect.y0 + gap) as f32,
                    w: (rect.x1 - rect.x0) as f32,
                    h: (rect.y1 - rect.y0) as f32,
                }
            })
            .collect()
    }

    /// The drawn lines, from the top.
    pub fn lines(&self) -> Vec<TextLine> {
        let (left, top) = (self.placed.left as f32, self.placed.top as f32);
        self.placed
            .layout
            .lines()
            .enumerate()
            .map(|(at, line)| {
                let (metrics, range, gap) = (line.metrics(), line.text_range(), self.gap(at));
                let left = left + self.across(at);
                // Without the line break that ends it.
                let ends_in_break = self.placed.text[range.clone()].ends_with('\n');
                let end = if ends_in_break { range.end - 1 } else { range.end };
                TextLine {
                    from: self.char_of(range.start),
                    to: self.char_of(end.max(range.start)),
                    left: left + metrics.inline_min_coord + metrics.offset,
                    right: left + metrics.inline_min_coord + metrics.offset + metrics.advance,
                    top: top + metrics.block_min_coord + gap,
                    bottom: top + metrics.block_max_coord + gap,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use sp_model::{Caps, ListStyle, Object, Role, Scaling};

    use super::*;

    /// The built-in theme with its main box changed, in every template.
    fn themed(change: impl Fn(&mut sp_model::BoxStyle)) -> Theme {
        let mut theme = Theme::builtin();
        for template in &mut theme.templates {
            for look in &mut template.boxes {
                if look.role == Role::primary() {
                    look.rect = SlideRect { x: 160.0, y: 140.0, w: 1600.0, h: 800.0 };
                    look.scaling = Scaling::None;
                    change(look);
                }
            }
        }
        theme
    }

    fn placed_in(theme: &Theme, words: &str) -> TextPlace {
        let slide = Slide::new(vec![Object::text(Role::primary(), words)]);
        let id = slide.objects[0].id;
        text_place(&mut Fonts::bundled_only(), &slide, theme, id).expect("the words are placed")
    }

    fn placed(words: &str) -> TextPlace {
        placed_in(&themed(|_| {}), words)
    }

    fn middle(caret: CaretLine) -> f32 {
        (caret.top + caret.bottom) / 2.0
    }

    /// Which drawn line a place in the words is on, by where its caret is drawn.
    fn line_of(place: &TextPlace, at: usize, upstream: bool) -> usize {
        let y = middle(place.caret(at, upstream));
        place.lines().iter().position(|line| line.top <= y && y < line.bottom).expect("the caret is on a line")
    }

    const PARAGRAPH: &str = "Morning light is rising over every hill and every valley of the land \
        and all the rivers run to meet the sea while we stand and sing together of the day that \
        is to come and of the night that is behind us now and ever more";

    #[test]
    fn a_caret_sits_at_the_ends_of_its_line_where_the_renderer_put_them() {
        for words in ["Light rises", "Свет восходит", "straße"] {
            let place = placed(words);
            let [line] = place.lines()[..] else { panic!("{words}: one line") };
            let (first, last) = (place.caret(0, false), place.caret(words.chars().count(), false));
            assert!((first.x - line.left).abs() < 0.5, "{words}: starts at {} of {line:?}", first.x);
            assert!((last.x - line.right).abs() < 0.5, "{words}: ends at {} of {line:?}", last.x);
            assert!(line.right > line.left && last.bottom > last.top, "{words}: {line:?} {last:?}");
            // The caret is as tall as its line at least, and on it.
            assert!(last.top <= line.top + 0.01 && last.bottom >= line.bottom - 0.01, "{words}: {last:?} {line:?}");
            assert_eq!((line.from, line.to), (0, words.chars().count()), "{words}");
        }
    }

    #[test]
    fn a_press_on_a_caret_finds_its_place_again_and_carets_go_on_across_the_line() {
        let words = "Light rises";
        let place = placed(words);
        let mut before = f32::NEG_INFINITY;
        for at in 0..=words.chars().count() {
            let caret = place.caret(at, false);
            assert!(caret.x > before, "place {at} is right of the one before it");
            before = caret.x;
            assert_eq!(place.hit(caret.x, middle(caret)).0, at, "a press on the caret at {at}");
        }
        // A press far to the left, to the right, above and below still finds a place.
        let line = place.lines()[0];
        assert_eq!(place.hit(line.left - 500.0, line.top).0, 0);
        assert_eq!(place.hit(line.right + 500.0, line.top).0, words.len());
        assert_eq!(place.hit(line.right + 500.0, line.bottom + 900.0).0, words.len());
        assert_eq!(place.hit(line.left - 500.0, line.top - 900.0).0, 0);
    }

    #[test]
    fn a_word_is_found_under_a_point() {
        let place = placed("Light rises");
        let inside = place.caret(8, false);
        assert_eq!(place.word_at(inside.x + 1.0, middle(inside)), (6, 11));
        let first = place.caret(2, false);
        let (from, to) = place.word_at(first.x + 1.0, middle(first));
        assert!(from == 0 && (5..=6).contains(&to), "{from}..{to}");
    }

    #[test]
    fn words_that_wrap_are_lines_one_after_another_and_up_and_down_move_by_them() {
        let place = placed(PARAGRAPH);
        let lines = place.lines();
        assert!(lines.len() >= 3, "the paragraph wraps: {lines:?}");
        for pair in lines.windows(2) {
            assert!(pair[0].to <= pair[1].from && pair[0].from < pair[0].to, "{pair:?}");
            assert!(pair[1].top >= pair[0].bottom - 0.01, "each line is under the one before: {pair:?}");
        }
        assert_eq!((lines[0].from, lines[lines.len() - 1].to), (0, PARAGRAPH.chars().count()));
        // From the middle of the second line: up is on the first, down on the third, and the
        // caret keeps its place across as well as the letters allow.
        let start = (lines[1].from + lines[1].to) / 2;
        let x = place.caret(start, false).x;
        let (up, up_end, kept) = place.up_or_down(start, false, None, false);
        assert_eq!(line_of(&place, up, up_end), 0);
        assert!((kept - x).abs() < 0.01);
        assert!((place.caret(up, up_end).x - x).abs() < place.size(), "about the same place across");
        let (down, down_end, _) = place.up_or_down(start, false, None, true);
        assert_eq!(line_of(&place, down, down_end), 2);
        // Down and up again comes back to the line it left, at the place it kept to.
        let (back, back_end, _) = place.up_or_down(down, down_end, Some(kept), false);
        assert_eq!(line_of(&place, back, back_end), 1);
        assert_eq!(back, start);
        // Past the first line and the last: the start and the end of the words.
        assert_eq!(place.up_or_down(up, up_end, None, false).0, 0);
        let last = lines[lines.len() - 1];
        assert_eq!(place.up_or_down(last.from + 1, false, None, true).0, PARAGRAPH.chars().count());
    }

    #[test]
    fn the_ends_of_a_wrapped_line_are_two_places_for_one_caret() {
        let place = placed(PARAGRAPH);
        let lines = place.lines();
        let inside = lines[1].from + 3;
        let (start, start_end) = place.line_edge(inside, false, false);
        let (end, end_end) = place.line_edge(inside, false, true);
        assert_eq!((start, line_of(&place, start, start_end)), (lines[1].from, 1));
        assert_eq!((end, line_of(&place, end, end_end)), (lines[1].to, 1));
        // The same place in the words, shown at the start of the next line.
        assert_eq!(lines[1].to, lines[2].from);
        assert_eq!(line_of(&place, lines[2].from, false), 2);
        assert!(place.caret(end, end_end).x > place.caret(lines[2].from, false).x);
    }

    #[test]
    fn written_lines_have_a_caret_each_and_an_empty_one_too() {
        let place = placed("one\ntwo two\nthree");
        let lines = place.lines();
        assert_eq!(lines.iter().map(|line| (line.from, line.to)).collect::<Vec<_>>(), [(0, 3), (4, 11), (12, 17)]);
        // The end of a written line, and the start of the next, are two places.
        assert_eq!((line_of(&place, 3, false), line_of(&place, 4, false)), (0, 1));
        assert_eq!(place.line_edge(6, false, true).0, 11);
        assert_eq!(place.line_edge(6, false, false).0, 4);
        assert!(place.up_or_down(6, false, None, false).0 <= 3);
        assert!((12..=17).contains(&place.up_or_down(6, false, None, true).0));
        // A line break at the end: the caret after it is a line lower.
        let ended = placed("abc\n");
        let (before, after) = (ended.caret(3, false), ended.caret(4, false));
        assert!(after.top >= before.bottom - 0.01, "{before:?} then {after:?}");
        assert!(after.bottom > after.top);
        // No words at all: a caret all the same, as tall as a line, inside the box.
        let empty = placed("");
        let caret = empty.caret(0, false);
        let frame = empty.frame();
        assert!(caret.bottom - caret.top > 10.0, "{caret:?}");
        assert!(caret.x >= frame.x && caret.x <= frame.x + frame.w, "{caret:?} in {frame:?}");
        assert!(caret.top >= frame.y - 0.01 && caret.bottom <= frame.y + frame.h + 0.01, "{caret:?} in {frame:?}");
        assert_eq!(empty.hit(frame.x + 10.0, frame.y + 10.0).0, 0);
        assert_eq!((empty.step(0, true), empty.step(0, false)), (0, 0));
    }

    #[test]
    fn a_caret_steps_letter_by_letter_and_never_into_a_letter() {
        let place = placed("ab\ncd");
        assert_eq!((0..5).map(|at| place.step(at, true)).collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
        assert_eq!((1..=5).map(|at| place.step(at, false)).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
        assert_eq!((place.step(5, true), place.step(0, false)), (5, 0));
        // "e" with an accent of its own after it is one letter of two characters.
        let accented = placed("e\u{301}a");
        assert_eq!(accented.step(0, true), 2);
        assert_eq!(accented.step(2, false), 0);
    }

    #[test]
    fn capitals_and_bullets_are_drawn_and_the_caret_counts_the_words_as_kept() {
        let theme = themed(|look| {
            look.caps = Caps::AllCaps;
            look.list = ListStyle::Bullets;
            look.align = Align::Left;
        });
        let words = "straße\nab";
        let place = placed_in(&theme, words);
        let lines = place.lines();
        assert_eq!(lines.iter().map(|line| (line.from, line.to)).collect::<Vec<_>>(), [(0, 6), (7, 9)]);
        // The first place is after the bullet; the last of a line at its end, though "ß" is
        // drawn as two letters.
        assert!(place.caret(0, false).x > lines[0].left + 1.0);
        assert!((place.caret(6, false).x - lines[0].right).abs() < 0.5);
        assert!((place.caret(9, false).x - lines[1].right).abs() < 0.5);
        assert_eq!((line_of(&place, 6, false), line_of(&place, 7, false)), (0, 1));
        assert!(place.caret(7, false).x > lines[1].left + 1.0, "after the second bullet");
        // Every place has a caret of its own, found again by a press on it, and the arrows
        // pass through them all, forwards and back.
        let mut at = 0;
        let mut passed = vec![0];
        while at < place.length() {
            at = place.step(at, true);
            passed.push(at);
            let caret = place.caret(at, false);
            assert_eq!(place.hit(caret.x, middle(caret)).0, at, "a press on the caret at {at}");
        }
        assert_eq!(passed, (0..=9).collect::<Vec<_>>());
        while at > 0 {
            let before = place.step(at, false);
            assert_eq!(before, at - 1);
            at = before;
        }
    }

    #[test]
    fn selected_words_are_covered_a_line_at_a_time() {
        let place = placed("one\ntwo two\nthree");
        assert!(place.selection(5, 5).is_empty());
        let lines = place.lines();
        let one = place.selection(4, 11);
        let [rect] = one[..] else { panic!("one line's words: {one:?}") };
        assert!((rect.x - lines[1].left).abs() < 0.5 && (rect.x + rect.w - lines[1].right).abs() < 0.5, "{rect:?}");
        assert!(rect.y <= lines[1].top + 0.01 && rect.y + rect.h >= lines[1].bottom - 0.01, "{rect:?}");
        // Backwards is the same; across lines there is a rectangle on each.
        assert_eq!(place.selection(11, 4), one);
        let all = place.selection(0, 17);
        assert_eq!(all.len(), 3, "{all:?}");
        assert!(all.windows(2).all(|pair| pair[1].y >= pair[0].y + pair[0].h - 0.01), "{all:?}");
    }

    #[test]
    fn paragraph_spacing_moves_the_carets_and_the_presses_with_the_lines() {
        let theme = themed(|look| look.paragraph_spacing = 90.0);
        let spaced = placed_in(&theme, "one\ntwo");
        let close = placed("one\ntwo");
        let (a, b) = (spaced.lines(), close.lines());
        assert!(((a[1].top - a[0].top) - (b[1].top - b[0].top) - 90.0).abs() < 0.5, "{a:?} {b:?}");
        let caret = spaced.caret(5, false);
        assert!(caret.top <= a[1].top + 0.01 && caret.bottom >= a[1].bottom - 0.01, "{caret:?} on {:?}", a[1]);
        assert_eq!(spaced.hit(caret.x, middle(caret)).0, 5);
        assert!(spaced.up_or_down(5, false, None, false).0 <= 3);
        let picked = spaced.selection(4, 7);
        assert!(picked[0].y <= a[1].top + 0.01 && picked[0].y + picked[0].h >= a[1].bottom - 0.01, "{picked:?}");
    }

    #[test]
    fn a_turned_and_flipped_box_is_pressed_where_it_is_drawn() {
        let mut object = Object::text(Role::primary(), "Light rises");
        object.frame = Some(SlideRect { x: 400.0, y: 300.0, w: 900.0, h: 300.0 });
        object.rotation = 30.0;
        object.flip_h = true;
        let slide = Slide::new(vec![object]);
        let place = text_place(&mut Fonts::bundled_only(), &slide, &themed(|_| {}), slide.objects[0].id).unwrap();
        for at in [0, 4, 11] {
            let caret = place.caret(at, false);
            let on_slide = place.on_slide((caret.x, middle(caret)));
            let back = place.to_box(on_slide);
            assert!((back.0 - caret.x).abs() < 0.01 && (back.1 - middle(caret)).abs() < 0.01, "{back:?} {caret:?}");
            assert_eq!(place.hit(back.0, back.1).0, at);
        }
        // Turned about its middle, which stays where it is.
        let centre = (850.0, 450.0);
        let same = place.on_slide(centre);
        assert!((same.0 - centre.0).abs() < 0.01 && (same.1 - centre.1).abs() < 0.01);
        let corner = place.on_slide((400.0, 300.0));
        assert!((corner.0 - 400.0).abs() > 1.0 || (corner.1 - 300.0).abs() > 1.0);
    }

    #[test]
    fn a_slide_without_the_object_or_with_a_shape_there_has_no_words_to_place() {
        let slide = Slide::new(vec![Object::text(Role::primary(), "words")]);
        let mut fonts = Fonts::bundled_only();
        assert!(text_place(&mut fonts, &slide, &Theme::builtin(), Uuid::new_v4()).is_none());
    }
}
