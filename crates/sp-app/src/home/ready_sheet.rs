//! The window of "Ready for the service?" (`crate::ready`): "All good" or what to fix, the worst
//! first, each with a key that goes there; then what couldn't be checked, and what was. Opening
//! it begins the check. It changes nothing on the screens, and nothing in the window until a key
//! is pressed. The show runs on while it is open: Next and Clear work, by key and in the window
//! beside it, and only Escape is its own.

use egui::{Align2, Color32, FontId, Id, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use sp_engine::{Command, Show, SlideRef};

use super::{HomeState, Pane};
use crate::i18n::{t, tf};
use crate::icons::Icon;
use crate::kit;
use crate::quick_help::Hint;
use crate::ready::{Control, Goto, Level, Report};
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
    /// The computer's own sound settings, or SoftPresenter's folder, to be opened.
    SoundSettings,
    Folder,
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
/// made-up report that nothing on the computer has to be broken for: `good`, `good-untold` (a
/// sound output that doesn't tell its level), `good-but` (some
/// things couldn't be checked), `few`, `many`, `newest` (the kinds of finding
/// that came last), `changed` (the few, taken back), `checking` or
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
    // What is open over it takes Escape first.
    let on_top = !(egui::Popup::is_any_open(ui.ctx())
        || state.alert_open()
        || state.key_sheet
        || state.new_song_sheet.is_some()
        || state.choosing_input.is_some()
        || state.move_offer.is_some()
        || state.setup.is_some()
        || state.settings_dialog_open()
        || state.bible.options.open
        || state.bible.options.manage_open
        || !state.bible.options.details.is_empty()
        || state.free_songbooks.open
        || crate::end_look::over_the_operators_window(state));
    let Some(sheet) = state.ready_sheet.as_mut() else { return };
    let mut closed = false;
    let mut goto = None;
    let window = ui.ctx().content_rect().height();
    kit::sheet_beside(ui.ctx(), Id::unique("ready for the service"), |ui| {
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
        // (The sheet gives its content the height it had last: without the least height, a report
        // longer than "Checking…" stays cut off and grows a little each time the window is drawn.)
        let lines = ScrollArea::vertical().max_height(most).min_scrolled_height(most).auto_shrink([false, true]);
        lines.show(ui, |ui| {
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
    closed |= on_top && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    // What the computer asks or opens itself comes over the window, and the list stays.
    let stays = match goto {
        Some(Goto::AskForCamera) => Some(ReadyAsk::Camera),
        Some(Goto::SoundSettings) => Some(ReadyAsk::SoundSettings),
        Some(Goto::Folder) => Some(ReadyAsk::Folder),
        Some(Goto::Again) => Some(ReadyAsk::Check(sheet.list)),
        _ => None,
    };
    if stays.is_some() {
        if goto == Some(Goto::Again) {
            sheet.shown = Shown::Checking;
        }
        sheet.ask = stays;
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
    let lines = report.lines();
    // The keys in one column, as wide as the widest of those that are there.
    let words_of: Vec<&str> = lines.iter().map(|line| line.goto.key().0).collect();
    let key_wide = kit::word_key_width(ui, &words_of);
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
        let key = Rect::from_center_size(pos2(row.max.x - key_wide / 2.0, row.center().y), vec2(key_wide, 26.0));
        let id = ui.scope_id().with(("go to it", at));
        let (word, hint) = line.goto.key();
        if kit::word_key(ui, key, id, word, false, true).hint(hint).clicked() {
            goto = Some(line.goto);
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
        Goto::Screen(id) => match state.screens.iter().position(|screen| screen.id == id) {
            Some(at) => state.configure_screens(Some(at)),
            None => state.open_settings_at(Pane::Screens),
        },
        Goto::Audio => {
            state.preferences_open = false;
            state.live_tab = 5;
        }
        Goto::Stage => {
            state.preferences_open = false;
            state.live_tab = 4;
        }
        Goto::Notices => crate::notices::open_list(ui.ctx()),
        Goto::Theme(id) => {
            state.preferences_open = false;
            if let Some(edit) = state.theme_edit.as_mut() {
                // Another theme's editor is open: it closes first, as Edit closes it, with its own words
                // for what isn't saved.
                edit.leave |= edit.theme.id != id;
            } else if let Some(at) = state.theme_ids.iter().position(|have| *have == id) {
                state.theme_request = Some(crate::home::ThemeRequest::Edit(at));
            }
        }
        Goto::CameraSettings => {
            state.camera.press(crate::camera_access::Act::Settings, &mut state.clear_all_asked);
        }
        // A video begun since the check has the line at the right that the test pattern had.
        Goto::Window(Control::Playing)
            if state.test_picture().is_some() && !state.identify && !crate::studio::pattern_line_shows(state) =>
        {
            state.open_settings_at(Pane::Screens);
        }
        // In sight once the sheet is closed, and ringed for a moment.
        Goto::Window(control) => {
            if control != Control::Audience {
                state.preferences_open = false;
                state.editing = None;
                state.leave_words();
            }
            state.pointed = Some((control, ui.input(|input| input.time)));
        }
        // These leave the sheet open.
        Goto::AskForCamera | Goto::SoundSettings | Goto::Folder | Goto::Again => {}
        Goto::Playlist | Goto::Item(..) => {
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
            let Goto::Item(item, slide) = goto else { return };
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
    use sp_model::Theme;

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

    /// The words the window shows. Its first frame is only measured, and shows nothing.
    fn said(state: &mut HomeState) -> Vec<String> {
        let ctx = crate::studio::tests::styled();
        let size = vec2(1100.0, 700.0);
        drawn_on(&ctx, state, size, vec![]).0.drop_without_applying_deltas();
        let (output, _) = drawn_on(&ctx, state, size, vec![]);
        let drawn = texts(&output);
        output.drop_without_applying_deltas();
        drawn.into_iter().map(|(_, words, _)| words).collect()
    }

    fn says(said: &[String], words: &str) -> bool {
        said.iter().any(|one| one == words)
    }

    #[test]
    fn all_good_is_never_said_with_something_unchecked_or_once_something_changed() {
        with_language(Language::English, || {
            let mut state = with("good");
            let good = said(&mut state);
            assert!(says(&good, "All good") && says(&good, crate::ready::look_yourself()), "{good:?}");
            state.ready_sheet.as_mut().unwrap().changed();
            let changed = said(&mut state);
            assert!(says(&changed, "Something has changed. Check again."), "{changed:?}");
            assert!(!says(&changed, "All good") && !says(&changed, "Checked"), "nor what it saw to be good");
            let but = said(&mut with("good-but"));
            assert!(says(&but, "Nothing wrong found, but 2 things couldn't be checked"), "{but:?}");
            assert!(!says(&but, "All good"));
        });
    }

    /// Escape closes it, and only it; under a question that is asked over it, it waits.
    #[test]
    fn escape_closes_it_and_nothing_else() {
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut state = with("good");
        state.confirm_delete_songs = vec![0];
        drawn(&mut state, vec2(1100.0, 700.0), vec![escape.clone()]).0.drop_without_applying_deltas();
        assert!(state.ready_sheet.is_some(), "the question is answered first");
        state.confirm_delete_songs.clear();
        state.bible.options.open = true;
        drawn(&mut state, vec2(1100.0, 700.0), vec![escape.clone()]).0.drop_without_applying_deltas();
        assert!(state.ready_sheet.is_some(), "and what was opened over it is closed first");
        state.bible.options.open = false;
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
        let press = |state: &mut HomeState| {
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

    /// Go to It for a theme's picture opens that theme in the Theme Editor, and closes another that is
    /// open there first.
    #[test]
    fn go_to_it_opens_the_theme() {
        use crate::home::ThemeRequest;
        let themes = [Theme::builtin(), Theme { id: sp_model::Uuid::new_v4(), ..Theme::builtin() }];
        let songs = Show::new(Vec::new());
        let press = |state: &mut HomeState| {
            let mut commands = Vec::new();
            egui::Context::default()
                .run_ui(egui::RawInput::default(), |ui| go(ui, &songs, state, &mut commands, Goto::Theme(themes[1].id)))
                .drop_without_applying_deltas();
            assert!(commands.is_empty(), "nothing for the screens: {commands:?}");
        };
        let mut state = HomeState::listing_themes(&themes);
        state.preferences_open = true;
        press(&mut state);
        assert!(matches!(state.theme_request, Some(ThemeRequest::Edit(1))) && !state.preferences_open);

        let mut state = HomeState::listing_themes(&themes);
        state.theme_edit = Some(crate::home::ThemeEdit::of(0, themes[0].clone()));
        press(&mut state);
        assert!(state.theme_request.is_none() && state.theme_edit.as_ref().is_some_and(|edit| edit.leave));
    }

    /// Go to It for one screen opens that screen's own settings, and takes nothing off it. One taken
    /// away since has the page of the screens.
    #[test]
    fn go_to_it_opens_the_screens_own_settings() {
        use crate::wall_test::WallTest;
        let screen = |name: &str| crate::screens::Screen::new(name.to_owned(), crate::screens::Output::Window);
        let screens = vec![screen("Hall"), screen("Wall")];
        let test = Some(WallTest::One(screens[1].id));
        for (id, details) in [(screens[1].id, true), (sp_model::Uuid::new_v4(), false)] {
            let mut state = HomeState { screens: screens.clone(), wall_test: test, ..HomeState::default() };
            let output = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
                go(ui, &Show::new(Vec::new()), &mut state, &mut Vec::new(), Goto::Screen(id));
            });
            output.drop_without_applying_deltas();
            assert!(state.preferences_open && state.preferences_pane == Pane::Screens);
            assert_eq!(state.screen_details_open, details);
            assert!(!details || state.screen_selected == 1);
            assert_eq!(state.wall_test, test, "nothing is taken off");
        }
    }

    /// Go to It for a control of the window itself rings that control for a moment, and it alone,
    /// and presses nothing. Under a video the test pattern has no line at the right: there it
    /// goes to the page of Settings that takes it off.
    #[test]
    fn go_to_it_rings_the_control_for_a_moment() {
        fn rings(output: &egui::FullOutput) -> Vec<Rect> {
            fn walk(shape: &egui::Shape, into: &mut Vec<Rect>) {
                match shape {
                    egui::Shape::Rect(rect) if rect.stroke == Stroke::new(3.0, TEXT) => into.push(rect.rect),
                    egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                    _ => {}
                }
            }
            let mut found = Vec::new();
            output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut found));
            found
        }
        let songs = Show::new(Vec::new());
        let frame = |ctx: &egui::Context, state: &mut HomeState, time: f64, goto: Option<Goto>| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))),
                time: Some(time),
                ..egui::RawInput::default()
            };
            let mut commands = Vec::new();
            let output = ctx.run_ui(raw, |ui| {
                if let Some(goto) = goto {
                    go(ui, &songs, state, &mut commands, goto);
                }
                crate::studio::toolbar(ui, &songs, state, &mut commands);
                let preview = crate::home::Preview { amount: 1.0, ..Default::default() };
                crate::studio::right_column(ui, &songs, state, preview, &mut commands, |_, _| {});
            });
            assert!(commands.is_empty(), "nothing is pressed for the person: {commands:?}");
            output
        };
        let bars = Some(crate::props::TestPattern::ColorBars);
        for (control, words) in
            [(Control::Audience, "AUDIENCE"), (Control::ClearAll, "Clear All"), (Control::Playing, "Off")]
        {
            let ctx = crate::studio::tests::styled();
            let mut state = HomeState { test_pattern: bars, ..HomeState::default() };
            frame(&ctx, &mut state, 1.0, None).drop_without_applying_deltas();
            let output = frame(&ctx, &mut state, 1.1, Some(Goto::Window(control)));
            let (ringed, drawn) = (rings(&output), texts(&output));
            output.drop_without_applying_deltas();
            let [ring] = ringed.as_slice() else { panic!("one ring for {control:?}, not {ringed:?}") };
            assert!(
                drawn.iter().any(|(place, said, _)| said == words && ring.contains(place.center())),
                "{control:?} is ringed at {ring:?}"
            );
            let output = frame(&ctx, &mut state, 4.0, None);
            assert!(rings(&output).is_empty() && state.pointed.is_none(), "{control:?}: only for a moment");
            output.drop_without_applying_deltas();
            assert_eq!(state.test_pattern, bars, "nothing is taken off");
        }

        let ctx = crate::studio::tests::styled();
        let video = crate::home::VideoLive {
            name: "Walk-in".to_owned(),
            position: 1.0,
            duration: Some(10.0),
            playing: true,
            looping: false,
            sound: true,
            muted: false,
            end_action: sp_model::VideoEnd::Stop,
            in_playlist: false,
            settings: sp_model::VideoSettings::default(),
            start_past: None,
        };
        let mut state = HomeState { test_pattern: bars, video_live: Some(video), ..HomeState::default() };
        let output = frame(&ctx, &mut state, 0.9, None);
        assert!(!texts(&output).iter().any(|(_, said, _)| said == "Off"), "the video has the line");
        output.drop_without_applying_deltas();
        frame(&ctx, &mut state, 1.0, Some(Goto::Window(Control::Playing))).drop_without_applying_deltas();
        assert!(state.preferences_open && state.preferences_pane == Pane::Screens && state.pointed.is_none());
    }

    /// Every line of text a frame drew, with its place.
    fn texts(output: &egui::FullOutput) -> Vec<(Rect, String, bool)> {
        fn walk(shape: &egui::Shape, into: &mut Vec<(Rect, String, bool)>) {
            match shape {
                egui::Shape::Text(text) => {
                    let place = text.galley.rect.translate(text.pos.to_vec2());
                    into.push((place, text.galley.job.text.clone(), text.galley.elided));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let mut all = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut all));
        all
    }

    /// In every language, at a usual window and the least one, whatever was found: the keys at its foot
    /// are in sight, no words are cut and none run out at a side.
    #[test]
    fn it_fits_a_small_window_in_every_language() {
        for (size, word) in [vec2(1100.0, 700.0), vec2(920.0, 428.0)].into_iter().flat_map(|size| {
            ["many", "newest", "few", "good", "good-untold", "good-but", "changed", "checking", "stopped"]
                .map(|word| (size, word))
        }) {
            for language in Language::ALL {
                with_language(language, || {
                    let mut state = with(word);
                    let ctx = crate::studio::tests::styled();
                    drawn_on(&ctx, &mut state, size, vec![]).0.drop_without_applying_deltas();
                    let (output, _) = drawn_on(&ctx, &mut state, size, vec![]);
                    let drawn = texts(&output);
                    output.drop_without_applying_deltas();
                    let what = format!("{language:?}, {word}, {size:?}");
                    let first =
                        if word == "checking" { t("ready.stop", "Stop") } else { t("ready.again", "Check Again") };
                    let ends = |key: &str| {
                        let key = key.to_uppercase();
                        drawn.iter().filter(move |(_, words, _)| *words == key).map(|(at, ..)| at.max.y)
                    };
                    let foot = ends(t("import.close", "Close")).fold(f32::NAN, f32::max);
                    assert!(foot < size.y - 10.0, "{what}: the foot's keys at {foot}");
                    // (A line of the list may have a key of the same name, which scrolls with it.)
                    assert!(ends(first).any(|end| (end - foot).abs() < 1.0), "{what}: {first} isn't at the foot");
                    for (at, words, cut) in &drawn {
                        assert!(!cut, "{what}: {words} is cut");
                        assert!(at.min.x >= 0.0 && at.max.x <= size.x, "{what}: {words} at {at:?}");
                    }
                });
            }
        }
    }

    /// It is as tall as what it says from the first frame that shows it, and in its place from the
    /// next one, also when a report takes the place of "Checking…": a key is never moved from
    /// under the pointer.
    #[test]
    fn it_has_its_whole_height_at_once_and_stays_in_its_place() {
        for from in ["few", "checking"] {
            let ctx = crate::studio::tests::styled();
            let size = vec2(1100.0, 1100.0);
            let frame = |state: &mut HomeState| {
                let (output, _) = drawn_on(&ctx, state, size, vec![]);
                let again = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
                let drawn = texts(&output);
                output.drop_without_applying_deltas();
                (drawn, again)
            };
            let mut state = with(from);
            assert_eq!(frame(&mut state).1, std::time::Duration::ZERO, "{from}: measured, then shown");
            if from == "checking" {
                frame(&mut state);
                frame(&mut state);
                state = with("few");
                let (drawn, again) = frame(&mut state);
                assert!(drawn.iter().any(|(_, words, _)| words == crate::ready::look_yourself()), "whole at once");
                assert_eq!(again, std::time::Duration::ZERO, "it is another size, so it is put in its middle");
            }
            let (first, _) = frame(&mut state);
            let last =
                first.iter().find(|(_, words, _)| words == crate::ready::look_yourself()).expect("its last line");
            let foot = first.iter().filter(|(_, words, _)| *words == t("import.close", "Close").to_uppercase());
            let foot = foot.map(|(at, ..)| at.min.y).fold(f32::NAN, f32::max);
            assert!(last.0.max.y < foot, "{from}: the last line at {:?}, the keys at {foot}", last.0);
            for _ in 0..3 {
                assert_eq!(frame(&mut state).0, first, "{from}: it moved");
            }
        }
    }

    /// The key under Add to Playlist says its whole name in the left column, in every language.
    #[test]
    fn its_key_fits_the_left_column_in_every_language() {
        for language in Language::ALL {
            with_language(language, || {
                let ctx = crate::studio::tests::styled();
                let songs = Show::new(Vec::new());
                let mut state = HomeState { playlist_open: true, ..HomeState::default() };
                let size = vec2(920.0, 428.0);
                let mut found = None;
                for _ in 0..2 {
                    let raw = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..egui::RawInput::default()
                    };
                    let theme = sp_model::Theme::builtin();
                    let output = ctx.run_ui(raw, |ui| {
                        crate::home::home_ui(
                            ui,
                            &songs,
                            &mut state,
                            &theme,
                            &mut |_| None,
                            crate::home::Preview::default(),
                            None,
                        );
                    });
                    found = texts(&output).into_iter().find(|(_, words, _)| words == ready_name());
                    output.drop_without_applying_deltas();
                }
                let (at, _, cut) = found.unwrap_or_else(|| panic!("{language:?}: no key"));
                // (The mark before the words takes 19.)
                let column = crate::studio::column_outer(crate::studio::LEFT_WIDTH);
                assert!(!cut && at.min.x - 19.0 >= 4.0 && at.max.x <= column - 4.0, "{language:?}: {at:?}");
                assert!(at.max.y < size.y, "{language:?}: {at:?}");
            });
        }
    }

    fn click(at: egui::Pos2) -> [Vec<egui::Event>; 3] {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        [vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)]]
    }

    /// Clear All and the slides beside it take a click while it is open; what is under it doesn't.
    #[test]
    fn the_window_beside_it_goes_on_taking_clicks_and_what_is_under_it_does_not() {
        let ctx = crate::studio::tests::styled();
        let songs = Show::new(Vec::new());
        let size = vec2(1100.0, 700.0);
        let mut state = with("good");
        let mut clicked = |at: egui::Pos2| {
            let mut taken = false;
            for events in std::iter::once(Vec::new()).chain(click(at)) {
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events,
                    ..egui::RawInput::default()
                };
                let output = ctx.run_ui(raw, |ui| {
                    taken |= ui.interact(ui.max_rect(), Id::unique("behind"), Sense::click()).clicked();
                    show(ui, &songs, &mut state, &mut Vec::new());
                });
                output.drop_without_applying_deltas();
            }
            taken
        };
        assert!(clicked(pos2(40.0, 350.0)), "beside it");
        assert!(!clicked(pos2(550.0, 350.0)), "under it");
        assert!(state.ready_sheet.is_some(), "a click beside it doesn't close it");
    }

    /// A key that opens something of the computer's own asks the app for it, and the list stays.
    #[test]
    fn sound_settings_and_open_folder_leave_the_list_open() {
        with_language(Language::English, || {
            for (word, key, asks) in [
                ("few", "Sound Settings", ReadyAsk::SoundSettings),
                ("few", "Ask Now", ReadyAsk::Camera),
                ("many", "Open Folder", ReadyAsk::Folder),
            ] {
                let ctx = crate::studio::tests::styled();
                let size = vec2(1100.0, 1100.0);
                let mut state = with(word);
                drawn_on(&ctx, &mut state, size, vec![]).0.drop_without_applying_deltas();
                let (output, _) = drawn_on(&ctx, &mut state, size, vec![]);
                let at = crate::studio::tests::place_of(&output, key);
                output.drop_without_applying_deltas();
                for events in click(at.unwrap_or_else(|| panic!("no {key}"))) {
                    let (output, commands) = drawn_on(&ctx, &mut state, size, events);
                    output.drop_without_applying_deltas();
                    assert!(commands.is_empty(), "nothing is sent to the show");
                }
                let sheet = state.ready_sheet.unwrap_or_else(|| panic!("{key} closed it"));
                assert_eq!(sheet.ask, Some(asks), "{key}");
            }
        });
    }
}
