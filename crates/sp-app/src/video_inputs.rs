//! Video inputs: live pictures coming in over NDI, or from a camera or a capture card on this
//! computer, as media items. The Add Video Input tile after the strip's last tile; the window
//! that chooses an input (one grid of cards, each with its live picture: the network's first,
//! then this computer's); an input's badge on its tile; and, while one is on the screens, its
//! sound meter and its stats under the preview, in the playing video's two rows.
//!
//! A capture input's picture comes without sound (the card's line says so). DeckLink cards'
//! inputs, which come through their own driver, aren't built.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sp_engine::Show;
use sp_model::{InputKind, Uuid, input_kind, ndi_computer, ndi_short_name};

use crate::home::{HomeState, MediaRequest, ThumbOf};
use crate::i18n::{t, tf};
use crate::icons::{self, Icon};
use crate::kit;
use crate::ndi_in::{Why, is_airplay, is_device, needs_ndi};
use crate::quick_help::Hint;
use crate::studio::{
    LINE, MEDIA_PICTURE, RADIUS, TEXT, TEXT_DIM, TEXT_FAINT, clicked_by_pointer, fixed, fixed_semibold, paint_spaced,
    semibold, spaced, spaced_within,
};

/// The window that chooses an input, open: to add one to the strip, or (`item`) to choose the
/// input of a tile that is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Choosing {
    pub item: Option<Uuid>,
}

/// How wide the window is, edge to edge, and how tall: the same whatever is found.
pub(crate) const WINDOW: egui::Vec2 = vec2(760.0, 500.0);
/// The room inside the window's frame (`kit::sheet_frame`: 18 each side, 14 over, 16 under).
const INSIDE: egui::Vec2 = vec2(WINDOW.x - 36.0, WINDOW.y - 30.0);
const TITLE_ROW: f32 = 30.0;
const AFTER_TITLE: f32 = 10.0;
const FOOT_ROW: f32 = 34.0;
const BEFORE_FOOT: f32 = 12.0;
/// The body: the grid's room, between the title and the foot.
const BODY: f32 = INSIDE.y - TITLE_ROW - AFTER_TITLE - BEFORE_FOOT - FOOT_ROW;
/// A card, four across and 12 apart, 2 in from the frame's room on each side.
pub(crate) const CARD: egui::Vec2 = vec2(171.0, 143.0);
const CARD_APART: f32 = 12.0;
const ACROSS: usize = 4;
const BODY_SIDE: f32 = 2.0;
const BODY_OVER: f32 = 8.0;
/// Between the body's parts: the line about a lost input, the grid, the line about NDI.
const PART_GAP: f32 = 14.0;
const EMPTY_TALL: f32 = 300.0;

/// What the window and a tile say of an item with no input chosen.
pub(crate) fn none_chosen() -> &'static str {
    t("inputs.none_chosen", "No input chosen")
}

/// How a capture input comes in, in a word, as its badge says it: "USB". `None` for an NDI
/// source, and for AirPlay.
pub(crate) fn how_words(source: &str) -> Option<&'static str> {
    let device = match input_kind(source) {
        InputKind::Device(device) => device,
        InputKind::Network | InputKind::AirPlay => return None,
    };
    Some(match device.how {
        "usb" => "USB",
        "card" => t("inputs.how.card", "Card"),
        "builtin" => t("inputs.how.builtin", "Built in"),
        _ => t("inputs.how.other", "Camera"),
    })
}

/// What a tile's badge says of a capture input that gives no picture.
pub(crate) fn why_words(why: Why) -> &'static str {
    match why {
        Why::NotConnected => t("inputs.badge.not_connected", "Not connected"),
        Why::NoSignal => t("inputs.no_signal", "No signal"),
        Why::InUse => t("inputs.badge.in_use", "In use elsewhere"),
        Why::Refused | Why::Restricted => t("inputs.badge.refused", "Not allowed"),
        Why::Asking => t("inputs.badge.asking", "Not allowed yet"),
        Why::Failed => t("inputs.badge.failed", "Can\u{2019}t be opened"),
    }
}

/// Why, in a sentence, and that its picture comes back by itself: the tile's hover.
fn why_hint(why: Why) -> &'static str {
    match why {
        Why::NotConnected => t(
            "inputs.tile.not_connected",
            "It isn\u{2019}t connected to this computer now. The tile shows it again by itself as soon as it is plugged in.",
        ),
        Why::NoSignal => t(
            "inputs.tile.no_signal",
            "Nothing is coming in on it now. The tile shows its picture by itself as soon as there is one.",
        ),
        Why::InUse => t(
            "inputs.tile.in_use",
            "Another program is using it. Close it there, and the tile shows its picture by itself.",
        ),
        Why::Restricted => crate::camera_access::restricted(),
        Why::Asking => crate::camera_access::asking(),
        Why::Refused if cfg!(target_os = "macos") => t(
            "inputs.tile.refused.mac",
            "SoftPresenter isn\u{2019}t allowed to use the camera. Allow it in System Settings, under Privacy & Security, Camera; the tile then shows its picture by itself.",
        ),
        Why::Refused => t(
            "inputs.tile.refused.windows",
            "Windows doesn\u{2019}t let apps use the camera. Allow it in Settings, under Privacy & security, Camera; the tile then shows its picture by itself.",
        ),
        Why::Failed => t(
            "inputs.tile.failed",
            "It can\u{2019}t be opened; the log says why. The tile shows its picture by itself once it can.",
        ),
    }
}

/// "NDI · STREAM-PC": how an input comes in and from where. A capture input is on this
/// computer, and the line says how it is connected and which device: "USB · USB Capture HDMI".
pub(crate) fn comes_from(source: &str) -> String {
    if let Some(how) = how_words(source) {
        return format!("{how} \u{b7} {}", ndi_short_name(source));
    }
    match (input_kind(source), ndi_computer(source)) {
        (InputKind::AirPlay, _) => t("inputs.airplay.what", "iPhone, iPad or Mac screen").to_owned(),
        (InputKind::Network, Some(computer)) => format!("NDI \u{b7} {computer}"),
        (InputKind::Network | InputKind::Device(_), _) => "NDI".to_owned(),
    }
}

/// The name a new tile gets from its input, and a tile whose name was never typed keeps
/// getting: the source's own name ("Camera 1").
pub(crate) fn name_of(source: &str) -> &str {
    ndi_short_name(source)
}

/// The name of a tile after its input is changed to `new`: the new input's, if its name was
/// still its old input's (or, with none chosen yet, the name such an item is made with);
/// otherwise the name it was given.
pub(crate) fn name_after_change(name: &str, old: Option<&str>, new: &str) -> String {
    let was_its_inputs = match old {
        Some(old) => name == name_of(old),
        None => is_unset_name(name),
    };
    if was_its_inputs { name_of(new).to_owned() } else { name.to_owned() }
}

/// The name of an item saved with no input chosen and no name of its own.
const UNSET_NAME: (&str, &str) = crate::i18n::tk("media.ndi.item", "NDI Source");

/// That name, in the language in use.
pub(crate) fn unset_name() -> &'static str {
    t(UNSET_NAME.0, UNSET_NAME.1)
}

/// Whether `name` is that name in any language the app has words in: an item loaded while the
/// app was in one language still has no name of its own after the app changes to another.
pub(crate) fn is_unset_name(name: &str) -> bool {
    crate::i18n::every_wording(UNSET_NAME).any(|said| said == name)
}

/// The window's title: adding, or choosing for the tile `named`.
fn title(named: Option<&str>) -> String {
    match named {
        Some(name) => tf("inputs.window.for", "Choose the input for {name}", &[("name", &crate::i18n::quoted(name))]),
        None => t("inputs.window.add", "Add a video input").to_owned(),
    }
}

/// What a tile's badge says, and whether its lamp is lit (it has a picture).
pub(crate) fn badge(view: &crate::ndi_in::NdiView, item: &sp_model::MediaItem) -> Option<(String, bool)> {
    let settings = item.ndi.as_ref()?;
    let dark = |words: &str| Some((words.to_owned(), false));
    let Some(source) = item.ndi_source() else { return dark(none_chosen()) };
    if let Some(how) = how_words(source) {
        // A camera or a capture card on this computer: nothing to install, and no sound.
        return match view.why(source) {
            Some(why) => dark(why_words(why)),
            None if !view.devices_looked => dark(t("inputs.badge.looking", "Looking\u{2026}")),
            None => Some((how.to_owned(), true)),
        };
    }
    if is_airplay(source) {
        // The device showing its screen, by its own name.
        return match &view.airplay {
            None => dark(t("inputs.badge.airplay.missing", "AirPlay can\u{2019}t be used")),
            Some(airplay) if !airplay.on => dark(t("inputs.badge.airplay.off", "AirPlay is off")),
            Some(airplay) => match &airplay.device {
                Some(device) => Some((device.clone(), true)),
                None => dark(t("inputs.badge.airplay.waiting", "Waiting for a device")),
            },
        };
    }
    if view.not_installed() {
        return dark(t("inputs.badge.not_installed", "NDI not installed"));
    }
    if view.finder_failure.is_some() {
        return dark(t("inputs.badge.unusable", "NDI can\u{2019}t be used"));
    }
    let found = view.sources.iter().any(|name| name == source);
    if view.is_stopped(source) || (view.looked && !found) {
        return dark(t("inputs.badge.not_sending", "Not sending"));
    }
    if !view.looked && !found {
        return dark(t("inputs.badge.looking", "Looking\u{2026}"));
    }
    let words = if settings.muted {
        tf("inputs.badge.muted", "{how} \u{b7} muted", &[("how", "NDI")])
    } else {
        "NDI".to_owned()
    };
    Some((words, true))
}

/// Why a tile with a dark badge has no picture, and that it comes back by itself: its hover.
pub(crate) fn dark_hint(
    view: &crate::ndi_in::NdiView,
    item: &sp_model::MediaItem,
) -> Option<std::borrow::Cow<'static, str>> {
    item.ndi.as_ref()?;
    let Some(source) = item.ndi_source() else {
        return Some(t("inputs.tile.none_chosen", "No input chosen. Click to choose one.").into());
    };
    match input_kind(source) {
        InputKind::Device(_) => view.why(source).map(|why| why_hint(why).into()),
        InputKind::Network => ndi_hint(view, source).map(Into::into),
        InputKind::AirPlay => match &view.airplay {
            Some(airplay) if !airplay.on => {
                Some(t("inputs.tile.airplay.off", "AirPlay is switched off. Click to switch it on.").into())
            }
            _ => view.media_reason(item),
        },
    }
}

/// The same for an NDI source.
fn ndi_hint(view: &crate::ndi_in::NdiView, source: &str) -> Option<&'static str> {
    if view.not_installed() {
        return Some(t(
            "inputs.tile.not_installed",
            "NDI isn\u{2019}t installed on this computer. The tile shows its picture by itself once it is.",
        ));
    }
    if view.finder_failure.is_some() {
        return Some(t("inputs.tile.unusable", "NDI can\u{2019}t be used on this computer."));
    }
    let found = view.sources.iter().any(|name| name == source);
    (view.is_stopped(source) || (view.looked && !found)).then(|| {
        t(
            "inputs.tile.not_sending",
            "It isn\u{2019}t sending now. The tile shows it again by itself as soon as it is back.",
        )
    })
}

/// The badge at the bottom left of an input's tile, on a dark plate: its lamp (red, with its
/// ring, while it has a picture; dark without) and what it says.
pub(crate) fn paint_badge(painter: &egui::Painter, picture: Rect, words: &str, lit: bool) -> Rect {
    let ink = if lit { Color32::WHITE } else { Color32::from_gray(0xc9) };
    // The longest say ("NDI not installed") is set a size smaller, to stay on the picture.
    let room = picture.width() - 12.0 - 23.0;
    let galley = [10.0, 9.0, 8.0]
        .map(|size| painter.layout_no_wrap(words.to_owned(), fixed(size), ink))
        .into_iter()
        .reduce(|chosen, smaller| if chosen.size().x <= room { chosen } else { smaller })
        .expect("three sizes");
    let size = vec2(6.0 + 6.0 + 5.0 + galley.size().x + 6.0, galley.size().y.max(12.0) + 4.0);
    let plate = Rect::from_min_size(pos2(picture.min.x + 6.0, picture.max.y - 6.0 - size.y), size);
    painter.rect_filled(plate, 5.0, Color32::from_black_alpha(199));
    let lamp = pos2(plate.min.x + 9.0, plate.center().y);
    if lit {
        painter.circle_filled(lamp, 5.0, kit::HOT.gamma_multiply(0.25));
        painter.circle_filled(lamp, 3.0, kit::HOT);
    } else {
        painter.circle_filled(lamp, 3.0, Color32::from_gray(0x0c));
        painter.circle_stroke(lamp, 3.0, Stroke::new(1.0, Color32::from_white_alpha(20)));
    }
    painter.galley(pos2(plate.min.x + 17.0, plate.center().y - galley.size().y / 2.0), galley, ink);
    plate
}

/// How to show a screen here, on AirPlay's tile while nobody does: over its badge, as small as
/// it takes to be read whole.
pub(crate) fn paint_how(ui: &egui::Ui, picture: Rect, words: &str) {
    let room = Rect::from_min_max(picture.min + vec2(7.0, 6.0), picture.max - vec2(7.0, 26.0));
    let galley = [11.0, 10.0, 9.0, 8.0]
        .map(|size| {
            let font = egui::FontId::proportional(size);
            let mut job = egui::text::LayoutJob::simple(words.to_owned(), font, TEXT_DIM, room.width());
            job.halign = egui::Align::Center;
            ui.painter().layout_job(job)
        })
        .into_iter()
        .reduce(|chosen, smaller| if chosen.size().y <= room.height() { chosen } else { smaller })
        .expect("four sizes");
    let at = pos2(room.center().x, room.center().y - galley.size().y / 2.0);
    ui.painter().with_clip_rect(picture).galley(at, galley, TEXT_DIM);
}

/// The tile whose name is being typed (Rename…), and whether the field has been given the
/// keyboard yet.
#[derive(Clone, Copy)]
struct Renaming {
    item: Uuid,
    begun: bool,
}

fn rename_id() -> egui::Id {
    egui::Id::unique("video input rename")
}

/// Starts typing a tile's name under its picture, all of it picked.
pub(crate) fn rename(ctx: &egui::Context, item: Uuid) {
    ctx.data_mut(|data| data.insert_temp(rename_id(), Renaming { item, begun: false }));
}

/// The field a tile's name is typed in, in its name's place, while it is being renamed:
/// Return keeps the name, Escape leaves it. True while the field is there.
pub(crate) fn rename_field(ui: &mut egui::Ui, state: &mut HomeState, item: &sp_model::MediaItem, label: Rect) -> bool {
    let Some(renaming) = ui.data(|data| data.get_temp::<Renaming>(rename_id())).filter(|now| now.item == item.id)
    else {
        return false;
    };
    let id = rename_id().with(item.id);
    if !renaming.begun {
        kit::select_all(ui, id, &item.name);
        ui.data_mut(|data| data.insert_temp(rename_id(), Renaming { begun: true, ..renaming }));
    }
    let field = Rect::from_center_size(label.center(), vec2(label.width(), 22.0));
    let edited = kit::edit_field(ui, field, id, &item.name, t("media.name", "Name"));
    crate::studio::name_typed(&edited.response);
    if let Some(name) = edited.kept {
        state.media_request = Some(MediaRequest::Rename(item.id, name));
    }
    let response = edited.response.hint(t(
        "inputs.rename.field.hint",
        "Type the tile\u{2019}s name; Return keeps it, Escape leaves it as it was",
    ));
    if renaming.begun && !response.has_focus() {
        ui.data_mut(|data| data.remove::<Renaming>(rename_id()));
    }
    true
}

/// What the Add Video Input tile goes by.
pub(crate) fn add_tile_id() -> egui::Id {
    egui::Id::unique("media add input tile")
}

/// The Add Video Input tile, after the Add tile: the same frame with a camera drawn in it
/// (22 × 18, 1.5 lines), and ADD VIDEO INPUT where a name goes. A click opens the window that
/// chooses an input. It is there whether or not NDI is installed; it has no number, can't be
/// dragged and isn't counted as media.
pub(crate) fn add_tile(ui: &egui::Ui, state: &mut HomeState, tile: Rect) {
    let response = ui.interact(tile, add_tile_id(), Sense::click_and_drag());
    if response.gained_focus() && !ui.clip_rect().contains_rect(tile) {
        response.scroll_to_me(None);
    }
    let hot = response.hovered() || response.has_focus();
    let ink = if hot { TEXT } else { TEXT_FAINT };
    let picture = Rect::from_min_size(tile.min, MEDIA_PICTURE);
    let painter = ui.painter();
    painter.rect_filled(picture, RADIUS, Color32::from_white_alpha(if hot { 15 } else { 6 }));
    painter.rect_stroke(picture, RADIUS, Stroke::new(1.0, if hot { TEXT_FAINT } else { LINE }), StrokeKind::Inside);
    // The camera, in a box 22 × 18: its body, and the lens at its right.
    let at = picture.center() - vec2(11.0, 9.0);
    let stroke = Stroke::new(1.5, ink);
    let body = Rect::from_min_size(at + vec2(2.0, 4.0), vec2(12.0, 10.0));
    painter.rect_stroke(body, 2.2, stroke, StrokeKind::Middle);
    let lens = [vec2(14.0, 8.1), vec2(19.0, 5.4), vec2(19.0, 12.6), vec2(14.0, 9.9)].map(|point| at + point);
    painter.add(egui::Shape::line(lens.to_vec(), stroke));
    let words = t("inputs.add_tile", "Add Video Input");
    let label = Rect::from_min_max(pos2(tile.min.x, picture.max.y + 6.0), tile.max);
    let name = spaced_within(ui, &words.to_uppercase(), fixed(12.0), ink, 0.6, label.width());
    painter.with_clip_rect(label).galley(pos2(label.min.x, label.center().y - name.size().y / 2.0), name, ink);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
    let hint = add_hint();
    if response.hint(hint).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        state.choosing_input = Some(Choosing { item: None });
    }
}

/// How often the meter is read while it moves.
pub(crate) const METER_EVERY: std::time::Duration = std::time::Duration::from_millis(66);

/// What a card's live picture is kept under, among the window's thumbnails.
pub(crate) fn card_key(source: &str) -> Uuid {
    use std::hash::{Hash, Hasher};
    let half = |salt: u8| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (salt, "video input card", source).hash(&mut hasher);
        u128::from(hasher.finish())
    };
    Uuid::from_u128(half(0) << 64 | half(1))
}

/// What a card of the window goes by.
pub(crate) fn card_id(source: &str) -> egui::Id {
    egui::Id::unique(("video input card", source))
}

/// What the Add Video Input tile and key say on hover.
pub(crate) fn add_hint() -> &'static str {
    t(
        "inputs.add_tile.hint.all",
        "Add a live video input: a camera or computer sending over NDI, a camera or capture card on this computer, or an iPhone, iPad or Mac screen.",
    )
}

/// The window's own name among the toolkit's windows.
pub(crate) fn window_id() -> egui::Id {
    egui::Id::unique("Add a video input")
}

/// The window that chooses an input, while it is open: its title and Close; one grid of the
/// inputs found, four across, each a key with its live picture; and at the foot what it is
/// doing, and Cancel. One click on a card adds it to the strip (or, opened for a tile, makes
/// it that tile's input) and closes the window. The same size whatever is found.
pub fn window(
    ui: &mut egui::Ui,
    show: &Show,
    state: &mut HomeState,
    thumb: &mut dyn FnMut(ThumbOf) -> Option<(egui::TextureId, bool)>,
) {
    // Testing aid: SOFTPRESENTER_CAPTURE_MEDIA_MENU=input opens this window once, for a
    // capture; =input-change opens it for the strip's first video input; =input-stats opens
    // the stats under the preview instead, for an input on the screens.
    static OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let asked = crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_MEDIA_MENU");
    if asked.as_deref() == Some("input-stats") && !OPENED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        state.input_stats_open = true;
    }
    if let Some(change) = asked.as_deref().and_then(|asked| match asked {
        "input" => Some(false),
        "input-change" => Some(true),
        _ => None,
    }) && !OPENED.swap(true, std::sync::atomic::Ordering::Relaxed)
    {
        let first = show.media().iter().find(|item| item.ndi.is_some()).map(|item| item.id);
        state.choosing_input = Some(Choosing { item: first.filter(|_| change) });
    }
    let Some(choosing) = state.choosing_input else { return };
    // The tile it chooses for; gone from the bin, the window goes too.
    let item = choosing.item.map(|id| show.media().iter().find(|item| item.id == id));
    let Some(item) = item.map_or(Some(None), |found| found.map(Some)) else {
        state.choosing_input = None;
        return;
    };
    let mut close = ui.input(|input| input.key_pressed(egui::Key::Escape));
    let mut picked: Option<String> = None;
    // The page behind is dimmed, and a click on it does nothing, as behind New Presentation.
    kit::sheet(ui.ctx(), window_id(), vec2(0.0, -30.0), |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.set_width(INSIDE.x);
        let (row, _) = ui.allocate_exact_size(vec2(INSIDE.x, TITLE_ROW), Sense::hover());
        kit::sheet_title(ui, row.left_center(), &title(item.map(|item| item.name.as_str())));
        let key = Rect::from_min_size(row.right_top() - vec2(24.0, 0.0), vec2(30.0, 30.0));
        let x = kit::sheet_close(ui, key, ui.scope_id().with("close"));
        x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("import.close", "Close")));
        close |= x.hint(t("quickhelp.sheet.close", "Close this window.")).clicked();
        ui.add_space(AFTER_TITLE);
        let (body, _) = ui.allocate_exact_size(vec2(INSIDE.x, BODY), Sense::hover());
        let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink2(vec2(BODY_SIDE, 0.0))));
        body_ui.set_clip_rect(body.expand2(vec2(4.0, 0.0)).intersect(ui.clip_rect()));
        let in_strip: Vec<&str> = show.media().iter().filter_map(sp_model::MediaItem::ndi_source).collect();
        picked = window_body(&mut body_ui, state, (item, &in_strip), thumb);
        ui.add_space(BEFORE_FOOT);
        let (foot, _) = ui.allocate_exact_size(vec2(INSIDE.x, FOOT_ROW), Sense::hover());
        if let Some(words) = foot_words(&state.ndi) {
            let at = pos2(foot.min.x, foot.min.y + 16.0);
            paint_spaced(ui, at, Align2::LEFT_CENTER, &words.to_uppercase(), fixed(10.0), TEXT_FAINT, 0.7);
        }
        let words = t("dialogs.new_song.cancel", "Cancel");
        let wide = spaced(ui, &words.to_uppercase(), fixed_semibold(11.0), TEXT, 0.88).size().x + 32.0;
        let key = Rect::from_min_size(pos2(foot.max.x - wide, foot.min.y), vec2(wide, 32.0));
        let (cancel, face) = kit::key(ui, key, ui.scope_id().with("cancel"), &kit::Key::small());
        let ink = TEXT;
        paint_spaced(ui, face.center(), Align2::CENTER_CENTER, &words.to_uppercase(), fixed_semibold(11.0), ink, 0.88);
        cancel.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
        close |=
            cancel.hint(t("inputs.window.cancel.hint", "Close this window and leave the strip as it is.")).clicked();
    });
    close |= state.choosing_input.is_none();
    if let Some(source) = picked {
        state.media_request = Some(match choosing.item {
            Some(id) => MediaRequest::NdiSource(id, source),
            None => MediaRequest::AddInput(source),
        });
        close = true;
    }
    if close {
        state.choosing_input = None;
        ui.ctx().request_repaint();
    }
}

/// What the foot says: nothing with no inputs (the middle says it), else that it is still
/// looking, or that new inputs show by themselves.
fn foot_words(view: &crate::ndi_in::NdiView) -> Option<&'static str> {
    if view.inputs().next().is_none() {
        None
    } else if !view.looked && !view.unavailable() {
        Some(t("inputs.window.looking", "Still looking on the network\u{2026}"))
    } else {
        Some(t("inputs.window.foot", "New inputs show here by themselves"))
    }
}

/// The window's body: the line about a tile's lost input, the grid (or, with nothing found,
/// what that means), and the line about NDI not being installed. The source of a card clicked.
fn window_body(
    ui: &mut egui::Ui,
    state: &mut HomeState,
    (item, in_strip): (Option<&sp_model::MediaItem>, &[&str]),
    thumb: &mut dyn FnMut(ThumbOf) -> Option<(egui::TextureId, bool)>,
) -> Option<String> {
    let room = ui.max_rect();
    let mut top = room.min.y + BODY_OVER;
    let now = item.and_then(sp_model::MediaItem::ndi_source);
    // Its input is gone: said at the top.
    if let (Some(item), Some(source)) = (item, now)
        && !state.ndi.unavailable_for(source)
        && state.ndi.gone(source)
    {
        let line = Rect::from_min_size(pos2(room.min.x, top), vec2(room.width(), 37.0));
        quiet_plate(ui.painter(), line);
        let mark = pos2(line.min.x + 20.0, line.center().y);
        ui.painter().circle_filled(mark, 8.0, crate::studio::CARE);
        ui.painter().text(mark, Align2::CENTER_CENTER, "!", fixed_semibold(9.0), Color32::from_gray(0x11));
        let name = ui.painter().layout_no_wrap(item.name.clone(), semibold(13.0), TEXT);
        let at = pos2(line.min.x + 38.0, line.center().y - name.size().y / 2.0);
        let after = at.x + name.size().x;
        ui.painter().galley(at, name, TEXT);
        let rest = if is_device(source) {
            t(
                "inputs.window.lost.capture",
                ": it gives no picture now. The tile shows it again as soon as it is back; or choose another.",
            )
        } else {
            t(
                "inputs.window.lost",
                ": it isn\u{2019}t sending now. The tile shows it again as soon as it is back; or choose another.",
            )
        };
        let rest = spaced_within(ui, rest, egui::FontId::proportional(13.0), TEXT_DIM, 0.0, line.max.x - 12.0 - after);
        ui.painter().galley(pos2(after, line.center().y - rest.size().y / 2.0), rest, TEXT_DIM);
        top = line.max.y + PART_GAP;
    }
    let sources: Vec<String> = state.ndi.inputs().cloned().collect();
    let not_installed = state.ndi.not_installed();
    let camera = state.camera.says().is_some();
    let line_tall = if not_installed { 44.0 + PART_GAP } else { 0.0 }
        + if camera { crate::camera_access::LINE_HIGH + PART_GAP } else { 0.0 };
    let mut camera_key = None;
    let mut picked = None;
    if sources.is_empty() && camera {
        // No camera can be used, which is likely why nothing is here: that, and its key.
        let middle = Rect::from_min_size(pos2(room.min.x, top), vec2(room.width(), EMPTY_TALL));
        camera_key = crate::camera_access::middle(ui, &state.camera, middle);
        top = middle.max.y + PART_GAP;
    } else if sources.is_empty() {
        let middle = Rect::from_min_size(pos2(room.min.x, top), vec2(room.width(), EMPTY_TALL));
        let head = if not_installed || state.ndi.looked || state.ndi.finder_failure.is_some() {
            t("inputs.window.none", "No video inputs yet")
        } else {
            t("inputs.window.none.looking", "Looking for video inputs\u{2026}")
        };
        let under = t(
            "inputs.window.none.under.all",
            "A camera or computer sending over NDI, a capture card or a USB capture device shows here as soon as it is there.",
        );
        let head = ui.painter().layout_no_wrap(head.to_owned(), semibold(15.0), TEXT);
        // Each of its lines is centred, as the heading over it is.
        let mut under =
            egui::text::LayoutJob::simple(under.to_owned(), egui::FontId::proportional(13.0), TEXT_DIM, 400.0);
        under.halign = egui::Align::Center;
        let under = ui.painter().layout_job(under);
        let tall = head.size().y + 8.0 + under.size().y;
        let y = middle.center().y - tall / 2.0;
        let after = y + head.size().y + 8.0;
        ui.painter().galley(pos2(middle.center().x - head.size().x / 2.0, y), head, TEXT);
        ui.painter().galley(pos2(middle.center().x, after), under, TEXT_DIM);
        top = middle.max.y + PART_GAP;
    } else {
        // The grid: two rows show, more scroll.
        let grid = Rect::from_min_max(pos2(room.min.x, top), pos2(room.max.x, room.max.y - line_tall));
        let rows = sources.len().div_ceil(ACROSS);
        let tall = rows as f32 * (CARD.y + CARD_APART) - CARD_APART + 4.0;
        let mut grid_ui = ui.new_child(egui::UiBuilder::new().max_rect(grid));
        let scroll = egui::scroll_area::ScrollSource::MOUSE_WHEEL | egui::scroll_area::ScrollSource::SCROLL_BAR;
        egui::ScrollArea::vertical().id_salt("video inputs").scroll_source(scroll).auto_shrink([false, false]).show(
            &mut grid_ui,
            |ui| {
                let (whole, _) = ui.allocate_exact_size(vec2(grid.width(), tall), Sense::hover());
                for (place, source) in sources.iter().enumerate() {
                    let at = vec2(
                        (place % ACROSS) as f32 * (CARD.x + CARD_APART),
                        (place / ACROSS) as f32 * (CARD.y + CARD_APART),
                    );
                    let rect = Rect::from_min_size(whole.min + at, CARD);
                    let look = CardLook {
                        in_use: now == Some(source.as_str()),
                        in_strip: item.is_none() && in_strip.contains(&source.as_str()),
                        no_signal: state.ndi.is_stopped(source),
                        not_allowed: state.ndi.why(source).filter(|why| why.is_permission()),
                        changing: item.is_some(),
                    };
                    let texture = if ui.is_rect_visible(rect) {
                        if is_device(source) {
                            state.visible_capture_cards.push(source.clone());
                        }
                        thumb(ThumbOf::Input(source))
                    } else {
                        None
                    };
                    if card(ui, rect, source, texture.map(|(texture, _)| texture), look) {
                        picked = Some(source.clone());
                    }
                }
            },
        );
        top = grid.max.y + PART_GAP;
        if camera {
            let high = crate::camera_access::LINE_HIGH;
            let line = Rect::from_min_size(pos2(room.min.x, top), vec2(room.width(), high));
            quiet_plate(ui.painter(), line);
            camera_key = crate::camera_access::line(ui, &state.camera, line);
            top = line.max.y + PART_GAP;
        }
    }
    if let Some(act) = camera_key {
        state.camera.press(act, &mut state.clear_all_asked);
        ui.ctx().request_repaint();
    }
    if not_installed {
        let line = Rect::from_min_size(pos2(room.min.x, top.min(room.max.y - 44.0 - 4.0)), vec2(room.width(), 44.0));
        quiet_plate(ui.painter(), line);
        let words = crate::ndi_download::install_key();
        let wide = ui.painter().layout_no_wrap(words.to_owned(), crate::studio::medium(12.5), TEXT).size().x + 24.0;
        let key = Rect::from_min_size(pos2(line.max.x - 9.0 - wide, line.center().y - 14.0), vec2(wide, 26.0));
        let (install, face) = kit::key(ui, key, ui.scope_id().with("install ndi"), &kit::Key::small());
        ui.painter().text(face.center(), Align2::CENTER_CENTER, words, crate::studio::medium(12.5), TEXT);
        install.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
        if install
            .hint(t("inputs.window.install.hint", "Get NDI for this computer, so its sources show here."))
            .clicked()
        {
            // The Install NDI window takes this one's place.
            state.ndi_download.open(crate::ndi_download::Place::Home);
            state.choosing_input = None;
        }
        let said = t(
            "inputs.window.not_installed",
            "NDI isn\u{2019}t installed, so cameras and computers on the network don\u{2019}t show here.",
        );
        let room = key.min.x - 14.0 - (line.min.x + 12.0);
        let said = spaced_within(ui, said, egui::FontId::proportional(12.5), TEXT_DIM, 0.0, room);
        ui.painter().galley(pos2(line.min.x + 12.0, line.center().y - said.size().y / 2.0), said, TEXT_DIM);
    }
    picked
}

/// The dark plate of a line in the window: about a lost input, or NDI not being installed.
fn quiet_plate(painter: &egui::Painter, rect: Rect) {
    painter.rect(rect, 9.0, Color32::from_gray(0x0e), Stroke::new(1.0, Color32::from_gray(0x22)), StrokeKind::Inside);
}

/// How a card is drawn, beyond its picture.
#[derive(Clone, Copy, Debug, Default)]
struct CardLook {
    /// The tile the window chooses for shows this one: ringed in orange, with a tick.
    in_use: bool,
    /// A tile in the strip shows it already: a tick.
    in_strip: bool,
    /// It has stopped sending: dark, with NO SIGNAL.
    no_signal: bool,
    /// It is a camera, and this app may not use it (yet): dark, saying that.
    not_allowed: Option<Why>,
    /// The window chooses for a tile (the hover says so).
    changing: bool,
}

/// One input's card, a key: its live picture (16:9, dark with NO SIGNAL when it has none), its
/// name beside its lamp, and how it comes in and from where. True when it is clicked.
fn card(ui: &mut egui::Ui, rect: Rect, source: &str, texture: Option<egui::TextureId>, look: CardLook) -> bool {
    let id = card_id(source);
    let (response, face) = kit::key(ui, rect, id, &kit::Key::small().corner(10.0));
    let live = texture.is_some() && !look.no_signal;
    let painter = ui.painter();
    if look.in_use {
        painter.rect_stroke(face, 10.0, Stroke::new(2.0, kit::HOT), StrokeKind::Outside);
    }
    let wide = face.width() - 14.0;
    let picture = Rect::from_min_size(face.min + vec2(7.0, 7.0), vec2(wide, (wide * 9.0 / 16.0).round()));
    painter.rect_filled(picture, 6.0, Color32::from_gray(0x0c));
    match texture.filter(|_| live) {
        Some(texture) => {
            egui::Image::from_texture((texture, picture.size())).corner_radius(6.0).paint_at(ui, picture);
        }
        None if look.no_signal || look.not_allowed.is_some() => {
            let words = look.not_allowed.map_or_else(|| t("inputs.card.no_signal", "No signal"), why_words);
            let words = words.to_uppercase();
            paint_spaced(ui, picture.center(), Align2::CENTER_CENTER, &words, fixed(10.0), TEXT_FAINT, 0.7);
        }
        None => {}
    }
    let painter = ui.painter();
    painter.rect_stroke(picture, 6.0, Stroke::new(1.0, Color32::from_white_alpha(18)), StrokeKind::Inside);
    if look.in_use || look.in_strip {
        let disc = pos2(picture.max.x - 15.0, picture.min.y + 15.0);
        painter.circle_filled(disc, 9.0, Color32::from_black_alpha(199));
        icons::paint(painter, Icon::Check, Rect::from_center_size(disc, vec2(10.0, 10.0)), Color32::WHITE);
    }
    // Its name beside its lamp, in the layer keys' type.
    let y = picture.max.y + 15.0;
    let lamp = pos2(face.min.x + 13.5, y);
    if live {
        kit::paint_lamp(painter, lamp, 7.0, kit::HOT, 1.0);
    } else {
        painter.circle_filled(lamp, 3.5, Color32::from_gray(0x0c));
        painter.circle_stroke(lamp, 3.5, Stroke::new(1.0, Color32::from_white_alpha(20)));
    }
    let room = face.max.x - 7.0 - (face.min.x + 25.0);
    let name = name_of(source);
    let shown = spaced_within(ui, &name.to_uppercase(), crate::studio::fixed_bold(11.5), TEXT, 0.8, room);
    let cut = shown.elided;
    ui.painter().galley(pos2(face.min.x + 25.0, y - shown.size().y / 2.0), shown, TEXT);
    let from = spaced_within(ui, &comes_from(source), egui::FontId::proportional(11.5), TEXT_DIM, 0.0, room);
    ui.painter().galley(pos2(face.min.x + 25.0, y + 16.0 - from.size().y / 2.0), from, TEXT_DIM);
    let quoted = crate::i18n::quoted(name);
    let mut hint = if look.changing {
        tf("inputs.card.change.hint", "Show {name} in this tile.", &[("name", &quoted)])
    } else {
        tf("inputs.card.add.hint", "Add {name} to the media strip.", &[("name", &quoted)])
    };
    if look.in_use {
        hint = t("inputs.card.in_use.hint", "This tile shows it now.").to_owned();
    } else if look.in_strip {
        hint.push(' ');
        hint.push_str(t("inputs.card.in_strip.hint", "A tile in the strip shows it already."));
    }
    if !needs_ndi(source) {
        hint.push(' ');
        hint.push_str(t("inputs.card.picture_only.hint", "Its picture comes without its sound."));
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    // An NDI source's whole name has its computer's too; a device's is the name already.
    let whole = if needs_ndi(source) { source } else { name };
    response.full_name_and_hint(hint, cut.then_some(whole)).clicked()
}

/// A video input on the screens, as the rows under the preview show it.
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    /// The media item on the Media layer.
    pub item: Uuid,
    /// Its source, as NDI names it.
    pub source: String,
    /// Its sound is off.
    pub muted: bool,
    pub signal: Signal,
    /// When its first picture came since it went on the screens ([`counting_since`]): none
    /// while it has had no picture yet. And for how many whole seconds since then (counted
    /// only while the stats box shows it).
    pub since: Option<std::time::Instant>,
    pub seconds: u64,
    pub stream: crate::ndi_in::Stream,
    /// The meter's bars, each 0 to 1 along.
    pub meter: crate::ndi_in::Meter,
}

/// Whether an input on the screens has a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Live,
    /// Looked for, and not answering yet.
    None,
    /// It was sending and stopped, or NDI can't be used.
    Gone,
}

impl Signal {
    pub fn of(view: &crate::ndi_in::NdiView, source: &str, has_picture: bool) -> Signal {
        if view.unavailable_for(source) || view.is_stopped(source) {
            Signal::Gone
        } else if has_picture {
            Signal::Live
        } else {
            Signal::None
        }
    }
}

/// What a page is told of the picture of the input on the Media layer (`media.input.state`): as
/// it is now, whatever the notices say. `waiting`: the screens still wait for its first picture
/// ([`crate::ndi_in::MediaWait::waits_for`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PageSignal {
    Waiting,
    Showing,
    NoPicture,
}

impl PageSignal {
    pub(crate) fn of(signal: Signal, waiting: bool) -> PageSignal {
        match signal {
            Signal::Live => PageSignal::Showing,
            Signal::None if waiting => PageSignal::Waiting,
            Signal::None | Signal::Gone => PageSignal::NoPicture,
        }
    }

    pub(crate) fn word(self) -> &'static str {
        match self {
            PageSignal::Waiting => "waiting",
            PageSignal::Showing => "showing",
            PageSignal::NoPicture => "none",
        }
    }
}

/// The input whose time on the screens is counted, and since when: its first picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Counting {
    pub item: Uuid,
    pub source: String,
    pub since: std::time::Instant,
}

/// Since when the input on the screens (the tile `item` showing `source`) counts its time
/// there: from its first picture, not from the click that put it on, so nothing counts while
/// its handle says NO SIGNAL. `was` is what was kept before. Once counting it counts on,
/// through a stop in its sending; another tile, or another input chosen for the same tile
/// (Change Input…), starts again at its own first picture.
pub(crate) fn counting_since(
    was: Option<Counting>,
    item: Uuid,
    source: &str,
    signal: Signal,
    now: std::time::Instant,
) -> Option<Counting> {
    match was {
        Some(counted) if counted.item == item && counted.source == source => Some(counted),
        _ => (signal == Signal::Live).then(|| Counting { item, source: source.to_owned(), since: now }),
    }
}

/// What the SOUND key says of itself for an input.
pub(crate) fn sound_hint() -> &'static str {
    t("inputs.sound.hint", "This input\u{2019}s sound, on or off")
}

/// How tall the stats box is: six rows (Source, Signal, On screen, Pictures, Sound, Volume)
/// while the input has a picture; Source, Signal and Volume without.
const STAT_ROW: f32 = 15.0;
const STAT_GAP: f32 = 7.0;
const STAT_PADDING: f32 = 9.0;
const VOLUME_ROW: f32 = 20.0;

/// The rows the box shows of `live`, each its caption and what it says. Rows the app can't
/// fill are left out: no Network (NDI has no call that measures it), no Colour (a capture
/// card's row), and nothing counted while there is no picture.
pub(crate) fn stat_rows(live: &Live) -> Vec<(&'static str, String)> {
    // An NDI source by its whole name, its computer's too; a device by its own.
    let source = if needs_ndi(&live.source) { &live.source } else { name_of(&live.source) };
    let mut rows = vec![(t("inputs.stats.source", "Source"), source.to_owned())];
    let signal = match (live.signal, live.stream.size) {
        (Signal::Live, Some((wide, tall))) => match live.stream.rate {
            Some((n, d)) => tf(
                "inputs.stats.signal.is",
                "{wide} \u{d7} {tall} \u{b7} {rate} a second",
                &[("wide", &wide.to_string()), ("tall", &tall.to_string()), ("rate", &rate_words(n, d))],
            ),
            None => format!("{wide} \u{d7} {tall}"),
        },
        (Signal::Live, None) => t("inputs.stats.signal.coming", "Its picture is coming").to_owned(),
        (Signal::None, _) => t("inputs.stats.signal.none", "No picture yet").to_owned(),
        (Signal::Gone, _) => t("inputs.stats.signal.gone", "It isn\u{2019}t sending now").to_owned(),
    };
    rows.push((t("inputs.stats.signal", "Signal"), signal));
    if live.signal == Signal::Live {
        let on = crate::audio::clock(std::time::Duration::from_secs(live.seconds));
        rows.push((t("inputs.stats.on_screen", "On screen"), on));
        if let Some((received, dropped)) = live.stream.pictures {
            let said = tf(
                "inputs.stats.pictures.are",
                "{received} received \u{b7} {dropped} dropped",
                &[("received", &received.to_string()), ("dropped", &dropped.to_string())],
            );
            rows.push((t("inputs.stats.pictures", "Pictures"), said));
        }
        if let Some((channels, rate)) = live.stream.sound {
            let khz = f64::from(rate) / 1000.0;
            let khz = if khz.fract() == 0.0 { format!("{khz:.0}") } else { format!("{khz:.1}") };
            let said = crate::i18n::tn(
                "inputs.stats.sound.is",
                channels as u64,
                "{n} channel \u{b7} {khz} kHz",
                "{n} channels \u{b7} {khz} kHz",
                &[("khz", &khz)],
            );
            rows.push((t("inputs.stats.sound", "Sound"), said));
        }
    }
    rows
}

/// Pictures a second as it is said: "59.94", "30", "25".
pub(crate) fn rate_words(n: u32, d: u32) -> String {
    let rate = f64::from(n) / f64::from(d.max(1));
    if (rate - rate.round()).abs() < 0.005 { format!("{rate:.0}") } else { format!("{rate:.2}") }
}

/// How tall the open stats box is for `live`.
pub(crate) fn stats_height(live: &Live) -> f32 {
    let rows = stat_rows(live).len() as f32;
    2.0 * STAT_PADDING + rows * (STAT_ROW + STAT_GAP) + VOLUME_ROW
}

/// Where the meter's fixed colours change along a bar: green to 6 dB under full scale (90%),
/// amber to 1 dB under (59/60), red past it, so red means a sample at the very top. (The owner,
/// 11 December: red from 6 dB under lit on every loud word of a full mix that never clipped.)
pub(crate) const METER_STOPS: [f32; 2] = [0.9, 59.0 / 60.0];
const METER_AMBER: Color32 = Color32::from_rgb(0xff, 0xc4, 0x00);

/// The parts of a bar that show at a level (`to`, 0 to 1 along), left to right: each its
/// start, its end and its colour. The colours belong to the scale: a level only uncovers them.
pub(crate) fn meter_parts(to: f32) -> Vec<(f32, f32, Color32)> {
    let to = to.clamp(0.0, 1.0);
    [(0.0, METER_STOPS[0], kit::OK), (METER_STOPS[0], METER_STOPS[1], METER_AMBER), (METER_STOPS[1], 1.0, kit::HOT)]
        .into_iter()
        .filter(|(from, ..)| to > *from)
        .map(|(from, until, colour)| (from, until.min(to), colour))
        .collect()
}

/// The input's row under the preview: its sound meter (a bar a channel, left over right, each
/// with its letter; dark while its sound is off or it has no picture), then the SOUND key.
/// True when the key asked for the sound's other state.
pub(crate) fn row(ui: &mut egui::Ui, live: &Live, row: Rect) -> bool {
    let (sound, clicked) = crate::studio::media_sound_key(ui, row, live.muted, sound_hint());
    let on = live.signal == Signal::Live && !live.muted;
    let meter =
        Rect::from_min_max(pos2(row.min.x + 2.0, row.min.y + 2.0), pos2(sound.min.x - 9.0 - 2.0, row.min.y + 28.0));
    let painter = ui.painter();
    for (at, letter) in ["L", "R"].into_iter().enumerate() {
        let y = meter.center().y + if at == 0 { -5.0 } else { 5.0 };
        let bar = Rect::from_min_max(pos2(meter.min.x + 12.0, y - 3.0), pos2(meter.max.x, y + 3.0));
        let ink = if on { TEXT_DIM } else { TEXT_FAINT };
        painter.text(pos2(meter.min.x, y), Align2::LEFT_CENTER, letter, fixed_semibold(8.0), ink);
        painter.rect(
            bar,
            3.0,
            Color32::from_gray(0x2e),
            Stroke::new(1.0, Color32::from_gray(0x3a)),
            StrokeKind::Inside,
        );
        if on {
            let lit = painter.with_clip_rect(bar);
            for (from, until, colour) in meter_parts(live.meter.bars[at]) {
                let part = Rect::from_min_max(
                    pos2(bar.min.x + bar.width() * from, bar.min.y),
                    pos2(bar.min.x + bar.width() * until, bar.max.y),
                );
                let corner = egui::CornerRadius {
                    nw: if from == 0.0 { 3 } else { 0 },
                    sw: if from == 0.0 { 3 } else { 0 },
                    ne: if until >= 1.0 { 3 } else { 0 },
                    se: if until >= 1.0 { 3 } else { 0 },
                };
                lit.rect_filled(part, corner, colour);
            }
        }
    }
    let about = match (live.signal, live.muted) {
        (Signal::Live, false) => t("inputs.meter.hint", "How loud its sound is now, left over right"),
        (Signal::Live, true) => t("inputs.meter.off", "Its sound is off"),
        _ => t("inputs.meter.none", "Nothing is coming in"),
    };
    ui.interact(meter, ui.scope_id().with("input meter"), Sense::hover()).status(about);
    clicked
}

/// The bar under the input's row: its lamp and LIVE (No signal or Gone, with a dark lamp), how
/// it comes in and from where, and at the right STATS or HIDE with its arrow. True on a click.
pub(crate) fn handle(ui: &egui::Ui, live: &Live, row: Rect, open: bool) -> bool {
    let id = egui::Id::unique("input stats");
    let response = ui
        .interact(row, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .hint(t("inputs.stats.hint", "Show or hide what is known about this input\u{2019}s feed"));
    let hovered = response.hovered();
    let corner = egui::CornerRadius { nw: 8, ne: 8, sw: if open { 0 } else { 8 }, se: if open { 0 } else { 8 } };
    let fill = if open || hovered { Color32::from_gray(0x1c) } else { Color32::from_gray(0x15) };
    ui.painter().rect(row, corner, fill, Stroke::new(1.0, crate::studio::VIDEO_EDGE), StrokeKind::Inside);
    let y = row.center().y;
    let lit = (live.signal == Signal::Live).then_some(kit::HOT);
    kit::lamp(ui, pos2(row.min.x + 12.0, y), 6.0, id, lit, kit::Pace::Lamp);
    let font = fixed_semibold(9.5);
    let state = match live.signal {
        Signal::Live => t("inputs.live", "Live"),
        Signal::None => t("inputs.no_signal", "No signal"),
        Signal::Gone => t("inputs.gone", "Gone"),
    };
    let name = paint_spaced(
        ui,
        pos2(row.min.x + 23.0, y),
        Align2::LEFT_CENTER,
        &state.to_uppercase(),
        font.clone(),
        TEXT,
        0.57,
    );
    let (words, icon) = if open {
        (t("videocontrols.hide", "HIDE"), Icon::ChevronUp)
    } else {
        (t("inputs.stats", "Stats"), Icon::ChevronDown)
    };
    let ink = if hovered { TEXT } else { TEXT_DIM };
    let arrow = Rect::from_min_size(pos2(row.max.x - 9.0 - 13.0, y - 6.5), vec2(13.0, 13.0));
    icons::paint(ui.painter(), icon, arrow, ink);
    let said = paint_spaced(
        ui,
        pos2(arrow.min.x - 8.0, y),
        Align2::RIGHT_CENTER,
        &words.to_uppercase(),
        font.clone(),
        ink,
        0.57,
    );
    let dot =
        paint_spaced(ui, pos2(name.max.x + 8.0, y), Align2::LEFT_CENTER, "\u{b7}", font.clone(), TEXT_FAINT, 0.57);
    let room = said.min.x - 8.0 - (dot.max.x + 8.0);
    let from = spaced_within(ui, &comes_from(&live.source).to_uppercase(), font, TEXT_FAINT, 0.57, room);
    ui.painter().galley(pos2(dot.max.x + 8.0, y - from.size().y / 2.0), from, TEXT_FAINT);
    clicked_by_pointer(&response)
}

/// The box under the input's bar: its rows of a caption and a value, then VOLUME, the level
/// every video plays at (`level`). The level asked for, when the fader moved.
pub(crate) fn stats(ui: &egui::Ui, live: &Live, level: u8, panel: Rect) -> Option<u8> {
    let corner = egui::CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 };
    ui.painter().rect(
        panel,
        corner,
        Color32::from_gray(16),
        Stroke::new(1.0, crate::studio::VIDEO_EDGE),
        StrokeKind::Inside,
    );
    let id = ui.scope_id().with("input stats box");
    let inside = panel.shrink(STAT_PADDING);
    let mut top = inside.min.y;
    for (caption, value) in stat_rows(live) {
        let row = Rect::from_min_size(pos2(inside.min.x, top), vec2(inside.width(), STAT_ROW));
        let after = crate::studio::video_caption(ui, row, caption);
        let field = row.with_min_x(after);
        let said = spaced_within(ui, &value, fixed(11.5), TEXT, 0.0, field.width());
        let cut = said.elided;
        ui.painter().galley(pos2(field.min.x, field.center().y - said.size().y / 2.0), said, TEXT);
        if cut {
            ui.interact(row, id.with(caption), Sense::hover()).full_name(value);
        }
        top += STAT_ROW + STAT_GAP;
    }
    let row = Rect::from_min_size(pos2(inside.min.x, top), vec2(inside.width(), VOLUME_ROW));
    let caption = crate::studio::video_caption_about(
        ui,
        row,
        id,
        t("videocontrols.volume", "VOLUME"),
        t("settings.sound.video_level.hint", "How loud every video plays: one level for them all"),
    );
    crate::studio::video_volume(ui, level, live.muted, row.with_min_x(caption))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ndi_in::{Meter, NdiView, Stream, meter_place};

    /// What a frame of the window drew: its frame, its words, and its dark discs (the ticks).
    #[derive(Default)]
    struct Drawn {
        frame: Option<Rect>,
        words: Vec<String>,
        ticks: usize,
    }

    fn walk(shape: &egui::Shape, drawn: &mut Drawn) {
        match shape {
            egui::Shape::Rect(rect) if rect.fill == Color32::from_gray(0x15) && rect.rect.width() > 700.0 => {
                drawn.frame = Some(rect.rect);
            }
            egui::Shape::Circle(circle) if circle.fill == Color32::from_black_alpha(199) && circle.radius == 9.0 => {
                drawn.ticks += 1;
            }
            egui::Shape::Text(text) => drawn.words.push(text.galley.text().to_owned()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, drawn)),
            _ => {}
        }
    }

    fn frame(ctx: &egui::Context, show: &Show, state: &mut HomeState, events: Vec<egui::Event>) -> Drawn {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))),
            events,
            ..Default::default()
        };
        let output = ctx.run_ui(raw, |ui| window(ui, show, state, &mut |_| None));
        let mut drawn = Drawn::default();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut drawn));
        output.drop_without_applying_deltas();
        drawn
    }

    fn settled(ctx: &egui::Context, show: &Show, state: &mut HomeState) -> Drawn {
        (0..3).map(|_| frame(ctx, show, state, Vec::new())).last().expect("three frames")
    }

    fn found(names: &[&str]) -> NdiView {
        NdiView { sources: names.iter().map(|name| (*name).to_owned()).collect(), looked: true, ..NdiView::default() }
    }

    fn not_installed() -> NdiView {
        // What `Inputs::sync` says without a runtime: nothing found, and why.
        let mut inputs = crate::ndi_in::Inputs::default();
        inputs.sync(&[], (None, None, None), true, false, &[], &[]).0
    }

    fn input(name: &str, source: Option<&str>) -> sp_model::MediaItem {
        let settings = sp_model::NdiMedia { source: source.map(str::to_owned), muted: false };
        sp_model::MediaItem::ndi(Uuid::new_v4(), name.to_owned(), settings)
    }

    fn open(view: NdiView, item: Option<Uuid>) -> HomeState {
        HomeState { ndi: view, choosing_input: Some(Choosing { item }), ..HomeState::default() }
    }

    #[test]
    fn the_window_is_the_same_size_with_many_sources_none_and_ndi_not_installed() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ctx = egui::Context::default();
            crate::studio::apply_style(&ctx);
            let show = Show::new(Vec::new());
            let many: Vec<String> = (1..=11).map(|n| format!("STREAM-PC (Camera {n})")).collect();
            let many: Vec<&str> = many.iter().map(String::as_str).collect();
            let mut size = None;
            for (what, view, says) in [
                ("many", found(&many), "NEW INPUTS SHOW HERE BY THEMSELVES"),
                ("one", found(&["STREAM-PC (Camera 1)"]), "CAMERA 1"),
                ("none", found(&[]), "No video inputs yet"),
                ("looking", NdiView::default(), "Looking for video inputs\u{2026}"),
                ("not installed", not_installed(), "Install NDI\u{2026}"),
            ] {
                let mut state = open(view, None);
                let drawn = settled(&ctx, &show, &mut state);
                let frame = drawn.frame.unwrap_or_else(|| panic!("the window's frame, {what}"));
                assert!(drawn.words.iter().any(|words| words == says), "{what} says {says:?}: {:?}", drawn.words);
                assert!((frame.width() - WINDOW.x).abs() < 2.5, "{what}: {} wide", frame.width());
                assert_eq!(*size.get_or_insert(frame.size()), frame.size(), "{what}");
            }
            // Opened for a tile whose input is gone, with the line that says so: the same size.
            let mut show = Show::new(Vec::new());
            let tile = input("Camera 1", Some("STREAM-PC (Camera 1)"));
            let id = tile.id;
            show.add_media(tile);
            let mut state = open(found(&["STREAM-PC (Pulpit)"]), Some(id));
            let drawn = settled(&ctx, &show, &mut state);
            assert_eq!(size, drawn.frame.map(|frame| frame.size()));
            assert!(
                drawn.words.iter().any(|words| words == "CHOOSE THE INPUT FOR \u{201c}CAMERA 1\u{201d}"),
                "{:?}",
                drawn.words
            );
            assert!(drawn.words.iter().any(|words| words.starts_with(": it isn\u{2019}t sending now.")));
        });
    }

    /// Cameras refused: the window says so with a key, under the cards or where they would be, in
    /// the same room; a refused camera's card says that too, not that it sends no signal.
    #[test]
    fn a_refused_camera_is_said_in_the_window_with_the_key_to_its_settings() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ctx = egui::Context::default();
            crate::studio::apply_style(&ctx);
            let show = Show::new(Vec::new());
            let usb = sp_model::capture_source("usb", "Desk Camera", "0x1");
            let with_camera = |mut view: NdiView| {
                view.devices = vec![usb.clone()];
                view.devices_looked = true;
                view.troubled = vec![(usb.clone(), Why::Refused)];
                view
            };
            for (what, view, card) in [
                ("a camera", with_camera(NdiView::default()), true),
                ("and NDI isn't installed", with_camera(not_installed()), true),
                ("nothing found", found(&[]), false),
            ] {
                let mut state = open(view, None);
                let before = settled(&ctx, &show, &mut state).frame.map(|frame| frame.size());
                state.camera = crate::camera_access::Help::refused();
                let drawn = settled(&ctx, &show, &mut state);
                assert_eq!(drawn.frame.map(|frame| frame.size()), before, "{what}");
                let said = |wanted: &str| drawn.words.iter().any(|words| words.contains(wanted));
                assert!(said("Open Camera Settings") && !said("NO SIGNAL"), "{what}: {:?}", drawn.words);
                assert_eq!(said("NOT ALLOWED"), card, "{what}: {:?}", drawn.words);
                assert!(!state.camera.opens(), "{what}: only a press opens them");
            }
        });
    }

    #[test]
    fn one_click_on_a_card_adds_a_set_tile_named_after_the_source_and_closes_the_window() {
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let show = Show::new(Vec::new());
        let mut state = open(found(&["STREAM-PC (Camera 1)", "LOBBY-MAC (Lobby Screen)"]), None);
        settled(&ctx, &show, &mut state);
        let card = ctx.read_response(card_id("LOBBY-MAC (Lobby Screen)")).expect("its card").rect;
        assert!((card.width() - CARD.x).abs() < 0.01 && (card.height() - CARD.y - 2.0).abs() < 0.01, "{card:?}");
        for events in crate::studio::tests::click_frames(card.center(), egui::PointerButton::Primary) {
            frame(&ctx, &show, &mut state, events);
        }
        assert_eq!(state.media_request, Some(MediaRequest::AddInput("LOBBY-MAC (Lobby Screen)".to_owned())));
        assert_eq!(state.choosing_input, None, "the window closed");
        // The tile it makes has its input, and its input's own name.
        let settings = sp_model::NdiMedia { source: Some("LOBBY-MAC (Lobby Screen)".to_owned()), muted: false };
        assert_eq!(crate::media::NdiEntry::usual_name(&settings), "Lobby Screen");
        // Cancel and Escape close it and ask for nothing.
        let mut state = open(found(&["STREAM-PC (Camera 1)"]), None);
        settled(&ctx, &show, &mut state);
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &show, &mut state, vec![escape]);
        assert_eq!((state.choosing_input, state.media_request.clone()), (None, None));
    }

    /// This computer's cameras and capture cards are cards in the same grid, after the
    /// network's; each says how it is connected and which device it is; and one click
    /// adds a tile named after the device. With NDI not installed they still show.
    #[test]
    fn this_computers_devices_are_cards_after_the_networks_and_one_click_adds_a_tile() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ctx = egui::Context::default();
            crate::studio::apply_style(&ctx);
            let show = Show::new(Vec::new());
            let usb = sp_model::capture_source("usb", "USB Capture HDMI", "usb id");
            let card_in = sp_model::capture_source("card", "Capture Card 4K", "card id");
            let devices = vec![usb.clone(), card_in.clone()];
            let view = NdiView { devices: devices.clone(), devices_looked: true, ..found(&["STREAM-PC (Camera 1)"]) };
            assert_eq!(view.inputs().collect::<Vec<_>>(), ["STREAM-PC (Camera 1)", usb.as_str(), card_in.as_str()]);
            let mut state = open(view, None);
            let drawn = settled(&ctx, &show, &mut state);
            for words in [
                "CAMERA 1",
                "NDI \u{b7} STREAM-PC",
                "USB CAPTURE HDMI",
                "USB \u{b7} USB Capture HDMI",
                "Card \u{b7} Capture Card 4K",
            ] {
                assert!(drawn.words.iter().any(|said| said == words), "{words}: {:?}", drawn.words);
            }
            // In the grid's order: the network's, then this computer's.
            let x = |source: &str| ctx.read_response(card_id(source)).expect("its card").rect.min.x;
            assert!(x("STREAM-PC (Camera 1)") < x(&usb) && x(&usb) < x(&card_in));
            let card = ctx.read_response(card_id(&usb)).expect("its card").rect;
            for events in crate::studio::tests::click_frames(card.center(), egui::PointerButton::Primary) {
                frame(&ctx, &show, &mut state, events);
            }
            assert_eq!(state.media_request, Some(MediaRequest::AddInput(usb.clone())));
            assert_eq!(state.choosing_input, None, "the window closed");
            let settings = sp_model::NdiMedia { source: Some(usb.clone()), muted: false };
            assert_eq!(crate::media::NdiEntry::usual_name(&settings), "USB Capture HDMI");

            // NDI not installed: the devices still show, over the line that says so.
            let mut state = open(NdiView { devices, devices_looked: true, ..not_installed() }, None);
            let drawn = settled(&ctx, &show, &mut state);
            for words in ["USB CAPTURE HDMI", "Install NDI\u{2026}", "NEW INPUTS SHOW HERE BY THEMSELVES"] {
                assert!(drawn.words.iter().any(|said| said == words), "{words}: {:?}", drawn.words);
            }
            // Nothing at all: what could show here, capture devices among them.
            let mut state = open(found(&[]), None);
            let drawn = settled(&ctx, &show, &mut state);
            assert!(
                drawn.words.iter().any(|said| said.contains("a capture card or a USB capture device")),
                "{:?}",
                drawn.words
            );

            // A tile whose device was taken out, opened to change it: the line at the top.
            let mut show = Show::new(Vec::new());
            let tile = input("Pulpit camera", Some(&usb));
            let id = tile.id;
            show.add_media(tile);
            let mut state = open(NdiView { devices_looked: true, ..found(&["STREAM-PC (Camera 1)"]) }, Some(id));
            let drawn = settled(&ctx, &show, &mut state);
            assert!(drawn.words.iter().any(|said| said.starts_with(": it gives no picture now.")), "{:?}", drawn.words);
        });
    }

    /// A capture input is picture only: where an NDI source says its computer it says its device,
    /// its tile's badge never says muted, and under the preview it reads as its device.
    #[test]
    fn a_capture_input_says_it_is_picture_only() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let usb = sp_model::capture_source("usb", "USB Capture HDMI", "usb id");
            assert_eq!(comes_from(&usb), "USB \u{b7} USB Capture HDMI");
            assert_eq!(comes_from(&sp_model::capture_source("builtin", "Camera", "x")), "Built in \u{b7} Camera");
            assert_eq!(comes_from(&sp_model::capture_source("other", "Virtual", "x")), "Camera \u{b7} Virtual");
            assert_eq!(name_of(&usb), "USB Capture HDMI");
            let mut item = input("USB Capture HDMI", Some(&usb));
            let view = NdiView { devices: vec![usb.clone()], devices_looked: true, ..NdiView::default() };
            assert_eq!(badge(&view, &item), Some(("USB".to_owned(), true)));
            item.ndi.as_mut().expect("an input").muted = true;
            assert_eq!(badge(&view, &item), Some(("USB".to_owned(), true)), "it has no sound to mute");
            assert_eq!(Signal::of(&view, &usb, true), Signal::Live);
            let stopped = NdiView { stopped: vec![usb.clone()], ..view };
            assert_eq!(Signal::of(&stopped, &usb, true), Signal::Gone);
        });
    }

    #[test]
    fn a_source_already_in_the_strip_has_a_tick_and_a_tiles_own_is_the_one_changed() {
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let mut show = Show::new(Vec::new());
        let tile = input("Camera 1", Some("STREAM-PC (Camera 1)"));
        let id = tile.id;
        show.add_media(tile);
        let sources = ["STREAM-PC (Camera 1)", "STREAM-PC (Pulpit)"];
        let mut state = open(found(&sources), None);
        assert_eq!(settled(&ctx, &show, &mut state).ticks, 1, "one tick: Camera 1 is in the strip");
        let mut state = open(found(&sources), None);
        assert_eq!(settled(&ctx, &Show::new(Vec::new()), &mut state).ticks, 0, "none with an empty strip");
        // Opened for the tile: its own input has the tick, and a click on another changes it.
        let mut state = open(found(&sources), Some(id));
        assert_eq!(settled(&ctx, &show, &mut state).ticks, 1);
        let card = ctx.read_response(card_id("STREAM-PC (Pulpit)")).expect("its card").rect;
        for events in crate::studio::tests::click_frames(card.center(), egui::PointerButton::Primary) {
            frame(&ctx, &show, &mut state, events);
        }
        assert_eq!(state.media_request, Some(MediaRequest::NdiSource(id, "STREAM-PC (Pulpit)".to_owned())));
        assert_eq!(state.choosing_input, None);
    }

    #[test]
    fn change_input_renames_only_a_name_that_is_still_the_old_sources() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (old, new) = ("STREAM-PC (Camera 1)", "LOBBY-MAC (Lobby Screen)");
            assert_eq!(name_after_change("Camera 1", Some(old), new), "Lobby Screen");
            assert_eq!(name_after_change("Pulpit, wide", Some(old), new), "Pulpit, wide");
            // With no input chosen yet, the name such an item was made with counts as unset.
            assert_eq!(name_after_change("NDI Source", None, new), "Lobby Screen");
            assert_eq!(name_after_change("Baptistry", None, new), "Baptistry");
        });
    }

    #[test]
    fn an_unset_name_given_in_one_language_is_still_unset_in_another() {
        use crate::i18n::{Language, with_language};
        let new = "LOBBY-MAC (Lobby Screen)";
        let unset = sp_model::NdiMedia { source: None, muted: false };
        // The name an item with no input chosen is given, in each language.
        let given: Vec<(Language, String)> = Language::ALL
            .into_iter()
            .map(|language| (language, with_language(language, || unset_name().to_owned())))
            .collect();
        let different: std::collections::HashSet<&str> = given.iter().map(|(_, name)| name.as_str()).collect();
        assert!(different.len() > 1, "the name is worded differently in some language: {given:?}");
        for (was, name) in &given {
            for (now, _) in &given {
                with_language(*now, || {
                    // Choosing an input gives the tile its input's name.
                    assert_eq!(name_after_change(name, None, new), "Lobby Screen", "given in {was:?}, now {now:?}");
                    // Saving the bin doesn't keep it as a name somebody typed.
                    let item = sp_model::MediaItem::ndi(Uuid::new_v4(), name.clone(), unset.clone());
                    let saved = crate::media::List::from_bin(&[item], Vec::new(), &Default::default());
                    assert_eq!(saved.ndi[0].name, None, "given in {was:?}, saved in {now:?}");
                });
            }
        }
        // A name somebody typed is kept, and so is a set input's own.
        with_language(Language::English, || {
            let typed = sp_model::MediaItem::ndi(Uuid::new_v4(), "Baptistry".to_owned(), unset.clone());
            let saved = crate::media::List::from_bin(&[typed], Vec::new(), &Default::default());
            assert_eq!(saved.ndi[0].name.as_deref(), Some("Baptistry"));
            // An input chosen, and the unset name typed for it by hand: that is a typed name.
            let set = sp_model::NdiMedia { source: Some(new.to_owned()), muted: false };
            let named = sp_model::MediaItem::ndi(Uuid::new_v4(), "NDI Source".to_owned(), set);
            let saved = crate::media::List::from_bin(&[named], Vec::new(), &Default::default());
            assert_eq!(saved.ndi[0].name.as_deref(), Some("NDI Source"));
        });
    }

    #[test]
    fn an_old_item_with_no_source_loads_and_its_tile_says_no_input_chosen() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let id = Uuid::new_v4();
            let text = serde_json::json!({"entries": [], "ndi": [{"id": id, "position": 0}]}).to_string();
            let list: crate::media::List = serde_json::from_str(&text).expect("an older list reads");
            let item = list.ndi[0].clone().item();
            assert_eq!((item.id, item.name.as_str(), item.ndi_source()), (id, "NDI Source", None));
            let view = found(&["STREAM-PC (Camera 1)"]);
            assert_eq!(badge(&view, &item), Some(("No input chosen".to_owned(), false)));
            assert_eq!(dark_hint(&view, &item).as_deref(), Some("No input chosen. Click to choose one."));
            // Saved again it is as it was: no name of its own is written for it.
            let again = crate::media::List::from_bin(std::slice::from_ref(&item), Vec::new(), &Default::default());
            assert_eq!(again.ndi[0].name, None);
            // A name typed for a tile is kept, and read back.
            let named = sp_model::MediaItem { name: "Baptistry".to_owned(), ..item };
            let kept = crate::media::List::from_bin(&[named], Vec::new(), &Default::default());
            assert_eq!(kept.ndi[0].name.as_deref(), Some("Baptistry"));
            assert_eq!(kept.ndi[0].clone().item().name, "Baptistry");
        });
    }

    #[test]
    fn a_tiles_badge_says_how_it_comes_in_or_why_it_has_no_picture() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let source = "STREAM-PC (Camera 1)";
            let mut item = input("Camera 1", Some(source));
            let mut view = found(&[source]);
            assert_eq!(badge(&view, &item), Some(("NDI".to_owned(), true)));
            assert_eq!(dark_hint(&view, &item), None);
            item.ndi.as_mut().expect("an input").muted = true;
            assert_eq!(badge(&view, &item), Some(("NDI \u{b7} muted".to_owned(), true)));
            view.stopped.push(source.to_owned());
            assert_eq!(badge(&view, &item), Some(("Not sending".to_owned(), false)));
            assert!(dark_hint(&view, &item).expect("says why").contains("again by itself"));
            assert_eq!(badge(&not_installed(), &item), Some(("NDI not installed".to_owned(), false)));
            // A picture or a video has no badge of this kind.
            let picture = sp_model::MediaItem::new("Hills.jpg".to_owned(), "/media/Hills.jpg".into());
            assert_eq!(badge(&view, &picture), None);
        });
    }

    #[test]
    fn the_meters_colour_stops_are_fixed_and_a_quiet_level_shows_only_green() {
        // A quiet channel: a short green bar.
        assert_eq!(meter_parts(0.3), [(0.0, 0.3, kit::OK)]);
        // A full mix: still all green.
        assert_eq!(meter_parts(0.8), [(0.0, 0.8, kit::OK)]);
        // Louder: green to its stop, then as much amber as the level uncovers.
        assert_eq!(meter_parts(0.95), [(0.0, 0.9, kit::OK), (0.9, 0.95, METER_AMBER)]);
        // At the top: all three, each where it always is.
        assert_eq!(
            meter_parts(1.0),
            [(0.0, 0.9, kit::OK), (0.9, METER_STOPS[1], METER_AMBER), (METER_STOPS[1], 1.0, kit::HOT)]
        );
        assert!(meter_parts(0.0).is_empty());
        // The stops in decibels: amber from 6 below full scale, red from 1 below.
        let level = |db: f32| 10f32.powf(db / 20.0);
        assert!((meter_place(level(-6.0)) - METER_STOPS[0]).abs() < 0.001);
        assert!((meter_place(level(-1.0)) - METER_STOPS[1]).abs() < 0.001);
        // Loud peaks that don't clip show no red: 3 dB and 1.5 dB under the top.
        for db in [-3.0, -1.5] {
            let parts = meter_parts(meter_place(level(db)));
            assert!(parts.iter().all(|(.., colour)| *colour != kit::HOT), "{db} dB: {parts:?}");
        }
        // A sample at the top, or past it (NDI's sound may go past ±1), shows red.
        assert_eq!(meter_parts(meter_place(level(0.0))).last().map(|part| part.2), Some(kit::HOT));
        assert_eq!(meter_parts(meter_place(2.0)).last().map(|part| part.2), Some(kit::HOT));
        assert_eq!(
            (meter_place(0.0), meter_place(level(-70.0)), meter_place(1.0), meter_place(2.0)),
            (0.0, 0.0, 1.0, 1.0)
        );
        // Each channel has its own level; a bar rises at once and falls back slowly.
        let meter = Meter::default().after([level(-30.0), level(-3.0)], std::time::Duration::ZERO);
        assert!((meter.bars[0] - 0.5).abs() < 0.001 && meter.bars[1] > 0.9, "{meter:?}");
        let later = meter.after([0.0, 0.0], std::time::Duration::from_millis(100));
        assert!(later.bars[0] < meter.bars[0] && later.bars[0] > 0.4, "{later:?}");
        assert_eq!(meter.after([0.0, 0.0], std::time::Duration::from_secs(5)).bars, [0.0; 2]);
    }

    fn live(signal: Signal) -> Live {
        Live {
            item: Uuid::new_v4(),
            source: "STREAM-PC (Camera 1)".to_owned(),
            muted: false,
            signal,
            since: Some(std::time::Instant::now()),
            seconds: 63,
            stream: Stream {
                size: Some((1920, 1080)),
                rate: Some((60000, 1001)),
                pictures: Some((180, 0)),
                sound: Some((2, 48000)),
                format: None,
            },
            meter: Meter::default(),
        }
    }

    #[test]
    fn the_stats_rows_the_app_fills_are_there_and_no_network_or_colour_row() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let rows = stat_rows(&live(Signal::Live));
            assert_eq!(
                rows,
                [
                    ("Source", "STREAM-PC (Camera 1)".to_owned()),
                    ("Signal", "1920 \u{d7} 1080 \u{b7} 59.94 a second".to_owned()),
                    ("On screen", "1:03".to_owned()),
                    ("Pictures", "180 received \u{b7} 0 dropped".to_owned()),
                    ("Sound", "2 channels \u{b7} 48 kHz".to_owned()),
                ]
            );
            assert!(!rows.iter().any(|(caption, _)| ["Network", "Colour"].contains(caption)));
            // A row the stream hasn't filled is left out, not made up.
            let bare = Live { stream: Stream::default(), ..live(Signal::Live) };
            let captions: Vec<_> = stat_rows(&bare).into_iter().map(|(caption, _)| caption).collect();
            assert_eq!(captions, ["Source", "Signal", "On screen"]);
            // With no picture nothing is counted: where it comes from, and why there is none.
            let gone = stat_rows(&live(Signal::Gone));
            assert_eq!(gone.len(), 2);
            assert_eq!(gone[1], ("Signal", "It isn\u{2019}t sending now".to_owned()));
            assert_eq!(
                (rate_words(30, 1), rate_words(30000, 1001), rate_words(25, 1)),
                ("30".into(), "29.97".into(), "25".into())
            );
            // The box draws those rows and VOLUME, the one level for all video, under them.
            let ctx = egui::Context::default();
            crate::studio::apply_style(&ctx);
            let now = live(Signal::Live);
            let mut words = Drawn::default();
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let panel = Rect::from_min_size(pos2(20.0, 20.0), vec2(316.0, stats_height(&now)));
                stats(ui, &now, 80, panel);
            });
            output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut words));
            output.drop_without_applying_deltas();
            for caption in ["SOURCE", "SIGNAL", "ON SCREEN", "PICTURES", "SOUND", "VOLUME"] {
                assert!(words.words.iter().any(|said| said == caption), "{caption}: {:?}", words.words);
            }
            assert!(!words.words.iter().any(|said| said == "NETWORK" || said == "COLOUR"));
        });
    }

    #[test]
    fn the_handle_says_live_no_signal_or_gone_and_where_the_input_comes_from() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ctx = egui::Context::default();
            crate::studio::apply_style(&ctx);
            for (signal, says, open) in
                [(Signal::Live, "LIVE", false), (Signal::None, "NO SIGNAL", false), (Signal::Gone, "GONE", true)]
            {
                let now = live(signal);
                let mut drawn = Drawn::default();
                let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    handle(ui, &now, Rect::from_min_size(pos2(20.0, 20.0), vec2(316.0, 26.0)), open);
                });
                output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut drawn));
                output.drop_without_applying_deltas();
                for words in [says, "NDI \u{b7} STREAM-PC", if open { "HIDE" } else { "STATS" }] {
                    assert!(drawn.words.iter().any(|said| said == words), "{words}: {:?}", drawn.words);
                }
            }
            let view = found(&["STREAM-PC (Camera 1)"]);
            assert_eq!(Signal::of(&view, "STREAM-PC (Camera 1)", true), Signal::Live);
            assert_eq!(Signal::of(&view, "STREAM-PC (Camera 1)", false), Signal::None);
            let stopped = NdiView { stopped: vec!["STREAM-PC (Camera 1)".to_owned()], ..view };
            assert_eq!(Signal::of(&stopped, "STREAM-PC (Camera 1)", true), Signal::Gone);
        });
    }
}
