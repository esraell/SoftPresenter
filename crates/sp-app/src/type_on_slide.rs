//! Typing a box's words on the slide itself, where they are and as they look: the Edit view's
//! picture of the slide goes on drawing the words (the screens' own renderer), and this adds
//! only a caret, the selection and a thin frame over it, and takes the keys. Where the caret
//! goes, what a press of the pointer hits and what a line is all come from the renderer's own
//! layout of the words ([`sp_render::TextPlace`]), so what is typed is seen as the screens will
//! show it: the same font, size, colour, wrapping and place.
//!
//! The words are changed an edit at a time ([`sp_model::Object::replace_text`]), so words styled
//! one by one keep their looks: typing inside a styled word goes on in its look.

use egui::{Color32, Event, Key, Modifiers, Pos2, Rect, Stroke, vec2};
use sp_model::{Slide, Theme, Uuid};
use sp_render::TextPlace;

use crate::editor::EditDraft;

/// The caret among the words being typed: where the selection began (`anchor`) and where the
/// caret is (`focus`), counted in characters of the words; the same when nothing is selected.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caret {
    pub anchor: usize,
    pub focus: usize,
    /// Where the words wrap, one place in them is the end of a line and the start of the next:
    /// set when the caret is at the end of the upper one.
    pub upstream: bool,
    /// The place across the slide the caret keeps to as it goes up and down the lines.
    pub column: Option<f32>,
    /// The words an input method is still composing, first and one past the last: the next
    /// thing it says takes their place.
    pub composing: Option<(usize, usize)>,
    /// When the caret last moved, so it shows steadily then and blinks from there.
    pub moved: f64,
}

impl Caret {
    /// A caret at one place, nothing selected.
    pub fn at(at: usize) -> Caret {
        Caret { anchor: at, focus: at, ..Caret::default() }
    }

    /// The words from `from` to `to` selected, the caret at their end.
    pub fn select(from: usize, to: usize) -> Caret {
        Caret { anchor: from, focus: to, upstream: to > from, ..Caret::default() }
    }

    /// The first selected character and one past the last (the same with nothing selected).
    pub fn range(&self) -> (usize, usize) {
        (self.anchor.min(self.focus), self.anchor.max(self.focus))
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.focus
    }

    /// Keeps the caret inside words of `length` characters (after Undo, or a change made
    /// elsewhere).
    fn keep_within(&mut self, length: usize) {
        (self.anchor, self.focus) = (self.anchor.min(length), self.focus.min(length));
        self.composing = self.composing.filter(|(from, to)| from <= to && *to <= length);
    }

    fn go(&mut self, to: usize, upstream: bool, extend: bool) {
        self.focus = to;
        self.upstream = upstream;
        if !extend {
            self.anchor = to;
        }
        self.composing = None;
    }
}

/// The one field words are typed in on the slide. While it has the keyboard the toolkit counts
/// it as a text field ([`show`] sees to that), so every rule the window has for a field being
/// typed in holds for it: Delete, the arrows and the letters are the words', not the box's.
pub fn field_id() -> egui::Id {
    egui::Id::unique("typing on the slide")
}

thread_local! {
    /// The window's own fonts for laying the words out, found once and kept.
    static FONTS: std::cell::RefCell<Option<sp_render::Fonts>> = const { std::cell::RefCell::new(None) };
}

/// Where the words of the text object `id` lie on `slide`, as the Edit view's picture draws
/// them in `theme`. `None` when it isn't a text object drawn there.
pub fn place(slide: &Slide, theme: &Theme, id: Uuid) -> Option<TextPlace> {
    FONTS.with_borrow_mut(|fonts| {
        // The tests lay words out in the bundled face alone, the same on every computer.
        let fonts = fonts
            .get_or_insert_with(|| if cfg!(test) { sp_render::Fonts::bundled_only() } else { sp_render::Fonts::new() });
        sp_render::text_place(fonts, slide, theme, id)
    })
}

/// What a run of keys came to, besides the words and the caret themselves.
#[derive(Debug, Default, PartialEq)]
pub struct Typed {
    /// The words changed.
    pub changed: bool,
    /// The caret or the selection moved.
    pub moved: bool,
    /// Words to put on the clipboard (Copy, Cut).
    pub copy: Option<String>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '\'' || c == '\u{2019}'
}

/// Where the word before `at` starts, past any spaces and marks between.
fn word_before(words: &[char], at: usize) -> usize {
    let mut at = at.min(words.len());
    while at > 0 && !is_word(words[at - 1]) {
        at -= 1;
    }
    while at > 0 && is_word(words[at - 1]) {
        at -= 1;
    }
    at
}

/// Where the word after `at` ends, past any spaces and marks between.
fn word_after(words: &[char], at: usize) -> usize {
    let mut at = at.min(words.len());
    while at < words.len() && !is_word(words[at]) {
        at += 1;
    }
    while at < words.len() && is_word(words[at]) {
        at += 1;
    }
    at
}

/// The written line (between line breaks) that holds `at`: its first character and one past
/// its last.
fn written_line(words: &[char], at: usize) -> (usize, usize) {
    let at = at.min(words.len());
    let from = words[..at].iter().rposition(|c| *c == '\n').map_or(0, |found| found + 1);
    let to = words[at..].iter().position(|c| *c == '\n').map_or(words.len(), |found| at + found);
    (from, to)
}

/// The words of a text object, as characters.
fn words_of(slide: &Slide, id: Uuid) -> Option<Vec<char>> {
    slide.objects.iter().find(|object| object.id == id)?.as_text().map(|words| words.chars().collect())
}

/// Puts `with` in place of what is selected (or being composed), and the caret after it.
fn put(slide: &mut Slide, id: Uuid, caret: &mut Caret, with: &str) {
    let (from, to) = caret.composing.take().unwrap_or_else(|| caret.range());
    replace(slide, id, caret, (from, to), with);
}

/// Puts `with` in place of the characters `from` to `to`, and the caret after it.
fn replace(slide: &mut Slide, id: Uuid, caret: &mut Caret, (from, to): (usize, usize), with: &str) {
    if let Some(object) = slide.objects.iter_mut().find(|object| object.id == id) {
        object.replace_text(from, to, with);
    }
    *caret = Caret { moved: caret.moved, ..Caret::at(from + with.chars().count()) };
}

/// Decodes paste events for a field editing lyrics.
pub(crate) fn decode_pastes(events: &mut [Event]) {
    for event in events {
        if let Event::Paste(text) = event
            && let std::borrow::Cow::Owned(decoded) = sp_model::decode_html_references(text)
        {
            *text = decoded;
        }
    }
}

/// Carries the keys, the text typed, an input method's composing and the clipboard's events of
/// one drawing of the window out on the words of the text object `id`, in the order they came.
/// Up, Down, Home and End go by the lines as the renderer lays them out, and the layout is made
/// again after each change. Undo and Redo are the editor's own, and are left to it.
pub fn type_events(slide: &mut Slide, theme: &Theme, id: Uuid, caret: &mut Caret, events: &[Event]) -> Typed {
    let mut typed = Typed::default();
    let mut laid: Option<TextPlace> = None;
    for event in events {
        let Some(words) = words_of(slide, id) else { break };
        caret.keep_within(words.len());
        let was = caret.clone();
        match event {
            Event::Text(text) if !text.is_empty() && text != "\n" && text != "\r" => {
                put(slide, id, caret, text);
            }
            Event::Paste(text) if !text.is_empty() => {
                put(slide, id, caret, &text.replace("\r\n", "\n").replace('\r', "\n"));
            }
            Event::Copy | Event::Cut if !caret.is_empty() => {
                let (from, to) = caret.range();
                typed.copy = Some(words[from..to].iter().collect());
                if matches!(event, Event::Cut) {
                    put(slide, id, caret, "");
                }
            }
            Event::Ime(composed) => compose(slide, id, caret, composed),
            Event::Key { key, pressed: true, modifiers, .. } => {
                if laid.is_none() {
                    laid = place(slide, theme, id);
                }
                let Some(place) = laid.as_ref() else { break };
                press(slide, id, caret, (&words, place), *key, *modifiers);
            }
            _ => {}
        }
        // The words changed: they are laid out again before the next key goes by their lines.
        if words_of(slide, id).as_ref() != Some(&words) {
            typed.changed = true;
            laid = None;
        }
        typed.moved |= typed.changed || *caret != was;
    }
    typed
}

/// What an input method says while words are composed: the words so far take the place of the
/// ones before them, and the words it settles on take the place of those.
fn compose(slide: &mut Slide, id: Uuid, caret: &mut Caret, said: &egui::ImeEvent) {
    match said {
        // Some systems say an empty word when nothing is being composed (as the window takes
        // the keyboard): that must not take away the words selected.
        egui::ImeEvent::Preedit { text, .. } | egui::ImeEvent::Commit(text)
            if (text.is_empty() && caret.composing.is_none()) || text == "\n" || text == "\r" => {}
        egui::ImeEvent::Preedit { text, .. } => {
            let (from, _) = caret.composing.unwrap_or_else(|| caret.range());
            put(slide, id, caret, text);
            caret.composing = (!text.is_empty()).then_some((from, from + text.chars().count()));
        }
        egui::ImeEvent::Commit(text) => put(slide, id, caret, text),
        egui::ImeEvent::DeleteSurrounding { before_chars, after_chars } => {
            let (from, to) = caret.range();
            let length = words_of(slide, id).map_or(0, |words| words.len());
            // After the caret first, so the places before it stay as they are counted.
            replace(slide, id, caret, (to, (to + after_chars).min(length)), "");
            replace(slide, id, caret, (from.saturating_sub(*before_chars), from), "");
        }
        _ => {}
    }
}

/// One key pressed among the words: the arrows, Home and End move the caret (with Shift, the
/// selection's end), Backspace and Delete take words away, Enter starts a new line (with Shift, one of the
/// same paragraph), and Select All takes them all.
fn press(
    slide: &mut Slide,
    id: Uuid,
    caret: &mut Caret,
    (words, place): (&[char], &TextPlace),
    key: Key,
    modifiers: Modifiers,
) {
    let length = words.len();
    let extend = modifiers.shift;
    // Option on a Mac, Control elsewhere: by words.
    let by_word = modifiers.alt || modifiers.ctrl;
    let (focus, upstream) = (caret.focus, caret.upstream);
    match key {
        Key::A if modifiers.command => *caret = Caret { moved: caret.moved, ..Caret::select(0, length) },
        Key::Enter if !modifiers.command && !modifiers.ctrl => {
            put(slide, id, caret, "\n");
            // With Shift the paragraph goes on, where lines are told apart.
            if modifiers.shift
                && let Some(object) = slide.objects.iter_mut().find(|object| object.id == id)
            {
                object.go_on_from_above(caret.focus);
            }
        }
        Key::ArrowLeft | Key::ArrowRight => {
            let forward = key == Key::ArrowRight;
            let (to, end) = if !extend && !caret.is_empty() && !by_word && !modifiers.mac_cmd {
                // With words selected, the arrow goes to the end of them on its side.
                (if forward { caret.range().1 } else { caret.range().0 }, false)
            } else if by_word {
                (if forward { word_after(words, focus) } else { word_before(words, focus) }, false)
            } else if modifiers.mac_cmd {
                place.line_edge(focus, upstream, forward)
            } else {
                (place.step(focus, forward), false)
            };
            caret.go(to, end, extend);
            caret.column = None;
        }
        Key::ArrowUp | Key::ArrowDown => {
            let down = key == Key::ArrowDown;
            if modifiers.command {
                caret.go(if down { length } else { 0 }, false, extend);
                caret.column = None;
            } else {
                let (to, end, column) = place.up_or_down(focus, upstream, caret.column, down);
                caret.go(to, end, extend);
                caret.column = Some(column);
            }
        }
        Key::Home | Key::End => {
            let end = key == Key::End;
            let (to, upstream) = if modifiers.ctrl {
                (if end { length } else { 0 }, false)
            } else {
                place.line_edge(focus, upstream, end)
            };
            caret.go(to, upstream, extend);
            caret.column = None;
        }
        Key::Backspace | Key::Delete => {
            let forward = key == Key::Delete;
            let range = if caret.composing.is_some() || !caret.is_empty() {
                caret.composing.take().unwrap_or_else(|| caret.range())
            } else if modifiers.mac_cmd {
                // Command on a Mac: to the end of the line on that side.
                let (edge, _) = place.line_edge(focus, upstream, forward);
                (edge.min(focus), edge.max(focus))
            } else if by_word {
                if forward { (focus, word_after(words, focus)) } else { (word_before(words, focus), focus) }
            } else if forward {
                (focus, place.step(focus, true))
            } else {
                (place.step(focus, false), focus)
            };
            if range.0 < range.1 {
                replace(slide, id, caret, range, "");
            }
        }
        _ => {}
    }
}

/// Where the Edit view's picture of the slide is in the window: its corner, and how many points
/// one slide unit is.
#[derive(Clone, Copy, Debug)]
pub struct OnCanvas {
    pub corner: Pos2,
    pub scale: f32,
}

impl OnCanvas {
    fn to_screen(self, (x, y): (f32, f32)) -> Pos2 {
        self.corner + vec2(x, y) * self.scale
    }

    fn to_slide(self, at: Pos2) -> (f32, f32) {
        ((at.x - self.corner.x) / self.scale, (at.y - self.corner.y) / self.scale)
    }
}

/// The words picked, behind a caret that has the keyboard and (fainter) behind one that lost it
/// to a control in the inspector, where they are still the words being styled.
pub const PICKED: Color32 = Color32::from_rgba_premultiplied(34, 60, 110, 110);
const PICKED_WAITING: Color32 = Color32::from_rgba_premultiplied(22, 38, 70, 70);
/// The caret: a white line with a thin dark edge, so it reads on a light slide as on a dark one
/// (as a picked box's line does).
pub const CARET: Color32 = Color32::WHITE;
const CARET_EDGE: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 200);
/// How long the caret shows, and how long it hides, as it blinks.
const BLINK: f64 = 0.5;

/// Draws the caret, the selection and the frame of the box being typed in over the slide's
/// picture, and carries the pointer and the keys out on its words. `started` says typing has
/// only just begun (at `pressed`, the place of the double click, when a pointer began it), and
/// `refocus` that the field takes the keyboard back. Returns the field, for its hint, or `None`
/// when the box can't be typed in (it went away, or isn't drawn), which ends the typing.
pub fn show(
    ui: &mut egui::Ui,
    draft: &mut EditDraft,
    theme: &Theme,
    canvas: OnCanvas,
    (started, refocus, pressed): (bool, bool, Option<Pos2>),
    lyrics: bool,
) -> Option<egui::Response> {
    let id = draft.typing?;
    let Some(mut laid) = place(&draft.slide, theme, id) else {
        draft.typing = None;
        return None;
    };
    let field = field_id();
    let at_pointer = |laid: &TextPlace, at: Pos2| laid.to_box(canvas.to_slide(at));
    let mut caret = std::mem::take(&mut draft.typing_caret);
    let now = ui.input(|input| input.time);
    if started {
        // The words and their looks as they were, for Escape; the caret where the box was
        // pressed, or at the end of its words.
        let object = draft.slide.objects.iter().find(|object| object.id == id);
        draft.typing_backup = object.map(crate::editor::kept_words);
        caret = match pressed {
            Some(at) => {
                let (x, y) = at_pointer(&laid, at);
                let (at, upstream) = laid.hit(x, y);
                Caret { upstream, ..Caret::at(at) }
            }
            None => Caret::at(laid.length()),
        };
        caret.moved = now;
    } else if let Some((from, to)) = draft.typing_range.filter(|range| *range != caret.range()) {
        // The selection was set from outside (words picked for a control in the inspector).
        caret = Caret { moved: now, ..Caret::select(from, to) };
    }
    caret.keep_within(laid.length());

    // The field: the box as it lies on the slide, in front of the canvas, so a press in it is
    // the words' and never moves the box.
    let frame = laid.frame();
    let corners = [(0.0, 0.0), (frame.w, 0.0), (frame.w, frame.h), (0.0, frame.h)]
        .map(|(x, y)| canvas.to_screen(laid.on_slide((frame.x + x, frame.y + y))));
    let response = ui
        .interact(Rect::from_points(&corners), field, egui::Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::Text);
    // Tab and the arrows are the words', not a walk through the window's controls; Escape lets
    // go of the keyboard, and the editor then puts the words back.
    let keys = egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(field, keys));
    // The toolkit counts a control with the keyboard as a text field when it keeps a text
    // field's state: this one's own caret is `Caret`, and the state kept is only that mark.
    if egui::text_edit::TextEditState::load(ui.ctx(), field).is_none() {
        egui::text_edit::TextEditState::default().store(ui.ctx(), field);
    }
    let press = response.hovered() && ui.input(|input| input.pointer.primary_pressed());
    if started || refocus || press {
        response.request_focus();
    }
    // The field is the one with the keyboard even while the toolkit says its window isn't in
    // front: on a Mac it can say so while the window is (winit #4371), so the keys that reach
    // the window are the words', as in the toolkit's own text fields, and the caret shows.
    let holds = ui.memory(|memory| memory.has_focus(field));
    // Words being composed are left as they are once the box lets go of the keyboard: what an
    // input method composes after it has the keyboard back goes in at the caret, never in their
    // place.
    if !holds {
        caret.composing = None;
    }

    // The pointer: a press places the caret (with Shift, the selection's end), a drag selects,
    // a double click takes a word and a triple click a written line.
    let pointer = ui.input(|input| input.pointer.interact_pos());
    let extend = ui.input(|input| input.modifiers.shift);
    if let Some(at) = pointer.filter(|_| !started) {
        let (x, y) = at_pointer(&laid, at);
        let before = caret.clone();
        if response.triple_clicked() {
            let words = words_of(&draft.slide, id).unwrap_or_default();
            let (from, to) = written_line(&words, laid.hit(x, y).0);
            caret = Caret::select(from, to);
        } else if response.double_clicked() {
            let (from, to) = laid.word_at(x, y);
            // Without the space after it.
            let words = words_of(&draft.slide, id).unwrap_or_default();
            let kept =
                words.get(from..to).map_or(0, |word| word.iter().rev().take_while(|c| c.is_whitespace()).count());
            caret = Caret::select(from, (to - kept).max(from));
        } else if press {
            let (to, upstream) = laid.hit(x, y);
            caret.go(to, upstream, extend);
            caret.column = None;
        } else if response.dragged() && ui.input(|input| input.pointer.primary_down()) {
            let (to, upstream) = laid.hit(x, y);
            caret.go(to, upstream, true);
            caret.column = None;
        }
        if caret != before {
            caret.moved = now;
        }
    }

    // The keys, while the field has the keyboard.
    if holds {
        let mut events = ui.input(|input| input.filtered_events(&keys));
        if lyrics {
            decode_pastes(&mut events);
        }
        let typed = type_events(&mut draft.slide, theme, id, &mut caret, &events);
        if let Some(words) = typed.copy {
            ui.ctx().copy_text(words);
        }
        if typed.moved {
            caret.moved = now;
        }
        if typed.changed {
            match place(&draft.slide, theme, id) {
                Some(again) => laid = again,
                None => {
                    draft.typing = None;
                    return None;
                }
            }
        }
    }
    caret.keep_within(laid.length());

    let painter = ui.painter();
    let on_screen = |point: (f32, f32)| canvas.to_screen(laid.on_slide(point));
    // A thin frame just outside the picked box's own line says the box is being typed in.
    let centre = canvas.to_screen(laid.on_slide((frame.x + frame.w / 2.0, frame.y + frame.h / 2.0)));
    let outside: Vec<Pos2> = corners.iter().map(|corner| *corner + (*corner - centre).normalized() * 3.5).collect();
    painter.add(egui::Shape::closed_line(outside, Stroke::new(1.0, crate::studio::ACCENT)));
    // The words selected, a line at a time.
    let (from, to) = caret.range();
    for rect in laid.selection(from, to) {
        let shape = [
            (rect.x, rect.y),
            (rect.x + rect.w, rect.y),
            (rect.x + rect.w, rect.y + rect.h),
            (rect.x, rect.y + rect.h),
        ]
        .map(on_screen);
        painter.add(egui::Shape::convex_polygon(
            shape.to_vec(),
            if holds { PICKED } else { PICKED_WAITING },
            Stroke::NONE,
        ));
    }
    // The words an input method is composing: a line under them until it settles on them.
    if let Some((from, to)) = caret.composing {
        for rect in laid.selection(from, to) {
            let under = rect.y + rect.h;
            painter.line_segment(
                [on_screen((rect.x, under)), on_screen((rect.x + rect.w, under))],
                Stroke::new(1.5, CARET),
            );
        }
    }
    if holds {
        let line = laid.caret(caret.focus, caret.upstream);
        let (top, bottom) = (on_screen((line.x, line.top)), on_screen((line.x, line.bottom)));
        // Shown steadily just after it moved, then blinking: on for half a second, off for
        // half. The window is drawn again only when it next changes; one that isn't in front
        // shows the caret steadily and is not drawn again for it.
        let since = (now - caret.moved).max(0.0);
        let in_front = ui.input(|input| input.focused);
        if !in_front || since % (2.0 * BLINK) < BLINK {
            painter.line_segment([top, bottom], Stroke::new(3.5, CARET_EDGE));
            painter.line_segment([top, bottom], Stroke::new(1.5, CARET));
        }
        if in_front {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(BLINK - since % BLINK));
        }
        // Where an input method's own window goes: by the caret.
        let to_global = ui.ctx().layer_transform_to_global(ui.layer_id()).unwrap_or_default();
        let beside = Rect::from_two_pos(top, bottom).expand2(vec2(0.5, 0.0));
        ui.output_mut(|output| {
            output.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Normal,
                rect: to_global * response.rect,
                cursor_rect: to_global * beside,
                should_interrupt_composition: false,
            });
        });
    }
    draft.typing_range = Some(caret.range());
    draft.typing_caret = caret;
    Some(response)
}

#[cfg(test)]
mod tests {
    use sp_model::{Object, ObjectKind, Role, SlideRect, SpanStyle, TextSpan};

    use super::*;

    fn bold() -> SpanStyle {
        SpanStyle { weight: Some(700), ..SpanStyle::default() }
    }

    fn italic() -> SpanStyle {
        SpanStyle { italic: Some(true), ..SpanStyle::default() }
    }

    /// A slide with one box of words, some of them styled, and the box's id.
    fn boxed(words: &str, styled: Vec<TextSpan>) -> (Slide, Uuid) {
        let mut object = Object::text(Role::primary(), words);
        if let ObjectKind::Text { spans, .. } = &mut object.kind {
            *spans = styled;
        }
        let id = object.id;
        (Slide::new(vec![object]), id)
    }

    /// A box narrow enough that a paragraph wraps in it.
    fn narrow(words: &str) -> (Slide, Uuid) {
        let (mut slide, id) = boxed(words, Vec::new());
        slide.objects[0].frame = Some(SlideRect { x: 200.0, y: 100.0, w: 900.0, h: 880.0 });
        (slide, id)
    }

    fn words(slide: &Slide) -> &str {
        slide.objects[0].as_text().unwrap_or_default()
    }

    fn spans(slide: &Slide) -> Vec<(usize, usize, SpanStyle)> {
        slide.objects[0].spans().iter().map(|span| (span.start, span.end, span.style.clone())).collect()
    }

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers }
    }

    fn plain(pressed: Key) -> Event {
        key(pressed, Modifiers::NONE)
    }

    fn text(typed: &str) -> Event {
        Event::Text(typed.to_owned())
    }

    fn typed(slide: &mut Slide, id: Uuid, caret: &mut Caret, events: &[Event]) -> Typed {
        type_events(slide, &Theme::builtin(), id, caret, events)
    }

    const PARAGRAPH: &str = "Morning light is rising over every hill and every valley of the land \
        and all the rivers run to meet the sea while we stand and sing together of the day that \
        is to come and of the night that is behind us now and ever more";

    #[test]
    fn typing_inside_styled_words_goes_on_in_their_look() {
        // "one two three" with "two" bold.
        let styled = || boxed("one two three", vec![TextSpan::new(4, 7, bold())]);
        // In the middle of the bold word: the letter is bold too.
        let (mut slide, id) = styled();
        let mut caret = Caret::at(6);
        let did = typed(&mut slide, id, &mut caret, &[text("X")]);
        assert_eq!((words(&slide), spans(&slide)), ("one twXo three", vec![(4, 8, bold())]));
        assert_eq!((caret.range(), did.changed, did.moved), ((7, 7), true, true));
        // At its end: the word goes on, bold. At its start: the letter is as the words before.
        let (mut slide, id) = styled();
        typed(&mut slide, id, &mut Caret::at(7), &[text("s")]);
        assert_eq!((words(&slide), spans(&slide)), ("one twos three", vec![(4, 8, bold())]));
        let (mut slide, id) = styled();
        typed(&mut slide, id, &mut Caret::at(4), &[text("a ")]);
        assert_eq!((words(&slide), spans(&slide)), ("one a two three", vec![(6, 9, bold())]));
        // A new line in the middle of it: both halves stay bold.
        let (mut slide, id) = styled();
        typed(&mut slide, id, &mut Caret::at(5), &[plain(Key::Enter)]);
        assert_eq!(words(&slide), "one t\nwo three");
        assert_eq!(spans(&slide), vec![(4, 8, bold())]);
    }

    /// Enter starts a paragraph that looks as the one it is typed in; Shift and Enter a line that
    /// goes on with it. In a box whose lines have no looks of their own the two are the same.
    #[test]
    fn enter_starts_a_paragraph_and_shift_enter_goes_on_with_it() {
        use sp_model::{ListStyle, ParagraphStyle};
        let dot = ParagraphStyle { list: Some(ListStyle::Bullets), ..ParagraphStyle::default() };
        let on = ParagraphStyle { continued: true, ..dot.clone() };
        let plain_line = ParagraphStyle::default();
        let after = |at, events: &[Event], own: &[ParagraphStyle]| {
            let (mut slide, id) = boxed("one two\nthree", Vec::new());
            if let ObjectKind::Text { paragraphs, .. } = &mut slide.objects[0].kind {
                *paragraphs = own.to_vec();
            }
            typed(&mut slide, id, &mut Caret::at(at), events);
            (words(&slide).to_owned(), slide.objects[0].paragraphs().to_vec())
        };
        let shift = key(Key::Enter, Modifiers::SHIFT);
        let own = [dot.clone(), plain_line.clone()];
        let looks = |own: &[&ParagraphStyle]| own.iter().map(|own| (*own).clone()).collect::<Vec<_>>();
        let (words, own_after) = after(7, &[plain(Key::Enter), text("more")], &own);
        assert_eq!((words.as_str(), own_after), ("one two\nmore\nthree", looks(&[&dot, &dot, &plain_line])));
        let (words, own_after) = after(7, &[shift.clone(), text("more")], &own);
        assert_eq!((words.as_str(), own_after), ("one two\nmore\nthree", looks(&[&dot, &on, &plain_line])));
        let (words, own_after) = after(4, std::slice::from_ref(&shift), &own);
        assert_eq!((words.as_str(), own_after), ("one \ntwo\nthree", looks(&[&dot, &on, &plain_line])));
        // A paragraph after a line that goes on is a paragraph again.
        let (_, own_after) = after(7, &[shift.clone(), text("more"), plain(Key::Enter)], &own);
        assert_eq!(own_after, looks(&[&dot, &on, &dot, &plain_line]));
        // Taken away again, all is as it was.
        let (words, own_after) = after(7, &[shift.clone(), plain(Key::Backspace)], &own);
        assert_eq!((words.as_str(), own_after), ("one two\nthree", own.to_vec()));
        assert_eq!(after(7, &[shift], &[]), after(7, &[plain(Key::Enter)], &[]));
    }

    #[test]
    fn words_taken_away_across_two_looks_leave_each_side_its_own() {
        // "one two three": "one" bold, "three" slanted; "e two th" is selected and deleted.
        let styled = || boxed("one two three", vec![TextSpan::new(0, 3, bold()), TextSpan::new(8, 13, italic())]);
        for delete in [Key::Backspace, Key::Delete] {
            let (mut slide, id) = styled();
            let mut caret = Caret::select(2, 10);
            typed(&mut slide, id, &mut caret, &[plain(delete)]);
            assert_eq!(words(&slide), "onree", "{delete:?}");
            assert_eq!(spans(&slide), vec![(0, 2, bold()), (2, 5, italic())], "{delete:?}");
            assert_eq!(caret.range(), (2, 2), "{delete:?}");
        }
        // Typed over instead: the new words take the look of the first they replace.
        let (mut slide, id) = styled();
        let mut caret = Caret::select(10, 2);
        typed(&mut slide, id, &mut caret, &[text("X")]);
        assert_eq!(words(&slide), "onXree");
        assert_eq!(spans(&slide), vec![(0, 3, bold()), (3, 6, italic())]);
        assert_eq!(caret.range(), (3, 3));
    }

    #[test]
    fn backspace_and_delete_take_a_letter_a_word_or_nothing_at_the_ends() {
        let (mut slide, id) = boxed("one two three", Vec::new());
        let mut caret = Caret::at(0);
        assert!(!typed(&mut slide, id, &mut caret, &[plain(Key::Backspace)]).changed);
        caret = Caret::at(13);
        assert!(!typed(&mut slide, id, &mut caret, &[plain(Key::Delete)]).changed);
        typed(&mut slide, id, &mut caret, &[plain(Key::Backspace)]);
        assert_eq!((words(&slide), caret.range()), ("one two thre", (12, 12)));
        caret = Caret::at(4);
        typed(&mut slide, id, &mut caret, &[plain(Key::Delete)]);
        assert_eq!((words(&slide), caret.range()), ("one wo thre", (4, 4)));
        // By words, with Option (or Control).
        typed(&mut slide, id, &mut caret, &[key(Key::Backspace, Modifiers::ALT)]);
        assert_eq!((words(&slide), caret.range()), ("wo thre", (0, 0)));
        typed(&mut slide, id, &mut caret, &[key(Key::Delete, Modifiers::CTRL)]);
        assert_eq!(words(&slide), " thre");
    }

    #[test]
    fn the_arrows_move_the_caret_and_with_shift_select() {
        let (mut slide, id) = boxed("one two three", Vec::new());
        let mut caret = Caret::at(5);
        typed(&mut slide, id, &mut caret, &[plain(Key::ArrowRight)]);
        assert_eq!(caret.range(), (6, 6));
        typed(&mut slide, id, &mut caret, &[plain(Key::ArrowLeft), plain(Key::ArrowLeft)]);
        assert_eq!(caret.range(), (4, 4));
        // Shift: the selection grows from where the caret was; an arrow alone then goes to
        // the end of it on its side.
        let shift = Modifiers::SHIFT;
        typed(&mut slide, id, &mut caret, &[key(Key::ArrowRight, shift), key(Key::ArrowRight, shift)]);
        assert_eq!((caret.anchor, caret.focus), (4, 6));
        typed(&mut slide, id, &mut caret, &[plain(Key::ArrowLeft)]);
        assert_eq!((caret.anchor, caret.focus), (4, 4));
        typed(&mut slide, id, &mut caret, &[key(Key::ArrowLeft, shift)]);
        assert_eq!((caret.anchor, caret.focus), (4, 3));
        typed(&mut slide, id, &mut caret, &[plain(Key::ArrowRight)]);
        assert_eq!((caret.anchor, caret.focus), (4, 4));
        // By words, and to the very ends.
        typed(&mut slide, id, &mut caret, &[key(Key::ArrowRight, Modifiers::ALT)]);
        assert_eq!(caret.focus, 7);
        typed(&mut slide, id, &mut caret, &[key(Key::ArrowLeft, Modifiers::CTRL)]);
        assert_eq!(caret.focus, 4);
        typed(&mut slide, id, &mut caret, &[key(Key::ArrowDown, Modifiers::COMMAND)]);
        assert_eq!(caret.range(), (13, 13));
        typed(&mut slide, id, &mut caret, &[key(Key::ArrowUp, Modifiers::COMMAND | Modifiers::SHIFT)]);
        assert_eq!((caret.anchor, caret.focus), (13, 0));
        // At the ends an arrow stays where it is, and changes no words.
        let mut caret = Caret::at(0);
        let did = typed(&mut slide, id, &mut caret, &[plain(Key::ArrowLeft), plain(Key::ArrowUp)]);
        assert_eq!((did.changed, caret.range(), words(&slide)), (false, (0, 0), "one two three"));
        assert!(!typed(&mut slide, id, &mut Caret::at(0), &[plain(Key::ArrowLeft)]).moved);
    }

    #[test]
    fn up_down_home_and_end_go_by_the_lines_the_renderer_made() {
        let (mut slide, id) = narrow(PARAGRAPH);
        let theme = Theme::builtin();
        let lines = place(&slide, &theme, id).expect("placed").lines();
        assert!(lines.len() >= 4, "the paragraph wraps: {lines:?}");
        // Which drawn line the caret is on, by where it is drawn.
        let on = |slide: &Slide, caret: &Caret| {
            let laid = place(slide, &theme, id).expect("placed");
            let line = laid.caret(caret.focus, caret.upstream);
            let middle = (line.top + line.bottom) / 2.0;
            laid.lines().iter().position(|row| row.top <= middle && middle < row.bottom).expect("on a line")
        };
        let before = slide.clone();
        let start = (lines[1].from + lines[1].to) / 2;
        let mut caret = Caret::at(start);
        typed(&mut slide, id, &mut caret, &[plain(Key::ArrowUp)]);
        assert_eq!(on(&slide, &caret), 0);
        assert!((lines[0].from..=lines[0].to).contains(&caret.focus));
        typed(&mut slide, id, &mut caret, &[plain(Key::ArrowDown), plain(Key::ArrowDown)]);
        assert_eq!(on(&slide, &caret), 2);
        // Up again: back where it began, the place across kept all the way.
        typed(&mut slide, id, &mut caret, &[plain(Key::ArrowUp)]);
        assert_eq!((on(&slide, &caret), caret.focus), (1, start));
        // End and Home: the ends of that line, not of the paragraph; with Shift they select.
        typed(&mut slide, id, &mut caret, &[plain(Key::End)]);
        assert_eq!((on(&slide, &caret), caret.focus), (1, lines[1].to));
        typed(&mut slide, id, &mut caret, &[key(Key::Home, Modifiers::SHIFT)]);
        assert_eq!((on(&slide, &caret), caret.range()), (1, (lines[1].from, lines[1].to)));
        // Up from the first line is the start of the words; down from the last, their end.
        let mut caret = Caret::at(lines[0].from + 2);
        typed(&mut slide, id, &mut caret, &[plain(Key::ArrowUp)]);
        assert_eq!(caret.focus, 0);
        let mut caret = Caret::at(lines[lines.len() - 1].from + 2);
        typed(&mut slide, id, &mut caret, &[plain(Key::ArrowDown)]);
        assert_eq!(caret.focus, PARAGRAPH.chars().count());
        assert_eq!(slide, before, "moving the caret changes no words");
        // A line typed at the end is a line more, and the caret is on it.
        let mut caret = Caret::at(PARAGRAPH.chars().count());
        typed(&mut slide, id, &mut caret, &[plain(Key::Enter), text("Amen")]);
        assert_eq!(on(&slide, &caret), place(&slide, &theme, id).expect("placed").lines().len() - 1);
        assert!(words(&slide).ends_with("more\nAmen"));
    }

    #[test]
    fn words_typed_wrap_as_the_same_words_wrap_when_they_are_only_shown() {
        let theme = Theme::builtin();
        let (mut slide, id) = narrow("");
        let mut caret = Caret::at(0);
        // Typed a few letters at a time, with slips taken back, as a person types.
        for (n, word) in PARAGRAPH.split(' ').enumerate() {
            let mut events = Vec::new();
            if n > 0 {
                events.push(text(" "));
            }
            events.extend([text(word), text("x"), plain(Key::Backspace)]);
            typed(&mut slide, id, &mut caret, &events);
        }
        assert_eq!(words(&slide), PARAGRAPH);
        let rows = |slide: &Slide| -> Vec<(usize, usize)> {
            place(slide, &theme, id).expect("placed").lines().iter().map(|row| (row.from, row.to)).collect()
        };
        let (mut shown, _) = narrow(PARAGRAPH);
        shown.objects[0].id = id;
        assert!(rows(&slide).len() >= 4);
        assert_eq!(rows(&slide), rows(&shown), "the same line breaks for the same words in the same box");
        // And the fresh layout of each (other fonts kept, nothing remembered) agrees too.
        let fresh = sp_render::text_place(&mut sp_render::Fonts::bundled_only(), &shown, &theme, id).expect("placed");
        assert_eq!(rows(&slide), fresh.lines().iter().map(|row| (row.from, row.to)).collect::<Vec<_>>());
        assert!((fresh.size() - place(&slide, &theme, id).expect("placed").size()).abs() < 0.001);
    }

    #[test]
    fn select_all_copy_cut_and_paste_work_on_the_words() {
        let (mut slide, id) = boxed("one two three", Vec::new());
        let mut caret = Caret::at(5);
        // Nothing selected: nothing to copy or cut.
        assert_eq!(typed(&mut slide, id, &mut caret, &[Event::Copy, Event::Cut]), Typed::default());
        let did = typed(&mut slide, id, &mut caret, &[key(Key::A, Modifiers::COMMAND), Event::Copy]);
        assert_eq!((caret.range(), did.copy.as_deref(), did.changed), ((0, 13), Some("one two three"), false));
        let mut caret = Caret::select(4, 8);
        let did = typed(&mut slide, id, &mut caret, &[Event::Cut]);
        assert_eq!((words(&slide), did.copy.as_deref(), caret.range()), ("one three", Some("two "), (4, 4)));
        // Pasted words go in as plain words, a Windows line break as one line break.
        typed(&mut slide, id, &mut caret, &[Event::Paste("two\r\nand ".to_owned())]);
        assert_eq!((words(&slide), caret.range()), ("one two\nand three", (12, 12)));
        // Pasted over a selection, they take its place.
        let mut caret = Caret::select(0, 3);
        typed(&mut slide, id, &mut caret, &[Event::Paste("1".to_owned())]);
        assert_eq!(words(&slide), "1 two\nand three");
    }

    #[test]
    fn composed_input_takes_the_place_of_what_was_composed_before_it() {
        let ime = |said: egui::ImeEvent| Event::Ime(said);
        let preedit = |text: &str| ime(egui::ImeEvent::Preedit { text: text.to_owned(), active_range_chars: None });
        let (mut slide, id) = boxed("ab", Vec::new());
        let mut caret = Caret::at(1);
        // Said with nothing being composed, an empty word changes nothing.
        let did = typed(&mut slide, id, &mut caret, &[preedit(""), ime(egui::ImeEvent::Commit(String::new()))]);
        assert_eq!((did.changed, words(&slide)), (false, "ab"));
        typed(&mut slide, id, &mut caret, &[preedit("\u{306b}")]);
        assert_eq!((words(&slide), caret.composing, caret.range()), ("a\u{306b}b", Some((1, 2)), (2, 2)));
        typed(&mut slide, id, &mut caret, &[preedit("\u{306b}\u{307b}")]);
        assert_eq!((words(&slide), caret.composing), ("a\u{306b}\u{307b}b", Some((1, 3))));
        typed(&mut slide, id, &mut caret, &[ime(egui::ImeEvent::Commit("\u{65e5}\u{672c}".to_owned()))]);
        assert_eq!((words(&slide), caret.composing, caret.range()), ("a\u{65e5}\u{672c}b", None, (3, 3)));
        // Composing given up: the words composed so far go.
        typed(&mut slide, id, &mut caret, &[preedit("x"), preedit("")]);
        assert_eq!((words(&slide), caret.composing, caret.range()), ("a\u{65e5}\u{672c}b", None, (3, 3)));
        // A dead key's accent composed over a selection replaces it.
        let mut caret = Caret::select(0, 1);
        typed(&mut slide, id, &mut caret, &[preedit("\u{b4}"), ime(egui::ImeEvent::Commit("\u{e1}".to_owned()))]);
        assert_eq!(words(&slide), "\u{e1}\u{65e5}\u{672c}b");
    }

    #[test]
    fn a_caret_past_the_words_is_brought_back_and_a_box_that_is_gone_takes_no_keys() {
        let (mut slide, id) = boxed("one", Vec::new());
        let mut caret = Caret::select(40, 90);
        typed(&mut slide, id, &mut caret, &[text("!")]);
        assert_eq!((words(&slide), caret.range()), ("one!", (4, 4)));
        let did = typed(&mut slide, Uuid::new_v4(), &mut caret, &[text("?"), plain(Key::Backspace)]);
        assert_eq!((did, words(&slide)), (Typed::default(), "one!"));
    }

    #[test]
    fn words_and_written_lines_are_found_in_the_words() {
        let words: Vec<char> = "one, two\nthree  four".chars().collect();
        assert_eq!((word_before(&words, 8), word_before(&words, 5), word_before(&words, 0)), (5, 0, 0));
        assert_eq!((word_after(&words, 0), word_after(&words, 3), word_after(&words, 20)), (3, 8, 20));
        assert_eq!(
            (written_line(&words, 2), written_line(&words, 8), written_line(&words, 9)),
            ((0, 8), (0, 8), (9, 20))
        );
    }
}
