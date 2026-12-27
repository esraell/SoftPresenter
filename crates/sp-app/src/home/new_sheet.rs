//! The window that New Song (Command-N) and New Slides open: a name, then how to start. **Song**:
//! words typed or pasted (split into slides and parts, as an imported song's are; a reading or a
//! prayer too). New Song opens it there, New Slides at the next one. **Blank slides** (an empty
//! slide with a template if the theme offers one), or **Files** (pictures, a presentation file
//! or a PDF). A song's details (its author and CCLI song number) are asked for only once there
//! are words. Enter in the name creates. Escape or Cancel closes.

use egui::{Align, Align2, Color32, FontId, Layout, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sp_model::Uuid;

use super::{HomeState, NewSong};
use crate::convert::CanDraw;
use crate::deck::ImportAs;
use crate::i18n::{t, tf};
use crate::kept::ListKind;
use crate::kit::{self, ChoiceLook, Key, Pace};
use crate::quick_help::Hint;
use crate::studio::{TEXT, TEXT_DIM, TEXT_FAINT, fixed, fixed_semibold, paint_spaced};
use crate::theme_store::{BLANK_THEME_ID, blank_theme_name, template_name};

/// What files chosen from New Slides become. Either card's file window lets every presentation
/// file be chosen, so none is ever greyed out for being picked under the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlidesChoice {
    /// Slides whose words can be edited, of a file that can be read; any other comes in as pictures.
    ToEdit,
    /// Each slide exactly as it looks, a picture; picture files too.
    Pictures,
}

impl SlidesChoice {
    /// How a presentation chosen this way comes in, where the choice says so.
    fn deck_as(self) -> Option<ImportAs> {
        (self == SlidesChoice::Pictures).then_some(ImportAs::Pictures)
    }

    /// The file window's title, the name of the kinds of file it lists, and their endings.
    pub(crate) fn window(self) -> (&'static str, &'static str, Vec<&'static str>) {
        let mut endings = crate::deck::DECK_ENDINGS.to_vec();
        endings.push(crate::deck::PDF_ENDING);
        match self {
            SlidesChoice::ToEdit => (
                t("notices.dialog.import_presentation", "Import a Presentation"),
                t("notices.dialog.filter.presentations", "Presentations and PDFs"),
                endings,
            ),
            SlidesChoice::Pictures => {
                endings.extend(crate::media::PICTURES);
                (
                    t("notices.dialog.import_as_pictures", "Import Slides as Pictures"),
                    t("notices.dialog.filter.presentations_pictures", "Presentations, PDFs and pictures"),
                    endings,
                )
            }
        }
    }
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
    /// The name offered for what `start` makes.
    pub(crate) fn name_for(&self, start: NewStart) -> &String {
        &self.names[usize::from(start != NewStart::Words)]
    }

    /// Chooses how it starts. A name that is still the one offered goes with it.
    pub(crate) fn choose_start(&mut self, start: NewStart) {
        if self.title == *self.name_for(self.start) {
            self.title = self.name_for(start).clone();
        }
        self.start = start;
        if !self.theme_set {
            self.theme = (start == NewStart::Blank).then_some(BLANK_THEME_ID);
        }
    }

    pub(crate) fn choose_theme(&mut self, theme: Option<Uuid>) {
        self.theme = theme;
        self.theme_set = true;
    }
}

impl NewStart {
    pub const ALL: [NewStart; 3] = [NewStart::Words, NewStart::Blank, NewStart::Files];

    /// The start a word names (a capture run's `SOFTPRESENTER_NEW_SONG=blank`, or
    /// `=blank-theme` for blank slides with Main Theme picked by hand); words for any other.
    pub fn named(name: &str) -> NewStart {
        match name {
            "blank" | "blank-theme" => NewStart::Blank,
            "files" => NewStart::Files,
            _ => NewStart::Words,
        }
    }

    /// What the window makes: its title, and the first name offered.
    pub(crate) fn makes(self) -> &'static str {
        match self {
            NewStart::Words => new_song_words(),
            NewStart::Blank | NewStart::Files => t("dialogs.new.slides", "New Slides"),
        }
    }

    /// Whether what it makes is a song as the library's Songs lists them (`kept::is_song`):
    /// only words make one.
    fn makes_a_song(self, has_words: bool) -> bool {
        self == NewStart::Words && has_words
    }
}

/// New Song's name: the window's, the key's under the list, and the first way to begin.
pub(crate) fn new_song_words() -> &'static str {
    t("dialogs.new.song", "New Song")
}

/// What the Files start asks of the slides made from the files chosen: the name typed, if one
/// was (used when one presentation is made; several are each named after their file), and the
/// playlist listed, which they go into after its open item, the theme chosen, and how a
/// presentation comes in, when that was chosen too.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewFiles {
    pub name: Option<String>,
    pub playlist: Option<crate::PlaylistSpot>,
    pub theme: Option<Uuid>,
    pub deck_as: Option<ImportAs>,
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
/// The room a part's heading has: from 118 to 130 under the window's top, the cards 18 under it.
const CAPTION_TALL: f32 = 12.0;
/// The room down the window, as the design has it: from the title row to the name, from the
/// name to Start with, from there to the cards, from the cards to the part under them, and
/// from that to the keys at the foot.
const AFTER_TITLE: f32 = 14.0;
const AFTER_NAME: f32 = 26.0;
const AFTER_START: f32 = 18.0;
const AFTER_CARDS: f32 = 24.0;
const AFTER_UNDER: f32 = 18.0;
/// The window's height with all of that, the room kept round it, and how far over the middle it
/// stands where there is room. In a lower window the part under the cards is lower, and scrolls.
const TALL: f32 = 620.0;
const ROUND: f32 = 8.0;
const LIFT: f32 = 30.0;
const UNDER_LEAST: f32 = 120.0;
/// How far what is under the cards may reach past its part before it scrolls: a song's three
/// rows end 2 below it, in the design too, in the room before the keys at the foot.
const UNDER_SPARE: f32 = 4.0;
/// A note's line (11 pt at the design's 1.45), and the Template switch (a 16.2 line, 4 round
/// its words and 3 round its pills).
const NOTE_LINE: f32 = 15.95;
const SWITCH_TALL: f32 = 30.2;
/// The words' line in their well (13 pt at 1.5), and the room round them there.
const WORDS_LINE: f32 = 19.5;
const WORDS_PAD: egui::Vec2 = vec2(12.0, 10.0);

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

/// The New Song and New Slides sheet, while it is open.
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
    // The page behind is dimmed, and a click on it does nothing, while the window is open.
    let room = ui.ctx().content_rect().height() - 2.0 * ROUND;
    let under_tall = (UNDER - (TALL - room).max(0.0)).max(UNDER_LEAST);
    let lift = ((room - TALL) / 2.0).clamp(0.0, LIFT);
    kit::sheet(ui.ctx(), egui::Id::unique("New Presentation"), vec2(0.0, -lift), |ui| {
        ui.set_width(WIDE);
        ui.spacing_mut().item_spacing = vec2(BETWEEN, 0.0);
        if sheet_title_row(ui, sheet.start.makes()) {
            decided = Some(false);
        }
        ui.add_space(AFTER_TITLE);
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
                    .hint(t("quickhelp.new.name", "Its name in the library."));
                if std::mem::take(&mut sheet.focus) {
                    kit::select_all(ui, name.id, &sheet.title);
                }
                if name.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    decided = Some(true);
                }
            }
            ui.end_row();
        });
        ui.add_space(AFTER_NAME);
        caption(ui, t("dialogs.new.start", "Start with"));
        ui.add_space(AFTER_START);
        // Three cards of one size: the one chosen is ringed.
        let wide = (WIDE - 2.0 * BETWEEN) / 3.0;
        let (row, _) = ui.allocate_exact_size(vec2(WIDE, CARD_TALL), Sense::hover());
        let cards = [
            (
                t("dialogs.new.card.song", "Song"),
                t("dialogs.new.card.song.line", "Type or paste the words. They are split into slides and parts"),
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
        ui.add_space(AFTER_CARDS);
        let (under, _) = ui.allocate_exact_size(vec2(WIDE, under_tall), Sense::hover());
        let reach = under.with_max_y(under.max.y + UNDER_SPARE);
        let mut body = ui.new_child(
            egui::UiBuilder::new().id_salt("new start body").max_rect(reach).layout(Layout::top_down(Align::Min)),
        );
        body.set_clip_rect(body.clip_rect().intersect(reach));
        egui::ScrollArea::vertical().max_height(reach.height()).auto_shrink([false, false]).show(&mut body, |ui| {
            match sheet.start {
                NewStart::Words => words_start(ui, sheet, &choices),
                NewStart::Blank => blank_start(ui, sheet, &choices, templates),
                NewStart::Files => {
                    rows(ui, "new files", |ui| theme_row(ui, sheet, &choices));
                    let ctx = ui.ctx().clone();
                    files = files_start(ui, sheet.drawn.now(move || ctx.request_repaint()));
                }
            }
        });
        ui.add_space(AFTER_UNDER);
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
            let (playlist, deck_as) = (playlist_listed(state), choice.deck_as());
            state.new_files = Some(NewFiles { name, playlist, theme: asked.theme, deck_as });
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
    row_name_tall(ui, name, FIELD_TALL);
}

/// The name of a row `tall` high (the Template switch's is lower than a field's).
fn row_name_tall(ui: &mut egui::Ui, name: &str, tall: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(LABEL, tall), Sense::hover());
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

/// A note under a part: 11 pt in the design's line, wrapped to the window.
fn note(ui: &mut egui::Ui, words: &str) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = WIDE;
    let format = egui::TextFormat {
        font_id: FontId::proportional(11.0),
        line_height: Some(NOTE_LINE),
        color: TEXT_DIM,
        ..Default::default()
    };
    job.append(words, 0.0, format);
    ui.label(job);
}

/// A part's heading ("START WITH"), in the design's 12 pt of room whatever the face's own line
/// is, so what is under it stands where the design puts it with any face.
fn caption(ui: &mut egui::Ui, name: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(WIDE, CAPTION_TALL), Sense::hover());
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

/// What a field says while it is empty, in the faint ink. Laid out here, because the text box
/// gives a hint handed to it as plain words its style's ink instead.
fn faint_words(words: &str) -> egui::text::LayoutJob {
    egui::text::LayoutJob::simple_singleline(words.to_owned(), FontId::proportional(13.0), TEXT_FAINT)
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
            .hint_text(faint_words(faint))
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
    let hint = t("quickhelp.new.theme", "The theme its slides are drawn with.");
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
        // The words and the example said while there are none: one face, one line.
        let lines = |text: &str, ink: Color32, width: f32| {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = width;
            let format = egui::TextFormat {
                font_id: fixed(13.0),
                color: ink,
                line_height: Some(WORDS_LINE),
                ..Default::default()
            };
            job.append(text, 0.0, format);
            job
        };
        let mut layout = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32| {
            ui.fonts_mut(|fonts| fonts.layout_job(lines(text.as_str(), TEXT, width)))
        };
        // The room round the words is the frame's: the text box takes no margin of its own once
        // it is given a frame. A hint laid out here keeps its own ink (the text box gives any
        // other its style's).
        let pad = WORDS_PAD - vec2(1.0, 1.0);
        ui.add(
            egui::TextEdit::multiline(&mut sheet.words)
                .id(id)
                .font(fixed(13.0))
                .desired_rows(7)
                .desired_width(f32::INFINITY)
                .min_size(vec2(0.0, inside.height()))
                .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(pad.x as i8, pad.y as i8)))
                .background_color(Color32::TRANSPARENT)
                .layouter(&mut layout)
                .hint_text(lines(example, TEXT_FAINT, f32::INFINITY)),
        )
        .hint(t(
            "quickhelp.new_song.words",
            "The song\u{2019}s words, if you have them: a blank line starts a new slide.",
        ));
    });
    ui.add_space(8.0);
    note(
        ui,
        t(
            "dialogs.new_song.syntax",
            "A line in square brackets starts a group; a blank line starts a new slide; -- before a line starts its translation.",
        ),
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
    let hint = t("quickhelp.new.template", "The template the first slide is drawn with.");
    rows(ui, "new blank", |ui| {
        theme_row(ui, sheet, choices);
        let templates = templates(sheet.theme);
        let chosen = sheet.template.and_then(|id| templates.iter().position(|(have, _)| *have == id)).unwrap_or(0);
        if templates.len() > 1 {
            let names: Vec<&str> = templates.iter().map(|(_, name)| name.as_str()).collect();
            let font = FontId::proportional(12.0);
            let switch = names.len() <= 4;
            row_name_tall(ui, t("dialogs.new.template", "Template"), if switch { SWITCH_TALL } else { FIELD_TALL });
            if switch {
                let (track, _) = ui.allocate_exact_size(vec2(FIELD, SWITCH_TALL), Sense::hover());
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
    note(
        ui,
        t("dialogs.new.blank.more", "It starts with one slide. Add more, and what goes on them, in the Edit view."),
    );
}

/// Starting with files: each card opens the corresponding file window. Says which was pressed.
/// `can` is what this computer can make pictures of, once known: a card never offers what can't
/// come of it here, and says what to do instead.
fn files_start(ui: &mut egui::Ui, can: Option<CanDraw>) -> Option<SlidesChoice> {
    let mut chosen = None;
    ui.add_space(12.0);
    let wide = (WIDE - BETWEEN) / 2.0;
    let (row, _) = ui.allocate_exact_size(vec2(WIDE, CARD_TALL), Sense::hover());
    let none = can.is_some_and(CanDraw::no_app);
    let to_edit = if none {
        t("import.to_edit.line_alone", "From a .pptx, .ppsx or .pptm file. Save any other kind as .pptx first")
    } else {
        t(
            "import.to_edit.line",
            "From a .pptx, .ppsx or .pptm file. Any other kind chosen here comes in as pictures too",
        )
    };
    let pictures = match can {
        Some(can) if can.no_app() && can.pdf => t(
            "import.slides_as_pictures.line_no_app",
            "No app on this computer can draw a presentation. Save it as a PDF and choose that here, or choose pictures",
        ),
        Some(can) if can.no_app() => t(
            "import.slides_as_pictures.line_only_pictures",
            "This computer can\u{2019}t draw a presentation or a PDF. Save the slides as pictures and choose those here",
        ),
        _ => t(
            "import.slides_as_pictures.line",
            "Exactly like the original; the words can\u{2019}t be edited. A presentation, a PDF or pictures",
        ),
    };
    let cards = [
        (
            SlidesChoice::ToEdit,
            t("import.to_edit", "Slides you can edit"),
            to_edit,
            t("quickhelp.new.to_edit", "Choose a presentation file to make slides from, with words you can edit."),
        ),
        (
            SlidesChoice::Pictures,
            t("import.slides_as_pictures", "Slides as pictures"),
            pictures,
            t(
                "quickhelp.new.slides_as_pictures",
                "Choose a presentation, a PDF or pictures: each slide comes in as a picture, exactly as it looks.",
            ),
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
    note(
        ui,
        t(
            "dialogs.new.files.more",
            "Each opens a window to choose the files in. A name typed above is used when one presentation is made.",
        ),
    );
    ui.add_space(6.0);
    note(
        ui,
        t(
            "dialogs.new.files.pictures",
            "Pictures chosen together become one presentation, a slide each, in the order their names number them.",
        ),
    );
    let others = can.map(CanDraw::others).unwrap_or_default();
    if !others.is_empty() {
        ui.add_space(6.0);
        note(
            ui,
            &tf(
                "dialogs.new.files.not_drawn",
                "No app on this computer can draw these files: {endings}. Save one as a PDF first.",
                &[("endings", &others.join(", "))],
            ),
        );
    }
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
    // 12 above the name's 13 pt line, and 7 between it and the words under it.
    let mut title_at = face.min + vec2(14.0, 18.5);
    if let Some(on) = selected {
        kit::lamp(ui, title_at + vec2(3.5, 0.0), 7.0, id, on.then_some(kit::HOT), Pace::Lamp);
        title_at.x += 15.0;
    }
    paint_spaced(
        ui,
        title_at,
        Align2::LEFT_CENTER,
        &title.to_uppercase(),
        crate::studio::fixed_bold(11.5),
        TEXT,
        0.805,
    );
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
    painter.with_clip_rect(face.shrink(1.0)).galley(face.min + vec2(14.0, 32.0), words, TEXT_DIM);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    response.hint(hint).clicked()
}

fn sheet_title_row(ui: &mut egui::Ui, title: &str) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(WIDE, 30.0), Sense::hover());
    kit::sheet_title(ui, row.left_center(), title);
    let close = Rect::from_min_size(row.right_top() - vec2(24.0, 0.0), vec2(30.0, 30.0));
    let response = kit::sheet_close(ui, close, ui.scope_id().with("close"));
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
            .hint(t("quickhelp.new.create", "Make it and open its slides."))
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
                let [words, blank, files] = ["SONG", "BLANK SLIDES", "FILES"].map(text_at);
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
                let under_top = start_cards[0].max.y + 24.0;
                let cancel = drawn.cards.iter().find(|rect| rect.contains(text_at("CANCEL"))).expect("Cancel key");
                assert!((cancel.min.y - 18.0 - under_top - 284.0).abs() < 0.01);
                if start == NewStart::Words {
                    assert!(drawn.wells.iter().any(|well| well.size() == vec2(600.0, 128.0)));
                }
            }
        });
    }

    /// Every rectangle and every run of words the window draws, with where the words may show.
    #[derive(Default)]
    struct Parts {
        rects: Vec<(Rect, Color32)>,
        words: Vec<(String, Rect, Rect)>,
    }

    impl Parts {
        fn walk(&mut self, shape: &egui::Shape, clip: Rect) {
            match shape {
                egui::Shape::Rect(rect) => self.rects.push((rect.rect, rect.fill)),
                egui::Shape::Text(text) => {
                    let place = Rect::from_min_size(text.pos, text.galley.size());
                    self.words.push((text.galley.text().to_owned(), place, clip));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| self.walk(shape, clip)),
                _ => {}
            }
        }

        fn rect(&self, fill: Color32, size: egui::Vec2) -> Rect {
            let close = |rect: &Rect| (rect.size() - size).abs().max_elem() < 0.05;
            let found = self.rects.iter().find(|(rect, colour)| *colour == fill && close(rect));
            found.unwrap_or_else(|| panic!("a {fill:?} part of {size:?}")).0
        }

        fn said(&self, words: &str) -> Rect {
            self.words.iter().find(|(said, ..)| said.starts_with(words)).unwrap_or_else(|| panic!("{words} is drawn")).1
        }
    }

    /// The window drawn with `sheet` in it, once it has settled, and its frame's dark face.
    fn parts_of(sheet: NewSong) -> (Parts, Rect) {
        parts_in(sheet, vec2(1440.0, 900.0))
    }

    /// The same in an operator's window of `screen`.
    fn parts_in(sheet: NewSong, screen: egui::Vec2) -> (Parts, Rect) {
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let (two, one) = (Uuid::new_v4(), Uuid::new_v4());
        let mut state = HomeState {
            new_song_sheet: Some(sheet),
            template_names: vec![vec![(two, "Two languages".to_owned()), (one, "One language".to_owned())]],
            ..HomeState::default()
        };
        let mut parts = Parts::default();
        for _ in 0..4 {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, screen)),
                ..Default::default()
            };
            let output = ctx.run_ui(raw, |ui| new_sheet(ui, &mut state));
            parts = Parts::default();
            output.shapes.iter().for_each(|clipped| parts.walk(&clipped.shape, clipped.clip_rect));
            output.drop_without_applying_deltas();
        }
        let frame = parts.rects.iter().find(|(_, fill)| *fill == Color32::from_gray(0x15)).expect("the dark window").0;
        // The face is inside the frame's 1 pt line.
        (parts, frame.shrink(1.0))
    }

    /// The design's places, down the window (README 6d, the prototype's `.dk-sheet` and `.np-*`):
    /// a face 636 × 618 for every start, the title row from 14, the name from 58, Start with at
    /// 118, the cards from 148, the part under them from 268 and the keys from 570, 16 above the
    /// foot. Measured from the face's corner; no width of any words is asked.
    #[test]
    fn the_window_keeps_the_designs_places_for_every_start() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let near = |a: f32, b: f32| (a - b).abs() < 0.05;
            for (start, by_hand) in
                [(NewStart::Words, false), (NewStart::Blank, false), (NewStart::Blank, true), (NewStart::Files, false)]
            {
                let mut sheet = NewSong { title: "Example".to_owned(), ..Default::default() };
                sheet.choose_start(start);
                if by_hand {
                    sheet.choose_theme(None);
                }
                let (parts, face) = parts_of(sheet);
                let at = |rect: Rect| rect.min - face.min;
                let middle = |rect: Rect| rect.center().y - face.min.y;
                assert_eq!(face.size(), vec2(636.0, 618.0), "{start:?}");
                // The title, and the close key 12 from the right.
                let title = if start == NewStart::Words { "NEW SONG" } else { "NEW SLIDES" };
                assert!(near(at(parts.said(title)).x, 18.0));
                assert!(near(middle(parts.said(title)), 29.0));
                // The name: its row's name at the left, its field 452 wide from 166.
                assert!(near(middle(parts.said("NAME")), 75.0));
                let name = parts.rect(kit::SOCKET, vec2(452.0, 34.0));
                assert_eq!(at(name), vec2(166.0, 58.0));
                assert!(near(middle(parts.said("START WITH")), 124.0), "{}", middle(parts.said("START WITH")));
                // The three cards: 96 tall from 148, the names 18.5 down beside their lamps, the
                // lines 32 down.
                let name_of = |words: &str| parts.said(words);
                let card = parts
                    .rects
                    .iter()
                    .map(|(rect, _)| *rect)
                    .find(|rect| near(rect.height(), 96.0) && rect.contains(name_of("SONG").center()))
                    .expect("the Song card");
                assert_eq!(at(card), vec2(18.0, 148.0));
                assert!(near(name_of("SONG").center().y - card.min.y, 18.5));
                assert!(near(name_of("SONG").min.x - card.min.x, 29.0));
                assert_eq!(name_of("Type or paste the words").min - card.min, vec2(14.0, 32.0));
                // The keys at the foot, 16 above the face's foot, whatever is under the cards.
                let cancel = parts.said("CANCEL");
                assert!(near(middle(cancel), 586.0), "{start:?}: {}", middle(cancel));
                let theme = parts.said("THEME");
                match (start, by_hand) {
                    (NewStart::Words, _) => {
                        let well = parts.rect(kit::SOCKET, vec2(600.0, 128.0));
                        assert_eq!(at(well), vec2(18.0, 268.0));
                        // The example, 12 in and 10 down, a 19.5 line apart.
                        let (_, example, _) =
                            parts.words.iter().find(|(said, ..)| said.starts_with("[Verse 1]")).expect("the example");
                        assert_eq!(example.min - well.min, WORDS_PAD);
                        assert!((example.height() / 7.0 - WORDS_LINE).abs() <= 0.5, "{}", example.height());
                        // The note 8 under the well in its line, and the Theme row 12 under that.
                        let note = parts.said("A line in square brackets");
                        assert!(near(note.min.y - well.max.y, 8.0));
                        assert!((note.height() - NOTE_LINE).abs() <= 0.5, "{}", note.height());
                        assert!((middle(theme) - (431.95 + 17.0)).abs() <= 0.5, "{}", middle(theme));
                    }
                    (NewStart::Blank, false) => {
                        assert!(near(middle(theme), 285.0));
                        assert!(!parts.words.iter().any(|(said, ..)| said == "TEMPLATE"));
                        assert!(near(parts.said("It starts with one slide").min.y - face.min.y, 314.0));
                    }
                    (NewStart::Blank, true) => {
                        // The switch: 30.2 tall, 10 under the Theme row, its name level with it.
                        let track = parts.rects.iter().map(|(rect, _)| *rect).find(|rect| {
                            near(rect.width(), 452.0)
                                && rect.min.y > name.max.y + 200.0
                                && near(rect.min.y - face.min.y, 312.0)
                        });
                        let track = track.expect("the Template switch");
                        assert!(near(track.height(), SWITCH_TALL), "{}", track.height());
                        assert!(near(parts.said("TEMPLATE").center().y, track.center().y));
                        assert!(near(parts.said("It starts with one slide").min.y - track.max.y, 12.0));
                    }
                    _ => {
                        assert!(near(middle(theme), 285.0));
                        // The two cards side by side, one size, 8 between them.
                        let cards = ["SLIDES YOU CAN EDIT", "SLIDES AS PICTURES"].map(|name| {
                            let name = parts.said(name);
                            let mut rects = parts.rects.iter().map(|(rect, _)| *rect);
                            let card = rects.find(|rect| near(rect.height(), 96.0) && rect.contains(name.center()));
                            let card = card.expect("the card");
                            assert!(near(name.min.x - card.min.x, 14.0));
                            assert_eq!(card.width(), 296.0);
                            card
                        });
                        assert_eq!((at(cards[0]), at(cards[1])), (vec2(18.0, 314.0), vec2(322.0, 314.0)));
                        assert!(near(parts.said("Each opens a window").min.y - cards[0].max.y, 12.0));
                    }
                }
            }
        });
    }

    /// New Song and New Slides are one window: its title and the name offered say what the card
    /// chosen makes. A name typed stays.
    #[test]
    fn the_title_and_the_name_offered_go_with_the_card_chosen() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let names = ["New Song 2".to_owned(), "New Slides".to_owned()];
            let mut sheet = NewSong { title: names[0].clone(), names, ..Default::default() };
            for (start, name, title) in [
                (NewStart::Blank, "New Slides", "NEW SLIDES"),
                (NewStart::Files, "New Slides", "NEW SLIDES"),
                (NewStart::Words, "New Song 2", "NEW SONG"),
            ] {
                sheet.choose_start(start);
                assert_eq!(sheet.title, name, "{start:?}");
                let (parts, face) = parts_of(sheet.clone());
                assert!(face.contains_rect(parts.said(title)), "{start:?}");
            }
            sheet.title = "Harvest".to_owned();
            for start in NewStart::ALL {
                sheet.choose_start(start);
                assert_eq!(sheet.title, "Harvest", "{start:?}");
            }
        });
    }

    /// The smallest window the app is used in (951 × 540, laid out at 90%): the whole sheet is in
    /// it for every start and in every language, its title and its foot's keys too.
    #[test]
    fn the_window_is_whole_in_the_smallest_operators_window() {
        use crate::i18n::{Language, with_language};
        let screen = vec2(951.0, 540.0) / 0.9;
        for language in Language::ALL {
            with_language(language, || {
                for start in NewStart::ALL {
                    let mut sheet =
                        NewSong { title: "Example".to_owned(), words: "A line".to_owned(), ..Default::default() };
                    sheet.choose_start(start);
                    let (parts, face) = parts_in(sheet, screen);
                    let what = format!("{language:?} {start:?}");
                    assert!(Rect::from_min_size(egui::Pos2::ZERO, screen).contains_rect(face), "{what}: {face:?}");
                    for words in [start.makes(), t("dialogs.new_song.cancel", "Cancel")] {
                        let said = parts.said(&words.to_uppercase());
                        assert!(face.contains_rect(said), "{what}: {words} at {said:?} in {face:?}");
                    }
                }
            });
        }
    }

    fn files_sheet(can: CanDraw) -> NewSong {
        let mut sheet = NewSong {
            title: "Example".to_owned(),
            file_name: " Harvest ".to_owned(),
            drawn: crate::convert::Drawn::known(can),
            ..Default::default()
        };
        sheet.choose_start(NewStart::Files);
        sheet
    }

    const EVERY: CanDraw = CanDraw { pptx: true, key: true, odp: true, pdf: true };
    const NO_APP: CanDraw = CanDraw { pptx: false, key: false, odp: false, pdf: true };
    const ONLY_PICTURES: CanDraw = CanDraw { pdf: false, ..NO_APP };

    /// The Files start in every language, on a computer with every app, some and none: each
    /// card's words are inside it, the cards don't touch, and the notes under them are whole
    /// without scrolling.
    #[test]
    fn every_file_cards_words_fit_it_in_every_language() {
        use crate::i18n::{Language, with_language};
        let some = CanDraw { key: false, odp: false, ..EVERY };
        for (language, can) in
            Language::ALL.into_iter().flat_map(|l| [EVERY, some, NO_APP, ONLY_PICTURES].map(|c| (l, c)))
        {
            with_language(language, || {
                let (parts, face) = parts_of(files_sheet(can));
                let names =
                    [t("import.to_edit", "Slides you can edit"), t("import.slides_as_pictures", "Slides as pictures")];
                let cards = names.map(|name| {
                    let upper = name.to_uppercase();
                    let (_, title, _) = parts.words.iter().find(|(said, ..)| *said == upper).expect("the card's name");
                    let mut round = parts.rects.iter().map(|(rect, _)| *rect).filter(|rect| rect.contains_rect(*title));
                    let card = round.find(|rect| (rect.height() - CARD_TALL).abs() < 0.05).expect("the card");
                    let inside: Vec<_> = parts.words.iter().filter(|(_, at, _)| card.contains(at.min)).collect();
                    assert_eq!(inside.len(), 2, "{language:?}: a name and a line in {name}");
                    for (said, at, _) in inside {
                        assert!(card.contains_rect(*at), "{language:?} {can:?}: {said:?} at {at:?} in {card:?}");
                    }
                    card
                });
                assert!(!cards[0].expand(1.0).intersects(cards[1]));
                assert_eq!(cards[0].size(), cards[1].size());
                let foot = parts.said(&t("dialogs.new_song.cancel", "Cancel").to_uppercase()).min.y;
                let under = |at: &Rect| at.min.y > cards[0].max.y + 1.0 && at.max.y < foot;
                let notes: Vec<_> = parts.words.iter().filter(|(_, at, _)| under(at)).collect();
                assert_eq!(notes.len(), if can == some { 3 } else { 2 }, "{language:?}: {notes:?}");
                for (said, at, clip) in notes {
                    assert!(clip.contains_rect(*at) && face.contains_rect(*at), "{language:?}: {said:?} at {at:?}");
                }
            });
        }
    }

    /// Before a file is chosen, the cards say what this computer can't do, and what to do instead;
    /// until that is known they say the usual.
    #[test]
    fn the_cards_say_beforehand_that_no_app_here_draws_a_presentation() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let words = |can| {
                let (parts, _) = parts_of(files_sheet(can));
                parts.words.into_iter().map(|(said, ..)| said).collect::<Vec<_>>().join("\n")
            };
            assert!(words(EVERY).contains("Exactly like the original"));
            assert!(!words(EVERY).contains("No app"));
            let none = words(NO_APP);
            assert!(none.contains("No app on this computer can draw a presentation. Save it as a PDF"), "{none}");
            assert!(!none.contains("A presentation, a PDF") && !none.contains("comes in as pictures"), "{none}");
            let pictures = words(ONLY_PICTURES);
            assert!(pictures.contains("can\u{2019}t draw a presentation or a PDF. Save the slides as pictures"));
            assert!(!pictures.contains("Save it as a PDF"), "{pictures}");
            let some = words(CanDraw { key: false, ..EVERY });
            assert!(some.contains("Exactly like the original") && some.contains("draw these files: .key."), "{some}");
            assert_eq!(some.matches(".key").count(), 1, "only the note names what can't be drawn: {some}");
            let mut sheet = files_sheet(EVERY);
            sheet.drawn = crate::convert::Drawn::default();
            let (parts, _) = parts_of(sheet);
            assert!(parts.words.iter().any(|(said, ..)| said.starts_with("Exactly like the original")));
        });
    }

    /// No file a volunteer has a presentation in is greyed out in either card's window; the one
    /// for pictures lists picture files too.
    #[test]
    fn both_file_windows_let_every_presentation_be_chosen() {
        let presentations = ["pptx", "ppsx", "pptm", "ppsm", "potx", "key", "odp", "ppt", "pps", "pdf"];
        for choice in [SlidesChoice::ToEdit, SlidesChoice::Pictures] {
            let (_, _, endings) = choice.window();
            for ending in presentations {
                assert!(endings.contains(&ending), "{choice:?}: a .{ending} can't be chosen");
            }
        }
        let (_, _, endings) = SlidesChoice::Pictures.window();
        for ending in crate::media::PICTURES {
            assert!(endings.contains(&ending), "a .{ending} can't be chosen");
        }
    }

    /// Pressing a card asks for what it says, with the name typed.
    #[test]
    fn the_card_for_slides_as_pictures_asks_for_pictures() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            for (name, choice, deck_as) in [
                ("SLIDES YOU CAN EDIT", SlidesChoice::ToEdit, None),
                ("SLIDES AS PICTURES", SlidesChoice::Pictures, Some(ImportAs::Pictures)),
            ] {
                let sheet = files_sheet(EVERY);
                let place = parts_of(sheet.clone()).0.said(name).center();
                let ctx = egui::Context::default();
                crate::studio::apply_style(&ctx);
                let mut state = HomeState { new_song_sheet: Some(sheet), ..HomeState::default() };
                let button = |pressed| egui::Event::PointerButton {
                    pos: place,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                let moved = egui::Event::PointerMoved(place);
                for events in [vec![], vec![], vec![moved], vec![button(true)], vec![button(false)]] {
                    let raw = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1440.0, 900.0))),
                        events,
                        ..Default::default()
                    };
                    ctx.run_ui(raw, |ui| new_sheet(ui, &mut state)).drop_without_applying_deltas();
                }
                assert_eq!(state.slides_choice, Some(choice), "{name}");
                let asked = state.new_files.take().expect("what the window asked of the files");
                assert_eq!((asked.name.as_deref(), asked.deck_as), (Some("Harvest"), deck_as), "{name}");
                assert!(state.new_song_sheet.is_none());
            }
        });
    }

    /// The page behind is dimmed: 60% black over the whole of the operator's window, drawn
    /// before the dark window, for every start. The window's face is not dimmed.
    #[test]
    fn the_whole_page_behind_the_window_is_dimmed() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            assert_eq!(kit::SHEET_DIM, Color32::from_black_alpha(153), "60% black, the design's");
            for start in NewStart::ALL {
                let mut sheet = NewSong { title: "Example".to_owned(), ..Default::default() };
                sheet.choose_start(start);
                let (parts, face) = parts_of(sheet);
                let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1440.0, 900.0));
                // The window's own shadow is the same black: the dim is the one over the whole window.
                let dims: Vec<usize> = parts
                    .rects
                    .iter()
                    .enumerate()
                    .filter(|(_, (rect, fill))| *fill == kit::SHEET_DIM && *rect == screen)
                    .map(|(at, _)| at)
                    .collect();
                assert_eq!(dims.len(), 1, "{start:?}: one dim over the whole window");
                let frame = parts.rects.iter().position(|(_, fill)| *fill == Color32::from_gray(0x15));
                assert!(dims[0] < frame.expect("the dark window"), "{start:?}: the dim is under the window");
                assert!(screen.contains_rect(face));
            }
        });
    }

    /// With words there are three rows under the note. They end 2 below their part, as in the
    /// design, and are drawn whole: nothing is cut and nothing scrolls.
    #[test]
    fn a_songs_details_are_drawn_whole_under_the_words() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let sheet = NewSong { title: "Example".to_owned(), words: "A line".to_owned(), ..Default::default() };
            let (parts, face) = parts_of(sheet);
            let fields: Vec<Rect> = parts
                .rects
                .iter()
                .filter(|(rect, fill)| *fill == kit::SOCKET && rect.size() == vec2(452.0, 34.0))
                .map(|(rect, _)| *rect)
                .collect();
            // The name, the theme, the author and the CCLI song number.
            assert_eq!(fields.len(), 4);
            let last = fields.iter().map(|rect| rect.max.y).fold(f32::MIN, f32::max) - face.min.y;
            assert!((268.0 + 284.0..=268.0 + 284.0 + UNDER_SPARE).contains(&last), "{last}");
            let (_, ccli, clip) =
                parts.words.iter().find(|(said, ..)| said == "CCLI SONG NUMBER").expect("the CCLI row's name");
            assert!(clip.max.y >= last + face.min.y, "the last field is inside what may show");
            assert!(clip.contains_rect(*ccli));
            // The keys stay where they are for every start.
            assert!((parts.said("CANCEL").center().y - face.min.y - 586.0).abs() < 0.05);
        });
    }
}
