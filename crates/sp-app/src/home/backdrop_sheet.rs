//! Choose a Backdrop: the dark window (New Presentation's look, the page dimmed behind it) that
//! Settings › Screens' Backdrop card opens with CHANGE… and CHOOSE A PICTURE….
//!
//! One sentence saying what a backdrop is; every picture in the media bin, whatever media
//! playlist the bin shows, never a video or a video input; a joined strip All Media | each
//! media playlist that has a picture (left out when none has); a box that leaves the tiles
//! whose name has what is typed; the tiles, in a part 320 tall that scrolls by itself, so the
//! window keeps its size; and at the foot PICTURES ONLY, FROM THIS COMPUTER… (the computer's
//! own file window; the file becomes the backdrop without going into the bin) and CANCEL. A
//! click on a tile sets it and closes the window.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sp_engine::Show;
use sp_model::Uuid;

use super::{HomeState, ThumbOf};
use crate::backdrop::Request;
use crate::i18n::t;
use crate::kit;
use crate::quick_help::Hint;
use crate::studio::{LINE, TEXT, TEXT_DIM, TEXT_FAINT, fixed, fixed_semibold, paint_spaced, spaced_within};

/// The window, open: the media playlist whose pictures it lists (all media with none), and
/// what is typed in Find a picture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choosing {
    pub playlist: Option<Uuid>,
    pub find: String,
    /// The box takes the keyboard as the window opens.
    pub focused: bool,
}

/// The room inside the window's frame (`kit::sheet_frame` adds 18 each side).
const INSIDE: f32 = 684.0;
const TITLE_ROW: f32 = 30.0;
/// The tiles' part: this tall whatever it holds, scrolling by itself.
const TILES: f32 = 320.0;
/// A tile is at least this wide, with this much between tiles.
const TILE_LEAST: f32 = 136.0;
const TILE_APART: f32 = 12.0;
/// Under a tile's picture, its name: this far down, in a line this tall.
const NAME_UNDER: f32 = 6.0;
const NAME_TALL: f32 = 14.0;
/// The Find a picture box.
const FIND: egui::Vec2 = vec2(200.0, kit::STRIP);
/// A key at the window's foot: this tall, and at least this wide.
const FOOT_KEY: egui::Vec2 = vec2(96.0, 32.0);

pub(crate) fn window_id() -> egui::Id {
    egui::Id::unique("Choose a Backdrop")
}

fn find_id() -> egui::Id {
    egui::Id::unique("backdrop find a picture")
}

/// The pictures the window lists: each picture of the media bin (never a video or a video
/// input), by its place in the bin, that is in `playlist` (all with none) and whose name has
/// `find` (any with nothing typed), in the bin's order.
pub(crate) fn listed(show: &Show, state: &HomeState, playlist: Option<Uuid>, find: &str) -> Vec<usize> {
    let within = playlist.and_then(|id| state.media_playlists.iter().find(|list| list.id == id));
    let find = find.trim().to_lowercase();
    show.media()
        .iter()
        .enumerate()
        .filter(|(_, item)| crate::backdrop::item_is_picture(item))
        .filter(|(_, item)| within.is_none_or(|list| list.has(&item.path)))
        .filter(|(_, item)| find.is_empty() || item.name.to_lowercase().contains(&find))
        .map(|(index, _)| index)
        .collect()
}

/// The media playlists that have a picture, for the strip: each one's id and name.
pub(crate) fn playlists(show: &Show, state: &HomeState) -> Vec<(Uuid, String)> {
    let pictures: Vec<&sp_model::MediaItem> =
        show.media().iter().filter(|item| crate::backdrop::item_is_picture(item)).collect();
    state
        .media_playlists
        .iter()
        .filter(|list| pictures.iter().any(|item| list.has(&item.path)))
        .map(|list| (list.id, list.name.clone()))
        .collect()
}

/// The window, while it is open.
pub fn window(
    ui: &mut egui::Ui,
    show: &Show,
    state: &mut HomeState,
    thumb: &mut dyn FnMut(ThumbOf) -> Option<(egui::TextureId, bool)>,
) {
    let Some(mut choosing) = state.backdrop_choosing.clone() else { return };
    let lists = playlists(show, state);
    // A media playlist deleted, or left without a picture, while the window is open: all media.
    if choosing.playlist.is_some_and(|id| !lists.iter().any(|(have, _)| *have == id)) {
        choosing.playlist = None;
    }
    let in_use = state.backdrop.as_ref().and_then(|backdrop| backdrop.item);
    let mut close = ui.input(|input| input.key_pressed(egui::Key::Escape));
    let mut picked = None;
    let mut from_computer = false;
    kit::sheet(ui.ctx(), window_id(), vec2(0.0, -20.0), |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.set_width(INSIDE);
        let (row, _) = ui.allocate_exact_size(vec2(INSIDE, TITLE_ROW), Sense::hover());
        kit::sheet_title(ui, row.left_center(), t("settings.backdrop.choose.title", "Choose a Backdrop"));
        let key = Rect::from_min_size(row.right_top() - vec2(24.0, 0.0), vec2(30.0, 30.0));
        let x = kit::sheet_close(ui, key, ui.scope_id().with("close"));
        x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("import.close", "Close")));
        close |= x.hint(t("quickhelp.sheet.close", "Close this window.")).clicked();
        ui.add_space(12.0);
        // The one sentence, at most about 62 characters wide.
        let lead = t(
            "settings.backdrop.choose.lead",
            "One picture that stays up where the screens would be black. Slides, media and props go over it; Clear All comes back to it.",
        );
        let lead = ui.painter().layout(lead.to_owned(), egui::FontId::proportional(13.0), TEXT_DIM, 484.0);
        let (place, _) = ui.allocate_exact_size(vec2(INSIDE, lead.size().y), Sense::hover());
        ui.painter().galley(place.min, lead, TEXT_DIM);
        ui.add_space(14.0);
        // The strip (when a media playlist has a picture) and the box.
        let (bar, _) = ui.allocate_exact_size(vec2(INSIDE, kit::STRIP), Sense::hover());
        let mut left = bar.min.x;
        if !lists.is_empty() {
            let chosen = strip(ui, bar, &lists, choosing.playlist);
            if let Some(chosen) = chosen.picked {
                choosing.playlist = chosen;
            }
            left = chosen.right + 24.0;
        }
        let find = Rect::from_min_size(pos2(left, bar.min.y), FIND);
        let faint = t("settings.backdrop.choose.find", "Find a picture");
        let field = kit::text_field(ui, find, find_id(), &mut choosing.find, faint);
        if !choosing.focused {
            field.request_focus();
            choosing.focused = true;
        }
        field.hint(t("quickhelp.backdrop.find", "Type part of a picture\u{2019}s name to leave only those tiles."));
        ui.add_space(12.0);
        // The tiles: their part keeps its height and scrolls by itself.
        let (tiles, _) = ui.allocate_exact_size(vec2(INSIDE, TILES), Sense::hover());
        let pictures = listed(show, state, choosing.playlist, &choosing.find);
        if pictures.is_empty() {
            let words = if !choosing.find.trim().is_empty() {
                t("settings.backdrop.choose.none_found", "No picture has that in its name.")
            } else if choosing.playlist.is_some() {
                t("settings.backdrop.choose.none_in_playlist", "No pictures in this media playlist.")
            } else {
                t("settings.backdrop.choose.none", "No pictures in the media bin yet.")
            };
            ui.painter().text(
                tiles.min + vec2(2.0, 4.0),
                Align2::LEFT_TOP,
                words,
                egui::FontId::proportional(13.0),
                TEXT_DIM,
            );
        } else {
            let mut tiles_ui = ui.new_child(egui::UiBuilder::new().max_rect(tiles));
            picked = tiles_in(&mut tiles_ui, show, state, &pictures, in_use, thumb);
        }
        ui.add_space(14.0);
        // The foot: the note, then the two keys at the right.
        let (foot, _) = ui.allocate_exact_size(vec2(INSIDE, FOOT_KEY.y + 2.0), Sense::hover());
        let note = t("settings.backdrop.choose.only", "Pictures only").to_uppercase();
        let at = pos2(foot.min.x, foot.min.y + FOOT_KEY.y / 2.0);
        paint_spaced(ui, at, Align2::LEFT_CENTER, &note, fixed(10.5), TEXT_FAINT, 0.9);
        let look = kit::CapsKey::sheet();
        let cancel = t("dialogs.new_song.cancel", "Cancel");
        let wide = kit::caps_key_width(ui, cancel, look).max(FOOT_KEY.x);
        let key = Rect::from_min_size(pos2(foot.max.x - wide, foot.min.y), vec2(wide, FOOT_KEY.y));
        close |= kit::caps_key(ui, key, ui.scope_id().with("cancel"), cancel, look)
            .hint(t("quickhelp.backdrop.cancel", "Close this window and leave the backdrop as it is."))
            .clicked();
        let computer = t("settings.backdrop.choose.computer", "From This Computer\u{2026}");
        let wide = kit::caps_key_width(ui, computer, look).max(FOOT_KEY.x);
        let key = Rect::from_min_size(pos2(key.min.x - 8.0 - wide, foot.min.y), vec2(wide, FOOT_KEY.y));
        from_computer = kit::caps_key(ui, key, ui.scope_id().with("from this computer"), computer, look)
            .hint(t(
                "quickhelp.backdrop.computer",
                "Choose a picture file on this computer. It becomes the backdrop without going into the media bin.",
            ))
            .clicked();
    });
    if let Some(item) = picked {
        state.backdrop_request = Some(Request::Item(item));
        close = true;
    } else if from_computer {
        // The window stays until a file is chosen: left without one, it is still here.
        state.backdrop_request = Some(Request::AskFile);
    }
    if close {
        state.backdrop_choosing = None;
        ui.ctx().request_repaint();
    } else if state.backdrop_choosing.as_ref() != Some(&choosing) {
        state.backdrop_choosing = Some(choosing);
        ui.ctx().request_repaint();
    }
}

/// What the strip gave: the part chosen by a click (all media is `None`), and where it ends.
struct Strip {
    picked: Option<Option<Uuid>>,
    right: f32,
}

/// The joined strip All Media | each media playlist that has a picture, at the left of `bar`:
/// each part as wide as its words ask (96 at least), the whole at most 62% of the bar, where
/// it scrolls sideways.
fn strip(ui: &mut egui::Ui, bar: Rect, lists: &[(Uuid, String)], chosen: Option<Uuid>) -> Strip {
    let all = t("media.all", "All Media").to_owned();
    let parts: Vec<(Option<Uuid>, &str)> = std::iter::once((None, all.as_str()))
        .chain(lists.iter().map(|(id, name)| (Some(*id), name.as_str())))
        .collect();
    let font = crate::studio::semibold(12.0);
    let widths: Vec<f32> = parts
        .iter()
        .map(|(_, words)| {
            (ui.painter().layout_no_wrap((*words).to_owned(), font.clone(), TEXT).size().x + 24.0).max(96.0)
        })
        .collect();
    let inside = widths.iter().sum::<f32>() + 2.0 * (parts.len() - 1) as f32;
    let wide = (inside + 6.0).min(bar.width() * 0.62);
    let well = Rect::from_min_size(bar.min, vec2(wide, kit::STRIP));
    kit::strip_well(ui.painter(), well);
    let mut picked = None;
    let mut strip_ui = ui.new_child(egui::UiBuilder::new().max_rect(well.shrink(3.0)));
    egui::ScrollArea::horizontal()
        .id_salt("backdrop media playlists")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .auto_shrink([false, false])
        .show(&mut strip_ui, |ui| {
            let (whole, _) = ui.allocate_exact_size(vec2(inside, kit::STRIP - 6.0), Sense::hover());
            let mut x = whole.min.x;
            for ((id, words), part_wide) in parts.iter().zip(&widths) {
                let cell = Rect::from_min_size(pos2(x, whole.min.y), vec2(*part_wide, whole.height()));
                let part = kit::strip_part(ui, cell, ui.scope_id().with(("playlist", *id)), words, *id == chosen);
                if part
                    .hint(t("quickhelp.backdrop.playlist", "Show every picture, or only this media playlist\u{2019}s."))
                    .clicked()
                {
                    picked = Some(*id);
                }
                x += part_wide + 2.0;
            }
        });
    Strip { picked, right: well.max.x }
}

/// The tiles of `pictures` (places in the media bin), in the part `ui` has: as many across as
/// fit at 136 wide or more. Gives the bin's item a click chose.
fn tiles_in(
    ui: &mut egui::Ui,
    show: &Show,
    state: &HomeState,
    pictures: &[usize],
    in_use: Option<Uuid>,
    thumb: &mut dyn FnMut(ThumbOf) -> Option<(egui::TextureId, bool)>,
) -> Option<Uuid> {
    let room = ui.max_rect().width() - 4.0;
    let across = (((room + TILE_APART) / (TILE_LEAST + TILE_APART)).floor() as usize).max(1);
    let wide = ((room - TILE_APART * (across - 1) as f32) / across as f32).floor();
    let picture = vec2(wide, (wide * 9.0 / 16.0).round());
    let tile = vec2(wide, picture.y + NAME_UNDER + NAME_TALL);
    let rows = pictures.len().div_ceil(across);
    let tall = rows as f32 * (tile.y + TILE_APART) - TILE_APART + 4.0;
    let mut picked = None;
    let scroll = egui::scroll_area::ScrollSource::MOUSE_WHEEL | egui::scroll_area::ScrollSource::SCROLL_BAR;
    egui::ScrollArea::vertical().id_salt("backdrop pictures").scroll_source(scroll).auto_shrink([false, false]).show(
        ui,
        |ui| {
            let (whole, _) = ui.allocate_exact_size(vec2(room + 4.0, tall), Sense::hover());
            for (place, index) in pictures.iter().enumerate() {
                let Some(item) = show.media().get(*index) else { continue };
                let at = vec2(
                    2.0 + (place % across) as f32 * (wide + TILE_APART),
                    2.0 + (place / across) as f32 * (tile.y + TILE_APART),
                );
                let rect = Rect::from_min_size(whole.min + at, tile);
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let response = ui.interact(rect, ui.scope_id().with(("backdrop tile", item.id)), Sense::click());
                let image = Rect::from_min_size(rect.min, picture);
                ui.painter().rect_filled(image, 7.0, Color32::BLACK);
                // One missing or unreadable has no picture to wait for.
                let readable = !state.media_unavailable.contains_key(&item.id);
                // Its small copy still being read leaves the tile black: the window is woken
                // when it comes, so nothing here asks to be drawn again.
                if readable && let Some((texture, _)) = thumb(ThumbOf::Media(*index)) {
                    egui::Image::from_texture((texture, picture)).corner_radius(7.0).paint_at(ui, image);
                }
                let on = in_use == Some(item.id);
                let hot = response.hovered() || response.has_focus();
                let ring = if on {
                    Stroke::new(2.0, kit::HOT)
                } else if hot {
                    Stroke::new(2.0, kit::SEL)
                } else {
                    Stroke::new(1.0, LINE)
                };
                ui.painter().rect_stroke(image, 7.0, ring, StrokeKind::Inside);
                let ink = if on { TEXT } else { TEXT_DIM };
                let label = crate::media::label(&item.name, show.media()).to_uppercase();
                let name = spaced_within(ui, &label, fixed_semibold(10.5), ink, 0.63, wide);
                let cut = name.elided;
                let y = image.max.y + NAME_UNDER + (NAME_TALL - name.size().y) / 2.0;
                ui.painter().galley(pos2(rect.min.x, y), name, ink);
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &item.name));
                let hint = t("quickhelp.backdrop.set", "Use this picture as the backdrop.");
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.full_name_and_hint(hint, cut.then_some(item.name.as_str())).clicked() {
                    picked = Some(item.id);
                }
            }
        },
    );
    picked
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
        let output = ctx.run_ui(raw, |ui| window(ui, show, state, &mut |_| None));
        let mut words = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut words));
        output.drop_without_applying_deltas();
        words
    }

    fn settled(ctx: &egui::Context, show: &Show, state: &mut HomeState) -> Vec<(String, Rect)> {
        (0..3).map(|_| frame(ctx, show, state, Vec::new())).last().expect("three frames")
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

    /// A bin with two pictures, a video and a video input; the media playlist Funeral has the
    /// picture Candle and the video, and Empty has only the video.
    fn bin() -> (Show, HomeState) {
        let mut show = Show::new(Vec::new());
        show.add_media(sp_model::MediaItem::new("Candle.jpg".into(), "/media/Candle.jpg".into()));
        show.add_media(sp_model::MediaItem::new("Loop.mp4".into(), "/media/Loop.mp4".into()));
        let settings = sp_model::NdiMedia { source: Some("PC (Camera)".to_owned()), muted: false };
        show.add_media(sp_model::MediaItem::ndi(Uuid::new_v4(), "Camera".to_owned(), settings));
        show.add_media(sp_model::MediaItem::new("Lily.png".into(), "/media/Lily.png".into()));
        let list = |name: &str, files: &[&str]| crate::media::Playlist {
            files: files.iter().map(std::path::PathBuf::from).collect(),
            ..crate::media::Playlist::new(name.to_owned())
        };
        let state = HomeState {
            media_playlists: vec![
                list("Funeral", &["/media/Candle.jpg", "/media/Loop.mp4"]),
                list("Empty", &["/media/Loop.mp4"]),
            ],
            backdrop_choosing: Some(Choosing::default()),
            ..HomeState::default()
        };
        (show, state)
    }

    fn ctx() -> egui::Context {
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        ctx
    }

    #[test]
    fn the_window_lists_pictures_only_by_media_playlist_and_by_name() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (show, mut state) = bin();
            let ctx = ctx();
            let drawn = settled(&ctx, &show, &mut state);
            let has = |drawn: &[(String, Rect)], words: &str| drawn.iter().any(|(said, _)| said == words);
            for words in ["CHOOSE A BACKDROP", "All Media", "Funeral", "CANDLE", "LILY", "PICTURES ONLY", "CANCEL"] {
                assert!(has(&drawn, words), "{words}: {drawn:?}");
            }
            assert!(has(&drawn, "FROM THIS COMPUTER\u{2026}"), "{drawn:?}");
            // Never a video or a video input; never a media playlist without a picture.
            for words in ["LOOP", "CAMERA", "Empty"] {
                assert!(!has(&drawn, words), "{words}: {drawn:?}");
            }
            assert_eq!(listed(&show, &state, None, ""), vec![0, 3]);
            // The strip: one media playlist's pictures.
            click(&ctx, &show, &mut state, "Funeral");
            let funeral = state.media_playlists[0].id;
            assert_eq!(state.backdrop_choosing.as_ref().and_then(|choosing| choosing.playlist), Some(funeral));
            let drawn = settled(&ctx, &show, &mut state);
            assert!(has(&drawn, "CANDLE") && !has(&drawn, "LILY"), "{drawn:?}");
            click(&ctx, &show, &mut state, "All Media");
            assert_eq!(state.backdrop_choosing.as_ref().and_then(|choosing| choosing.playlist), None);
            // The box: the tiles whose name has what is typed, in either case.
            assert_eq!(listed(&show, &state, None, " lil "), vec![3]);
            assert_eq!(listed(&show, &state, Some(funeral), "lil"), Vec::<usize>::new());
            state.backdrop_choosing.as_mut().expect("open").find = "zzz".to_owned();
            let drawn = settled(&ctx, &show, &mut state);
            assert!(has(&drawn, "No picture has that in its name."), "{drawn:?}");
            // The window is the same size with tiles and with none.
            assert!(has(&drawn, "PICTURES ONLY") && state.backdrop_request.is_none());
        });
    }

    /// Still means still: with the tiles' small copies not there (still being read, or never
    /// to come), the open window asks for no drawing of its own; the window is woken when a
    /// copy arrives.
    #[test]
    fn the_window_asks_for_no_drawing_while_its_tiles_wait_for_their_pictures() {
        let (show, mut state) = bin();
        let ctx = ctx();
        settled(&ctx, &show, &mut state);
        for _ in 0..3 {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))),
                ..Default::default()
            };
            let output = ctx.run_ui(raw, |ui| window(ui, &show, &mut state, &mut |_| None));
            let delay = output.viewport_output.get(&egui::ViewportId::ROOT).map(|viewport| viewport.repaint_delay);
            // (The box's caret may ask for its blink, a good part of a second on.)
            assert!(delay.is_some_and(|delay| delay >= std::time::Duration::from_millis(200)), "{delay:?}");
            output.drop_without_applying_deltas();
        }
    }

    #[test]
    fn a_tile_sets_the_backdrop_and_closes_and_cancel_and_escape_leave_it() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let (show, mut state) = bin();
            let ctx = ctx();
            click(&ctx, &show, &mut state, "LILY");
            assert_eq!(state.backdrop_request.take(), Some(Request::Item(show.media()[3].id)));
            assert!(state.backdrop_choosing.is_none(), "a click sets it and closes");
            // Cancel.
            state.backdrop_choosing = Some(Choosing::default());
            click(&ctx, &show, &mut state, "CANCEL");
            assert!(state.backdrop_choosing.is_none() && state.backdrop_request.is_none());
            // Escape.
            state.backdrop_choosing = Some(Choosing::default());
            settled(&ctx, &show, &mut state);
            let escape = egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&ctx, &show, &mut state, vec![escape]);
            assert!(state.backdrop_choosing.is_none() && state.backdrop_request.is_none());
            // From This Computer: the file window is asked for, and this one stays until a file
            // is chosen.
            state.backdrop_choosing = Some(Choosing::default());
            click(&ctx, &show, &mut state, "FROM THIS COMPUTER\u{2026}");
            assert_eq!(state.backdrop_request.take(), Some(Request::AskFile));
            assert!(state.backdrop_choosing.is_some());
            // Closing Settings closes it.
            state.preferences_open = true;
            assert!(state.settings_dialog_open(), "Escape and the show's keys are the window's");
            state.close_settings();
            assert!(state.backdrop_choosing.is_none());
        });
    }
}
