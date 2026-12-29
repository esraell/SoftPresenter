//! The output thread. It owns the output's surface and its own painter, draws only when told
//! what to show, and never waits on the home window.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use sp_model::{Slide, Theme, Uuid};

use crate::capture_frames::{self, FramePixels};
use sp_ndi::NdiOutput;

mod debt;
mod decklink;
mod gpu_memory;
mod held;
pub(crate) mod next_picture;
mod slide_changes;
pub(crate) mod wake;
use crate::reports::drawing::NotShown;
#[cfg(target_os = "linux")]
mod planes;
use debt::{Debt, GIVEN_UP_AGAIN_AFTER, Pace, Why};
use held::{For, Happened, Held, Part, Totals};
use next_picture::{Next, NextPicture};
use sp_render::{
    Fonts, Layers, MovingPicture, Painter, Picture, Solid, SolidPass, build_layers, read_pixels,
    see_through_transition, target_texture, vello, wgpu,
};

// Window presents also follow the display's own pace. Use a frame interval when the
// only destination is offscreen (preview, NDI or DeckLink).
const LIVE_VALUE_FRAME: Duration = Duration::from_nanos(16_666_667);

/// How often a playing video is looked at for a new picture: more often than any video's
/// frame rate. Sooner where its next picture is due sooner (see [`look_again_for_video`]).
const VIDEO_POLL: Duration = Duration::from_millis(8);
/// How long after a video's next picture is due it is looked for, and the least time between two
/// looks.
const AFTER_DUE: Duration = Duration::from_millis(1);
/// After this many looks that found nothing though a picture was due, the player is late: it is
/// looked at every [`VIDEO_POLL`] again until it gives one.
const EMPTY_LOOKS: u8 = 2;

/// How long after `now` a playing video is looked at again: just after its next picture is `due`,
/// and within `most` whatever is due (a picture was found up to 8 ms after its time, a refresh
/// late on many displays). `empty` looks have found nothing since that time.
fn look_again_for_video(most: Duration, due: Option<Instant>, empty: u8, now: Instant) -> Duration {
    match due {
        Some(due) if empty < EMPTY_LOOKS => (due + AFTER_DUE).saturating_duration_since(now).clamp(AFTER_DUE, most),
        _ => most,
    }
}

/// Whether the screens' thread has been told of a capture input's new picture and hasn't taken
/// the message yet: no second one is sent meanwhile.
static INPUT_PICTURE_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// How often a video that has given no new picture for a second (paused, or ended and left on
/// screen) is looked at: a picture after it starts again is at most this late.
const VIDEO_IDLE_POLL: Duration = Duration::from_millis(50);

/// On Windows a wait with a time limit ends on a tick of the system's clock, 15.6 ms apart
/// unless the program asks for finer: a wait shorter than a tick (the looks at a playing video
/// and at NDI pictures on their way back from the GPU) needs the timer raised to end when it
/// should. Longer ones, and the rest until the next message, leave it as the system has it.
const FINE_TIMER_BELOW: Duration = Duration::from_millis(16);

/// Whether the wait the screens' thread is about to take, of at most `most` (`None`: until a
/// message comes), needs Windows' timer raised (see [`FINE_TIMER_BELOW`]).
fn wants_fine_timer(most: Option<Duration>) -> bool {
    most.is_some_and(|most| most < FINE_TIMER_BELOW)
}

/// The line for the log the first time Windows' timer is asked to be raised: whether it was,
/// and where the timer stood before (what the minutes before it were timed by).
fn fine_timer_words(raised: bool, before: Option<sp_winapi::TimerResolution>) -> String {
    let before = before.map_or_else(|| "not known".to_owned(), |timer| timer.words());
    if raised {
        format!(
            "Windows' timer is raised to 1 ms while the screens' thread waits less than {} ms at a time (a playing \
             video, NDI pictures on their way back from the GPU), and let go when it rests. Before: {before}.",
            FINE_TIMER_BELOW.as_millis()
        )
    } else {
        format!(
            "Windows would not raise its timer to 1 ms for the screens' thread's short waits; they may end up to a \
             tick late. The timer: {before}."
        )
    }
}

/// A video picture that takes this long to hand to the GPU says in the log where the time went.
const SLOW_VIDEO_COPY: Duration = Duration::from_millis(100);

/// The line for a video picture that was slow to hand to the GPU: how long it took in all,
/// `making` of it for a new texture, and the rest call by call (`sp_render::PlanesWork`), so a
/// call that waited for another thread's work in the graphics library is named.
fn slow_copy_words(copying: Duration, making: Duration, work: sp_render::PlanesWork) -> String {
    let ms = |time: Duration| format!("{:.1} ms", time.as_secs_f64() * 1000.0);
    let colours = work.colours + work.binding + work.recording + work.submit;
    format!(
        "A picture of the video took {} to hand to the GPU: {} making its texture, {} making the textures its \
         planes go into, {} handing over their bytes, {} asking for the colours ({} writing the colours' rows, {} \
         binding the textures, {} recording the pass, {} handing it to the GPU's queue)",
        ms(copying),
        ms(making),
        ms(work.textures),
        ms(work.bytes),
        ms(colours),
        ms(work.colours),
        ms(work.binding),
        ms(work.recording),
        ms(work.submit)
    )
}

/// While a Room box follows a main desk: the main's overlay as last sent, and the test pattern
/// the box's own show has, which the screens show over the main's picture (an admin's `test
/// bars`; the box's own pattern is switched off as the gate shuts, so a phone's isn't left there).
#[derive(Default)]
struct OverFollowed {
    main: Option<Overlay>,
    test_pattern: Option<crate::props::TestPattern>,
}

impl OverFollowed {
    /// The main's overlay as the screens get it: the box's own test pattern over it.
    fn shown(&self, main: &Overlay) -> Overlay {
        Overlay { test_pattern: self.test_pattern.or(main.test_pattern), ..main.clone() }
    }

    /// The main's overlay came: as the screens get it.
    fn main_came(&mut self, main: Overlay) -> Overlay {
        let shown = self.shown(&main);
        self.main = Some(main);
        shown
    }

    /// The box's own show's overlay, while it follows: the main's again for the screens, when the
    /// box's test pattern changed; `None` otherwise (the rest of it isn't shown).
    fn own(&mut self, own: &Overlay) -> Option<Overlay> {
        if own.test_pattern == self.test_pattern {
            return None;
        }
        self.test_pattern = own.test_pattern;
        self.main.as_ref().map(|main| self.shown(main))
    }
}

/// Everything the output needs to draw one picture. Immutable once sent.
#[derive(Clone)]
pub struct Frame {
    /// The picture behind the words, if any. For a video, a still from it, shown until its
    /// first picture comes.
    pub media: Option<Picture>,
    pub ndi_media: Option<String>,
    /// The video playing behind the words, where its pictures are taken from.
    pub video: Option<sp_video::Frames>,
    /// How the media fills the screen.
    pub media_fit: sp_model::ImageFit,
    /// A video in a box on the slide, by the file the box names, and where its pictures come
    /// from: each new one is shown in the box in place of its still.
    /// The videos in boxes on the slide, by their files, each with where its pictures come from.
    pub slide_video: Vec<(String, sp_video::Frames)>,
    /// The NDI sources the slide on screen, its layout and the stage layouts show: their
    /// receivers put each new picture where every drawing thread finds it, so the screens only
    /// look for news (`sp_render::ndi_activity`).
    pub ndi: Vec<String>,
    pub slide: Option<Arc<Slide>>,
    pub theme: Arc<Theme>,
    /// The theme version the screens are in (see `versions`): a screen whose theme has it draws
    /// the slide with that version's template. Only the slide: props, messages and the
    /// copyright line over it keep their own look.
    pub version: Option<Uuid>,
    /// When false the output is black whatever the slide is.
    pub enabled: bool,
    /// How a new slide goes on: its own transition, else its song's, else [`Frame::usual`]
    /// (`slide_transition`).
    pub transition: sp_model::Transition,
    /// How the media before gives way to this, when only the media changed.
    pub media_transition: sp_model::Transition,
    /// The transition set for everything: how whatever has none of its own goes on (a message,
    /// a prop or the copyright line over the same slide, an announcement).
    pub usual: sp_model::Transition,
    /// The slide after the one on screen, for stage screens.
    pub next: Option<Arc<Slide>>,
    /// The song on screen's title and the slide's group, for stage screens.
    pub about: crate::stage::About,
    /// How many of the slide's click builds have been set going.
    pub build_step: usize,
    /// They are all there, and nothing of them waits or moves ([`sp_engine::Show::build_finished`]).
    pub build_finished: bool,
    /// The slide's words are hidden (Hide the Words): the audience screens draw it without them
    /// ([`drawn_slide`]); the stage screens show `slide` as it is, words and all.
    pub words_hidden: bool,
    /// The end of a song's mark is due under this slide's words (`end_mark::due`), and may
    /// reach this far down the slide (`end_mark::floor`). It comes with the slide, in the same
    /// frame, so it goes on and off with the slide's own transition; only the audience screens
    /// draw it ([`drawn_slide`]).
    pub end_mark: Option<f32>,
    /// The slide on screen shows VoxLive's live captions (one of the VoxLive item's slides): an
    /// audience screen whose look leaves them out shows nothing on the slide layer meanwhile
    /// ([`slide_shown`]).
    pub voxlive: bool,
}

impl Frame {
    /// This frame with everything taken off it: no slide, no picture or video behind, no page,
    /// no NDI picture; the theme stays, so the screens show its background (or black). What the
    /// screens are left with when what was on them made their thread panic twice (see `run`).
    fn emptied(&self) -> Frame {
        Frame {
            media: None,
            ndi_media: None,
            video: None,
            slide_video: Vec::new(),
            ndi: Vec::new(),
            slide: None,
            next: None,
            build_step: 0,
            build_finished: false,
            end_mark: None,
            voxlive: false,
            ..self.clone()
        }
    }

    /// The frame the screens are sent while they wait for a page that has just gone on them to
    /// draw (VoxLive's captions, opened anew each time): the slide they showed (`held`, the
    /// frame last sent), with its pages, pictures and VoxLive's flag, so they go from it to the
    /// page as from one slide to another once it has drawn; but the screens switched on or off,
    /// the words hidden or shown, and the media, as they are now (`self`), so what the operator
    /// does meanwhile reaches the room at once.
    pub fn held_for_page(self, held: &Frame) -> Frame {
        Frame {
            media: self.media,
            ndi_media: self.ndi_media,
            video: self.video,
            media_fit: self.media_fit,
            enabled: self.enabled,
            media_transition: self.media_transition,
            usual: self.usual,
            words_hidden: self.words_hidden,
            ..held.clone()
        }
    }

    /// True while a video plays, as the media or in a box on the slide.
    fn plays_video(&self) -> bool {
        self.video.is_some() || self.ndi_media.is_some() || !self.slide_video.is_empty() || !self.ndi.is_empty()
    }
}

/// A slide that would go on an empty screen, with all that decides its picture, as the
/// [`Frame`] and the [`Overlay`] that show it will have it (`OutputMsg::PaintAhead`).
#[derive(Clone, Debug)]
pub struct Ahead {
    pub slide: Arc<Slide>,
    pub theme: Arc<Theme>,
    pub version: Option<Uuid>,
    pub about: crate::stage::About,
    pub end_mark: Option<f32>,
    /// The copyright line that goes on with it ([`Overlay::copyright`]).
    pub copyright: Option<String>,
}

/// How the screens go on to a new frame from the one they show.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GoingOn {
    /// Another slide (another version over the same slide counts, as do the screens switched on
    /// or off): it gives way by the look, and its builds start again once the look has played.
    new_slide: bool,
    /// The same slide, its words hidden or shown again, or the end of a song's mark put under
    /// them, taken off (Settings' switch, while the slide is up) or given another look by its
    /// theme (the mark's window, while the slide is up).
    words: bool,
    /// Another picture behind the words, or none.
    new_media: bool,
    /// How the picture before gives way to the new one.
    look: sp_model::Transition,
}

/// Whether two themes differ in the look of the end of a song's mark and in nothing else: the
/// words, the background and the layouts are the same, so only the mark is drawn anew. (By what
/// they hold, not by which copy they are: the app makes the themes' copies again at every
/// change.)
fn only_end_look_differs(was: &Theme, now: &Theme) -> bool {
    was.end_look != now.end_look && Theme { end_look: now.end_look, ..was.clone() } == *now
}

/// Whether two slides are the same but for which of their boxes are hidden.
fn only_hides(was: Option<&Slide>, now: Option<&Slide>) -> bool {
    let (Some(was), Some(now)) = (was, now) else { return false };
    let hidden = |slide: &Slide| slide.objects.iter().map(|object| object.hidden).collect::<Vec<_>>();
    if was.id != now.id || was.objects.len() != now.objects.len() || hidden(was) == hidden(now) {
        return false;
    }
    let mut as_now = was.clone();
    for (object, now) in as_now.objects.iter_mut().zip(&now.objects) {
        object.hidden = now.hidden;
    }
    as_now == *now
}

/// Whether other videos play in the slide's boxes than before.
fn box_videos_change(was: &Frame, now: &Frame) -> bool {
    let files = |frame: &Frame| frame.slide_video.iter().map(|(file, _)| file.clone()).collect::<Vec<_>>();
    files(was) != files(now)
}

/// How the screens go on from the frame they show (`was`) to a new one (`now`): a slide whose
/// words are only hidden or shown again is the same slide, so its builds stay where they are.
fn going_on(was: &Frame, now: &Frame) -> GoingOn {
    // A box of the slide hidden or shown is the same slide too: nothing else on it moves again.
    let hides = only_hides(was.slide.as_deref(), now.slide.as_deref());
    // Another version over the same slide gives way to it as another slide does.
    let new_slide = (was.slide.as_deref() != now.slide.as_deref() && !hides)
        || was.enabled != now.enabled
        || was.version != now.version;
    // The mark under the words given another look, and nothing else of the theme changed: only
    // the mark changes, so it dissolves as it does when it is switched on, and the slide's own
    // transition isn't played again.
    let mark_looks_new =
        was.end_mark.is_some() && now.end_mark.is_some() && only_end_look_differs(&was.theme, &now.theme);
    let words =
        !new_slide && (hides || was.words_hidden != now.words_hidden || was.end_mark != now.end_mark || mark_looks_new);
    // (A live source shown as a playing video, `Frames::Live`, has no still: it counts as the
    // NDI picture it stands for, so it comes and goes by the media's transition as that does.)
    let live = |frame: &Frame| frame.video.as_ref().filter(|video| video.is_live()).cloned();
    let new_media = was.ndi_media != now.ndi_media
        || match (live(was), live(now)) {
            (Some(was), Some(now)) => !was.same(&now),
            (None, None) => false,
            _ => true,
        }
        || match (&was.media, &now.media) {
            (Some(was), Some(now)) => !was.same(now),
            (None, None) => false,
            _ => true,
        };
    // The one place the way on is chosen: what has a transition of its own goes on by it, and
    // everything else by the one set for everything.
    let look = if words {
        words_look()
    } else if new_slide {
        // Another slide (a clear, a Bible passage, VoxLive's captions): its own, its song's, or
        // the one set.
        now.transition
    } else if new_media {
        // Only the media changed: it gives way by the media's own transition.
        now.media_transition
    } else {
        // The same slide and media: what is over them changed (a message, a prop, the copyright
        // line), which has no transition of its own, so the slide's own isn't played again.
        now.usual
    };
    GoingOn { new_slide, words, new_media, look }
}

/// How the words go, or come back (Hide the Words, Show Again), and the end of a song's mark
/// comes, goes or takes another look: they dissolve, in the usual time, whatever is set, so the
/// background behind them never moves. Kept so on purpose: whether these follow the transition
/// set too is the design session's call.
fn words_look() -> sp_model::Transition {
    sp_model::Transition::default()
}

/// An announcement with its linked text filled in, as a slide's is: the time, the date, a
/// timer's time, the stage message, its own label and notes. The song on screen's title, group
/// and next slide are not the announcement's, so those show nothing; nor does a box's own
/// placeholder (`[Clock]`, `[Timer]`).
pub(crate) fn filled_announcement(
    shown: Announcement,
    timers: &[crate::timers::Timer],
    live_values: Option<&crate::live_values::Snapshot>,
    stage_message: Option<&str>,
    clock: crate::clock::Reading,
) -> Announcement {
    let values = crate::links::Values { timers, live_values, stage_message, clock, ..crate::links::Values::default() };
    let has_layout_links = crate::links::layout_links(&shown.slide, &shown.theme);
    match crate::links::fill(&shown.slide, &values) {
        std::borrow::Cow::Borrowed(_) if !has_layout_links => shown,
        filled => {
            let mut filled = filled.into_owned();
            if has_layout_links {
                crate::links::fill_layout(&mut filled, &shown.theme, &values);
            }
            Announcement { slide: Arc::new(filled), ..shown }
        }
    }
}

/// Testing aid: `SOFTPRESENTER_TRACE_LIVE` also says on the standard error when a change of the
/// live values came to the screens' thread and when the drawing that shows it was handed to the
/// screens (on a display's planes: its commit made, shown at the display's next refresh), with
/// how many pictures were painted for it, for the windows, for NDI and DeckLink, and for the
/// preview (a key is made from its fill's picture, and painted for none).
fn trace_values() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("SOFTPRESENTER_TRACE_LIVE").is_some())
}

/// Whether a box of the slide's theme layout (not one of the slide's own) shows one of the live
/// values that changed.
fn layout_reads_values(slide: &Slide, theme: &Theme, next: Option<&Slide>, changed: &HashSet<String>) -> bool {
    theme.template_for(slide).is_some_and(|template| {
        template.objects.iter().any(|object| {
            crate::links::value_changes(object, next, changed) && !slide.objects.iter().any(|own| own.id == object.id)
        })
    })
}

/// True when linked text on the slide (`slide`, with `next` after it), a prop or the
/// Announcements layer shows the time or a timer, so the audience screens are drawn again each
/// second (see `Output::links_tick`).
fn audience_links_tick(
    slide: Option<&Slide>,
    next: Option<&Slide>,
    props: &[Slide],
    announcement: Option<&Slide>,
) -> bool {
    let ticks = |slide: &Slide| crate::links::ticks(slide, next);
    slide.is_some_and(ticks)
        || props.iter().any(ticks)
        || announcement.is_some_and(|shown| crate::links::ticks(shown, None))
}

/// How a new announcement goes on over what is there: by the transition set for everything,
/// as everything with none of its own does.
fn announcement_look(frame: &Frame) -> sp_model::Transition {
    frame.usual
}

/// The slide as an audience screen draws it, and the Program preview's picture of one: as far
/// as its builds have got (`clock`), in the theme version that is on (`version`) when `theme`
/// has one for it, with its linked text filled in, and while its words are hidden
/// (`words_hidden`), without them ([`Slide::words_hidden`]: laid out as ever, not drawn); with
/// the end of a song's mark under its words when that is due (`end_mark`: how far down it may
/// reach, see [`Slide::end_mark`]), which goes with the words while they are hidden and waits
/// for the slide's builds to have played. A
/// stage screen's picture is made from the slide as it is, words and all.
pub(crate) fn drawn_slide(
    slide: &Slide,
    theme: &Theme,
    version: Option<Uuid>,
    clock: sp_model::BuildClock,
    values: &crate::links::Values,
    words_hidden: bool,
    end_mark: Option<f32>,
) -> Arc<Slide> {
    let in_version = version.and_then(|version| theme.slide_in_version(slide, version));
    let of = in_version.as_ref().unwrap_or(slide);
    let (built, moving) = of.built(theme, clock);
    let filled = crate::links::fill(&built, values);
    let mut drawn = filled.into_owned();
    crate::links::fill_layout(&mut drawn, theme, values);
    drawn.words_hidden = words_hidden;
    // The mark comes once every build on the slide has played: after the last lines a click
    // brings, never over words still coming in.
    drawn.end_mark = end_mark.filter(|_| !words_hidden && !moving && builds_played(of, clock));
    Arc::new(drawn)
}

/// What of the slide on screen is all there, with nothing to wait for or to move, whatever the time: it was
/// gone back to or shown again, or Next came while something still waited.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct BuildsDone {
    /// What comes with the slide.
    with_slide: bool,
    /// What its last click set going.
    last_click: bool,
}

impl BuildsDone {
    fn all(done: bool) -> BuildsDone {
        BuildsDone { with_slide: done, last_click: done }
    }
}

/// Where a slide is in its builds, after so many clicks: `slide_on` is when it is fully on, which those
/// that come with it wait for, and `step_at` when the last click came.
fn clock_of(step: usize, slide_on: Instant, step_at: Instant, done: BuildsDone, now: Instant) -> sp_model::BuildClock {
    let settled = sp_model::BuildClock::settled(step);
    let since_on = now.checked_duration_since(slide_on).map(|since| since.as_secs_f32());
    sp_model::BuildClock {
        step,
        since_on: if done.with_slide { settled.since_on } else { since_on },
        since_step: if done.last_click { settled.since_step } else { now.duration_since(step_at).as_secs_f32() },
    }
}

/// A click came on a slide whose own builds wait `waits` at the most: they have all started by now. On a
/// computer that hasn't run for that long there is no such moment to count from (Windows counts from its
/// start): they are done.
fn started_by_a_click(slide_on: Instant, done: BuildsDone, waits: Duration, now: Instant) -> (Instant, BuildsDone) {
    match now.checked_sub(waits) {
        Some(started) => (slide_on.min(started), done),
        None => (slide_on, BuildsDone { with_slide: true, ..done }),
    }
}

/// Whether every build on a slide has been set going: each click it waits for has come, and
/// the slide is fully on, which is when the builds that start with it do. (Whether one is still
/// under way is `Slide::built`'s to say.)
fn builds_played(slide: &Slide, clock: sp_model::BuildClock) -> bool {
    clock.step >= slide.click_steps().len() && (clock.since_on.is_some() || !slide.starts_by_itself())
}

/// Whether an audience screen with this look shows the slide of `frame`: when it shows the
/// slides, unless the slide is VoxLive's captions and the screen leaves those out
/// ([`crate::screens::Look::voxlive`]), as if the slide layer were cleared on it alone. Its other
/// layers, and where the Announcements layer goes (which follows `look.slides` alone), are not
/// this.
pub(crate) fn slide_shown(look: &crate::screens::Look, frame: &Frame) -> bool {
    look.slides && (look.voxlive || !frame.voxlive)
}

/// The copyright line over the slide on an audience screen (and the Program preview's picture
/// of one), as a slide: it goes with the slide's words, so there is none on a screen that leaves
/// the slide out (`slides`), nor while the words are hidden. The stage screens show the line
/// as `Overlay::copyright` has it.
pub(crate) fn copyright_shown(copyright: Option<&str>, slides: bool, words_hidden: bool) -> Option<Slide> {
    copyright.filter(|_| slides && !words_hidden).map(crate::props::copyright_slide)
}

/// What is shown over the slides, and the timers that linked text can read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    /// The message's words, tokens and all (they are filled in as it is drawn), and its look.
    pub message: Option<(String, crate::messages::Look)>,
    pub stage_message: Option<String>,
    pub timers: Vec<crate::timers::Timer>,
    pub live_values: crate::live_values::Shown,
    pub clock_12: bool,
    /// The props on screen, in the order they were put on.
    pub props: Vec<Slide>,
    /// The copyright line of the song on screen, when it is to be shown.
    pub copyright: Option<String>,
    /// A test pattern shown on the audience screens in place of everything else.
    pub test_pattern: Option<crate::props::TestPattern>,
}

impl Overlay {
    /// This with what a take-off takes off gone (see `Restarts`): the message, the props and the
    /// copyright line. The timers, the stage message and a test pattern stay: no layer the
    /// window then clears covers them, the stage screens read the first two for their own
    /// words, and the window sends its overlay again only when it has changed, so a countdown
    /// and a note for the stage taken with the rest would be gone from the stage for good.
    fn emptied(self) -> Overlay {
        Overlay { message: None, props: Vec::new(), copyright: None, ..self }
    }

    pub(crate) fn clears_props_from(&self, previous: &Self) -> bool {
        previous.props.iter().any(|prop| !self.props.iter().any(|live| live.id == prop.id))
    }

    /// The audience overlay for a frame. A linked timer is filled in only as part of the
    /// prop that shows it.
    pub(crate) fn audience_layer(
        &self,
        look: &crate::screens::Look,
        values: &crate::links::Values,
        slide_shown: bool,
        words_hidden: bool,
    ) -> Option<Slide> {
        let message = self.message.as_ref().filter(|_| look.messages).and_then(|(text, look)| {
            let into_day = crate::timers::seconds_into_day();
            let words = crate::messages::fill_in(text, &self.timers, Instant::now(), into_day, values.clock);
            crate::messages::filled_slide(&words, *look)
        });
        let mut under: Vec<Slide> = if look.props {
            self.props.iter().map(|prop| crate::links::fill(prop, values).into_owned()).collect()
        } else {
            Vec::new()
        };
        under.extend(copyright_shown(self.copyright.as_deref(), slide_shown, words_hidden));
        let mut over = crate::props::overlay(&under, message.as_ref())?;
        if !look.voxlive {
            over.objects.retain(|object| !crate::is_voxlive_box(object));
        }
        Some(over)
    }
}

/// The Backdrop as the screens draw it: its picture, read already (the screens' thread never
/// reads a file), and how it fills the screen. Not part of a [`Frame`]: nothing that is put on
/// screen or cleared touches it, and it is no layer (see `backdrop.rs`).
#[derive(Clone)]
pub struct Backdrop {
    pub picture: Picture,
    pub fit: sp_model::ImageFit,
}

impl Backdrop {
    fn same_as(&self, other: &Backdrop) -> bool {
        self.fit == other.fit && self.picture.same_as(&other.picture)
    }
}

/// The display a screen's window is on, kept up to date by the operator's window's thread for
/// the window's own, which paces its pictures to it.
#[derive(Clone, Default)]
pub struct OnDisplay(Arc<Mutex<Option<winit::monitor::MonitorHandle>>>);

impl OnDisplay {
    /// Notes the display the window is on now. One that isn't known leaves the last.
    pub fn note(&self, window: &winit::window::Window) -> Option<winit::monitor::MonitorHandle> {
        let now = window.current_monitor();
        if now.is_some() {
            self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone_from(&now);
        }
        now
    }

    fn now(&self) -> Option<winit::monitor::MonitorHandle> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

pub enum OutputMsg {
    Show(Frame),
    /// The latest displayed text of all live values.
    LiveValues(crate::live_values::Shown),
    /// A window to draw a screen in. The thread takes ownership of its surface. The screen's
    /// name is for the log.
    AddSurface {
        id: Uuid,
        name: String,
        /// The graphics adapter the app draws with, of which a surface's present modes are
        /// asked when a window changes size (see `Output::resize`).
        adapter: wgpu::Adapter,
        surface: wgpu::Surface<'static>,
        /// The window, asked how often the display it is on refreshes (see `next_picture`).
        window: std::sync::Weak<winit::window::Window>,
        /// The display the window is on, as the operator's window's thread last found it.
        on: OnDisplay,
        format: wgpu::TextureFormat,
        w: u32,
        h: u32,
    },
    /// A display to show a screen on through its own planes, where there is no window system.
    /// The thread takes ownership of it. The screen's name is for the log.
    #[cfg(target_os = "linux")]
    AddPlanes {
        id: Uuid,
        name: String,
        screen: Box<sp_kms::Screen>,
    },
    /// A screen's window changed size, in pixels.
    Resized(Uuid, u32, u32),
    /// The textures the live preview is drawn into, for the window to show while a video plays.
    PreviewTargets(Vec<wgpu::Texture>),
    /// Draw the current frame again, at once (a fade under way ends): something the screens
    /// show has changed, or a window asked to be redrawn.
    Redraw,
    /// A screen's window was uncovered: a picture it was given while covered may not have
    /// reached it. Drawn as `Output::uncovered` says, which never cuts a fade short.
    Uncovered,
    /// A picture or a font the screens didn't have yet has been read, on the reader's own thread
    /// (`sp_render::draw_kept_only`): what was drawn without it is drawn again with it, as
    /// `Output::picture_read` says, which never cuts a fade short.
    PictureRead,
    /// A capture input's new picture has come (`sp_render::on_taken_picture`): looked for now.
    InputPicture,
    /// A video is opening for the Media layer and has given no picture yet (true), or is no
    /// longer waited for (false). The frames sent meanwhile do not hold it (the screens keep
    /// what they showed until its first picture comes), so nothing else tells the screens'
    /// thread of it. Nothing is drawn for this: see `Output::paint_next_ahead`.
    VideoOpening(bool),
    /// With nothing on screen: the slide Next would put there, or none. Never part of a
    /// [`Frame`], so that no screen, source or room is sent it: it is only painted ahead, where
    /// slides are painted on a thread of their own (`Output::paint_next_ahead`).
    PaintAhead(Option<Box<Ahead>>),
    /// Send a screen over NDI under this name, at this many pictures a second, or stop with
    /// `None`. Sent again with another name or rate, the source starts again with them.
    SetNdi {
        id: Uuid,
        name: Option<String>,
        rate: sp_ndi::Rate,
    },
    /// The screens whose NDI sources send no sound (switched off for them); every other NDI
    /// source sends what the app plays beside its pictures.
    NdiSilent(Vec<Uuid>),
    /// An NDI source has found that its count of receivers changed: the first receivers want a
    /// picture drawn for them, and a source the last one left is drawn for no longer. Sent by
    /// the sources' own threads.
    NdiReceivers,
    /// Play a screen out of a DeckLink card, or stop with `None`. Sent again with other
    /// settings, the output changes (see `output/decklink.rs`).
    SetDeckLink {
        id: Uuid,
        wanted: Option<sp_decklink::Wanted>,
    },
    /// Stop drawing in a screen's window.
    RemoveSurface(Uuid),
    /// What the Announcements layer shows now, or nothing.
    Announcement(Option<Announcement>),
    /// What is shown over the slides.
    Overlay(Overlay),
    /// How each audience screen that has a look of its own shows the show.
    Looks(Vec<(Uuid, crate::screens::Look)>),
    /// How each screen of another shape than the slides shows them (`Placings`). It changes at
    /// once, as a screen's look does.
    Placings(Placings),
    /// The screens that show the wall test picture (`wall_test`), none when it is off. It comes
    /// and goes at once.
    WallTest(Vec<crate::wall_test::Tested>),
    /// The Backdrop: the one picture that stands where the audience screens would be black
    /// (`crate::screens::shows_backdrop` says on which), or `None` for black. It changes at
    /// once, as a screen's look does.
    Backdrop(Option<Backdrop>),
    /// The waiting screen an audience screen shows while nothing is on the screens (see
    /// `room_screen.rs`), or `None` for none: only a copy that runs its screens only is ever
    /// sent one. It changes at once, as the Backdrop does.
    Waiting(Option<Arc<sp_render::Waiting>>),
    /// The audience screens drawn with a theme of their own, and the theme.
    Themes(Vec<(Uuid, Arc<Theme>)>),
    /// Which screens are stage screens and the layout each is drawn with, and whether stage
    /// screens are on.
    Stage {
        screens: Vec<(Uuid, Arc<Theme>)>,
        on: bool,
    },
    /// Show each screen's own name on it, so the operator can tell them apart; an empty list
    /// goes back to the show.
    Identify(Vec<(Uuid, String, sp_model::Rgba)>),
    /// The screens switched off that go on sending (on NDI or a DeckLink output): each is drawn
    /// as every screen of its kind is while that kind is switched off, black (clear, for a
    /// see-through one), with no sound, so a stream or switcher keeps it as a source.
    Dark(Vec<Uuid>),
    /// The operator's live preview looks at one screen, drawn as that screen draws it (an
    /// audience screen with its own theme and layers; a stage screen with its layout, the time
    /// and its pictures of other screens, as the people on stage see it), or with `None` at
    /// what the room sees. Only the preview is drawn again. A stage screen's picture is drawn
    /// beside the audience's (see [`LivePreview`]), and only while the window shows the
    /// preview: the window asks for the same stage screen again when it shows it again.
    PreviewScreen(Option<Uuid>),
    /// How a screen's window is to draw its X now (see `close_button`), or `None` for no X. Only
    /// that window is shown again, with the picture it has: nothing is painted, and nothing
    /// else (NDI, a key, a stage screen, the preview) ever has the X.
    CloseButton {
        id: Uuid,
        drawn: Option<crate::close_button::Drawn>,
    },
    /// Said by a window's own thread: its next picture, which the screens' thread had stopped
    /// waiting for, has come (see `output/next_picture.rs`). The window is then shown the
    /// picture it is owed.
    NextPictureCame,
    /// Said by the slide painter's thread, where slides are painted on the processor (a
    /// Raspberry Pi): a picture asked for ahead is finished (`Painter::prepare`). A drawing
    /// that was put off for it is made now (`Output::draw_owed`).
    Painted,
    /// The graphics device is lost (see `crate::graphics_lost`): everything made with it is let
    /// go, the word is given, and nothing is drawn until [`OutputMsg::NewDevice`] comes.
    DeviceLost(Sender<()>),
    NewDevice(NewDevice),
    Shutdown,
}

/// A graphics device to go on with after one was lost. The window sends each screen's window
/// again after it, with a surface made for it.
pub struct NewDevice {
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// What was on the screens is taken off: they lose the device again and again with it.
    take_off: bool,
    hand_off: HandOff,
    /// Told whether the screens can draw with it.
    draws: Sender<bool>,
}

/// What an NDI output is doing, for the operator.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum NdiStatus {
    #[default]
    Off,
    /// On the network under this name, with this many receivers connected when NDI can count
    /// them. It sends only while there are some.
    On(String, Option<u32>),
    /// Asked for, but it could not start; the reason in plain words.
    Failed(String),
}

impl NdiStatus {
    /// What a source that is on says of itself in the Screens window and to `sp screens`. The
    /// number is NDI's own: its monitor app, for one, counts as two receivers. Kept short: the
    /// Screens window shows it on one line inside a small picture of the screen. In the window's
    /// language (`sp` puts it back into English); for the operator's thread only.
    pub fn sending_in_words(name: &str, receivers: Option<u32>) -> String {
        use crate::i18n::{tf, tn};
        let (w, h) = NDI_SIZE;
        match receivers {
            None => tf(
                "screens.status.ndi_sending",
                "Sending as \"{name}\" at {w} x {h}",
                &[("name", name), ("w", &w.to_string()), ("h", &h.to_string())],
            ),
            Some(0) => {
                tf("screens.status.ndi_unwatched", "On NDI as \"{name}\"; nobody is watching", &[("name", name)])
            }
            Some(count) => tn(
                "screens.status.ndi_receivers",
                u64::from(count),
                "Sending as \"{name}\" to {n} receiver",
                "Sending as \"{name}\" to {n} receivers",
                &[("name", name)],
            ),
        }
    }
}

/// An NDI picture being copied back from the GPU: the sources it is for, its place, the buffer it is
/// copied into (each row padded as the GPU requires), and whether the copy has come back (and
/// worked).
struct NdiReadback {
    ids: Vec<Uuid>,
    /// Those of `ids` that send its key (see `NdiGroup`); the rest send it as `sent` says.
    keys: Vec<Uuid>,
    sent: sp_ndi::Sent,
    /// Which picture of its drawing it is, from nought.
    place: usize,
    buffer: wgpu::Buffer,
    padded_row: usize,
    done: Arc<Mutex<Option<bool>>>,
    /// When the copy was asked for (after the drawing it copies), for the NDI sources'
    /// per-minute line: how long it took to come back.
    asked: Instant,
}

/// How long an NDI picture copied back from the GPU is waited for with nothing said of it,
/// before it is looked for in its buffer: sent if it is there, and waited for on if it is not
/// (`after_unanswered`). While one is waited for, no newer picture is drawn for NDI or
/// DeckLink, so a copy done but never said to be held both still until the app was started
/// again.
///
/// One comes back in 9 ms on an M4 Pro Mac, and the slowest in a Sunday's 131 minutes took 27 ms.
/// A computer drawing in software takes up to a second and a half over one drawing of the
/// operator's window, and a copy handed to the GPU behind that waits for it: given up sooner,
/// a slow computer's pictures would count as lost when they were only late. Two seconds is
/// past that, and short enough that pictures standing still are moving again before anyone
/// has gone looking for why. The one way an answer is known to go missing (see
/// `readback_unanswered`) is found at once, and never waits this long.
const READBACK_GIVEN_UP_AFTER: Duration = Duration::from_secs(2);

/// How often at most the log says that a copy back from the GPU was no longer waited for.
const UNANSWERED_SAID_EVERY: Duration = Duration::from_secs(1);

/// Why an NDI picture's copy back from the GPU is no longer waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unanswered {
    /// Its answer was let go without being given, so none can come. The graphics library does
    /// that (wgpu-core 30.0.2, `Device::configure_surface`): setting a window's surface up
    /// waits for the GPU, which finishes the copies asked for and takes their answers to give;
    /// if another thread handed the GPU work meanwhile the set-up fails ("Failed to wait for
    /// GPU to come idle") and the answers it took are dropped, not given. The copy itself is
    /// done, and in its buffer. A window resized while a video played over NDI met it.
    Dropped,
    /// Nothing was said of it within `READBACK_GIVEN_UP_AFTER`.
    TooLong,
}

/// Whether to stop waiting for the answer to a copy back from the GPU that has said nothing
/// yet, and why. `coming` is whether anything still holds the answer to give (looked at
/// before the answer itself, so one given between the two looks is never taken for one that
/// went unsaid); `waited` is how long ago the copy was asked for.
fn readback_unanswered(coming: bool, waited: Duration) -> Option<Unanswered> {
    if !coming {
        Some(Unanswered::Dropped)
    } else if waited >= READBACK_GIVEN_UP_AFTER {
        Some(Unanswered::TooLong)
    } else {
        None
    }
}

/// What becomes of a copy back from the GPU whose answer is no longer waited for, by why and
/// by whether the picture is in its buffer all the same (`there`): handed over as one that came
/// back (`Some(true)`), counted lost (`Some(false)`), or waited for on (`None`). One whose answer
/// was dropped and isn't there can never come. One nothing was said of for two seconds that
/// isn't there is still being copied, by a GPU only slow with it: given up, every copy would be
/// given up the same way on a computer that slow, and NDI would never show a new picture.
fn after_unanswered(why: Unanswered, there: bool) -> Option<bool> {
    match (why, there) {
        (_, true) => Some(true),
        (Unanswered::Dropped, false) => Some(false),
        (Unanswered::TooLong, false) => None,
    }
}

/// The log's line for a copy back from the GPU whose answer was no longer waited for: why, how
/// long after it was asked for, whether the picture was in its buffer after all (`there`), and
/// how many more went the same way since the line was last written.
fn unanswered_words(why: Unanswered, waited: Duration, there: bool, more: u32) -> String {
    let ms = waited.as_millis();
    let what = match why {
        Unanswered::Dropped => format!("The answer to an NDI picture's copy back from the GPU was dropped, {ms} ms on"),
        Unanswered::TooLong => format!("Nothing was said of an NDI picture's copy back from the GPU in {ms} ms"),
    };
    let then = match after_unanswered(why, there) {
        Some(true) => "the picture was there, and was sent",
        Some(false) => "the picture was not there: given up, and drawn again",
        None => "the picture was not there yet: still waited for",
    };
    let again = if more > 0 { format!(" ({more} more since the last such line)") } else { String::new() };
    format!("{what}; {then}{again}")
}

/// How soon the idle output thread looks at the GPU again while it still holds memory the
/// painter gave back.
const GPU_LOOK_AGAIN: Duration = Duration::from_millis(20);

/// How long the thread waits after a drawing in which a picture could not be painted and
/// nothing was shown in any window. Showing a picture waits for the screen's next refresh,
/// which is what paces a fade, a build or scrolling words; without it they would spin. About
/// one refresh of a 60 Hz screen.
const UNDRAWN_PAUSE: Duration = Duration::from_millis(16);

/// How long a window's X that couldn't be shown (the window wasn't given its next picture in
/// time, say) waits before it is shown again, and how many times it is tried: an X left behind
/// would stay on the room's screen until the next slide. (After those the window's [`Debt`] has it
/// tried now and then: a window refused its X owes its picture, and is shown both.)
const CLOSE_AGAIN_AFTER: Duration = Duration::from_millis(100);
const CLOSE_TRIES: u8 = 5;

/// Why a screen is not showing what it was last asked to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Undrawn {
    /// The GPU did not work the picture out in time, every time it was tried. The screen shows
    /// whatever it last drew: the picture before, or a step of the fade towards this one.
    NotInTime = 1,
    /// The renderer could not draw it, for a reason the log has.
    Failed = 2,
    /// There is too much to draw (on a slide, or in a stage layout).
    TooMuch = 3,
}

impl Undrawn {
    fn from_code(code: u8) -> Option<Undrawn> {
        [Undrawn::NotInTime, Undrawn::Failed, Undrawn::TooMuch].into_iter().find(|undrawn| *undrawn as u8 == code)
    }

    /// What to tell the operator, by the Program preview. True of an audience screen, a stage
    /// screen, an NDI picture and the preview itself, and of a fade that stopped part-way.
    pub fn in_words(self) -> &'static str {
        match self {
            Undrawn::NotInTime => "A screen could not draw this in time, and is not showing it. It will try again.",
            Undrawn::Failed => "A screen could not draw this, and is not showing it.",
            Undrawn::TooMuch => "There is too much here for a screen to draw. It is not showing it.",
        }
    }
}

/// What became of the pictures painted in one drawing of the screens: any drawing, of every
/// screen, a step of a fade, or the stage screens at the start of a second. One drawing paints
/// many pictures, each of which may wait for the GPU: this is what keeps a GPU that is stuck from
/// holding the thread once for each of them. What each screen owes after it is its own
/// ([`Debt`]).
#[derive(Debug, Default)]
struct Round {
    /// True once the GPU has been too slow with a picture of this drawing: the pictures after
    /// it are not asked for.
    slow: bool,
    /// The same for a picture of the operator's preview, which says nothing of the screens':
    /// the preview's after it are not asked for ([`Output::too_slow`]).
    preview_slow: bool,
    /// True when any picture of this drawing was not painted, or not taken by its display.
    failed: bool,
    /// True when a picture of this drawing was shown in a window.
    presented: bool,
}

impl Round {
    /// A drawing begins.
    fn begin(&mut self) {
        *self = Round::default();
    }

    /// Notes how painting one picture went.
    fn note(&mut self, painted: &Result<(), sp_render::PaintError>) {
        if let Err(error) = painted {
            self.failed = true;
            self.slow |= error.worth_trying_again();
        }
    }
}

/// The worst of what the things drawn are not showing, for telling the operator.
fn worst_undrawn(told: impl IntoIterator<Item = Option<Undrawn>>) -> Option<Undrawn> {
    told.into_iter().flatten().max()
}

/// Testing aid: SOFTPRESENTER_GPU_TOO_SLOW=N (or N@S) has the output's painter give up the next
/// N pictures it has to wait for the GPU for (starting S seconds after the start), as it does
/// when the GPU is too slow; pictures it has drawn before and need not wait for are still
/// drawn.
#[derive(Debug, PartialEq)]
struct PretendSlow {
    left: u32,
    after: Duration,
}

impl PretendSlow {
    /// What the switch asks for; `None` for anything that is not a count, or a count and a
    /// number of seconds from nought up.
    fn parse(asked: &str) -> Option<PretendSlow> {
        let (count, after) = asked.split_once('@').unwrap_or((asked, "0"));
        let after = Duration::try_from_secs_f32(after.trim().parse().ok()?).ok()?;
        Some(PretendSlow { left: count.trim().parse().ok()?, after })
    }
}

/// Testing aid: SOFTPRESENTER_PREVIEW_BUSY=<ms>@<seconds> has the graphics count as busy with
/// the live preview's pictures for that long, from that many seconds after the start. Gives the
/// two times after the start.
fn pretend_preview_busy(asked: &str) -> Option<(Duration, Duration)> {
    let (ms, after) = asked.split_once('@')?;
    let after = Duration::try_from_secs_f32(after.trim().parse().ok()?).ok()?;
    Some((after, after + Duration::from_millis(ms.trim().parse().ok()?)))
}

/// A picture of the live preview the graphics had no room for this long is said in the log.
const PREVIEW_LATE: Duration = Duration::from_millis(250);

/// Testing aid: SOFTPRESENTER_OUTPUT_PANIC=PLACE, PLACE:TIMES or either with @SLIDES (several
/// with `;` between) makes the screens' thread panic at a place in its work, as a fault nobody
/// has found yet would: `draw` (as a drawing of every screen begins), `fade` (as a step of a
/// fade begins), `fade-cache` (as the fade's first pictures are cached), `ndi` (as the pictures
/// for NDI and DeckLink are about to be drawn), `ahead` (as the picture is built of a slide painted
/// ahead for an empty screen), `present`
/// (with a window's next picture in hand, before it is shown), `readback` (with copies for NDI
/// and DeckLink on their way back from the GPU), `shutdown` (as the thread is told the app is
/// closing) or `restart` (as it starts over after a panic; `slow-restart` makes starting over
/// take three seconds longer instead); once, or the next TIMES times it
/// comes there; from the start, or only once that many new slides have been put on screen, so
/// a test chooses the moment by the slide it shows. See `run` for what must come of each.
#[derive(Debug, PartialEq, Eq)]
struct PretendPanic {
    place: PanicPlace,
    left: u32,
    /// How many new slides are still to come before it acts.
    slides: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanicPlace {
    Draw,
    Fade,
    FadeCache,
    Ndi,
    Ahead,
    Present,
    Readback,
    Shutdown,
    Restart,
    /// Not a panic: starting over takes three seconds longer, so a test can ask for something
    /// meanwhile.
    SlowRestart,
}

impl PretendPanic {
    /// What the switch asks for, each place it names; nothing if any part of it is anything
    /// else.
    fn parse_all(asked: &str) -> Vec<PretendPanic> {
        asked.split(';').map(PretendPanic::parse).collect::<Option<Vec<_>>>().unwrap_or_default()
    }

    /// One place of the switch; `None` for anything else.
    fn parse(asked: &str) -> Option<PretendPanic> {
        let (what, slides) = asked.split_once('@').unwrap_or((asked, "0"));
        let (place, times) = what.split_once(':').unwrap_or((what, "1"));
        let place = match place.trim() {
            "draw" => PanicPlace::Draw,
            "fade" => PanicPlace::Fade,
            "fade-cache" => PanicPlace::FadeCache,
            "ndi" => PanicPlace::Ndi,
            "ahead" => PanicPlace::Ahead,
            "present" => PanicPlace::Present,
            "readback" => PanicPlace::Readback,
            "shutdown" => PanicPlace::Shutdown,
            "restart" => PanicPlace::Restart,
            "slow-restart" => PanicPlace::SlowRestart,
            _ => return None,
        };
        let left = times.trim().parse().ok().filter(|times| *times > 0)?;
        Some(PretendPanic { place, left, slides: slides.trim().parse().ok()? })
    }

    /// A new slide was put on screen.
    fn new_slide(&mut self) {
        self.slides = self.slides.saturating_sub(1);
    }

    /// Whether the thread, come to this place, is to panic now.
    fn takes(&mut self, place: PanicPlace) -> bool {
        let takes = place == self.place && self.slides == 0 && self.left > 0;
        if takes {
            self.left -= 1;
        }
        takes
    }
}

/// Testing aid: SOFTPRESENTER_OUTPUT_ROOM=LINES keeps the output painter's working memory at
/// room for that many lines and segments whatever is drawn, so that a slide with more on it
/// is too heavy for the screens to draw (a few lines of large text make tens of thousands).
/// `None` for anything but a number from one to eight million, which is as much as fits in
/// what one picture may take.
fn output_room(asked: &str) -> Option<vello::ScratchSizes> {
    let lines = asked.trim().parse::<u32>().ok().filter(|lines| (1..=8_000_000).contains(lines))?;
    Some(vello::ScratchSizes { lines, seg_counts: lines, segments: lines, ..vello::ScratchSizes::RESTING })
}

/// The size of the picture sent over NDI, whatever size any window is.
pub(crate) const NDI_SIZE: (u32, u32) = (1920, 1080);

/// How the NDI pictures asked for now may differ from the ones last asked for. It decides
/// which sources nobody is watching are told that the picture they last sent is out of date
/// (see `Output::send_ndi`). In order: a later one covers the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum NdiChange {
    /// Not at all: they are drawn only because receivers came or went, or for a new source.
    Nothing,
    /// The stage screens' may: they are drawn again for the time, at the start of a second.
    Stage,
    /// Any of them may.
    Any,
}

impl NdiChange {
    /// Whether a source's picture may differ; `stage` says the source is a stage screen.
    fn touches(self, stage: bool) -> bool {
        match self {
            NdiChange::Nothing => false,
            NdiChange::Stage => stage,
            NdiChange::Any => true,
        }
    }

    /// With a drawing that was put off while a picture was on its way back from the GPU: as
    /// different from the last as the more different of the two. The one put off is not
    /// forgotten when the next is drawn, or not drawn, in its place.
    fn with(self, put_off: Option<NdiChange>) -> NdiChange {
        put_off.map_or(self, |before| before.max(self))
    }
}

/// Which screens a drawing draws: all of them, or only those something changes by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which<'a> {
    /// Every screen: anything may have changed.
    All,
    /// Those whose picture moves: a playing video's new picture, or a step of a fade.
    Moving,
    /// Those, and the stage screens for the time on them, at the start of a second.
    MovingAndStage,
    /// The stage screens alone, for the time on them.
    Stage,
    /// Just these screens and previews: those showing a live value whose words changed, or those
    /// that owe their picture (`Output::pay_debts`).
    Only { screens: &'a HashSet<Uuid>, audience: bool, stage: bool },
}

impl Which<'_> {
    /// Whether the drawing draws a screen; `moving` says its picture moves, `stage` that it is
    /// a stage screen.
    fn takes(self, moving: bool, stage: bool) -> bool {
        match self {
            Which::All => true,
            Which::Moving => moving,
            Which::MovingAndStage => moving || stage,
            Which::Stage => stage,
            Which::Only { .. } => false,
        }
    }

    fn takes_screen(self, id: Uuid, moving: bool, stage: bool) -> bool {
        match self {
            Which::Only { screens, .. } => screens.contains(&id),
            _ => self.takes(moving, stage),
        }
    }

    /// Whether the drawing draws every one of these stage screens whatever they show, so that all
    /// of them have the time it is made at.
    fn takes_stages(self, mut stages: impl Iterator<Item = Uuid>) -> bool {
        stages.all(|id| self.takes_screen(id, false, true))
    }
}

/// A drawing as [`Owed`] keeps it: [`Which`], with the screens of a drawing of just some its
/// own.
#[derive(Clone, Debug, PartialEq, Eq)]
enum OwedWhich {
    Of(Which<'static>),
    Only { screens: HashSet<Uuid>, audience: bool, stage: bool },
}

impl OwedWhich {
    fn of(which: Which<'_>) -> OwedWhich {
        match which {
            Which::All => OwedWhich::Of(Which::All),
            Which::Moving => OwedWhich::Of(Which::Moving),
            Which::MovingAndStage => OwedWhich::Of(Which::MovingAndStage),
            Which::Stage => OwedWhich::Of(Which::Stage),
            Which::Only { screens, audience, stage } => OwedWhich::Only { screens: screens.clone(), audience, stage },
        }
    }

    fn which(&self) -> Which<'_> {
        match self {
            OwedWhich::Of(which) => *which,
            OwedWhich::Only { screens, audience, stage } => Which::Only { screens, audience: *audience, stage: *stage },
        }
    }

    /// The drawing that draws what this one and `other` do: two of just some screens draw the
    /// screens of both; one of just some with any other draws every screen.
    fn with(self, other: OwedWhich) -> OwedWhich {
        match (self, other) {
            (OwedWhich::Of(one), OwedWhich::Of(other)) => OwedWhich::Of(one.with(other)),
            (
                OwedWhich::Only { mut screens, audience, stage },
                OwedWhich::Only { screens: more, audience: and_audience, stage: and_stage },
            ) => {
                screens.extend(more);
                OwedWhich::Only { screens, audience: audience || and_audience, stage: stage || and_stage }
            }
            _ => OwedWhich::Of(Which::All),
        }
    }
}

impl Which<'static> {
    /// The drawing that draws what this one and `other` do.
    fn with(self, other: Which<'static>) -> Which<'static> {
        match (self, other) {
            (Which::All, _) | (_, Which::All) => Which::All,
            // (Those of just some screens are joined as `OwedWhich`.)
            (Which::Only { .. }, _) | (_, Which::Only { .. }) => Which::All,
            (one, other) if one == other => one,
            _ => Which::MovingAndStage,
        }
    }
}

/// A drawing of the screens put off until the pictures it paints are finished, where slides
/// are painted on the processor on a thread of their own (`Output::due_now`).
#[derive(Clone)]
struct Owed {
    new_picture: bool,
    which: OwedWhich,
    /// What `Output::drawing_picture_changes` was when it was asked for.
    picture_changes: bool,
    /// When the first drawing it stands for was asked for.
    since: Instant,
}

/// The longest a drawing is put off for pictures being painted on the slide painter's thread
/// (a 1080p slide takes a Raspberry Pi 5 about 65 ms): after that it is drawn anyway, painted
/// on the screens' thread as it would be without that thread.
const OWED_MOST: Duration = Duration::from_millis(1000);

/// A picture a drawing paints: its scene, its size, and whether on clear.
struct Wanted {
    scene: vello::Scene,
    w: u32,
    h: u32,
    see_through: bool,
}

/// What a playing video's new picture has drawn. `steady` says nothing else moves (no fade, no
/// build, nothing scrolling); `second` that a second has begun with something on the screens
/// showing the time; `audience` that an audience screen shows it (a message or linked text with
/// the time or a timer), not only the stage screens.
fn video_drawing(steady: bool, second: bool, audience: bool) -> Which<'static> {
    match (steady, second) {
        (false, _) => Which::All,
        (true, false) => Which::Moving,
        (true, true) if audience => Which::All,
        (true, true) => Which::MovingAndStage,
    }
}

/// Whether a drawing of the screens draws the operator's live preview again: a drawing of
/// every screen does; one for a video's new picture when the screen the preview looks at shows
/// the video (`shows_video`); and one that draws the stage screens for the time on them when
/// the preview looks at a stage screen (`stage`), which shows the time as they do.
fn preview_follows(which: Which<'_>, shows_video: bool, stage: bool) -> bool {
    which == Which::All || which.takes(shows_video, stage)
}

/// Which of the live preview's two pictures a drawing of it draws: the audience's (the phone
/// pages' too) and that of the stage screen the operator's preview looks at, each asked for
/// with `audience` and `stage`.
///
/// A playing video's pictures are drawn at most every [`LIVE_PREVIEW_EVERY`]: a drawing that
/// isn't for a new picture (`new_picture`) is left out when the last of the same picture was drawn
/// less than that ago (`since_last`, the audience's and the stage's, with `plays_video`): drawn at
/// every step of a dissolve, the stage's would otherwise keep the audience's waiting. The stage screen's picture drawn for the time on it
/// (`for_time`) passes that: left out, with a video of fifty or sixty pictures a second, the
/// preview's clock kept the second before until the next one.
///
/// The stage screen's picture is for the operator's window alone, so it is drawn only while
/// the window shows the preview (`shown`: not in the Edit view, minimised or covered). The
/// audience's is drawn whether or not it does, for the phone pages.
struct PreviewAsk {
    new_picture: bool,
    /// The new picture is a slide's or a layer's, not only another live value.
    new_slide: bool,
    audience: bool,
    stage: bool,
    for_time: bool,
}

fn preview_parts(ask: &PreviewAsk, plays_video: bool, since_last: [Duration; 2], shown: bool) -> (bool, bool) {
    let [audience_soon, stage_soon] = since_last.map(|since| !ask.new_picture && preview_too_soon(plays_video, since));
    (ask.audience && !audience_soon, ask.stage && shown && (ask.for_time || !stage_soon))
}

/// The second it is now (since 1970).
fn second_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// The screens that show the time, or, of those, the ones it is owed to: they are drawn at
/// different times, as during a fade of the audience's screens only the stage screens on NDI and
/// DeckLink are drawn for a new second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ClockOn {
    /// The audience's screens, wherever they are.
    audience: bool,
    /// The stage screens on NDI and DeckLink.
    ndi: bool,
    /// The stage screens in windows and on displays.
    windows: bool,
    /// The operator's preview of a stage screen.
    preview: bool,
}

impl ClockOn {
    fn any(self) -> bool {
        self != ClockOn::default()
    }
}

/// The second (since 1970) each of [`ClockOn`]'s was last drawn at, read before what it shows was
/// built. Noted by every drawing of them, whatever it was made for. (One that failed is noted too:
/// it is a [`Debt`], which is paid with the time of then.)
#[derive(Clone, Copy, Debug, Default)]
struct SecondsDrawn {
    audience: u64,
    ndi: u64,
    windows: u64,
    preview: u64,
}

impl SecondsDrawn {
    /// Which of those that show the time (`shows`) were last drawn in another second than `now`.
    /// By what was drawn, not by what was waited for: whatever held the thread across the start of
    /// a second (a fade, a slow drawing), that second is still owed after it, and one drawn by the
    /// way is not drawn again.
    fn owed(self, now: u64, shows: ClockOn) -> ClockOn {
        ClockOn {
            audience: shows.audience && self.audience != now,
            ndi: shows.ndi && self.ndi != now,
            windows: shows.windows && self.windows != now,
            preview: shows.preview && self.preview != now,
        }
    }
}

/// How often the slide painter's thread is asked in one second for the stage screens' pictures of
/// it, during a fade: once to have them painted, once to find them finished. A layout that is
/// another picture each time it is built would keep that thread painting without end.
const CLOCK_ASKED_MOST: u8 = 2;

/// What a step of a fade draws for NDI and DeckLink: the pictures that are fading there, or show
/// one that is (`fades`), and with them, or alone, the stage screens a new second is owed to
/// (`clock`).
fn step_draws(fades: bool, clock: bool) -> Option<Which<'static>> {
    match (fades, clock) {
        (true, true) => Some(Which::MovingAndStage),
        (true, false) => Some(Which::Moving),
        (false, true) => Some(Which::Stage),
        (false, false) => None,
    }
}

/// Whether another picture follows one handed to an NDI source by itself: it shows something that
/// gives pictures steadily (`steadily`), everything is drawn at each refresh (`all_move`), or a fade
/// is under way and it is no stage screen's. A stage screen changes at once and rests on that; its
/// clock's next picture is a second off.
fn another_follows(all_move: bool, steadily: bool, fading: bool, stage: bool) -> bool {
    all_move || steadily || (fading && !stage)
}

/// Whether the preview's picture would come too soon after its last, `since_last` ago, as a
/// playing video's pictures and the steps of a dissolve over one may: a new slide's never does,
/// nor the last picture of a dissolve, which nothing would draw later.
fn preview_too_soon(plays_video: bool, since_last: Duration) -> bool {
    plays_video && since_last < LIVE_PREVIEW_EVERY
}

/// Whether a screen's picture may hold the room's waiting screen, whose code lets a phone run
/// the screens: only an audience screen's own window on this computer (`window`), the display
/// people in the room look at. Never a picture that leaves the room: a screen sent over NDI or
/// to a DeckLink output (`sent_out`), not even in a window it has as well, so that one picture
/// serves both; nor an audience screen's picture made for a stage screen to show
/// (`for_another`), which may itself be sent out. (A copy made of the window's own picture
/// leaves the room too, and is made without the code: `CodeHeld`.)
fn waiting_goes_on(stage: bool, window: bool, sent_out: bool, for_another: bool) -> bool {
    !stage && window && !sent_out && !for_another
}

/// What a picture of a screen holds of the room's code (the waiting screen's, which lets a phone
/// run the screens). A window's picture may hold it (`waiting_goes_on`); a copy made of that
/// picture leaves the room, so it is made without it: the phone pages' live preview in a
/// screens-only copy (`Output::copy_preview_from`, [`PreviewPixels::small`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CodeHeld {
    #[default]
    Nothing,
    /// The corner card, inside this place: left, top, right and bottom in the picture's pixels.
    Corner([u32; 4]),
    /// The waiting screen whole: the picture has nothing of the show.
    Whole,
}

impl CodeHeld {
    /// What a picture `w` by `h` pixels holds that shows the waiting screen so. The card's
    /// place is where the card is laid out (`sp_render::Waiting::corner_place`), outwards on
    /// whole pixels.
    fn of(shown: sp_render::WaitingShown<'_>, w: u32, h: u32) -> CodeHeld {
        let place = match shown {
            sp_render::WaitingShown::Whole(_) => return CodeHeld::Whole,
            sp_render::WaitingShown::Corner(waiting) => waiting.corner_place(w, h),
        };
        // (A card with no place is not drawn. Should one ever be, the picture is covered whole.)
        let Some([left, top, right, bottom]) = place else { return CodeHeld::Whole };
        let within = |edge: f64, most: u32| edge.clamp(0.0, f64::from(most)) as u32;
        CodeHeld::Corner([
            within(left.floor(), w),
            within(top.floor(), h),
            within(right.ceil(), w),
            within(bottom.ceil(), h),
        ])
    }

    /// What a picture holds that may be either of two, or a mix of them: all that either holds.
    /// (Two cards: the place that holds both.)
    fn with(self, other: CodeHeld) -> CodeHeld {
        match (self, other) {
            (CodeHeld::Whole, _) | (_, CodeHeld::Whole) => CodeHeld::Whole,
            (CodeHeld::Nothing, held) | (held, CodeHeld::Nothing) => held,
            (CodeHeld::Corner([left, top, right, bottom]), CodeHeld::Corner(other)) => {
                CodeHeld::Corner([left.min(other[0]), top.min(other[1]), right.max(other[2]), bottom.max(other[3])])
            }
        }
    }
}

/// What the pictures kept for a window may hold of the room's code, so that a copy of the
/// window's picture covers all of it, whichever of them the picture was made from:
///
/// - `built`: the pictures built since the window's last whole drawing. `Output::show_with`
///   notes each as it lays it out: the scene painted, the new side of a fade, a slide kept over
///   a video. A whole drawing builds them all anew and starts this over (`draw_now`).
/// - `before`: the pictures from before that are still about: what a fade starts from (a step
///   of it is a mix of both), and a picture that stays up because the next could not be shown.
///   Let go when a fade's last picture, or any whole picture, is shown.
///
/// Whatever is in doubt stays: more is covered than need be, never less.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CodeKept {
    before: CodeHeld,
    built: CodeHeld,
}

impl CodeKept {
    /// All that the window's picture may hold.
    fn all(self) -> CodeHeld {
        self.before.with(self.built)
    }
}

/// Where a place in a picture (`held`: left, top, right, bottom in its pixels) lies in a copy
/// of the picture made into `place` (left, top, width, height) of another: left, top, width
/// and height there, as the copy scales it, rounded outwards, with one of the picture's pixels
/// more on every side, which a smooth copy mixes into its neighbours.
fn covered_in(held: [u32; 4], picture: (u32, u32), [left, top, wide, tall]: [u32; 4]) -> [u32; 4] {
    // One side: from where to where in the copy, of a side `length` long copied `copy` long.
    let along = |from: u32, to: u32, length: u32, copy: u32| {
        let (length, copy) = (u64::from(length.max(1)), u64::from(copy));
        let to = ((u64::from(to) + 1) * copy).div_ceil(length).min(copy);
        let from = (u64::from(from.saturating_sub(1)) * copy / length).min(to);
        (from as u32, to as u32)
    };
    let (x0, x1) = along(held[0], held[2], picture.0, wide);
    let (y0, y1) = along(held[1], held[3], picture.1, tall);
    [left + x0, top + y0, x1 - x0, y1 - y0]
}

/// Whether two screens show the same picture at the same size: one screen, or two that both
/// show the show as it is. `own_way` says a screen shows it its own way
/// (`ScreenMotion::has_own_picture`).
fn same_picture(one: Uuid, other: Uuid, own_way: impl Fn(Uuid) -> bool) -> bool {
    one == other || (!own_way(one) && !own_way(other))
}

/// Whether a step of a fade owes the NDI sources and DeckLink outputs a picture, so that they
/// get the fade at their own pace and not at the windows'. While a video gives pictures, each
/// new picture of it is one for them, as outside a fade (`moved`; `since_video` is how long ago
/// the last came). While nothing else moves, one is owed each time NDI's own picture time has
/// passed (`due`).
fn fade_owes_ndi(moved: bool, since_video: Option<Duration>, due: bool) -> bool {
    let video_moves = since_video.is_some_and(|since| since < 2 * sp_ndi::FRAME);
    moved || (!video_moves && due)
}

/// When the next picture of a fade is due to the NDI sources after one drawn `now`, the one
/// before having been due at `due`: one picture's time (`frame`, at the rate the fastest of the
/// sources sends) after that, so the pace holds whatever the windows' steps are; from now when
/// that has fallen a picture or more behind.
fn next_ndi_due(due: Option<Instant>, now: Instant, frame: Duration) -> Instant {
    match due {
        Some(due) if now < due + frame => due + frame,
        _ => now + frame,
    }
}

/// What a step of a fade or a build that has just been drawn says of when the next is due.
#[derive(Clone, Copy, Debug)]
struct Paced {
    /// A window was given its picture: its next one is waited for, which paces the steps.
    window: bool,
    /// The steps are for a window too, even if it was given nothing (covered, its display
    /// asleep, its next picture late): it is looked for again soon. (Not for a minimised one.)
    windows_step: bool,
    /// When NDI and DeckLink are owed their next picture of a fade.
    ndi_due: Option<Instant>,
    /// How often a playing video is looked at for a new picture, which moves through a fade.
    video: Option<Duration>,
    /// When the fade ends.
    ends: Option<Instant>,
}

impl Paced {
    /// When the next step is due, the one before having begun at `began`; `None` when a window
    /// paces it. Never sooner than [`next_picture::STILL_WAIT`] after that one, whatever the
    /// screens are doing: no fade takes a whole processor core.
    fn next_step(self, began: Instant) -> Option<Instant> {
        if self.window {
            return None;
        }
        let soonest = began + next_picture::STILL_WAIT;
        if self.windows_step {
            return Some(soonest);
        }
        // Only NDI and DeckLink are drawn for: a step for each picture they are owed.
        let mut due = self.ndi_due.unwrap_or(began + Duration::from_millis(16));
        if let Some(poll) = self.video {
            due = due.min(began + poll);
        }
        if let Some(ends) = self.ends {
            due = due.min(ends);
        }
        Some(due.max(soonest))
    }
}

/// One NDI source as a drawing finds it: whether a picture is wanted for it, and whether it
/// shows the show its own way (`ScreenMotion::has_own_picture`, or one whose key another source
/// sends) and so needs a picture of its own.
#[derive(Clone, Copy, Debug)]
struct NdiSeen {
    id: Uuid,
    wanted: bool,
    alone: bool,
    /// The NDI source whose key this one sends, made from that source's own picture.
    key_of: Option<Uuid>,
    /// NDI says nobody is watching it (which is one reason no picture is wanted).
    unwatched: bool,
    /// How many times receivers have come to it after a spell with none.
    arrivals: u32,
    /// It is a stage screen.
    stage: bool,
}

/// The sources to tell that the picture they last sent is out of date: those nobody is
/// watching whose picture may have changed. They are not drawn for, so NDI would give that
/// picture to whoever connects next.
fn ndi_out_of_date(sources: &[NdiSeen], changed: NdiChange) -> Vec<Uuid> {
    sources.iter().filter(|source| source.unwatched && changed.touches(source.stage)).map(|source| source.id).collect()
}

/// Takes out of the list of sources a picture on its way back from the GPU is for those no
/// picture is wanted for any more, and gives them: they would throw it away, and it was newer
/// than the one they have, so they are told that one is out of date.
fn ndi_strip(ids: &mut Vec<Uuid>, sources: &[NdiSeen]) -> Vec<Uuid> {
    let unwanted = |id: &Uuid| sources.iter().any(|source| source.id == *id && !source.wanted);
    let stripped: Vec<Uuid> = ids.iter().copied().filter(unwanted).collect();
    ids.retain(|id| !unwanted(id));
    stripped
}

/// Whether a picture lost on its way back from the GPU is still owed to anyone: to a source
/// it was for that a picture is still wanted for. Lost for sources nobody is watching any
/// more, it is not undrawn, and not drawn again.
fn ndi_lost_is_owed(ids: &[Uuid], sources: &[NdiSeen]) -> bool {
    sources.iter().any(|source| source.wanted && ids.contains(&source.id))
}

/// How things stand with NDI pictures lost on their way back from the GPU, counted by whole
/// drawings: every picture of one is back, or lost, before the next is painted. The first
/// drawing to lose a picture somebody is watching for is drawn once more at once. If that
/// loses one too, the operator is told, and the pictures are drawn again every five seconds
/// (as a picture the GPU was too slow with is, once it was given up) until a drawing comes
/// back whole. One picture coming back says nothing of another that was lost with it: with
/// two pictures to a drawing and one of them lost every time, that is still one drawing more
/// and then one every five seconds, not one after another without end.
#[derive(Debug, Default, PartialEq)]
struct Lost {
    /// A picture of the drawing on its way back now was lost.
    in_this: bool,
    /// How many drawings one after another lost a picture; nought when the last came back whole.
    drawings: u32,
    /// When to draw the NDI pictures again, once more than one drawing has lost a picture.
    again_at: Option<Instant>,
}

impl Lost {
    /// The NDI pictures are being painted: a new drawing, and whatever was to be drawn again
    /// is being drawn now.
    fn painting(&mut self) {
        self.in_this = false;
        self.again_at = None;
    }

    /// A picture somebody is watching for was lost on its way back.
    fn one_lost(&mut self) {
        self.in_this = true;
    }

    /// Every picture of the drawing is back, or lost. True when the pictures are to be drawn
    /// once more now.
    fn drawing_back(&mut self, now: Instant) -> bool {
        if !std::mem::take(&mut self.in_this) {
            *self = Lost::default();
            return false;
        }
        self.drawings = self.drawings.saturating_add(1);
        if self.drawings == 1 {
            return true;
        }
        self.again_at = Some(now + GIVEN_UP_AGAIN_AFTER);
        false
    }

    /// True while a lost picture has not been made good by a drawing that came back whole.
    fn owed(&self) -> bool {
        self.in_this || self.drawings > 0
    }

    /// What the operator is told: nothing of a picture that is being drawn once more; that
    /// NDI is not showing what it was asked to, from when that one is lost too until a
    /// drawing has come back whole and been handed over.
    fn told(&self) -> Option<Undrawn> {
        (self.drawings >= 2).then_some(Undrawn::Failed)
    }

    /// True, once, when it is time to draw the pictures again.
    fn take_due(&mut self, now: Instant) -> bool {
        let due = self.again_at.is_some_and(|at| at <= now);
        if due {
            self.again_at = None;
        }
        due
    }
}

/// Testing aid: SOFTPRESENTER_NDI_LOSE=N (or N@P) has the next N NDI pictures that come back
/// from the GPU for a source somebody is watching count as lost: every such picture, or with
/// @P only the Pth picture of each drawing (1 for the first: a screen with its own look, or a
/// stage screen, is drawn before the picture the other sources share). Pictures drawn while
/// nobody is known to be watching (as a source starts, say) do not use the count up.
#[derive(Debug, PartialEq)]
struct PretendLost {
    left: u32,
    place: Option<usize>,
}

impl PretendLost {
    /// What the switch asks for; `None` for anything but a count, or a count and a place
    /// from one up.
    fn parse(asked: &str) -> Option<PretendLost> {
        let (count, place) = match asked.split_once('@') {
            Some((count, place)) => (count, Some(place.trim().parse::<usize>().ok()?.checked_sub(1)?)),
            None => (asked, None),
        };
        Some(PretendLost { left: count.trim().parse().ok()?, place })
    }

    /// Whether the picture in this place of its drawing (from nought) counts as lost, which
    /// uses one of the count up.
    fn takes(&mut self, place: usize) -> bool {
        let takes = self.left > 0 && self.place.is_none_or(|only| only == place);
        if takes {
            self.left -= 1;
        }
        takes
    }
}

/// Testing aid: SOFTPRESENTER_NDI_NEVER_BACK=N (or N:held) has nothing ever said of the next N
/// NDI pictures copied back from the GPU for a source somebody is watching, though the copies
/// are made. With a count alone the answer is taken and let go without being given, as the
/// graphics library does when a surface's set-up loses its race (see `Unanswered::Dropped`);
/// with `:held` it is kept, never given, for good, as nothing known does, to see the limit
/// (`READBACK_GIVEN_UP_AFTER`). Pictures drawn while nobody is known to be watching do not
/// use the count up.
#[derive(Debug, PartialEq)]
struct PretendNeverBack {
    left: u32,
    held: bool,
}

/// Testing aid: SOFTPRESENTER_NDI_SAMPLE=X,Y,W,H (or several, with `;` between) has the log say
/// of every picture handed to the NDI sources and DeckLink outputs how bright each of those
/// parts of it is (the mean of its red, green and blue, 0 to 255), in NDI's pixels: a test
/// reads there what a screen was sent, picture by picture, through a fade.
#[derive(Debug, PartialEq)]
struct NdiSample(Vec<[usize; 4]>);

impl NdiSample {
    /// What the switch asks for; `None` unless every part is four whole numbers with a width
    /// and a height.
    fn parse(asked: &str) -> Option<NdiSample> {
        let part = |part: &str| -> Option<[usize; 4]> {
            let numbers: Vec<usize> = part.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
            <[usize; 4]>::try_from(numbers).ok().filter(|[_, _, w, h]| *w > 0 && *h > 0)
        };
        asked.split(';').map(part).collect::<Option<Vec<_>>>().filter(|parts| !parts.is_empty()).map(NdiSample)
    }

    /// How bright each part of a picture `width` wide is, in order (a part outside it: 0).
    fn means(&self, rgba: &[u8], width: usize) -> Vec<f64> {
        let part = |[x, y, w, h]: &[usize; 4]| {
            let (mut sum, mut count) = (0u64, 0u64);
            for row in rgba.chunks_exact(width.max(1) * 4).skip(*y).take(*h) {
                for pixel in row.as_chunks::<4>().0.iter().skip(*x).take(*w) {
                    sum += u64::from(pixel[0]) + u64::from(pixel[1]) + u64::from(pixel[2]);
                    count += 3;
                }
            }
            if count == 0 { 0.0 } else { sum as f64 / count as f64 }
        };
        self.0.iter().map(part).collect()
    }
}

/// What becomes of the answer to one copy back from the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Given,
    /// Testing aid: SOFTPRESENTER_NDI_NEVER_BACK (see `PretendNeverBack`).
    Dropped,
    /// Testing aid: SOFTPRESENTER_NDI_NEVER_BACK (see `PretendNeverBack`).
    Held,
}

impl PretendNeverBack {
    /// What the switch asks for; `None` for anything but a count, or a count and `held`.
    fn parse(asked: &str) -> Option<PretendNeverBack> {
        let (count, held) = match asked.split_once(':') {
            Some((count, how)) if how.trim() == "held" => (count, true),
            Some(_) => return None,
            None => (asked, false),
        };
        Some(PretendNeverBack { left: count.trim().parse().ok()?, held })
    }

    /// What becomes of the answer to the next copy for a source somebody is watching, which
    /// uses one of the count up.
    fn takes(&mut self) -> Answer {
        if self.left == 0 {
            return Answer::Given;
        }
        self.left -= 1;
        if self.held { Answer::Held } else { Answer::Dropped }
    }
}

/// Whether the NDI pictures are to be drawn because receivers came or went. Only when
/// receivers have come to a source since it was last drawn for (`drawn_for` has each source
/// with its count of arrivals then: a source whose receivers left and came back between two
/// looks shows the same number of receivers, but has let its picture go), or when a picture
/// is owed (it could not be drawn, which the last receiver leaving puts an end to). More
/// receivers, or fewer, of a source already drawn for change nothing to draw.
fn ndi_count_needs_drawing(sources: &[NdiSeen], drawn_for: &[(Uuid, u32)], owed: bool) -> bool {
    owed || sources.iter().any(|source| source.wanted && !drawn_for.contains(&(source.id, source.arrivals)))
}

/// True when every NDI source has the last picture drawn for it and nothing is owed (`well`),
/// so that a drawing may leave out the sources a video's new picture does not change.
fn ndi_settled(sources: &[NdiSeen], drawn_for: &[(Uuid, u32)], well: bool) -> bool {
    well && !ndi_count_needs_drawing(sources, drawn_for, false)
}

/// The mix is made as NDI sources send it.
const _: () = assert!(sp_ndi::SOUND_RATE == sp_video::sound::RATE);

/// An NDI source being handed the app's sound, block by block, on the mix's thread.
struct NdiSound {
    to: sp_ndi::Sound,
    name: String,
    /// How many blocks in a row have had something to hear, or `None` while it is silent,
    /// and how many silent ones have followed: for the log.
    heard: std::sync::Mutex<(Option<u32>, u32)>,
}

impl sp_video::sound::Listener for NdiSound {
    fn wanted(&self) -> bool {
        self.to.wanted()
    }

    fn play(&self, planar: &[f32], heard: std::time::SystemTime) {
        self.to.play(planar, heard);
        // The log says when something is heard after a silence, and when a second's silence
        // has followed it (a block is 20 ms), with how long the sound was.
        let sounding = planar.iter().any(|sample| *sample != 0.0);
        let Ok(mut heard) = self.heard.lock() else { return };
        match (&mut *heard, sounding) {
            ((None, _), true) => {
                *heard = (Some(1), 0);
                crate::applog::event("ndi", &format!("{}: sound is going out", self.name));
            }
            ((Some(blocks), quiet), true) => (*blocks, *quiet) = (*blocks + 1 + *quiet, 0),
            ((Some(blocks), quiet), false) => {
                *quiet += 1;
                if *quiet >= 50 {
                    let seconds = f64::from(*blocks) / 50.0;
                    crate::applog::event(
                        "ndi",
                        &format!("{}: sound stopped after {seconds:.1} s (silence goes out)", self.name),
                    );
                    *heard = (None, 0);
                }
            }
            ((None, _), false) => {}
        }
    }
}

/// Whether a picture is to be drawn for an NDI source. Not for one that could not start (NDI
/// not installed, say), and not for one nobody is watching: it would be drawn, read back from
/// the GPU and thrown away. A count that isn't known (the source is still starting, or its
/// NDI can't count) is drawn for, as if someone were watching.
fn ndi_wanted(state: &sp_ndi::State, receivers: Option<u32>) -> bool {
    !matches!(state, sp_ndi::State::Failed(_)) && receivers != Some(0)
}

/// One picture to draw for NDI: the screen it is drawn for, the sources that send it as it is,
/// and the sources that send its key. A key is made from the very pixels its fill sends, read
/// back from the GPU once and handed to both together, so the two never send different moments.
#[derive(Debug, PartialEq)]
struct NdiGroup {
    of: Uuid,
    fills: Vec<Uuid>,
    keys: Vec<Uuid>,
}

/// The pictures to draw for the NDI sources, each with the sources it goes to: one for each
/// source that needs its own (with any sources that send its key), then one shared by all the
/// rest. Sources no picture is wanted for are in none, and a picture nobody wants is not there
/// at all; a picture whose key is wanted is drawn though nobody watches the picture itself.
fn ndi_groups(sources: &[NdiSeen]) -> Vec<NdiGroup> {
    let keys_of = |fill: Uuid| -> Vec<Uuid> {
        sources.iter().filter(|source| source.wanted && source.key_of == Some(fill)).map(|source| source.id).collect()
    };
    let mut groups: Vec<NdiGroup> = sources
        .iter()
        .filter(|source| source.alone && source.key_of.is_none())
        .map(|source| NdiGroup {
            of: source.id,
            fills: if source.wanted { vec![source.id] } else { Vec::new() },
            keys: keys_of(source.id),
        })
        .filter(|group| !group.fills.is_empty() || !group.keys.is_empty())
        .collect();
    let shared: Vec<Uuid> =
        sources.iter().filter(|source| source.wanted && !source.alone).map(|source| source.id).collect();
    if let Some(first) = shared.first() {
        groups.push(NdiGroup { of: *first, keys: Vec::new(), fills: shared });
    }
    groups
}

/// Each screen's NDI source as the window sees it: started (by its name, and how it is doing
/// now), or refused before it could start.
#[derive(Clone)]
enum NdiEntry {
    Started(String, sp_ndi::Rate, sp_ndi::Watch),
    Refused(String),
}

type NdiStatuses = Arc<Mutex<Vec<(Uuid, NdiEntry)>>>;

/// The operator's Program preview is what the screens show: the output thread draws the
/// audience's picture again, small, into two alternating textures and records the newest
/// texture and its picture number. The operator's window shows the texture directly. Remote
/// Control can read it back from the GPU on its own thread for phone pages.
///
/// While the operator's preview looks at a stage screen, that screen's picture is drawn into a
/// second pair of textures, with a count of its own, for the window alone: the first pair goes
/// on holding the audience's picture, so the phone pages' live preview never becomes the
/// stage's because of what the operator chose to look at.
#[derive(Default)]
pub struct LivePreview {
    front: std::sync::atomic::AtomicUsize,
    drawn: std::sync::atomic::AtomicU64,
    /// The same for the stage screen's pictures: which of its two textures holds the newest,
    /// and how many have been drawn.
    stage_front: std::sync::atomic::AtomicUsize,
    stage_drawn: std::sync::atomic::AtomicU64,
    /// Whether the operator's window shows the preview these pictures are for: its picture is
    /// in view, and the window isn't covered, minimised or left undrawn.
    shown_in_window: std::sync::atomic::AtomicBool,
    /// Tells phone pages about new pictures independently of the operator's window.
    remote_preview: Mutex<Option<PreviewListener>>,
    /// The newest picture as pixels on the processor's side, where the screen it is of is
    /// shown with no texture (on a display's planes): the phone pages' preview is made from
    /// these, by their own thread, when a page asks.
    pixels: Mutex<Option<PreviewPixels>>,
    /// True while the window has been woken for a new picture and hasn't shown it yet, so a
    /// burst of pictures wakes it once.
    wake_pending: std::sync::atomic::AtomicBool,
    /// Why a screen is not showing what it was asked to, as [`Undrawn`]'s number; 0 when every
    /// screen is.
    undrawn: std::sync::atomic::AtomicU8,
    /// How many times what was on screen was taken off because it made the screens' thread
    /// panic twice (see `run`): the window says so each time it goes up.
    taken_off: std::sync::atomic::AtomicU32,
    /// How many times the room's waiting screen was dropped as the screens' thread started
    /// over (see `Output::start_again`): the app sends it again, once.
    waiting_dropped: std::sync::atomic::AtomicU32,
    /// What was last taken off (see [`TakenOff`]). Written before `taken_off` goes up.
    taken_off_what: Mutex<TakenOff>,
    /// The screens' thread draws no more (see `hold`): it keeps its windows and sources as they
    /// are until the app closes.
    stopped: std::sync::atomic::AtomicBool,
    /// The app is closing: `OutputHandle::shutdown` says so before it asks the thread to stop,
    /// so a thread that panics from then on is not started again to wait for a message that
    /// was taken already.
    closing: std::sync::atomic::AtomicBool,
}

/// A whole picture of a screen as pixels: what [`LivePreview::pixels`] gives.
#[derive(Clone)]
pub struct PreviewPixels {
    pixels: sp_render::Pixels,
    size: (u32, u32),
    /// The screen's own width and height: the picture may be a still of another shape.
    screen: (u32, u32),
    /// What the picture holds of the room's code, in the screen's pixels: the small copy is
    /// made without it. (Carried beside the pixels, which are shared with the screen, not
    /// copied.)
    code: CodeHeld,
}

impl PreviewPixels {
    /// The picture made small enough for a preview of a size, the screen keeping its shape in
    /// the middle, with black beside it where the two are not alike. Without the room's code:
    /// black for the waiting screen whole (the show has nothing on), and black over the place
    /// of its corner card.
    pub fn small(&self, into: (u32, u32)) -> Option<Vec<u8>> {
        let black = || [0, 0, 0, 255].repeat(into.0 as usize * into.1 as usize);
        if self.code == CodeHeld::Whole {
            return Some(black());
        }
        let [left, top, wide, tall] = place_inside(self.screen, into);
        let mut small = scaled_down(self.pixels.bytes(), self.size, (wide, tall))?;
        if let CodeHeld::Corner(held) = self.code {
            // (A still of another size has each pixel from one place of the screen's: as much
            // as a pixel of it more is covered on every side.)
            let (by_x, by_y) = (self.screen.0.div_ceil(self.size.0.max(1)), self.screen.1.div_ceil(self.size.1.max(1)));
            let held = [
                held[0].saturating_sub(by_x),
                held[1].saturating_sub(by_y),
                held[2].saturating_add(by_x),
                held[3].saturating_add(by_y),
            ];
            let [left, top, across, down] = covered_in(held, self.screen, [0, 0, wide, tall]);
            for row in small.chunks_exact_mut(wide as usize * 4).skip(top as usize).take(down as usize) {
                row[left as usize * 4..][..across as usize * 4].as_chunks_mut::<4>().0.fill([0, 0, 0, 255]);
            }
        }
        if (wide, tall) == into {
            return Some(small);
        }
        let row = into.0 as usize * 4;
        let mut whole = black();
        let below = whole.chunks_exact_mut(row).skip(top as usize);
        for (into, from) in below.zip(small.chunks_exact(wide as usize * 4)) {
            into[left as usize * 4..][..from.len()].copy_from_slice(from);
        }
        Some(whole)
    }
}

/// The largest place inside `into` of the shape of `shape`, in the middle, on whole pixels:
/// left, top, width, height. All of `into` for a shape of nothing.
fn place_inside(shape: (u32, u32), into: (u32, u32)) -> [u32; 4] {
    let (w, h) = (f64::from(shape.0), f64::from(shape.1));
    if shape.0 == 0 || shape.1 == 0 {
        return [0, 0, into.0, into.1];
    }
    let scale = (f64::from(into.0) / w).min(f64::from(into.1) / h);
    let side = |length: f64, most: u32| ((length * scale).round() as u32).clamp(1.min(most), most);
    let (wide, tall) = (side(w, into.0), side(h, into.1));
    [(into.0 - wide) / 2, (into.1 - tall) / 2, wide, tall]
}

/// A whole picture (rows of four bytes a pixel, no padding) made smaller: each pixel of the
/// result is the mean of the block of the picture it covers. `None` when the picture is not
/// its size, or either is empty.
fn scaled_down(picture: &[u8], (w, h): (u32, u32), (to_w, to_h): (u32, u32)) -> Option<Vec<u8>> {
    let (w, h, to_w, to_h) = (w as usize, h as usize, to_w as usize, to_h as usize);
    if w == 0 || h == 0 || to_w == 0 || to_h == 0 || picture.len() != w * h * 4 {
        return None;
    }
    let mut small = Vec::with_capacity(to_w * to_h * 4);
    for y in 0..to_h {
        // The rows and columns this pixel covers: at least one of each.
        let (top, bottom) = (y * h / to_h, ((y + 1) * h / to_h).max(y * h / to_h + 1).min(h));
        for x in 0..to_w {
            let (left, right) = (x * w / to_w, ((x + 1) * w / to_w).max(x * w / to_w + 1).min(w));
            let mut sum = [0u32; 4];
            for row in top..bottom {
                for pixel in picture[(row * w + left) * 4..(row * w + right) * 4].as_chunks::<4>().0 {
                    for (sum, value) in sum.iter_mut().zip(pixel) {
                        *sum += u32::from(*value);
                    }
                }
            }
            let count = ((bottom - top) * (right - left)) as u32;
            small.extend(sum.map(|sum| (sum / count) as u8));
        }
    }
    Some(small)
}

/// Wakes the operator's window (from the output thread) to show a new live preview.
pub type Waker = Arc<dyn Fn() + Send + Sync>;
type PreviewListener = Arc<dyn Fn(u64) + Send + Sync>;

impl LivePreview {
    /// Which texture holds the newest picture, and how many have been drawn.
    pub fn newest(&self) -> (usize, u64) {
        use std::sync::atomic::Ordering::Acquire;
        (self.front.load(Acquire), self.drawn.load(Acquire))
    }

    /// The same for the pictures of the stage screen the operator's preview looks at: which
    /// of their two textures (the targets after the audience's two) holds the newest, and how
    /// many have been drawn.
    pub fn newest_stage(&self) -> (usize, u64) {
        use std::sync::atomic::Ordering::Acquire;
        (self.stage_front.load(Acquire), self.stage_drawn.load(Acquire))
    }

    /// The newest picture as pixels, where it is in no texture (see the field).
    pub fn pixels(&self) -> Option<PreviewPixels> {
        self.pixels.lock().ok()?.clone()
    }

    /// Keeps the newest picture as pixels (shared, never copied), or says it is in the
    /// textures again.
    fn set_pixels(&self, pixels: Option<PreviewPixels>) {
        if let Ok(mut kept) = self.pixels.lock() {
            *kept = pixels;
        }
    }

    pub fn listen_for_remote_preview(&self, listener: PreviewListener) {
        if let Ok(mut remote) = self.remote_preview.lock() {
            *remote = Some(listener);
        }
    }

    /// A new picture was painted into the texture `back` of its pair (the stage screen's pair,
    /// with `stage`): it is that pair's newest now. Remote Control is told of the audience's,
    /// and never of a stage screen's. Gives the picture's number, and whether the operator's
    /// window is to be woken to show it: while the window shows the preview, for every
    /// picture, whatever made it (a video's next picture as much as a new slide), so the
    /// preview moves as the screens do; once, until the window says it has woken (`woken`), so
    /// pictures that come faster than the window draws never queue up wake-ups. A window that
    /// doesn't show the preview is left asleep, and so is one that looks at the other picture
    /// (`shown` false): at the stage while the audience's is drawn for the phone pages.
    fn painted(&self, back: usize, stage: bool, shown: bool) -> (u64, bool) {
        use std::sync::atomic::Ordering::{AcqRel, Acquire, Release};
        let drawn = if stage {
            self.stage_front.store(back, Release);
            self.stage_drawn.fetch_add(1, AcqRel) + 1
        } else {
            self.front.store(back, Release);
            let drawn = self.drawn.fetch_add(1, AcqRel) + 1;
            if let Ok(remote) = self.remote_preview.lock()
                && let Some(notify) = remote.as_ref()
            {
                notify(drawn);
            }
            drawn
        };
        let wake = shown && self.shown_in_window.load(Acquire) && !self.wake_pending.swap(true, AcqRel);
        (drawn, wake)
    }

    /// The window has woken for the newest picture: the next new one wakes it again.
    fn woken(&self) {
        self.wake_pending.store(false, std::sync::atomic::Ordering::Release);
    }
}

/// Whether the live preview is copied from the audience window's picture rather than painted:
/// in a screens-only copy (`screens_only`), which has no window to show it in, only the phone
/// pages (see `Output::copy_preview_from`).
fn copies_preview() -> bool {
    crate::screens_only::on()
}

/// The usual size of the live preview (larger where the operator's window draws at more pixels
/// to the point: `interface_size::picture_scale`; the size is the targets' own), and how often a
/// playing video's pictures are drawn in it at most: about thirty a second, so a 24 or 30 fps
/// video shows every picture and a 60 fps one every other (every change of slide or media is
/// drawn at once, and fades as the screens do). The least time between two is well under a
/// 30 fps video's 33 ms: its pictures don't come evenly, and at 30 ms about one in six came too
/// soon after the one before and was left out (24 drawn a second of 29, on an Intel iMac).
/// Measured in quiet runs (release build, a 30 fps 720p video, two window screens; ten-second
/// averages, three runs each): about 23% CPU for the whole app at this cap, 21% at a 50 ms cap,
/// which shows only every other picture of a 30 fps video.
pub const LIVE_PREVIEW_SIZE: (u32, u32) = (640, 360);
const LIVE_PREVIEW_EVERY: Duration = Duration::from_millis(25);

/// The size of the live preview's textures (the two are made alike).
fn preview_size_of(targets: &[wgpu::Texture]) -> Option<(u32, u32)> {
    targets.first().map(|texture| (texture.width(), texture.height()))
}

/// What the screens' thread took off because it could not draw it (see `Restarts`), layer by
/// layer: the slide (the frame it was in, for its slide and version), the media (the same frame,
/// for its picture and video), the announcement, the props and the message. Both sides go by
/// it, each for a layer only while that very thing is still what the layer holds:
///
/// - The window clears a layer only while what it last sent for it is still what was taken off
///   (`layers`). A slide shown, a video started or a message put on meanwhile is the
///   operator's, and stays.
/// - The thread leaves what was taken off off when it is sent again (`leave_off_show` and the
///   others), until something else is sent in its place: the window sends the whole frame
///   again for any change (a video started, the words hidden, a message put on), and that
///   would put the slide the screens could not draw back on them before the window has
///   cleared it.
#[derive(Clone, Default)]
struct TakenOff {
    slide: Option<Frame>,
    media: Option<Frame>,
    announcement: Option<Uuid>,
    props: Vec<Uuid>,
    message: Option<(String, crate::messages::Look)>,
}

/// What the window last sent of what is on screen, for [`TakenOff::layers`].
#[derive(Default)]
struct LastSent {
    frame: Option<Frame>,
    announcement: Option<Uuid>,
    overlay: Overlay,
}

/// Whether two frames show the same slide (in the same theme version); never true of no slide.
fn same_slide(one: &Frame, other: &Frame) -> bool {
    one.slide.is_some() && one.slide.as_deref() == other.slide.as_deref() && one.version == other.version
}

/// Whether two frames show the same media (picture, video and NDI source); never true of no
/// media.
fn same_media(one: &Frame, other: &Frame) -> bool {
    let picture = match (&one.media, &other.media) {
        (Some(one), Some(other)) => one.same(other),
        (None, None) => true,
        _ => false,
    };
    let video = match (&one.video, &other.video) {
        (Some(one), Some(other)) => one.same(other),
        (None, None) => true,
        _ => false,
    };
    (one.media.is_some() || one.video.is_some() || one.ndi_media.is_some())
        && picture
        && video
        && one.ndi_media == other.ndi_media
}

impl TakenOff {
    /// What is on screen now, to be taken off.
    fn of(frame: &Frame, announcement: Option<&Announcement>, overlay: &Overlay) -> TakenOff {
        TakenOff {
            slide: frame.slide.is_some().then(|| frame.clone()),
            media: (frame.media.is_some() || frame.video.is_some() || frame.ndi_media.is_some()).then(|| frame.clone()),
            announcement: announcement.map(|announcement| announcement.slide.id),
            props: overlay.props.iter().map(|prop| prop.id).collect(),
            message: overlay.message.clone(),
        }
    }

    /// The layers the window clears: those whose last-sent content is still what was taken
    /// off. (Props are one layer: while any prop taken off is still among those sent, it is
    /// cleared.)
    fn layers(&self, sent: &LastSent) -> Vec<sp_engine::Layer> {
        use sp_engine::Layer;
        let frame = sent.frame.as_ref();
        let mut layers = Vec::new();
        if self.slide.as_ref().zip(frame).is_some_and(|(taken, sent)| same_slide(taken, sent)) {
            layers.push(Layer::Slides);
        }
        if self.media.as_ref().zip(frame).is_some_and(|(taken, sent)| same_media(taken, sent)) {
            layers.push(Layer::Media);
        }
        if self.announcement.is_some() && self.announcement == sent.announcement {
            layers.push(Layer::Announcements);
        }
        if sent.overlay.props.iter().any(|prop| self.props.contains(&prop.id)) {
            layers.push(Layer::Props);
        }
        if self.message.is_some() && self.message == sent.overlay.message {
            layers.push(Layer::Messages);
        }
        layers
    }

    /// A frame the window sent: the slide and the media taken off are left off it, each until
    /// a frame comes with another (or none) in its place. True when something was left off.
    fn leave_off_show(&mut self, frame: &mut Frame) -> bool {
        let mut left = false;
        if let Some(taken) = &self.slide {
            if same_slide(taken, frame) {
                frame.slide = None;
                frame.slide_video.clear();
                frame.end_mark = None;
                frame.voxlive = false;
                left = true;
            } else {
                self.slide = None;
            }
        }
        if let Some(taken) = &self.media {
            if same_media(taken, frame) {
                frame.media = None;
                frame.ndi_media = None;
                frame.video = None;
                left = true;
            } else {
                self.media = None;
            }
        }
        left
    }

    /// An announcement the window sent (or none): as `leave_off_show`.
    fn leave_off_announcement(&mut self, announcement: &mut Option<Announcement>) -> bool {
        if self.announcement.is_none() {
            return false;
        }
        if announcement.as_ref().map(|announcement| announcement.slide.id) == self.announcement {
            *announcement = None;
            return true;
        }
        self.announcement = None;
        false
    }

    /// What the window sent to show over the slides: as `leave_off_show`, prop by prop and for
    /// the message; the copyright line of a slide that is left off is left off with it.
    fn leave_off_overlay(&mut self, overlay: &mut Overlay) -> bool {
        let sent: Vec<Uuid> = overlay.props.iter().map(|prop| prop.id).collect();
        self.props.retain(|taken| sent.contains(taken));
        let before = overlay.props.len();
        overlay.props.retain(|prop| !self.props.contains(&prop.id));
        let mut left = overlay.props.len() != before;
        if self.message.is_some() {
            if overlay.message == self.message {
                overlay.message = None;
                left = true;
            } else {
                self.message = None;
            }
        }
        if self.slide.is_some() && overlay.copyright.take().is_some() {
            left = true;
        }
        left
    }
}

/// True when nothing that a take-off takes off is on screen: no slide, no media, no announcement,
/// no prop, no message (what `Frame::emptied` and `Overlay::emptied` leave). A panic then can't
/// be made by what a take-off could remove, and is counted towards the hold (see `Restarts`).
/// The stage message, the timers and a test pattern stay through a take-off, so they don't
/// count here either: a fault of theirs would otherwise be taken off for ever and never held.
fn nothing_on(frame: &Frame, announcement: Option<&Announcement>, overlay: &Overlay) -> bool {
    frame_bare(frame) && over_bare(announcement, overlay)
}

/// The frame's part of [`nothing_on`]: no slide and no media of any kind.
fn frame_bare(frame: &Frame) -> bool {
    let Frame { slide, media, ndi_media, video, slide_video, ndi, voxlive, .. } = frame;
    slide.is_none()
        && media.is_none()
        && ndi_media.is_none()
        && video.is_none()
        && slide_video.is_empty()
        && ndi.is_empty()
        && !voxlive
}

/// The rest of [`nothing_on`]: no announcement, message, prop or copyright line.
fn over_bare(announcement: Option<&Announcement>, overlay: &Overlay) -> bool {
    let Overlay {
        message,
        props,
        copyright,
        stage_message: _,
        test_pattern: _,
        timers: _,
        live_values: _,
        clock_12: _,
    } = overlay;
    announcement.is_none() && message.is_none() && props.is_empty() && copyright.is_none()
}

/// The log's line, once, where a fade is left out because the screens are drawn in software.
const SOFTWARE_CUTS: &str = "The screens are drawn in software: a slide change or a clear is a cut, not a fade";

/// What is said in the log when something taken off is sent again and left off.
const LEFT_OFF: &str = "What the screens took off was sent to them again, and is left off until something else is \
                        shown in its place.";

pub struct OutputHandle {
    tx: Sender<OutputMsg>,
    /// What was last sent of what is on screen.
    sent: Mutex<LastSent>,
    thread: Option<JoinHandle<()>>,
    ndi_status: NdiStatuses,
    decklink_status: decklink::Statuses,
    live_preview: Arc<LivePreview>,
    /// A SoftPresenter Room box following a main desk: the layers its own show sends are dropped,
    /// and the main's come through [`OutputHandle::send_followed`] (`room::follow`).
    following: std::sync::atomic::AtomicBool,
    /// While it follows: the main's overlay, and the box's own test pattern over it.
    over_followed: Mutex<OverFollowed>,
    /// At a main desk with rooms attached: each frame and overlay sent is handed to them too
    /// (`room::link`).
    room_tee: Mutex<Option<Arc<crate::room::link::Tee>>>,
    /// Sent to once the window's painters are made (`window_painters_made`).
    window_made: Option<Sender<()>>,
}

impl OutputHandle {
    /// Starts the thread. It shows nothing until it is given a window or an NDI name. On OpenGL
    /// this waits until the thread has made its painter, and the thread waits for
    /// [`OutputHandle::window_painters_made`] before it draws (see `one_painter_at_a_time`).
    /// `waker` is called on a thread of its own, never on the screens'.
    pub fn spawn(
        device: wgpu::Device,
        queue: wgpu::Queue,
        theme: Arc<Theme>,
        waker: Option<Waker>,
    ) -> Result<OutputHandle, String> {
        // The screens never wait for the operator's window (see `wake`).
        let waker = waker.map(wake::on_its_own_thread);
        let (tx, rx) = channel();
        let ndi_status: NdiStatuses = Arc::default();
        let decklink_status: decklink::Statuses = Arc::default();
        let status = (ndi_status.clone(), decklink_status.clone());
        let live_preview: Arc<LivePreview> = Arc::default();
        let shared = live_preview.clone();
        // A picture read for the screens meanwhile has them drawn again once it is there.
        let wake = tx.clone();
        // The NDI sources tell the thread when their receivers come and go, on the same channel.
        let from_ndi = tx.clone();
        // Testing aid: SOFTPRESENTER_UNCOVER_EVERY=MS tells the screens every MS milliseconds that
        // a screen's window was uncovered, as when other windows come and go over it (over a quiet
        // run's, behind everything, on a computer running other tests), so what that does to a
        // fade under way can be seen without moving a window.
        let uncover_every =
            crate::testing_aids::var("SOFTPRESENTER_UNCOVER_EVERY").and_then(|ms| ms.trim().parse().ok());
        if let Some(every) = uncover_every.filter(|ms: &u64| *ms > 0).map(Duration::from_millis) {
            crate::applog::event(
                "output",
                &format!("Testing aid: a screen's window is said to be uncovered every {} ms.", every.as_millis()),
            );
            let uncover = tx.clone();
            let _ = std::thread::Builder::new().name("uncover aid".to_owned()).spawn(move || {
                loop {
                    std::thread::sleep(every);
                    if uncover.send(OutputMsg::Uncovered).is_err() {
                        break;
                    }
                }
            });
        }
        let one_at_a_time = one_painter_at_a_time(&device);
        let (painter_made, screens_made) = channel::<()>();
        let (window_made, window_painters) = channel::<()>();
        let hand_off = HandOff { one_at_a_time, painter_made, window_made: window_painters };
        let thread = std::thread::Builder::new()
            .name("output".to_owned())
            .spawn(move || {
                // The screens never wait for the disk to take a log line.
                crate::applog::never_wait_on_this_thread();
                let came = wake.clone();
                sp_render::draw_kept_only(move || {
                    let _ = wake.send(OutputMsg::PictureRead);
                });
                // A camera's, a capture card's or an AirPlay device's new picture wakes the thread,
                // so it is drawn at once instead of at the thread's next look. One message at a time: a thread
                // busy drawing finds the newest picture when it comes to it.
                INPUT_PICTURE_SAID.store(false, std::sync::atomic::Ordering::Release);
                sp_render::on_taken_picture(move || {
                    if !INPUT_PICTURE_SAID.swap(true, std::sync::atomic::Ordering::AcqRel) {
                        let _ = came.send(OutputMsg::InputPicture);
                    }
                });
                run(device, queue, theme, (from_ndi, rx), status, shared, waker, hand_off)
            })
            .map_err(|e| format!("could not start the output thread: {e}"))?;
        if one_at_a_time {
            wait_for_painters(&screens_made, Painters::Screens, PAINTERS_WAIT, PAINTERS_SAID_EVERY);
        }
        Ok(OutputHandle {
            tx,
            sent: Default::default(),
            thread: Some(thread),
            ndi_status,
            decklink_status,
            live_preview,
            following: std::sync::atomic::AtomicBool::new(false),
            over_followed: Mutex::default(),
            room_tee: Mutex::new(None),
            window_made: Some(window_made),
        })
    }

    /// Tells the screens' thread that the window's painters are made, or that the start ends
    /// (on OpenGL it waits for this before it draws: `one_painter_at_a_time`). Said once; a
    /// handle let go without it says the same.
    pub fn window_painters_made(&mut self) {
        if let Some(made) = self.window_made.take() {
            let _ = made.send(());
        }
    }

    /// Has the thread let go of everything made with a device that is lost, and says when it has
    /// (nothing is sent by a thread that has ended or draws no more).
    pub fn device_lost(&self) -> Receiver<()> {
        let (gone, let_go) = channel();
        self.send(OutputMsg::DeviceLost(gone));
        let_go
    }

    /// Gives the thread the device that took a lost one's place. What the screens show is drawn
    /// again, or with `take_off` taken off. On OpenGL the painters are made in turn, as
    /// [`OutputHandle::spawn`] says. Whether the screens can draw with it is said once their
    /// painter is made (nothing is said by a thread that has ended or draws no more).
    ///
    /// On OpenGL this waits for the screens' painter, as the start does, up to [`PAINTERS_WAIT`]:
    /// should that thread still stand in the driver with the lost device, the caller stands with
    /// it for as long.
    pub fn new_device(&mut self, device: wgpu::Device, queue: wgpu::Queue, take_off: bool) -> Receiver<bool> {
        let (draws, screens_draw) = channel();
        let one_at_a_time = one_painter_at_a_time(&device);
        let (painter_made, screens_made) = channel::<()>();
        let (window_made, window_painters) = channel::<()>();
        let hand_off = HandOff { one_at_a_time, painter_made, window_made: window_painters };
        self.window_made = Some(window_made);
        self.send(OutputMsg::NewDevice(NewDevice { device, queue, take_off, hand_off, draws }));
        if one_at_a_time {
            wait_for_painters(&screens_made, Painters::Screens, PAINTERS_WAIT, PAINTERS_SAID_EVERY);
        }
        screens_draw
    }

    /// Which live preview texture holds the newest picture, and how many have been drawn.
    pub fn live_preview(&self) -> (usize, u64) {
        self.live_preview.newest()
    }

    /// Shares the newest picture number and texture index with Remote Control, which reads the
    /// texture back on its own thread.
    pub fn live_preview_shared(&self) -> Arc<LivePreview> {
        self.live_preview.clone()
    }

    /// Why a screen (a window or an NDI source) is not showing what it was last asked to show,
    /// if one is not: the operator should know that the audience sees the picture before.
    pub fn undrawn(&self) -> Option<Undrawn> {
        Undrawn::from_code(self.live_preview.undrawn.load(std::sync::atomic::Ordering::Acquire))
    }

    /// The window has woken for the newest live preview: the next new one wakes it again.
    pub fn live_preview_woken(&self) {
        self.live_preview.woken();
    }

    /// Which of the stage screen's two preview textures (the targets after the audience's
    /// two) holds its newest picture, and how many have been drawn: the picture of the stage
    /// screen the window asked for with `OutputMsg::PreviewScreen`.
    pub fn live_stage_preview(&self) -> (usize, u64) {
        self.live_preview.newest_stage()
    }

    /// Whether the window was already listening for preview events.
    pub fn show_preview_in_window(&self, shown: bool) -> bool {
        self.live_preview.shown_in_window.swap(shown, std::sync::atomic::Ordering::AcqRel)
    }

    /// Never blocks. Returns false when the thread has ended and the message went nowhere.
    pub fn send(&self, msg: OutputMsg) -> bool {
        if matches!(msg, OutputMsg::Show(_) | OutputMsg::Overlay(_))
            && let Some(tee) = self.room_tee.lock().ok().and_then(|tee| tee.clone())
        {
            tee.take(&msg);
        }
        // A box following a main desk: what its own show has is not shown (`room::follow`), but for
        // its test pattern, over the main's picture (an admin's `test bars`: the admin overrides).
        if self.following()
            && matches!(
                msg,
                OutputMsg::Show(_) | OutputMsg::Overlay(_) | OutputMsg::Announcement(_) | OutputMsg::Backdrop(_)
            )
        {
            if let OutputMsg::Overlay(own) = &msg
                && let Some(shown) = self.over_followed().own(own)
            {
                return self.tx.send(OutputMsg::Overlay(shown)).is_ok();
            }
            return true;
        }
        // Noted, for what is cleared here should the screens take it off (`taken_off_layers`).
        if matches!(msg, OutputMsg::Show(_) | OutputMsg::Announcement(_) | OutputMsg::Overlay(_)) {
            let mut sent = self.sent.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match &msg {
                OutputMsg::Show(frame) => sent.frame = Some(frame.clone()),
                OutputMsg::Announcement(announcement) => {
                    sent.announcement = announcement.as_ref().map(|announcement| announcement.slide.id);
                }
                OutputMsg::Overlay(overlay) => sent.overlay = overlay.clone(),
                _ => {}
            }
        }
        self.tx.send(msg).is_ok()
    }

    /// What the main desk a box follows has on its screens: sent past the gate, and not noted as
    /// the box's own show's.
    pub fn send_followed(&self, msg: OutputMsg) -> bool {
        match msg {
            OutputMsg::Overlay(main) => {
                let shown = self.over_followed().main_came(main);
                self.tx.send(OutputMsg::Overlay(shown)).is_ok()
            }
            msg => self.tx.send(msg).is_ok(),
        }
    }

    fn over_followed(&self) -> std::sync::MutexGuard<'_, OverFollowed> {
        self.over_followed.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether this box follows a main desk now.
    pub fn following(&self) -> bool {
        self.following.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn set_following(&self, on: bool) {
        *self.over_followed() = OverFollowed::default();
        self.following.store(on, std::sync::atomic::Ordering::Release);
    }

    /// Hands each frame and overlay sent from now on to the rooms attached, or no longer.
    pub fn set_room_tee(&self, tee: Option<Arc<crate::room::link::Tee>>) {
        if let Ok(mut kept) = self.room_tee.lock() {
            *kept = tee;
        }
    }

    /// Whether the Announcements layer has something on it, as the screens were last told.
    pub fn holds_announcement(&self) -> bool {
        self.sent.lock().unwrap_or_else(std::sync::PoisonError::into_inner).announcement.is_some()
    }

    /// The layers to clear in the window now that the screens have taken off what they could
    /// not draw (`taken_off` has gone up): those that still hold what was taken off (see
    /// [`TakenOff`]).
    pub fn taken_off_layers(&self) -> Vec<sp_engine::Layer> {
        let taken = self.live_preview.taken_off_what.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let sent = self.sent.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        taken.layers(&sent)
    }

    /// What a screen's NDI output is doing now. `Off` while it is still starting.
    pub fn ndi_status(&self, screen: Uuid) -> NdiStatus {
        let entry = self
            .ndi_status
            .lock()
            .ok()
            .and_then(|all| all.iter().find(|(id, _)| *id == screen).map(|(_, entry)| entry.clone()));
        match entry {
            None => NdiStatus::Off,
            Some(NdiEntry::Refused(reason)) => NdiStatus::Failed(reason),
            Some(NdiEntry::Started(name, _, watch)) => match watch.state() {
                sp_ndi::State::Starting => NdiStatus::Off,
                sp_ndi::State::Sending => NdiStatus::On(name, watch.receivers()),
                sp_ndi::State::Failed(reason) => NdiStatus::Failed(reason),
            },
        }
    }

    /// A configured NDI source's current receivers and last completed report. An earlier
    /// sender's figures are left out while the output thread is starting its replacement.
    pub fn ndi_figures(&self, screen: Uuid, name: &str, rate: sp_ndi::Rate) -> (Option<u32>, Option<sp_ndi::Minute>) {
        let watch = self.ndi_status.lock().ok().and_then(|all| {
            all.iter().find_map(|(id, entry)| match entry {
                NdiEntry::Started(have, sending, watch) if *id == screen && have == name && *sending == rate => {
                    Some(watch.clone())
                }
                _ => None,
            })
        });
        watch.map_or((None, None), |watch| (watch.receivers(), watch.last_minute()))
    }

    /// True once the screens draw no more: the thread has ended, or it panicked too often and
    /// only holds its windows and sources as they are (see `hold`).
    pub fn is_finished(&self) -> bool {
        self.live_preview.stopped.load(std::sync::atomic::Ordering::Acquire) || self.thread_has_ended()
    }

    /// True once the thread has let go of its windows and sources and can be joined.
    pub fn thread_has_ended(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// How many times what was on screen has been taken off because the screens could not draw
    /// it (see `run`).
    pub fn taken_off(&self) -> u32 {
        self.live_preview.taken_off.load(std::sync::atomic::Ordering::Acquire)
    }

    /// How many times the room's waiting screen was dropped because the screens' thread
    /// panicked with nothing else on screen (see `room_screen::Kept::look`).
    pub fn waiting_dropped(&self) -> u32 {
        self.live_preview.waiting_dropped.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Asks the thread to stop.
    pub fn request_shutdown(&self) {
        // Said first, and not in the message: a thread that panics while it stops must not be
        // started again, or this would wait for it for good.
        self.live_preview.closing.store(true, std::sync::atomic::Ordering::Release);
        let _ = self.tx.send(OutputMsg::Shutdown);
    }

    /// Waits for the thread after asking it to stop.
    pub fn wait_for_shutdown(mut self) {
        // A thread still waiting for the window's painters (`one_painter_at_a_time`) is let go.
        self.window_made.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// What a screen shows: the picture behind, the slide, words over them, and the theme.
type Content = (Option<Picture>, Option<Arc<Slide>>, Option<Arc<Slide>>, Arc<Theme>, Option<Announcement>);

/// What the Announcements layer shows: a slide and the theme it is drawn with, and the video
/// playing in it, if one is: the name its box shows it under, and where its pictures come from.
#[derive(Clone)]
pub struct Announcement {
    pub slide: Arc<Slide>,
    pub theme: Arc<Theme>,
    pub video: Option<(String, sp_video::Frames)>,
    /// False once a slide has gone on screen: the screens that show slides leave the layer out
    /// (a lobby screen showing announcements and no slides keeps it) until it is started again.
    pub on_slide_screens: bool,
}

/// Whether a screen with this look shows what the Announcements layer has, which is on the screens
/// that show slides too, or not (`Announcement::on_slide_screens`).
pub(crate) fn announcements_on(look: &crate::screens::Look, on_slide_screens: bool) -> bool {
    look.announcements && (on_slide_screens || !look.slides)
}

impl Announcement {
    pub(crate) fn shows_on(&self, look: &crate::screens::Look) -> bool {
        announcements_on(look, self.on_slide_screens)
    }

    #[cfg(test)]
    fn for_screen(&self, look: &crate::screens::Look) -> Option<Self> {
        self.for_screen_using(look, &mut VoxliveFree::default())
    }

    /// The announcement as a screen with this look shows it. `plain` keeps the VoxLive-free
    /// slide and theme, so a screen that leaves VoxLive out reuses them at every draw instead of
    /// copying them again (which would also miss `plain_theme`'s cache).
    fn for_screen_using(&self, look: &crate::screens::Look, plain: &mut VoxliveFree) -> Option<Self> {
        if !self.shows_on(look) {
            return None;
        }
        let mut shown = self.clone();
        if !look.voxlive {
            (shown.slide, shown.theme) = plain.of(&self.slide, &self.theme);
        }
        Some(shown)
    }

    /// The name the video's pictures are shown under, if one plays.
    fn video_name(&self) -> Option<&str> {
        self.video.as_ref().map(|(name, _)| name.as_str())
    }

    /// The same slide drawn with the same theme: a change of where the video's pictures come
    /// from (FFmpeg taking it over) is not a new announcement.
    fn same_picture(&self, other: &Announcement) -> bool {
        Arc::ptr_eq(&self.slide, &other.slide) && Arc::ptr_eq(&self.theme, &other.theme)
    }
}

type SlideAndTheme = (Arc<Slide>, Arc<Theme>);

/// An announcement's slide and theme with VoxLive's live display boxes left out, made once for
/// the slide and theme it was made from.
#[derive(Default)]
struct VoxliveFree {
    made: Option<(SlideAndTheme, SlideAndTheme)>,
}

impl VoxliveFree {
    fn of(&mut self, slide: &Arc<Slide>, theme: &Arc<Theme>) -> (Arc<Slide>, Arc<Theme>) {
        if let Some(((from_slide, from_theme), (plain_slide, plain_theme))) = &self.made
            && Arc::ptr_eq(from_slide, slide)
            && Arc::ptr_eq(from_theme, theme)
        {
            return (plain_slide.clone(), plain_theme.clone());
        }
        let (mut plain_slide, mut plain_theme) = (slide.clone(), theme.clone());
        // Keep the announcement's layout and stacking intact while omitting its captions.
        let hide_captions = |objects: &mut [sp_model::Object]| {
            for object in objects.iter_mut().filter(|object| crate::is_voxlive_box(object)) {
                object.hidden = true;
            }
        };
        if crate::shows_voxlive_display(&plain_slide.objects) {
            hide_captions(&mut Arc::make_mut(&mut plain_slide).objects);
        }
        if let Some(template) = plain_theme.template_for(&plain_slide)
            && crate::shows_voxlive_display(&template.objects)
        {
            let id = template.id;
            if let Some(template) = Arc::make_mut(&mut plain_theme).all_templates_mut().find(|t| t.id == id) {
                hide_captions(&mut template.objects);
            }
        }
        self.made = Some(((slide.clone(), theme.clone()), (plain_slide.clone(), plain_theme.clone())));
        (plain_slide, plain_theme)
    }
}

/// A window a screen is drawn in.
/// A fade under way in one window: the two whole pictures it goes between, and, when the fade
/// is cached, a texture of each (see `Output::cache_sides`). A cached fade draws each slide once
/// and then only blends the two textures, with the same `transition` as one that is not cached,
/// which draws both slides again at every step.
///
/// A fade between two slides over the same playing video keeps them another way (`over`, see
/// `Output::sides_over_video`): each slide's own part in a texture, blended over each of the
/// video's pictures, which goes on moving below.
struct Fade {
    from: vello::Scene,
    to: vello::Scene,
    cache: Option<(sp_render::CachedSide, sp_render::CachedSide)>,
    over: Option<OverVideo>,
    /// On a display's planes, a fade in which the video on its own plane goes
    /// (`Output::video_leaves_plane`): the slide that was kept over it, and the new picture
    /// whole. `None` everywhere else.
    leaves: Option<(sp_render::CachedSide, sp_render::CachedSide)>,
    /// On a display's planes, a dissolve in which another video takes the place of the one on
    /// the screen's plane (`Output::video_follows_on_plane`): no step is drawn until the new
    /// video's first picture is taken, which sets the fade up over that video's own plane
    /// (`Output::video_comes_on_plane`). False everywhere else.
    waits_for_video: bool,
}

/// A dissolve from one video to another on a display's planes, with the first video's last
/// picture on a plane of its own (`OverVideo::kept_below`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct KeptBelow {
    /// The two slides are one and the same picture: no step mixes them.
    same: bool,
    /// Its first step has been shown.
    begun: bool,
}

/// The two slides of a fade over a playing video, each kept in a texture above the video.
struct OverVideo {
    /// The slide the fade starts from: the one the screen drew over each picture of the video
    /// until now (`Output::steady_scene`), or the one a fade cut short was going to.
    from: sp_render::CachedSide,
    /// The slide it goes to, drawn once, which is kept over the video when the fade has ended.
    to: Steady,
    /// On a display's planes, a dissolve from another video to this one in which that video's
    /// last picture stays on a plane of its own under the two slides
    /// (`Output::keep_left_video`). `None` everywhere else.
    kept_below: Option<KeptBelow>,
}

/// The two pictures a fade goes between, for `Output::cache_sides`: the scenes, and the texture
/// the picture it starts from is painted in already, when there is one (a window's own).
struct Sides<'a> {
    from: Before<'a>,
    to: &'a vello::Scene,
}

/// The whole picture a fade starts from: its scene, and the texture it is painted in already,
/// when there is one.
#[derive(Clone, Copy)]
struct Before<'a> {
    scene: &'a vello::Scene,
    painted: Option<&'a wgpu::Texture>,
}

impl Before<'_> {
    /// The picture kept in a texture of its own: copied where it is painted already at this size,
    /// or painted. Painted on the processor, it is the picture painted before, kept there (or
    /// painted again from its scene): a copy made on the GPU would have only the GPU hold its
    /// pixels, and the renderer there paint what is drawn from it.
    fn cache(
        self,
        painter: &mut Painter,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        w: u32,
        h: u32,
    ) -> Result<sp_render::CachedSide, sp_render::PaintError> {
        let painted = self.painted.filter(|_| !painter.paints_on_processor());
        match painted.filter(|painted| (painted.width(), painted.height()) == (w, h)) {
            Some(painted) => painter.cache_copy(device, queue, painted),
            None => painter.cache_whole(device, queue, self.scene, w, h),
        }
    }
}

/// The slide above a playing video, kept in a texture (see `Output::steady_scene`).
struct Steady {
    id: Uuid,
    size: (u32, u32),
    /// The picture of the video that the part below the slide was made with.
    video: Picture,
    side: sp_render::CachedSide,
    /// What the part below the slide is drawn from: a fade to another slide draws it once for
    /// both only when the other's is the same.
    under: sp_render::UnderOf,
    /// What the slide's texture was painted from, never drawn again (`lay_steady` asks whether it
    /// draws anything at all): it holds the slide's pictures, so the pictures kept for slides (`sp_render`'s `pictures.rs`) know them to be
    /// in use for as long as the texture is shown, and don't let them go to make room. It
    /// shares their pixels, and so takes no memory of its own to speak of.
    over: vello::Scene,
}

/// What a window is shown: a scene painted by the renderer, the plain blend of the two sides of
/// a cached fade (`sp_render::FadeBlend`), or that blend of two slides kept over a playing video,
/// laid over the video's newest picture (`Output::paint_over_video`).
enum Draw<'a> {
    Scene(&'a vello::Scene),
    /// The scene of a slide kept over a playing video (`Output::steady_scene`): painted as any
    /// scene is, but a screen on a display's planes shows the kept slide over the video's own
    /// plane instead.
    Laid(&'a vello::Scene),
    Blend(&'a sp_render::CachedSide, &'a sp_render::CachedSide, sp_render::Weights),
    /// (With what lies under both slides, by which it may be shown without the renderer.)
    Over(
        &'a sp_render::CachedSide,
        &'a sp_render::CachedSide,
        sp_render::Weights,
        &'a sp_render::UnderOf,
        /// (And, in a dissolve from another video, that video's last picture on a plane of
        /// its own under both: `OverVideo::kept_below`. The step is given it here, since the
        /// fade is out of its screen's hands while one of its steps is shown.)
        #[cfg_attr(not(target_os = "linux"), expect(dead_code))]
        Option<KeptBelow>,
    ),
    /// A step of a fade from a slide kept over a video on a display's plane to a whole picture
    /// without that video (`Fade::leaves`): only a screen on planes is given one.
    Leave(
        #[cfg_attr(not(target_os = "linux"), expect(dead_code))] &'a sp_render::CachedSide,
        &'a sp_render::CachedSide,
        #[cfg_attr(not(target_os = "linux"), expect(dead_code))] sp_render::Weights,
    ),
}

impl Fade {
    /// Lets go of the pictures the fade kept: it goes on from its two slides, painted. Where the
    /// one it starts from shows a video that has left (its last picture was on a plane of its own,
    /// never painted), it goes on with the new picture, whole: painted, that video would be black,
    /// or an old picture of itself.
    fn let_go(&mut self) {
        let kept_below = self.over.take().is_some_and(|over| over.kept_below.is_some());
        let video_left = self.leaves.take().is_some() || kept_below;
        self.cache = None;
        if video_left {
            self.from = self.to.clone();
        }
    }

    /// The two textures and weights to blend, for a cached fade whose kind is a plain sum of its
    /// two pictures (`sp_render::blend_weights`); `None` when the renderer must draw it.
    fn blend(
        &self,
        look: sp_model::Transition,
        amount: f32,
    ) -> Option<(&sp_render::CachedSide, &sp_render::CachedSide, sp_render::Weights)> {
        let (from, to) = self.cache.as_ref()?;
        Some((from, to, sp_render::blend_weights(look.kind, amount)?))
    }

    /// A step of the fade as one pass over textures, when it can be drawn so: two slides kept
    /// over a playing video, or two whole pictures whose kind of fade is a plain sum of them.
    fn plain(&self, look: sp_model::Transition, amount: f32) -> Option<Draw<'_>> {
        if let Some(over) = &self.over {
            let weights = sp_render::blend_weights(look.kind, amount)?;
            return Some(Draw::Over(&over.from, &over.to.side, weights, &over.to.under, over.kept_below));
        }
        if let Some((from, to)) = &self.leaves {
            return Some(Draw::Leave(from, to, sp_render::blend_weights(look.kind, amount)?));
        }
        self.blend(look, amount).map(|(from, to, weights)| Draw::Blend(from, to, weights))
    }

    /// A step of a see-through screen's fade whose two sides are kept painted on clear
    /// (`Output::cache_sides`, for a screen on a display's planes): the two pictures and their
    /// shares, which the planes show by their alphas with nothing painted (`StepRoad::Planes`).
    /// Every kind of fade is one here, as `sp_render::see_through_transition` draws them all.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn clear_step(&self, look: sp_model::Transition, amount: f32) -> Option<Draw<'_>> {
        let (from, to) = self.cache.as_ref()?;
        Some(Draw::Blend(from, to, sp_render::see_through_weights(look.kind, amount)))
    }

    /// The end of a fade between two slides kept over a playing video: the new slide alone over
    /// the video, whatever kind the fade was.
    fn over_ended(&self) -> Option<Draw<'_>> {
        let over = self.over.as_ref()?;
        let whole = sp_render::Weights { from: 0.0, to: 1.0, plus: [0.0; 3] };
        Some(Draw::Over(&over.from, &over.to.side, whole, &over.to.under, over.kept_below))
    }

    /// The picture `amount` of the way through the fade, as a scene to paint. (Two slides kept
    /// over a video are not drawn from their textures here: the renderer would have to hold
    /// both, each as large as the screen, in its own texture of pictures.)
    fn mixed(&self, look: sp_model::Transition, amount: f32, w: u32, h: u32) -> vello::Scene {
        match &self.cache {
            Some((from, to)) => {
                sp_render::transition(look.kind, look.direction, from.scene(), to.scene(), amount, w, h)
            }
            None => sp_render::transition(look.kind, look.direction, &self.from, &self.to, amount, w, h),
        }
    }
}

/// A fade under way in an NDI picture (one of `ndi_groups`), at NDI's size: the sources and the
/// DeckLink outputs it goes to are sent the fade the windows show.
struct NdiFade {
    /// The screen the picture is drawn for.
    of: Uuid,
    fade: Fade,
    /// `Output::video_moves` when the picture faded to was built: a new picture of a video since
    /// then builds it again, when it is next drawn.
    built: u64,
    /// The picture faded to is a window's too, still to be drawn (`Output::finish_ndi_sides`).
    to_come: bool,
}

/// A drawing of the screens whose windows are still to be drawn (`Output::windows_behind`):
/// whether it shows a new picture, and how far a fade it cuts short had got. With them, what a
/// window will show first in this drawing is known before it is drawn (`Output::window_fades`).
#[derive(Clone, Copy)]
struct Behind {
    new_picture: bool,
    amount: Option<f32>,
}

/// What a fade drew, for the log line it ends with: when it began, its steps in the windows,
/// whether any window's were from textures (and whether from two slides kept over a playing
/// video), and how many drawings went to NDI and DeckLink.
#[derive(Clone, Copy)]
struct FadeDrawn {
    since: Instant,
    /// When the drawing the fade began in was asked for (the operator's key, as the screens'
    /// thread heard of it: `Output::drawing_asked`).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    asked: Instant,
    /// On a display's planes: how long after `asked` the fade's first step was on the display,
    /// by the display's own stamp of that refresh (`Output::first_step_shown`).
    first_shown: Option<Duration>,
    /// And how long after `asked` that step was worked out for (`Output::step_lands_in`).
    first_aimed: Option<Duration>,
    steps: u32,
    cached: bool,
    over: bool,
    /// A see-through screen's steps were its display's planes' alphas (`StepRoad::Planes`).
    alphas: bool,
    sent: u32,
    /// On displays' planes: how many of videos' pictures the planes had shown, and how many
    /// had been passed over, when the fade began (`Output::plane_counts`).
    planes: Option<(u64, u64)>,
}

/// What a fade's log line says of the video on a display's plane meanwhile: how many of its
/// pictures the display showed during the fade and how many were passed over, from the counts
/// as the fade began and as it ended. Nothing for a fade during which no picture came.
fn fade_plane_words(began: Option<(u64, u64)>, ended: Option<(u64, u64)>) -> String {
    match (began, ended) {
        (Some((shown, missed)), Some((shown_now, missed_now))) if shown_now > shown || missed_now > missed => format!(
            "; a video's own plane showed {} pictures meanwhile, {} passed over",
            shown_now.saturating_sub(shown),
            missed_now.saturating_sub(missed)
        ),
        _ => String::new(),
    }
}

/// What a fade's log line says of when its first step was on a display shown through its
/// planes; nothing where no such display said.
fn first_step_words(first_shown: Option<Duration>, first_aimed: Option<Duration>) -> String {
    let ms = |after: Duration| after.as_secs_f64() * 1000.0;
    match (first_shown, first_aimed) {
        (None, _) => String::new(),
        (Some(shown), None) => {
            format!("; its first step was on the display {:.0} ms after it was asked for", ms(shown))
        }
        (Some(shown), Some(aimed)) => format!(
            "; its first step was on the display {:.0} ms after it was asked for (worked out for {:.0} ms after)",
            ms(shown),
            ms(aimed)
        ),
    }
}

/// What the log says of a new picture cut in on a display shown through its planes: how long
/// after it was asked for it was on the display, by the display's own stamp of that refresh,
/// and how long after it was asked for the display was handed it (the rest is the wait for the
/// refresh).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn cut_shown_words(shown: Duration, handed: Duration) -> String {
    let ms = |after: Duration| after.as_secs_f64() * 1000.0;
    format!(
        "A cut was on the display {:.0} ms after it was asked for (handed to the display {:.0} ms after)",
        ms(shown),
        ms(handed)
    )
}

/// How a step of a screen's fade is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepRoad {
    /// From what the fade keeps, where its kind is a plain sum of its two pictures
    /// (`Fade::plain`); painted from the two slides where it keeps nothing or is no such sum.
    Kept,
    /// A see-through screen on a display's planes: its two pictures, kept painted on clear,
    /// each on a plane of its own, and only the planes' alphas changed (`Fade::clear_step`).
    Planes,
    /// A see-through screen anywhere else: the true cross-fade of its two slides, painted
    /// whole at every step (`sp_render::see_through_transition`).
    Painted,
}

/// What decides how a step of a screen's fade is shown (`step_road`).
#[derive(Clone, Copy)]
struct StepFacts {
    /// The screen is see-through.
    see_through: bool,
    /// It is on a display's planes, which fade two see-through pictures by their alphas
    /// (`fades_clear`), and the fade keeps its two sides as the pixels they show
    /// (`Output::steps_clear_on_planes`).
    clear_on_planes: bool,
    /// The fade keeps its two pictures for the plane above a video on a plane of its own (two
    /// slides over the video, or a fade in which the video comes or goes).
    over_video: bool,
}

/// A see-through screen's fade is the planes' alphas wherever the planes can show it so. Until
/// now every step of a see-through screen's fade was painted whole, also where its two sides
/// were kept painted for the planes: 135 ms a step on a Raspberry Pi 5 at 1080p, so a dissolve
/// of 0.4 s showed 4 pictures, the first of them 160 ms after the key.
///
/// Over a video on its own plane, a see-through screen's fade is stepped as a solid screen's
/// is: its two pictures mixed into the plane above the video's.
fn step_road(facts: StepFacts) -> StepRoad {
    match (facts.see_through && !facts.over_video, facts.clear_on_planes) {
        (false, _) => StepRoad::Kept,
        (true, true) => StepRoad::Planes,
        (true, false) => StepRoad::Painted,
    }
}

/// How long the screens wait for the frame that follows an overlay with another message, prop
/// or copyright line. The window sends such an overlay and then the frame that shows it
/// (`App::refresh_output`), which takes it some milliseconds to put together (5 to 10 on a
/// Raspberry Pi 5). A screens' thread that was woken by the overlay alone drew it at once, as
/// any change that is no new picture is drawn, and the frame that came after asked for a fade
/// from that picture to itself: the message cut in. It did so whenever the thread was idle
/// enough to wake between the two, most often with a video on a display's plane, which leaves
/// it little to do. With the two taken together the message fades in as the frame asks.
const SHOW_FOLLOWS: Duration = Duration::from_millis(100);

/// Whether an overlay the screens are told is one the window sends a frame after
/// (`SHOW_FOLLOWS`): its message, its props or its copyright line are others. (Timers, the
/// stage message and the clock change with no frame.)
fn overlay_brings_show(was: &Overlay, now: &Overlay) -> bool {
    was.message != now.message || was.props != now.props || was.copyright != now.copyright
}

/// What decides whether a video is shown under a screen's slide as far as the screen being
/// see-through goes (`under_clear`).
#[derive(Clone, Copy)]
struct UnderClear {
    /// How the screen's colours are sent, for a see-through one.
    see_through: Option<crate::screens::Alpha>,
    /// The screen is shown through a display's planes.
    on_planes: bool,
    /// The screen's look covers some of its edges.
    edges_covered: bool,
    /// The frame's video is an announcement's that stands in for the media behind the slide.
    stands_in: bool,
}

/// A solid screen shows the video behind its slide. A see-through one leaves the media behind
/// the words out, so only an announcement's video that stands in for it is under its slide,
/// and only on a display's planes with its colours sent multiplied by their alpha, which is how
/// a plane shows them. Covered edges are cut clear from a see-through screen's whole picture,
/// not from the slide's part alone: a screen with any is painted whole.
fn under_clear(road: UnderClear) -> bool {
    match road.see_through {
        None => true,
        Some(crate::screens::Alpha::Straight) => false,
        Some(crate::screens::Alpha::Premultiplied) => road.on_planes && !road.edges_covered && road.stands_in,
    }
}

/// What decides whether a screen on a display's planes fades two see-through pictures by the
/// planes' alphas (`fades_clear`).
#[derive(Clone, Copy)]
struct ClearRoad {
    /// How the screen's colours are sent, for a see-through one.
    see_through: Option<crate::screens::Alpha>,
    /// Another screen shows this one's key from this screen's own picture: a key in a window
    /// or on a display opened by itself. (A key opened beside its fill as one pair,
    /// `sp_kms::Screen::open_pair`, is no such screen: its planes are set in the fill's commits.)
    key_from_picture: bool,
    /// The slides are painted on the processor, so a picture's pixels are there to be shown.
    on_processor: bool,
    /// The display has a second plane, and the lower one's alpha can be set.
    planes_blend: bool,
}

/// Whether such a screen's fade is two kept pictures and the planes' alphas, or why not, in
/// the log's words.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn fades_clear(road: ClearRoad) -> Result<(), &'static str> {
    match road.see_through {
        None => return Err("the screen is not see-through"),
        Some(crate::screens::Alpha::Straight) => {
            return Err("its colours are sent straight (a plane shows them multiplied by their alpha)");
        }
        Some(crate::screens::Alpha::Premultiplied) => {}
    }
    if road.key_from_picture {
        Err("another screen shows its key on a display of its own, made from this screen's picture")
    } else if !road.on_processor {
        Err("slides are painted on the GPU on this computer")
    } else if !road.planes_blend {
        Err("the display has no second plane, or the lower one's alpha can't be set")
    } else {
        Ok(())
    }
}

/// How a fade was drawn, for the log line it ends with.
fn fade_road_words(cached: bool, over: bool, alphas: bool) -> &'static str {
    match (over, cached, alphas) {
        (true, ..) => "from textures of the two slides, over the video's pictures",
        (false, true, true) => "the two slides' pictures on two of the display's planes, by the planes' alphas",
        (false, true, false) => "from textures of the two slides",
        (false, false, _) => "from the slides",
    }
}

/// What decides whether a fade between two slides over a playing video is drawn from textures
/// of the two slides (`Output::sides_over_video`).
#[derive(Clone, Copy)]
struct OverVideoRoad {
    /// The switch is on (`fade_cache_wanted`).
    switch: bool,
    /// The GPU was too slow with a picture of this drawing.
    slow: bool,
    kind: sp_model::TransitionKind,
    /// The screen shows a slide over the video and nothing else that moves (`steady_allowed`).
    allowed: bool,
    /// The slide shown until now is kept in a texture for this screen at this size.
    kept_here: bool,
    /// The video playing is the one that slide was kept over.
    same_video: bool,
}

/// Whether a step of a fade failed for good: the renderer could not draw it, or its display would
/// not take its planes. (One the display or the GPU was too slow for is tried again.) The fade's
/// kept pictures are then let go and it goes on from its two slides, one picture on one plane. A
/// fade all of whose steps fail so is paced, not spun.
fn step_never_drawn(drawn: Result<(), Why>) -> bool {
    matches!(drawn, Err(Why::Failed | Why::Refused))
}

/// Whether the slide's part over a video is painted ahead while the video opens
/// (`OutputMsg::VideoOpening`): the window side says one is opening, none of its pictures
/// has come, and a screen would show it on a display plane of its own under that part.
/// (`has_picture` is of the video in the frame. While another video plays on until the one
/// opening has its first picture, `another_plays`, that picture is the other video's.)
fn paints_for_opening(opening: bool, has_picture: bool, another_plays: bool, onto_planes: bool) -> bool {
    opening && (!has_picture || another_plays) && onto_planes
}

/// True when such a fade is drawn from textures: only the kinds that are a plain sum of their
/// two pictures (the rest are drawn from the slides, as before), from a slide already kept over
/// this same video for this screen. A video that starts, stops or changes with the slide, and
/// anything else moving on the screen, leaves the fade drawn from the slides.
fn fades_over_video(road: OverVideoRoad) -> bool {
    road.switch
        && !road.slow
        && sp_render::blend_weights(road.kind, 0.5).is_some()
        && road.allowed
        && road.kept_here
        && road.same_video
}

/// Where a screen's pictures are shown.
enum Onto {
    Window(InWindow),
    /// With no window system: on the display hardware's own planes (`output/planes.rs`).
    #[cfg(target_os = "linux")]
    Planes(Box<planes::OnPlanes>),
    /// For the tests: what becomes of the next pictures handed to it. Any after those is shown.
    #[cfg(test)]
    Aid(std::collections::VecDeque<Handed>),
}

impl Onto {
    /// The window, of a screen shown in one.
    fn window(&mut self) -> Option<&mut InWindow> {
        match self {
            Onto::Window(window) => Some(window),
            #[cfg(target_os = "linux")]
            Onto::Planes(_) => None,
            #[cfg(test)]
            Onto::Aid(_) => None,
        }
    }

    /// Whether it is the display's own planes.
    fn on_planes(&self) -> bool {
        !matches!(self, Onto::Window(_))
    }
}

/// A screen's window, as the thread draws into it.
struct InWindow {
    /// The window's surface, and its next picture to draw into, asked for on a thread of its
    /// own (see `output/next_picture.rs`).
    next: NextPicture,
    /// What copies the painted picture into the window's, shared by the windows of its format.
    blitter: Arc<wgpu::util::TextureBlitter>,
    /// What lays the X over the window's picture (see `close_button`), shared likewise.
    close_mark: Arc<sp_render::CloseMark>,
}

struct Target {
    id: Uuid,
    /// The screen's name when its window opened, for the log.
    name: String,
    /// Where its pictures are shown: a window, or the display's own planes.
    onto: Onto,
    config: wgpu::SurfaceConfiguration,
    /// The part of the window its picture goes into, when that is not the whole of it: left,
    /// top, width and height, inside it (see `Output::settle_parts`).
    part: Option<[u32; 4]>,
    /// What a see-through screen's picture, or a key, is shown through in place of the
    /// blitter: made the first time one is shown, and again if it must show another way.
    pass: Option<SolidPass>,
    /// The texture its pictures are painted into. (A screen on planes has one of its size only
    /// once a picture of its is painted on the GPU: see `Target::in_texture`.)
    texture: wgpu::Texture,
    /// The picture now in the window in full, kept so the next one can fade in over it.
    shown: Option<vello::Scene>,
    /// A fade under way: the picture it started from and the one it ends at.
    fade: Option<Fade>,
    /// What those pictures, and so the one in the texture, may hold of the room's code.
    code: CodeKept,
    /// False when setting the window's surface up failed (the GPU too busy, say); it is tried
    /// again before each frame, and the window is skipped until it works.
    configured: bool,
    /// A picture for this window that could not be drawn: said in the log once while it lasts,
    /// not for every picture.
    trouble: crate::applog::Lasting,
    /// What it owes, when it doesn't show what it was last asked to.
    debt: Debt,
    /// Since when the window has been passed over, its next picture not having come in time
    /// (see `output/next_picture.rs`), and whether the log has been told: it is, once the
    /// picture is as late as a display keeping up never is.
    passed_over: Option<Instant>,
    passed_over_said: bool,
    /// The X the window is to show over its picture, and the X it last showed (see
    /// `close_button`).
    close: Option<crate::close_button::Drawn>,
    close_shown: Option<crate::close_button::Drawn>,
    /// How many times the X as it is now couldn't be shown (see `CLOSE_TRIES`).
    close_tries: u8,
    /// The window said it has no size, as a minimised one does on Windows (`Output::resize`):
    /// until it says a real one it is shown nothing and owes nothing, as a covered window.
    minimised: bool,
    /// Testing aid: SOFTPRESENTER_OUTPUT_PANIC's `present` (see `PretendPanic`): the thread
    /// panics with this window's next picture in hand.
    pretend_panic: bool,
    /// The window's next picture has been taken from the window system and not yet shown: a
    /// panic then lets it go, and the log says so (see `run`).
    picture_in_hand: bool,
}

impl Target {
    /// How wide its pictures are painted: as the window or display, or the part of it used.
    fn wide(&self) -> u32 {
        self.part.map_or(self.config.width, |[_, _, wide, _]| wide)
    }

    /// How high its pictures are painted.
    fn high(&self) -> u32 {
        self.part.map_or(self.config.height, |[_, _, _, high]| high)
    }

    /// True when the window shows the picture it was last given: painted, and its window set up
    /// and not passed over. A drawing that leaves it out then leaves it right.
    fn up_to_date(&self) -> bool {
        self.configured && self.passed_over.is_none() && !self.debt.owes() && self.shown.is_some()
    }

    /// True when a drawing that has no cause of its own to draw the screen leaves it right by
    /// leaving it out: it is up to date, or what it owes has its own next try still to come
    /// ([`Debt`]). Drawn with every such drawing instead, a display that refused for good was
    /// tried with each picture of a video on another screen, and at each second of a stage
    /// screen's clock, not now and then.
    fn may_be_left_out(&self, now: Instant) -> bool {
        // (A minimised window is shown nothing: whatever it lacks, it is drawn when it has a size.)
        self.minimised || self.up_to_date() || self.debt.again_at().is_some_and(|at| at > now)
    }

    /// Whether `texture` holds the picture the screen shows: always for a window; for a screen
    /// on planes only while its newest picture was painted on the GPU (one painted on the
    /// processor goes to the display with no texture). Whatever makes another picture from the
    /// texture (a fade's start, an NDI picture, a key) asks first.
    fn in_texture(&self) -> bool {
        match &self.onto {
            Onto::Window(_) => true,
            #[cfg(target_os = "linux")]
            Onto::Planes(planes) => planes.in_texture,
            #[cfg(test)]
            Onto::Aid(_) => true,
        }
    }
}

/// A copy of the picture a video lends, to draw: its pixels as they are, in whichever order
/// their bytes come (the GPU reads either), so copying is all the work there is.
pub(crate) fn copied(lent: &sp_video::Lent<'_>) -> Option<Picture> {
    Picture::from_rows(lent.width, lent.height, lent.bytes, lent.bytes_per_row, pixel_order(lent.order), lent.opaque)
}

/// The picture a playing video lends, sent into its texture on the GPU (made, or made again for
/// another size), to draw as the media: four-byte pixels as they are, a copy where that can't be
/// done, or a video's planes, which the GPU turns into colours.
fn into_texture(
    lending: sp_video::Lending<'_>,
    painter: &mut Painter,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    video_texture: &mut Option<MovingPicture>,
    making: &mut Duration,
) -> Option<Picture> {
    let lent = match lending {
        sp_video::Lending::Rows(lent) => lent,
        sp_video::Lending::Planes(planes) => {
            return planes_into_texture(planes, painter, device, queue, video_texture, making);
        }
        // (A picture packed a decoder's own way lies in a display's memory, which only Linux's
        // displays have: made plain before it comes here, `VideoRoom::show_in_texture`.)
        sp_video::Lending::Packed(_) => return None,
    };
    // The GPU draws each pixel's fourth byte as its alpha. A picture shown opaque whatever those
    // bytes say goes there as it is only when every one is full (as the system's player decodes
    // all but a video with clear parts); a picture where one isn't is drawn from a copy made
    // opaque.
    if lent.opaque && !lent.fourth_bytes_full() {
        return copied(lent);
    }
    let order = pixel_order(lent.order);
    // The video's first picture, or one of another size than its last: a new texture.
    if !video_texture.as_ref().is_some_and(|kept| kept.fits(lent.width, lent.height, order)) {
        let began = Instant::now();
        *video_texture = painter.moving_picture(device, lent.width, lent.height, order);
        *making = began.elapsed();
    }
    video_texture
        .as_ref()
        .filter(|kept| painter.show_rows(queue, kept, lent.bytes, lent.bytes_per_row))
        .map(MovingPicture::picture)
        // A picture too large for a texture is drawn from a copy.
        .or_else(|| copied(lent))
}

/// A video's planes, sent to the GPU, which turns them into colours in the moving picture's
/// texture (made, or made again for another size). `None` when it could not be done (planes
/// too large for a texture, which FFmpeg is never asked for). How long a new texture took to
/// make is put in `making`.
fn planes_into_texture(
    planes: &sp_video::Planes<'_>,
    painter: &mut Painter,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    video_texture: &mut Option<MovingPicture>,
    making: &mut Duration,
) -> Option<Picture> {
    let (width, height) = (planes.width, planes.height);
    let order = sp_render::PixelOrder::Rgba;
    if !video_texture.as_ref().is_some_and(|kept| kept.fits(width, height, order)) {
        let began = Instant::now();
        *video_texture = painter.moving_picture(device, width, height, order);
        *making = began.elapsed();
    }
    let sent = render_planes(planes);
    video_texture.as_ref().filter(|kept| painter.show_planes(device, queue, kept, &sent)).map(MovingPicture::picture)
}

fn render_planes<'a>(planes: &sp_video::Planes<'a>) -> sp_render::YuvPlanes<'a> {
    sp_render::YuvPlanes {
        width: planes.width,
        height: planes.height,
        luma: planes.luma,
        luma_row: planes.width as usize,
        chroma: match planes.chroma {
            sp_video::Chroma::Interleaved(bytes) => sp_render::YuvChroma::Interleaved(bytes),
            sp_video::Chroma::Separate { cb, cr } => sp_render::YuvChroma::Separate { cb, cr },
        },
        chroma_row: planes.chroma_row(),
        colours: yuv_colours(planes.colours),
    }
}

/// The colours a video's planes stand for, as the GPU's pass takes them.
pub(crate) fn yuv_colours(colours: sp_video::Colours) -> sp_render::YuvColours {
    let matrix = match colours.matrix {
        sp_video::Matrix::Bt601 => sp_render::YuvMatrix::Bt601,
        sp_video::Matrix::Bt709 => sp_render::YuvMatrix::Bt709,
        sp_video::Matrix::Fcc => sp_render::YuvMatrix::Fcc,
        sp_video::Matrix::Smpte240 => sp_render::YuvMatrix::Smpte240,
        sp_video::Matrix::Bt2020 => sp_render::YuvMatrix::Bt2020,
    };
    sp_render::YuvColours { matrix, full_range: colours.full_range }
}

/// The picture a playing video's decoder made, as a GPU texture over the decoder's own memory,
/// drawn as the media: the GPU turns it into the moving picture's texture (made, or made again
/// for another size) without the CPU touching a pixel, turned on the way as the video's file says
/// (`turn`): from there on it is a picture like any other. `None` when the texture could not be
/// shown.
#[cfg(target_os = "macos")]
fn decoded_into_texture(
    texture: wgpu::Texture,
    turn: Option<sp_video::Turn>,
    painter: &mut Painter,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    video_texture: &mut Option<MovingPicture>,
) -> Option<Picture> {
    let filed = (texture.width(), texture.height());
    let (width, height) = turn.map_or(filed, |turn| turn.size(filed));
    let turn = turn.map(render_turn);
    let order = sp_render::PixelOrder::Bgra;
    if !video_texture.as_ref().is_some_and(|kept| kept.fits(width, height, order)) {
        *video_texture = painter.moving_picture(device, width, height, order);
    }
    video_texture
        .as_ref()
        .filter(|kept| painter.show_texture(device, queue, kept, texture, turn))
        .map(MovingPicture::picture)
}

#[cfg(target_os = "macos")]
fn render_turn(turn: sp_video::Turn) -> sp_render::Turn {
    let sp_video::Turn { swapped, from_right, from_bottom } = turn;
    sp_render::Turn { swapped, from_right, from_bottom }
}

/// The capture texture used by this painter, with the last frame it tried to upload.
#[derive(Default)]
struct CaptureDrawn {
    arrived: Option<Instant>,
    /// Which AirPlay device's it is (`capture_frames::shows`).
    device: u64,
    moving: Option<MovingPicture>,
    picture: Option<Picture>,
    road: Option<CaptureRoad>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptureRoad {
    Nv12(sp_video::Colours),
    Rows,
    #[cfg(target_os = "macos")]
    Metal,
}

impl CaptureRoad {
    fn words(self) -> String {
        match self {
            Self::Nv12(colours) => {
                let matrix = if colours.matrix == sp_video::Matrix::Bt709 { "BT.709" } else { "BT.601" };
                let range = if colours.full_range { "full" } else { "limited" };
                format!("NV12 ({matrix}, {range} range)")
            }
            Self::Rows => "copied RGB pixels".to_owned(),
            #[cfg(target_os = "macos")]
            Self::Metal => "IOSurface BGRA through Metal".to_owned(),
        }
    }
}

/// The pages of web page boxes that leave the screens, or come back on, as the frame changes
/// from `was` to `now`: each lends its picture again (`sp_video::Frames::lend_again`). A box's
/// picture is forgotten as it leaves, and a page that hasn't changed gives no new one, so
/// without this a box came back on empty and stayed so until its page moved (the PC showed it:
/// next and back, or a clear and the slide again). The operator's window, which takes the
/// page's pictures once its box has left the screens, lost it the same way.
fn pages_to_lend_again<'a>(
    was: &'a [(String, sp_video::Frames)],
    now: &'a [(String, sp_video::Frames)],
) -> impl Iterator<Item = &'a sp_video::Frames> {
    let left = was.iter().filter(|(file, _)| !now.iter().any(|(still, _)| still == file));
    let came = now.iter().filter(|(file, _)| !was.iter().any(|(before, _)| before == file));
    left.chain(came).filter(|(file, _)| sp_render::is_web_key(file)).map(|(_, frames)| frames)
}

/// How often the slide kept over the playing video is made again for a video above it
/// (`Output::over_moved`), said in the log every few seconds: how many pictures a second that
/// video is shown at, while the one behind goes on by itself on its plane.
#[derive(Default)]
struct OverMade {
    since: Option<Instant>,
    times: u32,
}

impl OverMade {
    /// The slide was made again at `now`. The line to say, every [`OVER_MADE_SAID`].
    fn add(&mut self, now: Instant) -> Option<String> {
        // A count left from the last time a video played above the slide is not carried on.
        let since = match self.since {
            Some(since) if now.saturating_duration_since(since) < OVER_MADE_SAID * 2 => since,
            _ => {
                (self.since, self.times) = (Some(now), 0);
                return None;
            }
        };
        self.times += 1;
        let took = now.saturating_duration_since(since);
        if took < OVER_MADE_SAID {
            return None;
        }
        let line = format!(
            "The slide over the playing video was made again {} times in {:.1} s ({:.0} a second), for the pictures of a video above it",
            self.times,
            took.as_secs_f64(),
            f64::from(self.times) / took.as_secs_f64()
        );
        (self.since, self.times) = (Some(now), 0);
        Some(line)
    }
}

/// How often `OverMade` says its count.
const OVER_MADE_SAID: Duration = Duration::from_secs(5);

/// The picture last made for each video or page playing in a box (and for the Announcements
/// layer's video), by the name it is shown under: a video's next picture is written into the
/// texture of its last one (`Painter::picture_from_planes_again`) instead of into a new one
/// each time. One for each name, so two boxes with different videos never share a texture, and
/// only while its box plays: the picture of one that has left is let go here when its box is
/// forgotten (and at the next look at the videos, whichever way it left), and its texture goes
/// with the last scene drawn with it. All are let go as a fade begins (`draw_now`): the side
/// being left keeps the pictures it was built with.
struct BoxPictures<P> {
    kept: Vec<(String, P)>,
}

impl<P> BoxPictures<P> {
    fn new() -> BoxPictures<P> {
        BoxPictures { kept: Vec::new() }
    }

    /// The picture last made for the box shown under this name, if it still plays.
    fn last(&self, name: &str) -> Option<&P> {
        self.kept.iter().find(|(kept, _)| kept == name).map(|(_, picture)| picture)
    }

    /// Keeps the picture just made for that box, in place of the one before.
    fn keep(&mut self, name: &str, picture: P) {
        match self.kept.iter_mut().find(|(kept, _)| kept == name) {
            Some((_, last)) => *last = picture,
            None => self.kept.push((name.to_owned(), picture)),
        }
    }

    /// Lets go of the picture of a box that has stopped playing.
    fn forget(&mut self, name: &str) {
        self.kept.retain(|(kept, _)| kept.as_str() != name);
    }

    /// Lets go of every picture, which none is written into again: a fade starts from them.
    fn start_anew(&mut self) {
        self.kept.clear();
    }

    /// Lets go of the pictures of every box that plays no more.
    fn only(&mut self, plays: impl Fn(&str) -> bool) {
        self.kept.retain(|(name, _)| plays(name.as_str()));
    }
}

/// A box's newest picture, shared by all painters. Planes go straight to the GPU, into the
/// texture of `last` (the picture made of the box's picture before) when they still fit it, and
/// rows from a video or web page are copied as they came. Fetching and copying are timed apart.
///
/// On a Mac, one whose file says to turn it goes to the GPU as the decoder's own memory and is turned
/// there: on the processor, a turn costs more than the copy.
fn box_picture(
    #[cfg(target_os = "macos")] import: Option<&sp_video::GpuImport>,
    frames: &sp_video::Frames,
    painter: &mut Painter,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    held: &mut Held,
    last: Option<&Picture>,
) -> Option<Picture> {
    let fetching = Instant::now();
    let mut copying = Duration::ZERO;
    #[cfg(target_os = "macos")]
    if let Some(import) = import.filter(|_| frames.turned()) {
        match frames.next_texture(import, device) {
            sp_video::GpuNext::Picture(texture, Some(turn)) => {
                let began = Instant::now();
                let picture = painter.picture_from_texture(device, queue, texture, render_turn(turn));
                if picture.is_none() {
                    // As for the media: the ones after it are copied.
                    frames.copy_from_now();
                }
                held.add(Part::VideoFetch, For::Nothing, began.saturating_duration_since(fetching));
                held.since(Part::VideoCopy, For::Nothing, began);
                return picture;
            }
            sp_video::GpuNext::Picture(_, None) | sp_video::GpuNext::Nothing => {
                held.add(Part::VideoFetch, For::Nothing, fetching.elapsed());
                return None;
            }
            sp_video::GpuNext::Unavailable => {}
        }
    }
    // A picture lent as planes in the display's own memory (an announcement's video opened to
    // play on the displays' video planes, which the screens then could not show so: a screen's
    // look changed while it played) is turned into pixels here where slides are painted on the
    // processor: that painter can't draw from planes, and the GPU painting each picture and
    // reading it back held this thread 0.7 s a picture on a Raspberry Pi 5.
    // (A picture packed a decoder's own way is made plain first.)
    let mut plain = Vec::new();
    let picture = frames.next_with(|lending| {
        let began = Instant::now();
        let picture = lending.read(&mut plain, |lending| match lending {
            sp_video::Lending::Packed(_) => None,
            sp_video::Lending::Rows(rows) => copied(rows),
            sp_video::Lending::Planes(planes)
                if turned_on_processor(planes.room.is_some(), painter.paints_on_processor()) =>
            {
                // (Out of the display's memory in one go first: read there byte by byte, a
                // picture took 0.5 s on a Raspberry Pi 5.)
                let luma = planes.luma.to_vec();
                let pixels = match planes.chroma {
                    sp_video::Chroma::Interleaved(bytes) => {
                        let chroma = bytes.to_vec();
                        let copy =
                            sp_video::Planes { luma: &luma, chroma: sp_video::Chroma::Interleaved(&chroma), ..*planes };
                        render_planes(&copy).rgba()
                    }
                    sp_video::Chroma::Separate { .. } => render_planes(planes).rgba(),
                };
                pixels.and_then(|pixels| Picture::from_rgba(planes.width, planes.height, pixels))
            }
            sp_video::Lending::Planes(planes) => {
                painter.picture_from_planes_again(device, queue, &render_planes(planes), last)
            }
        });
        copying = began.elapsed();
        picture.flatten()
    });
    held.add(Part::VideoFetch, For::Nothing, fetching.elapsed().saturating_sub(copying));
    if picture.is_some() {
        held.add(Part::VideoCopy, For::Nothing, copying);
    }
    picture.flatten()
}

fn pixel_order(order: sp_video::PixelOrder) -> sp_render::PixelOrder {
    match order {
        sp_video::PixelOrder::Rgba => sp_render::PixelOrder::Rgba,
        sp_video::PixelOrder::Bgra => sp_render::PixelOrder::Bgra,
    }
}

/// A window's next picture to draw into. The graphics library panics when the window's surface
/// isn't set up (its setup failed); that is caught here, so one window that can't be drawn this
/// moment doesn't stop the thread drawing every screen. `None` then: set it up and try again.
pub(crate) fn next_texture(surface: &wgpu::Surface<'static>) -> Option<wgpu::CurrentSurfaceTexture> {
    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| surface.get_current_texture())).ok();
    if got.is_none() {
        crate::applog::event("output", "recovered from a window that could not be drawn; it is set up again");
    }
    got
}

/// A screen's window's next picture to draw into, as [`next_texture`] gives it.
fn next_screen_texture(surface: &wgpu::Surface<'static>) -> Option<wgpu::CurrentSurfaceTexture> {
    if hold_next_texture_once() {
        return Some(wgpu::CurrentSurfaceTexture::Timeout);
    }
    next_texture(surface)
}

/// Testing aid: SOFTPRESENTER_HOLD_WINDOW_PICTURE=MS@SECONDS has the first picture a screen's
/// window asks for that many seconds after the start come MS milliseconds late, once, as when
/// the window system is slow to give a window back a picture it has shown (on a Mac it can
/// take a second). It works in a quiet run, whose windows are covered and otherwise answer at
/// once. The operator's window is never held. With `:none` after it the picture doesn't come at
/// all, as when the window system gives up on it (true here then), and the log says when a
/// screen's window is next asked for one.
fn hold_next_texture_once() -> bool {
    static ASKED: std::sync::OnceLock<Option<(Duration, Instant, bool)>> = std::sync::OnceLock::new();
    static HELD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let asked = ASKED.get_or_init(|| {
        let asked = crate::testing_aids::var("SOFTPRESENTER_HOLD_WINDOW_PICTURE")?;
        held_picture(&asked).map(|(hold, after, none)| (hold, Instant::now() + after, none))
    });
    let Some((hold, at, none)) = asked else { return false };
    if Instant::now() < *at {
        return false;
    }
    match HELD.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
        0 => {
            std::thread::sleep(*hold);
            *none
        }
        1 if *none => {
            crate::applog::event(
                "output",
                "Testing aid: a window is asked for a picture after the one that never came",
            );
            false
        }
        _ => false,
    }
}

/// What SOFTPRESENTER_HOLD_WINDOW_PICTURE asks for: how long to hold the picture, and from how
/// long after the start, and whether it then doesn't come at all. `None` for anything but
/// milliseconds, and seconds from nought up.
fn held_picture(asked: &str) -> Option<(Duration, Duration, bool)> {
    let (asked, none) = asked.trim().strip_suffix(":none").map_or((asked, false), |asked| (asked, true));
    let (hold, after) = asked.split_once('@').unwrap_or((asked, "0"));
    let hold = Duration::from_millis(hold.trim().parse().ok()?);
    let after = Duration::try_from_secs_f32(after.trim().parse().ok()?).ok()?;
    Some((hold, after, none))
}

/// Testing aid: SOFTPRESENTER_SLOW_PRESENT=MS or MS@SCREEN has every picture a screen's window
/// asks for come MS milliseconds late (only the window of the screen of that name, with one;
/// every screen's without), as when the window system is slow to take a window's pictures and
/// give them back, time after time: a display behind a splitter or on a slow connection, a
/// window system busy with something else. The window is then shown fewer pictures; nothing
/// else should be held up by it. It works in a quiet run, as SOFTPRESENTER_HOLD_WINDOW_PICTURE
/// (which holds one picture, once) does. How late the pictures of the window of the screen
/// `name` come, if they do.
fn slow_present(asked: &str, name: &str) -> Option<Duration> {
    let (slow, screen) = match asked.split_once('@') {
        Some((slow, screen)) => (slow, Some(screen.trim())),
        None => (asked, None),
    };
    let slow = Duration::from_millis(slow.trim().parse().ok()?);
    let this_one = screen.is_none_or(|screen| screen.eq_ignore_ascii_case(name.trim()));
    (this_one && !slow.is_zero()).then_some(slow)
}

/// Testing aid: SOFTPRESENTER_SLOW_SET_UP=MS has the set-up of a screen's new window take MS
/// milliseconds longer, as on a slow graphics driver (see `first_picture`).
fn slow_set_up() {
    let asked = crate::testing_aids::var("SOFTPRESENTER_SLOW_SET_UP");
    if let Some(slow) = asked.and_then(|ms| ms.trim().parse().ok()).filter(|ms: &u64| *ms > 0) {
        std::thread::sleep(Duration::from_millis(slow));
    }
}

/// Sets a window's surface up, saying whether that worked. A failure is caught here, not left to
/// stop the thread: a screen that can't be drawn this moment is tried again next frame.
///
/// The operator's window and the screens share one device, and setting a surface up waits for
/// the GPU to come idle: work the other thread hands in at that moment makes it fail ("Failed to
/// wait for GPU to come idle"), mostly as the app starts. That is only a race, so it is tried
/// again a few times, a moment apart, and if it still loses, a later frame tries again; it is
/// written as an event, not a problem. (A graphics device that was lost is not caught here:
/// the graphics library keeps that error back, so this says the set-up worked, and the surface
/// then gives no picture.) A set-up that lost leaves the surface as it was, at the
/// size before, so whoever calls must not draw for the new size until this says it worked: the
/// screens keep `Target::configured`, the operator's windows `surface_setup::SetUp`.
pub(crate) fn configure(
    device: &wgpu::Device,
    surface: &wgpu::Surface<'static>,
    config: &wgpu::SurfaceConfiguration,
) -> bool {
    const TRIES: u32 = 4;
    // With the graphics device lost there is nothing to set it up with, and nothing to say.
    if sp_render::device_lost() {
        return false;
    }
    for attempt in 1..=TRIES {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(device, config);
        let Some(error) = pollster::block_on(scope.pop()) else {
            if attempt > 1 {
                set_up_raced(attempt - 1, true, (config.width, config.height));
            }
            return true;
        };
        let raced = error.to_string().contains("come idle");
        if raced && attempt < TRIES {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        if raced {
            set_up_raced(attempt, false, (config.width, config.height));
        } else {
            set_up_problem(&error.to_string());
        }
        return false;
    }
    false
}

/// Says that tries at setting a window's surface up met other work on the GPU (see
/// `configure`): how many, at what size, and whether a later try worked. Every try that meets
/// it is a moment at which the graphics library drops the answers to the copies back from the
/// GPU that finished meanwhile (see `Unanswered::Dropped`), so each is in the log, where a
/// set-up that worked at its second try used to leave no trace. A window being dragged meets
/// it many times a second: each kind (worked, or not) is written at most once a second, the
/// next line saying how many tries there were since.
fn set_up_raced(tries: u32, worked: bool, size: (u32, u32)) {
    const EVERY: Duration = Duration::from_secs(1);
    // What was said of the set-ups that worked and of those that did not, each with the tries
    // not yet written.
    static SAID: Mutex<[(crate::applog::Sparing, u32); 2]> =
        Mutex::new([(crate::applog::Sparing::new(EVERY), 0), (crate::applog::Sparing::new(EVERY), 0)]);
    let Ok(mut said) = SAID.lock() else { return };
    let (said, unsaid) = &mut said[usize::from(worked)];
    if said.told(Instant::now()).is_some() {
        crate::applog::event("output", &set_up_raced_words(tries, worked, size, std::mem::take(unsaid)));
    } else {
        *unsaid = unsaid.saturating_add(tries);
    }
}

/// The log's line for `set_up_raced`: `earlier` is how many more tries met other work since
/// the line was last written.
fn set_up_raced_words(tries: u32, worked: bool, size: (u32, u32), earlier: u32) -> String {
    let times = if tries == 1 { "1 try".to_owned() } else { format!("{tries} tries") };
    let then = if worked { "the next try worked" } else { "trying again" };
    let more =
        if earlier > 0 { format!(" ({earlier} more such tries since the last such line)") } else { String::new() };
    format!(
        "A window's surface ({}x{}) met other work on the GPU as it was set up, {times} over; {then}{more}",
        size.0, size.1
    )
}

/// Says that a window's surface could not be set up, and why. A set-up that keeps failing the
/// same way (a window larger than a surface may be, a graphics device that was lost) is tried
/// again and again: it is said once, then once a minute with how many times it came since.
fn set_up_problem(error: &str) {
    static SAID: std::sync::Mutex<Vec<(String, u32, Instant)>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut said) = SAID.lock() else { return };
    if let Some(repeated) = said_again(&mut said, error, Instant::now()) {
        let again = if repeated > 0 { format!(" ({repeated} more times in the last minute)") } else { String::new() };
        crate::applog::problem("output", &format!("A window's surface could not be set up yet{again}: {error}"));
    }
}

/// Notes that `message` came at `now`. Says whether to write it: the first time, and then once
/// a minute, with how many times it came since it was last written. Other messages in between
/// don't make it news again. (No more than a few kinds are ever kept.)
pub(crate) fn said_again(said: &mut Vec<(String, u32, Instant)>, message: &str, now: Instant) -> Option<u32> {
    match said.iter_mut().find(|(text, _, _)| text == message) {
        Some((_, again, at)) if now.saturating_duration_since(*at) < Duration::from_secs(60) => {
            *again += 1;
            None
        }
        Some((_, again, at)) => {
            *at = now;
            Some(std::mem::take(again))
        }
        None => {
            if said.len() >= 16 {
                said.remove(0);
            }
            said.push((message.to_owned(), 0, now));
            Some(0)
        }
    }
}

/// How long the screens stand still before the texture their pictures are drawn from is made
/// small again, if it has grown (`Output::rest_pictures`). Longer than the pauses inside a song,
/// a reading or a round of announcement pictures, so it is left alone while those go on.
const PICTURES_KEPT: Duration = Duration::from_secs(30);

/// Since when the screens have stood still, told from how many pictures the painter has been
/// asked for, whoever asked: a new slide, a step of a fade, a video's picture, a message.
struct Stillness {
    /// How many it had been asked for when this last looked.
    paints: u64,
    since: Instant,
    /// The pictures' texture was made small since they last changed. Once is enough: should the
    /// stage screens' clock alone need the larger one, it would be made anew every second.
    rested: bool,
}

impl Stillness {
    fn new(now: Instant) -> Stillness {
        Stillness { paints: 0, since: now, rested: false }
    }

    /// How long until the pictures' texture may be made small (nothing once it may), or `None`
    /// when it has been already since the screens last changed.
    fn due_in(&mut self, now: Instant, paints: u64) -> Option<Duration> {
        if paints != self.paints {
            *self = Stillness { paints, since: now, rested: false };
        }
        (!self.rested).then(|| PICTURES_KEPT.saturating_sub(now.saturating_duration_since(self.since)))
    }

    /// The stage screens were drawn for the time alone, which is not a change. Anything drawn
    /// before that and not looked at yet still is one.
    fn clock_drawn(&mut self, before: u64, after: u64) {
        if self.paints == before {
            self.paints = after;
        }
    }
}

struct Output {
    device: wgpu::Device,
    queue: wgpu::Queue,
    painter: Painter,
    /// A drawing put off until the pictures it paints are finished on the slide painter's
    /// thread (see `Output::due_now`). Always `None` where slides are painted on the GPU.
    owed: Option<Owed>,
    /// How many drawings in a row were waited for and then used nothing painted ahead, and
    /// whether drawings are no longer put off for that (until the next slide).
    waits_wasted: u8,
    no_waiting: bool,
    /// A video is opening for the Media layer, and the frame does not hold it yet
    /// (`OutputMsg::VideoOpening`).
    video_opening: bool,
    /// The slide Next would put on the empty screen (`OutputMsg::PaintAhead`).
    ahead: Option<Box<Ahead>>,
    /// While its picture is asked for (and after a panic there): the overlay's own copyright line,
    /// to be put back.
    line_before_ahead: Option<Option<String>>,
    /// A video above the slide (on the Announcements layer) was given a new picture since the
    /// last drawing: a slide kept over the playing video is made again in the next
    /// (`steady_kept`).
    over_moved: bool,
    over_made: OverMade,
    /// On displays' planes: what each screen showed as the video on its plane left for another,
    /// kept whole for the dissolve to the next video (`Output::keep_left_video`). Empty but
    /// from that moment until the dissolve has taken it, or the drawing that follows did not fade.
    #[cfg(target_os = "linux")]
    left: Vec<planes::LeftWhole>,
    /// On displays' planes: the last new picture cut in, until its line in the log, which
    /// waits for the display to say when it showed it (`Output::say_cut_shown`).
    #[cfg(target_os = "linux")]
    cut_shown: Option<planes::CutShown>,
    /// On displays' planes: what the frame held behind the slide, while the video on the
    /// Announcements layer stands in for it (`Output::told_show`). `None` everywhere else.
    behind: Option<SetAside>,
    /// The video on the Announcements layer is to stand in once its first picture has come
    /// (`Output::told_show`): the layer's slide shows its still until then, and none of its
    /// pictures is taken for that slide.
    stand_in_waits: bool,
    /// When a screen last began to go out over NDI or SDI (`Output::output_waits_for_pixels`).
    sent_added_at: Option<Instant>,
    /// When the video's picture was last copied out of the display's memory for such a screen
    /// while it waits for the video's pixels, and how long the copy took
    /// (`Output::copy_for_waiting_output`).
    #[cfg(target_os = "linux")]
    stood_in: Option<(Instant, Duration)>,
    /// The screens that go out over NDI or SDI and are painted with that copy, in a drawing
    /// for which it was not made anew: a new picture of the video does not draw them again.
    held_still: Vec<Uuid>,
    fonts: Fonts,
    frame: Frame,
    targets: Vec<Target>,
    /// When the transition under way began, and which it is. Every window follows this one
    /// clock, so they stay in step.
    fading: Option<(Instant, sp_model::Transition)>,
    /// A fade's sides are being painted, which can happen before its clock starts.
    caching_fade: bool,
    /// Whether a fade draws each slide once into a texture and then only blends (see
    /// `cache_sides`); false draws both slides again at every step, as it always did.
    fade_cache: bool,
    /// The slides kept in textures over a playing video, for the screens that show one.
    steady: Vec<Steady>,
    /// Those kept until the whole drawing under way began: a fade to the next slide starts from
    /// one (`sides_over_video`). Empty outside a whole drawing.
    steady_before: Vec<Steady>,
    /// What the fade under way has drawn so far, for the log line each fade ends with.
    fade_drawn: Option<FadeDrawn>,
    /// Blends the textures of a cached fade (see `Draw`), and lays a slide kept in one over what is
    /// behind it; `None` where the graphics refuse it: nothing is kept then (`fade_cache` is off).
    blend: Option<sp_render::FadeBlend>,
    /// Puts a picture alone behind a slide that stands still into a screen's picture without the
    /// renderer (`lay_media`); `None` where that is switched off (`media_pass_wanted`), slides
    /// are painted on the processor or the graphics refuse the pass or `blend`.
    media_pass: Option<sp_render::MediaPass>,
    /// What the log was last told of it for each window: the picture's size, and its place.
    media_pass_said: HashMap<Uuid, ((u32, u32), sp_render::LoneMedia)>,
    /// The NDI sources that are switched on, and the texture their picture is drawn into.
    ndi: Vec<(Uuid, NdiOutput)>,
    /// The screens whose NDI sources send no sound, and the sources being handed the app's
    /// sound now: each for as long as its entry is kept.
    ndi_silent: Vec<Uuid>,
    ndi_sound: Vec<(Uuid, sp_video::sound::Listening)>,
    /// A way into this thread's own messages, a copy of which each NDI source is started with
    /// to say that its receivers have come or gone. (It keeps the channel open for as long as
    /// the thread runs, as the picture loader's copy does: the thread ends when it is told to
    /// shut down, and then drops the sources and this with them.)
    from_ndi: Sender<OutputMsg>,
    ndi_target: Option<wgpu::Texture>,
    /// The black picture, and the clear one, sent for every screen that is switched off, while one
    /// is (`Output::send_black`): made once.
    ndi_black: [Option<Arc<Vec<u8>>>; 2],
    /// For a screen sent out that uses only a part of its picture: that part's own texture,
    /// and what puts it in its place in `ndi_target`.
    ndi_part: Option<wgpu::Texture>,
    ndi_place: Option<SolidPass>,
    /// NDI pictures on their way back from the GPU, buffers kept to copy the next ones into,
    /// and whether a newer picture is waiting for the round under way to finish: if one is,
    /// how it may differ from the last (see `send_ndi`).
    ndi_pending: Vec<NdiReadback>,
    ndi_buffers: Vec<wgpu::Buffer>,
    ndi_dirty: Option<NdiChange>,
    ndi_live_values_owed: HashSet<Uuid>,
    /// True while `ndi_dirty` is a drawing put off (not one asked for again after a picture was
    /// lost): another put off before it is drawn passes it over, which the sources count.
    ndi_put_off: bool,
    /// Whether all that `ndi_dirty` stands for is the playing video's next picture. Asked only
    /// through `ndi_owes_only_film`; anything else asked for ends it (`send_ndi_of`).
    ndi_only_film: bool,
    /// The sources the NDI pictures were last drawn for, each with how many times receivers
    /// had come to it by then.
    ndi_drawn_for: Vec<(Uuid, u32)>,
    /// The whole picture last drawn for each NDI picture, by the screen it is drawn for, kept so
    /// that the next can fade in over it; and the fades under way in them, which follow the
    /// windows' clock (`fading`).
    ndi_shown: Vec<(Uuid, vello::Scene)>,
    ndi_fades: Vec<NdiFade>,
    /// In a fade: whether a step owes the sources a picture it could not draw yet, and when the
    /// next is due while nothing but the fade moves (see `fade_owes_ndi`).
    ndi_fade_owed: bool,
    ndi_fade_due: Option<Instant>,
    /// After a fade: when the sources are owed the whole new picture, if no drawing of them all
    /// has come by then (the fade's last picture for them may be a step short of its end).
    ndi_after_fade: Option<Instant>,
    /// How many times a video (or a box's video or NDI picture) has given a new picture.
    video_moves: u64,
    /// NDI pictures lost on their way back from the GPU: whether to draw again, and what the
    /// operator is told. Said in the log once while it lasts.
    ndi_lost: Lost,
    ndi_lost_trouble: crate::applog::Lasting,
    /// Testing aid: SOFTPRESENTER_NDI_LOSE (see `PretendLost`).
    pretend_lost: Option<PretendLost>,
    /// Testing aid: SOFTPRESENTER_NDI_NEVER_BACK (see `PretendNeverBack`).
    pretend_never_back: Option<PretendNeverBack>,
    /// Testing aid: SOFTPRESENTER_NDI_SAMPLE (see `NdiSample`).
    ndi_sample: Option<NdiSample>,
    /// What the log was told of the copies back from the GPU no longer waited for: those whose
    /// picture was not there, and those whose picture was (see `ndi_unanswered`).
    ndi_unanswered_said: [crate::applog::Sparing; 2],
    ndi_status: NdiStatuses,
    /// The screens played out of DeckLink cards, which are given the NDI pictures as if always
    /// watched (see `output/decklink.rs`), and what each is doing, for the window.
    decklink: Vec<(Uuid, sp_decklink::DeckLinkOutput)>,
    decklink_status: decklink::Statuses,
    /// While screens are being identified: the name each one shows instead of the show.
    /// While screens are identified: each screen's name (as a slide), its colour, and when it
    /// started, for the wash of colour that breathes over it.
    identify: Vec<(Uuid, Arc<Slide>, sp_model::Rgba)>,
    identify_since: Instant,
    /// The screens that show the wall test picture, since when, and what stands still of each,
    /// built once for its size.
    wall_test: Vec<crate::wall_test::Tested>,
    wall_since: Instant,
    wall_scenes: Vec<(Uuid, (u32, u32), vello::Scene)>,
    identify_theme: Arc<Theme>,
    /// The slide whose end of a song's mark the log has said was left out for want of room, so
    /// it says so once while that slide is up.
    end_mark_left_out: Option<Uuid>,
    /// The screens switched off that go on sending: drawn black (see `OutputMsg::Dark`).
    dark: Vec<Uuid>,
    /// The audience screens with a look of their own.
    looks: Vec<(Uuid, crate::screens::Look)>,
    /// How each screen shows the slide on its own shape (see `OutputMsg::Placings`).
    placings: Placings,
    /// The Backdrop, if one is set (see `OutputMsg::Backdrop`).
    backdrop: Option<Backdrop>,
    /// The waiting screen, if this copy shows one (see `OutputMsg::Waiting`).
    waiting: Option<Arc<sp_render::Waiting>>,
    /// True while an audience screen's picture is made for a stage screen to show: the waiting
    /// screen is left out of it (see `waiting_goes_on`).
    for_another: bool,
    themes: Vec<(Uuid, Arc<Theme>)>,
    /// Themes without their background colour and picture, for see-through screens, each with
    /// the theme it was made from (see `plain_theme`).
    plain_themes: Vec<(Arc<Theme>, Arc<Theme>)>,
    /// The announcement without VoxLive's boxes, for screens that leave them out.
    voxlive_free: std::cell::RefCell<VoxliveFree>,
    /// The stage screens with the layout each is drawn with, and whether they are on.
    stage: Vec<(Uuid, Arc<Theme>)>,
    stage_on: bool,
    /// When the slide on screen was fully on (after its transition), for builds that start with
    /// it; and when its last click build was set going.
    slide_on: Instant,
    step_at: Instant,
    builds_done: BuildsDone,
    overlay: Overlay,
    next_live_values: Option<crate::live_values::Shown>,
    live_values_after: Option<Instant>,
    /// Testing aid (`trace_values`): when a change of the live values not yet drawn came.
    values_came: Option<Instant>,
    /// Testing aid (`trace_values`): the pictures painted since then, by where they go: the
    /// screens' windows, NDI and DeckLink (a see-through screen and its keys are one picture),
    /// and the operator's preview.
    values_paints: [u32; 3],
    /// The playing video's latest picture, and the texture on the GPU its pixels are sent
    /// into: one for each video, so the picture a fade starts from keeps the old video's.
    video_picture: Option<Picture>,
    video_texture: Option<MovingPicture>,
    /// The picture last made for each video playing in a box (see `BoxPictures`).
    box_pictures: BoxPictures<Picture>,
    capture_pictures: HashMap<String, CaptureDrawn>,
    /// Makes GPU textures of the memory the system's player decodes into, so those pictures
    /// aren't copied: made when the first video plays; `Some(None)` where that can't be done.
    #[cfg(target_os = "macos")]
    video_import: Option<Option<sp_video::GpuImport>>,
    /// The Announcements layer's slide, if one is on.
    announcement: Option<Announcement>,
    /// How the next new picture fades in: the slides' transition, or the media's when only the
    /// media changed.
    look: sp_model::Transition,
    /// After repeated panics during fades, use cuts for the rest of this run.
    cuts_only: bool,
    /// The device draws in software (`surface_setup::software_graphics`), as Windows' own does on
    /// a PC with no graphics driver: only cuts then too (`only_cuts`), and whether the log says so.
    drawn_in_software: bool,
    software_said: bool,
    /// An NDI picture that could not be drawn: said in the log once while it lasts, not for
    /// every picture. (Each window has its own.)
    ndi_trouble: crate::applog::Lasting,
    /// What the pictures for NDI and DeckLink owe, and each of the operator's two previews: the
    /// audience's, and that of the stage screen it looks at.
    ndi_debt: Debt,
    preview_debts: [Debt; 2],
    /// Since when the graphics have had no room for the live preview's picture, and when a test
    /// has them count as busy with it.
    preview_behind: Option<Instant>,
    pretend_busy: Option<(Duration, Duration)>,
    /// The drawing of the screens under way or just done: what became of its pictures.
    round: Round,
    /// Testing aids: pictures to give up as if the GPU were too slow, and when the thread
    /// started.
    pretend_slow: Option<PretendSlow>,
    /// Testing aid: SOFTPRESENTER_OUTPUT_PANIC (see `PretendPanic`).
    pretend_panic: Vec<PretendPanic>,
    /// What was taken off, and is left off while it is sent again (see [`TakenOff`]).
    taken_off: TakenOff,
    /// A drawing of every screen has run to its end since the thread started (or started
    /// over): a panic before one has is most likely made by what is on screen (see `Restarts`).
    drew_whole: bool,
    /// Just started over (see `start_again`): a video's picture is taken before the first
    /// drawing, so a paused one is on the screens from that drawing on.
    started_again: bool,
    started: Instant,
    /// How often and how long the screens are drawn, and how many video pictures came, for the log.
    timing: crate::applog::Timing,
    video_pictures: u64,
    /// The second last drawn on each kind of screen that shows the time (see `clock_owed`).
    seconds: SecondsDrawn,
    /// The second whose stage pictures were last asked of the slide painter's thread for a fade's
    /// step, and how often (see `stage_painted_ahead`).
    clock_asked: (u64, u8),
    /// Where the pass under way spends its time, written to the log when it is held up (see
    /// `output/held.rs`).
    held: Held,
    /// When the drawing under way, or the last one made, was first asked for: before any wait
    /// for its pictures to be painted on the slide painter's thread (`Owed::since`). A fade's
    /// line in the log counts from it.
    drawing_asked: Instant,
    /// Windows' timer, raised while the thread's waits are short (see `fine_timer_for`), and
    /// whether the log has said so. Does nothing on other systems.
    fine_timer: sp_winapi::FineTimer,
    fine_timer_said: bool,
    /// The graphics adapter, once a window has come with it, and when the present modes of a
    /// window that changed size were last said (see `resize`).
    adapter: Option<wgpu::Adapter>,
    present_modes_said: Vec<(Uuid, crate::applog::Sparing)>,
    /// The graphics library's blocks of GPU memory as last looked at (see `output/gpu_memory.rs`).
    gpu_memory: gpu_memory::Watch,
    /// The live preview: what the window is told, the textures drawn into, and when the last
    /// picture was drawn, the audience's and the stage's (as `preview_debts`).
    live_preview: Arc<LivePreview>,
    waker: Option<Waker>,
    preview_targets: Vec<wgpu::Texture>,
    /// What a screens-only copy copies the audience window's picture into the live preview's
    /// with (`copy_preview_from`), made the first time.
    preview_blitter: Option<wgpu::util::TextureBlitter>,
    /// The same, for a screen of another shape than the preview.
    preview_place: Option<SolidPass>,
    previewed_at: [Instant; 2],
    /// Where the playing video's newest picture is, for a screen that shows it on a display
    /// plane of its own.
    #[cfg(target_os = "linux")]
    video_room: planes::VideoRoom,
    /// What each new picture over a playing video costs the video, for the log.
    slide_changes: slide_changes::SlideChanges,
    /// When a video last gave a new picture, or a message last came (so a video just shown is
    /// looked at often from the start).
    video_moved_at: Instant,
    /// The looks that found no new picture since one was due (see [`look_again_for_video`]).
    empty_looks: u8,
    /// Since when nothing but the stage screens' clock has been drawn (see `rest_pictures`).
    stillness: Stillness,
    /// When a video (or a box's video or NDI picture) last gave a new picture.
    video_came_at: Option<Instant>,
    ndi_pictures: NdiPictures,
    /// How long a capture input's pictures take to reach the screens, for the log.
    input_delay: InputDelay,
    /// Whether a build was still moving, or waiting to, as the last whole drawing of the screens
    /// began: they may be without its last step (see `building`).
    build_unfinished: bool,
    /// Restrict a drawing from a picture poll to the inputs that changed.
    drawing_picture_changes: bool,
    video_changed: bool,
    /// The live preview's whole picture, and a fade under way in it: from, to.
    preview_shown: Option<vello::Scene>,
    preview_fade: Option<Fade>,
    /// The audience screen the live preview is drawn as, when the operator looks at one.
    preview_screen: Option<Uuid>,
    /// Set in a drawing of the screens until the windows other than the stage's are drawn:
    /// meanwhile a stage screen's picture of one of them is not taken from the window as it
    /// is, which still holds the last drawing's, but is what the window will show first in
    /// this drawing (see `screen_pictures`).
    windows_behind: Option<Behind>,
    /// Testing aid: the file SOFTPRESENTER_CAPTURE_OUTPUT_WHEN names was there at a look for
    /// messages, so what was asked before it was made is in the next drawing ([`Output::capture`]).
    capture_asked: bool,
    /// When the next step of a fade or a build is due, if no window paces it (`pace_steps`).
    step_due: Option<Instant>,
    /// What draws the windows' X, one for each format of window (see `add_surface`), and when
    /// an X that couldn't be shown is tried again.
    close_marks: Vec<Arc<sp_render::CloseMark>>,
    close_again_at: Option<Instant>,
    /// What copies a painted picture into a window's, one for each format of window, made with
    /// the first window of that format (see `add_surface`).
    blitters: Vec<(wgpu::TextureFormat, Arc<wgpu::util::TextureBlitter>)>,
}

/// The current picture and screen settings that determine which output pictures move.
struct ScreenMotion<'a> {
    frame: &'a Frame,
    dark: &'a [Uuid],
    stage: &'a [(Uuid, Arc<Theme>)],
    stage_on: bool,
    test_pattern: bool,
    identify: &'a [(Uuid, Arc<Slide>, sp_model::Rgba)],
    looks: &'a [(Uuid, crate::screens::Look)],
    themes: &'a [(Uuid, Arc<Theme>)],
    has_video_picture: bool,
    announcement: Option<&'a Announcement>,
    props: &'a [Slide],
    targets: &'a [Target],
    ndi_fades: &'a [NdiFade],
    /// The screens whose picture of the playing video stands still in this drawing
    /// (`Output::held_still`).
    held_still: &'a [Uuid],
    /// For a drawing made because new pictures came (`draw_video`), what gave them: only a
    /// screen that shows one of those moves. None counts everything that plays.
    changed: Option<Changed<'a>>,
}

/// What gave new pictures since the screens were last drawn (see `Output::take_video_picture`).
#[derive(Clone, Copy)]
struct Changed<'a> {
    /// A video (behind the words, in a box or on the Announcements layer) or a web page box.
    video: bool,
    /// The NDI sources, in boxes or behind the words, whose pictures changed.
    ndi: &'a NdiPictures,
}

impl ScreenMotion<'_> {
    /// Whether a playing video or a web page's new picture changes the screen.
    fn shows_video(&self, id: Uuid) -> bool {
        self.shows_playing(id, true)
    }

    /// Whether the screen moves at a video's steady pace. Web pages such as VoxLive's captions
    /// draw as their contents change.
    fn shows_steady_video(&self, id: Uuid) -> bool {
        self.shows_playing(id, false)
    }

    fn shows_playing(&self, id: Uuid, pages: bool) -> bool {
        if self.dark.contains(&id) {
            return false;
        }
        // A screen painted with a picture of the video that stands still for now is not drawn
        // again for the video's new pictures: it would be the same picture, painted again.
        if self.changed.is_some() && self.held_still.contains(&id) {
            return false;
        }
        // In a drawing made because new pictures came, only what gave one counts: a video's
        // picture doesn't draw a screen that shows only an NDI source again, nor the other way.
        let video = self.changed.is_none_or(|changed| changed.video);
        let ndi_boxes = match self.changed {
            None => !self.frame.ndi.is_empty(),
            Some(changed) => self.frame.ndi.iter().any(|source| changed.ndi.changed(source)),
        };
        if let Some((_, layout)) = self.stage.iter().find(|(have, _)| *have == id) {
            // A stage layout's own videos are among the slide's (see `sync_slide_video`).
            return self.stage_on
                && ((video && boxes_play(self.frame.slide_video.iter().map(|(name, _)| name.as_str()), pages))
                    || ndi_boxes
                    || layout.templates.first().is_some_and(|t| {
                        crate::stage::sources(t).iter().any(|screen| self.shows_playing(*screen, pages))
                    }));
        }
        let look = screen_look(self.looks, id);
        // Black, a test pattern, or a key made from the picture of its fill (drawn with it).
        if look.key_of.is_some() || self.test_pattern || !self.frame.enabled {
            return false;
        }
        // A screen being identified is drawn whole.
        if video && self.identify.iter().any(|(have, ..)| *have == id) {
            return true;
        }
        // A web page box drawn now: its page is among the live pictures (see `App::refresh_output`).
        let live_web_box = |object: &sp_model::Object, captions: bool| {
            let sp_model::ObjectKind::Web { url } = &object.kind else { return false };
            if object.hidden || (!captions && crate::web_costs(url)) {
                return false;
            }
            let place = object.frame.unwrap_or(sp_model::WHOLE_SLIDE);
            let key = sp_render::web_key(url, place.w, place.h);
            self.frame.slide_video.iter().any(|(file, _)| *file == key)
        };
        let slide_has_page = |slide: &Slide, layout: Option<&sp_model::ThemeTemplate>, captions| {
            slide.objects.iter().any(|object| live_web_box(object, captions))
                || layout.is_some_and(|layout| {
                    layout.objects.iter().any(|object| {
                        live_web_box(object, captions) && !slide.objects.iter().any(|own| own.id == object.id)
                    })
                })
        };
        let live_pages = video && pages && self.frame.slide_video.iter().any(|(name, _)| sp_render::is_web_key(name));
        // The boxes are on the slide (or its layout): a screen that doesn't show it now (its
        // layer left out, or VoxLive's captions while it leaves them out) doesn't change with
        // them, so a live display's pictures aren't drawn again for it.
        let in_slide = slide_shown(&look, self.frame)
            && (ndi_boxes
                || (video && boxes_play(self.frame.slide_video.iter().map(|(name, _)| name.as_str()), false))
                || (live_pages
                    && self.frame.slide.as_ref().is_some_and(|slide| {
                        let theme = screen_theme(self.themes, id, &self.frame.theme);
                        let layout = self
                            .frame
                            .version
                            .and_then(|version| theme.version_template_for(slide, version))
                            .or_else(|| theme.template_for(slide));
                        slide_has_page(slide, layout, true)
                    })));
        // Props and announcements can show web pages on a screen that leaves the slide out. Pages
        // only: they never set a steady pace (`boxes_play`).
        let overlay_pages = live_pages && !in_slide;
        let in_props =
            overlay_pages && look.props && self.props.iter().any(|prop| slide_has_page(prop, None, look.voxlive));
        let announced = self.announcement.filter(|shown| shown.shows_on(&look)).is_some_and(|shown| {
            (video && shown.video.is_some())
                || (overlay_pages && slide_has_page(&shown.slide, shown.theme.template_for(&shown.slide), look.voxlive))
        });
        // An NDI source behind the words, on a screen that shows the media (`ScreenLayers`).
        let ndi_media = self.frame.ndi_media.as_ref().is_some_and(|source| {
            look.media && look.see_through.is_none() && self.changed.is_none_or(|changed| changed.ndi.changed(source))
        });
        let playing = Playing {
            behind: ndi_media || (video && (self.frame.video.is_some() || self.has_video_picture)),
            in_boxes: in_slide || in_props,
            announced,
        };
        changes_with_video(&look, look.see_through.is_some(), playing)
    }

    /// Whether the screen has a picture of its own, never the one drawn once for all that show the
    /// show as it is.
    fn has_own_picture(&self, id: Uuid) -> bool {
        // Switched off, it is black.
        self.dark.contains(&id)
            || self.stage.iter().any(|(have, _)| *have == id)
            || self.identify.iter().any(|(have, ..)| *have == id)
            || self.looks.iter().any(|(have, _)| *have == id)
            || self.themes.iter().any(|(have, _)| *have == id)
    }

    /// Whether the screen is switched off with nothing to see but black (clear, where it is
    /// see-through): all but one with a colour of its own, which it shows then.
    fn is_plain_black(&self, id: Uuid) -> bool {
        let look = screen_look(self.looks, id);
        let stage = self.stage.iter().any(|(have, _)| *have == id);
        let plain = look.see_through.is_some() || look.key_of.is_some() || look.color == sp_model::Rgba::BLACK;
        self.dark.contains(&id) && (stage || plain)
    }

    /// Whether a new picture is sent out by the screen at once, never fading in.
    fn changes_at_once(&self, id: Uuid) -> bool {
        // The people on stage need the words now; a key with no fill to follow is black, and so
        // is a screen switched off.
        self.dark.contains(&id)
            || self.stage.iter().any(|(have, _)| *have == id)
            || screen_look(self.looks, id).key_of.is_some()
    }

    /// Whether a stage screen's layout shows a picture of a screen whose window is fading.
    fn follows_fade(&self, id: Uuid) -> bool {
        let fading = |screen: &Uuid| self.targets.iter().any(|target| target.id == *screen && target.fade.is_some());
        let layout = self.stage.iter().find(|(have, _)| *have == id).filter(|_| self.stage_on);
        layout
            .and_then(|(_, layout)| layout.templates.first())
            .is_some_and(|template| crate::stage::sources(template).iter().any(fading))
    }

    /// Whether to draw again when a playing video or web page gives a new picture, or a fade
    /// takes a step.
    fn ndi_moves(&self, id: Uuid) -> bool {
        self.shows_video(id) || self.ndi_fades.iter().any(|fade| fade.of == id) || self.follows_fade(id)
    }

    /// Whether another picture is due at a steady pace. The NDI source uses this to judge
    /// the wait for the next picture.
    fn ndi_moves_steadily(&self, id: Uuid) -> bool {
        self.shows_steady_video(id) || self.ndi_fades.iter().any(|fade| fade.of == id) || self.follows_fade(id)
    }
}

fn screen_look(looks: &[(Uuid, crate::screens::Look)], id: Uuid) -> crate::screens::Look {
    looks.iter().find(|(have, _)| *have == id).map_or_else(crate::screens::Look::default, |(_, look)| *look)
}

#[allow(clippy::too_many_arguments)]
fn run(
    device: wgpu::Device,
    queue: wgpu::Queue,
    theme: Arc<Theme>,
    (from_ndi, rx): (Sender<OutputMsg>, Receiver<OutputMsg>),
    statuses: (NdiStatuses, decklink::Statuses),
    live_preview: Arc<LivePreview>,
    waker: Option<Waker>,
    hand_off: HandOff,
) {
    // The operator's window makes a painter of its own as the app starts, which fails the same
    // way and ends the start with a message; here the log has been told. (The window's thread,
    // waiting on OpenGL, is told so as `hand_off` is let go with nothing sent.)
    let make = || std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| screens_painter(&device, &queue)));
    // A panic in the making is caught, as one in `serve` is below: on OpenGL a wait for the context
    // over 6 s is one, and by the time it is let go the driver may be done. So it is tried once more.
    let painter = make().or_else(|_| {
        crate::applog::problem("output", "The painter of the screens stopped on an error; it is made again");
        make()
    });
    let painter = match painter {
        Ok(Some(painter)) => painter,
        Ok(None) => return,
        Err(_) => {
            // The window goes on without screens, and says so in the preview's place.
            crate::applog::problem("output", "The screens could not be started; restart SoftPresenter");
            live_preview.stopped.store(true, std::sync::atomic::Ordering::Release);
            if let Some(wake) = &waker {
                wake();
            }
            return;
        }
    };
    let rx = Inbox::new(rx);
    let mut output = Output::new(device, queue, painter, theme, from_ndi, statuses, live_preview, waker);
    let _ = hand_off.painter_made.send(());
    if hand_off.one_at_a_time {
        wait_for_painters(&hand_off.window_made, Painters::Window, PAINTERS_WAIT, PAINTERS_SAID_EVERY);
    }
    // The thread's work is done in `serve`, which comes back when the app closes. A panic in it
    // (a fault in the drawing, in the graphics library, in anything it calls) used to end the
    // thread, and with it every screen, NDI source and DeckLink output until the app was
    // started again. It is caught here instead, once for the whole of `serve` and not for each
    // pass, so a run in which nothing goes wrong enters it once and pays nothing for each
    // picture. The receiver stays here, outside: whatever the window sends meanwhile waits in
    // it, and sending never fails or waits. See `Output::start_again` for what is made again
    // and what is kept, and `Restarts` for what is done after which panic.
    let mut restarts = Restarts::default();
    loop {
        let served =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sp_render::drawing(|| serve(&mut output, &rx))));
        match served {
            Ok(Served::Closing) => return,
            // The graphics device is lost, and whatever a drawing met as it went is no fault of
            // the screens': they wait for another device, and go on with it.
            served if ended_by_the_loss(&served, &rx) => {
                match wait_for_device(output, &rx) {
                    Some(again) => output = again,
                    None => return,
                }
                continue;
            }
            _ => {}
        }
        // The panic itself is in the log already, with its words and its place, and in the
        // crash report (the hook in `applog::start`); here only what was done about it.
        //
        // The app is closing: the thread is not started again (the message that says so may be
        // the very one it panicked on, and no other will come). The sources are still stopped.
        if output.live_preview.closing.load(std::sync::atomic::Ordering::Acquire) {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| output.stop_ndi()));
            return;
        }
        // A slide only painted ahead while none was up (`Output::paint_ahead`) made it: it is not
        // painted ahead again, and is not counted, so opening slides that can't be drawn never
        // stops the outputs. What else is on screen (a video, a message) had no part in it, and
        // stays.
        let after = if output.line_before_ahead.is_some() {
            After::NotAhead
        } else {
            restarts.another(
                Instant::now(),
                output.drew_whole,
                output.shows_nothing(),
                output.caching_fade || output.fading.is_some(),
            )
        };
        // Whether a window's next picture was in hand (taken from the window system and not yet
        // shown): it was let go as the thread unwound, and the window's surface is set up again
        // for it (see `Output::start_again`).
        let in_hand = output.targets.iter().filter(|target| target.picture_in_hand).count();
        if after == After::Held {
            crate::applog::problem("output", &restarts_over_words());
            return hold(&mut output, &rx);
        }
        let take_off = !matches!(after, After::Again | After::NotAhead);
        let cuts_only = restarts.fade_panics >= 2;
        let switched_to_cuts = cuts_only && !output.cuts_only;
        let began = Instant::now();
        let again = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            sp_render::drawing(|| output.start_again(take_off, cuts_only))
        }));
        if !matches!(again, Ok(true)) {
            // The device was lost meanwhile: they start over with the next one, with all they had.
            if device_went(&rx) {
                match wait_for_device(output, &rx) {
                    Some(again) => output = again,
                    None => return,
                }
                continue;
            }
            crate::applog::problem(
                "output",
                "The screens stopped on an error and could not be started again. They keep what they show; \
                 restart SoftPresenter to bring them back.",
            );
            return hold(&mut output, &rx);
        }
        if switched_to_cuts {
            crate::applog::event("output", "The screens switched to cuts only after two panics during fades.");
        }
        crate::applog::problem(
            "output",
            &restarted_words(
                after,
                began.elapsed(),
                (output.targets.len(), in_hand),
                output.ndi.len(),
                output.decklink.len(),
            ),
        );
        // The operator is told, once, that what was on screen has been taken off, and the window
        // which of what it sent that was: it clears those layers on its side.
        if after == After::TakenOff {
            output.say_taken_off();
        }
        // What is on screen now is drawn everywhere, with whatever the window asked for
        // meanwhile, as one drawing: the thread asks itself, behind what has queued up.
        let _ = output.from_ndi.send(OutputMsg::Redraw);
    }
}

/// Whether the screens' work ended because its graphics device is lost, and not by a fault of the
/// drawing.
fn ended_by_the_loss(served: &std::thread::Result<Served>, rx: &Inbox) -> bool {
    matches!(served, Ok(Served::DeviceLost)) || (served.is_err() && device_went(rx))
}

/// Whether the graphics device the screens have is lost. A driver can hold the thread for so long
/// that the window has made another meanwhile, and says no more that one is lost. What the thread
/// then does with the device it has can panic all the same: the window's word of the loss is still
/// waiting for it.
fn device_went(rx: &Inbox) -> bool {
    // (In this order: the window sends its word before it says that none is lost.)
    sp_render::device_lost() || rx.holds_another_device()
}

/// What the window sent, in order, with what was kept while there was nothing to draw with.
struct Inbox {
    kept: std::cell::RefCell<std::collections::VecDeque<OutputMsg>>,
    rx: Receiver<OutputMsg>,
}

impl Inbox {
    fn new(rx: Receiver<OutputMsg>) -> Inbox {
        Inbox { kept: Default::default(), rx }
    }

    fn kept(&self) -> Option<OutputMsg> {
        self.kept.borrow_mut().pop_front()
    }

    fn try_recv(&self) -> Result<OutputMsg, TryRecvError> {
        self.kept().map_or_else(|| self.rx.try_recv(), Ok)
    }

    fn recv_timeout(&self, most: Duration) -> Result<OutputMsg, RecvTimeoutError> {
        self.kept().map_or_else(|| self.rx.recv_timeout(most), Ok)
    }

    fn recv(&self) -> Result<OutputMsg, std::sync::mpsc::RecvError> {
        self.kept().map_or_else(|| self.rx.recv(), Ok)
    }

    /// Whether word that the device is lost, or the one that takes its place, is still to be read.
    /// All that has come is kept to be read, in its order.
    fn holds_another_device(&self) -> bool {
        let mut kept = self.kept.borrow_mut();
        kept.extend(self.rx.try_iter());
        kept.iter().any(|msg| matches!(msg, OutputMsg::DeviceLost(_) | OutputMsg::NewDevice(_)))
    }

    /// The newest size this screen's window has said since, still to be read: what was said before it
    /// needs no set-up of its own. A size of zero, a minimised window's, is none, and one said of
    /// another window of the screen isn't this one's. All that has come is kept to be read, in its order.
    fn later_size(&self, id: Uuid) -> Option<(u32, u32)> {
        let mut kept = self.kept.borrow_mut();
        kept.extend(self.rx.try_iter());
        let this_window = kept.iter().take_while(|msg| {
            !matches!(msg, OutputMsg::RemoveSurface(gone) if *gone == id)
                && !matches!(msg, OutputMsg::AddSurface { id: new, .. } if *new == id)
        });
        let sizes = this_window.filter_map(|msg| match msg {
            OutputMsg::Resized(of, w, h) if *of == id && *w > 0 && *h > 0 => Some((*w, *h)),
            _ => None,
        });
        sizes.last()
    }

    /// Has these read next, before anything else that is kept.
    fn first(&self, mut msgs: std::collections::VecDeque<OutputMsg>) {
        let mut kept = self.kept.borrow_mut();
        msgs.append(&mut kept);
        *kept = msgs;
    }
}

/// How long the screens' thread waits for the surfaces of a lost device to go before the window
/// makes others for the same windows: a window's own thread may still be asking one for a
/// picture, for a second at most.
const SURFACES_GO_WITHIN: Duration = Duration::from_secs(3);

/// The graphics device is lost. Everything made with it is let go, so that another can be made:
/// DirectX 12 gives the removed device again for as long as anything holds it, and a window has
/// one surface's pictures at a time. The NDI sources and DeckLink outputs stay, each sending the last picture it was
/// given, and what the window sends meanwhile is kept in order. Gives the screens as they are
/// to go on with the new device, everything they showed drawn again; `None` when the app
/// closes first.
///
/// What the operator clears meanwhile can't be drawn away, and the sources would go on sending it:
/// as soon as something that was shown is taken off, the audience screens' sources and outputs are
/// given black, whatever else is still to be shown (see [`Parked::send_black`]).
fn wait_for_device(mut output: Output, rx: &Inbox) -> Option<Output> {
    output.fine_timer.lower();
    let windows = output.targets.iter_mut().filter_map(|target| target.onto.window());
    let surfaces: Vec<_> = windows.map(|window| window.next.surface_left()).collect();
    let mut parked = output.park();
    sp_render::forget_frame_textures();
    let mut owed = std::collections::VecDeque::new();
    let mut asked = Asked::of(&parked.kept);
    // As the screens stand still; `None` once they are black.
    let mut shown = Some(asked.clone());
    loop {
        let came = rx.recv();
        if let Ok(msg) = &came
            && asked.hear(msg)
            && shown.take_if(|shown| asked.takes_off(shown)).is_some()
        {
            parked.send_black();
        }
        match came {
            Err(_) => return None,
            Ok(OutputMsg::Shutdown) => {
                stop_ndi(&mut parked.kept.ndi, &mut parked.kept.ndi_sound);
                return None;
            }
            Ok(OutputMsg::DeviceLost(gone)) => {
                let began = Instant::now();
                while surfaces.iter().any(|surface| surface.strong_count() > 0) {
                    if began.elapsed() >= SURFACES_GO_WITHIN {
                        crate::applog::problem("output", "A window's surface of the lost graphics device has not gone");
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                let _ = gone.send(());
            }
            Ok(OutputMsg::NewDevice(new)) => {
                let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // Testing aid: SOFTPRESENTER_LOSE_GPU (see `graphics_lost`).
                    if crate::graphics_lost::goes_wrong("no-painter") {
                        return None;
                    }
                    sp_render::drawing(|| screens_painter(&new.device, &new.queue))
                }));
                let Ok(Some(painter)) = made else {
                    // Lost again already, or it can't draw (which the log has been told): the
                    // window lets go of it and sends another.
                    let _ = new.draws.send(false);
                    continue;
                };
                let take_off = new.take_off;
                let output = parked.unpark(new.device, new.queue, painter, take_off);
                let _ = new.hand_off.painter_made.send(());
                if new.hand_off.one_at_a_time {
                    wait_for_painters(&new.hand_off.window_made, Painters::Window, PAINTERS_WAIT, PAINTERS_SAID_EVERY);
                }
                if take_off {
                    output.say_taken_off();
                }
                rx.first(owed);
                let _ = output.from_ndi.send(OutputMsg::Redraw);
                let _ = new.draws.send(true);
                return Some(output);
            }
            // Of the device that was lost, or about pictures that went with it.
            Ok(
                OutputMsg::AddSurface { .. }
                | OutputMsg::PreviewTargets(_)
                | OutputMsg::NextPictureCame
                | OutputMsg::Painted
                | OutputMsg::Redraw
                | OutputMsg::Uncovered
                | OutputMsg::PictureRead
                | OutputMsg::InputPicture,
            ) => {}
            Ok(other) => owe(&mut owed, other),
        }
    }
}

/// Keeps what the window sent for when there is a device again. Of a message that says all there is
/// of one thing, only the newest stays, where it came: a changing value is sent thirty times a
/// second, and each frame holds its pictures, for as long as the graphics are away.
fn owe(owed: &mut std::collections::VecDeque<OutputMsg>, msg: OutputMsg) {
    let says_it_all = matches!(
        msg,
        OutputMsg::Show(_)
            | OutputMsg::LiveValues(_)
            | OutputMsg::Overlay(_)
            | OutputMsg::Announcement(_)
            | OutputMsg::Backdrop(_)
            | OutputMsg::Waiting(_)
            | OutputMsg::Looks(_)
            | OutputMsg::Placings(_)
            | OutputMsg::WallTest(_)
            | OutputMsg::Themes(_)
            | OutputMsg::Stage { .. }
            | OutputMsg::Dark(_)
            | OutputMsg::NdiSilent(_)
            | OutputMsg::NdiReceivers
            | OutputMsg::VideoOpening(_)
            | OutputMsg::PaintAhead(_)
    );
    if says_it_all {
        let kind = std::mem::discriminant(&msg);
        owed.retain(|before| std::mem::discriminant(before) != kind);
    }
    owed.push_back(msg);
}

/// What is on the screens: as the graphics were lost, or as the window has asked since.
#[derive(Clone)]
struct Asked {
    frame: Frame,
    overlay: Overlay,
    announcement: Option<Announcement>,
}

impl Asked {
    fn of(kept: &Kept) -> Asked {
        Asked { frame: kept.frame.clone(), overlay: kept.overlay.clone(), announcement: kept.announcement.clone() }
    }

    /// Takes in what the window sent; false when it says nothing of what is on the screens.
    fn hear(&mut self, msg: &OutputMsg) -> bool {
        match msg {
            OutputMsg::Show(frame) => self.frame = frame.clone(),
            OutputMsg::Overlay(overlay) => self.overlay = overlay.clone(),
            OutputMsg::Announcement(announcement) => self.announcement = announcement.clone(),
            _ => return false,
        }
        true
    }

    /// Whether something the screens showed (`shown`) has been taken off since with nothing put
    /// in its place, or the screens were switched off. (Another slide in place of the one shown is
    /// no reason: what was shown stays until it can be drawn.)
    fn takes_off(&self, shown: &Asked) -> bool {
        let (was, now) = (&shown.frame, &self.frame);
        if !was.enabled {
            return false;
        }
        let has_media = |frame: &Frame| frame.media.is_some() || frame.video.is_some() || frame.ndi_media.is_some();
        let other_media = has_media(now) && !same_media(was, now);
        let slide = was.slide.is_some() && now.slide.is_none() && !other_media;
        let words = same_slide(was, now) && !was.words_hidden && now.words_hidden;
        let media = has_media(was) && !has_media(now) && (now.slide.is_none() || same_slide(was, now));
        let props = |overlay: &Overlay| overlay.props.iter().map(|prop| prop.id).collect::<HashSet<Uuid>>();
        let (had, have) = (props(&shown.overlay), props(&self.overlay));
        !now.enabled
            || slide
            || words
            || media
            || (shown.announcement.is_some() && self.announcement.is_none())
            || (shown.overlay.message.is_some() && self.overlay.message.is_none())
            || (have.len() < had.len() && have.is_subset(&had))
    }
}

/// The screens with nothing to draw with (see [`wait_for_device`]).
struct Parked {
    kept: Kept,
    /// The displays the screens are shown on through their planes, with their screens' ids and
    /// names. They are no part of the device, and go on showing the last picture they were given,
    /// or black (`send_black`).
    #[cfg(target_os = "linux")]
    planes: Vec<(Uuid, String, sp_kms::Screen)>,
    from_ndi: Sender<OutputMsg>,
    statuses: (NdiStatuses, decklink::Statuses),
    live_preview: Arc<LivePreview>,
    waker: Option<Waker>,
    cuts_only: bool,
}

impl Parked {
    /// Gives the audience screens that need no graphics device for it a black picture (a clear one,
    /// for a see-through screen and a key): the NDI sources, the DeckLink outputs, and the
    /// displays shown on through their planes. Not the stage screens, whose layouts can't be
    /// drawn, nor a window, which can't be shown anything: they keep their last picture until the
    /// graphics are back.
    fn send_black(&mut self) {
        let (ndi, decklink) = self.kept.send_black();
        #[cfg(target_os = "linux")]
        let displays = self.black_on_planes();
        #[cfg(not(target_os = "linux"))]
        let displays = 0;
        crate::applog::event(
            "output",
            &format!(
                "Something was taken off the screens while the graphics are away: black went to {ndi} NDI and \
                 {decklink} DeckLink outputs, and to {displays} displays"
            ),
        );
    }

    /// How many displays show black now.
    #[cfg(target_os = "linux")]
    fn black_on_planes(&mut self) -> usize {
        let mut black = 0;
        for (id, name, screen) in &mut self.planes {
            let Some(sent) = self.kept.black_for(*id) else { continue };
            // (A key on a display of its own is shown solid, as grey: black there too.)
            let clear = !matches!(sent, sp_ndi::Sent::Opaque | sp_ndi::Sent::Key);
            let (w, h) = screen.size();
            let pixel = if clear { [0; 4] } else { [0, 0, 0, 255] };
            let pixels = Arc::new(pixel.repeat(w as usize * h as usize));
            let held: Arc<dyn std::any::Any + Send + Sync> = pixels.clone();
            screen.set_key_solid(!clear);
            match screen.show(sp_kms::Pixels { bytes: &pixels, held: &held }) {
                Ok(()) => black += 1,
                Err(e) => crate::applog::problem("output", &format!("\"{name}\" would not take a black picture: {e}")),
            }
        }
        black
    }

    fn unpark(mut self, device: wgpu::Device, queue: wgpu::Queue, painter: Painter, take_off: bool) -> Output {
        let theme = self.kept.frame.theme.clone();
        if take_off {
            self.kept.take_off(&self.live_preview);
        }
        let mut output =
            Output::new(device, queue, painter, theme, self.from_ndi, self.statuses, self.live_preview, self.waker);
        output.cuts_only = self.cuts_only;
        #[cfg(target_os = "linux")]
        for (id, name, screen) in self.planes {
            output.add_planes(id, name, screen);
        }
        output.put_back(self.kept);
        output
    }
}

/// What the screens go on with when everything they draw with is made anew: plain values the
/// window sent, and the sources and outputs, which run on threads of their own.
struct Kept {
    taken_off: TakenOff,
    /// Painted ahead anew: what was painted of it went with the painter.
    ahead: Option<Box<Ahead>>,
    frame: Frame,
    overlay: Overlay,
    next_live_values: Option<crate::live_values::Shown>,
    announcement: Option<Announcement>,
    backdrop: Option<Backdrop>,
    waiting: Option<Arc<sp_render::Waiting>>,
    /// Nothing was on screen (`Output::shows_nothing`).
    bare: bool,
    looks: Vec<(Uuid, crate::screens::Look)>,
    placings: Placings,
    themes: Vec<(Uuid, Arc<Theme>)>,
    stage: Vec<(Uuid, Arc<Theme>)>,
    stage_on: bool,
    dark: Vec<Uuid>,
    identify: Vec<(Uuid, Arc<Slide>, sp_model::Rgba)>,
    identify_since: Instant,
    wall_test: Vec<crate::wall_test::Tested>,
    wall_since: Instant,
    slide_on: Instant,
    step_at: Instant,
    builds_done: BuildsDone,
    end_mark_left_out: Option<Uuid>,
    preview_screen: Option<Uuid>,
    ndi: Vec<(Uuid, NdiOutput)>,
    ndi_silent: Vec<Uuid>,
    ndi_sound: Vec<(Uuid, sp_video::sound::Listening)>,
    decklink: Vec<(Uuid, sp_decklink::DeckLinkOutput)>,
    pretend_lost: Option<PretendLost>,
    pretend_never_back: Option<PretendNeverBack>,
    pretend_slow: Option<PretendSlow>,
    pretend_busy: Option<(Duration, Duration)>,
    pretend_panic: Vec<PretendPanic>,
    started: Instant,
}

impl Kept {
    /// How a screen's black picture is sent while nothing can be drawn: `None` for a stage screen,
    /// which is sent none. Clear for a key and a see-through screen.
    fn black_for(&self, id: Uuid) -> Option<sp_ndi::Sent> {
        if self.stage.iter().any(|(stage, _)| *stage == id) {
            return None;
        }
        let look = screen_look(&self.looks, id);
        Some(if look.key_of.is_some() { sp_ndi::Sent::Key } else { ndi_sent(look.see_through) })
    }

    /// The NDI sources' and DeckLink outputs' part of [`Parked::send_black`]. Says how many of each
    /// were given one.
    fn send_black(&self) -> (usize, usize) {
        let (w, h) = NDI_SIZE;
        let (black, clear) = (black_pixels(false), black_pixels(true));
        let shown_as = |id: Uuid| {
            let sent = self.black_for(id)?;
            Some((if sent == sp_ndi::Sent::Opaque { &black } else { &clear }, sent))
        };
        let (mut sources, mut outputs) = (0, 0);
        for (id, ndi) in &self.ndi {
            let Some((picture, sent)) = shown_as(*id) else { continue };
            sources += 1;
            if ndi_wanted(&ndi.state(), ndi.receivers()) {
                ndi.show_shared_last(w, h, picture.clone(), sent);
            } else {
                ndi.forget_as(matches!(sent, sp_ndi::Sent::Straight | sp_ndi::Sent::Premultiplied));
            }
        }
        for (id, output) in &self.decklink {
            let Some((picture, sent)) = shown_as(*id) else { continue };
            output.show_shared(w, h, picture.clone(), decklink::alpha_of(sent));
            outputs += 1;
        }
        (sources, outputs)
    }

    /// What is on screen goes. (The window is told, and clears the same layers on its side:
    /// `HomeState::output_took_off`.)
    fn take_off(&mut self, live_preview: &LivePreview) {
        self.taken_off = TakenOff::of(&self.frame, self.announcement.as_ref(), &self.overlay);
        self.frame = self.frame.emptied();
        self.overlay = std::mem::take(&mut self.overlay).emptied();
        self.announcement = None;
        // The wall test picture may be what they stopped on.
        self.wall_test.clear();
        // The Backdrop stays under what stays; taken off with everything else, the screens are
        // black, in case its picture was what they stopped on (it is back at the next start,
        // or when it is chosen again).
        if self.backdrop.take().is_some() {
            crate::applog::event("output", "The backdrop was taken off the screens with everything else");
        }
        // The waiting screen stays too, unless it was all the screens showed when they stopped.
        if self.bare && self.waiting.take().is_some() {
            crate::applog::event("output", "The waiting screen was taken off the screens: it was all they showed");
            live_preview.waiting_dropped.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        }
    }
}

/// The app is closing: see [`Output::stop_ndi`].
fn stop_ndi(ndi: &mut Vec<(Uuid, NdiOutput)>, sound: &mut Vec<(Uuid, sp_video::sound::Listening)>) {
    sound.clear();
    let stopping = Instant::now();
    let (names, sources): (Vec<String>, Vec<NdiOutput>) =
        ndi.drain(..).map(|(_, ndi)| (ndi.name().to_owned(), ndi)).unzip();
    if !sources.is_empty() {
        // Together, two seconds at most in all, however many there are.
        NdiOutput::stop_all(sources);
        let took = stopping.elapsed().as_secs_f64() * 1000.0;
        for name in names {
            crate::applog::event("ndi", &format!("NDI \"{name}\" was stopped before closing, in {took:.0} ms"));
        }
    }
}

/// The screens' thread draws no more: it panicked with nothing on screen as often as
/// [`RESTARTS_MOST`] allows, or could not start over. It is not ended: ending it would let go of
/// every window's surface, every NDI source and every DeckLink output, and the room, the stream
/// and the switcher would lose their picture at once. Held, each keeps the last picture it was
/// given (an NDI source and a DeckLink output go on sending theirs, from threads of their own)
/// until the app is closed and started again, which the window asks for. Meanwhile it only lets
/// go of what the window takes away (a screen hidden or switched off, a source or an output
/// stopped), and stops the sources when the app closes; nothing is drawn.
fn hold(output: &mut Output, rx: &Inbox) {
    // Nothing is drawn or waited for briefly any more: Windows' timer is let go.
    output.fine_timer.lower();
    output.live_preview.stopped.store(true, std::sync::atomic::Ordering::Release);
    if let Some(wake) = &output.waker {
        wake();
    }
    while let Ok(msg) = rx.recv() {
        let closing = matches!(msg, OutputMsg::Shutdown);
        // Each is caught by itself: whatever goes wrong letting one thing go, the rest is kept.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
            OutputMsg::Shutdown => output.stop_ndi(),
            OutputMsg::RemoveSurface(id) => output.targets.retain(|target| target.id != id),
            OutputMsg::SetNdi { id, name: None, .. } => {
                output.ndi.retain(|(have, _)| *have != id);
                output.ndi_sound.retain(|(have, _)| *have != id);
                if let Ok(mut shared) = output.ndi_status.lock() {
                    shared.retain(|(have, _)| *have != id);
                }
            }
            OutputMsg::SetDeckLink { id, wanted: None } => output.stop_decklink(id),
            _ => {}
        }));
        if closing {
            return;
        }
    }
}

/// How many panics of the screens' thread with nothing on screen, within [`RESTARTS_WITHIN`],
/// stop it drawing for good: the third does (see `hold`).
const RESTARTS_MOST: usize = 3;
const RESTARTS_WITHIN: Duration = Duration::from_secs(60);

/// What is done after a panic of the screens' thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    /// It starts over and draws what is on screen again.
    Again,
    /// It starts over with what was on screen taken off, and the operator is told.
    TakenOff,
    /// It starts over, with nothing on screen as before.
    StillOff,
    /// It starts over with what is on screen, if anything, and leaves the slide it was painting
    /// ahead for later.
    NotAhead,
    /// It draws no more (see `hold`).
    Held,
}

/// What the screens' thread does after each panic (see `run`).
///
/// - A panic with something on screen: it starts over and draws what is on screen again. A
///   fault that came from a moment's bad luck is over with that, and nobody in the room sees
///   more than a fade cut short; a slide that stays up for an hour may see several.
/// - A panic after it started over and before one drawing of every screen ran to its end: what
///   is on screen most likely makes it, and would make it again at once, so it starts over
///   with the slide, the media, the announcement and the props taken off, leaving the theme's
///   background, and the operator is told. The next thing shown goes on as usual. So does a
///   third panic within [`RESTARTS_WITHIN`], whatever came between (a video with a bad picture
///   in every loop, a show stepping on by itself), so it never goes round without end.
/// - A panic with nothing on screen can't be made by what is on screen: only these are counted,
///   and the third within [`RESTARTS_WITHIN`] stops the drawing. No slide, however bad, takes
///   the outputs down.
#[derive(Default)]
struct Restarts {
    /// It has started over before.
    started_over: bool,
    /// Every panic lately, and those with nothing on screen.
    lately: Vec<Instant>,
    nothing_lately: Vec<Instant>,
    /// Panics during fades, even if the screens drew again or the faults were minutes apart.
    fade_panics: u8,
}

impl Restarts {
    /// Notes a panic now and says what is to be done: `drew` is whether a drawing of every
    /// screen has run to its end since the thread started or started over, `nothing` whether
    /// nothing is on screen, and `fading` whether a fade was under way.
    fn another(&mut self, now: Instant, drew: bool, nothing: bool, fading: bool) -> After {
        self.fade_panics = self.fade_panics.saturating_add(u8::from(fading));
        let recent = |at: &Instant| now.saturating_duration_since(*at) < RESTARTS_WITHIN;
        self.lately.retain(recent);
        self.lately.push(now);
        let again_at_once = std::mem::replace(&mut self.started_over, true) && !drew;
        if nothing {
            self.nothing_lately.retain(recent);
            self.nothing_lately.push(now);
            return if self.nothing_lately.len() >= RESTARTS_MOST { After::Held } else { After::StillOff };
        }
        self.nothing_lately.clear();
        if again_at_once || self.lately.len() >= RESTARTS_MOST { After::TakenOff } else { After::Again }
    }
}

/// What the log says when the screens' thread has started again: `windows` is how many windows
/// it has, and how many of them had their next picture in hand at the panic.
fn restarted_words(after: After, took: Duration, windows: (usize, usize), ndi: usize, decklink: usize) -> String {
    let shown = match after {
        After::TakenOff => {
            "what was on screen was taken off, since it stopped them again before it was drawn, and the operator \
             is told; the next thing shown goes on as usual"
        }
        After::StillOff => "nothing was on screen; if this goes on they stop drawing and keep what they show",
        After::NotAhead => "what is on screen stays, and the slide it was painting ahead is painted when it is shown",
        After::Again | After::Held => "what is on screen is drawn again everywhere",
    };
    let (windows, in_hand) = windows;
    format!(
        "The screens stopped on an error (the crash line before this one says which) and were started again in \
         {:.0} ms, with {windows} windows ({in_hand} with a picture in hand at the error, each set up again), \
         {ndi} NDI sources and {decklink} DeckLink outputs: {shown}.",
        took.as_secs_f64() * 1000.0
    )
}

/// What the log says when the screens draw no more. (The window says the output has stopped.)
fn restarts_over_words() -> String {
    format!(
        "The screens stopped on an error {RESTARTS_MOST} times within {} seconds with nothing on screen, and are \
         not started again. They keep what they show; restart SoftPresenter to bring them back.",
        RESTARTS_WITHIN.as_secs()
    )
}

/// The line for a screen's window that said its size is nothing, as a minimised one does.
fn minimised_words(name: &str, (w, h): (u32, u32)) -> String {
    format!(
        "The window of \"{name}\" says it has no size (minimised): its pictures go on being drawn at {w} x {h}, and \
         nothing is set up again"
    )
}

/// Whether the screens' painter and the window's are made one after the other as the app starts
/// (`OutputHandle::spawn`, `run`): only where the graphics draw through OpenGL. There every
/// thread that draws shares the one context the graphics library keeps, held for the whole of
/// each pipeline's compile and link and of each drawing handed in, however long the driver
/// takes, and a thread that waits longer than 6 s for it is taken to be in a deadlock: the
/// program ends. Painters made at the same moment had one thread wait for the other's compiles
/// (an Intel HD Graphics 5500 on Windows 10 crashed so, when the limit was 1 s). So on OpenGL
/// the screens' thread makes its painter and readies it for video while the window's thread
/// waits; then the window's thread sets its window up and makes its painters while the screens'
/// thread waits, before it draws anything (each of its passes asks the device to look at what
/// is done, which takes the context too). Metal, DirectX 12 and Vulkan let each thread go on by
/// itself: there both are made at once, as before.
/// Testing aid: SOFTPRESENTER_PAINTERS_TOGETHER=1 makes them at once on OpenGL too (`0`, `off`,
/// `no` or `false` leave it off, as an empty value does).
fn one_painter_at_a_time(device: &wgpu::Device) -> bool {
    let together = crate::testing_aids::var("SOFTPRESENTER_PAINTERS_TOGETHER")
        .is_some_and(|asked| !matches!(asked.trim().to_ascii_lowercase().as_str(), "" | "0" | "off" | "no" | "false"));
    device.adapter_info().backend == wgpu::Backend::Gl && !together
}

/// The two ends of the start's hand-off on OpenGL (`one_painter_at_a_time`), the screens'
/// thread's side: told the screens' painter is made, and waits for the window's.
struct HandOff {
    one_at_a_time: bool,
    painter_made: Sender<()>,
    window_made: Receiver<()>,
}

/// How long one thread waits for the other's painters as the app starts on OpenGL, at most:
/// long enough for a slow driver's thirty-odd compiles, and then each goes on as on the other
/// graphics, where a wait for the context over 6 s ends the program with a crash report instead
/// of a start that never comes (a copy still starting blocks the next one, and on Windows its
/// window isn't shown yet).
pub(crate) const PAINTERS_WAIT: Duration = Duration::from_secs(60);

/// How often the log says a thread is still waiting for the other's painters.
const PAINTERS_SAID_EVERY: Duration = Duration::from_secs(5);

/// Whose painters a thread waits for (`wait_for_painters`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Painters {
    /// The screens' painter, waited for by the window's thread.
    Screens,
    /// The window's painters, waited for by the screens' thread.
    Window,
}

/// How a wait for the other thread's painters ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Waited {
    /// They were made.
    Made,
    /// They couldn't be: the other thread let go without saying they were made (its painter
    /// couldn't be made, it panicked, or the start ended).
    NotMade,
    /// Not in `most`: this thread goes on beside them.
    TooLong,
}

/// Waits for the other thread's word that its painters are made, up to `most`, saying in the
/// log every `every` that it is still waiting, and then how the wait ended.
fn wait_for_painters(made: &Receiver<()>, whose: Painters, most: Duration, every: Duration) -> Waited {
    let began = Instant::now();
    let waited = loop {
        let left = most.saturating_sub(began.elapsed());
        if left.is_zero() {
            break Waited::TooLong;
        }
        match made.recv_timeout(every.min(left)) {
            Ok(()) => break Waited::Made,
            Err(RecvTimeoutError::Disconnected) => break Waited::NotMade,
            Err(RecvTimeoutError::Timeout) if began.elapsed() < most => {
                let now = began.elapsed().as_secs_f64();
                let words = match whose {
                    Painters::Screens => format!("OpenGL: the window has waited {now:.0} s for the screens' painter"),
                    Painters::Window => format!("OpenGL: the screens have waited {now:.0} s for the window's painters"),
                };
                crate::applog::event("gpu", &words);
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    let words = painters_waited_words(waited, whose, began.elapsed(), most);
    match waited {
        Waited::TooLong => crate::applog::problem("gpu", &words),
        Waited::Made | Waited::NotMade => crate::applog::event("gpu", &words),
    }
    waited
}

/// What the log says of a wait for the other thread's painters (`wait_for_painters`). One that
/// ran out is a problem, which a report keeps: said without an apostrophe after a word, which a
/// report would take for a quotation (`reports::scrub::problem_line`).
fn painters_waited_words(waited: Waited, whose: Painters, took: Duration, most: Duration) -> String {
    let seconds = took.as_secs_f64();
    let most = most.as_secs();
    match (waited, whose) {
        (Waited::Made, Painters::Screens) => {
            format!("OpenGL: the screens' painter was made first, alone; the window's waited {seconds:.1} s for it")
        }
        (Waited::Made, Painters::Window) => {
            format!("OpenGL: the window's painters were made; the screens waited {seconds:.1} s for them")
        }
        (Waited::NotMade, Painters::Screens) => {
            format!("OpenGL: the screens' painter could not be made; the window goes ahead after {seconds:.1} s")
        }
        (Waited::NotMade, Painters::Window) => {
            format!("OpenGL: the window's painters could not be made; the screens go ahead after {seconds:.1} s")
        }
        (Waited::TooLong, Painters::Screens) => format!(
            "OpenGL: the painter of the screens was not made within {most} s; the window goes ahead beside it, \
             and a wait for the context over 6 s ends the program again"
        ),
        (Waited::TooLong, Painters::Window) => format!(
            "OpenGL: the painters of the window were not made within {most} s; the screens go ahead beside \
             them, and a wait for the context over 6 s ends the program again"
        ),
    }
}

/// The screens' painter, readied for video: made as the thread starts, and again each time it
/// starts over (see `Output::start_again`). `None`, with the log told, where it can't be made.
fn screens_painter(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Painter> {
    // How long the painter's shaders took to build, on this thread, beside the window's own
    // start (the log's "steps after the window" line): said each time the painter is made.
    let making = Instant::now();
    let mut painter = match Painter::new(device) {
        Ok(painter) => {
            crate::applog::event("output", &format!("The screens' painter was made in {:?}", making.elapsed()));
            painter
        }
        Err(e) => {
            crate::applog::problem("output", &format!("The screens cannot draw on this computer: {e}"));
            return None;
        }
    };
    // Videos the system plays reach the GPU through a small compute pass, and the planes FFmpeg
    // gives are turned into colours by another: compiled now, not when the first video's first
    // picture comes. So is all else a video's first picture would be the first to need, up to
    // the size FFmpeg gives the screens' videos (1080p).
    let preparing = Instant::now();
    // (Not with a device that has been lost since the painter was begun: whoever asked for the
    // painter finds that out, and makes another with the next device.)
    let ready = sp_render::unless_lost(|| {
        #[cfg(target_os = "macos")]
        if let Err(e) = painter.prepare_texture_copy(device) {
            crate::applog::problem("output", &format!("Videos the system plays can't be drawn on this computer: {e}"));
        }
        painter.prepare_video(device, queue, 1920, 1080)
    });
    match ready {
        Some(Ok(())) => crate::applog::event(
            "output",
            &format!("The screens' painter was readied for a 1920 x 1080 video in {:?}", preparing.elapsed()),
        ),
        Some(Err(e)) if !sp_render::device_lost() => {
            crate::applog::problem("output", &format!("The screens' painter couldn't be readied for video: {e}"));
        }
        _ => crate::applog::event(
            "output",
            "The screens' painter was not readied for video: the graphics device was lost meanwhile",
        ),
    }
    // Testing aid: SOFTPRESENTER_OUTPUT_ROOM (see `output_room`).
    if let Some(room) = crate::testing_aids::var("SOFTPRESENTER_OUTPUT_ROOM").as_deref().and_then(output_room) {
        painter.keep_scratch_at(Some(room));
    }
    Some(painter)
}

/// What a frame held behind its slide, set aside while the video on the Announcements layer
/// stands in for it (`Output::told_show`), and the still that video is shown as until its
/// first picture comes.
struct SetAside {
    video: Option<sp_video::Frames>,
    media: Option<Picture>,
    media_fit: sp_model::ImageFit,
    ndi_media: Option<String>,
    media_transition: sp_model::Transition,
    still: Option<Picture>,
}

/// What becomes of the picture kept of a video that left (for the dissolve to the one that
/// follows) when a frame is told.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Left {
    /// The frame has the same video (or none, as before): what is kept stays as it is.
    Stays,
    /// The video leaves and none follows: nothing is kept.
    LetGo,
    /// Another video follows: the leaving one's picture is kept.
    Kept,
}

/// [`Left`] for a frame with the same video as the one shown (`same_video`) or not, and with a
/// video or none (`has_video`). The same frame told again before its drawing, as the app does
/// after an announcement's end, must not let go of the picture just kept: the screens then
/// faded to the video's still and jumped to its picture.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn left_when_told(same_video: bool, has_video: bool) -> Left {
    match (same_video, has_video) {
        (true, _) => Left::Stays,
        (false, true) => Left::Kept,
        (false, false) => Left::LetGo,
    }
}

/// Whether a picture lent as planes for a box on a slide is turned into pixels on the
/// processor: it lies in the display's own memory (`in_display_memory`) and slides are painted
/// on the processor (`processor`), whose painter can't draw from planes. Planes in ordinary
/// memory, and any planes where the GPU paints the slides, are turned by the GPU as always.
fn turned_on_processor(in_display_memory: bool, processor: bool) -> bool {
    in_display_memory && processor
}

impl SetAside {
    /// Puts a video (`video`, shown as `still` until its first picture and filling the screen
    /// as `fit` says) into `frame` in the place of what it holds behind its slide, which is
    /// handed back to be kept. The video comes and goes by the transition set for everything,
    /// as the Announcements layer does.
    fn take(
        frame: &mut Frame,
        video: Option<sp_video::Frames>,
        still: Option<Picture>,
        fit: sp_model::ImageFit,
    ) -> SetAside {
        let usual = frame.usual;
        SetAside {
            video: std::mem::replace(&mut frame.video, video),
            media: std::mem::replace(&mut frame.media, still.clone()),
            media_fit: std::mem::replace(&mut frame.media_fit, fit),
            ndi_media: frame.ndi_media.take(),
            media_transition: std::mem::replace(&mut frame.media_transition, usual),
            still,
        }
    }

    /// Puts back into `frame` what [`SetAside::take`] took out of it.
    fn put_back(&self, frame: &mut Frame) {
        frame.video = self.video.clone();
        frame.media = self.media.clone();
        frame.media_fit = self.media_fit;
        frame.ndi_media = self.ndi_media.clone();
        frame.media_transition = self.media_transition;
    }
}

impl Output {
    /// The screens are told what they show (`OutputMsg::Show`). True when it asks for a new
    /// picture, faded to.
    ///
    /// On displays' planes, a video that plays on the Announcements layer alone, filling the
    /// screen on black, hides everything under the layer on every screen that shows it. Where
    /// every screen does (`Output::standing_in`), the frame is taken with that video in the
    /// place of what it holds behind the slide, and the screens draw it as a video behind no
    /// slide (`content_for`): it goes onto each display's video plane, from its player's own
    /// thread, as any video behind does, with whatever is over the layer on the slide's plane.
    /// Before, it was painted into the slide over the video behind, picture by picture: 14 to
    /// 15 of a 60 fps video's pictures a second on a Raspberry Pi 5 and 4 to 5 on a Pi 4. What
    /// the frame truly holds is set aside (`SetAside`) and comes back with the next frame told
    /// once the video stands in no longer; nothing takes the hidden video's pictures meanwhile
    /// (its player and its sound go on).
    ///
    /// The plane changes hands at the video's first picture, not before: until it has come the
    /// layer's slide shows the video's still, as it does everywhere (`stand_in_waits`), and
    /// the dissolve to the video then starts with a picture of it to show.
    fn told_show(&mut self, mut frame: Frame) -> bool {
        let was = self.behind.take();
        let wanted = self.standing_in(&frame, was.is_some());
        #[cfg(target_os = "linux")]
        if let (Some(_), None, Some(shown)) = (&was, &wanted, &self.announcement) {
            let on = |look: &crate::screens::Look| shown.shows_on(look);
            let road = self.stand_in_road_words(&frame, false, &on);
            crate::applog::event(
                "output",
                &format!("The announcement's video is on the displays' video planes no longer: {road}"),
            );
        }
        self.stand_in_waits = wanted.as_ref().is_some_and(|(_, video, _)| !video.has_picture());
        if let Some((name, video, fit)) = wanted.filter(|_| !self.stand_in_waits) {
            let same = was.as_ref().is_some_and(|_| self.frame.video.as_ref().is_some_and(|had| had.same(&video)));
            let still = if same { was.and_then(|was| was.still) } else { sp_render::shown_picture(&name) };
            self.behind = Some(SetAside::take(&mut frame, Some(video), still, fit));
        }
        self.take_show(frame)
    }

    /// The screens are told what the Announcements layer shows (`OutputMsg::Announcement`).
    /// True when it asks for a new picture, faded to.
    fn told_announcement(&mut self, announcement: Option<Announcement>) -> bool {
        let new = self.take_announcement(announcement);
        self.stand_in_again() || new
    }

    /// The frame as the screens were last told it: what `told_show` set aside is put back.
    fn told_frame(&self) -> Frame {
        let mut frame = self.frame.clone();
        if let Some(behind) = &self.behind {
            behind.put_back(&mut frame);
        }
        frame
    }

    /// Takes the frame last told again when the video that stands in for what is behind the
    /// slide is no longer the one that should (`told_show`): an announcement came or went, or
    /// the screens changed. True when that asks for a new picture, faded to.
    fn stand_in_again(&mut self) -> bool {
        if self.behind.is_none() && self.announcement.as_ref().is_none_or(|shown| shown.video.is_none()) {
            self.stand_in_waits = false;
            return false;
        }
        let told = self.told_frame();
        let stands = self.behind.as_ref().and(self.frame.video.as_ref());
        let wanted = self.standing_in(&told, self.behind.is_some());
        self.stand_in_waits = wanted.as_ref().is_some_and(|(_, video, _)| !video.has_picture());
        let same = match (wanted.filter(|_| !self.stand_in_waits), stands) {
            (Some((_, wanted, _)), Some(stands)) => wanted.same(stands),
            (None, None) => true,
            _ => false,
        };
        !same && self.told_show(told)
    }

    /// The video on the Announcements layer that is painted in the layer's slide, if one
    /// plays: none while it stands in for the video behind (`told_show`).
    fn announced_video(&self) -> Option<&(String, sp_video::Frames)> {
        self.announcement.as_ref().filter(|_| self.behind.is_none())?.video.as_ref()
    }

    /// The screens are told what they show (`told_show`, which may have put a video that
    /// stands in into the frame). True when it asks for a new picture, faded to.
    fn take_show(&mut self, mut frame: Frame) -> bool {
        let mut new = false;
        if self.taken_off.leave_off_show(&mut frame) {
            crate::applog::event("output", LEFT_OFF);
        }
        let now = Instant::now();
        // The next slide's pictures are read meanwhile, so it goes on at once.
        if let Some(next) = frame.next.as_deref() {
            let asking = Instant::now();
            sp_render::read_ahead(next);
            self.held.since(Part::Locks, For::Nothing, asking);
        }
        let going = going_on(&self.frame, &frame);
        if going.new_slide {
            // Another slide: a mark left out is said again should it come back.
            self.end_mark_left_out = None;
            // (And its pictures are waited for again: see `Output::waited_for`.)
            (self.waits_wasted, self.no_waiting) = (0, false);
            // Builds that start with the slide wait for its transition to end.
            let seconds = if self.only_cuts() { 0.0 } else { frame.transition.duration() };
            (self.slide_on, self.step_at) = (now + Duration::from_secs_f32(seconds), now);
            self.builds_done = BuildsDone::all(frame.build_finished || frame.build_step > 0);
            new = true;
            // Testing aid: SOFTPRESENTER_OUTPUT_PANIC (see `PretendPanic`).
            self.pretend_panic.iter_mut().for_each(PretendPanic::new_slide);
            crate::graphics_lost::new_slide();
        } else if frame.build_finished && (!self.frame.build_finished || frame.build_step != self.frame.build_step)
            || frame.build_step < self.frame.build_step
        {
            // What was still to come is there now; stepping back shows the builds still done as they
            // were, without moving them again.
            self.builds_done = BuildsDone::all(true);
        } else if frame.build_step > self.frame.build_step {
            // A click build is drawn moving on the slide already there, not faded to.
            self.step_at = now;
            self.builds_done.last_click = false;
            // What comes with the slide has started by a click: here too, where the time before it was
            // not seen (a box that follows a main computer has only its newest state).
            if let Some(slide) = frame.slide.as_deref().filter(|slide| slide.starts_by_itself())
                && let Ok(waits) = Duration::try_from_secs_f32(slide.waits(0))
            {
                (self.slide_on, self.builds_done) = started_by_a_click(self.slide_on, self.builds_done, waits, now);
            }
        } else if box_videos_change(&self.frame, &frame) {
            // A video in a box that comes, or left, by itself: the slide around it stays as it is.
        } else {
            new = true;
        }
        // Another video, or none: its last picture goes, and its still shows until
        // the new one's first picture comes.
        let same_video = match (&self.frame.video, &frame.video) {
            (Some(was), Some(now)) => was.same(now),
            (None, None) => true,
            _ => false,
        };
        // On a display's planes, what a screen shows with the video that leaves is
        // kept whole while that video's last picture can still be read: a dissolve
        // to the video that follows starts from it.
        // (Only when the video changes: the same frame told again before its drawing,
        // as after an announcement's end, would let go of the picture just kept.)
        #[cfg(target_os = "linux")]
        match left_when_told(same_video, frame.video.is_some()) {
            Left::Stays => {}
            Left::LetGo => self.keep_left_video(false),
            Left::Kept => self.keep_left_video(true),
        }
        if !same_video {
            self.video_picture = None;
            self.video_texture = None;
            // The GPU memory's blocks before the new video's first picture, to
            // set beside them should that picture be held.
            self.look_at_gpu_memory();
        }
        // A video box that stops playing goes back to its still.
        for (file, _) in &self.frame.slide_video {
            if !frame.slide_video.iter().any(|(still, _)| still == file) {
                let forgetting = Instant::now();
                sp_render::forget_picture(file);
                self.box_pictures.forget(file);
                self.held.since(Part::Locks, For::Nothing, forgetting);
            }
        }
        for page in pages_to_lend_again(&self.frame.slide_video, &frame.slide_video) {
            page.lend_again();
        }
        // Another slide, its words hidden or shown again, another video or picture
        // behind it: should the GPU be slow with it, it gets all its tries. The same
        // picture sent again does not: that would put off for good the telling of
        // the operator.
        if going.new_slide || going.words || going.new_media || !same_video {
            self.new_tries();
        }
        self.look = going.look;
        self.frame = frame;
        new
    }

    /// The screens are told what the Announcements layer shows (`OutputMsg::Announcement`).
    /// True when it asks for a new picture, faded to.
    fn take_announcement(&mut self, mut announcement: Option<Announcement>) -> bool {
        let mut new = false;
        if self.taken_off.leave_off_announcement(&mut announcement) {
            crate::applog::event("output", LEFT_OFF);
        }
        // A video that stops playing on the layer goes back to its still (unless a
        // box on the slide plays the same file).
        let was = self.announcement.as_ref().and_then(Announcement::video_name).map(str::to_owned);
        let now = announcement.as_ref().and_then(Announcement::video_name);
        if let Some(was) = was
            && now != Some(was.as_str())
            && !self.frame.slide_video.iter().any(|(file, _)| *file == was)
        {
            let forgetting = Instant::now();
            sp_render::forget_picture(&was);
            self.box_pictures.forget(&was);
            self.held.since(Part::Locks, For::Nothing, forgetting);
        }
        let same = match (&self.announcement, &announcement) {
            (Some(before), Some(after)) => before.same_picture(after),
            _ => false,
        };
        self.announcement = announcement;
        // A new announcement goes on over what is there by the transition set, and
        // gets all its tries.
        if !same {
            self.new_tries();
            self.look = announcement_look(&self.frame);
            new = true;
        }
        new
    }
}

impl Output {
    /// The screens' state as the thread starts: nothing on screen, no window, no source.
    #[allow(clippy::too_many_arguments)]
    fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        painter: Painter,
        theme: Arc<Theme>,
        from_ndi: Sender<OutputMsg>,
        (ndi_status, decklink_status): (NdiStatuses, decklink::Statuses),
        live_preview: Arc<LivePreview>,
        waker: Option<Waker>,
    ) -> Output {
        // Where slides are painted on the processor, the pictures asked for ahead are painted
        // on a thread of their own, which says here when one is finished: this thread then
        // only sends the finished picture to the GPU.
        let mut painter = painter;
        let tell = from_ndi.clone();
        if painter.paint_on_worker(move || {
            let _ = tell.send(OutputMsg::Painted);
        }) {
            crate::applog::event("output", "Slides are painted on the processor, on a thread of their own");
        }
        let blend = sp_render::FadeBlend::new(&device)
            .inspect_err(|why| {
                crate::applog::problem(
                    "output",
                    &format!("The renderer paints every fade and slide whole, as the graphics refuse the blend for them: {why}"),
                );
            })
            .ok();
        let media_pass = if blend.is_some() && media_pass_wanted() && !painter.paints_on_processor() {
            sp_render::MediaPass::new(&device)
                .inspect_err(|why| {
                    crate::applog::problem(
                        "output",
                        &format!("The renderer paints every picture behind a slide, as the graphics refuse the pass for it: {why}"),
                    );
                })
                .ok()
        } else {
            None
        };
        Output {
            painter,
            owed: None,
            waits_wasted: 0,
            no_waiting: false,
            video_opening: false,
            ahead: None,
            line_before_ahead: None,
            over_moved: false,
            over_made: OverMade::default(),
            #[cfg(target_os = "linux")]
            left: Vec::new(),
            #[cfg(target_os = "linux")]
            cut_shown: None,
            behind: None,
            stand_in_waits: false,
            sent_added_at: None,
            #[cfg(target_os = "linux")]
            stood_in: None,
            held_still: Vec::new(),
            fonts: Fonts::new(),
            frame: Frame {
                media: None,
                ndi_media: None,
                video: None,
                media_fit: sp_model::ImageFit::Fill,
                slide_video: Vec::new(),
                ndi: Vec::new(),
                slide: None,
                theme,
                version: None,
                enabled: true,
                transition: sp_model::Transition::of(sp_model::TransitionKind::Cut),
                media_transition: sp_model::Transition::of(sp_model::TransitionKind::Cut),
                usual: sp_model::Transition::default(),
                next: None,
                about: crate::stage::About::default(),
                build_step: 0,
                build_finished: false,
                words_hidden: false,
                end_mark: None,
                voxlive: false,
            },
            targets: Vec::new(),
            fading: None,
            caching_fade: false,
            ndi: Vec::new(),
            ndi_silent: Vec::new(),
            ndi_sound: Vec::new(),
            from_ndi,
            ndi_target: None,
            ndi_black: [None, None],
            ndi_part: None,
            ndi_place: None,
            ndi_pending: Vec::new(),
            ndi_buffers: Vec::new(),
            ndi_dirty: None,
            ndi_live_values_owed: HashSet::new(),
            ndi_put_off: false,
            ndi_only_film: false,
            ndi_drawn_for: Vec::new(),
            ndi_shown: Vec::new(),
            ndi_fades: Vec::new(),
            ndi_fade_owed: false,
            ndi_fade_due: None,
            ndi_after_fade: None,
            video_moves: 0,
            ndi_lost: Lost::default(),
            ndi_lost_trouble: crate::applog::Lasting::default(),
            // Testing aid: SOFTPRESENTER_NDI_LOSE (see `PretendLost`).
            pretend_lost: crate::testing_aids::var("SOFTPRESENTER_NDI_LOSE").as_deref().and_then(PretendLost::parse),
            // Testing aid: SOFTPRESENTER_NDI_NEVER_BACK (see `PretendNeverBack`).
            pretend_never_back: crate::testing_aids::var("SOFTPRESENTER_NDI_NEVER_BACK")
                .as_deref()
                .and_then(PretendNeverBack::parse),
            // Testing aid: SOFTPRESENTER_NDI_SAMPLE (see `NdiSample`).
            ndi_sample: crate::testing_aids::var("SOFTPRESENTER_NDI_SAMPLE").as_deref().and_then(NdiSample::parse),
            ndi_unanswered_said: [UNANSWERED_SAID_EVERY; 2].map(crate::applog::Sparing::new),
            ndi_status,
            decklink: Vec::new(),
            decklink_status,
            identify: Vec::new(),
            identify_since: Instant::now(),
            wall_test: Vec::new(),
            wall_since: Instant::now(),
            wall_scenes: Vec::new(),
            identify_theme: Arc::new(Theme::builtin()),
            end_mark_left_out: None,
            dark: Vec::new(),
            stage: Vec::new(),
            stage_on: true,
            looks: Vec::new(),
            placings: Placings::default(),
            backdrop: None,
            waiting: None,
            for_another: false,
            themes: Vec::new(),
            plain_themes: Vec::new(),
            voxlive_free: Default::default(),
            slide_on: Instant::now(),
            step_at: Instant::now(),
            builds_done: BuildsDone::default(),
            overlay: Overlay { clock_12: true, ..Overlay::default() },
            next_live_values: None,
            live_values_after: None,
            values_came: None,
            values_paints: [0; 3],
            video_picture: None,
            video_texture: None,
            box_pictures: BoxPictures::new(),
            capture_pictures: HashMap::new(),
            #[cfg(target_os = "macos")]
            video_import: None,
            announcement: None,
            look: sp_model::Transition::of(sp_model::TransitionKind::Cut),
            cuts_only: false,
            drawn_in_software: draws_in_software(&device),
            software_said: false,
            ndi_trouble: crate::applog::Lasting::default(),
            ndi_debt: Debt::default(),
            preview_debts: [Debt::default(); 2],
            preview_behind: None,
            pretend_busy: crate::testing_aids::var("SOFTPRESENTER_PREVIEW_BUSY")
                .and_then(|asked| pretend_preview_busy(&asked)),
            round: Round::default(),
            // Testing aid: SOFTPRESENTER_GPU_TOO_SLOW (see `PretendSlow`).
            pretend_slow: crate::testing_aids::var("SOFTPRESENTER_GPU_TOO_SLOW")
                .as_deref()
                .and_then(PretendSlow::parse),
            // Testing aid: SOFTPRESENTER_OUTPUT_PANIC (see `PretendPanic`).
            pretend_panic: crate::testing_aids::var("SOFTPRESENTER_OUTPUT_PANIC")
                .as_deref()
                .map(PretendPanic::parse_all)
                .unwrap_or_default(),
            taken_off: TakenOff::default(),
            drew_whole: false,
            started_again: false,
            fade_cache: blend.is_some() && fade_cache_wanted(),
            steady: Vec::new(),
            steady_before: Vec::new(),
            fade_drawn: None,
            blend,
            media_pass,
            media_pass_said: HashMap::new(),
            started: Instant::now(),
            timing: crate::applog::Timing::new("screen drawings"),
            video_pictures: 0,
            seconds: SecondsDrawn::default(),
            clock_asked: (0, 0),
            // A tester's switch: SOFTPRESENTER_HELD_PASSES=<ms> has shorter passes written too.
            held: Held::new(Instant::now())
                .writing_from(held::written_from_asked(std::env::var("SOFTPRESENTER_HELD_PASSES").ok().as_deref())),
            drawing_asked: Instant::now(),
            fine_timer: sp_winapi::FineTimer::new(),
            fine_timer_said: false,
            adapter: None,
            present_modes_said: Vec::new(),
            gpu_memory: gpu_memory::Watch::default(),
            live_preview,
            waker,
            preview_targets: Vec::new(),
            preview_blitter: None,
            preview_place: None,
            previewed_at: [Instant::now(); 2],
            #[cfg(target_os = "linux")]
            video_room: planes::VideoRoom::default(),
            slide_changes: slide_changes::SlideChanges::default(),
            video_moved_at: Instant::now(),
            empty_looks: 0,
            stillness: Stillness::new(Instant::now()),
            video_came_at: None,
            ndi_pictures: NdiPictures::default(),
            input_delay: InputDelay::default(),
            build_unfinished: false,
            drawing_picture_changes: false,
            video_changed: false,
            preview_shown: None,
            preview_fade: None,
            preview_screen: None,
            windows_behind: None,
            capture_asked: false,
            step_due: None,
            close_marks: Vec::new(),
            close_again_at: None,
            blitters: Vec::new(),
            device,
            queue,
        }
    }
}

/// Why the screens' thread's work ended.
enum Served {
    Closing,
    DeviceLost,
}

/// What the screens' thread waits for when nothing is left to do: how long at most, and with it what
/// is done when that time is over with no message.
#[derive(Clone, Copy, Debug)]
enum Wait {
    /// The next step of a fade, a build or a crawl, which a window's next picture paces: no wait.
    StepNow,
    /// The next step, where nothing else paces it.
    Step(Duration),
    /// NDI pictures on their way back from the GPU.
    NdiBack(Duration),
    /// The next picture of the output for a testing aid.
    Capture(Duration),
    /// The next second, for the screens that show the time, or a playing video's next picture; with
    /// `values_first`, live values due to be drawn before that.
    Second { most: Duration, values_first: bool },
    /// A playing video's next picture.
    Video(Duration),
    /// Nothing moves: a message, or a look at what the GPU still holds if there is a time.
    Rest(Option<Duration>),
}

impl Wait {
    /// Waits for a message, until this wait's time is over.
    fn message(self, output: &mut Output, rx: &Inbox) -> Result<OutputMsg, RecvTimeoutError> {
        match self {
            Wait::StepNow => Err(RecvTimeoutError::Timeout),
            Wait::Step(most)
            | Wait::NdiBack(most)
            | Wait::Capture(most)
            | Wait::Second { most, .. }
            | Wait::Video(most)
            | Wait::Rest(Some(most)) => output.idle_for(most, rx),
            Wait::Rest(None) => output.rest(rx).map_err(|_| RecvTimeoutError::Disconnected),
        }
    }
}

/// What the screens' thread goes on with: a message, or a wait (to begin, or over with no message).
type Woken = Result<OutputMsg, Wait>;

/// The screens' thread's work, until the app closes (or the window's side has gone), or the
/// graphics device is lost.
///
/// The one place where it waits for what is next. On a Mac all it does from one such wait to the next
/// has an autorelease pool of its own, emptied before it waits: this thread has no loop of the
/// system's to empty one, and what the system left in it for each picture of a video stayed for as
/// long as the app ran.
fn serve(output: &mut Output, rx: &Inbox) -> Served {
    // Started, or started over after a panic that may have had the message in hand: the next
    // capture picture says so again.
    INPUT_PICTURE_SAID.store(false, std::sync::atomic::Ordering::Release);
    output.held.begin(Instant::now(), output.totals());
    // Started over: the video's picture now is taken before the drawing the thread asked itself
    // for, which then shows it (the player lends it again: see `Output::start_again`).
    if std::mem::take(&mut output.started_again) {
        crate::main_pool::pass(|| output.take_video_picture());
    }
    let mut woken = None::<Woken>;
    loop {
        let next = match crate::main_pool::pass(|| one_pass(output, rx, woken.take())) {
            Ok(next) => next,
            Err(ended) => return ended,
        };
        woken = Some(match next {
            Ok(msg) => Ok(msg),
            Err(wait) => match wait.message(output, rx) {
                Ok(msg) => Ok(msg),
                Err(RecvTimeoutError::Timeout) => Err(wait),
                Err(RecvTimeoutError::Disconnected) => return Served::Closing,
            },
        });
    }
}

/// Looks for what the screens' thread does next, and does what is due meanwhile: a message that is
/// there already, or what to wait for. `None` when it has drawn, and is to look again.
fn look(output: &mut Output, rx: &Inbox) -> Result<Option<Woken>, Served> {
    if sp_render::device_lost() {
        return Err(Served::DeviceLost);
    }
    // For the log, a pass begins at each look as at the end of each wait: one held up is written
    // there with where its time went.
    output.end_pass();
    output.held.begin(Instant::now(), output.totals());
    // A cut whose line in the log waits for the display to say when it showed it.
    #[cfg(target_os = "linux")]
    output.say_cut_shown(false);
    // The GPU library lets go of what a finished drawing used (a bind group and a texture
    // view for every picture the renderer paints) only when the device is asked to look,
    // and nothing else asks: without this, each frame drawn left about a kilobyte behind,
    // for good (a few thousand objects for every half minute of video). It never waits.
    let polled = Instant::now();
    let _ = output.device.poll(wgpu::PollType::Poll);
    output.held.since(Part::Poll, For::Nothing, polled);
    // A window's X that couldn't be shown a moment ago is tried again.
    if output.close_again_at.is_some_and(|at| at <= Instant::now()) {
        output.show_windows_again();
    }
    // (Before the messages are looked for: whatever was asked before the file was made is there.)
    output.capture_asked = output.capture_asked || capture_asked_for();
    // What the operator has asked for meanwhile comes first: it is drawn at once, in place
    // of a picture that was due to be drawn again.
    match rx.try_recv() {
        Ok(msg) => return Ok(Some(Ok(msg))),
        Err(TryRecvError::Empty) => {}
        Err(TryRecvError::Disconnected) => return Err(Served::Closing),
    }
    // A picture the GPU was too slow with a moment ago is drawn again when its time comes,
    // whatever else the thread is waiting for.
    if !output.draw_again_if_due() && output.draw_live_value_changes() {
        return Ok(None);
    }
    // While a fade is under way, look for messages without waiting, so it keeps moving (a
    // window's next picture paces it, or `step_due` where none does); otherwise sleep until
    // there is one.
    let wait = if output.fading.is_some() || output.building() || output.scrolling() || output.marks_move() {
        match output.step_in() {
            None => match rx.try_recv() {
                Ok(msg) => return Ok(Some(Ok(msg))),
                Err(TryRecvError::Empty) => Wait::StepNow,
                Err(TryRecvError::Disconnected) => return Err(Served::Closing),
            },
            Some(wait) => Wait::Step(wait),
        }
    } else if output.ndi_waiting() {
        // NDI pictures on their way back from the GPU are looked for every couple of
        // milliseconds (never waited on), with a playing video kept going meanwhile.
        Wait::NdiBack(Duration::from_millis(2))
    } else if capture_wanted() {
        // Testing aid: while a picture of the output is still to be taken, keep drawing, so
        // it is taken even where no window asks to be drawn (a quiet run's are hidden).
        Wait::Capture(Duration::from_millis(200))
    } else if output.ticks() {
        // Stage screens show the time: wake at the start of each second to redraw them.
        let into_second = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(Duration::ZERO, |since| Duration::from_nanos(u64::from(since.subsec_nanos())));
        // A second that began during a fade, or a drawing that took long, is drawn at once. (Not
        // with no wait at all: whatever is asked for meanwhile comes first.)
        let wait = if output.clock_due() {
            Duration::from_millis(1)
        } else if output.plays_video() {
            // A playing video is looked at for a new picture far more often.
            output.video_wait()
        } else {
            Duration::from_secs(1).saturating_sub(into_second) + Duration::from_millis(5)
        };
        // No longer than until a picture the GPU was too slow with is due again.
        let most = output.draw_again_in().map_or(wait, |due| wait.min(due));
        let values_first = output.live_values_in().is_some_and(|due| due < most);
        Wait::Second { most, values_first }
    } else if output.plays_video() {
        Wait::Video(output.video_wait())
    } else {
        // Nothing moves until the next message: memory a heavy picture took is given back.
        // That never waits here; while the GPU still holds some of it, or a picture it was
        // too slow with is to be drawn again, the thread comes back in a moment to look.
        let resting = Instant::now();
        let pictures_due = output.rest_pictures();
        let rested = output.painter.rest(&output.device, &output.queue);
        output.held.since(Part::Rest, For::Nothing, resting);
        // The next look asks the GPU again, and draws a picture again if it is due.
        Wait::Rest(output.look_again_in(rested).into_iter().chain(pictures_due).min())
    };
    Ok(Some(Err(wait)))
}

/// One pass of the screens' thread, from the end of one wait to the beginning of the next: does what
/// it was woken for (a message, or a wait that was over with none), then looks for what is next.
fn one_pass(output: &mut Output, rx: &Inbox, mut woken: Option<Woken>) -> Result<Woken, Served> {
    loop {
        // What it was woken for comes first, and is done once: the next time round, it looks.
        let first = match woken.take() {
            None => match look(output, rx)? {
                Some(next) => return Ok(next),
                None => continue,
            },
            Some(Ok(msg)) => Some(msg),
            Some(Err(Wait::StepNow)) => None,
            // Woken before the step: an NDI picture may be back from the GPU.
            Some(Err(Wait::Step(_))) if output.step_in().is_some() => {
                output.round.begin();
                output.finish_ndi();
                output.end_round();
                continue;
            }
            Some(Err(Wait::Step(_))) => None,
            Some(Err(Wait::NdiBack(_))) => {
                // The picture that was waiting may be painted now: a drawing of its own,
                // so that one the GPU is too slow with is drawn again, and the operator is
                // told of one that cannot be drawn, or that all is well again.
                output.round.begin();
                output.finish_ndi();
                output.end_round();
                if output.plays_video() && output.take_video_picture() {
                    output.draw_video();
                }
                continue;
            }
            Some(Err(Wait::Capture(_))) => {
                // With a video's (or web page's) newest picture, as the screens show it.
                output.take_video_picture();
                output.draw(false);
                continue;
            }
            Some(Err(Wait::Second { values_first, .. })) => {
                // Woken for that picture: it draws the time too (`pay_debts`).
                if values_first || output.draw_again_if_due() {
                    continue;
                }
                // A new picture of the video redraws what shows it, and the time on the
                // screens that keep it, once in each second.
                if output.take_video_picture() {
                    output.draw_video();
                    continue;
                }
                // Otherwise the time changes only as a second begins (a video, or a web page
                // or video in a box, and a preview there is no room for yet, wake this far more
                // often than that).
                if output.clock_due() {
                    output.draw_clock();
                }
                continue;
            }
            Some(Err(Wait::Video(_))) => {
                if output.take_video_picture() {
                    output.draw_video();
                }
                continue;
            }
            Some(Err(Wait::Rest(_))) => continue,
        };
        let Some(first) = first else {
            // Drawing waits for the screen's next refresh, which paces the fade and the builds.
            let began = Instant::now();
            if output.fading.is_some() {
                output.step_fade();
                output.pace_steps(began);
            } else {
                output.take_video_picture();
                output.draw(false);
                output.pace_steps(began);
            }
            continue;
        };
        output.video_moved_at = Instant::now();
        // Take everything that has queued up, so a burst of changes costs one draw.
        let mut next = Some(first);
        let mut new_picture = false;
        let mut props_cleared = false;
        // Whether NDI receivers came or went, and whether that is all these messages say.
        let (mut receivers_changed, mut nothing_else) = (false, true);
        // Whether the live preview now looks at another screen, whether that or the NDI receivers
        // were asked about at all, and whether a window's X is to look different.
        let (mut preview_again, mut ndi_or_preview, mut close_changed) = (false, false, false);
        // Whether a window passed over has been given its next picture: it is shown what it
        // is owed, and nothing is drawn for that.
        let mut window_came = false;
        // Whether a screen's window was uncovered (see `Output::uncovered`), and whether a picture
        // or a font was read (see `Output::picture_read`).
        let (mut uncovered, mut picture_read) = (false, false);
        // Whether a capture input's new picture came.
        let mut input_picture = false;
        // Whether a picture asked for ahead is finished (see `OutputMsg::Painted`).
        let mut painted_came = false;
        // Whether the slide Next would put on an empty screen came: several that queued up while
        // the operator went through a list are one asking, for the last.
        let mut ahead_came = false;
        // Until when the frame is waited for that follows an overlay with another message, prop
        // or copyright line (see `SHOW_FOLLOWS`); none once it has come.
        let (mut show_came, mut show_by) = (false, None::<Instant>);
        while let Some(msg) = next {
            // The live preview's textures made again at another size (the operator's window
            // draws at another scale) ask for the preview alone, as another screen to look at
            // does.
            let preview_resized = match &msg {
                OutputMsg::PreviewTargets(targets) => {
                    !output.preview_targets.is_empty()
                        && preview_size_of(targets) != preview_size_of(&output.preview_targets)
                }
                _ => false,
            };
            nothing_else &= preview_resized
                || matches!(
                    msg,
                    OutputMsg::NdiReceivers
                        | OutputMsg::PreviewScreen(_)
                        | OutputMsg::CloseButton { .. }
                        | OutputMsg::NextPictureCame
                        | OutputMsg::Painted
                        | OutputMsg::Uncovered
                        | OutputMsg::PictureRead
                        | OutputMsg::InputPicture
                        | OutputMsg::VideoOpening(_)
                        | OutputMsg::PaintAhead(_)
                        | OutputMsg::LiveValues(_)
                );
            ndi_or_preview |= matches!(msg, OutputMsg::NdiReceivers | OutputMsg::PreviewScreen(_));
            match msg {
                OutputMsg::Show(frame) => {
                    (show_came, show_by) = (true, None);
                    new_picture |= output.told_show(frame);
                }
                OutputMsg::AddSurface { id, name, adapter, surface, window, on, format, w, h } => {
                    let setting_up = Instant::now();
                    output.adapter = Some(adapter);
                    // A window that opens says several sizes one after another, and each set-up holds
                    // every screen: it is set up once, at the newest.
                    let size = rx.later_size(id).unwrap_or((w, h));
                    output.add_surface(id, name, surface, (window, on), format, size);
                    output.held.since(Part::Setup, For::Window(id), setting_up);
                }
                #[cfg(target_os = "linux")]
                OutputMsg::AddPlanes { id, name, screen } => output.add_planes(id, name, *screen),
                OutputMsg::PreviewTargets(targets) => {
                    // What the preview showed, and any fade under way in it, were the old size's.
                    if preview_resized {
                        output.preview_fade = None;
                        output.preview_shown = None;
                        preview_again = true;
                    }
                    output.preview_targets = targets;
                }
                OutputMsg::Resized(id, w, h) => {
                    let setting_up = Instant::now();
                    if rx.later_size(id).is_none() {
                        output.resize(id, w, h);
                    }
                    output.held.since(Part::Setup, For::Window(id), setting_up);
                }
                OutputMsg::Redraw => {}
                OutputMsg::Uncovered => uncovered = true,
                OutputMsg::PictureRead => picture_read = true,
                OutputMsg::InputPicture => {
                    INPUT_PICTURE_SAID.store(false, std::sync::atomic::Ordering::Release);
                    input_picture = true;
                }
                OutputMsg::VideoOpening(opening) => {
                    output.video_opening = opening;
                    if opening && output.painter.paints_on_worker() {
                        output.paint_next_ahead();
                    }
                }
                OutputMsg::PaintAhead(ahead) => (output.ahead, ahead_came) = (ahead, true),
                OutputMsg::SetNdi { id, name, rate } => output.set_ndi(id, name, rate),
                OutputMsg::NdiSilent(silent) => {
                    output.ndi_silent = silent;
                    output.set_ndi_sound();
                }
                OutputMsg::NdiReceivers => receivers_changed = true,
                OutputMsg::SetDeckLink { id, wanted } => output.set_decklink(id, wanted),
                OutputMsg::RemoveSurface(id) => {
                    let letting_go = Instant::now();
                    output.targets.retain(|target| target.id != id);
                    output.held.since(Part::Setup, For::Window(id), letting_go);
                }
                OutputMsg::Announcement(announcement) => new_picture |= output.told_announcement(announcement),
                OutputMsg::LiveValues(shown) => output.next_live_values = Some(shown),
                OutputMsg::Overlay(mut overlay) => {
                    if output.taken_off.leave_off_overlay(&mut overlay) {
                        crate::applog::event("output", LEFT_OFF);
                    }
                    props_cleared |= overlay.clears_props_from(&output.overlay);
                    overlay.live_values = output.overlay.live_values.clone();
                    if !show_came && show_by.is_none() && overlay_brings_show(&output.overlay, &overlay) {
                        show_by = Some(Instant::now() + SHOW_FOLLOWS);
                    }
                    output.overlay = overlay;
                }
                OutputMsg::Looks(looks) => {
                    output.looks = looks;
                    output.settle_parts();
                }
                OutputMsg::Placings(placings) => {
                    // An NDI picture of another size is not one to fade from.
                    if placings.parts != output.placings.parts {
                        output.ndi_shown.clear();
                        output.ndi_fades.clear();
                    }
                    output.placings = placings;
                    output.settle_parts();
                }
                OutputMsg::Backdrop(backdrop) => {
                    let same = match (&output.backdrop, &backdrop) {
                        (Some(was), Some(now)) => was.same_as(now),
                        (None, None) => true,
                        _ => false,
                    };
                    // What each screen last sent is forgotten, so the change goes out at once.
                    if !same {
                        output.backdrop = backdrop;
                        for target in &mut output.targets {
                            target.shown = None;
                        }
                        output.ndi_shown.clear();
                    }
                }
                OutputMsg::Waiting(waiting) => {
                    let same = match (&output.waiting, &waiting) {
                        (Some(was), Some(now)) => was.words() == now.words(),
                        (None, None) => true,
                        _ => false,
                    };
                    if !same {
                        let corner = |waiting: &Option<Arc<sp_render::Waiting>>| {
                            waiting.as_ref().is_some_and(|waiting| waiting.has_corner())
                        };
                        let in_corner = corner(&output.waiting) || corner(&waiting);
                        output.waiting = waiting;
                        // What each window last showed is forgotten, so the change (a new code)
                        // goes out at once; but only while the waiting screen is what they
                        // show, or its corner card is or was over what they show. With a slide
                        // up and no corner card, the new one is drawn when the screens are
                        // cleared. NDI and DeckLink never show it, so what they were sent
                        // stands.
                        if output.shows_nothing() || in_corner {
                            for target in &mut output.targets {
                                target.shown = None;
                            }
                        }
                    }
                }
                OutputMsg::Themes(themes) => {
                    // A screen's own theme given another look for the end of a song's mark
                    // while a marked slide is up: the mark dissolves there too, as on the
                    // screens that follow the slide's theme.
                    let mark_looks_new = output.frame.end_mark.is_some()
                        && output.frame.slide.is_some()
                        && own_end_look_changed(&output.themes, &themes);
                    output.themes = themes;
                    if mark_looks_new {
                        output.new_tries();
                        output.look = words_look();
                        new_picture = true;
                    }
                }
                OutputMsg::Stage { screens, on } => {
                    output.stage = screens;
                    output.stage_on = on;
                }
                OutputMsg::WallTest(screens) => {
                    if output.wall_test.is_empty() {
                        output.wall_since = Instant::now();
                    }
                    output.wall_test = screens;
                    output.wall_scenes.clear();
                    output.set_fading(None);
                    for target in &mut output.targets {
                        target.fade = None;
                        target.shown = None;
                    }
                    output.ndi_fades.clear();
                    output.ndi_shown.clear();
                }
                OutputMsg::Identify(names) => {
                    output.identify = names
                        .into_iter()
                        .map(|(id, name, color)| {
                            (id, Arc::new(crate::messages::slide(&name, crate::messages::Look::Centre)), color)
                        })
                        .collect();
                    output.identify_since = Instant::now();
                    // Names appear and go at once, whatever was fading.
                    output.set_fading(None);
                    for target in &mut output.targets {
                        target.fade = None;
                        target.shown = None;
                    }
                    output.ndi_fades.clear();
                    output.ndi_shown.clear();
                }
                OutputMsg::Dark(dark) => {
                    // What each screen last sent is forgotten, so the change goes out at once.
                    if output.dark != dark {
                        output.dark = dark;
                        for target in &mut output.targets {
                            target.shown = None;
                        }
                        output.ndi_shown.clear();
                    }
                }
                OutputMsg::PreviewScreen(screen) => {
                    // A stage screen asked for again: the window shows the preview again (it
                    // was in the Edit view, minimised or covered), and that screen's picture,
                    // not drawn meanwhile, is drawn now.
                    let again = screen.is_some_and(|id| output.is_stage(id));
                    if output.preview_screen != screen || again {
                        // What the screen looked at before owed is nobody's now.
                        output.preview_debts = [Debt::default(); 2];
                        output.preview_screen = screen;
                        preview_again = true;
                    }
                }
                OutputMsg::CloseButton { id, drawn } => {
                    if let Some(target) = output.targets.iter_mut().find(|target| target.id == id) {
                        target.close = drawn;
                        target.close_tries = 0;
                        close_changed = true;
                    }
                }
                OutputMsg::NextPictureCame => window_came = true,
                OutputMsg::Painted => {
                    painted_came = true;
                    if trace_values() {
                        let painted = output.painter.worker_paints().1;
                        crate::applog::event("output", &format!("The slide painter has painted {painted} pictures"));
                    }
                }
                // What came with it is taken in, and drawn with the next device.
                OutputMsg::DeviceLost(_) => {
                    rx.kept.borrow_mut().push_front(msg);
                    return Err(Served::DeviceLost);
                }
                OutputMsg::NewDevice(_) => {}
                OutputMsg::Shutdown => {
                    output.panic_aid(PanicPlace::Shutdown);
                    output.stop_ndi();
                    return Err(Served::Closing);
                }
            }
            next = rx.try_recv().ok();
            if next.is_none()
                && let Some(left) = show_by.and_then(|by| by.checked_duration_since(Instant::now()))
            {
                next = rx.recv_timeout(left).ok();
            }
        }
        // (Screens, their looks or the outputs may have changed whether the announcement's
        // video stands in for the one behind.)
        new_picture |= output.stand_in_again();
        // The Screens window says how many are watching each source: it looks again.
        if receivers_changed && let Some(wake) = &output.waker {
            let waking = Instant::now();
            wake();
            output.held.since(Part::Wake, For::Nothing, waking);
        }
        if nothing_else && preview_again {
            // Only the preview is drawn, at once, for the screen it now looks at.
            let frame = output.frame.clone();
            output.preview_fade = None;
            output.preview_shown = None;
            let ask = PreviewAsk { new_picture: true, new_slide: false, audience: true, stage: true, for_time: true };
            output.draw_live_preview(&frame, ask, true);
        }
        if nothing_else {
            // Only the NDI pictures are drawn, and only if the change of count asks for it.
            // Drawing the windows too would cut short a fade under way in them, for something
            // the audience in the room has no part in.
            let owed = output.ndi_debt.owes() || output.ndi_lost.owed();
            if ndi_or_preview && ndi_count_needs_drawing(&output.ndi_seen(), &output.ndi_drawn_for, owed) {
                output.draw_ndi();
            }
            // (A picture read with no fade under way has every screen drawn whole, which an
            // uncovered window then needs no more.)
            let whole = picture_read && output.fading.is_none();
            if picture_read {
                output.picture_read();
            }
            if uncovered && !whole {
                output.uncovered();
            }
            // A capture input's picture is drawn as a look at a playing video draws one, and
            // only where the thread would otherwise wait for that look: a fade, a build or
            // pictures on their way back from the GPU take the newest picture themselves.
            if input_picture && output.waits_for_video_looks() && output.take_video_picture() {
                output.draw_video();
            }
            // A drawing put off until its pictures were painted is made, if they all are now.
            if painted_came {
                output.draw_owed();
            }
        } else {
            if props_cleared {
                // The old scenes and fade textures include the prop's resolved timer text.
                // Replace them in a whole drawing, even if a Show in this batch asked to fade.
                output.look = sp_model::Transition::of(sp_model::TransitionKind::Cut);
                output.new_tries();
                new_picture = true;
            }
            output.take_capture_pictures();
            output.draw(new_picture);
        }
        // A last slide drawn without the end of a song's mark (or one of its two), in whichever
        // drawing above found it (the windows', the Program preview's alone, the NDI pictures'
        // alone): said once, of that slide, with why. The renderer's note names the slide, and
        // is withdrawn if the slide is then drawn with every mark.
        if let Some((slide, why)) = sp_render::take_end_mark_left_out()
            && output.end_mark_left_out != Some(slide)
        {
            crate::applog::event("screens", end_mark_left_out_words(why));
            output.end_mark_left_out = Some(slide);
        }
        // A window whose X is to look different, and wasn't drawn just now, is shown again;
        // so is one that was passed over, now that its next picture has come.
        if close_changed || window_came {
            output.show_windows_again();
        }
        if nothing_else {
            output.draw_live_value_changes();
        }
        if ahead_came && output.painter.paints_on_worker() {
            output.paint_next_ahead();
        }
    }
}

/// How visible a live source played as a video is (on a display's plane), as a source the
/// screens paint is (`sp_render::ndi_visibility`): whole while it sends and for two seconds
/// after, then fading out. Whole for one the renderer has heard nothing of.
fn live_visible(source: &str) -> f32 {
    match sp_render::ndi_activity([&source.to_owned()]).first() {
        Some(&(revision, visible)) if revision != 0 => visible,
        _ => 1.0,
    }
}

#[derive(Default)]
struct NdiPictures {
    seen: Vec<(u64, f32)>,
    moved: Vec<String>,
    /// The Media layer's new picture, from a source that says when its pictures are taken (a
    /// camera or a capture card on this computer): which picture it is, and when it was taken.
    /// With when this thread found it. Taken once the screens have shown it
    /// (`Output::note_input_delay`).
    taken: Option<(u64, Instant, Instant)>,
    /// The last picture whose way to the screens was timed.
    timed: u64,
    /// How visible the live source played as a video on a display's plane is, in 64ths
    /// (`Frames::live_source`): a change draws again, as for a source painted, so its last
    /// picture fades out when it stops sending.
    live_visible: Option<u8>,
}

/// How often the log says how long a capture input's pictures take to reach the screens.
const DELAY_EVERY: Duration = Duration::from_secs(10);

/// How long the pictures of the video input on the Media layer took from being taken (as the
/// device's driver stamps them; else from reaching this program) to being handed to the
/// screens' windows, for the log: the delay a camera's picture has through this program.
#[derive(Debug, Default)]
struct InputDelay {
    source: String,
    pictures: u32,
    sum: Duration,
    least: Option<Duration>,
    most: Duration,
    /// Of that, the time until the screens' thread found each picture (preparation on the
    /// receiver and the wait for the thread's next look).
    found_sum: Duration,
    said: Option<Instant>,
}

impl InputDelay {
    /// Notes one picture's time. The line for the log, each [`DELAY_EVERY`] and when another
    /// source takes the layer; the count starts again after it.
    fn add(&mut self, source: &str, (found, took): (Duration, Duration), now: Instant) -> Option<String> {
        let mut line = None;
        if self.source != source {
            line = self.words();
            *self = InputDelay { source: source.to_owned(), said: Some(now), ..InputDelay::default() };
        }
        self.pictures += 1;
        self.sum += took;
        self.found_sum += found;
        self.least = Some(self.least.map_or(took, |least| least.min(took)));
        self.most = self.most.max(took);
        let said = *self.said.get_or_insert(now);
        if line.is_none() && now.saturating_duration_since(said) >= DELAY_EVERY {
            line = self.words();
            *self = InputDelay { source: source.to_owned(), said: Some(now), ..InputDelay::default() };
        }
        line
    }

    /// "“USB Capture HDMI”: taken to on the screens 14.2 ms (least 9.1, most 27.8; found by the
    /// screens' thread after 6.0), 600 pictures".
    fn words(&self) -> Option<String> {
        let least = self.least?;
        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        Some(format!(
            "\u{201c}{}\u{201d}: taken to on the screens {:.1} ms (least {:.1}, most {:.1}; found by the screens\u{2019} \
             thread after {:.1}), {} pictures",
            sp_model::ndi_short_name(&self.source),
            ms(self.sum) / f64::from(self.pictures),
            ms(least),
            ms(self.most),
            ms(self.found_sum) / f64::from(self.pictures),
            self.pictures
        ))
    }
}

impl NdiPictures {
    fn poll(&mut self, frame: &Frame) -> bool {
        self.moved.clear();
        self.taken = None;
        let live = frame
            .video
            .as_ref()
            .and_then(sp_video::Frames::live_source)
            .map(|source| (live_visible(&source).clamp(0.0, 1.0) * 64.0).round() as u8);
        let live_moved = std::mem::replace(&mut self.live_visible, live) != live && live.is_some();
        if frame.ndi.is_empty() && frame.ndi_media.is_none() {
            self.seen.clear();
            return live_moved;
        }
        let sources = frame.ndi.iter().chain(frame.ndi_media.iter());
        let seen = sp_render::ndi_activity(sources.clone());
        for (index, source) in sources.enumerate() {
            if self.seen.get(index) != seen.get(index) {
                self.moved.push(source.clone());
            }
        }
        self.seen = seen;
        if let Some(source) = frame.ndi_media.as_ref().filter(|source| self.changed(source))
            && let Some((picture, taken)) = sp_render::ndi_taken(source)
            && picture != self.timed
        {
            self.timed = picture;
            self.taken = Some((picture, taken, Instant::now()));
        }
        !self.moved.is_empty() || live_moved
    }

    fn changed(&self, source: &str) -> bool {
        self.moved.iter().any(|name| name == source)
    }
}

/// How each screen shows the slide: the screens the slide fills, whether audience or stage
/// ([`sp_model::Placing`]; one not named here shows it whole), and the screen "What the room
/// sees" is drawn as (`screens::room_screen`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placings {
    pub screens: Vec<(Uuid, sp_model::Placing)>,
    pub room: Option<Uuid>,
    /// The screens that use only a part of their display.
    pub parts: Vec<(Uuid, crate::screens::Part)>,
}

impl Placings {
    /// The screen whose shape a picture drawn for `id` has: itself, or for "What the room sees"
    /// (nil) the room's screen.
    fn drawn_as(&self, id: Uuid) -> Uuid {
        self.room.filter(|_| id.is_nil()).unwrap_or(id)
    }

    fn of(&self, id: Uuid) -> sp_model::Placing {
        self.screens.iter().find(|(have, _)| *have == id).map(|(_, placing)| *placing).unwrap_or_default()
    }
}

/// The look and state used to assemble a screen's drawing layers.
#[derive(Default)]
struct ScreenLayers {
    look: crate::screens::Look,
    see_through: bool,
    dark: bool,
    stage: bool,
    test_pattern: bool,
    /// The Backdrop, on a screen that shows it (`Output::screen_layers`).
    backdrop: Option<Backdrop>,
    /// The waiting screen, on an audience screen's own window in the room
    /// (`Output::screen_layers`).
    waiting: Option<Arc<sp_render::Waiting>>,
    /// A message, prop, copyright line or announcement is on the screens: the waiting screen is
    /// not shown whole, only its corner card, if it has one.
    over_shown: bool,
    /// How it shows the slide on its own shape.
    placement: sp_render::Placement,
}

impl ScreenLayers {
    fn ndi_media<'a>(&self, frame: &'a Frame) -> Option<&'a str> {
        frame.ndi_media.as_deref().filter(|_| {
            frame.enabled && self.look.media && !self.see_through && !self.dark && !self.stage && !self.test_pattern
        })
    }

    /// The Backdrop's picture, where this screen draws it: under everything, wherever the
    /// screen would show its own colour; never while the screens are switched off (black is
    /// black then) or a test pattern is up.
    fn backdrop_picture(&self, frame: &Frame) -> Option<(&Picture, sp_model::ImageFit)> {
        let shown = frame.enabled && !self.see_through && !self.dark && !self.stage && !self.test_pattern;
        self.backdrop.as_ref().filter(|_| shown).map(|backdrop| (&backdrop.picture, backdrop.fit))
    }

    /// The waiting screen, where this screen draws it, and how: whole only while nothing at all
    /// is on the screens (what `nothing_on` says of `frame`, and nothing in what this screen
    /// draws of it); never while the screens are switched off, on a see-through or stage screen,
    /// or under a test pattern. A slide, a video or anything else put on takes its place, and it
    /// is back when the screens are cleared. While a phone may join over what the screens show
    /// (`sp_render::Waiting::has_corner`), a screen showing something has its corner card
    /// instead, over everything.
    fn waiting_screen(&self, frame: &Frame, content: &Content) -> Option<sp_render::WaitingShown<'_>> {
        let (media, slide, overlay, _, announcement) = content;
        let waiting = self.waiting.as_deref()?;
        if !frame.enabled || self.see_through || self.dark || self.stage || self.test_pattern {
            return None;
        }
        let bare = !self.over_shown
            && frame_bare(frame)
            && media.is_none()
            && slide.is_none()
            && overlay.is_none()
            && announcement.is_none();
        if bare {
            Some(sp_render::WaitingShown::Whole(waiting))
        } else {
            waiting.has_corner().then_some(sp_render::WaitingShown::Corner(waiting))
        }
    }

    fn layers<'a>(&'a self, frame: &'a Frame, content: &'a Content, time: f32) -> Layers<'a> {
        let (media, slide, overlay, _, announcement) = content;
        let backdrop = if self.see_through {
            Some(CLEAR)
        } else {
            (self.look.color != sp_model::Rgba::BLACK).then_some(self.look.color)
        };
        Layers {
            media_fit: frame.media_fit,
            media: media.as_ref(),
            slide: slide.as_deref(),
            overlay: overlay.as_deref(),
            time,
            backdrop,
            backdrop_picture: self.backdrop_picture(frame),
            mask: self.look.mask,
            ndi_media: self.ndi_media(frame),
            announcement: announcement.as_ref().map(|shown| (&*shown.slide, &*shown.theme)),
            waiting: self.waiting_screen(frame, content),
            placement: self.placement,
        }
    }
}

/// Which videos are playing, for [`changes_with_video`].
#[derive(Clone, Copy)]
struct Playing {
    /// One plays behind the words.
    behind: bool,
    /// One plays in a box on the slide, its layout or a stage layout.
    in_boxes: bool,
    /// One plays on the Announcements layer, which this screen shows.
    announced: bool,
}

/// Whether the boxes on a slide play something, by the names their pictures are shown under
/// (`Frame::slide_video`): a video always; a web page box's page (`sp_render::is_web_key`) only
/// with `pages`, as a page draws only when what it shows changes, not at a steady pace.
fn boxes_play<'a>(names: impl IntoIterator<Item = &'a str>, pages: bool) -> bool {
    names.into_iter().any(|name| pages || !sp_render::is_web_key(name))
}

/// Whether an audience screen with this look (see-through or not) shows a playing video.
fn changes_with_video(look: &crate::screens::Look, see_through: bool, playing: Playing) -> bool {
    // A see-through screen leaves out the media behind the words.
    (look.media && !see_through && playing.behind) || playing.in_boxes || (look.announcements && playing.announced)
}

/// Whether fades draw each slide once and then blend (see `Output::cache_sides`).
///
/// Testing aid, and the way back to the old drawing if a fade ever looks wrong:
/// SOFTPRESENTER_FADE_CACHE=0 (or `off`) draws both slides again at every step of a fade, as
/// the output did before; a file named `fade-cache-off` in the data folder does the same without
/// setting anything. Read once, as the screens' thread starts.
fn fade_cache_wanted() -> bool {
    if let Ok(asked) = std::env::var("SOFTPRESENTER_FADE_CACHE") {
        return !matches!(asked.trim().to_ascii_lowercase().as_str(), "0" | "off" | "no" | "false");
    }
    !crate::bible_store::data_dir().is_some_and(|folder| folder.join("fade-cache-off").exists())
}

/// Whether a picture alone behind a slide that stands still is shown without the renderer
/// (`Output::lay_media`). SOFTPRESENTER_MEDIA_PASS=0 (or `off`) has the renderer paint every
/// picture, as it always did: the way back, and to compare the two on one computer.
fn media_pass_wanted() -> bool {
    std::env::var("SOFTPRESENTER_MEDIA_PASS")
        .map_or(true, |asked| !matches!(asked.trim().to_ascii_lowercase().as_str(), "0" | "off" | "no" | "false"))
}

/// Whether the screens draw with this device in software, where they only cut (see
/// `Output::only_cuts`).
///
/// Testing aid: SOFTPRESENTER_FADE_IN_SOFTWARE=1 has them fade there too.
fn draws_in_software(device: &wgpu::Device) -> bool {
    let graphics = device.adapter_info();
    crate::surface_setup::software_graphics(&graphics.name, graphics.device_type)
        && crate::testing_aids::var("SOFTPRESENTER_FADE_IN_SOFTWARE").is_none_or(|asked| asked != "1")
}

/// How far in a fade is, from 0 to 1, eased so it starts and ends gently.
fn fade_amount(started: Instant, seconds: f32) -> f32 {
    fade_amount_in(started.elapsed(), Duration::ZERO, seconds)
}

/// How far in a fade that began `since` ago will be `ahead` from now: what a step that reaches
/// its display only then is worked out for (`Output::step_lands_in`).
fn fade_amount_in(since: Duration, ahead: Duration, seconds: f32) -> f32 {
    let t = ((since + ahead).as_secs_f32() / seconds.max(0.001)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Output {
    /// The running totals a pass's share of is told when it is held up.
    fn totals(&self) -> Totals {
        Totals {
            gpu_wait: self.painter.gpu_waited(),
            runs: self.painter.runs(),
            reruns: self.painter.reruns(),
            shared_locks: sp_render::lock_waits(),
            log: crate::applog::time_writing(),
            work: self.painter.work(),
            textures: sp_render::moving_textures_made().0,
            texture_making: sp_render::moving_textures_made().1,
            on_processor: self.painter.processor_paints().1,
        }
    }

    /// Ends the pass under way; one held up is written to the log, with where its time went and
    /// what the DeckLink and NDI threads were doing. One long enough to hold up an NDI picture
    /// is kept a while, and an NDI source's hitch is told with what this thread was doing then.
    fn end_pass(&mut self) {
        let now = Instant::now();
        if self.held.is_long(now) {
            let totals = self.totals();
            self.held.keep(now, totals);
        }
        self.tell_ndi_hitches(now);
        let Some(took) = self.held.end(now) else { return };
        let began_at = crate::when::time_of_day_ago(took);
        let mut line = self.held.words(took, &began_at, self.totals(), |what| self.step_for(what));
        for (_, output) in &self.decklink {
            let Some(tried) = output.last_try() else { continue };
            let state = match output.state() {
                sp_decklink::State::Starting => "starting",
                sp_decklink::State::Playing(_) => "playing",
                sp_decklink::State::Waiting(_) => "waiting for its device",
            };
            line.push_str(&format!(
                " DeckLink \"{}\": {state}; last tried {:.1} s before the end, for {:.1} ms ({}).",
                tried.device,
                now.saturating_duration_since(tried.began).as_secs_f64(),
                tried.took.as_secs_f64() * 1000.0,
                if tried.opened { "opened" } else { "not opened" },
            ));
        }
        for (_, ndi) in &self.ndi {
            let receivers = match ndi.receivers() {
                None => "receivers not known".to_owned(),
                Some(1) => "1 receiver".to_owned(),
                Some(count) => format!("{count} receivers"),
            };
            line.push_str(&format!(
                " NDI \"{}\": {receivers}, longest send lately {:.1} ms.",
                ndi.name(),
                ndi.longest_send().as_secs_f64() * 1000.0
            ));
        }
        crate::applog::event("output", &line);
        // Whether the graphics library took a block of GPU memory meanwhile, which holds every
        // thread that draws (see `output/gpu_memory.rs`). Not after a shorter pass a tester
        // asked to have written (SOFTPRESENTER_HELD_PASSES): the look takes the library's lock,
        // and would be made many times a minute.
        if took >= held::HELD {
            self.look_at_gpu_memory();
        }
    }

    /// Looks at the graphics library's blocks of GPU memory, and says in the log when they are
    /// seen for the first time or have changed since the last look (see `output/gpu_memory.rs`):
    /// when a video starts or stops and once a minute, to have the blocks from before, and after
    /// a pass that was held.
    fn look_at_gpu_memory(&mut self) {
        if let Some(line) = self.gpu_memory.look(&self.device, Instant::now()) {
            crate::applog::event("gpu", &line);
        }
    }

    /// Says in the log, for each NDI source that has had a hitch since this last looked (a new
    /// picture sent more than two pictures' times after the one before while pictures were
    /// moving, which somebody watching could see), what held it up: on the source's thread,
    /// and on this one then; as a problem when it stood still half a second or more, otherwise
    /// as an event. At most one line every few seconds for each source (see
    /// `NdiOutput::hitch_to_tell`); otherwise one atomic load per source.
    fn tell_ndi_hitches(&self, now: Instant) {
        for (_, ndi) in &self.ndi {
            let Some((hitch, more)) = ndi.hitch_to_tell(now) else { continue };
            let ms = |took: Duration| format!("{:.1} ms", took.as_secs_f64() * 1000.0);
            let more = match more {
                0 => String::new(),
                1 => " (1 more since the last such line)".to_owned(),
                more => format!(" ({more} more since the last such line)"),
            };
            let then = self
                .held
                .then(hitch.at.checked_sub(hitch.gap).unwrap_or(hitch.at), hitch.at, |what| self.step_for(what));
            // A freeze is a problem; a stutter shorter than that is an event
            // (`sp_ndi::TROUBLE_FROM`).
            let say = if hitch.trouble() { crate::applog::problem } else { crate::applog::event };
            say(
                "ndi",
                &format!(
                    "NDI \"{}\" stood still: {} between two new pictures, up to {}, while pictures were moving and \
                     somebody watched{more}. The picture was handed over {} after the one before was sent, waited {} \
                     for NDI's thread and took {} to send. On the screens' thread then: {then}",
                    ndi.name(),
                    ms(hitch.gap),
                    held::clock(hitch.at),
                    ms(hitch.handed_after),
                    ms(hitch.waited),
                    ms(hitch.took),
                ),
            );
        }
    }

    /// Waits for a message for at most `most`, as the end of one pass and the start of the
    /// next; a wait that went on well past `most` is noted for the minute, and so is how late
    /// each wait ended that no message ended.
    fn idle_for(&mut self, most: Duration, rx: &Inbox) -> Result<OutputMsg, RecvTimeoutError> {
        let most = self.live_values_in().map_or(most, |due| most.min(due));
        self.end_pass();
        self.fine_timer_for(Some(most));
        let asked = Instant::now();
        let got = rx.recv_timeout(most);
        let now = Instant::now();
        let waited = now.saturating_duration_since(asked);
        self.held.woke_late(waited.saturating_sub(most));
        if matches!(got, Err(RecvTimeoutError::Timeout)) {
            self.held.timed_out(most, waited);
        }
        self.held.begin(now, self.totals());
        got
    }

    /// Waits for the next message, however long it takes, as the end of one pass and the start
    /// of the next.
    fn rest(&mut self, rx: &Inbox) -> Result<OutputMsg, std::sync::mpsc::RecvError> {
        self.end_pass();
        self.fine_timer_for(None);
        let got = rx.recv();
        self.held.begin(Instant::now(), self.totals());
        got
    }

    /// On Windows, raises the system's timer for this program before a wait shorter than its
    /// tick and lets it go before any other (`wants_fine_timer`), so it is raised only while a
    /// video plays or NDI pictures are on their way back, never while the screens rest. Said
    /// in the log the first time, with where the timer stood. Nothing on other systems.
    fn fine_timer_for(&mut self, most: Option<Duration>) {
        if !cfg!(windows) {
            return;
        }
        if !wants_fine_timer(most) {
            self.fine_timer.lower();
        } else if !self.fine_timer.raised() {
            let before = if self.fine_timer_said { None } else { sp_winapi::timer_resolution() };
            let raised = self.fine_timer.raise();
            if !std::mem::replace(&mut self.fine_timer_said, true) {
                crate::applog::event("output", &fine_timer_words(raised, before));
            }
        }
    }

    /// What a step was for, in words for the log.
    fn step_for(&self, what: For) -> String {
        let screen = |id: Uuid| -> String {
            if let Some(target) = self.targets.iter().find(|target| target.id == id) {
                return format!("\"{}\"", target.name);
            }
            if let Some((_, ndi)) = self.ndi.iter().find(|(have, _)| *have == id) {
                return format!("\"{}\" (NDI)", ndi.name());
            }
            if let Some(tried) = self.decklink.iter().find(|(have, _)| *have == id).and_then(|(_, out)| out.last_try())
            {
                return format!("\"{}\" (DeckLink)", tried.device);
            }
            "a screen".to_owned()
        };
        match what {
            For::Nothing => String::new(),
            For::Window(id) => format!("the window of {}", screen(id)),
            For::Ndi(id) => format!("the NDI and DeckLink picture of {}", screen(id)),
            For::Screen(id) => format!("what {} shows", screen(id)),
            For::Preview => "the operator's preview".to_owned(),
        }
    }

    fn add_surface(
        &mut self,
        id: Uuid,
        name: String,
        surface: wgpu::Surface<'static>,
        (window, on): (std::sync::Weak<winit::window::Window>, OnDisplay),
        format: wgpu::TextureFormat,
        (w, h): (u32, u32),
    ) {
        // (See `surface_setup::present_mode` for the one a Wayland window is given.)
        let offered = self.adapter.as_ref().map(|adapter| surface.get_capabilities(adapter).present_modes);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: w.max(1),
            height: h.max(1),
            present_mode: crate::surface_setup::present_mode(offered.as_deref().unwrap_or_default()),
            color_space: wgpu::SurfaceColorSpace::Auto,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
        };
        if let Some(offered) = &offered {
            use crate::reports::drawing;
            drawing::present_mode(drawing::Whose::Screen, config.present_mode, offered);
        }
        // (In turn with the operator's window's first picture: see `first_picture`.)
        let configured = crate::first_picture::set_up(true, || {
            slow_set_up();
            configure(&self.device, &surface, &config)
        });
        // Testing aid: SOFTPRESENTER_SLOW_PRESENT (see `slow_present`).
        let slow = crate::testing_aids::var("SOFTPRESENTER_SLOW_PRESENT").and_then(|asked| slow_present(&asked, &name));
        if let Some(slow) = slow {
            crate::applog::event(
                "output",
                &format!(
                    "Testing aid: every picture the window of \"{name}\" asks for comes {} ms late.",
                    slow.as_millis()
                ),
            );
        }
        // The window's thread says when a picture the screens' thread stopped waiting for has
        // come; it only passes the word on.
        let tell = self.from_ndi.clone();
        let came = move || {
            let _ = tell.send(OutputMsg::NextPictureCame);
        };
        // A surface that doesn't wait for its display is paced by its window's thread, to the
        // refresh of the display the window is on, asked as it goes: a Wayland desktop says
        // which display that is only once the window is up. The testing aid
        // SOFTPRESENTER_SCREEN_PACE=1 paces any other too. There the operator's window's thread
        // says which display it is: on a Mac, asked of the window here, the answer would wait for
        // that thread.
        let mailbox = config.present_mode == wgpu::PresentMode::Mailbox;
        let asked = crate::testing_aids::var("SOFTPRESENTER_SCREEN_PACE");
        let here = next_picture::paced_here(config.present_mode, asked.as_deref());
        let refresh = here.then_some(move || {
            let display = if mailbox { window.upgrade()?.current_monitor() } else { on.now() };
            display?.refresh_rate_millihertz()
        });
        let next = NextPicture::new(Arc::new(surface), slow, refresh, &name, came);
        let (blitter, close_mark) = self.window_tools(format);
        // A screen has one window: a new one takes the old one's place.
        self.targets.retain(|target| target.id != id);
        self.targets.push(Target {
            id,
            name,
            onto: Onto::Window(InWindow { next, blitter, close_mark }),
            pass: None,
            texture: target_texture(&self.device, config.width, config.height),
            config,
            part: None,
            shown: None,
            fade: None,
            code: CodeKept::default(),
            configured,
            trouble: crate::applog::Lasting::default(),
            debt: Debt::default(),
            passed_over: None,
            passed_over_said: false,
            pretend_panic: false,
            picture_in_hand: false,
            close: None,
            close_shown: None,
            close_tries: 0,
            // (A window set up while it is minimised says no size here, and a real one later.)
            minimised: w == 0 || h == 0,
        });
        self.settle_parts();
    }

    /// What copies a painted picture into a window of this format, and what draws its X: made
    /// with the first window of the format, and shared by the others.
    fn window_tools(
        &mut self,
        format: wgpu::TextureFormat,
    ) -> (Arc<wgpu::util::TextureBlitter>, Arc<sp_render::CloseMark>) {
        // What draws the X over the window's picture (see `close_button`): made with the first
        // window of each format, as it is set up, never as the X first shows (making it holds
        // the thread as long as setting a window up does).
        let close_mark = match self.close_marks.iter().find(|mark| mark.format() == format) {
            Some(mark) => mark.clone(),
            None => {
                let mark = Arc::new(sp_render::CloseMark::new(&self.device, format));
                self.close_marks.push(mark.clone());
                mark
            }
        };
        // Likewise what copies the painted picture into the window's: making it compiles a
        // shader and a pipeline, which takes longer on a PC's DirectX 12 or Vulkan than on a Mac
        // (a window's whole set-up held a PC's screens' thread 33 ms as it opened). A window of a
        // format seen before (the next display's, or a screen switched on again while others
        // show) uses the one made then.
        let blitter = match self.blitters.iter().find(|(made_for, _)| *made_for == format) {
            Some((_, blitter)) => blitter.clone(),
            None => {
                let blitter = Arc::new(wgpu::util::TextureBlitter::new(&self.device, format));
                self.blitters.push((format, blitter.clone()));
                blitter
            }
        };
        (blitter, close_mark)
    }

    /// Starts the screens over after a panic on their thread (see `run`), saying whether it
    /// could. A panic may have left anything the drawing writes to half done, so all of that is
    /// made anew, as when the thread first started: the painter and its shaders, the fonts
    /// laid out, every texture painted into, the fades and the pictures they run between, the
    /// slides kept over a video, the copies on their way back from the GPU for NDI and
    /// DeckLink, the video's texture, and what the log and the operator were last told. A fade
    /// under way is lost: the screens then show the picture it was going to, whole.
    ///
    /// Kept, because a panic here can't have broken them and making them again would show:
    /// - the graphics device and queue, which the operator's window shares (its preview's
    ///   textures and every window's surface belong to them, so this thread can't swap them
    ///   for others); one that is lost says so by itself (`set_device_lost_callback`);
    /// - each window's surface, with the thread that asks for its pictures and any picture it
    ///   is owed (`NextPicture`): the window goes on showing the picture it has until the next
    ///   is drawn. The surface is set up again before that (`configured` is false): a panic
    ///   with the window's next picture in hand lets that picture go without giving it back
    ///   to the window system, which then, on DirectX 12, hands the pictures out one behind,
    ///   so the window would show the slide before after every cut; setting the surface up
    ///   again puts that right, as it does a size set while the thread unwound;
    /// - the NDI sources and DeckLink outputs, which run on threads of their own: receivers and
    ///   switchers never see them go;
    /// - what is on screen and how each screen shows it (the frame, the layers over it, the
    ///   looks, themes and stage layouts, the screens switched off or naming themselves), all
    ///   of it plain values the window sent. With `take_off`, the slide, the media, the
    ///   announcement and the props are taken off instead (see `Restarts`).
    ///
    /// What the message in hand at the panic was doing is not done again: a window whose
    /// surface was being taken in is lost, and stays as it was until its screen is switched
    /// off and on; a slide being taken in is not on the screens.
    ///
    /// Everything that can fail is done before anything is moved over, so a panic in here
    /// leaves the windows and the sources where they were, for `hold` to keep.
    fn start_again(&mut self, take_off: bool, cuts_only: bool) -> bool {
        if self.panic_due(PanicPlace::SlowRestart) {
            crate::applog::event("output", "Testing aid: starting the screens over waits three seconds");
            std::thread::sleep(Duration::from_secs(3));
        }
        self.panic_aid(PanicPlace::Restart);
        let Some(painter) = screens_painter(&self.device, &self.queue) else { return false };
        let mut fresh = Output::new(
            self.device.clone(),
            self.queue.clone(),
            painter,
            self.frame.theme.clone(),
            self.from_ndi.clone(),
            (self.ndi_status.clone(), self.decklink_status.clone()),
            self.live_preview.clone(),
            self.waker.clone(),
        );
        fresh.cuts_only = cuts_only;
        fresh.software_said = self.software_said;
        // What is drawn for each window, made anew.
        let made: Vec<_> = self
            .targets
            .iter()
            .map(|window| {
                // (A screen on planes has no window's tools, and its texture is made when a
                // picture is first painted into it: `output/planes.rs`.)
                let in_window = matches!(window.onto, Onto::Window(_));
                let tools = in_window.then(|| fresh.window_tools(window.config.format));
                let (w, h) = if in_window { (window.wide(), window.high()) } else { (1, 1) };
                (tools, target_texture(&self.device, w, h))
            })
            .collect();
        // From here on nothing fails: values are only moved.
        //
        // A lock held as the thread unwound is marked poisoned, and would never be read again.
        self.ndi_status.clear_poison();
        self.decklink_status.clear_poison();
        // Should the panic have come between noting that the window is to be woken for a new
        // preview and waking it, it would never be woken again: the next picture wakes it.
        self.live_preview.wake_pending.store(false, std::sync::atomic::Ordering::Release);
        // The operator's preview's textures, and the adapter, are the window's.
        fresh.preview_targets = std::mem::take(&mut self.preview_targets);
        fresh.adapter = self.adapter.take();
        let mut kept = self.keep();
        if take_off {
            kept.take_off(&self.live_preview);
        }
        fresh.put_back(kept);
        // The windows: each surface as it is, with the thread that asks for its pictures.
        for (window, (tools, texture)) in std::mem::take(&mut self.targets).into_iter().zip(made) {
            let Target { id, name, onto, config, part, passed_over, passed_over_said, close, minimised, .. } = window;
            #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
            let mut onto = match (onto, tools) {
                (Onto::Window(InWindow { next, .. }), Some((blitter, close_mark))) => {
                    Onto::Window(InWindow { next, blitter, close_mark })
                }
                // A display's planes are kept as they are, showing what they show.
                (onto, _) => onto,
            };
            #[cfg(target_os = "linux")]
            if let Onto::Planes(planes) = &mut onto {
                planes.in_texture = false;
            }
            fresh.targets.push(Target {
                id,
                name,
                onto,
                pass: None,
                texture,
                config,
                part,
                shown: None,
                fade: None,
                code: CodeKept::default(),
                configured: false,
                trouble: crate::applog::Lasting::default(),
                debt: Debt::default(),
                passed_over,
                passed_over_said,
                pretend_panic: false,
                picture_in_hand: false,
                close,
                close_shown: None,
                close_tries: 0,
                minimised,
            });
        }
        // What the panic may have left half done goes, with whatever letting it go may do.
        let old = std::mem::replace(self, fresh);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || drop(old)));
        true
    }

    /// What the screens go on with, taken out of them (see [`Kept`]).
    fn keep(&mut self) -> Kept {
        self.put_line_back();
        Kept {
            // (None if building its picture is what ended the drawing: it is not tried again.)
            ahead: self.ahead.take(),
            bare: self.shows_nothing(),
            taken_off: std::mem::take(&mut self.taken_off),
            frame: self.frame.clone(),
            overlay: std::mem::take(&mut self.overlay),
            announcement: self.announcement.take(),
            next_live_values: self.next_live_values.take(),
            backdrop: self.backdrop.take(),
            waiting: self.waiting.take(),
            looks: std::mem::take(&mut self.looks),
            placings: std::mem::take(&mut self.placings),
            themes: std::mem::take(&mut self.themes),
            stage: std::mem::take(&mut self.stage),
            stage_on: self.stage_on,
            dark: std::mem::take(&mut self.dark),
            identify: std::mem::take(&mut self.identify),
            identify_since: self.identify_since,
            wall_test: std::mem::take(&mut self.wall_test),
            wall_since: self.wall_since,
            // The builds already played stay played.
            slide_on: self.slide_on,
            step_at: self.step_at,
            builds_done: self.builds_done,
            end_mark_left_out: self.end_mark_left_out,
            preview_screen: self.preview_screen,
            // The sources and outputs, with the sound they are handed.
            ndi: std::mem::take(&mut self.ndi),
            ndi_silent: std::mem::take(&mut self.ndi_silent),
            ndi_sound: std::mem::take(&mut self.ndi_sound),
            decklink: std::mem::take(&mut self.decklink),
            // Testing aids keep their counts and their clock: one that was to act once has acted.
            pretend_lost: self.pretend_lost.take(),
            pretend_never_back: self.pretend_never_back.take(),
            pretend_slow: self.pretend_slow.take(),
            pretend_busy: self.pretend_busy.take(),
            pretend_panic: std::mem::take(&mut self.pretend_panic),
            started: self.started,
        }
    }

    /// Puts what was kept into screens made anew.
    fn put_back(&mut self, kept: Kept) {
        let Kept {
            taken_off,
            ahead,
            frame,
            overlay,
            next_live_values,
            announcement,
            backdrop,
            waiting,
            bare: _,
            looks,
            placings,
            themes,
            stage,
            stage_on,
            dark,
            identify,
            identify_since,
            wall_test,
            wall_since,
            slide_on,
            step_at,
            builds_done,
            end_mark_left_out,
            preview_screen,
            ndi,
            ndi_silent,
            ndi_sound,
            decklink,
            pretend_lost,
            pretend_never_back,
            pretend_slow,
            pretend_busy,
            pretend_panic,
            started,
        } = kept;
        (self.taken_off, self.frame, self.overlay, self.ahead) = (taken_off, frame, overlay, ahead);
        (self.announcement, self.backdrop, self.waiting) = (announcement, backdrop, waiting);
        (self.next_live_values, self.pretend_busy) = (next_live_values, pretend_busy);
        (self.looks, self.themes, self.stage, self.stage_on) = (looks, themes, stage, stage_on);
        (self.dark, self.identify, self.identify_since) = (dark, identify, identify_since);
        (self.placings, self.wall_test, self.wall_since) = (placings, wall_test, wall_since);
        // (The displays shown on through their planes are here before what was kept is.)
        self.settle_parts();
        (self.slide_on, self.step_at, self.builds_done) = (slide_on, step_at, builds_done);
        self.end_mark_left_out = end_mark_left_out;
        self.preview_screen = preview_screen;
        (self.ndi, self.ndi_silent, self.ndi_sound, self.decklink) = (ndi, ndi_silent, ndi_sound, decklink);
        (self.pretend_lost, self.pretend_never_back) = (pretend_lost, pretend_never_back);
        (self.pretend_slow, self.pretend_panic, self.started) = (pretend_slow, pretend_panic, started);
        // A video behind the slide lends the picture it shows now once more: its texture was
        // this thread's, and a video that is paused or on its last picture gives no new one.
        if let Some(video) = &self.frame.video {
            video.lend_again();
        }
        let announcement = self.announcement.as_ref().and_then(|shown| shown.video.as_ref());
        for (_, frames) in self.frame.slide_video.iter().chain(announcement) {
            frames.lend_again();
        }
        self.started_again = true;
    }

    /// Lets go of everything made with a graphics device that is lost, and keeps the rest.
    fn park(mut self) -> Parked {
        // (See `start_again`: locks and a wake left half done by a drawing that met the loss.)
        self.ndi_status.clear_poison();
        self.decklink_status.clear_poison();
        self.live_preview.wake_pending.store(false, std::sync::atomic::Ordering::Release);
        #[cfg(target_os = "linux")]
        let planes = {
            let (planes, windows): (Vec<Target>, Vec<Target>) = std::mem::take(&mut self.targets)
                .into_iter()
                .partition(|target| matches!(target.onto, Onto::Planes(_)));
            self.targets = windows;
            let screen_of = |target: Target| match target.onto {
                Onto::Planes(planes) => Some((target.id, target.name, planes.into_screen())),
                _ => None,
            };
            planes.into_iter().filter_map(screen_of).collect()
        };
        let parked = Parked {
            #[cfg(target_os = "linux")]
            planes,
            kept: self.keep(),
            from_ndi: self.from_ndi.clone(),
            statuses: (self.ndi_status.clone(), self.decklink_status.clone()),
            live_preview: self.live_preview.clone(),
            waker: self.waker.clone(),
            cuts_only: self.cuts_only,
        };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sp_render::drawing(move || drop(self))));
        parked
    }

    /// Tells the window what was on screen has been taken off, and which of what it sent that
    /// was: it clears those layers on its side.
    fn say_taken_off(&self) {
        *self.live_preview.taken_off_what.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
            self.taken_off.clone();
        self.live_preview.taken_off.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        if let Some(wake) = &self.waker {
            wake();
        }
    }

    fn resize(&mut self, id: Uuid, w: u32, h: u32) {
        // (Of no use to a window with no size, which goes no further.)
        let part = self.part_of(id, (w, h));
        let Some(target) = self.targets.iter_mut().find(|target| target.id == id) else { return };
        // A minimised window reports zero; keep the last real size until it comes back.
        if w == 0 || h == 0 {
            // Said with its time, to set beside a pass held then: nothing is done for it here.
            crate::applog::event("output", &minimised_words(&target.name, (target.config.width, target.config.height)));
            target.minimised = true;
            return;
        }
        // It has a size again: what it was given meanwhile never reached it, and it is drawn, now
        // or once a fade under way has ended, whatever else this message has drawn.
        if std::mem::take(&mut target.minimised) {
            target.debt.owe(Why::Uncovered, Instant::now());
        }
        if w == target.config.width && h == target.config.height {
            return;
        }
        // (Only a window changes size: a display's planes are made for its mode.)
        let Some(InWindow { next, .. }) = target.onto.window() else {
            return;
        };
        target.config.width = w;
        target.config.height = h;
        target.part = part;
        // For a tester's log: the present modes the surface offers at its new size (another
        // display, say), and the one the window is given, as said when the window opened. For
        // each screen at most once a second, for a window being dragged larger, and not while
        // a picture asked for is still to come, when asking the surface anything may wait for
        // it (such a change of size is then not said).
        if !next.waiting()
            && let Some(adapter) = &self.adapter
        {
            let at = match self.present_modes_said.iter().position(|(screen, _)| *screen == id) {
                Some(at) => at,
                None => {
                    self.present_modes_said.push((id, crate::applog::Sparing::new(Duration::from_secs(1))));
                    self.present_modes_said.len() - 1
                }
            };
            if self.present_modes_said[at].1.told(Instant::now()).is_some() {
                let offered = next.surface().get_capabilities(adapter).present_modes;
                let given = target.config.present_mode;
                crate::reports::drawing::present_mode(crate::reports::drawing::Whose::Screen, given, &offered);
                let whose = format!("the window of \"{}\"", target.name);
                crate::applog::event("output", &crate::surface_setup::present_modes_words(&whose, &offered, (w, h)));
            }
        }
        // Not while a picture asked for is still to come: setting the surface up would wait for
        // it. It is set up before the next picture is shown, once that one has come.
        target.configured = !next.waiting()
            && crate::first_picture::set_up(false, || configure(&self.device, next.surface(), &target.config));
        target.texture = target_texture(&self.device, target.wide(), target.high());
        // Pictures built for the old size cannot be faded at the new one.
        target.shown = None;
        target.fade = None;
    }

    /// Starts, renames or stops a screen's NDI source, which sends `rate` pictures a second,
    /// and records how that went for the operator.
    fn set_ndi(&mut self, id: Uuid, name: Option<String>, rate: sp_ndi::Rate) {
        // Stop the old source first, so a renamed one does not appear twice.
        self.ndi.retain(|(have, _)| *have != id);
        self.ndi_sound.retain(|(have, _)| *have != id);
        // Starting never waits on NDI: the source starts on its own thread.
        let status = name.map(|name| {
            // Its thread says when its receivers come and go; it only passes the word on. It
            // says in the log each minute how its pictures went out.
            let tell = self.from_ndi.clone();
            let wake = move || {
                let _ = tell.send(OutputMsg::NdiReceivers);
            };
            let log: sp_ndi::Log = Arc::new(|line: &str, problem: bool| {
                // The sender must keep its next turn even when the log file is busy.
                crate::applog::never_wait_on_this_thread();
                if problem {
                    crate::applog::problem("ndi", line);
                } else {
                    crate::applog::event("ndi", line);
                }
            });
            let started = NdiOutput::start_with_wake(&name, rate, wake, log);
            match started {
                Ok(ndi) => {
                    let entry = NdiEntry::Started(ndi.name().to_owned(), rate, ndi.watch());
                    self.ndi.push((id, ndi));
                    self.sent_added_at = Some(Instant::now());
                    entry
                }
                Err(reason) => NdiEntry::Refused(reason),
            }
        });
        self.set_ndi_sound();
        if self.ndi.is_empty() && self.decklink.is_empty() {
            self.forget_readbacks();
        }
        self.ndi_drawn_for.retain(|(have, _)| *have != id);
        // A new source gets the picture on screen now.
        if !self.ndi.is_empty() {
            let frame = self.frame.clone();
            self.send_ndi(&frame, NdiChange::Nothing);
        }
        let locking = Instant::now();
        if let Ok(mut shared) = self.ndi_status.lock() {
            shared.retain(|(have, _)| *have != id);
            shared.extend(status.map(|status| (id, status)));
        }
        self.held.since(Part::Locks, For::Nothing, locking);
    }

    /// Hands the app's sound to every NDI source but those switched silent, and stops handing
    /// it to those. Never waits: the sound goes from the mix's own thread (`sp_video::sound`).
    fn set_ndi_sound(&mut self) {
        let silent = &self.ndi_silent;
        self.ndi_sound.retain(|(id, _)| !silent.contains(id));
        for (id, ndi) in &self.ndi {
            if !silent.contains(id) && !self.ndi_sound.iter().any(|(have, _)| have == id) {
                let listener = NdiSound { to: ndi.sound(), name: ndi.name().to_owned(), heard: Default::default() };
                self.ndi_sound.push((*id, sp_video::sound::listen(listener)));
            }
        }
    }

    /// Nothing is read back for NDI or DeckLink any more: whatever such picture could not be
    /// drawn is no longer owed.
    fn forget_readbacks(&mut self) {
        self.ndi_debt = Debt::default();
        self.ndi_trouble = crate::applog::Lasting::default();
        self.ndi_target = None;
        self.ndi_black = [None, None];
        self.ndi_part = None;
        self.ndi_pending.clear();
        self.ndi_buffers.clear();
        self.ndi_dirty = None;
        self.ndi_live_values_owed.clear();
        self.ndi_put_off = false;
        self.ndi_lost = Lost::default();
        self.ndi_lost_trouble = crate::applog::Lasting::default();
    }

    /// What a screen shows now. Cheap copies: the picture, the slide and the theme are shared.
    fn content_for(&self, id: Uuid, frame: &Frame) -> Content {
        // Switched off, it shows what a screen of its kind shows while the kind is off.
        if self.dark.contains(&id) {
            let stage = self.stage.iter().find(|(have, _)| *have == id).map(|(_, layout)| layout);
            return switched_off(stage, &frame.theme);
        }
        if let Some((_, layout)) = self.stage.iter().find(|(have, _)| *have == id) {
            let words = self.stage_on.then(|| layout.templates.first()).flatten().map(|template| {
                let (now, next) =
                    crate::stage::at_step(frame.slide.as_deref(), frame.next.as_deref(), self.build_clock());
                Arc::new(crate::stage::slide(now.as_deref(), next.as_deref(), &self.overlay, &frame.about, template))
            });
            return (None, words, None, layout.clone(), None);
        }
        if let Some(pattern) = self.overlay.test_pattern {
            return (None, Some(Arc::new(pattern.slide())), None, self.identify_theme.clone(), None);
        }
        if !frame.enabled {
            return switched_off(None, &frame.theme);
        }
        // A screen's look can leave layers out, and its own theme lays the words out its way.
        let look = self.look_of(id);
        let theme = screen_theme(&self.themes, id, &frame.theme);
        let values = crate::links::Values {
            timers: &self.overlay.timers,
            live_values: Some(&self.overlay.live_values),
            clock: crate::clock::Reading::now(self.overlay.clock_12),
            title: frame.about.title.as_deref(),
            group: frame.about.group.as_deref(),
            next: frame.next.as_deref(),
            stage_message: self.overlay.stage_message.as_deref(),
            copyright: self.overlay.copyright.as_deref(),
        };
        // The slide, unless the look leaves it out (its layer, or VoxLive's captions); the
        // copyright line goes with its words.
        let slide_shown = slide_shown(&look, frame);
        let over = self.overlay.audience_layer(&look, &values, slide_shown, frame.words_hidden).map(Arc::new);
        // The announcement's video stands in for what is behind the slide (`told_show`): all
        // this screen shows under the props and the message is that video on the layer's
        // black, which is the video behind no slide, drawn with the layer's theme.
        if let Some(shown) = self.stands_in(frame) {
            // (A screen that began to go out over NDI or SDI while the video plays on the
            // displays' planes is painted with a picture of the video copied out of the
            // display's memory every so often, from its first picture on, until the video's
            // pixels come: `Output::copy_for_waiting_output`. Before one is copied, with the
            // layer's black: the picture there is of that video then is kept on the GPU, and
            // painting with it held the screens 1 s on a Raspberry Pi 4.)
            #[cfg(target_os = "linux")]
            let waits = self.output_waits_for_pixels() && self.is_sent_out(id) && !self.stood_in_since_added();
            #[cfg(not(target_os = "linux"))]
            let waits = false;
            let media = self.video_picture.clone().or_else(|| frame.media.clone()).filter(|_| !waits);
            return (media, None, over, shown.theme.clone(), None);
        }
        // The slide as far as its builds have got, with its linked text filled in; in the
        // version that is on, when this screen's theme has it for the slide's kind; without its
        // words while they are hidden; with the end of a song's mark when it is due. (A stage
        // screen never gets here: no mark, as no copyright line.)
        let slide = frame.slide.as_ref().filter(|_| slide_shown).map(|slide| {
            let clock = self.build_clock();
            drawn_slide(slide, &theme, frame.version, clock, &values, frame.words_hidden, frame.end_mark)
        });
        let media = self.video_picture.clone().or_else(|| frame.media.clone());
        let announcement = self
            .announcement
            .as_ref()
            .and_then(|shown| shown.for_screen_using(&look, &mut self.voxlive_free.borrow_mut()))
            .map(|shown| {
                filled_announcement(shown, values.timers, values.live_values, values.stage_message, values.clock)
            });
        (media.filter(|_| look.media), slide, over, theme, announcement)
    }

    /// The announcement whose video stands in for what is behind the slide in this frame
    /// (`told_show`), if one does: the frame's video is the layer's.
    fn stands_in(&self, frame: &Frame) -> Option<&Announcement> {
        let shown = self.announcement.as_ref().filter(|_| self.behind.is_some())?;
        let (_, video) = shown.video.as_ref()?;
        frame.video.as_ref().is_some_and(|behind| behind.same(video)).then_some(shown)
    }

    /// The video on the Announcements layer that stands in for what the frame holds behind its
    /// slide (`told_show`), if it may: the name its box shows it under, where its pictures come
    /// from, and how it fills the screen.
    fn standing_in(&self, frame: &Frame, stood: bool) -> Option<(String, sp_video::Frames, sp_model::ImageFit)> {
        #[cfg(target_os = "linux")]
        {
            let shown = self.announcement.as_ref()?;
            let (name, video) = shown.video.as_ref()?;
            let fit = crate::announcements::whole_media(&shown.slide, name)?;
            let on = |look: &crate::screens::Look| shown.shows_on(look);
            // (Whether this very video stands in now: the frame's video is it.)
            let standing = stood && self.frame.video.as_ref().is_some_and(|had| had.same(video));
            self.may_stand_in(frame, standing, &on).then(|| (name.clone(), video.clone(), fit))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (frame, stood);
            None
        }
    }

    fn screen_motion(&self) -> ScreenMotion<'_> {
        ScreenMotion {
            frame: &self.frame,
            dark: &self.dark,
            stage: &self.stage,
            stage_on: self.stage_on,
            test_pattern: self.overlay.test_pattern.is_some(),
            identify: &self.identify,
            looks: &self.looks,
            themes: &self.themes,
            has_video_picture: self.video_picture.is_some(),
            announcement: self.announcement.as_ref(),
            props: &self.overlay.props,
            targets: &self.targets,
            ndi_fades: &self.ndi_fades,
            held_still: &self.held_still,
            changed: None,
        }
    }

    /// As [`Output::screen_motion`], for the drawing under way: one made because new pictures
    /// came (`draw_video`) counts only what gave them, so a screen showing none of those keeps
    /// the picture it has.
    fn drawing_motion(&self) -> ScreenMotion<'_> {
        let changed =
            self.drawing_picture_changes.then_some(Changed { video: self.video_changed, ndi: &self.ndi_pictures });
        ScreenMotion { changed, ..self.screen_motion() }
    }

    /// How a screen lays out its layers: its look, and what leaves the NDI media out.
    fn screen_layers(&self, id: Uuid) -> ScreenLayers {
        let stage = self.is_stage(id);
        let kind = if stage { crate::screens::Kind::Stage } else { crate::screens::Kind::Audience };
        let shows = crate::screens::shows_backdrop(kind, &self.look_of(id)).is_ok();
        ScreenLayers {
            // (Not under an announcement's video that stands in for what is behind the slide:
            // the layer shows black beside a video fitted inside the screen.)
            backdrop: self.backdrop.clone().filter(|_| shows && self.behind.is_none()),
            waiting: self.waiting.clone().filter(|_| {
                let window = self.targets.iter().any(|target| target.id == id);
                let sent_out =
                    self.ndi.iter().any(|(have, _)| *have == id) || self.decklink.iter().any(|(have, _)| *have == id);
                waiting_goes_on(stage, window, sent_out, self.for_another)
            }),
            over_shown: !over_bare(self.announcement.as_ref(), &self.overlay),
            look: if stage { crate::screens::Look::default() } else { self.look_of(id) },
            see_through: self.see_through(id).is_some(),
            dark: self.dark.contains(&id),
            stage,
            test_pattern: self.overlay.test_pattern.is_some(),
            placement: self.placement_of(id),
        }
    }

    /// How a screen shows the slide on its own shape: whole, unless it is set to fill. The shape
    /// is its window's or display's; one sent over NDI or DeckLink is drawn at its own size.
    fn placement_of(&self, id: Uuid) -> sp_render::Placement {
        let id = self.placings.drawn_as(id);
        let placing = self.placings.of(id);
        if placing.is_whole() {
            return sp_render::Placement::default();
        }
        let window = self.targets.iter().find(|target| target.id == id).map(|target| (target.wide(), target.high()));
        let screen = window.or_else(|| self.part_of(id, NDI_SIZE).map(|[_, _, wide, high]| (wide, high)));
        sp_render::Placement { placing, screen }
    }

    /// The part of a screen of a size its picture goes into, when it uses only a part (a key
    /// follows its fill). `None` for the whole of it.
    fn part_of(&self, id: Uuid, size: (u32, u32)) -> Option<[u32; 4]> {
        let id = self.key_of(id).unwrap_or(id);
        let (_, part) = self.placings.parts.iter().find(|(have, _)| *have == id)?;
        Some(part.on(size)).filter(|part| *part != [0, 0, size.0, size.1])
    }

    /// Gives each window the part of it its picture goes into now, and a texture of that size
    /// where it has changed. (The window keeps the picture it shows until the next is drawn.)
    fn settle_parts(&mut self) {
        for index in 0..self.targets.len() {
            let target = &self.targets[index];
            let part = self.part_of(target.id, (target.config.width, target.config.height));
            if part == target.part {
                continue;
            }
            // (A screen on planes with no picture in its texture has one made as the next is
            // painted into it: `output/planes.rs`.)
            let in_texture = target.in_texture();
            let target = &mut self.targets[index];
            target.part = part;
            if in_texture {
                target.texture = target_texture(&self.device, target.wide(), target.high());
            }
            target.shown = None;
            target.fade = None;
        }
    }

    /// The size a screen's picture for NDI and DeckLink is painted at: theirs, or that of the
    /// part of it the screen uses.
    fn ndi_size(&self, of: Uuid) -> (u32, u32) {
        self.part_of(of, NDI_SIZE).map_or(NDI_SIZE, |[_, _, wide, high]| (wide, high))
    }

    /// The size a screen's picture is drawn at when it is made for something else to show, no
    /// larger than `most`: the screen's own shape where the slide fills it, else `most`.
    fn size_within(&self, id: Uuid, most: (u32, u32)) -> (u32, u32) {
        let (_, _, w, h) = self.placement_of(id).screen_area(most.0, most.1);
        ((w.round() as u32).max(1), (h.round() as u32).max(1))
    }

    /// How an audience screen shows the show: its own look, or every layer.
    fn look_of(&self, id: Uuid) -> crate::screens::Look {
        screen_look(&self.looks, id)
    }

    /// How a screen is see-through, if it is: an audience screen that asks to be, and is not a
    /// key (a key shows nothing of its own).
    fn see_through(&self, id: Uuid) -> Option<crate::screens::Alpha> {
        let look = self.look_of(id);
        look.see_through.filter(|_| look.key_of.is_none() && !self.is_stage(id))
    }

    /// The screen whose key this one shows, if it is a key (only an audience screen can be).
    fn key_of(&self, id: Uuid) -> Option<Uuid> {
        self.look_of(id).key_of.filter(|_| !self.is_stage(id))
    }

    /// The screen a key follows, when it can have a key: another audience screen that is not
    /// a key itself. (While the key is being identified it shows its own name instead.)
    fn fill_of(&self, key: Uuid) -> Option<Uuid> {
        let fill = self.key_of(key)?;
        // (So does one with the wall test picture on it.)
        let identified = self.identify.iter().any(|(have, ..)| *have == key) || self.tested(key).is_some();
        // A key switched off, or of a fill switched off, follows nothing: it is black.
        let dark = self.dark.contains(&key) || self.dark.contains(&fill);
        (fill != key && !self.is_stage(fill) && self.key_of(fill).is_none() && !identified && !dark).then_some(fill)
    }

    /// For a key in a window, the window of its fill, whose picture it is made from: a key goes
    /// out beside its fill only when both are in windows (or on displays), or both on NDI, so
    /// that the two always show the same picture (see `screens::key_trouble`). Any other key
    /// draws black, which keys nothing in.
    fn window_fill(&self, key: Uuid) -> Option<usize> {
        let fill = self.fill_of(key)?;
        self.targets.iter().position(|target| target.id == fill)
    }

    /// For a key on NDI or DeckLink, its fill's NDI source or DeckLink output, whose picture it
    /// is made from: both are given the same pictures read back from the GPU (see
    /// `window_fill`).
    fn ndi_fill(&self, key: Uuid) -> Option<Uuid> {
        let fill = self.fill_of(key)?;
        (self.ndi.iter().any(|(id, _)| *id == fill) || self.decklink.iter().any(|(id, _)| *id == fill)).then_some(fill)
    }

    /// Where the slide on screen is in its builds now.
    fn build_clock(&self) -> sp_model::BuildClock {
        clock_of(self.frame.build_step, self.slide_on, self.step_at, self.builds_done, Instant::now())
    }

    /// True while a build on the slide on screen is moving, or waiting to, so it is drawn again
    /// at each refresh; and when it has ended since the screens were last drawn whole, until they
    /// are once more. A build that ends in a jump (text a paragraph at a time, or one that takes
    /// no time) would else stay without its last step, when it ended just after that drawing.
    fn building(&self) -> bool {
        self.build_unfinished || self.build_moves()
    }

    /// Whether a build on the slide on screen moves at this moment, or waits to.
    fn build_moves(&self) -> bool {
        self.frame.enabled
            && self.frame.slide.as_ref().is_some_and(|slide| {
                let clock = self.build_clock();
                // During the transition, builds wait for it to end: keep drawing until they're done.
                clock.since_on.is_none() && slide.starts_by_itself() || slide.built(&self.frame.theme, clock).1
            })
    }

    /// Testing aid: `SOFTPRESENTER_TRACE_LIVE` also says in the log each time a screen's or the
    /// live preview's slide is laid out for a picture of a size.
    fn say_laid_out(&self, w: u32, h: u32) {
        if trace_values() {
            crate::applog::event("output", &format!("What a screen shows was laid out ({w} x {h})"));
        }
    }

    /// Builds what a screen shows now for a target of a size.
    fn scene_for(&mut self, id: Uuid, frame: &Frame, w: u32, h: u32) -> vello::Scene {
        self.say_laid_out(w, h);
        let building = self.held.scene_begins();
        let scene = self.build_scene_for(id, frame, w, h);
        self.held.scene_built(building, For::Screen(id));
        scene
    }

    fn build_scene_for(&mut self, id: Uuid, frame: &Frame, w: u32, h: u32) -> vello::Scene {
        // While screens are identified, each is marked over what it shows; one switched off
        // shows nothing.
        let identified = self
            .identify
            .iter()
            .find(|(have, ..)| *have == id && !self.dark.contains(&id))
            .map(|(_, name, color)| (name.clone(), *color));
        // A key shows nothing of its own: its picture is made from its fill's, where that is
        // painted (`present_keys_of`, `send_ndi`). One with no fill to follow is black, which
        // keys nothing in, so a switcher shows its camera untouched.
        let mut scene = match self.wall_test_for(id, w, h) {
            Some(test) => test,
            None if self.key_of(id).is_some() => black(w, h),
            None => self.show_for(id, frame, w, h),
        };
        // Its colour and border, then its name on top, clear of the colour.
        if let Some((name, color)) = identified {
            // (On the screen itself, where a preview shows it with black beside it.)
            let (x, y, ..) = self.placement_of(id).screen_area(w, h);
            let (w, h) = self.size_within(id, (w, h));
            let mut marks = vello::Scene::new();
            identify_marks(&mut marks, color, identify_strength(self.identify_since.elapsed().as_secs_f32()), w, h);
            marks.append(&sp_render::build_overlay(&mut self.fonts, &name, &self.identify_theme, w, h), None);
            let onto = (x != 0.0 || y != 0.0).then(|| vello::kurbo::Affine::translate((x, y)));
            scene.append(&marks, onto);
        }
        scene
    }

    /// The screen as it shows the wall test picture, if it does (not one switched off).
    fn tested(&self, id: Uuid) -> Option<&crate::wall_test::Tested> {
        self.wall_test.iter().find(|tested| tested.id == id && !self.dark.contains(&tested.of))
    }

    /// The wall test picture of a screen that shows it: drawn at the size the screen really
    /// has, and only then made smaller for a preview, keeping its shape.
    fn wall_test_for(&mut self, id: Uuid, w: u32, h: u32) -> Option<vello::Scene> {
        let tested = self.tested(id)?.clone();
        let target = self.targets.iter().find(|target| target.id == tested.of);
        let own = target.map_or_else(|| self.ndi_size(tested.of), |target| (target.wide(), target.high()));
        let whole = target.map_or(NDI_SIZE, |target| (target.config.width, target.config.height));
        if !self.wall_scenes.iter().any(|(have, size, _)| *have == tested.of && *size == own) {
            let size = |(w, h): (u32, u32)| format!("{w} \u{d7} {h}");
            // (Numbers and Hz alone, the same in every language: "1920 × 384 / 1920 × 1080, 60 Hz".)
            let part = if own == whole { String::new() } else { format!(" / {}", size(whole)) };
            let rate = if tested.rate.is_empty() { String::new() } else { format!(", {}", tested.rate) };
            let about = format!("{}{part}{rate}", size(own));
            let still = crate::wall_test::still(&mut self.fonts, &self.identify_theme, &tested.name, &about, own);
            self.wall_scenes.retain(|(have, ..)| *have != tested.of);
            self.wall_scenes.push((tested.of, own, still));
        }
        let still = &self.wall_scenes.iter().find(|(have, ..)| *have == tested.of)?.2;
        let mut picture = still.clone();
        crate::wall_test::bar(&mut picture, self.wall_since.elapsed().as_secs_f64(), own);
        if own == (w, h) {
            return Some(picture);
        }
        let scale = (f64::from(w) / f64::from(own.0)).min(f64::from(h) / f64::from(own.1));
        let (left, top) =
            ((f64::from(w) - f64::from(own.0) * scale) / 2.0, (f64::from(h) - f64::from(own.1) * scale) / 2.0);
        let mut scene = black(w, h);
        let place = vello::kurbo::Affine::translate((left, top)) * vello::kurbo::Affine::scale(scale);
        scene.append(&picture, Some(place));
        Some(scene)
    }

    /// The show as a screen shows it, for a target of a size: its layers, its theme, its
    /// colour and its covered edges; for a see-through screen, without what would cover the
    /// whole picture (see `see_through_content`), clear where nothing is drawn.
    fn show_for(&mut self, id: Uuid, frame: &Frame, w: u32, h: u32) -> vello::Scene {
        let see_through = self.see_through(id).is_some();
        let mask = if self.is_stage(id) { crate::screens::Look::default().mask } else { self.look_of(id).mask };
        let scene = self.show_with(id, frame, |fonts, layers, theme| build_layers(fonts, layers, theme, w, h).scene);
        // Covered with clear is not covered at all: a see-through screen's edges are cut away.
        if see_through { cut_covered_edges(scene, mask, self.placement_of(id), w, h) } else { scene }
    }

    /// Lays out what a screen shows now for a target of a size, as [`Output::show_for`] does, and
    /// has `build` make of it what it needs: the whole picture, or only a part of it.
    fn show_with<R>(&mut self, id: Uuid, frame: &Frame, build: impl FnOnce(&mut Fonts, &Layers, &Theme) -> R) -> R {
        let content = self.content_for(id, frame);
        let screen = self.screen_layers(id);
        let content = if screen.see_through {
            // (An announcement's video that stands in for what is behind the slide is the
            // layer's own picture, which a see-through screen shows: it stays.)
            let stands_in = self.stands_in(frame).is_some();
            let mut kept = std::mem::take(&mut self.plain_themes);
            let content = see_through_content(content, stands_in, |theme| plain_theme(&mut kept, theme));
            self.plain_themes = kept;
            content
        } else {
            content
        };
        // Scrolling text moves on from when the slide was fully on screen.
        let time = Instant::now().checked_duration_since(self.slide_on).map_or(0.0, |since| since.as_secs_f32());
        let layers = screen.layers(frame, &content, time);
        // What this picture holds of the room's code is noted for the screen's window, which
        // may keep the picture (`CodeKept`).
        if let Some(shown) = layers.waiting
            && let Some(target) = self.targets.iter_mut().find(|target| target.id == id)
        {
            target.code.built = target.code.built.with(CodeHeld::of(shown, target.wide(), target.high()));
        }
        let theme = &content.3;
        // A stage screen's screen pictures show those screens' own pictures of this moment.
        let pictures = self.screen_pictures(id, frame);
        let capture = self.lent_pictures();
        let fonts = &mut self.fonts;
        sp_render::with_capture_pictures(capture, || {
            sp_render::with_screen_pictures(pictures, || build(fonts, &layers, theme))
        })
    }

    /// The newest pictures of the cameras, capture cards and mirrored devices on the screens, as
    /// they are lent to whatever draws them, with how visible each may be at most.
    fn lent_pictures(&self) -> Vec<(String, Picture, f32)> {
        self.capture_pictures
            .iter()
            .filter_map(|(source, drawn)| {
                let picture = drawn.picture.clone()?;
                if !crate::ndi_in::is_airplay(source) {
                    return Some((source.clone(), picture, 1.0));
                }
                // Asked at every drawing: not every one looks for new pictures first, and the
                // screen of a device that has gone is not to show as another is let in. How far
                // it has faded is read before: should that happen from here on, while the scene
                // is being built, it is no more visible in it than it was.
                let visible = sp_render::ndi_visibility([source]).first().copied().unwrap_or(0.0);
                capture_frames::shows(source, drawn.device).then(|| (source.clone(), picture, visible))
            })
            .collect()
    }

    /// Whether the slide on a screen can be drawn once into a texture and laid over the video
    /// behind it by each of the video's pictures (see `steady_scene`): an ordinary audience
    /// screen with a video playing behind a slide that nothing else moves on.
    fn steady_wanted(&self, id: Uuid, frame: &Frame) -> bool {
        self.fade_cache && !self.too_slow() && self.fading.is_none() && self.steady_allowed(id, frame)
    }

    /// What `steady_wanted` asks of the screen and of what is shown, whatever the switch, the
    /// GPU and a fade say: a fade between two slides over the video asks the same
    /// (`sides_over_video`).
    fn steady_allowed(&self, id: Uuid, frame: &Frame) -> bool {
        self.video_picture.is_some() && self.steady_allowed_with_picture(id, frame)
    }

    /// [`Output::steady_allowed`], once the video has a picture.
    fn steady_allowed_with_picture(&self, id: Uuid, frame: &Frame) -> bool {
        frame.video.is_some() && self.steady_allowed_with_video(id, frame)
    }

    /// [`Output::steady_allowed_with_picture`], once the frame holds a video (one that is
    /// opening is not in it yet).
    fn steady_allowed_with_video(&self, id: Uuid, frame: &Frame) -> bool {
        frame.ndi_media.is_none() && self.slide_stands(id, frame) && self.video_under_clear(id, frame)
    }

    /// Whether nothing on a screen moves but what is behind its slide, on an ordinary audience
    /// screen that shows it.
    fn slide_stands(&self, id: Uuid, frame: &Frame) -> bool {
        frame.enabled
            && frame.slide_video.is_empty()
            && frame.ndi.is_empty()
            && (self.announced_video().is_none() || self.over_may_move(id))
            && self.overlay.test_pattern.is_none()
            && self.identify.is_empty()
            && self.tested(id).is_none()
            && !self.dark.contains(&id)
            && !self.is_stage(id)
            && self.key_of(id).is_none()
    }

    /// Whether the video in `frame` is shown under the slide of the screen `id` as far as the
    /// screen being see-through goes. A solid screen: yes. A see-through one leaves the media
    /// behind the words out, so only an announcement's video that stands in for it
    /// (`told_show`) is under its slide, and only on a display's planes with its colours sent
    /// multiplied by their alpha: the planes then show the video as it is decoded, under the
    /// slide painted on clear, and a key beside it white where the video is (`output/planes.rs`).
    fn video_under_clear(&self, id: Uuid, frame: &Frame) -> bool {
        under_clear(UnderClear {
            see_through: self.see_through(id),
            on_planes: self.on_planes(id),
            edges_covered: self.look_of(id).mask != [0.0; 4],
            stands_in: self.stands_in(frame).is_some(),
        })
    }

    /// Whether the slide a screen keeps over the playing video may hold a video of its own (one
    /// on the Announcements layer): on a display's planes, where slides are painted on a thread
    /// of their own. The video behind stays on its plane, and the slide kept over it is made
    /// again for each picture of the video above that is taken (`over_moved`), painted on that
    /// thread while the video behind goes on. Anywhere else such a screen is drawn whole.
    fn over_may_move(&self, id: Uuid) -> bool {
        self.on_planes(id) && self.painter.paints_on_worker()
    }

    /// Whether a screen is shown on a display's planes, not in a window.
    #[cfg(target_os = "linux")]
    fn on_planes(&self, id: Uuid) -> bool {
        self.targets.iter().any(|target| target.id == id && matches!(target.onto, Onto::Planes(_)))
    }

    #[cfg(not(target_os = "linux"))]
    fn on_planes(&self, _: Uuid) -> bool {
        false
    }

    /// What an audience screen shows while a video plays behind its slide and nothing else has
    /// changed since the last whole drawing (`draw_video` says so with `moving_only`): the slide
    /// above the video is drawn once into a texture (`Painter::cache_split`), and each picture of
    /// the video is that texture laid over the video's, instead of laying out and drawing the
    /// slide's words, outlines and shadows again. `None` when the screen must be drawn whole.
    ///
    /// Valid until the next whole drawing (which is made for anything that could change the
    /// slide: a new slide, a message, a build step, the time on a clock, a new size), when the
    /// textures are let go (`draw_now`).
    fn steady_scene(&mut self, id: Uuid, frame: &Frame, w: u32, h: u32) -> Option<vello::Scene> {
        if !self.steady_wanted(id, frame) {
            return None;
        }
        self.steady_kept(id, frame, w, h)
    }

    /// The same for a live input on the Media layer (an NDI source, a camera or capture card, a
    /// mirrored screen), in a window, and only where its picture can then be shown without the
    /// renderer (`lay_media`): the renderer gains nothing by a second picture to draw. `None` as
    /// well while the input's picture fades, out as it stops or back in.
    fn steady_input(&mut self, id: Uuid, frame: &Frame, w: u32, h: u32) -> Option<vello::Scene> {
        if self.too_slow() || self.fading.is_some() {
            return None;
        }
        let (picture, _) = self.input_alone(id, frame, w, h)?;
        self.steady_with(picture, id, frame, w, h)
    }

    /// The live input behind the slide of a screen, where it is all that moves there and its
    /// pictures can be shown without the renderer: its newest one, at full strength, and what the
    /// part below the slide is drawn from.
    fn input_alone(&mut self, id: Uuid, frame: &Frame, w: u32, h: u32) -> Option<(Picture, sp_render::UnderOf)> {
        let stands = self.media_pass.is_some()
            && self.fade_cache
            && frame.ndi_media.is_some()
            && frame.video.is_none()
            && self.slide_stands(id, frame)
            && self.see_through(id).is_none()
            && !self.on_planes(id);
        if !stands {
            return None;
        }
        let (picture, under) = self.show_with(id, frame, |_, layers, theme| {
            (sp_render::input_behind(layers), sp_render::under_of(layers, theme, w, h))
        });
        let picture = picture?;
        under.lone_media((picture.width(), picture.height()))?;
        Some((picture, under))
    }

    /// `steady_scene` for a screen and a moment it is wanted for.
    fn steady_kept(&mut self, id: Uuid, frame: &Frame, w: u32, h: u32) -> Option<vello::Scene> {
        self.steady_with(self.video_picture.clone()?, id, frame, w, h)
    }

    /// The slide a screen keeps over `picture`, the newest of what plays behind it.
    fn steady_with(&mut self, picture: Picture, id: Uuid, frame: &Frame, w: u32, h: u32) -> Option<vello::Scene> {
        let at = self.steady.iter().position(|steady| steady.id == id && steady.size == (w, h));
        // A video above the slide has a new picture: the slide kept is of its last one.
        let again = self.over_moved && at.is_some();
        if let Some(at) = at.filter(|_| again) {
            self.steady.swap_remove(at);
            if let Some(line) = self.over_made.add(Instant::now()) {
                crate::applog::event("output", &line);
            }
        }
        if let Some(at) = at.filter(|_| !again) {
            if !self.steady[at].video.same_as(&picture) {
                // The video was given another picture to draw (its texture was made again, or its
                // pictures are copies): the part below the slide is made again.
                let (under, of) = self.show_with(id, frame, |_, layers, theme| {
                    (sp_render::build_under(layers, theme, w, h), sp_render::under_of(layers, theme, w, h))
                });
                let entry = &mut self.steady[at];
                entry.side.set_under(under);
                entry.video = picture;
                entry.under = of;
            }
            return Some(self.steady[at].side.scene().clone());
        }
        let kept = self.split_with(picture, For::Screen(id), id, frame, w, h)?;
        let scene = kept.side.scene().clone();
        if !again {
            crate::applog::event(
                "output",
                &format!(
                    "The slide over the playing video is drawn once into a texture ({w} x {h}); each picture of the video is laid under it"
                ),
            );
        }
        self.steady.push(kept);
        Some(scene)
    }

    /// What a screen shows now in two parts: the slide drawn once on clear into a texture, to lie
    /// over the part below it (the playing video), which is drawn live. Only for a screen
    /// `steady_allowed` passes, whose whole picture is those two parts. `None` with no picture
    /// of the video yet, or when the GPU could not draw the slide into a texture.
    fn split_side(&mut self, what: For, id: Uuid, frame: &Frame, w: u32, h: u32) -> Option<Steady> {
        self.split_with(self.video_picture.clone()?, what, id, frame, w, h)
    }

    /// [`Output::split_side`], with `video` the picture that plays behind the slide.
    fn split_with(&mut self, video: Picture, what: For, id: Uuid, frame: &Frame, w: u32, h: u32) -> Option<Steady> {
        self.say_laid_out(w, h);
        let building = self.held.scene_begins();
        let (parts, under) = self.show_with(id, frame, |fonts, layers, theme| {
            (sp_render::build_layer_parts(fonts, layers, theme, w, h), sp_render::under_of(layers, theme, w, h))
        });
        self.held.scene_built(building, For::Screen(id));
        let sp_render::Parts { under: below, over, .. } = parts;
        let side =
            self.cache_with(what, |painter, device, queue| painter.cache_split(device, queue, below, &over, w, h))?;
        Some(Steady { id, size: (w, h), video, side, under, over })
    }

    /// Takes the slide a screen kept over the playing video until the whole drawing under way,
    /// for a fade to the next slide to start from.
    fn take_steady_before(&mut self, id: Uuid, w: u32, h: u32) -> Option<Steady> {
        let at = self.steady_before.iter().position(|steady| steady.id == id && steady.size == (w, h))?;
        Some(self.steady_before.swap_remove(at))
    }

    /// The two sides of a fade from one slide to the next over the same playing video: `from` is
    /// the slide shown until now, already in a texture above the video (`take_steady_before`, or
    /// the side a fade cut short was going to), and the new slide is drawn once into another.
    /// The video goes on moving under both: each step of the fade paints its newest picture and
    /// blends the two textures over it in one pass (`paint_over_video`), with nothing of either
    /// slide laid out or drawn again. Without this each step drew the new slide whole (and the
    /// live preview both), which on an Intel Mac, where the processor runs the renderer's early
    /// stages, held a Dissolve to about 22 pictures a second.
    ///
    /// `None` when the fade is drawn as before (`fades_over_video` says which are not), when
    /// the part below the two slides is not the same drawing (another backdrop or theme colour
    /// where the video leaves it showing), or when the GPU could not draw the new slide into a
    /// texture.
    ///
    /// What it holds on the GPU: for each place that fades (a window, the live preview, an NDI
    /// picture that is no window's), the new slide's texture, four bytes a pixel of the place,
    /// beside the old slide's, which was held already. The old one goes when the fade ends and
    /// the new one stays as the slide kept over the video, so at rest nothing more is held than
    /// before. Neither goes into the renderer's own texture of pictures during the fade.
    fn sides_over_video(
        &mut self,
        what: For,
        id: Uuid,
        frame: &Frame,
        from: Option<Steady>,
        before: Before<'_>,
        (w, h): (u32, u32),
    ) -> Option<OverVideo> {
        if frame.ndi_media.is_some() {
            return self.sides_over_input(what, id, frame, from, before, (w, h));
        }
        let from = from?;
        if !fades_over_video(self.over_video_road(id, frame, &from, w, h)) {
            return None;
        }
        // Asked before the new slide is laid out and painted, which would be for nothing.
        if from.under != self.show_with(id, frame, |_, layers, theme| sp_render::under_of(layers, theme, w, h)) {
            return None;
        }
        self.caching_fade = true;
        self.panic_aid(PanicPlace::FadeCache);
        let to = self.split_side(what, id, frame, w, h);
        self.caching_fade = false;
        Some(OverVideo { from: from.side, to: to?, kept_below: None })
    }

    /// The two sides of a fade to a slide over a live input (an NDI source, a camera, a mirrored
    /// screen), each painted once at most: every step lays the input's newest picture by one pass
    /// and blends the two over it by another. The fade starts from the slide `kept` over the same
    /// input, which then moves under both, or else from the whole picture shown `before` (an empty
    /// screen, a photo), which covers the input by its share. Without this both sides were painted
    /// at every step: a Dissolve to an input drew 18 pictures a second on an Intel Iris 5100.
    ///
    /// `None` when the fade is painted as before: a kind that is no plain sum of its two pictures,
    /// words that scroll or build, an input with no picture yet or not alone behind the slide
    /// (`input_alone`), and a picture before in which the input's own picture would stand still
    /// (a camera's shown before no slide was kept over it).
    fn sides_over_input(
        &mut self,
        what: For,
        id: Uuid,
        frame: &Frame,
        kept: Option<Steady>,
        before: Before<'_>,
        (w, h): (u32, u32),
    ) -> Option<OverVideo> {
        let plain = sp_render::blend_weights(self.look.kind, 0.5).is_some();
        if !plain || self.too_slow() || self.scrolling() || self.building() {
            return None;
        }
        let (picture, under) = self.input_alone(id, frame, w, h)?;
        let kept = kept.filter(|kept| kept.id == id && kept.size == (w, h) && kept.under == under);
        if kept.is_none() && sp_render::draws_picture(before.scene, &picture) {
            return None;
        }
        self.caching_fade = true;
        self.panic_aid(PanicPlace::FadeCache);
        let from = match kept {
            Some(kept) => Some(kept.side),
            None => self.cache_with(what, |painter, device, queue| before.cache(painter, device, queue, w, h)),
        };
        let to = from.is_some().then(|| self.split_with(picture, what, id, frame, w, h)).flatten();
        self.caching_fade = false;
        Some(OverVideo { from: from?, to: to?, kept_below: None })
    }

    /// The new picture of a fade: the slide kept over the video, as its texture shows it
    /// (`sides_over_video`), so that the slide is not laid out a second time for a picture
    /// nothing paints; else the screen's whole scene, `whole` where it is made already. Whole too
    /// for a screen a stage layout shows a picture of: that picture is mixed from the fade's two
    /// scenes (`Fade::mixed`), which should not each hold a texture as large as the screen.
    fn faded_to(
        &mut self,
        whole: Option<vello::Scene>,
        over: Option<&OverVideo>,
        (id, w, h): (Uuid, u32, u32),
        frame: &Frame,
    ) -> vello::Scene {
        if let Some(whole) = whole {
            return whole;
        }
        let mut layouts = self.stage.iter().filter_map(|(_, layout)| layout.templates.first());
        let shown_on_stage = self.stage_on && layouts.any(|layout| crate::stage::sources(layout).contains(&id));
        match over {
            Some(over) if !shown_on_stage => over.to.side.scene().clone(),
            _ => self.scene_for(id, frame, w, h),
        }
    }

    /// Whether a new slide that cuts in over a playing video is drawn from the start as the slide
    /// kept over it (`steady_kept`). Painted whole for the cut, it was laid out and painted again
    /// for the video's next picture. Not while something builds or scrolls, when every refresh is a
    /// whole drawing and would make a texture. Not where slides are painted on a thread of their
    /// own, which is asked for the whole picture (`pictures_of`); a display's planes have their own
    /// rule (`keeps_video_on_plane`).
    fn cuts_in_kept(&self, id: Uuid, frame: &Frame) -> bool {
        self.fade_cache
            && !self.too_slow()
            && !self.painter.paints_on_worker()
            && self.steady_allowed(id, frame)
            && !self.scrolling()
            && !self.building()
    }

    /// What `fades_over_video` asks about, for a fade in a place of a size from a slide kept
    /// over the video.
    fn over_video_road(&self, id: Uuid, frame: &Frame, from: &Steady, w: u32, h: u32) -> OverVideoRoad {
        OverVideoRoad {
            switch: self.fade_cache,
            slow: self.too_slow(),
            kind: self.look.kind,
            allowed: self.steady_allowed(id, frame) && !self.scrolling() && !self.building(),
            kept_here: from.id == id && from.size == (w, h),
            same_video: self.video_picture.as_ref().is_some_and(|video| from.video.same_as(video)),
        }
    }

    /// Whether a fade's two slides kept over the video still stand as a new picture of it
    /// comes: the video draws the same picture (new pixels go into it), and the screen still
    /// shows nothing else that moves. Otherwise the fade goes on drawn from the slides.
    fn over_holds(&self, over: &OverVideo, frame: &Frame) -> bool {
        self.video_picture.as_ref().is_some_and(|video| over.to.video.same_as(video))
            && self.steady_allowed(over.to.id, frame)
    }

    /// Whether a fade goes on over the newest picture of what plays behind its two kept slides
    /// (`over_holds`). A live input's picture may be another each time: the new slide is given it.
    fn over_goes_on(&mut self, fade: &mut Fade, frame: &Frame) -> bool {
        let Some(over) = fade.over.as_mut() else { return false };
        if !over.to.under.is_input() {
            return self.over_holds(over, frame);
        }
        let (id, (w, h)) = (over.to.id, over.to.size);
        let Some((picture, _)) = self.input_alone(id, frame, w, h).filter(|(_, under)| *under == over.to.under) else {
            // It goes on painted from its two slides: the one before keeps the input's last
            // picture, not the one it had as the fade began. (Nothing of an AirPlay device is
            // kept once another is let in.)
            if over.from.is_split() {
                let airplay = frame.ndi_media.as_deref().is_some_and(crate::ndi_in::is_airplay);
                let another = airplay && self.input_now(&over.to.under).is_none();
                let last = over.to.side.under().filter(|_| !another).cloned();
                over.from.set_under(last.unwrap_or_else(|| over.to.under.without_input()));
                fade.from = over.from.scene().clone();
            }
            return false;
        };
        if !over.to.video.same_as(&picture) {
            let below = self.show_with(id, frame, |_, layers, theme| sp_render::build_under(layers, theme, w, h));
            over.to.side.set_under(below);
            over.to.video = picture;
            fade.to = self.faded_to(None, Some(&*over), (id, w, h), frame);
        }
        true
    }

    /// The newest picture of the live input behind a slide, and whether it is at full strength.
    fn input_now(&self, of: &sp_render::UnderOf) -> Option<(Picture, bool)> {
        sp_render::with_capture_pictures(self.lent_pictures(), || of.input_now())
    }

    /// Keeps the slide a fade over a playing video ended at as the slide drawn over each of the
    /// video's pictures from now on (`steady_scene`), so it is not drawn into a texture again.
    fn keep_steady(&mut self, kept: Steady) {
        if !self.steady.iter().any(|steady| steady.id == kept.id && steady.size == kept.size) {
            self.steady.push(kept);
        }
    }

    /// Draws a step of a fade between two slides kept over a playing video into `target`: the
    /// part below them (the video's newest picture) is painted by the renderer, and the two
    /// slides' textures are blended over it in one pass (`sp_render::FadeBlend::draw_over`).
    fn paint_over_video(
        &mut self,
        from: &sp_render::CachedSide,
        to: &sp_render::CachedSide,
        weights: sp_render::Weights,
        of: &sp_render::UnderOf,
        target: &wgpu::Texture,
        what: For,
    ) -> Result<(), sp_render::PaintError> {
        let (w, h) = (target.width(), target.height());
        let blend = self.blend.as_ref().filter(|blend| blend.fits_over(from, to, target));
        let Some(under) = to.under().filter(|_| blend.is_some()) else {
            return Err(sp_render::PaintError::Failed(
                "the fade's pictures are not the size of what they are drawn into".to_owned(),
            ));
        };
        // (An input may lose its picture between the step's look for new ones and here, as another
        // AirPlay device is let in: `under` still holds the last one's, which is shown no more.
        // One that only pauses keeps its picture.)
        let (behind, bare) = if of.is_input() {
            match self.input_now(of) {
                Some((picture, whole)) => (whole.then_some(picture), None),
                None => (None, Some(of.without_input())),
            }
        } else {
            (self.video_picture.clone(), None)
        };
        if !behind.is_some_and(|picture| self.lay_media(&picture, of, target, what)) {
            let view = target.create_view(&wgpu::TextureViewDescriptor::default());
            self.paint(bare.as_ref().unwrap_or(under), &view, w, h, false, what)?;
        }
        let blending = Instant::now();
        if let Some(blend) = &self.blend {
            blend.draw_over(&self.device, &self.queue, from, to, weights, target);
        }
        self.held.since(Part::Paint, what, blending);
        Ok(())
    }

    /// Puts `picture`, the newest of what plays behind a slide, into `target` with everything
    /// under and beside it, by one pass and with no renderer (`sp_render::MediaPass`), where
    /// `of` says that this is all the lower part is: a slide kept in a texture is then laid over
    /// it by the blend. False, with nothing drawn, for any other lower part, and where the pass
    /// is not used: the renderer paints it.
    fn lay_media(&mut self, picture: &Picture, of: &sp_render::UnderOf, target: &wgpu::Texture, what: For) -> bool {
        // (A device that is lost, or a GPU pretended to be slow: the renderer says so, as it does
        // for any picture.)
        let pretending =
            self.pretend_slow.as_ref().is_some_and(|slow| slow.left > 0 && self.started.elapsed() >= slow.after);
        if pretending || sp_render::device_lost() {
            return false;
        }
        let Some(at) = of.lone_media((picture.width(), picture.height())) else { return false };
        let Some(pass) = self.media_pass.as_mut() else { return false };
        let laying = Instant::now();
        let laid = pass.draw(&self.device, &self.queue, &self.painter, picture, at, target);
        self.held.since(Part::Paint, what, laying);
        let (w, h) = (picture.width(), picture.height());
        if laid
            && let For::Window(id) = what
            && self.media_pass_said.insert(id, ((w, h), at)) != Some(((w, h), at))
        {
            let [left, top, wide, high] = at.place;
            crate::applog::event(
                "output",
                &format!(
                    "The picture behind the slide ({w} x {h}) goes into the window's by one pass, at {left}, {top}, \
                     {wide} x {high}; the renderer does not paint it"
                ),
            );
        }
        laid
    }

    /// Shows the slide a window keeps over what plays behind it (`Draw::Laid`) without the
    /// renderer: the picture behind by one pass (`lay_media`), and the slide's texture over it by
    /// another, or by none where the slide draws nothing. False, with the renderer to paint the
    /// slide's scene, where that can't be.
    fn lay_steady(&mut self, id: Uuid, target: &wgpu::Texture) -> bool {
        let size = (target.width(), target.height());
        if self.media_pass.is_none() || self.see_through(id).is_some() {
            return false;
        }
        let Some(at) = self.steady.iter().position(|steady| steady.id == id && steady.size == size) else {
            return false;
        };
        // (Taken out for as long as it is drawn from.)
        let kept = self.steady.swap_remove(at);
        let laid = self.blend.as_ref().is_some_and(|blend| blend.fits_over(&kept.side, &kept.side, target))
            && self.lay_media(&kept.video, &kept.under, target, For::Window(id));
        if laid
            && !sp_render::draws_nothing(&kept.over)
            && let Some(blend) = &self.blend
        {
            let blending = Instant::now();
            let whole = sp_render::Weights { from: 1.0, to: 0.0, plus: [0.0; 3] };
            blend.draw_over(&self.device, &self.queue, &kept.side, &kept.side, whole, target);
            self.held.since(Part::Paint, For::Window(id), blending);
        }
        self.steady.push(kept);
        laid
    }

    /// True while the wash over identified screens is still breathing, or the wall test
    /// picture's bar moves, so they are drawn at each refresh until it settles.
    fn marks_move(&self) -> bool {
        !self.wall_test.is_empty()
            || !self.identify.is_empty()
                && self.identify_since.elapsed().as_secs_f32() < IDENTIFY_BREATHS * IDENTIFY_BREATH
    }

    /// Draws the picture at NDI's size for every NDI source anyone is watching and starts
    /// copying it back from the GPU, without waiting for the copy: `finish_ndi` hands it over
    /// once it is there. One round of copies is under way at a time; a picture that comes while
    /// one is under way is not waited for, and the newest is drawn as soon as the round is
    /// done. This does not depend on any window: with none open, NDI still sends.
    ///
    /// A source nobody is watching gets nothing: no picture is drawn or read back for it. It
    /// says when a receiver connects (`OutputMsg::NdiReceivers`), which has this picture drawn
    /// for it then. Meanwhile NDI gives a receiver the last picture the source sent, the
    /// moment it connects. `changed` says which pictures asked for now may be other than the
    /// last ones asked for: the sources of those that nobody is watching are told to forget
    /// theirs, which puts black in its place. So a receiver that connects is never sent a
    /// slide that has gone: it sees black until its picture comes, or, when nothing has
    /// changed since the last receiver left, the picture sent then, which is still the one on
    /// the screens.
    fn send_ndi(&mut self, frame: &Frame, changed: NdiChange) {
        self.send_ndi_of(frame, changed, Which::All, &[]);
    }

    /// [`Output::send_ndi`] for a drawing of some of the screens (`which`): a playing video's
    /// new picture or a step of a fade (only the pictures that move are drawn, and only the
    /// sources that show them have the one they sent put out of date), or the time on the
    /// stage screens (only theirs).
    ///
    /// A picture that is fading (`ndi_fades`) is drawn as far as the fade has got, whoever asks:
    /// the two slides' textures blended, or the fade drawn from the slides, as a window's is.
    /// `windows` are the windows a step of the fade has just painted: one that shows the very
    /// picture at NDI's size has it copied back from its own texture, with nothing painted again.
    fn send_ndi_of(&mut self, frame: &Frame, changed: NdiChange, which: Which<'_>, windows: &[usize]) {
        if !self.ndi.is_empty() || !self.decklink.is_empty() {
            self.panic_aid(PanicPlace::Ndi);
        }
        // Before the one put off is looked at: it now stands for this too, and is drawn whole.
        if which != Which::Moving {
            self.ndi_only_film = false;
        }
        self.finish_ndi();
        if self.ndi.is_empty() && self.decklink.is_empty() {
            // (Nor is anything owed to a source that has gone, or told of it.)
            self.ndi_debt = Debt::default();
            self.ndi_lost = Lost::default();
            return;
        }
        // Read before anything is built of it: one that begins meanwhile is drawn again, not missed.
        let second = second_now();
        // The slides kept over a video are good for as long as the slide stays as it is.
        let kept = which != Which::All;
        if !kept {
            self.steady.clear();
        }
        let seen = self.ndi_seen();
        // Only some of the pictures are drawn when all is as it should be: every source has the
        // last picture drawn for it, none is owed or put off (but the video's own next picture,
        // which this one takes the place of). Anything else is drawn whole, so what is owed to a
        // source is never counted done by a drawing that left it out.
        let settled = ndi_settled(
            &seen,
            &self.ndi_drawn_for,
            !self.ndi_debt.owes()
                && !self.ndi_lost.owed()
                && (self.ndi_dirty.is_none() || self.ndi_owes_only_film())
                && self.ndi_after_fade.is_none(),
        );
        let only_some = matches!(which, Which::Only { .. }) && !self.ndi_debt.owes() && !self.ndi_lost.owed();
        let which = if settled || only_some { which } else { Which::All };
        // A whole drawing is the one owed after a fade, now or once the picture on its way
        // back is here.
        if which == Which::All {
            self.ndi_after_fade = None;
        }
        // A drawing put off while a picture was on its way back is drawn now, or not drawn
        // because nobody is watching any more: what it changed counts as changed now.
        let changed = changed.with(self.ndi_dirty);
        // Another picture is asked for, which a source nobody is watching will not get: the
        // one it had is out of date. (Said for every such picture; the source acts on it once.)
        let mut forget = ndi_out_of_date(&seen, changed);
        if which != Which::All {
            forget.retain(|id| {
                let of = if matches!(which, Which::Only { .. }) { self.ndi_fill(*id).unwrap_or(*id) } else { *id };
                which.takes_screen(of, self.drawing_motion().ndi_moves(*id), self.is_stage(*id))
            });
        }
        // A picture still on its way back from the GPU does not go to a source nobody is
        // watching any more, which would throw it away. It was newer than the one the source
        // has, so that one is out of date.
        for readback in &mut self.ndi_pending {
            forget.extend(ndi_strip(&mut readback.ids, &seen));
        }
        // A see-through screen is covered with clear, not black (see `NdiOutput::forget_as`).
        for (id, ndi) in self.ndi.iter().filter(|(id, _)| forget.contains(id)) {
            ndi.forget_as(self.see_through(*id).is_some());
        }
        let groups = ndi_groups(&seen);
        if groups.is_empty() {
            // Nobody is watching (or no source could start): no picture is owed, so none is
            // undrawn, whatever went wrong while someone watched.
            self.note_ndi_second(which, second);
            self.ndi_dirty = None;
            self.ndi_live_values_owed.clear();
            self.ndi_put_off = false;
            self.ndi_drawn_for.clear();
            self.ndi_shown.clear();
            self.ndi_fades.clear();
            self.ndi_debt = Debt::default();
            self.ndi_trouble = crate::applog::Lasting::default();
            self.ndi_lost = Lost::default();
            self.ndi_lost_trouble = crate::applog::Lasting::default();
            return;
        }
        if !self.ndi_pending.is_empty() {
            // Drawn when the picture before it is back. One already put off is passed over: its
            // sources never get it, and count it.
            if std::mem::replace(&mut self.ndi_put_off, true) {
                let wanted: Vec<Uuid> = seen.iter().filter(|source| source.wanted).map(|source| source.id).collect();
                self.ndi_note(&wanted, sp_ndi::Before::PassedOver);
            }
            self.held.happened(Instant::now(), Happened::NdiPutOff);
            self.ndi_dirty = Some(changed);
            // (`which` is `Moving` here only if all put off before it was the video's too.)
            self.ndi_only_film =
                which == Which::Moving && self.fading.is_none() && self.ndi_fades.is_empty() && !self.over_moved;
            return;
        }
        self.ndi_dirty = None;
        if which == Which::All {
            self.ndi_live_values_owed.clear();
        }
        self.ndi_put_off = false;
        // (Not before: a drawing put off hasn't drawn the time.)
        self.note_ndi_second(which, second);
        self.ndi_lost.painting();
        // A picture no longer drawn is not one for the next to fade in over.
        if which == Which::All {
            self.ndi_shown.retain(|(of, _)| groups.iter().any(|group| group.of == *of));
        }
        let drawn = seen.iter().filter(|source| source.wanted).map(|source| (source.id, source.arrivals));
        if let Which::Only { screens, .. } = which {
            let selected: HashSet<_> = seen
                .iter()
                .filter(|source| screens.contains(&source.key_of.unwrap_or(source.id)))
                .map(|source| source.id)
                .collect();
            self.ndi_drawn_for.retain(|(id, _)| !selected.contains(id));
            self.ndi_drawn_for.extend(drawn.filter(|(id, _)| selected.contains(id)));
        } else {
            self.ndi_drawn_for = drawn.collect();
        }
        let (w, h) = NDI_SIZE;
        let mut all_painted = true;
        // Screens switched off are sent the one black picture kept for them: nothing is painted
        // for them or read back, and the others don't wait for it. (No picture is on its way back
        // here, so none of theirs can come after it.)
        let (off, groups): (Vec<_>, Vec<_>) =
            groups.into_iter().enumerate().partition(|(_, group)| self.screen_motion().is_plain_black(group.of));
        for (_, group) in &off {
            if which.takes_screen(group.of, false, self.is_stage(group.of)) {
                self.send_black(group);
            }
        }
        if off.is_empty() {
            self.ndi_black = [None, None];
        }
        if groups.is_empty() {
            // Nothing comes back to say that all is well after a picture was lost.
            self.ndi_lost = Lost::default();
            self.ndi_lost_trouble = crate::applog::Lasting::default();
        }
        let mut groups = groups.into_iter().filter(|(_, group)| match which {
            Which::Only { screens, .. } => screens.contains(&group.of),
            _ => true,
        });
        while let Some((place, group)) = groups.next() {
            // Not asked for after a picture the GPU was too slow with: it waits for the next
            // try, and so do the pictures after it, which their sources count as not drawn.
            if self.round.slow {
                all_painted = false;
                for (_, group) in std::iter::once((place, group)).chain(groups.by_ref()) {
                    self.ndi_note(&group.fills, sp_ndi::Before::NotDrawn);
                    self.ndi_note(&group.keys, sp_ndi::Before::NotDrawn);
                }
                break;
            }
            if !which.takes_screen(group.of, self.drawing_motion().ndi_moves(group.of), self.is_stage(group.of)) {
                continue;
            }
            // A fade that is only beginning (the windows are still to be drawn, and its clock
            // to be started) is drawn by its first step, in this same pass: what the sources
            // have until then is the picture it fades from.
            let fading = self.ndi_fades.iter().position(|fade| fade.of == group.of);
            if fading.is_some() && self.windows_behind.is_some() {
                continue;
            }
            // A see-through screen's picture is painted on clear, and goes with its alpha; its
            // keys are made from these same pixels, on their sources' own threads.
            let see_through = self.see_through(group.of);
            // One that uses only a part of its picture is painted at that part's size first.
            let part = self.part_of(group.of, NDI_SIZE);
            let (wide, high) = self.ndi_size(group.of);
            let target = match part {
                None => self.ndi_target.get_or_insert_with(|| target_texture(&self.device, w, h)).clone(),
                Some(_) => self.ndi_part_target(wide, high),
            };
            // A window that has just painted this step of the fade at this size holds the
            // picture already.
            let window =
                fading.and_then(|_| windows.iter().copied().find(|index| self.window_is_ndi_picture(*index, group.of)));
            let painted = match (window, fading) {
                (Some(_), _) => Ok(()),
                (None, Some(at)) => self.paint_ndi_fade(at, frame, &target),
                (None, None) => {
                    // (A new slide that cuts in is kept from the start, as in a window.)
                    let new_slide = self.windows_behind.is_some_and(|behind| behind.new_picture);
                    let steady = if kept {
                        self.steady_scene(group.of, frame, wide, high)
                    } else if which == Which::All && new_slide && self.cuts_in_kept(group.of, frame) {
                        self.steady_kept(group.of, frame, wide, high)
                    } else {
                        None
                    };
                    let scene = steady.unwrap_or_else(|| self.scene_for(group.of, frame, wide, high));
                    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
                    let painted = self.paint(&scene, &view, wide, high, see_through.is_some(), For::Ndi(group.of));
                    // Kept for the next picture to fade in over.
                    if painted.is_ok() {
                        self.ndi_shown.retain(|(of, _)| *of != group.of);
                        self.ndi_shown.push((group.of, scene));
                    }
                    painted
                }
            };
            let target = window.and_then(|index| self.targets.get(index)).map_or(target, |shown| shown.texture.clone());
            if let Err(e) = painted {
                let message = format!("The NDI picture could not be drawn: {e}");
                if self.ndi_trouble.is_news(&message) {
                    crate::applog::problem("output", &message);
                }
                // The other sources' pictures are still drawn, unless the GPU was too slow.
                // (One it was too slow with is noted below, once for all of them.)
                if !self.round.slow {
                    self.ndi_debt.hear(Err(Why::of(&e)), Pace::Whole, Instant::now());
                }
                self.ndi_note(&group.fills, sp_ndi::Before::NotDrawn);
                self.ndi_note(&group.keys, sp_ndi::Before::NotDrawn);
                all_painted = false;
                continue;
            }
            let target = match part {
                Some(part) => self.put_in_ndi_picture(&target, part, see_through.is_some()),
                None => target,
            };
            // The copy is queued after the drawing, so it takes this picture even though the next
            // group is drawn into the same texture straight after.
            let reading_back = Instant::now();
            let padded_row = (w as usize * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize)
                * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
            let buffer = self.ndi_buffers.pop().unwrap_or_else(|| {
                self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("NDI readback"),
                    size: (padded_row * h as usize) as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            });
            let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            encoder.copy_texture_to_buffer(
                target.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_row as u32),
                        rows_per_image: None,
                    },
                },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            self.queue.submit([encoder.finish()]);
            let done: Arc<Mutex<Option<bool>>> = Arc::default();
            let flag = done.clone();
            // Testing aid: SOFTPRESENTER_NDI_NEVER_BACK (see `PretendNeverBack`).
            let watched = |id: &Uuid| self.ndi.iter().any(|(have, ndi)| have == id && ndi.receivers() > Some(0));
            let answer = match self.pretend_never_back.as_mut() {
                Some(never) if group.fills.iter().chain(&group.keys).any(watched) => never.takes(),
                _ => Answer::Given,
            };
            if answer != Answer::Given {
                crate::applog::event("output", "Testing aid: nothing will be said of this NDI picture's copy back");
            }
            // The answer holds `flag` until it is given, or let go: nothing else does, which is
            // how an answer dropped without being given is told (see `readback_unanswered`).
            buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| match answer {
                Answer::Given => {
                    if let Ok(mut flag) = flag.lock() {
                        *flag = Some(result.is_ok());
                    }
                }
                Answer::Dropped => {}
                Answer::Held => std::mem::forget(flag),
            });
            let asked = self.held.since(Part::Readback, For::Ndi(group.of), reading_back);
            let ids = group.fills.into_iter().chain(group.keys.iter().copied()).collect();
            let sent = ndi_sent(see_through);
            let readback = NdiReadback { ids, keys: group.keys, sent, place, buffer, padded_row, done, asked };
            self.ndi_pending.push(readback);
        }
        if !all_painted {
            if self.round.slow {
                self.ndi_debt.hear(Err(Why::Slow), Pace::Whole, Instant::now());
            }
            return;
        }
        // Every picture was drawn: whatever went wrong before is over.
        self.ndi_debt = Debt::default();
        if let Some(more) = self.ndi_trouble.over() {
            crate::applog::event("output", &format!("The NDI picture is drawn again, after {more} more not drawn"));
        }
    }

    /// The NDI and DeckLink pictures `which` takes are drawn now, with the time of `second`.
    fn note_ndi_second(&mut self, which: Which<'_>, second: u64) {
        if which.takes_stages(self.ndi_stages()) {
            self.seconds.ndi = second;
        }
    }

    /// The stage screens on NDI and DeckLink.
    fn ndi_stages(&self) -> impl Iterator<Item = Uuid> + '_ {
        (self.ndi.iter().map(|(id, _)| *id))
            .chain(self.decklink.iter().map(|(id, _)| *id))
            .filter(move |id| self.is_stage(*id))
    }

    /// Hands the sources and outputs of a screen switched off the black picture kept for all of
    /// them, or the clear one for a see-through screen.
    fn send_black(&mut self, group: &NdiGroup) {
        let see_through = self.see_through(group.of);
        let clear = see_through.is_some();
        let pixels = self.ndi_black[usize::from(clear)].get_or_insert_with(|| black_pixels(clear)).clone();
        let (w, h) = NDI_SIZE;
        let sent = ndi_sent(see_through);
        self.say_sample(&group.fills, &pixels);
        for (_, ndi) in self.ndi.iter().filter(|(id, _)| group.fills.contains(id)) {
            ndi.show_shared_last(w, h, pixels.clone(), sent);
        }
        for (card, alpha) in self.decklink_for(&group.fills, &group.keys, sent) {
            card.show_shared(w, h, pixels.clone(), alpha);
        }
    }

    /// Testing aid: SOFTPRESENTER_NDI_SAMPLE (see `NdiSample`).
    fn say_sample(&self, ids: &[Uuid], pixels: &[u8]) {
        let Some(sample) = &self.ndi_sample else { return };
        let means: Vec<String> =
            sample.means(pixels, NDI_SIZE.0 as usize).iter().map(|mean| format!("{mean:.3}")).collect();
        for id in ids {
            let whose = if self.is_stage(*id) { "stage screen" } else { "audience screen" };
            crate::applog::event(
                "output",
                &format!("Testing aid: the NDI picture of the {whose} {id} is {}", means.join(" ")),
            );
        }
    }

    /// The texture the picture of a screen that uses only a part of what it sends is painted
    /// into: of that part's size, made again when another is asked for.
    fn ndi_part_target(&mut self, wide: u32, high: u32) -> wgpu::Texture {
        if let Some(have) = self.ndi_part.as_ref().filter(|have| (have.width(), have.height()) == (wide, high)) {
            return have.clone();
        }
        let made = target_texture(&self.device, wide, high);
        self.ndi_part = Some(made.clone());
        made
    }

    /// Puts a part's picture in its place in NDI's, pixel for pixel, with black everywhere else
    /// (clear, for a see-through screen).
    fn put_in_ndi_picture(&mut self, picture: &wgpu::Texture, part: [u32; 4], clear: bool) -> wgpu::Texture {
        let (w, h) = NDI_SIZE;
        let into = self.ndi_target.get_or_insert_with(|| target_texture(&self.device, w, h)).clone();
        let device = &self.device;
        let pass = self.ndi_place.get_or_insert_with(|| SolidPass::new(device, into.format(), Solid::AsIs));
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("a part of an NDI picture") });
        pass.draw_in(device, &mut encoder, picture, &into.create_view(&Default::default()), part, clear);
        self.queue.submit([encoder.finish()]);
        into
    }

    /// Each NDI source as a drawing finds it now.
    fn ndi_seen(&self) -> Vec<NdiSeen> {
        // The show is drawn once for every source that shows it as it is; any other gets its own
        // picture, and so does one whose key another sends.
        // The NDI sources that send another's key, and whose.
        let keys: Vec<(Uuid, Uuid)> = (self.ndi.iter().map(|(id, _)| *id))
            .chain(self.decklink.iter().map(|(id, _)| *id))
            .filter_map(|id| self.ndi_fill(id).map(|fill| (id, fill)))
            .collect();
        let motion = self.screen_motion();
        let alone = |id: &Uuid| {
            motion.has_own_picture(*id)
                || self.placings.parts.iter().any(|(have, _)| have == id)
                || self.tested(*id).is_some()
                || keys.iter().any(|(_, fill)| fill == id)
        };
        let ndi = self.ndi.iter().map(|(id, ndi)| NdiSeen {
            id: *id,
            // Read before the count: receivers that come in between are drawn for twice,
            // not missed.
            arrivals: ndi.arrivals(),
            wanted: ndi_wanted(&ndi.state(), ndi.receivers()),
            alone: alone(id),
            key_of: keys.iter().find(|(key, _)| key == id).map(|(_, fill)| *fill),
            unwatched: ndi.receivers() == Some(0),
            stage: self.is_stage(*id),
        });
        // A DeckLink output is always watched: the card plays all the time, and keeps the
        // picture to play when its device comes back.
        let decklink = self.decklink.iter().map(|(id, _)| NdiSeen {
            id: *id,
            arrivals: 0,
            wanted: true,
            alone: alone(id),
            key_of: keys.iter().find(|(key, _)| key == id).map(|(_, fill)| *fill),
            unwatched: false,
            stage: self.is_stage(*id),
        });
        ndi.chain(decklink).collect()
    }

    /// A picture for these sources was lost on its way back from the GPU. The sources are told
    /// that what they last sent is out of date: they go on sending it to whoever is watching,
    /// but once those leave, whoever connects next is not given it. If any of them still has
    /// receivers, those keep the picture before it, and the loss counts (see `Lost`); a
    /// picture nobody is watching for any more is owed to nobody. Said in the log once while
    /// it lasts.
    fn ndi_lost(&mut self, ids: &[Uuid]) {
        // Each source still watched counts it, every time.
        self.ndi_note(ids, sp_ndi::Before::Lost);
        for (id, ndi) in self.ndi.iter().filter(|(id, _)| ids.contains(id)) {
            ndi.forget_as(self.see_through(*id).is_some());
        }
        if ndi_lost_is_owed(ids, &self.ndi_seen()) {
            self.held.happened(Instant::now(), Happened::NdiLost);
            self.ndi_lost.one_lost();
            if self.ndi_lost_trouble.is_news("An NDI picture could not be read back.") {
                crate::applog::problem("output", "An NDI picture could not be read back.");
            }
        }
    }

    /// An NDI picture's copy back from the GPU whose answer is no longer waited for (see
    /// `readback_unanswered`), looked for in its buffer (`after_unanswered`): `Some(true)` when
    /// the picture is there all the same, to be handed over as one that came back;
    /// `Some(false)` when its answer was dropped and it is not, and counts as lost, its buffer
    /// not used again; `None` when it is still being copied, and is waited for on, its answer
    /// with it. Said in the log with how long it had been waited for, at most once a second for
    /// each of there and not there, the next line saying how many more there were.
    fn ndi_unanswered(&mut self, readback: &NdiReadback, why: Unanswered) -> Option<bool> {
        let waited = readback.asked.elapsed();
        // The buffer itself says whether the copy is in it, whatever became of the answer.
        let there = readback.buffer.slice(..).get_mapped_range().is_ok();
        if let Some(more) = self.ndi_unanswered_said[usize::from(there)].told(Instant::now()) {
            let words = unanswered_words(why, waited, there, more);
            // Nobody saw anything of an answer dropped whose picture was sent at once.
            if there && why == Unanswered::Dropped {
                crate::applog::event("output", &words);
            } else {
                crate::applog::problem("output", &words);
            }
        }
        after_unanswered(why, there)
    }

    /// Tells the NDI sources among `ids` that somebody is watching (or whose count isn't known)
    /// what became of a picture meant for them, for their per-minute line. Never waits.
    fn ndi_note(&self, ids: &[Uuid], what: sp_ndi::Before) {
        for (_, ndi) in self.ndi.iter().filter(|(id, _)| ids.contains(id)) {
            if ndi_wanted(&ndi.state(), ndi.receivers()) {
                ndi.note(what);
            }
        }
    }

    /// Draws the NDI pictures alone, as a drawing of its own (like one that had to wait for
    /// the picture before it): one the GPU is too slow with is drawn again, and the operator
    /// is told of one that cannot be drawn, or that all is well again.
    fn draw_ndi(&mut self) {
        self.round.begin();
        let frame = self.frame.clone();
        // The picture is the one last asked for. If that could not be drawn, though, the
        // sources still have the one before it, which is out of date for any nobody watches.
        let owed = if self.ndi_debt.owes() { NdiChange::Any } else { NdiChange::Nothing };
        self.send_ndi(&frame, owed);
        self.end_round();
    }

    /// True while pictures for NDI are on their way back from the GPU.
    fn ndi_waiting(&self) -> bool {
        !self.ndi_pending.is_empty()
    }

    /// Whether the NDI drawing put off is only for the playing video's next picture: then just the
    /// pictures that show the video are drawn, over the slides kept for it. Drawn whole, it let
    /// those slides go, the windows' and the preview's too, and they were made again for the next
    /// picture of the video, which made the next copy late as well, and so on for seconds. In any
    /// doubt it is not, and all is drawn.
    fn ndi_owes_only_film(&self) -> bool {
        self.ndi_dirty.is_some()
            && self.ndi_only_film
            && self.ndi_live_values_owed.is_empty()
            && self.owed.is_none()
            && self.fading.is_none()
            && !self.ndi_debt.owes()
            && !self.ndi_lost.owed()
            && self.ndi_after_fade.is_none()
    }

    /// Hands every NDI picture that has come back from the GPU to its sources, without
    /// waiting for any still on the way; then, if a newer picture came meanwhile, starts it.
    fn finish_ndi(&mut self) {
        if self.ndi_pending.is_empty() {
            return;
        }
        self.panic_aid(PanicPlace::Readback);
        let polling = Instant::now();
        let _ = self.device.poll(wgpu::PollType::Poll);
        self.held.since(Part::Poll, For::Nothing, polling);
        let (w, h) = NDI_SIZE;
        let row = w as usize * 4;
        // Whether everything on the screens is drawn at each refresh now: a build, scrolling words, a
        // screen being identified.
        let all_move = self.building() || self.scrolling() || self.marks_move();
        let mut still = Vec::new();
        let mut lost: Vec<Uuid> = Vec::new();
        for readback in std::mem::take(&mut self.ndi_pending) {
            let locking = Instant::now();
            // Whether its answer can still come, looked at before the answer itself.
            let coming = Arc::strong_count(&readback.done) > 1;
            let mut done = readback.done.lock().ok().and_then(|done| *done);
            self.held.since(Part::Locks, For::Nothing, locking);
            // One nothing will be said of, or nothing was said of for too long, is looked for
            // in its buffer: sent if it is there; lost if its answer was dropped; waited for on
            // if it is only still being copied.
            if done.is_none()
                && let Some(why) = readback_unanswered(coming, readback.asked.elapsed())
            {
                done = self.ndi_unanswered(&readback, why);
            }
            // Testing aid: SOFTPRESENTER_NDI_LOSE (see `PretendLost`).
            let watched = |id: &Uuid| self.ndi.iter().any(|(have, ndi)| have == id && ndi.receivers() > Some(0));
            if done == Some(true)
                && readback.ids.iter().any(watched)
                && self.pretend_lost.as_mut().is_some_and(|lose| lose.takes(readback.place))
            {
                readback.buffer.unmap();
                done = Some(false);
            }
            match done {
                None => still.push(readback),
                Some(false) => lost.extend(readback.ids),
                Some(true) => {
                    // The sources it is for that still want it. One that nobody is watching
                    // any more would only throw it away: it is told that the picture it had
                    // is out of date, which is all this one would have told it.
                    let mut sources: Vec<(&NdiOutput, sp_ndi::Sent, bool)> = Vec::new();
                    let came_back = sp_ndi::Before::CameBack(readback.asked.elapsed());
                    for (id, ndi) in self.ndi.iter().filter(|(id, _)| readback.ids.contains(id)) {
                        if ndi_wanted(&ndi.state(), ndi.receivers()) {
                            // A key and its fill are handed these same pixels together.
                            let sent = if readback.keys.contains(id) { sp_ndi::Sent::Key } else { readback.sent };
                            ndi.note(came_back);
                            // Whether another picture follows this one by itself: said to the
                            // source, which then doesn't take the operator's rest on a slide
                            // (or a web page box waiting for its next words) for a picture that
                            // stood still.
                            let steadily = self.screen_motion().ndi_moves_steadily(*id);
                            let follows =
                                another_follows(all_move, steadily, self.fading.is_some(), self.is_stage(*id));
                            sources.push((ndi, sent, follows));
                        } else {
                            ndi.forget_as(self.see_through(*id).is_some());
                        }
                    }
                    let cards = self.decklink_for(&readback.ids, &readback.keys, readback.sent);
                    // Timed apart, then noted: the sources borrow the list the times go in.
                    let (mut rows, mut handed) = (Duration::ZERO, Duration::ZERO);
                    if !sources.is_empty() || !cards.is_empty() {
                        // The rows are copied out of the buffer once, without the padding, and
                        // every source sends those same pixels.
                        let copying = Instant::now();
                        let pixels = {
                            let slice = readback.buffer.slice(..);
                            let Ok(mapped) = slice.get_mapped_range() else {
                                lost.extend(readback.ids);
                                continue;
                            };
                            let mut pixels = Vec::with_capacity(row * h as usize);
                            for padded in mapped.chunks(readback.padded_row) {
                                pixels.extend_from_slice(&padded[..row]);
                            }
                            Arc::new(pixels)
                        };
                        self.say_sample(&readback.ids, &pixels);
                        let handing = Instant::now();
                        rows = handing - copying;
                        for (ndi, sent, moves) in sources {
                            if moves {
                                ndi.show_shared(w, h, pixels.clone(), sent);
                            } else {
                                ndi.show_shared_last(w, h, pixels.clone(), sent);
                            }
                        }
                        for (card, alpha) in cards {
                            card.show_shared(w, h, pixels.clone(), alpha);
                        }
                        handed = handing.elapsed();
                    }
                    let unmapping = Instant::now();
                    readback.buffer.unmap();
                    rows += unmapping.elapsed();
                    self.held.add(Part::Rows, For::Nothing, rows);
                    if handed > Duration::ZERO {
                        self.held.add(Part::HandOver, For::Nothing, handed);
                    }
                    // Kept for the next picture, two at most.
                    if self.ndi_buffers.len() < 2 {
                        self.ndi_buffers.push(readback.buffer);
                    }
                }
            }
        }
        self.ndi_pending = still;
        if !lost.is_empty() {
            self.ndi_lost(&lost);
        }
        if self.ndi_pending.is_empty() {
            // The whole drawing is back, or lost: once more at once after the first loss,
            // every few seconds after that, and all well again once one comes back whole.
            if self.ndi_lost.drawing_back(Instant::now()) {
                self.ndi_dirty = Some(NdiChange::Nothing.with(self.ndi_dirty));
                self.ndi_only_film = false;
            }
            if !self.ndi_lost.owed()
                && let Some(more) = self.ndi_lost_trouble.over()
            {
                crate::applog::event("output", &format!("NDI pictures are read back again, after {more} more lost"));
            }
        }
        if self.ndi_pending.is_empty() {
            if let Some(changed) = self.ndi_dirty {
                let frame = self.frame.clone();
                let which = if self.ndi_owes_only_film() { Which::Moving } else { Which::All };
                // (Called as a drawing begins, that one's changes may be another's: a camera's, not
                // the video's. The one put off is for every screen that shows something moving.)
                let changes = std::mem::replace(&mut self.drawing_picture_changes, false);
                self.send_ndi_of(&frame, changed, which, &[]);
                self.drawing_picture_changes = changes;
            } else if !self.ndi_live_values_owed.is_empty() {
                let owed = std::mem::take(&mut self.ndi_live_values_owed);
                let frame = self.frame.clone();
                let which = Which::Only { screens: &owed, audience: false, stage: false };
                self.send_ndi_of(&frame, NdiChange::Any, which, &[]);
            }
        }
    }

    /// Draws the current frame everywhere. A new picture fades in over the one on screen when
    /// the frame asks for a dissolve; anything else (a resize, a screen's look changed) is drawn
    /// at once, ending a fade under way. (An uncovered window is drawn this way only while no
    /// fade is under way: see `uncovered`.)
    fn draw(&mut self, new_picture: bool) {
        self.draw_with(new_picture, Which::All);
    }

    /// The app is closing: each NDI source finishes the picture it is sending and is taken down
    /// before the program goes (see `NdiOutput::stop`). The sound stops being handed to them
    /// first.
    fn stop_ndi(&mut self) {
        stop_ndi(&mut self.ndi, &mut self.ndi_sound);
    }

    /// Testing aid: SOFTPRESENTER_OUTPUT_PANIC (see `PretendPanic`). Without the switch there
    /// is nothing to look at.
    fn panic_aid(&mut self, place: PanicPlace) {
        if self.panic_due(place) {
            panic!("Testing aid: the screens' thread panics here ({place:?}), as SOFTPRESENTER_OUTPUT_PANIC asks");
        }
    }

    /// True when nothing is on screen (see `nothing_on`).
    fn shows_nothing(&self) -> bool {
        nothing_on(&self.frame, self.announcement.as_ref(), &self.overlay)
    }

    /// Whether the testing aid is to panic at this place now (see `panic_aid`).
    fn panic_due(&mut self, place: PanicPlace) -> bool {
        self.pretend_panic.iter_mut().any(|aid| aid.takes(place))
    }

    /// Draws what a new picture of a playing video changes, and nothing else: a screen that
    /// does not show the video (one without the media layer, a see-through one, a stage screen
    /// that follows no screen showing it) is not painted, shown, read back from the GPU or sent
    /// again, for its picture is the one it has. As a second begins, the stage screens are
    /// drawn with them for the time they show, and every screen when an audience screen shows
    /// the time (see `video_drawing`); all are drawn whole while anything else moves or fades.
    fn draw_video(&mut self) {
        let time_moves = self.clock_owed().any();
        let steady = self.fading.is_none()
            && self.targets.iter().all(|target| target.fade.is_none())
            && !self.building()
            && !self.scrolling()
            && !self.marks_move();
        self.drawing_picture_changes = true;
        self.draw_with(false, video_drawing(steady, time_moves, self.audience_ticks()));
        self.drawing_picture_changes = false;
        self.note_input_delay();
    }

    /// After a drawing made for new pictures: if one was a capture input's on the Media layer,
    /// how long it took from being taken to now, when the windows have been handed it. Said
    /// in the log every few seconds, so a slow way in is seen.
    fn note_input_delay(&mut self) {
        let Some((_, taken, found)) = self.ndi_pictures.taken.take() else { return };
        let Some(source) = self.frame.ndi_media.as_ref() else { return };
        // Only when a window was painted: with every screen dark or off, nothing was shown.
        if self.targets.is_empty() {
            return;
        }
        let now = Instant::now();
        let took = (found.saturating_duration_since(taken), now.saturating_duration_since(taken));
        if let Some(line) = self.input_delay.add(source, took, now) {
            crate::applog::event("capture", &line);
        }
    }

    /// Draws the screens: all of them, or just those `which` takes.
    fn draw_with(&mut self, new_picture: bool, which: Which<'_>) {
        let started = Instant::now();
        #[cfg(target_os = "linux")]
        self.copy_for_waiting_output();
        // Where slides are painted on a thread of their own, the drawing waits for them there,
        // not here: it is made when they are finished (`draw_owed`).
        let Some(Owed { new_picture, which: owed, picture_changes, since }) = self.due_now(new_picture, which) else {
            self.timing.add(started.elapsed());
            return;
        };
        let which = owed.which();
        let whole = which == Which::All;
        self.drawing_asked = since;
        let before = std::mem::replace(&mut self.drawing_picture_changes, picture_changes);
        let ahead_before = self.painter.worker_paints().0;
        self.draw_now(new_picture, which);
        self.drawing_picture_changes = before;
        if new_picture && trace_values() {
            self.say_new_picture(since, started, ahead_before);
        }
        if self.painter.paints_on_worker() {
            self.waited_for(since < started, self.painter.worker_paints().0 > ahead_before);
            if whole {
                self.paint_next_ahead();
            }
        }
        self.drew_whole |= whole;
        self.timing.add(started.elapsed());
        // How each NDI source's pictures went out is its own line, from its own thread.
        let (videos, screens, ndi) = (self.video_pictures, self.targets.len(), self.ndi.len());
        // (On a display's planes, how many of the video's pictures went onto its own plane.)
        #[cfg(target_os = "linux")]
        let on_plane = self
            .plane_pictures(false)
            .map(|shown| format!(" ({shown} onto a display's video plane)"))
            .unwrap_or_default();
        #[cfg(not(target_os = "linux"))]
        let on_plane = String::new();
        let spare = self.painter.spare_bytes() >> 20;
        let held = &mut self.held;
        let extra = || {
            format!(
                "{videos} video pictures{on_plane}, {screens} windows, {ndi} NDI, painter holds {spare} MB; {}",
                held.minute_words()
            )
        };
        if self.timing.report_each_minute("output", extra) {
            #[cfg(target_os = "linux")]
            self.plane_pictures(true);
            self.video_pictures = 0;
            self.look_at_gpu_memory();
            self.say_processor_paints();
        }
    }

    /// Makes the drawing that was put off until its pictures were painted, if one was and they
    /// are finished now (or it has waited long enough).
    fn draw_owed(&mut self) {
        match self.owed.as_ref().map(|owed| &owed.which) {
            None => {}
            // One of just some screens is made as it was asked for: joined with any other
            // drawing, it would be one of every screen.
            Some(only @ OwedWhich::Only { .. }) => {
                let only = only.clone();
                self.draw_with(false, only.which());
            }
            Some(OwedWhich::Of(_)) => self.draw_with(false, Which::Moving),
        }
    }

    /// Whether a drawing asked for is to be made now, and as what: with a drawing put off
    /// before it, it stands for both. `None` when it is put off (kept in `owed`): where slides
    /// are painted on the processor on a thread of their own, a picture this drawing paints is
    /// still being painted there. The thread says when it is finished (`OutputMsg::Painted`),
    /// and the drawing is made then, with nothing left for this thread to paint: it only sends
    /// the finished pictures to the GPU. Meanwhile the screens keep what they show, a fade
    /// under way goes on, and a playing video's next picture is not taken
    /// (`take_video_picture`), since the picture being painted is of the one it shows now; one
    /// on a display plane of its own is (`video_while_owed`).
    ///
    /// Never put off: a drawing where slides are painted on the GPU; one while something on
    /// the screens moves by itself at every refresh (a build, scrolling words, a screen being
    /// identified), whose picture is another each time it is built; one that has waited
    /// `OWED_MOST`. What is not painted ahead is painted here, as it would be anyway.
    fn due_now(&mut self, new_picture: bool, which: Which<'_>) -> Option<Owed> {
        let now = Instant::now();
        let which = OwedWhich::of(which);
        let mut owed = Owed { new_picture, which, picture_changes: self.drawing_picture_changes, since: now };
        if !self.painter.paints_on_worker() {
            return Some(owed);
        }
        if let Some(before) = self.owed.take() {
            owed.new_picture |= before.new_picture;
            owed.which = before.which.with(owed.which);
            owed.picture_changes |= before.picture_changes;
            owed.since = before.since;
        }
        let at_once = self.no_waiting
            || now.saturating_duration_since(owed.since) >= OWED_MOST
            || self.building()
            || self.scrolling()
            || self.marks_move();
        if at_once {
            return Some(owed);
        }
        let before = std::mem::replace(&mut self.drawing_picture_changes, owed.picture_changes);
        let frame = self.frame.clone();
        let wanted = self.pictures_of(&frame, owed.new_picture, owed.which.which());
        self.drawing_picture_changes = before;
        let asking = Instant::now();
        // Every one is asked for, so that they are painted one after another without this
        // thread being woken for each.
        let mut ready = true;
        self.painter.prepare_anew(false);
        for Wanted { scene, w, h, see_through } in &wanted {
            ready &= self.painter.prepare(scene, *w, *h, *see_through);
        }
        self.held.since(Part::Paint, For::Nothing, asking);
        if ready {
            return Some(owed);
        }
        self.owed = Some(owed);
        None
    }

    /// Testing aid: `SOFTPRESENTER_TRACE_LIVE` also says in the log how long after a new picture
    /// was asked for its first drawing was handed to the screens, and whether that waited for its
    /// pictures to be painted.
    fn say_new_picture(&self, asked: Instant, began: Instant, ahead_before: u64) {
        let (used, painted, _) = self.painter.worker_paints();
        let how = match (asked < began, used > ahead_before) {
            (true, _) => "it waited for its pictures to be painted",
            (false, true) => "its pictures were painted before",
            (false, false) => "its pictures were painted as it was drawn",
        };
        let ms = asked.elapsed().as_secs_f64() * 1000.0;
        crate::applog::event(
            "output",
            &format!(
                "A new picture was handed to the screens {ms:.1} ms after it was asked for: {how} ({painted} painted in all)"
            ),
        );
    }

    /// Notes how a drawing went that was made where slides are painted on a thread of their
    /// own: one that was `put_off` and then used nothing painted ahead waited for nothing (what
    /// it shows is built differently each time). After three in a row drawings are not put off
    /// any more, until the next slide.
    fn waited_for(&mut self, put_off: bool, used: bool) {
        if !put_off {
            return;
        }
        if used {
            self.waits_wasted = 0;
            return;
        }
        self.waits_wasted = self.waits_wasted.saturating_add(1);
        if self.waits_wasted == 3 && !self.no_waiting {
            self.no_waiting = true;
            crate::applog::event(
                "output",
                "Pictures painted ahead were not the ones drawn: until the next slide they are painted as they are drawn",
            );
        }
    }

    /// The pictures a drawing paints that can be painted ahead: for each window, and for the
    /// operator's preview, what `draw_now` and `draw_live_preview` go on to paint. What is left
    /// out is painted as it is drawn: the steps of a fade that is not a blend of two kept
    /// pictures, and the preview's pictures of a playing video.
    fn pictures_of(&mut self, frame: &Frame, new_picture: bool, which: Which<'_>) -> Vec<Wanted> {
        let mut wanted = Vec::new();
        let amount = self.fading.map(|(started, look)| fade_amount(started, look.duration()));
        // Whether a window fades, which has the preview fade with it.
        let mut fading = false;
        for index in 0..self.targets.len() {
            let (id, w, h) = {
                let target = &self.targets[index];
                (target.id, target.wide(), target.high())
            };
            if self.window_fill(id).is_some() {
                continue;
            }
            // (A drawing of just some screens paints only those, as `draw_now`.)
            if !which.takes_screen(id, self.drawing_motion().shows_video(id), self.is_stage(id))
                && (matches!(which, Which::Only { .. }) || self.targets[index].may_be_left_out(Instant::now()))
            {
                continue;
            }
            let see_through = self.see_through(id).is_some();
            if which != Which::All && self.steady_wanted(id, frame) {
                // A slide kept over the video: made first, if it is not kept yet.
                let kept =
                    !self.over_moved && self.steady.iter().any(|steady| steady.id == id && steady.size == (w, h));
                // On a display's planes the video's new picture goes under it on a plane of its
                // own, and nothing is painted (`laid_on_planes`).
                #[cfg(target_os = "linux")]
                if kept && self.lays_video_on_plane(index) {
                    continue;
                }
                let scene = if kept { self.steady_scene(id, frame, w, h) } else { None };
                wanted.push(match scene {
                    Some(scene) => Wanted { scene, w, h, see_through: false },
                    None => Wanted { scene: self.over_part(id, frame, w, h), w, h, see_through: true },
                });
                continue;
            }
            // On a display's planes, a whole drawing of the very slide the screen keeps over the
            // video on its plane paints nothing (`slide_stands_over_video`).
            #[cfg(target_os = "linux")]
            if which == Which::All && self.slide_stands_over_video(index, frame, false) {
                continue;
            }
            // A whole drawing that doesn't fade keeps the slide over the video's own plane on a
            // display's planes, and paints only the slide's part over it (`draw_now`).
            #[cfg(target_os = "linux")]
            if which == Which::All && !self.window_fades(index, new_picture) && self.keeps_video_on_plane(index, frame)
            {
                wanted.push(Wanted { scene: self.over_part(id, frame, w, h), w, h, see_through: true });
                continue;
            }
            let scene = self.scene_for(id, frame, w, h);
            if which != Which::All || !self.window_fades(index, new_picture) {
                wanted.push(Wanted { scene, w, h, see_through });
                continue;
            }
            // A fade: its two sides, where they are kept as pictures.
            fading = true;
            let kept = match &self.targets[index].fade {
                Some(Fade { over: Some(over), .. }) if new_picture => Some(&over.to),
                _ => self.steady.iter().find(|steady| steady.id == id && steady.size == (w, h)),
            };
            // (On a display's planes, a fade in which the video goes from its plane keeps the
            // slide that was over it and paints only the new picture: `video_leaves_plane`.)
            #[cfg(target_os = "linux")]
            let leaves = self.targets[index].fade.is_none() && self.video_leaves(index, frame, kept);
            #[cfg(not(target_os = "linux"))]
            let leaves = false;
            // (And one in which another video takes its place paints only the new slide's part,
            // to lie over the new video's plane: `video_follows_on_plane`.)
            #[cfg(target_os = "linux")]
            let follows = self.video_follows_on_plane(index, frame);
            #[cfg(not(target_os = "linux"))]
            let follows = false;
            #[cfg(target_os = "linux")]
            let clear = self.fades_clear_on_planes(index);
            #[cfg(not(target_os = "linux"))]
            let clear = false;
            if follows {
                wanted.push(Wanted { scene: self.over_part(id, frame, w, h), w, h, see_through: true });
            } else if leaves {
                wanted.push(Wanted { scene, w, h, see_through: false });
            } else if kept.is_some_and(|from| fades_over_video(self.over_video_road(id, frame, from, w, h))) {
                wanted.push(Wanted { scene: self.over_part(id, frame, w, h), w, h, see_through: true });
            } else if self.sides_kept(see_through && !clear) {
                let target = &self.targets[index];
                let from = match &target.fade {
                    Some(fade) => Some(fade_start(&fade.from, &fade.to, amount.unwrap_or(1.0), new_picture)),
                    None => target.shown.as_ref(),
                };
                // (A see-through screen's on a display's planes are painted on clear.)
                wanted.extend(from.map(|from| Wanted { scene: from.clone(), w, h, see_through: clear }));
                wanted.push(Wanted { scene, w, h, see_through: clear });
            }
        }
        // The operator's preview of what the audience sees, drawn whole: fading as the windows
        // do, from the picture it shows.
        // (Not one that comes too soon after the last while a video plays: `preview_parts`.)
        let too_soon = !new_picture && preview_too_soon(self.plays_video(), self.previewed_at[0].elapsed());
        if which == Which::All && self.preview_targets.len() >= 2 && !too_soon && !copies_preview() {
            let (w, h) = self.preview_size();
            let looking = self.preview_audience();
            let as_if_on = Frame { enabled: true, ..frame.clone() };
            let frame = &as_if_on;
            let from = match &self.preview_fade {
                Some(fade) => Some(&fade.to),
                None => self.preview_shown.as_ref(),
            };
            let kept = match &self.preview_fade {
                Some(Fade { over: Some(over), .. }) => Some(&over.to),
                Some(_) => None,
                None => self.steady.iter().find(|steady| steady.id == looking && steady.size == (w, h)),
            };
            match from.filter(|_| new_picture && fading).cloned() {
                None => wanted.push(Wanted { scene: self.scene_for(looking, frame, w, h), w, h, see_through: false }),
                Some(_)
                    if kept.is_some_and(|from| fades_over_video(self.over_video_road(looking, frame, from, w, h))) =>
                {
                    wanted.push(Wanted { scene: self.over_part(looking, frame, w, h), w, h, see_through: true });
                }
                Some(from) if self.sides_kept(self.see_through(looking).is_some()) => {
                    wanted.push(Wanted { scene: from, w, h, see_through: false });
                    wanted.push(Wanted { scene: self.scene_for(looking, frame, w, h), w, h, see_through: false });
                }
                Some(_) => {}
            }
        }
        wanted
    }

    /// The part of what a screen shows that lies over its media, as `split_side` has it painted
    /// on clear.
    fn over_part(&mut self, id: Uuid, frame: &Frame, w: u32, h: u32) -> vello::Scene {
        self.show_with(id, frame, |fonts, layers, theme| sp_render::build_layer_parts(fonts, layers, theme, w, h)).over
    }

    /// Where slides are painted on a thread of their own: has the slide after the one on screen
    /// painted there now, as each window and the operator's preview will show it, so that it is
    /// finished when the operator goes on to it: whole, or, where the slide on screen is kept
    /// over a playing video, the part of the next that will be kept over it. Not while the
    /// slide on screen still moves by itself.
    ///
    /// With nothing on screen, the same for the slide Next would put there
    /// (`OutputMsg::PaintAhead`): its first picture is then as quick as the next ones'.
    ///
    /// On a display's planes, while a video is opening (`OutputMsg::VideoOpening`: the frame
    /// does not hold it yet, and no other video plays), the part of the slide on screen that
    /// will be kept over the video is painted there too: the video's first picture then finds
    /// it finished. Painted when that picture came, it kept the picture waiting 125 ms on a
    /// Raspberry Pi 4.
    fn paint_next_ahead(&mut self) {
        let from_empty = if self.frame.slide.is_none() { self.ahead.take() } else { None };
        let next = self.frame.next.clone().or_else(|| from_empty.as_ref().map(|ahead| ahead.slide.clone()));
        self.paint_ahead(next, from_empty.as_deref());
        // (Not kept when building its picture panicked: the screens start again without it.)
        if from_empty.is_some() {
            self.ahead = from_empty;
        }
    }

    /// [`Output::paint_next_ahead`], for the slide `next`: the one after the one on screen, or
    /// the one that goes on an empty screen, dressed as it says (`from_empty`).
    fn paint_ahead(&mut self, next: Option<Arc<Slide>>, from_empty: Option<&Ahead>) {
        #[cfg(target_os = "linux")]
        let onto_planes = self.video_would_go_onto_planes();
        #[cfg(not(target_os = "linux"))]
        let onto_planes = false;
        let another_plays = self.frame.video.is_some();
        let opening = paints_for_opening(self.video_opening, self.video_picture.is_some(), another_plays, onto_planes);
        if next.is_none() && !opening {
            return;
        }
        if self.owed.is_some() || self.no_waiting || !self.frame.enabled {
            return;
        }
        if self.building() || self.scrolling() || self.marks_move() {
            return;
        }
        let asking = Instant::now();
        let mut frame = Frame {
            slide: next.clone(),
            next: None,
            build_step: 0,
            build_finished: false,
            end_mark: None,
            ..self.frame.clone()
        };
        if let Some(ahead) = from_empty {
            frame.theme = ahead.theme.clone();
            frame.version = ahead.version;
            frame.about = ahead.about.clone();
            frame.end_mark = ahead.end_mark;
            frame.words_hidden = false;
        }
        // Each place: its screen, its size, whether it is see-through, and whether a fade under
        // way there ends with its slide kept over the video.
        let over = |fade: &Option<Fade>| fade.as_ref().is_some_and(|fade| fade.over.is_some());
        let mut places: Vec<(Uuid, u32, u32, bool, bool)> = (self.targets.iter())
            .filter(|target| !self.is_stage(target.id) && self.window_fill(target.id).is_none())
            .map(|target| (target.id, target.wide(), target.high(), over(&target.fade)))
            .map(|(id, w, h, over)| (id, w, h, self.see_through(id).is_some(), over))
            .collect();
        if self.preview_targets.len() >= 2 && !copies_preview() {
            let (w, h) = self.preview_size();
            places.push((self.preview_audience(), w, h, false, over(&self.preview_fade)));
        }
        let over_video = self.plays_video() || self.video_picture.is_some();
        self.painter.prepare_anew(true);
        if opening {
            let shown = self.frame.clone();
            let screens: Vec<(Uuid, u32, u32)> =
                self.targets.iter().map(|target| (target.id, target.wide(), target.high())).collect();
            for (id, w, h) in screens {
                let over = self.over_part(id, &shown, w, h);
                self.painter.prepare_ahead(&over, w, h, true);
            }
        }
        if next.is_none() {
            self.held.since(Part::Scene, For::Nothing, asking);
            return;
        }
        // The copyright line that goes on with it lies over it meanwhile, as it then will.
        if let Some(ahead) = from_empty {
            let line = std::mem::replace(&mut self.overlay.copyright, ahead.copyright.clone());
            self.line_before_ahead = Some(line);
            self.panic_aid(PanicPlace::Ahead);
        }
        for (id, w, h, see_through, over) in places {
            if !over_video {
                let scene = self.scene_for(id, &frame, w, h);
                self.painter.prepare_ahead(&scene, w, h, see_through);
            } else if self.steady_allowed(id, &frame)
                && (over || self.steady.iter().any(|steady| steady.id == id && steady.size == (w, h)))
            {
                let over = self.over_part(id, &frame, w, h);
                self.painter.prepare_ahead(&over, w, h, true);
            }
        }
        self.put_line_back();
        self.held.since(Part::Scene, For::Nothing, asking);
    }

    /// The overlay's own copyright line again, after a slide's picture was asked for ahead with
    /// the line that goes on with it (`paint_ahead`; or once the screens start again or get
    /// another graphics device, should building that picture have panicked).
    fn put_line_back(&mut self) {
        if let Some(line) = self.line_before_ahead.take() {
            self.overlay.copyright = line;
        }
    }

    /// The size of the live preview's textures.
    fn preview_size(&self) -> (u32, u32) {
        preview_size_of(&self.preview_targets).unwrap_or(LIVE_PREVIEW_SIZE)
    }

    /// Draws the audience picture small for the operator's window, as the screens show it: a
    /// new picture fades in as theirs does; a playing video's pictures are drawn at most thirty
    /// times a second. While the audience screens are switched off, which leaves them black, the
    /// preview goes on showing what they would show, the video playing (the window says over
    /// it that they are off): the operator sees what goes up when they are switched on again.
    ///
    /// `ask` says which of the two pictures the drawing is for: the audience's (the phone
    /// pages' too), and that of the stage screen the operator's preview looks at, if it looks
    /// at one (`draw_stage_preview`); see `preview_parts` for which are drawn.
    ///
    /// `whole` says anything may have changed. Without it only a playing video's picture has,
    /// and the slide over it is drawn from a texture of the preview's size laid over the
    /// video's picture, as a screen's is (`steady_scene`), not laid out and drawn again for
    /// every picture: on an Intel Mac, where the processor runs the renderer's early stages,
    /// that was most of what a video behind words cost.
    ///
    /// No screen waits for it: while the graphics are still at work on the preview's pictures
    /// before this one, it is left out and owed ([`Why::Behind`]).
    fn draw_live_preview(&mut self, frame: &Frame, ask: PreviewAsk, whole: bool) {
        // A screens-only copy's preview is the audience window's own picture, copied small as
        // each is painted (`copy_preview_from`), never painted a second time.
        if self.preview_targets.len() < 2 || copies_preview() {
            return;
        }
        // The stage's picture has the time of now, once it is drawn: now, or when there is room for
        // it (`preview_debts`). (Any other may be left out for coming too soon: `preview_parts`.)
        if ask.stage && (ask.for_time || ask.new_picture) {
            self.seconds.preview = second_now();
        }
        let shown = self.live_preview.shown_in_window.load(std::sync::atomic::Ordering::Acquire);
        let since_last = self.previewed_at.map(|at| at.elapsed());
        let (audience, stage) = preview_parts(&ask, self.plays_video(), since_last, shown);
        if !audience && !stage {
            return;
        }
        let room = self.preview_has_room();
        let before = self.painter.set_aside(true);
        if stage && room {
            self.draw_stage_preview(frame);
        } else if stage {
            self.preview_left_out(true, whole);
        }
        if audience {
            self.draw_audience_preview(frame, &ask, whole, room);
        }
        self.painter.set_aside(before);
        if room && let Some(since) = self.preview_behind.take().filter(|since| since.elapsed() >= PREVIEW_LATE) {
            let ms = since.elapsed().as_millis();
            crate::applog::event(
                "output",
                &format!("The operator's preview comes {ms} ms late: the graphics were busy. No screen waited for it"),
            );
        }
    }

    /// Whether the live preview may be drawn now with nobody waiting for it: the graphics have
    /// finished its pictures before this one. Always, where they work pictures out by themselves
    /// (`Painter::set_aside`). Only asks, never waits.
    fn preview_has_room(&self) -> bool {
        let since = self.started.elapsed();
        !self.pretend_busy.is_some_and(|(from, to)| (from..to).contains(&since))
            && self.painter.room_aside(&self.device)
    }

    /// Notes a picture of the live preview there was no room for: it is owed. One that is only a
    /// playing video's next picture (not `whole`) is owed later: the video's next one normally
    /// takes its place, for far less than a debt costs, which is drawn whole.
    fn preview_left_out(&mut self, stage: bool, whole: bool) {
        let now = Instant::now();
        self.preview_behind.get_or_insert(now);
        let after = if whole { debt::BEHIND_AGAIN_AFTER } else { debt::BEHIND_A_VIDEO_AGAIN_AFTER };
        self.preview_debts[usize::from(stage)].leave_behind(after, now);
    }

    /// `draw_live_preview`'s audience picture, if there is `room` for it.
    fn draw_audience_preview(&mut self, frame: &Frame, ask: &PreviewAsk, whole: bool, room: bool) {
        let PreviewAsk { new_picture, new_slide, .. } = *ask;
        let as_if_on;
        let frame = if frame.enabled {
            frame
        } else {
            as_if_on = Frame { enabled: true, ..frame.clone() };
            &as_if_on
        };
        let (w, h) = self.preview_size();
        let looking = self.preview_audience();
        // A video's new picture during a fade: the fade goes on, towards the newer picture.
        if !new_picture && let Some(mut fade) = self.preview_fade.take() {
            // Two slides kept over the video stay as they are, the video moving under them.
            // Any other fade draws both pictures again, the newer one made with this picture.
            let holds = !whole && self.over_goes_on(&mut fade, frame);
            if !holds {
                fade.to = self.scene_for(looking, frame, w, h);
                fade.cache = None;
                fade.over = None;
            }
            self.preview_fade = Some(fade);
            return self.step_live_preview(None, room);
        }
        if !room {
            // (A fade to the picture before this one goes no further.)
            if let Some(fade) = self.preview_fade.take() {
                self.preview_shown = Some(fade.to);
            }
            return self.preview_left_out(false, whole);
        }
        // A fade the graphics had no room for as it began.
        let late = self.preview_debts[0].behind();
        let shown_before = self.preview_fade.is_some() || self.preview_shown.is_some();
        let fades = new_picture && self.fading.is_some() && shown_before;
        // (A slide that cuts in, not a drawing for live values, which may come many times a second.)
        let scene = if !whole {
            self.steady_scene(looking, frame, w, h)
        } else if new_slide && !fades && self.cuts_in_kept(looking, frame) {
            self.steady_kept(looking, frame, w, h)
        } else {
            None
        };
        let (before, kept) = match self.preview_fade.take() {
            Some(fade) => (Some(fade.to), fade.over.map(|over| over.to)),
            None => (self.preview_shown.take(), None),
        };
        match before {
            Some(from) if fades => {
                let kept = kept.or_else(|| self.take_steady_before(looking, w, h));
                let before = Before { scene: &from, painted: None };
                let over = self.sides_over_video(For::Preview, looking, frame, kept, before, (w, h));
                let scene = self.faded_to(scene, over.as_ref(), (looking, w, h), frame);
                let cache = if over.is_some() {
                    None
                } else {
                    let sides = Sides { from: before, to: &scene };
                    self.cache_sides(For::Preview, self.see_through(looking).is_some(), false, sides, w, h)
                };
                // Late, and with nothing kept to fade with: every step would paint both slides,
                // on graphics that are behind already.
                if late && cache.is_none() && over.is_none() {
                    let painted = self.paint_live_preview(Draw::Scene(&scene), Pace::Whole);
                    self.preview_shown = Some(if painted { scene } else { from });
                    return;
                }
                self.preview_fade = Some(Fade { from, to: scene, cache, over, leaves: None, waits_for_video: false });
                self.step_live_preview((!late).then_some(0.0), true);
            }
            // A picture that was not painted is not the one the preview shows.
            before => {
                let scene = scene.unwrap_or_else(|| self.scene_for(looking, frame, w, h));
                let painted = self.paint_live_preview(Draw::Scene(&scene), Pace::Whole);
                self.preview_shown = if painted { Some(scene) } else { before };
            }
        }
    }

    /// Moves a fade in the live preview on to `amount` (as far as the screens' fade has got
    /// when `None`); at the end it shows the whole new picture. With no `room` for it
    /// (`preview_has_room`) a step is left out, as the next takes its place, and the last is owed.
    fn step_live_preview(&mut self, amount: Option<f32>, room: bool) {
        let Some(fade) = self.preview_fade.take() else { return };
        let amount =
            amount.unwrap_or_else(|| self.fading.map_or(1.0, |(started, look)| fade_amount(started, look.duration())));
        if !room {
            self.preview_fade = Some(fade);
            if amount >= 1.0 {
                self.preview_left_out(false, true);
            }
            return;
        }
        if amount >= 1.0 {
            // (Two slides kept over a video end on the new one's texture over the video, which
            // is then the slide kept there: the slide is not drawn again.)
            let painted = match fade.over_ended() {
                Some(ended) => self.paint_live_preview(ended, Pace::Whole),
                None => self.paint_live_preview(Draw::Scene(&fade.to), Pace::Whole),
            };
            let Fade { from, to, over, .. } = fade;
            if painted && let Some(over) = over {
                self.keep_steady(over.to);
            }
            self.preview_shown = Some(if painted { to } else { from });
            return;
        }
        let (w, h) = self.preview_size();
        let look = self.fading.map_or(sp_model::Transition::default(), |(_, look)| look);
        if let Some(plain) = fade.plain(look, amount) {
            self.paint_live_preview(plain, Pace::Step);
        } else {
            let mixing = Instant::now();
            let mixed = fade.mixed(look, amount, w, h);
            self.held.since(Part::Scene, For::Preview, mixing);
            self.paint_live_preview(Draw::Scene(&mixed), Pace::Step);
        }
        self.preview_fade = Some(fade);
    }

    /// Paints a picture into the back texture and tells Remote Control and the operator's window
    /// when they are listening for new pictures. Returns true when the picture was painted.
    fn paint_live_preview(&mut self, draw: Draw<'_>, pace: Pace) -> bool {
        self.paint_preview_of(draw, false, pace)
    }

    /// The same, into the audience's pair of textures, or with `stage` into the pair after it,
    /// which holds the picture of the stage screen the operator's preview looks at.
    fn paint_preview_of(&mut self, draw: Draw<'_>, stage: bool, pace: Pace) -> bool {
        self.previewed_at[usize::from(stage)] = Instant::now();
        if self.round.slow || self.round.preview_slow {
            self.preview_debts[usize::from(stage)].hear(Err(Why::Slow), pace, Instant::now());
            return false;
        }
        let (w, h) = self.preview_size();
        let (front, first) =
            if stage { (self.live_preview.newest_stage().0, 2) } else { (self.live_preview.newest().0, 0) };
        let back = 1 - front.min(1);
        let Some(target) = self.preview_targets.get(first + back).cloned() else { return false };
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let before = self.painter.set_aside(true);
        let painted = match draw {
            Draw::Scene(scene) | Draw::Laid(scene) => self.paint(scene, &view, w, h, false, For::Preview),
            Draw::Blend(from, to, weights) => {
                let blending = Instant::now();
                let drawn = self
                    .blend
                    .as_ref()
                    .is_some_and(|blend| blend.draw(&self.device, &self.queue, from, to, weights, &target));
                self.held.since(Part::Paint, For::Preview, blending);
                if drawn {
                    Ok(())
                } else {
                    Err(sp_render::PaintError::Failed("the fade's pictures are not the preview's size".to_owned()))
                }
            }
            Draw::Over(from, to, weights, of, _) => self.paint_over_video(from, to, weights, of, &target, For::Preview),
            // (Never the preview's: its fades keep nothing for a display's planes.)
            Draw::Leave(_, to, _) => self.paint(to.scene(), &view, w, h, false, For::Preview),
        };
        self.painter.set_aside(before);
        if let Err(e) = painted {
            self.preview_debts[usize::from(stage)].hear(Err(Why::of(&e)), pace, Instant::now());
            return false;
        }
        crate::gpu_finish::handed(&self.device, &self.queue, "the operator's preview");
        self.preview_debts[usize::from(stage)].hear(Ok(()), pace, Instant::now());
        let (_, wake) = self.live_preview.painted(back, stage, stage == self.previews_stage());
        // Whatever moved (a video, a build, scrolling words, a timer), the window that shows
        // the preview is woken for each picture of it (see `LivePreview::painted`).
        if wake && let Some(wake) = &self.waker {
            let waking = Instant::now();
            wake();
            self.held.since(Part::Wake, For::Preview, waking);
        }
        true
    }

    /// Whether the live preview looks at a stage screen (see `OutputMsg::PreviewScreen`).
    fn previews_stage(&self) -> bool {
        self.preview_screen.is_some_and(|id| self.is_stage(id))
    }

    /// Every screen a picture is painted for: in a window, on a display, over NDI or DeckLink,
    /// and the one the operator's preview is painted for, which may be the only one (a service
    /// prepared on a laptop).
    fn audience_painted(&self) -> impl Iterator<Item = Uuid> + '_ {
        let preview = (self.preview_targets.len() >= 2 && !copies_preview()).then(|| self.preview_audience());
        (self.targets.iter().map(|target| target.id))
            .chain(self.ndi.iter().map(|(id, _)| *id))
            .chain(self.decklink.iter().map(|(id, _)| *id))
            .chain(preview)
    }

    /// The screen the audience's preview picture is drawn for: the audience screen looked at,
    /// or what the room sees (nil), which it also is while a stage screen is looked at.
    fn preview_audience(&self) -> Uuid {
        self.preview_screen.filter(|id| !self.is_stage(*id)).unwrap_or(Uuid::nil())
    }

    /// Draws the stage screen the operator's preview looks at, as that screen is drawn, into
    /// its own pair of preview textures (see [`LivePreview`]); nothing when it looks at none.
    /// A stage screen changes at once, and so does the preview of one: no fade of its own (a
    /// picture of a fading screen in its layout shows the fade, step by step).
    fn draw_stage_preview(&mut self, frame: &Frame) {
        let Some(id) = self.preview_screen.filter(|id| self.is_stage(*id)) else { return };
        if self.preview_targets.len() < 4 {
            return;
        }
        let as_if_on;
        let frame = if frame.enabled {
            frame
        } else {
            as_if_on = Frame { enabled: true, ..frame.clone() };
            &as_if_on
        };
        let (w, h) = self.preview_size();
        let scene = self.scene_for(id, frame, w, h);
        self.paint_preview_of(Draw::Scene(&scene), true, Pace::Whole);
    }

    /// Whether a drawing of the screens starts a fade in a window, from what the window shows
    /// (or, cutting a fade short, from what `fade_start` gives): a new picture does, with a look
    /// that takes time, over a picture shown before. Stage screens change at once: the people
    /// on stage need the words now. So does a key with no fill to follow, which is black, and a
    /// screen switched off, whatever it showed or was fading to; a key in a window is shown with
    /// its fill's, and keeps nothing of its own.
    fn window_fades(&self, index: usize, new_picture: bool) -> bool {
        let Some(target) = self.targets.get(index) else { return false };
        let at_once = self.dark.contains(&target.id) || self.is_stage(target.id) || self.key_of(target.id).is_some();
        new_picture
            && self.look.duration() > 0.0
            && !at_once
            && self.window_fill(target.id).is_none()
            && (target.fade.is_some() || target.shown.is_some())
    }

    /// Whether every change on the screens is a cut, whatever transition is set. In software the
    /// steps of a fade are handed over faster than they are drawn, and the old picture stayed up
    /// meanwhile: 3 to 4.5 s after a Clear of a picture or words on one PC, and under 1 s with a
    /// cut. The setting stays as it was chosen.
    fn only_cuts(&self) -> bool {
        self.cuts_only || self.drawn_in_software
    }

    fn draw_now(&mut self, new_picture: bool, which: Which<'_>) {
        if which == Which::All {
            // (Before anything is built of it: one that ends meanwhile is drawn once more.)
            self.build_unfinished = self.build_moves();
            // An ordinary frame can carry the latest value text without a second drawing.
            if let Some(changed) = self.take_live_value_changes() {
                self.trace_values_came(&changed);
            }
        }
        if self.only_cuts() {
            let would_fade = self.drawn_in_software && new_picture && self.look.duration() > 0.0;
            if would_fade && !std::mem::replace(&mut self.software_said, true) {
                crate::applog::event("output", SOFTWARE_CUTS);
            }
            self.look = sp_model::Transition::of(sp_model::TransitionKind::Cut);
        }
        if which == Which::All {
            self.panic_aid(PanicPlace::Draw);
            crate::graphics_lost::aid(&self.device, crate::graphics_lost::Place::Screens);
        }
        // The pictures shown until now make room for the new one's in the renderer's texture.
        if new_picture {
            self.painter.something_new();
            // A fade starts from what is shown, whose pictures must stand still: the next
            // picture of each box's video gets a texture of its own, and the ones after that,
            // in the fade and past it, are written into that one. Every fade (a window's, the
            // preview's, NDI's, DeckLink's) is set up in a drawing of a new picture, one that
            // cuts another short too, and no picture is taken between here and there.
            if self.look.duration() > 0.0 {
                self.box_pictures.start_anew();
            }
        }
        if which == Which::All {
            if let Some(line) = self.slide_changes.follow(self.frame.video.as_ref()) {
                crate::applog::event("video", &line);
            }
            if new_picture {
                let lasts = Duration::from_secs_f32(self.look.duration().max(0.0));
                self.slide_changes.changed(self.drawing_asked, lasts);
            }
        }
        self.round.begin();
        // The time the windows are drawn with (NDI's and the preview's are noted where they are
        // drawn), read before anything is built of it.
        let second = second_now();
        if which == Which::All {
            self.seconds.audience = second;
        }
        if which.takes_stages(self.targets.iter().map(|target| target.id).filter(|id| self.is_stage(*id))) {
            self.seconds.windows = second;
        }
        // Cheap copies: the picture and the slide are shared, not duplicated.
        let frame = self.frame.clone();
        // A whole drawing is made for anything that could change a slide: the slides kept over
        // a video are made again from what is shown now.
        // (Those kept until now are what a fade to the next slide starts from.)
        if which == Which::All {
            self.steady_before = std::mem::take(&mut self.steady);
            // (The last live input's picture isn't kept after it.)
            if let Some(pass) = self.media_pass.as_mut().filter(|_| frame.ndi_media.is_none()) {
                pass.let_go();
            }
        }
        #[cfg(target_os = "linux")]
        if which == Which::All {
            self.say_video_road(&frame);
        }
        // How far a fade already under way has got, before the clock is started again.
        let amount = self.fading.map(|(started, look)| fade_amount(started, look.duration()));
        self.windows_behind = Some(Behind { new_picture, amount });
        // The NDI and DeckLink pictures fade as the windows do: a new picture's fades are set
        // up here, and its steps draw them (`fade_step`); what changes at once is drawn now. A
        // stage screen's is: its own words are the new ones, and its picture of a screen whose
        // window is about to fade is the one that fade starts from (`screen_pictures`), which
        // the fade's steps then take through the mix, as they do a stage screen's window.
        let ndi_fading = which == Which::All && self.begin_ndi_fades(&frame, new_picture, amount);
        if let Which::Only { screens, .. } = which {
            if !screens.is_empty() {
                if self.ndi_waiting() {
                    self.ndi_live_values_owed.extend(screens.iter().copied());
                } else {
                    self.send_ndi_of(&frame, NdiChange::Any, which, &[]);
                }
            }
        } else {
            self.send_ndi_of(&frame, NdiChange::Any, which, &[]);
        }
        self.capture(&frame);
        let mut fading = false;
        // The stage screens are drawn after the others, with the fade's clock started: a stage
        // screen may show another screen's picture, which is then the one of this drawing.
        let mut order: Vec<usize> = (0..self.targets.len()).collect();
        order.sort_by_key(|&index| self.is_stage(self.targets[index].id));
        let mut clock_started = false;
        // Whether a new picture cut in on a display's planes was noted for the log.
        #[cfg(target_os = "linux")]
        let mut cut_noted = false;
        for index in order {
            let (id, w, h) = {
                let target = &self.targets[index];
                (target.id, target.wide(), target.high())
            };
            if !clock_started && self.is_stage(id) {
                self.finish_ndi_sides(&frame);
                self.set_fading((fading || ndi_fading).then(|| (Instant::now(), self.look)));
                self.windows_behind = None;
                clock_started = true;
            }
            // A key in a window is shown when its fill's window is, from that picture, fade
            // and all (see `present_keys_of`); it keeps nothing of its own.
            if self.window_fill(id).is_some() {
                let target = &mut self.targets[index];
                (target.shown, target.fade) = (None, None);
                continue;
            }
            if !which.takes_screen(id, self.drawing_motion().shows_video(id), self.is_stage(id))
                && (matches!(which, Which::Only { .. }) || self.targets[index].may_be_left_out(Instant::now()))
            {
                continue;
            }
            // What the window's pictures held of the room's code until now. A whole drawing
            // builds them all anew, so what they hold is noted anew from here; any other may
            // show a slide kept over a video since then, and keeps what was noted (`CodeKept`).
            let code_before = std::mem::take(&mut self.targets[index].code);
            if which != Which::All {
                self.targets[index].code.built = code_before.built;
            }
            let fades = self.window_fades(index, new_picture);
            // On a display's planes, a whole drawing that would show the very slide the screen
            // keeps over the video on its plane keeps that slide: nothing is painted, and no
            // fade from the slide to itself is begun.
            #[cfg(target_os = "linux")]
            let stands = which == Which::All && self.slide_stands_over_video(index, &frame, true);
            #[cfg(target_os = "linux")]
            let fades = {
                if let Some(kept) = stands.then(|| self.take_steady_before(id, w, h)).flatten() {
                    self.keep_steady(kept);
                }
                fades && !stands
            };
            // A screen that shows the video on a display plane of its own keeps the slide over
            // it in a whole drawing too (a new slide that cuts in): painted whole, the picture
            // would leave the plane for this one drawing and come back with the next.
            #[cfg(target_os = "linux")]
            let on_plane = which == Which::All && !fades && self.keeps_video_on_plane(index, &frame);
            #[cfg(not(target_os = "linux"))]
            let on_plane = false;
            #[cfg(target_os = "linux")]
            let planes = matches!(self.targets[index].onto, Onto::Planes(_));
            #[cfg(not(target_os = "linux"))]
            let planes = false;
            let cuts_in = which == Which::All && new_picture && !fades && !planes && self.cuts_in_kept(id, &frame);
            let steady = if on_plane || cuts_in {
                self.steady_kept(id, &frame, w, h)
            } else if which == Which::All {
                None
            } else {
                self.steady_scene(id, &frame, w, h).or_else(|| self.steady_input(id, &frame, w, h))
            };
            let laid = steady.is_some();
            // (A fade over the video may do without the whole scene: `faded_to`. On a display's
            // planes, one in which the video goes needs it.)
            let scene = match steady {
                None if fades && !planes => None,
                None => Some(self.scene_for(id, &frame, w, h)),
                steady => steady,
            };
            // On a display's planes, a dissolve in which another video takes the place of the
            // one on the screen's plane starts from what the screen showed, kept whole.
            #[cfg(target_os = "linux")]
            let follows = fades && self.video_follows_on_plane(index, &frame);
            #[cfg(not(target_os = "linux"))]
            let follows = false;
            // What the next fade starts from: the last whole picture, or for a fade cut short,
            // one of its two whole pictures.
            let target = &mut self.targets[index];
            // With no fade under way, the window's texture holds that last whole picture as it
            // was painted (a picture that could not be painted left it as it was, and so did
            // one that reached no window), and a cached fade starts from a copy of it.
            let painted = (target.fade.is_none() && target.shown.is_some() && target.in_texture())
                .then(|| target.texture.clone());
            // (A fade over a video cut short by a new picture hands on the slide it was going to,
            // in its texture, as the side the next fade starts from.)
            let (before, kept) = match target.fade.take() {
                Some(fade) => {
                    let kept = fade.over.filter(|_| new_picture).map(|over| over.to);
                    (Some(fade_start(fade.from, fade.to, amount.unwrap_or(1.0), new_picture)), kept)
                }
                None => (target.shown.take(), None),
            };
            match before {
                Some(from) if fades => {
                    // (Until the fade's last picture, the window's is a mix with the one before.)
                    self.targets[index].code.before = code_before.all();
                    let see_through = self.see_through(id).is_some();
                    let kept = kept.or_else(|| self.take_steady_before(id, w, h));
                    // On a display's planes, a video that goes in the fade stays on its own
                    // plane until the fade has ended, under the two pictures of the fade, kept.
                    #[cfg(target_os = "linux")]
                    let (kept, leaves) = match &scene {
                        Some(scene) if !follows => self.video_leaves_plane(index, &frame, kept, scene),
                        _ => (kept, None),
                    };
                    #[cfg(not(target_os = "linux"))]
                    let leaves = None;
                    let before = Before { scene: &from, painted: painted.as_ref() };
                    let over = match leaves {
                        Some(_) => None,
                        None if follows => None,
                        None => self.sides_over_video(For::Window(id), id, &frame, kept, before, (w, h)),
                    };
                    let scene = self.faded_to(scene, over.as_ref(), (id, w, h), &frame);
                    let cache = if over.is_some() || leaves.is_some() || follows {
                        None
                    } else {
                        let sides = Sides { from: before, to: &scene };
                        // A see-through screen on a display's planes keeps its sides too,
                        // painted on clear: the planes fade them by their alphas.
                        #[cfg(target_os = "linux")]
                        let clear = self.fades_clear_on_planes(index);
                        #[cfg(not(target_os = "linux"))]
                        let clear = false;
                        self.cache_sides(For::Window(id), see_through && !clear, clear, sides, w, h)
                    };
                    self.targets[index].fade =
                        Some(Fade { from, to: scene, cache, over, leaves, waits_for_video: follows });
                    fading = true;
                }
                // A picture that could not be painted was never shown: the next fade starts
                // from the one that was.
                before => {
                    let scene = scene.unwrap_or_else(|| self.scene_for(id, &frame, w, h));
                    let draw = if laid { Draw::Laid(&scene) } else { Draw::Scene(&scene) };
                    #[cfg(target_os = "linux")]
                    let asked_before = self.planes_asked(index);
                    let painted = self.present_draw(index, draw, Pace::Whole).is_ok();
                    // (On a display's planes: a new picture cut in, for its line in the log
                    // once the display says when it showed it; the first screen's only. A
                    // drawing of what the display shows already asks the display for nothing,
                    // and is no cut: `note_cut`.)
                    #[cfg(target_os = "linux")]
                    if painted && new_picture && which == Which::All && !stands && !cut_noted {
                        cut_noted = self.note_cut(index, asked_before);
                    }
                    self.targets[index].shown = if painted { Some(scene) } else { before };
                    // (A picture not shown leaves the one before up, with what it held.)
                    if !painted {
                        self.targets[index].code.before = code_before.all();
                    }
                }
            }
        }
        if !clock_started {
            self.finish_ndi_sides(&frame);
            self.set_fading((fading || ndi_fading).then(|| (Instant::now(), self.look)));
        }
        self.windows_behind = None;
        // The preview follows, fading if the screens do.
        // (With the audience screens off no screen shows the video, and the preview still does.)
        let off_plays = !frame.enabled && self.plays_video();
        let only_some = matches!(which, Which::Only { .. });
        let (audience, stage) = if let Which::Only { audience, stage, .. } = which {
            (audience, stage)
        } else {
            let audience =
                preview_follows(which, self.drawing_motion().shows_video(self.preview_audience()) || off_plays, false);
            let stage = self
                .preview_screen
                .filter(|id| self.is_stage(*id))
                .is_some_and(|id| preview_follows(which, self.drawing_motion().shows_video(id) || off_plays, true));
            (audience, stage)
        };
        if audience || stage {
            // (A drawing that draws the stage screens for the time is for the time here too.)
            let for_time = which != Which::Moving;
            let ask = PreviewAsk {
                new_picture: new_picture || only_some,
                new_slide: new_picture && !only_some,
                audience,
                stage,
                for_time,
            };
            self.draw_live_preview(&frame, ask, which == Which::All || only_some);
        }
        // The slides kept before this drawing that no fade took are let go.
        self.steady_before.clear();
        self.over_moved = false;
        if fading || ndi_fading {
            self.fade_step();
        }
        // (What a screen showed with a video that left, kept for a dissolve: no fade took it.)
        #[cfg(target_os = "linux")]
        if which == Which::All && self.fading.is_none() {
            self.left.clear();
        }
        self.end_round();
        if let Some(came) = self.values_came.take() {
            let (took, now) = (came.elapsed().as_secs_f64() * 1000.0, crate::live_values::now_ms());
            let [windows, ndi, preview] = std::mem::take(&mut self.values_paints);
            eprintln!(
                "trace live values: handed to the screens {took:.1} ms after they came, at {now} ms; pictures painted: \
                 {windows} for windows, {ndi} for NDI and DeckLink, {preview} for the preview"
            );
        }
    }

    /// Paints one picture of the drawing under way, on clear for a see-through screen (else on
    /// black), and notes how it went. Callers ask first whether the GPU has been too slow with
    /// a picture of this drawing (`round.slow`) and do not ask for theirs then: a GPU that is
    /// stuck holds the thread for one wait, not for one wait for every window.
    fn paint(
        &mut self,
        scene: &vello::Scene,
        view: &wgpu::TextureView,
        w: u32,
        h: u32,
        see_through: bool,
        what: For,
    ) -> Result<(), sp_render::PaintError> {
        // Testing aid: SOFTPRESENTER_GPU_TOO_SLOW (see `PretendSlow`).
        let pretending =
            self.pretend_slow.as_ref().is_some_and(|slow| slow.left > 0 && self.started.elapsed() >= slow.after);
        if self.pretend_slow.is_some() {
            self.painter.wait_at_most(pretending.then_some(Duration::ZERO));
        }
        if self.values_came.is_some() {
            let at = match what {
                For::Ndi(_) => 1,
                For::Preview => 2,
                _ => 0,
            };
            self.values_paints[at] += 1;
        }
        let painting = Instant::now();
        let painted = if see_through {
            self.painter.paint_see_through(&self.device, &self.queue, scene, view, w, h)
        } else {
            self.painter.paint(&self.device, &self.queue, scene, view, w, h)
        };
        self.held.since(Part::Paint, what, painting);
        self.say_left_to_gpu();
        self.paint_noted(pretending, &painted);
        painted
    }

    /// Where the screens' slides are painted on the processor (a Raspberry Pi): says in the log
    /// why a picture was painted by the GPU's renderer instead, once for each reason as it
    /// comes, not for every picture of a playing video.
    fn say_left_to_gpu(&mut self) {
        if let Some(why) = self.painter.take_left_to_gpu() {
            crate::applog::event("output", &format!("A picture was painted on the GPU, not on the processor: {why}"));
        }
    }

    /// Where the screens' slides are painted on the processor: says in the log, each minute
    /// something was drawn, how many pictures were painted so far, on which thread, and how
    /// many were left to the GPU's renderer.
    fn say_processor_paints(&mut self) {
        if !self.painter.paints_on_processor() {
            return;
        }
        let (handed, here_took, left) = self.painter.processor_paints();
        let (ahead, painted, there_took) = self.painter.worker_paints();
        let here = handed.saturating_sub(ahead);
        let each = |took: Duration, of: u64| took.as_secs_f64() * 1000.0 / of.max(1) as f64;
        crate::applog::event(
            "output",
            &format!(
                "Painted on the processor so far: {handed} pictures shown, {ahead} of them painted ahead on the \
                 slide painter's thread (which painted {painted}, {:.1} ms each) and {here} on the screens' thread \
                 ({:.1} ms each); {left} left to the GPU",
                each(there_took, painted),
                each(here_took, here),
            ),
        );
    }

    /// Notes how one painting went: a picture that was given up counts against a pretended slow
    /// GPU, is kept for saying what held up an NDI picture, and the drawing under way hears of
    /// any trouble. (Of the live preview's only for the preview: the screens are asked for theirs
    /// all the same.)
    fn paint_noted<T>(&mut self, pretending: bool, painted: &Result<T, sp_render::PaintError>) {
        let too_slow = painted.as_ref().is_err_and(sp_render::PaintError::worth_trying_again);
        if too_slow {
            self.held.happened(Instant::now(), Happened::GpuTooSlow);
        }
        // Only a picture that was given up counts: one drawn before is not waited for.
        if pretending
            && too_slow
            && let Some(slow) = &mut self.pretend_slow
        {
            slow.left -= 1;
        }
        if self.painter.is_aside() {
            self.round.preview_slow |= too_slow;
        } else {
            self.round.note(&painted.as_ref().map(|_| ()).map_err(Clone::clone));
        }
    }

    /// Whether the GPU was too slow in this drawing for what is painted now to be asked for: with a
    /// picture of a screen, or, for the operator's preview, with one of its own. So a GPU that is
    /// stuck holds the thread for one wait for the preview, not for each picture of it.
    fn too_slow(&self) -> bool {
        self.round.slow || (self.painter.is_aside() && self.round.preview_slow)
    }

    /// Starts, starts again or ends the fade under way (in the windows, and in the NDI and
    /// DeckLink pictures), each kept for saying what a late NDI picture came during.
    fn set_fading(&mut self, fading: Option<(Instant, sp_model::Transition)>) {
        let now = Instant::now();
        if self.fading.is_some() {
            self.held.happened(now, Happened::FadeEnded);
        }
        if fading.is_some() {
            self.held.happened(now, Happened::FadeBegan);
        }
        self.fading = fading;
    }

    /// Draws the two sides of a fade once each into textures of their own, so that the fade's
    /// steps only blend them (see `Fade`); `None` when the fade should draw both slides at
    /// every step as it always did:
    /// - the switch is off (`fade_cache_wanted`);
    /// - the GPU was too slow with a picture of this drawing (the wait is not asked for again);
    /// - the screen is see-through (its pictures keep their transparency), unless it is shown
    ///   through a display's planes, which fade two such pictures themselves (`clear`);
    /// - something on the screens moves by itself: a playing video, a video or NDI picture in a
    ///   box on the slide or on the Announcements layer;
    /// - the GPU could not draw one of the pictures into a texture.
    ///
    /// The side the fade starts from is copied from the texture it is painted in already, when
    /// `sides` gives one of the size (a window's own picture), rather than painted again.
    ///
    /// A GPU that was too slow is said to the drawing under way as for any picture.
    fn cache_sides(
        &mut self,
        what: For,
        see_through: bool,
        clear: bool,
        sides: Sides<'_>,
        w: u32,
        h: u32,
    ) -> Option<(sp_render::CachedSide, sp_render::CachedSide)> {
        let Sides { from, to } = sides;
        if !self.sides_kept(see_through) {
            return None;
        }
        // (`clear`: a see-through screen on a display's planes, whose sides are painted on
        // clear, on the processor, and shown from their pixels; see `fades_clear_on_planes`.)
        if clear {
            self.caching_fade = true;
            let cached = self.cache_with(what, |painter, device, queue| {
                Ok((
                    painter.cache_whole_clear(device, queue, from.scene, w, h)?,
                    painter.cache_whole_clear(device, queue, to, w, h)?,
                ))
            });
            self.caching_fade = false;
            return cached;
        }
        self.caching_fade = true;
        self.panic_aid(PanicPlace::FadeCache);
        let cached = self.cache_with(what, |painter, device, queue| {
            let old = from.cache(painter, device, queue, w, h)?;
            Ok((old, painter.cache_whole(device, queue, to, w, h)?))
        });
        self.caching_fade = false;
        cached
    }

    /// Whether a fade starting now keeps its two sides as pictures (see `cache_sides`, which
    /// says when not). Where slides are painted on the processor every kind of fade does: one
    /// that moves or scales its pictures would have both slides painted again at each step,
    /// a few steps a second, where the kept pictures are only laid in their new places.
    fn sides_kept(&self, see_through: bool) -> bool {
        self.fade_cache
            && !self.too_slow()
            && !see_through
            && (sp_render::fade_cacheable(self.look.kind) || self.painter.paints_on_processor())
            && !self.plays_video()
            && self.video_picture.is_none()
    }

    /// Has the painter draw pictures into textures, as `paint` has it draw a picture: a GPU
    /// pretended to be slow, the time held, and how it went told to the drawing under way. `None`
    /// when it could not be done; the caller draws the picture as it always did.
    fn cache_with<T>(
        &mut self,
        what: For,
        make: impl FnOnce(&mut Painter, &wgpu::Device, &wgpu::Queue) -> Result<T, sp_render::PaintError>,
    ) -> Option<T> {
        let pretending =
            self.pretend_slow.as_ref().is_some_and(|slow| slow.left > 0 && self.started.elapsed() >= slow.after);
        if self.pretend_slow.is_some() {
            self.painter.wait_at_most(pretending.then_some(Duration::ZERO));
        }
        let caching = Instant::now();
        let made = make(&mut self.painter, &self.device, &self.queue);
        self.held.since(Part::Paint, what, caching);
        self.say_left_to_gpu();
        self.paint_noted(pretending, &made);
        made.ok()
    }

    /// Ends a drawing, of all the screens or some: tells the operator's window when something is
    /// not showing what it should, and keeps a drawing in which nothing could be shown from being
    /// followed by the next at once.
    fn end_round(&mut self) {
        #[cfg(target_os = "linux")]
        self.hand_over_for_planes();
        let debts = self.targets.iter().map(|target| target.debt).chain([self.ndi_debt]).chain(self.preview_debts);
        let worst = worst_undrawn(debts.map(Debt::told).chain([self.ndi_lost.told()]));
        let code = worst.map_or(0, |undrawn| undrawn as u8);
        if self.live_preview.undrawn.swap(code, std::sync::atomic::Ordering::AcqRel) != code {
            let told = worst.map_or("Every screen shows what it was asked to again.", Undrawn::in_words);
            crate::applog::event("output", &format!("The operator's window is told: {told}"));
            if let Some(wake) = &self.waker {
                let waking = Instant::now();
                wake();
                self.held.since(Part::Wake, For::Nothing, waking);
            }
        }
        if self.round.failed && !self.round.presented {
            let pausing = Instant::now();
            std::thread::sleep(UNDRAWN_PAUSE);
            self.held.since(Part::Pause, For::Nothing, pausing);
        }
    }

    /// Testing aid: saves what the audience screens show, once, when something is on them a few
    /// seconds after the start, to the file SOFTPRESENTER_CAPTURE_OUTPUT names
    /// (SOFTPRESENTER_CAPTURE_OUTPUT_AFTER seconds, 3 if not given). With
    /// SOFTPRESENTER_CAPTURE_OUTPUT_WHEN=<file> it is taken once that file is there, however slowly the
    /// copy started, and shows whatever was asked for before the file was made.
    fn capture(&mut self, frame: &Frame) {
        static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        let Some(path) = crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_OUTPUT") else { return };
        let after = crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_OUTPUT_AFTER").and_then(|s| s.parse().ok());
        let started = *STARTED.get_or_init(Instant::now);
        // Taken once something is on screen (a Backdrop, standing where they are black, counts).
        let showing =
            frame.slide.is_some() || frame.media.is_some() || frame.ndi_media.is_some() || self.announcement.is_some();
        // (So does a room's waiting screen.)
        let due = match crate::testing_aids::capture_set("SOFTPRESENTER_CAPTURE_OUTPUT_WHEN") {
            true => self.capture_asked,
            false => started.elapsed().as_secs_f32() >= after.unwrap_or(3.0),
        };
        if !due
            || !(showing || self.backdrop.is_some() || self.waiting.is_some())
            || CAPTURE_DONE.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        let (w, h) = NDI_SIZE;
        // The first screen's picture, as its window shows it (its look, its identify marks).
        // Testing aid: SOFTPRESENTER_CAPTURE_OUTPUT_STAGE=1 takes the first stage screen's, with
        // its pictures of other screens as their windows hold them.
        let stage = crate::testing_aids::capture_set("SOFTPRESENTER_CAPTURE_OUTPUT_STAGE");
        let first = self.targets.iter().find(|target| !stage || self.is_stage(target.id));
        let id = first.map_or(Uuid::nil(), |target| target.id);
        let behind = self.windows_behind;
        self.windows_behind = behind.filter(|_| !stage);
        let scene = self.scene_for(id, frame, w, h);
        self.windows_behind = behind;
        let capturing = Instant::now();
        let target = target_texture(&self.device, w, h);
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let saved = self
            .painter
            .paint(&self.device, &self.queue, &scene, &view, w, h)
            .map_err(|e| e.to_string())
            .and_then(|()| read_pixels(&self.device, &self.queue, &target).map_err(|e| e.to_string()))
            .and_then(|pixels| {
                let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
                let mut png = png::Encoder::new(std::io::BufWriter::new(file), w, h);
                png.set_color(png::ColorType::Rgba);
                png.set_depth(png::BitDepth::Eight);
                png.write_header().and_then(|mut writer| writer.write_image_data(&pixels)).map_err(|e| e.to_string())
            });
        self.held.since(Part::Capture, For::Nothing, capturing);
        match saved {
            Ok(()) => eprintln!("saved the output to {}", std::path::Path::new(&path).display()),
            Err(e) => eprintln!("could not save the output: {e}"),
        }
    }

    /// True while a video plays: as the media, in a box on the slide, or on the Announcements
    /// layer.
    fn plays_video(&self) -> bool {
        self.frame.plays_video() || self.announcement.as_ref().is_some_and(|shown| shown.video.is_some())
    }

    /// Whether the thread, with nothing asked of it, only waits to look at a playing video
    /// again (see `serve`): nothing is fading, building, scrolling or on its way back.
    fn waits_for_video_looks(&self) -> bool {
        self.plays_video()
            && self.fading.is_none()
            && !self.building()
            && !self.scrolling()
            && !self.marks_move()
            && !self.ndi_waiting()
    }

    /// After a step of a fade, a build or a scrolling line begun at `began`: when the next is
    /// due, if no window was given a picture, whose wait for the display is what paces them.
    fn pace_steps(&mut self, began: Instant) {
        // (A minimised window is shown nothing, so no step is for it.)
        let has_a_size = |target: &Target| !target.minimised;
        let paced = Paced {
            window: self.round.presented,
            windows_step: if self.fading.is_none() {
                self.targets.iter().any(has_a_size)
            } else {
                self.targets.iter().any(|target| target.fade.is_some() && has_a_size(target))
                    || self.stage_following_fades().iter().any(|&at| has_a_size(&self.targets[at]))
            },
            ndi_due: self.ndi_fade_due.filter(|_| self.fading.is_some()),
            video: self.plays_video().then(|| self.video_poll()),
            ends: self.fading.map(|(started, look)| started + Duration::from_secs_f32(look.duration().max(0.0))),
        };
        self.step_due = paced.next_step(began);
    }

    /// How long to wait now for the next step (`pace_steps`); `None` when it is due, or a window's
    /// next picture paces it. In short waits: every couple of milliseconds while an NDI picture is
    /// on its way back from the GPU, and never so long that Windows ends one at its own tick, up
    /// to 15.6 ms late (`wants_fine_timer`), which would send a fade's pictures unevenly.
    fn step_in(&self) -> Option<Duration> {
        let wait = self.step_due?.checked_duration_since(Instant::now()).filter(|wait| !wait.is_zero())?;
        Some(wait.min(if self.ndi_waiting() { Duration::from_millis(2) } else { VIDEO_POLL }))
    }

    /// The longest the thread waits before it looks at a playing video for a new picture: a
    /// refresh's worth while pictures come, longer once none has come for a second.
    fn video_poll(&self) -> Duration {
        if self.video_moved_at.elapsed() < Duration::from_secs(1) { VIDEO_POLL } else { VIDEO_IDLE_POLL }
    }

    /// How long to wait before looking at a playing video for a new picture.
    fn video_wait(&self) -> Duration {
        // While a drawing waits for its pictures to be painted no picture is taken
        // (`take_video_picture`), so none that is due is worth hurrying for.
        if self.owed.is_some() {
            return self.video_poll();
        }
        look_again_for_video(self.video_poll(), self.next_video_due(), self.empty_looks, Instant::now())
    }

    /// When the first of the videos playing (behind the slide, in its boxes, on the Announcements
    /// layer) is due to give its next picture, where any says.
    fn next_video_due(&self) -> Option<Instant> {
        let boxes = self.frame.slide_video.iter().map(|(_, video)| video);
        let announced = self.announcement.as_ref().and_then(|shown| shown.video.as_ref()).map(|(_, video)| video);
        self.frame.video.iter().chain(boxes).chain(announced).filter_map(sp_video::Frames::next_due).min()
    }

    /// Takes the playing video's newest picture, if a new one has come. True when it has.
    fn take_video_picture(&mut self) -> bool {
        #[cfg(target_os = "macos")]
        crate::main_pool::count_autoreleased();
        // While a drawing waits for its pictures to be painted (`due_now`), the video's picture
        // stays the one they are painted with. A video on a display plane of its own goes on
        // meanwhile, under the slide the screens show now (`video_while_owed`): it is in none of
        // the pictures being painted.
        if self.owed.is_some() {
            #[cfg(target_os = "linux")]
            self.video_while_owed();
            return false;
        }
        let looking = Instant::now();
        let was_due = self.next_video_due().is_some_and(|due| due <= looking);
        let mut new = false;
        // The video behind the slide: its pixels go straight from the player into a texture on
        // the GPU, the same one for every picture, with nothing copied or put in another order
        // on the way. Only this thread's painter draws it (the screens, the live preview, NDI).
        #[cfg(target_os = "macos")]
        let Output { frame, painter, device, queue, video_texture, video_import, held, .. } = self;
        #[cfg(target_os = "linux")]
        let (stays, small) = (
            self.video_stays_on_planes() || self.video_goes_onto_planes(),
            copies_preview().then(|| self.preview_size()),
        );
        #[cfg(target_os = "linux")]
        let Output { frame, painter, device, queue, video_texture, held, video_room, .. } = self;
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        let Output { frame, painter, device, queue, video_texture, held, .. } = self;
        if let Some(frames) = frame.video.as_ref() {
            let fetching = Instant::now();
            let mut copying = Duration::ZERO;
            // How long a new texture for the picture took to make, and whether it came as planes.
            let (mut making, mut as_planes) = (Duration::ZERO, false);
            // A video the system plays goes to the GPU as the decoder's own memory; one whose
            // pictures can't (clear parts, FFmpeg's, another system) is copied.
            #[cfg(target_os = "macos")]
            let by_texture =
                video_import.get_or_insert_with(|| sp_video::GpuImport::new(device)).as_ref().and_then(|import| {
                    match frames.next_texture(import, device) {
                        sp_video::GpuNext::Picture(texture, turn) => {
                            let began = Instant::now();
                            let shown = decoded_into_texture(texture, turn, painter, device, queue, video_texture);
                            copying = began.elapsed();
                            if shown.is_none() {
                                // The GPU side couldn't take it: this picture is lost, and the
                                // ones after it are copied, as when the decoder's memory can't be
                                // made a texture, rather than each failing the same way.
                                frames.copy_from_now();
                                crate::applog::event(
                                    "video",
                                    "A picture couldn't go to the GPU without a copy; this video's pictures are copied from now on.",
                                );
                            }
                            Some(Some(shown))
                        }
                        sp_video::GpuNext::Nothing => Some(None),
                        sp_video::GpuNext::Unavailable => None,
                    }
                });
            // (A video that is painted: its sound waits for no display to show it by itself.)
            #[cfg(target_os = "linux")]
            if !stays && let Some(feed) = frames.feed() {
                sp_video::shown_painted(feed);
            }
            let mut by_copy = || {
                frames.next_with(|lending| {
                    let began = Instant::now();
                    as_planes = matches!(lending, sp_video::Lending::Planes(_) | sp_video::Lending::Packed(_));
                    // A picture every screen shows from the display's own memory goes into no
                    // texture. (The video's first: its texture is made, for what asks about the
                    // video's picture, and nothing is sent into it.)
                    #[cfg(target_os = "linux")]
                    let in_room = match &lending {
                        sp_video::Lending::Planes(planes) if planes.room.is_some() => {
                            Some((planes.width, planes.height))
                        }
                        sp_video::Lending::Packed(packed) => Some((packed.width, packed.height)),
                        _ => None,
                    };
                    #[cfg(target_os = "linux")]
                    if stays
                        && let Some((width, height)) = in_room
                        && !video_texture
                            .as_ref()
                            .is_some_and(|kept| kept.fits(width, height, sp_render::PixelOrder::Rgba))
                    {
                        let began = Instant::now();
                        *video_texture = painter.moving_picture(device, width, height, sp_render::PixelOrder::Rgba);
                        making = began.elapsed();
                    }
                    #[cfg(target_os = "linux")]
                    if let Some(kept) = video_room.take(&lending, stays, video_texture.as_ref(), small) {
                        return Some(kept);
                    }
                    #[cfg(target_os = "linux")]
                    let shown = video_room.show_in_texture(lending, painter, device, queue, video_texture, &mut making);
                    #[cfg(not(target_os = "linux"))]
                    let shown = into_texture(lending, painter, device, queue, video_texture, &mut making);
                    copying = began.elapsed();
                    shown
                })
            };
            #[cfg(target_os = "macos")]
            let shown = by_texture.unwrap_or_else(&mut by_copy);
            #[cfg(not(target_os = "macos"))]
            let shown = by_copy();
            held.add(Part::VideoFetch, For::Nothing, fetching.elapsed().saturating_sub(copying));
            // A picture that was slow to reach the GPU says where the time went: the screens
            // wait for nothing else meanwhile.
            if copying >= SLOW_VIDEO_COPY {
                let work = if as_planes { painter.planes_work() } else { sp_render::PlanesWork::default() };
                crate::applog::event("video", &slow_copy_words(copying, making, work));
            }
            if let Some(shown) = shown {
                held.add(Part::VideoCopy, For::Nothing, copying);
                crate::gpu_finish::handed(device, queue, "a video's picture");
                self.video_picture = shown;
                self.video_pictures += 1;
                new |= self.video_picture.is_some();
            }
        }
        if let Some(line) = self.slide_changes.looked(looking) {
            crate::applog::event("video", &line);
        }
        // Each video in a box on the slide: its newest picture stands in for the box's still.
        // Announcements uses the same cache, so the operator's painter can draw either too.
        // (One that stands in for the video behind was taken above. One that is to, once its
        // first picture has come, is left that picture: the screens are told to look again.)
        if self.stand_in_waits
            && let Some((_, video)) = self.announcement.as_ref().and_then(|shown| shown.video.as_ref())
            && video.has_picture()
        {
            let _ = self.from_ndi.send(OutputMsg::Redraw);
        }
        // (Nor where no screen shows the layer.)
        let shown_somewhere =
            |shown: &Announcement| self.audience_painted().any(|id| shown.shows_on(&self.look_of(id)));
        let announcement = self.announcement.as_ref().filter(|_| self.behind.is_none() && !self.stand_in_waits);
        let announcement = announcement.filter(|shown| shown_somewhere(shown));
        let announcement = announcement.and_then(|shown| shown.video.as_ref());
        // (Nor the pictures of the slide's own boxes while the announcement's video stands in:
        // no screen draws the slide then.)
        let slide_video = if self.behind.is_some() { &[][..] } else { &self.frame.slide_video[..] };
        let boxes = slide_video.len();
        // A box that plays no more keeps no picture here: its texture goes with its last scene.
        self.box_pictures.only(|name| slide_video.iter().chain(announcement).any(|(file, _)| file == name));
        for (at, (file, frames)) in slide_video.iter().chain(announcement).enumerate() {
            let last = self.box_pictures.last(file);
            #[cfg(target_os = "macos")]
            let import = self.video_import.get_or_insert_with(|| sp_video::GpuImport::new(&self.device)).as_ref();
            let made = box_picture(
                #[cfg(target_os = "macos")]
                import,
                frames,
                &mut self.painter,
                &self.device,
                &self.queue,
                &mut self.held,
                last,
            );
            if let Some(picture) = made {
                self.over_moved |= at >= boxes;
                let showing = Instant::now();
                self.box_pictures.keep(file, picture.clone());
                sp_render::show_picture(file, picture);
                self.held.since(Part::VideoCopy, For::Nothing, showing);
                self.video_pictures += 1;
                new = true;
            }
        }
        self.video_changed = new;
        // Only a source named in this frame can have changed it, including the steps of a
        // fade when the sender goes quiet. NDI publishes its pictures to the renderer.
        // Capture publishes its timing there and lends its pixels here, like a playing video.
        if self.ndi_pictures.poll(&self.frame) {
            self.video_pictures += 1;
            new = true;
        }
        self.take_capture_pictures();
        self.empty_looks = if new { 0 } else { self.empty_looks.saturating_add(u8::from(was_due)) };
        if new {
            let now = Instant::now();
            self.video_moves += 1;
            self.video_moved_at = now;
            // A video that stood still for more than two pictures (and less than a stop) is kept
            // for saying what held up an NDI picture.
            let still = self.video_came_at.replace(now).map(|came| now.saturating_duration_since(came));
            if let Some(still) = still.filter(|still| *still > 2 * sp_ndi::FRAME && *still <= Duration::from_secs(2)) {
                self.held.happened(now, Happened::VideoStill(still));
            }
        }
        new
    }

    fn take_capture_pictures(&mut self) {
        let frame = &self.frame;
        self.capture_pictures.retain(|source, drawn| {
            (frame.ndi_media.as_ref() == Some(source) || frame.ndi.contains(source))
                && capture_frames::shows(source, drawn.device)
        });
        let lent = |source: &&String| crate::ndi_in::is_device(source) || crate::ndi_in::is_airplay(source);
        for source in frame.ndi.iter().chain(frame.ndi_media.iter()).filter(lent) {
            let Some(frame) = capture_frames::newest(source) else {
                // The last picture of an AirPlay device that has gone fades out, and its texture
                // is let go then. This is for the graphics' memory only: faded, it is drawn no
                // more, and as another device is let in, or the box leaves the screens, it goes
                // above. A slide with the box can stand for a whole service with nobody showing.
                if crate::ndi_in::is_airplay(source) && sp_render::ndi_visibility([source]) == [0.0] {
                    self.capture_pictures.remove(source);
                }
                continue;
            };
            let drawn = self.capture_pictures.entry(source.clone()).or_default();
            if drawn.arrived == Some(frame.arrived) {
                continue;
            }
            if drawn.device != frame.device {
                // Another device was let in just now: nothing of the last one's is kept.
                *drawn = CaptureDrawn { device: frame.device, ..CaptureDrawn::default() };
            }
            drawn.arrived = Some(frame.arrived);
            let (picture, road) = match &frame.pixels {
                FramePixels::Nv12(nv12) => {
                    let planes = nv12.planes();
                    let mut making = Duration::ZERO;
                    let picture = into_texture(
                        sp_video::Lending::Planes(&planes),
                        &mut self.painter,
                        &self.device,
                        &self.queue,
                        &mut drawn.moving,
                        &mut making,
                    );
                    (picture, CaptureRoad::Nv12(planes.colours))
                }
                FramePixels::Rows(picture) => {
                    drawn.moving = None;
                    (Some(picture.clone()), CaptureRoad::Rows)
                }
                #[cfg(target_os = "macos")]
                FramePixels::Surface(surface) => {
                    let import = self.video_import.get_or_insert_with(|| sp_video::GpuImport::new(&self.device));
                    let (picture, why) = match import {
                        Some(import) => match import.capture_texture(&self.device, surface.buffer()) {
                            Some(texture) => (
                                decoded_into_texture(
                                    texture,
                                    None,
                                    &mut self.painter,
                                    &self.device,
                                    &self.queue,
                                    &mut drawn.moving,
                                ),
                                "the painter couldn't use the imported texture",
                            ),
                            None => (None, "Core Video couldn't import the IOSurface"),
                        },
                        None => (None, "the screens have no Metal texture cache"),
                    };
                    if picture.is_none() && surface.request_fallback() {
                        crate::applog::event(
                            "capture",
                            &format!("“{}”: {why}; requesting a capture fallback", sp_model::ndi_short_name(source)),
                        );
                    }
                    (picture, CaptureRoad::Metal)
                }
            };
            if let Some(picture) = picture {
                drawn.picture = Some(picture);
                if drawn.road.replace(road) != Some(road) {
                    let why = frame.fallback.map_or(String::new(), |why| format!(" ({why})"));
                    crate::applog::event(
                        "capture",
                        &format!("“{}” on the screens as {}{why}", sp_model::ndi_short_name(source), road.words()),
                    );
                }
            }
        }
    }

    /// A regular drawing can carry a value update. During a fade we keep its cached
    /// pictures until the fade ends, then show the latest value.
    fn live_values_in(&self) -> Option<Duration> {
        (self.next_live_values.is_some() && self.fading.is_none())
            .then(|| self.live_values_after.map_or(Duration::ZERO, |at| at.saturating_duration_since(Instant::now())))
    }

    fn take_live_value_changes(&mut self) -> Option<HashSet<String>> {
        if self.live_values_in() != Some(Duration::ZERO) {
            return None;
        }
        let next = self.next_live_values.take()?;
        let previous = std::mem::replace(&mut self.overlay.live_values, next);
        let changed = previous.changes(&self.overlay.live_values);
        if changed.is_empty() {
            return None;
        }
        // Another picture came with them: the ones shown until now make room for it in the
        // renderer's texture, as for a new slide. (Not for each change: a number can change many
        // times a second.)
        if !self.overlay.live_values.picture_keys().is_subset(&previous.picture_keys()) {
            self.painter.something_new();
        }
        self.live_values_after = Some(Instant::now() + LIVE_VALUE_FRAME);
        Some(changed)
    }

    /// Testing aid (`trace_values`): a change of the live values that a screen shows came, and
    /// is to be drawn.
    fn trace_values_came(&mut self, changed: &HashSet<String>) {
        if trace_values() {
            if self.values_came.is_none() {
                self.values_paints = [0; 3];
            }
            self.values_came.get_or_insert_with(Instant::now);
            let now = crate::live_values::now_ms();
            eprintln!("trace live values: {} changed came to the screens at {now} ms", changed.len());
        }
    }

    fn draw_live_value_changes(&mut self) -> bool {
        let Some(changed) = self.take_live_value_changes() else { return false };
        let frame = &self.frame;
        let preview_screen = self.preview_audience();
        let screens: HashSet<_> = self
            .targets
            .iter()
            .map(|target| target.id)
            .chain(self.ndi.iter().map(|(id, _)| *id))
            .chain(self.decklink.iter().map(|(id, _)| *id))
            .filter(|id| self.screen_reads_values(*id, frame, &changed))
            .collect();
        let (audience, stage) = if self.preview_targets.len() >= 2 {
            let preview = Frame { enabled: true, ..frame.clone() };
            let audience = self.screen_reads_values(preview_screen, &preview, &changed);
            let stage = self
                .preview_screen
                .filter(|id| self.is_stage(*id))
                .is_some_and(|id| self.screen_reads_values(id, &preview, &changed));
            (audience, stage)
        } else {
            (false, false)
        };
        if screens.is_empty() && !audience && !stage {
            return false;
        }
        self.trace_values_came(&changed);
        self.steady.retain(|steady| !(screens.contains(&steady.id) || (audience && steady.id == preview_screen)));
        self.draw_with(false, Which::Only { screens: &screens, audience, stage });
        true
    }

    fn screen_reads_values(&self, id: Uuid, frame: &Frame, changed: &HashSet<String>) -> bool {
        if self.dark.contains(&id) || self.key_of(id).is_some() {
            return false;
        }
        if let Some((_, layout)) = self.stage.iter().find(|(have, _)| *have == id) {
            let (now, next) = crate::stage::at_step(frame.slide.as_deref(), frame.next.as_deref(), self.build_clock());
            return self.stage_on
                && layout.templates.first().is_some_and(|layout| {
                    crate::stage::value_changes(layout, now.as_deref(), next.as_deref(), changed)
                        || crate::stage::sources(layout)
                            .into_iter()
                            .any(|source| !self.is_stage(source) && self.screen_reads_values(source, frame, changed))
                });
        }
        if !frame.enabled || self.overlay.test_pattern.is_some() {
            return false;
        }
        let look = self.look_of(id);
        let next = frame.next.as_deref();
        let reads = |object: &sp_model::Object| crate::links::value_changes(object, next, changed);
        if look.props && self.overlay.props.iter().any(|prop| prop.objects.iter().any(reads)) {
            return true;
        }
        if slide_shown(&look, frame)
            && let Some(slide) = frame.slide.as_deref()
        {
            let theme = screen_theme(&self.themes, id, &frame.theme);
            let version = frame.version.and_then(|id| theme.slide_in_version(slide, id));
            let slide = version.as_ref().unwrap_or(slide);
            if layout_reads_values(slide, &theme, next, changed)
                || (!frame.words_hidden
                    && slide.objects.iter().any(reads)
                    && slide.built(&theme, self.build_clock()).0.objects.iter().any(reads))
            {
                return true;
            }
        }
        self.announcement.as_ref().is_some_and(|shown| {
            shown.shows_on(&look)
                && (shown.slide.objects.iter().any(|object| crate::links::value_changes(object, None, changed))
                    || layout_reads_values(&shown.slide, &shown.theme, None, changed))
        })
    }

    /// True when something on the screens changes by itself each second: the time on a stage
    /// screen (or on the operator's preview of one), or a message with the time or a timer in
    /// it.
    fn ticks(&self) -> bool {
        self.has_stage() || self.stage_preview_ticks() || self.audience_ticks()
    }

    /// True while the operator's live preview looks at a stage screen, with the stage screens
    /// on, and the window shows the preview: it shows the time, as they do, whether or not one
    /// of them is shown anywhere.
    fn stage_preview_ticks(&self) -> bool {
        self.stage_on
            && self.previews_stage()
            && self.preview_targets.len() >= 4
            && !copies_preview()
            && self.live_preview.shown_in_window.load(std::sync::atomic::Ordering::Acquire)
    }

    /// True when an audience screen shows the time or a timer: in a message, or in linked text.
    fn audience_ticks(&self) -> bool {
        self.overlay.message.as_ref().is_some_and(|(text, _)| crate::messages::has_tokens(text)) || self.links_tick()
    }

    /// True while text on the audience screens scrolls, so it is drawn again at each refresh: on
    /// the slide and in its layout, in the main theme or one of a screen's own, on a prop, or on
    /// the Announcements layer and in its layout.
    fn scrolling(&self) -> bool {
        if !self.frame.enabled || self.overlay.test_pattern.is_some() {
            return false;
        }
        let whole = |slide: &Slide, theme: &Theme| {
            sp_render::scrolls(slide, theme) || sp_render::scrolls_in_layout(slide, theme)
        };
        let in_theme = |theme: &Theme| {
            self.overlay.props.iter().any(|prop| sp_render::scrolls(prop, theme))
                || self.frame.slide.as_deref().is_some_and(|slide| {
                    let version = self.frame.version.and_then(|id| theme.slide_in_version(slide, id));
                    whole(version.as_ref().unwrap_or(slide), theme)
                })
        };
        // (One left out of the screens that show slides may still be on a lobby screen.)
        let announced = self.announcement.as_ref().is_some_and(|shown| {
            (shown.on_slide_screens || self.looks.iter().any(|(_, look)| shown.shows_on(look)))
                && whole(&shown.slide, &shown.theme)
        });
        announced || in_theme(&self.frame.theme) || self.themes.iter().any(|(_, theme)| in_theme(theme))
    }

    /// True when linked text on the audience screens shows the time or a timer (a box showing
    /// the next slide too, where that slide has a box showing a timer): on the slide, a prop or
    /// the Announcements layer.
    fn links_tick(&self) -> bool {
        let slide = self.frame.slide.as_deref();
        let next = self.frame.next.as_deref();
        let layouts_tick = slide.is_some_and(|slide| {
            crate::links::layout_ticks(slide, &self.frame.theme, self.frame.version, next)
                || self
                    .themes
                    .iter()
                    .any(|(_, theme)| crate::links::layout_ticks(slide, theme, self.frame.version, next))
        });
        let announcement_ticks = self
            .announcement
            .as_ref()
            .is_some_and(|shown| crate::links::layout_ticks(&shown.slide, &shown.theme, None, None));
        self.frame.enabled
            && (layouts_tick
                || announcement_ticks
                || audience_links_tick(
                    slide,
                    self.frame.next.as_deref(),
                    &self.overlay.props,
                    self.announcement.as_ref().map(|shown| &*shown.slide),
                ))
    }

    /// True for a stage screen.
    fn is_stage(&self, id: Uuid) -> bool {
        self.stage.iter().any(|(have, _)| *have == id)
    }

    /// For a stage screen, what each screen its layout's screen pictures show is showing now:
    /// that screen's window's own picture (in a fade, the mix it shows), or, for a screen with
    /// no window (on NDI only, or off), its picture made from the frame. A window this drawing
    /// has still to draw (`windows_behind`; only a stage screen sent over NDI or DeckLink is
    /// drawn before the windows) gives what it will show first: the picture its fade starts
    /// from, when this drawing starts one there, so that the fade's steps take the stage's
    /// picture on from it and never back to it; with no fade, the picture made from the frame.
    /// Never a stage screen's: no screen shows itself.
    fn screen_pictures(&mut self, id: Uuid, frame: &Frame) -> Vec<sp_render::ScreenPicture> {
        let Some(template) = self.stage.iter().find(|(have, _)| *have == id).and_then(|(_, l)| l.templates.first())
        else {
            return Vec::new();
        };
        if !self.stage_on || self.dark.contains(&id) {
            return Vec::new();
        }
        let mut pictures = Vec::new();
        for screen in crate::stage::sources(template) {
            if self.is_stage(screen) {
                continue;
            }
            let behind = self.windows_behind;
            // (Drawn for the operator's preview as if the audience screens were on, while they
            // are off: a window's picture is then not the one, and it is made from the frame.)
            let window = self.targets.iter().position(|target| target.id == screen);
            let window = window.filter(|_| frame.enabled == self.frame.enabled);
            // (Nor a window's while a waiting screen is set: a stage screen may go out over NDI
            // or DeckLink, and the waiting screen's code is for the room only. The picture is
            // made from the frame, without it.
            // Nor while the window's own may still hold it: a fade that began over it mixes it in
            // to its end, though the room was taken meanwhile.)
            let window = window.filter(|index| self.waiting.is_none() && self.holds_no_code(*index));
            let window =
                window.filter(|index| behind.is_none_or(|behind| self.window_fades(*index, behind.new_picture)));
            let shown = window.and_then(|index| {
                let target = &self.targets[index];
                let (w, h) = (target.wide(), target.high());
                let scene = match (&target.fade, behind, self.fading) {
                    // Still to be drawn, and about to fade: from where the window's fade will.
                    (Some(fade), Some(behind), _) => {
                        fade_start(&fade.from, &fade.to, behind.amount.unwrap_or(1.0), behind.new_picture).clone()
                    }
                    (Some(fade), None, Some((started, look))) => {
                        let amount = fade_amount(started, look.duration());
                        fade.mixed(look, amount, w, h)
                    }
                    (Some(fade), None, None) => fade.from.clone(),
                    (None, ..) => target.shown.clone()?,
                };
                Some((scene, w, h))
            });
            let (scene, width, height) = match shown {
                Some(shown) => shown,
                None => {
                    let (w, h) = self.size_within(screen, NDI_SIZE);
                    self.for_another = true;
                    let scene = self.scene_for(screen, frame, w, h);
                    self.for_another = false;
                    (scene, w, h)
                }
            };
            pictures.push(sp_render::ScreenPicture { screen, scene, width, height });
        }
        pictures
    }

    /// Whether nothing of the room's waiting screen is in the window's picture, nor in what its
    /// fade mixes in (`CodeKept`): only then may the picture go where the room can't see it.
    fn holds_no_code(&self, index: usize) -> bool {
        self.targets[index].code.all() == CodeHeld::Nothing
    }

    /// The stage screens' windows whose layouts show a picture of a screen that is fading.
    fn stage_following_fades(&self) -> Vec<usize> {
        let motion = self.screen_motion();
        (0..self.targets.len()).filter(|&index| motion.follows_fade(self.targets[index].id)).collect()
    }

    /// Whether a stage screen sent over NDI or DeckLink shows a picture of a screen whose window
    /// is fading.
    fn stage_follows_on_ndi(&self) -> bool {
        (self.ndi.iter().map(|(id, _)| *id))
            .chain(self.decklink.iter().map(|(id, _)| *id))
            .any(|id| self.screen_motion().follows_fade(id))
    }

    /// Whether a window holds, at NDI's size, the very picture the NDI sources are sent for
    /// the screen `of`: that screen's own window, or the window of a screen that shows the show
    /// as it is when `of` does too.
    fn window_is_ndi_picture(&self, index: usize, of: Uuid) -> bool {
        let Some(target) = self.targets.get(index) else { return false };
        let motion = self.screen_motion();
        let own_way = |id: Uuid| {
            motion.has_own_picture(id)
                || self.placings.parts.iter().any(|(have, _)| *have == id)
                || self.tested(id).is_some()
        };
        // (A window showing the waiting screen never holds it, nor one that fades from it still: no
        // NDI picture has that. A screen on planes may have its picture in no texture: its NDI
        // picture is painted.)
        self.waiting.is_none()
            && self.holds_no_code(index)
            && !self.on_planes(target.id)
            && target.part.is_none()
            && self.ndi_size(of) == NDI_SIZE
            && (target.texture.width(), target.texture.height()) == NDI_SIZE
            && same_picture(target.id, of, own_way)
    }

    /// Sets up the fades of the NDI and DeckLink pictures for a drawing of every screen, and
    /// says whether any is under way: a new picture fades in over the one each was last sent,
    /// as it does in the windows, by the same clock. Stage screens change at once, and so does a
    /// picture with none before it. Any other whole drawing ends the fades there were, as it
    /// does the windows': each then starts from what `fade_start` gives.
    ///
    /// The two sides are drawn once into textures when nothing moves on them (`cache_sides`),
    /// unless a window of NDI's size shows the same picture: its steps are copied back instead.
    fn begin_ndi_fades(&mut self, frame: &Frame, new_picture: bool, amount: Option<f32>) -> bool {
        // (A fade over a video cut short by a new picture hands on the slide it was going to, in
        // its texture, as a window's does.)
        let mut handed_on = Vec::new();
        for NdiFade { of, fade, .. } in std::mem::take(&mut self.ndi_fades) {
            let Fade { from, to, over, .. } = fade;
            handed_on.extend(over.filter(|_| new_picture).map(|over| over.to));
            self.ndi_shown.retain(|(have, _)| *have != of);
            self.ndi_shown.push((of, fade_start(from, to, amount.unwrap_or(1.0), new_picture)));
        }
        self.ndi_fade_owed = false;
        self.ndi_fade_due = None;
        if !new_picture || self.look.duration() <= 0.0 || (self.ndi.is_empty() && self.decklink.is_empty()) {
            return false;
        }
        for group in ndi_groups(&self.ndi_seen()) {
            let of = group.of;
            let (w, h) = self.ndi_size(of);
            if self.screen_motion().changes_at_once(of) {
                continue;
            }
            let Some(at) = self.ndi_shown.iter().position(|(have, _)| *have == of) else { continue };
            let (_, from) = self.ndi_shown.swap_remove(at);
            let in_a_window = (0..self.targets.len()).any(|index| self.window_is_ndi_picture(index, of));
            let before = Before { scene: &from, painted: None };
            // Two slides kept over a playing video fade as a window's do (`sides_over_video`).
            // (A window's own slide of this size and screen is left for the window's fade.)
            let over = if in_a_window {
                None
            } else {
                let kept = (handed_on.iter().position(|kept: &Steady| kept.id == of))
                    .map(|at| handed_on.swap_remove(at))
                    .or_else(|| self.take_steady_before(of, w, h));
                self.sides_over_video(For::Ndi(of), of, frame, kept, before, (w, h))
            };
            // (A window's own is that window's, which is still to be drawn: `finish_ndi_sides`.)
            let to =
                if in_a_window { vello::Scene::new() } else { self.faded_to(None, over.as_ref(), (of, w, h), frame) };
            let cache = if in_a_window || over.is_some() {
                None
            } else {
                let sides = Sides { from: before, to: &to };
                self.cache_sides(For::Ndi(of), self.see_through(of).is_some(), false, sides, w, h)
            };
            let fade = Fade { from, to, cache, over, leaves: None, waits_for_video: false };
            self.ndi_fades.push(NdiFade { of, fade, built: self.video_moves, to_come: in_a_window });
        }
        !self.ndi_fades.is_empty()
    }

    /// The windows other than the stage's are drawn: an NDI fade that is also a window's gets the
    /// new picture that window fades to, not laid out a second time.
    fn finish_ndi_sides(&mut self, frame: &Frame) {
        for at in 0..self.ndi_fades.len() {
            if !std::mem::take(&mut self.ndi_fades[at].to_come) {
                continue;
            }
            let of = self.ndi_fades[at].of;
            let window = (0..self.targets.len()).find(|index| self.window_is_ndi_picture(*index, of));
            let shown = window.and_then(|index| self.targets[index].fade.as_ref()).map(|fade| fade.to.clone());
            let (w, h) = NDI_SIZE;
            self.ndi_fades[at].fade.to = shown.unwrap_or_else(|| self.scene_for(of, frame, w, h));
        }
    }

    /// Draws the step the fade has reached in one NDI picture into NDI's texture: the blend of
    /// its two textures, or the fade drawn from the two slides, the one faded to built again
    /// when a playing video has given a new picture since (which moves through the fade).
    fn paint_ndi_fade(
        &mut self,
        at: usize,
        frame: &Frame,
        target: &wgpu::Texture,
    ) -> Result<(), sp_render::PaintError> {
        let of = self.ndi_fades[at].of;
        let (w, h) = self.ndi_size(of);
        let see_through = self.see_through(of).is_some();
        if self.ndi_fades[at].built != self.video_moves {
            let moves = self.video_moves;
            // Two slides kept over the video stay as they are, the video moving under them.
            let mut fading = self.ndi_fades.remove(at);
            let holds = self.over_goes_on(&mut fading.fade, frame);
            self.ndi_fades.insert(at, fading);
            if holds {
                self.ndi_fades[at].built = moves;
            } else {
                let fresh = self.scene_for(of, frame, w, h);
                let fading = &mut self.ndi_fades[at];
                // The sides are cached whole only while nothing moves.
                fading.fade.cache = None;
                fading.fade.over = None;
                fading.fade.to = fresh;
                fading.built = moves;
            }
        }
        let (amount, look) = match self.fading {
            Some((started, look)) => (fade_amount(started, look.duration()), look),
            None => (1.0, self.look),
        };
        if let Some(over) = self.ndi_fades[at].fade.over.take() {
            // (At its end, the new slide alone over the video, whatever kind the fade was.)
            let ended = sp_render::Weights { from: 0.0, to: 1.0, plus: [0.0; 3] };
            let weights = sp_render::blend_weights(look.kind, amount).filter(|_| amount < 1.0).unwrap_or(ended);
            let painted =
                self.paint_over_video(&over.from, &over.to.side, weights, &over.to.under, target, For::Ndi(of));
            self.ndi_fades[at].fade.over = Some(over);
            return painted;
        }
        let mixing = Instant::now();
        let fade = &self.ndi_fades[at].fade;
        let scene = if amount >= 1.0 {
            fade.to.clone()
        } else if see_through {
            see_through_transition(look.kind, &fade.from, &fade.to, amount, w, h)
        } else if let Some((from, to, weights)) = fade.blend(look, amount) {
            let drawn = self
                .blend
                .as_ref()
                .is_some_and(|blend| blend.draw(&self.device, &self.queue, from, to, weights, target));
            self.held.since(Part::Paint, For::Ndi(of), mixing);
            return if drawn {
                Ok(())
            } else {
                Err(sp_render::PaintError::Failed("the fade's pictures are not NDI's size".to_owned()))
            };
        } else {
            fade.mixed(look, amount, w, h)
        };
        self.held.since(Part::Scene, For::Ndi(of), mixing);
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        self.paint(&scene, &view, w, h, see_through, For::Ndi(of))
    }

    /// Gives the NDI sources and DeckLink outputs their picture of a step of the fade, when one
    /// is owed them (`fade_owes_ndi`) and can be drawn: not while the one before is still on its
    /// way back from the GPU (it is drawn by a later step, and nothing counts as put off), nor
    /// after one could not be drawn (it is tried again when the fade ends, so that the room's
    /// fade is never held up for NDI twice). True when the fade's last step, which draws the
    /// whole new pictures, was drawn for them, so nothing more is owed once the fade is over.
    ///
    /// The stage screens there get the time as a second begins: in the same drawing as the step's
    /// pictures, or, where none of theirs fades, in one of their own. (Those in windows, the
    /// preview of one and a clock on the audience's screens wait for the fade's end: `draw_clock`.)
    fn step_ndi_fade(&mut self, amount: f32, moved: bool, windows: &[usize]) -> bool {
        // With no picture of theirs fading, a stage screen's may still show a picture of a
        // screen whose window is: it is owed the steps as well. (Not the last one, when the
        // window's fade is over: the whole picture is drawn for it after the fade.)
        let fades = !self.ndi_fades.is_empty() || self.stage_follows_on_ndi();
        let clock = self.ndi_clock_owed();
        if !fades && !clock {
            return false;
        }
        let now = Instant::now();
        if fades {
            let due = self.ndi_fade_due.is_none_or(|due| due <= now);
            let since_video = self.video_came_at.map(|came| now.saturating_duration_since(came));
            self.ndi_fade_owed |= fade_owes_ndi(moved, since_video, due);
        }
        let well = !self.ndi_debt.owes() && !self.round.slow;
        if (fades && !self.ndi_fade_owed) || !self.ndi_pending.is_empty() || !well {
            return false;
        }
        let frame = self.frame.clone();
        let clock = clock && self.stage_painted_ahead(&frame);
        let Some(which) = step_draws(fades, clock) else { return false };
        if !fades {
            // (No picture of the fade: it is not counted as one, and changes nothing of its pace.)
            self.send_ndi_of(&frame, NdiChange::Stage, which, &[]);
            return false;
        }
        self.send_ndi_of(&frame, NdiChange::Any, which, windows);
        self.ndi_fade_owed = false;
        // At the pace of the source that sends the most pictures a second (a DeckLink card
        // plays the newest it has at its own).
        let frame = self.ndi.iter().map(|(_, ndi)| ndi.rate().frame()).min().unwrap_or(sp_ndi::FRAME);
        self.ndi_fade_due = Some(next_ndi_due(self.ndi_fade_due, now, frame));
        if let Some(drawn) = &mut self.fade_drawn {
            drawn.sent += u32::from(!self.ndi_pending.is_empty());
        }
        amount >= 1.0 && !self.ndi_debt.owes()
    }

    /// Whether drawing the stage screens' time for NDI and DeckLink now, in a fade, holds this
    /// thread for no painting. Always where slides are painted on the GPU. Where they are painted on
    /// the processor on a thread of their own, the pictures are asked for there, and drawn by a later
    /// step, once they are finished: painted here, one would leave a hole in the fade each second.
    /// Not finished in time, or with no such thread, they wait for the fade's end.
    fn stage_painted_ahead(&mut self, frame: &Frame) -> bool {
        if !self.painter.paints_on_worker() {
            return !self.painter.paints_on_processor();
        }
        // What that thread has in hand is let finish first, and a drawing put off for its pictures
        // draws the time itself.
        if self.owed.is_some() || self.painter.prepares() {
            return false;
        }
        let second = second_now();
        if self.clock_asked.0 != second {
            self.clock_asked = (second, 0);
            // The seconds before go. (Not `prepare_anew`, which would give up the fade's sides.)
            self.painter.prepare_time_anew();
        }
        if self.clock_asked.1 >= CLOCK_ASKED_MOST {
            return false;
        }
        self.clock_asked.1 += 1;
        let mut ready = true;
        for NdiGroup { of, .. } in ndi_groups(&self.ndi_seen()) {
            // (One that moves is drawn at the fade's steps anyway, and one switched off is black.)
            let motion = self.screen_motion();
            if !self.is_stage(of) || motion.ndi_moves(of) || motion.is_plain_black(of) {
                continue;
            }
            // Known by its content: built as `send_ndi_of` builds it.
            let (w, h) = self.ndi_size(of);
            let see_through = self.see_through(of).is_some();
            let scene = self.scene_for(of, frame, w, h);
            ready &= self.painter.prepare_time(&scene, w, h, see_through);
        }
        ready
    }

    /// Ends the fades of the NDI pictures with the windows': each picture is now the one it
    /// faded to. Unless the last step drew that (`whole`), the sources are owed it: with the
    /// next picture of a playing video, or, when nothing moves, at their next picture's time.
    /// `followed` says a stage screen on NDI or DeckLink showed a picture of a screen whose
    /// window was fading: it is owed the whole picture even when no picture of theirs faded.
    fn end_ndi_fades(&mut self, whole: bool, followed: bool) {
        if self.ndi_fades.is_empty() && !followed {
            return;
        }
        for NdiFade { of, fade, .. } in std::mem::take(&mut self.ndi_fades) {
            self.ndi_shown.retain(|(have, _)| *have != of);
            self.ndi_shown.push((of, fade.to));
            // The slide it went to, kept over a video, is the one drawn over it from now on.
            if let Some(over) = fade.over {
                self.keep_steady(over.to);
            }
        }
        let now = Instant::now();
        if !whole {
            let video_moves =
                self.video_came_at.is_some_and(|came| now.saturating_duration_since(came) < 2 * sp_ndi::FRAME);
            let wait = if video_moves { 2 * sp_ndi::FRAME } else { Duration::ZERO };
            self.ndi_after_fade = Some(self.ndi_fade_due.map_or(now, |due| due.max(now)) + wait);
        }
        self.ndi_fade_owed = false;
        self.ndi_fade_due = None;
    }

    /// True when there is a stage screen to keep the time on.
    fn has_stage(&self) -> bool {
        self.stage_on
            && (self.targets.iter().any(|target| self.is_stage(target.id))
                || self.ndi.iter().any(|(id, _)| self.is_stage(*id))
                || self.decklink.iter().any(|(id, _)| self.is_stage(*id)))
    }

    /// Whether a new second is owed to the stage screens on NDI and DeckLink. (Not while a drawing
    /// of them is put off: it draws the time. One for the video's next picture alone does not.)
    fn ndi_clock_owed(&self) -> bool {
        let put_off = self.ndi_dirty.is_some() && !self.ndi_owes_only_film();
        let ndi = self.stage_on && !put_off && self.ndi_stages().next().is_some();
        self.seconds.owed(second_now(), ClockOn { ndi, ..ClockOn::default() }).ndi
    }

    /// Which of the screens that show the time are owed the second it is now.
    fn clock_owed(&self) -> ClockOn {
        let shows = ClockOn {
            audience: self.audience_ticks(),
            ndi: false,
            windows: self.stage_on && self.targets.iter().any(|target| self.is_stage(target.id)),
            preview: self.stage_preview_ticks(),
        };
        ClockOn { ndi: self.ndi_clock_owed(), ..self.seconds.owed(second_now(), shows) }
    }

    /// Whether the time is to be drawn now, for itself. Not while a video gives pictures: the one
    /// that comes as a second begins draws the time with it (`draw_video`). (One taken off gives
    /// none, however lately its last came.) Nor while a drawing is put off: what it leaves owed is
    /// drawn after it.
    fn clock_due(&self) -> bool {
        let video_draws_it =
            self.plays_video() && self.video_came_at.is_some_and(|came| came.elapsed() < Duration::from_secs(1));
        !video_draws_it && self.owed.is_none() && self.clock_owed().any()
    }

    /// Draws the time where it is owed. Never during a fade, which a whole drawing would cut short.
    fn draw_clock(&mut self) {
        let owed = self.clock_owed();
        if owed.audience {
            self.draw(false);
            return;
        }
        let before = self.painter.paints();
        self.draw_stage(owed);
        self.stillness.clock_drawn(before, self.painter.paints());
        // Only the stage screens' clock moves: the audience's screens may have stood still long
        // enough for the pictures' texture to be made small.
        if !self.plays_video() && !self.ndi_waiting() {
            self.rest_pictures();
        }
    }

    /// Draws the stage screens again, for the time, where it is owed (`on`), leaving the others as
    /// they are.
    fn draw_stage(&mut self, on: ClockOn) {
        self.round.begin();
        let frame = self.frame.clone();
        if on.windows {
            self.seconds.windows = second_now();
        }
        for index in 0..self.targets.len() {
            let (id, w, h) = {
                let target = &self.targets[index];
                (target.id, target.wide(), target.high())
            };
            if !on.windows || !self.is_stage(id) {
                continue;
            }
            let scene = self.scene_for(id, &frame, w, h);
            if self.present(index, &scene, Pace::Whole).is_ok() {
                self.targets[index].shown = Some(scene);
            }
        }
        // A stage screen sent over NDI gets the new time too, the same way as every NDI picture
        // (never waited on); the other sources' pictures are left as they are.
        if on.ndi {
            self.send_ndi_of(&frame, NdiChange::Stage, Which::Stage, &[]);
        }
        // So does the operator's preview, while it looks at a stage screen.
        if on.preview {
            let ask = PreviewAsk { new_picture: false, new_slide: false, audience: false, stage: true, for_time: true };
            self.draw_live_preview(&frame, ask, true);
        }
        self.end_round();
    }

    /// Draws the next step of the fade under way in every window, and finishes it when its
    /// time is up.
    fn step_fade(&mut self) {
        self.round.begin();
        self.fade_step();
        self.end_round();
    }

    /// The step itself, as part of the drawing under way.
    /// What the screens on displays' planes have shown on a video's plane so far
    /// (`plane_counts`), for a fade's line in the log; `None` where there are no such screens.
    fn fade_plane_counts(&self) -> Option<(u64, u64)> {
        #[cfg(target_os = "linux")]
        {
            self.plane_counts()
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }

    /// How a step of the fade under way on the screen at `index` is shown (`step_road`).
    fn step_road_of(&self, index: usize, fade: &Fade) -> StepRoad {
        let see_through = self.see_through(self.targets[index].id).is_some();
        let over_video = fade.over.is_some() || fade.leaves.is_some();
        #[cfg(target_os = "linux")]
        let clear_on_planes = see_through && self.steps_clear_on_planes(index, fade);
        #[cfg(not(target_os = "linux"))]
        let clear_on_planes = {
            let _ = fade;
            false
        };
        step_road(StepFacts { see_through, clear_on_planes, over_video })
    }

    fn fade_step(&mut self) {
        let Some((started, look)) = self.fading else { return };
        self.panic_aid(PanicPlace::Fade);
        let amount = fade_amount(started, look.duration());
        let kept = |fade: &Fade| fade.cache.is_some() || fade.leaves.is_some();
        let cached = self.targets.iter().any(|target| target.fade.as_ref().is_some_and(kept))
            || self.ndi_fades.iter().any(|fading| fading.fade.cache.is_some());
        let over = self.targets.iter().any(|target| target.fade.as_ref().is_some_and(|fade| fade.over.is_some()))
            || self.ndi_fades.iter().any(|fading| fading.fade.over.is_some());
        let mut drawn = self.fade_drawn.filter(|drawn| drawn.since == started).unwrap_or_else(|| FadeDrawn {
            since: started,
            asked: self.drawing_asked,
            first_shown: None,
            first_aimed: None,
            steps: 0,
            cached: false,
            over: false,
            alphas: false,
            sent: 0,
            planes: self.fade_plane_counts(),
        });
        drawn.steps += 1;
        drawn.cached |= cached;
        drawn.over |= over;
        drawn.alphas |= (self.targets.iter().enumerate()).any(|(index, target)| {
            target.fade.as_ref().is_some_and(|fade| self.step_road_of(index, fade) == StepRoad::Planes)
        });
        self.fade_drawn = Some(drawn);
        // A video playing behind the new slide keeps moving through the fade: each new picture
        // of it builds the picture being faded to again.
        let moved = self.take_video_picture();
        if moved {
            let frame = self.frame.clone();
            for index in 0..self.targets.len() {
                let (id, w, h) = {
                    let target = &self.targets[index];
                    (target.id, target.wide(), target.high())
                };
                // Two slides kept over the video stay as they are: its new picture is painted
                // under them by the step below, and nothing of either slide is drawn again.
                // So do the two pictures of a fade in which the video before goes from its
                // plane: the new video's first pictures wait for the fade's end.
                let Some(mut fade) = self.targets[index].fade.take() else { continue };
                let holds = self.over_goes_on(&mut fade, &frame) || fade.leaves.is_some();
                self.targets[index].fade = Some(fade);
                if !holds {
                    let fresh = self.scene_for(id, &frame, w, h);
                    // On a display's planes, a video that comes in a dissolve goes onto its own
                    // plane at once, under the two pictures of the fade, kept.
                    #[cfg(target_os = "linux")]
                    let over = self.video_comes_on_plane(index, &frame);
                    #[cfg(not(target_os = "linux"))]
                    let over: Option<OverVideo> = None;
                    // A live input whose first picture came after the fade began: a window's fade
                    // goes on over it as one that began with it does. (The preview's and NDI's go on
                    // painted from their two slides.)
                    let late = over.is_none() && !drawn.over && frame.ndi_media.is_some();
                    let fade = self.targets[index].fade.as_ref().filter(|_| late);
                    let over = match fade.map(|fade| fade.from.clone()) {
                        Some(from) => {
                            let before = Before { scene: &from, painted: None };
                            self.sides_over_input(For::Window(id), id, &frame, None, before, (w, h))
                        }
                        None => over,
                    };
                    if let Some(fade) = self.targets[index].fade.as_mut() {
                        // A video came after the fade began (the sides are cached whole only
                        // while nothing moves): it draws both slides again at each step, as
                        // before.
                        fade.cache = None;
                        fade.over = over;
                        fade.to = fresh;
                        // (The picture a fade waited for has come: set up over the video's
                        // plane, or drawn from its two slides.)
                        fade.waits_for_video = false;
                    }
                }
            }
        }
        // Stage screens showing a picture of a screen that is fading are drawn again with it.
        let following = self.stage_following_fades();
        // So is the operator's preview of such a stage screen.
        let preview_following = self.preview_screen.is_some_and(|id| self.screen_motion().follows_fade(id));
        // A stage screen on NDI or DeckLink that shows such a picture is owed it whole once the
        // fade is over: its last step is not known to it as one.
        let followed_on_ndi = self.stage_follows_on_ndi();
        // The windows whose step was painted, whose pictures NDI may be given as they are.
        let mut stepped = Vec::new();
        // Whether a window's step could not be drawn.
        let mut failed = false;
        // Whether a window's step waits for a video's first picture.
        let mut waited = false;
        for index in 0..self.targets.len() {
            let Some(mut fade) = self.targets[index].fade.take() else { continue };
            // On a display's planes the step is worked out for the refresh it will be shown
            // at, so each refresh shows the fade where its clock is then.
            #[cfg(target_os = "linux")]
            let amount = match self.step_lands_in(index) {
                ahead if ahead.is_zero() => amount,
                ahead => {
                    if let Some(drawn) = self.fade_drawn.as_mut().filter(|drawn| drawn.since == started)
                        && drawn.steps == 1
                        && drawn.first_aimed.is_none()
                    {
                        drawn.first_aimed = Some((Instant::now() + ahead).saturating_duration_since(drawn.asked));
                    }
                    fade_amount_in(started.elapsed(), ahead, look.duration())
                }
            };
            if fade.waits_for_video && amount < 1.0 {
                // (What the screen shows stays: the video before on its plane, under its slide.)
                waited = true;
                self.targets[index].fade = Some(fade);
                continue;
            }
            if amount >= 1.0 {
                // The last picture is the new one whole. A cached fade that is a plain sum of
                // its two pictures holds it in a texture already, painted from the same scene,
                // and its last step is nothing but that texture: it is shown from there, where
                // painting the scene again took a 4K screen with a photo behind the verse 1.4 to
                // 3 ms of the GPU on an M3 Max, and several times that on a slower one, for each
                // window at every verse. A last picture that could not be shown never was: the
                // window keeps the one the fade started from, for the next fade to start from.
                // (The textures of a cached fade go with it.)
                //
                // Two slides kept over a playing video end the same way: the new one's texture
                // over the video's picture, and that texture is then the slide kept over the
                // video (`steady_scene`), which used to be drawn into one a second time.
                //
                // A see-through screen's on a display's planes is the new picture's pixels,
                // which a plane shows already.
                //
                // With a picture or a font read since the fade began, what is kept is older than
                // the slide, which is painted.
                let whole = match self.step_road_of(index, &fade) {
                    _ if self.targets[index].debt.changed() => None,
                    StepRoad::Painted => None,
                    StepRoad::Planes => fade.clear_step(look, 1.0),
                    StepRoad::Kept => fade.over_ended().or_else(|| fade.plain(look, 1.0)),
                };
                // (The last picture has nothing of the one the fade started from, nor of what
                // that held of the room's code: `CodeKept`. Not shown, the mix stays up.)
                let code_before = std::mem::take(&mut self.targets[index].code.before);
                let painted = match whole {
                    Some(whole) => self.present_draw(index, whole, Pace::Whole),
                    None => self.present(index, &fade.to, Pace::Whole),
                }
                .is_ok();
                if !painted {
                    self.targets[index].code.before = code_before;
                }
                let Fade { from, to, over, .. } = fade;
                if painted && let Some(over) = over {
                    self.keep_steady(over.to);
                }
                stepped.extend(painted.then_some(index));
                self.targets[index].shown = Some(if painted { to } else { from });
            } else {
                let (id, w, h) = (self.targets[index].id, self.targets[index].wide(), self.targets[index].high());
                // On a see-through screen, a true cross-fade (see `see_through_transition`):
                // painted, or, on a display's planes, its two kept pictures at the planes'
                // alphas (`step_road`).
                // A cached fade that is a plain sum of its two pictures is one pass over their
                // textures; any other is drawn by the renderer (from the textures if cached).
                // Two slides kept over a playing video are one pass over theirs, on the video's
                // newest picture.
                let road = self.step_road_of(index, &fade);
                #[cfg(target_os = "linux")]
                self.say_fade_road(index, road, fade.cache.is_some());
                let plain = match road {
                    StepRoad::Painted => None,
                    StepRoad::Planes => fade.clear_step(look, amount),
                    StepRoad::Kept => fade.plain(look, amount),
                };
                let drawn = if let Some(plain) = plain {
                    let drawn = self.present_draw(index, plain, Pace::Step);
                    // A step that cannot be drawn from the pictures kept (they are not what the
                    // window draws from) never will be: the fade goes on drawn from its two
                    // slides. Left as it was, every step failed at once, with nothing to wait
                    // for: tens of thousands of them in a 0.4 s fade, and none shown.
                    if step_never_drawn(drawn) {
                        // (The new slide may have been only in the texture that can't be drawn.)
                        if fade.over.is_some() {
                            let frame = self.frame.clone();
                            fade.to = self.scene_for(id, &frame, w, h);
                        }
                        fade.let_go();
                    }
                    // (A dissolve from another video kept on a plane of its own has shown its
                    // first step: the next ones mix its two slides.)
                    #[cfg(target_os = "linux")]
                    if drawn.is_ok()
                        && let Some(kept) = fade.over.as_mut().and_then(|over| over.kept_below.as_mut())
                    {
                        kept.begun = true;
                    }
                    drawn
                } else {
                    let mixing = Instant::now();
                    let scene = if self.see_through(id).is_some() {
                        see_through_transition(look.kind, &fade.from, &fade.to, amount, w, h)
                    } else {
                        fade.mixed(look, amount, w, h)
                    };
                    self.held.since(Part::Scene, For::Window(id), mixing);
                    self.present(index, &scene, Pace::Step)
                };
                failed |= step_never_drawn(drawn);
                stepped.extend(drawn.is_ok().then_some(index));
                self.targets[index].fade = Some(fade);
            }
        }
        for index in following {
            let (id, w, h) = {
                let target = &self.targets[index];
                (target.id, target.wide(), target.high())
            };
            let frame = self.frame.clone();
            let scene = self.scene_for(id, &frame, w, h);
            // (One that can't be shown at the last step is shown once the fade has ended.)
            if self.present(index, &scene, Pace::Step).is_ok() {
                self.targets[index].shown = Some(scene);
            }
        }
        let room = self.preview_has_room();
        if preview_following {
            // Every step, the last one too: never left out for coming soon after a video's.
            let frame = self.frame.clone();
            let ask = PreviewAsk { new_picture: true, new_slide: false, audience: false, stage: true, for_time: false };
            self.draw_live_preview(&frame, ask, true);
        }
        // One there was no room for as the fade began joins it late; after the fade, the debt
        // is paid as any other.
        if room && amount < 1.0 && self.preview_fade.is_none() && self.preview_debts[0].behind() {
            let frame = self.frame.clone();
            let ask = PreviewAsk { new_picture: true, new_slide: false, audience: true, stage: false, for_time: false };
            self.draw_live_preview(&frame, ask, true);
        } else if amount >= 1.0 || !preview_too_soon(self.plays_video(), self.previewed_at[0].elapsed()) {
            // (Not at every step while a video plays: the next one that isn't too soon takes the
            // preview as far as the fade has got by then.)
            self.step_live_preview(Some(amount), room);
        }
        // (On a display's planes: when the fade's first step was on the display, for its line
        // in the log.)
        #[cfg(target_os = "linux")]
        if let Some(drawn) = self.fade_drawn.filter(|drawn| drawn.since == started && drawn.first_shown.is_none())
            && let Some(shown) = self.first_step_shown(&stepped, drawn.steps, started)
        {
            self.fade_drawn =
                Some(FadeDrawn { first_shown: Some(shown.saturating_duration_since(drawn.asked)), ..drawn });
        }
        // A step failed and no window's was shown, so no display's refresh was waited for: the
        // next step waits a moment itself.
        if (failed || waited) && stepped.is_empty() {
            std::thread::sleep(Duration::from_millis(4));
        }
        // NDI pictures that have come back from the GPU are handed over at every step, and the
        // sources and DeckLink outputs are given the step itself when one is owed them. After
        // the windows: this may paint an NDI picture, and one the GPU is too slow with would
        // keep the windows' step from being asked for.
        self.finish_ndi();
        let whole = self.step_ndi_fade(amount, moved, &stepped) && !followed_on_ndi;
        let windows_done = self.targets.iter().all(|target| target.fade.is_none());
        if amount >= 1.0 || (windows_done && self.ndi_fades.is_empty()) {
            if let Some(drawn) = self.fade_drawn.take().filter(|drawn| drawn.since == started) {
                let seconds = drawn.since.elapsed().as_secs_f32().max(0.001);
                let sent = if self.ndi.is_empty() && self.decklink.is_empty() {
                    String::new()
                } else {
                    format!("; {} of its pictures went to NDI and DeckLink", drawn.sent)
                };
                #[cfg(target_os = "linux")]
                let on_planes = fade_plane_words(drawn.planes, self.plane_counts());
                #[cfg(not(target_os = "linux"))]
                let on_planes = fade_plane_words(drawn.planes, None);
                let first = first_step_words(drawn.first_shown, drawn.first_aimed);
                crate::applog::event(
                    "output",
                    &format!(
                        "A {} fade of {seconds:.1} s drew {} pictures ({:.0} a second), {}{sent}{on_planes}{first}",
                        look.kind.name(),
                        drawn.steps,
                        drawn.steps as f32 / seconds,
                        fade_road_words(drawn.cached, drawn.over, drawn.alphas)
                    ),
                );
            }
            // The preview's ends with it, however far the clock has got: the windows' may all have
            // ended before it, and with no video nothing would draw the preview's last picture.
            if self.preview_fade.is_some() {
                self.step_live_preview(Some(1.0), room);
            }
            self.set_fading(None);
            #[cfg(target_os = "linux")]
            self.left.clear();
            self.end_ndi_fades(whole, followed_on_ndi);
            // (What a screen, a preview or NDI owes now is drawn next: `draw_again_if_due`.)
        }
    }

    /// Makes the renderer's texture of pictures small again when it has outgrown its ordinary
    /// size and the screens have stood still for [`PICTURES_KEPT`]. Called only from the places
    /// `serve` waits with nothing fading, building, scrolling or playing. Gives how long until
    /// that is due, or `None` when there is nothing to wait for.
    ///
    /// What is on the screens stays there: their windows have their pictures already, and the
    /// next fade starts from those (`cache_sides`). The next picture is sent as it always is.
    ///
    /// While a picture is up that the small texture has no room for beside another of its size
    /// (a 4K screen's), the texture stays as it is: the operator's preview draws both sides of
    /// the next fade itself, and would have it grow again, with both pictures sent anew, at
    /// every change. It is given back once words or smaller pictures alone have been up.
    fn rest_pictures(&mut self) -> Option<Duration> {
        let now = Instant::now();
        let due = self.stillness.due_in(now, self.painter.paints())?;
        if !self.painter.pictures_outgrown() {
            return None;
        }
        // A picture is to be drawn again, or a fade was left standing: that comes first.
        if self.draw_again_in().is_some()
            || self.fading.is_some()
            || self.targets.iter().any(|target| target.fade.is_some())
        {
            return Some(PICTURES_KEPT);
        }
        if !due.is_zero() {
            return Some(due);
        }
        self.stillness.rested = true;
        let windows = self.targets.iter().filter_map(|target| target.shown.as_ref());
        let shown = windows.chain(self.ndi_shown.iter().map(|(_, scene)| scene)).chain(&self.preview_shown);
        if !Painter::may_shrink_pictures(shown) {
            return None;
        }
        let was = self.painter.pictures_texture_side();
        let said = match self.painter.shrink_pictures(&self.device, &self.queue) {
            Ok(_) => {
                let side = self.painter.pictures_texture_side();
                format!(
                    "The screens have stood still for {} s or more: the texture their pictures are drawn from went from {was} \
                     to {side} pixels a side, in {:.1} ms",
                    PICTURES_KEPT.as_secs(),
                    now.elapsed().as_secs_f64() * 1000.0
                )
            }
            Err(e) => format!("The texture the screens' pictures are drawn from could not be made smaller: {e}"),
        };
        crate::applog::event("output", &said);
        None
    }

    /// How long the thread may sleep with nothing to draw before it must look again: not at
    /// all (`None`) unless the GPU still holds memory the painter gave back (`rested` is
    /// false), a picture the GPU was too slow with is waiting to be drawn again, or a window's
    /// X that couldn't be shown is to be tried again.
    fn look_again_in(&self, rested: bool) -> Option<Duration> {
        let for_memory = (!rested).then_some(GPU_LOOK_AGAIN);
        // (On a display's planes, a cut's line in the log waits for the display's answer.)
        #[cfg(target_os = "linux")]
        let for_cut = self.cut_said_in();
        #[cfg(not(target_os = "linux"))]
        let for_cut = None;
        [for_memory, self.draw_again_in(), self.close_again_in(), self.live_values_in(), for_cut]
            .into_iter()
            .flatten()
            .min()
    }

    /// How long until a window's X that couldn't be shown is tried again, if one is to be.
    fn close_again_in(&self) -> Option<Duration> {
        self.close_again_at.map(|at| at.saturating_duration_since(Instant::now()))
    }

    /// How long until a picture the GPU was too slow with, NDI pictures lost on their way back
    /// from it, or the NDI pictures owed after a fade are due to be drawn, if any are.
    fn draw_again_in(&self) -> Option<Duration> {
        let owed = self.owed.as_ref().map(|owed| owed.since + OWED_MOST);
        let at = [self.debt_due_at(), self.ndi_lost.again_at, self.ndi_after_fade, owed].into_iter().flatten().min()?;
        Some(at.saturating_duration_since(Instant::now()))
    }

    /// When the first of the screens that owe a picture is to be drawn again. (NDI's is drawn once
    /// the pictures on their way back from the GPU are here.)
    fn debt_due_at(&self) -> Option<Instant> {
        let ndi = (!self.ndi_waiting()).then_some(self.ndi_debt);
        let debts = self.targets.iter().map(|target| target.debt).chain(ndi).chain(self.preview_debts);
        debts.filter_map(Debt::again_at).min()
    }

    /// Another picture is asked for: every screen gets all its tries with it.
    fn new_tries(&mut self) {
        self.targets.iter_mut().for_each(|target| target.debt.new_picture());
        self.ndi_debt.new_picture();
        self.preview_debts.iter_mut().for_each(Debt::new_picture);
    }

    /// Draws the screens that owe their picture and are due another try, and no others: what one
    /// of them can't show costs the others nothing. Where the time is shown, the screens that show
    /// it are drawn too: this may be the drawing made as a second begins.
    fn pay_debts(&mut self, now: Instant) {
        let mut screens = HashSet::new();
        for index in 0..self.targets.len() {
            if self.targets[index].debt.take_due(now) {
                let id = self.targets[index].id;
                // (A key in a window is drawn with its fill, from that picture.)
                screens.insert(self.window_fill(id).map_or(id, |fill| self.targets[fill].id));
            }
        }
        let [audience, stage] = &mut self.preview_debts;
        let (audience, mut stage) = (audience.take_due(now), stage.take_due(now));
        if !self.ndi_waiting() && self.ndi_debt.take_due(now) {
            self.draw_ndi();
        }
        if screens.is_empty() && !audience && !stage {
            return;
        }
        if self.audience_ticks() {
            self.draw(false);
            return;
        }
        if self.ticks() {
            let ids = self.targets.iter().map(|target| target.id).chain(self.ndi.iter().map(|(id, _)| *id));
            screens.extend(ids.chain(self.decklink.iter().map(|(id, _)| *id)).filter(|id| self.is_stage(*id)));
            stage |= self.stage_preview_ticks();
        }
        self.draw_with(false, Which::Only { screens: &screens, audience, stage });
    }

    /// Draws again what is owed and due (a picture that couldn't be shown, NDI pictures lost, the
    /// NDI pictures owed after a fade), and says whether it did. During a fade it does not: the
    /// fade's own steps draw the screens, and a drawing of the whole picture would cut the fade
    /// short. What is owed then is drawn as soon as the fade has ended.
    fn draw_again_if_due(&mut self) -> bool {
        // A drawing put off for its pictures to be painted has waited long enough.
        if self.owed.as_ref().is_some_and(|owed| owed.since.elapsed() >= OWED_MOST) {
            self.draw_owed();
            return true;
        }
        if self.fading.is_some() {
            return false;
        }
        let now = Instant::now();
        // Still no room for the preview's: nothing is drawn for it, and it is looked at again.
        let looked_for = self.preview_debts.map(|debt| debt.behind() && debt.again_at().is_some_and(|at| at <= now));
        if looked_for.contains(&true) && !self.preview_has_room() {
            for (debt, due) in self.preview_debts.iter_mut().zip(looked_for) {
                if due {
                    debt.leave_behind(debt::BEHIND_AGAIN_AFTER, now);
                }
            }
        }
        if self.debt_due_at().is_some_and(|at| at <= now) {
            self.pay_debts(now);
            return true;
        }
        // NDI pictures lost on their way back are drawn again alone: the windows are well.
        // (After a fade, not during one: this waits as the drawing above does.)
        let lost_due = self.ndi_lost.take_due(now);
        // So is the whole picture the sources are owed after a fade.
        let after_fade = self.ndi_after_fade.take_if(|at| *at <= now).is_some();
        if lost_due || after_fade {
            self.draw_ndi();
        }
        lost_due || after_fade
    }

    /// Until when this pass may wait for its windows' next pictures: `None` when only windows
    /// are drawn for (each is then waited for as long as it always was, which paces a fade to
    /// the display). While an NDI source somebody watches (or whose count isn't known) or a
    /// DeckLink card is drawn for too, the windows of one pass are waited for
    /// `next_picture::FED_WAIT` in all, from when the pass began: a window whose pictures come
    /// slowly then misses pictures of its own and never makes theirs late.
    fn windows_until(&self) -> Option<Instant> {
        let fed =
            !self.decklink.is_empty() || self.ndi.iter().any(|(_, ndi)| ndi_wanted(&ndi.state(), ndi.receivers()));
        fed.then(|| self.held.began() + next_picture::FED_WAIT)
    }

    /// Paints a picture and shows it on one screen; why not, when it was not painted or its
    /// display would not take it: the picture before then stays on the screen, which is said in
    /// the log once for as long as it lasts. (Too heavy stays too heavy; anything else may pass,
    /// and the screen is drawn again: [`Debt`].)
    fn present(&mut self, index: usize, scene: &vello::Scene, pace: Pace) -> Result<(), Why> {
        self.present_draw(index, Draw::Scene(scene), pace)
    }

    /// Paints or blends a picture and shows it on one screen, as `present` says.
    fn present_draw(&mut self, index: usize, draw: Draw<'_>, pace: Pace) -> Result<(), Why> {
        // (Whether the GPU did a plain clear is asked of nobody: `Why::Cleared`.)
        let clears = pace == Pace::Whole && self.only_clears(index, &draw);
        let trouble = self.round.slow || self.round.failed;
        self.targets[index].debt.drawing(clears, trouble);
        let shown = self.show_draw(index, draw, pace);
        if let Some(target) = self.targets.get_mut(index) {
            target.debt.hear(shown, pace, Instant::now());
        }
        // A window given no picture to draw into, or not yet, owes one but has it painted: what
        // the next fade starts from is in its texture.
        if matches!(shown, Err(Why::NoPicture | Why::Late)) { Ok(()) } else { shown }
    }

    /// Whether a picture for the screen at `index` is nothing but a clear (`Painter::paint`).
    fn only_clears(&self, index: usize, draw: &Draw<'_>) -> bool {
        let on_clear = self.see_through(self.targets[index].id).is_some();
        matches!(draw, Draw::Scene(scene) if sp_render::shows_nothing(scene, on_clear))
    }

    /// `present_draw`'s work: whether the screen shows the picture now, or why it owes it.
    fn show_draw(&mut self, index: usize, draw: Draw<'_>, pace: Pace) -> Result<(), Why> {
        let target = &self.targets[index];
        let (id, w, h) = (target.id, target.wide(), target.high());
        // Not asked for after a picture the GPU was too slow with: it waits for the next try,
        // and nothing is said of it, since nothing went wrong with it. (A step of a fade between
        // two pictures kept in textures asks the painter for nothing, the last one neither.)
        // (Nor does a screen with nothing on it, which is only cleared: `Painter::paint`.)
        // A see-through screen is painted on clear, and shown solid as its alpha says.
        let see_through = self.see_through(id);
        if self.round.slow && !matches!(draw, Draw::Blend(..)) && !self.only_clears(index, &draw) {
            return Err(Why::Slow);
        }
        // A screen on planes is shown a picture painted on the processor, and a fade between
        // two of them, with no texture at all, where that can be.
        #[cfg(target_os = "linux")]
        let on_planes = self.present_on_planes(index, &draw, see_through);
        #[cfg(not(target_os = "linux"))]
        let on_planes: Option<Result<(), (Why, String)>> = None;
        let shown_already = on_planes.is_some();
        let view = self.targets[index].texture.create_view(&wgpu::TextureViewDescriptor::default());
        let noted = |painted: Result<(), sp_render::PaintError>| painted.map_err(|e| (Why::of(&e), e.to_string()));
        let laid = on_planes.is_none() && matches!(draw, Draw::Laid(_)) && {
            let texture = self.targets[index].texture.clone();
            self.lay_steady(id, &texture)
        };
        let painted = match (on_planes, draw) {
            (Some(shown), _) => shown,
            (None, Draw::Laid(_)) if laid => Ok(()),
            (None, Draw::Scene(scene) | Draw::Laid(scene)) => {
                noted(self.paint(scene, &view, w, h, see_through.is_some(), For::Window(id)))
            }
            (None, Draw::Blend(from, to, weights)) => {
                let blending = Instant::now();
                let drawn = self.blend.as_ref().is_some_and(|blend| {
                    blend.draw(&self.device, &self.queue, from, to, weights, &self.targets[index].texture)
                });
                self.held.since(Part::Paint, For::Window(id), blending);
                let why = "the fade's pictures are not this window's size";
                if drawn { Ok(()) } else { Err((Why::Failed, why.to_owned())) }
            }
            (None, Draw::Over(from, to, weights, of, _)) => {
                let texture = self.targets[index].texture.clone();
                noted(self.paint_over_video(from, to, weights, of, &texture, For::Window(id)))
            }
            // The planes would not show the step: the new picture, whole, at once.
            (None, Draw::Leave(_, to, _)) => {
                noted(self.paint(to.scene(), &view, w, h, see_through.is_some(), For::Window(id)))
            }
        };
        if painted.is_ok() && !shown_already {
            crate::gpu_finish::handed(&self.device, &self.queue, "a screen's picture");
        }
        let until = self.windows_until();
        // Testing aid: SOFTPRESENTER_OUTPUT_PANIC's `present` (see `PretendPanic`).
        if painted.is_ok() && self.panic_due(PanicPlace::Present) {
            self.targets[index].pretend_panic = true;
        }
        let Output { device, queue, targets, round, held, .. } = self;
        let target = &mut targets[index];
        if let Err((why, words)) = painted {
            round.failed = true;
            let message = format!("The output could not draw a frame, and keeps what it shows: {words}");
            if target.trouble.is_news(&message) {
                crate::applog::problem("output", &message);
            }
            return Err(why);
        }
        // (One shown already has no keys, and the phone pages were given its pixels:
        // `present_on_planes`.)
        let shown = if shown_already {
            Handed::Shown
        } else {
            show_in_window(device, queue, target, &view, see_through.map(solid_fill), held, until)
        };
        // (A picture painted into the texture and not taken by its display was seen by nobody: no
        // fade starts from it.)
        let refused = shown.owed().is_err() && target.onto.on_planes();
        #[cfg(target_os = "linux")]
        if let Onto::Planes(planes) = &mut target.onto {
            planes.in_texture = !shown_already && !refused;
        }
        round.presented |= shown == Handed::Shown;
        if refused {
            // (Its keys stay as they are too, showing the picture before, as the screen does.)
            round.failed = true;
            return shown.owed();
        }
        if let Some(more) = target.trouble.over() {
            crate::applog::event("output", &format!("The output draws again, after {more} more frames not drawn"));
        }
        if !shown_already {
            // The keys of this picture, made from it now, so they never show another moment. (A
            // picture not painted leaves its keys as they are, showing the picture before, as this
            // window does.)
            self.present_keys_of(index, pace);
            if copies_preview() {
                self.copy_preview_from(index);
            }
        }
        shown.owed()
    }

    /// In a screens-only copy (`copies_preview`): the picture just painted for the window at
    /// `index`, when it is the audience screen the live preview is of (the one looked at, or the
    /// first), copied small into the preview's back texture on the GPU, which makes it the
    /// newest for the phone pages: a scaled blit, where painting the picture a second time for
    /// the preview held up the screens on a computer as slow as a Pi.
    ///
    /// The window's picture may hold the room's code, which lets a phone run the screens, and
    /// the preview goes to every device let in: the copy is made without it (`CodeKept`). For
    /// the waiting screen whole it is black, as the show has nothing on; the place of the
    /// corner card is left black in the same pass, with nothing painted for it.
    fn copy_preview_from(&mut self, index: usize) {
        if self.preview_targets.len() < 2 {
            return;
        }
        if !self.previewed(index) {
            return;
        }
        // (The phone pages read the texture again, where they were last given pixels.)
        self.live_preview.set_pixels(None);
        let back = 1 - self.live_preview.newest().0.min(1);
        let Some(into) = self.preview_targets.get(back).cloned() else { return };
        let copying = Instant::now();
        let device = &self.device;
        let blitter = self.preview_blitter.get_or_insert_with(|| {
            wgpu::util::TextureBlitterBuilder::new(device, into.format()).sample_type(wgpu::FilterMode::Linear).build()
        });
        let from = &self.targets[index].texture;
        let to = into.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("live preview copy") });
        let place = place_inside((from.width(), from.height()), (into.width(), into.height()));
        let code = self.targets[index].code.all();
        if code == CodeHeld::Nothing && place == [0, 0, into.width(), into.height()] {
            let from = from.create_view(&wgpu::TextureViewDescriptor::default());
            blitter.copy(&self.device, &mut encoder, &from, &to);
        } else {
            // A screen of another shape keeps its shape, with black beside it; and black is
            // where the picture holds the room's code.
            let pass =
                self.preview_place.get_or_insert_with(|| SolidPass::new(&self.device, into.format(), Solid::AsIs));
            match code {
                CodeHeld::Nothing => pass.draw_in(&self.device, &mut encoder, from, &to, place, false),
                CodeHeld::Corner(held) => {
                    let without = covered_in(held, (from.width(), from.height()), place);
                    pass.draw_in_without(&self.device, &mut encoder, from, &to, place, without);
                }
                // (A part of no size: the picture is left black.)
                CodeHeld::Whole => pass.draw_in(&self.device, &mut encoder, from, &to, [0; 4], false),
            }
        }
        self.queue.submit([encoder.finish()]);
        self.held.since(Part::Paint, For::Preview, copying);
        self.previewed_at[0] = Instant::now();
        self.preview_debts[0] = Debt::default();
        // (No window shows it: only the phone pages are told.)
        self.live_preview.painted(back, false, false);
    }

    /// Whether the window at `index` is the audience screen the live preview is of in a
    /// screens-only copy: the one looked at, or the first.
    fn previewed(&self, index: usize) -> bool {
        let id = self.targets[index].id;
        if self.is_stage(id) || self.window_fill(id).is_some() {
            return false;
        }
        let looking = self.preview_audience();
        let first_audience = self.targets.iter().map(|target| target.id).find(|id| !self.is_stage(*id));
        if looking.is_nil() { first_audience == Some(id) } else { looking == id }
    }

    /// A screen's window was uncovered (`OutputMsg::Uncovered`): a picture it was given while it
    /// was covered may never have reached it (macOS shows none of a covered window's pictures).
    /// With no fade under way every screen is drawn again, as for any change. While one is under
    /// way that would cut it short, in every window and on NDI, for something nobody watching has
    /// any part in: it was cut so whenever another window came or went over a screen's. Instead
    /// the windows it runs in are shown its next step anyway, and every other window is shown
    /// again the picture it has (`show_windows_again`): now or, if it can't be, once the fade ends.
    fn uncovered(&mut self) {
        if self.fading.is_none() {
            self.draw(false);
            return;
        }
        let now = Instant::now();
        self.targets.iter_mut().for_each(|target| target.debt.owe(Why::Uncovered, now));
        self.show_windows_again();
    }

    /// A picture or a font the screens didn't have yet has been read (`OutputMsg::PictureRead`):
    /// a screen drawn meanwhile without it (a theme's picture is read the first time a slide
    /// needs it) is to be drawn with it. With no fade under way every screen is drawn again, as
    /// for any change. While one is under way that would cut it short, in every window and on
    /// NDI and DeckLink: the first slide showing a theme's picture cut on instead of dissolving,
    /// as the slides after it do. Instead the fade goes on to the new picture drawn again with
    /// it, as it goes on to a playing video's newest picture (the sides a cached fade drew
    /// before are let go), and every screen owes its picture anew: those that fade are shown it by
    /// the fade's last step, the others once the fade has ended.
    fn picture_read(&mut self) {
        if self.fading.is_none() {
            self.draw(false);
            return;
        }
        let frame = self.frame.clone();
        for index in 0..self.targets.len() {
            if self.targets[index].fade.is_none() {
                continue;
            }
            let (id, w, h) = {
                let target = &self.targets[index];
                (target.id, target.wide(), target.high())
            };
            let fresh = self.scene_for(id, &frame, w, h);
            if let Some(fade) = self.targets[index].fade.as_mut() {
                fade.cache = None;
                fade.over = None;
                fade.to = fresh;
            }
        }
        for at in 0..self.ndi_fades.len() {
            let of = self.ndi_fades[at].of;
            let (w, h) = self.ndi_size(of);
            let fresh = self.scene_for(of, &frame, w, h);
            let fade = &mut self.ndi_fades[at].fade;
            fade.cache = None;
            fade.over = None;
            fade.to = fresh;
        }
        if self.preview_fade.is_some() {
            let (w, h) = self.preview_size();
            let fresh = self.scene_for(self.preview_audience(), &frame, w, h);
            if let Some(fade) = self.preview_fade.as_mut() {
                fade.cache = None;
                fade.over = None;
                fade.to = fresh;
            }
        }
        // The slides kept over a video were drawn without it.
        self.steady.clear();
        let now = Instant::now();
        let debts = self.targets.iter_mut().map(|target| &mut target.debt).chain(&mut self.preview_debts);
        debts.for_each(|debt| debt.owe(Why::Changed, now));
        self.ndi_after_fade = Some(now);
    }

    /// Shows again, in each window that is owed it, the picture it already has: one copy into
    /// the window, nothing painted. A window is owed it when its X is to look different from
    /// the X it shows (see `close_button`), or when it was passed over, its next picture not
    /// having come in time (see `output/next_picture.rs`): the picture painted for it then, or
    /// a newer one since, is in its texture and never reached it. Without this a window passed
    /// over at a fade's last step went on showing a step of the fade, and one passed over at a
    /// cut the slide before, until something else was drawn. Not in a window that is fading,
    /// whose steps show it; nor in one with no picture painted yet, which shows it with its
    /// first. An X that couldn't be shown is tried again a few times, a moment apart; a window
    /// still waiting for its next picture is shown when that comes (its thread says so). A
    /// window uncovered during a fade is owed it too (see `uncovered`).
    fn show_windows_again(&mut self) {
        self.close_again_at = None;
        // While other screens fade, one not shown now is owed once the fade has ended.
        let pace = if self.fading.is_some() { Pace::Step } else { Pace::Whole };
        let until = self.windows_until();
        let now = Instant::now();
        for index in 0..self.targets.len() {
            let target = &self.targets[index];
            // (Not one whose next try is still to come: two windows given nothing would wake each
            // other, each trying at the pace of both.)
            let has_picture =
                target.debt.owes() && !target.debt.unpainted() && target.debt.again_at().is_none_or(|at| at <= now);
            let close_due = target.close != target.close_shown && target.close_tries < CLOSE_TRIES;
            if !(close_due || has_picture || target.passed_over.is_some()) || target.fade.is_some() {
                continue;
            }
            // A key shows its fill's picture as a key; any other window its own picture, solid
            // if it is see-through.
            let id = target.id;
            let (from, solid) = match self.window_fill(id) {
                Some(fill) => (fill, Some(Solid::Key)),
                None => (index, self.see_through(id).map(solid_fill)),
            };
            let Some(source) = self.targets.get(from) else { continue };
            if source.shown.is_none() || source.debt.unpainted() {
                continue;
            }
            let picture = source.texture.create_view(&wgpu::TextureViewDescriptor::default());
            let Output { device, queue, targets, held, close_again_at, .. } = self;
            let target = &mut targets[index];
            let shown = show_in_window(device, queue, target, &picture, solid, held, until);
            // What the window has to show is painted, so this settles what it owes, or doesn't: a
            // window whose late picture the system gave up on is tried again like any other.
            if !target.debt.unpainted() {
                target.debt.hear(shown.owed(), pace, Instant::now());
            }
            // (One still waiting for its next picture costs the X no try: it is shown when that comes.)
            if close_due && shown != Handed::Shown && target.passed_over.is_none() {
                target.close_tries += 1;
                if target.close_tries < CLOSE_TRIES {
                    *close_again_at = Some(Instant::now() + CLOSE_AGAIN_AFTER);
                }
            }
        }
    }

    /// Shows, in the windows of the screens that are its key, the key of the picture just
    /// painted for the window at `fill`: how solid each of its pixels is, as a grey, made from
    /// that very picture on the GPU (scaled, should their sizes differ).
    fn present_keys_of(&mut self, fill: usize, pace: Pace) {
        let keys: Vec<usize> = (0..self.targets.len())
            .filter(|key| *key != fill && self.window_fill(self.targets[*key].id) == Some(fill))
            .collect();
        if keys.is_empty() {
            return;
        }
        let picture = self.targets[fill].texture.create_view(&wgpu::TextureViewDescriptor::default());
        let until = self.windows_until();
        let Output { device, queue, targets, round, held, .. } = self;
        for key in keys {
            let target = &mut targets[key];
            let shown = show_in_window(device, queue, target, &picture, Some(Solid::Key), held, until);
            round.presented |= shown == Handed::Shown;
            round.failed |= shown.owed().is_err() && target.onto.on_planes();
            target.debt.hear(shown.owed(), pace, Instant::now());
        }
    }
}

/// What a fade cut short by a new picture is followed from: the whole picture nearer to what the
/// screen shows (the old one before half-way, the new one after), never the part-way mix itself.
/// A mix would hold both pictures, and the next one cut short would hold that mix and another,
/// so an operator clicking on faster than fades finish would pile slide on slide into every
/// frame, each slower to draw than the last, and keep the memory for all of them.
fn fade_from<T>(from: T, to: T, amount: f32) -> T {
    if amount < 0.5 { from } else { to }
}

/// What the next fade starts from when one is cut short. By a new picture: the picture the fade
/// was going to, however far it had got, as the operator's preview does. Stepping on faster than
/// fades finish then shows each slide in turn; starting from the nearer picture instead kept
/// the first slide on the screen for as long as the steps came quickly, the others passing
/// behind it. By a redraw of the same picture: the nearer of the two, as `fade_from` gives.
fn fade_start<T>(from: T, to: T, amount: f32, new_picture: bool) -> T {
    if new_picture { to } else { fade_from(from, to, amount) }
}

/// How a screen being identified is marked: three quick breaths of its colour, from a tenth to a
/// fifth of the way over the picture and back, about 0.7 s each; then a steady tenth.
const IDENTIFY_BREATHS: f32 = 3.0;
const IDENTIFY_BREATH: f32 = 0.7;

/// How strongly an identified screen's colour lies over it, `seconds` after identifying began.
fn identify_strength(seconds: f32) -> f32 {
    if seconds >= IDENTIFY_BREATHS * IDENTIFY_BREATH {
        return 0.10;
    }
    0.15 - 0.05 * (seconds / IDENTIFY_BREATH * std::f32::consts::TAU).cos()
}

/// Lays an identified screen's marks over its picture: its colour over the whole picture at
/// `strength`, and a solid border of it round the edge.
fn identify_marks(scene: &mut vello::Scene, color: sp_model::Rgba, strength: f32, w: u32, h: u32) {
    use vello::kurbo::{Affine, Rect, Stroke};
    use vello::peniko::{Color, Fill};
    let (w, h) = (f64::from(w), f64::from(h));
    let solid = Color::from_rgba8(color.r, color.g, color.b, 255);
    scene.fill(Fill::NonZero, Affine::IDENTITY, solid.with_alpha(strength), None, &Rect::new(0.0, 0.0, w, h));
    let border = (h / 1080.0 * 16.0).max(6.0);
    let half = border / 2.0;
    scene.stroke(&Stroke::new(border), Affine::IDENTITY, solid, None, &Rect::new(half, half, w - half, h - half));
}

/// Nothing: a see-through screen's colour where nothing is drawn.
const CLEAR: sp_model::Rgba = sp_model::Rgba { r: 0, g: 0, b: 0, a: 0 };

/// What a screen shows while it is switched off, or while its kind is: no media, no slide,
/// nothing over it and no announcement; its own background only (black, or clear for a
/// see-through screen), with a stage screen's layout, or the main theme.
fn switched_off(stage_layout: Option<&Arc<Theme>>, theme: &Arc<Theme>) -> Content {
    (None, None, None, stage_layout.unwrap_or(theme).clone(), None)
}

/// Black, filling a target of this size.
fn black(w: u32, h: u32) -> vello::Scene {
    use vello::kurbo::{Affine, Rect};
    use vello::peniko::{Color, Fill};
    let mut scene = vello::Scene::new();
    scene.fill(Fill::NonZero, Affine::IDENTITY, Color::BLACK, None, &Rect::new(0.0, 0.0, f64::from(w), f64::from(h)));
    scene
}

/// A see-through screen's covered edges are clear: what is drawn there is cut away, where a
/// solid screen covers it with its colour.
fn cut_covered_edges(
    scene: vello::Scene,
    mask: [f32; 4],
    placement: sp_render::Placement,
    w: u32,
    h: u32,
) -> vello::Scene {
    use vello::kurbo::{Affine, Rect};
    let [left, top, right, bottom] = mask.map(|edge| f64::from(edge.max(0.0)));
    if left + top + right + bottom <= 0.0 {
        return scene;
    }
    let (x, y, fitted, _) = placement.slide_area(w, h);
    let (slide_w, slide_h) = (f64::from(sp_model::SLIDE_WIDTH), f64::from(sp_model::SLIDE_HEIGHT));
    let to_target = Affine::translate((x, y)) * Affine::scale(fitted / slide_w);
    let mut cut = vello::Scene::new();
    cut.push_clip_layer(
        vello::peniko::Fill::NonZero,
        to_target,
        &Rect::new(left, top, slide_w - right, slide_h - bottom),
    );
    cut.append(&scene, None);
    cut.pop_layer();
    cut
}

/// A theme without its background colour and picture, for a see-through screen. Those made
/// are kept in `kept` with the theme each was made from, so a theme is copied once rather than
/// at every drawing (a few are kept: a theme changed is a new one); one with neither is itself.
fn plain_theme(kept: &mut Vec<(Arc<Theme>, Arc<Theme>)>, theme: &Arc<Theme>) -> Arc<Theme> {
    if theme.background.is_none() && theme.background_picture.is_none() {
        return theme.clone();
    }
    if let Some((_, plain)) = kept.iter().find(|(of, _)| Arc::ptr_eq(of, theme)) {
        return plain.clone();
    }
    let plain = Arc::new(Theme { background: None, background_picture: None, ..(**theme).clone() });
    if kept.len() >= 8 {
        kept.remove(0);
    }
    kept.push((theme.clone(), plain.clone()));
    plain
}

/// What a see-through screen draws of what a screen shows. It leaves out what would cover the
/// whole picture and hide the camera a switcher lays it over: the media behind the words, and
/// the background colour and picture of the slides' theme and of the announcements' (`plain`
/// gives a theme without them). Everything placed on a slide stays: the words, the layout's and
/// the slide's own shapes and pictures (a lower third's bar, say), the props, the message, the
/// copyright line, and the announcements' words. (A graphic meant to go over the camera belongs
/// in a prop, which can hold a picture or a video with clear parts.)
///
/// `stands_in`: the content is an announcement's video in the place of the media
/// (`Output::told_show`). That video is the Announcements layer's own, which a see-through
/// screen shows, so it stays; the layer's black beside it does not.
fn see_through_content(content: Content, stands_in: bool, mut plain: impl FnMut(&Arc<Theme>) -> Arc<Theme>) -> Content {
    let (media, slide, overlay, theme, announcement) = content;
    let announcement = announcement.map(|shown| Announcement { theme: plain(&shown.theme), ..shown });
    (media.filter(|_| stands_in), slide, overlay, plain(&theme), announcement)
}

/// What became of a painted picture handed to a screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Handed {
    Shown,
    /// Its window is covered: it keeps the picture it has, and is drawn again once uncovered.
    Covered,
    /// It isn't shown, and still owed.
    Not(Why),
}

impl Handed {
    /// Why the screen owes the picture still, if it does.
    fn owed(self) -> Result<(), Why> {
        match self {
            Handed::Shown | Handed::Covered => Ok(()),
            Handed::Not(why) => Err(why),
        }
    }
}

/// Shows a painted picture on a screen: through a solid pass when `solid` asks (a see-through
/// picture, which a window shows solid, or a key), else as it is. `until` is how long this pass
/// may wait for its windows' next pictures while NDI or DeckLink are drawn for too
/// (`Output::windows_until`).
fn show_in_window(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &mut Target,
    picture: &wgpu::TextureView,
    solid: Option<Solid>,
    held: &mut Held,
    until: Option<Instant>,
) -> Handed {
    // A minimised window is shown nothing: its pictures are drawn again when it has a size
    // (`Output::resize`). Asked, Windows gives it none, or one nobody sees. Nothing waits for it
    // here, on the thread that draws every screen: a drawing that showed no window at all is
    // paced by the thread's loop (`Output::pace_steps`).
    if target.minimised {
        crate::reports::stats::bump(NotShown::Covered.count());
        held.window_shown(false);
        return Handed::Covered;
    }
    #[cfg(test)]
    if let Onto::Aid(display) = &mut target.onto {
        let shown = display.pop_front().unwrap_or(Handed::Shown);
        if shown == Handed::Shown {
            target.close_shown = target.close;
        }
        return shown;
    }
    #[cfg(target_os = "linux")]
    if matches!(target.onto, Onto::Planes(_)) {
        let shown = planes::show_texture(device, queue, target, picture, solid, held);
        held.window_shown(shown.is_ok());
        return match shown {
            Ok(()) => Handed::Shown,
            Err(why) => {
                crate::reports::stats::bump(NotShown::SetUp.count());
                Handed::Not(why)
            }
        };
    }
    let shown = show_in_window_timed(device, queue, target, picture, solid, held, until);
    held.window_shown(shown.is_ok());
    match shown {
        Ok(()) => Handed::Shown,
        Err(why) => {
            crate::reports::stats::bump(why.count());
            Why::not_shown(why).map_or(Handed::Covered, Handed::Not)
        }
    }
}

/// [`show_in_window`]'s work, each step timed for the log.
fn show_in_window_timed(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &mut Target,
    picture: &wgpu::TextureView,
    solid: Option<Solid>,
    held: &mut Held,
    until: Option<Instant>,
) -> Result<(), NotShown> {
    let window = For::Window(target.id);
    let Some(InWindow { next: asked, blitter, close_mark }) = target.onto.window() else {
        return Err(NotShown::SetUp);
    };
    // A window whose surface isn't set up is set up first, or skipped this frame. One resized
    // while its next picture was still to come is set up once that has come: the picture is
    // of the old size, and is let go.
    if !target.configured {
        if asked.waiting() {
            let acquiring = Instant::now();
            let came = asked.take(next_picture::wait_for(true, until, acquiring));
            held.since(Part::Acquire, window, acquiring);
            if matches!(came, Next::NotYet) {
                return Err(NotShown::Late);
            }
        }
        let setting_up = Instant::now();
        target.configured = crate::first_picture::set_up(false, || configure(device, asked.surface(), &target.config));
        let pausing = held.since(Part::Setup, window, setting_up);
        if !target.configured {
            std::thread::sleep(Duration::from_millis(8));
            held.since(Part::Pause, window, pausing);
            return Err(NotShown::SetUp);
        }
    }
    // A picture for a part of the window is put there by a pass too, as it is unless it must
    // be shown another way.
    let solid = solid.or(target.part.map(|_| Solid::AsIs));
    if let Some(shown) = solid
        && target.pass.as_ref().is_none_or(|pass| pass.shown() != shown || pass.format() != target.config.format)
    {
        let setting_up = Instant::now();
        target.pass = Some(SolidPass::new(device, target.config.format, shown));
        held.since(Part::Setup, window, setting_up);
    }
    // A lost or outdated surface is set up again and tried once more; anything else
    // (hidden window, timeout) skips this frame: it is drawn again when it is uncovered, or in a
    // moment ([`Debt`]).
    for attempt in 0..2 {
        // The window's next picture comes from its own thread, waited for a short while at
        // most: one that doesn't come (the window system isn't taking the window's pictures
        // back for the moment) is looked for again, briefly, at the next drawing, and the
        // window keeps the picture it shows meanwhile.
        let acquiring = Instant::now();
        let came = asked.take(next_picture::wait_for(asked.waiting(), until, acquiring));
        let after = held.since(Part::Acquire, window, acquiring);
        let next = match came {
            Next::Came(next) => {
                // Said in the log, so a window that stood still says for how long. (One passed
                // over for less than a display keeping up could take, while NDI or DeckLink
                // were drawn for, says nothing: that is every picture of a 30 Hz display.)
                if let Some(since) = target.passed_over.take()
                    && (std::mem::take(&mut target.passed_over_said) || since.elapsed() >= next_picture::ASKED_WAIT)
                {
                    crate::applog::event(
                        "output",
                        &format!(
                            "The window of \"{}\" was given its next picture after {:.0} ms.",
                            target.name,
                            since.elapsed().as_secs_f64() * 1000.0
                        ),
                    );
                }
                next
            }
            Next::NotYet => {
                let since = *target.passed_over.get_or_insert(acquiring);
                if !target.passed_over_said && since.elapsed() >= next_picture::ASKED_WAIT {
                    target.passed_over_said = true;
                    crate::applog::event(
                        "output",
                        &format!(
                            "The window of \"{}\" was not given its next picture by the system within {} ms. \
                             The other screens go on; it keeps the picture it shows until the next comes.",
                            target.name,
                            next_picture::ASKED_WAIT.as_millis()
                        ),
                    );
                }
                return Err(NotShown::Late);
            }
        };
        let given =
            matches!(next, Some(wgpu::CurrentSurfaceTexture::Success(_) | wgpu::CurrentSurfaceTexture::Suboptimal(_)));
        target.picture_in_hand = given;
        // Testing aid: SOFTPRESENTER_OUTPUT_PANIC's `present` (see `PretendPanic`): with what the
        // window system gave in hand (the window's next picture, where it gives one; a window
        // that is covered is given none), which is let go as the thread unwinds.
        if std::mem::take(&mut target.pretend_panic) {
            let picture = if given { "with a window picture" } else { "without a window picture" };
            panic!(
                "Testing aid: the screens' thread panics here (Present), {picture}, as SOFTPRESENTER_OUTPUT_PANIC asks"
            );
        }
        if given {
            // Testing aid: SOFTPRESENTER_LOSE_GPU (see `graphics_lost::aid`).
            crate::graphics_lost::aid(device, crate::graphics_lost::Place::ScreensPicture);
        }
        let Some(next) = next else {
            target.configured = false;
            return Err(NotShown::SetUp);
        };
        match next {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                let surface_view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
                match (solid, &target.pass) {
                    (Some(_), Some(pass)) => match target.part {
                        Some(part) => pass.draw_in(device, &mut encoder, picture.texture(), &surface_view, part, false),
                        None => pass.draw(device, &mut encoder, picture, &surface_view),
                    },
                    _ => blitter.copy(device, &mut encoder, picture, &surface_view),
                }
                // The X over it, in this window's picture only: never in the texture the
                // picture came from, which keys, stage screens and fades are made from.
                if let Some(drawn) = target.close {
                    let size = (target.config.width, target.config.height);
                    let square = crate::close_button::square(size.0, drawn.scale);
                    close_mark.draw(queue, &mut encoder, &surface_view, size, square, &drawn.look());
                }
                queue.submit([encoder.finish()]);
                let presenting = held.since(Part::Blit, window, after);
                queue.present(frame);
                target.picture_in_hand = false;
                held.since(Part::Present, window, presenting);
                crate::gpu_finish::handed(device, queue, "a screen's picture put into its window");
                // Said once each time the X comes, so a test of it can see it reached the window.
                if target.close_shown.is_none() && target.close.is_some() {
                    crate::applog::event(
                        "output",
                        &format!("The window of \"{}\" shows its close button.", target.name),
                    );
                }
                target.close_shown = target.close;
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost if attempt == 0 => {
                target.configured =
                    crate::first_picture::set_up(false, || configure(device, asked.surface(), &target.config));
                held.since(Part::Setup, window, after);
                if !target.configured {
                    return Err(NotShown::SetUp);
                }
            }
            // A hidden window shows nothing; wait a moment so a fade does not spin.
            nothing => {
                let why = NotShown::of(&nothing);
                std::thread::sleep(Duration::from_millis(8));
                held.since(Part::Pause, window, after);
                return Err(why);
            }
        }
    }
    Err(NotShown::SetUp)
}

/// How a see-through picture of this alpha is shown in a window: solid, its colours straight
/// or premultiplied.
fn solid_fill(alpha: crate::screens::Alpha) -> Solid {
    match alpha {
        crate::screens::Alpha::Straight => Solid::Straight,
        crate::screens::Alpha::Premultiplied => Solid::Premultiplied,
    }
}

/// A black picture at NDI's size, or a clear one.
fn black_pixels(clear: bool) -> Arc<Vec<u8>> {
    let (w, h) = NDI_SIZE;
    let pixel = if clear { [0; 4] } else { [0, 0, 0, 255] };
    Arc::new(pixel.repeat(w as usize * h as usize))
}

/// How a picture of a screen this see-through (or solid) is sent over NDI.
fn ndi_sent(see_through: Option<crate::screens::Alpha>) -> sp_ndi::Sent {
    match see_through {
        None => sp_ndi::Sent::Opaque,
        Some(crate::screens::Alpha::Straight) => sp_ndi::Sent::Straight,
        Some(crate::screens::Alpha::Premultiplied) => sp_ndi::Sent::Premultiplied,
    }
}

/// Whether a screen that keeps a theme of its own was given, in the new list, the same theme
/// with another look for the end of a song's mark and nothing else changed
/// ([`only_end_look_differs`]).
fn own_end_look_changed(was: &[(Uuid, Arc<Theme>)], now: &[(Uuid, Arc<Theme>)]) -> bool {
    now.iter().any(|(screen, now)| was.iter().any(|(have, was)| have == screen && only_end_look_differs(was, now)))
}

/// What the log says of a last slide drawn without the end of a song's mark (or one of its two).
fn end_mark_left_out_words(why: sp_render::MarkLeftOut) -> &'static str {
    match why {
        sp_render::MarkLeftOut::NoRoom => {
            "the end of a song's mark was left out: no room under the words of the last slide, even at its smallest"
        }
        sp_render::MarkLeftOut::OverTheOtherLanguage => {
            "the end of a song's mark was left out under one language's words of the last slide, on purpose: it would lie over the other language's words beside them"
        }
    }
}

/// The theme a screen's slides are drawn with: its own, if it has one, or the one the slide
/// came with (the main theme, or a song's own).
fn screen_theme(themes: &[(Uuid, Arc<Theme>)], screen: Uuid, slide_theme: &Arc<Theme>) -> Arc<Theme> {
    themes.iter().find(|(have, _)| *have == screen).map_or_else(|| slide_theme.clone(), |(_, own)| own.clone())
}

/// Testing aid: whether the picture of the output SOFTPRESENTER_CAPTURE_OUTPUT asks for is
/// still to be taken.
static CAPTURE_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Testing aid: whether the file SOFTPRESENTER_CAPTURE_OUTPUT_WHEN names is there.
fn capture_asked_for() -> bool {
    capture_wanted()
        && crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_OUTPUT_WHEN")
            .is_some_and(|file| std::path::Path::new(&file).exists())
}

fn capture_wanted() -> bool {
    crate::testing_aids::capture_set("SOFTPRESENTER_CAPTURE_OUTPUT")
        && !CAPTURE_DONE.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod scaled_down_tests {
    use super::scaled_down;

    #[test]
    fn a_picture_made_smaller_is_the_mean_of_each_block_and_keeps_its_edges() {
        // Four by two, left half black and right half white: two by one keeps the halves.
        let (black, white) = ([0, 0, 0, 255], [255, 255, 255, 255]);
        let picture: Vec<u8> = [black, black, white, white, black, black, white, white].concat();
        assert_eq!(scaled_down(&picture, (4, 2), (2, 1)), Some([black, white].concat()));
        // One pixel for the whole: the mean.
        assert_eq!(scaled_down(&picture, (4, 2), (1, 1)), Some(vec![127, 127, 127, 255]));
        // Never larger than asked, never read past the picture, and a wrong size is refused.
        assert_eq!(scaled_down(&picture, (4, 2), (3, 2)).map(|small| small.len()), Some(3 * 2 * 4));
        assert_eq!(scaled_down(&picture, (4, 3), (2, 1)), None);
        assert_eq!(scaled_down(&picture, (4, 2), (0, 1)), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stream's screen sent premultiplied, on a box's first display, with its key on the
    /// second, the two opened as one pair: the key has no window and no display of its own
    /// (its planes are set in the fill's commits), the slides are painted on the processor,
    /// and the display's planes fade two pictures by their alphas.
    fn keyed_pair() -> ClearRoad {
        ClearRoad {
            see_through: Some(crate::screens::Alpha::Premultiplied),
            key_from_picture: false,
            on_processor: true,
            planes_blend: true,
        }
    }

    /// The defect: every step of such a screen's dissolve was painted whole on the processor
    /// (135 ms a step on a Raspberry Pi 5, 4 pictures in 0.4 s), though its two sides were kept
    /// painted for the planes. Each step is now the two kept pictures at the planes' alphas.
    #[test]
    fn a_keyed_see_through_screens_dissolve_is_stepped_by_the_planes_alphas() {
        assert_eq!(fades_clear(keyed_pair()), Ok(()));
        let step = |clear: Result<(), &str>, sides_kept: bool| {
            step_road(StepFacts { see_through: true, clear_on_planes: clear.is_ok() && sides_kept, over_video: false })
        };
        assert_eq!(step(fades_clear(keyed_pair()), true), StepRoad::Planes);
        // With its sides not kept (a video plays), it is painted, as it was.
        assert_eq!(step(fades_clear(keyed_pair()), false), StepRoad::Painted);
        // A solid screen's fade goes on from what it keeps, whatever its planes do.
        assert_eq!(
            step_road(StepFacts { see_through: false, clear_on_planes: false, over_video: false }),
            StepRoad::Kept
        );
        assert_eq!(
            step_road(StepFacts { see_through: false, clear_on_planes: true, over_video: false }),
            StepRoad::Kept
        );
    }

    /// The defect: a message shown over a playing video cut in where the settings ask for a
    /// dissolve, when the screens' thread woke for the overlay before the frame that follows
    /// it had come. The frame is waited for after an overlay that brings one, and only then.
    #[test]
    fn the_frame_is_waited_for_after_an_overlay_with_another_message() {
        let none = Overlay::default();
        let shown = Overlay { message: Some(("Amazing Grace".to_owned(), Default::default())), ..Overlay::default() };
        assert!(overlay_brings_show(&none, &shown));
        assert!(overlay_brings_show(&shown, &none));
        assert!(overlay_brings_show(&none, &Overlay { copyright: Some("Public domain".to_owned()), ..none.clone() }));
        // The window sends no frame after these: nothing is waited for.
        assert!(!overlay_brings_show(&shown, &shown.clone()));
        assert!(!overlay_brings_show(&shown, &Overlay { clock_12: true, ..shown.clone() }));
        assert!(!overlay_brings_show(
            &none,
            &Overlay { stage_message: Some("Two minutes".to_owned()), ..none.clone() }
        ));
    }

    /// The defect: a video on a see-through screen was always painted into the slide, from
    /// pixels FFmpeg converted, also where the computer's own decoder could have put its
    /// pictures on a plane of the display. An announcement's video that stands in for the
    /// media now goes onto the plane under such a screen's slide too.
    #[test]
    fn an_announcements_video_goes_under_a_see_through_screens_slide_on_a_displays_planes() {
        use crate::screens::Alpha;
        let pair = UnderClear {
            see_through: Some(Alpha::Premultiplied),
            on_planes: true,
            edges_covered: false,
            stands_in: true,
        };
        assert!(under_clear(pair));
        // The media behind the words is left out by a see-through screen, as it was.
        assert!(!under_clear(UnderClear { stands_in: false, ..pair }));
        // A plane shows colours multiplied by their alpha only; a window has no planes; covered
        // edges are cut from the whole picture.
        assert!(!under_clear(UnderClear { see_through: Some(Alpha::Straight), ..pair }));
        assert!(!under_clear(UnderClear { on_planes: false, ..pair }));
        assert!(!under_clear(UnderClear { edges_covered: true, ..pair }));
        // A solid screen shows the video behind its slide wherever it is shown.
        let solid = UnderClear { see_through: None, on_planes: false, edges_covered: true, stands_in: false };
        assert!(under_clear(solid));
        // A fade over the video on its plane is stepped from the two pictures it keeps, mixed
        // into the plane above the video's, see-through or not: never by the two planes'
        // alphas (the lower one holds the video), and never painted whole.
        for clear_on_planes in [false, true] {
            for see_through in [false, true] {
                let facts = StepFacts { see_through, clear_on_planes, over_video: true };
                assert_eq!(step_road(facts), StepRoad::Kept);
            }
        }
    }

    /// Where the planes can't show a see-through screen's fade, each step is painted, and the
    /// log is given the reason.
    #[test]
    fn a_see_through_fade_the_planes_cannot_show_is_painted_and_says_why() {
        let painted = |road: ClearRoad| {
            let why = fades_clear(road).expect_err("not on the planes");
            assert_eq!(
                step_road(StepFacts { see_through: true, clear_on_planes: false, over_video: false }),
                StepRoad::Painted
            );
            why
        };
        let straight = ClearRoad { see_through: Some(crate::screens::Alpha::Straight), ..keyed_pair() };
        assert!(painted(straight).contains("sent straight"));
        // A key in a window, or on a display opened by itself, is made from the fill's picture.
        assert!(painted(ClearRoad { key_from_picture: true, ..keyed_pair() }).contains("its key"));
        assert!(painted(ClearRoad { on_processor: false, ..keyed_pair() }).contains("on the GPU"));
        assert!(painted(ClearRoad { planes_blend: false, ..keyed_pair() }).contains("no second plane"));
        assert!(fades_clear(ClearRoad { see_through: None, ..keyed_pair() }).is_err());
    }

    /// Every kind of fade on a see-through screen is a sum of its two pictures that two planes
    /// over black show exactly: the upper at the new picture's share, the lower at the old
    /// one's of what the upper leaves. From its first step to its last, and never brighter
    /// than the two.
    #[test]
    fn every_step_of_a_see_through_fade_is_two_plane_alphas() {
        let solid = f32::from(sp_kms::plan::SOLID);
        for kind in sp_model::TransitionKind::ALL {
            for step in 0..=40 {
                let amount = step as f32 / 40.0;
                let weights = sp_render::see_through_weights(kind, amount);
                let alphas = sp_kms::plan::alphas(weights.from, weights.to, weights.plus)
                    .unwrap_or_else(|| panic!("{kind:?} at {amount}: {weights:?} is not two planes' alphas"));
                let (upper, lower) = (f32::from(alphas.to) / solid, f32::from(alphas.from) / solid);
                assert!((upper - weights.to).abs() < 1e-4, "{kind:?} at {amount}: the new picture's share");
                assert!(((1.0 - upper) * lower - weights.from).abs() < 1e-4, "{kind:?} at {amount}: the old one's");
                assert!(weights.from + weights.to <= 1.0 + 1e-6, "{kind:?} at {amount}: no brighter than the two");
            }
            if kind != sp_model::TransitionKind::Cut {
                let start = sp_render::see_through_weights(kind, 0.0);
                assert_eq!((start.from, start.to), (1.0, 0.0), "{kind:?} starts on the old picture");
            }
            let end = sp_render::see_through_weights(kind, 1.0);
            assert_eq!((end.from, end.to), (0.0, 1.0), "{kind:?} ends on the new picture");
        }
    }

    /// A step that reaches its display later is worked out for then: further on than one
    /// shown now, the same with nothing ahead, and whole once its landing is past the end.
    #[test]
    fn a_fades_step_is_worked_out_for_when_it_reaches_the_display() {
        let ms = Duration::from_millis;
        let now = |since: u64| fade_amount_in(ms(since), Duration::ZERO, 0.4);
        assert_eq!(now(0), 0.0);
        assert_eq!(now(200), 0.5);
        assert_eq!(now(400), 1.0);
        // Two refreshes at 23.976 a second ahead: where the fade's clock is then.
        assert_eq!(fade_amount_in(ms(100), ms(83), 0.4), now(183));
        assert!(fade_amount_in(ms(0), ms(42), 0.4) > 0.0, "the first refresh shows a step");
        assert_eq!(fade_amount_in(ms(330), ms(83), 0.4), 1.0);
        let mut before = 0.0;
        for since in (0..=400).step_by(20) {
            let amount = fade_amount_in(ms(since), ms(42), 0.4);
            assert!(amount >= before && amount >= now(since));
            before = amount;
        }
    }

    #[test]
    fn a_fades_log_line_says_when_its_first_step_was_on_the_display() {
        assert_eq!(first_step_words(None, None), "");
        assert_eq!(first_step_words(None, Some(Duration::from_millis(3))), "");
        let words = first_step_words(Some(Duration::from_micros(38_400)), None);
        assert_eq!(words, "; its first step was on the display 38 ms after it was asked for");
        let words = first_step_words(Some(Duration::from_micros(38_400)), Some(Duration::from_micros(37_900)));
        assert!(words.ends_with("38 ms after it was asked for (worked out for 38 ms after)"));
    }

    #[test]
    fn a_cuts_log_line_says_when_it_was_on_the_display_and_when_it_was_handed_over() {
        let words = cut_shown_words(Duration::from_micros(51_600), Duration::from_micros(9_400));
        assert_eq!(words, "A cut was on the display 52 ms after it was asked for (handed to the display 9 ms after)");
    }

    #[test]
    fn a_fade_step_that_can_never_be_drawn_is_told_from_one_that_was_late() {
        assert!(step_never_drawn(Err(Why::Failed)));
        // A display that won't take the step's planes: painted from here on, unless it was busy.
        assert!(step_never_drawn(Err(Why::Refused)));
        // Shown, or only late (to be tried again), or too much to draw: the fade keeps its pictures.
        for drawn in [Ok(()), Err(Why::Busy), Err(Why::Slow), Err(Why::TooMuch)] {
            assert!(!step_never_drawn(drawn), "{drawn:?}");
        }
    }

    #[test]
    fn a_fades_log_line_says_what_the_videos_plane_showed_meanwhile() {
        assert_eq!(fade_plane_words(None, None), "");
        assert_eq!(fade_plane_words(Some((10, 1)), None), "", "the screens on planes are gone");
        assert_eq!(fade_plane_words(Some((10, 1)), Some((10, 1))), "", "no picture came");
        assert_eq!(
            fade_plane_words(Some((100, 2)), Some((124, 3))),
            "; a video's own plane showed 24 pictures meanwhile, 1 passed over"
        );
    }

    #[test]
    fn the_slide_over_a_video_is_painted_ahead_only_while_the_video_opens_for_a_plane() {
        assert!(paints_for_opening(true, false, false, true));
        assert!(!paints_for_opening(false, false, false, true), "no video is opening");
        assert!(!paints_for_opening(true, true, false, true), "its first picture has come: the drawing paints it");
        assert!(!paints_for_opening(true, false, false, false), "the video would be painted with the slide");
        // Another video plays on while this one opens: the picture is that one's.
        assert!(paints_for_opening(true, true, true, true));
        assert!(!paints_for_opening(false, true, true, true) && !paints_for_opening(true, true, true, false));
    }

    #[test]
    fn how_often_the_slide_over_a_video_is_made_again_is_said_every_few_seconds() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut made = OverMade::default();
        assert_eq!(made.add(at(0)), None, "the first only starts the count");
        for step in 1..50 {
            assert_eq!(made.add(at(step * 100)), None);
        }
        let line = made.add(at(5000)).expect("said after five seconds");
        assert!(line.contains("made again 50 times in 5.0 s (10 a second)"), "{line}");
        // The count starts again, and one left from an earlier video is not carried on.
        assert_eq!(made.add(at(5100)), None);
        assert_eq!(made.add(at(60_000)), None);
        assert_eq!(made.times, 0);
    }

    /// The start's hand-off on OpenGL: a wait for the other thread's painters ends when they are
    /// said to be made, when the other end is let go without it (not made), or after `most`, as
    /// `PAINTERS_WAIT` ends it, saying so at every step meanwhile.
    #[test]
    fn a_wait_for_the_other_threads_painters_ends_made_not_made_or_after_the_most() {
        let step = Duration::from_millis(10);
        let (made, told) = channel::<()>();
        made.send(()).unwrap();
        assert_eq!(wait_for_painters(&told, Painters::Screens, Duration::from_secs(5), step), Waited::Made);
        drop(made);
        assert_eq!(wait_for_painters(&told, Painters::Window, Duration::from_secs(5), step), Waited::NotMade);
        let (_kept, never) = channel::<()>();
        let began = Instant::now();
        let most = Duration::from_millis(60);
        assert_eq!(wait_for_painters(&never, Painters::Screens, most, Duration::from_millis(25)), Waited::TooLong);
        assert!((most..Duration::from_secs(5)).contains(&began.elapsed()), "{:?}", began.elapsed());
        // Made a while after the wait began, after some of its steps.
        let (made, told) = channel::<()>();
        let later = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            made.send(()).unwrap();
        });
        assert_eq!(wait_for_painters(&told, Painters::Window, Duration::from_secs(5), step), Waited::Made);
        later.join().unwrap();
        // A wait that ran out is a problem a report keeps as it is.
        let scrubber = crate::log_scrub::Scrubber::new(Some(r"C:\Users\Ana"), Some("Ana"));
        for whose in [Painters::Screens, Painters::Window] {
            let words = painters_waited_words(Waited::TooLong, whose, PAINTERS_WAIT, PAINTERS_WAIT);
            assert!(words.contains("within 60 s"), "{words}");
            let line = format!("[gpu] {words}");
            assert_eq!(crate::reports::scrub::problem_line(&line, &scrubber), Some(line.clone()), "kept: {line}");
        }
    }

    /// At a Room box following a main, the box's own test pattern (an admin's `test bars`) shows
    /// over the main's overlay, and goes again; the rest of the box's own overlay isn't shown,
    /// and the main's own changes keep the pattern over them.
    #[test]
    fn a_room_boxs_test_pattern_shows_over_the_mains_picture() {
        use crate::props::TestPattern;
        let mut over = OverFollowed::default();
        let main = Overlay { copyright: Some("Main's words".to_owned()), ..Overlay::default() };
        assert_eq!(over.main_came(main.clone()), main);
        let own =
            |test_pattern| Overlay { copyright: Some("The box's own".to_owned()), test_pattern, ..Overlay::default() };
        assert_eq!(over.own(&own(None)), None, "the box's own overlay isn't shown");
        let shown = over.own(&own(Some(TestPattern::ColorBars))).expect("the bars go to the screens");
        assert_eq!(shown.test_pattern, Some(TestPattern::ColorBars));
        assert_eq!(shown.copyright, main.copyright, "over the main's overlay");
        assert_eq!(over.own(&own(Some(TestPattern::ColorBars))), None, "nothing new");
        let next = Overlay { copyright: Some("Main's next".to_owned()), ..Overlay::default() };
        assert_eq!(over.main_came(next.clone()).test_pattern, Some(TestPattern::ColorBars), "kept over its change");
        assert_eq!(over.own(&own(None)), Some(next), "and gone again");
    }

    #[test]
    fn a_slow_video_copy_says_which_call_waited() {
        let ms = Duration::from_micros;
        let work = sp_render::PlanesWork {
            textures: ms(0),
            bytes: ms(800),
            colours: ms(979_000),
            binding: ms(40),
            recording: ms(30),
            submit: ms(30),
        };
        assert_eq!(
            slow_copy_words(ms(981_000), ms(1_100), work),
            "A picture of the video took 981.0 ms to hand to the GPU: 1.1 ms making its texture, 0.0 ms making the \
             textures its planes go into, 0.8 ms handing over their bytes, 979.1 ms asking for the colours (979.0 ms \
             writing the colours' rows, 0.0 ms binding the textures, 0.0 ms recording the pass, 0.0 ms handing it to \
             the GPU's queue)"
        );
        // A picture that came as colours already (no planes) says nothing went into them.
        let said = slow_copy_words(ms(120_000), ms(119_000), sp_render::PlanesWork::default());
        assert!(said.starts_with("A picture of the video took 120.0 ms to hand to the GPU: 119.0 ms making"), "{said}");
        assert!(said.contains("0.0 ms asking for the colours (0.0 ms writing"), "{said}");
    }

    #[test]
    fn a_minimised_window_is_said_with_the_size_it_keeps() {
        assert_eq!(
            minimised_words("Main", (1280, 720)),
            "The window of \"Main\" says it has no size (minimised): its pictures go on being drawn at 1280 x 720, \
             and nothing is set up again"
        );
    }

    #[test]
    fn the_screens_stand_still_only_while_nothing_but_the_stage_clock_is_drawn() {
        let start = Instant::now();
        let due = |s: &mut Stillness, second, paints| {
            s.due_in(start + Duration::from_secs(second), paints).map(|due| due.as_secs())
        };
        let kept = PICTURES_KEPT.as_secs();
        let mut screens = Stillness::new(start);
        // A slide goes on: counted from when it was drawn, and again from the next one.
        assert_eq!(due(&mut screens, 5, 2), Some(kept));
        assert_eq!(due(&mut screens, 25, 2), Some(kept - 20));
        assert_eq!(due(&mut screens, 26, 3), Some(kept));
        // The stage screens' clock goes on being drawn, and the screens still stand still.
        for second in 1..=kept {
            let paints = second + 2;
            screens.clock_drawn(paints, paints + 1);
            assert_eq!(due(&mut screens, 26 + second, paints + 1), Some(kept - second));
        }
        // Made small once: not again for the clock, only after another change.
        screens.rested = true;
        let paints = kept + 3;
        screens.clock_drawn(paints, paints + 1);
        assert_eq!(due(&mut screens, 100, paints + 1), None);
        assert_eq!(due(&mut screens, 101, paints + 2), Some(kept));
        // A slide drawn just before the clock, and not looked at yet, is a change all the same.
        screens.clock_drawn(paints + 3, paints + 4);
        assert_eq!(due(&mut screens, 120, paints + 4), Some(kept));
        assert!(PICTURES_KEPT > Duration::from_secs(8), "longer than an announcement picture is shown");
    }

    /// The pictures kept for the boxes that play, with a stand-in for the painter that makes a
    /// texture (a number) of a size, and writes into the last picture's when its size is the same,
    /// as `Painter::picture_from_planes_again` does: a hundred pictures of a video make one
    /// texture, two boxes one each, another size mid-play one more, and a box that has left is
    /// let go.
    #[test]
    fn a_box_that_plays_is_handed_its_last_picture_and_one_that_left_is_let_go() {
        type Made = (u32, (u32, u32));
        let mut textures = 0;
        let mut make = |last: Option<&Made>, size: (u32, u32)| -> Made {
            match last {
                Some(last) if last.1 == size => *last,
                _ => {
                    textures += 1;
                    (textures, size)
                }
            }
        };
        let mut boxes = BoxPictures::<Made>::new();
        let hd = (1920, 1080);
        for _ in 0..100 {
            for (name, size) in [("one.mkv", hd), ("two.mkv", (1280, 720))] {
                let made = make(boxes.last(name), size);
                boxes.keep(name, made);
            }
        }
        assert_eq!(boxes.last("one.mkv"), Some(&(1, hd)));
        assert_eq!(boxes.last("two.mkv"), Some(&(2, (1280, 720))), "each box has its own");
        assert_eq!(boxes.kept.len(), 2, "one picture kept for each box, however many came");
        // The first video's size changes as it plays: one more texture, kept in the old one's place.
        for _ in 0..100 {
            let made = make(boxes.last("one.mkv"), (1280, 720));
            boxes.keep("one.mkv", made);
        }
        assert_eq!(boxes.last("one.mkv"), Some(&(3, (1280, 720))));
        assert_eq!(boxes.kept.len(), 2);
        // The second box leaves the screens: its picture is let go, the first's stays.
        boxes.forget("two.mkv");
        assert_eq!(boxes.last("two.mkv"), None);
        assert_eq!(boxes.kept.len(), 1);
        boxes.only(|name| name == "one.mkv");
        assert_eq!(boxes.last("one.mkv"), Some(&(3, (1280, 720))));
        // It comes back: nothing of before is handed to it.
        let made = make(boxes.last("two.mkv"), (1280, 720));
        boxes.keep("two.mkv", made);
        assert_eq!(boxes.last("two.mkv"), Some(&(4, (1280, 720))));
        // A fade begins: the next picture is a new one, and the one after goes into it.
        boxes.start_anew();
        assert!(boxes.kept.is_empty());
        for _ in 0..10 {
            let made = make(boxes.last("one.mkv"), hd);
            boxes.keep("one.mkv", made);
        }
        assert_eq!(boxes.last("one.mkv"), Some(&(5, hd)));
    }

    /// A slide filled by one box that plays this video, as the screens are told it.
    fn frame_with_box(file: &str, video: &sp_video::LiveFrames, transition: sp_model::Transition) -> Frame {
        let mut object = sp_model::Object::image(file.to_owned(), "Video".to_owned(), 16, 9);
        object.frame = Some(sp_model::SlideRect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 });
        object.kind = sp_model::ObjectKind::image(file.to_owned(), None, sp_model::ImageFit::Stretch);
        let mut frame = frame_of(&sp_engine::Show::new(Vec::new()), transition);
        frame.slide = Some(Arc::new(Slide::new(vec![object])));
        frame.slide_video = vec![(file.to_owned(), sp_video::Frames::Live(video.clone()))];
        frame
    }

    /// Held by the tests that paint a video's pictures, and alone by the one whose device is lost:
    /// that lets go of every video picture there is, theirs too, and they were painted black.
    static VIDEO_PICTURES: std::sync::RwLock<()> = std::sync::RwLock::new(());

    /// The video's next picture, all of one grey.
    fn put_grey(video: &sp_video::LiveFrames, grey: u8) {
        let colours = sp_video::Colours { matrix: sp_video::Matrix::Bt709, full_range: false };
        video.put_planes(16, 8, colours, None, |luma, chroma| {
            luma.fill(grey);
            chroma.fill(128);
        });
    }

    /// A slide filled by one AirPlay box, as the screens are told it.
    fn frame_with_airplay_box() -> Frame {
        let mut frame = frame_with_box("", &sp_video::LiveFrames::new(), sp_model::Transition::default());
        frame.slide_video.clear();
        frame.ndi = vec![sp_model::AIRPLAY_SOURCE.to_owned()];
        let mut slide = Slide::clone(frame.slide.as_ref().expect("a slide"));
        slide.objects[0].kind = sp_model::ObjectKind::Mirror { scaling: sp_model::ImageFit::Stretch, sound: false };
        frame.slide = Some(Arc::new(slide));
        frame
    }

    /// The AirPlay device's next picture, all of one grey.
    fn airplay_picture_comes(grey: u8) {
        let source = sp_model::AIRPLAY_SOURCE;
        let (luma, chroma) = (vec![grey; 16 * 8], [128; 16 * 4]);
        let colours = sp_video::Colours { matrix: sp_video::Matrix::Bt709, full_range: false };
        let chroma = sp_video::Chroma::Interleaved(&chroma);
        let planes = sp_video::Planes { width: 16, height: 8, luma: &luma, chroma, colours, room: None };
        capture_frames::publish(source.into(), Arc::new(capture_frames::Frame::of_planes(&planes).unwrap()));
        sp_render::note_input_picture(source, None);
    }

    /// An AirPlay box on the screens is drawn from one texture, its pictures' planes turned into
    /// colours in it, as a camera's are. The last picture of a device that has gone stays for as
    /// long as it is seen, and never shows in the next one's box.
    #[test]
    fn an_airplay_box_is_drawn_from_one_texture_and_the_next_devices_box_starts_empty() {
        let test = "an_airplay_box_is_drawn_from_one_texture_and_the_next_devices_box_starts_empty";
        let _turn = capture_frames::AIRPLAY_TEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some((mut output, device)) = with_no_screens(test) else { return };
        let source = sp_model::AIRPLAY_SOURCE;
        let frame = frame_with_airplay_box();
        output.frame = frame.clone();
        let mut mirror = crate::mirror::Mirror::for_test();
        mirror.let_in(1, "A phone".to_owned());
        sp_render::set_mirror_receiving(true, false);
        let mut textures = Vec::new();
        for grey in [40, 90, 140] {
            airplay_picture_comes(grey);
            assert!(output.take_video_picture(), "a new picture");
            let scene = output.show_for(Uuid::nil(), &frame, 64, 36);
            assert!(shows_grey(&mut output, &device, &scene, grey));
            textures.push(output.painter.moving_pictures());
        }
        assert_eq!(textures, [textures[0]; 3], "one texture for all of them");
        // Its device goes: the last picture is there until it has faded.
        assert!(mirror.left(1));
        output.take_video_picture();
        let scene = output.show_for(Uuid::nil(), &frame, 64, 36);
        assert!(shows_grey(&mut output, &device, &scene, 140), "it fades from what it showed");
        // The slide is left and come back to: its box is empty.
        sp_render::set_mirror_receiving(false, true);
        sp_render::set_mirror_receiving(true, true);
        output.take_video_picture();
        let scene = output.show_for(Uuid::nil(), &frame, 64, 36);
        assert!(!shows_grey(&mut output, &device, &scene, 140), "the screen of a device that has gone");
        // The next one goes too, and is still seen.
        mirror.let_in(2, "The next".to_owned());
        sp_render::set_mirror_receiving(true, false);
        airplay_picture_comes(140);
        output.take_video_picture();
        assert!(mirror.left(2));
        let scene = output.show_for(Uuid::nil(), &frame, 64, 36);
        assert!(shows_grey(&mut output, &device, &scene, 140), "the next one's");
        // Another is let in meanwhile. It has sent nothing yet, and then only its first picture's
        // arrival is known; drawn before and after the screens look for pictures.
        mirror.let_in(3, "Another".to_owned());
        for looked in [false, true] {
            for (receiving, first) in [(false, false), (true, false), (true, true)] {
                if receiving {
                    sp_render::set_mirror_receiving(true, false);
                }
                if first {
                    sp_render::note_input_picture(source, None);
                }
                if looked {
                    output.take_video_picture();
                }
                let scene = output.show_for(Uuid::nil(), &frame, 64, 36);
                let before = shows_grey(&mut output, &device, &scene, 140);
                assert!(!before, "the screen of the device before: {looked} {receiving} {first}");
            }
        }
        airplay_picture_comes(90);
        output.take_video_picture();
        let scene = output.show_for(Uuid::nil(), &frame, 64, 36);
        assert!(shows_grey(&mut output, &device, &scene, 90), "its own");
        assert!(mirror.left(3));
        sp_render::forget_mirror();
    }

    /// The last picture of an AirPlay device that has gone keeps its texture for as long as a
    /// screen may show it, though another screen shows it no more; and once it has faded out
    /// nothing of it is kept, though the slide with the box stays up and no other device comes.
    #[test]
    fn an_airplay_devices_last_picture_is_kept_while_it_fades_and_let_go_then() {
        let test = "an_airplay_devices_last_picture_is_kept_while_it_fades_and_let_go_then";
        let _turn = capture_frames::AIRPLAY_TEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some((mut output, device)) = with_no_screens(test) else { return };
        let source = sp_model::AIRPLAY_SOURCE.to_owned();
        let frame = frame_with_airplay_box();
        output.frame = frame.clone();
        let (hall, foyer) = (Uuid::new_v4(), Uuid::new_v4());
        let mut mirror = crate::mirror::Mirror::for_test();
        mirror.let_in(1, "A phone".to_owned());
        sp_render::set_mirror_receiving(true, false);
        output.take_video_picture();
        let scene = output.show_for(hall, &frame, 64, 36);
        let empty = middle_of(&mut output, &device, &scene);
        let textures = output.painter.moving_pictures();
        airplay_picture_comes(235);
        output.take_video_picture();
        for screen in [hall, foyer] {
            let scene = output.show_for(screen, &frame, 64, 36);
            assert!(shows_grey(&mut output, &device, &scene, 235), "on both screens");
        }
        assert_eq!(output.painter.moving_pictures(), textures + 1);
        // One screen is switched off, and the device goes.
        output.dark = vec![foyer];
        assert!(mirror.left(1));
        let (began, mut looks) = (Instant::now(), 0);
        loop {
            output.take_video_picture();
            let scene = output.show_for(foyer, &frame, 64, 36);
            assert!(!shows_grey(&mut output, &device, &scene, 235), "the one switched off");
            let scene = output.show_for(hall, &frame, 64, 36);
            let seen = middle_of(&mut output, &device, &scene);
            // (Asked last: it was at least as visible at each step above.)
            let visible = sp_render::ndi_visibility([&source])[0];
            if visible == 0.0 {
                break;
            }
            looks += 1;
            assert!(output.capture_pictures.contains_key(&source), "let go while {visible} visible");
            assert!(visible < 0.1 || seen[0] > empty[0] + 10, "{seen:?} while {visible} visible");
            assert!(began.elapsed() < Duration::from_secs(20), "it fades out");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(looks > 0, "it was looked at before it had faded out");
        // Faded out: the screens' next look for pictures lets it go, and the painter its texture.
        output.take_video_picture();
        assert!(!output.capture_pictures.contains_key(&source), "kept after it faded out");
        for _ in 0..3 {
            let scene = output.show_for(hall, &frame, 64, 36);
            assert_eq!(middle_of(&mut output, &device, &scene), empty);
        }
        assert_eq!(output.painter.moving_pictures(), textures, "its texture is let go");
        sp_render::forget_mirror();
    }

    /// Whether this scene, painted now, shows that grey of the video in its middle.
    fn shows_grey(output: &mut Output, device: &wgpu::Device, scene: &vello::Scene, grey: u8) -> bool {
        let seen = middle_of(output, device, scene);
        let colours = sp_render::YuvColours { matrix: sp_render::YuvMatrix::Bt709, full_range: false };
        let same = seen.iter().zip(colours.rgb(grey, 128, 128)).all(|(seen, want)| seen.abs_diff(want) <= 3);
        if !same {
            println!("{seen:?} is not grey {grey}");
        }
        same
    }

    /// The colour in the middle of this scene, painted now.
    fn middle_of(output: &mut Output, device: &wgpu::Device, scene: &vello::Scene) -> [u8; 3] {
        let into = target_texture(device, 64, 36);
        let view = into.create_view(&wgpu::TextureViewDescriptor::default());
        let queue = output.queue.clone();
        output.painter.paint(device, &queue, scene, &view, 64, 36).expect("painted");
        let pixels = sp_render::read_pixels(device, &queue, &into).expect("read back");
        let middle = (18 * 64 + 32) * 4;
        [pixels[middle], pixels[middle + 1], pixels[middle + 2]]
    }

    /// The two sides of the fade the first screen is in.
    fn sides_of_the_fade(output: &Output) -> (vello::Scene, vello::Scene) {
        let fade = output.targets[0].fade.as_ref().expect("a fade is under way");
        (fade.from.clone(), fade.to.clone())
    }

    /// A dissolve between two slides whose boxes play one video: the slide being left keeps the
    /// picture it had while the other goes on moving, also when the dissolve is cut short by
    /// another, which starts from the slide it was going to.
    #[test]
    fn the_slide_a_dissolve_leaves_keeps_its_box_videos_picture() {
        let _kept = VIDEO_PICTURES.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        let test = "the_slide_a_dissolve_leaves_keeps_its_box_videos_picture";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        if output.painter.paints_on_processor() {
            println!("SKIPPED: {test}: slides are painted on the processor here");
            return;
        }
        output.targets = vec![screen_that_refuses(&device, "Screen", [])];
        let (file, video) = ("dissolve-keeps-its-picture.mkv", sp_video::LiveFrames::new());
        let look = sp_model::Transition { seconds: 10.0, ..sp_model::Transition::default() };
        put_grey(&video, 40);
        assert!(output.told_show(frame_with_box(file, &video, look)));
        assert!(output.take_video_picture());
        output.draw(true);
        assert!(output.fading.is_none(), "the first slide goes on at once");

        assert!(output.told_show(frame_with_box(file, &video, look)));
        output.draw(true);
        for grey in [90, 140, 190] {
            put_grey(&video, grey);
            // (As the fade begins, however slow the computer: it never ends by itself here.)
            output.set_fading(Some((Instant::now(), look)));
            output.step_fade();
        }
        let (from, to) = sides_of_the_fade(&output);
        assert!(shows_grey(&mut output, &device, &from, 40), "the slide being left moved");
        assert!(shows_grey(&mut output, &device, &to, 190), "the slide coming stood still");

        // Cut short: the next starts from the slide that was coming, as it was then.
        assert!(output.told_show(frame_with_box(file, &video, look)));
        output.draw(true);
        for grey in [60, 110, 220] {
            put_grey(&video, grey);
            output.set_fading(Some((Instant::now(), look)));
            output.step_fade();
        }
        let (from, to) = sides_of_the_fade(&output);
        assert!(shows_grey(&mut output, &device, &from, 190), "the slide being left moved");
        assert!(shows_grey(&mut output, &device, &to, 220), "the slide coming stood still");
        sp_render::forget_picture(file);
    }

    /// A dissolve leaves no pile of textures behind: the box's video has the one the slide being
    /// left shows, and one more for all its pictures from then on. With one for each picture of
    /// the dissolve, the renderer's texture of pictures held some of them for as long as the video
    /// played, no new picture pushing them out.
    #[test]
    fn a_dissolve_makes_one_texture_for_a_box_videos_pictures() {
        let _kept = VIDEO_PICTURES.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        let test = "a_dissolve_makes_one_texture_for_a_box_videos_pictures";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        if output.painter.paints_on_processor() {
            println!("SKIPPED: {test}: slides are painted on the processor here");
            return;
        }
        output.targets = vec![screen_that_refuses(&device, "Screen", [])];
        let (file, video) = ("dissolve-makes-one-texture.mkv", sp_video::LiveFrames::new());
        let look = sp_model::Transition { seconds: 10.0, ..sp_model::Transition::default() };
        // Every picture made for the box, each with a texture of its own.
        let mut made: Vec<Picture> = Vec::new();
        let mut note = |output: &Output| {
            let last = output.box_pictures.last(file).expect("the box plays");
            if !made.iter().any(|had| had.same_as(last)) {
                made.push(last.clone());
            }
        };
        put_grey(&video, 40);
        output.told_show(frame_with_box(file, &video, look));
        assert!(output.take_video_picture());
        note(&output);
        output.draw(true);

        output.told_show(frame_with_box(file, &video, look));
        output.draw(true);
        assert!(output.fading.is_some());
        for picture in 0..10 {
            put_grey(&video, 50 + picture);
            output.set_fading(Some((Instant::now(), look)));
            output.step_fade();
            note(&output);
        }
        // Its time is up.
        output.set_fading(Some((Instant::now(), sp_model::Transition { seconds: 0.01, ..look })));
        fade_to_its_end(&mut output);
        for picture in 0..30 {
            put_grey(&video, 100 + picture);
            assert!(output.take_video_picture());
            output.draw_video();
            note(&output);
        }
        assert_eq!(made.len(), 2, "the slide being left has one, and all the pictures since another");
        let shown = output.targets[0].shown.clone().expect("the slide is shown");
        assert!(shows_grey(&mut output, &device, &shown, 129), "the newest picture is shown");
        sp_render::forget_picture(file);
    }

    #[test]
    fn windows_timer_is_raised_only_for_waits_shorter_than_its_tick() {
        let ms = Duration::from_millis;
        // The looks at a playing video and at NDI pictures on their way back.
        assert!(wants_fine_timer(Some(VIDEO_POLL)));
        assert!(wants_fine_timer(Some(ms(2))));
        assert!(wants_fine_timer(Some(Duration::ZERO)));
        // A video that gives no pictures, the GPU looked at again, a second's wait for the
        // time on a stage screen, and the rest until a message comes: left as the system has it.
        assert!(!wants_fine_timer(Some(VIDEO_IDLE_POLL)));
        assert!(!wants_fine_timer(Some(GPU_LOOK_AGAIN)));
        assert!(!wants_fine_timer(Some(ms(16))));
        assert!(!wants_fine_timer(Some(ms(1005))));
        assert!(!wants_fine_timer(None));
    }

    #[test]
    fn the_first_raise_of_windows_timer_says_where_it_stood() {
        let before = sp_winapi::TimerResolution::from_100ns(156_250, 5_000, 156_250);
        let raised = fine_timer_words(true, Some(before));
        assert!(raised.starts_with("Windows' timer is raised to 1 ms while the screens' thread waits less than 16 ms"));
        assert!(raised.ends_with("Before: 15.6 ms (it can be 0.5 ms to 15.6 ms)."), "{raised}");
        let refused = fine_timer_words(false, None);
        assert!(refused.starts_with("Windows would not raise its timer"), "{refused}");
        assert!(refused.ends_with("The timer: not known."), "{refused}");
    }

    /// The frame the app sends the screens for the show as it stands, as `App::refresh_output`
    /// makes it (the parts these tests look at), with `transition` for the slide's own.
    fn frame_of(show: &sp_engine::Show, transition: sp_model::Transition) -> Frame {
        Frame {
            media: None,
            ndi_media: None,
            video: None,
            media_fit: sp_model::ImageFit::Fill,
            slide_video: Vec::new(),
            ndi: Vec::new(),
            slide: crate::frame_slide(show),
            theme: Arc::new(Theme::builtin()),
            version: None,
            enabled: true,
            transition,
            media_transition: sp_model::Transition::of(sp_model::TransitionKind::Cut),
            usual: sp_model::Transition::default(),
            next: None,
            about: crate::stage::About::default(),
            build_step: show.build_step(),
            build_finished: show.build_finished(),
            words_hidden: show.words_hidden(),
            end_mark: None,
            voxlive: false,
        }
    }

    #[test]
    fn preview_tiles_do_not_mark_outputs_for_redraw() {
        let show = sp_engine::Show::new(Vec::new());
        let mut frame = frame_of(&show, sp_model::Transition::default());
        let mut pictures = NdiPictures::default();
        let red = Picture::from_rgba(1, 1, vec![255, 0, 0, 255]).unwrap();
        let tiles = ["Tile 1 redraw test", "Tile 2 redraw test"];
        for source in tiles {
            sp_render::show_ndi(source, red.clone());
            assert!(!pictures.poll(&frame));
        }
        let live = "Live redraw test";
        frame.ndi_media = Some(live.to_owned());
        sp_render::show_ndi(live, red.clone());
        assert!(pictures.poll(&frame));
        for source in tiles {
            sp_render::show_ndi(source, red.clone());
            assert!(!pictures.poll(&frame), "a tile does not redraw even an output with another source live");
            sp_render::forget_ndi(source);
        }
        sp_render::show_ndi(live, red);
        assert!(pictures.poll(&frame));
        assert!(pictures.changed(live));
        sp_render::forget_ndi(live);
    }

    /// A device's pictures held for their sound may still come for a tenth of a second after Clear:
    /// for the media bin's tile. The screens take none of them, not while the Clear dissolves
    /// either; the device put on again within that time shows what came last.
    #[test]
    fn a_devices_pictures_that_come_after_clear_reach_no_screen() {
        let (show, device, id) = (sp_engine::Show::new(Vec::new()), "Clear with pictures held test", Uuid::new_v4());
        let shade = |shade: u8| Picture::from_rgba(1, 1, vec![shade, shade, shade, 255]).unwrap();
        for kind in [sp_model::TransitionKind::Cut, sp_model::TransitionKind::Dissolve] {
            let cleared = Frame {
                media_transition: sp_model::Transition::of(kind),
                ..frame_of(&show, sp_model::Transition::default())
            };
            let on = Frame { ndi_media: Some(device.to_owned()), ..cleared.clone() };
            let content = (None, None, None, on.theme.clone(), None);
            let mut pictures = NdiPictures::default();
            sp_render::show_ndi(device, shade(10));
            assert!(pictures.poll(&on));
            assert!(going_on(&on, &cleared).new_media);
            for later in [20, 30] {
                sp_render::show_ndi(device, shade(later));
                assert!(!pictures.poll(&cleared) && !pictures.changed(device), "no screen is drawn for it");
                assert_eq!(ScreenLayers::default().layers(&cleared, &content, 0.0).ndi_media, None);
                let motion = ScreenMotion {
                    frame: &cleared,
                    dark: &[],
                    stage: &[],
                    stage_on: true,
                    test_pattern: false,
                    identify: &[],
                    looks: &[],
                    themes: &[],
                    has_video_picture: false,
                    announcement: None,
                    props: &[],
                    targets: &[],
                    ndi_fades: &[],
                    held_still: &[],
                    changed: None,
                };
                assert!(!motion.ndi_moves(id), "nor does the step of a dissolve draw it anew");
            }
            assert!(pictures.poll(&on), "put on again: the newest");
            assert_eq!(ScreenLayers::default().layers(&on, &content, 0.0).ndi_media, Some(device));
        }
        sp_render::forget_ndi(device);
    }

    /// The delay a camera's picture has through the program is measured: each new picture of a
    /// capture input on the Media layer carries the moment it was taken to the screens' thread,
    /// which times it once, after the drawing that shows it; and the log says the figures every
    /// ten seconds. An NDI source says no such moment, so nothing is timed for it.
    #[test]
    fn a_capture_inputs_pictures_are_timed_from_taken_to_the_screens() {
        let show = sp_engine::Show::new(Vec::new());
        let mut frame = frame_of(&show, sp_model::Transition::default());
        let mut pictures = NdiPictures::default();
        let red = Picture::from_rgba(1, 1, vec![255, 0, 0, 255]).unwrap();
        let camera = sp_model::capture_source("usb", "USB Capture HDMI", "delay test");
        frame.ndi_media = Some(camera.clone());
        let taken = Instant::now() - Duration::from_millis(12);
        sp_render::show_taken(&camera, red.clone(), Some(taken));
        assert!(pictures.poll(&frame));
        let (picture, at, _) = pictures.taken.expect("the new picture's moment");
        assert_eq!(at, taken);
        // The same picture is timed once: a look that finds nothing new has nothing to time.
        assert!(!pictures.poll(&frame));
        assert_eq!(pictures.taken, None);
        sp_render::show_taken(&camera, red.clone(), Some(taken + Duration::from_millis(33)));
        assert!(pictures.poll(&frame));
        assert!(pictures.taken.is_some_and(|(next, ..)| next != picture));
        // An NDI source's pictures carry no moment.
        let network = "PC (Delay test)";
        frame.ndi_media = Some(network.to_owned());
        sp_render::show_ndi(network, red);
        assert!(pictures.poll(&frame));
        assert_eq!(pictures.taken, None);
        sp_render::forget_ndi(&camera);
        sp_render::forget_ndi(network);

        // The figures: the mean, the least and the most, said each ten seconds and begun again.
        let start = Instant::now();
        let mut delay = InputDelay::default();
        let ms = Duration::from_millis;
        assert_eq!(delay.add(&camera, (ms(4), ms(10)), start), None);
        assert_eq!(delay.add(&camera, (ms(6), ms(20)), start + ms(33)), None);
        let line = delay.add(&camera, (ms(8), ms(30)), start + DELAY_EVERY).expect("ten seconds on");
        assert_eq!(
            line,
            "\u{201c}USB Capture HDMI\u{201d}: taken to on the screens 20.0 ms (least 10.0, most 30.0; found by the \
             screens\u{2019} thread after 6.0), 3 pictures"
        );
        assert_eq!(delay.pictures, 0, "the count begins again");
        // Another input taking the layer: the first one's figures are said, and its own begin.
        assert_eq!(delay.add(&camera, (ms(3), ms(8)), start + DELAY_EVERY + ms(33)), None);
        let other = sp_model::capture_source("usb", "Camera", "delay test 2");
        let line = delay.add(&other, (ms(9), ms(40)), start + DELAY_EVERY + ms(66)).expect("the first one's");
        assert!(line.starts_with("\u{201c}USB Capture HDMI\u{201d}: taken to on the screens 8.0 ms"), "{line}");
        assert_eq!((delay.pictures, delay.most), (1, ms(40)));
    }

    #[test]
    fn output_layers_only_include_ndi_media_on_eligible_screens() {
        use crate::screens::Look;

        let show = sp_engine::Show::new(Vec::new());
        let mut frame = frame_of(&show, sp_model::Transition::default());
        frame.ndi_media = Some("T".into());
        let content = (None, None, None, frame.theme.clone(), None);
        let audience = ScreenLayers::default();
        assert_eq!(audience.layers(&frame, &content, 0.0).ndi_media, Some("T"));
        for screen in [
            ScreenLayers { look: Look { media: false, ..Look::default() }, ..ScreenLayers::default() },
            ScreenLayers { dark: true, ..ScreenLayers::default() },
            ScreenLayers { stage: true, ..ScreenLayers::default() },
            ScreenLayers { test_pattern: true, ..ScreenLayers::default() },
            ScreenLayers { see_through: true, ..ScreenLayers::default() },
        ] {
            assert_eq!(screen.layers(&frame, &content, 0.0).ndi_media, None);
        }
        frame.enabled = false;
        assert_eq!(audience.layers(&frame, &content, 0.0).ndi_media, None);
    }

    /// The Backdrop is under the layers of an ordinary audience screen, whatever is or isn't
    /// on it, and of no other: not a stage screen, a see-through one, one switched off, one
    /// under a test pattern, nor any while the audience screens are off.
    #[test]
    fn output_layers_only_include_the_backdrop_where_a_screen_would_be_black() {
        let show = sp_engine::Show::new(Vec::new());
        let mut frame = frame_of(&show, sp_model::Transition::default());
        let content = (None, None, None, frame.theme.clone(), None);
        let photo = Picture::from_rgba(2, 2, vec![200; 16]).expect("a picture");
        let backdrop = Some(Backdrop { picture: photo.clone(), fit: sp_model::ImageFit::Fit });
        let with = |screen: ScreenLayers| ScreenLayers { backdrop: backdrop.clone(), ..screen };
        let audience = with(ScreenLayers::default());
        let drawn = audience.layers(&frame, &content, 0.0).backdrop_picture.expect("the backdrop");
        assert!(drawn.0.same_as(&photo) && drawn.1 == sp_model::ImageFit::Fit);
        // Media on the screen: the backdrop is still under it (Clear comes back to it).
        let media = (Some(photo.clone()), None, None, frame.theme.clone(), None);
        let layers = audience.layers(&frame, &media, 0.0);
        assert!(layers.media.is_some() && layers.backdrop_picture.is_some());
        assert!(ScreenLayers::default().layers(&frame, &content, 0.0).backdrop_picture.is_none(), "none set");
        for screen in [
            ScreenLayers { dark: true, ..ScreenLayers::default() },
            ScreenLayers { stage: true, ..ScreenLayers::default() },
            ScreenLayers { test_pattern: true, ..ScreenLayers::default() },
            ScreenLayers { see_through: true, ..ScreenLayers::default() },
        ] {
            assert!(with(screen).layers(&frame, &content, 0.0).backdrop_picture.is_none());
        }
        frame.enabled = false;
        assert!(audience.layers(&frame, &content, 0.0).backdrop_picture.is_none(), "the screens are off");
    }

    /// The waiting screen is drawn by an ordinary audience screen while nothing is on the
    /// screens, and by no other; a slide or media put on takes its place, and clearing the
    /// screens brings it back. A copy that isn't screens-only is never sent one, so its empty
    /// screens stay black (`room_screen::wanted`).
    #[test]
    fn output_layers_include_the_waiting_screen_only_while_an_audience_screen_is_empty() {
        let show = sp_engine::Show::new(Vec::new());
        let mut frame = frame_of(&show, sp_model::Transition::default());
        let empty: Content = (None, None, None, frame.theme.clone(), None);
        let words = sp_render::WaitingWords {
            name: "Hall".to_owned(),
            lamp: "Off".to_owned(),
            state: sp_render::WaitingState::Notice { headline: "Off".to_owned(), line: "Ask.".to_owned() },
            last_modules: sp_render::WAITING_MODULES,
            corner: None,
        };
        let waiting = Arc::new(sp_render::Waiting::new(words));
        let with = |screen: ScreenLayers| ScreenLayers { waiting: Some(waiting.clone()), ..screen };
        let audience = with(ScreenLayers::default());
        let drawn = audience.layers(&frame, &empty, 0.0).waiting.and_then(sp_render::WaitingShown::whole);
        assert_eq!(drawn.expect("the waiting screen, whole").id(), waiting.id());
        assert!(ScreenLayers::default().layers(&frame, &empty, 0.0).waiting.is_none(), "none sent: black");
        // A slide on the screens: gone, and back when they are cleared.
        let slide = Arc::new(Slide::new(Vec::new()));
        let showing = Frame { slide: Some(slide.clone()), ..frame.clone() };
        let content: Content = (None, Some(slide), None, frame.theme.clone(), None);
        assert!(audience.layers(&showing, &content, 0.0).waiting.is_none(), "a slide is on");
        assert!(audience.layers(&showing, &empty, 0.0).waiting.is_none(), "a slide this screen leaves out is still on");
        assert!(audience.layers(&frame, &empty, 0.0).waiting.is_some(), "cleared");
        // Media, an NDI picture, or a message over nothing: gone too.
        let photo = Picture::from_rgba(2, 2, vec![200; 16]).expect("a picture");
        let media: Content = (Some(photo), None, None, frame.theme.clone(), None);
        assert!(audience.layers(&frame, &media, 0.0).waiting.is_none());
        let camera = Frame { ndi_media: Some("T".to_owned()), ..frame.clone() };
        assert!(audience.layers(&camera, &empty, 0.0).waiting.is_none());
        let message: Content = (None, None, Some(Arc::new(Slide::new(Vec::new()))), frame.theme.clone(), None);
        assert!(audience.layers(&frame, &message, 0.0).waiting.is_none());
        for screen in [
            ScreenLayers { dark: true, ..ScreenLayers::default() },
            ScreenLayers { stage: true, ..ScreenLayers::default() },
            ScreenLayers { test_pattern: true, ..ScreenLayers::default() },
            ScreenLayers { see_through: true, ..ScreenLayers::default() },
        ] {
            assert!(with(screen).layers(&frame, &empty, 0.0).waiting.is_none());
        }
        frame.enabled = false;
        assert!(audience.layers(&frame, &empty, 0.0).waiting.is_none(), "the screens are off");
    }

    /// The waiting screen's code lets a phone run the screens, so it is only ever in the
    /// picture of an audience screen's own window: never one sent over NDI or to a DeckLink
    /// output (their fades' steps are made of the same pictures), not even in that screen's
    /// window, and never an audience screen's picture made for a stage screen.
    #[test]
    fn the_waiting_screen_is_only_on_a_window_that_stays_in_the_room() {
        assert!(waiting_goes_on(false, true, false, false), "an audience screen's window");
        assert!(!waiting_goes_on(false, false, true, false), "a screen on NDI or DeckLink only");
        assert!(!waiting_goes_on(false, true, true, false), "a window whose screen is sent out too");
        assert!(!waiting_goes_on(false, false, false, false), "no window: a preview's picture");
        assert!(!waiting_goes_on(false, true, false, true), "an audience screen's picture on a stage screen");
        assert!(!waiting_goes_on(true, true, false, false), "a stage screen");
    }

    fn no_values() -> crate::links::Values<'static> {
        crate::links::Values::default()
    }

    /// A text box linked to `link`, with the words a box linked before keeps.
    fn linked(link: sp_model::TextLink, words: &str) -> sp_model::Object {
        let mut object = sp_model::Object::text(sp_model::Role::primary(), words);
        object.link = Some(link);
        object
    }

    #[test]
    fn value_changes_select_their_boxes() {
        let before = crate::live_values::tests::showing("Giving", "100");
        let after = crate::live_values::tests::showing("Giving", "120");
        let changed = before.changes(&after);
        assert_eq!(changed, HashSet::from([sp_model::values::name_key("giving")]));
        assert!(after.changes(&after).is_empty());
        let mut theme = Theme::builtin();
        let mut label = sp_model::Object::text(sp_model::Role::primary(), "Given: {giving}");
        label.link = Some(sp_model::TextLink::Fields);
        let own_slide = Slide::new(vec![label.clone()]);
        theme.templates[0].objects.push(label.clone());
        let slide = Slide { template: Some(theme.templates[0].id), ..Slide::new(Vec::new()) };
        assert!(layout_reads_values(&slide, &theme, None, &changed));
        assert!(!layout_reads_values(&Slide { template: slide.template, ..own_slide }, &theme, None, &changed));
        assert!(!layout_reads_values(&slide, &theme, None, &HashSet::from(["OTHER".to_owned()])));
        let screen = Uuid::new_v4();
        let affected = HashSet::from([screen]);
        let draw = Which::Only { screens: &affected, audience: true, stage: false };
        assert!(draw.takes_screen(screen, false, false));
        assert!(!draw.takes_screen(Uuid::new_v4(), true, true));
    }

    /// The screens' thread's drawing with no screen yet; `None`, said, with no GPU here.
    fn with_no_screens(test: &str) -> Option<(Output, wgpu::Device)> {
        let Some((device, queue)) = crate::test_gpu::gpu() else {
            println!("SKIPPED: {test}: no GPU here");
            return None;
        };
        let painter = Painter::new(&device).expect("a painter");
        let (tell, _told) = std::sync::mpsc::channel();
        let theme = Arc::new(Theme::builtin());
        let preview = Arc::<LivePreview>::default();
        let mut output = Output::new(device.clone(), queue, painter, theme, tell, Default::default(), preview, None);
        // The tests of fades are run where the automatic checks draw in software too.
        output.drawn_in_software = false;
        Some((output, device))
    }

    /// A driver that held the screens' thread until the window had made another device: the panic
    /// that comes of the old one was taken for a fault of the drawing, and the screens stood still
    /// until the app was started again, the new device unread in the queue.
    #[test]
    fn a_panic_with_word_of_a_lost_device_still_to_be_read_is_the_loss() {
        let (window, rx) = channel();
        let rx = Inbox::new(rx);
        let panicked = || -> std::thread::Result<Served> { Err(Box::new("a panic")) };
        let resized = |at: u32| OutputMsg::Resized(Uuid::nil(), at, at);
        window.send(resized(1)).unwrap();
        assert!(!ended_by_the_loss(&panicked(), &rx), "a fault of the drawing");
        assert!(!device_went(&rx), "nor is it why the thread could not start over");
        let (gone, _let_go) = channel();
        window.send(OutputMsg::DeviceLost(gone)).unwrap();
        window.send(resized(2)).unwrap();
        assert!(!ended_by_the_loss(&Ok(Served::Closing), &rx), "the app closes");
        assert!(ended_by_the_loss(&panicked(), &rx));
        assert!(device_went(&rx), "nor does a thread that could not start over stand still for it");
        // What was looked through is still read, each once and in its order, and what comes later
        // after it.
        window.send(resized(3)).unwrap();
        assert!(matches!(rx.try_recv(), Ok(OutputMsg::Resized(_, 1, 1))));
        assert!(matches!(rx.try_recv(), Ok(OutputMsg::DeviceLost(_))));
        assert!(matches!(rx.try_recv(), Ok(OutputMsg::Resized(_, 2, 2))));
        assert!(!ended_by_the_loss(&panicked(), &rx), "it was read: the next panic is the drawing's");
        assert!(matches!(rx.try_recv(), Ok(OutputMsg::Resized(_, 3, 3))));
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
    }

    /// The same, on to the new device: the screens go on with it, and what the window sent before
    /// and after it is read then, in its order.
    #[test]
    fn the_screens_go_on_with_a_device_that_waited_for_them() {
        let _gone = VIDEO_PICTURES.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        let test = "the_screens_go_on_with_a_device_that_waited_for_them";
        let Some((output, device)) = with_no_screens(test) else { return };
        let queue = output.queue.clone();
        let (window, rx) = channel();
        let rx = Inbox::new(rx);
        let resized = |at: u32| OutputMsg::Resized(Uuid::nil(), at, at);
        let (gone, let_go) = channel();
        let (draws, screens_draw) = channel();
        let (painter_made, _made) = channel();
        let (_window_made, window_made) = channel();
        let hand_off = HandOff { one_at_a_time: false, painter_made, window_made };
        window.send(OutputMsg::DeviceLost(gone)).unwrap();
        window.send(resized(1)).unwrap();
        window.send(OutputMsg::NewDevice(NewDevice { device, queue, take_off: false, hand_off, draws })).unwrap();
        window.send(resized(2)).unwrap();
        assert!(ended_by_the_loss(&Err(Box::new("a panic")), &rx));
        assert!(wait_for_device(output, &rx).is_some(), "the screens have a device again");
        assert_eq!((let_go.try_recv(), screens_draw.try_recv()), (Ok(()), Ok(true)), "and the window was told");
        assert!(matches!(rx.try_recv(), Ok(OutputMsg::Resized(_, 1, 1))));
        assert!(matches!(rx.try_recv(), Ok(OutputMsg::Resized(_, 2, 2))));
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
    }

    /// With no screen connected, what plays on the Announcements layer moves in the operator's
    /// preview: its pictures are taken for the preview's sake.
    #[test]
    fn the_operators_preview_counts_as_a_screen_that_shows_a_video() {
        let Some((mut output, device)) = with_no_screens("the_operators_preview_counts_as_a_screen") else { return };
        assert_eq!(output.audience_painted().count(), 0, "no window either");
        output.preview_targets = (0..2).map(|_| sp_render::target_texture(&device, 64, 36)).collect();
        assert_eq!(output.audience_painted().collect::<Vec<_>>(), [Uuid::nil()]);
    }

    /// A prop that shows a value's picture, the value given another twenty times with no new slide:
    /// the renderer's texture of pictures keeps its ordinary size, the old ones making room.
    #[test]
    fn pictures_from_live_values_make_room_for_each_other() {
        let test = "pictures_from_live_values_make_room_for_each_other";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        if output.painter.paints_on_processor() {
            println!("SKIPPED: pictures_from_live_values_make_room_for_each_other: painted on the processor here");
            return;
        }
        output.preview_targets = (0..2).map(|_| sp_render::target_texture(&device, 640, 360)).collect();
        let mut photo = sp_model::Object::image("none.png".to_owned(), "Photo".to_owned(), 1920, 1920);
        photo.frame = Some(sp_model::SlideRect { x: 0.0, y: 0.0, w: 1080.0, h: 1080.0 });
        photo.value_links = Some(Box::new(sp_model::ValueLinks {
            picture: Some("photo".to_owned()),
            ..sp_model::ValueLinks::default()
        }));
        output.overlay.props = vec![Slide::new(vec![photo])];
        let side = 1920;
        for at in 0..20_u8 {
            let pixels = [at * 12, 90, 200, 255].repeat((side * side) as usize);
            let picture = sp_render::Picture::from_rgba(side, side, pixels).expect("a picture");
            let address = format!("https://example.org/{at}.png");
            output.next_live_values = Some(crate::live_values::tests::showing_picture("photo", &address, picture));
            output.live_values_after = None;
            let paints = output.painter.paints();
            assert!(output.draw_live_value_changes(), "picture {at} is drawn");
            assert!(output.painter.paints() > paints, "picture {at} is painted");
        }
        assert!(!output.painter.pictures_outgrown(), "{} pixels a side", output.painter.pictures_texture_side());
    }

    #[test]
    fn a_drawing_for_live_values_put_off_keeps_its_screens() {
        let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
        let first = HashSet::from([one]);
        let values = Which::Only { screens: &first, audience: true, stage: false };
        // Kept as it was asked for, its screens its own.
        let kept = OwedWhich::of(values);
        assert_eq!(kept.which(), values);
        assert_eq!(OwedWhich::of(Which::Moving).which(), Which::Moving);
        // Two put off one after the other draw the screens of both.
        let second = HashSet::from([two]);
        let both = kept.clone().with(OwedWhich::of(Which::Only { screens: &second, audience: false, stage: true }));
        let all = HashSet::from([one, two]);
        assert_eq!(both.which(), Which::Only { screens: &all, audience: true, stage: true });
        // With any other drawing, every screen is drawn: none is left out.
        for other in [Which::All, Which::Moving, Which::MovingAndStage, Which::Stage] {
            assert_eq!(kept.clone().with(OwedWhich::of(other)).which(), Which::All, "{other:?}");
            assert_eq!(OwedWhich::of(other).with(kept.clone()).which(), Which::All, "{other:?}");
        }
        // Others join as before.
        let joined = OwedWhich::of(Which::Moving).with(OwedWhich::of(Which::Stage));
        assert_eq!(joined.which(), Which::MovingAndStage);
        assert_eq!(OwedWhich::of(Which::Stage).with(OwedWhich::of(Which::Stage)).which(), Which::Stage);
    }

    #[test]
    fn a_box_showing_the_next_slide_ticks_where_that_slide_shows_a_timer() {
        let timer = crate::timers::Timer::new("Sermon".to_owned());
        let shows_timer = sp_model::TextLink::Timer { id: Some(timer.id), format: sp_model::TimerFormat::Automatic };
        let next = Slide::new(vec![
            sp_model::Object::text(sp_model::Role::primary(), "Two"),
            linked(shows_timer, "[Timer: Sermon]"),
        ]);
        let plain_next = Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), "Two")]);
        let showing_next = Slide::new(vec![linked(sp_model::TextLink::NEXT_SLIDE, "[Next Slide]")]);
        // On the slide, or on a prop.
        assert!(audience_links_tick(Some(&showing_next), Some(&next), &[], None));
        assert!(audience_links_tick(None, Some(&next), std::slice::from_ref(&showing_next), None));
        assert!(!audience_links_tick(
            Some(&showing_next),
            Some(&plain_next),
            std::slice::from_ref(&showing_next),
            None
        ));
        assert!(!audience_links_tick(Some(&showing_next), None, &[], None));
        // On the Announcements layer, the time or a timer.
        let announced = Slide::new(vec![linked(shows_timer, "[Timer]")]);
        assert!(audience_links_tick(None, None, &[], Some(&announced)));
        assert!(!audience_links_tick(None, None, &[], Some(&plain_next)));
    }

    #[test]
    fn the_announcements_layer_fills_in_its_linked_text() {
        let mut timer = crate::timers::Timer::new("Sermon".to_owned());
        timer.kind = crate::timers::Kind::Countdown { seconds: 25 * 60 };
        let shows_timer = sp_model::TextLink::Timer { id: Some(timer.id), format: sp_model::TimerFormat::Automatic };
        let slide = Slide::new(vec![
            sp_model::Object::text(sp_model::Role::primary(), "Welcome"),
            linked(shows_timer, "[Timer: Sermon]"),
            linked(sp_model::TextLink::CLOCK, "[Clock]"),
            linked(sp_model::TextLink::SongTitle, "[Song Title]"),
        ]);
        let shown = Announcement {
            slide: Arc::new(slide),
            theme: Arc::new(Theme::builtin()),
            video: None,
            on_slide_screens: true,
        };
        let filled = filled_announcement(shown.clone(), &[timer], None, None, Default::default());
        let words: Vec<&str> = filled.slide.objects.iter().filter_map(sp_model::Object::as_text).collect();
        assert_eq!(words[..2], ["Welcome", "25:00"]);
        assert_eq!(words[2].matches(':').count(), 1, "the time of day: {words:?}");
        assert_eq!(words[3], "", "not the song on screen's title");
        assert!(Arc::ptr_eq(&filled.theme, &shown.theme));
        // A timer deleted shows nothing, as on a slide.
        let filled = filled_announcement(shown, &[], None, None, Default::default());
        assert_eq!(filled.slide.objects[1].as_text(), Some(""));
        // One with nothing linked is handed back as it is.
        let plain = Announcement {
            slide: Arc::new(Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), "Hi")])),
            theme: Arc::new(Theme::builtin()),
            video: None,
            on_slide_screens: true,
        };
        assert!(Arc::ptr_eq(
            &filled_announcement(plain.clone(), &[], None, None, Default::default()).slide,
            &plain.slide
        ));
    }

    #[test]
    fn clocks_draw_their_format_on_slides_props_announcements_and_themes() {
        use sp_model::{ClockFormat, ClockHours, Object, Role, TextLink};
        let time = jiff::civil::time(15, 4, 5, 0);
        let theme = Theme::builtin();
        for (hours, twelve, minutes, seconds) in [
            (ClockHours::Automatic, true, "3:04", "3:04:05"),
            (ClockHours::Automatic, false, "15:04", "15:04:05"),
            (ClockHours::TwelveHour, false, "3:04", "3:04:05"),
            (ClockHours::TwentyFourHour, true, "15:04", "15:04:05"),
        ] {
            let clock = crate::clock::Reading { time, twelve };
            let values = crate::links::Values { clock, ..Default::default() };
            for (seconds, expected) in [(false, minutes), (true, seconds)] {
                let mut object = Object::text(Role::primary(), "[Clock]");
                object.link = Some(TextLink::Clock { format: Some(ClockFormat { hours, seconds }) });
                let slide = Slide::new(vec![object.clone()]);
                let read: Slide = serde_json::from_str(&serde_json::to_string(&slide).unwrap()).unwrap();
                assert_eq!(read, slide);
                let drawn = |slide: &Slide, theme: &Theme| {
                    drawn_slide(slide, theme, None, sp_model::BuildClock::settled(0), &values, false, None)
                };
                assert_eq!(drawn(&read, &theme).objects[0].as_text(), Some(expected), "reloaded slide");

                let overlay = Overlay { props: vec![slide.clone()], ..Default::default() };
                let prop = overlay.audience_layer(&crate::screens::Look::default(), &values, true, false).unwrap();
                assert_eq!(prop.objects[0].as_text(), Some(expected), "prop");

                let shown = Announcement {
                    slide: Arc::new(slide),
                    theme: Arc::new(theme.clone()),
                    video: None,
                    on_slide_screens: true,
                };
                let shown = filled_announcement(shown, &[], None, None, clock);
                assert_eq!(shown.slide.objects[0].as_text(), Some(expected), "announcement");

                let mut theme = theme.clone();
                let mut layout = theme.templates[0].as_slide("Words");
                layout.objects.push(object.clone());
                theme.templates[0] = theme.templates[0].with_slide(&layout);
                let theme = Theme::from_json(&theme.to_json()).unwrap();
                let mut song = Slide::new(vec![Object::text(Role::primary(), "Song")]);
                song.template = Some(theme.templates[0].id);
                assert!(crate::links::layout_ticks(&song, &theme, None, None));
                let drawn = drawn(&song, &theme);
                let layer = sp_render::layout_objects(&drawn, &theme).unwrap();
                let clock_box = layer.objects.iter().find(|o| o.id == object.id).unwrap();
                assert_eq!(clock_box.as_text(), Some(expected), "theme");
                assert_eq!(clock_box.link, object.link, "theme round trip");
            }
        }
    }

    #[test]
    fn showing_the_live_slide_takes_its_edits_once() {
        use sp_engine::{Command, SlideRef};
        let song = sp_model::parse_song_text("Song", "First words\n\nNext words\n");
        let mut show = sp_engine::Show::new(vec![Arc::new(song)]);
        let click = Command::GoTo(SlideRef { presentation: 0, slide: 0 });
        let enter = Command::GoToStep { presentation: 0, step: 0 };
        let frame = |show: &sp_engine::Show| frame_of(show, sp_model::Transition::default());
        show.apply(click);
        let shown = frame(&show);

        let mut edited = show.presentations()[0].with_slide_text(0, "Current words", "").unwrap();
        let link = sp_model::TextLink::Timer { id: Some(Uuid::from_u128(1)), format: sp_model::TimerFormat::Automatic };
        edited.groups[0].slides[0].objects[0].link = Some(link);
        assert!(!show.edit_presentation(0, Arc::new(edited), false).slides);
        assert_eq!(frame(&show).slide, shown.slide, "editing leaves the live frame alone");

        assert!(show.apply(click).slides);
        let current = frame(&show);
        let slide = current.slide.as_deref().unwrap();
        assert_eq!(slide.texts()[0].1, "Current words");
        assert_eq!(slide.objects[0].link.as_ref(), Some(&link));
        assert!(going_on(&shown, &current).new_slide);
        for command in [click, enter] {
            let changes = show.apply(command);
            assert!(changes.reselected && !changes.slides, "nothing new to send");
            let going = going_on(&current, &frame(&show));
            assert!(!going.new_slide && !going.words && !going.new_media, "{going:?}");
        }
        let edited = show.presentations()[0].with_slide_text(0, "Words for Enter", "").unwrap();
        assert!(!show.edit_presentation(0, Arc::new(edited), false).slides);
        assert!(show.apply(enter).slides);
        assert_eq!(frame(&show).slide.unwrap().texts()[0].1, "Words for Enter");
    }

    #[test]
    fn showing_a_song_again_resolves_its_current_theme_version_even_after_clear() {
        use crate::{service, versions};
        use sp_engine::{Command, Layer, SlideRef};
        let mut theme = Theme::builtin();
        let version = sp_model::Version { id: Uuid::from_u128(2), name: "Evening".to_owned() };
        assert!(theme.add_version(&version, &[0, 1]));
        let theme = Arc::new(theme);
        let known = [version.clone()];
        let song = sp_model::parse_song_text("Song", "First words\n\nNext words\n");
        let mut show = sp_engine::Show::new(vec![Arc::new(song)]);
        let mut services = service::Services::default();
        services.list[0].items.push(service::Item::song("song", "Song"));
        let mut switch = versions::Switch::default();
        let click = Command::GoTo(SlideRef { presentation: 0, slide: 0 });
        let here = versions::Showing { song: 0, item: Some(0) };
        let frame = |show: &sp_engine::Show, switch: &versions::Switch| Frame {
            theme: theme.clone(),
            version: switch.version(),
            ..frame_of(show, sp_model::Transition::default())
        };
        let template = |frame: &Frame| {
            drawn_slide(
                frame.slide.as_deref().unwrap(),
                &frame.theme,
                frame.version,
                sp_model::BuildClock::settled(frame.build_step),
                &no_values(),
                frame.words_hidden,
                frame.end_mark,
            )
            .template
        };
        show.apply(click);
        assert!(!switch.follow(here, &services, &known));
        let usual = frame(&show, &switch);
        let asked = Some(service::ShowWith { version: version.id, keep: false });
        assert!(services.set_show_with(0, asked));
        assert_eq!(template(&frame(&show, &switch)), template(&usual));
        assert!(show.apply(click).reselected);
        assert!(switch.follow(here, &services, &known));
        let changed = frame(&show, &switch);
        assert_ne!(template(&usual), template(&changed));
        assert_eq!(template(&changed), Some(theme.versions[0].templates[1].id));
        assert!(going_on(&usual, &changed).new_slide);
        let other = Command::GoTo(SlideRef { presentation: 0, slide: 1 });
        assert!(show.apply(other).slides);
        assert!(!switch.follow(here, &services, &known));
        assert_eq!(template(&frame(&show, &switch)), template(&changed));

        // Change the setting again, clear, and show the same slide without opening another item.
        assert!(services.set_show_with(0, None));
        assert!(show.apply(Command::Clear(Layer::Slides)).slides);
        assert!(show.apply(click).slides);
        assert!(switch.follow(here, &services, &known));
        assert_eq!(template(&frame(&show, &switch)), template(&usual));
        assert!(show.apply(Command::Clear(Layer::Slides)).slides);
        assert!(services.set_show_with(0, asked));
        assert!(show.apply(click).slides);
        assert!(switch.follow(here, &services, &known));
        assert_eq!(template(&frame(&show, &switch)), template(&changed));
    }

    /// A box hidden on the slide on screen, or shown again, dissolves: the slide's transition isn't
    /// played, and what has built in stays as far as it has got.
    #[test]
    fn a_box_hidden_on_a_slide_with_builds_is_no_new_slide() {
        use sp_engine::{Command, SlideRef};
        use sp_model::{Build, BuildClock, BuildEffect, Object, Shape, Transition, TransitionKind};
        // Words; a shape that comes in by itself with the slide; and two that take a click each.
        let mut song = sp_model::parse_song_text("Song", "One\n");
        for on_click in [false, true, true] {
            let mut shape = Object::shape(Shape::Rectangle);
            shape.build_in = Some(Build { on_click, ..Build::of(BuildEffect::Fly) });
            song.groups[0].slides[0].objects.push(shape);
        }
        let mut show = sp_engine::Show::new(vec![Arc::new(song)]);
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        show.apply(Command::Next);
        let shown = frame_of(&show, Transition::of(TransitionKind::Push));
        let hidden = |frame: &Frame| {
            let slide = frame.slide.as_deref().expect("on screen");
            let (built, _) = slide.built(&frame.theme, BuildClock::settled(frame.build_step));
            built.objects.iter().map(|object| object.hidden).collect::<Vec<_>>()
        };
        assert_eq!(hidden(&shown), [false, false, false, true], "one click done");
        // The words' box, one built in and one still to come: the others stay where they are.
        for at in [0, 2, 3] {
            let mut left = shown.clone();
            Arc::make_mut(left.slide.as_mut().expect("on screen")).objects[at].hidden = true;
            for (was, now) in [(&shown, &left), (&left, &shown)] {
                let going = going_on(was, now);
                assert!(!going.new_slide && going.words && going.look == words_look(), "{at}: {going:?}");
            }
            let mut wanted = [false, false, false, true];
            wanted[at] = true;
            assert_eq!(hidden(&left), wanted, "{at}");
        }
    }

    #[test]
    fn a_box_leaving_the_slide_is_no_new_slide() {
        use sp_engine::{Command, SlideRef};
        use sp_model::{Transition, TransitionKind};
        let mut show = sp_engine::Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        let push = Transition::of(TransitionKind::Push);
        let shown = frame_of(&show, push);
        let mut left = shown.clone();
        Arc::make_mut(left.slide.as_mut().expect("on screen")).objects[0].hidden = true;
        for (was, now) in [(&shown, &left), (&left, &shown)] {
            let going = going_on(was, now);
            assert!(!going.new_slide && going.words && going.look == words_look(), "{going:?}");
        }
        // With anything else changed too, it is another picture of the slide, as ever.
        Arc::make_mut(left.slide.as_mut().expect("on screen")).objects[0].opacity = 0.5;
        assert!(going_on(&shown, &left).new_slide);
    }

    #[test]
    fn hide_the_words_and_show_again_dissolve_whatever_the_slides_own_transition() {
        use sp_engine::{Command, SlideRef};
        use sp_model::{Transition, TransitionKind};
        let mut show = sp_engine::Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        let push = Transition::of(TransitionKind::Push);
        let shown = frame_of(&show, push);
        show.apply(Command::HideWords);
        let hidden = frame_of(&show, push);
        let going = going_on(&shown, &hidden);
        assert!(going.words && !going.new_slide && !going.new_media, "{going:?}");
        assert_eq!(going.look, Transition::default(), "a dissolve of the usual length, not the push");
        assert_eq!(going.look.kind, TransitionKind::Dissolve);
        show.apply(Command::ShowAgain);
        let back = going_on(&hidden, &frame_of(&show, push));
        assert!(back.words && !back.new_slide, "{back:?}");
        assert_eq!(back.look, Transition::default(), "Show Again dissolves too");
        // Next onto another slide gives way by that slide's own transition, as ever.
        show.apply(Command::HideWords);
        let hidden = frame_of(&show, push);
        show.apply(Command::Next);
        let next = going_on(&hidden, &frame_of(&show, push));
        assert!(next.new_slide, "{next:?}");
        assert_eq!(next.look, push);
    }

    /// A made-up VoxLive screen (its address is never opened here).
    fn fake_voxlive_screen() -> crate::voxlive::Screen {
        crate::voxlive::Screen {
            id: "abc2345".to_owned(),
            name: "Spanish".to_owned(),
            language: "es".to_owned(),
            mode: "captions".to_owned(),
            url: "https://voxlive.app/listen/grace/screen/abc2345".to_owned(),
            ..Default::default()
        }
    }

    /// A show of a song and the VoxLive item made from a fake VoxLive screen (its address is
    /// never opened here), and the frame the app sends for it as it stands: with VoxLive's
    /// flag as `App::voxlive_on_screen` sets it, and the transition `refresh_output` gives.
    fn voxlive_show() -> (sp_engine::Show, impl Fn(&sp_engine::Show) -> Frame) {
        let song = sp_model::parse_song_text("Psalm", "The first verse\n\nThe second verse\n");
        let show = sp_engine::Show::new(vec![Arc::new(song), Arc::new(crate::voxlive::item(&[fake_voxlive_screen()]))]);
        let usual = sp_model::Transition::of(sp_model::TransitionKind::Dissolve);
        let frame = move |show: &sp_engine::Show| Frame {
            voxlive: crate::voxlive_captions(show, 1, None),
            ..frame_of(show, crate::slide_transition(show, usual))
        };
        (show, frame)
    }

    #[test]
    fn while_voxlives_page_loads_the_room_still_goes_dark_hides_the_words_and_drops_the_media() {
        use sp_engine::{Command, SlideRef};
        let (mut show, frame) = voxlive_show();
        let media = Picture::from_rgba(1, 1, vec![9, 9, 9, 255]);
        assert!(media.is_some());
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        let verse = Frame { media: media.clone(), ..frame(&show) };
        // VoxLive's card clicked, its new page still to draw: the screens keep the verse.
        show.apply(Command::GoTo(SlideRef { presentation: 1, slide: 0 }));
        let captions = Frame { media: media.clone(), ..frame(&show) };
        assert!(captions.voxlive);
        let held = captions.clone().held_for_page(&verse);
        assert!(held.slide == verse.slide && !held.voxlive, "the verse, as it was");
        let going = going_on(&verse, &held);
        assert!(!going.new_slide && !going.words && !going.new_media, "nothing changes yet: {going:?}");
        // The audience output switched off meanwhile: the room goes dark at once.
        let off = Frame { enabled: false, ..captions.clone() }.held_for_page(&held);
        assert!(!off.enabled && off.slide == verse.slide);
        assert!(going_on(&held, &off).new_slide, "dark now, not when the page has drawn");
        // The words hidden meanwhile: they go at once.
        let hidden = Frame { words_hidden: true, ..captions.clone() }.held_for_page(&held);
        let going = going_on(&held, &hidden);
        assert!(going.words && !going.new_slide && hidden.slide == verse.slide, "{going:?}");
        // The media cleared meanwhile: it goes at once.
        let cleared = Frame { media: None, ..captions.clone() }.held_for_page(&held);
        let going = going_on(&held, &cleared);
        assert!(going.new_media && !going.new_slide, "{going:?}");
        // The page drawn: the captions take the verse's place, as another slide.
        let drawn = Frame { media: None, ..captions };
        let going = going_on(&cleared, &drawn);
        assert!(going.new_slide && drawn.voxlive, "{going:?}");
    }

    #[test]
    fn a_screen_without_voxlives_captions_shows_no_slide_while_they_are_up_and_the_verse_again_after() {
        use crate::screens::Look;
        use sp_engine::{Command, Layer, SlideRef};
        let (mut show, frame) = voxlive_show();
        let room = Look::default();
        let stream = Look { voxlive: false, ..Look::default() };
        // A verse: both show it.
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        let verse = frame(&show);
        assert!(!verse.voxlive);
        assert!(slide_shown(&room, &verse) && slide_shown(&stream, &verse), "both show the verse");
        // The captions: the room shows them, the stream nothing on the slide layer.
        show.apply(Command::GoTo(SlideRef { presentation: 1, slide: 0 }));
        let captions = frame(&show);
        assert!(captions.voxlive && captions.slide.is_some());
        assert!(slide_shown(&room, &captions), "the room shows the captions");
        assert!(!slide_shown(&stream, &captions), "the stream shows nothing in place of them");
        // ...nor the copyright line that goes with a slide's words.
        let line = Some("\u{201c}Psalm\u{201d}  \u{b7}  A. Writer");
        assert!(copyright_shown(line, slide_shown(&stream, &captions), false).is_none());
        // It goes from the verse to nothing as a clear would: the same transition, a new slide.
        let (mut cleared_show, _) = voxlive_show();
        cleared_show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        cleared_show.apply(Command::Clear(Layer::Slides));
        let cleared = frame(&cleared_show);
        assert!(cleared.slide.is_none());
        let to_captions = going_on(&verse, &captions);
        assert!(to_captions.new_slide, "{to_captions:?}");
        assert_eq!(to_captions.look, going_on(&verse, &cleared).look, "as a clear goes");
        // Back to a verse: both show it, by the verse's own way on.
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
        let back = frame(&show);
        assert!(!back.voxlive);
        assert!(slide_shown(&room, &back) && slide_shown(&stream, &back), "both show the verse again");
        assert!(going_on(&captions, &back).new_slide);
        // A screen that leaves the slide layer out shows neither, whatever its switch.
        let lobby = Look { slides: false, ..Look::default() };
        assert!(!slide_shown(&lobby, &verse) && !slide_shown(&lobby, &captions));
    }

    #[test]
    fn choosing_switching_and_clearing_ndi_media_uses_the_media_transition() {
        let show = sp_engine::Show::new(Vec::new());
        let clear = Frame {
            media_transition: sp_model::Transition::of(sp_model::TransitionKind::Push),
            ..frame_of(&show, sp_model::Transition::default())
        };
        let first = Frame { ndi_media: Some("PC (Lectern)".into()), ..clear.clone() };
        let second = Frame { ndi_media: Some("PC (Wide)".into()), ..first.clone() };
        assert!(first.plays_video());
        for (from, to) in [(&clear, &first), (&first, &second), (&second, &clear)] {
            let change = going_on(from, to);
            assert!(change.new_media);
            assert!(!change.new_slide);
            assert_eq!(change.look, clear.media_transition);
        }
        assert_eq!(second.clone().held_for_page(&first).ndi_media, second.ndi_media);
    }

    /// Whatever goes on screen with no transition of its own goes on by the one set (here a
    /// slow Push, not the Dissolve once fixed in places): a Bible passage, VoxLive's captions, a
    /// clear, a message over a song whose own transition is another kind, and an announcement.
    /// A song with a transition of its own keeps it for its slides.
    #[test]
    fn every_kind_goes_on_by_the_transition_set() {
        use sp_engine::{Command, Layer, SlideRef};
        use sp_model::{Transition, TransitionKind};
        let usual = Transition { seconds: 1.5, ..Transition::of(TransitionKind::Push) };
        let own = Transition::of(TransitionKind::Reveal);
        let mut song = sp_model::parse_song_text("Song", "One\n\nTwo\n");
        song.transition = Some(own);
        // A passage has no transition of its own, as `bible::build_passage` makes it.
        let passage = sp_model::parse_song_text("Passage", "Words written for this test\n");
        assert_eq!(passage.transition, None);
        let item = crate::voxlive::item(&[fake_voxlive_screen()]);
        let mut show = sp_engine::Show::new(vec![Arc::new(song), Arc::new(passage), Arc::new(item)]);
        // As `App::refresh_output` sends it.
        let sent = |show: &sp_engine::Show| Frame {
            usual,
            voxlive: crate::voxlive_captions(show, 2, None),
            ..frame_of(show, crate::slide_transition(show, usual))
        };
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        let song = sent(&show);
        show.apply(Command::GoTo(SlideRef { presentation: 1, slide: 0 }));
        let passage = sent(&show);
        let going = going_on(&song, &passage);
        assert!(going.new_slide && going.look == usual, "a passage: {going:?}");
        show.apply(Command::GoTo(SlideRef { presentation: 2, slide: 0 }));
        let captions = sent(&show);
        assert!(captions.voxlive);
        let going = going_on(&passage, &captions);
        assert!(going.new_slide && going.look == usual, "VoxLive's captions: {going:?}");
        show.apply(Command::Clear(Layer::Slides));
        let cleared = sent(&show);
        assert!(cleared.slide.is_none());
        let going = going_on(&captions, &cleared);
        assert!(going.new_slide && going.look == usual, "a clear: {going:?}");
        // The song's slides keep its own transition.
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
        let song_again = sent(&show);
        assert_eq!(going_on(&cleared, &song_again).look, own, "the song's own");
        // A message (or a prop) put over it: the app sends the same frame again with the
        // overlay, and it goes on by the one set, not by the song's own Reveal.
        let going = going_on(&song_again, &song_again.clone());
        assert!(!going.new_slide && !going.words && !going.new_media, "{going:?}");
        assert_eq!(going.look, usual, "a message over the song");
        // An announcement, too.
        assert_eq!(announcement_look(&song_again), usual);
        // The words hidden still dissolve, as they did (the design session's call).
        show.apply(Command::HideWords);
        assert_eq!(going_on(&song_again, &sent(&show)).look, words_look());
        assert_eq!(words_look(), Transition::default());
    }

    /// "What the room sees" (the Program preview, looking at no one screen) shows VoxLive's
    /// captions only as the room's screen does (the first audience screen going out): with the
    /// room's screen switched to leave them out, a stream that shows them (and has the live
    /// page opened) doesn't put them in the operator's window.
    #[test]
    fn the_program_preview_leaves_voxlive_out_when_no_room_screen_shows_it() {
        use crate::screens::{Look, Output, Screen, room_look, voxlive_wanted};
        use sp_engine::{Command, SlideRef};
        let (mut show, frame) = voxlive_show();
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        let verse = frame(&show);
        show.apply(Command::GoTo(SlideRef { presentation: 1, slide: 0 }));
        let captions = frame(&show);
        let main = Screen::new("Main".to_owned(), Output::Display("HDMI".to_owned()));
        let stream = Screen::new("Stream".to_owned(), Output::Ndi("Stream".to_owned()));
        let main_off = Screen { look: Look { voxlive: false, ..Look::default() }, ..main.clone() };
        let screens = [main_off.clone(), stream.clone()];
        assert!(voxlive_wanted(&screens, &[]), "the live page runs, for the stream");
        assert!(!slide_shown(&room_look(&screens), &captions), "but the room's preview leaves it out");
        assert!(slide_shown(&room_look(&screens), &verse), "and shows a verse as ever");
        // The room's screen shows them: so does the preview, and its look is the usual one
        // (nothing is sent for it).
        assert!(slide_shown(&room_look(&[main.clone(), stream.clone()]), &captions));
        assert!(room_look(&[main.clone(), stream.clone()]).is_default());
        // No audience screen going out: none in the preview either.
        let switched_off = Screen { on: false, ..main.clone() };
        assert!(!slide_shown(&room_look(&[switched_off]), &captions));
        assert!(!slide_shown(&room_look(&[]), &captions));
        // A key shows its fill's picture: the room is the next screen going out.
        let key = Screen { look: Look { key_of: Some(main_off.id), ..Look::default() }, ..main.clone() };
        assert!(!slide_shown(&room_look(&[key, main_off]), &captions));
    }

    #[test]
    fn switching_a_screens_voxlive_captions_while_they_are_up_takes_effect_at_once() {
        use sp_engine::{Command, SlideRef};
        let (mut show, frame) = voxlive_show();
        show.apply(Command::GoTo(SlideRef { presentation: 1, slide: 0 }));
        let captions = frame(&show);
        // The same frame: only the look changes, as Settings or `sp` switch it. The screens read
        // the look at every drawing, and a new look draws every screen at once
        // (`OutputMsg::Looks` with `Redraw`), so it needs nothing more than the look itself.
        let mut look = crate::screens::Look::default();
        assert!(slide_shown(&look, &captions));
        look.voxlive = false;
        assert!(!slide_shown(&look, &captions), "switched off: gone");
        look.voxlive = true;
        assert!(slide_shown(&look, &captions), "switched on: back");
    }

    #[test]
    fn a_screen_can_leave_voxlive_out_of_a_prop_and_keep_its_free_page_and_words() {
        let captions = sp_model::Object::web("https://voxlive.app/listen/grace/screen/abc2345".to_owned());
        let free_page = sp_model::Object::web("https://example.com/clock".to_owned());
        let words = sp_model::Object::text(sp_model::Role::primary(), "Welcome");
        let overlay = Overlay {
            props: vec![Slide::new(vec![captions.clone(), free_page.clone(), words.clone()])],
            ..Default::default()
        };
        let mut look = crate::screens::Look::default();
        let shown = |look: &crate::screens::Look| overlay.audience_layer(look, &no_values(), false, false).unwrap();
        assert_eq!(shown(&look).objects, [captions, free_page.clone(), words.clone()]);
        look.voxlive = false;
        assert_eq!(shown(&look).objects, [free_page, words]);
    }

    #[test]
    fn a_screen_can_leave_voxlive_out_of_an_announcement_and_its_layout() {
        let captions = sp_model::Object::web("https://voxlive.app/listen/grace/screen/abc2345".to_owned());
        let free_page = sp_model::Object::web("https://example.com/clock".to_owned());
        let mut slide = Slide::new(vec![captions.clone(), free_page.clone()]);
        let mut theme = Theme::builtin();
        slide.template = Some(theme.templates[0].id);
        theme.templates[0].objects.extend([captions.clone(), free_page.clone()]);
        // The layout and slide have their own boxes, so the renderer draws both sets.
        for object in &mut theme.templates[0].objects {
            object.id = Uuid::new_v4();
        }
        let shown =
            Announcement { slide: Arc::new(slide), theme: Arc::new(theme), video: None, on_slide_screens: true };
        let mut look = crate::screens::Look::default();
        for captions_shown in [true, false] {
            look.voxlive = captions_shown;
            let drawn = shown.for_screen(&look).unwrap();
            let layout = sp_render::layout_objects(&drawn.slide, &drawn.theme).unwrap();
            assert_eq!(!drawn.slide.objects[0].hidden, captions_shown);
            assert_eq!(drawn.slide.objects[1], free_page);
            assert_eq!(layout.objects.len(), if captions_shown { 2 } else { 1 });
            assert_eq!(layout.objects.last().unwrap().kind, free_page.kind);
        }
    }

    #[test]
    fn a_screen_without_voxlive_reuses_the_announcement_it_made_at_the_last_draw() {
        let captions = sp_model::Object::web("https://voxlive.app/listen/grace/screen/abc2345".to_owned());
        let mut slide = Slide::new(vec![captions.clone()]);
        let mut theme = Theme::builtin();
        slide.template = Some(theme.templates[0].id);
        theme.templates[0].objects.push(captions);
        let shown =
            Announcement { slide: Arc::new(slide), theme: Arc::new(theme), video: None, on_slide_screens: true };
        let look = crate::screens::Look { voxlive: false, ..Default::default() };
        let mut plain = VoxliveFree::default();
        let first = shown.for_screen_using(&look, &mut plain).unwrap();
        let second = shown.for_screen_using(&look, &mut plain).unwrap();
        assert!(Arc::ptr_eq(&first.slide, &second.slide));
        assert!(Arc::ptr_eq(&first.theme, &second.theme));
        assert!(!Arc::ptr_eq(&first.slide, &shown.slide), "the captions are left out of a copy");
        assert!(first.slide.objects[0].hidden);
        // A different announcement is made again.
        let other = Announcement { slide: Arc::new((*shown.slide).clone()), ..shown.clone() };
        let third = other.for_screen_using(&look, &mut plain).unwrap();
        assert!(!Arc::ptr_eq(&first.slide, &third.slide));
    }

    #[test]
    fn an_audience_screen_leaves_the_copyright_line_out_while_the_words_are_hidden() {
        let line = Some("\u{201c}River Song\u{201d}  \u{b7}  A. Writer");
        let shown = copyright_shown(line, true, false).expect("with the words");
        assert_eq!(shown.texts().len(), 1);
        assert!(copyright_shown(line, true, true).is_none(), "the words hidden: the line goes with them");
        assert!(copyright_shown(line, false, false).is_none(), "a screen that leaves the slide out");
        assert!(copyright_shown(None, true, false).is_none());
    }

    /// The song on screen with its copyright line shown on every slide, as Settings can set it,
    /// and the line `sync_overlay` sends the screens for it.
    fn with_copyright_line() -> (sp_engine::Show, impl Fn(&sp_engine::Show) -> Option<String>) {
        use sp_engine::{Command, SlideRef};
        let mut song = sp_model::parse_song_text("River Song", "One\n\nTwo\n");
        song.copyright.author = "A. Writer".to_owned();
        let mut show = sp_engine::Show::new(vec![Arc::new(song)]);
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        let line = |show: &sp_engine::Show| {
            let last = |_| crate::end_mark::last_sung(&show.presentations()[0]);
            crate::copyright_line(show, |_| false, crate::service::CopyrightShow::EverySlide, "1234", last)
        };
        (show, line)
    }

    #[test]
    fn with_the_copyright_line_up_hide_the_words_reaches_the_screens_as_one_dissolve() {
        use sp_engine::Command;
        use sp_model::{Transition, TransitionKind};
        let (mut show, line) = with_copyright_line();
        let push = Transition::of(TransitionKind::Push);
        let sent = line(&show).expect("the copyright line is up");
        let before = frame_of(&show, push);
        assert!(copyright_shown(Some(&sent), true, before.words_hidden).is_some(), "over the words");

        show.apply(Command::HideWords);
        // The line `sync_overlay` works out is the same, so it sends no new overlay and doesn't
        // tell the screens again: the one frame `apply` sends is all they get.
        assert_eq!(line(&show).as_deref(), Some(sent.as_str()));
        let hidden = frame_of(&show, push);
        let going = going_on(&before, &hidden);
        assert!(going.words && !going.new_slide, "{going:?}");
        assert_eq!(going.look, Transition::default(), "one dissolve, not the slide's push");
        // In that same dissolve the copyright line leaves the audience screens with the words.
        assert!(copyright_shown(Some(&sent), true, hidden.words_hidden).is_none());

        // Show Again: the same, the other way.
        show.apply(Command::ShowAgain);
        assert_eq!(line(&show).as_deref(), Some(sent.as_str()));
        let back = frame_of(&show, push);
        assert_eq!(going_on(&hidden, &back).look, Transition::default());
        assert!(copyright_shown(Some(&sent), true, back.words_hidden).is_some(), "back with the words");
    }

    #[test]
    fn while_the_words_are_hidden_the_stage_keeps_its_copyright_line() {
        use sp_model::{Object, Role, TextLink};
        let (mut show, line) = with_copyright_line();
        show.apply(sp_engine::Command::HideWords);
        let overlay = Overlay { copyright: line(&show), ..Overlay::default() };
        // A stage layout with a box that shows the copyright line, beside the words.
        let mut layout = crate::stage::builtin_layouts().remove(0);
        let mut copyright = Object::text(Role("copyright".to_owned()), "");
        copyright.link = Some(TextLink::Copyright);
        layout.objects = crate::stage::objects(&layout).into_owned();
        layout.objects.push(copyright);
        let frame = frame_of(&show, sp_model::Transition::default());
        let stage = crate::stage::slide(frame.slide.as_deref(), None, &overlay, &frame.about, &layout);
        let texts = stage.texts();
        assert!(
            texts
                .iter()
                .any(|(role, words)| role.as_ref().is_some_and(|r| r.0 == "copyright") && words.contains("A. Writer")),
            "{texts:?}"
        );
        assert!(texts.iter().any(|(_, words)| words == "One"), "and the words: {texts:?}");
    }

    #[test]
    fn the_log_says_why_the_end_mark_was_left_out() {
        let (no_room, on_purpose) = (
            end_mark_left_out_words(sp_render::MarkLeftOut::NoRoom),
            end_mark_left_out_words(sp_render::MarkLeftOut::OverTheOtherLanguage),
        );
        assert!(no_room.contains("no room") && no_room.contains("even at its smallest"), "{no_room}");
        assert!(on_purpose.contains("on purpose") && on_purpose.contains("other language"), "{on_purpose}");
        assert!(!on_purpose.contains("no room"), "{on_purpose}");
    }

    #[test]
    fn the_end_mark_comes_with_the_slide_dissolves_under_it_and_never_reaches_the_stage() {
        use sp_engine::{Command, SlideRef};
        use sp_model::{BuildClock, Transition, TransitionKind};
        let mut show = sp_engine::Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n\nTwo\n"))]);
        let push = Transition::of(TransitionKind::Push);
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        let first = frame_of(&show, push);
        show.apply(Command::Next);
        let floor = crate::end_mark::floor(false);
        let plain = frame_of(&show, push);
        let marked = Frame { end_mark: Some(floor), ..plain.clone() };
        // Onto the last slide, the mark comes with it in the slide's own transition; leaving,
        // it goes with it.
        let on = going_on(&first, &marked);
        assert!(on.new_slide && !on.words && on.look == push, "{on:?}");
        let off = going_on(&marked, &first);
        assert!(off.new_slide && !off.words && off.look == push, "{off:?}");
        // Switched on or off while the slide is up, it dissolves under the words: the slide
        // itself doesn't move.
        for (was, now) in [(&plain, &marked), (&marked, &plain)] {
            let going = going_on(was, now);
            assert!(going.words && !going.new_slide && !going.new_media, "{going:?}");
            assert_eq!(going.look, Transition::default());
        }
        // Its theme gives it another look while it is up (the mark's window): only the mark
        // changes, so it dissolves, and the slide's own transition isn't played again. The
        // theme comes as a new copy each time, so it is told by what it holds.
        let squares = sp_model::EndLook { mark: sp_model::EndMark::Square, size: 120, ..sp_model::EndLook::default() };
        let restyled = Frame { theme: Arc::new(Theme { end_look: squares, ..Theme::builtin() }), ..marked.clone() };
        for (was, now) in [(&marked, &restyled), (&restyled, &marked)] {
            let going = going_on(was, now);
            assert!(going.words && !going.new_slide && !going.new_media, "{going:?}");
            assert_eq!(going.look, Transition::default(), "a dissolve, not the slide\u{2019}s Push");
        }
        // The same theme in a new copy is no change at all, and a slide with no mark due has
        // none to dissolve: the look waits in the theme for a last slide.
        let copy = Frame { theme: Arc::new(Theme::builtin()), ..marked.clone() };
        assert!(!going_on(&marked, &copy).words);
        let unmarked = Frame { theme: restyled.theme.clone(), ..plain.clone() };
        assert!(!going_on(&plain, &unmarked).words);
        // A theme changed in more than its mark (its name here, as any other part) is another
        // theme: that is not the mark's dissolve.
        let renamed = Theme { name: "Evening".to_owned(), end_look: squares, ..Theme::builtin() };
        assert!(!only_end_look_differs(&marked.theme, &renamed));
        assert!(!going_on(&marked, &Frame { theme: Arc::new(renamed), ..marked.clone() }).words);
        // A screen with a theme of its own: its list of themes says the same of each screen.
        let (hall, lobby) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let own = vec![(hall, marked.theme.clone()), (lobby, marked.theme.clone())];
        let hall_restyled = vec![(hall, restyled.theme.clone()), (lobby, Arc::new(Theme::builtin()))];
        assert!(own_end_look_changed(&own, &hall_restyled));
        assert!(!own_end_look_changed(&own, &[(hall, Arc::new(Theme::builtin()))]), "new copies only");
        assert!(
            !own_end_look_changed(&[], &hall_restyled),
            "a theme of its own just given: not the mark\u{2019}s change"
        );
        // An audience screen draws the slide with the mark, and without it while the words
        // are hidden: it goes with them, in the same dissolve.
        let theme = Theme::builtin();
        let drawn = |frame: &Frame| {
            let slide = frame.slide.as_ref().expect("on screen");
            drawn_slide(slide, &theme, None, BuildClock::settled(0), &no_values(), frame.words_hidden, frame.end_mark)
        };
        assert_eq!(drawn(&marked).end_mark, Some(floor));
        assert_eq!(drawn(&plain).end_mark, None);
        let hidden = Frame { words_hidden: true, ..marked.clone() };
        assert_eq!((drawn(&hidden).end_mark, drawn(&hidden).words_hidden), (None, true));
        assert!(going_on(&marked, &hidden).words);
        // The words are the song's own either way.
        assert_eq!(drawn(&marked).texts(), drawn(&plain).texts());
        // The slide the frame carries, which the stage screens show, never has it.
        assert_eq!(marked.slide.as_ref().expect("on screen").end_mark, None);
        let layout = crate::stage::builtin_layouts().remove(0);
        let stage = crate::stage::slide(marked.slide.as_deref(), None, &Overlay::default(), &marked.about, &layout);
        assert_eq!(stage.end_mark, None);
    }

    #[test]
    fn the_end_mark_waits_until_every_build_on_the_slide_has_played() {
        use sp_model::{Build, BuildClock, BuildEffect};
        let theme = Theme::builtin();
        let floor = Some(crate::end_mark::floor(false));
        let drawn = |slide: &Slide, clock: BuildClock| {
            drawn_slide(slide, &theme, None, clock, &no_values(), false, floor).end_mark.is_some()
        };
        let last = || sp_model::parse_song_text("Song", "One\nTwo\nThree\n").groups[0].slides[0].clone();
        // Its three paragraphs come a click each: the mark after the third, once it is in.
        let mut clicked = last();
        clicked.objects[0].build_in =
            Some(Build { on_click: true, by_paragraph: true, ..Build::of(BuildEffect::Dissolve) });
        assert_eq!(clicked.click_steps().len(), 3);
        for step in 0..3 {
            assert!(!drawn(&clicked, BuildClock::settled(step)), "after {step} of three clicks");
        }
        assert!(drawn(&clicked, BuildClock::settled(3)), "every paragraph in");
        // Words that dissolve in whole on a click: not before the click, not while they are
        // still coming in, and then.
        let mut whole = last();
        whole.objects[0].build_in = Some(Build { on_click: true, ..Build::of(BuildEffect::Dissolve) });
        assert!(!drawn(&whole, BuildClock::settled(0)));
        let coming = BuildClock { step: 1, since_on: Some(60.0), since_step: 0.05 };
        assert!(!drawn(&whole, coming), "never over words still coming in");
        assert!(drawn(&whole, BuildClock::settled(1)));
        // Words that come in by themselves with the slide: the mark once they are in.
        let mut timed = last();
        timed.objects[0].build_in = Some(Build::of(BuildEffect::Dissolve));
        assert!(!drawn(&timed, BuildClock { step: 0, since_on: Some(0.05), since_step: 0.05 }));
        assert!(!drawn(&timed, BuildClock { step: 0, since_on: None, since_step: 0.0 }), "the slide still coming on");
        assert!(drawn(&timed, BuildClock::settled(0)));
        // A shape that leaves on a click: the mark after that click.
        let mut leaving = last();
        let mut shape = sp_model::Object::shape(sp_model::Shape::Rectangle);
        shape.build_out = Some(Build::of(BuildEffect::Dissolve));
        leaving.objects.push(shape);
        assert!(!drawn(&leaving, BuildClock::settled(0)) && drawn(&leaving, BuildClock::settled(1)));
        // No builds: at once.
        assert!(drawn(&last(), BuildClock::settled(0)));
        assert!(drawn(&last(), BuildClock { step: 0, since_on: Some(0.0), since_step: 0.0 }));
    }

    #[test]
    fn a_slide_gone_back_to_does_not_move_again() {
        use sp_model::{Build, BuildEffect, Object, Shape};
        let build = Build { seconds: 5.0, ..Build::of(BuildEffect::Dissolve) };
        let shape = |build_in| Object { build_in: Some(build_in), ..Object::shape(Shape::Rectangle) };
        let slide = Slide::new(vec![shape(build), shape(Build { on_click: true, ..build })]);
        let now = Instant::now();
        // As the screens show it as it comes on with so many clicks done, fading in over a second.
        let comes_on = |step, finished| {
            let clock = clock_of(step, now + Duration::from_secs(1), now, BuildsDone::all(finished), now);
            let (built, moving) = slide.built(&Theme::builtin(), clock);
            (built.objects.iter().map(|object| object.hidden).collect::<Vec<_>>(), moving, clock.since_on.is_some())
        };
        assert_eq!(comes_on(0, false), (vec![true, true], false, false), "its start: all still to come");
        assert_eq!(comes_on(1, true), (vec![false, false], false, true), "as it was left");
        assert_eq!(comes_on(0, true), (vec![false, true], false, true), "what came by itself is there");
    }

    /// Windows' clock starts with the computer, and a moment before that can't be said: a slide
    /// shown in its first minutes must come whole all the same.
    #[test]
    fn a_click_right_after_the_computer_started_shows_what_came_before_it() {
        use sp_model::{Build, BuildEffect, Object, Shape};
        let build = Build { delay: 3.0, ..Build::of(BuildEffect::Dissolve) };
        let shape = |build_in| Object { build_in: Some(build_in), ..Object::shape(Shape::Rectangle) };
        let slide = Slide::new(vec![shape(build), shape(Build { on_click: true, delay: 0.0, ..build })]);
        let (now, none) = (Instant::now(), BuildsDone::default());
        let on = now + Duration::from_secs(1);
        let shown = |(slide_on, done): (Instant, BuildsDone)| {
            let (built, _) =
                slide.built(&Theme::builtin(), clock_of(1, slide_on, now, done, now + Duration::from_millis(100)));
            built.objects.iter().map(|object| !object.hidden).collect::<Vec<_>>()
        };
        assert_eq!(shown((on, none)), [false, true], "not told of the click");
        assert_eq!(shown(started_by_a_click(on, none, Duration::from_secs(3), now)), [true, true]);
        // No clock has run for so long: as one that has only just started.
        let young = started_by_a_click(on, none, Duration::MAX, now);
        assert_eq!(young, (on, BuildsDone { with_slide: true, last_click: false }));
        assert_eq!(shown(young), [true, true]);
    }

    #[test]
    fn hiding_the_words_keeps_the_builds_played_so_far() {
        use sp_engine::{Command, SlideRef};
        use sp_model::{Build, BuildClock, BuildEffect, Object, Shape, Transition};
        // Words, then three shapes that come in a click each.
        let mut song = sp_model::parse_song_text("Song", "One\n");
        let on_click = Build { on_click: true, ..Build::of(BuildEffect::Fly) };
        for _ in 0..3 {
            let mut shape = Object::shape(Shape::Rectangle);
            shape.build_in = Some(on_click);
            song.groups[0].slides[0].objects.push(shape);
        }
        let mut show = sp_engine::Show::new(vec![Arc::new(song)]);
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        show.apply(Command::Next);
        show.apply(Command::Next);
        assert_eq!(show.build_step(), 2, "two of the three built in");
        let played = frame_of(&show, Transition::default());
        show.apply(Command::HideWords);
        let hidden = frame_of(&show, Transition::default());
        // Not another slide: the screens keep its clocks, so nothing built in plays again.
        let going = going_on(&played, &hidden);
        assert!(!going.new_slide && going.words, "{going:?}");
        assert_eq!(hidden.build_step, 2);
        // At that step the room sees the same shapes, without the words.
        let theme = Theme::builtin();
        let drawn = |frame: &Frame| {
            let slide = frame.slide.as_deref().expect("on screen");
            drawn_slide(slide, &theme, None, BuildClock::settled(2), &no_values(), frame.words_hidden, None)
        };
        let (with, without) = (drawn(&played), drawn(&hidden));
        let shown = |slide: &Slide| slide.objects.iter().map(|object| !object.hidden).collect::<Vec<_>>();
        assert_eq!(shown(&with), [true, true, true, false]);
        assert_eq!(shown(&without), shown(&with));
        assert!(without.words_hidden && !with.words_hidden);
    }

    #[test]
    fn a_problem_that_keeps_coming_is_said_once_then_once_a_minute_with_its_count() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut said = Vec::new();
        assert_eq!(said_again(&mut said, "too large", at(0)), Some(0));
        // Sixty times a second for a minute, with another problem coming turn about: neither
        // makes the other news again.
        assert_eq!(said_again(&mut said, "refused", at(1)), Some(0));
        let mut written = 0;
        for frame in 1..3600 {
            written += u32::from(said_again(&mut said, "too large", at(frame * 16)).is_some());
            written += u32::from(said_again(&mut said, "refused", at(frame * 16 + 1)).is_some());
        }
        assert_eq!(written, 0);
        assert_eq!(said_again(&mut said, "too large", at(60_000)), Some(3599));
        assert_eq!(said_again(&mut said, "too large", at(60_016)), None);
    }

    #[test]
    fn a_screen_switched_off_sends_its_background_only() {
        // What a screen switched off on NDI or a DeckLink output is drawn with: what every
        // screen shows while its kind is switched off, so black (clear, for a see-through one).
        let theme = Arc::new(Theme::builtin());
        let (media, slide, over, drawn_with, announcement) = switched_off(None, &theme);
        assert!(media.is_none() && slide.is_none() && over.is_none() && announcement.is_none());
        assert!(Arc::ptr_eq(&drawn_with, &theme));
        let layout = Arc::new(Theme::builtin());
        let (.., stage_with, _) = switched_off(Some(&layout), &theme);
        assert!(Arc::ptr_eq(&stage_with, &layout), "a stage screen keeps its layout, with no words");
    }

    #[test]
    fn a_slow_gpu_holds_a_drawing_for_one_picture() {
        let mut round = Round::default();
        round.begin();
        round.note(&Ok(()));
        assert!(!round.slow && !round.failed);
        // Too heavy is not too slow: the other pictures are still asked for.
        round.note(&Err(sp_render::PaintError::TooHeavy));
        assert!(!round.slow && round.failed);
        // The GPU too slow with one picture: the rest of that drawing's are not asked for.
        round.note(&Err(sp_render::PaintError::NotNow("too slow".to_owned())));
        assert!(round.slow);
        round.begin();
        assert!(!round.slow && !round.failed, "a new drawing asks again");
    }

    /// A screen on a display that refuses its next pictures for these reasons.
    fn screen_that_refuses(device: &wgpu::Device, name: &str, refuses: impl IntoIterator<Item = Why>) -> Target {
        let (width, height) = (64, 36);
        Target {
            id: Uuid::new_v4(),
            name: name.to_owned(),
            onto: Onto::Aid(refuses.into_iter().map(Handed::Not).collect()),
            config: wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: wgpu::TextureFormat::Rgba8Unorm,
                width,
                height,
                present_mode: wgpu::PresentMode::AutoVsync,
                color_space: wgpu::SurfaceColorSpace::Auto,
                desired_maximum_frame_latency: 2,
                alpha_mode: wgpu::CompositeAlphaMode::Auto,
                view_formats: vec![],
            },
            pass: None,
            texture: target_texture(device, width, height),
            part: None,
            shown: None,
            fade: None,
            code: CodeKept::default(),
            configured: true,
            trouble: crate::applog::Lasting::default(),
            debt: Debt::default(),
            passed_over: None,
            passed_over_said: false,
            close: None,
            close_shown: None,
            close_tries: 0,
            minimised: false,
            pretend_panic: false,
            picture_in_hand: false,
        }
    }

    fn refusals_left(output: &Output, index: usize) -> usize {
        match &output.targets[index].onto {
            Onto::Aid(refuses) => refuses.len(),
            _ => 0,
        }
    }

    /// Draws what is owed once it is due, as the thread does, and says how many times it drew.
    fn pay(output: &mut Output, most: Duration) -> usize {
        let began = Instant::now();
        let mut drew = 0;
        while began.elapsed() < most && output.targets.iter().any(|target| target.debt.owes()) {
            drew += usize::from(output.draw_again_if_due());
            std::thread::sleep(Duration::from_millis(2));
        }
        drew
    }

    fn fade_to_its_end(output: &mut Output) {
        let began = Instant::now();
        while output.fading.is_some() {
            output.step_fade();
            assert!(began.elapsed() < Duration::from_secs(20), "the fade ends");
        }
    }

    /// Two screens: one's display refuses a picture that cuts in while the other fades. It keeps
    /// the old picture for the fade's time only, whatever the other shows meanwhile, and the
    /// drawing that pays it draws no other screen.
    #[test]
    fn a_picture_refused_while_another_screen_fades_is_shown_once_the_fade_has_ended() {
        let test = "a_picture_refused_while_another_screen_fades_is_shown_once_the_fade_has_ended";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        output.targets =
            vec![screen_that_refuses(&device, "Refuses", [Why::Refused]), screen_that_refuses(&device, "Fades", [])];
        output.targets[1].shown = Some(vello::Scene::new());
        output.look = sp_model::Transition { seconds: 0.1, ..sp_model::Transition::default() };
        output.draw(true);
        assert!(output.targets[0].debt.owes() && output.targets[0].shown.is_none());
        assert!(output.fading.is_some() && !output.draw_again_if_due(), "a fade isn't cut short for it");
        fade_to_its_end(&mut output);
        assert!(output.targets[0].debt.owes() && !output.targets[1].debt.owes());
        // Were the other drawn too, its display would take this refusal off its list.
        output.targets[1].onto = Onto::Aid([Handed::Not(Why::Busy)].into());
        assert_eq!(pay(&mut output, Duration::from_secs(5)), 1);
        assert!(output.targets[0].shown.is_some());
        assert_eq!(refusals_left(&output, 1), 1, "only the screen that owed was drawn");
    }

    /// Two screens, and one is switched off as the slide changes, in the middle of the fade before:
    /// it is black at once, while the other goes on with its fade.
    #[test]
    fn a_screen_switched_off_as_the_slide_changes_does_not_fade_to_black() {
        let test = "a_screen_switched_off_as_the_slide_changes_does_not_fade_to_black";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        output.targets = vec![screen_that_refuses(&device, "Off", []), screen_that_refuses(&device, "On", [])];
        for target in &mut output.targets {
            target.shown = Some(vello::Scene::new());
        }
        output.look = sp_model::Transition { seconds: 5.0, ..sp_model::Transition::default() };
        output.draw(true);
        assert!(output.targets.iter().all(|target| target.fade.is_some()), "both fade");
        output.dark = vec![output.targets[0].id];
        output.draw(true);
        assert!(output.targets[0].fade.is_none() && output.targets[0].shown.is_some(), "black at once");
        assert!(output.targets[1].fade.is_some(), "the other fades");
    }

    /// Drawn in software a slide change and a clear are cuts, whatever is set; on a chip they fade
    /// as they did; and it follows the graphics as they change while the app runs.
    #[test]
    fn a_change_is_a_cut_while_the_screens_are_drawn_in_software_only() {
        let test = "a_change_is_a_cut_while_the_screens_are_drawn_in_software_only";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        output.targets = vec![screen_that_refuses(&device, "Screen", [])];
        output.targets[0].shown = Some(vello::Scene::new());
        let set = sp_model::Transition { seconds: 5.0, ..sp_model::Transition::default() };
        output.frame.transition = set;
        for (software, times) in [(false, 1), (true, 2), (false, 1), (true, 1)] {
            output.drawn_in_software = software;
            for _ in 0..times {
                output.look = set;
                output.draw(true);
                let fades = (output.fading.is_some(), output.targets[0].fade.is_some());
                assert_eq!(fades, (!software, !software), "drawn in software: {software}");
                assert_eq!(output.targets[0].shown.is_some(), software, "shown whole at once in software only");
            }
        }
        assert_eq!(output.frame.transition, set, "the setting stays as it was chosen");
    }

    /// After the graphics were lost, the new ones say whether the screens fade, not the old ones; a
    /// thread started over on the same ones says no second time in the log that it doesn't.
    #[test]
    fn new_graphics_say_whether_the_screens_fade() {
        let test = "new_graphics_say_whether_the_screens_fade";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        let software = draws_in_software(&device);
        (output.drawn_in_software, output.software_said) = (!software, true);
        assert!(output.start_again(false, false));
        assert_eq!((output.drawn_in_software, output.software_said), (software, true));
        output.drawn_in_software = !software;
        let (queue, painter) = (output.queue.clone(), Painter::new(&device).expect("a painter"));
        let output = output.park().unpark(device, queue, painter, false);
        assert_eq!((output.drawn_in_software, output.software_said), (software, false));
    }

    /// Every step of a fade refused, and its last picture: the steps have used up none of that
    /// picture's tries, it is shown a moment later, and the operator is told nothing.
    #[test]
    fn a_last_step_refused_has_all_its_tries() {
        let Some((mut output, device)) = with_no_screens("a_last_step_refused_has_all_its_tries") else { return };
        const MANY: usize = 100_000;
        output.targets = vec![screen_that_refuses(&device, "Refuses", vec![Why::Refused; MANY])];
        output.targets[0].shown = Some(vello::Scene::new());
        output.look = sp_model::Transition { seconds: 1.0, ..sp_model::Transition::default() };
        output.draw(true);
        assert!(output.targets[0].fade.as_ref().is_some_and(|fade| fade.cache.is_none()), "painted from here on");
        fade_to_its_end(&mut output);
        assert!(MANY - refusals_left(&output, 0) > usize::from(debt::DRAW_AGAIN_TRIES), "steps enough");
        let owed = output.targets[0].debt;
        assert_eq!(owed.told(), None);
        assert!(owed.again_at().is_some_and(|at| at <= Instant::now() + debt::DRAW_AGAIN_AFTER));
        output.targets[0].onto = Onto::Aid([Handed::Not(Why::Busy)].into());
        assert_eq!(pay(&mut output, Duration::from_secs(5)), 2);
    }

    /// A video leaves in a dissolve and its display won't take a step of it: the fade goes on with
    /// the new picture. Painted, the video that has left would be black, or an old picture.
    #[test]
    fn a_dissolve_a_video_leaves_in_goes_on_with_the_new_picture_when_its_step_is_refused() {
        let test = "a_dissolve_a_video_leaves_in_goes_on_with_the_new_picture_when_its_step_is_refused";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        let filled = |color| {
            let mut scene = vello::Scene::new();
            let all = vello::kurbo::Rect::new(0.0, 0.0, 64.0, 36.0);
            scene.fill(vello::peniko::Fill::NonZero, vello::kurbo::Affine::IDENTITY, color, None, &all);
            scene
        };
        let from = filled(vello::peniko::Color::from_rgba8(200, 0, 0, 255));
        let to = filled(vello::peniko::Color::from_rgba8(0, 0, 200, 255));
        assert_ne!(from.encoding().draw_data, to.encoding().draw_data);
        let queue = output.queue.clone();
        let mut side = |scene| output.painter.cache_whole(&device, &queue, scene, 64, 36).expect("a side");
        let leaves = Some((side(&from), side(&to)));
        let mut screen = screen_that_refuses(&device, "Refuses", [Why::Refused]);
        screen.fade = Some(Fade { from, to, cache: None, over: None, leaves, waits_for_video: false });
        output.targets = vec![screen];
        let look = sp_model::Transition { seconds: 5.0, ..sp_model::Transition::default() };
        output.set_fading(Some((Instant::now(), look)));
        output.step_fade();
        let fade = output.targets[0].fade.as_ref().expect("the fade goes on");
        assert!(fade.leaves.is_none());
        assert_eq!(fade.from.encoding().draw_data, fade.to.encoding().draw_data);
    }

    /// The thread's drawing with a preview of 64 x 36, one screen that shows a picture, a video
    /// playing that gives none, and a dissolve of these seconds begun; `None` with no GPU here.
    fn dissolving_over_a_video(test: &str, seconds: f32) -> Option<Output> {
        let (mut output, device) = with_no_screens(test)?;
        output.preview_targets = (0..2).map(|_| sp_render::target_texture(&device, 64, 36)).collect();
        output.targets = vec![screen_that_refuses(&device, "Fades", [])];
        output.targets[0].shown = Some(vello::Scene::new());
        output.preview_shown = Some(vello::Scene::new());
        output.frame.enabled = true;
        output.frame.video = Some(sp_video::Frames::Live(sp_video::LiveFrames::new()));
        output.look = sp_model::Transition { seconds, ..sp_model::Transition::default() };
        output.draw(true);
        assert!(output.fading.is_some() && output.preview_fade.is_some(), "the dissolve has begun");
        Some(output)
    }

    fn previews_drawn(output: &Output) -> u64 {
        output.live_preview.drawn.load(std::sync::atomic::Ordering::Acquire)
    }

    /// A dissolve over a playing video: the preview keeps to its own pace, not a picture for each
    /// step of the screens', and its last picture is drawn as the dissolve ends.
    #[test]
    fn the_preview_keeps_its_pace_in_a_dissolve_over_a_video_and_ends_with_it() {
        let test = "the_preview_keeps_its_pace_in_a_dissolve_over_a_video_and_ends_with_it";
        let Some(mut output) = dissolving_over_a_video(test, 0.5) else { return };
        let (before, began, mut steps) = (previews_drawn(&output), Instant::now(), 0_u64);
        while output.fading.is_some() {
            output.step_fade();
            steps += 1;
            std::thread::sleep(Duration::from_millis(5));
            assert!(began.elapsed() < Duration::from_secs(20), "the fade ends");
        }
        // One for each time its pace allows, one that was due as it began, and the last.
        let most = 2 + began.elapsed().as_millis() as u64 / LIVE_PREVIEW_EVERY.as_millis() as u64;
        let drawn = previews_drawn(&output) - before;
        assert!(drawn <= most, "{drawn} pictures of the preview in {steps} steps, {most} at its pace");
        assert!(output.preview_fade.is_none() && output.preview_shown.is_some(), "it ended with the dissolve");
    }

    /// The windows' own fades can all end before the clock says the dissolve has: the preview's
    /// ends with them, and doesn't stop short of the new slide.
    #[test]
    fn the_preview_ends_with_a_dissolve_the_windows_end_early() {
        let test = "the_preview_ends_with_a_dissolve_the_windows_end_early";
        let Some(mut output) = dissolving_over_a_video(test, 30.0) else { return };
        let before = previews_drawn(&output);
        output.targets[0].fade = None;
        output.step_fade();
        assert!(output.fading.is_none(), "the dissolve has ended");
        assert!(output.preview_fade.is_none() && previews_drawn(&output) > before, "and the preview's with it");
    }

    /// A playing video is looked at as its next picture is due, never more than 8 ms later than
    /// now, and never again and again when the player is late.
    #[test]
    fn a_video_is_looked_at_when_its_next_picture_is_due() {
        let now = Instant::now();
        let ms = Duration::from_millis;
        let look = |due, empty| look_again_for_video(VIDEO_POLL, due, empty, now);
        assert_eq!(look(None, 0), VIDEO_POLL, "nothing known");
        assert_eq!(look(Some(now + ms(33)), 0), VIDEO_POLL, "far off");
        assert_eq!(look(Some(now + ms(3)), 0), ms(4));
        assert_eq!(look(Some(now), 0), AFTER_DUE);
        // Due already, and nothing there: twice at once, then as before.
        let past = now.checked_sub(ms(20));
        assert!(past.is_some());
        assert_eq!((look(past, 0), look(past, 1)), (AFTER_DUE, AFTER_DUE));
        assert_eq!((look(past, 2), look(past, 200)), (VIDEO_POLL, VIDEO_POLL));
        // One that has given nothing for a second is looked at as seldom as before.
        assert_eq!(look_again_for_video(VIDEO_IDLE_POLL, past, 2, now), VIDEO_IDLE_POLL);
    }

    /// A player that gives nothing once its picture is due: in 200 ms the thread looks about as
    /// often as every 8 ms, two looks more at most.
    #[test]
    fn a_player_that_gives_nothing_is_not_looked_at_again_and_again() {
        let start = Instant::now();
        let due = start + Duration::from_millis(5);
        let (mut now, mut empty, mut looks) = (start, 0_u8, 0);
        while now < start + Duration::from_millis(200) {
            now += look_again_for_video(VIDEO_POLL, Some(due), empty, now);
            empty = empty.saturating_add(u8::from(due <= now));
            looks += 1;
        }
        assert!(looks <= 200 / 8 + 3, "{looks} looks");
    }

    /// While a drawing waits for its pictures to be painted on the processor's own thread, the video's
    /// next picture is soon overdue and not taken: the thread doesn't look for it every millisecond.
    #[test]
    fn a_video_is_not_hurried_for_while_a_painting_is_awaited() {
        let test = "a_video_is_not_hurried_for_while_a_painting_is_awaited";
        if sp_video::ffmpeg_program().is_none() {
            println!("SKIPPED: {test}: no FFmpeg here");
            return;
        }
        let Some((mut output, _device)) = with_no_screens(test) else { return };
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/backgrounds/Drifting Light.mp4");
        let (lend, begin) = (sp_video::Lend::Planes, sp_video::Begin { looping: true, ..Default::default() });
        let mut player = sp_video::Player::open_with_ffmpeg(&path, lend, begin).expect("the video opens");
        player.play();
        output.frame.enabled = true;
        output.frame.video = Some(player.frames());
        let began = Instant::now();
        while !(output.take_video_picture() && output.next_video_due().is_some()) {
            player.tick();
            assert!(began.elapsed() < Duration::from_secs(30), "the video plays");
            std::thread::sleep(Duration::from_millis(2));
        }
        let all = OwedWhich::of(Which::All);
        output.owed = Some(Owed { new_picture: true, which: all, picture_changes: false, since: Instant::now() });
        let (began, mut looks) = (Instant::now(), 0);
        while began.elapsed() < Duration::from_millis(400) {
            std::thread::sleep(output.video_wait());
            assert!(!output.take_video_picture(), "none is taken meanwhile");
            looks += 1;
        }
        assert!(looks <= 400 / 8 + 2, "{looks} looks in 0.4 s");
    }

    /// Words that scroll or build over a playing video are drawn whole at every refresh: no texture of
    /// the slide is kept, which would be another each time. A slide that stands still is kept
    /// from the drawing it cuts in with.
    #[test]
    fn words_that_scroll_or_build_over_a_video_are_not_kept_in_a_texture() {
        let test = "words_that_scroll_or_build_over_a_video_are_not_kept_in_a_texture";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        if output.painter.paints_on_worker() || !output.fade_cache {
            println!("SKIPPED: {test}: no slide is kept as it cuts in here");
            return;
        }
        output.targets = vec![screen_that_refuses(&device, "Cuts", [])];
        output.frame.enabled = true;
        output.frame.video = Some(sp_video::Frames::Live(sp_video::LiveFrames::new()));
        output.video_picture = sp_render::Picture::from_rgba(2, 2, vec![90; 16]);
        output.look = sp_model::Transition::of(sp_model::TransitionKind::Cut);
        let still = sp_model::Object::text(sp_model::Role::primary(), "Morning light");
        let mut scrolls = still.clone();
        scrolls.text_style_mut().expect("a text").scroll = Some(sp_model::Scroll::Up);
        let mut builds = still.clone();
        builds.build_in =
            Some(sp_model::Build { seconds: 60.0, ..sp_model::Build::of(sp_model::BuildEffect::Dissolve) });
        for (what, object, kept) in [("still", still, 1), ("scrolls", scrolls, 0), ("builds", builds, 0)] {
            output.frame.slide = Some(Arc::new(Slide::new(vec![object])));
            output.slide_on = Instant::now();
            output.draw(true);
            assert_eq!(output.steady.len(), kept, "{what}: as it cuts in");
            let textures = output.painter.moving_pictures();
            for _ in 0..5 {
                output.draw(false);
            }
            assert_eq!(output.steady.len(), 0, "{what}: a whole drawing keeps none");
            assert!(output.painter.moving_pictures() <= textures, "{what}: no more textures are kept");
        }
    }

    /// A window's picture now.
    fn picture_in(output: &Output, index: usize) -> Vec<u8> {
        read_pixels(&output.device, &output.queue, &output.targets[index].texture).expect("the window's picture")
    }

    /// A camera or NDI source on the Media layer: once a drawing of its next picture has made the
    /// slide's texture, its pictures reach a window with nothing painted by the renderer, with
    /// words over them or none, and look as they do painted. A new slide is painted, once.
    #[test]
    fn a_live_inputs_pictures_reach_a_window_without_the_renderer() {
        let test = "a_live_inputs_pictures_reach_a_window_without_the_renderer";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        if output.media_pass.is_none() || !output.fade_cache {
            println!("SKIPPED: {test}: the renderer paints every picture here");
            return;
        }
        output.targets = vec![screen_that_refuses(&device, "Hall", [])];
        output.look = sp_model::Transition::of(sp_model::TransitionKind::Cut);
        let source = "a live inputs pictures reach a window";
        output.frame.enabled = true;
        output.frame.ndi_media = Some(source.to_owned());
        let came = |shade: u8| {
            let rgba = [shade, 90, 255 - shade, 255].repeat(64 * 36);
            sp_render::show_ndi(source, sp_render::Picture::from_rgba(64, 36, rgba).expect("a picture"));
        };
        let words = Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), "Morning light")]);
        for slide in [None, Some(Arc::new(words))] {
            let what = if slide.is_some() { "words" } else { "no words" };
            output.frame.slide = slide;
            came(10);
            output.draw(true);
            output.draw_with(false, Which::Moving);
            assert_eq!(output.steady.len(), 1, "{what}: the slide is kept");
            for shade in [60, 120, 240] {
                came(shade);
                let paints = output.painter.paints();
                output.draw_with(false, Which::Moving);
                assert_eq!(output.painter.paints(), paints, "{what}: nothing is painted");
                let laid = picture_in(&output, 0);
                let pass = output.media_pass.take();
                output.draw_with(false, Which::Moving);
                assert!(output.painter.paints() > paints, "{what}: painted without the pass");
                output.media_pass = pass;
                let painted = picture_in(&output, 0);
                let far = laid.iter().zip(&painted).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(far.is_some_and(|far| far <= 3), "{what}: {far:?} away from the renderer's");
            }
        }
        sp_render::forget_ndi(source);
    }

    /// A window of 64 x 36 showing words over a live input of its own (named `source`), cut in,
    /// with the slide's texture made; `None`, said, where the renderer paints every picture.
    fn with_a_live_input(source: &str) -> Option<(Output, wgpu::Device)> {
        let (mut output, device) = with_no_screens(source)?;
        if output.media_pass.is_none() || !output.fade_cache {
            println!("SKIPPED: {source}: the renderer paints every picture here");
            return None;
        }
        // On a busy computer that draws in software a drawing can take seconds, and rightly no slide
        // is kept then: its painting is given up after the usual wait, and an input that gave its
        // last picture over two seconds ago has stopped. So here the painter waits longer, and the
        // input gives a picture as a new one between the two drawings.
        output.painter.wait_at_most(Some(Duration::from_secs(60)));
        output.targets = vec![screen_that_refuses(&device, "Hall", [])];
        output.look = sp_model::Transition::of(sp_model::TransitionKind::Cut);
        output.frame.enabled = true;
        output.frame.ndi_media = Some(source.to_owned());
        output.frame.slide = Some(slide_saying("Morning light"));
        input_gives(source, 10);
        output.draw(true);
        sp_render::forget_ndi(source);
        input_gives(source, 10);
        output.draw_with(false, Which::Moving);
        assert_eq!(output.steady.len(), 1, "the slide is kept");
        Some((output, device))
    }

    fn input_gives(source: &str, shade: u8) {
        let rgba = [shade, 90, 255 - shade, 255].repeat(64 * 36);
        sp_render::show_ndi(source, sp_render::Picture::from_rgba(64, 36, rgba).expect("a picture"));
    }

    fn give_size(target: &mut Target, device: &wgpu::Device, (w, h): (u32, u32)) {
        (target.config.width, target.config.height) = (w, h);
        target.texture = target_texture(device, w, h);
    }

    /// Draws the input's next picture, which paints nothing, and holds every window's picture
    /// against the one the renderer paints. The windows' pictures.
    fn laid_as_painted(output: &mut Output, what: &str) -> Vec<Vec<u8>> {
        let pictures = |output: &Output| (0..output.targets.len()).map(|at| picture_in(output, at)).collect::<Vec<_>>();
        let paints = output.painter.paints();
        output.draw_with(false, Which::Moving);
        assert_eq!(output.painter.paints(), paints, "{what}: nothing is painted");
        let laid = pictures(output);
        let pass = output.media_pass.take();
        output.draw_with(false, Which::Moving);
        assert!(output.painter.paints() > paints, "{what}: painted without the pass");
        output.media_pass = pass;
        for (at, (laid, painted)) in laid.iter().zip(pictures(output)).enumerate() {
            assert_eq!(laid.len(), painted.len(), "{what}: window {at}");
            let far = laid.iter().zip(&painted).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(far.is_some_and(|far| far <= 3), "{what}: window {at} is {far:?} away from the renderer's");
        }
        laid
    }

    /// Draws the step a fade over a live input is at now, once with the sides it kept and once
    /// painted from its two slides: they look the same.
    fn step_as_painted(output: &mut Output, what: &str) {
        let paints = output.painter.paints();
        let at = |output: &Output| output.fading.map_or(1.0, |(began, look)| fade_amount(began, look.duration()));
        let began = at(output);
        output.step_fade();
        assert_eq!(output.painter.paints(), paints, "{what}: nothing is painted");
        let kept = picture_in(output, 0);
        let frame = output.frame.clone();
        let (id, w, h) = (output.targets[0].id, output.targets[0].wide(), output.targets[0].high());
        let fresh = output.scene_for(id, &frame, w, h);
        let fade = output.targets[0].fade.as_mut().expect("the fade");
        let mut over = fade.over.take().expect("over the input");
        let to = std::mem::replace(&mut fade.to, fresh);
        // (The slide before, over the picture the new one is over.)
        if over.from.is_split() {
            over.from.set_under(over.to.side.under().expect("the input's picture").clone());
            fade.from = over.from.scene().clone();
        }
        output.step_fade();
        assert!(output.painter.paints() > paints, "{what}: painted from the slides");
        // (The fade goes on between the two.)
        let moved = ((at(output) - began) * 255.0).ceil() as u8;
        let far = kept.iter().zip(&picture_in(output, 0)).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(
            far.is_some_and(|far| far <= moved.saturating_add(3)),
            "{what}: {far:?} away, {moved} of it the clock's"
        );
        let fade = output.targets[0].fade.as_mut().expect("the fade");
        (fade.over, fade.to) = (Some(over), to);
    }

    fn slow_dissolve() -> sp_model::Transition {
        sp_model::Transition { seconds: 10.0, ..sp_model::Transition::of(sp_model::TransitionKind::Dissolve) }
    }

    fn put_fade_at(output: &mut Output, seconds: f32) {
        let (_, look) = output.fading.expect("a fade is under way");
        output.fading = Some((Instant::now() - Duration::from_secs_f32(seconds), look));
    }

    /// A Dissolve that puts a live input on an empty screen, and one to the next slide over the
    /// same input: each side is painted once at most, the steps lay the input's newest picture
    /// and blend, and the picture looks as it does painted from the slides.
    #[test]
    fn a_dissolve_over_a_live_input_paints_each_side_once() {
        let source = "a_dissolve_over_a_live_input_paints_each_side_once";
        let Some((mut output, _)) = with_a_live_input(source) else { return };
        output.frame.ndi_media = None;
        output.frame.slide = None;
        output.draw(true);
        output.look = slow_dissolve();
        for (what, sides_whole) in [("from an empty screen", true), ("to the next slide", false)] {
            output.frame.ndi_media = Some(source.to_owned());
            output.frame.slide = Some(slide_saying(what));
            input_gives(source, 20);
            let paints = output.painter.paints();
            output.draw(true);
            assert!(output.painter.paints() <= paints + 2, "{what}: each side is painted once at most");
            let over = output.targets[0].fade.as_ref().and_then(|fade| fade.over.as_ref()).expect("over the input");
            assert_eq!(over.from.is_split(), !sides_whole, "{what}");
            for (seconds, shade) in [(1.0, 60), (4.0, 120), (5.0, 180), (8.0, 240)] {
                input_gives(source, shade);
                put_fade_at(&mut output, seconds);
                step_as_painted(&mut output, &format!("{what}, {seconds} s in"));
            }
            input_gives(source, 30);
            put_fade_at(&mut output, 10.0);
            let paints = output.painter.paints();
            fade_to_its_end(&mut output);
            assert_eq!(output.painter.paints(), paints, "{what}: nor is anything painted at its end");
            assert_eq!(output.steady.len(), 1, "{what}: the slide it went to is kept over the input");
            input_gives(source, 90);
            laid_as_painted(&mut output, what);
        }
        sp_render::forget_ndi(source);
    }

    /// An input whose first picture comes during the fade that shows it: from then on the fade
    /// goes on over it, and one that takes another shape has it painted from the slides again.
    #[test]
    fn a_live_input_that_comes_during_a_dissolve_is_laid_from_then_on() {
        let source = "a_live_input_that_comes_during_a_dissolve_is_laid_from_then_on";
        let Some((mut output, _)) = with_a_live_input(source) else { return };
        output.frame.ndi_media = None;
        output.draw(true);
        sp_render::forget_ndi(source);
        output.look = slow_dissolve();
        output.frame.ndi_media = Some(source.to_owned());
        output.draw(true);
        let over = |output: &Output| output.targets[0].fade.as_ref().expect("the fade").over.is_some();
        assert!(!over(&output), "it has no picture yet");
        input_gives(source, 60);
        put_fade_at(&mut output, 3.0);
        output.step_fade();
        assert!(over(&output), "its first picture");
        input_gives(source, 200);
        put_fade_at(&mut output, 5.0);
        step_as_painted(&mut output, "once it came");
        // (Fills the slide, and is cut at its edges: the pass can't lay it.)
        let square = sp_render::Picture::from_rgba(36, 36, vec![255; 36 * 36 * 4]).expect("a picture");
        sp_render::show_ndi(source, square);
        output.step_fade();
        assert!(!over(&output), "a picture that is cut");
        sp_render::forget_ndi(source);
    }

    /// A Dissolve to the next slide over a live input of its own, `seconds` in, with the input's
    /// newest picture of this shade shown.
    fn in_a_dissolve_over(source: &str, seconds: f32, shade: u8) -> Option<(Output, wgpu::Device)> {
        let (mut output, device) = with_a_live_input(source)?;
        output.look = slow_dissolve();
        output.frame.slide = Some(slide_saying("The next words"));
        output.draw(true);
        input_gives(source, shade);
        put_fade_at(&mut output, seconds);
        output.step_fade();
        assert!(fade_over(&output).is_some(), "over the input");
        Some((output, device))
    }

    fn fade_over(output: &Output) -> Option<&OverVideo> {
        output.targets[0].fade.as_ref().expect("the fade").over.as_ref()
    }

    /// Whether the first colour of these pixels, in a corner no words reach, is about this one.
    fn corner_is(pixels: &[u8], want: [u8; 3], far: u8) -> bool {
        let same = pixels.iter().zip(want).all(|(seen, want)| seen.abs_diff(want) <= far);
        if !same {
            println!("{:?} is not {want:?}", &pixels[..3]);
        }
        same
    }

    /// Everything cleared in mid-fade over a live input: the Clear fades from the input's newest
    /// picture, from textures, and nothing of the input is left at its end.
    #[test]
    fn a_clear_in_mid_fade_over_a_live_input_starts_from_its_newest_picture() {
        let source = "a_clear_in_mid_fade_over_a_live_input_starts_from_its_newest_picture";
        let Some((mut output, _)) = in_a_dissolve_over(source, 5.0, 200) else { return };
        (output.frame.ndi_media, output.frame.slide) = (None, None);
        output.draw(true);
        assert!(fade_over(&output).is_none());
        assert!(output.targets[0].fade.as_ref().is_some_and(|fade| fade.cache.is_some()), "from two textures");
        put_fade_at(&mut output, 0.0);
        output.step_fade();
        assert!(corner_is(&picture_in(&output, 0), [200, 90, 55], 6), "the newest picture");
        put_fade_at(&mut output, 10.0);
        fade_to_its_end(&mut output);
        let ended = picture_in(&output, 0);
        output.draw(false);
        let far = ended.iter().zip(&picture_in(&output, 0)).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(far.is_some_and(|far| far <= 3), "as drawn with no input at all, but {far:?}");
        assert!(!corner_is(&ended, [200, 90, 55], 20), "the input is gone");
        sp_render::forget_ndi(source);
    }

    /// Next again in mid-fade over a live input: the fade starts from the slide the first was
    /// going to, in its texture, and only the newest slide is painted.
    #[test]
    fn a_second_next_in_mid_fade_over_a_live_input_paints_one_slide() {
        let source = "a_second_next_in_mid_fade_over_a_live_input_paints_one_slide";
        let Some((mut output, _)) = in_a_dissolve_over(source, 5.0, 120) else { return };
        input_gives(source, 180);
        output.frame.slide = Some(slide_saying("And the last"));
        let paints = output.painter.paints();
        output.draw(true);
        assert!(output.painter.paints() <= paints + 1, "only the newest slide");
        assert!(fade_over(&output).is_some_and(|over| over.from.is_split()), "from the slide kept over the input");
        input_gives(source, 240);
        put_fade_at(&mut output, 4.0);
        step_as_painted(&mut output, "the second fade");
        sp_render::forget_ndi(source);
    }

    /// A live input lost in mid-fade: the fade goes on painted from its slides, and the one before
    /// keeps the input's last picture, not the one it had as the fade began.
    #[test]
    fn a_live_input_lost_in_mid_fade_leaves_its_last_picture_to_the_slide_before() {
        let source = "a_live_input_lost_in_mid_fade_leaves_its_last_picture_to_the_slide_before";
        let Some((mut output, _)) = in_a_dissolve_over(source, 3.0, 200) else { return };
        let last = fade_over(&output).expect("over the input").to.video.clone();
        sp_render::forget_ndi(source);
        let paints = output.painter.paints();
        output.step_fade();
        assert!(fade_over(&output).is_none() && output.painter.paints() > paints, "painted from the slides");
        let (from, to) = sides_of_the_fade(&output);
        assert!(sp_render::draws_picture(&from, &last), "the slide before keeps the last picture");
        assert!(!sp_render::draws_picture(&to, &last), "the new one has none");
    }

    /// Another AirPlay device let in during a fade, before the renderer has forgotten the one
    /// before: no step shows that one's picture any more, and nor does the fade after it.
    #[test]
    fn no_step_of_a_fade_shows_an_airplay_device_once_another_is_let_in() {
        let test = "no_step_of_a_fade_shows_an_airplay_device_once_another_is_let_in";
        let _turn = capture_frames::AIRPLAY_TEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some((mut output, _)) = with_a_live_input(test) else { return };
        sp_render::forget_ndi(test);
        capture_frames::next_device();
        sp_render::forget_mirror();
        output.frame.ndi_media = Some(sp_model::AIRPLAY_SOURCE.to_owned());
        output.frame.media_fit = sp_model::ImageFit::Stretch;
        airplay_picture_comes(235);
        output.take_video_picture();
        output.draw(true);
        output.draw_with(false, Which::Moving);
        output.look = slow_dissolve();
        output.frame.slide = Some(slide_saying("The next words"));
        output.draw(true);
        put_fade_at(&mut output, 5.0);
        output.step_fade();
        assert!(fade_over(&output).is_some_and(|over| over.from.is_split()), "over the device's picture");
        let shown = picture_in(&output, 0);
        assert!(shown[0] > 200, "its picture");
        capture_frames::next_device();
        output.step_fade();
        let between = picture_in(&output, 0);
        assert!(!corner_is(&between, [shown[0], shown[1], shown[2]], 40), "the device before");
        sp_render::forget_mirror();
        output.step_fade();
        assert!(fade_over(&output).is_none(), "its picture is gone");
        assert!(corner_is(&picture_in(&output, 0), [between[0], between[1], between[2]], 3), "nor afterwards");
    }

    /// A camera's pictures all go into one texture, and so are one picture to the fade: two slides
    /// over it fade with the camera moving under both; where the slide before was not kept over
    /// it, the camera would stand still in it, and the fade is painted from the slides.
    #[test]
    fn a_dissolve_over_a_camera_moves_under_both_slides() {
        let test = "a_dissolve_over_a_camera_moves_under_both_slides";
        let Some((mut output, device)) = with_a_live_input(test) else { return };
        sp_render::forget_ndi(test);
        let source = sp_model::capture_source("usb", "Camera", test);
        let moving = output.painter.moving_picture(&device, 64, 36, sp_render::PixelOrder::Rgba).expect("a picture");
        let gives = |output: &mut Output, shade: u8| {
            let rows = [shade, 90, 255 - shade, 255].repeat(64 * 36);
            let queue = output.queue.clone();
            assert!(output.painter.show_rows(&queue, &moving, &rows, 64 * 4));
            sp_render::note_input_picture(&source, None);
        };
        output.frame.ndi_media = Some(source.clone());
        let drawn = CaptureDrawn { picture: Some(moving.picture()), ..CaptureDrawn::default() };
        output.capture_pictures.insert(source.clone(), drawn);
        gives(&mut output, 20);
        output.draw(true);
        output.draw_with(false, Which::Moving);
        assert_eq!(output.steady.len(), 1, "the slide is kept over the camera");
        output.look = slow_dissolve();
        output.frame.slide = Some(slide_saying("The next words"));
        output.draw(true);
        assert!(fade_over(&output).is_some_and(|over| over.from.is_split()));
        for (seconds, shade) in [(2.0, 120), (6.0, 240)] {
            gives(&mut output, shade);
            put_fade_at(&mut output, seconds);
            step_as_painted(&mut output, &format!("{seconds} s in"));
        }
        put_fade_at(&mut output, 10.0);
        fade_to_its_end(&mut output);
        output.steady.clear();
        output.frame.slide = Some(slide_saying("And the last"));
        output.draw(true);
        assert!(fade_over(&output).is_none(), "the slide before was not kept");
        sp_render::forget_ndi(&source);
    }

    /// The same fade in a picture for NDI that is no window's: its steps lay the input's newest
    /// picture, and it goes on painted from the slides once the input is lost.
    #[test]
    fn a_dissolve_to_a_live_input_goes_out_over_ndi_without_the_renderer() {
        let source = "a_dissolve_to_a_live_input_goes_out_over_ndi_without_the_renderer";
        let Some((mut output, device)) = with_a_live_input(source) else { return };
        output.look = slow_dissolve();
        let (of, frame, empty) = (output.targets[0].id, output.frame.clone(), vello::Scene::new());
        let (w, h) = output.ndi_size(of);
        input_gives(source, 20);
        let before = Before { scene: &empty, painted: None };
        let over = output.sides_over_video(For::Ndi(of), of, &frame, None, before, (w, h)).expect("over the input");
        let to = over.to.side.scene().clone();
        let fade = Fade { from: empty, to, cache: None, over: Some(over), leaves: None, waits_for_video: false };
        output.ndi_fades.push(NdiFade { of, fade, built: output.video_moves, to_come: false });
        output.fading = Some((Instant::now(), output.look));
        let target = target_texture(&device, w, h);
        let paints = output.painter.paints();
        for (seconds, shade, want) in [(5.0, 200, [100, 45, 28]), (10.0, 240, [240, 90, 15])] {
            input_gives(source, shade);
            assert!(output.take_video_picture(), "a new picture");
            put_fade_at(&mut output, seconds);
            output.paint_ndi_fade(0, &frame, &target).expect("a step");
            let pixels = read_pixels(&device, &output.queue, &target).expect("read back");
            assert!(corner_is(&pixels, want, 8), "{seconds} s in");
        }
        assert_eq!(output.painter.paints(), paints, "nothing is painted");
        sp_render::forget_ndi(source);
        assert!(output.take_video_picture(), "it is lost");
        put_fade_at(&mut output, 5.0);
        output.paint_ndi_fade(0, &frame, &target).expect("a step");
        assert!(output.ndi_fades[0].fade.over.is_none() && output.painter.paints() > paints, "from the slides");
    }

    /// Kinds that move or cut a picture are painted from the slides over a live input, as before.
    #[test]
    fn a_push_over_a_live_input_is_painted_from_the_slides() {
        let source = "a_push_over_a_live_input_is_painted_from_the_slides";
        let Some((mut output, _)) = with_a_live_input(source) else { return };
        output.look = sp_model::Transition { kind: sp_model::TransitionKind::Push, ..slow_dissolve() };
        output.frame.slide = Some(slide_saying("The next words"));
        output.draw(true);
        assert!(output.targets[0].fade.as_ref().is_some_and(|fade| fade.over.is_none()));
        sp_render::forget_ndi(source);
    }

    /// A live input that stops stays whole for `NDI_HOLD`, fades out and is gone, painted by the
    /// renderer from the fade on; once it gives pictures again they are laid as before.
    #[test]
    fn a_live_input_that_stops_fades_out_and_is_laid_again_once_it_is_back() {
        let source = "a_live_input_that_stops_fades_out_and_is_laid_again_once_it_is_back";
        let Some((mut output, _)) = with_a_live_input(source) else { return };
        let (hold, fade) = (sp_render::NDI_HOLD, sp_render::NDI_FADE);
        let sleep_until = |at: Instant| std::thread::sleep(at.saturating_duration_since(Instant::now()));
        let draw = |output: &mut Output| {
            let paints = output.painter.paints();
            output.draw_with(false, Which::Moving);
            output.painter.paints() > paints
        };
        input_gives(source, 200);
        let last = Instant::now();
        let whole = laid_as_painted(&mut output, "its last picture").remove(0);
        sleep_until(last + hold / 2);
        let painted = draw(&mut output);
        // (On a computer that was held up here for as long as that, it may be fading by now.)
        if last.elapsed() < hold {
            assert!(!painted, "quiet for a moment: still laid");
            assert_eq!(picture_in(&output, 0), whole, "and whole");
        }
        sleep_until(last + hold + fade / 2);
        assert!(draw(&mut output), "the renderer fades it");
        sleep_until(last + hold + fade + Duration::from_millis(100));
        assert!(draw(&mut output), "gone: the slide is painted without it");
        let gone = picture_in(&output, 0);
        output.frame.ndi_media = None;
        output.draw(false);
        let far = gone.iter().zip(&picture_in(&output, 0)).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(far.is_some_and(|far| far <= 3), "as with no input at all, but {far:?}");
        output.frame.ndi_media = Some(source.to_owned());
        output.draw(false);
        // Back: it fades in by the renderer, and is then laid.
        input_gives(source, 60);
        let back = Instant::now();
        let painted = draw(&mut output);
        if back.elapsed() < fade {
            assert!(painted, "it fades in");
        }
        sleep_until(back + fade + Duration::from_millis(50));
        input_gives(source, 120);
        output.draw_with(false, Which::Moving);
        laid_as_painted(&mut output, "back");
        sp_render::forget_ndi(source);
    }

    /// The media cleared while a live input gives pictures: its picture is off at once and not
    /// kept for the pass, and it is laid again when it is shown again.
    #[test]
    fn a_live_input_cleared_while_it_gives_pictures_is_gone_and_let_go() {
        let source = "a_live_input_cleared_while_it_gives_pictures_is_gone_and_let_go";
        let Some((mut output, _)) = with_a_live_input(source) else { return };
        input_gives(source, 200);
        let shown = laid_as_painted(&mut output, "shown").remove(0);
        assert_eq!(shown[..3], [200, 90, 55], "the input's corner");
        output.frame.ndi_media = None;
        output.draw(true);
        assert!(output.steady.is_empty(), "no slide is kept over it");
        assert_ne!(picture_in(&output, 0)[..3], shown[..3], "off the screen");
        // Pictures go on coming: none of them is drawn.
        input_gives(source, 90);
        output.draw_with(false, Which::Moving);
        assert_ne!(picture_in(&output, 0)[..3], [90, 90, 165]);
        // Shown again and cleared with the very same picture: it had been let go, and is sent anew.
        let uploads = |output: &Output| output.media_pass.as_ref().expect("the pass").uploads();
        for _ in 0..2 {
            let before = uploads(&output);
            output.frame.ndi_media = Some(source.to_owned());
            output.draw(true);
            output.draw_with(false, Which::Moving);
            assert_eq!(uploads(&output), before + 1, "sent once");
            laid_as_painted(&mut output, "shown again");
            assert_eq!(uploads(&output), before + 1, "the same picture is not sent twice");
            output.frame.ndi_media = None;
            output.draw(true);
        }
        sp_render::forget_ndi(source);
    }

    /// A message with the time in it over a live input: the drawing for a new second is one of
    /// every screen, and the pictures after it are laid with the time as it is then.
    #[test]
    fn a_message_with_the_time_changes_over_a_laid_live_input() {
        let source = "a_message_with_the_time_changes_over_a_laid_live_input";
        let Some((mut output, device)) = with_a_live_input(source) else { return };
        give_size(&mut output.targets[0], &device, (320, 180));
        // Not across a minute, which would be another time on the two pictures compared.
        let into = second_now() % 60;
        if into >= 45 {
            std::thread::sleep(Duration::from_secs(61 - into));
        }
        // (Twice: the first after that long fades in.)
        input_gives(source, 200);
        input_gives(source, 200);
        output.frame.slide = None;
        output.overlay.message = Some(("{Clock}".to_owned(), crate::messages::Look::Centre));
        assert_eq!(video_drawing(true, true, output.audience_ticks()), Which::All, "each second");
        let mut seen: Vec<Vec<u8>> = Vec::new();
        // (The time with a word before it stands for another time: a real one is a minute away,
        // and on a 12-hour and a 24-hour clock it reads the same from 10:00 to 12:59.)
        for text in ["{Clock}", "now {Clock}"] {
            output.overlay.message = Some((text.to_owned(), crate::messages::Look::Centre));
            output.draw(false);
            input_gives(source, 200);
            output.draw_with(false, Which::Moving);
            seen.extend(laid_as_painted(&mut output, "the time"));
        }
        assert_ne!(seen[0], seen[1], "the new time is shown");
        output.overlay.message = None;
        output.draw(false);
        output.draw_with(false, Which::Moving);
        assert_ne!(laid_as_painted(&mut output, "the message is gone").remove(0), seen[1]);
        sp_render::forget_ndi(source);
    }

    /// A prop put on over a live input, and a live value in it that changes: each is in the
    /// pictures laid after it, the value without a drawing of every screen.
    #[test]
    fn a_prop_and_its_live_value_change_over_a_laid_live_input() {
        let source = "a_prop_and_its_live_value_change_over_a_laid_live_input";
        let Some((mut output, device)) = with_a_live_input(source) else { return };
        give_size(&mut output.targets[0], &device, (320, 180));
        output.frame.slide = None;
        output.draw(false);
        input_gives(source, 10);
        output.draw_with(false, Which::Moving);
        let bare = laid_as_painted(&mut output, "no prop").remove(0);
        output.overlay.live_values = crate::live_values::tests::showing("score", "45");
        output.overlay.props = vec![Slide::new(vec![linked(sp_model::TextLink::Fields, "{score}")])];
        output.draw(false);
        input_gives(source, 10);
        output.draw_with(false, Which::Moving);
        let before = laid_as_painted(&mut output, "a prop").remove(0);
        assert_ne!(bare, before, "the prop is on");
        output.next_live_values = Some(crate::live_values::tests::showing("score", "72"));
        output.live_values_after = None;
        assert!(output.draw_live_value_changes(), "the value is drawn");
        input_gives(source, 10);
        output.draw_with(false, Which::Moving);
        let after = laid_as_painted(&mut output, "another value").remove(0);
        assert_ne!(before, after, "the new value is shown");
        sp_render::forget_ndi(source);
    }

    /// A window made another size while a live input is laid in it: the slide is kept anew at that
    /// size, beside bars too, and none of the old size is laid.
    #[test]
    fn a_window_of_another_size_has_its_live_input_laid_at_that_size() {
        let source = "a_window_of_another_size_has_its_live_input_laid_at_that_size";
        let Some((mut output, device)) = with_a_live_input(source) else { return };
        for size in [(128, 72), (96, 36), (64, 60), (64, 36)] {
            give_size(&mut output.targets[0], &device, size);
            input_gives(source, 200);
            output.draw_with(false, Which::Moving);
            laid_as_painted(&mut output, &format!("{size:?}"));
        }
        // Between two pixels the renderer paints it.
        give_size(&mut output.targets[0], &device, (90, 50));
        let paints = output.painter.paints();
        output.draw_with(false, Which::Moving);
        assert!(output.painter.paints() > paints);
        sp_render::forget_ndi(source);
    }

    /// Two windows of different sizes show one live input: each of its pictures is sent to the
    /// GPU once for both.
    #[test]
    fn two_windows_of_different_sizes_share_one_upload_of_a_live_input() {
        let source = "two_windows_of_different_sizes_share_one_upload_of_a_live_input";
        let Some((mut output, device)) = with_a_live_input(source) else { return };
        let mut second = screen_that_refuses(&device, "Lobby", []);
        give_size(&mut second, &device, (128, 72));
        output.targets.push(second);
        output.draw(true);
        output.draw_with(false, Which::Moving);
        assert_eq!(output.steady.len(), 2, "a slide is kept for each");
        let uploads = |output: &Output| output.media_pass.as_ref().expect("the pass").uploads();
        for shade in [60, 120, 240] {
            let before = uploads(&output);
            input_gives(source, shade);
            laid_as_painted(&mut output, &format!("shade {shade}"));
            assert_eq!(uploads(&output), before + 1, "one upload for both windows");
        }
        sp_render::forget_ndi(source);
    }

    /// Where the graphics refuse the blend, the renderer paints a live input's pictures with their
    /// words, and a fade to the next slide over them, to its end.
    #[test]
    fn without_the_blend_a_live_input_and_its_words_are_painted() {
        let source = "without_the_blend_a_live_input_and_its_words_are_painted";
        let Some((mut output, _)) = with_a_live_input(source) else { return };
        input_gives(source, 200);
        let laid = laid_as_painted(&mut output, "with the blend").remove(0);
        // (As `Output::new` leaves them.)
        (output.blend, output.media_pass, output.fade_cache) = (None, None, false);
        input_gives(source, 200);
        let paints = output.painter.paints();
        output.draw_with(false, Which::Moving);
        assert!(output.painter.paints() > paints, "painted");
        let far = laid.iter().zip(&picture_in(&output, 0)).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(far.is_some_and(|far| far <= 3), "the words are there: {far:?}");
        output.look = sp_model::Transition { seconds: 0.1, ..sp_model::Transition::default() };
        output.frame.slide = Some(slide_saying("Evening"));
        output.draw(true);
        assert!(output.fading.is_some(), "a fade");
        fade_to_its_end(&mut output);
        assert!(output.targets[0].up_to_date(), "each step was painted");
        assert_ne!(picture_in(&output, 0), laid, "the new words");
        sp_render::forget_ndi(source);
    }

    /// Scrolls the words of the main slide's boxes in every template.
    fn scrolling_theme(theme: &Theme) -> Arc<Theme> {
        let mut theme = theme.clone();
        for style in theme.templates.iter_mut().flat_map(|template| &mut template.boxes) {
            style.scroll = sp_model::Scroll::Left;
        }
        Arc::new(theme)
    }

    /// Words that scroll over a live input move with each refresh wherever they are: no slide is
    /// kept over it.
    fn scrolls_over_a_live_input(source: &str, put_on: impl FnOnce(&mut Output)) {
        let Some((mut output, _)) = with_a_live_input(source) else { return };
        assert!(!output.scrolling(), "nothing scrolls yet");
        put_on(&mut output);
        assert!(output.scrolling());
        output.draw(false);
        for shade in [60, 120] {
            input_gives(source, shade);
            let paints = output.painter.paints();
            output.draw_video();
            assert!(output.painter.paints() > paints, "painted as it scrolls");
            assert!(output.steady.is_empty(), "no slide is kept");
        }
        output.overlay.test_pattern = Some(crate::props::TestPattern::Grid);
        assert!(!output.scrolling(), "a test picture is all there is");
        sp_render::forget_ndi(source);
    }

    #[test]
    fn an_announcement_that_scrolls_over_a_live_input_moves() {
        scrolls_over_a_live_input("an_announcement_that_scrolls_over_a_live_input_moves", |output| {
            let theme = scrolling_theme(&output.frame.theme);
            let slide = Arc::new(Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), "Welcome")]));
            output.announcement = Some(Announcement { slide, theme, video: None, on_slide_screens: true });
            assert!(output.scrolling());
            // Left out of the screens that show slides, it is on none here.
            if let Some(shown) = &mut output.announcement {
                shown.on_slide_screens = false;
            }
            assert!(!output.scrolling());
            if let Some(shown) = &mut output.announcement {
                shown.on_slide_screens = true;
            }
        });
    }

    #[test]
    fn a_layouts_own_box_that_scrolls_over_a_live_input_moves() {
        scrolls_over_a_live_input("a_layouts_own_box_that_scrolls_over_a_live_input_moves", |output| {
            let mut ticker = sp_model::Object::text(sp_model::Role::primary(), "Welcome");
            ticker.role = None;
            ticker.text_style_mut().expect("a text").scroll = Some(sp_model::Scroll::Left);
            let mut theme = (*output.frame.theme).clone();
            for template in &mut theme.templates {
                template.objects.push(ticker.clone());
            }
            let slide = Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), "Morning light")]);
            output.frame.slide = Some(Arc::new(slide));
            output.frame.theme = Arc::new(theme);
        });
    }

    #[test]
    fn a_screens_own_theme_that_scrolls_over_a_live_input_moves() {
        scrolls_over_a_live_input("a_screens_own_theme_that_scrolls_over_a_live_input_moves", |output| {
            let slide = Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), "Morning light")]);
            output.frame.slide = Some(Arc::new(slide));
            assert!(!output.scrolling(), "not in the main theme");
            output.themes = vec![(output.targets[0].id, scrolling_theme(&output.frame.theme))];
        });
    }

    /// Where a live input's picture is not all there is behind a slide that stands still, or the
    /// screen is no ordinary one, it is drawn whole, as before.
    #[test]
    fn a_live_inputs_picture_is_drawn_whole_where_it_is_not_alone_behind_a_still_slide() {
        use crate::screens::{Alpha, Look};
        let test = "a_live_inputs_picture_is_drawn_whole_where_it_is_not_alone_behind_a_still_slide";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        if output.media_pass.is_none() || !output.fade_cache {
            println!("SKIPPED: {test}: the renderer paints every picture here");
            return;
        }
        output.targets = vec![screen_that_refuses(&device, "Hall", [])];
        let id = output.targets[0].id;
        let source = "a live input that is not alone";
        let picture = |w: u32, h: u32| {
            let rgba = vec![255; (w * h * 4) as usize];
            sp_render::show_ndi(source, sp_render::Picture::from_rgba(w, h, rgba).expect("a picture"));
        };
        let on = Frame { enabled: true, ndi_media: Some(source.to_owned()), ..output.frame.clone() };
        let kept = |output: &mut Output, frame: &Frame| {
            output.steady.clear();
            output.steady_input(id, frame, 64, 36).is_some()
        };
        picture(64, 36);
        assert!(kept(&mut output, &on), "alone");
        assert!(!kept(&mut output, &Frame { enabled: false, ..on.clone() }), "the screens are off");
        assert!(!kept(&mut output, &Frame { ndi: vec![source.to_owned()], ..on.clone() }), "a box shows one too");
        assert!(!kept(&mut output, &Frame { ndi_media: None, ..on.clone() }), "nothing plays");
        let look = Look::default();
        for (what, look, may) in [
            ("covered edges", Look { mask: [40.0; 4], ..look }, true),
            ("a colour of its own", Look { color: sp_model::Rgba::rgb(9, 9, 9), ..look }, true),
            ("see-through", Look { see_through: Some(Alpha::Premultiplied), ..look }, false),
            ("no media layer", Look { media: false, ..look }, false),
            ("a key", Look { key_of: Some(Uuid::new_v4()), ..look }, false),
        ] {
            output.looks = vec![(id, look)];
            assert_eq!(kept(&mut output, &on), may, "{what}");
        }
        output.looks.clear();
        output.dark = vec![id];
        assert!(!kept(&mut output, &on), "a dark screen");
        output.dark.clear();
        output.stage = vec![(id, output.frame.theme.clone())];
        assert!(!kept(&mut output, &on), "a stage screen");
        output.stage.clear();
        output.fading = Some((Instant::now(), sp_model::Transition::default()));
        assert!(!kept(&mut output, &on), "a fade is under way");
        output.fading = None;
        // A picture of another shape hangs over the slide where it fills it, and is cut there.
        picture(48, 36);
        assert!(!kept(&mut output, &on), "cut at the slide's edges");
        assert!(kept(&mut output, &Frame { media_fit: sp_model::ImageFit::Fit, ..on.clone() }), "shown whole");
        assert!(kept(&mut output, &Frame { media_fit: sp_model::ImageFit::Stretch, ..on.clone() }), "stretched");
        // And with the pass switched off, never.
        output.media_pass = None;
        assert!(!kept(&mut output, &Frame { media_fit: sp_model::ImageFit::Fit, ..on.clone() }));
        sp_render::forget_ndi(source);
    }

    /// Two paragraphs that come one after the other by themselves, a second each.
    fn slide_built_by_paragraph() -> Arc<Slide> {
        let mut text = sp_model::Object::text(sp_model::Role::primary(), "Morning light\nEvening light");
        let build = sp_model::Build::of(sp_model::BuildEffect::Dissolve);
        text.build_in = Some(sp_model::Build { seconds: 1.0, by_paragraph: true, ..build });
        Arc::new(Slide::new(vec![text]))
    }

    /// The defect: a build that ended just after a drawing was no longer moving at the next look, so
    /// nothing drew its last paragraph.
    #[test]
    fn a_build_that_ends_between_two_drawings_is_drawn_to_its_end() {
        let test = "a_build_that_ends_between_two_drawings_is_drawn_to_its_end";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        output.targets = vec![screen_that_refuses(&device, "Builds", [])];
        output.look = sp_model::Transition::of(sp_model::TransitionKind::Cut);
        output.frame.enabled = true;
        output.frame.slide = Some(slide_built_by_paragraph());
        output.slide_on = Instant::now();
        output.draw(true);
        assert!(output.building(), "the second paragraph is to come");
        // As if its second had begun since.
        output.slide_on = Instant::now().checked_sub(Duration::from_secs(10)).expect("a moment ago");
        assert!(!output.build_moves() && output.building(), "its last step is still to be drawn");
        output.draw(false);
        assert!(!output.building(), "and is drawn once, not for ever");
    }

    /// The same over a playing video, for an NDI source that doesn't show the video: the video's next
    /// pictures leave it out, so nothing else would bring its last paragraph.
    #[test]
    fn a_build_that_ends_over_a_video_is_drawn_to_its_end_where_the_video_is_not_shown() {
        let test = "a_build_that_ends_over_a_video_is_drawn_to_its_end_where_the_video_is_not_shown";
        let Some((mut output, _)) = film_on_ndi(test) else { return };
        let lower = add_watched_source(&mut output, "Lower thirds");
        output.looks = vec![(lower, crate::screens::Look { media: false, ..Default::default() })];
        output.frame.slide = Some(slide_built_by_paragraph());
        output.slide_on = Instant::now();
        output.draw(true);
        let first = ndi_picture(&output, lower);
        come_back(&mut output);
        output.slide_on = Instant::now().checked_sub(Duration::from_secs(10)).expect("a moment ago");
        film_picture(&mut output, 120);
        output.draw_video();
        let came = ndi_picture(&output, lower);
        assert!(came.is_some() && !alike(&came, &first), "the second paragraph has come");
        assert!(alike(&came, &drawn_whole(&mut output, lower)));
    }

    /// A picture read while a fade runs: a screen that doesn't fade is drawn with it afterwards.
    #[test]
    fn a_picture_read_in_a_fade_has_the_screens_that_do_not_fade_drawn_after_it() {
        let test = "a_picture_read_in_a_fade_has_the_screens_that_do_not_fade_drawn_after_it";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        output.targets = vec![screen_that_refuses(&device, "Cuts", []), screen_that_refuses(&device, "Fades", [])];
        output.targets[1].shown = Some(vello::Scene::new());
        output.look = sp_model::Transition { seconds: 0.1, ..sp_model::Transition::default() };
        output.draw(true);
        output.picture_read();
        assert!(output.fading.is_some(), "the fade isn't cut short");
        fade_to_its_end(&mut output);
        assert!(output.targets[0].debt.owes(), "drawn before the picture was read");
        assert!(!output.targets[1].debt.owes(), "its last step has the picture");
        assert_eq!(pay(&mut output, Duration::from_secs(5)), 1);
    }

    /// A window whose next picture is late, and which the system then gives none: what its
    /// thread says has the window looked at again, and it is tried until it shows its picture.
    #[test]
    fn a_late_picture_the_system_gives_up_on_is_tried_again() {
        let Some((mut output, device)) = with_no_screens("a_late_picture_the_system_gives_up_on") else { return };
        output.targets = vec![screen_that_refuses(&device, "Late", [Why::Late, Why::NoPicture])];
        output.draw(true);
        assert!(output.targets[0].shown.is_some(), "it is painted");
        assert!(!output.targets[0].up_to_date() && !output.draw_again_if_due(), "it waits for its window's thread");
        // `OutputMsg::NextPictureCame`, with nothing in it.
        output.show_windows_again();
        assert!(output.targets[0].debt.again_at().is_some());
        assert_eq!(pay(&mut output, Duration::from_secs(5)), 1);
        assert!(output.targets[0].up_to_date());
        // The late picture comes after all: shown, with nothing painted.
        output.targets[0].onto = Onto::Aid([Handed::Not(Why::Late)].into());
        output.draw(true);
        output.show_windows_again();
        assert!(output.targets[0].up_to_date());
    }

    /// The same window, never given a picture again: the operator is told, and it is tried now
    /// and then, not for ever at the pace of the first tries.
    #[test]
    fn a_window_never_given_a_picture_is_told_of() {
        let Some((mut output, device)) = with_no_screens("a_window_never_given_a_picture_is_told_of") else { return };
        let never = (0..100).map(|at| if at % 2 == 0 { Why::Late } else { Why::NoPicture });
        output.targets = vec![screen_that_refuses(&device, "Never", never)];
        output.draw(true);
        let began = Instant::now();
        while output.targets[0].debt.told().is_none() {
            if output.targets[0].debt.again_at().is_none() {
                output.show_windows_again();
            }
            output.draw_again_if_due();
            assert!(began.elapsed() < Duration::from_secs(20), "the operator is told");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(output.targets[0].debt.told(), Some(Undrawn::NotInTime));
        let again = output.targets[0].debt.again_at().expect("tried now and then");
        assert!(again > Instant::now() + Duration::from_secs(4));
    }

    /// A window refused each time its X is to be shown: after the X's own tries it isn't left
    /// behind, but is tried now and then with the picture the window owes.
    #[test]
    fn an_x_refused_all_its_tries_is_tried_now_and_then() {
        let Some((mut output, device)) = with_no_screens("an_x_refused_all_its_tries") else { return };
        output.targets = vec![screen_that_refuses(&device, "Refuses", [])];
        output.draw(true);
        assert!(output.targets[0].up_to_date());
        output.targets[0].onto = Onto::Aid(vec![Handed::Not(Why::NoPicture); 100_000].into());
        output.targets[0].close = Some(crate::close_button::Drawn { strength: 1.0, lit: false, scale: 1.0 });
        let began = Instant::now();
        output.show_windows_again();
        while output.targets[0].debt.told().is_none() {
            // As the thread does (`serve`).
            if output.close_again_at.is_some_and(|at| at <= Instant::now()) {
                output.show_windows_again();
            }
            output.draw_again_if_due();
            assert!(began.elapsed() < Duration::from_secs(20), "its quick tries end");
            std::thread::sleep(Duration::from_millis(2));
        }
        let target = &output.targets[0];
        assert_eq!((target.close_tries, target.close_shown), (CLOSE_TRIES, None));
        assert!(target.debt.again_at().is_some_and(|at| at <= Instant::now() + GIVEN_UP_AGAIN_AFTER));
        // By then the window is given its pictures again.
        output.targets[0].onto = Onto::Aid(Default::default());
        output.pay_debts(Instant::now() + GIVEN_UP_AGAIN_AFTER);
        let target = &output.targets[0];
        assert!(target.up_to_date() && target.close_shown.is_some() && target.close_shown == target.close);
    }

    /// Two windows never given a picture: looked at again and again, as the other's tries and late
    /// pictures have them be, each is tried at its own pace, and told of after its own tries.
    #[test]
    fn two_windows_never_given_a_picture_are_each_tried_at_their_own_pace() {
        let test = "two_windows_never_given_a_picture_are_each_tried_at_their_own_pace";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        const MANY: usize = 100_000;
        output.targets =
            ["One", "Two"].map(|name| screen_that_refuses(&device, name, vec![Why::NoPicture; MANY])).into();
        let began = Instant::now();
        output.draw(true);
        let told = |output: &Output| output.targets.iter().all(|target| target.debt.told().is_some());
        while !told(&output) {
            output.show_windows_again();
            for index in 0..2 {
                // (The first is the drawing's own.)
                let tried = u32::try_from(MANY - refusals_left(&output, index)).expect("a few");
                let time_for = 1 + (began.elapsed().as_millis() / debt::DRAW_AGAIN_AFTER.as_millis()) as u32;
                assert!(tried <= time_for, "{index} was tried {tried} times, with time for {time_for}");
            }
            assert!(began.elapsed() < Duration::from_secs(20), "the operator is told");
            std::thread::sleep(Duration::from_millis(2));
        }
        for target in &output.targets {
            assert_eq!(target.debt.told(), Some(Undrawn::NotInTime));
            let again = target.debt.again_at().expect("tried now and then");
            assert!(again > Instant::now() + Duration::from_secs(4));
        }
    }

    /// A covered window owes nothing. Uncovered while another screen fades, and not given its
    /// picture then, it is drawn once the fade has ended.
    #[test]
    fn a_window_uncovered_in_a_fade_is_shown_its_picture_after_it() {
        let test = "a_window_uncovered_in_a_fade_is_shown_its_picture_after_it";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        output.targets = vec![screen_that_refuses(&device, "Covered", []), screen_that_refuses(&device, "Fades", [])];
        output.targets[0].onto = Onto::Aid([Handed::Covered, Handed::Not(Why::NoPicture)].into());
        output.targets[1].shown = Some(vello::Scene::new());
        output.look = sp_model::Transition { seconds: 1.0, ..sp_model::Transition::default() };
        output.draw(true);
        assert!(output.fading.is_some() && !output.targets[0].debt.owes(), "covered, it owes nothing");
        output.uncovered();
        assert_eq!(refusals_left(&output, 0), 0, "it was shown again at once");
        assert!(output.fading.is_some() && output.targets[0].debt.owes());
        fade_to_its_end(&mut output);
        assert_eq!(pay(&mut output, Duration::from_secs(5)), 1);
        assert!(output.targets[0].up_to_date());
    }

    /// After a picture the GPU was too slow with, the screens drawn next in that drawing aren't
    /// asked for and owe theirs.
    #[test]
    fn the_screens_after_one_the_gpu_was_slow_with_owe_their_pictures() {
        let test = "the_screens_after_one_the_gpu_was_slow_with_owe_their_pictures";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        output.targets = vec![screen_that_refuses(&device, "One", []), screen_that_refuses(&device, "Two", [])];
        output.round.slow = true;
        let mut scene = vello::Scene::new();
        let (whole, plain) = (vello::kurbo::Rect::new(0.0, 0.0, 64.0, 36.0), vello::kurbo::Affine::IDENTITY);
        scene.fill(vello::peniko::Fill::NonZero, plain, vello::peniko::Color::WHITE, None, &whole);
        for index in 0..2 {
            assert_eq!(output.present(index, &scene, Pace::Whole), Err(Why::Slow));
            assert!(output.targets[index].debt.unpainted());
        }
        assert_eq!(pay(&mut output, Duration::from_secs(5)), 1, "both in one drawing");
        assert!(output.targets.iter().all(Target::up_to_date));
    }

    /// Whether anything but black is in the picture of the screen at `index`.
    fn lit(output: &Output, index: usize) -> bool {
        let pixels = read_pixels(&output.device, &output.queue, &output.targets[index].texture).expect("read back");
        pixels.chunks(4).any(|pixel| pixel != [0, 0, 0, 255])
    }

    /// One screen with a slide on it, whose painter from now on fails with every picture.
    fn failing_after_a_slide(test: &str, fade: f32) -> Option<Output> {
        let (mut output, device) = with_no_screens(test)?;
        output.targets = vec![screen_that_refuses(&device, "Hall", [])];
        output.look = sp_model::Transition { seconds: fade, ..sp_model::Transition::default() };
        output.frame = frame_with(&slide_saying("Grace"));
        output.draw(true);
        assert!(lit(&output, 0) && !output.targets[0].debt.owes());
        fails_from_now_on(&mut output, test).then_some(output)
    }

    /// Has the painter fail with every picture it asks the GPU for. False where the early stages
    /// run on the processor: the painter has no such aid there.
    fn fails_from_now_on(output: &mut Output, test: &str) -> bool {
        if sp_render::early_stages_on_processor(&output.device.adapter_info()) {
            println!("SKIPPED: {test}: the painter can't be made to fail on these graphics");
            return false;
        }
        output.painter.drop_pictures(u32::MAX);
        true
    }

    /// The renderer fails after a slide is up, and everything is cleared: the slide stayed on the
    /// audience's screen. It is black in that very drawing, or as the fade to nothing ends.
    #[test]
    fn a_cleared_screen_is_black_though_the_renderer_fails() {
        let test = "a_cleared_screen_is_black_though_the_renderer_fails";
        for fade in [0.0, 0.05] {
            let Some(mut output) = failing_after_a_slide(test, fade) else { return };
            output.frame.slide = None;
            output.draw(true);
            fade_to_its_end(&mut output);
            // (Another screen's picture the GPU was slow with doesn't hold it up either.)
            output.round.slow = true;
            assert_eq!(output.present(0, &black(64, 36), Pace::Whole), Ok(()));
            assert!(!lit(&output, 0) && !output.targets[0].debt.owes());
        }
    }

    /// The graphics drop the clear as they dropped the picture before it, and nobody hears of it:
    /// the slide stayed on the screen for good. It is cleared again a moment later.
    #[test]
    fn a_clear_dropped_with_the_picture_before_it_is_made_again() {
        let test = "a_clear_dropped_with_the_picture_before_it_is_made_again";
        let Some(mut output) = failing_after_a_slide(test, 0.0) else { return };
        output.frame = frame_with(&slide_saying("Mercy"));
        output.draw(true);
        assert!(output.targets[0].debt.owes(), "dropped");
        // The clear goes to a texture that is then taken away: this one still has the slide.
        let fresh = target_texture(&output.device, 64, 36);
        let kept = std::mem::replace(&mut output.targets[0].texture, fresh);
        output.frame.slide = None;
        output.draw(true);
        output.targets[0].texture = kept;
        assert!(lit(&output, 0) && !output.targets[0].debt.owes());
        let due = output.debt_due_at().expect("it is cleared again");
        output.pay_debts(due);
        assert!(!lit(&output, 0));
        output.pay_debts(Instant::now() + 2 * GIVEN_UP_AGAIN_AFTER);
        assert_eq!(output.debt_due_at(), None, "then it rests");
    }

    /// A slide owed is another thing: the last picture stays, and it is shown when it can be.
    #[test]
    fn a_slide_the_renderer_failed_with_is_owed_and_shown_when_it_can_be() {
        let test = "a_slide_the_renderer_failed_with_is_owed_and_shown_when_it_can_be";
        let Some(mut output) = failing_after_a_slide(test, 0.0) else { return };
        let now = Instant::now();
        output.frame = frame_with(&slide_saying("Mercy"));
        let picture = |output: &Output| read_pixels(&output.device, &output.queue, &output.targets[0].texture);
        let before = picture(&output).expect("read back");
        output.draw(true);
        assert!(output.targets[0].debt.owes() && picture(&output).expect("read back") == before);
        // As when the renderer fails for a reason of its own.
        output.targets[0].debt = Debt::default();
        output.targets[0].debt.hear(Err(Why::Failed), Pace::Whole, now);
        output.painter.drop_pictures(0);
        output.pay_debts(now + GIVEN_UP_AGAIN_AFTER / 2);
        assert!(output.targets[0].debt.owes(), "not before its time");
        output.pay_debts(now + GIVEN_UP_AGAIN_AFTER);
        assert!(!output.targets[0].debt.owes() && picture(&output).expect("read back") != before);
    }

    /// What an empty screen shows of its own is no nothing: the Backdrop, the screen's colour and
    /// the room's waiting screen are drawn, and stay while the renderer fails.
    #[test]
    fn a_cleared_screen_keeps_its_backdrop_its_colour_and_the_waiting_screen() {
        let test = "a_cleared_screen_keeps_its_backdrop_its_colour_and_the_waiting_screen";
        for shown in 0..3 {
            let Some((mut output, device)) = with_no_screens(test) else { return };
            output.targets = vec![screen_that_refuses(&device, "Hall", [])];
            output.look = sp_model::Transition { seconds: 0.0, ..sp_model::Transition::default() };
            let id = output.targets[0].id;
            match shown {
                0 => {
                    let picture = Picture::from_rgba(2, 2, vec![200; 16]).expect("a picture");
                    output.backdrop = Some(Backdrop { picture, fit: sp_model::ImageFit::Fill });
                }
                1 => {
                    let color = sp_model::Rgba { r: 0, g: 40, b: 90, a: 255 };
                    output.looks = vec![(id, crate::screens::Look { color, ..crate::screens::Look::default() })];
                }
                _ => {
                    let words = sp_render::WaitingWords {
                        name: "Hall".to_owned(),
                        lamp: "Off".to_owned(),
                        state: sp_render::WaitingState::Notice { headline: "Off".to_owned(), line: "Ask.".to_owned() },
                        last_modules: sp_render::WAITING_MODULES,
                        corner: None,
                    };
                    output.waiting = Some(Arc::new(sp_render::Waiting::new(words)));
                }
            }
            output.frame = Frame { slide: None, ..frame_with(&slide_saying("Grace")) };
            output.draw(true);
            assert!(lit(&output, 0) && !output.targets[0].debt.owes(), "{shown}");
            if !fails_from_now_on(&mut output, test) {
                return;
            }
            output.draw(true);
            assert!(lit(&output, 0) && output.targets[0].debt.owes(), "{shown}");
        }
    }

    /// The size of a room's screen in these tests: large enough for its code's modules.
    const ROOM: (u32, u32) = (640, 360);

    /// A room's waiting screen with a code to scan and, with `corner`, its card for a screen
    /// that shows something.
    fn room_waiting(corner: bool) -> Arc<sp_render::Waiting> {
        let modules = 29;
        let dark = (0..modules * modules).map(|at| at % 3 == 0 || at % 7 == 0 || at < 7).collect();
        let (line, code) = ("Scan to run the screens".to_owned(), "K7M2-Q9XW".to_owned());
        let card = sp_render::WaitingCorner { line, code };
        Arc::new(sp_render::Waiting::new(sp_render::WaitingWords {
            name: "Hall".to_owned(),
            lamp: "Ready".to_owned(),
            state: sp_render::WaitingState::Ready {
                code: sp_render::WaitingCode::new(modules, dark).expect("a code"),
                what_to_do: "Scan to run this screen".to_owned(),
                address: "https://192.168.1.20:4316/join/K7M2-Q9XW".to_owned(),
                wifi: "Your phone must be on the church Wi-Fi.".to_owned(),
                warning: None,
            },
            last_modules: modules,
            corner: corner.then(|| Box::new(card)),
        }))
    }

    /// One room's screen with its waiting screen sent, nothing drawn yet; changes cut in.
    fn room_output(test: &str) -> Option<Output> {
        let (mut output, device) = with_no_screens(test)?;
        let mut screen = screen_that_refuses(&device, "Hall", []);
        (screen.config.width, screen.config.height) = ROOM;
        screen.texture = target_texture(&device, ROOM.0, ROOM.1);
        output.targets = vec![screen];
        output.waiting = Some(room_waiting(true));
        output.look = sp_model::Transition { seconds: 0.0, ..sp_model::Transition::default() };
        Some(output)
    }

    /// The picture in the room's window.
    fn in_window(output: &Output) -> Vec<u8> {
        read_pixels(&output.device, &output.queue, &output.targets[0].texture).expect("read back")
    }

    /// The copy of the window's picture a screens-only copy makes for the phone pages, at half
    /// its size: made as it is after each picture shown (`copy_preview_from`, asked for here,
    /// since a test's copy is not screens-only), and read back.
    fn copied_for_pages(output: &mut Output) -> Vec<u8> {
        let device = output.device.clone();
        output.preview_targets = (0..2).map(|_| target_texture(&device, ROOM.0 / 2, ROOM.1 / 2)).collect();
        output.copy_preview_from(0);
        let newest = output.live_preview.newest().0;
        let copy = read_pixels(&output.device, &output.queue, &output.preview_targets[newest]).expect("read back");
        // (Left with none, so the drawings paint no preview of their own, as in such a copy.)
        output.preview_targets.clear();
        copy
    }

    /// Whether a part of a picture `wide` pixels across (left, top, right, bottom, outwards) has
    /// light pixels, and dark ones: a code has both, and so has the card around one.
    fn light_and_dark(picture: &[u8], wide: u32, [left, top, right, bottom]: [f64; 4]) -> (bool, bool) {
        let (mut light, mut dark) = (false, false);
        for y in top.floor() as usize..bottom.ceil() as usize {
            for x in left.floor() as usize..right.ceil() as usize {
                let pixel = &picture[(y * wide as usize + x) * 4..][..3];
                light |= pixel.iter().all(|part| *part > 200);
                dark |= pixel.iter().all(|part| *part < 60);
            }
        }
        (light, dark)
    }

    /// The window shows the slide's words with the room's card in its corner, and the copy for
    /// the phone pages has the words and, where the card is, black alone.
    fn assert_card_only_in_window(output: &mut Output, when: &str) {
        let waiting = output.waiting.clone().expect("a waiting screen");
        let card = sp_render::waiting_corner_laid(waiting.words(), ROOM.0, ROOM.1).expect("a corner card").card;
        assert_eq!(light_and_dark(&in_window(output), ROOM.0, card), (true, true), "{when}: the card is on the screen");
        let copy = copied_for_pages(output);
        let (wide, in_copy) = (ROOM.0 as usize / 2, card.map(|edge| edge / 2.0));
        let covered = |x: usize, y: usize| {
            (in_copy[0].floor() as usize..in_copy[2].ceil() as usize).contains(&x)
                && (in_copy[1].floor() as usize..in_copy[3].ceil() as usize).contains(&y)
        };
        let all = copy.as_chunks::<4>().0;
        let pixels = || all.iter().enumerate().map(move |(at, pixel)| (at % wide, at / wide, *pixel));
        let shown: Vec<_> = pixels().filter(|(x, y, pixel)| covered(*x, *y) && *pixel != [0, 0, 0, 255]).collect();
        assert!(shown.is_empty(), "{when}: the copy has the card's place as {:?}", &shown[..shown.len().min(4)]);
        let lit = |pixel: [u8; 4]| pixel[..3].iter().any(|part| *part > 60);
        assert!(pixels().any(|(x, y, pixel)| !covered(x, y) && lit(pixel)), "{when}: the copy has the words");
    }

    /// In a screens-only copy the phone pages' live preview is a copy of the room's own window,
    /// which may show the room's code: the code lets a phone run the screens, and the preview
    /// goes to every device let in. The copy never has it. With the waiting screen up it is
    /// black, as the show has nothing on; with the card in the corner of a slide it has the
    /// slide, and black where the card is; a step of a fade from the waiting screen is black as
    /// the waiting screen is, and the fade's last picture is the slide again.
    #[test]
    fn the_phone_pages_copy_of_a_rooms_window_never_has_the_rooms_code() {
        let test = "the_phone_pages_copy_of_a_rooms_window_never_has_the_rooms_code";
        let Some(mut output) = room_output(test) else { return };
        let bare = Frame { slide: None, ..frame_with(&slide_saying("Grace")) };
        let black = |copy: &[u8]| copy.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0, 0, 0, 255]);
        let waiting = output.waiting.clone().expect("a waiting screen");
        let code = sp_render::waiting_laid(waiting.words(), ROOM.0, ROOM.1).code.expect("a code to scan");
        // The waiting screen: the window has the code, and the copy is black.
        output.frame = bare.clone();
        output.draw(true);
        assert_eq!(light_and_dark(&in_window(&output), ROOM.0, code), (true, true), "the code is on the screen");
        assert!(black(&copied_for_pages(&mut output)), "the copy has the waiting screen");
        // A slide cuts in, with the card in its corner.
        output.frame = frame_with(&slide_saying("Grace"));
        output.draw(true);
        assert_card_only_in_window(&mut output, "a slide cut in");
        // Cleared again, then the slide fades in: the fade's first step is still the waiting
        // screen, all but, and its last picture the slide.
        output.frame = bare;
        output.draw(true);
        assert!(black(&copied_for_pages(&mut output)), "cleared again, the copy has the waiting screen");
        output.look = sp_model::Transition { seconds: 20.0, ..sp_model::Transition::default() };
        output.frame = frame_with(&slide_saying("Grace"));
        output.draw(true);
        assert!(output.fading.is_some() && output.targets[0].fade.is_some(), "it fades");
        assert_eq!(light_and_dark(&in_window(&output), ROOM.0, code), (true, true), "the step has the code still");
        assert!(black(&copied_for_pages(&mut output)), "the copy of a step has the waiting screen");
        output.fading = Some((Instant::now() - Duration::from_secs(30), output.look));
        fade_to_its_end(&mut output);
        assert_card_only_in_window(&mut output, "the slide faded in");
    }

    /// What a window's pictures may hold of the room's code is kept for as long as any of them
    /// is about: through a fade, whose steps mix the picture before in; after a picture the
    /// display refused, when the one before stays up; and it goes with them, so the copy for the
    /// phone pages covers no more than the code once they are gone.
    #[test]
    fn what_a_windows_pictures_hold_of_the_rooms_code_goes_when_the_pictures_do() {
        let test = "what_a_windows_pictures_hold_of_the_rooms_code_goes_when_the_pictures_do";
        let Some(mut output) = room_output(test) else { return };
        let slide = frame_with(&slide_saying("Grace"));
        let bare = Frame { slide: None, ..slide.clone() };
        let held = |output: &Output| output.targets[0].code.all();
        let waiting = output.waiting.clone().expect("a waiting screen");
        let card = CodeHeld::of(sp_render::WaitingShown::Corner(&waiting), ROOM.0, ROOM.1);
        assert!(matches!(card, CodeHeld::Corner([left, top, right, bottom]) if left < right && top < bottom));
        output.frame = bare.clone();
        output.draw(true);
        assert_eq!(held(&output), CodeHeld::Whole);
        // Drawn again as it is, as after any message: still whole, and nothing left from before.
        output.draw(false);
        assert_eq!(output.targets[0].code, CodeKept { before: CodeHeld::Nothing, built: CodeHeld::Whole });
        // A slide cuts in: the card alone.
        output.frame = slide.clone();
        output.draw(true);
        assert_eq!(held(&output), card);
        // The card goes (a phone holds the room again), as `OutputMsg::Waiting` takes it.
        output.waiting = Some(room_waiting(false));
        output.targets[0].shown = None;
        output.draw(false);
        assert_eq!(held(&output), CodeHeld::Nothing);
        // It is back, and the screens are cleared by a fade: every step may hold the card of
        // the picture before and the waiting screen it goes to, and the last one only that.
        output.waiting = Some(waiting.clone());
        output.targets[0].shown = None;
        output.draw(false);
        assert_eq!(held(&output), card);
        output.look = sp_model::Transition { seconds: 20.0, ..sp_model::Transition::default() };
        output.frame = bare.clone();
        output.draw(true);
        assert!(output.targets[0].fade.is_some(), "it fades");
        assert_eq!(output.targets[0].code, CodeKept { before: card, built: CodeHeld::Whole });
        // The slide comes back while that fade is under way: the new fade starts from a picture
        // of it, so the waiting screen it was going to stays counted until this one has ended.
        output.frame = slide.clone();
        output.draw(true);
        assert_eq!(output.targets[0].code, CodeKept { before: CodeHeld::Whole, built: card });
        output.fading = Some((Instant::now() - Duration::from_secs(30), output.look));
        fade_to_its_end(&mut output);
        assert_eq!(output.targets[0].code, CodeKept { before: CodeHeld::Nothing, built: card });
        // Cleared by a cut the display refuses: the slide stays up, so its card is counted with
        // the waiting screen painted over it, until the picture owed is shown.
        output.look = sp_model::Transition { seconds: 0.0, ..sp_model::Transition::default() };
        output.targets[0].onto = Onto::Aid([Handed::Not(Why::Busy)].into());
        output.frame = bare;
        output.draw(true);
        assert!(output.targets[0].debt.owes(), "refused");
        assert_eq!(output.targets[0].code, CodeKept { before: card, built: CodeHeld::Whole });
        assert!(pay(&mut output, Duration::from_secs(5)) >= 1 && output.targets[0].up_to_date(), "shown after all");
        assert_eq!(output.targets[0].code, CodeKept { before: CodeHeld::Nothing, built: CodeHeld::Whole });
    }

    /// The room taken in mid-fade, a slide fading in over the waiting screen: the window mixes that
    /// in to the fade's end, and it is no other screen's meanwhile. A stage screen's picture of the
    /// room's screen (which may go out over NDI) is made of the slide alone, and an NDI picture of
    /// the same is painted, not copied from the window. Afterwards both are the window's own again.
    #[test]
    fn a_fade_from_the_waiting_screen_is_no_other_screens_once_the_room_is_taken() {
        let test = "a_fade_from_the_waiting_screen_is_no_other_screens_once_the_room_is_taken";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        let mut hall = screen_that_refuses(&device, "Hall", []);
        (hall.config.width, hall.config.height) = NDI_SIZE;
        hall.texture = target_texture(&device, NDI_SIZE.0, NDI_SIZE.1);
        let (hall_id, stage, on_ndi) = (hall.id, Uuid::new_v4(), Uuid::new_v4());
        output.targets = vec![hall];
        let mut layout = Theme::builtin();
        layout.templates.truncate(1);
        layout.templates[0].objects = vec![sp_model::Object::screen(Some(hall_id))];
        (output.stage, output.stage_on) = (vec![(stage, Arc::new(layout))], true);
        let waiting = room_waiting(false);
        let code = sp_render::waiting_laid(waiting.words(), NDI_SIZE.0, NDI_SIZE.1).code.expect("a code to scan");
        output.waiting = Some(waiting);
        output.look = sp_model::Transition::of(sp_model::TransitionKind::Cut);
        output.frame = Frame { slide: None, ..frame_with(&slide_saying("Grace")) };
        output.draw(true);
        output.look = sp_model::Transition { seconds: 20.0, ..sp_model::Transition::default() };
        output.frame = frame_with(&slide_saying("Grace"));
        output.draw(true);
        // Taken, as `OutputMsg::Waiting` does it with a slide up and no corner card.
        output.waiting = None;
        output.step_fade();
        assert!(output.targets[0].fade.is_some(), "it still fades");
        assert_eq!(light_and_dark(&in_window(&output), NDI_SIZE.0, code), (true, true), "from the code");
        let on_the_stage = |output: &mut Output| {
            let frame = output.frame.clone();
            let shown = output.screen_pictures(stage, &frame).remove(0);
            assert_eq!((shown.screen, shown.width, shown.height), (hall_id, NDI_SIZE.0, NDI_SIZE.1));
            let texture = target_texture(&output.device, shown.width, shown.height);
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            output.paint(&shown.scene, &view, shown.width, shown.height, false, For::Screen(stage)).expect("painted");
            read_pixels(&output.device, &output.queue, &texture).expect("read back")
        };
        let slide_alone = {
            let frame = output.frame.clone();
            let scene = output.scene_for(on_ndi, &frame, NDI_SIZE.0, NDI_SIZE.1);
            let texture = target_texture(&output.device, NDI_SIZE.0, NDI_SIZE.1);
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            output.paint(&scene, &view, NDI_SIZE.0, NDI_SIZE.1, false, For::Ndi(on_ndi)).expect("painted");
            read_pixels(&output.device, &output.queue, &texture).expect("read back")
        };
        assert!(on_the_stage(&mut output) == slide_alone, "the stage has the slide and nothing else");
        assert!(!output.window_is_ndi_picture(0, on_ndi), "nor is the window's sent out");
        output.fading = Some((Instant::now() - Duration::from_secs(30), output.look));
        fade_to_its_end(&mut output);
        assert!(output.window_is_ndi_picture(0, on_ndi), "the slide faded in: the window's is NDI's too");
        assert!(on_the_stage(&mut output) == slide_alone, "and the stage's");
    }

    /// The copy for the phone pages made from a screen's pixels (a display's planes) leaves the
    /// room's code out as the copy made on the GPU does: black for the waiting screen whole, and
    /// black over the card's place, as the copy scales it, outwards, with a pixel more around.
    #[test]
    fn a_small_copy_of_a_screens_pixels_is_made_without_the_rooms_code() {
        // A grey picture 16 x 8 with a white card in its last 4 x 2 pixels.
        let (grey, white, black) = ([100, 100, 100, 255], [255; 4], [0, 0, 0, 255]);
        let card = [12, 6, 16, 8];
        let picture: Vec<u8> =
            (0..8).flat_map(|y| (0..16).map(move |x| if x >= 12 && y >= 6 { white } else { grey })).flatten().collect();
        let pixels = sp_render::Pixels::from_bytes(&picture, 16, 8).expect("a picture");
        let small = |code: CodeHeld, into: (u32, u32)| {
            let shown = PreviewPixels { pixels: pixels.clone(), size: (16, 8), screen: (16, 8), code };
            let small = shown.small(into).expect("a small copy");
            small.as_chunks::<4>().0.to_vec()
        };
        // Not told of it, the copy has the card: so the pixels below prove something.
        assert!(small(CodeHeld::Nothing, (8, 4)).contains(&white));
        assert_eq!(small(CodeHeld::Whole, (8, 4)), vec![black; 32], "the waiting screen: black");
        // At half the size the card is the last 2 x 1 pixels; covered with a pixel more around.
        assert_eq!(covered_in(card, (16, 8), [0, 0, 8, 4]), [5, 2, 3, 2]);
        assert_eq!(covered_in([11, 5, 17, 9], (16, 8), [0, 0, 8, 4]), [5, 2, 3, 2], "nor past the copy's edges");
        let covered = small(CodeHeld::Corner(card), (8, 4));
        for (at, pixel) in covered.iter().enumerate() {
            let in_place = at % 8 >= 5 && at / 8 >= 2;
            assert_eq!(*pixel, if in_place { black } else { grey }, "pixel {} of row {}", at % 8, at / 8);
        }
        // In a preview of another shape the screen is in the middle, and so is what is covered.
        assert_eq!(covered_in(card, (16, 8), [0, 2, 8, 4]), [5, 4, 3, 2]);
        let boxed = small(CodeHeld::Corner(card), (8, 8));
        for (at, pixel) in boxed.iter().enumerate() {
            let (x, y) = (at % 8, at / 8);
            let wanted = if !(2..6).contains(&y) || (x >= 5 && y >= 4) { black } else { grey };
            assert_eq!(*pixel, wanted, "pixel {x} of row {y}");
        }
        // Never outside the copy, whatever place is said, and never less than the place.
        assert_eq!(covered_in([0, 0, 16, 8], (16, 8), [0, 0, 8, 4]), [0, 0, 8, 4]);
        assert_eq!(covered_in([900, 900, 999, 999], (16, 8), [0, 0, 8, 4]), [8, 4, 0, 0]);
        assert_eq!(covered_in([3, 3, 4, 4], (16, 8), [0, 0, 160, 80]), [20, 20, 30, 30], "a larger copy");
        // Two cards are covered by the place that holds both, and anything with the whole
        // waiting screen is the whole.
        let (one, other) = (CodeHeld::Corner([10, 6, 16, 8]), CodeHeld::Corner([12, 5, 15, 8]));
        assert_eq!(one.with(other), CodeHeld::Corner([10, 5, 16, 8]));
        assert_eq!((one.with(CodeHeld::Nothing), CodeHeld::Nothing.with(other)), (one, other));
        assert_eq!(one.with(CodeHeld::Whole), CodeHeld::Whole);
        assert_eq!(CodeHeld::Whole.with(CodeHeld::Nothing), CodeHeld::Whole);
    }

    /// A display that refuses for good while a video plays on another screen: the drawings made
    /// for the video's pictures leave it to its own tries, and join one that is due.
    #[test]
    fn a_screen_given_up_on_is_not_tried_with_every_picture_of_anothers_video() {
        let test = "a_screen_given_up_on_is_not_tried_with_every_picture_of_anothers_video";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        const MANY: usize = 1000;
        output.targets = vec![screen_that_refuses(&device, "Refuses", vec![Why::Refused; MANY])];
        output.draw(true);
        assert_eq!(refusals_left(&output, 0), MANY - 1);
        let now = Instant::now();
        for _ in 0..debt::DRAW_AGAIN_TRIES {
            output.targets[0].debt.take_due(now + GIVEN_UP_AGAIN_AFTER);
            output.targets[0].debt.hear(Err(Why::Refused), Pace::Whole, now);
        }
        let again = output.targets[0].debt.again_at();
        assert_eq!(again, Some(now + GIVEN_UP_AGAIN_AFTER));
        for _ in 0..3 {
            output.draw_with(false, Which::Moving);
        }
        assert_eq!(refusals_left(&output, 0), MANY - 1, "left to its own tries");
        assert_eq!(output.targets[0].debt.again_at(), again);
        // One that is due is drawn with the others, as before.
        output.targets[0].debt.owe(Why::Refused, Instant::now());
        output.draw_with(false, Which::Moving);
        assert_eq!(refusals_left(&output, 0), MANY - 2);
    }

    /// A wall fed by a part of its display, filled by the slide.
    fn on_a_wall(output: &mut Output, id: Uuid, part: crate::screens::Part) {
        let fill = sp_model::Placing::Fill(sp_model::Keep::Start);
        output.placings = Placings { screens: vec![(id, fill)], room: None, parts: vec![(id, part)] };
        output.settle_parts();
    }

    /// A screen that uses a part of its display, its picture late: the picture that comes is the
    /// part's own. With other numbers meanwhile, the texture made for them, still empty, is never
    /// shown: the window waits for a picture painted at the new size.
    #[test]
    fn a_late_picture_of_a_part_of_a_display_is_the_parts_own() {
        let test = "a_late_picture_of_a_part_of_a_display_is_the_parts_own";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        output.targets = vec![screen_that_refuses(&device, "Wall", [Why::Late])];
        let id = output.targets[0].id;
        on_a_wall(&mut output, id, crate::screens::Part { used: true, wide: 48, high: 32, left: 4, top: 2 });
        let size = |target: &Target| (target.texture.width(), target.texture.height());
        assert_eq!((output.targets[0].part, size(&output.targets[0])), (Some([4, 2, 48, 32]), (48, 32)));
        output.draw(true);
        assert!(output.targets[0].shown.is_some() && !output.targets[0].up_to_date(), "painted, and late");
        output.show_windows_again();
        assert!(output.targets[0].up_to_date(), "it came");

        output.targets[0].onto = Onto::Aid([Handed::Not(Why::Late), Handed::Not(Why::NoPicture)].into());
        output.draw(true);
        on_a_wall(&mut output, id, crate::screens::Part { used: true, wide: 32, high: 32, left: 0, top: 0 });
        output.show_windows_again();
        assert_eq!(refusals_left(&output, 0), 1, "the empty texture is not shown");
        // The change is followed by a whole drawing, as any message is; refused, it is owed.
        output.draw(false);
        assert_eq!(size(&output.targets[0]), (32, 32));
        assert!(output.targets[0].debt.owes());
        assert_eq!(pay(&mut output, Duration::from_secs(5)), 1);
        assert!(output.targets[0].up_to_date());
    }

    /// Started over, the screens' thread goes on with the wall's part and its fill as they were,
    /// and draws the same picture. A wall test picture stays too, unless what was on screen is
    /// taken off in case it is what they stopped on.
    #[test]
    fn a_wall_is_as_it_was_when_the_screens_start_over() {
        let test = "a_wall_is_as_it_was_when_the_screens_start_over";
        for take_off in [false, true] {
            let Some((mut output, device)) = with_no_screens(test) else { return };
            output.targets = vec![screen_that_refuses(&device, "Wall", [])];
            let id = output.targets[0].id;
            on_a_wall(&mut output, id, crate::screens::Part { used: true, wide: 48, high: 32, left: 4, top: 2 });
            output.wall_test =
                vec![crate::wall_test::Tested { id, of: id, name: "Wall".to_owned(), rate: String::new() }];
            let before = output.placement_of(id);
            assert_eq!(before.screen, Some((48, 32)));
            assert!(output.start_again(take_off, false));
            let target = &output.targets[0];
            assert_eq!((target.part, target.wide(), target.high()), (Some([4, 2, 48, 32]), 48, 32));
            assert_eq!(output.placement_of(id), before);
            assert_eq!(output.tested(id).is_some(), !take_off);
        }
    }

    /// With another graphics device in place of a lost one, the wall's part, its fill and its test
    /// picture are as they were. A display shown on through its planes is there again before they
    /// are: it is given its part all the same, not a picture over the whole of it.
    #[test]
    fn a_wall_is_as_it_was_with_another_graphics_device() {
        let test = "a_wall_is_as_it_was_with_another_graphics_device";
        for take_off in [false, true] {
            let Some((mut output, device)) = with_no_screens(test) else { return };
            output.targets = vec![screen_that_refuses(&device, "Wall", [])];
            let id = output.targets[0].id;
            on_a_wall(&mut output, id, crate::screens::Part { used: true, wide: 48, high: 32, left: 4, top: 2 });
            output.wall_test =
                vec![crate::wall_test::Tested { id, of: id, name: "Wall".to_owned(), rate: String::new() }];
            let before = output.placement_of(id);
            let mut kept = output.park().kept;
            if take_off {
                kept.take_off(&LivePreview::default());
            }
            let Some((mut output, device)) = with_no_screens(test) else { return };
            output.targets = vec![Target { id, ..screen_that_refuses(&device, "Wall", []) }];
            output.put_back(kept);
            assert_eq!(output.targets[0].part, Some([4, 2, 48, 32]));
            assert_eq!(output.placement_of(id), before);
            assert_eq!(output.tested(id).is_some(), !take_off);
        }
    }

    /// A minimised window (no size) is asked for nothing and the operator told nothing, however
    /// long; with a size again it is drawn, by that alone.
    #[test]
    fn a_minimised_window_owes_nothing_and_is_drawn_when_it_has_a_size_again() {
        let test = "a_minimised_window_owes_nothing_and_is_drawn_when_it_has_a_size_again";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        output.targets = vec![screen_that_refuses(&device, "Minimised", [Why::NoPicture])];
        let id = output.targets[0].id;
        output.resize(id, 0, 0);
        output.draw(true);
        for _ in 0..3 {
            output.draw(false);
        }
        assert_eq!(refusals_left(&output, 0), 1, "its window is asked for no picture");
        assert!(!output.targets[0].debt.owes() && output.targets[0].debt.told().is_none());
        assert!(!output.draw_again_if_due(), "nor tried in a loop");
        output.resize(id, 64, 36);
        assert!(output.targets[0].debt.owes() && !output.targets[0].up_to_date());
        // The first try is refused, as a window just restored may be: it is tried again.
        assert_eq!(pay(&mut output, Duration::from_secs(5)), 2);
        assert!(output.targets[0].up_to_date());
    }

    /// A minimised window holds no drawing up: with another screen shown its picture nothing
    /// pauses, and with none shown the thread's loop waits once, not once for each window. One
    /// whose picture was late when it was minimised isn't drawn for another's video either.
    #[test]
    fn a_minimised_window_costs_the_screens_that_show_nothing() {
        let test = "a_minimised_window_costs_the_screens_that_show_nothing";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        output.targets = vec![screen_that_refuses(&device, "Minimised", []), screen_that_refuses(&device, "Shows", [])];
        let (minimised, shows) = (output.targets[0].id, output.targets[1].id);
        output.resize(minimised, 0, 0);
        output.draw(true);
        output.pace_steps(Instant::now());
        assert!(output.round.presented && output.step_due.is_none());
        output.resize(shows, 0, 0);
        let began = Instant::now();
        output.draw(false);
        output.pace_steps(began);
        assert!(!output.round.presented);
        assert_eq!(output.step_due, Some(began + Duration::from_millis(16)), "at the screens' pace");
        // A drawing that took the pause's time itself is followed by none.
        output.pace_steps(began.checked_sub(Duration::from_secs(1)).unwrap_or(began));
        std::thread::sleep(Duration::from_millis(17));
        assert_eq!(output.step_in(), None);
        output.targets[0].passed_over = Some(Instant::now());
        assert!(!output.targets[0].up_to_date() && output.targets[0].may_be_left_out(Instant::now()));
    }

    /// A key's window that wasn't given its picture owes it itself, though its fill shows its own.
    #[test]
    fn a_key_owes_its_own_picture() {
        let Some((mut output, device)) = with_no_screens("a_key_owes_its_own_picture") else { return };
        output.targets =
            vec![screen_that_refuses(&device, "Fill", []), screen_that_refuses(&device, "Key", [Why::NoPicture])];
        let (fill, key) = (output.targets[0].id, output.targets[1].id);
        output.looks = vec![(key, crate::screens::Look { key_of: Some(fill), ..crate::screens::Look::default() })];
        output.draw(true);
        assert!(!output.targets[0].debt.owes() && output.targets[1].debt.owes());
        assert_eq!(pay(&mut output, Duration::from_secs(5)), 1);
        assert_eq!(refusals_left(&output, 1), 0);
    }

    /// A preview's own debt is paid. One of NDI pictures goes with the last source, and what was
    /// told of it.
    #[test]
    fn a_previews_debt_is_paid_and_ndi_owes_nothing_with_no_source() {
        let test = "a_previews_debt_is_paid_and_ndi_owes_nothing_with_no_source";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        output.preview_targets = (0..4).map(|_| sp_render::target_texture(&device, 64, 36)).collect();
        output.draw(true);
        let now = Instant::now();
        output.preview_debts[0].hear(Err(Why::Slow), Pace::Whole, now);
        output.ndi_debt.hear(Err(Why::TooMuch), Pace::Whole, now);
        std::thread::sleep(debt::DRAW_AGAIN_AFTER);
        assert!(output.draw_again_if_due());
        assert!(!output.preview_debts[0].owes());
        // As when the last source goes.
        output.draw(false);
        assert!(!output.ndi_debt.owes() && output.ndi_debt.told().is_none());
    }

    /// Of the sizes a window says while the screens' thread is busy, only the newest is set up, and
    /// never one said of a window that has gone since.
    #[test]
    fn a_windows_newest_size_is_found_among_what_is_still_to_be_read() {
        let (one, other) = (Uuid::new_v4(), Uuid::new_v4());
        let (tx, rx) = channel();
        let inbox = Inbox::new(rx);
        assert_eq!(inbox.later_size(one), None);
        let sent = [
            OutputMsg::Resized(one, 1424, 714),
            OutputMsg::Resized(other, 1, 1),
            OutputMsg::Resized(one, 960, 540),
            OutputMsg::Resized(one, 0, 0),
            OutputMsg::RemoveSurface(one),
            OutputMsg::Resized(one, 7, 7),
        ];
        sent.into_iter().for_each(|msg| tx.send(msg).expect("read below"));
        assert_eq!(inbox.later_size(one), Some((960, 540)), "not the minimised size, nor the next window's");
        assert_eq!(inbox.later_size(other), Some((1, 1)));
        // Nothing was taken out, and the order stands.
        assert!(matches!(inbox.try_recv(), Ok(OutputMsg::Resized(_, 1424, 714))));
        assert!(matches!(inbox.try_recv(), Ok(OutputMsg::Resized(_, 1, 1))));
        assert!(matches!(inbox.try_recv(), Ok(OutputMsg::Resized(_, 960, 540))));
        assert_eq!(inbox.later_size(one), None, "nothing newer: this one is set up");
        assert!(matches!(inbox.try_recv(), Ok(OutputMsg::Resized(_, 0, 0))));
        assert!(matches!(inbox.try_recv(), Ok(OutputMsg::RemoveSurface(_))));
        assert_eq!(inbox.later_size(one), Some((7, 7)));
    }

    /// A thousand slides and changed values sent while the graphics are away: the newest of each is
    /// kept, where it came, and everything else in order.
    #[test]
    fn what_is_sent_while_the_graphics_are_away_does_not_pile_up() {
        let mut owed = std::collections::VecDeque::new();
        let (one, other) = (Uuid::new_v4(), Uuid::new_v4());
        let slide = slide_saying("One");
        let frame = |step: usize| Frame { build_step: step, ..frame_with(&slide) };
        owe(&mut owed, OutputMsg::Resized(one, 1, 1));
        for step in 0..1000 {
            owe(&mut owed, OutputMsg::Show(frame(step)));
            owe(&mut owed, OutputMsg::LiveValues(Default::default()));
            owe(&mut owed, OutputMsg::PaintAhead(None));
            if step == 500 {
                owe(&mut owed, OutputMsg::RemoveSurface(one));
            }
        }
        owe(&mut owed, OutputMsg::Resized(other, 2, 2));
        owe(&mut owed, OutputMsg::Overlay(Overlay::default()));
        owe(&mut owed, OutputMsg::Show(frame(1000)));
        let kept: Vec<_> = owed.into_iter().collect();
        assert!(
            matches!(
                kept.as_slice(),
                [
                    OutputMsg::Resized(first, 1, 1),
                    OutputMsg::RemoveSurface(_),
                    OutputMsg::LiveValues(_),
                    OutputMsg::PaintAhead(None),
                    OutputMsg::Resized(second, 2, 2),
                    OutputMsg::Overlay(_),
                    OutputMsg::Show(Frame { build_step: 1000, .. }),
                ] if *first == one && *second == other
            ),
            "{} kept",
            kept.len()
        );
    }

    /// Something shown taken off while the graphics are away has the streams go black, though a
    /// logo stays; another slide in its place does not, nor a message that was never shown.
    #[test]
    fn what_is_taken_off_while_the_graphics_are_away_is_known_from_what_changes() {
        let (one, two, logo) = (slide_saying("One"), slide_saying("Two"), slide_saying("logo"));
        let asked = |slide: Option<&Arc<Slide>>, message: bool, props: &[&Arc<Slide>]| Asked {
            frame: Frame { slide: slide.cloned(), ..frame_with(&one) },
            overlay: Overlay {
                message: message.then(|| ("Come in".to_owned(), crate::messages::Look::default())),
                props: props.iter().map(|prop| Slide::clone(prop)).collect(),
                ..Overlay::default()
            },
            announcement: None,
        };
        let shown = asked(Some(&one), false, &[&logo]);
        assert!(!shown.takes_off(&shown));
        assert!(asked(None, false, &[&logo]).takes_off(&shown), "the slide is cleared, the logo stays");
        assert!(asked(Some(&one), false, &[]).takes_off(&shown), "the logo is taken off");
        assert!(!asked(Some(&two), false, &[&logo]).takes_off(&shown), "another slide");
        assert!(!asked(Some(&one), true, &[&logo]).takes_off(&shown), "a message put on, and so taken off again");
        assert!(asked(Some(&one), false, &[&logo]).takes_off(&asked(Some(&one), true, &[&logo])));
        let mut off = asked(Some(&two), false, &[&logo]);
        off.frame.enabled = false;
        assert!(off.takes_off(&shown), "the screens are switched off");
        assert!(!asked(None, false, &[]).takes_off(&off), "they were off, and so black");
        let mut hidden = shown.clone();
        hidden.frame.words_hidden = true;
        assert!(hidden.takes_off(&shown), "Hide the Words");
    }

    /// An `Output` whose painter runs the early stages on the processor, as an Intel Mac's does,
    /// with one screen that fades and the operator's preview.
    fn with_a_screen_and_the_preview(test: &str, fade: f32) -> Option<Output> {
        let (mut output, device) = with_no_screens(test)?;
        output.painter = Painter::with_early_stages_on_processor(&device).expect("a painter");
        output.preview_targets = (0..4).map(|_| sp_render::target_texture(&device, 64, 36)).collect();
        output.targets = vec![screen_that_refuses(&device, "Main", [])];
        output.look = sp_model::Transition { seconds: fade, ..sp_model::Transition::default() };
        output.draw(true);
        assert!(output.targets[0].shown.is_some() && output.preview_shown.is_some());
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        Some(output)
    }

    fn pay_the_preview(output: &mut Output) {
        let began = Instant::now();
        while output.preview_debts[0].owes() {
            output.draw_again_if_due();
            std::thread::sleep(Duration::from_millis(2));
            assert!(began.elapsed() < Duration::from_secs(10), "the preview is given its picture");
        }
    }

    /// The graphics stand still with a picture of the preview: the screen fades to its new slide
    /// all the same, nothing waits, no try is counted, and the preview gets its picture as soon as
    /// there is room, with nothing else moving.
    #[test]
    fn the_preview_never_holds_up_a_screen_and_is_owed_its_picture() {
        let test = "the_preview_never_holds_up_a_screen_and_is_owed_its_picture";
        let Some(mut output) = with_a_screen_and_the_preview(test, 0.2) else { return };
        let stuck = output.painter.pretend_unfinished(0, 1);
        let shown_before = output.live_preview.newest().1;
        let waited = output.painter.gpu_waited();
        output.draw(true);
        assert!(output.targets[0].fade.as_ref().is_some_and(|fade| fade.cache.is_some()), "it fades from its textures");
        assert!(output.preview_debts[0].behind() && !output.round.slow && !output.round.failed);
        fade_to_its_end(&mut output);
        assert!(!output.targets[0].debt.owes() && output.targets[0].shown.is_some());
        assert_eq!(output.live_preview.newest().1, shown_before, "the preview keeps its picture");
        // Long after, there is still no room: it is only looked at again.
        let paints = output.painter.paints();
        for _ in 0..12 {
            std::thread::sleep(debt::BEHIND_AGAIN_AFTER);
            assert!(!output.draw_again_if_due());
            assert!(output.draw_again_in().is_some_and(|due| due <= debt::BEHIND_AGAIN_AFTER));
        }
        assert_eq!((output.painter.paints(), output.preview_debts[0].told()), (paints, None));
        drop(stuck);
        std::thread::sleep(debt::BEHIND_AGAIN_AFTER);
        assert!(output.draw_again_if_due());
        assert!(!output.preview_debts[0].owes() && output.live_preview.newest().1 == shown_before + 1);
        let waited = output.painter.gpu_waited() - waited;
        assert!(waited < Duration::from_millis(200), "waited {waited:?} for the graphics");
    }

    /// The graphics too slow with a picture of the preview: no other of its pictures is asked for in
    /// that drawing (each would be waited for again, on the screens' thread), and the screens' are.
    #[test]
    fn the_graphics_too_slow_with_the_preview_are_waited_for_once_in_a_drawing() {
        let test = "the_graphics_too_slow_with_the_preview_are_waited_for_once_in_a_drawing";
        let Some(mut output) = with_a_screen_and_the_preview(test, 0.2) else { return };
        output.round.begin();
        output.painter.set_aside(true);
        output.paint_noted(false, &Err::<(), _>(sp_render::PaintError::NotNow("too slow".to_owned())));
        assert!(!output.sides_kept(false), "the preview's two sides are not asked for");
        output.painter.set_aside(false);
        assert!(output.sides_kept(false), "a screen's are");
        let paints = output.painter.paints();
        let scene = vello::Scene::new();
        for stage in [false, true] {
            assert!(!output.paint_preview_of(Draw::Scene(&scene), stage, Pace::Whole));
            assert!(output.preview_debts[usize::from(stage)].owes() && !output.preview_debts[0].behind());
        }
        assert_eq!(output.painter.paints(), paints, "nothing more is asked for");
        output.round.begin();
        assert!(output.paint_live_preview(Draw::Scene(&scene), Pace::Whole), "the next drawing asks again");
    }

    /// A second is owed until it was drawn, whatever held the thread across its start, and one
    /// drawn by the way (as a fade's step drew the stage screens on NDI) is not drawn again.
    #[test]
    fn a_second_is_owed_until_it_was_drawn() {
        let every = ClockOn { audience: true, ndi: true, windows: true, preview: true };
        let drawn = SecondsDrawn { audience: 100, ndi: 100, windows: 100, preview: 100 };
        assert!(!drawn.owed(100, every).any(), "all were drawn in this second");
        assert_eq!(drawn.owed(101, every), every);
        assert_eq!(drawn.owed(105, every), every, "seconds passed over are one drawing, not five");
        assert_eq!(drawn.owed(99, every), every, "the computer's clock was put back");
        // After a fade: the stage screens on NDI had this second from one of its steps.
        let after_a_fade = SecondsDrawn { ndi: 103, ..drawn };
        assert_eq!(after_a_fade.owed(103, every), ClockOn { ndi: false, ..every });
        // Nothing is owed where nothing shows the time.
        let on_ndi = ClockOn { ndi: true, ..ClockOn::default() };
        assert_eq!(drawn.owed(101, on_ndi), on_ndi);
        assert!(!drawn.owed(101, ClockOn::default()).any());
    }

    /// The stage screens' time goes with the fade's own pictures for NDI, or alone where none of
    /// them fades: never as a whole drawing, which would send every other source again too.
    #[test]
    fn a_step_draws_the_stage_screens_with_the_fades_own_pictures_or_alone() {
        assert_eq!(step_draws(true, false), Some(Which::Moving));
        assert_eq!(step_draws(true, true), Some(Which::MovingAndStage));
        assert_eq!(step_draws(false, true), Some(Which::Stage));
        assert_eq!(step_draws(false, false), None);
    }

    /// Only a drawing that draws every stage screen has drawn the second: a fade's step may draw
    /// one of two, which shows the screen that fades.
    #[test]
    fn a_drawing_of_some_stage_screens_has_not_drawn_the_second() {
        let (one, other) = (Uuid::new_v4(), Uuid::new_v4());
        let both = || [one, other].into_iter();
        for whole in [Which::All, Which::MovingAndStage, Which::Stage] {
            assert!(whole.takes_stages(both()), "{whole:?}");
        }
        assert!(!Which::Moving.takes_stages(both()));
        let only =
            |screens: &HashSet<Uuid>| Which::Only { screens, audience: false, stage: false }.takes_stages(both());
        assert!(!only(&HashSet::from([one])), "a live value on one of them");
        assert!(only(&HashSet::from([one, other])));
    }

    /// In a fade a source is told that more pictures follow, but for a stage screen's, which stands
    /// still until its clock's next second: a second between two is no picture that stood still.
    #[test]
    fn a_stage_screens_clock_is_not_part_of_the_fade_to_its_source() {
        assert!(another_follows(false, false, true, false), "the audience's fade");
        assert!(!another_follows(false, false, true, true), "a stage screen beside it");
        assert!(another_follows(false, true, true, true), "one that shows the screen that fades, or a video");
        assert!(another_follows(true, false, false, true), "everything is drawn at each refresh");
        assert!(!another_follows(false, false, false, false), "a slide that stays");
    }

    /// The stage screen in a window, the preview of it and the audience's own clock wait for the
    /// fade's end, which none of them cuts short, and are then drawn once.
    #[test]
    fn the_other_clocks_wait_for_the_fades_end_and_are_drawn_once() {
        let test = "the_other_clocks_wait_for_the_fades_end_and_are_drawn_once";
        for message in [false, true] {
            let Some((mut output, device)) = with_no_screens(test) else { return };
            output.preview_targets = (0..4).map(|_| sp_render::target_texture(&device, 64, 36)).collect();
            output.live_preview.shown_in_window.store(true, std::sync::atomic::Ordering::Release);
            output.targets = vec![screen_that_refuses(&device, "Main", []), screen_that_refuses(&device, "Stage", [])];
            let stage = output.targets[1].id;
            output.stage = vec![(stage, Arc::new(Theme::builtin()))];
            (output.stage_on, output.preview_screen) = (true, Some(stage));
            if message {
                output.overlay.message = Some(("It is {Clock}".to_owned(), Default::default()));
            }
            output.targets[0].shown = Some(vello::Scene::new());
            output.look = sp_model::Transition { seconds: 0.5, ..sp_model::Transition::default() };
            output.draw(true);
            assert!(output.fading.is_some(), "the fade has begun");
            // As if the seconds had begun since.
            output.seconds = SecondsDrawn::default();
            output.step_fade();
            let every = ClockOn { audience: message, ndi: false, windows: true, preview: true };
            assert_eq!(output.clock_owed(), every);
            // The stage's display would take this refusal off its list, were it given a picture.
            output.targets[1].onto = Onto::Aid([Handed::Not(Why::Busy)].into());
            fade_to_its_end(&mut output);
            assert_eq!(refusals_left(&output, 1), 1, "the stage's window was left alone");
            assert_eq!(output.clock_owed(), every, "and its second, and the others', are owed");
            // Drawn as the thread does, and not owed again in that second.
            assert!(output.clock_due());
            let before = second_now();
            output.draw_clock();
            assert_eq!(refusals_left(&output, 1), 0, "drawn");
            assert!(output.fading.is_none());
            let drawn = output.seconds;
            assert!(drawn.windows >= before && drawn.preview >= before);
            assert_eq!(drawn.audience >= before, message);
        }
    }

    /// A video taken off just before a second begins: the stage's clock is drawn at that second. It
    /// was left to the next picture of the video, which never came, and stood still for two.
    #[test]
    fn a_video_taken_off_draws_no_second_of_the_clock() {
        let test = "a_video_taken_off_draws_no_second_of_the_clock";
        let Some((mut output, device)) = with_no_screens(test) else { return };
        output.targets = vec![screen_that_refuses(&device, "Stage", [])];
        output.stage = vec![(output.targets[0].id, Arc::new(Theme::builtin()))];
        output.stage_on = true;
        output.frame.video = Some(sp_video::Frames::Live(sp_video::LiveFrames::new()));
        // Its last picture came now, and a second has begun since.
        output.video_came_at = Some(Instant::now());
        output.seconds = SecondsDrawn::default();
        assert!(!output.clock_due(), "the video's next picture draws the time");
        output.frame.video = None;
        output.video_came_at = Some(Instant::now());
        assert!(output.clock_due(), "no picture comes to draw it");
    }

    /// Where slides are painted on the processor on a thread of their own, a fade's step holds the
    /// screens' thread for no stage picture; with no such thread the time waits for the fade's end.
    #[test]
    fn a_fades_step_paints_no_stage_picture_on_the_screens_thread() {
        let test = "a_fades_step_paints_no_stage_picture_on_the_screens_thread";
        let Some((mut output, _device)) = with_no_screens(test) else { return };
        let frame = output.frame.clone();
        output.painter.paint_on_processor(false);
        assert!(output.stage_painted_ahead(&frame), "the GPU paints");
        output.painter.paint_on_processor(true);
        assert!(!output.stage_painted_ahead(&frame), "this thread would paint");
        assert!(output.painter.paint_on_worker(|| {}));
        // (No stage screen is on NDI here: there is nothing to wait for.)
        assert!(output.stage_painted_ahead(&frame));
        // A picture that never comes out the same is not asked for without end. (Tried again should
        // a second begin just between the two lines.)
        assert!((0..20).any(|_| {
            output.clock_asked = (second_now(), CLOCK_ASKED_MOST);
            !output.stage_painted_ahead(&frame)
        }));
    }

    /// Room again while the screens still fade: the preview joins them, from two textures.
    #[test]
    fn a_preview_left_behind_joins_the_fade_late() {
        let test = "a_preview_left_behind_joins_the_fade_late";
        let Some(mut output) = with_a_screen_and_the_preview(test, 3.0) else { return };
        let stuck = output.painter.pretend_unfinished(0, 1);
        output.draw(true);
        assert!(output.preview_fade.is_none() && output.preview_debts[0].behind());
        drop(stuck);
        output.step_fade();
        assert!(output.preview_fade.as_ref().is_some_and(|fade| fade.cache.is_some()));
        assert!(!output.preview_debts[0].behind());
        fade_to_its_end(&mut output);
        pay_the_preview(&mut output);
        assert!(output.preview_fade.is_none() && !output.preview_debts[0].owes());
    }

    /// The graphics too slow with another picture as a fade ends: its last picture is in a texture
    /// already, and is shown from it. The preview's slowness says nothing to a screen at all.
    #[test]
    fn a_fades_last_picture_kept_in_a_texture_needs_no_painter() {
        let test = "a_fades_last_picture_kept_in_a_texture_needs_no_painter";
        let Some(mut output) = with_a_screen_and_the_preview(test, 60.0) else { return };
        output.draw(true);
        assert!(output.targets[0].fade.as_ref().is_some_and(|fade| fade.cache.is_some()));
        // Its time is over now, however long the drawing took.
        let (started, look) = output.fading.expect("a fade");
        output.fading = Some((started, sp_model::Transition { seconds: 0.001, ..look }));
        std::thread::sleep(Duration::from_millis(5));
        let slow = || Err::<(), _>(sp_render::PaintError::NotNow("too slow".to_owned()));
        output.round.begin();
        output.painter.set_aside(true);
        output.paint_noted(false, &slow());
        output.painter.set_aside(false);
        assert!(!output.round.slow && !output.round.failed);
        output.paint_noted(false, &slow());
        assert!(output.round.slow);
        output.fade_step();
        assert!(output.fading.is_none() && !output.targets[0].debt.owes());
    }

    /// Whether this is the copy of this test program whose NDI sources send to a stand-in that is
    /// always watched and sends nothing anywhere (SOFTPRESENTER_PRETEND_NDI). Elsewhere the
    /// test is run in such a copy: a switch set here would reach the tests beside it.
    fn in_a_copy_with_pretend_ndi(test: &str) -> bool {
        if sp_ndi::pretending() {
            return true;
        }
        let data = crate::test_folder::folder().join(format!("sp-ndi-film-{}-{test}", std::process::id()));
        let ran = std::process::Command::new(std::env::current_exe().expect("this test program"))
            .arg(format!("output::tests::{test}"))
            .args(["--exact", "--nocapture", "--test-threads=1"])
            .env("SOFTPRESENTER_DATA", &data)
            .env("SOFTPRESENTER_PRETEND_NDI", "1")
            .output()
            .expect("the copy ran");
        let _ = std::fs::remove_dir_all(&data);
        let said = String::from_utf8_lossy(&ran.stdout);
        println!("{said}");
        assert!(ran.status.success(), "the copy failed: {said}{}", String::from_utf8_lossy(&ran.stderr));
        assert!(said.contains("1 passed"), "NOTHING LEARNT unless the copy ran this test: {said}");
        false
    }

    /// A source of this name that is watched, as its screen's id.
    fn add_watched_source(output: &mut Output, name: &str) -> Uuid {
        let (id, source) = (Uuid::new_v4(), NdiOutput::start(name).expect("a source"));
        let began = Instant::now();
        while source.receivers() != Some(1) {
            assert!(began.elapsed() < Duration::from_secs(30), "the stand-in is watched");
            std::thread::sleep(Duration::from_millis(2));
        }
        output.ndi.push((id, source));
        id
    }

    /// The playing video's next picture, all of one grey.
    fn film_picture(output: &mut Output, grey: u8) {
        output.video_picture = sp_render::Picture::from_rgba(2, 2, [grey, grey, grey, 255].repeat(4));
        output.video_changed = true;
    }

    /// Words over a playing video, in one window and on one NDI source, each with its slide kept.
    fn film_on_ndi(test: &str) -> Option<(Output, Uuid)> {
        if !in_a_copy_with_pretend_ndi(test) {
            return None;
        }
        let (mut output, device) = with_no_screens(test)?;
        if output.painter.paints_on_worker() || !output.fade_cache {
            println!("SKIPPED: {test}: no slide is kept over a video here");
            return None;
        }
        output.targets = vec![screen_that_refuses(&device, "Main", [])];
        output.look = sp_model::Transition::of(sp_model::TransitionKind::Cut);
        output.frame = frame_with(&slide_saying("Morning light"));
        output.frame.enabled = true;
        output.frame.video = Some(sp_video::Frames::Live(sp_video::LiveFrames::new()));
        film_picture(&mut output, 90);
        let id = add_watched_source(&mut output, "Film");
        output.draw(true);
        come_back(&mut output);
        output.draw_video();
        come_back(&mut output);
        assert_eq!(output.steady.len(), 2, "the window's slide and NDI's are kept");
        Some((output, id))
    }

    /// Every NDI picture under way comes back, and any put off meanwhile.
    fn come_back(output: &mut Output) {
        while output.ndi_waiting() {
            let _ = output.device.poll(wgpu::PollType::wait_indefinitely());
            output.finish_ndi();
        }
    }

    type Late = Vec<Arc<Mutex<Option<bool>>>>;

    /// The NDI pictures under way are late: nothing is said of them until `comes`.
    fn hold_back(output: &mut Output) -> Late {
        let _ = output.device.poll(wgpu::PollType::wait_indefinitely());
        assert!(output.ndi_waiting(), "a picture is on its way back");
        let late = |readback: &mut NdiReadback| {
            let done: Arc<Mutex<Option<bool>>> = Arc::default();
            readback.done = done.clone();
            // (However slow the computer is, it isn't given up.)
            readback.asked = Instant::now() + Duration::from_secs(3600);
            done
        };
        output.ndi_pending.iter_mut().map(late).collect()
    }

    /// They come back, or are lost, and the screens' thread looks (`Wait::NdiBack`).
    fn comes(output: &mut Output, late: &Late, back: bool) {
        for done in late {
            *done.lock().unwrap() = Some(back);
        }
        output.round.begin();
        output.finish_ndi();
        output.end_round();
    }

    /// The picture under way to a source; `None` when none was painted for it.
    fn ndi_picture(output: &Output, id: Uuid) -> Option<Vec<u8>> {
        let _ = output.device.poll(wgpu::PollType::wait_indefinitely());
        let readback = output.ndi_pending.iter().find(|readback| readback.ids.contains(&id))?;
        Some(readback.buffer.slice(..).get_mapped_range().expect("the copy is made").to_vec())
    }

    /// Whether two pictures show the same: a slide kept in a texture may round otherwise.
    fn alike(one: &Option<Vec<u8>>, other: &Option<Vec<u8>>) -> bool {
        match (one, other) {
            (Some(one), Some(other)) => one.iter().zip(other).all(|(one, other)| one.abs_diff(*other) <= 8),
            (one, other) => one.is_none() && other.is_none(),
        }
    }

    /// What a whole drawing gives a source now.
    fn drawn_whole(output: &mut Output, id: Uuid) -> Option<Vec<u8>> {
        come_back(output);
        output.draw(false);
        ndi_picture(output, id)
    }

    /// The defect: a video's picture that came while an NDI picture was on its way back had
    /// everything drawn again when it was back, and the slides kept over the video were let
    /// go, which made the next copy late too: on a 2015 iMac nearly every picture for seconds.
    #[test]
    fn a_videos_pictures_put_off_for_ndi_leave_the_slides_kept_over_it() {
        let test = "a_videos_pictures_put_off_for_ndi_leave_the_slides_kept_over_it";
        let Some((mut output, id)) = film_on_ndi(test) else { return };
        film_picture(&mut output, 100);
        output.draw_video();
        let (late, before) = (hold_back(&mut output), ndi_picture(&output, id));
        for grey in [120, 140, 160] {
            film_picture(&mut output, grey);
            output.draw_video();
            assert!(output.ndi_put_off);
        }
        let paints = output.painter.paints();
        comes(&mut output, &late, true);
        assert_eq!(output.steady.len(), 2, "the slides kept over the video stay");
        assert_eq!(output.painter.paints() - paints, 1, "only NDI's picture is painted");
        let came = ndi_picture(&output, id);
        assert!(came.is_some() && !alike(&came, &before));
        assert!(alike(&came, &drawn_whole(&mut output, id)), "it is the newest picture");
    }

    /// The copy is back as a drawing for something else that moves begins (a camera's picture, say):
    /// the video's picture put off is drawn all the same.
    #[test]
    fn a_videos_picture_put_off_for_ndi_is_drawn_when_the_next_drawing_is_not_the_videos() {
        let test = "a_videos_picture_put_off_for_ndi_is_drawn_when_the_next_drawing_is_not_the_videos";
        let Some((mut output, id)) = film_on_ndi(test) else { return };
        film_picture(&mut output, 100);
        output.draw_video();
        let late = hold_back(&mut output);
        film_picture(&mut output, 200);
        output.draw_video();
        assert!(output.ndi_owes_only_film());
        for done in &late {
            *done.lock().unwrap() = Some(true);
        }
        output.video_changed = false;
        output.draw_video();
        let came = ndi_picture(&output, id);
        assert!(came.is_some(), "the video's picture is under way");
        assert!(alike(&came, &drawn_whole(&mut output, id)), "and it is the newest");
    }

    /// Anything else asked for while an NDI picture is on its way back, between two pictures of the
    /// video that are put off as well: all is drawn when it is back, and NDI shows the change.
    #[test]
    fn any_other_change_put_off_between_a_videos_pictures_is_drawn_whole_for_ndi() {
        let test = "any_other_change_put_off_between_a_videos_pictures_is_drawn_whole_for_ndi";
        type Change = fn(&mut Output, Uuid);
        let changes: [(&str, Change); 11] = [
            ("another slide", |output, _| {
                output.frame.slide = Some(slide_saying("Evening"));
                output.draw(true);
            }),
            ("a Clear of the words", |output, _| {
                output.frame.slide = None;
                output.draw(true);
            }),
            ("a Clear of everything", |output, _| {
                (output.frame.slide, output.frame.video, output.video_picture) = (None, None, None);
                output.draw(true);
            }),
            ("a message", |output, _| {
                output.overlay.message = Some(("Come in".to_owned(), Default::default()));
                output.draw(false);
            }),
            ("a prop", |output, _| {
                output.overlay.props.push(Slide::clone(&slide_saying("A prop")));
                output.draw(false);
            }),
            ("a value in the words", |output, id| {
                output.frame.slide = Some(slide_saying("Forty-two"));
                output.steady.retain(|steady| steady.id != id);
                let screens = HashSet::from([id]);
                output.draw_with(false, Which::Only { screens: &screens, audience: false, stage: false });
            }),
            ("the screen switched off", |output, id| {
                output.dark.push(id);
                output.draw(false);
            }),
            ("the screen's look", |output, id| {
                let look = crate::screens::Look { mask: [400.0, 0.0, 0.0, 0.0], ..Default::default() };
                output.looks = vec![(id, look)];
                output.draw(false);
            }),
            ("another video", |output, _| {
                output.frame.video = Some(sp_video::Frames::Live(sp_video::LiveFrames::new()));
                film_picture(output, 200);
                output.draw(true);
            }),
            ("a window of another size", |output, _| {
                output.resize(output.targets[0].id, 80, 45);
                output.draw(false);
            }),
            ("a picture that was read", |output, _| output.picture_read()),
        ];
        for (what, change) in changes {
            let Some((mut output, id)) = film_on_ndi(test) else { return };
            film_picture(&mut output, 100);
            output.draw_video();
            let late = hold_back(&mut output);
            film_picture(&mut output, 110);
            output.draw_video();
            assert!(output.ndi_owes_only_film(), "{what}: only the video's picture is put off");
            change(&mut output, id);
            assert!(!output.ndi_owes_only_film(), "{what}");
            if output.frame.video.is_some() {
                film_picture(&mut output, 120);
                output.draw_video();
                assert!(!output.ndi_owes_only_film(), "{what}: the video's next picture doesn't hide it");
            }
            comes(&mut output, &late, true);
            assert!(output.steady.is_empty(), "{what}: all is drawn");
            let came = ndi_picture(&output, id);
            assert!(alike(&came, &drawn_whole(&mut output, id)), "{what}: NDI shows it");
        }
    }

    /// The words are cleared between two pictures of the video that are put off: the next picture
    /// NDI is given is the video alone.
    #[test]
    fn words_cleared_between_a_videos_pictures_put_off_are_gone_from_ndis_next_picture() {
        let test = "words_cleared_between_a_videos_pictures_put_off_are_gone_from_ndis_next_picture";
        let Some((mut output, id)) = film_on_ndi(test) else { return };
        let plain = |picture: &[u8]| picture.iter().zip(&picture[4..]).all(|(one, next)| one.abs_diff(*next) <= 2);
        film_picture(&mut output, 100);
        output.draw_video();
        let late = hold_back(&mut output);
        assert!(!plain(&ndi_picture(&output, id).expect("a picture")), "the words are there");
        film_picture(&mut output, 110);
        output.draw_video();
        output.frame.slide = None;
        output.draw(true);
        film_picture(&mut output, 120);
        output.draw_video();
        comes(&mut output, &late, true);
        assert!(plain(&ndi_picture(&output, id).expect("a picture")), "the words are gone");
    }

    /// A slide that fades in between two pictures of the video put off: NDI ends on the new slide.
    #[test]
    fn a_fade_that_begins_while_a_videos_picture_is_put_off_ends_on_the_new_slide_for_ndi() {
        let test = "a_fade_that_begins_while_a_videos_picture_is_put_off_ends_on_the_new_slide_for_ndi";
        let Some((mut output, id)) = film_on_ndi(test) else { return };
        film_picture(&mut output, 100);
        output.draw_video();
        let late = hold_back(&mut output);
        film_picture(&mut output, 110);
        output.draw_video();
        output.frame.slide = Some(slide_saying("Evening"));
        output.look = sp_model::Transition { seconds: 0.2, ..sp_model::Transition::default() };
        output.draw(true);
        assert!(output.fading.is_some() && !output.ndi_owes_only_film());
        comes(&mut output, &late, true);
        let (began, mut last) = (Instant::now(), None);
        while output.fading.is_some() || output.ndi_waiting() || output.ndi_after_fade.is_some() {
            last = ndi_picture(&output, id).or(last);
            if output.fading.is_some() {
                output.step_fade();
            } else {
                output.finish_ndi();
                output.draw_again_if_due();
            }
            assert!(began.elapsed() < Duration::from_secs(20), "the fade ends");
        }
        assert!(alike(&last, &drawn_whole(&mut output, id)));
    }

    /// A picture lost on its way back while the video's next was put off: all is drawn once more.
    #[test]
    fn an_ndi_picture_lost_while_a_videos_picture_is_put_off_has_all_drawn_again() {
        let test = "an_ndi_picture_lost_while_a_videos_picture_is_put_off_has_all_drawn_again";
        let Some((mut output, _)) = film_on_ndi(test) else { return };
        output.draw_video();
        let late = hold_back(&mut output);
        output.draw_video();
        assert!(output.ndi_owes_only_film());
        comes(&mut output, &late, false);
        assert!(output.ndi_waiting() && output.steady.is_empty());
    }

    /// The time on a stage screen sent over NDI: a drawing put off for the video's picture alone
    /// doesn't draw it, so a second that begins meanwhile is owed, and then drawn with all.
    #[test]
    fn the_stages_clock_on_ndi_goes_on_while_a_videos_pictures_are_put_off() {
        let test = "the_stages_clock_on_ndi_goes_on_while_a_videos_pictures_are_put_off";
        let Some((mut output, _)) = film_on_ndi(test) else { return };
        let stage = add_watched_source(&mut output, "Stage");
        output.stage = vec![(stage, Arc::new(Theme::builtin()))];
        output.stage_on = true;
        output.draw(false);
        let late = hold_back(&mut output);
        // (Drawn within the second: one that begins just then would be drawn with it.)
        let began = Instant::now();
        while !output.ndi_owes_only_film() {
            output.ndi_dirty = None;
            output.seconds.ndi = second_now();
            output.draw_video();
            assert!(began.elapsed() < Duration::from_secs(20), "only the video's picture is put off");
        }
        // As if a second had begun since.
        output.seconds = SecondsDrawn::default();
        assert!(output.ndi_clock_owed());
        output.draw_video();
        assert!(!output.ndi_owes_only_film() && !output.ndi_clock_owed(), "the drawing put off draws it");
        comes(&mut output, &late, true);
        assert!(ndi_picture(&output, stage).is_some() && output.seconds.ndi != 0);
    }

    fn seen(wanted: bool, alone: bool) -> NdiSeen {
        NdiSeen { id: Uuid::new_v4(), wanted, alone, key_of: None, unwatched: !wanted, stage: false, arrivals: 0 }
    }

    /// Who is sent each picture as it is, picture by picture.
    fn fills(groups: &[NdiGroup]) -> Vec<Vec<Uuid>> {
        groups.iter().map(|group| group.fills.clone()).collect()
    }

    #[test]
    fn an_ndi_key_rides_with_its_fills_picture_whoever_is_watching() {
        let (fill, other) = (seen(true, true), seen(true, false));
        let key = NdiSeen { key_of: Some(fill.id), ..seen(true, true) };
        // One picture for the fill, sent as it is to the fill and as a key to the key; the
        // others share theirs. The key is never drawn on its own.
        let groups = ndi_groups(&[key, other, fill]);
        assert_eq!(
            groups,
            vec![
                NdiGroup { of: fill.id, fills: vec![fill.id], keys: vec![key.id] },
                NdiGroup { of: other.id, fills: vec![other.id], keys: vec![] },
            ]
        );
        // Nobody watching the fill: its picture is still drawn, for the key alone.
        let unwatched = NdiSeen { wanted: false, unwatched: true, ..fill };
        assert_eq!(ndi_groups(&[unwatched, key]), vec![NdiGroup { of: fill.id, fills: vec![], keys: vec![key.id] }]);
        // Nobody watching the key: the fill goes alone; nobody watching either: nothing.
        let unwatched_key = NdiSeen { wanted: false, unwatched: true, ..key };
        assert_eq!(fills(&ndi_groups(&[fill, unwatched_key])), vec![vec![fill.id]]);
        assert!(ndi_groups(&[unwatched, unwatched_key]).is_empty());
        // A key whose fill is not on NDI has its own picture (black, `scene_for` draws it).
        let lone_key = NdiSeen { key_of: None, ..key };
        assert_eq!(ndi_groups(&[lone_key]), vec![NdiGroup { of: key.id, fills: vec![key.id], keys: vec![] }]);
    }

    #[test]
    fn a_see_through_screen_leaves_out_the_media_and_the_themes_backgrounds_and_keeps_the_rest() {
        let mut theme = Theme::builtin();
        theme.background = Some(sp_model::Rgba::rgb(0, 0, 90));
        theme.background_picture = Some("hills.jpg".to_owned());
        let theme = Arc::new(theme);
        let mut own = Theme::builtin();
        own.background = Some(sp_model::Rgba::rgb(90, 0, 0));
        let own = Arc::new(own);
        let words = Arc::new(Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), "Light rises")]));
        let message = Arc::new(Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), "Welcome")]));
        let media = Picture::from_rgba(1, 1, vec![9, 9, 9, 255]);
        let shown = Announcement { slide: words.clone(), theme: own.clone(), video: None, on_slide_screens: true };
        let content: Content = (media, Some(words.clone()), Some(message.clone()), theme.clone(), Some(shown));
        let mut kept = Vec::new();
        let (media, slide, over, plain, announcement) =
            see_through_content(content.clone(), false, |t| plain_theme(&mut kept, t));
        assert!(media.is_none(), "the media behind the words would hide the camera");
        // An announcement's video that stands in for the media is the layer's own: it stays,
        // without the layer's black beside it.
        let (media, .., stood) = see_through_content(content, true, |t| plain_theme(&mut kept, t));
        assert!(media.is_some() && stood.is_some_and(|stood| stood.theme.background.is_none()));
        assert!(plain.background.is_none() && plain.background_picture.is_none());
        assert_eq!(plain.templates, theme.templates, "the theme lays the words out as it did");
        let announced = announcement.expect("the announcements stay");
        assert!(announced.theme.background.is_none(), "without the background that covers the screen");
        assert!(Arc::ptr_eq(&announced.slide, &words));
        assert!(slide.is_some_and(|slide| Arc::ptr_eq(&slide, &words)), "the words stay");
        assert!(over.is_some_and(|over| Arc::ptr_eq(&over, &message)), "the props and the message stay");
        // Each theme is copied once and kept; one with no background is used as it is.
        assert_eq!(kept.len(), 2);
        assert!(Arc::ptr_eq(&plain_theme(&mut kept, &theme), &plain));
        let bare = Arc::new(Theme::builtin());
        assert!(Arc::ptr_eq(&plain_theme(&mut kept, &bare), &bare));
        assert_eq!(kept.len(), 2);
        for _ in 0..20 {
            let mut changed = Theme::builtin();
            changed.background = Some(sp_model::Rgba::BLACK);
            plain_theme(&mut kept, &Arc::new(changed));
        }
        assert!(kept.len() <= 8, "only a few are kept");
    }

    #[test]
    fn ndi_sources_nobody_watches_are_told_when_their_picture_goes_out_of_date() {
        let (watched, unwatched) = (seen(true, false), seen(false, false));
        let stage = NdiSeen { stage: true, ..seen(false, true) };
        let failed = NdiSeen { unwatched: false, ..seen(false, false) };
        let all = [watched, unwatched, stage, failed];
        // Receivers coming or going change no picture: nobody is told.
        assert!(ndi_out_of_date(&all, NdiChange::Nothing).is_empty());
        // The time on the stage screens: only a stage screen nobody is watching.
        assert_eq!(ndi_out_of_date(&all, NdiChange::Stage), vec![stage.id]);
        // Anything else: every source nobody is watching; never one somebody is watching, nor
        // one that could not start.
        assert_eq!(ndi_out_of_date(&all, NdiChange::Any), vec![unwatched.id, stage.id]);
        // A drawing put off (a picture was on its way back) counts when the next comes, even
        // if that one changes nothing, or is not drawn because the last receiver has left.
        assert_eq!(NdiChange::Nothing.with(Some(NdiChange::Any)), NdiChange::Any);
        assert_eq!(NdiChange::Nothing.with(Some(NdiChange::Stage)), NdiChange::Stage);
        assert_eq!(NdiChange::Any.with(Some(NdiChange::Nothing)), NdiChange::Any);
        assert_eq!(NdiChange::Stage.with(None), NdiChange::Stage);
        assert_eq!(ndi_out_of_date(&all, NdiChange::Nothing.with(Some(NdiChange::Any))), vec![unwatched.id, stage.id]);
    }

    #[test]
    fn an_ndi_picture_on_its_way_back_does_not_go_to_a_source_nobody_watches_any_more() {
        let (watched, left, failed) = (seen(true, false), seen(false, false), seen(false, false));
        let gone = Uuid::new_v4();
        let mut ids = vec![watched.id, left.id, gone, failed.id];
        // The sources no picture is wanted for are taken out and given, to be told that the
        // picture they have is out of date; one switched off meanwhile is left (nothing is
        // handed to it anyway), and the one still watched keeps its picture.
        assert_eq!(ndi_strip(&mut ids, &[watched, left, failed]), vec![left.id, failed.id]);
        assert_eq!(ids, vec![watched.id, gone]);
        assert!(ndi_strip(&mut ids, &[watched, left, failed]).is_empty(), "once");
    }

    #[test]
    fn only_a_sources_first_receivers_have_the_ndi_pictures_drawn() {
        let (one, two) = (seen(true, false), seen(true, false));
        let drawn = |source: NdiSeen| (source.id, source.arrivals);
        // The first receivers of a source not drawn for: draw.
        assert!(ndi_count_needs_drawing(&[one, two], &[drawn(one)], false));
        assert!(ndi_count_needs_drawing(&[one], &[], false));
        // More receivers, or fewer, of sources already drawn for: nothing to draw.
        assert!(!ndi_count_needs_drawing(&[one, two], &[drawn(one), drawn(two)], false));
        // The last receiver leaving: nothing to draw...
        let left = seen(false, false);
        assert!(!ndi_count_needs_drawing(&[one, left], &[drawn(one), drawn(left)], false));
        assert!(!ndi_count_needs_drawing(&[left], &[drawn(left)], false));
        // ...unless a picture was owed, which that drawing puts an end to.
        assert!(ndi_count_needs_drawing(&[left], &[drawn(left)], true));
        assert!(ndi_count_needs_drawing(&[one], &[drawn(one)], true));
        // Receivers left and others came between two looks: the count is what it was, but
        // the source let its picture go when they left, and is drawn for again.
        let back = NdiSeen { arrivals: one.arrivals + 1, ..one };
        assert!(ndi_count_needs_drawing(&[back, two], &[drawn(one), drawn(two)], false));
        assert!(!ndi_count_needs_drawing(&[back, two], &[drawn(back), drawn(two)], false));
    }

    #[test]
    fn an_ndi_picture_lost_is_owed_only_to_sources_still_watched() {
        let (watched, left, other) = (seen(true, false), seen(false, false), seen(true, false));
        let all = [watched, left, other];
        assert!(ndi_lost_is_owed(&[watched.id, left.id], &all));
        assert!(!ndi_lost_is_owed(&[left.id], &all), "its receivers have left: nobody is told, nothing is drawn");
        assert!(!ndi_lost_is_owed(&[Uuid::new_v4()], &all), "its source was switched off");
        assert!(!ndi_lost_is_owed(&[], &all));
    }

    /// One drawing of the NDI pictures, of which one was lost or none, as `send_ndi` and
    /// `finish_ndi` tell it; true when the pictures are to be drawn once more now.
    fn ndi_drawing(lost: &mut Lost, loses: bool, now: Instant) -> bool {
        lost.painting();
        if loses {
            lost.one_lost();
        }
        lost.drawing_back(now)
    }

    #[test]
    fn an_ndi_picture_lost_is_drawn_once_more_then_every_few_seconds_and_told_until_one_comes_back() {
        let now = Instant::now();
        let mut lost = Lost::default();
        // A drawing that comes back whole: nothing to do or tell.
        assert!(!ndi_drawing(&mut lost, false, now));
        assert_eq!(lost, Lost::default());
        // A picture lost: drawn once more at once, and nothing said yet (it is being put right).
        assert!(ndi_drawing(&mut lost, true, now));
        assert!(lost.owed());
        assert_eq!((worst_undrawn([lost.told()]), lost.again_at), (None, None));
        // Lost again: the operator is told, and it is drawn again in five seconds, not now.
        assert!(!ndi_drawing(&mut lost, true, now));
        assert_eq!(worst_undrawn([lost.told()]), Some(Undrawn::Failed));
        assert_eq!(lost.again_at, Some(now + GIVEN_UP_AGAIN_AFTER));
        assert!(!lost.take_due(now + GIVEN_UP_AGAIN_AFTER / 2));
        assert!(lost.take_due(now + GIVEN_UP_AGAIN_AFTER));
        assert!(!lost.take_due(now + GIVEN_UP_AGAIN_AFTER), "due once");
        // Painting again (that try, or a new slide) does not take the warning away: only a
        // picture handed over does.
        lost.painting();
        assert_eq!(worst_undrawn([lost.told()]), Some(Undrawn::Failed));
        // The drawing comes back whole: all is well, and the next loss is drawn once more.
        assert!(!lost.drawing_back(now));
        assert_eq!(lost, Lost::default());
        assert!(ndi_drawing(&mut lost, true, now));
        // Another drawing that paints while one is to be drawn again takes its place.
        assert!(!ndi_drawing(&mut lost, true, now));
        assert!(lost.again_at.is_some());
        lost.painting();
        assert_eq!(lost.again_at, None);
    }

    /// Two pictures to a drawing (a screen with its own look, and the one the others share),
    /// and one of them is lost every time while the other comes back.
    #[test]
    fn one_ndi_picture_lost_every_time_beside_one_that_comes_back_is_not_drawn_without_end() {
        let now = Instant::now();
        let mut lost = Lost::default();
        let at_once = (0..100).filter(|_| ndi_drawing(&mut lost, true, now)).count();
        assert_eq!(at_once, 1, "drawn once more at once, and never again at once");
        assert_eq!(worst_undrawn([lost.told()]), Some(Undrawn::Failed), "the operator is told throughout");
        assert_eq!(lost.again_at, Some(now + GIVEN_UP_AGAIN_AFTER), "and it is drawn again now and then");
    }

    #[test]
    fn the_switch_for_losing_ndi_pictures_takes_a_count_and_a_place() {
        assert_eq!(PretendLost::parse("3"), Some(PretendLost { left: 3, place: None }));
        assert_eq!(PretendLost::parse(" 40 @ 2 "), Some(PretendLost { left: 40, place: Some(1) }));
        for bad in ["", "x", "-1", "3@", "3@0", "3@x", "@2", "1@2@3", "4294967296"] {
            assert_eq!(PretendLost::parse(bad), None, "{bad:?}");
        }
        // Any picture, three times.
        let mut any = PretendLost::parse("3").unwrap();
        assert_eq!([0, 1, 0, 1].map(|place| any.takes(place)), [true, true, true, false]);
        // Only the first picture of each drawing, twice: the second always comes back.
        let mut first = PretendLost::parse("2@1").unwrap();
        assert_eq!([0, 1, 0, 1, 0, 1].map(|place| first.takes(place)), [true, false, true, false, false, false]);
    }

    /// As it was, a copy nothing was ever said of was waited for until the app was started
    /// again, and no newer picture was drawn for NDI or DeckLink meanwhile.
    #[test]
    fn a_copy_back_nothing_is_said_of_is_not_waited_for_without_end() {
        // Asked for a moment ago, its answer still to come: waited for, as long as a slow
        // computer may take over it.
        assert_eq!(readback_unanswered(true, Duration::from_millis(15)), None);
        assert_eq!(readback_unanswered(true, Duration::from_millis(1500)), None);
        // Its answer let go without being given: none can come, however lately it was asked for.
        assert_eq!(readback_unanswered(false, Duration::ZERO), Some(Unanswered::Dropped));
        assert_eq!(readback_unanswered(false, Duration::from_secs(9)), Some(Unanswered::Dropped));
        // Nothing said for too long, though something still holds the answer.
        assert_eq!(readback_unanswered(true, READBACK_GIVEN_UP_AFTER), Some(Unanswered::TooLong));
        assert_eq!(readback_unanswered(true, Duration::from_secs(60)), Some(Unanswered::TooLong));
        // Given up before the pictures would be drawn again anyway after a loss.
        assert!(READBACK_GIVEN_UP_AFTER < GIVEN_UP_AGAIN_AFTER);
    }

    /// How `finish_ndi` tells an answer that was dropped from one still to come: the answer
    /// alone holds the other end of the flag it sets.
    #[test]
    fn an_answer_let_go_without_being_given_leaves_nothing_holding_its_flag() {
        let answer_for = |done: &Arc<Mutex<Option<bool>>>| -> Box<dyn FnOnce(bool)> {
            let flag = done.clone();
            Box::new(move |worked| {
                if let Ok(mut flag) = flag.lock() {
                    *flag = Some(worked);
                }
            })
        };
        let look = |done: &Arc<Mutex<Option<bool>>>| {
            let coming = Arc::strong_count(done) > 1;
            (coming, done.lock().ok().and_then(|done| *done))
        };
        // Still to come.
        let done: Arc<Mutex<Option<bool>>> = Arc::default();
        let answer = answer_for(&done);
        assert_eq!(look(&done), (true, None));
        // Given: said, and the flag is the read-back's alone.
        answer(true);
        assert_eq!(look(&done), (false, Some(true)));
        // Dropped: nothing said, and nothing left to say it.
        let done: Arc<Mutex<Option<bool>>> = Arc::default();
        drop(answer_for(&done));
        assert_eq!(look(&done), (false, None));
        assert_eq!(readback_unanswered(false, Duration::from_millis(9)), Some(Unanswered::Dropped));
    }

    #[test]
    fn the_log_says_how_long_a_copy_back_was_waited_for_and_what_became_of_it() {
        let ms = Duration::from_millis;
        assert_eq!(
            unanswered_words(Unanswered::Dropped, ms(12), true, 0),
            "The answer to an NDI picture's copy back from the GPU was dropped, 12 ms on; the picture was there, \
             and was sent"
        );
        assert_eq!(
            unanswered_words(Unanswered::TooLong, ms(2003), true, 0),
            "Nothing was said of an NDI picture's copy back from the GPU in 2003 ms; the picture was there, and \
             was sent"
        );
        assert_eq!(
            unanswered_words(Unanswered::TooLong, ms(2003), false, 4),
            "Nothing was said of an NDI picture's copy back from the GPU in 2003 ms; the picture was not there \
             yet: still waited for (4 more since the last such line)"
        );
        assert_eq!(
            unanswered_words(Unanswered::Dropped, ms(40), false, 0),
            "The answer to an NDI picture's copy back from the GPU was dropped, 40 ms on; the picture was not \
             there: given up, and drawn again"
        );
    }

    /// A copy still being copied after two seconds was taken back and its picture lost: on a
    /// computer whose copies take that long, every one went the same way and NDI never showed
    /// a new picture.
    #[test]
    fn a_copy_back_only_slow_is_waited_for_and_one_whose_answer_was_dropped_is_not() {
        // In its buffer: sent, whatever became of the answer.
        assert_eq!(after_unanswered(Unanswered::Dropped, true), Some(true));
        assert_eq!(after_unanswered(Unanswered::TooLong, true), Some(true));
        // Its answer dropped, and not there: none can come, so it is lost and drawn again.
        assert_eq!(after_unanswered(Unanswered::Dropped, false), Some(false));
        // Nothing said for two seconds, not there, and its answer still to come: still being
        // copied, so waited for on.
        assert_eq!(after_unanswered(Unanswered::TooLong, false), None);
    }

    /// A set-up that met other work on the GPU and worked at its next try left no trace in
    /// the log, and each such try is when the graphics library drops answers.
    #[test]
    fn the_log_says_each_set_up_of_a_surface_that_met_other_work_on_the_gpu() {
        assert_eq!(
            set_up_raced_words(1, true, (2560, 1440), 0),
            "A window's surface (2560x1440) met other work on the GPU as it was set up, 1 try over; the next try \
             worked"
        );
        assert_eq!(
            set_up_raced_words(4, false, (1920, 1080), 0),
            "A window's surface (1920x1080) met other work on the GPU as it was set up, 4 tries over; trying again"
        );
        assert!(
            set_up_raced_words(2, true, (800, 600), 57)
                .ends_with(", 2 tries over; the next try worked (57 more such tries since the last such line)")
        );
    }

    #[test]
    fn a_panic_starts_the_screens_over_and_one_before_they_drew_again_takes_what_is_on_screen_off() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        // Once: started over with what is on screen. Again before a drawing of every screen
        // ran to its end: what is on screen is taken off.
        let mut restarts = Restarts::default();
        assert_eq!(restarts.another(at(0), true, false, false), After::Again);
        assert_eq!(restarts.another(at(1), false, false, false), After::TakenOff);
        // The very first panic is never taken for the slide's, drawn yet or not.
        assert_eq!(Restarts::default().another(at(0), false, false, false), After::Again);
        // A slide up for minutes, and two faults that have nothing to do with it: the screens
        // drew it between them, so it stays.
        let mut restarts = Restarts::default();
        assert_eq!(restarts.another(at(0), true, false, false), After::Again);
        assert_eq!(restarts.another(at(100), true, false, false), After::Again);
        assert_eq!(restarts.another(at(200), true, false, false), After::Again);
        // A video with one bad picture in every loop, twenty seconds apart, drawn between: taken
        // off at the third within the minute, never held.
        let mut restarts = Restarts::default();
        assert_eq!(restarts.another(at(0), true, false, false), After::Again);
        assert_eq!(restarts.another(at(20), true, false, false), After::Again);
        assert_eq!(restarts.another(at(40), true, false, false), After::TakenOff);
        // Panics a minute apart or more, each drawn after: every one starts over.
        let mut restarts = Restarts::default();
        for panic in 0..10 {
            assert_eq!(restarts.another(at(panic * 60), true, false, false), After::Again, "panic {panic}");
        }
    }

    #[test]
    fn two_panics_during_fades_count_even_across_successful_draws_and_other_panics() {
        let now = Instant::now();
        let mut restarts = Restarts::default();
        assert_eq!(restarts.another(now, true, false, true), After::Again);
        assert_eq!(restarts.another(now + RESTARTS_WITHIN, true, false, false), After::Again);
        assert_eq!(restarts.fade_panics, 1);
        assert_eq!(restarts.another(now + RESTARTS_WITHIN * 2, true, false, true), After::Again);
        assert_eq!(restarts.fade_panics, 2);
        assert_eq!(restarts.another(now + RESTARTS_WITHIN * 3, true, false, false), After::Again);
        assert_eq!(restarts.fade_panics, 2);
    }

    #[test]
    fn only_panics_with_nothing_on_screen_stop_the_drawing_at_the_third_in_a_minute() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut restarts = Restarts::default();
        assert_eq!(restarts.another(at(0), true, false, false), After::Again);
        assert_eq!(restarts.another(at(1), false, false, false), After::TakenOff);
        // With nothing on screen it can't be the slide: counted, and the third stops it,
        // whether a drawing ran to its end between them or not.
        assert_eq!(restarts.another(at(2), false, true, false), After::StillOff);
        assert_eq!(restarts.another(at(3), true, true, false), After::StillOff);
        assert_eq!(restarts.another(at(4), false, true, false), After::Held);
        // Nothing on screen from the start (no slide shown yet): the same count.
        let mut restarts = Restarts::default();
        assert_eq!(restarts.another(at(0), true, true, false), After::StillOff);
        assert_eq!(restarts.another(at(1), true, true, false), After::StillOff);
        assert_eq!(restarts.another(at(2), true, true, false), After::Held);
        // Over a minute apart they never add up.
        let mut restarts = Restarts::default();
        for panic in 0..10 {
            assert_eq!(restarts.another(at(panic * 60), true, true, false), After::StillOff, "panic {panic}");
        }
        // Something shown between them: the count starts over, and that is taken off in its turn
        // (the third panic within the minute), not held.
        let mut restarts = Restarts::default();
        assert_eq!(restarts.another(at(0), true, true, false), After::StillOff);
        assert_eq!(restarts.another(at(1), true, true, false), After::StillOff);
        assert_eq!(restarts.another(at(2), true, false, false), After::TakenOff);
        assert_eq!(restarts.another(at(3), true, true, false), After::StillOff);
        assert_eq!(restarts.another(at(4), true, true, false), After::StillOff);
        assert_eq!(restarts.another(at(5), true, true, false), After::Held);
    }

    /// A frame with this slide on it, for the tests of what is taken off.
    #[test]
    fn the_picture_kept_of_a_video_that_left_goes_only_when_the_video_changes() {
        assert_eq!(left_when_told(true, true), Left::Stays);
        assert_eq!(left_when_told(true, false), Left::Stays);
        assert_eq!(left_when_told(false, true), Left::Kept);
        assert_eq!(left_when_told(false, false), Left::LetGo);
    }

    #[test]
    fn a_box_is_turned_on_the_processor_only_for_planes_in_display_memory_under_its_painter() {
        assert!(turned_on_processor(true, true));
        assert!(!turned_on_processor(true, false));
        assert!(!turned_on_processor(false, true));
        assert!(!turned_on_processor(false, false));
    }

    /// What a frame holds behind its slide is set aside whole for a video that stands in for
    /// it, and comes back as it was.
    #[test]
    fn what_is_behind_the_slide_is_set_aside_for_a_stand_in_and_put_back_as_it_was() {
        let picture = |shade: u8| Picture::from_rgba(1, 1, vec![shade, 0, 0, 255]).unwrap();
        let (behind, still) = (picture(200), picture(20));
        let slow = sp_model::Transition { seconds: 2.5, ..sp_model::Transition::default() };
        let told = Frame {
            media: Some(behind.clone()),
            media_fit: sp_model::ImageFit::Fit,
            ndi_media: Some("Camera".to_owned()),
            media_transition: slow,
            ..frame_with(&slide_saying("Welcome"))
        };
        let mut frame = told.clone();
        let aside = SetAside::take(&mut frame, None, Some(still.clone()), sp_model::ImageFit::Fill);
        // The stand-in's still and fit are in the frame; it goes on by the transition set for
        // everything; the slide and all the rest are untouched.
        assert!(frame.media.as_ref().is_some_and(|media| media.same(&still)));
        assert_eq!(frame.media_fit, sp_model::ImageFit::Fill);
        assert_eq!(frame.ndi_media, None);
        assert_eq!(frame.media_transition, frame.usual);
        assert_eq!(frame.slide, told.slide);
        aside.put_back(&mut frame);
        assert!(frame.media.as_ref().is_some_and(|media| media.same(&behind)));
        assert_eq!(frame.media_fit, sp_model::ImageFit::Fit);
        assert_eq!(frame.ndi_media.as_deref(), Some("Camera"));
        assert_eq!(frame.media_transition, slow);
        assert_eq!(frame.slide, told.slide);
    }

    fn frame_with(slide: &Arc<Slide>) -> Frame {
        let show = sp_engine::Show::new(Vec::new());
        Frame { slide: Some(slide.clone()), ..frame_of(&show, sp_model::Transition::default()) }
    }

    fn slide_saying(words: &str) -> Arc<Slide> {
        Arc::new(crate::messages::slide(words, crate::messages::Look::Centre))
    }

    #[test]
    fn the_window_clears_only_the_layers_that_still_hold_what_was_taken_off() {
        use sp_engine::Layer;
        let (bad, next) = (slide_saying("Bad"), slide_saying("Next"));
        let media = Picture::from_rgba(1, 1, vec![9, 9, 9, 255]).expect("a picture");
        let prop = (*slide_saying("Prop")).clone();
        let message = Some(("Welcome".to_owned(), crate::messages::Look::Centre));
        let on = Frame { media: Some(media.clone()), ..frame_with(&bad) };
        let over = Overlay { props: vec![prop.clone()], message: message.clone(), ..Overlay::default() };
        let taken = TakenOff::of(&on, None, &over);
        let sent = |frame: &Frame, overlay: &Overlay| LastSent {
            frame: Some(frame.clone()),
            announcement: None,
            overlay: overlay.clone(),
        };
        // Nothing changed in the window since: all of it is cleared there too.
        assert_eq!(taken.layers(&sent(&on, &over)), [Layer::Slides, Layer::Media, Layer::Props, Layer::Messages]);
        // Next pressed while the screens were starting over: that slide stays.
        let stepped = Frame { slide: Some(next.clone()), ..on.clone() };
        assert_eq!(taken.layers(&sent(&stepped, &over)), [Layer::Media, Layer::Props, Layer::Messages]);
        // Another picture put behind the slide that was taken off: the slide is cleared, the
        // new picture stays.
        let other =
            Frame { media: Some(Picture::from_rgba(1, 1, vec![1, 2, 3, 255]).expect("a picture")), ..on.clone() };
        assert_eq!(taken.layers(&sent(&other, &over)), [Layer::Slides, Layer::Props, Layer::Messages]);
        // Another message put on, the prop taken off by the operator meanwhile.
        let said =
            Overlay { message: Some(("Car lights".to_owned(), crate::messages::Look::Centre)), ..Overlay::default() };
        assert_eq!(taken.layers(&sent(&on, &said)), [Layer::Slides, Layer::Media]);
        // The words hidden on the slide that was taken off: still that slide.
        let hidden = Frame { words_hidden: true, ..on.clone() };
        assert!(taken.layers(&sent(&hidden, &over)).contains(&Layer::Slides));
        // Another theme version over the same slide is another thing on screen.
        let versioned = Frame { version: Some(Uuid::from_u128(4)), ..on.clone() };
        assert!(!taken.layers(&sent(&versioned, &over)).contains(&Layer::Slides));
        // Nothing was on a layer: nothing of it is cleared, whatever is there now.
        let nothing = TakenOff::of(&on.emptied(), None, &Overlay::default());
        assert!(nothing.layers(&sent(&on, &over)).is_empty());
        // An announcement, by its slide.
        let notice = Announcement { slide: bad.clone(), theme: on.theme.clone(), video: None, on_slide_screens: true };
        let taken = TakenOff::of(&on.emptied(), Some(&notice), &Overlay::default());
        let with = |id| LastSent { frame: None, announcement: id, overlay: Overlay::default() };
        assert_eq!(taken.layers(&with(Some(bad.id))), [Layer::Announcements]);
        assert!(taken.layers(&with(Some(next.id))).is_empty() && taken.layers(&with(None)).is_empty());
    }

    /// An NDI source on the Media layer is taken off as a picture is: the screens start over
    /// without it, and the window clears the layer while it still holds that source.
    #[test]
    fn an_ndi_source_on_the_media_layer_is_taken_off_as_a_picture_is() {
        use sp_engine::Layer;
        let bad = slide_saying("Bad");
        let camera = |name: &str| Frame { ndi_media: Some(name.to_owned()), ..frame_with(&bad) };
        let on = camera("PC (Camera)");
        assert!(on.emptied().ndi_media.is_none(), "the screens start over without it");
        let taken = TakenOff::of(&on, None, &Overlay::default());
        let sent = |frame: Frame| LastSent { frame: Some(frame), announcement: None, overlay: Overlay::default() };
        assert_eq!(taken.layers(&sent(on.clone())), [Layer::Slides, Layer::Media]);
        // Another source put on meanwhile stays.
        assert_eq!(taken.layers(&sent(camera("PC (Wide)"))), [Layer::Slides]);
        // The slide alone was on: the Media layer isn't touched.
        let words = TakenOff::of(&Frame { ndi_media: None, ..on.clone() }, None, &Overlay::default());
        assert_eq!(words.layers(&sent(on)), [Layer::Slides]);
    }

    #[test]
    fn what_was_taken_off_is_left_off_when_sent_again_until_something_else_takes_its_place() {
        let (bad, next) = (slide_saying("Bad"), slide_saying("Next"));
        let media = Picture::from_rgba(1, 1, vec![9, 9, 9, 255]).expect("a picture");
        let on = Frame { media: Some(media.clone()), ..frame_with(&bad) };
        let prop = (*slide_saying("Prop")).clone();
        let message = Some(("Welcome".to_owned(), crate::messages::Look::Centre));
        let over = Overlay {
            props: vec![prop.clone()],
            message: message.clone(),
            copyright: Some("Words: someone".to_owned()),
            stage_message: Some("Two minutes".to_owned()),
            ..Overlay::default()
        };
        // The operator starts a picture behind the slide while the screens start over: the
        // window sends the frame again, with the slide they could not draw. It is left off, and
        // the new picture goes on.
        let mut taken = TakenOff::of(&on, None, &over);
        let behind = Picture::from_rgba(1, 1, vec![1, 2, 3, 255]).expect("a picture");
        let mut sent = Frame { media: Some(behind.clone()), ..on.clone() };
        assert!(taken.leave_off_show(&mut sent));
        assert!(sent.slide.is_none() && sent.media.as_ref().is_some_and(|picture| picture.same(&behind)));
        // The words hidden on it then: the slide is left off still. The picture that was taken
        // off may come back: another had taken its place, so showing it again is the operator's.
        let mut sent = Frame { words_hidden: true, ..on.clone() };
        assert!(taken.leave_off_show(&mut sent));
        assert!(sent.slide.is_none() && sent.media.is_some());
        // Sent again with nothing changed since the take-off, both are left off.
        let mut taken = TakenOff::of(&on, None, &over);
        let mut sent = Frame { words_hidden: true, ..on.clone() };
        assert!(taken.leave_off_show(&mut sent));
        assert!(sent.slide.is_none() && sent.media.is_none());
        // Another slide: it goes on, and from then on the first may be shown again (the operator
        // went back to it).
        let mut sent = Frame { media: None, ..frame_with(&next) };
        assert!(!taken.leave_off_show(&mut sent));
        assert!(sent.slide.is_some());
        let mut sent = on.clone();
        assert!(!taken.leave_off_show(&mut sent), "nothing is left off any more");
        assert!(sent.slide.is_some() && sent.media.is_some());
        // The window's clear (no slide) frees it the same way.
        let mut taken = TakenOff::of(&on, None, &over);
        assert!(!taken.leave_off_show(&mut on.emptied()));
        assert!(!taken.leave_off_show(&mut on.clone()));

        // A message put on while the screens start over: the window sends the overlay again,
        // with the prop taken off. The prop is left off, the new message goes on, and the stage
        // message with it; the copyright line of the slide left off stays off.
        let mut taken = TakenOff::of(&on, None, &over);
        let lights = Some(("Car lights".to_owned(), crate::messages::Look::Centre));
        let mut sent = Overlay { message: lights.clone(), ..over.clone() };
        assert!(taken.leave_off_overlay(&mut sent));
        assert!(sent.props.is_empty() && sent.message == lights && sent.copyright.is_none());
        assert_eq!(sent.stage_message.as_deref(), Some("Two minutes"));
        // The old message, sent again, is not left off any more (another took its place); the
        // prop still is, until an overlay comes without it.
        let mut sent = over.clone();
        assert!(taken.leave_off_overlay(&mut sent));
        assert!(sent.props.is_empty() && sent.message == message);
        let mut sent = Overlay::default();
        assert!(!taken.leave_off_overlay(&mut sent));
        taken.slide = None;
        let mut sent = over.clone();
        assert!(!taken.leave_off_overlay(&mut sent));
        assert_eq!(sent.props.len(), 1);

        // An announcement: left off while it is that one, then free.
        let notice = Announcement { slide: bad.clone(), theme: on.theme.clone(), video: None, on_slide_screens: true };
        let mut taken = TakenOff::of(&on.emptied(), Some(&notice), &Overlay::default());
        let mut sent = Some(notice.clone());
        assert!(taken.leave_off_announcement(&mut sent) && sent.is_none());
        let mut sent = Some(Announcement { slide: next.clone(), ..notice.clone() });
        assert!(!taken.leave_off_announcement(&mut sent) && sent.is_some());
        let mut sent = Some(notice.clone());
        assert!(!taken.leave_off_announcement(&mut sent) && sent.is_some());
    }

    #[test]
    fn a_take_off_keeps_the_timers_the_stage_message_and_a_test_pattern() {
        let timer = crate::timers::Timer::new("Sermon".to_owned());
        let over = Overlay {
            message: Some(("Welcome".to_owned(), crate::messages::Look::Centre)),
            stage_message: Some("Two minutes".to_owned()),
            timers: vec![timer.clone()],
            live_values: crate::live_values::tests::showing("score", "45"),
            props: vec![(*slide_saying("Prop")).clone()],
            copyright: Some("Words: someone".to_owned()),
            test_pattern: None,
            clock_12: false,
        };
        let emptied = over.clone().emptied();
        assert!(!emptied.clock_12, "the clock keeps its 12 or 24 hours");
        assert!(emptied.message.is_none() && emptied.props.is_empty() && emptied.copyright.is_none());
        assert_eq!(emptied.stage_message.as_deref(), Some("Two minutes"), "the stage keeps its note");
        assert_eq!(emptied.timers, vec![timer], "and its countdown");
        assert_eq!(emptied.live_values, over.live_values, "the stage keeps its live values");
        // With those still there, nothing a take-off could remove is on screen: a fault that
        // comes again is counted towards the hold, not taken off for ever.
        let bad = slide_saying("Bad");
        let frame = frame_with(&bad);
        assert!(!nothing_on(&frame, None, &emptied));
        assert!(!nothing_on(&frame.emptied(), None, &over));
        assert!(nothing_on(&frame.emptied(), None, &emptied));
    }

    #[test]
    fn the_log_says_the_screens_started_again_and_when_they_no_longer_do() {
        let words = |after| restarted_words(after, Duration::from_millis(412), (2, 1), 1, 0);
        assert_eq!(
            words(After::Again),
            "The screens stopped on an error (the crash line before this one says which) and were started again \
             in 412 ms, with 2 windows (1 with a picture in hand at the error, each set up again), 1 NDI sources \
             and 0 DeckLink outputs: what is on screen is drawn again everywhere."
        );
        assert!(words(After::TakenOff).ends_with(
            "DeckLink outputs: what was on screen was taken off, since it stopped them again before it was drawn, \
             and the operator is told; the next thing shown goes on as usual."
        ));
        assert!(words(After::StillOff).ends_with(
            "DeckLink outputs: nothing was on screen; if this goes on they stop drawing and keep what they show."
        ));
        assert_eq!(
            restarts_over_words(),
            "The screens stopped on an error 3 times within 60 seconds with nothing on screen, and are not \
             started again. They keep what they show; restart SoftPresenter to bring them back."
        );
    }

    #[test]
    fn a_frame_emptied_keeps_its_theme_and_nothing_that_is_drawn() {
        let song = sp_model::parse_song_text("Song", "First words\n\nNext words\n");
        let mut show = sp_engine::Show::new(vec![Arc::new(song)]);
        show.apply(sp_engine::Command::GoTo(sp_engine::SlideRef { presentation: 0, slide: 0 }));
        let frame = frame_of(&show, sp_model::Transition::default());
        assert!(frame.slide.is_some());
        let emptied = frame.emptied();
        assert!(emptied.slide.is_none() && emptied.next.is_none() && emptied.media.is_none());
        assert!(emptied.video.is_none() && emptied.slide_video.is_empty() && emptied.ndi.is_empty());
        assert!(!emptied.voxlive && emptied.end_mark.is_none());
        assert!(Arc::ptr_eq(&emptied.theme, &frame.theme));
        // The theme version stays: the window's next frame with nothing on it is the same.
        let versioned = Frame { version: Some(Uuid::from_u128(5)), ..frame.clone() };
        assert_eq!(versioned.emptied().version, versioned.version);
        assert_eq!(emptied.enabled, frame.enabled);
        // Showing the same slide after it was taken off is a new slide: it goes on again.
        assert!(going_on(&emptied, &frame).new_slide);
    }

    #[test]
    fn the_switch_for_a_panic_of_the_screens_thread_takes_a_place_a_count_and_a_slide() {
        let aid = |place, left, slides| Some(PretendPanic { place, left, slides });
        assert_eq!(PretendPanic::parse("draw"), aid(PanicPlace::Draw, 1, 0));
        assert_eq!(PretendPanic::parse(" fade : 3 @ 2 "), aid(PanicPlace::Fade, 3, 2));
        assert_eq!(PretendPanic::parse("ndi@1"), aid(PanicPlace::Ndi, 1, 1));
        for (word, place) in [
            ("present", PanicPlace::Present),
            ("fade-cache", PanicPlace::FadeCache),
            ("readback", PanicPlace::Readback),
            ("shutdown", PanicPlace::Shutdown),
            ("restart", PanicPlace::Restart),
            ("slow-restart", PanicPlace::SlowRestart),
        ] {
            assert_eq!(PretendPanic::parse(word), aid(place, 1, 0));
        }
        for bad in ["", "1", "paint", "draw:", "draw:0", "draw:-1", "draw:x", "draw@", "draw@-1", "draw@x", "draw:1:1"]
        {
            assert_eq!(PretendPanic::parse(bad), None, "{bad:?}");
            assert!(PretendPanic::parse_all(bad).is_empty(), "{bad:?}");
        }
        // Several, with `;` between; one part wrong, and none is taken.
        let both = PretendPanic::parse_all("draw@2; restart");
        assert_eq!(both, [aid(PanicPlace::Draw, 1, 2).unwrap(), aid(PanicPlace::Restart, 1, 0).unwrap()]);
        assert!(PretendPanic::parse_all("draw@2;paint").is_empty());
        // Not before its slides have come, only at its own place, and only as often as asked.
        let mut aid = PretendPanic::parse("draw:2@2").expect("the switch");
        assert!(!aid.takes(PanicPlace::Draw), "no slide yet");
        aid.new_slide();
        assert!(!aid.takes(PanicPlace::Draw), "one slide");
        aid.new_slide();
        assert!(!aid.takes(PanicPlace::Fade) && !aid.takes(PanicPlace::Ndi), "another place");
        assert!(aid.takes(PanicPlace::Draw) && aid.takes(PanicPlace::Draw));
        aid.new_slide();
        assert!(!aid.takes(PanicPlace::Draw), "twice, and no more");
    }

    #[test]
    fn the_switch_for_ndi_pictures_never_said_to_be_back_takes_a_count_and_held() {
        assert_eq!(PretendNeverBack::parse("1"), Some(PretendNeverBack { left: 1, held: false }));
        assert_eq!(PretendNeverBack::parse(" 2 : held "), Some(PretendNeverBack { left: 2, held: true }));
        for bad in ["", "x", "-1", "1:", "1:kept", ":held", "held", "1:held:held"] {
            assert_eq!(PretendNeverBack::parse(bad), None, "{bad:?}");
        }
        let mut dropped = PretendNeverBack::parse("2").unwrap();
        assert_eq!([(); 3].map(|()| dropped.takes()), [Answer::Dropped, Answer::Dropped, Answer::Given]);
        let mut held = PretendNeverBack::parse("1:held").unwrap();
        assert_eq!([(); 2].map(|()| held.takes()), [Answer::Held, Answer::Given]);
    }

    #[test]
    fn no_ndi_picture_is_drawn_for_a_source_nobody_is_watching() {
        let (sending, starting) = (sp_ndi::State::Sending, sp_ndi::State::Starting);
        assert!(!ndi_wanted(&sending, Some(0)), "nobody watching: nothing drawn");
        assert!(ndi_wanted(&sending, Some(1)) && ndi_wanted(&sending, Some(2)));
        assert!(ndi_wanted(&sending, None), "a count that isn't known is drawn for, as before");
        assert!(ndi_wanted(&starting, None), "and so is a source still starting");
        assert!(!ndi_wanted(&sp_ndi::State::Failed("NDI stopped.".to_owned()), None));
        assert!(!ndi_wanted(&sp_ndi::State::Failed("NDI stopped.".to_owned()), Some(3)));
        // Two sources showing the show as it is share one picture; one with a look of its own
        // has its own, drawn first.
        let (one, two, lower) = (seen(true, false), seen(true, false), seen(true, true));
        assert_eq!(fills(&ndi_groups(&[one, lower, two])), vec![vec![lower.id], vec![one.id, two.id]]);
        // A source nobody is watching is in no picture's list...
        let unwatched = seen(false, false);
        assert_eq!(fills(&ndi_groups(&[one, unwatched])), vec![vec![one.id]]);
        // ...and a picture nobody is watching is not drawn at all: not the shared one, not a
        // source's own.
        assert_eq!(fills(&ndi_groups(&[unwatched, seen(false, false), lower])), vec![vec![lower.id]]);
        assert_eq!(fills(&ndi_groups(&[one, seen(false, true)])), vec![vec![one.id]]);
        assert!(ndi_groups(&[unwatched, seen(false, true)]).is_empty());
        assert!(ndi_groups(&[]).is_empty());
    }

    #[test]
    fn only_the_ndi_pictures_that_may_have_changed_are_out_of_date_for_whoever_was_not_watching() {
        // Receivers coming and going change no picture.
        assert!(!NdiChange::Nothing.touches(false) && !NdiChange::Nothing.touches(true));
        // The time on the stage screens changes theirs, not the audience screens'.
        assert!(NdiChange::Stage.touches(true) && !NdiChange::Stage.touches(false));
        assert!(NdiChange::Any.touches(false) && NdiChange::Any.touches(true));
        // Of drawings put off while a picture was on its way back, the most different counts.
        assert_eq!(NdiChange::Nothing.max(NdiChange::Stage), NdiChange::Stage);
        assert_eq!(NdiChange::Any.max(NdiChange::Stage), NdiChange::Any);
        assert_eq!(NdiChange::Nothing.max(NdiChange::Nothing), NdiChange::Nothing);
    }

    #[test]
    fn an_ndi_source_says_how_many_are_watching_it() {
        let english = crate::i18n::Language::English;
        let words =
            |receivers| crate::i18n::with_language(english, || NdiStatus::sending_in_words("Sanctuary", receivers));
        assert_eq!(words(None), "Sending as \"Sanctuary\" at 1920 x 1080");
        assert_eq!(words(Some(0)), "On NDI as \"Sanctuary\"; nobody is watching");
        assert_eq!(words(Some(1)), "Sending as \"Sanctuary\" to 1 receiver");
        assert_eq!(words(Some(2)), "Sending as \"Sanctuary\" to 2 receivers");
    }

    #[test]
    fn the_operator_is_told_the_worst_of_what_is_not_shown_and_only_while_it_lasts() {
        let now = Instant::now();
        let (mut window, mut ndi) = (Debt::default(), Debt::default());
        let told = |window: Debt, ndi: Debt| worst_undrawn([window.told(), ndi.told()]);
        assert_eq!(told(window, ndi), None);
        // Too slow: nothing is said while it is still being tried, then that it was not in time.
        // (Each try at its time, which the drawing that makes it takes.)
        for _ in 0..debt::DRAW_AGAIN_TRIES {
            window.take_due(now + GIVEN_UP_AGAIN_AFTER);
            window.hear(Err(Why::Slow), Pace::Whole, now);
            assert_eq!(told(window, ndi), None);
        }
        window.take_due(now + GIVEN_UP_AGAIN_AFTER);
        window.hear(Err(Why::Slow), Pace::Whole, now);
        assert_eq!(told(window, ndi), Some(Undrawn::NotInTime));
        // Too heavy is said at once, and is worse.
        ndi.hear(Err(Why::TooMuch), Pace::Whole, now);
        assert_eq!(told(window, ndi), Some(Undrawn::TooMuch));
        // The window draws again; NDI is refused still.
        window.hear(Ok(()), Pace::Whole, now);
        assert_eq!(told(window, ndi), Some(Undrawn::TooMuch));
        for undrawn in [Undrawn::NotInTime, Undrawn::Failed, Undrawn::TooMuch] {
            assert_eq!(Undrawn::from_code(undrawn as u8), Some(undrawn));
            assert!(undrawn.in_words().contains("not showing it"));
        }
        assert_eq!(Undrawn::from_code(0), None);
    }

    #[test]
    fn the_testing_switches_take_only_what_they_can_use() {
        let slow = |left, seconds| Some(PretendSlow { left, after: Duration::from_secs_f32(seconds) });
        assert_eq!(PretendSlow::parse("3"), slow(3, 0.0));
        assert_eq!(PretendSlow::parse("40@24"), slow(40, 24.0));
        assert_eq!(PretendSlow::parse(" 6 @ 1.5 "), slow(6, 1.5));
        for bad in ["", "x", "-1", "3@", "3@-1", "3@nan", "3@inf", "3@-inf", "3@1e40", "@2", "1@2@3", "4294967296"] {
            assert_eq!(PretendSlow::parse(bad), None, "{bad:?}");
        }
        let ms = Duration::from_millis;
        assert_eq!(held_picture("1000"), Some((ms(1000), Duration::ZERO, false)));
        assert_eq!(held_picture(" 1000 @ 90 "), Some((ms(1000), Duration::from_secs(90), false)));
        assert_eq!(held_picture("1000@6:none"), Some((ms(1000), Duration::from_secs(6), true)));
        for bad in ["", "x", "-5", "1000@", "1000@-1", "1000@nan", "@3", "1.5@3", "1000@6:no"] {
            assert_eq!(held_picture(bad), None, "{bad:?}");
        }
        assert_eq!(slow_present("150", "Screen 1"), Some(ms(150)));
        assert_eq!(slow_present(" 150 @ screen 1 ", "Screen 1"), Some(ms(150)));
        assert_eq!(slow_present("150@Stage", "Screen 1"), None, "another screen's window");
        for bad in ["", "0", "x", "-5", "1.5", "0@Screen 1", "@Screen 1"] {
            assert_eq!(slow_present(bad, "Screen 1"), None, "{bad:?}");
        }
        let room = output_room("20000").expect("room");
        assert_eq!((room.lines, room.seg_counts, room.segments), (20_000, 20_000, 20_000));
        assert_eq!(room.tiles, vello::ScratchSizes::RESTING.tiles);
        assert!(output_room(" 1 ").is_some() && output_room("8000000").is_some());
        for bad in ["", "0", "-5", "8000001", "4294967295", "99999999999", "many", "2e4", "20000 lines"] {
            assert!(output_room(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn a_screen_with_a_theme_of_its_own_draws_with_it_and_the_rest_with_the_slides() {
        let main = Arc::new(Theme::builtin());
        let mut lower = Theme::builtin();
        lower.id = Uuid::new_v4();
        lower.name = "Lower third".to_owned();
        let lower = Arc::new(lower);
        let (stream, audience) = (Uuid::new_v4(), Uuid::new_v4());
        let themes = vec![(stream, lower.clone())];
        assert_eq!(screen_theme(&themes, stream, &main).name, "Lower third");
        assert_eq!(screen_theme(&themes, audience, &main).name, "Built-in");
    }

    #[test]
    fn slides_clicked_through_faster_than_fades_never_pile_up_in_a_frame() {
        use vello::kurbo::{Affine, Rect};
        use vello::peniko::{Color, Fill};
        let slide = |shade: u8| {
            let mut scene = vello::Scene::new();
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::from_rgb8(shade, 0, 0),
                None,
                &Rect::new(0.0, 0.0, 10.0, 10.0),
            );
            scene
        };
        let size = |scene: &vello::Scene| scene.encoding().draw_tags.len();
        let kind = sp_model::TransitionKind::Dissolve;
        let one = size(&sp_render::transition(kind, sp_model::Direction::default(), &slide(0), &slide(1), 0.3, 10, 10));
        // A hundred fades, each cut short by the next picture, some before half-way, some after.
        let mut from = slide(0);
        let mut frame = vello::Scene::new();
        for n in 1..=100u8 {
            let to = slide(n);
            let amount = if n % 2 == 0 { 0.3 } else { 0.7 };
            frame = sp_render::transition(kind, sp_model::Direction::default(), &from, &to, amount, 10, 10);
            from = fade_from(from, to, amount);
        }
        assert_eq!(size(&frame), one, "each frame holds two slides, however many fades were cut short");
        assert_eq!(fade_from(1, 2, 0.49), 1);
        assert_eq!(fade_from(1, 2, 0.5), 2);
    }

    #[test]
    fn stepping_on_quickly_leaves_no_slide_stuck_on_the_screen() {
        // Five slides stepped through, each before the fade to it is a fifth done: each new
        // fade starts from the slide before, never from the first one again.
        let mut from = 1;
        let mut starts = Vec::new();
        for to in 2..=5 {
            starts.push(from);
            from = fade_start(from, to, 0.2, true);
        }
        assert_eq!(starts, [1, 2, 3, 4]);
        // The same picture drawn again part-way keeps the nearer of the two.
        assert_eq!(fade_start(1, 2, 0.2, false), 1);
        assert_eq!(fade_start(1, 2, 0.8, false), 2);
    }

    #[test]
    fn a_new_video_picture_changes_only_the_screens_that_show_the_video() {
        use crate::screens::Look;
        let behind = Playing { behind: true, in_boxes: false, announced: false };
        let nothing = Playing { behind: false, in_boxes: false, announced: false };
        let usual = Look::default();
        assert!(changes_with_video(&usual, false, behind), "a screen with every layer shows the video behind");
        let words_only = Look { media: false, ..Look::default() };
        assert!(!changes_with_video(&words_only, false, behind), "one without the media layer does not");
        assert!(!changes_with_video(&usual, true, behind), "a see-through one leaves the media out");
        assert!(!changes_with_video(&usual, false, nothing), "no video, no change");
        // A video in a box on the slide is shown with the slide, whatever the media layer.
        let boxed = Playing { in_boxes: true, ..nothing };
        assert!(changes_with_video(&words_only, false, boxed) && changes_with_video(&usual, true, boxed));
        // The Announcements layer's video, for a screen that shows it.
        let announced = Playing { announced: true, ..nothing };
        assert!(changes_with_video(&words_only, false, announced));
        assert!(!changes_with_video(&Look { announcements: false, ..words_only }, false, announced));
    }

    /// A church's log said NDI "stood still" for seconds, most often while VoxLive's captions
    /// were on screen: a web page box draws only when its words change, and the wait for the
    /// next was judged as a video's. A page's new picture still changes the screens, but it
    /// isn't judged as moving at a steady pace.
    #[test]
    fn a_web_page_box_changes_the_screens_but_doesnt_move_at_a_videos_pace() {
        let page = sp_render::web_key("https://example.org/listen/a", 1920.0, 1080.0);
        let video = "Loop.mp4";
        // For drawing: a page's new picture, as a video's, changes the screens.
        assert!(boxes_play([page.as_str()], true));
        assert!(boxes_play([video], true));
        // For judging the wait for the next picture: a video only.
        assert!(!boxes_play([page.as_str()], false));
        assert!(boxes_play([page.as_str(), video], false), "a video beside the page still moves");
        assert!(!boxes_play([], true) && !boxes_play([], false));
    }

    #[test]
    fn ndi_draws_a_caption_page_and_only_expects_steady_pictures_when_video_plays() {
        let id = Uuid::new_v4();
        let show = sp_engine::Show::new(Vec::new());
        let mut frame = frame_of(&show, sp_model::Transition::default());
        frame.voxlive = true;
        let url = "https://example.org/listen/a";
        let page = sp_render::web_key(url, 1920.0, 1080.0);
        frame.slide = Some(Arc::new(Slide::new(vec![sp_model::Object::web(url.to_owned())])));
        // The motion decision uses the box's key. No decoder or web view is needed.
        let frames = sp_video::Frames::Web(Default::default());
        frame.slide_video.push((page, frames.clone()));
        let motion = ScreenMotion {
            frame: &frame,
            dark: &[],
            stage: &[],
            stage_on: true,
            test_pattern: false,
            identify: &[],
            looks: &[],
            themes: &[],
            has_video_picture: false,
            announcement: None,
            props: &[],
            targets: &[],
            ndi_fades: &[],
            held_still: &[],
            changed: None,
        };
        assert!(motion.ndi_moves(id), "draw when captions change");
        assert!(!motion.shows_steady_video(id), "captions may wait between changes");
        assert!(!motion.ndi_moves_steadily(id), "NDI needn't expect a caption's next picture");

        let mut with_video = frame.clone();
        with_video.slide_video.push(("Loop.mp4".to_owned(), frames));
        let motion = ScreenMotion { frame: &with_video, ..motion };
        assert!(motion.shows_steady_video(id));
        assert!(motion.ndi_moves_steadily(id), "the video keeps moving alongside captions");
        // A screen painted with a picture of the video that stands still for now (one that
        // began to go out while the video plays on a display's plane) is not drawn again for
        // the video's new pictures, but is in any other drawing.
        let ndi = NdiPictures::default();
        let came = Some(Changed { video: true, ndi: &ndi });
        let still = [id];
        assert!(ScreenMotion { changed: came, ..motion }.ndi_moves(id));
        assert!(!ScreenMotion { changed: came, held_still: &still, ..motion }.ndi_moves(id));
        assert!(ScreenMotion { held_still: &still, ..motion }.ndi_moves(id));

        let looks = [(id, crate::screens::Look { voxlive: false, ..Default::default() })];
        let motion = ScreenMotion { looks: &looks, ..motion };
        assert!(!motion.ndi_moves(id) && !motion.ndi_moves_steadily(id), "this screen leaves the slide out");

        // The same page in a prop on screen moves this screen, which shows props.
        let props = [Slide::new(vec![sp_model::Object::web(url.to_owned())])];
        let motion = ScreenMotion { frame: &frame, props: &props, ..motion };
        assert!(motion.ndi_moves(id), "draw when the prop's page changes");
        assert!(!motion.ndi_moves_steadily(id), "a page never sets a steady pace");
        let no_props = [(id, crate::screens::Look { voxlive: false, props: false, ..Default::default() })];
        let motion = ScreenMotion { looks: &no_props, ..motion };
        assert!(!motion.ndi_moves(id), "a screen that leaves props out doesn't follow the prop's page");
    }

    #[test]
    fn a_page_whose_box_leaves_the_screens_or_comes_back_lends_its_picture_again() {
        let page = |url: &str| (sp_render::web_key(url, 1920.0, 1080.0), sp_video::Frames::Web(Default::default()));
        let (stays, leaves, comes) =
            (page("https://a.example/"), page("https://b.example/"), page("https://c.example/"));
        let video = ("Loop.mp4".to_owned(), sp_video::Frames::Web(Default::default()));
        let was = [stays.clone(), leaves.clone(), video.clone()];
        let now = [stays.clone(), comes.clone()];
        let lent: Vec<_> = pages_to_lend_again(&was, &now).collect();
        assert_eq!(lent.len(), 2, "the page that left and the one that came; not a video's");
        assert!(lent[0].same(&leaves.1) && lent[1].same(&comes.1));
        assert_eq!(pages_to_lend_again(&now, &now).count(), 0, "a page that stays on gives its pictures as they come");
        assert_eq!(pages_to_lend_again(&[], &[video]).count(), 0);
    }

    #[test]
    fn overlay_pages_do_not_redraw_a_screen_showing_only_the_slide() {
        use crate::screens::Look;
        use sp_model::Object;

        let id = Uuid::new_v4();
        let show = sp_engine::Show::new(Vec::new());
        let mut frame = frame_of(&show, sp_model::Transition::default());
        let url = "https://example.org/clock";
        let key = sp_render::web_key(url, 1920.0, 1080.0);
        frame.slide_video.push((key, sp_video::Frames::Web(Default::default())));
        let prop = Slide::new(vec![Object::web(url.to_owned())]);
        let mut slide = Slide::new(vec![Object::text(sp_model::Role::primary(), "Welcome")]);
        slide.template = Some(frame.theme.templates[0].id);
        frame.slide = Some(Arc::new(slide));
        let props = [prop.clone()];
        let no_props = [(id, Look { props: false, ..Look::default() })];
        let motion = ScreenMotion {
            frame: &frame,
            dark: &[],
            stage: &[],
            stage_on: true,
            test_pattern: false,
            identify: &[],
            looks: &no_props,
            themes: &[],
            has_video_picture: false,
            announcement: None,
            props: &props,
            targets: &[],
            ndi_fades: &[],
            held_still: &[],
            changed: None,
        };
        assert!(!motion.shows_video(id), "the only live page is on a prop this screen leaves out");
        assert!(ScreenMotion { looks: &[], ..motion }.shows_video(id), "a screen showing props follows its page");

        let announcement =
            Announcement { slide: Arc::new(prop), theme: frame.theme.clone(), video: None, on_slide_screens: false };
        let motion = ScreenMotion { announcement: Some(&announcement), props: &[], ..motion };
        assert!(!motion.shows_video(id), "the lobby announcement is off this screen");
        let lobby = [(id, Look { slides: false, ..Look::default() })];
        assert!(ScreenMotion { looks: &lobby, ..motion }.shows_video(id), "the lobby follows its page");

        let mut theme = (*frame.theme).clone();
        theme.templates[0].objects.push(Object::web(url.to_owned()));
        let themes = [(id, Arc::new(theme))];
        let motion = ScreenMotion { themes: &themes, ..motion };
        assert!(motion.shows_video(id), "the same page in this screen's slide layout redraws it");
        assert!(!motion.shows_steady_video(id));
    }

    /// The NDI source on the Media layer draws a screen showing the media behind the words when
    /// its picture changes; one that leaves the media out, a dark one, or a drawing made only for
    /// another source's or a video's new picture leaves it as it is.
    #[test]
    fn an_ndi_media_picture_draws_only_the_screens_showing_the_media() {
        use crate::screens::Look;
        let (id, camera) = (Uuid::new_v4(), "PC (Camera)");
        let show = sp_engine::Show::new(Vec::new());
        let mut frame = frame_of(&show, sp_model::Transition::default());
        frame.ndi_media = Some(camera.to_owned());
        let motion = ScreenMotion {
            frame: &frame,
            dark: &[],
            stage: &[],
            stage_on: true,
            test_pattern: false,
            identify: &[],
            looks: &[],
            themes: &[],
            has_video_picture: false,
            announcement: None,
            props: &[],
            targets: &[],
            ndi_fades: &[],
            held_still: &[],
            changed: None,
        };
        assert!(motion.ndi_moves(id), "the source plays behind the words");
        let new_picture = NdiPictures { moved: vec![camera.to_owned()], ..NdiPictures::default() };
        let another = NdiPictures { moved: vec!["PC (Wide)".to_owned()], ..NdiPictures::default() };
        let none = NdiPictures::default();
        let drawn_for = |video, ndi| ScreenMotion { changed: Some(Changed { video, ndi }), ..motion };
        assert!(drawn_for(false, &new_picture).ndi_moves(id), "its new picture");
        assert!(!drawn_for(false, &another).ndi_moves(id), "another source's");
        assert!(!drawn_for(true, &none).ndi_moves(id), "a video's");
        let no_media = [(id, Look { media: false, ..Look::default() })];
        assert!(!ScreenMotion { looks: &no_media, ..drawn_for(false, &new_picture) }.ndi_moves(id));
        assert!(!ScreenMotion { dark: &[id], ..drawn_for(false, &new_picture) }.ndi_moves(id));
        let nothing = Frame { ndi_media: None, ..frame.clone() };
        assert!(!ScreenMotion { frame: &nothing, ..motion }.ndi_moves(id), "nothing playing");
    }

    #[test]
    fn a_drawing_leaves_out_ndi_sources_only_when_all_have_their_pictures_and_none_is_owed() {
        let one = seen(true, false);
        let drawn = [(one.id, one.arrivals)];
        assert!(ndi_settled(&[one], &drawn, true));
        // Something owed, put off or undrawn: drawn whole.
        assert!(!ndi_settled(&[one], &drawn, false));
        // A receiver that came since the last drawing has not been drawn for.
        let back = NdiSeen { arrivals: one.arrivals + 1, ..one };
        assert!(!ndi_settled(&[back], &drawn, true));
        // A source never drawn for (one just started) is drawn for first.
        assert!(!ndi_settled(&[one], &[], true));
        // One nobody is watching has nothing drawn for it, so it holds nothing back.
        assert!(ndi_settled(&[seen(false, false)], &[], true));
    }

    #[test]
    fn the_time_on_the_stage_screens_draws_only_the_stage_screens() {
        // (its picture moves, it is a stage screen)
        let (main, words_only, stage) = ((true, false), (false, false), (false, true));
        // The stage screens' clock alone: no audience screen, window or NDI source, is touched.
        assert!(Which::Stage.takes(stage.0, stage.1));
        assert!(!Which::Stage.takes(main.0, main.1) && !Which::Stage.takes(words_only.0, words_only.1));
        // With a new picture of a playing video: what shows the video, and the stage screens.
        assert!(Which::MovingAndStage.takes(main.0, main.1) && Which::MovingAndStage.takes(stage.0, stage.1));
        assert!(!Which::MovingAndStage.takes(words_only.0, words_only.1));
        // A video's new picture alone leaves a stage screen that does not show it as it is.
        assert!(Which::Moving.takes(main.0, main.1) && !Which::Moving.takes(stage.0, stage.1));
        assert!(Which::All.takes(words_only.0, words_only.1));
        // Only the stage screens' own sources are told the time may have changed.
        assert!(NdiChange::Stage.touches(true) && !NdiChange::Stage.touches(false));
    }

    /// A fade between two slides over a playing video is drawn from textures of the two only
    /// where it is the same picture as the fade drawn from the slides: a kind that is a plain
    /// sum of its two pictures, on a screen that shows a slide over the video and nothing else
    /// that moves, from a slide already kept over that same video for that screen.
    #[test]
    fn a_fade_over_a_video_is_drawn_from_textures_only_where_that_is_the_same_picture() {
        use sp_model::TransitionKind as K;
        let road = OverVideoRoad {
            switch: true,
            slow: false,
            kind: K::Dissolve,
            allowed: true,
            kept_here: true,
            same_video: true,
        };
        for kind in [K::Dissolve, K::Fade, K::FadeBlack, K::FadeWhite] {
            assert!(fades_over_video(OverVideoRoad { kind, ..road }), "{kind:?}");
        }
        // The kinds that clip or move a picture are drawn from the slides over a video, as before.
        for kind in [K::Cut, K::Wipe, K::Push, K::Iris, K::Split, K::Clock, K::Blinds, K::Checkerboard, K::Flip] {
            assert!(!fades_over_video(OverVideoRoad { kind, ..road }), "{kind:?}");
        }
        // The way back (SOFTPRESENTER_FADE_CACHE=0), and a GPU that was too slow in this drawing.
        assert!(!fades_over_video(OverVideoRoad { switch: false, ..road }));
        assert!(!fades_over_video(OverVideoRoad { slow: true, ..road }));
        // A see-through screen, a stage screen, a key, a video in a box, the screens off.
        assert!(!fades_over_video(OverVideoRoad { allowed: false, ..road }));
        // No slide kept for this screen at this size (the first drawing over the video).
        assert!(!fades_over_video(OverVideoRoad { kept_here: false, ..road }));
        // The video started, stopped or changed with the slide.
        assert!(!fades_over_video(OverVideoRoad { same_video: false, ..road }));
    }

    /// The fade's log line says which way it was drawn; the words for a fade with no video
    /// stay as they were, and those over a video begin with them.
    #[test]
    fn a_fades_log_line_says_how_it_was_drawn() {
        assert_eq!(fade_road_words(false, false, false), "from the slides");
        assert_eq!(fade_road_words(true, false, false), "from textures of the two slides");
        assert_eq!(fade_road_words(false, true, false), "from textures of the two slides, over the video's pictures");
        assert!(fade_road_words(true, true, false).starts_with(fade_road_words(true, false, false)));
        // A see-through screen on a display's planes: nothing is painted for a step.
        assert!(fade_road_words(true, false, true).ends_with("by the planes' alphas"));
    }

    #[test]
    fn a_second_beginning_while_a_video_plays_draws_every_screen_only_when_an_audience_screen_shows_the_time() {
        // Nothing but the video moves: only what shows it.
        assert_eq!(video_drawing(true, false, false), Which::Moving);
        assert_eq!(video_drawing(true, false, true), Which::Moving);
        // A second begins with only the stage screens showing the time: they are drawn with it,
        // and the slides kept over the video stay.
        assert_eq!(video_drawing(true, true, false), Which::MovingAndStage);
        // A message or linked text with the time on the audience screens: everything.
        assert_eq!(video_drawing(true, true, true), Which::All);
        // A fade, a build, scrolling words: everything, whatever the time.
        assert_eq!(video_drawing(false, false, false), Which::All);
        assert_eq!(video_drawing(false, true, false), Which::All);
    }

    /// The operator's window is woken for every picture of the live preview while it shows the
    /// preview, a playing video's pictures as much as any other (they were gathered for 150 ms
    /// once, and the preview showed six of a video's thirty pictures a second).
    #[test]
    fn the_window_is_woken_for_each_preview_picture_while_it_shows_the_preview() {
        use std::sync::atomic::Ordering::Release;
        let preview = LivePreview::default();
        // The window doesn't show the preview (covered, minimised, the Edit view): never woken,
        // though the pictures are drawn and counted (the phone pages are sent them).
        for n in 1..=3 {
            assert_eq!(preview.painted(n % 2, false, true), (n as u64, false));
        }
        // It shows it: thirty pictures of a video, each shown before the next comes, are
        // thirty wake-ups, and each is the newest picture when the window looks.
        preview.shown_in_window.store(true, Release);
        let mut wakes = 0;
        for n in 4..=33 {
            let (drawn, wake) = preview.painted(n % 2, false, true);
            assert_eq!(drawn, n as u64);
            wakes += u32::from(wake);
            preview.woken();
            assert_eq!(preview.newest(), (n % 2, n as u64));
        }
        assert_eq!(wakes, 30, "a wake-up for each picture");
        // Pictures that come faster than the window wakes ask once, until it has woken.
        assert!(preview.painted(0, false, true).1);
        assert!(!preview.painted(1, false, true).1 && !preview.painted(0, false, true).1);
        preview.woken();
        assert!(preview.painted(1, false, true).1);
    }

    /// The phone pages' live preview is the audience's picture whatever the operator's preview
    /// looks at: a stage screen's pictures go into a pair of textures of their own, with a
    /// count of their own, and Remote Control is never told of one.
    #[test]
    fn the_phone_pages_preview_stays_the_audiences_while_the_operator_looks_at_the_stage() {
        use std::sync::atomic::{AtomicU64, Ordering};
        let preview = LivePreview::default();
        let told = Arc::new(Mutex::new(Vec::new()));
        let keep = told.clone();
        preview.listen_for_remote_preview(Arc::new(move |drawn| keep.lock().unwrap().push(drawn)));
        preview.shown_in_window.store(true, Ordering::Release);
        // The audience's picture: the phone pages are told, and read the texture it names.
        assert_eq!(preview.painted(1, false, true), (1, true));
        assert_eq!(preview.newest(), (1, 1));
        assert_eq!(*told.lock().unwrap(), [1]);
        preview.woken();
        // The operator looks at the stage, a video playing in it: ten pictures of the stage
        // screen, each waking the window. What the phone pages read hasn't moved, and they were
        // told of none.
        let wakes = AtomicU64::new(0);
        for n in 1..=10 {
            let (drawn, wake) = preview.painted(n % 2, true, true);
            assert_eq!(drawn, n as u64);
            wakes.fetch_add(u64::from(wake), Ordering::Relaxed);
            preview.woken();
            assert_eq!(preview.newest_stage(), (n % 2, n as u64));
            assert_eq!(preview.newest(), (1, 1), "the audience's picture is still the newest of its pair");
        }
        assert_eq!(wakes.load(Ordering::Relaxed), 10);
        assert_eq!(*told.lock().unwrap(), [1], "Remote Control was told of a stage screen's picture");
        // The audience's next picture, drawn meanwhile for the phone pages, is theirs, and the
        // window, which shows the stage's, isn't woken for it.
        assert_eq!(preview.painted(0, false, false), (2, false));
        assert_eq!(*told.lock().unwrap(), [1, 2]);
        assert_eq!(preview.newest_stage(), (0, 10));
    }

    /// The preview of a stage screen is drawn again whenever the stage screens are: for a new
    /// picture of a video one of its screen pictures shows, and for the time as a second begins.
    #[test]
    fn the_preview_follows_the_screen_it_looks_at() {
        // Every screen drawn: the preview too, whatever it looks at.
        assert!(preview_follows(Which::All, false, false) && preview_follows(Which::All, false, true));
        // A video's new picture: when the screen looked at shows the video, an audience screen
        // or a stage screen whose layout has a picture of one that does.
        assert!(preview_follows(Which::Moving, true, false) && preview_follows(Which::Moving, true, true));
        assert!(!preview_follows(Which::Moving, false, false) && !preview_follows(Which::Moving, false, true));
        // A second begins: a stage screen's preview shows the time, an audience screen's stays.
        assert!(preview_follows(Which::MovingAndStage, false, true) && preview_follows(Which::Stage, false, true));
        assert!(!preview_follows(Which::MovingAndStage, false, false) && !preview_follows(Which::Stage, true, false));
    }

    /// The stage screen's picture in the live preview is the operator's window's alone: it is
    /// drawn only while the window shows the preview. The audience's, which the phone pages
    /// are sent, is drawn either way. (Both were, in the Edit view and with the window
    /// minimised or covered too: two preview pictures for each of a video's.)
    #[test]
    fn the_stage_preview_is_drawn_only_while_the_window_shows_the_preview() {
        let long = [Duration::from_secs(1); 2];
        let ask = |new_picture, audience, stage, for_time| PreviewAsk {
            new_picture,
            new_slide: false,
            audience,
            stage,
            for_time,
        };
        for (new_picture, for_time) in [(true, false), (false, false), (false, true), (true, true)] {
            for plays_video in [false, true] {
                // Not shown: the audience's picture only.
                let both = ask(new_picture, true, true, for_time);
                assert_eq!(preview_parts(&both, plays_video, long, false), (true, false));
                // Shown: both.
                assert_eq!(preview_parts(&both, plays_video, long, true), (true, true));
                // A drawing for the stage screen alone (the time, a fade's step) draws nothing.
                let stage = ask(new_picture, false, true, for_time);
                assert_eq!(preview_parts(&stage, plays_video, long, false), (false, false));
                assert_eq!(preview_parts(&stage, plays_video, long, true), (false, true));
                // And nothing is drawn that wasn't asked for.
                let audience = ask(new_picture, true, false, for_time);
                assert_eq!(preview_parts(&audience, plays_video, long, true), (true, false));
            }
        }
    }

    /// A video's pictures are drawn in the preview at most every `LIVE_PREVIEW_EVERY`; the
    /// stage screen's picture drawn for a new second passes that, so the preview's clock never
    /// keeps the second before. (With sixty pictures a second, the drawing for the second came
    /// 16 ms after a video's, and was left out about every other time.)
    #[test]
    fn the_stage_previews_time_is_drawn_however_soon_after_a_videos_picture() {
        let ask = |new_picture, audience, stage, for_time| PreviewAsk {
            new_picture,
            new_slide: false,
            audience,
            stage,
            for_time,
        };
        let soon = Duration::from_millis(16);
        assert!(soon < LIVE_PREVIEW_EVERY);
        // A video's next picture, 16 ms after the last drawn: neither picture is drawn.
        assert_eq!(preview_parts(&ask(false, true, true, false), true, [soon; 2], true), (false, false));
        // The second begins with that picture: the stage's is drawn, the audience's is not.
        assert_eq!(preview_parts(&ask(false, true, true, true), true, [soon; 2], true), (false, true));
        assert_eq!(preview_parts(&ask(false, false, true, true), true, [soon; 2], true), (false, true));
        // Not while the window doesn't show the preview.
        assert_eq!(preview_parts(&ask(false, true, true, true), true, [soon; 2], false), (false, false));
        // Late enough, a new picture, or no video: as asked.
        assert_eq!(preview_parts(&ask(false, true, true, false), true, [LIVE_PREVIEW_EVERY; 2], true), (true, true));
        assert_eq!(preview_parts(&ask(true, true, true, false), true, [soon; 2], true), (true, true));
        assert_eq!(preview_parts(&ask(false, true, true, false), false, [soon; 2], true), (true, true));
        // The stage's picture, drawn at every step of a dissolve, doesn't keep the audience's waiting,
        // nor the audience's the stage's.
        assert_eq!(
            preview_parts(&ask(false, true, true, false), true, [LIVE_PREVIEW_EVERY, soon], true),
            (true, false)
        );
        assert_eq!(
            preview_parts(&ask(false, true, true, false), true, [soon, LIVE_PREVIEW_EVERY], true),
            (false, true)
        );
    }

    #[test]
    fn a_fade_gives_ndi_a_picture_for_each_picture_of_a_video_or_at_ndis_own_pace() {
        let ms = Duration::from_millis;
        // A video's new picture is one for NDI, due or not.
        assert!(fade_owes_ndi(true, Some(ms(0)), false));
        // Between two pictures of a video that is giving them, a step of the windows' fade is
        // not: NDI would be handed two in one picture's time and pass one over.
        assert!(!fade_owes_ndi(false, Some(ms(16)), true));
        assert!(!fade_owes_ndi(false, Some(ms(40)), true));
        // Nothing but the fade moves (no video, or one that stopped): one each picture's time.
        assert!(fade_owes_ndi(false, None, true));
        assert!(!fade_owes_ndi(false, None, false));
        assert!(fade_owes_ndi(false, Some(ms(500)), true));
        assert!(!fade_owes_ndi(false, Some(ms(500)), false));
    }

    #[test]
    fn a_step_no_window_paces_waits_for_ndis_next_picture_and_never_spins() {
        let began = Instant::now();
        let ms = Duration::from_millis;
        let ndi = Paced {
            window: false,
            windows_step: false,
            ndi_due: Some(began + ms(33)),
            video: None,
            ends: Some(began + ms(500)),
        };
        assert_eq!(Paced { window: true, ..ndi }.next_step(began), None, "the display paces it");
        // Only NDI fades, whatever windows stand beside it.
        assert_eq!(ndi.next_step(began), Some(began + ms(33)));
        // The last step comes as the fade ends, and a video's pictures move through it.
        assert_eq!(Paced { ends: Some(began + ms(20)), ..ndi }.next_step(began), Some(began + ms(20)));
        assert_eq!(Paced { video: Some(ms(10)), ..ndi }.next_step(began), Some(began + ms(10)));
        // A window that is given no picture (covered, asleep, late) is looked for again soon.
        let soon = Some(began + next_picture::STILL_WAIT);
        assert_eq!(Paced { windows_step: true, ..ndi }.next_step(began), soon);
        // Never at once, even with everything overdue; a build on NDI alone at the screens' pace.
        let overdue = Paced { ndi_due: Some(began), video: Some(ms(0)), ends: Some(began), ..ndi };
        assert_eq!(overdue.next_step(began), soon);
        assert!(wants_fine_timer(Some(VIDEO_POLL)), "a wait for a step (`step_in`) ends in time on Windows");
        assert_eq!(Paced { ndi_due: None, ends: None, ..ndi }.next_step(began), Some(began + ms(16)));
    }

    #[test]
    fn a_fades_pictures_for_ndi_keep_ndis_pace_whatever_the_windows_steps_are() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let frame = sp_ndi::Rate::R29_97.frame();
        // The first is due a picture's time after it is drawn.
        assert_eq!(next_ndi_due(None, start, frame), start + frame);
        // Steps every 8 ms (a covered window) or 16.7 ms: the one drawn a little after it was
        // due does not push the next back, so 29.97 a second go out, not fewer.
        let due = start + frame;
        assert_eq!(next_ndi_due(Some(due), due + ms(7), frame), due + frame);
        // Fallen a picture or more behind (the thread was held): from now, not two at once.
        assert_eq!(next_ndi_due(Some(due), due + ms(50), frame), due + ms(50) + frame);
        // A source that sends 59.94 a second is given the fade twice as often.
        let fast = sp_ndi::Rate::R59_94.frame();
        assert_eq!(next_ndi_due(Some(start + fast), start + fast + ms(3), fast), start + 2 * fast);
    }

    #[test]
    fn the_sample_of_an_ndi_picture_says_how_bright_each_part_is() {
        assert_eq!(NdiSample::parse("0,0,2,1; 2,1,2,1"), Some(NdiSample(vec![[0, 0, 2, 1], [2, 1, 2, 1]])));
        for bad in ["", "1,2,3", "1,2,3,4,5", "0,0,0,5", "a,b,c,d", "0,0,2,1;"] {
            assert_eq!(NdiSample::parse(bad), None, "{bad:?}");
        }
        // Four pixels across, two down: the top left two white, the bottom right two half grey.
        let mut picture = vec![0u8; 4 * 2 * 4];
        picture[..8].fill(255);
        picture[24..].copy_from_slice(&[100, 100, 100, 255, 200, 200, 200, 255]);
        let sample = NdiSample(vec![[0, 0, 2, 1], [2, 1, 2, 1], [0, 0, 4, 2], [9, 9, 1, 1]]);
        assert_eq!(sample.means(&picture, 4), [255.0, 150.0, 101.25, 0.0]);
    }

    /// Screens of the ordinary look, some switched off: one that was off counted among those that
    /// share a picture. The others went black with it, or it went on sending the slides, and a
    /// window of NDI's size that was on lent it the steps of its fades.
    #[test]
    fn a_screen_switched_off_shares_its_picture_with_no_output_and_no_window() {
        let show = sp_engine::Show::new(Vec::new());
        let frame = frame_of(&show, sp_model::Transition::default());
        let (first, second, third) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let on = ScreenMotion {
            frame: &frame,
            dark: &[],
            stage: &[],
            stage_on: true,
            test_pattern: false,
            identify: &[],
            looks: &[],
            themes: &[],
            has_video_picture: false,
            announcement: None,
            props: &[],
            targets: &[],
            ndi_fades: &[],
            held_still: &[],
            changed: None,
        };
        let pictures = |motion: &ScreenMotion<'_>| {
            let sources = [first, second, third].map(|id| NdiSeen { id, ..seen(true, motion.has_own_picture(id)) });
            fills(&ndi_groups(&sources))
        };
        assert_eq!(pictures(&on), vec![vec![first, second, third]], "all on: one picture");
        let (first_off, second_off) = ([first], [second]);
        let first_off = ScreenMotion { dark: &first_off, ..on };
        assert_eq!(pictures(&first_off), vec![vec![first], vec![second, third]]);
        let second_off = ScreenMotion { dark: &second_off, ..on };
        assert_eq!(pictures(&second_off), vec![vec![second], vec![first, third]]);
        let two = [first, second];
        let two_off = ScreenMotion { dark: &two, ..on };
        assert_eq!(pictures(&two_off), vec![vec![first], vec![second], vec![third]]);
        // The window of a screen that is on, for the output of one that is on, and of one off.
        let window = Uuid::new_v4();
        assert!(same_picture(window, first, |id| on.has_own_picture(id)));
        assert!(!same_picture(window, first, |id| first_off.has_own_picture(id)));
        assert!(same_picture(window, second, |id| first_off.has_own_picture(id)));
        // A key whose fill is off, or that is off itself, is in no other's picture either.
        let looks = [(second, crate::screens::Look { key_of: Some(first), ..Default::default() })];
        let keyed = ScreenMotion { looks: &looks, ..first_off };
        assert_eq!(pictures(&keyed), vec![vec![first], vec![second], vec![third]]);

        // A screen that is off never fades, nor does a key: `begin_ndi_fades` passes them over.
        assert!(![first, second, third].iter().any(|id| on.changes_at_once(*id)));
        assert_eq!([first, second, third].map(|id| first_off.changes_at_once(id)), [true, false, false]);
        assert_eq!([first, second, third].map(|id| keyed.changes_at_once(id)), [true, true, false]);

        // Only one that is off is sent the black kept for all of them; not one with a colour of its
        // own, which it shows while it is off, unless it is see-through.
        assert!(![first, second, third].iter().any(|id| on.is_plain_black(*id)));
        assert_eq!([first, second, third].map(|id| two_off.is_plain_black(id)), [true, true, false]);
        let green = sp_model::Rgba { r: 0, g: 255, b: 0, a: 255 };
        let see_through = Some(crate::screens::Alpha::Straight);
        let coloured = [
            (first, crate::screens::Look { color: green, ..Default::default() }),
            (second, crate::screens::Look { color: green, see_through, ..Default::default() }),
        ];
        let coloured = ScreenMotion { looks: &coloured, ..two_off };
        assert_eq!([first, second, third].map(|id| coloured.is_plain_black(id)), [false, true, false]);
        let (black, clear) = (black_pixels(false), black_pixels(true));
        assert_eq!((black.len(), clear.len()), (1920 * 1080 * 4, 1920 * 1080 * 4));
        assert_eq!((&black[..4], &clear[..4]), (&[0, 0, 0, 255][..], &[0; 4][..]));
    }

    #[test]
    fn a_windows_picture_is_ndis_only_when_both_show_the_same() {
        let (plain, other_plain, own) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let own_way = |id: Uuid| id == own;
        // The screen's own window, however it shows the show.
        assert!(same_picture(own, own, own_way) && same_picture(plain, plain, own_way));
        // Two screens that show the show as it is.
        assert!(same_picture(plain, other_plain, own_way));
        // One with a look, a theme, a stage layout or its name on it shows another picture.
        assert!(!same_picture(plain, own, own_way) && !same_picture(own, other_plain, own_way));
    }

    /// How long the screens' thread takes over a verse change at 3840 × 2160 with a large
    /// picture behind the verse, drawn as a dissolve is drawn on a solid screen: the picture the
    /// fade starts from copied from the window's (`cache_copy`), the one it ends at painted once
    /// into a texture of its own (`cache_whole`), and the last step shown from that texture; and,
    /// for comparison, the starting picture and the last one painted again, as they were before. Each step is timed
    /// until the GPU has finished it, with the painter's wait for the GPU and its runs. Prints the
    /// figures. Run by hand:
    /// `cargo test --release -p sp-app verse_over_a_picture_at_4k -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a GPU, and is for measuring"]
    fn verse_over_a_picture_at_4k_drawing_time() {
        use sp_render::vello::util::RenderContext;
        use sp_render::{Fonts, Layers, Painter, build_layers, target_texture, wgpu};
        let (w, h) = (3840, 2160);
        let mut cx = RenderContext::new();
        let id = pollster::block_on(cx.device(None)).expect("a GPU");
        let (device, queue) = (&cx.devices[id].device, &cx.devices[id].queue);
        let mut painter = Painter::new(device).expect("painter");
        let blend = sp_render::FadeBlend::new(device).expect("fade blend");
        let mut fonts = Fonts::new();
        let target = target_texture(device, w, h);
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        // A photograph as the screens load one for a 4K screen: 3840 pixels on its longer side.
        let (pw, ph) = (3840, 2560);
        let pixels: Vec<u8> =
            (0..pw * ph).flat_map(|i| [(i % 251) as u8, (i % 241) as u8, (i % 239) as u8, 255]).collect();
        let photo = sp_render::Picture::from_rgba(pw, ph, pixels).expect("a picture");
        let mut shelf = crate::bible::Shelf::shipped();
        let kjv = shelf.get(shelf.position("kjv").expect("the KJV")).expect("read");
        let rows = [crate::bible::RowChoice {
            bible: kjv,
            verse: Some(sp_model::Role::primary()),
            reference: Some(sp_model::Role::reference()),
        }];
        let options = crate::bible::BibleOptions::default();
        let passage = crate::bible::build_passage(
            "John 3:1-36",
            &rows,
            &options,
            None,
            &mut crate::passage_split::Asking::nothing(),
        )
        .expect("John 3");
        let theme = sp_model::Theme::builtin_bible();
        let mut scene_of = |at: usize, picture: bool| {
            let layers = Layers {
                media: picture.then_some(&photo),
                media_fit: sp_model::ImageFit::Fill,
                slide: passage.slide(at).map(|(_, slide)| slide),
                ..Default::default()
            };
            build_layers(&mut fonts, &layers, &theme, w, h).scene
        };
        let step = |painter: &mut Painter, name: &str, run: &mut dyn FnMut(&mut Painter)| {
            let (waited, runs) = (painter.gpu_waited(), painter.runs());
            let started = std::time::Instant::now();
            run(painter);
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            println!(
                "  {name:<36} {:>6.2} ms (GPU wait {:>5.2} ms, {} runs)",
                started.elapsed().as_secs_f64() * 1000.0,
                (painter.gpu_waited() - waited).as_secs_f64() * 1000.0,
                painter.runs() - runs
            );
        };
        for picture in [true, false] {
            println!("{} picture behind:", if picture { "A" } else { "No" });
            let mut shown = scene_of(0, picture);
            step(&mut painter, "first verse (its picture sent)", &mut |p| {
                p.paint(device, queue, &shown, &view, w, h).expect("paint");
            });
            for at in 1..5 {
                let next = scene_of(at, picture);
                let (mut from, mut to) = (None, None);
                step(&mut painter, "fade starts: from, copied", &mut |p| {
                    from = Some(p.cache_copy(device, queue, &target).expect("from"));
                });
                step(&mut painter, "fade starts: from, painted (before)", &mut |p| {
                    drop(p.cache_whole(device, queue, &shown, w, h).expect("from"));
                });
                step(&mut painter, "fade starts: to, into a texture", &mut |p| {
                    to = Some(p.cache_whole(device, queue, &next, w, h).expect("to"));
                });
                let (from, to) = (from.expect("from"), to.expect("to"));
                let weights = sp_render::blend_weights(sp_model::TransitionKind::Dissolve, 1.0).expect("a sum");
                step(&mut painter, "fade ends: from the new texture", &mut |_| {
                    assert!(blend.draw(device, queue, &from, &to, weights, &target));
                });
                step(&mut painter, "fade ends: painted again (before)", &mut |p| {
                    p.paint(device, queue, &next, &view, w, h).expect("paint");
                });
                shown = next;
            }
        }
    }
}
