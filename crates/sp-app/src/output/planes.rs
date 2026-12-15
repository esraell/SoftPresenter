//! A screen shown on a display's own planes (`sp_kms`), on a box with no window system.
//!
//! Where the slides are painted on the processor (a Raspberry Pi), a picture goes from the
//! painter to the display with one copy and nothing on the GPU: its pixels are copied into a
//! buffer the display scans out. A fade between two such pictures is the two buffers on two
//! planes and a change of their alphas at each of the display's refreshes: no pixel is touched.
//!
//! Anything the planes can't show so is shown the way a window is: painted into the screen's
//! texture, which is then read back and shown whole on one plane, so the picture is always the
//! one a window would show. The log says why, once for each reason:
//! - the slides are painted on the GPU on this computer, or the processor's painter left this
//!   one to the GPU;
//! - a fade's two pictures are kept on the GPU, or its kind adds to them (through white);
//! - the display has no second plane, or the lower one's alpha can't be set;
//! - two slides fade over a playing video;
//! - the screen is see-through, or another screen shows its key.
//!
//! A commit is not made before the one before it has reached the display, which is what paces
//! a fade's steps to the display, as a window's next picture does.

use std::any::Any;
use std::sync::Arc;
use std::time::Instant;

use sp_model::Uuid;
use sp_render::{PaintError, Solid, SolidPass, target_texture, wgpu};

use super::{Draw, For, Held, Onto, Output, Part, Shown, Target, copies_preview};

/// A display's planes, as a screen is shown on them.
pub(super) struct OnPlanes {
    screen: sp_kms::Screen,
    /// See `Target::in_texture`.
    pub(super) in_texture: bool,
    /// What a see-through picture or a key is made solid in before it is read back.
    solid: Option<wgpu::Texture>,
    /// Why pictures were painted into a texture and read back, each said in the log once.
    said: Vec<&'static str>,
    /// The fade whose pictures the GPU was last handed (see `blend_on_planes`): the place of
    /// the picture it goes to.
    handed_over: usize,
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
                handed_over: 0,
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
        let shown = if see_through {
            Err("the screen is see-through")
        } else if has_keys {
            Err("another screen shows its key")
        } else {
            match draw {
                Draw::Scene(scene) => {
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
                Draw::Blend(from, to, weights) => self.blend_on_planes(index, from, to, *weights),
                Draw::Over(..) => Err("two slides fade over a playing video"),
            }
        };
        match shown {
            Ok(shown) => {
                // The display would not take it: tried again as a picture the GPU was too slow
                // with is, and said as one.
                let shown = shown.map_err(|e| match e.raw_os_error() {
                    Some(16) => PaintError::NotNow(format!("the display is still taking the picture before ({e})")),
                    _ => PaintError::Failed(format!("the display did not take the picture ({e})")),
                });
                self.round.note(&shown);
                Some(shown)
            }
            Err(why) => {
                let target = &mut self.targets[index];
                if (target.texture.width(), target.texture.height()) != (w, h) {
                    target.texture = target_texture(&self.device, w, h);
                }
                if let Onto::Planes(planes) = &mut target.onto
                    && !planes.said.contains(&why)
                {
                    planes.said.push(why);
                    crate::applog::event(
                        "output",
                        &format!(
                            "\"{}\": a picture is painted into a texture and read back for the display's planes, \
                             because {why}",
                            target.name
                        ),
                    );
                }
                None
            }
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
        // A fade's two pictures are written into textures too as it begins (`cache_sides`), for
        // a step the planes could not show. On this route nothing else hands the thread's work
        // to the GPU, which is also when the GPU lets go of what was dropped: so it is handed
        // over here, once for each fade. Left to wait, every fade's pictures stayed in the
        // GPU's memory (1.1 GB after 30 fades on a Raspberry Pi 5).
        let fade = Arc::as_ptr(&to_held).cast::<()>() as usize;
        if planes.handed_over != fade {
            planes.handed_over = fade;
            self.queue.submit([]);
        }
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
