//! Add a Screen for the Stream: the dark window (as Choose a Backdrop's) that the card of that
//! name in Settings › Screens opens.
//!
//! With NDI here, the screen is added as the window opens, by the same step as
//! `sp screen add stream` (`commands::screens`), and the window says what to do in the streaming
//! program (OBS, or another), how the screen stands, and has the test line. Without NDI it has
//! the key to Install NDI's own window, and goes on by itself once NDI is here; CANCEL adds
//! nothing. Pressed again, it opens for the screen there is, with ADD ANOTHER.
//!
//! Every part has its own place, so the window is one size whatever it says, and nothing scrolls.
//! It draws again only for a change, and once when it has waited two minutes for a receiver.

use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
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

/// The room inside the window's frame, and each part's place in it from the top.
const INSIDE: egui::Vec2 = vec2(620.0, 502.0);
const TITLE_ROW: f32 = 30.0;
const PICTURE: egui::Vec2 = vec2(248.0, 140.0);
const TOP: f32 = 42.0;
const RULE: f32 = 194.0;
const STEPS: f32 = 252.0;
const STATUS: f32 = 372.0;
const TEST: f32 = 420.0;
const FOOT: f32 = 468.0;
/// The keys: this tall, and those of the foot at least this wide.
const KEY: f32 = 32.0;
const FOOT_KEY: f32 = 96.0;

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
        NdiStatus::On(_, Some(_)) => (t("screens.stream.received", "Something is receiving it.").to_owned(), READY),
        // NDI can't count its receivers here.
        NdiStatus::On(name, None) => (NdiStatus::sending_in_words(name, None), TEXT_DIM),
    }
}

/// Words wrapped in `place`, never drawn outside it: more than it holds are cut short with "…".
fn words_in(ui: &egui::Ui, place: Rect, words: &str, font: FontId, ink: Color32) {
    let galley = ui.fonts_mut(|fonts| {
        let row = fonts.row_height(&font).max(1.0);
        let mut job = egui::text::LayoutJob::simple(words.to_owned(), font, ink, place.width());
        job.wrap.max_rows = ((place.height() / row).floor() as usize).max(1);
        fonts.layout_job(job)
    });
    ui.painter().galley(place.min, galley, ink);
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
    kit::sheet(ui.ctx(), window_id(), vec2(0.0, -20.0), |ui| {
        let (whole, _) = ui.allocate_exact_size(INSIDE, Sense::hover());
        let part = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(whole.min + vec2(x, y), vec2(w, h));
        let id = ui.scope_id().with("stream sheet");
        let (body, small) = (FontId::proportional(13.0), FontId::proportional(12.0));
        // The title and the close key.
        let title = part(0.0, 0.0, INSIDE.x, TITLE_ROW).left_center();
        // (Added, it is there: the title no longer says that it will be.)
        let says = if screen.is_some() {
            t("screens.stream.title.there", "The Screen for the Stream")
        } else {
            t("screens.stream.title", "Add a Screen for the Stream")
        };
        kit::sheet_title(ui, title, says);
        let x = kit::sheet_close(ui, part(INSIDE.x - 24.0, 0.0, 30.0, 30.0), id.with("close"));
        x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("import.close", "Close")));
        leave |= x.hint(t("quickhelp.sheet.close", "Close this window.")).clicked();
        // What it is, in a picture; beside it the one thing to look out for in a service, marked,
        // and that nothing else changes.
        sample(ui, part(0.0, TOP, PICTURE.x, PICTURE.y));
        let beside = PICTURE.x + 20.0;
        let room = INSIDE.x - beside;
        ui.painter().rect_filled(part(beside, TOP + 1.0, 3.0, 52.0), 1.5, CARE);
        let covers = t("screens.stream.covers", "A PDF page or a full picture on a slide covers the camera.");
        words_in(ui, part(beside + 14.0, TOP, room - 14.0, 58.0), covers, semibold(14.0), TEXT);
        let lead = t("screens.stream.lead", "Your other screens stay as they are.");
        words_in(ui, part(beside, TOP + 64.0, room, 34.0), lead, small.clone(), TEXT_DIM);
        if cfg!(windows) {
            let network = t(
                "screens.stream.windows_network",
                "Windows may ask about the network. Choose Allow for private networks.",
            );
            words_in(ui, part(beside, TOP + 100.0, room, 40.0), network, small.clone(), TEXT_DIM);
        }
        let rule = whole.min.y + RULE;
        ui.painter().hline(whole.x_range(), rule + 0.5, Stroke::new(1.0, LINE));
        let look = kit::CapsKey::sheet();
        if here {
            steps(ui, whole, id, screen.as_ref(), &sending, &mut adding.other_program);
            // How it stands.
            let (words, ink) = standing(audience_on, screen_on, &sending, waited);
            let dot = whole.min + vec2(4.0, STATUS + 9.0);
            ui.painter().circle_filled(dot, 4.0, ink);
            words_in(ui, part(16.0, STATUS, INSIDE.x - 16.0, 42.0), &words, body, ink);
            // The test line's key.
            let covered = state.identify || state.test_pattern.is_some();
            let why = if !(audience_on && screen_on && matches!(sending, NdiStatus::On(..))) {
                Some(t("quickhelp.stream.line.not_sending", "The stream gets no words now: the line above says why."))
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
            let key = kit::word_key(ui, part(0.0, TEST, wide, KEY), id.with("line"), words, lit, greyed.is_none());
            let what = if lit {
                t("quickhelp.stream.line.take", "Take the test line off the stream. The stream shows the show again.")
            } else {
                t(
                    "quickhelp.stream.line.show",
                    "Put a line of words on this one screen for 30 seconds, to see where they stand over the camera.",
                )
            };
            if key.hint_or_greyed(what, greyed).clicked() && greyed.is_none() {
                line = Some(!lit);
            }
            let watched = t("screens.stream.watched", "Anyone watching the stream now sees this.");
            let note = part(wide + 14.0, TEST, INSIDE.x - wide - 14.0, KEY + 2.0);
            words_in(ui, note, watched, small, TEXT_DIM);
        } else {
            let needs = t(
                "screens.stream.needs_ndi",
                "The words travel over your network with NDI, which is free from its maker. It isn\u{2019}t on this computer yet.",
            );
            words_in(ui, part(0.0, RULE + 14.0, INSIDE.x, 62.0), needs, body, TEXT);
            let words = crate::ndi_download::install_key();
            let wide = kit::caps_key_width(ui, words, look).max(FOOT_KEY);
            install = kit::caps_key(ui, part(0.0, RULE + 88.0, wide, KEY), id.with("install"), words, look)
                .hint(t(
                    "quickhelp.stream.install",
                    "Open the window that installs NDI. The screen is added once NDI is here.",
                ))
                .clicked();
        }
        // The foot.
        if here && adding.again {
            let words = t("screens.stream.another", "Add Another");
            let wide = kit::caps_key_width(ui, words, look).max(FOOT_KEY);
            another = kit::caps_key(ui, part(0.0, FOOT, wide, KEY), id.with("another"), words, look)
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
        leave |= kit::caps_key(ui, part(INSIDE.x - wide, FOOT, wide, KEY), id.with("done"), words, look)
            .hint(what)
            .clicked();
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

/// Closes the window, and takes its test line away.
fn close(state: &mut HomeState) {
    state.stream_adding = None;
    state.test_line = None;
}

/// "In your streaming program", the choice OBS | Another Program, and that one's steps, with
/// the name the screen is really sent under.
fn steps(
    ui: &egui::Ui,
    whole: Rect,
    id: egui::Id,
    screen: Option<&Screen>,
    sending: &NdiStatus,
    other_program: &mut bool,
) {
    let strip = Rect::from_min_size(whole.min + vec2(INSIDE.x - 300.0, RULE + 14.0), vec2(300.0, kit::STRIP));
    let caption = t("screens.stream.now", "In your streaming program").to_uppercase();
    let room = strip.min.x - whole.min.x - 12.0;
    let caption = spaced_within(ui, &caption, fixed_semibold(11.0), TEXT_FAINT, 0.6, room);
    let at = Align2::LEFT_CENTER.anchor_size(pos2(whole.min.x, strip.center().y), caption.size());
    ui.painter().galley(at.min, caption, TEXT_FAINT);
    let programs = ["OBS", t("screens.stream.other_program", "Another Program")];
    let chosen = usize::from(*other_program);
    let what = t("quickhelp.stream.program", "Show the steps for OBS, or for any other program or switcher.");
    for (place, part) in kit::strip(ui, strip, id.with("program"), &programs, chosen).into_iter().enumerate() {
        if part.hint(what).clicked() {
            *other_program = place == 1;
        }
    }
    let name = match (sending, screen.map(|screen| &screen.output)) {
        (NdiStatus::On(name, _), _) | (_, Some(Output::Ndi(name))) => name.as_str(),
        // (Not yet added: its name follows in a moment.)
        _ => "SoftPresenter",
    };
    let named = [("name", name)];
    let words = if *other_program {
        [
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
        ]
        .join("\n")
    } else {
        [
            t("screens.stream.obs_1", "1. Add the NDI plug-in to OBS, once.").to_owned(),
            t("screens.stream.obs_2", "2. Under Sources press +, then NDI Source.").to_owned(),
            tf("screens.stream.obs_3", "3. Choose the name with {name} in it.", &named),
            t("screens.stream.obs_4", "4. Drag it above your camera.").to_owned(),
        ]
        .join("\n")
    };
    let place = Rect::from_min_size(whole.min + vec2(0.0, STEPS), vec2(INSIDE.x, STATUS - STEPS - 6.0));
    words_in(ui, place, &words, FontId::proportional(13.0), TEXT);
}

#[cfg(test)]
mod tests {
    use super::*;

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
            assert!(!state.stream_request && has(&drawn, "Something is receiving it."), "{drawn:?}");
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

    /// Every state of the window laid out in each language, in the faces the app carries (they come
    /// first on every computer): no words are cut short with "…", or wider than the window.
    #[test]
    fn no_words_are_cut_short_in_any_language() {
        fn check(shape: &egui::Shape, said: &str) {
            match shape {
                egui::Shape::Text(text) => {
                    assert!(!text.galley.elided, "{said}: {:?} is cut short", text.galley.text());
                    let wide = text.visual_bounding_rect().width();
                    assert!(wide <= INSIDE.x + 1.0, "{said}: {:?} is {wide} wide", text.galley.text());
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
            says(true, true, &on(Some(1)), 500, "Something is receiving it.");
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
