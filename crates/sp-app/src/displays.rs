//! Which display the output goes on.

use crate::i18n::{t, tf};

/// A connected display, as the window system reports it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplayInfo {
    pub index: usize,
    /// Its name as the system shows it ("3DTV", "HP 27f"; on Windows the name the monitor gives
    /// itself, "Mi TV"), else `old_name`; a second display of the same name gets " (2)" after
    /// it.
    pub name: String,
    /// The window system's own name for it ("Monitor #0" on a Mac, `\\.\DISPLAY2` on Windows),
    /// which screens set up before SoftPresenter asked the system are saved under.
    pub old_name: String,
    /// The main display, with the menu bar, where the operator works. No screen fills it. On
    /// Wayland no display is the main one: the window system doesn't say.
    pub main: bool,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl DisplayInfo {
    /// True when a screen saved with this display name means this display.
    pub fn is_named(&self, name: &str) -> bool {
        self.name == name || (!self.old_name.is_empty() && self.old_name == name)
    }
}

/// The name a display is listed under: `own`, the name the system gives it, where it gives one
/// that isn't blank, else `old_name`, the window system's; with " (2)", " (3)"… after it when a
/// display already in `list` has that name.
pub fn listed_name(own: Option<&str>, old_name: &str, list: &[DisplayInfo]) -> String {
    let name = own.map(str::trim).filter(|own| !own.is_empty()).unwrap_or(old_name);
    let alike = list.iter().filter(|d| d.name == name || d.name.starts_with(&format!("{name} ("))).count();
    if alike > 0 { format!("{name} ({})", alike + 1) } else { name.to_owned() }
}

/// Whether `name` is only what the window system calls a display nobody gave a name: a number
/// on a Mac ("Monitor #1986622068"), a device on Windows (`\\.\DISPLAY2`). A connector on Linux
/// ("HDMI-A-1") is written on the computer itself, so it is a name.
fn is_only_a_number(name: &str) -> bool {
    name.strip_prefix("Monitor #").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        || name.starts_with(r"\\.\")
}

/// The display's name as a person reads it, among the displays `connected`: `name`, or, where
/// that is only the window system's number, "Display 2", by its place in the list. Screens are
/// saved under `name` itself, never under this.
pub fn shown_name(name: &str, connected: &[DisplayInfo]) -> String {
    if !is_only_a_number(name) {
        return name.to_owned();
    }
    match connected.iter().find(|display| display.is_named(name)) {
        Some(display) if !is_only_a_number(&display.name) => display.name.clone(),
        Some(display) => {
            tf("screens.display.numbered", "Display {n}", &[("n", &crate::i18n::count(display.index as u64 + 1))])
        }
        None => t("screens.display.nameless", "Display without a name").to_owned(),
    }
}

/// The main display's own name, for a sentence that can do without one: `None` where it has none.
pub fn own_name_shown(display: &DisplayInfo) -> Option<&str> {
    (!is_only_a_number(&display.name)).then_some(display.name.as_str())
}

/// The system's own name for one display, from `names`: each display the system names, by the
/// key both it and the window system know the display by (on a Mac its display id, on Windows
/// its device name, `\\.\DISPLAY2`), with that name. A display shown on two monitors at once,
/// which Windows lists once for each, takes the first one's name.
pub fn own_name<'a, K: PartialEq>(names: &'a [(K, String)], key: &K) -> Option<&'a str> {
    names.iter().find(|(have, _)| have == key).map(|(_, name)| name.as_str())
}

/// The monitors' names as just asked, or, when the answer was empty, the last names that came
/// (`last` keeps them). Windows can refuse the question for a moment (the computer locked, a
/// permission prompt up), and a display listed by its device name for that moment would look
/// unplugged to a screen saved under the monitor's name, which would vanish mid-service.
// Only Windows is asked this way; a Mac and Linux read their names in ways that never fail
// like this.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn names_or_last(fresh: Vec<(String, String)>, last: &mut Vec<(String, String)>) -> Vec<(String, String)> {
    if fresh.is_empty() {
        return last.clone();
    }
    last.clone_from(&fresh);
    fresh
}

/// A monitor's own name from its EDID (the name it gives itself), or `None` when it gives none.
/// A name that is only a model number ("28E850") gets its maker's three-letter code in front
/// ("AOC 28E850"); a name with a maker in it ("HP 27f", "LG ULTRAGEAR") is kept as it is.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn edid_name(edid: &[u8]) -> Option<String> {
    if edid.len() < 128 || edid[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return None;
    }
    let name = [54usize, 72, 90, 108].iter().find_map(|&at| {
        let block = &edid[at..at + 18];
        (block[0] == 0 && block[1] == 0 && block[3] == 0xFC).then(|| {
            let text: String =
                block[5..].iter().take_while(|&&b| b != 0x0A && b != 0).map(|&b| char::from(b)).collect();
            text.trim().to_owned()
        })
    })?;
    if name.is_empty() {
        return None;
    }
    if !name.starts_with(|c: char| c.is_ascii_digit()) {
        return Some(name);
    }
    let code = u16::from_be_bytes([edid[8], edid[9]]);
    let maker: String = [(code >> 10) & 31, (code >> 5) & 31, code & 31]
        .iter()
        .filter(|&&letter| (1..=26).contains(&letter))
        .map(|&letter| char::from(b'A' - 1 + letter as u8))
        .collect();
    Some(if maker.len() == 3 { format!("{maker} {name}") } else { name })
}

/// A display connector's kind and number, alike however a system writes them: Linux's own
/// ("HDMI-A-1", "Unknown-2", "DP-1") and the window systems' ("HDMI-1", "None-2", "HDMI-0").
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn connector_parts(name: &str) -> Option<(String, &str)> {
    let (kind, number) = name.rsplit_once('-')?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let kind = kind.to_ascii_lowercase();
    let kind = match kind.as_str() {
        "hdmi-a" | "hdmi-b" => "hdmi".to_owned(),
        "unknown" | "none" => "none".to_owned(),
        "displayport" => "dp".to_owned(),
        "dvi-i" | "dvi-d" | "dvi-a" => "dvi".to_owned(),
        _ => kind,
    };
    Some((kind, number))
}

/// Each display the window system names on Linux, with the name of the monitor connected to
/// the same connector (`connected`: Linux's connector names, each with the monitor's EDID name).
/// The same kind and number match; failing that, the only one of its kind on both sides (X11
/// counts from 0 where Linux counts from 1). Displays with no match keep the window system's
/// name.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn linux_names(window_names: &[String], connected: &[(String, String)]) -> Vec<(String, String)> {
    let mut names = Vec::new();
    for window_name in window_names {
        let Some((kind, number)) = connector_parts(window_name) else { continue };
        let same = connected.iter().find(|(connector, _)| connector_parts(connector) == Some((kind.clone(), number)));
        let only = || {
            let of_kind = |name: &&String| connector_parts(name).is_some_and(|(k, _)| k == kind);
            let theirs: Vec<&(String, String)> = connected.iter().filter(|(c, _)| of_kind(&c)).collect();
            (theirs.len() == 1 && window_names.iter().filter(of_kind).count() == 1).then(|| theirs[0])
        };
        if let Some((_, name)) = same.or_else(only) {
            names.push((window_name.clone(), name.clone()));
        }
    }
    names
}

/// The monitors Linux lists as connected, each by its connector ("HDMI-A-1") with the name
/// from its EDID.
#[cfg(target_os = "linux")]
pub fn connected_monitors() -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else { return Vec::new() };
    let mut found: Vec<(String, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let folder = entry.path();
            let file = entry.file_name().to_string_lossy().into_owned();
            // "card1-HDMI-A-1": the connector is what follows the card.
            let connector = file.strip_prefix("card")?.split_once('-')?.1.to_owned();
            let status = std::fs::read_to_string(folder.join("status")).ok()?;
            if status.trim() != "connected" {
                return None;
            }
            let name = edid_name(&std::fs::read(folder.join("edid")).ok()?)?;
            Some((connector, name))
        })
        .collect();
    found.sort();
    found
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// Borderless fullscreen on the display with this index.
    Fullscreen(usize),
    /// An ordinary window, for a computer with one display.
    Windowed,
}

/// Why no screen may fill a display: the operator works there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// It is the only display connected: a computer with one display has only the operator's.
    Only,
    /// It is the main display, with the menu bar (or the taskbar).
    Main,
    /// The window system doesn't say which display is the main one (Wayland), and SoftPresenter's
    /// own window is on this one.
    HomeWindow,
}

/// The operator's displays in a copy that runs its screens only (`--screens-only`, see
/// `screens_only`): there is no operator's window, nobody works at any of the computer's displays,
/// and every one of them is the screens', the only one and the main one too. A screen left to
/// choose for itself (Automatic) fills the first that no other screen has.
pub const NO_OPERATOR: &[usize] = &[usize::MAX];

/// Whether the display at `index` is the operator's, so no screen fills it, and why. `operator`
/// are the displays the operator works on (the one holding the home window, and the main one),
/// by index, as far as the window system says; they count only where no display is known as
/// the main one, so a home window dragged onto a chosen display on a Mac or Windows never takes
/// the screen off it mid-service. With [`NO_OPERATOR`], none is.
pub fn kept_for_operator(displays: &[DisplayInfo], operator: &[usize], index: usize) -> Option<Kept> {
    let display = displays.iter().find(|d| d.index == index)?;
    if operator == NO_OPERATOR {
        None
    } else if displays.len() == 1 {
        Some(Kept::Only)
    } else if display.main {
        Some(Kept::Main)
    } else if !displays.iter().any(|d| d.main) && operator.contains(&index) {
        Some(Kept::HomeWindow)
    } else {
        None
    }
}

/// The displays a screen left to choose for itself (Automatic) may fill, in order: each that
/// isn't the operator's (see `kept_for_operator`) and doesn't hold the home window. None when it
/// isn't known which display the operator is on (`operator` is empty): a guess that was wrong
/// would cover the operator's screen and leave them nothing to work with.
pub fn for_automatic<'a>(displays: &'a [DisplayInfo], operator: &'a [usize]) -> impl Iterator<Item = &'a DisplayInfo> {
    displays.iter().filter(move |d| {
        !operator.is_empty() && !operator.contains(&d.index) && kept_for_operator(displays, operator, d.index).is_none()
    })
}

/// Picks where the output goes. `operator` are the displays the operator works on: the one
/// holding the home window and the one with the menu bar (they are usually the same).
///
/// A requested display is used if it exists. Otherwise the output takes the first display
/// `for_automatic` gives, and falls back to a window when there is none: with one display, or
/// when it isn't known which display is the operator's.
pub fn choose_output(
    displays: &[DisplayInfo],
    operator: &[usize],
    requested: Option<usize>,
) -> Result<Placement, String> {
    if let Some(wanted) = requested {
        return if displays.iter().any(|d| d.index == wanted) {
            Ok(Placement::Fullscreen(wanted))
        } else {
            Err(format!("There is no display {wanted}; run with --list-displays."))
        };
    }
    Ok(for_automatic(displays, operator).map(|d| d.index).min().map_or(Placement::Windowed, Placement::Fullscreen))
}

/// A rectangle of pixels: where a window or a display is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    fn right(&self) -> i64 {
        self.x as i64 + self.w as i64
    }
    fn bottom(&self) -> i64 {
        self.y as i64 + self.h as i64
    }
    fn contains(&self, inner: &Rect) -> bool {
        inner.x >= self.x && inner.y >= self.y && inner.right() <= self.right() && inner.bottom() <= self.bottom()
    }
}

/// The room left round the operator's window on the screen it opens on.
pub const HOME_MARGIN: u32 = 24;

/// Where the home window opens, as its outer rectangle (frame included): no larger than the
/// work area less a margin all round, and in it. At `saved` (a window position kept from the
/// last run) only if the whole window is still on one of the `work_areas`, otherwise centred in
/// `first`, the work area of the display it opens on.
pub fn place_home_window(wanted: (u32, u32), saved: Option<(i32, i32)>, first: Rect, work_areas: &[Rect]) -> Rect {
    let w = wanted.0.min(first.w.saturating_sub(2 * HOME_MARGIN)).max(1);
    let h = wanted.1.min(first.h.saturating_sub(2 * HOME_MARGIN)).max(1);
    if let Some((x, y)) = saved {
        let at = Rect { x, y, w, h };
        if work_areas.iter().any(|area| area.contains(&at)) {
            return at;
        }
    }
    Rect {
        x: first.x + (first.w.saturating_sub(w) / 2) as i32,
        y: first.y + (first.h.saturating_sub(h) / 2) as i32,
        w,
        h,
    }
}

/// How the home window opens on a display: its outer rectangle and inner size in pixels, and
/// its least inner size in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HomeOpening {
    pub outer: Rect,
    pub inner: (u32, u32),
    pub least: (f64, f64),
}

/// The room taken for the home window's frame, in points, before the window is made (a guess:
/// the window library says only afterwards).
pub const HOME_FRAME: (f64, f64) = (16.0, 40.0);

/// The home window's least inner size, in points, on a display of `scale` pixels a point whose
/// work area is `work`: `least` where the display has room for it, and otherwise what the work
/// area holds, less the margin and the frame (a display of 1920 × 1080 at 200% has 960 × 492
/// points of work area), so the window need never reach past the screen's edge. In points, so
/// it is the same size at another scale.
pub fn home_least_size(least: (f64, f64), scale: f64, work: Rect) -> (f64, f64) {
    let room = |side: u32, frame: f64| (f64::from(side.saturating_sub(2 * HOME_MARGIN)) / scale - frame).max(1.0);
    (least.0.min(room(work.w, HOME_FRAME.0)), least.1.min(room(work.h, HOME_FRAME.1)))
}

/// How the home window opens in `work`, the work area of a display of `scale` pixels a point,
/// asked for at `asked` points with a least size of `least` points: never under its least size
/// where the display has room for that (the system holds a window to its least size only while
/// its edge is dragged, on Windows and macOS, not as it is made), and never over the work area
/// less its margin, whatever the least size ([`home_least_size`]).
pub fn home_window_opening(asked: (f64, f64), least: (f64, f64), scale: f64, work: Rect) -> HomeOpening {
    let pixels = |points: f64| (points * scale) as u32;
    let frame = (pixels(HOME_FRAME.0), pixels(HOME_FRAME.1));
    let least = home_least_size(least, scale, work);
    // Rounded up, so that a window at its least size is not a part of a pixel under it.
    let whole = |points: f64| (points * scale).ceil() as u32;
    let wanted = (whole(asked.0.max(least.0)) + frame.0, whole(asked.1.max(least.1)) + frame.1);
    let outer = place_home_window(wanted, None, work, &[work]);
    let inner = (outer.w.saturating_sub(frame.0).max(1), outer.h.saturating_sub(frame.1).max(1));
    HomeOpening { outer, inner, least }
}

/// The displays for the log: each one's name, size and place in pixels, and which is the main
/// one.
pub fn in_words(displays: &[DisplayInfo]) -> String {
    let listed: Vec<String> = displays
        .iter()
        .map(|display| {
            let main = if display.main { ", main" } else { "" };
            format!("{} {}x{} at {},{}{main}", display.name, display.w, display.h, display.x, display.y)
        })
        .collect();
    if listed.is_empty() { "none".to_owned() } else { listed.join("; ") }
}

/// How often at most the log says that the system said the displays changed. Each time is
/// written with the displays as they are then, for the system also says so when no display
/// came or went (one that slept and woke, a resolution, an arrangement), and the screens' and
/// the operator's windows are moved, covered and resized by it. It may say so several times
/// for one change.
pub const CHANGES_SAID_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// The log's line for the system saying the displays changed, `unsaid` times more since the
/// line before.
pub fn changed_words(displays: &[DisplayInfo], unsaid: u32) -> String {
    let more = if unsaid > 0 { format!(" ({unsaid} more times since the last such line)") } else { String::new() };
    format!("The system says the displays changed{more}. Now: {}", in_words(displays))
}

/// The log's line for the system saying the displays changed when nothing had (see
/// [`nothing_changed`]), `unsaid` times more since the line before: nothing is redone for it.
pub fn unchanged_words(unsaid: u32) -> String {
    let more = if unsaid > 0 { format!(" ({unsaid} more times since the last such line)") } else { String::new() };
    format!(
        "The system says the displays changed{more}, but every display and screen window is as it was: nothing redone"
    )
}

/// One display as the system gives it, for telling whether its saying the displays changed
/// changed anything: its id (on a Mac the display's own number, elsewhere the window system's
/// name for it), its frame in pixels, its scale and whether it is the main display. In the
/// system's order, which the screens go by.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayFacts {
    pub id: String,
    pub frame: Rect,
    pub scale: f64,
    pub main: bool,
}

/// A screen's window as it is when the system says the displays changed: whether it shows,
/// the display's frame it was put to fill (`None`: an ordinary window, which goes anywhere),
/// the frame of the display it is on now, and whether it has been there long enough to have
/// settled (one just put may still be moving there).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowSpot {
    pub shown: bool,
    pub put_on: Option<Rect>,
    pub on: Option<Rect>,
    pub settled: bool,
}

/// Whether the system saying the displays changed changed nothing the screens go by: the
/// same displays, in the same order, each with the same id, frame, scale and main display as
/// when they were last looked at (`before`, never empty: not known yet is a change), and each
/// screen's window that shows still on the display it was put on, and settled there. Then
/// nothing need be done for it; anything else is dealt with as any change is.
pub fn nothing_changed(before: &[DisplayFacts], after: &[DisplayFacts], windows: &[WindowSpot]) -> bool {
    let in_place =
        |spot: &WindowSpot| !spot.shown || (spot.settled && spot.put_on.is_none_or(|put| spot.on == Some(put)));
    !before.is_empty() && before == after && windows.iter().all(in_place)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK_1080: Rect = Rect { x: 0, y: 0, w: 1920, h: 1040 };

    /// On the church's Mac the system said the displays changed 19 times in four hours with
    /// the same two displays in the same places. Such a notice is let go; any difference in a
    /// display, or a screen's window that the system moved, is a change.
    #[test]
    fn the_home_window_opens_at_its_least_size_or_more_and_never_past_the_work_area() {
        const LEAST: (f64, f64) = (950.4, 540.0);
        let inside = |opening: &HomeOpening, work: Rect| {
            let outer = opening.outer;
            outer.x >= work.x
                && outer.y >= work.y
                && outer.x + outer.w as i32 <= work.x + work.w as i32
                && outer.y + outer.h as i32 <= work.y + work.h as i32
        };
        // A window asked for smaller than its least size (the testing aid's 800 × 480) opens at
        // the least size, where the display has room.
        let opening = home_window_opening((800.0, 480.0), LEAST, 1.0, WORK_1080);
        assert_eq!(opening.inner, (951, 540));
        assert_eq!(opening.least, LEAST);
        assert!(inside(&opening, WORK_1080));
        // The usual 1440 × 900 on the same display.
        let opening = home_window_opening((1440.0, 900.0), LEAST, 1.0, WORK_1080);
        assert_eq!(opening.inner, (1440, 900));
        assert_eq!(opening.least, LEAST);
        // Displays with less room than the least size, in pixels at their scale: 1920 × 1080 at
        // 200% (its taskbar 96 pixels), at 175%, and 1366 × 768 at 125%. The window is inside
        // the work area, and its least size is no more than it opened at.
        for (scale, work) in [
            (2.0, Rect { x: 0, y: 0, w: 1920, h: 984 }),
            (1.75, Rect { x: 0, y: 0, w: 1920, h: 996 }),
            (1.25, Rect { x: 0, y: 0, w: 1366, h: 708 }),
            // A taskbar at the left, and a second display's work area off the first's corner.
            (2.0, Rect { x: 96, y: 0, w: 1824, h: 1080 }),
            (2.0, Rect { x: -1920, y: 200, w: 1920, h: 984 }),
        ] {
            let opening = home_window_opening((1440.0, 900.0), LEAST, scale, work);
            assert!(inside(&opening, work), "{scale} {work:?}: {opening:?}");
            let points = (f64::from(opening.inner.0) / scale, f64::from(opening.inner.1) / scale);
            // To a pixel: the sizes in pixels are whole numbers.
            assert!(opening.least.0 <= points.0 + 1.0 && opening.least.1 <= points.1 + 1.0, "{opening:?}");
            assert!(opening.least.0 <= LEAST.0 && opening.least.1 <= LEAST.1, "{opening:?}");
            assert!(points.1 < LEAST.1, "{scale} {work:?}: less room than the least size: {points:?}");
        }
        let opening = home_window_opening((1440.0, 900.0), LEAST, 2.0, Rect { x: 0, y: 0, w: 1920, h: 984 });
        assert_eq!(opening.inner, (1840, 856), "920 × 428 points");
    }

    #[test]
    fn a_window_moved_to_another_display_takes_that_display_s_least_size() {
        const LEAST: (f64, f64) = (950.4, 540.0);
        // From a display with room to one of 1920 × 1080 at 200%: the least size is what that
        // one holds, so the window can be made to fit it; and back again, the usual one.
        let small = home_least_size(LEAST, 2.0, Rect { x: 1920, y: 0, w: 1920, h: 984 });
        assert_eq!(small, (920.0, 428.0));
        assert_eq!(home_least_size(LEAST, 1.0, WORK_1080), LEAST);
        // The same as a window opened there has.
        let opened = home_window_opening((1440.0, 900.0), LEAST, 2.0, Rect { x: 1920, y: 0, w: 1920, h: 984 });
        assert_eq!(opened.least, small);
        // A display of no size at all (none is known for a moment as one is unplugged).
        assert_eq!(home_least_size(LEAST, 1.0, Rect { x: 0, y: 0, w: 0, h: 0 }), (1.0, 1.0));
    }

    #[test]
    fn a_displays_changed_notice_with_nothing_changed_is_told_from_a_real_change() {
        let display = |id: &str, x: i32, w: u32, h: u32, main: bool| DisplayFacts {
            id: id.to_owned(),
            frame: Rect { x, y: 0, w, h },
            scale: 1.0,
            main,
        };
        let desk = display("1", 0, 1920, 1080, true);
        let hall = display("2", 1920, 1920, 1080, false);
        let before = vec![desk.clone(), hall.clone()];
        let on_hall = WindowSpot { shown: true, put_on: Some(hall.frame), on: Some(hall.frame), settled: true };
        let in_a_window = WindowSpot { shown: true, put_on: None, on: Some(desk.frame), settled: true };
        let hidden = WindowSpot { shown: false, put_on: None, on: None, settled: false };
        assert!(nothing_changed(&before, &before.clone(), &[on_hall, in_a_window, hidden]));
        assert!(nothing_changed(&before, &before.clone(), &[]));
        // A display's frame, size, scale, id, the main display, the order, one more or fewer.
        let changed = |change: &dyn Fn(&mut Vec<DisplayFacts>)| {
            let mut after = before.clone();
            change(&mut after);
            after
        };
        let afters = [
            changed(&|a| a[1].frame.x = 0),
            changed(&|a| a[1].frame.w = 1280),
            changed(&|a| a[1].scale = 2.0),
            changed(&|a| a[1].id = "3".to_owned()),
            changed(&|a| (a[0].main, a[1].main) = (false, true)),
            changed(&|a| a.swap(0, 1)),
            changed(&|a| {
                a.pop();
            }),
            changed(&|a| a.push(display("3", 3840, 1920, 1080, false))),
        ];
        for after in &afters {
            assert!(!nothing_changed(&before, after, &[on_hall]), "{after:?}");
        }
        // Nothing known before (the first notice): a change.
        assert!(!nothing_changed(&[], &before, &[]));
        // A screen's window the system moved off its display, or one still settling there.
        let moved = WindowSpot { on: Some(desk.frame), ..on_hall };
        assert!(!nothing_changed(&before, &before.clone(), &[moved]));
        assert!(!nothing_changed(&before, &before.clone(), &[WindowSpot { on: None, ..on_hall }]));
        assert!(!nothing_changed(&before, &before.clone(), &[WindowSpot { settled: false, ..on_hall }]));
        assert_eq!(
            unchanged_words(2),
            "The system says the displays changed (2 more times since the last such line), but every display and screen window is as it was: nothing redone"
        );
    }

    /// The system said the displays changed six times in a Sunday's service with the list of
    /// displays the same after each, so nothing was written and nobody could tell what it had
    /// changed. Each is in the log now, with every display's size and place.
    #[test]
    fn the_log_says_each_time_the_displays_changed_with_every_displays_frame() {
        let display = |name: &str, main: bool, x: i32, w: u32, h: u32| DisplayInfo {
            name: name.to_owned(),
            main,
            x,
            w,
            h,
            ..DisplayInfo::default()
        };
        let displays = [display("Desk", true, 0, 2560, 1440), display("Hall", false, 2560, 1920, 1080)];
        assert_eq!(in_words(&displays), "Desk 2560x1440 at 0,0, main; Hall 1920x1080 at 2560,0");
        assert_eq!(in_words(&[]), "none");
        assert_eq!(
            changed_words(&displays, 0),
            "The system says the displays changed. Now: Desk 2560x1440 at 0,0, main; Hall 1920x1080 at 2560,0"
        );
        assert!(changed_words(&displays[..1], 2).starts_with(
            "The system says the displays changed (2 more times since the last such line). Now: Desk 2560x1440"
        ));
        // The first is written, those within a second of a line are counted, and the next line
        // says how many.
        let start = std::time::Instant::now();
        let at = |ms: u64| start + std::time::Duration::from_millis(ms);
        let mut said = crate::applog::Sparing::new(CHANGES_SAID_EVERY);
        assert_eq!(said.told(at(0)), Some(0));
        assert_eq!(said.told(at(40)), None);
        assert_eq!(said.told(at(900)), None);
        assert_eq!(said.told(at(1000)), Some(2));
        assert_eq!(said.told(at(1999)), None);
        assert_eq!(said.told(at(60_000)), Some(1));
        assert_eq!(said.told(at(120_000)), Some(0));
    }

    #[test]
    fn a_big_window_shrinks_to_fit_the_work_area_and_is_centred() {
        // 1456x939 with its frame fits a 1080p screen less its taskbar: centred, not cascaded.
        let put = place_home_window((1456, 939), None, WORK_1080, &[WORK_1080]);
        assert_eq!(put, Rect { x: 232, y: 50, w: 1456, h: 939 });
        // A small laptop screen: smaller than asked, a margin all round.
        let laptop = Rect { x: 0, y: 0, w: 1366, h: 728 };
        let put = place_home_window((1456, 939), None, laptop, &[laptop]);
        assert_eq!((put.w, put.h), (1366 - 48, 728 - 48));
        assert_eq!((put.x, put.y), (24, 24));
    }

    #[test]
    fn the_work_area_may_start_away_from_the_corner() {
        // A taskbar on the left, and a second display to the left at a negative place.
        let work = Rect { x: -1920 + 60, y: 0, w: 1860, h: 1080 };
        let put = place_home_window((1000, 700), None, work, &[work]);
        assert_eq!((put.x, put.y), (-1860 + 430, 190));
    }

    #[test]
    fn a_saved_place_is_kept_only_while_all_of_the_window_is_on_a_display() {
        let right = Rect { x: 1920, y: 0, w: 1920, h: 1080 };
        let areas = [WORK_1080, right];
        assert_eq!(
            place_home_window((1000, 700), Some((100, 80)), WORK_1080, &areas),
            Rect { x: 100, y: 80, w: 1000, h: 700 }
        );
        // That display was unplugged: the window is back, centred.
        let put = place_home_window((1000, 700), Some((2100, 80)), WORK_1080, &[WORK_1080]);
        assert_eq!((put.x, put.y), (460, 170));
        // Half under the taskbar is not on the work area.
        let put = place_home_window((1000, 700), Some((100, 600)), WORK_1080, &[WORK_1080]);
        assert_eq!((put.x, put.y), (460, 170));
    }

    fn displays(n: usize) -> Vec<DisplayInfo> {
        (0..n)
            .map(|index| DisplayInfo { index, name: format!("d{index}"), w: 1920, h: 1080, ..Default::default() })
            .collect()
    }

    #[test]
    fn one_display_is_windowed() {
        assert_eq!(choose_output(&displays(1), &[0], None), Ok(Placement::Windowed));
    }

    #[test]
    fn two_displays_picks_the_other() {
        assert_eq!(choose_output(&displays(2), &[0], None), Ok(Placement::Fullscreen(1)));
        assert_eq!(choose_output(&displays(2), &[1], None), Ok(Placement::Fullscreen(0)));
    }

    #[test]
    fn three_displays_picks_lowest_other() {
        assert_eq!(choose_output(&displays(3), &[1], None), Ok(Placement::Fullscreen(0)));
        assert_eq!(choose_output(&displays(3), &[0], None), Ok(Placement::Fullscreen(1)));
    }

    #[test]
    fn request_is_honoured_even_if_home() {
        assert_eq!(choose_output(&displays(2), &[0], Some(0)), Ok(Placement::Fullscreen(0)));
    }

    #[test]
    fn bad_request_is_an_error() {
        let err = choose_output(&displays(2), &[0], Some(4)).unwrap_err();
        assert!(err.contains("no display 4"), "{err}");
    }

    #[test]
    fn never_the_display_with_the_menu_bar_nor_the_home_windows() {
        // The home window on display 1, the menu bar on display 0: the output takes display 2.
        assert_eq!(choose_output(&displays(3), &[1, 0], None), Ok(Placement::Fullscreen(2)));
        // With only those two, a window, never one of the operator's displays.
        assert_eq!(choose_output(&displays(2), &[1, 0], None), Ok(Placement::Windowed));
    }

    #[test]
    fn not_knowing_the_operators_display_means_a_window_not_a_guess() {
        assert_eq!(choose_output(&displays(2), &[], None), Ok(Placement::Windowed));
    }

    #[test]
    fn no_displays_is_windowed() {
        assert_eq!(choose_output(&[], &[0], None), Ok(Placement::Windowed));
    }

    /// The displays as `display_list` names them on Windows: `devices` are the window library's
    /// names for them, in its order (the first is the main display), and `names` what
    /// `sp_winapi::monitor_names` gives.
    fn listed_on_windows(devices: &[&str], names: &[(&str, &str)]) -> Vec<DisplayInfo> {
        let names: Vec<(String, String)> = names.iter().map(|(d, n)| ((*d).to_owned(), (*n).to_owned())).collect();
        let mut list: Vec<DisplayInfo> = Vec::new();
        for (index, device) in devices.iter().enumerate() {
            let old_name = (*device).to_owned();
            let name = listed_name(own_name(&names, &old_name), &old_name, &list);
            list.push(DisplayInfo { index, name, old_name, main: index == 0, ..Default::default() });
        }
        list
    }

    fn names_of(list: &[DisplayInfo]) -> Vec<&str> {
        list.iter().map(|d| d.name.as_str()).collect()
    }

    /// An EDID's first block with a name in its last descriptor, from maker code `maker`.
    fn edid(maker: [u8; 2], name: &[u8]) -> Vec<u8> {
        let mut block = vec![0u8; 128];
        block[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        block[8..10].copy_from_slice(&maker);
        block[108..113].copy_from_slice(&[0, 0, 0, 0xFC, 0]);
        let mut text = name.to_vec();
        text.push(0x0A);
        text.resize(13, b' ');
        block[113..126].copy_from_slice(&text);
        block
    }

    #[test]
    fn a_monitors_name_is_read_from_its_edid_with_its_maker_before_a_bare_model() {
        // AOC is 0x05E3, HP's HPN is 0x2223: the codes' letters, five bits each.
        assert_eq!(edid_name(&edid([0x05, 0xE3], b"28E850")).as_deref(), Some("AOC 28E850"));
        assert_eq!(edid_name(&edid([0x22, 0x23], b"HP 27f")).as_deref(), Some("HP 27f"));
        assert_eq!(edid_name(&edid([0x1E, 0x6D], b"LG ULTRAGEAR")).as_deref(), Some("LG ULTRAGEAR"));
        assert_eq!(edid_name(&edid([0x05, 0xE3], b"   ")), None);
        assert_eq!(edid_name(&[0u8; 128]), None, "not an EDID");
        assert_eq!(edid_name(&[0u8; 10]), None);
    }

    #[test]
    fn linux_displays_take_the_name_of_the_monitor_on_their_connector() {
        let connected = vec![
            ("DP-1".to_owned(), "HP 27f".to_owned()),
            ("Unknown-2".to_owned(), "AOC 28E850".to_owned()),
            ("HDMI-A-1".to_owned(), "Lobby TV".to_owned()),
        ];
        // Wayland on GNOME: "None" for a connector the driver calls Unknown, "HDMI" for HDMI-A.
        let window = vec!["DP-1".to_owned(), "None-2".to_owned(), "HDMI-1".to_owned(), "DP-3".to_owned()];
        let names = linux_names(&window, &connected);
        assert_eq!(
            names,
            [
                ("DP-1".to_owned(), "HP 27f".to_owned()),
                ("None-2".to_owned(), "AOC 28E850".to_owned()),
                ("HDMI-1".to_owned(), "Lobby TV".to_owned()),
            ],
            "DP-3 has no monitor of its own: it keeps its name"
        );
        // X11 with NVIDIA's driver counts from 0: the only HDMI on both sides still matches,
        // but not when there are two of a kind.
        let x11 = vec!["DP-0".to_owned(), "HDMI-0".to_owned()];
        let names = linux_names(&x11, &connected);
        assert!(names.contains(&("HDMI-0".to_owned(), "Lobby TV".to_owned())), "{names:?}");
        assert!(names.contains(&("DP-0".to_owned(), "HP 27f".to_owned())), "{names:?}");
        let two = vec![("DP-1".to_owned(), "A".to_owned()), ("DP-2".to_owned(), "B".to_owned())];
        assert!(linux_names(&["DP-0".to_owned()], &two).is_empty());
    }

    #[test]
    fn a_moment_without_monitor_names_keeps_the_last_ones() {
        let named = vec![(r"\\.\DISPLAY2".to_owned(), "Mi TV".to_owned())];
        let mut last = Vec::new();
        assert_eq!(names_or_last(named.clone(), &mut last), named);
        // Windows didn't answer: the names stay, so a screen saved as "Mi TV" stays up.
        assert_eq!(names_or_last(Vec::new(), &mut last), named);
        // A new answer replaces them.
        let other = vec![(r"\\.\DISPLAY3".to_owned(), "Projector".to_owned())];
        assert_eq!(names_or_last(other.clone(), &mut last), other);
        assert_eq!(last, other);
    }

    #[test]
    fn windows_lists_displays_by_the_monitors_own_names_and_keeps_the_device_names() {
        let list = listed_on_windows(
            &[r"\\.\DISPLAY1", r"\\.\DISPLAY2"],
            &[(r"\\.\DISPLAY2", "Mi TV"), (r"\\.\DISPLAY1", "Philips FTV")],
        );
        assert_eq!(names_of(&list), ["Philips FTV", "Mi TV"]);
        assert_eq!(list[1].old_name, r"\\.\DISPLAY2");
        // A screen saved under either name means the display; never the other display's.
        assert!(list[1].is_named("Mi TV") && list[1].is_named(r"\\.\DISPLAY2"));
        assert!(!list[1].is_named(r"\\.\DISPLAY1") && !list[1].is_named("Philips FTV"));
    }

    #[test]
    fn a_monitor_that_gives_no_name_is_listed_by_its_device_name() {
        let list = listed_on_windows(&[r"\\.\DISPLAY1", r"\\.\DISPLAY2"], &[(r"\\.\DISPLAY2", "Mi TV")]);
        assert_eq!(names_of(&list), [r"\\.\DISPLAY1", "Mi TV"]);
        assert!(list[0].is_named(r"\\.\DISPLAY1"));
        // A blank name is no name; one with spaces round it is the name.
        let list = listed_on_windows(
            &[r"\\.\DISPLAY1", r"\\.\DISPLAY2"],
            &[(r"\\.\DISPLAY1", "   "), (r"\\.\DISPLAY2", " Mi TV ")],
        );
        assert_eq!(names_of(&list), [r"\\.\DISPLAY1", "Mi TV"]);
        // Where Windows can't be asked (and on Linux) every display keeps its own name.
        let list = listed_on_windows(&[r"\\.\DISPLAY1", r"\\.\DISPLAY2"], &[]);
        assert_eq!(names_of(&list), [r"\\.\DISPLAY1", r"\\.\DISPLAY2"]);
    }

    #[test]
    fn monitors_of_the_same_name_are_told_apart_in_order() {
        let list = listed_on_windows(
            &[r"\\.\DISPLAY1", r"\\.\DISPLAY2", r"\\.\DISPLAY3"],
            &[(r"\\.\DISPLAY1", "Philips FTV"), (r"\\.\DISPLAY2", "Philips FTV"), (r"\\.\DISPLAY3", "Philips FTV")],
        );
        assert_eq!(names_of(&list), ["Philips FTV", "Philips FTV (2)", "Philips FTV (3)"]);
        assert!(list[2].is_named(r"\\.\DISPLAY3"));
    }

    #[test]
    fn a_display_shown_on_two_monitors_takes_the_first_ones_name() {
        let list = listed_on_windows(
            &[r"\\.\DISPLAY1", r"\\.\DISPLAY2"],
            &[(r"\\.\DISPLAY1", "Philips FTV"), (r"\\.\DISPLAY1", "Mi TV"), (r"\\.\DISPLAY2", "Lobby TV")],
        );
        assert_eq!(names_of(&list), ["Philips FTV", "Lobby TV"]);
    }

    #[test]
    fn a_display_without_a_name_is_shown_by_its_place_never_by_a_number() {
        let display = |index: usize, name: &str| DisplayInfo { index, name: name.into(), ..Default::default() };
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let list = [display(0, "Monitor #1986622068"), display(1, r"\\.\DISPLAY7"), display(2, "Mi TV")];
            let shown: Vec<String> = list.iter().map(|d| shown_name(&d.name, &list)).collect();
            assert_eq!(shown, ["Display 1", "Display 2", "Mi TV"]);
            assert_eq!(list.iter().map(own_name_shown).collect::<Vec<_>>(), [None, None, Some("Mi TV")]);
            // Unplugged, there is no place to say; a real name is kept, a connector's too.
            assert_eq!(shown_name("Monitor #5", &[]), "Display without a name");
            for name in ["Mi TV", "HDMI-A-1", "Monitor", "Monitor #A"] {
                assert_eq!(shown_name(name, &[]), name);
            }
            // Saved under the old name, it is said by the name the system gives it now.
            let named = [DisplayInfo { old_name: "Monitor #5".into(), ..display(0, "3DTV") }];
            assert_eq!(shown_name("Monitor #5", &named), "3DTV");
        });
    }

    #[test]
    fn a_macs_displays_are_found_by_display_id() {
        let names = vec![(5_u32, "3DTV".to_owned()), (1, "HP 27f".to_owned())];
        assert_eq!(own_name(&names, &1), Some("HP 27f"));
        assert_eq!(own_name(&names, &7), None);
        assert_eq!(listed_name(own_name(&names, &5), "Monitor #0", &[]), "3DTV");
    }

    #[test]
    fn a_lone_display_is_the_operators_whatever_the_system_says() {
        // Wayland: nothing is the main display, and the home window's display may not be known.
        let one = displays(1);
        for operator in [&[][..], &[0]] {
            assert_eq!(kept_for_operator(&one, operator, 0), Some(Kept::Only));
            assert_eq!(for_automatic(&one, operator).count(), 0);
            assert_eq!(choose_output(&one, operator, None), Ok(Placement::Windowed));
        }
        // A Mac or Windows: the one display is the main one too; it is still the only one.
        let mut main = displays(1);
        main[0].main = true;
        assert_eq!(kept_for_operator(&main, &[0], 0), Some(Kept::Only));
    }

    #[test]
    fn with_a_known_main_display_only_it_is_kept() {
        let mut three = displays(3);
        three[0].main = true;
        assert_eq!(kept_for_operator(&three, &[0], 0), Some(Kept::Main));
        // The home window moved to display 1: a screen chosen for that display keeps it, so an
        // operator dragging the window across never drops the audience screen mid-service;
        // Automatic doesn't take it.
        assert_eq!(kept_for_operator(&three, &[1, 0], 1), None);
        assert_eq!(for_automatic(&three, &[1, 0]).map(|d| d.index).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn with_no_known_main_display_the_home_windows_stands_for_it() {
        let two = displays(2);
        assert_eq!(kept_for_operator(&two, &[0], 0), Some(Kept::HomeWindow));
        assert_eq!(kept_for_operator(&two, &[0], 1), None);
        assert_eq!(for_automatic(&two, &[0]).map(|d| d.index).collect::<Vec<_>>(), [1]);
        assert_eq!(choose_output(&two, &[0], None), Ok(Placement::Fullscreen(1)));
        // Not known where the home window is: nothing is kept, and Automatic takes nothing.
        assert_eq!(kept_for_operator(&two, &[], 0), None);
        assert_eq!(for_automatic(&two, &[]).count(), 0);
    }

    #[test]
    fn with_no_operator_every_display_is_the_screens_the_only_and_the_main_one_too() {
        let one = displays(1);
        assert_eq!(kept_for_operator(&one, NO_OPERATOR, 0), None);
        assert_eq!(for_automatic(&one, NO_OPERATOR).map(|d| d.index).collect::<Vec<_>>(), [0]);
        assert_eq!(choose_output(&one, NO_OPERATOR, None), Ok(Placement::Fullscreen(0)));
        let mut two = displays(2);
        two[0].main = true;
        assert_eq!(kept_for_operator(&two, NO_OPERATOR, 0), None);
        assert_eq!(for_automatic(&two, NO_OPERATOR).map(|d| d.index).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(choose_output(&two, NO_OPERATOR, None), Ok(Placement::Fullscreen(0)));
        // No display at all: still a window, as anywhere.
        assert_eq!(choose_output(&[], NO_OPERATOR, None), Ok(Placement::Windowed));
    }
}
