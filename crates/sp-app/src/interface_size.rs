//! How large the operator's windows draw everything (Settings › Slides › In your window ›
//! Interface size). Automatic, the usual, draws a window bigger than the size the layout was
//! drawn for (1440 × 900 points) larger in proportion, up to 125%, so a big screen shows the same
//! layout, bigger, instead of the same narrow side columns round a huge middle; a fixed 100% to 175%
//! draws everything that much larger, as far as the window has room, and 80% or 90% that much
//! smaller (the owner, full screen on the church's Mac mini: "i think its too zoomed"), which
//! always has room: the layout then has more points than it has at 100%.
//!
//! Automatic also draws a window smaller than the least size the layout was made for (1100 × 700
//! points: a laptop of 1366 × 768, or one of 1920 × 1080 at 150%, has less height than that)
//! smaller, in the same steps, down to [`SMALLEST`], so it shows the whole layout, or nearly,
//! instead of one cut off at its foot (`small_window` says what gives way after that). A size
//! chosen on purpose is never made smaller for it: 100% and up stay 100% at least.
//!
//! The toolkit's own zoom does it: every window is laid out in points as before, at more pixels
//! to the point, and the words are drawn afresh at that size, never stretched. The pictures of
//! slides in the window (thumbnails, the previews) are drawn larger with it, so they stay sharp.
//! The screens never change: this is the operator's windows only.

use std::time::{Duration, Instant};

use egui::{Vec2, vec2};

/// The window the layout was drawn for, in points: the design's 1440 × 900.
pub const BASE: Vec2 = vec2(1440.0, 900.0);
/// The least size the home window's layout was made for, in points: no factor over 100% lays it
/// out smaller than this (a factor under 1 lays it out larger than the window itself), and
/// Automatic draws a window smaller than this under 100%.
pub const HOME_LEAST: Vec2 = vec2(1100.0, 700.0);
/// The least Automatic draws a small window at. No smaller: at 90% the words on the keys (11
/// points) are 10, and the smallest (the tab keys' names, 10 points) are kept at 10 by
/// `small_window::key_text`. The owner, of the window at 800 × 480 on the Windows PC: "it looks
/// really bad and not optimized for a really small sqwashed screen".
pub const SMALLEST: f32 = 0.9;
/// The least layout the home window still works in, with its right column in its low form
/// (`small_window::right_column`): the tools keep their least room down to 600 points of
/// height, and the top bar holds its keys, the views and a short search in every language at
/// this width.
pub const HOME_LEAST_LOW: Vec2 = vec2(1056.0, 600.0);
/// The least size of the home window itself under Automatic, in points: [`HOME_LEAST_LOW`] at
/// [`SMALLEST`], 950 × 540, where the display has room for that (half of a 1920 × 1080 display
/// has). See [`home_least_window`].
pub const HOME_SMALLEST_WINDOW: Vec2 = vec2(HOME_LEAST_LOW.x * SMALLEST, HOME_LEAST_LOW.y * SMALLEST);
/// How much larger or smaller a window may be than the size that would change its factor and
/// keep the factor it has: a window held at the edge of a step doesn't go between two factors.
pub const SLACK: f32 = 0.015;
/// The most Automatic goes to. The owner, on the 5K iMac full screen at 160%: "the scaling is a
/// bit too much, there needs to be a limit on how much the ui should scale, i think we move it
/// down". Larger stays a choice (150%, 175%).
pub const AUTOMATIC_LARGEST: f32 = 1.25;
/// The factor moves in steps of 5%, so a window a little bigger than the base keeps 100%, and a
/// drag across a large screen changes it a few times, not at every point.
const STEP: f32 = 0.05;
/// How long a window keeps a new size or scale before the factor follows it: a drag of its edge
/// changes the factor once, when it stops, never at each step (each new factor draws the words
/// and the pictures of slides again, the pictures on the GPU the screens share).
pub const SETTLE: Duration = Duration::from_millis(150);

/// The Interface size setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InterfaceSize {
    /// Larger in proportion in a window bigger than the base size.
    #[default]
    Automatic,
    /// Always this many percent (80, 90, 100, 125, 150 or 175), as far as the window has room
    /// (80% and 90% always have it).
    Percent(u16),
}

impl InterfaceSize {
    /// Every choice, in the order the setting offers them.
    pub const ALL: [InterfaceSize; 7] = [
        InterfaceSize::Automatic,
        InterfaceSize::Percent(80),
        InterfaceSize::Percent(90),
        InterfaceSize::Percent(100),
        InterfaceSize::Percent(125),
        InterfaceSize::Percent(150),
        InterfaceSize::Percent(175),
    ];

    /// How the settings file keeps it: `auto`, or the percentage (`125`).
    pub fn code(self) -> String {
        match self {
            InterfaceSize::Automatic => "auto".to_owned(),
            InterfaceSize::Percent(percent) => percent.to_string(),
        }
    }

    /// The choice a settings file names; Automatic for anything else (a file from before the
    /// setting says nothing).
    pub fn from_code(code: &str) -> InterfaceSize {
        match code.trim().parse::<u16>() {
            Ok(percent) if InterfaceSize::ALL.contains(&InterfaceSize::Percent(percent)) => {
                InterfaceSize::Percent(percent)
            }
            _ => InterfaceSize::Automatic,
        }
    }

    /// A small number standing for the choice, for [`Seen`].
    fn number(self) -> u32 {
        match self {
            InterfaceSize::Automatic => 0,
            InterfaceSize::Percent(percent) => u32::from(percent),
        }
    }
}

/// A factor rounded down to a whole step, never under 1.
fn stepped(factor: f32) -> f32 {
    // A little over, so that 1440 × 900 ÷ the base, 1.6 as near as floats come, is 1.6.
    (((factor / STEP) + 0.001).floor() * STEP).max(1.0)
}

/// The largest factor at which a window of `window` points is still laid out at least `least`:
/// a window never shows less room than its least size, whatever is chosen.
pub fn room(window: Vec2, least: Vec2) -> f32 {
    stepped((window.x / least.x).min(window.y / least.y))
}

/// Automatic: as much larger as the window is than the base size, in the direction it has least
/// of (a wide, short window is not drawn taller than it is), from 100% to [`AUTOMATIC_LARGEST`];
/// and a window with less than the least layout in either direction as much smaller as it is
/// than that, in the same steps, down to [`SMALLEST`].
pub fn automatic(window: Vec2) -> f32 {
    let fits = (window.x / HOME_LEAST.x).min(window.y / HOME_LEAST.y);
    if fits < 1.0 {
        // A little over, as in `stepped`.
        return (((fits / STEP) + 0.001).floor() * STEP).max(SMALLEST);
    }
    stepped((window.x / BASE.x).min(window.y / BASE.y)).min(AUTOMATIC_LARGEST)
}

/// The factor the home window draws at, for its size in points (the window's own, not the
/// toolkit's, which shrinks as the factor grows). A size over 100% goes only as far as the
/// window has room, and never under 100%; 80% and 90% are always what was chosen, whatever the
/// window's size, since a smaller factor only gives the layout more room. Only Automatic goes
/// under 100% by itself, in a window smaller than the least layout.
pub fn home_zoom(size: InterfaceSize, window: Vec2) -> f32 {
    let wanted = match size {
        InterfaceSize::Automatic => automatic(window),
        InterfaceSize::Percent(percent) => f32::from(percent) / 100.0,
    };
    fit_zoom(wanted, window, HOME_LEAST)
}

/// The least size of the home window itself, in points, for what is chosen: the least layout it
/// works in ([`HOME_LEAST_LOW`]) at the smallest factor that choice draws a small window at.
/// Automatic: 90%, so 950 × 540. A size chosen on purpose is never drawn under 100% unless it
/// is one: 100% and more hold the window to 1056 × 600, 80% to 845 × 480.
pub fn home_least_window(size: InterfaceSize) -> Vec2 {
    let factor = match size {
        InterfaceSize::Automatic => SMALLEST,
        InterfaceSize::Percent(percent) => (f32::from(percent) / 100.0).min(1.0),
    };
    HOME_LEAST_LOW * factor
}

/// [`home_zoom`] for a window drawn at `was` until its size changed (`None` the first time, and
/// when the choice or the display's scale is new): it keeps that factor while a window a little
/// larger or smaller ([`SLACK`]) would have it, so a window at the edge of a step stays at one
/// factor, and its keys in their places.
pub fn home_zoom_kept(size: InterfaceSize, window: Vec2, was: Option<f32>) -> f32 {
    let now = home_zoom(size, window);
    let near = |was: f32, factor: f32| (home_zoom(size, window * factor) - was).abs() < 0.001;
    match was {
        Some(was) if near(was, 1.0 - SLACK) || near(was, 1.0 + SLACK) => was,
        _ => now,
    }
}

fn fit_zoom(wanted: f32, window: Vec2, least: Vec2) -> f32 {
    // `room` is never under 1: it only holds back a factor over 1.
    wanted.min(room(window, least)).max(wanted.min(1.0))
}

/// How much larger than their usual size the window's pictures of slides are drawn (thumbnails
/// and the previews), for its pixels to the point (the display's scale times the factor). Their
/// usual sizes were chosen for a Retina display at 100%, so they grow only past that, in
/// quarters, up to twice: a display with fewer pixels never draws them larger than today, and a
/// factor under 1 never smaller (more of their pixels than the window shows, so still sharp).
pub fn picture_scale(pixels_per_point: f32) -> f32 {
    ((pixels_per_point / 2.0 * 4.0).round() / 4.0).clamp(1.0, 2.0)
}

/// A picture's usual size, `scale` times larger, in even numbers of pixels.
pub fn scaled((w, h): (u32, u32), scale: f32) -> (u32, u32) {
    let grow = |n: u32| ((n as f32 * scale / 2.0).round() as u32 * 2).max(2);
    (grow(w), grow(h))
}

/// What a window's factor is worked out from: its size in pixels, its display's scale, and what
/// is asked for (the Interface size setting).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    size: (u32, u32),
    scale: u64,
    asked: u32,
}

impl Seen {
    pub fn home(size: (u32, u32), scale: f64, setting: InterfaceSize) -> Seen {
        Seen { size, scale: scale.to_bits(), asked: setting.number() }
    }
}

/// When a window's factor is to be worked out again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    /// Now.
    Now,
    /// Not yet: look again after this long.
    After(Duration),
    /// Nothing has changed.
    Done,
}

/// Watches what a window's factor is worked out from: it is worked out at once the first time
/// and when only what is asked for changes (a choice in Settings shows at once), and for a new
/// size or display scale once that has stayed the same for [`SETTLE`].
#[derive(Debug, Default)]
pub struct Watch {
    applied: Option<Seen>,
    pending: Option<(Seen, Instant)>,
    /// When the window was last moved, until the factor is next worked out: it may be on
    /// another display now, of the same scale and another size.
    moved: Option<Instant>,
}

impl Watch {
    /// The window was moved (the window system said so; not every one does).
    pub fn moved(&mut self, now: Instant) {
        self.moved = Some(now);
    }

    /// Whether the window was moved since the factor was last worked out.
    pub fn was_moved(&self) -> bool {
        self.moved.is_some()
    }

    pub fn due(&mut self, seen: Seen, now: Instant) -> Due {
        // Moved, and nothing else new: looked at again once the move has stopped for a moment.
        if let (Some(at), Some(applied)) = (self.moved, self.applied)
            && applied == seen
        {
            let waited = now.saturating_duration_since(at);
            return if waited >= SETTLE { Due::Now } else { Due::After(SETTLE - waited) };
        }
        match self.applied {
            Some(applied) if applied == seen => {
                self.pending = None;
                Due::Done
            }
            None => Due::Now,
            Some(applied) if applied.size == seen.size && applied.scale == seen.scale => Due::Now,
            Some(_) => {
                let since = match self.pending {
                    Some((pending, at)) if pending == seen => at,
                    _ => {
                        self.pending = Some((seen, now));
                        now
                    }
                };
                let waited = now.saturating_duration_since(since);
                if waited >= SETTLE { Due::Now } else { Due::After(SETTLE - waited) }
            }
        }
    }

    /// Whether `seen` differs from what the factor was last worked out from in the window's
    /// size alone: the same display scale and the same choice.
    pub fn same_but_size(&self, seen: Seen) -> bool {
        self.applied.is_some_and(|applied| applied.scale == seen.scale && applied.asked == seen.asked)
    }

    /// The factor has been worked out from `seen`.
    pub fn applied(&mut self, seen: Seen) {
        self.applied = Some(seen);
        self.pending = None;
        self.moved = None;
    }
}

/// Testing aid: SOFTPRESENTER_CAPTURE_SIZE=2560x1440 lays a capture run's home window out as if
/// it were that big (points), whatever room the display has, and saves its picture at that size
/// (at the display's scale), to see the window at sizes this computer's display can't hold.
pub fn capture_size() -> Option<Vec2> {
    let asked = crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_SIZE")?;
    let (w, h) = asked.split_once('x')?;
    let (w, h) = (w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?);
    (w >= 1.0 && h >= 1.0).then(|| vec2(w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.001
    }

    #[test]
    fn automatic_keeps_100_percent_up_to_the_base_size_and_grows_in_proportion_beyond_it() {
        let auto = |w: f32, h: f32| home_zoom(InterfaceSize::Automatic, vec2(w, h));
        // At or under the size the layout was drawn for, down to its least size: 100%.
        for (w, h) in [(1100.0, 700.0), (1440.0, 774.0), (1440.0, 900.0), (1512.0, 900.0), (1100.0, 2000.0)] {
            assert!(close(auto(w, h), 1.0), "{w} × {h}: {}", auto(w, h));
        }
        // Bigger, by the side it has least of, in steps of 5%, rounded down.
        assert!(close(auto(1920.0, 1080.0), 1.2), "{}", auto(1920.0, 1080.0));
        assert!(close(auto(1800.0, 1125.0), 1.25), "{}", auto(1800.0, 1125.0));
        // No larger than 125%: the 5K iMac full screen would be 160% in proportion.
        assert!(close(auto(2560.0, 1440.0), AUTOMATIC_LARGEST), "the 5K iMac full screen: {}", auto(2560.0, 1440.0));
        assert!(close(auto(2560.0, 1415.0), AUTOMATIC_LARGEST), "under its menu bar: {}", auto(2560.0, 1415.0));
        assert!(close(auto(1728.0, 1117.0), 1.2), "{}", auto(1728.0, 1117.0));
        // A wide, short window grows only as much as its height allows.
        assert!(close(auto(3440.0, 1000.0), 1.1), "{}", auto(3440.0, 1000.0));
        assert!(close(auto(3840.0, 2160.0), AUTOMATIC_LARGEST), "{}", auto(3840.0, 2160.0));
        // Just over the base is still 100%: no step for a few points.
        assert!(close(auto(1480.0, 930.0), 1.0));
    }

    #[test]
    fn a_fixed_size_overrides_automatic_as_far_as_the_window_has_room() {
        let fixed = |percent: u16, w: f32, h: f32| home_zoom(InterfaceSize::Percent(percent), vec2(w, h));
        // In a big window, what was chosen, larger or smaller than Automatic would be.
        assert!(close(fixed(125, 2560.0, 1440.0), 1.25));
        assert!(close(fixed(100, 2560.0, 1440.0), 1.0), "100% is today's size, even on a big screen");
        assert!(close(fixed(175, 2560.0, 1440.0), 1.75));
        assert!(close(fixed(150, 1920.0, 1080.0), 1.5));
        // In a smaller one, no more than keeps its least size: 1100 × 700 points of room.
        assert!(close(fixed(150, 1440.0, 774.0), 1.1), "{}", fixed(150, 1440.0, 774.0));
        assert!(close(fixed(175, 1100.0, 700.0), 1.0));
        let zoom = fixed(175, 1920.0, 1080.0);
        assert!(1920.0 / zoom >= HOME_LEAST.x && 1080.0 / zoom >= HOME_LEAST.y, "{zoom}");
    }

    #[test]
    fn a_smaller_size_is_what_was_chosen_in_every_window_and_its_layout_has_more_room() {
        // A 1080p display full screen (and under a menu bar), a big screen, the least window, and
        // one smaller than that (a small display): 80% and 90% always, never held back to 100%
        // and never rounded to a step.
        for (percent, factor) in [(80, 0.8), (90, 0.9)] {
            for (w, h) in [(1920.0, 1080.0), (1920.0, 1055.0), (2560.0, 1440.0), (1100.0, 700.0), (800.0, 600.0)] {
                let window = vec2(w, h);
                let zoom = home_zoom(InterfaceSize::Percent(percent), window);
                assert!(close(zoom, factor), "{percent}% in {w} × {h}: {zoom}");
                // The layout gets more points than the window has: at 80% a 1920 × 1080 window
                // is laid out 2400 × 1350.
                let laid_out = window / zoom;
                assert!(laid_out.x > w && laid_out.y > h, "{percent}%: {laid_out:?}");
            }
        }
        let at_80 = vec2(1920.0, 1080.0) / home_zoom(InterfaceSize::Percent(80), vec2(1920.0, 1080.0));
        assert!((at_80.x - 2400.0).abs() < 0.5 && (at_80.y - 1350.0).abs() < 0.5, "{at_80:?}");
        // The width and height constraint also preserves smaller requested factors.
        let least = vec2(820.0, 560.0);
        for window in [vec2(1040.0, 720.0), vec2(820.0, 560.0), vec2(700.0, 500.0), vec2(2400.0, 1600.0)] {
            assert!(close(fit_zoom(0.8, window, least), 0.8), "{window:?}");
            assert!(close(fit_zoom(0.9, window, least), 0.9), "{window:?}");
        }
    }

    #[test]
    fn no_factor_lays_a_window_out_smaller_than_its_least_size() {
        for size in InterfaceSize::ALL {
            for w in (900..=4000).step_by(37) {
                for h in (600..=2400).step_by(29) {
                    let window = vec2(w as f32, h as f32);
                    let zoom = home_zoom(size, window);
                    assert!((0.799..=1.751).contains(&zoom), "{size:?} {window:?}: {zoom}");
                    let laid_out = window / zoom;
                    if zoom > 1.0 {
                        assert!(laid_out.x >= HOME_LEAST.x - 0.1 && laid_out.y >= HOME_LEAST.y - 0.1);
                    } else {
                        // At 100% or less, never less room than the window itself.
                        assert!(laid_out.x >= window.x - 0.1 && laid_out.y >= window.y - 0.1, "{size:?} {window:?}");
                    }
                    if size == InterfaceSize::Automatic && window.x >= HOME_LEAST.x && window.y >= HOME_LEAST.y {
                        assert!(zoom >= 1.0, "Automatic goes under 100% only in a small window: {window:?} {zoom}");
                    }
                    if matches!(size, InterfaceSize::Percent(percent) if percent >= 100) {
                        assert!(zoom >= 1.0, "a size chosen is never made smaller than 100%: {window:?} {zoom}");
                    }
                    if size == InterfaceSize::Automatic && zoom > 1.0 {
                        let laid_out = window / zoom;
                        assert!(laid_out.x >= BASE.x - 0.1 && laid_out.y >= BASE.y - 0.1, "{window:?}: {zoom}");
                    }
                }
            }
        }
    }

    #[test]
    fn automatic_draws_a_window_smaller_than_the_least_layout_smaller_down_to_90_percent() {
        let auto = |w: f32, h: f32| home_zoom(InterfaceSize::Automatic, vec2(w, h));
        // The windows people get (`open_home_window`): a 1440 × 900 MacBook, 1366 × 768 maximised
        // and as it opens, 1920 × 1080 at 150%, 1280 × 720, half of 1920 × 1080 (narrow, not low:
        // by the side it has least of), and displays with less room still.
        for ((w, h), factor) in [
            ((1400.0, 692.0), 0.95),
            ((1366.0, 689.0), 0.95),
            ((1302.0, 632.0), 0.9),
            ((1232.0, 600.0), 0.9),
            ((1216.0, 584.0), 0.9),
            ((960.0, 1032.0), 0.9),
            ((950.0, 540.0), 0.9),
            ((1054.0, 502.0), 0.9),
            ((920.0, 428.0), 0.9),
            ((800.0, 480.0), 0.9),
        ] {
            assert!(close(auto(w, h), factor), "{w} × {h}: {}", auto(w, h));
        }
        // A size chosen on purpose is not made smaller for it: 100% and more stay 100%, and 80%
        // and 90% what they are.
        for (percent, factor) in [(80, 0.8), (90, 0.9), (100, 1.0), (125, 1.0), (175, 1.0)] {
            let zoom = home_zoom(InterfaceSize::Percent(percent), vec2(1232.0, 600.0));
            assert!(close(zoom, factor), "{percent}%: {zoom}");
        }
        // The least window is the least low layout at the smallest factor the choice draws a
        // small window at: such a window is laid out at the least low layout exactly.
        assert_eq!(home_least_window(InterfaceSize::Automatic), HOME_SMALLEST_WINDOW);
        for size in InterfaceSize::ALL {
            let least = home_least_window(size);
            let laid_out = least / home_zoom(size, least);
            assert!(
                close(laid_out.x, HOME_LEAST_LOW.x) && close(laid_out.y, HOME_LEAST_LOW.y),
                "{size:?}: {laid_out:?}"
            );
        }
        assert!(close(home_least_window(InterfaceSize::Percent(175)).x, 1056.0));
        assert!(close(home_least_window(InterfaceSize::Percent(80)).y, 480.0));
        assert!(close(HOME_SMALLEST_WINDOW.x, 950.4) && close(HOME_SMALLEST_WINDOW.y, 540.0));
        let laid_out = HOME_SMALLEST_WINDOW / auto(HOME_SMALLEST_WINDOW.x, HOME_SMALLEST_WINDOW.y);
        assert!(close(laid_out.x, HOME_LEAST_LOW.x) && close(laid_out.y, HOME_LEAST_LOW.y), "{laid_out:?}");
    }

    #[test]
    fn a_window_at_the_edge_of_a_step_keeps_the_factor_it_has() {
        let kept = |h: f32, was: f32| home_zoom_kept(InterfaceSize::Automatic, vec2(1300.0, h), Some(was));
        // 665 points high is where 95% begins (0.95 × 700). A little either side of it, the
        // factor the window had stays; well past it, the new one.
        assert!(close(home_zoom(InterfaceSize::Automatic, vec2(1300.0, 664.0)), 0.9));
        assert!(close(home_zoom(InterfaceSize::Automatic, vec2(1300.0, 666.0)), 0.95));
        for h in [660.0, 664.0, 666.0, 670.0] {
            assert!(close(kept(h, 0.9), 0.9), "{h} from 90%: {}", kept(h, 0.9));
            assert!(close(kept(h, 0.95), 0.95), "{h} from 95%: {}", kept(h, 0.95));
        }
        assert!(close(kept(640.0, 0.95), 0.9) && close(kept(690.0, 0.9), 0.95));
        // A factor the window is nowhere near is not kept, and the first time (a 1440 × 900
        // MacBook's window, 1400 × 692) there is none to keep.
        assert!(close(kept(650.0, 1.0), 0.9) && close(kept(900.0, 0.9), 1.0));
        assert!(close(home_zoom_kept(InterfaceSize::Automatic, vec2(1400.0, 692.0), None), 0.95));
        // A window that stays the size it is keeps its factor.
        assert!(close(kept(692.0, 0.95), 0.95));
        // Growing, the same: 1512 × 945 is where 105% begins.
        let grown = |w: f32, was: f32| home_zoom_kept(InterfaceSize::Automatic, vec2(w, 1200.0), Some(was));
        assert!(close(grown(1505.0, 1.05), 1.05) && close(grown(1520.0, 1.0), 1.0) && close(grown(1560.0, 1.0), 1.05));
    }

    #[test]
    fn the_window_fits_the_requested_zoom_as_far_as_it_has_room() {
        let least = vec2(820.0, 560.0);
        assert!(close(fit_zoom(1.6, vec2(1664.0, 1152.0), least), 1.6));
        assert!(close(fit_zoom(1.6, vec2(1040.0, 720.0), least), 1.25), "made smaller: as much as fits");
        assert!(close(fit_zoom(1.0, vec2(2000.0, 1400.0), least), 1.0), "never larger than requested");
        assert!(close(fit_zoom(1.6, vec2(700.0, 500.0), least), 1.0));
    }

    #[test]
    fn the_setting_is_kept_as_auto_or_its_percentage() {
        for size in InterfaceSize::ALL {
            assert_eq!(InterfaceSize::from_code(&size.code()), size);
        }
        assert_eq!(InterfaceSize::Automatic.code(), "auto");
        assert_eq!(InterfaceSize::Percent(150).code(), "150");
        assert_eq!(InterfaceSize::Percent(80).code(), "80");
        assert_eq!(InterfaceSize::from_code("80"), InterfaceSize::Percent(80));
        assert_eq!(InterfaceSize::from_code("90"), InterfaceSize::Percent(90));
        // The order the setting offers them: Automatic, then smallest to largest.
        let percents: Vec<u16> = InterfaceSize::ALL
            .iter()
            .filter_map(|size| match size {
                InterfaceSize::Percent(n) => Some(*n),
                InterfaceSize::Automatic => None,
            })
            .collect();
        assert_eq!(InterfaceSize::ALL[0], InterfaceSize::Automatic);
        assert_eq!(percents, [80, 90, 100, 125, 150, 175]);
        for odd in ["", "auto", "70", "85", "95", "200", "0.8", "1.5", "large"] {
            assert_eq!(InterfaceSize::from_code(odd), InterfaceSize::Automatic, "{odd:?}");
        }
    }

    #[test]
    fn pictures_grow_only_past_a_retina_display_at_100_percent() {
        assert!(close(picture_scale(1.0), 1.0), "a display with fewer pixels: as today");
        assert!(close(picture_scale(1.6), 1.0));
        assert!(close(picture_scale(2.0), 1.0), "Retina at 100%: as today");
        assert!(close(picture_scale(2.4), 1.25));
        assert!(close(picture_scale(3.2), 1.5), "a Retina display at 160%");
        assert!(close(picture_scale(3.5), 1.75));
        assert!(close(picture_scale(6.0), 2.0));
        // 80% and 90%, on a display of 1 pixel a point and on a Retina one: the usual size,
        // never smaller, so the window shows fewer of their pixels than they have.
        for pixels in [0.8, 0.9, 1.6, 1.8] {
            assert!(close(picture_scale(pixels), 1.0), "{pixels}");
            assert_eq!(scaled((640, 360), picture_scale(pixels)), (640, 360));
            assert_eq!(scaled((480, 270), picture_scale(pixels)), (480, 270));
        }
        assert_eq!(scaled((640, 360), 1.0), (640, 360));
        assert_eq!(scaled((640, 360), 1.5), (960, 540));
        assert_eq!(scaled((480, 270), 1.25), (600, 338));
    }

    #[test]
    fn a_new_size_waits_to_settle_and_a_new_choice_shows_at_once() {
        let start = Instant::now();
        let ms = |n: u64| start + Duration::from_millis(n);
        let mut watch = Watch::default();
        let first = Seen::home((2880, 1548), 2.0, InterfaceSize::Automatic);
        assert_eq!(watch.due(first, ms(0)), Due::Now, "the first frame: at once");
        watch.applied(first);
        assert_eq!(watch.due(first, ms(10)), Due::Done);
        // A drag: each new size starts the wait again.
        let dragged = Seen::home((3000, 1600), 2.0, InterfaceSize::Automatic);
        assert_eq!(watch.due(dragged, ms(20)), Due::After(SETTLE));
        let further = Seen::home((3200, 1700), 2.0, InterfaceSize::Automatic);
        assert_eq!(watch.due(further, ms(100)), Due::After(SETTLE));
        assert_eq!(watch.due(further, ms(200)), Due::After(Duration::from_millis(50)));
        assert_eq!(watch.due(further, ms(250)), Due::Now);
        watch.applied(further);
        // Another display's scale waits too.
        let moved = Seen::home((3200, 1700), 1.0, InterfaceSize::Automatic);
        assert_eq!(watch.due(moved, ms(300)), Due::After(SETTLE));
        watch.applied(moved);
        // A choice in Settings: at once.
        let chosen = Seen::home((3200, 1700), 1.0, InterfaceSize::Percent(125));
        assert_eq!(watch.due(chosen, ms(400)), Due::Now);
    }
}
