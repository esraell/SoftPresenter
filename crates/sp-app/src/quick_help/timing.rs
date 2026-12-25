//! Quick Help shows at once: the operator's window driven the way the app's loop drives it
//! (`main.rs`: `draw_home` and `about_to_wait`), with the app's own style. The other hover tests
//! give themselves no wait before a tip (`tooltip_delay = 0`); these never do, so they see what
//! a person sees.

use std::sync::Arc;
use std::time::Duration;

use egui::{Event, Pos2, Rect, pos2, vec2};

use crate::home::{HomeState, Preview};
use crate::i18n::t;

/// One drawing of the window: when it was drawn (seconds) and the words drawn in it.
struct Drawing {
    at: f64,
    words: Vec<String>,
    /// What asked the toolkit for the drawing after the one before (where in the code).
    causes: Vec<String>,
}

/// The app's loop, for the operator's window. It draws at once for the pointer's events, as each
/// comes, and otherwise only when the toolkit asked to be drawn again, never sooner than a frame
/// after the drawing before (`draw_home`: `wake_after(delay.max(FRAME))`). Asked for nothing,
/// it sleeps.
struct Loop {
    ctx: egui::Context,
    show: sp_engine::Show,
    state: HomeState,
    /// When the toolkit asked to be drawn next.
    next: Option<f64>,
}

impl Loop {
    fn new(quick_help: bool) -> Loop {
        let show = sp_engine::Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "Words\n"))]);
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        Loop { ctx, show, state: HomeState { quick_help, ..HomeState::default() }, next: Some(0.0) }
    }

    /// Runs the loop until `until` (seconds), with the pointer's `events` coming at their times;
    /// gives each drawing.
    fn run(&mut self, events: Vec<(f64, Event)>, until: f64) -> Vec<Drawing> {
        let Loop { ctx, show, state, next } = self;
        let mut events = events.into_iter().peekable();
        let mut drawings = Vec::new();
        loop {
            let event_at = events.peek().map(|(at, _)| *at);
            let Some(at) = [event_at, *next].into_iter().flatten().reduce(f64::min) else { break };
            if at > until {
                break;
            }
            let mut now = Vec::new();
            while let Some((_, event)) = events.next_if(|(when, _)| *when <= at) {
                now.push(event);
            }
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0))),
                time: Some(at),
                events: now,
                ..egui::RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| {
                crate::home::home_ui(
                    ui,
                    show,
                    state,
                    &sp_model::Theme::builtin(),
                    &mut thumb,
                    Preview { amount: 1.0, ..Preview::default() },
                    None,
                );
            });
            let delay = output.viewport_output.get(&egui::ViewportId::ROOT).map_or(Duration::MAX, |v| v.repaint_delay);
            *next = (delay != Duration::MAX).then(|| at + delay.max(crate::FRAME).as_secs_f64());
            let words = super::tests::texts(&output).into_iter().map(|(words, _)| words).collect();
            output.drop_without_applying_deltas();
            let causes = ctx.repaint_causes().iter().map(|cause| format!("{}:{}", cause.file, cause.line)).collect();
            drawings.push(Drawing { at, words, causes });
        }
        drawings
    }

    /// The middle of the top bar's ? key, once the window has been laid out.
    fn question_mark(&mut self) -> Pos2 {
        self.top_bar("the top bar's ?", |text| text == "?")
    }

    /// The middle of the words in the top bar `which` picks (`what`, for a failure), once the
    /// window has been laid out.
    fn top_bar(&mut self, what: &str, which: impl Fn(&str) -> bool) -> Pos2 {
        let ctx = self.ctx.clone();
        let mut found = None;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0))),
            time: Some(0.0),
            ..egui::RawInput::default()
        };
        for _ in 0..2 {
            let output = ctx.run_ui(raw.clone(), |ui| {
                crate::home::home_ui(
                    ui,
                    &self.show,
                    &mut self.state,
                    &sp_model::Theme::builtin(),
                    &mut thumb,
                    Preview { amount: 1.0, ..Preview::default() },
                    None,
                );
            });
            found = super::tests::texts(&output)
                .into_iter()
                .find(|(text, at)| which(text) && at.max.y < 60.0)
                .map(|(_, at)| at.center());
            output.drop_without_applying_deltas();
        }
        found.unwrap_or_else(|| panic!("{what}"))
    }
}

/// Every thumbnail drawn at once, as the app's are once made (a missing one asks for the window
/// to be drawn again and again until it comes).
fn thumb(_: crate::home::ThumbOf) -> Option<(egui::TextureId, bool)> {
    Some((egui::TextureId::default(), false))
}

/// The Settings key's hint, shown under it while Quick Help is on.
fn settings_hint() -> String {
    crate::keys::hint(t("topbar.settings", "Settings"), ",", false)
}

/// The ? key's own hint while Quick Help is on.
fn on_hint() -> &'static str {
    t(
        "topbar.quick_help.on",
        "Quick Help is on: point at anything to see what it does. This switches it off. For every key, press ?",
    )
}

/// A place in the top bar above `key`, out of the toolkit's reach of it (`interact_radius`), where
/// nothing says anything.
fn above(key: Pos2) -> Pos2 {
    pos2(key.x, (key.y - crate::studio::BAR_PIECE / 2.0 - 8.0).max(1.0))
}

/// The pointer moving from `from` to `to` in `steps` events `every` seconds apart, from `start`;
/// and the time of the last.
fn glide(from: Pos2, to: Pos2, steps: u32, start: f64, every: f64) -> (Vec<(f64, Event)>, f64) {
    let events: Vec<(f64, Event)> = (0..=steps)
        .map(|step| {
            let along = step as f32 / steps.max(1) as f32;
            (start + f64::from(step) * every, Event::PointerMoved(from + (to - from) * along))
        })
        .collect();
    let last = events.last().map_or(start, |(at, _)| *at);
    (events, last)
}

fn press(at: Pos2, pressed: bool) -> Event {
    egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

/// Whether `text` is the top bar's clock: the hour, the minutes and the seconds with the
/// computer's mark between them. It follows the real time, not the test's.
fn is_clock(text: &str) -> bool {
    let figures =
        |part: &str, least: usize| (least..=2).contains(&part.len()) && part.chars().all(|c| c.is_ascii_digit());
    let parts: Vec<&str> = text.split([':', '.']).collect();
    matches!(parts[..], [hour, minute, second] if figures(hour, 1) && figures(minute, 2) && figures(second, 2))
}

/// When `words` were first drawn, at or after `from`.
fn first_shown(drawings: &[Drawing], words: &str, from: f64) -> Option<f64> {
    drawings.iter().find(|drawing| drawing.at >= from && drawing.words.iter().any(|w| w == words)).map(|d| d.at)
}

/// How long after `rest` a hint first showed, for a test's failure and the log.
fn said(name: &str, shown: Option<f64>, rest: f64, drawings: &[Drawing]) -> String {
    let after: Vec<&Drawing> = drawings.iter().filter(|d| d.at >= rest - 0.05).collect();
    let times: Vec<String> = after.iter().take(40).map(|d| format!("{:.3}", d.at - rest)).collect();
    let mut causes: Vec<&String> = after.iter().flat_map(|d| &d.causes).collect();
    causes.sort();
    causes.dedup();
    let when = match shown {
        Some(at) => format!("shown {:.0} ms after the pointer rested", (at - rest) * 1000.0),
        None => "never shown".to_owned(),
    };
    format!("{name}: {when}; {} drawings from 50 ms before, at {times:?} s; asked for by {causes:?}", after.len())
}

/// One frame of the app's loop (`main.rs`'s `FRAME`), and a little over for rounding.
const NEXT_FRAME: f64 = 0.0167 + 0.001;

/// Whether Quick Help asked for `drawing` (the drawing before it moved the pointer on).
fn asked_by_quick_help(drawing: &Drawing) -> bool {
    drawing.causes.iter().any(|cause| cause.contains("quick_help.rs"))
}

#[test]
fn quick_help_takes_away_the_wait_before_a_tip_and_gives_it_back() {
    let ctx = egui::Context::default();
    let timing = super::tip_timing;
    let usual = timing(&ctx);
    assert_eq!(usual, (0.5, true), "the toolkit's own: half a second, once the pointer is still");
    super::set_on(&ctx, true);
    assert_eq!(timing(&ctx), (0.0, false), "on: at once, the pointer still or not");
    super::set_on(&ctx, true);
    assert_eq!(timing(&ctx), (0.0, false));
    super::set_on(&ctx, false);
    assert_eq!(timing(&ctx), usual, "off: as it was");
    // A window timed its own way keeps it.
    ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.2);
    super::set_on(&ctx, false);
    assert_eq!(timing(&ctx), (0.2, true));
    super::set_on(&ctx, true);
    super::set_on(&ctx, false);
    assert_eq!(timing(&ctx), (0.2, true));
}

#[test]
fn pointing_at_a_key_shows_its_hint_by_the_next_frame() {
    let mut app = Loop::new(true);
    let key = app.question_mark();
    let gear = key + vec2(crate::studio::BAR_PIECE + 10.0, 0.0);
    let start = above(gear);
    let before = app.run(vec![], 0.05);
    let resting = app.run(vec![(0.1, Event::PointerMoved(start))], 2.0);
    // Nothing is said where the pointer starts: no tip was up a moment before it leaves (the
    // clock's figures aside, which follow the real time).
    let unpointed = before.last().map(|d| d.words.clone()).unwrap_or_default();
    let extra: Vec<&String> = resting
        .last()
        .map(|d| d.words.iter().filter(|w| !unpointed.contains(w) && !is_clock(w)).collect())
        .unwrap_or_default();
    assert!(extra.is_empty(), "nothing shows above the gear: {extra:?}");
    // From there onto the gear, at a mouse's pace, then resting there.
    let (moves, rest) = glide(start, gear, 4, 2.0, 0.008);
    let drawings = app.run(moves, rest + 2.0);
    let shown = first_shown(&drawings, &settings_hint(), 2.0);
    let report = said("Settings key", shown, rest, &drawings);
    eprintln!("{report}");
    assert!(shown.is_some_and(|at| at <= rest + NEXT_FRAME), "{report}");
    assert!(drawings.last().is_some_and(|d| d.words.contains(&settings_hint())), "and it stays: {report}");
    // Quick Help asked for drawings while the pointer moved, and asks for none once it has
    // stopped (the toolkit sees it still a tenth of a second after its last move).
    assert!(drawings.iter().any(|d| d.at <= rest + 0.15 && asked_by_quick_help(d)), "asked while moving: {report}");
    let later: Vec<f64> =
        drawings.iter().filter(|d| d.at > rest + 0.25 && asked_by_quick_help(d)).map(|d| d.at).collect();
    assert!(later.is_empty(), "asked for after the pointer stopped, at {later:?}: {report}");
}

#[test]
fn going_straight_from_one_hint_to_the_next_shows_the_next_within_two_frames() {
    // The toolkit shows one tip at a time in a layer: the gear's waits a drawing for the ? key's
    // to go, and its first drawing lays it out unseen. Two frames.
    let mut app = Loop::new(true);
    let key = app.question_mark();
    let gear = key + vec2(crate::studio::BAR_PIECE + 10.0, 0.0);
    // Resting on the ? key until its own hint shows (it shows on or off).
    app.run(vec![(0.1, Event::PointerMoved(key))], 2.0);
    let drawn = app.run(vec![], 2.1);
    assert!(drawn.iter().all(|d| d.words.iter().any(|w| w == on_hint())), "the ? key's hint shows first");
    // One move takes the pointer onto the gear, and it rests there.
    let rest = 2.2;
    let drawings = app.run(vec![(rest, Event::PointerMoved(gear))], rest + 2.0);
    let shown = first_shown(&drawings, &settings_hint(), rest);
    let report = said("Settings key after the ? key", shown, rest, &drawings);
    eprintln!("{report}");
    assert!(shown.is_some_and(|at| at <= rest + 2.0 * NEXT_FRAME), "{report}");
}

#[test]
fn switching_quick_help_on_is_drawn_at_once() {
    let mut app = Loop::new(false);
    let key = app.question_mark();
    app.run(vec![(0.1, Event::PointerMoved(key))], 1.0);
    // A click on ?, the pointer staying on it: Quick Help is on in the window's next drawing,
    // with no more help from the pointer. (The ? key's own hint stays down until the pointer
    // moves, as every control's does after a click.)
    let drawings = app.run(vec![(1.0, press(key, true)), (1.08, press(key, false))], 3.0);
    assert!(app.state.quick_help, "the click switched it on");
    let times: Vec<String> = drawings.iter().map(|d| format!("{:.3}", d.at)).collect();
    assert!(drawings.iter().any(|d| d.at > 1.08), "drawn again after the click: {times:?}");
    assert!(super::is_on(&app.ctx), "on in the window's drawing too: drawings at {times:?}");
}

#[test]
fn a_hint_shows_a_tenth_of_a_second_after_a_click_when_the_pointer_comes_at_once() {
    let mut app = Loop::new(true);
    let key = app.question_mark();
    let gear = key + vec2(crate::studio::BAR_PIECE + 10.0, 0.0);
    let start = above(gear);
    app.run(vec![(0.1, Event::PointerMoved(start))], 2.0);
    // A click on nothing (the bar above the keys), then straight onto the gear, there within a
    // tenth of a second, and resting there. The toolkit holds every tip back for a tenth of a
    // second after a click; then the gear's shows, with no more help from the pointer.
    let click = 2.05;
    let mut events = vec![(2.0, press(start, true)), (click, press(start, false))];
    let (moves, rest) = glide(start, gear, 3, 2.07, 0.008);
    events.extend(moves);
    let drawings = app.run(events, rest + 2.0);
    let shown = first_shown(&drawings, &settings_hint(), 2.0);
    let report = said("Settings key just after a click", shown, rest, &drawings);
    eprintln!("{report}");
    assert!(shown.is_some_and(|at| at <= click + 0.1 + 2.0 * NEXT_FRAME), "{report}");
}

/// The whole window at rest, nothing running and nothing on screen, asks for nothing but its
/// clock: whatever else is drawn in it that changes by itself asks only while it does. Looked at
/// as with the window hidden, where the clock waits for the next minute.
#[test]
fn a_window_at_rest_asks_for_nothing_before_the_full_minute() {
    let mut app = Loop::new(false);
    // Past every animation a start has.
    app.run(vec![], 5.0);
    app.state.window_hidden = true;
    // (The window's clock is the real one: again, should a minute turn while it is drawn.)
    for _ in 0..5 {
        app.next = Some(10.0);
        let before = crate::when::now().time();
        let drawings = app.run(vec![], 10.0);
        let after = crate::when::now().time();
        if (before.hour(), before.minute()) != (after.hour(), after.minute()) {
            continue;
        }
        let wait = app.next.expect("the clock asks") - 10.0;
        let least = crate::clock::until_next_minute(after).as_secs_f64();
        let most = crate::clock::until_next_minute(before).as_secs_f64();
        let causes: Vec<&String> = drawings.iter().flat_map(|d| &d.causes).collect();
        // (A frame, for a wait shorter than one is made one.)
        let frame = crate::FRAME.as_secs_f64();
        assert!(wait >= least - 0.001, "asks in {wait} s, {least} s before the minute: {causes:?}");
        assert!(wait <= most + frame, "asks in {wait} s, {most} s before the minute: {causes:?}");
        return;
    }
    panic!("a minute turned during each of five drawings");
}

#[test]
fn the_clock_says_what_it_shows_with_quick_help_on_and_nothing_with_it_off() {
    let line = t("quickhelp.topbar.clock", "The time of day on this computer.");
    for on in [true, false] {
        let mut app = Loop::new(on);
        let clock = app.top_bar("the top bar's clock", is_clock);
        let drawings = app.run(vec![(0.1, Event::PointerMoved(clock))], 2.0);
        let shown = first_shown(&drawings, line, 0.1);
        let report =
            said(if on { "The clock, Quick Help on" } else { "The clock, Quick Help off" }, shown, 0.1, &drawings);
        eprintln!("{report}");
        if on {
            assert!(shown.is_some_and(|at| at <= 0.1 + 2.0 * NEXT_FRAME), "{report}");
        } else {
            assert!(shown.is_none(), "{report}");
        }
    }
}
