//! The **New Presentation** window (Command-N): a name, then how to start. **Words** typed or
//! pasted (split into slides and parts, as an imported song's are), **Blank slides** (an empty
//! slide with a template if the theme offers one), or **Files** (pictures, a presentation file
//! or a PDF). A song's details (its author and CCLI song number) are asked for only once there
//! are words. Enter in the name creates. Escape or Cancel closes.

use egui::{Align, Align2, Color32, FontId, Layout, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sp_model::Uuid;

use super::{HomeState, NewSong};
use crate::i18n::t;
use crate::icons::Icon;
use crate::kept::ListKind;
use crate::kit::{self, ChoiceLook, Key, Pace};
use crate::quick_help::Hint;
use crate::studio::{TEXT, TEXT_DIM, TEXT_FAINT, fixed, fixed_semibold, paint_spaced};
use crate::theme_store::{BLANK_THEME_ID, blank_theme_name, template_name};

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
    /// One empty slide, with a template when the theme offers one.
    Blank,
    /// From files chosen: pictures, or a presentation file or a PDF.
    Files,
}

impl NewSong {
    pub(crate) fn choose_start(&mut self, start: NewStart) {
        self.start = start;
        if !self.theme_set {
            self.theme = (start == NewStart::Blank).then_some(BLANK_THEME_ID);
        }
    }

    fn choose_theme(&mut self, theme: Option<Uuid>) {
        self.theme = theme;
        self.theme_set = true;
    }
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
const LABEL: f32 = 136.0;
const ROW_GAP: f32 = 12.0;
const FIELD: f32 = WIDE - LABEL - ROW_GAP;
const FIELD_TALL: f32 = 34.0;
const WORDS_TALL: f32 = 128.0;
const CARD_TALL: f32 = 96.0;
const FOOT_KEY: f32 = 96.0;
const FOOT_TALL: f32 = 32.0;

/// The templates a blank slide can be drawn with, in the theme chosen: its own, Blank first,
/// without the one for Bible slides.
fn templates_of(theme: Option<Uuid>, ids: &[Uuid], names: &[Vec<(Uuid, String)>], main: usize) -> Vec<(Uuid, String)> {
    if theme == Some(BLANK_THEME_ID) {
        return Vec::new();
    }
    let bible = sp_model::BUILTIN_TEMPLATES[2].0;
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
        .frame(kit::sheet_frame())
        .anchor(Align2::CENTER_CENTER, [0.0, -30.0])
        .show(ui.ctx(), |ui| {
            ui.set_width(WIDE);
            ui.spacing_mut().item_spacing = vec2(BETWEEN, 0.0);
            if sheet_title_row(ui) {
                decided = Some(false);
            }
            ui.add_space(14.0);
            let from_files = sheet.start == NewStart::Files;
            rows(ui, "new name", |ui| {
                row_name(ui, t("dialogs.new.name", "Name"));
                if from_files {
                    // The file's name is used unless a name is typed and one presentation is made.
                    let named = t("dialogs.new.files.name", "The file\u{2019}s name, unless you type one here");
                    text_field(ui, "file name", &mut sheet.file_name, named).hint(t(
                        "quickhelp.new.file_name",
                        "A name for the presentation made from the files; without one it takes the file\u{2019}s name.",
                    ));
                } else {
                    let name = text_field(ui, "title", &mut sheet.title, "")
                        .hint(t("quickhelp.new.name", "The new presentation\u{2019}s name."));
                    if std::mem::take(&mut sheet.focus) {
                        kit::select_all(ui, name.id, &sheet.title);
                    }
                    if name.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                        decided = Some(true);
                    }
                }
                ui.end_row();
            });
            ui.add_space(16.0);
            ui.label(caption(t("dialogs.new.start", "Start with")));
            ui.add_space(8.0);
            // Three cards of one size: the one chosen is ringed.
            let wide = (WIDE - 2.0 * BETWEEN) / 3.0;
            let (row, _) = ui.allocate_exact_size(vec2(WIDE, CARD_TALL), Sense::hover());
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
                    t("dialogs.new.blank.line", "An empty slide to lay out yourself"),
                    t("quickhelp.new.start.blank", "Start with one empty slide."),
                ),
                (
                    t("dialogs.new.files", "Files"),
                    t("dialogs.new.files.line", "Pictures, a PDF or a presentation file: each one becomes a slide"),
                    t("quickhelp.new.start.files", "Start from pictures, a PDF or a presentation file."),
                ),
            ];
            let selected = sheet.start;
            for (place, (which, (title, line, hint))) in NewStart::ALL.into_iter().zip(cards).enumerate() {
                let at = row.min + vec2(place as f32 * (wide + BETWEEN), 0.0);
                let card = Rect::from_min_size(at, vec2(wide, row.height()));
                if card_in(ui, card, title, line, Some(selected == which), hint) && selected != which {
                    sheet.choose_start(which);
                    ui.ctx().request_repaint();
                }
            }
            ui.add_space(14.0);
            let (under, _) = ui.allocate_exact_size(vec2(WIDE, UNDER), Sense::hover());
            let mut body = ui.new_child(
                egui::UiBuilder::new().id_salt("new start body").max_rect(under).layout(Layout::top_down(Align::Min)),
            );
            body.set_clip_rect(body.clip_rect().intersect(under));
            egui::ScrollArea::vertical().max_height(UNDER).auto_shrink([false, false]).show(
                &mut body,
                |ui| match sheet.start {
                    NewStart::Words => words_start(ui, sheet, &choices),
                    NewStart::Blank => blank_start(ui, sheet, &choices, templates),
                    NewStart::Files => {
                        rows(ui, "new files", |ui| theme_row(ui, sheet, &choices));
                        files = files_start(ui);
                    }
                },
            );
            ui.add_space(18.0);
            if let Some(create) = footer(ui, sheet) {
                decided = Some(create);
            }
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
    let (rect, _) = ui.allocate_exact_size(vec2(LABEL, FIELD_TALL), Sense::hover());
    paint_spaced(
        ui,
        rect.left_center(),
        Align2::LEFT_CENTER,
        &name.to_uppercase(),
        fixed_semibold(10.0),
        TEXT_DIM,
        0.9,
    );
}

fn caption(name: &str) -> egui::RichText {
    egui::RichText::new(name.to_uppercase()).font(fixed_semibold(10.0)).color(TEXT_DIM).extra_letter_spacing(0.9)
}

fn text_field(ui: &mut egui::Ui, salt: &str, text: &mut String, faint: &str) -> egui::Response {
    let id = ui.scope_id().with(salt);
    let (rect, _) = ui.allocate_exact_size(vec2(FIELD, FIELD_TALL), Sense::hover());
    kit::sheet_well(ui.painter(), rect, ui.memory(|memory| memory.has_focus(id)));
    let inner = rect.shrink2(vec2(10.0, 0.0));
    let mut field = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    field.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .hint_text(egui::RichText::new(faint).color(TEXT_FAINT))
            .desired_width(inner.width())
            .min_size(inner.size())
            .margin(egui::Margin::ZERO)
            .align(Align2::LEFT_CENTER)
            .frame(egui::Frame::new())
            .background_color(Color32::TRANSPARENT),
    )
}

fn choice(ui: &mut egui::Ui, salt: &str, shown: &str, hint: &str) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(vec2(FIELD, FIELD_TALL), Sense::hover());
    kit::choice(ui, rect, ui.scope_id().with(salt), shown, ChoiceLook::Sheet).hint(hint)
}

/// The row that chooses the theme for the new presentation.
fn theme_row(ui: &mut egui::Ui, sheet: &mut NewSong, choices: &[(Option<Uuid>, &str)]) {
    row_name(ui, t("dialogs.new_song.theme", "Theme"));
    let shown = choices.iter().find(|(id, _)| *id == sheet.theme).map(|(_, name)| *name).unwrap_or(main_theme_name());
    let hint = t("quickhelp.new.theme", "The theme the new presentation is drawn with.");
    let opener = choice(ui, "new theme", shown, hint);
    choices_menu(&opener, |ui| {
        for &(id, name) in choices {
            if kit::menu_row(ui, Some(sheet.theme == id), None, name).hint(hint).clicked() {
                sheet.choose_theme(id);
            }
            if id == Some(BLANK_THEME_ID) {
                kit::menu_line(ui);
            }
        }
    });
    ui.end_row();
}

fn choices_menu(opener: &egui::Response, contents: impl FnOnce(&mut egui::Ui)) {
    let tall = (opener.ctx.content_rect().height() * 0.45).min(300.0);
    kit::menu(opener, |ui| {
        egui::ScrollArea::vertical().max_height(tall).show(ui, contents);
    });
}

/// The grid the rows under the cards are laid in: a name, then its field.
fn rows(ui: &mut egui::Ui, salt: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(salt).num_columns(2).spacing([ROW_GAP, 10.0]).show(ui, add);
}

/// Starting with words: the words to paste in (the song text format), the theme, and, once
/// there are words, the song's details.
fn words_start(ui: &mut egui::Ui, sheet: &mut NewSong, choices: &[(Option<Uuid>, &str)]) {
    let id = ui.scope_id().with("new words field");
    let (rect, _) = ui.allocate_exact_size(vec2(WIDE, WORDS_TALL), Sense::hover());
    kit::sheet_well(ui.painter(), rect, ui.memory(|memory| memory.has_focus(id)));
    let inside = rect.shrink(1.0);
    let mut well = ui.new_child(egui::UiBuilder::new().max_rect(inside));
    well.set_clip_rect(well.clip_rect().intersect(inside));
    egui::ScrollArea::vertical().max_height(inside.height()).auto_shrink([false, false]).show(&mut well, |ui| {
        let example =
            t("dialogs.new_song.words.example", "[Verse 1]\nThe first slide's lines\n\nThe next slide\n\n[Chorus]\n…");
        let mut layout = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32| {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = width;
            job.append(
                text.as_str(),
                0.0,
                egui::TextFormat { font_id: fixed(13.0), color: TEXT, line_height: Some(19.5), ..Default::default() },
            );
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        ui.add(
            egui::TextEdit::multiline(&mut sheet.words)
                .id(id)
                .font(fixed(13.0))
                .desired_rows(7)
                .desired_width(f32::INFINITY)
                .min_size(vec2(0.0, inside.height()))
                .margin(egui::Margin::symmetric(11, 9))
                .frame(egui::Frame::new())
                .background_color(Color32::TRANSPARENT)
                .layouter(&mut layout)
                .hint_text(egui::RichText::new(example).font(fixed(13.0)).color(TEXT_FAINT)),
        )
        .hint(t(
            "quickhelp.new_song.words",
            "The song\u{2019}s words, if you have them: a blank line starts a new slide.",
        ));
    });
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new(t(
            "dialogs.new_song.syntax",
            "A line in square brackets starts a group; a blank line starts a new slide; -- before a line starts its translation.",
        ))
        .size(11.0)
        .color(TEXT_DIM),
    );
    ui.add_space(12.0);
    let has_words = !sheet.words.trim().is_empty();
    rows(ui, "new words", |ui| {
        theme_row(ui, sheet, choices);
        // A song's details, only once there are words: nothing else has an author to credit.
        if has_words {
            row_name(ui, t("dialogs.new.author", "Author"));
            text_field(ui, "author", &mut sheet.author, "")
                .hint(t("quickhelp.new.author", "Who wrote the song, for its copyright line."));
            ui.end_row();
            row_name(ui, t("dialogs.new.ccli", "CCLI song number"));
            text_field(ui, "ccli", &mut sheet.ccli, "").hint(t(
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
            if names.len() <= 4 {
                let (track, _) = ui.allocate_exact_size(vec2(FIELD, FIELD_TALL), Sense::hover());
                let hints = vec![hint; names.len()];
                if let Some(at) =
                    crate::studio::even_switch(ui, "new template", track, &names, &hints, Some(chosen), font)
                {
                    sheet.template = Some(templates[at].0);
                }
            } else {
                let opener = choice(ui, "new template menu", names[chosen], hint);
                choices_menu(&opener, |ui| {
                    for (at, name) in names.iter().enumerate() {
                        if kit::menu_row(ui, Some(at == chosen), None, name).hint(hint).clicked() {
                            sheet.template = Some(templates[at].0);
                        }
                    }
                });
            }
            ui.end_row();
        }
    });
    ui.add_space(12.0);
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
    ui.add_space(12.0);
    let wide = (WIDE - BETWEEN) / 2.0;
    let (row, _) = ui.allocate_exact_size(vec2(WIDE, CARD_TALL), Sense::hover());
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
        if card_in(ui, card, title, line, None, hint) {
            chosen = Some(which);
        }
    }
    ui.add_space(12.0);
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

fn card_in(ui: &egui::Ui, rect: Rect, title: &str, line: &str, selected: Option<bool>, hint: &str) -> bool {
    let id = ui.scope_id().with(("start card", title));
    let mut look = Key::small().corner(10.0);
    if selected == Some(true) {
        look = Key { top_light: 0.0, ..look.coloured(kit::KEY_HI, Color32::BLACK) };
    }
    let (response, face) = kit::key(ui, rect, id, &look);
    let painter = ui.painter();
    if selected == Some(true) {
        painter.rect_stroke(face, look.corner, Stroke::new(2.0, TEXT), StrokeKind::Inside);
    }
    let mut title_at = face.min + vec2(14.0, 19.0);
    if let Some(on) = selected {
        kit::lamp(ui, title_at + vec2(3.5, 0.0), 7.0, id, on.then_some(kit::HOT), Pace::Lamp);
        title_at.x += 15.0;
    }
    paint_spaced(ui, title_at, Align2::LEFT_CENTER, &title.to_uppercase(), fixed_semibold(11.5), TEXT, 0.805);
    let mut line_job = egui::text::LayoutJob::default();
    line_job.wrap.max_width = face.width() - 28.0;
    line_job.append(
        line,
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(12.0),
            line_height: Some(16.2),
            color: TEXT_DIM,
            ..Default::default()
        },
    );
    let words = ui.fonts_mut(|fonts| fonts.layout_job(line_job));
    painter.with_clip_rect(face.shrink(1.0)).galley(face.min + vec2(14.0, 33.0), words, TEXT_DIM);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    response.hint(hint).clicked()
}

fn sheet_title_row(ui: &mut egui::Ui) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(WIDE, 30.0), Sense::hover());
    kit::sheet_title(ui, row.left_center(), t("dialogs.new", "New Presentation"));
    let close = Rect::from_min_size(row.right_top() - vec2(24.0, 0.0), vec2(30.0, 30.0));
    let response = kit::mark_key(ui, close, ui.scope_id().with("close"), Icon::Close, 11.0, false);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("import.close", "Close")));
    response.hint(t("quickhelp.sheet.close", "Close this window.")).clicked()
}

/// A footer key with its press drawn in place. Create keeps the plain face while idle.
fn footer_key(ui: &egui::Ui, rect: Rect, label: &str, primary: bool, enabled: bool) -> egui::Response {
    let id = ui.scope_id().with(("new footer", primary));
    let mut look = Key::small();
    let mut ink = if enabled { TEXT } else { TEXT_FAINT };
    if primary && enabled {
        look = Key {
            hover: kit::mixed(Color32::WHITE, kit::HOT, 0.12),
            top_light: 0.22,
            ..look.coloured(kit::HOT, kit::mixed(kit::HOT, Color32::BLACK, 0.45))
        };
        ink = Color32::WHITE;
    }
    let (response, face) = if enabled {
        kit::key(ui, rect, id, &look)
    } else {
        (ui.interact(rect, id, Sense::hover()), kit::paint_key(ui, rect, id, &look, false, false))
    };
    paint_spaced(ui, face.center(), Align2::CENTER_CENTER, &label.to_uppercase(), fixed_semibold(11.0), ink, 0.88);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}

fn footer(ui: &mut egui::Ui, sheet: &NewSong) -> Option<bool> {
    let (row, _) = ui.allocate_exact_size(vec2(WIDE, FOOT_TALL), Sense::hover());
    let size = vec2(FOOT_KEY, FOOT_TALL);
    let mut right = row.max.x;
    // Files open their own chooser.
    if sheet.start != NewStart::Files {
        let rect = Rect::from_min_size(pos2(right - FOOT_KEY, row.min.y), size);
        let ready = !sheet.title.trim().is_empty();
        if footer_key(ui, rect, t("dialogs.new_song.create", "Create"), true, ready)
            .hint(t("quickhelp.new.create", "Make the presentation and open its slides."))
            .clicked()
        {
            return Some(true);
        }
        right -= FOOT_KEY + BETWEEN;
    }
    let rect = Rect::from_min_size(pos2(right - FOOT_KEY, row.min.y), size);
    footer_key(ui, rect, t("dialogs.new_song.cancel", "Cancel"), false, true)
        .hint(t("quickhelp.new.cancel", "Close this window without making anything."))
        .clicked()
        .then_some(false)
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
        let mut sheet = NewSong::default();
        sheet.choose_start(NewStart::Blank);
        assert_eq!(sheet.theme, Some(BLANK_THEME_ID));
        assert!(templates(sheet.theme).is_empty());
        sheet.choose_theme(None);
        assert_eq!(sheet.theme, None);
        assert_eq!(templates(None), [(main, "Main template".to_owned())]);
        assert_eq!(templates(Some(front)), [(front, "Front song".to_owned())]);
    }

    #[test]
    fn words_and_files_start_at_main_theme() {
        let mut sheet = NewSong::default();
        assert_eq!((sheet.start, sheet.theme), (NewStart::Words, None));
        for start in [NewStart::Words, NewStart::Files] {
            sheet.choose_start(NewStart::Blank);
            assert_eq!(sheet.theme, Some(BLANK_THEME_ID));
            sheet.choose_start(start);
            assert_eq!((sheet.start, sheet.theme), (start, None));
        }
    }

    #[test]
    fn all_starts_keep_the_same_window_size_and_card_order() {
        #[derive(Default)]
        struct Drawn {
            frame: Option<Rect>,
            create: Option<Rect>,
            wells: Vec<Rect>,
            cards: Vec<Rect>,
            words: Vec<(String, egui::Pos2)>,
        }

        fn walk(shape: &egui::Shape, drawn: &mut Drawn) {
            match shape {
                egui::Shape::Rect(rect) if rect.fill == Color32::from_gray(0x15) => drawn.frame = Some(rect.rect),
                egui::Shape::Rect(rect) if rect.fill == kit::HOT => drawn.create = Some(rect.rect),
                egui::Shape::Rect(rect) if rect.fill == kit::SOCKET => drawn.wells.push(rect.rect),
                egui::Shape::Rect(rect) if [kit::KEY, kit::KEY_HI].contains(&rect.fill) => drawn.cards.push(rect.rect),
                egui::Shape::Text(text) => drawn.words.push((text.galley.text().to_owned(), text.pos)),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, drawn)),
                _ => {}
            }
        }

        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ctx = egui::Context::default();
            crate::studio::apply_style(&ctx);
            let mut sheet =
                NewSong { title: "Example".to_owned(), words: "A line of words".to_owned(), ..Default::default() };
            let mut size = None;
            for start in NewStart::ALL {
                sheet.choose_start(start);
                let mut state = HomeState { new_song_sheet: Some(sheet.clone()), ..HomeState::default() };
                let mut drawn = Drawn::default();
                for _ in 0..3 {
                    let raw = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 700.0))),
                        ..Default::default()
                    };
                    let output = ctx.run_ui(raw, |ui| new_sheet(ui, &mut state));
                    drawn = Drawn::default();
                    output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut drawn));
                    output.drop_without_applying_deltas();
                }
                let frame = drawn.frame.expect("dashboard sheet frame");
                assert_eq!(*size.get_or_insert(frame.size()), frame.size(), "{start:?}");
                assert_eq!(
                    drawn.create.map(|rect| rect.size()),
                    (start != NewStart::Files).then_some(vec2(96.0, 32.0)),
                );
                let text_at = |label: &str| drawn.words.iter().find(|(said, _)| said == label).expect(label).1;
                let [words, blank, files] = ["WORDS", "BLANK SLIDES", "FILES"].map(text_at);
                assert!(words.x < blank.x && blank.x < files.x);
                assert_eq!(words.y, blank.y);
                assert_eq!(words.y, files.y);
                let start_cards: Vec<_> =
                    drawn.cards.iter().filter(|rect| rect.min.y < words.y && rect.max.y > words.y).collect();
                assert_eq!(start_cards.len(), 3);
                for card in &start_cards {
                    assert!((card.height() - 96.0).abs() < 0.01);
                }
                assert!((start_cards[2].max.x - start_cards[0].min.x - 600.0).abs() < 0.01);
                assert!(
                    drawn.cards.iter().any(|rect| rect.size() == vec2(96.0, 32.0) && rect.contains(text_at("CANCEL")))
                );
                let under_top = start_cards[0].max.y + 14.0;
                let cancel = drawn.cards.iter().find(|rect| rect.contains(text_at("CANCEL"))).expect("Cancel key");
                assert!((cancel.min.y - 18.0 - under_top - 284.0).abs() < 0.01);
                if start == NewStart::Words {
                    assert!(drawn.wells.iter().any(|well| well.size() == vec2(600.0, 128.0)));
                }
            }
        });
    }
}
