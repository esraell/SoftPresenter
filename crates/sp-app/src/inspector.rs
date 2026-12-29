//! The Edit view's right-hand panel: the settings of what is picked, in tabs that follow it (the
//! object's own tab, named for what it is, then Box and Animation). Every row is a caption in
//! small capitals at the left and its controls after it; a row that belongs to a switch on the
//! same tab stays while the switch is off, greyed, so nothing moves on a click.

use egui::{Align, Align2, Color32, FontId, Frame, Layout, Rect, Sense, Stroke, pos2, vec2};
use sp_model::paragraphs::WholeBox;
use sp_model::{
    Align as TextAlign, BoxStyle, Caps, ClockFormat, ClockHours, LineTransform, MediaItem, ObjectKind, Rgba,
    SLIDE_HEIGHT, SLIDE_WIDTH, Scaling, StageWords, TextStyle, Theme, TimerFormat, VAlign,
};
use sp_render::object_frame;

use crate::editor::{FARTHEST, MIN_SIDE};
use crate::home::HomeState;
use crate::i18n::{t, tf, tk};
use crate::quick_help::Hint;
use crate::recent_fonts::{self, FontLists};

const PANEL: Color32 = crate::studio::PANEL;
/// What is chosen: grey, as the rest of the app.
const BLUE: Color32 = crate::studio::SELECTED;
const CONTROL: Color32 = Color32::from_rgb(45, 45, 45);
/// Fields and menus in an object's tabs: a step lighter than the panel.
const WELL: Color32 = crate::studio::CARD;
const FIELD: Color32 = Color32::from_rgb(20, 20, 20);
const RULE: Color32 = Color32::from_rgb(50, 50, 50);
const INK: Color32 = Color32::from_gray(235);
const DIM: Color32 = Color32::from_gray(150);
/// Space above and below the controls in the scrolling body.
const TOP: f32 = 8.0;
const BOTTOM: f32 = 10.0;
const ROW: f32 = 24.0;
/// The width of the panel and of the controls inside it. Rows are sized from this, not from
/// the space they find, so a row can never push the panel wider.
const PANEL_WIDTH: f32 = crate::studio::RIGHT_WIDTH - 20.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InspectorTab {
    /// The object's own tab: Text, Shape, Picture, Web Page, NDI Source and so on.
    #[default]
    Own,
    Box,
    Animation,
}

/// What the panel remembers between frames.
#[derive(Debug, Default)]
pub struct InspectorState {
    pub tab: InspectorTab,
    /// The look taken by Copy Style, for Paste Style.
    pub copied_style: Option<TextStyle>,
    /// The words' look with what was chosen in the frame being drawn, also what the box shown had
    /// already (see [`crate::editor::Chosen`]). `None`: nothing was.
    pub chosen_look: Option<BoxStyle>,
    /// Keep the shape of the box when its width or height is typed.
    pub lock_shape: bool,
    /// True while the slide's notes are open under the inspector.
    pub notes_open: bool,
    /// What has been typed to narrow the list of fonts.
    pub font_search: String,
    /// Set when a control styled the words selected on the slide, so the field being typed in
    /// takes the keyboard back with the same words selected.
    pub refocus_typing: bool,
    /// Set when the change just made is a step of its own for Undo.
    pub new_step: bool,
    /// A− or A+ was pressed beside Size: how much to step every size by (slide units).
    pub size_step: f32,
    /// The address field of a web page box just added (see [`web_address`]), for the Edit view's
    /// keys, which are read before the panel is drawn.
    pub address: Option<AddressField>,
    /// The text field in the panel that had the keyboard when it was last drawn, if one had: an
    /// Escape that takes the keyboard out of it is its alone (see `edit_view`).
    pub field_with_keys: Option<egui::Id>,
    /// The boxes picked when the ramp to the gradient was last shown at the end of Behind for a
    /// box that shows a picture (one saved with a gradient by an older version): it stays while
    /// the same boxes are picked, though the gradient is then set to its plain colour, so no
    /// swatch moves.
    pub gradient_ramp_for: Vec<sp_model::Uuid>,
    /// The small panel open over the rows, if one is (see [`Panel`]), and the tab and the boxes
    /// it was opened for: another tab or another pick closes it.
    pub panel: Option<Panel>,
    pub panel_for: (InspectorTab, Vec<sp_model::Uuid>),
    /// The name typed for a new kind of words, in the Holds menu of a template's box.
    pub new_kind: String,
}

/// What is set once and then left alone opens from a key on its own row, as a small panel laid
/// over the rows under it (or over those above it): no row moves or changes size when one opens.
/// One is open at a time; its key again, its ×, a click outside it or Escape closes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Panel {
    /// The words' colour running to a second one: from the last swatch of the Text tab's Colour.
    TextGradient,
    /// The words' outline: its width and colour.
    TextOutline,
    /// The words' shadow: its throw, opacity and colour.
    TextShadow,
    /// The box's margins, and the room after a paragraph and under the baseline.
    Spacing,
    /// How the lines are broken, their bullets, scrolling, and the band behind them.
    Lines,
    /// The box's own colour running to a second one: from the last swatch of Behind, or of a
    /// shape's Fill.
    BehindGradient,
    /// The line round a box or a shape: its width and colour (the Box tab's Effects, or a
    /// shape's own tab).
    BoxOutline,
    /// The shadow under a box: its throw, opacity and colour (the Box tab).
    BoxShadow,
    /// How an object comes on: from where, when it starts, how long it lasts (the Animation tab).
    BuildIn,
    /// How an object goes off: to where, how long it lasts (the Animation tab).
    BuildOut,
}

/// A web page box's address field, as the Edit view's Delete and Undo need it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AddressField {
    /// The box.
    pub object: sp_model::Uuid,
    /// The field, as the toolkit knows it when it has the keyboard.
    pub field: egui::Id,
    /// The field has the keyboard only because the box was just added, ready for the address:
    /// nothing has been typed in it since, and it hasn't been clicked. Delete, Backspace and
    /// Undo are then still for the box.
    pub given: bool,
}

/// How far A− and A+ move a size, in slide units.
const SIZE_STEP: f32 = 4.0;

const WEIGHTS: [(u16, (&str, &str)); 9] = [
    (100, tk("inspector.weight.thin", "Thin")),
    (200, tk("inspector.weight.extra_light", "Extra Light")),
    (300, tk("inspector.weight.light", "Light")),
    (400, tk("inspector.weight.regular", "Regular")),
    (500, tk("inspector.weight.medium", "Medium")),
    (600, tk("inspector.weight.semibold", "Semibold")),
    (700, tk("inspector.weight.bold", "Bold")),
    (800, tk("inspector.weight.heavy", "Heavy")),
    (900, tk("inspector.weight.black", "Black")),
];

fn weight_name(weight: u16) -> &'static str {
    WEIGHTS
        .iter()
        .min_by_key(|(w, _)| w.abs_diff(weight))
        .map_or(t("inspector.weight.regular", "Regular"), |&(_, (key, english))| t(key, english))
}

/// A fill's kind in the language set (sp-model keeps the English).
fn gradient_name(kind: sp_model::GradientKind) -> &'static str {
    match kind {
        sp_model::GradientKind::None => t("inspector.gradient.none", "Color"),
        sp_model::GradientKind::Linear => t("inspector.gradient.linear", "Linear Gradient"),
        sp_model::GradientKind::Radial => t("inspector.gradient.radial", "Radial Gradient"),
    }
}

/// How a picture sits in its place, in the language set.
fn fit_name(fit: sp_model::ImageFit) -> &'static str {
    match fit {
        sp_model::ImageFit::Fit => t("inspector.fit.fit", "Fit"),
        sp_model::ImageFit::Fill => t("inspector.fit.fill", "Fill"),
        sp_model::ImageFit::Stretch => t("inspector.fit.stretch", "Stretch"),
    }
}

/// What a text box can be linked to, in the language set.
pub fn link_name(link: sp_model::TextLink) -> &'static str {
    use sp_model::TextLink;
    match link {
        TextLink::Clock { .. } => t("inspector.link.clock", "Clock"),
        TextLink::Date => t("inspector.link.date", "Date"),
        TextLink::Timer { .. } => t("inspector.link.timer_kind", "Timer"),
        TextLink::Fields => t("live_values.link", "Live values"),
        TextLink::SongTitle => t("inspector.link.song_title", "Song Title"),
        TextLink::Group => t("inspector.link.group", "Group"),
        TextLink::SlideLabel => t("inspector.link.slide_label", "Slide Label"),
        TextLink::NextSlide { .. } => t("inspector.link.next_slide", "Next Slide"),
        TextLink::Notes { .. } => t("inspector.link.notes", "Slide Notes"),
        TextLink::StageMessage => t("inspector.link.stage_message", "Stage Message"),
        TextLink::Copyright => t("inspector.link.copyright", "Copyright"),
    }
}

/// A link to the timer called `name`, as the linked text choices offer it.
pub fn timer_link_name(name: &str) -> String {
    tf("inspector.link.timer", "Timer: {name}", &[("name", name)])
}

/// What a link to the first timer that is running is called, in place of a timer's name.
pub fn first_timer_name() -> &'static str {
    t("editor.item.timer.first", "The first one running")
}

/// What a link to a timer that has been deleted is called, in place of its name.
fn gone_timer_name() -> &'static str {
    t("inspector.link.gone", "(gone)")
}

/// What linked text can show, in the order every editor offers it (Add › Linked Text, and a
/// box's Shows menu after its own words), each with its words: the links that need nothing
/// more, then the timers: the first one running, and each timer by name.
pub fn link_choices(timers: &[(sp_model::Uuid, String)]) -> Vec<(sp_model::TextLink, String)> {
    let simple = sp_model::TextLink::SIMPLE.into_iter().map(|link| (link, link_name(link).to_owned()));
    let first = std::iter::once((sp_model::TextLink::FIRST_TIMER, timer_link_name(first_timer_name())));
    let named = timers.iter().map(|(id, name)| {
        (sp_model::TextLink::Timer { id: Some(*id), format: TimerFormat::Automatic }, timer_link_name(name))
    });
    simple.chain(first).chain(named).collect()
}

/// Whether a menu's choice `option` is what a box linked to `link` shows: the same kind of link
/// (a clock in any form), or for a timer, the same timer.
fn link_chosen(link: Option<sp_model::TextLink>, option: sp_model::TextLink) -> bool {
    use sp_model::TextLink::Timer;
    match (link, option) {
        (Some(Timer { id, .. }), Timer { id: other, .. }) => id == other,
        (Some(link), option) => link.same_kind(option),
        (None, _) => false,
    }
}

/// The link a box takes when `option` is chosen in a menu: the same kind as it has keeps its
/// settings (a clock its form, a timer its format, the notes their lines…).
pub(crate) fn link_taken(link: Option<sp_model::TextLink>, option: sp_model::TextLink) -> sp_model::TextLink {
    use sp_model::TextLink::Timer;
    match (link, option) {
        (Some(Timer { format, .. }), Timer { id, .. }) => Timer { id, format },
        (Some(link), option) if link.same_kind(option) => link,
        (_, option) => option,
    }
}

/// A text box given another link (or none) from its Shows row, in every editor and from the
/// command line: its own words say what it is linked to before the value is filled in, a stage
/// item (`item`) keeps the words it stands in with, and unlinked, the words the link put there
/// go too and it says the sample words again; words of its own were never replaced, so they stay.
pub(crate) fn relink(
    text: &mut String,
    spans: &mut Vec<sp_model::TextSpan>,
    paragraphs: &mut Vec<sp_model::ParagraphStyle>,
    linked: &mut Option<sp_model::TextLink>,
    link: Option<sp_model::TextLink>,
    item: bool,
) {
    let placeholder =
        text.is_empty() || crate::editor::is_sample_words(text) || (text.starts_with('[') && text.ends_with(']'));
    match link {
        Some(_) if item => {}
        Some(chosen) if placeholder => {
            sp_model::edit_text(text, spans, paragraphs, 0, usize::MAX, &crate::links::placeholder(chosen));
        }
        None if placeholder => {
            sp_model::edit_text(text, spans, paragraphs, 0, usize::MAX, crate::editor::sample_words())
        }
        _ => {}
    }
    if link.is_some() {
        spans.clear();
        paragraphs.clear();
    }
    *linked = link;
}

/// The marks before each line of a box, in the language set.
fn list_name(list: sp_model::ListStyle) -> &'static str {
    match list {
        sp_model::ListStyle::None => t("inspector.list.none", "None"),
        sp_model::ListStyle::Bullets => t("inspector.list.bullets", "Bullets"),
        sp_model::ListStyle::Numbers => t("inspector.list.numbers", "Numbers"),
    }
}

/// How an object comes on or goes off, in the language set.
fn effect_name(effect: sp_model::BuildEffect, coming_in: bool) -> &'static str {
    use sp_model::BuildEffect;
    match (effect, coming_in) {
        (BuildEffect::Dissolve, _) => t("inspector.build.dissolve", "Dissolve"),
        (BuildEffect::Fly, true) => t("inspector.build.fly_in", "Fly In"),
        (BuildEffect::Fly, false) => t("inspector.build.fly_out", "Fly Out"),
        (BuildEffect::Zoom, _) => t("inspector.build.zoom", "Zoom"),
    }
}

fn to_color32(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

fn to_rgba(c: Color32) -> Rgba {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Rgba { r, g, b, a }
}

/// A thin line across the whole panel, with room above and below.
fn rule(ui: &mut egui::Ui) {
    ui.add_space(9.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, RULE);
    ui.add_space(9.0);
}

/// A slider from 0 to 100% with the percentage beside it in a number box of its own (so each
/// says what it does for Quick Help), as the slider's own value showed it; a whole percentage
/// whatever is typed. True when either changed it.
fn percent_slider(ui: &mut egui::Ui, percent: &mut f32, hint: &str) -> bool {
    let slider = egui::Slider::new(percent, 0.0..=100.0).step_by(1.0).show_value(false);
    let moved = ui.add(slider).hint(hint).changed();
    let typed = drag_field(
        ui,
        PERCENT_BOX,
        egui::DragValue::new(percent)
            .range(0.0..=100.0)
            .speed(1.0)
            .custom_formatter(|n, _| percent_text(n))
            .custom_parser(typed_percent),
    )
    .hint(hint)
    .changed();
    *percent = percent.round();
    moved || typed
}

/// A percentage as the language writes it ("75%", "75 %"), for a number box or a slider's.
fn percent_text(n: f64) -> String {
    crate::i18n::percent(n.round().clamp(0.0, 100.0) as u64)
}

/// A percentage typed in a box: its digits (with a decimal point or comma), with or without
/// the sign and its space.
fn typed_percent(typed: &str) -> Option<f64> {
    let number: String = typed
        .chars()
        .filter_map(|c| match c {
            '0'..='9' | '.' => Some(c),
            ',' => Some('.'),
            _ => None,
        })
        .collect();
    number.parse().ok()
}

/// How wide the box with a slider's percentage is: room for "100 %", so the slider stays as long
/// whatever it says.
const PERCENT_BOX: f32 = 59.0;

/// Four lines of text, drawn left, centred, right or full width.
fn text_lines(painter: &egui::Painter, cell: Rect, which: usize, ink: Color32) {
    let (w, x0) = (15.0, cell.center().x - 7.5);
    for (row, part) in [1.0_f32, 0.6, 0.85, 0.5].into_iter().enumerate() {
        let len = if which == 3 { w } else { w * part };
        let x = match which {
            0 | 3 => x0,
            1 => x0 + (w - len) / 2.0,
            _ => x0 + w - len,
        };
        let y = cell.center().y - 5.25 + 3.5 * row as f32;
        painter.line_segment([pos2(x, y), pos2(x + len, y)], Stroke::new(1.3, ink));
    }
}

/// An arrow against a line: text to the top, the middle or the bottom of its box.
fn vertical_mark(painter: &egui::Painter, cell: Rect, which: usize, ink: Color32) {
    let c = cell.center();
    let pen = Stroke::new(1.3, ink);
    let arrow = |tip: egui::Pos2, up: bool| {
        let d = if up { 1.0 } else { -1.0 };
        painter.line_segment([tip, pos2(tip.x, tip.y + 6.0 * d)], pen);
        painter.line_segment([tip, pos2(tip.x - 2.5, tip.y + 2.5 * d)], pen);
        painter.line_segment([tip, pos2(tip.x + 2.5, tip.y + 2.5 * d)], pen);
    };
    match which {
        0 => {
            painter.line_segment([pos2(c.x - 6.0, c.y - 6.0), pos2(c.x + 6.0, c.y - 6.0)], pen);
            arrow(pos2(c.x, c.y - 3.5), true);
        }
        1 => {
            painter.line_segment([pos2(c.x - 6.0, c.y), pos2(c.x + 6.0, c.y)], pen);
            arrow(pos2(c.x, c.y - 1.5), false);
            arrow(pos2(c.x, c.y + 1.5), true);
        }
        _ => {
            painter.line_segment([pos2(c.x - 6.0, c.y + 6.0), pos2(c.x + 6.0, c.y + 6.0)], pen);
            arrow(pos2(c.x, c.y + 3.5), false);
        }
    }
}

/// Two bars against a line: objects lined up on one side, or through the middle.
/// `which` 0..3 line up left, centre, right; 3..6 top, middle, bottom.
fn align_mark(painter: &egui::Painter, cell: Rect, which: usize, ink: Color32) {
    let c = cell.center();
    let across = which < 3;
    let side = which % 3;
    let pen = Stroke::new(1.2, ink);
    // Drawn as if lining up left/centre/right, then turned for top/middle/bottom.
    let at =
        |along: f32, other: f32| if across { pos2(c.x + along, c.y + other) } else { pos2(c.x + other, c.y + along) };
    let edge = [-7.0, 0.0, 7.0][side];
    painter.line_segment([at(edge, -7.0), at(edge, 7.0)], pen);
    for (other, len) in [(-3.0_f32, 9.0_f32), (3.0, 6.0)] {
        let (from, to) = match side {
            0 => (edge + 1.5, edge + 1.5 + len),
            1 => (-len / 2.0, len / 2.0),
            _ => (edge - 1.5 - len, edge - 1.5),
        };
        painter.rect_filled(Rect::from_two_pos(at(from, other - 1.5), at(to, other + 1.5)), 0.5, ink);
    }
}

/// Egui also uses the layout to align text inside a value's box.
fn value_layout(vertical: Align) -> Layout {
    Layout::left_to_right(vertical).with_main_align(Align::Min)
}

/// A fixed cell keeps an elided value inside the room reserved for it.
fn value_cell(ui: &mut egui::Ui, width: f32) -> egui::Ui {
    let (place, _) = ui.allocate_exact_size(vec2(width, KEY), Sense::hover());
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(value_layout(Align::Center)));
    inside.spacing_mut().button_padding.x = VALUE_INSET;
    inside
}

pub(crate) fn dropdown(
    ui: &mut egui::Ui,
    width: f32,
    combo: egui::ComboBox<'_>,
    menu: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    combo.width(width).truncate().show_ui(&mut value_cell(ui, width), menu).response
}

/// A tick box with a bold title, as each group of options starts with.
fn tick(ui: &mut egui::Ui, on: &mut bool, title: &str) -> egui::Response {
    ui.checkbox(on, egui::RichText::new(title).size(13.0).strong().color(INK))
}

/// Where the controls used in the frame being drawn are kept until the panel is drawn.
fn controls_used_id() -> egui::Id {
    egui::Id::unique("inspector controls used")
}

/// Notes that a value was chosen in the control `salt`, also the one it showed: the control itself
/// says nothing then, and with several boxes picked the others may have another
/// ([`crate::editor::EditDraft::share_change`]).
fn note_used(ui: &egui::Ui, salt: &str) {
    ui.data_mut(|data| data.get_temp_mut_or_default::<Vec<String>>(controls_used_id()).push(salt.to_owned()));
}

/// Where a choice made in the frame being drawn is noted, for Undo.
fn choice_made_id() -> egui::Id {
    egui::Id::unique("inspector choice made")
}

/// [`note_used`] for a choice of a few, such as Left or an entry of a list: a step of its own for
/// Undo, where the dragging of a colour is one run.
fn note_chosen(ui: &egui::Ui, salt: &str) {
    note_used(ui, salt);
    ui.data_mut(|data| data.insert_temp(choice_made_id(), true));
}

/// A pop-up list showing its current choice.
fn choice<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    (salt, hint): (&str, &str),
    width: f32,
    value: &mut T,
    options: &[(T, &str)],
) {
    let shown = options.iter().find(|(v, _)| v == value).map_or("", |(_, name)| name);
    let mut picked = false;
    dropdown(ui, width, egui::ComboBox::from_id_salt(salt).selected_text(shown), |ui| {
        for (option, name) in options {
            picked |= ui.selectable_value(value, *option, *name).clicked();
        }
    })
    .hint(hint);
    if picked {
        note_chosen(ui, salt);
    }
}

/// The colours in the grid at the top of every colour pop-up: greys,
/// then rows of hues from deep to light.
const SWATCHES: [[u8; 3]; 40] = [
    [255, 255, 255],
    [217, 217, 217],
    [166, 166, 166],
    [115, 115, 115],
    [64, 64, 64],
    [32, 32, 32],
    [0, 0, 0],
    [18, 24, 38],
    [255, 59, 48],
    [255, 149, 0],
    [255, 204, 0],
    [52, 199, 89],
    [0, 199, 190],
    [0, 122, 255],
    [88, 86, 214],
    [175, 82, 222],
    [176, 30, 25],
    [178, 98, 0],
    [184, 146, 0],
    [32, 128, 56],
    [0, 128, 122],
    [0, 74, 160],
    [52, 50, 140],
    [108, 44, 140],
    [255, 160, 152],
    [255, 204, 140],
    [255, 232, 140],
    [152, 230, 170],
    [140, 232, 226],
    [140, 190, 255],
    [180, 178, 240],
    [214, 170, 240],
    [255, 45, 85],
    [162, 132, 94],
    [255, 214, 165],
    [253, 246, 227],
    [200, 230, 201],
    [187, 222, 251],
    [225, 190, 231],
    [255, 255, 200],
];

/// The most room the list of shapes takes: enough for all ten, so none is scrolled out of view.
const SHAPE_LIST_TALL: f32 = 420.0;

/// How tall a key, a field and a menu are in an object's tabs.
const KEY: f32 = 30.0;
const VALUE_INSET: f32 = 8.0;
/// How wide a key with one letter or picture is, where its row has the room.
const KEY_WIDE: f32 = 34.0;
/// The room between the controls of one row.
const BETWEEN: f32 = 5.0;
/// The room between one row and the next.
const ROWS_APART: f32 = 12.0;
/// The room between a row's caption and its controls.
const CAPTION_GAP: f32 = 8.0;
/// The narrowest and the widest the column of captions is: it is as wide as the longest caption
/// of the tab in the language set, between these.
const CAPTION: f32 = 58.0;
const CAPTION_MOST: f32 = 104.0;
/// The side of a colour swatch where its row has the room.
const SWATCH: f32 = 21.0;
/// How tall a small number with its name over it is.
const MINI: f32 = 46.0;
/// How wide a number on a row of its own is.
const NUMBER: f32 = 62.0;

/// The face of a row's caption: the small capitals of the fixed-width face.
fn caption_font() -> FontId {
    crate::studio::fixed_semibold(11.0)
}

/// The room between a caption's letters.
const CAPTION_SPACING: f32 = 0.6;

/// How wide the column of captions is for a tab whose rows are named `captions`.
fn caption_column(ui: &egui::Ui, captions: &[&str]) -> f32 {
    captions
        .iter()
        .map(|caption| {
            crate::studio::spaced(ui, &caption.to_uppercase(), caption_font(), DIM, CAPTION_SPACING).size().x
        })
        .fold(CAPTION, f32::max)
        .ceil()
        .min(CAPTION_MOST)
}

/// A caption set in its small capitals on one line at most `room` wide: one that is wider is
/// cut short with "…" (and the galley says so, `elided`).
fn caption_within(ui: &egui::Ui, caption: &str, room: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    let format = egui::TextFormat {
        font_id: caption_font(),
        color: crate::studio::TEXT_DIM,
        extra_letter_spacing: CAPTION_SPACING,
        ..Default::default()
    };
    job.append(&caption.to_uppercase(), 0.0, format);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    ui.ctx().fonts_mut(|fonts| fonts.layout_job(job))
}

/// The room a row's controls have after a caption column `column` wide.
fn control_room(column: f32) -> f32 {
    PANEL_WIDTH - column - CAPTION_GAP
}

/// One row of an object's tab: its caption in small capitals at the left, in a column `column`
/// wide, then its controls, [`KEY`] tall.
fn row(ui: &mut egui::Ui, column: f32, caption: &str, add: impl FnOnce(&mut egui::Ui)) -> Rect {
    row_tall(ui, column, caption, KEY, add)
}

/// A [`row`] `tall` points tall. In rows with names above number fields, the other controls
/// line up with those fields at the foot. Returns the whole row for a panel to open against.
fn row_tall(ui: &mut egui::Ui, column: f32, caption: &str, tall: f32, add: impl FnOnce(&mut egui::Ui)) -> Rect {
    let width = ui.available_width();
    let vertical = if tall > KEY { Align::Max } else { Align::Center };
    let drawn = ui.allocate_ui_with_layout(vec2(width, tall), value_layout(vertical), |ui| {
        ui.spacing_mut().item_spacing.x = BETWEEN;
        let (cell, over) = ui.allocate_exact_size(vec2(column, tall), Sense::hover());
        // A caption longer than the widest column is cut short with "…", never drawn under the
        // controls beside it, and said whole under the pointer.
        let words = caption_within(ui, caption, column);
        let at = pos2(cell.min.x, cell.center().y - words.size().y / 2.0);
        let cut = words.elided;
        ui.painter().galley(at, words, crate::studio::TEXT_DIM);
        if cut {
            over.full_name(caption);
        }
        ui.add_space(CAPTION_GAP - BETWEEN);
        add(ui);
    });
    whole_row(ui, drawn.response.rect)
}

/// The line that says what the rows under it change: a title in small capitals, in ink, and a
/// faint note after it. One that is not the `first` thing in its tab has a thin line over it.
fn scope_line(ui: &mut egui::Ui, first: bool, title: &str, note: &str) {
    if !first {
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(line, 0.0, crate::studio::LINE);
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
        let look = crate::studio::Lettering::cap(INK);
        let words = crate::studio::spaced(ui, &title.to_uppercase(), look.font, INK, look.spacing);
        let (cell, _) = ui.allocate_exact_size(words.size(), Sense::hover());
        ui.painter().galley(cell.min, words, INK);
        if !note.is_empty() {
            ui.label(egui::RichText::new(note).size(12.0).color(crate::studio::TEXT_FAINT));
        }
    });
}

/// A faint line of words under a row, saying what is so.
fn line_of_words(ui: &mut egui::Ui, words: &str, ink: Color32) {
    ui.label(egui::RichText::new(words).size(12.0).color(ink));
}

/// How wide each of `count` keys in a row is: [`KEY_WIDE`] where `room` has that much for them
/// all, [`BETWEEN`] apart, and otherwise an even share of it.
fn key_width(room: f32, count: usize) -> f32 {
    ((room - BETWEEN * (count as f32 - 1.0)) / count as f32).floor().min(KEY_WIDE)
}

/// A key with a letter or a small picture on it, `width` wide: the button grey, lighter under
/// the pointer, the chosen grey while it is `on`, and half lit (its lower half) while it is
/// `mixed`: some of what is picked has it and some does not. `draw` paints its face.
fn square_key(
    ui: &mut egui::Ui,
    width: f32,
    look: (bool, bool),
    hint: &str,
    draw: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    picture_key(ui, width, look, (hint, ""), draw)
}

/// A [`square_key`] whose name, a word or two, says too little for Quick Help: `what` it does
/// shows in the name's place while Quick Help is on.
fn picture_key(
    ui: &mut egui::Ui,
    width: f32,
    (on, mixed): (bool, bool),
    (name, what): (&str, &str),
    draw: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    use crate::studio::Flat;
    let (rect, response) = ui.allocate_exact_size(vec2(width, KEY), Sense::click());
    let painter = ui.painter();
    crate::studio::paint_flat(painter, rect, 9.0, if on { Flat::On } else { Flat::Plain }, response.hovered());
    if mixed {
        let lower = Rect::from_min_max(pos2(rect.min.x, rect.center().y), rect.max);
        painter.rect_filled(lower, egui::CornerRadius { nw: 0, ne: 0, sw: 9, se: 9 }, BLUE);
    }
    draw(painter, rect, INK);
    // A key that is only a picture: its name always shows (the label it doesn't have), and is
    // what Quick Help says of it unless it has a sentence.
    response.name_or_hint(name, what)
}

/// A [`square_key`] with a letter or two on it.
fn letter_key(ui: &mut egui::Ui, width: f32, look: (bool, bool), hint: &str, letters: &str) -> egui::Response {
    square_key(ui, width, look, hint, |painter, rect, ink| {
        painter.text(rect.center(), Align2::CENTER_CENTER, letters, crate::studio::semibold(12.5), ink);
    })
}

/// The face of the words on a [`word_key`].
fn word_key_font() -> FontId {
    FontId::proportional(12.5)
}

/// A key with words on it, as wide as they need: the chosen grey while it is `on`, faint and
/// taking no clicks while it is not `enabled`.
fn word_key(ui: &mut egui::Ui, words: &str, on: bool, enabled: bool) -> egui::Response {
    use crate::studio::Flat;
    let width = crate::studio::flat_button_width(ui, &[words], &word_key_font(), 13.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, KEY), Sense::hover());
    let id = ui.scope_id().with(("word key", words));
    let look = if on { Flat::On } else { Flat::Plain };
    crate::studio::flat_button(ui, rect, id, words, word_key_font(), look, enabled && ui.is_enabled())
}

/// The size of a [`switch_with_words`]' switch, and the room between it and its words.
const SWITCH: egui::Vec2 = vec2(34.0, 20.0);
const SWITCH_GAP: f32 = 8.0;

/// The face of the words beside a [`switch_with_words`].
fn switch_words_font() -> FontId {
    FontId::proportional(12.5)
}

/// How wide a [`switch_with_words`] saying `words` in full is.
fn switch_with_words_width(ui: &egui::Ui, words: &str) -> f32 {
    SWITCH.x + SWITCH_GAP + crate::studio::widest(ui, &[words], &switch_words_font())
}

/// A switch with a few words beside it, at most `room` wide: the green switch of the Settings
/// window, and `words` in ink while it is on, faint while it is off (cut short with "…" where
/// there is no room for them), after the switch or (`words_first`) before it. A click on the
/// switch or on the words switches it; `name` is what it is called to a screen reader.
fn switch_with_words(
    ui: &mut egui::Ui,
    room: f32,
    (name, words): (&str, &str),
    on: bool,
    words_first: bool,
) -> egui::Response {
    let ink = if on { INK } else { DIM };
    let said = crate::studio::spaced_within(ui, words, switch_words_font(), ink, 0.0, room - SWITCH.x - SWITCH_GAP);
    let wide = said.size().x;
    let (rect, response) = ui.allocate_exact_size(vec2(SWITCH.x + SWITCH_GAP + wide, KEY), Sense::click());
    let (track_left, words_left) = if words_first {
        (rect.min.x + wide + SWITCH_GAP, rect.min.x)
    } else {
        (rect.min.x, rect.min.x + SWITCH.x + SWITCH_GAP)
    };
    let track = Rect::from_min_size(pos2(track_left, rect.center().y - SWITCH.y / 2.0), SWITCH);
    crate::home::paint_switch(ui, track, response.id, on);
    ui.painter().galley(pos2(words_left, rect.center().y - said.size().y / 2.0), said, ink);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, name));
    response
}

/// A number in a field `width` wide and [`KEY`] tall.
fn number(
    ui: &mut egui::Ui,
    value: &mut f32,
    (width, hint): (f32, &str),
    make: impl FnOnce(egui::DragValue) -> egui::DragValue,
) -> egui::Response {
    drag_field(ui, width, make(egui::DragValue::new(value).speed(1.0).max_decimals(0))).hint(hint)
}

/// A number uses this alignment both while dragging and while typing.
pub(crate) fn drag_field(ui: &mut egui::Ui, width: f32, drag: egui::DragValue<'_>) -> egui::Response {
    let size = vec2(width, KEY);
    ui.allocate_ui_with_layout(size, value_layout(Align::Center), |ui| ui.add(drag.min_size(size))).inner
}

/// A single-line field shares the inset and height of the other values.
pub(crate) fn text_field(ui: &mut egui::Ui, width: f32, edit: egui::TextEdit<'_>) -> egui::Response {
    let padding = egui::Margin::symmetric(VALUE_INSET as i8, ui.spacing().button_padding.y as i8);
    ui.add(edit.align(Align2::LEFT_CENTER).margin(padding).min_size(vec2(0.0, KEY)).desired_width(width))
}

/// A number `width` wide with its name over it in small capitals: the usual words where they
/// fit that width, else their short form.
fn mini(
    ui: &mut egui::Ui,
    (width, hint): (f32, &str),
    (key, english): (&'static str, &'static str),
    value: &mut f32,
    make: impl FnOnce(egui::DragValue) -> egui::DragValue,
) -> egui::Response {
    let name = crate::studio::within(ui, key, english, mini_font(), 0.0, width, true);
    mini_named(ui, (width, hint), &name, value, make)
}

/// [`note_used`] for a number that Enter was pressed in, also with what it showed.
fn note_entered(ui: &egui::Ui, number: &egui::Response, salt: &str) {
    if number.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
        note_used(ui, salt);
    }
}

/// The face of the name over a [`mini`] number.
fn mini_font() -> FontId {
    crate::studio::fixed_semibold(10.5)
}

/// [`mini`] with its name as given.
fn mini_named(
    ui: &mut egui::Ui,
    (width, hint): (f32, &str),
    name: &str,
    value: &mut f32,
    make: impl FnOnce(egui::DragValue) -> egui::DragValue,
) -> egui::Response {
    ui.allocate_ui_with_layout(vec2(width, MINI), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        let (cell, _) = ui.allocate_exact_size(vec2(width, MINI - KEY - 3.0), Sense::hover());
        let ink = crate::studio::TEXT_FAINT;
        crate::studio::paint_spaced(ui, cell.left_center(), Align2::LEFT_CENTER, name, mini_font(), ink, 0.0);
        number(ui, value, (width, hint), make)
    })
    .inner
}

/// How wide each of `count` [`mini`] numbers is across `room`.
fn mini_width(room: f32, count: usize) -> f32 {
    ((room - BETWEEN * (count as f32 - 1.0)) / count as f32).floor()
}

/// The colours every row of swatches offers, as the design has them: white, black, a warm grey
/// and five hues.
const ROW_SWATCHES: [[u8; 3]; 8] = [
    [0xff, 0xff, 0xff],
    [0x00, 0x00, 0x00],
    [0xd2, 0xce, 0xc6],
    [0xff, 0x4a, 0x1a],
    [0xff, 0xc4, 0x00],
    [0x34, 0xc5, 0x6b],
    [0x42, 0x85, 0xf4],
    [0xcc, 0x4e, 0xb4],
];

/// The ring round the swatch in use: a gap of the panel's colour, then ink.
fn paint_chosen(painter: &egui::Painter, cell: Rect) {
    painter.rect_stroke(cell.expand(2.0), 7.0, Stroke::new(2.0, PANEL), egui::StrokeKind::Inside);
    painter.rect_stroke(cell.expand(4.0), 9.0, Stroke::new(2.0, INK), egui::StrokeKind::Inside);
}

/// What a row of swatches is for.
struct Swatches<'a> {
    /// Tells this row's swatches from another row's.
    salt: &'a str,
    /// The room the row has; its swatches are as big as fit in it on one line, [`SWATCH`] at
    /// the most.
    room: f32,
    /// How many of [`ROW_SWATCHES`] it offers.
    count: usize,
    /// When present, the hint for the swatch that clears the colour.
    clear_hint: Option<&'static str>,
    /// What is picked has several colours: no swatch is ringed, and the last well shows this
    /// one beside the first.
    mixed: Option<Rgba>,
}

/// How big each swatch of a row is, and how many it has with the well for any colour.
fn swatch_side(row: &Swatches) -> (f32, usize) {
    let cells = row.count + 1 + usize::from(row.clear_hint.is_some());
    let side = ((row.room - BETWEEN * (cells as f32 - 1.0)) / cells as f32).floor().min(SWATCH);
    (side, cells)
}

/// A row of colour swatches, always on one line: none (when the row has it), the colours, then
/// a well for any other colour, which opens the grid of swatches and the full picker. The one
/// in use is ringed. Returns true when the colour was changed.
fn swatch_row(ui: &mut egui::Ui, row: &Swatches, colour: &mut Option<Rgba>) -> bool {
    swatch_row_picked(ui, row, colour).0
}

/// [`swatch_row`], that also says whether a colour was picked (a swatch clicked, or a colour
/// chosen in the pop-up), even one the colour already was. Where what is picked has several
/// colours, that is a change: the colour shown is only the first one's.
fn swatch_row_picked(ui: &mut egui::Ui, row: &Swatches, colour: &mut Option<Rgba>) -> (bool, bool) {
    let mut picked_one = false;
    let (side, cells) = swatch_side(row);
    let (strip, _) =
        ui.allocate_exact_size(vec2(side * cells as f32 + BETWEEN * (cells as f32 - 1.0), side), Sense::hover());
    let id = ui.scope_id().with(("swatches", row.salt));
    let cell_at = |place: usize| {
        Rect::from_min_size(pos2(strip.min.x + place as f32 * (side + BETWEEN), strip.min.y), vec2(side, side))
    };
    let edge = Stroke::new(1.0, crate::studio::LINE);
    let before = *colour;
    let now = before.filter(|_| row.mixed.is_none());
    let alpha = before.map_or(255, |c| c.a);
    let mut place = 0;
    if let Some(hint) = row.clear_hint {
        let cell = cell_at(place);
        place += 1;
        let response = ui.interact(cell, id.with("none"), Sense::click()).hint(hint);
        let painter = ui.painter();
        painter.rect_filled(cell, 5.0, crate::studio::CARD);
        let inside = cell.shrink(3.0);
        painter.line_segment([inside.left_bottom(), inside.right_top()], Stroke::new(1.5, crate::studio::TALLY));
        painter.rect_stroke(cell, 5.0, edge, egui::StrokeKind::Inside);
        if before.is_none() && row.mixed.is_none() {
            paint_chosen(painter, cell);
        }
        if response.clicked() {
            *colour = None;
            picked_one = true;
        }
    }
    let offered = &ROW_SWATCHES[..row.count.min(ROW_SWATCHES.len())];
    for [r, g, b] in offered {
        let cell = cell_at(place);
        let response =
            ui.interact(cell, id.with(place), Sense::click()).hint(t("quickhelp.inspector.swatch", "Use this colour."));
        place += 1;
        let painter = ui.painter();
        painter.rect_filled(cell, 5.0, Color32::from_rgb(*r, *g, *b));
        painter.rect_stroke(cell, 5.0, edge, egui::StrokeKind::Inside);
        if now.is_some_and(|c| [c.r, c.g, c.b] == [*r, *g, *b]) {
            paint_chosen(painter, cell);
        }
        if response.clicked() {
            *colour = Some(Rgba { r: *r, g: *g, b: *b, a: alpha });
            picked_one = true;
        }
    }
    // Any other colour: the well shows it once one is chosen, and the two when they are mixed.
    let cell = cell_at(place);
    let own = now.filter(|c| !offered.contains(&[c.r, c.g, c.b]));
    let hint = if row.mixed.is_some() {
        t("inspector.swatch.mixed", "Mixed colours: choose one for all")
    } else {
        t("inspector.swatch.any", "Any colour")
    };
    let response = ui.interact(cell, id.with("any"), Sense::click()).hint(hint);
    let painter = ui.painter();
    match (row.mixed, before, own) {
        (Some(other), Some(first), _) => {
            painter.rect_filled(cell, 5.0, to_color32(first));
            let lower = vec![cell.right_top(), cell.right_bottom(), cell.left_bottom()];
            painter.add(egui::Shape::convex_polygon(lower, to_color32(other), Stroke::NONE));
        }
        (_, _, Some(own)) => {
            painter.rect_filled(cell, 5.0, to_color32(own));
        }
        _ => paint_any_colour(painter, cell),
    }
    painter.rect_stroke(cell, 5.0, edge, egui::StrokeKind::Inside);
    if own.is_some() {
        paint_chosen(painter, cell);
    }
    let mut picked = before.unwrap_or(Rgba { r: 128, g: 128, b: 128, a: 255 });
    let start = picked;
    colour_popup(&response, &mut picked);
    if picked != start {
        *colour = Some(picked);
        picked_one = true;
    }
    if picked_one {
        note_used(ui, row.salt);
    }
    (*colour != before, picked_one)
}

/// The face of the well for any colour while none of its own is chosen: the hues side by side.
fn paint_any_colour(painter: &egui::Painter, cell: Rect) {
    let hues = &ROW_SWATCHES[3..];
    let each = cell.width() / hues.len() as f32;
    for (place, [r, g, b]) in hues.iter().enumerate() {
        let band = Rect::from_min_size(pos2(cell.min.x + each * place as f32, cell.min.y), vec2(each, cell.height()));
        let corner = |at: usize| if place == at { 5 } else { 0 };
        let last = hues.len() - 1;
        let corners = egui::CornerRadius { nw: corner(0), sw: corner(0), ne: corner(last), se: corner(last) };
        painter.rect_filled(band, corners, Color32::from_rgb(*r, *g, *b));
    }
}

/// [`swatch_row`] for something that always has a colour.
fn swatches(ui: &mut egui::Ui, row: &Swatches, colour: &mut Rgba) {
    swatches_picked(ui, row, colour);
}

/// [`swatches`], that returns true when a colour was picked, even the one it already was.
fn swatches_picked(ui: &mut egui::Ui, row: &Swatches, colour: &mut Rgba) -> bool {
    let mut chosen = Some(*colour);
    let (changed, picked) = swatch_row_picked(ui, row, &mut chosen);
    if changed && let Some(chosen) = chosen {
        *colour = chosen;
    }
    picked
}

/// What a colour well or a row's last swatch opens: the grid of swatches to pick from, and the
/// full colour picker under it for any other colour.
fn colour_popup(response: &egui::Response, value: &mut Rgba) {
    egui::Popup::from_toggle_button_response(response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for row in SWATCHES.chunks(8) {
                ui.horizontal(|ui| {
                    for [r, g, b] in row {
                        let colour = Color32::from_rgb(*r, *g, *b);
                        let (cell, chosen) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                        ui.painter().rect_filled(cell, 4.0, colour);
                        if chosen.hovered() {
                            ui.painter().rect_stroke(
                                cell,
                                4.0,
                                egui::Stroke::new(2.0, Color32::WHITE),
                                egui::StrokeKind::Outside,
                            );
                        }
                        if chosen.clicked() {
                            *value = Rgba { r: *r, g: *g, b: *b, a: value.a };
                        }
                    }
                });
            }
            ui.add_space(6.0);
            let mut c = to_color32(*value);
            if egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::OnlyBlend) {
                *value = to_rgba(c);
            }
        });
}

/// A colour well `width` wide that opens [`colour_popup`].
fn colour_well(ui: &mut egui::Ui, width: f32, tall: f32, value: &mut Rgba, hint: &str) {
    let (well, response) = ui.allocate_exact_size(vec2(width, tall), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(well, 5.0, to_color32(*value));
    painter.rect_stroke(well, 5.0, egui::Stroke::new(1.0, Color32::from_gray(90)), egui::StrokeKind::Inside);
    let response = response.hint(hint);
    colour_popup(&response, value);
}

/// The colour well of the theme's and the stage layout's panels.
fn colour(ui: &mut egui::Ui, value: &mut Rgba, hint: &str) {
    colour_well(ui, 54.0, ROW - 2.0, value, hint);
}

/// A row of swatches under `caption`, as tall as its swatches.
fn swatches_row(
    ui: &mut egui::Ui,
    column: f32,
    caption: &str,
    look: &Swatches,
    add: impl FnOnce(&mut egui::Ui, &Swatches),
) -> Rect {
    row_tall(ui, column, caption, swatch_side(look).0, |ui| add(ui, look))
}

/// The room between a panel's edge and its rows.
const PANEL_PAD: f32 = 10.0;

/// The room a panel's row has for its controls after a caption column `column` wide.
fn panel_room(column: f32) -> f32 {
    PANEL_WIDTH - 2.0 * PANEL_PAD - column - CAPTION_GAP
}

/// The whole width of the row just drawn, for a panel to open against.
fn whole_row(ui: &egui::Ui, row: Rect) -> Rect {
    let across = ui.max_rect().x_range();
    Rect::from_x_y_ranges(across, row.y_range())
}

/// The key that opens a panel: three dots, lit while its panel is open, with a small dot in the
/// accent colour while something inside is not as it comes (`changed`), so a setting out of
/// sight is never a surprise.
fn more_key(ui: &mut egui::Ui, open: &mut Option<Panel>, which: Panel, hint: &str, changed: bool) -> egui::Response {
    let on = *open == Some(which);
    let key = square_key(ui, KEY, (on, false), hint, |painter, cell, ink| {
        let c = cell.center();
        for step in [-5.0, 0.0, 5.0] {
            painter.circle_filled(pos2(c.x + step, c.y), 1.5, ink);
        }
        if changed {
            painter.circle_filled(pos2(cell.max.x - 6.0, cell.min.y + 6.0), 2.5, crate::studio::TALLY);
        }
    });
    key.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
    if key.clicked() {
        *open = if on { None } else { Some(which) };
    }
    key
}

/// A switch with the key to its look joined to it: `words` switches it on or off, and the dots
/// beside it open `which`. Returns true when the switch was clicked.
fn switch_with_more(
    ui: &mut egui::Ui,
    open: &mut Option<Panel>,
    which: Panel,
    (words, on): (&str, bool),
    hint: &str,
) -> bool {
    let between = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 1.0;
    let switch =
        t("quickhelp.inspector.effect_switch", "Switch this effect on or off; the key beside it sets its look.");
    let clicked = word_key(ui, words, on, true).hint(switch).clicked();
    ui.spacing_mut().item_spacing.x = between;
    more_key(ui, open, which, hint, false);
    clicked
}

/// The last swatch of a row that can run to a second colour: a ramp (the two colours, when
/// there is a gradient; else grey to dark), ringed while a gradient is on. It opens the
/// gradient's panel.
fn ramp_swatch(
    ui: &mut egui::Ui,
    side: f32,
    open: &mut Option<Panel>,
    which: Panel,
    ends: Option<(Rgba, Rgba)>,
) -> egui::Response {
    let (cell, key) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    let (from, to) = ends.map_or((Color32::from_gray(210), Color32::from_gray(40)), |(a, b)| {
        (to_color32(Rgba { a: 255, ..a }), to_color32(Rgba { a: 255, ..b }))
    });
    let painter = ui.painter();
    // The ramp as bands from one colour to the other, top to bottom.
    const BANDS: usize = 6;
    for band in 0..BANDS {
        let part = band as f32 / (BANDS - 1) as f32;
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * part).round() as u8;
        let colour = Color32::from_rgb(mix(from.r(), to.r()), mix(from.g(), to.g()), mix(from.b(), to.b()));
        let top = cell.min.y + cell.height() * band as f32 / BANDS as f32;
        let foot = cell.min.y + cell.height() * (band + 1) as f32 / BANDS as f32;
        let corner = |at: usize| if band == at { 5 } else { 0 };
        let corners = egui::CornerRadius { nw: corner(0), ne: corner(0), sw: corner(BANDS - 1), se: corner(BANDS - 1) };
        painter.rect_filled(Rect::from_min_max(pos2(cell.min.x, top), pos2(cell.max.x, foot)), corners, colour);
    }
    painter.rect_stroke(cell, 5.0, Stroke::new(1.0, crate::studio::LINE), egui::StrokeKind::Inside);
    if ends.is_some() || *open == Some(which) {
        paint_chosen(painter, cell);
    }
    let hint = t("inspector.gradient.more", "Gradient\u{2026}");
    key.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
    if key.clicked() {
        *open = if *open == Some(which) { None } else { Some(which) };
    }
    key.hint(hint)
}

/// The room a row of `cells` swatches has, and each one's side, when one more swatch (the ramp)
/// follows them in `room`.
fn room_before_ramp(room: f32, cells: usize, most: f32) -> (f32, f32) {
    let with_ramp = cells as f32 + 1.0;
    let side = ((room - BETWEEN * (with_ramp - 1.0)) / with_ramp).floor().min(most);
    (side * cells as f32 + BETWEEN * (cells as f32 - 1.0), side)
}

/// The panel `which`, when it is the one open: a card as wide as the column, laid over the rows
/// under `against` (the row its key is on), or over those above it with `up`. Its title in
/// small capitals, a × to close it, then its rows from `add`. A click outside it or Escape
/// closes it, unless that click or Escape was for a menu or a colour picker opened from it.
fn panel_over(
    ui: &mut egui::Ui,
    open: &mut Option<Panel>,
    (which, up): (Panel, bool),
    against: Rect,
    title: &str,
    add: impl FnOnce(&mut egui::Ui),
) {
    if *open != Some(which) {
        return;
    }
    let id = egui::Id::unique(("inspector panel", which));
    let was_open = ui.ctx().read_response(id).is_some();
    // A menu or a picker opened from the panel takes the click or the Escape that closes it.
    let above = egui::Popup::is_any_open(ui.ctx());
    let frame = Frame::popup(ui.style()).inner_margin(PANEL_PAD - 1.0).corner_radius(10);
    let mut close = false;
    let shown = egui::Popup::new(id, ui.ctx().clone(), against, ui.layer_id())
        .open(true)
        .align(if up { egui::RectAlign::TOP_START } else { egui::RectAlign::BOTTOM_START })
        .gap(4.0)
        .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
        .frame(frame)
        .show(|ui| {
            ui.set_width(PANEL_WIDTH - 2.0 * PANEL_PAD);
            tab_style(ui);
            ui.horizontal(|ui| {
                let look = crate::studio::Lettering::cap(INK);
                let words = crate::studio::spaced(ui, &title.to_uppercase(), look.font, INK, look.spacing);
                let (cell, _) = ui.allocate_exact_size(vec2(words.size().x, 22.0), Sense::hover());
                ui.painter().galley(pos2(cell.min.x, cell.center().y - words.size().y / 2.0), words, INK);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (cell, key) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                    let ink = if key.hovered() { INK } else { DIM };
                    crate::icons::paint(
                        ui.painter(),
                        crate::icons::Icon::Close,
                        Rect::from_center_size(cell.center(), vec2(11.0, 11.0)),
                        ink,
                    );
                    let hint = t("inspector.panel.close", "Close");
                    key.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
                    close = key.hint(hint).clicked();
                });
            });
            add(ui);
        });
    let Some(shown) = shown else { return };
    let (clicked, at, escape) = ui
        .input(|input| (input.pointer.any_click(), input.pointer.interact_pos(), input.key_pressed(egui::Key::Escape)));
    let outside = clicked && was_open && at.is_some_and(|at| !shown.response.rect.contains(at));
    if close || (!above && (outside || escape)) {
        *open = None;
    }
}

/// A line of faint words in a panel, saying what is so.
fn panel_note(ui: &mut egui::Ui, words: &str) {
    ui.add(egui::Label::new(egui::RichText::new(words).size(11.5).color(crate::studio::TEXT_FAINT)).wrap());
}

/// The most an angle is set to, in degrees: a gradient's and a shadow's take 0 to this, as 360 is
/// 0 again.
const ANGLE_MOST: f32 = 359.0;

/// A number field's settings for an angle, the same for a gradient's and a shadow's: 0 to
/// [`ANGLE_MOST`] degrees. An angle saved outside them (a shadow's 360, from an earlier version)
/// is shown and kept as it is until it is changed: drawing changes nothing.
fn angle_drag(drag: egui::DragValue<'_>) -> egui::DragValue<'_> {
    drag.range(0.0..=ANGLE_MOST).clamp_existing_to_range(false).suffix("°")
}

/// A gradient's rows in its panel: Kind, Angle (for a linear one; greyed otherwise) and To (the
/// colour it runs to; greyed while there is none). `filled` is whether there is a colour to
/// run from. It is the one form of a gradient: the words' colour's, and the colour of a box or
/// a shape (see [`fill_row`]).
fn gradient_panel(ui: &mut egui::Ui, salt: &str, filled: bool, gradient: &mut sp_model::Gradient) {
    let captions = [t("inspector.row.kind", "Kind"), t("inspector.shadow.angle", "Angle"), t("inspector.row.to", "To")];
    let column = caption_column(ui, &captions);
    let room = panel_room(column);
    let kind_salt = format!("{salt} kind");
    row(ui, column, captions[0], |ui| {
        ui.add_enabled_ui(filled, |ui| {
            let options: Vec<(sp_model::GradientKind, &str)> =
                sp_model::GradientKind::ALL.iter().map(|kind| (*kind, gradient_name(*kind))).collect();
            choice(
                ui,
                (
                    kind_salt.as_str(),
                    t("quickhelp.inspector.fill_kind", "A plain colour, or one that fades to another."),
                ),
                room,
                &mut gradient.kind,
                &options,
            );
        });
    });
    row(ui, column, captions[1], |ui| {
        ui.add_enabled_ui(filled && gradient.kind == sp_model::GradientKind::Linear, |ui| {
            number(ui, &mut gradient.angle, (NUMBER, ""), angle_drag)
                .hint(t("inspector.gradient.angle", "The way it runs: 0° left to right, 90° top to bottom"));
        });
    });
    let look = Swatches { salt, room, count: 8, clear_hint: None, mixed: None };
    swatches_row(ui, column, captions[2], &look, |ui, look| {
        ui.add_enabled_ui(filled && gradient.on(), |ui| swatches(ui, look, &mut gradient.to));
    });
}

/// A shadow's rows in its panel: Throw (Angle, Offset and Blur), Opacity as a slider with its
/// percentage, and Colour. `can` is whether they take a change.
fn shadow_panel(ui: &mut egui::Ui, salt: &str, can: bool, look: &mut sp_model::Shadow) {
    let captions = [
        t("inspector.row.throw", "Throw"),
        t("inspector.shape.opacity", "Opacity"),
        t("inspector.row.colour", "Colour"),
    ];
    let column = caption_column(ui, &captions);
    let room = panel_room(column);
    let each = mini_width(room, 3);
    row_tall(ui, column, captions[0], MINI, |ui| {
        ui.add_enabled_ui(can, |ui| {
            mini(
                ui,
                (each, t("quickhelp.inspector.shadow_angle", "Which way the shadow falls, in degrees.")),
                tk("inspector.shadow.angle", "Angle"),
                &mut look.angle,
                angle_drag,
            );
            mini(
                ui,
                (each, t("quickhelp.inspector.shadow_offset", "How far the shadow falls from the box.")),
                tk("inspector.shadow.offset", "Offset"),
                &mut look.offset,
                |d| d.speed(0.5).range(0.0..=200.0),
            );
            mini(
                ui,
                (each, t("quickhelp.inspector.shadow_blur", "How soft the shadow\u{2019}s edge is.")),
                tk("inspector.shadow.blur", "Blur"),
                &mut look.blur,
                |d| d.speed(0.5).range(0.0..=200.0),
            );
        });
    });
    row(ui, column, captions[1], |ui| {
        ui.add_enabled_ui(can, |ui| {
            ui.spacing_mut().slider_width = room - BETWEEN - PERCENT_BOX;
            let shown = (look.opacity * 100.0).round();
            let mut percent = shown;
            let hint =
                t("quickhelp.inspector.shadow_opacity", "How dark the shadow is. At 100% nothing shows through it.");
            if percent_slider(ui, &mut percent, hint) && percent != shown {
                look.opacity = (percent / 100.0).clamp(0.0, 1.0);
            }
        });
    });
    let colours = Swatches { salt, room, count: 8, clear_hint: None, mixed: None };
    swatches_row(ui, column, captions[2], &colours, |ui, colours| {
        ui.add_enabled_ui(can, |ui| swatches(ui, colours, &mut look.color));
    });
}

/// The inspector, drawn in the room it is given: under Clear All in the right column, where the
/// tool tabs are in the other views. Returns true when the operator asks to go back to the Show
/// view.
pub fn inspector(ui: &mut egui::Ui, state: &mut HomeState, theme: &Theme, media: &[MediaItem]) -> bool {
    let mut leave = false;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let theme_slide =
            state.theme_edit.is_some() && state.editing.as_ref().is_some_and(|draft| draft.selected.is_none());
        let stage = state.theme_edit.is_none() && state.editing.as_ref().is_some_and(crate::stage_editor::is_stage);
        let layout = stage && state.editing.as_ref().is_some_and(|draft| draft.selected.is_none());
        let tabs = tabs_for(state);
        let nothing_picked = tabs.is_empty();
        // A panel belongs to the tab and the boxes it was opened for.
        let panel_for =
            (state.inspector.tab, state.editing.as_ref().map(|draft| draft.selection()).unwrap_or_default());
        if state.inspector.panel_for != panel_for {
            state.inspector.panel = None;
            state.inspector.panel_for = panel_for;
        }
        if nothing_picked {
            // One section has a plain heading, not a lone tab.
            let (heading, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            let words = if layout {
                t("inspector.heading.layout", "LAYOUT")
            } else if theme_slide {
                t("inspector.heading.theme_slide", "THEME SLIDE")
            } else if state.edit_kind() == Some(crate::home::EditKind::Props) {
                t("inspector.heading.prop", "PROP")
            } else {
                t("inspector.heading.slide", "SLIDE")
            };
            crate::studio::paint_spaced(
                ui,
                heading.left_center(),
                Align2::LEFT_CENTER,
                words,
                crate::studio::fixed_semibold(11.5),
                crate::studio::TEXT_DIM,
                0.6,
            );
        } else {
            // Box and Animation stay open when another object is picked; a tab that what is
            // picked now doesn't have gives way to its first.
            if !tabs.iter().any(|(tab, _)| *tab == state.inspector.tab) {
                state.inspector.tab = tabs[0].0;
            }
            let names: Vec<&str> = tabs.iter().map(|(_, name)| *name).collect();
            let hints: Vec<&str> = tabs
                .iter()
                .map(|(tab, _)| match tab {
                    InspectorTab::Own => t(
                        "quickhelp.inspector.own",
                        "This box\u{2019}s own settings: its words, shape, picture or page.",
                    ),
                    InspectorTab::Box => {
                        t("quickhelp.inspector.box", "The box itself: its place, size, turn, look and order.")
                    }
                    InspectorTab::Animation => {
                        t("quickhelp.inspector.build", "How the box comes onto the slide and leaves it.")
                    }
                })
                .collect();
            let switch = crate::studio::Tabs { hints: &hints, ..crate::studio::Tabs::plain(&names) };
            let width = ui.available_width();
            let (place, _) =
                ui.allocate_exact_size(vec2(width, crate::studio::tab_switch_height(&switch)), Sense::hover());
            let open = tabs.iter().position(|(tab, _)| *tab == state.inspector.tab);
            let (_, clicked) = crate::studio::tab_switch(ui, "inspector tab", place.min, width, &switch, open);
            if let Some(clicked) = clicked {
                state.inspector.tab = tabs[clicked].0;
            }
        }
        ui.add_space(4.0);

        egui::Panel::bottom("edit footer").resizable(false).frame(Frame::new().fill(PANEL).inner_margin(8)).show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let for_theme = state.theme_edit.is_some() || stage;
                    if !for_theme {
                        let open = state.inspector.notes_open;
                        if ui
                            .add(egui::Button::selectable(open, t("inspector.notes", "Slide Notes")))
                            .hint(t(
                                "inspector.notes.hint",
                                "Notes for whoever runs the slides; the audience never sees them",
                            ))
                            .clicked()
                        {
                            state.inspector.notes_open = !open;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let done = ui
                            .button(t("inspector.done", "Done"))
                            .hint(t("inspector.done.hint", "Go back to the Service view"));
                        if done.clicked() {
                            leave = true;
                        }
                        if !for_theme {
                            ui.checkbox(&mut state.live_edit, t("inspector.live_edit", "Live Edit")).hint(t(
                                "inspector.live_edit.hint",
                                "When on, changes to a slide that is on screen appear on the output as they are made",
                            ));
                        }
                    });
                });
            },
        );
        // The slide's notes, above the footer while they are open.
        if state.inspector.notes_open
            && state.theme_edit.is_none()
            && !stage
            && let Some(draft) = state.editing.as_mut()
        {
            egui::Panel::bottom("slide notes").resizable(false).frame(Frame::new().fill(PANEL).inner_margin(8)).show(
                ui,
                |ui| {
                    ui.label(
                        egui::RichText::new(t("inspector.notes.heading", "SLIDE NOTES")).size(10.5).strong().color(DIM),
                    );
                    let mut notes = draft.slide.notes.clone().unwrap_or_default();
                    let field = egui::TextEdit::multiline(&mut notes)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .hint_text(t("inspector.notes.placeholder", "Notes for whoever runs the slides"));
                    if ui.add(field).changed() {
                        draft.slide.notes = (!notes.trim().is_empty()).then_some(notes);
                    }
                },
            );
        }

        // Testing aid: SOFTPRESENTER_INSPECTOR_SCROLL=<points> opens the inspector scrolled down
        // that far, to take a picture of rows below the fold.
        let mut body = egui::ScrollArea::vertical().id_salt("inspector body").auto_shrink([false, false]);
        if let Some(down) =
            crate::testing_aids::var("SOFTPRESENTER_INSPECTOR_SCROLL").and_then(|v| v.parse::<f32>().ok())
        {
            body = body.vertical_scroll_offset(down);
        }
        body.show(ui, |ui| {
            // The controls get a fixed width, the column's own, and the column is given
            // that and the height they used, never what they measured: a control wider than
            // its room cannot widen the column and take the right margin with it.
            let room = ui.available_rect_before_wrap();
            // Where the rows start, wherever they are scrolled to: a row that decides its form
            // by the room the column has (Auto-start) measures from here, not from what is in
            // sight, so it never changes as the column scrolls.
            ui.data_mut(|data| data.insert_temp(body_top_id(), room.min.y));
            let inside =
                Rect::from_min_max(pos2(room.min.x, room.min.y + TOP), pos2(room.max.x, room.min.y + TOP + 100_000.0));
            let mut content = ui.new_child(egui::UiBuilder::new().max_rect(inside));
            {
                let ui = &mut content;
                {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    let visuals = ui.visuals_mut();
                    visuals.extreme_bg_color = FIELD;
                    visuals.widgets.inactive.weak_bg_fill = CONTROL;
                    visuals.widgets.inactive.bg_fill = CONTROL;
                    visuals.selection.bg_fill = BLUE;
                    if theme_slide {
                        theme_slide_panel(ui, state, media);
                    } else if layout {
                        crate::stage_editor::layout_panel(ui, state);
                    } else if nothing_picked {
                        slide_panel(ui, state);
                    } else {
                        tab_style(ui);
                        // With several objects selected, a change made here is made to them all.
                        let before = state.editing.as_ref().and_then(|draft| draft.selected_object().cloned());
                        let text = before.as_ref().is_some_and(|object| object.as_text().is_some());
                        match state.inspector.tab {
                            InspectorTab::Own if text => text_tab(ui, state, theme),
                            InspectorTab::Own => kind_tab(ui, state, theme, media),
                            InspectorTab::Box => box_tab(ui, state, theme),
                            InspectorTab::Animation => build_tab(ui, state),
                        }
                        let controls = ui.data_mut(|data| data.remove_temp(controls_used_id())).unwrap_or_default();
                        let look = state.inspector.chosen_look.take();
                        if ui.data_mut(|data| data.remove_temp(choice_made_id())).unwrap_or(false) {
                            state.inspector.new_step = true;
                        }
                        if let (Some(before), Some(draft)) = (before, state.editing.as_mut()) {
                            draft.share_change(theme, &before, &crate::editor::Chosen { look, controls });
                        }
                    }
                }
            }
            let used = content.min_rect().height();
            ui.allocate_rect(Rect::from_min_size(room.min, vec2(room.width(), TOP + used + BOTTOM)), Sense::hover());
        });
    });
    // Which of the panel's text fields has the keyboard now, if one has; not one elsewhere in the
    // window, such as the words being typed on the slide, which are drawn after the panel.
    let column = ui.max_rect();
    let focused = ui.memory(|memory| memory.focused()).filter(|_| ui.ctx().text_edit_focused());
    state.inspector.field_with_keys =
        focused.filter(|id| crate::kit::drawn_at(ui.ctx(), *id).is_some_and(|field| column.contains(field.center())));
    leave
}

/// The panel for a theme as a whole, shown in the Theme Editor when no box is selected.
fn theme_slide_panel(ui: &mut egui::Ui, state: &mut HomeState, media: &[MediaItem]) {
    let mut end_look_asked = None;
    let mut box_asked = None;
    let left_out = state.template_left_out.clone();
    let end_looks = state.theme_end_looks.clone();
    let picture_request = &mut state.theme_picture_request;
    let mut remove_picture = false;
    let Some(edit) = state.theme_edit.as_mut() else { return };
    let before = (edit.theme.name.clone(), edit.theme.background);
    ui.add_space(4.0);
    // The two names share a column as wide as the wider of them.
    let (name, size) = (t("inspector.theme.name", "Name"), t("inspector.theme.size", "Size"));
    let column = crate::studio::widest(ui, &[name, size], &FontId::proportional(12.5)).max(44.0);
    labelled_left(ui, column, name, |ui| {
        // As the window calls it (the built-in theme in the language set); typed back as shown,
        // the built-in theme keeps the app's name for it, so no translation is saved.
        let mut shown = crate::theme_store::shown_theme_name(&edit.theme).into_owned();
        if text_field(ui, f32::INFINITY, egui::TextEdit::singleline(&mut shown)).changed() {
            edit.theme.name = crate::theme_store::typed_theme_name(edit.theme.id, &shown);
        }
    });
    labelled_left(ui, column, size, |ui| {
        ui.label(egui::RichText::new("1920 × 1080").size(12.5).color(INK))
            .hint(t("inspector.theme.size.hint", "Every slide is 1920 by 1080; other sizes are not made yet."));
    });
    rule(ui);
    ui.horizontal(|ui| {
        let mut filled = edit.theme.background.is_some();
        let words = t("inspector.theme.background", "Background");
        let hint = t("inspector.theme.background.hint", "A colour behind everything on the slide");
        if tick(ui, &mut filled, words).hint(hint).changed() {
            edit.theme.background = filled.then_some(Rgba { r: 20, g: 30, b: 60, a: 255 });
        }
        if let Some(background) = edit.theme.background.as_mut() {
            let hint = t("inspector.theme.background.colour", "Background colour");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| colour(ui, background, hint));
        }
    });
    rule(ui);
    // A picture behind every slide drawn with the theme, while no media is showing.
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(t("inspector.theme.picture", "Picture")).size(13.0).strong().color(INK)).hint(t(
            "inspector.theme.picture.hint",
            "A picture behind every slide drawn with this theme, while no media is showing",
        ));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(file) = &edit.theme.background_picture {
                remove_picture = ui
                    .button(t("inspector.theme.picture.remove", "Remove"))
                    .hint(t("inspector.theme.picture.remove.hint", "Remove the theme’s background picture."))
                    .clicked();
                let name = shown_file_name(file, edit.theme.background_picture_name.as_deref(), media);
                if file_button(ui, name, ui.available_width()).clicked() {
                    *picture_request = true;
                }
            } else if ui
                .button(t("inspector.theme.picture.choose", "Choose…"))
                .hint(t("inspector.theme.picture.choose.hint", "Choose a picture from a file"))
                .clicked()
            {
                *picture_request = true;
            }
        });
    });
    rule(ui);
    // Song end: the theme's mark for the end of a song, in its colour, and the window that
    // changes it (`end_look`). Not on a Bible template: a passage has no such mark.
    let bible = edit.templates().get(edit.template).is_some_and(|template| template.bible);
    if !bible {
        let look = end_looks.get(edit.index).copied().unwrap_or_default();
        let mut change = false;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(t("inspector.theme.song_end", "Song end")).size(13.0).strong().color(INK))
                .hint(t(
                    "inspector.theme.song_end.hint",
                    "The mark under the last slide of a song drawn with this theme, when Settings \u{203a} Slides has it on",
                ));
            let ink = look.colour.map_or(INK, crate::home::color32);
            let face = crate::studio::marks(ui.ctx(), 13.0);
            ui.label(egui::RichText::new(crate::end_look::chip_words(look.mark)).font(face).color(ink));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                change = ui.button(t("inspector.theme.song_end.change", "Change\u{2026}")).clicked();
            });
        });
        if change {
            end_look_asked = Some(edit.index);
        }
        rule(ui);
    }
    // What this template leaves off the screens drawn with the theme: the words in use that
    // it has no box for, each with the key that adds one. Nothing when it leaves nothing out.
    if !left_out.is_empty() {
        box_asked = left_out_rows(ui, &left_out);
        rule(ui);
    }
    let about = t(
        "inspector.theme.about",
        "A song's slide uses, of the templates marked Songs, the one that suits what is on it: with the main language and a translation, the first with a box for both; with one language, the first with no translation box. Bible slides use the template marked Bible. Right-click a template to change what it is for. Songs and Bible slides are drawn with the main theme; right-click a theme to make it the main one.",
    );
    ui.label(egui::RichText::new(about).size(11.5).color(DIM));
    if before != (edit.theme.name.clone(), edit.theme.background) {
        // A theme always has a name.
        if edit.theme.name.trim().is_empty() {
            edit.theme.name = before.0;
        }
        edit.changed = true;
    }
    if remove_picture {
        state.set_theme_picture(None);
    }
    if let Some(theme) = end_look_asked {
        crate::end_look::open(state, theme, crate::end_look::Door::Editor);
    }
    // The box is added as the Add toolbar's A Box for Words adds one: in the middle, picked.
    if let (Some(words), Some(draft)) = (box_asked, state.editing.as_mut()) {
        crate::add_bar::add_words_box(draft, words.role, words.box_name);
    }
}

/// The rows saying what the open template leaves off the screens: a heading, then each kind of
/// words by name with Add a Box at the row's right end. A name too long for its room is cut
/// short, and said whole under the pointer. Returns the words a box was asked for.
fn left_out_rows(ui: &mut egui::Ui, left_out: &[crate::left_out::LeftOut]) -> Option<crate::left_out::LeftOut> {
    let mut asked = None;
    ui.label(
        egui::RichText::new(t("inspector.theme.left_out", "Not shown with this template"))
            .size(13.0)
            .strong()
            .color(INK),
    )
    .hint(t(
        "inspector.theme.left_out.hint",
        "Words in use that this template has no box for: screens drawn with this theme leave them out",
    ));
    for words in left_out {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let hint = tf(
                    "inspector.theme.left_out.add.hint",
                    "Add a box for {name} to this template, so screens with this theme show those words",
                    &[("name", &crate::i18n::quoted(&words.name))],
                );
                if ui.button(t("inspector.theme.left_out.add", "Add a Box")).hint(hint).clicked() {
                    asked = Some(words.clone());
                }
                let (place, over) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                let mut job =
                    egui::text::LayoutJob::simple_singleline(words.name.clone(), FontId::proportional(12.5), INK);
                job.wrap = egui::text::TextWrapping::truncate_at_width(place.width());
                let name = ui.ctx().fonts_mut(|fonts| fonts.layout_job(job));
                let cut = name.elided;
                ui.painter().galley(pos2(place.min.x, place.center().y - name.size().y / 2.0), name, INK);
                if cut {
                    over.full_name(words.name.as_str());
                }
            });
        });
    }
    asked
}

/// A bold label on the left, in a column `column` wide, and a control filling the rest of the row.
fn labelled_left(ui: &mut egui::Ui, column: f32, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(column, ROW), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(column);
            ui.label(egui::RichText::new(label).size(12.5).strong().color(INK));
        });
        add(ui);
    });
}

fn nothing_selected(ui: &mut egui::Ui) {
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(t("inspector.nothing", "Click something on the slide to select it."))
            .size(12.5)
            .color(Color32::from_gray(190)),
    );
    ui.label(
        egui::RichText::new(t(
            "inspector.nothing.how",
            "Drag to move it, drag a handle to resize it, press Delete to remove it. Arrow keys nudge.",
        ))
        .size(11.5)
        .color(DIM),
    );
}

/// The look of an object's tabs and the slide's panel: rows a key tall, their fields and menus
/// a step lighter than the panel, numbers in the fixed-width face.
fn tab_style(ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing = vec2(BETWEEN, ROWS_APART);
    ui.spacing_mut().interact_size.y = KEY;
    ui.spacing_mut().button_padding.x = VALUE_INSET;
    ui.style_mut().drag_value_text_style = egui::TextStyle::Monospace;
    let visuals = ui.visuals_mut();
    visuals.extreme_bg_color = WELL;
    visuals.widgets.inactive.weak_bg_fill = WELL;
    visuals.widgets.inactive.bg_fill = WELL;
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(9);
    }
}

/// A song's slide with nothing picked: what the slide itself has. Its label, the template it is
/// drawn with, and going on to the next slide by itself (its notes are the footer's Slide
/// Notes). A prop has none of these.
fn slide_panel(ui: &mut egui::Ui, state: &mut HomeState) {
    let of_song = state.edit_kind() == Some(crate::home::EditKind::Slides);
    let mut state_request = None;
    let templates = state.song_templates.clone();
    let group = state.edited_slide_group.clone();
    let Some(draft) = state.editing.as_mut() else { return };
    if !of_song {
        return nothing_selected(ui);
    }
    tab_style(ui);
    let captions = [
        t("slides.menu.label", "Label"),
        t("slides.menu.template", "Template"),
        t("inspector.row.go_next", "Go to Next"),
        t("slides.menu.group", "Group"),
    ];
    let column = caption_column(ui, &captions);
    let room = control_room(column);
    // Group: the group the slide is in, with its colour, and Change…, which opens the groups
    // to choose from. The groups are the song's, not the slide's, so the change is asked of
    // the app as the slide's own Group menu asks it, and is a step of the Edit view's Undo.
    if let Some((name, colour)) = group {
        let mut chosen = None;
        row(ui, column, captions[3], |ui| {
            let change = t("inspector.slide.group.change", "Change\u{2026}");
            let key_wide = crate::studio::flat_button_width(ui, &[change], &word_key_font(), 13.0);
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, KEY), Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.5, crate::home::group_dot_colour(colour));
            let said = if name.is_empty() { t("slides.menu.label.none", "None") } else { name.as_str() };
            // The name has all the room there is, so Change… stands at the row's right end; a
            // name too long for it is cut short, and said whole under the pointer.
            let name_room = vec2(room - 10.0 - key_wide - 2.0 * BETWEEN, KEY);
            let (place, over) = ui.allocate_exact_size(name_room, Sense::hover());
            let mut job = egui::text::LayoutJob::simple_singleline(said.to_owned(), FontId::proportional(13.0), INK);
            job.wrap = egui::text::TextWrapping::truncate_at_width(place.width());
            let words = ui.ctx().fonts_mut(|fonts| fonts.layout_job(job));
            let cut = words.elided;
            ui.painter().galley(pos2(place.min.x, place.center().y - words.size().y / 2.0), words, INK);
            if cut {
                over.full_name(said);
            }
            let key = word_key(ui, change, false, true).hint(t(
                "inspector.slide.group.hint",
                "This slide and the slides after it in its group become the group you choose",
            ));
            egui::Popup::menu(&key).show(|ui| {
                let title = t("inspector.slide.group.title", "This slide\u{2019}s group");
                ui.label(egui::RichText::new(title).size(11.5).color(DIM));
                ui.separator();
                // The names every Group menu offers, in the language set, and the slide's own when
                // it is another; the group it is in is ticked, named in whichever language.
                let names: Vec<&str> = crate::home::group_names().collect();
                let own = (!name.is_empty() && !names.iter().any(|have| sp_model::same_part(&name, have)))
                    .then_some(name.as_str());
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for offered in own.into_iter().chain(names.iter().copied()) {
                        let now = sp_model::same_part(&name, offered);
                        if ui.add(egui::Button::selectable(now, offered)).clicked() {
                            if !now {
                                chosen = Some(offered.to_owned());
                            }
                            ui.close();
                        }
                    }
                });
            });
        });
        if let Some(name) = chosen {
            state_request = Some((draft.at, crate::home::SlideRequest::Group(vec![draft.at.slide], name)));
        }
    }
    let before = (draft.slide.label.clone(), draft.slide.template, draft.slide.advance);
    let (mut label, mut template, mut advance) = before.clone();
    row(ui, column, captions[0], |ui| {
        let none = t("slides.menu.label.none", "None");
        let shown = label.as_deref().map_or(none, crate::home::slide_label_words).to_owned();
        dropdown(ui, room, egui::ComboBox::from_id_salt("slide label").selected_text(shown), |ui| {
            if ui.add(egui::Button::selectable(label.is_none(), none)).clicked() {
                label = None;
            }
            // In the language set, and ticked whatever language the slide's label was given in.
            for offered in crate::home::SLIDE_LABELS {
                let name = crate::i18n::tg(offered.0, offered.1);
                let ticked = crate::i18n::every_wording(offered).any(|said| label.as_deref() == Some(said));
                if ui.add(egui::Button::selectable(ticked, name)).clicked() {
                    label = Some(name.to_owned());
                }
            }
        })
        .hint(t("quickhelp.edit.slide_label", "A label for the slide, such as Blank Slide or Instrumental."));
    });
    // Which of the theme's templates the slide is drawn with. Usual lets the theme pick the one
    // that suits what is on the slide.
    if !templates.is_empty() {
        row(ui, column, captions[1], |ui| {
            let usual = t("slides.menu.template.usual", "Usual (the theme picks)");
            let current = template.filter(|id| templates.iter().any(|(have, _)| have == id));
            let shown = templates
                .iter()
                .find(|(id, _)| Some(*id) == current)
                .map_or(usual.to_owned(), |(id, name)| crate::theme_store::template_name(*id, name).into_owned());
            dropdown(ui, room, egui::ComboBox::from_id_salt("slide template").selected_text(shown), |ui| {
                for (id, name) in &templates {
                    let shown = crate::theme_store::template_name(*id, name);
                    if ui.add(egui::Button::selectable(current == Some(*id), shown.as_ref())).clicked() {
                        template = Some(*id);
                    }
                }
                if ui.add(egui::Button::selectable(current.is_none(), usual)).clicked() {
                    template = None;
                }
            })
            .hint(t("quickhelp.edit.slide_template", "Which of the theme\u{2019}s layouts this slide uses."));
        });
    }
    // Going on to the next slide by itself, after a time.
    row(ui, column, captions[2], |ui| {
        let after =
            |seconds: f32| tf("slides.menu.go_next.after", "After {n} Seconds", &[("n", &format!("{seconds:.0}"))]);
        let none = t("slides.menu.go_next.none", "None");
        let shown = advance.map_or(none.to_owned(), after);
        dropdown(ui, room, egui::ComboBox::from_id_salt("slide go to next").selected_text(shown), |ui| {
            if ui.add(egui::Button::selectable(advance.is_none(), none)).clicked() {
                advance = None;
            }
            for seconds in [3.0, 5.0, 8.0, 10.0, 15.0, 20.0, 30.0, 45.0, 60.0] {
                if ui.add(egui::Button::selectable(advance == Some(seconds), after(seconds))).clicked() {
                    advance = Some(seconds);
                }
            }
        })
        .hint(t("quickhelp.edit.slide_advance", "Go on to the next slide by itself after a time."));
    });
    if (label.clone(), template, advance) != before {
        draft.record();
        (draft.slide.label, draft.slide.template, draft.slide.advance) = (label, template, advance);
    }
    nothing_selected(ui);
    if state_request.is_some() {
        state.slide_request = state_request;
    }
}

/// True for a picture object whose file is a video, which plays in its box.
fn is_video_file(file: &str) -> bool {
    crate::media::is_video(std::path::Path::new(file))
}

fn shown_file_name<'a>(file: &str, saved: Option<&'a str>, media: &'a [MediaItem]) -> &'a str {
    if let Some(name) = saved.filter(|name| !name.is_empty()) {
        return name;
    }
    if !media.is_empty() {
        let resolved = crate::images::resolve(file);
        if let Some(item) = media.iter().find(|item| {
            !item.name.is_empty()
                && (item.path.as_path() == std::path::Path::new(file) || resolved.as_ref() == Some(&item.path))
        }) {
            return &item.name;
        }
    }
    picture_tab_name(file)
}

fn picture_tab_name(file: &str) -> &'static str {
    if is_video_file(file) { t("inspector.tab.video", "Video") } else { t("inspector.tab.picture", "Picture") }
}

fn file_button(ui: &mut egui::Ui, name: &str, width: f32) -> egui::Response {
    let words = crate::studio::spaced_within(ui, name, word_key_font(), INK, 0.0, width - 2.0 * VALUE_INSET);
    let cut = words.elided;
    value_cell(ui, width)
        .add(egui::Button::new(words).min_size(vec2(width, KEY)))
        .full_name_and_hint(
            t("inspector.row.file.hint", "Click to choose a different file for this picture or video."),
            cut.then_some(name),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The name of an object's own tab: what the object is.
fn own_tab_name(kind: &ObjectKind) -> &'static str {
    match kind {
        ObjectKind::Text { .. } => t("inspector.tab.text", "Text"),
        ObjectKind::Shape { .. } => t("inspector.tab.shape", "Shape"),
        ObjectKind::Image { file, .. } => picture_tab_name(file),
        ObjectKind::Web { .. } => t("inspector.web", "Web Page"),
        ObjectKind::Ndi { .. } => t("inspector.ndi", "NDI Source"),
        ObjectKind::Mirror { .. } => t("inspector.tab.mirror", "AirPlay"),
        ObjectKind::Screen { .. } => t("inspector.tab.screen", "Screen"),
    }
}

/// What an object is, in the words of the line that says what several picked objects are.
fn kind_words(kind: &ObjectKind) -> &'static str {
    match kind {
        ObjectKind::Text { .. } => t("inspector.kind.text", "text box"),
        ObjectKind::Shape { .. } => t("inspector.kind.shape", "shape"),
        ObjectKind::Image { file, .. } if is_video_file(file) => t("inspector.kind.video", "video"),
        ObjectKind::Image { .. } => t("inspector.kind.picture", "picture"),
        ObjectKind::Web { .. } => t("inspector.kind.web", "web page"),
        ObjectKind::Ndi { .. } => t("inspector.kind.ndi", "NDI source"),
        ObjectKind::Mirror { .. } => t("inspector.kind.mirror", "AirPlay"),
        ObjectKind::Screen { .. } => t("inspector.kind.screen", "screen picture"),
    }
}

/// The tabs for what is picked, with their names: the object's own tab first (several objects
/// of one kind keep their kind's tab; of different kinds they have none), then Box, then
/// Animation where objects come on and go off: on slides and props, not on a theme's template
/// or a stage layout. Empty with nothing picked.
fn tabs_for(state: &HomeState) -> Vec<(InspectorTab, &'static str)> {
    let Some(draft) = state.editing.as_ref() else { return Vec::new() };
    let picked = draft.selection();
    let mut kinds = draft.slide.objects.iter().filter(|object| picked.contains(&object.id)).map(|object| &object.kind);
    let Some(first) = kinds.next() else { return Vec::new() };
    // A picture and a video are different kinds here, though one kind of object holds both.
    let one_kind = kinds.all(|kind| own_tab_name(kind) == own_tab_name(first));
    let mut tabs = Vec::with_capacity(3);
    if one_kind {
        tabs.push((InspectorTab::Own, own_tab_name(first)));
    }
    tabs.push((InspectorTab::Box, t("inspector.tab.box", "Box")));
    if state.theme_edit.is_none() && !crate::stage_editor::is_stage(draft) {
        tabs.push((InspectorTab::Animation, t("inspector.tab.animation", "Animation")));
    }
    tabs
}

/// A web page box's address: what is typed is kept while the field has the keyboard, and taken
/// when it is left (with https:// put in front of a bare name). An address that isn't https is
/// refused, and says so. A box just added hands the field the keyboard, so the address can be
/// typed at once; `address` says so, and for how long (see [`AddressField`]).
fn web_address(
    ui: &mut egui::Ui,
    object: sp_model::Uuid,
    url: &mut String,
    address: &mut Option<AddressField>,
    also: &[&str],
    refusal: impl FnOnce(&str) -> Option<sp_video::web::Refusal>,
) -> f32 {
    let caption = t("inspector.row.address", "Address");
    let column = caption_column(ui, &[&[caption][..], also].concat());
    let id = ui.make_persistent_id(("web address", object));
    let bad_id = id.with("refused");
    let mut typed = ui.data_mut(|data| data.get_temp::<String>(id)).unwrap_or_else(|| url.clone());
    let mut field = None;
    row(ui, column, caption, |ui| {
        let edit = egui::TextEdit::singleline(&mut typed).id(id.with("field")).hint_text("https://…");
        field = Some(text_field(ui, control_room(column), edit));
    });
    let Some(field) = field else { return column };
    let has_keys = |ui: &egui::Ui| ui.memory(|memory| memory.has_focus(field.id));
    if ui.data_mut(|data| data.remove_temp::<bool>(egui::Id::unique("web address focus"))).is_some() {
        field.request_focus();
        *address = Some(AddressField { object, field: field.id, given: true });
    }
    // Typing in it, a click in it, or leaving it makes the field the person's: Delete,
    // Backspace and Undo work on its words from then on.
    if let Some(known) = address.as_mut().filter(|known| known.field == field.id)
        && (field.changed() || field.is_pointer_button_down_on() || !has_keys(ui))
    {
        known.given = false;
    }
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, typed));
    } else if field.lost_focus() {
        ui.data_mut(|data| data.remove::<String>(id));
        let typed = typed.trim();
        let typed =
            if !typed.is_empty() && !typed.contains("://") { format!("https://{typed}") } else { typed.to_owned() };
        let refused = !typed.is_empty() && !sp_video::web::allowed(&typed);
        if !refused {
            *url = typed;
        }
        ui.data_mut(|data| data.insert_temp(bad_id, refused));
    }
    let bad_address = ui.data(|data| data.get_temp::<bool>(bad_id)).unwrap_or(false);
    let (words, ink) = web_status_line(bad_address, refusal(url));
    line_of_words(ui, words, ink);
    line_of_words(ui, web_limits_line(), crate::studio::TEXT_DIM);
    column
}

fn web_status_line(bad_address: bool, refusal: Option<sp_video::web::Refusal>) -> (&'static str, Color32) {
    if bad_address {
        (
            t("inspector.web.refused", "Only web pages whose address starts with https:// can be shown."),
            crate::studio::TALLY,
        )
    } else if let Some(reason) = refusal {
        (crate::web_notices::wording(reason), crate::studio::TALLY)
    } else {
        (t("inspector.web.live", "The page shows, live, while the slide is on screen."), crate::studio::TEXT_DIM)
    }
}

pub(crate) fn web_limits_line() -> &'static str {
    t("inspector.web.limits", "The page can't open files, print, or use the camera or microphone.")
}

/// How a picture sits in its box: a row with the three ways.
fn fits_row(ui: &mut egui::Ui, column: f32, salt: &str, fit: &mut sp_model::ImageFit) {
    row(ui, column, t("inspector.row.fits", "Fits"), |ui| {
        let fits: Vec<(sp_model::ImageFit, &str)> =
            sp_model::ImageFit::ALL.iter().map(|fit| (*fit, fit_name(*fit))).collect();
        choice(
            ui,
            (salt, t("quickhelp.inspector.fits", "How the picture fits its box.")),
            control_room(column),
            fit,
            &fits,
        );
    });
}

/// An NDI source box's settings, shaped like [`web_address`]: the Source menu (the sources the
/// finder sees, less this app's own outputs) with Look again beside it, one line saying what
/// happens, then how the picture fits, which stream is received and whether sound is wanted.
fn ndi_source(
    ui: &mut egui::Ui,
    object: sp_model::Uuid,
    (source, scaling, quality, sound): (&mut String, &mut sp_model::ImageFit, &mut sp_model::NdiQuality, &mut bool),
    view: &mut crate::ndi_in::NdiView,
    installed: bool,
    download: &mut crate::ndi_download::NdiDownload,
    also: &[&str],
) -> f32 {
    let captions = [
        t("inspector.row.source", "Source"),
        t("inspector.row.fits", "Fits"),
        t("inspector.ndi.quality", "Quality"),
        t("inspector.ndi.sound", "Sound"),
    ];
    let column = caption_column(ui, &[&captions[..], also].concat());
    let room = control_room(column);
    let stopped = !source.is_empty() && view.stopped.contains(source);
    let runtime = installed && !view.unavailable();
    row(ui, column, captions[0], |ui| {
        let shown = if source.is_empty() {
            t("inspector.ndi.choose", "Choose a source\u{2026}").to_owned()
        } else if stopped {
            tf(
                "inspector.ndi.menu_not_sending",
                "{name} \u{b7} not sending",
                &[("name", sp_model::ndi_short_name(source))],
            )
        } else {
            crate::ndi_in::menu_name(source)
        };
        // Look again is as wide as its words, a shorter word where the usual is too long; the
        // menu has the rest, a long name cut short.
        let (key, english) = tk("inspector.ndi.look_again", "Look again");
        let again = crate::studio::within(ui, key, english, word_key_font(), 0.0, 74.0, false);
        let again_wide = crate::studio::flat_button_width(ui, &[&again], &word_key_font(), 13.0);
        let chooser = dropdown(
            ui,
            room - again_wide - BETWEEN,
            egui::ComboBox::from_id_salt(("ndi source", object)).selected_text(shown),
            |ui| {
                let selected = source.clone();
                for found in crate::ndi_in::source_choices(view, (!selected.is_empty()).then_some(selected.as_str())) {
                    ui.selectable_value(source, found.to_owned(), crate::ndi_in::menu_name(found));
                }
                if view.sources.is_empty() {
                    let none = t("inspector.ndi.none_found", "None found yet");
                    ui.label(egui::RichText::new(none).size(11.5).color(crate::studio::TEXT_DIM));
                }
            },
        );
        chooser.clone().hint(t("quickhelp.inspector.ndi_source", "The NDI source this box shows."));
        if ui.data_mut(|data| data.remove_temp::<bool>(egui::Id::unique("ndi source focus"))).is_some() {
            chooser.request_focus();
        }
        let hint = t("inspector.ndi.look_again.hint", "Look for NDI sources on the network again");
        if word_key(ui, &again, false, true).hint(hint).clicked() {
            view.look_again = true;
        }
    });
    let (words, amber) = crate::ndi_in::line(runtime, view.sources.len(), source, stopped);
    line_of_words(ui, &words, if amber { crate::studio::CARE } else { crate::studio::TEXT_DIM });
    // Without NDI, the key that opens the Install NDI window.
    if !installed && ui.button(crate::ndi_download::install_key()).clicked() {
        download.open(crate::ndi_download::Place::Home);
    }
    fits_row(ui, column, "ndi fits", scaling);
    let quality_name = |q: sp_model::NdiQuality| match q {
        sp_model::NdiQuality::Full => t("inspector.ndi.quality.full", "Full"),
        sp_model::NdiQuality::Light => t("inspector.ndi.quality.light", "Light"),
    };
    let qualities: Vec<(sp_model::NdiQuality, &str)> =
        sp_model::NdiQuality::ALL.iter().map(|q| (*q, quality_name(*q))).collect();
    row(ui, column, captions[2], |ui| {
        choice(
            ui,
            ("ndi quality", t("quickhelp.inspector.ndi_quality", "The quality the NDI source is taken at.")),
            room,
            quality,
            &qualities,
        )
    });
    let light = t("inspector.ndi.quality.light.about", "Light is the sender\u{2019}s smaller picture");
    line_of_words(ui, light, crate::studio::TEXT_FAINT);
    let hint = t("quickhelp.inspector.ndi_sound", "Whether the source\u{2019}s sound is wanted.");
    sound_row(ui, column, ("ndi sound", hint), sound);
    let later = t("inspector.ndi.sound.later", "Sound comes later");
    ui.label(egui::RichText::new(later).size(12.0).color(crate::studio::TEXT_FAINT)).hint(t(
        "inspector.ndi.sound.later.hint",
        "The setting is kept. SoftPresenter has no way yet to play a source\u{2019}s sound.",
    ));
    column
}

/// The Sound row of a box that shows a live source, an NDI source's or AirPlay's: Off or On.
fn sound_row(ui: &mut egui::Ui, column: f32, about: (&'static str, &'static str), sound: &mut bool) {
    let sounds = [(false, t("inspector.ndi.sound.off", "Off")), (true, t("inspector.ndi.sound.on", "On"))];
    row(ui, column, t("inspector.ndi.sound", "Sound"), |ui| choice(ui, about, control_room(column), sound, &sounds));
}

/// Which of the fill's parts a tab has, for what is picked.
#[derive(Clone, Copy)]
struct FillRows {
    /// The colour is captioned Behind, not Fill: everything picked shows a picture.
    behind: bool,
    /// The ramp at the end of the swatches, which opens the gradient: a shape's Fill has it,
    /// and Behind has it when one of the boxes has a gradient already (from an older file), so
    /// nothing saved is out of reach.
    gradient: bool,
}

/// The row for the colour inside a shape (Fill) or a box that shows a picture (Behind), with the
/// ramp to its gradient where it has one (see [`FillRows`]).
fn fill_rows(ui: &mut egui::Ui, column: f32, object: &mut sp_model::Object, rows: FillRows, panel: &mut Option<Panel>) {
    // Behind a picture, the colour shows in the bars beside it and while it hasn't come:
    // "Fill" there would read as how the picture fits.
    let caption = if rows.behind { t("inspector.row.behind", "Behind") } else { t("inspector.shape.fill", "Fill") };
    let clear = t("inspector.swatch.none", "None");
    let colour = (&mut object.fill, &mut object.gradient);
    fill_row(ui, column, (caption, clear), panel, colour, (rows.gradient, false));
}

/// The one row for the colour inside a box or a shape, its own fill: a text box's Behind, a
/// shape's Fill, and the Behind of a box that shows a picture. None (`clear_hint` says what it
/// leaves), the swatches, any colour, and last, where it has one (`ramp`), a ramp that opens the
/// colour's gradient ([`gradient_panel`]: Kind, Angle, To) in a panel over the rows under it,
/// or over those above it (`up`).
fn fill_row(
    ui: &mut egui::Ui,
    column: f32,
    (caption, clear_hint): (&str, &'static str),
    panel: &mut Option<Panel>,
    (fill, gradient): (&mut Option<Rgba>, &mut Option<sp_model::Gradient>),
    (ramp, up): (bool, bool),
) {
    let room = control_room(column);
    let (swatch_room, side) = if ramp { room_before_ramp(room, 10, 18.0) } else { (room, 0.0) };
    let look = Swatches { salt: "fill", room: swatch_room, count: 8, clear_hint: Some(clear_hint), mixed: None };
    let ends = fill.zip(gradient.as_ref().filter(|gradient| gradient.on())).map(|(fill, gradient)| (fill, gradient.to));
    let swatches = swatches_row(ui, column, caption, &look, |ui, look| {
        // A colour chosen for a box that had none starts part see-through over what is behind
        // it, as a new fill always has.
        let had = fill.is_some();
        if swatch_row(ui, look, fill)
            && !had
            && let Some(fill) = fill.as_mut()
        {
            fill.a = 160;
        }
        if ramp {
            ramp_swatch(ui, side, panel, Panel::BehindGradient, ends);
        }
    });
    if !ramp {
        return;
    }
    let title = t("inspector.row.gradient", "Gradient");
    panel_over(ui, panel, (Panel::BehindGradient, up), swatches, title, |ui| {
        // Drawing changes nothing: the gradient is written back only when a control changed it.
        let mut look = gradient.clone().unwrap_or_default();
        let before = look.clone();
        gradient_panel(ui, "fill gradient", fill.is_some(), &mut look);
        if look != before {
            *gradient = look.on().then_some(look);
        }
    });
}

/// A shape still called what the shape it `was` is called takes the name of the shape it is now:
/// another chosen from the list, or the plain rectangle and the rounded one as Corners reaches 0
/// and leaves it. A name of its own stays.
pub(crate) fn follow_shape_name(object: &mut sp_model::Object, was: sp_model::Shape) {
    if let ObjectKind::Shape { shape: now, .. } = object.kind
        && now != was
        && object.name == crate::editor::shape_name(was)
    {
        crate::editor::shape_name(now).clone_into(&mut object.name);
    }
}

/// The Outline control of the Box tab's Effects, for the line round a box (`Object::stroke`): a
/// switch that draws a white line [`BOX_OUTLINE`] points wide, or takes it away, with the dots
/// joined to it, which open [`outline_panel`]. A shape has the same on its own tab, on a row
/// that names it ([`outline_switch_named_by_its_row`]).
fn outline_switch(ui: &mut egui::Ui, panel: &mut Option<Panel>, object: &mut sp_model::Object) {
    let outlined = object.stroke.is_some();
    let outline = (t("inspector.row.outline", "Outline"), outlined);
    let hint = t("inspector.outline.more", "Outline: width and colour");
    if switch_with_more(ui, panel, Panel::BoxOutline, outline, hint) {
        switch_outline(object);
    }
}

/// Draws the line [`outline_switch`] switches on, or takes away the one there is.
fn switch_outline(object: &mut sp_model::Object) {
    let line = sp_model::StrokeLook { width: BOX_OUTLINE, color: Rgba::WHITE };
    object.set_stroke(object.stroke.is_none().then_some(line));
}

/// [`outline_switch`] on a row captioned Outline (a shape's own tab): the same line, the same
/// dots and the same panel, but the row's caption names it, so the switch says On or Off, as a
/// clock's Seconds does, and Outline is said once. The dots stay where they are whichever it says.
fn outline_switch_named_by_its_row(ui: &mut egui::Ui, panel: &mut Option<Panel>, object: &mut sp_model::Object) {
    let outlined = object.stroke.is_some();
    let (yes, no) = (t("settings.on", "On"), t("settings.off", "Off"));
    let most = switch_with_words_width(ui, yes).max(switch_with_words_width(ui, no));
    let words = (t("inspector.row.outline", "Outline"), if outlined { yes } else { no });
    let switch = switch_with_words(ui, f32::INFINITY, words, outlined, false)
        .hint(t("inspector.shape.stroke.hint", "Draw a line round the box or shape"));
    ui.add_space((most - switch.rect.width()).max(0.0));
    more_key(ui, panel, Panel::BoxOutline, t("inspector.outline.more", "Outline: width and colour"), false);
    if switch.clicked() {
        switch_outline(object);
    }
}

/// The panel [`outline_switch`] opens, over the rows under `against` (the row the switch is on):
/// Width, from 0 (no line) to 100 in steps of 0.2, and Colour, the eight swatches and any colour.
/// A colour chosen while there is no line draws one, as wide as the switch makes it.
fn outline_panel(ui: &mut egui::Ui, panel: &mut Option<Panel>, against: Rect, object: &mut sp_model::Object) {
    let title = t("inspector.row.outline", "Outline");
    panel_over(ui, panel, (Panel::BoxOutline, false), against, title, |ui| {
        let captions = [t("inspector.stroke.width", "Width"), t("inspector.row.colour", "Colour")];
        let column = caption_column(ui, &captions);
        let room = panel_room(column);
        let mut line = object.stroke.unwrap_or(sp_model::StrokeLook { width: 0.0, color: Rgba::WHITE });
        let before = line;
        row(ui, column, captions[0], |ui| {
            number(ui, &mut line.width, (NUMBER, ""), |d| d.speed(0.2).range(0.0..=100.0).max_decimals(1))
                .hint(t("inspector.shape.stroke.hint", "Draw a line round the box or shape"));
        });
        let colours = Swatches { salt: "box outline", room, count: 8, clear_hint: None, mixed: None };
        let mut picked = false;
        swatches_row(ui, column, captions[1], &colours, |ui, look| {
            picked = swatches_picked(ui, look, &mut line.color);
        });
        if line != before {
            if before.width == 0.0 && line.width == 0.0 {
                line.width = BOX_OUTLINE;
            }
            object.set_stroke((line.width > 0.0).then_some(line));
        }
        if picked {
            object.set_line_to_one_colour();
        }
    });
}

/// How wide the line round a box or a shape is when Outline is switched on, in slide units.
const BOX_OUTLINE: f32 = 4.0;

/// The Corners row, the same for a rectangle and for a screen picture on a stage layout: a slider
/// from 0% (sharp) to 100% (the roundest a rectangle can be, its short ends half circles), with
/// its percentage. `share` is how round the corners are now, as a share of that most (0 to 1).
/// Returns the new share when the slider or its number changed the whole percentage shown, so
/// a corner in between is kept until it is changed.
fn corners_row(ui: &mut egui::Ui, column: f32, share: f32, hint: &str) -> Option<f32> {
    let mut changed = None;
    row(ui, column, t("inspector.row.corners", "Corners"), |ui| {
        ui.spacing_mut().slider_width = control_room(column) - BETWEEN - PERCENT_BOX;
        let shown = (share * 100.0).round();
        let mut percent = shown;
        if percent_slider(ui, &mut percent, hint) && percent != shown {
            changed = Some(percent / 100.0);
        }
    });
    changed
}

/// The most a screen picture's corners are rounded, in slide pixels: half its box's shorter
/// side, as the screens draw it.
fn screen_corner_most(rect: sp_model::SlideRect) -> f32 {
    (rect.w.min(rect.h) / 2.0).max(0.0)
}

/// How round a screen picture's corners are (`corner`, in slide pixels, as it keeps them, so a
/// layout reads and draws the same in any version), as a share of the most its box `rect` can
/// round. More than that is drawn as that, so it is 1.
fn screen_corner_share(corner: f32, rect: sp_model::SlideRect) -> f32 {
    let most = screen_corner_most(rect);
    if most > 0.0 && corner > 0.0 { (corner / most).min(1.0) } else { 0.0 }
}

/// A screen picture's own rows on a stage layout, under which screen it shows: Corners, the same
/// slider as a rectangle's, for its box `rect`, and Label.
fn screen_rows(ui: &mut egui::Ui, column: f32, object: &mut sp_model::Object, rect: sp_model::SlideRect) {
    let ObjectKind::Screen { corner, label, .. } = &mut object.kind else { return };
    let hint = t("quickhelp.stage.corners", "How round the picture\u{2019}s corners are.");
    if let Some(share) = corners_row(ui, column, screen_corner_share(*corner, rect), hint) {
        *corner = share * screen_corner_most(rect);
    }
    row(ui, column, t("editor.screen.label", "Label"), |ui| {
        let none = t("editor.screen.label.none", "None");
        text_field(ui, control_room(column), egui::TextEdit::singleline(label).hint_text(none))
            .hint(t("quickhelp.stage.label", "Words over the picture, saying which screen it is."));
    });
}

/// The shadow a box or a shape starts with: 75 % black, falling down and to the right.
const BOX_SHADOW: sp_model::Shadow =
    sp_model::Shadow { color: Rgba::BLACK, opacity: 0.75, angle: 315.0, offset: 5.0, blur: 5.0 };

/// The room between the six keys that line an object up, [`KEY_WIDE`] each, across `room`:
/// [`BETWEEN`] where they fit so, and less where they don't.
fn line_up_gap(room: f32) -> f32 {
    ((room - 6.0 * KEY_WIDE) / 5.0).floor().clamp(1.0, BETWEEN)
}

/// Three bars with the same room between them: spread out left to right (`across`), or top to
/// bottom.
fn spread_mark(painter: &egui::Painter, cell: Rect, across: bool, ink: Color32) {
    let c = cell.center();
    for step in [-6.0, 0.0, 6.0] {
        let bar = if across {
            Rect::from_center_size(pos2(c.x + step, c.y), vec2(2.5, 12.0))
        } else {
            Rect::from_center_size(pos2(c.x, c.y + step), vec2(12.0, 2.5))
        };
        painter.rect_filled(bar, 1.0, ink);
    }
}

/// A triangle standing on a line: mirror left to right (`across`), or top to bottom.
fn flip_mark(painter: &egui::Painter, cell: Rect, across: bool, ink: Color32) {
    let c = cell.center();
    let (a, b) = if across { (vec2(-6.0, 4.0), vec2(6.0, 4.0)) } else { (vec2(-4.0, -6.0), vec2(-4.0, 6.0)) };
    let tip = if across { vec2(0.0, -5.0) } else { vec2(5.0, 0.0) };
    painter.add(egui::Shape::convex_polygon(vec![c + a, c + b, c + tip], ink, Stroke::NONE));
}

/// The object's own tab for everything but text: what makes it what it is. For a shape that
/// is which shape, its fill and its outline. A box that shows a picture (a picture, a video, a
/// web page, an NDI source, AirPlay, a screen picture) ends with Behind: the colour of the box
/// itself, which shows in the bars beside the picture and while it hasn't come.
fn kind_tab(ui: &mut egui::Ui, state: &mut HomeState, theme: &Theme, media: &[MediaItem]) {
    let stage = state.editing.as_ref().is_some_and(crate::stage_editor::is_stage) && state.theme_edit.is_none();
    let screens = if stage { state.screens.clone() } else { Vec::new() };
    let address = &mut state.inspector.address;
    let gradient_ramp_for = &mut state.inspector.gradient_ramp_for;
    let panel = &mut state.inspector.panel;
    let (ndi_view, ndi_installed, ndi_download) = (&mut state.ndi, state.ndi_available, &mut state.ndi_download);
    let mirror_view = &state.mirror;
    let Some(draft) = state.editing.as_mut() else { return nothing_selected(ui) };
    // Behind's ramp to a gradient is there only for a box saved with a gradient (by an older
    // version), so nothing saved is out of reach. Whether it shows is settled when the boxes are
    // picked, not as they are changed: a gradient set to a plain colour leaves it where it is.
    let picked = draft.selection();
    if draft.slide.objects.iter().any(|object| picked.contains(&object.id) && object.gradient.is_some()) {
        gradient_ramp_for.clone_from(&picked);
    }
    let behind = FillRows { behind: true, gradient: *gradient_ramp_for == picked };
    let also = [t("inspector.row.behind", "Behind")];
    let serial = draft.serial;
    // The box as the screens draw it, for a screen picture's corners.
    let rect = draft.selected_object().map(|object| object_frame(&draft.slide, object, theme));
    let (Some(rect), Some(object)) = (rect, draft.selected_object_mut()) else {
        return nothing_selected(ui);
    };
    let object_id = object.id;
    // A screen picture: which screen it shows, then its corners and its label.
    if matches!(object.kind, ObjectKind::Screen { .. }) {
        crate::stage_editor::screen_settings(ui, object, &screens);
        let captions = [t("inspector.row.corners", "Corners"), t("editor.screen.label", "Label"), also[0]];
        let column = caption_column(ui, &captions);
        screen_rows(ui, column, object, rect);
        return fill_rows(ui, column, object, behind, panel);
    }
    if let ObjectKind::Shape { shape: was, .. } = object.kind {
        let captions = [
            t("inspector.tab.shape", "Shape"),
            t("inspector.shape.fill", "Fill"),
            t("inspector.row.outline", "Outline"),
            t("inspector.row.corners", "Corners"),
        ];
        let column = caption_column(ui, &captions);
        // Which shape it is: each with its picture before its name, all in view at once.
        row(ui, column, captions[0], |ui| {
            let (mut chosen, mut picked) = (was, false);
            let shown = (crate::icons::shape_atom(was), crate::editor::shape_name(was));
            let list = dropdown(
                ui,
                control_room(column),
                egui::ComboBox::from_id_salt("which shape").selected_text(shown).height(SHAPE_LIST_TALL),
                |ui| {
                    for shape in sp_model::Shape::ALL {
                        let named = (crate::icons::shape_atom(shape), crate::editor::shape_name(shape));
                        if ui.selectable_value(&mut chosen, shape, named).clicked() {
                            note_chosen(ui, "which shape");
                            picked = true;
                        }
                    }
                },
            )
            .hint(t("quickhelp.inspector.shape_kind", "Make this shape another, keeping its place, size and colours."));
            // The one it already says too, in place of an outline of its own.
            if picked {
                object.set_shape(chosen);
            }
            // Testing aid: SOFTPRESENTER_CAPTURE_SHAPE_MENU=inspector opens this list once, for
            // a capture.
            static LIST_OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_SHAPE_MENU").as_deref() == Some("inspector")
                && !LIST_OPENED.swap(true, std::sync::atomic::Ordering::Relaxed)
            {
                egui::Popup::open_id(ui.ctx(), list.id.with("popup"));
            }
        });
        // A rectangle's corners, from sharp to ends fully round: the plain rectangle and the
        // rounded one are one shape here, so the row stays while the slider crosses 0.
        if let Some(share) = object.corner() {
            let hint = t(
                "quickhelp.inspector.shape_corners",
                "How round the rectangle\u{2019}s corners are. At 0% they are sharp; at 100% its short ends are fully round.",
            );
            if let Some(share) = corners_row(ui, column, share / sp_model::Shape::CORNER_MOST, hint) {
                object.kind.set_corner(share * sp_model::Shape::CORNER_MOST);
            }
        }
        follow_shape_name(object, was);
        fill_rows(ui, column, object, FillRows { behind: false, gradient: true }, panel);
        // Outline: the Box tab's own control and panel, which a shape has here on a row that
        // names it.
        let outline = row(ui, column, captions[2], |ui| outline_switch_named_by_its_row(ui, panel, object));
        outline_panel(ui, panel, outline, object);
        return;
    }
    let mut video = false;
    let web_frame = object.frame.unwrap_or(sp_model::WHOLE_SLIDE);
    let hidden = object.hidden;
    let column = match &mut object.kind {
        ObjectKind::Text { .. } | ObjectKind::Shape { .. } | ObjectKind::Screen { .. } => return,
        // A picture: how it sits in its place.
        ObjectKind::Image { file, file_name, fit, .. } => {
            let captions =
                [&[t("inspector.row.file", "File"), t("inspector.row.fits", "Fits")][..], &also[..]].concat();
            let column = caption_column(ui, &captions);
            let name = shown_file_name(file, file_name.as_deref(), media);
            row(ui, column, captions[0], |ui| {
                if file_button(ui, name, control_room(column)).clicked() {
                    state.replace_picture_request = Some((serial, object_id));
                }
            });
            fits_row(ui, column, "picture fit", fit);
            video = is_video_file(file);
            column
        }
        // A web page: its address. The page is laid out at the box's size.
        ObjectKind::Web { url } => web_address(ui, object_id, url, address, &also, |url| {
            if hidden { None } else { state.web_notices.refusal(url, web_frame) }
        }),
        // An NDI source: which one, and how its picture is received and shown.
        ObjectKind::Ndi { source, scaling, quality, sound } => {
            let ndi = (source, scaling, quality, sound);
            ndi_source(ui, object_id, ndi, ndi_view, ndi_installed, ndi_download, &also)
        }
        // AirPlay: who is showing a screen, how its picture sits in the box, and whether its sound
        // is heard.
        ObjectKind::Mirror { scaling, sound } => {
            let ink = if mirror_view.on { crate::studio::TEXT_DIM } else { crate::studio::CARE };
            line_of_words(ui, &crate::mirror::line(mirror_view), ink);
            let captions = [t("inspector.row.fits", "Fits"), t("inspector.ndi.sound", "Sound")];
            let column = caption_column(ui, &[&captions[..], &also[..]].concat());
            fits_row(ui, column, "mirror fits", scaling);
            let hint = t(
                "quickhelp.inspector.mirror_sound",
                "Whether the device\u{2019}s sound is heard while this box is on the audience\u{2019}s screens.",
            );
            sound_row(ui, column, ("mirror sound", hint), sound);
            column
        }
    };
    fill_rows(ui, column, object, behind, panel);
    if video {
        let plays = t("inspector.video.plays", "It plays from the start while the slide is on screen.");
        line_of_words(ui, plays, crate::studio::TEXT_DIM);
    }
}

/// The Box tab, the same seven rows for every kind of object: Place, Align, Rotate with the two
/// flips beside it, Opacity with its number, Effects (Outline and Shadow, each a switch with
/// the key to its look; a shape's outline is on its own tab), Order and Object. The colour in a
/// box is not here: a text box's is the Text tab's Behind, a shape's its own tab's Fill, and
/// one that shows a picture has Behind on its own tab.
fn box_tab(ui: &mut egui::Ui, state: &mut HomeState, theme: &Theme) {
    let stage = state.editing.as_ref().is_some_and(crate::stage_editor::is_stage) && state.theme_edit.is_none();
    let for_theme = state.theme_edit.is_some() || stage;
    // Undo and Redo here take the Edit view's steps in turn, as Command-Z does.
    let history = (state.can_undo(false), state.can_undo(true));
    let menu_asked = &mut state.menu_asked;
    let lock_shape = &mut state.inspector.lock_shape;
    let panel = &mut state.inspector.panel;
    let rename_started = &mut state.rename_started;
    let Some(draft) = state.editing.as_mut() else { return };
    let picked = draft.selection();
    // With several picked: how many, and what they are.
    let mut kinds: Vec<String> = Vec::new();
    // A shape's outline is on its own tab, so with a shape among them Effects has Shadow alone.
    let any_shape = draft
        .slide
        .objects
        .iter()
        .any(|object| picked.contains(&object.id) && matches!(object.kind, ObjectKind::Shape { .. }));
    for object in draft.slide.objects.iter().filter(|object| picked.contains(&object.id)) {
        let kind = kind_words(&object.kind).to_owned();
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    let themed = draft.selected_object().map(|object| object_frame(&draft.slide, object, theme));
    let (Some(frame), Some(object)) = (themed, draft.selected_object_mut()) else {
        return nothing_selected(ui);
    };
    let captions = [
        t("inspector.row.place", "Place"),
        t("inspector.row.align", "Align"),
        t("inspector.row.rotate", "Rotate"),
        t("inspector.shape.opacity", "Opacity"),
        t("inspector.row.effects", "Effects"),
        t("inspector.row.order", "Order"),
        t("inspector.row.object", "Object"),
    ];
    let column = caption_column(ui, &captions);
    let room = control_room(column);
    let [place, arrange, rotate, opacity, effects, order, named] = captions;
    if picked.len() > 1 {
        let count = crate::i18n::tn("inspector.several", picked.len() as u64, "{n} object", "{n} objects", &[]);
        scope_line(ui, true, &count, &kinds.join(", "));
    }
    let mut edited = frame;

    row_tall(ui, column, place, MINI, |ui| {
        // The sign that keeps the box's shape stands between its width and its height.
        let lock_wide = 12.0;
        let each = mini_width(room - lock_wide - BETWEEN, 4);
        let shape = frame.w / frame.h.max(1.0);
        // A line is thinner than a box may be made, and showing its measures mustn't change them.
        let (least_w, least_h) = (MIN_SIDE.min(frame.w), MIN_SIDE.min(frame.h));
        mini_named(
            ui,
            (
                each,
                t(
                    "quickhelp.inspector.x",
                    "How far the box is from the slide\u{2019}s left edge, in the slide\u{2019}s pixels.",
                ),
            ),
            "X",
            &mut edited.x,
            |d| d.range(-FARTHEST..=FARTHEST),
        );
        mini_named(
            ui,
            (
                each,
                t(
                    "quickhelp.inspector.y",
                    "How far the box is from the slide\u{2019}s top edge, in the slide\u{2019}s pixels.",
                ),
            ),
            "Y",
            &mut edited.y,
            |d| d.range(-FARTHEST..=FARTHEST),
        );
        let wide = t("edit.status.w", "W").to_uppercase();
        mini_named(
            ui,
            (each, t("quickhelp.inspector.width", "How wide the box is, in the slide\u{2019}s pixels.")),
            &wide,
            &mut edited.w,
            |d| d.range(least_w..=10_000.0),
        );
        let lock = ui
            .add_sized(
                [lock_wide, KEY],
                egui::Button::selectable(*lock_shape, egui::RichText::new("=").size(11.0)).frame(false),
            )
            .hint(t("inspector.shape.lock.hint", "Keep the box's shape when its width or height changes"));
        if lock.clicked() {
            *lock_shape = !*lock_shape;
        }
        let high = t("edit.status.h", "H").to_uppercase();
        mini_named(
            ui,
            (each, t("quickhelp.inspector.height", "How tall the box is, in the slide\u{2019}s pixels.")),
            &high,
            &mut edited.h,
            |d| d.range(least_h..=10_000.0),
        );
        if *lock_shape && frame.w > 0.0 && frame.h > 0.0 {
            if edited.w != frame.w {
                edited.h = (edited.w / shape).max(MIN_SIDE);
            } else if edited.h != frame.h {
                edited.w = (edited.h * shape).max(MIN_SIDE);
            }
        }
    });

    // Line the object up with the slide's sides or middle; with three or more picked, spread
    // them out evenly too, which is done once this object is let go of.
    let mut spread: Option<bool> = None;
    row(ui, column, arrange, |ui| {
        // Six keys at the design's width in every language: where a long caption leaves them
        // less room, they stand closer together, never narrower.
        ui.spacing_mut().item_spacing.x = line_up_gap(room);
        let hints = [
            t("inspector.arrange.left", "Line up with the left of the slide"),
            t("inspector.arrange.centre", "Centre across the slide"),
            t("inspector.arrange.right", "Line up with the right of the slide"),
            t("inspector.arrange.top", "Line up with the top of the slide"),
            t("inspector.arrange.middle", "Centre down the slide"),
            t("inspector.arrange.bottom", "Line up with the bottom of the slide"),
        ];
        for (which, hint) in hints.into_iter().enumerate() {
            let key = square_key(ui, KEY_WIDE, (false, false), hint, |p, cell, ink| align_mark(p, cell, which, ink));
            if key.clicked() {
                match which {
                    0 => edited.x = 0.0,
                    1 => edited.x = (SLIDE_WIDTH - edited.w) / 2.0,
                    2 => edited.x = SLIDE_WIDTH - edited.w,
                    3 => edited.y = 0.0,
                    4 => edited.y = (SLIDE_HEIGHT - edited.h) / 2.0,
                    _ => edited.y = SLIDE_HEIGHT - edited.h,
                }
            }
        }
    });
    // With three or more picked, the two keys that spread them out evenly, on a line of their
    // own under the six.
    if picked.len() > 2 {
        row(ui, column, "", |ui| {
            ui.spacing_mut().item_spacing.x = line_up_gap(room);
            for (across, hint) in [
                (true, t("inspector.arrange.spread_across", "Spread them out evenly, left to right")),
                (false, t("inspector.arrange.spread_down", "Spread them out evenly, top to bottom")),
            ] {
                let key =
                    square_key(ui, KEY_WIDE, (false, false), hint, |p, cell, ink| spread_mark(p, cell, across, ink));
                if key.clicked() {
                    spread = Some(across);
                }
            }
        });
    }
    if edited != frame {
        object.frame = Some(edited);
    }

    row(ui, column, rotate, |ui| {
        number(
            ui,
            &mut object.rotation,
            (NUMBER, t("quickhelp.inspector.rotation", "Turn the box, in degrees.")),
            |d| d.speed(0.5).range(-360.0..=360.0).suffix("°").max_decimals(1),
        );
        // After the angle: mirror it left to right, or top to bottom.
        for (across, hint) in [
            (true, t("inspector.flip.across", "Mirror it left to right")),
            (false, t("inspector.flip.down", "Mirror it top to bottom")),
        ] {
            let on = if across { object.flip_h } else { object.flip_v };
            if square_key(ui, KEY_WIDE, (on, false), hint, |p, cell, ink| flip_mark(p, cell, across, ink)).clicked() {
                if across {
                    object.flip_h = !on;
                } else {
                    object.flip_v = !on;
                }
            }
        }
    });

    row(ui, column, opacity, |ui| {
        // How solid the object is: the slider, and beside it the percentage, which can be typed.
        ui.spacing_mut().slider_width = room - BETWEEN - PERCENT_BOX;
        // It shows a whole percentage, and an opacity in between is kept until it is changed.
        let shown = (object.opacity * 100.0).round();
        let mut percent = shown;
        let hint = t("quickhelp.inspector.opacity", "How solid the box is. At 100% nothing shows through it.");
        if percent_slider(ui, &mut percent, hint) && percent != shown {
            object.opacity = (percent / 100.0).clamp(0.0, 1.0);
        }
    });

    // Effects: Outline and Shadow, each a switch with the key to its look beside it.
    let shadowed = object.shadow.is_some();
    let effects = row(ui, column, effects, |ui| {
        if !any_shape {
            outline_switch(ui, panel, object);
        }
        let shadow = (t("inspector.shadow", "Shadow"), shadowed);
        let hint = t("inspector.shadow.more", "Shadow: angle, offset, blur, opacity and colour");
        if switch_with_more(ui, panel, Panel::BoxShadow, shadow, hint) {
            object.shadow = (!shadowed).then_some(BOX_SHADOW);
        }
    });
    outline_panel(ui, panel, effects, object);
    let title = t("inspector.shadow", "Shadow");
    panel_over(ui, panel, (Panel::BoxShadow, false), effects, title, |ui| {
        // Without a shadow its rows are there, greyed: a box keeps no look for one it hasn't got.
        let on = object.shadow.is_some();
        let mut look = object.shadow.unwrap_or(BOX_SHADOW);
        shadow_panel(ui, "box shadow", on, &mut look);
        if on {
            object.shadow = Some(look);
        } else {
            panel_note(ui, t("inspector.box_shadow.off", "Shadow is off. Switch it on to set its look."));
        }
    });

    let mut restack: Option<bool> = None;
    row(ui, column, order, |ui| {
        if word_key(ui, t("inspector.order.forward", "Forward"), false, true)
            .hint(t("inspector.forward.hint", "Move in front of the next object"))
            .clicked()
        {
            restack = Some(true);
        }
        if word_key(ui, t("inspector.order.back", "Back"), false, true)
            .hint(t("inspector.backward.hint", "Move behind the previous object"))
            .clicked()
        {
            restack = Some(false);
        }
    });

    // Rename starts retyping the name where it is listed, under Objects, as a double click on
    // it there does.
    let (mut delete, mut duplicate, mut rename) = (false, false, false);
    row(ui, column, named, |ui| {
        // Their names where the three fit the row at the usual size; where they don't, in a
        // language with longer words, all three are pictures that say their names under the
        // pointer. Never two lines, and never some of each.
        let rename_hint = t("inspector.rename.hint", "Retype its name in the Objects list");
        let duplicate_hint =
            crate::keys::hint(t("inspector.duplicate.hint", "Make a copy of it beside it"), "D", false);
        let delete_hint = t("inspector.delete.hint", "Remove this object from the slide (Delete)");
        let keys: [(&str, &str, crate::icons::Icon); 3] = [
            (t("inspector.rename", "Rename"), rename_hint, crate::icons::Icon::Pencil),
            (t("inspector.duplicate", "Duplicate"), duplicate_hint.as_str(), crate::icons::Icon::Stack),
            (t("inspector.delete", "Delete"), delete_hint, crate::icons::Icon::Trash),
        ];
        // A name is one object's: Rename is greyed while several are picked.
        let one = picked.len() == 1;
        let several = t("inspector.rename.several", "Pick one object to rename it");
        let mut pressed = [false; 3];
        if object_keys_named(ui, room) {
            for (at, (words, hint, _)) in keys.into_iter().enumerate() {
                let can = at != 0 || one;
                pressed[at] = word_key(ui, words, false, can).hint_or_greyed(hint, (!can).then_some(several)).clicked();
            }
        } else {
            for (at, (words, hint, icon)) in keys.into_iter().enumerate() {
                let can = at != 0 || one;
                ui.add_enabled_ui(can, |ui| {
                    let key = square_key(ui, KEY_WIDE, (false, false), "", |painter, cell, ink| {
                        let glyph = Rect::from_center_size(cell.center(), vec2(14.0, 14.0));
                        crate::icons::paint(painter, icon, glyph, ink);
                    });
                    // Its name always; what it does in its place while Quick Help is on.
                    let key = key.name_or_hint(words, hint);
                    key.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can, words));
                    pressed[at] = key.reason(several).clicked();
                });
            }
        }
        [rename, duplicate, delete] = pressed;
    });
    let renamed = (object.id, crate::editor::object_name(object));
    let follows_theme =
        object.frame.is_none() && object.rotation == 0.0 && object.opacity == 1.0 && object.fill.is_none();

    let mut reset = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(FOOT_APART, FOOT_APART);
        for (words, redo, hint) in [
            (
                t("inspector.undo", "Undo"),
                false,
                crate::keys::hint(t("inspector.undo.hint", "Undo the last change"), "Z", false),
            ),
            (t("inspector.redo", "Redo"), true, crate::keys::hint(t("inspector.redo.hint", "Redo it"), "Z", true)),
        ] {
            let can = if redo { history.1 } else { history.0 };
            if word_key(ui, words, false, can)
                .hint_or_greyed(hint, (!can).then(|| crate::home::nothing_to(redo)))
                .clicked()
            {
                use crate::menubar::Action;
                *menu_asked = Some(if redo { Action::Redo } else { Action::Undo });
            }
        }
        if !for_theme {
            let words = t("inspector.reset_to_theme", "Reset to theme");
            let hint = t("inspector.reset_to_theme.hint", "Put this object back where the theme has it");
            reset = word_key(ui, words, false, !follows_theme).hint(hint).clicked();
        }
    });
    if let Some(across) = spread {
        draft.distribute(theme, across);
    }
    if let Some(forward) = restack {
        draft.restack(forward);
    }
    if reset {
        draft.reset_to_theme();
    }
    if rename {
        draft.renaming = Some(renamed);
        *rename_started = true;
    }
    if duplicate {
        let copies = draft.copied(theme);
        draft.paste(&copies);
    }
    if delete {
        draft.delete_selected();
    }
}

/// Whether the Box tab's Rename, Duplicate and Delete have their names: where the three fit one
/// line across `room` at the usual size, in the language set. Otherwise all three are pictures.
fn object_keys_named(ui: &egui::Ui, room: f32) -> bool {
    let names =
        [t("inspector.rename", "Rename"), t("inspector.duplicate", "Duplicate"), t("inspector.delete", "Delete")];
    let wide: f32 =
        names.iter().map(|name| crate::studio::flat_button_width(ui, &[name], &word_key_font(), 13.0)).sum();
    wide + 2.0 * BETWEEN <= room
}

/// How far apart the keys at the foot of a tab are, side by side and where they wrap.
const FOOT_APART: f32 = 6.0;

/// What the Shows menu takes round its list: the toolkit's margin above and below it, and as
/// much again to the window's edge, so it never opens hard against the edge.
const SHOWS_FRAME: f32 = 24.0;
/// The least the Shows menu is tall where the window has hardly any room: four lines.
const SHOWS_LEAST: f32 = 128.0;

/// How many lines the Shows menu lists: its own words, the simple links, and then under a
/// separator and their heading the timers: the first one running and each by name.
fn shows_menu_lines(timers: usize) -> usize {
    1 + sp_model::TextLink::SIMPLE.len() + 2 + 1 + timers
}

/// How tall the Shows menu opens: `lines` lines, each a row of the menu `row` tall (a control's
/// height and the room under it), as far as the window has `room` for the list, and never less
/// than [`SHOWS_LEAST`]. Every line is in view without scrolling until the list is taller than
/// the window has room for; past that the list scrolls.
fn shows_menu_height(lines: usize, row: f32, room: f32) -> f32 {
    (lines as f32 * row).min(room.max(SHOWS_LEAST))
}

/// The room a format's list keeps beside its words: the inset at each side, and its arrow.
const FORMAT_LIST_EDGES: f32 = 2.0 * VALUE_INSET + 30.0;

/// A timer format as a pattern, for where its words are too long: the two long ones.
fn timer_format_pattern(format: TimerFormat) -> Option<&'static str> {
    match format {
        TimerFormat::HoursMinutesSeconds => Some("H:MM:SS"),
        TimerFormat::MinutesSeconds => Some("M:SS"),
        _ => None,
    }
}

/// The Format menu of a text box showing a timer (a stage layout's Timer item too): which
/// parts of the timer's time it shows, `width` wide. A format whose words don't fit is named by
/// its pattern (the list itself has the words).
fn timer_format_menu(ui: &mut egui::Ui, width: f32, format: &mut TimerFormat, salt: &str) -> egui::Response {
    let options = timer_format_options();
    let full = options.iter().find(|(have, _)| have == format).map_or("", |(_, name)| name);
    let fits = crate::studio::widest(ui, &[full], &FontId::proportional(13.5)) + FORMAT_LIST_EDGES <= width;
    let shown = if fits { full } else { timer_format_pattern(*format).unwrap_or(full) };
    dropdown(ui, width, egui::ComboBox::from_id_salt(salt).selected_text(shown), |ui| {
        for (option, name) in options {
            ui.selectable_value(format, option, name);
        }
    })
    .hint(t("inspector.timer_format.hint", "Choose which parts of the timer to show."))
}

/// The words a box's Shows menu shows for its link, `room` wide: the link's name, or for a timer
/// "Timer:" and the timer's name (the first one running, or that it has gone), the name alone
/// where those words would run past the menu (less its padding and arrow).
fn link_words(ui: &egui::Ui, link: sp_model::TextLink, timers: &[(sp_model::Uuid, String)], room: f32) -> String {
    let sp_model::TextLink::Timer { id, .. } = link else { return link_name(link).to_owned() };
    let name = match id {
        None => first_timer_name(),
        Some(id) => timers.iter().find(|(have, _)| *have == id).map_or(gone_timer_name(), |(_, name)| name.as_str()),
    };
    let full = timer_link_name(name);
    if crate::studio::widest(ui, &[full.as_str()], &FontId::proportional(13.0)) <= room - 40.0 {
        full
    } else {
        crate::i18n::fill(crate::i18n::ts("inspector.link.timer", "Timer: {name}"), &[("name", name)])
    }
}

/// How tall a menu of `lines` lines opens under or over the row it is in: as tall as its lines
/// where the window has that much room under the row or over it (less its frame), so no choice
/// hides below a scroll until the list is taller than the window. A line is a control's height
/// and the room under it.
fn menu_height(ui: &egui::Ui, lines: usize) -> f32 {
    let app_style = ui.ctx().global_style();
    let row_height = app_style.spacing.interact_size.y + app_style.spacing.item_spacing.y;
    let window = ui.ctx().content_rect();
    let at = ui.max_rect();
    let under_or_over = (window.max.y - at.max.y).max(at.min.y - window.min.y);
    shows_menu_height(lines, row_height, under_or_over - SHOWS_FRAME)
}

/// The Shows menu of a text box, `room` wide: its own words, or something that changes in their
/// place, chosen from what every editor offers ([`link_choices`]), the timers apart under their
/// heading. Choosing what it shows already keeps the link's settings.
fn shows_menu(
    ui: &mut egui::Ui,
    room: f32,
    link: &mut Option<sp_model::TextLink>,
    timers: &[(sp_model::Uuid, String)],
) {
    let own = t("inspector.shows.own", "Its own words");
    let shown = link.map_or_else(|| own.to_owned(), |linked| link_words(ui, linked, timers, room));
    let height = menu_height(ui, shows_menu_lines(timers.len()));
    // The toolkit gives a new menu's area 400 points whatever the menu asks for, so that is
    // raised while the menu is made, and put back, as the Keys page's choosers are.
    let taller = crate::home::settings::keys_card::TallerLists::raise(ui.ctx(), height + 60.0);
    dropdown(ui, room, egui::ComboBox::from_id_salt("linked text").selected_text(shown).height(height), |ui| {
        if ui.add(egui::Button::selectable(link.is_none(), own)).clicked() {
            *link = None;
        }
        for (option, words) in link_choices(timers) {
            if matches!(option, sp_model::TextLink::Timer { id: None, .. }) {
                ui.separator();
                crate::live_tabs::menu_heading(ui, t("right.tab.timers", "Timers"));
            }
            if ui.add(egui::Button::selectable(link_chosen(*link, option), words)).clicked() {
                *link = Some(link_taken(*link, option));
            }
        }
    })
    .hint(t(
        "inspector.text.linked.hint",
        "Show something that changes, such as the time or a timer, instead of these words",
    ));
    drop(taller);
}

/// A stage Timer item's Shows menu, `room` wide: which timer it shows, the first one running or
/// one by name, as every box's Shows menu offers them. The item shows a timer, whichever.
fn timer_menu(
    ui: &mut egui::Ui,
    room: f32,
    link: &mut Option<sp_model::TextLink>,
    timers: &[(sp_model::Uuid, String)],
) {
    let shown = link.map_or_else(String::new, |linked| link_words(ui, linked, timers, room));
    let height = menu_height(ui, 1 + timers.len());
    let taller = crate::home::settings::keys_card::TallerLists::raise(ui.ctx(), height + 60.0);
    dropdown(ui, room, egui::ComboBox::from_id_salt("linked timer").selected_text(shown).height(height), |ui| {
        let choices =
            link_choices(timers).into_iter().filter(|(option, _)| matches!(option, sp_model::TextLink::Timer { .. }));
        for (option, words) in choices {
            if ui.add(egui::Button::selectable(link_chosen(*link, option), words)).clicked() {
                *link = Some(link_taken(*link, option));
            }
        }
    })
    .hint(t("quickhelp.stage.timer", "Which timer this box shows."));
    drop(taller);
}

/// The captions of the rows a link has under Shows, and the stage's words now (which choose
/// their words as a box showing the next slide does), for the caption column.
fn link_captions(link: Option<sp_model::TextLink>, item: Option<&str>) -> Vec<&'static str> {
    use sp_model::TextLink;
    let mut captions = match link {
        Some(TextLink::Timer { .. }) => vec![t("inspector.row.timer_format", "Format")],
        Some(TextLink::Clock { .. }) => clock_captions().to_vec(),
        Some(TextLink::Notes { .. }) => vec![lines_caption()],
        Some(TextLink::NextSlide { .. }) => words_captions().to_vec(),
        _ => Vec::new(),
    };
    if item == Some(crate::stage::NOW) {
        captions.extend(words_captions());
    }
    captions
}

fn lines_caption() -> &'static str {
    t("editor.item.notes.lines", "Lines")
}

/// The Lines row of a box showing the slide's notes: how many lines show, from the top (0 for
/// all of them), and a few words saying which.
fn lines_row(ui: &mut egui::Ui, column: f32, lines: &mut u8) {
    row(ui, column, lines_caption(), |ui| {
        let most = sp_model::TextLink::MOST_LINES;
        drag_field(ui, NUMBER, egui::DragValue::new(lines).range(0..=most))
            .hint(t("quickhelp.stage.lines", "How many lines of the notes show; 0 shows them all."));
        let said = if *lines == 0 {
            t("editor.item.notes.all", "all of them")
        } else {
            t("editor.item.notes.top", "from the top")
        };
        ui.label(egui::RichText::new(said).size(11.5).color(crate::studio::TEXT_FAINT));
    });
}

/// What a box showing a slide's words can show of a song's slide, in the menu's order.
const SONG_WORDS: [StageWords; 3] = [StageWords::All, StageWords::Main, StageWords::Translation];

/// And of a Bible passage's.
const BIBLE_WORDS: [StageWords; 2] = [StageWords::All, StageWords::Main];

/// What a choice of words is called, for a song's slide or a Bible passage's.
fn words_name(bible: bool, words: StageWords) -> &'static str {
    match (bible, words) {
        (false, StageWords::All) => t("editor.item.words.both", "Both languages"),
        (true, StageWords::All) => t("editor.item.words.every", "Every translation"),
        (false, StageWords::Main) => t("editor.item.words.main", "Main language only"),
        (true, StageWords::Main) => t("editor.item.words.main_translation", "Main translation only"),
        (_, StageWords::Translation) => t("editor.item.words.translation", "Translation only"),
    }
}

fn words_captions() -> [&'static str; 2] {
    [t("editor.item.songs", "Songs"), t("editor.item.bible", "Bible")]
}

/// The Songs and Bible rows of a box showing a slide's words (the next slide, the stage's words
/// now): which of a song's languages it shows, and which of a passage's translations. True when
/// one was changed.
fn words_rows(ui: &mut egui::Ui, column: f32, songs: &mut StageWords, bible: &mut StageWords) -> bool {
    let before = (*songs, *bible);
    let room = control_room(column);
    let [songs_caption, bible_caption] = words_captions();
    let rows = [
        (
            songs_caption,
            false,
            &mut *songs,
            &SONG_WORDS[..],
            t("quickhelp.stage.songs", "Which of a song's languages this box shows."),
        ),
        (
            bible_caption,
            true,
            &mut *bible,
            &BIBLE_WORDS[..],
            t("quickhelp.stage.bible", "Which of a Bible passage's translations this box shows."),
        ),
    ];
    for (caption, is_bible, value, options, hint) in rows {
        row(ui, column, caption, |ui| {
            let combo =
                egui::ComboBox::from_id_salt(("words shown", is_bible)).selected_text(words_name(is_bible, *value));
            dropdown(ui, room, combo, |ui| {
                for option in options {
                    ui.selectable_value(&mut *value, *option, words_name(is_bible, *option));
                }
            })
            .hint(hint);
        });
    }
    (*songs, *bible) != before
}

fn clock_captions() -> [&'static str; 2] {
    [t("inspector.clock.hours", "Hours"), t("editor.item.clock.seconds", "Seconds")]
}

fn clock_rows(ui: &mut egui::Ui, column: f32, saved: &mut Option<ClockFormat>) -> bool {
    let [hours, seconds] = clock_captions();
    let before = *saved;
    let format = saved.unwrap_or(ClockFormat::LEGACY);
    let room = control_room(column);
    let choices = [
        (ClockHours::Automatic, t("inspector.timer_format.automatic", "Automatic")),
        (ClockHours::TwelveHour, t("editor.item.clock.12", "12-hour")),
        (ClockHours::TwentyFourHour, t("editor.item.clock.24", "24-hour")),
    ];
    row(ui, column, hours, |ui| {
        let shown = choices.iter().find(|(have, _)| *have == format.hours).map_or("", |(_, name)| name);
        dropdown(ui, room, egui::ComboBox::from_id_salt("clock hours").selected_text(shown), |ui| {
            for (hours, name) in choices {
                if ui.selectable_label(format.hours == hours, name).clicked() {
                    *saved = Some(ClockFormat { hours, ..format });
                }
            }
        })
        .hint(t("inspector.clock.hours.hint", "Choose 12-hour or 24-hour time, or follow this computer’s setting."));
    });
    row(ui, column, seconds, |ui| {
        let shown = if format.seconds { t("settings.on", "On") } else { t("settings.off", "Off") };
        if switch_with_words(ui, room, (seconds, shown), format.seconds, false)
            .hint(t("quickhelp.stage.seconds", "Show the seconds too."))
            .clicked()
        {
            *saved = Some(ClockFormat { seconds: !format.seconds, ..format });
        }
    });
    *saved != before
}

/// Where the inspector's scrolling body keeps the top of its rows, each frame.
fn body_top_id() -> egui::Id {
    egui::Id::unique("inspector body top")
}

/// The room under the top of the Format row that Auto-start needs for a row of its own: the
/// Format row, its own, and the row of keys after them (Copy style, Paste style), each with the
/// room under it. In a window with less in sight there, it goes at the end of the Format row,
/// so those keys stay in sight without scrolling.
const AUTO_START_OWN_ROW: f32 = 3.0 * (KEY + TEXT_ROWS_APART) + BOTTOM;

fn timer_format_options() -> [(TimerFormat, &'static str); 5] {
    [
        (TimerFormat::Automatic, t("inspector.timer_format.automatic", "Automatic")),
        (
            TimerFormat::HoursMinutesSeconds,
            t("inspector.timer_format.hours_minutes_seconds", "Hours, minutes and seconds"),
        ),
        (TimerFormat::MinutesSeconds, t("inspector.timer_format.minutes_seconds", "Minutes and seconds")),
        (TimerFormat::MinutesOnly, t("inspector.timer_format.minutes_only", "Minutes only")),
        (TimerFormat::SecondsOnly, t("inspector.timer_format.seconds_only", "Seconds only")),
    ]
}

fn text_tab(ui: &mut egui::Ui, state: &mut HomeState, theme: &Theme) {
    let stage = state.editing.as_ref().is_some_and(crate::stage_editor::is_stage) && state.theme_edit.is_none();
    let for_theme = state.theme_edit.is_some();
    let fonts = state.fonts.clone();
    let recent = &mut state.recent_fonts;
    let timers: Vec<(sp_model::Uuid, String)> =
        state.timers.iter().map(|timer| (timer.id, timer.name.clone())).collect();
    let inspector = &mut state.inspector;
    let Some(draft) = state.editing.as_mut() else { return };
    ui.spacing_mut().item_spacing.y = TEXT_ROWS_APART;
    let words_selected = draft.selected_words();
    let boxes = draft.selection().len();
    let taken_roles: Vec<sp_model::Role> =
        draft.slide.objects.iter().filter_map(|object| object.role.clone()).collect();
    let template = theme.template_for(&draft.slide);
    // Start when the slide is shown: for a box of a song's slide that shows a timer. It is the
    // slide's own Start action for that timer, seen from the box: nothing more is kept.
    let on_song_slide =
        !for_theme && !crate::stage_editor::is_stage(draft) && draft.at.presentation != crate::props::PROP_SLOT;
    let started: Vec<sp_model::Uuid> =
        timers.iter().map(|(id, _)| *id).filter(|id| draft.slide.starts_timer(*id)).collect();
    let mut start_asked: Option<(sp_model::Uuid, bool)> = None;
    let Some(object) = draft.selected_object_mut() else {
        return nothing_selected(ui);
    };
    // A stage item (the clock, a timer, the words now…) shows what it is made for: its Shows row
    // says what, and for a timer offers the timers.
    let item = if stage { crate::stage::item_of(object) } else { None };
    let object_id = object.id;
    let linked = object.link.is_some();
    let base = template.and_then(|template| template.object_text_base(object));
    let auto_start = on_song_slide && matches!(object.link, Some(sp_model::TextLink::Timer { id: Some(_), .. }));
    let Some(base) = base else { return };
    // Shows, and the link's own rows: on every text box but a theme's boxes for a slide's words,
    // which hold those words (Holds), in every editor alike.
    let shows = !for_theme || linked || object.role.is_none();
    let mut captions = vec![
        t("inspector.row.font", "Font"),
        t("inspector.row.size", "Size"),
        t("inspector.row.style", "Style"),
        t("inspector.row.colour", "Colour"),
        t("inspector.row.align", "Align"),
        t("inspector.row.effects", "Effects"),
        t("inspector.row.spacing", "Spacing"),
        t("inspector.row.fitting", "Fitting"),
        t("inspector.row.words", "Words"),
        t("inspector.row.behind", "Behind"),
    ];
    if shows {
        captions.push(t("inspector.row.shows", "Shows"));
        captions.extend(link_captions(object.link, item));
    }
    if for_theme && boxes == 1 && !linked {
        captions.push(t("inspector.row.holds", "Holds"));
    }
    // Auto-start's caption counts only while it has its row (decided where the Format row is
    // drawn, so known from the frame before): in the Format row it has no caption to make room for.
    let auto_start_row = egui::Id::unique("auto-start in the format row");
    let had_own_row = !ui.data(|data| data.get_temp::<bool>(auto_start_row)).unwrap_or(false);
    if auto_start && had_own_row {
        captions.push(t("inspector.timer_start", "Auto-start"));
    }
    let column = caption_column(ui, &captions);

    let ObjectKind::Text { text, style, spans, paragraphs } = &mut object.kind else { return };
    let picked = words_selected.filter(|(id, ..)| *id == object_id);
    // What the rows below change: the words picked, or the whole box.
    match picked {
        Some((_, from, to)) => {
            let words: String = text.chars().skip(from).take(to - from).collect::<String>().replace('\n', " ");
            let words = if words.chars().count() > 26 {
                crate::i18n::quoted(&format!("{}\u{2026}", words.chars().take(25).collect::<String>().trim_end()))
            } else {
                crate::i18n::quoted(&words)
            };
            scope_line(ui, true, t("inspector.text.selected", "SELECTED WORDS"), &words);
        }
        None if boxes > 1 => {
            let count = crate::i18n::tn("inspector.text.boxes", boxes as u64, "{n} box", "{n} boxes", &[]);
            scope_line(ui, true, &count, "");
        }
        None => {
            let note =
                if linked { "" } else { t("inspector.text.whole_box.note", "Select words in it to change only them") };
            scope_line(ui, true, t("inspector.text.whole_box", "THE WHOLE BOX"), note);
        }
    }
    // The words are typed on the slide itself (double-click the box), not here.

    // With words selected on the slide the controls show, and change, those words; with none,
    // the whole box.
    let box_look = style.over(&base);
    let (shown, mix) = match picked {
        Some((_, from, to)) => sp_model::look_of_range(spans, from, to, &box_look),
        None => sp_model::look_of_range(spans, 0, text.chars().count(), &box_look),
    };
    let mut wanted = shown.clone();
    let lists = FontLists { installed: &fonts, recent };
    let recoloured = text_look(ui, column, &mut wanted, &base, lists, inspector, (mix, picked.is_some()));
    // (What is chosen for a few words is theirs, and goes to no other box.)
    if picked.is_none() {
        let used = ui.data(|data| data.get_temp::<Vec<String>>(controls_used_id())).is_some();
        inspector.chosen_look = used.then(|| wanted.clone());
    }
    if wanted != shown || recoloured {
        let length = text.chars().count();
        match picked {
            Some((_, from, to)) => {
                sp_model::restyle_range(spans, from, to, length, &box_look, |look| {
                    look.follow_change(&shown, &wanted);
                    if recoloured {
                        look.fill = wanted.fill;
                    }
                });
                // What a word cannot have (alignment, shadow) goes to the box.
                let mut whole = wanted.clone();
                for_each_span_setting(&mut whole, &box_look);
                *style = TextStyle::between(&base, &whole);
                // The words stay selected: the field takes the keyboard back.
                inspector.refocus_typing = true;
            }
            None => {
                // Every word takes what was set for the box; what the controls did not change
                // stays as it was.
                let mut whole = wanted.clone();
                for_each_span_setting(&mut whole, &box_look);
                crate::editor::apply_to_whole_box(spans, length, &shown, &wanted, &mut whole);
                if recoloured {
                    whole.fill = wanted.fill;
                    sp_model::clear_in_spans(spans, length, |span| span.fill = None);
                }
                *style = TextStyle::between(&base, &whole);
            }
        }
        // A switch or a choice is a step of its own; dragging a size or a colour is one run.
        inspector.new_step = wanted.weight != shown.weight
            || wanted.italic != shown.italic
            || wanted.underline != shown.underline
            || wanted.strike != shown.strike
            || wanted.font_family != shown.font_family;
    }

    // What was chosen for the box is so for each of its lines, also where the box had it already.
    let used = ui.data(|data| data.get_temp::<Vec<String>>(controls_used_id())).unwrap_or_default();
    let used = |control: &str| used.iter().any(|name| name == control);
    let chosen = WholeBox {
        align: used("align"),
        list: used("list"),
        line_height: used("line height"),
        spacing: used("paragraph spacing"),
        color: picked.is_none() && (recoloured || used("text colour")),
    };
    let now = style.over(&base);
    sp_model::paragraphs::follow_box(paragraphs, WholeBox::changed(&box_look, &now).or(chosen), now.list);

    // A− and A+: every size moves by the same step, so the differences stay. With words
    // picked only those words move; with none the box's size and every word's together.
    let step = std::mem::take(&mut inspector.size_step);
    if step != 0.0 {
        let length = text.chars().count();
        let box_look = style.over(&base);
        let stepped = |size: f32| (size + step).clamp(8.0, 600.0);
        match picked {
            Some((_, from, to)) => {
                sp_model::restyle_range(spans, from, to, length, &box_look, |look| look.size = stepped(look.size));
                inspector.refocus_typing = true;
            }
            None => {
                let mut whole = box_look.clone();
                whole.size = stepped(box_look.size);
                *style = TextStyle::between(&base, &whole);
                for span in spans.iter_mut() {
                    if let Some(size) = span.style.size {
                        span.style.size = Some(stepped(size));
                    }
                }
            }
        }
        inspector.new_step = true;
    }

    // Behind: the colour of the box itself, behind its words.
    let clear_hint = if !for_theme && base.background.is_some() {
        t("quickhelp.inspector.behind_theme", "Use the template’s box background.")
    } else {
        t("inspector.swatch.none", "None")
    };
    behind_row(ui, column, &mut inspector.panel, &mut object.fill, &mut object.gradient, clear_hint);

    // Shows: the box's own words, or something that changes, such as the time, in their place;
    // then what the link has to set: a timer's format, a clock's form, the notes' lines, which
    // words of the next slide. The same rows in every editor.
    if shows {
        let room = control_room(column);
        let mut link = object.link;
        row(ui, column, t("inspector.row.shows", "Shows"), |ui| match item {
            Some(crate::stage::TIMER) => timer_menu(ui, room, &mut link, &timers),
            Some(item) => {
                ui.label(
                    egui::RichText::new(crate::stage::item_name(&sp_model::Role(item.to_owned())))
                        .size(13.0)
                        .color(INK),
                );
            }
            None => shows_menu(ui, room, &mut link, &timers),
        });
        if link != object.link {
            relink(text, spans, paragraphs, &mut object.link, link, item.is_some());
            // A new link is an undo step of its own, as a new look is.
            inspector.new_step = true;
        }
        // What a stage item shows, in a line under its Shows row.
        if let Some(about) = item.and_then(|item| crate::stage::item_about(item, object.link)) {
            ui.label(egui::RichText::new(about).size(11.5).color(crate::studio::TEXT_FAINT));
        }
        match &mut object.link {
            Some(sp_model::TextLink::Timer { id, format }) => {
                let before = *format;
                // Auto-start, on a song's slide, for a timer by name: a switch, green while the
                // slide starts this box's timer. It has a row of its own under Format, with a few
                // words saying when, where the window has room for the row and the keys after
                // it; in a window too short for that (the smallest), it is at the end of the
                // Format row instead, named, and the format's list names a format too long for
                // the room left by its pattern (the list itself has the words).
                let name = t("inspector.timer_start", "Auto-start");
                let hint = t(
                    "inspector.timer_start.hint",
                    "Start this timer when this slide goes on screen, so nobody has to press Start: it is the slide's own Start Timer action for this box's timer. A timer counting is left alone and a stopped one goes on from where it stopped; one that has finished starts again from the top, unless the slide went on by itself. A slide on the Announcements layer starts nothing.",
                );
                let on = id.is_some_and(|id| started.contains(&id));
                // By the room the column has, not by how far it is scrolled: how far down the rows
                // the Format row is, against how high the part of the column in sight is.
                let body_top = ui.data(|data| data.get_temp::<f32>(body_top_id())).unwrap_or(ui.cursor().min.y);
                let room_under = ui.clip_rect().height() - (ui.cursor().min.y - body_top);
                let in_format_row = auto_start && room_under < AUTO_START_OWN_ROW;
                ui.data_mut(|data| data.insert_temp(auto_start_row, in_format_row));
                row(ui, column, t("inspector.row.timer_format", "Format"), |ui| {
                    let beside = if in_format_row { switch_with_words_width(ui, name) + BETWEEN } else { 0.0 };
                    timer_format_menu(ui, room - beside, format, "linked timer format");
                    if in_format_row
                        && let Some(id) = *id
                        && switch_with_words(ui, f32::INFINITY, (name, name), on, true).hint(hint).clicked()
                    {
                        start_asked = Some((id, !on));
                    }
                });
                if auto_start
                    && !in_format_row
                    && let Some(id) = *id
                {
                    row(ui, column, name, |ui| {
                        let when = t("inspector.timer_start.when", "When the slide is shown");
                        if switch_with_words(ui, room, (name, when), on, false).hint(hint).clicked() {
                            start_asked = Some((id, !on));
                        }
                    });
                }
                inspector.new_step |= *format != before;
            }
            Some(sp_model::TextLink::Clock { format }) => inspector.new_step |= clock_rows(ui, column, format),
            Some(sp_model::TextLink::Notes { lines }) => lines_row(ui, column, lines),
            Some(sp_model::TextLink::NextSlide { songs, bible }) => {
                inspector.new_step |= words_rows(ui, column, songs, bible);
            }
            _ => {}
        }
        // The stage's words now, which no link shows, choose their words the same way.
        if item == Some(crate::stage::NOW) {
            inspector.new_step |= words_rows(ui, column, &mut object.shows.songs, &mut object.shows.bible);
        }
    }

    // In a template: which of a slide's words the box holds, or that it holds none (fixed
    // text: its own words, the same on every slide). No two boxes hold the same words. A kind
    // of the template's own is made here, on purpose and by name, and nowhere else.
    if for_theme && boxes == 1 && !linked {
        let mut holds = object.role.clone();
        let mut new_kind = None;
        row(ui, column, t("inspector.row.holds", "Holds"), |ui| {
            let shown =
                holds.as_ref().map_or_else(|| crate::editor::fixed_text_label().to_owned(), crate::editor::role_label);
            let combo = egui::ComboBox::from_id_salt("holds")
                .selected_text(shown)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            dropdown(ui, control_room(column), combo, |ui| {
                for role in crate::editor::word_roles() {
                    let on = holds.as_ref() == Some(&role);
                    let taken = !on && taken_roles.contains(&role);
                    let key = ui.add_enabled(!taken, egui::Button::selectable(on, crate::editor::role_label(&role)));
                    let why = t("editor.add.box.taken", "This template has one already");
                    if key.reason(why).clicked() {
                        holds = Some(role);
                        ui.close();
                    }
                }
                // A kind of the template's own, when the box holds one.
                if let Some(own) = holds.clone().filter(|role| !crate::editor::word_roles().contains(role)) {
                    ui.add(egui::Button::selectable(true, crate::editor::role_label(&own))).hint(t(
                        "inspector.holds.own.hint",
                        "A kind of words of this template\u{2019}s own. The Bible page can put a translation in it.",
                    ));
                }
                ui.separator();
                let fixed = egui::Button::selectable(holds.is_none(), crate::editor::fixed_text_label());
                let hint = t(
                    "inspector.holds.fixed.hint",
                    "Words typed into the template itself, the same on every slide. Double-click the box to type them.",
                );
                if ui.add(fixed).hint(hint).clicked() {
                    holds = None;
                    ui.close();
                }
                ui.separator();
                ui.label(
                    egui::RichText::new(t("inspector.holds.new_kind", "New kind of words\u{2026}")).size(12.0).color(DIM),
                )
                .no_hint();
                ui.horizontal(|ui| {
                    let field = egui::TextEdit::singleline(&mut inspector.new_kind)
                        .hint_text(t("inspector.holds.new_kind.name", "Name"))
                        .desired_width(120.0);
                    let typed = ui.add(field).hint(t(
                        "inspector.holds.new_kind.hint",
                        "A kind of words of this template\u{2019}s own, such as a third Bible\u{2019}s verse. The Bible page can put a translation in it.",
                    ));
                    let entered = typed.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let named = !inspector.new_kind.trim().is_empty();
                    let add = ui
                        .add_enabled(named, egui::Button::new(t("inspector.holds.new_kind.add", "Add")))
                        .hint_or_greyed(
                            t("inspector.holds.new_kind.add.hint", "Make this box hold a new kind of words with that name"),
                            (!named).then(|| t("inspector.holds.new_kind.add.why", "Type a name for the kind first")),
                        );
                    if named && (entered || add.clicked()) {
                        new_kind = Some(std::mem::take(&mut inspector.new_kind).trim().to_owned());
                        ui.close();
                    }
                });
            })
            .hint(t(
                "quickhelp.inspector.holds",
                "Which of a slide\u{2019}s words this box of the template holds, or fixed text of its own.",
            ));
        });
        // A new kind: a role no box of the template has, made from the name typed, which the
        // box is then called.
        if let (Some(name), Some(template)) = (new_kind, template) {
            let others: Vec<sp_model::Role> =
                taken_roles.iter().filter(|role| Some(*role) != object.role.as_ref()).cloned().collect();
            holds = Some(template.unused_role(&name, &others));
            object.name = name;
        }
        if holds != object.role {
            // A box still named after what it held is named after what it holds now.
            let named_for_role = object.role.as_ref().is_some_and(|role| object.name == role.label());
            if let (true, Some(role)) = (named_for_role, holds.as_ref()) {
                object.name = role.label();
            }
            object.role = holds;
            inspector.new_step = true;
        }
    }

    // The keys at the foot, as wide as their words: the look as a whole.
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(FOOT_APART, FOOT_APART);
        if word_key(ui, t("inspector.text.copy_style", "Copy style"), false, true)
            .hint(t("inspector.text.copy_style.hint", "Remember how this text looks"))
            .clicked()
        {
            inspector.copied_style = Some(style.clone());
        }
        let can_paste = inspector.copied_style.is_some();
        let hint = t("inspector.text.paste_style.hint", "Give this text the look that was copied");
        if word_key(ui, t("inspector.text.paste_style", "Paste style"), false, can_paste)
            .hint_or_greyed(hint, (!can_paste).then(crate::home::copy_a_style))
            .clicked()
            && let Some(copied) = &inspector.copied_style
        {
            sp_model::paragraphs::follow_box(paragraphs, WholeBox::ALL, copied.over(&base).list);
            *style = copied.clone();
        }
        // More: let the theme decide the look again (on a slide), or give a stage layout's box
        // the look its kind starts with again, and give every word the box's look again. Each
        // is greyed where it has nothing to do.
        let hint = if stage {
            t("inspector.text.more.stage", "More: back to the stage look, clear word styles")
        } else {
            t("inspector.text.more", "More: back to the theme, clear word styles")
        };
        let more = square_key(ui, KEY, (false, false), hint, |painter, cell, ink| {
            let c = cell.center();
            for step in [-5.0, 0.0, 5.0] {
                painter.circle_filled(pos2(c.x + step, c.y), 1.5, ink);
            }
        });
        more.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
        egui::Popup::menu(&more).show(|ui| {
            if !for_theme {
                // On a stage, the look a new box of its kind has: an item's own, or the plain
                // stage look (`stage::starting_look`).
                let stage_look = stage.then(|| crate::stage::starting_look(item, linked));
                let plain = has_plain_look(stage_look.as_ref(), style, &base);
                let (words, hint) = match (stage, plain) {
                    (false, true) => (
                        t("inspector.text.reset", "Back to theme"),
                        t("inspector.text.plain", "Looks as the theme has it"),
                    ),
                    (false, false) => (
                        t("inspector.text.reset", "Back to theme"),
                        t(
                            "inspector.text.reset.hint",
                            "Give this text the theme's look again; words you styled one by one keep theirs",
                        ),
                    ),
                    (true, true) => (
                        t("inspector.text.reset.stage", "Back to stage look"),
                        t("inspector.text.plain.stage", "Has the stage look"),
                    ),
                    (true, false) => (
                        t("inspector.text.reset.stage", "Back to stage look"),
                        t(
                            "inspector.text.reset.stage.hint",
                            "Give this text the stage look again; words you styled one by one keep theirs",
                        ),
                    ),
                };
                let back = ui.add_enabled(!plain, egui::Button::new(words)).hint(hint).reason(hint);
                if back.clicked() {
                    *style = stage_look.unwrap_or_default();
                    sp_model::paragraphs::follow_box(paragraphs, WholeBox::ALL, style.over(&base).list);
                    inspector.new_step = true;
                    ui.close();
                }
            }
            let clear = egui::Button::new(t("inspector.text.clear_words", "Clear word styles"));
            let hint = t("inspector.text.clear_words.hint", "Every word takes the box's look again");
            if ui.add_enabled(!spans.is_empty(), clear).hint(hint).clicked() {
                spans.clear();
                inspector.new_step = true;
                ui.close();
            }
        });
    });
    // Start when the slide is shown, switched: the slide gets, or loses, exactly that action.
    if let Some((timer, on)) = start_asked
        && draft.slide.set_starts_timer(timer, on)
    {
        inspector.new_step = true;
    }
}

/// Whether a text box already looks as Back to theme (on a slide) or Back to stage look (on a
/// stage layout, whose box of that kind starts with `stage_look`) would make it. A slide's box
/// keeps only what it changed from its theme's box, `base`. A stage layout's keeps its whole
/// look (a box just added may keep only what it sets), so the two are compared as drawn over
/// the box the stage editor starts from.
fn has_plain_look(stage_look: Option<&TextStyle>, style: &TextStyle, base: &BoxStyle) -> bool {
    match stage_look {
        Some(look) => style.over(base) == look.over(base),
        None => style.is_default(),
    }
}

/// Puts the box's own value back in each setting a word can have.
fn for_each_span_setting(look: &mut BoxStyle, box_look: &BoxStyle) {
    look.font_family.clone_from(&box_look.font_family);
    (look.size, look.weight, look.italic) = (box_look.size, box_look.weight, box_look.italic);
    (look.underline, look.strike, look.fill) = (box_look.underline, box_look.strike, box_look.fill);
}

/// How wide the Weight menu beside the Font menu is.
const WEIGHT: f32 = 96.0;

/// The room between one row of the Text tab and the next: closer than the other tabs' rows
/// ([`ROWS_APART`]), so the whole tab fits a window of 1100 by 700 with words selected.
const TEXT_ROWS_APART: f32 = 8.0;

/// The Font menu, the one every editor's Text tab has (a song's slides, a theme, a stage
/// layout). Its list is every font installed on this computer (`installed`), narrowed by the
/// field above it, with `family` marked as the one set (or Mixed). With nothing typed in the
/// field, the fonts chosen last (`recent`, as `recent_fonts::installed_now` finds them) come
/// first, above a line; with anything typed they are left out, and the list is as it was. Return
/// takes the first font left. Returns the menu's key, and the font chosen, if one was, for the
/// caller to put at the top of the fonts chosen last.
fn font_menu(
    ui: &mut egui::Ui,
    (family, mixed): (&str, bool),
    width: f32,
    installed: &[String],
    recent: &[String],
    search: &mut String,
) -> (egui::Response, Option<String>) {
    let shown = if mixed {
        egui::RichText::new(t("inspector.font.mixed", "Mixed")).italics().color(DIM)
    } else {
        egui::RichText::new(family)
    };
    let mut picked = None;
    let menu =
        dropdown(ui, width, egui::ComboBox::from_id_salt("font family").selected_text(shown).height(360.0), |ui| {
            // Type to narrow the list: the field has the keyboard as soon as the menu opens,
            // and Return takes the first font left.
            let field = ui.add(
                egui::TextEdit::singleline(search)
                    .hint_text(t("inspector.font.search", "Search fonts"))
                    .desired_width(f32::INFINITY),
            );
            field.request_focus();
            let typed = search.trim().to_lowercase();
            // Fonts that start with what was typed come before those that only contain it.
            let mut found: Vec<&String> =
                installed.iter().filter(|name| name.to_lowercase().starts_with(&typed)).collect();
            found.extend(installed.iter().filter(|name| {
                let name = name.to_lowercase();
                !name.starts_with(&typed) && name.contains(&typed)
            }));
            let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
            if enter
                && !typed.is_empty()
                && let Some(first) = found.first()
            {
                picked = Some((*first).clone());
                search.clear();
                ui.close();
            }
            ui.separator();
            // With nothing typed, the fonts chosen last come first, above a line of their own.
            if typed.is_empty() {
                let chosen_last = recent_fonts::installed_now(recent, installed);
                for name in &chosen_last {
                    if ui.selectable_label(family == name.as_str(), name.as_str()).clicked() {
                        picked = Some((*name).clone());
                        search.clear();
                        ui.close();
                    }
                }
                if !chosen_last.is_empty() {
                    ui.separator();
                }
            }
            if found.is_empty() {
                ui.label(egui::RichText::new(t("inspector.font.none", "No font has that in its name.")).color(DIM));
            }
            for name in found {
                if ui.selectable_label(family == name.as_str(), name.as_str()).clicked() {
                    picked = Some(name.clone());
                    search.clear();
                    ui.close();
                }
            }
        });
    (menu, picked)
}

/// The Text tab's rows for one look, their captions in a column `column` wide: Font with its
/// Weight, Size, Style, Colour, Align, Effects, Spacing, Fitting and Words. What is set once
/// opens from a key on its row as a panel over the rows ([`Panel`]), so the tab fits one screen
/// and no row moves. `wanted` starts as the look the text has now. With `words_picked`, a
/// second line over Align says the rows from there on are the whole box's.
fn text_look(
    ui: &mut egui::Ui,
    column: f32,
    wanted: &mut BoxStyle,
    base: &BoxStyle,
    fonts: FontLists<'_>,
    inspector: &mut InspectorState,
    (mix, words_picked): (sp_model::SpanMix, bool),
) -> bool {
    let room = control_room(column);
    let FontLists { installed, recent } = fonts;
    row(ui, column, t("inspector.row.font", "Font"), |ui| {
        let (font_menu, picked) = font_menu(
            ui,
            (wanted.font_family.as_str(), mix.font_family),
            room - WEIGHT - BETWEEN,
            installed,
            recent,
            &mut inspector.font_search,
        );
        // A font chosen goes to the top of the fonts chosen last.
        if let Some(font) = picked {
            recent_fonts::chosen(recent, &font);
            wanted.font_family = font;
            note_chosen(ui, "font family");
        }
        let key = font_menu.id;
        font_menu.hint(t("quickhelp.inspector.font", "Choose the font. Type in its list to find one."));
        // Testing aid: SOFTPRESENTER_CAPTURE_FONT_MENU=1 opens the font list once, for a capture.
        static MENU_OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if crate::testing_aids::capture_set("SOFTPRESENTER_CAPTURE_FONT_MENU")
            && !MENU_OPENED.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            egui::Popup::open_id(ui.ctx(), key.with("popup"));
        }
        // Weight, beside the font it belongs to.
        dropdown(
            ui,
            WEIGHT,
            egui::ComboBox::from_id_salt("font weight").selected_text(weight_name(wanted.weight)),
            |ui| {
                for (weight, (key, english)) in WEIGHTS {
                    if ui.selectable_value(&mut wanted.weight, weight, t(key, english)).clicked() {
                        note_chosen(ui, "font weight");
                    }
                }
            },
        )
        .hint(t("inspector.row.weight", "Weight"));
    });
    row(ui, column, t("inspector.row.size", "Size"), |ui| {
        // Room for "Mixed" whatever the sizes are, so the field keeps one width.
        number(ui, &mut wanted.size, (NUMBER + 14.0, ""), |d| {
            d.range(8.0..=600.0).custom_formatter(move |value, _| {
                if mix.size { t("inspector.size.mixed", "Mixed").to_owned() } else { format!("{value:.0}") }
            })
        })
        .hint(t("inspector.size.hint", "Size, in slide units"));
        for (label, by, hint) in [
            ("A\u{2212}", -SIZE_STEP, t("inspector.size.smaller", "Every size one step smaller")),
            ("A+", SIZE_STEP, t("inspector.size.bigger", "Every size one step bigger")),
        ] {
            if letter_key(ui, KEY_WIDE, (false, false), hint, label).clicked() {
                inspector.size_step = by;
            }
        }
    });
    row(ui, column, t("inspector.row.style", "Style"), |ui| {
        let bold = wanted.weight >= 600;
        let styles = [
            (bold, mix.weight, crate::keys::hint(t("inspector.style.bold", "Bold"), "B", false)),
            (wanted.italic, mix.italic, crate::keys::hint(t("inspector.style.italic", "Italic"), "I", false)),
            (
                wanted.underline,
                mix.underline,
                crate::keys::hint(t("inspector.style.underline", "Underlined"), "U", false),
            ),
            (wanted.strike, mix.strike, t("inspector.style.strike", "Struck through").to_owned()),
        ];
        for (which, (on, mixed, hint)) in styles.into_iter().enumerate() {
            let key = square_key(ui, KEY_WIDE, (on && !mixed, mixed), &hint, |p, cell, ink| {
                let c = cell.center();
                let font = if which == 0 { crate::studio::semibold(13.5) } else { FontId::proportional(13.5) };
                p.text(c, Align2::CENTER_CENTER, ["B", "I", "U", "S"][which], font, ink);
                match which {
                    2 => {
                        p.line_segment([pos2(c.x - 5.0, c.y + 8.0), pos2(c.x + 5.0, c.y + 8.0)], Stroke::new(1.0, ink));
                    }
                    3 => {
                        p.line_segment([pos2(c.x - 6.0, c.y), pos2(c.x + 6.0, c.y)], Stroke::new(1.0, ink));
                    }
                    _ => {}
                }
            });
            if key.clicked() {
                match which {
                    0 => wanted.weight = if bold && !mixed { 400 } else { 700 },
                    1 => wanted.italic = !wanted.italic,
                    2 => wanted.underline = !wanted.underline,
                    _ => wanted.strike = !wanted.strike,
                }
            }
        }
    });
    // Colour: the swatches, any colour, and last a ramp that opens the gradient's panel.
    let (swatch_room, side) = room_before_ramp(room, 9, SWATCH);
    let colours = Swatches {
        salt: "text colour",
        room: swatch_room,
        count: 8,
        clear_hint: None,
        mixed: mix.fill.then_some(mix.other_fill).flatten(),
    };
    let ends = wanted.gradient.on().then_some((wanted.fill, wanted.gradient.to));
    let mut recoloured = false;
    let colour = swatches_row(ui, column, t("inspector.row.colour", "Colour"), &colours, |ui, look| {
        // Picked while the words have several colours, a colour is the words' even when it is
        // the first one's: the controls show that one, so nothing else says it changed.
        recoloured = swatches_picked(ui, look, &mut wanted.fill) && mix.fill;
        ramp_swatch(ui, side, &mut inspector.panel, Panel::TextGradient, ends);
    });
    let title = t("inspector.row.gradient", "Gradient");
    panel_over(ui, &mut inspector.panel, (Panel::TextGradient, false), colour, title, |ui| {
        gradient_panel(ui, "text gradient", true, &mut wanted.gradient);
    });

    if words_picked {
        scope_line(ui, false, t("inspector.text.whole_box", "THE WHOLE BOX"), "");
    }
    row(ui, column, t("inspector.row.align", "Align"), |ui| {
        // Seven keys and the break between the two groups, in the room there is.
        let rule = BETWEEN + 1.0;
        let wide = key_width(room - rule, 7);
        let across = [
            (
                TextAlign::Left,
                t("inspector.align.left", "Left"),
                t("quickhelp.inspector.align_left", "Line the words up along the left of the box."),
            ),
            (
                TextAlign::Center,
                t("inspector.align.centre", "Centre"),
                t("quickhelp.inspector.align_centre", "Centre each line of the words across the box."),
            ),
            (
                TextAlign::Right,
                t("inspector.align.right", "Right"),
                t("quickhelp.inspector.align_right", "Line the words up along the right of the box."),
            ),
            (
                TextAlign::Justify,
                t("inspector.align.justify", "Both edges"),
                t(
                    "quickhelp.inspector.align_justify",
                    "Stretch each line of the words to reach both sides of the box.",
                ),
            ),
        ];
        for (which, (align, name, what)) in across.into_iter().enumerate() {
            let on = wanted.align == align;
            if picture_key(ui, wide, (on, false), (name, what), |p, cell, ink| text_lines(p, cell, which, ink))
                .clicked()
            {
                wanted.align = align;
                note_chosen(ui, "align");
            }
        }
        let (line, _) = ui.allocate_exact_size(vec2(1.0, 18.0), Sense::hover());
        ui.painter().rect_filled(line.translate(vec2(0.0, -6.0)), 0.0, crate::studio::LINE);
        let down = [
            (
                VAlign::Top,
                t("inspector.align.top", "Top"),
                t("quickhelp.inspector.align_top", "Put the words at the top of the box."),
            ),
            (
                VAlign::Middle,
                t("inspector.align.middle", "Middle"),
                t("quickhelp.inspector.align_middle", "Put the words halfway down the box."),
            ),
            (
                VAlign::Bottom,
                t("inspector.align.bottom", "Bottom"),
                t("quickhelp.inspector.align_bottom", "Put the words at the bottom of the box."),
            ),
        ];
        for (which, (align, name, what)) in down.into_iter().enumerate() {
            let on = wanted.valign == align;
            if picture_key(ui, wide, (on, false), (name, what), |p, cell, ink| vertical_mark(p, cell, which, ink))
                .clicked()
            {
                wanted.valign = align;
                note_chosen(ui, "align down");
            }
        }
    });
    // Effects: Outline and Shadow, each a switch with the key to its look beside it.
    let outlined = wanted.outline_width > 0.0;
    let effects = row(ui, column, t("inspector.row.effects", "Effects"), |ui| {
        let outline = (t("inspector.row.outline", "Outline"), outlined);
        let hint = t("inspector.outline.more", "Outline: width and colour");
        if switch_with_more(ui, &mut inspector.panel, Panel::TextOutline, outline, hint) {
            wanted.outline_width = if outlined { 0.0 } else { base.outline_width.max(1.0) };
        }
        let shadow = (t("inspector.shadow", "Shadow"), wanted.shadow);
        let hint = t("inspector.shadow.more", "Shadow: angle, offset, blur, opacity and colour");
        if switch_with_more(ui, &mut inspector.panel, Panel::TextShadow, shadow, hint) {
            wanted.shadow = !wanted.shadow;
        }
    });
    let outlined = wanted.outline_width > 0.0;
    let title = t("inspector.row.outline", "Outline");
    panel_over(ui, &mut inspector.panel, (Panel::TextOutline, false), effects, title, |ui| {
        let captions = [t("inspector.stroke.width", "Width"), t("inspector.row.colour", "Colour")];
        let column = caption_column(ui, &captions);
        let room = panel_room(column);
        row(ui, column, captions[0], |ui| {
            // Typing a width draws the outline: there is none at 0.
            let mut width = wanted.outline_width;
            number(
                ui,
                &mut width,
                (NUMBER, t("quickhelp.inspector.stroke_width", "The outline\u{2019}s width, in points.")),
                |d| d.speed(0.25).range(0.0..=60.0).max_decimals(1),
            );
            wanted.outline_width = width;
        });
        let colours = Swatches { salt: "text outline", room, count: 8, clear_hint: None, mixed: None };
        swatches_row(ui, column, captions[1], &colours, |ui, look| {
            swatches(ui, look, &mut wanted.outline_color);
        });
        if !outlined {
            panel_note(ui, t("inspector.outline.off", "Outline is off. Its colour is kept for when it is on."));
        }
    });
    let title = t("inspector.shadow", "Shadow");
    panel_over(ui, &mut inspector.panel, (Panel::TextShadow, false), effects, title, |ui| {
        shadow_panel(ui, "text shadow", true, &mut wanted.shadow_look);
        if !wanted.shadow {
            panel_note(ui, t("inspector.shadow.off", "Shadow is off. Its look is kept for when it is on."));
        }
    });

    // Spacing: between letters and between lines on the row; the margins and the rest behind
    // its key.
    let more_spacing = wanted.margins != [0.0; 4] || wanted.paragraph_spacing != 0.0 || wanted.baseline != 0.0;
    let spacing = row_tall(ui, column, t("inspector.row.spacing", "Spacing"), MINI, |ui| {
        let each = mini_width(room - KEY - BETWEEN, 2).min(76.0);
        mini(ui, (each, ""), tk("inspector.mini.letters", "Letters"), &mut wanted.letter_spacing, |d| {
            d.speed(0.2).range(-20.0..=100.0).max_decimals(1)
        })
        .hint(t("inspector.spacing.letters.hint", "Extra room between letters, in points at the box's font size"));
        let lines = mini(ui, (each, ""), tk("inspector.mini.lines", "Lines"), &mut wanted.line_height, |d| {
            d.speed(0.01).range(0.5..=3.0).fixed_decimals(2)
        });
        note_entered(ui, &lines, "line height");
        lines.hint(t(
            "inspector.spacing.line_height.hint",
            "The distance from one line to the next, as a multiple of the font size",
        ));
        ui.add_space(room - 2.0 * (each + BETWEEN) - KEY);
        let hint = t("inspector.spacing.more", "Margins and more spacing");
        more_key(ui, &mut inspector.panel, Panel::Spacing, hint, more_spacing);
    });
    let title = t("inspector.spacing.title", "Margins and spacing");
    panel_over(ui, &mut inspector.panel, (Panel::Spacing, true), spacing, title, |ui| {
        let captions = [t("inspector.row.margins", "Margins"), t("inspector.row.spacing", "Spacing")];
        let column = caption_column(ui, &captions);
        let room = panel_room(column);
        row_tall(ui, column, captions[0], MINI, |ui| {
            let each = mini_width(room, 4);
            let sides = [
                tk("inspector.margin.left", "Left"),
                tk("inspector.margin.top", "Top"),
                tk("inspector.margin.right", "Right"),
                tk("inspector.margin.bottom", "Bottom"),
            ];
            for (margin, name) in wanted.margins.iter_mut().zip(sides) {
                mini(
                    ui,
                    (
                        each,
                        t(
                            "quickhelp.inspector.margin",
                            "Room between the box\u{2019}s edge and its words, on this side.",
                        ),
                    ),
                    name,
                    margin,
                    |d| d.range(0.0..=400.0),
                );
            }
        });
        row_tall(ui, column, captions[1], MINI, |ui| {
            let each = mini_width(room, 2).min(96.0);
            let name = tk("inspector.mini.paragraph", "Paragraph");
            let paragraph =
                mini(ui, (each, ""), name, &mut wanted.paragraph_spacing, |d| d.speed(0.5).range(0.0..=400.0));
            note_entered(ui, &paragraph, "paragraph spacing");
            paragraph.hint(t(
                "inspector.spacing.paragraph.hint",
                "Extra room after each paragraph (each line break typed), in points",
            ));
            mini(ui, (each, ""), tk("inspector.mini.baseline", "Baseline"), &mut wanted.baseline, |d| {
                d.speed(0.5).range(-400.0..=400.0)
            })
            .hint(t("inspector.spacing.baseline.hint", "Raise the text by this many points (lower it with a minus)"));
        });
        // Spacing and margins as a new box has them.
        let changed = more_spacing || wanted.letter_spacing != 0.0 || wanted.line_height != sp_model::LINE_HEIGHT;
        ui.horizontal(|ui| {
            let reset = t("inspector.spacing.reset", "Reset spacing");
            let hint = t("inspector.spacing.reset.hint", "Spacing and margins as a new box has them");
            if word_key(ui, reset, false, changed).hint(hint).clicked() {
                wanted.letter_spacing = 0.0;
                wanted.line_height = sp_model::LINE_HEIGHT;
                wanted.paragraph_spacing = 0.0;
                wanted.baseline = 0.0;
                wanted.margins = [0.0; 4];
                note_used(ui, "line height");
                note_used(ui, "paragraph spacing");
            }
        });
    });

    row(ui, column, t("inspector.row.fitting", "Fitting"), |ui| {
        let options = [
            (Scaling::None, t("inspector.scaling.none", "None")),
            (Scaling::TextDown, t("inspector.scaling.down", "Text down")),
            (Scaling::TextUp, t("inspector.scaling.up", "Text up")),
            (Scaling::TextUpOrDown, t("inspector.scaling.up_or_down", "Text up or down")),
            (Scaling::ContainerUpOrDown, t("inspector.scaling.container", "Box up or down")),
        ];
        choice(
            ui,
            ("scaling", t("quickhelp.inspector.scaling", "Whether the words grow or shrink to fill the box.")),
            room,
            &mut wanted.scaling,
            &options,
        );
    });

    // Words: their capitals on the row; how the lines are broken, their bullets, scrolling and
    // the band behind them behind its key.
    let more_lines = wanted.line_transform != LineTransform::None
        || wanted.list != sp_model::ListStyle::None
        || wanted.scroll != sp_model::Scroll::None
        || wanted.line_fill.on;
    let words = row(ui, column, t("inspector.row.words", "Words"), |ui| {
        let options = [
            (Caps::None, t("inspector.caps.none", "As typed")),
            (Caps::AllCaps, t("inspector.caps.all", "ALL CAPITALS")),
            (Caps::Lowercase, t("inspector.caps.lower", "all small")),
            (Caps::StartCase, t("inspector.caps.start", "Each Word")),
            (Caps::TitleCase, t("inspector.caps.title", "Like a Title")),
        ];
        choice(
            ui,
            ("caps", t("quickhelp.inspector.caps", "Capital letters for the words, whatever was typed.")),
            room - KEY - BETWEEN,
            &mut wanted.caps,
            &options,
        );
        let hint = t("inspector.lines.more", "Lines: breaks, bullets, scrolling and the band behind the lines");
        more_key(ui, &mut inspector.panel, Panel::Lines, hint, more_lines);
    });
    let title = t("inspector.row.lines", "Lines");
    panel_over(ui, &mut inspector.panel, (Panel::Lines, true), words, title, |ui| {
        let captions = [
            t("inspector.row.breaks", "Breaks"),
            t("inspector.row.bullets", "Bullets"),
            t("inspector.row.scroll", "Scroll"),
            t("inspector.row.band", "Band"),
            t("inspector.row.covers", "Covers"),
        ];
        let column = caption_column(ui, &captions);
        let room = panel_room(column);
        row(ui, column, captions[0], |ui| {
            let options = [
                (LineTransform::None, t("inspector.lines.none", "As typed")),
                (LineTransform::RemoveLineReturns, t("inspector.lines.remove", "Run together")),
                (LineTransform::ReplaceLineReturns, t("inspector.lines.replace", "Run together, with / between lines")),
                (LineTransform::OneWordPerLine, t("inspector.lines.word", "A word on each line")),
                (LineTransform::OneCharacterPerLine, t("inspector.lines.character", "A letter on each line")),
            ];
            choice(
                ui,
                (
                    "line transform",
                    t("quickhelp.inspector.line_transform", "How the lines of the words are broken on the slide."),
                ),
                room,
                &mut wanted.line_transform,
                &options,
            );
        });
        // Bullets or numbers before each line.
        row(ui, column, captions[1], |ui| {
            let lists: Vec<(sp_model::ListStyle, &str)> =
                sp_model::ListStyle::ALL.iter().map(|list| (*list, list_name(*list))).collect();
            choice(
                ui,
                ("list", t("quickhelp.inspector.list", "Bullets or numbers before each line.")),
                room,
                &mut wanted.list,
                &lists,
            );
        });
        // Text that keeps moving through its box, as a ticker does.
        row(ui, column, captions[2], |ui| {
            let ways = [
                (sp_model::Scroll::None, t("inspector.scroll.none", "Still")),
                (sp_model::Scroll::Left, t("inspector.scroll.left", "Scrolls left")),
                (sp_model::Scroll::Right, t("inspector.scroll.right", "Scrolls right")),
                (sp_model::Scroll::Up, t("inspector.scroll.up", "Scrolls up")),
                (sp_model::Scroll::Down, t("inspector.scroll.down", "Scrolls down")),
            ];
            choice(
                ui,
                ("scroll", t("quickhelp.inspector.scroll_way", "The way the words scroll across the box.")),
                room,
                &mut wanted.scroll,
                &ways,
            );
        });
        // A band of colour behind each line: under its words, or across the box. (The colour of
        // the box itself is the tab's Behind row.)
        let band = Swatches {
            salt: "band",
            room,
            count: 8,
            clear_hint: Some(t("inspector.swatch.none", "None")),
            mixed: None,
        };
        swatches_row(ui, column, captions[3], &band, |ui, look| {
            let mut colour = wanted.line_fill.on.then_some(wanted.line_fill.color);
            let was_on = wanted.line_fill.on;
            if swatch_row(ui, look, &mut colour) {
                wanted.line_fill.on = colour.is_some();
                if let Some(colour) = colour {
                    // A colour chosen where there was none keeps how solid the last one was.
                    let solid = if was_on { colour.a } else { wanted.line_fill.color.a };
                    wanted.line_fill.color = Rgba { a: solid, ..colour };
                }
            }
        });
        row(ui, column, captions[4], |ui| {
            ui.add_enabled_ui(wanted.line_fill.on, |ui| {
                let options = [
                    (false, t("inspector.text.background.lines", "Lines Only")),
                    (true, t("inspector.text.background.full", "Full Width")),
                ];
                choice(
                    ui,
                    (
                        "line fill",
                        t(
                            "quickhelp.inspector.line_fill",
                            "The colour behind each line only, or across the whole box.",
                        ),
                    ),
                    room,
                    &mut wanted.line_fill.full_width,
                    &options,
                );
            });
        });
    });
    recoloured
}

/// The Text tab's Behind row: the colour the box is filled with behind its words, the one row
/// for a box's own colour ([`fill_row`]), with the ramp to its gradient. It sets the box's own
/// fill and gradient, the one colour a box has behind what it holds; the panel opens upward,
/// over the rows above it.
fn behind_row(
    ui: &mut egui::Ui,
    column: f32,
    panel: &mut Option<Panel>,
    fill: &mut Option<Rgba>,
    gradient: &mut Option<sp_model::Gradient>,
    clear_hint: &'static str,
) {
    let caption = t("inspector.row.behind", "Behind");
    fill_row(ui, column, (caption, clear_hint), panel, (fill, gradient), (true, true));
}

/// A number's unit, in faint words after its box and centred on it.
fn unit_beside(ui: &mut egui::Ui, unit: &str) {
    let font = FontId::proportional(12.0);
    let words = ui.painter().layout_no_wrap(unit.to_owned(), font, crate::studio::TEXT_FAINT);
    let (cell, _) = ui.allocate_exact_size(vec2(words.size().x, KEY), Sense::hover());
    let at = pos2(cell.min.x, cell.center().y - words.size().y / 2.0);
    ui.painter().galley(at, words, crate::studio::TEXT_FAINT);
}

/// How tall the line under a build's row is: room for two lines, whatever it says.
const SAYS_TALL: f32 = 32.0;

/// What a build does, in one sentence, for the line under its row. Without a build: that the
/// object shows with the slide (coming in), or stays until the slide changes (going off).
fn build_says(build: Option<sp_model::Build>, coming_in: bool) -> String {
    let Some(build) = build else {
        return if coming_in {
            t("inspector.build.says.none.in", "Shows with the slide, at once.").to_owned()
        } else {
            t("inspector.build.says.none.out", "Stays until the slide changes.").to_owned()
        };
    };
    let mut parts = vec![
        match (coming_in, build.on_click) {
            (true, true) => t("inspector.build.says.click", "On a click of Next"),
            (true, false) => t("inspector.build.says.slide", "With the slide"),
            (false, _) => t("inspector.build.says.out", "When Next is clicked"),
        }
        .to_owned(),
    ];
    if coming_in && build.by_paragraph {
        parts.push(t("inspector.build.says.paragraphs", "a paragraph at a time").to_owned());
    }
    let time = crate::i18n::seconds(f64::from(build.seconds));
    parts.push(tf("inspector.build.says.over", "over {time}", &[("time", &time)]));
    if build.delay > 0.0 {
        let time = crate::i18n::seconds(f64::from(build.delay));
        parts.push(tf("inspector.build.says.after", "after {time}", &[("time", &time)]));
    }
    format!("{}.", parts.join(", "))
}

/// Click numbers as they are read: "3", "1\u{2013}5", "1, 3, 5\u{2013}7".
fn click_numbers(clicks: &[u16]) -> String {
    let mut runs: Vec<(u16, u16)> = Vec::new();
    for click in clicks {
        match runs.last_mut() {
            Some((_, last)) if *click == *last => {}
            Some((_, last)) if *click == *last + 1 => *last = *click,
            _ => runs.push((*click, *click)),
        }
    }
    let said = |(first, last): &(u16, u16)| match last - first {
        0 => first.to_string(),
        1 => format!("{first}, {last}"),
        _ => format!("{first}\u{2013}{last}"),
    };
    runs.iter().map(said).collect::<Vec<_>>().join(", ")
}

/// When the file a slide came from has an object come, or leave (`moments`: that side of it, in
/// order).
fn file_says(moments: &[sp_model::Moment], coming_in: bool) -> String {
    let clicks: Vec<u16> = moments.iter().map(|moment| moment.click).filter(|click| *click > 0).collect();
    let n = click_numbers(&clicks);
    let by_paragraph = moments.iter().any(|moment| matches!(moment.part, sp_model::MomentPart::Paragraphs(..)));
    match (coming_in, clicks.len()) {
        (_, 0) => format!("{}.", t("inspector.build.says.slide", "With the slide")),
        (true, 1) => tf("inspector.build.file.comes", "Comes at click {n}.", &[("n", &n)]),
        (true, _) if by_paragraph => {
            tf("inspector.build.file.comes_text", "Comes at clicks {n}, a paragraph at a time.", &[("n", &n)])
        }
        (true, _) => tf("inspector.build.file.comes_more", "Comes at clicks {n}.", &[("n", &n)]),
        (false, 1) => tf("inspector.build.file.leaves", "Leaves at click {n}.", &[("n", &n)]),
        (false, _) => tf("inspector.build.file.leaves_more", "Leaves at clicks {n}.", &[("n", &n)]),
    }
}

/// How the file has an object come, or leave, as a build: `None` where its parts do it in different
/// ways, or at once.
fn build_in_file(object: &sp_model::Object, coming_in: bool) -> Option<sp_model::Build> {
    let mut all = object.moments.iter().filter(|moment| of_side(moment, coming_in));
    let first = all.next()?;
    let alike = first.seconds > 0.0 && all.all(|moment| moment.effect == first.effect && moment.seconds > 0.0);
    alike.then(|| sp_model::Build {
        on_click: first.click > 0,
        direction: first.direction,
        seconds: first.seconds,
        delay: first.after,
        ..sp_model::Build::of(first.effect)
    })
}

/// Whether a moment brings something of its object, or (`coming_in` false) takes it away.
fn of_side(moment: &sp_model::Moment, coming_in: bool) -> bool {
    moment.shows_or_hides() && moment.leaves != coming_in
}

/// Another effect for how an object with times from its file comes, or leaves: each part keeps its
/// click. One that didn't so far comes with the slide, or leaves at a click of its own, `last`. With no
/// effect it is there from the start, or stays.
fn choose_in_file(object: &mut sp_model::Object, coming_in: bool, effect: Option<sp_model::BuildEffect>, last: u16) {
    let Some(effect) = effect else { return object.moments.retain(|moment| !of_side(moment, coming_in)) };
    let usual = sp_model::Build::of(effect);
    let mut any = false;
    for moment in object.moments.iter_mut().filter(|moment| of_side(moment, coming_in)) {
        moment.effect = effect;
        if moment.seconds <= 0.0 {
            moment.seconds = usual.seconds;
        }
        any = true;
    }
    if !any {
        object.moments.push(sp_model::Moment {
            click: if coming_in { 0 } else { last },
            leaves: !coming_in,
            part: sp_model::MomentPart::Whole,
            effect,
            direction: usual.direction,
            seconds: usual.seconds,
            after: 0.0,
        });
    }
}

/// What a click does to an object, for the list of the clicks.
fn click_says(object: &sp_model::Object, moment: &sp_model::Moment) -> String {
    use sp_model::MomentPart;
    let name =
        object.as_text().map_or_else(|| object.name.clone(), |text| text.lines().next().unwrap_or("").to_owned());
    let what = match moment.part {
        MomentPart::Nothing => return t("inspector.build.step.nothing", "Nothing to show").to_owned(),
        MomentPart::Moves { .. } => return tf("inspector.build.step.moves", "{name} moves", &[("name", &name)]),
        MomentPart::Whole => name,
        MomentPart::Ground => tf("inspector.build.step.fill", "{name}, fill", &[("name", &name)]),
        MomentPart::Paragraphs(first, last) => {
            let n = click_numbers(&(first..=last).map(|at| at.saturating_add(1)).collect::<Vec<_>>());
            tf("inspector.build.step.paragraph", "{name}, paragraph {n}", &[("name", &name), ("n", &n)])
        }
    };
    let what =
        if moment.leaves { tf("inspector.build.step.leaves", "{name} leaves", &[("name", &what)]) } else { what };
    // (What is there, or gone, at once has no effect to name.)
    if moment.seconds <= 0.0 && object.goes_by_its_file() {
        return what;
    }
    let effect = effect_name(moment.effect, !moment.leaves);
    tf("inspector.build.step", "{name}: {effect}", &[("name", &what), ("effect", effect)])
}

/// The Animation tab: two rows that are always the same, Comes on and Goes off, each an effect
/// and the dots that open the rest of it in a panel over the rows ([`Panel`]), with a line
/// under it saying what will happen; then the order clicks set the slide's builds going in.
/// Nothing is greyed but the dots of a build that isn't there, and no row moves.
fn build_tab(ui: &mut egui::Ui, state: &mut HomeState) {
    use sp_model::{Build, BuildEffect, Direction};
    let panel = &mut state.inspector.panel;
    let Some(draft) = state.editing.as_mut() else { return };
    let selected = draft.selected;
    let clicks = draft.slide.clicks();
    let objects = &draft.slide.objects;
    let of_this = |at: &usize| objects.get(*at).is_some_and(|object| Some(object.id) == selected);
    // Each click's number, given once, with what it does and to what.
    let order: Vec<(Option<usize>, String, Color32)> = clicks
        .iter()
        .enumerate()
        .flat_map(|(click, did)| did.iter().enumerate().map(move |(row, did)| ((row == 0).then_some(click + 1), did)))
        .filter_map(|(number, (at, moment))| {
            let ink = match moment.part {
                sp_model::MomentPart::Nothing => crate::studio::TEXT_FAINT,
                _ if of_this(at) => crate::studio::TEXT,
                _ => crate::studio::TEXT_DIM,
            };
            Some((number, click_says(objects.get(*at)?, moment), ink))
        })
        .collect();
    // When the file has the selected object come and leave: with the slide, or at which clicks.
    let shows = |moment: &&sp_model::Moment| moment.shows_or_hides();
    let from_file: [Option<Vec<sp_model::Moment>>; 2] = [false, true].map(|leaves| {
        let object = objects.iter().find(|object| Some(object.id) == selected && object.goes_by_its_file())?;
        object.moments.iter().filter(shows).find(|moment| moment.leaves == leaves)?;
        let own = clicks.iter().flatten().filter(|(at, _)| of_this(at)).map(|(_, moment)| moment);
        Some(own.filter(shows).filter(|moment| moment.leaves == leaves).copied().collect())
    });
    let last = objects.iter().flat_map(|object| &object.moments).map(|moment| moment.click).max();
    let last = last.unwrap_or(0).saturating_add(1);
    let Some(object) = draft.selected_object_mut() else {
        return nothing_selected(ui);
    };
    let is_text = object.as_text().is_some();
    let captions = [t("inspector.build.in", "Comes on"), t("inspector.build.out", "Goes off")];
    let column = caption_column(ui, &captions);
    let room = control_room(column);
    for coming_in in [true, false] {
        let file = from_file[usize::from(!coming_in)].as_deref();
        let which = if coming_in { Panel::BuildIn } else { Panel::BuildOut };
        let caption = captions[usize::from(!coming_in)];
        // As the file has it (its parts in different ways, or at once), or one of ours, or none.
        #[derive(Clone, Copy, PartialEq)]
        enum Chosen {
            File,
            Own(Option<BuildEffect>),
        }
        let by_file = object.goes_by_its_file();
        let build_of = |object: &sp_model::Object| match (by_file, coming_in) {
            (true, _) => build_in_file(object, coming_in),
            (false, true) => object.build_in,
            (false, false) => object.build_out,
        };
        let own = build_of(object);
        let was = match own {
            None if file.is_some() => Chosen::File,
            own => Chosen::Own(own.map(|build| build.effect)),
        };
        let mut chosen = was;
        let drawn = row(ui, column, caption, |ui| {
            let mut options: Vec<(Chosen, &str)> = Vec::new();
            if was == Chosen::File {
                options.push((Chosen::File, crate::studio::as_in_the_file()));
            }
            options.push((Chosen::Own(None), t("inspector.build.none", "None")));
            let ours = |effect: &BuildEffect| (Chosen::Own(Some(*effect)), effect_name(*effect, coming_in));
            options.extend(BuildEffect::ALL.iter().map(ours));
            let salt = if coming_in { "build in" } else { "build out" };
            let what = t("quickhelp.inspector.build_effect", "How the box comes onto the slide, or leaves it.");
            choice(ui, (salt, what), room - KEY - BETWEEN, &mut chosen, &options);
            // The rest of it is behind the dots, which have nothing to open without an effect.
            ui.add_enabled_ui(own.is_some(), |ui| {
                let hint = if coming_in {
                    t("inspector.build.more.in", "Comes on: where from, when, how long")
                } else {
                    t("inspector.build.more.out", "Goes off: where to, how long")
                };
                more_key(ui, panel, which, hint, false)
                    .reason(t("inspector.build.more.none", "Choose an effect first"));
            });
        });
        // An effect chosen: a build with its usual settings, or the one there with the new
        // effect. A build out always waits for a click; a build in keeps when it starts.
        if let Chosen::Own(effect) = chosen
            && chosen != was
        {
            if by_file {
                choose_in_file(object, coming_in, effect, last);
            } else {
                let slot = if coming_in { &mut object.build_in } else { &mut object.build_out };
                *slot = effect.map(|effect| {
                    let was = slot.unwrap_or(Build::of(effect));
                    Build { effect, on_click: !coming_in || (slot.is_some() && was.on_click), ..was }
                });
            }
        }
        let own = build_of(object);
        if own.is_none() && *panel == Some(which) {
            *panel = None;
        }
        // What will happen, in a place two lines high whatever it says.
        let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), SAYS_TALL), Sense::hover());
        let mut job = egui::text::LayoutJob::simple(
            match file.filter(|_| chosen == was) {
                Some(moments) => file_says(moments, coming_in),
                None => build_says(own, coming_in),
            },
            FontId::proportional(12.0),
            crate::studio::TEXT_FAINT,
            place.width(),
        );
        job.wrap.max_rows = 2;
        let says = ui.ctx().fonts_mut(|fonts| fonts.layout_job(job));
        ui.painter().galley(place.min, says, crate::studio::TEXT_FAINT);

        panel_over(ui, panel, (which, false), drawn, caption, |ui| {
            let Some(mut build) = own else { return };
            let before = build;
            let captions = [
                if coming_in { t("inspector.build.from", "From") } else { t("inspector.build.to", "To") },
                t("inspector.build.row.starts", "Starts"),
                t("inspector.build.lasts", "Lasts"),
                t("inspector.build.delay", "Delay"),
                t("inspector.build.delivery", "Text"),
            ];
            let column = caption_column(ui, &captions);
            let room = panel_room(column);
            // The side it flies from, or to: only a build that flies has one.
            if build.effect == BuildEffect::Fly {
                row(ui, column, captions[0], |ui| {
                    let sides = [
                        (Direction::FromLeft, t("inspector.build.side.left", "Left")),
                        (Direction::FromRight, t("inspector.build.side.right", "Right")),
                        (Direction::FromTop, t("inspector.build.side.top", "Top")),
                        (Direction::FromBottom, t("inspector.build.side.bottom", "Bottom")),
                    ];
                    let salt = if coming_in { "build in side" } else { "build out side" };
                    let what = t("quickhelp.inspector.build_side", "The side it flies in from, or out to.");
                    choice(ui, (salt, what), room, &mut build.direction, &sides);
                });
            }
            // (When it comes or leaves, by its file, is in the line above and the click order.)
            if coming_in && !by_file {
                row(ui, column, captions[1], |ui| {
                    let starts = [
                        (false, t("inspector.build.with_slide", "With the slide")),
                        (true, t("inspector.build.on_click", "On a click of Next")),
                    ];
                    let what = t(
                        "quickhelp.inspector.build_start",
                        "Whether it comes with the slide or waits for the next click.",
                    );
                    choice(ui, ("build in start", what), room, &mut build.on_click, &starts);
                });
            }
            let unit = t("inspector.build.unit", "seconds");
            row(ui, column, captions[2], |ui| {
                let what = t("quickhelp.inspector.build_seconds", "How long the build takes, in seconds.");
                // (With no length at all, one from its file has no effect to set here.)
                let least = if by_file { 0.05 } else { 0.0 };
                number(ui, &mut build.seconds, (NUMBER, what), |d| d.speed(0.05).range(least..=10.0).max_decimals(2));
                unit_beside(ui, unit);
            });
            if !by_file {
                row(ui, column, captions[3], |ui| {
                    let what = t("quickhelp.inspector.build_delay", "How long it waits before it starts, in seconds.");
                    number(ui, &mut build.delay, (NUMBER, what), |d| d.speed(0.05).range(0.0..=30.0).max_decimals(2));
                    unit_beside(ui, unit);
                });
            }
            if coming_in && is_text && !by_file {
                row(ui, column, captions[4], |ui| {
                    let words = t("inspector.build.by_paragraph", "By paragraph");
                    let what = if build.on_click {
                        t("inspector.build.by_click", "Each click shows the next paragraph.")
                    } else {
                        t("inspector.build.by_time", "Each paragraph follows the last after its time in seconds.")
                    };
                    if word_key(ui, words, build.by_paragraph, true).hint(what).clicked() {
                        build.by_paragraph = !build.by_paragraph;
                    }
                });
                if build.by_paragraph {
                    panel_note(
                        ui,
                        if build.on_click {
                            t("inspector.build.by_click", "Each click shows the next paragraph.")
                        } else {
                            t("inspector.build.by_time", "Each paragraph follows the last after its time in seconds.")
                        },
                    );
                }
            }
            if !coming_in && !by_file {
                panel_note(ui, t("inspector.build.leaves", "It leaves when Next is clicked."));
            }
            if build == before {
                return;
            }
            if by_file {
                for moment in object.moments.iter_mut().filter(|moment| of_side(moment, coming_in)) {
                    if build.direction != before.direction {
                        moment.direction = build.direction;
                    }
                    if build.seconds != before.seconds {
                        moment.seconds = build.seconds;
                    }
                }
            } else if coming_in {
                object.build_in = Some(build);
            } else {
                object.build_out = Some(build);
            }
        });
    }
    // The order clicks set the slide's builds going in: builds in first, then builds out.
    scope_line(ui, false, t("inspector.build.order", "Click order"), "");
    if order.is_empty() {
        let none = t("inspector.build.order.none", "No builds wait for a click. Next goes straight to the next slide.");
        line_of_words(ui, none, crate::studio::TEXT_FAINT);
    }
    for (number, step, ink) in order {
        let font = FontId::proportional(12.0);
        // As wide for every number, so what shares a click stands under it.
        let wide = ui.painter().layout_no_wrap("00.  ".to_owned(), font.clone(), ink).size().x;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (cell, _) = ui.allocate_exact_size(vec2(wide, 16.0), Sense::hover());
            if let Some(number) = number {
                ui.painter().text(cell.min, Align2::LEFT_TOP, format!("{number}."), font.clone(), ink);
            }
            ui.add(egui::Label::new(egui::RichText::new(step).font(font).color(ink)).wrap());
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::RawInput;
    use sp_engine::Show;
    use sp_engine::SlideRef;
    use sp_model::parse_song_text;

    use super::*;
    use crate::editor::EditDraft;

    #[test]
    fn web_inspector_replaces_the_live_line_for_a_refused_box() {
        use crate::i18n::{Language, with_language};
        use sp_video::web::{OpenError, Refusal};

        with_language(Language::English, || {
            let frame = sp_model::WHOLE_SLIDE;
            let url = "https://example.org/clock";
            let mut web = crate::web_notices::WebNotices::default();
            let mut failures = std::collections::HashMap::from([(
                sp_render::web_key(url, frame.w, frame.h),
                OpenError::Refused(Refusal::Unguarded),
            )]);
            web.sync_boxes(&failures);
            let live = ("The page shows, live, while the slide is on screen.", crate::studio::TEXT_DIM);
            assert_eq!(
                web_status_line(false, web.refusal(url, frame)),
                (Refusal::Unguarded.english(), crate::studio::TALLY)
            );
            assert_eq!(web_status_line(false, web.refusal("https://example.org/other", frame)), live);
            assert_eq!(
                web_status_line(true, None),
                ("Only web pages whose address starts with https:// can be shown.", crate::studio::TALLY)
            );
            failures.clear();
            web.sync_boxes(&failures);
            assert_eq!(web_status_line(false, web.refusal(url, frame)), live);
            assert_eq!(web_limits_line(), "The page can't open files, print, or use the camera or microphone.");
        });
    }

    #[test]
    fn the_linked_song_title_has_the_same_name_as_on_stage() {
        use crate::i18n::{Language, with_language};
        for (language, expected) in [
            (Language::English, "Song Title"),
            (Language::German, "Liedtitel"),
            (Language::Spanish, "Título de la canción"),
            (Language::Russian, "Название песни"),
            (Language::Ukrainian, "Назва пісні"),
        ] {
            with_language(language, || {
                assert_eq!(link_name(sp_model::TextLink::SongTitle), expected);
                assert_eq!(crate::stage::item_name(&sp_model::Role("song-title".to_owned())), expected);
            });
        }
    }

    /// Lays the inspector out in a column as wide as the window's and gives the right edge of
    /// the widest control the frame holds.
    fn widest(state: &mut HomeState, theme: &Theme) -> f32 {
        let ctx = crate::studio::tests::styled();
        let mut widest: f32 = 0.0;
        let mut worst = String::new();
        for _ in 0..3 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(PANEL_WIDTH, 900.0))),
                ..RawInput::default()
            };
            ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
                    inspector(ui, state, theme, &[]);
                    widest = 0.0;
                    ui.ctx().viewport(|viewport| {
                        for (_, rects) in viewport.this_pass.widgets.layers() {
                            for widget in rects {
                                // Below the tab bar and above the footer, and not the scroll area.
                                if widget.rect.min.y > 45.0
                                    && widget.rect.max.y < 850.0
                                    && widget.rect.height() < 100.0
                                    && widget.rect.max.x > widest
                                {
                                    widest = widget.rect.max.x;
                                    worst = format!("{:?} {:?}", widget.rect, widget.sense);
                                }
                            }
                        }
                    });
                });
            })
            .drop_without_applying_deltas();
        }
        eprintln!("widest control ends at {widest}: {worst}");
        widest
    }

    fn editing_text(tab: InspectorTab, with_spans: bool, select: bool) -> HomeState {
        let show = Show::new(vec![Arc::new(parse_song_text("S", "We lift our voices\nWe sing together\n"))]);
        let mut state = HomeState::default();
        let mut draft = EditDraft::of(&show, SlideRef { presentation: 0, slide: 0 }).unwrap();
        draft.selected = draft.slide.objects.first().map(|object| object.id);
        if with_spans
            && let Some(sp_model::ObjectKind::Text { spans, .. }) = draft.selected_object_mut().map(|o| &mut o.kind)
        {
            spans.push(sp_model::TextSpan::new(
                3,
                7,
                sp_model::SpanStyle {
                    italic: Some(true),
                    fill: Some(Rgba { r: 255, g: 200, b: 0, a: 255 }),
                    ..Default::default()
                },
            ));
        }
        if select {
            draft.typing = draft.selected;
            draft.typing_range = Some((0, 9));
        }
        state.editing = Some(draft);
        state.inspector.tab = tab;
        state
    }

    /// The words the inspector draws for `state`, in a column as wide as the window's.
    fn words_drawn(state: &mut HomeState, theme: &Theme) -> Vec<String> {
        fn walk(shape: &egui::Shape, into: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => into.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let ctx = crate::studio::tests::styled();
        let mut words = Vec::new();
        for _ in 0..2 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(PANEL_WIDTH, 900.0))),
                ..RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| inspector(ui, state, theme, &[]));
            });
            words.clear();
            output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut words));
            output.drop_without_applying_deltas();
        }
        words
    }

    #[test]
    fn clock_rows_are_shared_by_every_editor() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let theme = Theme::builtin();
            // In every editor under Behind, where every link has its rows.
            let assert_rows = |state: &mut HomeState, theme: &Theme, hours: &str| {
                let words = words_drawn(state, theme);
                let at = |word: &str| {
                    words.iter().position(|said| said == word).unwrap_or_else(|| panic!("missing {word}: {words:?}"))
                };
                assert!(at("BEHIND") < at("SHOWS"), "{words:?}");
                assert!(at("SHOWS") < at("HOURS") && at("HOURS") < at("SECONDS"), "{words:?}");
                assert!(at("HOURS") < at(hours) && at(hours) < at("SECONDS"), "{words:?}");
                assert!(at("SECONDS") < at("Off"), "{words:?}");
            };
            // The same rows in the four editors: slide, prop, theme and stage.
            let mut state = editing_text(InspectorTab::Own, false, false);
            for (link, hours) in
                [(sp_model::TextLink::CLOCK, "Automatic"), (sp_model::TextLink::Clock { format: None }, "12-hour")]
            {
                state.editing.as_mut().unwrap().selected_object_mut().unwrap().link = Some(link);
                assert_rows(&mut state, &theme, hours);
                assert_eq!(state.editing.as_ref().unwrap().selected_object().unwrap().link, Some(link));
            }

            let mut prop = crate::props::Prop::new("Clock".to_owned());
            prop.slide.objects[0].link = Some(sp_model::TextLink::CLOCK);
            let mut draft = EditDraft::of_slide(prop.slide, 0);
            draft.at.presentation = crate::props::PROP_SLOT;
            draft.select_only(Some(draft.slide.objects[0].id));
            state.editing = Some(draft);
            assert_rows(&mut state, &theme, "Automatic");

            let mut theme = theme;
            let mut layout = theme.templates[0].as_slide("Words");
            let mut clock = sp_model::Object::text(sp_model::Role("clock".to_owned()), "[Clock]");
            clock.link = Some(sp_model::TextLink::CLOCK);
            let id = clock.id;
            layout.objects.push(clock);
            theme.templates[0] = theme.templates[0].with_slide(&layout);
            let mut draft = EditDraft::of_template(&theme.templates[0], 0);
            draft.select_only(Some(id));
            state.editing = Some(draft);
            state.theme_edit = Some(crate::home::ThemeEdit::of(0, theme.clone()));
            assert_rows(&mut state, &theme, "Automatic");

            state.theme_edit = None;
            state.stage_layouts = crate::stage::builtin_layouts();
            let mut draft = crate::stage_editor::draft(&state, 0).unwrap();
            let clock = draft.slide.objects.iter().find(|object| object.is_clock()).unwrap().id;
            draft.select_only(Some(clock));
            state.editing = Some(draft);
            let stage_theme = crate::stage::editor_theme(&state.stage_layouts[0]);
            assert_rows(&mut state, &stage_theme, "12-hour");
            let draft = state.editing.as_mut().unwrap();
            draft.add(crate::stage_editor::item_object(crate::stage::CLOCK));
            assert_rows(&mut state, &stage_theme, "Automatic");

            let draft = state.editing.as_mut().unwrap();
            draft.add_text();
            draft.selected_object_mut().unwrap().link = Some(sp_model::TextLink::CLOCK);
            assert_rows(&mut state, &stage_theme, "Automatic");
        });
    }

    /// The notes' Lines, and which words of the next slide a box shows, are the link's rows in
    /// every editor: on a slide's box as on the stage's items, under Behind.
    #[test]
    fn the_notes_and_next_slide_links_have_their_rows_in_every_editor() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let theme = Theme::builtin();
            let rows = |state: &mut HomeState, theme: &Theme, link: sp_model::TextLink, captions: &[&str]| {
                let words = words_drawn(state, theme);
                let at = |word: &str| words.iter().position(|said| said == word);
                let (behind, shows) = (at("BEHIND").expect("Behind"), at("SHOWS").expect("Shows"));
                assert!(behind < shows, "{link:?}: {words:?}");
                for caption in captions {
                    assert!(words[shows..].iter().any(|said| said == caption), "{link:?}: {caption} in {words:?}");
                }
            };
            let cases = [
                (sp_model::TextLink::Notes { lines: 2 }, &["LINES", "from the top"][..]),
                (sp_model::TextLink::NOTES, &["LINES", "all of them"][..]),
                (
                    sp_model::TextLink::NextSlide { songs: StageWords::Main, bible: StageWords::All },
                    &["SONGS", "Main language only", "BIBLE", "Every translation"][..],
                ),
            ];
            // A slide's box.
            let mut state = editing_text(InspectorTab::Own, false, false);
            for (link, captions) in cases {
                state.editing.as_mut().unwrap().selected_object_mut().unwrap().link = Some(link);
                rows(&mut state, &theme, link, captions);
            }
            // The stage's items, made as Add makes them, with the same rows.
            state.stage_layouts = vec![crate::stage::new_layout("Stage".to_owned())];
            let stage_theme = crate::stage::editor_theme(&state.stage_layouts[0]);
            for (item, link, captions) in [
                (crate::stage::NOTES, sp_model::TextLink::Notes { lines: 2 }, cases[0].1),
                (crate::stage::NEXT, cases[2].0, cases[2].1),
            ] {
                let mut draft = crate::stage_editor::draft(&state, 0).unwrap();
                let mut object = crate::stage_editor::item_object(item);
                object.link = Some(link);
                draft.add(object);
                state.editing = Some(draft);
                rows(&mut state, &stage_theme, link, captions);
            }
        });
    }

    #[test]
    fn opacity_says_its_percentage_as_each_language_writes_it_and_takes_one_typed() {
        let theme = Theme::builtin();
        for (language, solid, shadow) in [
            (crate::i18n::Language::English, "75%", "40%"),
            (crate::i18n::Language::Spanish, "75\u{a0}%", "40\u{a0}%"),
            (crate::i18n::Language::Russian, "75\u{a0}%", "40\u{a0}%"),
            (crate::i18n::Language::Ukrainian, "75\u{a0}%", "40\u{a0}%"),
            (crate::i18n::Language::German, "75\u{a0}%", "40\u{a0}%"),
        ] {
            crate::i18n::with_language(language, || {
                // The Box tab: the object's opacity beside its slider, its shadow's in its panel.
                let mut state = editing_text(InspectorTab::Box, false, false);
                if let Some(object) = state.editing.as_mut().and_then(|draft| draft.selected_object_mut()) {
                    object.opacity = 0.75;
                    let look =
                        sp_model::Shadow { color: Rgba::BLACK, opacity: 0.4, angle: 315.0, offset: 5.0, blur: 5.0 };
                    object.shadow = Some(look);
                }
                let mut state = with_panel(state, Panel::BoxShadow);
                let words = words_drawn(&mut state, &theme);
                assert!(words.iter().any(|w| w == solid), "{language:?}: {solid} in {words:?}");
                assert!(words.iter().any(|w| w == shadow), "{language:?}: {shadow} in {words:?}");
                // An opacity between two whole percentages is shown rounded, and left as it is.
                if let Some(object) = state.editing.as_mut().and_then(|draft| draft.selected_object_mut()) {
                    object.opacity = 0.455;
                    object.shadow = object.shadow.map(|look| sp_model::Shadow { opacity: 0.333, ..look });
                }
                let words = words_drawn(&mut state, &theme);
                assert!(words.contains(&crate::i18n::percent(46)), "{language:?}: {words:?}");
                let object = state.editing.as_ref().and_then(|draft| draft.selected_object()).expect("picked");
                assert_eq!(object.opacity, 0.455, "{language:?}: drawing changes nothing");
                assert_eq!(object.shadow.map(|look| look.opacity), Some(0.333), "{language:?}");
                // The Text tab: its shadow's opacity, the same way, in the shadow's panel.
                let mut state = with_panel(editing_text(InspectorTab::Own, false, false), Panel::TextShadow);
                let percent = (theme.templates[0].boxes[0].shadow_look.opacity * 100.0).round() as u64;
                let words = words_drawn(&mut state, &theme);
                let wanted = crate::i18n::percent(percent);
                assert!(words.contains(&wanted), "{language:?}: {wanted} in {words:?}");
            });
        }
        // Typed with the sign or without, its space, or a decimal comma.
        for typed in ["75", "75%", "75 %", "75\u{a0}%", " 75 "] {
            assert_eq!(typed_percent(typed), Some(75.0), "{typed:?}");
        }
        assert_eq!(typed_percent("12,5 %"), Some(12.5));
        assert_eq!(typed_percent("%"), None);
    }

    /// Every piece of words the inspector draws for `state`, with where it starts (to the
    /// nearest point), in a column as wide as the window's.
    fn words_placed(state: &mut HomeState, theme: &Theme) -> Vec<(String, i32, i32)> {
        fn walk(shape: &egui::Shape, into: &mut Vec<(String, i32, i32)>) {
            match shape {
                egui::Shape::Text(text) => {
                    into.push((text.galley.text().to_owned(), text.pos.x.round() as i32, text.pos.y.round() as i32))
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let ctx = crate::studio::tests::styled();
        let mut words = Vec::new();
        for _ in 0..3 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(PANEL_WIDTH, 2400.0))),
                ..RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| inspector(ui, state, theme, &[]));
            });
            words.clear();
            output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut words));
            output.drop_without_applying_deltas();
        }
        words
    }

    /// The text box being edited with its shadow switched on or off.
    fn with_shadow(on: bool) -> HomeState {
        let mut state = editing_text(InspectorTab::Own, false, false);
        if let Some(ObjectKind::Text { style, .. }) =
            state.editing.as_mut().and_then(|draft| draft.selected_object_mut()).map(|object| &mut object.kind)
        {
            style.shadow = Some(on);
        }
        state
    }

    #[test]
    fn shadow_switched_off_keeps_its_row_and_moves_nothing() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                let on = words_placed(&mut with_shadow(true), &theme);
                let off = words_placed(&mut with_shadow(false), &theme);
                assert_eq!(on, off, "{language:?}: the same words in the same places, Shadow on or off");
                // The shadow's own numbers are in its panel, whether it is on or off.
                let angle = t("inspector.shadow.angle", "Angle");
                for shadow in [true, false] {
                    let mut state = with_panel(with_shadow(shadow), Panel::TextShadow);
                    let open = words_placed(&mut state, &theme);
                    assert!(
                        open.iter().any(|(words, ..)| words.to_uppercase() == angle.to_uppercase()),
                        "{language:?}: {open:?}"
                    );
                }
            });
        }
    }

    /// Every language the app speaks: the layout tests hold in each.
    const LANGUAGES: [crate::i18n::Language; 5] = crate::i18n::Language::ALL;

    /// A slide being edited with a star added to it, picked alone or with the first text box.
    fn editing_shape(tab: InspectorTab, with_text: bool) -> HomeState {
        let mut state = editing_text(tab, false, false);
        if let Some(draft) = state.editing.as_mut() {
            let text = draft.selected;
            draft.add_shape(sp_model::Shape::Star);
            let star = draft.slide.objects.last().map(|object| object.id);
            draft.select_only(star);
            if let Some(text) = text.filter(|_| with_text) {
                draft.toggle_selected(text);
            }
        }
        state
    }

    #[test]
    fn the_tabs_follow_what_is_picked() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let names = |state: &HomeState| tabs_for(state).into_iter().map(|(_, name)| name).collect::<Vec<_>>();
            assert_eq!(names(&editing_text(InspectorTab::Own, false, false)), ["Text", "Box", "Animation"]);
            assert_eq!(names(&editing_shape(InspectorTab::Own, false)), ["Shape", "Box", "Animation"]);
            // Different kinds together have no tab of their own, and a line says what they are.
            let mut both = editing_shape(InspectorTab::Own, true);
            assert_eq!(names(&both), ["Box", "Animation"]);
            let words = words_drawn(&mut both, &Theme::builtin());
            assert!(words.iter().any(|said| said == "2 OBJECTS"), "{words:?}");
            assert!(words.iter().any(|said| said == "text box, shape"), "{words:?}");
            // A stage layout's objects are on the stage screens all the time: no Animation.
            let mut stage = editing_text(InspectorTab::Own, false, false);
            if let Some(draft) = stage.editing.as_mut() {
                draft.at.presentation = crate::stage::STAGE_SLOT;
            }
            assert_eq!(names(&stage), ["Text", "Box"]);
            // Nothing picked: no tabs, a plain heading.
            let mut none = editing_text(InspectorTab::Own, false, false);
            if let Some(draft) = none.editing.as_mut() {
                draft.select_only(None);
            }
            assert!(names(&none).is_empty());
        });
    }

    #[test]
    fn a_tab_the_new_pick_lacks_gives_way_and_box_stays_open() {
        let theme = Theme::builtin();
        // Box stays open from a text box to a shape.
        let mut state = editing_shape(InspectorTab::Box, false);
        words_drawn(&mut state, &theme);
        assert_eq!(state.inspector.tab, InspectorTab::Box);
        // A text box and a shape together have no tab of their own: Box opens.
        let mut state = editing_shape(InspectorTab::Own, true);
        words_drawn(&mut state, &theme);
        assert_eq!(state.inspector.tab, InspectorTab::Box);
    }

    /// The squares the inspector takes clicks in that are no bigger than a swatch: its colour
    /// swatches, for `state`.
    fn swatches_drawn(state: &mut HomeState, theme: &Theme) -> Vec<Rect> {
        let ctx = crate::studio::tests::styled();
        let mut found = Vec::new();
        for _ in 0..3 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(PANEL_WIDTH, 2400.0))),
                ..RawInput::default()
            };
            ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
                    inspector(ui, state, theme, &[]);
                    found.clear();
                    ui.ctx().viewport(|viewport| {
                        for (_, rects) in viewport.this_pass.widgets.layers() {
                            for widget in rects {
                                let size = widget.rect.size();
                                if widget.sense.senses_click() && size.x == size.y && size.x <= SWATCH {
                                    found.push(widget.rect);
                                }
                            }
                        }
                    });
                });
            })
            .drop_without_applying_deltas();
        }
        found
    }

    #[test]
    fn every_row_of_swatches_is_on_one_line_inside_the_column() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                for (what, mut state, rows) in [
                    // Colour and Behind, each ending in its ramp.
                    ("text", editing_text(InspectorTab::Own, false, false), vec![10, 11]),
                    // The Box tab has no colours on its rows.
                    ("text box", editing_text(InspectorTab::Box, false, false), vec![]),
                    // Fill, ending in its ramp (Outline's colours are in its panel).
                    ("shape", editing_shape(InspectorTab::Own, false), vec![11]),
                    // Fill, and Outline's panel open under it: its colours and any colour.
                    (
                        "shape outline",
                        with_panel(editing_shape(InspectorTab::Own, false), Panel::BoxOutline),
                        vec![11, 9],
                    ),
                    // Behind.
                    ("picture", editing_picture("cross.png", None), vec![10]),
                ] {
                    let found = swatches_drawn(&mut state, &theme);
                    let mut lines: Vec<(i32, Vec<Rect>)> = Vec::new();
                    for cell in found {
                        match lines.iter_mut().find(|(y, _)| *y == cell.min.y.round() as i32) {
                            Some((_, line)) => line.push(cell),
                            None => lines.push((cell.min.y.round() as i32, vec![cell])),
                        }
                    }
                    lines.sort_by_key(|(y, _)| *y);
                    let counts: Vec<usize> = lines.iter().map(|(_, line)| line.len()).collect();
                    assert_eq!(counts, rows, "{language:?} {what}: swatches to a line");
                    for cell in lines.iter().flat_map(|(_, line)| line) {
                        assert!(cell.max.x <= PANEL_WIDTH + 0.1, "{language:?} {what}: {cell:?} past the column");
                        assert!(cell.width() >= 14.0, "{language:?} {what}: {cell:?} too small to press");
                    }
                }
            });
        }
    }

    /// Every piece of words the inspector draws for `state`, with the room it takes.
    fn word_rects(state: &mut HomeState, theme: &Theme) -> Vec<(String, Rect)> {
        fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => {
                    into.push((text.galley.text().to_owned(), Rect::from_min_size(text.pos, text.galley.size())))
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let ctx = crate::studio::tests::styled();
        let mut words = Vec::new();
        for _ in 0..3 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(PANEL_WIDTH, 2400.0))),
                ..RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| inspector(ui, state, theme, &[]));
            });
            words.clear();
            output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut words));
            output.drop_without_applying_deltas();
        }
        words
    }

    #[test]
    fn no_words_run_into_the_words_beside_them_in_any_language() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                for (what, mut state) in [
                    ("text", editing_text(InspectorTab::Own, true, false)),
                    ("linked timer", {
                        let mut state = editing_text(InspectorTab::Own, false, false);
                        let timer = crate::timers::Timer::new("Countdown".to_owned());
                        let object = state.editing.as_mut().unwrap().selected_object_mut().unwrap();
                        object.link = Some(sp_model::TextLink::Timer {
                            id: Some(timer.id),
                            format: TimerFormat::HoursMinutesSeconds,
                        });
                        state.timers.push(timer);
                        state
                    }),
                    ("text box", editing_text(InspectorTab::Box, false, false)),
                    ("animation", editing_text(InspectorTab::Animation, false, false)),
                    ("shape", editing_shape(InspectorTab::Own, false)),
                    ("slide", {
                        let mut state = editing_text(InspectorTab::Own, false, false);
                        state.song_templates = vec![(sp_model::Uuid::new_v4(), "Two languages".to_owned())];
                        if let Some(draft) = state.editing.as_mut() {
                            draft.select_only(None);
                        }
                        state
                    }),
                    ("video", editing_picture("clip.mp4", None)),
                    ("three picked", {
                        let mut state = editing_shape(InspectorTab::Box, true);
                        if let Some(draft) = state.editing.as_mut() {
                            draft.select_all();
                        }
                        state
                    }),
                ] {
                    let words = word_rects(&mut state, &theme);
                    for (said, place) in &words {
                        assert!(place.max.x <= PANEL_WIDTH + 0.5, "{language:?} {what}: {said:?} ends at {place:?}");
                        for (other, beside) in &words {
                            let same_line = (place.center().y - beside.center().y).abs() < 6.0;
                            if same_line && beside.min.x > place.min.x && !said.is_empty() && !other.is_empty() {
                                assert!(
                                    place.max.x <= beside.min.x + 0.5,
                                    "{language:?} {what}: {said:?} ({place:?}) runs into {other:?} ({beside:?})"
                                );
                            }
                        }
                    }
                }
            });
        }
    }

    #[test]
    fn a_box_without_its_shadow_or_fill_keeps_their_rows() {
        let theme = Theme::builtin();
        let places = |shadow: bool, fill: bool| {
            let mut state = editing_text(InspectorTab::Box, false, false);
            if let Some(object) = state.editing.as_mut().and_then(|draft| draft.selected_object_mut()) {
                object.shadow = shadow.then_some(BOX_SHADOW);
                object.fill = fill.then_some(Rgba { r: 0, g: 0, b: 0, a: 160 });
                object.gradient = fill.then_some(sp_model::Gradient::default());
            }
            words_placed(&mut state, &theme)
        };
        let plain = places(false, false);
        assert_eq!(plain, places(true, false), "Shadow on or off");
        assert_eq!(plain, places(false, true), "Fill on or off");
        // Drawing changes nothing: a gradient kept by a box with no fill is still there after.
        let mut state = editing_text(InspectorTab::Box, false, false);
        let kept = sp_model::Gradient { kind: sp_model::GradientKind::Linear, ..Default::default() };
        if let Some(object) = state.editing.as_mut().and_then(|draft| draft.selected_object_mut()) {
            object.gradient = Some(kept);
        }
        let before = state.editing.as_ref().and_then(|draft| draft.selected_object().cloned());
        words_placed(&mut state, &theme);
        assert_eq!(state.editing.as_ref().and_then(|draft| draft.selected_object().cloned()), before);
    }

    /// A text box on the Animation tab, with builds or without.
    fn with_builds(built: bool) -> HomeState {
        let mut state = editing_text(InspectorTab::Animation, false, false);
        if let Some(object) = state.editing.as_mut().and_then(|draft| draft.selected_object_mut()) {
            let fly = sp_model::Build {
                on_click: true,
                by_paragraph: true,
                ..sp_model::Build::of(sp_model::BuildEffect::Fly)
            };
            object.build_in = built.then_some(fly);
            object.build_out = built.then_some(sp_model::Build::of(sp_model::BuildEffect::Dissolve));
        }
        state
    }

    #[test]
    fn the_animation_tab_is_two_rows_that_never_move_in_any_language() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                // Comes on, Goes off and Click order, in the same places with builds or without.
                let caption_places = |state: &mut HomeState| -> Vec<(String, i32, i32)> {
                    let caption = |words: &str| words.chars().any(char::is_alphabetic) && words == words.to_uppercase();
                    words_placed(state, &theme)
                        .into_iter()
                        .filter(|(words, across, _)| *across == 0 && caption(words))
                        .collect()
                };
                let plain = caption_places(&mut with_builds(false));
                let names: Vec<String> = plain.iter().map(|(words, ..)| words.clone()).collect();
                let wanted = [
                    t("inspector.build.in", "Comes on").to_uppercase(),
                    t("inspector.build.out", "Goes off").to_uppercase(),
                    t("inspector.build.order", "Click order").to_uppercase(),
                ];
                assert_eq!(names, wanted, "{language:?}");
                assert_eq!(
                    plain,
                    caption_places(&mut with_builds(true)),
                    "{language:?}: an effect chosen moves no row"
                );
                // Each panel opens over the rows and moves none; all of it is inside the column.
                let closed = words_placed(&mut with_builds(true), &theme);
                for panel in [Panel::BuildIn, Panel::BuildOut] {
                    let mut state = with_panel(with_builds(true), panel);
                    let open = words_placed(&mut state, &theme);
                    for placed in &closed {
                        assert!(open.contains(placed), "{language:?} {panel:?}: {placed:?} moved");
                    }
                    assert!(open.len() > closed.len(), "{language:?} {panel:?}: the panel has rows of its own");
                    assert_eq!(state.inspector.panel, Some(panel), "{language:?}");
                    for key in keys_drawn(&mut state, &theme) {
                        assert!(key.max.x <= PANEL_WIDTH + 0.5, "{language:?} {panel:?}: {key:?} is past the column");
                    }
                }
                // Without an effect the dots open nothing: a panel asked for is put away.
                let mut state = with_panel(with_builds(false), Panel::BuildIn);
                words_placed(&mut state, &theme);
                assert_eq!(state.inspector.panel, None, "{language:?}");
                // No words run past the column, with builds or without.
                for built in [false, true] {
                    for (said, place) in word_rects(&mut with_builds(built), &theme) {
                        assert!(place.max.x <= PANEL_WIDTH + 0.5, "{language:?}: {said:?} ends at {place:?}");
                    }
                }
            });
        }
    }

    #[test]
    fn the_unit_beside_lasts_and_delay_is_centred_on_the_numbers_box_in_every_language() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                let mut state = with_panel(with_builds(true), Panel::BuildIn);
                let words = word_rects(&mut state, &theme);
                let unit = t("inspector.build.unit", "seconds");
                let units: Vec<Rect> = words.iter().filter(|(said, _)| said == unit).map(|(_, place)| *place).collect();
                assert_eq!(units.len(), 2, "{language:?}: beside Lasts and beside Delay: {words:?}");
                // Each is level with the caption of its row, which is centred on the row's key.
                for (caption, place) in
                    [(t("inspector.build.lasts", "Lasts"), units[0]), (t("inspector.build.delay", "Delay"), units[1])]
                {
                    let row = words.iter().find(|(said, _)| *said == caption.to_uppercase()).map(|(_, place)| *place);
                    let row = row.unwrap_or_else(|| panic!("{language:?}: {caption}"));
                    let apart = (place.center().y - row.center().y).abs();
                    assert!(apart <= 1.5, "{language:?} {caption}: the unit is {apart} off the row's middle");
                    assert!(place.max.x <= PANEL_WIDTH + 0.5, "{language:?}: {place:?}");
                }
            });
        }
    }

    #[test]
    fn a_builds_line_says_what_will_happen_and_its_panel_changes_the_same_fields() {
        use sp_model::{Build, BuildEffect};
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            assert_eq!(build_says(None, true), "Shows with the slide, at once.");
            assert_eq!(build_says(None, false), "Stays until the slide changes.");
            let dissolve = Build { seconds: 0.5, ..Build::of(BuildEffect::Dissolve) };
            assert_eq!(
                build_says(Some(Build { delay: 2.0, ..dissolve }), true),
                "With the slide, over 0.5 s, after 2 s."
            );
            let by_click = Build { on_click: true, by_paragraph: true, ..dissolve };
            assert_eq!(build_says(Some(by_click), true), "On a click of Next, a paragraph at a time, over 0.5 s.");
            assert_eq!(
                build_says(Some(Build { on_click: true, ..dissolve }), false),
                "When Next is clicked, over 0.5 s."
            );
            // The tab draws those lines, and drawing changes nothing saved.
            let mut state = with_builds(true);
            let before = state.editing.as_ref().and_then(|draft| draft.selected_object().cloned());
            let words = words_drawn(&mut state, &theme);
            for line in ["On a click of Next, a paragraph at a time, over 0.6 s.", "When Next is clicked, over 0.6 s."]
            {
                assert!(words.iter().any(|said| said == line), "{line} in {words:?}");
            }
            assert_eq!(state.editing.as_ref().and_then(|draft| draft.selected_object().cloned()), before);
            // An effect chosen from Goes off's menu (the lower of the two that say None) makes a
            // build that waits for a click; another effect keeps its settings; None takes it away.
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            let mut state = with_builds(false);
            let build_out = |state: &HomeState| {
                state.editing.as_ref().and_then(|draft| draft.selected_object()).and_then(|object| object.build_out)
            };
            click_in(&ctx, &mut time, &mut state, &theme, "None");
            click_in(&ctx, &mut time, &mut state, &theme, "Zoom");
            assert_eq!(build_out(&state), Some(Build { on_click: true, ..Build::of(BuildEffect::Zoom) }));
            if let Some(object) = state.editing.as_mut().and_then(|draft| draft.selected_object_mut()) {
                object.build_out = object.build_out.map(|build| Build { seconds: 1.5, delay: 2.0, ..build });
            }
            click_in(&ctx, &mut time, &mut state, &theme, "Zoom");
            click_in(&ctx, &mut time, &mut state, &theme, "Dissolve");
            let kept = Build { on_click: true, seconds: 1.5, delay: 2.0, ..Build::of(BuildEffect::Dissolve) };
            assert_eq!(build_out(&state), Some(kept), "another effect keeps how long it lasts and its delay");
            click_in(&ctx, &mut time, &mut state, &theme, "Dissolve");
            click_in(&ctx, &mut time, &mut state, &theme, "None");
            assert_eq!(build_out(&state), None);
        });
        // What is saved is as it was: the same fields by the same names, read back the same.
        let build = Build { on_click: true, by_paragraph: true, delay: 1.5, ..Build::of(BuildEffect::Fly) };
        let written = serde_json::to_value(build).expect("written");
        let mut fields: Vec<&str> = written.as_object().expect("an object").keys().map(String::as_str).collect();
        fields.sort_unstable();
        assert_eq!(fields, ["by_paragraph", "delay", "direction", "effect", "on_click", "seconds"]);
        let read: Build = serde_json::from_value(written).expect("read");
        assert_eq!(read, build);
    }

    #[test]
    fn a_box_timed_by_its_file_says_so_and_keeps_its_clicks_with_another_effect() {
        use sp_model::{BuildEffect, Moment, MomentPart};
        let theme = Theme::builtin();
        let moment = |click, part, leaves| Moment {
            click,
            leaves,
            part,
            effect: BuildEffect::Dissolve,
            direction: sp_model::Direction::default(),
            seconds: 0.5,
            after: 0.0,
        };
        assert_eq!(click_numbers(&[3]), "3");
        assert_eq!(click_numbers(&[1, 2, 3, 3, 5, 6, 9]), "1\u{2013}3, 5, 6, 9");
        let timed = |moments: Vec<Moment>| {
            let mut state = with_builds(false);
            if let Some(object) = state.editing.as_mut().and_then(|draft| draft.selected_object_mut()) {
                object.moments = moments;
            }
            state
        };
        let all = vec![
            moment(1, MomentPart::Paragraphs(0, 0), false),
            moment(2, MomentPart::Nothing, false),
            Moment { effect: BuildEffect::Fly, ..moment(13, MomentPart::Paragraphs(1, 1), false) },
            moment(14, MomentPart::Whole, true),
        ];
        // In every language both lines are said whole, in their two lines.
        for language in crate::i18n::Language::ALL {
            crate::i18n::with_language(language, || {
                let mut state = timed(all.clone());
                let before = state.editing.as_ref().and_then(|draft| draft.selected_object().cloned());
                let words = words_drawn(&mut state, &theme);
                let shown = |said: &str| words.iter().filter(|word| *word == said).count();
                assert_eq!(shown(crate::studio::as_in_the_file()), 1, "{language:?}: {words:?}");
                assert_eq!(shown(effect_name(BuildEffect::Dissolve, false)), 1, "{language:?}: {words:?}");
                assert!(!words.iter().any(|word| word.ends_with('\u{2026}')), "{language:?}: {words:?}");
                assert_eq!(state.editing.as_ref().and_then(|draft| draft.selected_object().cloned()), before);
            });
        }
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let words = words_drawn(&mut timed(all.clone()), &theme).join("\n");
            for said in ["Comes at clicks 1, 3, a paragraph at a time.", "Leaves at click 4.", "Nothing to show"] {
                assert!(words.replace('\n', " ").contains(said), "{said:?} in {words}");
            }
            // Another effect: each part keeps its click, and so does everything else on the slide.
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            let mut state = timed(all.clone());
            if let Some(draft) = state.editing.as_mut() {
                let mut other = sp_model::Object::text(sp_model::Role::primary(), "Other");
                other.moments = vec![moment(12, MomentPart::Whole, false)];
                draft.slide.objects.push(other);
            }
            click_in(&ctx, &mut time, &mut state, &theme, "As in the File");
            click_in(&ctx, &mut time, &mut state, &theme, "Zoom");
            let of = |state: &HomeState| {
                let object = state.editing.as_ref().and_then(|draft| draft.selected_object().cloned()).expect("a box");
                assert!(object.build_in.is_none() && object.build_out.is_none());
                object.moments
            };
            let zoomed: Vec<Moment> = all
                .iter()
                .map(|was| Moment { effect: if of_side(was, true) { BuildEffect::Zoom } else { was.effect }, ..*was })
                .collect();
            assert_eq!(of(&state), zoomed);
            let words = words_drawn(&mut state, &theme).join(" ").replace('\n', " ");
            assert!(words.contains("Comes at clicks 1, 4, a paragraph at a time."), "{words}");
            // None: there from the start. What leaves does so still.
            click_in(&ctx, &mut time, &mut state, &theme, "Zoom");
            click_in(&ctx, &mut time, &mut state, &theme, "None");
            assert_eq!(of(&state), [all[1], all[3]]);
        });
        // One that didn't leave does so after all the others; what was there at once takes its time.
        let mut object = sp_model::Object::text(sp_model::Role::primary(), "Words");
        object.moments = vec![Moment { seconds: 0.0, ..moment(3, MomentPart::Whole, false) }];
        assert_eq!(build_in_file(&object, true), None, "there at once");
        choose_in_file(&mut object, true, Some(BuildEffect::Fly), 9);
        choose_in_file(&mut object, false, Some(BuildEffect::Zoom), 9);
        let said: Vec<_> = object.moments.iter().map(|m| (m.click, m.leaves, m.effect, m.seconds > 0.0)).collect();
        assert_eq!(said, [(3, false, BuildEffect::Fly, true), (9, true, BuildEffect::Zoom, true)]);
    }

    /// One frame of the inspector for `state` in `ctx` with `events`, and where it drew `words`
    /// last (on top: in an open menu).
    fn frame_with(
        (ctx, time): (&egui::Context, &mut f64),
        state: &mut HomeState,
        theme: &Theme,
        events: Vec<egui::Event>,
        words: &str,
    ) -> Option<egui::Pos2> {
        fn walk(shape: &egui::Shape, words: &str, found: &mut Option<egui::Pos2>) {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == words => {
                    *found = Some(text.pos + text.galley.size() / 2.0);
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, words, found)),
                _ => {}
            }
        }
        *time += 0.1;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(PANEL_WIDTH, 2400.0))),
            time: Some(*time),
            events,
            ..RawInput::default()
        };
        let output = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| inspector(ui, state, theme, &[]));
        });
        let mut found = None;
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, words, &mut found));
        output.drop_without_applying_deltas();
        found
    }

    /// Clicks the middle of `words` where the inspector draws them for `state` in `ctx` (kept
    /// from one click to the next, so a menu a click opened is still open), and draws a frame
    /// after.
    fn click_in(ctx: &egui::Context, time: &mut f64, state: &mut HomeState, theme: &Theme, words: &str) {
        frame_with((ctx, time), state, theme, vec![], words);
        let at = frame_with((ctx, time), state, theme, vec![], words).unwrap_or_else(|| panic!("{words} drawn"));
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
            frame_with((ctx, time), state, theme, events, words);
        }
    }

    /// [`click_in`] with a context of its own.
    fn click_words(state: &mut HomeState, theme: &Theme, words: &str) {
        click_in(&crate::studio::tests::styled(), &mut 0.0, state, theme, words);
    }

    #[test]
    fn the_box_tabs_object_row_renames_duplicates_and_deletes() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let count = |state: &HomeState| state.editing.as_ref().map_or(0, |draft| draft.slide.objects.len());
            let mut state = editing_shape(InspectorTab::Box, false);
            let before = count(&state);
            let star = state.editing.as_ref().and_then(|draft| draft.selected);
            click_words(&mut state, &theme, "Rename");
            let renaming = state.editing.as_ref().and_then(|draft| draft.renaming.clone());
            assert_eq!(renaming.map(|(id, name)| (Some(id), name)), Some((star, "Star".to_owned())));
            assert!(state.rename_started, "the Objects list takes the keyboard for it");
            click_words(&mut state, &theme, "Duplicate");
            assert_eq!(count(&state), before + 1, "a copy beside it");
            click_words(&mut state, &theme, "Delete");
            assert_eq!(count(&state), before, "the copy, which is picked, goes");
        });
    }

    /// The owner, 7 December: "used the round rectangle but coudnt make the edges sharp". A
    /// rectangle, plain or rounded, has Corners under Shape, saying how round it is now as a
    /// percentage of fully round ends; no other shape has the row.
    #[test]
    fn a_rectangle_has_corners_to_set_and_no_other_shape_has() {
        use sp_model::Shape;
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let drawn = |shape: Shape, corner: Option<f32>| {
                let mut state = editing_shape(InspectorTab::Own, false);
                if let Some(object) = state.editing.as_mut().and_then(|draft| draft.selected_object_mut()) {
                    object.kind.set_shape(shape);
                    if let Some(corner) = corner {
                        object.kind.set_corner(corner);
                    }
                }
                words_drawn(&mut state, &theme)
            };
            let has = |words: &[String], wanted: &str| words.iter().any(|said| said == wanted);
            for (shape, corner, percent) in [
                (Shape::Rectangle, None, "0%"),
                // The usual corner, 12% of the shorter side, is 24% of the way to fully round.
                (Shape::RoundedRect, None, "24%"),
                (Shape::RoundedRect, Some(0.25), "50%"),
                (Shape::RoundedRect, Some(Shape::CORNER_MOST), "100%"),
            ] {
                let words = drawn(shape, corner);
                assert!(has(&words, "CORNERS"), "{shape:?} {corner:?}: {words:?}");
                assert!(has(&words, percent), "{shape:?} {corner:?} says {percent}: {words:?}");
            }
            for shape in Shape::ALL.into_iter().filter(|shape| !shape.is_rectangle()) {
                assert!(!has(&drawn(shape, None), "CORNERS"), "{shape:?}");
            }
            // The same row in every editor: a prop, a stage layout and a theme's template.
            let rounded = |state: &mut HomeState| {
                let draft = state.editing.as_mut().expect("editing");
                draft.add_shape(Shape::RoundedRect);
            };
            for (editor, slot) in [("a prop", crate::props::PROP_SLOT), ("a stage layout", crate::stage::STAGE_SLOT)] {
                let mut state = editing_shape(InspectorTab::Own, false);
                state.editing.as_mut().expect("editing").at.presentation = slot;
                rounded(&mut state);
                let words = words_drawn(&mut state, &theme);
                assert!(has(&words, "CORNERS") && has(&words, "24%"), "{editor}: {words:?}");
            }
            let draft = EditDraft::of_template(&theme.templates[0], 0);
            let mut state = HomeState {
                theme_edit: Some(crate::home::ThemeEdit::of(0, theme.clone())),
                editing: Some(draft),
                ..HomeState::default()
            };
            rounded(&mut state);
            let words = words_drawn(&mut state, &theme);
            assert!(has(&words, "CORNERS") && has(&words, "24%"), "a template: {words:?}");
        });
    }

    /// A stage layout being edited, with a screen picture `object` added to it and picked on its
    /// own tab, and the stage editor's theme.
    fn editing_screen(object: sp_model::Object) -> (HomeState, Theme) {
        let mut state = HomeState { stage_layouts: crate::stage::builtin_layouts(), ..HomeState::default() };
        let theme = crate::stage::editor_theme(&state.stage_layouts[0]);
        let mut draft = crate::stage_editor::draft(&state, 0).expect("a layout");
        let id = object.id;
        draft.add(object);
        draft.select_only(Some(id));
        state.editing = Some(draft);
        (state, theme)
    }

    /// The screen picture picked in `state`.
    fn screen_corner(state: &HomeState) -> f32 {
        match state.editing.as_ref().and_then(|draft| draft.selected_object()).map(|object| &object.kind) {
            Some(ObjectKind::Screen { corner, .. }) => *corner,
            other => panic!("a screen picture: {other:?}"),
        }
    }

    /// Corners is one control: a screen picture on a stage layout has a rectangle's Corners row,
    /// a slider in percent of the most its box can round (half its shorter side), in place of a
    /// number of slide pixels.
    #[test]
    fn a_screen_pictures_corners_are_a_rectangles_corners_slider() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            // 640 by 360: the most is 180 pixels.
            let (mut state, theme) = editing_screen(sp_model::Object::screen(None));
            let words = words_drawn(&mut state, &theme);
            for wanted in ["CORNERS", "0%", "LABEL", "BEHIND"] {
                assert!(words.iter().any(|said| said == wanted), "{wanted} in {words:?}");
            }
            // The same row as a rectangle's: its caption, then the slider and its percentage.
            let mut rounded = editing_shape(InspectorTab::Own, false);
            rounded.editing.as_mut().expect("editing").add_shape(sp_model::Shape::RoundedRect);
            let sizes = |keys: Vec<Rect>| keys.iter().map(|key| key.size()).collect::<Vec<_>>();
            let shape = sizes(row_keys(&mut rounded, &Theme::builtin(), "CORNERS"));
            assert!(!shape.is_empty());
            assert_eq!(sizes(row_keys(&mut state, &theme, "CORNERS")), shape);
            for (corner, said) in [(90.0, "50%"), (180.0, "100%"), (400.0, "100%"), (24.0, "13%")] {
                if let Some(ObjectKind::Screen { corner: set, .. }) =
                    state.editing.as_mut().and_then(|draft| draft.selected_object_mut()).map(|object| &mut object.kind)
                {
                    *set = corner;
                }
                let words = words_drawn(&mut state, &theme);
                assert!(words.iter().any(|w| w == said), "{corner} pixels say {said}: {words:?}");
                assert_eq!(screen_corner(&state), corner, "drawing changes nothing");
            }
            // A percentage typed is that share of the most: 50% of 180 pixels.
            let field = *row_keys(&mut state, &theme, "CORNERS").last().expect("the percentage");
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            type_into(&ctx, &mut time, &mut state, &theme, field.center(), "50");
            assert_eq!(screen_corner(&state), 90.0);
        });
    }

    /// A stage layout saved by dev.33 or earlier keeps a screen picture's corners in slide pixels.
    /// It reads, shows and draws exactly as before, and is written back the same, so every
    /// version draws the same rounding.
    #[test]
    fn an_old_screen_pictures_pixel_corners_draw_as_before() {
        let screen = sp_model::Uuid::from_u128(9);
        let old = serde_json::json!({
            "id": sp_model::Uuid::from_u128(7), "name": "Screen", "kind": "screen", "screen": screen,
            "corner": 24.0, "frame": { "x": 1240.0, "y": 130.0, "w": 640.0, "h": 360.0 }
        });
        let object: sp_model::Object = serde_json::from_value(old).expect("an old screen picture");
        // As a stage screen draws it: that screen's picture, clipped to the box's outline.
        let drawn = |object: &sp_model::Object| {
            let layout = &crate::stage::builtin_layouts()[0];
            let slide = sp_model::Slide { template: Some(layout.id), ..sp_model::Slide::new(vec![object.clone()]) };
            let shown = sp_render::vello::Scene::new();
            let picture = sp_render::ScreenPicture { screen, scene: shown, width: 1920, height: 1080 };
            let built = sp_render::with_screen_pictures(vec![picture], || {
                let theme = crate::stage::theme_for(layout);
                sp_render::build_scene(&mut sp_render::Fonts::bundled_only(), Some(&slide), &theme, 1920, 1080)
            });
            let encoding = built.scene.encoding();
            (encoding.path_data.clone(), encoding.draw_data.clone())
        };
        let before = drawn(&object);
        // The rounding is in what is drawn: sharp corners draw something else.
        let mut sharp = object.clone();
        if let ObjectKind::Screen { corner, .. } = &mut sharp.kind {
            *corner = 0.0;
        }
        assert_ne!(drawn(&sharp), before);
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (mut state, theme) = editing_screen(object.clone());
            assert_eq!(screen_corner(&state).to_bits(), 24.0_f32.to_bits());
            // Shown as 24 of the most, 180 pixels: 13%.
            let words = words_drawn(&mut state, &theme);
            assert!(words.iter().any(|said| said == "13%"), "{words:?}");
            let shown = state.editing.as_ref().and_then(|draft| draft.selected_object().cloned()).expect("picked");
            assert_eq!(shown, object, "drawing the inspector changes nothing");
            assert_eq!(drawn(&shown), before, "it draws exactly as before");
            // Written back in pixels, as it was read.
            let draft = state.editing.as_ref().expect("editing");
            let saved = crate::stage::with_slide(&state.stage_layouts[0], &draft.slide);
            let kept = saved.objects.iter().find(|kept| kept.id == object.id).expect("kept");
            assert_eq!(kept.kind, object.kind);
            let written = serde_json::to_value(kept).expect("written");
            assert_eq!(written["corner"], serde_json::json!(24.0), "{written}");
        });
    }

    /// Opens More at the foot of the Text tab (the dots after Copy style and Paste style) and
    /// clicks Back to stage look, which a stage layout's box has in place of Back to theme.
    fn back_to_stage_look(state: &mut HomeState, theme: &Theme) {
        let (_, x, y) =
            words_placed(state, theme).into_iter().find(|(said, ..)| said == "Paste style").expect("Paste style");
        let middle = y as f32 + 6.0;
        let more = keys_drawn(state, theme)
            .into_iter()
            .filter(|key| key.min.x > x as f32 && key.min.y - 1.0 <= middle && middle <= key.max.y + 1.0)
            .max_by(|a, b| a.min.x.total_cmp(&b.min.x))
            .expect("More");
        let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
        click_point(&ctx, &mut time, state, theme, more.center());
        assert!(frame_with((&ctx, &mut time), state, theme, vec![], "Back to theme").is_none());
        click_in(&ctx, &mut time, state, theme, "Back to stage look");
    }

    /// The box picked on a stage layout: its words' look as the stage editor draws them, and
    /// whether its Back to stage look is greyed, as the Text tab decides it (the box already has
    /// the look its kind starts with).
    fn stage_box_look(state: &HomeState, theme: &Theme) -> (BoxStyle, bool) {
        let object = state.editing.as_ref().and_then(|draft| draft.selected_object()).expect("picked");
        let style = object.text_style().expect("words");
        let base = theme.templates[0].object_text_base(object).expect("its box");
        let kind = crate::stage::starting_look(crate::stage::item_of(object), object.link.is_some());
        (style.over(&base), has_plain_look(Some(&kind), style, &base))
    }

    /// Picks the object with this id in the draft being edited.
    fn pick_object(state: &mut HomeState, id: sp_model::Uuid) {
        state.editing.as_mut().expect("editing").select_only(Some(id));
    }

    /// The id of the first object of the draft being edited that shows this item.
    fn item_id(state: &HomeState, item: &str) -> sp_model::Uuid {
        let draft = state.editing.as_ref().expect("editing");
        draft.slide.objects.iter().find(|object| crate::stage::item_of(object) == Some(item)).expect(item).id
    }

    /// Changes the look of the box picked, as the Text tab's rows would.
    fn restyle(state: &mut HomeState, change: impl FnOnce(&mut TextStyle)) {
        let object = state.editing.as_mut().and_then(|draft| draft.selected_object_mut()).expect("picked");
        if let ObjectKind::Text { style, .. } = &mut object.kind {
            change(style);
        }
    }

    /// On a stage layout, More has Back to stage look, as a slide's box has Back to theme: it
    /// gives the box the look its kind starts with (`stage::starting_look`), for an item its
    /// look in the first built-in layout that shows it, so a built-in clock stays at 64 points on
    /// the right and a timer stays green. A layout keeps each box's whole look, so a built-in box
    /// left as it came, or one put back, saved and opened again, has that look, and its Back to
    /// stage look is greyed.
    #[test]
    fn a_stage_boxs_more_menu_takes_it_back_to_the_look_of_its_kind() {
        use sp_model::{Align, Rgba};
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let green = Rgba::rgb(120, 220, 140);
            let mut state = HomeState { stage_layouts: crate::stage::builtin_layouts(), ..HomeState::default() };
            let theme = crate::stage::editor_theme(&state.stage_layouts[0]);
            state.editing = crate::stage_editor::draft(&state, 0);
            // The layout's clock as it comes: 64 points, on the right, and already the clock's look.
            let clock = item_id(&state, crate::stage::CLOCK);
            pick_object(&mut state, clock);
            let (drawn, plain) = stage_box_look(&state, &theme);
            assert_eq!((drawn.size, drawn.align), (64.0, Align::Right));
            assert!(plain, "a built-in clock has the clock's look");
            // Made bigger and centred, Back to stage look gives it the clock's look again, as an
            // undo step of its own.
            restyle(&mut state, |style| (style.size, style.align) = (Some(100.0), Some(Align::Center)));
            assert!(!stage_box_look(&state, &theme).1);
            state.inspector.new_step = false;
            back_to_stage_look(&mut state, &theme);
            let (drawn, plain) = stage_box_look(&state, &theme);
            assert_eq!((drawn.size, drawn.weight, drawn.fill, drawn.align), (64.0, 700, Rgba::WHITE, Align::Right));
            assert!(plain);
            assert!(state.inspector.new_step, "a step of its own for Undo");
            // The timer, made white and bigger, is green again, 64 points, on the left.
            let timer = item_id(&state, crate::stage::TIMER);
            pick_object(&mut state, timer);
            assert_eq!(stage_box_look(&state, &theme).0.fill, green);
            restyle(&mut state, |style| (style.fill, style.size) = (Some(Rgba::WHITE), Some(90.0)));
            back_to_stage_look(&mut state, &theme);
            let (drawn, plain) = stage_box_look(&state, &theme);
            assert_eq!((drawn.size, drawn.fill, drawn.align), (64.0, green, Align::Left));
            assert!(plain);
            // Saved, and opened again: each keeps its whole look, its kind's, so Back to stage
            // look is greyed; and the stage draws them so.
            let saved =
                crate::stage::with_slide(&state.stage_layouts[0], &state.editing.as_ref().expect("editing").slide);
            state.stage_layouts[0] = saved;
            let theme = crate::stage::editor_theme(&state.stage_layouts[0]);
            let stage = crate::stage::theme_for(&state.stage_layouts[0]);
            state.editing = crate::stage_editor::draft(&state, 0);
            for (item, fill, align) in
                [(crate::stage::CLOCK, Rgba::WHITE, Align::Right), (crate::stage::TIMER, green, Align::Left)]
            {
                let id = item_id(&state, item);
                pick_object(&mut state, id);
                let object = state.editing.as_ref().and_then(|draft| draft.selected_object()).expect("picked");
                let kept = object.text_style().expect("words").clone();
                assert!(!kept.is_default(), "a stage layout keeps a box's whole look");
                let (drawn, plain) = stage_box_look(&state, &theme);
                assert_eq!((drawn.size, drawn.fill, drawn.align), (64.0, fill, align), "{item}");
                assert!(plain, "{item}: {kept:?}");
                let on_stage = stage.text_style(object.role.as_ref(), &kept).expect("drawn");
                assert_eq!((on_stage.size, on_stage.fill, on_stage.align), (64.0, fill, align), "{item}");
                // On a slide, only what the box changed is kept: there it is plain with nothing kept.
                let base = theme.templates[0].object_text_base(object).expect("its box");
                assert!(!has_plain_look(None, &kept, &base));
                assert!(has_plain_look(None, &TextStyle::default(), &base));
            }
        });
    }

    /// A box added to a stage layout starts with the look of its kind, so its Back to stage
    /// look is greyed from the start: a clock the clock's (64 points, on the right), a timer the
    /// timer's (green), a box linked to the date the plain stage look at 72 points, and words of
    /// the layout's own the plain stage look, as before. A clock added before, with the plain
    /// stage look at 72 points and saved so, is drawn as it was, and Back to stage look gives
    /// it the clock's look.
    #[test]
    fn a_box_added_to_a_stage_has_its_kinds_look_and_back_to_stage_look_greyed() {
        use sp_model::{Align, Rgba};
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let green = Rgba::rgb(120, 220, 140);
            let mut state = HomeState { stage_layouts: crate::stage::builtin_layouts(), ..HomeState::default() };
            let theme = crate::stage::editor_theme(&state.stage_layouts[0]);
            let mut draft = crate::stage_editor::draft(&state, 0).expect("a layout");
            let clock = crate::stage_editor::item_object(crate::stage::CLOCK);
            let timer = crate::stage_editor::item_object(crate::stage::TIMER);
            let date = crate::stage_editor::linked_object(sp_model::TextLink::Date, "Date".to_owned());
            let ids = [clock.id, timer.id, date.id];
            [clock, timer, date].into_iter().for_each(|object| draft.add(object));
            draft.add_text();
            let words = draft.selected.expect("the words added");
            state.editing = Some(draft);
            let middle = sp_model::SlideRect { x: 560.0, y: 440.0, w: 800.0, h: 200.0 };
            for (id, size, fill, align) in [
                (ids[0], 64.0, Rgba::WHITE, Align::Right),
                (ids[1], 64.0, green, Align::Left),
                (ids[2], 72.0, Rgba::WHITE, Align::Center),
                (words, 96.0, Rgba::WHITE, Align::Center),
            ] {
                pick_object(&mut state, id);
                let object = state.editing.as_ref().and_then(|draft| draft.selected_object()).expect("picked");
                if id != words {
                    assert_eq!(object.frame, Some(middle), "in the middle of the stage, 800 by 200");
                }
                let before = object.text_style().cloned();
                let (drawn, plain) = stage_box_look(&state, &theme);
                assert_eq!((drawn.size, drawn.weight, drawn.fill, drawn.align), (size, 700, fill, align), "{id}");
                assert!(plain, "{id}: Back to stage look is greyed on a box just added");
                // Greyed, it does nothing.
                back_to_stage_look(&mut state, &theme);
                let object = state.editing.as_ref().and_then(|draft| draft.selected_object()).expect("picked");
                assert_eq!(object.text_style().cloned(), before, "{id}");
            }

            // A layout saved before, with a clock and a date box added then (`stage.rs` reads the
            // file so, and draws them as it did).
            let file: Vec<sp_model::ThemeTemplate> =
                serde_json::from_str(include_str!("testdata/stage-layouts-added-before.json")).expect("it reads");
            state.stage_layouts = file.iter().map(crate::stage::normalized).collect();
            let theme = crate::stage::editor_theme(&state.stage_layouts[0]);
            state.editing = crate::stage_editor::draft(&state, 0);
            let (clock, date) = (sp_model::Uuid::from_u128(0xe001), sp_model::Uuid::from_u128(0xe002));
            // The clock: the plain stage look at 72 points, so Back to stage look is offered, and
            // gives it the clock's look.
            pick_object(&mut state, clock);
            let (drawn, plain) = stage_box_look(&state, &theme);
            assert_eq!((drawn.size, drawn.align), (72.0, Align::Center));
            assert!(!plain);
            back_to_stage_look(&mut state, &theme);
            let (drawn, plain) = stage_box_look(&state, &theme);
            assert_eq!((drawn.size, drawn.fill, drawn.align), (64.0, Rgba::WHITE, Align::Right));
            assert!(plain);
            // The date box has the look a new one has: greyed.
            pick_object(&mut state, date);
            let (drawn, plain) = stage_box_look(&state, &theme);
            assert_eq!((drawn.size, drawn.align), (72.0, Align::Center));
            assert!(plain);
        });
    }

    /// Corners at 0 makes a rounded rectangle the plain one, and it is then called so, as one
    /// made another from the list is; a name of its own is kept.
    #[test]
    fn a_rectangle_is_named_for_its_corners_until_it_has_a_name_of_its_own() {
        use sp_model::Shape;
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut bar = sp_model::Object::shape(Shape::RoundedRect);
            bar.name = crate::editor::shape_name(Shape::RoundedRect).to_owned();
            bar.kind.set_corner(0.0);
            follow_shape_name(&mut bar, Shape::RoundedRect);
            assert_eq!(bar.name, "Rectangle");
            bar.kind.set_corner(0.2);
            follow_shape_name(&mut bar, Shape::Rectangle);
            assert_eq!(bar.name, "Rounded Rect");
            bar.name = "Lower third".to_owned();
            bar.kind.set_corner(0.0);
            follow_shape_name(&mut bar, Shape::RoundedRect);
            assert_eq!(bar.name, "Lower third");
        });
    }

    #[test]
    fn a_shapes_own_tab_says_which_shape_and_a_slide_with_nothing_picked_has_its_panel() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let words = words_drawn(&mut editing_shape(InspectorTab::Own, false), &theme);
            for wanted in ["SHAPE", "Star", "FILL", "OUTLINE"] {
                assert!(words.iter().any(|said| said == wanted), "{wanted} in {words:?}");
            }
            // A song's slide with nothing picked: its own settings, under the heading SLIDE.
            let mut state = editing_text(InspectorTab::Own, false, false);
            if let Some(draft) = state.editing.as_mut() {
                draft.select_only(None);
            }
            let words = words_drawn(&mut state, &theme);
            for wanted in ["SLIDE", "LABEL", "GO TO NEXT", "None"] {
                assert!(words.iter().any(|said| said == wanted), "{wanted} in {words:?}");
            }
            // Its notes are the footer's Slide Notes, in one place only.
            assert!(!words.iter().any(|said| said == "SLIDE NOTES"), "{words:?}");
            assert_eq!(words.iter().filter(|said| *said == "Slide Notes").count(), 1, "{words:?}");
            // A time chosen from Go to Next's menu (the last None drawn) is the slide's, and one
            // Undo step.
            let depth = |state: &HomeState| state.editing.as_ref().map_or(0, EditDraft::undo_depth);
            let advance = |state: &HomeState| state.editing.as_ref().and_then(|draft| draft.slide.advance);
            let before = depth(&state);
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            click_in(&ctx, &mut time, &mut state, &theme, "None");
            click_in(&ctx, &mut time, &mut state, &theme, "After 5 Seconds");
            assert_eq!(advance(&state), Some(5.0));
            assert_eq!(depth(&state), before + 1, "one step for Undo");
            assert!(state.editing.as_mut().is_some_and(EditDraft::undo), "Undo");
            assert_eq!(advance(&state), None);
        });
    }

    #[test]
    fn the_song_slide_template_menu_offers_blank_first_and_applies_the_clicked_template() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            let mut state = editing_text(InspectorTab::Own, false, false);
            state.editing.as_mut().unwrap().select_only(None);
            state.song_templates = crate::template_names(&theme);
            let usual = "Usual (the theme picks)";
            click_in(&ctx, &mut time, &mut state, &theme, usual);
            let rows = ["Blank", "Two languages", "One language", "Bible", usual]
                .map(|name| placed_in_menu(&ctx, &mut time, &mut state, &theme, name));
            assert!(rows.windows(2).all(|pair| pair[0].y < pair[1].y), "{rows:?}");

            click_point(&ctx, &mut time, &mut state, &theme, rows[0]);
            let slide = &state.editing.as_ref().unwrap().slide;
            assert_eq!(slide.template, Some(sp_model::BUILTIN_TEMPLATES[3].0));
            assert_eq!(theme.template_for(slide).unwrap().name, "Blank");

            click_in(&ctx, &mut time, &mut state, &theme, "Blank");
            let second = placed_in_menu(&ctx, &mut time, &mut state, &theme, "Two languages");
            click_point(&ctx, &mut time, &mut state, &theme, second);
            assert_eq!(state.editing.as_ref().unwrap().slide.template, Some(theme.templates[0].id));
        });
    }

    #[test]
    fn what_a_template_leaves_out_fits_the_column_in_every_language() {
        use crate::i18n::Language;
        fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => into.push((text.galley.text().to_owned(), text.visual_bounding_rect())),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let theme = Theme::builtin();
        let words = |name: &str| crate::left_out::LeftOut {
            role: sp_model::Role(name.to_owned()),
            name: name.to_owned(),
            box_name: name.to_owned(),
        };
        let long = "The verse in the third language of the three the passage is read in";
        for language in [Language::English, Language::Spanish, Language::Russian, Language::Ukrainian, Language::German]
        {
            crate::i18n::with_language(language, || {
                let draft = EditDraft::of_template(&theme.templates[0], 0);
                let theme_edit = Some(crate::home::ThemeEdit::of(0, theme.clone()));
                let mut state = HomeState { editing: Some(draft), theme_edit, ..HomeState::default() };
                state.template_left_out = vec![words("Spanish verse"), words(long)];
                let ctx = crate::studio::tests::styled();
                let mut texts = Vec::new();
                for _ in 0..2 {
                    let raw = RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(PANEL_WIDTH, 900.0))),
                        ..RawInput::default()
                    };
                    let output = ctx.run_ui(raw, |ui| {
                        egui::CentralPanel::default()
                            .frame(Frame::NONE)
                            .show(ui, |ui| inspector(ui, &mut state, &theme, &[]));
                    });
                    texts.clear();
                    output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut texts));
                    output.drop_without_applying_deltas();
                }
                let add = t("inspector.theme.left_out.add", "Add a Box");
                let keys: Vec<Rect> = texts.iter().filter(|(said, _)| said == add).map(|(_, rect)| *rect).collect();
                assert_eq!(keys.len(), 2, "{language:?}: a key for each, its words whole: {texts:?}");
                // The keys stand one under the other at the column's right, clear of each other.
                assert!((keys[0].max.x - keys[1].max.x).abs() < 0.5, "{language:?}: {keys:?}");
                assert!(keys[1].min.y > keys[0].max.y + 4.0, "{language:?}: {keys:?}");
                // The heading and a name that fits are whole; a name too long is cut short of its key.
                let heading = t("inspector.theme.left_out", "Not shown with this template");
                assert!(texts.iter().any(|(said, _)| said == heading), "{language:?}: {heading}");
                assert!(texts.iter().any(|(said, _)| said == "Spanish verse"), "{language:?}");
                let (_, cut) = texts.iter().find(|(said, _)| said == long).expect("the long name");
                assert!(cut.max.x < keys[1].min.x, "{language:?}: {cut:?} and {:?}", keys[1]);
                for (said, rect) in texts.iter().filter(|(said, _)| !said.is_empty()) {
                    assert!(
                        rect.max.x <= PANEL_WIDTH + 0.5,
                        "{language:?}: \u{201c}{said}\u{201d} ends at {}",
                        rect.max.x
                    );
                }
            });
        }
    }

    #[test]
    fn a_templates_text_box_says_what_it_holds_and_has_no_animation() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut draft = EditDraft::of_template(&theme.templates[0], 0);
            let main = draft.slide.objects.iter().find(|object| object.role == Some(sp_model::Role::primary()));
            draft.selected = main.map(|object| object.id);
            assert!(draft.selected.is_some(), "the template has a main box");
            let theme_edit = Some(crate::home::ThemeEdit::of(0, theme.clone()));
            let mut state = HomeState { editing: Some(draft), theme_edit, ..HomeState::default() };
            let tabs: Vec<&str> = tabs_for(&state).into_iter().map(|(_, name)| name).collect();
            assert_eq!(tabs, ["Text", "Box"]);
            let words = words_drawn(&mut state, &theme);
            for wanted in ["HOLDS", "Main"] {
                assert!(words.iter().any(|said| said == wanted), "{wanted} in {words:?}");
            }
            // From its menu the box takes what no other box holds; what another holds is greyed.
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            let role = |state: &HomeState| {
                state.editing.as_ref().and_then(|draft| draft.selected_object()).and_then(|object| object.role.clone())
            };
            click_in(&ctx, &mut time, &mut state, &theme, "Main");
            click_in(&ctx, &mut time, &mut state, &theme, "Translation");
            assert_eq!(role(&state), Some(sp_model::Role::primary()), "the template has a translation box");
            // The click closed the menu: open it again.
            if frame_with((&ctx, &mut time), &mut state, &theme, vec![], "Translation reference").is_none() {
                click_in(&ctx, &mut time, &mut state, &theme, "Main");
            }
            click_in(&ctx, &mut time, &mut state, &theme, "Translation reference");
            assert_eq!(role(&state), Some(sp_model::Role::translation_reference()));
            // On a song's slide the row isn't there.
            let words = words_drawn(&mut editing_text(InspectorTab::Own, false, false), &theme);
            assert!(!words.iter().any(|said| said == "HOLDS"), "{words:?}");
        });
    }

    /// The Box tab's Rename, Duplicate and Delete, in every language: their names all on one
    /// line, or none drawn and three picture keys in their place. Never two lines, never some
    /// of each. The inspector is as wide at 1100 x 700 as at 1440 x 900, so one width is both.
    #[test]
    fn the_object_rows_keys_have_their_names_on_one_line_or_are_all_pictures() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                let names = [
                    t("inspector.rename", "Rename"),
                    t("inspector.duplicate", "Duplicate"),
                    t("inspector.delete", "Delete"),
                ];
                let words = word_rects(&mut editing_text(InspectorTab::Box, false, false), &theme);
                let caption = t("inspector.row.object", "Object").to_uppercase();
                let (_, row) = words.iter().find(|(said, _)| *said == caption).expect("the Object row");
                let on_row = |place: &Rect| (place.center().y - row.center().y).abs() < KEY / 2.0;
                let drawn: Vec<Option<Rect>> = names
                    .iter()
                    .map(|name| {
                        words.iter().find(|(said, place)| said == name && on_row(place)).map(|(_, place)| *place)
                    })
                    .collect();
                let named = drawn.iter().flatten().count();
                assert!(named == 0 || named == 3, "{language:?}: all names or none on the row: {drawn:?}");
                // No key's words under the row: it is one line.
                for name in names {
                    let below = words.iter().any(|(said, place)| said == name && place.min.y > row.max.y + 4.0);
                    assert!(!below, "{language:?}: {name} on a second line");
                }
                if named == 3 {
                    let ends = drawn[2].expect("Delete").max.x;
                    assert!(ends <= PANEL_WIDTH, "{language:?}: the names end at {ends}");
                }
                // Names only where the three fit the row at the usual size, measured with this
                // computer's own letters. The row's controls start where the row above's do:
                // 13 before the words on its first key.
                let forward = t("inspector.order.forward", "Forward");
                let (_, above) = words.iter().find(|(said, _)| said == forward).expect("the Order row");
                let room = (PANEL_WIDTH - (above.min.x - 13.0)).round();
                let mut fits = false;
                let measuring = crate::studio::tests::styled();
                let measured = measuring.run_ui(RawInput::default(), |ui| fits = object_keys_named(ui, room));
                measured.drop_without_applying_deltas();
                assert_eq!(named == 3, fits, "{language:?}: names where they fit {room}");
            });
        }
    }

    /// A slide being edited with a picture object for `file` added and picked, on its own tab or
    /// (with a gradient to give it, or `Some(None)` for none) on the Box tab.
    fn editing_picture(file: &str, gradient: Option<Option<sp_model::Gradient>>) -> HomeState {
        let mut state = editing_text(InspectorTab::Own, false, false);
        if let Some(draft) = state.editing.as_mut() {
            let mut object = sp_model::Object::shape(sp_model::Shape::Rectangle);
            object.kind = ObjectKind::image(
                file.to_owned(),
                crate::images::source_file_name(std::path::Path::new(file)),
                sp_model::ImageFit::Fit,
            );
            object.gradient = gradient.flatten();
            let id = object.id;
            draft.add(object);
            draft.select_only(Some(id));
        }
        state
    }

    #[test]
    fn a_video_has_its_own_tab_with_its_file_and_a_picture_has_no_line_about_playing() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let plays = "It plays from the start while the slide is on screen.";
            let mut video = editing_picture("/media/welcome loop.mp4", None);
            let tabs: Vec<&str> = tabs_for(&video).into_iter().map(|(_, name)| name).collect();
            assert_eq!(tabs, ["Video", "Box", "Animation"]);
            let words = words_drawn(&mut video, &theme);
            for wanted in ["FILE", "welcome loop.mp4", "FITS", plays] {
                assert!(words.iter().any(|said| said == wanted), "{wanted} in {words:?}");
            }
            let mut picture = editing_picture("/media/cross.png", None);
            let tabs: Vec<&str> = tabs_for(&picture).into_iter().map(|(_, name)| name).collect();
            assert_eq!(tabs, ["Picture", "Box", "Animation"]);
            let words = words_drawn(&mut picture, &theme);
            assert!(
                words.iter().any(|said| said == "cross.png") && !words.iter().any(|said| said == plays),
                "{words:?}"
            );
        });
    }

    #[test]
    fn an_old_picture_or_video_shows_the_bin_name_or_the_kind() {
        use crate::i18n::{Language, with_language};
        with_language(Language::English, || {
            for (file, fallback) in [("ab83.png", "Picture"), ("ab83.mp4", "Video")] {
                let object: sp_model::Object = serde_json::from_value(serde_json::json!({
                    "id": sp_model::Uuid::nil(), "name": "Renamed object", "kind": "image", "file": file
                }))
                .unwrap();
                let ObjectKind::Image { file, file_name, fit, .. } = object.kind else { panic!("a picture or video") };
                assert!(file_name.is_none());
                assert_eq!(fit, sp_model::ImageFit::Fit);
                assert_eq!(shown_file_name(&file, file_name.as_deref(), &[]), fallback);
                let item = MediaItem::new("From the bin".to_owned(), file.clone().into());
                assert_eq!(shown_file_name(&file, file_name.as_deref(), &[item]), "From the bin");
            }
        });
    }

    #[test]
    fn clicking_the_file_name_asks_to_replace_that_object() {
        let mut state = editing_picture("Sunday Morning.png", None);
        let draft = state.editing.as_ref().unwrap();
        let target = (draft.serial, draft.selected.unwrap());
        click_words(&mut state, &Theme::builtin(), "Sunday Morning.png");
        assert_eq!(state.replace_picture_request, Some(target));
        assert!(!state.picture_request);
    }

    #[test]
    fn the_file_name_is_a_framed_button_with_the_pointing_hand_and_says_it_can_be_clicked() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                let mut state = editing_picture("Sunday Morning.png", None);
                let ctx = crate::studio::tests::styled();
                crate::quick_help::set_on(&ctx, true);
                let name = "Sunday Morning.png";
                let at = {
                    let found = words_placed(&mut state, &theme);
                    let (_, x, y) = found.iter().find(|(said, ..)| said == name).expect("the name is drawn");
                    pos2(*x as f32 + 4.0, *y as f32 + 4.0)
                };
                // It takes clicks, and under the pointer it shows the hand and its hint.
                let mut hand = None;
                let mut hint = false;
                for (step, events) in
                    [vec![], vec![egui::Event::PointerMoved(at)], vec![], vec![], vec![]].into_iter().enumerate()
                {
                    let raw = RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(PANEL_WIDTH, 900.0))),
                        events,
                        time: Some(1.0 + step as f64),
                        ..RawInput::default()
                    };
                    let output = ctx.run_ui(raw, |ui| {
                        egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
                            inspector(ui, &mut state, &theme, &[]);
                        });
                    });
                    hand = Some(output.platform_output.cursor_icon);
                    hint |= output
                        .shapes
                        .iter()
                        .any(|clipped| shape_has_words(&clipped.shape, t("inspector.row.file.hint", "")));
                    output.drop_without_applying_deltas();
                }
                assert_eq!(hand, Some(egui::CursorIcon::PointingHand), "{language:?}");
                assert!(hint, "{language:?}: the hint shows on hover");
                let senses_click = ctx.viewport(|viewport| {
                    viewport.this_pass.widgets.layers().any(|(_, rects)| {
                        rects.iter().any(|widget| widget.sense.senses_click() && widget.rect.contains(at))
                    })
                });
                assert!(senses_click, "{language:?}");
            });
        }
    }

    /// True when the shape, or one in it, is text that holds `words`.
    fn shape_has_words(shape: &egui::Shape, words: &str) -> bool {
        match shape {
            egui::Shape::Text(text) => text.galley.text().contains(words),
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| shape_has_words(shape, words)),
            _ => false,
        }
    }

    #[test]
    fn long_file_names_are_elided_inside_the_row_in_all_languages() {
        fn drawn_name<'a>(shape: &'a egui::Shape, name: &str) -> Option<&'a egui::epaint::TextShape> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == name => Some(text),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| drawn_name(shape, name)),
                _ => None,
            }
        }
        let name = format!("{}.png", "Sunday morning — Велика неділя — ".repeat(6));
        let theme = Theme::builtin();
        for language in crate::i18n::Language::ALL {
            crate::i18n::with_language(language, || {
                let mut state = editing_picture(&name, None);
                let ctx = crate::studio::tests::styled();
                for _ in 0..2 {
                    let raw = RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(PANEL_WIDTH, 900.0))),
                        ..RawInput::default()
                    };
                    let output = ctx.run_ui(raw, |ui| {
                        egui::CentralPanel::default()
                            .frame(Frame::NONE)
                            .show(ui, |ui| inspector(ui, &mut state, &theme, &[]));
                    });
                    let text = output.shapes.iter().find_map(|clipped| drawn_name(&clipped.shape, &name));
                    let text = text.expect("the filename is drawn");
                    assert!(text.galley.elided, "{language:?}");
                    assert_eq!(text.galley.rows.len(), 1, "{language:?}");
                    assert!(text.pos.x + text.galley.size().x <= PANEL_WIDTH, "{language:?}");
                    output.drop_without_applying_deltas();
                }
            });
        }
    }

    #[test]
    fn a_picture_boxs_colour_is_behind_it_with_a_gradient_ramp_only_for_a_saved_gradient() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let has = |words: &[String], wanted: &str| words.iter().any(|said| said == wanted);
            let mut plain = editing_picture("cross.png", Some(None));
            let words = words_drawn(&mut plain, &theme);
            assert!(has(&words, "BEHIND") && !has(&words, "FILL"), "{words:?}");
            assert!(!has(&words, "GRADIENT") && !has(&words, "TO"), "{words:?}");
            // None, the eight colours and any colour.
            assert_eq!(row_keys(&mut plain, &theme, "BEHIND").len(), 10);
            // One saved with a gradient, by an older build: the ramp at the end of Behind opens
            // the one gradient form, as a shape's Fill and a text box's Behind do, so it can be
            // changed or taken off. No rows of its own.
            let saved = sp_model::Gradient { kind: sp_model::GradientKind::Linear, ..Default::default() };
            let mut with = editing_picture("cross.png", Some(Some(saved.clone())));
            let words = words_drawn(&mut with, &theme);
            assert!(has(&words, "BEHIND") && !has(&words, "GRADIENT") && !has(&words, "TO"), "{words:?}");
            assert_eq!(row_keys(&mut with, &theme, "BEHIND").len(), 11);
            let words = words_drawn(&mut with_panel(with, Panel::BehindGradient), &theme);
            for wanted in ["GRADIENT", "KIND", "ANGLE", "TO", "Linear Gradient"] {
                assert!(has(&words, wanted), "{wanted} in {words:?}");
            }
            // Its Box tab has no row for the colour, nor has a text box's: a text box's is the
            // Text tab's Behind.
            for mut state in
                [editing_picture("cross.png", Some(Some(saved.clone()))), editing_text(InspectorTab::Own, false, false)]
            {
                state.inspector.tab = InspectorTab::Box;
                let words = words_drawn(&mut state, &theme);
                for gone in ["FILL", "BEHIND", "GRADIENT", "TO", "OUTLINE"] {
                    assert!(!has(&words, gone), "{gone} in {words:?}");
                }
            }
            let words = words_drawn(&mut editing_text(InspectorTab::Own, false, false), &theme);
            assert!(has(&words, "BEHIND") && !has(&words, "FILL"), "{words:?}");
        });
    }

    #[test]
    fn a_change_made_with_several_picked_goes_to_every_one() {
        let theme = Theme::builtin();
        let mut state = editing_shape(InspectorTab::Own, false);
        let draft = state.editing.as_mut().expect("editing");
        let first = draft.selected.expect("the star");
        draft.add_shape(sp_model::Shape::Ellipse);
        let second = draft.selected.expect("the ellipse");
        draft.select_only(Some(first));
        draft.toggle_selected(second);
        let before = draft.selected_object().cloned().expect("picked");
        // The Shape menu's change, and a build chosen on Animation.
        if let Some(object) = draft.selected_object_mut() {
            object.kind = ObjectKind::Shape { shape: sp_model::Shape::Triangle, corner: None };
            object.build_in = Some(sp_model::Build::of(sp_model::BuildEffect::Zoom));
        }
        draft.share_change(&theme, &before, &crate::editor::Chosen::default());
        for object in draft.slide.objects.iter().filter(|object| [first, second].contains(&object.id)) {
            assert!(
                matches!(object.kind, ObjectKind::Shape { shape: sp_model::Shape::Triangle, .. }),
                "{:?}",
                object.kind
            );
            assert_eq!(object.build_in.map(|build| build.effect), Some(sp_model::BuildEffect::Zoom));
        }
        // With a shape among them, the Box tab has no Fill or Outline: they are the shape's own.
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let words = words_drawn(&mut editing_shape(InspectorTab::Box, true), &theme);
            assert!(!words.iter().any(|said| said == "FILL" || said == "OUTLINE"), "{words:?}");
        });
    }

    /// Every control the inspector draws for `state` that takes a click, in a column as wide as
    /// the window's.
    fn keys_drawn(state: &mut HomeState, theme: &Theme) -> Vec<Rect> {
        let ctx = crate::studio::tests::styled();
        let mut keys = Vec::new();
        for _ in 0..3 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(PANEL_WIDTH, 2400.0))),
                ..RawInput::default()
            };
            ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
                    inspector(ui, state, theme, &[]);
                    keys.clear();
                    ui.ctx().viewport(|viewport| {
                        for (_, rects) in viewport.this_pass.widgets.layers() {
                            keys.extend(rects.iter().filter(|widget| widget.sense.senses_click()).map(|w| w.rect));
                        }
                    });
                });
            })
            .drop_without_applying_deltas();
        }
        keys
    }

    /// The six keys that line an object up, as the Box tab drew them: the one line that holds
    /// six keys of the design's width.
    fn line_up_keys(state: &mut HomeState, theme: &Theme) -> Vec<Rect> {
        let keys = keys_drawn(state, theme);
        let wide = |key: &&Rect| (key.width() - KEY_WIDE).abs() < 0.01 && (key.height() - KEY).abs() < 0.01;
        let mut lines: Vec<f32> = keys.iter().filter(wide).map(|key| key.min.y).collect();
        lines.sort_by(f32::total_cmp);
        lines.dedup();
        let six = lines.into_iter().find(|line| keys.iter().filter(wide).filter(|key| key.min.y == *line).count() == 6);
        let line = six.expect("a line of six keys");
        let mut row: Vec<Rect> = keys.iter().filter(wide).filter(|key| key.min.y == line).copied().collect();
        row.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
        row
    }

    #[test]
    fn the_keys_that_line_an_object_up_are_the_designs_width_in_every_language() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                let row = line_up_keys(&mut editing_text(InspectorTab::Box, false, false), &theme);
                assert_eq!(row.len(), 6, "{language:?}");
                // Inside the column, none over the next, and all as wide as the design has them.
                assert!(row.last().is_some_and(|last| last.max.x <= PANEL_WIDTH + 0.1), "{language:?}: {row:?}");
                for pair in row.windows(2) {
                    assert!(pair[1].min.x >= pair[0].max.x + 1.0 - 0.01, "{language:?}: {pair:?}");
                }
            });
        }
    }

    #[test]
    fn a_picture_boxs_gradient_set_to_none_moves_no_swatch() {
        let theme = Theme::builtin();
        let saved = sp_model::Gradient { kind: sp_model::GradientKind::Linear, ..Default::default() };
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                let behind = t("inspector.row.behind", "Behind").to_uppercase();
                let mut state = editing_picture("cross.png", Some(Some(saved.clone())));
                let with = row_keys(&mut state, &theme, &behind);
                // Gradient set to its plain colour, as its menu does, with the box still picked.
                if let Some(object) = state.editing.as_mut().and_then(|draft| draft.selected_object_mut()) {
                    object.gradient = None;
                }
                // The ramp stays, and every swatch is where it was.
                assert_eq!(row_keys(&mut state, &theme, &behind), with, "{language:?}");
                assert_eq!(with.len(), 11, "{language:?}: with its ramp");
                // Picked again later, a box with no gradient has no ramp.
                let mut fresh = editing_picture("cross.png", Some(None));
                assert_eq!(row_keys(&mut fresh, &theme, &behind).len(), 10, "{language:?}");
            });
        }
    }

    /// `state` with one of the inspector's panels open, as its key opens it.
    fn with_panel(mut state: HomeState, panel: Panel) -> HomeState {
        let picked = state.editing.as_ref().map(|draft| draft.selection()).unwrap_or_default();
        state.inspector.panel_for = (state.inspector.tab, picked);
        state.inspector.panel = Some(panel);
        state
    }

    /// The controls that take a click on the row captioned `caption` (as drawn, in capitals),
    /// left to right.
    fn row_keys(state: &mut HomeState, theme: &Theme, caption: &str) -> Vec<Rect> {
        let words = words_placed(state, theme);
        let (_, across, down) = words.iter().find(|(said, ..)| said == caption).unwrap_or_else(|| panic!("{caption}"));
        let (edge, middle) = (*across as f32 + 20.0, *down as f32 + 6.0);
        let on_row = |key: &Rect| key.min.x > edge && key.min.y - 1.0 <= middle && middle <= key.max.y + 1.0;
        let mut keys: Vec<Rect> = keys_drawn(state, theme).into_iter().filter(on_row).collect();
        keys.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
        keys.dedup();
        keys
    }

    /// Clicks at `at` in the inspector drawn for `state` in `ctx`, and draws a frame after.
    fn click_point(ctx: &egui::Context, time: &mut f64, state: &mut HomeState, theme: &Theme, at: egui::Pos2) {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame_with((ctx, time), state, theme, vec![], "");
        for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
            frame_with((ctx, time), state, theme, events, "");
        }
    }

    /// With several boxes picked, the panel shows the first one's settings: a click on the key
    /// that is lit, or on the choice a list shows, still sets the others.
    #[test]
    fn a_click_on_what_the_first_box_has_already_sets_the_others() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let theme = Theme::builtin();
            let mut state = editing_text(InspectorTab::Own, false, false);
            let draft = state.editing.as_mut().expect("editing");
            let first = draft.selected.expect("the song's words");
            draft.add_text();
            let second = draft.selected.expect("added");
            if let Some(ObjectKind::Text { style, .. }) = draft.selected_object_mut().map(|object| &mut object.kind) {
                (style.align, style.valign) = (Some(TextAlign::Left), Some(VAlign::Top));
                style.scaling = Some(Scaling::None);
            }
            draft.select_only(Some(first));
            draft.toggle_selected(second);
            let look = |state: &HomeState, id: sp_model::Uuid| {
                let slide = &state.editing.as_ref().expect("editing").slide;
                let object = slide.objects.iter().find(|object| object.id == id).expect("there");
                let look = theme.text_style_on(slide, object.role.as_ref(), object.text_style().expect("words"));
                let look = look.expect("a look");
                (look.align, look.valign, look.scaling)
            };
            let had = (TextAlign::Center, VAlign::Middle, Scaling::TextDown);
            assert_eq!(look(&state, first), had);
            assert_eq!(look(&state, second), (TextAlign::Left, VAlign::Top, Scaling::None));
            // The seven keys of the Align row, from the left: four across, three down.
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            frame_with((&ctx, &mut time), &mut state, &theme, vec![], "ALIGN");
            let row = frame_with((&ctx, &mut time), &mut state, &theme, vec![], "ALIGN").expect("the Align row");
            let mut keys = keys_drawn(&mut state, &theme);
            keys.retain(|key| (key.height() - KEY).abs() < 0.01 && key.y_range().contains(row.y));
            keys.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
            assert_eq!(keys.len(), 7, "{keys:?}");
            click_point(&ctx, &mut time, &mut state, &theme, keys[1].center());
            assert_eq!(look(&state, second), (TextAlign::Center, VAlign::Top, Scaling::None));
            assert!(std::mem::take(&mut state.inspector.new_step), "a step of its own for Undo");
            click_point(&ctx, &mut time, &mut state, &theme, keys[5].center());
            assert!(std::mem::take(&mut state.inspector.new_step), "and Middle another");
            assert_eq!(look(&state, second), (TextAlign::Center, VAlign::Middle, Scaling::None));
            // The list opens, and the choice it shows is chosen again.
            click_in(&ctx, &mut time, &mut state, &theme, "Text down");
            assert_eq!(look(&state, second).2, Scaling::None, "opening the list chooses nothing");
            assert!(!state.inspector.new_step);
            click_in(&ctx, &mut time, &mut state, &theme, "Text down");
            assert!(state.inspector.new_step, "nor is a choice from a list one step with another");
            assert_eq!(look(&state, second), had);
            assert_eq!(look(&state, first), had, "the first is as it was");
        });
    }

    #[test]
    fn start_when_the_slide_is_shown_is_the_slides_own_start_action_for_the_boxs_timer() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            use sp_model::{ClearWhat, ShowAction, TextLink, TimerDo};
            let theme = Theme::builtin();
            // The switch, by the words beside it (a click on them switches it too).
            let label = "When the slide is shown";
            let mut state = editing_text(InspectorTab::Own, false, false);
            let (timer, second) =
                (crate::timers::Timer::new("Countdown".to_owned()), crate::timers::Timer::new("Sermon".to_owned()));
            let (id, other) = (timer.id, second.id);
            state.timers.extend([timer, second]);
            // A box with its own words has no such switch.
            assert!(
                frame_with((&crate::studio::tests::styled(), &mut 0.0), &mut state, &theme, vec![], label).is_none()
            );
            let draft = state.editing.as_mut().unwrap();
            draft.selected_object_mut().unwrap().link =
                Some(TextLink::Timer { id: Some(id), format: TimerFormat::Automatic });
            // What the slide did already stays, in its order, whatever the switch does.
            let had = vec![ShowAction::Clear { what: ClearWhat::Media }, ShowAction::Timer { id, act: TimerDo::Reset }];
            draft.slide.actions.clone_from(&had);
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            let actions = |state: &HomeState| state.editing.as_ref().unwrap().slide.actions.clone();
            // The switch, by its words.
            let switch = |state: &mut HomeState, ctx: &egui::Context, time: &mut f64| {
                word_rects_in(ctx, time, state, &theme)
                    .into_iter()
                    .find(|(words, _)| words == label)
                    .expect("the switch's words")
                    .1
            };
            // It has a row of its own, named, under the Format row, whose list has the row's
            // whole width again.
            let row_of = |state: &mut HomeState, ctx: &egui::Context, time: &mut f64, caption: &str| {
                word_rects_in(ctx, time, state, &theme)
                    .into_iter()
                    .find(|(words, _)| words == caption)
                    .unwrap_or_else(|| panic!("the {caption} row"))
                    .1
            };
            let format_row = row_of(&mut state, &ctx, &mut time, "FORMAT");
            let own_row = row_of(&mut state, &ctx, &mut time, "AUTO-START");
            let words = switch(&mut state, &ctx, &mut time);
            assert!(own_row.min.y >= format_row.max.y, "under the Format row: {own_row:?} {format_row:?}");
            assert!((words.center().y - own_row.center().y).abs() < 6.0, "the switch is on the row named for it");
            assert!(words.min.x > own_row.max.x + 34.0, "the switch has its room between the name and its words");
            let switch = |state: &mut HomeState, ctx: &egui::Context, time: &mut f64| switch(state, ctx, time).center();
            let at = switch(&mut state, &ctx, &mut time);
            click_point(&ctx, &mut time, &mut state, &theme, at);
            let start = ShowAction::Timer { id, act: TimerDo::Start };
            assert_eq!(actions(&state), [had.clone(), vec![start.clone()]].concat(), "on: exactly the Start is added");
            assert!(state.inspector.new_step, "a step of its own for Undo");
            // Shown for another timer, the switch is off: it says what the slide does, and keeps nothing.
            let draft = state.editing.as_mut().unwrap();
            draft.selected_object_mut().unwrap().link =
                Some(TextLink::Timer { id: Some(other), format: TimerFormat::Automatic });
            let at = switch(&mut state, &ctx, &mut time);
            click_point(&ctx, &mut time, &mut state, &theme, at);
            let start_other = ShowAction::Timer { id: other, act: TimerDo::Start };
            assert_eq!(actions(&state), [had.clone(), vec![start.clone(), start_other]].concat());
            click_point(&ctx, &mut time, &mut state, &theme, at);
            assert_eq!(actions(&state), [had.clone(), vec![start]].concat(), "off: exactly that Start is taken off");
            let draft = state.editing.as_mut().unwrap();
            draft.selected_object_mut().unwrap().link =
                Some(TextLink::Timer { id: Some(id), format: TimerFormat::Automatic });
            let at = switch(&mut state, &ctx, &mut time);
            click_point(&ctx, &mut time, &mut state, &theme, at);
            assert_eq!(actions(&state), had, "and the first timer's");
            // A prop's box that shows a timer has no such switch: a prop is no slide of a song.
            state.editing.as_mut().unwrap().at.presentation = crate::props::PROP_SLOT;
            assert!(frame_with((&ctx, &mut time), &mut state, &theme, vec![], label).is_none());
        });
    }

    /// Every piece of words one frame of the inspector draws for `state` in `ctx`, with its room.
    fn word_rects_in(ctx: &egui::Context, time: &mut f64, state: &mut HomeState, theme: &Theme) -> Vec<(String, Rect)> {
        fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => {
                    into.push((text.galley.text().to_owned(), Rect::from_min_size(text.pos, text.galley.size())))
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let mut words = Vec::new();
        for _ in 0..2 {
            *time += 0.1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(PANEL_WIDTH, 2400.0))),
                time: Some(*time),
                ..RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| inspector(ui, state, theme, &[]));
            });
            words.clear();
            output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut words));
            output.drop_without_applying_deltas();
        }
        words
    }

    #[test]
    fn a_panel_opens_over_the_rows_and_moves_none_in_any_language() {
        let theme = Theme::builtin();
        let panels = [
            Panel::TextGradient,
            Panel::TextOutline,
            Panel::TextShadow,
            Panel::Spacing,
            Panel::Lines,
            Panel::BehindGradient,
        ];
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                for select in [false, true] {
                    let closed = words_placed(&mut editing_text(InspectorTab::Own, false, select), &theme);
                    for panel in panels {
                        let mut state = with_panel(editing_text(InspectorTab::Own, false, select), panel);
                        let open = words_placed(&mut state, &theme);
                        // Every word of the tab is where it was, under the panel or beside it.
                        for placed in &closed {
                            assert!(open.contains(placed), "{language:?} {panel:?}: {placed:?} moved");
                        }
                        assert!(open.len() > closed.len(), "{language:?} {panel:?}: the panel has rows of its own");
                        assert_eq!(state.inspector.panel, Some(panel), "{language:?}: it stays open while it is used");
                        // And the panel, with all in it, is inside the column.
                        for key in keys_drawn(&mut state, &theme) {
                            assert!(
                                key.max.x <= PANEL_WIDTH + 0.5,
                                "{language:?} {panel:?}: {key:?} is past the column"
                            );
                        }
                    }
                }
            });
        }
    }

    #[test]
    fn a_panel_closes_with_its_key_a_click_outside_or_another_pick() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            let mut state = editing_text(InspectorTab::Own, false, false);
            // The dots at the end of the Words row open Lines; again, they close it.
            let dots = *row_keys(&mut state, &theme, "WORDS").last().expect("the row's keys");
            click_point(&ctx, &mut time, &mut state, &theme, dots.center());
            assert_eq!(state.inspector.panel, Some(Panel::Lines));
            click_point(&ctx, &mut time, &mut state, &theme, dots.center());
            assert_eq!(state.inspector.panel, None, "its key again closes it");
            // Open again: a menu in it is used without closing it; a click outside it closes it.
            click_point(&ctx, &mut time, &mut state, &theme, dots.center());
            click_in(&ctx, &mut time, &mut state, &theme, "None");
            click_in(&ctx, &mut time, &mut state, &theme, "Bullets");
            assert_eq!(state.inspector.panel, Some(Panel::Lines), "choosing from its menu leaves it open");
            click_in(&ctx, &mut time, &mut state, &theme, "FONT");
            assert_eq!(state.inspector.panel, None, "a click outside closes it");
            // Another tab, or another box picked, closes one too.
            let mut state = with_panel(editing_text(InspectorTab::Own, false, false), Panel::Spacing);
            state.inspector.tab = InspectorTab::Box;
            words_placed(&mut state, &theme);
            assert_eq!(state.inspector.panel, None, "another tab closes it");
        });
    }

    #[test]
    fn the_text_tabs_behind_row_sets_the_boxs_own_fill_and_its_ramp_the_gradient() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            let mut state = editing_text(InspectorTab::Own, false, false);
            let picked = |state: &HomeState| {
                state.editing.as_ref().and_then(|draft| draft.selected_object().cloned()).expect("a box picked")
            };
            let before = picked(&state);
            assert_eq!((before.fill, before.gradient), (None, None));
            // None, the eight colours, any colour, and last the ramp.
            let keys = row_keys(&mut state, &theme, "BEHIND");
            assert_eq!(keys.len(), 11, "{keys:?}");
            // White: the box's own fill, part see-through as a new fill is. The words' look,
            // with the band behind their lines, is not touched.
            click_point(&ctx, &mut time, &mut state, &theme, keys[1].center());
            let filled = picked(&state);
            assert_eq!(filled.fill, Some(Rgba { r: 255, g: 255, b: 255, a: 160 }));
            assert_eq!(filled.gradient, None);
            assert_eq!(filled.kind, before.kind, "the text's own look is as it was");
            // The ramp opens the gradient's panel; a kind chosen there is the box's gradient.
            click_point(&ctx, &mut time, &mut state, &theme, keys[10].center());
            assert_eq!(state.inspector.panel, Some(Panel::BehindGradient));
            click_in(&ctx, &mut time, &mut state, &theme, "Color");
            click_in(&ctx, &mut time, &mut state, &theme, "Linear Gradient");
            let ramped = picked(&state);
            assert_eq!(ramped.gradient.map(|gradient| gradient.kind), Some(sp_model::GradientKind::Linear));
            assert_eq!(ramped.fill, filled.fill);
            assert_eq!(state.inspector.panel, Some(Panel::BehindGradient), "the panel stays open");
        });
    }

    /// One form for a gradient everywhere: a shape's Fill ends with the same ramp as a text
    /// box's Behind and the words' Colour, and it opens the same panel (Kind, Angle, To), not
    /// rows of its own.
    #[test]
    fn a_shapes_fill_ends_with_the_ramp_to_the_one_gradient_panel() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            let mut state = editing_shape(InspectorTab::Own, false);
            let captions = captions_drawn(&mut state, &theme);
            assert!(captions.iter().any(|caption| caption == "FILL"), "{captions:?}");
            for gone in ["GRADIENT", "TO"] {
                assert!(!captions.iter().any(|caption| caption == gone), "{gone} in {captions:?}");
            }
            let before = state.editing.as_ref().and_then(|draft| draft.selected_object().cloned()).expect("picked");
            assert!(before.fill.is_some() && before.gradient.is_none(), "{before:?}");
            // None, the eight colours, any colour, and last the ramp.
            let keys = row_keys(&mut state, &theme, "FILL");
            assert_eq!(keys.len(), 11, "{keys:?}");
            click_point(&ctx, &mut time, &mut state, &theme, keys[10].center());
            assert_eq!(state.inspector.panel, Some(Panel::BehindGradient));
            let words = words_drawn(&mut state, &theme);
            for wanted in ["GRADIENT", "KIND", "ANGLE", "TO"] {
                assert!(words.iter().any(|said| said == wanted), "{wanted} in {words:?}");
            }
            // Opening it moves no row of the tab.
            let placed = |state: &mut HomeState, caption: &str| {
                words_placed(state, &theme).into_iter().find(|(said, ..)| said == caption).expect("drawn")
            };
            for caption in ["SHAPE", "FILL"] {
                let closed = placed(&mut editing_shape(InspectorTab::Own, false), caption);
                assert_eq!(placed(&mut state, caption), closed);
            }
            click_in(&ctx, &mut time, &mut state, &theme, "Color");
            click_in(&ctx, &mut time, &mut state, &theme, "Linear Gradient");
            let after = state.editing.as_ref().and_then(|draft| draft.selected_object().cloned()).expect("picked");
            assert_eq!(after.gradient.map(|gradient| gradient.kind), Some(sp_model::GradientKind::Linear));
            assert_eq!(after.fill, before.fill);
        });
    }

    /// Types `typed` into the number field at `at` in the inspector drawn for `state` in `ctx`,
    /// as a click on it, the keys and Return do.
    fn type_into(
        ctx: &egui::Context,
        time: &mut f64,
        state: &mut HomeState,
        theme: &Theme,
        at: egui::Pos2,
        typed: &str,
    ) {
        click_point(ctx, time, state, theme, at);
        frame_with((ctx, time), state, theme, vec![egui::Event::Text(typed.to_owned())], "");
        frame_with((ctx, time), state, theme, vec![crate::studio::tests::key(egui::Key::Enter)], "");
        frame_with((ctx, time), state, theme, vec![], "");
    }

    /// A place typed in the Box tab stays a number a saved file can hold: `inf`, `nan` and one too
    /// large become the furthest it takes, and any other is kept as typed.
    #[test]
    fn a_place_typed_in_the_box_tab_is_never_more_than_a_file_can_hold() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            for (typed, kept) in [
                ("150", 150.0),
                ("-40", -40.0),
                ("inf", FARTHEST),
                ("-inf", -FARTHEST),
                ("nan", FARTHEST),
                ("1e39", FARTHEST),
            ] {
                for which in [0, 1] {
                    let mut state = editing_text(InspectorTab::Box, false, false);
                    let field = row_keys(&mut state, &theme, "PLACE")[which];
                    let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
                    type_into(&ctx, &mut time, &mut state, &theme, field.center(), typed);
                    let draft = state.editing.as_ref().expect("editing");
                    let frame = draft.selected_object().and_then(|object| object.frame).expect("a place of its own");
                    assert_eq!([frame.x, frame.y][which], kept, "{typed} in box {which}");
                }
            }
        });
    }

    /// A shadow's angle and a gradient's take the same range, 0° to 359° (360° is 0° again);
    /// an angle saved outside it by an earlier version is kept as it is until it is changed.
    #[test]
    fn a_shadows_angle_and_a_gradients_take_the_same_range() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let shadow = |state: &HomeState| {
                state.editing.as_ref().and_then(|draft| draft.selected_object()).and_then(|object| object.shadow)
            };
            // The Box tab's shadow, its panel open, as an earlier version could save it: 360°.
            let mut state = editing_text(InspectorTab::Box, false, false);
            if let Some(object) = state.editing.as_mut().and_then(|draft| draft.selected_object_mut()) {
                object.shadow = Some(sp_model::Shadow { angle: 360.0, ..BOX_SHADOW });
            }
            let mut state = with_panel(state, Panel::BoxShadow);
            let words = words_placed(&mut state, &theme);
            assert!(words.iter().any(|(said, ..)| said == "360"), "{words:?}");
            assert_eq!(shadow(&state).map(|look| look.angle), Some(360.0), "drawing changes nothing");
            // Typed, 360 is the most it takes, as a gradient's angle.
            let (_, x, y) = words.iter().find(|(said, ..)| said == "ANGLE").cloned().expect("the shadow's Angle");
            let field = keys_drawn(&mut state, &theme)
                .into_iter()
                .filter(|key| key.min.y > y as f32 && (key.min.x - x as f32).abs() < 4.0)
                .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
                .expect("the Angle field");
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            type_into(&ctx, &mut time, &mut state, &theme, field.center(), "360");
            assert_eq!(shadow(&state).map(|look| look.angle), Some(ANGLE_MOST));
            let mut shape = with_panel(editing_shape(InspectorTab::Own, false), Panel::BehindGradient);
            if let Some(object) = shape.editing.as_mut().and_then(|draft| draft.selected_object_mut()) {
                object.gradient =
                    Some(sp_model::Gradient { kind: sp_model::GradientKind::Linear, ..Default::default() });
            }
            let field = row_keys(&mut shape, &theme, "ANGLE")[0];
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            type_into(&ctx, &mut time, &mut shape, &theme, field.center(), "360");
            let gradient =
                shape.editing.as_ref().and_then(|draft| draft.selected_object()).and_then(|o| o.gradient.clone());
            assert_eq!(gradient.map(|gradient| gradient.angle), Some(ANGLE_MOST));
        });
    }

    /// The colour of the words the inspector's colour row is about, as it shows them: the picked
    /// words' (their first character's), or the whole box's.
    fn text_colour(state: &HomeState, theme: &Theme) -> Rgba {
        let draft = state.editing.as_ref().expect("editing");
        let object = draft.selected_object().expect("a box picked");
        let ObjectKind::Text { text, style, spans, .. } = &object.kind else { panic!("text") };
        let base =
            theme.template_for(&draft.slide).and_then(|t| t.text_style(object.role.as_ref(), &TextStyle::default()));
        let box_look = style.over(&base.expect("a theme look"));
        let (from, to) = match draft.selected_words() {
            Some((_, from, to)) => (from, to),
            None => (0, text.chars().count()),
        };
        let (look, mix) = sp_model::look_of_range(spans, from, to, &box_look);
        assert!(!mix.fill, "every one of the words has that colour");
        look.fill
    }

    /// A colour for a box or for one word of it leaves its lines their marks, sides and room; a side
    /// chosen for the box is each line's, also the one the box shows already.
    #[test]
    fn a_colour_leaves_the_lines_their_looks_and_a_side_is_for_them_all() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            for select in [false, true] {
                let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
                let mut state = editing_text(InspectorTab::Own, false, select);
                let draft = state.editing.as_mut().expect("editing");
                draft.typing_range = select.then_some((0, 2));
                let object = draft.selected_object_mut().expect("the words");
                let own = crate::editor::tests::with_looks_of_lines(&theme, object);
                let now = |state: &HomeState| {
                    let object = state.editing.as_ref().and_then(|draft| draft.selected_object()).expect("the words");
                    object.paragraphs().to_vec()
                };
                let before = text_colour(&state, &theme);
                let keys = row_keys(&mut state, &theme, "COLOUR");
                click_point(&ctx, &mut time, &mut state, &theme, keys[4].center());
                assert_ne!(text_colour(&state, &theme), before, "words {select}");
                assert_eq!(now(&state), own, "words {select}");
                // The seven keys of the Align row: the second is the middle, which the box has.
                let keys: Vec<Rect> = row_keys(&mut state, &theme, "ALIGN");
                click_point(&ctx, &mut time, &mut state, &theme, keys[1].center());
                let sides: Vec<_> = now(&state).iter().map(|own| own.align).collect();
                assert_eq!(sides, [None, None], "words {select}");
                assert!(now(&state).iter().all(|own| own.list.is_some() && own.indent.is_some()));
                // The height between lines, looked at and left, and then entered as it is.
                let shown =
                    format!("{:.2}", theme.templates[0].style_for(&sp_model::Role::primary()).unwrap().line_height);
                let words = words_placed(&mut state, &theme);
                let (_, x, y) = words.iter().find(|(said, ..)| *said == shown).expect("the box's line height");
                click_point(&ctx, &mut time, &mut state, &theme, pos2(*x as f32 + 4.0, *y as f32 + 4.0));
                assert!(now(&state).iter().all(|own| own.line_height == Some(1.5)), "words {select}");
                let enter = vec![crate::studio::tests::key(egui::Key::Enter)];
                frame_with((&ctx, &mut time), &mut state, &theme, enter, "");
                let lines: Vec<_> = now(&state).iter().map(|own| (own.line_height, own.before)).collect();
                assert_eq!(lines, [(None, Some(12.0)); 2], "words {select}");
            }
        });
    }

    #[test]
    fn choosing_white_black_or_any_swatch_sets_exactly_that_text_colour() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            for template_colour in [None, Some(Rgba { r: 200, g: 30, b: 30, a: 255 })] {
                for (with_spans, select) in [(false, false), (true, false), (false, true), (true, true)] {
                    let mut theme = theme.clone();
                    if let Some(colour) = template_colour {
                        for template in &mut theme.templates {
                            for style in &mut template.boxes {
                                style.fill = colour;
                            }
                        }
                    }
                    let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
                    let mut state = editing_text(InspectorTab::Own, with_spans, select);
                    // Several swatches in a row, white and black among them, and white again.
                    for place in [0, 3, 0, 1, 4, 0, 5, 1, 0] {
                        let keys = row_keys(&mut state, &theme, "COLOUR");
                        click_point(&ctx, &mut time, &mut state, &theme, keys[place].center());
                        let [r, g, b] = ROW_SWATCHES[place];
                        let drawn = text_colour(&state, &theme);
                        let what =
                            format!("swatch {place}, template {template_colour:?}, spans {with_spans}, words {select}");
                        assert_eq!([drawn.r, drawn.g, drawn.b], [r, g, b], "{what}");
                    }
                }
            }
        });
    }

    /// The captions of the rows the inspector draws for `state`, top to bottom.
    fn captions_drawn(state: &mut HomeState, theme: &Theme) -> Vec<String> {
        let caption = |words: &str| words.chars().any(char::is_alphabetic) && words == words.to_uppercase();
        let mut rows: Vec<(i32, String)> = words_placed(state, theme)
            .into_iter()
            .filter(|(words, across, _)| *across == 0 && caption(words))
            .map(|(words, _, down)| (down, words))
            .collect();
        rows.sort();
        rows.into_iter().map(|(_, words)| words).collect()
    }

    #[test]
    fn the_box_tab_has_the_same_seven_rows_for_every_kind() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let seven = ["PLACE", "ALIGN", "ROTATE", "OPACITY", "EFFECTS", "ORDER", "OBJECT"];
            let boxed = |mut state: HomeState| {
                state.inspector.tab = InspectorTab::Box;
                state
            };
            for (what, mut state, outline) in [
                ("text", boxed(editing_text(InspectorTab::Own, false, false)), true),
                ("picture", boxed(editing_picture("cross.png", None)), true),
                ("video", boxed(editing_picture("clip.mp4", None)), true),
                // A shape's outline is on its own tab: Effects has Shadow alone.
                ("shape", boxed(editing_shape(InspectorTab::Own, false)), false),
                ("a shape and a text box", boxed(editing_shape(InspectorTab::Own, true)), false),
            ] {
                let rows = captions_drawn(&mut state, &theme);
                let rows: Vec<&str> = rows.iter().map(String::as_str).filter(|row| !row.contains("OBJECTS")).collect();
                assert_eq!(rows, seven, "{what}");
                let words = words_drawn(&mut state, &theme);
                assert!(words.iter().any(|said| said == "Shadow"), "{what}: {words:?}");
                assert_eq!(words.iter().any(|said| said == "Outline"), outline, "{what}: {words:?}");
            }
        });
        // Opening Outline's or Shadow's panel moves none of them, in any language.
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                let closed = words_placed(&mut editing_text(InspectorTab::Box, false, false), &theme);
                for panel in [Panel::BoxOutline, Panel::BoxShadow] {
                    let mut state = with_panel(editing_text(InspectorTab::Box, false, false), panel);
                    let open = words_placed(&mut state, &theme);
                    for placed in &closed {
                        assert!(open.contains(placed), "{language:?} {panel:?}: {placed:?} moved");
                    }
                    assert!(open.len() > closed.len(), "{language:?} {panel:?}: the panel has rows of its own");
                    for key in keys_drawn(&mut state, &theme) {
                        assert!(key.max.x <= PANEL_WIDTH + 0.5, "{language:?} {panel:?}: {key:?} is past the column");
                    }
                }
            });
        }
    }

    #[test]
    fn the_box_tabs_outline_switches_a_line_on_at_four_points_and_off() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            let mut state = editing_text(InspectorTab::Box, false, false);
            let stroke = |state: &HomeState| {
                state.editing.as_ref().and_then(|draft| draft.selected_object()).and_then(|object| object.stroke)
            };
            assert_eq!(stroke(&state), None);
            click_in(&ctx, &mut time, &mut state, &theme, "Outline");
            assert_eq!(stroke(&state), Some(sp_model::StrokeLook { width: 4.0, color: Rgba::WHITE }));
            click_in(&ctx, &mut time, &mut state, &theme, "Outline");
            assert_eq!(stroke(&state), None, "Outline again takes the line away");
            // The dots beside it open its panel: Width and Colour.
            let keys = row_keys(&mut state, &theme, "EFFECTS");
            click_point(&ctx, &mut time, &mut state, &theme, keys[1].center());
            assert_eq!(state.inspector.panel, Some(Panel::BoxOutline));
            let words = words_drawn(&mut state, &theme);
            assert!(words.iter().any(|said| said == "WIDTH") && words.iter().any(|said| said == "COLOUR"), "{words:?}");
        });
    }

    /// The owner, 8 December: "all settings should be consistent across all slide or theme or
    /// prop and so on". A shape's Outline, on its own tab, does what the Box tab's does: on at 4
    /// points, the same dots and panel, the same eight colours, and a colour chosen with no line
    /// draws one 4 points wide. Its row names it, so its switch says On or Off, not Outline again.
    #[test]
    fn a_shapes_outline_does_what_the_box_tabs_does_and_is_said_once() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let stroke = |state: &HomeState| {
                state.editing.as_ref().and_then(|draft| draft.selected_object()).and_then(|object| object.stroke)
            };
            for (what, mut state) in [
                ("shape", editing_shape(InspectorTab::Own, false)),
                ("box", editing_text(InspectorTab::Box, false, false)),
            ] {
                let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
                assert_eq!(stroke(&state), None, "{what}");
                // On the shape's tab the row's caption names it, and the switch says Off or On:
                // Outline is said once there. Its dots are where they were either way.
                let caption = if what == "shape" { "OUTLINE" } else { "EFFECTS" };
                let keys = row_keys(&mut state, &theme, caption);
                let said = |state: &mut HomeState, word: &str| {
                    words_drawn(state, &theme).iter().filter(|said| said.as_str() == word).count()
                };
                if what == "shape" {
                    assert_eq!((said(&mut state, "Outline"), said(&mut state, "Off")), (0, 1));
                }
                click_point(&ctx, &mut time, &mut state, &theme, keys[0].center());
                assert_eq!(stroke(&state), Some(sp_model::StrokeLook { width: 4.0, color: Rgba::WHITE }), "{what}");
                if what == "shape" {
                    assert_eq!((said(&mut state, "Outline"), said(&mut state, "On")), (0, 1));
                }
                let dots = row_keys(&mut state, &theme, caption)[1];
                assert!((dots.min.x - keys[1].min.x).abs() < 0.01, "{what}: the dots moved, {dots:?} from {keys:?}");
                click_point(&ctx, &mut time, &mut state, &theme, keys[0].center());
                assert_eq!(stroke(&state), None, "{what}: Outline again takes the line away");
                // The dots beside it open the one panel: Width, and Colour with the eight
                // colours and any colour.
                let dots = row_keys(&mut state, &theme, caption)[1];
                click_point(&ctx, &mut time, &mut state, &theme, dots.center());
                assert_eq!(state.inspector.panel, Some(Panel::BoxOutline), "{what}");
                let words = words_drawn(&mut state, &theme);
                for wanted in ["WIDTH", "COLOUR"] {
                    assert!(words.iter().any(|said| said == wanted), "{what}: {wanted} in {words:?}");
                }
                let colours = row_keys(&mut state, &theme, "COLOUR");
                assert_eq!(colours.len(), 9, "{what}: {colours:?}");
                // A colour chosen while there is no line draws one, 4 points wide.
                click_point(&ctx, &mut time, &mut state, &theme, colours[3].center());
                let [r, g, b] = ROW_SWATCHES[3];
                let drawn = sp_model::StrokeLook { width: 4.0, color: Rgba { r, g, b, a: 255 } };
                assert_eq!(stroke(&state), Some(drawn), "{what}");
            }
        });
    }

    /// Any colour clicked is the whole line's, also the first of those it ran through.
    #[test]
    fn a_line_colour_clicked_takes_the_lines_gradient_away() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            for swatch in [3, 4] {
                let mut state = editing_shape(InspectorTab::Own, false);
                let [r, g, b] = ROW_SWATCHES[3];
                let object = state.editing.as_mut().and_then(|draft| draft.selected_object_mut()).expect("a shape");
                object.stroke = Some(sp_model::StrokeLook { width: 4.0, color: Rgba { r, g, b, a: 255 } });
                let to = Rgba { r: 1, g: 2, b: 3, a: 255 };
                let gradient = sp_model::Gradient { kind: sp_model::GradientKind::Linear, to, ..Default::default() };
                object.set_line_look(sp_model::LineLook { gradient: Some(gradient), ..Default::default() });
                let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
                let runs = |state: &HomeState| {
                    let object = state.editing.as_ref().and_then(|draft| draft.selected_object()).expect("a shape");
                    object.line_look.is_some()
                };
                let dots = row_keys(&mut state, &theme, "OUTLINE")[1];
                click_point(&ctx, &mut time, &mut state, &theme, dots.center());
                assert!(runs(&state), "opened, it is as it was");
                let colours = row_keys(&mut state, &theme, "COLOUR");
                click_point(&ctx, &mut time, &mut state, &theme, colours[swatch].center());
                assert!(!runs(&state), "swatch {swatch}");
            }
        });
    }

    #[test]
    fn a_fill_saved_with_any_kind_of_box_is_kept_and_has_a_row_on_its_own_tab() {
        let theme = Theme::builtin();
        let fill = Rgba { r: 20, g: 40, b: 60, a: 200 };
        let gradient = sp_model::Gradient {
            kind: sp_model::GradientKind::Linear,
            to: Rgba { r: 1, g: 2, b: 3, a: 255 },
            angle: 30.0,
            ..Default::default()
        };
        crate::i18n::with_language(crate::i18n::Language::English, || {
            // Each with the ramp to its gradient at the end of the row.
            for (what, state, rows) in [
                ("text", editing_text(InspectorTab::Own, false, false), vec!["BEHIND"]),
                ("shape", editing_shape(InspectorTab::Own, false), vec!["FILL"]),
                ("picture", editing_picture("cross.png", None), vec!["BEHIND"]),
                ("video", editing_picture("clip.mp4", None), vec!["BEHIND"]),
            ] {
                // As a file written by an earlier version has it: the fill and its gradient on
                // the object, read back from the song's own form.
                let mut state = state;
                let draft = state.editing.as_mut().expect("editing");
                if let Some(object) = draft.selected_object_mut() {
                    object.fill = Some(fill);
                    object.gradient = Some(gradient.clone());
                }
                let written = serde_json::to_string(&draft.slide).expect("written");
                draft.slide = serde_json::from_str(&written).expect("read");
                let before = draft.selected_object().cloned().expect("picked");
                assert_eq!((before.fill, before.gradient.as_ref()), (Some(fill), Some(&gradient)), "{what}");
                // Every tab drawn: nothing is changed by drawing, and its own tab has the rows.
                for tab in [InspectorTab::Own, InspectorTab::Box, InspectorTab::Animation] {
                    state.inspector.tab = tab;
                    let captions = captions_drawn(&mut state, &theme);
                    if tab == InspectorTab::Own {
                        for row in &rows {
                            assert!(captions.iter().any(|caption| caption == row), "{what}: {row} in {captions:?}");
                            // None, the eight colours, any colour, and the ramp.
                            assert_eq!(row_keys(&mut state, &theme, row).len(), 11, "{what}");
                        }
                        // Its gradient's panel open: still nothing is changed by drawing.
                        let mut open = with_panel(std::mem::take(&mut state), Panel::BehindGradient);
                        let words = words_drawn(&mut open, &theme);
                        assert!(words.iter().any(|said| said == "Linear Gradient"), "{what}: {words:?}");
                        state = open;
                    }
                    let after = state.editing.as_ref().and_then(|draft| draft.selected_object().cloned());
                    assert_eq!(after.as_ref(), Some(&before), "{what} {tab:?}: drawing changes nothing");
                }
            }
        });
    }

    #[test]
    fn the_slide_panels_group_row_keeps_its_name_and_change_apart_inside_the_column_in_every_language() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                for name in ["Chorus", "A group with a name far too long for the row it is on"] {
                    let mut state = editing_text(InspectorTab::Own, false, false);
                    if let Some(draft) = state.editing.as_mut() {
                        draft.select_only(None);
                    }
                    state.edited_slide_group = Some((name.to_owned(), Rgba { r: 200, g: 80, b: 180, a: 255 }));
                    let words = word_rects(&mut state, &theme);
                    let change = t("inspector.slide.group.change", "Change\u{2026}");
                    let key = words.iter().find(|(said, _)| said == change).map(|(_, place)| *place);
                    let key = key.unwrap_or_else(|| panic!("{language:?}: {change} in {words:?}"));
                    // Change… ends inside the column, at its right; the name, cut short where
                    // it is long, ends before it.
                    assert!(key.max.x <= PANEL_WIDTH + 0.5, "{language:?}: {key:?}");
                    assert!(key.min.x > PANEL_WIDTH / 2.0, "{language:?}: Change… is at the row's right: {key:?}");
                    let said = words.iter().find(|(said, place)| {
                        said.starts_with(&name[..5]) && (place.center().y - key.center().y).abs() < 12.0
                    });
                    let (_, said) = said.unwrap_or_else(|| panic!("{language:?}: {name} in {words:?}"));
                    assert!(said.max.x <= key.min.x, "{language:?} {name}: {said:?} runs into {key:?}");
                    for control in keys_drawn(&mut state, &theme) {
                        assert!(control.max.x <= PANEL_WIDTH + 0.5, "{language:?}: {control:?} is past the column");
                    }
                }
            });
        }
    }

    #[test]
    fn no_control_reaches_past_the_inspectors_right_edge() {
        // In every language: a line of words that doesn't fit widens the whole panel past the
        // window's edge (German's longer note over the Text tab once did).
        let theme = Theme::builtin();
        for language in crate::i18n::Language::ALL {
            crate::i18n::with_language(language, || {
                for (tab, spans, select) in [
                    (InspectorTab::Own, false, false),
                    (InspectorTab::Own, true, false),
                    (InspectorTab::Own, true, true),
                    (InspectorTab::Box, false, false),
                    (InspectorTab::Animation, false, false),
                ] {
                    let mut state = editing_text(tab, spans, select);
                    let edge = PANEL_WIDTH;
                    let widest = widest(&mut state, &theme);
                    assert!(
                        widest <= edge + 0.1,
                        "{language:?} {tab:?} spans {spans} selected {select}: ends at {widest}, the edge is {edge}"
                    );
                }
            });
        }
    }

    /// Pair each painted value box with the text painted into it, using the galley's layout
    /// bounds so a letter's ascenders and descenders do not affect the measurement.
    fn assert_value_layout(ctx: &egui::Context, width: f32, state: &mut HomeState, theme: &Theme, case: &str) -> usize {
        fn flatten<'a>(shape: &'a egui::Shape, into: &mut Vec<&'a egui::Shape>) {
            if let egui::Shape::Vec(shapes) = shape {
                for shape in shapes {
                    flatten(shape, into);
                }
            } else {
                into.push(shape);
            }
        }

        let frame = || RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 1200.0))),
            ..RawInput::default()
        };
        let mut controls = Vec::new();
        let mut draw = |ui: &mut egui::Ui| {
            crate::studio::edit_column(ui, state, |ui, state| {
                inspector(ui, state, theme, &[]);
            });
            controls.clear();
            ui.ctx().viewport(|viewport| {
                for (_, widgets) in viewport.this_pass.widgets.layers() {
                    controls.extend(widgets.iter().filter(|w| w.sense.senses_click()).map(|w| w.rect));
                }
            });
        };
        // A floating panel sizes itself before it paints.
        ctx.run_ui(frame(), &mut draw).drop_without_applying_deltas();
        let output = ctx.run_ui(frame(), draw);
        // Name fields outside the object tabs use FIELD. The tab track shares WELL, so match
        // the painted frame to an individual control's rectangle as well as checking the fill.
        let value_box = |shape: &egui::Shape| match shape {
            egui::Shape::Rect(shape)
                if [WELL, CONTROL, FIELD].contains(&shape.fill)
                    && shape.rect.height() >= KEY - 0.5
                    && controls.contains(&shape.rect) =>
            {
                Some(shape.rect)
            }
            _ => None,
        };
        let mut shapes = Vec::new();
        for clipped in &output.shapes {
            flatten(&clipped.shape, &mut shapes);
        }
        let mut count = 0;
        for (index, shape) in shapes.iter().enumerate() {
            let Some(well) = value_box(shape) else { continue };
            let values = shapes[index + 1..].iter().take_while(|shape| value_box(shape).is_none());
            let mut left = f32::INFINITY;
            // A shape's small picture before its name (the Shape row): an outline with no fill.
            let mut picture: Option<Rect> = None;
            for shape in values {
                let outline = match shape {
                    egui::Shape::Path(path) => path.closed && path.fill == Color32::TRANSPARENT,
                    egui::Shape::Rect(rect) => rect.fill == Color32::TRANSPARENT && rect.stroke.width > 0.0,
                    egui::Shape::Ellipse(ellipse) => ellipse.fill == Color32::TRANSPARENT,
                    _ => false,
                };
                let bounds = shape.visual_bounding_rect();
                if outline && well.contains_rect(bounds) && bounds.width() <= crate::icons::SHAPE_PICTURE.x + 2.0 {
                    picture = Some(picture.map_or(bounds, |have| have.union(bounds)));
                }
                let egui::Shape::Text(text) = shape else { continue };
                let bounds = text.galley.rect.translate(text.pos.to_vec2());
                if well.contains(bounds.center()) {
                    let offset = bounds.center().y - well.center().y;
                    assert!(offset.abs() <= 0.5, "{case}: {:?} is {offset} points off centre", text.galley.text());
                    left = left.min(bounds.left());
                }
            }
            let inset = left - well.left();
            // A value that starts with a picture has the picture at the inset, in its cell, and
            // its words just after it.
            if let Some(picture) = picture.filter(|picture| picture.left() < left) {
                let cell = Rect::from_min_size(
                    pos2(well.left() + VALUE_INSET, well.center().y - crate::icons::SHAPE_PICTURE.y / 2.0),
                    crate::icons::SHAPE_PICTURE,
                );
                assert!(cell.expand(0.75).contains_rect(picture), "{case}: the picture {picture:?} in {cell:?}");
                let after = left - cell.right();
                assert!((0.0..=8.0).contains(&after), "{case}: the words are {after} after their picture");
                count += 1;
                continue;
            }
            assert!((inset - VALUE_INSET).abs() <= 0.5, "{case}: inset {inset} in {well:?}");
            count += 1;
        }
        output.drop_without_applying_deltas();
        count
    }

    #[test]
    fn every_inspector_value_is_centred_and_inset_equally_in_every_language() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                let ctx = crate::studio::tests::styled();
                ctx.all_styles_mut(|style| {
                    // Keep the fills recognisable in the draw list when a value is greyed or its
                    // panel has just opened. The geometry is identical.
                    style.visuals.disabled_alpha = 1.0;
                    style.animation_time = 0.0;
                });
                for width in [1100.0, 1800.0] {
                    let check = |case: &str, mut state: HomeState, minimum: usize| {
                        let case = format!("{language:?}, {width} points, {case}");
                        let count = assert_value_layout(&ctx, width, &mut state, &theme, &case);
                        assert!(count >= minimum, "{case}: found {count} value boxes, expected at least {minimum}");
                    };
                    let text = || editing_text(InspectorTab::Own, false, false);
                    let boxed = || editing_text(InspectorTab::Box, false, false);
                    check("Text", text(), 8);
                    check("Selected words", editing_text(InspectorTab::Own, true, true), 8);
                    check("Box", boxed(), 6);
                    check("Animation", with_builds(false), 2);
                    for (panel, extra) in [
                        (Panel::TextGradient, 2),
                        (Panel::TextOutline, 1),
                        (Panel::TextShadow, 4),
                        (Panel::Spacing, 6),
                        (Panel::Lines, 4),
                        (Panel::BehindGradient, 2),
                    ] {
                        check(&format!("{panel:?}"), with_panel(text(), panel), 8 + extra);
                    }
                    for (panel, extra) in [(Panel::BoxOutline, 1), (Panel::BoxShadow, 4)] {
                        check(&format!("{panel:?}"), with_panel(boxed(), panel), 6 + extra);
                    }
                    check("Build in", with_panel(with_builds(true), Panel::BuildIn), 6);
                    check("Build out", with_panel(with_builds(true), Panel::BuildOut), 4);

                    let mut linked = text();
                    let timer = crate::timers::Timer::new("Countdown".to_owned());
                    linked.editing.as_mut().unwrap().selected_object_mut().unwrap().link =
                        Some(sp_model::TextLink::Timer {
                            id: Some(timer.id),
                            format: TimerFormat::HoursMinutesSeconds,
                        });
                    linked.timers.push(timer);
                    check("Linked timer", linked, 9);

                    // Its menu; its Fill's gradient and its Outline are in their panels.
                    check("Shape", editing_shape(InspectorTab::Own, false), 1);
                    for (panel, extra) in [(Panel::BehindGradient, 2), (Panel::BoxOutline, 1)] {
                        let case = format!("Shape {panel:?}");
                        check(&case, with_panel(editing_shape(InspectorTab::Own, false), panel), 1 + extra);
                    }
                    let mut rounded = editing_shape(InspectorTab::Own, false);
                    rounded.editing.as_mut().unwrap().add_shape(sp_model::Shape::RoundedRect);
                    check("Rounded rectangle", rounded, 2);
                    check("Picture", editing_picture("picture.png", None), 2);
                    check("Video", editing_picture("clip.mp4", None), 2);
                    let fit = sp_model::ImageFit::Fit;
                    for (case, kind, minimum) in [
                        ("Web Page", ObjectKind::Web { url: "https://example.org".to_owned() }, 1),
                        (
                            "NDI Source",
                            ObjectKind::Ndi {
                                source: String::new(),
                                scaling: fit,
                                quality: sp_model::NdiQuality::Full,
                                sound: false,
                            },
                            4,
                        ),
                        ("AirPlay", ObjectKind::Mirror { scaling: fit, sound: true }, 2),
                        ("Screen", ObjectKind::Screen { screen: None, corner: 0.0, label: "Main".to_owned() }, 3),
                    ] {
                        let mut state = editing_shape(InspectorTab::Own, false);
                        state.editing.as_mut().unwrap().selected_object_mut().unwrap().kind = kind;
                        state.ndi_available = true;
                        check(case, state, minimum);
                    }

                    let mut slide = text();
                    slide.editing.as_mut().unwrap().select_only(None);
                    slide.song_templates.push((sp_model::Uuid::new_v4(), "Two languages".to_owned()));
                    check("Slide", slide, 3);

                    let mut template = text();
                    template.theme_edit = Some(crate::home::ThemeEdit::of(0, theme.clone()));
                    let mut draft = EditDraft::of_template(&theme.templates[0], 0);
                    template.editing = Some(draft.clone());
                    check("Theme slide", template, 1);

                    let main = draft.slide.objects.iter().find(|object| object.role == Some(sp_model::Role::primary()));
                    draft.select_only(Some(main.unwrap().id));
                    let mut template = text();
                    template.theme_edit = Some(crate::home::ThemeEdit::of(0, theme.clone()));
                    template.editing = Some(draft);
                    check("Holds", template, 8);

                    for (item, minimum) in [(None, 1), (Some("timer"), 8), (Some("notes"), 8), (Some("now"), 9)] {
                        let mut stage = text();
                        stage.stage_layouts = vec![crate::stage::new_layout("Stage".to_owned())];
                        let mut draft = crate::stage_editor::draft(&stage, 0).unwrap();
                        if let Some(item) = item {
                            draft.add(crate::stage_editor::item_object(item));
                        }
                        stage.editing = Some(draft);
                        check(&format!("Stage {item:?}"), stage, minimum);
                    }
                }
            });
        }
    }

    #[test]
    fn an_ndi_source_box_without_ndi_has_the_key_that_opens_the_install_window() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ctx = egui::Context::default();
            let data = crate::test_folder::folder().join(format!("softpresenter-inspector-ndi-{}", std::process::id()));
            let mut download = crate::ndi_download::NdiDownload::in_folder(data);
            let mut view = crate::ndi_in::NdiView::default();
            let (mut source, mut fit, mut quality, mut sound) =
                (String::new(), sp_model::ImageFit::ALL[0], sp_model::NdiQuality::Full, false);
            let object = sp_model::Uuid::new_v4();
            let mut draw = |ui: &mut egui::Ui, installed: bool, download: &mut crate::ndi_download::NdiDownload| {
                ui.set_width(PANEL_WIDTH);
                ndi_source(
                    ui,
                    object,
                    (&mut source, &mut fit, &mut quality, &mut sound),
                    &mut view,
                    installed,
                    download,
                    &[],
                );
            };
            // With NDI here there is no such key.
            let words = crate::ndi_download::testing::drawn(&ctx, Vec::new(), &mut |ui| draw(ui, true, &mut download));
            assert!(!words.iter().any(|(text, _)| text.contains("Install NDI")), "{words:?}");
            // Without it: the line that says so, and the key.
            let words = crate::ndi_download::testing::drawn(&ctx, Vec::new(), &mut |ui| draw(ui, false, &mut download));
            assert!(words.iter().any(|(text, _)| text.ends_with("so this box has nothing to show yet.")), "{words:?}");
            let clicked = crate::ndi_download::testing::click(&ctx, "Install NDI\u{2026}", &mut |ui| {
                draw(ui, false, &mut download)
            });
            assert!(clicked, "the key is drawn");
            assert_eq!(download.shown_in(), Some(crate::ndi_download::Place::Home));
        });
    }

    #[test]
    fn the_shows_menu_is_as_tall_as_its_lines_and_no_taller_than_the_window_has_room() {
        // Its own words and the nine simple links; then a separator, the timers' heading, the
        // first one running, and each timer.
        assert_eq!(shows_menu_lines(0), 13);
        assert_eq!(shows_menu_lines(3), 16);
        // A row of the menu: a control's height and the room under it, as the app's style has them.
        let app_style = crate::studio::tests::styled().global_style();
        let row = app_style.spacing.interact_size.y + app_style.spacing.item_spacing.y;
        assert_eq!(row, 32.0, "the app's row");
        // Sixteen lines in a window with the room: all in view, nothing to scroll.
        assert_eq!(shows_menu_height(shows_menu_lines(3), row, 600.0), 16.0 * row);
        // More lines than the window has room for: as tall as the room, and the list scrolls.
        assert_eq!(shows_menu_height(shows_menu_lines(20), row, 600.0), 600.0);
        // A window with hardly any room still shows four lines.
        assert_eq!(shows_menu_height(shows_menu_lines(3), row, 10.0), SHOWS_LEAST);
        assert_eq!(SHOWS_LEAST, 4.0 * row);
    }

    /// Where `words` is drawn in the inspector's open menu, in the frame after the last.
    fn placed_in_menu(
        ctx: &egui::Context,
        time: &mut f64,
        state: &mut HomeState,
        theme: &Theme,
        words: &str,
    ) -> egui::Pos2 {
        frame_with((ctx, time), state, theme, vec![], words).unwrap_or_else(|| panic!("{words} is in the open menu"))
    }

    #[test]
    fn the_shows_menu_lists_every_timer_under_its_heading_without_scrolling() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            let mut state = editing_text(InspectorTab::Own, false, false);
            for name in ["Offering", "Sermon"] {
                state.timers.push(crate::timers::Timer::new(name.into()));
            }
            let offering_id = state.timers[0].id;
            click_in(&ctx, &mut time, &mut state, &theme, "Its own words");
            // Nothing is scrolled: the last simple link, then the heading, then each timer are
            // in view, each under the last.
            let copyright = placed_in_menu(&ctx, &mut time, &mut state, &theme, "Copyright");
            let heading = placed_in_menu(&ctx, &mut time, &mut state, &theme, "TIMERS");
            let first = placed_in_menu(&ctx, &mut time, &mut state, &theme, "Timer: The first one running");
            let offering = placed_in_menu(&ctx, &mut time, &mut state, &theme, "Timer: Offering");
            let sermon = placed_in_menu(&ctx, &mut time, &mut state, &theme, "Timer: Sermon");
            assert!(
                copyright.y < heading.y && heading.y < first.y && first.y < offering.y && offering.y < sermon.y,
                "{copyright:?} {heading:?} {first:?} {offering:?} {sermon:?}"
            );
            // The toolkit's own room for a new menu is put back.
            assert_eq!(ctx.global_style().spacing.default_area_size, egui::Style::default().spacing.default_area_size);
            // A timer chosen there links the box to it: the last line too, which is in view whole.
            click_point(&ctx, &mut time, &mut state, &theme, sermon);
            let link = state.editing.as_ref().and_then(|draft| draft.selected_object()).and_then(|object| object.link);
            assert!(matches!(link, Some(sp_model::TextLink::Timer { id: Some(id), .. }) if id != offering_id));
            click_in(&ctx, &mut time, &mut state, &theme, "Timer: Sermon");
            let offering = placed_in_menu(&ctx, &mut time, &mut state, &theme, "Timer: Offering");
            click_point(&ctx, &mut time, &mut state, &theme, offering);
            let link = state.editing.as_ref().and_then(|draft| draft.selected_object()).and_then(|object| object.link);
            assert_eq!(
                link,
                Some(sp_model::TextLink::Timer { id: Some(offering_id), format: sp_model::TimerFormat::Automatic })
            );
            // And the first one running, keeping the box's format.
            if let Some(sp_model::TextLink::Timer { format, .. }) = state
                .editing
                .as_mut()
                .and_then(|draft| draft.selected_object_mut())
                .and_then(|object| object.link.as_mut())
            {
                *format = sp_model::TimerFormat::SecondsOnly;
            }
            click_in(&ctx, &mut time, &mut state, &theme, "Timer: Offering");
            let first = placed_in_menu(&ctx, &mut time, &mut state, &theme, "Timer: The first one running");
            click_point(&ctx, &mut time, &mut state, &theme, first);
            let link = state.editing.as_ref().and_then(|draft| draft.selected_object()).and_then(|object| object.link);
            assert_eq!(link, Some(sp_model::TextLink::Timer { id: None, format: sp_model::TimerFormat::SecondsOnly }));
            // With no timers, the menu still offers the first one running, under the heading, as a
            // stage's Timer item always has.
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            let mut state = editing_text(InspectorTab::Own, false, false);
            click_in(&ctx, &mut time, &mut state, &theme, "Its own words");
            let copyright = placed_in_menu(&ctx, &mut time, &mut state, &theme, "Copyright");
            let heading = placed_in_menu(&ctx, &mut time, &mut state, &theme, "TIMERS");
            let first = placed_in_menu(&ctx, &mut time, &mut state, &theme, "Timer: The first one running");
            assert!(copyright.y < heading.y && heading.y < first.y, "{copyright:?} {heading:?} {first:?}");
            // The last line, in view whole: a click on it chooses it.
            click_point(&ctx, &mut time, &mut state, &theme, first);
            let link = state.editing.as_ref().and_then(|draft| draft.selected_object()).and_then(|object| object.link);
            assert_eq!(link, Some(sp_model::TextLink::FIRST_TIMER));
        });
    }

    /// Auto-start's row says its name and when the timer starts in full, in every language: the
    /// caption isn't cut short, and neither are the words beside the switch.
    #[test]
    fn auto_start_names_itself_and_says_when_in_full_in_every_language() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
                let mut state = editing_text(InspectorTab::Own, false, false);
                let timer = crate::timers::Timer::new("Countdown".to_owned());
                let id = timer.id;
                state.timers.push(timer);
                let object = state.editing.as_mut().unwrap().selected_object_mut().unwrap();
                object.link =
                    Some(sp_model::TextLink::Timer { id: Some(id), format: sp_model::TimerFormat::Automatic });
                for _ in 0..2 {
                    time += 0.1;
                    words_at(&ctx, &mut state, &theme, time, Vec::new());
                }
                time += 0.1;
                let drawn = words_at(&ctx, &mut state, &theme, time, Vec::new());
                for words in [
                    t("inspector.timer_start", "Auto-start").to_uppercase(),
                    t("inspector.timer_start.when", "When the slide is shown").to_owned(),
                ] {
                    let said = drawn
                        .iter()
                        .find(|have| have.words == words)
                        .unwrap_or_else(|| panic!("{language:?}: {words:?} isn't drawn"));
                    assert!(!said.elided, "{language:?}: {words:?} was cut");
                }
            });
        }
    }

    /// In a column too short for Auto-start's own row and the keys after it (the smallest
    /// window), the switch is at the end of the Format row, named, so the tab is no taller for
    /// it and those keys stay in sight; a format too long for the list beside it is named by its
    /// pattern. Nothing is cut short in any language, and a click there switches it as well.
    #[test]
    fn in_a_short_window_auto_start_is_at_the_end_of_the_format_row() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
                let mut state = editing_text(InspectorTab::Own, false, false);
                let timer = crate::timers::Timer::new("Countdown".to_owned());
                let id = timer.id;
                state.timers.push(timer);
                let format = sp_model::TimerFormat::MinutesSeconds;
                let object = state.editing.as_mut().unwrap().selected_object_mut().unwrap();
                object.link = Some(sp_model::TextLink::Timer { id: Some(id), format });
                let mut draw = |state: &mut HomeState, high: f32, events: Vec<egui::Event>| {
                    time += 0.1;
                    words_at_high(&ctx, state, &theme, (time, high), events)
                };
                let (name, when) = (
                    t("inspector.timer_start", "Auto-start"),
                    t("inspector.timer_start.when", "When the slide is shown"),
                );
                let caption = t("inspector.row.timer_format", "Format").to_uppercase();
                let copy = t("inspector.text.copy_style", "Copy style");
                // Where words were drawn, whether in sight (inside their clipped area) and cut short.
                let find = |drawn: &[Drawn], words: &str| {
                    let have = drawn.iter().find(|have| have.words == words)?;
                    Some((have.at, have.clip.shrink(6.0).contains(have.at), have.elided))
                };
                // From a tall column down to one that no longer shows the Format row: it has
                // its own row while the keys after it are in sight with it, then goes to the
                // Format row, and never back.
                let (mut short, mut own_rows, mut keys_under) = (None, 0, 0.0);
                for high in (300..=900).rev().step_by(6).map(|high| high as f32) {
                    draw(&mut state, high, Vec::new());
                    let drawn = draw(&mut state, high, Vec::new());
                    let Some((format_row, true, _)) = find(&drawn, &caption) else { break };
                    let (keys, keys_in_sight, _) = find(&drawn, copy).expect("Copy style");
                    match find(&drawn, when) {
                        Some((at, ..)) => {
                            assert!(short.is_none(), "{language:?}: its own row again at {high}");
                            assert!(at.y > format_row.y + KEY, "{language:?}: under the Format row");
                            assert!(keys_in_sight, "{language:?}: its own row at {high} hides Copy style");
                            own_rows += 1;
                            keys_under = keys.y - format_row.y;
                        }
                        None if short.is_none() => short = Some((high, keys_in_sight)),
                        None => {}
                    }
                }
                assert!(own_rows > 0, "{language:?}: its own row in a tall column");
                let (high, keys_in_sight) = short.unwrap_or_else(|| panic!("{language:?}: never on the Format row"));
                assert!(keys_in_sight, "{language:?}: Copy style is still in sight at {high}");
                draw(&mut state, high, Vec::new());
                let drawn = draw(&mut state, high, Vec::new());
                let (format_row, ..) = find(&drawn, &caption).expect("the Format row");
                let (said, _, cut) = find(&drawn, name).unwrap_or_else(|| panic!("{language:?}: {name:?} isn't drawn"));
                assert!((said.y - format_row.y).abs() < 6.0, "{language:?}: on the Format row");
                assert!(!cut, "{language:?}: {name:?} was cut");
                let pattern = timer_format_pattern(format).unwrap();
                let listed = timer_format_options().iter().find(|(have, _)| *have == format).unwrap().1;
                let (shown, _, cut) = find(&drawn, listed).or_else(|| find(&drawn, pattern)).expect("the format");
                assert!(!cut && shown.x < said.x, "{language:?}: the format, whole, before it");
                let (keys, ..) = find(&drawn, copy).expect("Copy style");
                let row = KEY + TEXT_ROWS_APART;
                assert!((keys_under - (keys.y - format_row.y) - row).abs() < 0.5, "{language:?}: no taller for it");
                // Nor is the column of captions wider for a caption that isn't drawn: the rows'
                // controls start where they do for a box of a prop, which has no Auto-start.
                let shows = tf("inspector.link.timer", "Timer: {name}", &[("name", "Countdown")]);
                let (with, ..) = find(&drawn, &shows).expect("the Shows row's value");
                let song = state.editing.as_ref().unwrap().at.presentation;
                state.editing.as_mut().unwrap().at.presentation = crate::props::PROP_SLOT;
                draw(&mut state, high, Vec::new());
                let (without, ..) = find(&draw(&mut state, high, Vec::new()), &shows).expect("the Shows row's value");
                state.editing.as_mut().unwrap().at.presentation = song;
                draw(&mut state, high, Vec::new());
                assert!((with.x - without.x).abs() < 0.5, "{language:?}: the captions' column is no wider");
                // Scrolled, in a column shorter still (so there is something to scroll), it
                // stays in the Format row: the row never comes and goes with the scrolling.
                let lower = high - 80.0;
                let over = pos2(PANEL_WIDTH / 2.0, format_row.y.min(lower - 120.0));
                let wheel = |down: f32| egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -down),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                };
                draw(&mut state, lower, vec![egui::Event::PointerMoved(over)]);
                let at_rest = find(&draw(&mut state, lower, Vec::new()), &caption).map(|(at, ..)| at.y);
                for down in [30.0, 30.0, 40.0, 60.0, 0.0, 0.0] {
                    let scrolled = draw(&mut state, lower, vec![wheel(down)]);
                    assert!(find(&scrolled, when).is_none(), "{language:?}: its own row came with the scrolling");
                }
                let moved = find(&draw(&mut state, lower, Vec::new()), &caption).map(|(at, ..)| at.y);
                assert!(moved != at_rest, "{language:?}: the column scrolled: {at_rest:?} {moved:?}");
                for back in [-400.0, 0.0, 0.0] {
                    draw(&mut state, lower, vec![wheel(back)]);
                }
                // A click on its name switches it: the slide starts the timer.
                let press = |pressed| egui::Event::PointerButton {
                    pos: said,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                for events in [vec![egui::Event::PointerMoved(said)], vec![press(true)], vec![press(false)], Vec::new()]
                {
                    draw(&mut state, high, events);
                }
                assert!(state.editing.as_ref().unwrap().slide.starts_timer(id), "{language:?}: switched on");
            });
        }
    }

    #[test]
    fn every_timer_format_fits_the_inspector_in_every_language() {
        let theme = Theme::builtin();
        for language in LANGUAGES {
            crate::i18n::with_language(language, || {
                let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
                let mut state = editing_text(InspectorTab::Own, false, false);
                let timer = crate::timers::Timer::new("Countdown".to_owned());
                let id = timer.id;
                state.timers.push(timer);
                let options = timer_format_options();
                for (format, words) in options {
                    let object = state.editing.as_mut().unwrap().selected_object_mut().unwrap();
                    object.link = Some(sp_model::TextLink::Timer { id: Some(id), format });
                    time += 0.1;
                    let drawn = words_at(&ctx, &mut state, &theme, time, Vec::new());
                    let selected = drawn.iter().find(|have| have.words == words).expect(words);
                    assert!(!selected.elided, "{language:?}: selected format {words:?} was cut");
                }

                let selected = options.last().unwrap().1;
                time += 0.1;
                let drawn = words_at(&ctx, &mut state, &theme, time, Vec::new());
                click_at(&ctx, &mut state, &theme, place(&drawn, selected), &mut time);
                time += 0.1;
                let drawn = words_at(&ctx, &mut state, &theme, time, Vec::new());
                for (_, words) in options {
                    let entries: Vec<_> = drawn.iter().filter(|have| have.words == words).collect();
                    // The selected value is also painted on the button behind the open menu.
                    assert!(entries.len() > usize::from(words == selected), "{language:?}: {words:?} missing");
                    assert!(entries.iter().all(|have| !have.elided), "{language:?}: menu format {words:?} was cut");
                }
            });
        }
    }

    /// A word a frame drew: where, and in what clipped area (an open menu has one of its own).
    struct Drawn {
        clip: Rect,
        at: egui::Pos2,
        words: String,
        elided: bool,
    }

    /// The inspector drawn in a column as wide as the window's, with `events` sent at `time`:
    /// each word it drew, in an open menu too.
    fn words_at(
        ctx: &egui::Context,
        state: &mut HomeState,
        theme: &Theme,
        time: f64,
        events: Vec<egui::Event>,
    ) -> Vec<Drawn> {
        words_at_high(ctx, state, theme, (time, 900.0), events)
    }

    /// As [`words_at`], in a column `high` points high.
    fn words_at_high(
        ctx: &egui::Context,
        state: &mut HomeState,
        theme: &Theme,
        (time, high): (f64, f32),
        events: Vec<egui::Event>,
    ) -> Vec<Drawn> {
        fn walk(clip: Rect, shape: &egui::Shape, into: &mut Vec<Drawn>) {
            match shape {
                egui::Shape::Text(text) => {
                    let at = text.pos + text.galley.rect.center().to_vec2();
                    into.push(Drawn { clip, at, words: text.galley.text().to_owned(), elided: text.galley.elided });
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(clip, shape, into)),
                _ => {}
            }
        }
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(PANEL_WIDTH, high))),
            time: Some(time),
            events,
            ..RawInput::default()
        };
        let output = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| inspector(ui, state, theme, &[]));
        });
        let mut drawn = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(clipped.clip_rect, &clipped.shape, &mut drawn));
        output.drop_without_applying_deltas();
        drawn
    }

    /// A click at `at`: the pointer moved there, pressed, let go, then a frame to settle.
    fn click_at(ctx: &egui::Context, state: &mut HomeState, theme: &Theme, at: egui::Pos2, time: &mut f64) {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)], Vec::new()] {
            *time += 0.1;
            words_at(ctx, state, theme, *time, events);
        }
    }

    /// Where a frame drew `words` first (the key over an open menu, when both have them).
    fn place(drawn: &[Drawn], words: &str) -> egui::Pos2 {
        drawn.iter().find(|have| have.words == words).map(|have| have.at).expect(words)
    }

    /// The font the box picked in `state` has, as the Text tab's Font menu names it.
    fn font_of(state: &HomeState, theme: &Theme) -> String {
        let draft = state.editing.as_ref().expect("the Edit view");
        let object = draft.selected_object().expect("a box picked");
        let ObjectKind::Text { style, .. } = &object.kind else { panic!("a text box") };
        let base = theme.text_style(object.role.as_ref(), &TextStyle::default()).expect("the theme has its look");
        style.over(&base).font_family
    }

    #[test]
    fn the_font_menu_lists_the_fonts_chosen_last_first_and_a_choice_goes_to_the_top() {
        let theme = Theme::builtin();
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut state = editing_text(InspectorTab::Own, false, false);
            state.fonts = Arc::new(["Arial", "Georgia", "SoftPresenter Sans", "Verdana"].map(str::to_owned).to_vec());
            // Chosen last: Georgia, then a font that has since gone, then Arial.
            state.recent_fonts = vec!["Georgia".to_owned(), "Gone".to_owned(), "Arial".to_owned()];
            // The box is set in Arial, a name the menu's key has room to show whole.
            let kind =
                state.editing.as_mut().and_then(|draft| draft.selected_object_mut()).map(|object| &mut object.kind);
            if let Some(ObjectKind::Text { style, .. }) = kind {
                style.font_family = Some("Arial".to_owned());
            }
            assert_eq!(font_of(&state, &theme), "Arial");
            let (ctx, mut time) = (crate::studio::tests::styled(), 0.0);
            words_at(&ctx, &mut state, &theme, time, Vec::new());
            time += 0.1;
            let drawn = words_at(&ctx, &mut state, &theme, time, Vec::new());
            // The menu's key opens the menu.
            click_at(&ctx, &mut state, &theme, place(&drawn, "Arial"), &mut time);
            // Open: in the menu, under its search field, the fonts chosen last at the top, the
            // newest first and as the computer spells them; the one that has gone isn't shown;
            // then every font, as before. (The menu is one clipped area of its own; what the
            // inspector drew under it is in another.)
            time += 0.1;
            let drawn = words_at(&ctx, &mut state, &theme, time, Vec::new());
            let search = drawn.iter().find(|have| have.words == "Search fonts").expect("the search field");
            let in_menu = drawn.iter().find(|have| have.words == "Georgia").expect("Georgia in the menu").clip;
            let mut listed: Vec<(f32, &str)> = drawn
                .iter()
                .filter(|have| have.clip == in_menu && have.at.y > search.at.y)
                .map(|have| (have.at.y, have.words.as_str()))
                .collect();
            listed.sort_by(|a, b| a.0.total_cmp(&b.0));
            let listed: Vec<&str> = listed.iter().map(|(_, have)| *have).collect();
            assert_eq!(listed, ["Georgia", "Arial", "Arial", "Georgia", "SoftPresenter Sans", "Verdana"]);
            // A choice in the whole list is the box's font, and goes to the top of the fonts
            // chosen last; the font that has gone stays kept.
            click_at(&ctx, &mut state, &theme, place(&drawn, "Verdana"), &mut time);
            assert_eq!(font_of(&state, &theme), "Verdana", "the box's font now");
            assert_eq!(state.recent_fonts, ["Verdana", "Georgia", "Gone", "Arial"]);
            // With words typed in the search field, the fonts chosen last are left out and the
            // whole list is narrowed, as before; opening the menu keeps what was kept.
            state.inspector.font_search = "ver".to_owned();
            time += 0.1;
            let drawn = words_at(&ctx, &mut state, &theme, time, Vec::new());
            click_at(&ctx, &mut state, &theme, place(&drawn, "Verdana"), &mut time);
            time += 0.1;
            let drawn = words_at(&ctx, &mut state, &theme, time, Vec::new());
            let words: Vec<&str> = drawn.iter().map(|have| have.words.as_str()).collect();
            assert!(!words.contains(&"Georgia") && !words.contains(&"Arial"), "{words:?}");
            let verdana = words.iter().filter(|have| **have == "Verdana").count();
            assert_eq!(verdana, 2, "the key and the one font found: {words:?}");
            assert_eq!(state.recent_fonts, ["Verdana", "Georgia", "Gone", "Arial"], "opening it changes nothing");
        });
    }
}
