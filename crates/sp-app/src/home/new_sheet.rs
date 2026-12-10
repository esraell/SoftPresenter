//! The **New Presentation** window (Command-N): a name, then how to start. **Words** typed or
//! pasted (split into slides and parts, as an imported song's are), **Blank slides** (an empty
//! slide drawn with a template of the theme), or **Files** (pictures, or a presentation file or
//! a PDF). A song's details (its author, its
//! CCLI song number) are asked for only once there are words. Enter in the name creates;
//! Escape or Cancel closes.

use egui::{Align, Align2, FontId, Frame, Layout, Rect, Sense, Stroke, StrokeKind, vec2};
use sp_model::Uuid;

use super::{HomeState, NewSong};
use crate::i18n::t;
use crate::icons::Icon;
use crate::kept::ListKind;
use crate::quick_help::Hint;
use crate::studio::{CARD, Emphasis, HOVER, LINE, PANEL, TEXT, TEXT_DIM};
use crate::theme_store::{BLANK_THEME_ID, blank_theme, blank_theme_name, template_name};

/// What kind of files to choose from New Presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlidesChoice {
    Pictures,
    Presentation,
}

/// How a new presentation starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NewStart {
    /// From words typed or pasted (none gives one empty slide for words).
    #[default]
    Words,
    /// One empty slide, drawn with a template of the theme.
    Blank,
    /// From files chosen: pictures, or a presentation file or a PDF.
    Files,
}

impl NewStart {
    pub const ALL: [NewStart; 3] = [NewStart::Words, NewStart::Blank, NewStart::Files];

    /// The start a word names (a capture run's `SOFTPRESENTER_NEW_SONG=blank`); words for any
    /// other.
    pub fn named(name: &str) -> NewStart {
        match name {
            "blank" => NewStart::Blank,
            "files" => NewStart::Files,
            _ => NewStart::Words,
        }
    }

    /// Whether what it makes is a song as the library's Songs lists them (`kept::is_song`):
    /// only words make one.
    fn makes_a_song(self, has_words: bool) -> bool {
        self == NewStart::Words && has_words
    }
}

/// What the Files start asks of the slides made from the files chosen: the name typed, if one
/// was (used when one presentation is made; several are each named after their file), and the
/// playlist listed, which they go into after its open item, and the theme chosen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewFiles {
    pub name: Option<String>,
    pub playlist: Option<crate::PlaylistSpot>,
    pub theme: Option<Uuid>,
}

/// The sheet's width inside its frame, the room between two cards, and the height of what is
/// under the cards (the same for every start, so the window keeps its size and its place).
const WIDE: f32 = 600.0;
const BETWEEN: f32 = 8.0;
const UNDER: f32 = 284.0;
/// The width of a row's field, beside its name.
const FIELD: f32 = 440.0;

/// The templates a blank slide can be drawn with, in the theme chosen: its own, Blank first,
/// without the one for Bible slides.
fn templates_of(theme: Option<Uuid>, ids: &[Uuid], names: &[Vec<(Uuid, String)>], main: usize) -> Vec<(Uuid, String)> {
    let bible = sp_model::BUILTIN_TEMPLATES[2].0;
    if theme == Some(BLANK_THEME_ID) {
        return blank_theme()
            .slide_templates()
            .filter(|template| template.id != bible)
            .map(|template| (template.id, template_name(template.id, &template.name).into_owned()))
            .collect();
    }
    theme
        .and_then(|id| ids.iter().position(|have| *have == id))
        .and_then(|at| names.get(at))
        .or_else(|| names.get(main))
        .into_iter()
        .flatten()
        .filter(|(id, _)| *id != bible)
        .map(|(id, name)| (*id, template_name(*id, name).into_owned()))
        .collect()
}

fn main_theme_name() -> &'static str {
    t("dialogs.new_song.main_theme", "Main Theme")
}

fn theme_choices<'a>(ids: &'a [Uuid], names: &'a [String]) -> impl Iterator<Item = (Option<Uuid>, &'a str)> {
    let fixed: [(Option<Uuid>, &'a str); 2] = [(Some(BLANK_THEME_ID), blank_theme_name()), (None, main_theme_name())];
    fixed.into_iter().chain(ids.iter().zip(names).map(|(&id, name)| (Some(id), name.as_str())))
}

/// The New Presentation sheet, while it is open.
pub fn new_sheet(ui: &mut egui::Ui, state: &mut HomeState) {
    if state.new_song_sheet.is_none() {
        return;
    }
    let theme_names = state.themes_shown();
    let choices: Vec<_> = theme_choices(&state.theme_ids, &theme_names).collect();
    let templates = |theme| templates_of(theme, &state.theme_ids, &state.template_names, state.theme_for_songs);
    let Some(sheet) = state.new_song_sheet.as_mut() else { return };
    let mut decided = None;
    let mut files = None;
    egui::Window::new("New Presentation")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .fade_in(false)
        .frame(sheet_frame())
        .anchor(Align2::CENTER_CENTER, [0.0, -30.0])
        .show(ui.ctx(), |ui| {
            ui.set_width(WIDE);
            ui.spacing_mut().item_spacing = vec2(BETWEEN, 10.0);
            if title_row(ui, t("dialogs.new", "New Presentation")) {
                decided = Some(false);
            }
            let from_files = sheet.start == NewStart::Files;
            egui::Grid::new("new name").num_columns(2).spacing([12.0, 10.0]).min_col_width(WIDE - FIELD - 12.0).show(
                ui,
                |ui| {
                    ui.label(egui::RichText::new(t("dialogs.new.name", "Name")).color(TEXT_DIM));
                    if from_files {
                        // Slides made from files are named after the file, as an import's are,
                        // unless a name is typed (and one presentation is made).
                        let named = t("dialogs.new.files.name", "The file\u{2019}s name, unless you type one here");
                        ui.add(egui::TextEdit::singleline(&mut sheet.file_name).hint_text(named).desired_width(FIELD))
                            .hint(t(
                                "quickhelp.new.file_name",
                                "A name for the presentation made from the files; without one it takes the file\u{2019}s name.",
                            ));
                    } else {
                        let name = ui
                            .add(egui::TextEdit::singleline(&mut sheet.title).desired_width(FIELD))
                            .hint(t("quickhelp.new.name", "The new presentation\u{2019}s name."));
                        if std::mem::take(&mut sheet.focus) {
                            name.request_focus();
                        }
                        if name.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                            decided = Some(true);
                        }
                    }
                    ui.end_row();
                },
            );
            ui.label(egui::RichText::new(t("dialogs.new.start", "Start with")).color(TEXT_DIM));
            // Three cards of one size: the one chosen is ringed.
            let wide = (WIDE - 2.0 * BETWEEN) / 3.0;
            let (row, _) = ui.allocate_exact_size(vec2(WIDE, 96.0), Sense::hover());
            let cards = [
                (
                    t("dialogs.new.words", "Words"),
                    t(
                        "dialogs.new.words.line",
                        "Type or paste them. They are split into slides and parts, as a song\u{2019}s are",
                    ),
                    t("quickhelp.new.start.words", "Start from words you type or paste."),
                ),
                (
                    t("dialogs.new.blank", "Blank slides"),
                    t("dialogs.new.blank.line", "An empty slide to lay out yourself, drawn with a template you pick"),
                    t("quickhelp.new.start.blank", "Start with one empty slide."),
                ),
                (
                    t("dialogs.new.files", "Files"),
                    t("dialogs.new.files.line", "Pictures, a PDF or a presentation file: each one becomes a slide"),
                    t("quickhelp.new.start.files", "Start from pictures, a PDF or a presentation file."),
                ),
            ];
            for (place, (which, (title, line, hint))) in NewStart::ALL.into_iter().zip(cards).enumerate() {
                let at = row.min + vec2(place as f32 * (wide + BETWEEN), 0.0);
                let card = Rect::from_min_size(at, vec2(wide, row.height()));
                if card_in(ui, card, title, line, sheet.start == which, hint) {
                    sheet.start = which;
                }
            }
            ui.allocate_ui_with_layout(vec2(WIDE, UNDER), Layout::top_down(Align::Min), |ui| {
                ui.set_min_size(vec2(WIDE, UNDER));
                match sheet.start {
                    NewStart::Words => words_start(ui, sheet, &choices),
                    NewStart::Blank => blank_start(ui, sheet, &choices, templates),
                    NewStart::Files => {
                        rows(ui, "new files", |ui| theme_row(ui, sheet, &choices));
                        files = files_start(ui);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let size = vec2(96.0, 30.0);
                    // Files are chosen in the system's file window, which their cards open.
                    if !from_files {
                        let ready = !sheet.title.trim().is_empty();
                        let emphasis = if ready { Emphasis::Plain } else { Emphasis::Idle };
                        let create = t("dialogs.new_song.create", "Create");
                        let made = t("quickhelp.new.create", "Make the presentation and open its slides.");
                        if crate::studio::block_button(ui, size, create, "", emphasis).hint(made).clicked() {
                            decided = Some(true);
                        }
                        ui.add_space(4.0);
                    }
                    let cancel = t("dialogs.new_song.cancel", "Cancel");
                    let closes = t("quickhelp.new.cancel", "Close this window without making anything.");
                    if crate::studio::block_button(ui, size, cancel, "", Emphasis::Plain).hint(closes).clicked() {
                        decided = Some(false);
                    }
                });
            });
            if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                decided = Some(false);
            }
        });
    let has_words = !sheet.words.trim().is_empty();
    let start = sheet.start;
    let made = match (files, decided) {
        (Some(choice), _) => {
            // The file chooser opens for the chosen kind; what is made from the files
            // takes the name typed, and goes into the playlist listed, as words do.
            let asked = state.new_song_sheet.take().unwrap_or_default();
            let name = Some(asked.file_name.trim().to_owned()).filter(|name| !name.is_empty());
            state.new_files = Some(NewFiles { name, playlist: playlist_listed(state), theme: asked.theme });
            state.slides_choice = Some(choice);
            true
        }
        (None, Some(true)) if start != NewStart::Files && !sheet.title.trim().is_empty() => {
            let mut made = state.new_song_sheet.take().unwrap_or_default();
            made.title = made.title.trim().to_owned();
            // Made with a playlist listed, it goes into it too, right after its open item (or
            // at its end, with none open), as a file dropped below that item's row does.
            made.playlist = playlist_listed(state);
            state.new_song_request = Some(made);
            true
        }
        (None, Some(false)) => {
            state.new_song_sheet = None;
            false
        }
        _ => false,
    };
    // A library listing one kind lists them all again when what was made isn't of that kind,
    // so the new presentation is never made out of sight.
    if made && !state.list_kind.lists(start.makes_a_song(has_words)) {
        state.list_kind = ListKind::All;
    }
}

/// The playlist the left column lists, and the place in it a new presentation goes: after its
/// open item (at its end, with none open). `None` while a library is listed.
pub(crate) fn playlist_listed(state: &HomeState) -> Option<crate::PlaylistSpot> {
    state.playlist_open.then(|| {
        let services = &state.services;
        let (index, name) = (services.front_at(), services.front().name.clone());
        crate::PlaylistSpot { index, name, after: services.chosen, drop: None }
    })
}

/// A row's name, in the grid under the cards.
fn row_name(ui: &mut egui::Ui, name: &str) {
    ui.label(egui::RichText::new(name).color(TEXT_DIM));
}

/// The row that chooses the theme for the new presentation.
fn theme_row(ui: &mut egui::Ui, sheet: &mut NewSong, choices: &[(Option<Uuid>, &str)]) {
    row_name(ui, t("dialogs.new_song.theme", "Theme"));
    let shown = choices.iter().find(|(id, _)| *id == sheet.theme).map(|(_, name)| *name).unwrap_or(main_theme_name());
    let hint = t("quickhelp.new.theme", "The theme the new presentation is drawn with.");
    egui::ComboBox::from_id_salt("new theme")
        .selected_text(shown)
        .width(FIELD)
        .show_ui(ui, |ui| {
            for &(id, name) in choices {
                if ui.add(egui::Button::selectable(sheet.theme == id, name)).hint(hint).clicked() {
                    sheet.theme = id;
                }
                if id == Some(BLANK_THEME_ID) {
                    ui.separator();
                }
            }
        })
        .response
        .hint(hint);
    ui.end_row();
}

/// The grid the rows under the cards are laid in: a name, then its field.
fn rows(ui: &mut egui::Ui, salt: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(salt).num_columns(2).spacing([12.0, 10.0]).min_col_width(WIDE - FIELD - 12.0).show(ui, add);
}

/// Starting with words: the words to paste in (the song text format), the theme, and, once
/// there are words, the song's details.
fn words_start(ui: &mut egui::Ui, sheet: &mut NewSong, choices: &[(Option<Uuid>, &str)]) {
    egui::ScrollArea::vertical().max_height(128.0).show(ui, |ui| {
        ui.add(egui::TextEdit::multiline(&mut sheet.words).desired_rows(7).desired_width(f32::INFINITY).hint_text(t(
            "dialogs.new_song.words.example",
            "[Verse 1]\nThe first slide's lines\n\nThe next slide\n\n[Chorus]\n…",
        )))
        .hint(t(
            "quickhelp.new_song.words",
            "The song\u{2019}s words, if you have them: a blank line starts a new slide.",
        ));
    });
    ui.label(
        egui::RichText::new(t(
            "dialogs.new_song.syntax",
            "A line in square brackets starts a group; a blank line starts a new slide; -- before a line starts its translation.",
        ))
        .size(11.0)
        .color(TEXT_DIM),
    );
    let has_words = !sheet.words.trim().is_empty();
    rows(ui, "new words", |ui| {
        theme_row(ui, sheet, choices);
        // A song's details, only once there are words: nothing else has an author to credit.
        if has_words {
            row_name(ui, t("dialogs.new.author", "Author"));
            ui.add(egui::TextEdit::singleline(&mut sheet.author).desired_width(FIELD))
                .hint(t("quickhelp.new.author", "Who wrote the song, for its copyright line."));
            ui.end_row();
            row_name(ui, t("dialogs.new.ccli", "CCLI song number"));
            ui.add(egui::TextEdit::singleline(&mut sheet.ccli).desired_width(FIELD)).hint(t(
                "quickhelp.new.ccli",
                "The song\u{2019}s number in the CCLI catalogue, for its copyright line.",
            ));
            ui.end_row();
        }
    });
}

/// Starting with blank slides: the theme, and the template of it the first slide is drawn with
/// (each one shown, while they are few; a menu of them otherwise).
fn blank_start(
    ui: &mut egui::Ui,
    sheet: &mut NewSong,
    choices: &[(Option<Uuid>, &str)],
    templates: impl Fn(Option<Uuid>) -> Vec<(Uuid, String)>,
) {
    let hint = t("quickhelp.new.template", "The template the new presentation\u{2019}s first slide is drawn with.");
    rows(ui, "new blank", |ui| {
        theme_row(ui, sheet, choices);
        let templates = templates(sheet.theme);
        let chosen = sheet.template.and_then(|id| templates.iter().position(|(have, _)| *have == id)).unwrap_or(0);
        if templates.len() > 1 {
            row_name(ui, t("dialogs.new.template", "Template"));
            let names: Vec<&str> = templates.iter().map(|(_, name)| name.as_str()).collect();
            let font = FontId::proportional(12.0);
            let (track, _) = ui.allocate_exact_size(vec2(FIELD + 8.0, 28.0), Sense::hover());
            if names.len() <= 4 && crate::studio::even_switch_fits(ui, track, &names, &font) {
                let hints = vec![hint; names.len()];
                if let Some(at) =
                    crate::studio::even_switch(ui, "new template", track, &names, &hints, Some(chosen), font)
                {
                    sheet.template = Some(templates[at].0);
                }
            } else {
                ui.scope_builder(egui::UiBuilder::new().max_rect(track), |ui| {
                    egui::ComboBox::from_id_salt("new template")
                        .selected_text(names[chosen])
                        .width(FIELD)
                        .show_ui(ui, |ui| {
                            for (at, name) in names.iter().enumerate() {
                                if ui.add(egui::Button::selectable(at == chosen, *name)).clicked() {
                                    sheet.template = Some(templates[at].0);
                                }
                            }
                        })
                        .response
                        .hint(hint);
                });
            }
            ui.end_row();
        }
    });
    ui.label(
        egui::RichText::new(t(
            "dialogs.new.blank.more",
            "It starts with one slide. Add more, and what goes on them, in the Edit view.",
        ))
        .size(11.0)
        .color(TEXT_DIM),
    );
}

/// Starting with files: each card opens the corresponding file
/// window. Says which was pressed.
fn files_start(ui: &mut egui::Ui) -> Option<SlidesChoice> {
    let mut chosen = None;
    let wide = (WIDE - BETWEEN) / 2.0;
    let (row, _) = ui.allocate_exact_size(vec2(WIDE, 100.0), Sense::hover());
    let cards = [
        (
            SlidesChoice::Pictures,
            t("import.pictures_as_slides", "Pictures as slides"),
            t(
                "import.pictures_as_slides.line",
                "Pictures chosen together become one presentation, a slide each, in the order their names number them",
            ),
            t("quickhelp.new.pictures", "Choose pictures: together they become one presentation."),
        ),
        (
            SlidesChoice::Presentation,
            t("import.presentation", "A presentation"),
            t("import.presentation.line", "A .pptx, .ppsx, .key, .odp, .ppt or .pps file, or a PDF"),
            t("quickhelp.new.presentation", "Choose a presentation file or a PDF to make slides from."),
        ),
    ];
    for (place, (which, title, line, hint)) in cards.into_iter().enumerate() {
        let at = row.min + vec2(place as f32 * (wide + BETWEEN), 0.0);
        let card = Rect::from_min_size(at, vec2(wide, row.height()));
        if card_in(ui, card, title, line, false, hint) {
            chosen = Some(which);
        }
    }
    ui.label(
        egui::RichText::new(t(
            "dialogs.new.files.more",
            "Either opens a window to choose the files in. A name typed above is used when one presentation is made.",
        ))
        .size(11.0)
        .color(TEXT_DIM),
    );
    chosen
}

fn card_in(ui: &mut egui::Ui, rect: Rect, title: &str, line: &str, ringed: bool, hint: &str) -> bool {
    let id = ui.scope_id().with(("start card", title));
    let response = ui.interact(rect, id, Sense::click());
    let fill = if response.hovered() { HOVER } else { CARD };
    ui.painter().rect_filled(rect, crate::studio::RADIUS_CARD, fill);
    if ringed {
        ui.painter().rect_stroke(rect, crate::studio::RADIUS_CARD, Stroke::new(2.0, TEXT), StrokeKind::Inside);
    }
    ui.painter().text(rect.min + vec2(14.0, 13.0), Align2::LEFT_TOP, title, crate::studio::semibold(13.0), TEXT);
    let words = ui.painter().layout(line.to_owned(), egui::FontId::proportional(12.0), TEXT_DIM, rect.width() - 28.0);
    ui.painter().with_clip_rect(rect.shrink(1.0)).galley(rect.min + vec2(14.0, 35.0), words, TEXT_DIM);
    response.hint(hint).clicked()
}

/// The sheet’s frame, and the Song Report’s.
pub(super) fn sheet_frame() -> Frame {
    Frame::new().fill(PANEL).stroke(Stroke::new(1.0, LINE)).corner_radius(14.0).inner_margin(egui::Margin {
        left: 18,
        right: 18,
        top: 16,
        bottom: 16,
    })
}

/// The title row: the title, and a close key on the right. Says whether it was closed.
pub(super) fn title_row(ui: &mut egui::Ui, title: &str) -> bool {
    let mut closed = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).font(crate::studio::semibold(15.0)).color(TEXT));
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            let (close, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
            if crate::studio::quiet_icon(ui, close, ui.scope_id().with("close"), Icon::Close, 11.0, 0.7, None)
                .hint(t("import.close", "Close"))
                .clicked()
            {
                closed = true;
            }
        });
    });
    closed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_menu_offers_blank_first_and_defaults_to_main() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let custom = Uuid::new_v4();
            let ids = [custom];
            let names = ["Custom".to_owned()];
            let choices: Vec<_> = theme_choices(&ids, &names).collect();
            assert_eq!(choices, [(Some(BLANK_THEME_ID), "Blank"), (None, "Main Theme"), (Some(custom), "Custom")]);
            assert_eq!(NewSong::default().theme, choices[1].0);
        });
    }

    #[test]
    fn blank_start_lists_the_main_themes_templates() {
        let main = sp_model::Uuid::new_v4();
        let front = sp_model::Uuid::new_v4();
        let bible = sp_model::BUILTIN_TEMPLATES[2].0;
        let state = HomeState {
            theme_ids: vec![front, main],
            theme_for_songs: 1,
            song_templates: vec![(front, "Front song".to_owned())],
            template_names: vec![
                vec![(front, "Front song".to_owned())],
                vec![(main, "Main template".to_owned()), (bible, "Bible".to_owned())],
            ],
            ..HomeState::default()
        };
        let templates = |theme| templates_of(theme, &state.theme_ids, &state.template_names, state.theme_for_songs);
        assert_eq!(templates(None), [(main, "Main template".to_owned())]);
        assert_eq!(templates(Some(front)), [(front, "Front song".to_owned())]);
    }
}
