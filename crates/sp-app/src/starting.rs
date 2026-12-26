//! On Windows, where the app's window is shown only once it has a picture (`show_home_window`), a
//! small window says that SoftPresenter is starting until then: up as soon as this start has the
//! data folder, gone once the app's own window is up, so nobody clicks again, or ends it, for want
//! of a sign of life. It has a thread of its own, as the main one is busy starting, and is drawn
//! by plain Windows drawing (`sp_winapi::Sign`), as the graphics driver is what some computers are
//! slow with. One look for everybody, as the app itself is always dark. None in a quiet run, and
//! none on other systems.
//!
//! The picture is `assets/starting/`, one for each display scale from 100 to 250 %, shown as it is,
//! never stretched; the words are drawn over it. Before any message of the start's own it is taken
//! down ([`down`]).

#[cfg(windows)]
use std::sync::{Mutex, PoisonError};
#[cfg(any(windows, test))]
use std::time::Duration;

#[cfg(any(windows, test))]
use sp_winapi::SignFace;

/// A start that takes longer than this is said in the log to have been slow.
#[cfg(any(windows, test))]
const SLOW: Duration = Duration::from_secs(3);

/// The window's size at 100 %.
#[cfg(any(windows, test))]
const SIZE: (u32, u32) = (480, 272);
/// The box the words are in the middle of, at 100 %: left, top, right, bottom.
#[cfg(any(windows, test))]
const WORDS_AT: [u32; 4] = [0, 160, 480, 184];
/// The size of the words' letters at 100 %.
#[cfg(any(windows, test))]
const LETTERS: u32 = 15;
#[cfg(any(windows, test))]
const WORDS_COLOUR: [u8; 3] = [0xf3, 0xf3, 0xef];
/// What the picture stands on, the app's own background.
#[cfg(any(windows, test))]
pub const GROUND: [u8; 3] = [0x0c, 0x0c, 0x0c];
#[cfg(any(windows, test))]
const EDGE: [u8; 3] = [0x2a, 0x2a, 0x2a];

/// The picture for each display scale, in percent, smallest first.
#[cfg(any(windows, test))]
const PICTURES: [(u32, &[u8]); 7] = [
    (100, include_bytes!("../../../assets/starting/starting-100.png")),
    (125, include_bytes!("../../../assets/starting/starting-125.png")),
    (150, include_bytes!("../../../assets/starting/starting-150.png")),
    (175, include_bytes!("../../../assets/starting/starting-175.png")),
    (200, include_bytes!("../../../assets/starting/starting-200.png")),
    (225, include_bytes!("../../../assets/starting/starting-225.png")),
    (250, include_bytes!("../../../assets/starting/starting-250.png")),
];

/// The window while it is up, and when it was asked for.
#[cfg(windows)]
static UP: Mutex<Option<(sp_winapi::Sign, std::time::Instant)>> = Mutex::new(None);

/// Puts it up, unless this run is `quiet`. The start goes on at once: the picture is read on the
/// window's own thread.
pub fn up(quiet: bool) {
    #[cfg(not(windows))]
    let _ = quiet;
    #[cfg(windows)]
    if !quiet {
        put_up(starting_words, std::time::Instant::now());
    }
}

/// Puts it up with these words, in place of the one that is up; this start began `since`.
#[cfg(windows)]
fn put_up(words: fn() -> String, since: std::time::Instant) {
    // The app's own language isn't set by this: that comes later, and what is said before it
    // (in the log, say) stays in English.
    let (choice, computer) = crate::one_copy::asked_language();
    let face =
        move |dpi| crate::i18n::with_language(crate::i18n::language_of(choice, &computer), || face(dpi, words()));
    let sign = sp_winapi::Sign::new(face).map(|sign| (sign, since));
    // The one before goes only now.
    let before = std::mem::replace(&mut *UP.lock().unwrap_or_else(PoisonError::into_inner), sign);
    drop(before);
}

/// It says that the songs and settings are copied first (`safety_copy::sign`), or once more that
/// SoftPresenter is starting.
#[cfg(windows)]
pub fn says_copying(copying: bool) {
    let since = UP.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|(_, since)| *since);
    put_up(if copying { copying_words } else { starting_words }, since.unwrap_or_else(std::time::Instant::now));
}

#[cfg(any(windows, test))]
fn starting_words() -> String {
    crate::i18n::t("dialogs.starting", "SoftPresenter is starting…").to_owned()
}

/// The copy before is still closing, and this start waits for it: said in the same window, which says
/// that SoftPresenter is starting once that one has gone.
pub fn says_closing() {
    #[cfg(windows)]
    put_up(closing_words, std::time::Instant::now());
}

#[cfg(any(windows, test))]
fn closing_words() -> String {
    crate::i18n::t("dialogs.still_closing", "SoftPresenter is still closing. Then it opens again…").to_owned()
}

/// What a start that copies the songs and settings first says, on every system.
pub fn copying_words() -> String {
    crate::i18n::t("safety.doing.copying", "Copying your songs and settings first\u{2026}").to_owned()
}

/// Whether it was put up and not yet taken down.
#[cfg(windows)]
pub fn is_up() -> bool {
    UP.lock().unwrap_or_else(PoisonError::into_inner).is_some()
}

/// Takes it down, if it is up, before the start says something else.
pub fn down() {
    #[cfg(windows)]
    drop(UP.lock().unwrap_or_else(PoisonError::into_inner).take());
}

/// The app's own window is up: it is taken down, and a slow start is said in the log.
pub fn window_is_up() {
    #[cfg(windows)]
    if let Some((sign, since)) = UP.lock().unwrap_or_else(PoisonError::into_inner).take() {
        let took = since.elapsed();
        if sign.end() && was_slow(took) {
            crate::applog::event("start", "the start was slow: a small window said so until this one was up");
        }
    }
}

/// A panic, on whichever thread: when it is the main one's the start is over, and the window goes
/// at once, not only with the program.
pub fn start_panicked() {
    #[cfg(windows)]
    if std::thread::current().name() == Some("main")
        // Never waited for: the panic may have come while it was held.
        && let Ok(mut up) = UP.try_lock()
    {
        drop(up.take());
    }
}

#[cfg(any(windows, test))]
fn was_slow(took: Duration) -> bool {
    took > SLOW
}

/// The picture for a display of `dpi` dots per inch (96 is 100 %): the one nearest its scale, the
/// larger of two as near; the largest for anything over.
#[cfg(any(windows, test))]
fn picture_for(dpi: u32) -> (u32, &'static [u8]) {
    let percent = dpi.saturating_mul(100) / 96;
    PICTURES.into_iter().rev().min_by_key(|(scale, _)| scale.abs_diff(percent)).unwrap_or(PICTURES[0])
}

/// What the window shows on a display of `dpi` dots per inch, with these words.
#[cfg(any(windows, test))]
fn face(dpi: u32, words: String) -> SignFace {
    let (percent, picture) = picture_for(dpi);
    let scaled = |length: u32| length * percent / 100;
    let (width, height) = (scaled(SIZE.0), scaled(SIZE.1));
    SignFace {
        words,
        width,
        height,
        // The pictures are the program's own and a test reads each, so the bare ground is never
        // seen; the words would be there on it.
        pixels: pixels(picture, (width, height))
            .unwrap_or_else(|| [GROUND[2], GROUND[1], GROUND[0], 0].repeat((width * height) as usize)),
        words_at: WORDS_AT.map(|side| scaled(side) as i32),
        letters: scaled(LETTERS) as i32,
        words_colour: WORDS_COLOUR,
        edge: EDGE,
    }
}

/// The picture's pixels as Windows' drawing takes them (blue, green, red and a byte not looked at,
/// the top row first), when it is an opaque one of this size.
#[cfg(any(windows, test))]
fn pixels(picture: &[u8], size: (u32, u32)) -> Option<Vec<u8>> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(picture)).read_info().ok()?;
    let mut read = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut read).ok()?;
    let as_wanted = (info.width, info.height) == size
        && (info.color_type, info.bit_depth) == (png::ColorType::Rgb, png::BitDepth::Eight);
    as_wanted
        .then(|| read[..info.buffer_size()].as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [b, g, r, 0]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every picture reads, is of the window's size at its scale, and has the mark, its light and
    /// the ground where the words' place counts on them.
    #[test]
    fn there_is_a_picture_of_the_windows_size_for_every_scale() {
        for (percent, _) in PICTURES {
            let face = face(percent * 96 / 100, starting_words());
            assert_eq!((face.width, face.height), (480 * percent / 100, 272 * percent / 100), "at {percent} %");
            assert!(pixels(picture_for(percent * 96 / 100).1, (face.width, face.height)).is_some(), "at {percent} %");
            assert_eq!(face.pixels.len(), (face.width * face.height * 4) as usize);
            let at = |x: u32, y: u32| {
                let start = ((y * percent / 100 * face.width + x * percent / 100) * 4) as usize;
                [face.pixels[start + 2], face.pixels[start + 1], face.pixels[start]]
            };
            assert_eq!(at(220, 110), WORDS_COLOUR, "the mark at {percent} %");
            assert_eq!(at(267, 95), [0xff, 0x4a, 0x1a], "its light at {percent} %");
            assert!(at(100, 30).iter().all(|part| part.abs_diff(0x0c) <= 1), "the ground at {percent} %");
            // The words are read on it: nothing bright where they stand.
            for x in (0..480).step_by(8) {
                assert!(at(x, 172)[1] < 0x30, "behind the words at {percent} %, {x}: {:?}", at(x, 172));
            }
        }
    }

    #[test]
    fn the_picture_is_the_one_nearest_the_displays_scale() {
        let chosen = |percent: u32| picture_for((percent * 96).div_ceil(100)).0;
        for (percent, _) in PICTURES {
            assert_eq!(chosen(percent), percent);
        }
        assert_eq!(chosen(110), 100);
        assert_eq!(chosen(120), 125);
        assert_eq!((chosen(300), chosen(500)), (250, 250), "the largest for anything over");
        assert_eq!(picture_for(0).0, 100, "a display that doesn't say");
    }

    #[test]
    fn the_words_and_their_place_go_with_the_scale_and_the_language() {
        let small = face(96, starting_words());
        assert_eq!((small.words.as_str(), small.letters), ("SoftPresenter is starting…", 15));
        assert_eq!(small.words_at, [0, 160, 480, 184]);
        let large = crate::i18n::with_language(crate::i18n::Language::Russian, || face(192, starting_words()));
        assert_eq!((large.words.as_str(), large.letters), ("SoftPresenter запускается…", 30));
        assert_eq!(large.words_at, [0, 320, 960, 368]);
        assert_eq!(face(96, copying_words()).words, "Copying your songs and settings first…");
        assert_eq!(face(96, closing_words()).words, "SoftPresenter is still closing. Then it opens again…");
    }

    /// As the app itself settles it: the Language setting, else the computer's first language, else
    /// English.
    #[test]
    fn the_words_are_in_the_language_the_app_will_have() {
        use crate::i18n::{Choice, Language, language_of};
        let computer = ["de-AT".to_owned(), "ru".to_owned()];
        assert_eq!(language_of(Choice::Computer, &computer), Language::German);
        assert_eq!(language_of(Choice::Is(Language::Ukrainian), &computer), Language::Ukrainian);
        assert_eq!(language_of(Choice::Computer, &["cs-CZ".to_owned(), "ru".to_owned()]), Language::English);
        assert_eq!(language_of(Choice::Computer, &[]), Language::English);
    }

    /// The log says so only of a start over three seconds, though the window is up in every one.
    #[test]
    fn only_a_start_over_three_seconds_was_slow() {
        assert!(!was_slow(Duration::from_millis(900)));
        assert!(!was_slow(Duration::from_secs(3)));
        assert!(was_slow(Duration::from_millis(3001)));
    }
}
