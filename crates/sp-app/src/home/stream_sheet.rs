//! Add a Screen for the Stream: the dark window (as Choose a Backdrop's) that the card of that
//! name in Settings › Screens opens.
//!
//! With NDI here, the screen is added as the window opens, by the same step as
//! `sp screen add stream` (`commands::screens`), and the window says what to do in the streaming
//! program (OBS, or another), how the screen stands, and has the test line. Without NDI it has
//! the key to Install NDI's own window, and goes on by itself once NDI is here; CANCEL adds
//! nothing. Pressed again, it opens for the screen there is, with ADD ANOTHER.
//!
//! The parts stand one under another, each as tall as its words in this language need, and room is
//! kept for the longer of two that take turns, so the window doesn't move as they do. Where the
//! operator's window is too low for it, it gives way by that window's height ([`fit`]): the picture
//! gets smaller, then stands away, so that how the screen stands and the test line's key stay in
//! sight. Lower still, what is between the title and the foot scrolls, fading at the end that
//! has more, and DONE stays in sight. It draws again only for a change, and once when it has waited two minutes for a
//! receiver.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, Galley, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sp_engine::Show;
use sp_model::Uuid;

use super::HomeState;
use crate::i18n::{t, tf};
use crate::kit;
use crate::output::NdiStatus;
use crate::quick_help::Hint;
use crate::screens::{Output, Screen};
use crate::studio::{CARE, LINE, READY, TEXT, TEXT_DIM, TEXT_FAINT, fixed_semibold, semibold, spaced_within};

/// How long the test line stands, unless it is taken away before.
pub const TEST_LINE: Duration = Duration::from_secs(30);
/// Nothing receiving for this long, the window asks about the network and the firewall.
const LONG_WAIT: Duration = Duration::from_secs(120);

/// The window, open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Adding {
    /// The screen it is for; none until it is added.
    pub screen: Option<Uuid>,
    /// It was there before the window opened: ADD ANOTHER is offered.
    pub again: bool,
    /// The screen has been asked for (`HomeState::stream_request`), and is on its way.
    pub asked: bool,
    /// The steps are another program's, not OBS's.
    pub other_program: bool,
    /// Since when it is being sent with nothing receiving it.
    pub waiting: Option<Instant>,
}

/// How wide the window is inside its frame, and its fixed parts: the row of the title with the
/// room under it, the picture, and the foot with the room over it.
const WIDE: f32 = 620.0;
const TITLE_ROW: f32 = 30.0;
const HEAD: f32 = 42.0;
const PICTURE: egui::Vec2 = vec2(248.0, 140.0);
const FOOT: f32 = 46.0;
/// The keys: this tall, and those of the foot at least this wide.
const KEY: f32 = 32.0;
const FOOT_KEY: f32 = 96.0;
/// The room between two parts.
const GAP: f32 = 14.0;
/// The window's own frame, and the room kept round it in the operator's window.
const AROUND: f32 = 48.0;
/// The same in an operator's window too low for all of it: less room round it.
const AROUND_LOW: f32 = 36.0;

pub(crate) fn window_id() -> egui::Id {
    egui::Id::unique("Add a Screen for the Stream")
}

/// Opens the window, for the last screen for the stream there is, if there is one.
pub fn open(state: &mut HomeState) {
    let there = state.screens.iter().rev().find(|screen| screen.is_stream()).map(|screen| screen.id);
    state.stream_adding = Some(Adding { screen: there, again: there.is_some(), ..Adding::default() });
}

/// How the screen stands, in one line and its colour: `sending` is its NDI output's own state,
/// `waited` how long nothing has received it.
fn standing(audience_on: bool, screen_on: bool, sending: &NdiStatus, waited: Duration) -> (String, Color32) {
    if !audience_on {
        let words = t("screens.stream.all_off", "All audience screens are off, so the stream gets no words.");
        return (words.to_owned(), CARE);
    }
    if !screen_on {
        let words = t("screens.stream.off", "This screen is switched off, so the stream gets no words.");
        return (words.to_owned(), CARE);
    }
    match sending {
        NdiStatus::Off => (t("screens.status.ndi_starting_now", "Starting NDI\u{2026}").to_owned(), TEXT_DIM),
        // NDI's own words for what went wrong.
        NdiStatus::Failed(why) => (why.clone(), CARE),
        NdiStatus::On(_, Some(0)) if waited >= LONG_WAIT => (
            t(
                "screens.stream.long_wait",
                "Nothing is receiving it yet. Are both computers on the same network? Is SoftPresenter allowed through the firewall?",
            )
            .to_owned(),
            CARE,
        ),
        NdiStatus::On(_, Some(0)) => {
            (t("screens.stream.ready", "The screen is added and stays. Nothing is receiving it yet.").to_owned(), TEXT)
        }
        NdiStatus::On(_, Some(_)) => (t("screens.stream.received", "A program is receiving it.").to_owned(), READY),
        // NDI can't count its receivers here.
        NdiStatus::On(name, None) => (NdiStatus::sending_in_words(name, None), TEXT_DIM),
    }
}

/// What stands beside the picture, from its top: that the screen is there (or what this adds) and
/// where the words stand; that nothing else changes; then, smaller and marked, what to look out
/// for in a service. Each with its distance from the left and the top.
struct Beside {
    words: Vec<(f32, f32, Arc<Galley>)>,
    /// The mark's top and height.
    mark: (f32, f32),
    tall: f32,
}

/// Whether the system may ask about the network as the screen is first sent: Windows does.
fn asks_about_network() -> bool {
    #[cfg(test)]
    if tests::AS_ON_WINDOWS.get() {
        return true;
    }
    cfg!(windows)
}

/// What to choose when the system asks about the network, where it does.
fn network(ui: &egui::Ui, room: f32) -> Option<Arc<Galley>> {
    let says =
        t("screens.stream.windows_network", "Windows may ask about the network. Choose Allow for private networks.");
    asks_about_network().then(|| ui.painter().layout(says.to_owned(), FontId::proportional(12.0), TEXT_DIM, room))
}

/// `with_network`: with the line about the network under the rest, where the system asks.
fn beside(ui: &egui::Ui, room: f32, added: bool, with_network: bool) -> Beside {
    let small = FontId::proportional(12.0);
    let what = if added {
        t("screens.stream.there", "Your stream has its own screen now. The words stand low, over your camera.")
    } else {
        t("screens.stream.adds", "This adds a screen for your stream. The words stand low, over your camera.")
    };
    let what = ui.painter().layout(what.to_owned(), semibold(14.0), TEXT, room);
    let lead = t("screens.stream.lead", "Your other screens stay as they are.");
    let lead = ui.painter().layout(lead.to_owned(), FontId::proportional(13.0), TEXT_DIM, room);
    let covers = t("screens.stream.covers", "A PDF page or a full picture on a slide covers the camera.");
    let covers = ui.painter().layout(covers.to_owned(), small, TEXT, room - 12.0);
    let lead_at = what.size().y + 6.0;
    let mark = (lead_at + lead.size().y + GAP, covers.size().y);
    let mut tall = mark.0 + mark.1;
    let mut words = vec![(0.0, 0.0, what), (0.0, lead_at, lead), (12.0, mark.0, covers)];
    if let Some(network) = network(ui, room).filter(|_| with_network) {
        let at = tall + 8.0;
        tall = at + network.size().y;
        words.push((0.0, at, network));
    }
    Beside { words, mark, tall }
}

/// The picture and what stands beside it, as they are laid out for one size of the picture.
struct Top {
    /// The picture's size; none where it stands away.
    picture: Option<egui::Vec2>,
    /// Where the words beside it begin, from the left.
    left: f32,
    told: Beside,
    /// Where the line under both is, from the top.
    rule: f32,
}

fn top(ui: &egui::Ui, picture: Option<egui::Vec2>, added: bool, with_network: bool) -> Top {
    let left = picture.map_or(0.0, |picture| picture.x + 20.0);
    let told = beside(ui, WIDE - left, added, with_network);
    let rule = told.tall.max(picture.map_or(0.0, |picture| picture.y)) + GAP;
    Top { picture, left, told, rule }
}

/// How the window stands in an operator's window `high`: its top, the room there is between the
/// title and the foot, whether the state line keeps its spare row, and whether the line about the
/// network has gone from the top to beside the key.
struct Fit {
    top: Top,
    room: f32,
    spare_row: bool,
    network_below: bool,
}

/// The window gives way to a low operator's window in this order, by that window's height alone,
/// so that the state line and the test line's key stay in sight: the picture gets smaller (never
/// too small for its line of words); then the room round the window and the state line's spare
/// row go; then the picture stands away and the words take its place; then the line about the
/// network, where there is one, goes beside the key. `rest` is how tall
/// everything under the line is, `spare` how much of that is the spare row. From the height
/// that holds all of it, nothing changes.
fn fit(ui: &egui::Ui, added: bool, rest: f32, spare: f32, high: f32) -> Fit {
    let usual = (high - AROUND - HEAD - FOOT).max(80.0);
    let whole = top(ui, Some(PICTURE), added, true);
    let lacks = whole.rule + rest - usual;
    if lacks <= 0.0 {
        return Fit { top: whole, room: usual, spare_row: true, network_below: false };
    }
    // The least picture still holds its line of words whole.
    let words = t("screens.stream.test_line", "The words stand here");
    let line = ui.painter().layout_no_wrap(words.to_owned(), semibold(13.0), TEXT).size().x;
    let least = ((line + 32.0 + 16.0) / PICTURE.x).clamp(0.6, 1.0);
    let smaller = ((PICTURE.y - lacks) / PICTURE.y).clamp(least, 1.0);
    let small = top(ui, Some(PICTURE * smaller), added, true);
    if small.rule + rest <= usual {
        return Fit { top: small, room: usual, spare_row: true, network_below: false };
    }
    let low = (high - AROUND_LOW - HEAD - FOOT).max(80.0);
    let small = top(ui, Some(PICTURE * least), added, true);
    if small.rule + rest - spare <= low {
        return Fit { top: small, room: low, spare_row: false, network_below: false };
    }
    let words = top(ui, None, added, true);
    let network_below = asks_about_network() && words.rule + rest - spare > low;
    let words = if network_below { top(ui, None, added, false) } else { words };
    Fit { top: words, room: low, spare_row: false, network_below }
}

/// A stand-in for the camera's picture, somebody at a pulpit in front of a lit wall, with a line
/// of words low on it, as the stream's theme has them.
fn sample(ui: &egui::Ui, place: Rect) {
    let painter = ui.painter().with_clip_rect(place.intersect(ui.clip_rect()));
    painter.rect_filled(place, 8.0, Color32::from_rgb(0x4a, 0x42, 0x3a));
    let at = |x: f32, y: f32| place.min + vec2(x * place.width(), y * place.height());
    let shade = Color32::from_rgb(0x2b, 0x27, 0x24);
    painter.circle_filled(at(0.5, 0.32), 0.12 * place.height(), Color32::from_rgb(0xb5, 0x92, 0x78));
    painter.rect_filled(Rect::from_min_max(at(0.39, 0.46), at(0.61, 1.0)), 14.0, shade);
    painter.rect_filled(Rect::from_min_max(at(0.42, 0.70), at(0.58, 1.0)), 3.0, Color32::from_rgb(0x6b, 0x4e, 0x36));
    let words = t("screens.stream.test_line", "The words stand here");
    let line = spaced_within(ui, words, semibold(13.0), Color32::WHITE, 0.0, place.width() - 32.0);
    let middle = at(0.5, 0.82);
    painter.rect_filled(
        Rect::from_center_size(middle, line.size() + vec2(14.0, 6.0)),
        0.0,
        Color32::from_black_alpha(184),
    );
    painter.galley(middle - line.size() / 2.0, line, Color32::WHITE);
    painter.rect_stroke(place, 8.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
}

/// The window, while it is open. Not drawn while Install NDI's own window is over Settings.
pub fn window(ui: &mut egui::Ui, show: &Show, state: &mut HomeState) {
    let Some(mut adding) = state.stream_adding.clone() else { return };
    if state.ndi_download.shown_in().is_some() {
        return;
    }
    let screen = adding.screen.and_then(|id| state.screens.iter().find(|screen| screen.id == id && screen.is_stream()));
    // Deleted, or made something else, by a command meanwhile.
    if adding.screen.is_some() && screen.is_none() {
        close(state);
        ui.ctx().request_repaint();
        return;
    }
    let screen: Option<Screen> = screen.cloned();
    let here = state.ndi_available;
    if here && screen.is_none() && !adding.asked {
        adding.asked = true;
        state.stream_request = true;
    }
    let sending = state
        .stream_status
        .iter()
        .find(|(id, _)| Some(*id) == adding.screen)
        .map_or(NdiStatus::Off, |(_, status)| status.clone());
    let now = Instant::now();
    let audience_on = show.output_enabled();
    let screen_on = screen.as_ref().is_none_or(|screen| !screen.is_off());
    let unwatched = audience_on && screen_on && matches!(sending, NdiStatus::On(_, Some(0)));
    adding.waiting = unwatched.then(|| adding.waiting.unwrap_or(now));
    let waited = adding.waiting.map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
    if unwatched && waited < LONG_WAIT {
        ui.ctx().request_repaint_after(LONG_WAIT - waited);
    }
    let lit = state.test_line.is_some_and(|(id, _)| Some(id) == adding.screen);
    let mut leave = ui.input(|input| input.key_pressed(egui::Key::Escape));
    let mut install = false;
    let mut another = false;
    let mut line = None;
    // A little over the middle where there is room for it.
    let high = ui.ctx().content_rect().height();
    let up = (high - 660.0).clamp(0.0, 20.0);
    kit::sheet(ui.ctx(), window_id(), vec2(0.0, -up), |ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let id = ui.scope_id().with("stream sheet");
        let (body, small) = (FontId::proportional(13.0), FontId::proportional(12.0));
        let look = kit::CapsKey::sheet();
        // The title and the close key.
        let (head, _) = ui.allocate_exact_size(vec2(WIDE, HEAD), Sense::hover());
        let title = pos2(head.min.x, head.min.y + TITLE_ROW / 2.0);
        // (Added, it is there: the title no longer says that it will be.)
        let says = if screen.is_some() {
            t("screens.stream.title.there", "The Screen for the Stream")
        } else {
            t("screens.stream.title", "Add a Screen for the Stream")
        };
        kit::sheet_title(ui, title, says);
        let x = Rect::from_min_size(head.min + vec2(WIDE - 24.0, 0.0), vec2(30.0, 30.0));
        let x = kit::sheet_close(ui, x, id.with("close"));
        x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("import.close", "Close")));
        leave |= x.hint(t("quickhelp.sheet.close", "Close this window.")).clicked();
        // What is between the title and the foot: measured first, then drawn.
        if here {
            let steps = steps(ui, screen.as_ref(), &sending);
            let (words, ink) = standing(audience_on, screen_on, &sending, waited);
            let row = ui.fonts_mut(|fonts| fonts.row_height(&body));
            let stands = ui.painter().layout(words, body, ink, WIDE - 16.0);
            let steps_tall = steps[0].size().y.max(steps[1].size().y);
            // (Two rows at the least: the question about the network has that many.)
            let spare = (2.0 * row - stands.size().y).max(0.0);
            let rest = GAP + kit::STRIP + 10.0 + steps_tall + GAP + stands.size().y + spare + 10.0 + KEY + 4.0;
            let Fit { top, room, spare_row, network_below } = fit(ui, screen.is_some(), rest, spare, high);
            let under = top.rule + GAP;
            let steps_at = under + kit::STRIP + 10.0;
            let status = steps_at + steps_tall + GAP;
            let test = status + stands.size().y + if spare_row { spare } else { 0.0 } + 10.0;
            between(ui, test + KEY + 4.0, room, |ui, whole| {
                about(ui, whole, &top);
                let part = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(whole.min + vec2(x, y), vec2(w, h));
                program(ui, part(0.0, under, WIDE, kit::STRIP), id, &mut adding.other_program);
                let shown = &steps[usize::from(adding.other_program)];
                ui.painter().galley(whole.min + vec2(0.0, steps_at), shown.clone(), TEXT);
                // How it stands.
                ui.painter().circle_filled(whole.min + vec2(4.0, status + row / 2.0), 4.0, ink);
                ui.painter().galley(whole.min + vec2(16.0, status), stands, ink);
                // The test line's key.
                let covered = state.identify
                    || state.test_picture().is_some_and(|test| adding.screen.is_some_and(|id| test.covers(id)));
                let why = if !(audience_on && screen_on && matches!(sending, NdiStatus::On(..))) {
                    Some(t(
                        "quickhelp.stream.line.not_sending",
                        "The stream gets no words now: the line above says why.",
                    ))
                } else if covered {
                    Some(t(
                        "quickhelp.stream.line.covered",
                        "Not while the screens show their names or a test pattern: switch that off first.",
                    ))
                } else {
                    None
                };
                // (One that is up can always be taken away.)
                let greyed = why.filter(|_| !lit);
                let (put, take) =
                    (t("screens.stream.show_line", "Show a Test Line"), t("screens.stream.take_line", "Take It Away"));
                let wide = kit::word_key_width(ui, &[put, take]);
                let words = if lit { take } else { put };
                let place = part(0.0, test, wide, KEY);
                let key = kit::word_key(ui, place, id.with("line"), words, lit, greyed.is_none());
                let what = if lit {
                    t(
                        "quickhelp.stream.line.take",
                        "Take the test line off the stream. The stream shows the show again.",
                    )
                } else {
                    t(
                        "quickhelp.stream.line.show",
                        "Put a line of words on this one screen for 30 seconds, to see where they stand over the camera.",
                    )
                };
                if key.hint_or_greyed(what, greyed).clicked() && greyed.is_none() {
                    line = Some(!lit);
                }
                // Who sees it, beside the key's middle; nobody is said to while nothing receives it, or
                // while a test pattern or the screens' names cover it.
                let shows = audience_on && screen_on && !covered;
                if shows && matches!(sending, NdiStatus::On(_, receivers) if receivers != Some(0)) {
                    let seen = if lit {
                        t("screens.stream.watched_now", "Anyone watching the stream sees it now.")
                    } else {
                        t("screens.stream.watched_then", "Anyone watching the stream will see it.")
                    };
                    beside_key(ui, place, ui.painter().layout(seen.to_owned(), small, TEXT_DIM, WIDE - wide - GAP));
                } else if network_below
                    && !matches!(sending, NdiStatus::On(_, Some(1..)))
                    && let Some(network) = network(ui, WIDE - wide - GAP)
                {
                    // (Once a program receives it, the network has been allowed.)
                    beside_key(ui, place, network);
                }
            });
        } else {
            let needs = t(
                "screens.stream.needs_ndi",
                "The words travel over your network with NDI, which is free from its maker. It isn\u{2019}t on this computer yet.",
            );
            let needs = ui.painter().layout(needs.to_owned(), body, TEXT, WIDE);
            let rest = GAP + needs.size().y + GAP + KEY + 4.0;
            let Fit { top, room, network_below, .. } = fit(ui, screen.is_some(), rest, 0.0, high);
            let under = top.rule + GAP;
            let key = under + needs.size().y + GAP;
            between(ui, key + KEY + 4.0, room, |ui, whole| {
                about(ui, whole, &top);
                ui.painter().galley(whole.min + vec2(0.0, under), needs, TEXT);
                let words = crate::ndi_download::install_key();
                let wide = kit::caps_key_width(ui, words, look).max(FOOT_KEY);
                let place = Rect::from_min_size(whole.min + vec2(0.0, key), vec2(wide, KEY));
                install = kit::caps_key(ui, place, id.with("install"), words, look)
                    .hint(install_hint(screen.is_some()))
                    .clicked();
                if network_below && let Some(network) = network(ui, WIDE - wide - GAP) {
                    beside_key(ui, place, network);
                }
            });
        }
        // The foot.
        let (foot, _) = ui.allocate_exact_size(vec2(WIDE, FOOT), Sense::hover());
        let keys = foot.max.y - KEY - 2.0;
        if here && adding.again {
            let words = t("screens.stream.another", "Add Another");
            let wide = kit::caps_key_width(ui, words, look).max(FOOT_KEY);
            let place = Rect::from_min_size(pos2(foot.min.x, keys), vec2(wide, KEY));
            another = kit::caps_key(ui, place, id.with("another"), words, look)
                .hint(t("quickhelp.stream.another", "Add one more screen for a stream, with a name of its own."))
                .clicked();
        }
        let (words, what) = if screen.is_some() || here {
            (t("screens.stream.done", "Done"), t("quickhelp.sheet.close", "Close this window."))
        } else {
            (
                t("dialogs.new_song.cancel", "Cancel"),
                t("quickhelp.stream.cancel", "Close this window. No screen is added."),
            )
        };
        let wide = kit::caps_key_width(ui, words, look).max(FOOT_KEY);
        let place = Rect::from_min_size(pos2(foot.max.x - wide, keys), vec2(wide, KEY));
        leave |= kit::caps_key(ui, place, id.with("done"), words, look).hint(what).clicked();
    });
    if leave {
        close(state);
        ui.ctx().request_repaint();
        return;
    }
    if install {
        state.ndi_download.open(crate::ndi_download::Place::Settings);
    }
    if another {
        // The line is the other screen's: it goes, and the window is the new one's.
        state.test_line = None;
        state.stream_request = true;
        adding = Adding { asked: true, other_program: adding.other_program, ..Adding::default() };
    }
    if let (Some(on), Some(id)) = (line, adding.screen) {
        state.test_line = on.then(|| (id, Instant::now() + TEST_LINE));
    }
    if install || another || line.is_some() || state.stream_adding.as_ref() != Some(&adding) {
        state.stream_adding = Some(adding);
        ui.ctx().request_repaint();
    }
}

/// Words beside a key, at its middle.
fn beside_key(ui: &egui::Ui, key: Rect, words: Arc<Galley>) {
    let at = pos2(key.max.x + GAP, key.center().y - words.size().y / 2.0);
    ui.painter().galley(at, words, TEXT_DIM);
}

/// Closes the window, and takes its test line away.
fn close(state: &mut HomeState) {
    state.stream_adding = None;
    state.test_line = None;
}

/// What the key to Install NDI's own window does for the screen: adds it, or, when it is `there`
/// already (NDI was taken off this computer since), lets it reach the stream again.
fn install_hint(there: bool) -> &'static str {
    if there {
        t(
            "quickhelp.stream.install_again",
            "Open the window that installs NDI. The screen is there already, but can\u{2019}t reach the stream without NDI.",
        )
    } else {
        t("quickhelp.stream.install", "Open the window that installs NDI. The screen is added once NDI is here.")
    }
}

/// What is between the title and the foot, `tall` as it is laid out: whole where the operator's
/// window has the `room`, and scrolling in that room where it hasn't, with no scroll bar and the
/// fade of a page at each end that has more beyond it.
fn between(ui: &mut egui::Ui, tall: f32, room: f32, contents: impl FnOnce(&mut egui::Ui, Rect)) {
    let tall = tall.ceil();
    let (place, _) = ui.allocate_exact_size(vec2(WIDE, tall.min(room.floor())), Sense::hover());
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(place));
    let shown = egui::ScrollArea::vertical()
        .id_salt("stream sheet's parts")
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut inside, |ui| {
            let (whole, _) = ui.allocate_exact_size(vec2(WIDE, tall), Sense::hover());
            contents(ui, whole);
        });
    let view = shown.inner_rect;
    let (above, below) = kit::more_each_way(shown.state.clamped_offset().y, shown.content_size.y, view.height());
    let painter = ui.painter().with_clip_rect(view);
    if above {
        let band = Rect::from_min_max(view.min, pos2(view.max.x, view.min.y + kit::FADE));
        kit::fade_band(&painter, band, false, kit::SHEET_FILL);
    }
    if below {
        let band = Rect::from_min_max(pos2(view.min.x, view.max.y - kit::FADE), view.max);
        kit::fade_band(&painter, band, true, kit::SHEET_FILL);
    }
}

/// What it is, in a picture and in words beside it (from `left`), and the line under both.
fn about(ui: &egui::Ui, whole: Rect, top: &Top) {
    let Top { picture, left, told, rule } = top;
    if let Some(picture) = picture {
        sample(ui, Rect::from_min_size(whole.min, *picture));
    }
    let column = whole.min + vec2(*left, 0.0);
    let mark = Rect::from_min_size(column + vec2(0.0, told.mark.0), vec2(3.0, told.mark.1));
    ui.painter().rect_filled(mark, 1.5, CARE);
    for (x, y, words) in &told.words {
        ui.painter().galley(column + vec2(*x, *y), words.clone(), TEXT);
    }
    ui.painter().hline(whole.x_range(), whole.min.y + rule + 0.5, Stroke::new(1.0, LINE));
}

/// "In your streaming program", and the choice OBS | Another Program.
fn program(ui: &egui::Ui, row: Rect, id: egui::Id, other_program: &mut bool) {
    let strip = row.with_min_x(row.max.x - 300.0);
    let caption = t("screens.stream.now", "In your streaming program").to_uppercase();
    let caption = spaced_within(ui, &caption, fixed_semibold(11.0), TEXT_FAINT, 0.6, row.width() - 312.0);
    let at = Align2::LEFT_CENTER.anchor_size(row.left_center(), caption.size());
    ui.painter().galley(at.min, caption, TEXT_FAINT);
    let programs = ["OBS", t("screens.stream.other_program", "Another Program")];
    let chosen = usize::from(*other_program);
    let what = t("quickhelp.stream.program", "Show the steps for OBS, or for any other program or switcher.");
    for (place, part) in kit::strip(ui, strip, id.with("program"), &programs, chosen).into_iter().enumerate() {
        if part.hint(what).clicked() {
            *other_program = place == 1;
        }
    }
}

/// The steps in OBS and those in another program, with the name the screen is really sent under.
fn steps(ui: &egui::Ui, screen: Option<&Screen>, sending: &NdiStatus) -> [Arc<Galley>; 2] {
    let name = match (sending, screen.map(|screen| &screen.output)) {
        (NdiStatus::On(name, _), _) | (_, Some(Output::Ndi(name))) => name.as_str(),
        // (Not yet added: its name follows in a moment.)
        _ => "SoftPresenter",
    };
    let named = [("name", name)];
    let obs = [
        t("screens.stream.obs_1", "1. Add the NDI plug-in to OBS, once.").to_owned(),
        t("screens.stream.obs_2", "2. Under Sources press +, then NDI Source.").to_owned(),
        tf("screens.stream.obs_3", "3. Choose the name with {name} in it.", &named),
        t("screens.stream.obs_4", "4. Drag it above your camera.").to_owned(),
    ];
    let other = [
        tf(
            "screens.stream.other_step",
            "Add an NDI input, choose the name with {name} in it, and lay it over the camera.",
            &named,
        ),
        t(
            "screens.stream.fill_key",
            "A switcher with only HDMI or SDI needs fill and key, set in the screen\u{2019}s own settings.",
        )
        .to_owned(),
    ];
    [obs.join("\n"), other.join("\n")].map(|words| ui.painter().layout(words, FontId::proportional(13.0), TEXT, WIDE))
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// The window as it is on Windows, which may ask about the network, on any system.
        pub(super) static AS_ON_WINDOWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(text) => into.push((text.galley.text().to_owned(), text.visual_bounding_rect())),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
            _ => {}
        }
    }

    fn frame(ctx: &egui::Context, show: &Show, state: &mut HomeState, events: Vec<egui::Event>) -> Vec<(String, Rect)> {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))),
            events,
            ..Default::default()
        };
        let output = ctx.run_ui(raw, |ui| window(ui, show, state));
        let mut words = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut words));
        output.drop_without_applying_deltas();
        words
    }

    fn settled(ctx: &egui::Context, show: &Show, state: &mut HomeState) -> Vec<(String, Rect)> {
        (0..3).map(|_| frame(ctx, show, state, Vec::new())).last().expect("three frames")
    }

    fn has(drawn: &[(String, Rect)], words: &str) -> bool {
        drawn.iter().any(|(said, _)| said == words)
    }

    fn click(ctx: &egui::Context, show: &Show, state: &mut HomeState, words: &str) {
        let drawn = settled(ctx, show, state);
        let at =
            drawn.iter().find(|(said, _)| said == words).unwrap_or_else(|| panic!("{words}: {drawn:?}")).1.center();
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(ctx, show, state, vec![egui::Event::PointerMoved(at), press(true)]);
        frame(ctx, show, state, vec![press(false)]);
    }

    fn ctx() -> egui::Context {
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        ctx
    }

    /// The audience screens on, and one screen: the room's.
    fn room() -> (Show, HomeState) {
        let mut show = Show::new(Vec::new());
        show.apply(sp_engine::Command::SetOutputEnabled(true));
        let state = HomeState { screens: vec![Screen::new("Main".to_owned(), Output::Window)], ..HomeState::default() };
        (show, state)
    }

    /// What the app does with the window's request, and with the screen's NDI output after it.
    fn added(state: &mut HomeState, receivers: u32) -> Uuid {
        assert!(std::mem::take(&mut state.stream_request), "asked for once");
        let name = crate::screens::next_stream_name(&state.screens);
        let ndi = crate::screens::free_ndi_name(&state.screens, &name);
        let screen = Screen::stream(name, ndi.clone());
        let id = screen.id;
        state.screens.push(screen);
        state.stream_adding.as_mut().expect("open").screen = Some(id);
        state.stream_status.push((id, NdiStatus::On(ndi, Some(receivers))));
        id
    }

    /// With NDI here the window asks for the screen once, says the steps with its real name, and
    /// its test line is that screen's alone, for 30 seconds, gone with the window.
    #[test]
    fn the_window_adds_one_screen_says_the_steps_and_has_the_test_line() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ((show, mut state), ctx) = (room(), ctx());
            let room = state.screens[0].clone();
            open(&mut state);
            assert!(has(&settled(&ctx, &show, &mut state), "ADD A SCREEN FOR THE STREAM"));
            let id = added(&mut state, 0);
            let drawn = settled(&ctx, &show, &mut state);
            assert!(!state.stream_request, "no second one");
            for words in ["THE SCREEN FOR THE STREAM", "OBS", "Another Program", "Show a Test Line", "DONE"] {
                assert!(has(&drawn, words), "{words}: {drawn:?}");
            }
            assert!(has(&drawn, "The screen is added and stays. Nothing is receiving it yet."), "{drawn:?}");
            assert!(!has(&drawn, "ADD ANOTHER") && !has(&drawn, "CANCEL"), "{drawn:?}");
            assert!(drawn.iter().any(|(said, _)| said.contains("SoftPresenter Stream")), "{drawn:?}");
            click(&ctx, &show, &mut state, "Another Program");
            assert!(state.stream_adding.as_ref().is_some_and(|adding| adding.other_program));
            // The test line: on, and taken away; and again, gone with the window.
            let before = Instant::now();
            click(&ctx, &show, &mut state, "Show a Test Line");
            let (on, until) = state.test_line.expect("on");
            assert!(on == id && until >= before + TEST_LINE && until <= Instant::now() + TEST_LINE);
            click(&ctx, &show, &mut state, "Take It Away");
            assert_eq!(state.test_line, None);
            click(&ctx, &show, &mut state, "Show a Test Line");
            assert!(state.test_line.is_some());
            click(&ctx, &show, &mut state, "DONE");
            assert!(state.stream_adding.is_none() && state.test_line.is_none());
            assert_eq!(state.screens[0], room);
            assert_eq!(state.screens.len(), 2);
        });
    }

    /// Without NDI nothing is asked for: Cancel and Escape add nothing, the key opens the app's
    /// own Install NDI window, and once NDI is here and that window is closed it goes on.
    #[test]
    fn without_ndi_nothing_is_added_until_it_is_here() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ((show, mut state), ctx) = (room(), ctx());
            state.ndi_available = false;
            open(&mut state);
            let drawn = settled(&ctx, &show, &mut state);
            assert!(!has(&drawn, "Show a Test Line") && !has(&drawn, "DONE"), "{drawn:?}");
            click(&ctx, &show, &mut state, "CANCEL");
            assert!(state.stream_adding.is_none() && !state.stream_request);
            open(&mut state);
            settled(&ctx, &show, &mut state);
            let escape = egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&ctx, &show, &mut state, vec![escape]);
            assert!(state.stream_adding.is_none() && !state.stream_request);
            open(&mut state);
            click(&ctx, &show, &mut state, "INSTALL NDI\u{2026}");
            assert_eq!(state.ndi_download.shown_in(), Some(crate::ndi_download::Place::Settings));
            state.ndi_available = true;
            assert!(settled(&ctx, &show, &mut state).is_empty(), "under NDI's window");
            assert!(!state.stream_request);
            state.ndi_download.hide();
            settled(&ctx, &show, &mut state);
            assert!(state.stream_request);
            // Closing Settings closes it.
            state.preferences_open = true;
            assert!(state.settings_dialog_open(), "Escape and the show's keys are the window's");
            state.close_settings();
            assert!(state.stream_adding.is_none());
        });
    }

    /// Opened again it is for the last screen for the stream there is, and adds one only for Add
    /// Another; and it closes when its screen is deleted.
    #[test]
    fn opened_again_it_is_for_the_screen_there_is() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ((show, mut state), ctx) = (room(), ctx());
            open(&mut state);
            settled(&ctx, &show, &mut state);
            let first = added(&mut state, 1);
            open(&mut state);
            let drawn = settled(&ctx, &show, &mut state);
            assert_eq!(state.stream_adding.as_ref().and_then(|adding| adding.screen), Some(first));
            assert!(!state.stream_request && has(&drawn, "A program is receiving it."), "{drawn:?}");
            state.test_line = Some((first, Instant::now() + TEST_LINE));
            click(&ctx, &show, &mut state, "ADD ANOTHER");
            assert_eq!(state.test_line, None);
            let second = added(&mut state, 0);
            let names: Vec<&str> = state.screens.iter().map(|screen| screen.name.as_str()).collect();
            assert_eq!(names, ["Main", "Stream", "Stream 2"]);
            open(&mut state);
            assert_eq!(state.stream_adding.as_ref().and_then(|adding| adding.screen), Some(second), "the last");
            state.screens.pop();
            settled(&ctx, &show, &mut state);
            assert!(state.stream_adding.is_none(), "its screen is gone");
        });
    }

    /// A piece of words in a frame: where it is laid out, how big its letters are, and whether all
    /// of it is in sight.
    struct Piece {
        words: String,
        place: Rect,
        size: f32,
        seen: bool,
    }

    fn pieces(
        ctx: &egui::Context,
        show: &Show,
        state: &mut HomeState,
        window_size: egui::Vec2,
        events: Vec<egui::Event>,
    ) -> Vec<Piece> {
        fn walk(shape: &egui::Shape, clip: Rect, into: &mut Vec<Piece>) {
            match shape {
                egui::Shape::Text(text) => {
                    let place = Rect::from_min_size(text.pos, text.galley.size());
                    into.push(Piece {
                        words: text.galley.text().to_owned(),
                        place,
                        size: text.galley.job.sections.first().map_or(0.0, |section| section.format.font_id.size),
                        seen: clip.expand(1.0).contains_rect(place),
                    });
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, clip, into)),
                _ => {}
            }
        }
        let whole = Rect::from_min_size(egui::Pos2::ZERO, window_size);
        let raw = egui::RawInput { screen_rect: Some(whole), events, ..Default::default() };
        let output = ctx.run_ui(raw, |ui| window(ui, show, state));
        let mut all = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, clipped.clip_rect.intersect(whole), &mut all));
        output.drop_without_applying_deltas();
        all
    }

    fn piece<'a>(all: &'a [Piece], words: &str) -> &'a Piece {
        all.iter().find(|piece| piece.words.contains(words)).unwrap_or_else(|| {
            let said: Vec<&str> = all.iter().map(|piece| piece.words.as_str()).collect();
            panic!("{words}: {said:?}")
        })
    }

    /// The window opened again for a stream screen with this many receivers.
    fn opened_again(receivers: u32) -> (Show, HomeState, Uuid) {
        let (show, mut state) = room();
        let stream = Screen::stream("Stream".to_owned(), "SoftPresenter Stream".to_owned());
        let id = stream.id;
        state.screens.push(stream);
        state.stream_status = vec![(id, NdiStatus::On("SoftPresenter Stream".to_owned(), Some(receivers)))];
        open(&mut state);
        (show, state, id)
    }

    /// First that the stream has its screen and that nothing else changes, then, in smaller
    /// letters, what covers the camera; and no room is left empty between the steps and how the
    /// screen stands, which doesn't move as the program is chosen.
    #[test]
    fn it_says_first_what_it_is_and_has_no_empty_room_after_the_steps() {
        for language in crate::i18n::Language::ALL {
            crate::i18n::with_language(language, || {
                let ctx = crate::studio::tests::styled();
                let (show, mut state, _) = opened_again(1);
                let mut stood = Vec::new();
                let mut gaps = Vec::new();
                for other_program in [false, true] {
                    state.stream_adding.as_mut().expect("open").other_program = other_program;
                    let mut all = Vec::new();
                    for _ in 0..3 {
                        all = pieces(&ctx, &show, &mut state, vec2(1100.0, 700.0), Vec::new());
                    }
                    let there = piece(
                        &all,
                        t(
                            "screens.stream.there",
                            "Your stream has its own screen now. The words stand low, over your camera.",
                        ),
                    );
                    let lead = piece(&all, t("screens.stream.lead", "Your other screens stay as they are."));
                    let covers = piece(
                        &all,
                        t("screens.stream.covers", "A PDF page or a full picture on a slide covers the camera."),
                    );
                    assert!(there.place.max.y <= lead.place.min.y, "{language:?}");
                    assert!(lead.place.max.y <= covers.place.min.y, "{language:?}");
                    assert!(covers.size < there.size, "{language:?}");
                    let last = if other_program {
                        t(
                            "screens.stream.fill_key",
                            "A switcher with only HDMI or SDI needs fill and key, set in the screen\u{2019}s own settings.",
                        )
                    } else {
                        t("screens.stream.obs_4", "4. Drag it above your camera.")
                    };
                    let stands = piece(&all, t("screens.stream.received", "A program is receiving it.")).place.min.y;
                    stood.push(stands);
                    gaps.push(stands - piece(&all, last).place.max.y);
                }
                assert!((stood[0] - stood[1]).abs() < 0.5, "{language:?}: {stood:?}");
                let least = gaps[0].min(gaps[1]);
                assert!((0.0..=GAP + 1.0).contains(&least), "{language:?}: {gaps:?}");
            });
        }
    }

    /// Beside the test line's key: that the people watching will see it, or see it now, at the
    /// middle of the key; and nothing while nothing receives it, or a test pattern covers it.
    #[test]
    fn who_sees_the_test_line_is_said_beside_its_key_only_while_it_is_received() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            for (receivers, lit, pattern, says) in [
                (0, false, false, None),
                (0, true, false, None),
                (1, false, true, None),
                (1, true, true, None),
                (1, false, false, Some("Anyone watching the stream will see it.")),
                (1, true, false, Some("Anyone watching the stream sees it now.")),
            ] {
                let ctx = crate::studio::tests::styled();
                let (show, mut state, id) = opened_again(receivers);
                state.test_line = lit.then(|| (id, Instant::now() + TEST_LINE));
                state.test_pattern = pattern.then_some(crate::props::TestPattern::Grid);
                let mut all = Vec::new();
                for _ in 0..3 {
                    all = pieces(&ctx, &show, &mut state, vec2(1100.0, 700.0), Vec::new());
                }
                let key = piece(&all, if lit { "Take It Away" } else { "Show a Test Line" }).place;
                let Some(says) = says else {
                    assert!(!all.iter().any(|piece| piece.words.contains("watching")), "lit {lit}, {pattern}");
                    continue;
                };
                assert_eq!(all.iter().filter(|piece| piece.words.contains("watching")).count(), 1);
                let note = piece(&all, says).place;
                assert!((note.center().y - key.center().y).abs() <= 1.5, "{note:?} beside {key:?}");
                assert!(note.min.x > key.max.x);
            }
        });
    }

    /// In a low operator's window (1080p at 200%) the window gives way, so that how the screen
    /// stands and the test line's key are in sight without scrolling, in every language, whatever
    /// is receiving it, on Windows too, where a line about the network stands in it: that one is
    /// in sight as well while nothing receives the stream. From the usual height up nothing moves.
    #[test]
    fn a_low_window_keeps_the_state_line_and_the_test_key_in_sight() {
        let everywhere =
            crate::i18n::Language::ALL.into_iter().flat_map(|language| [(language, false), (language, true)]);
        for (language, windows) in everywhere {
            AS_ON_WINDOWS.set(windows);
            crate::i18n::with_language(language, || {
                let title = t("screens.stream.title.there", "The Screen for the Stream").to_uppercase();
                let done = t("screens.stream.done", "Done").to_uppercase();
                let line = t("screens.stream.show_line", "Show a Test Line");
                for receivers in [0, 1] {
                    let (show, mut state, _) = opened_again(receivers);
                    let (stands, _) = standing(true, true, &state.stream_status[0].1, Duration::ZERO);
                    let drawn = |state: &mut HomeState, size: egui::Vec2| {
                        let ctx = crate::studio::tests::styled();
                        let mut all = Vec::new();
                        for _ in 0..3 {
                            all = pieces(&ctx, &show, state, size, Vec::new());
                        }
                        all
                    };
                    let low = drawn(&mut state, vec2(920.0, 428.0));
                    for words in [title.as_str(), done.as_str(), stands.as_str(), line] {
                        let piece = piece(&low, words);
                        assert!(piece.seen, "{language:?}, {receivers} receiving: {words} at {:?}", piece.place);
                    }
                    if windows && receivers == 0 {
                        let network = piece(
                            &low,
                            t(
                                "screens.stream.windows_network",
                                "Windows may ask about the network. Choose Allow for private networks.",
                            ),
                        );
                        assert!(network.seen, "{language:?}: the network at {:?}", network.place);
                        let key = piece(&low, line).place;
                        assert!(
                            network.place.max.y <= key.min.y || network.place.min.x > key.max.x,
                            "{language:?}: over the key"
                        );
                    }
                    // The key from the title, in the smallest usual window and in a higher one.
                    let down = |all: &[Piece]| piece(all, line).place.min.y - piece(all, &title).place.min.y;
                    let (usual, high) =
                        (drawn(&mut state, vec2(1100.0, 700.0)), drawn(&mut state, vec2(1280.0, 900.0)));
                    assert!(
                        (down(&usual) - down(&high)).abs() < 0.01,
                        "{language:?}: {} {}",
                        down(&usual),
                        down(&high)
                    );
                    assert!(down(&low) < down(&usual), "{language:?}: the low window's is shorter");
                }
            });
        }
        AS_ON_WINDOWS.set(false);
    }

    /// The smallest the operator's window is made has all of it in sight, in every language. On
    /// one lower than it can give way to, the title and Done stay in sight, and the wheel brings
    /// up the test line's key.
    #[test]
    fn it_fits_the_smallest_window_and_scrolls_in_a_lower_one() {
        for language in crate::i18n::Language::ALL {
            crate::i18n::with_language(language, || {
                let title = t("screens.stream.title.there", "The Screen for the Stream").to_uppercase();
                let done = t("screens.stream.done", "Done").to_uppercase();
                let line = t("screens.stream.show_line", "Show a Test Line");
                let ctx = crate::studio::tests::styled();
                let (show, mut state, _) = opened_again(1);
                let mut all = Vec::new();
                for _ in 0..3 {
                    all = pieces(&ctx, &show, &mut state, vec2(1100.0, 700.0), Vec::new());
                }
                for piece in &all {
                    assert!(piece.seen, "{language:?}: {} at {:?}", piece.words, piece.place);
                }
                let ctx = crate::studio::tests::styled();
                let low = vec2(920.0, 300.0);
                for _ in 0..3 {
                    all = pieces(&ctx, &show, &mut state, low, Vec::new());
                }
                assert!(piece(&all, &title).seen && piece(&all, &done).seen, "{language:?}");
                assert!(!piece(&all, line).seen, "{language:?}: lower than this window holds");
                let middle = (low / 2.0).to_pos2();
                pieces(&ctx, &show, &mut state, low, vec![egui::Event::PointerMoved(middle)]);
                let wheel = egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -2000.0),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                };
                all = pieces(&ctx, &show, &mut state, low, vec![wheel]);
                // (The wheel's way is gone over a few frames.)
                for _ in 0..120 {
                    if piece(&all, line).seen {
                        break;
                    }
                    all = pieces(&ctx, &show, &mut state, low, Vec::new());
                }
                for words in [title.as_str(), done.as_str(), line] {
                    assert!(piece(&all, words).seen, "{language:?}: {words} after the wheel");
                }
            });
        }
    }

    /// The key to Install NDI's window says that the screen will be added only while there is none.
    #[test]
    fn the_install_keys_hint_adds_no_screen_that_is_there() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            assert!(install_hint(false).contains("is added"));
            assert!(install_hint(true).contains("is there already") && !install_hint(true).contains("is added"));
        });
    }

    /// Every state of the window laid out in each language, in the faces the app carries (they come
    /// first on every computer): no words are cut short with "…", or wider than the window.
    #[test]
    fn no_words_are_cut_short_in_any_language() {
        fn check(shape: &egui::Shape, said: &str) {
            match shape {
                egui::Shape::Text(text) => {
                    assert!(!text.galley.elided, "{said}: {:?} is cut short", text.galley.text());
                    let wide = text.visual_bounding_rect().width();
                    assert!(wide <= WIDE + 1.0, "{said}: {:?} is {wide} wide", text.galley.text());
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| check(shape, said)),
                _ => {}
            }
        }
        for language in crate::i18n::Language::ALL {
            crate::i18n::with_language(language, || {
                let ctx = crate::studio::tests::styled();
                let (_, mut state) = room();
                let stream = Screen::stream("Stream 2".to_owned(), "SoftPresenter Stream 2".to_owned());
                let id = stream.id;
                state.screens.push(stream);
                // Long ago enough for the question about the network; a clock that can't go back
                // that far leaves the short line.
                let long_ago = Instant::now().checked_sub(LONG_WAIT);
                for (ndi, audience, other_program, waiting, receivers, line) in [
                    (false, true, false, None, 0, false),
                    (true, true, false, None, 0, false),
                    (true, true, true, long_ago, 0, false),
                    (true, true, false, None, 1, true),
                    (true, false, true, None, 1, false),
                ] {
                    let mut show = Show::new(Vec::new());
                    show.apply(sp_engine::Command::SetOutputEnabled(audience));
                    state.ndi_available = ndi;
                    // (The name as long as NDI gives one, with the computer's before it.)
                    let name = "SANCTUARY-PC (SoftPresenter Stream 2)".to_owned();
                    state.stream_status = vec![(id, NdiStatus::On(name, Some(receivers)))];
                    state.test_line = line.then(|| (id, Instant::now() + TEST_LINE));
                    state.stream_adding =
                        Some(Adding { screen: ndi.then_some(id), again: ndi, asked: false, other_program, waiting });
                    let said =
                        format!("{language:?}, NDI {ndi}, audience {audience}, other {other_program}, line {line}");
                    for _ in 0..3 {
                        let raw = egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 700.0))),
                            ..Default::default()
                        };
                        let output = ctx.run_ui(raw, |ui| window(ui, &show, &mut state));
                        output.shapes.iter().for_each(|clipped| check(&clipped.shape, &said));
                        output.drop_without_applying_deltas();
                    }
                }
            });
        }
    }

    /// One line says how it stands; the audience screens' switch is said first, and the question
    /// about the network only after two minutes. No line is to be had while no words go out.
    #[test]
    fn it_says_how_the_screen_stands() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let on = |receivers| NdiStatus::On("SoftPresenter Stream".to_owned(), receivers);
            let says = |audience, screen, sending: &NdiStatus, waited: u64, words: &str| {
                let (said, _) = standing(audience, screen, sending, Duration::from_secs(waited));
                assert!(said.contains(words), "{said}: {words}");
            };
            says(true, true, &on(Some(0)), 119, "is added");
            says(true, true, &on(Some(0)), 120, "firewall");
            says(true, true, &on(Some(1)), 500, "A program is receiving it.");
            says(true, true, &on(None), 500, "Sending as");
            says(false, true, &on(Some(1)), 0, "All audience screens are off");
            says(true, false, &on(Some(1)), 0, "switched off");
            says(true, true, &NdiStatus::Off, 0, "Starting NDI");
            says(true, true, &NdiStatus::Failed("No room.".to_owned()), 0, "No room.");
            let ((mut show, mut state), ctx) = (room(), ctx());
            open(&mut state);
            settled(&ctx, &show, &mut state);
            added(&mut state, 1);
            show.apply(sp_engine::Command::SetOutputEnabled(false));
            click(&ctx, &show, &mut state, "Show a Test Line");
            assert_eq!(state.test_line, None);
        });
    }
}
