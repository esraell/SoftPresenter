// Copyright 2022 the Vello Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Simple helpers for managing wgpu state and surfaces.

use std::{future::Future, task::Waker};

use wgpu::{
    Adapter, Device, Instance, Limits, Queue, Surface, SurfaceConfiguration, SurfaceTarget,
    Texture, TextureFormat, TextureView, util::TextureBlitter,
};

use crate::{Error, Result};

/// SoftPresenter: the caller's rule for an adapter's memory hints.
pub type MemoryHintsFor = Box<dyn Fn(wgpu::DeviceType) -> wgpu::MemoryHints + Send + Sync>;

/// Simple render context that maintains wgpu state for rendering the pipeline.
pub struct RenderContext {
    pub instance: Instance,
    pub devices: Vec<DeviceHandle>,
    /// SoftPresenter: the hints used when no per-adapter rule is set. Starts at wgpu's default.
    pub memory_hints: wgpu::MemoryHints,
    /// SoftPresenter: the optional rule applied to each adapter tried by `new_device_on`.
    pub memory_hints_for: Option<MemoryHintsFor>,
    /// SoftPresenter: each adapter that was tried and couldn't make a device, by name, with
    /// what the graphics library said (see `new_device_on`): upstream lets the reason go.
    pub refused: Vec<String>,
    /// SoftPresenter: when the adapters to make a device from had last been listed (or wgpu had
    /// made its own choice of one), for the app's log of how long each step of its start took.
    pub adapters_listed: Option<std::time::Instant>,
    /// SoftPresenter: the backends not started with the instance, to be started only if the
    /// ones that were give no real device (see `backends_to_start` and `choose_adapter`).
    later_backends: wgpu::Backends,
    /// SoftPresenter: true once the backends left for later have been started, whether or not
    /// the device then came from them: for the app's log.
    pub later_started: bool,
    /// SoftPresenter: every adapter the choice was made among, in the order they were to be
    /// tried, each with whether it can draw to the window asked for (one that can't is never
    /// tried): for the app's log. Where the choice is wgpu's own, only the one it chose.
    pub listed: Vec<(wgpu::AdapterInfo, bool)>,
    /// SoftPresenter: whether the next `device_for_window` tries software graphics before the
    /// usual choice (`software_first`).
    software_first: bool,
}

/// SoftPresenter: the environment variables with which a person chooses the graphics
/// themselves. With any of them set, the instance and the choice of adapter are wgpu's own.
const ASKED_BY: [&str; 3] = ["WGPU_BACKEND", "WGPU_ADAPTER_NAME", "WGPU_POWER_PREF"];

/// SoftPresenter: true when the person chose the graphics themselves (`ASKED_BY`).
pub fn asked_by_env() -> bool {
    ASKED_BY
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

/// SoftPresenter: the backends an instance is made with, and those left for later, started
/// only if the first give no real GPU's device (`choose_adapter`). On Windows, Vulkan and DirectX 12 come first and OpenGL
/// later: making an instance with OpenGL loads `opengl32.dll` and makes a WGL context at every
/// start, on PCs that then draw through Vulkan. Everywhere else, and wherever the person chose
/// the graphics themselves (`asked`: any of `WGPU_BACKEND`, `WGPU_ADAPTER_NAME`,
/// `WGPU_POWER_PREF`), all of wgpu's own (`from_env`: what `WGPU_BACKEND` names, or every
/// backend) are started at once and nothing is left for later, as before.
pub fn backends_to_start(
    windows: bool,
    asked: bool,
    from_env: Option<wgpu::Backends>,
) -> (wgpu::Backends, wgpu::Backends) {
    if windows && !asked {
        (
            wgpu::Backends::VULKAN | wgpu::Backends::DX12,
            wgpu::Backends::GL,
        )
    } else {
        (from_env.unwrap_or_default(), wgpu::Backends::empty())
    }
}

/// SoftPresenter: where an adapter of this kind, reached through this backend, comes among the
/// adapters to try (the smallest first; the sort keeps the system's order between equals):
///
/// 1. One that runs on the processor (`DeviceType::Cpu`: Windows' software graphics, Mesa's)
///    comes after every other, whatever its backend.
/// 2. One reached through OpenGL comes after every other that is left, whatever its kind:
///    OpenGL does not say what kind an adapter is, so the kind is a guess from its name
///    (software graphics shown through it can come out as `Other`, even as `IntegratedGpu`).
///    Such an adapter still comes before DirectX 12's own software graphics, which say what
///    they are, in this order: what keeps it behind them is `choose_adapter`, which knows
///    software graphics by their names too (`runs_on_processor`) and tries them last.
/// 3. Then by kind, as before: a discrete GPU, an integrated one, a virtual one, the others.
///    Nothing here knows how fast a card is: an old discrete card is still tried before a
///    newer integrated chip.
/// 4. Then by backend, as before: Metal, Vulkan, DirectX 12, OpenGL (the measurements are with
///    `adapters_to_try`).
pub fn adapter_order(kind: wgpu::DeviceType, backend: wgpu::Backend) -> (u8, u8, u8, u8) {
    use wgpu::{Backend, DeviceType};
    let on_processor = u8::from(kind == DeviceType::Cpu);
    let through_opengl = u8::from(backend == Backend::Gl);
    let kind = match kind {
        DeviceType::DiscreteGpu => 0,
        DeviceType::IntegratedGpu => 1,
        DeviceType::VirtualGpu => 2,
        DeviceType::Other => 3,
        DeviceType::Cpu => 4,
    };
    let backend = match backend {
        Backend::Metal => 0,
        Backend::Vulkan => 1,
        Backend::Dx12 => 2,
        Backend::Gl => 3,
        _ => 4,
    };
    (on_processor, through_opengl, kind, backend)
}

/// SoftPresenter: true for graphics that work every picture out on the processor: any wgpu
/// says are (`DeviceType::Cpu`), and those known by their names where OpenGL, which cannot say,
/// shows them as another kind (Windows' software graphics, Mesa's, SwiftShader).
pub fn runs_on_processor(name: &str, kind: wgpu::DeviceType) -> bool {
    let name = name.to_ascii_lowercase();
    kind == wgpu::DeviceType::Cpu
        || ["basic render driver", "llvmpipe", "softpipe", "swiftshader"]
            .iter()
            .any(|known| name.contains(known))
}

/// SoftPresenter: which adapter the device is made from, where some backends are started only
/// if they are needed (Windows: OpenGL, see `backends_to_start`). `first` are the adapters of
/// the backends started, in the order to try them (`adapter_order`), each with whether it runs
/// on the processor (`runs_on_processor`); `later` starts the other backends and lists theirs
/// the same way; `makes` asks an adapter for a device (the flag says it is one of `later`'s).
///
/// 1. A real GPU among `first`, the first that makes a device. `later` is never called then:
///    a PC with a working Vulkan or DirectX 12 driver never starts OpenGL.
/// 2. Else `later` is called, and a real GPU among its adapters is tried: a PC whose only
///    real driver is an OpenGL one draws with it, as it did when every backend was started.
/// 3. Else software graphics among `first` (Windows' own, through DirectX 12): also where
///    the OpenGL adapter was refused, as a chip without compute shaders is.
/// 4. Else software graphics among `later`'s.
///
/// What `makes` gave for the adapter chosen with whether it was one of `later`'s, or `None`
/// when no adapter made a device; and whether `later` was called.
pub fn choose_adapter<C, A, R>(
    state: &mut C,
    first: Vec<(A, bool)>,
    later: impl FnOnce(&mut C) -> Vec<(A, bool)>,
    mut makes: impl FnMut(&mut C, A, bool) -> Option<R>,
) -> (Option<(R, bool)>, bool) {
    let (software, real): (Vec<_>, Vec<_>) =
        first.into_iter().partition(|(_, on_processor)| *on_processor);
    for (adapter, _) in real {
        if let Some(made) = makes(state, adapter, false) {
            return (Some((made, false)), false);
        }
    }
    let (later_software, later_real): (Vec<_>, Vec<_>) = later(state)
        .into_iter()
        .partition(|(_, on_processor)| *on_processor);
    let rest = later_real
        .into_iter()
        .map(|(adapter, _)| (adapter, true))
        .chain(software.into_iter().map(|(adapter, _)| (adapter, false)))
        .chain(later_software.into_iter().map(|(adapter, _)| (adapter, true)));
    for (adapter, of_later) in rest {
        if let Some(made) = makes(state, adapter, of_later) {
            return (Some((made, of_later)), true);
        }
    }
    (None, true)
}

/// SoftPresenter: an instance's adapters in the order to try them (`adapter_order`), each with
/// whether it can draw to the window asked for.
async fn listed_in_order(
    instance: &Instance,
    compatible_surface: Option<&Surface<'_>>,
) -> Vec<(Adapter, bool)> {
    let mut adapters: Vec<(Adapter, bool)> = instance
        .enumerate_adapters(wgpu::Backends::all())
        .await
        .into_iter()
        .map(|adapter| {
            let draws = compatible_surface.is_none_or(|s| adapter.is_surface_supported(s));
            (adapter, draws)
        })
        .collect();
    adapters.sort_by_key(|(adapter, _)| {
        let info = adapter.get_info();
        adapter_order(info.device_type, info.backend)
    });
    adapters
}

/// SoftPresenter: what a future of the graphics library gives, waited for here. On a desktop
/// its futures (listing adapters, making a device) are ready when first asked; one that is
/// not is asked again until it is.
fn ready_now<F: Future>(future: F) -> F::Output {
    let mut context = std::task::Context::from_waker(Waker::noop());
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(given) = future.as_mut().poll(&mut context) {
            break given;
        }
        std::thread::yield_now();
    }
}

/// SoftPresenter: an instance with these backends, and wgpu's own flags and options.
fn instance_with(backends: wgpu::Backends) -> Instance {
    let flags = wgpu::InstanceFlags::from_build_config().with_env();
    let memory_budget_thresholds = wgpu::MemoryBudgetThresholds::default();
    let backend_options = wgpu::BackendOptions::from_env_or_default();
    Instance::new(wgpu::InstanceDescriptor {
        // TODO: consider allowing users to pass display handle when constructing a RenderContext
        display: None,
        backends,
        flags,
        memory_budget_thresholds,
        backend_options,
    })
}

pub struct DeviceHandle {
    adapter: Adapter,
    pub device: Device,
    pub queue: Queue,
    /// SoftPresenter: the hints passed when requesting this device, for the app's log.
    pub memory_hints: wgpu::MemoryHints,
    /// SoftPresenter: the device was made on the second pass, with lowered limits.
    pub lowered_limits: bool,
}

#[derive(Clone, Copy)]
enum LimitRequest {
    Full,
    Lowered,
}

impl RenderContext {
    #[expect(
        clippy::new_without_default,
        reason = "Creating a wgpu Instance is something which should only be done rarely"
    )]
    pub fn new() -> Self {
        // SoftPresenter: not every backend is started (`backends_to_start`).
        let (backends, later) =
            backends_to_start(cfg!(windows), asked_by_env(), wgpu::Backends::from_env());
        let mut context = Self::with_instance(instance_with(backends));
        context.later_backends = later;
        context
    }

    /// SoftPresenter: a device for a window, with the window's surface: `make` makes that
    /// surface from an instance, and is asked again if the backends left for later are started
    /// (`backends_to_start`), since a surface belongs to its instance. Where they are and the
    /// device comes from them, `instance` is the new one afterwards, and the surface given
    /// back is the one made from it. The choice is `choose_adapter`'s. `Ok(None)` when nothing
    /// could make a device (`refused` says what each adapter said); `Err` only when the first
    /// surface could not be made.
    pub fn device_for_window<'w>(
        &mut self,
        make: impl Fn(&Instance) -> std::result::Result<Surface<'w>, wgpu::CreateSurfaceError>,
    ) -> std::result::Result<Option<(Surface<'w>, usize)>, wgpu::CreateSurfaceError> {
        if std::mem::take(&mut self.software_first) {
            if let Some(made) = self.software_device(&make) {
                return Ok(Some(made));
            }
            // None here: the usual choice after all, from the start (`new`).
            let (backends, later) =
                backends_to_start(cfg!(windows), asked_by_env(), wgpu::Backends::from_env());
            self.instance = instance_with(backends);
            self.later_backends = later;
            self.listed.clear();
        }
        let surface = make(&self.instance)?;
        if self.later_backends.is_empty() {
            let id = ready_now(self.device(Some(&surface)));
            return Ok(id.map(|id| (surface, id)));
        }
        Ok(self
            .device_with_later(Some(surface), Some(&make))
            .and_then(|(surface, id)| Some((surface?, id))))
    }

    /// SoftPresenter: makes a device where some backends were left for later (Windows): from a
    /// real GPU of the backends started, else from a real GPU of the ones left, which are
    /// started only then, else from software graphics (`choose_adapter`). With a window, the
    /// surface that goes with the device is given back.
    fn device_with_later<'w>(
        &mut self,
        surface: Option<Surface<'w>>,
        make: Option<
            &dyn Fn(&Instance) -> std::result::Result<Surface<'w>, wgpu::CreateSurfaceError>,
        >,
    ) -> Option<(Option<Surface<'w>>, usize)> {
        struct State<'c, 'w> {
            context: &'c mut RenderContext,
            backends: wgpu::Backends,
            make: Option<
                &'c dyn Fn(
                    &Instance,
                )
                    -> std::result::Result<Surface<'w>, wgpu::CreateSurfaceError>,
            >,
            later: Option<(Instance, Option<Surface<'w>>)>,
        }
        /// Those that can draw to the window, each with whether it runs on the processor.
        fn to_try(listed: Vec<(Adapter, bool)>) -> Vec<(Adapter, bool)> {
            listed
                .into_iter()
                .filter(|(_, draws)| *draws)
                .map(|(adapter, _)| {
                    let info = adapter.get_info();
                    let on_processor = runs_on_processor(&info.name, info.device_type);
                    (adapter, on_processor)
                })
                .collect()
        }
        let first = ready_now(listed_in_order(&self.instance, surface.as_ref()));
        self.adapters_listed = Some(std::time::Instant::now());
        self.note_listed(&first);
        let backends = std::mem::replace(&mut self.later_backends, wgpu::Backends::empty());
        let mut state = State {
            context: self,
            backends,
            make,
            later: None,
        };
        // SoftPresenter: try full limits in the usual order, including the later backends
        // and software graphics. Save that order for a second pass only if they all refuse.
        let mut retry = Vec::new();
        let (made, started) = choose_adapter(
            &mut state,
            to_try(first),
            |state| {
                let instance = instance_with(state.backends);
                let surface = match state.make.map(|make| make(&instance)) {
                    None => None,
                    Some(Ok(surface)) => Some(surface),
                    Some(Err(error)) => {
                        // No surface, no adapter of these can draw to the window.
                        state.context.refused.push(format!("OpenGL: {error}"));
                        return Vec::new();
                    }
                };
                let listed = ready_now(listed_in_order(&instance, surface.as_ref()));
                state.context.note_listed(&listed);
                state.later = Some((instance, surface));
                to_try(listed)
            },
            |state, adapter, of_later| {
                let made = ready_now(state.context.new_device_on(&adapter, LimitRequest::Full));
                if made.is_none() {
                    retry.push((adapter, of_later));
                }
                made
            },
        );
        let made = made.or_else(|| {
            retry.into_iter().find_map(|(adapter, of_later)| {
                ready_now(state.context.new_device_on(&adapter, LimitRequest::Lowered))
                    .map(|id| (id, of_later))
            })
        });
        let later = state.later.take();
        self.later_started = started;
        match made? {
            (id, false) => Some((surface, id)),
            (id, true) => {
                let (instance, surface) = later?;
                self.instance = instance;
                Some((surface, id))
            }
        }
    }

    /// SoftPresenter: keeps the adapters just listed for the app's log (`listed`).
    fn note_listed(&mut self, listed: &[(Adapter, bool)]) {
        self.listed.extend(
            listed
                .iter()
                .map(|(adapter, draws)| (adapter.get_info(), *draws)),
        );
    }

    /// SoftPresenter: a context on an instance made elsewhere, with no device yet.
    pub fn with_instance(instance: Instance) -> Self {
        Self {
            instance,
            devices: Vec::new(),
            memory_hints: wgpu::MemoryHints::default(),
            memory_hints_for: None,
            refused: Vec::new(),
            adapters_listed: None,
            later_backends: wgpu::Backends::empty(),
            later_started: false,
            listed: Vec::new(),
            software_first: false,
        }
    }

    /// SoftPresenter: a context whose `device_for_window` tries software graphics (those that
    /// work every picture out on the processor) before anything else, for a computer whose own
    /// graphics just ended the program. On Windows only DirectX 12 is started for them, which
    /// has Windows' own: no Vulkan or OpenGL driver is loaded. Where there are none that make a
    /// device, the usual backends are started and the usual choice is made.
    pub fn software_first() -> Self {
        let backends = if cfg!(windows) {
            wgpu::Backends::DX12
        } else {
            wgpu::Backends::default()
        };
        let mut context = Self::with_instance(instance_with(backends));
        context.software_first = true;
        context
    }

    /// SoftPresenter: a device from the first software graphics of the instance that make one,
    /// with the window's surface; no other adapter is asked for a device.
    fn software_device<'w>(
        &mut self,
        make: &impl Fn(&Instance) -> std::result::Result<Surface<'w>, wgpu::CreateSurfaceError>,
    ) -> Option<(Surface<'w>, usize)> {
        let surface = match make(&self.instance) {
            Ok(surface) => surface,
            Err(error) => {
                self.refused.push(format!("software graphics: {error}"));
                return None;
            }
        };
        let listed = ready_now(listed_in_order(&self.instance, Some(&surface)));
        self.adapters_listed = Some(std::time::Instant::now());
        self.note_listed(&listed);
        for request in [LimitRequest::Full, LimitRequest::Lowered] {
            for (adapter, draws) in &listed {
                let info = adapter.get_info();
                if !draws || !runs_on_processor(&info.name, info.device_type) {
                    continue;
                }
                if let Some(id) = ready_now(self.new_device_on(adapter, request)) {
                    return Some((surface, id));
                }
            }
        }
        None
    }

    /// Creates a new surface for the specified window and dimensions.
    pub async fn create_surface<'w>(
        &mut self,
        window: impl Into<SurfaceTarget<'w>>,
        width: u32,
        height: u32,
        present_mode: wgpu::PresentMode,
    ) -> Result<RenderSurface<'w>> {
        self.create_render_surface(
            self.instance.create_surface(window.into())?,
            width,
            height,
            present_mode,
        )
        .await
    }

    /// Creates a new render surface for the specified window and dimensions.
    pub async fn create_render_surface<'w>(
        &mut self,
        surface: Surface<'w>,
        width: u32,
        height: u32,
        present_mode: wgpu::PresentMode,
    ) -> Result<RenderSurface<'w>> {
        let dev_id = self
            .device(Some(&surface))
            .await
            .ok_or(Error::NoCompatibleDevice)?;

        let device_handle = &self.devices[dev_id];
        let capabilities = surface.get_capabilities(&device_handle.adapter);
        let format = capabilities
            .formats
            .into_iter()
            .find(|it| matches!(it, TextureFormat::Rgba8Unorm | TextureFormat::Bgra8Unorm))
            .ok_or(Error::UnsupportedSurfaceFormat)?;

        let config = SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode,
            color_space: wgpu::SurfaceColorSpace::Auto,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
        };
        let (target_texture, target_view) = create_targets(width, height, &device_handle.device);
        let surface = RenderSurface {
            surface,
            config,
            dev_id,
            format,
            target_texture,
            target_view,
            blitter: TextureBlitter::new(&device_handle.device, format),
        };
        self.configure_surface(&surface);
        Ok(surface)
    }

    /// Resizes the surface to the new dimensions.
    ///
    /// # Panics
    ///
    /// If `width` or `height` is zero.
    pub fn resize_surface(&self, surface: &mut RenderSurface<'_>, width: u32, height: u32) {
        let (texture, view) = create_targets(width, height, &self.devices[surface.dev_id].device);
        // TODO: Use clever resize semantics to avoid thrashing the memory allocator during a resize
        // especially important on metal.
        surface.target_texture = texture;
        surface.target_view = view;
        surface.config.width = width;
        surface.config.height = height;
        self.configure_surface(surface);
    }

    pub fn set_present_mode(
        &self,
        surface: &mut RenderSurface<'_>,
        present_mode: wgpu::PresentMode,
    ) {
        surface.config.present_mode = present_mode;
        self.configure_surface(surface);
    }

    pub fn configure_surface(&self, surface: &RenderSurface<'_>) {
        let device = &self.devices[surface.dev_id].device;
        surface.surface.configure(device, &surface.config);
    }

    /// Finds or creates a compatible device handle id.
    pub async fn device(&mut self, compatible_surface: Option<&Surface<'_>>) -> Option<usize> {
        let compatible = match compatible_surface {
            Some(s) => self
                .devices
                .iter()
                .enumerate()
                .find(|(_, d)| d.adapter.is_surface_supported(s))
                .map(|(i, _)| i),
            None => (!self.devices.is_empty()).then_some(0),
        };
        if compatible.is_none() {
            // SoftPresenter: with no window to draw to, the backends left for later can be
            // started here. With one, its surface belongs to the instance, so only
            // `device_for_window`, which can make the surface again, starts them.
            if compatible_surface.is_none() && !self.later_backends.is_empty() {
                return self.device_with_later(None, None).map(|(_, id)| id);
            }
            return self.new_device(compatible_surface).await;
        }
        compatible
    }

    /// Creates a compatible device handle id.
    async fn new_device(&mut self, compatible_surface: Option<&Surface<'_>>) -> Option<usize> {
        let adapters = self.adapters_to_try(compatible_surface).await;
        self.adapters_listed = Some(std::time::Instant::now());
        // SoftPresenter: every adapter gets the full request before any gets lowered limits.
        for request in [LimitRequest::Full, LimitRequest::Lowered] {
            for adapter in &adapters {
                if let Some(id) = self.new_device_on(adapter, request).await {
                    return Some(id);
                }
            }
        }
        None
    }

    /// SoftPresenter: the adapters to make a device from, best first, each to be tried if the
    /// one before it can't make one. wgpu's own choice is kept on a Mac and on Linux, and
    /// everywhere when the person asks for something themselves (`WGPU_BACKEND`,
    /// `WGPU_ADAPTER_NAME` or `WGPU_POWER_PREF`). On Windows the choice is made here, so that it
    /// is never left to the order the system lists its graphics in (`adapter_order`): a discrete
    /// GPU, then an integrated one, then the others, each of those through Vulkan or DirectX 12
    /// before any through OpenGL, then one that runs on the processor; and within a kind
    /// Vulkan, then DirectX 12. On an Intel UHD 770 the same tests took 30 seconds
    /// through Vulkan and 235 through DirectX 12 in the signed-in user's session (20 and 72 in a
    /// service session). OpenGL's adapters are listed only once its backend has been started,
    /// which is when Vulkan and DirectX 12 have no real GPU that makes a device
    /// (`choose_adapter`, which lists and sorts as this does).
    async fn adapters_to_try(&mut self, compatible_surface: Option<&Surface<'_>>) -> Vec<Adapter> {
        let asked = asked_by_env();
        // Only Windows lists graphics in an order that cannot be relied on (Vulkan, DirectX 12
        // and OpenGL for one chip); a Mac and Linux keep wgpu's own choice.
        if asked || !cfg!(windows) {
            let chosen: Vec<Adapter> = wgpu::util::initialize_adapter_from_env_or_default(
                &self.instance,
                compatible_surface,
            )
            .await
            .into_iter()
            .collect();
            self.listed
                .extend(chosen.iter().map(|adapter| (adapter.get_info(), true)));
            return chosen;
        }
        let adapters = listed_in_order(&self.instance, compatible_surface).await;
        self.note_listed(&adapters);
        adapters
            .into_iter()
            .filter_map(|(adapter, draws)| draws.then_some(adapter))
            .collect()
    }

    /// Makes a device from this adapter and keeps it, or `None` if the adapter can't make one.
    async fn new_device_on(&mut self, adapter: &Adapter, request: LimitRequest) -> Option<usize> {
        let features = adapter.features();
        let limits = limits_to_ask(&adapter.limits(), request);
        let maybe_features = wgpu::Features::CLEAR_TEXTURE | wgpu::Features::PIPELINE_CACHE;
        #[cfg(feature = "wgpu-profiler")]
        let maybe_features = maybe_features | wgpu_profiler::GpuProfiler::ALL_WGPU_TIMER_FEATURES;

        // SoftPresenter: choose the hints for the adapter being tried and keep them for the log.
        let memory_hints = match &self.memory_hints_for {
            Some(hints_for) => hints_for(adapter.get_info().device_type),
            None => self.memory_hints.clone(),
        };
        let asked = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: None,
                required_features: features & maybe_features,
                required_limits: limits,
                memory_hints: memory_hints.clone(),
                ..Default::default()
            })
            .await;
        // SoftPresenter: why an adapter couldn't make a device is kept (`refused`).
        let (device, queue) = match asked {
            Ok(made) => made,
            Err(error) => {
                self.refused
                    .push(format!("{}: {error}", adapter.get_info().name));
                return None;
            }
        };
        let device_handle = DeviceHandle {
            adapter: adapter.clone(),
            device,
            queue,
            memory_hints,
            lowered_limits: matches!(request, LimitRequest::Lowered),
        };
        self.devices.push(device_handle);
        Some(self.devices.len() - 1)
    }
}

/// Vello uses a compute shader to render to the provided texture, which means that it can't bind the surface
/// texture in most cases.
///
/// Because of this, we need to create an "intermediate" texture which we render to, and then blit to the surface.
fn create_targets(width: u32, height: u32, device: &Device) -> (Texture, TextureView) {
    let mut usage = wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING;
    // Debug layers are drawn into the target with a render pass.
    if cfg!(feature = "debug_layers") {
        usage |= wgpu::TextureUsages::RENDER_ATTACHMENT;
    }
    let target_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        usage,
        format: TextureFormat::Rgba8Unorm,
        view_formats: &[],
    });
    let target_view = target_texture.create_view(&wgpu::TextureViewDescriptor::default());
    (target_texture, target_view)
}

impl DeviceHandle {
    /// Returns the adapter associated with the device.
    pub fn adapter(&self) -> &Adapter {
        &self.adapter
    }
}

/// Combination of surface and its configuration.
pub struct RenderSurface<'s> {
    pub surface: Surface<'s>,
    pub config: SurfaceConfiguration,
    pub dev_id: usize,
    pub format: TextureFormat,
    pub target_texture: Texture,
    pub target_view: TextureView,
    pub blitter: TextureBlitter,
}

impl std::fmt::Debug for RenderSurface<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderSurface")
            .field("surface", &self.surface)
            .field("config", &self.config)
            .field("dev_id", &self.dev_id)
            .field("format", &self.format)
            .field("target_texture", &self.target_texture)
            .field("target_view", &self.target_view)
            .field("blitter", &"(Not Debug)")
            .finish()
    }
}

/// Block on a future, polling the device as needed.
///
/// This will deadlock if the future is awaiting anything other than GPU progress.
#[cfg_attr(docsrs, doc(hidden))]
pub fn block_on_wgpu<F: Future>(device: &Device, fut: F) -> F::Output {
    if cfg!(target_arch = "wasm32") {
        panic!("Blocking can't work on WASM, so don't try");
    }
    let waker = Waker::noop();
    let mut context = std::task::Context::from_waker(waker);
    // Same logic as `pin_mut!` macro from `pin_utils`.
    let mut fut = std::pin::pin!(fut);
    loop {
        match fut.as_mut().poll(&mut context) {
            std::task::Poll::Pending => {
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            }
            std::task::Poll::Ready(item) => break item,
        }
    }
}

/// SoftPresenter: the limits a device is asked for, from what its adapter offers.
///
/// A heavy scene's scratch buffers can pass the default 128 MiB a stage may use of one buffer
/// (and 256 MiB a buffer may be), so those two are asked for as the GPU offers them, up to
/// 1 GiB. Nothing is allocated by asking.
///
/// The first pass keeps wgpu's defaults for everything else and asks for at least the default
/// buffer sizes. Only the second pass lowers limits to what the adapter offers. A Raspberry
/// Pi's GPU (V3D) offers textures of 4096 (the default is 8192), 4 colour attachments (8) and
/// 15 inter-stage variables (16), so it needs that second pass.
fn limits_to_ask(offered: &Limits, request: LimitRequest) -> Limits {
    let full = Limits {
        max_storage_buffer_binding_size: offered
            .max_storage_buffer_binding_size
            .clamp(128 << 20, 1 << 30),
        max_buffer_size: offered.max_buffer_size.clamp(256 << 20, 1 << 30),
        ..Limits::default()
    };
    match request {
        LimitRequest::Full => full,
        LimitRequest::Lowered => full.or_worse_values_from(offered),
    }
}

#[cfg(test)]
mod limits_tests {
    use super::*;

    /// An adapter that offers wgpu's defaults or more is asked as it always was: the defaults,
    /// with the two buffer sizes as large as it offers them, up to 1 GiB.
    #[test]
    fn an_adapter_with_the_defaults_or_more_is_asked_as_before() {
        let more = Limits {
            max_texture_dimension_2d: 16384,
            max_storage_buffer_binding_size: 2 << 30,
            max_buffer_size: 4 << 30,
            ..Limits::default()
        };
        let before = Limits {
            max_storage_buffer_binding_size: 1 << 30,
            max_buffer_size: 1 << 30,
            ..Limits::default()
        };
        for (offered, expected) in [(Limits::default(), Limits::default()), (more, before)] {
            for request in [LimitRequest::Full, LimitRequest::Lowered] {
                let asked = limits_to_ask(&offered, request);
                assert_eq!(asked, expected);
                // Nothing of the request is more than the adapter offers.
                let mut over = Vec::new();
                asked.check_limits_with_fail_fn(&offered, false, |name, _, _| over.push(name));
                assert!(over.is_empty(), "{over:?}");
            }
        }
    }

    /// Only the second pass lowers the request for an adapter such as the Raspberry Pi's V3D.
    #[test]
    fn what_an_adapter_offers_less_of_is_lowered_only_on_the_second_pass() {
        let offered = Limits {
            max_texture_dimension_1d: 4096,
            max_texture_dimension_2d: 4096,
            max_color_attachments: 4,
            max_inter_stage_shader_variables: 15,
            ..Limits::default()
        };
        let full = limits_to_ask(&offered, LimitRequest::Full);
        assert_eq!(full, Limits::default());
        let mut over = Vec::new();
        full.check_limits_with_fail_fn(&offered, false, |name, _, _| over.push(name));
        assert!(!over.is_empty(), "the full request should be refused");

        let asked = limits_to_ask(&offered, LimitRequest::Lowered);
        assert_eq!(asked.max_texture_dimension_2d, 4096);
        assert_eq!(asked.max_texture_dimension_1d, 4096);
        assert_eq!(asked.max_color_attachments, 4);
        assert_eq!(asked.max_inter_stage_shader_variables, 15);
        let mut over = Vec::new();
        asked.check_limits_with_fail_fn(&offered, false, |name, _, _| over.push(name));
        assert!(over.is_empty(), "{over:?}");
        // What it offers as the defaults stays the default.
        assert_eq!(asked.max_bind_groups, Limits::default().max_bind_groups);
    }
}
