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
//!    takes ([`wait_after`]). The screens get theirs first, with what they showed, or with
//!    what was asked for meanwhile.
//!
//! The operator is told only if that takes longer than [`SAID_AFTER`], or if what is on screen
//! seems to be what loses the device (see [`TAKEN_OFF_AT`]).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::host::LoopWaker;
use crate::i18n::t;
use crate::output::OutputMsg;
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
    take_off: bool,
    /// The device lost was a real GPU's.
    real: bool,
    /// What the operator was told, to take back.
    said: Option<String>,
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

/// Says when this device is lost: the graphics library calls this once, on the thread whose
/// work found out, before that work fails, and keeps the errors that follow to itself.
pub(crate) fn watch(device: &wgpu::Device, wake: Option<LoopWaker>) {
    *WAKE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = wake;
    device.set_device_lost_callback(|reason, message| {
        // One let go here says so too, of itself.
        if reason != wgpu::DeviceLostReason::Destroyed {
            lost(&message);
        }
    });
}

static WAKE: Mutex<Option<LoopWaker>> = Mutex::new(None);

fn lost(message: &str) {
    sp_render::set_device_lost(true);
    applog::problem("gpu", &format!("The graphics device was lost ({message}): another is made"));
    if let Some(wake) = &*WAKE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
        let _ = wake.send_event(AppEvent::GraphicsLost);
    }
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
                return None;
            }
            self.let_go_of_graphics(now);
        }
        let running = self.running.as_mut()?;
        let away = running.graphics.away.as_mut()?;
        if away.said.is_none() && now.saturating_duration_since(away.since) >= SAID_AFTER {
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
        if !away.let_go(now) {
            return Some(now + Duration::from_millis(10));
        }
        if now < away.next {
            return Some(away.next);
        }
        away.tries += 1;
        let (since, tries) = (away.since, away.tries);
        match self.make_graphics_again() {
            Ok(drawn_with) => {
                let took = since.elapsed();
                applog::event(
                    "gpu",
                    &format!("The graphics are back after {} ms, at try {tries}: {drawn_with}", took.as_millis()),
                );
                reports::stats::event_ms("graphics_back", took.as_secs_f64() * 1000.0);
                None
            }
            Err(why) => {
                // Nothing is drawn with a device half taken up.
                sp_render::set_device_lost(true);
                applog::problem("gpu", &format!("No graphics device yet, at try {tries}: {why}"));
                let away = self.running.as_mut()?.graphics.away.as_mut()?;
                away.next = Instant::now() + wait_after(tries - 1);
                Some(away.next)
            }
        }
    }

    /// Lets go of everything made with the lost device.
    fn let_go_of_graphics(&mut self, now: Instant) {
        let Some(running) = self.running.as_mut() else { return };
        reports::stats::event("graphics_lost");
        let info = running.context.devices[running.device_id].adapter().get_info();
        let take_off = running.graphics.another(now);
        running.graphics.away = Some(Away {
            since: now,
            letting_go: running.output.as_ref().map(|output| (output.device_lost(), now)),
            tries: 0,
            next: now,
            take_off,
            real: !surface_setup::software_graphics(&info.name, info.device_type),
            said: None,
        });
        if let Some(shared) = self.remote.shared() {
            shared.set_preview_read(None);
        }
        let Some(running) = self.running.as_ref() else { return };
        let taken_up = stand_in(running.home_window.window().cloned()).and_then(|made| self.take_up(made, false));
        if let Err(why) = taken_up {
            // The lost one stays, and draws nothing either; DirectX 12 may not give another.
            applog::problem("gpu", &format!("The window has nothing to go on with meanwhile: {why}"));
        }
    }

    /// Makes a device as at the start and gives it to the screens and the window. Says what it
    /// is.
    fn make_graphics_again(&mut self) -> Result<String, String> {
        let running = self.running.as_ref().ok_or("the app has not started")?;
        let away = running.graphics.away.as_ref().ok_or("nothing was lost")?;
        let (real, since, take_off) = (away.real, away.since, away.take_off);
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
        device.on_uncaptured_error(Arc::new(|error| crate::graphics_error(&error.to_string())));
        watch(device, self.waker.clone());
        // The screens first: the audience is looking at them.
        let (device, queue) = (device.clone(), context.devices[device_id].queue.clone());
        if let Some(running) = self.running.as_mut()
            && let Some(output) = running.output.as_mut()
        {
            output.new_device(device, queue, take_off);
            for shown in running.screen_windows.iter_mut().filter(|shown| !shown.hidden) {
                shown.close_sent = None;
                let of = (shown.screen, shown.name.as_str());
                let on = (&shown.window, &shown.on);
                crate::add_surface(output, &context, device_id, of, on, &mut running.home_state.notices);
            }
        }
        if let Err(why) = self.take_up(Made { context, device_id, surface }, true) {
            // The screens have it already: they let go of it again.
            let running = self.running.as_mut().ok_or("the app has not started")?;
            let letting_go = running.output.as_ref().map(|output| (output.device_lost(), Instant::now()));
            if let Some(away) = running.graphics.away.as_mut() {
                away.letting_go = letting_go;
            }
            return Err(why);
        }
        self.remote_preview_source();
        let running = self.running.as_mut().ok_or("the app has not started")?;
        if let Some(words) = running.graphics.away.take().and_then(|away| away.said) {
            running.home_state.notices.withdraw(&words);
            if let Some(window) = running.home_window.window() {
                window.set_title("SoftPresenter");
            }
        }
        if software && real {
            running.home_state.notices.lasting_trouble(t(
                "notices.graphics.software",
                "The graphics card of this computer did not come back. SoftPresenter draws without it now, which is \
                 slower. When nothing is on screen, start SoftPresenter again.",
            ));
        }
        self.refresh_preview(false);
        crate::tell_of_gpu(&info);
        self.media_check.graphics.clone_from(&info.name);
        if let Some(running) = self.running.as_ref() {
            running.home_window.request_redraw();
        }
        Ok(format!("{} ({:?}, driver {} {})", info.name, info.backend, info.driver, info.driver_info))
    }

    /// Has the operator's window draw with this device, `for_real` or with a stand-in, and
    /// makes everything anew that it draws with.
    fn take_up(&mut self, made: Made, for_real: bool) -> Result<(), String> {
        let theme = self.theme.clone();
        let came = crate::window_picture_came(self.waker.clone());
        let running = self.running.as_mut().ok_or("the app has not started")?;
        let Made { context, device_id, surface } = made;
        let handle = &context.devices[device_id];
        let gpu = Gpu { device: handle.device.clone(), queue: handle.queue.clone() };
        let config = match (&surface, running.home_window.window(), &running.home_parts) {
            (Some(surface), Some(window), _) if for_real => {
                let size = window.inner_size();
                let size = (size.width, size.height);
                let format = crate::surface_format(surface, handle.adapter(), ("gpu", "the operator's window"), size)?;
                Some(crate::home_config(surface, handle.adapter(), format, size))
            }
            (Some(_), _, Some(parts)) => Some(parts.set_up.config().clone()),
            _ => None,
        };
        // (As at the start where there is no window.)
        let format = config.as_ref().map_or(wgpu::TextureFormat::Bgra8Unorm, |config| config.format);
        let mut renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        let mut thumbs = crate::thumbs::Thumbs::new(&gpu.device, &gpu.queue)?;
        thumbs.set_scale(running.picture_scale);
        let preview = match running.home_parts {
            Some(_) => thumbs.preview(&gpu, &mut renderer, &crate::Layers::default(), &theme, None).0,
            None => None,
        };
        let (textures, ids) = crate::live_preview_targets(&gpu, &mut renderer, running.picture_scale);
        // The toolkit sends the letters it has drawn once; the others it is asked for again.
        let letters = running.egui_ctx.fonts(|fonts| fonts.image());
        let letters = egui::epaint::ImageDelta::full(letters, egui::epaint::TextureAtlas::texture_options());
        renderer.update_texture(&gpu.device, &gpu.queue, egui::TextureId::default(), &letters);
        crate::logos::forget(&running.egui_ctx);
        let state = &mut running.home_state;
        state.backdrop_texture = None;
        state.canva.textures.clear();
        if let Some(look) = &mut state.voxlive.look {
            (look.texture, look.fresh) = (None, true);
        }
        // The surface before goes with what is replaced, before the new one is set up.
        let longest_side = gpu.device.limits().max_texture_dimension_2d;
        if let (Some(parts), Some(surface), Some(config)) = (running.home_parts.as_mut(), surface, config) {
            parts.next = surface_setup::window_pictures(surface, came);
            parts.set_up = surface_setup::SetUp::new(config, longest_side, Instant::now(), |config| {
                for_real && surface_setup::set_up(&gpu.device, parts.next.surface(), config)
            });
        }
        running.egui_renderer = renderer;
        running.thumbs = thumbs;
        running.preview = preview;
        (running.preview_before, running.live_preview_before, running.canvas) = (None, None, None);
        (running.canvas_for, running.canvas_look) = (None, None);
        running.live_textures = textures.clone();
        running.live_preview_ids = ids;
        running.gpu = gpu;
        running.device_id = device_id;
        running.context = context;
        if for_real && let Some(output) = running.output.as_mut() {
            output.send(OutputMsg::PreviewTargets(textures));
            output.window_painters_made();
        }
        Ok(())
    }
}

/// Whose work finds out that the device is lost, for the testing aid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The operator's window, as it is drawn.
    Window,
    /// The screens' thread, as a drawing of every screen begins.
    Screens,
}

/// How many new slides have been put on the screens (counted by their thread).
static SLIDES: AtomicUsize = AtomicUsize::new(0);

pub fn new_slide() {
    SLIDES.fetch_add(1, Ordering::Relaxed);
}

/// Testing aid: SOFTPRESENTER_LOSE_GPU=<place>@<slides> (several with `;` between) really loses
/// the graphics device, on the window's thread (`window`) or the screens' (`screens`), in its
/// first drawing after that many new slides have been put on screen. The device is destroyed,
/// and the loss told at once on that thread, as the graphics library tells one it finds; on
/// DirectX 12 the system itself is asked to remove the device (`ID3D12Device5::RemoveDevice`),
/// and the graphics library finds out by itself, as it does when a driver restarts. No driver
/// is reset and no other program notices.
fn asked(asked: &str) -> Option<Vec<(Place, usize)>> {
    let one = |one: &str| {
        let (place, slides) = one.trim().split_once('@')?;
        let place = match place.trim() {
            "window" => Place::Window,
            "screens" => Place::Screens,
            _ => return None,
        };
        Some((place, slides.trim().parse().ok()?))
    };
    asked.split(';').map(one).collect()
}

/// Loses the device here if the testing aid asks for it now.
pub fn aid(device: &wgpu::Device, place: Place) {
    /// What was asked for and is still to be done: whose device, and after how many slides.
    type Left = Mutex<Vec<(Place, usize)>>;
    static LEFT: std::sync::OnceLock<Option<Left>> = std::sync::OnceLock::new();
    let left = LEFT.get_or_init(|| {
        let asked = asked(&crate::testing_aids::var("SOFTPRESENTER_LOSE_GPU")?)?;
        Some(Mutex::new(asked))
    });
    let Some(left) = left else { return };
    {
        let mut left = left.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let slides = SLIDES.load(Ordering::Relaxed);
        let Some(at) = left.iter().position(|(whose, after)| *whose == place && *after <= slides) else { return };
        left.remove(at);
    }
    crate::applog::event("gpu", &format!("Testing aid: the graphics device is lost here ({place:?})"));
    #[cfg(windows)]
    if device.adapter_info().backend == wgpu::Backend::Dx12 {
        wgpu::hal::dx12::remove_device_at_next_submit();
        return;
    }
    device.destroy();
    lost("Testing aid");
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_device_is_tried_for_soon_at_first_and_never_given_up() {
        let waits: Vec<u128> = (0..8).map(|tries| wait_after(tries).as_millis()).collect();
        assert_eq!(waits, [250, 500, 1000, 2000, 4000, 8000, 8000, 8000]);
    }

    #[test]
    fn the_testing_aid_says_where_and_after_how_many_slides() {
        assert_eq!(asked("window@0"), Some(vec![(Place::Window, 0)]));
        assert_eq!(asked("screens@2; window@3"), Some(vec![(Place::Screens, 2), (Place::Window, 3)]));
        for bad in ["", "window", "screens@", "screens@x", "stage@1", "screens@1;"] {
            assert_eq!(asked(bad), None, "{bad:?}");
        }
    }
}
