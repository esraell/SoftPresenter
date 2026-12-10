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

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, Rect, Sense, pos2, vec2};

use crate::home::HomeState;
use crate::i18n::{t, tf, tk, tn, ts};
use crate::icons::Icon;
use crate::kit;
use crate::messages::Message;
use crate::quick_help::Hint;
use crate::screens::Kind;
use crate::studio::{
    CARD, CARD_RUNNING, CARD_SHOWN, Flat, HOVER, RADIUS_CARD, READY, TEXT, TEXT_DIM, TEXT_FAINT, Thumb,
    clicked_by_pointer, fixed, fixed_semibold, flat_button, flat_button_width, own_picture, paint_spaced, quiet_icon,
    semibold, signature, spaced,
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
    spaced(ui, &name.to_uppercase(), fixed_semibold(TAB_NAME), ink, 0.3)
}

/// Where each tab key stands in a block `width` wide whose top left corner is `min`: four in
/// the first row and three in the second, each row filling the width, while every name fits
/// its key; when one doesn't, each key as wide as its name needs, wrapping as they fall
/// (`kit::wrap_keys`). The lower edge of the last row's keys is the block's foot.
fn tab_key_places(ui: &egui::Ui, min: egui::Pos2, width: f32, names: &[&str]) -> Vec<Rect> {
    // A name keeps clear of the key's rim at its left and of the lamp in its corner.
    let needs: Vec<f32> = names.iter().map(|name| tab_name(ui, name, TEXT).size().x + 6.0 + 14.0).collect();
    let mut places = Vec::with_capacity(names.len());
    for (row, widths) in kit::wrap_keys(&needs, &[4, 3], width, TAB_KEYS_APART).into_iter().enumerate() {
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
pub fn live_tabs(ui: &mut egui::Ui, show: &sp_engine::Show, state: &mut HomeState, thumb: &mut Thumb) {
    let width = ui.available_width();
    // Translation's tab, once VoxLive is connected and has screens.
    let voxlive =
        state.voxlive_slot.and_then(|slot| show.presentations().get(slot)).is_some_and(|item| item.slide_count() > 0);
    let names = tab_names();
    let count = if voxlive { 7 } else { 6 };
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
    let places = tab_key_places(ui, ui.cursor().min, width, names);
    let foot = places.last().map_or(ui.cursor().min.y, |last| last.max.y) + 3.0;
    let (block, _) = ui.allocate_exact_size(vec2(width, foot - ui.cursor().min.y), Sense::hover());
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
        }
    }
    // While the tab's things are numbered, the keys are outlined in amber.
    if crate::keys::Numbers::showing(&state.numbers, crate::keys::NumbersOf::Tab) {
        let edge = egui::Stroke::new(1.5, crate::studio::CARE);
        ui.painter().rect_stroke(block.expand(3.0), 12.0, edge, egui::StrokeKind::Outside);
    }
    // Testing aid: scroll the open tab this far down, to take a picture of its foot in a window
    // too short to show all of it.
    static SCROLLED: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    let scrolled = *SCROLLED.get_or_init(|| crate::testing_aids::var("SOFTPRESENTER_TAB_SCROLL")?.parse().ok());
    ui.spacing_mut().item_spacing.y = 0.0;
    kit::page(ui, "live tab", scrolled, |ui| {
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
        match state.live_tab {
            0 => timers_tab(ui, state),
            1 => messages_tab(ui, state),
            2 => props_tab(ui, state, thumb),
            3 => macros_tab(ui, show, state),
            4 => stage_tab(ui, show, state, thumb),
            5 => audio_tab(ui, state),
            _ => voxlive_tab(ui, show, state),
        }
        ui.add_space(4.0);
    });
}

/// Testing aid: whether `SOFTPRESENTER_LIVE_TAB=kit` asked for the kit's sample page.
fn kit_sample_asked() -> bool {
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| crate::testing_aids::capture_var("SOFTPRESENTER_LIVE_TAB").as_deref() == Some("kit"))
}

/// The room between a tab's heading and its cards, and between one card and the next.
const GAP: f32 = 7.0;
/// The room inside a card, round what it holds.
const CARD_MARGIN: egui::Margin = egui::Margin { left: 13, right: 10, top: 9, bottom: 9 };
/// The room between the parts of a card.
const CARD_GAP: f32 = 10.0;
/// The face of a card's name.
fn name_font() -> FontId {
    semibold(13.0)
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

/// Words said when a tab has nothing in it yet.
fn empty_note(ui: &mut egui::Ui, words: &str) {
    kit::note(ui, words);
}

/// A card: the plate every card is drawn on (or, until its tab is rebuilt on the kit, a tint
/// of the card grey that says its thing is on screen or running), round corners, and room
/// round what it holds. The plate is drawn behind what the card holds, once they are laid out,
/// so `contents` may change it through the `fill` it is given: a card whose face takes a click
/// is drawn lighter while the pointer rests on it.
fn card<R>(ui: &mut egui::Ui, fill: Color32, contents: impl FnOnce(&mut egui::Ui, &mut Color32) -> R) -> R {
    let behind = ui.painter().add(egui::Shape::Noop);
    let mut prepared = egui::Frame::new().inner_margin(CARD_MARGIN).begin(ui);
    let mut fill = fill;
    let inside = &mut prepared.content_ui;
    inside.set_width(inside.available_width());
    let inner = contents(inside, &mut fill);
    let rect = prepared.end(ui).rect;
    let painter = ui.painter();
    // Painted into the place kept for it, behind what the card holds.
    let plate = if fill == CARD || fill == HOVER {
        kit::plate_shape(rect, kit::CARD_CORNER, fill == HOVER)
    } else {
        egui::Shape::rect_filled(rect, kit::CARD_CORNER, fill)
    };
    painter.set(behind, plate);
    inner
}

/// While the numbers show on the open tab (after modifier-1 to 7), the card's number at its
/// top left corner; and whether it was just picked by its number, which does what the card's
/// main key does. `row` is the card's first line; `place` counts from 0.
fn numbered(ui: &egui::Ui, state: &HomeState, row: Rect, place: usize) -> bool {
    let card = Rect::from_min_max(
        row.min - vec2(f32::from(CARD_MARGIN.left), f32::from(CARD_MARGIN.top)),
        row.max + vec2(f32::from(CARD_MARGIN.right), f32::from(CARD_MARGIN.bottom)),
    );
    numbered_at(ui, &state.numbers, card, place)
}

/// The same for a thing whose whole rectangle is known (a stage layout's tile, a track's row).
fn numbered_at(ui: &egui::Ui, numbers: &Option<crate::keys::Numbers>, rect: Rect, place: usize) -> bool {
    use crate::keys::{Numbers, NumbersOf};
    if place < 9 && Numbers::showing(numbers, NumbersOf::Tab) {
        crate::keys::number_badge(ui.painter(), rect, place + 1);
    }
    Numbers::picked(numbers, NumbersOf::Tab, place)
}

/// The part of a card behind its keys, which takes a right-click (for the card's menu), a
/// double-click and the pointer for a tooltip. `row` is the card's first line; this reaches
/// out over the card's margins.
fn card_back(ui: &egui::Ui, row: Rect, id: egui::Id) -> egui::Response {
    let reach = Rect::from_min_max(
        row.min - vec2(f32::from(CARD_MARGIN.left), f32::from(CARD_MARGIN.top)),
        row.max + vec2(f32::from(CARD_MARGIN.right), f32::from(CARD_MARGIN.bottom)),
    );
    ui.interact(reach, id, Sense::click())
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
fn fitted(ui: &egui::Ui, words: &str, font: FontId, ink: Color32, width: f32, rows: usize) -> Arc<egui::Galley> {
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

/// How long until the clock's next whole second, when a running timer's readout is drawn again.
/// Every timer, and the clock in the top bar, are drawn at the same moment, so the window is
/// drawn once a second however many run; a timer started part way through a second shows its
/// new second up to a second late.
fn until_next_second() -> Duration {
    let into_second =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.subsec_nanos());
    Duration::from_nanos(1_000_000_000 - u64::from(into_second))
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
    for index in 0..state.timers.len() {
        let timer = &state.timers[index];
        let id = timer.id;
        let card_id = egui::Id::unique(("timer card", id));
        let shown = kit::Card::new(card_id)
            .open(state.timer_open == Some(id))
            .lamp(timer.running().then_some(kit::OK))
            .show_with_underlay(
                ui,
                &mut (),
                |ui, row, ()| {
                    let [reset, _, _] = timer_keys(row);
                    carry_card(
                        ui,
                        row.with_max_x(reset.min.x - TIMER_GAP),
                        egui::Id::unique(("timer carried", id)),
                        crate::home::CardDrag::Timer(id),
                        &timer.name,
                    );
                },
                |ui, row, ()| timer_head(ui, row, card_id, timer, now, day),
                |ui, ()| timer_settings(ui, timer, &form, pending == Some(id)),
            );
        // A click on the card alone folds its settings out or away (the later clicks of a
        // double-click change nothing: the kit sees to that).
        let toggled = shown.toggled();
        let head = shown.head.on_hover_cursor(egui::CursorIcon::PointingHand).hint(t(
            "quickhelp.tools.timer.card",
            "Open this timer's settings under the card, or fold them away. Dragged onto a slide, the timer starts when that slide goes on screen.",
        )).status(timer.describe(&form));
        if numbered_at(ui, &state.numbers, head.rect, index) {
            asked = Some((index, TimerAsk::Toggle));
        }
        if let Some(action) = shown.inner {
            asked = Some((index, action));
        }
        if toggled {
            asked = Some((index, TimerAsk::Fold));
        }
        if let Some(Some(action)) = kit::context_menu(&head, timer_menu) {
            asked = Some((index, action));
        }
        if let Some((kind, overrun, renamed)) = shown.fold {
            let timer = &mut state.timers[index];
            let kind_changed = kind != timer.kind;
            if kind_changed || overrun != timer.allow_overrun {
                let reset = std::mem::discriminant(&kind) != std::mem::discriminant(&timer.kind)
                    || (kind_changed && matches!(kind, timers::Kind::CountdownTo { .. }) && !timer.running());
                timer.kind = kind;
                timer.allow_overrun = overrun;
                if reset {
                    timer.reset(day);
                }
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
            copy.allow_overrun = source.allow_overrun;
            copy.reset(day);
            state.timers.insert(index + 1, copy);
            state.timers_changed = true;
        }
        Some((index, TimerAsk::Delete)) => {
            state.delete_timer(index);
        }
        None => {}
    }
    if state.timers.iter().any(Timer::running) {
        ui.ctx().request_repaint_after(until_next_second() + Duration::from_millis(5));
    }
}

const TIMER_GAP: f32 = 8.0;

fn timer_keys(row: Rect) -> [Rect; 3] {
    let slot = |right, size| Rect::from_center_size(pos2(right - size / 2.0, row.center().y), vec2(size, size));
    let more = slot(row.max.x, 26.0);
    let start = slot(more.min.x - TIMER_GAP, 34.0);
    let reset = slot(start.min.x - TIMER_GAP, 34.0);
    [reset, start, more]
}

fn timer_head(ui: &egui::Ui, row: Rect, card_id: egui::Id, timer: &Timer, now: Instant, day: u32) -> Option<TimerAsk> {
    let [reset, start, more] = timer_keys(row);
    let y = row.center().y;
    let time_font = fixed(17.0);
    // Always room for the minus sign of a timer running over, so turning Runs over on or off
    // never changes the window's size.
    let wide = spaced(ui, "-00:00:00", time_font.clone(), TEXT_DIM, 0.0).size().x + 20.0;
    let right = reset.min.x - TIMER_GAP;
    let readout = Rect::from_min_size(pos2(right - wide, y - 15.0), vec2(wide, 30.0));
    let name = fitted(ui, &timer.name, name_font(), TEXT, readout.min.x - TIMER_GAP - row.min.x, 2);
    ui.painter().galley(pos2(row.min.x, y - name.size().y / 2.0), name, TEXT);
    kit::window(ui.painter(), readout, 6.0);
    let running = timer.running();
    let lit = kit::lit_amount(ui.ctx(), card_id.with("readout"), running, kit::Pace::Lamp);
    let ink = kit::mixed(kit::OK, TEXT_DIM, lit);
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
    if clicked_by_pointer(&start) {
        Some(TimerAsk::Toggle)
    } else if clicked_by_pointer(&reset) {
        Some(TimerAsk::Reset)
    } else {
        menu
    }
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

fn timer_settings(
    ui: &mut egui::Ui,
    timer: &Timer,
    form: &crate::clock::TimeForm,
    select_name: bool,
) -> (timers::Kind, bool, Option<String>) {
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
    (kind, overrun.unwrap_or(timer.allow_overrun), renamed)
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
    let key = Rect::from_min_size(pos2(rect.max.x - 28.0, rect.min.y), vec2(28.0, rect.height()));
    let field = rect.with_max_x(key.min.x - 6.0);
    let (hour, minute, second) = current;
    let typed = timer_field(ui, field, id, &form.time_of_day(hour, minute, second), "", timer_time_hint(), true);
    let time = typed.and_then(|text| form.parse_timer_time(&text, hour)).unwrap_or(current);
    let clock = kit::mark_key(ui, key, id.with("pad"), Icon::Clock, 15.0, false)
        .hint(t("dash.timer.pad", "Step the time with keys"));
    let step = egui::Popup::from_toggle_button_response(&clock)
        .anchor(field)
        .align(egui::RectAlign::BOTTOM_START)
        .gap(4.0)
        .frame(kit::menu_frame())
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
    const WIDE: f32 = 44.0;
    const GAP: f32 = 6.0;
    const STEP: f32 = 22.0;
    const WINDOW: f32 = 34.0;
    let period_width = if form.twelve { kit::word_key_width(ui, &[&form.am, &form.pm]) + GAP } else { 0.0 };
    let height = 2.0 * (STEP + GAP) + WINDOW;
    let (rect, _) = ui.allocate_exact_size(vec2(2.0 * WIDE + GAP + period_width, height), Sense::hover());
    let (hour, minute, _) = time;
    let display_hour = if form.twelve { (hour + 11) % 12 + 1 } else { hour };
    let mut picked = None;
    for (column, value, up, down) in
        [(0, display_hour, TimeStep::HourUp, TimeStep::HourDown), (1, minute, TimeStep::MinuteUp, TimeStep::MinuteDown)]
    {
        let x = rect.min.x + column as f32 * (WIDE + GAP);
        let key = |y| Rect::from_min_size(pos2(x, rect.min.y + y), vec2(WIDE, STEP));
        let up_key = kit::mark_key(ui, key(0.0), id.with(("pad up", column)), Icon::ChevronUp, 13.0, false)
            .hint(t("dash.timer.pad.up", "Step up"));
        let down_key =
            kit::mark_key(ui, key(height - STEP), id.with(("pad down", column)), Icon::ChevronDown, 13.0, false)
                .hint(t("dash.timer.pad.down", "Step down"));
        let window = Rect::from_min_size(pos2(x, rect.min.y + STEP + GAP), vec2(WIDE, WINDOW));
        kit::window(ui.painter(), window, 6.0);
        ui.painter().text(window.center(), Align2::CENTER_CENTER, format!("{value:02}"), fixed(17.0), TEXT);
        if up_key.clicked() {
            picked = Some(up);
        }
        if down_key.clicked() {
            picked = Some(down);
        }
    }
    if form.twelve {
        let x = rect.max.x - period_width + GAP;
        let top = rect.center().y - STEP - GAP / 2.0;
        let hint = t("quickhelp.tools.timer.period", "Choose whether the target time is AM or PM.");
        for (pm, words, y) in [(false, &form.am, top), (true, &form.pm, top + STEP + GAP)] {
            let key = Rect::from_min_max(pos2(x, y), pos2(rect.max.x, y + STEP));
            if kit::word_key(ui, key, id.with(("pad period", pm)), words, pm == (hour >= 12), true).hint(hint).clicked()
            {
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

/// What a message's card says under its name: its words on one line and its look.
fn message_summary(message: &Message) -> String {
    let words = message.text.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = if words.is_empty() { t("tools.message.no_words", "No words yet") } else { &words };
    format!("{words} · {}", message.look.name())
}

/// The plate for a message typed during the service. The two destinations keep separate drafts.
fn typed_message(ui: &mut egui::Ui, state: &mut HomeState) {
    let has_stage = state.screens.iter().any(|screen| screen.kind == Kind::Stage);
    state.message_to_stage &= has_stage;
    let tall = 24.0 + 14.0 + 2.0 * (kit::FIELD + 8.0) + if has_stage { kit::ROCKER + 8.0 } else { 0.0 };
    let (plate, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
    ui.painter().add(kit::plate_shape(plate, kit::CARD_CORNER, false));
    let inside = plate.shrink(12.0);
    let id = egui::Id::unique("typed message");
    let quick_live = state.message_live.as_ref().is_some_and(|(message, _)| message.quick);
    let stage = state.message_to_stage;
    let up = if stage { state.stage_message_live } else { quick_live };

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
        let wide = (inside.width() - 8.0) / 2.0;
        for (to_stage, words, hint, lit) in [
            (
                false,
                t("dash.message.to.screens", "Screens"),
                t("dash.message.to.screens.hint", "Type a message for the audience screens."),
                state.message_live.is_some(),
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
            let (key, face) = kit::key(ui, rect, target, &kit::Key::small().latched(chosen));
            let ink = if chosen || key.hovered() { TEXT } else { TEXT_DIM };
            paint_spaced(
                ui,
                face.center(),
                Align2::CENTER_CENTER,
                &words.to_uppercase(),
                fixed_semibold(10.5),
                ink,
                0.5,
            );
            kit::lamp(
                ui,
                pos2(face.min.x + 10.0, face.center().y),
                6.0,
                target.with("lamp"),
                lit.then_some(kit::HOT),
                kit::Pace::Lamp,
            );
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
    let show_wide = kit::word_key_width(ui, &[show, change]);
    let off_wide = kit::word_key_width(ui, &[take_off]);
    let y = rect.max.y + 8.0;
    let off_rect = Rect::from_min_size(pos2(inside.max.x - off_wide, y), vec2(off_wide, kit::FIELD));
    let show_rect = Rect::from_min_size(pos2(off_rect.min.x - 8.0 - show_wide, y), vec2(show_wide, kit::FIELD));
    let can_show = !words.trim().is_empty();
    let send = kit::word_key(ui, show_rect, id.with("show"), if up { change } else { show }, false, can_show)
        .hint(t("dash.message.show.hint", "Show the typed words at the chosen destination."));
    let off = kit::word_key(ui, off_rect, id.with("take off"), take_off, false, up)
        .hint(t("dash.message.take_off.hint", "Take the typed message off the chosen destination."));
    if can_show && (clicked_by_pointer(&send) || entered) {
        *draft = None;
        let words = words.trim().to_owned();
        if stage {
            state.stage_message = words;
            state.stage_message_live = true;
        } else {
            let at = crate::messages::quick_message(&mut state.messages);
            let message = &mut state.messages[at];
            message.text = words;
            message.look = crate::messages::Look::BottomBand;
            message.dismiss_after = None;
            state.message_live = Some((message.clone(), Instant::now()));
            state.messages_changed = true;
        }
        ui.ctx().request_repaint();
    }
    if clicked_by_pointer(&off) {
        if stage {
            state.stage_message_live = false;
        } else if quick_live {
            state.message_live = None;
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
    for (place, (index, message)) in
        state.messages.iter_mut().enumerate().filter(|(_, message)| !message.quick).enumerate()
    {
        let id = message.id;
        let showing = live == Some(id);
        let open = state.message_selected == Some(id);
        let shown =
            kit::Card::new(egui::Id::unique(("message card", id))).open(open).lamp(showing.then_some(kit::HOT)).show(
                ui,
                message,
                |ui, row, message| message_head(ui, row, message, showing, &state.keys),
                |ui, message| message_settings(ui, message, &state.timers, focus_name),
            );
        let toggled = shown.toggled();
        let head = shown.head.hint(t("dash.message.card.hint", "Open or close this saved message's settings."));
        if numbered_at(ui, &state.numbers, head.rect, place) {
            asked = Some((index, MessageAsk::Show(!showing)));
        }
        if let Some(action) = shown.inner {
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

fn message_head(
    ui: &mut egui::Ui,
    row: Rect,
    message: &Message,
    showing: bool,
    keys: &crate::key_table::KeyTable,
) -> Option<MessageAsk> {
    let id = message.id;
    let (show, hide) = (t("tools.show", "Show"), t("tools.hide", "Hide"));
    let wide = kit::word_key_width(ui, &[show, hide]);
    let y = row.center().y;
    let more = Rect::from_center_size(pos2(row.max.x - 13.0, y), vec2(26.0, 26.0));
    let button = Rect::from_center_size(pos2(more.min.x - 8.0 - wide / 2.0, y), vec2(wide, kit::FIELD));
    let text_wide = button.min.x - 8.0 - row.min.x;
    let name = fitted(ui, &message.name, name_font(), TEXT, text_wide, 1);
    let sub = fitted(ui, &message_summary(message), FontId::proportional(12.0), TEXT_FAINT, text_wide, 1);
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
    if clicked_by_pointer(&toggle) { Some(MessageAsk::Show(!showing)) } else { menu }
}

/// The settings kept under a saved message's card. Returns true if any setting changed.
fn message_settings(ui: &mut egui::Ui, message: &mut Message, timers: &[Timer], select_name: bool) -> bool {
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
    kit::fold_row_tall(ui, words_caption, 56.0, |ui, rect| {
        let edited = kit::EditField::new(egui::Id::unique(("message words", id)), &message.text)
            .multiline()
            .takes_empty()
            .faint(t("tools.message.words_hint", "Words to show"))
            .show(ui, rect);
        edited.response.hint(t("quickhelp.tools.message.words", "The words this message shows on the screens."));
        if let Some(words) = edited.kept {
            message.text = words;
            changed = true;
        }
    });
    kit::fold_row(ui, "", |ui, rect| {
        let words = t("tools.message.add_token", "Add Token…");
        let width = (kit::word_key_width(ui, &[words]) + 12.0).min(rect.width());
        let token_hint =
            t("quickhelp.tools.message.token", "Put the clock or a timer in the words, kept up to date as it shows.");
        let choice = kit::choice(
            ui,
            rect.with_max_x(rect.min.x + width),
            egui::Id::unique(("message token", id)),
            words,
            kit::ChoiceLook::Key,
        )
        .hint(token_hint);
        kit::menu(&choice, |ui| {
            if kit::menu_row(ui, None, None, t("tools.message.token.clock", "System Clock")).hint(token_hint).clicked()
            {
                message.text.push_str(crate::messages::CLOCK_TOKEN);
                changed = true;
            }
            for timer in timers {
                let name = &timer.name;
                let words = tf("tools.message.token.timer", "Timer: {name}", &[("name", name)]);
                if kit::menu_row(ui, None, None, &words).hint(token_hint).clicked() {
                    message.text.push_str(&crate::messages::timer_token(name));
                    changed = true;
                }
            }
        });
    });
    kit::fold_row(ui, t("dash.message.look", "Look"), |ui, rect| {
        let hint = t("quickhelp.tools.message.look", "How the message looks on the screens.");
        let choice =
            kit::choice(ui, rect, egui::Id::unique(("message look", id)), message.look.name(), kit::ChoiceLook::Window)
                .hint(hint);
        kit::menu(&choice, |ui| {
            for look in crate::messages::Look::ALL {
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
        on.then_some(54.0),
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
    own_picture(ui, thumb, rect, corner, key, &prop.slide, prop_theme(), said);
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

fn props_tab(ui: &mut egui::Ui, state: &mut HomeState, thumb: &mut Thumb) {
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
    for (index, prop) in state.props.iter_mut().enumerate() {
        let id = prop.id;
        let showing = state.props_live.iter().any(|(live, _)| live.id == id);
        let open = state.prop_open == Some(id);
        let card_id = egui::Id::unique(("prop card", id));
        let shown = kit::Card::new(card_id).open(open).lamp(showing.then_some(kit::HOT)).show(
            ui,
            prop,
            |ui, row, prop| prop_head(ui, row, thumb, prop, showing),
            |ui, prop| prop_settings(ui, prop, select_name),
        );
        let toggled = shown.toggled();
        let head = shown.head.hint(t(
            "dash.prop.card.hint",
            "Open or close this prop's settings. A double-click opens it in the editor.",
        ));
        if numbered_at(ui, &state.numbers, head.rect, index) {
            asked = Some((index, PropAsk::Show(!showing)));
        }
        if let Some(action) = shown.inner {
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
        if let Some((changed, edit)) = shown.fold {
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

fn prop_head(
    ui: &mut egui::Ui,
    row: Rect,
    thumb: &mut Thumb,
    prop: &crate::props::Prop,
    showing: bool,
) -> Option<PropAsk> {
    let id = prop.id;
    let y = row.center().y;
    let picture = Rect::from_min_size(pos2(row.min.x, y - 17.0), vec2(34.0 * 16.0 / 9.0, 34.0));
    kit::window(ui.painter(), picture, 4.0);
    prop_picture(ui, thumb, picture, 4.0, prop);

    let (show, hide) = (t("tools.show", "Show"), t("tools.hide", "Hide"));
    let wide = kit::word_key_width(ui, &[show, hide]);
    let more = Rect::from_center_size(pos2(row.max.x - 13.0, y), vec2(26.0, 26.0));
    let button = Rect::from_center_size(pos2(more.min.x - 8.0 - wide / 2.0, y), vec2(wide, kit::FIELD));
    let left = picture.max.x + 8.0;
    let name = fitted(ui, &prop.name, name_font(), TEXT, button.min.x - 8.0 - left, 2);
    let top = y - name.size().y / 2.0;
    ui.painter().galley(pos2(left, top), name, TEXT);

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
    if clicked_by_pointer(&toggle) { Some(PropAsk::Show(!showing)) } else { menu }
}

/// The fold keeps each setting as it is left. Returns whether a setting changed and whether
/// the editor was asked for.
fn prop_settings(ui: &mut egui::Ui, prop: &mut crate::props::Prop, select_name: bool) -> (bool, bool) {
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
        let words = prop_picture_name(prop).unwrap_or_else(|| t("dash.prop.made_in_editor", "Made in the editor"));
        kit::window(ui.painter(), rect, 6.0);
        let label = fitted(ui, words, FontId::proportional(13.0), TEXT, rect.width() - 18.0, 1);
        let at = rect.left_center() + vec2(9.0, -label.size().y / 2.0);
        ui.interact(rect, egui::Id::unique(("prop picture field", id)), Sense::hover()).full_name_and_hint(
            t("dash.prop.picture.hint", "The picture this prop shows."),
            label.elided.then_some(words),
        );
        ui.painter().galley(at, label, TEXT);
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
        on.then_some(54.0),
    );
    for key in keys {
        key.hint(t("dash.prop.clears.hint", "Choose whether the prop clears itself after a time."));
    }
    if let (Some(seconds), Some(rect)) = (prop.auto_clear, field) {
        let edited = kit::EditField::new(egui::Id::unique(("prop seconds", id)), &seconds.to_string())
            .fixed_width()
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
    (changed, edit)
}

fn prop_picture_name(prop: &crate::props::Prop) -> Option<&str> {
    let [object] = prop.slide.objects.as_slice() else { return None };
    let sp_model::ObjectKind::Image { file, file_name, .. } = &object.kind else { return None };
    let path = std::path::Path::new(file);
    if object.hidden || crate::media::is_video(path) {
        return None;
    }
    file_name.as_deref().filter(|name| !name.is_empty()).or_else(|| path.file_name()?.to_str())
}

/// The songs an action can name, each with its key: those in the library, in order.
fn listed_songs<'a>(
    show: &'a sp_engine::Show,
    state: &'a HomeState,
    hidden: [usize; 2],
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
    let hidden = state.bible.slots.unwrap_or([usize::MAX; 2]);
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

/// A macro's menu of steps under a heading: "Add a step" from + Add a step, "Change this step
/// to" from a step, with `current` that step. Returns the step chosen.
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
    Steps,
    Rename,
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
fn macro_menu(ui: &mut egui::Ui, made: &crate::macros::Macro, open: bool) -> Option<MacroAsk> {
    let mut asked = None;
    if ui.add(egui::Button::selectable(open, t("tools.macro.edit_steps", "Edit Steps…"))).clicked() {
        asked = Some(MacroAsk::Steps);
    }
    ui.menu_button(t("tools.macro.colour", "Colour"), |ui| {
        for ((key, english), color) in crate::macros::COLORS {
            if ui.add(egui::Button::selectable(made.color == color, t(key, english))).clicked() {
                asked = Some(MacroAsk::Color(color));
                ui.close();
            }
        }
    });
    let startup = t("tools.macro.run_at_start.menu", "Run When SoftPresenter Opens");
    if ui.add(egui::Button::selectable(made.on_startup, startup)).clicked() {
        asked = Some(MacroAsk::Startup);
    }
    if ui.button(t("tools.menu.rename", "Rename")).clicked() {
        asked = Some(MacroAsk::Rename);
    }
    if ui.button(t("tools.menu.duplicate", "Duplicate")).clicked() {
        asked = Some(MacroAsk::Duplicate);
    }
    ui.separator();
    if ui.button(t("tools.menu.delete", "Delete")).clicked() {
        asked = Some(MacroAsk::Delete);
    }
    asked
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

/// The room inside a macro's card, round its first line.
const MACRO_MARGIN: egui::Margin = egui::Margin { left: 12, right: 4, top: 6, bottom: 6 };

fn macros_tab(ui: &mut egui::Ui, show: &sp_engine::Show, state: &mut HomeState) {
    use crate::macros::Macro;
    // The macro whose steps are open under it, kept by the window.
    let open_id = egui::Id::unique("macro steps open");
    let mut open_macro = ui.data(|data| data.get_temp::<sp_model::Uuid>(open_id));
    // Testing aid: SOFTPRESENTER_MACRO_STEPS opens the first macro's steps, once.
    static AID_OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if steps_aid().is_some() && !state.macros.is_empty() && !AID_OPENED.swap(true, std::sync::atomic::Ordering::Relaxed)
    {
        open_macro = state.macros.first().map(|made| made.id);
    }
    let (_, add) = heading(ui, t("right.tab.macros", "Macros"), Some(t("tools.macro.new", "New macro")));
    kit::under_heading(ui);
    if add {
        let taken = |name: &str| state.macros.iter().any(|m| m.name == name);
        let base = t("tools.macro.default_name", "Macro");
        let name = (1..).map(|n| format!("{base} {n}")).find(|name| !taken(name)).unwrap_or_default();
        let made = Macro::new(name.clone());
        state.macro_rename = Some((made.id, name));
        state.rename_started = true;
        open_macro = Some(made.id);
        state.macros.push(made);
        state.macros_changed = true;
    }
    if state.macros.is_empty() {
        empty_note(
            ui,
            t(
                "tools.macro.none",
                "No macros. A macro does several things at once, such as clearing the screen and starting a timer.",
            ),
        );
        return;
    }
    let mut asked: Option<(usize, MacroAsk)> = None;
    let mut renamed: Option<Option<(sp_model::Uuid, String)>> = None;
    let mut rename_started = std::mem::take(&mut state.rename_started);
    let run_font = semibold(12.5);
    let run_word = t("tools.macro.run", "Run");
    let run_wide =
        12.0 + 10.0 + 6.0 + ui.painter().layout_no_wrap(run_word.to_owned(), run_font.clone(), TEXT).size().x + 12.0;
    for index in 0..state.macros.len() {
        let made = &state.macros[index];
        let id = made.id;
        let open = open_macro == Some(id);
        let steps: Vec<(String, bool)> = made.actions.iter().map(|action| step_words(show, state, action)).collect();
        egui::Frame::new().fill(CARD).corner_radius(RADIUS_CARD as u8).inner_margin(MACRO_MARGIN).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let made = &state.macros[index];
            let width = ui.available_width();
            let (row, _) = ui.allocate_exact_size(vec2(width, 34.7), Sense::hover());
            if numbered(ui, state, row, index) {
                asked = Some((index, MacroAsk::Run));
            }
            let reach = Rect::from_min_max(
                row.min - vec2(f32::from(MACRO_MARGIN.left), f32::from(MACRO_MARGIN.top)),
                row.max + vec2(f32::from(MACRO_MARGIN.right), f32::from(MACRO_MARGIN.bottom)),
            );
            let y = row.center().y;
            // From the right: ⋯, the chevron that opens the steps, and Run.
            let more = Rect::from_min_size(pos2(row.max.x - 28.0, y - 14.0), vec2(28.0, 28.0));
            let chevron = Rect::from_min_size(pos2(more.min.x - 2.0 - 28.0, y - 14.0), vec2(28.0, 28.0));
            let run = Rect::from_min_size(pos2(chevron.min.x - 6.0 - run_wide, y - 15.0), vec2(run_wide, 30.0));
            let text_wide = run.min.x - 8.0 - row.min.x;
            // Dragged by its name, it is carried to a slide, which then runs the macro as it goes
            // on screen. Not while it is being renamed: a drag in its name selects letters there.
            if state.macro_rename.as_ref().is_none_or(|(renaming, _)| *renaming != id) {
                let grip = Rect::from_min_max(reach.min, pos2(run.min.x - 8.0, reach.max.y));
                carry_card(ui, grip, egui::Id::unique(("macro carried", id)), crate::home::CardDrag::Macro(id), &made.name);
            }
            let back = ui.interact(reach, egui::Id::unique(("macro card", id)), Sense::click());
            let back = back.hint(t(
                "quickhelp.tools.macro.card",
                "A macro: steps run one after another, from Run or a key. Dragged onto a slide, it runs when that slide goes on screen.",
            ));
            // The name with the macro's colour as a dot before it, and under it how many steps.
            let colour = crate::home::color32(made.color);
            let name_left = row.min.x + 9.0 + 7.0;
            let name = fitted(ui, &made.name, name_font(), TEXT, text_wide - 16.0, 1);
            let count = made.actions.len();
            let steps_said = tn("tools.macro.steps", count as u64, "{n} step", "{n} steps", &[]);
            let said = if made.on_startup {
                tf("tools.macro.steps.at_start", "{steps} \u{b7} when SoftPresenter opens", &[("steps", &steps_said)])
            } else {
                steps_said
            };
            let sub = fitted(ui, &said, FontId::proportional(12.0), TEXT_FAINT, text_wide, 1);
            let name_y = row.min.y + 17.5 / 2.0;
            ui.painter().circle_filled(pos2(row.min.x + 4.5, name_y), 4.5, colour);
            match state.macro_rename.as_mut().filter(|(renaming, _)| *renaming == id) {
                Some((_, typed)) => {
                    let start = pos2(name_left, name_y);
                    let look = crate::studio::Lettering::plain(name_font(), TEXT);
                    let field = crate::studio::rename_field_at(ui, typed, &look, start, row.min.x + text_wide);
                    if std::mem::take(&mut rename_started) {
                        field.request_focus();
                    }
                    let (enter, escape) =
                        ui.input(|input| (input.key_pressed(egui::Key::Enter), input.key_pressed(egui::Key::Escape)));
                    if escape {
                        renamed = Some(None);
                    } else if enter || field.lost_focus() {
                        renamed = Some(Some((id, typed.clone())));
                    }
                }
                None => {
                    ui.painter().galley(pos2(name_left, name_y - name.size().y / 2.0), name, TEXT);
                }
            }
            ui.painter().galley(pos2(row.min.x, row.min.y + 18.5), sub, TEXT_FAINT);
            // Run: the only thing that runs the macro, and only by the pointer's click (or its
            // number): never Return or Space on it while it has the keyboard.
            let run_response = ui.interact(run, egui::Id::unique(("macro run", id)), Sense::click());
            crate::studio::paint_flat(ui.painter(), run, 9.0, Flat::Plain, run_response.hovered());
            let word = ui.painter().layout_no_wrap(run_word.to_owned(), run_font.clone(), TEXT);
            let icon = Rect::from_center_size(pos2(run.min.x + 12.0 + 5.0, y), vec2(10.0, 10.0));
            crate::icons::paint(ui.painter(), Icon::Play, icon, TEXT);
            ui.painter().galley(pos2(icon.max.x + 6.0, y - word.size().y / 2.0), word, TEXT);
            if clicked_by_pointer(&run_response.hint(t("tools.macro.run.hint", "Run this macro now"))) {
                asked = Some((index, MacroAsk::Run));
            }
            let glyph = if open { Icon::ChevronUp } else { Icon::ChevronDown };
            let hint = if open { t("tools.macro.hide_steps", "Hide its steps") } else { t("tools.macro.show_steps", "Its steps") };
            if quiet_icon(ui, chevron, egui::Id::unique(("macro steps", id)), glyph, 13.0, 0.78, None)
                .hint(hint)
                .clicked()
            {
                asked = Some((index, MacroAsk::Steps));
            }
            let more = quiet_icon(ui, more, egui::Id::unique(("macro more", id)), Icon::More, 16.0, 0.6, None)
                .hint(t("tools.more", "More"));
            egui::Popup::menu(&more).show(|ui| {
                if let Some(ask) = macro_menu(ui, made, open) {
                    asked = Some((index, ask));
                }
            });
            let summary = if steps.is_empty() {
                t("tools.macro.no_steps", "No steps yet").to_owned()
            } else {
                steps.iter().map(|(words, _)| words.as_str()).collect::<Vec<_>>().join("\n")
            };
            back.status(summary).context_menu(|ui| {
                if let Some(ask) = macro_menu(ui, made, open) {
                    asked = Some((index, ask));
                }
            });
            if !open {
                return;
            }
            // Whether it runs as SoftPresenter opens, in plain view (also in its menu).
            ui.add_space(6.0);
            let width_here = ui.available_width();
            ui.allocate_ui_with_layout(
                vec2(width_here, 22.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    let hint = t("tools.macro.run_at_start.hint", "Run this macro's steps as SoftPresenter opens");
                    if crate::home::switch(ui, made.on_startup, hint) {
                        asked = Some((index, MacroAsk::Startup));
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(t("tools.macro.run_at_start", "Run when SoftPresenter opens"))
                                .font(FontId::proportional(12.5))
                                .color(TEXT),
                        );
                    });
                },
            );
            ui.label(
                egui::RichText::new(t(
                    "tools.macro.audience_off_note",
                    "Audience Screens Off here takes effect before any screen draws, so the audience screens never flash on.",
                ))
                .font(FontId::proportional(11.5))
                .color(TEXT_FAINT),
            );
            // Its steps, in the order they are done. Each is a button (its words and a faint chevron)
            // that changes what it does, in place; its row is dragged to another place; × removes
            // it. Words naming something gone are amber, and wrap to a second line before they
            // are cut short.
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            let inner = width - 4.0;
            if steps.is_empty() {
                empty_note(ui, t("tools.macro.no_steps", "No steps yet"));
            }
            let mut rows: Vec<Rect> = Vec::with_capacity(steps.len());
            let (mut dragging, mut dropped) = (None, None);
            let font = FontId::proportional(12.5);
            // From the left: the number, the button (6 points of room round its words and the
            // chevron), and ×.
            let (number_wide, remove_wide, pad, mark) = (16.0, 26.0, 6.0, 9.0);
            let button_wide = inner - number_wide - remove_wide - 6.0;
            for (at, (words, gone)) in steps.iter().enumerate() {
                let ink = if *gone { crate::studio::CARE } else { TEXT };
                let text = fitted(ui, words, font.clone(), ink, button_wide - 3.0 * pad - mark, 2);
                let (line, _) = ui.allocate_exact_size(vec2(inner, (text.size().y + 6.0).max(26.0)), Sense::hover());
                rows.push(line);
                let cy = line.center().y;
                let button =
                    Rect::from_min_size(pos2(line.min.x + number_wide, line.min.y), vec2(button_wide, line.height()));
                // The whole row takes the press, ahead of ×, which is laid over it.
                let response = ui.interact(line, egui::Id::unique(("macro step", id, at)), Sense::click_and_drag());
                // Testing aid: SOFTPRESENTER_MACRO_STEPS=menu=N opens step N's menu, once.
                static AID_MENU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                if index == 0
                    && matches!(steps_aid(), Some(StepsAid::Menu(step)) if step == at + 1)
                    && !AID_MENU.swap(true, std::sync::atomic::Ordering::Relaxed)
                {
                    egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&response));
                }
                let menu_open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
                if response.hovered() || menu_open {
                    ui.painter().rect_filled(button, 6.0, crate::studio::BUTTON);
                }
                let number = format!("{}", at + 1);
                ui.painter().text(pos2(line.min.x, cy), Align2::LEFT_CENTER, number, fixed(12.0), TEXT_FAINT);
                ui.painter().galley(pos2(button.min.x + pad, cy - text.size().y / 2.0), text, ink);
                let chevron = Rect::from_center_size(pos2(button.max.x - pad - mark / 2.0, cy), vec2(mark, mark));
                crate::icons::paint(ui.painter(), Icon::ChevronDown, chevron, TEXT_FAINT);
                if response.dragged() {
                    dragging = Some(at);
                }
                if crate::studio::drag_let_go(&response) {
                    dropped = Some(at);
                }
                // A step whose thing has gone says why, always (it is drawn in amber).
                let response = if *gone {
                    response.greyed(t("tools.macro.step_gone.hint", "What this step names has gone: click to choose another"))
                } else {
                    response.hint(t("tools.macro.step.hint", "Click to change this step; drag it to another place"))
                };
                // A click (or a right-click) opens every step in groups, its own marked; the one
                // chosen takes its place.
                let change = |ui: &mut egui::Ui, asked: &mut Option<(usize, MacroAsk)>| {
                    let current = &made.actions[at];
                    let heading = t("tools.macro.change_step", "Change this step to");
                    if let Some(step) = step_menu(ui, show, state, heading, Some(current)) {
                        if step != *current {
                            *asked = Some((index, MacroAsk::Change(at, step)));
                        }
                        ui.close();
                    }
                };
                let opened = response.clicked() || response.secondary_clicked();
                egui::Popup::menu(&response)
                    .open_memory(opened.then_some(egui::SetOpenCommand::Toggle))
                    .show(|ui| change(ui, &mut asked));
                let remove = Rect::from_min_size(pos2(line.max.x - remove_wide, cy - 13.0), vec2(remove_wide, 26.0));
                if quiet_icon(
                    ui,
                    remove,
                    egui::Id::unique(("macro step remove", id, at)),
                    Icon::Close,
                    11.0,
                    0.6,
                    Some(crate::studio::BUTTON),
                )
                .hint(t("tools.macro.remove_step", "Remove this step"))
                .clicked()
                {
                    asked = Some((index, MacroAsk::Remove(at)));
                }
            }
            if index == 0 && steps_aid().is_some() {
                ui.data_mut(|data| data.insert_temp(steps_aid_rows(), rows.clone()));
            }
            // A step being dragged goes faint, its words follow the pointer, and an ink line shows
            // where it will go, by which half of a step the pointer is over; letting go moves it
            // there, and Escape leaves it where it was (as the playlist's items do).
            if let Some(y) = ui.input(|input| input.pointer.interact_pos()).map(|at| at.y) {
                let slot = crate::studio::drop_slot(&rows, y);
                if let Some(from) = dragging {
                    crate::studio::paint_rows_moving(ui.painter(), &rows, |at| at == from, slot, CARD);
                    crate::studio::paint_carried(ui.ctx(), &steps[from].0);
                }
                if let Some(from) = dropped {
                    let to = if slot > from { slot - 1 } else { slot };
                    if to != from {
                        asked = Some((index, MacroAsk::Move(from, to)));
                    }
                }
            }
            // + Add a step: a small button opening every step, in their groups.
            ui.add_space(6.0);
            let small = FontId::proportional(11.5);
            let words = t("tools.macro.add_step", "+ Add a step");
            let (place, _) = ui.allocate_exact_size(vec2(inner, 24.0), Sense::hover());
            let button = Rect::from_min_size(place.min, vec2(flat_button_width(ui, &[words], &small, 9.0), 24.0));
            let adding =
                flat_button(ui, button, egui::Id::unique(("macro add step", id)), words, small, Flat::Plain, true)
                    .hint(t("tools.macro.add_step.hint", "Add a step at the end"));
            egui::Popup::menu(&adding).show(|ui| {
                if let Some(action) = step_menu(ui, show, state, t("tools.macro.add_step.heading", "Add a step"), None) {
                    asked = Some((index, MacroAsk::Add(action)));
                    ui.close();
                }
            });
            ui.add_space(3.0);
        });
    }
    state.rename_started = rename_started;
    match renamed {
        Some(Some((id, name))) => {
            if let Some(made) = state.macros.iter_mut().find(|m| m.id == id)
                && !name.trim().is_empty()
            {
                made.name = name.trim().to_owned();
                state.macros_changed = true;
            }
            state.macro_rename = None;
        }
        Some(None) => state.macro_rename = None,
        None => {}
    }
    if let Some((index, ask)) = asked {
        let id = state.macros[index].id;
        // Running a macro or opening its steps changes nothing to save.
        state.macros_changed |= !matches!(ask, MacroAsk::Run | MacroAsk::Steps);
        match ask {
            MacroAsk::Run => state.actions_to_run.extend(state.macros[index].actions.iter().cloned()),
            MacroAsk::Steps => open_macro = if open_macro == Some(id) { None } else { Some(id) },
            MacroAsk::Rename => {
                state.macro_rename = Some((id, state.macros[index].name.clone()));
                state.rename_started = true;
            }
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
    }
    ui.data_mut(|data| match open_macro {
        Some(id) => {
            data.insert_temp(open_id, id);
        }
        None => data.remove::<sp_model::Uuid>(open_id),
    });
}

/// A line to drag along, as the Audio tab's place in the track and its level are: a slim track,
/// filled up to `fraction` in `fill`, with a round handle there. Returns where along it the
/// pointer is while it is pressed or dragged (`None` otherwise), and the response, whose
/// `drag_stopped` or `clicked` says when to act.
fn drag_line(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    fraction: f32,
    fill: Color32,
    enabled: bool,
) -> (Option<f32>, egui::Response) {
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let response = ui.interact(rect, id, sense);
    let held = response.is_pointer_button_down_on() || response.dragged();
    let at = (held || response.clicked() || response.drag_stopped())
        .then(|| response.interact_pointer_pos())
        .flatten()
        .map(|pointer| ((pointer.x - rect.min.x) / rect.width()).clamp(0.0, 1.0));
    let shown = at.unwrap_or(fraction).clamp(0.0, 1.0);
    let painter = ui.painter();
    let fade = if enabled { 1.0 } else { 0.4 };
    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 5.0));
    painter.rect_filled(track, 2.5, crate::studio::BUTTON_HOVER.gamma_multiply(fade));
    let filled = Rect::from_min_max(track.min, pos2(track.min.x + track.width() * shown, track.max.y));
    painter.rect_filled(filled, 2.5, fill.gamma_multiply(fade));
    let knob = pos2(track.min.x + track.width() * shown, track.center().y);
    painter.circle_filled(knob + vec2(0.0, 1.0), 7.5, Color32::from_black_alpha(90));
    painter.circle_filled(knob, 7.0, TEXT.gamma_multiply(fade));
    (at, response)
}

/// A round key of the audio player, `rect` wide (round, or a capsule when wider than tall):
/// the button grey, lighter under the pointer, or the ink for the big play key.
fn player_key(ui: &egui::Ui, rect: Rect, id: egui::Id, main: bool, enabled: bool) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, id, sense);
    let hovered = enabled && response.hovered();
    let fill = match (main, hovered) {
        (true, true) => Color32::WHITE,
        (true, false) => TEXT,
        (false, true) => crate::studio::BUTTON_HOVER,
        (false, false) => crate::studio::BUTTON,
    };
    ui.painter().rect_filled(rect, rect.height() / 2.0, if enabled { fill } else { fill.gamma_multiply(0.5) });
    response
}

/// Something asked of a track from its row.
enum TrackAsk {
    Play,
    Up,
    Down,
    Rename,
    Remove,
}

/// A track's menu, behind its ⋯ and a right-click on its row.
fn track_menu(ui: &mut egui::Ui, first: bool, last: bool) -> Option<TrackAsk> {
    let mut asked = None;
    if ui.button(t("tools.audio.play", "Play")).clicked() {
        asked = Some(TrackAsk::Play);
    }
    ui.separator();
    let up = ui.add_enabled(!first, egui::Button::new(t("tools.audio.move_up", "Move Up")));
    if up.reason(crate::studio::at_top()).clicked() {
        asked = Some(TrackAsk::Up);
    }
    let down = ui.add_enabled(!last, egui::Button::new(t("tools.audio.move_down", "Move Down")));
    if down.reason(crate::studio::at_bottom()).clicked() {
        asked = Some(TrackAsk::Down);
    }
    if ui.button(t("tools.menu.rename", "Rename")).clicked() {
        asked = Some(TrackAsk::Rename);
    }
    ui.separator();
    if ui.button(t("tools.audio.remove", "Remove")).clicked() {
        asked = Some(TrackAsk::Remove);
    }
    asked
}

/// The Audio tab's heading: the playlist shown, chosen from a drop-down, its ⋯ (Rename, New
/// Audio Playlist…, Delete) and + for a new audio playlist. A new one is shown with its name
/// ready to type where the drop-down was.
fn audio_heading(ui: &mut egui::Ui, state: &mut HomeState) {
    let (row, add) =
        heading(ui, t("right.tab.audio", "Audio"), Some(t("tools.audio.new_playlist", "New Audio Playlist\u{2026}")));
    let more = Rect::from_min_size(pos2(row.max.x - 28.0 - 8.0 - 28.0, row.min.y), vec2(28.0, 28.0));
    let select = Rect::from_min_size(pos2(more.min.x - 8.0 - 140.0, row.center().y - 12.0), vec2(140.0, 24.0));
    let renaming_id = egui::Id::unique("audio playlist renaming");
    let new_playlist = |ui: &egui::Ui, state: &mut HomeState| {
        let made = crate::audio::Playlist::new(state.audio.new_name());
        ui.data_mut(|data| data.insert_temp(renaming_id, made.name.clone()));
        state.audio.playlists.push(made);
        state.audio.current = state.audio.playlists.len() - 1;
        state.audio_changed = true;
    };
    if add {
        new_playlist(ui, state);
    }
    let renaming = ui.data(|data| data.get_temp::<String>(renaming_id));
    let name = state.audio.shown().name.clone();
    match renaming {
        Some(mut typed) => {
            // The menu stays drawn round the name, which is typed where it was shown.
            small_select(ui, select, egui::Id::unique("audio playlist picker"), "").no_hint();
            let start = pos2(select.min.x + 8.0, select.center().y);
            let look = crate::studio::Lettering::plain(FontId::proportional(11.5), TEXT);
            let field = crate::studio::rename_field_at(ui, &mut typed, &look, start, select.max.x - 22.0);
            let (enter, escape) =
                ui.input(|input| (input.key_pressed(egui::Key::Enter), input.key_pressed(egui::Key::Escape)));
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            if escape {
                ui.data_mut(|data| data.remove::<String>(renaming_id));
            } else if enter || field.lost_focus() {
                if !typed.trim().is_empty() {
                    state.audio.shown_mut().name = typed.trim().to_owned();
                    state.audio_changed = true;
                }
                ui.data_mut(|data| data.remove::<String>(renaming_id));
            } else {
                ui.data_mut(|data| data.insert_temp(renaming_id, typed));
            }
        }
        None => {
            let picker = small_select(ui, select, egui::Id::unique("audio playlist picker"), &name)
                .hint(t("tools.audio.choose_playlist", "Choose an audio playlist"));
            egui::Popup::menu(&picker).show(|ui| {
                let names: Vec<String> = state.audio.playlists.iter().map(|playlist| playlist.name.clone()).collect();
                for (at, other) in names.iter().enumerate() {
                    if ui.add(egui::Button::selectable(at == state.audio.current, other.as_str())).clicked() {
                        state.audio.current = at;
                        state.audio_changed = true;
                    }
                }
            });
        }
    }
    let more = quiet_icon(ui, more, egui::Id::unique("audio playlist more"), Icon::More, 16.0, 0.6, Some(CARD))
        .hint(t("tools.more", "More"));
    let many = state.audio.playlists.len() > 1;
    egui::Popup::menu(&more).show(|ui| {
        if ui.button(t("tools.menu.rename", "Rename")).clicked() {
            ui.data_mut(|data| data.insert_temp(renaming_id, name.clone()));
        }
        if ui.button(t("tools.audio.new_playlist", "New Audio Playlist\u{2026}")).clicked() {
            new_playlist(ui, state);
        }
        ui.separator();
        // At once, asking nothing: Undo puts it back (the files stay on this computer).
        let delete = ui.add_enabled(many, egui::Button::new(t("tools.menu.delete", "Delete")));
        if delete.reason(t("tools.audio.one_playlist", "There is always one audio playlist")).clicked() {
            state.delete_audio_playlist(state.audio.current.min(state.audio.playlists.len() - 1));
        }
    });
}

fn audio_tab(ui: &mut egui::Ui, state: &mut HomeState) {
    use crate::audio::clock;
    use crate::home::AudioRequest;
    audio_heading(ui, state);
    kit::under_heading(ui);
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
    egui::Frame::new()
        .fill(CARD)
        .corner_radius(RADIUS_CARD as u8)
        .inner_margin(egui::Margin { left: 14, right: 14, top: 14, bottom: 12 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 12.0;
            let width = ui.available_width();
            // What plays.
            let (now, _) = ui.allocate_exact_size(vec2(width, 39.0), Sense::hover());
            let (said, said_ink) = match (playing.track, playing.paused, current) {
                (Some(_), false, _) => (t("tools.audio.playing", "PLAYING"), READY),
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
            let fraction = length.map_or(0.0, |length| {
                (playing.position.as_secs_f32() / length.as_secs_f32().max(0.001)).clamp(0.0, 1.0)
            });
            let line = Rect::from_min_max(pos2(seek.min.x + 52.0, seek.min.y), pos2(seek.max.x - 52.0, seek.max.y));
            let fill = if playing.track.is_some() && !playing.paused { READY } else { TEXT };
            let (dragged, response) =
                drag_line(ui, line, egui::Id::unique("audio seek"), fraction, fill, length.is_some());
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
            let (keys, _) = ui.allocate_exact_size(vec2(width, 48.0), Sense::hover());
            let y = keys.center().y;
            let mut x = keys.center().x - 120.0;
            let mut next_rect = |wide: f32, tall: f32| {
                let rect = Rect::from_min_size(pos2(x, y - tall / 2.0), vec2(wide, tall));
                x += wide + 10.0;
                rect
            };
            let (previous, back, play, forward, next) = (
                next_rect(36.0, 36.0),
                next_rect(40.0, 36.0),
                next_rect(48.0, 48.0),
                next_rect(40.0, 36.0),
                next_rect(36.0, 36.0),
            );
            let loaded = playing.track.is_some();
            let steps = list.len() > 1 || loaded;
            let glyph = |rect: Rect, icon: Icon, side: f32, ink: Color32| {
                crate::icons::paint(ui.painter(), icon, Rect::from_center_size(rect.center(), vec2(side, side)), ink);
            };
            let ink = |enabled: bool| if enabled { TEXT } else { TEXT_FAINT };
            if player_key(ui, previous, egui::Id::unique("audio previous"), false, steps)
                .hint(t("tools.audio.previous", "Previous track (the start of this one first)"))
                .clicked()
            {
                if loaded && playing.position.as_secs_f32() > 3.0 {
                    request = Some(AudioRequest::Skip(-(playing.position.as_secs_f32() + 1.0)));
                } else if let Some(at) = place.filter(|_| !list.is_empty()) {
                    let before = list[(at + list.len() - 1) % list.len()];
                    if loaded {
                        request = Some(AudioRequest::Play(before));
                    }
                    ready_now = Some(before);
                }
            }
            glyph(previous, Icon::ChevronLeft, 14.0, ink(steps));
            let font = fixed_semibold(11.5);
            if player_key(ui, back, egui::Id::unique("audio back"), false, loaded)
                .hint(t("tools.audio.back", "Back 15 seconds"))
                .clicked()
            {
                request = Some(AudioRequest::Skip(-15.0));
            }
            ui.painter().text(back.center(), Align2::CENTER_CENTER, "\u{2212}15", font.clone(), ink(loaded));
            let can_play = loaded || current.is_some();
            let pausing = loaded && !playing.paused;
            let hint = if pausing { t("tools.audio.pause", "Pause") } else { t("tools.audio.play", "Play") };
            if player_key(ui, play, egui::Id::unique("audio play"), true, can_play).hint(hint).clicked() {
                request = Some(match (loaded, current) {
                    (true, _) => AudioRequest::TogglePause,
                    (false, Some(id)) => AudioRequest::Play(id),
                    (false, None) => AudioRequest::TogglePause,
                });
            }
            let (icon, nudge) = if pausing { (Icon::Pause, 0.0) } else { (Icon::Play, 1.5) };
            glyph(play.translate(vec2(nudge, 0.0)), icon, 16.0, Color32::from_gray(17));
            if player_key(ui, forward, egui::Id::unique("audio forward"), false, loaded)
                .hint(t("tools.audio.forward", "Forward 15 seconds"))
                .clicked()
            {
                request = Some(AudioRequest::Skip(15.0));
            }
            ui.painter().text(forward.center(), Align2::CENTER_CENTER, "+15", font, ink(loaded));
            let can_next = list.len() > 1;
            if player_key(ui, next, egui::Id::unique("audio next"), false, can_next)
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
            glyph(next, Icon::ChevronRight, 14.0, ink(can_next));

            // The level: mute, a line to drag, and the level in numbers.
            let (level_row, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
            let mute = Rect::from_min_size(pos2(level_row.min.x, level_row.center().y - 14.0), vec2(28.0, 28.0));
            let mute_response = ui.interact(mute, egui::Id::unique("audio mute"), Sense::click());
            if mute_response.hovered() {
                ui.painter().rect_filled(mute, crate::studio::RADIUS, crate::studio::BUTTON);
            }
            let (icon, ink, hint) = match muted_from {
                Some(_) => (
                    Icon::Muted,
                    crate::studio::CARE,
                    t("tools.audio.muted.hint", "Muted. Click to bring the sound back"),
                ),
                None => (Icon::Sound, TEXT_DIM, t("tools.audio.mute", "Mute")),
            };
            crate::icons::paint(ui.painter(), icon, Rect::from_center_size(mute.center(), vec2(15.0, 15.0)), ink);
            if mute_response.hint(hint).clicked() {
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
            let (moved, response) = drag_line(ui, line, egui::Id::unique("audio level"), level / LOUDEST, TEXT, true);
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

            // How tracks follow one another, under a line.
            // Play through, Shuffle and Loop in a row, and the crossfade in the row under them.
            let (options, _) = ui.allocate_exact_size(vec2(width, 35.0 + 30.0), Sense::hover());
            ui.painter().hline(options.x_range(), options.min.y, egui::Stroke::new(1.0, crate::studio::LINE));
            let y = options.min.y + 10.0 + 12.0;
            let small = FontId::proportional(11.5);
            let through_words = t("tools.audio.through", "Play through");
            let through_wide = flat_button_width(ui, &[through_words], &small, 9.0);
            let through = Rect::from_min_size(pos2(options.min.x, y - 12.0), vec2(through_wide, 24.0));
            let look = if state.audio.through { Flat::On } else { Flat::Plain };
            if flat_button(ui, through, egui::Id::unique("audio through"), through_words, small.clone(), look, true)
                .hint(t("tools.audio.through.hint", "When a track ends, go on to the next"))
                .clicked()
            {
                state.audio.through = !state.audio.through;
                state.audio_changed = true;
            }
            let shuffle_words = t("tools.audio.shuffle", "Shuffle");
            let shuffle_wide = flat_button_width(ui, &[shuffle_words], &small, 9.0);
            let shuffle = Rect::from_min_size(pos2(through.max.x + 6.0, y - 12.0), vec2(shuffle_wide, 24.0));
            let look = if state.audio.shuffle { Flat::On } else { Flat::Plain };
            if flat_button(ui, shuffle, egui::Id::unique("audio shuffle"), shuffle_words, small.clone(), look, true)
                .hint(t("tools.audio.shuffle.hint", "Play the tracks in a random order"))
                .clicked()
            {
                state.audio.shuffle = !state.audio.shuffle;
                state.audio_changed = true;
            }
            let loop_words = t("tools.audio.loop", "Loop");
            let loop_wide = flat_button_width(ui, &[loop_words], &small, 9.0);
            let looping = Rect::from_min_size(pos2(shuffle.max.x + 6.0, y - 12.0), vec2(loop_wide, 24.0));
            let look = if state.audio.looping { Flat::On } else { Flat::Plain };
            if flat_button(ui, looping, egui::Id::unique("audio loop"), loop_words, small, look, true)
                .hint(t(
                    "tools.audio.loop.hint",
                    "Keep playing until stopped: after the last track, start again from the first (with Play through off, play this track again)",
                ))
                .clicked()
            {
                state.audio.looping = !state.audio.looping;
                state.audio_changed = true;
            }
            let fade = state.audio.crossfade;
            let fade_words = |seconds: f32| {
                if seconds <= 0.0 {
                    t("tools.audio.crossfade.off", "Off").to_owned()
                } else {
                    crate::i18n::seconds(f64::from(seconds))
                }
            };
            let y = y + 30.0;
            let select = Rect::from_min_size(pos2(options.max.x - 70.0, y - 12.0), vec2(70.0, 24.0));
            paint_spaced(
                ui,
                pos2(options.min.x, y),
                Align2::LEFT_CENTER,
                t("tools.audio.crossfade", "CROSSFADE"),
                fixed_semibold(11.5),
                TEXT_FAINT,
                0.6,
            );
            let picker = small_select(ui, select, egui::Id::unique("audio crossfade"), &fade_words(fade))
                .hint(t("tools.audio.crossfade.hint", "How long one track fades into the next"));
            egui::Popup::menu(&picker).show(|ui| {
                let mut choices = vec![0.0, 1.0, 2.0, 3.0, 5.0, 8.0, 10.0];
                if !choices.contains(&fade) {
                    choices.push(fade);
                    choices.sort_by(f32::total_cmp);
                }
                for seconds in choices {
                    if ui.add(egui::Button::selectable(fade == seconds, fade_words(seconds))).clicked() {
                        state.audio.crossfade = seconds;
                        state.audio_changed = true;
                    }
                }
            });
        });
    if playing.track.is_some() {
        ready_now = playing.track;
    }
    ui.data_mut(|data| match ready_now {
        Some(id) => {
            data.insert_temp(ready_id, id);
        }
        None => data.remove::<sp_model::Uuid>(ready_id),
    });

    // The tracks: how many, Add tracks, and a row each to play it, drag it to another place or
    // open its menu.
    let count = shown_tracks.len();
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let says = tn("tools.audio.tracks", count as u64, "{n} track", "{n} tracks", &[]);
    paint_spaced(ui, row.left_center(), Align2::LEFT_CENTER, &says.to_uppercase(), fixed_semibold(11.5), TEXT_DIM, 0.6);
    let small = FontId::proportional(11.5);
    let add_words = t("tools.audio.add_tracks", "+ Add tracks…");
    let add_wide = flat_button_width(ui, &[add_words], &small, 9.0);
    let add = Rect::from_min_size(pos2(row.max.x - add_wide, row.min.y), vec2(add_wide, 24.0));
    if flat_button(ui, add, egui::Id::unique("audio add tracks"), add_words, small, Flat::Plain, true)
        .hint(t("tools.audio.add_tracks.hint", "Add music files from this computer to this playlist"))
        .clicked()
    {
        request = Some(AudioRequest::Add);
    }
    if count == 0 {
        empty_note(ui, t("tools.audio.no_tracks", "No tracks yet. Add music files from this computer."));
    }
    let renaming_id = egui::Id::unique("audio track renaming");
    let mut renaming = ui.data(|data| data.get_temp::<(sp_model::Uuid, String)>(renaming_id));
    let mut renamed: Option<(sp_model::Uuid, String)> = None;
    let mut asked: Option<(usize, TrackAsk)> = None;
    let mut rows: Vec<Rect> = Vec::with_capacity(count);
    let mut dragging: Option<usize> = None;
    let width = ui.available_width();
    for (at, track) in state.audio.shown().tracks.iter().enumerate() {
        let (line, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
        rows.push(line);
        let id = track.id;
        let response = ui.interact(line, egui::Id::unique(("audio track", id)), Sense::click_and_drag());
        if response.dragged() || response.drag_stopped() {
            dragging = Some(at);
        }
        let on = playing.track == Some(id);
        let chosen = current == Some(id);
        let fill = if on {
            Some(CARD_RUNNING)
        } else if chosen || response.hovered() {
            Some(CARD)
        } else {
            None
        };
        if let Some(fill) = fill {
            ui.painter().rect_filled(line, crate::studio::RADIUS, fill);
        }
        let y = line.center().y;
        if on && !playing.paused {
            let mark = Rect::from_center_size(pos2(line.min.x + 10.0 + 8.0, y), vec2(10.0, 10.0));
            crate::icons::paint(ui.painter(), Icon::Play, mark, READY);
        } else {
            let number = format!("{:02}", at + 1);
            ui.painter().text(pos2(line.min.x + 10.0, y), Align2::LEFT_CENTER, number, fixed(12.0), TEXT_FAINT);
        }
        let more = Rect::from_min_size(pos2(line.max.x - 28.0 - 3.0, y - 14.0), vec2(28.0, 28.0));
        let name_left = line.min.x + 10.0 + 24.0 + 8.0;
        let name_right = more.min.x - 8.0;
        match renaming.as_mut().filter(|(renamed, _)| *renamed == id) {
            Some((_, typed)) => {
                let font = if chosen { semibold(13.0) } else { FontId::proportional(13.0) };
                let look = crate::studio::Lettering::plain(font, TEXT);
                let field = crate::studio::rename_field_at(ui, typed, &look, pos2(name_left, y), name_right);
                if !field.has_focus() && !field.lost_focus() {
                    field.request_focus();
                }
                let (enter, escape) =
                    ui.input(|input| (input.key_pressed(egui::Key::Enter), input.key_pressed(egui::Key::Escape)));
                if escape {
                    renaming = None;
                } else if enter || field.lost_focus() {
                    if !typed.trim().is_empty() {
                        renamed = Some((id, typed.trim().to_owned()));
                    }
                    renaming = None;
                }
            }
            None => {
                let font = if chosen { semibold(13.0) } else { FontId::proportional(13.0) };
                let name = fitted(ui, &track.name, font, TEXT, name_right - name_left, 1);
                ui.painter().galley(pos2(name_left, y - name.size().y / 2.0), name, TEXT);
            }
        }
        let first = at == 0;
        let last = at + 1 == count;
        let more = quiet_icon(ui, more, egui::Id::unique(("audio track more", id)), Icon::More, 16.0, 0.55, None)
            .hint(t("tools.more", "More"));
        egui::Popup::menu(&more).show(|ui| {
            if let Some(ask) = track_menu(ui, first, last) {
                asked = Some((at, ask));
            }
        });
        if response.clicked() || numbered_at(ui, &state.numbers, line, at) {
            asked = Some((at, TrackAsk::Play));
        }
        response.hint(t("tools.audio.track.hint", "Click to play this track; drag it to another place")).context_menu(
            |ui| {
                if let Some(ask) = track_menu(ui, first, last) {
                    asked = Some((at, ask));
                }
            },
        );
    }
    // A track being dragged: an ink line shows where it would go, by which half of a row the
    // pointer is over; letting go moves it there.
    if let (Some(from), Some(pointer)) = (dragging, ui.ctx().pointer_latest_pos()) {
        let gap = rows.iter().position(|row| pointer.y < row.center().y).unwrap_or(rows.len());
        let y = match rows.get(gap) {
            Some(row) => row.min.y - GAP / 2.0,
            None => rows.last().map_or(0.0, |row| row.max.y + GAP / 2.0),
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
        && let Some(track) = state.audio.playlists.iter_mut().flat_map(|p| p.tracks.iter_mut()).find(|t| t.id == id)
    {
        track.name = name;
        state.audio_changed = true;
    }
    ui.data_mut(|data| match renaming {
        Some(renaming) => {
            data.insert_temp(renaming_id, renaming);
        }
        None => data.remove::<(sp_model::Uuid, String)>(renaming_id),
    });
    if let Some((at, ask)) = asked {
        let id = state.audio.shown().tracks[at].id;
        match ask {
            TrackAsk::Play => {
                request = Some(AudioRequest::Play(id));
                ui.data_mut(|data| data.insert_temp(ready_id, id));
            }
            TrackAsk::Up | TrackAsk::Down => {
                let to = if matches!(ask, TrackAsk::Up) { at.saturating_sub(1) } else { (at + 1).min(count - 1) };
                state.audio.shown_mut().tracks.swap(at, to);
                state.audio_changed = true;
            }
            TrackAsk::Rename => {
                let name = state.audio.shown().tracks[at].name.clone();
                ui.data_mut(|data| data.insert_temp(renaming_id, (id, name)));
            }
            TrackAsk::Remove => request = Some(AudioRequest::Remove(id)),
        }
    }
    if let Some(request) = request {
        state.audio_request = Some(request);
    }
}

/// A small drop-down, as the design draws one: its words and a chevron on the card grey, lighter
/// under the pointer. Open its choices with `egui::Popup::menu` on what it returns.
fn small_select(ui: &egui::Ui, rect: Rect, id: egui::Id, words: &str) -> egui::Response {
    let reach = ((crate::studio::LEAST_CLICK - rect.height()) / 2.0).max(0.0);
    let response = ui.interact(rect.expand2(vec2(0.0, reach)), id, Sense::click());
    let fill = if response.hovered() { crate::studio::BUTTON } else { CARD };
    ui.painter().rect_filled(rect, crate::studio::RADIUS, fill);
    let text = fitted(ui, words, FontId::proportional(11.5), TEXT, rect.width() - 30.0, 1);
    ui.painter().galley(pos2(rect.min.x + 8.0, rect.center().y - text.size().y / 2.0), text, TEXT);
    let mark = Rect::from_center_size(pos2(rect.max.x - 12.0, rect.center().y), vec2(10.0, 10.0));
    crate::icons::paint(ui.painter(), Icon::ChevronDown, mark, TEXT_DIM);
    response
}

/// What the stage would show now, to draw a picture of each stage layout with: the slide on
/// screen and the next, the song's title and the group, the stage message and the timers. The
/// Stage tab and the Edit view's list of layouts draw them the same way, and share them.
#[derive(Default)]
pub struct StagePictures<'a> {
    now: Option<&'a sp_model::Slide>,
    next: Option<&'a sp_model::Slide>,
    about: crate::stage::About,
    overlay: crate::output::Overlay,
}

impl<'a> StagePictures<'a> {
    pub fn of(show: &'a sp_engine::Show, state: &HomeState) -> StagePictures<'a> {
        let now = show.live_slide().map(|(_, slide)| slide);
        let next = show.live().and(show.upcoming()).and_then(|at| {
            let song = show.presentations().get(at.presentation)?;
            song.slide(at.slide).map(|(_, slide)| slide)
        });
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
        let stage = crate::stage::still(self.now, self.next, &self.overlay, &self.about, layout);
        // No timer's time is in what says the picture changed (a countdown to a time of day
        // starts from what is left until then, which changes every second): the timers'
        // settings are, and which of them run (a timer item shows the first that runs).
        let shown = crate::stage::still_said(self.now, self.next, &self.overlay, &self.about, layout);
        let running: Vec<_> =
            self.overlay.timers.iter().filter(|timer| timer.running()).map(|timer| timer.id).collect();
        let timers = format!("{} {running:?}", crate::links::timers_said(&self.overlay.timers));
        let said = signature(&[&shown, &timers, &serde_json::to_string(layout).unwrap_or_default()]);
        let key = sp_model::Uuid::from_u128(layout.id.as_u128() ^ 0x7374_6167_6570_6963_7475_7265_0000_0000);
        own_picture(ui, thumb, rect, corner, key, &stage, &crate::stage::theme_for(layout), said);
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
    // The tab is drawn in a scroll area as tall as the column's room (`live_tabs`), whose foot
    // has the room the tab ends with (the gap after its last row, and 4 points).
    let bottom = ui.max_rect().max.y - GAP - 4.0;
    if stage_heading(
        ui,
        "stage add screen",
        t("tools.stage.add_screen", "Add a Stage Screen…"),
        t(
            "quickhelp.tools.stage.add_screen",
            "Add a stage screen and open it in the Screens window, to choose where it goes.",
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

/// Adds a stage screen and opens it in the Screens window, as that window's + under Stage does.
/// It goes nowhere until it is told where, so nothing changes on any display by surprise.
fn add_stage_screen(state: &mut HomeState) {
    let name = crate::screens::next_name(&state.screens, Kind::Stage);
    state.screens.push(crate::screens::Screen::stage(name, crate::screens::Output::Off));
    state.screens_changed = true;
    state.screen_selected = state.screens.len() - 1;
    state.ndi_draft = None;
    state.settings_open = true;
    state.screens_to_front = true;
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
            ui.painter().add(kit::plate_shape(tile, 8.0, on || hovered));
            if on {
                let edge = egui::Stroke::new(1.0, Color32::from_white_alpha(36));
                ui.painter().rect_stroke(tile, 8.0, edge, egui::StrokeKind::Inside);
            }
            let shot = Rect::from_min_size(tile.min + egui::Vec2::splat(STAGE_TILE_INSET), picture);
            pictures.paint(ui, thumb, shot, 4.0, layout);
            let name_y = shot.max.y + STAGE_TILE_INSET + STAGE_TILE_NAME_TALL / 2.0;
            let lamp = pos2(shot.min.x + 3.0, name_y);
            kit::lamp(ui, lamp, 6.0, id.with("lamp"), on.then_some(kit::OK), kit::Pace::Lamp);
            let left = lamp.x + 3.0 + STAGE_TILE_INSET;
            let ink = if on { TEXT } else { TEXT_DIM };
            let name = fitted(ui, &layout.name, FontId::proportional(12.0), ink, shot.max.x - left, 1);
            ui.painter().galley(pos2(left, name_y - name.size().y / 2.0), name, ink);
            let Some(response) = response else { continue };
            let picked = numbered_at(ui, &state.numbers, tile, row_number * 2 + column);
            let hint = tf("tools.stage.switch_to", "Switch the stage to {name}", &[("name", &layout.name)]);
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
/// click on it again leaves them there. Only Off Screen, the button of the card on screen, takes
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
    let button_font = FontId::proportional(12.5);
    let (show_words, off_screen) = (t("tools.show", "Show"), t("tools.voxlive.off_screen", "Off Screen"));
    let button_wide = flat_button_width(ui, &[show_words, off_screen], &button_font, 13.0);
    let show_hint = || t("tools.voxlive.show.hint", "Put these captions on the screens, in place of what is there");
    for (index, (group, _)) in item.slides().enumerate() {
        let on = live == Some(index);
        card(ui, if on { CARD_SHOWN } else { CARD }, |ui, _| {
            let width = ui.available_width();
            let text_wide = width - button_wide - CARD_GAP;
            let name = fitted(ui, &group.name, name_font(), TEXT, text_wide, 2);
            // Under the name, the screen's language and what it shows, as VoxLive says them
            // (the screen found by its own id, which the slide's is made from).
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
            let block = name.size().y + sub.as_ref().map_or(0.0, |sub| sub.size().y);
            let (row, _) = ui.allocate_exact_size(vec2(width, block.max(30.0)), Sense::hover());
            // The whole card puts the captions on; on screen already, they stay (it is no switch).
            let back = card_back(ui, row, egui::Id::unique(("voxlive card", index))).hint(show_hint());
            let y = row.center().y;
            let top = y - block / 2.0;
            let name_tall = name.size().y;
            ui.painter().galley(pos2(row.min.x, top), name, TEXT);
            if let Some(sub) = sub {
                ui.painter().galley(pos2(row.min.x, top + name_tall), sub, TEXT_FAINT);
            }
            let button = Rect::from_min_size(pos2(row.max.x - button_wide, y - 15.0), vec2(button_wide, 30.0));
            let id = egui::Id::unique(("voxlive show", index));
            let picked = numbered(ui, state, row, index);
            // Only the pointer's click puts the captions on or takes them off, never Return or
            // Space on the card or its key while it has the keyboard (Tab gives it that): a key
            // pressed for the show must not start the captions. Its number (modifier-7, then the
            // number) still does.
            if on {
                let hint = t("tools.voxlive.off_screen.hint", "Take these captions off the screens");
                let key = flat_button(ui, button, id, off_screen, button_font.clone(), Flat::On, true);
                if clicked_by_pointer(&key.hint(hint)) {
                    state.voxlive_off = true;
                }
            } else {
                let show = flat_button(ui, button, id, show_words, button_font.clone(), Flat::Plain, true);
                if clicked_by_pointer(&show.hint(show_hint())) {
                    state.voxlive_go = Some((index, crate::voxlive::PutOnBy::Click));
                }
            }
            // The card on screen already asks for nothing: putting the same captions on again
            // would only go to their slide again.
            if !on {
                if clicked_by_pointer(&back) {
                    state.voxlive_go = Some((index, crate::voxlive::PutOnBy::Click));
                } else if picked {
                    state.voxlive_go = Some((index, crate::voxlive::PutOnBy::Number));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::{Event, Modifiers, RawInput, pos2, vec2};
    use sp_model::{ShowAction, parse_song_text};

    use super::*;
    use crate::home::AudioRequest;

    fn show() -> sp_engine::Show {
        sp_engine::Show::new(vec![Arc::new(parse_song_text("One", "Words\n"))])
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
        verify(&mut state, 0.1, TEXT_DIM);
        state.timers[0].start(Instant::now());
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        verify(&mut state, 1.0, kit::OK);
        state.timers[0].reset(0);
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        verify(&mut state, 2.0, TEXT_DIM);
    }

    #[test]
    fn duplicating_a_timer_places_a_stopped_copy_after_it() {
        let (ctx, show, mut state) = (egui::Context::default(), show(), HomeState::default());
        let mut sermon = Timer::new("Sermon".to_owned());
        sermon.allow_overrun = true;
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
        assert!(copy.allow_overrun);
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
        let ctx = egui::Context::default();
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique("macro steps open"), id));
        (ctx, state, id)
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

    /// Where along what was drawn under `id` a share `along` of its width is, at its middle.
    fn along(ctx: &egui::Context, id: egui::Id, along: f32) -> egui::Pos2 {
        let rect = ctx.read_response(id).expect("drawn").rect;
        pos2(rect.min.x + rect.width() * along, rect.center().y)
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
        let typing = ctx.data(|data| data.get_temp::<String>(egui::Id::unique("audio playlist renaming")));
        assert_eq!(typing.as_deref(), Some("New Audio Playlist"), "its name is ready to type");
        assert!(state.audio_changed);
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
        // The card's name, at its left.
        click(&ctx, &show, &mut state, egui::Id::unique(("macro card", id)), vec2(-100.0, 0.0));
        assert!(state.actions_to_run.is_empty(), "the name alone does nothing");
        click(&ctx, &show, &mut state, egui::Id::unique(("macro run", id)), vec2(0.0, 0.0));
        assert_eq!(state.actions_to_run.len(), 1);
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
        frame(&ctx, &show, &mut state, vec![], 0.0);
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
        frame(&ctx, &show, &mut state, vec![], 0.0);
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
        frame(&ctx, &show, &mut state, vec![], 0.0);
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
        let texts = frame(&ctx, &show, &mut state, vec![], 0.0);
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
        let texts = frame(&ctx, &show, &mut state, vec![], 0.0);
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
        frame(&ctx, &show, &mut state, vec![], 0.0);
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
        let texts = frame(&ctx, &show, &mut state, vec![], 0.0);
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
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        let layout = state.stage_layouts[1].id;
        let name = state.stage_layouts[1].name.clone();
        let name_at = place_of(&texts, &name);
        let id = egui::Id::unique(("stage layout tile", layout));
        let response = || ctx.read_response(id).expect("the tile");
        let rest = response().rect;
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
        let chosen = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert_eq!(state.screens[0].stage_layout, Some(layout));
        assert_eq!(response().rect, rest);
        assert_eq!(place_of(&chosen, &name), name_at);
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
            assert!(state.screens_changed && state.settings_open && state.screens_to_front);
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
                let ctx = egui::Context::default();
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
        use crate::studio::tests::{drawn, key, letters, same_letters, styled};
        let ctx = styled();
        let show = show();
        let mut state = HomeState::default();
        state.messages.push(Message::new("Notice for parents".to_owned()));
        state.props.push(crate::props::Prop::new("Logo".to_owned()));
        state.macros.push(crate::macros::Macro::new("Start the service".to_owned()));
        let track = tracks(&mut state, &["Prelude"])[0];
        let ids = [state.messages[0].id, state.props[0].id, state.macros[0].id, track];
        let places = [("message card", 1), ("prop card", 2), ("macro card", 3), ("audio track", 5)];
        let names = ["Notice for parents", "Logo", "Start the service", "Prelude"];
        for (((place, tab), id), words) in places.into_iter().zip(ids).zip(names) {
            state.live_tab = tab;
            let drawn_tab = |state: &mut HomeState, events: Vec<Event>| {
                drawn(&ctx, events, |ui| live_tabs(ui, &show, state, &mut |_| None))
            };
            let card_id = egui::Id::unique((place, id));
            let card_id = if matches!(tab, 1 | 2) { card_id.with("card") } else { card_id };
            let card = || ctx.read_response(card_id).expect("drawn").rect;
            let before = letters(drawn_tab(&mut state, vec![]), words);
            let was = card();
            let renaming = (id, words.to_owned());
            match tab {
                1 => {
                    state.message_selected = Some(id);
                    state.message_name_focus = true;
                }
                2 => {
                    state.prop_open = Some(id);
                    state.prop_name_focus = true;
                }
                3 => state.macro_rename = Some(renaming),
                _ => ctx.data_mut(|data| {
                    data.insert_temp(egui::Id::unique("audio track renaming"), renaming);
                }),
            }
            state.rename_started = true;
            drawn_tab(&mut state, vec![]).drop_without_applying_deltas();
            same_letters(&before, &letters(drawn_tab(&mut state, vec![]), words), place);
            assert_eq!(card(), was, "{place}: as tall, in the same place");
            if matches!(tab, 1 | 2) {
                let field = if tab == 1 { "message name" } else { "prop name" };
                let name = egui::Id::unique((field, id));
                assert!(ctx.memory(|memory| memory.has_focus(name)));
                drawn_tab(&mut state, vec![Event::Text("Another name".to_owned())]).drop_without_applying_deltas();
                drawn_tab(&mut state, vec![key(egui::Key::Escape)]).drop_without_applying_deltas();
                assert!(!ctx.memory(|memory| memory.has_focus(name)), "{place}: Escape ends it");
                let saved = if tab == 1 { &state.messages[0].name } else { &state.props[0].name };
                assert_eq!(saved, words, "Escape drops the draft");
            } else {
                drawn_tab(&mut state, vec![key(egui::Key::Escape)]).drop_without_applying_deltas();
                assert!(state.prop_rename.is_none() && state.macro_rename.is_none(), "{place}: Escape ends it");
            }
        }
    }

    #[test]
    fn an_audio_playlist_renamed_keeps_its_menu_round_it_and_its_name_where_it_was() {
        use crate::studio::tests::{drawn, key, letters, same_letters, styled};
        let ctx = styled();
        let show = show();
        let mut state = HomeState { live_tab: 5, ..HomeState::default() };
        state.audio.shown_mut().name = "Walk-in".to_owned();
        let drawn_tab = |state: &mut HomeState, events: Vec<Event>| {
            drawn(&ctx, events, |ui| live_tabs(ui, &show, state, &mut |_| None))
        };
        let menu = || ctx.read_response(egui::Id::unique("audio playlist picker")).expect("drawn").rect;
        let before = letters(drawn_tab(&mut state, vec![]), "Walk-in");
        let was = menu();
        let renaming = egui::Id::unique("audio playlist renaming");
        ctx.data_mut(|data| data.insert_temp(renaming, "Walk-in".to_owned()));
        drawn_tab(&mut state, vec![]).drop_without_applying_deltas();
        same_letters(&before, &letters(drawn_tab(&mut state, vec![]), "Walk-in"), "audio playlist");
        assert_eq!(menu(), was, "the menu is still drawn round the name");
        drawn_tab(&mut state, vec![Event::Text(" music".to_owned())]).drop_without_applying_deltas();
        drawn_tab(&mut state, vec![key(egui::Key::Enter)]).drop_without_applying_deltas();
        assert_eq!(state.audio.shown().name, "Walk-in music", "Return keeps what was typed");
    }

    /// The VoxLive tab: a click anywhere on a screen's card puts its captions on; a second click
    /// on the card, with them on screen, leaves them there (it is no switch); the button of the
    /// card on screen reads Off Screen, and only it takes them off. Nothing is written under the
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
        let off = place_of(&texts, "Off Screen");
        let texts = point(&ctx, &show, &mut state, off, true);
        assert!(state.voxlive_off, "Off Screen takes them off");
        assert_eq!(state.voxlive_go, None, "and asks for nothing on");
        // Nothing written under the cards: the last words drawn are the card's.
        let card_bottom =
            texts.iter().filter(|(text, _)| *text == label || text == "Off Screen" || text.ends_with("Captions"));
        let card_bottom = card_bottom.map(|(_, at)| at.max.y);
        let card_bottom = card_bottom.fold(f32::MIN, f32::max);
        let below: Vec<&String> =
            texts.iter().filter(|(_, at)| at.min.y > card_bottom + 12.0).map(|(text, _)| text).collect();
        assert!(below.is_empty(), "nothing under the cards: {below:?}");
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
        for focused in [egui::Id::unique(("voxlive show", 0usize)), egui::Id::unique(("voxlive card", 0usize))] {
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
            // A click there carries nothing (and, on the timer's card, still opens its settings:
            // see the end).
            frame(&ctx, &show, &mut state, vec![Event::PointerMoved(from)], next(&ctx));
            frame(&ctx, &show, &mut state, vec![button(from, true)], next(&ctx));
            assert!(!egui::DragAndDrop::has_any_payload(&ctx), "a press alone carries nothing");
            frame(&ctx, &show, &mut state, vec![button(from, false)], next(&ctx));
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

    /// Off Screen, the key of the VoxLive card that is on screen, is the same as its Show: Return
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
        assert!(texts.iter().any(|(text, _)| text == "Off Screen"), "the card on screen says Off Screen");
        press_enter_and_space_on(&ctx, &show, &mut state, key, |state, pressed| {
            assert!(!state.voxlive_off, "{pressed:?} on Off Screen takes nothing off");
            assert_eq!(state.voxlive_go, None, "and asks for nothing");
        });
        click(&ctx, &show, &mut state, key, egui::Vec2::ZERO);
        assert!(state.voxlive_off, "a click on Off Screen takes them off");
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
        let texts = frame(&ctx, &show, &mut state, vec![], next(&ctx));
        place_of(&texts, "Type a message for the screens");
        let off_rect = ctx.read_response(off).expect("Take off is drawn").rect;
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

        let saved = Message::new("Phones".to_owned());
        let saved_id = saved.id;
        state.messages.push(saved);
        state.numbers = Some(crate::keys::Numbers {
            of: crate::keys::NumbersOf::Tab,
            since: ctx.input(|input| input.time),
            picked: Some(0),
        });
        frame(&ctx, &show, &mut state, vec![], next(&ctx));
        assert_eq!(state.message_live.as_ref().map(|(live, _)| live.id), Some(saved_id), "the first saved card is 1");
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
    fn saved_message_settings_keep_words_and_switch_leaves_by_itself() {
        use crate::studio::tests::key;
        let (ctx, show) = (egui::Context::default(), show());
        let message = Message::new("Phones".to_owned());
        let id = message.id;
        let mut state =
            HomeState { live_tab: 1, message_selected: Some(id), messages: vec![message], ..HomeState::default() };
        for _ in 0..4 {
            frame(&ctx, &show, &mut state, vec![], next(&ctx));
        }
        let words = egui::Id::unique(("message words", id));
        click(&ctx, &show, &mut state, words, egui::Vec2::ZERO);
        frame(&ctx, &show, &mut state, vec![Event::Paste("First line\nSecond line".to_owned())], next(&ctx));
        assert!(state.messages[0].text.is_empty(), "the draft waits in the field");
        frame(&ctx, &show, &mut state, vec![key(egui::Key::Enter)], next(&ctx));
        assert_eq!(state.messages[0].text, "First line\nSecond line");
        let leaves = egui::Id::unique(("message leaves", id));
        click(&ctx, &show, &mut state, leaves.with("on"), egui::Vec2::ZERO);
        assert_eq!(state.messages[0].dismiss_after, Some(15));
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
