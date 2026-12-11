// Copyright 2022 the Vello Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Simple helpers for managing wgpu state and surfaces.

use std::{future::Future, task::Waker};

use wgpu::{
    Adapter, Device, Instance, Limits, Queue, Surface, SurfaceConfiguration, SurfaceTarget,
    Texture, TextureFormat, TextureView, util::TextureBlitter,
};

use crate::{Error, Result};

/// Simple render context that maintains wgpu state for rendering the pipeline.
pub struct RenderContext {
    pub instance: Instance,
    pub devices: Vec<DeviceHandle>,
    /// SoftPresenter: how the devices made from now on hand out GPU memory: wgpu's default
    /// unless the caller sets another before asking for a device (see `new_device_on`).
    pub memory_hints: wgpu::MemoryHints,
    /// SoftPresenter: each adapter that was tried and couldn't make a device, by name, with
    /// what the graphics library said (see `new_device_on`): upstream lets the reason go.
    pub refused: Vec<String>,
    /// SoftPresenter: when the adapters to make a device from had last been listed (or wgpu had
    /// made its own choice of one), for the app's log of how long each step of its start took.
    pub adapters_listed: Option<std::time::Instant>,
    /// SoftPresenter: the backends not started with the instance, to be started only if the
    /// ones that were give no device (see `backends_to_start` and `start_later_backends`).
    later_backends: wgpu::Backends,
    /// SoftPresenter: every adapter the choice was made among, in the order they were to be
    /// tried, each with whether it can draw to the window asked for (one that can't is never
    /// tried): for the app's log. Where the choice is wgpu's own, only the one it chose.
    pub listed: Vec<(wgpu::AdapterInfo, bool)>,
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
/// only if the first give no device. On Windows, Vulkan and DirectX 12 come first and OpenGL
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
///    they are: what keeps it behind them is `backends_to_start`, which does not start OpenGL
///    while DirectX 12 gives a device.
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

    /// SoftPresenter: starts the backends left for later (`backends_to_start`) in place of the
    /// ones the instance was made with, when those gave no device. True when there were any:
    /// `instance` is then a new one, so a surface made from the one before must be made again
    /// from it before a device is asked for again. False when a device has been made, or
    /// nothing was left: nothing is changed then. `refused` keeps what was said before.
    pub fn start_later_backends(&mut self) -> bool {
        if self.later_backends.is_empty() || !self.devices.is_empty() {
            return false;
        }
        let backends = std::mem::replace(&mut self.later_backends, wgpu::Backends::empty());
        self.instance = instance_with(backends);
        true
    }

    /// SoftPresenter: a context on an instance made elsewhere, with no device yet.
    pub fn with_instance(instance: Instance) -> Self {
        Self {
            instance,
            devices: Vec::new(),
            memory_hints: wgpu::MemoryHints::default(),
            refused: Vec::new(),
            adapters_listed: None,
            later_backends: wgpu::Backends::empty(),
            listed: Vec::new(),
        }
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
            let made = self.new_device(compatible_surface).await;
            // SoftPresenter: with no window to draw to, the backends left for later are tried
            // here. With one, its surface belongs to the instance: the caller starts them
            // (`start_later_backends`), makes the surface again and asks again.
            if made.is_none() && compatible_surface.is_none() && self.start_later_backends() {
                return self.new_device(None).await;
            }
            return made;
        }
        compatible
    }

    /// Creates a compatible device handle id.
    async fn new_device(&mut self, compatible_surface: Option<&Surface<'_>>) -> Option<usize> {
        let adapters = self.adapters_to_try(compatible_surface).await;
        self.adapters_listed = Some(std::time::Instant::now());
        for adapter in adapters {
            if let Some(id) = self.new_device_on(adapter).await {
                return Some(id);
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
    /// which is after Vulkan and DirectX 12 gave no device (`backends_to_start`).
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
        let mut adapters: Vec<(Adapter, bool)> = self
            .instance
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
        self.listed.extend(
            adapters
                .iter()
                .map(|(adapter, draws)| (adapter.get_info(), *draws)),
        );
        adapters
            .into_iter()
            .filter_map(|(adapter, draws)| draws.then_some(adapter))
            .collect()
    }

    /// Makes a device from this adapter and keeps it, or `None` if the adapter can't make one.
    async fn new_device_on(&mut self, adapter: Adapter) -> Option<usize> {
        let features = adapter.features();
        // SoftPresenter: a heavy scene's scratch buffers can pass the default 128 MiB a stage may
        // use of one buffer (and 256 MiB a buffer may be), so ask for what the GPU offers, up to
        // 1 GiB. Nothing is allocated by asking.
        let offered = adapter.limits();
        let limits = Limits {
            max_storage_buffer_binding_size: offered
                .max_storage_buffer_binding_size
                .clamp(128 << 20, 1 << 30),
            max_buffer_size: offered.max_buffer_size.clamp(256 << 20, 1 << 30),
            ..Limits::default()
        };
        let maybe_features = wgpu::Features::CLEAR_TEXTURE | wgpu::Features::PIPELINE_CACHE;
        #[cfg(feature = "wgpu-profiler")]
        let maybe_features = maybe_features | wgpu_profiler::GpuProfiler::ALL_WGPU_TIMER_FEATURES;

        let asked = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: None,
                required_features: features & maybe_features,
                required_limits: limits,
                // SoftPresenter: the caller's choice (`RenderContext::memory_hints`).
                memory_hints: self.memory_hints.clone(),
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
            adapter,
            device,
            queue,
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
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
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
