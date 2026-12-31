//! The tool tabs under Clear All in the right column: Timers, Messages, Props, Macros, Stage,
//! Audio and VoxLive.
//!
//! The tabs use small-capital headings and lists of cards. A card whose thing is on screen
//! is marked in orange and a running timer lights a green lamp. The keys keep their grey and
//! their width whatever they say, so nothing moves. What a card can do beyond its buttons is in
//! its ⋯ menu, which a right-click on the card opens too. A timer, message or prop card takes
//! a click to open its settings (a second click folds them away). The card's keys
//! lie over it, so a click on one of them is that key's alone. A key that changes what the
//! screens show (a message's or a prop's Show, a macro's Run, a stage layout) is pressed by the
//! pointer alone, or by its number: never by Return or Space while it has the keyboard, since
//! during a service those go on to the next slide ([`crate::studio::clicked_by_pointer`]).

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Instant;

use egui::{Align2, Color32, FontId, Rect, Sense, pos2, vec2};

use crate::file_window::{self, Place};
use crate::home::HomeState;
use crate::i18n::{t, tf, tk, tn, ts};
use crate::icons::Icon;
use crate::key_table::KeyAction;
use crate::kit;
use crate::messages::{Look, Message};
use crate::quick_help::Hint;
use crate::screens::Kind;
use crate::studio::{
    TEXT, TEXT_DIM, TEXT_FAINT, Thumb, clicked_by_pointer, fixed, fixed_semibold, own_picture, paint_spaced,
    quiet_icon, semibold, signature, spaced,
};
use crate::timers::{self, Timer};

/// A tab key: how tall it is, how far apart two stand in a row, how far apart the rows are,
/// and the size of its name.
const TAB_KEY: f32 = 30.0;
const TAB_KEYS_APART: f32 = 5.0;
const TAB_ROWS_APART: f32 = 8.0;
const TAB_NAME: f32 = 10.0;

/// The tab keys' names: Timers, Messages, Props, Macros, Stage, Audio and Translation (VoxLive's
/// tab, named for what it does; Settings › Integrations still says VoxLive).
fn tab_names() -> [&'static str; 7] {
    [
        t("right.tab.timers", "Timers"),
        t("right.tab.messages", "Messages"),
        t("right.tab.props", "Props"),
        t("right.tab.macros", "Macros"),
        t("right.tab.stage", "Stage"),
        t("right.tab.audio", "Audio"),
        t("dash.tab.translation", "Translation"),
    ]
}

/// A tab key's name as it is set: capitals in the fixed-width face.
fn tab_name(ui: &egui::Ui, name: &str, ink: Color32) -> Arc<egui::Galley> {
    let size = crate::small_window::key_text(ui.ctx(), TAB_NAME);
    spaced(ui, &name.to_uppercase(), fixed_semibold(size), ink, 0.3)
}

/// How many tab keys stand in each row while every name fits its key.
const TAB_ROWS: [usize; 2] = [4, 3];

/// How wide each tab key's name makes it: a name keeps clear of the key's rim at its left and
/// of the lamp in its corner.
fn tab_key_needs(ui: &egui::Ui, names: &[&str]) -> Vec<f32> {
    names.iter().map(|name| tab_name(ui, name, TEXT).size().x + 6.0 + 14.0).collect()
}

/// How many tab keys are always there: all but Translation's.
const TABS_ALWAYS: usize = 6;

/// How many tab keys there are: Translation's too, once VoxLive is connected and has screens.
fn tab_count(show: &sp_engine::Show, state: &HomeState) -> usize {
    let voxlive =
        state.voxlive_slot.and_then(|slot| show.presentations().get(slot)).is_some_and(|item| item.slide_count() > 0);
    if voxlive { TABS_ALWAYS + 1 } else { TABS_ALWAYS }
}

/// The least width at which the six tab keys that are always there stand in no more rows than
/// they do in a block `full` wide, every name whole ([`tab_key_places`]): what the right
/// column's width may come down to without the keys taking height from the page under them.
///
/// Translation's key is never counted. It comes with VoxLive's first answer and with the first
/// screen made there, which may be in the middle of a service: it wraps under the others then,
/// and the column keeps its width, so no key over it moves.
///
/// The answer is kept, with the widths and `full` it is for, and only looked for again when one
/// of them changes (another language, another size).
pub(crate) fn tab_keys_least(ui: &egui::Ui, full: f32) -> f32 {
    let needs = tab_key_needs(ui, &tab_names()[..TABS_ALWAYS]);
    let id = egui::Id::unique("tab keys' least width");
    let kept: Option<(Vec<f32>, f32, f32)> = ui.data(|data| data.get_temp(id));
    if let Some((_, _, least)) = kept.filter(|(for_needs, for_full, _)| *for_needs == needs && *for_full == full) {
        return least;
    }
    let least = least_for_the_rows(&needs, full);
    ui.data_mut(|data| data.insert_temp(id, (needs, full, least)));
    least
}

/// The least width at which keys that need `needs` stand in no more rows than in `full`.
fn least_for_the_rows(needs: &[f32], full: f32) -> f32 {
    let rows = |width: f32| kit::wrap_keys(needs, &TAB_ROWS, width, TAB_KEYS_APART).len();
    let usual = rows(full);
    let mut least = full;
    while least > 1.0 && rows(least - 1.0) <= usual {
        least -= 1.0;
    }
    least
}

/// Where each tab key stands in a block `width` wide whose top left corner is `min`: four in
/// the first row and three in the second, each row filling the width, while every name fits
/// its key; when one doesn't, each key as wide as its name needs, wrapping as they fall
/// (`kit::wrap_keys`). The lower edge of the last row's keys is the block's foot.
fn tab_key_places(ui: &egui::Ui, min: egui::Pos2, width: f32, names: &[&str]) -> Vec<Rect> {
    let needs = tab_key_needs(ui, names);
    let mut places = Vec::with_capacity(names.len());
    for (row, widths) in kit::wrap_keys(&needs, &TAB_ROWS, width, TAB_KEYS_APART).into_iter().enumerate() {
        let mut x = min.x;
        for wide in widths {
            let top = min.y + (TAB_KEY + TAB_ROWS_APART) * row as f32;
            places.push(Rect::from_min_size(pos2(x, top), vec2(wide, TAB_KEY)));
            x += wide + TAB_KEYS_APART;
        }
    }
    places
}

/// Draws the tab keys and the page of the one that is chosen. `thumb` draws the small pictures
/// of props and stage layouts.
///
/// The keys are named in words, in two rows. The chosen one is a latching key: it stays down,
/// lighter. A lamp in each key's top right corner is orange while something from that tab is
/// on: a timer running, a message up (on the screens or the stage), a prop shown, audio
/// playing, captions on screen. What a key chooses changes with a cut.
///
/// The tabs are part of the page `ui` scrolls in (`studio::right_column`): the keys stop at the top
/// of `ui`'s clip when they reach it, and the open tab's page goes on under them.
pub fn live_tabs(ui: &mut egui::Ui, show: &sp_engine::Show, state: &mut HomeState, thumb: &mut Thumb) {
    let width = ui.available_width();
    let names = tab_names();
    let count = tab_count(show, state);
    let names = &names[..count];
    if state.live_tab >= count {
        state.live_tab = 0;
    }
    let captions = state.voxlive_slot.is_some_and(|slot| show.live().is_some_and(|at| at.presentation == slot));
    let lit = [
        state.timers.iter().any(Timer::running),
        state.message_live.is_some() || state.stage_message_live,
        !state.props_live.is_empty(),
        false,
        false,
        state.audio_playing.track.is_some(),
        captions,
    ];
    // The page of the tab chosen as this began: one whose key is clicked now is drawn from the next
    // frame on, where the right column has its list ready (`studio::settle_page`).
    let page = page_to_draw(ui, state.live_tab, count);
    // The keys' own place, and how far under it they stand once that is over the top.
    let own = ui.cursor().min;
    let down = (ui.clip_rect().min.y - own.y).max(0.0);
    let places = tab_key_places(ui, own + vec2(0.0, down), width, names);
    let foot = places.last().map_or(own.y, |last| last.max.y - down) + 3.0;
    let (block, _) = ui.allocate_exact_size(vec2(width, foot - own.y), Sense::hover());
    let block = block.translate(vec2(0.0, down));
    for (index, (name, place)) in names.iter().zip(&places).enumerate() {
        let chosen = state.live_tab == index;
        let id = egui::Id::unique(("live tab key", index));
        let (response, face) = kit::key(ui, *place, id, &kit::Key::tab(chosen));
        let ink = if chosen || response.hovered() { TEXT } else { TEXT_DIM };
        // The name stands in the middle of the room left of the lamp. A tab key carries no tag
        // of its shortcut, even with Show Keys on Buttons on: there is no room for one beside
        // the name and the lamp, and the keys stay four and three. Its hint says the shortcut.
        let words = tab_name(ui, name, ink);
        let middle = face.center().x - 4.0;
        let at = pos2(middle - words.size().x / 2.0, face.center().y - words.size().y / 2.0);
        ui.painter().galley(at, words, ink);
        let lamp = pos2(face.max.x - 6.0 - 3.0, face.min.y + 5.0 + 3.0);
        kit::lamp(ui, lamp, 6.0, id.with("lamp"), lit[index].then_some(kit::HOT), kit::Pace::Lamp);
        // Each tab's key opens it and numbers what is in it (see `keys`).
        let hint = crate::keys::tab_hint(&tf("right.tab.numbered", "{tab}, numbered", &[("tab", name)]), index);
        let response = response.hint(hint);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, chosen, *name));
        if response.clicked() {
            state.live_tab = index;
            ui.ctx().request_repaint();
        }
    }
    // While the tab's things are numbered, the keys are outlined in amber.
    if crate::keys::Numbers::showing(&state.numbers, crate::keys::NumbersOf::Tab) {
        let edge = egui::Stroke::new(1.5, crate::studio::CARE);
        ui.painter().rect_stroke(block.expand(3.0), 12.0, edge, egui::StrokeKind::Outside);
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    let clip = ui.clip_rect();
    ui.set_clip_rect(clip.with_min_y((ui.cursor().min.y + down).clamp(clip.min.y, clip.max.y.max(clip.min.y))));
    kit::page(ui, |ui| {
        // The same width whether the tab scrolls or not, so nothing moves when a list grows long
        // enough to scroll.
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = GAP;
        // Testing aid: SOFTPRESENTER_LIVE_TAB=kit draws one of each part of the kit in place of
        // the open tab, for a picture.
        if kit_sample_asked() {
            kit::sample_page(ui);
            return;
        }
        match page {
            0 => timers_tab(ui, state),
            1 => messages_tab(ui, state),
            2 => props_tab(ui, show, state, thumb),
            3 => macros_tab(ui, show, state),
            4 => stage_tab(ui, show, state, thumb),
            5 => audio_tab(ui, state),
            _ => voxlive_tab(ui, show, state),
        }
        ui.add_space(4.0);
        note_field_with_keyboard(ui);
    });
    ui.data_mut(|data| data.insert_temp(egui::Id::unique(PAGE_DRAWN), page));
}

/// Where the tabs keep the tab whose page was drawn last, and the field of that page that had
/// the keyboard as it was drawn, if one had (see [`page_to_draw`]).
const PAGE_DRAWN: &str = "live tab page drawn";
const PAGE_FIELD: &str = "live tab field with the keyboard";

/// The tab whose page to draw: the one chosen (`chosen`, of `count`), unless the choice changed
/// (by a tab key, the View menu, a key or `sp`) while a field of the page drawn last has the
/// keyboard. Then that page is drawn once more, the field giving up the keyboard as it is drawn,
/// so the field keeps what was typed in it as leaving it does (`kit::EditField`); the page chosen
/// follows on the next pass. A click elsewhere takes the keyboard by itself, the View menu
/// doesn't: either way it is taken here, and only from a field of the page.
fn page_to_draw(ui: &egui::Ui, chosen: usize, count: usize) -> usize {
    let before: Option<usize> = ui.data(|data| data.get_temp(egui::Id::unique(PAGE_DRAWN)));
    let field = ui
        .data(|data| data.get_temp::<egui::Id>(egui::Id::unique(PAGE_FIELD)))
        .filter(|field| ui.memory(|memory| memory.has_focus(*field)));
    match (before, field) {
        (Some(before), Some(field)) if before != chosen && before < count => {
            ui.memory_mut(|memory| memory.surrender_focus(field));
            ui.ctx().request_repaint();
            before
        }
        _ => chosen,
    }
}

/// The fields that take typing in the settings of the message, timer, prop or macro `id`: its name,
/// its words and its times.
pub(crate) fn fields_of(id: sp_model::Uuid) -> [egui::Id; 11] {
    let timer = egui::Id::unique(("timer settings", id));
    [
        egui::Id::unique(("message name", id)),
        egui::Id::unique(("message words", id)),
        egui::Id::unique(("message seconds", id)),
        egui::Id::unique(("prop name", id)),
        egui::Id::unique(("prop seconds", id)),
        egui::Id::unique(("macro name", id)),
        egui::Id::unique(("timer name", id)),
        timer.with("duration"),
        timer.with("time"),
        timer.with("start"),
        timer.with("end"),
    ]
}

/// Notes, at the foot of the page, the text field of the page that has the keyboard, if one has,
/// for [`page_to_draw`]: found by where it was drawn, across the page's width (nothing else in
/// the right column takes typing; a field in a fold still growing, or scrolled away, is the
/// page's too).
fn note_field_with_keyboard(ui: &egui::Ui) {
    let across = ui.min_rect().x_range();
    let field = ui.memory(|memory| memory.focused()).filter(|id| {
        egui::TextEdit::load_state(ui.ctx(), *id).is_some()
            && kit::drawn_at(ui.ctx(), *id).is_some_and(|field| across.contains(field.center().x))
    });
    let key = egui::Id::unique(PAGE_FIELD);
    ui.data_mut(|data| match field {
        Some(field) => {
            data.insert_temp(key, field);
        }
        None => {
            data.remove::<egui::Id>(key);
        }
    });
}

/// Testing aid: whether `SOFTPRESENTER_LIVE_TAB=kit` asked for the kit's sample page.
fn kit_sample_asked() -> bool {
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| crate::testing_aids::capture_var("SOFTPRESENTER_LIVE_TAB").as_deref() == Some("kit"))
}

/// The room between a tab's heading and its cards, and between one card and the next.
const GAP: f32 = 7.0;
/// The room between the parts of a card.
const CARD_GAP: f32 = 10.0;
/// The face of a card's name.
fn name_font() -> FontId {
    semibold(NAME_SIZE)
}
const NAME_SIZE: f32 = 13.0;

/// Whether every word of `name` is whole in a row `width` wide.
fn words_whole(ui: &egui::Ui, name: &str, font: &FontId, width: f32) -> bool {
    name.split_whitespace().all(|word| spaced(ui, word, font.clone(), TEXT, 0.0).size().x + 0.5 <= width)
}

/// A card's name in `width`, in at most `rows` rows, which part between its words only. With a word
/// too long for a row it is one row, cut short with "…"; whatever is cut, the card says whole on
/// hover (`Hint::full_name_and_hint`). The second row begins with a word, never with the space before it.
fn card_name(ui: &egui::Ui, name: &str, font: FontId, width: f32, rows: usize) -> Arc<egui::Galley> {
    let rows = if rows == 1 || words_whole(ui, name, &font, width) { rows } else { 1 };
    let room = if rows == 1 { width } else { first_row_room(ui, name, &font, width) };
    fitted(ui, name, font, TEXT, room, rows)
}

/// The width to lay `name` out in, in two rows `width` wide: as wide as the words of the first and the
/// space after them, where that space alone doesn't fit. (egui would begin the second row with it.) The
/// next word doesn't fit there either, so nothing seen of the first row is past `width`.
fn first_row_room(ui: &egui::Ui, name: &str, font: &FontId, width: f32) -> f32 {
    let wide = |words: &str| spaced(ui, words, font.clone(), TEXT, 0.0).size().x;
    if wide(name) <= width {
        return width;
    }
    let row = name
        .char_indices()
        .filter(|(at, letter)| letter.is_whitespace() && !name[..*at].ends_with(char::is_whitespace))
        .map(|(at, _)| at)
        .take_while(|at| wide(&name[..*at]) <= width)
        .last();
    row.map_or(width, |at| {
        let next = name.len() - name[at..].trim_start().len();
        width.max(wide(&name[..next]) + 0.5)
    })
}

/// How tall a card grows for a second line of words (a message's, a Translation screen's), and
/// no taller.
const TWO_LINE_CARD: f32 = 57.0;
/// The room a card's words leave clear above and below them, at least.
const CARD_CLEAR: f32 = 4.0;

/// A card's words, laid out by `words` in at most the rows asked for, over a line `under` points
/// tall, and how tall the card is for them: [`kit::CARD_TALL`] while they fit it, else
/// [`TWO_LINE_CARD`]. Past that the words are cut to one row, so the card never grows more and
/// nothing leaves it.
fn two_line_card(under: f32, words: impl Fn(usize) -> Arc<egui::Galley>) -> (Arc<egui::Galley>, f32) {
    let fits = |laid: &egui::Galley, tall: f32| laid.size().y + under + 2.0 * CARD_CLEAR <= tall;
    let two = words(2);
    for tall in [kit::CARD_TALL, TWO_LINE_CARD] {
        if fits(&two, tall) {
            return (two, tall);
        }
    }
    let one = words(1);
    let tall = if fits(&one, kit::CARD_TALL) { kit::CARD_TALL } else { TWO_LINE_CARD };
    (one, tall)
}

/// The least room a card's name has beside its keys. Where they would leave it less, in a
/// narrow right column, it has a line of its own over them ([`name_line`]).
const NAME_LEAST: f32 = 60.0;
/// That line, as tall as the ⋯ key at its end, and the room under it.
const NAME_LINE: f32 = 26.0;
const NAME_LINE_APART: f32 = 4.0;

/// `card`, whose keys and what else stands in its row take `taken` of it, and whether its name
/// stands on a line of its own over them: where it would have less than [`NAME_LEAST`] beside
/// them. The card is then a line taller. By the column's width alone, never by a name, so the
/// cards of a tab are alike. Its contents ask [`card_lines`] where the two lines are.
fn name_line(ui: &egui::Ui, card: kit::Card, taken: f32) -> (kit::Card, bool) {
    let above = card.head_width(ui.available_width()) - taken < NAME_LEAST;
    (name_over(card, above), above)
}

/// `card`, a line taller where its name stands over its keys (`above`).
fn name_over(card: kit::Card, above: bool) -> kit::Card {
    if above { card.tall(kit::CARD_TALL + NAME_LINE + NAME_LINE_APART) } else { card }
}

/// The two lines of a card's `row`: the name's, with the ⋯ key at its end, and the one its
/// keys stand in. With the name beside the keys (`above` false) both are the whole row.
fn card_lines(row: Rect, above: bool) -> (Rect, Rect) {
    if above {
        (row.with_max_y(row.min.y + NAME_LINE), row.with_min_y(row.min.y + NAME_LINE + NAME_LINE_APART))
    } else {
        (row, row)
    }
}

/// A tab's heading: its name in small capitals and, when it adds things, a small + key at its
/// right with `add` as its hint (`kit::heading`). A page's first heading stays put while the
/// page scrolls: once whatever else goes in its row is drawn, the tab calls
/// `kit::under_heading`, and its cards pass under it. Returns the row (for anything else to go
/// in it, left of the +) and true when the + was clicked.
fn heading(ui: &mut egui::Ui, title: &str, add: Option<&str>) -> (Rect, bool) {
    let shown = kit::heading(ui, title, add.is_some());
    let clicked = match (shown.add, add) {
        (Some(plus), Some(hint)) => plus.hint(hint).clicked(),
        _ => false,
    };
    (shown.row, clicked)
}

/// While the numbers show on the open tab (after modifier-1 to 7), the card's number at its
/// top left corner; and whether it was just picked by its number, which does what the card's
/// main key does. `place` counts from 0.
fn numbered_at(ui: &egui::Ui, numbers: &Option<crate::keys::Numbers>, rect: Rect, place: usize) -> bool {
    use crate::keys::{Numbers, NumbersOf};
    if place < 9 && Numbers::showing(numbers, NumbersOf::Tab) {
        crate::keys::number_badge(ui.painter(), rect, place + 1);
    }
    Numbers::picked(numbers, NumbersOf::Tab, place)
}

/// A macro's or a timer's card is carried by `grip`, the part of it clear of its keys (its
/// name), as the media bin's tiles are carried (egui's own drag and drop), to be dropped on a
/// slide (`home::slides`' `card_on_slide`); its name follows the pointer meanwhile. The grip
/// takes drags only and is made before the card's back, so it lies under it: the back goes on
/// taking the clicks there (egui gives a click to the widget on top and a drag to the one under
/// it that wants drags; the other way up, the grip would keep the clicks from the back). The
/// keys, which it doesn't reach, are as they were. Only once the pointer has really moved: a
/// click carries nothing.
fn carry_card(ui: &egui::Ui, grip: Rect, id: egui::Id, card: crate::home::CardDrag, name: &str) {
    let grip = ui.interact(grip, id, Sense::drag()).no_hint();
    if grip.dragged() && ui.input(|input| input.pointer.is_decidedly_dragging()) {
        egui::DragAndDrop::set_payload(ui.ctx(), card);
        crate::studio::paint_carried(ui.ctx(), name);
    }
}

/// Words set to fit `width`, in at most `rows` lines, cut short with … beyond them.
pub(crate) fn fitted(
    ui: &egui::Ui,
    words: &str,
    font: FontId,
    ink: Color32,
    width: f32,
    rows: usize,
) -> Arc<egui::Galley> {
    let format = egui::TextFormat { font_id: font, color: ink, ..Default::default() };
    let mut job = egui::text::LayoutJob::single_section(words.to_owned(), format);
    job.wrap = egui::text::TextWrapping {
        max_width: width.max(1.0),
        max_rows: rows,
        break_anywhere: rows == 1,
        overflow_character: Some('…'),
    };
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

/// Words for a place with a fixed room, filled in with `args`: the usual wording when it fits
/// `room` in `font` (with `spacing` between its letters, measured in capitals when `capitals`),
/// else the table's short form (`key.short`, as `studio::within` does), so nothing there ends in
/// "…".
fn fitting(
    ui: &egui::Ui,
    (key, english): (&'static str, &'static str),
    args: &[(&str, &str)],
    font: FontId,
    spacing: f32,
    room: f32,
    capitals: bool,
) -> String {
    let usual = crate::i18n::fill(t(key, english), args);
    let measured = if capitals { usual.to_uppercase() } else { usual.clone() };
    if spaced(ui, &measured, font, TEXT, spacing).size().x <= room {
        return usual;
    }
    crate::i18n::fill(ts(key, english), args)
}

/// A card's ⋯: always there, faded until the pointer is over it.
fn more_key(ui: &egui::Ui, rect: Rect, id: egui::Id) -> egui::Response {
    quiet_icon(ui, rect, id, Icon::More, 16.0, 0.6, None).hint(t("tools.more", "More"))
}

/// Something asked of a timer from its card.
enum TimerAsk {
    Toggle,
    Reset,
    Fold,
    Duplicate,
    Delete,
}

fn timer_menu(ui: &mut egui::Ui) -> Option<TimerAsk> {
    let duplicate = t("tools.menu.duplicate", "Duplicate");
    let copy = kit::menu_row(ui, None, None, duplicate).hint(duplicate).clicked();
    kit::menu_line(ui);
    let delete = t("tools.menu.delete", "Delete");
    let remove = kit::menu_row(ui, None, None, delete).hint(delete).clicked();
    if copy { Some(TimerAsk::Duplicate) } else { remove.then_some(TimerAsk::Delete) }
}

fn timers_tab(ui: &mut egui::Ui, state: &mut HomeState) {
    let (_, add) = heading(ui, t("right.tab.timers", "Timers"), Some(t("tools.timer.new", "New timer")));
    kit::under_heading(ui);
    let select_name = egui::Id::unique("select new timer name");
    let frame = ui.ctx().cumulative_frame_nr();
    let pending = ui.data_mut(|data| {
        let (id, made_in) = data.get_temp::<(sp_model::Uuid, u64)>(select_name)?;
        if frame == made_in {
            return None;
        }
        data.remove::<(sp_model::Uuid, u64)>(select_name);
        Some(id)
    });
    if add {
        let base = t("tools.timer.default_name", "Timer");
        let name = kit::fresh_name(state.timers.iter().map(|timer| timer.name.as_str()), base);
        let timer = Timer::new(name);
        state.timer_open = Some(timer.id);
        ui.data_mut(|data| data.insert_temp(select_name, (timer.id, frame)));
        ui.ctx().request_repaint();
        state.timers.push(timer);
        state.timers_changed = true;
    }
    if state.timers.is_empty() {
        kit::note(ui, t("tools.timer.none", "No timers. Press + to add one."));
        return;
    }
    ui.spacing_mut().item_spacing.y = kit::CARD_APART;
    let now = Instant::now();
    let day = timers::seconds_into_day();
    let form = state.clock.known().clone();
    let mut asked = None;
    let row = kit::Card::new(egui::Id::unique("timer cards")).lamp(None).head_width(ui.available_width());
    let shape = timer_shape_kept(ui, row, &state.timers);
    for index in 0..state.timers.len() {
        let timer = &state.timers[index];
        let id = timer.id;
        let card_id = egui::Id::unique(("timer card", id));
        let card = kit::Card::new(card_id).open(state.timer_open == Some(id)).lamp(timer.running().then_some(kit::OK));
        let card = name_over(card, shape.above);
        let shown = card.show_with_underlay(
            ui,
            &mut (),
            |ui, row, ()| {
                let [reset, _, _] = timer_keys(row, shape);
                carry_card(
                    ui,
                    row.with_max_x(reset.min.x - shape.gap),
                    egui::Id::unique(("timer carried", id)),
                    crate::home::CardDrag::Timer(id),
                    &timer.name,
                );
            },
            |ui, row, ()| timer_head(ui, row, shape, card_id, timer, now, day),
            |ui, ()| timer_settings(ui, timer, &form, pending == Some(id)),
        );
        // A click on the card alone folds its settings out or away (the later clicks of a
        // double-click change nothing: the kit sees to that).
        let toggled = shown.toggled();
        let (cut, action) = shown.inner;
        let hint = t(
            "quickhelp.tools.timer.card",
            "Open this timer's settings under the card, or fold them away. Dragged onto a slide, the timer starts when that slide goes on screen.",
        );
        let head = shown
            .head
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .full_name_and_hint(hint, cut.then_some(timer.name.as_str()))
            .status(timer.describe(&form));
        if numbered_at(ui, &state.numbers, head.rect, index) {
            asked = Some((index, TimerAsk::Toggle));
        }
        if let Some(action) = action {
            asked = Some((index, action));
        }
        if toggled {
            asked = Some((index, TimerAsk::Fold));
        }
        if let Some(Some(action)) = kit::context_menu(&head, timer_menu) {
            asked = Some((index, action));
        }
        if let Some(TimerSettings { kind, days, overrun, clears, renamed }) = shown.fold {
            let timer = &mut state.timers[index];
            // 00:00 on set days would never count: the time or the days asked for aren't taken.
            let (kind, days) = if timers::never_counts(kind, days) && (kind, days) != (timer.kind, timer.days) {
                state.notices.refuse(t(
                    "tools.timer.midnight.refused",
                    "A countdown on set days counts from midnight, so 00:00 leaves it nothing to count. Set a later time.",
                ));
                (timer.kind, timer.days)
            } else {
                (kind, days)
            };
            let switches = (overrun, clears) != (timer.allow_overrun, timer.clear_after_zero);
            if kind != timer.kind || days != timer.days || switches {
                timer.set_kind(kind, day);
                timer.set_days(days, day);
                (timer.allow_overrun, timer.clear_after_zero) = (overrun, clears);
                state.timers_changed = true;
                ui.ctx().request_repaint();
            }
            if let Some(name) = renamed
                && let Err(problem) = state.rename_timer(index, &name)
            {
                state.notices.refuse(problem);
            }
        }
    }
    if asked.is_some() {
        ui.ctx().request_repaint();
    }
    match asked {
        Some((index, TimerAsk::Toggle)) => {
            let timer = &mut state.timers[index];
            if timer.running() {
                timer.stop(now, day);
            } else {
                timer.start(now);
            }
        }
        Some((index, TimerAsk::Reset)) => state.timers[index].reset(day),
        Some((index, TimerAsk::Fold)) => {
            let id = state.timers[index].id;
            state.timer_open = if state.timer_open == Some(id) { None } else { Some(id) };
        }
        Some((index, TimerAsk::Duplicate)) => {
            let source = &state.timers[index];
            let name = kit::fresh_name(state.timers.iter().map(|timer| timer.name.as_str()), &source.name);
            let mut copy = Timer::new(name);
            copy.kind = source.kind;
            copy.set_days(source.days, day);
            copy.allow_overrun = source.allow_overrun;
            copy.clear_after_zero = source.clear_after_zero;
            copy.reset(day);
            state.timers.insert(index + 1, copy);
            state.timers_changed = true;
        }
        Some((index, TimerAsk::Delete)) => {
            state.delete_timer(index);
        }
        None => {}
    }
    // A running timer's readout is drawn again when it changes: at the same moments as the top
    // bar's and the loop's own (`timers::next_change`), so they share one drawing.
    if state.timers.iter().any(Timer::running) {
        let into_day = crate::when::into_day(crate::when::now().time());
        crate::timers::draw_again(ui.ctx(), &state.timers, Instant::now(), into_day);
    }
}

const TIMER_GAP: f32 = 8.0;

/// How the cards of the Timers tab are laid out, all of them alike.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TimerShape {
    /// The name has a line of its own over the keys ([`card_lines`]).
    above: bool,
    /// The room between the parts of the row.
    gap: f32,
    /// The room round the readout's figures, both sides together.
    round: f32,
    /// The size of the name.
    name: f32,
}

/// The shape for timers called `names`, whose rows are `row` wide: the first of these in which no
/// word of any name is broken or cut, so that no card is taller than the names need. As the design
/// has it; then with the parts of the row closer together, and the names a little smaller, down to
/// 11 points; then with the names on a line of their own. A word too long even for that line decides
/// nothing: its name is cut short. In a column too narrow for names beside the keys ([`NAME_LEAST`])
/// they always have that line.
fn timer_shape<'a>(ui: &egui::Ui, row: f32, names: impl Iterator<Item = &'a str>) -> TimerShape {
    let design = TimerShape { above: false, gap: TIMER_GAP, round: 20.0, name: NAME_SIZE };
    let over = TimerShape { above: true, ..design };
    // What a row has for the name beside the readout and the three keys.
    let beside = |shape: TimerShape| row - timer_readout_wide(ui, shape) - 34.0 - 34.0 - 26.0 - 4.0 * shape.gap;
    if beside(design) < NAME_LEAST {
        return over;
    }
    let own_line = row - 26.0 - over.gap;
    let words: Vec<&str> = names
        .flat_map(str::split_whitespace)
        .filter(|word| words_whole(ui, word, &semibold(over.name), own_line))
        .collect();
    let close = TimerShape { gap: 5.0, round: 8.0, ..design };
    [design, close, TimerShape { name: 12.0, ..close }, TimerShape { name: 11.0, ..close }]
        .into_iter()
        .find(|shape| words.iter().all(|word| words_whole(ui, word, &semibold(shape.name), beside(*shape))))
        .unwrap_or(over)
}

/// The cards of the Timers tab as they were laid out last, and what for.
struct TimersKept {
    timers: Vec<(sp_model::Uuid, String)>,
    row: f32,
    scale: f32,
    shape: TimerShape,
}

/// [`timer_shape`] for these timers, measured only when their names, the width or the scale have changed.
/// Where the cards change their shape or a timer goes or comes, the keys of the others move: a press just
/// then is kept from them (`studio::column_jumped`).
fn timer_shape_kept(ui: &egui::Ui, row: f32, timers: &[Timer]) -> TimerShape {
    let id = egui::Id::unique("timer cards kept");
    let scale = ui.ctx().pixels_per_point();
    let kept: Option<Arc<TimersKept>> = ui.data(|data| data.get_temp(id));
    if let Some(kept) = &kept
        && kept.row == row
        && kept.scale == scale
        && kept.timers.iter().map(|(id, name)| (id, name)).eq(timers.iter().map(|timer| (&timer.id, &timer.name)))
    {
        return kept.shape;
    }
    let shape = timer_shape(ui, row, timers.iter().map(|timer| timer.name.as_str()));
    if let Some(kept) = kept {
        let same = kept.timers.iter().map(|(id, _)| id).eq(timers.iter().map(|timer| &timer.id));
        if !same || kept.shape != shape {
            crate::studio::column_jumped(ui);
        }
    }
    let timers = timers.iter().map(|timer| (timer.id, timer.name.clone())).collect();
    ui.data_mut(|data| data.insert_temp(id, Arc::new(TimersKept { timers, row, scale, shape })));
    shape
}

/// Where a timer's keys are in its row: Reset, Start and, at the end of the name's line, the
/// ⋯ key.
fn timer_keys(row: Rect, shape: TimerShape) -> [Rect; 3] {
    let (names, keys) = card_lines(row, shape.above);
    let slot =
        |line: Rect, right, size| Rect::from_center_size(pos2(right - size / 2.0, line.center().y), vec2(size, size));
    let more = slot(names, names.max.x, 26.0);
    let start = slot(keys, if shape.above { keys.max.x } else { more.min.x - shape.gap }, 34.0);
    let reset = slot(keys, start.min.x - shape.gap, 34.0);
    [reset, start, more]
}

/// How wide a timer's readout is: always room for the minus sign of a timer running over, so
/// turning Runs over on or off never changes the window's size.
fn timer_readout_wide(ui: &egui::Ui, shape: TimerShape) -> f32 {
    spaced(ui, "-00:00:00", fixed(17.0), TEXT_DIM, 0.0).size().x + shape.round
}

/// A timer's card: its name, its readout and its keys. Whether the name is cut short, and what was
/// asked.
fn timer_head(
    ui: &egui::Ui,
    row: Rect,
    shape: TimerShape,
    card_id: egui::Id,
    timer: &Timer,
    now: Instant,
    day: u32,
) -> (bool, Option<TimerAsk>) {
    let above = shape.above;
    let [reset, start, more] = timer_keys(row, shape);
    let (names, keys) = card_lines(row, above);
    let y = keys.center().y;
    let time_font = fixed(17.0);
    let wide = timer_readout_wide(ui, shape);
    let right = reset.min.x - shape.gap;
    // Under its name the readout starts where the name does, and gives up some of the room round
    // its figures where the row needs it.
    let readout = if above {
        Rect::from_min_size(pos2(row.min.x, y - 15.0), vec2(wide.min(right - row.min.x), 30.0))
    } else {
        Rect::from_min_size(pos2(right - wide, y - 15.0), vec2(wide, 30.0))
    };
    let (after, lines) = if above { (more.min.x, 1) } else { (readout.min.x, 2) };
    let name = card_name(ui, &timer.name, semibold(shape.name), after - shape.gap - row.min.x, lines);
    let cut = name.elided;
    ui.painter().galley(pos2(row.min.x, names.center().y - name.size().y / 2.0), name, TEXT);
    kit::window(ui.painter(), readout, 6.0);
    let running = timer.running();
    let lit = kit::lit_amount(ui.ctx(), card_id.with("readout"), running, kit::Pace::Lamp);
    let ink = kit::mixed(kit::OK, TEXT_FAINT, lit);
    paint_spaced(ui, readout.center(), Align2::CENTER_CENTER, &timer.text(now, day), time_font, ink, 0.0);
    let id = timer.id;
    let reset = kit::mark_key(ui, reset, egui::Id::unique(("timer reset", id)), Icon::Back, 15.0, true)
        .hint(t("tools.timer.reset", "Reset"));
    let (icon, hint) = if running {
        (Icon::Pause, t("tools.timer.stop", "Stop"))
    } else {
        (Icon::Play, t("tools.timer.start", "Start"))
    };
    let start = kit::mark_key(ui, start, egui::Id::unique(("timer start", id)), icon, 12.0, false).hint(hint);
    let more = more_key(ui, more, egui::Id::unique(("timer more", id)));
    let menu = kit::menu(&more, timer_menu).flatten();
    let asked = if clicked_by_pointer(&start) {
        Some(TimerAsk::Toggle)
    } else if clicked_by_pointer(&reset) {
        Some(TimerAsk::Reset)
    } else {
        menu
    };
    (cut, asked)
}

/// A field of a timer's settings: the kit keeps its draft, and gives back what was typed once
/// it is left (Return, or leaving it; Escape drops it). `figures` sets it in the fixed-width
/// face and lets it be emptied (a time that means "never").
fn timer_field(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    shown: &str,
    faint: &str,
    hint: &str,
    figures: bool,
) -> Option<String> {
    let field = kit::EditField::new(id, shown).faint(faint);
    let field = if figures { field.fixed_width().takes_empty() } else { field };
    let edited = field.show(ui, rect);
    // Left, it is drawn again at once, saying what was kept as the app writes it.
    if edited.response.lost_focus() {
        ui.ctx().request_repaint();
    }
    edited.response.hint(hint);
    edited.kept
}

/// A timer's settings as its fold leaves them, and the name typed there.
struct TimerSettings {
    kind: timers::Kind,
    days: timers::Days,
    overrun: bool,
    clears: bool,
    renamed: Option<String>,
}

fn timer_settings(ui: &mut egui::Ui, timer: &Timer, form: &crate::clock::TimeForm, select_name: bool) -> TimerSettings {
    use timers::Kind;
    let id = egui::Id::unique(("timer settings", timer.id));
    let name_id = egui::Id::unique(("timer name", timer.id));
    let renamed = kit::fold_row(ui, t("tools.timer.name", "Name"), |ui, rect| {
        if select_name {
            kit::select_all(ui, name_id, &timer.name);
        }
        timer_field(
            ui,
            rect,
            name_id,
            &timer.name,
            "",
            t("quickhelp.tools.timer.name", "This timer’s name, as messages and the stage use it."),
            false,
        )
    });
    let choices = [
        (t("tools.timer.kind.down_from", "Down from a length"), Kind::Countdown { seconds: 300 }),
        (t("tools.timer.kind.down_to", "Down to a time of day"), Kind::CountdownTo { hour: 11, minute: 0, second: 0 }),
        (t("tools.timer.kind.up", "Up"), Kind::Elapsed { start: 0, end: None }),
    ];
    let selected = match timer.kind {
        Kind::Countdown { .. } => 0,
        Kind::CountdownTo { .. } => 1,
        Kind::Elapsed { .. } => 2,
    };
    let picked = kit::fold_row(ui, t("tools.timer.counts", "Counts"), |ui, rect| {
        let field = kit::choice(ui, rect, id.with("counts"), choices[selected].0, kit::ChoiceLook::Window).hint(t(
            "quickhelp.tools.timer.kind",
            "How this timer counts: down from a time, down to a time of day, or up.",
        ));
        kit::menu(&field, |ui| {
            let mut picked = None;
            for (index, (words, kind)) in choices.into_iter().enumerate() {
                if kit::menu_row(ui, Some(index == selected), None, words).hint(words).clicked() && index != selected {
                    picked = Some(kind);
                }
            }
            picked
        })
        .flatten()
    });
    let kind = match picked.unwrap_or(timer.kind) {
        Kind::Countdown { seconds } => {
            let length = timer_duration(ui, t("tools.timer.length", "Length"), id.with("duration"), Some(seconds), "");
            Kind::Countdown { seconds: length.flatten().unwrap_or(seconds) }
        }
        Kind::CountdownTo { hour, minute, second } => {
            let (hour, minute, second) = kit::fold_row(ui, t("tools.timer.time", "Time"), |ui, rect| {
                timer_time_field(ui, rect, id.with("time"), form, (hour, minute, second))
            });
            Kind::CountdownTo { hour, minute, second }
        }
        Kind::Elapsed { start, end } => {
            let from = timer_duration(ui, t("tools.timer.from", "From"), id.with("start"), Some(start), "");
            let stops = timer_duration(
                ui,
                t("tools.timer.stops_at", "Stops at"),
                id.with("end"),
                end,
                t("tools.timer.never", "Never"),
            );
            Kind::Elapsed { start: from.flatten().unwrap_or(start), end: stops.unwrap_or(end) }
        }
    };
    let days = if matches!(kind, Kind::CountdownTo { .. }) {
        let days = kit::fold_row(ui, t("tools.timer.days", "Days"), |ui, rect| {
            timer_days(ui, rect, id.with("days"), timer.days)
        });
        // Before one in the morning there is less than an hour of it.
        if !days.is_empty() && matches!(kind, Kind::CountdownTo { hour: 0, .. }) {
            kit::note(ui, t("tools.timer.midnight", "Counts from midnight only"));
        }
        days
    } else {
        timer.days
    };
    let (keys, overrun) = kit::fold_switch(
        ui,
        id.with("overrun"),
        t("dash.timer.runs_over", "Runs over"),
        t("dash.timer.runs_over.about", "Counts on past the end"),
        timer.allow_overrun,
    );
    for key in keys {
        key.hint(t("quickhelp.tools.timer.overrun", "Go on counting past the end, so a running-over shows."));
    }
    let clears = if matches!(kind, Kind::Elapsed { .. }) {
        None
    } else {
        let (keys, clears) = kit::fold_switch(
            ui,
            id.with("clears"),
            t("dash.timer.clears", "Clear after zero"),
            t("dash.timer.clears.about", "Leaves the screens at zero"),
            timer.clear_after_zero,
        );
        for key in keys {
            key.hint(t(
                "quickhelp.tools.timer.clears",
                "At zero, take off the message or prop that shows this countdown, or its box on the slide on screen.",
            ));
        }
        clears
    };
    TimerSettings {
        kind,
        days,
        overrun: overrun.unwrap_or(timer.allow_overrun),
        clears: clears.unwrap_or(timer.clear_after_zero),
        renamed,
    }
}

/// The days of the week a countdown to a time of day counts by itself on: a field that says them
/// in short, and opens a key for each day. It stays open, for there may be several.
fn timer_days(ui: &mut egui::Ui, rect: Rect, id: egui::Id, days: timers::Days) -> timers::Days {
    let hint = || {
        t(
            "quickhelp.tools.timer.days",
            "The days this countdown counts by itself, every week. It goes on a screen only when somebody shows it.",
        )
    };
    let said = if days.is_empty() {
        t("tools.timer.days.none", "No set days").to_owned()
    } else {
        days.listed(crate::home::weekday_short)
    };
    let field = kit::choice(ui, rect, id, &said, kit::ChoiceLook::Window).hint(hint());
    let picked = egui::Popup::menu(&field)
        .frame(kit::menu_frame().inner_margin(egui::Margin { left: 10, right: 10, top: 10, bottom: 9 }))
        .gap(6.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            const TALL: f32 = 26.0;
            const GAP: f32 = 5.0;
            let week = timers::Days::week();
            let names = week.map(|day| spaced(ui, timers::day_name(day), crate::studio::medium(12.5), TEXT, 0.0));
            let wide = names.iter().map(|name| name.size().x).fold(110.0, f32::max) + 24.0;
            let tall = week.len() as f32 * (TALL + GAP);
            let (keys, _) = ui.allocate_exact_size(vec2(wide, tall), Sense::hover());
            let mut picked = None;
            for (at, (day, name)) in week.into_iter().zip(names).enumerate() {
                let rect = Rect::from_min_size(keys.min + vec2(0.0, at as f32 * (TALL + GAP)), vec2(wide, TALL));
                let on = days.has(day);
                let (key, face) = kit::key(ui, rect, id.with(("day", at)), &kit::Key::small().latched(on));
                let ink = if on { TEXT } else { TEXT_DIM };
                ui.painter().galley_with_override_text_color(face.center() - name.size() / 2.0, name, ink);
                key.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, timers::day_name(day)));
                if key.hint(hint()).clicked() {
                    picked = Some(day);
                }
            }
            picked
        })
        .and_then(|popup| popup.inner);
    picked.map_or(days, |day| days.toggled(day))
}

/// A duration, or an empty field when the timer may count with no end.
fn timer_duration(
    ui: &mut egui::Ui,
    caption: &str,
    id: egui::Id,
    current: Option<u32>,
    faint: &str,
) -> Option<Option<u32>> {
    let shown = current.map(|seconds| timers::clock_text(i64::from(seconds))).unwrap_or_default();
    let typed =
        kit::fold_row(ui, caption, |ui, rect| timer_field(ui, rect, id, &shown, faint, timer_time_hint(), true))?;
    if typed.trim().is_empty() { Some(None) } else { timers::parse_clock(&typed).map(Some) }
}

fn timer_time_hint() -> &'static str {
    t("quickhelp.tools.timer.time", "The time, as minutes and seconds, or a time of day.")
}

fn timer_time_field(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    form: &crate::clock::TimeForm,
    current: (u8, u8, u8),
) -> (u8, u8, u8) {
    let key = Rect::from_min_size(pos2(rect.max.x - 30.0, rect.min.y), vec2(30.0, rect.height()));
    let field = rect.with_max_x(key.min.x - 6.0);
    let (hour, minute, second) = current;
    let typed = timer_field(ui, field, id, &form.time_of_day(hour, minute, second), "", timer_time_hint(), true);
    let time = typed.and_then(|text| form.parse_timer_time(&text, hour)).unwrap_or(current);
    let clock = kit::mark_key(ui, key, id.with("pad"), Icon::Clock, 15.0, false)
        .hint(t("dash.timer.pad", "Step the time with keys"));
    let step = egui::Popup::from_toggle_button_response(&clock)
        .anchor(rect)
        .align(egui::RectAlign::BOTTOM_END)
        .align_alternatives(&[egui::RectAlign::TOP_END])
        .gap(6.0)
        .frame(
            kit::menu_frame()
                .inner_margin(egui::Margin { left: 12, right: 12, top: 10, bottom: 9 })
                .corner_radius(12.0),
        )
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| timer_pad(ui, id, form, time))
        .and_then(|popup| popup.inner);
    step.map_or(time, |step| step_time(time, step))
}

#[derive(Clone, Copy)]
enum TimeStep {
    HourUp,
    HourDown,
    MinuteUp,
    MinuteDown,
    Period(bool),
}

fn step_time((hour, minute, _): (u8, u8, u8), step: TimeStep) -> (u8, u8, u8) {
    let (hour, minute) = match step {
        TimeStep::HourUp => ((hour + 1) % 24, minute),
        TimeStep::HourDown => ((hour + 23) % 24, minute),
        TimeStep::MinuteUp if minute >= 55 => ((hour + 1) % 24, 0),
        TimeStep::MinuteUp => (hour, (minute / 5 + 1) * 5),
        TimeStep::MinuteDown if minute == 0 => ((hour + 23) % 24, 55),
        TimeStep::MinuteDown => (hour, (minute - 1) / 5 * 5),
        TimeStep::Period(pm) => (hour % 12 + if pm { 12 } else { 0 }, minute),
    };
    (hour, minute, 0)
}

fn timer_pad(ui: &mut egui::Ui, id: egui::Id, form: &crate::clock::TimeForm, time: (u8, u8, u8)) -> Option<TimeStep> {
    const WIDE: f32 = 58.0;
    const GAP: f32 = 5.0;
    const ACROSS: f32 = 8.0;
    const STEP: f32 = 24.0;
    const WINDOW: f32 = 35.0;
    const CAPTION: f32 = 11.0;
    const PERIOD_WIDE: f32 = 40.0;
    const PERIOD_TALL: f32 = 26.0;
    let colon = spaced(ui, ":", fixed(22.0), TEXT_FAINT, 0.0);
    let between = 2.0 * ACROSS + colon.size().x;
    let period = if form.twelve { ACROSS + PERIOD_WIDE } else { 0.0 };
    let height = 2.0 * (STEP + GAP) + WINDOW;
    let (rect, _) = ui.allocate_exact_size(vec2(2.0 * WIDE + between + period, height + GAP + CAPTION), Sense::hover());
    let (hour, minute, _) = time;
    let display_hour = if form.twelve { ((hour + 11) % 12 + 1).to_string() } else { format!("{hour:02}") };
    let columns = [
        (display_hour, TimeStep::HourUp, TimeStep::HourDown, t("dash.timer.pad.hour", "Hour")),
        (format!("{minute:02}"), TimeStep::MinuteUp, TimeStep::MinuteDown, t("dash.timer.pad.minute", "Minute")),
    ];
    let mut picked = None;
    for (column, (value, up, down, caption)) in columns.into_iter().enumerate() {
        let x = rect.min.x + column as f32 * (WIDE + between);
        let key = |y| Rect::from_min_size(pos2(x, rect.min.y + y), vec2(WIDE, STEP));
        let up_key = kit::mark_key(ui, key(0.0), id.with(("pad up", column)), Icon::ChevronUp, 13.0, false)
            .hint(t("dash.timer.pad.up", "Step up"));
        let down_key =
            kit::mark_key(ui, key(height - STEP), id.with(("pad down", column)), Icon::ChevronDown, 13.0, false)
                .hint(t("dash.timer.pad.down", "Step down"));
        let window = Rect::from_min_size(pos2(x, rect.min.y + STEP + GAP), vec2(WIDE, WINDOW));
        kit::window(ui.painter(), window, 7.0);
        ui.painter().text(window.center(), Align2::CENTER_CENTER, value, fixed(22.0), TEXT);
        ui.painter().text(
            pos2(window.center().x, rect.max.y - CAPTION / 2.0),
            Align2::CENTER_CENTER,
            caption.to_uppercase(),
            fixed_semibold(9.0),
            TEXT_FAINT,
        );
        if up_key.clicked() {
            picked = Some(up);
        }
        if down_key.clicked() {
            picked = Some(down);
        }
    }
    ui.painter().galley(
        pos2(rect.min.x + WIDE + ACROSS, rect.min.y + STEP + GAP + (WINDOW - colon.size().y) / 2.0),
        colon,
        TEXT_FAINT,
    );
    if form.twelve {
        let x = rect.max.x - PERIOD_WIDE;
        let top = rect.min.y + height / 2.0 - PERIOD_TALL - GAP / 2.0;
        let hint = t("quickhelp.tools.timer.period", "Choose whether the target time is AM or PM.");
        for (pm, words, y) in [(false, &form.am, top), (true, &form.pm, top + PERIOD_TALL + GAP)] {
            let rect = Rect::from_min_size(pos2(x, y), vec2(PERIOD_WIDE, PERIOD_TALL));
            let in_use = pm == (hour >= 12);
            let (key, face) = kit::key(ui, rect, id.with(("pad period", pm)), &kit::Key::small().latched(in_use));
            let ink = if in_use { TEXT } else { TEXT_DIM };
            ui.painter().text(face.center(), Align2::CENTER_CENTER, words.to_uppercase(), fixed_semibold(10.0), ink);
            if key.hint(hint).clicked() {
                picked = Some(TimeStep::Period(pm));
            }
        }
    }
    picked
}

/// Something asked of a saved message from its card.
enum MessageAsk {
    Show(bool),
    Fold { show_edits: bool },
    Duplicate,
    Delete,
}

/// A message's menu, behind its ⋯ and a right-click on its card.
fn message_menu(ui: &mut egui::Ui) -> Option<MessageAsk> {
    let duplicate = kit::menu_row(ui, None, None, t("tools.menu.duplicate", "Duplicate"))
        .hint(t("dash.message.duplicate.hint", "Make a copy of this saved message."))
        .clicked();
    kit::menu_line(ui);
    let delete = kit::menu_row(ui, None, None, t("tools.menu.delete", "Delete"))
        .hint(t("dash.message.delete.hint", "Delete this saved message. Undo puts it back."))
        .clicked();
    if delete { Some(MessageAsk::Delete) } else { duplicate.then_some(MessageAsk::Duplicate) }
}

/// Said beside a message's words that name a timer that isn't there: the screens show nothing for it.
fn no_such_timer() -> &'static str {
    t("tools.timer.no_such", "There is no such timer.").trim_end_matches('.')
}

/// What a message's card says under its name. `no_timer`: its words name a timer that isn't there.
fn message_summary(message: &Message, words: &str, no_timer: bool) -> String {
    let look = message.look.name();
    let words = if no_timer { format!("{words} · {}", no_such_timer()) } else { words.to_owned() };
    match message.dismiss_after {
        Some(seconds) => {
            let leaves =
                tf("dash.message.leaves_after", "leaves after {seconds}s", &[("seconds", &seconds.to_string())]);
            format!("{words} · {leaves} · {look}")
        }
        None => format!("{words} · {look}"),
    }
}

/// Wrap the summary once. If it needs more room, give the end of the second row to the settings.
fn message_summary_line(ui: &egui::Ui, message: &Message, timers: &[Timer], room: f32) -> Arc<egui::Galley> {
    let words = message.text.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = if words.is_empty() { t("tools.message.no_words", "No words yet") } else { &words };
    let no_timer = crate::messages::names_no_timer(&message.text, timers);
    let summary = message_summary(message, words, no_timer);
    let line = |text: &str, width, rows| fitted(ui, text, FontId::proportional(12.0), TEXT_FAINT, width, rows);
    let wrapped = line(&summary, room, 2);
    if !wrapped.elided {
        return wrapped;
    }

    let tail = &summary[words.len()..];
    let tail_wide = line(tail, f32::INFINITY, 1).size().x;
    if tail_wide > room {
        return line(tail.trim_start_matches(" · "), room, 2);
    }

    let first = line(words, room, 2).rows[0].text();
    let rest = words.strip_prefix(&first).unwrap_or("").trim_start();
    let remaining = room - tail_wide;
    if remaining < line("…", f32::INFINITY, 1).size().x {
        let first = line(&format!("{}…", first.trim_end()), room, 1).rows[0].text();
        return line(&format!("{first}\n{}", tail.trim_start()), f32::INFINITY, 2);
    }
    let second = line(rest, remaining, 1);
    let shown = second.rows.first().map_or_else(String::new, |row| row.text());
    line(&format!("{}\n{shown}{tail}", first.trim_end()), f32::INFINITY, 2)
}

/// The plate for a message typed during the service. The two destinations keep separate drafts.
fn typed_message(ui: &mut egui::Ui, state: &mut HomeState) {
    let has_stage = state.screens.iter().any(|screen| screen.kind == Kind::Stage);
    state.message_to_stage &= has_stage;
    // Under the words for the screens, a line when they name a timer that isn't there.
    let quick = state.messages.iter().find(|message| message.quick).map_or("", |message| message.text.as_str());
    let typed = state.message_draft.as_deref().unwrap_or(quick);
    let no_timer = !state.message_to_stage && crate::messages::names_no_timer(typed, &state.timers);
    let line = if no_timer { 18.0 } else { 0.0 };
    let tall = 24.0 + 14.0 + 2.0 * (kit::FIELD + 8.0) + line + if has_stage { kit::ROCKER + 8.0 } else { 0.0 };
    let (plate, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
    ui.painter().add(kit::plate_shape(plate, kit::CARD_CORNER, false));
    let inside = plate.shrink(12.0);
    let id = egui::Id::unique("typed message");
    let quick_live = state.message_live.as_ref().is_some_and(|(message, _)| message.quick);
    let stage = state.message_to_stage;
    let up = if stage { state.stage_message_live } else { quick_live };
    // Take off takes off whatever message is up where the typed one goes, as that destination's
    // lamp says: on the screens a saved message too, which the typed one would have replaced.
    let on_screens = state.message_live.is_some();
    let can_take_off = if stage { state.stage_message_live } else { on_screens };

    let caption = inside.min.y + 7.0;
    kit::lamp(ui, pos2(inside.min.x + 3.0, caption), 6.0, id.with("lamp"), up.then_some(kit::HOT), kit::Pace::Lamp);
    paint_spaced(
        ui,
        pos2(inside.min.x + 14.0, caption),
        Align2::LEFT_CENTER,
        &t("dash.message.plate", "Message").to_uppercase(),
        fixed_semibold(10.5),
        TEXT_DIM,
        0.6,
    );
    if up {
        let words =
            if stage { t("dash.message.on_stage", "On stage") } else { t("dash.message.on_screen", "On screen") };
        paint_spaced(
            ui,
            pos2(inside.max.x, caption),
            Align2::RIGHT_CENTER,
            &words.to_uppercase(),
            fixed_semibold(10.5),
            kit::HOT,
            0.6,
        );
    }

    let mut top = inside.min.y + 14.0 + 8.0;
    if has_stage {
        let wide = (inside.width() - 3.0) / 2.0;
        for (to_stage, words, hint, lit) in [
            (
                false,
                t("dash.message.to.screens", "Screens"),
                t("dash.message.to.screens.hint", "Type a message for the audience screens."),
                on_screens,
            ),
            (
                true,
                t("dash.message.to.stage", "Stage"),
                t("dash.message.to.stage.hint", "Type a message for the stage screens."),
                state.stage_message_live,
            ),
        ] {
            let left = if to_stage { inside.max.x - wide } else { inside.min.x };
            let target = id.with(("destination", to_stage));
            let rect = Rect::from_min_size(pos2(left, top), vec2(wide, kit::ROCKER));
            let chosen = stage == to_stage;
            let (key, face) = kit::key(ui, rect, target, &kit::Key::small().corner(6.0).latched(chosen));
            let ink = if chosen || key.hovered() { TEXT } else { TEXT_DIM };
            let word = spaced(ui, &words.to_uppercase(), fixed_semibold(10.5), ink, 0.5);
            let all = 6.0 + 5.0 + word.size().x;
            let left = face.center().x - all / 2.0;
            kit::lamp(
                ui,
                pos2(left + 3.0, face.center().y),
                6.0,
                target.with("lamp"),
                lit.then_some(kit::HOT),
                kit::Pace::Lamp,
            );
            let at = pos2(left + 11.0, face.center().y - word.size().y / 2.0);
            ui.painter().galley(at, word, ink);
            let key = key.hint(hint);
            key.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, chosen, words));
            if key.clicked() {
                state.message_to_stage = to_stage;
                ui.ctx().request_repaint();
            }
        }
        top += kit::ROCKER + 8.0;
    }

    let (draft, current, faint, hint) = if stage {
        (
            &mut state.stage_message_draft,
            state.stage_message.as_str(),
            t("tools.stage.message.field", "A note for the people on stage"),
            t("quickhelp.tools.stage.message", "Words for the stage screens only, such as a note to the band."),
        )
    } else {
        (
            &mut state.message_draft,
            state.messages.iter().find(|message| message.quick).map_or("", |message| message.text.as_str()),
            t("dash.message.type", "Type a message for the screens"),
            t("dash.message.type.hint", "Words to show in a band over the slides."),
        )
    };
    let mut words = draft.as_deref().unwrap_or(current).to_owned();
    let rect = Rect::from_min_size(pos2(inside.min.x, top), vec2(inside.width(), kit::FIELD));
    let mut field_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let field = kit::text_field(&mut field_ui, rect, id.with(("field", stage)), &mut words, faint).hint(hint);
    let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    if field.changed() {
        *draft = Some(words.clone());
    }

    let (show, change, take_off) =
        (t("tools.show", "Show"), t("dash.message.change", "Change it"), t("dash.message.take_off", "Take off"));
    let wide = (inside.width() - 6.0) / 2.0;
    if no_timer {
        let said = fitted(ui, no_such_timer(), FontId::proportional(12.0), TEXT_FAINT, inside.width(), 1);
        ui.painter().galley(pos2(inside.min.x, rect.max.y + 6.0), said, TEXT_FAINT);
    }
    let y = rect.max.y + 8.0 + line;
    let show_rect = Rect::from_min_size(pos2(inside.min.x, y), vec2(wide, kit::FIELD));
    let off_rect = Rect::from_min_size(pos2(inside.max.x - wide, y), vec2(wide, kit::FIELD));
    let can_show = !words.trim().is_empty();
    let send = kit::word_key(ui, show_rect, id.with("show"), if up { change } else { show }, false, can_show)
        .hint(t("dash.message.show.hint", "Show the typed words at the chosen destination."));
    let off = kit::word_key(ui, off_rect, id.with("take off"), take_off, false, can_take_off)
        .hint(t("dash.message.take_off.hint", "Take the message that is up off the chosen destination."));
    if can_show && (clicked_by_pointer(&send) || entered) {
        *draft = None;
        let words = words.trim().to_owned();
        if stage {
            crate::showstate::stage_message(Some(&words));
            state.stage_message = words;
            state.stage_message_live = true;
        } else {
            let at = crate::messages::typed_message(&mut state.messages, &words);
            let message = &state.messages[at];
            crate::showstate::overlay("message", true, message.id, &message.name);
            state.message_live = Some((message.clone(), Instant::now()));
            state.messages_changed = true;
        }
        ui.ctx().request_repaint();
    }
    if can_take_off && clicked_by_pointer(&off) {
        if stage {
            if std::mem::take(&mut state.stage_message_live) {
                crate::showstate::stage_message(None);
            }
        } else if let Some((message, _)) = state.message_live.take() {
            crate::showstate::overlay("message", false, message.id, &message.name);
        }
        ui.ctx().request_repaint();
    }
}

fn messages_tab(ui: &mut egui::Ui, state: &mut HomeState) {
    kit::no_heading(ui);
    typed_message(ui, state);
    let (_, add) = heading(ui, t("dash.message.saved", "Saved"), Some(t("tools.message.new", "New message")));
    if state.messages.iter().all(|message| message.quick) && !add {
        kit::note(
            ui,
            t("tools.message.none", "No messages. A message shows over the slides, such as a notice for parents."),
        );
    }

    let live = state.message_live.as_ref().map(|(message, _)| message.id);
    let mut asked = None;
    let focus_name = std::mem::take(&mut state.message_name_focus);
    // A card's number is the message's place among them all, the quick message's too, as `sp
    // message show N` counts them: the quick message's own number shows on no card.
    for (index, message) in state.messages.iter_mut().enumerate().filter(|(_, message)| !message.quick) {
        let id = message.id;
        let showing = live == Some(id);
        let open = state.message_selected == Some(id);
        let card = kit::Card::new(egui::Id::unique(("message card", id))).open(open).lamp(showing.then_some(kit::HOT));
        let (show, hide) = (t("tools.show", "Show"), t("tools.hide", "Hide"));
        let button_width = kit::word_key_width(ui, &[show, hide]);
        let text_wide = card.head_width(ui.available_width()) - button_width - 26.0 - 2.0 * 8.0;
        let sub = message_summary_line(ui, message, &state.timers, text_wide);
        let card = if sub.rows.len() > 1 { card.tall(TWO_LINE_CARD) } else { card };
        let shown = card.show(
            ui,
            message,
            |ui, row, message| message_head(ui, row, message, showing, &state.keys, sub, button_width),
            |ui, message| message_settings(ui, message, focus_name),
        );
        let toggled = shown.toggled();
        let (cut, action) = shown.inner;
        let hint = t("dash.message.card.hint", "Open or close this saved message's settings.");
        let head = shown.head.full_name_and_hint(hint, cut.then_some(message.name.as_str()));
        if numbered_at(ui, &state.numbers, head.rect, index) {
            asked = Some((index, MessageAsk::Show(!showing)));
        }
        if let Some(action) = action {
            asked = Some((index, action));
        }
        if toggled {
            asked = Some((index, MessageAsk::Fold { show_edits: showing && clicked_by_pointer(&head) }));
        }
        if let Some(action) = kit::context_menu(&head, message_menu).flatten() {
            asked = Some((index, action));
        }
        state.messages_changed |= shown.fold.unwrap_or(false);
    }

    if let Some((index, action)) = asked {
        let id = state.messages[index].id;
        match action {
            MessageAsk::Show(show) => {
                crate::do_state_action(state, &sp_model::ShowAction::Message { id, show }, Instant::now());
            }
            MessageAsk::Fold { show_edits } => {
                state.message_selected = (state.message_selected != Some(id)).then_some(id);
                if show_edits {
                    crate::do_state_action(state, &sp_model::ShowAction::Message { id, show: true }, Instant::now());
                }
            }
            MessageAsk::Duplicate => {
                let copy = state.messages[index].duplicate();
                state.messages.insert(index + 1, copy);
                state.messages_changed = true;
            }
            MessageAsk::Delete => {
                state.delete_message(index);
            }
        }
        ui.ctx().request_repaint();
    }

    if add {
        let name = kit::fresh_name(
            state.messages.iter().map(|message| message.name.as_str()),
            t("tools.message.default_name", "New Message"),
        );
        let message = Message::new(name);
        state.message_selected = Some(message.id);
        state.message_name_focus = true;
        state.messages.push(message);
        state.messages_changed = true;
        ui.ctx().request_repaint();
    }
}

/// A saved message's card: its name, `sub` under it, and its keys. Whether the name is cut short, and
/// what was asked.
fn message_head(
    ui: &mut egui::Ui,
    row: Rect,
    message: &Message,
    showing: bool,
    keys: &crate::key_table::KeyTable,
    sub: Arc<egui::Galley>,
    wide: f32,
) -> (bool, Option<MessageAsk>) {
    let id = message.id;
    let (show, hide) = (t("tools.show", "Show"), t("tools.hide", "Hide"));
    let y = row.center().y;
    let more = Rect::from_center_size(pos2(row.max.x - 13.0, y), vec2(26.0, 26.0));
    let button = Rect::from_center_size(pos2(more.min.x - 8.0 - wide / 2.0, y), vec2(wide, kit::FIELD));
    let text_wide = button.min.x - 8.0 - row.min.x;
    let name = card_name(ui, &message.name, name_font(), text_wide, 1);
    let cut = name.elided;
    let top = y - (name.size().y + sub.size().y) / 2.0;
    let below_name = top + name.size().y;
    ui.painter().galley(pos2(row.min.x, top), name, TEXT);
    ui.painter().galley(pos2(row.min.x, below_name), sub, TEXT_FAINT);

    let hint = if showing {
        crate::keys::action_hint(
            keys,
            t("tools.message.hide.hint", "Take this message off the screens"),
            crate::key_table::KeyAction::ClearMessages,
        )
    } else {
        t("tools.message.show.hint", "Show this message over the slides on the audience screens").to_owned()
    };
    let toggle = kit::word_key(
        ui,
        button,
        egui::Id::unique(("message show", id)),
        if showing { hide } else { show },
        showing,
        true,
    )
    .hint(hint);
    let more = more_key(ui, more, egui::Id::unique(("message more", id)));
    let menu = kit::menu(&more, message_menu).flatten();
    (cut, if clicked_by_pointer(&toggle) { Some(MessageAsk::Show(!showing)) } else { menu })
}

/// The settings kept under a saved message's card. Returns true if any setting changed.
fn message_settings(ui: &mut egui::Ui, message: &mut Message, select_name: bool) -> bool {
    let id = message.id;
    let mut changed = false;
    kit::fold_row(ui, t("dialogs.new.name", "Name"), |ui, rect| {
        let field = egui::Id::unique(("message name", id));
        if select_name {
            kit::select_all(ui, field, &message.name);
        }
        let edited = kit::edit_field(ui, rect, field, &message.name, "");
        edited.response.hint(t("quickhelp.tools.message.name", "This message\u{2019}s name in the list."));
        if let Some(name) = edited.kept {
            message.name = name;
            changed = true;
        }
    });
    let words_caption = t("dialogs.new.words", "Words");
    kit::fold_row(ui, words_caption, |ui, rect| {
        let edited = kit::EditField::new(egui::Id::unique(("message words", id)), &message.text)
            .takes_empty()
            .faint(t("tools.message.words_hint", "Words to show"))
            .show(ui, rect);
        edited.response.hint(t("quickhelp.tools.message.words", "The words this message shows on the screens."));
        if let Some(words) = edited.kept {
            message.text = words;
            changed = true;
        }
    });
    kit::fold_row(ui, t("dash.message.look", "Look"), |ui, rect| {
        let hint = t("quickhelp.tools.message.look", "How the message looks on the screens.");
        let choice =
            kit::choice(ui, rect, egui::Id::unique(("message look", id)), message.look.name(), kit::ChoiceLook::Window)
                .hint(hint);
        kit::menu(&choice, |ui| {
            let usual = [Look::BottomBand, Look::Centre, Look::LowerThird];
            let saved = message.look;
            for look in usual.into_iter().chain((!usual.contains(&saved)).then_some(saved)) {
                if kit::menu_row(ui, Some(message.look == look), None, look.name()).hint(hint).clicked()
                    && message.look != look
                {
                    message.look = look;
                    changed = true;
                }
            }
        });
    });
    let on = message.dismiss_after.is_some();
    let about = if on {
        t("dash.message.leaves.on", "After these seconds")
    } else {
        t("dash.message.leaves.off", "Stays until you hide it")
    };
    let (keys, chosen, field) = kit::fold_switch_with_field(
        ui,
        egui::Id::unique(("message leaves", id)),
        t("dash.message.leaves", "Leaves by itself"),
        about,
        on,
        on.then_some(46.0),
    );
    for key in keys {
        key.hint(t(
            "quickhelp.tools.message.leaves",
            "Whether the message stays until taken off, or leaves by itself.",
        ));
    }
    if let (Some(seconds), Some(rect)) = (message.dismiss_after, field) {
        let edited = kit::EditField::new(egui::Id::unique(("message seconds", id)), &seconds.to_string())
            .fixed_width()
            .centred()
            .show(ui, rect);
        edited.response.hint(t("dash.message.seconds.hint", "How many seconds the message stays on screen."));
        if let Some(kept) = edited.kept
            && let Ok(seconds) = kept.parse::<u32>()
            && seconds > 0
        {
            message.dismiss_after = Some(seconds);
            changed = true;
        }
    }
    if let Some(on) = chosen {
        message.dismiss_after = on.then_some(15);
        changed = true;
    }
    if changed {
        ui.ctx().request_repaint();
    }
    changed
}

/// A prop's picture in `rect`, drawn with the props' theme, again only when the prop changes.
/// The Props tab and the Edit view's list of props draw it the same way, and share it.
pub fn prop_picture(ui: &egui::Ui, thumb: &mut Thumb, rect: Rect, corner: f32, prop: &crate::props::Prop) {
    let key = sp_model::Uuid::from_u128(prop.id.as_u128() ^ 0x7072_6f70_7069_6374_7572_6500_0000_0000);
    let said = signature(&[&serde_json::to_string(&prop.slide).unwrap_or_default()]);
    own_picture(ui, thumb, rect, corner, (key, prop.slide.id), &prop.slide, prop_theme(), said);
}

/// The theme a prop's picture is drawn with: the built-in one's boxes on black, as a prop lies
/// over whatever is on screen.
fn prop_theme() -> &'static sp_model::Theme {
    static THEME: std::sync::OnceLock<sp_model::Theme> = std::sync::OnceLock::new();
    THEME.get_or_init(|| sp_model::Theme {
        id: sp_model::Uuid::from_u128(0x7072_6f70_0000_0000_0000_0000_0000_0001),
        name: "Props".to_owned(),
        background: None,
        background_picture: None,
        background_picture_name: None,
        ..sp_model::Theme::builtin()
    })
}

/// Something asked of a prop: from its card in the Props tab, or from the list of props in the
/// Edit view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PropAsk {
    Show(bool),
    Edit,
    Rename,
    Duplicate,
    AutoClear(Option<u32>),
    Delete,
    /// A new prop, at the end of the list, with its name ready to be typed over.
    New,
    /// One place up the list (true) or down.
    Move(bool),
}

/// The Edit view's prop menu. The prop opens from its picture and Delete asks first here.
pub fn prop_menu(ui: &mut egui::Ui, auto_clear: Option<u32>) -> Option<PropAsk> {
    let mut asked = None;
    ui.menu_button(t("tools.prop.clears_itself", "Clears Itself"), |ui| {
        for choice in [None, Some(5), Some(10), Some(15), Some(20), Some(30), Some(45), Some(60)] {
            let label = choice.map_or(t("tools.prop.never", "Never").to_owned(), |seconds| {
                tf("tools.prop.after", "After {seconds} seconds", &[("seconds", &seconds.to_string())])
            });
            if ui.add(egui::Button::selectable(auto_clear == choice, label)).clicked() {
                asked = Some(PropAsk::AutoClear(choice));
                ui.close();
            }
        }
    });
    if ui.button(t("tools.menu.rename", "Rename")).clicked() {
        asked = Some(PropAsk::Rename);
    }
    if ui.button(t("tools.menu.duplicate", "Duplicate")).clicked() {
        asked = Some(PropAsk::Duplicate);
    }
    ui.separator();
    if ui.button(t("tools.menu.delete", "Delete")).clicked() {
        asked = Some(PropAsk::Delete);
    }
    asked
}

/// Carries out what was asked of the prop at `index` (for New, of none). Returns where the prop
/// it made (New, Duplicate) or moved (Move) now is.
pub fn carry_out_prop_ask(state: &mut HomeState, index: usize, ask: PropAsk) -> Option<usize> {
    if ask == PropAsk::New {
        let taken = |name: &str| state.props.iter().any(|prop| prop.name == name);
        let base = t("tools.prop.default_name", "Prop");
        let name = (1..).map(|n| format!("{base} {n}")).find(|name| !taken(name)).unwrap_or_default();
        let prop = crate::props::Prop::new(name.clone());
        state.prop_rename = Some((prop.id, name));
        state.rename_started = true;
        state.props.push(prop);
        state.props_changed = true;
        return Some(state.props.len() - 1);
    }
    let id = state.props.get(index)?.id;
    match ask {
        PropAsk::Show(show) => {
            crate::do_state_action(state, &sp_model::ShowAction::Prop { id, show }, Instant::now());
        }
        PropAsk::Edit => {
            // The prop opens in the editor, as a slide of its own.
            state.editing = crate::studio::prop_draft(state, index);
            state.bible_open = false;
            state.leave_words();
        }
        PropAsk::Rename => {
            state.prop_rename = Some((id, state.props[index].name.clone()));
            state.rename_started = true;
        }
        PropAsk::Duplicate => {
            let copy = state.props[index].duplicate();
            state.props.insert(index + 1, copy);
            state.props_changed = true;
            return Some(index + 1);
        }
        PropAsk::AutoClear(choice) => {
            state.props[index].auto_clear = choice;
            state.props_changed = true;
        }
        // At once: Undo puts it back.
        PropAsk::Delete => {
            state.delete_prop(index);
        }
        PropAsk::Move(up) => {
            let to = if up { index.checked_sub(1)? } else { index + 1 };
            if to >= state.props.len() {
                return None;
            }
            state.props.swap(index, to);
            state.props_changed = true;
            return Some(to);
        }
        PropAsk::New => {}
    }
    None
}

/// A Props tab card's menu, behind ⋯ and a right-click.
fn prop_card_menu(ui: &mut egui::Ui) -> Option<PropAsk> {
    let edit = kit::menu_row(ui, None, None, t("dash.prop.edit_in_editor", "Edit in the Editor"))
        .hint(t("dash.prop.open_editor.hint", "Change what this prop shows in the editor."))
        .clicked();
    let duplicate = kit::menu_row(ui, None, None, t("tools.menu.duplicate", "Duplicate"))
        .hint(t("dash.prop.duplicate.hint", "Make a copy of this prop."))
        .clicked();
    kit::menu_line(ui);
    let delete = kit::menu_row(ui, None, None, t("tools.menu.delete", "Delete"))
        .hint(t("dash.prop.delete.hint", "Delete this prop. Undo puts it back."))
        .clicked();
    if edit {
        Some(PropAsk::Edit)
    } else if duplicate {
        Some(PropAsk::Duplicate)
    } else {
        delete.then_some(PropAsk::Delete)
    }
}

fn props_tab(ui: &mut egui::Ui, show: &sp_engine::Show, state: &mut HomeState, thumb: &mut Thumb) {
    let (_, add) = heading(ui, t("right.tab.props", "Props"), Some(t("tools.prop.new", "New prop")));
    kit::under_heading(ui);
    if state.props.is_empty() && !add {
        kit::note(
            ui,
            t(
                "tools.prop.none",
                "No props. A prop stays over the slides until it is taken off, such as a name in a corner.",
            ),
        );
        return;
    }

    ui.spacing_mut().item_spacing.y = kit::CARD_APART;
    let mut asked = None;
    let mut next_open = state.prop_open;
    let select_name = std::mem::take(&mut state.prop_name_focus);
    // What a prop's row holds beside its name: its picture, Show, the ⋯ key and the gaps.
    let taken = PROP_PICTURE.x + prop_key_wide(ui) + 26.0 + 3.0 * 8.0;
    for (index, prop) in state.props.iter_mut().enumerate() {
        let id = prop.id;
        let showing = state.props_live.iter().any(|(live, _)| live.id == id);
        let open = state.prop_open == Some(id);
        let card_id = egui::Id::unique(("prop card", id));
        let card = kit::Card::new(card_id).open(open).lamp(showing.then_some(kit::HOT));
        let (card, above) = name_line(ui, card, taken);
        let shown = card.show(
            ui,
            prop,
            |ui, row, prop| prop_head(ui, row, above, thumb, prop, showing),
            |ui, prop| prop_settings(ui, prop, show, select_name, &mut state.prop_pictures),
        );
        let toggled = shown.toggled();
        let (cut, action) = shown.inner;
        let hint =
            t("dash.prop.card.hint", "Open or close this prop's settings. A double-click opens it in the editor.");
        let head = shown.head.full_name_and_hint(hint, cut.then_some(prop.name.as_str()));
        if numbered_at(ui, &state.numbers, head.rect, index) {
            asked = Some((index, PropAsk::Show(!showing)));
        }
        if let Some(action) = action {
            asked = Some((index, action));
        }
        if toggled {
            next_open = (!open).then_some(id);
            ui.ctx().request_repaint();
            // A pointer click also puts any saved edits to a live prop on screen.
            if showing && clicked_by_pointer(&head) {
                asked = Some((index, PropAsk::Show(true)));
            }
        }
        if let Some(PropFolded { changed, edit }) = shown.fold {
            state.props_changed |= changed;
            if edit {
                asked = Some((index, PropAsk::Edit));
            }
        }
        if head.double_clicked() {
            asked = Some((index, PropAsk::Edit));
        }
        if let Some(action) = kit::context_menu(&head, prop_card_menu).flatten() {
            asked = Some((index, action));
        }
    }
    state.prop_open = next_open;
    if let Some((index, action)) = asked {
        if action == PropAsk::Delete && state.prop_open == Some(state.props[index].id) {
            state.prop_open = None;
        }
        carry_out_prop_ask(state, index, action);
        ui.ctx().request_repaint();
    }

    if add {
        let base = t("tools.prop.default_name", "Prop");
        let name = kit::fresh_name(state.props.iter().map(|prop| prop.name.as_str()), base);
        let prop = crate::props::Prop::new(name);
        state.prop_open = Some(prop.id);
        state.prop_name_focus = true;
        state.props.push(prop);
        state.props_changed = true;
        ui.ctx().request_repaint();
    }
}

/// A prop's picture on its card.
const PROP_PICTURE: egui::Vec2 = vec2(34.0 * 16.0 / 9.0, 34.0);

/// How wide a prop's Show key is: as wide as Hide, whichever it says.
fn prop_key_wide(ui: &egui::Ui) -> f32 {
    kit::word_key_width(ui, &[t("tools.show", "Show"), t("tools.hide", "Hide")])
}

/// A prop's card: its picture, its name with how long it stays under it, Show and the ⋯ key.
/// With the name on a line of its own (`above`, [`card_lines`]) how long it stays is said between
/// the picture and Show, in two rows. Whether the name is cut short, and what was asked.
fn prop_head(
    ui: &mut egui::Ui,
    row: Rect,
    above: bool,
    thumb: &mut Thumb,
    prop: &crate::props::Prop,
    showing: bool,
) -> (bool, Option<PropAsk>) {
    let id = prop.id;
    let (names, keys) = card_lines(row, above);
    let y = keys.center().y;
    let picture = Rect::from_min_size(pos2(row.min.x, y - PROP_PICTURE.y / 2.0), PROP_PICTURE);
    kit::window(ui.painter(), picture, 4.0);
    prop_picture(ui, thumb, picture, 4.0, prop);

    let (show, hide) = (t("tools.show", "Show"), t("tools.hide", "Hide"));
    let wide = prop_key_wide(ui);
    let more = Rect::from_center_size(pos2(row.max.x - 13.0, names.center().y), vec2(26.0, 26.0));
    let after = if above { keys.max.x } else { more.min.x - 8.0 };
    let button = Rect::from_center_size(pos2(after - wide / 2.0, y), vec2(wide, kit::FIELD));
    let left = picture.max.x + 8.0;
    let room = button.min.x - 8.0 - left;
    let words = prop.auto_clear.map_or_else(
        || t("dash.prop.stays", "Stays until taken off").to_owned(),
        |seconds| tf("dash.prop.clears_after", "Clears itself after {seconds}s", &[("seconds", &seconds.to_string())]),
    );
    let sub = fitted(ui, &words, FontId::proportional(12.0), TEXT_FAINT, room, if above { 2 } else { 1 });
    let (name_at, sub_at, name) = if above {
        let name = card_name(ui, &prop.name, name_font(), more.min.x - 8.0 - row.min.x, 1);
        let name_at = pos2(row.min.x, names.center().y - name.size().y / 2.0);
        (name_at, pos2(left, y - sub.size().y / 2.0), name)
    } else {
        let name = card_name(ui, &prop.name, name_font(), room, 1);
        let top = y - (name.size().y + sub.size().y) / 2.0;
        (pos2(left, top), pos2(left, top + name.size().y), name)
    };
    let cut = name.elided;
    ui.painter().galley(name_at, name, TEXT);
    ui.painter().galley(sub_at, sub, TEXT_FAINT);

    let hint = if showing {
        t("tools.prop.hide.hint", "Take this prop off the screens")
    } else {
        t("tools.prop.show.hint", "Show this prop over the slides on the audience screens")
    };
    let toggle = kit::word_key(
        ui,
        button,
        egui::Id::unique(("prop show", id)),
        if showing { hide } else { show },
        showing,
        true,
    )
    .hint(hint);
    let more = more_key(ui, more, egui::Id::unique(("prop more", id)));
    let menu = kit::menu(&more, prop_card_menu).flatten();
    (cut, if clicked_by_pointer(&toggle) { Some(PropAsk::Show(!showing)) } else { menu })
}

/// What a prop's fold did: whether a setting changed, whether the editor was asked for, and
/// what the prop showed before a picture was chosen for it (for Undo).
struct PropFolded {
    changed: bool,
    edit: bool,
}

/// The fold keeps each setting as it is left.
fn prop_settings(
    ui: &mut egui::Ui,
    prop: &mut crate::props::Prop,
    show: &sp_engine::Show,
    select_name: bool,
    pictures: &mut crate::placing::PropPictures,
) -> PropFolded {
    let id = prop.id;
    let mut changed = false;
    kit::fold_row(ui, t("dialogs.new.name", "Name"), |ui, rect| {
        let field = egui::Id::unique(("prop name", id));
        if select_name {
            kit::select_all(ui, field, &prop.name);
        }
        let edited = kit::edit_field(ui, rect, field, &prop.name, "");
        edited.response.hint(t("dash.prop.name.hint", "This prop's name in the list."));
        if let Some(name) = edited.kept {
            prop.name = name;
            changed = true;
        }
    });
    let edit = kit::fold_row(ui, t("dash.prop.design", "Design"), |ui, rect| {
        kit::word_key(
            ui,
            rect,
            egui::Id::unique(("prop open editor", id)),
            t("dash.prop.open_editor", "Open in the editor"),
            false,
            true,
        )
        .hint(t("dash.prop.open_editor.hint", "Change what this prop shows in the editor."))
        .clicked()
    });
    kit::fold_row(ui, t("dash.prop.picture", "Picture"), |ui, rect| {
        prop_picture_choice(ui, rect, prop, show.media(), pictures);
    });

    let on = prop.auto_clear.is_some();
    let about = if on {
        t("dash.prop.clears.on", "After these seconds")
    } else {
        t("dash.prop.clears.off", "Stays until you hide it")
    };
    let (keys, chosen, field) = kit::fold_switch_with_field(
        ui,
        egui::Id::unique(("prop clears", id)),
        t("dash.prop.clears", "Clears itself"),
        about,
        on,
        on.then_some(46.0),
    );
    for key in keys {
        key.hint(t("dash.prop.clears.hint", "Choose whether the prop clears itself after a time."));
    }
    if let (Some(seconds), Some(rect)) = (prop.auto_clear, field) {
        let edited = kit::EditField::new(egui::Id::unique(("prop seconds", id)), &seconds.to_string())
            .fixed_width()
            .centred()
            .show(ui, rect);
        edited.response.hint(t("dash.prop.seconds.hint", "How many seconds the prop stays on screen."));
        if let Some(kept) = edited.kept
            && let Ok(seconds) = kept.parse::<u32>()
            && seconds > 0
        {
            prop.auto_clear = Some(seconds);
            changed = true;
        }
    }
    if let Some(on) = chosen {
        prop.auto_clear = on.then_some(30);
        changed = true;
    }
    if changed {
        ui.ctx().request_repaint();
    }
    PropFolded { changed, edit }
}

/// The prop's Picture: a choice whose menu lists the media's pictures, the one it shows ticked.
/// A picture chosen is asked for in `asks`, and becomes all the prop shows once it is in the
/// library (`App::handle_prop_pictures`). Which one to tick is worked out once each time the menu
/// opens; where that takes the pictures' contents ([`Shown::OneOf`]) it is asked for there too,
/// and ticked when the answer comes.
fn prop_picture_choice(
    ui: &mut egui::Ui,
    rect: Rect,
    prop: &crate::props::Prop,
    media: &[sp_model::MediaItem],
    asks: &mut crate::placing::PropPictures,
) {
    let coming = asks.coming.get(&prop.id).map(|name| crate::placing::coming(name));
    let words = coming
        .as_deref()
        .or_else(|| prop_picture_name(prop))
        .unwrap_or_else(|| t("dash.prop.made_in_editor", "Made in the editor"));
    let hint = t("dash.prop.picture.hint", "The picture this prop shows.");
    let field = egui::Id::unique(("prop picture field", prop.id));
    let choice = kit::choice(ui, rect, field, words, kit::ChoiceLook::Window).hint(hint);
    let ticked = field.with("ticked");
    let shown = kit::menu(&choice, |ui| {
        let mut pictures = media.iter().filter(|item| !crate::media::is_video(&item.path)).peekable();
        if pictures.peek().is_none() {
            let words = t("dash.prop.picture.none", "No pictures in the media yet");
            ui.scope(|ui| {
                ui.disable();
                kit::menu_row(ui, Some(false), None, words).reason(words);
            });
            return None;
        }
        let shows = ui.data(|data| data.get_temp::<Shown>(ticked)).unwrap_or_else(|| {
            let found = prop_picture_item(prop, pictures.clone());
            if let Shown::OneOf(stored, among) = &found {
                asks.told = None;
                asks.to_tell = Some((stored.clone(), among.clone()));
            }
            ui.data_mut(|data| data.insert_temp(ticked, found.clone()));
            found
        });
        let selected = match &shows {
            Shown::Item(item) => *item,
            Shown::OneOf(stored, _) => {
                asks.told.as_ref().filter(|(told, _)| told == stored).and_then(|(_, item)| *item)
            }
        };
        let mut picked = None;
        for item in pictures {
            let label = crate::media::label(&item.name, media);
            if kit::menu_row(ui, Some(selected == Some(item.id)), None, &label).hint(hint).clicked() {
                picked = Some(item.id);
            }
        }
        picked
    });
    let picked = shown.flatten();
    if shown.is_none() || picked.is_some() {
        ui.data_mut(|data| data.remove::<Shown>(ticked));
    }
    if let Some(item) = picked {
        asks.chosen = Some((prop.id, item));
        ui.ctx().request_repaint();
    }
}

/// Which media item a prop's picture came from, as far as names tell.
#[derive(Clone, Debug, PartialEq)]
enum Shown {
    /// This one, or none of them.
    Item(Option<sp_model::Uuid>),
    /// One of these, which have the same name: the one with the contents of the prop's file.
    OneOf(std::path::PathBuf, Vec<(sp_model::Uuid, std::path::PathBuf)>),
}

/// The media item the prop's picture came from, among `pictures`: the same file, or (for a
/// picture imported into a copy of its own) the item of its source's name, told from another
/// of that name by its contents.
fn prop_picture_item<'a>(
    prop: &crate::props::Prop,
    pictures: impl Iterator<Item = &'a sp_model::MediaItem> + Clone,
) -> Shown {
    let Some((file, _)) = prop_picture_file(prop) else { return Shown::Item(None) };
    let stored = crate::images::resolve(file);
    if let Some(item) = pictures.clone().find(|item| stored.as_ref() == Some(&item.path)) {
        return Shown::Item(Some(item.id));
    }
    // Imported pictures have a copy of their own. The source name identifies the bin's item,
    // with a contents comparison if two folders supplied files with that name.
    let Some(name) = prop_picture_name(prop) else { return Shown::Item(None) };
    let matches_name = |item: &&sp_model::MediaItem| {
        item.name == name || item.path.file_name().and_then(|file| file.to_str()) == Some(name)
    };
    let named: Vec<_> = pictures.filter(matches_name).map(|item| (item.id, item.path.clone())).collect();
    match (named.as_slice(), stored) {
        ([], _) => Shown::Item(None),
        ([(only, _)], _) => Shown::Item(Some(*only)),
        (_, Some(stored)) => Shown::OneOf(stored, named),
        (_, None) => Shown::Item(None),
    }
}

fn prop_picture_file(prop: &crate::props::Prop) -> Option<(&str, Option<&str>)> {
    let [object] = prop.slide.objects.as_slice() else { return None };
    let sp_model::ObjectKind::Image { file, file_name, .. } = &object.kind else { return None };
    if object.hidden || crate::media::is_video(std::path::Path::new(file)) {
        return None;
    }
    Some((file, file_name.as_deref()))
}

fn prop_picture_name(prop: &crate::props::Prop) -> Option<&str> {
    let (file, file_name) = prop_picture_file(prop)?;
    file_name.filter(|name| !name.is_empty()).or_else(|| std::path::Path::new(file).file_name()?.to_str())
}

/// The songs an action can name, each with its key: those in the library, in order.
fn listed_songs<'a>(
    show: &'a sp_engine::Show,
    state: &'a HomeState,
    hidden: [usize; 4],
) -> impl Iterator<Item = (&'a str, &'a sp_model::Presentation)> {
    state
        .song_keys
        .iter()
        .enumerate()
        .filter(move |(index, _)| !hidden.contains(index) && !state.removed_songs.contains(index))
        .filter_map(|(index, key)| Some((key.as_str(), &**show.presentations().get(index)?)))
}

/// An action in words. Songs and pictures are looked up only for the actions that name one, so
/// the Macros tab doesn't copy the whole library on every frame.
pub fn describe_action(show: &sp_engine::Show, state: &HomeState, action: &sp_model::ShowAction) -> String {
    step_words(show, state, action).0
}

/// An action in words, and whether what it names (a song, a message, a prop, a timer, a picture,
/// a media playlist or a theme version) has gone.
fn step_words(show: &sp_engine::Show, state: &HomeState, action: &sp_model::ShowAction) -> (String, bool) {
    let gone = std::cell::Cell::new(false);
    let found = |name: Option<String>| {
        gone.set(gone.get() || name.is_none());
        name
    };
    let words = crate::macros::said(
        action,
        |id| found(state.messages.iter().find(|m| m.id == id).map(|m| m.name.clone())),
        |id| found(state.props.iter().find(|p| p.id == id).map(|p| p.name.clone())),
        |id| found(state.timers.iter().find(|t| t.id == id).map(|t| t.name.clone())),
        |_| found(crate::macros::step_song_title(show, state, action)),
        |id| found(show.media().iter().find(|item| item.id == id).map(|item| item.name.clone())),
        |id| found(state.media_playlists.iter().find(|p| p.id == id).map(|p| p.name.clone())),
        |id| found(state.versions.iter().find(|v| v.id == id).map(|v| v.name.clone())),
    );
    (words, gone.get())
}

/// The groups of steps a macro or a slide can do, in the order their menus list them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StepGroup {
    Clear,
    Messages,
    Props,
    Timers,
    Audience,
    Song,
    Media,
    Announcements,
    Version,
    CanvaSync,
}

impl StepGroup {
    const ALL: [StepGroup; 10] = [
        StepGroup::Clear,
        StepGroup::Messages,
        StepGroup::Props,
        StepGroup::Timers,
        StepGroup::Audience,
        StepGroup::Song,
        StepGroup::Media,
        StepGroup::Announcements,
        StepGroup::Version,
        StepGroup::CanvaSync,
    ];

    /// The group a step is in.
    fn of(step: &sp_model::ShowAction) -> StepGroup {
        use sp_model::ShowAction;
        match step {
            ShowAction::Clear { .. } => StepGroup::Clear,
            ShowAction::Message { .. } => StepGroup::Messages,
            ShowAction::Prop { .. } => StepGroup::Props,
            ShowAction::Timer { .. } => StepGroup::Timers,
            ShowAction::Audience { .. } => StepGroup::Audience,
            ShowAction::Song { .. } => StepGroup::Song,
            ShowAction::Media { .. } => StepGroup::Media,
            ShowAction::Announce { .. } => StepGroup::Announcements,
            ShowAction::Version { .. } => StepGroup::Version,
            ShowAction::CanvaSync => StepGroup::CanvaSync,
        }
    }

    fn title(self) -> &'static str {
        match self {
            StepGroup::Clear => t("tools.steps.clear", "Clear"),
            StepGroup::Messages => t("right.tab.messages", "Messages"),
            StepGroup::Props => t("right.tab.props", "Props"),
            StepGroup::Timers => t("right.tab.timers", "Timers"),
            StepGroup::Audience => t("tools.steps.audience", "Audience Screens"),
            StepGroup::Song => t("tools.steps.song", "Go to a Presentation"),
            StepGroup::Media => t("tools.steps.media", "Show a Picture or Video"),
            StepGroup::Announcements => t("tools.steps.announcements", "Announcements"),
            StepGroup::Version => t("tools.steps.version", "Theme Version"),
            StepGroup::CanvaSync => t("tools.step.canva", "Sync from Canva"),
        }
    }
}

/// A button in a menu that opens `contents` beside it, marked as chosen when `marked`. Returns
/// what `contents` returned, while it is open.
fn submenu<R>(ui: &mut egui::Ui, marked: bool, title: &str, contents: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    use egui::containers::menu::SubMenuButton;
    let button = egui::Button::selectable(marked, title).right_text(SubMenuButton::arrow_atom(None));
    SubMenuButton::from_button(button).ui(ui, contents).1.map(|shown| shown.inner)
}

/// A small heading at the top of a menu, in faint capitals, in a row as tall as a control. The
/// row is taken whole, so a list that scrolls (the inspector's Shows menu) counts it as tall as
/// it is drawn and its last line is never cut off.
pub(crate) fn menu_heading(ui: &mut egui::Ui, words: &str) {
    let indent = ui.spacing().button_padding.x;
    let said = words.to_uppercase();
    let words = egui::RichText::new(said.as_str()).font(fixed_semibold(9.5)).extra_letter_spacing(0.7);
    let galley = egui::WidgetText::from(words.color(TEXT_FAINT)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    let size = vec2(indent + galley.size().x, galley.size().y.max(ui.spacing().interact_size.y));
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let at = pos2(rect.min.x + indent, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, TEXT_FAINT);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &said));
}

/// The steps of one group, each a button, the one `current` is marked; Announcements has a
/// menu for each kind of thing it plays. Returns the one chosen.
fn group_steps(
    ui: &mut egui::Ui,
    show: &sp_engine::Show,
    state: &HomeState,
    group: StepGroup,
    current: Option<&sp_model::ShowAction>,
) -> Option<sp_model::ShowAction> {
    use sp_model::{Announced, ClearWhat, ShowAction, TimerDo};
    let mut chosen = None;
    let mut offer = |ui: &mut egui::Ui, words: &str, step: ShowAction| {
        if ui.add(egui::Button::selectable(current == Some(&step), words)).clicked() {
            chosen = Some(step);
        }
    };
    let hidden = state.bible.places();
    match group {
        StepGroup::Clear => {
            for what in ClearWhat::ALL {
                offer(ui, crate::macros::clear_words(what), ShowAction::Clear { what });
            }
        }
        StepGroup::Messages => {
            if state.messages.is_empty() {
                ui.label(t("tools.steps.no_messages", "No messages yet"));
            }
            for message in &state.messages {
                for show in [true, false] {
                    let words = if show {
                        tf("tools.steps.show_named", "Show {name}", &[("name", &message.name)])
                    } else {
                        tf("tools.steps.hide_named", "Hide {name}", &[("name", &message.name)])
                    };
                    offer(ui, &words, ShowAction::Message { id: message.id, show });
                }
            }
        }
        StepGroup::Props => {
            if state.props.is_empty() {
                ui.label(t("tools.steps.no_props", "No props yet"));
            }
            for prop in &state.props {
                for show in [true, false] {
                    let words = if show {
                        tf("tools.steps.show_named", "Show {name}", &[("name", &prop.name)])
                    } else {
                        tf("tools.steps.hide_named", "Hide {name}", &[("name", &prop.name)])
                    };
                    offer(ui, &words, ShowAction::Prop { id: prop.id, show });
                }
            }
        }
        StepGroup::Timers => {
            if state.timers.is_empty() {
                ui.label(t("tools.steps.no_timers", "No timers yet"));
            }
            for timer in &state.timers {
                for act in TimerDo::ALL {
                    let template = match act {
                        TimerDo::Start => t("tools.steps.timer_start", "Start {name}"),
                        TimerDo::Stop => t("tools.steps.timer_stop", "Stop {name}"),
                        TimerDo::Reset => t("tools.steps.timer_reset", "Reset {name}"),
                    };
                    let words = crate::i18n::fill(template, &[("name", &timer.name)]);
                    offer(ui, &words, ShowAction::Timer { id: timer.id, act });
                }
            }
        }
        StepGroup::Audience => {
            for on in [true, false] {
                let words = if on { t("tools.steps.audience_on", "On") } else { t("tools.steps.audience_off", "Off") };
                offer(ui, words, ShowAction::Audience { on });
            }
        }
        StepGroup::Song => {
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for (key, song) in listed_songs(show, state, hidden) {
                    offer(ui, song.title.as_str(), ShowAction::Song { key: key.to_owned() });
                }
            });
        }
        StepGroup::Media => {
            if show.media().is_empty() {
                ui.label(t("tools.steps.no_media", "No pictures or videos in the media bin yet"));
            }
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for item in show.media() {
                    offer(ui, item.name.as_str(), ShowAction::Media { id: item.id });
                }
            });
        }
        // Something that goes round on the Announcements layer: a media playlist, a picture or
        // a video, or a song.
        StepGroup::Announcements => {
            let playing = match current {
                Some(ShowAction::Announce { what }) => Some(what),
                _ => None,
            };
            let announce = |what| ShowAction::Announce { what };
            let marked = matches!(playing, Some(Announced::MediaPlaylist { .. }));
            submenu(ui, marked, t("tools.steps.media_playlist", "Media Playlist"), |ui| {
                if state.media_playlists.is_empty() {
                    ui.label(t("tools.steps.no_media_playlists", "No media playlists yet"));
                }
                for playlist in &state.media_playlists {
                    offer(ui, playlist.name.as_str(), announce(Announced::MediaPlaylist { id: playlist.id }));
                }
            });
            let marked = matches!(playing, Some(Announced::Media { .. }));
            submenu(ui, marked, t("tools.steps.picture_or_video", "Picture or Video"), |ui| {
                if show.media().is_empty() {
                    ui.label(t("tools.steps.no_media", "No pictures or videos in the media bin yet"));
                }
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for item in show.media() {
                        offer(ui, item.name.as_str(), announce(Announced::Media { id: item.id }));
                    }
                });
            });
            let marked = matches!(playing, Some(Announced::Song { .. }));
            submenu(ui, marked, t("tools.steps.announce_song", "Presentation"), |ui| {
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (key, song) in listed_songs(show, state, hidden) {
                        offer(ui, song.title.as_str(), announce(Announced::Song { key: key.to_owned() }));
                    }
                });
            });
        }
        // A theme version on every screen whose theme has it, kept or not, or the usual look.
        StepGroup::Version => {
            if state.versions.is_empty() {
                ui.label(t("tools.steps.no_versions", "No versions yet: add one in Edit \u{203a} Themes"));
            }
            for version in &state.versions {
                for keep in [false, true] {
                    let step = ShowAction::Version { id: Some(version.id), keep };
                    offer(ui, &describe_action(show, state, &step), step);
                }
            }
            let usual = ShowAction::Version { id: None, keep: false };
            offer(ui, &describe_action(show, state, &usual), usual);
        }
        StepGroup::CanvaSync => {
            let hint = t(
                "tools.steps.canva.hint",
                "Fetch a fresh announcements video (Settings \u{203a} Integrations \u{203a} Canva Sync)",
            );
            let marked = current == Some(&ShowAction::CanvaSync);
            if ui.add(egui::Button::selectable(marked, group.title())).hint(hint).clicked() {
                chosen = Some(ShowAction::CanvaSync);
            }
        }
    }
    chosen
}

/// Every step a macro or a slide can do, in groups (Clear, Messages, Props, Timers, Audience
/// Screens, Go to a Presentation, Show a Picture or Video, Announcements, Theme Version), each opening
/// its steps, and Sync from Canva on its own. The one menu that adds a step, changes one, and
/// adds a slide's action, so they never drift apart. `current` is the step being changed: its
/// group and its step are marked. Returns the one chosen.
fn step_groups(
    ui: &mut egui::Ui,
    show: &sp_engine::Show,
    state: &HomeState,
    current: Option<&sp_model::ShowAction>,
) -> Option<sp_model::ShowAction> {
    let own = current.map(StepGroup::of);
    let mut chosen = None;
    for group in StepGroup::ALL {
        let step = if group == StepGroup::CanvaSync {
            group_steps(ui, show, state, group, current)
        } else {
            submenu(ui, own == Some(group), group.title(), |ui| group_steps(ui, show, state, group, current)).flatten()
        };
        chosen = chosen.or(step);
    }
    chosen
}

/// A macro step's menu under the heading "Change this step to", with `current` that step.
/// Returns the step chosen.
fn step_menu(
    ui: &mut egui::Ui,
    show: &sp_engine::Show,
    state: &HomeState,
    heading: &str,
    current: Option<&sp_model::ShowAction>,
) -> Option<sp_model::ShowAction> {
    menu_heading(ui, heading);
    step_groups(ui, show, state, current)
}

/// A slide's Add Action menu: every step it can do, in their groups. Returns the one chosen.
pub fn add_action_menu(ui: &mut egui::Ui, show: &sp_engine::Show, state: &HomeState) -> Option<sp_model::ShowAction> {
    step_groups(ui, show, state, None)
}

/// Something asked of a macro from its card.
enum MacroAsk {
    Run,
    Color(sp_model::Rgba),
    Startup,
    Add(sp_model::ShowAction),
    /// The step at a place does this instead.
    Change(usize, sp_model::ShowAction),
    /// The step at a place goes to another (both counting from 0).
    Move(usize, usize),
    Remove(usize),
    Duplicate,
    Delete,
}

/// A macro's menu, behind its ⋯ and a right-click on its card.
fn macro_menu(ui: &mut egui::Ui, made: &crate::macros::Macro) -> Option<MacroAsk> {
    let startup = kit::menu_row(
        ui,
        Some(made.on_startup),
        None,
        t("tools.macro.run_at_start.menu", "Run When SoftPresenter Opens"),
    )
    .hint(t("tools.macro.run_at_start.hint", "Run this macro's steps as SoftPresenter opens"))
    .clicked();
    kit::menu_line(ui);
    let duplicate = kit::menu_row(ui, None, None, t("tools.menu.duplicate", "Duplicate"))
        .hint(t("dash.macro.duplicate.hint", "Make a copy of this macro."))
        .clicked();
    kit::menu_line(ui);
    let delete = kit::menu_row(ui, None, None, t("tools.menu.delete", "Delete"))
        .hint(t("dash.macro.delete.hint", "Delete this macro. Undo puts it back."))
        .clicked();
    if startup {
        Some(MacroAsk::Startup)
    } else if duplicate {
        Some(MacroAsk::Duplicate)
    } else {
        delete.then_some(MacroAsk::Delete)
    }
}

/// Testing aid: SOFTPRESENTER_MACRO_STEPS opens the first macro's steps (`open`), and with them
/// the menu of its step N (`menu=N`), or presses on its step N and holds it over the lower half
/// of step M (`drag=N>M`, see `steps_aid_events`), for pictures of each. Steps count from 1.
#[derive(Clone, Copy)]
enum StepsAid {
    Open,
    Menu(usize),
    Drag(usize, usize),
}

fn steps_aid() -> Option<StepsAid> {
    static ASKED: std::sync::OnceLock<Option<StepsAid>> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = crate::testing_aids::var("SOFTPRESENTER_MACRO_STEPS")?;
        match asked.split_once('=') {
            None if asked == "open" => Some(StepsAid::Open),
            Some(("menu", step)) => Some(StepsAid::Menu(step.parse().ok()?)),
            Some(("drag", steps)) => {
                let (from, to) = steps.split_once('>')?;
                Some(StepsAid::Drag(from.parse().ok()?, to.parse().ok()?))
            }
            _ => {
                eprintln!("SOFTPRESENTER_MACRO_STEPS: say open, menu=N or drag=N>M");
                None
            }
        }
    })
}

/// Where the first macro's steps were drawn last, for `steps_aid_events`.
fn steps_aid_rows() -> egui::Id {
    egui::Id::unique("macro steps aid rows")
}

/// Testing aid: the pointer's events for this frame of SOFTPRESENTER_MACRO_STEPS=drag=N>M, once
/// the steps have been drawn for a moment: a press on step N carried to the lower half of step
/// M and held there. The window's own pointer is moved, not the mouse. It goes a step a frame,
/// so it is for a capture run (`--capture-home`).
pub fn steps_aid_events(ctx: &egui::Context) -> Vec<egui::Event> {
    /// Frames the steps are left to settle after they are first drawn.
    const SETTLE: u32 = 10;
    static STEP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let Some(StepsAid::Drag(from, to)) = steps_aid() else { return Vec::new() };
    let rows: Option<Vec<Rect>> = ctx.data(|data| data.get_temp(steps_aid_rows()));
    let place = |rows: &[Rect], step: usize| rows.get(step.checked_sub(1)?).copied();
    let Some((from, to)) = rows.and_then(|rows| Some((place(&rows, from)?, place(&rows, to)?))) else {
        ctx.request_repaint();
        return Vec::new();
    };
    let step = STEP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    ctx.request_repaint();
    if step < SETTLE {
        return Vec::new();
    }
    let to = to.center() + vec2(0.0, to.height() / 4.0);
    crate::home::pointer_drag(step - SETTLE, from.center(), to, false).unwrap_or_default()
}

fn macros_tab(ui: &mut egui::Ui, show: &sp_engine::Show, state: &mut HomeState) {
    // Testing aid: SOFTPRESENTER_MACRO_STEPS opens the first macro's steps, once.
    static AID_OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if steps_aid().is_some() && !state.macros.is_empty() && !AID_OPENED.swap(true, std::sync::atomic::Ordering::Relaxed)
    {
        state.macro_open = state.macros.first().map(|made| made.id);
    }
    let (_, add) = heading(ui, t("right.tab.macros", "Macros"), Some(t("tools.macro.new", "New macro")));
    kit::under_heading(ui);
    if state.macros.is_empty() && !add {
        kit::note(
            ui,
            t(
                "tools.macro.none",
                "No macros. A macro does several things at once, such as clearing the screen and starting a timer.",
            ),
        );
        return;
    }

    ui.spacing_mut().item_spacing.y = kit::CARD_APART;
    let mut asked = None;
    let mut next_open = state.macro_open;
    let select_name = std::mem::take(&mut state.macro_name_focus);
    let run_word = t("tools.macro.run", "Run");
    let run_width = kit::word_key_width(ui, &[run_word]);
    for index in 0..state.macros.len() {
        let made = &state.macros[index];
        let id = made.id;
        let open = state.macro_open == Some(id);
        let card_id = egui::Id::unique(("macro card", id));
        let steps: Vec<_> = made.actions.iter().map(|action| step_words(show, state, action)).collect();
        let shown = kit::Card::new(card_id).open(open).lamp(Some(crate::home::color32(made.color))).show_with_underlay(
            ui,
            &mut (),
            |ui, row, ()| {
                let (run, _) = macro_keys(row, run_width);
                carry_card(
                    ui,
                    row.with_max_x(run.min.x - 8.0),
                    egui::Id::unique(("macro carried", id)),
                    crate::home::CardDrag::Macro(id),
                    &made.name,
                );
            },
            |ui, row, ()| macro_head(ui, row, state, made, run_word, run_width),
            |ui, ()| {
                let (name, colour) = macro_name_and_colour(ui, made, select_name);
                let steps = macro_steps(ui, show, state, made, &steps, index == 0);
                (name, steps.or(colour))
            },
        );
        if shown.toggled() {
            next_open = (!open).then_some(id);
            ui.ctx().request_repaint();
        }
        let summary = if steps.is_empty() {
            t("tools.macro.no_steps", "No steps yet").to_owned()
        } else {
            steps.iter().map(|(words, _)| words.as_str()).collect::<Vec<_>>().join("\n")
        };
        let (cut, action) = shown.inner;
        let hint = t(
            "dash.macro.card.hint",
            "Open or close this macro's settings. Dragged onto a slide, it runs when that slide goes on screen.",
        );
        let head = shown
            .head
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .full_name_and_hint(hint, cut.then_some(made.name.as_str()))
            .status(summary);
        if numbered_at(ui, &state.numbers, head.rect, index) {
            asked = Some((index, MacroAsk::Run));
        }
        if let Some(action) = action {
            asked = Some((index, action));
        }
        if let Some(action) = kit::context_menu(&head, |ui| macro_menu(ui, made)).flatten() {
            asked = Some((index, action));
        }
        if let Some((name, action)) = shown.fold {
            if let Some(name) = name {
                state.macros[index].name = name;
                state.macros_changed = true;
            }
            if let Some(action) = action {
                asked = Some((index, action));
            }
        }
    }
    state.macro_open = next_open;
    if let Some((index, ask)) = asked {
        state.macros_changed |= !matches!(ask, MacroAsk::Run);
        match ask {
            MacroAsk::Run => state.run_later(state.macros[index].actions.clone(), false),
            MacroAsk::Color(color) => state.macros[index].color = color,
            MacroAsk::Startup => state.macros[index].on_startup = !state.macros[index].on_startup,
            MacroAsk::Add(action) => state.macros[index].actions.push(action),
            MacroAsk::Change(at, step) => {
                state.macros[index].replace_step(at, step);
            }
            MacroAsk::Move(from, to) => {
                state.macros[index].move_step(from, to);
            }
            MacroAsk::Remove(at) => {
                state.macros[index].actions.remove(at);
            }
            MacroAsk::Duplicate => {
                let copy = state.macros[index].duplicate();
                state.macros.insert(index + 1, copy);
            }
            // At once: Undo puts it back.
            MacroAsk::Delete => {
                state.delete_macro(index);
            }
        }
        ui.ctx().request_repaint();
    }
    if add {
        let base = t("tools.macro.default_name", "Macro");
        let name = kit::fresh_name(state.macros.iter().map(|made| made.name.as_str()), base);
        let made = crate::macros::Macro::new(name);
        state.macro_open = Some(made.id);
        state.macro_name_focus = true;
        state.macros.push(made);
        state.macros_changed = true;
        ui.ctx().request_repaint();
    }
}

fn macro_keys(row: Rect, run_width: f32) -> (Rect, Rect) {
    let more = Rect::from_center_size(pos2(row.max.x - 13.0, row.center().y), vec2(26.0, 26.0));
    let run =
        Rect::from_center_size(pos2(more.min.x - 6.0 - run_width / 2.0, row.center().y), vec2(run_width, kit::FIELD));
    (run, more)
}

/// A macro's card: its name with the key that runs it, how many steps it has, and its keys. Whether
/// the name is cut short, and what was asked.
fn macro_head(
    ui: &mut egui::Ui,
    row: Rect,
    state: &HomeState,
    made: &crate::macros::Macro,
    run_word: &str,
    run_width: f32,
) -> (bool, Option<MacroAsk>) {
    let (run, more) = macro_keys(row, run_width);
    let text_width = run.min.x - 8.0 - row.min.x;
    // The key that runs it (Settings › Keys), beside its name.
    let runs = KeyAction::RunMacro(made.id);
    let key = crate::keys::action_tag(state, runs);
    let key_wide = key.as_ref().map_or(0.0, |key| crate::keys::tag_width(ui.painter(), key) + KEY_TAG_GAP);
    let name = card_name(ui, &made.name, name_font(), text_width - key_wide, 1);
    let cut = name.elided;
    let steps = tn("tools.macro.steps", made.actions.len() as u64, "{n} step", "{n} steps", &[]);
    let said = if made.on_startup {
        tf("tools.macro.steps.at_start", "{steps} \u{b7} when SoftPresenter opens", &[("steps", &steps)])
    } else {
        steps
    };
    let sub = fitted(ui, &said, FontId::proportional(12.0), TEXT_FAINT, text_width, 1);
    let top = row.center().y - (name.size().y + sub.size().y) / 2.0;
    let below_name = top + name.size().y;
    if let Some(key) = &key {
        let right = row.min.x + name.size().x + key_wide;
        crate::keys::tag(ui.painter(), right, top + name.size().y / 2.0, key);
    }
    ui.painter().galley(pos2(row.min.x, top), name, TEXT);
    ui.painter().galley(pos2(row.min.x, below_name), sub, TEXT_FAINT);

    let id = made.id;
    let run = kit::word_key(ui, run, egui::Id::unique(("macro run", id)), run_word, false, true)
        .hint(crate::keys::action_hint(&state.keys, t("tools.macro.run.hint", "Run this macro now"), runs));
    let more = more_key(ui, more, egui::Id::unique(("macro more", id)));
    let menu = kit::menu(&more, |ui| macro_menu(ui, made)).flatten();
    (cut, if clicked_by_pointer(&run) { Some(MacroAsk::Run) } else { menu })
}

fn macro_name_and_colour(
    ui: &mut egui::Ui,
    made: &crate::macros::Macro,
    select_name: bool,
) -> (Option<String>, Option<MacroAsk>) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), kit::FIELD), Sense::hover());
    let name_id = egui::Id::unique(("macro name", made.id));
    if select_name {
        kit::select_all(ui, name_id, &made.name);
    }
    let name = kit::edit_field(ui, row.with_max_x(row.max.x - 34.0), name_id, &made.name, "");
    name.response.hint(t("dash.macro.name.hint", "This macro's name in the list."));

    let key = Rect::from_min_max(pos2(row.max.x - kit::FIELD, row.min.y), row.max);
    let (colour, face) = kit::key(ui, key, egui::Id::unique(("macro colour", made.id)), &kit::Key::small());
    let colour = colour.hint(t("dash.macro.colour.hint", "This macro's colour"));
    ui.painter().circle_filled(face.center(), 6.0, crate::home::color32(made.color));
    let chosen = kit::menu(&colour, |ui| {
        let mut chosen = None;
        for ((key, english), colour) in crate::macros::COLORS {
            let in_use = made.color == colour;
            let words = t(key, english);
            if kit::menu_row(ui, Some(in_use), Some(crate::home::color32(colour)), words)
                .hint(tf("dash.macro.colour.choose", "Give this macro the colour {colour}.", &[("colour", words)]))
                .clicked()
                && !in_use
            {
                chosen = Some(MacroAsk::Color(colour));
            }
        }
        chosen
    })
    .flatten();
    (name.kept, chosen)
}

fn macro_steps(
    ui: &mut egui::Ui,
    show: &sp_engine::Show,
    state: &HomeState,
    made: &crate::macros::Macro,
    steps: &[(String, bool)],
    first: bool,
) -> Option<MacroAsk> {
    let id = made.id;
    let mut asked = None;
    let mut rows = Vec::with_capacity(steps.len());
    let (mut dragging, mut dropped) = (None, None);
    for (at, (words, gone)) in steps.iter().enumerate() {
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), kit::FIELD), Sense::hover());
        rows.push(line);
        let remove = Rect::from_center_size(pos2(line.max.x - 13.0, line.center().y), vec2(26.0, 26.0));
        let field = Rect::from_min_max(pos2(line.min.x + 18.0, line.min.y), pos2(remove.min.x - 6.0, line.max.y));
        let ink = if *gone { crate::studio::CARE } else { TEXT };
        let response = kit::choice(
            ui,
            field,
            egui::Id::unique(("macro step", id, at)),
            words,
            kit::ChoiceLook::DraggableWindow { reach: line, ink },
        );
        ui.painter().text(
            pos2(line.min.x, line.center().y),
            Align2::LEFT_CENTER,
            crate::i18n::count(at as u64 + 1),
            fixed(12.0),
            TEXT_FAINT,
        );
        if response.dragged() {
            dragging = Some(at);
        }
        if crate::studio::drag_let_go(&response) {
            dropped = Some(at);
        }
        let response = if *gone {
            response.greyed(t("tools.macro.step_gone.hint", "What this step names has gone: click to choose another"))
        } else {
            response.hint(t("tools.macro.step.hint", "Click to change this step; drag it to another place"))
        };
        // Testing aid: SOFTPRESENTER_MACRO_STEPS=menu=N opens step N's menu once it is visible.
        static AID_MENU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if first
            && matches!(steps_aid(), Some(StepsAid::Menu(step)) if step == at + 1)
            && ui.clip_rect().contains(field.center())
            && !AID_MENU.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&response));
        }
        let current = &made.actions[at];
        let opened = response.clicked() || response.secondary_clicked();
        egui::Popup::menu(&response)
            .open_memory(opened.then_some(egui::SetOpenCommand::Toggle))
            .anchor(field)
            .frame(kit::menu_frame())
            .show(|ui| {
                let heading = t("tools.macro.change_step", "Change this step to");
                if let Some(step) = step_menu(ui, show, state, heading, Some(current)) {
                    if step != *current {
                        asked = Some(MacroAsk::Change(at, step));
                    }
                    ui.close();
                }
            });
        if quiet_icon(ui, remove, egui::Id::unique(("macro step remove", id, at)), Icon::Close, 11.0, 0.6, None)
            .hint(t("tools.macro.remove_step", "Remove this step"))
            .clicked()
        {
            asked = Some(MacroAsk::Remove(at));
        }
    }
    if first && steps_aid().is_some() {
        ui.data_mut(|data| data.insert_temp(steps_aid_rows(), rows.clone()));
    }
    if let Some(y) = ui.input(|input| input.pointer.interact_pos()).map(|at| at.y) {
        let slot = crate::studio::drop_slot(&rows, y);
        if let Some(from) = dragging {
            crate::studio::paint_rows_moving(ui.painter(), &rows, |at| at == from, slot, kit::PLATE[1]);
            crate::studio::paint_carried(ui.ctx(), &steps[from].0);
        }
        if let Some(from) = dropped {
            let to = if slot > from { slot - 1 } else { slot };
            if to != from {
                asked = Some(MacroAsk::Move(from, to));
            }
        }
    }
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), kit::FIELD), Sense::hover());
    let words = t("dash.macro.add_step", "Add a step");
    let add = kit::word_key(ui, row, egui::Id::unique(("macro add step", id)), words, false, true)
        .hint(t("tools.macro.add_step.hint", "Add a step at the end"));
    egui::Popup::menu(&add)
        .frame(kit::menu_frame())
        .show(|ui| {
            menu_heading(ui, t("tools.macro.add_step.heading", "Add a step"));
            let step = add_action_menu(ui, show, state);
            if step.is_some() {
                ui.close();
            }
            step.map(MacroAsk::Add)
        })
        .and_then(|popup| popup.inner)
        .or(asked)
}

/// A line to drag, for the Audio tab's place in the track and its level, as the design's ranges
/// there: a groove 6 deep, lit as far as the cap and dark beyond, cut in, with a hairline of
/// light under it, and a fader's cap that stands between its ends. Pressed on the groove, the
/// cap goes to the pointer; pressed on the cap, it stays until the pointer moves. One that can't
/// be used (`enabled` false) is seen through at .4 over `ground`, as the design's `:disabled`.
/// The fraction the pointer puts it at, from the press to the frame it is let go in, and its
/// response.
fn drag_line(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    fraction: f32,
    enabled: bool,
    ground: Color32,
) -> (Option<f32>, egui::Response) {
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let response = ui.interact(rect, id, sense);
    let was = fraction.clamp(0.0, 1.0);
    let groove = Rect::from_center_size(rect.center(), vec2(rect.width(), 6.0));
    let cap_at = |fraction| {
        let x = kit::fader_x(groove, fraction, kit::FADER_CAP);
        Rect::from_center_size(pos2(x, groove.center().y), vec2(kit::FADER_CAP, 18.0))
    };
    let at = if enabled {
        kit::fader_pointer(ui, &response, cap_at(was)).map(|x| kit::fader_fraction(rect, x, kit::FADER_CAP))
    } else {
        None
    };
    if enabled && (response.hovered() || response.is_pointer_button_down_on()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let shown = at.unwrap_or(was);
    let opacity = if enabled { 1.0 } else { 0.4 };
    let tone = |colour| kit::seen_through(colour, ground, opacity);
    let painter = ui.painter();
    // On whole pixels, as a browser draws a range's groove.
    let groove = egui::emath::GuiRounding::round_to_pixels(groove, painter.pixels_per_point());
    // The design's `0 1px 0 rgba(255,255,255,.06)`, under the groove's foot.
    painter.rect_filled(groove.translate(vec2(0.0, 1.0)), 3.0, tone(Color32::from_white_alpha(15)));
    painter.rect_filled(groove, 3.0, tone(Color32::from_gray(0x07)));
    let lit = groove.with_max_x(groove.min.x + groove.width() * shown).intersect(painter.clip_rect());
    if lit.is_positive() {
        painter.with_clip_rect(lit).rect_filled(groove, 3.0, tone(TEXT_DIM));
    }
    // Cut in: `inset 0 1px 2px rgba(0,0,0,.9)`.
    kit::groove_shade(painter, groove, 3.0, tone(Color32::from_black_alpha(230)));
    kit::fader_cap(painter, cap_at(shown), &kit::FaderCap::AUDIO.seen_through(ground, opacity));
    (at, response)
}

/// A momentary transport mark, greyed as −15 and +15 are while it has nothing to do.
fn transport_mark(ui: &egui::Ui, rect: Rect, id: egui::Id, icon: Icon, glyph: f32, enabled: bool) -> egui::Response {
    kit::mark_key_enabled(ui, rect, id, icon, glyph, false, enabled)
}

enum TrackAsk {
    Rename,
    Remove,
}

/// A track's menu, behind its ⋯ and a right-click on its row. Showing its file is put in `show_file`.
fn track_menu(ui: &mut egui::Ui, id: sp_model::Uuid, show_file: &mut Option<Place>) -> Option<TrackAsk> {
    let rename = kit::menu_row(ui, None, None, t("tools.menu.rename", "Rename"))
        .hint(t("dash.audio.track.rename.hint", "Rename this track in the playlist"))
        .clicked();
    file_window::row(ui, file_window::Look::Plate { ticks: false }, Some(Place::Track(id)), false, show_file);
    kit::menu_line(ui);
    let remove = kit::menu_row(ui, None, None, t("tools.audio.remove", "Remove"))
        .hint(t("dash.audio.track.remove.hint", "Remove this track from the playlist"))
        .clicked();
    if rename { Some(TrackAsk::Rename) } else { remove.then_some(TrackAsk::Remove) }
}

/// The id of the item being renamed, and whether its text still needs to be selected.
type AudioRename = (sp_model::Uuid, bool);

const AUDIO_PLAYLIST_RENAMING: &str = "audio playlist renaming";
const AUDIO_TRACK_RENAMING: &str = "audio track renaming";

fn audio_name_field(
    ui: &mut egui::Ui,
    rect: Rect,
    renaming_id: egui::Id,
    (id, starting): AudioRename,
    current: &str,
    hint: &str,
) -> Option<String> {
    let field = renaming_id.with(id);
    if starting {
        kit::select_all(ui, field, current);
        ui.data_mut(|data| data.insert_temp(renaming_id, (id, false)));
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let edited = kit::edit_field(&mut child, rect, field, current, "");
    crate::studio::name_typed(&edited.response);
    if starting {
        crate::studio::tool_into_sight(ui, edited.response.rect);
    }
    if edited.response.lost_focus() {
        ui.data_mut(|data| data.remove::<AudioRename>(renaming_id));
    }
    edited.response.hint(hint);
    edited.kept
}

fn audio_heading(ui: &mut egui::Ui) -> bool {
    let (_, add) =
        heading(ui, t("right.tab.audio", "Audio"), Some(t("dash.audio.new_playlist.hint", "New audio playlist")));
    kit::under_heading(ui);
    add
}

enum AudioPlaylistAsk {
    Show(usize),
    Delete,
}

fn audio_playlist_row(ui: &mut egui::Ui, state: &mut HomeState) -> Option<AudioPlaylistAsk> {
    let mut asked = None;
    kit::fold_row(ui, t("dash.audio.playlist", "Playlist"), |ui, row| {
        let more = Rect::from_center_size(pos2(row.max.x - 13.0, row.center().y), vec2(26.0, 26.0));
        let select = row.with_max_x(more.min.x - 6.0);
        let renaming_id = egui::Id::unique(AUDIO_PLAYLIST_RENAMING);
        let playlist = state.audio.shown();
        let id = playlist.id;
        let renaming = ui.data(|data| data.get_temp::<AudioRename>(renaming_id));
        if let Some(renaming) = renaming.filter(|(target, _)| *target == id) {
            // Align the edit window's text with the choice's text.
            let field = select.with_min_x(select.min.x + 1.0).with_max_y(select.max.y - 2.0);
            if let Some(name) = audio_name_field(
                ui,
                field,
                renaming_id,
                renaming,
                &playlist.name,
                t("dash.audio.playlist.rename.hint", "Rename this audio playlist"),
            ) {
                state.audio.shown_mut().name = name;
                state.audio_changed = true;
            }
        } else {
            if renaming.is_some() {
                ui.data_mut(|data| data.remove::<AudioRename>(renaming_id));
            }
            let hint = t("tools.audio.choose_playlist", "Choose an audio playlist");
            let picker = kit::choice(
                ui,
                select,
                egui::Id::unique("audio playlist picker"),
                &playlist.name,
                kit::ChoiceLook::Key,
            )
            .hint(hint);
            kit::menu(&picker, |ui| {
                for (at, other) in state.audio.playlists.iter().enumerate() {
                    if kit::menu_row(ui, Some(other.id == id), None, &other.name).hint(hint).clicked() {
                        asked = Some(AudioPlaylistAsk::Show(at));
                    }
                }
            });
        }
        let more = quiet_icon(ui, more, egui::Id::unique("audio playlist more"), Icon::More, 16.0, 0.6, None)
            .hint(t("tools.more", "More"));
        let many = state.audio.playlists.len() > 1;
        kit::menu(&more, |ui| {
            if kit::menu_row(ui, None, None, t("tools.menu.rename", "Rename"))
                .hint(t("dash.audio.playlist.rename.hint", "Rename this audio playlist"))
                .clicked()
            {
                let id = state.audio.shown().id;
                ui.data_mut(|data| data.insert_temp(renaming_id, (id, true)));
                ui.ctx().request_repaint();
            }
            kit::menu_line(ui);
            let words = format!("{}…", t("tools.menu.delete", "Delete"));
            let delete = ui
                .add_enabled_ui(many, |ui| kit::menu_row(ui, None, None, &words))
                .inner
                .hint(t("dash.audio.playlist.delete.hint", "Delete this audio playlist. Undo puts it back."))
                .reason(t("tools.audio.one_playlist", "There is always one audio playlist"));
            if delete.clicked() {
                asked = Some(AudioPlaylistAsk::Delete);
            }
        });
    });
    asked
}

fn audio_tab(ui: &mut egui::Ui, state: &mut HomeState) {
    use crate::audio::clock;
    use crate::home::AudioRequest;
    let new_playlist = audio_heading(ui);
    let playing = state.audio_playing;
    // The track the player shows: the one playing, or the one ready to play next (the first of
    // the playlist to begin with), kept by the window.
    let ready_id = egui::Id::unique("audio ready");
    let shown_tracks: Vec<sp_model::Uuid> = state.audio.shown().tracks.iter().map(|track| track.id).collect();
    let ready = ui
        .data(|data| data.get_temp::<sp_model::Uuid>(ready_id))
        .filter(|id| shown_tracks.contains(id))
        .or(shown_tracks.first().copied());
    let current = playing.track.or(ready);
    let mut ready_now = current;
    // The playlist the current track is in, and its place there, for Previous and Next (for
    // one taken out while it plays, the place it had).
    let found = current.and_then(|id| state.audio.place_of(id));
    let list: Vec<sp_model::Uuid> =
        found.map_or(shown_tracks.clone(), |(playlist, _)| playlist.tracks.iter().map(|track| track.id).collect());
    let place = found.map(|(_, at)| at);
    let muted_from = state.audio_muted_from.filter(|_| state.audio_volume == 0.0);

    // The player: what plays and how far in, its keys, its level, and how tracks follow on.
    let mut request: Option<AudioRequest> = None;
    let background = ui.painter().add(egui::Shape::Noop);
    // What is under a line that can't be used, seen through it: the plate where it was drawn.
    let plate_id = egui::Id::unique("audio plate");
    let plate_was: Option<Rect> = ui.data(|data| data.get_temp(plate_id));
    let ground_at = |y: f32| {
        plate_was.map_or(kit::PLATE[0], |plate| {
            kit::mixed(kit::PLATE[1], kit::PLATE[0], (y - plate.min.y) / plate.height().max(1.0))
        })
    };
    let plate = egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 12.0;
        let width = ui.available_width();
        // What plays.
        let (now, _) = ui.allocate_exact_size(vec2(width, 39.0), Sense::hover());
        let (said, said_ink) = match (playing.track, playing.paused, current) {
            (Some(_), false, _) => (t("tools.audio.playing", "PLAYING"), kit::OK),
            (Some(_), true, _) => (t("tools.audio.paused", "PAUSED"), TEXT_FAINT),
            (None, _, Some(_)) => (t("tools.audio.ready", "READY"), TEXT_FAINT),
            (None, _, None) => (t("tools.audio.nothing", "NOTHING TO PLAY"), TEXT_FAINT),
        };
        paint_spaced(ui, now.min, Align2::LEFT_TOP, said, fixed_semibold(11.5), said_ink, 0.6);
        let (title, ink) = match current.and_then(|id| state.audio.track(id)) {
            Some(track) => (track.name.as_str(), TEXT),
            None => (t("tools.audio.add_a_track", "Add a track to this playlist"), TEXT_DIM),
        };
        let title = fitted(ui, title, semibold(16.0), ink, width, 1);
        ui.painter().galley(pos2(now.min.x, now.max.y - title.size().y), title, ink);

        // How far in: the time gone, a line to drag, the time left.
        let (seek, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
        let length = playing.length.filter(|_| playing.track.is_some());
        let fraction = length
            .map_or(0.0, |length| (playing.position.as_secs_f32() / length.as_secs_f32().max(0.001)).clamp(0.0, 1.0));
        let line = Rect::from_min_max(pos2(seek.min.x + 52.0, seek.min.y), pos2(seek.max.x - 52.0, seek.max.y));
        let (dragged, response) =
            drag_line(ui, line, egui::Id::unique("audio seek"), fraction, length.is_some(), ground_at(line.center().y));
        let shown = match (dragged, length) {
            (Some(at), Some(length)) => length.mul_f32(at),
            _ => playing.position,
        };
        if (response.drag_stopped() || response.clicked())
            && let (Some(at), Some(length)) = (dragged, length)
        {
            let to = length.as_secs_f32() * at;
            request = Some(AudioRequest::Skip(to - playing.position.as_secs_f32()));
        }
        response.hint(t("tools.audio.seek.hint", "Where in the track: drag to move through it"));
        let gone = if length.is_some() { clock(shown) } else { "0:00".to_owned() };
        let left =
            length.map_or("0:00".to_owned(), |length| format!("\u{2212}{}", clock(length.saturating_sub(shown))));
        let time = fixed(12.0);
        ui.painter().text(seek.left_center(), Align2::LEFT_CENTER, gone, time.clone(), TEXT_DIM);
        ui.painter().text(seek.right_center(), Align2::RIGHT_CENTER, left, time, TEXT_DIM);

        // The keys: previous, back 15 seconds, play or pause, forward 15, next.
        let (keys, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
        let y = keys.center().y;
        // As wide as they are made, or, in a narrow column, each as much less as the row lacks.
        const APART: f32 = 4.0 * 8.0;
        const KEYS: f32 = 4.0 * 40.0 + 50.0;
        let part = ((width - APART) / KEYS).min(1.0);
        let mut x = keys.center().x - (KEYS * part + APART) / 2.0;
        let mut next_rect = |wide: f32, tall: f32| {
            let rect = Rect::from_min_size(pos2(x, y - tall / 2.0), vec2(wide, tall));
            x += wide + 8.0;
            rect
        };
        let (previous, back, play, forward, next) = (
            next_rect(40.0 * part, 32.0),
            next_rect(40.0 * part, 32.0),
            next_rect(50.0 * part, 36.0),
            next_rect(40.0 * part, 32.0),
            next_rect(40.0 * part, 32.0),
        );
        let loaded = playing.track.is_some();
        let steps = list.len() > 1 || loaded;
        if transport_mark(ui, previous, egui::Id::unique("audio previous"), Icon::ChevronLeft, 14.0, steps)
            .hint(t("tools.audio.previous", "Previous track (the start of this one first)"))
            .clicked()
        {
            if let Some(restart) = AudioRequest::previous_restarts(playing.position).filter(|_| loaded) {
                request = Some(restart);
            } else if let Some(at) = place.filter(|_| !list.is_empty()) {
                let before = list[(at + list.len() - 1) % list.len()];
                if loaded {
                    request = Some(AudioRequest::Play(before));
                }
                ready_now = Some(before);
            }
        }
        if kit::word_key(ui, back, egui::Id::unique("audio back"), "−15", false, loaded)
            .hint(t("tools.audio.back", "Back 15 seconds"))
            .clicked()
        {
            request = Some(AudioRequest::Skip(-15.0));
        }
        let can_play = loaded || current.is_some();
        let pausing = loaded && !playing.paused;
        let hint = if pausing { t("tools.audio.pause", "Pause") } else { t("tools.audio.play", "Play") };
        let icon = if pausing { Icon::Pause } else { Icon::Play };
        if transport_mark(ui, play, egui::Id::unique("audio play"), icon, 16.0, can_play).hint(hint).clicked() {
            request = Some(match (loaded, current) {
                (true, _) => AudioRequest::TogglePause,
                (false, Some(id)) => AudioRequest::Play(id),
                (false, None) => AudioRequest::TogglePause,
            });
        }
        if kit::word_key(ui, forward, egui::Id::unique("audio forward"), "+15", false, loaded)
            .hint(t("tools.audio.forward", "Forward 15 seconds"))
            .clicked()
        {
            request = Some(AudioRequest::Skip(15.0));
        }
        let can_next = list.len() > 1;
        if transport_mark(ui, next, egui::Id::unique("audio next"), Icon::ChevronRight, 14.0, can_next)
            .hint(t("tools.audio.next", "Next track"))
            .clicked()
            && let Some(at) = place
        {
            let pick = |count: usize| (sp_model::Uuid::new_v4().as_u128() % count as u128) as usize;
            let after = match current {
                Some(id) if loaded => state.audio.next_by_hand(id, pick).map(|track| track.id),
                _ => Some(list[(at + 1) % list.len()]),
            };
            if let Some(after) = after {
                if loaded {
                    request = Some(AudioRequest::Play(after));
                }
                ready_now = Some(after);
            }
        }

        // The level: mute, a line to drag, and the level in numbers.
        let (level_row, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
        let mute = Rect::from_min_size(pos2(level_row.min.x, level_row.center().y - 14.0), vec2(28.0, 28.0));
        let mute_id = egui::Id::unique("audio mute");
        let mute_response = if muted_from.is_some() {
            let (response, face) = kit::key(ui, mute, mute_id, &kit::Key::small().latched(true));
            let mark = Rect::from_center_size(face.center(), vec2(15.0, 15.0));
            crate::icons::paint(ui.painter(), Icon::Muted, mark, TEXT);
            response.hint(t("tools.audio.muted.hint", "Muted. Click to bring the sound back"))
        } else {
            kit::mark_key(ui, mute, mute_id, Icon::Sound, 15.0, true).hint(t("tools.audio.mute", "Mute"))
        };
        if mute_response.clicked() {
            match muted_from {
                Some(level) => {
                    state.audio_volume = level;
                    request = Some(AudioRequest::Volume(level));
                    state.audio_muted_from = None;
                }
                None => {
                    state.audio_muted_from = Some(state.audio_volume);
                    state.audio_volume = 0.0;
                    request = Some(AudioRequest::Volume(0.0));
                }
            }
        }
        // The level goes up to half as loud again as the track itself.
        const LOUDEST: f32 = 1.5;
        let level = muted_from.unwrap_or(state.audio_volume);
        let line = Rect::from_min_max(
            pos2(level_row.min.x + 36.0, level_row.center().y - 11.0),
            pos2(level_row.max.x - 52.0, level_row.center().y + 11.0),
        );
        let (moved, response) =
            drag_line(ui, line, egui::Id::unique("audio level"), level / LOUDEST, true, ground_at(line.center().y));
        if let Some(at) = moved {
            let level = (at * LOUDEST * 100.0).round() / 100.0;
            if level != state.audio_volume || muted_from.is_some() {
                // Moving the level brings the sound back.
                state.audio_muted_from = None;
                state.audio_volume = level;
                request = Some(AudioRequest::Volume(level));
            }
        }
        response.hint(t("tools.audio.volume", "Volume"));
        // Right of the level's line, clear of its handle at the loudest: a short form where the
        // usual word is longer.
        let words = match muted_from {
            Some(_) => fitting(ui, tk("tools.audio.muted", "Muted"), &[], fixed(12.0), 0.0, 44.0, false),
            None => format!("{:.0}%", state.audio_volume * 100.0),
        };
        ui.painter().text(level_row.right_center(), Align2::RIGHT_CENTER, words, fixed(12.0), TEXT_DIM);

        audio_modes(ui, state);
    });
    ui.painter().set(background, kit::plate_shape(plate.response.rect, 10.0, false));
    ui.data_mut(|data| data.insert_temp(plate_id, plate.response.rect));
    if playing.track.is_some() {
        ready_now = playing.track;
    }
    ui.data_mut(|data| match ready_now {
        Some(id) => {
            data.insert_temp(ready_id, id);
        }
        None => data.remove::<sp_model::Uuid>(ready_id),
    });

    let playlist_ask = audio_playlist_row(ui, state);
    if let Some(asked) = audio_tracks(ui, state, ready_id) {
        request = Some(asked);
    }
    let (add, _) = ui.allocate_exact_size(vec2(ui.available_width(), kit::FIELD + 2.0), Sense::hover());
    if kit::word_key(
        ui,
        add.with_max_y(add.max.y - 2.0),
        egui::Id::unique("audio add tracks"),
        t("tools.audio.add_tracks", "Add tracks…"),
        false,
        true,
    )
    .hint(t("tools.audio.add_tracks.hint", "Add music files from this computer to this playlist"))
    .clicked()
    {
        request = Some(AudioRequest::Add);
    }
    if let Some(request) = request {
        state.audio_request = Some(request);
    }

    // Keep the old rows through the click so any name being edited can be kept on losing focus.
    if new_playlist {
        let made = crate::audio::Playlist::new(state.audio.new_name());
        ui.data_mut(|data| data.insert_temp(egui::Id::unique(AUDIO_PLAYLIST_RENAMING), (made.id, true)));
        state.audio.playlists.push(made);
        state.audio.current = state.audio.playlists.len() - 1;
        state.audio_changed = true;
        ui.ctx().request_repaint();
    } else if let Some(ask) = playlist_ask {
        match ask {
            AudioPlaylistAsk::Show(at) => {
                state.audio.current = at;
                state.audio_changed = true;
            }
            AudioPlaylistAsk::Delete => {
                state.delete_audio_playlist(state.audio.current.min(state.audio.playlists.len() - 1));
            }
        }
        ui.ctx().request_repaint();
    }
}

/// How tracks follow one another: the three play modes and the crossfade. The three share a row
/// evenly while each has its name's room; in a narrow column each is as wide as its name needs,
/// and one that doesn't fit the row goes under it ([`kit::wrap_keys`]).
fn audio_modes(ui: &mut egui::Ui, state: &mut HomeState) {
    const APART: f32 = 6.0;
    // The room round a name, both sides together.
    const ROUND_NAME: f32 = 10.0;
    let width = ui.available_width();
    let modes = [
        (
            "audio through",
            t("tools.audio.through", "Play through"),
            t("tools.audio.through.hint", "When a track ends, go on to the next"),
            &mut state.audio.through,
        ),
        (
            "audio shuffle",
            t("tools.audio.shuffle", "Shuffle"),
            t("tools.audio.shuffle.hint", "Play the tracks in a random order"),
            &mut state.audio.shuffle,
        ),
        (
            "audio loop",
            t("tools.audio.loop", "Loop"),
            t(
                "tools.audio.loop.hint",
                "Keep playing until stopped: after the last track, start again from the first (with Play through off, play this track again)",
            ),
            &mut state.audio.looping,
        ),
    ];
    let needs: Vec<f32> = modes
        .iter()
        .map(|(_, words, ..)| crate::studio::widest(ui, &[*words], &crate::studio::medium(12.5)) + ROUND_NAME)
        .collect();
    let rows = kit::wrap_keys(&needs, &[3], width, APART);
    let tall = rows.len() as f32 * (kit::ROCKER + APART) - APART + 2.0;
    let (options, _) = ui.allocate_exact_size(vec2(width, tall), Sense::hover());
    let mut places = Vec::with_capacity(modes.len());
    for (row, widths) in rows.into_iter().enumerate() {
        let mut min = options.min + vec2(0.0, row as f32 * (kit::ROCKER + APART));
        for wide in widths {
            places.push(Rect::from_min_size(min, vec2(wide, kit::ROCKER)));
            min.x += wide + APART;
        }
    }
    for ((id, words, hint, on), rect) in modes.into_iter().zip(places) {
        if kit::word_key(ui, rect, egui::Id::unique(id), words, *on, true).hint(hint).clicked() {
            *on = !*on;
            state.audio_changed = true;
        }
    }
    let fade = state.audio.crossfade;
    let fade_words = |seconds: f32| {
        if seconds <= 0.0 {
            t("tools.audio.crossfade.off", "Off").to_owned()
        } else {
            crate::i18n::seconds(f64::from(seconds))
        }
    };
    let (row, _) = ui.allocate_exact_size(vec2(width, kit::FIELD), Sense::hover());
    let select = row.with_min_x(row.max.x - 84.0);
    paint_spaced(
        ui,
        row.left_center(),
        Align2::LEFT_CENTER,
        t("tools.audio.crossfade", "CROSSFADE"),
        fixed_semibold(11.5),
        TEXT_FAINT,
        0.6,
    );
    let hint = t("tools.audio.crossfade.hint", "How long one track fades into the next");
    let picker = kit::choice(ui, select, egui::Id::unique("audio crossfade"), &fade_words(fade), kit::ChoiceLook::Key)
        .hint(hint);
    kit::menu(&picker, |ui| {
        let mut choices = vec![0.0, 1.0, 2.0, 3.0, 5.0, 8.0, 10.0];
        if !choices.contains(&fade) {
            choices.push(fade);
            choices.sort_by(f32::total_cmp);
        }
        for seconds in choices {
            if kit::menu_row(ui, Some(fade == seconds), None, &fade_words(seconds)).hint(hint).clicked() {
                state.audio.crossfade = seconds;
                state.audio_changed = true;
            }
        }
    });
}

fn audio_tracks(ui: &mut egui::Ui, state: &mut HomeState, ready_id: egui::Id) -> Option<crate::home::AudioRequest> {
    use crate::home::AudioRequest;

    const TRACK_TALL: f32 = 34.0;
    const TRACK_GAP: f32 = 4.0;
    let tracks = &state.audio.shown().tracks;
    let renaming_id = egui::Id::unique(AUDIO_TRACK_RENAMING);
    let renaming = ui.data(|data| data.get_temp::<AudioRename>(renaming_id));
    if renaming.is_some_and(|(target, _)| !tracks.iter().any(|track| track.id == target)) {
        ui.data_mut(|data| data.remove::<AudioRename>(renaming_id));
    }
    if tracks.is_empty() {
        kit::note(ui, t("tools.audio.no_tracks", "No tracks yet. Add music files from this computer."));
        return None;
    }
    let mut renamed = None;
    let mut asked = None;
    let mut play = None;
    let mut rows = Vec::with_capacity(tracks.len());
    let mut dragging = None;
    let width = ui.available_width();
    let playing = state.audio_playing;
    let spacing = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = TRACK_GAP;
    for (at, track) in tracks.iter().enumerate() {
        let id = track.id;
        let card = egui::Id::unique(("audio track", id));
        let top_left = ui.next_widget_position();
        let mut hit = None;
        let shown = kit::Card::new(card).plain().tall(TRACK_TALL).show_with_underlay(
            ui,
            &mut hit,
            |ui, _, hit| {
                let line = Rect::from_min_size(top_left, vec2(width, TRACK_TALL));
                *hit = Some(ui.interact(line, card, Sense::click_and_drag()));
            },
            |ui, row, _| {
                let y = row.center().y;
                let loaded = playing.track == Some(id);
                if loaded && !playing.paused {
                    let mark = Rect::from_center_size(pos2(row.min.x + 7.0, y), vec2(10.0, 10.0));
                    crate::icons::paint(ui.painter(), Icon::Play, mark, kit::OK);
                } else {
                    let number = format!("{:02}", at + 1);
                    ui.painter().text(row.left_center(), Align2::LEFT_CENTER, number, fixed(12.0), TEXT_FAINT);
                }
                let more = Rect::from_center_size(pos2(row.max.x - 13.0, y), vec2(26.0, 26.0));
                let length_right = more.min.x - 6.0;
                let mut length_wide: f32 = 38.0;
                if loaded && let Some(length) = playing.length {
                    let length = ui.painter().text(
                        pos2(length_right, y),
                        Align2::RIGHT_CENTER,
                        crate::audio::clock(length),
                        fixed(12.0),
                        TEXT_FAINT,
                    );
                    length_wide = length_wide.max(length.width());
                }
                let name = Rect::from_min_max(
                    pos2(row.min.x + 22.0 - 9.0, y - kit::FIELD / 2.0),
                    pos2(length_right - length_wide + 3.0, y + kit::FIELD / 2.0),
                );
                let mut cut = false;
                if let Some(renaming) = renaming.filter(|(target, _)| *target == id) {
                    if let Some(name) = audio_name_field(
                        ui,
                        name,
                        renaming_id,
                        renaming,
                        &track.name,
                        t("dash.audio.track.rename.hint", "Rename this track in the playlist"),
                    ) {
                        renamed = Some((id, name));
                    }
                } else {
                    let text = fitted(ui, &track.name, FontId::proportional(13.0), TEXT, name.width() - 18.0, 1);
                    cut = text.elided;
                    ui.painter().galley(pos2(name.min.x + 9.0, y - text.size().y / 2.0), text, TEXT);
                }
                let more =
                    quiet_icon(ui, more, egui::Id::unique(("audio track more", id)), Icon::More, 16.0, 0.6, None)
                        .hint(t("tools.more", "More"));
                (cut, kit::menu(&more, |ui| track_menu(ui, id, &mut state.show_file_request)).flatten())
            },
            |_, _| {},
        );
        shown.head.no_hint();
        let (cut, menu) = shown.inner;
        let response = hit.expect("the track underlay was drawn").full_name_and_hint(
            t("tools.audio.track.hint", "Click to play this track; drag it to another place"),
            cut.then_some(track.name.as_str()),
        );
        let line = response.rect;
        rows.push(line);
        if response.dragged() || response.drag_stopped() {
            dragging = Some(at);
        }
        let numbered = numbered_at(ui, &state.numbers, line, at);
        if response.clicked() || numbered {
            play = Some(id);
        }
        let over = kit::context_menu(&response, |ui| track_menu(ui, id, &mut state.show_file_request));
        if let Some(ask) = menu.or(over.flatten()) {
            asked = Some((id, ask));
        }
    }
    ui.spacing_mut().item_spacing.y = spacing;

    // A track being dragged: an ink line shows where it would go, by which half of a row the
    // pointer is over; letting go moves it there.
    if let (Some(from), Some(pointer)) = (dragging, ui.ctx().pointer_latest_pos()) {
        let gap = rows.iter().position(|row| pointer.y < row.center().y).unwrap_or(rows.len());
        let y = match rows.get(gap) {
            Some(row) => row.min.y - TRACK_GAP / 2.0,
            None => rows.last().map_or(0.0, |row| row.max.y + TRACK_GAP / 2.0),
        };
        if gap != from && gap != from + 1 {
            ui.painter().hline(rows[0].x_range(), y, egui::Stroke::new(2.0, TEXT));
        }
        if ui.input(|input| input.pointer.any_released()) && gap != from && gap != from + 1 {
            let tracks = &mut state.audio.shown_mut().tracks;
            let moved = tracks.remove(from);
            tracks.insert(if gap > from { gap - 1 } else { gap }, moved);
            state.audio_changed = true;
        }
    }
    if let Some((id, name)) = renamed
        && let Some(track) = state.audio.shown_mut().tracks.iter_mut().find(|track| track.id == id)
    {
        track.name = name;
        state.audio_changed = true;
    }
    match asked {
        Some((id, TrackAsk::Rename)) => {
            ui.data_mut(|data| data.insert_temp(renaming_id, (id, true)));
            ui.ctx().request_repaint();
        }
        Some((id, TrackAsk::Remove)) => return Some(AudioRequest::Remove(id)),
        None => {}
    }
    play.map(|id| {
        ui.data_mut(|data| data.insert_temp(ready_id, id));
        AudioRequest::Play(id)
    })
}

/// What the stage would show now, to draw a picture of each stage layout with: the slide on
/// screen and the next, the song's title and the group, the stage message and the timers. The
/// Stage tab and the Edit view's list of layouts draw them the same way, and share them.
#[derive(Default)]
pub struct StagePictures<'a> {
    now: Option<Cow<'a, sp_model::Slide>>,
    next: Option<Cow<'a, sp_model::Slide>>,
    about: crate::stage::About,
    overlay: crate::output::Overlay,
}

impl<'a> StagePictures<'a> {
    pub fn of(show: &'a sp_engine::Show, state: &HomeState) -> StagePictures<'a> {
        let now = show.live_slide().map(|(_, slide)| slide);
        let (now, next) = crate::stage::at_step(now, show.upcoming_slide(), show.build_clock());
        let about = match show.live_slide() {
            Some((song, _)) => crate::stage::About {
                title: Some(song.title.clone()),
                group: show.live().and_then(|at| song.slide(at.slide)).map(|(group, _)| group.name.clone()),
            },
            None => crate::stage::About::default(),
        };
        let overlay = crate::output::Overlay {
            stage_message: state.stage_message_live.then(|| state.stage_message.clone()),
            timers: state.timers.clone(),
            clock_12: state.clock.known().twelve,
            ..Default::default()
        };
        StagePictures { now, next, about, overlay }
    }

    /// The stage's picture in `layout`, in `rect` with corners of `corner`, drawn again when
    /// what it shows changes: a new slide, the stage message, the clock's minute, the layout
    /// itself. A timer shows the time it starts from, never its name, and not its time now, so
    /// the pictures are not drawn again every second.
    pub fn paint(&self, ui: &egui::Ui, thumb: &mut Thumb, rect: Rect, corner: f32, layout: &sp_model::ThemeTemplate) {
        let stage = crate::stage::still(self.now.as_deref(), self.next.as_deref(), &self.overlay, &self.about, layout);
        // No timer's time is in what says the picture changed (a countdown to a time of day
        // starts from what is left until then, which changes every second): the timers'
        // settings are, and which of them run (a timer item shows the first that runs).
        let shown =
            crate::stage::still_said(self.now.as_deref(), self.next.as_deref(), &self.overlay, &self.about, layout);
        let running: Vec<_> =
            self.overlay.timers.iter().filter(|timer| timer.running()).map(|timer| timer.id).collect();
        let timers = format!("{} {running:?}", crate::links::timers_said(&self.overlay.timers));
        let said = signature(&[&shown, &timers, &serde_json::to_string(layout).unwrap_or_default()]);
        let key = sp_model::Uuid::from_u128(layout.id.as_u128() ^ 0x7374_6167_6570_6963_7475_7265_0000_0000);
        own_picture(ui, thumb, rect, corner, (key, layout.id), &stage, &crate::stage::theme_for(layout), said);
    }
}

fn stage_heading(ui: &mut egui::Ui, id: &str, words: &str, hint: &str) -> bool {
    let (row, _) = heading(ui, t("right.tab.stage", "Stage"), None);
    let wide = kit::word_key_width(ui, &[words]);
    let rect = Rect::from_min_size(pos2(row.max.x - wide, row.center().y - 13.0), vec2(wide, 24.0));
    let key = kit::word_key(ui, rect, egui::Id::unique(id), words, false, true).hint(hint);
    kit::under_heading(ui);
    key.clicked()
}

/// The Stage tab with no stage screen set up: the key that adds one at the heading's right
/// (where the other tabs have their +), one line saying there is none, and the layouts as
/// pictures of what a stage screen would show now, so a first-timer sees what a stage screen
/// gives. The tab fits its column without scrolling: only the rows of pictures that fit whole
/// are shown, and where none does (the smallest window) the line says what a stage screen
/// shows instead of pointing at pictures. Nothing here switches anything: there is no stage
/// screen to switch.
fn no_stage_screen(ui: &mut egui::Ui, show: &sp_engine::Show, state: &mut HomeState, thumb: &mut Thumb) {
    // The page has room to the column's foot as it stands unscrolled (`studio::right_column`), and
    // there the room the tab ends with (the gap after its last row, and 4 points).
    let bottom = ui.max_rect().max.y - GAP - 4.0;
    if stage_heading(
        ui,
        "stage add screen",
        t("tools.stage.add_screen", "Add a Stage Screen…"),
        t(
            "quickhelp.tools.stage.add_screen",
            "Add a stage screen and open it in Settings › Screens to choose where it goes.",
        ),
    ) {
        add_stage_screen(state);
    }
    let these = t(
        "tools.stage.none",
        "There is no stage screen yet. Add one to show the people on stage one of these layouts.",
    );
    // Whether a row of pictures fits whole under the line that points at them.
    let wrap = ui.available_width();
    let note = ui.painter().layout(these.to_owned(), FontId::proportional(12.0), TEXT_FAINT, wrap);
    let first_row = ui.cursor().min.y + note.size().y + GAP + layout_tile_size(wrap).2;
    if first_row <= bottom {
        kit::note(ui, these);
        layout_tiles(ui, show, state, thumb, None, Some(bottom));
    } else {
        kit::note(
            ui,
            t(
                "tools.stage.none_short",
                "There is no stage screen yet. Add one to show the people on stage the words and what comes next.",
            ),
        );
    }
}

/// The room between a macro's or a stage layout's name and the tag of its key.
const KEY_TAG_GAP: f32 = 6.0;

const STAGE_TILE_GAP: f32 = 8.0;
const STAGE_TILE_INSET: f32 = 6.0;
const STAGE_TILE_NAME_TALL: f32 = 17.0;

/// A layout tile's width, its picture's size and its height, in a column `width` wide: two
/// tiles across, 8 points apart, each a picture of the stage over the layout's name.
fn layout_tile_size(width: f32) -> (f32, egui::Vec2, f32) {
    let tile_wide = (width - STAGE_TILE_GAP) / 2.0;
    let picture_wide = tile_wide - 2.0 * STAGE_TILE_INSET;
    let picture = vec2(picture_wide, picture_wide * 9.0 / 16.0);
    (tile_wide, picture, picture.y + STAGE_TILE_NAME_TALL + 3.0 * STAGE_TILE_INSET)
}

/// Adds a stage screen and opens its editor in Settings › Screens.
/// It goes nowhere until it is told where, so nothing changes on any display by surprise.
fn add_stage_screen(state: &mut HomeState) {
    let name = crate::screens::next_name(&state.screens, Kind::Stage);
    state.screens.push(crate::screens::Screen::stage(name, crate::screens::Output::Off));
    state.screens_changed = true;
    state.configure_screens(Some(state.screens.len() - 1));
}

/// Every layout as a tile with a picture of what the stage would show in it now, two across,
/// all the same height. With stage screens (`screens` is the layout they all show, or none when
/// they differ) the one in use is outlined, with a green lamp, and a click or its number switches:
/// the layout asked for is returned. With no stage screen (`None`) the tiles are pictures only.
/// With a `bottom`, only the rows that end above it are drawn: never a row cut in half.
fn layout_tiles(
    ui: &mut egui::Ui,
    show: &sp_engine::Show,
    state: &mut HomeState,
    thumb: &mut Thumb,
    screens: Option<Option<sp_model::Uuid>>,
    bottom: Option<f32>,
) -> Option<sp_model::Uuid> {
    if state.stage_layouts.is_empty() {
        state.stage_layouts = crate::stage::builtin_layouts();
    }
    let pictures = StagePictures::of(show, state);
    let width = ui.available_width();
    let (tile_wide, picture, tile_tall) = layout_tile_size(width);
    let mut switch_to = None;
    for (row_number, layouts) in state.stage_layouts.chunks(2).enumerate() {
        let space = if row_number == 0 { 0.0 } else { STAGE_TILE_GAP - ui.spacing().item_spacing.y };
        if bottom.is_some_and(|bottom| ui.cursor().min.y + space + tile_tall > bottom) {
            break;
        }
        ui.add_space(space);
        let (row, _) = ui.allocate_exact_size(vec2(width, tile_tall), Sense::hover());
        for (column, layout) in layouts.iter().enumerate() {
            let tile = Rect::from_min_size(
                row.min + vec2((tile_wide + STAGE_TILE_GAP) * column as f32, 0.0),
                vec2(tile_wide, tile_tall),
            );
            let id = egui::Id::unique(("stage layout tile", layout.id));
            let response = screens.map(|_| ui.interact(tile, id, Sense::click()));
            let on = screens.flatten() == Some(layout.id);
            let hovered = response.as_ref().is_some_and(egui::Response::hovered);
            let fill = match (on, hovered) {
                (true, _) => kit::SEL,
                (false, true) => kit::KEY_HI,
                (false, false) => kit::KEY,
            };
            let painter = ui.painter();
            painter.rect_filled(tile.translate(vec2(0.0, 2.0)), 10.0, Color32::BLACK);
            painter.rect_filled(tile, 10.0, fill);
            painter.hline(
                (tile.min.x + 7.0)..=(tile.max.x - 7.0),
                tile.min.y + 0.5,
                egui::Stroke::new(1.0, Color32::from_white_alpha(18)),
            );
            if on {
                let edge = egui::Stroke::new(1.0, Color32::from_white_alpha(36));
                painter.rect_stroke(tile, 10.0, edge, egui::StrokeKind::Inside);
            }
            let shot = Rect::from_min_size(tile.min + egui::Vec2::splat(STAGE_TILE_INSET), picture);
            pictures.paint(ui, thumb, shot, 4.0, layout);
            let name_y = shot.max.y + STAGE_TILE_INSET + STAGE_TILE_NAME_TALL / 2.0;
            let lamp = pos2(shot.min.x + 3.0, name_y);
            kit::lamp(ui, lamp, 6.0, id.with("lamp"), on.then_some(kit::OK), kit::Pace::Lamp);
            let left = lamp.x + 3.0 + STAGE_TILE_INSET;
            let ink = if on { TEXT } else { TEXT_DIM };
            let font = if on { semibold(12.0) } else { FontId::proportional(12.0) };
            // The key that switches to it (Settings › Keys), at the right; none on the pictures
            // of a stage there isn't.
            let switches = KeyAction::StageLayout(layout.id);
            let key = response.as_ref().and_then(|_| crate::keys::action_tag(state, switches));
            let name_right = key
                .map_or(shot.max.x, |key| crate::keys::tag(ui.painter(), shot.max.x, name_y, &key).min.x - KEY_TAG_GAP);
            let name = fitted(ui, &layout.name, font, ink, name_right - left, 1);
            ui.painter().galley(pos2(left, name_y - name.size().y / 2.0), name, ink);
            let Some(response) = response else { continue };
            let picked = numbered_at(ui, &state.numbers, tile, row_number * 2 + column);
            let hint = tf("tools.stage.switch_to", "Switch the stage to {name}", &[("name", &layout.name)]);
            let hint = crate::keys::action_hint(&state.keys, &hint, switches);
            // Only the pointer's click or its number switches: never Return or Space on a tile
            // while it has the keyboard.
            if clicked_by_pointer(&response.hint(hint)) || picked {
                switch_to = Some(layout.id);
            }
        }
    }
    switch_to
}

fn stage_tab(ui: &mut egui::Ui, show: &sp_engine::Show, state: &mut HomeState, thumb: &mut Thumb) {
    let stages: Vec<usize> =
        state.screens.iter().enumerate().filter(|(_, screen)| screen.kind == Kind::Stage).map(|(at, _)| at).collect();
    if stages.is_empty() {
        no_stage_screen(ui, show, state, thumb);
        return;
    }
    if stage_heading(
        ui,
        "stage edit layouts",
        t("tools.stage.edit_layouts", "Edit layouts…"),
        t("tools.stage.edit_layouts.hint", "Lay out what the stage screens show"),
    ) {
        state.edit_kind_request = Some(crate::home::EditKind::Stage);
    }
    // Which stage screens the layouts are for: all of them, or the one chosen (kept by the
    // window). With one stage screen there is nothing to choose.
    let chosen_id = egui::Id::unique("stage screen chosen");
    let chosen = ui
        .data(|data| data.get_temp::<sp_model::Uuid>(chosen_id))
        .filter(|id| stages.iter().any(|&at| state.screens[at].id == *id));
    if stages.len() > 1 {
        let all = t("tools.stage.all_screens", "All stage screens");
        let words = chosen
            .and_then(|id| state.screens.iter().find(|screen| screen.id == id))
            .map_or(all, |screen| screen.name.as_str());
        let hint = t("quickhelp.tools.stage.screen", "Which stage screens the layouts below are for.");
        let picker = kit::fold_row(ui, t("right.tab.stage", "Stage"), |ui, rect| {
            kit::choice(ui, rect, egui::Id::unique("stage screen picker"), words, kit::ChoiceLook::Key).hint(hint)
        });
        kit::menu(&picker, |ui| {
            if kit::menu_row(ui, Some(chosen.is_none()), None, all).hint(hint).clicked() {
                ui.data_mut(|data| data.remove::<sp_model::Uuid>(chosen_id));
            }
            for &at in &stages {
                let screen = &state.screens[at];
                if kit::menu_row(ui, Some(chosen == Some(screen.id)), None, &screen.name).hint(hint).clicked() {
                    ui.data_mut(|data| data.insert_temp(chosen_id, screen.id));
                }
            }
        });
        kit::fold_row(ui, t("tools.stage.layout", "Layout"), |_, _| {});
    }
    let targets: Vec<usize> =
        stages.iter().copied().filter(|&at| chosen.is_none_or(|id| state.screens[at].id == id)).collect();
    let layout_of = |at: usize| crate::stage::layout_for(&state.stage_layouts, state.screens[at].stage_layout).id;
    let shown = layout_of(targets[0]);
    let same = targets.iter().all(|&at| layout_of(at) == shown);
    // Said when what is chosen does not show now, so a change is not expected on the stage.
    let off = !state.stage_on || targets.iter().all(|&at| state.screens[at].is_off());
    if off {
        let words = if state.stage_on {
            t(
                "tools.stage.screen_off",
                "This stage screen is switched off. The layout still changes, ready for when it is on.",
            )
        } else {
            t(
                "tools.stage.screens_off",
                "The stage screens are off. The layout still changes, ready for when it is on.",
            )
        };
        kit::note(ui, words);
    }
    if let Some(layout) = layout_tiles(ui, show, state, thumb, Some(same.then_some(shown)), None) {
        for &at in &targets {
            state.screens[at].stage_layout = Some(layout);
        }
        state.screens_changed = true;
    }
}

/// The VoxLive tab: the church's VoxLive screens, a card each. A click on a card (or its Show)
/// puts that screen's captions on the screens in place of what is there (a verse, a song); a
/// click on it again leaves them there. Only On screen, the key of the card on screen, takes
/// them off; a click on a verse puts the verse on in their place. On the Bible page too, where
/// this column stays.
fn voxlive_tab(ui: &mut egui::Ui, show: &sp_engine::Show, state: &mut HomeState) {
    let Some(slot) = state.voxlive_slot else { return };
    let Some(item) = show.presentations().get(slot) else { return };
    // The page is named for what it does, and says at its right where the captions come from.
    let (row, _) = heading(ui, t("dash.tab.translation", "Translation"), None);
    let from = t("dash.translation.from", "from VoxLive");
    ui.painter().text(row.right_center(), Align2::RIGHT_CENTER, from, FontId::proportional(11.5), TEXT_FAINT);
    kit::under_heading(ui);
    let live = show.live().filter(|at| at.presentation == slot).map(|at| at.slide);
    let (show_words, on_screen) = (t("tools.show", "Show"), t("dash.translation.on_screen", "On screen"));
    let button_wide = kit::word_key_width(ui, &[show_words, on_screen]);
    let show_hint = t("tools.voxlive.show.hint", "Put these captions on the screens, in place of what is there");
    for (index, (group, _)) in item.slides().enumerate() {
        let on = live == Some(index);
        let card =
            kit::Card::new(egui::Id::unique(("voxlive card", index))).plain().pressed().lamp(on.then_some(kit::HOT));
        // The name, two lines at most, and under it the screen's language and what it shows, as
        // VoxLive says them (the screen found by its own id, which the slide's is made from): laid
        // out first, so the card is as tall as they need (`two_line_card`).
        let text_wide = card.head_width(ui.available_width()) - button_wide - CARD_GAP;
        let about = crate::voxlive::screen_of(&state.voxlive.screens, group).map(|screen| {
            let shows = match screen.mode.as_str() {
                "captions" => t("tools.voxlive.captions", "Captions"),
                "reference" => t("tools.voxlive.reference", "Bible passage"),
                other => other,
            };
            [screen.language.to_uppercase(), shows.to_owned()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" \u{b7} ")
        });
        let sub = about
            .filter(|about| !about.is_empty())
            .map(|about| fitted(ui, &about, FontId::proportional(12.0), TEXT_FAINT, text_wide, 1));
        let under = sub.as_ref().map_or(0.0, |sub| sub.size().y);
        let (name, tall) = two_line_card(under, |rows| card_name(ui, &group.name, name_font(), text_wide, rows));
        let cut = name.elided;
        let shown = card.tall(tall).show(
            ui,
            state,
            |ui, row, state| {
                let y = row.center().y;
                let button =
                    Rect::from_center_size(pos2(row.max.x - button_wide / 2.0, y), vec2(button_wide, kit::FIELD));
                let block = name.size().y + under;
                let top = y - block / 2.0;
                let name_tall = name.size().y;
                ui.painter().galley(pos2(row.min.x, top), name, TEXT);
                if let Some(sub) = sub {
                    ui.painter().galley(pos2(row.min.x, top + name_tall), sub, TEXT_FAINT);
                }
                let id = egui::Id::unique(("voxlive show", index));
                let (words, hint) = if on {
                    (on_screen, t("tools.voxlive.off_screen.hint", "Take these captions off the screens"))
                } else {
                    (show_words, show_hint)
                };
                let key = kit::word_key(ui, button, id, words, on, true).hint(hint);
                if clicked_by_pointer(&key) {
                    if on {
                        state.voxlive_off = true;
                    } else {
                        state.voxlive_go = Some((index, crate::voxlive::PutOnBy::Click));
                    }
                }
            },
            |_, _| {},
        );
        // Return and Space are for the show. A pointer click or the card's number puts its
        // captions on, and only the key takes them off.
        let clicked = clicked_by_pointer(&shown.head);
        let head = shown.head.full_name_and_hint(show_hint, cut.then_some(group.name.as_str()));
        let picked = numbered_at(ui, &state.numbers, head.rect, index);
        if !on {
            if clicked {
                state.voxlive_go = Some((index, crate::voxlive::PutOnBy::Click));
            } else if picked {
                state.voxlive_go = Some((index, crate::voxlive::PutOnBy::Number));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use egui::{Event, Modifiers, RawInput, pos2, vec2};
    use sp_model::{ShowAction, parse_song_text};

    use super::*;
    use crate::home::AudioRequest;

    fn show() -> sp_engine::Show {
        sp_engine::Show::new(vec![Arc::new(parse_song_text("One", "Words\n"))])
    }

    /// A prop's, a stage layout's and a theme template's tile and the editor's picture of the same count as one
    /// picture, so one the graphics always fail at isn't taken for two.
    #[test]
    fn a_tile_and_the_editor_say_they_are_of_the_same() {
        use crate::thumbs::{canvas_is_of, made_of};
        let state = HomeState {
            props: vec![crate::props::Prop::new("Welcome".to_owned())],
            stage_layouts: crate::stage::builtin_layouts(),
            ..HomeState::default()
        };
        let mut tiles = Vec::new();
        let ctx = egui::Context::default();
        let output = ctx.run_ui(RawInput::default(), |ui| {
            tiles.clear();
            let thumb: &mut Thumb = &mut |of| {
                if let crate::home::ThumbOf::Own(_, of, ..) = of {
                    tiles.push(of);
                }
                None
            };
            let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(160.0, 90.0));
            prop_picture(ui, thumb, rect, 0.0, &state.props[0]);
            StagePictures::of(&show(), &state).paint(ui, thumb, rect, 0.0, &state.stage_layouts[0]);
        });
        output.drop_without_applying_deltas();
        let prop = crate::studio::prop_draft(&state, 0).expect("the prop");
        let stage = crate::stage_editor::draft(&state, 0).expect("the layout");
        assert_eq!(tiles, [&prop, &stage].map(|draft| canvas_is_of(draft.at, false, &draft.slide)));
        // A template's slide is made anew for each; a song's slide that uses it is one of its own.
        let template = &sp_model::Theme::builtin().templates[0];
        let (tile, open) = (template.as_slide("Words"), template.as_slide("Words"));
        assert_ne!(tile.id, open.id);
        let at = sp_engine::SlideRef { presentation: 0, slide: 0 };
        assert_eq!(made_of(&tile), canvas_is_of(at, true, &open));
        assert_eq!(canvas_is_of(at, false, &open), open.id);
    }

    /// What a drawing left on screen: each text with its place, and each filled block with its colour.
    type Drawn = (Vec<(String, Rect)>, Vec<(Rect, egui::Color32)>);

    /// Runs one frame of the tabs in a column as wide as the window's, with these events.
    /// Returns each piece of text it drew, with where, in the order drawn (menus last), and each
    /// filled block, with its colour.
    fn drawn(
        ctx: &egui::Context,
        show: &sp_engine::Show,
        state: &mut HomeState,
        events: Vec<Event>,
        time: f64,
    ) -> Drawn {
        fn walk(shape: &egui::Shape, texts: &mut Vec<(String, Rect)>, blocks: &mut Vec<(Rect, egui::Color32)>) {
            match shape {
                egui::Shape::Text(text) => texts.push((text.galley.text().to_owned(), text.visual_bounding_rect())),
                egui::Shape::Rect(rect) if rect.fill.a() > 0 => blocks.push((rect.rect, rect.fill)),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, texts, blocks)),
                _ => {}
            }
        }
        let output = draw_output(ctx, show, state, events, time);
        let mut texts = Vec::new();
        let mut blocks = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut texts, &mut blocks));
        output.drop_without_applying_deltas();
        (texts, blocks)
    }

    fn draw_output(
        ctx: &egui::Context,
        show: &sp_engine::Show,
        state: &mut HomeState,
        events: Vec<Event>,
        time: f64,
    ) -> egui::FullOutput {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(340.0, 1400.0))),
            time: Some(time),
            events,
            ..RawInput::default()
        };
        ctx.run_ui(raw, |ui| live_tabs(ui, show, state, &mut |_| None))
    }

    /// As `drawn`, giving only the text.
    fn frame(
        ctx: &egui::Context,
        show: &sp_engine::Show,
        state: &mut HomeState,
        events: Vec<Event>,
        time: f64,
    ) -> Vec<(String, Rect)> {
        drawn(ctx, show, state, events, time).0
    }

    /// A moment after the last frame.
    fn next(ctx: &egui::Context) -> f64 {
        ctx.input(|input| input.time) + 0.1
    }

    #[test]
    fn timer_time_accepts_short_and_local_clock_forms() {
        let day = crate::clock::TimeForm::default();
        let twelve = crate::clock::TimeForm { twelve: true, pad_hour: false, ..day.clone() };
        for (typed, expected) in [
            ("10:30", (10, 30, 0)),
            ("1030", (10, 30, 0)),
            ("10.30", (10, 30, 0)),
            ("7 pm", (19, 0, 0)),
            ("7:15pm", (19, 15, 0)),
            ("7:15 PM", (19, 15, 0)),
            (" 7.15 p.m. ", (19, 15, 0)),
            ("12 am", (0, 0, 0)),
            ("12pm", (12, 0, 0)),
            ("0730", (7, 30, 0)),
            ("730", (7, 30, 0)),
            ("7:5", (7, 5, 0)),
            ("7:05:27", (7, 5, 27)),
        ] {
            for form in [&day, &twelve] {
                assert_eq!(form.parse_timer_time(typed, 6), Some(expected), "{typed}");
            }
        }
        for form in [&day, &twelve] {
            for typed in ["25:00", "10:75", "13 pm", "abc", "123456", ""] {
                assert_eq!(form.parse_timer_time(typed, 19), None, "{typed}");
            }
        }
        assert_eq!(day.parse_timer_time("0730", 19), Some((7, 30, 0)));
        assert_eq!(twelve.parse_timer_time("0730", 19), Some((19, 30, 0)));
        let local = crate::clock::TimeForm { am: "vorm.".into(), pm: "nachm.".into(), marker_first: true, ..twelve };
        assert_eq!(local.time_of_day(19, 5, 8), "nachm. 7:05:08");
        assert_eq!(local.parse_timer_time("nachm. 7:05:08", 6), Some((19, 5, 8)));
    }

    #[test]
    fn timer_pad_steps_and_wraps() {
        use TimeStep::*;
        for (time, step, expected) in [
            ((7, 12, 5), MinuteUp, (7, 15, 0)),
            ((7, 12, 5), MinuteDown, (7, 10, 0)),
            ((23, 55, 5), MinuteUp, (0, 0, 0)),
            ((0, 0, 5), MinuteDown, (23, 55, 0)),
            ((23, 12, 5), HourUp, (0, 12, 0)),
            ((0, 12, 5), HourDown, (23, 12, 0)),
            ((7, 12, 5), Period(true), (19, 12, 0)),
            ((19, 12, 5), Period(false), (7, 12, 0)),
            ((12, 12, 5), Period(false), (0, 12, 0)),
        ] {
            assert_eq!(step_time(time, step), expected);
        }
    }

    #[test]
    fn timer_pad_draws_the_clock_form_and_aligns_to_the_time_row() {
        for (twelve, hour, y) in [(true, "7", 40.0), (false, "19", 40.0), (true, "7", 350.0)] {
            let ctx = egui::Context::default();
            crate::studio::apply_style(&ctx);
            let id = egui::Id::unique("time field");
            let popup = id.with("pad").with("popup");
            let form = crate::clock::TimeForm { twelve, ..Default::default() };
            let rect = Rect::from_min_size(pos2(40.0, y), vec2(240.0, kit::FIELD));
            let mut labels = Vec::new();
            for step in 0..4 {
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0))),
                    time: Some(f64::from(step) * 0.1),
                    ..RawInput::default()
                };
                if step == 1 {
                    egui::Popup::open_id(&ctx, popup);
                }
                let output = ctx.run_ui(raw, |ui| {
                    assert_eq!(timer_time_field(ui, rect, id, &form, (19, 15, 0)), (19, 15, 0));
                });
                labels = output
                    .shapes
                    .iter()
                    .filter_map(|clipped| {
                        if let egui::Shape::Text(text) = &clipped.shape {
                            Some(text.galley.text().to_owned())
                        } else {
                            None
                        }
                    })
                    .collect();
                output.drop_without_applying_deltas();
            }
            for expected in [hour, "15", "HOUR", "MINUTE", ":"] {
                assert!(labels.iter().any(|words| words == expected), "{expected}: {labels:?}");
            }
            assert_eq!(labels.iter().any(|words| words == "AM"), twelve);
            assert_eq!(labels.iter().any(|words| words == "PM"), twelve);
            let plate = ctx.memory(|memory| memory.area_rect(popup)).expect("time pad");
            assert!((plate.max.x - rect.max.x).abs() <= 1.0, "plate {plate:?}, row {rect:?}");
            let gap = if y < 100.0 { plate.min.y - rect.max.y } else { rect.min.y - plate.max.y };
            assert!((gap - 6.0).abs() <= 1.0, "plate {plate:?}, row {rect:?}");
        }
    }

    #[test]
    fn timer_inks_change_without_latching_its_keys() {
        fn readout(shapes: &[egui::Shape]) -> Option<Color32> {
            shapes.iter().find_map(|shape| match shape {
                egui::Shape::Text(text) if text.galley.text().matches(':').count() == 2 => Some(text.fallback_color),
                egui::Shape::Vec(children) => readout(children),
                _ => None,
            })
        }
        let (ctx, show, mut state) = (egui::Context::default(), show(), HomeState::default());
        let timer = Timer::new("Sermon".to_owned());
        let id = timer.id;
        state.timers.push(timer);
        let verify = |state: &mut HomeState, time, ink| {
            let output = draw_output(&ctx, &show, state, vec![], time);
            assert_eq!(
                output.shapes.iter().find_map(|clipped| readout(std::slice::from_ref(&clipped.shape))),
                Some(ink)
            );
            output.drop_without_applying_deltas();
            let (_, blocks) = drawn(&ctx, &show, state, vec![], next(&ctx));
            let face = |part| {
                let response = ctx.read_response(egui::Id::unique((part, id))).expect("timer key");
                let (rect, color) = blocks
                    .iter()
                    .find(|(rect, _)| {
                        rect.x_range() == response.rect.x_range()
                            && rect.height() < response.rect.height()
                            && rect.contains(response.rect.center())
                            && rect.min.y <= response.rect.min.y + 1.0
                    })
                    .expect("key face");
                (rect.translate(-response.rect.min.to_vec2()), *color)
            };
            let (reset, start) = (face("timer reset"), face("timer start"));
            assert_eq!(reset, start);
            assert_eq!(start.1, kit::KEY);
        };
        verify(&mut state, 0.1, TEXT_FAINT);
        state.timers[0].start(Instant::now());
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        verify(&mut state, 1.0, kit::OK);
        state.timers[0].reset(0);
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        verify(&mut state, 2.0, TEXT_FAINT);
    }

    /// The field Days opens a key for each day, and stays open for the next one.
    #[test]
    fn a_countdown_to_a_time_of_day_takes_several_days_in_one_go() {
        let (ctx, show, mut state) = (egui::Context::default(), show(), HomeState::default());
        let kind = timers::Kind::CountdownTo { hour: 10, minute: 0, second: 0 };
        let timer = Timer { kind, ..Timer::new("Service".to_owned()) };
        let field = egui::Id::unique(("timer settings", timer.id)).with("days");
        state.timer_open = Some(timer.id);
        state.timers.push(timer);
        for _ in 0..20 {
            frame(&ctx, &show, &mut state, vec![], next(&ctx));
        }
        click(&ctx, &show, &mut state, field, egui::Vec2::ZERO);
        for day in ["Sunday", "Wednesday"] {
            let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
            point(&ctx, &show, &mut state, place_of(&texts, day), true);
        }
        assert_eq!(state.timers[0].days.in_english(), "Sunday, Wednesday");
        assert!(state.timers_changed);
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert!(texts.iter().any(|(words, _)| words == "Sun, Wed"), "the field says them: {texts:?}");
        point(&ctx, &show, &mut state, place_of(&texts, "Sunday"), true);
        assert_eq!(state.timers[0].days.in_english(), "Wednesday");
    }

    #[test]
    fn a_countdown_just_after_midnight_says_so_and_one_to_midnight_takes_no_days() {
        let (ctx, show, mut state) = (egui::Context::default(), show(), HomeState::default());
        let kind = timers::Kind::CountdownTo { hour: 0, minute: 0, second: 0 };
        let timer = Timer { kind, ..Timer::new("Service".to_owned()) };
        let field = egui::Id::unique(("timer settings", timer.id)).with("days");
        state.timer_open = Some(timer.id);
        state.timers.push(timer);
        let says = |texts: &[(String, Rect)]| texts.iter().any(|(words, _)| words == "Counts from midnight only");
        for _ in 0..20 {
            frame(&ctx, &show, &mut state, vec![], next(&ctx));
        }
        click(&ctx, &show, &mut state, field, egui::Vec2::ZERO);
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        point(&ctx, &show, &mut state, place_of(&texts, "Sunday"), true);
        assert!(state.timers[0].days.is_empty() && !state.timers_changed, "refused");
        assert!(state.notices.refused().is_some_and(|why| why.contains("00:00")), "and says why");
        // The keys are open still, for ten past midnight.
        state.timers[0].kind = timers::Kind::CountdownTo { hour: 0, minute: 10, second: 0 };
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert!(!says(&texts));
        point(&ctx, &show, &mut state, place_of(&texts, "Sunday"), true);
        assert!(says(&frame(&ctx, &show, &mut state, vec![], next(&ctx))));
        assert!(!state.timers[0].days.is_empty());
    }

    /// The switch Clear after zero is on a countdown's card, off at first, and not on a count up's.
    #[test]
    fn a_countdowns_card_has_clear_after_zero() {
        let (ctx, show, mut state) = (egui::Context::default(), show(), HomeState::default());
        let timer = Timer::new("Break".to_owned());
        let on = egui::Id::unique(("timer settings", timer.id)).with("clears").with("on");
        state.timer_open = Some(timer.id);
        state.timers.push(timer);
        let says = |texts: &[(String, Rect)]| texts.iter().any(|(words, _)| words == "Clear after zero");
        for _ in 0..20 {
            frame(&ctx, &show, &mut state, vec![], next(&ctx));
        }
        assert!(!state.timers[0].clear_after_zero);
        click(&ctx, &show, &mut state, on, egui::Vec2::ZERO);
        assert!(state.timers[0].clear_after_zero && state.timers_changed);
        assert!(says(&frame(&ctx, &show, &mut state, vec![], next(&ctx))));
        state.timers[0].kind = timers::Kind::Elapsed { start: 0, end: None };
        assert!(!says(&frame(&ctx, &show, &mut state, vec![], next(&ctx))));
    }

    #[test]
    fn duplicating_a_timer_places_a_stopped_copy_after_it() {
        let (ctx, show, mut state) = (egui::Context::default(), show(), HomeState::default());
        let mut sermon = Timer::new("Sermon".to_owned());
        (sermon.allow_overrun, sermon.clear_after_zero) = (true, true);
        sermon.start(Instant::now() - Duration::from_secs(20));
        let id = sermon.id;
        state.timers = vec![sermon, Timer::new("Walk-in".to_owned())];
        click(&ctx, &show, &mut state, egui::Id::unique(("timer more", id)), vec2(0.0, 0.0));
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        point(&ctx, &show, &mut state, place_of(&texts, "Duplicate"), true);
        let names: Vec<_> = state.timers.iter().map(|timer| timer.name.as_str()).collect();
        assert_eq!(names, ["Sermon", "Sermon 2", "Walk-in"]);
        let copy = &state.timers[1];
        assert!(state.timers[0].running());
        assert_ne!(copy.id, id);
        assert_eq!(copy.kind, state.timers[0].kind);
        assert!(copy.allow_overrun && copy.clear_after_zero);
        assert!(!copy.running());
        assert_eq!(copy.text(Instant::now(), 0), "00:05:00");
        assert!(state.timers_changed);
    }

    #[test]
    fn adding_a_timer_selects_its_name_on_the_next_frame() {
        let (ctx, show, mut state) = (egui::Context::default(), show(), HomeState::default());
        state.timers.push(Timer::new("Timer".to_owned()));
        click(&ctx, &show, &mut state, egui::Id::unique(("tab heading +", "Timers")), egui::Vec2::ZERO);
        let timer = &state.timers[1];
        assert_eq!(timer.name, "Timer 2");
        assert_eq!(state.timer_open, Some(timer.id));
        let name = egui::Id::unique(("timer name", timer.id));
        assert!(ctx.memory(|memory| memory.has_focus(name)));
        let words = vec![Event::Text("Prayer".to_owned())];
        frame(&ctx, &show, &mut state, words, next(&ctx));
        let enter = Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &show, &mut state, vec![enter], next(&ctx));
        assert_eq!(state.timers[1].name, "Prayer");
    }

    #[test]
    fn a_timer_renamed_takes_the_messages_that_show_it_along() {
        let key = |key: egui::Key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let ctx = egui::Context::default();
        let show = show();
        let mut state = HomeState::default();
        state.timers.push(Timer::new("Sermon".to_owned()));
        state.timers.push(Timer::new("Walk-in".to_owned()));
        let mut message = Message::new("Ends".to_owned());
        message.text = "Ends in {Timer: Sermon}".to_owned();
        state.messages.push(message);
        state.live_tab = 0;
        state.timer_open = Some(state.timers[0].id);
        let field = egui::Id::unique(("timer name", state.timers[0].id));
        let typing = |state: &mut HomeState, words: &str, end: egui::Key| {
            frame(&ctx, &show, state, vec![], next(&ctx));
            ctx.memory_mut(|memory| memory.request_focus(field));
            frame(&ctx, &show, state, vec![], next(&ctx));
            // Typed over the whole name.
            let all = vec![Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            }];
            frame(&ctx, &show, state, all, next(&ctx));
            frame(&ctx, &show, state, vec![Event::Text(words.to_owned())], next(&ctx));
            frame(&ctx, &show, state, vec![key(end)], next(&ctx));
            frame(&ctx, &show, state, vec![], next(&ctx));
        };
        // While it is typed, nothing changes; Return gives the timer and the message the name.
        typing(&mut state, "Preaching", egui::Key::Enter);
        assert_eq!(state.timers[0].name, "Preaching");
        assert_eq!(state.messages[0].text, "Ends in {Timer: Preaching}");
        assert!(state.timers_changed && state.messages_changed);
        // Escape puts the name back, and the message keeps it.
        typing(&mut state, "Talk", egui::Key::Escape);
        assert_eq!(state.timers[0].name, "Preaching");
        assert_eq!(state.messages[0].text, "Ends in {Timer: Preaching}");
        // Another timer's name is refused, and says so.
        typing(&mut state, "walk-in", egui::Key::Enter);
        assert_eq!(state.timers[0].name, "Preaching");
        assert_eq!(state.notices.refused(), Some("There is a timer called walk-in already."));
    }

    /// The middle of where `words` were drawn last (in a menu, when it is open).
    fn place_of(texts: &[(String, Rect)], words: &str) -> egui::Pos2 {
        texts
            .iter()
            .rfind(|(text, _)| text == words)
            .map(|(_, rect)| rect.center())
            .unwrap_or_else(|| panic!("{words} is drawn: {:?}", texts.iter().map(|(text, _)| text).collect::<Vec<_>>()))
    }

    /// Moves the pointer to `at`, and with `press` presses and lets go there, as the pointer
    /// would. Returns what the last frame drew.
    fn point(
        ctx: &egui::Context,
        show: &sp_engine::Show,
        state: &mut HomeState,
        at: egui::Pos2,
        press: bool,
    ) -> Vec<(String, Rect)> {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut frames = vec![vec![Event::PointerMoved(at)], vec![]];
        if press {
            frames.extend([vec![button(true)], vec![button(false)], vec![]]);
        }
        let mut texts = Vec::new();
        for events in frames {
            texts = frame(ctx, show, state, events, next(ctx));
        }
        texts
    }

    /// The Macros tab with one macro, Opening, doing these steps, its steps open; and a prop
    /// (Logo) and a message (Phones) for steps to name.
    fn opened(steps: Vec<ShowAction>) -> (egui::Context, HomeState, sp_model::Uuid) {
        let mut state = HomeState { live_tab: 3, ..HomeState::default() };
        state.props.push(crate::props::Prop::new("Logo".to_owned()));
        state.messages.push(Message::new("Phones".to_owned()));
        let mut made = crate::macros::Macro::new("Opening".to_owned());
        made.actions = steps;
        let id = made.id;
        state.macros.push(made);
        state.macro_open = Some(id);
        (egui::Context::default(), state, id)
    }

    /// Draws the new fold until its fields are in view.
    fn settled_macro_fold(ctx: &egui::Context, show: &sp_engine::Show, state: &mut HomeState) -> Vec<(String, Rect)> {
        for _ in 0..3 {
            frame(ctx, show, state, vec![], next(ctx));
        }
        frame(ctx, show, state, vec![], next(ctx))
    }

    /// Clicks the middle of what was drawn under `id` (or a point `nudge` from it), as the
    /// pointer would.
    fn click(ctx: &egui::Context, show: &sp_engine::Show, state: &mut HomeState, id: egui::Id, nudge: egui::Vec2) {
        let start = ctx.input(|input| input.time) + 0.1;
        frame(ctx, show, state, vec![], start);
        let at = ctx.read_response(id).expect("drawn").rect.center() + nudge;
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let frames = [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]];
        for (n, events) in frames.into_iter().enumerate() {
            frame(ctx, show, state, events, start + 0.1 * (n + 1) as f64);
        }
    }

    /// Where the cap of the line drawn under `id` stands for a share `along` of it (between the
    /// line's ends, as a range keeps its thumb), at its middle.
    fn along(ctx: &egui::Context, id: egui::Id, along: f32) -> egui::Pos2 {
        let rect = ctx.read_response(id).expect("drawn").rect;
        pos2(kit::fader_x(rect, along, kit::FADER_CAP), rect.center().y)
    }

    /// Presses at `from`, drags to `to` in a few steps, and lets go there, as the pointer would.
    fn drag(ctx: &egui::Context, show: &sp_engine::Show, state: &mut HomeState, from: egui::Pos2, to: egui::Pos2) {
        let start = ctx.input(|input| input.time) + 0.1;
        let button = |at, pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut frames = vec![vec![Event::PointerMoved(from)], vec![button(from, true)]];
        frames.extend((1..=4).map(|step| vec![Event::PointerMoved(from + (to - from) * (step as f32 / 4.0))]));
        frames.extend([vec![button(to, false)], vec![]]);
        for (n, events) in frames.into_iter().enumerate() {
            frame(ctx, show, state, events, start + 0.1 * (n + 1) as f64);
        }
    }

    /// Tracks of these names (their files never read) in the playlist shown, by their ids.
    fn tracks(state: &mut HomeState, names: &[&str]) -> Vec<sp_model::Uuid> {
        let tracks: Vec<crate::audio::Track> =
            names.iter().map(|name| crate::audio::Track::of(format!("{name}.wav").into())).collect();
        let ids = tracks.iter().map(|track| track.id).collect();
        state.audio.shown_mut().tracks = tracks;
        ids
    }

    /// The widths the tool tabs have in the right column: its narrow form's in the language in
    /// use, the wider form's at 1280 and 1366 points, and the usual one.
    fn tab_widths(ctx: &egui::Context) -> [f32; 4] {
        let mut narrow = 0.0;
        ctx.run_ui(RawInput::default(), |ui| narrow = crate::studio::right_least_narrow(ui, 2))
            .drop_without_applying_deltas();
        [narrow, 302.0, 320.0, crate::studio::RIGHT_WIDTH].map(|column| column - 2.0 * crate::small_window::RIGHT_INSET)
    }

    /// Every piece of text the tabs draw in a column `wide` across, laid out, with its place.
    fn laid(
        ctx: &egui::Context,
        show: &sp_engine::Show,
        state: &mut HomeState,
        wide: f32,
    ) -> Vec<(Arc<egui::Galley>, Rect)> {
        fn walk(shape: &egui::Shape, into: &mut Vec<(Arc<egui::Galley>, Rect)>) {
            match shape {
                egui::Shape::Text(text) => into.push((text.galley.clone(), text.visual_bounding_rect())),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for _ in 0..2 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(wide, 1400.0))),
                time: Some(next(ctx)),
                ..RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| live_tabs(ui, show, state, &mut |_| None));
            texts.clear();
            output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut texts));
            output.drop_without_applying_deltas();
        }
        texts
    }

    /// Whether what stands on `plate` stands well: its keys inside it, none over another, and
    /// every word on it either whole inside one key or clear of them all, and of the other words.
    fn stands_well(what: &str, plate: Rect, keys: &[Rect], texts: &[(Arc<egui::Galley>, Rect)]) {
        for (at, key) in keys.iter().enumerate() {
            assert!(plate.contains_rect(*key), "{what}: {key:?} in {plate:?}");
            assert!(key.width() >= crate::studio::LEAST_CLICK && key.height() >= crate::studio::LEAST_CLICK, "{what}");
            for other in &keys[at + 1..] {
                assert!(!key.shrink(0.01).intersects(other.shrink(0.01)), "{what}: {key:?} {other:?}");
            }
        }
        let on_it: Vec<_> =
            texts.iter().filter(|(_, at)| at.is_positive() && at.shrink(0.5).intersects(plate)).collect();
        for (at, (said, place)) in on_it.iter().enumerate() {
            let said = said.text();
            assert!(plate.contains_rect(*place), "{what}: {said} {place:?} leaves {plate:?}");
            for key in keys {
                let clear = key.contains_rect(*place) || !key.shrink(0.01).intersects(*place);
                assert!(clear, "{what}: {said} {place:?} runs over the edge of {key:?}");
            }
            for (other, over) in &on_it[at + 1..] {
                let apart = !place.shrink(0.5).intersects(over.shrink(0.5));
                assert!(apart, "{what}: {said} {place:?} runs into {} {over:?}", other.text());
            }
        }
    }

    /// In every language and every width of the column a timer's and a prop's card says its name
    /// (a short one whole, a long one cut short with enough of it to tell it by) beside or over
    /// its keys, which are all there; the cards of a tab are alike; and in the usual column they
    /// are what they always were.
    #[test]
    fn a_timers_and_a_props_card_say_their_names_in_every_width_of_the_column() {
        use crate::i18n::{Language, with_language};
        let long = "Countdown to the evening service in the small hall downstairs, with the choir";
        let names = ["Sermon", long, "Logo"];
        let show = show();
        for language in Language::ALL {
            with_language(language, || {
                let ctx = crate::studio::tests::styled();
                ctx.options_mut(|options| options.zoom_factor = 0.9);
                let mut state = HomeState::default();
                state.timers.extend(names.map(|name| Timer::new(name.to_owned())));
                // Two of them running, one of them for hours.
                state.timers[0].start(Instant::now());
                state.timers[1].kind = timers::Kind::Countdown { seconds: 12 * 3600 };
                state.timers[1].reset(0);
                state.timers[1].start(Instant::now());
                state.props.extend(names.map(|name| crate::props::Prop::new(name.to_owned())));
                state.props[1].auto_clear = Some(15);
                let timers: Vec<_> = state.timers.iter().map(|timer| timer.id).collect();
                let props: Vec<_> = state.props.iter().map(|prop| prop.id).collect();
                for wide in tab_widths(&ctx) {
                    for (tab, card, keys, ids) in [
                        (0, "timer card", &["timer reset", "timer start", "timer more"][..], &timers),
                        (2, "prop card", &["prop show", "prop more"][..], &props),
                    ] {
                        state.live_tab = tab;
                        let texts = laid(&ctx, &show, &mut state, wide);
                        let place = |id: egui::Id| ctx.read_response(id).expect("drawn").rect;
                        let mut talls = Vec::new();
                        for (id, name) in ids.iter().zip(names) {
                            let what = format!("{language:?}, {wide} wide, {card} {name}");
                            let plate = place(egui::Id::unique((card, *id)).with("card"));
                            let keys: Vec<Rect> = keys.iter().map(|key| place(egui::Id::unique((*key, *id)))).collect();
                            stands_well(&what, plate, &keys, &texts);
                            let (said, _) = texts
                                .iter()
                                .find(|(said, at)| said.text() == name && plate.contains(at.center()))
                                .unwrap_or_else(|| panic!("{what}: its name is on it"));
                            let shown: usize = said.rows.iter().map(|row| row.text().chars().count()).sum();
                            assert!(shown >= name.chars().count().min(6), "{what}: {shown} letters of it");
                            assert!(!said.elided || name == long, "{what}: whole");
                            talls.push(plate.height());
                        }
                        assert!(talls.iter().all(|tall| *tall == talls[0]), "{language:?}, {wide} wide: {talls:?}");
                        if wide >= 340.0 {
                            assert_eq!(talls[0], kit::CARD_TALL, "{language:?}: as it was in the usual column");
                        }
                    }
                }
            });
        }
    }

    /// The sizes and heights of the tab's cards called `names`, in a column `wide` across, each name
    /// checked: its rows part between words, and it is whole unless it is `too_long`.
    fn names_in_rows(
        ctx: &egui::Context,
        state: &mut HomeState,
        wide: f32,
        cards: &[(egui::Id, &str)],
        too_long: Option<&str>,
    ) -> (Vec<f32>, Vec<f32>) {
        let texts = laid(ctx, &show(), state, wide);
        let (mut sizes, mut talls) = (Vec::new(), Vec::new());
        for (card, name) in cards {
            let plate = ctx.read_response(card.with("card")).expect("drawn").rect;
            let (said, at) = texts
                .iter()
                .find(|(said, at)| said.text() == *name && plate.contains(at.center()))
                .unwrap_or_else(|| panic!("{name}, {wide} wide: on its card"));
            let rows: Vec<String> = said.rows.iter().map(|row| row.text()).collect();
            let what = format!("{name}, {wide} wide: {rows:?}");
            for two in rows.windows(2) {
                let (over, under) = (two[0].trim_end(), two[1].trim_start().trim_end_matches('\u{2026}'));
                assert!(name.contains(&format!("{over} {under}")), "{what}: broken inside a word");
                assert!(!two[1].starts_with(char::is_whitespace), "{what}: a row begins with a space");
            }
            assert_eq!(said.elided, too_long == Some(*name), "{what}");
            assert!(!said.elided || (rows.len() == 1 && rows[0].ends_with('\u{2026}')), "{what}: cut in one row");
            assert!(plate.contains_rect(*at), "{what}: {at:?} in {plate:?}");
            sizes.push(said.job.sections[0].format.font_id.size);
            talls.push(plate.height());
        }
        assert!(talls.iter().all(|tall| *tall == talls[0]), "{wide} wide: equally tall: {talls:?}");
        (sizes, talls)
    }

    /// No name breaks inside a word: a timer's cards are all laid out as their longest word needs,
    /// equally tall and with their names in one size, not under 11 points. The usual names of a service
    /// stand beside the time in the usual column, in the card's usual height; one with a longer word has
    /// a line of its own; and a word longer than that line is cut short, and makes no card taller.
    #[test]
    fn a_timers_name_never_breaks_inside_a_word() {
        let english = ["Announcements", "Communion", "Offering", "Kids check-in", "Second service"];
        let german = ["Abendmahl", "Ank\u{fc}ndigungen", "Kollekte", "Zweiter Gottesdienst"];
        let russian = ["Объявления", "Причастие", "Пожертвование", "Второе служение"];
        let short = ["Offering", "Sermon", "Kids check-in"];
        let endless = "Donaudampfschifffahrtselektrizit\u{e4}tenhauptbetriebswerkbauunterbeamter";
        let one_line = kit::CARD_TALL;
        let two_lines = kit::CARD_TALL + NAME_LINE + NAME_LINE_APART;
        // Each list, how tall its cards are in the usual column, and the sizes its names may have.
        for (names, tall, size) in [
            (&short[..], one_line, Some(NAME_SIZE)),
            (&["Communion", "Offering"][..], one_line, Some(NAME_SIZE)),
            (&english[..], one_line, None),
            (&german[..], one_line, None),
            (&russian[..], one_line, None),
            (&["Предупреждение", "Offering"][..], two_lines, Some(NAME_SIZE)),
            (&[endless, "Offering"][..], one_line, Some(NAME_SIZE)),
        ] {
            let ctx = crate::studio::tests::styled();
            let mut state = HomeState::default();
            state.timers.extend(names.iter().map(|name| Timer::new((*name).to_owned())));
            let cards: Vec<_> = state
                .timers
                .iter()
                .zip(names)
                .map(|(timer, name)| (egui::Id::unique(("timer card", timer.id)), *name))
                .collect();
            let too_long = names.contains(&endless).then_some(endless);
            let usual = crate::studio::RIGHT_WIDTH - 2.0 * crate::small_window::RIGHT_INSET;
            for wide in tab_widths(&ctx) {
                let (sizes, talls) = names_in_rows(&ctx, &mut state, wide, &cards, too_long);
                assert!(sizes.iter().all(|size| *size == sizes[0] && *size >= 11.0), "{names:?}: {sizes:?}");
                if wide == usual {
                    assert_eq!(talls[0], tall, "{names:?}");
                    assert!(size.is_none_or(|size| size == sizes[0]), "{names:?}: {sizes:?}");
                }
            }
        }
    }

    /// No row of a card's name begins with a space, in any width: also where the first row's words fill it
    /// and the space after them has no room. Nothing seen of a row is past the width. (Every tab's cards
    /// have their names from the same function; a timer's and a Translation screen's may take two rows.)
    #[test]
    fn no_row_of_a_cards_name_begins_with_a_space() {
        let names = [
            "Service starts",
            "Sermon",
            "Offering",
            "Kids check-in",
            "Announcements",
            "Baptism",
            "Communion",
            "Closing song",
            "Coffee",
            "Second service",
            "Gottesdienst beginnt",
            "Predigt",
            "Kollekte",
            "Kinderbetreuung",
            "Ankündigungen",
            "Taufe",
            "Abendmahl",
            "Schlusslied",
            "Kirchenkaffee",
            "Zweiter Gottesdienst",
            "Начало служения",
            "Проповедь",
            "Пожертвование",
            "Детское служение",
            "Объявления",
            "Крещение",
            "Причастие",
            "Заключительная песня",
            "Чай",
            "Второе служение",
            "Предупреждение",
            "Donaudampfschifffahrtsgesellschaftskapitän",
            "Start",
            "Kids",
            "Song",
            "Tea",
            "Prayer",
            "Choir",
            "Kids check-in downstairs",
        ];
        let ctx = crate::studio::tests::styled();
        crate::studio::tests::drawn(&ctx, vec![], |ui| {
            let mut in_two = 0;
            for name in names {
                for size in [11.0, 12.0, NAME_SIZE] {
                    for (half_points, rows) in (80..400).flat_map(|wide| [(wide, 1), (wide, 2)]) {
                        let width = half_points as f32 / 2.0;
                        let said = card_name(ui, name, semibold(size), width, rows);
                        let what = format!("{name}, {size} points, {width} wide, at most {rows} rows");
                        assert!(said.rows.len() <= rows, "{what}: {}", said.rows.len());
                        in_two += usize::from(said.rows.len() == 2);
                        for row in &said.rows {
                            assert!(!row.text().starts_with(char::is_whitespace), "{what}: {:?}", row.text());
                            let seen = row.glyphs.iter().rfind(|glyph| !glyph.chr.is_whitespace()).expect("a word");
                            // (egui lets a row be half a point wider, and puts its letters on whole pixels.)
                            let past = seen.max_x() - width;
                            assert!(said.elided || past <= 1.0, "{what}: {:?}, {past} past it", row.text());
                        }
                    }
                }
            }
            assert!(in_two > 500, "{in_two} names in two rows");
        })
        .drop_without_applying_deltas();
    }

    /// The timers' cards keep their shape while a longer name is typed in a timer's field, and while
    /// timers run; they take the one the new name needs once it is kept.
    #[test]
    fn the_timers_cards_keep_their_shape_while_a_name_is_typed_or_a_timer_runs() {
        let ctx = crate::studio::tests::styled();
        let show = show();
        let mut state = HomeState::default();
        state.timers.extend(["Sermon", "Offering"].map(|name| Timer::new(name.to_owned())));
        let ids = [state.timers[0].id, state.timers[1].id];
        state.timer_open = Some(ids[0]);
        // Of each card: its height and the places of its keys in it, in tenths of a point.
        let shape = |ctx: &egui::Context| {
            ids.map(|id| {
                let place = |id: egui::Id| ctx.read_response(id).expect("drawn").rect;
                let card = place(egui::Id::unique(("timer card", id)).with("card"));
                let tenths = |length: f32| (length * 10.0).round() as i32;
                let keys = ["timer reset", "timer start", "timer more"].map(|key| {
                    let at = place(egui::Id::unique((key, id))).min - card.min;
                    (tenths(at.x), tenths(at.y))
                });
                (tenths(card.height()), keys)
            })
        };
        let key = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        (0..3).for_each(|_| drop(frame(&ctx, &show, &mut state, vec![], next(&ctx))));
        let usual = shape(&ctx);
        // Running, one of them for hours.
        state.timers[1].kind = timers::Kind::Countdown { seconds: 12 * 3600 };
        state.timers[1].reset(0);
        state.timers.iter_mut().for_each(|timer| timer.start(Instant::now()));
        (0..3).for_each(|_| drop(frame(&ctx, &show, &mut state, vec![], next(&ctx))));
        assert_eq!(shape(&ctx), usual, "running");
        // Typed letter by letter over the whole name.
        ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique(("timer name", ids[0]))));
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        frame(&ctx, &show, &mut state, vec![key(egui::Key::A, Modifiers::COMMAND)], next(&ctx));
        let long = "Предупреждение";
        for letter in long.chars() {
            frame(&ctx, &show, &mut state, vec![Event::Text(letter.to_string())], next(&ctx));
            assert_eq!(shape(&ctx), usual, "typed as far as {letter}");
        }
        assert_eq!(state.timers[0].name, "Sermon", "not kept yet");
        frame(&ctx, &show, &mut state, vec![key(egui::Key::Enter, Modifiers::NONE)], next(&ctx));
        (0..2).for_each(|_| drop(frame(&ctx, &show, &mut state, vec![], next(&ctx))));
        assert_eq!(state.timers[0].name, long);
        let kept = shape(&ctx);
        assert_eq!(kept[0], kept[1], "alike");
        assert!(kept[0].0 > usual[0].0, "a line for the name");
    }

    /// A Translation screen's name, which may take two rows, breaks between words only too.
    #[test]
    fn a_translation_screens_name_never_breaks_inside_a_word() {
        let names = ["Gemeindeversammlungssaal\u{fc}bertragung im Untergeschoss", "Hall two"];
        let screens: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(at, name)| crate::voxlive::Screen {
                id: format!("abc234{at}"),
                name: (*name).to_owned(),
                url: format!("https://voxlive.app/listen/grace/screen/abc234{at}"),
                ..Default::default()
            })
            .collect();
        let show = sp_engine::Show::new(vec![Arc::new(crate::voxlive::item(&screens))]);
        let ctx = crate::studio::tests::styled();
        let mut state = HomeState { voxlive_slot: Some(0), live_tab: 6, ..HomeState::default() };
        state.voxlive.screens = screens;
        for wide in tab_widths(&ctx) {
            let texts = laid(&ctx, &show, &mut state, wide);
            for name in names {
                let (said, _) = texts.iter().find(|(said, _)| said.text().contains(name)).expect("its name");
                let rows: Vec<String> = said.rows.iter().map(|row| row.text()).collect();
                for two in rows.windows(2) {
                    let (over, under) = (two[0].trim_end(), two[1].trim_start().trim_end_matches('\u{2026}'));
                    assert!(said.text().contains(&format!("{over} {under}")), "{wide} wide: {rows:?}");
                    assert!(!two[1].starts_with(char::is_whitespace), "{wide} wide: {rows:?}");
                }
            }
        }
    }

    /// The name of a timer, a message, a prop or a macro that is cut short on its card shows whole on
    /// hover, with Quick Help off; a name that is whole shows nothing.
    #[test]
    fn a_cards_name_that_is_cut_short_shows_whole_on_hover() {
        let long = "Countdown to the evening service in the small hall downstairs, with the choir";
        let show = show();
        for tab in 0..4 {
            let ctx = crate::studio::tests::styled();
            ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
            let mut state = HomeState { live_tab: tab, ..HomeState::default() };
            for name in [long, "Logo"] {
                match tab {
                    0 => state.timers.push(Timer::new(name.to_owned())),
                    1 => state.messages.push(Message::new(name.to_owned())),
                    2 => state.props.push(crate::props::Prop::new(name.to_owned())),
                    _ => state.macros.push(crate::macros::Macro::new(name.to_owned())),
                }
            }
            for (name, times) in [(long, 2), ("Logo", 1)] {
                frame(&ctx, &show, &mut state, vec![], next(&ctx));
                let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
                let at = texts.iter().find(|(said, _)| said == name).expect("on its card").1;
                let on_it = pos2(at.min.x + 10.0, at.center().y);
                point(&ctx, &show, &mut state, on_it, false);
                // (A moment at rest, for the tip to come.)
                let texts = (0..4).map(|_| frame(&ctx, &show, &mut state, vec![], next(&ctx))).last().expect("drawn");
                let said = texts.iter().filter(|(said, _)| said == name).count();
                assert_eq!(said, times, "tab {tab}: {name}: {texts:?}");
            }
        }
    }

    /// The figures of a timer over by hours, the longest there are, fit their readout in the
    /// narrowest column too.
    #[test]
    fn a_timers_readout_holds_its_longest_time_in_the_narrowest_column() {
        let ctx = crate::studio::tests::styled();
        ctx.options_mut(|options| options.zoom_factor = 0.9);
        let show = show();
        let mut state = HomeState::default();
        state.timers.push(Timer::new("Sermon".to_owned()));
        let id = state.timers[0].id;
        let wide = crate::studio::LEFT_WIDTH - 2.0 * crate::small_window::RIGHT_INSET;
        laid(&ctx, &show, &mut state, wide);
        let mut figures = 0.0;
        ctx.run_ui(RawInput::default(), |ui| {
            figures = spaced(ui, "-00:00:00", fixed(17.0), TEXT, 0.0).size().x;
        })
        .drop_without_applying_deltas();
        laid(&ctx, &show, &mut state, wide);
        let place = |id: egui::Id| ctx.read_response(id).expect("drawn").rect;
        let row = kit::Card::new(egui::Id::unique("measured")).lamp(None);
        let card = place(egui::Id::unique(("timer card", id)).with("card"));
        let row_left = card.max.x - 8.0 - row.head_width(card.width());
        let room = place(egui::Id::unique(("timer reset", id))).min.x - TIMER_GAP - row_left;
        assert!(room >= figures + 4.0, "{figures} in {room}");
    }

    /// The audio player in every language and every width of the column: its five keys and the
    /// three that say how tracks follow stand inside it, apart, each with its name whole.
    #[test]
    fn the_audio_players_keys_stand_inside_it_in_every_width_of_the_column() {
        use crate::i18n::{Language, with_language};
        let show = show();
        for language in Language::ALL {
            with_language(language, || {
                let ctx = crate::studio::tests::styled();
                ctx.options_mut(|options| options.zoom_factor = 0.9);
                let mut state = HomeState { live_tab: 5, ..HomeState::default() };
                state.audio_playing.track = Some(tracks(&mut state, &["Walk-in", "Prelude"])[0]);
                for wide in tab_widths(&ctx) {
                    let what = format!("{language:?}, {wide} wide");
                    let texts = laid(&ctx, &show, &mut state, wide);
                    let place = |id: &str| ctx.read_response(egui::Id::unique(id)).expect("drawn").rect;
                    let keys = [
                        "audio previous",
                        "audio back",
                        "audio play",
                        "audio forward",
                        "audio next",
                        "audio through",
                        "audio shuffle",
                        "audio loop",
                    ]
                    .map(place);
                    // From the level's row to the crossfade's, and the player's padding of 12.
                    let block = Rect::from_min_max(
                        pos2(12.0, keys[0].min.y - 4.0),
                        pos2(wide - 12.0, place("audio crossfade").min.y),
                    )
                    .expand(0.01);
                    for (at, key) in keys.iter().enumerate() {
                        assert!(block.contains_rect(*key), "{what}: {key:?} in {block:?}");
                        assert!(key.width() >= crate::studio::LEAST_CLICK, "{what}: {key:?}");
                        for other in &keys[at + 1..] {
                            assert!(!key.shrink(0.01).intersects(other.shrink(0.01)), "{what}: {key:?} {other:?}");
                        }
                    }
                    let modes = [
                        t("tools.audio.through", "Play through"),
                        t("tools.audio.shuffle", "Shuffle"),
                        t("tools.audio.loop", "Loop"),
                    ];
                    for (words, key) in ["\u{2212}15", "+15"]
                        .into_iter()
                        .zip([keys[1], keys[3]])
                        .chain(modes.into_iter().zip(keys[5..].iter().copied()))
                    {
                        let inside = texts.iter().any(|(said, at)| said.text() == words && key.contains_rect(*at));
                        assert!(inside, "{what}: {words} whole in {key:?}");
                    }
                    if wide >= 340.0 {
                        assert_eq!(keys[..5].iter().map(Rect::width).sum::<f32>().round(), 210.0, "{what}: as made");
                        assert!(keys[5..].iter().all(|key| key.min.y == keys[5].min.y), "{what}: one row");
                    }
                }
            });
        }
    }

    #[test]
    fn audio_transport_keys_share_a_centre_line_with_a_larger_play_key() {
        let show = show();
        let mut state = HomeState { live_tab: 5, ..HomeState::default() };
        state.audio_playing.track = Some(tracks(&mut state, &["One", "Two"])[0]);
        let ctx = egui::Context::default();
        let (_, blocks) = drawn(&ctx, &show, &mut state, vec![], 0.0);
        let faces = ["audio previous", "audio back", "audio play", "audio forward", "audio next"].map(|name| {
            let key = ctx.read_response(egui::Id::unique(name)).expect("transport key").rect;
            blocks
                .iter()
                .find_map(|(face, fill)| {
                    (*fill == kit::KEY && face.min == key.min && face.width() == key.width()).then_some(*face)
                })
                .expect("the key's face")
        });
        assert_eq!(faces[2].size(), vec2(50.0, 36.0));
        for (at, face) in faces.iter().enumerate() {
            if at != 2 {
                assert_eq!(face.size(), vec2(40.0, 32.0));
            }
            assert_eq!(face.center().y, faces[2].center().y);
        }
        assert!(faces.windows(2).all(|pair| pair[1].min.x - pair[0].max.x == 8.0));
    }

    #[test]
    fn audio_heading_holds_the_add_key_and_the_playlist_row_follows_the_player() {
        let show = show();
        let mut state = HomeState { live_tab: 5, ..HomeState::default() };
        state.audio.shown_mut().name = "Walk-in".to_owned();
        let id = tracks(&mut state, &["Prelude"])[0];
        let ctx = egui::Context::default();
        let texts = frame(&ctx, &show, &mut state, vec![], 0.0);
        let rect = |id| ctx.read_response(id).expect("drawn").rect;
        let plus = rect(egui::Id::unique(("tab heading +", "Audio")));
        let picker = rect(egui::Id::unique("audio playlist picker"));
        let more = rect(egui::Id::unique("audio playlist more"));
        let fade = rect(egui::Id::unique("audio crossfade"));
        let track = rect(egui::Id::unique(("audio track", id)));
        let add_tracks = rect(egui::Id::unique("audio add tracks"));
        assert!(plus.y_range().contains(place_of(&texts, "AUDIO").y));
        assert!(plus.max.y < fade.min.y);
        assert!(fade.max.y < picker.min.y && fade.max.y < more.min.y);
        assert!(picker.contains(place_of(&texts, "Walk-in")));
        let caption = place_of(&texts, "PLAYLIST");
        assert!(picker.y_range().contains(caption.y) && caption.x < picker.min.x);
        assert!(picker.max.y < track.min.y && more.max.y < track.min.y);
        assert!(track.max.y < add_tracks.min.y);
        assert_eq!(track.x_range(), add_tracks.x_range());
    }

    #[test]
    fn play_through_draws_a_held_face_only_while_on() {
        let show = show();
        let mut state = HomeState { live_tab: 5, ..HomeState::default() };
        let ctx = egui::Context::default();
        let id = egui::Id::unique("audio through");
        for (step, (on, fill, offset)) in
            [(false, kit::KEY, 0.0), (true, kit::SEL, 1.0), (false, kit::KEY, 0.0)].into_iter().enumerate()
        {
            let (_, blocks) = drawn(&ctx, &show, &mut state, vec![Event::PointerMoved(pos2(2.0, 2.0))], next(&ctx));
            let key = ctx.read_response(id).expect("Play through").rect;
            assert_eq!(state.audio.through, on);
            assert!(blocks.iter().any(|(face, colour)| {
                *colour == fill
                    && face.x_range() == key.x_range()
                    && face.min.y == key.min.y + offset
                    && face.height() == 26.0
            }));
            if !on {
                assert!(!blocks.iter().any(|(face, colour)| *colour == kit::SEL && face.contains(key.center())));
            }
            if step < 2 {
                click(&ctx, &show, &mut state, id, egui::Vec2::ZERO);
                assert!(state.audio_changed);
                state.audio_changed = false;
            }
        }
    }

    #[test]
    fn the_playing_audio_track_replaces_its_number_with_a_green_play_mark() {
        let show = show();
        let mut state = HomeState { live_tab: 5, ..HomeState::default() };
        let ids = tracks(&mut state, &["One", "Two", "Three"]);
        let ctx = egui::Context::default();
        let idle = frame(&ctx, &show, &mut state, vec![], 0.0);
        for number in ["01", "02", "03"] {
            place_of(&idle, number);
        }
        state.audio_playing.track = Some(ids[1]);
        let output = draw_output(&ctx, &show, &mut state, vec![], next(&ctx));
        use crate::studio::tests::place_of as text_place;
        assert!(text_place(&output, "01").is_some() && text_place(&output, "03").is_some());
        assert!(text_place(&output, "02").is_none());
        let row = ctx.read_response(egui::Id::unique(("audio track", ids[1]))).expect("playing row").rect;
        assert!(output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Path(mark)
                if mark.fill == kit::OK && mark.points.len() == 3 && mark.points.iter().all(|point| row.contains(*point)))
        }));
        output.drop_without_applying_deltas();
    }

    #[test]
    fn audio_menus_offer_rename_and_remove_for_tracks_and_rename_and_delete_for_playlists() {
        let show = show();
        let mut state = HomeState { live_tab: 5, ..HomeState::default() };
        let id = tracks(&mut state, &["Prelude"])[0];
        for (menu, rows) in [
            (egui::Id::unique(("audio track more", id)), &["Rename", file_window::label(), "Remove"][..]),
            (egui::Id::unique("audio playlist more"), &["Rename", "Delete…"][..]),
        ] {
            let ctx = egui::Context::default();
            let before = frame(&ctx, &show, &mut state, vec![], 0.0);
            click(&ctx, &show, &mut state, menu, egui::Vec2::ZERO);
            let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
            let mut labels = texts.iter().map(|(text, _)| text.as_str());
            for (label, _) in &before {
                assert_eq!(labels.next(), Some(label.as_str()));
            }
            assert_eq!(labels.collect::<Vec<_>>(), rows);
        }
    }

    #[test]
    fn dragging_the_level_sets_the_volume_where_it_is_let_go() {
        let show = show();
        let mut state = HomeState { live_tab: 5, audio_volume: 0.5, ..HomeState::default() };
        let ctx = egui::Context::default();
        frame(&ctx, &show, &mut state, vec![], 0.0);
        let level = egui::Id::unique("audio level");
        // From the handle (a third of the way, as the line goes to 150%) to nine tenths along.
        drag(&ctx, &show, &mut state, along(&ctx, level, 0.5 / 1.5), along(&ctx, level, 0.9));
        let Some(AudioRequest::Volume(volume)) = state.audio_request else { panic!("{:?}", state.audio_request) };
        assert!((volume - 1.35).abs() < 0.02, "{volume}");
        assert_eq!(state.audio_volume, volume);
    }

    /// As a range's thumb: a click on the level's cap leaves it where it is; pressed on the
    /// cap and moved, the cap's middle goes under the pointer.
    #[test]
    fn a_press_on_the_levels_cap_moves_it_only_when_the_pointer_moves() {
        let show = show();
        let mut state = HomeState { live_tab: 5, audio_volume: 0.75, ..HomeState::default() };
        let ctx = egui::Context::default();
        frame(&ctx, &show, &mut state, vec![], 0.0);
        let level = egui::Id::unique("audio level");
        // Half way: 75% of the line's 150%.
        let on_cap = along(&ctx, level, 0.5) + vec2(4.0, 0.0);
        drag(&ctx, &show, &mut state, on_cap, on_cap);
        assert!(state.audio_request.is_none(), "{:?}", state.audio_request);
        assert_eq!(state.audio_volume, 0.75);
        // Nor a tap: pressed and let go in one frame.
        let button = |pressed| Event::PointerButton {
            pos: on_cap,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &show, &mut state, vec![Event::PointerMoved(on_cap)], next(&ctx));
        frame(&ctx, &show, &mut state, vec![button(true), button(false)], next(&ctx));
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert!(state.audio_request.is_none(), "{:?}", state.audio_request);
        drag(&ctx, &show, &mut state, on_cap, along(&ctx, level, 0.8));
        let Some(AudioRequest::Volume(volume)) = state.audio_request else { panic!("{:?}", state.audio_request) };
        assert!((volume - 1.2).abs() < 0.005, "{volume}");
    }

    #[test]
    fn loop_stands_beside_shuffle_clear_of_the_crossfade_and_switches_on_and_off() {
        use crate::i18n::{Language, with_language};
        for language in Language::ALL {
            with_language(language, || {
                let show = show();
                let mut state = HomeState { live_tab: 5, ..HomeState::default() };
                let ctx = egui::Context::default();
                let texts = frame(&ctx, &show, &mut state, vec![], 0.0);
                let rect = |name: &str| ctx.read_response(egui::Id::unique(name)).expect("drawn").rect;
                let (through, shuffle, looping, fade) =
                    (rect("audio through"), rect("audio shuffle"), rect("audio loop"), rect("audio crossfade"));
                // In a row, none over another, within the column.
                assert!(through.max.x <= shuffle.min.x && shuffle.max.x <= looping.min.x, "{language:?}");
                assert!(looping.max.x <= 340.0 && fade.max.x <= 340.0, "{language:?}: {looping:?} {fade:?}");
                assert!((looping.center().y - shuffle.center().y).abs() < 0.5);
                // The crossfade in the row under them, with its word.
                assert!(fade.min.y >= looping.max.y, "{language:?}: {fade:?} under {looping:?}");
                let word = crate::i18n::t("tools.audio.crossfade", "CROSSFADE");
                let (_, at) = texts.iter().find(|(text, _)| text.contains(word)).expect("the crossfade's word");
                assert!(at.max.x < fade.min.x && at.min.y >= looping.max.y, "{language:?}: {at:?}");
                // A click switches it on, to be saved, and another off.
                assert!(!state.audio.looping);
                click(&ctx, &show, &mut state, egui::Id::unique("audio loop"), vec2(0.0, 0.0));
                assert!(state.audio.looping && state.audio_changed, "{language:?}");
                state.audio_changed = false;
                click(&ctx, &show, &mut state, egui::Id::unique("audio loop"), vec2(0.0, 0.0));
                assert!(!state.audio.looping && state.audio_changed);
            });
        }
    }

    #[test]
    fn dragging_the_place_in_a_track_jumps_by_the_difference() {
        use std::time::Duration;
        let show = show();
        let mut state = HomeState { live_tab: 5, ..HomeState::default() };
        let ids = tracks(&mut state, &["One", "Two"]);
        state.audio_playing = crate::audio::Playing {
            track: Some(ids[0]),
            position: Duration::from_secs(30),
            length: Some(Duration::from_secs(100)),
            paused: false,
        };
        let ctx = egui::Context::default();
        frame(&ctx, &show, &mut state, vec![], 0.0);
        let seek = egui::Id::unique("audio seek");
        drag(&ctx, &show, &mut state, along(&ctx, seek, 0.3), along(&ctx, seek, 0.6));
        let Some(AudioRequest::Skip(by)) = state.audio_request else { panic!("{:?}", state.audio_request) };
        assert!((by - 30.0).abs() < 1.0, "{by}");
    }

    #[test]
    fn a_track_dragged_below_another_moves_there() {
        let show = show();
        let mut state = HomeState { live_tab: 5, ..HomeState::default() };
        let ids = tracks(&mut state, &["One", "Two", "Three"]);
        let ctx = egui::Context::default();
        frame(&ctx, &show, &mut state, vec![], 0.0);
        let row = |id| ctx.read_response(egui::Id::unique(("audio track", id))).expect("drawn").rect;
        // From the first row's name to the lower half of the last.
        let from = row(ids[0]).left_center() + vec2(60.0, 0.0);
        let to = row(ids[2]).center() + vec2(-40.0, 10.0);
        drag(&ctx, &show, &mut state, from, to);
        let order: Vec<sp_model::Uuid> = state.audio.shown().tracks.iter().map(|track| track.id).collect();
        assert_eq!(order, vec![ids[1], ids[2], ids[0]]);
        assert_eq!(state.audio_request, None, "a drag plays nothing");
    }

    #[test]
    fn a_new_audio_playlist_is_shown_with_its_name_ready_to_type() {
        let show = show();
        let mut state = HomeState { live_tab: 5, ..HomeState::default() };
        let ctx = egui::Context::default();
        let before = state.audio.playlists.len();
        click(&ctx, &show, &mut state, egui::Id::unique(("tab heading +", "Audio")), vec2(0.0, 0.0));
        assert_eq!(state.audio.playlists.len(), before + 1);
        assert_eq!(state.audio.current, before, "the new one is shown");
        assert_eq!(state.audio.shown().name, "New Audio Playlist");
        assert!(state.audio_changed);
        let field = egui::Id::unique("audio playlist renaming").with(state.audio.shown().id);
        assert!(ctx.memory(|memory| memory.has_focus(field)), "its name is ready to type");
        frame(&ctx, &show, &mut state, vec![Event::Text("Walk-in music".to_owned())], next(&ctx));
        frame(&ctx, &show, &mut state, vec![crate::studio::tests::key(egui::Key::Enter)], next(&ctx));
        assert_eq!(state.audio.shown().name, "Walk-in music", "typing replaces the selected name");
    }

    #[test]
    fn a_macro_runs_from_its_run_key_and_not_from_its_name() {
        let show = show();
        let mut state = HomeState { live_tab: 3, ..HomeState::default() };
        let mut made = crate::macros::Macro::new("Opening".to_owned());
        made.actions = vec![ShowAction::Clear { what: sp_model::ClearWhat::All }];
        let id = made.id;
        state.macros.push(made);
        let ctx = egui::Context::default();
        frame(&ctx, &show, &mut state, vec![], 0.0);
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        point(&ctx, &show, &mut state, place_of(&texts, "Opening"), true);
        assert_eq!(state.macro_open, Some(id), "the name opens the steps");
        assert!(state.actions_to_run.is_empty());
        click(&ctx, &show, &mut state, egui::Id::unique(("macro run", id)), egui::Vec2::ZERO);
        assert_eq!(state.actions_to_run.len(), 1);
        assert_eq!(state.macro_open, Some(id), "Run leaves the steps open");
    }

    /// The key that runs a macro stands beside its name on its card, and the key of a stage layout
    /// on its tile; gone with the key.
    #[test]
    fn a_macros_card_and_a_layouts_tile_show_their_key() {
        use crate::key_table::ShowKey;
        use crate::screens::{Output, Screen};
        let show = show();
        let (ctx, mut state, id) = opened(Vec::new());
        state.screens = vec![Screen::stage("Band".to_owned(), Output::Window)];
        let layout = state.stage_layouts[0].id;
        state.keys.set(ShowKey::Home, KeyAction::RunMacro(id));
        state.keys.set(ShowKey::End, KeyAction::StageLayout(layout));
        let drawn = |state: &mut HomeState, cap: &str| {
            let texts = frame(&ctx, &show, state, vec![], next(&ctx));
            texts.into_iter().find(|(words, _)| words == cap).map(|(_, rect)| rect)
        };
        let at = drawn(&mut state, "Home").expect("the macro\u{2019}s key");
        let run = ctx.read_response(egui::Id::unique(("macro run", id))).expect("drawn").rect;
        assert!(at.max.x < run.min.x, "clear of Run");
        assert!(drawn(&mut state, "End").is_none(), "the layout\u{2019}s key is on its tab");
        state.live_tab = 4;
        let at = drawn(&mut state, "End").expect("the layout\u{2019}s key");
        let tile = ctx.read_response(egui::Id::unique(("stage layout tile", layout))).expect("drawn").rect;
        assert!(tile.contains_rect(at), "on its own tile");
        state.keys.reset();
        assert!(drawn(&mut state, "End").is_none());
    }

    #[test]
    fn only_one_macro_card_folds_out_at_a_time() {
        let show = show();
        let (ctx, mut state, first) = opened(Vec::new());
        let second = crate::macros::Macro::new("Closing".to_owned());
        let closing = egui::Id::unique(("macro card", second.id)).with("card");
        let second_id = second.id;
        state.macros.push(second);
        // Give the first fold time to grow before aiming at the card below it.
        settled_macro_fold(&ctx, &show, &mut state);
        assert_eq!(state.macro_open, Some(first));
        click(&ctx, &show, &mut state, closing, egui::Vec2::ZERO);
        assert_eq!(state.macro_open, Some(second_id));
        click(&ctx, &show, &mut state, closing, egui::Vec2::ZERO);
        assert_eq!(state.macro_open, None);
        assert!(!state.macros_changed);
    }

    #[test]
    fn a_macros_colour_menu_names_every_colour_and_changes_its_lamp() {
        let show = show();
        let (ctx, mut state, id) = opened(Vec::new());
        let key = egui::Id::unique(("macro colour", id));
        let lamp = egui::Id::unique(("macro card", id)).with("card lamp");
        settled_macro_fold(&ctx, &show, &mut state);
        let colour = || ctx.data(|data| data.get_temp::<Color32>(lamp.with("lamp colour")));
        assert_eq!(colour(), Some(crate::home::color32(state.macros[0].color)));
        assert_eq!(kit::lit_amount(&ctx, lamp, true, kit::Pace::Lamp), 1.0);
        click(&ctx, &show, &mut state, key, egui::Vec2::ZERO);
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        let names = crate::macros::COLORS.map(|((_, english), _)| english);
        let centres = names.map(|words| place_of(&texts, words));
        assert!(centres.windows(2).all(|pair| pair[0].y < pair[1].y));
        let chosen = 3;
        point(&ctx, &show, &mut state, centres[chosen], true);
        let wanted = crate::macros::COLORS[chosen].1;
        assert_eq!(state.macros[0].color, wanted);
        assert_eq!(colour(), Some(crate::home::color32(wanted)));
        assert!(state.macros_changed);
    }

    #[test]
    fn a_macros_three_menu_rows_include_startup_and_the_card_reads_it() {
        use sp_model::ClearWhat::{All, Media, Slide};
        let show = show();
        let (ctx, mut state, id) = opened(clearing(&[All, Media, Slide]));
        state.macro_open = None;
        let more = egui::Id::unique(("macro more", id));
        let card = egui::Id::unique(("macro card", id)).with("card");
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        place_of(&texts, "3 steps");
        click(&ctx, &show, &mut state, more, egui::Vec2::ZERO);
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        let head = ctx.read_response(card).expect("drawn").rect;
        let rows: Vec<_> =
            texts.iter().filter(|(_, rect)| rect.center().y > head.max.y).map(|(words, _)| words.as_str()).collect();
        let startup = "Run When SoftPresenter Opens";
        assert_eq!(rows, [startup, "Duplicate", "Delete"]);
        let texts = point(&ctx, &show, &mut state, place_of(&texts, startup), true);
        assert!(state.macros[0].on_startup);
        assert!(state.macros_changed);
        assert!(state.actions_to_run.is_empty());
        let subtitle = place_of(&texts, "3 steps · when SoftPresenter opens");
        assert!(head.contains(subtitle));
        assert!(subtitle.y > place_of(&texts, "Opening").y);
    }

    #[test]
    fn adding_macros_names_them_opens_the_fold_and_selects_the_name() {
        let (ctx, show, mut state) =
            (egui::Context::default(), show(), HomeState { live_tab: 3, ..HomeState::default() });
        let add = egui::Id::unique(("tab heading +", "Macros"));
        for (index, expected) in ["Macro", "Macro 2"].into_iter().enumerate() {
            click(&ctx, &show, &mut state, add, egui::Vec2::ZERO);
            assert_eq!(state.macros.len(), index + 1);
            let made = &state.macros[index];
            assert_eq!(made.name, expected);
            assert_eq!(state.macro_open, Some(made.id));
            let name = egui::Id::unique(("macro name", made.id));
            assert!(ctx.memory(|memory| memory.has_focus(name)));
        }
        frame(&ctx, &show, &mut state, vec![Event::Text("Prayer".to_owned())], next(&ctx));
        assert_eq!(state.macros[1].name, "Macro 2", "typing changes the draft");
        let enter = crate::studio::tests::key(egui::Key::Enter);
        frame(&ctx, &show, &mut state, vec![enter], next(&ctx));
        assert_eq!(state.macros[1].name, "Prayer");
    }

    #[test]
    fn a_click_on_a_timer_card_opens_its_settings_and_a_click_on_one_of_its_keys_does_only_that() {
        let show = show();
        let mut state = HomeState { live_tab: 0, ..HomeState::default() };
        state.timers.push(Timer::new("Sermon".to_owned()));
        state.timers.push(Timer::new("Walk-in".to_owned()));
        let (sermon, walk_in) = (state.timers[0].id, state.timers[1].id);
        let ctx = egui::Context::default();
        frame(&ctx, &show, &mut state, vec![], 0.0);
        let card = |id| egui::Id::unique(("timer card", id)).with("card");
        // A click on the card itself, on its name at its left.
        let on_card =
            |ctx: &egui::Context, state: &mut HomeState, id| click(ctx, &show, state, card(id), vec2(-100.0, 0.0));
        // A key does only its own thing: Start starts the timer, Reset puts it back, and no
        // settings open.
        click(&ctx, &show, &mut state, egui::Id::unique(("timer start", sermon)), vec2(0.0, 0.0));
        assert!(state.timers[0].running(), "Start started it");
        assert_eq!(state.timer_open, None, "and opened nothing");
        click(&ctx, &show, &mut state, egui::Id::unique(("timer reset", sermon)), vec2(0.0, 0.0));
        assert!(!state.timers[0].running(), "Reset reset it");
        assert_eq!(state.timer_open, None, "and opened nothing");
        // A click on the card opens its settings; another folds them away; a click on another
        // card opens that one's instead.
        on_card(&ctx, &mut state, sermon);
        assert_eq!(state.timer_open, Some(sermon), "a click on the card opens its settings");
        on_card(&ctx, &mut state, sermon);
        assert_eq!(state.timer_open, None, "a second click on it folds them away");
        on_card(&ctx, &mut state, walk_in);
        assert_eq!(state.timer_open, Some(walk_in));
        on_card(&ctx, &mut state, sermon);
        assert_eq!(state.timer_open, Some(sermon), "a click on another card opens that one's");
        // While its settings are open, its keys go on doing only their own thing.
        click(&ctx, &show, &mut state, egui::Id::unique(("timer start", sermon)), vec2(0.0, 0.0));
        assert!(state.timers[0].running(), "Start started it");
        assert_eq!(state.timer_open, Some(sermon), "and didn't fold the settings away");
        // The fold stays open when ⋯ opens its menu.
        let fold = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert!(fold.iter().any(|(words, _)| words == "COUNTS"), "the settings are drawn");
        assert!(!fold.iter().any(|(words, _)| words == "Done"), "the fold has no Done key");
        assert!(ctx.read_response(egui::Id::unique(("timer done", sermon))).is_none());
        click(&ctx, &show, &mut state, egui::Id::unique(("timer more", sermon)), vec2(0.0, 0.0));
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert!(texts.iter().any(|(words, _)| words == "Duplicate"));
        assert!(texts.iter().any(|(words, _)| words == "Delete"));
        assert!(!texts.iter().any(|(words, _)| words == "Edit…"));
        assert_eq!(state.timer_open, Some(sermon), "⋯ opened its menu only");
        click(&ctx, &show, &mut state, egui::Id::unique(("timer more", sermon)), vec2(0.0, 0.0));
        on_card(&ctx, &mut state, sermon);
        assert_eq!(state.timer_open, None, "a click on the card folds them away");
        // A double-click, as those used to opening the settings give, opens them too: its first
        // click did, and its second changes nothing.
        // One frame first: the fold just made moves the cards up, and the place must be this one's.
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        let at = ctx.read_response(card(walk_in)).expect("drawn").rect.center() + vec2(-100.0, 0.0);
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let time = next(&ctx);
        let frames = [
            vec![Event::PointerMoved(at)],
            vec![press(true)],
            vec![press(false)],
            vec![press(true)],
            vec![press(false)],
            vec![],
        ];
        for (n, events) in frames.into_iter().enumerate() {
            frame(&ctx, &show, &mut state, events, time + 0.05 * n as f64);
        }
        assert_eq!(state.timer_open, Some(walk_in), "a double-click opens them, and they stay open");
        on_card(&ctx, &mut state, walk_in);
        assert_eq!(state.timer_open, None);
        // The plate lightens under the pointer, and keeps its resting colour over a key.
        let center = ctx.read_response(card(walk_in)).expect("drawn").rect.center();
        let (name, key) = (
            center + vec2(-100.0, 0.0),
            ctx.read_response(egui::Id::unique(("timer start", walk_in))).expect("drawn").rect.center(),
        );
        let lighter = |state: &mut HomeState, at: egui::Pos2, fill: egui::Color32| {
            let (_, blocks) = drawn(&ctx, &show, state, vec![Event::PointerMoved(at)], next(&ctx));
            blocks.iter().any(|(rect, colour)| *colour == fill && rect.contains(at) && rect.contains(center))
        };
        // (The card is the kit's plate, whose face is a little lighter at its top than at its
        // foot: `plate_face` is the colour in its middle.)
        let hover = kit::plate_face(true);
        assert_ne!(hover, kit::plate_face(false));
        assert!(lighter(&mut state, name, hover), "the card is lighter under the pointer");
        assert!(!lighter(&mut state, key, hover), "not over one of its keys");
        click(&ctx, &show, &mut state, egui::Id::unique(("timer start", walk_in)), vec2(0.0, 0.0));
        assert!(state.timers[1].running());
        assert!(lighter(&mut state, name, hover), "a running card uses the same hover plate");
        assert!(!lighter(&mut state, key, hover));
    }

    #[test]
    fn add_a_step_offers_every_step_in_groups_and_adds_the_one_chosen() {
        use sp_model::ClearWhat;
        let show = show();
        let (ctx, mut state, id) = opened(vec![ShowAction::Clear { what: ClearWhat::All }]);
        let logo = state.props[0].id;
        settled_macro_fold(&ctx, &show, &mut state);
        click(&ctx, &show, &mut state, egui::Id::unique(("macro add step", id)), vec2(0.0, 0.0));
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        place_of(&texts, "ADD A STEP");
        let groups = [
            "Clear",
            "Messages",
            "Props",
            "Timers",
            "Audience Screens",
            "Go to a Presentation",
            "Show a Picture or Video",
            "Announcements",
            "Theme Version",
            "Sync from Canva",
        ];
        let heights: Vec<f32> = groups.iter().map(|group| place_of(&texts, group).y).collect();
        assert!(heights.windows(2).all(|pair| pair[0] < pair[1]), "in this order: {groups:?}");
        // Props opens its steps; Show Logo adds one, at the end.
        let texts = point(&ctx, &show, &mut state, place_of(&texts, "Props"), false);
        point(&ctx, &show, &mut state, place_of(&texts, "Show Logo"), true);
        let added = vec![ShowAction::Clear { what: ClearWhat::All }, ShowAction::Prop { id: logo, show: true }];
        assert_eq!(state.macros[0].actions, added);
        assert!(state.macros_changed);
    }

    #[test]
    fn a_macro_step_can_clear_the_audio_or_the_announcements() {
        use sp_model::ClearWhat;
        let show = show();
        let (ctx, mut state, id) = opened(vec![ShowAction::Clear { what: ClearWhat::All }]);
        settled_macro_fold(&ctx, &show, &mut state);
        click(&ctx, &show, &mut state, egui::Id::unique(("macro add step", id)), vec2(0.0, 0.0));
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        let texts = point(&ctx, &show, &mut state, place_of(&texts, "Clear"), false);
        // Every layer the right column's keys clear, under Clear All.
        let heights: Vec<f32> = ClearWhat::ALL.iter().map(|what| place_of(&texts, what.name()).y).collect();
        assert!(heights.windows(2).all(|pair| pair[0] < pair[1]), "in this order: {:?}", ClearWhat::ALL);
        point(&ctx, &show, &mut state, place_of(&texts, "Clear Announcements"), true);
        assert_eq!(cleared(&state), [ClearWhat::All, ClearWhat::Announcements]);
    }

    /// The rows of an open macro's first `count` steps, top to bottom, as drawn last.
    fn step_rows(ctx: &egui::Context, id: sp_model::Uuid, count: usize) -> Vec<Rect> {
        (0..count).map(|at| ctx.read_response(egui::Id::unique(("macro step", id, at))).expect("drawn").rect).collect()
    }

    /// Steps that clear these, and what the first macro's steps clear now.
    fn clearing(what: &[sp_model::ClearWhat]) -> Vec<ShowAction> {
        what.iter().map(|what| ShowAction::Clear { what: *what }).collect()
    }

    fn cleared(state: &HomeState) -> Vec<sp_model::ClearWhat> {
        let what = |step: &ShowAction| if let ShowAction::Clear { what } = step { Some(*what) } else { None };
        state.macros[0].actions.iter().filter_map(what).collect()
    }

    /// Presses at `from` and carries it to `to` in a few steps, holding it there; returns what the
    /// last frame drew. `let_go` lets go (with Escape first when `escape`).
    fn hold(
        ctx: &egui::Context,
        show: &sp_engine::Show,
        state: &mut HomeState,
        from: egui::Pos2,
        to: egui::Pos2,
    ) -> Vec<(String, Rect)> {
        let press = Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        let mut frames = vec![vec![Event::PointerMoved(from)], vec![press]];
        frames.extend((1..=4).map(|step| vec![Event::PointerMoved(from + (to - from) * (step as f32 / 4.0))]));
        let mut texts = Vec::new();
        for events in frames {
            texts = frame(ctx, show, state, events, next(ctx));
        }
        texts
    }

    fn let_go(
        ctx: &egui::Context,
        show: &sp_engine::Show,
        state: &mut HomeState,
        at: egui::Pos2,
        escape: bool,
    ) -> Vec<(String, Rect)> {
        let release = Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        };
        let key = Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mut frames = if escape { vec![vec![key]] } else { Vec::new() };
        frames.extend([vec![release], vec![]]);
        let mut texts = Vec::new();
        for events in frames {
            texts = frame(ctx, show, state, events, next(ctx));
        }
        texts
    }

    #[test]
    fn a_step_dragged_goes_where_the_ink_line_was() {
        use sp_model::ClearWhat::{All, Media, Props, Slide};
        let show = show();
        let (ctx, mut state, id) = opened(clearing(&[All, Slide, Media, Props]));
        settled_macro_fold(&ctx, &show, &mut state);
        let rows = step_rows(&ctx, id, 4);
        // The first step, over the lower half of the third: its words follow the pointer, and it
        // goes after the third.
        let to = rows[2].center() + vec2(0.0, rows[2].height() / 4.0);
        let held = hold(&ctx, &show, &mut state, rows[0].center(), to);
        assert_eq!(held.iter().filter(|(words, _)| words == "Clear All").count(), 2, "its words follow the pointer");
        assert_eq!(cleared(&state), [All, Slide, Media, Props], "nothing moves until it is let go");
        let texts = let_go(&ctx, &show, &mut state, to, false);
        assert_eq!(cleared(&state), [Slide, Media, All, Props]);
        assert!(state.macros_changed);
        assert!(!texts.iter().any(|(words, _)| words == "CHANGE THIS STEP TO"), "a drag opens no menu");
        // The last, over the upper half of the first: it goes first.
        let to = rows[0].center() - vec2(0.0, rows[0].height() / 4.0);
        hold(&ctx, &show, &mut state, rows[3].center(), to);
        let_go(&ctx, &show, &mut state, to, false);
        assert_eq!(cleared(&state), [Props, Slide, Media, All]);
    }

    #[test]
    fn escape_stops_a_step_being_dragged_and_it_stays_where_it_was() {
        use sp_model::ClearWhat::{All, Media, Slide};
        let show = show();
        let (ctx, mut state, id) = opened(clearing(&[All, Slide, Media]));
        settled_macro_fold(&ctx, &show, &mut state);
        let rows = step_rows(&ctx, id, 3);
        let to = rows[2].center() + vec2(0.0, rows[2].height() / 4.0);
        hold(&ctx, &show, &mut state, rows[0].center(), to);
        let texts = let_go(&ctx, &show, &mut state, to, true);
        assert_eq!(cleared(&state), [All, Slide, Media]);
        assert!(!state.macros_changed);
        assert!(!texts.iter().any(|(words, _)| words == "CHANGE THIS STEP TO"), "nor is it a click");
    }

    #[test]
    fn a_press_on_a_step_that_barely_moves_is_a_click_and_opens_its_menu() {
        use sp_model::ClearWhat::{All, Slide};
        let show = show();
        let (ctx, mut state, id) = opened(clearing(&[All, Slide]));
        settled_macro_fold(&ctx, &show, &mut state);
        let rows = step_rows(&ctx, id, 2);
        // Pressed on the first, moved 3 points towards the second, let go.
        let at = rows[0].center();
        hold(&ctx, &show, &mut state, at, at + vec2(0.0, 3.0));
        let texts = let_go(&ctx, &show, &mut state, at + vec2(0.0, 3.0), false);
        place_of(&texts, "CHANGE THIS STEP TO");
        assert_eq!(cleared(&state), [All, Slide]);
        assert!(!state.macros_changed);
    }

    #[test]
    fn a_step_changed_from_its_menu_keeps_its_place() {
        use sp_model::ClearWhat::All;
        let show = show();
        let (ctx, mut state, id) = opened(Vec::new());
        let (logo, phones) = (state.props[0].id, state.messages[0].id);
        let off = ShowAction::Audience { on: false };
        state.macros[0].actions =
            vec![ShowAction::Clear { what: All }, ShowAction::Prop { id: logo, show: true }, off.clone()];
        settled_macro_fold(&ctx, &show, &mut state);
        click(&ctx, &show, &mut state, egui::Id::unique(("macro step", id, 1)), vec2(0.0, 0.0));
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        place_of(&texts, "CHANGE THIS STEP TO");
        let texts = point(&ctx, &show, &mut state, place_of(&texts, "Messages"), false);
        point(&ctx, &show, &mut state, place_of(&texts, "Show Phones"), true);
        let changed = vec![ShowAction::Clear { what: All }, ShowAction::Message { id: phones, show: true }, off];
        assert_eq!(state.macros[0].actions, changed);
        assert!(state.macros_changed);
    }

    #[test]
    fn a_step_whose_song_has_gone_says_so() {
        let show = show();
        let gone = ShowAction::Announce { what: sp_model::Announced::Song { key: "nowhere".to_owned() } };
        let (ctx, mut state, _) = opened(vec![gone]);
        let texts = settled_macro_fold(&ctx, &show, &mut state);
        place_of(&texts, "Play on the Announcements Layer: (a presentation no longer in the library)");
    }

    #[test]
    fn a_version_step_reads_by_its_name_and_a_removed_one_says_so() {
        let show = show();
        let offering = sp_model::Version { id: sp_model::Uuid::from_u128(7), name: "Offering".to_owned() };
        let steps = vec![
            ShowAction::Version { id: Some(offering.id), keep: true },
            ShowAction::Version { id: Some(sp_model::Uuid::from_u128(8)), keep: false },
        ];
        let (ctx, mut state, id) = opened(steps);
        state.versions = vec![offering.clone()];
        let texts = settled_macro_fold(&ctx, &show, &mut state);
        place_of(&texts, "Use the Offering version until switched back");
        place_of(&texts, "Use (a version that has been removed)");
        // Its menu offers the version's steps under Theme Version; one chosen takes its place.
        click(&ctx, &show, &mut state, egui::Id::unique(("macro step", id, 1)), vec2(0.0, 0.0));
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        let texts = point(&ctx, &show, &mut state, place_of(&texts, "Theme Version"), false);
        point(&ctx, &show, &mut state, place_of(&texts, "Back to the usual look"), true);
        assert_eq!(state.macros[0].actions[1], ShowAction::Version { id: None, keep: false });
    }

    #[test]
    fn a_right_click_on_a_step_opens_its_menu_too() {
        use sp_model::ClearWhat::{All, Slide};
        let show = show();
        let (ctx, mut state, id) = opened(clearing(&[All, Slide]));
        settled_macro_fold(&ctx, &show, &mut state);
        let at = step_rows(&ctx, id, 2)[1].center();
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut texts = Vec::new();
        for events in [vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)], vec![]] {
            texts = frame(&ctx, &show, &mut state, events, next(&ctx));
        }
        place_of(&texts, "CHANGE THIS STEP TO");
    }

    #[test]
    fn a_steps_song_is_found_as_running_the_step_finds_it() {
        // The song One is kept under another key than its id: Go to Presentation finds it by its id, as a
        // playlist does, but the Announcements layer plays only the song kept under the key itself.
        let show = show();
        let id = show.presentations()[0].id.to_string();
        let steps = vec![
            ShowAction::Song { key: id.clone() },
            ShowAction::Announce { what: sp_model::Announced::Song { key: id } },
            ShowAction::Announce { what: sp_model::Announced::Song { key: "one-file".to_owned() } },
        ];
        let (ctx, mut state, _) = opened(steps);
        state.song_keys = vec!["one-file".to_owned()];
        let texts = settled_macro_fold(&ctx, &show, &mut state);
        place_of(&texts, "Go to Presentation: One");
        place_of(&texts, "Play on the Announcements Layer: (a presentation no longer in the library)");
        place_of(&texts, "Play on the Announcements Layer: One");
    }

    #[test]
    fn show_and_hide_put_a_message_on_and_take_it_off() {
        let show = show();
        let mut state = HomeState { live_tab: 1, ..HomeState::default() };
        let message = Message::new("Phones".to_owned());
        let id = message.id;
        state.messages.push(message);
        let ctx = egui::Context::default();
        let key = egui::Id::unique(("message show", id));
        click(&ctx, &show, &mut state, key, vec2(0.0, 0.0));
        assert_eq!(state.message_live.as_ref().map(|(live, _)| live.id), Some(id));
        let wide = ctx.read_response(key).expect("drawn").rect.width();
        click(&ctx, &show, &mut state, key, vec2(0.0, 0.0));
        assert_eq!(state.message_live, None);
        assert_eq!(ctx.read_response(key).expect("drawn").rect.width(), wide, "Show and Hide are as wide");
    }

    #[test]
    fn prop_cards_fold_and_show_does_only_that() {
        let (ctx, show) = (egui::Context::default(), show());
        let props = ["Logo", "Welcome"].map(|name| crate::props::Prop::new(name.to_owned()));
        let [logo, welcome] = props.each_ref().map(|prop| prop.id);
        let mut state = HomeState { live_tab: 2, props: Vec::from(props), ..HomeState::default() };
        let card = |id| egui::Id::unique(("prop card", id)).with("card");
        let show_key = egui::Id::unique(("prop show", logo));
        click(&ctx, &show, &mut state, show_key, egui::Vec2::ZERO);
        assert_eq!(state.props_live[0].0.id, logo);
        assert_eq!(state.prop_open, None);
        click(&ctx, &show, &mut state, card(logo), egui::Vec2::ZERO);
        assert_eq!(state.prop_open, Some(logo));
        click(&ctx, &show, &mut state, show_key, egui::Vec2::ZERO);
        assert!(state.props_live.is_empty());
        assert_eq!(state.prop_open, Some(logo));
        click(&ctx, &show, &mut state, card(welcome), egui::Vec2::ZERO);
        assert_eq!(state.prop_open, Some(welcome));
        click(&ctx, &show, &mut state, card(welcome), egui::Vec2::ZERO);
        assert_eq!(state.prop_open, None);
        assert!(state.props_live.is_empty(), "clicking a hidden prop's card never shows it");
    }

    #[test]
    fn a_live_prop_has_a_plain_plate_lit_lamp_and_latched_hide() {
        let (ctx, show) = (egui::Context::default(), show());
        let prop = crate::props::Prop::new("Logo".to_owned());
        let id = prop.id;
        let mut state = HomeState { live_tab: 2, props: vec![prop], ..HomeState::default() };
        let key = egui::Id::unique(("prop show", id));
        let card = egui::Id::unique(("prop card", id));
        let lamp = card.with("card lamp");
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        let dark = kit::lit_amount(&ctx, lamp, false, kit::Pace::Lamp);
        assert_eq!(dark, 0.0);
        click(&ctx, &show, &mut state, key, egui::Vec2::ZERO);
        let (texts, blocks) = drawn(&ctx, &show, &mut state, vec![Event::PointerMoved(pos2(2.0, 2.0))], next(&ctx));
        let key = ctx.read_response(key).expect("prop key").rect;
        let plate = ctx.read_response(card.with("card")).expect("prop card").rect;
        assert!(key.contains(place_of(&texts, "Hide")));
        assert!(
            blocks.iter().any(|(rect, fill)| {
                *fill == kit::SEL && rect.contains(key.center()) && rect.min.y == key.min.y + 1.0
            })
        );
        assert!(blocks.iter().any(|(rect, fill)| *fill == kit::plate_face(false) && *rect == plate));
        assert_eq!(ctx.data(|data| data.get_temp::<Color32>(lamp.with("lamp colour"))), Some(kit::HOT));
        assert!(kit::lit_amount(&ctx, lamp, true, kit::Pace::Lamp) > dark);
    }

    #[test]
    fn a_prop_keeps_its_clear_time_until_switched_off() {
        use crate::studio::tests::key;
        let (ctx, show) = (egui::Context::default(), show());
        let prop = crate::props::Prop::new("Logo".to_owned());
        let id = prop.id;
        let mut state = HomeState { live_tab: 2, prop_open: Some(id), props: vec![prop], ..HomeState::default() };
        for _ in 0..4 {
            frame(&ctx, &show, &mut state, vec![], next(&ctx));
        }
        let clears = egui::Id::unique(("prop clears", id));
        click(&ctx, &show, &mut state, clears.with("on"), egui::Vec2::ZERO);
        assert_eq!(state.props[0].auto_clear, Some(30));
        let seconds = egui::Id::unique(("prop seconds", id));
        let (_, blocks) = drawn(&ctx, &show, &mut state, vec![], next(&ctx));
        let field = ctx.read_response(seconds).expect("seconds field");
        assert!(blocks.iter().any(|(rect, fill)| {
            *fill == kit::WINDOW && rect.width() == 46.0 && rect.contains(field.rect.center())
        }));
        click(&ctx, &show, &mut state, seconds, egui::Vec2::ZERO);
        let select_all = Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        frame(&ctx, &show, &mut state, vec![select_all], next(&ctx));
        frame(&ctx, &show, &mut state, vec![Event::Text("45".to_owned())], next(&ctx));
        assert_eq!(state.props[0].auto_clear, Some(30), "the draft waits in the field");
        frame(&ctx, &show, &mut state, vec![key(egui::Key::Enter)], next(&ctx));
        assert_eq!(state.props[0].auto_clear, Some(45));
        click(&ctx, &show, &mut state, clears.with("off"), egui::Vec2::ZERO);
        assert_eq!(state.props[0].auto_clear, None);
    }

    #[test]
    fn prop_cards_describe_when_they_clear() {
        let (ctx, show) = (egui::Context::default(), show());
        let stays = crate::props::Prop::new("Logo".to_owned());
        let clears = crate::props::Prop { auto_clear: Some(30), ..crate::props::Prop::new("Welcome".to_owned()) };
        let ids = [stays.id, clears.id];
        let mut state = HomeState { live_tab: 2, props: vec![stays, clears], ..HomeState::default() };
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        for (id, summary) in ids.into_iter().zip(["Stays until taken off", "Clears itself after 30s"]) {
            let card = egui::Id::unique(("prop card", id)).with("card");
            let rect = ctx.read_response(card).expect("prop card").rect;
            assert_eq!(rect.height(), kit::CARD_TALL);
            assert!(rect.contains(place_of(&texts, summary)));
        }
    }

    #[test]
    fn prop_picture_menu_lists_only_pictures_and_keeps_the_props_settings() {
        let ctx = egui::Context::default();
        let mut show = show();
        for name in ["Logo.png", "Walk-in.mp4", "Welcome.jpg"] {
            show.add_media(sp_model::MediaItem::new(name.into(), name.into()));
        }
        let mut prop = crate::props::Prop { auto_clear: Some(30), ..crate::props::Prop::new("Notice".to_owned()) };
        let id = prop.id;
        let popup = egui::Id::unique(("prop picture field", id)).with("popup");
        let asks = std::cell::RefCell::new(crate::placing::PropPictures::default());
        let made_in_editor = prop.slide.clone();
        let draw = |prop: &mut crate::props::Prop, events: Vec<Event>| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(340.0, 500.0))),
                time: Some(next(&ctx)),
                events,
                ..Default::default()
            };
            ctx.run_ui(raw, |ui| {
                kit::fold_row(ui, "Picture", |ui, rect| {
                    let mut asks = asks.borrow_mut();
                    crate::bringing::as_the_window(|| {
                        prop_picture_choice(ui, rect, prop, show.media(), &mut asks);
                    });
                });
            })
        };
        draw(&mut prop, vec![]).drop_without_applying_deltas();
        egui::Popup::open_id(&ctx, popup);
        draw(&mut prop, vec![]).drop_without_applying_deltas();
        let output = draw(&mut prop, vec![]);
        let texts: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.visual_bounding_rect())),
                _ => None,
            })
            .collect();
        output.drop_without_applying_deltas();
        assert_eq!(
            texts.iter().map(|(words, _)| words.as_str()).collect::<Vec<_>>(),
            ["PICTURE", "Made in the editor", "Logo", "Welcome"]
        );
        let at = place_of(&texts, "Welcome");
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for events in [vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)]] {
            draw(&mut prop, events).drop_without_applying_deltas();
        }
        // Asked for, and the prop as it was until the picture is in the library.
        assert_eq!(asks.borrow().chosen, Some((id, show.media()[2].id)));
        assert!(asks.borrow().to_tell.is_none() && prop.slide == made_in_editor);
        let imported = crate::images::Imported {
            file: "saved.jpg".into(),
            name: "Picture".into(),
            file_name: Some("Welcome.jpg".into()),
            width: 16,
            height: 9,
        };
        prop.slide = sp_model::Slide::new(vec![imported.object()]);
        assert_eq!(prop_picture_name(&prop), Some("Welcome.jpg"));
        assert_eq!((prop.id, prop.name.as_str(), prop.auto_clear), (id, "Notice", Some(30)));
        let pictures = || show.media().iter().filter(|item| !crate::media::is_video(&item.path));
        assert_eq!(prop_picture_item(&prop, pictures()), Shown::Item(Some(show.media()[2].id)));
    }

    #[test]
    fn the_picture_ticked_is_worked_out_once_each_time_the_menu_opens() {
        let ctx = egui::Context::default();
        let mut show = show();
        // Two pictures of one name, from two folders: telling them apart reads the files.
        let folder = crate::test_folder::folder();
        for place in ["first", "second"] {
            show.add_media(sp_model::MediaItem::new("Logo.png".into(), folder.join(place).join("Logo.png")));
        }
        let mut prop = crate::props::Prop::new("Logo".to_owned());
        let picture = crate::images::Imported {
            file: folder.join("kept").join("Logo.png").to_string_lossy().into_owned(),
            name: "Logo".into(),
            file_name: Some("Logo.png".into()),
            width: 16,
            height: 9,
        };
        prop.slide = sp_model::Slide::new(vec![picture.object()]);
        let popup = egui::Id::unique(("prop picture field", prop.id)).with("popup");
        let asks = std::cell::RefCell::new(crate::placing::PropPictures::default());
        // How often it was asked which of them it is.
        let asked = std::cell::Cell::new(0);
        let draw = |prop: &mut crate::props::Prop| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(340.0, 500.0))),
                time: Some(next(&ctx)),
                ..Default::default()
            };
            ctx.run_ui(raw, |ui| {
                kit::fold_row(ui, "Picture", |ui, rect| {
                    let mut asks = asks.borrow_mut();
                    crate::bringing::as_the_window(|| {
                        prop_picture_choice(ui, rect, prop, show.media(), &mut asks);
                    });
                    assert_eq!(asks.chosen, None);
                    if let Some((stored, among)) = asks.to_tell.take() {
                        asked.set(asked.get() + 1);
                        assert_eq!(among.len(), 2);
                        let second = among.iter().find(|(_, path)| path.starts_with(folder.join("second")));
                        asks.told = Some((stored, second.map(|(id, _)| *id)));
                    }
                });
            })
            .drop_without_applying_deltas();
        };
        draw(&mut prop);
        assert_eq!(asked.get(), 0, "nothing is asked while the menu is closed");
        egui::Popup::open_id(&ctx, popup);
        for _ in 0..10 {
            draw(&mut prop);
        }
        assert_eq!(asked.get(), 1, "asked once for this opening, not on each of its frames");
        let ticked = egui::Id::unique(("prop picture field", prop.id)).with("ticked");
        assert!(matches!(ctx.data(|data| data.get_temp::<Shown>(ticked)), Some(Shown::OneOf(..))));
        let told = asks.borrow().told.as_ref().and_then(|(_, item)| *item);
        assert_eq!(told, Some(show.media()[1].id), "the second folder's Logo.png is ticked");
        egui::Popup::close_id(&ctx, popup);
        draw(&mut prop);
        draw(&mut prop);
        assert_eq!(ctx.data(|data| data.get_temp::<Shown>(ticked)), None, "let go once closed");
        egui::Popup::open_id(&ctx, popup);
        for _ in 0..10 {
            draw(&mut prop);
        }
        assert_eq!(asked.get(), 2, "and asked again when it opens again");
    }

    #[test]
    fn a_picture_chosen_for_a_prop_is_one_step_for_undo() {
        use crate::removed::Removed;
        let prop = crate::props::Prop::new("Logo".to_owned());
        let id = prop.id;
        let was = prop.slide.clone();
        let picture = crate::images::Imported {
            file: "saved.jpg".into(),
            name: "Logo".into(),
            file_name: Some("Logo.png".into()),
            width: 16,
            height: 9,
        };
        let now = sp_model::Slide::new(vec![picture.object()]);
        let mut state = HomeState { props: vec![prop], ..HomeState::default() };
        state.props[0].slide = now.clone();
        let (name, boxed) = ("Logo".to_owned(), (Box::new(was.clone()), Box::new(now.clone())));
        let step = Removed::PropDesign { prop: id, name, was: boxed.0, now: boxed.1 };
        // Undo puts back what it showed, Redo the picture.
        assert!(step.redo(&mut state, true));
        assert_eq!(state.props[0].slide, was);
        assert!(state.props_changed);
        assert_eq!(step.said(true), "Put back what the prop Logo showed before its picture was chosen.");
        assert!(step.redo(&mut state, false));
        assert_eq!(state.props[0].slide, now);
        assert_eq!(step.said(false), "Gave the prop Logo the picture chosen again.");
        // Changed since (in the editor, say), it is left as it is.
        let other = sp_model::Slide::new(Vec::new());
        state.props[0].slide = other.clone();
        assert!(!step.redo(&mut state, true));
        assert_eq!(state.props[0].slide, other);
        assert_eq!(step.changed_since(), "The prop Logo has changed since, so that can't be undone.");
        // Gone, nothing is done.
        state.props.clear();
        assert!(!step.redo(&mut state, true));
    }

    #[test]
    fn a_props_design_key_opens_the_editor() {
        let (ctx, show) = (egui::Context::default(), show());
        let mut prop = crate::props::Prop::new("Logo".to_owned());
        let id = prop.id;
        assert_eq!(prop_picture_name(&prop), None);
        prop.slide = sp_model::Slide::new(vec![sp_model::Object::image(
            "Images/logo.png".to_owned(),
            "Logo".to_owned(),
            200,
            100,
        )]);
        let mut state = HomeState { live_tab: 2, prop_open: Some(id), props: vec![prop], ..HomeState::default() };
        for _ in 0..4 {
            frame(&ctx, &show, &mut state, vec![], next(&ctx));
        }
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        place_of(&texts, "logo.png");
        let editor = egui::Id::unique(("prop open editor", id));
        click(&ctx, &show, &mut state, editor, egui::Vec2::ZERO);
        let draft = state.editing.expect("the prop opened in the editor");
        assert_eq!((draft.at.presentation, draft.at.slide), (crate::props::PROP_SLOT, 0));
    }

    #[test]
    fn adding_props_names_them_and_selects_the_newest_name() {
        use crate::studio::tests::key;
        let (ctx, show) = (egui::Context::default(), show());
        let mut state = HomeState { live_tab: 2, ..HomeState::default() };
        let add = egui::Id::unique(("tab heading +", "Props"));
        click(&ctx, &show, &mut state, add, egui::Vec2::ZERO);
        click(&ctx, &show, &mut state, add, egui::Vec2::ZERO);
        let names: Vec<_> = state.props.iter().map(|prop| prop.name.as_str()).collect();
        assert_eq!(names, ["Prop", "Prop 2"]);
        let second = state.props[1].id;
        assert_eq!(state.prop_open, Some(second));
        let name = egui::Id::unique(("prop name", second));
        assert!(ctx.memory(|memory| memory.has_focus(name)));
        frame(&ctx, &show, &mut state, vec![Event::Text("Logo".to_owned())], next(&ctx));
        frame(&ctx, &show, &mut state, vec![key(egui::Key::Enter)], next(&ctx));
        assert_eq!(state.props[1].name, "Logo");
    }

    #[test]
    fn a_prop_cards_menus_offer_edit_duplicate_and_delete() {
        use crate::studio::tests::click_frames;
        let show = show();
        for right_click in [false, true] {
            let ctx = egui::Context::default();
            let prop = crate::props::Prop::new("Logo".to_owned());
            let id = prop.id;
            let mut state = HomeState { live_tab: 2, props: vec![prop], ..HomeState::default() };
            let before = frame(&ctx, &show, &mut state, vec![], next(&ctx));
            if right_click {
                let card = egui::Id::unique(("prop card", id)).with("card");
                let at = ctx.read_response(card).expect("prop card").rect.center();
                for events in click_frames(at, egui::PointerButton::Secondary) {
                    frame(&ctx, &show, &mut state, events, next(&ctx));
                }
            } else {
                let more = egui::Id::unique(("prop more", id));
                click(&ctx, &show, &mut state, more, egui::Vec2::ZERO);
            }
            let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
            let mut labels = texts.iter().map(|(text, _)| text.as_str());
            for (label, _) in &before {
                assert_eq!(labels.next(), Some(label.as_str()));
            }
            assert_eq!(labels.collect::<Vec<_>>(), ["Edit in the Editor", "Duplicate", "Delete"]);
            assert_eq!(state.prop_open, None, "the menu leaves the fold closed");
        }
    }

    #[test]
    fn clicking_live_overlay_cards_takes_edits_and_leaves_unchanged_overlays_alone() {
        let show = show();
        let ctx = egui::Context::default();
        let mut state = HomeState { live_tab: 1, ..HomeState::default() };
        let mut message = Message::new("Notice".to_owned());
        message.text = "First notice".to_owned();
        let message_id = message.id;
        let prop = crate::props::Prop::new("First prop".to_owned());
        let prop_id = prop.id;
        state.messages.push(message);
        state.props.push(prop);

        let message_key = egui::Id::unique(("message show", message_id));
        let message_card = egui::Id::unique(("message card", message_id)).with("card");
        let prop_key = egui::Id::unique(("prop show", prop_id));
        let prop_card = egui::Id::unique(("prop card", prop_id)).with("card");
        click(&ctx, &show, &mut state, message_key, egui::Vec2::ZERO);
        state.live_tab = 2;
        click(&ctx, &show, &mut state, prop_key, egui::Vec2::ZERO);
        let before = crate::overlay_update(&mut state, None, None, Instant::now()).unwrap();

        state.messages[0].text = "Current notice".to_owned();
        state.props[0].slide.objects[0].set_text("Current prop");
        assert!(crate::overlay_update(&mut state, Some(&before), None, Instant::now()).is_none());

        press_enter_and_space_on(&ctx, &show, &mut state, prop_card, |state, pressed| {
            assert_eq!(state.props_live[0].0.slide.texts()[0].1, "First prop", "{pressed:?}");
        });
        click(&ctx, &show, &mut state, prop_card, egui::Vec2::ZERO);
        state.live_tab = 1;
        press_enter_and_space_on(&ctx, &show, &mut state, message_card, |state, pressed| {
            assert_eq!(
                state.message_live.as_ref().map(|(live, _)| live.text.as_str()),
                Some("First notice"),
                "{pressed:?}"
            );
        });
        click(&ctx, &show, &mut state, message_card, egui::Vec2::ZERO);
        let after = crate::overlay_update(&mut state, Some(&before), None, Instant::now()).unwrap();
        assert_eq!(after.message.as_ref().unwrap().0, "Current notice");
        assert_eq!(after.props[0].texts()[0].1, "Current prop");

        click(&ctx, &show, &mut state, message_card, egui::Vec2::ZERO);
        assert!(crate::overlay_update(&mut state, Some(&after), None, Instant::now()).is_none());
    }

    /// A message or a prop on screen reads Hide, and one press of it (or of its number) takes it
    /// off, once it has been renamed or had its words changed since it was shown: never Show,
    /// which would put the changed one up instead.
    #[test]
    fn a_message_or_prop_on_screen_comes_off_with_one_press_once_renamed_or_edited() {
        use crate::keys::{Numbers, NumbersOf};
        let show = show();
        let ctx = egui::Context::default();
        let mut state = HomeState::default();
        let mut message = Message::new("Notice".to_owned());
        message.text = "First notice".to_owned();
        let message_key = egui::Id::unique(("message show", message.id));
        state.messages.push(message);
        let prop = crate::props::Prop::new("First prop".to_owned());
        let prop_key = egui::Id::unique(("prop show", prop.id));
        state.props.push(prop);
        let on_screen = |state: &HomeState, tab: usize| match tab {
            1 => state.message_live.is_some(),
            _ => !state.props_live.is_empty(),
        };
        for (tab, key) in [(1, message_key), (2, prop_key)] {
            state.live_tab = tab;
            for (round, words_too) in [false, true].into_iter().enumerate() {
                for by_number in [false, true] {
                    let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
                    let button = ctx.read_response(key).expect("drawn").rect;
                    let label = |texts: &[(String, Rect)], word: &str| {
                        texts.iter().filter(|(text, rect)| text == word && button.contains(rect.center())).count()
                    };
                    assert_eq!(label(&texts, "Show"), 1, "Show while it is off screen");
                    click(&ctx, &show, &mut state, key, egui::Vec2::ZERO);
                    assert!(on_screen(&state, tab), "Show puts it on screen");
                    // Renamed, and with words_too its words changed as well.
                    let name = format!("Renamed {round} {by_number}");
                    let words = format!("Changed words {round} {by_number}");
                    match tab {
                        1 => {
                            state.messages[0].name = name;
                            if words_too {
                                state.messages[0].text = words;
                            }
                        }
                        _ => {
                            state.props[0].name = name;
                            if words_too {
                                state.props[0].slide.objects[0].set_text(&words);
                            }
                        }
                    }
                    let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
                    assert_eq!(
                        (label(&texts, "Hide"), label(&texts, "Show")),
                        (1, 0),
                        "tab {tab}, words changed {words_too}"
                    );
                    if by_number {
                        let since = ctx.input(|input| input.time);
                        state.numbers = Some(Numbers { of: NumbersOf::Tab, since, picked: Some(0) });
                        frame(&ctx, &show, &mut state, vec![], next(&ctx));
                        state.numbers = None;
                    } else {
                        click(&ctx, &show, &mut state, key, egui::Vec2::ZERO);
                    }
                    assert!(!on_screen(&state, tab), "tab {tab}, words changed {words_too}, by number {by_number}");
                }
            }
        }
    }

    #[test]
    fn a_timer_starts_from_its_key_and_resets() {
        let show = show();
        let mut state = HomeState::default();
        let timer = Timer::new("Sermon".to_owned());
        let id = timer.id;
        state.timers.push(timer);
        let ctx = egui::Context::default();
        let start = egui::Id::unique(("timer start", id));
        let reset = egui::Id::unique(("timer reset", id));
        press_enter_and_space_on(&ctx, &show, &mut state, start, |state, pressed| {
            assert!(!state.timers[0].running(), "{pressed:?} does not start the timer");
        });
        click(&ctx, &show, &mut state, start, egui::Vec2::ZERO);
        assert!(state.timers[0].running());
        for button in [start, reset] {
            press_enter_and_space_on(&ctx, &show, &mut state, button, |state, pressed| {
                assert!(state.timers[0].running(), "{pressed:?} leaves the timer running");
            });
        }
        click(&ctx, &show, &mut state, reset, egui::Vec2::ZERO);
        assert!(!state.timers[0].running());
        click(&ctx, &show, &mut state, start, egui::Vec2::ZERO);
        assert!(state.timers[0].running());
        click(&ctx, &show, &mut state, start, egui::Vec2::ZERO);
        assert!(!state.timers[0].running(), "a click stops it");
    }

    #[test]
    fn a_layout_tile_switches_every_stage_screen() {
        use crate::screens::{Output, Screen};
        let show = show();
        let mut state = HomeState { live_tab: 4, ..HomeState::default() };
        state.screens = vec![
            Screen::new("Room".to_owned(), Output::Window),
            Screen::stage("Band".to_owned(), Output::Window),
            Screen::stage("Pulpit".to_owned(), Output::Window),
        ];
        let layouts = crate::stage::builtin_layouts();
        let ctx = egui::Context::default();
        click(&ctx, &show, &mut state, egui::Id::unique(("stage layout tile", layouts[1].id)), vec2(0.0, 0.0));
        assert_eq!(state.screens[1].stage_layout, Some(layouts[1].id));
        assert_eq!(state.screens[2].stage_layout, Some(layouts[1].id));
        assert_eq!(state.screens[0].stage_layout, None, "an audience screen has no layout");
        assert!(state.screens_changed);
    }

    #[test]
    fn stage_layout_tiles_are_two_across_at_every_column_width() {
        use crate::screens::{Output, Screen};
        let show = show();
        let mut state = HomeState { live_tab: 4, ..HomeState::default() };
        state.screens = vec![Screen::stage("Band".to_owned(), Output::Window)];
        state.stage_layouts = crate::stage::builtin_layouts();
        state.stage_layouts.truncate(3);
        for width in (280..=400).map(|width| width as f32) {
            let ctx = egui::Context::default();
            let (pictures, _) = frame_sized(&ctx, &show, &mut state, vec2(width, 1400.0));
            assert_eq!(pictures, 3);
            let tile = |index: usize| {
                let id = egui::Id::unique(("stage layout tile", state.stage_layouts[index].id));
                ctx.read_response(id).expect("a tile").rect
            };
            let (first, second, third) = (tile(0), tile(1), tile(2));
            assert_eq!(first.size(), second.size());
            assert_eq!(first.size(), third.size());
            assert_eq!(first.min.y, second.min.y);
            assert_eq!(first.min.x, third.min.x);
            assert_eq!(second.min.x - first.max.x, 8.0);
            assert_eq!(third.min.y - first.max.y, 8.0);
            assert_eq!(first.width(), (width - 8.0) / 2.0);
        }
    }

    #[test]
    fn pressing_and_switching_a_stage_layout_tile_keeps_it_in_place() {
        use crate::screens::{Output, Screen};
        let show = show();
        let mut state = HomeState { live_tab: 4, ..HomeState::default() };
        state.screens = vec![Screen::stage("Band".to_owned(), Output::Window)];
        let ctx = egui::Context::default();
        let (texts, blocks) = drawn(&ctx, &show, &mut state, vec![], next(&ctx));
        let layout = state.stage_layouts[1].id;
        let name = state.stage_layouts[1].name.clone();
        let name_at = place_of(&texts, &name);
        let name_anchor = |state: &mut HomeState| {
            let output = draw_output(&ctx, &show, state, vec![], next(&ctx));
            let anchor = output.shapes.iter().find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == name => {
                    Some(pos2(text.pos.x, text.pos.y + text.galley.size().y / 2.0))
                }
                _ => None,
            });
            output.drop_without_applying_deltas();
            anchor.expect("layout name")
        };
        let anchor = name_anchor(&mut state);
        let id = egui::Id::unique(("stage layout tile", layout));
        let response = || ctx.read_response(id).expect("the tile");
        let rest = response().rect;
        let first_id = egui::Id::unique(("stage layout tile", state.stage_layouts[0].id));
        let first = ctx.read_response(first_id).expect("the selected tile").rect;
        assert!(blocks.contains(&(first, kit::SEL)));
        assert!(blocks.contains(&(rest, kit::KEY)));
        let at = rest.center();
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &show, &mut state, vec![Event::PointerMoved(at)], next(&ctx));
        let pressed = frame(&ctx, &show, &mut state, vec![button(true)], next(&ctx));
        assert!(response().is_pointer_button_down_on());
        assert_eq!(response().rect, rest);
        assert_eq!(place_of(&pressed, &name), name_at);
        frame(&ctx, &show, &mut state, vec![button(false)], next(&ctx));
        let (_, blocks) = drawn(&ctx, &show, &mut state, vec![], next(&ctx));
        assert_eq!(state.screens[0].stage_layout, Some(layout));
        assert_eq!(response().rect, rest);
        assert!(blocks.contains(&(rest, kit::SEL)));
        assert!(blocks.contains(&(first, kit::KEY)));
        // Measure where the text is placed. Its visual bounds change with the font weight.
        assert_eq!(name_anchor(&mut state), anchor);
    }

    #[test]
    fn edit_layouts_is_at_the_right_of_the_stage_heading() {
        use crate::screens::{Output, Screen};
        let show = show();
        let mut state = HomeState { live_tab: 4, ..HomeState::default() };
        state.screens = vec![Screen::stage("Band".to_owned(), Output::Window)];
        let ctx = egui::Context::default();
        let (_, texts) = frame_with_pictures(&ctx, &show, &mut state);
        let id = egui::Id::unique("stage edit layouts");
        let key = ctx.read_response(id).expect("Edit layouts").rect;
        let stage = t("right.tab.stage", "Stage").to_uppercase();
        let (_, heading) = texts.iter().rfind(|(said, _)| *said == stage).expect("the Stage heading");
        assert!(heading.max.x < key.min.x);
        assert!(key.y_range().contains(heading.center().y));
        click(&ctx, &show, &mut state, id, egui::Vec2::ZERO);
        assert_eq!(state.edit_kind_request, Some(crate::home::EditKind::Stage));
    }

    /// One frame of the tabs as [`frame`] runs it, counting the pictures of a slide with a theme
    /// of its own (a stage layout's) that were asked for. Returns the count and the words drawn.
    fn frame_with_pictures(
        ctx: &egui::Context,
        show: &sp_engine::Show,
        state: &mut HomeState,
    ) -> (usize, Vec<(String, Rect)>) {
        frame_sized(ctx, show, state, vec2(340.0, 1400.0))
    }

    /// A frame of the tabs at `size`: how many pictures of their own were drawn, and every text
    /// with where it was drawn.
    fn frame_sized(
        ctx: &egui::Context,
        show: &sp_engine::Show,
        state: &mut HomeState,
        size: egui::Vec2,
    ) -> (usize, Vec<(String, Rect)>) {
        fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => into.push((text.galley.text().to_owned(), text.visual_bounding_rect())),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
            time: Some(next(ctx)),
            ..RawInput::default()
        };
        let mut pictures = 0;
        let output = ctx.run_ui(raw, |ui| {
            live_tabs(ui, show, state, &mut |of| {
                if matches!(of, crate::home::ThumbOf::Own(..)) {
                    pictures += 1;
                }
                None
            });
        });
        let mut texts = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut texts));
        output.drop_without_applying_deltas();
        (pictures, texts)
    }

    #[test]
    fn with_no_stage_screen_the_stage_tab_shows_the_layouts_and_adds_one() {
        use crate::screens::{Output, Screen};
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let show = show();
            let mut state = HomeState { live_tab: 4, ..HomeState::default() };
            state.screens = vec![Screen::new("Room".to_owned(), Output::Window)];
            let room = state.screens[0].clone();
            let layouts = crate::stage::builtin_layouts();
            let ctx = egui::Context::default();
            let (pictures, texts) = frame_with_pictures(&ctx, &show, &mut state);
            let has = |texts: &[(String, Rect)], wanted: &str| texts.iter().any(|(said, _)| said == wanted);
            // One line saying there is none, the key that adds one, and every layout as a picture.
            assert!(has(
                &texts,
                "There is no stage screen yet. Add one to show the people on stage one of these layouts."
            ));
            assert!(has(&texts, "STAGE") && has(&texts, "Add a Stage Screen\u{2026}"));
            assert!(!has(&texts, "Edit layouts\u{2026}"), "one thing to do: add a stage screen");
            assert_eq!(pictures, layouts.len(), "a picture of the stage in every layout");
            for layout in &layouts {
                assert!(has(&texts, &layout.name), "{}", layout.name);
                // Pictures only: there is no stage screen for a click to switch.
                assert!(ctx.read_response(egui::Id::unique(("stage layout tile", layout.id))).is_none());
            }
            assert!(!texts.iter().any(|(said, _)| said.starts_with("STAGE MESSAGE")), "nobody to send a message to");
            assert!(!state.screens_changed, "looking at the tab changes nothing");
            // The key adds a stage screen that goes nowhere yet, and opens it in the Screens window.
            click(&ctx, &show, &mut state, egui::Id::unique("stage add screen"), vec2(0.0, 0.0));
            assert_eq!(state.screens.len(), 2);
            let added = &state.screens[1];
            assert_eq!((added.kind, &added.output, added.name.as_str()), (Kind::Stage, &Output::Off, "Stage Screen 1"));
            assert!(state.screens_changed && state.screens_settings_open() && state.screen_details_open);
            assert_eq!(state.screen_selected, 1);
            assert_eq!(state.screens[0], room, "the audience screen is as it was");
            // With a stage screen the layouts can be switched.
            let (pictures, texts) = frame_with_pictures(&ctx, &show, &mut state);
            assert_eq!(pictures, layouts.len());
            assert!(has(&texts, "Edit layouts\u{2026}"));
            assert!(!has(&texts, "LAYOUT"), "with one stage screen the tiles need no caption");
            assert!(!has(&texts, "STAGE MESSAGE"), "the message field lives in Messages");
            assert!(!has(&texts, "Add a Stage Screen\u{2026}"));
            click(&ctx, &show, &mut state, egui::Id::unique(("stage layout tile", layouts[1].id)), vec2(0.0, 0.0));
            assert_eq!(state.screens[1].stage_layout, Some(layouts[1].id));
        });
    }

    #[test]
    fn with_no_stage_screen_the_stage_tab_fits_its_column_in_every_language() {
        use crate::i18n::Language;
        use crate::screens::{Output, Screen};
        for language in [Language::English, Language::Spanish, Language::Russian, Language::Ukrainian, Language::German]
        {
            crate::i18n::with_language(language, || {
                let show = show();
                let mut state = HomeState { live_tab: 4, ..HomeState::default() };
                state.screens = vec![Screen::new("Room".to_owned(), Output::Window)];
                // In the window's own faces, which the app carries: the same on every computer.
                let ctx = crate::studio::tests::styled();
                let (_, texts) = frame_with_pictures(&ctx, &show, &mut state);
                let key = ctx.read_response(egui::Id::unique("stage add screen")).expect("the key").rect;
                let words = t("tools.stage.add_screen", "Add a Stage Screen\u{2026}");
                let said = texts.iter().find(|(said, _)| said == words).map(|(_, rect)| *rect).expect("its words");
                // The key's words have room either side, the heading ends short of the
                // key, and nothing passes the column or is cut short.
                assert!(
                    said.min.x >= key.min.x + 8.0 && said.max.x <= key.max.x - 8.0,
                    "{language:?}: {said:?} in {key:?}"
                );
                let heading = t("right.tab.stage", "Stage").to_uppercase();
                // (The tab's key says the same word, above: the heading is the one drawn last.)
                let heading = texts.iter().rfind(|(said, _)| *said == heading).map(|(_, rect)| *rect).expect("heading");
                assert!(heading.max.x + 8.0 <= key.min.x, "{language:?}: {heading:?} and {key:?}");
                assert!(key.y_range().contains(heading.center().y), "{language:?}: {heading:?} on {key:?}'s row");
                for (said, rect) in texts.iter().filter(|(said, _)| !said.is_empty()) {
                    assert!(rect.max.x <= 340.5, "{language:?}: \u{201c}{said}\u{201d} ends at {}", rect.max.x);
                }
                // The tiles are two across and all one height: the names under each pair of
                // pictures are level.
                let names: Vec<Rect> = state
                    .stage_layouts
                    .iter()
                    .map(|layout| {
                        texts.iter().find(|(said, _)| *said == layout.name).map(|(_, rect)| *rect).expect("a name")
                    })
                    .collect();
                for pair in names.chunks(2).filter(|pair| pair.len() == 2) {
                    assert!((pair[0].min.y - pair[1].min.y).abs() < 2.0, "{language:?}: {pair:?}");
                }
            });
        }
    }

    #[test]
    fn with_no_stage_screen_the_stage_tab_shows_only_rows_of_layouts_that_fit_whole() {
        use crate::i18n::Language;
        use crate::screens::{Output, Screen};
        let layouts = crate::stage::builtin_layouts().len();
        for language in [Language::English, Language::Spanish, Language::Russian, Language::Ukrainian, Language::German]
        {
            crate::i18n::with_language(language, || {
                let show = show();
                let these = t(
                    "tools.stage.none",
                    "There is no stage screen yet. Add one to show the people on stage one of these layouts.",
                );
                let short = t(
                    "tools.stage.none_short",
                    "There is no stage screen yet. Add one to show the people on stage the words and what comes next.",
                );
                let mut seen = Vec::new();
                // From a column with no room for a picture to one with room for every layout.
                for tall in (200..=1000).step_by(6).map(|tall| tall as f32) {
                    let mut state = HomeState { live_tab: 4, ..HomeState::default() };
                    state.screens = vec![Screen::new("Room".to_owned(), Output::Window)];
                    let (pictures, texts) =
                        frame_sized(&egui::Context::default(), &show, &mut state, vec2(340.0, tall));
                    let has = |wanted: &str| texts.iter().any(|(said, _)| said == wanted);
                    // Nothing goes on past the column's foot: a row is shown whole or not at all.
                    for (said, rect) in &texts {
                        assert!(
                            rect.max.y <= tall,
                            "{language:?} at {tall}: \u{201c}{said}\u{201d} ends at {}",
                            rect.max.y
                        );
                    }
                    assert!(pictures == layouts || pictures % 2 == 0, "{language:?} at {tall}: {pictures} pictures");
                    let names = state.stage_layouts.iter().filter(|layout| has(&layout.name)).count();
                    assert_eq!(names, pictures, "{language:?} at {tall}: a name under every picture, and no other");
                    // The line points at the pictures only when there are some.
                    assert_eq!((has(these), has(short)), (pictures > 0, pictures == 0), "{language:?} at {tall}");
                    assert!(has(t("tools.stage.add_screen", "Add a Stage Screen\u{2026}")), "{language:?} at {tall}");
                    if !seen.contains(&pictures) {
                        seen.push(pictures);
                    }
                }
                // None, some rows and then every layout were shown along the way.
                assert!(seen.contains(&0) && seen.contains(&2) && seen.contains(&layouts), "{language:?}: {seen:?}");
            });
        }
    }

    #[test]
    fn a_tracks_menu_shows_its_file() {
        let show = show();
        let mut state = HomeState { live_tab: 5, ..HomeState::default() };
        let track = crate::audio::Track::of("/music/Walk In.wav".into());
        let id = track.id;
        state.audio.shown_mut().tracks = vec![track];
        let ctx = egui::Context::default();
        click(&ctx, &show, &mut state, egui::Id::unique(("audio track more", id)), vec2(0.0, 0.0));
        let mut time = ctx.input(|input| input.time);
        let mut step = |state: &mut HomeState, events| {
            time += 0.1;
            frame(&ctx, &show, state, events, time)
        };
        let menu = step(&mut state, vec![]);
        let place = |words: &str| menu.iter().find(|(said, _)| said == words).unwrap_or_else(|| panic!("{menu:?}")).1;
        let row = place(file_window::label());
        assert!(place("Rename").center().y < row.center().y && row.center().y < place("Remove").center().y);
        let press = |pressed| Event::PointerButton {
            pos: row.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for events in [vec![Event::PointerMoved(row.center())], vec![press(true)], vec![press(false)]] {
            step(&mut state, events);
        }
        assert_eq!(state.show_file_request, Some(Place::Track(id)));
        assert_eq!(state.audio_request, None, "nothing plays for it");
    }

    #[test]
    fn the_audio_keys_ask_the_player_for_what_it_can_do() {
        let show = show();
        let mut state = HomeState { live_tab: 5, audio_volume: 0.8, ..HomeState::default() };
        let tracks: Vec<crate::audio::Track> =
            ["One", "Two"].iter().map(|name| crate::audio::Track::of(format!("{name}.wav").into())).collect();
        let (first, second) = (tracks[0].id, tracks[1].id);
        state.audio.shown_mut().tracks = tracks;
        let ctx = egui::Context::default();
        // With nothing playing, Next chooses the track Play starts, and plays nothing.
        click(&ctx, &show, &mut state, egui::Id::unique("audio next"), vec2(0.0, 0.0));
        assert_eq!(state.audio_request, None);
        click(&ctx, &show, &mut state, egui::Id::unique("audio play"), vec2(0.0, 0.0));
        assert_eq!(state.audio_request.take(), Some(AudioRequest::Play(second)));
        // A track's row plays it.
        click(&ctx, &show, &mut state, egui::Id::unique(("audio track", first)), vec2(0.0, 0.0));
        assert_eq!(state.audio_request.take(), Some(AudioRequest::Play(first)));
        // Mute turns the level down to nothing, and back to where it was.
        click(&ctx, &show, &mut state, egui::Id::unique("audio mute"), vec2(0.0, 0.0));
        assert_eq!(state.audio_request.take(), Some(AudioRequest::Volume(0.0)));
        assert_eq!(state.audio_muted_from, Some(0.8), "kept where `sp audio mute off` finds it too");
        click(&ctx, &show, &mut state, egui::Id::unique("audio mute"), vec2(0.0, 0.0));
        assert_eq!(state.audio_request.take(), Some(AudioRequest::Volume(0.8)));
        assert_eq!(state.audio_muted_from, None);
    }

    #[test]
    fn a_card_or_track_renamed_in_place_keeps_its_name_where_and_as_it_was_and_its_height() {
        use crate::studio::tests::{click_frames, drawn, key, last_place_of, letters, same_letters, styled};
        let ctx = styled();
        let show = show();
        let mut state = HomeState::default();
        state.messages.push(Message::new("Notice for parents".to_owned()));
        state.props.push(crate::props::Prop::new("Logo".to_owned()));
        state.macros.push(crate::macros::Macro::new("Start the service".to_owned()));
        let track = tracks(&mut state, &["Walk-in", "Prelude"])[1];
        let ids = [state.messages[0].id, state.props[0].id, state.macros[0].id, track];
        let places = [("message card", 1), ("prop card", 2), ("macro card", 3), ("audio track", 5)];
        let names = ["Notice for parents", "Logo", "Start the service", "Prelude"];
        for (((place, tab), id), words) in places.into_iter().zip(ids).zip(names) {
            state.live_tab = tab;
            let drawn_tab = |state: &mut HomeState, events: Vec<Event>| {
                drawn(&ctx, events, |ui| live_tabs(ui, &show, state, &mut |_| None))
            };
            let card_id = egui::Id::unique((place, id));
            let card_id = if tab == 5 { card_id } else { card_id.with("card") };
            let card = || ctx.read_response(card_id).expect("drawn").rect;
            let before = letters(drawn_tab(&mut state, vec![]), words);
            let was = card();
            match tab {
                1 => {
                    state.message_selected = Some(id);
                    state.message_name_focus = true;
                }
                2 => {
                    state.prop_open = Some(id);
                    state.prop_name_focus = true;
                }
                3 => {
                    state.macro_open = Some(id);
                    state.macro_name_focus = true;
                }
                _ => ctx.data_mut(|data| {
                    data.insert_temp(egui::Id::unique("audio track renaming"), (id, true));
                }),
            }
            state.rename_started = true;
            drawn_tab(&mut state, vec![]).drop_without_applying_deltas();
            let edited = letters(drawn_tab(&mut state, vec![]), words);
            if tab == 5 {
                assert_eq!(before.0, edited.0, "{place}: same lettering");
                assert_eq!(before.1.len(), edited.1.len());
                for ((old, was), (new, now)) in before.1.iter().zip(&edited.1) {
                    assert_eq!(old, new);
                    assert!(was.distance(*now) <= 1.0, "{place}: {old} moved from {was:?} to {now:?}");
                }
            } else {
                same_letters(&before, &edited, place);
            }
            assert_eq!(card(), was, "{place}: as tall, in the same place");
            if tab != 5 {
                let field = match tab {
                    1 => "message name",
                    2 => "prop name",
                    _ => "macro name",
                };
                let name = egui::Id::unique((field, id));
                assert!(ctx.memory(|memory| memory.has_focus(name)));
                drawn_tab(&mut state, vec![Event::Text("Another name".to_owned())]).drop_without_applying_deltas();
                drawn_tab(&mut state, vec![key(egui::Key::Escape)]).drop_without_applying_deltas();
                assert!(!ctx.memory(|memory| memory.has_focus(name)), "{place}: Escape ends it");
                let saved = match tab {
                    1 => &state.messages[0].name,
                    2 => &state.props[0].name,
                    _ => &state.macros[0].name,
                };
                assert_eq!(saved, words, "Escape drops the draft");
            } else {
                let field = egui::Id::unique("audio track renaming").with(id);
                assert!(ctx.memory(|memory| memory.has_focus(field)));
                state.audio_playing = crate::audio::Playing {
                    track: Some(id),
                    position: Duration::from_secs(45),
                    length: Some(Duration::from_secs(187)),
                    paused: false,
                };
                let output = drawn_tab(&mut state, vec![Event::Text("Another name".to_owned())]);
                let length = last_place_of(&output, "3:07").expect("the track length stays visible while typing");
                assert!(card().contains(length));
                output.drop_without_applying_deltas();
                drawn_tab(&mut state, vec![key(egui::Key::Escape)]).drop_without_applying_deltas();
                assert!(!ctx.memory(|memory| memory.has_focus(field)), "{place}: Escape ends it");
                assert_eq!(
                    ctx.data(|data| data.get_temp::<AudioRename>(egui::Id::unique("audio track renaming"))),
                    None
                );
                assert_eq!(state.audio.shown().tracks[1].name, words, "Escape drops the draft");
                ctx.data_mut(|data| {
                    data.insert_temp(egui::Id::unique(AUDIO_TRACK_RENAMING), (id, true));
                });
                drawn_tab(&mut state, vec![]).drop_without_applying_deltas();
                drawn_tab(&mut state, vec![Event::Text("Another name".to_owned())]).drop_without_applying_deltas();
                let timers = ctx.read_response(egui::Id::unique(("live tab key", 0_usize))).expect("Timers tab");
                for events in click_frames(timers.rect.center(), egui::PointerButton::Primary) {
                    drawn_tab(&mut state, events).drop_without_applying_deltas();
                }
                assert_eq!(state.live_tab, 0);
                assert_eq!(state.audio.shown().tracks[1].name, "Another name", "leaving the field keeps the draft");
            }
        }
    }

    /// How another tab is opened while a field has the keyboard.
    #[derive(Clone, Copy, Debug)]
    enum OpenedBy {
        /// A click on its key.
        Key,
        /// The View menu's item, which sets the tab between two passes (`App::menu_action`).
        Menu,
    }

    /// A message (leaving by itself), a prop, a macro and a timer, each with its fold open, and
    /// the tabs open at `tab`.
    fn one_of_each(tab: usize) -> HomeState {
        let mut state = HomeState { live_tab: tab, ..HomeState::default() };
        let mut message = Message::new("Notice".to_owned());
        message.text = "Parents to the hall".to_owned();
        message.dismiss_after = Some(15);
        state.message_selected = Some(message.id);
        state.messages.push(message);
        let prop = crate::props::Prop::new("Logo".to_owned());
        state.prop_open = Some(prop.id);
        state.props.push(prop);
        let made = crate::macros::Macro::new("Start".to_owned());
        state.macro_open = Some(made.id);
        state.macros.push(made);
        let timer = Timer::new("Sermon".to_owned());
        state.timer_open = Some(timer.id);
        state.timers.push(timer);
        state
    }

    /// The field `field`, drawn in the open tab of `state`, is given the keyboard and `words`
    /// are typed over what it says; then tab `to` is opened `by` its key or the View menu.
    /// Returns the state after.
    fn typed_then_left(mut state: HomeState, field: egui::Id, words: &str, to: usize, by: OpenedBy) -> HomeState {
        use crate::studio::tests::{click_frames, drawn, styled};
        let ctx = styled();
        let show = show();
        let pass = |state: &mut HomeState, events: Vec<Event>| {
            drawn(&ctx, events, |ui| live_tabs(ui, &show, state, &mut |_| None)).drop_without_applying_deltas();
        };
        // The folds open and grown.
        for _ in 0..20 {
            pass(&mut state, vec![]);
        }
        ctx.memory_mut(|memory| memory.request_focus(field));
        pass(&mut state, vec![]);
        assert!(ctx.memory(|memory| memory.has_focus(field)), "{field:?} is drawn");
        let all = Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        pass(&mut state, vec![all]);
        pass(&mut state, vec![Event::Text(words.to_owned())]);
        match by {
            OpenedBy::Key => {
                let key = ctx.read_response(egui::Id::unique(("live tab key", to))).expect("the tab key").rect;
                for events in click_frames(key.center(), egui::PointerButton::Primary) {
                    pass(&mut state, events);
                }
            }
            OpenedBy::Menu => {
                state.open_tab(to);
                pass(&mut state, vec![]);
                pass(&mut state, vec![]);
            }
        }
        assert_eq!(state.live_tab, to, "{by:?}");
        assert!(!ctx.memory(|memory| memory.has_focus(field)), "{by:?}: the field gave up the keyboard");
        let page = ctx.data(|data| data.get_temp::<usize>(egui::Id::unique(PAGE_DRAWN)));
        assert_eq!(page, Some(to), "{by:?}: the page opened is drawn");
        state
    }

    #[test]
    fn what_is_typed_in_a_fold_is_kept_when_another_tab_is_opened() {
        for by in [OpenedBy::Key, OpenedBy::Menu] {
            // Messages: the name, the words and the seconds it stays.
            let state = one_of_each(1);
            let id = state.messages[0].id;
            let state = typed_then_left(state, egui::Id::unique(("message name", id)), "Car park", 0, by);
            assert_eq!(state.messages[0].name, "Car park", "{by:?}: a message's name");
            assert!(state.messages_changed);
            let state = one_of_each(1);
            let id = state.messages[0].id;
            let state = typed_then_left(state, egui::Id::unique(("message words", id)), "Lights on, please", 0, by);
            assert_eq!(state.messages[0].text, "Lights on, please", "{by:?}: a message's words");
            let state = one_of_each(1);
            let id = state.messages[0].id;
            let state = typed_then_left(state, egui::Id::unique(("message seconds", id)), "40", 2, by);
            assert_eq!(state.messages[0].dismiss_after, Some(40), "{by:?}: a message's seconds");
            // A prop's name, a macro's and a timer's.
            let state = one_of_each(2);
            let id = state.props[0].id;
            let state = typed_then_left(state, egui::Id::unique(("prop name", id)), "Church logo", 0, by);
            assert_eq!(state.props[0].name, "Church logo", "{by:?}: a prop's name");
            assert!(state.props_changed);
            let state = one_of_each(3);
            let id = state.macros[0].id;
            let state = typed_then_left(state, egui::Id::unique(("macro name", id)), "Walk-in", 1, by);
            assert_eq!(state.macros[0].name, "Walk-in", "{by:?}: a macro's name");
            let state = one_of_each(0);
            let id = state.timers[0].id;
            let state = typed_then_left(state, egui::Id::unique(("timer name", id)), "Preaching", 1, by);
            assert_eq!(state.timers[0].name, "Preaching", "{by:?}: a timer's name");
        }
        // The View menu's tab items set the tab as the test above does.
        let source = include_str!("main.rs");
        for (item, tab) in ["TimersTab", "MessagesTab", "PropsTab", "MacrosTab", "StageTab", "AudioTab"].iter().zip(0..)
        {
            assert!(source.contains(&format!("A::{item} => state.open_tab({tab}),")), "{item}");
        }
    }

    #[test]
    fn a_field_elsewhere_keeps_the_keyboard_when_the_view_menu_opens_a_tab() {
        use crate::studio::tests::{drawn, styled};
        let ctx = styled();
        let show = show();
        let mut state = one_of_each(1);
        // A field drawn left of the column, as the find box or a Settings page is.
        let elsewhere = egui::Id::unique("a field left of the tabs");
        let pass = |state: &mut HomeState| {
            drawn(&ctx, vec![], |ui| {
                ui.horizontal_top(|ui| {
                    let mut words = String::from("Grace");
                    ui.add_sized(vec2(200.0, 28.0), egui::TextEdit::singleline(&mut words).id(elsewhere));
                    ui.vertical(|ui| live_tabs(ui, &show, state, &mut |_| None));
                });
            })
            .drop_without_applying_deltas();
        };
        pass(&mut state);
        ctx.memory_mut(|memory| memory.request_focus(elsewhere));
        pass(&mut state);
        state.live_tab = 0;
        pass(&mut state);
        pass(&mut state);
        assert!(ctx.memory(|memory| memory.has_focus(elsewhere)), "the View menu takes no keyboard from it");
        assert_eq!(ctx.data(|data| data.get_temp::<usize>(egui::Id::unique(PAGE_DRAWN))), Some(0));
    }

    #[test]
    fn an_audio_playlist_renamed_keeps_its_menu_round_it_and_its_name_where_it_was() {
        use crate::studio::tests::{click_frames, drawn, key, last_place_of, letters, styled};
        let ctx = styled();
        let show = show();
        let mut state = HomeState { live_tab: 5, ..HomeState::default() };
        state.audio.shown_mut().name = "Walk-in".to_owned();
        let drawn_tab = |state: &mut HomeState, events: Vec<Event>| {
            drawn(&ctx, events, |ui| live_tabs(ui, &show, state, &mut |_| None))
        };
        let rect = |id| ctx.read_response(id).expect("drawn").rect;
        let picker = egui::Id::unique("audio playlist picker");
        let renaming = egui::Id::unique("audio playlist renaming");
        let field = renaming.with(state.audio.shown().id);
        let more = egui::Id::unique("audio playlist more");
        let before = letters(drawn_tab(&mut state, vec![]), "Walk-in");
        let (was, menu) = (rect(picker), rect(more));
        for events in click_frames(menu.center(), egui::PointerButton::Primary) {
            drawn_tab(&mut state, events).drop_without_applying_deltas();
        }
        let output = drawn_tab(&mut state, vec![]);
        let rename = last_place_of(&output, "Rename").expect("Rename in the playlist menu");
        output.drop_without_applying_deltas();
        for events in click_frames(rename, egui::PointerButton::Primary) {
            drawn_tab(&mut state, events).drop_without_applying_deltas();
        }
        let typed = letters(drawn_tab(&mut state, vec![]), "Walk-in");
        assert_eq!(rect(more), menu, "the menu stays beside the name");
        assert!(was.contains_rect(rect(field)), "the field is where the choice was");
        assert!(before.1[0].1.distance(typed.1[0].1) <= 2.0, "the text starts in the same place");
        assert!(ctx.memory(|memory| memory.has_focus(field)));
        drawn_tab(&mut state, vec![Event::Text("Walk-in music".to_owned())]).drop_without_applying_deltas();
        drawn_tab(&mut state, vec![key(egui::Key::Enter)]).drop_without_applying_deltas();
        assert_eq!(state.audio.shown().name, "Walk-in music", "Return keeps what was typed");
        assert_eq!(ctx.data(|data| data.get_temp::<AudioRename>(renaming)), None);
    }

    /// The VoxLive tab: a click anywhere on a screen's card puts its captions on; a second click
    /// on the card, with them on screen, leaves them there (it is no switch); the button of the
    /// card on screen reads On screen, and only it takes them off. Nothing is written under the
    /// cards.
    #[test]
    fn a_voxlive_card_puts_it_up_and_only_off_screen_takes_it_down() {
        use crate::keys::{Numbers, NumbersOf};
        use sp_engine::{Command, SlideRef};
        let screen = crate::voxlive::Screen {
            id: "abc2345".to_owned(),
            name: "Spanish".to_owned(),
            language: "es".to_owned(),
            mode: "captions".to_owned(),
            url: "https://voxlive.app/listen/grace/screen/abc2345".to_owned(),
            ..Default::default()
        };
        let label = screen.label();
        let item = crate::voxlive::item(std::slice::from_ref(&screen));
        let mut show = sp_engine::Show::new(vec![Arc::new(parse_song_text("One", "Words\n")), Arc::new(item)]);
        let ctx = egui::Context::default();
        let mut state = HomeState { voxlive_slot: Some(1), live_tab: 6, ..HomeState::default() };
        state.voxlive.screens = vec![screen];
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        let name = place_of(&texts, &label);
        assert!(texts.iter().any(|(text, _)| text == "Show"));
        // A click on the card's name, away from its button.
        point(&ctx, &show, &mut state, name, true);
        assert_eq!(
            state.voxlive_go,
            Some((0, crate::voxlive::PutOnBy::Click)),
            "a click on the card puts its captions on"
        );
        assert!(!state.voxlive_off);
        // The app puts them on.
        state.voxlive_go = None;
        show.apply(Command::GoTo(SlideRef { presentation: 1, slide: 0 }));
        let texts = point(&ctx, &show, &mut state, name, true);
        assert!(!state.voxlive_off, "a second click on the card leaves them on");
        assert_eq!(state.voxlive_go, None, "and asks for nothing: they are on");
        // Nor does its number.
        state.numbers = Some(Numbers { of: NumbersOf::Tab, since: ctx.input(|input| input.time), picked: Some(0) });
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert_eq!(state.voxlive_go, None, "its number, with them on");
        // Its button now takes them off.
        assert!(!texts.iter().any(|(text, _)| text == "Show"), "no Show while on screen");
        let off = place_of(&texts, "On screen");
        let texts = point(&ctx, &show, &mut state, off, true);
        assert!(state.voxlive_off, "On screen takes them off");
        assert_eq!(state.voxlive_go, None, "and asks for nothing on");
        // Nothing written under the cards: the last words drawn are the card's.
        let card_bottom =
            texts.iter().filter(|(text, _)| *text == label || text == "On screen" || text.ends_with("Captions"));
        let card_bottom = card_bottom.map(|(_, at)| at.max.y);
        let card_bottom = card_bottom.fold(f32::MIN, f32::max);
        let below: Vec<&String> =
            texts.iter().filter(|(_, at)| at.min.y > card_bottom + 12.0).map(|(text, _)| text).collect();
        assert!(below.is_empty(), "nothing under the cards: {below:?}");
    }

    #[test]
    fn a_live_voxlive_card_has_a_plain_plate_lit_lamp_and_latched_key() {
        use sp_engine::{Command, SlideRef};

        let screen = crate::voxlive::Screen {
            id: "abc2345".to_owned(),
            name: "Spanish".to_owned(),
            language: "es".to_owned(),
            mode: "captions".to_owned(),
            url: "https://voxlive.app/listen/grace/screen/abc2345".to_owned(),
            ..Default::default()
        };
        let item = crate::voxlive::item(std::slice::from_ref(&screen));
        let mut show = sp_engine::Show::new(vec![Arc::new(item)]);
        let ctx = egui::Context::default();
        let mut state = HomeState { voxlive_slot: Some(0), live_tab: 6, ..HomeState::default() };
        state.voxlive.screens = vec![screen];
        let card = egui::Id::unique(("voxlive card", 0usize));
        let key_id = egui::Id::unique(("voxlive show", 0usize));
        let lamp = card.with("card lamp");

        let (texts, blocks) = drawn(&ctx, &show, &mut state, vec![], next(&ctx));
        let key = ctx.read_response(key_id).expect("captions key").rect;
        assert!(key.contains(place_of(&texts, "Show")));
        assert!(
            blocks
                .iter()
                .any(|(rect, fill)| { *fill == kit::KEY && rect.contains(key.center()) && rect.min.y == key.min.y })
        );
        let dark = kit::lit_amount(&ctx, lamp, false, kit::Pace::Lamp);
        assert_eq!(dark, 0.0);

        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        let (texts, blocks) = drawn(&ctx, &show, &mut state, vec![], next(&ctx));
        let plate = ctx.read_response(card.with("card")).expect("captions card").rect;
        assert_eq!(ctx.read_response(key_id).expect("captions key").rect, key);
        assert!(key.contains(place_of(&texts, "On screen")));
        assert!(
            blocks.iter().any(|(rect, fill)| {
                *fill == kit::SEL && rect.contains(key.center()) && rect.min.y == key.min.y + 1.0
            })
        );
        assert!(blocks.iter().any(|(rect, fill)| *fill == kit::plate_face(false) && *rect == plate));
        assert_eq!(ctx.data(|data| data.get_temp::<Color32>(lamp.with("lamp colour"))), Some(kit::HOT));
        assert!(kit::lit_amount(&ctx, lamp, true, kit::Pace::Lamp) > dark);
    }

    #[test]
    fn a_translation_card_grows_for_a_long_screen_name_and_nothing_leaves_it() {
        let screen = |id: &str, name: &str| crate::voxlive::Screen {
            id: id.to_owned(),
            name: name.to_owned(),
            language: "es".to_owned(),
            mode: "captions".to_owned(),
            url: format!("https://voxlive.app/listen/grace/screen/{id}"),
            ..Default::default()
        };
        let long = "Main sanctuary balcony screen for the Spanish speaking congregation and guests ".repeat(3);
        let screens = vec![screen("abc2345", "Spanish"), screen("def6789", long.trim())];
        let item = crate::voxlive::item(&screens);
        let show = sp_engine::Show::new(vec![Arc::new(item)]);
        let ctx = crate::studio::tests::styled();
        let mut state = HomeState { voxlive_slot: Some(0), live_tab: 6, ..HomeState::default() };
        state.voxlive.screens = screens;
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        let output = draw_output(&ctx, &show, &mut state, vec![], next(&ctx));
        // Each text drawn: its galley, and where.
        let mut texts: Vec<(Arc<egui::Galley>, Rect)> = Vec::new();
        for clipped in &output.shapes {
            if let egui::Shape::Text(text) = &clipped.shape {
                texts.push((text.galley.clone(), text.visual_bounding_rect()));
            }
        }
        output.drop_without_applying_deltas();
        let plates: Vec<Rect> = (0..2_usize)
            .map(|index| {
                ctx.read_response(egui::Id::unique(("voxlive card", index)).with("card")).expect("its card").rect
            })
            .collect();
        assert_eq!(plates[0].height(), kit::CARD_TALL, "a short name and its language line fit the usual card");
        // How many lines of the long name fit depends on the computer's fonts: whatever they are,
        // the card is one of the two heights and holds everything.
        assert!([kit::CARD_TALL, TWO_LINE_CARD].contains(&plates[1].height()), "{}", plates[1].height());
        for (plate, name) in plates.iter().zip(["Spanish", "Main sanctuary"]) {
            let inside = |words: &str| {
                texts
                    .iter()
                    .find(|(galley, at)| galley.text().starts_with(words) && plate.contains(at.center()))
                    .unwrap_or_else(|| panic!("{words} is drawn on its card"))
            };
            let (name_galley, name_at) = inside(name);
            let (_, about_at) = inside("ES \u{b7} Captions");
            for (words, at) in [(name, name_at), ("the language line", about_at)] {
                assert!(plate.contains_rect(*at), "{words} at {at:?} leaves its card {plate:?}");
            }
            assert!(about_at.min.y >= name_at.max.y - 1.0, "the language line is under the name");
            if name == "Main sanctuary" {
                let rows = name_galley.rows.len();
                assert!(rows <= 2, "two lines at most: {rows}");
                assert!(name_galley.elided, "the long name is cut, with …");
                if rows == 2 {
                    assert_eq!(plate.height(), TWO_LINE_CARD, "two lines of a name and the language line");
                }
            }
        }
    }

    /// Only the pointer's click on a VoxLive card, or the card's number, puts its captions on:
    /// Return or Space on its Show button or on the card, given the keyboard (by Tab), never
    /// does, so a key pressed for the show can't start the captions. Each says what did it.
    #[test]
    fn voxlive_show_goes_on_by_a_click_never_by_enter_on_its_focused_button() {
        use crate::keys::{Numbers, NumbersOf};
        use crate::voxlive::PutOnBy;
        let screen = crate::voxlive::Screen {
            id: "abc2345".to_owned(),
            name: "Spanish".to_owned(),
            language: "es".to_owned(),
            mode: "captions".to_owned(),
            url: "https://voxlive.app/listen/grace/screen/abc2345".to_owned(),
            ..Default::default()
        };
        let item = crate::voxlive::item(std::slice::from_ref(&screen));
        let show = sp_engine::Show::new(vec![Arc::new(parse_song_text("One", "Words\n")), Arc::new(item)]);
        let ctx = egui::Context::default();
        let mut state = HomeState { voxlive_slot: Some(1), live_tab: 6, ..HomeState::default() };
        state.voxlive.screens = vec![screen];
        let key =
            |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        for focused in
            [egui::Id::unique(("voxlive show", 0usize)), egui::Id::unique(("voxlive card", 0usize)).with("card")]
        {
            for pressed in [egui::Key::Enter, egui::Key::Space] {
                ctx.memory_mut(|memory| memory.request_focus(focused));
                frame(&ctx, &show, &mut state, vec![], next(&ctx));
                assert!(ctx.memory(|memory| memory.has_focus(focused)), "the keyboard is on it");
                frame(&ctx, &show, &mut state, vec![key(pressed)], next(&ctx));
                assert_eq!(state.voxlive_go, None, "{pressed:?} on {focused:?} puts nothing on");
            }
        }
        // The pointer's click on Show does.
        point(&ctx, &show, &mut state, place_of(&texts, "Show"), true);
        assert_eq!(state.voxlive_go.take(), Some((0, PutOnBy::Click)), "a click on Show");
        // So does the card's number.
        state.numbers = Some(Numbers { of: NumbersOf::Tab, since: ctx.input(|input| input.time), picked: Some(0) });
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert_eq!(state.voxlive_go.take(), Some((0, PutOnBy::Number)), "its number");
    }

    /// Gives `focused` the keyboard, then presses Enter and Space on it, calling `check` after
    /// each to see that nothing changed on the screens.
    fn press_enter_and_space_on(
        ctx: &egui::Context,
        show: &sp_engine::Show,
        state: &mut HomeState,
        focused: egui::Id,
        mut check: impl FnMut(&HomeState, egui::Key),
    ) {
        let key =
            |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        frame(ctx, show, state, vec![], next(ctx));
        for pressed in [egui::Key::Enter, egui::Key::Space] {
            ctx.memory_mut(|memory| memory.request_focus(focused));
            frame(ctx, show, state, vec![], next(ctx));
            assert!(ctx.memory(|memory| memory.has_focus(focused)), "the keyboard is on {focused:?}");
            frame(ctx, show, state, vec![key(pressed)], next(ctx));
            check(state, pressed);
        }
    }

    /// A message's Show and Hide, and a prop's, are pressed by the pointer's click alone (or by
    /// the card's number): Return or Space on the key while it has the keyboard (Tab gives it
    /// that) shows and hides nothing, as for a VoxLive card's Show.
    #[test]
    fn a_message_and_a_prop_show_and_hide_by_a_click_never_by_return_or_space_on_their_focused_keys() {
        let show = show();
        let ctx = egui::Context::default();
        let message = Message::new("Phones".to_owned());
        let message_id = message.id;
        let mut state = HomeState { live_tab: 1, ..HomeState::default() };
        state.messages.push(message);
        let button = egui::Id::unique(("message show", message_id));
        press_enter_and_space_on(&ctx, &show, &mut state, button, |state, pressed| {
            assert!(state.message_live.is_none(), "{pressed:?} on the message's Show puts nothing on");
        });
        click(&ctx, &show, &mut state, button, egui::Vec2::ZERO);
        assert_eq!(state.message_live.as_ref().map(|(live, _)| live.id), Some(message_id), "a click shows it");
        press_enter_and_space_on(&ctx, &show, &mut state, button, |state, pressed| {
            assert!(state.message_live.is_some(), "{pressed:?} on the message's Hide takes nothing off");
        });
        click(&ctx, &show, &mut state, button, egui::Vec2::ZERO);
        assert!(state.message_live.is_none(), "a click hides it");

        let prop = crate::props::Prop::new("Logo".to_owned());
        let prop_id = prop.id;
        state.live_tab = 2;
        state.props.push(prop);
        let button = egui::Id::unique(("prop show", prop_id));
        press_enter_and_space_on(&ctx, &show, &mut state, button, |state, pressed| {
            assert!(state.props_live.is_empty(), "{pressed:?} on the prop's Show puts nothing on");
        });
        click(&ctx, &show, &mut state, button, egui::Vec2::ZERO);
        assert_eq!(state.props_live.len(), 1, "a click shows it");
        press_enter_and_space_on(&ctx, &show, &mut state, button, |state, pressed| {
            assert_eq!(state.props_live.len(), 1, "{pressed:?} on the prop's Hide takes nothing off");
        });
        click(&ctx, &show, &mut state, button, egui::Vec2::ZERO);
        assert!(state.props_live.is_empty(), "a click hides it");
    }

    /// A macro's Run runs it by the pointer's click alone (or by its number): Return or Space on it
    /// while it has the keyboard runs nothing.
    #[test]
    fn a_macro_runs_by_a_click_never_by_return_or_space_on_its_focused_key() {
        use crate::keys::{Numbers, NumbersOf};
        let show = show();
        let (ctx, mut state, id) = opened(vec![ShowAction::Clear { what: sp_model::ClearWhat::All }]);
        let button = egui::Id::unique(("macro run", id));
        press_enter_and_space_on(&ctx, &show, &mut state, button, |state, pressed| {
            assert!(state.actions_to_run.is_empty(), "{pressed:?} on Run runs nothing");
        });
        click(&ctx, &show, &mut state, button, egui::Vec2::ZERO);
        assert_eq!(state.actions_to_run.len(), 1, "a click runs it");
        // Its number still runs it.
        state.numbers = Some(Numbers { of: NumbersOf::Tab, since: ctx.input(|input| input.time), picked: Some(0) });
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert_eq!(state.actions_to_run.len(), 2, "its number");
    }

    /// A macro's card and a timer's card are carried when dragged (to a slide, which takes them
    /// in `home::slides`): what is carried is the macro or the timer by its id, and the drag
    /// neither runs the macro nor starts the timer nor opens its settings. A click still does
    /// what it did.
    #[test]
    fn a_macros_or_a_timers_card_dragged_is_carried_and_does_nothing_else() {
        use crate::home::CardDrag;
        let show = show();
        let (ctx, mut state, made) = opened(vec![ShowAction::Clear { what: sp_model::ClearWhat::All }]);
        let timer = Timer::new("Countdown".to_owned());
        let timer_id = timer.id;
        state.timers.push(timer);
        state.macro_open = None;
        let button = |at, pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for (tab, card, carried) in [
            (3, egui::Id::unique(("macro carried", made)), CardDrag::Macro(made)),
            (0, egui::Id::unique(("timer carried", timer_id)), CardDrag::Timer(timer_id)),
        ] {
            state.live_tab = tab;
            frame(&ctx, &show, &mut state, vec![], next(&ctx));
            // On the card's name, clear of its keys.
            let rect = ctx.read_response(card).expect("the card's grip").rect;
            let from = pos2(rect.min.x + 30.0, rect.min.y + 16.0);
            // A click there carries nothing and opens the card's settings.
            frame(&ctx, &show, &mut state, vec![Event::PointerMoved(from)], next(&ctx));
            frame(&ctx, &show, &mut state, vec![button(from, true)], next(&ctx));
            assert!(!egui::DragAndDrop::has_any_payload(&ctx), "a press alone carries nothing");
            frame(&ctx, &show, &mut state, vec![button(from, false)], next(&ctx));
            if tab == 3 {
                assert_eq!(state.macro_open, Some(made));
            }
            state.macro_open = None;
            state.timer_open = None;
            frame(&ctx, &show, &mut state, vec![Event::PointerMoved(from)], next(&ctx));
            frame(&ctx, &show, &mut state, vec![button(from, true)], next(&ctx));
            for step in 1..=3 {
                let at = from - vec2(40.0 * step as f32, 0.0);
                frame(&ctx, &show, &mut state, vec![Event::PointerMoved(at)], next(&ctx));
            }
            let held = egui::DragAndDrop::payload::<CardDrag>(&ctx).map(|held| *held);
            assert_eq!(held, Some(carried), "the card is carried by what it is");
            let to = from - vec2(120.0, 0.0);
            frame(&ctx, &show, &mut state, vec![button(to, false)], next(&ctx));
            frame(&ctx, &show, &mut state, vec![], next(&ctx));
            assert!(!egui::DragAndDrop::has_payload_of_type::<CardDrag>(&ctx), "let go, nothing is carried");
            assert!(state.actions_to_run.is_empty(), "carrying a macro doesn't run it");
            assert!(state.macro_open.is_none(), "carrying a macro leaves its fold closed");
            assert!(!state.timers[0].running() && state.timer_open.is_none(), "nor start or open a timer");
        }
        // A click on the timer's card still opens its settings.
        click(&ctx, &show, &mut state, egui::Id::unique(("timer card", timer_id)).with("card"), egui::Vec2::ZERO);
        assert_eq!(state.timer_open, Some(timer_id));
    }

    #[test]
    fn a_stage_layout_switches_by_a_click_never_by_return_or_space_when_focused() {
        use crate::screens::{Output, Screen};
        let show = show();
        let layouts = crate::stage::builtin_layouts();
        let ctx = egui::Context::default();
        let mut state = HomeState { live_tab: 4, ..HomeState::default() };
        state.screens = vec![Screen::stage("Band".to_owned(), Output::Window)];

        let tile = egui::Id::unique(("stage layout tile", layouts[1].id));
        press_enter_and_space_on(&ctx, &show, &mut state, tile, |state, pressed| {
            assert_eq!(state.screens[0].stage_layout, None, "{pressed:?} on a stage layout changes nothing");
        });
        click(&ctx, &show, &mut state, tile, egui::Vec2::ZERO);
        assert_eq!(state.screens[0].stage_layout, Some(layouts[1].id), "a click switches the stage layout");
    }

    /// On screen, the key of the VoxLive card that is on screen, is the same as its Show: Return
    /// or Space on it while it has the keyboard takes nothing off; the pointer's click does.
    #[test]
    fn voxlive_off_screen_takes_them_down_by_a_click_never_by_enter_on_its_focused_button() {
        use sp_engine::{Command, SlideRef};
        let screen = crate::voxlive::Screen {
            id: "abc2345".to_owned(),
            name: "Spanish".to_owned(),
            language: "es".to_owned(),
            mode: "captions".to_owned(),
            url: "https://voxlive.app/listen/grace/screen/abc2345".to_owned(),
            ..Default::default()
        };
        let item = crate::voxlive::item(std::slice::from_ref(&screen));
        let mut show = sp_engine::Show::new(vec![Arc::new(parse_song_text("One", "Words\n")), Arc::new(item)]);
        // The app has them on.
        show.apply(Command::GoTo(SlideRef { presentation: 1, slide: 0 }));
        let ctx = egui::Context::default();
        let mut state = HomeState { voxlive_slot: Some(1), live_tab: 6, ..HomeState::default() };
        state.voxlive.screens = vec![screen];
        let key = egui::Id::unique(("voxlive show", 0usize));
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert!(texts.iter().any(|(text, _)| text == "On screen"), "the card on screen says On screen");
        press_enter_and_space_on(&ctx, &show, &mut state, key, |state, pressed| {
            assert!(!state.voxlive_off, "{pressed:?} on On screen takes nothing off");
            assert_eq!(state.voxlive_go, None, "and asks for nothing");
        });
        click(&ctx, &show, &mut state, key, egui::Vec2::ZERO);
        assert!(state.voxlive_off, "a click on On screen takes them off");
    }

    #[test]
    fn typed_screen_words_show_by_click_or_return_in_the_field() {
        use crate::studio::tests::key;
        let show = show();
        let ctx = egui::Context::default();
        let mut state = HomeState { live_tab: 1, ..HomeState::default() };
        let quick = crate::messages::quick_message(&mut state.messages);
        state.messages[quick].look = crate::messages::Look::Centre;
        state.messages[quick].dismiss_after = Some(10);
        let id = egui::Id::unique("typed message");
        let field = id.with(("field", false));
        let send = id.with("show");
        let off = id.with("take off");
        let (texts, blocks) = drawn(&ctx, &show, &mut state, vec![], next(&ctx));
        place_of(&texts, "Type a message for the screens");
        let off_rect = ctx.read_response(off).expect("Take off is drawn").rect;
        let show_rect = ctx.read_response(send).expect("Show is drawn").rect;
        let inner = blocks
            .iter()
            .find(|(rect, fill)| {
                *fill == kit::plate_face(false) && rect.contains_rect(show_rect) && rect.contains_rect(off_rect)
            })
            .expect("the typed plate")
            .0
            .shrink(12.0);
        assert_eq!(show_rect.width(), off_rect.width());
        assert_eq!(off_rect.min.x - show_rect.max.x, 6.0);
        assert_eq!((show_rect.min.x, off_rect.max.x), (inner.min.x, inner.max.x));
        let depth = kit::Key::small().depth;
        assert_eq!((show_rect.height() - depth, off_rect.height() - depth), (kit::FIELD, kit::FIELD));
        assert!(place_of(&texts, "SAVED").y > off_rect.max.y);
        assert!(ctx.read_response(id.with(("destination", false))).is_none());
        assert!(ctx.read_response(id.with(("destination", true))).is_none());
        let quick_card = egui::Id::unique(("message card", state.messages[quick].id)).with("card");
        assert!(ctx.read_response(quick_card).is_none(), "the typed message has no saved card");

        click(&ctx, &show, &mut state, field, egui::Vec2::ZERO);
        frame(&ctx, &show, &mut state, vec![Event::Text("Welcome".to_owned())], next(&ctx));
        assert!(ctx.text_edit_focused());
        press_enter_and_space_on(&ctx, &show, &mut state, send, |state, pressed| {
            assert_eq!(state.message_live, None, "{pressed:?} on Show shows nothing");
        });
        click(&ctx, &show, &mut state, send, egui::Vec2::ZERO);
        let (live, _) = state.message_live.as_ref().expect("a click shows the typed words");
        assert_eq!(live.text, "Welcome");
        assert_eq!(live.look, crate::messages::Look::BottomBand);
        assert_eq!(live.dismiss_after, None);
        assert!(state.messages_changed);
        assert_eq!(crate::messages::quick_message(&mut state.messages), quick);
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        place_of(&texts, "Change it");
        place_of(&texts, "ON SCREEN");
        assert!(ctx.read_response(quick_card).is_none());

        press_enter_and_space_on(&ctx, &show, &mut state, off, |state, pressed| {
            assert!(state.message_live.is_some(), "{pressed:?} on Take off takes nothing off");
        });
        click(&ctx, &show, &mut state, off, egui::Vec2::ZERO);
        assert!(state.message_live.is_none());
        click(&ctx, &show, &mut state, field, egui::Vec2::ZERO);
        frame(&ctx, &show, &mut state, vec![key(egui::Key::Enter)], next(&ctx));
        assert_eq!(state.message_live.as_ref().map(|(live, _)| live.text.as_str()), Some("Welcome"));

        // Numbered as `sp message show N` counts: the quick message, made first, is 1 (on no
        // card), so the first saved card is 2.
        let saved = Message::new("Phones".to_owned());
        let saved_id = saved.id;
        state.messages.push(saved);
        state.numbers = Some(crate::keys::Numbers {
            of: crate::keys::NumbersOf::Tab,
            since: ctx.input(|input| input.time),
            picked: Some(1),
        });
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert_eq!(state.message_live.as_ref().map(|(live, _)| live.id), Some(saved_id), "the first saved card is 2");
    }

    #[test]
    fn typed_stage_words_have_their_own_draft_and_live_keys() {
        use crate::screens::{Output, Screen};
        use crate::studio::tests::key;
        let (ctx, show) = (egui::Context::default(), show());
        let mut state = HomeState {
            live_tab: 1,
            screens: vec![Screen::stage("Band".to_owned(), Output::Window)],
            message_draft: Some("Audience notice".to_owned()),
            ..HomeState::default()
        };
        let id = egui::Id::unique("typed message");
        let send = id.with("show");
        let off = id.with("take off");
        let output = draw_output(&ctx, &show, &mut state, vec![], next(&ctx));
        let [screens, stage] = [false, true]
            .map(|to_stage| ctx.read_response(id.with(("destination", to_stage))).expect("destination key").rect);
        assert_eq!(stage.min.x - screens.max.x, 3.0);
        assert_eq!(stage.width(), screens.width());
        for (rect, words) in [(screens, "SCREENS"), (stage, "STAGE")] {
            let word = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text)
                        if text.galley.text() == words && rect.contains(text.visual_bounding_rect().center()) =>
                    {
                        Some(text.visual_bounding_rect())
                    }
                    _ => None,
                })
                .expect("destination label");
            assert!(
                output.shapes.iter().any(|clipped| {
                    matches!(&clipped.shape, egui::Shape::Circle(lamp)
                    if lamp.radius == 3.0 && lamp.fill == kit::SOCKET
                        && rect.contains_rect(Rect::from_center_size(lamp.center, egui::Vec2::splat(6.0)))
                        && lamp.center.x + lamp.radius < word.min.x)
                }),
                "{words} has its lamp to the left"
            );
        }
        output.drop_without_applying_deltas();
        click(&ctx, &show, &mut state, send, egui::Vec2::ZERO);
        let on_screens = state.message_live.clone();
        assert!(on_screens.is_some());
        click(&ctx, &show, &mut state, id.with(("destination", true)), egui::Vec2::ZERO);
        assert!(state.message_to_stage);
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        place_of(&texts, "A note for the people on stage");
        let field = id.with(("field", true));
        click(&ctx, &show, &mut state, field, egui::Vec2::ZERO);
        frame(&ctx, &show, &mut state, vec![Event::Text("Check mics".to_owned())], next(&ctx));
        assert!(ctx.text_edit_focused());
        frame(&ctx, &show, &mut state, vec![key(egui::Key::Enter)], next(&ctx));
        assert!(state.stage_message_live, "Return in the field shows the words on stage");
        assert_eq!(state.stage_message, "Check mics");
        assert_eq!(state.message_live, on_screens);
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        place_of(&texts, "ON STAGE");
        press_enter_and_space_on(&ctx, &show, &mut state, off, |state, pressed| {
            assert!(state.stage_message_live, "{pressed:?} on Take off takes nothing off");
        });
        click(&ctx, &show, &mut state, off, egui::Vec2::ZERO);
        assert!(!state.stage_message_live, "a click takes the message off stage");
        press_enter_and_space_on(&ctx, &show, &mut state, send, |state, pressed| {
            assert!(!state.stage_message_live, "{pressed:?} on Show puts nothing on stage");
        });
        click(&ctx, &show, &mut state, send, egui::Vec2::ZERO);
        assert!(state.stage_message_live, "a click shows the stage message again");
        assert_eq!(state.message_live, on_screens);
    }

    #[test]
    fn take_off_takes_off_whatever_message_the_screens_lamp_shows() {
        let (ctx, show) = (egui::Context::default(), show());
        let saved = Message::new("Parking".to_owned());
        let mut state = HomeState {
            live_tab: 1,
            screens: vec![crate::screens::Screen::stage("Band".to_owned(), crate::screens::Output::Window)],
            message_live: Some((saved.clone(), Instant::now())),
            messages: vec![saved],
            ..HomeState::default()
        };
        let id = egui::Id::unique("typed message");
        let off = id.with("take off");
        // On the stage, which has nothing up, Take off has nothing to take off.
        state.message_to_stage = true;
        // Two passes, so the key read is the one drawn after the change.
        let settled = |state: &mut HomeState| {
            for _ in 0..2 {
                frame(&ctx, &show, state, vec![], next(&ctx));
            }
        };
        settled(&mut state);
        let takes_clicks = |ctx: &egui::Context| ctx.read_response(off).expect("Take off").sense.senses_click();
        assert!(!takes_clicks(&ctx), "nothing is up on stage");
        click(&ctx, &show, &mut state, off, egui::Vec2::ZERO);
        assert!(state.message_live.is_some(), "the screens' message stays");
        // On the screens, whose lamp is lit for the saved message, it takes that message off.
        state.message_to_stage = false;
        settled(&mut state);
        assert!(takes_clicks(&ctx), "a saved message is up");
        click(&ctx, &show, &mut state, off, egui::Vec2::ZERO);
        assert!(state.message_live.is_none(), "the saved message went off");
        settled(&mut state);
        assert!(!takes_clicks(&ctx), "and nothing is up now");
        // The typed one is taken off as before.
        state.message_draft = Some("Lights".to_owned());
        click(&ctx, &show, &mut state, id.with("show"), egui::Vec2::ZERO);
        assert!(state.message_live.as_ref().is_some_and(|(live, _)| live.quick));
        click(&ctx, &show, &mut state, off, egui::Vec2::ZERO);
        assert!(state.message_live.is_none());
    }

    #[test]
    fn a_saved_messages_number_is_the_one_sp_message_show_takes() {
        let (ctx, show) = (egui::Context::default(), show());
        // The quick message was made after the first saved one, so it is second.
        let mut messages = vec![Message::new("Parking".to_owned())];
        crate::messages::quick_message(&mut messages);
        messages.push(Message::new("Phones".to_owned()));
        messages.push(Message::new("Offering".to_owned()));
        let names: Vec<String> = messages.iter().map(|message| message.name.clone()).collect();
        let mut state = HomeState { live_tab: 1, messages, ..HomeState::default() };
        state.numbers = Some(crate::keys::Numbers {
            of: crate::keys::NumbersOf::Tab,
            since: ctx.input(|input| input.time),
            picked: None,
        });
        let output = draw_output(&ctx, &show, &mut state, vec![], next(&ctx));
        // The tag on each card, read from where it is drawn.
        let tags: Vec<(usize, Rect)> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => {
                    text.galley.text().parse::<usize>().ok().map(|number| (number, text.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect();
        output.drop_without_applying_deltas();
        let mut numbered = 0;
        for (at, message) in state.messages.iter().enumerate().filter(|(_, message)| !message.quick) {
            let card =
                ctx.read_response(egui::Id::unique(("message card", message.id)).with("card")).expect("its card").rect;
            let (number, _) = *tags.iter().find(|(_, tag)| card.contains_rect(*tag)).expect("a tag on the card");
            assert_eq!(number, at + 1, "{}", message.name);
            let typed = number.to_string();
            assert_eq!(crate::control::find("message", &names, &typed), Ok(at), "`sp message show {number}`");
            numbered += 1;
        }
        assert_eq!(numbered, 3);
        assert!(!tags.iter().any(|(number, _)| *number == 2), "the quick message has no card, so no 2");
        // Picking 3 shows the card tagged 3.
        state.numbers = Some(crate::keys::Numbers {
            of: crate::keys::NumbersOf::Tab,
            since: ctx.input(|input| input.time),
            picked: Some(2),
        });
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert_eq!(state.message_live.as_ref().map(|(live, _)| live.name.as_str()), Some("Phones"));
    }

    #[test]
    fn saved_messages_use_the_plain_plate_and_a_latched_hide_key() {
        let (ctx, show) = (egui::Context::default(), show());
        let message = Message::new("Phones".to_owned());
        let id = message.id;
        let mut state = HomeState { live_tab: 1, messages: vec![message], ..HomeState::default() };
        let key = egui::Id::unique(("message show", id));
        let card = egui::Id::unique(("message card", id)).with("card");
        click(&ctx, &show, &mut state, key, egui::Vec2::ZERO);
        let pointer = pos2(2.0, 2.0);
        let (texts, blocks) = drawn(&ctx, &show, &mut state, vec![Event::PointerMoved(pointer)], next(&ctx));
        let card = ctx.read_response(card).expect("saved card").rect;
        let key = ctx.read_response(key).expect("saved key").rect;
        assert!(key.contains(place_of(&texts, "Hide")));
        assert!(
            blocks.iter().any(|(rect, fill)| {
                *fill == kit::SEL && rect.contains(key.center()) && rect.min.y == key.min.y + 1.0
            }),
            "Hide has the grey face held one point down"
        );
        assert!(
            blocks.iter().any(|(rect, fill)| { *fill == kit::plate_face(false) && *rect == card }),
            "the card keeps the plain plate"
        );
    }

    #[test]
    fn message_summary_places_the_time_between_the_words_and_look() {
        let mut message = Message::new("Service".to_owned());
        message.look = Look::Centre;
        assert_eq!(message_summary(&message, "Starting soon", false), "Starting soon · Box");
        message.dismiss_after = Some(20);
        assert_eq!(message_summary(&message, "Starting soon", false), "Starting soon · leaves after 20s · Box");
        assert_eq!(
            message_summary(&message, "In {Timer: Gone}", true),
            "In {Timer: Gone} · There is no such timer · leaves after 20s · Box"
        );
    }

    #[test]
    fn saved_message_cards_wrap_and_keep_the_look() {
        let (ctx, show) = (egui::Context::default(), show());
        let mut message = Message::new("Service".to_owned());
        message.look = Look::LowerThird;
        let card = egui::Id::unique(("message card", message.id)).with("card");
        let show_key = egui::Id::unique(("message show", message.id));
        let mut state = HomeState { live_tab: 1, messages: vec![message], ..HomeState::default() };
        state.timers.push(Timer::new("Service starts".to_owned()));
        let mut check = |words: String, seconds, height, lines| {
            state.messages[0].text = words;
            state.messages[0].dismiss_after = seconds;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(340.0, 1400.0))),
                time: Some(next(&ctx)),
                ..Default::default()
            };
            let mut geometry = None;
            let mut output = ctx.run_ui(raw, |ui| {
                live_tabs(ui, &show, &mut state, &mut |_| None);
                // Read the rectangles while the same pass that painted the summary still owns
                // them. After run_ui, read_response can return the preceding pass's rectangles.
                geometry =
                    ctx.read_response(card).zip(ctx.read_response(show_key)).map(|(card, show)| (card.rect, show.rect));
            });
            output.textures_delta.clear();
            let (rect, show_rect) = geometry.expect("saved card and Show key");
            assert_eq!(rect.height(), height, "{}", state.messages[0].text);
            let (left, summary) = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if rect.contains(text.pos) && text.fallback_color == TEXT_FAINT => {
                        Some((text.pos.x, text.galley.rows.iter().map(|row| row.text()).collect::<Vec<_>>()))
                    }
                    _ => None,
                })
                .expect("summary is painted");
            assert_eq!(summary.len(), lines, "{summary:?}");
            assert!(summary.last().unwrap().ends_with("Lower third"), "{summary:?}");
            let room = show_rect.min.x - 8.0 - left;
            (summary.iter().map(|row| row.trim()).collect::<Vec<_>>().join(" "), room)
        };
        let (short, room) = check("Soon".into(), None, 48.0, 1);
        assert_eq!(short, "Soon · Lower third");
        // Pick a fixture that needs two lines at the measured width, using egui's ordinary
        // wrapping without a row limit.
        let words = ctx
            .fonts_mut(|fonts| {
                ["", " today", ". Please take your seats.", ". Please take your seats when the doors open."]
                    .into_iter()
                    .map(|end| format!("Service begins in {{timer:Service starts}}{end}"))
                    .find(|words| {
                        fonts
                            .layout(format!("{words} · Lower third"), FontId::proportional(12.0), TEXT_FAINT, room)
                            .rows
                            .len()
                            == 2
                    })
            })
            .expect("a summary that needs two lines");
        let (wrapped, _) = check(words, None, 57.0, 2);
        assert!(wrapped.contains("{timer:Service starts}") && !wrapped.contains('…'), "{wrapped}");
        let (cut, _) = check("Sunday service begins soon ".repeat(20), Some(20), 57.0, 2);
        assert!(cut.ends_with("… · leaves after 20s · Lower third"), "{cut}");
    }

    /// A message that names a timer that isn't there says so where it is typed and on its card, until
    /// there is one.
    #[test]
    fn a_message_with_a_timer_that_is_gone_says_so() {
        let (ctx, show) = (egui::Context::default(), show());
        let mut saved = Message::new("Service".to_owned());
        saved.text = "Starts in {timer:Walk-in}".to_owned();
        let mut quick = Message { quick: true, ..Message::new("Quick message".to_owned()) };
        quick.text = "In {Timer: Walk-in}".to_owned();
        let mut state = HomeState { live_tab: 1, messages: vec![quick, saved], ..HomeState::default() };
        let said = |state: &mut HomeState| {
            let mut drawn = Vec::new();
            for _ in 0..3 {
                drawn = frame(&ctx, &show, state, vec![], next(&ctx));
            }
            let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
            drawn.iter().filter(|(text, _)| one_line(text).contains("There is no such timer")).count()
        };
        assert_eq!(said(&mut state), 2, "under the typed words, and on the card");
        state.message_draft = Some("Welcome {sic}".to_owned());
        assert_eq!(said(&mut state), 1, "only the card's");
        state.message_draft = None;
        state.timers.push(Timer::new("walk-in".to_owned()));
        assert_eq!(said(&mut state), 0);
    }

    #[test]
    fn message_look_menu_offers_three_choices_and_keeps_a_saved_caption() {
        for (look, menu) in [
            (Look::BottomBand, &["Band", "Box", "Lower third"][..]),
            (Look::Caption, &["Band", "Box", "Lower third", "Caption"][..]),
        ] {
            let (ctx, show) = (egui::Context::default(), show());
            let message = Message { look, ..Message::new("Notice".to_owned()) };
            let id = message.id;
            let mut state =
                HomeState { live_tab: 1, message_selected: Some(id), messages: vec![message], ..HomeState::default() };
            let mut before = Vec::new();
            for _ in 0..4 {
                before = frame(&ctx, &show, &mut state, vec![], next(&ctx));
            }
            assert!(before.iter().any(|(text, _)| text == &format!("No words yet · {}", look.name())));
            click(&ctx, &show, &mut state, egui::Id::unique(("message look", id)), egui::Vec2::ZERO);
            let open = frame(&ctx, &show, &mut state, vec![], next(&ctx));
            assert_eq!(open[before.len()..].iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>(), menu);
            assert_eq!(state.messages[0].look, look);
        }
    }

    #[test]
    fn saved_message_settings_keep_words_and_switch_leaves_by_itself() {
        use crate::studio::tests::key;
        let (ctx, show) = (egui::Context::default(), show());
        let message = Message::new("Phones".to_owned());
        let id = message.id;
        let mut state =
            HomeState { live_tab: 1, message_selected: Some(id), messages: vec![message], ..HomeState::default() };
        state.timers.push(Timer::new("Service starts".to_owned()));
        for _ in 0..4 {
            frame(&ctx, &show, &mut state, vec![], next(&ctx));
        }
        let words = egui::Id::unique(("message words", id));
        click(&ctx, &show, &mut state, words, egui::Vec2::ZERO);
        frame(&ctx, &show, &mut state, vec![Event::Paste("Starts in {timer:Service starts}".to_owned())], next(&ctx));
        assert!(state.messages[0].text.is_empty(), "the draft waits in the field");
        frame(&ctx, &show, &mut state, vec![key(egui::Key::Enter)], next(&ctx));
        assert_eq!(state.messages[0].text, "Starts in {timer:Service starts}");
        let leaves = egui::Id::unique(("message leaves", id));
        click(&ctx, &show, &mut state, leaves.with("on"), egui::Vec2::ZERO);
        assert_eq!(state.messages[0].dismiss_after, Some(15));
        let (texts, blocks) = drawn(&ctx, &show, &mut state, vec![], next(&ctx));
        assert!(texts.iter().any(|(words, _)| words.contains("leaves after 15s")));
        let response = ctx.read_response(egui::Id::unique(("message seconds", id))).expect("seconds field");
        assert!(blocks.iter().any(|(rect, fill)| {
            *fill == kit::WINDOW && rect.width() == 46.0 && rect.contains(response.rect.center())
        }));
        click(&ctx, &show, &mut state, leaves.with("off"), egui::Vec2::ZERO);
        assert_eq!(state.messages[0].dismiss_after, None);
    }

    #[test]
    fn a_saved_messages_menu_has_only_duplicate_and_delete() {
        let (ctx, show) = (egui::Context::default(), show());
        let message = Message::new("Phones".to_owned());
        let more = egui::Id::unique(("message more", message.id));
        let mut state = HomeState { live_tab: 1, messages: vec![message], ..HomeState::default() };
        let before = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        click(&ctx, &show, &mut state, more, egui::Vec2::ZERO);
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        // The menu is painted after the page. Compare labels because empty galleys may have
        // NaN bounds, which egui refuses to compare.
        let mut labels = texts.iter().map(|(text, _)| text.as_str());
        for (label, _) in &before {
            assert_eq!(labels.next(), Some(label.as_str()));
        }
        assert_eq!(labels.collect::<Vec<_>>(), ["Duplicate", "Delete"]);
    }

    #[test]
    fn adding_saved_messages_gives_each_a_name_and_selects_it_in_the_fold() {
        use crate::studio::tests::key;
        let (ctx, show) = (egui::Context::default(), show());
        let mut state = HomeState { live_tab: 1, ..HomeState::default() };
        let add = egui::Id::unique(("tab heading +", "Saved"));
        click(&ctx, &show, &mut state, add, egui::Vec2::ZERO);
        click(&ctx, &show, &mut state, add, egui::Vec2::ZERO);
        let names: Vec<_> = state.messages.iter().map(|message| message.name.as_str()).collect();
        assert_eq!(names, ["New Message", "New Message 2"]);
        let second = state.messages[1].id;
        assert!(state.messages.iter().all(|message| message.text.is_empty()));
        assert_eq!(state.message_selected, Some(second));
        let name = egui::Id::unique(("message name", second));
        assert!(ctx.memory(|memory| memory.has_focus(name)));
        frame(&ctx, &show, &mut state, vec![Event::Text("Parking".to_owned())], next(&ctx));
        frame(&ctx, &show, &mut state, vec![key(egui::Key::Enter)], next(&ctx));
        assert_eq!(state.messages[1].name, "Parking");
    }
}
