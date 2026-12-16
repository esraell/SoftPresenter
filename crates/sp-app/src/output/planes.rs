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
//! that is seen behind the slide, or every screen is see-through or keyed). What changes while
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
//! - the screen is see-through, or another screen shows its key.
//!
//! A commit is not made before the one before it has reached the display, which is what paces
//! a fade's steps to the display, as a window's next picture does.

use std::any::Any;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sp_model::Uuid;
use sp_render::{PaintError, Solid, SolidPass, target_texture, wgpu};

use super::{
    Draw, For, Frame, Held, Onto, Output, OverVideo, Part, Shown, Steady, Target, copies_preview, into_texture,
};

/// A display's planes, as a screen is shown on them.
pub(super) struct OnPlanes {
    screen: sp_kms::Screen,
    /// See `Target::in_texture`.
    pub(super) in_texture: bool,
    /// What a see-through picture or a key is made solid in before it is read back.
    solid: Option<wgpu::Texture>,
    /// Why pictures were painted and not shown by the planes as they are, each said in the log once.
    said: Vec<&'static str>,
    /// The screen's last picture was a video's on the lower plane, with the slide over it.
    video_on_plane: bool,
    /// How many pictures in a row were, for the log.
    video_pictures: u64,
    /// How many of the video's pictures went onto its plane since the minute's line in the log.
    minute_pictures: u64,
    /// The display would not take a picture of this video on a plane: that video's are
    /// painted from then on. The next video is tried on the plane again.
    video_refused: Refused,
    /// A picture was shown with no texture since the GPU was last handed the thread's work
    /// (see `Output::hand_over_for_planes`).
    direct: bool,
    /// How many of videos' pictures the display had said it showed on the video's plane when
    /// that was last counted (`sp_kms::Screen::video_pictures`).
    counted: u64,
    /// How long after they were due the video's pictures reached the display.
    reached: Reached,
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

/// How long after they were due a video's pictures reached the display (a live source's after
/// its sender stamped them), smoothed for the sound to be timed by (`sp_video::set_shown_after`),
/// and over each second for the sync trace.
#[derive(Default)]
struct Reached {
    /// Smoothed, in seconds.
    smoothed: Option<f64>,
    /// The first [`REACHED_FIRST`] pictures' figures, whose lower median is the smoothed one
    /// until there are so many.
    first: Vec<f64>,
    /// The second's: how many, their sum, the least and the most, in seconds; and when it began.
    count: u32,
    sum: f64,
    least: f64,
    most: f64,
    since: Option<Instant>,
}

/// How many pictures' figures the smoothed one starts from ([`Reached::add`]), and how much
/// later than it one picture counts at most, in seconds.
const REACHED_FIRST: usize = 8;
const REACHED_MOST_OVER: f64 = 0.010;

impl Reached {
    /// A picture reached the display `after` (seconds, less than 0 for one shown before it was
    /// due) its time; the smoothed figure after it.
    fn add(&mut self, after: f64) -> f64 {
        let smoothed = if self.first.len() < REACHED_FIRST {
            self.first.push(after);
            let mut sorted = self.first.clone();
            sorted.sort_by(f64::total_cmp);
            sorted[(sorted.len() - 1) / 2]
        } else {
            // About half a second of pictures at 60 a second. A picture that came much later
            // than the rest was held on its way (the first of a video waits for the screens'
            // thread to paint its start, some hundreds of ms on a Raspberry Pi 4); counted
            // whole, it would put every picture of the next seconds out early for the sound.
            let smoothed = self.smoothed.unwrap_or(after);
            smoothed + (after.min(smoothed + REACHED_MOST_OVER) - smoothed) / 32.0
        };
        self.smoothed = Some(smoothed);
        if self.count == 0 {
            (self.least, self.most) = (after, after);
        }
        self.count += 1;
        self.sum += after;
        self.least = self.least.min(after);
        self.most = self.most.max(after);
        smoothed
    }

    /// The trace's line for the second, once a second; it starts the next.
    fn said(&mut self, now: Instant, name: &str, live: bool) -> Option<String> {
        let since = *self.since.get_or_insert(now);
        if now.duration_since(since) < Duration::from_secs(1) || self.count == 0 {
            return None;
        }
        let ms = |seconds: f64| seconds * 1000.0;
        let words = format!(
            "sync picture on \"{name}\": {} pictures reached the display {:.1} ms after {} (least {:.1}, most {:.1}; smoothed \
             {:.1})",
            self.count,
            ms(self.sum / f64::from(self.count)),
            if live { "their sender stamped them" } else { "they were put out" },
            ms(self.least),
            ms(self.most),
            ms(self.smoothed.unwrap_or(0.0)),
        );
        (self.count, self.sum, self.since) = (0, 0.0, Some(now));
        Some(words)
    }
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
                direct: false,
                video_on_plane: false,
                video_pictures: 0,
                minute_pictures: 0,
                video_refused: Refused::default(),
                counted: 0,
                reached: Reached::default(),
            })),
            pass: None,
            // Made at the screen's size when a picture is first painted into it.
            texture: target_texture(&self.device, 1, 1),
            config,
            shown: None,
            fade: None,
            configured: true,
            trouble: crate::applog::Lasting::default(),
            state: Shown::default(),
            passed_over: None,
            passed_over_said: false,
            uncovered: false,
            pretend_panic: false,
            picture_in_hand: false,
            close: None,
            close_shown: None,
            close_tries: 0,
        });
    }

    /// Shows a picture on a screen's planes with no texture, where that can be (see the
    /// module's notes), and says how it went. `None` for a window, and for a picture that
    /// must be painted into the screen's texture first, which is then of the screen's size.
    pub(super) fn present_on_planes(
        &mut self,
        index: usize,
        draw: &Draw<'_>,
        see_through: bool,
    ) -> Option<Result<(), PaintError>> {
        let target = &self.targets[index];
        if !matches!(target.onto, Onto::Planes(_)) {
            return None;
        }
        let (id, w, h) = (target.id, target.config.width, target.config.height);
        let has_keys =
            (0..self.targets.len()).any(|key| key != index && self.window_fill(self.targets[key].id) == Some(index));
        // Whether a slide kept over a video went onto the planes with the video on its own.
        let mut laid = false;
        let shown = if see_through {
            Err("the screen is see-through")
        } else if has_keys {
            Err("another screen shows its key")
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
                    let pixels = self.painter.paint_pixels(scene, w, h);
                    self.held.since(Part::Paint, For::Window(id), painting);
                    self.say_left_to_gpu();
                    match pixels {
                        Some(pixels) => Ok(self.show_pixels(index, &pixels)),
                        None if self.painter.paints_on_processor() => Err("the processor's painter left it to the GPU"),
                        None => Err("slides are painted on the GPU on this computer"),
                    }
                }
                (Draw::Blend(from, to, weights), _) => self.blend_on_planes(index, from, to, *weights),
                (Draw::Over(from, to, weights, under), _) => self.over_on_planes(index, from, to, *weights, under),
                (Draw::Leave(from, to, weights), _) => self.leave_on_planes(index, from, to, *weights),
            }
        };
        let target = &mut self.targets[index];
        if let Onto::Planes(planes) = &mut target.onto {
            // (A fade in which the video goes ends with the new picture whole.)
            let leaving = matches!(draw, Draw::Leave(_, _, weights) if weights.to < 1.0);
            let on_plane = shown.is_ok() && (laid || leaving || matches!(draw, Draw::Over(..)));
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
        }
        match shown {
            Ok(shown) => {
                // The display would not take it: tried again as a picture the GPU was too slow
                // with is, and said as one.
                if let Onto::Planes(planes) = &mut self.targets[index].onto {
                    planes.direct = true;
                }
                let shown = shown.map_err(|e| match e.raw_os_error() {
                    Some(16) => PaintError::NotNow(format!("the display is still taking the picture before ({e})")),
                    _ => PaintError::Failed(format!("the display did not take the picture ({e})")),
                });
                self.round.note(&shown);
                Some(shown)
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
        let (id, w, h) = (target.id, target.config.width, target.config.height);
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
        let (id, w, h) = (target.id, target.config.width, target.config.height);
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
            && self.steady_allowed(target.id, frame)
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
        let (id, w, h) = (target.id, target.config.width, target.config.height);
        let dissolves = self.fading.is_some_and(|(_, look)| look.kind == sp_model::TransitionKind::Dissolve);
        let shown_whole = matches!(&target.onto, Onto::Planes(planes) if !planes.video_on_plane);
        if !dissolves || !shown_whole || !self.painter.paints_on_processor() || !self.keeps_video_on_plane(index, frame)
        {
            return None;
        }
        let from = target.fade.as_ref()?.from.clone();
        let to = self.split_side(For::Window(id), id, frame, w, h)?;
        to.under.media_alone()?;
        let from =
            self.cache_with(For::Window(id), |painter, device, queue| painter.cache_whole(device, queue, &from, w, h))?;
        Some(OverVideo { from, to })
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
        let (id, w, h) = (target.id, target.config.width, target.config.height);
        let made =
            self.cache_with(For::Window(id), |painter, device, queue| painter.cache_whole(device, queue, to, w, h));
        match (made, kept) {
            (Some(to), Some(kept)) if self.painter.side_pixels(&to).is_some() => (None, Some((kept.side, to))),
            (_, kept) => (kept, None),
        }
    }

    /// Whether a fade that starts now on a screen, from the slide `kept` over the video, is one
    /// in which the video goes from its plane (`video_leaves_plane`, which says when not).
    pub(super) fn video_leaves(&self, index: usize, frame: &Frame, kept: Option<&Steady>) -> bool {
        let target = &self.targets[index];
        let (id, w, h) = (target.id, target.config.width, target.config.height);
        let on_plane = matches!(&target.onto, Onto::Planes(planes)
            if planes.video_on_plane && !planes.video_refused.holds(playing(&self.frame)) && planes.screen.shows_video());
        let from_here = kept
            .is_some_and(|kept| kept.id == id && kept.size == (w, h) && self.painter.over_pixels(&kept.side).is_some());
        let still = frame.ndi_media.is_none()
            && frame.slide_video.is_empty()
            && frame.ndi.is_empty()
            && !self.announcement.as_ref().is_some_and(|shown| shown.video.is_some())
            && self.video_picture.is_none();
        on_plane
            && from_here
            && still
            && self.fade_cache
            && !self.round.slow
            && self.see_through(id).is_none()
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
            let (id, w, h) = (target.id, target.config.width, target.config.height);
            // (The colours most videos are in stand for the video's, which nobody knows yet.)
            let takes = matches!(&target.onto, Onto::Planes(planes)
                if planes.screen.takes_video(sp_kms::Encoding::Bt709, false));
            let has_keys = (0..self.targets.len())
                .any(|key| key != index && self.window_fill(self.targets[key].id) == Some(index));
            if !takes || has_keys || self.is_stage(id) || self.key_of(id).is_some() || self.see_through(id).is_some() {
                continue;
            }
            let under = self.show_with(id, frame, |_, layers, theme| sp_render::under_of(layers, theme, w, h));
            filling |= under.alone_under(sp_model::ImageFit::Fill);
            fitted |= under.alone_under(sp_model::ImageFit::Fit);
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

    /// True when the video's next picture need go into no texture: every screen is on planes
    /// and showed the last one from the display's memory, and nothing else draws it.
    pub(super) fn video_stays_on_planes(&self) -> bool {
        let on_plane = |target: &Target| matches!(&target.onto, Onto::Planes(planes) if planes.video_on_plane);
        !self.targets.is_empty() && self.targets.iter().all(on_plane) && self.ndi.is_empty() && self.decklink.is_empty()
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
            matches!(&target.onto, Onto::Planes(_)) && self.steady_allowed_with_video(target.id, &self.frame)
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
        if !std::mem::take(&mut self.video_room.stale) {
            return;
        }
        let Some(frames) = self.frame.video.clone() else { return };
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
        let fit = match fit {
            sp_model::ImageFit::Fill => sp_kms::plan::Fit::Fill,
            sp_model::ImageFit::Fit => sp_kms::plan::Fit::Fit,
            sp_model::ImageFit::Stretch => sp_kms::plan::Fit::Stretch,
        };
        // The slide's place on the screen, on whole pixels.
        let (x, y, wide, tall) = sp_render::fit_rect(target.config.width, target.config.height);
        let area = [x, y, wide, tall].map(|side| side.round().max(0.0) as u32);
        let placed = sp_kms::plan::place(size, fit, area).ok_or("the video's picture has no size")?;
        let frames = self.frame.video.as_ref();
        let (feed, due) = (frames.and_then(sp_video::Frames::feed), frames.and_then(sp_video::Frames::lent_due));
        let live = frames.is_some_and(sp_video::Frames::is_live);
        Ok(sp_kms::Video { buffer, shown, size, placed, encoding, full_range: colours.full_range, feed, due, live })
    }

    /// The slide kept over the playing video (`steady_scene`) on the upper plane, and the
    /// video's newest picture on the lower; why not, when the planes can't show it.
    fn laid_on_planes(&mut self, index: usize) -> Result<std::io::Result<()>, &'static str> {
        let target = &self.targets[index];
        let (id, size) = (target.id, (target.config.width, target.config.height));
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
            let smoothed = planes.reached.add(after);
            sp_video::set_shown_after(reached.live, Duration::from_secs_f64(smoothed.max(0.0)));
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
    ) -> Result<std::io::Result<()>, &'static str> {
        let target = &self.targets[index];
        let (id, size) = (target.id, (target.config.width, target.config.height));
        let video = self.video_for_plane(index, under)?;
        let from_pixels = self.painter.over_pixels(from).or_else(|| self.painter.side_pixels(from));
        let (Some(from_pixels), Some(to_pixels)) = (from_pixels, self.painter.over_pixels(to)) else {
            return Err("the two slides over the video are kept on the GPU");
        };
        if from.size() != size || to.size() != size {
            return Err("the two slides over the video are not the display's size");
        }
        let Some((mix, video_alpha)) = sp_kms::plan::over_video(weights.from, weights.to, weights.plus) else {
            return Err("this kind of fade is not a mix of its two slides");
        };
        let alpha = live_alpha(self.frame.video.as_ref());
        let video_alpha = (u32::from(video_alpha) * u32::from(alpha) / u32::from(sp_kms::plan::SOLID)) as u16;
        let Onto::Planes(planes) = &mut self.targets[index].onto else { return Err("it is a window") };
        let showing = Instant::now();
        let (from_held, to_held) = (from_pixels.held(), to_pixels.held());
        let to_plane = sp_kms::Pixels { bytes: to_pixels.bytes(), held: &to_held };
        let ended = weights == sp_render::Weights { from: 0.0, to: 1.0, plus: [0.0; 3] };
        let shown = if ended {
            // The slide it goes to, whole: kept in its buffer for every picture of the video
            // from now on.
            planes.screen.show_over_faded(video, to_plane, alpha)
        } else {
            let from_plane = sp_kms::Pixels { bytes: from_pixels.bytes(), held: &from_held };
            planes.screen.mix_over(video, from_plane, to_plane, mix, video_alpha)
        };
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
        let (id, w, h) = (target.id, target.config.width, target.config.height);
        let (Some(from_pixels), Some(to_pixels)) = (self.painter.over_pixels(from), self.painter.side_pixels(to))
        else {
            return Err("the fade's two pictures are kept on the GPU");
        };
        if from.size() != (w, h) || to.size() != (w, h) {
            return Err("the fade's two pictures are not the display's size");
        }
        let Some((mix, video_alpha)) = sp_kms::plan::over_video(weights.from, weights.to, weights.plus) else {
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
        let screen = (target.config.width, target.config.height);
        let room = &mut self.video_room;
        let slide_now = Arc::as_ptr(&slide.held()).cast::<()>() as usize;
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
        self.live_preview.set_pixels(Some((pixels, w, h)));
        self.previewed_at = Instant::now();
        self.preview_state.painted();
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
        self.live_preview.set_pixels(Some((pixels.clone(), w, h)));
        self.previewed_at = Instant::now();
        self.preview_state.painted();
        let front = self.live_preview.newest().0;
        self.live_preview.painted(front, false, false);
    }
}

/// `show_in_window` for a screen on planes: the painted picture (made solid first when `solid`
/// asks, as a window's is) is read back from the GPU and shown whole on one plane. False, and
/// said in the log, when it could not be.
pub(super) fn show_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &mut Target,
    picture: &wgpu::TextureView,
    solid: Option<Solid>,
    held: &mut Held,
) -> bool {
    let Onto::Planes(planes) = &mut target.onto else { return false };
    let reading = Instant::now();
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
                pass.draw(device, &mut encoder, picture, &into.create_view(&wgpu::TextureViewDescriptor::default()));
                queue.submit([encoder.finish()]);
            }
            into.clone()
        }
        None => picture.texture().clone(),
    };
    let read = sp_render::read_pixels(device, queue, &texture);
    let showing = held.since(Part::Blit, For::Window(target.id), reading);
    let shown = read.and_then(|read| {
        let read = Arc::new(read);
        let kept: Arc<dyn Any + Send + Sync> = read.clone();
        planes.screen.show(sp_kms::Pixels { bytes: &read, held: &kept }).map_err(|e| e.to_string())
    });
    held.since(Part::Present, For::Window(target.id), showing);
    if let Err(e) = &shown {
        let message = format!("\"{}\": the display did not take a picture read back from the GPU: {e}", target.name);
        if target.trouble.is_news(&message) {
            crate::applog::problem("output", &message);
        }
    }
    shown.is_ok()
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
    /// The slide the preview was last made with, by its pixels' place.
    previewed: usize,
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
        let sp_video::Lending::Planes(planes) = lending else {
            (self.room, self.stale) = (None, false);
            self.hold(None);
            return None;
        };
        // (The display shows a room's picture as NV12 only: planes in another layout are painted.)
        let nv12 = matches!(planes.chroma, sp_video::Chroma::Interleaved(_));
        self.room = planes.room.filter(|_| nv12).map(|room| (room, (planes.width, planes.height), planes.colours));
        self.hold(self.room.map(|(room, ..)| room));
        self.stale = false;
        self.room?;
        if let Some(size) = small.filter(|_| self.small_at.is_none_or(|at| at.elapsed() >= STILL_EVERY)) {
            self.small.resize(size.0 as usize * size.1 as usize * 4, 0);
            sample_small(planes, size, &mut self.small);
            (self.small_size, self.small_at, self.small_new) = (size, Some(Instant::now()), true);
        }
        let kept = texture
            .filter(|kept| stays && kept.fits(planes.width, planes.height, sp_render::PixelOrder::Rgba))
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
        assert_eq!(reached.add(0.040), 0.040);
        // The first pictures: the lower median of those so far.
        assert_eq!(reached.add(0.072), 0.040);
        assert_eq!(reached.said(start + Duration::from_millis(500), "Screen 1", true), None);
        let words = reached.said(start + Duration::from_secs(1), "Screen 1", true).expect("a second gone");
        assert!(words.contains("2 pictures reached the display 56.0 ms after their sender stamped them"), "{words}");
        assert!(words.contains("least 40.0, most 72.0; smoothed 40.0"), "{words}");
        assert_eq!(reached.said(start + Duration::from_secs(3), "Screen 1", true), None, "none since");
    }

    #[test]
    fn a_picture_held_on_its_way_hardly_moves_when_pictures_reach_the_display() {
        // A video's start: its first picture waited 458 ms for the screens' thread, the rest
        // reached the display 16 ms after they were put out.
        let mut reached = Reached::default();
        assert_eq!(reached.add(0.458), 0.458);
        let mut smoothed = 0.0;
        for _ in 0..REACHED_FIRST {
            smoothed = reached.add(0.016);
        }
        assert_eq!(smoothed, 0.016, "the start's picture is left out at once");
        // Later, another held one counts as 10 ms over at most; one sooner counts whole.
        let after = reached.add(0.300);
        assert!((after - (0.016 + 0.010 / 32.0)).abs() < 1e-12, "{after}");
        let sooner = reached.add(0.008);
        assert!(sooner < after && (sooner - (after + (0.008 - after) / 32.0)).abs() < 1e-12, "{sooner}");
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
