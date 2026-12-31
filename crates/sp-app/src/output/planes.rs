//! A screen shown on a display's own planes (`sp_kms`), on a box with no window system.
//!
//! Where the slides are painted on the processor (a Raspberry Pi), a picture goes from the
//! painter to the display with one copy and nothing on the GPU: its pixels are copied into a
//! buffer the display scans out. A fade between two such pictures is the two buffers on two
//! planes and a change of their alphas at each of the display's refreshes: no pixel is touched.
//!
//! A video behind a slide goes to the display as it is decoded: FFmpeg's bytes are read into
//! the display's own memory (`crate::planes::VideoRooms`), which the lower plane shows scaled
//! and placed by the display hardware, and the slide's own part, painted once on clear, lies
//! over it on the upper plane. A new picture of the video changes which buffer the lower plane
//! shows and touches no pixel. Two slides fading over the video are mixed on the processor
//! into the upper plane's buffer at each step.
//!
//! How a video's pictures are read is chosen as the video starts (`say_video_road`): into the
//! display's memory when a screen would show it from there with what the screens show then,
//! and as the ready pixels the painter draws from when none would (the video would not be all
//! that is seen behind the slide, or every screen that shows it is one whose key is made
//! from its painted picture or whose colours are sent straight). What changes while
//! it plays changes only how its pictures are shown: planes that must be painted after all
//! are turned into colours here, which costs more than ready pixels do.
//!
//! Anything the planes can't show so is painted whole and shown on one plane, so the picture
//! is always the one a window would show: a slide over a video by the processor's painter,
//! with the video's newest picture, as any other slide is; anything else into the screen's
//! texture, which is then read back. The log says why, once for each reason:
//! - the slides are painted on the GPU on this computer, or the processor's painter left this
//!   one to the GPU;
//! - a fade's two pictures are kept on the GPU, or its kind adds to them (through white);
//! - the display has no second plane, or the lower one's alpha can't be set;
//! - a video's picture is not in the display's memory (it has clear parts, or no buffer was
//!   free), its colours are ones the plane does not know, or
//!   something shows around or under it (it does not hide all it lies over);
//! - a video starts, stops or changes during a fade, or something else moves on the screen;
//! - a build grows, moves over a video with something over it, or is as large as the screen with its
//!   shadow, or more than one object is on its way (`Output::begin_build_fade`, `moves`);
//! - the screen is see-through with its colours sent straight, or another screen shows its key
//!   on a display of its own (see below).
//!
//! A see-through screen whose colours are sent multiplied by their alpha is the picture over
//! black, which is what a plane shows of it as it is. Its key, on the box's other display, is
//! set in the same commits (`sp_kms::Screen::open_pair`, chosen in `crate::planes`): the key's
//! planes show the mirrors of the fill's (white at each pixel's alpha) at the same alphas, so
//! a dissolve is two numbers a refresh for both outputs, and the key is the fill's alpha at
//! every step. A solid screen's key is white all over.
//!
//! Such a screen leaves the media behind the words out, so the one video under its slide is an
//! announcement's that stands in for it (`Output::told_show`). That video goes onto the lower
//! plane as it does on a solid screen, with the slide painted on clear over it, and nothing
//! is drawn beside a video fitted inside the screen. The key's lower plane shows white where
//! the video is, at the video plane's alpha, in the same commit (`sp_kms`): the key is the
//! slide's alpha over a solid video. A dissolve in which the video comes or goes starts from
//! or ends at a whole picture that is not solid all over, so the video's plane is faded under
//! the mix of the two (`sp_kms::plan::video_comes`, `video_goes`), and the key's mirror of
//! that mix is made from the two pictures (`sp_kms::plan::mirror_mix_rows`).
//!
//! A commit is not made before the one before it has reached the display, which is what paces
//! a fade's steps to the display, as a window's next picture does.

use std::any::Any;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sp_model::Uuid;
use sp_render::{Solid, SolidPass, target_texture, wgpu};

use super::{
    Between, Draw, For, Frame, Held, KeptBelow, Onto, Output, OverVideo, Part, PreviewPixels, Steady, Target, Why,
    copies_preview, into_texture,
};

mod moves;

pub(super) use moves::{LeftMove, Moves};

/// A display's planes, as a screen is shown on them.
pub(super) struct OnPlanes {
    screen: sp_kms::Screen,
    /// See `Target::in_texture`.
    pub(super) in_texture: bool,
    /// What a see-through picture or a key is made solid in before it is read back.
    solid: Option<wgpu::Texture>,
    /// Why pictures were painted and not shown by the planes as they are, each said in the log once.
    said: Vec<&'static str>,
    /// How a see-through screen's fades are shown, and why, each said in the log once
    /// (`Output::say_fade_road`).
    fade_said: Vec<&'static str>,
    /// The screen's last picture was a video's on the lower plane, with the slide over it.
    video_on_plane: bool,
    /// How many pictures in a row were, for the log.
    video_pictures: u64,
    /// How many of the video's pictures went onto its plane since the minute's line in the log.
    minute_pictures: u64,
    /// The display would not take a picture of this video on a plane: that video's are
    /// painted from then on. The next video is tried on the plane again.
    video_refused: Refused,
    /// The display would not take an object on a plane of its own over a video (`Between::Slide`):
    /// the rest of that fade is mixed.
    apart_refused: bool,
    /// A picture was shown with no texture since the GPU was last handed the thread's work
    /// (see `Output::hand_over_for_planes`).
    direct: bool,
    /// How many of videos' pictures the display had said it showed on the video's plane when
    /// that was last counted (`sp_kms::Screen::video_pictures`).
    counted: u64,
    /// How long after they were due the video's pictures reached the display.
    reached: Reached,
    /// For the sync trace: how long after their sound was heard they reached it.
    with_sound: WithSound,
    /// For a fill whose key leaves beside it: what the log last said of the two outputs.
    pair_said: Option<sp_kms::PairFacts>,
}

impl OnPlanes {
    /// The display itself, let go of with nothing of the graphics device it was drawn with.
    pub(super) fn into_screen(self) -> sp_kms::Screen {
        self.screen
    }
}

/// How solid a live source's plane is (`frames`, the video playing): as the screens paint a
/// source, whole while it sends and for two seconds after its last picture, then fading out over
/// half a second, and in again when it is back (`sp_render::ndi_visibility`). Before, its last
/// picture stayed on the plane for as long as the source was shown. Solid for a video.
fn live_alpha(frames: Option<&sp_video::Frames>) -> u16 {
    plane_alpha(frames.and_then(sp_video::Frames::live_source).map_or(1.0, |source| super::live_visible(&source)))
}

/// A plane's alpha for a picture this visible (0 to 1).
fn plane_alpha(visible: f32) -> u16 {
    (visible.clamp(0.0, 1.0) * f32::from(sp_kms::plan::SOLID)).round() as u16
}

/// How long after they were put out a video's pictures reached the display (a live source's
/// after its sender stamped them): for the sound to be timed by (`sp_video::set_shown_after`),
/// and over each second for the sync trace.
#[derive(Default)]
struct Reached {
    /// A live source's, smoothed: its sound waits that long.
    smoothed: sp_kms::plan::Smoothed,
    /// A video's: how long before its sound each picture is put out; and which video's
    /// (each starts anew).
    lead: sp_kms::plan::Lead,
    lead_of: Option<u64>,
    /// What the sound is timed by now, in seconds.
    told: f64,
    /// The second's: how many, their sum, the least and the most, in seconds; and when it began.
    count: u32,
    sum: f64,
    least: f64,
    most: f64,
    since: Option<Instant>,
}

impl Reached {
    /// A picture reached the display `after` (seconds, less than 0 for one shown before it was
    /// due) it was put out, and a video's `after_sound` after its sound was heard, where its
    /// player said when that is; on a display whose refresh lasts `period`, which passed
    /// pictures before it over for want of room if `crowded`. What the sound is timed by after
    /// it, and whether the display passes the video's next picture over.
    fn add(
        &mut self,
        after: f64,
        live: bool,
        feed: Option<u64>,
        after_sound: Option<f64>,
        period: Duration,
        crowded: bool,
    ) -> sp_kms::plan::Led {
        let led = if live {
            sp_kms::plan::Led { lead: self.smoothed.add(after).max(0.0), pass_over: false }
        } else {
            if self.lead_of != feed {
                (self.lead, self.lead_of) = (sp_kms::plan::Lead::default(), feed);
            }
            self.lead.reached(after, after_sound, period.as_secs_f64(), crowded)
        };
        self.told = led.lead;
        if self.count == 0 {
            (self.least, self.most) = (after, after);
        }
        self.count += 1;
        self.sum += after;
        self.least = self.least.min(after);
        self.most = self.most.max(after);
        led
    }

    /// The trace's line for the second, once a second; it starts the next.
    fn said(&mut self, now: Instant, name: &str, live: bool) -> Option<String> {
        let since = *self.since.get_or_insert(now);
        if now.duration_since(since) < Duration::from_secs(1) || self.count == 0 {
            return None;
        }
        let ms = |seconds: f64| seconds * 1000.0;
        let timed = match self.lead.lands().filter(|_| !live) {
            Some(lands) => format!(
                "put out {:.1} ms before their sound, for the refresh {:.1} ms after it",
                ms(self.told),
                ms(lands)
            ),
            None => format!("smoothed {:.1}", ms(self.told)),
        };
        let words = format!(
            "sync picture on \"{name}\": {} pictures reached the display {:.1} ms after {} (least {:.1}, most {:.1}; {timed})",
            self.count,
            ms(self.sum / f64::from(self.count)),
            if live { "their sender stamped them" } else { "they were put out" },
            ms(self.least),
            ms(self.most),
        );
        (self.count, self.sum, self.since) = (0, 0.0, Some(now));
        Some(words)
    }
}

/// For the sync trace: over each second, how long after its sound was heard each of a video's
/// pictures reached the display (less than 0: before). The display says when each picture
/// reached it (the refresh that showed it), and the video's player how long after a picture's
/// due instant its sound is heard (`sp_video::heard_after_due`): the sound card's place, at the
/// refresh a picture went out on, against the picture's own time in the video.
#[derive(Default)]
struct WithSound {
    feed: u64,
    count: u32,
    sum: f64,
    least: f64,
    most: f64,
    since: Option<Instant>,
    /// The video whose first pictures each get a line of their own, and how many have.
    first_of: (u64, u32),
}

/// How many of a video's first pictures the sync trace says one by one (its first second).
const FIRST_SAID: u32 = 30;

/// A new picture cut in on a display's planes, until its line in the log is said
/// (`Output::say_cut_shown`).
pub(super) struct CutShown {
    /// The screen it was shown on, and the look's number there (`sp_kms::Screen::asked`).
    screen: Uuid,
    look: u64,
    /// When the drawing that showed it was asked for (`Output::drawing_asked`).
    asked: Instant,
}

/// How often the screens' thread, resting, looks for the display's answer to a cut.
const CUT_LOOK_EVERY: Duration = Duration::from_millis(10);
/// How long a cut's line in the log waits for the display's answer before it is never said
/// (a commit is given up after six refreshes, and a tenth of a second at least).
const CUT_SAID_MOST: Duration = Duration::from_secs(1);

impl WithSound {
    /// Which of the video `feed`'s first [`FIRST_SAID`] pictures to reach the display this one
    /// is, counted from 1; `None` after those.
    fn first(&mut self, feed: u64) -> Option<u32> {
        if self.first_of.0 != feed {
            self.first_of = (feed, 0);
        }
        (self.first_of.1 < FIRST_SAID).then(|| {
            self.first_of.1 += 1;
            self.first_of.1
        })
    }

    /// A picture of the video `feed` reached the display `after` seconds after its sound was
    /// heard, at `now`; the line for the second before, once a second or when another video's
    /// pictures come.
    fn add(&mut self, feed: u64, after: f64, now: Instant, name: &str) -> Option<String> {
        let since = *self.since.get_or_insert(now);
        let said = (self.count > 0 && (feed != self.feed || now.duration_since(since) >= Duration::from_secs(1))).then(|| {
            format!(
                "sync at the display \"{name}\": {} pictures of video {} reached it {:.1} ms after their sound was heard \
                 (least {:.1}, most {:.1})",
                self.count,
                self.feed,
                self.sum / f64::from(self.count) * 1000.0,
                self.least * 1000.0,
                self.most * 1000.0,
            )
        });
        if said.is_some() {
            (self.count, self.sum, self.since) = (0, 0.0, Some(now));
        }
        if self.count == 0 {
            (self.least, self.most) = (after, after);
        }
        self.feed = feed;
        self.count += 1;
        self.sum += after;
        self.least = self.least.min(after);
        self.most = self.most.max(after);
        said
    }
}

/// Which build of which slide: the clicks done, and when the slide was on and the last click came.
pub(super) type BuildAt = (usize, Instant, Instant);

/// The one object that fades or moves alone on its slide ([`sp_model::Slide::one_on_its_way`]), shown by
/// a display's planes.
pub(super) struct BuildFade {
    id: Uuid,
    at: BuildAt,
    one: sp_model::OneOnItsWay,
    way: Way,
    /// How much of it the screen shows, and how far from where its picture has it ([`Moves`]).
    shows: f32,
    by: (i32, i32),
    /// For the log: since when, and how many steps.
    since: Instant,
    steps: u32,
}

/// How the display shows an object that is on its way.
enum Way {
    /// It only fades: from the slide without it to the slide with it, whether it comes or leaves, each
    /// painted once.
    Fade(Box<super::Fade>),
    /// It moves, and may fade too: its picture alone, painted once.
    Moves(Box<Moves>),
}

impl Way {
    /// The slide kept over a video, where one plays under it.
    fn over(&self) -> Option<&Steady> {
        match self {
            Way::Fade(fade) => fade.over.as_ref().map(|over| &over.to),
            Way::Moves(moves) => moves.over(),
        }
    }
}

/// Such a fade is a dissolve, by as much as the object shows.
const BUILD_LOOK: sp_model::Transition = sp_model::Transition {
    kind: sp_model::TransitionKind::Dissolve,
    direction: sp_model::Direction::FromLeft,
    seconds: 0.0,
};

/// How long after its click, in seconds, a build is still taken to be setting off.
const SETS_OFF: f32 = 0.15;

/// How such a fade was drawn over a video, for the log, where the object had a plane of its own
/// (`super::fade_road_words` has the others).
const BUILD_APART: &str = "by the alpha of a plane of its own, over the slide's and the video's";

/// What decides whether an object that fades alone on its slide is shown by the display's planes
/// (`Output::build_road`), beside what the screen shows with it.
#[derive(Clone, Copy)]
struct BuildRoad {
    /// Nothing but this one display is drawn for: no second screen, NDI source, DeckLink output or
    /// window with a preview.
    alone: bool,
    /// Slides are painted on the processor, and pictures are kept for fades.
    kept_as_pixels: bool,
    /// The screen's picture is solid, all of the display's, and the slide covers all of it. (An
    /// object is cut to its slide while it fades, and not once it is there.)
    whole: bool,
    /// Nothing else changes by itself: no fade, scrolling words, clock, or video above the slide.
    stands: bool,
    /// A video is behind the slide, and whether the slide can be kept over it on its own plane.
    video: Option<bool>,
}

/// Whether the planes show it, and whether over a video; `None`: painted at each step.
fn build_road(road: BuildRoad) -> Option<bool> {
    let fits = road.alone && road.kept_as_pixels && road.whole && road.stands && road.video != Some(false);
    fits.then_some(road.video.is_some())
}

impl OnPlanes {
    /// Counts the video's pictures the display has said it showed on its plane since they were
    /// last counted: each once, whoever put it there (the video's player, or a drawing).
    fn count_video_pictures(&mut self) {
        let (reached, _) = self.screen.video_pictures();
        let more = reached.saturating_sub(std::mem::replace(&mut self.counted, reached));
        self.video_pictures += more;
        self.minute_pictures += more;
    }
}

impl Output {
    /// A display to show a screen on (`OutputMsg::AddPlanes`).
    pub(super) fn add_planes(&mut self, id: Uuid, name: String, screen: sp_kms::Screen) {
        let (width, height) = screen.size();
        // (A window's facts, for the code that asks a screen its size: a display's planes are
        // never set up as a surface is.)
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: wgpu::TextureFormat::Rgba8Unorm,
            width,
            height,
            present_mode: wgpu::PresentMode::AutoVsync,
            color_space: wgpu::SurfaceColorSpace::Auto,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
        };
        crate::applog::event("output", &format!("\"{name}\" is shown on its display's planes, {width} x {height}"));
        // A fade's sides are shown from their pixels here, and seldom drawn from their textures.
        self.painter.send_sides_late(true);
        // A screen has one display: a new one takes the old one's place.
        self.targets.retain(|target| target.id != id);
        self.targets.push(Target {
            id,
            name,
            onto: Onto::Planes(Box::new(OnPlanes {
                screen,
                in_texture: false,
                solid: None,
                said: Vec::new(),
                fade_said: Vec::new(),
                direct: false,
                video_on_plane: false,
                video_pictures: 0,
                minute_pictures: 0,
                video_refused: Refused::default(),
                apart_refused: false,
                counted: 0,
                reached: Reached::default(),
                with_sound: WithSound::default(),
                pair_said: None,
            })),
            pass: None,
            // Made at the screen's size when a picture is first painted into it.
            texture: target_texture(&self.device, 1, 1),
            config,
            part: None,
            shown: None,
            fade: None,
            code: super::CodeKept::default(),
            configured: true,
            trouble: crate::applog::Lasting::default(),
            debt: super::Debt::default(),
            // (A display's planes have no window to lose a first picture.)
            first: super::debt::First::Past,
            passed_over: None,
            passed_over_said: false,
            minimised: false,
            pretend_panic: false,
            picture_in_hand: false,
            close: None,
            close_shown: None,
            close_tries: 0,
        });
        self.settle_parts();
    }

    /// Shows a picture on a screen's planes with no texture, where that can be (see the
    /// module's notes), and says how it went. `None` for a window, and for a picture that
    /// must be painted into the screen's texture first, which is then of the screen's size.
    pub(super) fn present_on_planes(
        &mut self,
        index: usize,
        draw: &Draw<'_>,
        see_through: Option<crate::screens::Alpha>,
    ) -> Option<Result<(), (Why, String)>> {
        // A see-through screen is painted on clear, and its key (if one leaves beside it)
        // shows how solid each pixel is; a solid screen's key is white all over.
        let clear = see_through.is_some();
        let Onto::Planes(planes) = &mut self.targets[index].onto else { return None };
        planes.screen.set_key_solid(!clear);
        let leaving = matches!(draw, Draw::Leave(_, _, weights) if weights.to < 1.0);
        let target = &self.targets[index];
        if let Onto::Planes(planes) = &target.onto
            && refusal_asked(&target.name, leaving)
        {
            planes.screen.refuse_next();
        }
        let (id, w, h) = (target.id, target.wide(), target.high());
        let has_keys =
            (0..self.targets.len()).any(|key| key != index && self.window_fill(self.targets[key].id) == Some(index));
        // Whether a slide kept over a video went onto the planes with the video on its own.
        let mut laid = false;
        let shown = if see_through == Some(crate::screens::Alpha::Straight) {
            Err(
                "the screen is see-through with its colours sent straight (a plane shows them multiplied by their alpha)",
            )
        } else if has_keys {
            Err("another screen shows its key on a display of its own")
        } else if target.part.is_some() {
            Err("the screen uses only a part of its display")
        } else {
            // A slide kept over a video that can't go onto the video's plane is painted as any
            // scene is: on the processor, with the video's newest picture, and shown with one copy.
            let over_video = match draw {
                Draw::Laid(_) => Some(self.laid_on_planes(index)),
                _ => None,
            };
            if let Some(Err(why)) = &over_video {
                self.video_into_texture();
                self.say_painted(index, why);
            }
            laid = matches!(over_video, Some(Ok(_)));
            match (draw, over_video) {
                (Draw::Laid(_), Some(Ok(shown))) => Ok(shown),
                (Draw::Scene(scene) | Draw::Laid(scene), _) => {
                    // (Painted with the video's newest picture, if the video is in it.)
                    self.video_into_texture();
                    let painting = Instant::now();
                    let pixels = if clear {
                        self.painter.paint_pixels_clear(scene, w, h)
                    } else {
                        self.painter.paint_pixels(scene, w, h)
                    };
                    self.held.since(Part::Paint, For::Window(id), painting);
                    self.say_left_to_gpu();
                    match pixels {
                        Some(pixels) => Ok(self.show_pixels(index, &pixels)),
                        None if self.painter.paints_on_processor() => Err("the processor's painter left it to the GPU"),
                        None => Err("slides are painted on the GPU on this computer"),
                    }
                }
                (Draw::Blend(from, to, weights), _) => self.blend_on_planes(index, from, to, *weights),
                (Draw::Over(from, to, weights, under, kept), _) => {
                    self.over_on_planes(index, from, to, *weights, under, *kept)
                }
                (Draw::Leave(from, to, weights), _) => self.leave_on_planes(index, from, to, *weights),
                (Draw::Moved(moves, by, shows), _) => self.moved_on_planes(index, moves, *by, *shows),
            }
        };
        let target = &mut self.targets[index];
        if let Onto::Planes(planes) = &mut target.onto {
            // (A fade in which the video goes ends with the new picture whole.)
            let moves_over = matches!(draw, Draw::Moved(moves, ..) if moves.over().is_some());
            let on_plane = shown.is_ok() && (laid || leaving || moves_over || matches!(draw, Draw::Over(..)));
            // The log says when a video goes onto its plane and when it leaves, not each picture.
            if on_plane && !planes.video_on_plane {
                let words = "the video is shown from the display's own memory, on a plane under the slide's";
                crate::applog::event("output", &format!("\"{}\": {words}", target.name));
            }
            planes.count_video_pictures();
            if !on_plane && planes.video_on_plane {
                let pictures = std::mem::take(&mut planes.video_pictures);
                let (_, missed) = planes.screen.video_pictures();
                let [refused, slow, late, never] = planes.screen.held_up();
                let words = format!(
                    "the video's plane showed {pictures} pictures (since the screen opened, {missed} that came \
                     for it were passed over; the display refused {refused} commits, took two refreshes for \
                     {slow}, was heard late {late} times and never answered {never}); this one is not on it"
                );
                crate::applog::event("output", &format!("\"{}\": {words}", target.name));
            }
            planes.video_on_plane = on_plane;
            // A fill and its key: how the two outputs were lit, said once, and any commit the
            // two took a refresh apart, said when it happens.
            if matches!(shown, Ok(Ok(()))) || planes.pair_said.is_some() {
                let facts = planes.screen.pair();
                if let Some(facts) = facts.filter(|facts| planes.pair_said.as_ref() != Some(facts)) {
                    crate::planes::note_pair(id, facts.clone());
                    let before = planes.pair_said.replace(facts.clone());
                    if let Some(words) = pair_words(before.as_ref(), &facts) {
                        crate::applog::event("output", &format!("\"{}\": {words}", target.name));
                    }
                }
            }
        }
        match shown {
            Ok(shown) => {
                // The display would not take it, whatever its reason: it is tried again.
                if let Onto::Planes(planes) = &mut self.targets[index].onto {
                    planes.direct = true;
                }
                Some(shown.map_err(|e| match refused(&e) {
                    Why::Busy => (Why::Busy, format!("the display is still taking the picture before ({e})")),
                    why => (why, format!("the display did not take the picture ({e})")),
                }))
            }
            Err(why) => {
                // (What is painted is painted with the video's newest picture.)
                self.video_into_texture();
                let target = &mut self.targets[index];
                if (target.texture.width(), target.texture.height()) != (w, h) {
                    target.texture = target_texture(&self.device, w, h);
                }
                self.say_painted(index, why);
                None
            }
        }
    }

    /// Whether a fade of the screen at `index` keeps its two sides painted on clear: a
    /// see-through screen whose colours are sent multiplied by their alpha, on a display whose
    /// planes fade two pictures by their alphas, with the slides painted on the processor. The
    /// planes then show each side as it is and step the fade by two numbers, and a key beside
    /// the screen follows by its mirrors. Any other see-through screen's fade is drawn whole
    /// at each step, as before.
    pub(super) fn fades_clear_on_planes(&self, index: usize) -> bool {
        self.clear_fade_road(index) == Some(Ok(()))
    }

    /// `fades_clear_on_planes`, with why not; `None` for a screen in a window.
    fn clear_fade_road(&self, index: usize) -> Option<Result<(), &'static str>> {
        let target = self.targets.get(index)?;
        let Onto::Planes(planes) = &target.onto else { return None };
        // (A picture in a part of the display is put there on the GPU, as a key's is.)
        let key_from_picture = target.part.is_some()
            || (0..self.targets.len()).any(|key| key != index && self.window_fill(self.targets[key].id) == Some(index));
        Some(super::fades_clear(super::ClearRoad {
            see_through: self.see_through(target.id),
            key_from_picture,
            on_processor: self.painter.paints_on_processor(),
            planes_blend: planes.screen.blends(sp_kms::plan::Alphas { from: 0, to: 0 }),
        }))
    }

    /// Whether the steps of a fade under way on the screen at `index` are shown by its planes'
    /// alphas (`super::StepRoad::Planes`): the planes fade two see-through pictures so
    /// (`fades_clear_on_planes`), and the fade keeps both its sides as pixels of the display's
    /// size, painted on clear (`Output::cache_sides`: a see-through screen's fade keeps no
    /// other kind). Asked at each step: a side the processor's painter left to the GPU has no
    /// pixels, and what shows a key may change while a fade runs.
    pub(super) fn steps_clear_on_planes(&self, index: usize, fade: &super::Fade) -> bool {
        let Some((from, to)) = &fade.cache else { return false };
        let target = &self.targets[index];
        let size = (target.wide(), target.high());
        self.fades_clear_on_planes(index)
            && from.size() == size
            && to.size() == size
            && self.painter.side_pixels(from).is_some()
            && self.painter.side_pixels(to).is_some()
    }

    /// Says in the log, once for each road and reason, how the fades of a see-through screen on
    /// a display's planes are shown: by the planes' alphas, or painted whole at each step and
    /// why. Nothing for a solid screen or one in a window.
    pub(super) fn say_fade_road(&mut self, index: usize, road: super::StepRoad, sides_kept: bool) {
        const KEYED: &str = "its fades are shown by the display's planes: the two pictures, kept, each on a plane of \
                             its own, and only the planes' alphas change at each refresh; its key's planes show \
                             their mirrors at the same alphas, in the same commits";
        const ALONE: &str = "its fades are shown by the display's planes: the two pictures, kept, each on a plane of \
                             its own, and only the planes' alphas change at each refresh";
        const NOT_KEPT: &str = "the fade's two pictures were not kept as pixels (a video plays or a picture moves, \
                                the fade's pictures are not kept, or the painter left one to the GPU)";
        let said = match (road, self.clear_fade_road(index)) {
            (super::StepRoad::Kept, _) | (_, None) => return,
            (super::StepRoad::Planes, _) => match &self.targets[index].onto {
                Onto::Planes(planes) if planes.screen.pair().is_some() => (KEYED, None),
                _ => (ALONE, None),
            },
            (super::StepRoad::Painted, Some(Err(why))) => (why, Some(why)),
            (super::StepRoad::Painted, Some(Ok(()))) if sides_kept => return,
            (super::StepRoad::Painted, Some(Ok(()))) => (NOT_KEPT, Some(NOT_KEPT)),
        };
        let target = &mut self.targets[index];
        let Onto::Planes(planes) = &mut target.onto else { return };
        let (key, why) = said;
        if planes.fade_said.contains(&key) {
            return;
        }
        planes.fade_said.push(key);
        let words = match why {
            None => key.to_owned(),
            Some(why) => format!(
                "each step of its fades is painted whole, not shown by the display's planes' alphas, because {why}"
            ),
        };
        crate::applog::event("output", &format!("\"{}\": {words}", target.name));
    }

    /// Says in the log, once for each reason, why a screen's picture did not go onto the
    /// planes as it is and was painted.
    fn say_painted(&mut self, index: usize, why: &'static str) {
        let target = &mut self.targets[index];
        if let Onto::Planes(planes) = &mut target.onto
            && !planes.said.contains(&why)
        {
            planes.said.push(why);
            crate::applog::event(
                "output",
                &format!(
                    "\"{}\": a picture is painted, not shown by the display's planes as it is, because {why}",
                    target.name
                ),
            );
        }
    }

    /// Which build the screens are in.
    pub(super) fn build_at(&self) -> BuildAt {
        (self.frame.build_step, self.slide_on, self.step_at)
    }

    /// Whether the screen at `index` shows an object that fades alone by its planes now
    /// ([`build_road`]), and whether over a video.
    fn build_road(&self, index: usize, frame: &Frame) -> Option<bool> {
        let target = self.targets.get(index)?;
        let Onto::Planes(planes) = &target.onto else { return None };
        let id = target.id;
        let (w, h) = (target.wide(), target.high());
        let (x, y, wide, high) = self.placement_of(id).slide_area(w, h);
        let covered = x <= 0.0 && y <= 0.0 && x + wide >= f64::from(w) && y + high >= f64::from(h);
        let plays = self.plays_video() || self.video_picture.is_some();
        build_road(BuildRoad {
            alone: self.targets.len() == 1 && self.ndi.is_empty() && self.decklink.is_empty() && copies_preview(),
            kept_as_pixels: self.fade_cache && self.painter.paints_on_processor() && !self.round.slow,
            whole: self.see_through(id).is_none()
                && target.part.is_none()
                && covered
                && super::slide_shown(&self.look_of(id), frame)
                && planes.screen.blends(sp_kms::plan::Alphas { from: 0, to: 0 }),
            stands: self.fading.is_none()
                && target.fade.is_none()
                && self.slide_stands(id, frame)
                && self.announced_video().is_none()
                && !self.audience_ticks()
                && !self.scrolling()
                && !self.marks_move(),
            video: plays.then(|| self.keeps_video_on_plane(index, frame)),
        })
    }

    /// In a whole drawing that doesn't fade: shows the screen at `index` the first step of the one
    /// object that fades in or out alone on its slide (or the next one, after anything else was
    /// drawn meanwhile), by the display's planes. The slide without it and the slide with it are
    /// painted once each, and the steps after it (`step_build`) paint nothing: `1 - a` of the one
    /// and `a` of the other is the slide with the object at `a` of its strength, whatever lies
    /// under it or on it. One that moves too has a plane of its own, with its picture alone (`moves_of`).
    ///
    /// Over a video the slide without it is on a plane above the video's, and what
    /// it adds on one above that (`laid_apart`); without such a plane the two are mixed into one, as
    /// in any fade over a video.
    ///
    /// Painted whole at each step, a full-screen picture showed 25 steps a second on a Raspberry
    /// Pi 4. False, with nothing shown, for any build that is still painted so.
    pub(super) fn begin_build_fade(&mut self, index: usize, frame: &Frame) -> bool {
        let at = self.build_at();
        if self.build_painted.is_some_and(|(painted, _)| painted == at) {
            return false;
        }
        let Some(over_video) = self.build_road(index, frame) else { return false };
        let clock = self.build_clock();
        let id = self.targets[index].id;
        let theme = super::screen_theme(&self.themes, id, &frame.theme);
        let one = frame.slide.as_deref().and_then(|slide| {
            let in_version = frame.version.and_then(|version| theme.slide_in_version(slide, version));
            in_version.as_ref().unwrap_or(slide).one_on_its_way(&theme, clock)
        });
        let Some(one) = one else { return false };
        let began = Instant::now();
        let way = match one.only_fades {
            true => self.build_sides(index, frame, clock, over_video).map(|fade| Way::Fade(Box::new(fade))),
            false => self.moves_of(index, frame, clock, over_video, &one).map(|moves| Way::Moves(Box::new(moves))),
        };
        self.build_side = None;
        let Some(way) = way else {
            // (Asked again at each step, they would be painted again for nothing.)
            self.build_painted = Some((at, Duration::ZERO));
            return false;
        };
        // (Its pictures took a tenth of a second on a Raspberry Pi 4. One that moves sets off only now:
        // it would first be seen well on its way.)
        if matches!(way, Way::Moves(_)) && clock.step > 0 && clock.since_step < SETS_OFF {
            self.step_at += began.elapsed();
        }
        let (at, since) = (self.build_at(), Instant::now());
        self.build_fade = Some(BuildFade { id, at, one, way, shows: f32::NAN, by: (0, 0), since, steps: 0 });
        let shown = self.show_build_step(false);
        if !shown {
            self.build_fade = None;
        }
        shown
    }

    /// The two slides such a fade goes between, kept as pixels; `None` when the painter left one to
    /// the GPU.
    fn build_sides(
        &mut self,
        index: usize,
        frame: &Frame,
        clock: sp_model::BuildClock,
        over_video: bool,
    ) -> Option<super::Fade> {
        let target = &self.targets[index];
        let (id, w, h) = (target.id, target.wide(), target.high());
        let whole = |output: &mut Output, there: bool| {
            output.build_side = Some((clock, there));
            let scene = output.scene_for(id, frame, w, h);
            let side = output.cache_with(For::Window(id), |painter, device, queue| {
                painter.cache_whole(device, queue, &scene, w, h)
            })?;
            output.painter.side_pixels(&side).is_some().then_some((scene, side))
        };
        let (from, to, cache, over) = if over_video {
            self.build_side = Some((clock, false));
            let from = self.split_side(For::Window(id), id, frame, w, h)?;
            self.build_side = Some((clock, true));
            let to = self.split_side(For::Window(id), id, frame, w, h)?;
            let (without, with) = (self.painter.over_pixels(&from.side)?, self.painter.over_pixels(&to.side)?);
            let laid = self.laid_apart(index, &without, &with);
            let scenes = (from.side.scene().clone(), to.side.scene().clone());
            (scenes.0, scenes.1, None, Some(OverVideo { from: from.side, to, kept_below: None, laid }))
        } else {
            let ((from, without), (to, with)) = (whole(self, false)?, whole(self, true)?);
            (from, to, Some((without, with)), None)
        };
        Some(super::Fade { from, to, cache, over, leaves: None, waits_for_video: false })
    }

    /// What to lay over the slide `without` the object, on a plane of its own above it, so that the
    /// display fades the object in or out over a video by that plane's alpha. `None` where it has no
    /// plane for it, or the slide `with` the object can't be made so: the two are then mixed at each
    /// step, which took 14 to 22 ms over a playing video on a Raspberry Pi 4 at 1080p.
    fn laid_apart(
        &mut self,
        index: usize,
        without: &sp_render::Pixels,
        with: &sp_render::Pixels,
    ) -> Option<sp_render::Pixels> {
        let target = &mut self.targets[index];
        let (w, h) = (u16::try_from(target.wide()).ok()?, u16::try_from(target.high()).ok()?);
        let Onto::Planes(planes) = &mut target.onto else { return None };
        planes.apart_refused = false;
        if !planes.screen.shows_apart() {
            return None;
        }
        let mut fits = false;
        let laid = sp_render::Pixels::filled(w, h, |into| {
            fits = sp_kms::plan::laid_over(without.bytes(), with.bytes(), into);
        });
        fits.then_some(laid)
    }

    /// Whether the display refused the object of the last such fade its own plane (`OnPlanes::apart_refused`).
    fn apart_refused(&self, index: usize) -> bool {
        matches!(&self.targets[index].onto, Onto::Planes(planes) if planes.apart_refused)
    }

    /// The next step of such a fade, for the refresh it will be shown at; false when there is none,
    /// or it is over: everything is then drawn whole.
    pub(super) fn step_build(&mut self) -> bool {
        if self.build_fade.is_none() {
            return false;
        }
        let new_picture = self.take_video_picture();
        let frame = self.frame.clone();
        let goes_on = self.build_fade.as_ref().is_some_and(|build| {
            let same_video = build.way.over().is_none_or(|kept| self.kept_holds(kept, &frame));
            build.at == self.build_at()
                && self.targets.first().is_some_and(|target| target.id == build.id)
                && self.build_road(0, &frame) == Some(build.way.over().is_some())
                && same_video
        });
        self.round.begin();
        let shown = goes_on && self.show_build_step(new_picture);
        self.end_round();
        shown
    }

    /// Shows the screen the fade as it is when the step lands. False when it is over by then, and
    /// when the display would not take the step: it goes on painted, from the same moment.
    fn show_build_step(&mut self, new_picture: bool) -> bool {
        let Some(mut build) = self.build_fade.take() else { return false };
        let Some(index) = self.targets.iter().position(|target| target.id == build.id) else { return false };
        let ahead = self.step_lands_in(index);
        let clock = self.build_clock_in(ahead);
        let (place, shows) = build.one.stands(clock);
        let by = if let Way::Moves(moves) = &build.way { moves.by(place) } else { (0, 0) };
        let as_shown = shows == build.shows && by == build.by;
        // (One that moves is first shown where it comes to rest, by the plane too: the whole slide takes
        // a moment to paint.)
        if !build.one.is_going(clock) && (as_shown || matches!(build.way, Way::Fade(_))) {
            // (Nothing else on the slide was on its way: all of it is there, or gone, from now on,
            // and the whole drawing finds it painted already.)
            build.shows = f32::NAN;
            self.builds_done = super::BuildsDone::all(true);
            let seconds = build.since.elapsed().as_secs_f32().max(0.001);
            crate::applog::event(
                "output",
                &format!(
                    "An object's {} of {seconds:.2} s drew {} pictures ({:.0} a second), {}",
                    if matches!(build.way, Way::Fade(_)) { "fade" } else { "move" },
                    build.steps,
                    build.steps as f32 / seconds,
                    match &build.way {
                        Way::Moves(moves) => moves.words(),
                        Way::Fade(fade) => match &fade.over {
                            Some(OverVideo { laid: Some(_), .. }) if !self.apart_refused(index) => BUILD_APART,
                            over => super::fade_road_words(true, over.is_some(), over.is_none()),
                        },
                    }
                ),
            );
            self.build_fade = Some(build);
            return false;
        }
        // (While it waits to start, the screen shows this very step.)
        if as_shown && !new_picture {
            self.build_fade = Some(build);
            return true;
        }
        if let Way::Moves(moves) = &build.way
            && !moves.placed
            && let Some(as_one) = self.before_its_planes(index, moves, by, shows)
        {
            if as_one {
                build.steps += u32::from(!as_shown);
                (build.shows, build.by) = (shows, by);
                self.targets[index].shown = Some(moves.scene(by, shows));
            }
            self.build_fade = Some(build);
            return true;
        }
        let (w, h) = (self.targets[index].wide(), self.targets[index].high());
        let draw = match &build.way {
            Way::Fade(fade) => fade.plain(BUILD_LOOK, shows),
            Way::Moves(moves) => Some(Draw::Moved(moves, by, shows)),
        };
        let Some(draw) = draw else { return false };
        let drawn = self.present_draw(index, draw, super::Pace::Step);
        if super::step_never_drawn(drawn) {
            self.build_painted = Some((build.at, ahead));
            // (What the screen shows still is the step before.)
            self.build_fade = Some(build);
            return false;
        }
        if drawn.is_ok() {
            // (A picture of the video alone is no step of the fade.)
            build.steps += u32::from(!as_shown);
            (build.shows, build.by) = (shows, by);
            if let Way::Moves(moves) = &mut build.way {
                moves.placed = true;
            }
            // (What a fade to the next slide starts from, should it come now.)
            self.targets[index].shown = Some(match &build.way {
                Way::Fade(fade) => fade.mixed(BUILD_LOOK, shows, w, h),
                Way::Moves(moves) => moves.scene(by, shows),
            });
        }
        self.build_fade = Some(build);
        true
    }

    /// Something else is drawn: such a fade is let go, and begins again from where it is by then if
    /// it still can. Over a video, the slide as the screen shows it now, the object as solid as it
    /// is, is kept as the one over the video, for a fade to the next slide to start from.
    pub(super) fn leave_build_fade(&mut self) {
        let Some(BuildFade { id, way, shows, by, .. }) = self.build_fade.take() else { return };
        let fade = match way {
            // (It is over, or was never shown.)
            _ if !shows.is_finite() => return,
            Way::Fade(fade) => fade,
            Way::Moves(moves) => return self.leave_moves(id, *moves, by, shows),
        };
        let Some(over) = fade.over else { return };
        let OverVideo { from, to, .. } = over;
        let weights = sp_render::blend_weights(BUILD_LOOK.kind, shows);
        let mix = weights.and_then(|weights| sp_kms::plan::over_video(weights.from, weights.to, weights.plus));
        let (Some((mix, _)), Some(without), Some(with), Some(under)) =
            (mix, self.painter.over_pixels(&from), self.painter.over_pixels(&to.side), to.side.under().cloned())
        else {
            return;
        };
        let (Ok(w), Ok(h)) = (u16::try_from(to.size.0), u16::try_from(to.size.1)) else { return };
        let rows = sp_kms::plan::Rows { w: w.into(), h: h.into(), pitch: usize::from(w) * 4, swap: false };
        let mixed = sp_render::Pixels::filled(w, h, |into| {
            sp_kms::plan::mix_rows(without.bytes(), with.bytes(), into, rows, mix);
        });
        self.keep_mixed(to, under, &mixed);
    }

    /// Keeps what a screen shows over its playing video as the slide over it, in the place of `kept`.
    fn keep_mixed(&mut self, kept: Steady, under: sp_render::vello::Scene, mixed: &sp_render::Pixels) {
        let side = self.cache_with(For::Window(kept.id), |painter, device, queue| {
            painter.cache_split_pixels(device, queue, under, mixed)
        });
        if let Some(side) = side {
            self.keep_steady(Steady { side, ..kept });
        }
    }

    /// How many of a video's pictures went onto a screen's video plane since this was last
    /// asked with `reset`, the most of any screen's; `None` with no screen on planes. For the
    /// minute's line in the log.
    pub(super) fn plane_pictures(&mut self, reset: bool) -> Option<u64> {
        let mut most = None;
        for target in &mut self.targets {
            if let Onto::Planes(planes) = &mut target.onto {
                planes.count_video_pictures();
                let pictures = if reset { std::mem::take(&mut planes.minute_pictures) } else { planes.minute_pictures };
                most = Some(most.unwrap_or(0).max(pictures));
            }
        }
        most
    }

    /// Hands the thread's work to the GPU at the end of a drawing in which a screen was shown
    /// with no texture. Pictures are still written into textures on this route (a fade's two
    /// sides as it begins), and nothing else hands
    /// those writes over, which is also when the GPU lets go of what was dropped. Left to wait,
    /// they stayed in the GPU's memory: 1.1 GB after 30 fades on a Raspberry Pi 5, and 3.9 GB
    /// after a minute of a video.
    pub(super) fn hand_over_for_planes(&mut self) {
        // (No fade began from it, and the screen may show something else from now on.)
        self.left_move = None;
        let mut direct = false;
        for target in &mut self.targets {
            if let Onto::Planes(planes) = &mut target.onto {
                direct |= std::mem::take(&mut planes.direct);
            }
        }
        if direct {
            self.queue.submit([]);
        }
    }

    /// Copies a painted picture into a buffer of the screen's display (or finds it in one) and
    /// shows it; the phone pages' live preview is given the same pixels, where it is of this
    /// screen.
    fn show_pixels(&mut self, index: usize, pixels: &sp_render::Pixels) -> std::io::Result<()> {
        let target = &mut self.targets[index];
        let (id, w, h) = (target.id, target.wide(), target.high());
        let Onto::Planes(planes) = &mut target.onto else { return Ok(()) };
        let showing = Instant::now();
        let held = pixels.held();
        planes.screen.show(sp_kms::Pixels { bytes: pixels.bytes(), held: &held })?;
        self.held.since(Part::Present, For::Window(id), showing);
        self.preview_pixels(index, pixels, w, h);
        Ok(())
    }

    /// A step of a fade between two kept pictures as the alphas of two planes; why not, when
    /// the planes can't show it.
    fn blend_on_planes(
        &mut self,
        index: usize,
        from: &sp_render::CachedSide,
        to: &sp_render::CachedSide,
        weights: sp_render::Weights,
    ) -> Result<std::io::Result<()>, &'static str> {
        let target = &mut self.targets[index];
        let (id, w, h) = (target.id, target.wide(), target.high());
        let Onto::Planes(planes) = &mut target.onto else { return Err("it is a window") };
        let (Some(from_pixels), Some(to_pixels)) = (self.painter.side_pixels(from), self.painter.side_pixels(to))
        else {
            return Err("the fade's two pictures are kept on the GPU");
        };
        if from.size() != (w, h) || to.size() != (w, h) {
            return Err("the fade's two pictures are not the display's size");
        }
        let Some(alphas) = sp_kms::plan::alphas(weights.from, weights.to, weights.plus) else {
            return Err("this kind of fade adds to its two pictures");
        };
        if !planes.screen.blends(alphas) {
            return Err("the display's planes can't mix two pictures this way");
        }
        let showing = Instant::now();
        let (from_held, to_held) = (from_pixels.held(), to_pixels.held());
        let shown = planes.screen.blend(
            sp_kms::Pixels { bytes: from_pixels.bytes(), held: &from_held },
            sp_kms::Pixels { bytes: to_pixels.bytes(), held: &to_held },
            alphas,
        );
        self.held.since(Part::Present, For::Window(id), showing);
        // (The phone pages' preview shows whole pictures only: the new one, as the fade ends.)
        if shown.is_ok() && weights.to >= 1.0 {
            self.preview_pixels(index, &to_pixels, w, h);
        }
        Ok(shown)
    }

    /// Whether a whole drawing keeps the slide of a screen over the video's own plane (see
    /// `draw_now`): a screen on planes that may show a video so, with the video's picture in
    /// the display's memory and nothing else moving (`steady_allowed`).
    pub(super) fn keeps_video_on_plane(&self, index: usize, frame: &Frame) -> bool {
        let target = &self.targets[index];
        matches!(&target.onto, Onto::Planes(planes) if !planes.video_refused.holds(playing(&self.frame)))
            && self.video_room.room.is_some()
            && self.fade_cache
            && !self.round.slow
            && target.part.is_none()
            && self.steady_allowed(target.id, frame)
    }

    /// Whether a whole drawing would show a screen the very slide it keeps over the video on
    /// its plane, over the same video: the slide's own part has the content the kept one was
    /// painted from, what lies under it is the same, and no fade is under way. The kept slide
    /// then stands (`draw_now`): nothing is painted for the screen, and no fade is begun from
    /// the slide to itself. `before` looks among the slides kept before the whole drawing
    /// under way, as `draw_now` has put them aside.
    ///
    /// The screens are told what they show again whenever anything is asked of the app, also
    /// when it changes nothing they show: a video asked for while another plays (the one
    /// playing goes on until the new one's first picture has come). Each time, the slide over
    /// the video was painted again and a dissolve from it to itself was shown: 10 to 16 steps
    /// mixed on the processor, 20 to 60 ms each on a Raspberry Pi 4, while the new video opened.
    pub(super) fn slide_stands_over_video(&mut self, index: usize, frame: &Frame, before: bool) -> bool {
        let target = &self.targets[index];
        let (id, w, h) = (target.id, target.wide(), target.high());
        let on_plane = matches!(&target.onto, Onto::Planes(planes) if planes.video_on_plane);
        if !on_plane || target.fade.is_some() || !self.keeps_video_on_plane(index, frame) {
            return false;
        }
        let Some(video) = self.video_picture.clone() else { return false };
        let kept = if before { &self.steady_before } else { &self.steady };
        if !kept.iter().any(|kept| kept.id == id && kept.size == (w, h) && kept.video.same_as(&video)) {
            return false;
        }
        let building = self.held.scene_begins();
        let (parts, under) = self.show_with(id, frame, |fonts, layers, theme| {
            (sp_render::build_layer_parts(fonts, layers, theme, w, h), sp_render::under_of(layers, theme, w, h))
        });
        self.held.scene_built(building, For::Screen(id));
        let content = self.painter.over_content(&parts.over, w, h);
        let kept = if before { &self.steady_before } else { &self.steady };
        let Some(kept) = kept.iter().find(|kept| kept.id == id && kept.size == (w, h)) else { return false };
        slide_stands(StandsRoad {
            same_under: kept.under == under,
            same_over: content.is_some_and(|content| kept.side.over_is(content)),
            kept_as_pixels: self.painter.over_pixels(&kept.side).is_some(),
        })
    }

    /// Whether a drawing for the video's new picture paints nothing for a screen: it showed the
    /// last picture on the video's own plane, under the slide kept over it (`laid_on_planes`),
    /// and the new one is in the display's memory too. The slide painter is then asked for
    /// nothing for it (`pictures_of`): asked for the slide and the video painted whole, it
    /// painted a picture nothing showed, and the drawing waited for it.
    pub(super) fn lays_video_on_plane(&self, index: usize) -> bool {
        matches!(&self.targets[index].onto, Onto::Planes(planes) if planes.video_on_plane && !planes.video_refused.holds(playing(&self.frame)))
            && self.video_room.room.is_some()
    }

    /// While a drawing waits for its pictures to be painted (`Output::due_now`): a video that
    /// every screen shows on its own plane goes on, each new picture shown under the slide the
    /// screen keeps over it now (`laid_on_planes`), which changes only the lower plane and
    /// copies nothing. Only where the drawing waited for keeps the video on its plane too (the
    /// same video, the slide's part painted alone), so that none of what it waits for is
    /// painted with the video. A screen in a fade over the video shows the picture with the
    /// fade's next step. A picture that is not in the display's memory is left for the drawing.
    pub(super) fn video_while_owed(&mut self) {
        let frame = self.frame.clone();
        if !self.video_stays_on_planes()
            || !(0..self.targets.len()).all(|index| self.keeps_video_on_plane(index, &frame))
        {
            return;
        }
        let Some(frames) = frame.video.as_ref() else { return };
        let small = copies_preview().then(|| self.preview_size());
        let fetching = Instant::now();
        let Output { video_room, video_texture, .. } = self;
        let taken = frames.next_with(|lending| video_room.take(&lending, true, video_texture.as_ref(), small));
        self.held.since(Part::VideoFetch, For::Nothing, fetching);
        let Some(taken) = taken else { return };
        let Some(picture) = taken else {
            // (Taken again, as it is, by whoever takes the video's next picture.)
            frames.lend_again();
            return;
        };
        self.video_picture = Some(picture);
        self.video_pictures += 1;
        let now = Instant::now();
        (self.video_moved_at, self.video_came_at) = (now, Some(now));
        for index in 0..self.targets.len() {
            if self.targets[index].fade.is_some() {
                continue;
            }
            let _ = self.laid_on_planes(index);
        }
    }

    /// The two sides of a dissolve in which a video comes, for a screen on a display's planes:
    /// the picture it starts from, painted whole on the processor (where it was painted to be
    /// shown, so most often found painted already), and the new slide kept on clear over the
    /// video's own plane (`split_side`). Each step then mixes the two into the upper plane's
    /// buffer, over the video's newest picture on the lower (`over_on_planes`), as a dissolve
    /// between two slides over a video is. Before, both pictures and the video were painted at
    /// every step: 12 or 13 steps a second on a Raspberry Pi 5, for the first half second of
    /// every video.
    ///
    /// The lower plane stays solid. With the picture it starts from solid, the dissolve
    /// `(1 - a) * from + a * (slide + (1 - slide's alpha) * video)` is the mix
    /// `(1 - a) * from + a * slide`, whose alpha is `1 - a * (1 - slide's alpha)`, laid over the
    /// whole video: so each step is the app's own dissolve, whatever it starts from (another
    /// slide, a picture behind it, a Backdrop), and no plane's alpha is asked to be other than
    /// solid.
    ///
    /// `None` where the fade goes on painted, as before: a kind of fade other than a dissolve,
    /// a screen whose last picture had a video on its plane already (what the fade starts from
    /// holds a picture of that video the processor doesn't have), slides painted on the GPU, or
    /// a video that would not go onto its plane under the new slide.
    pub(super) fn video_comes_on_plane(&mut self, index: usize, frame: &Frame) -> Option<OverVideo> {
        let target = &self.targets[index];
        let (id, w, h) = (target.id, target.wide(), target.high());
        let dissolves = self.fading.is_some_and(|(_, look)| look.kind == sp_model::TransitionKind::Dissolve);
        let shown_whole = matches!(&target.onto, Onto::Planes(planes) if !planes.video_on_plane);
        let left = self.left.iter().position(|left| left.id == id && left.size == (w, h));
        let road = ComesRoad {
            dissolves,
            shown_whole,
            left_kept: left.is_some(),
            on_processor: self.painter.paints_on_processor(),
        };
        if !comes_on_plane(road) || !self.keeps_video_on_plane(index, frame) {
            return None;
        }
        let from = target.fade.as_ref()?.from.clone();
        let to = self.split_side(For::Window(id), id, frame, w, h)?;
        to.under.media_alone()?;
        let mut kept_below = None;
        let from = match left.filter(|_| !shown_whole) {
            // What the screen showed as the video before left (`keep_left_video`): put together
            // whole, or the slide alone where that video's picture stays on a plane of its own.
            Some(at) => {
                let left = self.left.swap_remove(at);
                if left.on_plane {
                    // (The same picture of the same slide, as the painter keeps one for a
                    // slide it has painted: nothing is compared byte by byte.)
                    let same = (self.painter.over_pixels(&to.side))
                        .is_some_and(|to| Arc::ptr_eq(&to.held(), &left.pixels.held()));
                    kept_below = Some(KeptBelow { same, begun: false });
                }
                let pixels = left.pixels;
                self.cache_with(For::Window(id), |painter, device, queue| painter.cache_pixels(device, queue, &pixels))?
            }
            // (A see-through screen's keeps how solid each pixel is: `over_on_planes`.)
            None => {
                let clear = self.see_through(id).is_some();
                self.cache_with(For::Window(id), |painter, device, queue| match clear {
                    true => painter.cache_whole_clear(device, queue, &from, w, h),
                    false => painter.cache_whole(device, queue, &from, w, h),
                })?
            }
        };
        Some(OverVideo { from, to, kept_below, laid: None })
    }

    /// As one video takes another's place on the Media layer (the frame about to be shown holds
    /// another video than the one playing): for each screen that shows the playing video on its
    /// own plane under a slide kept as pixels, what the screen shows now is put together on the
    /// processor as one whole picture, the video's newest picture (copied out of the display's
    /// memory, turned into colours and placed as its plane places it) with the kept slide over
    /// it. A dissolve to the new video then starts from that picture, on the upper plane, with
    /// the new video on the lower one from its first picture (`video_comes_on_plane`), as a
    /// window's dissolve does from its last painted picture.
    ///
    /// Before, the old video's last picture stayed on the plane for the whole dissolve, and
    /// the new video's first pictures waited for its end: the new video's own picture stood
    /// still for 0.4 s while its sound went on.
    ///
    /// Nothing is kept where it could not be used: slides painted on the GPU, a screen in a
    /// fade that is not one between two slides over the video, a video that is not alone under
    /// its slide, or one whose picture is not NV12.
    ///
    /// Where the display has a third plane, nothing is put together and nothing is copied
    /// (`stays_on_plane`): the leaving video's last picture stays in the display's memory and
    /// goes onto the plane between the new video's and the slides' with the new video's first
    /// picture, and the dissolve fades that plane out (`over_on_planes`). Only the slide that
    /// was over it is kept here. Putting the picture together held the screens' thread 73 to
    /// 273 ms on a Raspberry Pi 4 at every such join, while the new video's first pictures
    /// passed.
    pub(super) fn keep_left_video(&mut self, another_follows: bool) {
        self.left.clear();
        if !another_follows || !self.painter.paints_on_processor() {
            return;
        }
        let Some(frames) = self.frame.video.clone() else { return };
        let keeping = Instant::now();
        let mut screens = Vec::new();
        for target in &self.targets {
            let size = (target.wide(), target.high());
            let on_plane = matches!(&target.onto, Onto::Planes(planes) if planes.video_on_plane);
            // (A fade between two slides over the video, cut short here, hands on the slide it
            // was going to, as it does to any fade that cuts it short.)
            let kept = match &target.fade {
                None => self.steady.iter().find(|steady| steady.id == target.id && steady.size == size),
                Some(fade) => fade.over.as_ref().map(|over| &over.to).filter(|to| to.size == size),
            };
            let Some(steady) = kept.filter(|_| on_plane) else { continue };
            let (Some(fit), Some(slide)) = (steady.under.media_alone(), self.painter.over_pixels(&steady.side)) else {
                continue;
            };
            let placed = match &target.onto {
                Onto::Planes(planes) => planes.screen.keeps_video(),
                _ => None,
            };
            if stays_on_plane(StaysRoad { placed, screen: size, numbered: frames.feed().is_some() }) {
                self.left.push(LeftWhole { id: target.id, size, pixels: slide, on_plane: true });
                continue;
            }
            // (Put together whole, a picture is solid all over, which a see-through screen's is
            // not beside a video fitted inside it: its dissolve to the next video is painted.)
            if self.see_through(target.id).is_some() {
                continue;
            }
            screens.push((target.id, size, self.placement_of(target.id), fit, slide));
        }
        if !self.left.is_empty() {
            crate::applog::event("output", &left_on_plane_words(self.left.len()));
        }
        if screens.is_empty() {
            return;
        }
        // (The video's newest picture, whether or not it was taken before.)
        frames.lend_again();
        // (A picture packed the decoder's way is made plain first: this reads its pixels.)
        let mut plain = Vec::new();
        let left = frames.next_with(|lending| {
            lending.read(&mut plain, |lending| {
                let sp_video::Lending::Planes(planes) = lending else { return Vec::new() };
                let video = (planes.width, planes.height);
                let picture = Nv12 {
                    luma: planes.luma,
                    chroma: planes.chroma,
                    size: video,
                    chroma_row: planes.chroma_row(),
                    colours: planes.colours,
                };
                let whole = |(id, size, placement, fit, slide): KeptSlide| {
                    let (w, h) = (u16::try_from(size.0).ok()?, u16::try_from(size.1).ok()?);
                    let placed = video_place(video, fit, placement, size)?;
                    let pixels = sp_render::Pixels::filled(w, h, |into| {
                        compose_whole(&picture, placed, slide.bytes(), size, into);
                    });
                    Some(LeftWhole { id, size, pixels, on_plane: false })
                };
                screens.into_iter().filter_map(whole).collect()
            })
        });
        let left = left.flatten().unwrap_or_default();
        self.held.since(Part::VideoCopy, For::Nothing, keeping);
        if !left.is_empty() {
            crate::applog::event("output", &left_kept_words(left.len(), keeping.elapsed()));
        }
        self.left.extend(left);
    }

    /// Whether a fade that starts now on a screen is one in which another video takes the
    /// place of the one on the screen's plane, with what the screen showed kept whole
    /// (`keep_left_video`): the fade then waits for the new video's first picture, which is
    /// there (the window's side tells of a video only once it has one), and goes on over the
    /// new video's own plane (`video_comes_on_plane`).
    pub(super) fn video_follows_on_plane(&self, index: usize, frame: &Frame) -> bool {
        let target = &self.targets[index];
        let (id, size) = (target.id, (target.wide(), target.high()));
        let refused = matches!(&target.onto, Onto::Planes(planes) if planes.video_refused.holds(playing(frame)));
        let road = ComesRoad {
            dissolves: self.look.kind == sp_model::TransitionKind::Dissolve,
            shown_whole: false,
            left_kept: self.left.iter().any(|left| left.id == id && left.size == size),
            on_processor: self.painter.paints_on_processor(),
        };
        comes_on_plane(road)
            && target.fade.as_ref().is_none_or(|fade| fade.over.is_some())
            && !refused
            && frame.video.is_some()
            && self.fade_cache
            && !self.round.slow
            && self.steady_allowed_with_video(id, frame)
    }

    /// How many of videos' pictures the screens on planes have shown on a video's plane so far,
    /// and how many that came for one were passed over or refused: all such screens' together.
    /// `None` with no screen on planes.
    pub(super) fn plane_counts(&self) -> Option<(u64, u64)> {
        let mut counts = None;
        for target in &self.targets {
            if let Onto::Planes(planes) = &target.onto {
                let (reached, missed) = planes.screen.video_pictures();
                let (all, lost) = counts.unwrap_or((0, 0));
                counts = Some((all + reached, lost + missed));
            }
        }
        counts
    }

    /// How long from now until a step of a fade shown now on the screen at `index` is on its
    /// display, at the soonest (`sp_kms::Screen::lands_in`): the step is worked out for that
    /// moment. Nothing for a window, whose picture is shown as soon as the system takes it.
    ///
    /// A step was worked out for the moment its pass began, and reached the display two
    /// refreshes later (its commit waits for the one before to reach the display, and is
    /// shown at the refresh after): at 23.976 refreshes a second the whole fade ran 83 ms
    /// behind its clock, and its first two refreshes showed the old picture all but whole.
    pub(super) fn step_lands_in(&self, index: usize) -> Duration {
        match &self.targets[index].onto {
            Onto::Planes(planes) => planes.screen.lands_in().unwrap_or_default(),
            _ => Duration::ZERO,
        }
    }

    /// When the first step of the fade that began at `started` was on a display, by the
    /// display's own stamp of that refresh: asked once the fade's second step has been shown on
    /// one of the screens on planes among `stepped`. A commit is not made before the one before
    /// it has reached its display (`sp_kms`), so the last one that reached it by then is the
    /// first step's. `None` before that, and with no such screen.
    pub(super) fn first_step_shown(&self, stepped: &[usize], steps: u32, started: Instant) -> Option<Instant> {
        if steps < 2 {
            return None;
        }
        stepped.iter().find_map(|&index| match &self.targets.get(index)?.onto {
            Onto::Planes(planes) => planes.screen.flipped().1.filter(|at| *at > started),
            _ => None,
        })
    }

    /// How many looks the display of the screen at `index` has been asked for, if it is shown
    /// through its planes (`sp_kms::Screen::asked`): taken before a drawing, so that
    /// `note_cut` can tell whether the drawing asked the display for anything.
    pub(super) fn planes_asked(&self, index: usize) -> Option<u64> {
        match &self.targets.get(index)?.onto {
            Onto::Planes(planes) => Some(planes.screen.asked()),
            _ => None,
        }
    }

    /// Notes a new picture just cut in (shown whole, with no fade) on the screen at `index`, if
    /// that is on a display's planes and the drawing asked the display for a look (`before`:
    /// [`Output::planes_asked`] before it); true if so. Its line in the log is said once the
    /// display has said when it showed it (`say_cut_shown`); a cut before it whose line is
    /// still owed is said now if it can be, else never. A drawing of the very picture the
    /// display shows asks for nothing (`sp_kms::Screen::post`), and is no cut: the line of a
    /// cut just before it, still waiting for its refresh, isn't lost to it.
    pub(super) fn note_cut(&mut self, index: usize, before: Option<u64>) -> bool {
        let Some(target) = self.targets.get(index) else { return false };
        let Onto::Planes(planes) = &target.onto else { return false };
        let look = planes.screen.asked();
        if before.is_none_or(|before| look == before) {
            return false;
        }
        let (screen, asked) = (target.id, self.drawing_asked);
        self.say_cut_shown(true);
        self.cut_shown = Some(CutShown { screen, look, asked });
        true
    }

    /// Says in the log when the last cut on a display's planes was on the display, once the
    /// display has said: how long after the drawing was asked for (the operator's key, as the
    /// screens' thread heard of it) the display's own stamp of the refresh that showed it is,
    /// and when the display was handed it. With `now`, or once it has waited [`CUT_SAID_MOST`],
    /// a cut the display has not answered is never said.
    pub(super) fn say_cut_shown(&mut self, now: bool) {
        let Some(cut) = &self.cut_shown else { return };
        let shown = self.targets.iter().find(|target| target.id == cut.screen).and_then(|target| match &target.onto {
            Onto::Planes(planes) => planes.screen.asked_shown(cut.look),
            _ => None,
        });
        match shown.filter(|(made, _)| *made >= cut.asked) {
            Some((made, at)) => {
                let words = super::cut_shown_words(
                    at.saturating_duration_since(cut.asked),
                    made.saturating_duration_since(cut.asked),
                );
                crate::applog::event("output", &words);
            }
            None if !now && cut.asked.elapsed() < CUT_SAID_MOST => return,
            None => {}
        }
        self.cut_shown = None;
    }

    /// How soon the screens' thread, resting, looks again for the display's answer to a cut
    /// whose line in the log is owed (`say_cut_shown`).
    pub(super) fn cut_said_in(&self) -> Option<Duration> {
        self.cut_shown.as_ref().map(|_| CUT_LOOK_EVERY)
    }

    /// On a display's planes, a fade in which the video goes (it is taken off, it ends, or
    /// another takes its place): the video's last picture stays on its own plane, and each step
    /// mixes the slide that was kept over it with the new picture, whole, into the upper plane's
    /// buffer (`leave_on_planes`), which lets through as much of the video as the fade still
    /// shows of the old slide. With the new picture solid, `(1 - a) * (slide + (1 - slide's
    /// alpha) * video) + a * new` is the mix `(1 - a) * slide + a * new`, whose alpha is
    /// `1 - (1 - a) * (1 - slide's alpha)`, laid over the whole video.
    ///
    /// Before, the picture the fade started from was painted whole, video and all, which the
    /// processor's painter can't do for a video whose pictures are only in the display's memory:
    /// the GPU painted each step and it was read back, about a second a step on a Raspberry
    /// Pi 4.
    ///
    /// Gives back the kept slide with `None` where the fade goes on as before: no video on the
    /// screen's plane, a fade that is not a sum of its two pictures, slides painted on the GPU,
    /// a new picture in which something moves (but a video that has given no picture yet: its
    /// first pictures wait for the end of the fade), or one the processor can't paint.
    pub(super) fn video_leaves_plane(
        &mut self,
        index: usize,
        frame: &Frame,
        kept: Option<Steady>,
        to: &sp_render::vello::Scene,
    ) -> (Option<Steady>, Option<(sp_render::CachedSide, sp_render::CachedSide)>) {
        if !self.video_leaves(index, frame, kept.as_ref()) {
            return (kept, None);
        }
        let target = &self.targets[index];
        let (id, w, h) = (target.id, target.wide(), target.high());
        // (A see-through screen's new picture keeps how solid each pixel is: `leave_on_planes`.)
        let clear = self.see_through(id).is_some();
        let made = self.cache_with(For::Window(id), |painter, device, queue| match clear {
            true => painter.cache_whole_clear(device, queue, to, w, h),
            false => painter.cache_whole(device, queue, to, w, h),
        });
        match (made, kept) {
            (Some(to), Some(kept)) if self.painter.side_pixels(&to).is_some() => (None, Some((kept.side, to))),
            (_, kept) => (kept, None),
        }
    }

    /// Whether a fade that starts now on a screen, from the slide `kept` over the video, is one
    /// in which the video goes from its plane (`video_leaves_plane`, which says when not).
    pub(super) fn video_leaves(&self, index: usize, frame: &Frame, kept: Option<&Steady>) -> bool {
        let target = &self.targets[index];
        let (id, w, h) = (target.id, target.wide(), target.high());
        let on_plane = matches!(&target.onto, Onto::Planes(planes)
            if planes.video_on_plane && !planes.video_refused.holds(playing(&self.frame)) && planes.screen.shows_video());
        let from_here = kept
            .is_some_and(|kept| kept.id == id && kept.size == (w, h) && self.painter.over_pixels(&kept.side).is_some());
        let still = frame.ndi_media.is_none()
            && frame.slide_video.is_empty()
            && frame.ndi.is_empty()
            && self.announced_video().is_none()
            && self.video_picture.is_none();
        on_plane
            && from_here
            && still
            && self.fade_cache
            && !self.round.slow
            && self.see_through(id) != Some(crate::screens::Alpha::Straight)
            && sp_render::blend_weights(self.look.kind, 0.5).is_some()
    }

    /// Says, for the video that starts next, whether a screen would show it from the display's
    /// memory with what the screens show now (`crate::planes::video_onto_planes`): at each
    /// whole drawing. A video that no screen would show so is asked of FFmpeg as ready pixels,
    /// which cost the painter less than planes it must turn into colours itself. (What changes
    /// while a video plays changes how its pictures reach the screens, not how they are read:
    /// that is chosen again when the next video starts.)
    pub(super) fn say_video_road(&mut self, frame: &Frame) {
        if self.targets.is_empty() || crate::planes::video_rooms().is_none() {
            return;
        }
        let playing = playing(frame);
        for target in &mut self.targets {
            if let Onto::Planes(planes) = &mut target.onto {
                planes.video_refused.goes_on(playing);
            }
        }
        let (mut filling, mut fitted) = (false, false);
        for index in 0..self.targets.len() {
            let target = &self.targets[index];
            let (id, w, h) = (target.id, target.wide(), target.high());
            // (The colours most videos are in stand for the video's, which nobody knows yet.)
            let takes = matches!(&target.onto, Onto::Planes(planes)
                if planes.screen.takes_video(sp_kms::Encoding::Bt709, false));
            let has_keys = (0..self.targets.len())
                .any(|key| key != index && self.window_fill(self.targets[key].id) == Some(index));
            if !takes
                || has_keys
                || target.part.is_some()
                || self.is_stage(id)
                || self.key_of(id).is_some()
                || self.see_through(id).is_some()
            {
                continue;
            }
            let under = self.show_with(id, frame, |_, layers, theme| sp_render::under_of(layers, theme, w, h));
            filling |= under.alone_under(sp_model::ImageFit::Fill);
            fitted |= under.alone_under(sp_model::ImageFit::Fit);
        }
        // (An announcement that starts now is on every screen that shows the layer at all. Where
        // some screens show slides and some do not, a slide going on screen takes the layer off
        // the first and leaves it on the others: the video would then be painted for those, from
        // pictures in the display's memory, which is slow. It is asked as pixels there.)
        // (Screens sent out over NDI or SDI count: one that shows slides beside a lobby display
        // would leave the video to be painted for the display.)
        let ids = self.targets.iter().map(|target| target.id);
        let ids = ids.chain(self.ndi.iter().map(|(id, _)| *id)).chain(self.decklink.iter().map(|(id, _)| *id));
        let slides: Vec<bool> = ids.map(|id| self.look_of(id).slides).collect();
        let announced = all_alike(&slides) && self.may_stand_in(frame, false, &|look| look.announcements);
        let seen = (self.targets.iter().map(|target| target.id))
            .chain(self.ndi.iter().map(|(id, _)| *id))
            .chain(self.decklink.iter().map(|(id, _)| *id))
            .any(|id| self.look_of(id).announcements);
        crate::planes::say_announcement_seen(seen);
        if crate::planes::say_announcement_road(announced) {
            let words = if announced {
                "read into the display's own memory, and shown on each display's video plane"
            } else {
                "asked of FFmpeg as pixels, and painted in the layer's slide"
            };
            let event = format!("A video that starts alone on the Announcements layer from now on is {words}");
            crate::applog::event("output", &event);
        }
        if crate::planes::say_video_road(filling, fitted) {
            let words =
                |onto: bool| if onto { "read into the display's own memory" } else { "asked of FFmpeg as pixels" };
            crate::applog::event(
                "output",
                &format!(
                    "A video that starts from now on is {} when it fills the slide, and {} when it is fitted inside it",
                    words(filling),
                    words(fitted)
                ),
            );
        }
    }

    /// Whether a video alone on the Announcements layer may stand in for what `frame` holds
    /// behind its slide (`Output::told_show`), on the screens there are now: `shows` says
    /// whether a screen of a look shows the layer. See [`stands_in`] for the rule.
    pub(super) fn may_stand_in(
        &self,
        frame: &Frame,
        standing: bool,
        shows: &dyn Fn(&crate::screens::Look) -> bool,
    ) -> bool {
        stands_in(&self.stand_in_road(frame, standing, shows))
    }

    /// What [`stands_in`] is asked for `frame` on the screens there are now, in words for the
    /// log: said when a video that stood in no longer does.
    pub(super) fn stand_in_road_words(
        &self,
        frame: &Frame,
        standing: bool,
        shows: &dyn Fn(&crate::screens::Look) -> bool,
    ) -> String {
        let road = self.stand_in_road(frame, standing, shows);
        let yes = |is: bool| if is { "yes" } else { "no" };
        let fits =
            |screen: &&StandInScreen| screen.on_planes && screen.plain && screen.shows_media && screen.shows_layer;
        format!(
            "display memory for videos {}, slides painted on the processor {}, an NDI source in a box on the slide \
             {}, {} of {} screens are displays, {} of them show the layer and the media as an ordinary audience \
             screen on planes",
            yes(road.rooms),
            yes(road.processor),
            yes(road.sources),
            road.windows,
            road.screens.len(),
            road.screens.iter().filter(fits).count(),
        )
    }

    fn stand_in_road(
        &self,
        frame: &Frame,
        standing: bool,
        shows: &dyn Fn(&crate::screens::Look) -> bool,
    ) -> StandInRoad {
        let screen = |index: usize| {
            let target = &self.targets[index];
            let id = target.id;
            let look = self.look_of(id);
            let has_keys = (0..self.targets.len())
                .any(|key| key != index && self.window_fill(self.targets[key].id) == Some(index));
            // (A see-through screen on a display shows the layer's video from its plane too,
            // where a plane shows its colours as they are sent: multiplied by their alpha. A key
            // set in its commits, `sp_kms::Screen::open_pair`, is white where the video is.)
            let straight = self.see_through(id) == Some(crate::screens::Alpha::Straight);
            StandInScreen {
                // (A picture for a part of the display goes by the GPU, video and all.)
                on_planes: matches!(target.onto, Onto::Planes(_)) && target.part.is_none(),
                plain: !has_keys && !self.is_stage(id) && self.key_of(id).is_none() && !straight,
                shows_media: look.media,
                shows_layer: shows(&look),
            }
        };
        // (A screen sent out over NDI or SDI is listed after the displays: `stands_in` then says no.)
        // A screen sent out over NDI or SDI is painted with the video as with any video behind
        // the slide: it need only show the same layers.
        let sent = |id: Uuid| {
            let look = self.look_of(id);
            StandInScreen {
                on_planes: true,
                plain: !self.is_stage(id) && self.key_of(id).is_none() && self.see_through(id).is_none(),
                shows_media: look.media,
                shows_layer: shows(&look),
            }
        };
        let sent = self.ndi.iter().map(|(id, _)| *id).chain(self.decklink.iter().map(|(id, _)| *id)).map(sent);
        StandInRoad {
            rooms: crate::planes::video_rooms().is_some(),
            processor: self.painter.paints_on_processor(),
            sources: !frame.ndi.is_empty(),
            windows: self.targets.len(),
            standing,
            screens: (0..self.targets.len()).map(screen).chain(sent).collect(),
        }
    }

    /// True when the video's next picture need go into no texture: every screen is on planes
    /// and showed the last one from the display's memory, and nothing else draws it.
    pub(super) fn video_stays_on_planes(&self) -> bool {
        let on_plane = |target: &Target| matches!(&target.onto, Onto::Planes(planes) if planes.video_on_plane);
        let sent_out = !self.ndi.is_empty() || !self.decklink.is_empty();
        !self.targets.is_empty() && self.targets.iter().all(on_plane) && (!sent_out || self.output_waits_for_pixels())
    }

    /// Whether a screen that began to go out over NDI or SDI a moment ago is painted with the
    /// picture it found of the announcement's video that plays on the displays' video planes,
    /// standing still (`waits_for_pixels`): the app opens that video again as pixels and has
    /// the copy take over a few seconds on (`App::tick_announcement_relend`), and until then
    /// none of its pictures is copied out of the display's memory for the output.
    pub(super) fn is_sent_out(&self, id: Uuid) -> bool {
        self.ndi.iter().any(|(sent, _)| *sent == id) || self.decklink.iter().any(|(sent, _)| *sent == id)
    }

    pub(super) fn output_waits_for_pixels(&self) -> bool {
        let sent_out = !self.ndi.is_empty() || !self.decklink.is_empty();
        let since = self.sent_added_at.map(|at| at.elapsed());
        waits_for_pixels(self.behind.is_some(), sent_out, since, crate::planes::relending())
    }

    /// Whether the video's picture has been copied out for a screen that waits for its pixels
    /// since the newest such screen began to go out: that screen is painted with the copy.
    pub(super) fn stood_in_since_added(&self) -> bool {
        self.video_picture.is_some() && stands_in_since(self.stood_in.map(|(at, _)| at), self.sent_added_at)
    }

    /// For a screen that began to go out over NDI or SDI while the announcement's video plays
    /// on the displays' video planes, and waits for that video's pixels
    /// (`output_waits_for_pixels`): the video's newest picture is copied out of the display's
    /// memory and turned into colours on the processor, at the first drawing after the screen
    /// began and then every so often ([`stand_in_due`]), and the screen is painted with it. So
    /// what goes out has the video from its first picture, standing or a few pictures a second
    /// until the second copy of the video takes over, where it had the layer's black for 3 to
    /// 4.5 s. Only while someone is sent that screen's pictures: nothing is copied for nobody.
    ///
    /// (Every picture copied out so held the screens' thread over 100 ms 63 to 72 times in
    /// 12 s on a Raspberry Pi 4, and the video's second copy came later or never.)
    pub(super) fn copy_for_waiting_output(&mut self) {
        self.held_still.clear();
        if !self.output_waits_for_pixels() {
            return;
        }
        let since_added = stands_in_since(self.stood_in.map(|(at, _)| at), self.sent_added_at);
        let last = self.stood_in.filter(|_| since_added).map(|(at, took)| (at.elapsed(), took));
        let due = self.video_room.stale && stand_in_due(last) && self.ndi_seen().iter().any(|source| source.wanted);
        if !due {
            // (Painted with the copy there is: the video's new pictures change nothing in it.)
            if since_added {
                let sent = self.ndi.iter().map(|(id, _)| *id).chain(self.decklink.iter().map(|(id, _)| *id));
                self.held_still = sent.collect();
            }
            return;
        }
        let copying = Instant::now();
        self.video_copied_out();
        let took = copying.elapsed();
        if !since_added {
            let words = format!(
                "a screen began to go out while the video plays on the display's video plane: its pictures have the video from the first, copied out of the display's memory ({:.1} ms), and again now and then until the video's pixels come",
                took.as_secs_f64() * 1000.0
            );
            crate::applog::event("output", &words);
        }
        self.stood_in = Some((copying, took));
    }

    /// True when the video's next picture is about to be shown by every screen from the
    /// display's memory, though the last was not (the video's first picture, most often): each
    /// screen is on planes and would keep the video on its plane in a whole drawing of what is
    /// shown now (`keeps_video_on_plane`, but for the picture's place, which is known once it
    /// is lent). Such a picture goes into no texture either. Before, a video's first picture
    /// was always copied out of the display's memory for the painter, which then painted
    /// nothing with it: 100 to 150 ms on a Raspberry Pi 4 from its decoder's memory, at every
    /// start. Should something paint with it after all, it is sent then (`video_into_texture`).
    pub(super) fn video_goes_onto_planes(&self) -> bool {
        self.frame.video.is_some() && self.video_would_go_onto_planes()
    }

    /// [`Output::video_goes_onto_planes`], for a video the frame does not hold yet: one that is
    /// opening, and would come to what is shown now.
    pub(super) fn video_would_go_onto_planes(&self) -> bool {
        let keeps = |target: &Target| {
            matches!(&target.onto, Onto::Planes(_))
                && target.part.is_none()
                && self.steady_allowed_with_video(target.id, &self.frame)
        };
        !self.targets.is_empty()
            && self.fade_cache
            && !self.round.slow
            && self.ndi.is_empty()
            && self.decklink.is_empty()
            && self.targets.iter().all(keeps)
    }

    /// Sends the video's newest picture into its texture, if it went into none
    /// (`VideoRoom::take`): something is about to be painted with it.
    fn video_into_texture(&mut self) {
        // (Not for an output that waits for the video's pixels: `output_waits_for_pixels`.)
        if self.video_room.stale && self.video_picture.is_some() && self.output_waits_for_pixels() {
            return;
        }
        self.video_copied_out();
    }

    /// The video's newest picture, which went into no texture, sent into its texture now.
    fn video_copied_out(&mut self) {
        if !std::mem::take(&mut self.video_room.stale) {
            return;
        }
        let Some(frames) = self.frame.video.clone() else { return };
        // (Painted: its sound waits for no display to show it by itself.)
        if let Some(feed) = frames.feed() {
            sp_video::shown_painted(feed);
        }
        frames.lend_again();
        let Output { painter, device, queue, video_texture, video_room, held, .. } = self;
        let copying = Instant::now();
        let mut making = Duration::ZERO;
        let shown = frames.next_with(|lending| {
            let _ = video_room.take(&lending, false, None, None);
            video_room.show_in_texture(lending, painter, device, queue, video_texture, &mut making)
        });
        held.since(Part::VideoCopy, For::Nothing, copying);
        if let Some(Some(picture)) = shown {
            self.video_picture = Some(picture);
        }
    }

    /// The video's newest picture as the lower plane shows it under a slide whose lower part
    /// is `under`; why not, when it can't be shown so.
    fn video_for_plane(
        &self,
        index: usize,
        under: &sp_render::UnderOf,
    ) -> Result<sp_kms::Video<'static>, &'static str> {
        let target = &self.targets[index];
        let Onto::Planes(planes) = &target.onto else { return Err("it is a window") };
        if planes.video_refused.holds(playing(&self.frame)) {
            return Err("the display would not take a video's picture on a plane");
        }
        let Some((number, size, colours)) = self.video_room.room else {
            return Err("the video's picture is not in the display's memory");
        };
        let Some(fit) = under.media_alone() else {
            return Err("something shows around or under the video");
        };
        let encoding = match colours.matrix {
            sp_video::Matrix::Bt601 => sp_kms::Encoding::Bt601,
            sp_video::Matrix::Bt709 => sp_kms::Encoding::Bt709,
            sp_video::Matrix::Bt2020 => sp_kms::Encoding::Bt2020,
            _ => return Err("the display's planes do not know the video's colours"),
        };
        if !planes.screen.takes_video(encoding, colours.full_range) {
            return Err("the display's planes can't show a video under a slide");
        }
        let Some((buffer, shown)) = crate::planes::video_rooms().and_then(|rooms| rooms.shown(number)) else {
            return Err("the video's picture is not in the display's memory");
        };
        let screen = (target.wide(), target.high());
        let placed =
            video_place(size, fit, self.placement_of(target.id), screen).ok_or("the video's picture has no size")?;
        let frames = self.frame.video.as_ref();
        let (feed, due) = (frames.and_then(sp_video::Frames::feed), frames.and_then(sp_video::Frames::lent_due));
        let live = frames.is_some_and(sp_video::Frames::is_live);
        Ok(sp_kms::Video { buffer, shown, size, placed, encoding, full_range: colours.full_range, feed, due, live })
    }

    /// The slide kept over the playing video (`steady_scene`) on the upper plane, and the
    /// video's newest picture on the lower; why not, when the planes can't show it.
    fn laid_on_planes(&mut self, index: usize) -> Result<std::io::Result<()>, &'static str> {
        let target = &self.targets[index];
        let (id, size) = (target.id, (target.wide(), target.high()));
        let Some(steady) = self.steady.iter().find(|steady| steady.id == id && steady.size == size) else {
            return Err("the slide over the video is not kept");
        };
        let video = self.video_for_plane(index, &steady.under)?;
        let Some(slide) = self.painter.over_pixels(&steady.side) else {
            return Err("the slide over the video is kept on the GPU");
        };
        let alpha = live_alpha(self.frame.video.as_ref());
        let Onto::Planes(planes) = &mut self.targets[index].onto else { return Err("it is a window") };
        let showing = Instant::now();
        let held = slide.held();
        let shown = planes.screen.show_over_faded(video, sp_kms::Pixels { bytes: slide.bytes(), held: &held }, alpha);
        self.held.since(Part::Present, For::Window(id), showing);
        self.picture_reached(index);
        self.video_shown(index, shown, &slide, video.placed)
    }

    /// Takes in when the video's last pictures reached a screen's display (the display says,
    /// for each picture once: `sp_kms::Screen::take_reached`), each against when it was due:
    /// kept for the sound to be timed by (`sp_video::set_shown_after`), and said in the sync
    /// trace once a second.
    fn picture_reached(&mut self, index: usize) {
        let target = &mut self.targets[index];
        let Onto::Planes(planes) = &mut target.onto else { return };
        for reached in planes.screen.take_reached() {
            let after = match reached.at.checked_duration_since(reached.due) {
                Some(after) => after.as_secs_f64(),
                None => -reached.due.duration_since(reached.at).as_secs_f64(),
            };
            // (Less how late its player put it out: that is the decoder's time, not the display's.)
            let late = reached.feed.map_or(0.0, sp_video::put_out_late);
            // How long after its sound was heard: the video's player says how long after a
            // picture's due instant its sound is.
            let after_sound = reached.feed.and_then(sp_video::heard_after_due).map(|heard| after - heard);
            let period = planes.screen.period();
            let led =
                planes.reached.add(after - late, reached.live, reached.feed, after_sound, period, reached.crowded);
            sp_video::set_shown_after(reached.live, Duration::from_secs_f64(led.lead));
            if let (true, Some(feed)) = (led.pass_over, reached.feed) {
                planes.screen.pass_over(feed);
                if sp_video::sync_tracing() {
                    sp_video::trace_sync(format!(
                        "sync picture on \"{}\": video {feed} is shown a refresh after its sound: one picture is passed over",
                        target.name
                    ));
                }
            }
            if sp_video::sync_tracing()
                && let Some(feed) = reached.feed
                && let Some(after_sound) = after_sound
                && let Some(nth) = planes.with_sound.first(feed)
            {
                sp_video::trace_sync(format!(
                    "sync at the display \"{}\": picture {nth} of video {feed} reached it {:.1} ms after its sound was \
                     heard, {:.1} ms after it was put out",
                    target.name,
                    after_sound * 1000.0,
                    (after - late) * 1000.0
                ));
            }
            if sp_video::sync_tracing()
                && let Some(feed) = reached.feed
                && let Some(after_sound) = after_sound
                && let Some(words) = planes.with_sound.add(feed, after_sound, reached.at, &target.name)
            {
                sp_video::trace_sync(words);
            }
            if sp_video::sync_tracing()
                && let Some(words) = planes.reached.said(reached.at, &target.name, reached.live)
            {
                sp_video::trace_sync(words);
            }
        }
    }

    /// A step of a fade between two slides kept over the playing video: the two mixed into
    /// the upper plane's buffer, over the video's newest picture on the lower. (The side it
    /// starts from may be a whole picture: a dissolve in which the video comes,
    /// `video_comes_on_plane`.)
    fn over_on_planes(
        &mut self,
        index: usize,
        from: &sp_render::CachedSide,
        to: &sp_render::CachedSide,
        weights: sp_render::Weights,
        under: &sp_render::UnderOf,
        on_middle: Between<'_>,
    ) -> Result<std::io::Result<()>, &'static str> {
        let kept_below = if let Between::Video(kept) = on_middle { Some(kept) } else { None };
        let target = &self.targets[index];
        let (id, size) = (target.id, (target.wide(), target.high()));
        let video = self.video_for_plane(index, under)?;
        let from_pixels = self.painter.over_pixels(from).or_else(|| self.painter.side_pixels(from));
        let (Some(from_pixels), Some(to_pixels)) = (from_pixels, self.painter.over_pixels(to)) else {
            return Err("the two slides over the video are kept on the GPU");
        };
        if from.size() != size || to.size() != size {
            return Err("the two slides over the video are not the display's size");
        }
        // A see-through screen's dissolve in which the video comes starts from a whole picture
        // that is not solid all over: the video's plane is faded in under the mix
        // (`sp_kms::plan::video_comes`). Anywhere else the video is under both sides, or the
        // picture it starts from is solid (`video_comes_on_plane`).
        let comes_on_clear = self.see_through(id).is_some() && kept_below.is_none() && !from.is_split();
        let mixed = match comes_on_clear {
            true => sp_kms::plan::video_comes(weights.from, weights.to, weights.plus),
            false => sp_kms::plan::over_video(weights.from, weights.to, weights.plus),
        };
        let Some((mix, video_alpha)) = mixed else {
            return Err("this kind of fade is not a mix of its two slides");
        };
        let alpha = live_alpha(self.frame.video.as_ref());
        let video_alpha = (u32::from(video_alpha) * u32::from(alpha) / u32::from(sp_kms::plan::SOLID)) as u16;
        // A dissolve from another video, whose last picture stays on a plane of its own under
        // the two slides (`keep_left_video`): that plane's alpha for this step.
        // (`kept_below` comes with the step: the fade itself is out of the screen's hands
        // while it is stepped, and asked for there it was never found, so the leaving video
        // cut where it was to dissolve.)
        let kept_alpha = sp_kms::plan::between_alpha(weights.from, weights.to, weights.plus);
        let ended = weights == sp_render::Weights { from: 0.0, to: 1.0, plus: [0.0; 3] };
        let step = kept_step(kept_below, kept_alpha, ended);
        let Onto::Planes(planes) = &mut self.targets[index].onto else { return Err("it is a window") };
        let showing = Instant::now();
        let (from_held, to_held) = (from_pixels.held(), to_pixels.held());
        let to_plane = sp_kms::Pixels { bytes: to_pixels.bytes(), held: &to_held };
        let from_plane = sp_kms::Pixels { bytes: from_pixels.bytes(), held: &from_held };
        let shown = match step {
            // The slide it goes to, whole: kept in its buffer for every picture of the video
            // from now on.
            KeptStep::Ended => planes.screen.show_over_faded(video, to_plane, alpha),
            KeptStep::Plain => {
                let apart = match (on_middle, kept_alpha) {
                    (Between::Slide(laid), Some(of_from)) if !planes.apart_refused => {
                        let laid_held = laid.held();
                        let object = sp_kms::Pixels { bytes: laid.bytes(), held: &laid_held };
                        let shows = sp_kms::plan::SOLID - of_from;
                        Some(planes.screen.show_apart(video, from_plane, object, shows, video_alpha))
                    }
                    _ => None,
                };
                match apart {
                    Some(Err(e)) if refused(&e) == Why::Refused => {
                        planes.apart_refused = true;
                        let words = "did not take an object on a plane of its own over a video";
                        let event = format!("The display {words} ({e}): the rest of its fade is mixed");
                        crate::applog::event("output", &event);
                        planes.screen.mix_over(video, from_plane, to_plane, mix, video_alpha)
                    }
                    Some(shown) => shown,
                    None => planes.screen.mix_over(video, from_plane, to_plane, mix, video_alpha),
                }
            }
            KeptStep::One(kept) => planes.screen.show_over_kept(video, to_plane, alpha, Some(kept)),
            KeptStep::First => planes.screen.show_over_kept(video, from_plane, alpha, Some(sp_kms::plan::SOLID)),
            KeptStep::Mixed(kept) => {
                planes.screen.mix_over_kept(video, from_plane, to_plane, mix, video_alpha, Some(kept))
            }
        };
        // (What the display was asked for on the plane between: its picture and its alpha.)
        let between = planes.screen.kept_now();
        if let Some(kept) = kept_below.filter(|kept| !kept.begun && step != KeptStep::Ended) {
            let words =
                if kept.same { "one slide over both, nothing mixed" } else { "two slides, mixed from its second step" };
            let took = showing.elapsed().as_secs_f64() * 1000.0;
            let on = if between.is_some() { "" } else { "; the display kept NO picture between" };
            let event = format!(
                "The dissolve from one video to the other on its own plane began with a step of {took:.1} ms ({words}){on}"
            );
            crate::applog::event("output", &event);
        }
        if kept_below.is_some() && sp_video::sync_tracing() {
            let on = match between {
                Some((picture, alpha)) => format!("picture {picture} at alpha {alpha}"),
                None => "nothing".to_owned(),
            };
            sp_video::trace_sync(format!("kept plane: step {step:?}, the plane between shows {on}"));
        }
        self.held.since(Part::Present, For::Window(id), showing);
        self.picture_reached(index);
        self.video_shown(index, shown, &to_pixels, video.placed)
    }

    /// A step of a fade from the slide kept over a video on its plane to a picture without
    /// that video (`video_leaves_plane`): the two mixed into the upper plane's buffer, over the
    /// picture of the video that the lower plane shows; and at its end the new picture whole.
    fn leave_on_planes(
        &mut self,
        index: usize,
        from: &sp_render::CachedSide,
        to: &sp_render::CachedSide,
        weights: sp_render::Weights,
    ) -> Result<std::io::Result<()>, &'static str> {
        let target = &self.targets[index];
        let (id, w, h) = (target.id, target.wide(), target.high());
        let (Some(from_pixels), Some(to_pixels)) = (self.painter.over_pixels(from), self.painter.side_pixels(to))
        else {
            return Err("the fade's two pictures are kept on the GPU");
        };
        if from.size() != (w, h) || to.size() != (w, h) {
            return Err("the fade's two pictures are not the display's size");
        }
        // (A see-through screen's new picture is not solid all over: the video's plane is faded
        // out under the mix, `sp_kms::plan::video_goes`.)
        let mixed = match self.see_through(id).is_some() {
            true => sp_kms::plan::video_goes(weights.from, weights.to, weights.plus),
            false => sp_kms::plan::over_video(weights.from, weights.to, weights.plus),
        };
        let Some((mix, video_alpha)) = mixed else {
            return Err("this kind of fade is not a mix of its two slides");
        };
        let ended = weights == sp_render::Weights { from: 0.0, to: 1.0, plus: [0.0; 3] };
        let Onto::Planes(planes) = &mut self.targets[index].onto else { return Err("it is a window") };
        if !ended && !planes.screen.shows_video() {
            return Err("the video has left its plane");
        }
        let showing = Instant::now();
        let (from_held, to_held) = (from_pixels.held(), to_pixels.held());
        let to_plane = sp_kms::Pixels { bytes: to_pixels.bytes(), held: &to_held };
        let shown = if ended {
            planes.screen.show(to_plane)
        } else {
            let from_plane = sp_kms::Pixels { bytes: from_pixels.bytes(), held: &from_held };
            planes.screen.mix_over_last(from_plane, to_plane, mix, video_alpha)
        };
        self.held.since(Part::Present, For::Window(id), showing);
        // (The phone pages' preview shows whole pictures only: the new one, as the fade ends.)
        if shown.is_ok() && ended {
            self.preview_pixels(index, &to_pixels, w, h);
        }
        Ok(shown)
    }

    /// What became of a video's picture asked for on a plane. A display that would not take
    /// it (for another reason than still taking the picture before) is given painted pictures
    /// of this video from now on, this one first (`Refused`).
    fn video_shown(
        &mut self,
        index: usize,
        shown: std::io::Result<()>,
        slide: &sp_render::Pixels,
        placed: sp_kms::plan::Placed,
    ) -> Result<std::io::Result<()>, &'static str> {
        match shown {
            Err(e) if e.raw_os_error() != Some(16) => {
                let playing = playing(&self.frame);
                let target = &mut self.targets[index];
                if let Onto::Planes(planes) = &mut target.onto {
                    planes.video_refused.refuse(playing);
                }
                crate::applog::problem(
                    "output",
                    &format!("\"{}\": the display did not take a video's picture on a plane ({e})", target.name),
                );
                Err("the display would not take a video's picture on a plane")
            }
            shown => {
                if shown.is_ok() {
                    self.preview_over_video(index, slide, placed);
                }
                Ok(shown)
            }
        }
    }

    /// In a screens-only copy: the phone pages' live preview of a screen whose video is on a
    /// plane, where no whole picture exists: a small still put together here from the video's
    /// picture, sampled small as it was taken (`VideoRoom::take`, at most twice a second), and
    /// the slide over it. Made when either is new.
    fn preview_over_video(&mut self, index: usize, slide: &sp_render::Pixels, placed: sp_kms::plan::Placed) {
        if !copies_preview() || !self.previewed(index) {
            return;
        }
        let target = &self.targets[index];
        let screen = (target.wide(), target.high());
        // (The slide over the video may hold the room's code in its corner: `CodeKept`.)
        let code = target.code.all();
        let room = &mut self.video_room;
        let slide_now = (Arc::as_ptr(&slide.held()).cast::<()>() as usize, code);
        let Some((_, video, _)) = room.room else { return };
        if room.small.is_empty() || (!std::mem::take(&mut room.small_new) && room.previewed == slide_now) {
            return;
        }
        room.previewed = slide_now;
        let making = Instant::now();
        let (w, h) = room.small_size;
        let mut still = vec![0u8; room.small.len()];
        compose_still(&room.small, (w, h), slide.bytes(), screen, placed, video, &mut still);
        let (Ok(wide), Ok(tall)) = (u16::try_from(w), u16::try_from(h)) else { return };
        let Some(pixels) = sp_render::Pixels::from_bytes(&still, wide, tall) else { return };
        self.live_preview.set_pixels(Some(PreviewPixels { pixels, size: (w, h), screen, code }));
        self.previewed_at[0] = Instant::now();
        self.preview_debts[0] = super::Debt::default();
        let front = self.live_preview.newest().0;
        self.live_preview.painted(front, false, false);
        self.held.since(Part::Paint, For::Preview, making);
    }

    /// In a screens-only copy: the phone pages' live preview is told of the picture just shown
    /// on the screen it is of, as pixels it makes its own small copy from when a page asks.
    /// Nothing is copied or scaled here.
    fn preview_pixels(&mut self, index: usize, pixels: &sp_render::Pixels, w: u32, h: u32) {
        if !copies_preview() || !self.previewed(index) {
            return;
        }
        // (With what the picture holds of the room's code, for the copy to leave out: `CodeKept`.)
        let code = self.targets[index].code.all();
        let shown = PreviewPixels { pixels: pixels.clone(), size: (w, h), screen: (w, h), code };
        self.live_preview.set_pixels(Some(shown));
        self.previewed_at[0] = Instant::now();
        self.preview_debts[0] = super::Debt::default();
        let front = self.live_preview.newest().0;
        self.live_preview.painted(front, false, false);
    }
}

/// What a display that did not take a picture meant: it was still taking the one before, or it
/// won't take this one.
fn refused(e: &std::io::Error) -> Why {
    if e.raw_os_error() == Some(16) { Why::Busy } else { Why::Refused }
}

/// Testing aid: SOFTPRESENTER_PLANES_REFUSE=FILE. A number written into the file, at any time,
/// is how many of the next pictures the displays refuse; each is taken off it here. A screen's
/// name after it ("3 Projector") has only that screen's display refuse, and the word "leaving"
/// ("1 leaving") only steps of a dissolve in which a video leaves its plane. Whether this picture
/// is one.
fn refusal_asked(screen: &str, leaving: bool) -> bool {
    static FILE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    let file = FILE.get_or_init(|| crate::testing_aids::var_os("SOFTPRESENTER_PLANES_REFUSE").map(Into::into));
    let Some(file) = file else { return false };
    let left = std::fs::read_to_string(file).ok().and_then(|asked| refusals_left(&asked, screen, leaving));
    left.is_some_and(|left| std::fs::write(file, left).is_ok())
}

/// What the testing aid's file is to say once this picture is refused; `None` when it isn't to be.
fn refusals_left(asked: &str, screen: &str, leaving: bool) -> Option<String> {
    let asked = asked.trim();
    let (number, whose) = asked.split_once(char::is_whitespace).unwrap_or((asked, ""));
    let left = number.parse::<u32>().ok()?.checked_sub(1)?;
    let whose = whose.trim();
    (whose.is_empty() || whose == screen || (whose == "leaving" && leaving)).then(|| format!("{left} {whose}"))
}

/// `show_in_window` for a screen on planes: the painted picture (made solid first when `solid`
/// asks, as a window's is) is read back from the GPU and shown whole on one plane. Why not, and
/// said in the log, when it could not be.
pub(super) fn show_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &mut Target,
    picture: &wgpu::TextureView,
    solid: Option<Solid>,
    held: &mut Held,
) -> Result<(), Why> {
    let Onto::Planes(planes) = &mut target.onto else { return Err(Why::Failed) };
    let reading = Instant::now();
    // A fill whose key leaves beside it keeps its pixels' alphas, which the key is made of:
    // read back as painted (colours as they are), and multiplied by them here.
    let keep_alpha = solid == Some(Solid::Premultiplied) && planes.screen.pair().is_some();
    let solid = solid.filter(|_| !keep_alpha).or(target.part.map(|_| Solid::AsIs));
    let texture = match solid {
        Some(shown) => {
            let format = wgpu::TextureFormat::Rgba8Unorm;
            if target.pass.as_ref().is_none_or(|pass| pass.shown() != shown || pass.format() != format) {
                target.pass = Some(SolidPass::new(device, format, shown));
            }
            let (width, height) = planes.screen.size();
            let into = planes.solid.get_or_insert_with(|| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("a screen on planes, made solid"),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                })
            });
            if let Some(pass) = &target.pass {
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
                let into = into.create_view(&wgpu::TextureViewDescriptor::default());
                match target.part {
                    Some(part) => pass.draw_in(device, &mut encoder, picture.texture(), &into, part, keep_alpha),
                    None => pass.draw(device, &mut encoder, picture, &into),
                }
                queue.submit([encoder.finish()]);
            }
            into.clone()
        }
        None => picture.texture().clone(),
    };
    let read = sp_render::read_pixels(device, queue, &texture).map_err(|e| (Why::Refused, e.to_string()));
    let showing = held.since(Part::Blit, For::Window(target.id), reading);
    let shown = read.and_then(|mut read| {
        if keep_alpha {
            sp_kms::plan::premultiply(&mut read);
        }
        let read = Arc::new(read);
        let kept: Arc<dyn Any + Send + Sync> = read.clone();
        planes.screen.show(sp_kms::Pixels { bytes: &read, held: &kept }).map_err(|e| (refused(&e), e.to_string()))
    });
    held.since(Part::Present, For::Window(target.id), showing);
    if let Err((_, e)) = &shown {
        let message = format!("\"{}\": the display did not take a picture read back from the GPU: {e}", target.name);
        if target.trouble.is_news(&message) {
            crate::applog::problem("output", &message);
        }
    }
    shown.map_err(|(why, _)| why)
}

/// What the log says of a fill and its key on two outputs: how they were lit, the first time
/// (`before` is `None`); later only a commit the two took a refresh apart, or a trouble.
fn pair_words(before: Option<&sp_kms::PairFacts>, now: &sp_kms::PairFacts) -> Option<String> {
    let Some(before) = before else {
        let phase = match now.phase_us {
            Some(phase) => format!("the key's refreshes are {phase} µs after the fill's"),
            None => "how far the key's refreshes are from the fill's is not known".to_owned(),
        };
        let trouble = now.trouble.as_ref().map(|trouble| format!("; {trouble}")).unwrap_or_default();
        return Some(format!(
            "the fill and its key are set in the same commits, {} plane(s) each; {phase}, after the key's output was \
             lit again {} time(s){trouble}",
            now.planes, now.lit_again
        ));
    };
    if now.apart > before.apart {
        return Some(format!(
            "the fill and its key took a commit a refresh apart ({} of {} commits so far)",
            now.apart, now.commits
        ));
    }
    now.trouble.as_ref().filter(|_| now.trouble != before.trouble).cloned()
}

/// How often the phone pages' preview of a video on a plane is given a new still at most.
const STILL_EVERY: Duration = Duration::from_millis(500);

/// Where the playing video's newest picture is, for a screen that shows it on a display plane
/// of its own.
#[derive(Default)]
pub(super) struct VideoRoom {
    /// The room of the display's memory the picture is in (`sp_video::Planes::room`), with
    /// its size and colours; `None` for a picture in ordinary memory.
    room: Option<(usize, (u32, u32), sp_video::Colours)>,
    /// Keeps that room from being written until the next picture is taken: a screen shows it
    /// some time after it was lent (after a slide was painted, or a fade's step mixed), when
    /// the video may have let it go for newer pictures. Taken while the picture is lent.
    held: Option<(usize, sp_kms::plan::Hold)>,
    /// The picture went into no texture: whoever paints with it sends it there first
    /// (`Output::video_into_texture`).
    stale: bool,
    /// The picture as a small one for the phone pages' preview: rows of four bytes a pixel,
    /// the whole picture pulled to `small_size`. Empty until one is made.
    small: Vec<u8>,
    small_size: (u32, u32),
    small_at: Option<Instant>,
    /// A picture's bytes out of the display's memory, for the processor (`into_texture`).
    plain: Vec<u8>,
    /// `small` has changed since the preview was last made from it.
    small_new: bool,
    /// The slide the preview was last made with, by its pixels' place, and what was covered of
    /// the room's code (less once a fade from the waiting screen has ended).
    previewed: (usize, super::CodeHeld),
}

impl VideoRoom {
    /// Notes where a picture just lent is. `Some`, with the video's picture as the painter
    /// knows it, when the picture goes into no texture: every screen shows it from the
    /// display's memory (`stays`), it is in that memory, and the video's texture (`texture`)
    /// is of its size already, so that nothing that asks about the video's picture sees a
    /// change. `small` is the size of the phone pages' preview, when there is one to make a
    /// small copy for.
    pub(super) fn take(
        &mut self,
        lending: &sp_video::Lending<'_>,
        stays: bool,
        texture: Option<&sp_render::MovingPicture>,
        small: Option<(u32, u32)>,
    ) -> Option<sp_render::Picture> {
        // (In two planes or in three: a picture is read into a room only in a layout the display
        // shows, `sp_video::Lender::takes_three_planes`. Or packed a decoder's own way, which
        // the display shows too.)
        let (room, video, colours) = match lending {
            sp_video::Lending::Planes(planes) => (planes.room, (planes.width, planes.height), planes.colours),
            sp_video::Lending::Packed(packed) => (Some(packed.room), (packed.width, packed.height), packed.colours),
            sp_video::Lending::Rows(_) => {
                (self.room, self.stale) = (None, false);
                self.hold(None);
                return None;
            }
        };
        self.room = room.map(|room| (room, video, colours));
        self.hold(self.room.map(|(room, ..)| room));
        self.stale = false;
        self.room?;
        if let Some(size) = small.filter(|_| self.small_at.is_none_or(|at| at.elapsed() >= STILL_EVERY)) {
            self.small.resize(size.0 as usize * size.1 as usize * 4, 0);
            match lending {
                sp_video::Lending::Planes(planes) => sample_small(planes, size, &mut self.small),
                sp_video::Lending::Packed(packed) => sample_small_packed(packed, size, &mut self.small),
                sp_video::Lending::Rows(_) => {}
            }
            (self.small_size, self.small_at, self.small_new) = (size, Some(Instant::now()), true);
        }
        let kept = texture
            .filter(|kept| stays && kept.fits(video.0, video.1, sp_render::PixelOrder::Rgba))
            .map(sp_render::MovingPicture::picture)?;
        self.stale = true;
        Some(kept)
    }

    /// Holds the room of a number (see `held`), letting go of the one held before.
    fn hold(&mut self, room: Option<usize>) {
        if self.held.as_ref().map(|(held, _)| *held) == room {
            return;
        }
        let rooms = crate::planes::video_rooms();
        let new = room.and_then(|room| {
            let (buffer, shown) = rooms?.shown(room)?;
            Some((room, sp_kms::plan::Hold::new(shown, buffer.index())))
        });
        if std::mem::replace(&mut self.held, new).is_some()
            && let Some(rooms) = rooms
        {
            // (A decoder's picture that nothing else keeps goes now.)
            rooms.sweep();
        }
    }

    /// `super::into_texture`, for a picture that may be in the display's memory. A painter
    /// that paints on the processor reads every byte of the picture one at a time, which that
    /// memory is slow at (on a Raspberry Pi 5 a 1080p picture took over 150 ms so): the bytes
    /// are copied out whole first, which it is quick at (about 2 ms).
    pub(super) fn show_in_texture(
        &mut self,
        lending: sp_video::Lending<'_>,
        painter: &mut sp_render::Painter,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        video_texture: &mut Option<sp_render::MovingPicture>,
        making: &mut Duration,
    ) -> Option<sp_render::Picture> {
        // A picture packed a decoder's own way is made plain first, whoever paints.
        if let sp_video::Lending::Packed(packed) = &lending {
            let mut plain = std::mem::take(&mut self.plain);
            let shown = packed.planes(&mut plain, |planes| {
                into_texture(sp_video::Lending::Planes(planes), painter, device, queue, video_texture, making)
            });
            self.plain = plain;
            return shown.flatten();
        }
        if let sp_video::Lending::Planes(planes) = &lending
            && planes.room.is_some()
            && painter.paints_on_processor()
        {
            self.plain.clear();
            self.plain.extend_from_slice(planes.luma);
            let copy = match planes.chroma {
                sp_video::Chroma::Interleaved(chroma) => {
                    self.plain.extend_from_slice(chroma);
                    let (luma, chroma) = self.plain.split_at(planes.luma.len());
                    sp_video::Planes { luma, chroma: sp_video::Chroma::Interleaved(chroma), ..**planes }
                }
                sp_video::Chroma::Separate { cb, cr } => {
                    self.plain.extend_from_slice(cb);
                    self.plain.extend_from_slice(cr);
                    let (luma, chroma) = self.plain.split_at(planes.luma.len());
                    let (cb, cr) = chroma.split_at(cb.len());
                    sp_video::Planes { luma, chroma: sp_video::Chroma::Separate { cb, cr }, ..**planes }
                }
            };
            return into_texture(sp_video::Lending::Planes(&copy), painter, device, queue, video_texture, making);
        }
        into_texture(lending, painter, device, queue, video_texture, making)
    }
}

/// A video's picture made small (`into`: rows of four bytes a pixel, `size` pixels), each
/// pixel the one of the picture nearest its middle, turned into red, green and blue as the
/// video's colours say.
fn sample_small(planes: &sp_video::Planes<'_>, size: (u32, u32), into: &mut [u8]) {
    let (w, h) = (planes.width as usize, planes.height as usize);
    let (small_w, small_h) = (size.0 as usize, size.1 as usize);
    let chroma_row = planes.chroma_row();
    let chroma_len = chroma_row * h.div_ceil(2);
    let chroma_held = match planes.chroma {
        sp_video::Chroma::Interleaved(chroma) => chroma.len() >= chroma_len,
        sp_video::Chroma::Separate { cb, cr } => cb.len() >= chroma_len && cr.len() >= chroma_len,
    };
    if small_w == 0 || small_h == 0 || planes.luma.len() < w * h || !chroma_held {
        return;
    }
    let whole = super::yuv_colours(planes.colours).whole();
    // (A row is copied out whole before its bytes are read one at a time: the display's memory
    // is slow at that.)
    let (mut luma, mut chroma, mut second) = (vec![0u8; w], vec![0u8; chroma_row], vec![0u8; chroma_row]);
    for (row, pixels) in into.chunks_exact_mut(small_w * 4).take(small_h).enumerate() {
        let y = (row * 2 + 1) * h / (small_h * 2);
        luma.copy_from_slice(&planes.luma[y * w..][..w]);
        let at = (y / 2) * chroma_row;
        match planes.chroma {
            sp_video::Chroma::Interleaved(bytes) => chroma.copy_from_slice(&bytes[at..][..chroma_row]),
            sp_video::Chroma::Separate { cb, cr } => {
                chroma.copy_from_slice(&cb[at..][..chroma_row]);
                second.copy_from_slice(&cr[at..][..chroma_row]);
            }
        }
        let separate = matches!(planes.chroma, sp_video::Chroma::Separate { .. });
        for (column, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (column * 2 + 1) * w / (small_w * 2);
            let (cb, cr) =
                if separate { (chroma[x / 2], second[x / 2]) } else { (chroma[x / 2 * 2], chroma[x / 2 * 2 + 1]) };
            let [red, green, blue] = whole.rgb(luma[x], whole.of_colour(cb, cr));
            *pixel = [red, green, blue, 255];
        }
    }
}

/// [`sample_small`] for a picture packed a decoder's own way: only the lines the still has are
/// made plain (whole, a 2160p picture is 12 MB copied).
fn sample_small_packed(packed: &sp_video::Packed<'_>, size: (u32, u32), into: &mut [u8]) {
    let (w, h) = (packed.width as usize, packed.height as usize);
    let (small_w, small_h) = (size.0 as usize, size.1 as usize);
    if small_w == 0 || small_h == 0 {
        return;
    }
    let whole = super::yuv_colours(packed.colours).whole();
    let (mut luma, mut pairs) = (vec![0; w], vec![0; w]);
    for (row, pixels) in into.chunks_exact_mut(small_w * 4).take(small_h).enumerate() {
        let y = (row * 2 + 1) * h / (small_h * 2);
        if !packed.line(y as u32, &mut luma, &mut pairs) {
            continue;
        }
        for (column, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (column * 2 + 1) * w / (small_w * 2);
            let [red, green, blue] = whole.rgb(luma[x], whole.of_colour(pairs[x / 2 * 2], pairs[x / 2 * 2 + 1]));
            *pixel = [red, green, blue, 255];
        }
    }
}

/// A small still of a screen whose video is on a plane: for each of its pixels, the video's
/// (from `small`, the whole picture pulled to `size`) where the plane shows the video
/// (`placed`, for a picture of `video` pixels on a `screen` of that size), black elsewhere,
/// with the slide's pixel over it (`slide`: the screen's size, colours multiplied by alpha).
fn compose_still(
    small: &[u8],
    size: (u32, u32),
    slide: &[u8],
    screen: (u32, u32),
    placed: sp_kms::plan::Placed,
    video: (u32, u32),
    into: &mut [u8],
) {
    let (w, h, screen_w, screen_h) = (size.0 as usize, size.1 as usize, screen.0 as usize, screen.1 as usize);
    if w == 0 || h == 0 || small.len() < w * h * 4 || into.len() < w * h * 4 || slide.len() < screen_w * screen_h * 4 {
        return;
    }
    let [left, top, wide, tall] = placed.onto.map(f64::from);
    let [from_x, from_y, part_w, part_h] = placed.source.map(|side| f64::from(side) / 65536.0);
    for (row, pixels) in into.chunks_exact_mut(w * 4).take(h).enumerate() {
        let on_y = (row * 2 + 1) * screen_h / (h * 2);
        for (column, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let on_x = (column * 2 + 1) * screen_w / (w * 2);
            // How far across and down the plane's place this pixel is, then the video.
            let (across, down) = ((on_x as f64 + 0.5 - left) / wide, (on_y as f64 + 0.5 - top) / tall);
            let below = if (0.0..1.0).contains(&across) && (0.0..1.0).contains(&down) {
                let x = ((from_x + across * part_w) / f64::from(video.0) * w as f64) as usize;
                let y = ((from_y + down * part_h) / f64::from(video.1) * h as f64) as usize;
                let at = (y.min(h - 1) * w + x.min(w - 1)) * 4;
                [small[at], small[at + 1], small[at + 2]]
            } else {
                [0; 3]
            };
            let over = &slide[(on_y * screen_w + on_x) * 4..][..4];
            let left_of_below = 255 - u32::from(over[3]);
            for part in 0..3 {
                pixel[part] =
                    (u32::from(over[part]) + (u32::from(below[part]) * left_of_below + 127) / 255).min(255) as u8;
            }
            pixel[3] = 255;
        }
    }
}

/// How a video is fitted on its plane, for how the slide's media is.
fn plane_fit(fit: sp_model::ImageFit) -> sp_kms::plan::Fit {
    match fit {
        sp_model::ImageFit::Fill => sp_kms::plan::Fit::Fill,
        sp_model::ImageFit::Fit => sp_kms::plan::Fit::Fit,
        sp_model::ImageFit::Stretch => sp_kms::plan::Fit::Stretch,
    }
}

/// The slide's place on a screen of a size, on whole pixels: left, top, width, height.
fn slide_area(screen: (u32, u32)) -> [u32; 4] {
    let (x, y, wide, tall) = sp_render::fit_rect(screen.0, screen.1);
    [x, y, wide, tall].map(|side| side.round().max(0.0) as u32)
}

/// Where a video behind the slide is shown on a screen, as the painter draws it there: on the
/// slide, as it is fitted; on a screen the slide fills, by the screen's own shape, cut at its
/// edges ([`sp_render::Placement`]).
fn video_place(
    video: (u32, u32),
    fit: sp_model::ImageFit,
    placement: sp_render::Placement,
    screen: (u32, u32),
) -> Option<sp_kms::plan::Placed> {
    if placement.placing.is_whole() {
        return sp_kms::plan::place(video, plane_fit(fit), slide_area(screen));
    }
    // (One stretched is stretched over the slide.)
    let over = placement
        .background_area(video, fit, screen.0, screen.1)
        .unwrap_or_else(|| placement.slide_area(screen.0, screen.1));
    sp_kms::plan::place_over(video, [over.0, over.1, over.2, over.3], screen)
}

/// The slide a screen keeps over the video on its plane, with the screen's size and how the
/// video is placed on it.
type KeptSlide = (Uuid, (u32, u32), sp_render::Placement, sp_model::ImageFit, sp_render::Pixels);

/// What a screen showed as the video on its plane left for another, as one whole picture
/// (`Output::keep_left_video`): what a dissolve to the next video starts from.
pub(super) struct LeftWhole {
    id: Uuid,
    size: (u32, u32),
    /// What the screen showed, whole; or, with `on_plane`, only the slide that was over the
    /// video, whose last picture stays on a plane of the display's.
    pixels: sp_render::Pixels,
    on_plane: bool,
}

/// What decides whether a video's last picture stays on a plane of its own for the dissolve to
/// the video that follows (`Output::keep_left_video`).
#[derive(Clone, Copy)]
struct StaysRoad {
    /// Where the screen's lower plane shows the video now, if the display has a plane to keep
    /// its picture on (`sp_kms::Screen::keeps_video`).
    placed: Option<sp_kms::plan::Placed>,
    /// The screen's size.
    screen: (u32, u32),
    /// The video's pictures carry its number (a file's do, a live source's do not): the display
    /// tells the leaving video's picture from the coming one's by it.
    numbered: bool,
}

/// The display has a plane for it, it can tell the two videos apart, and the leaving video's
/// picture covers the whole screen. One that leaves bars beside it would let the new video
/// show whole there from the dissolve's first step, where the app's dissolve fades it in over
/// the black: that screen's picture is put together as before.
fn stays_on_plane(road: StaysRoad) -> bool {
    let covers = road.placed.is_some_and(|placed| placed.onto == [0, 0, road.screen.0, road.screen.1]);
    road.numbered && covers
}

/// How long a screen that began to go out over NDI or SDI waits for the app to open the
/// announcement's video that plays on the displays' video planes a second time, as pixels:
/// the app looks at least this often. Past it, with no second copy open (a paused video, one
/// near its end that does not loop, one whose copies kept coming too late), the video's
/// pictures are copied out of the display's memory for the output, as for any video behind
/// the slide.
///
/// (Copying them out while a copy is still awaited was tried and is worse on a Raspberry
/// Pi 4: 65 to 72 holds of the screens' thread over 100 ms in 12 s, the longest 371 to 839
/// ms, against 20 and 217 to 238 ms waiting; and the copy then comes later, the processor
/// being busy with the copying.)
const WAITS_FOR_PIXELS: Duration = Duration::from_millis(600);

/// How often the video's picture is copied out of the display's memory for a screen that
/// waits for the video's pixels (`Output::copy_for_waiting_output`): 25 times as long after one
/// as the copying took, within these. The painting and sending that follow a copy cost as much
/// again and more, all on the screens' thread, which also puts the video's pictures on the
/// displays' planes: so standing in takes about a tenth of it. (A Raspberry Pi 4 copies a
/// 1920 x 1080 picture out in 0.2 s and paints the screen with it in 0.3 s: one at the start,
/// the next five seconds on. Made a second apart they held the thread all the time: the
/// display's video stood, the second copy came late or never, and the sound output broke 7
/// times in 15 s.)
const STAND_IN_MOST_OFTEN: Duration = Duration::from_millis(100);
const STAND_IN_LEAST_OFTEN: Duration = Duration::from_secs(10);
const STAND_IN_SHARE: u32 = 25;

/// Whether the video's picture is copied out again for a screen that waits for its pixels:
/// `last` is how long ago it last was, since that screen began, and how long that took.
fn stand_in_due(last: Option<(Duration, Duration)>) -> bool {
    last.is_none_or(|(ago, took)| ago >= (took * STAND_IN_SHARE).clamp(STAND_IN_MOST_OFTEN, STAND_IN_LEAST_OFTEN))
}

/// Whether a picture copied out at `copied` is of the time since the newest screen began to
/// go out (`added`).
fn stands_in_since(copied: Option<Instant>, added: Option<Instant>) -> bool {
    copied.is_some_and(|copied| added.is_none_or(|added| copied >= added))
}

/// Only while an announcement's video stands in on the displays' planes (`standing_in`) and a
/// screen goes out (`sent_out`): while the app has the video open a second time (`relending`),
/// or the newest such screen began no longer ago than [`WAITS_FOR_PIXELS`].
fn waits_for_pixels(standing_in: bool, sent_out: bool, since_added: Option<Duration>, relending: bool) -> bool {
    standing_in && sent_out && (relending || since_added.is_some_and(|since| since < WAITS_FOR_PIXELS))
}

/// How a step of a fade between two slides over a video is shown on a display's planes
/// (`Output::over_on_planes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeptStep {
    /// The fade's end: the slide it goes to, alone over the video.
    Ended,
    /// The two slides mixed over the one video, as ever.
    Plain,
    /// The video before is on a plane of its own at this alpha under one slide that is both:
    /// nothing is mixed.
    One(u16),
    /// The first step with the video before on a plane of its own, under two slides: the slide
    /// it starts from as it is (it is in the display's memory already) and that plane solid,
    /// which is what the screen showed. It costs one commit, so the new video's first picture
    /// is on its plane, and its next ones follow by themselves, before anything is mixed (a
    /// mix of two slides takes 40 to 80 ms on a Raspberry Pi 4, four pictures of a 60 fps video).
    First,
    /// The two slides mixed, over the video before at this alpha, over the new one.
    Mixed(u16),
}

/// The step for a fade that keeps the video before on a plane (`kept`) or does not, whose
/// weights give that plane the alpha `alpha` (`None`: no dissolve), at its end or not.
fn kept_step(kept: Option<KeptBelow>, alpha: Option<u16>, ended: bool) -> KeptStep {
    match (ended, kept, alpha) {
        (true, ..) => KeptStep::Ended,
        (false, Some(KeptBelow { same: true, .. }), Some(alpha)) => KeptStep::One(alpha),
        (false, Some(KeptBelow { begun: false, .. }), Some(_)) => KeptStep::First,
        (false, Some(_), Some(alpha)) => KeptStep::Mixed(alpha),
        (false, ..) => KeptStep::Plain,
    }
}

/// The log's line for a video's last picture left on a plane of its own
/// (`Output::keep_left_video`).
fn left_on_plane_words(screens: usize) -> String {
    let on = if screens == 1 { "1 screen".to_owned() } else { format!("{screens} screens") };
    format!(
        "As one video takes another's place, the leaving video's last picture stays on a plane of its own on {on} \
         for the dissolve to start from: nothing was copied"
    )
}

/// What decides whether a video that comes in a fade goes onto its own plane at once, under
/// the fade's two pictures (`Output::video_comes_on_plane`).
#[derive(Clone, Copy)]
struct ComesRoad {
    /// The fade is a dissolve.
    dissolves: bool,
    /// The screen's last picture was a whole one: no video was on its plane.
    shown_whole: bool,
    /// What the screen showed with the video before on its plane is kept whole
    /// (`Output::keep_left_video`).
    left_kept: bool,
    /// Slides are painted on the processor.
    on_processor: bool,
}

/// A screen, as [`stands_in`] is asked about it.
#[derive(Clone, Copy)]
struct StandInScreen {
    /// Shown through a display's planes, not a window.
    on_planes: bool,
    /// An audience screen that shows the layer's video from a plane: not a stage screen, a
    /// key, the fill of a key on a display of its own, or see-through with colours sent
    /// straight. (A see-through screen sent multiplied by its alpha is one, with or without a
    /// key that leaves beside it in the same commits.)
    plain: bool,
    /// Its look shows the media behind the slide.
    shows_media: bool,
    /// It shows the Announcements layer now.
    shows_layer: bool,
}

/// What [`stands_in`] is asked about.
struct StandInRoad {
    /// Videos' pictures are read into the display's own memory.
    rooms: bool,
    /// Slides are painted on the processor (where a video in the layer's slide costs most).
    processor: bool,
    /// The slide shows an NDI source in a box.
    sources: bool,
    /// How many of `screens` are displays (the first ones); the rest go out over NDI or SDI.
    windows: usize,
    /// This very video stands in already (it plays on the displays' video planes now).
    standing: bool,
    screens: Vec<StandInScreen>,
}

/// True when every screen says the same of showing slides (`slides`, one per screen): all show
/// them or none does. Only then does a slide going on screen take the Announcements layer off
/// all the screens or off none, so a video opened for the displays' video planes is never left
/// to be painted for some.
fn all_alike(slides: &[bool]) -> bool {
    slides.windows(2).all(|pair| pair[0] == pair[1])
}

/// Whether a video that plays alone on the Announcements layer, filling the screen on black,
/// stands in for what the frame holds behind its slide (`Output::told_show`), so it is shown on
/// each display's video plane and not painted in the layer's slide.
///
/// Only where every screen then shows the very picture it would with the video painted: each
/// is an ordinary audience screen on a display's planes that shows the layer (which hides the
/// slide and what is behind it) and the media behind (which the video is drawn as). One screen
/// that does not show the layer would show the slide and the video behind, which the screens'
/// one video is then not: all of them keep the painted way. A screen sent out over NDI or
/// SDI keeps the painted way too: its painter needs the video's pixels, and copying each
/// picture out of the display's memory for it costs more than painting from pixels the player
/// gives (on a Raspberry Pi 4 the screens' thread was held 345 to 840 ms where it was 169 to
/// 210 ms painted). Only a video that stands in already goes on so when such a screen is added
/// while it plays, if the new screen shows the layer too: its pictures are in the display's
/// memory, and painting the displays from them costs more still (one pass of 0.9 s on a
/// Raspberry Pi 5 and 5 s on a Pi 4 at the change, against 0.19 s and 1.3 s staying). A slide with an NDI source in a box keeps the painted
/// way (its pictures come picture by picture). A slide's videos in boxes do not: nothing takes
/// their pictures meanwhile, as no screen draws the slide. Nor does a Backdrop, which is left
/// out under the video (the layer shows black beside a video fitted inside the screen).
/// Screens switched off, a test pattern and the screens' names change nothing: they are drawn
/// over or in place of a video behind the slide as they always are.
fn stands_in(road: &StandInRoad) -> bool {
    road.rooms
        && road.processor
        && !road.sources
        && road.windows > 0
        && (road.screens.len() == road.windows || road.standing)
        && road
            .screens
            .iter()
            .all(|screen| screen.on_planes && screen.plain && screen.shows_media && screen.shows_layer)
}

/// What decides whether the slide a screen keeps over the video on its plane stands for a whole
/// drawing (`Output::slide_stands_over_video`), once the screen, the video and the fade allow it.
#[derive(Clone, Copy)]
struct StandsRoad {
    /// What lies under the slide is drawn from the same things as under the kept one.
    same_under: bool,
    /// The slide's own part has the content the kept one was painted from (never so for a
    /// part with a picture that moves in it).
    same_over: bool,
    /// The kept slide's pixels are still held on the processor.
    kept_as_pixels: bool,
}

/// The kept slide stands when the whole picture would be the same one: the same part under the
/// slide and the same slide's part, still held as the pixels the plane shows.
fn slide_stands(road: StandsRoad) -> bool {
    road.same_under && road.same_over && road.kept_as_pixels
}

/// A dissolve, with what it starts from to be had as pixels on the processor: a whole picture
/// the screen showed, or, where a video was on the screen's plane, that picture put together
/// as the video left. Any other fade goes on as before.
fn comes_on_plane(road: ComesRoad) -> bool {
    road.dissolves && road.on_processor && (road.shown_whole || road.left_kept)
}

/// The log's line for what the screens showed with a video that leaves, kept whole
/// (`Output::keep_left_video`): on how many screens, and how long it took.
fn left_kept_words(screens: usize, took: Duration) -> String {
    let on = if screens == 1 { "1 screen".to_owned() } else { format!("{screens} screens") };
    format!(
        "As one video takes another's place, what {on} showed was kept as one picture for the dissolve to start \
         from, in {:.1} ms",
        took.as_secs_f64() * 1000.0
    )
}

/// A video's picture in planes, out of the display's memory: `size.0` bytes of brightness a
/// row, then `chroma_row` bytes a row of the two colour values in turn, or of each in a plane
/// of its own.
struct Nv12<'a> {
    luma: &'a [u8],
    chroma: sp_video::Chroma<'a>,
    size: (u32, u32),
    chroma_row: usize,
    colours: sp_video::Colours,
}

/// The fewest rows of a screen given to one core in [`compose_whole`], and the most cores.
const COMPOSE_BAND_ROWS: usize = 64;
const COMPOSE_BANDS: usize = 4;

/// What a screen shows with a video on a plane under its slide, as one whole picture (`into`:
/// rows of four bytes a pixel of a `screen` of that size, every pixel solid): the video's
/// picture turned into colours where the plane shows it (`placed`), black elsewhere, with the
/// slide's pixel over it (`slide`: the screen's size, colours multiplied by alpha). The
/// brightness is taken between the four pixels nearest each place (a video of another size
/// than its place is scaled so, about as the display scales it), the colour from the nearest
/// square. Nothing is written when anything is too small.
///
/// In bands, each on a core of its own: this runs on the screens' thread as one video takes
/// another's place, while the new video's first pictures wait. The video's picture is read
/// where it is lent (a display's or a decoder's memory), a row at a time on each band's core:
/// copied out whole first on one core, a Raspberry Pi 4 took 20 to 70 ms for that copy alone.
fn compose_whole(video: &Nv12<'_>, placed: sp_kms::plan::Placed, slide: &[u8], screen: (u32, u32), into: &mut [u8]) {
    let (w, h) = (video.size.0 as usize, video.size.1 as usize);
    let (screen_w, screen_h) = (screen.0 as usize, screen.1 as usize);
    let row = screen_w * 4;
    let chroma_rows = h.div_ceil(2);
    // (Each colour value's place in a row copied out: in turn, or one row after the other.)
    let (second, step, chroma_held) = match video.chroma {
        sp_video::Chroma::Interleaved(pairs) => {
            (1, 2, video.chroma_row >= w.div_ceil(2) * 2 && pairs.len() >= video.chroma_row * chroma_rows)
        }
        sp_video::Chroma::Separate { cb, cr } => {
            let held = video.chroma_row >= w.div_ceil(2) && cb.len().min(cr.len()) >= video.chroma_row * chroma_rows;
            (video.chroma_row, 1, held)
        }
    };
    if w == 0
        || h == 0
        || row == 0
        || video.luma.len() < w * h
        || !chroma_held
        || slide.len() < row * screen_h
        || into.len() < row * screen_h
    {
        return;
    }
    let [left, top, wide, tall] = placed.onto.map(|side| side as usize);
    let (right, bottom) = ((left + wide).min(screen_w), (top + tall).min(screen_h));
    // Where in the video the middle of each of the place's columns (and rows) is, in 256ths
    // of a pixel from the middle of the video's first: the pixel before, and the share of the
    // one after.
    let along = |from: u32, part: u32, onto: usize, most: usize| -> Vec<(usize, u32)> {
        (0..onto)
            .map(|at| {
                let middle = (f64::from(from) + (at as f64 + 0.5) * f64::from(part) / onto as f64) / 65536.0 - 0.5;
                let fixed = (middle.clamp(0.0, (most - 1) as f64) * 256.0).round() as usize;
                ((fixed >> 8).min(most - 1), (fixed & 255) as u32)
            })
            .collect()
    };
    let [from_x, from_y, part_w, part_h] = placed.source;
    let columns = along(from_x, part_w, wide, w);
    let rows = along(from_y, part_h, tall, h);
    let colours = super::yuv_colours(video.colours).whole();
    // (A video shown at its own size needs no taking between pixels.)
    let exact = columns.iter().chain(&rows).all(|(_, share)| *share == 0);
    let band = |first_row: usize, slide: &[u8], into: &mut [u8]| {
        let (mut upper, mut lower, mut chroma) = (vec![0u8; w], vec![0u8; w], vec![0u8; video.chroma_row * (3 - step)]);
        // Which of the video's rows each of the three holds.
        let mut held = [usize::MAX; 3];
        for (at, (slide, into)) in slide.chunks_exact(row).zip(into.chunks_exact_mut(row)).enumerate() {
            let y = first_row + at;
            if !(top..bottom).contains(&y) {
                // Above and below the video: the slide over black.
                for (over, pixel) in slide.as_chunks::<4>().0.iter().zip(into.as_chunks_mut::<4>().0) {
                    *pixel = [over[0], over[1], over[2], 255];
                }
                continue;
            }
            let (above, down) = rows[y - top];
            let below = (above + 1).min(h - 1);
            let nearest = if down >= 128 { below } else { above };
            // (Each row of the video is copied out whole before its bytes are read one at a
            // time: a display's or a decoder's memory is slow at that, and quick at this.)
            if held[0] != above {
                upper.copy_from_slice(&video.luma[above * w..][..w]);
                held[0] = above;
            }
            if !exact && held[1] != below {
                lower.copy_from_slice(&video.luma[below * w..][..w]);
                held[1] = below;
            }
            if held[2] != nearest / 2 {
                let at = (nearest / 2) * video.chroma_row;
                match video.chroma {
                    sp_video::Chroma::Interleaved(pairs) => chroma.copy_from_slice(&pairs[at..][..video.chroma_row]),
                    sp_video::Chroma::Separate { cb, cr } => {
                        let (first, rest) = chroma.split_at_mut(video.chroma_row);
                        first.copy_from_slice(&cb[at..][..video.chroma_row]);
                        rest.copy_from_slice(&cr[at..][..video.chroma_row]);
                    }
                }
                held[2] = nearest / 2;
            }
            let (upper, lower, chroma) = (&upper[..], &lower[..], &chroma[..]);
            // (The colour of a square is worked out once for the pixels that share it.)
            let (mut square_of, mut colour) = (usize::MAX, [0; 3]);
            for (x, (over, pixel)) in slide.as_chunks::<4>().0.iter().zip(into.as_chunks_mut::<4>().0).enumerate() {
                if over[3] == 255 || !(left..right).contains(&x) {
                    *pixel = [over[0], over[1], over[2], 255];
                    continue;
                }
                let (before, across) = columns[x - left];
                let after = (before + 1).min(w - 1);
                let bright = if exact {
                    upper[before]
                } else {
                    let mix = |row: &[u8]| u32::from(row[before]) * (256 - across) + u32::from(row[after]) * across;
                    ((mix(upper) * (256 - down) + mix(lower) * down + 32768) >> 16) as u8
                };
                let square = (if across >= 128 { after } else { before }) / 2 * step;
                if square != square_of {
                    (square_of, colour) = (square, colours.of_colour(chroma[square], chroma[square + second]));
                }
                let under = colours.rgb(bright, colour);
                if over[3] == 0 {
                    *pixel = [under[0], under[1], under[2], 255];
                    continue;
                }
                let left_of_under = 255 - u32::from(over[3]);
                for part in 0..3 {
                    pixel[part] =
                        (u32::from(over[part]) + (u32::from(under[part]) * left_of_under + 127) / 255).min(255) as u8;
                }
                pixel[3] = 255;
            }
        }
    };
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let bands =
        if screen_h >= COMPOSE_BAND_ROWS * 2 { cores.min(COMPOSE_BANDS).min(screen_h / COMPOSE_BAND_ROWS) } else { 1 };
    let each = screen_h.div_ceil(bands.max(1));
    let (slide, into) = (&slide[..row * screen_h], &mut into[..row * screen_h]);
    if bands <= 1 {
        band(0, slide, into);
        return;
    }
    let band = &band;
    std::thread::scope(|scope| {
        let mut parts = slide.chunks(row * each).zip(into.chunks_mut(row * each)).enumerate();
        let first = parts.next();
        for (at, (slide, into)) in parts {
            scope.spawn(move || band(at * each, slide, into));
        }
        if let Some((_, (slide, into))) = first {
            band(0, slide, into);
        }
    });
}

/// Which video a frame shows behind the slide, as far as the screens' thread can tell one
/// from the next: its player's number, where it has one (`sp_video::Frames::feed`); `Some(None)`
/// for a source without (a live one, a web page). `None` with no video.
fn playing(frame: &Frame) -> Option<Option<u64>> {
    match &frame.video {
        Some(frames) => Some(frames.feed()),
        None => frame.ndi_media.as_ref().map(|_| None),
    }
}

/// The video whose picture a display would not take on a plane. Only that video is painted
/// from then on: a refusal is about one picture (its size, its colours, where it was placed),
/// and held against every later video it left a Room box painting all of them until it was
/// started again.
#[derive(Default)]
struct Refused(Option<Option<u64>>);

impl Refused {
    fn refuse(&mut self, playing: Option<Option<u64>>) {
        self.0 = playing;
    }

    /// Whether the video `playing` now is the one refused. Never with none in the frame: a
    /// video that is opening is tried on the plane.
    fn holds(&self, playing: Option<Option<u64>>) -> bool {
        self.0.is_some() && self.0 == playing
    }

    /// A frame shows `playing`: a refusal of another video, or with none, is over.
    fn goes_on(&mut self, playing: Option<Option<u64>>) {
        if self.0 != playing {
            self.0 = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A video on its own plane lies where the painter puts one behind the slide: on the slide,
    /// as before, where the slide shows whole; over all of a screen the slide fills, less of it
    /// kept at the top, the middle or the bottom, and one made as wide as the wall whole.
    #[test]
    fn a_video_on_its_plane_covers_a_screen_the_slide_fills() {
        use sp_model::{ImageFit, Keep, Placing};
        let fixed = |side: u32| side << 16;
        for screen in [(1920, 1080), (3840, 2160), (1920, 384), (2432, 640), (256, 1152)] {
            for fit in [ImageFit::Fill, ImageFit::Fit, ImageFit::Stretch] {
                let whole = video_place((1920, 1080), fit, sp_render::Placement::default(), screen);
                assert_eq!(whole, sp_kms::plan::place((1920, 1080), plane_fit(fit), slide_area(screen)));
            }
            for keep in [Keep::Start, Keep::Middle, Keep::End] {
                let filled = sp_render::Placement { placing: Placing::Fill(keep), screen: Some(screen) };
                let placed = video_place((1920, 1080), ImageFit::Fill, filled, screen).expect("placed");
                assert_eq!(placed.onto, [0, 0, screen.0, screen.1], "{screen:?} {keep:?}");
                let own = video_place(screen, ImageFit::Fill, filled, screen).expect("placed");
                assert_eq!(own.source, [0, 0, fixed(screen.0), fixed(screen.1)], "{screen:?} {keep:?}");
                // Shown whole, none of it is cut off, upright or sideways.
                for video in [(886, 1920), (1920, 886), (1440, 1080)] {
                    let placed = video_place(video, ImageFit::Fit, filled, screen).expect("placed");
                    let [x, y, w, h] = placed.onto;
                    assert!(x + w <= screen.0 && y + h <= screen.1, "{video:?} {screen:?} {keep:?}");
                    // (But for the part of a pixel its place is rounded by.)
                    for (shown, all, on) in [(placed.source[2], video.0, w), (placed.source[3], video.1, h)] {
                        let cut = 1.0 - f64::from(shown) / f64::from(fixed(all));
                        assert!(cut * f64::from(on) <= 1.0, "{video:?} {screen:?} {keep:?}: {cut} of it is cut off");
                    }
                }
            }
        }
        // The top, the middle and the bottom of a wide wall's picture.
        for (keep, first) in [(Keep::Start, 0), (Keep::Middle, 348), (Keep::End, 696)] {
            let filled = sp_render::Placement { placing: Placing::Fill(keep), screen: Some((1920, 384)) };
            let placed = video_place((1920, 1080), ImageFit::Fill, filled, (1920, 384)).expect("placed");
            assert_eq!(placed.source, [0, fixed(first), fixed(1920), fixed(384)], "{keep:?}");
        }
    }

    /// What would need anything painted between two steps of an object's fade, or isn't on this one
    /// display alone, is painted as ever.
    #[test]
    fn an_object_fades_on_planes_only_where_nothing_else_is_drawn() {
        let road = BuildRoad { alone: true, kept_as_pixels: true, whole: true, stands: true, video: None };
        assert_eq!(build_road(road), Some(false));
        assert_eq!(build_road(BuildRoad { video: Some(true), ..road }), Some(true));
        assert_eq!(build_road(BuildRoad { video: Some(false), ..road }), None);
        for one_less in [
            BuildRoad { alone: false, ..road },
            BuildRoad { kept_as_pixels: false, ..road },
            BuildRoad { whole: false, ..road },
            BuildRoad { stands: false, ..road },
        ] {
            assert_eq!(build_road(one_less), None);
            assert_eq!(build_road(BuildRoad { video: Some(true), ..one_less }), None);
        }
    }

    #[test]
    fn the_refusal_aid_can_name_a_screen_or_a_leaving_video() {
        let left = |asked, screen, leaving| refusals_left(asked, screen, leaving);
        assert_eq!(left("3\n", "Projector", false).as_deref(), Some("2 "));
        assert_eq!(left("2 ", "Projector", false).as_deref(), Some("1 "));
        assert_eq!(left("0 ", "Projector", false), None);
        assert_eq!(left("5 Back wall", "Back wall", false).as_deref(), Some("4 Back wall"));
        assert_eq!(left("5 Back wall", "Projector", true), None);
        assert_eq!(left("1 leaving", "Projector", true).as_deref(), Some("0 leaving"));
        assert_eq!(left("1 leaving", "Projector", false), None);
        assert_eq!(left("", "Projector", true), None);
    }

    #[test]
    fn an_announcement_video_is_asked_for_the_planes_only_where_all_screens_show_slides_or_none_does() {
        assert!(all_alike(&[]));
        assert!(all_alike(&[true]));
        assert!(all_alike(&[true, true, true]));
        assert!(all_alike(&[false, false]));
        // A lobby screen beside a slides screen: a slide going on screen would leave the video
        // on one of them only.
        assert!(!all_alike(&[true, false]));
        assert!(!all_alike(&[false, false, true]));
    }

    #[test]
    fn an_announcement_video_stands_in_only_where_every_screen_shows_it_alone() {
        let screen = || StandInScreen { on_planes: true, plain: true, shows_media: true, shows_layer: true };
        let road = || StandInRoad {
            rooms: true,
            processor: true,
            sources: false,
            windows: 2,
            standing: false,
            screens: vec![screen(), screen()],
        };
        assert!(stands_in(&road()));
        // No display memory for videos, slides painted on the GPU.
        assert!(!stands_in(&StandInRoad { rooms: false, ..road() }));
        assert!(!stands_in(&StandInRoad { processor: false, ..road() }));
        // Something else is taken or sent picture by picture, or would show beside the video.
        assert!(!stands_in(&StandInRoad { sources: true, ..road() }));
        // A screen sent out over NDI or SDI needs the video's pixels: the painted way.
        let sent = |shows_layer| StandInScreen { shows_layer, ..screen() };
        assert!(!stands_in(&StandInRoad { screens: vec![screen(), screen(), sent(true)], ..road() }));
        assert!(!stands_in(&StandInRoad { screens: vec![screen(), screen(), sent(false)], ..road() }));
        // A video that stands in already stays when such a screen is added, if it shows the layer.
        let standing = |shows| StandInRoad { standing: true, screens: vec![screen(), sent(shows)], ..road() };
        assert!(stands_in(&standing(true)));
        assert!(!stands_in(&standing(false)));
        // Outputs alone, with no display, have no plane to show it on.
        assert!(!stands_in(&StandInRoad { windows: 0, screens: vec![sent(true)], ..road() }));
        // No screen at all, and one screen that would show another picture.
        assert!(!stands_in(&StandInRoad { windows: 0, screens: Vec::new(), ..road() }));
        for other in [
            StandInScreen { on_planes: false, ..screen() },
            StandInScreen { plain: false, ..screen() },
            StandInScreen { shows_media: false, ..screen() },
            StandInScreen { shows_layer: false, ..screen() },
        ] {
            assert!(!stands_in(&StandInRoad { screens: vec![screen(), other], ..road() }));
        }
    }

    #[test]
    fn a_refused_picture_has_only_its_own_video_painted() {
        let mut refused = Refused::default();
        assert!(!refused.holds(Some(Some(7))) && !refused.holds(None));
        refused.refuse(Some(Some(7)));
        assert!(refused.holds(Some(Some(7))), "the same video stays painted");
        // The next video, one that is opening, and one without a number are tried on the plane.
        assert!(!refused.holds(Some(Some(8))) && !refused.holds(None) && !refused.holds(Some(None)));
        refused.goes_on(Some(Some(7)));
        assert!(refused.holds(Some(Some(7))));
        refused.goes_on(Some(Some(8)));
        assert!(!refused.holds(Some(Some(7))), "the first video, back again, is tried again too");
        // A live source has no number: its refusal ends with it.
        refused.refuse(Some(None));
        assert!(refused.holds(Some(None)));
        refused.goes_on(None);
        assert!(!refused.holds(Some(None)));
    }

    #[test]
    fn a_slide_kept_over_a_video_stands_only_for_the_same_whole_picture() {
        let same = StandsRoad { same_under: true, same_over: true, kept_as_pixels: true };
        assert!(slide_stands(same), "told again what it shows, a screen paints nothing and begins no fade");
        // Another slide, or a message over the same one: its own part is other content.
        assert!(!slide_stands(StandsRoad { same_over: false, ..same }));
        // Another Backdrop or theme colour where the video leaves it showing.
        assert!(!slide_stands(StandsRoad { same_under: false, ..same }));
        // The kept slide's pixels were let go: it is painted again.
        assert!(!slide_stands(StandsRoad { kept_as_pixels: false, ..same }));
    }

    #[test]
    fn a_video_that_comes_in_a_dissolve_goes_onto_its_plane_from_what_the_screen_showed() {
        let road = ComesRoad { dissolves: true, shown_whole: true, left_kept: false, on_processor: true };
        assert!(comes_on_plane(road), "from a whole picture");
        // From a video on the screen's plane: only with what the screen showed kept whole.
        assert!(!comes_on_plane(ComesRoad { shown_whole: false, ..road }));
        assert!(comes_on_plane(ComesRoad { shown_whole: false, left_kept: true, ..road }));
        // Never another kind of fade, nor where slides are painted on the GPU.
        assert!(!comes_on_plane(ComesRoad { dissolves: false, left_kept: true, ..road }));
        assert!(!comes_on_plane(ComesRoad { on_processor: false, left_kept: true, ..road }));
    }

    #[test]
    fn a_leaving_videos_picture_stays_on_a_plane_of_its_own_only_where_it_covers_the_screen() {
        let placed = |onto| Some(sp_kms::plan::Placed { source: [0, 0, 1920 << 16, 1080 << 16], onto });
        let road = StaysRoad { placed: placed([0, 0, 1920, 1080]), screen: (1920, 1080), numbered: true };
        assert!(stays_on_plane(road));
        // No plane for it, or no video on the lower plane.
        assert!(!stays_on_plane(StaysRoad { placed: None, ..road }));
        // A video with bars beside it (4:3 fitted on a wide screen), or on a larger screen.
        assert!(!stays_on_plane(StaysRoad { placed: placed([240, 0, 1440, 1080]), ..road }));
        assert!(!stays_on_plane(StaysRoad { screen: (3840, 2160), ..road }));
        // A live source's pictures carry no number.
        assert!(!stays_on_plane(StaysRoad { numbered: false, ..road }));
        assert!(left_on_plane_words(1).contains("on 1 screen for"));
        assert!(left_on_plane_words(2).contains("on 2 screens for"));
    }

    #[test]
    fn a_new_output_waits_for_an_announcement_videos_pixels_while_it_is_opened_again() {
        let just = Some(Duration::from_millis(400));
        assert!(waits_for_pixels(true, true, just, false));
        // No video standing in on the planes, or no screen sent out.
        assert!(!waits_for_pixels(false, true, just, true));
        assert!(!waits_for_pixels(true, false, just, true));
        assert!(!waits_for_pixels(true, true, None, false));
        // Later: only while the app has the video open a second time.
        let later = Some(Duration::from_secs(4));
        assert!(waits_for_pixels(true, true, later, true));
        assert!(!waits_for_pixels(true, true, later, false));
        assert!(!waits_for_pixels(true, true, Some(WAITS_FOR_PIXELS), false));
        // The picture such a screen is painted with meanwhile: copied out at once, then 25
        // times as long after a copy as it took, ten times a second at most and once every
        // ten seconds at least.
        let ms = Duration::from_millis;
        assert!(stand_in_due(None));
        assert!(!stand_in_due(Some((ms(99), ms(2)))));
        assert!(stand_in_due(Some((ms(100), ms(2)))));
        assert!(!stand_in_due(Some((ms(490), ms(20)))));
        assert!(stand_in_due(Some((ms(500), ms(20)))));
        // A copy of 0.2 s (a Raspberry Pi 4): the next one five seconds on.
        assert!(!stand_in_due(Some((ms(4990), ms(200)))));
        assert!(stand_in_due(Some((ms(5000), ms(200)))));
        assert!(!stand_in_due(Some((ms(9990), ms(700)))));
        assert!(stand_in_due(Some((ms(10000), ms(700)))));
        // A picture copied before the newest screen began to go out is not that screen's.
        let now = Instant::now();
        assert!(!stands_in_since(None, Some(now)));
        assert!(stands_in_since(Some(now), None));
        assert!(stands_in_since(Some(now + ms(5)), Some(now)));
        assert!(!stands_in_since(Some(now), Some(now + ms(5))));
    }

    #[test]
    fn a_dissolve_from_one_video_to_another_steps_the_kept_pictures_plane_from_solid_to_clear() {
        use sp_model::TransitionKind;
        // The steps the screens' thread draws of a fade, as `over_on_planes` works them out.
        let walk = |kind: TransitionKind, same: bool| {
            let mut kept = Some(KeptBelow { same, begun: false });
            let mut steps = Vec::new();
            for at in [0.02f32, 0.25, 0.5, 0.75, 0.98, 1.0] {
                let weights = sp_render::blend_weights(kind, at).expect("a fade that is a sum");
                let alpha = sp_kms::plan::between_alpha(weights.from, weights.to, weights.plus);
                let ended = weights == sp_render::Weights { from: 0.0, to: 1.0, plus: [0.0; 3] };
                steps.push(kept_step(kept, alpha, ended));
                // (`fade_step` marks the first step shown.)
                kept = kept.map(|kept| KeptBelow { begun: true, ..kept });
            }
            steps
        };
        let part = |share: f32| (share * f32::from(sp_kms::plan::SOLID)).round() as u16;
        // Two slides: the first step shows the kept picture's plane solid under the slide the
        // fade starts from, then each step mixes the slides over that plane at what is left of
        // the first video, and the end leaves the new slide alone over the new video.
        assert_eq!(
            walk(TransitionKind::Dissolve, false),
            [
                KeptStep::First,
                KeptStep::Mixed(part(0.75)),
                KeptStep::Mixed(part(0.5)),
                KeptStep::Mixed(part(0.25)),
                KeptStep::Mixed(part(0.02)),
                KeptStep::Ended
            ]
        );
        // One slide over both videos: only the plane's alpha moves, from the first step.
        assert_eq!(
            walk(TransitionKind::Dissolve, true),
            [
                KeptStep::One(part(0.98)),
                KeptStep::One(part(0.75)),
                KeptStep::One(part(0.5)),
                KeptStep::One(part(0.25)),
                KeptStep::One(part(0.02)),
                KeptStep::Ended
            ]
        );
        // A fade that is no dissolve keeps no plane between: it is mixed over the one video.
        let fade = walk(TransitionKind::Fade, false);
        assert!(fade[..5].iter().all(|step| *step == KeptStep::Plain), "{fade:?}");
        assert_eq!(fade[5], KeptStep::Ended);
    }

    #[test]
    fn a_dissolve_over_a_kept_video_begins_with_a_step_that_mixes_nothing() {
        let two = KeptBelow { same: false, begun: false };
        // Two slides: first the one it starts from, whole; then mixed steps; then the end.
        assert_eq!(kept_step(Some(two), Some(60000), false), KeptStep::First);
        assert_eq!(kept_step(Some(KeptBelow { begun: true, ..two }), Some(40000), false), KeptStep::Mixed(40000));
        assert_eq!(kept_step(Some(KeptBelow { begun: true, ..two }), Some(0), true), KeptStep::Ended);
        // One slide over both videos: never mixed, from the first step.
        let one = KeptBelow { same: true, begun: false };
        assert_eq!(kept_step(Some(one), Some(60000), false), KeptStep::One(60000));
        assert_eq!(kept_step(Some(KeptBelow { begun: true, ..one }), Some(100), false), KeptStep::One(100));
        // No video kept, or a fade that is no dissolve: as between two slides over one video.
        assert_eq!(kept_step(None, Some(30000), false), KeptStep::Plain);
        assert_eq!(kept_step(Some(two), None, false), KeptStep::Plain);
        assert_eq!(kept_step(None, None, true), KeptStep::Ended);
    }

    #[test]
    fn the_log_says_how_long_keeping_what_a_screen_showed_took() {
        let words = left_kept_words(1, Duration::from_micros(23_400));
        assert!(words.contains("what 1 screen showed") && words.ends_with("in 23.4 ms"), "{words}");
        assert!(left_kept_words(2, Duration::ZERO).contains("what 2 screens showed"));
    }

    /// A video of one grey (brightness 126 of 16..235, no colour: 128 as red, green and blue),
    /// `w` by `h`, its left half darker (brightness 16: black) when `halves`.
    fn grey_video(w: usize, h: usize, halves: bool) -> (Vec<u8>, Vec<u8>) {
        let mut luma = vec![126u8; w * h];
        if halves {
            luma.chunks_exact_mut(w).for_each(|row| row[..w / 2].fill(16));
        }
        (luma, vec![128u8; w.div_ceil(2) * 2 * h.div_ceil(2)])
    }

    #[test]
    fn what_a_screen_showed_over_a_videos_plane_is_put_together_whole() {
        let colours = sp_video::Colours { matrix: sp_video::Matrix::Bt709, full_range: false };
        let (luma, chroma) = grey_video(4, 4, false);
        let video =
            Nv12 { luma: &luma, chroma: sp_video::Chroma::Interleaved(&chroma), size: (4, 4), chroma_row: 4, colours };
        // A screen 8 x 4 with the video, as it is, in its right half; the slide is clear but
        // for a solid white top row and a half-clear red pixel over the video.
        let mut slide = vec![0u8; 8 * 4 * 4];
        slide[..8 * 4].fill(255);
        slide[(8 * 3 + 7) * 4..][..4].copy_from_slice(&[128, 0, 0, 128]);
        let placed = sp_kms::plan::Placed { source: [0, 0, 4 << 16, 4 << 16], onto: [4, 0, 4, 4] };
        let mut whole = vec![7u8; 8 * 4 * 4];
        compose_whole(&video, placed, &slide, (8, 4), &mut whole);
        let pixel = |x: usize, y: usize| whole[(y * 8 + x) * 4..][..4].to_vec();
        assert_eq!(pixel(0, 0), [255, 255, 255, 255], "the slide where it is solid");
        assert_eq!(pixel(6, 0), [255, 255, 255, 255], "also over the video");
        assert_eq!(pixel(1, 2), [0, 0, 0, 255], "black where neither the video nor the slide is");
        assert_eq!(pixel(5, 2), [128, 128, 128, 255], "the video where its plane is");
        assert_eq!(pixel(7, 3), [192, 64, 64, 255], "the slide's half-clear red over the video");
        assert!(whole.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255), "every pixel is solid");
        // Too small a buffer, or a video with rows missing: nothing is written.
        let mut short = vec![7u8; 8 * 4 * 4 - 1];
        compose_whole(&video, placed, &slide, (8, 4), &mut short);
        assert!(short.iter().all(|byte| *byte == 7));
        let cut = Nv12 { luma: &luma[..15], ..video };
        let mut whole = vec![7u8; 8 * 4 * 4];
        compose_whole(&cut, placed, &slide, (8, 4), &mut whole);
        assert!(whole.iter().all(|byte| *byte == 7));
    }

    #[test]
    fn a_video_of_another_size_is_scaled_to_its_place_and_in_bands_as_on_one_core() {
        let colours = sp_video::Colours { matrix: sp_video::Matrix::Bt709, full_range: false };
        // Black on the left, grey on the right, 8 x 8, onto 16 x 16 of a screen 16 x 16: the
        // edge is in the middle, one pixel of it between the two (the brightness is taken
        // between the pixels nearest each place).
        let (luma, chroma) = grey_video(8, 8, true);
        let video =
            Nv12 { luma: &luma, chroma: sp_video::Chroma::Interleaved(&chroma), size: (8, 8), chroma_row: 8, colours };
        let placed = sp_kms::plan::Placed { source: [0, 0, 8 << 16, 8 << 16], onto: [0, 0, 16, 16] };
        let slide = vec![0u8; 16 * 16 * 4];
        let mut whole = vec![0u8; 16 * 16 * 4];
        compose_whole(&video, placed, &slide, (16, 16), &mut whole);
        for row in whole.as_chunks::<{ 16 * 4 }>().0 {
            let reds: Vec<u8> = row.as_chunks::<4>().0.iter().map(|pixel| pixel[0]).collect();
            assert!(reds[..7].iter().all(|red| *red == 0), "{reds:?}");
            assert!(reds[9..].iter().all(|red| *red == 128), "{reds:?}");
            assert!(reds[7] < reds[8] && reds[7] > 0 && reds[8] < 128, "{reds:?}");
        }
        // The middle half of the video (its source rectangle) fills the place: the edge stays
        // in the middle.
        let placed = sp_kms::plan::Placed { source: [2 << 16, 2 << 16, 4 << 16, 4 << 16], onto: [0, 0, 16, 16] };
        compose_whole(&video, placed, &slide, (16, 16), &mut whole);
        assert_eq!((whole[5 * 4], whole[10 * 4]), (0, 128));
        // The same picture with each colour value in a plane of its own comes out the same.
        let mut pairs = vec![0u8; 8 * 4];
        for (at, pair) in pairs.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            *pair = [(at * 7 % 200) as u8 + 20, (at * 13 % 200) as u8 + 30];
        }
        let (cb, cr): (Vec<u8>, Vec<u8>) = pairs.as_chunks::<2>().0.iter().map(|pair| (pair[0], pair[1])).unzip();
        let two = Nv12 { chroma: sp_video::Chroma::Interleaved(&pairs), ..video };
        let three = Nv12 { chroma: sp_video::Chroma::Separate { cb: &cb, cr: &cr }, chroma_row: 4, ..video };
        let (mut from_two, mut from_three) = (vec![0u8; 16 * 16 * 4], vec![1u8; 16 * 16 * 4]);
        compose_whole(&two, placed, &slide, (16, 16), &mut from_two);
        compose_whole(&three, placed, &slide, (16, 16), &mut from_three);
        assert_eq!(from_two, from_three);
        assert!(from_two.as_chunks::<4>().0.iter().any(|pixel| pixel[0] != pixel[2]), "the colours are told apart");
        // (A plane of colour too short for the picture: nothing is written.)
        let short = Nv12 { chroma: sp_video::Chroma::Separate { cb: &cb[..15], cr: &cr }, chroma_row: 4, ..video };
        let mut untouched = vec![7u8; 16 * 16 * 4];
        compose_whole(&short, placed, &slide, (16, 16), &mut untouched);
        assert!(untouched.iter().all(|byte| *byte == 7));
        // A screen tall enough to be shared out among the cores comes out as on one.
        let tall = COMPOSE_BAND_ROWS * 4 + 3;
        let (luma, chroma) = grey_video(6, 6, true);
        let video =
            Nv12 { luma: &luma, chroma: sp_video::Chroma::Interleaved(&chroma), size: (6, 6), chroma_row: 6, colours };
        let placed = sp_kms::plan::Placed { source: [0, 0, 6 << 16, 6 << 16], onto: [1, 2, 9, tall as u32 - 4] };
        let slide: Vec<u8> = (0..10 * tall * 4).map(|at| if at % 4 == 3 { (at / 4 % 256) as u8 } else { 0 }).collect();
        let mut banded = vec![0u8; 10 * tall * 4];
        compose_whole(&video, placed, &slide, (10, tall as u32), &mut banded);
        // (Each row alone, as a screen of one row placed where that row is.)
        for (y, row) in banded.as_chunks::<{ 10 * 4 }>().0.iter().enumerate() {
            let pixel = &row[8 * 4..][..4];
            let over = slide[(y * 10 + 8) * 4 + 3];
            let in_place = (2..tall - 2).contains(&y);
            assert_eq!(pixel[3], 255);
            if !in_place || over == 255 {
                assert_eq!(pixel[..3], [0, 0, 0], "row {y}");
            } else {
                // Grey (the video's right half) under the slide's own alpha.
                let wanted = ((128 * (255 - u32::from(over)) + 127) / 255) as u8;
                assert_eq!(pixel[..3], [wanted; 3], "row {y}");
            }
        }
    }

    #[test]
    fn a_live_source_that_stops_fades_off_its_plane_as_a_painted_one_does() {
        assert_eq!(live_alpha(None), sp_kms::plan::SOLID, "no video");
        assert_eq!(plane_alpha(1.0), sp_kms::plan::SOLID);
        assert_eq!(plane_alpha(0.0), 0);
        assert_eq!(plane_alpha(0.5), 32768);
        // A source that sent a picture just now is whole, and so is one the renderer has not
        // heard of (its pictures are shown as they come, as before).
        let frames = sp_video::LiveFrames::new();
        frames.set_source("PLANES TEST (fade)");
        let video = sp_video::Frames::Live(frames);
        assert_eq!(live_alpha(Some(&video)), sp_kms::plan::SOLID, "nothing known of it");
        sp_render::note_input_picture("PLANES TEST (fade)", None);
        assert_eq!(live_alpha(Some(&video)), sp_kms::plan::SOLID, "it sends");
    }

    #[test]
    fn when_pictures_reach_the_display_is_smoothed_and_said_once_a_second() {
        let mut reached = Reached::default();
        let start = Instant::now();
        assert_eq!(reached.said(start, "Screen 1", true), None, "the second begins");
        let period = Duration::from_millis(20);
        assert_eq!(reached.add(0.040, true, None, None, period, false).lead, 0.040);
        // The first pictures: the lower median of those so far.
        assert_eq!(reached.add(0.072, true, None, None, period, false).lead, 0.040);
        assert_eq!(reached.said(start + Duration::from_millis(500), "Screen 1", true), None);
        let words = reached.said(start + Duration::from_secs(1), "Screen 1", true).expect("a second gone");
        assert!(words.contains("2 pictures reached the display 56.0 ms after their sender stamped them"), "{words}");
        assert!(words.contains("least 40.0, most 72.0; smoothed 40.0"), "{words}");
        assert_eq!(reached.said(start + Duration::from_secs(3), "Screen 1", true), None, "none since");
    }

    #[test]
    fn a_videos_pictures_are_put_out_before_their_sound_for_the_refresh_that_shows_them() {
        // 23.976 pictures a second at 1080p23.976, each shown 12 ms after its sound.
        let period = Duration::from_secs_f64(1001.0 / 24000.0);
        let mut reached = Reached::default();
        let start = Instant::now();
        let mut led = sp_kms::plan::Led { lead: 0.0, pass_over: false };
        for _ in 0..48 {
            led = reached.add(0.020, false, Some(7), Some(0.012), period, false);
        }
        // Five eighths of a refresh before the refresh, which is 12 ms after the sound.
        assert!((led.lead - (0.625 * period.as_secs_f64() - 0.012)).abs() < 1e-9 && !led.pass_over, "{led:?}");
        assert_eq!(reached.said(start, "Screen 1", false), None, "the second begins");
        let words = reached.said(start + Duration::from_secs(1), "Screen 1", false).expect("a second gone");
        assert!(words.contains("put out 14.1 ms before their sound, for the refresh 12.0 ms after it"), "{words}");
    }

    #[test]
    fn a_small_still_is_the_video_where_its_plane_is_with_the_slide_over_it() {
        // A video of one grey (brightness 126 of 16..235, no colour) as planes.
        let (luma, chroma) = (vec![126u8; 16 * 8], vec![128u8; 16 * 4]);
        let colours = sp_video::Colours { matrix: sp_video::Matrix::Bt709, full_range: false };
        let chroma = sp_video::Chroma::Interleaved(&chroma);
        let planes = sp_video::Planes { width: 16, height: 8, luma: &luma, chroma, colours, room: Some(0) };
        let mut small = vec![0u8; 4 * 2 * 4];
        sample_small(&planes, (4, 2), &mut small);
        assert!(small.as_chunks::<4>().0.iter().all(|pixel| *pixel == [128, 128, 128, 255]), "{small:?}");
        // On a screen 8 x 4, the video in its right half; the slide is clear but for a solid
        // white top row and a half-clear red pixel over the video.
        let mut slide = vec![0u8; 8 * 4 * 4];
        slide[..8 * 4].fill(255);
        slide[(8 * 3 + 7) * 4..][..4].copy_from_slice(&[128, 0, 0, 128]);
        let placed = sp_kms::plan::Placed { source: [0, 0, 16 << 16, 8 << 16], onto: [4, 0, 4, 4] };
        let mut still = vec![0u8; 8 * 4 * 4];
        compose_still(&small, (4, 2), &slide, (8, 4), placed, (16, 8), &mut still);
        // (The still is 4 x 2 here: a pixel for every 2 x 2 of the screen, taken at its middle.)
        let pixel = |x: usize, y: usize| still[(y * 4 + x) * 4..][..4].to_vec();
        assert_eq!(pixel(0, 1), [0, 0, 0, 255], "black where neither the video nor the slide is");
        assert_eq!(pixel(2, 1), [128, 128, 128, 255], "the video where its plane is");
        assert_eq!(pixel(3, 1), [192, 64, 64, 255], "the slide's half-clear red over the video");
    }
}
