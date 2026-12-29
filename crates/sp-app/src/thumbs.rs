//! Small pictures of slides for the home window, drawn by the same renderer as the output.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use sp_model::{Slide, Theme, Uuid};
use sp_render::{Fonts, Layers, Painter, Picture, build_layers, target_texture, wgpu};

pub mod small;
mod turns;

use self::small::{Small, Try};
use self::turns::Turns;
pub use self::turns::Who;
use crate::Gpu;
use crate::thumb_scenes::{Answer, Asked, Made, Scenes};

/// Thumbnails are drawn at this size and scaled by the interface to whatever is displayed; the
/// window's own, larger where it draws at more pixels to the point (see [`Thumbs::set_scale`]).
/// Remote Control's are always this size.
pub const THUMB_W: u32 = 480;
pub const THUMB_H: u32 = 270;
const PREVIEW_W: u32 = 640;
const PREVIEW_H: u32 = 360;
/// New thumbnails drawn per frame at most, so a long song fills in without stalling the window.
const PER_FRAME: usize = 12;
/// No new thumbnail is begun in a frame once the ones drawn in it have taken this long, though
/// one always is. A new picture waits for the GPU before it is finished (its room is read back),
/// and with a GPU that is slower, or busy drawing large screens, each took 10 ms or more: twelve
/// at once, for a chapter of verses just looked up, held the window for well over a tenth of a
/// second. The rest come in the next frames.
const FRAME_BUDGET: Duration = Duration::from_millis(8);
/// Thumbnails kept at once. Each is about half a megabyte of GPU memory, so this is about
/// 80 MB; scrolling a long song drops the ones not looked at for longest. Larger thumbnails
/// are fewer, so they take about the same.
const MAX_CACHED: usize = 160;

/// A texture and what the interface knows it by. (The texture is kept for as long as that may show it.)
struct Shown {
    texture: wgpu::Texture,
    id: egui::TextureId,
}

/// A thumbnail that came.
struct Tile<Texture> {
    id: egui::TextureId,
    overflow: bool,
    _texture: Texture,
}

/// What a thumbnail is to show, beside what [`Thumbs::forget`] says has changed.
#[derive(Clone)]
struct TileLook {
    /// Its size in pixels: one of another size (the window draws at another scale now) is
    /// shown until it has been drawn again at the new one.
    size: (u32, u32),
    /// The picture of a live input's tile, which changes while its id stays the same.
    media: Option<Picture>,
}

impl PartialEq for TileLook {
    fn eq(&self, other: &TileLook) -> bool {
        self.size == other.size
            && match (&self.media, &other.media) {
                (None, None) => true,
                (Some(one), Some(another)) => one.same_as(another),
                _ => false,
            }
    }
}

struct Thumb<Texture> {
    /// The slide it is drawn from: its own key, or the slide a picture of it in a theme
    /// version is drawn from, so forgetting the slide forgets both.
    of: Uuid,
    small: Small<(), TileLook, Tile<Texture>>,
    /// The frame this thumbnail was last shown in.
    last_used: u64,
    /// The addresses of the web page boxes it shows (its slide's and its layout's), so it can be
    /// drawn again when one of those pages has its first picture.
    pages: Vec<String>,
    /// It has a box showing a timer, so it is drawn again when the timers change (see
    /// [`Thumbs::set_timers`]).
    timer: bool,
}

/// The preview's picture is wanted anew each time it is asked for: what it shows comes from all over the app.
type PreviewPicture<Texture> = Small<PreviewOf, (), Texture>;

/// What is known of each of the window's small pictures.
struct SlidePictures<Texture, Large> {
    cache: HashMap<Uuid, Thumb<Texture>>,
    preview: PreviewPicture<Large>,
    canvas: Small<CanvasOf, CanvasLook, Large>,
    /// A plain dark tile, shown for a media item whose picture is still being read.
    waiting: Small<(), (), Large>,
}

impl<Texture, Large> SlidePictures<Texture, Large> {
    fn new() -> Self {
        Self { cache: HashMap::new(), preview: Small::new(), canvas: Small::new(), waiting: Small::new() }
    }

    fn picture_read(&mut self, file: &str, now: Instant) -> (bool, bool, bool) {
        let mut waited = false;
        for thumb in self.cache.values_mut() {
            waited |= thumb.small.file_read(file, now);
        }
        (self.preview.file_read(file, now), self.canvas.file_read(file, now), waited)
    }

    fn pending(&self) -> bool {
        self.preview.owed()
            || self.preview.lacks_a_file()
            || self.canvas.owed()
            || self.canvas.lacks_a_file()
            || self.cache.values().any(|thumb| thumb.small.owed() || thumb.small.lacks_a_file())
    }

    /// Has the thumbnails `which` says drawn again. Each is shown as it was until then.
    fn outdated(&mut self, now: Instant, which: impl Fn(&Uuid, &Thumb<Texture>) -> bool) {
        for (key, thumb) in &mut self.cache {
            if which(key, thumb) {
                thumb.small.outdated(now);
            }
        }
    }
}

/// What the preview is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewOf {
    Audience,
    /// This stage screen, or the first.
    Stage(Option<Uuid>),
}

/// How what the preview shows has changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The new picture fades in, as the screens' do.
    Fades,
    AtOnce,
    /// By itself, as a clock on it does every second, or not at all: nothing is tried sooner for it.
    ByItself,
}

/// The slide being edited: its place, its own id, and the theme whose editor is open.
pub type CanvasOf = (sp_engine::SlideRef, Uuid, Option<usize>);

/// What the slide being edited shows: its words and boxes, and what is behind them. (Its theme changing is
/// said, [`Thumbs::canvas_changed`].)
#[derive(Clone)]
pub struct CanvasLook {
    pub slide: Slide,
    pub backdrop: crate::home::EditBackdrop,
    pub media: Option<Picture>,
}

impl PartialEq for CanvasLook {
    fn eq(&self, other: &CanvasLook) -> bool {
        self.backdrop == other.backdrop
            && match (&self.media, &other.media) {
                (None, None) => true,
                (Some(one), Some(another)) => one.same_as(another),
                _ => false,
            }
            && self.slide == other.slide
    }
}

/// What the window shows as its own preview: the picture, the one it fades in over, and since when.
#[derive(Clone, Copy)]
pub struct PreviewShown {
    pub now: Option<egui::TextureId>,
    pub before: Option<egui::TextureId>,
    pub changed: Instant,
}

/// A picture of the window's that waited for this long is said in the log, at most this often.
const LATE: Duration = Duration::from_secs(1);
const LATE_SAID_EVERY: Duration = Duration::from_secs(60);

/// So are graphics that let one wait this long and still haven't finished.
const STUCK: Duration = Duration::from_secs(15);

/// Testing aid: with SOFTPRESENTER_HOLD_WINDOW_PICTURES_UNTIL=<file> the graphics count as busy with the
/// window's own small pictures for as long as that file isn't there, and the renderer waits for them as
/// it does for real ones: for a test that the window waits for none of them. The log says what the window
/// shows of the slide being edited and as its own preview, each time that changes.
/// With SOFTPRESENTER_FAIL_WINDOW_PICTURES_UNTIL=<file> they fail at each of them instead.
struct HoldAid {
    until: std::path::PathBuf,
    fails: bool,
    held: Option<Box<dyn Send>>,
    said: String,
}

/// The kinds of picture the window's painter draws.
#[derive(Clone, Copy)]
enum Kind {
    WaitingTile,
    Canvas,
    Preview,
}

/// What came of [`Thumbs::draw_alone`].
pub enum Alone {
    Tried(Result<wgpu::Texture, sp_render::PaintError>),
    /// These files it shows are being read: nothing was painted, and no turn taken.
    Reading(HashSet<String>),
    NoRoom,
}

pub struct Thumbs {
    painter: Painter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// Pictures other than thumbnails that could not be drawn, by kind (see `note_drawn`): each
    /// said once while it lasts, not at every drawing.
    trouble: [crate::applog::Lasting; 3],
    /// The slides whose thumbnail could not be drawn and has been said so: a thumbnail is
    /// tried again every few seconds, and each slide's is said once, whatever the others do.
    thumbnails_said: std::collections::HashSet<Uuid>,
    /// How many pictures the painter had drawn when it was last looked at, and when to let it
    /// rest if it draws no more.
    painted: u64,
    rest_at: Option<Instant>,
    fonts: Fonts,
    /// What the thumbnails of slides draw, worked out on a thread of its own.
    scenes: Scenes,
    pictures: SlidePictures<wgpu::Texture, Shown>,
    /// The new thumbnails drawn in this frame, and the time they took.
    drawn_this_frame: usize,
    spent_this_frame: Duration,
    frame: u64,
    /// The preview's pictures that aren't there any more, which the next is painted into, the older first; the
    /// last is the one it may fade in over (`preview_fades`: it was shown until then). And when what the
    /// preview shows changed.
    preview_spare: Vec<Shown>,
    preview_fades: bool,
    preview_changed: Instant,
    /// What the next picture of the slide being edited is painted into: only while an editor is open.
    canvas_spare: Option<Shown>,
    /// Shown for a thumbnail that couldn't be drawn and has none from before: nothing.
    blank: Option<Shown>,
    /// The size thumbnails and the preview are drawn at now, and how many thumbnails are kept
    /// (see [`Thumbs::set_scale`]).
    thumb_size: (u32, u32),
    preview_size: (u32, u32),
    max_cached: usize,
    hold_aid: Option<HoldAid>,
    /// Who waits for a picture, the graphics being still at one before (see [`Thumbs::room_for`]).
    turns: Turns,
    /// The graphics were not found to have finished since they were asked for longer than a moment.
    busy: bool,
    /// When a late picture was last said in the log, and whether it says that they wait without end.
    late_said: Option<Instant>,
    waits_told: bool,
    /// The timers a thumbnail's boxes show the time of ([`crate::links::at_rest`]), and what
    /// that time was worked out from ([`crate::links::timers_said`]).
    timers: Vec<crate::timers::Timer>,
    timers_said: Option<u64>,
    /// For tests: the time, which they move, and the slides whose pictures fail.
    #[cfg(test)]
    clock: Option<Instant>,
    #[cfg(test)]
    failing: HashSet<Uuid>,
}

impl Thumbs {
    /// The time all that is decided here goes by.
    fn now(&self) -> Instant {
        #[cfg(test)]
        if let Some(now) = self.clock {
            return now;
        }
        Instant::now()
    }

    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Thumbs, String> {
        // The window's thread never waits for the graphics: they paint its pictures aside.
        let mut painter = Painter::new(device)?;
        painter.set_aside(true);
        let aid = |name, fails| {
            let until = crate::testing_aids::var_os(name)?.into();
            Some(HoldAid { until, fails, held: None, said: String::new() })
        };
        let hold_aid = aid("SOFTPRESENTER_HOLD_WINDOW_PICTURES_UNTIL", false)
            .or_else(|| aid("SOFTPRESENTER_FAIL_WINDOW_PICTURES_UNTIL", true));
        Ok(Thumbs {
            painter,
            device: device.clone(),
            queue: queue.clone(),
            trouble: Default::default(),
            thumbnails_said: std::collections::HashSet::new(),
            painted: 0,
            rest_at: None,
            fonts: Fonts::new(),
            scenes: Scenes::new(),
            pictures: SlidePictures::new(),
            drawn_this_frame: 0,
            spent_this_frame: Duration::ZERO,
            frame: 0,
            preview_spare: Vec::new(),
            preview_fades: false,
            preview_changed: Instant::now(),
            canvas_spare: None,
            blank: None,
            hold_aid,
            thumb_size: (THUMB_W, THUMB_H),
            preview_size: (PREVIEW_W, PREVIEW_H),
            max_cached: MAX_CACHED,
            turns: Turns::default(),
            busy: false,
            late_said: None,
            waits_told: false,
            timers: Vec::new(),
            timers_said: None,
            #[cfg(test)]
            clock: None,
            #[cfg(test)]
            failing: HashSet::new(),
        })
    }

    /// The timers, once a frame: a box showing one draws, in a thumbnail, the time it starts
    /// from, never its name (see [`crate::links::at_rest`]). When a timer is made, deleted or
    /// set to count another way, the thumbnails that show one are drawn again; as they run,
    /// nothing is.
    pub fn set_timers(&mut self, timers: &[crate::timers::Timer]) {
        let said = crate::links::timers_said(timers);
        if self.timers_said == Some(said) {
            return;
        }
        self.timers_said = Some(said);
        self.timers = timers.to_vec();
        self.scenes.all_changed();
        self.pictures.outdated(self.now(), |_, thumb| thumb.timer);
    }

    /// Draws the window's thumbnails and preview `scale` times their usual size (1 to 2: see
    /// `interface_size::picture_scale`), for a window that draws at more pixels to the point.
    /// The thumbnails already drawn are shown until each is drawn again at the new size, a few
    /// a frame, and as many fewer are kept as each is larger.
    pub fn set_scale(&mut self, scale: f32) {
        self.thumb_size = crate::interface_size::scaled((THUMB_W, THUMB_H), scale);
        self.preview_size = crate::interface_size::scaled((PREVIEW_W, PREVIEW_H), scale);
        self.max_cached = ((MAX_CACHED as f32 / (scale * scale)).round() as usize).max(PER_FRAME * 4);
    }

    /// When the window is to be drawn again for the thumbnails in sight that are still to come: at once, or
    /// once one that couldn't be drawn is tried again; nothing else asks for them, so that the window rests
    /// while the graphics do. (For those in the line it is asked to be drawn as
    /// their turn comes, [`Thumbs::call_next`].)
    pub fn drawn_again_in(&self, now: Instant) -> Option<Duration> {
        let tiles = self.pictures.cache.iter().filter(|(key, _)| !self.turns.waits(Who::Tile(**key)));
        let again = |due: bool, at: Option<Instant>| if due { Some(now) } else { at };
        tiles
            .filter_map(|(_, thumb)| again(thumb.small.due(now), thumb.small.tried_again_at()))
            .chain(self.pictures.waiting.tried_again_at().filter(|_| !self.turns.waits(Who::Tile(Uuid::nil()))))
            .min()
            .map(|at| self.once_rested(at, now).saturating_duration_since(now))
    }

    /// `at`, or once the graphics have rested ([`turns`]): nothing need be asked for before.
    fn once_rested(&self, at: Instant, now: Instant) -> Instant {
        self.turns.rests_until(now).map_or(at, |until| until.max(at))
    }

    /// Whether the graphics are left alone for a while, having failed at one picture after another.
    pub fn rests(&self, now: Instant) -> bool {
        self.turns.rests_until(now).is_some()
    }

    /// The bytes of GPU memory the painter keeps ready between pictures.
    pub fn spare_bytes(&self) -> u64 {
        self.painter.spare_bytes()
    }

    /// Call once at the start of each frame.
    pub fn begin_frame(&mut self) {
        self.drawn_this_frame = 0;
        self.spent_this_frame = Duration::ZERO;
        self.frame += 1;
        self.turns.frame_begins(self.frame);
        self.scenes.begin_frame();
        // Wanted are those the frame asks for. (One without a picture is only a note that it is.)
        let frame = self.frame;
        self.pictures.cache.retain(|_, thumb| {
            thumb.small.unwanted();
            thumb.small.show().is_some() || thumb.last_used + 2 >= frame
        });
        self.pictures.waiting.unwanted();
    }

    /// See [`HoldAid`].
    fn tick_hold_aid(&mut self) {
        let Some(mut aid) = self.hold_aid.take() else { return };
        if aid.until.exists() {
            if aid.held.take().is_some() && aid.fails {
                self.painter.drop_pictures(0);
            }
        } else if aid.held.is_none() {
            aid.held = Some(if aid.fails {
                self.painter.drop_pictures(u32::MAX);
                Box::new(())
            } else {
                Box::new(self.painter.pretend_unfinished(2, 1))
            });
        }
        let shown = |there: bool| if there { "shown" } else { "nothing yet" };
        let canvas = self.pictures.canvas.who().filter(|_| self.pictures.canvas.is_wanted()).map_or_else(
            || "closed".to_owned(),
            |(at, ..)| format!("{}.{}: {}", at.presentation, at.slide, shown(self.canvas_shown().is_some())),
        );
        let covered = if self.preview_is_covered() { ", covered" } else { "" };
        let preview = shown(self.preview_shown().now.is_some());
        let said = format!("Testing aid: the editor {canvas}; the own preview {preview}{covered}");
        if said != aid.said {
            crate::applog::event("window", &said);
            aid.said = said;
        }
        self.hold_aid = Some(aid);
    }

    /// Whether `who` may paint its picture now, with the window waiting for nothing: it is its turn, and the
    /// graphics have finished the one before, or do within what is left of the frame's [`FRAME_BUDGET`].
    /// Where they draw in software one can take them seconds, and waiting for it stood the whole window
    /// still. Who may not has a place in the line from now on ([`turns`]), and asks again when its turn is
    /// called ([`Thumbs::call_next`]). (Always, where the graphics work pictures out by themselves:
    /// `Painter::set_aside`.)
    pub fn room_for(&mut self, who: Who, at: Try) -> bool {
        let may = self.may_be_drawn(who, at);
        if may && let Some(since) = self.turns.took(who) {
            self.waits_told = false;
            self.say_late(self.now(), since);
        }
        may
    }

    /// As [`Thumbs::room_for`], but the turn is only taken by what is then painted ([`Thumbs::draw_alone`]).
    pub fn may_be_drawn(&mut self, who: Who, at: Try) -> bool {
        self.tick_hold_aid();
        let may = !self.rests(self.now()) && self.turns.is_next(who) && self.room_soon();
        if !may {
            self.turns.wait(who, at, self.frame, self.now());
        }
        may
    }

    /// `who` wants no picture any more.
    pub fn leave(&mut self, who: Who) {
        self.turns.leave(who);
    }

    /// Whether the graphics have finished the picture before, or do in a moment: quick ones have, and that
    /// goes on this frame's time for new pictures. Those found slow aren't waited for again until they have.
    fn room_soon(&mut self) -> bool {
        let asked = Instant::now();
        let mut room = self.room();
        while !room && !self.busy && self.spent_this_frame + asked.elapsed() < FRAME_BUDGET {
            std::thread::sleep(Duration::from_micros(250));
            room = self.room();
        }
        self.spent_this_frame += asked.elapsed();
        self.busy = !room;
        room
    }

    /// (A lost device paints nothing, and is not to be asked: what is left out then is drawn by the next.)
    fn room(&self) -> bool {
        sp_render::unless_lost(|| self.painter.room_aside(&self.device)).unwrap_or(true)
    }

    /// Whether anybody waits for a picture.
    pub fn behind(&self) -> bool {
        !self.turns.is_empty()
    }

    /// When to look again whether there is room for those who wait.
    pub fn look_again(&self, now: Instant) -> Instant {
        /// How often the graphics are asked how far they have got.
        const LOOK_AGAIN: Duration = Duration::from_millis(20);
        self.turns.rests_until(now).unwrap_or(now + LOOK_AGAIN)
    }

    /// Says once whose turn it is, when somebody waits and there is room, and before that who was passed over
    /// and is to ask again. Only asks, never waits.
    pub fn call_next(&mut self, now: Instant) -> [Option<Who>; 2] {
        self.tick_hold_aid();
        if !self.behind() || self.rests(now) {
            return [None; 2];
        }
        self.busy = !self.room();
        if !self.busy {
            return self.turns.call(now);
        }
        if !self.waits_told && self.turns.longest(now) >= STUCK {
            self.waits_told = true;
            crate::applog::problem("window", "The window's small pictures wait: the graphics are still at one of them");
        }
        [None; 2]
    }

    /// Says in the log that a picture comes late: now and then, as where one does the next does too.
    fn say_late(&mut self, now: Instant, since: Instant) {
        let late = now.saturating_duration_since(since);
        if late >= LATE && self.late_said.is_none_or(|at| now.saturating_duration_since(at) >= LATE_SAID_EVERY) {
            self.late_said = Some(now);
            let ms = late.as_millis();
            crate::applog::event(
                "window",
                &format!(
                    "One of the window's small pictures comes {ms} ms late: the graphics were busy. It waited for none"
                ),
            );
        }
    }

    /// Paints on the window's thread, which the log names if it takes long. `of`: whose picture it is, the
    /// slide's where it is a slide's ([`Turns::tried`]).
    fn paint(
        &mut self,
        gpu: &Gpu,
        of: Uuid,
        scene: &sp_render::vello::Scene,
        view: &wgpu::TextureView,
        (w, h): (u32, u32),
    ) -> Result<(), sp_render::PaintError> {
        let _stall = crate::stall::inside(crate::stall::Doing::Painting);
        #[cfg(test)]
        if !self.failing.is_empty() {
            self.painter.drop_pictures(self.failing.contains(&of).into());
        }
        let went = self.painter.paint(&gpu.device, &gpu.queue, scene, view, w, h);
        // (One with nothing on it is made without the renderer, whatever keeps that from drawing.)
        if !sp_render::shows_nothing(scene, false) {
            self.turns.tried(of, &went, self.now());
        }
        went
    }

    /// Call whenever the app is about to wait. A second after the last thumbnail, preview or
    /// canvas was drawn, GPU memory that a heavy slide made the painter take is given back
    /// (ordinary slides take none worth giving back). Returns when to call again, if that is
    /// still to come: the settling, or, since giving memory back never waits for the GPU, a
    /// moment later while the GPU still holds some of it.
    pub fn rest_when_settled(&mut self, now: Instant) -> Option<Instant> {
        const SETTLED_AFTER: Duration = Duration::from_secs(1);
        const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);
        if self.painter.paints() != self.painted {
            self.painted = self.painter.paints();
            self.rest_at = Some(now + SETTLED_AFTER);
        }
        if self.rest_at.is_some_and(|at| at <= now) {
            let rested = self.painter.rest(&self.device, &self.queue);
            self.rest_at = (!rested).then_some(now + LOOK_AGAIN_AFTER);
        }
        self.rest_at
    }

    /// Notes whether a picture of one kind was drawn, and says that it could not be, once for as
    /// long as the same thing goes wrong with that kind.
    fn note_drawn(&mut self, kind: Kind, drawn: &Result<(), sp_render::PaintError>) {
        let trouble = &mut self.trouble[kind as usize];
        match drawn {
            Ok(()) => drop(trouble.over()),
            Err(error) => {
                let what = match kind {
                    Kind::WaitingTile => "a waiting tile",
                    Kind::Canvas => "the slide being edited",
                    Kind::Preview => "the preview",
                };
                let message = format!("Could not draw {what}: {error}");
                if trouble.is_news(&message) {
                    crate::applog::problem("window", &message);
                }
            }
        }
    }

    /// The thumbnail for a slide and whether its text overflows. `None` means it will be
    /// ready on a later frame.
    pub fn get(
        &mut self,
        gpu: &Gpu,
        egui_renderer: &mut egui_wgpu::Renderer,
        slide: &Slide,
        media: Option<(&Picture, sp_model::ImageFit)>,
        theme: &Theme,
    ) -> Option<(egui::TextureId, bool)> {
        self.get_layers(
            gpu,
            egui_renderer,
            (slide.id, slide.id),
            &Layers {
                media_fit: media.map_or(sp_model::ImageFit::Fill, |(_, fit)| fit),
                media: media.map(|(picture, _)| picture),
                slide: Some(slide),
                overlay: None,
                time: 0.0,
                backdrop: None,
                backdrop_picture: None,
                mask: [0.0; 4],
                ndi_media: None,
                announcement: None,
                waiting: None,
                placement: sp_render::Placement::default(),
            },
            theme,
            false,
        )
    }

    /// The thumbnail of a slide as a theme version draws it (`shown`, kept under its own id), made
    /// from the slide whose id is `of`: forgetting that slide forgets this too. `None` means it
    /// will be ready on a later frame.
    pub fn get_as(
        &mut self,
        gpu: &Gpu,
        egui_renderer: &mut egui_wgpu::Renderer,
        shown: &Slide,
        of: Uuid,
        media: Option<(&Picture, sp_model::ImageFit)>,
        theme: &Theme,
    ) -> Option<(egui::TextureId, bool)> {
        self.get_layers(
            gpu,
            egui_renderer,
            (shown.id, of),
            &Layers {
                media_fit: media.map_or(sp_model::ImageFit::Fill, |(_, fit)| fit),
                media: media.map(|(picture, _)| picture),
                slide: Some(shown),
                overlay: None,
                time: 0.0,
                backdrop: None,
                backdrop_picture: None,
                mask: [0.0; 4],
                ndi_media: None,
                announcement: None,
                waiting: None,
                placement: sp_render::Placement::default(),
            },
            theme,
            false,
        )
    }

    /// The thumbnail of a slide as this version of the theme draws it: made only when it isn't kept, and the
    /// usual one where the theme has no template of the version for the slide.
    pub fn in_version(
        &mut self,
        gpu: &Gpu,
        egui_renderer: &mut egui_wgpu::Renderer,
        (slide, version): (&Slide, Uuid),
        media: Option<(&Picture, sp_model::ImageFit)>,
        theme: &Theme,
    ) -> Option<(egui::TextureId, bool)> {
        let key = Uuid::from_u128(slide.id.as_u128() ^ version.as_u128());
        if let Some(kept) = self.kept(gpu, egui_renderer, key) {
            return Some(kept);
        }
        match theme.slide_in_version(slide, version) {
            Some(mut shown) => {
                shown.id = key;
                self.get_as(gpu, egui_renderer, &shown, slide.id, media, theme)
            }
            None => self.get(gpu, egui_renderer, slide, media, theme),
        }
    }

    /// The thumbnail of a media item with no picture now: its last, or a plain dark tile.
    pub fn last_of(
        &mut self,
        gpu: &Gpu,
        egui_renderer: &mut egui_wgpu::Renderer,
        item: Uuid,
    ) -> Option<(egui::TextureId, bool)> {
        self.kept(gpu, egui_renderer, item).or_else(|| self.waiting(gpu, egui_renderer).map(|texture| (texture, false)))
    }

    /// The thumbnail kept under `key`, when there is one to show, without drawing anything. When there is none it
    /// isn't wanted either: another is shown in its place, and nothing would ever come under this key.
    fn kept(
        &mut self,
        gpu: &Gpu,
        egui_renderer: &mut egui_wgpu::Renderer,
        key: Uuid,
    ) -> Option<(egui::TextureId, bool)> {
        let (now, size) = (self.now(), self.thumb_size);
        let thumb = self.pictures.cache.get_mut(&key)?;
        let look = thumb.small.look().filter(|look| look.size == size)?.clone();
        if thumb.small.would_be_due(now) {
            return None;
        }
        thumb.small.want((), look, now);
        thumb.last_used = self.frame;
        self.tile_shown(gpu, egui_renderer, key)
    }

    /// The thumbnail there is to show under `key`: one that was tried and never came is blank, so that the
    /// window doesn't ask to be drawn again on every frame.
    fn tile_shown(
        &mut self,
        gpu: &Gpu,
        egui_renderer: &mut egui_wgpu::Renderer,
        key: Uuid,
    ) -> Option<(egui::TextureId, bool)> {
        let small = &self.pictures.cache.get(&key)?.small;
        if let Some(tile) = small.show() {
            return Some((tile.id, tile.overflow));
        }
        small.why()?;
        let blank = self.blank.get_or_insert_with(|| new_picture(gpu, egui_renderer, (16, 9)));
        Some((blank.id, false))
    }

    /// The thumbnail for a picture in the media bin, or for an NDI item the newest picture of its
    /// source (`live`: it changes under the same id). `None` means it will be ready on a later
    /// frame.
    pub fn get_media(
        &mut self,
        gpu: &Gpu,
        egui_renderer: &mut egui_wgpu::Renderer,
        id: Uuid,
        picture: &Picture,
        live: bool,
        theme: &Theme,
    ) -> Option<egui::TextureId> {
        self.get_layers(
            gpu,
            egui_renderer,
            (id, id),
            &Layers {
                media_fit: sp_model::ImageFit::Fill,
                media: Some(picture),
                slide: None,
                overlay: None,
                time: 0.0,
                backdrop: None,
                backdrop_picture: None,
                mask: [0.0; 4],
                ndi_media: None,
                announcement: None,
                waiting: None,
                placement: sp_render::Placement::default(),
            },
            theme,
            live,
        )
        .map(|(id, _)| id)
    }

    /// A plain dark tile for a media item whose picture is still being read: drawn once, and
    /// shared by every item waiting. It is not kept under the item, so the item's own thumbnail
    /// is drawn as soon as its picture is there.
    pub fn waiting(&mut self, gpu: &Gpu, egui_renderer: &mut egui_wgpu::Renderer) -> Option<egui::TextureId> {
        const SIZE: (u32, u32) = (16, 9);
        let now = self.now();
        self.pictures.waiting.want((), (), now);
        if let Some(shown) = self.pictures.waiting.show() {
            return Some(shown.id);
        }
        let at = self.pictures.waiting.next_try();
        if !self.pictures.waiting.due(now) || !self.room_for(Who::Tile(Uuid::nil()), at) {
            return None;
        }
        let shown = new_picture(gpu, egui_renderer, SIZE);
        let drawn = self.paint(gpu, Uuid::nil(), &sp_render::vello::Scene::new(), &shown.view(), SIZE);
        self.note_drawn(Kind::WaitingTile, &drawn);
        match drawn {
            Ok(()) => drop(self.pictures.waiting.came(shown, HashSet::new(), false)),
            Err(why) => {
                egui_renderer.free_texture(&shown.id);
                self.pictures.waiting.not_come(&why, now);
            }
        }
        self.pictures.waiting.show().map(|shown| shown.id)
    }

    /// Has one thumbnail drawn again, for when a slide's words change, with the pictures of it
    /// in theme versions. Each is shown as it was until then.
    pub fn forget(&mut self, key: Uuid) {
        self.scenes.changed(key);
        self.pictures.outdated(self.now(), |have, thumb| *have == key || thumb.of == key);
    }

    /// Has the thumbnails of a song's slides drawn again, for when its file's version takes its
    /// place. Another song's, open meanwhile, are left alone.
    pub fn song_changed(&mut self, slides: impl IntoIterator<Item = Uuid>) {
        for slide in slides {
            self.forget(slide);
        }
    }

    /// Has every thumbnail drawn again, for when a theme changes. Each is shown as it was until
    /// then: a box dragged in the Theme Editor comes here at every frame.
    pub fn forget_all(&mut self) {
        self.scenes.all_changed();
        self.pictures.outdated(self.now(), |_, _| true);
    }

    /// The thumbnail of `layers` kept under `key`, drawn when it isn't kept or is out of date.
    /// `live` says it is an NDI tile's, whose picture changes under the same key.
    #[allow(clippy::too_many_arguments)]
    fn get_layers(
        &mut self,
        gpu: &Gpu,
        egui_renderer: &mut egui_wgpu::Renderer,
        (key, of): (Uuid, Uuid),
        layers: &Layers,
        theme: &Theme,
        live: bool,
    ) -> Option<(egui::TextureId, bool)> {
        let now = self.now();
        let media = layers.media.filter(|_| live && layers.slide.is_none());
        let look = TileLook { size: self.thumb_size, media: media.cloned() };
        let frame = self.frame;
        let thumb = self.pictures.cache.entry(key).or_insert_with(|| Thumb {
            of,
            small: if live { Small::live() } else { Small::new() },
            last_used: frame,
            pages: Vec::new(),
            timer: false,
        });
        thumb.last_used = frame;
        thumb.small.want((), look, now);
        if !thumb.small.due(now) {
            return self.tile_shown(gpu, egui_renderer, key);
        }
        let at = thumb.small.next_try();
        // A turn is taken only where one is to be painted: its words are worked out, and there is time.
        let ready = layers.slide.is_none() || self.scenes.ready(key, self.thumb_size);
        let may_draw = ready
            && may_begin_another(self.drawn_this_frame, self.spent_this_frame)
            && self.room_for(Who::Tile(key), at);
        if !may_draw {
            self.turns.still_waits(Who::Tile(key), frame);
        }
        let (w, h) = self.thumb_size;
        let timer = layers.slide.is_some_and(crate::links::shows_a_timer);
        let made = match layers.slide {
            Some(slide) => {
                let asked = || Asked {
                    // A box showing a timer shows the time it starts from, not the words it keeps.
                    slide: crate::links::at_rest(slide, &self.timers).into_owned(),
                    media: layers.media.map(|picture| (picture.clone(), layers.media_fit)),
                    theme: theme.clone(),
                    size: (w, h),
                };
                self.scenes.get((key, of), (w, h), may_draw, || web_pages(Some(slide), theme), asked)
            }
            None if may_draw => Answer::Here,
            None => Answer::Later,
        };
        if matches!(made, Answer::Later) || !may_draw {
            return self.tile_shown(gpu, egui_renderer, key);
        }
        self.drawn_this_frame += 1;
        let drawing = Instant::now();
        let Made { built, pending: pending_pictures, took: laid_out, outdated } = match made {
            Answer::Ready(made) => *made,
            Answer::Here | Answer::Later => {
                let still = layers.slide.map(|slide| crate::links::at_rest(slide, &self.timers));
                let layers = &Layers { slide: still.as_deref(), ..*layers };
                let (built, pending) =
                    sp_render::with_async_pictures(|| build_layers(&mut self.fonts, layers, theme, w, h));
                Made { built, pending, took: drawing.elapsed(), outdated: false }
            }
        };
        let shown = new_picture(gpu, egui_renderer, (w, h));
        let painting = Instant::now();
        let drawn = self.paint(gpu, of, &built.scene, &shown.view(), (w, h));
        crate::gpu_finish::handed(&gpu.device, &gpu.queue, "a thumbnail");
        if let Some(words) = slow_thumbnail_words(laid_out, painting.elapsed()) {
            crate::applog::event("window", &words);
        }
        self.spent_this_frame += drawing.elapsed();
        match &drawn {
            Ok(()) => drop(self.thumbnails_said.remove(&key)),
            Err(error) => {
                // Not without end: slides come and go.
                if self.thumbnails_said.len() >= 1000 {
                    self.thumbnails_said.clear();
                }
                if self.thumbnails_said.insert(key) {
                    crate::applog::problem("window", &format!("Could not draw a thumbnail: {error}"));
                }
            }
        }
        let now = self.now();
        let thumb = self.pictures.cache.get_mut(&key)?;
        (thumb.pages, thumb.timer) = (web_pages(layers.slide, theme), timer);
        let gone = match drawn {
            Ok(()) => {
                let Shown { texture, id } = shown;
                let tile = Tile { id, overflow: built.overflow, _texture: texture };
                thumb.small.came(tile, pending_pictures, outdated).picture.map(|tile| tile.id)
            }
            // (The one before stays, if there is one.)
            Err(why) => {
                thumb.small.not_come(&why, now);
                Some(shown.id)
            }
        };
        if let Some(gone) = gone {
            egui_renderer.free_texture(&gone);
        }
        let ages: Vec<(Uuid, u64)> = self.pictures.cache.iter().map(|(id, thumb)| (*id, thumb.last_used)).collect();
        for old in to_evict(&ages, self.max_cached, self.frame) {
            self.let_go(egui_renderer, old);
        }
        self.tile_shown(gpu, egui_renderer, key)
    }

    fn let_go(&mut self, egui_renderer: &mut egui_wgpu::Renderer, key: Uuid) {
        if let Some(tile) = self.pictures.cache.remove(&key).and_then(|mut thumb| thumb.small.take()) {
            egui_renderer.free_texture(&tile.id);
        }
    }

    /// Draws a picture as a thumbnail is drawn, with the same painter and fonts, into a texture of
    /// its own that the window never shows and the cache never keeps: for a page or a Stream Deck (`who`),
    /// which read it back on a thread of their own; `of`: the slide's, or the face's own ([`Turns::tried`]).
    /// Ask [`Thumbs::may_be_drawn`] first.
    pub fn draw_alone(&mut self, gpu: &Gpu, (who, of, at): (Who, Uuid, Try), layers: &Layers, theme: &Theme) -> Alone {
        let (built, pending) =
            sp_render::with_async_pictures(|| build_layers(&mut self.fonts, layers, theme, THUMB_W, THUMB_H));
        if !pending.is_empty() {
            return Alone::Reading(pending);
        }
        if !self.room_for(who, at) {
            return Alone::NoRoom;
        }
        let texture = target_texture(&gpu.device, THUMB_W, THUMB_H);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let drawn = self.paint(gpu, of, &built.scene, &view, (THUMB_W, THUMB_H));
        crate::gpu_finish::handed(&gpu.device, &gpu.queue, "a thumbnail");
        Alone::Tried(drawn.map(|()| texture))
    }

    /// Has the thumbnails drawn without this picture drawn again. Returns whether the window's preview,
    /// canvas or any thumbnail was waiting for it.
    pub fn picture_read(&mut self, file: &str) -> (bool, bool, bool) {
        self.scenes.picture_read(file);
        self.pictures.picture_read(file, self.now())
    }

    /// Whether a capture still needs pictures for the preview, the canvas or the thumbnails.
    pub fn pictures_pending(&self) -> bool {
        self.pictures.pending()
    }

    /// Forgets the thumbnails that show a web page box whose address `shows` says yes to, so
    /// they are drawn again (with the page's picture in place of the placeholder).
    pub fn forget_showing(&mut self, shows: impl Fn(&str) -> bool) {
        self.scenes.page_changed(&shows);
        self.pictures.outdated(self.now(), |_, thumb| thumb.pages.iter().any(|url| shows(url)));
    }

    /// Forgets the thumbnails of slides that are no longer shown, for when another song is
    /// selected. `keep` says which ones to hold on to (the media bin's).
    pub fn clear_except(&mut self, egui_renderer: &mut egui_wgpu::Renderer, keep: impl Fn(&Uuid) -> bool) {
        self.scenes.clear_except(&keep);
        let gone: Vec<Uuid> = self.pictures.cache.keys().filter(|id| !keep(id)).copied().collect();
        for id in gone {
            self.let_go(egui_renderer, id);
        }
    }

    /// The Edit view's picture of the slide being edited is wanted, showing `look`: whether it is to be
    /// painted now ([`Thumbs::canvas`]). If not, it is there, or waits.
    pub fn wants_canvas(&mut self, of: CanvasOf, look: CanvasLook) -> bool {
        let now = self.now();
        self.pictures.canvas.want(of, look, now);
        if !self.pictures.canvas.due(now) {
            return false;
        }
        // (What is worked at goes behind nobody, though it failed: it has its turn with the other kinds.)
        let may = self.room_for(Who::Canvas, Try::Again);
        if !may {
            self.pictures.canvas.waits();
        }
        may
    }

    /// The slide being edited looks different, though its words and boxes are as they were.
    pub fn canvas_changed(&mut self) {
        self.pictures.canvas.outdated(self.now());
    }

    /// The picture of the slide being edited, once there is one of it.
    pub fn canvas_shown(&self) -> Option<egui::TextureId> {
        self.pictures.canvas.show().map(|shown| shown.id)
    }

    /// The editor is closed. The last picture is kept, for the same slide opened again. Whether it was open.
    pub fn close_canvas(&mut self, egui_renderer: &mut egui_wgpu::Renderer) -> bool {
        let open = self.pictures.canvas.is_wanted();
        self.pictures.canvas.unwanted();
        if let Some(gone) = self.canvas_spare.take() {
            egui_renderer.free_texture(&gone.id);
        }
        open
    }

    /// Redraws the Edit view's large picture of the slide being edited.
    /// `backdrop` is what shows where the slide is see-through or plain black (`None`: as on a
    /// screen), and `media` the picture on the media layer, when the backdrop is that.
    /// Only once [`Thumbs::wants_canvas`] has said so; `of`: [`canvas_is_of`].
    pub fn canvas(
        &mut self,
        gpu: &Gpu,
        egui_renderer: &mut egui_wgpu::Renderer,
        (slide, of): (&Slide, Uuid),
        theme: &Theme,
        (backdrop, media): (Option<sp_render::EditorBackdrop>, Option<(&Picture, sp_model::ImageFit)>),
    ) {
        // Large enough to stay sharp when the slide is zoomed in on a Retina screen.
        const W: u32 = 2560;
        const H: u32 = 1440;
        // Only here is an empty web page, NDI source or AirPlay box see-through.
        sp_render::shade_empty_boxes(true);
        let layers = Layers {
            media_fit: media.map_or(sp_model::ImageFit::Fill, |(_, fit)| fit),
            media: media.map(|(picture, _)| picture),
            slide: Some(slide),
            overlay: None,
            time: 0.0,
            backdrop: None,
            backdrop_picture: None,
            mask: [0.0; 4],
            ndi_media: None,
            announcement: None,
            waiting: None,
            placement: sp_render::Placement::default(),
        };
        // Only the editor's picture goes over a backdrop: the screens and the small pictures
        // are drawn as ever.
        let (built, pending) = sp_render::with_async_pictures(|| match backdrop {
            Some(backdrop) => sp_render::build_layers_for_editor(&mut self.fonts, &layers, theme, backdrop, W, H),
            None => build_layers(&mut self.fonts, &layers, theme, W, H),
        });
        sp_render::shade_empty_boxes(false);
        // Into the one not shown: the one there is stays as it is until this has come.
        let shown = self.canvas_spare.take().unwrap_or_else(|| new_picture(gpu, egui_renderer, (W, H)));
        let drawn = self.paint(gpu, of, &built.scene, &shown.view(), (W, H));
        crate::gpu_finish::handed(&gpu.device, &gpu.queue, "a thumbnail");
        self.note_drawn(Kind::Canvas, &drawn);
        self.canvas_spare = match drawn {
            Ok(()) => self.pictures.canvas.came(shown, pending, false).picture,
            Err(why) => {
                self.pictures.canvas.not_come(&why, self.now());
                Some(shown)
            }
        };
    }

    /// What the preview shows has changed, or it shows another screen. Whether it is to be painted now
    /// ([`Thumbs::preview`]). If not it is painted, as things are then, once [`Thumbs::preview_due`] says so or
    /// its turn is called.
    pub fn wants_preview(&mut self, of: PreviewOf, change: Change) -> bool {
        let now = self.now();
        self.preview_asked(of, change, now);
        if change == Change::Fades {
            self.pictures.preview.fade();
        }
        let may = self.pictures.preview.due(now) && self.room_for(Who::Preview, Try::Again);
        if !may {
            self.pictures.preview.waits();
        }
        may
    }

    fn preview_asked(&mut self, of: PreviewOf, change: Change, now: Instant) {
        self.pictures.preview.want(of, (), now);
        match change {
            Change::Fades | Change::AtOnce => self.pictures.preview.outdated(now),
            Change::ByItself => self.pictures.preview.ticked(now),
        }
    }

    /// What the preview shows has changed as [`Thumbs::wants_preview`] says, and the screens' own picture is
    /// shown in its place: nothing is painted that nobody sees, and the one there soon shows what was long ago.
    pub fn preview_covered(&mut self, of: PreviewOf, change: Change) {
        let now = self.now();
        self.preview_asked(of, change, now);
        self.pictures.preview.unwanted();
        self.preview_spare.extend(self.pictures.preview.take());
        self.preview_fades = false;
        self.turns.leave(Who::Preview);
        self.preview_changes(change == Change::Fades, now);
    }

    fn preview_changes(&mut self, fade: bool, now: Instant) {
        self.preview_changed = if fade { now } else { now.checked_sub(Duration::from_secs(60)).unwrap_or(now) };
    }

    /// Whether the preview is still to be painted, may be now, and isn't in the line for it: it was tried in
    /// vain a while ago (or the graphics were lost, and the line with them).
    pub fn preview_due(&self, now: Instant) -> bool {
        self.pictures.preview.due(now) && !self.rests(now) && !self.turns.waits(Who::Preview)
    }

    /// Whether the preview isn't being kept, the screens' own picture having been shown in its place.
    pub fn preview_is_covered(&self) -> bool {
        !self.pictures.preview.is_wanted()
    }

    /// What the preview was last asked for.
    pub fn preview_of(&self) -> Option<PreviewOf> {
        self.pictures.preview.who().copied()
    }

    /// When the preview or the slide being edited is tried again, having been tried in vain; and whether the
    /// window is to be drawn for the latter now.
    pub fn tried_again(&self, now: Instant) -> (Option<Instant>, bool) {
        let canvas = self.pictures.canvas.tried_again_at().filter(|_| !self.turns.waits(Who::Canvas));
        let canvas = canvas.map(|at| self.once_rested(at, now));
        let preview = self.pictures.preview.tried_again_at().filter(|_| !self.turns.waits(Who::Preview));
        let preview = preview.map(|at| self.once_rested(at, now));
        ([preview, canvas].into_iter().flatten().filter(|at| *at > now).min(), canvas.is_some_and(|at| at <= now))
    }

    /// The window's own preview, as it is to be shown.
    pub fn preview_shown(&self) -> PreviewShown {
        let now = self.pictures.preview.show().map(|shown| shown.id);
        let before = self.preview_spare.last().filter(|_| now.is_some() && self.preview_fades);
        PreviewShown { now, before: before.map(|shown| shown.id), changed: self.preview_changed }
    }

    /// The first preview, of nothing.
    pub fn first_preview(&mut self, gpu: &Gpu, egui_renderer: &mut egui_wgpu::Renderer, theme: &Theme) {
        self.preview_asked(PreviewOf::Audience, Change::AtOnce, self.now());
        self.preview(gpu, egui_renderer, &Layers::default(), theme, None);
    }

    /// Draws the audience screen's picture for the preview. The picture that was there before is
    /// kept, so the new one can fade in over it.
    /// If a stage layout shows an audience screen, that screen's layers are drawn first and
    /// shown in its place.
    /// Only once [`Thumbs::wants_preview`] has said so.
    pub fn preview(
        &mut self,
        gpu: &Gpu,
        egui_renderer: &mut egui_wgpu::Renderer,
        layers: &Layers,
        theme: &Theme,
        screen: Option<(sp_model::Uuid, &Layers, &Theme)>,
    ) {
        let (w, h) = self.preview_size;
        let (built, pending) = build_preview(&mut self.fonts, layers, theme, screen, (w, h));
        // Drawn into the picture that is not in front, and then brought there. One of the
        // size before (the window draws at another scale now) is made again at the new size;
        // it is the one not shown, so letting it go hides nothing.
        for gone in self.preview_spare.extract_if(.., |spare| (spare.texture.width(), spare.texture.height()) != (w, h))
        {
            egui_renderer.free_texture(&gone.id);
        }
        let back = (!self.preview_spare.is_empty()).then(|| self.preview_spare.remove(0));
        self.preview_fades &= back.is_some();
        let shown = back.unwrap_or_else(|| new_picture(gpu, egui_renderer, (w, h)));
        // (A stage's is of a slide made anew each time.)
        let audience = self.preview_of() == Some(PreviewOf::Audience);
        let of = layers.slide.filter(|_| audience).map_or(Uuid::nil(), |slide| slide.id);
        let drawn = self.paint(gpu, of, &built.scene, &shown.view(), (w, h));
        crate::gpu_finish::handed(&gpu.device, &gpu.queue, "a thumbnail");
        self.note_drawn(Kind::Preview, &drawn);
        let now = self.now();
        match drawn {
            Ok(()) => {
                let before = self.pictures.preview.came(shown, pending, false);
                self.preview_fades = before.shown && before.picture.is_some();
                self.preview_spare.extend(before.picture);
                // (Over nothing it would come up out of black, which no screen does.)
                self.preview_changes(before.fade && self.preview_fades, now);
            }
            // (Its texture keeps what it had, too: a fade going on goes on.)
            Err(why) => {
                self.pictures.preview.not_come(&why, now);
                self.preview_spare.push(shown);
            }
        }
    }
}

impl Shown {
    fn view(&self) -> wgpu::TextureView {
        self.texture.create_view(&wgpu::TextureViewDescriptor::default())
    }
}

/// A picture for the interface to show, with nothing on it yet.
fn new_picture(gpu: &Gpu, egui_renderer: &mut egui_wgpu::Renderer, (w, h): (u32, u32)) -> Shown {
    let texture = target_texture(&gpu.device, w, h);
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let id = egui_renderer.register_native_texture(&gpu.device, &view, wgpu::FilterMode::Linear);
    Shown { texture, id }
}

fn build_preview(
    fonts: &mut Fonts,
    layers: &Layers,
    theme: &Theme,
    screen: Option<(Uuid, &Layers, &Theme)>,
    (w, h): (u32, u32),
) -> (sp_render::Built, HashSet<String>) {
    // The preview is what the audience sees: no placeholder for a web page not drawn yet.
    sp_render::show_placeholders(false);
    let built = sp_render::with_async_pictures(|| {
        let pictures = screen
            .map(|(id, shown, shown_theme)| {
                let scene = build_layers(fonts, shown, shown_theme, w, h).scene;
                sp_render::ScreenPicture { screen: id, scene, width: w, height: h }
            })
            .into_iter()
            .collect();
        sp_render::with_screen_pictures(pictures, || build_layers(fonts, layers, theme, w, h))
    });
    sp_render::show_placeholders(true);
    built
}

/// The addresses of the web page boxes a slide shows: its own and those its layout puts
/// behind it (hidden ones too, which costs nothing but an extra redraw).
pub fn web_pages(slide: Option<&Slide>, theme: &Theme) -> Vec<String> {
    let Some(slide) = slide else { return Vec::new() };
    let behind = theme.template_for(slide).map_or(&[][..], |template| template.objects.as_slice());
    slide
        .objects
        .iter()
        .chain(behind)
        .filter_map(|object| match &object.kind {
            sp_model::ObjectKind::Web { url } => Some(url.clone()),
            // A thumbnail is drawn again when its NDI source's first picture comes.
            sp_model::ObjectKind::Ndi { source, .. } if !source.is_empty() => Some(format!("ndi:{source}")),
            // And when a phone's screen shown in a box has its first picture.
            sp_model::ObjectKind::Mirror { .. } => Some("mirror:".to_owned()),
            _ => None,
        })
        .collect()
}

/// What a picture of a theme's template or of a stage layout is of, for [`Turns::tried`]: the slide it is drawn
/// as is made anew each time, with an id of its own, but always names its template.
pub fn made_of(slide: &Slide) -> Uuid {
    slide.template.unwrap_or(slide.id)
}

/// What the editor's picture is of, for [`Turns::tried`]: the same as the tile of what is open there.
/// `template`: a theme's template is, with its sample words. A song's slide has a template too, that others share.
pub fn canvas_is_of(at: sp_engine::SlideRef, template: bool, slide: &Slide) -> Uuid {
    if template || at.presentation == crate::stage::STAGE_SLOT { made_of(slide) } else { slide.id }
}

/// Whether another new thumbnail may be drawn in this frame, `drawn` having been drawn in it
/// already, in `spent`: the first always, then up to [`PER_FRAME`] while they have taken less
/// than [`FRAME_BUDGET`].
fn may_begin_another(drawn: usize, spent: Duration) -> bool {
    drawn == 0 || (drawn < PER_FRAME && spent < FRAME_BUDGET)
}

/// A thumbnail that takes this long is said in the log, with which part of it was slow.
const SLOW_THUMBNAIL: Duration = Duration::from_millis(100);

/// The line for a slow thumbnail, never with what is on it: laying out is the reading of fonts
/// and the setting of the words, painting the graphics card's part, on the window's thread.
fn slow_thumbnail_words(laid_out: Duration, painted: Duration) -> Option<String> {
    let ms = |part: Duration| part.as_secs_f64() * 1000.0;
    (laid_out.max(painted) >= SLOW_THUMBNAIL).then(|| {
        format!("A thumbnail was slow: laying it out {:.1} ms, painting it {:.1} ms", ms(laid_out), ms(painted))
    })
}

/// Which thumbnails to drop so that at most `max` remain: the ones shown longest ago, and
/// never one shown in the current frame (it is on screen right now).
fn to_evict(ages: &[(Uuid, u64)], max: usize, current_frame: u64) -> Vec<Uuid> {
    if ages.len() <= max {
        return Vec::new();
    }
    let mut old: Vec<(Uuid, u64)> = ages.iter().copied().filter(|(_, used)| *used < current_frame).collect();
    old.sort_by_key(|(_, used)| *used);
    old.into_iter().take(ages.len() - max).map(|(id, _)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::small::AGAIN_MOST;
    use super::*;

    /// The graphics stand still with the window's pictures before: its next frames, and all else its
    /// thread does, go on and wait for none of them; and each picture comes once there is room.
    #[test]
    fn the_window_never_waits_for_the_graphics() {
        let Some((device, queue)) = crate::test_gpu::gpu() else { return };
        let gpu = Gpu { device, queue };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let mut egui_renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        let mut thumbs = Thumbs::new(&gpu.device, &gpu.queue).expect("thumbs");
        // As on a computer whose processor works the pictures out: only there are they waited for.
        let mut painter = Painter::with_early_stages_on_processor(&gpu.device).expect("a painter");
        painter.set_aside(thumbs.painter.is_aside());
        thumbs.painter = painter;
        let song = crate::parse_song_text("Song", "Morning light\n\nEvening light");
        let theme = Theme::builtin();
        let slides: Vec<&Slide> = song.slides().map(|(_, slide)| slide).collect();
        let mut frame = |thumbs: &mut Thumbs, slide: &Slide| {
            std::thread::sleep(Duration::from_millis(5));
            thumbs.begin_frame();
            thumbs.get(&gpu, &mut egui_renderer, slide, None, &theme).map(|(id, _)| id)
        };
        fn comes(mut frame: impl FnMut() -> Option<egui::TextureId>) -> egui::TextureId {
            let until = Instant::now() + Duration::from_secs(60);
            loop {
                if let Some(id) = frame() {
                    return id;
                }
                assert!(Instant::now() < until, "the thumbnail comes");
            }
        }
        let first = comes(|| frame(&mut thumbs, slides[0]));
        let stuck = thumbs.painter.pretend_unfinished(2, 1);
        let paints = thumbs.painter.paints();
        thumbs.forget(slides[0].id);
        for _ in 0..40 {
            assert_eq!(frame(&mut thumbs, slides[0]), Some(first), "shown as it was");
            assert_eq!(frame(&mut thumbs, slides[1]), None);
            assert!(thumbs.call_next(Instant::now()) == [None; 2]);
        }
        assert!(thumbs.behind());
        assert_eq!(thumbs.painter.paints(), paints, "nothing more is asked of the graphics");
        // One drawn all the same (the start's first picture is) isn't waited for in vain.
        assert!(matches!(
            thumbs.draw_alone(&gpu, (Who::Page, Uuid::nil(), Try::First), &Layers::default(), &theme),
            Alone::NoRoom
        ));
        thumbs.leave(Who::Page);
        let view = target_texture(&gpu.device, 8, 8).create_view(&wgpu::TextureViewDescriptor::default());
        assert!(thumbs.paint(&gpu, Uuid::nil(), &sp_render::vello::Scene::new(), &view, (8, 8)).is_ok());
        drop(stuck);
        let until = Instant::now() + Duration::from_secs(60);
        while thumbs.call_next(Instant::now()) != [None, Some(Who::Tile(Uuid::nil()))] {
            assert!(Instant::now() < until, "there is room again");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(thumbs.call_next(Instant::now()), [None; 2], "said once");
        comes(|| frame(&mut thumbs, slides[1]));
        thumbs.forget(slides[0].id);
        let until = Instant::now() + Duration::from_secs(60);
        while frame(&mut thumbs, slides[0]) == Some(first) {
            assert!(Instant::now() < until, "drawn again");
            thumbs.call_next(Instant::now());
        }
    }

    /// Slow graphics, and a clock that has the preview ask before anybody else at every turn, the tile of a
    /// live input after it: each of the others has its picture within one round. (What is shown meanwhile is
    /// never another's picture.)
    #[test]
    fn every_picture_has_its_turn_and_none_stands_in_for_another() {
        let Some((device, queue)) = crate::test_gpu::gpu() else { return };
        let mut thumbs = Thumbs::new(&device, &queue).expect("thumbs");
        let wants = |thumbs: &mut Thumbs, n: usize, words: &str| {
            let of = (sp_engine::SlideRef { presentation: 0, slide: n }, Uuid::from_u128(n as u128), None);
            let slide = Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), words.to_owned())]);
            thumbs.wants_canvas(of, CanvasLook { slide, backdrop: Default::default(), media: None })
        };
        let gpu = Gpu { device, queue };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let mut egui_renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        // Painted, as the window paints it once it may: which picture comes under which name.
        let mut paint = |thumbs: &mut Thumbs, canvas: bool| {
            let (theme, layers) = (Theme::builtin(), Layers::default());
            if canvas {
                thumbs.canvas(&gpu, &mut egui_renderer, (&Slide::new(Vec::new()), Uuid::nil()), &theme, (None, None));
            } else {
                thumbs.preview(&gpu, &mut egui_renderer, &layers, &theme, None);
            }
        };
        assert!(wants(&mut thumbs, 1, "one"), "nothing before it");
        paint(&mut thumbs, true);
        thumbs.wants_preview(PreviewOf::Audience, Change::AtOnce);
        paint(&mut thumbs, false);
        assert!(thumbs.canvas_shown().is_some() && thumbs.preview_shown().now.is_some());
        let tile = |n: u128| Who::Tile(Uuid::from_u128(n));
        let mut had = Vec::new();
        let mut slow = Some(thumbs.painter.pretend_unfinished(0, 1));
        for round in 0..13 {
            thumbs.begin_frame();
            // Each asks, always in this order; the first to paint has the graphics busy for the rest.
            for name in ["preview", "live tile", "slide's tile", "canvas", "page", "deck"] {
                let may = match name {
                    "preview" => {
                        let may = thumbs.wants_preview(PreviewOf::Stage(None), Change::AtOnce);
                        assert!(round > 0 || thumbs.preview_shown().now.is_none(), "another's never stays");
                        may
                    }
                    "canvas" => {
                        // (Its words change all the time.)
                        let may = wants(&mut thumbs, 2, &round.to_string());
                        assert!(round > 0 || thumbs.canvas_shown().is_none(), "another's never stays");
                        may
                    }
                    "live tile" => thumbs.room_for(tile(1), Try::First),
                    "slide's tile" => thumbs.room_for(tile(2), Try::First),
                    "page" => thumbs.room_for(Who::Page, Try::First),
                    _ => thumbs.room_for(Who::Deck, Try::First),
                };
                if may {
                    assert!(slow.is_none(), "{name} has the window wait");
                    if name == "preview" || name == "canvas" {
                        paint(&mut thumbs, name == "canvas");
                    }
                    slow = Some(thumbs.painter.pretend_unfinished(0, 1));
                    had.push(name);
                }
            }
            slow = None;
        }
        let kinds = |tile| ["preview", tile, "canvas", "page", "deck"];
        assert_eq!(had[..10], [kinds("live tile"), kinds("slide's tile")].concat(), "one each, in turn");
        // The same slide's picture as it was stays while its words change; another's isn't shown for it, and
        // it is there at once for one who goes back before the other came.
        slow = Some(thumbs.painter.pretend_unfinished(0, 1));
        let two = thumbs.canvas_shown();
        assert!(two.is_some() && !wants(&mut thumbs, 2, "new words") && thumbs.canvas_shown() == two);
        assert!(!wants(&mut thumbs, 3, "three") && thumbs.canvas_shown().is_none());
        assert!(!wants(&mut thumbs, 2, "new words") && thumbs.canvas_shown() == two, "back at once");
        assert!(thumbs.pictures_pending(), "and its new words are still to come");
        drop(slow);
    }

    /// Quick graphics, as almost everywhere: the slide being edited and the preview have their new picture as
    /// soon as they ask for it, a thumbnail in the first frame after its words are worked out, each in one
    /// drawing, and what was there is shown until then.
    #[test]
    fn with_quick_graphics_an_edit_shows_at_once_and_nothing_blinks() {
        let Some((device, queue)) = crate::test_gpu::gpu() else { return };
        let gpu = Gpu { device, queue };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let mut egui_renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        let mut thumbs = Thumbs::new(&gpu.device, &gpu.queue).expect("thumbs");
        let (scenes, words_come) = crate::thumb_scenes::tests::slow(&[]);
        thumbs.scenes = scenes;
        let theme = Theme::builtin();
        // (Those of a computer that draws in software have finished before each.)
        let finished = |thumbs: &Thumbs| {
            let until = Instant::now() + Duration::from_secs(60);
            while !thumbs.room() {
                assert!(Instant::now() < until, "the graphics finish");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let slide = |id: u128, words: &str| Slide {
            id: Uuid::from_u128(id),
            ..Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), words.to_owned())])
        };
        let mut had = [None; 3];
        for (step, edited) in
            [slide(1, "one"), slide(1, "one, edited"), slide(2, "two"), slide(2, "two, edited"), slide(1, "one")]
                .iter()
                .enumerate()
        {
            let paints = thumbs.painter.paints();
            finished(&thumbs);
            let of = (sp_engine::SlideRef { presentation: 0, slide: 0 }, edited.id, None);
            let look = CanvasLook { slide: edited.clone(), backdrop: Default::default(), media: None };
            assert!(thumbs.wants_canvas(of, look.clone()), "step {step}: painted at once");
            thumbs.canvas(&gpu, &mut egui_renderer, (edited, edited.id), &theme, (None, None));
            assert!(!thumbs.wants_canvas(of, look), "and once");
            finished(&thumbs);
            let layers = Layers { slide: Some(edited), ..Layers::default() };
            assert!(thumbs.wants_preview(PreviewOf::Audience, Change::Fades));
            thumbs.preview(&gpu, &mut egui_renderer, &layers, &theme, None);
            let preview = thumbs.preview_shown();
            assert_eq!(preview.before, had[1], "it fades in over the one before");

            // The thumbnail (one place, so one key): as it was until its words are there, then the new one.
            let tile = Slide { id: Uuid::from_u128(9), ..edited.clone() };
            thumbs.forget(tile.id);
            finished(&thumbs);
            let mut frame = |thumbs: &mut Thumbs| {
                thumbs.begin_frame();
                thumbs.get(&gpu, &mut egui_renderer, &tile, None, &theme).map(|(id, _)| id)
            };
            for _ in 0..3 {
                assert_eq!(frame(&mut thumbs), had[2], "as it was");
                assert!(thumbs.drawn_again_in(Instant::now()).is_some_and(|wait| wait.is_zero()));
            }
            words_come.send(()).expect("its thread");
            let until = Instant::now() + Duration::from_secs(20);
            while !thumbs.scenes.ready(tile.id, thumbs.thumb_size) {
                assert!(Instant::now() < until, "its words are worked out");
                std::thread::sleep(Duration::from_millis(1));
                thumbs.scenes.begin_frame();
                thumbs.scenes.get((tile.id, tile.id), thumbs.thumb_size, false, Vec::new, || unreachable!());
            }
            let now = frame(&mut thumbs);
            let shown = [thumbs.canvas_shown(), preview.now, now];
            assert!((0..3).all(|at| shown[at].is_some() && shown[at] != had[at]), "step {step}: {shown:?} {had:?}");
            assert_eq!(frame(&mut thumbs), now);
            assert!(thumbs.drawn_again_in(Instant::now()).is_none() && !thumbs.pictures_pending());
            assert_eq!(thumbs.painter.paints(), paints + 3, "one drawing each");
            had = shown;
        }
        thumbs.close_canvas(&mut egui_renderer);
        assert!(thumbs.canvas_spare.is_none(), "let go with the editor");
    }

    /// A picture the graphics refuse: the slide being edited is empty and not the one before, the preview and
    /// a thumbnail stay as they were, and each is tried again by itself, a fade still owed with it.
    #[test]
    fn a_picture_refused_stands_for_nothing_else_and_is_tried_again() {
        let Some((device, queue)) = crate::test_gpu::gpu() else { return };
        let gpu = Gpu { device, queue };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let mut egui_renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        let mut thumbs = Thumbs::new(&gpu.device, &gpu.queue).expect("thumbs");
        let theme = Theme::builtin();
        let finished = |thumbs: &Thumbs| {
            let until = Instant::now() + Duration::from_secs(60);
            while !thumbs.room() {
                assert!(Instant::now() < until, "the graphics finish");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let words = |words: &str| Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), words.to_owned())]);
        let (one, two) = (words("one"), words("two"));
        let mut edit = |thumbs: &mut Thumbs, slide: &Slide| {
            finished(thumbs);
            let of = (sp_engine::SlideRef { presentation: 0, slide: 0 }, slide.id, None);
            let look = CanvasLook { slide: slide.clone(), backdrop: Default::default(), media: None };
            let paints = thumbs.wants_canvas(of, look);
            if paints {
                thumbs.canvas(&gpu, &mut egui_renderer, (slide, slide.id), &theme, (None, None));
            }
            (paints, thumbs.canvas_shown())
        };
        let (_, first) = edit(&mut thumbs, &one);
        assert!(first.is_some());
        thumbs.painter.drop_pictures(1);
        assert_eq!(edit(&mut thumbs, &two), (true, None), "never the other slide");
        assert_eq!(edit(&mut thumbs, &two), (false, None), "and not again at every frame");
        let (again, _) = thumbs.tried_again(Instant::now());
        std::thread::sleep(again.expect("by itself").saturating_duration_since(Instant::now()));
        assert!(thumbs.tried_again(Instant::now()).1, "the window is asked to be drawn for it");
        let (paints, shown) = edit(&mut thumbs, &two);
        assert!(paints && shown.is_some() && shown != first);

        let layers = Layers { slide: Some(&one), ..Layers::default() };
        finished(&thumbs);
        assert!(thumbs.wants_preview(PreviewOf::Audience, Change::AtOnce));
        thumbs.preview(&gpu, &mut egui_renderer, &layers, &theme, None);
        let shown = thumbs.preview_shown().now;
        finished(&thumbs);
        assert!(shown.is_some() && thumbs.wants_preview(PreviewOf::Audience, Change::Fades));
        thumbs.painter.drop_pictures(1);
        thumbs.preview(&gpu, &mut egui_renderer, &layers, &theme, None);
        assert_eq!(thumbs.preview_shown().now, shown, "as it was");
        let changed = thumbs.preview_shown().changed;
        assert!(!thumbs.preview_due(Instant::now()));
        std::thread::sleep(Duration::from_millis(260));
        finished(&thumbs);
        assert!(thumbs.preview_due(Instant::now()) && thumbs.wants_preview(PreviewOf::Audience, Change::AtOnce));
        thumbs.preview(&gpu, &mut egui_renderer, &layers, &theme, None);
        let now = thumbs.preview_shown();
        assert!(now.now != shown && now.before == shown && now.changed > changed, "it fades in after all");

        let mut until_painted = |thumbs: &mut Thumbs| {
            let (paints, until) = (thumbs.painter.paints(), Instant::now() + Duration::from_secs(20));
            loop {
                std::thread::sleep(Duration::from_millis(5));
                thumbs.begin_frame();
                let shown = thumbs.get(&gpu, &mut egui_renderer, &one, None, &theme).map(|(id, _)| id);
                if thumbs.painter.paints() > paints {
                    return shown;
                }
                assert!(Instant::now() < until, "it is painted");
            }
        };
        let first = until_painted(&mut thumbs);
        thumbs.forget(one.id);
        thumbs.painter.drop_pictures(1);
        assert_eq!(until_painted(&mut thumbs), first, "as it was");
        let again = thumbs.drawn_again_in(Instant::now()).expect("the window is drawn for it");
        assert!(again > Duration::ZERO && again <= Duration::from_millis(250), "{again:?}");
        assert_ne!(until_painted(&mut thumbs), first);
    }

    /// The window with all its pictures in hand asks for no drawing at all; nor when another is shown in the
    /// place of one that is out of date: a theme's version has no template left, or an input that stopped has
    /// no picture and the theme has changed.
    #[test]
    fn an_idle_window_asks_for_no_drawing() {
        let Some((device, queue)) = crate::test_gpu::gpu() else { return };
        let gpu = Gpu { device, queue };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let mut egui_renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        let mut thumbs = Thumbs::new(&gpu.device, &gpu.queue).expect("thumbs");
        let song = crate::parse_song_text("Song", "Morning light");
        let (slide, version, input) = (&song.groups[0].slides[0], Uuid::from_u128(5), Uuid::from_u128(6));
        let usual = Theme::builtin();
        let mut theme = usual.clone();
        let templates = vec![usual.template_for(slide).expect("one").clone()];
        theme.versions.push(sp_model::ThemeVersion { id: version, name: "Stream".to_owned(), templates });
        let sent = Picture::from_rgba(16, 9, vec![255; 16 * 9 * 4]).expect("a picture");
        // As the window is drawn, and its loop goes round, until nothing asks for another drawing.
        let mut settles = |thumbs: &mut Thumbs, theme: &Theme, sends: bool| {
            let (until, mut quiet, mut shown) = (Instant::now() + Duration::from_secs(20), 0, [None; 4]);
            while quiet < 5 {
                assert!(Instant::now() < until, "the window goes on being drawn");
                std::thread::sleep(Duration::from_millis(3));
                let of = (sp_engine::SlideRef { presentation: 0, slide: 0 }, slide.id, None);
                let look = CanvasLook { slide: slide.clone(), backdrop: Default::default(), media: None };
                if thumbs.wants_canvas(of, look) {
                    thumbs.canvas(&gpu, &mut egui_renderer, (slide, slide.id), theme, (None, None));
                }
                if (thumbs.pictures.preview.who().is_none() || thumbs.preview_due(Instant::now()))
                    && thumbs.wants_preview(PreviewOf::Audience, Change::AtOnce)
                {
                    thumbs.preview(&gpu, &mut egui_renderer, &Layers::default(), theme, None);
                }
                thumbs.begin_frame();
                let input = match sends {
                    true => thumbs.get_media(&gpu, &mut egui_renderer, input, &sent, true, theme),
                    false => thumbs.last_of(&gpu, &mut egui_renderer, input).map(|(id, _)| id),
                };
                let version = thumbs.in_version(&gpu, &mut egui_renderer, (slide, version), None, theme);
                let now = Instant::now();
                let asks = thumbs.drawn_again_in(now).is_some()
                    || thumbs.tried_again(now) != (None, false)
                    || thumbs.call_next(now) != [None; 2]
                    || thumbs.behind()
                    || thumbs.preview_due(now)
                    || thumbs.pictures_pending();
                quiet = if asks { 0 } else { quiet + 1 };
                shown = [version.map(|(id, _)| id), input, thumbs.canvas_shown(), thumbs.preview_shown().now];
            }
            assert!(!shown.contains(&None), "{shown:?}");
            shown
        };
        let first = settles(&mut thumbs, &theme, true);
        assert_eq!(settles(&mut thumbs, &theme, false), first, "the input's last picture stays");
        thumbs.forget_all();
        let now = settles(&mut thumbs, &usual, false);
        assert!(now[0] != first[0] && now[1] != first[1], "others are shown in their place");
        assert_eq!(Some(now[1]), thumbs.pictures.waiting.show().map(|shown| Some(shown.id)));
    }

    /// The window's loop on a clock the test moves, with the slides of one song.
    struct Rounds {
        thumbs: Thumbs,
        gpu: Gpu,
        egui_renderer: egui_wgpu::Renderer,
        theme: Theme,
        slides: Vec<Slide>,
        /// The picture a phone asks for.
        phone: Small<(), (), ()>,
        now: Instant,
        /// The most tries in one round.
        most: u64,
    }

    impl Rounds {
        fn new(slides: usize) -> Option<Rounds> {
            let (device, queue) = crate::test_gpu::gpu()?;
            let gpu = Gpu { device, queue };
            let format = wgpu::TextureFormat::Bgra8Unorm;
            let options = egui_wgpu::RendererOptions::default();
            let egui_renderer = egui_wgpu::Renderer::new(&gpu.device, format, options);
            let mut thumbs = Thumbs::new(&gpu.device, &gpu.queue).expect("thumbs");
            let song = crate::parse_song_text("Song", &vec!["Morning light"; slides].join("\n\n"));
            let slides: Vec<Slide> = song.slides().map(|(_, slide)| slide.clone()).collect();
            let (phone, now, theme) = (Small::new(), Instant::now(), Theme::builtin());
            // (No thread of its own works their words out, on a clock of its own.)
            thumbs.scenes = crate::thumb_scenes::tests::by_the_window();
            Some(Rounds { thumbs, gpu, egui_renderer, theme, slides, phone, now, most: 0 })
        }

        /// The clock goes on, and the graphics have finished the picture before.
        fn on(&mut self, by: Duration) {
            self.now += by;
            self.thumbs.clock = Some(self.now);
            let until = Instant::now() + Duration::from_secs(60);
            while !self.thumbs.room() {
                assert!(Instant::now() < until, "the graphics finish");
                std::thread::sleep(Duration::from_micros(200));
            }
        }

        fn tries(&self) -> u64 {
            self.thumbs.painter.paints()
        }

        /// The window is drawn, all its thumbnails in sight.
        fn frame(&mut self) {
            self.thumbs.begin_frame();
            for slide in &self.slides {
                self.thumbs.get(&self.gpu, &mut self.egui_renderer, slide, None, &self.theme);
            }
        }

        /// Slide `n` is open in the editor.
        fn edit(&mut self, n: usize) {
            let slide = &self.slides[n];
            let of = (sp_engine::SlideRef { presentation: 0, slide: n }, slide.id, None);
            let look = CanvasLook { slide: slide.clone(), backdrop: Default::default(), media: None };
            if self.thumbs.wants_canvas(of, look) {
                self.thumbs.canvas(&self.gpu, &mut self.egui_renderer, (slide, slide.id), &self.theme, (None, None));
            }
        }

        /// Slide `n` is what the preview shows, with a clock on it.
        fn preview(&mut self, n: usize) {
            if self.thumbs.wants_preview(PreviewOf::Audience, Change::ByItself) {
                let layers = Layers { slide: Some(&self.slides[n]), ..Layers::default() };
                self.thumbs.preview(&self.gpu, &mut self.egui_renderer, &layers, &self.theme, None);
            }
        }

        /// A phone asks for the picture of slide `n` (`App::tick_page_pictures`).
        fn page(&mut self, n: usize) {
            self.phone.want((), (), self.now);
            let at = self.phone.next_try();
            if !self.phone.due(self.now) || !self.thumbs.may_be_drawn(Who::Page, at) {
                return;
            }
            let layers = Layers { slide: Some(&self.slides[n]), ..Layers::default() };
            match self.thumbs.draw_alone(&self.gpu, (Who::Page, self.slides[n].id, at), &layers, &self.theme) {
                Alone::Tried(Ok(_)) => drop(self.phone.came((), HashSet::new(), false)),
                Alone::Tried(Err(why)) => self.phone.not_come(&why, self.now),
                Alone::Reading(_) | Alone::NoRoom => {}
            }
        }

        fn shown(&self, n: usize) -> bool {
            self.thumbs.pictures.cache.get(&self.slides[n].id).is_some_and(|thumb| thumb.small.show().is_some())
        }
    }

    const STEP: Duration = Duration::from_millis(10);

    /// A phone has asked for one slide's picture for half a minute, and it fails each time; then its song is
    /// opened, that slide among twelve others. These are there as soon as they are without it: its tries are
    /// all it costs them.
    #[test]
    fn one_picture_that_always_fails_holds_up_no_other() {
        let Some(mut rounds) = Rounds::new(13) else { return };
        rounds.thumbs.failing.insert(rounds.slides[0].id);
        let before = rounds.tries();
        for _ in 0..3000 {
            rounds.on(STEP);
            rounds.thumbs.call_next(rounds.now);
            rounds.page(0);
        }
        // (At 0, 0.25, 0.75, 1.75, 3.75 and 7.75 seconds, then every five.)
        let alone = rounds.tries() - before;
        assert!((9..=11).contains(&alone), "{alone} tries");
        let (opened, before) = (rounds.now, rounds.tries());
        while !(1..13).all(|n| rounds.shown(n)) {
            assert!(rounds.now - opened < Duration::from_secs(60), "every other picture comes");
            rounds.on(STEP);
            rounds.thumbs.call_next(rounds.now);
            rounds.page(0);
            rounds.frame();
        }
        let (took, tries) = (rounds.now - opened, rounds.tries() - before);
        println!("the twelve were there after {took:?}, {tries} tries");
        // (A round for each at most, and one for each of its own few tries.)
        assert!(took <= STEP * 16 && tries <= 12 + 3, "{took:?}, {tries} tries");
        assert!(!rounds.shown(0));
    }

    /// Graphics that fail at every picture, a dozen thumbnails, the editor, a page and a clock in the preview,
    /// for a minute: a try can hold the window's thread for half a second, so there are few, whoever's they
    /// are, and what is done in the window never waits behind a row of them. Once they work, every picture comes.
    #[test]
    fn failing_graphics_are_tried_seldom_whatever_waits() {
        let Some(mut rounds) = Rounds::new(12) else { return };
        let everything: HashSet<Uuid> = rounds.slides.iter().map(|slide| slide.id).collect();
        rounds.thumbs.failing = everything;
        let round = |rounds: &mut Rounds, number: u32| {
            rounds.on(STEP);
            let before = rounds.tries();
            let called = rounds.thumbs.call_next(rounds.now);
            if number.is_multiple_of(20)
                || rounds.thumbs.preview_due(rounds.now)
                || called.contains(&Some(Who::Preview))
            {
                rounds.preview(1);
            }
            rounds.page(2);
            rounds.edit(0);
            rounds.frame();
            rounds.most = rounds.most.max(rounds.tries() - before);
        };
        let before = rounds.tries();
        (0..300).for_each(|number| round(&mut rounds, number));
        let soon = rounds.tries() - before;
        (300..6000).for_each(|number| round(&mut rounds, number));
        let all = rounds.tries() - before;
        println!("{soon} tries in three seconds, {all} in a minute, {} at once", rounds.most);
        // (Two at the start; then after 0.25, 0.5, 1, 2, 4 and every 5 seconds, or two where the same slide's
        // fails again.)
        assert!((4..=9).contains(&soon) && all <= 30 && rounds.most <= 3, "{soon}, {all}, {} at once", rounds.most);
        rounds.thumbs.failing.clear();
        let works = rounds.now;
        while rounds.thumbs.canvas_shown().is_none()
            || rounds.thumbs.preview_shown().now.is_none()
            || !rounds.phone.is_there()
            || !(0..12).all(|n| rounds.shown(n))
        {
            assert!(rounds.now - works < AGAIN_MOST * 2 + STEP * 20, "every picture comes");
            round(&mut rounds, 1);
        }
    }

    /// While the graphics rest the window isn't drawn for those that wait: once as the rest is over, for the
    /// next try, whoever waits.
    #[test]
    fn the_window_rests_as_long_as_the_graphics_do() {
        let Some(mut rounds) = Rounds::new(12) else { return };
        rounds.thumbs.failing = rounds.slides.iter().map(|slide| slide.id).collect();
        let (began, before) = (rounds.now, rounds.tries());
        let (mut drawings, mut rests, mut looks) = (0, 0, 0);
        // The loop wakes only as it is asked to, and the window is drawn only as it is.
        let mut drawn_at = Some(rounds.now);
        while rounds.now - began < Duration::from_secs(60) {
            let now = rounds.now;
            looks += 1;
            let called = rounds.thumbs.call_next(now).contains(&Some(Who::Tile(Uuid::nil())));
            let called = called || rounds.thumbs.tried_again(now).1 || rounds.thumbs.turns.is_next(Who::Canvas);
            if called && !rounds.thumbs.rests(now) || drawn_at.is_some_and(|at| at <= now) {
                assert!(!rounds.thumbs.rests(now), "drawn while the graphics rest");
                drawings += 1;
                rounds.edit(0);
                rounds.frame();
                drawn_at = rounds.thumbs.drawn_again_in(now).map(|wait| now + wait.max(STEP));
                rests += u32::from(rounds.thumbs.rests(now));
            }
            let look = rounds.thumbs.behind().then(|| rounds.thumbs.look_again(now));
            let next = [look, rounds.thumbs.tried_again(now).0, drawn_at].into_iter().flatten().min();
            let next = next.expect("somebody waits");
            rounds.on(next.saturating_duration_since(now).max(Duration::from_millis(1)));
        }
        let tries = rounds.tries() - before;
        println!("{tries} tries, {rests} rests, {drawings} drawings, {looks} looks");
        assert!(rests >= 12 && drawings <= tries + 3 && looks <= 3 * tries, "{drawings} drawings, {looks} looks");
    }

    /// The screens' own picture is shown as the preview: nothing is painted for it, and it holds up nobody.
    #[test]
    fn a_preview_nobody_sees_takes_no_turn() {
        let Some((device, queue)) = crate::test_gpu::gpu() else { return };
        let mut thumbs = Thumbs::new(&device, &queue).expect("thumbs");
        let slow = thumbs.painter.pretend_unfinished(0, 1);
        assert!(!thumbs.wants_preview(PreviewOf::Audience, Change::Fades));
        thumbs.room_for(Who::Tile(Uuid::from_u128(1)), Try::First);
        thumbs.preview_covered(PreviewOf::Audience, Change::Fades);
        assert!(thumbs.preview_is_covered() && !thumbs.preview_due(Instant::now()));
        assert!(thumbs.preview_shown().now.is_none(), "what was there is not what is on now");
        drop(slow);
        for _ in 0..3 {
            assert!(thumbs.turns.is_next(Who::Tile(Uuid::from_u128(1))), "the preview goes before nobody");
            thumbs.preview_covered(PreviewOf::Audience, Change::AtOnce);
        }
        thumbs.room_for(Who::Tile(Uuid::from_u128(1)), Try::First);
        assert!(
            thumbs.wants_preview(PreviewOf::Audience, Change::AtOnce) && !thumbs.preview_is_covered(),
            "seen again"
        );
    }

    /// The preview goes to a stage screen's own picture, with the fade a change has: it fades in over the one
    /// before, and where that isn't shown any more it is there at once.
    #[test]
    fn a_preview_with_nothing_before_it_does_not_fade_in() {
        let Some((device, queue)) = crate::test_gpu::gpu() else { return };
        let gpu = Gpu { device, queue };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let mut egui_renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        let mut thumbs = Thumbs::new(&gpu.device, &gpu.queue).expect("thumbs");
        let mut changes = |thumbs: &mut Thumbs, of: PreviewOf| {
            let until = Instant::now() + Duration::from_secs(60);
            while !thumbs.room() {
                assert!(Instant::now() < until, "the graphics finish");
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(thumbs.wants_preview(of, Change::Fades));
            thumbs.preview(&gpu, &mut egui_renderer, &Layers::default(), &Theme::builtin(), None);
            let shown = thumbs.preview_shown();
            assert!(shown.now.is_some());
            (shown.before.is_some(), shown.changed.elapsed() < Duration::from_secs(30))
        };
        assert_eq!(changes(&mut thumbs, PreviewOf::Audience), (false, false), "the first");
        assert_eq!(changes(&mut thumbs, PreviewOf::Stage(None)), (true, true));
        thumbs.preview_covered(PreviewOf::Audience, Change::Fades);
        assert_eq!(changes(&mut thumbs, PreviewOf::Stage(None)), (false, false), "the screens' own was shown");
        assert_eq!(changes(&mut thumbs, PreviewOf::Audience), (true, true));
    }

    /// Another picture was waiting as the words of a thumbnail were still being worked out, and has come: the
    /// window goes on being drawn until the thumbnail has its own.
    #[test]
    fn a_thumbnail_whose_words_come_late_is_still_drawn() {
        let Some((device, queue)) = crate::test_gpu::gpu() else { return };
        let gpu = Gpu { device, queue };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let mut egui_renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        let mut thumbs = Thumbs::new(&gpu.device, &gpu.queue).expect("thumbs");
        let (scenes, _words_come) = crate::thumb_scenes::tests::slow(&[]);
        thumbs.scenes = scenes;
        let slide = Slide::new(Vec::new());
        let slow = thumbs.painter.pretend_unfinished(0, 1);
        assert!(!thumbs.room_for(Who::Page, Try::First));
        thumbs.begin_frame();
        assert!(thumbs.get(&gpu, &mut egui_renderer, &slide, None, &Theme::builtin()).is_none());
        assert!(!thumbs.turns.waits(Who::Tile(slide.id)), "it takes no turn it can't use");
        assert!(thumbs.drawn_again_in(Instant::now()).is_some(), "nobody else would say so");
        drop(slow);
    }

    /// While a slide's words wait for the disk (a font no slide has used yet), the window's
    /// frames go on: no thumbnail first, then the one there was, until the new one is painted.
    /// Where there is no graphics card, this isn't tried.
    #[test]
    fn the_window_never_waits_for_a_slides_words() {
        let Some((device, queue)) = crate::test_gpu::gpu() else { return };
        let gpu = Gpu { device, queue };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let mut egui_renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        let mut thumbs = Thumbs::new(&gpu.device, &gpu.queue).expect("thumbs");
        // Its thread works nothing out until it is told to: a disk that doesn't answer.
        let (scenes, disk_answers) = crate::thumb_scenes::tests::slow(&[]);
        thumbs.scenes = scenes;
        let song = crate::parse_song_text("Song", "Morning light");
        let (slide, theme) = (&song.groups[0].slides[0], Theme::builtin());
        let mut frame = |thumbs: &mut Thumbs| {
            std::thread::sleep(Duration::from_millis(5));
            thumbs.begin_frame();
            thumbs.get(&gpu, &mut egui_renderer, slide, None, &theme).map(|(id, _)| id)
        };
        for _ in 0..5 {
            assert_eq!(frame(&mut thumbs), None);
            assert!(
                thumbs.drawn_again_in(Instant::now()).is_some() && thumbs.pictures_pending(),
                "the window is drawn again"
            );
        }
        disk_answers.send(()).expect("its thread");
        let until = Instant::now() + Duration::from_secs(20);
        let mut first = None;
        while first.is_none() && Instant::now() < until {
            first = frame(&mut thumbs);
        }
        assert!(first.is_some());
        assert!(!thumbs.drawn_again_in(Instant::now()).is_some() && !thumbs.pictures_pending(), "nothing more to come");
        // The slide's words change: the thumbnail there was stays, however long the new one takes.
        thumbs.forget(slide.id);
        for _ in 0..50 {
            assert_eq!(frame(&mut thumbs), first);
            assert!(thumbs.drawn_again_in(Instant::now()).is_some() && thumbs.pictures_pending());
        }
        disk_answers.send(()).expect("its thread");
        while thumbs.drawn_again_in(Instant::now()).is_some() && Instant::now() < until {
            assert!(frame(&mut thumbs).is_some(), "never a gap");
        }
        assert!(!thumbs.drawn_again_in(Instant::now()).is_some() && !thumbs.pictures_pending(), "the new one is there");
    }

    /// A song whose file changed outside has its own thumbnails drawn again, shown meanwhile; the
    /// open song's stay as they are. Where there is no graphics card, this isn't tried.
    #[test]
    fn a_song_changed_outside_leaves_the_other_songs_thumbnails() {
        let Some((device, queue)) = crate::test_gpu::gpu() else { return };
        let gpu = Gpu { device, queue };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let mut egui_renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        let mut thumbs = Thumbs::new(&gpu.device, &gpu.queue).expect("thumbs");
        let songs = ["Morning light", "Evening light"].map(|words| crate::parse_song_text("Song", words));
        let [open, other] = songs.each_ref().map(|song| &song.groups[0].slides[0]);
        let theme = Theme::builtin();
        let until = Instant::now() + Duration::from_secs(20);
        let mut frame = |thumbs: &mut Thumbs| {
            std::thread::sleep(Duration::from_millis(5));
            thumbs.begin_frame();
            [open, other].map(|slide| thumbs.get(&gpu, &mut egui_renderer, slide, None, &theme).map(|(id, _)| id))
        };
        let mut before = [None; 2];
        while before.contains(&None) && Instant::now() < until {
            before = frame(&mut thumbs);
        }
        assert!(!before.contains(&None));
        thumbs.song_changed([other.id]);
        let mut now = frame(&mut thumbs);
        while now[1] == before[1] && Instant::now() < until {
            assert_eq!(now[0], before[0]);
            now = frame(&mut thumbs);
        }
        assert_eq!(now[0], before[0], "the open song's is as it was");
        assert!(now[1].is_some() && now[1] != before[1], "the changed one's is drawn again, without a gap");
    }

    /// A theme that changes at every frame, as a box dragged in the Theme Editor changes it: the
    /// thumbnails are there all the time, and follow it. Where there is no graphics card, this
    /// isn't tried.
    #[test]
    fn thumbnails_follow_a_theme_changed_at_every_frame() {
        let Some((device, queue)) = crate::test_gpu::gpu() else { return };
        let gpu = Gpu { device, queue };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let mut egui_renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        let mut thumbs = Thumbs::new(&gpu.device, &gpu.queue).expect("thumbs");
        let song = crate::parse_song_text("Song", "Morning light");
        let (slide, theme) = (&song.groups[0].slides[0], Theme::builtin());
        let until = Instant::now() + Duration::from_secs(20);
        // The first one comes though the theme never rests, and once there it never goes.
        let (mut shown, mut drawn) = (None, 0);
        while drawn < 5 {
            assert!(Instant::now() < until, "{drawn} drawn while the theme changed");
            thumbs.forget_all();
            thumbs.begin_frame();
            let now = thumbs.get(&gpu, &mut egui_renderer, slide, None, &theme).map(|(id, _)| id);
            assert!(now.is_some() || shown.is_none(), "a gap");
            drawn += u32::from(now != shown);
            shown = now;
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The window's frames while 50 presentations are chosen one after another, timed off the
    /// screen: the thumbnails in sight are asked for as the window asks, a frame at a time, until
    /// all are there. SP_BUSY: another thread draws four 4K screens meanwhile. SP_FONTS: each
    /// presentation in a font of its own, from this list. SP_GAP: ms between choices.
    #[test]
    #[ignore = "needs a GPU, and is for measuring"]
    fn choosing_fifty_presentations_time() {
        use sp_render::vello::util::RenderContext;
        use std::sync::atomic::{AtomicBool, Ordering};
        let said = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let gap = said("SP_GAP").and_then(|v| v.parse().ok()).unwrap_or(1500);
        let mut cx = RenderContext::new();
        cx.memory_hints_for = Some(Box::new(crate::gpu_memory_hints()));
        let id = pollster::block_on(cx.device(None)).expect("a GPU");
        let info = cx.devices[id].adapter().get_info();
        println!("{} {:?} {:?} {}", info.name, info.backend, info.device_type, info.driver_info);
        let gpu = Gpu { device: cx.devices[id].device.clone(), queue: cx.devices[id].queue.clone() };
        let mut egui_renderer = egui_wgpu::Renderer::new(
            &gpu.device,
            wgpu::TextureFormat::Bgra8Unorm,
            egui_wgpu::RendererOptions::default(),
        );
        let mut thumbs = Thumbs::new(&gpu.device, &gpu.queue).expect("thumbs");
        let words = "river morning light over hills gentle water stone garden early singing harvest road evening";
        let words: Vec<&str> = words.split(' ').collect();
        let odd = [
            (5, "🙏🎵"),
            (9, "我们一起唱歌"),
            (14, "함께 노래해요"),
            (19, "שירו יחד"),
            (23, "نغني معا"),
            (27, "♪ ♫ ✝"),
            (31, "みんなで歌おう"),
            (36, "ร้องเพลง"),
            (41, "हम साथ गाते हैं"),
            (45, "𝄞 ☩ ✠"),
        ];
        let songs: Vec<sp_model::Presentation> = (0..50usize)
            .map(|n| {
                let slides: Vec<String> = (0..[4, 8, 12, 24][n % 4])
                    .map(|s| {
                        let mut lines: Vec<String> = (0..[2, 4, 6][(n + s) % 3])
                            .map(|l| {
                                (0..3 + (n + l) % 6)
                                    .map(|w| words[(n * 7 + s * 5 + l * 3 + w) % words.len()])
                                    .collect::<Vec<_>>()
                                    .join(" ")
                            })
                            .collect();
                        if s == 1
                            && let Some((_, more)) = odd.iter().find(|(at, _)| *at == n)
                        {
                            lines.push((*more).to_owned());
                        }
                        lines.join("\n")
                    })
                    .collect();
                crate::parse_song_text(&format!("Choice {n}"), &slides.join("\n\n"))
            })
            .collect();
        let plain = Theme::builtin();
        let fonts: Vec<String> =
            said("SP_FONTS").map(|v| v.split(',').map(str::to_owned).collect()).unwrap_or_default();
        let theme_of = |n: usize| -> Theme {
            let Some(font) = fonts.get(n % fonts.len().max(1)) else { return plain.clone() };
            let text = serde_json::to_string(&plain).expect("json");
            let from = serde_json::to_string(sp_model::DEFAULT_FONT_FAMILY).expect("json");
            serde_json::from_str(&text.replace(&from, &serde_json::to_string(font).expect("json"))).expect("theme")
        };
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let screens = said("SP_BUSY").map(|_| {
            let (stop, device, queue, theme) = (stop.clone(), gpu.device.clone(), gpu.queue.clone(), plain.clone());
            let slide = songs[2].groups[0].slides[0].clone();
            std::thread::spawn(move || {
                let mut painter = Painter::new(&device).expect("painter");
                let mut fonts = Fonts::new();
                let views: Vec<_> = (0..4)
                    .map(|_| target_texture(&device, 3840, 2160).create_view(&wgpu::TextureViewDescriptor::default()))
                    .collect();
                while !stop.load(Ordering::Acquire) {
                    let began = Instant::now();
                    for view in &views {
                        let layers = Layers { slide: Some(&slide), ..Layers::default() };
                        let built = build_layers(&mut fonts, &layers, &theme, 3840, 2160);
                        let _ = painter.paint(&device, &queue, &built.scene, view, 3840, 2160);
                    }
                    std::thread::sleep(Duration::from_millis(16).saturating_sub(began.elapsed()));
                }
            })
        });
        let (mut frames, mut firsts, mut whole, mut worst) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for pass in 0..2 {
            for (n, song) in songs.iter().enumerate() {
                let theme = theme_of(n);
                thumbs.clear_except(&mut egui_renderer, |_| false);
                let slides: Vec<&Slide> = song.groups.iter().flat_map(|group| group.slides.iter()).take(16).collect();
                let chosen = Instant::now();
                for frame in 0..200 {
                    thumbs.begin_frame();
                    let began = Instant::now();
                    let there = slides
                        .iter()
                        .filter(|slide| thumbs.get(&gpu, &mut egui_renderer, slide, None, &theme).is_some())
                        .count();
                    let took = began.elapsed().as_secs_f64() * 1000.0;
                    frames.push(took);
                    if frame == 0 {
                        firsts.push(took);
                    }
                    worst.push((took, format!("pass {pass} choice {n} frame {frame}")));
                    if there == slides.len() {
                        whole.push(chosen.elapsed().as_secs_f64() * 1000.0);
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                let until = Instant::now() + Duration::from_millis(gap);
                while Instant::now() < until {
                    thumbs.rest_when_settled(Instant::now());
                    std::thread::sleep(Duration::from_millis(16));
                }
            }
        }
        stop.store(true, Ordering::Release);
        if let Some(screens) = screens {
            screens.join().expect("the screens' thread");
        }
        for (what, times) in [
            ("every frame", &mut frames),
            ("first frame after a choice", &mut firsts),
            ("until every thumbnail is there", &mut whole),
        ] {
            times.sort_by(f64::total_cmp);
            let at = |part: f64| times[((times.len() as f64 * part) as usize).min(times.len() - 1)];
            println!(
                "{what}: {} of them, median {:.1} ms, 99th {:.1}, longest {:.1}",
                times.len(),
                at(0.5),
                at(0.99),
                at(1.0)
            );
        }
        worst.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (took, what) in worst.iter().take(12) {
            println!("  {took:.1} ms, {what}");
        }
    }

    #[test]
    fn a_slow_thumbnail_is_said_with_the_part_that_was_slow() {
        let ms = Duration::from_millis;
        assert_eq!(slow_thumbnail_words(ms(99), ms(99)), None);
        let words = "A thumbnail was slow: laying it out 117.0 ms, painting it 2.0 ms";
        assert_eq!(slow_thumbnail_words(ms(117), ms(2)).as_deref(), Some(words));
        assert!(slow_thumbnail_words(ms(2), ms(100)).is_some());
    }

    #[test]
    fn a_file_read_has_only_the_pictures_drawn_without_it_drawn_again() {
        let mut pictures: SlidePictures<(), &str> = SlidePictures::new();
        let now = Instant::now();
        let ready = |pictures: &SlidePictures<(), &str>| {
            crate::home_capture_ready(true, false, || pictures.pending(), true, true)
        };
        assert!(ready(&pictures));
        let files = |files: &[&str]| files.iter().map(|file| (*file).to_owned()).collect::<HashSet<String>>();
        let look = TileLook { size: (THUMB_W, THUMB_H), media: None };
        let [slide, version, unrelated] = [1, 2, 3].map(Uuid::from_u128);
        for (key, of, without) in [
            (slide, slide, &["clip.mp4", "photo.png"][..]),
            (version, slide, &["clip.mp4"]),
            (unrelated, unrelated, &["other.png"]),
        ] {
            let mut small = Small::new();
            small.want((), look.clone(), now);
            pictures.cache.insert(key, Thumb { of, small, last_used: 0, pages: Vec::new(), timer: false });
            assert!(!ready(&pictures), "one to come in another frame is waited for");
            let tile = Tile { id: egui::TextureId::User(1), overflow: false, _texture: () };
            pictures.cache.get_mut(&key).expect("there").small.came(tile, files(without), false);
        }
        pictures.preview.want(PreviewOf::Audience, (), now);
        pictures.preview.came("preview", files(&["clip.mp4", "photo.png"]), false);
        let canvas = CanvasLook { slide: Slide::new(Vec::new()), backdrop: Default::default(), media: None };
        pictures.canvas.want((sp_engine::SlideRef { presentation: 0, slide: 0 }, slide, None), canvas, now);
        pictures.canvas.came("canvas", files(&["clip.mp4"]), false);

        let due = |pictures: &SlidePictures<(), &str>| {
            [slide, version, unrelated].map(|key| {
                let small = &pictures.cache[&key].small;
                assert!(small.show().is_some(), "shown until it is drawn again");
                small.due(now)
            })
        };
        assert_eq!((pictures.picture_read("missing.png", now), due(&pictures)), ((false, false, false), [false; 3]));
        assert_eq!((pictures.picture_read("clip.mp4", now), due(&pictures)), ((true, true, true), [true, true, false]));
        assert_eq!(pictures.picture_read("clip.mp4", now), (false, false, false));
        assert_eq!(pictures.picture_read("photo.png", now), (true, false, true));
        assert!(!ready(&pictures));
        pictures.preview.came("preview", files(&[]), false);
        pictures.canvas.came("canvas", files(&[]), false);
        for key in [slide, version] {
            let tile = Tile { id: egui::TextureId::User(1), overflow: false, _texture: () };
            pictures.cache.get_mut(&key).expect("there").small.came(tile, files(&[]), false);
        }
        assert!(!ready(&pictures), "the other thumbnail is still waiting");
        assert_eq!(pictures.picture_read("other.png", now), (false, false, true));
        pictures.cache.remove(&unrelated);
        assert!(ready(&pictures));
    }

    #[test]
    fn preview_loads_its_video_still_off_thread_and_redraws_with_it() {
        use std::sync::{Mutex, mpsc};
        use std::thread::{self, ThreadId};

        const CLIP: &str = "preview-still.mp4";
        struct StillRead {
            caller: ThreadId,
            started: mpsc::Sender<(ThreadId, u32)>,
            finish: mpsc::Receiver<()>,
        }
        static READ: Mutex<Option<StillRead>> = Mutex::new(None);
        let caller = thread::current().id();
        let (started, reading) = mpsc::channel();
        let (release, finish) = mpsc::channel();
        *READ.lock().unwrap() = Some(StillRead { caller, started, finish });
        sp_render::set_small_picture_loader(|file, side| {
            if file != CLIP {
                return None;
            }
            let read = READ.lock().unwrap().take().expect("the still is read once");
            let loader = thread::current().id();
            read.started.send((loader, side)).unwrap();
            if loader != read.caller {
                read.finish.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            Picture::from_rgba(16, 9, vec![255; 16 * 9 * 4])
        });
        let (wake, redraw) = mpsc::channel();
        sp_render::set_window_picture_waker(move |file| {
            if file == CLIP {
                let _ = wake.send(());
            }
        });
        let slide = Slide::new(vec![sp_model::Object::image(CLIP.to_owned(), "Video".to_owned(), 16, 9)]);
        let layers = Layers { slide: Some(&slide), ..Layers::default() };
        let theme = Theme::builtin();
        let mut fonts = Fonts::bundled_only();
        let mut preview = || build_preview(&mut fonts, &layers, &theme, None, (PREVIEW_W, PREVIEW_H));

        let (before, pending) = preview();
        assert_eq!(pending, HashSet::from([CLIP.to_owned()]));
        let (loader, side) = reading.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_ne!(loader, caller);
        assert_eq!(side, PREVIEW_W);
        assert!(redraw.try_recv().is_err());
        release.send(()).unwrap();
        redraw.recv_timeout(Duration::from_secs(5)).expect("the loader asked for a redraw");
        let (after, pending) = preview();
        assert!(pending.is_empty());
        assert!(after.scene.encoding().draw_tags.len() > before.scene.encoding().draw_tags.len());
    }

    #[test]
    fn a_thumbnail_is_as_wanted_only_at_its_size_and_with_the_inputs_picture() {
        let picture = |shade| Picture::from_rgba(1, 1, vec![shade; 4]).expect("a picture");
        let (one, another) = (picture(1), picture(2));
        let look = |size, media: Option<&Picture>| TileLook { size, media: media.cloned() };
        assert!(look((2, 1), Some(&one)) == look((2, 1), Some(&one)) && look((2, 1), None) == look((2, 1), None));
        assert!(look((2, 1), None) != look((4, 2), None) && look((2, 1), Some(&one)) != look((2, 1), Some(&another)));
        assert!(look((2, 1), Some(&one)) != look((2, 1), None));
    }

    fn ages(used: &[u64]) -> Vec<(Uuid, u64)> {
        used.iter().map(|u| (Uuid::new_v4(), *u)).collect()
    }

    #[test]
    fn a_frame_draws_new_thumbnails_until_its_time_for_them_is_spent_and_always_one() {
        let ms = Duration::from_millis;
        // The first, however slow the ones before it in other frames were.
        assert!(may_begin_another(0, Duration::ZERO));
        assert!(may_begin_another(0, ms(500)));
        // More while they have been quick, up to the most a frame draws.
        assert!(may_begin_another(3, ms(5)));
        assert!(!may_begin_another(PER_FRAME, ms(1)));
        // None once they have taken the frame's time: one slow thumbnail is the frame's only one.
        assert!(!may_begin_another(1, FRAME_BUDGET));
        assert!(!may_begin_another(1, ms(40)));
    }

    #[test]
    fn nothing_is_dropped_under_the_cap() {
        assert!(to_evict(&ages(&[1, 2, 3]), 3, 9).is_empty());
        assert!(to_evict(&[], 3, 9).is_empty());
    }

    #[test]
    fn the_oldest_are_dropped_first() {
        let all = ages(&[5, 1, 9, 3]);
        let dropped = to_evict(&all, 2, 10);
        assert_eq!(dropped, vec![all[1].0, all[3].0]);
    }

    #[test]
    fn thumbnails_on_screen_now_are_kept_even_over_the_cap() {
        let all = ages(&[7, 7, 7, 2]);
        assert_eq!(to_evict(&all, 1, 7), vec![all[3].0]);
    }

    #[test]
    fn a_thumbnail_knows_the_web_pages_of_its_slide_and_of_its_layout() {
        let mut theme = Theme::builtin();
        theme.templates[0].objects.push(sp_model::Object::web("https://example.org/behind".to_owned()));
        let mut slide = Slide::new(vec![
            sp_model::Object::web("https://example.org/own".to_owned()),
            sp_model::Object::text(sp_model::Role::primary(), "Words".to_owned()),
        ]);
        slide.template = Some(theme.templates[0].id);
        assert_eq!(web_pages(Some(&slide), &theme), ["https://example.org/own", "https://example.org/behind"]);
        assert!(web_pages(None, &theme).is_empty(), "a picture in the media bin shows no page");
    }
}
