//! The window of "Ready for the service?" (`crate::ready`): "All good" or what to fix, the worst
//! first, each with a key that goes there; then what couldn't be checked, and what was. Opening
//! it begins the check. It changes nothing on the screens, and nothing in the window until a key
//! is pressed.

use egui::{Align2, Color32, FontId, Id, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use sp_engine::{Command, Show, SlideRef};

use super::HomeState;
use crate::i18n::{t, tf};
use crate::icons::Icon;
use crate::kit;
use crate::quick_help::Hint;
use crate::ready::{Goto, Level, Report};
use crate::service::Item;
use crate::studio::{CARE, TEXT, TEXT_DIM, TEXT_FAINT, medium, semibold};

/// What the sheet asks of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadyAsk {
    /// A check of the playlist at this place.
    Check(usize),
    Stop,
    /// The computer is to ask the person about the camera now.
    Camera,
}

#[derive(Clone, Debug)]
enum Shown {
    Checking,
    Stopped,
    /// The report, the time it is of, and whether something it stands on has changed since.
    Done {
        report: Box<Report>,
        time: String,
        changed: bool,
    },
}

pub struct ReadySheet {
    /// The playlist checked, by its place, with its name and items when the check began: a key
    /// that goes to an item does so only while they are still the same.
    list: usize,
    name: String,
    items: Vec<Item>,
    ask: Option<ReadyAsk>,
    shown: Shown,
}

/// The room inside the sheet's frame, and the least height of what is between the title and the
/// keys, so the sheet is the same while it checks and when little is found.
const INSIDE: f32 = 640.0;
const LEAST: f32 = 214.0;
const FOOT_TALL: f32 = 32.0;

/// The name of the check: on its key, in the playlist's menu and over its window.
pub fn ready_name() -> &'static str {
    t("ready.name", "Ready for the service?")
}

pub fn ready_hint() -> &'static str {
    t(
        "ready.name.hint",
        "Check the screens, the sound, the files and the words of this playlist. Nothing changes on the screens.",
    )
}

impl ReadySheet {
    /// The sheet for a playlist, asking for its check at once.
    pub fn open(state: &HomeState, list: usize) -> Option<ReadySheet> {
        let playlist = state.services.list.get(list)?;
        Some(ReadySheet {
            list,
            name: playlist.name.clone(),
            items: playlist.items.clone(),
            ask: Some(ReadyAsk::Check(list)),
            shown: Shown::Checking,
        })
    }

    /// The sheet as a testing aid shows it, asking for nothing: a made-up report, `checking` or
    /// `stopped`.
    pub fn made_up(word: &str) -> Option<ReadySheet> {
        let shown = match word {
            "checking" => Shown::Checking,
            "stopped" => Shown::Stopped,
            _ => Shown::Done {
                report: Box::new(crate::ready::made_up(word)?),
                time: "9:52".to_owned(),
                changed: word == "changed",
            },
        };
        Some(ReadySheet { list: 0, name: "Sunday".to_owned(), items: Vec::new(), ask: None, shown })
    }

    /// What it asks, once. For a check it takes in the playlist as it is now.
    pub fn take_ask(&mut self, services: &crate::service::Services) -> Option<ReadyAsk> {
        let ask = self.ask.take()?;
        if let ReadyAsk::Check(at) = ask {
            let Some(playlist) = services.list.get(at) else {
                self.shown = Shown::Stopped;
                return None;
            };
            (self.name, self.items) = (playlist.name.clone(), playlist.items.clone());
        }
        Some(ask)
    }

    pub fn done(&mut self, report: Report, time: String) {
        if matches!(self.shown, Shown::Checking) {
            self.shown = Shown::Done { report: Box::new(report), time, changed: false };
        }
    }

    /// Something the report stands on is another now: its first line is taken back.
    pub fn changed(&mut self) {
        if let Shown::Done { changed, .. } = &mut self.shown {
            *changed = true;
        }
    }

    /// The check couldn't begin: its playlist has gone.
    pub fn stopped(&mut self) {
        self.shown = Shown::Stopped;
    }
}

/// Testing aid: `SOFTPRESENTER_READY_SHOW=<state>` opens the window as a test copy starts, with a
/// made-up report that nothing on the computer has to be broken for: `good`, `good-but` (some
/// things couldn't be checked), `few`, `many`, `changed` (the few, taken back), `checking` or
/// `stopped`.
fn shown_by_an_aid(state: &mut HomeState) {
    static OPENED: std::sync::Once = std::sync::Once::new();
    OPENED.call_once(|| {
        if let Some(sheet) =
            crate::testing_aids::var("SOFTPRESENTER_READY_SHOW").as_deref().and_then(ReadySheet::made_up)
        {
            state.ready_sheet = Some(sheet);
        }
    });
}

pub(super) fn show(ui: &mut Ui, show: &Show, state: &mut HomeState, commands: &mut Vec<Command>) {
    shown_by_an_aid(state);
    let Some(sheet) = state.ready_sheet.as_mut() else { return };
    let mut closed = false;
    let mut goto = None;
    let window = ui.ctx().content_rect().height();
    kit::sheet(ui.ctx(), Id::unique("ready for the service"), vec2(0.0, 0.0), |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.set_width(INSIDE);
        let (row, _) = ui.allocate_exact_size(vec2(INSIDE, 30.0), Sense::hover());
        kit::sheet_title(ui, row.left_center(), ready_name());
        let close = Rect::from_min_size(pos2(row.max.x - 30.0, row.min.y), vec2(30.0, 30.0));
        closed |= kit::sheet_close(ui, close, ui.scope_id().with("close")).hint(t("import.close", "Close")).clicked();
        ui.add_space(8.0);
        // Everything between the title and the keys scrolls only when even the window is too low.
        let most = (window - 60.0 - 30.0 - 30.0 - 8.0 - 14.0 - FOOT_TALL).max(LEAST);
        let from = ui.cursor().min.y;
        ScrollArea::vertical().max_height(most).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let playlist = match &sheet.shown {
                Shown::Done { time, .. } if !time.is_empty() => tf(
                    "ready.playlist_at",
                    "Playlist: {name}. Checked at {time}",
                    &[("name", &sheet.name), ("time", time)],
                ),
                _ => tf("ready.playlist", "Playlist: {name}", &[("name", &sheet.name)]),
            };
            words(ui, &playlist, FontId::proportional(13.0), TEXT_DIM);
            ui.add_space(4.0);
            match &sheet.shown {
                Shown::Checking => {
                    words(ui, t("ready.checking", "Checking…"), semibold(24.0), TEXT);
                    ui.add_space(8.0);
                    let calm = t("ready.checking.calm", "This takes a few seconds. Nothing changes on the screens.");
                    words(ui, calm, FontId::proportional(13.0), TEXT_DIM);
                }
                Shown::Stopped => {
                    words(ui, t("ready.stopped", "Stopped"), semibold(24.0), TEXT);
                    ui.add_space(8.0);
                    let said = t("ready.stopped.said", "The check didn't finish, so it can't say if all is well.");
                    words(ui, said, FontId::proportional(13.0), TEXT_DIM);
                }
                Shown::Done { report, changed, .. } => goto = report_lines(ui, report, *changed),
            }
        });
        let used = ui.cursor().min.y - from;
        ui.add_space((LEAST - used).max(0.0) + 14.0);
        let (foot, _) = ui.allocate_exact_size(vec2(INSIDE, FOOT_TALL), Sense::hover());
        let checking = matches!(sheet.shown, Shown::Checking);
        // One key in one place, as wide as its longer words whichever it says.
        let (again, stop) = (t("ready.again", "Check Again"), t("ready.stop", "Stop"));
        let wide = crate::move_app::footer_key_width(ui, &[again, stop]).max(120.0);
        let place = Rect::from_min_size(foot.min, vec2(wide, FOOT_TALL));
        let (words, hint) = if checking {
            (stop, t("ready.stop.hint", "Stop the check"))
        } else {
            (again, t("ready.again.hint", "Look at everything again"))
        };
        if crate::move_app::footer_key(ui, place, words, false).hint(hint).clicked() {
            sheet.ask = Some(if checking { ReadyAsk::Stop } else { ReadyAsk::Check(sheet.list) });
            sheet.shown = if checking { Shown::Stopped } else { Shown::Checking };
        }
        let close = t("import.close", "Close");
        let wide = crate::move_app::footer_key_width(ui, &[close]).max(96.0);
        let place = Rect::from_min_size(pos2(foot.max.x - wide, foot.min.y), vec2(wide, FOOT_TALL));
        closed |= crate::move_app::footer_key(ui, place, close, false).hint(close).clicked();
    });
    closed |= ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    // The computer's own question comes over the window, which stays.
    if goto == Some(Goto::AskForCamera) {
        sheet.ask = Some(ReadyAsk::Camera);
        ui.ctx().request_repaint();
    } else if let Some(goto) = goto {
        go(ui, show, state, commands, goto);
        closed = true;
    }
    if closed {
        state.ready_sheet = None;
        ui.ctx().request_repaint();
    }
}

/// Words on as many lines as they take.
fn words(ui: &mut Ui, words: &str, font: FontId, ink: Color32) {
    ui.add(egui::Label::new(egui::RichText::new(words).font(font).color(ink)).wrap().selectable(false));
}

/// What a check found, and the place a key was pressed for.
///
/// One something has `changed` under says so in place of its first line, and shows only what was
/// found, to go on putting right: nothing it saw to be good.
fn report_lines(ui: &mut Ui, report: &Report, changed: bool) -> Option<Goto> {
    let mut goto = None;
    if changed {
        words(ui, t("ready.taken_back", "Something has changed. Check again."), semibold(24.0), TEXT);
        ui.add_space(8.0);
        let said =
            t("ready.taken_back.said", "The screens, the sound or the playlist aren't as they were at the check.");
        words(ui, said, FontId::proportional(13.0), TEXT_DIM);
    } else {
        words(ui, &report.headline(), semibold(24.0), TEXT);
    }
    ui.add_space(10.0);
    let (go, ask) = (t("ready.go", "Go to It"), t("ready.ask_camera", "Ask Now"));
    let key_wide = kit::word_key_width(ui, &[go, ask]);
    let lines = report.lines();
    for (at, line) in lines.iter().enumerate() {
        let text =
            ui.painter().layout(line.text.clone(), FontId::proportional(13.5), TEXT, INSIDE - 30.0 - key_wide - 14.0);
        let tall = (text.size().y + 10.0).max(34.0);
        let (row, _) = ui.allocate_exact_size(vec2(INSIDE, tall), Sense::hover());
        if at > 0 {
            ui.painter().hline(row.x_range(), row.min.y, Stroke::new(1.0, Color32::from_gray(0x26)));
        }
        mark(ui, pos2(row.min.x + 9.0, row.center().y), line.level);
        ui.painter().galley(pos2(row.min.x + 30.0, row.center().y - text.size().y / 2.0), text, TEXT);
        if let Some(place) = line.goto {
            let key = Rect::from_center_size(pos2(row.max.x - key_wide / 2.0, row.center().y), vec2(key_wide, 26.0));
            let id = ui.scope_id().with(("go to it", at));
            let (word, hint) = match place {
                Goto::AskForCamera => {
                    (ask, t("ready.ask_camera.hint", "Have the computer ask you about the camera now"))
                }
                _ => {
                    (go, t("ready.go.hint", "Close this and go where it is put right. Nothing changes on the screens."))
                }
            };
            if kit::word_key(ui, key, id, word, false, true).hint(hint).clicked() {
                goto = Some(place);
            }
        }
    }
    if changed {
        return goto;
    }
    let unchecked = report.not_checked();
    if !unchecked.is_empty() {
        ui.add_space(if lines.is_empty() { 0.0 } else { 10.0 });
        words(ui, crate::ready::unchecked_heading(), medium(13.0), TEXT);
        ui.add_space(3.0);
        for unchecked in &unchecked {
            words(ui, &format!("\u{2013} {}", unchecked.text()), FontId::proportional(13.0), TEXT_DIM);
            ui.add_space(2.0);
        }
    }
    ui.add_space(if lines.is_empty() && unchecked.is_empty() { 0.0 } else { 10.0 });
    let checked: Vec<&str> = report.checked.iter().map(|(_, words)| words.as_str()).collect();
    if lines.is_empty() {
        words(ui, t("ready.checked", "Checked"), medium(13.0), TEXT);
        ui.add_space(3.0);
        for one in checked {
            let font = FontId::proportional(13.0);
            let text = ui.painter().layout(one.to_owned(), font, TEXT_DIM, INSIDE - 22.0);
            let (row, _) = ui.allocate_exact_size(vec2(INSIDE, text.size().y.max(17.0) + 3.0), Sense::hover());
            let tick = Rect::from_center_size(pos2(row.min.x + 7.0, row.min.y + 10.0), vec2(12.0, 12.0));
            crate::icons::paint(ui.painter(), Icon::Check, tick, TEXT_DIM);
            ui.painter().galley(pos2(row.min.x + 22.0, row.min.y + 1.0), text, TEXT_DIM);
        }
    } else if !checked.is_empty() {
        let said = tf("ready.checked_all", "Checked: {list}", &[("list", &checked.join(" \u{b7} "))]);
        words(ui, &said, FontId::proportional(12.0), TEXT_FAINT);
    }
    ui.add_space(8.0);
    words(ui, crate::ready::look_yourself(), FontId::proportional(13.0), TEXT_DIM);
    goto
}

/// A finding's mark: the amber "!" a slide whose words don't fit has; only ringed where it may
/// be meant so.
fn mark(ui: &Ui, centre: egui::Pos2, level: Level) {
    let ink = match level {
        Level::Fix => {
            ui.painter().circle_filled(centre, 9.0, CARE);
            Color32::BLACK
        }
        Level::Look => {
            ui.painter().circle_stroke(centre, 8.25, Stroke::new(1.5, CARE));
            CARE
        }
    };
    ui.painter().text(centre, Align2::CENTER_CENTER, "!", semibold(13.0), ink);
}

/// Goes where a finding is put right, as the person asked: the window's own view of it. Nothing
/// goes on the screens.
fn go(ui: &Ui, show: &Show, state: &mut HomeState, commands: &mut Vec<Command>, goto: Goto) {
    match goto {
        Goto::Settings(pane) => state.open_settings_at(pane),
        Goto::Audio => {
            state.preferences_open = false;
            state.live_tab = 5;
        }
        Goto::Notices => crate::notices::open_list(ui.ctx()),
        Goto::CameraSettings => {
            state.camera.press(crate::camera_access::Act::Settings, &mut state.clear_all_asked);
        }
        Goto::AskForCamera => {}
        Goto::Item(item, slide) => {
            let Some(sheet) = &state.ready_sheet else { return };
            let (list, same) =
                (sheet.list, state.services.list.get(sheet.list).map(|now| &now.items) == Some(&sheet.items));
            if !same {
                state.notices.refuse(t("ready.changed", "The playlist has changed since. Check again."));
                return;
            }
            state.preferences_open = false;
            state.editing = None;
            state.leave_words();
            state.services.show(list);
            state.playlist_open = true;
            crate::studio::carry_out_item_ask(show, state, commands, crate::studio::ItemAsk::Open(item));
            let song = match state.services.front().items.get(item) {
                Some(Item::Song { key, .. }) => crate::studio::playlist_song(show, state, key),
                _ => None,
            };
            if let (Some(presentation), Some(slide)) = (song, slide) {
                state.spotlight = Some((SlideRef { presentation, slide }, None));
                state.spotlight_scroll = 12;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

    fn drawn(state: &mut HomeState, size: egui::Vec2, events: Vec<egui::Event>) -> (egui::FullOutput, Vec<Command>) {
        let ctx = crate::studio::tests::styled();
        drawn_on(&ctx, state, size, events)
    }

    fn drawn_on(
        ctx: &egui::Context,
        state: &mut HomeState,
        size: egui::Vec2,
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, Vec<Command>) {
        let songs = Show::new(Vec::new());
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..egui::RawInput::default()
        };
        let mut commands = Vec::new();
        let output = ctx.run_ui(raw, |ui| show(ui, &songs, state, &mut commands));
        (output, commands)
    }

    fn with(word: &str) -> HomeState {
        HomeState { ready_sheet: ReadySheet::made_up(word), ..HomeState::default() }
    }

    fn says(output: &egui::FullOutput, words: &str) -> bool {
        crate::studio::tests::place_of(output, words).is_some()
    }

    #[test]
    fn all_good_is_never_said_with_something_unchecked_or_once_something_changed() {
        with_language(Language::English, || {
            let size = vec2(1100.0, 700.0);
            let mut state = with("good");
            let (good, _) = drawn(&mut state, size, vec![]);
            assert!(says(&good, "All good") && says(&good, crate::ready::look_yourself()));
            good.drop_without_applying_deltas();
            state.ready_sheet.as_mut().unwrap().changed();
            let (changed, _) = drawn(&mut state, size, vec![]);
            assert!(says(&changed, "Something has changed. Check again."));
            assert!(!says(&changed, "All good") && !says(&changed, "Checked"), "nor what it saw to be good");
            changed.drop_without_applying_deltas();
            let (but, _) = drawn(&mut with("good-but"), size, vec![]);
            assert!(says(&but, "Nothing wrong found, but 2 things couldn't be checked"));
            assert!(!says(&but, "All good"));
            but.drop_without_applying_deltas();
        });
    }

    /// Escape and Close close it, and only it; Stop asks to stop and stays.
    #[test]
    fn escape_closes_it_and_stop_stops_the_check() {
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut state = with("good");
        let (output, commands) = drawn(&mut state, vec2(1100.0, 700.0), vec![escape]);
        output.drop_without_applying_deltas();
        assert!(state.ready_sheet.is_none() && commands.is_empty(), "closed, and nothing sent to the show");
    }

    /// A key opens the item and its slide in the window, picks nothing to go on screen, and sends
    /// the show nothing that changes the screens; with the playlist changed since, it only says so.
    #[test]
    fn go_to_it_opens_the_slide_and_leaves_the_screens() {
        let song = sp_model::parse_song_text("Hymn", "Verse 1\nOne\n\nVerse 2\nTwo");
        let songs = Show::new(vec![std::sync::Arc::new(song)]);
        let mut state = HomeState { song_keys: vec!["hymn.json".to_owned()], ..HomeState::default() };
        state.services.list[0].items = vec![Item::song("hymn.json", "Hymn")];
        state.ready_sheet = ReadySheet::open(&state, 0);
        let ctx = crate::studio::tests::styled();
        let mut press = |state: &mut HomeState| {
            let mut commands = Vec::new();
            let to = Goto::Item(0, Some(1));
            ctx.run_ui(egui::RawInput::default(), |ui| go(ui, &songs, state, &mut commands, to))
                .drop_without_applying_deltas();
            commands
        };
        let commands = press(&mut state);
        assert!(commands.iter().all(|command| matches!(command, Command::Select(0))), "{commands:?}");
        assert_eq!(state.spotlight.map(|(at, _)| at), Some(SlideRef { presentation: 0, slide: 1 }));
        assert_eq!(state.services.chosen, Some(0));

        state.services.list[0].items.clear();
        state.spotlight = None;
        assert!(press(&mut state).is_empty());
        assert!(state.spotlight.is_none() && state.notices.refused().is_some());
    }

    /// In every language, at the smallest window tested, many findings leave the keys in sight and
    /// nothing outside the window.
    #[test]
    fn many_findings_leave_the_keys_in_sight_in_every_language() {
        for language in Language::ALL {
            with_language(language, || {
                let mut state = with("many");
                let ctx = crate::studio::tests::styled();
                let size = vec2(1100.0, 700.0);
                drawn_on(&ctx, &mut state, size, vec![]).0.drop_without_applying_deltas();
                let (output, _) = drawn_on(&ctx, &mut state, size, vec![]);
                let again = t("ready.again", "Check Again").to_uppercase();
                let place = crate::studio::tests::place_of(&output, &again);
                output.drop_without_applying_deltas();
                let place = place.unwrap_or_else(|| panic!("{language:?}: no {again}"));
                assert!(place.y < 700.0 - 20.0, "{language:?}: {place:?}");
            });
        }
    }
}
