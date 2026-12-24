//! The Settings view (Cmd+,), regrouped as the design has it (25 November): its pages in four
//! groups down the left (The room, On screen, Connect, Advanced), each row ending in how its page
//! stands, and the page chosen beside them. Every page shows the thing first, one main control
//! and a line of words, with the rest under More.

use egui::{Align, Align2, FontId, Layout, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sp_engine::{Command, Show};

use super::{HomeState, Page, open_page};
use crate::quick_help::Hint;

pub(crate) mod find_card;
pub(crate) mod keys_card;
pub(crate) mod parts;
mod screens_page;
use crate::i18n::{t, tf, tk, tn};
use crate::icons::{self, Icon};
use crate::studio::{
    CARD, Flat, PANEL, RADIUS, READY, ROW_HOVER, TEXT, TEXT_DIM, TEXT_FAINT, fixed, fixed_semibold, flat_button,
    paint_light, paint_spaced, semibold, spaced, within,
};
use parts::{Pick, Picture, card, note, on_off, on_off_size, picks, row, row_unlined};

/// A page of Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pane {
    #[default]
    Screens,
    PhoneScreens,
    Sound,
    Slides,
    Groups,
    Language,
    Integrations,
    AiAssistants,
    PhoneRemote,
    Keys,
    CommandLine,
    SongFiles,
    About,
}

/// The list's four groups, in order, each with its pages: what shows and sounds in the room, how
/// slides look and behave, other services, assistants and phones, and the rest, out of the way.
const GROUPS: [(Group, &[Pane]); 4] = [
    (Group::Room, &[Pane::Screens, Pane::PhoneScreens, Pane::Sound]),
    (Group::OnScreen, &[Pane::Slides, Pane::Groups, Pane::Language]),
    (Group::Connect, &[Pane::Integrations, Pane::AiAssistants, Pane::PhoneRemote]),
    (Group::Advanced, &[Pane::Keys, Pane::CommandLine, Pane::SongFiles, Pane::About]),
];

#[derive(Clone, Copy)]
enum Group {
    Room,
    OnScreen,
    Connect,
    Advanced,
}

impl Group {
    fn name(self) -> &'static str {
        match self {
            Group::Room => t("settings.group.room", "The room"),
            Group::OnScreen => t("settings.group.on_screen", "On screen"),
            Group::Connect => t("settings.group.connect", "Connect"),
            Group::Advanced => t("settings.group.advanced", "Advanced"),
        }
    }
}

impl Pane {
    /// Every page, in the list's order.
    pub fn all() -> impl Iterator<Item = Pane> {
        GROUPS.into_iter().flat_map(|(_, panes)| panes.iter().copied())
    }

    /// Its name as the list and its page show it, in the language set.
    pub fn name(self) -> &'static str {
        let (key, english) = self.words();
        t(key, english)
    }

    fn words(self) -> (&'static str, &'static str) {
        match self {
            Pane::Screens => tk("settings.pane.screens", "Screens"),
            Pane::PhoneScreens => tk("settings.pane.mirror", "AirPlay"),
            Pane::Sound => tk("videocontrols.sound_pane", "Sound"),
            Pane::Slides => tk("settings.pane.slides", "Slides"),
            Pane::Groups => tk("settings.pane.groups", "Groups"),
            Pane::Language => tk("settings.pane.language", "Language"),
            Pane::Integrations => tk("settings.pane.integrations", "Integrations"),
            Pane::AiAssistants => tk("settings.pane.ai", "AI assistants"),
            Pane::PhoneRemote => tk("settings.pane.remote", "Phone remote"),
            Pane::Keys => tk("settings.pane.keys", "Keys"),
            Pane::CommandLine => tk("settings.pane.cli", "Command line"),
            Pane::SongFiles => tk("settings.pane.song_files", "Song files"),
            Pane::About => tk("settings.pane.about", "About"),
        }
    }

    /// The page a capture run asks for by name (`SOFTPRESENTER_CAPTURE_PREFERENCES`): its English
    /// name in any case, with - or _ for spaces, or a name it had before the regrouping.
    pub fn named(name: &str) -> Option<Pane> {
        let name = name.replace(['-', '_'], " ").to_lowercase();
        let before = match name.as_str() {
            "general" | "copyright" => Some(Pane::Slides),
            "key mappings" => Some(Pane::Keys),
            "remote control" | "remote" => Some(Pane::PhoneRemote),
            // Phone remote with Port and certificate folded out (`remote::pane`).
            "remote more" => Some(Pane::PhoneRemote),
            // Slides with the window of the main theme's end mark open (`settings_ui`).
            "end look" => Some(Pane::Slides),
            // Keys scrolled on to Always the same (`keys_page`).
            "keys fixed" => Some(Pane::Keys),
            // AirPlay was called Phone Screens until 26 November.
            "mirror" | "phone" | "phone screens" => Some(Pane::PhoneScreens),
            "mcp" | "ai" => Some(Pane::AiAssistants),
            "cli" => Some(Pane::CommandLine),
            // About, with the anonymous reports' See what's sent opened.
            "reports sent" | "reports" => Some(Pane::About),
            _ => None,
        };
        before.or_else(|| Pane::all().find(|pane| pane.words().1.to_lowercase() == name))
    }

    fn icon(self) -> Icon {
        match self {
            Pane::Screens => Icon::Display,
            Pane::PhoneScreens => Icon::Phone,
            Pane::Sound => Icon::Sound,
            Pane::Slides => Icon::Slide,
            Pane::Groups => Icon::Dots,
            Pane::Language => Icon::Globe,
            Pane::Integrations => Icon::Link,
            Pane::AiAssistants => Icon::Sparkle,
            Pane::PhoneRemote => Icon::PhoneWave,
            Pane::Keys => Icon::Keyboard,
            Pane::CommandLine => Icon::Prompt,
            Pane::SongFiles => Icon::File,
            Pane::About => Icon::Info,
        }
    }
}

/// What a row of the list says at its end, so a problem shows before its page is opened.
#[derive(Clone, Debug, PartialEq)]
struct Readout {
    words: String,
    /// The same, shorter, for a row whose name leaves too little room.
    short: String,
    /// The shortest, for a row whose name leaves room for neither: the number alone for a count
    /// ("1", "1/2"), On for what the AI assistants may do, else the short form. A row always says
    /// how its page stands.
    least: String,
    /// Something is on: the row's light is lit.
    lit: bool,
}

impl Readout {
    fn of(words: impl Into<String>, lit: bool) -> Readout {
        let words = words.into();
        Readout { short: words.clone(), least: words.clone(), words, lit }
    }
}

/// What a page's row says at its end; Advanced's pages say nothing.
fn readout(pane: Pane, state: &HomeState, show: &Show) -> Option<Readout> {
    let off = || Readout::of(t("settings.off", "Off"), false);
    match pane {
        Pane::Screens => {
            let (on, all) = screens_on(state, show);
            let counts = [("on", crate::i18n::count(on as u64)), ("all", crate::i18n::count(all as u64))];
            let counts: Vec<(&str, &str)> = counts.iter().map(|(name, value)| (*name, value.as_str())).collect();
            Some(Readout {
                words: tf("settings.state.screens", "{on} of {all} on", &counts),
                short: tf("settings.state.screens.short", "{on}/{all} on", &counts),
                least: format!("{}/{}", counts[0].1, counts[1].1),
                lit: on > 0,
            })
        }
        Pane::PhoneScreens if state.mirror.on => Some(Readout::of(t("settings.on", "On"), true)),
        Pane::PhoneScreens => Some(off()),
        Pane::Slides => Some(Readout::of(crate::studio::transition_name(state.transition.kind), false)),
        Pane::Language => Some(Readout::of(
            match crate::i18n::choice() {
                crate::i18n::Choice::Computer => t("settings.state.auto", "Auto"),
                crate::i18n::Choice::Is(language) => language.own_name(),
            },
            false,
        )),
        Pane::Integrations => {
            let n = connected_services(state) as u64;
            Some(Readout {
                words: tn("settings.state.connected", n, "{n} connected", "{n} connected", &[]),
                short: tn("settings.state.connected.short", n, "{n} on", "{n} on", &[]),
                least: crate::i18n::count(n),
                lit: n > 0,
            })
        }
        Pane::AiAssistants => {
            let switches = state.mcp.switches;
            let (key, english) = match (state.mcp.shows_full(), switches.allowed, switches.screens) {
                (true, _, _) => tk("settings.state.ai.full", "Full control"),
                (false, false, _) => return Some(off()),
                (false, true, false) => tk("settings.state.ai.prepare", "Can prepare"),
                (false, true, true) => tk("settings.state.ai.run", "Runs screens"),
            };
            // Its shortest is On: the light says as much, and the hover the whole.
            Some(Readout {
                words: t(key, english).to_owned(),
                short: crate::i18n::ts(key, english).to_owned(),
                least: t("settings.on", "On").to_owned(),
                lit: true,
            })
        }
        Pane::PhoneRemote if state.remote.on => {
            let n = state.remote.pages.len() as u64;
            Some(Readout {
                words: tn("settings.state.people", n, "{n} person", "{n} people", &[]),
                short: tn("settings.state.people.short", n, "{n} on", "{n} on", &[]),
                least: crate::i18n::count(n),
                lit: true,
            })
        }
        Pane::PhoneRemote => Some(off()),
        _ => None,
    }
}

/// How many screens are going out (shown somewhere, with their kind switched on), and how many
/// there are.
fn screens_on(state: &HomeState, show: &Show) -> (usize, usize) {
    let output_on = show.output_enabled();
    let on = state
        .screens
        .iter()
        .zip(&state.screen_status)
        .filter(|(screen, (_, shown))| {
            *shown
                && match screen.kind {
                    crate::screens::Kind::Audience => output_on,
                    crate::screens::Kind::Stage => state.stage_on,
                }
        })
        .count();
    (on, state.screens.len())
}

/// How many of the services in Integrations are connected (or, for the songbooks, have any).
fn connected_services(state: &HomeState) -> usize {
    let voxlive = matches!(state.voxlive.status, crate::voxlive::Status::Connected);
    let canva = matches!(state.canva.status, crate::canva::Status::Connected);
    // Refused for now, the connection is kept: still connected.
    let timelychurch = matches!(
        state.timelychurch.status,
        crate::timelychurch::Status::Connected | crate::timelychurch::Status::Refused
    );
    let songbooks = crate::catalog::offered() && crate::songbooks::state_words(&state.songbooks).0;
    // A studio's gear: the switcher and the mixer while connected, the Stream Decks while one is used.
    let atem = state.studio.atem.status == crate::studio_cards::AtemStatus::Connected;
    let mixer = state.studio.mixer.status == crate::mixer::Status::Connected;
    let decks = state.studio.deck.decks.iter().any(|deck| deck.on);
    [voxlive, canva, timelychurch, songbooks, atem, mixer, decks].into_iter().filter(|on| *on).count()
}

/// The list's width, as the design's left column.
const LIST_WIDTH: f32 = crate::studio::LEFT_WIDTH;
/// A row of the list.
const ROW: f32 = 34.0;
/// The small capitals of the list's headings: their size and the room between their letters.
const CAPS: f32 = 11.5;
const CAPS_SPACING: f32 = 0.575;

pub(super) fn sidebar(ui: &mut egui::Ui, state: &mut HomeState, show: &Show) {
    use crate::studio::{self, Column};
    let list = egui::Panel::left("settings sections")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(studio::column_outer(LIST_WIDTH))
        .frame(studio::column_frame(Column::Left))
        .show(ui, |ui| pane_list(ui, state, show));
    studio::round_corners(ui, studio::column_panel(list.response.rect, Column::Left));
}

pub(super) fn middle(ui: &mut egui::Ui, state: &mut HomeState, show: &Show, commands: &mut Vec<Command>) {
    use crate::studio::{self, Column};
    let panel = studio::column_panel(ui.available_rect_before_wrap(), Column::Middle);
    egui::CentralPanel::default().frame(studio::column_frame(Column::Middle)).show(ui, |ui| {
        page_ui(ui, state, show, commands);
    });
    studio::round_corners(ui, panel);
    dialogs(ui.ctx(), state, show);
}

/// Draws the same list and pages in isolation for the Settings component tests.
#[cfg(test)]
pub fn settings_ui(ui: &mut egui::Ui, state: &mut HomeState, show: &Show) {
    use crate::studio::{BG, GAP, RADIUS_PANEL};
    use egui::Frame;
    crate::quick_help::set_on(ui.ctx(), state.quick_help);
    egui::CentralPanel::default().frame(Frame::new().fill(BG).inner_margin(GAP)).show(ui, |ui| {
        let whole = ui.max_rect();
        let list = Rect::from_min_size(whole.min, vec2(LIST_WIDTH, whole.height()));
        let page = Rect::from_min_max(pos2(list.max.x + GAP, whole.min.y), whole.max);
        ui.painter().rect_filled(list, RADIUS_PANEL, PANEL);
        ui.painter().rect_filled(page, RADIUS_PANEL, PANEL);
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(list).layout(Layout::top_down(Align::Min)));
        inside.set_clip_rect(list);
        pane_list(&mut inside, state, show);
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(page).layout(Layout::top_down(Align::Min)));
        inside.set_clip_rect(page);
        page_ui(&mut inside, state, show, &mut Vec::new());
    });
    dialogs(ui.ctx(), state, show);
}

fn dialogs(ctx: &egui::Context, state: &mut HomeState, show: &Show) {
    // A theme's end mark, opened from Slides: over this window while that page is in view.
    if state.preferences_pane == Pane::Slides {
        // Testing aid: SOFTPRESENTER_CAPTURE_PREFERENCES=end-look opens Slides with the window
        // of the main theme's end mark open, to see it in a capture.
        static OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_PREFERENCES").as_deref() == Some("end-look")
            && !OPENED.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            crate::end_look::open(state, state.theme_for_songs, crate::end_look::Door::Settings);
        }
        crate::end_look::window(ctx, state, show, crate::end_look::Door::Settings);
    } else {
        crate::end_look::settings_closed(state);
    }
    // The What's new window, over the whole of Settings, from About.
    crate::whats_new::window(ctx, &mut state.whats_new);
    // The safety copies and going back, from About's rows.
    crate::safety_copy::window::window(ctx, state);
    // The Install NDI window, from NDI's card.
    crate::ndi_download::window::window(ctx, &mut state.ndi_download, crate::ndi_download::Place::Settings);
    // The Report a Problem or Ask for Something window: from Report or Request… under the list,
    // About's row, and the last card of Integrations.
    crate::report_request::window(ctx, &mut state.report_request, crate::report_request::Place::Settings);
}

/// The list: "Settings", the groups and their rows, and Report or Request… under them.
fn pane_list(ui: &mut egui::Ui, state: &mut HomeState, show: &Show) {
    let panel = ui.max_rect();
    egui::ScrollArea::vertical().id_salt("settings list").auto_shrink([false, false]).show(ui, |ui| {
        // Every room in the list is the design's own, with nothing added between.
        ui.spacing_mut().item_spacing.y = 0.0;
        let top = ui.cursor().min.y;
        paint_spaced(
            ui,
            pos2(panel.min.x + 18.0, top + 16.0),
            Align2::LEFT_TOP,
            &t("settings.title", "Settings").to_uppercase(),
            fixed_semibold(CAPS),
            TEXT_DIM,
            CAPS_SPACING,
        );
        ui.add_space(50.0);
        let left = panel.min.x + 10.0;
        let width = panel.width() - 20.0;
        for (at, (group, panes)) in GROUPS.into_iter().enumerate() {
            ui.add_space(if at == 0 { 4.0 } else { 14.0 });
            let (heading, _) = ui.allocate_exact_size(vec2(panel.width(), 21.0), Sense::hover());
            paint_spaced(
                ui,
                pos2(left + 10.0, heading.min.y),
                Align2::LEFT_TOP,
                &group.name().to_uppercase(),
                fixed_semibold(CAPS),
                TEXT_DIM,
                CAPS_SPACING,
            );
            for pane in panes.iter().copied() {
                let (place, _) = ui.allocate_exact_size(vec2(panel.width(), ROW), Sense::hover());
                let row = Rect::from_min_size(pos2(left, place.min.y), vec2(width, ROW));
                if list_row(ui, row, pane, state, show) {
                    state.open_settings_at(pane);
                    if pane == Pane::Screens {
                        state.screen_details_open = false;
                    }
                }
                ui.add_space(1.0);
            }
        }
        // Report a Problem or Ask for Something, over Settings, at Something Isn't Working
        // (unless words are typed under another kind). The setup run again is in About.
        ui.add_space(13.0);
        let font = FontId::proportional(12.5);
        let room = width - 20.0 - 26.0;
        let (key, english) = tk("settings.report", "Report or Request\u{2026}");
        let words = within(ui, key, english, font.clone(), 0.0, room, false);
        let wide = ui.painter().layout_no_wrap(words.clone(), font.clone(), TEXT).size().x + 26.0;
        let (place, _) = ui.allocate_exact_size(vec2(panel.width(), 30.0), Sense::hover());
        let button = Rect::from_min_size(pos2(left + 10.0, place.min.y), vec2(wide, 30.0));
        let hint = t("settings.report.hint", "Tell us what isn\u{2019}t working or what you\u{2019}d like");
        if flat_button(ui, button, ui.scope_id().with("report or request"), &words, font, Flat::Plain, true)
            .hint(hint)
            .clicked()
        {
            state.report_request.open(None);
        }
        ui.add_space(16.0);
    });
}

/// The faces a row's name and its state are written in: the chosen row's heavier.
fn row_faces(chosen: bool) -> (FontId, FontId) {
    if chosen { (semibold(13.5), fixed_semibold(11.0)) } else { (FontId::proportional(13.5), fixed(11.0)) }
}

/// The room a row `wide` across leaves its state beside its name: what the name (from 34 in),
/// the gap after it, the light when it is lit and the 10 at the row's end leave.
fn state_room(ui: &egui::Ui, pane: Pane, chosen: bool, lit: bool, wide: f32) -> f32 {
    let name_wide = ui.painter().layout_no_wrap(pane.name().to_owned(), row_faces(chosen).0, TEXT).size().x;
    wide - 34.0 - 10.0 - name_wide - 8.0 - if lit { 15.0 } else { 0.0 }
}

/// How wide a row's state is written, in its capitals.
fn state_wide(ui: &egui::Ui, words: &str, chosen: bool) -> f32 {
    spaced(ui, &words.to_uppercase(), row_faces(chosen).1, TEXT_FAINT, 0.44).size().x
}

/// One row of the list: its icon, its name, and how its page stands (a light when something is
/// on, and a word or two in the fixed-width face). True when clicked.
fn list_row(ui: &mut egui::Ui, row: Rect, pane: Pane, state: &HomeState, show: &Show) -> bool {
    let chosen = state.preferences_pane == pane;
    let ink = if chosen { TEXT } else { TEXT_DIM };
    let name_at = row.min.x + 34.0;
    let (font, caps) = row_faces(chosen);
    let mut right = row.max.x - 10.0;
    // The readout has the room the name leaves it: its usual words, else its short form, else
    // its shortest (a count's number alone), which it shows even where that doesn't fit, so a
    // row never hides how its page stands; its hover then says the usual words.
    let said = readout(pane, state, show).map(|Readout { words, short, least, lit }| {
        let room = state_room(ui, pane, chosen, lit, row.width());
        let fits = |words: &str| state_wide(ui, words, chosen) <= room;
        let shown = [&words, &short].into_iter().find(|form| fits(form)).unwrap_or(&least).clone();
        let whole = (shown != words).then_some(words);
        (shown, whole, lit)
    });
    let whole = said.as_ref().and_then(|(_, whole, _)| whole.clone());
    let response = ui
        .interact(row, ui.scope_id().with(("settings pane", pane as u8)), Sense::click())
        .full_name_and_hint(t("quickhelp.settings.page", "Open this page of Settings."), whole.as_deref());
    if chosen {
        ui.painter().rect_filled(row, RADIUS, CARD);
    } else if response.hovered() {
        ui.painter().rect_filled(row, RADIUS, ROW_HOVER);
    }
    let icon = Rect::from_center_size(pos2(row.min.x + 18.0, row.center().y), vec2(13.0, 13.0));
    icons::paint(ui.painter(), pane.icon(), icon, if chosen { TEXT } else { TEXT_FAINT });
    if let Some((shown, _, lit)) = said {
        let drawn = paint_spaced(
            ui,
            pos2(right, row.center().y),
            Align2::RIGHT_CENTER,
            &shown.to_uppercase(),
            caps,
            TEXT_FAINT,
            0.44,
        );
        right = drawn.min.x - 8.0;
        if lit {
            paint_light(ui.painter(), pos2(right - 3.5, row.center().y), Some(READY));
            right -= 7.0 + 8.0;
        }
    }
    let clip = Rect::from_min_max(pos2(name_at, row.min.y), pos2(right, row.max.y));
    ui.painter().with_clip_rect(clip).text(pos2(name_at, row.center().y), Align2::LEFT_CENTER, pane.name(), font, ink);
    response.clicked()
}

/// The page: its name at the top, and what it holds under it, scrolling.
fn page_ui(ui: &mut egui::Ui, state: &mut HomeState, show: &Show, commands: &mut Vec<Command>) {
    let panel = ui.max_rect();
    let pane = state.preferences_pane;
    let title = spaced(ui, pane.name(), semibold(26.0), TEXT, -0.78);
    let title_height = title.size().y.max(35.0);
    ui.painter().galley(pos2(panel.min.x + 28.0, panel.min.y + 22.0), title, TEXT);
    let body = Rect::from_min_max(pos2(panel.min.x, panel.min.y + 22.0 + title_height + 14.0), panel.max);
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)));
    inside.set_clip_rect(ui.clip_rect().intersect(body));
    if pane == Pane::Screens && state.screen_details_open {
        let words = t("settings.screens.back", "All screens");
        let wide = crate::kit::word_key_width(&inside, &[words]);
        let (place, _) = inside.allocate_exact_size(vec2(body.width(), 40.0), Sense::hover());
        let back = Rect::from_min_size(place.min + vec2(20.0, 0.0), vec2(wide, 30.0));
        if crate::kit::word_key(&inside, back, inside.scope_id().with("all screens"), words, false, true).clicked() {
            state.screen_details_open = false;
            ui.ctx().request_repaint();
        } else {
            commands.extend(super::screens_ui(&mut inside, state, show.output_enabled()));
        }
        return;
    }
    egui::ScrollArea::vertical().id_salt(("settings page", pane as u8)).auto_shrink([false, false]).show(
        &mut inside,
        |ui| {
            let inset = if body.width() < 500.0 { 16.0 } else { 28.0 };
            let width = (body.width() - 2.0 * inset).clamp(0.0, PAGE_WIDTH);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(inset);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.set_max_width(width);
                    pane_contents(ui, state, show, pane);
                    ui.add_space(20.0);
                });
            });
        },
    );
}

/// The widest a page's cards grow, as the design's.
const PAGE_WIDTH: f32 = 860.0;

/// What a page holds.
fn pane_contents(ui: &mut egui::Ui, state: &mut HomeState, show: &Show, pane: Pane) {
    match pane {
        Pane::Screens => screens_page::page(ui, state, show),
        Pane::PhoneScreens => crate::mirror::pane(ui, &mut state.mirror),
        // The design's Routing card, with its Video sound row (`studio::video_sound_settings`).
        Pane::Sound => card(
            ui,
            t("settings.sound.routing", "Routing"),
            t("settings.sound.routing.about", "Where each kind of sound goes"),
            None,
            |ui| {
                crate::studio::video_sound_settings(ui, state);
            },
        ),
        Pane::Slides => slides_page(ui, state, show),
        Pane::Groups => groups_page(ui, state, show),
        Pane::Language => language_page(ui),
        Pane::Integrations => {
            let songbooks = crate::catalog::offered().then_some(&mut state.songbooks);
            let ndi = crate::integrations::Ndi {
                download: &mut state.ndi_download,
                found: state.ndi_available,
                open: &mut state.ndi_card_open,
            };
            // NDI's page has a key to Screens, where NDI is chosen for a screen.
            if crate::integrations::pane(
                ui,
                &mut state.voxlive,
                &mut state.canva,
                songbooks,
                &mut state.timelychurch,
                ndi,
                &mut state.studio,
                &mut state.report_request,
            ) {
                state.open_settings_at(Pane::Screens);
            }
        }
        Pane::AiAssistants => crate::mcp::pane::page(ui, &mut state.mcp),
        Pane::PhoneRemote => crate::remote::pane::pane(ui, &mut state.remote),
        Pane::Keys => keys_page(ui, state),
        Pane::CommandLine => command_line_page(ui, state),
        Pane::SongFiles => song_files_page(ui, state),
        Pane::About => about_page(ui, state),
    }
}

/// Settings › Slides: what the room sees with every song, shown. The copyright line drawn on a
/// small slide, with where it falls as four keys and the church's CCLI licence beside them; the
/// end of a song's mark on a small slide, with its switch; how one
/// slide gives way to the next, the first three kinds as keys with a picture and More… for every
/// kind, then Carry on to the next item; and how a song's slides are laid out in the window.
fn slides_page(ui: &mut egui::Ui, state: &mut HomeState, show: &Show) {
    card(
        ui,
        t("settings.copyright.title", "Copyright line"),
        t("settings.copyright.about", "Where the small line under a song\u{2019}s words shows"),
        None,
        |ui| {
            copyright(ui, state, show);
            // Where the Song Report is on Windows and Linux; a Mac has File › Song Report….
            #[cfg(not(target_os = "macos"))]
            {
                let choose = t("song_report.choose_dates", "Choose Dates…");
                let size = parts::key_size(ui, choose);
                let about = t(
                    "song_report.about",
                    "Count how often each song was shown, for a date range, to send to your licence",
                );
                row(ui, t("song_report.title", "Song Report"), about, size, |ui, place| {
                    if parts::key(ui, place, ui.scope_id().with("song report"), choose, false)
                        .hint(t("song_report.choose_dates.hint", "Choose the dates, then where to save the report"))
                        .clicked()
                    {
                        state.preferences_open = false;
                        state.song_report_sheet = Some(super::SongReportSheet::default());
                    }
                });
            }
        },
    );
    card(
        ui,
        t("settings.slides.end.title", "End of a song"),
        t("settings.slides.end.caption", "What the room sees under a song\u{2019}s last slide"),
        None,
        |ui| end_of_a_song(ui, state, show),
    );
    card(
        ui,
        t("settings.transition.title", "Between slides"),
        t("settings.transition.about", "How one slide gives way to the next"),
        Some(t("settings.transition.own", "A presentation or a slide can have its own")),
        |ui| {
            transitions(ui, state);
            let size = on_off_size(ui);
            row(
                ui,
                t("settings.continuous", "Carry on to the next item"),
                t("settings.continuous.about", "Next at the end of a presentation opens the one after it"),
                size,
                |ui, place| {
                    let note =
                        t("settings.continuous.about", "Next at the end of a presentation opens the one after it");
                    if on_off(ui, place, ui.scope_id().with("continuous"), state.continuous).hint(note).clicked() {
                        state.continuous = !state.continuous;
                    }
                },
            );
        },
    );
    if std::mem::take(&mut state.show_interface_size) {
        ui.scroll_to_cursor(Some(Align::TOP));
    }
    card(
        ui,
        t("settings.window.title", "In your window"),
        t("settings.window.about", "How your windows are laid out for you. The room never sees this"),
        None,
        |ui| {
            use crate::home::SlideView;
            let look = crate::studio::SwitchLook {
                font: FontId::proportional(12.0),
                spacing: 0.0,
                pad: 11.0,
                height: 24.0,
                inset: 3.0,
                track: PANEL,
                idle: TEXT_DIM,
                edge: None,
            };
            let labels = [
                t("settings.window.grid", "Grid"),
                t("settings.window.words", "Words only"),
                t("settings.window.table", "Table"),
            ];
            let views = [SlideView::Grid, SlideView::Easy, SlideView::Table];
            let chosen = views.iter().position(|view| *view == state.slide_view);
            // Measured first, then drawn at the row's end.
            let size = vec2(crate::studio::pill_switch_width(ui, &labels, &look), look.height + 2.0 * look.inset);
            row(ui, t("settings.window.shown_as", "Slides are shown as"), "", size, |ui, place| {
                let hints = [
                    t("quickhelp.slides.view.grid", "Show the slides as a grid of pictures."),
                    t("quickhelp.slides.view.words", "Show the slides as a list of their words."),
                    t("quickhelp.slides.view.table", "Show the slides as a table, with their groups and keys."),
                ];
                let (_, clicked) =
                    crate::studio::pill_switch(ui, "slide view", place.min, &labels, &hints, chosen, &look);
                if let Some(at) = clicked {
                    state.slide_view = views[at];
                }
            });
            interface_size_row(ui, state, look);
        },
    );
}

/// The Interface size row: Automatic, 80%, 90%, 100%, 125%, 150% or 175%, and what the windows
/// are drawn at now (which a fixed size the main window has no room for is not). The switch goes under
/// the words when the page is too narrow for both.
fn interface_size_row(ui: &mut egui::Ui, state: &mut HomeState, mut look: crate::studio::SwitchLook) {
    use crate::interface_size::InterfaceSize;
    let labels: Vec<String> = InterfaceSize::ALL
        .iter()
        .map(|size| match size {
            InterfaceSize::Automatic => t("settings.size.automatic", "Automatic").to_owned(),
            InterfaceSize::Percent(n) => crate::i18n::percent(u64::from(*n)),
        })
        .collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let chosen = InterfaceSize::ALL.iter().position(|size| *size == state.interface_size);
    let now = crate::i18n::percent((state.zoom_now * 100.0).round() as u64);
    let short = match state.interface_size {
        InterfaceSize::Percent(n) => state.zoom_now * 100.0 + 0.5 < f32::from(n),
        InterfaceSize::Automatic => false,
    };
    let note = if short {
        tf("settings.size.no_room", "Now {size}, as large as the main window has room for", &[("size", &now)])
    } else {
        tf("settings.size.about", "How large the buttons and words are in your windows. Now {size}", &[("size", &now)])
    };
    let size = vec2(crate::studio::pill_switch_width(ui, &labels, &look), look.height + 2.0 * look.inset);
    let title = t("settings.size", "Interface size");
    let mut clicked = None;
    // Quick Help: each size says what the row says.
    let hints = vec![note.as_str(); labels.len()];
    if ui.available_width() - size.x - 16.0 >= 220.0 {
        row(ui, title, &note, size, |ui, place| {
            clicked = crate::studio::pill_switch(ui, "interface size", place.min, &labels, &hints, chosen, &look).1;
        });
    } else {
        row(ui, title, &note, egui::Vec2::ZERO, |_, _| {});
        let across = ui.available_width();
        // Keep all seven choices on one track by sharing the width to lose across their padding.
        let excess = (size.x - across).max(0.0);
        look.pad = (look.pad - excess / (2.0 * labels.len() as f32)).max(0.0);
        let (place, _) = ui.allocate_exact_size(vec2(across, size.y + 12.0), Sense::hover());
        clicked = crate::studio::pill_switch(ui, "interface size", place.min, &labels, &hints, chosen, &look).1;
    }
    if let Some(at) = clicked {
        state.interface_size = InterfaceSize::ALL[at];
        ui.ctx().request_repaint();
    }
}

/// The Copyright line card's insides: a slide with the line where it shows, beside the four keys
/// and the licence (under them when the page is narrow).
fn copyright(ui: &mut egui::Ui, state: &mut HomeState, show: &Show) {
    use crate::service::CopyrightShow as C;
    let width = ui.available_width();
    let choices = [C::FirstSlide, C::LastSlide, C::EverySlide, C::Never];
    let keys = [
        (
            t("settings.copyright.first", "First slide"),
            [true, false, false],
            t("quickhelp.copyright.first", "Show the copyright line on a song\u{2019}s first slide."),
        ),
        (
            t("settings.copyright.last", "Last slide"),
            [false, false, true],
            t("quickhelp.copyright.last", "Show the copyright line on a song\u{2019}s last slide."),
        ),
        (
            t("settings.copyright.every", "Every slide"),
            [true, true, true],
            t("quickhelp.copyright.every", "Show the copyright line on every slide of a song."),
        ),
        (
            t("settings.copyright.never", "Nowhere"),
            [false, false, false],
            t("quickhelp.copyright.never", "Never show the copyright line."),
        ),
    ]
    .map(|(name, marked, hint)| Pick {
        picture: Picture::Strip(marked),
        name: name.to_owned(),
        line: String::new(),
        hint: hint.to_owned(),
    });
    // The keys beside the slide while all four fit there with no word broken, else under it.
    let beside = width - 340.0 >= parts::row_width(ui, &keys).max(320.0);
    let slide = vec2(320.0f32.min(width), 320.0f32.min(width) * 9.0 / 16.0);
    let shown = |ui: &mut egui::Ui, state: &mut HomeState| {
        let chosen = choices.iter().position(|choice| *choice == state.copyright_show);
        if let (Some(at), _) = picks(ui, "copyright", &keys, chosen, 76.0) {
            state.copyright_show = choices[at];
        }
        licence(ui, state);
    };
    ui.add_space(4.0);
    if beside {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            sample_slide(ui, state, show, slide);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                shown(ui, state);
            });
        });
    } else {
        sample_slide(ui, state, show, slide);
        // 20 under the slide, as beside it; the keys bring 4 of their own.
        ui.add_space(16.0);
        shown(ui, state);
    }
    ui.add_space(10.0);
}

/// "Your church's CCLI licence" and its field, in the fixed-width face.
fn licence(ui: &mut egui::Ui, state: &mut HomeState) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.label(
            egui::RichText::new(t("settings.copyright.licence", "Your church\u{2019}s CCLI licence")).color(TEXT_DIM),
        );
        let (place, _) = ui.allocate_exact_size(vec2(130.0, 32.0), Sense::hover());
        ui.painter().rect_filled(place, RADIUS, PANEL);
        let field = ui.put(
            place.shrink2(vec2(10.0, 7.0)),
            egui::TextEdit::singleline(&mut state.ccli_licence)
                .frame(egui::Frame::NONE)
                .font(fixed(13.0))
                .text_color(TEXT)
                .margin(egui::Margin::ZERO),
        );
        let field = field.hint(t(
            "quickhelp.slides.licence",
            "Your church\u{2019}s CCLI licence number, shown in the copyright line.",
        ));
        if field.has_focus() {
            ui.painter().rect_stroke(place, RADIUS, Stroke::new(1.5, TEXT_FAINT), StrokeKind::Inside);
        }
    });
}

/// The small slide the copyright line is drawn on: the first song with its details filled in, its
/// first two lines, and its line at the foot as the screens show it (unless it shows nowhere).
fn sample_slide(ui: &mut egui::Ui, state: &HomeState, show: &Show, size: egui::Vec2) {
    let (place, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter().with_clip_rect(place);
    painter.rect_filled(place, RADIUS, egui::Color32::BLACK);
    let song = show.presentations().iter().find(|song| !song.copyright.is_empty()).or(show.presentations().first());
    let words: Vec<String> = song
        .and_then(|song| song.slides().next())
        .and_then(|(_, slide)| slide.texts().into_iter().next())
        .map(|(_, words)| words.lines().filter(|line| !line.trim().is_empty()).take(2).map(str::to_owned).collect())
        .unwrap_or_default();
    let lines: Vec<_> = words
        .iter()
        .map(|line| parts::one_line(ui, line, crate::studio::reading(15.0), TEXT, place.width() - 28.0))
        .collect();
    let height: f32 = lines.iter().map(|line| line.size().y).sum::<f32>() + 2.0 * lines.len().saturating_sub(1) as f32;
    let mut y = place.center().y - 6.0 - height / 2.0;
    for line in lines {
        let line_height = line.size().y;
        painter.galley(pos2(place.center().x - line.size().x / 2.0, y), line, TEXT);
        y += line_height + 2.0;
    }
    if state.copyright_show != crate::service::CopyrightShow::Never {
        let line = song
            .filter(|song| !song.copyright.is_empty())
            .map(|song| song.copyright.line(&song.title, state.ccli_licence.trim()))
            .unwrap_or_else(|| {
                t("settings.copyright.empty", "Fill in a song\u{2019}s details to see its line").to_owned()
            });
        let galley = parts::one_line(ui, &line, FontId::proportional(8.0), TEXT, place.width() - 20.0);
        let band = Rect::from_min_max(
            pos2(place.min.x + 10.0, place.max.y - 8.0 - galley.size().y - 4.0),
            pos2(place.max.x - 10.0, place.max.y - 8.0),
        );
        painter.rect_stroke(band, 4.0, Stroke::new(1.0, TEXT_FAINT), StrokeKind::Outside);
        painter.galley(pos2(band.center().x - galley.size().x / 2.0, band.min.y + 2.0), galley, TEXT);
    }
    response.hint(t(
        "settings.copyright.details",
        "A song's writer, publisher and CCLI song number are set with the Info icon in its header.",
    ));
}

/// The End of a song card's insides: a small slide with a song's last words and the main
/// theme's mark, beside the switch and what it does (under the slide when the page is narrow);
/// and under the switch the key that opens the mark's look, which is the theme's (`end_look`).
fn end_of_a_song(ui: &mut egui::Ui, state: &mut HomeState, show: &Show) {
    let width = ui.available_width();
    // A smaller slide than the copyright line's: two lines and the mark need no more, and the
    // page stays short.
    let slide = vec2(192.0, 108.0);
    let sample = |ui: &mut egui::Ui, state: &HomeState| {
        let (place, _) = ui.allocate_exact_size(slide, Sense::hover());
        let look = crate::end_look::look_of(state, state.theme_for_songs);
        crate::end_look::sample(ui, place, show, &look, state.end_mark);
    };
    let switch = |ui: &mut egui::Ui, state: &mut HomeState| {
        let size = on_off_size(ui);
        row_unlined(
            ui,
            t("settings.slides.end.line", "Mark the end of a song"),
            t(
                "settings.slides.end.note",
                "A mark under the words of a song\u{2019}s last slide as sung, on the audience screens",
            ),
            size,
            |ui, place| {
                let note = t(
                    "settings.slides.end.note",
                    "A mark under the words of a song\u{2019}s last slide as sung, on the audience screens",
                );
                if on_off(ui, place, ui.scope_id().with("end mark"), state.end_mark).hint(note).clicked() {
                    state.end_mark = !state.end_mark;
                }
            },
        );
        // Change how it looks…, and whose the look is: beside the key where there is room for
        // the sentence on one line there, else under it.
        let words = t("settings.slides.end.look", "Change how it looks\u{2026}");
        let main = state.theme_for_songs;
        let name = match (state.theme_ids.get(main), state.theme_names.get(main)) {
            (Some(id), Some(name)) => crate::theme_store::theme_name(*id, name).into_owned(),
            _ => String::new(),
        };
        let whose = tf(
            "settings.slides.end.look.note",
            "Its mark, size, colour and place belong to the theme ({theme}).",
            &[("theme", &name)],
        );
        let key = parts::key_size(ui, words);
        let room = ui.available_width();
        let font = FontId::proportional(12.5);
        let beside = crate::studio::widest(ui, &[whose.as_str()], &font) <= room - key.x - 10.0;
        let note_room = if beside { room - key.x - 10.0 } else { room };
        let note = parts::lines(ui, &whose, font, TEXT_FAINT, note_room, 18.0);
        let tall = if beside { key.y.max(note.size().y) } else { key.y + 6.0 + note.size().y };
        let (place, _) = ui.allocate_exact_size(vec2(room, tall), Sense::hover());
        let at = Rect::from_min_size(place.min, key);
        let hint = t("quickhelp.slides.end_look", "Choose the end mark\u{2019}s sign, size, colour and place.");
        if parts::key(ui, at, ui.scope_id().with("end look"), words, false).hint(hint).clicked() {
            crate::end_look::open(state, main, crate::end_look::Door::Settings);
        }
        let note_at = if beside {
            pos2(at.max.x + 10.0, at.center().y - note.size().y / 2.0)
        } else {
            pos2(place.min.x, at.max.y + 6.0)
        };
        ui.painter().galley(note_at, note, TEXT_FAINT);
    };
    ui.add_space(4.0);
    if width - 212.0 >= 320.0 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            sample(ui, state);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                switch(ui, state);
            });
        });
    } else {
        sample(ui, state);
        ui.add_space(8.0);
        switch(ui, state);
    }
    ui.add_space(10.0);
}

/// The Between slides keys: Cut, Dissolve and Fade, each with a picture of how it looks, and More…
/// for every other kind, its time and direction (the dock's sheet).
fn transitions(ui: &mut egui::Ui, state: &mut HomeState) {
    use sp_model::TransitionKind as K;
    let now = state.transition;
    let three = [K::Cut, K::Dissolve, K::Fade];
    let other = !three.contains(&now.kind);
    let time = |look: sp_model::Transition| crate::i18n::seconds(f64::from(look.seconds));
    let mut keys: Vec<Pick> = three
        .iter()
        .map(|kind| Pick {
            picture: Picture::Transition(Some(*kind)),
            name: crate::studio::transition_name(*kind).to_owned(),
            line: if *kind == K::Cut {
                t("settings.transition.cut", "At once").to_owned()
            } else if *kind == now.kind {
                time(now)
            } else {
                String::new()
            },
            hint: t("quickhelp.transition.pick", "Change slides this way.").to_owned(),
        })
        .collect();
    keys.push(if other {
        Pick {
            picture: Picture::Transition(None),
            name: crate::studio::transition_name(now.kind).to_owned(),
            line: time(now),
            hint: t("quickhelp.transition.sheet", "Every kind of change between slides, with its time and direction.")
                .to_owned(),
        }
    } else {
        Pick {
            picture: Picture::Transition(None),
            name: t("settings.transition.more", "More\u{2026}").to_owned(),
            line: t("settings.transition.more.about", "Every kind, its time and direction").to_owned(),
            hint: t("quickhelp.transition.sheet", "Every kind of change between slides, with its time and direction.")
                .to_owned(),
        }
    });
    let chosen = three.iter().position(|kind| *kind == now.kind).or(Some(3));
    let (clicked, responses) = picks(ui, "transition", &keys, chosen, 76.0);
    if let Some(at) = clicked.filter(|at| *at < 3)
        && three[at] != now.kind
    {
        // A newly chosen kind keeps the direction and takes its usual time, as the sheet does.
        state.transition = sp_model::Transition { direction: now.direction, ..sp_model::Transition::of(three[at]) };
    }
    if let Some(more) = responses.get(3) {
        egui::Popup::from_toggle_button_response(more)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| crate::studio::transition_picker(ui, &mut state.transition, "settings"));
    }
}

/// Settings › Language: the words of SoftPresenter itself. The computer's language first (named in
/// that language), then each language written in itself. A choice shows at once, in this window
/// and every other.
fn language_page(ui: &mut egui::Ui) {
    use crate::i18n::Choice;
    card(
        ui,
        t("settings.language", "Language"),
        t("settings.language.about", "The words of SoftPresenter itself: buttons, menus and messages. Changes at once"),
        None,
        |ui| {
            let keys: Vec<Pick> = Choice::ALL
                .iter()
                .map(|choice| match choice {
                    Choice::Computer => Pick {
                        picture: Picture::Computer,
                        name: t("settings.language.this_computer", "This computer\u{2019}s").to_owned(),
                        line: crate::i18n::computer().unwrap_or(crate::i18n::Language::English).own_name().to_owned(),
                        hint: t("quickhelp.language.computer", "Use the language this computer is set to.").to_owned(),
                    },
                    Choice::Is(language) => Pick {
                        picture: Picture::Flag(*language),
                        name: language.own_name().to_owned(),
                        line: String::new(),
                        hint: t("quickhelp.language.pick", "SoftPresenter\u{2019}s own words in this language.")
                            .to_owned(),
                    },
                })
                .collect();
            let now = crate::i18n::choice();
            let chosen = Choice::ALL.iter().position(|choice| *choice == now);
            if let (Some(at), _) = picks(ui, "language", &keys, chosen, 76.0) {
                crate::i18n::set_choice(Choice::ALL[at]);
            }
            note(
                ui,
                t(
                    "settings.language.not_this",
                    "Songs and Bibles keep their own languages: Set up SoftPresenter \u{203a} Languages. The Bible page has its own reading language (\u{410}\u{430}).",
                ),
            );
        },
    );
}

/// Settings › Keys, top to bottom: the switch for the keys on the buttons; Running the show,
/// what each key that runs the show does (`keys_card`); and Always the same, a line for each
/// key that can't be changed, from the list the list of keys (`?`) is made from, and for each
/// of the menus' shortcuts after them, each group under its name (`fixed_groups`).
fn keys_page(ui: &mut egui::Ui, state: &mut HomeState) {
    card(
        ui,
        t("settings.keys.buttons.title", "On the buttons"),
        t("settings.keys.buttons.about", "Key tags"),
        None,
        |ui| {
            let size = on_off_size(ui);
            let label = t("keys.show_on_buttons", "Show keys on buttons");
            let about = t("settings.keys.buttons.note", "A small tag beside each button with its key");
            row(ui, label, about, size, |ui, place| {
                let switch = on_off(ui, place, ui.scope_id().with("keys on buttons"), state.keys_on_buttons);
                if switch.hint(about).clicked() {
                    state.keys_on_buttons = !state.keys_on_buttons;
                }
            });
        },
    );
    keys_card::keys_card(ui, state);
    let groups = fixed_groups();
    // Testing aid: SOFTPRESENTER_CAPTURE_PREFERENCES=keys-fixed opens Keys scrolled on to Always
    // the same, which is under the table of keys, to see it in a capture.
    if crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_PREFERENCES").as_deref() == Some("keys-fixed") {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    // Every key opens the list of keys (`?`), in the operator's window.
    let every = t("settings.keys.fixed.every", "Every key");
    if parts::card_with_key(
        ui,
        t("settings.keys.fixed.title", "Always the same"),
        t("settings.keys.fixed.about", "Fixed keys \u{b7} press ? anywhere for the whole list"),
        Some(every),
        |ui| {
            for (at, (name, lines)) in groups.iter().enumerate() {
                parts::group_caption(ui, name, at == 0);
                for (what, keys) in lines {
                    fixed_line(ui, what, keys);
                }
            }
            ui.add_space(6.0);
        },
    ) {
        state.key_sheet = true;
    }
}

/// A line of Always the same: what its keys do, and the keys.
type FixedLine = (String, Vec<String>);

/// Always the same's lines in their groups, each under its name: the fixed keys in the groups
/// the list of keys (`?`) has them in, under the list's own names for them, so that "Move",
/// "Choose" and "Close" say where they work (under Menus and windows) and don't read as keys
/// for everywhere; then the menus' shortcuts, each menu's under the menu's own name.
fn fixed_groups() -> Vec<(String, Vec<FixedLine>)> {
    let mut groups: Vec<(String, Vec<FixedLine>)> = crate::keys::fixed_keys()
        .into_iter()
        .map(|(group, rows)| {
            (crate::keys::group_title(group).to_owned(), rows.into_iter().map(|(keys, what)| (what, keys)).collect())
        })
        .collect();
    let mut menu_before = None;
    for (menu, command, key) in crate::menubar::shortcuts() {
        if menu_before != Some(menu) {
            groups.push((menu.to_owned(), Vec::new()));
            menu_before = Some(menu);
        }
        if let Some((_, lines)) = groups.last_mut() {
            lines.push((command.trim_end_matches('\u{2026}').to_owned(), vec![key]));
        }
    }
    groups
}

/// A line of Always the same, as the design draws it: a line across its top, what the keys do
/// at the left, and each key as a cap of its own at the right, the last ending at the card's
/// edge. Keys that would take more than their share of the width go on to another line of
/// caps, and what they do wraps in the room they leave; a cap's own words never break.
fn fixed_line(ui: &mut egui::Ui, what: &str, keys: &[String]) {
    const CAP: f32 = 24.0;
    const BETWEEN: f32 = 6.0;
    let width = ui.available_width();
    let caps: Vec<std::sync::Arc<egui::Galley>> =
        keys.iter().map(|key| ui.painter().layout_no_wrap(key.clone(), fixed_semibold(11.0), TEXT)).collect();
    let wide = |cap: &egui::Galley| (cap.size().x + 14.0).max(26.0);
    // The caps in lines of at most their share of the width, a line taking as many as fit.
    let share = (width * 0.45).max(150.0);
    let mut cap_lines: Vec<(Vec<usize>, f32)> = Vec::new();
    for (at, cap) in caps.iter().enumerate() {
        let cap_wide = wide(cap);
        match cap_lines.last_mut() {
            Some((line, taken)) if *taken + BETWEEN + cap_wide <= share => {
                line.push(at);
                *taken += BETWEEN + cap_wide;
            }
            _ => cap_lines.push((vec![at], cap_wide)),
        }
    }
    let caps_wide = cap_lines.iter().map(|(_, taken)| *taken).fold(0.0, f32::max);
    let caps_tall = cap_lines.len() as f32 * CAP + cap_lines.len().saturating_sub(1) as f32 * 4.0;
    let label = parts::lines(ui, what, semibold(13.0), TEXT, (width - caps_wide - 16.0).max(80.0), 18.0);
    let inner = label.size().y.max(caps_tall);
    let (place, _) = ui.allocate_exact_size(vec2(width, inner + 24.0), Sense::hover());
    let painter = ui.painter();
    painter.hline(place.x_range(), place.min.y + 0.5, Stroke::new(1.0, crate::studio::LINE));
    painter.galley(pos2(place.min.x, place.center().y - label.size().y / 2.0), label, TEXT);
    let mut top = place.center().y - caps_tall / 2.0;
    for (line, taken) in &cap_lines {
        let mut left = place.max.x - taken;
        for at in line {
            let cap = &caps[*at];
            let block = Rect::from_min_size(pos2(left, top), vec2(wide(cap), CAP));
            painter.rect_filled(block, 6.0, crate::studio::SELECTED);
            painter.galley(block.center() - cap.size() / 2.0, cap.clone(), TEXT);
            left = block.max.x + BETWEEN;
        }
        top += CAP + 4.0;
    }
}

/// A group as Settings writes it: the fuller of its names ("Verse 1" for the group that
/// "verse" names too), with a capital.
pub(super) fn group_shown(names: &[&str]) -> String {
    let name = names.iter().find(|name| name.contains(' ')).or(names.first()).copied().unwrap_or("");
    let mut shown = name.to_owned();
    if let Some(first) = shown.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    shown
}

/// Settings › Command line: the `sp` command, which controls the running app from a terminal or a
/// script. Its row says where sp stands (read again each time the page comes into view, and after
/// each click) and offers what fits: Install, Use This Copy when sp opens another copy, Remove
/// once it is there (quiet while sp is where it should be), and nothing when the Linux package
/// put it in (the package removes it); under the row, what the last click did.
fn command_line_page(ui: &mut egui::Ui, state: &mut HomeState) {
    use crate::cli_install::{Status, Tone};
    let card_state = &mut state.command_line;
    // Not drawn in the pass before: the page has just come into view (chosen, or the window
    // opened again), so it reads afresh and forgets what it said.
    let pass = ui.ctx().cumulative_pass_nr();
    if card_state.drawn.is_none_or(|last| pass != last && pass != last + 1) {
        card_state.status = None;
        card_state.said = None;
    }
    card_state.drawn = Some(pass);
    let status = card_state.status.get_or_insert_with(crate::cli_install::status).clone();
    let (install, removable) = match &status {
        Status::Missing => (Some(t("settings.cli.install", "Install")), false),
        Status::Here { findable: true, .. } => (None, true),
        Status::Here { findable: false, .. } => (Some(t("settings.cli.install", "Install")), true),
        Status::Elsewhere { .. } | Status::Gone { .. } => (Some(t("settings.cli.use_this", "Use This Copy")), true),
        Status::Packaged { .. } => (None, false),
    };
    // Remove is quiet while sp is where it should be: there is nothing to put right.
    let quiet_remove = matches!(status, Status::Here { findable: true, .. });
    let (_, words) = crate::cli_install::status_words(&status, cfg!(windows));
    let remove_words = t("settings.cli.remove", "Remove");
    let install_size = install.map(|words| parts::key_size(ui, words));
    let remove_size = removable.then(|| parts::key_size(ui, remove_words));
    let size = vec2(
        install_size.map_or(0.0, |size| size.x)
            + remove_size.map_or(0.0, |size| size.x)
            + if install_size.is_some() && remove_size.is_some() { 8.0 } else { 0.0 },
        30.0,
    );
    let mut clicked_install = false;
    let mut clicked_remove = false;
    card(
        ui,
        t("settings.cli", "Command line"),
        t("settings.cli.about", "The sp command controls SoftPresenter from a terminal or a script."),
        None,
        |ui| {
            row(ui, t("settings.cli.sp", "The sp command"), &words, size, |ui, place| {
                let mut x = place.min.x;
                if let (Some(words), Some(wide)) = (install, install_size) {
                    let rect = Rect::from_min_size(pos2(x, place.min.y), wide);
                    let hint = t("settings.cli.install.hint", "Puts sp (and softpresenter) where a terminal finds it");
                    clicked_install =
                        parts::key(ui, rect, ui.scope_id().with("install sp"), words, false).hint(hint).clicked();
                    x += wide.x + 8.0;
                }
                if let Some(wide) = remove_size {
                    let rect = Rect::from_min_size(pos2(x, place.min.y), wide);
                    let hint = t(
                        "settings.cli.remove.hint",
                        "Takes sp and softpresenter away again, with anything SoftPresenter added for them",
                    );
                    clicked_remove = parts::key(ui, rect, ui.scope_id().with("remove sp"), remove_words, quiet_remove)
                        .hint(hint)
                        .clicked();
                }
            });
            // What the last click did, under the row; a light for what needs a hand.
            if let Some((tone, said)) = state.command_line.said.clone() {
                match tone {
                    Tone::Care | Tone::Trouble => parts::said_line(ui, Some((tone, &said)), ""),
                    _ => parts::note(ui, &said),
                }
            }
        },
    );
    let card_state = &mut state.command_line;
    if clicked_install {
        card_state.said = Some(match crate::cli_install::install() {
            Ok(done) => (
                if done.add_folder { Tone::Care } else { Tone::Good },
                crate::cli_install::installed_words(&done, cfg!(windows)),
            ),
            Err(problem) => (Tone::Trouble, problem),
        });
        card_state.status = Some(crate::cli_install::status());
    }
    if clicked_remove {
        card_state.said = Some(match crate::cli_install::remove() {
            Ok(done) => (Tone::Plain, crate::cli_install::removed_words(&done)),
            Err(problem) => (Tone::Trouble, problem),
        });
        card_state.status = Some(crate::cli_install::status());
    }
}

/// Settings › Song files: first, finding the songs already on this computer (`find_card`); then
/// that songs are plain files that can be changed outside the app, reading them again, and what
/// happens when one was.
fn song_files_page(ui: &mut egui::Ui, state: &mut HomeState) {
    find_card::find_card(ui, &mut state.find_songs);
    card(
        ui,
        t("settings.song_files.title", "Song files"),
        t("settings.song_files.about", "Songs are plain files that can be changed outside the app"),
        None,
        |ui| {
            let reload = t("settings.song_files.reload", "Reload songs");
            let size = parts::key_size(ui, reload);
            let note = t("settings.song_files.reload.hint", "Brings in songs and themes changed outside the app");
            row(ui, t("settings.song_files.again", "Read them again"), note, size, |ui, place| {
                if parts::key(ui, place, ui.scope_id().with("reload songs"), reload, false).hint(note).clicked() {
                    state.menu_asked = Some(crate::menubar::Action::ReloadSongs);
                }
            });
            row(
                ui,
                t("settings.song_files.changed", "When a song was changed elsewhere"),
                t(
                    "settings.song_files.changed.about",
                    "It comes in by itself; one in use waits for Reload or Keep mine",
                ),
                vec2(0.0, 30.0),
                |_, _| {},
            );
        },
    );
}

/// What a key of About's first card opens.
#[derive(Clone, Copy)]
enum AboutKey {
    Page(Page),
    Ask,
    SetUp,
}

/// Settings › About: the version, updates (and under them, in a pre-release, a row saying so),
/// what's new (the What's new window, over this one: `whats_new.rs`), the guide, Report or
/// Request (the Report a Problem or Ask for Something window, over this one: `report_request`),
/// the first-start setup again and the licences, each a row with its key; then the anonymous
/// reports' card.
fn about_page(ui: &mut egui::Ui, state: &mut HomeState) {
    let version = tf(
        "settings.about.version",
        "Version {version} \u{b7} free and open source, GPL-3.0-or-later",
        &[("version", crate::updates::VERSION)],
    );
    let mut opened = None;
    card(ui, "SoftPresenter", &version, None, |ui| {
        crate::updates::row(ui, state);
        // The daily check, a public copy's (a development build's updater has its own times).
        if crate::updates::DEV_VERSION.is_none() {
            let note = t(
                "settings.updates.daily.about",
                "SoftPresenter looks for a newer version by itself, never while anything is on the screens. It sends only its version.",
            );
            row(ui, t("settings.updates.daily", "Check once a day"), note, on_off_size(ui), |ui, place| {
                if on_off(ui, place, ui.scope_id().with("updates daily"), state.updates_daily).hint(note).clicked() {
                    state.updates_daily = !state.updates_daily;
                }
            });
        }
        crate::safety_copy::window::rows(ui, state);
        start_at_login_row(ui, state);
        // A pre-release says so under Updates, as the setup's first step does.
        if let Some((heading, about)) = crate::updates::pre_release_words(crate::updates::VERSION) {
            let updates = t("settings.about.prerelease.updates", "Check Now, above, tells you when one is out.");
            row(ui, &heading, &format!("{about} {updates}"), vec2(0.0, 30.0), |_, _| {});
        }
        for (label, key, note, page) in [
            (
                t("settings.about.whats_new.label", "What\u{2019}s new"),
                t("settings.about.whats_new", "What\u{2019}s new"),
                t("settings.about.whats_new.about", "The changes in this version"),
                None,
            ),
            (
                t("settings.about.help", "Help"),
                t("settings.about.guide", "Open the guide"),
                t("settings.about.guide.about", "How to set up the screens, run a service and more, on the web"),
                Some(AboutKey::Page(Page::Guide)),
            ),
            (
                t("settings.about.ask.label", "Something wrong, or an idea?"),
                t("settings.about.ask", "Report or Request\u{2026}"),
                t(
                    "settings.about.ask.about",
                    "Tell us what isn\u{2019}t working or what you\u{2019}d like, with this computer\u{2019}s details if you choose",
                ),
                Some(AboutKey::Ask),
            ),
            (
                t("settings.about.setup.label", "First-time setup"),
                t("settings.set_up", "Set up SoftPresenter\u{2026}"),
                // A Mac has it in the Help menu too; Windows and Linux have no menu bar.
                if cfg!(target_os = "macos") {
                    t(
                        "settings.about.setup.about",
                        "Go through the setup again; your answers are filled in. Also in the Help menu",
                    )
                } else {
                    t("settings.about.setup.about.other", "Go through the setup again; your answers are filled in")
                },
                Some(AboutKey::SetUp),
            ),
            (
                t("settings.about.licences.label", "Licences"),
                t("settings.about.licences", "Licences\u{2026}"),
                t("settings.about.licences.about", "SoftPresenter\u{2019}s and those of the parts it carries"),
                Some(AboutKey::Page(Page::Licences)),
            ),
        ] {
            let size = parts::key_size(ui, key);
            row(ui, label, note, size, |ui, place| {
                if parts::key(ui, place, ui.scope_id().with(("about", key)), key, false).hint(note).clicked() {
                    opened = Some(page);
                }
            });
        }
    });
    // A web page, the window for a report or a request, the setup (which opens over the home
    // window, so Settings steps aside), or (with none) the What's new window on the version
    // running.
    match opened {
        Some(Some(AboutKey::Page(page))) => open_page(state, page),
        Some(Some(AboutKey::Ask)) => state.report_request.open(None),
        Some(Some(AboutKey::SetUp)) => {
            state.close_settings();
            state.menu_asked = Some(crate::menubar::Action::SetUp);
        }
        Some(None) => crate::whats_new::open_over_about(state),
        None => {}
    }
    crate::reports::ui::settings_card(ui, state);
}

/// Settings › About's Start when this computer starts (`start_at_login`): on or off as the
/// system has it, read again every few seconds while the page shows (not every frame), and
/// changed on the system at once with a click. A copy that may not change it (a test copy, or
/// one not installed) shows the row faint, with why.
fn start_at_login_row(ui: &mut egui::Ui, state: &mut HomeState) {
    use crate::start_at_login;
    let label = t("settings.start_at_login", "Start when this computer starts");
    let id = ui.scope_id().with("start at login");
    if let Some(why) = start_at_login::refusal() {
        let why = why.words();
        parts::row_greyed(ui, label, why, on_off_size(ui), |ui, place| {
            let off = t("settings.off", "Off");
            flat_button(ui, place, id, off, FontId::proportional(12.5), Flat::Plain, false).greyed(why);
        });
        return;
    }
    let read = || start_at_login::is_on().unwrap_or(false);
    let stale = state.start_at_login.as_ref().is_none_or(|(at, _, _)| at.elapsed().as_secs() >= 3);
    if stale {
        let failed = state.start_at_login.take().and_then(|(_, _, failed)| failed);
        state.start_at_login = Some((std::time::Instant::now(), read(), failed));
    }
    // It may be changed on the system, beside this window: looked at again while the row shows.
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(3));
    let (on, failed) = state.start_at_login.as_ref().map_or((false, None), |(_, on, failed)| (*on, failed.clone()));
    let about =
        t("settings.start_at_login.about", "SoftPresenter opens by itself when someone signs in to this computer.");
    let note = failed.map_or_else(
        || about.to_owned(),
        |why| tf("settings.start_at_login.failed", "Not changed: {why}", &[("why", &why)]),
    );
    row(ui, label, &note, on_off_size(ui), |ui, place| {
        if on_off(ui, place, id, on).hint(about).clicked() {
            let changed = start_at_login::set(!on);
            let now = changed.as_ref().map_or_else(|_| read(), |now| *now);
            state.start_at_login = Some((std::time::Instant::now(), now, changed.err()));
            ui.ctx().request_repaint();
        }
    });
}

/// Settings › Groups: each group's colour, name, the key that jumps to it and how many slides of
/// the library use it, in a card with a heading over each column, laid out as the design's grid.
fn groups_page(ui: &mut egui::Ui, state: &mut HomeState, show: &Show) {
    let uses = group_uses(state, show);
    card(
        ui,
        t("settings.pane.groups", "Groups"),
        t("settings.groups.about", "A song\u{2019}s parts: their names, colours and jump keys"),
        None,
        |ui| {
            // The design's columns: the colour (26), the name (1.4 shares), the key (54), Used on
            // (1 share) and its last (30, for deleting a group, which the app's fixed groups
            // don't have), 12 apart.
            const BETWEEN: f32 = 12.0;
            let width = ui.available_width();
            let shares = (width - 26.0 - 54.0 - 30.0 - 4.0 * BETWEEN).max(0.0) / 2.4;
            let name_left = 26.0 + BETWEEN;
            let key_left = name_left + 1.4 * shares + BETWEEN;
            let used_left = key_left + 54.0 + BETWEEN;
            let caps = |ui: &egui::Ui, words: &str, font: FontId, ink| {
                parts::words(ui, &words.to_uppercase(), font, ink, 0.575, f32::INFINITY)
            };
            let top = ui.cursor().min;
            ui.painter().hline(top.x..=top.x + width, top.y + 0.5, egui::Stroke::new(1.0, crate::studio::LINE));
            let (head, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
            for (left, words) in [
                (name_left, t("settings.groups.name", "Name")),
                (key_left, t("settings.groups.key", "Key")),
                (used_left, t("settings.groups.used", "Used on")),
            ] {
                let heading = caps(ui, words, fixed_semibold(11.5), TEXT_DIM);
                ui.painter().galley(pos2(head.min.x + left, head.min.y + 12.0), heading, TEXT_DIM);
            }
            for ((key, names), used) in sp_model::GROUP_KEYS.iter().zip(uses.iter()) {
                let name = names.iter().find(|name| name.contains(' ')).or(names.first()).copied().unwrap_or("");
                let shown = group_shown(names);
                let (place, _) = ui.allocate_exact_size(vec2(width, 38.0), Sense::hover());
                let painter = ui.painter();
                let middle = place.center().y;
                let swatch = Rect::from_min_size(pos2(place.min.x, middle - 13.0), vec2(26.0, 26.0));
                painter.rect_filled(swatch, 6.0, super::color32(sp_model::group_color(name)));
                painter.rect_stroke(swatch, 6.0, Stroke::new(1.0, crate::studio::LINE), StrokeKind::Outside);
                painter.text(
                    pos2(place.min.x + name_left, middle),
                    Align2::LEFT_CENTER,
                    shown,
                    FontId::proportional(13.0),
                    TEXT,
                );
                // The key, as a key cap in the lighter grey of what is on.
                let cap = Rect::from_min_size(pos2(place.min.x + key_left, middle - 12.0), vec2(54.0, 24.0));
                painter.rect_filled(cap, 6.0, crate::studio::SELECTED);
                let letter = key.to_ascii_uppercase().to_string();
                painter.text(cap.center(), Align2::CENTER_CENTER, letter, fixed_semibold(11.0), TEXT);
                let words = match *used {
                    0 => t("settings.groups.not_used", "Not used").to_owned(),
                    n => tn("settings.groups.slides", n as u64, "{n} slide", "{n} slides", &[]),
                };
                let readout = caps(ui, &words, fixed(11.5), TEXT_FAINT);
                ui.painter().galley(
                    pos2(place.min.x + used_left, middle - readout.size().y / 2.0),
                    readout,
                    TEXT_FAINT,
                );
            }
            ui.add_space(12.0);
        },
    );
}

/// How many slides use each group a key jumps to (`GROUP_KEYS`, in order, under any of its
/// names), across the songs the library lists (not the ones it hides or has taken out). Worked out
/// again only when the songs change, never on every frame.
fn group_uses(state: &mut HomeState, show: &Show) -> std::sync::Arc<Vec<usize>> {
    let epoch = state.lists.songs.epoch();
    if let Some(kept) = state.lists.group_uses.get(|made_in| *made_in == epoch) {
        return kept;
    }
    let hidden = state.hidden_slots();
    let mut uses = vec![0; sp_model::GROUP_KEYS.len()];
    for (at, song) in show.presentations().iter().enumerate() {
        if hidden.contains(&at) || state.removed_songs.contains(&at) {
            continue;
        }
        for group in &song.groups {
            let name = group.name.trim().to_lowercase();
            if let Some(key) = sp_model::GROUP_KEYS.iter().position(|(_, names)| names.contains(&name.as_str())) {
                uses[key] += group.slides.len();
            }
        }
    }
    state.lists.group_uses.keep(epoch, uses)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::GAP;

    #[test]
    fn every_page_is_in_one_group_and_can_be_asked_for_by_name() {
        let all: Vec<Pane> = Pane::all().collect();
        assert_eq!(all.len(), 13);
        for (at, pane) in all.iter().enumerate() {
            assert!(!all[at + 1..].contains(pane), "{pane:?} is listed twice");
            assert_eq!(Pane::named(pane.words().1), Some(*pane));
        }
        // The names a capture run (or a script) used before the regrouping still find a page.
        assert_eq!(Pane::named("general"), Some(Pane::Slides));
        assert_eq!(Pane::named("key-mappings"), Some(Pane::Keys));
        assert_eq!(Pane::named("Remote Control"), Some(Pane::PhoneRemote));
        assert_eq!(Pane::named("phone_screens"), Some(Pane::PhoneScreens));
        assert_eq!(Pane::named("mcp"), Some(Pane::AiAssistants));
        assert_eq!(Pane::named("nothing"), None);
        assert_eq!(Pane::default(), Pane::Screens, "Settings opens on Screens, as the design's does");
    }

    /// Clicks the words `name` where a frame of Settings drew them. False when they weren't drawn.
    pub(super) fn click(ctx: &egui::Context, state: &mut HomeState, show: &Show, name: &str) -> bool {
        click_where(ctx, state, show, name, false)
    }

    /// As [`click`], on the last place the words were drawn (the page's, not the list's).
    pub(super) fn click_last(ctx: &egui::Context, state: &mut HomeState, show: &Show, name: &str) -> bool {
        click_where(ctx, state, show, name, true)
    }

    fn click_where(ctx: &egui::Context, state: &mut HomeState, show: &Show, name: &str, last: bool) -> bool {
        use egui::{Event, Modifiers};
        let mut at = None;
        for round in 0..2 {
            let output = crate::studio::tests::drawn(ctx, vec![], |ui| settings_ui(ui, state, show));
            if round == 1 {
                at = if last {
                    crate::studio::tests::place_on_top(&output, name)
                } else {
                    crate::studio::tests::place_of(&output, name)
                };
            }
            output.drop_without_applying_deltas();
        }
        let Some(at) = at else { return false };
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for events in [vec![Event::PointerMoved(at), press(true)], vec![press(false)]] {
            crate::studio::tests::drawn(ctx, events, |ui| settings_ui(ui, state, show)).drop_without_applying_deltas();
        }
        true
    }

    #[test]
    fn slides_sets_the_copyright_line_the_transition_and_the_view() {
        use crate::service::CopyrightShow;
        use sp_model::TransitionKind as K;
        let ctx = crate::studio::tests::styled();
        let show = Show::new(Vec::new());
        let mut state = HomeState { preferences_pane: Pane::Slides, ..HomeState::default() };
        for (name, want) in [
            ("Every slide", CopyrightShow::EverySlide),
            ("Last slide", CopyrightShow::LastSlide),
            ("First slide", CopyrightShow::FirstSlide),
            ("Nowhere", CopyrightShow::Never),
        ] {
            assert!(click(&ctx, &mut state, &show, name), "{name}");
            assert_eq!(state.copyright_show, want, "{name}");
        }
        // With no song's details filled in, the slide says how to see a line.
        state.copyright_show = CopyrightShow::FirstSlide;
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
        assert!(crate::studio::tests::place_of(&drawn, "Fill in a song\u{2019}s details to see its line").is_some());
        drawn.drop_without_applying_deltas();
        assert!(click(&ctx, &mut state, &show, "Cut"));
        assert_eq!(state.transition.kind, K::Cut);
        assert!(click(&ctx, &mut state, &show, "Fade"));
        assert_eq!(state.transition, sp_model::Transition::of(K::Fade), "a new kind takes its usual time");
        // The page's last On/Off: the End of a song card's is above it.
        let (continuous, end_mark) = (state.continuous, state.end_mark);
        let words = if continuous { "On" } else { "Off" };
        assert!(click_last(&ctx, &mut state, &show, words));
        assert_eq!(state.continuous, !continuous, "Carry on to the next item switches Continuous");
        assert_eq!(state.end_mark, end_mark, "and nothing else");
        // In your window is under the fold of this 800-point frame since the End of a song
        // card came in above it: scrolled to, as the Interface size row's link does.
        state.show_interface_size = true;
        for _ in 0..60 {
            // The page glides there over some frames.
            crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show))
                .drop_without_applying_deltas();
        }
        assert!(click(&ctx, &mut state, &show, "Table"));
        assert_eq!(state.slide_view, crate::home::SlideView::Table);
        assert!(click(&ctx, &mut state, &show, "Words only"));
        assert_eq!(state.slide_view, crate::home::SlideView::Easy);
    }

    #[test]
    fn slides_opens_the_main_themes_end_mark_and_draws_its_mark_on_the_card() {
        use sp_model::{EndLook, EndMark, Theme};
        let ctx = crate::studio::tests::styled();
        let song = sp_model::parse_song_text("Song", "One\nTwo\n");
        let show = Show::new(vec![std::sync::Arc::new(song)]);
        let builtin = Theme::builtin();
        let evening = sp_model::Uuid::from_u128(7);
        let mut state = HomeState {
            preferences_open: true,
            preferences_pane: Pane::Slides,
            theme_ids: vec![builtin.id, evening],
            theme_names: vec![builtin.name.clone(), "Evening".to_owned()],
            theme_end_looks: vec![EndLook::default(), EndLook { mark: EndMark::Dash, ..EndLook::default() }],
            theme_for_songs: 1,
            end_mark: true,
            ..HomeState::default()
        };
        // The card's small slide draws the main theme's mark, and its note names that theme.
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
        let has = |words: &str| crate::studio::tests::place_of(&drawn, words).is_some();
        assert!(has(&EndMark::Dash.text()) && !has(&EndMark::Star.text()));
        assert!(has("Its mark, size, colour and place belong to the theme (Evening)."));
        drawn.drop_without_applying_deltas();
        // Its key opens the window for the main theme.
        assert!(click(&ctx, &mut state, &show, "Change how it looks\u{2026}"));
        let open = state.end_look.expect("the window is open");
        assert_eq!((open.theme, open.door), (evening, crate::end_look::Door::Settings));
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
        assert!(crate::studio::tests::place_of(&drawn, "The end of a song \u{b7} Evening").is_some());
        drawn.drop_without_applying_deltas();
    }

    #[test]
    fn slides_turns_the_end_mark_on_and_off() {
        let ctx = crate::studio::tests::styled();
        let song = sp_model::parse_song_text("Song", "One\nTwo\n\nThree\nFour\nThe last line\n");
        let show = Show::new(vec![std::sync::Arc::new(song)]);
        let mut state = HomeState { preferences_pane: Pane::Slides, ..HomeState::default() };
        assert!(!state.end_mark, "off until asked for");
        let mark = "*\u{a0}\u{a0}\u{a0}\u{a0}*\u{a0}\u{a0}\u{a0}\u{a0}*";
        let page = |state: &mut HomeState| {
            let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, state, &show));
            let place = |words: &str| crate::studio::tests::place_of(&drawn, words);
            let places = (
                ["Copyright line", "End of a song", "Between slides", "Mark the end of a song", "The last line"]
                    .map(|words| place(words).unwrap_or_else(|| panic!("{words}"))),
                place(mark),
                place("Four"),
                place("Three"),
            );
            drawn.drop_without_applying_deltas();
            places
        };
        let ([copyright, card, between, line, last], no_mark, above, third_last) = page(&mut state);
        // The card is between Copyright line and Between slides, and says what it is.
        assert!(copyright.y < card.y && card.y < between.y, "{copyright:?} {card:?} {between:?}");
        assert!(card.y < line.y && line.y < between.y);
        // Its slide shows the song's last slide's last two lines, and no mark while it is off.
        assert!(above.is_some() && third_last.is_none() && no_mark.is_none());
        // The card's key is the page's first On/Off.
        assert!(click(&ctx, &mut state, &show, "Off"));
        assert!(state.end_mark, "on");
        assert!(!state.continuous, "Carry on to the next item is another switch");
        let ([.., line_on, last_on], mark_on, ..) = page(&mut state);
        let mark_on = mark_on.expect("the mark is drawn on the small slide");
        // Under the words, centred as they are; nothing moved or changed size for it.
        assert!(mark_on.y > last_on.y && (mark_on.x - last_on.x).abs() < 1.0, "{mark_on:?} under {last_on:?}");
        assert_eq!((last_on, line_on), (last, line), "the words and the line stay where they were");
        assert!(click(&ctx, &mut state, &show, "On"));
        assert!(!state.end_mark, "off again");
        let ([.., line_off, last_off], mark_off, ..) = page(&mut state);
        assert!(mark_off.is_none());
        assert_eq!((last_off, line_off), (last, line));
        // The sample is the first song's last slide as sung, with its translation's last
        // line, the mark under that: a deck in front of the song, and the song's blank and
        // disabled slides after its last words, are passed over.
        let mut deck = sp_model::parse_song_text("Sermon", "Point one\n");
        deck.groups[0].slides[0].objects[0].role = None;
        let mut song = sp_model::parse_song_text("Song", "One\n\nMorning\nlight\n--\nRanok\nsvitlo\n\nLeft out\n");
        song.groups[0].slides[2].enabled = false;
        song.groups[0].slides.push(sp_model::Slide::new(Vec::new()));
        let show = Show::new(vec![std::sync::Arc::new(deck), std::sync::Arc::new(song)]);
        state.end_mark = true;
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
        let place = |words: &str| crate::studio::tests::place_of(&drawn, words);
        let [light, translated] = ["light", "svitlo"].map(|words| place(words).expect(words));
        // A mark under each language, as a theme has it unless it chose the last words only: the
        // words' between the two languages, the translation's under it.
        let mut stars: Vec<f32> =
            words_drawn(&drawn).into_iter().filter(|(words, _)| words == mark).map(|(_, at)| at.center().y).collect();
        stars.sort_by(f32::total_cmp);
        assert_eq!(stars.len(), 2, "{stars:?}");
        assert!(
            light.y < stars[0] && stars[0] < translated.y && translated.y < stars[1],
            "{light:?} {stars:?} {translated:?}"
        );
        for absent in ["Left out", "One", "Ranok"] {
            assert!(place(absent).is_none(), "{absent}");
        }
        drawn.drop_without_applying_deltas();
        // Saved with the other choices, and off in a file from before it.
        state.end_mark = true;
        assert!(state.prefs().end_mark);
        let before: crate::service::Prefs = serde_json::from_str("{}").expect("an older file");
        assert!(!before.end_mark);
    }

    #[test]
    fn language_shows_each_language_in_its_own_name_after_the_computers() {
        let ctx = crate::studio::tests::styled();
        let show = Show::new(Vec::new());
        let mut state = HomeState { preferences_pane: Pane::Language, ..HomeState::default() };
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
        let place =
            |words: &str| crate::studio::tests::place_on_top(&drawn, words).unwrap_or_else(|| panic!("{words}"));
        let computer = place("This computer\u{2019}s");
        for name in ["English", "Deutsch", "Español", "Русский", "Українська"] {
            assert!(place(name).x > computer.x, "{name} comes after the computer's");
        }
        drawn.drop_without_applying_deltas();
    }

    #[test]
    fn every_service_has_the_same_card_and_one_opens_its_page() {
        let ctx = crate::studio::tests::styled();
        let show = Show::new(Vec::new());
        let mut state = HomeState { preferences_pane: Pane::Integrations, ..HomeState::default() };
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
        for name in ["VoxLive", "Canva Sync", "TimelyChurch", "Don\u{2019}t see what your church uses?"] {
            assert!(crate::studio::tests::place_of(&drawn, name).is_some(), "{name}");
        }
        assert!(crate::studio::tests::place_of(&drawn, "COMING SOON").is_none(), "every service works");
        drawn.drop_without_applying_deltas();
        // TimelyChurch, with no testing switch, opens its page as every card does.
        assert!(click(&ctx, &mut state, &show, "TimelyChurch"));
        assert!(state.timelychurch.open);
        assert!(click_last(&ctx, &mut state, &show, "Integrations"));
        assert!(!state.timelychurch.open);
        assert!(click(&ctx, &mut state, &show, "Canva Sync"));
        assert!(state.canva.open, "a card opens its service's page");
        // The page has the way back.
        assert!(click_last(&ctx, &mut state, &show, "Integrations"));
        assert!(!state.canva.open);
        // The last card asks for requests, and opens the window for one over Settings, at
        // Connect an App or Device.
        assert!(click(&ctx, &mut state, &show, "Request an Integration\u{2026}"));
        assert!(state.report_request.shown);
        assert_eq!(state.report_request.kind, crate::report_request::Kind::Integration);
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
        assert!(crate::studio::tests::place_of(&drawn, "What should it do in SoftPresenter?").is_some());
        drawn.drop_without_applying_deltas();
    }

    /// Every piece of words a frame drew, with the rectangle it took.
    pub(super) fn words_drawn(output: &egui::FullOutput) -> Vec<(String, Rect)> {
        fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => into.push((text.galley.text().to_owned(), text.visual_bounding_rect())),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let mut into = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut into));
        into
    }

    /// Draws Settings at a page in a window `width` wide and tall enough for the whole page, two
    /// frames (the second with every size known), and gives what the second drew.
    fn settings_at(width: f32, pane: Pane) -> Vec<(String, Rect)> {
        settings_with(width, pane, &Show::new(Vec::new()))
    }

    /// As [`settings_at`], with these songs.
    fn settings_with(width: f32, pane: Pane, show: &Show) -> Vec<(String, Rect)> {
        let ctx = crate::studio::tests::styled();
        let mut state = HomeState { preferences_pane: pane, ..HomeState::default() };
        let mut drawn = Vec::new();
        for _ in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 4000.0))),
                ..egui::RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| settings_ui(ui, &mut state, show));
            drawn = words_drawn(&output);
            output.drop_without_applying_deltas();
        }
        drawn
    }

    #[test]
    fn always_the_same_is_plain_lines_each_with_its_keys_as_caps_at_the_right() {
        use crate::i18n::Language;
        for language in Language::ALL {
            crate::i18n::with_language(language, || {
                for width in [820.0, 1100.0, 1440.0] {
                    let said = format!("{language:?} at {width}");
                    // The page's words end 28 inside its panel, which ends a gap inside the window.
                    let right = width - GAP - 28.0;
                    let drawn = settings_at(width, Pane::Keys);
                    for (words, rect) in &drawn {
                        assert!(rect.max.x <= right + 0.5, "{said}: \u{201c}{words}\u{201d} ends at {}", rect.max.x);
                    }
                    // Every fixed key and every menu shortcut has a line: what it does at the
                    // left, and each of its keys as a cap of its own at the right.
                    let groups = fixed_groups();
                    let names: Vec<&str> = groups.iter().map(|(name, _)| name.as_str()).collect();
                    for group in ["Running the slides", "Going places", "Menus and windows", "Changing things"] {
                        assert!(names.contains(&crate::keys::group_title(group)), "{said}: {names:?}");
                    }
                    assert!(groups.iter().all(|(name, lines)| !name.is_empty() && !lines.is_empty()), "{names:?}");
                    // The keys for moving in a menu are under Menus and windows, where they work.
                    let menus = &groups.iter().find(|(name, _)| name == crate::keys::group_title("Menus and windows"));
                    let menus = &menus.expect("the group").1;
                    for general in [t("keys.menus.1", "Move"), t("keys.menus.3", "Choose"), t("keys.menus.4", "Close")]
                    {
                        assert!(menus.iter().any(|(what, _)| what == general), "{said}: {general} in {menus:?}");
                    }
                    let lines: Vec<(String, Vec<String>)> =
                        groups.iter().flat_map(|(_, lines)| lines.iter().cloned()).collect();
                    // The first line of each group, by its place among all the lines.
                    let mut firsts: Vec<(usize, &str)> = Vec::new();
                    let mut count = 0;
                    for (name, group) in &groups {
                        firsts.push((count, name));
                        count += group.len();
                    }
                    let mut tops: Vec<f32> = Vec::new();
                    let mut lefts: Vec<f32> = Vec::new();
                    // The lines are under the card's title, in the list's order.
                    let title = t("settings.keys.fixed.title", "Always the same");
                    let under = drawn.iter().find(|(words, _)| words == title).expect("the card").1.max.y;
                    let mut above = under;
                    let mut ends: Vec<f32> = Vec::new();
                    for (what, keys) in &lines {
                        let label = drawn
                            .iter()
                            .find(|(words, rect)| words == what && rect.min.y > above - 1.0)
                            .unwrap_or_else(|| panic!("{said}: the line of {what}"))
                            .1;
                        // Its caps: the pieces of words that are its keys, beside it.
                        let mut last_end = f32::MIN;
                        for key in keys {
                            let cap = drawn
                                .iter()
                                .filter(|(words, rect)| words == key && rect.min.y > above - 1.0)
                                .map(|(_, rect)| *rect)
                                .find(|rect| {
                                    rect.center().y > label.min.y - 30.0 && rect.center().y < label.max.y + 30.0
                                })
                                .unwrap_or_else(|| panic!("{said}: the cap {key} of {what}"));
                            assert!(cap.min.x > label.max.x, "{said}: {key} is at the right of \u{201c}{what}\u{201d}");
                            last_end = last_end.max(cap.max.x);
                        }
                        ends.push(last_end);
                        tops.push(label.min.y);
                        lefts.push(label.min.x);
                        above = label.min.y;
                    }
                    // Each group's name is a small caption line of capitals over its first line,
                    // under the group before it, starting where the lines' words start.
                    for (first, name) in &firsts {
                        let (before, after) = (if *first == 0 { under } else { tops[first - 1] }, tops[*first]);
                        let caption = drawn
                            .iter()
                            .find(|(words, rect)| {
                                *words == name.to_uppercase() && rect.min.y > before && rect.max.y <= after
                            })
                            .unwrap_or_else(|| panic!("{said}: the caption {name} between {before} and {after}"))
                            .1;
                        let left = lefts[*first];
                        assert!(
                            (caption.min.x - left).abs() <= 1.0,
                            "{said}: {name} starts at {}, its lines at {left}",
                            caption.min.x
                        );
                    }
                    // Every line's caps end at one place, the right edge of the card's inside
                    // (which is 18 inside the card, and the card never passes the page): the last
                    // cap's words end inside its block, which is 26 wide at least with the words
                    // in its middle.
                    let most = ends.iter().copied().fold(f32::MIN, f32::max);
                    assert!(most <= right - 18.0 + 0.5, "{said}: the caps end at {most}");
                    for ((what, _), end) in lines.iter().zip(&ends) {
                        assert!(
                            most - *end <= 13.5,
                            "{said}: the caps of \u{201c}{what}\u{201d} end at {end}, not {most}"
                        );
                    }
                }
            });
        }
    }

    #[test]
    fn every_settings_page_fits_and_scrolls_in_the_smallest_main_window() {
        use crate::studio::{LEFT_WIDTH, TOP_BAR};
        use egui::{Event, Modifiers, MouseWheelUnit, RawInput};

        fn visible_words(shape: &egui::Shape, clip: Rect, page: Rect, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) if !text.galley.text().trim().is_empty() => {
                    let bounds = text.visual_bounding_rect();
                    if page.contains(bounds.center()) && bounds.intersects(clip) {
                        // Compare what is actually drawn. A few labels have their own clip,
                        // such as screen names and readouts.
                        let drawn = bounds.intersect(clip);
                        if drawn.is_positive() {
                            out.push((text.galley.text().to_owned(), drawn));
                        }
                    }
                }
                egui::Shape::Vec(shapes) => {
                    shapes.iter().for_each(|shape| visible_words(shape, clip, page, out));
                }
                _ => {}
            }
        }

        crate::i18n::with_language(crate::i18n::Language::English, || {
            let show = Show::new(Vec::new());
            let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 700.0));
            // The page is the middle column: from the left column to the right one, which is
            // as wide as its words need in this window (`small_window::right_width`) and is
            // read off Clear All, which spans it.
            let page_to =
                |right: f32| Rect::from_min_max(pos2(LEFT_WIDTH + 2.0 * GAP, TOP_BAR), pos2(right - GAP, 700.0 - GAP));
            // Before the first drawing: as far as the right column at its widest.
            let widest = 1100.0 - GAP - crate::studio::RIGHT_WIDTH;
            let mut page = page_to(widest);
            for (pane, details) in Pane::all().map(|pane| (pane, false)).chain([(Pane::Screens, true)]) {
                let ctx = crate::studio::tests::styled();
                let mut state = HomeState {
                    preferences_open: true,
                    preferences_pane: pane,
                    screen_details_open: details,
                    ..HomeState::default()
                };
                let mut first = Vec::new();
                let mut scrolled = false;
                for step in 0..14 {
                    let events = if step > 1 {
                        vec![
                            Event::PointerMoved(pos2(page.min.x + 5.0, page.center().y)),
                            Event::MouseWheel {
                                unit: MouseWheelUnit::Point,
                                delta: vec2(0.0, -195.0),
                                modifiers: Modifiers::NONE,
                                phase: egui::TouchPhase::Move,
                                source: egui::MouseWheelSource::Wheel,
                            },
                        ]
                    } else {
                        vec![]
                    };
                    let raw = RawInput {
                        screen_rect: Some(screen),
                        events,
                        time: Some(f64::from(step) * 0.2),
                        ..RawInput::default()
                    };
                    let output = ctx.run_ui(raw, |ui| {
                        super::super::home_ui(
                            ui,
                            &show,
                            &mut state,
                            &sp_model::Theme::builtin(),
                            &mut |_| None,
                            super::super::Preview::default(),
                            None,
                        );
                    });
                    assert!(state.preview_painted, "{pane:?}: preview");
                    assert_eq!(output.viewport_output.len(), 1, "{pane:?}: one viewport");
                    let clear_all = ctx.read_response(egui::Id::unique("clear all")).expect("Clear All").rect;
                    page = page_to(clear_all.min.x - crate::small_window::RIGHT_INSET);
                    assert!(page.max.x >= page_to(widest).max.x - 0.01, "{pane:?}: the page ends at {page:?}");
                    let mut words = Vec::new();
                    for painted in &output.shapes {
                        visible_words(&painted.shape, painted.clip_rect, page, &mut words);
                    }
                    assert!(words.iter().any(|(label, _)| label == pane.name()), "{pane:?}: page heading");
                    assert!(words.len() > 2, "{pane:?}: content");
                    for (i, (label, bounds)) in words.iter().enumerate() {
                        assert!(
                            bounds.min.x >= page.min.x - 1.0 && bounds.max.x <= page.max.x + 1.0,
                            "{pane:?}: {label} at {bounds:?}"
                        );
                        for (other, there) in &words[..i] {
                            let overlap = bounds.intersect(*there);
                            assert!(
                                overlap.width() <= 3.0 || overlap.height() <= 3.0,
                                "{pane:?}: {label:?} at {bounds:?} overlaps {other:?} at {there:?}",
                            );
                        }
                    }
                    if step == 1 {
                        first.clone_from(&words);
                    } else if step > 1 {
                        scrolled |= first != words;
                    }
                    output.drop_without_applying_deltas();
                }
                if matches!(pane, Pane::Keys | Pane::Slides | Pane::Groups) {
                    assert!(scrolled, "{pane:?}: the middle scrolls");
                }
            }
        });
    }

    #[test]
    fn no_page_passes_the_window_edge_at_its_least_width() {
        use crate::i18n::Language;
        let right = 820.0 - GAP - 28.0;
        for language in [Language::English, Language::Spanish] {
            crate::i18n::with_language(language, || {
                for pane in [
                    Pane::Screens,
                    Pane::Sound,
                    Pane::Slides,
                    Pane::Groups,
                    Pane::Language,
                    Pane::Integrations,
                    Pane::CommandLine,
                    Pane::SongFiles,
                    Pane::About,
                ] {
                    // Words with nothing to draw (an empty line) take no room.
                    for (words, rect) in settings_at(820.0, pane).into_iter().filter(|(words, _)| !words.is_empty()) {
                        assert!(
                            rect.max.x <= right + 0.5,
                            "{language:?}, {pane:?}: \u{201c}{words}\u{201d} ends at {}",
                            rect.max.x
                        );
                    }
                }
            });
        }
    }

    /// Interface size offers seven sizes, Automatic then 80% to 175%, left to right on one row,
    /// each inside the page at Settings' least width and at the width it opens at, in every
    /// language.
    #[test]
    fn interface_size_offers_seven_sizes_inside_the_page_in_every_language() {
        use crate::i18n::Language;
        use crate::interface_size::InterfaceSize;
        for language in Language::ALL {
            crate::i18n::with_language(language, || {
                let labels: Vec<String> = InterfaceSize::ALL
                    .iter()
                    .map(|size| match size {
                        InterfaceSize::Automatic => t("settings.size.automatic", "Automatic").to_owned(),
                        InterfaceSize::Percent(n) => crate::i18n::percent(u64::from(*n)),
                    })
                    .collect();
                assert_eq!(labels.len(), 7);
                for width in [820.0, 1040.0] {
                    let said = format!("{language:?} at {width}");
                    let right = width - GAP - 28.0;
                    let drawn = settings_at(width, Pane::Slides);
                    // The switch is the page's last card's last row: the last of each label drawn.
                    let places: Vec<Rect> = labels
                        .iter()
                        .map(|label| {
                            drawn
                                .iter()
                                .rfind(|(words, _)| words == label)
                                .map(|(_, rect)| *rect)
                                .unwrap_or_else(|| panic!("{said}: {label} isn't drawn"))
                        })
                        .collect();
                    for (label, rect) in labels.iter().zip(&places) {
                        assert!(rect.max.x <= right + 0.5, "{said}: \u{201c}{label}\u{201d} ends at {}", rect.max.x);
                    }
                    for pair in places.windows(2) {
                        assert!(pair[0].max.x <= pair[1].min.x, "{said}: out of order or over each other: {places:?}");
                        let (a, b) = (pair[0], pair[1]);
                        assert!(a.min.y < b.max.y && b.min.y < a.max.y, "{said}: one row: {places:?}");
                    }
                }
            });
        }
    }

    #[test]
    fn groups_say_how_many_slides_use_each() {
        let song = sp_model::parse_song_text("Test", "[Verse 1]\nOne\n\nTwo\n\n[Chorus]\nThree\n");
        let show = Show::new(vec![std::sync::Arc::new(song)]);
        let drawn = settings_with(1100.0, Pane::Groups, &show);
        let count = |wanted: &str| drawn.iter().filter(|(words, _)| words == wanted).count();
        assert_eq!(count("USED ON"), 1);
        assert_eq!(count("2 SLIDES"), 1, "Verse 1");
        assert_eq!(count("1 SLIDE"), 1, "Chorus");
        assert_eq!(count("NOT USED"), sp_model::GROUP_KEYS.len() - 2);
        let spanish =
            crate::i18n::with_language(crate::i18n::Language::Spanish, || settings_with(1100.0, Pane::Groups, &show));
        assert!(spanish.iter().any(|(words, _)| words == "2 DIAPOSITIVAS"));
        assert!(spanish.iter().any(|(words, _)| words == "SIN USAR"));
    }

    #[test]
    fn every_rows_state_is_shown_and_never_over_its_name_in_every_language() {
        use crate::i18n::Language;
        // States as long as they get: twelve screens all going out, AI assistants that run the
        // screens, a service connected, and one person or twenty-two on the phone remote (in
        // Russian «1 человек», «22 человека»), which in Russian at 1100 left only the light.
        let show = Show::new(Vec::new());
        let mut state = HomeState {
            screens: (0..12)
                .map(|n| crate::screens::Screen::new(format!("Screen {n}"), crate::screens::Output::Window))
                .collect(),
            screen_status: (0..12).map(|_| (String::new(), true)).collect(),
            ..HomeState::default()
        };
        state.mcp.switches.allowed = true;
        state.mcp.switches.screens = true;
        state.voxlive.status = crate::voxlive::Status::Connected;
        state.remote.on = true;
        let page = |id: u64| crate::remote::server::Page {
            id,
            device: format!("device {id}"),
            name: "A phone".to_owned(),
            ip: std::net::IpAddr::from([192, 168, 1, 31]),
            since: std::time::SystemTime::now(),
        };
        // Every piece of words drawn: its words, the room it was laid out in, and its clip.
        fn texts(output: &egui::FullOutput) -> Vec<(String, Rect, Rect)> {
            fn walk(shape: &egui::Shape, clip: Rect, into: &mut Vec<(String, Rect, Rect)>) {
                match shape {
                    egui::Shape::Text(text) => {
                        into.push((
                            text.galley.text().to_owned(),
                            text.galley.rect.translate(text.pos.to_vec2()),
                            clip,
                        ));
                    }
                    egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, clip, into)),
                    _ => {}
                }
            }
            let mut into = Vec::new();
            output.shapes.iter().for_each(|clipped| walk(&clipped.shape, clipped.clip_rect, &mut into));
            into
        }
        let with_readouts: Vec<Pane> = Pane::all().filter(|pane| readout(*pane, &state, &show).is_some()).collect();
        let mut wrong = Vec::new();
        assert!(with_readouts.len() >= 7, "{with_readouts:?}");
        for language in Language::ALL {
            crate::i18n::with_language(language, || {
                // 80% and 100% interface size, on a display of one pixel to the point and of two.
                for points in [0.8, 1.0, 1.6, 2.0] {
                    for people in [1, 22] {
                        state.remote.pages = (0..people).map(page).collect();
                        // A chosen row's name is drawn in the heavier face, wider.
                        for chosen in &with_readouts {
                            state.preferences_pane = *chosen;
                            let ctx = crate::studio::tests::styled();
                            ctx.set_pixels_per_point(points);
                            let mut drawn = Vec::new();
                            for _ in 0..2 {
                                let raw = egui::RawInput {
                                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 700.0))),
                                    ..egui::RawInput::default()
                                };
                                let output = ctx.run_ui(raw, |ui| settings_ui(ui, &mut state, &show));
                                drawn = texts(&output);
                                output.drop_without_applying_deltas();
                            }
                            let in_list = |rect: &Rect| rect.min.x < LIST_WIDTH + GAP;
                            for pane in &with_readouts {
                                let said = format!(
                                    "{language:?} at {points} points, {people} people, {chosen:?} chosen: {pane:?}"
                                );
                                let Readout { words, short, least, .. } =
                                    readout(*pane, &state, &show).expect("a readout");
                                let (_, name, clip) = drawn
                                    .iter()
                                    .find(|(text, rect, _)| text == pane.name() && in_list(rect))
                                    .unwrap_or_else(|| panic!("{said}: its name isn't drawn"));
                                // A name is cut only to make room for the shortest form: how much room a
                                // name leaves depends on the system's interface font (a Mac's fits
                                // every name whole here, Linux's DejaVu Sans is wider), so whether it
                                // is cut isn't asked, only that nothing longer than needed was shown.
                                let cut = name.max.x > clip.max.x + 0.5;
                                let least_shown = least.to_uppercase();
                                let forms = [words, short, least].map(|form| form.to_uppercase());
                                let shown = drawn.iter().find(|(text, rect, _)| {
                                    forms.contains(text)
                                        && in_list(rect)
                                        && (rect.center().y - name.center().y).abs() < ROW / 2.0
                                });
                                // What of the name is drawn: up to its clip, where it is cut.
                                let name_ends = name.max.x.min(clip.max.x);
                                match shown {
                                    None => wrong.push(format!("{said}: its state isn't shown")),
                                    Some((_, at, _)) if at.min.x < name_ends => {
                                        wrong.push(format!("{said}: {at:?} over the name {name:?}"));
                                    }
                                    Some((text, _, _)) if cut && *text != least_shown => {
                                        wrong.push(format!("{said}: the name is cut at {} for {text:?}", clip.max.x));
                                    }
                                    Some(_) => {}
                                }
                            }
                        }
                    }
                }
            });
        }
        assert!(wrong.is_empty(), "{} rows wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn a_row_says_how_its_page_stands() {
        let show = Show::new(Vec::new());
        let mut state = HomeState::default();
        state.mcp.switches = crate::mcp::Switches::default();
        state.remote.on = false;
        let said = |state: &HomeState, pane: Pane| readout(pane, state, &show).map(|said| (said.words, said.lit));
        assert_eq!(said(&state, Pane::AiAssistants), Some(("Off".to_owned(), false)));
        state.mcp.switches.allowed = true;
        assert_eq!(said(&state, Pane::AiAssistants), Some(("Can prepare".to_owned(), true)));
        state.mcp.switches.screens = true;
        assert_eq!(said(&state, Pane::AiAssistants), Some(("Runs screens".to_owned(), true)));
        // Drawn as on (a capture run's picture: only the window's own question switches it on).
        let mut full = HomeState::default();
        full.mcp.stage(crate::mcp::pane::Staged::Full);
        assert_eq!(said(&full, Pane::AiAssistants), Some(("Full control".to_owned(), true)));
        assert_eq!(said(&state, Pane::PhoneRemote), Some(("Off".to_owned(), false)));
        state.remote.on = true;
        assert_eq!(said(&state, Pane::PhoneRemote), Some(("0 people".to_owned(), true)));
        assert_eq!(said(&state, Pane::Integrations), Some(("0 connected".to_owned(), false)));
        let all = state.screens.len();
        assert_eq!(said(&state, Pane::Screens), Some((format!("0 of {all} on"), false)), "none is shown yet");
        assert_eq!(said(&state, Pane::Keys), None, "Advanced's pages say nothing at the end of their rows");
        // In Spanish, a row whose name is long has a shorter readout to hand.
        let spanish =
            crate::i18n::with_language(crate::i18n::Language::Spanish, || readout(Pane::Integrations, &state, &show));
        assert_eq!(spanish.map(|said| said.short), Some("0 activas".to_owned()));
    }
}
