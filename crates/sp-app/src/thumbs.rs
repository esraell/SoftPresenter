//! Small pictures of slides for the home window, drawn by the same renderer as the output.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use sp_model::{Slide, Theme, Uuid};
use sp_render::{Fonts, Layers, Painter, Picture, build_layers, target_texture, wgpu};

mod turns;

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

struct Thumb<Texture> {
    id: egui::TextureId,
    /// The slide it was drawn from: its own key, or the slide a picture of it in a theme
    /// version was drawn from, so forgetting the slide forgets both.
    of: Uuid,
    /// Its size in pixels: one of another size (the window draws at another scale now) is
    /// shown until it has been drawn again at the new one.
    size: (u32, u32),
    overflow: bool,
    /// The picture drawn for a media tile, which can change while its id stays the same.
    media: Option<Picture>,
    /// The frame this thumbnail was last shown in.
    last_used: u64,
    /// The addresses of the web page boxes it shows (its slide's and its layout's), so it can be
    /// drawn again when one of those pages has its first picture.
    pages: Vec<String>,
    /// Picture files still being read when this thumbnail was drawn.
    pending_pictures: HashSet<String>,
    /// It has a box showing a timer, so it is drawn again when the timers change (see
    /// [`Thumbs::set_timers`]).
    timer: bool,
    /// When drawing it failed: it is left blank, and tried again a while later rather than on
    /// every frame.
    failed: Option<std::time::Instant>,
    /// What it shows has changed: it is shown until it has been drawn again.
    outdated: bool,
    // Kept alive for as long as the interface may show it.
    _texture: Texture,
}

struct SlidePictures<Texture> {
    cache: HashMap<Uuid, Thumb<Texture>>,
    preview_pending: HashSet<String>,
    canvas_pending: HashSet<String>,
    /// The frame's drawing budget ran out before all its thumbnails had been drawn.
    deferred: bool,
}

impl<Texture> SlidePictures<Texture> {
    fn new() -> Self {
        Self { cache: HashMap::new(), preview_pending: HashSet::new(), canvas_pending: HashSet::new(), deferred: false }
    }

    fn picture_read(&mut self, file: &str) -> (bool, bool, bool) {
        let mut waited = false;
        for thumb in self.cache.values_mut().filter(|thumb| thumb.pending_pictures.contains(file)) {
            thumb.pending_pictures.clear();
            thumb.outdated = true;
            waited = true;
        }
        (self.preview_pending.remove(file), self.canvas_pending.remove(file), waited)
    }

    fn pending(&self) -> bool {
        self.deferred
            || !self.preview_pending.is_empty()
            || !self.canvas_pending.is_empty()
            || self.cache.values().any(|thumb| !thumb.pending_pictures.is_empty())
    }
}

/// How long a thumbnail that couldn't be drawn waits before it is tried again.
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(5);

/// What one of the window's two large pictures is of: a picture of anything else is never shown in its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Big {
    AudiencePreview,
    /// This stage screen's, or the first's.
    StagePreview(Option<Uuid>),
    /// The slide being edited: its place, its own id, and the theme whose editor is open.
    Canvas(sp_engine::SlideRef, Uuid, Option<usize>),
}

/// What to do for a large picture now ([`Thumbs::turn_for`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Paint,
    /// It waits, and what is shown is the same as it was a moment ago.
    Stays,
    /// It waits, and what is shown is of something else: nothing is better.
    Blank,
}

/// A picture of the window's that waited for this long is said in the log, at most this often.
const LATE: Duration = Duration::from_secs(1);
const LATE_SAID_EVERY: Duration = Duration::from_secs(60);

/// So are graphics that let one wait this long and still haven't finished.
const STUCK: Duration = Duration::from_secs(15);

/// Testing aid: with SOFTPRESENTER_HOLD_WINDOW_PICTURES_UNTIL=<file> the graphics count as busy with the
/// window's own small pictures from the start until that file is there, and the renderer waits for them as
/// it does for real ones: for a test that the window waits for none of them.
fn hold_aid(painter: &Painter) {
    let Some(until) = crate::testing_aids::var_os("SOFTPRESENTER_HOLD_WINDOW_PICTURES_UNTIL") else { return };
    let until = std::path::PathBuf::from(until);
    if until.exists() {
        return;
    }
    let held = painter.pretend_unfinished(2, 1);
    std::thread::spawn(move || {
        while !until.exists() {
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(held);
    });
}

/// The kinds of picture the window's painter draws.
#[derive(Clone, Copy)]
enum Kind {
    WaitingTile,
    Canvas,
    Preview,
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
    pictures: SlidePictures<wgpu::Texture>,
    /// The new thumbnails drawn in this frame, and the time they took.
    drawn_this_frame: usize,
    spent_this_frame: Duration,
    frame: u64,
    /// The two pictures the preview alternates between, and which one is in front.
    previews: [Option<(wgpu::Texture, egui::TextureId)>; 2],
    preview_front: usize,
    canvas: Option<(wgpu::Texture, egui::TextureId)>,
    /// A plain dark tile, shown for a media item whose picture is still being read.
    waiting: Option<(wgpu::Texture, egui::TextureId)>,
    /// The size thumbnails and the preview are drawn at now, and how many thumbnails are kept
    /// (see [`Thumbs::set_scale`]).
    thumb_size: (u32, u32),
    preview_size: (u32, u32),
    max_cached: usize,
    /// A thumbnail of the size before was shown in this frame, or a slide's is being worked
    /// out: the window is drawn again, so the new one is shown soon.
    stale_shown: bool,
    /// Who waits for a picture, the graphics being still at one before (see [`Thumbs::room_for`]).
    turns: Turns,
    /// What the preview and the canvas show, or nothing (see [`Thumbs::turn_for`]).
    big_shown: [Option<Big>; 2],
    /// The graphics were not found to have finished since they were asked for longer than a moment.
    busy: bool,
    /// When a late picture was last said in the log, and whether it says that they wait without end.
    late_said: Option<Instant>,
    waits_told: bool,
    /// The timers a thumbnail's boxes show the time of ([`crate::links::at_rest`]), and what
    /// that time was worked out from ([`crate::links::timers_said`]).
    timers: Vec<crate::timers::Timer>,
    timers_said: Option<u64>,
}

impl Thumbs {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Thumbs, String> {
        // The window's thread never waits for the graphics: they paint its pictures aside.
        let mut painter = Painter::new(device)?;
        painter.set_aside(true);
        hold_aid(&painter);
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
            previews: [None, None],
            preview_front: 0,
            canvas: None,
            waiting: None,
            thumb_size: (THUMB_W, THUMB_H),
            preview_size: (PREVIEW_W, PREVIEW_H),
            max_cached: MAX_CACHED,
            stale_shown: false,
            turns: Turns::default(),
            big_shown: [Some(Big::AudiencePreview), None],
            busy: false,
            late_said: None,
            waits_told: false,
            timers: Vec::new(),
            timers_said: None,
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
        let gone: Vec<Uuid> = self.pictures.cache.iter().filter(|(_, thumb)| thumb.timer).map(|(id, _)| *id).collect();
        for id in gone {
            self.forget(id);
        }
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

    /// True when a thumbnail of the size before was shown in this frame (see `set_scale`), or
    /// one is being worked out.
    pub fn stale_shown(&self) -> bool {
        self.stale_shown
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
        self.stale_shown = false;
        self.pictures.deferred = false;
        self.scenes.begin_frame();
    }

    /// Whether `who` may paint its picture now, with the window waiting for nothing: it is its turn, and the
    /// graphics have finished the one before, or do within what is left of the frame's [`FRAME_BUDGET`].
    /// Where they draw in software one can take them seconds, and waiting for it stood the whole window
    /// still. Who may not has a place in the line from now on ([`turns`]), and asks again when its turn is
    /// called ([`Thumbs::call_next`]). (Always, where the graphics work pictures out by themselves:
    /// `Painter::set_aside`.)
    pub fn room_for(&mut self, who: Who) -> bool {
        let may = self.turns.is_next(who) && self.room_soon();
        let now = Instant::now();
        if !may {
            self.turns.wait(who, self.frame, now);
        } else if let Some(since) = self.turns.took(who) {
            self.waits_told = false;
            self.say_late(now, since);
        }
        may
    }

    /// [`Thumbs::room_for`] one of the two large pictures, and what is shown in its place if not.
    pub fn turn_for(&mut self, of: Big) -> Turn {
        let canvas = matches!(of, Big::Canvas(..));
        let may = self.room_for(if canvas { Who::Canvas } else { Who::Preview });
        let shown = &mut self.big_shown[usize::from(canvas)];
        if may {
            *shown = Some(of);
            Turn::Paint
        } else if *shown == Some(of) {
            Turn::Stays
        } else {
            *shown = None;
            Turn::Blank
        }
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

    /// Says once whose turn it is, when somebody waits and there is room. Only asks, never waits.
    pub fn call_next(&mut self, now: Instant) -> Option<Who> {
        if !self.behind() {
            return None;
        }
        self.busy = !self.room();
        if !self.busy {
            return self.turns.call(now);
        }
        if !self.waits_told && self.turns.longest(now) >= STUCK {
            self.waits_told = true;
            crate::applog::problem("window", "The window's small pictures wait: the graphics are still at one of them");
        }
        None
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

    /// Paints on the window's thread, which the log names if it takes long.
    fn paint(
        &mut self,
        gpu: &Gpu,
        scene: &sp_render::vello::Scene,
        view: &wgpu::TextureView,
        (w, h): (u32, u32),
    ) -> Result<(), sp_render::PaintError> {
        let _stall = crate::stall::inside(crate::stall::Doing::Painting);
        self.painter.paint(&gpu.device, &gpu.queue, scene, view, w, h)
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
    pub fn get_in_version(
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

    /// The thumbnail kept under `key`, when there is one to show, without drawing anything.
    pub fn kept(&mut self, key: Uuid) -> Option<(egui::TextureId, bool)> {
        let thumb = self.pictures.cache.get_mut(&key)?;
        if thumb.outdated || thumb.failed.is_some_and(|at| at.elapsed() >= RETRY_AFTER) {
            return None;
        }
        thumb.last_used = self.frame;
        Some((thumb.id, thumb.overflow))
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
        if let Some((_, id)) = &self.waiting {
            return Some(*id);
        }
        if !self.room_for(Who::Tile(Uuid::nil())) {
            return None;
        }
        const W: u32 = 16;
        const H: u32 = 9;
        let texture = target_texture(&gpu.device, W, H);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let drawn = self.paint(gpu, &sp_render::vello::Scene::new(), &view, (W, H));
        self.note_drawn(Kind::WaitingTile, &drawn);
        drawn.ok()?;
        let id = egui_renderer.register_native_texture(&gpu.device, &view, wgpu::FilterMode::Linear);
        self.waiting = Some((texture, id));
        Some(id)
    }

    /// Has one thumbnail drawn again, for when a slide's words change, with the pictures of it
    /// in theme versions. Each is shown as it was until then.
    pub fn forget(&mut self, key: Uuid) {
        self.scenes.changed(key);
        for (_, thumb) in self.pictures.cache.iter_mut().filter(|(have, thumb)| **have == key || thumb.of == key) {
            thumb.outdated = true;
        }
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
        for thumb in self.pictures.cache.values_mut() {
            thumb.outdated = true;
        }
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
        let may_draw = may_begin_another(self.drawn_this_frame, self.spent_this_frame);
        let media = layers.media.filter(|_| live && layers.slide.is_none());
        let thumb_size = self.thumb_size;
        let kept = |thumb: &Thumb<wgpu::Texture>, may_draw: bool| {
            let retry = thumb.failed.is_some_and(|at| at.elapsed() >= RETRY_AFTER);
            let new_picture = media.is_some_and(|picture| thumb.media.as_ref().is_none_or(|old| !old.same_as(picture)));
            // Out of date, or of the size before: either is shown until it is drawn again.
            let resized = thumb.outdated || thumb.size != thumb_size;
            kept_thumb(live, (resized, new_picture), (thumb.failed.is_some(), retry), may_draw)
        };
        // Room is asked for only where one is to be painted.
        let stays = self.pictures.cache.get(&key).is_some_and(|thumb| matches!(kept(thumb, true), Kept::Shown { .. }));
        let may_draw = may_draw && (stays || self.room_for(Who::Tile(key)));
        if !may_draw && !stays {
            self.turns.still_waits(Who::Tile(key), self.frame);
        }
        if let Some(thumb) = self.pictures.cache.get_mut(&key) {
            match kept(thumb, may_draw) {
                Kept::Shown { stale } => {
                    thumb.last_used = self.frame;
                    self.stale_shown |= stale;
                    self.pictures.deferred |= stale;
                    return Some((thumb.id, thumb.overflow));
                }
                Kept::DrawnOver => {}
                // A slide's is shown until the new one is there.
                Kept::DrawnAgain if layers.slide.is_some() => {}
                Kept::DrawnAgain => {
                    if let Some(thumb) = self.pictures.cache.remove(&key) {
                        egui_renderer.free_texture(&thumb.id);
                    }
                }
            }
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
            self.pictures.deferred = true;
            self.stale_shown |= layers.slide.is_some();
            let old = self.pictures.cache.get_mut(&key)?;
            old.last_used = self.frame;
            return Some((old.id, old.overflow));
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
        let texture = target_texture(&gpu.device, w, h);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        // One that can't be drawn is kept blank (a new texture is clear), so the window doesn't
        // try again, and ask to be drawn again, on every frame.
        let painting = Instant::now();
        let drawn = self.paint(gpu, &built.scene, &view, (w, h));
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
        // An NDI tile that couldn't be drawn keeps its last picture.
        if drawn.is_err()
            && media.is_some()
            && let Some(thumb) = self.pictures.cache.get_mut(&key)
        {
            thumb.failed = Some(Instant::now());
            thumb.last_used = self.frame;
            return Some((thumb.id, thumb.overflow));
        }
        let failed = drawn.is_err().then(std::time::Instant::now);
        let overflow = built.overflow && failed.is_none();
        let id = egui_renderer.register_native_texture(&gpu.device, &view, wgpu::FilterMode::Linear);
        let pages = web_pages(layers.slide, theme);
        let thumb = Thumb {
            id,
            of,
            size: (w, h),
            overflow,
            last_used: self.frame,
            pages,
            pending_pictures,
            timer,
            failed,
            outdated,
            media: media.cloned(),
            _texture: texture,
        };
        if let Some(old) = self.pictures.cache.insert(key, thumb) {
            egui_renderer.free_texture(&old.id);
        }
        let ages: Vec<(Uuid, u64)> = self.pictures.cache.iter().map(|(id, thumb)| (*id, thumb.last_used)).collect();
        for old in to_evict(&ages, self.max_cached, self.frame) {
            if let Some(thumb) = self.pictures.cache.remove(&old) {
                egui_renderer.free_texture(&thumb.id);
            }
        }
        Some((id, overflow))
    }

    /// Draws a picture as a thumbnail is drawn, with the same painter and fonts, into a texture of
    /// its own that the window never shows and the cache never keeps: for Remote Control, which
    /// reads it back on its own thread. `None` when it couldn't be drawn, or the pending files
    /// when it must wait before the finished thumbnail can be sent and cached.
    /// Ask [`Thumbs::room_for`] first.
    pub fn draw_alone(
        &mut self,
        gpu: &Gpu,
        layers: &Layers,
        theme: &Theme,
    ) -> Result<Option<wgpu::Texture>, HashSet<String>> {
        let (built, pending) =
            sp_render::with_async_pictures(|| build_layers(&mut self.fonts, layers, theme, THUMB_W, THUMB_H));
        if !pending.is_empty() {
            return Err(pending);
        }
        let texture = target_texture(&gpu.device, THUMB_W, THUMB_H);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let drawn = self.paint(gpu, &built.scene, &view, (THUMB_W, THUMB_H));
        crate::gpu_finish::handed(&gpu.device, &gpu.queue, "a thumbnail");
        Ok(drawn.ok().map(|()| texture))
    }

    /// Has the thumbnails drawn without this picture drawn again. Returns whether the window's preview,
    /// canvas or any thumbnail was waiting for it.
    pub fn picture_read(&mut self, file: &str) -> (bool, bool, bool) {
        self.scenes.picture_read(file);
        self.pictures.picture_read(file)
    }

    /// Whether a capture still needs pictures for the preview, the canvas or the thumbnails.
    pub fn pictures_pending(&self) -> bool {
        self.pictures.pending()
    }

    /// Forgets the thumbnails that show a web page box whose address `shows` says yes to, so
    /// they are drawn again (with the page's picture in place of the placeholder).
    pub fn forget_showing(&mut self, shows: impl Fn(&str) -> bool) {
        self.scenes.page_changed(&shows);
        let gone: Vec<Uuid> = self
            .pictures
            .cache
            .iter()
            .filter(|(_, thumb)| thumb.pages.iter().any(|url| shows(url)))
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.forget(id);
        }
    }

    /// Forgets the thumbnails of slides that are no longer shown, for when another song is
    /// selected. `keep` says which ones to hold on to (the media bin's).
    pub fn clear_except(&mut self, egui_renderer: &mut egui_wgpu::Renderer, keep: impl Fn(&Uuid) -> bool) {
        self.scenes.clear_except(&keep);
        let gone: Vec<Uuid> = self.pictures.cache.keys().filter(|id| !keep(id)).copied().collect();
        for id in gone {
            if let Some(thumb) = self.pictures.cache.remove(&id) {
                egui_renderer.free_texture(&thumb.id);
            }
        }
    }

    /// Redraws the Edit view's large picture of the slide being edited and returns its texture.
    /// `backdrop` is what shows where the slide is see-through or plain black (`None`: as on a
    /// screen), and `media` the picture on the media layer, when the backdrop is that.
    /// Ask [`Thumbs::turn_for`] first.
    pub fn canvas(
        &mut self,
        gpu: &Gpu,
        egui_renderer: &mut egui_wgpu::Renderer,
        slide: &Slide,
        theme: &Theme,
        (backdrop, media): (Option<sp_render::EditorBackdrop>, Option<(&Picture, sp_model::ImageFit)>),
    ) -> Option<egui::TextureId> {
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
        self.pictures.canvas_pending = pending;
        sp_render::shade_empty_boxes(false);
        if self.canvas.is_none() {
            let texture = target_texture(&gpu.device, W, H);
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let id = egui_renderer.register_native_texture(&gpu.device, &view, wgpu::FilterMode::Linear);
            self.canvas = Some((texture, id));
        }
        let (texture, id) = self.canvas.as_ref()?;
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let id = *id;
        let drawn = self.paint(gpu, &built.scene, &view, (W, H));
        crate::gpu_finish::handed(&gpu.device, &gpu.queue, "a thumbnail");
        self.note_drawn(Kind::Canvas, &drawn);
        Some(id)
    }

    /// Draws the audience screen's picture for the preview. Returns it, and the picture that
    /// was there before, which is kept so the new one can fade in over it.
    /// If a stage layout shows an audience screen, that screen's layers are drawn first and
    /// shown in its place.
    /// Ask [`Thumbs::turn_for`] first.
    pub fn preview(
        &mut self,
        gpu: &Gpu,
        egui_renderer: &mut egui_wgpu::Renderer,
        layers: &Layers,
        theme: &Theme,
        screen: Option<(sp_model::Uuid, &Layers, &Theme)>,
    ) -> (Option<egui::TextureId>, Option<egui::TextureId>) {
        let (w, h) = self.preview_size;
        let (built, pending) = build_preview(&mut self.fonts, layers, theme, screen, (w, h));
        self.pictures.preview_pending = pending;
        let before = self.previews[self.preview_front].as_ref().map(|(_, id)| *id);
        // Draw into the picture that is not in front, then bring it to the front. One of the
        // size before (the window draws at another scale now) is made again at the new size;
        // it is the one not shown, so letting it go hides nothing.
        let back = 1 - self.preview_front;
        if let Some((texture, id)) = &self.previews[back]
            && (texture.width(), texture.height()) != (w, h)
        {
            egui_renderer.free_texture(id);
            self.previews[back] = None;
        }
        if self.previews[back].is_none() {
            let texture = target_texture(&gpu.device, w, h);
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let id = egui_renderer.register_native_texture(&gpu.device, &view, wgpu::FilterMode::Linear);
            self.previews[back] = Some((texture, id));
        }
        let Some((texture, id)) = self.previews[back].as_ref() else { return (before, None) };
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let id = *id;
        let drawn = self.paint(gpu, &built.scene, &view, (w, h));
        crate::gpu_finish::handed(&gpu.device, &gpu.queue, "a thumbnail");
        self.note_drawn(Kind::Preview, &drawn);
        self.preview_front = back;
        (Some(id), before)
    }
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

/// What becomes of a kept thumbnail this frame (see `kept_thumb`).
#[derive(Debug, PartialEq, Eq)]
enum Kept {
    /// Shown as it is; `stale` asks for the window to be drawn again soon, to draw it anew.
    Shown { stale: bool },
    /// Drawn anew now, and shown as it is until the new one takes its place.
    DrawnOver,
    /// Let go, and drawn anew now if there is time this frame.
    DrawnAgain,
}

/// What becomes of a kept thumbnail: the thumbnails' size changed, or an NDI tile's picture
/// (`resized`, `new_picture`); it couldn't be drawn, and may be tried again (`failed`,
/// `retry`); there is time to draw
/// another this frame (`may_draw`). An NDI tile (`live`) is drawn over its last picture, kept
/// meanwhile so it never blinks, and one that couldn't be drawn waits for its retry whatever
/// changed: its picture changes a few times a second. Any other is drawn again at once at a new
/// size, failed or not.
fn kept_thumb(live: bool, (resized, new_picture): (bool, bool), (failed, retry): (bool, bool), may_draw: bool) -> Kept {
    if live {
        let stale = resized || new_picture;
        if !may_draw || (!retry && (!stale || failed)) {
            Kept::Shown { stale: stale && !failed }
        } else {
            Kept::DrawnOver
        }
    } else if !retry && (!resized || !may_draw) {
        Kept::Shown { stale: resized }
    } else {
        Kept::DrawnAgain
    }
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
            assert!(thumbs.behind() && thumbs.call_next(Instant::now()).is_none());
        }
        assert_eq!(thumbs.painter.paints(), paints, "nothing more is asked of the graphics");
        // One drawn all the same (the start's first picture is) isn't waited for in vain.
        let picture = thumbs.draw_alone(&gpu, &Layers::default(), &theme);
        assert!(picture.is_ok_and(|drawn| drawn.is_some()));
        drop(stuck);
        let until = Instant::now() + Duration::from_secs(60);
        while thumbs.call_next(Instant::now()) != Some(Who::Tile(Uuid::nil())) {
            assert!(Instant::now() < until, "there is room again");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(thumbs.call_next(Instant::now()), None, "said once");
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
        let slide =
            |n: usize| Big::Canvas(sp_engine::SlideRef { presentation: 0, slide: n }, Uuid::from_u128(n as u128), None);
        assert_eq!(thumbs.turn_for(slide(1)), Turn::Paint, "nothing before it");
        let tile = |n: u128| Who::Tile(Uuid::from_u128(n));
        let mut had = Vec::new();
        let mut slow = Some(thumbs.painter.pretend_unfinished(0, 1));
        for round in 0..13 {
            thumbs.begin_frame();
            // Each asks, always in this order; the first to paint has the graphics busy for the rest.
            for name in ["preview", "live tile", "slide's tile", "canvas", "page", "deck"] {
                let may = match name {
                    "preview" | "canvas" => {
                        let of = if name == "canvas" { slide(2) } else { Big::StagePreview(None) };
                        let turn = thumbs.turn_for(of);
                        assert!(round > 0 || turn == Turn::Blank, "{name}: another's picture never stays");
                        turn == Turn::Paint
                    }
                    "live tile" => thumbs.room_for(tile(1)),
                    "slide's tile" => thumbs.room_for(tile(2)),
                    "page" => thumbs.room_for(Who::Page),
                    _ => thumbs.room_for(Who::Deck),
                };
                if may {
                    assert!(slow.is_none(), "{name} has the window wait");
                    slow = Some(thumbs.painter.pretend_unfinished(0, 1));
                    had.push(name);
                }
            }
            slow = None;
        }
        let kinds = |tile| ["preview", tile, "canvas", "page", "deck"];
        assert_eq!(had[..10], [kinds("live tile"), kinds("slide's tile")].concat(), "one each, in turn");
        // The same slide's picture as it was stays while its words change.
        slow = Some(thumbs.painter.pretend_unfinished(0, 1));
        assert_eq!((thumbs.turn_for(slide(2)), thumbs.turn_for(slide(3))), (Turn::Stays, Turn::Blank));
        assert_eq!(thumbs.turn_for(slide(2)), Turn::Blank, "gone is gone");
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
            assert!(thumbs.stale_shown() && thumbs.pictures_pending(), "the window is drawn again");
        }
        disk_answers.send(()).expect("its thread");
        let until = Instant::now() + Duration::from_secs(20);
        let mut first = None;
        while first.is_none() && Instant::now() < until {
            first = frame(&mut thumbs);
        }
        assert!(first.is_some());
        assert!(!thumbs.stale_shown() && !thumbs.pictures_pending(), "nothing more to come");
        // The slide's words change: the thumbnail there was stays, however long the new one takes.
        thumbs.forget(slide.id);
        for _ in 0..50 {
            assert_eq!(frame(&mut thumbs), first);
            assert!(thumbs.stale_shown() && thumbs.pictures_pending());
        }
        disk_answers.send(()).expect("its thread");
        while thumbs.stale_shown() && Instant::now() < until {
            assert!(frame(&mut thumbs).is_some(), "never a gap");
        }
        assert!(!thumbs.stale_shown() && !thumbs.pictures_pending(), "the new one is there");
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
    fn picture_read_invalidates_only_the_drawings_that_were_waiting() {
        let mut pictures = SlidePictures::new();
        let version = Uuid::new_v4();
        let slide = Uuid::new_v4();
        let unrelated = Uuid::new_v4();
        let thumb = |texture, of, files: &[&str]| Thumb {
            id: egui::TextureId::User(texture),
            of,
            size: (THUMB_W, THUMB_H),
            overflow: false,
            media: None,
            last_used: 0,
            pages: Vec::new(),
            pending_pictures: files.iter().map(|file| (*file).to_owned()).collect(),
            timer: false,
            failed: None,
            outdated: false,
            _texture: (),
        };
        pictures.cache.insert(slide, thumb(1, slide, &["clip.mp4", "photo.png"]));
        pictures.cache.insert(version, thumb(2, slide, &["clip.mp4"]));
        pictures.cache.insert(unrelated, thumb(3, unrelated, &["other.png"]));
        pictures.preview_pending.extend(["clip.mp4".to_owned(), "photo.png".to_owned()]);
        pictures.canvas_pending.insert("clip.mp4".to_owned());
        assert!(pictures.pending());

        assert_eq!(pictures.picture_read("missing.png"), (false, false, false));
        let outdated = |pictures: &SlidePictures<()>| {
            [slide, version, unrelated]
                .map(|key| pictures.cache.get(&key).expect("shown until it is drawn again").outdated)
        };
        assert_eq!(outdated(&pictures), [false; 3]);
        assert_eq!(pictures.picture_read("clip.mp4"), (true, true, true));
        assert_eq!(outdated(&pictures), [true, true, false]);
        assert_eq!(pictures.picture_read("clip.mp4"), (false, false, false));
        assert!(pictures.pending());
        assert_eq!(pictures.picture_read("photo.png"), (true, false, false));
        assert!(pictures.pending(), "the other thumbnail is still waiting");
        assert_eq!(pictures.picture_read("other.png"), (false, false, true));
        assert!(!pictures.pending());
    }

    #[test]
    fn capture_waits_for_each_slide_picture_and_thumbnails_deferred_to_another_frame() {
        let mut pictures: SlidePictures<()> = SlidePictures::new();
        pictures.preview_pending.insert("preview.mp4".to_owned());
        assert!(pictures.pending());
        pictures.preview_pending.clear();
        pictures.canvas_pending.insert("canvas.mp4".to_owned());
        assert!(pictures.pending());
        pictures.canvas_pending.clear();
        pictures.deferred = true;
        assert!(pictures.pending());
        pictures.deferred = false;
        assert!(!pictures.pending());
    }

    #[test]
    fn home_capture_waits_for_pending_slide_pictures() {
        let mut pictures = SlidePictures::new();
        let ready =
            |pictures: &SlidePictures<()>| crate::home_capture_ready(true, false, || pictures.pending(), true, true);
        assert!(ready(&pictures));

        pictures.preview_pending.insert("preview.mp4".to_owned());
        assert!(!ready(&pictures), "the preview is waiting for a picture");
        pictures.preview_pending.clear();

        pictures.canvas_pending.insert("canvas.mp4".to_owned());
        assert!(!ready(&pictures), "the canvas is waiting for a picture");
        pictures.canvas_pending.clear();

        let slide = Uuid::new_v4();
        pictures.cache.insert(
            slide,
            Thumb {
                id: egui::TextureId::User(1),
                of: slide,
                size: (THUMB_W, THUMB_H),
                overflow: false,
                media: None,
                last_used: 0,
                pages: Vec::new(),
                pending_pictures: HashSet::from(["thumbnail.mp4".to_owned()]),
                timer: false,
                failed: None,
                outdated: false,
                _texture: (),
            },
        );
        assert!(!ready(&pictures), "a thumbnail is waiting for a picture");
        pictures.cache.clear();

        pictures.deferred = true;
        assert!(!ready(&pictures), "a thumbnail was deferred to another frame");
        pictures.deferred = false;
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
    fn only_an_ndi_tile_that_could_not_be_drawn_waits_for_its_retry_at_a_new_size() {
        let (fresh, failed, retry) = ((false, false), (true, false), (true, true));
        let (resized, new_picture, same) = ((true, false), (false, true), (false, false));
        // A slide's or a picture's thumbnail that couldn't be drawn is drawn again at once at a
        // new size, as it always was; an NDI tile's waits for its retry, showing what it has.
        assert_eq!(kept_thumb(false, resized, failed, true), Kept::DrawnAgain);
        assert_eq!(kept_thumb(true, resized, failed, true), Kept::Shown { stale: false });
        assert_eq!(kept_thumb(true, new_picture, failed, true), Kept::Shown { stale: false });
        assert_eq!(kept_thumb(true, new_picture, retry, true), Kept::DrawnOver, "once it may be tried again");
        // An NDI tile's new picture is drawn over the one it shows; with no time left this
        // frame it shows that one, and the window is drawn again soon.
        assert_eq!(kept_thumb(true, new_picture, fresh, true), Kept::DrawnOver);
        assert_eq!(kept_thumb(true, new_picture, fresh, false), Kept::Shown { stale: true });
        assert_eq!(kept_thumb(true, same, fresh, true), Kept::Shown { stale: false });
        // The others as before: kept while nothing changed, stale with no time to draw it
        // anew, let go and drawn again at a new size or a retry.
        assert_eq!(kept_thumb(false, same, fresh, true), Kept::Shown { stale: false });
        assert_eq!(kept_thumb(false, resized, fresh, false), Kept::Shown { stale: true });
        assert_eq!(kept_thumb(false, resized, fresh, true), Kept::DrawnAgain);
        assert_eq!(kept_thumb(false, same, retry, true), Kept::DrawnAgain);
        assert_eq!(kept_thumb(false, same, retry, false), Kept::DrawnAgain, "no time: let go, drawn next frame");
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
