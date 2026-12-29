//! Turns a slide and a theme into a picture on the GPU. The same code draws outputs,
//! thumbnails and previews, so the operator sees what the audience sees. Knows nothing about
//! windows. (On a Raspberry Pi the picture is painted on the processor and handed to the GPU
//! finished: `cpu`; for the screens, on a thread of its own: `worker`.)

mod close_mark;
mod cpu;
mod edit;
mod fade_blend;
mod fonts;
mod gpu;
mod gradients;
mod lost;
mod media_pass;
mod old_pictures;
mod picture;
mod pictures;
mod readers;
mod scene;
mod see_through;
#[cfg(test)]
#[path = "../../sp-app/src/test_folder.rs"]
mod test_folder;
mod waiting;
mod worker;
mod yuv;

pub use close_mark::{CloseMark, MarkLook, Square};
pub use cpu::{NotDrawn, ProcessorPainter, slides_on_processor};
pub use edit::{CaretLine, TextLine, TextPlace, text_place};
pub use fade_blend::{FadeBlend, Weights, blend_weights};
pub use fonts::{Fonts, bundled_regular, copy_large_fonts_into_caches, keep_font_names_in, missing_fonts};
pub use gpu::{
    CachedSide, MovingPicture, OverContent, PaintError, Painter, Pixels, Turn, early_stages_on_processor,
    forget_frame_textures, moving_textures_made, read_pixels, read_pixels_gently, shows_nothing, target_texture,
    target_texture_for,
};
pub use lost::{
    device_lost, drawing, lost_from_now_on, panic_is_the_loss, panic_is_too_heavy_a_scene, set_device_lost, unless_lost,
};
pub use media_pass::{LoneMedia, MediaPass};
pub use old_pictures::draw_old_picture;
pub use picture::{Picture, PixelOrder};
pub use pictures::{MIRROR_SOURCE, forget_mirror, mirror_quiet, set_mirror_receiving, set_mirror_there, show_mirror};
pub use pictures::{
    NDI_FADE, NDI_HOLD, forget_ndi, input_picture_came, ndi_activity, ndi_changes, ndi_quiet, ndi_ready, ndi_taken,
    ndi_visibility, note_input_picture, on_taken_picture, set_ndi_receiving, show_input_thumbnail, show_ndi,
    show_taken, with_capture_pictures,
};
pub use pictures::{
    draw_kept_only, forget_picture, forget_unread, is_value_key, is_web_key, keep_pictures_for, keep_value_pictures,
    lock_waits, picture_kept, read_ahead, read_anew, read_it_later, set_picture_loader, set_small_picture_loader,
    set_window_picture_waker, show_picture, show_picture_if_gone, shown_picture, stand_in, value_key, web_key,
    with_async_pictures,
};
pub use pictures::{pictures_stuck, watch_picture_readers};
pub use readers::{AtFile, AtWork, Line, MOST_LEFT, Readers, Reads, ask};
pub use scene::{
    Around, Built, EditorBackdrop, Layers, MarkLeftOut, MeasuredWords, Parts, Placement, SHRINK_STEP, ScreenPicture,
    UnderOf, build_layer_parts, build_layers, build_layers_around, build_layers_for_editor, build_object,
    build_overlay, build_scene, build_under, cross_fade, draws_nothing, draws_picture, fade_cacheable, fit_rect,
    input_behind, layout_objects, longest_line, measure_words, object_frame, object_reach, plain_black, scrolls,
    scrolls_in_layout, set_ndi_tag_words, set_web_stand_in, shade_empty_boxes, show_placeholders, small_letter,
    take_end_mark_left_out, transition, under_of, with_screen_pictures, words_bend, words_fit_at, words_overflow,
};
pub use see_through::{Solid, SolidPass, see_through_transition, see_through_weights};
pub use vello;
pub use waiting::{
    WAITING_MODULES, Waiting, WaitingCode, WaitingCorner, WaitingCornerLaid, WaitingGrid, WaitingLaid, WaitingPart,
    WaitingShown, WaitingState, WaitingText, WaitingWords, waiting_corner_laid, waiting_grid, waiting_laid,
};

/// A testing switch's value (`SOFTPRESENTER_…`), honoured only in a test copy: one started with a
/// data folder of its own (`SOFTPRESENTER_DATA`). Left set on a church's computer, a switch that
/// makes the app fail on purpose does nothing there. The app's own list of the switches, and
/// which copies honour each, is `testing_aids` in sp-app.
pub(crate) fn testing_aid(name: &str) -> Option<String> {
    let test_copy = std::env::var_os("SOFTPRESENTER_DATA").is_some_and(|data| !data.is_empty());
    if test_copy { std::env::var(name).ok() } else { None }
}
pub use vello::wgpu;
pub use yuv::{PlanesWork, YuvChroma, YuvColours, YuvMatrix, YuvPlanes};
