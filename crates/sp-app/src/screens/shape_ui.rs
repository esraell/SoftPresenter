//! The Screens window's rows for a screen of another shape than the slides, such as an LED
//! wall: the part of its display it uses, whether it shows the whole slide or is filled by it,
//! and which part of the slide is kept.

use egui::{Color32, Rect, pos2, vec2};
use sp_model::{Keep, Placing};

use super::part::{LARGEST, SMALLEST};
use super::{Output, Part, Screen};
use crate::i18n::{t, tf};
use crate::quick_help::Hint;
use crate::studio::TEXT_DIM;

/// The slides' own shape, in the pixels a screen sent over NDI or DeckLink is drawn at.
const SLIDE: (u32, u32) = (1920, 1080);

/// Numbers that don't fit on the display: orange, as a warning.
const WARNING: Color32 = Color32::from_rgb(255, 170, 120);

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

/// A little picture of a screen inside `place`: a rectangle of its display's own shape, the part
/// of it the screen uses (all of it, usually), and where the slide sits in that, when it does not
/// fill it.
pub fn little_screen(place: Rect, size: Option<(u32, u32)>, screen: &Screen) -> (Rect, Rect, Option<Rect>) {
    let inside = |over: Rect, (w, h): (u32, u32)| {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        let scale = (over.width() / w).min(over.height() / h);
        Rect::from_center_size(over.center(), vec2(w * scale, h * scale))
    };
    let size = size.unwrap_or(SLIDE);
    let display = inside(place, size);
    let used = match screen.used_part() {
        None => display,
        Some(part) => {
            let scale = display.width() / size.0.max(1) as f32;
            let [left, top, wide, high] = part.on(size).map(|number| number as f32 * scale);
            Rect::from_min_size(pos2(display.left() + left, display.top() + top), vec2(wide, high))
        }
    };
    let own = screen.picture_size(Some(size)).unwrap_or(size);
    let beside = screen.picture.is_whole() && against(own) != Against::Same;
    (display, used, beside.then(|| inside(used, SLIDE)))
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

fn use_hint() -> &'static str {
    t(
        "screens.use.hint",
        "Some LED walls are sent an ordinary picture and show only a part of it. Only a part of it: the picture is drawn at that part\u{2019}s own size and put there without scaling, and the rest of the display is black.",
    )
}

fn numbers_hint() -> &'static str {
    t(
        "screens.use.numbers.hint",
        "The part in the display\u{2019}s own pixels: how wide and high it is, and how far from the display\u{2019}s left and top edges it starts. Your wall\u{2019}s installer knows these numbers.",
    )
}

/// The rows that choose the part of its display a screen uses, whose size is `size` when known.
fn use_rows(ui: &mut egui::Ui, screen: &mut Screen, size: Option<(u32, u32)>) {
    let why = (screen.look.key_of.is_some())
        .then(|| t("screens.picture.of_a_key", "A key has the same picture as the screen it is the key of"));
    let whole = Part::whole(size.unwrap_or(SLIDE));
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(t("screens.row.use", "Use")).color(TEXT_DIM)).hint(use_hint());
        ui.add_space(8.0);
        ui.add_enabled_ui(why.is_none(), |ui| {
            for (part, words) in [
                (false, t("screens.use.whole", "The whole display")),
                (true, t("screens.use.part", "Only a part of it")),
            ] {
                let on = screen.used_part().is_some() == part;
                let key = ui.add(egui::Button::selectable(on, words)).hint(use_hint());
                if key.reason(why.unwrap_or_default()).clicked() && !on {
                    // (Its numbers are kept while the whole is used; the first are the whole's
                    // own, so nothing on the screen changes until a number does.)
                    screen.part = Some(Part { used: part, ..screen.part.unwrap_or(whole) });
                }
            }
        });
    });
    ui.add_space(4.0);
    let used = why.is_none() && screen.used_part().is_some();
    let not = why.unwrap_or_else(|| t("screens.use.numbers.whole", "The whole display is used"));
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(used, |ui| {
            let mut part = screen.part.unwrap_or(whole);
            for (number, least, words) in [
                (&mut part.wide, SMALLEST, t("screens.use.wide", "Wide")),
                (&mut part.high, SMALLEST, t("screens.use.high", "High")),
                (&mut part.left, 0, t("screens.use.left", "From the left")),
                (&mut part.top, 0, t("screens.use.top", "From the top")),
            ] {
                // (A number typed is taken when it is whole, never digit by digit: each would be
                // a picture of another size on the wall.)
                let field = egui::DragValue::new(number)
                    .range(least..=LARGEST)
                    .speed(1.0)
                    .update_while_editing(false)
                    .prefix(format!("{words} "));
                ui.add(field).hint(numbers_hint()).reason(not);
            }
            if used {
                screen.part = Some(part);
            }
        });
    });
    // Always a line, so nothing moves: whose numbers these are, or that they don't fit.
    ui.add_space(4.0);
    let misfit = size.zip(screen.used_part()).filter(|(size, part)| used && !part.fits(*size));
    let (said, color) = match misfit {
        Some((size, _)) => {
            let size = size_words(Some(size));
            let words = tf(
                "screens.use.misfit",
                "This part doesn\u{2019}t fit on the display ({size}), so it is moved or made smaller to fit.",
                &[("size", &size)],
            );
            (words, WARNING)
        }
        None => (
            t(
                "screens.use.about",
                "For an LED wall that shows a part of the display. Its installer knows the numbers.",
            )
            .to_owned(),
            TEXT_DIM,
        ),
    };
    ui.label(egui::RichText::new(said).size(11.5).color(color));
}

/// The rows for the screen at `index`, whose display's (or window's) size is `size` when it is
/// known. True when anything was changed.
pub fn picture_rows(ui: &mut egui::Ui, screens: &mut [Screen], index: usize, size: Option<(u32, u32)>) -> bool {
    let Some(screen) = screens.get_mut(index) else { return false };
    let before = (screen.part, screen.picture);
    use_rows(ui, screen, size);
    let size = screen.picture_size(size);
    // Sent out, a screen is always of the slides' shape; a key is a copy of another's picture.
    let why = if screen.look.key_of.is_some() {
        Some(t("screens.picture.of_a_key", "A key has the same picture as the screen it is the key of"))
    } else if matches!(screen.output, Output::Ndi(_) | Output::DeckLink(_)) && screen.used_part().is_none() {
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
    (screen.part, screen.picture) != before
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
    fn the_little_screen_has_the_displays_shape_and_stays_in_its_place() {
        let place = Rect::from_min_size(egui::pos2(10.0, 20.0), vec2(500.0, 190.0));
        let mut wall = Screen::new("Wall".to_owned(), Output::Window);
        for size in [(1920, 1080), (1920, 384), (3840, 1080), (256, 1152), (0, 0)] {
            wall.picture = Placing::Whole;
            let (display, used, slide) = little_screen(place, Some(size), &wall);
            assert!(place.expand(0.01).contains_rect(display), "{size:?}");
            assert_eq!(display, used);
            // (A display of no size, as a window just opened may say, has no shape of its own.)
            assert_eq!(slide.is_some(), size != (1920, 1080) && size != (0, 0), "{size:?}");
            assert!(slide.is_none_or(|slide| used.expand(0.01).contains_rect(slide)), "{size:?}");
            wall.picture = Placing::Fill(Keep::Middle);
            assert_eq!(little_screen(place, Some(size), &wall).2, None);
        }
        assert_eq!(little_screen(place, None, &wall).0.height(), 190.0);
        wall.part = Some(Part { used: true, wide: 1920, high: 540, left: 0, top: 540 });
        let (display, used, _) = little_screen(place, None, &wall);
        assert!((used.top() - display.center().y).abs() < 0.01 && (used.bottom() - display.bottom()).abs() < 0.01);
    }
}
