//! A graphics device that is lost: the driver was restarted, updated or stopped answering, a
//! laptop changed cards, or the card was taken away. Nothing can be drawn with it any more, and
//! everything made with it (every texture, every window's surface) goes with it.
//!
//! The app then makes another by itself. In order:
//!
//! 1. The graphics library says so ([`watch`]), on the thread whose work found out. From then
//!    on nothing is drawn (`sp_render::unless_lost`), and the window's thread is woken.
//! 2. Everything made with the device is let go, by the screens' thread (which says when:
//!    `OutputHandle::device_lost`) and by the window's, before another is made: DirectX 12
//!    gives the removed device again as long as anything holds it, and a window takes one
//!    surface at a time. NDI sources and DeckLink outputs stay, and go on sending their last picture. The
//!    operator's window goes on with a stand-in that draws nothing ([`stand_in`]), so that the
//!    keys, `sp` and the phone remote work as ever; what they change is shown when the screens
//!    are back.
//! 3. A device is made as at the start, at once and then again after a while for as long as it
//!    takes ([`next_try`]). The screens get theirs first, with what they showed, or with
//!    what was asked for meanwhile. The graphics are back once the screens can draw; a device
//!    lost before that, or one they can't draw with, is a try that came to nothing.
//!
//! The operator is told only if that takes longer than [`SAID_AFTER`], if the device is lost again
//! and again (`Graphics::wait_for_loss`), or if what is on screen
//! seems to be what loses the device (see [`TAKEN_OFF_AT`]).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::host::LoopWaker;
use crate::i18n::t;
use crate::output::{OutputMsg, Waker, wake};
use crate::{App, AppEvent, Gpu, applog, reports, surface_setup};

/// How long the graphics may be away before the operator is told.
const SAID_AFTER: Duration = Duration::from_secs(5);

/// How long the screens' thread is given to let go of what it made with the lost device before
/// another is made all the same.
const LET_GO_WITHIN: Duration = Duration::from_secs(5);

/// How long a computer that drew with a real GPU is given to have one again before its software
/// graphics are taken: a driver that restarts is away for a moment.
const REAL_WITHIN: Duration = Duration::from_secs(10);

/// This many losses within [`TAKEN_OFF_WITHIN`] and what is on screen is taken off with the
/// last, as after panics of the screens' thread (`output::Restarts`): it is most likely what
/// loses the device, and would again.
const TAKEN_OFF_AT: usize = 3;
const TAKEN_OFF_WITHIN: Duration = Duration::from_secs(60);

/// What the window's thread keeps of losses.
#[derive(Default)]
pub struct Graphics {
    /// The device is lost, and no other is there yet.
    away: Option<Away>,
    /// The losses lately.
    lately: Vec<Instant>,
}

impl Graphics {
    pub fn away(&self) -> bool {
        self.away.is_some()
    }

    /// How long to wait before another device is made for the loss just noted: not at all, but for
    /// a card that is lost each time it is back, which is also when the operator is told at once.
    /// Each round makes the device and every painter on the window's thread, and begins a time
    /// away anew, so [`SAID_AFTER`] would never come.
    fn wait_for_loss(&self) -> Option<Duration> {
        self.lately.len().checked_sub(TAKEN_OFF_AT).map(|more| wait_after(more as u32))
    }

    /// Notes a loss, and says whether what is on screen is to be taken off with it.
    fn another(&mut self, now: Instant) -> bool {
        self.lately.retain(|at| now.saturating_duration_since(*at) < TAKEN_OFF_WITHIN);
        self.lately.push(now);
        self.lately.len() >= TAKEN_OFF_AT
    }
}

struct Away {
    since: Instant,
    /// Until the screens' thread has let go of the lost device.
    letting_go: Option<(Receiver<()>, Instant)>,
    tries: u32,
    next: Instant,
    /// The operator is told without waiting for [`SAID_AFTER`].
    tell: bool,
    take_off: bool,
    /// The device lost was a real GPU's.
    real: bool,
    /// What the operator was told, to take back.
    said: Option<String>,
    /// The device made, until the screens can draw with it.
    made: Option<Back>,
}

/// A device that has been made, and that the window draws with already.
struct Back {
    /// Whether the screens can, from their thread (`None` with no such thread).
    screens: Option<Receiver<bool>>,
    drawn_with: String,
    software: bool,
}

impl Away {
    /// Whether the screens' thread has let go, or has had long enough.
    fn let_go(&mut self, now: Instant) -> bool {
        let Some((gone, since)) = &self.letting_go else { return true };
        let waits = matches!(gone.try_recv(), Err(TryRecvError::Empty));
        if waits && now.saturating_duration_since(*since) < LET_GO_WITHIN {
            return false;
        }
        if waits {
            applog::problem(
                "gpu",
                "The screens' thread still holds the lost graphics device; another is made all the same",
            );
        }
        self.letting_go = None;
        true
    }
}

/// How long after a try that made no device the next one is made.
fn wait_after(tries: u32) -> Duration {
    Duration::from_millis(250 << tries.min(5))
}

/// When the next try is made after this many: after a while, but not later than software
/// graphics are taken, on a computer that had a `real` GPU.
fn next_try(now: Instant, since: Instant, tries: u32, real: bool) -> Instant {
    let next = now + wait_after(tries.saturating_sub(1));
    let any = since + REAL_WITHIN;
    if real && now < any { next.min(any) } else { next }
}

/// Listens for this device's errors, and says when it is lost: the graphics library calls that once,
/// on the thread whose work found out, before that work fails, and keeps the errors of the loss
/// itself to itself. That may be the screens' thread, so the window is woken by a thread of its own
/// (`output::wake`). Called as soon as the device is made.
pub(crate) fn watch(device: &wgpu::Device, waker: Option<LoopWaker>) {
    // By default a graphics error ends the program; in a service it is better to say so and carry on.
    let (lost_since, said) = (sp_render::lost_from_now_on(), AtomicBool::new(false));
    device.on_uncaptured_error(Arc::new(move |error| {
        // What another thread made just as the device went can't be used, and each use of it is an
        // error of its own, until that thread comes to stop: the loss, which the log has been told.
        // Said once of a device, so that nothing of it is hidden; an error from before the loss, or
        // of any other device, is one as ever.
        if !lost_since() {
            crate::graphics_error(&error.to_string());
        } else if !said.swap(true, Ordering::Relaxed) {
            let error = error.to_string().split_whitespace().collect::<Vec<_>>().join(" ");
            applog::event("gpu", &format!("Work met the loss of the graphics device, and is done anew: {error}"));
        }
    }));
    WINDOW.woken_by(waker.map(|waker| {
        let waker = Mutex::new(waker);
        let post: Waker = Arc::new(move || {
            if let Ok(waker) = waker.lock() {
                let _ = waker.send_event(AppEvent::GraphicsLost);
            }
        });
        post
    }));
    device.set_device_lost_callback(|reason, message| {
        // One let go here says so too, of itself.
        if reason != wgpu::DeviceLostReason::Destroyed {
            lost(&message);
        }
    });
}

static WINDOW: Window = Window(Mutex::new(None));

/// What wakes the window's thread when the device is lost, never holding up the thread that says so.
struct Window(Mutex<Option<Waker>>);

impl Window {
    /// From now on `post` wakes it, called on a thread of its own. The thread for the one before
    /// ends.
    fn woken_by(&self, post: Option<Waker>) {
        let waker = post.map(wake::on_its_own_thread);
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = waker;
    }

    fn wake(&self) {
        if let Some(wake) = &*self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
            wake();
        }
    }
}

fn lost(message: &str) {
    sp_render::set_device_lost(true);
    applog::problem("gpu", &format!("The graphics device was lost ({message}): another is made"));
    WINDOW.wake();
}

/// Graphics that draw nothing, for the operator's window to go on with while there are none: a
/// device of the graphics library's own that does no work, so that nothing else in the app has to
/// ask whether there is one.
fn stand_in(window: Option<Arc<winit::window::Window>>) -> Result<Made, String> {
    let mut backend_options = wgpu::BackendOptions::default();
    backend_options.noop.enable = true;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::NOOP,
        backend_options,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let surface = window.map(|window| instance.create_surface(window)).transpose().map_err(|e| e.to_string())?;
    let mut context = crate::RenderContext::with_instance(instance);
    let device_id = pollster::block_on(context.device(None)).ok_or_else(|| context.refused.join("; "))?;
    Ok(Made { context, device_id, surface })
}

/// A device, and the operator's window's surface made for it (none in a screens-only copy).
struct Made {
    context: crate::RenderContext,
    device_id: usize,
    surface: Option<wgpu::Surface<'static>>,
}

impl App {
    /// Whether the graphics device is lost and no other is there yet.
    pub(crate) fn graphics_away(&self) -> bool {
        self.running.as_ref().is_some_and(|running| running.graphics.away())
    }

    /// Looks whether the graphics device was lost, and does the next step to another. Called
    /// each time the loop is about to wait; says when it is to be called again.
    pub(crate) fn tend_graphics(&mut self) -> Option<Instant> {
        if self.stopping_output.is_some() {
            return None;
        }
        let now = Instant::now();
        let running = self.running.as_mut()?;
        if running.graphics.away.is_none() {
            if !sp_render::device_lost() {
                return self.surfaces_owed(now);
            }
            reports::stats::event("graphics_lost");
            let info = running.context.devices[running.device_id].adapter().get_info();
            let take_off = running.graphics.another(now);
            let again_and_again = running.graphics.wait_for_loss();
            running.graphics.away = Some(Away {
                since: now,
                letting_go: None,
                tries: 0,
                next: now + again_and_again.unwrap_or_default(),
                tell: again_and_again.is_some(),
                take_off,
                real: !surface_setup::software_graphics(&info.name, info.device_type),
                said: None,
                made: None,
            });
            self.let_go_of_graphics(now);
        }
        let running = self.running.as_mut()?;
        let away = running.graphics.away.as_mut()?;
        if away.said.is_none() && (away.tell || now.saturating_duration_since(away.since) >= SAID_AFTER) {
            let words = t(
                "notices.graphics.away",
                "The graphics of this computer stopped working. SoftPresenter keeps trying to bring the screens back.",
            );
            applog::problem("gpu", "The graphics have not come back yet; the operator is told");
            running.home_state.notices.lasting_trouble(words);
            // The window can't draw the notice: its title says it.
            if let Some(window) = running.home_window.window() {
                window.set_title(words);
            }
            away.said = Some(words.to_owned());
        }
        if let Some(made) = &away.made {
            if sp_render::device_lost() {
                let take_off = running.graphics.another(now);
                running.graphics.away.as_mut()?.take_off |= take_off;
                return self.no_graphics_yet("the new device was lost too");
            }
            let screens = made.screens.as_ref().map(Receiver::try_recv);
            return match screens {
                Some(Err(TryRecvError::Empty)) => Some(now + Duration::from_millis(10)),
                Some(Ok(false)) => self.no_graphics_yet("the screens can't draw with it"),
                // (A thread that has ended or draws no more has said so itself.)
                None | Some(Ok(true) | Err(TryRecvError::Disconnected)) => {
                    self.graphics_are_back();
                    None
                }
            };
        }
        if !away.let_go(now) {
            return Some(now + Duration::from_millis(10));
        }
        if now < away.next {
            return Some(away.next);
        }
        away.tries += 1;
        match self.make_graphics_again() {
            Ok(made) => {
                self.running.as_mut()?.graphics.away.as_mut()?.made = Some(made);
                Some(now)
            }
            Err(why) => self.no_graphics_yet(&why),
        }
    }

    /// A try came to nothing: whatever it made is let go of again. Says when the next is made.
    fn no_graphics_yet(&mut self, why: &str) -> Option<Instant> {
        // Nothing is drawn with a device half taken up.
        sp_render::set_device_lost(true);
        let now = Instant::now();
        let away = self.running.as_mut()?.graphics.away.as_mut()?;
        applog::problem("gpu", &format!("No graphics device yet, at try {}: {why}", away.tries));
        away.next = next_try(now, away.since, away.tries, away.real);
        away.made = None;
        self.let_go_of_graphics(now);
        Some(now + Duration::from_millis(10))
    }

    /// The screens draw again.
    fn graphics_are_back(&mut self) {
        let Some(running) = self.running.as_mut() else { return };
        let Some(away) = running.graphics.away.take() else { return };
        let Some(made) = away.made else { return };
        let took = away.since.elapsed();
        applog::event(
            "gpu",
            &format!("The graphics are back after {} ms, at try {}: {}", took.as_millis(), away.tries, made.drawn_with),
        );
        reports::stats::event_ms("graphics_back", took.as_secs_f64() * 1000.0);
        if let Some(words) = away.said {
            running.home_state.notices.withdraw(&words);
            if let Some(window) = running.home_window.window() {
                window.set_title("SoftPresenter");
            }
        }
        if made.software && away.real {
            running.home_state.notices.lasting_trouble(t(
                "notices.graphics.software",
                "The graphics card of this computer did not come back. SoftPresenter draws without it now, which is \
                 slower. When nothing is on screen, start SoftPresenter again.",
            ));
        }
        // The displays may have changed meanwhile, which was not looked at.
        running.home_window.request_redraw();
    }

    /// Lets go of everything made with the lost device, or with one that came to nothing.
    fn let_go_of_graphics(&mut self, now: Instant) {
        if let Some(shared) = self.remote.shared() {
            shared.set_preview_read(None);
        }
        let Some(running) = self.running.as_mut() else { return };
        let letting_go = running.output.as_mut().map(|output| {
            // On OpenGL the thread may be waiting for the window's painters, which won't come.
            output.window_painters_made();
            (output.device_lost(), now)
        });
        if let Some(away) = running.graphics.away.as_mut() {
            away.letting_go = letting_go;
        }
        if running.context.devices[running.device_id].adapter().get_info().backend == wgpu::Backend::Noop {
            return;
        }
        let taken_up = stand_in(running.home_window.window().cloned()).and_then(|made| self.take_up(made, false));
        if let Err(why) = taken_up {
            // The lost one stays, and draws nothing either; DirectX 12 may not give another.
            applog::problem("gpu", &format!("The window has nothing to go on with meanwhile: {why}"));
        }
    }

    /// Makes a device as at the start and gives it to the screens and the window.
    fn make_graphics_again(&mut self) -> Result<Back, String> {
        let running = self.running.as_ref().ok_or("the app has not started")?;
        let away = running.graphics.away.as_ref().ok_or("nothing was lost")?;
        let (real, since, take_off) = (away.real, away.since, away.take_off);
        if since.elapsed() < kept_away() {
            return Err("the testing aid keeps them away".to_owned());
        }
        let window = running.home_window.window().cloned();
        // From here on the new device's own loss sets it again.
        sp_render::set_device_lost(false);
        let mut context =
            if self.software_first { crate::RenderContext::software_first() } else { crate::RenderContext::new() };
        context.memory_hints_for = Some(Box::new(crate::gpu_memory_hints()));
        let made = match &window {
            Some(window) => context
                .device_for_window(|instance| instance.create_surface(window.clone()))
                .map_err(|e| format!("the window has no surface: {e}"))?
                .map(|(surface, id)| (Some(surface), id)),
            None => pollster::block_on(context.device(None)).map(|id| (None, id)),
        };
        let Some((surface, device_id)) = made else {
            return Err(if context.refused.is_empty() { "none listed".to_owned() } else { context.refused.join("; ") });
        };
        let info = context.devices[device_id].adapter().get_info();
        let software = surface_setup::software_graphics(&info.name, info.device_type);
        if software && real && since.elapsed() < REAL_WITHIN {
            return Err(format!("only software graphics so far ({})", info.name));
        }
        let device = &context.devices[device_id].device;
        watch(device, self.waker.clone());
        // The screens first: the audience is looking at them.
        let (device, queue) = (device.clone(), context.devices[device_id].queue.clone());
        let mut screens = None;
        if let Some(running) = self.running.as_mut()
            && let Some(output) = running.output.as_mut()
        {
            screens = Some(output.new_device(device, queue, take_off));
            for shown in running.screen_windows.iter_mut().filter(|shown| !shown.hidden) {
                shown.close_sent = None;
                shown.give_surface(output, &context, device_id, &mut running.home_state.notices);
            }
        }
        self.take_up(Made { context, device_id, surface }, true)?;
        self.remote_preview_source();
        self.refresh_preview(crate::PreviewChange::AtOnce);
        crate::tell_of_gpu(&info);
        self.media_check.graphics.clone_from(&info.name);
        if let Some(running) = self.running.as_mut() {
            running.home_state.drawn_in_software = crate::no_graphics::software_drawing(software);
            running.home_window.request_redraw();
        }
        let drawn_with = format!("{} ({:?}, driver {} {})", info.name, info.backend, info.driver, info.driver_info);
        Ok(Back { screens, drawn_with, software })
    }

    /// Has the operator's window draw with this device, `for_real` or with a stand-in, and
    /// makes everything anew that it draws with. All of it is made before anything takes the
    /// place of what the window has: a device lost meanwhile leaves that as it was.
    fn take_up(&mut self, made: Made, for_real: bool) -> Result<(), String> {
        let theme = self.theme.clone();
        let came = crate::window_picture_came(self.waker.clone());
        let running = self.running.as_mut().ok_or("the app has not started")?;
        let Made { context, device_id, surface } = made;
        let handle = &context.devices[device_id];
        let gpu = Gpu { device: handle.device.clone(), queue: handle.queue.clone() };
        let make = || -> Result<_, String> {
            // (A copy that runs its screens only has no window, and so no surface.)
            let config = match (&surface, running.home_window.window(), &running.home_parts) {
                (Some(surface), Some(window), _) if for_real => {
                    let size = window.inner_size();
                    let size = (size.width, size.height);
                    let of = ("gpu", "the operator's window");
                    let format = crate::surface_format(surface, handle.adapter(), of, size)?;
                    Some(crate::home_config(surface, handle.adapter(), format, size))
                }
                (Some(_), _, Some(parts)) => Some(parts.set_up.config().clone()),
                _ => None,
            };
            // (As at the start where there is no window.)
            let format = config.as_ref().map_or(wgpu::TextureFormat::Bgra8Unorm, |config| config.format);
            let options = egui_wgpu::RendererOptions::default();
            let mut renderer = egui_wgpu::Renderer::new(&gpu.device, format, options);
            if for_real && goes_wrong("again") {
                lose(&gpu.device);
            }
            let mut thumbs = crate::thumbs::Thumbs::new(&gpu.device, &gpu.queue)?;
            thumbs.set_scale(running.picture_scale);
            if running.home_parts.is_some() {
                thumbs.first_preview(&gpu, &mut renderer, &theme);
            }
            let live = crate::live_preview_targets(&gpu, &mut renderer, running.picture_scale);
            // The toolkit sends the letters it has drawn once; the others it is asked for again.
            let letters = running.egui_ctx.fonts(|fonts| fonts.image());
            let letters = egui::epaint::ImageDelta::full(letters, egui::epaint::TextureAtlas::texture_options());
            renderer.update_texture(&gpu.device, &gpu.queue, egui::TextureId::default(), &letters);
            let longest_side = gpu.device.limits().max_texture_dimension_2d;
            let window = surface.zip(config).map(|(surface, config)| {
                let next = surface_setup::window_pictures(surface, handle.adapter(), came);
                // (A set-up refused because the window still has another surface is tried again.)
                let set_up = surface_setup::SetUp::new(config, longest_side, Instant::now(), |config| {
                    for_real && surface_setup::set_up(&gpu.device, next.surface(), config)
                });
                (next, set_up, crate::window_turn::Turn::new(&handle.adapter().get_info()))
            });
            Ok((renderer, thumbs, live, window))
        };
        // The stand-in is made while the device is lost.
        let made = if for_real { sp_render::unless_lost(make) } else { Some(make()) };
        let Some(made) = made.filter(|_| !for_real || !sp_render::device_lost()) else {
            return Err("the new device was lost too".to_owned());
        };
        let (renderer, thumbs, (textures, ids), window) = made?;
        crate::logos::forget(&running.egui_ctx);
        let state = &mut running.home_state;
        state.backdrop_texture = None;
        state.standing_in.iter_mut().for_each(crate::placing::StandIn::forget_texture);
        state.canva.textures.clear();
        if let Some(look) = &mut state.voxlive.look {
            (look.texture, look.fresh) = (None, true);
        }
        if let (Some(parts), Some((next, set_up, turn))) = (running.home_parts.as_mut(), window) {
            (parts.next, parts.set_up, parts.turn) = (next, set_up, turn);
        }
        running.egui_renderer = renderer;
        running.thumbs = thumbs;
        running.live_preview_before = None;
        running.live_textures = textures.clone();
        running.live_preview_ids = ids;
        running.gpu = gpu;
        running.device_id = device_id;
        running.context = context;
        if let Some(shared) = self.remote.shared() {
            shared.pictures.graphics_anew(Instant::now());
        }
        self.streamdeck.graphics_anew();
        if for_real && let Some(output) = running.output.as_mut() {
            output.send(OutputMsg::PreviewTargets(textures));
            output.window_painters_made();
        }
        Ok(())
    }

    /// Tries again for the surface of each screen's window that couldn't be given one. Says
    /// when the next try is due.
    fn surfaces_owed(&mut self, now: Instant) -> Option<Instant> {
        let running = self.running.as_mut()?;
        let output = running.output.as_ref()?;
        let mut next = None;
        for shown in running.screen_windows.iter_mut().filter(|shown| !shown.hidden) {
            if shown.surface_owed.as_ref().is_some_and(|(at, _)| *at <= now) {
                shown.give_surface(output, &running.context, running.device_id, &mut running.home_state.notices);
            }
            let due = shown.surface_owed.as_ref().map(|(at, _)| *at);
            next = due.into_iter().chain(next).min();
        }
        next
    }
}

/// Whose work finds out that the device is lost, for the testing aid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The operator's window, as it is drawn.
    Window,
    /// The screens' thread, as a drawing of every screen begins.
    Screens,
    /// The operator's window, with its next picture in hand: taken, and not shown yet. A driver
    /// that restarts is mostly found then, by the drawing's own work.
    WindowPicture,
    /// The screens' thread, with a window's next picture in hand.
    ScreensPicture,
}

/// How many new slides have been put on the screens (counted by their thread).
static SLIDES: AtomicUsize = AtomicUsize::new(0);

pub fn new_slide() {
    SLIDES.fetch_add(1, Ordering::Relaxed);
}

/// Testing aid: SOFTPRESENTER_LOSE_GPU=<place>@<slides> (several with `;` between) really loses
/// the graphics device, on the window's thread (`window`) or the screens' (`screens`), in its
/// first drawing after that many new slides have been put on screen; with `-picture` after the
/// place, once that drawing has a window's next picture in hand. The device is destroyed,
/// and the loss told at once on that thread, as the graphics library tells one it finds. In a
/// test build with the feature `remove-device`, on DirectX 12, the system itself is asked to
/// remove the device instead (`ID3D12Device5::RemoveDevice`), and the graphics library finds
/// out by itself, as it does when a driver restarts. No driver is reset and no other program
/// notices.
///
/// Further items make the way back go wrong, each once: `again` loses the new device too, as the
/// operator's window takes it up; `no-painter` has the screens' thread unable to make its painter
/// with it; `no-surface` has one screen's window refused a surface; `away:<ms>` has no device made
/// for that long.
#[derive(Debug, Default, PartialEq, Eq)]
struct Asked {
    losses: Vec<(Place, usize)>,
    wrong: Vec<String>,
    away: Duration,
}

fn asked(asked: &str) -> Option<Asked> {
    let mut all = Asked::default();
    for one in asked.split(';').map(str::trim) {
        if matches!(one, "again" | "no-painter" | "no-surface") {
            all.wrong.push(one.to_owned());
        } else if let Some(ms) = one.strip_prefix("away:") {
            all.away = Duration::from_millis(ms.parse().ok()?);
        } else {
            let (place, slides) = one.split_once('@')?;
            let place = match place.trim() {
                "window" => Place::Window,
                "screens" => Place::Screens,
                "window-picture" => Place::WindowPicture,
                "screens-picture" => Place::ScreensPicture,
                _ => return None,
            };
            all.losses.push((place, slides.trim().parse().ok()?));
        }
    }
    Some(all)
}

/// What was asked of the testing aid and is still to be done.
fn aid_left() -> Option<std::sync::MutexGuard<'static, Asked>> {
    static LEFT: std::sync::OnceLock<Option<Mutex<Asked>>> = std::sync::OnceLock::new();
    let left = LEFT.get_or_init(|| asked(&crate::testing_aids::var("SOFTPRESENTER_LOSE_GPU")?).map(Mutex::new));
    Some(left.as_ref()?.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

/// Whether this part of the way back is to go wrong now.
pub fn goes_wrong(what: &str) -> bool {
    let Some(mut left) = aid_left() else { return false };
    let Some(at) = left.wrong.iter().position(|asked| asked == what) else { return false };
    left.wrong.remove(at);
    applog::event("gpu", &format!("Testing aid: the way back goes wrong here ({what})"));
    true
}

fn kept_away() -> Duration {
    aid_left().map_or(Duration::ZERO, |left| left.away)
}

/// Loses the device here if the testing aid asks for it now.
pub fn aid(device: &wgpu::Device, place: Place) {
    {
        let Some(mut left) = aid_left() else { return };
        let slides = SLIDES.load(Ordering::Relaxed);
        let Some(at) = left.losses.iter().position(|(whose, after)| *whose == place && *after <= slides) else {
            return;
        };
        left.losses.remove(at);
    }
    crate::applog::event("gpu", &format!("Testing aid: the graphics device is lost here ({place:?})"));
    #[cfg(all(windows, feature = "remove-device"))]
    if device.adapter_info().backend == wgpu::Backend::Dx12 {
        wgpu::hal::dx12::remove_device_at_next_submit();
        return;
    }
    lose(device);
}

fn lose(device: &wgpu::Device) {
    device.destroy();
    lost("Testing aid");
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    /// The window's thread stands, and the call that wakes it with it: the thread that finds the
    /// device lost goes on, and so does the one that gives the next device its waker.
    #[test]
    fn a_loss_is_said_without_waiting_for_the_windows_thread() {
        const SOON: Duration = Duration::from_secs(10);
        let (begun, begins) = channel();
        let (let_go, held) = channel::<()>();
        let (begun, held) = (Mutex::new(begun), Mutex::new(held));
        let window = Arc::new(Window(Mutex::new(None)));
        window.woken_by(Some(Arc::new(move || {
            let _ = begun.lock().unwrap().send(());
            let _ = held.lock().unwrap().recv();
        })));
        let (done, went_on) = channel();
        let screens = window.clone();
        std::thread::spawn(move || {
            screens.wake();
            let _ = done.send(());
        });
        went_on.recv_timeout(SOON).expect("the thread that found the loss waits for nothing");
        begins.recv_timeout(SOON).expect("the window is woken, and that call stands");
        let (done, went_on) = channel();
        std::thread::spawn(move || {
            window.wake();
            window.woken_by(None);
            window.wake();
            let _ = done.send(());
        });
        went_on.recv_timeout(SOON).expect("nor does another loss, or the next device's waker");
        let_go.send(()).unwrap();
        begins.recv_timeout(SOON).expect("a loss said while the call stood is not forgotten");
        let_go.send(()).unwrap();
    }

    #[test]
    fn the_third_loss_within_a_minute_takes_off_what_is_on_screen() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut graphics = Graphics::default();
        assert!(!graphics.another(at(0)) && !graphics.another(at(30)), "twice may be the driver's own trouble");
        assert!(graphics.another(at(59)), "the third may well be what is shown");
        assert!(graphics.another(at(61)), "and the fourth, with two before it within the minute");
        assert!(!graphics.another(at(500)), "long over");
    }

    #[test]
    fn a_device_lost_each_time_it_is_back_is_waited_for_longer_and_longer() {
        let start = Instant::now();
        let mut graphics = Graphics::default();
        let waits: Vec<_> = (0..6)
            .map(|loss| {
                graphics.another(start + Duration::from_secs(loss));
                graphics.wait_for_loss().map(|wait| wait.as_millis())
            })
            .collect();
        assert_eq!(waits, [None, None, Some(250), Some(500), Some(1000), Some(2000)]);
        graphics.another(start + Duration::from_secs(500));
        assert_eq!(graphics.wait_for_loss(), None, "long over: at once again");
    }

    #[test]
    fn a_device_is_tried_for_soon_at_first_and_never_given_up() {
        let waits: Vec<u128> = (0..8).map(|tries| wait_after(tries).as_millis()).collect();
        assert_eq!(waits, [250, 500, 1000, 2000, 4000, 8000, 8000, 8000]);
    }

    #[test]
    fn software_graphics_are_tried_as_soon_as_they_are_taken() {
        let since = Instant::now();
        let at = |ms: u64| since + Duration::from_millis(ms);
        // The sixth try would come at 15.75 s: one is made at 10 s instead.
        assert_eq!(next_try(at(3750), since, 5, true), at(7750));
        assert_eq!(next_try(at(7750), since, 6, true), at(10_000));
        assert_eq!(next_try(at(10_000), since, 7, true), at(18_000), "and after that as before");
        assert_eq!(next_try(at(7750), since, 6, false), at(15_750), "software graphics were lost: taken at any time");
    }

    #[test]
    fn the_testing_aid_says_where_and_after_how_many_slides() {
        let losses = |text: &str| asked(text).map(|asked| asked.losses);
        assert_eq!(losses("window@0"), Some(vec![(Place::Window, 0)]));
        assert_eq!(losses("screens@2; window@3"), Some(vec![(Place::Screens, 2), (Place::Window, 3)]));
        let more = asked("screens@4;again;no-surface;away:6000").expect("the way back too");
        assert_eq!((more.wrong, more.away), (vec!["again".into(), "no-surface".into()], Duration::from_secs(6)));
        for bad in ["", "window", "screens@", "screens@x", "stage@1", "screens@1;", "away:x"] {
            assert_eq!(asked(bad), None, "{bad:?}");
        }
    }
}
