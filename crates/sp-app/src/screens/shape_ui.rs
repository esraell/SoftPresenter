//! The Screens window's rows for a screen of another shape than the slides, such as an LED
//! wall: whether it shows the whole slide or is filled by it, and which part is kept.

use egui::{Rect, vec2};
use sp_model::{Keep, Placing};

use super::{Output, Screen};
use crate::i18n::t;
use crate::quick_help::Hint;
use crate::studio::TEXT_DIM;

/// The slides' own shape, in the pixels a screen sent over NDI or DeckLink is drawn at.
const SLIDE: (u32, u32) = (1920, 1080);

/// How a screen's shape differs from the slides'.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Against {
    Same,
    Wider,
    Taller,
}

/// A screen within a hundredth of the slides' shape counts as theirs: a 1366 × 768 display is
/// no other shape to anybody looking at it.
fn against((w, h): (u32, u32)) -> Against {
    let (wide, tall) = (f64::from(w) * f64::from(SLIDE.1), f64::from(h) * f64::from(SLIDE.0));
    if (wide - tall).abs() <= tall * 0.01 {
        Against::Same
    } else if wide > tall {
        Against::Wider
    } else {
        Against::Taller
    }
}

/// A screen's size in words, "1920 × 384"; the slides' own while the screen's isn't known.
pub fn size_words(size: Option<(u32, u32)>) -> String {
    let (w, h) = size.unwrap_or(SLIDE);
    format!("{w} \u{d7} {h}")
}

/// The word a command says and takes for the part of the slide kept.
pub fn keep_word(keep: Keep, size: Option<(u32, u32)>) -> &'static str {
    let taller = size.is_some_and(|size| against(size) == Against::Taller);
    match (keep, taller) {
        (Keep::Middle, _) => "middle",
        (Keep::Start, false) => "top",
        (Keep::Start, true) => "left",
        (Keep::End, false) => "bottom",
        (Keep::End, true) => "right",
    }
}

/// The part of the slide a command's word names.
pub fn parse_keep(word: &str) -> Option<Keep> {
    match word.trim().to_lowercase().as_str() {
        "top" | "left" => Some(Keep::Start),
        "middle" | "center" | "centre" => Some(Keep::Middle),
        "bottom" | "right" => Some(Keep::End),
        _ => None,
    }
}

/// A little picture of a screen inside `place`: a rectangle of the screen's own shape, and where
/// the slide sits in it, when it does not fill it.
pub fn little_screen(place: Rect, size: Option<(u32, u32)>, placing: Placing) -> (Rect, Option<Rect>) {
    let inside = |over: Rect, (w, h): (u32, u32)| {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        let scale = (over.width() / w).min(over.height() / h);
        Rect::from_center_size(over.center(), vec2(w * scale, h * scale))
    };
    let size = size.unwrap_or(SLIDE);
    let screen = inside(place, size);
    let beside = placing.is_whole() && against(size) != Against::Same;
    (screen, beside.then(|| inside(screen, SLIDE)))
}

fn picture_hint() -> &'static str {
    t(
        "screens.picture.hint",
        "For a screen that is wider or taller than the slides, such as an LED wall. Show the whole slide: nothing is cut off, and the rest of the screen stays empty. Fill the screen: the slide covers all of it, and what doesn\u{2019}t fit is cut off. A background as wide as the screen shows whole.",
    )
}

fn keep_hint() -> &'static str {
    t(
        "screens.picture.keep.hint",
        "Which part of the slide stays on the screen when it is filled. Put the words in that part.",
    )
}

/// The rows for the screen at `index`, whose size is `size` when it is known. True when
/// anything was changed.
pub fn picture_rows(ui: &mut egui::Ui, screens: &mut [Screen], index: usize, size: Option<(u32, u32)>) -> bool {
    let Some(screen) = screens.get_mut(index) else { return false };
    let before = screen.picture;
    // Sent out, a screen is always of the slides' shape; a key is a copy of another's picture.
    let why = if screen.look.key_of.is_some() {
        Some(t("screens.picture.of_a_key", "A key has the same picture as the screen it is the key of"))
    } else if matches!(screen.output, Output::Ndi(_) | Output::DeckLink(_)) {
        Some(t("screens.picture.sent_out", "This screen is sent out in the slides\u{2019} own shape"))
    } else {
        None
    };
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(t("screens.row.picture", "Picture")).color(TEXT_DIM)).hint(picture_hint());
        ui.add_space(8.0);
        ui.add_enabled_ui(why.is_none(), |ui| {
            for (fill, words) in [
                (false, t("screens.picture.whole", "Show the whole slide")),
                (true, t("screens.picture.fill", "Fill the screen")),
            ] {
                let on = screen.picture.is_whole() != fill;
                let key = ui.add(egui::Button::selectable(on, words)).hint(picture_hint());
                if key.reason(why.unwrap_or_default()).clicked() && !on {
                    screen.picture = if fill { Placing::Fill(Keep::default()) } else { Placing::Whole };
                }
            }
        });
    });
    ui.add_space(4.0);
    let shape = size.map(against);
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(t("screens.picture.keep", "Keep")).color(TEXT_DIM)).hint(keep_hint());
        ui.add_space(8.0);
        let filled = match screen.picture {
            Placing::Fill(keep) => Some(keep),
            Placing::Whole => None,
        };
        let not =
            why.unwrap_or_else(|| t("screens.picture.keep.whole", "The whole slide is shown: nothing is cut off"));
        let words = if shape == Some(Against::Taller) {
            [
                t("screens.picture.left", "Left"),
                t("screens.picture.middle", "Middle"),
                t("screens.picture.right", "Right"),
            ]
        } else {
            [
                t("screens.picture.top", "Top"),
                t("screens.picture.middle", "Middle"),
                t("screens.picture.bottom", "Bottom"),
            ]
        };
        ui.add_enabled_ui(why.is_none() && filled.is_some(), |ui| {
            for (keep, words) in Keep::ALL.into_iter().zip(words) {
                let key = ui.add(egui::Button::selectable(filled == Some(keep), words)).hint(keep_hint());
                if key.reason(not).clicked() {
                    screen.picture = Placing::Fill(keep);
                }
            }
        });
    });
    // What the choice comes to on this very screen, in words: always a line, so nothing moves.
    ui.add_space(4.0);
    let said = match (why, shape, screen.picture.is_whole()) {
        (Some(why), ..) => why,
        (None, None, _) => {
            t("screens.picture.about", "For a screen of another shape than the slides, such as an LED wall.")
        }
        (None, Some(Against::Same), _) => {
            t("screens.picture.same", "This screen has the slides\u{2019} own shape, so both look the same.")
        }
        (None, Some(Against::Wider), true) => {
            t("screens.picture.whole.wider", "This screen is wider than the slides: it is empty at the left and right.")
        }
        (None, Some(Against::Taller), true) => {
            t("screens.picture.whole.taller", "This screen is taller than the slides: it is empty above and below.")
        }
        (None, Some(Against::Wider), false) => {
            t("screens.picture.fill.wider", "This screen is wider than the slides: part of their height is cut off.")
        }
        (None, Some(Against::Taller), false) => {
            t("screens.picture.fill.taller", "This screen is taller than the slides: part of their width is cut off.")
        }
    };
    ui.label(egui::RichText::new(said).size(11.5).color(TEXT_DIM));
    screen.picture != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screens_shape_is_told_from_the_slides() {
        for (size, shape) in [
            ((1920, 1080), Against::Same),
            ((3840, 2160), Against::Same),
            ((1366, 768), Against::Same),
            ((1920, 384), Against::Wider),
            ((2432, 640), Against::Wider),
            ((256, 1152), Against::Taller),
            ((1920, 1200), Against::Taller),
            ((1600, 1200), Against::Taller),
        ] {
            assert_eq!(against(size), shape, "{size:?}");
        }
    }

    #[test]
    fn the_word_for_the_part_kept_is_read_back_as_that_part() {
        for size in [None, Some((1920, 384)), Some((256, 1152)), Some((1920, 1080))] {
            for keep in Keep::ALL {
                assert_eq!(parse_keep(keep_word(keep, size)), Some(keep), "{size:?}");
            }
        }
        assert_eq!(parse_keep("sideways"), None);
    }

    #[test]
    fn the_little_screen_has_the_screens_shape_and_stays_in_its_place() {
        let place = Rect::from_min_size(egui::pos2(10.0, 20.0), vec2(500.0, 190.0));
        for size in [(1920, 1080), (1920, 384), (3840, 1080), (256, 1152), (0, 0)] {
            let (screen, slide) = little_screen(place, Some(size), Placing::Whole);
            assert!(place.expand(0.01).contains_rect(screen), "{size:?}");
            assert_eq!(slide.is_some(), size != (1920, 1080), "{size:?}");
            assert!(slide.is_none_or(|slide| screen.expand(0.01).contains_rect(slide)), "{size:?}");
            assert_eq!(little_screen(place, Some(size), Placing::Fill(Keep::Middle)).1, None);
        }
        assert_eq!(little_screen(place, None, Placing::Whole).0.height(), 190.0);
    }
}
