//! The one row over the media, the head of the media panel: which media the strip shows (All
//! Media or one media playlist, with that playlist's own jobs), Hide and Show, Undo and Redo,
//! Transitions (how slides and media go on, and what Next does at a song's end) and View (how
//! the slides are drawn, and their size). With it, the parts of the strip the same design
//! brought: the Add tile after the last tile, a video's badge, and a tile's menu under its
//! three headings.
//!
//! Nothing in the row moves when a playlist is chosen, the strip is hidden or a setting
//! changes: each key is as wide as the widest thing it can say.

use egui::{Color32, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sp_engine::Show;
use sp_model::{Transition, TransitionKind, VideoEnd};

use crate::home::{HomeState, MediaRequest, SlideView};
use crate::i18n::{t, tf};
use crate::icons::{self, Icon};
use crate::kit;
use crate::quick_help::Hint;
use crate::studio::{
    CARD, LINE, MEDIA_PICTURE, RADIUS, TEXT, TEXT_DIM, TEXT_FAINT, clicked_by_pointer, fixed, spaced, spaced_within,
    widest,
};

/// How tall the row is: its keys are 26, in the middle of it; Undo and Redo fill it.
pub(crate) const ROW: f32 = 30.0;
/// How tall a key of the row is, and how far apart the keys are.
const KEY: f32 = 26.0;
const APART: f32 = 8.0;
/// The widest the name in the first key gets: a longer one is cut short with "…".
const NAME_ROOM: f32 = 180.0;
/// How wide Undo and Redo are, each.
const UNDO: f32 = 30.0;

/// The widths of the slide tiles View › Size offers: Small, Medium and Large.
pub(crate) const SLIDE_SIZES: [u16; 3] = [150, 210, 280];

/// The row's keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RowKey {
    Picker,
    Fold,
    Undo,
    Redo,
    Transitions,
    View,
}

/// What a key of the row goes by.
pub(crate) fn key_id(key: RowKey) -> egui::Id {
    egui::Id::unique(("media row", key))
}

/// The field the first key becomes while its playlist's name is typed (Rename).
pub(crate) fn rename_id() -> egui::Id {
    egui::Id::unique("media row rename")
}

/// The window Transitions › Another… opens: every transition for the slides, and its settings.
fn slides_picker_id() -> egui::Id {
    egui::Id::unique("media row slides transition")
}

/// What of a media playlist is typed in the first key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Typed {
    Name,
    /// How long it shows each picture (Each Picture > Another Time…).
    Seconds,
}

/// Which media playlist's name, or time, is being typed in the first key, and whether the field
/// has been given the keyboard yet.
#[derive(Clone, Copy)]
struct Renaming {
    playlist: sp_model::Uuid,
    what: Typed,
    begun: bool,
}

/// Starts typing the media playlist's name in the first key, all of it picked.
pub(crate) fn rename(ctx: &egui::Context, playlist: sp_model::Uuid) {
    type_in_key(ctx, playlist, Typed::Name);
}

fn type_in_key(ctx: &egui::Context, playlist: sp_model::Uuid, what: Typed) {
    ctx.data_mut(|data| data.insert_temp(rename_id(), Renaming { playlist, what, begun: false }));
}

/// Where the row's keys are, for a row `wide`: the name key is as wide as the longest name it
/// can say (no wider than [`NAME_ROOM`] for the name); in a row too narrow for everything,
/// Undo and Redo go first (they are in the Edit menu too), and then the name key narrows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Places {
    pub picker: f32,
    pub fold: f32,
    pub undo: bool,
    pub transitions: f32,
    pub view: f32,
}

impl Places {
    /// The width of everything, with the gaps between, without the room in the middle.
    pub fn needs(&self) -> f32 {
        self.picker
            + APART
            + self.fold
            + APART
            + if self.undo { 2.0 * UNDO + 2.0 * APART } else { 0.0 }
            + self.transitions
            + APART
            + self.view
    }

    /// These places in a row `wide`: whole where they fit; else without Undo and Redo, and the
    /// name key narrower, down to its least. In a row narrower than that too (long words in a
    /// window under its least size) the three other keys give up the rest in equal shares,
    /// the room round their words first ([`word_key`]), so no key ever stands on another.
    fn within(self, wide: f32) -> Self {
        if self.needs() <= wide {
            return self;
        }
        let without = Self { undo: false, ..self };
        let over = (without.needs() - wide).max(0.0);
        let narrow = Self { picker: (without.picker - over).max(menu_key_wide(30.0)), ..without };
        let each = (narrow.needs() - wide).max(0.0) / 3.0;
        Self {
            fold: (narrow.fold - each).max(0.0),
            transitions: (narrow.transitions - each).max(0.0),
            view: (narrow.view - each).max(0.0),
            ..narrow
        }
    }
}

/// How much of the room round its words a key gives up, at most, when it is narrower than
/// its words want: 4 before them and 4 after.
const TIGHTER: f32 = 8.0;

/// A menu key's width for words `words` wide: 10 before, then 6, the chevron's 13 and 7.
fn menu_key_wide(words: f32) -> f32 {
    10.0 + words + 6.0 + 13.0 + 7.0
}

/// The face of the row's keys: ordinary words on a key, as the kit's word keys and menu keys.
fn key_font() -> FontId {
    crate::studio::medium(12.5)
}

fn all_media() -> &'static str {
    t("media.all", "All Media")
}

fn shown_name(name: &str) -> &str {
    if name.trim().is_empty() { t("left.untitled", "Untitled") } else { name }
}

pub(crate) fn places(ui: &egui::Ui, state: &HomeState, wide: f32) -> Places {
    let font = key_font();
    let mut names: Vec<&str> = vec![all_media()];
    names.extend(state.media_playlists.iter().map(|playlist| shown_name(&playlist.name)));
    let name = widest(ui, &names, &font).min(NAME_ROOM);
    let fold = 20.0 + widest(ui, &[t("mediarow.hide", "Hide"), t("mediarow.show", "Show")], &font);
    let transitions = menu_key_wide(widest(ui, &[t("mediarow.transitions", "Transitions")], &font));
    let view = menu_key_wide(widest(ui, &[t("mediarow.view", "View")], &font));
    Places { picker: menu_key_wide(name), fold, undo: true, transitions, view }.within(wide)
}

/// A key of the row with words on it, and a chevron at its right when it opens a menu. The
/// words are in the middle of their room on the name key (`centred`), which is wider than
/// most of what it says, and at the left on the others. Returns the response, and whether the
/// words were cut short.
fn word_key(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    words: &str,
    chevron: bool,
    centred: bool,
) -> (egui::Response, bool) {
    let (response, face) = kit::key(ui, rect, id, &kit::Key::small().corner(7.0));
    // A key narrower than its words want (`Places::within`) keeps them whole as long as it
    // can, with less room round them; only then are they cut short.
    let usual = face.width() - if chevron { 36.0 } else { 20.0 };
    let wanted = widest(ui, &[words], &key_font());
    let tighter = (wanted - usual).clamp(0.0, TIGHTER);
    let (room, before) = (usual + tighter, 10.0 - tighter / 2.0);
    let line = spaced_within(ui, words, key_font(), TEXT, 0.0, room);
    let cut = line.elided;
    let left =
        if centred || !chevron { face.min.x + before + (room - line.size().x) / 2.0 } else { face.min.x + before };
    ui.painter().galley(pos2(left, face.center().y - line.size().y / 2.0), line, TEXT);
    if chevron {
        let mark = Rect::from_center_size(pos2(face.max.x - 13.5 + tighter / 2.0, face.center().y), vec2(13.0, 13.0));
        icons::paint(ui.painter(), Icon::ChevronDown, mark, TEXT_DIM);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
    (response, cut)
}

/// The row, in `head` ([`ROW`] tall). `folded` says the strip is hidden, so the second key
/// says Show.
pub(crate) fn row(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, head: Rect, folded: bool) {
    let at = places(ui, state, head.width());
    let top = head.center().y - KEY / 2.0;
    let key_at = |left: f32, wide: f32| Rect::from_min_size(pos2(left, top), vec2(wide, KEY));

    // From the left: which media the strip shows, then Hide or Show.
    let shown = state.media_playlist_shown.and_then(|id| state.media_playlists.iter().position(|p| p.id == id));
    if shown.is_none() {
        state.media_playlist_shown = None;
    }
    let picker_rect = key_at(head.min.x, at.picker);
    picker(ui, show, state, picker_rect, shown);
    let fold_rect = key_at(picker_rect.max.x + APART, at.fold);
    let words = if folded { t("mediarow.show", "Show") } else { t("mediarow.hide", "Hide") };
    let (fold, _) = word_key(ui, fold_rect, key_id(RowKey::Fold), words, false, true);
    let hint = if folded { t("media.unfold", "Show the media strip") } else { t("media.fold", "Hide the media strip") };
    if fold.hint(hint).clicked() {
        state.media_hidden = !state.media_hidden;
    }

    // From the right: View, Transitions, then Redo and Undo.
    let view_rect = key_at(head.max.x - at.view, at.view);
    let (view, _) = word_key(ui, view_rect, key_id(RowKey::View), t("mediarow.view", "View"), true, false);
    let view = view.hint(t("mediarow.view.hint", "How the slides are drawn here"));
    let transitions_rect = key_at(view_rect.min.x - APART - at.transitions, at.transitions);
    let words = t("mediarow.transitions", "Transitions");
    let (transitions, _) = word_key(ui, transitions_rect, key_id(RowKey::Transitions), words, true, false);
    let transitions = transitions.hint(t("mediarow.transitions.hint", "How slides and media go on screen"));
    if at.undo {
        use crate::menubar::Action;
        let hints = [
            crate::keys::hint(t("dock.undo.hint", "Undo"), "Z", false),
            crate::keys::hint(t("dock.redo.hint", "Redo"), "Z", true),
        ];
        let undo_left = transitions_rect.min.x - 2.0 * (UNDO + APART);
        for (place, (icon, action, key)) in
            [(Icon::Undo, Action::Undo, RowKey::Undo), (Icon::Redo, Action::Redo, RowKey::Redo)].into_iter().enumerate()
        {
            let redo = action == Action::Redo;
            let enabled = state.can_undo(redo);
            let rect =
                Rect::from_min_size(pos2(undo_left + place as f32 * (UNDO + APART), head.min.y), vec2(UNDO, ROW));
            let button = undo_key(ui, rect, key_id(key), icon, enabled);
            let why = crate::home::nothing_to(redo);
            if button.hint_or_greyed(hints[place].as_str(), (!enabled).then_some(why)).clicked() {
                state.menu_asked = Some(action);
            }
        }
    }

    // Testing aid: SOFTPRESENTER_CAPTURE_MEDIA_MENU=transitions or =view opens that menu once,
    // for a capture (=1 opens the first key's: see `picker`).
    static MENU_OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let asked = crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_MEDIA_MENU");
    let asked = match asked.as_deref() {
        Some("transitions") => Some(&transitions),
        Some("view") => Some(&view),
        _ => None,
    };
    if let Some(opener) = asked
        && !MENU_OPENED.swap(true, std::sync::atomic::Ordering::Relaxed)
    {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(opener));
    }

    let another = kit::menu(&transitions, |ui| transitions_menu(ui, state)).unwrap_or(false);
    // Another… opens the window of every transition under the key, once its own menu has gone.
    let ask = slides_picker_id().with("asked");
    if another {
        ui.data_mut(|data| data.insert_temp(ask, true));
        ui.ctx().request_repaint();
    } else if ui.data_mut(|data| data.remove_temp::<bool>(ask)).unwrap_or(false) {
        egui::Popup::open_id(ui.ctx(), slides_picker_id());
    }
    egui::Popup::from_response(&transitions)
        .id(slides_picker_id())
        .open_memory(None)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .gap(4.0)
        .show(|ui| crate::studio::transition_picker(ui, &mut state.transition, "slides"));
    kit::menu(&view, |ui| view_menu(ui, state));
}

/// Undo or Redo: an icon with no key under it, as the design draws them, lighter and on a
/// plate under the pointer; faint while there is nothing to take back.
fn undo_key(ui: &egui::Ui, rect: Rect, id: egui::Id, icon: Icon, enabled: bool) -> egui::Response {
    let response = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    let hot = enabled && (response.hovered() || response.has_focus());
    if hot {
        ui.painter().rect_filled(rect, RADIUS, CARD);
    }
    let ink = match (enabled, hot) {
        (false, _) => TEXT_DIM.gamma_multiply(0.35),
        (true, true) => TEXT,
        (true, false) => TEXT_DIM,
    };
    icons::paint(ui.painter(), icon, Rect::from_center_size(rect.center(), vec2(15.0, 15.0)), ink);
    response
}

/// The first key: the name of what the strip shows, and its menu. While a playlist's name is
/// being typed (Rename, or a playlist just made), or its time for each picture (Another Time…),
/// the key is the field it is typed in.
fn picker(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, rect: Rect, shown: Option<usize>) {
    let renaming = ui.data(|data| data.get_temp::<Renaming>(rename_id()));
    if let Some(renaming) = renaming
        && let Some(at) = shown.filter(|at| state.media_playlists[*at].id == renaming.playlist)
    {
        let id = rename_id().with((renaming.playlist, renaming.what));
        let current = match renaming.what {
            Typed::Name => state.media_playlists[at].name.clone(),
            Typed::Seconds => state.media_playlists[at].seconds.map(|seconds| seconds.to_string()).unwrap_or_default(),
        };
        if !renaming.begun {
            kit::select_all(ui, id, &current);
            ui.data_mut(|data| data.insert_temp(rename_id(), Renaming { begun: true, ..renaming }));
        }
        let field = match renaming.what {
            Typed::Name => kit::edit_field(ui, rect, id, &current, t("media.name", "Name")),
            Typed::Seconds => seconds_field(id, &current, &crate::media::PICTURE_SECONDS.to_string()).show(ui, rect),
        };
        crate::studio::name_typed(&field.response);
        match (field.kept, renaming.what) {
            (Some(name), Typed::Name) => {
                state.media_playlists[at].name = name;
                state.media_playlists_changed = true;
            }
            (Some(typed), Typed::Seconds) => match typed_seconds(&typed) {
                Ok(seconds) => set_picture_seconds(state, at, seconds),
                Err(why) => state.notices.refuse(why),
            },
            (None, _) => {}
        }
        let response = field.response.hint(match renaming.what {
            Typed::Name => t(
                "mediarow.rename.hint",
                "Type the playlist\u{2019}s name; Return keeps it, Escape leaves it as it was",
            ),
            Typed::Seconds => t(
                "mediarow.each_picture.field.hint",
                "Type how many seconds this playlist shows each picture; 0 for the usual time. Return keeps it, Escape leaves it as it was",
            ),
        });
        if renaming.begun && !response.has_focus() {
            ui.data_mut(|data| data.remove::<Renaming>(rename_id()));
        }
        return;
    }
    if renaming.is_some() {
        ui.data_mut(|data| data.remove::<Renaming>(rename_id()));
    }
    let playlist = shown.map(|at| &state.media_playlists[at]);
    let name = playlist.map_or_else(|| all_media().to_owned(), |playlist| shown_name(&playlist.name).to_owned());
    let (key, cut) = word_key(ui, rect, key_id(RowKey::Picker), &name, true, true);
    // What the key says under the pointer: which folder the playlist follows, when it does.
    let hint = match playlist.and_then(|playlist| playlist.folder.as_ref()) {
        Some(folder) => tf(
            "mediarow.choose.follows",
            "Choose which media the strip shows. This playlist follows {folder}",
            &[("folder", &folder.display().to_string())],
        ),
        None => t("mediarow.choose", "Choose which media the strip shows").to_owned(),
    };
    let key = key.full_name_and_hint(hint, cut.then_some(name.as_str()));
    // Testing aid: SOFTPRESENTER_CAPTURE_MEDIA_MENU=1 opens this menu once, for a capture.
    static MENU_OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_MEDIA_MENU").as_deref() == Some("1")
        && !MENU_OPENED.swap(true, std::sync::atomic::Ordering::Relaxed)
    {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&key));
    }
    kit::menu(&key, |ui| picker_menu(ui, show, state));
}

/// The first key's menu: All Media and each media playlist, New Media Playlist…, and then,
/// while a playlist is shown, that playlist's own jobs under its name.
fn picker_menu(ui: &mut egui::Ui, show: &Show, state: &mut HomeState) {
    ui.set_min_width(200.0);
    if kit::menu_row(ui, Some(state.media_playlist_shown.is_none()), None, all_media())
        .hint(t("mediarow.all.hint", "Every picture, video and input in the media bin"))
        .clicked()
    {
        state.media_playlist_shown = None;
    }
    let mut chosen = None;
    for playlist in &state.media_playlists {
        let on = state.media_playlist_shown == Some(playlist.id);
        if kit::menu_row(ui, Some(on), None, shown_name(&playlist.name))
            .hint(t("mediarow.playlist.hint", "Show only what is in this media playlist, in its order"))
            .clicked()
        {
            chosen = Some(playlist.id);
        }
    }
    if chosen.is_some() {
        state.media_playlist_shown = chosen;
    }
    kit::menu_line(ui);
    // A new one is shown, with its name ready to type over in the key.
    if kit::menu_row(ui, Some(false), None, t("media.new_playlist", "New Media Playlist\u{2026}"))
        .hint(t("media.new_playlist.hint", "Add media to it from an item's right-click menu"))
        .clicked()
    {
        let made = crate::media::Playlist::new(crate::media::new_playlist_name(&state.media_playlists));
        state.media_playlist_shown = Some(made.id);
        rename(ui.ctx(), made.id);
        state.media_playlists.push(made);
        state.media_playlists_changed = true;
    }
    if let Some(at) = state.media_playlist_shown.and_then(|id| state.media_playlists.iter().position(|p| p.id == id)) {
        playlist_jobs(ui, show, state, at);
    }
    // Only while one of the seven isn't in the bin.
    if crate::samples::offered(show.media()) {
        kit::menu_line(ui);
        if kit::menu_row(ui, Some(false), None, t("media.add_samples", "Add the Sample Backgrounds"))
            .hint(t(
                "media.samples.hint",
                "Seven pictures and a video to put behind the words, in a media playlist of their own",
            ))
            .clicked()
        {
            state.media_request = Some(MediaRequest::AddSamples);
        }
    }
}

/// The jobs of the media playlist shown (the one at `at`), under its name: play it, here or on
/// the Announcements layer, put it in the playlist in front, how long it shows each picture,
/// its name, the folder it follows, and deleting it.
fn playlist_jobs(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, at: usize) {
    let id = state.media_playlists[at].id;
    let name = shown_name(&state.media_playlists[at].name).to_owned();
    kit::menu_heading(ui, &crate::i18n::quoted(&name));
    // Greyed, with the reason, while it has nothing in it to play.
    let empty = crate::studio::nothing_on(&state.media_playlists[at], show.media());
    let playing = state.media_playing == Some(id);
    if playing {
        let row = kit::menu_row(ui, Some(false), None, t("mediarow.stop_playlist", "Stop This Playlist"))
            .hint(t("media.playlist.stop.hint", "Stop going round: what is on screen stays up"));
        if clicked_by_pointer(&row) {
            state.media_request = Some(MediaRequest::PlayPlaylist(None));
        }
    } else if empty {
        kit::menu_row_greyed(ui, true, play_words()).greyed(crate::studio::nothing_to_play());
    } else {
        let hint = if state.media_playlists[at].announce {
            t("slides.playlist.announces.hint", "Play it on the Announcements layer, over the slides, round and round")
        } else {
            t(
                "media.play_playlist.hint",
                "Plays it behind the words, on the media layer: its pictures (each for its time) and videos (to their end, or for a time of their own) in turn, round and round",
            )
        };
        let row = kit::menu_row(ui, Some(false), None, play_words()).hint(hint);
        if clicked_by_pointer(&row) {
            state.media_request = Some(MediaRequest::PlayPlaylist(Some(id)));
        }
    }
    announce_row(
        ui,
        state,
        crate::announcements::Announce::MediaPlaylist(id),
        t(
            "media.announce_playlist.hint",
            "Its pictures and videos in turn over the slides, round and round, until it is cleared",
        ),
        empty.then_some(crate::studio::nothing_to_play()),
    );
    // Where it plays from now on, however it is started: kept with the playlist, and said over its tiles.
    let announce = state.media_playlists[at].announce;
    if kit::menu_row(ui, Some(announce), None, t("mediarow.clicks_announce", "Always Play on Announcements Layer"))
        .hint(t(
            "mediarow.clicks_announce.hint",
            "However you start it (a click on it, on a picture or video in it here, or Play This Playlist), it plays over the slides, not behind the words. It stays so until you switch it off",
        ))
        .clicked()
    {
        state.media_playlists[at].announce = !announce;
        state.media_playlists_changed = true;
        if announce {
            crate::announcements::clicks_let_go(state, id);
        }
    }
    let front = state.services.front().name.clone();
    if kit::menu_row(ui, Some(false), None, &add_to_playlist_words(&front))
        .hint(t(
            "media.add_to_playlist.play",
            "Put it in the running order of the playlist in front, to play it from there",
        ))
        .clicked()
    {
        let name = state.media_playlists[at].name.clone();
        state.services.add(crate::service::Item::MediaPlaylist { id, name });
    }
    // How long it shows each picture when it plays (8 seconds until one is chosen).
    let now = state.media_playlists[at].seconds.unwrap_or(crate::media::PICTURE_SECONDS);
    let (each, _) = kit::menu_sub(ui, true, t("mediarow.each_picture", "Each Picture"), |ui| {
        for seconds in crate::media::PICTURE_TIMES {
            if kit::menu_row(ui, Some(seconds == now), None, &crate::studio::seconds_words(seconds)).no_hint().clicked()
            {
                set_picture_seconds(state, at, Some(seconds));
            }
        }
        if another_time_row(ui, Some(now))
            .hint(t("mediarow.each_picture.another.hint", "Type any number of seconds, in the key"))
            .clicked()
        {
            type_in_key(ui.ctx(), id, Typed::Seconds);
        }
    });
    each.hint(t(
        "media.each_picture.hint",
        "How long this playlist shows each picture while it plays; a picture with a time of its own (Show For, in its menu) keeps that, and a video plays to its end unless it has a time of its own",
    ));
    if kit::menu_row(ui, Some(false), None, t("mediarow.rename", "Rename"))
        .hint(t("mediarow.rename.row.hint", "Type its name in the key"))
        .clicked()
    {
        rename(ui.ctx(), id);
    }
    // A folder it follows: what is in the folder is in the playlist.
    if state.media_playlists[at].folder.is_some() {
        if kit::menu_row(ui, Some(false), None, t("media.unfollow", "Stop Following the Folder"))
            .hint(t("mediarow.unfollow.hint", "The playlist keeps what it has now, and the folder is left alone"))
            .clicked()
        {
            state.media_request = Some(MediaRequest::WatchFolder(id, false));
        }
    } else if kit::menu_row(ui, Some(false), None, t("media.follow", "Follow a Folder\u{2026}"))
        .hint(t("media.follow.hint", "The pictures and videos in a folder join this playlist as they come and change"))
        .clicked()
    {
        state.media_request = Some(MediaRequest::WatchFolder(id, true));
    }
    if kit::menu_row(ui, Some(false), None, t("mediarow.delete", "Delete"))
        .hint(t("media.delete_playlist.hint", "The media stays in All Media"))
        .clicked()
    {
        state.media_playlists.remove(at);
        state.media_playlist_shown = None;
        state.media_playlists_changed = true;
    }
}

/// Sets how long the media playlist at `at` shows each picture. The usual time is kept as no time
/// at all, as a playlist never given one.
fn set_picture_seconds(state: &mut HomeState, at: usize, seconds: Option<u32>) {
    let chosen = seconds.filter(|seconds| *seconds != crate::media::PICTURE_SECONDS);
    state.media_playlists_changed |= state.media_playlists[at].seconds != chosen;
    state.media_playlists[at].seconds = chosen;
}

/// The last row of a menu of times: any other, typed. With one in use that the menu has no row
/// for, it says it and is the row ticked.
fn another_time_row(ui: &mut egui::Ui, now: Option<u32>) -> egui::Response {
    let typed = now.filter(|seconds| !crate::media::PICTURE_TIMES.contains(seconds));
    let words = match typed {
        Some(seconds) => tf(
            "media.another_time.now",
            "{time}, or Another\u{2026}",
            &[("time", &crate::studio::seconds_words(seconds))],
        ),
        None => t("media.another_time", "Another Time\u{2026}").to_owned(),
    };
    kit::menu_row(ui, Some(typed.is_some()), None, &words)
}

/// The field a time is typed in, in whole seconds; `faint` while it is empty.
fn seconds_field<'a>(id: egui::Id, current: &'a str, faint: &'a str) -> kit::EditField<'a> {
    kit::EditField::new(id, current).faint(faint).takes_empty().fixed_width()
}

/// A time typed by hand, in seconds: nothing, or 0, is no time of its own. Refused, it says why.
fn typed_seconds(typed: &str) -> Result<Option<u32>, String> {
    let longest = crate::media::LONGEST_PICTURE;
    match typed.trim() {
        "" => Ok(None),
        typed => match typed.parse::<u32>() {
            Ok(0) => Ok(None),
            Ok(seconds) if seconds <= longest => Ok(Some(seconds)),
            _ => Err(tf(
                "media.another_time.refused",
                "A time is a whole number of seconds, up to {longest}.",
                &[("longest", &longest.to_string())],
            )),
        },
    }
}

/// The tile a time is being typed on (Show For > Another Time…): in which media playlist, for
/// which of its files (every item picked out of the clicked one's kind), in which pass it was
/// asked for, and whether the field has been given the keyboard yet.
#[derive(Clone)]
struct TypingTime {
    playlist: sp_model::Uuid,
    item: sp_model::Uuid,
    files: Vec<std::path::PathBuf>,
    asked: u64,
    begun: bool,
}

fn typing_time_id() -> egui::Id {
    egui::Id::unique("media tile time")
}

/// Starts typing the time `files` have of their own in a media playlist, on the tile of `item`.
pub(crate) fn type_time(
    ctx: &egui::Context,
    playlist: sp_model::Uuid,
    item: sp_model::Uuid,
    files: Vec<std::path::PathBuf>,
) {
    let typing = TypingTime { playlist, item, files, asked: ctx.cumulative_pass_nr(), begun: false };
    ctx.data_mut(|data| data.insert_temp(typing_time_id(), typing));
}

/// The field a tile's own time is typed in, in the corner of its picture that says it, in the
/// view of the media playlist it was asked for in: Return keeps it, Escape leaves it. Emptied, or
/// 0, a picture has the playlist's time again, and a video plays to its end. A tile that wasn't
/// drawn just after it was asked for (another view was opened) never has it: come upon later, the
/// field would take the keyboard unasked.
pub(crate) fn time_field(ui: &mut egui::Ui, state: &mut HomeState, item: &sp_model::MediaItem, picture: Rect) {
    let typing = ui.data(|data| data.get_temp::<TypingTime>(typing_time_id()));
    let Some(typing) = typing.filter(|now| now.item == item.id && state.media_playlist_shown == Some(now.playlist))
    else {
        return;
    };
    if !typing.begun && ui.ctx().cumulative_pass_nr() > typing.asked + 3 {
        ui.data_mut(|data| data.remove::<TypingTime>(typing_time_id()));
        return;
    }
    let Some(at) = state.media_playlists.iter().position(|playlist| playlist.id == typing.playlist) else { return };
    let playlist = &state.media_playlists[at];
    // What it says at first: the time they all have, or nothing when they differ.
    let mut times = typing.files.iter().map(|file| playlist.own_seconds(file));
    let first = times.next().flatten().filter(|first| times.all(|time| time == Some(*first)));
    let current = first.map(|seconds| seconds.to_string()).unwrap_or_default();
    let video = crate::media::is_video(&item.path);
    let usual = playlist.seconds.unwrap_or(crate::media::PICTURE_SECONDS).to_string();
    let id = typing_time_id().with((typing.playlist, item.id));
    if !typing.begun {
        kit::select_all(ui, id, &current);
        ui.data_mut(|data| data.insert_temp(typing_time_id(), TypingTime { begun: true, ..typing.clone() }));
    }
    let field = Rect::from_min_max(picture.max - vec2(84.0, 26.0), picture.max - vec2(4.0, 4.0));
    let edited = seconds_field(id, &current, if video { "" } else { &usual }).show(ui, field);
    crate::studio::name_typed(&edited.response);
    match edited.kept.as_deref().map(typed_seconds) {
        Some(Ok(seconds)) => {
            for file in &typing.files {
                state.media_playlists_changed |= state.media_playlists[at].set_own_seconds(file, seconds);
            }
        }
        Some(Err(why)) => state.notices.refuse(why),
        None => {}
    }
    let response = edited.response.hint(if video {
        t(
            "media.show_for.video.field.hint",
            "Type how many seconds to show it; 0 plays it to its end. Return keeps it, Escape leaves it as it was",
        )
    } else {
        t(
            "media.show_for.field.hint",
            "Type how many seconds to show it; 0 for the playlist\u{2019}s time. Return keeps it, Escape leaves it as it was",
        )
    });
    if typing.begun && !response.has_focus() {
        ui.data_mut(|data| data.remove::<TypingTime>(typing_time_id()));
    }
}

fn play_words() -> &'static str {
    t("mediarow.play_playlist", "Play This Playlist")
}

fn add_to_playlist_words(front: &str) -> String {
    tf("media.add_to_playlist", "Add to Playlist {name}", &[("name", &crate::i18n::quoted(front))])
}

/// Play on Announcements Layer as a menu's row, for a picture, a video or a media playlist;
/// Stop Announcements while it plays there. `nothing` says why there is nothing to play: then
/// the row is greyed, with that under the pointer.
fn announce_row(
    ui: &mut egui::Ui,
    state: &mut HomeState,
    what: crate::announcements::Announce,
    hint: &str,
    nothing: Option<&str>,
) {
    let announcing = state.announcement_live.as_ref().is_some_and(|(live, _)| *live == what);
    let (label, hint) = if announcing {
        (
            t("media.announce.stop", "Stop Announcements"),
            t("media.announce.stop.hint", "Take it off the Announcements layer"),
        )
    } else {
        (t("media.announce.play", "Play on Announcements Layer"), hint)
    };
    if let Some(why) = nothing.filter(|_| !announcing) {
        kit::menu_row_greyed(ui, true, label).greyed(why);
        return;
    }
    // Only the pointer's click starts or stops them: never Return or Space on the row.
    if clicked_by_pointer(&kit::menu_row(ui, Some(false), None, label).hint(hint)) {
        state.announcement_request = Some((!announcing).then_some(what));
    }
}

/// The times Transitions offers for media: how one picture or video gives way to the next.
pub(crate) const MEDIA_LOOKS: [(TransitionKind, f32); 4] = [
    (TransitionKind::Cut, 0.0),
    (TransitionKind::Dissolve, 0.4),
    (TransitionKind::Dissolve, 1.0),
    (TransitionKind::Fade, 1.0),
];

/// Whether `look` is the media choice `kind` over `seconds` (Cut takes no time, so any Cut is it).
pub(crate) fn is_media_look(look: Transition, kind: TransitionKind, seconds: f32) -> bool {
    look.kind == kind && (kind == TransitionKind::Cut || (look.seconds - seconds).abs() < 0.005)
}

/// What a media choice is called: "Cut", or "Dissolve, 0.4 s".
pub(crate) fn media_look_words(kind: TransitionKind, seconds: f32) -> String {
    let name = crate::studio::transition_name(kind);
    if kind == TransitionKind::Cut {
        return name.to_owned();
    }
    tf("mediarow.look", "{kind}, {time}", &[("kind", name), ("time", &crate::i18n::seconds(f64::from(seconds)))])
}

/// What the third line under "Slides go on with" says: "Another…", or with another kind in
/// use its name, "Wipe, and Others…".
pub(crate) fn another_words(kind: TransitionKind) -> String {
    if matches!(kind, TransitionKind::Cut | TransitionKind::Dissolve) {
        t("mediarow.another", "Another\u{2026}").to_owned()
    } else {
        tf("mediarow.others", "{kind}, and Others\u{2026}", &[("kind", crate::studio::transition_name(kind))])
    }
}

/// The Transitions menu: how slides go on, how media goes on, and what Next does at the end
/// of a song, the choice in use of each ticked. Returns whether Another… was chosen.
fn transitions_menu(ui: &mut egui::Ui, state: &mut HomeState) -> bool {
    use TransitionKind as K;
    kit::menu_heading(ui, t("mediarow.slides_go_on", "Slides go on with"));
    let kind = state.transition.kind;
    if kit::menu_row(ui, Some(kind == K::Cut), None, t("dock.cut", "Cut"))
        .hint(t("dock.cut.hint", "Slides switch at once"))
        .clicked()
    {
        state.transition = Transition::of(K::Cut);
    }
    if kit::menu_row(ui, Some(kind == K::Dissolve), None, t("dock.dissolve", "Dissolve"))
        .hint(t("dock.dissolve.hint", "Each slide fades into the next"))
        .clicked()
        && kind != K::Dissolve
    {
        state.transition = Transition::of(K::Dissolve);
    }
    let other = !matches!(kind, K::Cut | K::Dissolve);
    let another = kit::menu_row(ui, Some(other), None, &another_words(kind))
        .hint(t("dock.advanced.hint", "Every other transition, and how long it takes"))
        .clicked();
    kit::menu_heading(ui, t("mediarow.media_goes_on", "Media goes on with"));
    for (kind, seconds) in MEDIA_LOOKS {
        let on = is_media_look(state.media_transition, kind, seconds);
        if kit::menu_row(ui, Some(on), None, &media_look_words(kind, seconds))
            .hint(t("media.transition.hint", "How one picture or video gives way to the next"))
            .clicked()
            && !on
        {
            state.media_transition = Transition { seconds, ..Transition::of(kind) };
        }
    }
    kit::menu_heading(ui, t("mediarow.at_song_end", "At the end of a song, Next"));
    if kit::menu_row(ui, Some(state.continuous), None, t("mediarow.goes_on", "Goes On to the Next Song"))
        .hint(t("dock.continuous.hint", "Next at the end of a presentation goes on to the next one"))
        .clicked()
    {
        state.continuous = true;
    }
    if kit::menu_row(ui, Some(!state.continuous), None, t("mediarow.stays", "Stays on the Last Slide"))
        .hint(t("mediarow.stays.hint", "Next at the end of a presentation does nothing more"))
        .clicked()
    {
        state.continuous = false;
    }
    another
}

/// Which of [`SLIDE_SIZES`] is ticked: the one chosen, or for a size between steps (one kept
/// from before the steps, when the tiles were so many across) the nearest to how wide the
/// tiles are drawn.
pub(crate) fn size_ticked(state: &HomeState) -> usize {
    nearest_size(state.slide_size.map_or(state.slide_tile_wide, f32::from))
}

/// Which of [`SLIDE_SIZES`] is nearest this width (`settings` names a size kept from before
/// the steps by it too).
pub(crate) fn nearest_size(wide: f32) -> usize {
    let far = |size: &u16| (f32::from(*size) - wide).abs();
    (0..SLIDE_SIZES.len()).min_by(|a, b| far(&SLIDE_SIZES[*a]).total_cmp(&far(&SLIDE_SIZES[*b]))).unwrap_or(1)
}

/// The View menu: how the slides are drawn, and their size.
fn view_menu(ui: &mut egui::Ui, state: &mut HomeState) {
    kit::menu_heading(ui, t("mediarow.show_slides_as", "Show the slides as"));
    for (view, words, hint) in [
        (
            SlideView::Grid,
            t("mediarow.view.pictures", "Pictures"),
            t("mediarow.view.pictures.hint", "Each slide as it looks on screen"),
        ),
        (
            SlideView::Easy,
            t("dock.view.words", "Words Only"),
            t(
                "mediarow.view.words.hint",
                "The same tiles with only each slide\u{2019}s words, which is quicker to read",
            ),
        ),
        (
            SlideView::Table,
            t("mediarow.view.table", "A Table"),
            t("mediarow.view.table.hint", "One slide to a row: its picture, then its words"),
        ),
    ] {
        if kit::menu_row(ui, Some(state.slide_view == view), None, words).hint(hint).clicked() {
            state.slide_view = view;
        }
    }
    kit::menu_heading(ui, t("mediarow.size", "Size"));
    let ticked = size_ticked(state);
    let names =
        [t("mediarow.size.small", "Small"), t("mediarow.size.medium", "Medium"), t("mediarow.size.large", "Large")];
    for (at, (size, words)) in SLIDE_SIZES.into_iter().zip(names).enumerate() {
        if kit::menu_row(ui, Some(at == ticked), None, words).hint(t("dock.size", "Slide size")).clicked() {
            state.slide_size = Some(size);
        }
    }
}

/// What the Add tile goes by.
pub(crate) fn add_tile_id() -> egui::Id {
    egui::Id::unique("media add tile")
}

/// The Add tile, after the strip's last tile, in a tile's place `tile`: an empty frame the
/// size and corners of a picture, a thin plus in its middle, and "ADD" under it where a name
/// goes, in the names' type. All of it faint, and ink under the pointer; nothing moves. A
/// click opens the file picker for pictures and videos. It has no number, can't be dragged
/// and isn't counted as media.
pub(crate) fn add_tile(ui: &egui::Ui, state: &mut HomeState, tile: Rect, hint: &'static str) {
    // The drag is taken here so it doesn't start a selection box on the bin's background.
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
    let (middle, arm) = (picture.center(), 6.0);
    let stroke = Stroke::new(1.5, ink);
    painter.line_segment([middle - vec2(arm, 0.0), middle + vec2(arm, 0.0)], stroke);
    painter.line_segment([middle - vec2(0.0, arm), middle + vec2(0.0, arm)], stroke);
    let words = t("inputs.add_media", "Add Media");
    let name = spaced(ui, &words.to_uppercase(), fixed(12.0), ink, 0.6);
    let label = Rect::from_min_max(pos2(tile.min.x, picture.max.y + 6.0), tile.max);
    painter.galley(pos2(label.min.x, label.center().y - name.size().y / 2.0), name, ink);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
    if response.hint(hint).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        state.media_request = Some(MediaRequest::Choose);
    }
}

/// A video's badge on its tile's picture, at the bottom right: a play mark, then `words` (its
/// length, and before that a time of its own in a media playlist's view), then the repeat
/// mark when it starts again at its end (`loops`), white on a dark plate.
pub(crate) fn video_badge(painter: &egui::Painter, picture: Rect, words: &str, loops: bool) -> Rect {
    let galley = painter.layout_no_wrap(words.to_owned(), fixed(10.0), Color32::WHITE);
    let (play, repeat) = (vec2(7.0, 8.0), 10.0);
    let wide = 5.0 + play.x + 4.0 + galley.size().x + if loops { 5.0 + repeat } else { 0.0 } + 6.0;
    let size = vec2(wide, galley.size().y.max(12.0) + 4.0);
    let plate = Rect::from_min_size(picture.max - vec2(6.0, 6.0) - size, size);
    painter.rect_filled(plate, 5.0, Color32::from_black_alpha(199));
    let middle = plate.center().y;
    let left = plate.min.x + 5.0;
    painter.add(egui::Shape::convex_polygon(
        vec![pos2(left, middle - play.y / 2.0), pos2(left + play.x, middle), pos2(left, middle + play.y / 2.0)],
        Color32::WHITE,
        Stroke::NONE,
    ));
    let at = pos2(left + play.x + 4.0, middle - galley.size().y / 2.0);
    let after = at.x + galley.size().x;
    painter.galley(at, galley, Color32::WHITE);
    if loops {
        let mark = Rect::from_min_size(pos2(after + 5.0, middle - repeat / 2.0), vec2(repeat, repeat));
        icons::paint(painter, Icon::Loop, mark, Color32::WHITE);
    }
    plate
}

/// What a video does at its end, as the playing video's controls say it: the item's own
/// choice, or without one what its looping says.
pub(crate) fn video_end(item: &sp_model::MediaItem) -> VideoEnd {
    item.video.end_action.unwrap_or(VideoEnd::from_looping(item.looping))
}

/// The four choices of At the End, in the order and the words of the playing video's controls.
pub(crate) fn end_choices() -> [(VideoEnd, &'static str); 4] {
    [
        (VideoEnd::Stop, t("mediarow.end.stop", "Stop: stay on the last picture")),
        (VideoEnd::Clear, t("mediarow.end.clear", "Clear: take the video off the screen")),
        (VideoEnd::Loop, t("mediarow.end.loop", "Loop: start again from the beginning")),
        (VideoEnd::Next, t("mediarow.end.next", "Next: go to the next item")),
    ]
}

/// A picture's or a video's menu (its ⋯, or a right-click on its tile), under three headings:
/// Put it on screen, Use it in, and This video or This picture; then moving it, what a media
/// playlist's own view adds, and last Delete… (or, in a playlist's view, Remove from it).
/// Returns whether Show was chosen. A video input has its own part, under This video input.
pub(crate) fn item_menu(
    ui: &mut egui::Ui,
    show: &Show,
    state: &mut HomeState,
    index: usize,
    item: &sp_model::MediaItem,
) -> bool {
    let video = crate::media::is_video(&item.path);
    let input = item.ndi.as_ref();
    // One missing, or that can't be read: Locate… first. (One still being copied is where it belongs.)
    if state.files.unavailable(&item.path).is_some_and(|why| why != crate::media::Unavailable::Copying) {
        if kit::menu_row(ui, Some(false), None, t("media.locate", "Locate\u{2026}"))
            .hint(t(
                "quickhelp.media.locate",
                "Choose where this picture or video is now. The slides and playlists that show it go on showing it.",
            ))
            .clicked()
        {
            state.media_request = Some(MediaRequest::Locate(item.id));
        }
        kit::menu_line(ui);
    }
    kit::menu_heading(ui, t("mediarow.put_on_screen", "Put it on screen"));
    let show_hint = match input {
        Some(_) => t("inputs.tile.hint", "Show this video input on the media layer, behind the words."),
        None => t("quickhelp.media.tile", "Show this picture or video on the media layer, behind the words."),
    };
    let shown =
        clicked_by_pointer(&kit::menu_row(ui, Some(false), None, t("mediarow.item.show", "Show")).hint(show_hint));
    // The Announcements layer takes pictures and videos, not a live input.
    if input.is_none() {
        let hint = if video {
            t("media.announce_video.hint", "Over the slides, looping, until it is cleared")
        } else {
            t("media.announce_picture.hint", "Over the slides until it is cleared")
        };
        announce_row(ui, state, crate::announcements::Announce::Media(item.id), hint, None);
    }

    kit::menu_heading(ui, t("mediarow.use_it_in", "Use it in"));
    let front = state.services.front().name.clone();
    if kit::menu_row(ui, Some(false), None, &add_to_playlist_words(&front))
        .hint(t(
            "media.add_to_playlist.show",
            "Put it in the running order of the playlist in front, to show it from there",
        ))
        .clicked()
    {
        state.services.add(crate::service::Item::Media { id: item.id, name: item.name.clone() });
    }
    // The song it would go into is the one open, named; with none open there is nowhere to add it.
    let slide_hint = t(
        "media.add_as_slide.hint",
        "A slide that shows this when it goes on screen, after the presentation's chosen slide",
    );
    match show.presentations().get(show.selected()) {
        Some(song) => {
            let words =
                tf("mediarow.add_as_slide", "Add to {name} as a Slide", &[("name", &crate::i18n::quoted(&song.title))]);
            if kit::menu_row(ui, Some(false), None, &words).hint(slide_hint).clicked() {
                state.media_request = Some(MediaRequest::AddAsSlide(index));
            }
        }
        None => {
            kit::menu_row_greyed(ui, true, t("mediarow.add_as_slide.none", "Add to a Song as a Slide"))
                .greyed(t("mediarow.add_as_slide.why", "Open a song first: the slide is added to the open one"));
        }
    }
    let (playlists, _) = kit::menu_sub(ui, true, t("media.playlists", "Media Playlists"), |ui| {
        if state.media_playlists.is_empty() {
            kit::menu_row_greyed(ui, true, t("mediarow.playlists.none", "No Media Playlists Yet")).greyed(t(
                "mediarow.playlists.none.why",
                "Make one with New Media Playlist\u{2026}, in the menu of the key that says All Media",
            ));
        }
        // An input goes only into a playlist put together by hand: it is in no folder.
        for playlist in state.media_playlists.iter_mut().filter(|p| input.is_none() || p.arranged_by_hand()) {
            let name = shown_name(&playlist.name).to_owned();
            if kit::menu_row(ui, Some(playlist.has(&item.path)), None, &name)
                .hint(t("mediarow.in_playlist.hint", "Put it in this media playlist, or take it out"))
                .clicked()
            {
                playlist.toggle(&item.path);
                state.media_playlists_changed = true;
            }
        }
    });
    playlists.hint(t("mediarow.playlists.hint", "The media playlists this is in"));

    let heading = if input.is_some() {
        t("inputs.this_input", "This video input")
    } else if video {
        t("mediarow.this_video", "This video")
    } else {
        t("mediarow.this_picture", "This picture")
    };
    kit::menu_heading(ui, heading);
    if let Some(settings) = input {
        if kit::menu_row(ui, Some(false), None, t("inputs.change", "Change Input\u{2026}"))
            .hint(t("inputs.change.hint", "Choose which camera or computer this tile shows"))
            .clicked()
        {
            state.choosing_input = Some(crate::video_inputs::Choosing { item: Some(item.id) });
        }
        if kit::menu_row(ui, Some(!settings.muted), None, t("inputs.sound", "Sound"))
            .hint(crate::video_inputs::sound_hint())
            .clicked()
        {
            state.media_request = Some(MediaRequest::NdiMute(item.id, !settings.muted));
        }
        if kit::menu_row(ui, Some(false), None, t("inputs.rename", "Rename\u{2026}"))
            .hint(t("inputs.rename.hint", "Type a name for this tile, under its picture"))
            .clicked()
        {
            crate::video_inputs::rename(ui.ctx(), item.id);
        }
    }
    let (scaling, _) = kit::menu_sub(ui, true, t("media.scaling", "Scaling"), |ui| {
        for (fit, name, hint) in [
            (
                sp_model::ImageFit::Fill,
                t("media.scaling.fill", "Scale to Fill"),
                t("media.scaling.fill.hint", "Fill the screen, cutting off what hangs over"),
            ),
            (
                sp_model::ImageFit::Fit,
                t("media.scaling.fit", "Scale to Fit"),
                t("media.scaling.fit.hint", "Show all of it, with bars where its shape differs"),
            ),
            (
                sp_model::ImageFit::Stretch,
                t("media.scaling.stretch", "Stretch to Fill"),
                t("media.scaling.stretch.hint", "Stretch it to the screen's shape"),
            ),
        ] {
            if kit::menu_row(ui, Some(item.fit == fit), None, name).hint(hint).clicked() {
                state.media_request = Some(MediaRequest::Look(index, fit, item.looping));
            }
        }
    });
    // Testing aid: SOFTPRESENTER_CAPTURE_MEDIA_MENU=scaling keeps Scaling's menu open, for a capture
    // of an item's menu (SOFTPRESENTER_CAPTURE_MEDIA_ITEM_MENU).
    if crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_MEDIA_MENU").as_deref() == Some("scaling") {
        use egui::containers::menu::{MenuState, SubMenu};
        MenuState::from_ui(ui, |menu, _| menu.open_item = Some(SubMenu::id_from_widget_id(scaling.id)));
    }
    scaling.hint(t("mediarow.scaling.hint", "How it fills the screen"));
    // A picture can be the Backdrop: what the screens show where they would be black. The one
    // in use is ticked, and its row takes it away. Never a video or a video input.
    if crate::backdrop::item_is_picture(item) {
        let in_use = state.backdrop.as_ref().is_some_and(|backdrop| backdrop.is_item(item.id));
        let (words, hint) = if in_use {
            (
                t("mediarow.backdrop.stop", "Stop Using as Backdrop"),
                t(
                    "quickhelp.backdrop.clear",
                    "Take the backdrop away. The screens are black again when nothing is showing.",
                ),
            )
        } else {
            (
                t("mediarow.backdrop.use", "Use as Backdrop"),
                t("quickhelp.backdrop.set", "Use this picture as the backdrop."),
            )
        };
        if kit::menu_row(ui, Some(in_use), None, words).hint(hint).clicked() {
            state.backdrop_request =
                Some(if in_use { crate::backdrop::Request::Remove } else { crate::backdrop::Request::Item(item.id) });
        }
    }
    if video {
        let now = video_end(item);
        let (end, _) = kit::menu_sub(ui, true, t("mediarow.at_the_end", "At the End"), |ui| {
            for (end, words) in end_choices() {
                if kit::menu_row(ui, Some(now == end), None, words)
                    .hint(t("mediarow.at_the_end.pick.hint", "What this video does when it reaches its end"))
                    .clicked()
                    && now != end
                {
                    state.media_request = Some(MediaRequest::AtEnd(item.id, end));
                }
            }
        });
        end.hint(t("mediarow.at_the_end.hint", "What this video does when it reaches its end, wherever it plays"));
    }
    let (file, look) = (crate::file_window::Place::of_media(item), crate::file_window::Look::Plate { ticks: true });
    let missing = state.files.unavailable(&item.path) == Some(crate::media::Unavailable::Missing);
    crate::file_window::row(ui, look, file, missing, &mut state.show_file_request);
    copy_in_row(ui, state, item, missing);
    kit::menu_line(ui);
    // One place at a time, as a drag moves it: greyed at either end (and in a media playlist
    // that follows a folder, whose order is the folder's).
    let (left, right) = crate::studio::media_moves(show, state, index);
    let why = crate::studio::media_order_fixed(state);
    for (to, right, words, end_why) in [
        (left, false, t("media.move_earlier", "Move Earlier"), t("mediarow.first", "It is the first")),
        (right, true, t("media.move_later", "Move Later"), t("mediarow.last", "It is the last")),
    ] {
        if to.is_none() {
            kit::menu_row_greyed(ui, true, words).greyed(why.unwrap_or(end_why));
        } else if kit::menu_row(ui, Some(false), None, words)
            .hint(t("mediarow.move.hint", "One place along in the strip, as a drag moves it"))
            .clicked()
        {
            crate::studio::move_media_one(state, show, index, right);
        }
    }
    kit::menu_line(ui);
    // Every item picked out, when this is one of them.
    let these = if state.picked_media.contains(&index) { state.picked_media.clone() } else { vec![index] };
    let playlist = state.media_playlist_shown.and_then(|id| state.media_playlists.iter().find(|p| p.id == id)).cloned();
    match playlist {
        Some(playlist) => {
            in_playlist_rows(ui, show, state, &playlist, &these, item);
            let words = crate::studio::remove_words(&these, &playlist.name);
            if !playlist.arranged_by_hand() {
                kit::menu_row_greyed(ui, true, &words).greyed(crate::studio::follows_a_folder());
            } else if kit::menu_row(ui, Some(false), None, &words)
                .hint(t("media.remove.hint", "Taken out of this media playlist only"))
                .clicked()
            {
                crate::studio::remove_from_media_playlist(show, state, &these);
            }
        }
        None => {
            if kit::menu_row(ui, Some(false), None, t("media.delete", "Delete\u{2026}"))
                .hint(t(
                    "mediarow.delete.hint",
                    "Take it out of the media bin, after asking; its file stays where it is",
                ))
                .clicked()
            {
                state.confirm_delete_media = these;
            }
        }
    }
    shown
}

/// Copy into the Library, for a picture or video whose file is somewhere else: greyed with why while it is
/// being copied, while its file is missing, and in a folder that a media playlist follows. One added from a
/// stick or a share is copied by itself (`library_copies`).
fn copy_in_row(ui: &mut egui::Ui, state: &mut HomeState, item: &sp_model::MediaItem, missing: bool) {
    if item.ndi.is_some() || crate::library_copies::in_library(&item.path) {
        return;
    }
    let words = t("mediarow.copy_in", "Copy into the Library");
    let followed = state.media_playlists.iter().any(|playlist| playlist.folder.is_some() && playlist.has(&item.path));
    let why = if state.library_copies.has(item.id) {
        t("mediarow.copy_in.under_way", "It is being copied, or its turn comes").to_owned()
    } else if missing {
        t(
            "notices.file.missing",
            "Its file isn't on this computer now (it was moved, or is on a drive that isn't plugged in)",
        )
        .to_owned()
    } else if followed {
        crate::library_copies::followed(&item.name)
    } else {
        let hint = t(
            "mediarow.copy_in.hint",
            "Keep a copy of its file with your songs, so that it shows without the drive or folder it is in now",
        );
        if kit::menu_row(ui, Some(false), None, words).hint(hint).clicked() {
            state.media_request = Some(MediaRequest::CopyIn(item.id));
        }
        return;
    };
    kit::menu_row_greyed(ui, true, words).greyed(why);
}

/// What a tile's menu adds in a media playlist's own view, for the item in that playlist (and
/// every item picked out with it): Turn Off, or Turn On again, so the playlist passes over it
/// when it plays without it being taken out; and Show For, how long the playlist shows it (the
/// playlist's time, or one of its own; a video to its end, or a time after which the playlist
/// goes on).
fn in_playlist_rows(
    ui: &mut egui::Ui,
    show: &Show,
    state: &mut HomeState,
    playlist: &crate::media::Playlist,
    these: &[usize],
    item: &sp_model::MediaItem,
) {
    let paths: Vec<std::path::PathBuf> =
        these.iter().filter_map(|at| show.media().get(*at)).map(|item| item.path.clone()).collect();
    let change = |state: &mut HomeState, change: &dyn Fn(&mut crate::media::Playlist, &std::path::Path) -> bool| {
        let Some(playlist) = state.media_playlists.iter_mut().find(|have| have.id == playlist.id) else { return };
        for path in &paths {
            state.media_playlists_changed |= change(playlist, path);
        }
    };
    let name = crate::i18n::quoted(&playlist.name);
    let off = playlist.is_off(&item.path);
    let words = if off {
        tf("media.turn_on", "Turn On in {name}", &[("name", &name)])
    } else {
        tf("media.turn_off", "Turn Off in {name}", &[("name", &name)])
    };
    let hint = t("media.turn_off.hint", "Off, it stays in this playlist and is passed over when the playlist plays");
    if kit::menu_row(ui, Some(false), None, &words).hint(hint).clicked() {
        change(state, &|playlist, path| playlist.set_off(path, !off));
    }
    // A time chosen is given to every item picked out that is of the clicked one's kind.
    let video = crate::media::is_video(&item.path);
    let own = playlist.own_seconds(&item.path);
    let usual = playlist.seconds.unwrap_or(crate::media::PICTURE_SECONDS);
    let (show_for, _) = kit::menu_sub(ui, true, t("media.show_for", "Show For"), |ui| {
        let unset = if video {
            t("media.show_for.end", "To Its End").to_owned()
        } else {
            tf(
                "media.show_for.playlist",
                "The Playlist\u{2019}s Time ({time})",
                &[("time", &crate::studio::seconds_words(usual))],
            )
        };
        let counts = t("media.show_for.note", "Counts while the playlist plays");
        if kit::menu_row(ui, Some(own.is_none()), None, &unset).hint(counts).clicked() {
            change(state, &|playlist, path| {
                crate::media::is_video(path) == video && playlist.set_own_seconds(path, None)
            });
        }
        kit::menu_line(ui);
        for seconds in crate::media::PICTURE_TIMES {
            if kit::menu_row(ui, Some(own == Some(seconds)), None, &crate::studio::seconds_words(seconds))
                .hint(counts)
                .clicked()
            {
                change(state, &|playlist, path| {
                    crate::media::is_video(path) == video && playlist.set_own_seconds(path, Some(seconds))
                });
            }
        }
        if another_time_row(ui, own)
            .hint(t("media.show_for.another.hint", "Type any number of seconds, on its picture"))
            .clicked()
        {
            let files = paths.iter().filter(|path| crate::media::is_video(path) == video).cloned().collect();
            type_time(ui.ctx(), playlist.id, item.id, files);
        }
    });
    show_for.hint(if video {
        t(
            "media.show_for.video.hint",
            "How long this playlist shows this video when it plays: to its end, or a time after which the playlist goes on (at the video\u{2019}s end, if that comes first)",
        )
    } else {
        t("media.show_for.hint", "How long this playlist shows this picture when it plays")
    });
    kit::menu_line(ui);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The row's keys never stand on one another, however narrow the row: Undo and Redo go
    /// first, then the name key narrows to its least, then the other three share what is
    /// still missing. A row with room for everything is left as it is.
    #[test]
    fn the_rows_keys_fit_a_row_of_any_width() {
        let full = Places { picker: 120.0, fold: 80.0, undo: true, transitions: 110.0, view: 90.0 };
        assert_eq!(full.within(full.needs()), full);
        let without = Places { undo: false, ..full };
        assert_eq!(full.within(full.needs() - 1.0), without, "Undo and Redo go first");
        let least = menu_key_wide(30.0);
        for wide in [460.0, 400.0, 370.0, 340.0, 300.0, 200.0] {
            let at = full.within(wide);
            assert!(at.needs() <= wide + 0.01, "{wide}: {at:?} needs {}", at.needs());
            assert!(at.picker >= least - 0.01, "{wide}: {at:?}");
            // The other keys give way only once the name key is at its least, and alike.
            if at.fold < full.fold {
                assert!((at.picker - least).abs() < 0.01, "{wide}: {at:?}");
                assert!((full.fold - at.fold - (full.view - at.view)).abs() < 0.01, "{wide}: {at:?}");
                assert!((full.fold - at.fold - (full.transitions - at.transitions)).abs() < 0.01, "{wide}: {at:?}");
            }
        }
    }

    /// One frame of an item's menu, with these events: the words it drew, each with its place.
    fn menu_frame(
        ctx: &egui::Context,
        show: &Show,
        state: &mut HomeState,
        index: usize,
        events: Vec<egui::Event>,
        time: &mut f64,
    ) -> Vec<(String, egui::Pos2)> {
        fn words(shape: &egui::Shape, into: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::Shape::Text(text) => into.push((text.galley.text().to_owned(), text.pos)),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| words(shape, into)),
                _ => {}
            }
        }
        *time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 1200.0))),
            time: Some(*time),
            events,
            ..egui::RawInput::default()
        };
        let item = show.media()[index].clone();
        let output = ctx.run_ui(input, |ui| {
            item_menu(ui, show, state, index, &item);
        });
        let mut drawn = Vec::new();
        output.shapes.iter().for_each(|clipped| words(&clipped.shape, &mut drawn));
        output.drop_without_applying_deltas();
        drawn
    }

    /// A click on the menu's row that reads `words`.
    fn click_row(ctx: &egui::Context, show: &Show, state: &mut HomeState, index: usize, words: &str, time: &mut f64) {
        let drawn = menu_frame(ctx, show, state, index, Vec::new(), time);
        let found = drawn.iter().find(|(said, _)| said == words);
        let at = found.unwrap_or_else(|| panic!("{words:?} is not in the menu: {drawn:?}")).1 + vec2(6.0, 6.0);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)]] {
            menu_frame(ctx, show, state, index, events, time);
        }
    }

    /// A picture's menu has Use as Backdrop after Scaling; on the picture in use it reads Stop
    /// Using as Backdrop and takes it away. A video's menu, and a video input's, has neither.
    #[test]
    fn a_pictures_menu_sets_and_stops_the_backdrop_and_a_videos_has_neither() {
        use crate::backdrop::{Backdrop, Request};
        let mut show = Show::new(Vec::new());
        show.add_media(sp_model::MediaItem::new("Candle.jpg".into(), "/media/Candle.jpg".into()));
        show.add_media(sp_model::MediaItem::new("Loop.mp4".into(), "/media/Loop.mp4".into()));
        let settings = sp_model::NdiMedia { source: Some("PC (Camera)".to_owned()), muted: false };
        show.add_media(sp_model::MediaItem::ndi(sp_model::Uuid::new_v4(), "Camera".to_owned(), settings));
        show.add_media(sp_model::MediaItem::new("Lily.png".into(), "/media/Lily.png".into()));
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let (mut state, mut time) = (HomeState::default(), 0.0);
        let (set, stop) = ("Use as Backdrop", "Stop Using as Backdrop");
        // A picture: the entry stands after Scaling, before the moves.
        let drawn = menu_frame(&ctx, &show, &mut state, 0, Vec::new(), &mut time);
        let y = |words: &str| drawn.iter().find(|(said, _)| said == words).unwrap_or_else(|| panic!("{words}")).1.y;
        assert!(y("Scaling") < y(set) && y(set) < y("Move Earlier"), "{drawn:?}");
        // The row that shows its file is the last about the picture; a video input has no file.
        let file = crate::file_window::label();
        assert!(y(set) < y(file) && y(file) < y("Move Earlier"), "{drawn:?}");
        assert!(!drawn.iter().any(|(said, _)| said == stop), "{drawn:?}");
        // A video and a video input: neither entry.
        for index in [1, 2] {
            let drawn = menu_frame(&ctx, &show, &mut state, index, Vec::new(), &mut time);
            assert!(drawn.iter().any(|(said, _)| said == "Scaling"), "{drawn:?}");
            assert_eq!(drawn.iter().any(|(said, _)| said == file), index == 1, "{index}: {drawn:?}");
            assert!(!drawn.iter().any(|(said, _)| said == set || said == stop), "{index}: {drawn:?}");
        }
        // Chosen, it asks for this picture.
        let candle = show.media()[0].id;
        click_row(&ctx, &show, &mut state, 0, set, &mut time);
        assert_eq!(state.backdrop_request.take(), Some(Request::Item(candle)));
        // In use: its menu reads Stop Using as Backdrop, in the same place; another picture's
        // still offers to use it.
        state.backdrop = Some(Backdrop {
            id: sp_model::Uuid::new_v4(),
            file: "copy.jpg".to_owned(),
            name: "Candle.jpg".to_owned(),
            item: Some(candle),
            fit: sp_model::ImageFit::Fill,
            keep: true,
        });
        let in_use = menu_frame(&ctx, &show, &mut state, 0, Vec::new(), &mut time);
        let at =
            |drawn: &[(String, egui::Pos2)], words: &str| drawn.iter().find(|(said, _)| said == words).map(|d| d.1);
        assert_eq!(at(&in_use, stop).map(|at| at.y), Some(y(set)), "{in_use:?}");
        assert_eq!(at(&in_use, set), None, "{in_use:?}");
        let other = menu_frame(&ctx, &show, &mut state, 3, Vec::new(), &mut time);
        assert!(at(&other, set).is_some() && at(&other, stop).is_none(), "{other:?}");
        // Chosen, it takes the backdrop away; on the other picture, it asks for that one.
        click_row(&ctx, &show, &mut state, 0, stop, &mut time);
        assert_eq!(state.backdrop_request.take(), Some(Request::Remove));
        click_row(&ctx, &show, &mut state, 3, set, &mut time);
        assert_eq!(state.backdrop_request.take(), Some(Request::Item(show.media()[3].id)));
        // Its file is shown, and not while it is missing.
        click_row(&ctx, &show, &mut state, 0, file, &mut time);
        assert_eq!(state.show_file_request.take(), Some(crate::file_window::Place::Media(candle)));
        state.files.no_picture(&show.media()[0].path, crate::media::Unavailable::Missing);
        click_row(&ctx, &show, &mut state, 0, file, &mut time);
        assert_eq!(state.show_file_request, None);
    }

    /// A picture's menu offers to copy its file into the library, greyed once it is being copied and
    /// while its file is missing; a video input has no file and no such row.
    #[test]
    fn a_menu_copies_a_file_into_the_library_unless_it_is_being_copied_or_gone() {
        let mut show = Show::new(Vec::new());
        show.add_media(sp_model::MediaItem::new("Candle.jpg".into(), "/media/Candle.jpg".into()));
        let settings = sp_model::NdiMedia { source: Some("PC (Camera)".to_owned()), muted: false };
        show.add_media(sp_model::MediaItem::ndi(sp_model::Uuid::new_v4(), "Camera".to_owned(), settings));
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let (mut state, mut time) = (HomeState::default(), 0.0);
        let words = "Copy into the Library";
        let candle = show.media()[0].id;
        click_row(&ctx, &show, &mut state, 0, words, &mut time);
        assert_eq!(state.media_request.take(), Some(MediaRequest::CopyIn(candle)));
        let drawn = menu_frame(&ctx, &show, &mut state, 1, Vec::new(), &mut time);
        assert!(!drawn.iter().any(|(said, _)| said == words), "{drawn:?}");
        state.library_copies.waiting = vec![candle];
        click_row(&ctx, &show, &mut state, 0, words, &mut time);
        assert_eq!(state.media_request, None, "its turn comes");
        state.library_copies.waiting.clear();
        state.files.no_picture(&show.media()[0].path, crate::media::Unavailable::Missing);
        click_row(&ctx, &show, &mut state, 0, words, &mut time);
        assert_eq!(state.media_request, None, "its file is missing");
    }

    /// The Scaling menu of a new upright video has Scale to Fit ticked, and only that; a click on
    /// Scale to Fill asks for it, and it is the one ticked from then on.
    #[test]
    fn an_upright_videos_scaling_menu_ticks_fit_and_offers_fill() {
        use sp_model::ImageFit;
        let mut show = Show::new(Vec::new());
        let video = sp_model::MediaItem::new("Phone.mp4".into(), "/media/Phone.mp4".into());
        let id = video.id;
        show.add_media(video);
        assert!(show.fit_media_by_shape(id, (1080, 1920)).is_some());
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::studio::apply_style(&ctx);
        let (mut state, mut time) = (HomeState::default(), 0.0);
        // The three rows of the open menu, each with whether it is ticked.
        let rows = |show: &Show, state: &mut HomeState| {
            let item = show.media()[0].clone();
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                item_menu(ui, show, state, 0, &item);
            });
            let update = output.platform_output.accesskit_update.clone().expect("accesskit is on");
            output.drop_without_applying_deltas();
            ["Scale to Fill", "Scale to Fit", "Stretch to Fill"].map(|words| {
                let node = update.nodes.iter().find(|(_, node)| node.label() == Some(words));
                node.unwrap_or_else(|| panic!("{words} is not in the menu")).1.toggled()
                    == Some(egui::accesskit::Toggled::True)
            })
        };
        click_row(&ctx, &show, &mut state, 0, "Scaling", &mut time);
        assert_eq!(rows(&show, &mut state), [false, true, false], "shown whole");
        click_row(&ctx, &show, &mut state, 0, "Scale to Fill", &mut time);
        let Some(MediaRequest::Look(index, fit, looping)) = state.media_request.take() else {
            panic!("Scale to Fill asked for nothing")
        };
        assert_eq!((index, fit), (0, ImageFit::Fill));
        show.set_media_look(index, Some(fit), looping);
        assert!(show.fit_media_by_shape(id, (1080, 1920)).is_none(), "the choice stays");
        click_row(&ctx, &show, &mut state, 0, "Scaling", &mut time);
        assert_eq!(rows(&show, &mut state), [true, false, false], "filling the screen");
    }

    /// A time typed by hand is whole seconds up to an hour; nothing and 0 are no time of its own.
    #[test]
    fn a_time_typed_is_whole_seconds_and_nothing_or_0_is_the_usual() {
        for (typed, seconds) in [("7", Some(7)), (" 12 ", Some(12)), ("3600", Some(3600)), ("", None), ("0", None)] {
            assert_eq!(typed_seconds(typed), Ok(seconds), "{typed:?}");
        }
        for typed in ["3601", "-5", "2.5", "soon"] {
            assert!(typed_seconds(typed).is_err(), "{typed:?}");
        }
    }

    /// Show For ends with Another Time…, which asks for a field on the tile, for the picked out
    /// items of the clicked one's kind.
    #[test]
    fn another_time_is_typed_for_the_picked_items_of_the_same_kind() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut show = Show::new(Vec::new());
            let mut playlist = crate::media::Playlist::new("Loop".to_owned());
            for name in ["One.png", "Two.png", "Film.mp4"] {
                show.add_media(sp_model::MediaItem::new(name.into(), name.into()));
                playlist.files.push(name.into());
            }
            let id = playlist.id;
            let mut state = HomeState {
                media_playlist_shown: Some(id),
                media_playlists: vec![playlist],
                picked_media: vec![0, 1, 2],
                ..HomeState::default()
            };
            let ctx = egui::Context::default();
            crate::studio::apply_style(&ctx);
            let mut time = 0.0;
            click_row(&ctx, &show, &mut state, 0, "Show For", &mut time);
            click_row(&ctx, &show, &mut state, 0, "Another Time\u{2026}", &mut time);
            let asked = ctx.data(|data| data.get_temp::<TypingTime>(typing_time_id())).expect("asked for");
            assert_eq!((asked.playlist, asked.item), (id, show.media()[0].id));
            assert_eq!(asked.files, ["One.png", "Two.png"].map(std::path::PathBuf::from));
        });
    }

    #[test]
    fn a_media_choice_is_ticked_only_when_it_is_the_one_in_use() {
        let dissolve = Transition { seconds: 0.4, ..Transition::of(TransitionKind::Dissolve) };
        assert!(is_media_look(dissolve, TransitionKind::Dissolve, 0.4));
        assert!(!is_media_look(dissolve, TransitionKind::Dissolve, 1.0));
        // Cut takes no time: any Cut is Cut.
        assert!(is_media_look(
            Transition { seconds: 0.7, ..Transition::of(TransitionKind::Cut) },
            TransitionKind::Cut,
            0.0
        ));
        // A look from before the menu (another kind, or another time) ticks none of the four.
        let wipe = Transition::of(TransitionKind::Wipe);
        let slow = Transition { seconds: 2.5, ..Transition::of(TransitionKind::Dissolve) };
        for look in [wipe, slow] {
            assert!(!MEDIA_LOOKS.iter().any(|(kind, seconds)| is_media_look(look, *kind, *seconds)));
        }
    }

    #[test]
    fn the_third_slides_line_names_another_kind_in_use() {
        assert_eq!(another_words(TransitionKind::Cut), "Another\u{2026}");
        assert_eq!(another_words(TransitionKind::Dissolve), "Another\u{2026}");
        assert_eq!(another_words(TransitionKind::Wipe), "Wipe, and Others\u{2026}");
    }

    #[test]
    fn the_media_choices_are_the_four_of_the_design() {
        let said: Vec<String> = MEDIA_LOOKS.iter().map(|(kind, seconds)| media_look_words(*kind, *seconds)).collect();
        assert_eq!(said, ["Cut", "Dissolve, 0.4 s", "Dissolve, 1 s", "Fade, 1 s"]);
    }

    #[test]
    fn a_size_between_steps_ticks_the_nearest() {
        let mut state = HomeState::default();
        for (size, ticked) in [(150, 0), (210, 1), (280, 2)] {
            state.slide_size = Some(size);
            assert_eq!(size_ticked(&state), ticked);
        }
        // One kept from before the steps: the nearest to how wide the tiles are drawn.
        state.slide_size = None;
        for (wide, ticked) in [(120.0, 0), (176.0, 0), (181.0, 1), (244.0, 1), (246.0, 2), (400.0, 2)] {
            state.slide_tile_wide = wide;
            assert_eq!(size_ticked(&state), ticked, "{wide}");
        }
    }

    #[test]
    fn a_video_ends_as_its_own_choice_says_or_as_its_looping_did() {
        let mut item = sp_model::MediaItem::new("a.mp4".into(), "a.mp4".into());
        item.looping = false;
        assert_eq!(video_end(&item), VideoEnd::Stop);
        item.looping = true;
        assert_eq!(video_end(&item), VideoEnd::Loop);
        item.video.end_action = Some(VideoEnd::Next);
        assert_eq!(video_end(&item), VideoEnd::Next);
    }
}
