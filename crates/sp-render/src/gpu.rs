use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use vello::low_level::vello_encoding::{DrawTag, Patch};
use vello::peniko::{Blob, Color, ImageAlphaType, ImageData};
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene, wgpu};

use crate::picture::{clear_pixels, rows_hold};
use crate::yuv::ToColours;
use crate::{Picture, PixelOrder, YuvChroma, YuvColours, YuvMatrix, YuvPlanes};

/// The side of the renderer's texture of pictures while nothing moves, in pixels: 64 MB, with room
/// for two 16:9 pictures of 2560 pixels a side, the largest the app reads for screens up to that
/// size, or for one of 3840, read for a 4K screen. The next size up is 256 MB.
const PICTURES_AT_REST: u32 = 4096;

/// Paints scenes into GPU textures. One per thread that draws.
pub struct Painter {
    renderer: Renderer,
    /// The moving pictures made here that something may still draw (see [`MovingPicture`]).
    moving: Vec<KeptMoving>,
    /// How many pictures have been painted (see [`Painter::paints`]).
    paints: u64,
    /// Copies a BGRA texture that is already on the GPU into a moving picture's: made the first
    /// time one is shown, or by [`Painter::prepare_texture_copy`].
    swizzle: Option<Swizzle>,
    /// The same for a picture that is turned on the way: made the first time one is shown.
    turning: Option<Turning>,
    /// Turns a video's planes into a moving picture's pixels: made the first time a video
    /// is shown that way, or by [`Painter::prepare_video`].
    to_colours: Option<ToColours>,
    /// Textures [`Painter::show_texture`] sent to the GPU that it may not have finished with,
    /// each with what says it has.
    in_flight: VecDeque<(wgpu::Texture, Arc<AtomicBool>)>,
    /// Paints scenes on the processor, where the graphics cannot be trusted with them
    /// ([`slides_on_processor`](crate::slides_on_processor)): the renderer above then paints
    /// only what that painter cannot.
    processor: Option<OnProcessor>,
    /// The moving pictures whose newest pixels are kept on the processor's side only, each
    /// by its picture's name and with its texture: sent when the GPU's renderer is about to
    /// paint ([`Painter::send_unsent`]). (By name: a copy of the picture kept here would
    /// count as a scene that still draws it, and it would never be let go.)
    unsent: Vec<(MovingTexture, u64)>,
    /// Whether a fade's side painted on the processor is sent to its texture only when
    /// something draws from the texture ([`Painter::send_sides_late`]), and the sides still
    /// owed their pixels, each by its picture's name.
    sides_late: bool,
    unsent_sides: Vec<(MovingTexture, u64, Owed)>,
    /// How many times the pixels of any moving picture have changed.
    changes: u64,
}

/// The pixels a fade's side was painted with on the processor, while its texture has not been
/// sent them: premultiplied, red first, and whether the picture was painted on clear (its
/// texture then takes them straight, [`crate::cpu::straight_of`]). Whoever draws from the
/// texture first takes them out and sends them: the GPU's renderer
/// ([`Painter::send_unsent`]) or a fade's blend ([`CachedSide::send`]).
type Owed = Arc<Mutex<Option<(Arc<vello_cpu::Pixmap>, bool)>>>;

/// Sends a side's texture the pixels it is owed, if it still is. True when it sent them.
fn send_owed(queue: &wgpu::Queue, texture: &wgpu::Texture, owed: &Owed) -> bool {
    let Some((pixels, on_clear)) = owed.lock().unwrap_or_else(PoisonError::into_inner).take() else { return false };
    let straight = on_clear.then(|| crate::cpu::straight_of(&pixels));
    let (width, height) = (u32::from(pixels.width()), u32::from(pixels.height()));
    queue.write_texture(
        texture.as_image_copy(),
        straight.as_deref().unwrap_or_else(|| pixels.data_as_u8_slice()),
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    true
}

/// How many textures were made for moving pictures, and how long making them took, in
/// nanoseconds: by every painter, since the program began ([`moving_textures_made`]).
static TEXTURES_MADE: (AtomicU64, AtomicU64) = (AtomicU64::new(0), AtomicU64::new(0));

/// How many textures have been made for moving pictures (a playing video's, a fade's sides)
/// and how long making them took in all: running totals, to be read before and after some
/// painting. Making one is mostly quick, but the graphics library takes the GPU's memory from
/// the system in blocks, and the texture that needs a new block waits for it: 0.4 s for a block
/// of 128 MB on a Raspberry Pi 4.
pub fn moving_textures_made() -> (u64, std::time::Duration) {
    let (made, nanos) = &TEXTURES_MADE;
    (made.load(Ordering::Relaxed), std::time::Duration::from_nanos(nanos.load(Ordering::Relaxed)))
}

/// Makes a moving picture's texture, and counts it ([`moving_textures_made`]).
fn moving_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    let making = std::time::Instant::now();
    // The renderer copies this texture into its own, which holds RGBA bytes, so it is made
    // the same kind whatever the order of the bytes sent: the order is said by the picture
    // drawn, and put right by the renderer as it draws.
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sp-render moving picture"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        // Pixels are written by the queue (`show_rows`) or by a compute pass (`show_texture`).
        usage: wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let (made, nanos) = &TEXTURES_MADE;
    made.fetch_add(1, Ordering::Relaxed);
    nanos.fetch_add(u64::try_from(making.elapsed().as_nanos()).unwrap_or(u64::MAX), Ordering::Relaxed);
    texture
}

/// A moving picture's texture: made with the picture, or, for a fade's side that is kept as
/// pixels on the processor's side and shown from those ([`Painter::send_sides_late`]), only
/// when something first draws from it. On a display's planes nothing ever does for most sides,
/// and a texture nobody draws from still took its 8 MB of the GPU's memory: the one that did
/// not fit the graphics library's block made it take another from the system, which held the
/// thread that draws the screens for 0.4 to 0.5 s on a Raspberry Pi 4.
#[derive(Clone)]
struct MovingTexture {
    made: Arc<OnceLock<wgpu::Texture>>,
    size: (u32, u32),
}

impl MovingTexture {
    fn later(width: u32, height: u32) -> MovingTexture {
        MovingTexture { made: Arc::new(OnceLock::new()), size: (width, height) }
    }

    /// The texture, if it has been made.
    fn made(&self) -> Option<&wgpu::Texture> {
        self.made.get()
    }

    /// The texture, made now if it was not.
    fn get(&self, device: &wgpu::Device) -> &wgpu::Texture {
        self.made.get_or_init(|| moving_texture(device, self.size.0, self.size.1))
    }
}

/// Where the pixels of a picture are, for a pass that draws it without the renderer
/// ([`Painter::behind`]).
pub(crate) enum Behind {
    /// In this texture on the device asked about, as last sent.
    Texture(wgpu::Texture),
    /// In the picture itself ([`Picture::pixels`]).
    Memory,
    /// Only in another device's texture, or kept on the processor's side and not sent.
    Elsewhere,
}

/// The processor's painter of a [`Painter`], and how it has gone.
struct OnProcessor {
    painter: crate::ProcessorPainter,
    /// How many pictures it painted, and how long they took in all.
    painted: u64,
    took: std::time::Duration,
    /// How many scenes it could not paint, which the GPU's renderer painted instead.
    left: u64,
    /// Why the last of those was left, until [`Painter::take_left_to_gpu`] is asked.
    why: Option<crate::NotDrawn>,
    /// The reason last given out, so that the same one is said once, not for every picture.
    said: Option<crate::NotDrawn>,
    /// A thread that paints the scenes asked for ahead ([`Painter::prepare`]), where the
    /// thread this painter belongs to must not be held for a painting
    /// ([`Painter::paint_on_worker`]).
    worker: Option<crate::worker::Worker>,
    /// How many pictures were handed over that the worker's thread had painted.
    from_worker: u64,
}

/// The most textures [`Painter::show_texture`] holds on to at once. More than this many
/// unfinished means the GPU is far behind; wgpu itself keeps each texture until its commands
/// are done, so letting go of the oldest early costs nothing but this extra hold.
const MOST_IN_FLIGHT: usize = 8;

/// A compute pass that copies a BGRA texture's pixels into a moving picture's texture byte for
/// byte: the texture is read as the colours it holds (red, green, blue, alpha) and written back
/// in the order of the bytes it had (blue first), so the picture is the very bytes
/// [`Painter::show_rows`] sends, and is drawn the same.
struct Swizzle {
    pipeline: wgpu::ComputePipeline,
}

const SWIZZLE_SHADER: &str = "
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var dest: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(source);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    textureStore(dest, id.xy, textureLoad(source, id.xy, 0).bgra);
}
";

impl Swizzle {
    fn new(device: &wgpu::Device) -> Swizzle {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sp-render texture copy"),
            source: wgpu::ShaderSource::Wgsl(SWIZZLE_SHADER.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("sp-render texture copy"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        Swizzle { pipeline }
    }
}

/// A picture as the processor's painter painted it: rows of four bytes a pixel (red, green,
/// blue, then alpha), with no padding. A whole picture is solid throughout; a slide's own
/// part ([`Painter::over_pixels`]) is clear where what lies below it shows, each colour value
/// multiplied by its alpha. Copies share the one allocation.
#[derive(Clone)]
pub struct Pixels(Arc<vello_cpu::Pixmap>);

impl Pixels {
    /// A picture from its bytes, for one put together outside the painter; `None` when they
    /// are not a picture of this size.
    pub fn from_bytes(bytes: &[u8], w: u16, h: u16) -> Option<Pixels> {
        if bytes.len() != usize::from(w) * usize::from(h) * 4 {
            return None;
        }
        let mut pixmap = vello_cpu::Pixmap::new(w, h);
        pixmap.data_as_u8_slice_mut().copy_from_slice(bytes);
        Some(Pixels(Arc::new(pixmap)))
    }

    /// A picture of a size whose bytes `fill` writes (they start clear): as
    /// [`Pixels::from_bytes`], with nothing copied.
    pub fn filled(w: u16, h: u16, fill: impl FnOnce(&mut [u8])) -> Pixels {
        let mut pixmap = vello_cpu::Pixmap::new(w, h);
        fill(pixmap.data_as_u8_slice_mut());
        Pixels(Arc::new(pixmap))
    }

    pub fn bytes(&self) -> &[u8] {
        self.0.data_as_u8_slice()
    }

    /// The allocation that holds the pixels: the same one for the same picture, by which
    /// whoever shows it knows a picture it has already.
    pub fn held(&self) -> Arc<dyn std::any::Any + Send + Sync> {
        self.0.clone()
    }
}

/// How a picture's pixels are turned or mirrored on their way into a moving picture's texture: a
/// quarter turn at a time, either side out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    /// The shown picture's rows are the source's columns: its width and height change places.
    pub swapped: bool,
    /// The source's columns are taken from its right.
    pub from_right: bool,
    /// The source's rows are taken from its bottom.
    pub from_bottom: bool,
}

/// [`Swizzle`] for a picture that is turned as it is copied, in the one pass. It is a pass of its own,
/// so that every other picture's stays as it is.
struct Turning {
    pipeline: wgpu::ComputePipeline,
    uniform: wgpu::Buffer,
    written: Option<Turn>,
}

const TURNING_SHADER: &str = "
struct Turn {
    swapped: u32,
    from_right: u32,
    from_bottom: u32,
    unused: u32,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var dest: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> turn: Turn;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(source);
    var at = id.xy;
    if (turn.swapped != 0u) {
        at = id.yx;
    }
    if (at.x >= size.x || at.y >= size.y) {
        return;
    }
    if (turn.from_right != 0u) {
        at.x = size.x - 1u - at.x;
    }
    if (turn.from_bottom != 0u) {
        at.y = size.y - 1u - at.y;
    }
    textureStore(dest, id.xy, textureLoad(source, at, 0).bgra);
}
";

impl Turning {
    fn new(device: &wgpu::Device) -> Turning {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sp-render texture turn"),
            source: wgpu::ShaderSource::Wgsl(TURNING_SHADER.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("sp-render texture turn"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sp-render texture turn"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Turning { pipeline, uniform, written: None }
    }

    /// Has the next pass turn its picture so.
    fn set(&mut self, queue: &wgpu::Queue, turn: Turn) {
        if self.written.replace(turn) != Some(turn) {
            let words = [turn.swapped, turn.from_right, turn.from_bottom, false];
            let bytes: Vec<u8> = words.into_iter().flat_map(|word| u32::from(word).to_ne_bytes()).collect();
            queue.write_buffer(&self.uniform, 0, &bytes);
        }
    }
}

/// Why a picture was not painted. The texture it was to go into is left as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaintError {
    /// The picture needs more working memory on the GPU than one picture may take (a slide
    /// with a whole book pasted into it, say). The same picture at the same size is refused
    /// every time, at once, so asking again is no use.
    TooHeavy,
    /// The GPU did not work the picture out: it was too slow this time, or dropped it. That
    /// says nothing about the picture, so it is worth asking for again in a moment.
    NotNow(String),
    /// Anything else the renderer reports.
    Failed(String),
}

impl PaintError {
    /// True when the same picture may well be painted if asked for again in a moment.
    pub fn worth_trying_again(&self) -> bool {
        matches!(self, PaintError::NotNow(_))
    }
}

impl std::fmt::Display for PaintError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PaintError::TooHeavy => f.write_str("there is too much on it to draw"),
            PaintError::NotNow(why) | PaintError::Failed(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for PaintError {}

impl From<PaintError> for String {
    fn from(error: PaintError) -> String {
        error.to_string()
    }
}

impl From<vello::Error> for PaintError {
    fn from(error: vello::Error) -> PaintError {
        match error {
            vello::Error::SceneTooHeavy => PaintError::TooHeavy,
            vello::Error::GpuTooSlow | vello::Error::FrameDropped => PaintError::NotNow(error.to_string()),
            other => PaintError::Failed(other.to_string()),
        }
    }
}

/// A picture that changes many times a second (a playing video), kept in a GPU texture of its
/// own: each new picture's pixels are sent straight into it, where a [`Picture`] made new each
/// time would be copied once more and take a new place in the renderer's own texture. The
/// fourth byte of each pixel sent is its straight alpha, as a [`Picture`]'s is.
///
/// Only the [`Painter`] that made it draws its [`picture`](MovingPicture::picture) moving (any
/// other draws it clear, as nothing): it is for the thread that draws the screens, and never
/// goes in the pictures every thread shares. Scenes drawn with it show whatever was sent last,
/// and go on showing that after this is let go, for as long as they are kept.
pub struct MovingPicture {
    texture: MovingTexture,
    picture: Picture,
    /// Says, while this is held, that more pixels may come.
    _held: Arc<()>,
}

/// A moving picture's texture kept by the painter, with what says whether it can be let go.
struct KeptMoving {
    image: ImageData,
    /// The texture its pixels are sent into, for a pass that draws from it without the renderer
    /// ([`Painter::behind`]).
    texture: MovingTexture,
    held: Weak<()>,
    /// True once the GPU renderer has painted it and keeps a copy of `image` too.
    painted: bool,
    /// How many times its pixels have changed, by the painter's own count of all such changes.
    version: u64,
    /// Its pixels kept on the processor's side too, for a painter that paints there: a
    /// video's picture sent as rows, a fade's side painted on the processor. `None` when they
    /// are only in the texture.
    pixels: Option<Arc<vello_cpu::Pixmap>>,
}

impl KeptMoving {
    fn still_used(&mut self, scene: &Scene, painted_by_renderer: bool) -> bool {
        if scene
            .encoding()
            .resources
            .patches
            .iter()
            .any(|patch| matches!(patch, Patch::Image { image, .. } if image.data.id() == self.image.data.id()))
        {
            self.painted |= painted_by_renderer;
            return true;
        }
        // The list here, the GPU renderer once it has painted the picture, and each kept
        // scene that draws it can hold a copy. Should the renderer give away its place in
        // the atlas, the last scene holding the picture can lose it early.
        self.held.strong_count() != 0 || self.image.data.strong_count() > 1 + usize::from(self.painted)
    }
}

impl MovingPicture {
    /// The picture to draw: the same one however many times new pixels are sent.
    pub fn picture(&self) -> Picture {
        self.picture.clone()
    }

    /// True when pixels of this size and order of bytes can be sent into it.
    pub fn fits(&self, width: u32, height: u32, order: PixelOrder) -> bool {
        (self.picture.width(), self.picture.height(), self.picture.image.format) == (width, height, order.format())
    }
}

/// Scenes keep a frame's image blob alive. Its texture can be used by any painter on the
/// same device, and is released when the last copy of that blob goes away.
struct SharedFramePixels {
    clear: Blob<u8>,
    id: OnceLock<u64>,
}

/// By the name of its picture's blob: the device a frame's texture is on, the texture, and how
/// many times another frame was written into it ([`Painter::picture_from_planes_again`]).
type FrameTextures = HashMap<u64, (wgpu::Device, wgpu::Texture, u64)>;
static FRAME_TEXTURES: OnceLock<Mutex<FrameTextures>> = OnceLock::new();

impl AsRef<[u8]> for SharedFramePixels {
    fn as_ref(&self) -> &[u8] {
        self.clear.data()
    }
}

impl Drop for SharedFramePixels {
    fn drop(&mut self) {
        let Some(id) = self.id.get() else { return };
        let texture = FRAME_TEXTURES.get().and_then(|textures| crate::pictures::timed_lock(textures).ok()?.remove(id));
        drop(texture);
    }
}

/// Whether a video's next picture, of `want` pixels, can be written into the texture its last
/// one is in: the last one is that size, and its texture (`None` when it has none: a picture
/// of copied pixels, or one let go) is on the device that draws now (its first part) and that
/// size too. Anything else gets a texture of its own, and the last one keeps what it shows.
fn written_again(last: (u32, u32), texture: Option<(bool, u32, u32)>, want: (u32, u32)) -> bool {
    last == want && texture == Some((true, want.0, want.1))
}

/// The texture of a picture [`Painter::picture_from_planes`] made, when a picture of this size
/// can be written into it again on this device (see [`written_again`]). Counted as written:
/// a picture painted ahead or kept with the pixels before is then known for an old one.
fn frame_texture_again(last: &Picture, device: &wgpu::Device, width: u32, height: u32) -> Option<wgpu::Texture> {
    if last.image.format != PixelOrder::Rgba.format() {
        return None;
    }
    let mut textures = crate::pictures::timed_lock(FRAME_TEXTURES.get()?).ok()?;
    let (owner, texture, written) = textures.get_mut(&last.image.data.id())?;
    let found = Some((*owner == *device, texture.width(), texture.height()));
    if !written_again((last.width(), last.height()), found, (width, height)) {
        return None;
    }
    *written += 1;
    Some(texture.clone())
}

/// Lets go of every video picture's texture, with the graphics device they were made on lost (a
/// device is there for as long as anything made on it).
pub fn forget_frame_textures() {
    if let Some(Ok(mut textures)) = FRAME_TEXTURES.get().map(crate::pictures::timed_lock) {
        let gone = std::mem::take(&mut *textures);
        drop(textures);
        drop(gone);
    }
}

fn frame_textures<'a>(scene: &'a Scene, device: &wgpu::Device) -> Vec<(&'a ImageData, wgpu::Texture)> {
    let Some(Ok(textures)) = FRAME_TEXTURES.get().map(crate::pictures::timed_lock) else { return Vec::new() };
    if textures.is_empty() {
        return Vec::new();
    }
    scene
        .encoding()
        .resources
        .patches
        .iter()
        .filter_map(|patch| {
            let Patch::Image { image, .. } = patch else { return None };
            let (owner, texture, _) = textures.get(&image.data.id())?;
            (owner == device).then(|| (image, texture.clone()))
        })
        .collect()
}

/// The names of the video frames `scene` draws whose pixels are only in a texture, on any
/// device ([`Painter::picture_from_planes`]), each with how many times its texture has been
/// written again.
fn frames_in(scene: &Scene) -> Vec<(u64, u64)> {
    let Some(Ok(textures)) = FRAME_TEXTURES.get().map(crate::pictures::timed_lock) else { return Vec::new() };
    if textures.is_empty() {
        return Vec::new();
    }
    scene
        .encoding()
        .resources
        .patches
        .iter()
        .filter_map(|patch| match patch {
            Patch::Image { image, .. } => {
                let id = image.data.id();
                textures.get(&id).map(|(_, _, written)| (id, *written))
            }
            _ => None,
        })
        .collect()
}

/// True for graphics that cannot run the renderer's early stages, so that a painter runs them
/// on the processor instead and leaves the graphics only the last one, which fills in the
/// pixels:
///
/// - Windows' own software graphics (WARP, "Microsoft Basic Render Driver", which a PC with no
///   graphics driver, a virtual machine or a remote session draws with). Its compiler faults on
///   one of those stages the first time it is run (`vello.coarse`: an access violation in
///   `d3d10warp.dll`, in `ComputeShaderTransformer::ConstructLoadStoreSets`, seen in version
///   10.0.26100.10068), which ends the program whatever it does.
/// - An Intel Mac's graphics: every Metal device that isn't Apple's own (AMD's Radeons and
///   Intel's graphics). An AMD Radeon R9 M395 (an iMac of 2015, macOS 12.7.6) never finished
///   the first of those stages: Metal gave the work up after about a minute, and macOS
///   restarted the graphics, the whole screen standing still meanwhile. With the early stages
///   on the processor it drew a 5K slide in a few tens of milliseconds. Intel's own graphics
///   are treated the same way: an Intel Iris 5100 (a Mac mini of 2014, macOS 11.6) draws so.
///   (Its compiler takes no compute shader that says its workgroup's size in the shader's
///   text, the last stage's included: `third_party/wgpu-hal/PROVENANCE.md`.)
/// - A Raspberry Pi's GPU (V3D, through Vulkan). The renderer's own stages hand the GPU work
///   whose size the GPU reads from a buffer (an indirect dispatch), and a Pi 5's V3D 7.1 with
///   Mesa 24.2.8 never finishes one: the first picture stood the app still as it started. With
///   the early stages on the processor every piece of work has its size said outright. A Pi
///   paints its slides on the processor altogether ([`slides_on_processor`](crate::slides_on_processor));
///   this is for the pictures that still go to the renderer there (a playing video's, a fade
///   drawn step by step).
///
/// Every other graphics device runs all the stages itself, as before; so does an Intel Mac's
/// program run on Apple silicon, whose GPU is Apple's.
///
/// Testing aid: SOFTPRESENTER_EARLY_ON_PROCESSOR=1 has a test copy draw this way on any computer.
pub fn early_stages_on_processor(graphics: &wgpu::AdapterInfo) -> bool {
    if crate::testing_aid("SOFTPRESENTER_EARLY_ON_PROCESSOR").is_some() {
        return true;
    }
    match graphics.backend {
        wgpu::Backend::Dx12 => graphics.device_type == wgpu::DeviceType::Cpu,
        wgpu::Backend::Metal => !graphics.name.starts_with("Apple"),
        wgpu::Backend::Vulkan => crate::cpu::is_v3d(graphics),
        _ => false,
    }
}

/// A picture of a texture nothing writes to any more, its bytes in this order: every painter of the
/// device draws it.
fn shared_picture(device: &wgpu::Device, texture: wgpu::Texture, order: PixelOrder) -> Option<Picture> {
    let (width, height) = (texture.width(), texture.height());
    let pixels = Arc::new(SharedFramePixels { clear: clear_pixels(width, height)?, id: OnceLock::new() });
    let data = Blob::new(pixels.clone());
    let id = *pixels.id.get_or_init(|| data.id());
    crate::pictures::timed_lock(FRAME_TEXTURES.get_or_init(Mutex::default))
        .ok()?
        .insert(id, (device.clone(), texture, 0));
    let image = ImageData { data, format: order.format(), alpha_type: ImageAlphaType::Alpha, width, height };
    Some(Picture { image })
}

/// Runs `make`, which builds GPU pipelines, and says what the graphics refused while it ran:
/// the graphics library hands such an error to whoever listens for the device's errors, long
/// after, and gives back a pipeline that can never be used, so without this a painter whose
/// shaders the GPU's compiler would not take looks like one that works. The error names the
/// pipeline by its label. Only what this thread asks of the device is caught.
pub(crate) fn refused<T>(device: &wgpu::Device, make: impl FnOnce() -> T) -> Result<T, String> {
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let made = make();
    // The one asked for last is let go first.
    let errors = [pollster::block_on(validation.pop()), pollster::block_on(internal.pop())];
    match errors.into_iter().flatten().next() {
        None => Ok(made),
        Some(error) => Err(one_line(&error.to_string())),
    }
}

/// Why nothing is painted with a lost device: another takes its place.
fn the_loss() -> PaintError {
    PaintError::NotNow("the graphics device was lost".to_owned())
}

/// An error where the app knows by now that the device is lost.
fn not_lost() -> Result<(), PaintError> {
    if crate::device_lost() { Err(the_loss()) } else { Ok(()) }
}

/// A graphics error's lines as one, for a message and the log.
fn one_line(error: &str) -> String {
    error.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Testing aid: SOFTPRESENTER_SHADER_FAILS=1 has every painter [`Painter::new`] makes ask the
/// graphics for one more compute pipeline, which they must refuse (its shader has no function of
/// the name asked for), as a GPU whose compiler won't take one of the painter's shaders does:
/// to try what the app says and does then, on any computer.
fn shader_fails_aid(device: &wgpu::Device) {
    if crate::testing_aid("SOFTPRESENTER_SHADER_FAILS").is_none() {
        return;
    }
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("sp-render testing aid"),
        source: wgpu::ShaderSource::Wgsl("@compute @workgroup_size(1) fn main() {}".into()),
    });
    // Only asked for: the pipeline that comes back can never be used.
    let _ = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("sp-render testing aid"),
        layout: None,
        module: &module,
        entry_point: Some("not_there"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
}

impl Painter {
    /// Fails if the GPU cannot run the renderer's shaders, saying which pipeline the graphics
    /// refused and why.
    pub fn new(device: &wgpu::Device) -> Result<Painter, String> {
        refused(device, || shader_fails_aid(device))?;
        let graphics = device.adapter_info();
        let mut painter = Painter::make(device, early_stages_on_processor(&graphics))?;
        if crate::slides_on_processor(&graphics) {
            painter.paint_on_processor(true);
        }
        Ok(painter)
    }

    /// Has the painter paint its scenes on the processor ([`ProcessorPainter`](crate::ProcessorPainter))
    /// and hand the GPU only the finished pictures, or on the GPU as it always has.
    /// [`Painter::new`] chooses by the graphics ([`slides_on_processor`](crate::slides_on_processor));
    /// this is for tests, which can then paint either way on any computer.
    ///
    /// A scene the processor's painter cannot paint whole (one drawn with a picture kept only on
    /// the GPU: a playing video, a fade's side) is painted by the GPU's renderer, as before.
    pub fn paint_on_processor(&mut self, on: bool) {
        if on == self.processor.is_some() {
            return;
        }
        self.processor = on.then(|| OnProcessor {
            painter: crate::ProcessorPainter::new(),
            painted: 0,
            took: std::time::Duration::ZERO,
            left: 0,
            why: None,
            said: None,
            worker: None,
            from_worker: 0,
        });
    }

    /// Has the scenes asked for with [`Painter::prepare`] painted on a thread of their own,
    /// for a painter that paints on the processor and whose thread must not be held for a
    /// painting (the thread that draws the screens). `wake` is called from that thread each
    /// time a scene asked for is finished; it must not wait. False, with nothing changed, for
    /// a painter that paints on the GPU, or when the thread could not be started.
    ///
    /// The painter then goes on painting on its own thread whatever was not asked for ahead:
    /// nothing is ever left undrawn for not having been prepared.
    pub fn paint_on_worker(&mut self, wake: impl Fn() + Send + Sync + 'static) -> bool {
        let Some(on) = &mut self.processor else { return false };
        if on.worker.is_none() {
            on.worker = crate::worker::Worker::start(wake).ok();
        }
        on.worker.is_some()
    }

    /// True when scenes asked for ahead are painted on a thread of their own.
    pub fn paints_on_worker(&self) -> bool {
        self.processor.as_ref().is_some_and(|on| on.worker.is_some())
    }

    /// Asks for a scene to be painted ahead, at a size, on clear or on black, as it will be
    /// painted with [`Painter::paint`], [`Painter::paint_see_through`], [`Painter::cache_whole`]
    /// or [`Painter::cache_split`] (its upper part, on clear). True when painting it now holds
    /// the thread only for sending finished pixels to the GPU: the picture is finished, or
    /// the scene is one the GPU's renderer paints, or this painter has no thread to paint
    /// ahead on. False when it is being painted: `wake` is called when it is finished.
    ///
    /// The scene is known by its content, so the one painted later may be built again from
    /// the same things. A scene drawn with a moving picture is another once new pixels are
    /// sent to that picture.
    ///
    /// The finished picture is kept until [`Painter::prepare_anew`] has been called twice
    /// without it being asked for again: call that before asking for the pictures of each
    /// drawing.
    pub fn prepare(&mut self, scene: &Scene, w: u32, h: u32, see_through: bool) -> bool {
        self.prepare_for(scene, w, h, see_through, crate::worker::For::Now)
    }

    /// As [`Painter::prepare`], for a picture that is not waited for now (the next slide's):
    /// kept until `prepare_anew(true)` has been called twice without it being asked for again.
    pub fn prepare_ahead(&mut self, scene: &Scene, w: u32, h: u32, see_through: bool) -> bool {
        self.prepare_for(scene, w, h, see_through, crate::worker::For::Ahead)
    }

    /// As [`Painter::prepare`], for the time on a stage screen, drawn beside a fade: kept until
    /// [`Painter::prepare_time_anew`] has been called twice without it being asked for again.
    pub fn prepare_time(&mut self, scene: &Scene, w: u32, h: u32, see_through: bool) -> bool {
        self.prepare_for(scene, w, h, see_through, crate::worker::For::Time)
    }

    /// Says that what was asked for before with [`Painter::prepare`] (or, with `ahead`, with
    /// [`Painter::prepare_ahead`]) is no longer wanted, unless it is asked for again.
    pub fn prepare_anew(&mut self, ahead: bool) {
        if let Some(worker) = self.processor.as_ref().and_then(|on| on.worker.as_ref()) {
            worker.anew(if ahead { crate::worker::For::Ahead } else { crate::worker::For::Now });
        }
    }

    /// Says that what was asked for with [`Painter::prepare_time`] is no longer wanted: another
    /// second has begun. What was asked for in any other way stays as it is.
    pub fn prepare_time_anew(&mut self) {
        if let Some(worker) = self.processor.as_ref().and_then(|on| on.worker.as_ref()) {
            worker.anew(crate::worker::For::Time);
        }
    }

    fn prepare_for(&mut self, scene: &Scene, w: u32, h: u32, see_through: bool, what: crate::worker::For) -> bool {
        let Some(worker) = self.processor.as_ref().and_then(|on| on.worker.as_ref()) else { return true };
        let moving = self.moving_now(scene);
        let key = crate::worker::key_of(scene, w, h, see_through, &moving);
        worker.ask(key, (w, h, see_through), what, || (scene.clone(), moving))
    }

    /// True while a scene asked for ahead is being painted or waits to be.
    pub fn prepares(&self) -> bool {
        self.processor.as_ref().and_then(|on| on.worker.as_ref()).is_some_and(|worker| worker.busy())
    }

    /// How many pictures handed over were taken finished from those kept (painted ahead on
    /// the worker's thread, or painted here before), and how many that thread has painted and
    /// how long they took it in all.
    pub fn worker_paints(&self) -> (u64, u64, std::time::Duration) {
        let Some(on) = &self.processor else { return (0, 0, std::time::Duration::ZERO) };
        let (painted, took) = on.worker.as_ref().map_or((0, std::time::Duration::ZERO), |worker| worker.painted());
        (on.from_worker, painted, took)
    }

    /// The moving pictures made here, and the video frames `scene` draws whose pixels are only
    /// in a texture ([`Painter::picture_from_planes`]), as the processor's painter is told of
    /// them: it can't paint a frame's, so a scene drawn with one is left to the GPU's renderer
    /// rather than painted with the frame clear.
    fn moving_now(&self, scene: &Scene) -> Vec<crate::cpu::Moving> {
        let made_here = self.moving.iter().map(|kept| crate::cpu::Moving {
            id: kept.image.data.id(),
            version: kept.version,
            pixels: kept.pixels.clone(),
        });
        let frames = frames_in(scene).into_iter().map(|(id, version)| crate::cpu::Moving { id, version, pixels: None });
        made_here.chain(frames).collect()
    }

    /// Where a picture's pixels are: a [`MovingPicture`] of this painter's or a video's picture
    /// shared by the painters ([`Painter::picture_from_planes`]) has them in a texture, and its
    /// own are clear; any other picture has them itself.
    pub(crate) fn behind(&self, device: &wgpu::Device, picture: &Picture) -> Behind {
        let name = picture.image.data.id();
        if let Some(kept) = self.moving.iter().find(|kept| kept.image.data.id() == name) {
            return match kept.texture.made() {
                Some(texture) if kept.pixels.is_none() => Behind::Texture(texture.clone()),
                _ => Behind::Elsewhere,
            };
        }
        let Some(textures) = FRAME_TEXTURES.get() else { return Behind::Memory };
        let Ok(textures) = crate::pictures::timed_lock(textures) else { return Behind::Elsewhere };
        match textures.get(&name) {
            None => Behind::Memory,
            Some((owner, texture, _)) if owner == device => Behind::Texture(texture.clone()),
            Some(_) => Behind::Elsewhere,
        }
    }

    /// A moving picture's pixels have changed: `pixels` are the new ones as the processor's
    /// painter draws them, if they are kept on its side.
    fn moved(&mut self, image: &ImageData, pixels: Option<Arc<vello_cpu::Pixmap>>) {
        self.changes += 1;
        if let Some(kept) = self.moving.iter_mut().find(|kept| kept.image.data.id() == image.data.id()) {
            kept.version = self.changes;
            kept.pixels = pixels;
        }
        // (Whatever was still to be sent of its pixels before is the past now.)
        self.unsent.retain(|(_, owed)| *owed != image.data.id());
    }

    /// As [`Painter::moved`], for pixels that were not sent to the picture's texture: a painter
    /// that paints on the processor draws the picture from the pixels kept here, and the GPU's
    /// renderer, which seldom paints at all then, is sent them only when it is about to
    /// ([`Painter::send_unsent`]). A video's picture is megabytes thirty times a second, and
    /// sending each to a texture nothing draws took a tenth of the pictures a Raspberry Pi 5
    /// could paint.
    fn moved_unsent(&mut self, moving: &MovingPicture, pixels: Arc<vello_cpu::Pixmap>) {
        self.moved(&moving.picture.image, Some(pixels));
        self.unsent.push((moving.texture.clone(), moving.picture.image.data.id()));
    }

    /// Whether pixels kept on the processor's side can be sent to their texture later as they
    /// are kept: solid ones with red first, which are then the very bytes the texture takes.
    /// (Pixels with clear parts are kept multiplied by their alpha, and the texture takes them
    /// straight.)
    fn sent_later(&self, pixels: &vello_cpu::Pixmap, blue_first: bool) -> bool {
        self.processor.is_some() && !blue_first && !pixels.may_have_transparency()
    }

    /// Sends every moving picture's texture the pixels it is still owed (`moved_unsent`):
    /// before the GPU's renderer paints, which draws from the textures.
    fn send_unsent(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        for (texture, name) in std::mem::take(&mut self.unsent) {
            let Some(kept) = self.moving.iter().find(|kept| kept.image.data.id() == name) else { continue };
            let Some(pixels) = &kept.pixels else { continue };
            let (width, height) = (u32::from(pixels.width()), u32::from(pixels.height()));
            queue.write_texture(
                texture.get(device).as_image_copy(),
                pixels.data_as_u8_slice(),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            );
            self.renderer.mark_override_image_dirty(&kept.image);
        }
        // The sides of fades that were painted on the processor and not sent
        // (`send_sides_late`), unless a fade's blend has sent them since.
        // (A side's texture is made here if nothing has drawn from it before, or told to the
        // renderer if a fade's blend made it.)
        for (texture, name, owed) in std::mem::take(&mut self.unsent_sides) {
            let Some(image) =
                self.moving.iter().find(|kept| kept.image.data.id() == name).map(|kept| kept.image.clone())
            else {
                continue;
            };
            let fresh = texture.made().is_none();
            let texture = texture.get(device).clone();
            let whole = wgpu::TexelCopyTextureInfoBase {
                texture: texture.clone(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            };
            self.renderer.override_image(&image, Some(whole));
            if send_owed(queue, &texture, &owed) || fresh {
                self.renderer.mark_override_image_dirty(&image);
            }
        }
    }

    /// Has a fade's side that is painted on the processor ([`Painter::cache_whole`],
    /// [`Painter::cache_split`]) keep its pixels there and send them to its texture only when
    /// something draws from the texture: the GPU's renderer, or a fade's blend
    /// ([`FadeBlend`](crate::FadeBlend)). For where the sides are shown from their pixels
    /// ([`Painter::side_pixels`], [`Painter::over_pixels`]: a display's planes) and the
    /// texture is seldom drawn from at all: sending a 1920 x 1080 side took a Raspberry Pi 4
    /// 30 to 50 ms, twice as a video's first picture came, while that picture waited.
    pub fn send_sides_late(&mut self, late: bool) {
        self.sides_late = late;
    }

    /// True when the painter paints its scenes on the processor.
    pub fn paints_on_processor(&self) -> bool {
        self.processor.is_some()
    }

    /// How many pictures painted on the processor were handed to the GPU (those painted ahead
    /// on the worker's thread among them), how long this painter's own thread spent painting,
    /// and how many scenes were left to the GPU's renderer. Zeros for a painter that paints on
    /// the GPU.
    pub fn processor_paints(&self) -> (u64, std::time::Duration, u64) {
        self.processor.as_ref().map_or((0, std::time::Duration::ZERO, 0), |on| (on.painted, on.took, on.left))
    }

    /// Why the processor's painter left a scene to the GPU's renderer, when it has since the
    /// last call and for another reason than the one given out last: for the log, which then
    /// says each reason as it first comes and not for every picture of a playing video.
    pub fn take_left_to_gpu(&mut self) -> Option<crate::NotDrawn> {
        let on = self.processor.as_mut()?;
        let why = on.why.take()?;
        if on.said.as_ref() == Some(&why) {
            return None;
        }
        on.said = Some(why.clone());
        Some(why)
    }

    /// A painter that runs the renderer's early stages on the processor whatever the graphics
    /// are, as [`Painter::new`] does where [`early_stages_on_processor`] says so: for tests,
    /// which can then draw that way on any computer.
    pub fn with_early_stages_on_processor(device: &wgpu::Device) -> Result<Painter, String> {
        Painter::make(device, true)
    }

    /// With the early stages on the processor, a picture is worked out in the renderer's
    /// single pass with its fixed working memory (about 165 MB, made for each picture and let
    /// go after it): nothing is read back, and a picture that outgrows the fixed sizes is
    /// refused as [`PaintError::TooHeavy`]. A picture is begun only once the graphics have
    /// finished all but two of those before it, and given up as [`PaintError::NotNow`] if
    /// that takes longer than the wait [`Painter::paint`] speaks of.
    fn make(device: &wgpu::Device, on_processor: bool) -> Result<Painter, String> {
        let options = RendererOptions {
            use_cpu: on_processor,
            antialiasing_support: AaSupport::area_only(),
            // One thread is the renderer's own advice for macOS.
            num_init_threads: std::num::NonZeroUsize::new(1),
            pipeline_cache: None,
        };
        // The renderer builds its pipelines here, on this thread (one thread, above).
        refused(device, || Renderer::new(device, options))?
            .map(|renderer| Painter {
                renderer,
                moving: Vec::new(),
                paints: 0,
                swizzle: None,
                turning: None,
                to_colours: None,
                in_flight: VecDeque::new(),
                processor: None,
                unsent: Vec::new(),
                sides_late: false,
                unsent_sides: Vec::new(),
                changes: 0,
            })
            .map_err(|e| e.to_string())
    }

    /// Makes a moving picture of a size, for pixels in an order of bytes. It shows nothing
    /// until pixels are sent with [`Painter::show_rows`]. `None` for a size of zero, or one
    /// larger than the GPU's textures can be.
    pub fn moving_picture(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        order: PixelOrder,
    ) -> Option<MovingPicture> {
        self.moving_picture_made(device, width, height, order, true)
    }

    /// A moving picture's texture, made now if it was not, and then told to the renderer, which
    /// takes the picture's pixels from it by the picture's name.
    fn texture_of(&mut self, device: &wgpu::Device, texture: &MovingTexture, image: &ImageData) -> wgpu::Texture {
        if let Some(made) = texture.made() {
            return made.clone();
        }
        let made = texture.get(device).clone();
        let whole = wgpu::TexelCopyTextureInfoBase {
            texture: made.clone(),
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        };
        self.renderer.override_image(image, Some(whole));
        made
    }

    /// [`Painter::moving_picture`], with its texture made at once (`now`) or only when
    /// something first draws from it ([`MovingTexture`], [`Painter::texture_of`]).
    fn moving_picture_made(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        order: PixelOrder,
        now: bool,
    ) -> Option<MovingPicture> {
        let most = device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > most || height > most {
            return None;
        }
        let texture = MovingTexture::later(width, height);
        // The renderer takes the pixels from the texture, by the picture's name. The picture's
        // own are clear and never looked at while the texture is kept; they are there because
        // the renderer stops the thread if it is ever asked to draw a picture with neither,
        // and sends them, as many as the size says, when it has no texture for the picture
        // (another painter's renderer). Every such picture reads the same clear memory.
        let image = ImageData {
            data: clear_pixels(width, height)?,
            format: order.format(),
            alpha_type: ImageAlphaType::Alpha,
            width,
            height,
        };
        if now {
            self.texture_of(device, &texture, &image);
        }
        let held = Arc::new(());
        self.changes += 1;
        self.moving.push(KeptMoving {
            image: image.clone(),
            texture: texture.clone(),
            held: Arc::downgrade(&held),
            painted: false,
            version: self.changes,
            pixels: None,
        });
        Some(MovingPicture { texture, picture: Picture { image }, _held: held })
    }

    /// Sends a moving picture its new pixels: rows of four-byte pixels in the order of bytes it
    /// was made for, each row starting `bytes_per_row` after the last (which may be more than
    /// its pixels fill). Everything drawn with its picture from now on shows them. False, with
    /// nothing changed, when there are too few bytes for its size.
    pub fn show_rows(
        &mut self,
        queue: &wgpu::Queue,
        moving: &MovingPicture,
        rows: &[u8],
        bytes_per_row: usize,
    ) -> bool {
        let (width, height) = (moving.picture.width(), moving.picture.height());
        let Ok(stride) = u32::try_from(bytes_per_row) else { return false };
        if !rows_hold(width, height, rows.len(), bytes_per_row) {
            return false;
        }
        // A painter that paints on the processor keeps the pixels on its side too, and draws
        // the picture from them: nothing of it goes through the GPU's renderer, and the
        // texture is sent them only if that renderer comes to paint (`moved_unsent`).
        let blue_first = moving.picture.image.format == PixelOrder::Bgra.format();
        let pixels = self
            .processor
            .is_some()
            .then(|| crate::cpu::pixmap_of_rows(rows, bytes_per_row, width, height, blue_first))
            .flatten();
        if let Some(pixels) = pixels.as_ref().filter(|pixels| self.sent_later(pixels, blue_first)) {
            self.moved_unsent(moving, pixels.clone());
            return true;
        }
        // (A moving picture made by `moving_picture` has its texture from the start.)
        let Some(texture) = moving.texture.made() else { return false };
        queue.write_texture(
            texture.as_image_copy(),
            rows,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: None },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        self.renderer.mark_override_image_dirty(&moving.picture.image);
        self.moved(&moving.picture.image, pixels);
        true
    }

    /// Sends a moving picture its new pixels from a texture already on the GPU (a decoded video
    /// picture's own memory), with no copy through the CPU: the texture is 32-bit BGRA with
    /// the picture's size, and the moving picture must have been made for [`PixelOrder::Bgra`]
    /// (the GPU writes the bytes into it in the order they had, so the picture is the very
    /// bytes [`Painter::show_rows`] would have sent). Everything drawn with its picture
    /// from now on shows them. False, with nothing changed, when the texture isn't of that
    /// kind.
    ///
    /// With a `turn`, the pixels are turned so in the same pass, and the moving picture has the
    /// turned size. False too when the graphics refuse that pass.
    ///
    /// The painter keeps `source` until the GPU says it has finished with it, however soon the
    /// caller would have let it go, so whatever memory the texture stands for isn't used
    /// again early.
    pub fn show_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        moving: &MovingPicture,
        source: wgpu::Texture,
        turn: Option<Turn>,
    ) -> bool {
        let (width, height) = (moving.picture.width(), moving.picture.height());
        let swapped = turn.is_some_and(|turn| turn.swapped);
        if source.format() != wgpu::TextureFormat::Bgra8Unorm
            || (source.width(), source.height()) != if swapped { (height, width) } else { (width, height) }
            || !source.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING)
            || moving.picture.image.format != PixelOrder::Bgra.format()
        {
            return false;
        }
        if !self.copy_texture(device, queue, source, moving.texture.get(device), turn) {
            return false;
        }
        self.renderer.mark_override_image_dirty(&moving.picture.image);
        self.moved(&moving.picture.image, None);
        true
    }

    /// The pass that copies a BGRA texture's pixels into `dest`, turned on the way with a `turn`:
    /// `dest` has the size the picture has then. False when the graphics refuse the pass. `source` is
    /// kept until the GPU has finished with it (see [`Painter::show_texture`]).
    fn copy_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        source: wgpu::Texture,
        dest: &wgpu::Texture,
        turn: Option<Turn>,
    ) -> bool {
        let (width, height) = (dest.width(), dest.height());
        self.retire_finished();
        let (pipeline, uniform) = if let Some(turn) = turn {
            if self.turning.is_none() {
                self.turning = refused(device, || Turning::new(device)).ok();
            }
            let Some(turning) = self.turning.as_mut() else { return false };
            turning.set(queue, turn);
            (&turning.pipeline, Some(&turning.uniform))
        } else {
            (&self.swizzle.get_or_insert_with(|| Swizzle::new(device)).pipeline, None)
        };
        let from = source.create_view(&wgpu::TextureViewDescriptor::default());
        let to = dest.create_view(&wgpu::TextureViewDescriptor::default());
        let mut entries = vec![
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&from) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&to) },
        ];
        entries.extend(uniform.map(|turn| wgpu::BindGroupEntry { binding: 2, resource: turn.as_entire_binding() }));
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sp-render texture copy"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
        }
        queue.submit([encoder.finish()]);
        let done = Arc::new(AtomicBool::new(false));
        let flag = done.clone();
        queue.on_submitted_work_done(move || flag.store(true, Ordering::Release));
        self.in_flight.push_back((source, done));
        if self.in_flight.len() > MOST_IN_FLIGHT {
            self.in_flight.pop_front();
        }
        true
    }

    /// Sends a moving picture its new pixels as a video's planes (see [`YuvPlanes`]), which
    /// the GPU turns into colours: the moving picture must have the planes' size and have been
    /// made for [`PixelOrder::Rgba`] (the GPU writes red first, so the picture is the very bytes
    /// [`Painter::show_rows`] would have sent had the processor turned them into colours, and is
    /// drawn the same). Everything drawn with its picture from now on shows them. False, with
    /// nothing changed, when the planes lack bytes or aren't of that size.
    pub fn show_planes(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        moving: &MovingPicture,
        planes: &YuvPlanes<'_>,
    ) -> bool {
        if moving.picture.image.format != PixelOrder::Rgba.format() {
            return false;
        }
        // A painter that paints on the processor turns the planes into colours there and draws
        // the picture from those pixels: nothing of it waits for the GPU's pass, and the
        // texture is sent them only if the GPU's renderer comes to paint (`moved_unsent`).
        if self.processor.is_some() {
            let (width, height) = (planes.width, planes.height);
            if (moving.picture.width(), moving.picture.height()) != (width, height) {
                return false;
            }
            let Some(pixels) = crate::cpu::pixmap_of_planes(planes) else { return false };
            self.moved_unsent(moving, pixels);
            return true;
        }
        let to_colours = self.to_colours.get_or_insert_with(|| ToColours::new(device));
        if !to_colours.convert(device, queue, planes, moving.texture.get(device)) {
            return false;
        }
        self.renderer.mark_override_image_dirty(&moving.picture.image);
        self.moved(&moving.picture.image, None);
        true
    }

    /// Converts one frame into a GPU picture with a texture of its own. Screens, previews and
    /// thumbnails on this device share that texture. Scenes already built keep the frame they
    /// were given, unless a later one is written into it ([`Painter::picture_from_planes_again`]).
    pub fn picture_from_planes(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        planes: &YuvPlanes<'_>,
    ) -> Option<Picture> {
        let (width, height) = (planes.width, planes.height);
        let most = device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > most || height > most {
            return None;
        }
        let texture = target_texture(device, width, height);
        let to_colours = self.to_colours.get_or_insert_with(|| ToColours::new(device));
        if !to_colours.convert(device, queue, planes, &texture) {
            return None;
        }
        shared_picture(device, texture, PixelOrder::Rgba)
    }

    /// The same of a BGRA texture that is already on the GPU, turned (see [`Painter::show_texture`]).
    /// `None` when it isn't of that kind, or the graphics refuse the pass.
    pub fn picture_from_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        source: wgpu::Texture,
        turn: Turn,
    ) -> Option<Picture> {
        if source.format() != wgpu::TextureFormat::Bgra8Unorm
            || !source.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING)
        {
            return None;
        }
        let (width, height) = (source.width(), source.height());
        let (width, height) = if turn.swapped { (height, width) } else { (width, height) };
        let texture = target_texture(device, width, height);
        self.copy_texture(device, queue, source, &texture, Some(turn)).then_some(())?;
        shared_picture(device, texture, PixelOrder::Bgra)
    }

    /// A video's next picture, as [`Painter::picture_from_planes`] makes one, written into the
    /// texture of `last`, the picture made of the one before, when that is of the same size and
    /// on this device: `last` itself is then handed back, and shows the new pixels wherever it
    /// is drawn from now on, by any painter on the device, as a [`MovingPicture`] does for the
    /// one painter that made it. Every painting sends such a picture's texture to the renderer
    /// again (`paint_on`), so none goes on showing the pixels before.
    ///
    /// A new picture made for each of a video's costs a texture of its size each time, cleared
    /// before it is written, and each renderer that drew one keeps it, and through it the
    /// texture, until its own texture of pictures has no room left: some one to six pictures of
    /// 1920 x 1080 alive at a time.
    ///
    /// The colours are written by one pass on the device's queue, whole, in the order the
    /// passes were handed over: a painting handed over before it draws the pixels before, one
    /// after it the new ones, never part of each. A scene kept with `last` (the picture a fade
    /// starts from) shows the video's newest picture when it is drawn again, as one kept with
    /// the video behind the slide does: whoever wants such a scene to keep its picture hands no
    /// `last` over meanwhile. With no `last`, or one of another size or device or
    /// with no texture, a new picture is made and `last` keeps what it shows.
    pub fn picture_from_planes_again(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        planes: &YuvPlanes<'_>,
        last: Option<&Picture>,
    ) -> Option<Picture> {
        let texture = last.and_then(|last| frame_texture_again(last, device, planes.width, planes.height));
        let (Some(last), Some(texture)) = (last, texture) else {
            return self.picture_from_planes(device, queue, planes);
        };
        let to_colours = self.to_colours.get_or_insert_with(|| ToColours::new(device));
        to_colours.convert(device, queue, planes, &texture).then(|| last.clone())
    }

    /// Where the time went the last time [`Painter::show_planes`] sent a picture (nothing
    /// before the first).
    pub fn planes_work(&self) -> crate::PlanesWork {
        self.to_colours.as_ref().map(|to_colours| to_colours.work).unwrap_or_default()
    }

    /// Gets the painter ready for the first video of this size, on a screen of this size, so
    /// that its first picture, in the middle of the fade into it, costs no more than the next.
    /// On a PC's integrated graphics the first 1080p video's first pictures held the screens
    /// for four tenths of a second, in the painter but not waiting for the GPU, and the same
    /// video shown again didn't: something the painter makes once. Everything that picture is
    /// the first to need is made here: the compute pass [`Painter::show_planes`] uses (the
    /// GPU's compiler takes a moment over it: a tenth of a second on a Mac), the textures a
    /// video's planes of this size go into, room for a picture this size in the renderer's own
    /// texture of pictures, and what the renderer needs for a fade over the whole screen with
    /// a picture in it. One clear picture of this size is turned from planes and faded into,
    /// in a texture of that size, and let go.
    pub fn prepare_video(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
    ) -> Result<(), PaintError> {
        // A lost device refuses nothing: it gives back things that can't be used, and each use of
        // one is an error. So each step looks whether it is still there.
        not_lost()?;
        if self.to_colours.is_none() {
            // A pipeline the graphics refuse is said, by its label, and not kept.
            let made = refused(device, || ToColours::new(device)).map_err(PaintError::Failed)?;
            not_lost()?;
            self.to_colours = Some(made);
        }
        let Some(moving) = self.moving_picture(device, width, height, PixelOrder::Rgba) else { return Ok(()) };
        not_lost()?;
        let (cw, ch) = YuvPlanes::chroma_size(width, height);
        let (luma, chroma) = (vec![16u8; width as usize * height as usize], vec![128u8; cw as usize * ch as usize * 2]);
        // Warm the layout used for most FFmpeg videos on this platform.
        let (chroma, chroma_row) = if cfg!(any(target_os = "macos", windows)) {
            (YuvChroma::Interleaved(&chroma), cw as usize * 2)
        } else {
            let (cb, cr) = chroma.split_at(chroma.len() / 2);
            (YuvChroma::Separate { cb, cr }, cw as usize)
        };
        let planes = YuvPlanes {
            width,
            height,
            luma: &luma,
            luma_row: width as usize,
            chroma,
            chroma_row,
            colours: YuvColours { matrix: YuvMatrix::Bt709, full_range: false },
        };
        self.show_planes(device, queue, &moving, &planes);
        let mut video = Scene::new();
        video.draw_image(&moving.picture.image, vello::kurbo::Affine::IDENTITY);
        let fade = crate::cross_fade(&Scene::new(), &video, 0.5, width, height);
        let target = target_texture(device, width, height);
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        self.paint(device, queue, &fade, &view, width, height)
    }

    /// Gets the compute pass [`Painter::show_texture`] uses ready, which takes a moment (the
    /// GPU's compiler works on it), so that the first picture of a video doesn't. Does nothing
    /// the second time.
    ///
    /// Fails, saying why, if the graphics refuse its pipeline; it is then not kept, so
    /// [`Painter::show_texture`] would ask them for it again.
    pub fn prepare_texture_copy(&mut self, device: &wgpu::Device) -> Result<(), String> {
        if self.swizzle.is_none() {
            self.swizzle = Some(refused(device, || Swizzle::new(device))?);
        }
        // Only a turned picture needs this one, and it has another way: refused, it fails nothing here.
        if self.turning.is_none() {
            self.turning = refused(device, || Turning::new(device)).ok();
        }
        Ok(())
    }

    /// Lets go of the textures [`Painter::show_texture`] held that the GPU has finished with.
    fn retire_finished(&mut self) {
        while self.in_flight.front().is_some_and(|(_, done)| done.load(Ordering::Acquire)) {
            self.in_flight.pop_front();
        }
    }

    /// How many textures sent with [`Painter::show_texture`] are still held, the GPU not
    /// having said it has finished with them as of the last [`Painter::show_texture`] or
    /// [`Painter::paint`].
    pub fn textures_in_flight(&self) -> usize {
        self.in_flight.len()
    }

    /// How many moving pictures' textures are kept: those something may still show, as of the
    /// last painting.
    pub fn moving_pictures(&self) -> usize {
        self.moving.len()
    }

    /// After a scene is painted, lets go of the textures of moving pictures nothing shows any
    /// more. One is kept while more pixels may come for it, and then while any scene drawn
    /// with it is kept (the picture a fade starts from, say), so that scene goes on showing
    /// the pixels sent last.
    fn forget_unused_moving_pictures(&mut self, scene: &Scene, painted_by_renderer: bool) {
        let renderer = &mut self.renderer;
        self.moving.retain_mut(|kept| {
            let still_used = kept.still_used(scene, painted_by_renderer);
            if !still_used {
                renderer.override_image(&kept.image, None);
            }
            still_used
        });
        let moving = &self.moving;
        self.unsent.retain(|(_, owed)| moving.iter().any(|kept| kept.image.data.id() == *owed));
        self.unsent_sides.retain(|(_, owed, _)| moving.iter().any(|kept| kept.image.data.id() == *owed));
    }

    /// Paints into a view of a texture made by [`target_texture`] with the same size.
    ///
    /// The painter's working memory on the GPU is sized from what it draws. The call waits for
    /// the GPU to work the picture out (not to fill in its pixels), looks at whether it had the
    /// room, and works it out again with more if not. So `Ok` means the whole picture was sent
    /// to be drawn, and an error that nothing was: the texture keeps what it had.
    ///
    /// Two things are taken on trust. A picture that was painted at this size before and had
    /// room (a playing video, frame after frame) is not looked at again. And the wait is short:
    /// four tenths of a second for each run of the picture on a Mac's or a discrete GPU (four
    /// times that on an integrated one of a PC, sixteen on one that runs on the processor),
    /// and four of those at most, after which the picture is given up with
    /// [`PaintError::NotNow`], so that a thread drawing for an audience is never held for long
    /// by a GPU that is stuck. A GPU seen to finish what was given up, only slowly, is given
    /// longer the next time, up to four seconds a run, so a heavy slide appears, later.
    pub fn paint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        target: &wgpu::TextureView,
        w: u32,
        h: u32,
    ) -> Result<(), PaintError> {
        self.paint_on(device, queue, scene, target, w, h, Color::BLACK)
    }

    /// Paints as [`Painter::paint`] does, on clear rather than black: where the scene draws
    /// nothing the texture is left clear, for a see-through screen. The texture then holds each
    /// pixel's colour as it is with how solid it is beside it (straight alpha: the renderer
    /// works premultiplied, and divides the colours by the alpha as it writes them).
    pub fn paint_see_through(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        target: &wgpu::TextureView,
        w: u32,
        h: u32,
    ) -> Result<(), PaintError> {
        self.paint_on(device, queue, scene, target, w, h, Color::TRANSPARENT)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_on(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        target: &wgpu::TextureView,
        w: u32,
        h: u32,
        base_color: Color,
    ) -> Result<(), PaintError> {
        crate::unless_lost(|| self.paint_now(device, queue, scene, target, w, h, base_color))
            .unwrap_or_else(|| Err(the_loss()))
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_now(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        target: &wgpu::TextureView,
        w: u32,
        h: u32,
        base_color: Color,
    ) -> Result<(), PaintError> {
        self.paints += 1;
        self.retire_finished();
        if self.paint_with_processor(queue, scene, target, w, h, base_color == Color::TRANSPARENT).is_some() {
            self.forget_unused_moving_pictures(scene, false);
            return Ok(());
        }
        // Nothing to be seen: the texture is cleared, whatever keeps the renderer from drawing.
        let texture = target.texture();
        if shows_nothing(scene, base_color == Color::TRANSPARENT)
            && texture.usage().contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
            && (texture.width(), texture.height()) == (w, h)
        {
            clear(device, queue, target, base_color == Color::TRANSPARENT);
            // (Its copies of the last scene's pictures would keep their textures until it paints
            // again. The GPU has its own hold on those it still draws from.)
            self.renderer.forget_last_frame();
            self.forget_unused_moving_pictures(scene, false);
            return Ok(());
        }
        self.paint_with_renderer(device, queue, scene, target, w, h, base_color)
    }

    /// Paints with the GPU's renderer: what [`Painter::paint`] says of it.
    #[allow(clippy::too_many_arguments)]
    fn paint_with_renderer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        target: &wgpu::TextureView,
        w: u32,
        h: u32,
        base_color: Color,
    ) -> Result<(), PaintError> {
        let params = RenderParams { base_color, width: w, height: h, antialiasing_method: AaConfig::Area };
        self.send_unsent(device, queue);
        // A scene of plain colour fills only (no text, gradient or picture) makes vello 0.12 take
        // a shortcut that throws its picture atlas away while still counting the pictures in it
        // as uploaded, so the next picture drawn from it comes out black. Such a scene is given a
        // gradient no one can see, so it takes the usual way.
        if scene.encoding().resources.patches.is_empty() {
            let mut padded = scene.clone();
            let unseen = vello::peniko::Gradient::new_linear((0.0, 0.0), (1.0, 0.0))
                .with_stops([Color::TRANSPARENT, Color::TRANSPARENT]);
            padded.fill(
                vello::peniko::Fill::NonZero,
                vello::kurbo::Affine::IDENTITY,
                &unseen,
                None,
                &vello::kurbo::Rect::new(0.0, 0.0, 1.0, 1.0),
            );
            let done = self.renderer.render_to_texture(device, queue, &padded, target, &params);
            self.forget_unused_moving_pictures(scene, true);
            return done.map_err(PaintError::from);
        }
        // The display and thumbnail renderers have different atlases. Give each the texture
        // only for this render, so an atlas cannot keep old video textures alive on its own.
        let frames = frame_textures(scene, device);
        for (image, texture) in &frames {
            let whole = wgpu::TexelCopyTextureInfoBase {
                texture: texture.clone(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            };
            self.renderer.override_image(image, Some(whole));
        }
        let done = self.renderer.render_to_texture(device, queue, scene, target, &params);
        for (image, _) in frames {
            self.renderer.override_image(image, None);
        }
        self.forget_unused_moving_pictures(scene, true);
        done.map_err(PaintError::from)
    }

    /// Paints the scene on the processor and sends the finished pixels into the target's
    /// texture, giving the finished picture when it did (painted ahead by the worker's thread,
    /// if it was asked for, or else here). `None`, with nothing touched, for a painter that
    /// paints on the GPU, a scene the processor's painter cannot paint whole (the reason is kept
    /// for [`Painter::take_left_to_gpu`]), or a target pixels cannot be sent into: the GPU's
    /// renderer then paints it.
    fn paint_with_processor(
        &mut self,
        queue: &wgpu::Queue,
        scene: &Scene,
        target: &wgpu::TextureView,
        w: u32,
        h: u32,
        see_through: bool,
    ) -> Option<Arc<crate::cpu::Painted>> {
        self.processor.as_ref()?;
        let texture = target.texture();
        if texture.format() != wgpu::TextureFormat::Rgba8Unorm
            || !texture.usage().contains(wgpu::TextureUsages::COPY_DST)
            || (texture.width(), texture.height()) != (w, h)
        {
            let on = self.processor.as_mut()?;
            on.left += 1;
            on.why = Some(crate::NotDrawn::Unknown("a texture pixels cannot be sent into"));
            return None;
        }
        let painted = self.processor_picture(scene, w, h, see_through)?;
        queue.write_texture(
            texture.as_image_copy(),
            painted.bytes(),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        Some(painted)
    }

    /// The scene painted on the processor (painted ahead by the worker's thread, if it was
    /// asked for, or else here), and counted as a picture handed over. `None` for a painter
    /// that paints on the GPU or a scene the processor's painter cannot paint whole (the
    /// reason is kept for [`Painter::take_left_to_gpu`]).
    fn processor_picture(
        &mut self,
        scene: &Scene,
        w: u32,
        h: u32,
        see_through: bool,
    ) -> Option<Arc<crate::cpu::Painted>> {
        // The pictures whose pixels are in textures: the moving pictures made here.
        let moving = self.moving_now(scene);
        let on = self.processor.as_mut()?;
        // Painted ahead, if it was asked for: known by the scene's content.
        let key = on.worker.as_ref().map(|_| crate::worker::key_of(scene, w, h, see_through, &moving));
        let ahead = key.and_then(|key| on.worker.as_ref()?.finished(key));
        let painted = match ahead {
            Some(painted) => {
                on.from_worker += u64::from(painted.is_ok());
                painted
            }
            None => {
                let painting = std::time::Instant::now();
                let painted = on.painter.paint_kept(scene, w, h, see_through, &moving);
                on.took += painting.elapsed();
                // Kept for whoever draws this scene next (the side of a fade that starts
                // from it), as one painted ahead is.
                if let (Some(key), Some(worker)) = (key, &on.worker) {
                    worker.keep(key, painted.clone());
                }
                painted
            }
        };
        match painted {
            Ok(painted) => {
                on.painted += 1;
                Some(painted)
            }
            Err(why) => {
                on.left += 1;
                on.why = Some(why);
                None
            }
        }
    }

    /// Paints a whole picture (on black) on the processor and gives its pixels, with nothing
    /// sent to the GPU: for a screen shown with no window, through the display hardware's own
    /// planes. `None` for a painter that paints on the GPU, or a scene the processor's painter
    /// cannot paint whole (the reason is kept for [`Painter::take_left_to_gpu`]): it is then
    /// painted into a texture as any picture is.
    pub fn paint_pixels(&mut self, scene: &Scene, w: u32, h: u32) -> Option<Pixels> {
        self.paint_pixels_on(scene, w, h, false)
    }

    /// As [`Painter::paint_pixels`], painted on clear: each pixel keeps how solid it is, its
    /// colours multiplied by that. What a see-through screen shown through the display's
    /// planes puts on a plane as it is (the picture over black), and makes its key from.
    pub fn paint_pixels_clear(&mut self, scene: &Scene, w: u32, h: u32) -> Option<Pixels> {
        self.paint_pixels_on(scene, w, h, true)
    }

    fn paint_pixels_on(&mut self, scene: &Scene, w: u32, h: u32, clear: bool) -> Option<Pixels> {
        self.processor.as_ref()?;
        self.paints += 1;
        self.retire_finished();
        let painted = self.processor_picture(scene, w, h, clear)?;
        self.forget_unused_moving_pictures(scene, false);
        Some(Pixels(painted.pixmap().clone()))
    }

    /// The pixels of a fade's side kept whole, when it was painted on the processor: what a
    /// screen shown on the display hardware's planes puts on a plane of its own.
    pub fn side_pixels(&self, side: &CachedSide) -> Option<Pixels> {
        if side.is_split() { None } else { self.kept_pixels(side) }
    }

    /// The pixels of the slide's own part of a side kept in two parts
    /// ([`Painter::cache_split`]), when it was painted on the processor: what a screen shown
    /// on the display hardware's planes puts on the plane above a video's.
    pub fn over_pixels(&self, side: &CachedSide) -> Option<Pixels> {
        if side.is_split() { self.kept_pixels(side) } else { None }
    }

    fn kept_pixels(&self, side: &CachedSide) -> Option<Pixels> {
        let id = side.picture.picture.image.data.id();
        let kept = self.moving.iter().find(|kept| kept.image.data.id() == id)?;
        Some(Pixels(kept.pixels.clone()?))
    }

    /// Call when nothing more will be drawn for a while: GPU memory that a heavy picture made
    /// the painter take is given back. Costs nothing after ordinary slides, and never waits.
    ///
    /// The GPU lets the memory go once the last picture that used it has left it, and only
    /// when the device is next looked at. So this returns `false` while that is still to come:
    /// call it again in a moment (each call looks at the device), until it returns `true`.
    ///
    /// What was kept for what moved goes too, where it otherwise stayed until the next
    /// painting: the textures and pixels of moving pictures nothing holds any longer (a
    /// fade's side), and on the processor's painter the finished pictures nobody asked for
    /// in the newest drawings (`Worker::let_stale_go`). A Raspberry Pi 4 that had shown two
    /// videos kept 58 MB of such pictures for as long as its screens stayed clear.
    pub fn rest(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        // A device that is lost has nothing to give back.
        crate::unless_lost(|| {
            if let Some(worker) = self.processor.as_ref().and_then(|on| on.worker.as_ref()) {
                worker.let_stale_go();
            }
            self.forget_unused_moving_pictures(&Scene::new(), false);
            self.renderer.rest(device, queue)
        })
        .unwrap_or(true)
    }

    /// Call before drawing something new (another slide, another picture behind it): pictures
    /// drawn before and not drawn again now make room for new ones, so the renderer's texture of
    /// pictures (see [`Painter::pictures_texture_side`]) does not grow for good because three
    /// large ones came one after another. Sends nothing and lets nothing go.
    pub fn something_new(&mut self) {
        self.renderer.age_pictures();
    }

    /// Whether the renderer's texture of pictures has grown larger than ordinary slides need, so
    /// that [`Painter::shrink_pictures`] would give some of it back.
    pub fn pictures_outgrown(&self) -> bool {
        self.pictures_texture_side() > PICTURES_AT_REST
    }

    /// Whether the texture may be made small ([`Painter::shrink_pictures`]) while the screens show
    /// these: not while one has a picture so large that the small texture has no room for another
    /// like it. A fade to the next would need both, and have it grow again at each change.
    pub fn may_shrink_pictures<'a>(shown: impl IntoIterator<Item = &'a Scene>) -> bool {
        let two_fit = |w: u32, h: u32| {
            let fit = |w: u32, h: u32| w <= PICTURES_AT_REST / 2 && h <= PICTURES_AT_REST;
            fit(w, h) || fit(h, w)
        };
        !shown.into_iter().any(|scene| {
            let mut patches = scene.encoding().resources.patches.iter();
            patches.any(|patch| matches!(patch, Patch::Image { image, .. } if !two_fit(image.width, image.height)))
        })
    }

    /// Gives back what the renderer's texture of pictures has grown by, if it has outgrown its
    /// ordinary size: a new one of that size takes its place at once, empty and ready. Call only
    /// while nothing moves: a picture on screen is sent to the GPU again when it is next drawn.
    /// Says whether it did; the GPU lets the old one go later, as [`Painter::rest`] says.
    pub fn shrink_pictures(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<bool, PaintError> {
        self.renderer.shrink_pictures(device, queue, PICTURES_AT_REST).map_err(PaintError::from)
    }

    /// How many pictures the painter has been asked for.
    pub fn paints(&self) -> u64 {
        self.paints
    }

    /// The bytes of GPU memory the painter keeps ready between pictures.
    pub fn spare_bytes(&self) -> u64 {
        self.renderer.spare_bytes()
    }

    /// How many times a picture had to be worked out again because it needed more room than the
    /// pictures before it.
    pub fn reruns(&self) -> u64 {
        self.renderer.scratch_reruns()
    }

    /// How many times a picture was sent to the GPU to be worked out: once for one that had
    /// room, once more for each time it was worked out again, and not at all for one already
    /// known to be too heavy.
    pub fn runs(&self) -> u64 {
        self.renderer.scratch_runs()
    }

    /// How long [`Painter::paint`] has waited for the GPU, in all, checking whether pictures
    /// fitted: the rest of a paint's time is the painter's own work.
    pub fn gpu_waited(&self) -> std::time::Duration {
        self.renderer.gpu_waited()
    }

    /// Whether what is painted from now on is painted aside, and whether it was until now: a
    /// picture nobody must wait for (the operator's preview). Where the early stages run on the
    /// processor ([`early_stages_on_processor`]) it then never waits for the graphics, and no
    /// other picture waits for it. Ask [`Painter::room_aside`] first.
    pub fn set_aside(&mut self, aside: bool) -> bool {
        self.renderer.set_aside(aside)
    }

    /// Whether pictures are painted aside now (see [`Painter::set_aside`]).
    pub fn is_aside(&self) -> bool {
        self.renderer.is_aside()
    }

    /// Whether the graphics have finished everything painted aside. Never waits.
    pub fn room_aside(&self, device: &wgpu::Device) -> bool {
        self.renderer.room_aside(device)
    }

    /// Counts pictures the graphics never finish, `asides` of them painted aside, for as long as
    /// what this gives back is kept. For tests of graphics that stand still.
    pub fn pretend_unfinished(&self, others: usize, asides: usize) -> impl Send + use<> {
        self.renderer.pretend_unfinished(others, asides)
    }

    /// Where the painter's own time has gone, in all, apart from waiting for the GPU: running
    /// totals, to be read before and after some painting (see [`vello::PaintWork`]).
    pub fn work(&self) -> vello::PaintWork {
        self.renderer.paint_work()
    }

    /// The side in pixels of the square texture the renderer keeps the pictures it draws in
    /// (0 before anything is painted).
    pub fn pictures_texture_side(&self) -> u32 {
        self.renderer.atlas_side()
    }

    /// Sets how long one [`Painter::paint`] waits for the GPU before it gives the picture up
    /// with [`PaintError::NotNow`]; `None` is the usual wait. For tests of what happens when
    /// the GPU is too slow.
    pub fn wait_at_most(&mut self, wait: Option<std::time::Duration>) {
        self.renderer.set_longest_wait(wait);
    }

    /// Sets how many times one [`Painter::paint`] works a picture out before it gives it up;
    /// `None` is the usual number. For tests of a picture that goes on needing more room.
    pub fn work_out_at_most(&mut self, times: Option<usize>) {
        self.renderer.set_most_runs(times);
    }

    /// Has the next `pictures` pictures dropped as macOS drops the pictures of an app whose
    /// GPU work faulted: nothing of them reaches the GPU. For tests of what such a picture
    /// leaves behind.
    pub fn drop_pictures(&mut self, pictures: u32) {
        self.renderer.drop_frames(pictures);
    }

    /// Keeps the painter's working memory at these sizes whatever is drawn, as the renderer did
    /// before it sized it from the picture; a picture that needs more is then an error. For
    /// tests that compare the two ways.
    pub fn keep_scratch_at(&mut self, sizes: Option<vello::ScratchSizes>) {
        self.renderer.set_fixed_scratch(sizes);
    }
}

/// Whether a scene painted on black (or on clear) leaves it as it is: plain fills alone, each
/// clear, or solid black on black. What a screen with nothing on it is drawn as, unless its
/// colour is another. [`Painter::paint`] clears the texture for one, without the renderer.
pub fn shows_nothing(scene: &Scene, on_clear: bool) -> bool {
    const BLACK: u32 = u32::from_ne_bytes([0, 0, 0, 255]);
    let drawn = scene.encoding();
    // (A plain fill's one word is its colour; any other kind of drawing is ruled out by its tag.)
    drawn.draw_data.iter().all(|colour| *colour == 0 || (*colour == BLACK && !on_clear))
        && drawn.draw_tags.iter().all(|tag| *tag == DrawTag::COLOR)
}

/// Clears a texture to black, or to clear, by an empty pass.
fn clear(device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::TextureView, to_clear: bool) {
    let colour = if to_clear { wgpu::Color::TRANSPARENT } else { wgpu::Color::BLACK };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("sp-render clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(colour), store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    }));
    queue.submit([encoder.finish()]);
    // (As after a fade's step: lets go of what the GPU has finished with.)
    let _ = device.poll(wgpu::PollType::Poll);
}

/// A texture the painter can draw into, that can be shown, copied to a window or read back.
/// Sizes of zero are raised to one pixel.
///
/// Where slides are painted on the processor ([`slides_on_processor`](crate::slides_on_processor):
/// a Raspberry Pi) the texture can also have pixels sent into it, which is how a finished
/// picture gets there. Everywhere else it is exactly what it always was.
pub fn target_texture(device: &wgpu::Device, w: u32, h: u32) -> wgpu::Texture {
    target_texture_for(device, w, h, crate::slides_on_processor(&device.adapter_info()))
}

/// As [`target_texture`], saying outright whether pictures painted on the processor are to be
/// sent into it (`on_processor`), whatever the graphics are: for a painter told to paint that
/// way with [`Painter::paint_on_processor`], as tests do.
pub fn target_texture_for(device: &wgpu::Device, w: u32, h: u32, on_processor: bool) -> wgpu::Texture {
    let mut usage = wgpu::TextureUsages::STORAGE_BINDING
        | wgpu::TextureUsages::TEXTURE_BINDING
        | wgpu::TextureUsages::RENDER_ATTACHMENT
        | wgpu::TextureUsages::COPY_SRC;
    if on_processor {
        usage |= wgpu::TextureUsages::COPY_DST;
    }
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sp-render target"),
        size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage,
        view_formats: &[],
    })
}

/// Reads a texture back from the GPU as tightly packed RGBA rows. Blocks until done.
pub fn read_pixels(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> Result<Vec<u8>, String> {
    read_back(device, queue, texture, None)
}

/// Reads a texture back as `read_pixels` does, for a thread that shares the device with others
/// drawing on it (Remote Control's): it never waits inside the device, which would hold up the
/// other threads' work meanwhile, but looks every millisecond whether the copy has come, for at
/// most `within`.
pub fn read_pixels_gently(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    within: std::time::Duration,
) -> Result<Vec<u8>, String> {
    read_back(device, queue, texture, Some(within))
}

fn read_back(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    gently: Option<std::time::Duration>,
) -> Result<Vec<u8>, String> {
    crate::unless_lost(|| read_back_now(device, queue, texture, gently))
        .unwrap_or_else(|| Err("The graphics device was lost.".to_owned()))
}

fn read_back_now(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    gently: Option<std::time::Duration>,
) -> Result<Vec<u8>, String> {
    let (w, h) = (texture.width(), texture.height());
    let row = w as usize * 4;
    // The GPU requires each row of a copy to start on a 256-byte boundary.
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
    let padded_row = row.div_ceil(align) * align;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sp-render readback"),
        size: (padded_row * h as usize) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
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
    queue.submit([encoder.finish()]);

    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    // The answer may be dropped without being given, the copy made all the same: the graphics
    // library (wgpu-core 30.0.2) does that when another thread sets a window's surface up at
    // this moment and that set-up meets work handed to the GPU meanwhile. Neither way waits for
    // an answer that cannot come any more (the channel closes with it), and the buffer itself
    // then says, below, whether the copy is in it.
    match gently {
        None => {
            device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
            if let Ok(mapped) = rx.recv() {
                mapped.map_err(|e| e.to_string())?;
            }
        }
        Some(within) => {
            let until = std::time::Instant::now() + within;
            loop {
                device.poll(wgpu::PollType::Poll).map_err(|e| e.to_string())?;
                match rx.try_recv() {
                    Ok(mapped) => break mapped.map_err(|e| e.to_string())?,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    Err(std::sync::mpsc::TryRecvError::Empty) if std::time::Instant::now() >= until => {
                        return Err("The GPU took too long to give the picture back.".to_owned());
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        std::thread::sleep(std::time::Duration::from_millis(1))
                    }
                }
            }
        }
    }
    let mapped = slice.get_mapped_range().map_err(|e| format!("The copy was lost: {e}"))?;
    let mut pixels = Vec::with_capacity(row * h as usize);
    for padded in mapped.chunks(padded_row) {
        pixels.extend_from_slice(&padded[..row]);
    }
    Ok(pixels)
}

/// One side of a fade (the picture it starts from, or the one it ends at) kept as a picture in
/// a GPU texture, so a fade draws each slide once and then only blends: see
/// [`Painter::cache_whole`] and [`Painter::cache_split`]. Drawn with [`CachedSide::scene`],
/// which stands in for the scene the picture was made from in [`transition`](crate::transition).
/// Its texture goes when it is let go (and the painter has next painted).
pub struct CachedSide {
    picture: MovingPicture,
    /// The part drawn live over which the picture lies, if the side was cached in two parts.
    under: Option<Scene>,
    scene: Scene,
    /// The pixels its texture is still owed ([`Painter::send_sides_late`]); nothing otherwise.
    owed: Owed,
    /// What the picture of a side cached in two parts was painted from
    /// ([`Painter::over_content`]), when that is a picture that stays the same.
    content: Option<OverContent>,
}

/// What decides the pixels of a slide's own part painted on clear, at a size: two such parts
/// with the same content are the same picture ([`Painter::over_content`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverContent(crate::worker::Key);

impl CachedSide {
    /// What draws this side.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// True when the side's lower part is drawn live (see [`Painter::cache_split`]).
    pub fn is_split(&self) -> bool {
        self.under.is_some()
    }

    /// The part drawn live below the picture of a side cached in two parts: what
    /// [`FadeBlend::draw_over`](crate::FadeBlend::draw_over) is drawn over.
    pub fn under(&self) -> Option<&Scene> {
        self.under.as_ref()
    }

    /// Puts a newer lower part under the picture of a side cached in two parts (a playing
    /// video's picture that was copied, not sent into its texture). Does nothing for another.
    pub fn set_under(&mut self, under: Scene) {
        if self.under.is_some() {
            self.scene = Self::compose(Some(&under), &self.picture);
            self.under = Some(under);
        }
    }

    fn compose(under: Option<&Scene>, picture: &MovingPicture) -> Scene {
        let mut scene = under.cloned().unwrap_or_default();
        scene.draw_image(&picture.picture.image, vello::kurbo::Affine::IDENTITY);
        scene
    }

    /// Whether the picture of a side cached in two parts ([`Painter::cache_split`]) was painted
    /// from this content: a slide's part with the same content need not be painted again, and
    /// a fade from this side to it would be one between two pictures that are the same.
    pub fn over_is(&self, content: OverContent) -> bool {
        self.content == Some(content)
    }

    /// The side's size in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.picture.picture.width(), self.picture.picture.height())
    }

    /// A view of the side's texture, for [`FadeBlend`](crate::FadeBlend). Only a whole side is a
    /// picture by itself; a split one's texture is clear where the picture below shows, with
    /// each pixel's colour as it is and how solid it is beside it (straight alpha).
    /// (Made now, if nothing has drawn from the side before: [`MovingTexture`].)
    pub(crate) fn view(&self, device: &wgpu::Device) -> wgpu::TextureView {
        self.picture.texture.get(device).create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// Sends the side's texture the pixels it is still owed ([`Painter::send_sides_late`]),
    /// before something that is not the painter draws from it.
    pub(crate) fn send(&self, device: &wgpu::Device, queue: &wgpu::Queue) {
        send_owed(queue, self.picture.texture.get(device), &self.owed);
    }

    /// The bytes of GPU memory the side's own texture takes (the renderer keeps a copy of its
    /// own as well, while the side is drawn).
    pub fn texture_bytes(&self) -> u64 {
        u64::from(self.picture.picture.width()) * u64::from(self.picture.picture.height()) * 4
    }
}

impl Painter {
    /// Paints a scene into a moving picture's texture, which has the target's size, on black
    /// (`transparent` false) or on clear, and has the renderer take the new pixels.
    fn paint_into(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        into: &MovingPicture,
        transparent: bool,
    ) -> Result<Owed, PaintError> {
        let (w, h) = (into.picture.width(), into.picture.height());
        // Painted on the processor, the side keeps its pixels there too, and the scenes of its
        // fade are painted from them.
        self.paints += 1;
        self.retire_finished();
        // Its texture is sent them only when something draws from it, where that was asked
        // for (`send_sides_late`): the texture is one `moving_picture` made, which takes them.
        if self.sides_late
            && let Some(painted) = self.processor_picture(scene, w, h, transparent)
        {
            self.forget_unused_moving_pictures(scene, false);
            self.moved(&into.picture.image, Some(painted.pixmap().clone()));
            let owed: Owed = Arc::new(Mutex::new(Some((painted.pixmap().clone(), transparent))));
            self.unsent_sides.push((into.texture.clone(), into.picture.image.data.id(), owed.clone()));
            return Ok(owed);
        }
        // (Asked once: a scene the processor's painter left to the GPU just above is not
        // asked of it again.)
        let view = self
            .texture_of(device, &into.texture, &into.picture.image)
            .create_view(&wgpu::TextureViewDescriptor::default());
        let painted =
            if self.sides_late { None } else { self.paint_with_processor(queue, scene, &view, w, h, transparent) };
        if let Some(painted) = painted {
            self.forget_unused_moving_pictures(scene, false);
            self.renderer.mark_override_image_dirty(&into.picture.image);
            self.moved(&into.picture.image, Some(painted.pixmap().clone()));
            return Ok(Owed::default());
        }
        let base = if transparent { Color::TRANSPARENT } else { Color::BLACK };
        self.paint_with_renderer(device, queue, scene, &view, w, h, base)?;
        self.renderer.mark_override_image_dirty(&into.picture.image);
        self.moved(&into.picture.image, None);
        Ok(Owed::default())
    }

    /// (Where sides are sent late, a side's texture is made only when something draws from it:
    /// one painted on the processor is shown from its pixels, and most often nothing does.)
    fn cache_texture(&mut self, device: &wgpu::Device, w: u32, h: u32) -> Result<MovingPicture, PaintError> {
        let now = !(self.sides_late && self.processor.is_some());
        self.moving_picture_made(device, w, h, PixelOrder::Rgba, now)
            .ok_or_else(|| PaintError::Failed("a picture this size cannot be kept on the GPU".to_owned()))
    }

    /// Paints a whole picture (as [`build_layers`](crate::build_layers) makes it, solid) once
    /// into a texture, to be drawn from it for as long as a fade lasts.
    pub fn cache_whole(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        w: u32,
        h: u32,
    ) -> Result<CachedSide, PaintError> {
        let picture = self.cache_texture(device, w, h)?;
        let owed = self.paint_into(device, queue, scene, &picture, false)?;
        Ok(CachedSide { scene: CachedSide::compose(None, &picture), picture, under: None, owed, content: None })
    }

    /// As [`Painter::cache_whole`], painted on clear: a side of a see-through screen's fade,
    /// each pixel as solid as it was painted. For a screen shown through the display's planes
    /// by a painter on the processor, which puts the side's pixels ([`Painter::side_pixels`])
    /// on a plane of its own; an error for any other painter.
    pub fn cache_whole_clear(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        w: u32,
        h: u32,
    ) -> Result<CachedSide, PaintError> {
        if !(self.sides_late && self.paints_on_processor()) {
            return Err(PaintError::Failed("see-through pictures are not kept as pixels by this painter".to_owned()));
        }
        let picture = self.cache_texture(device, w, h)?;
        let owed = self.paint_into(device, queue, scene, &picture, true)?;
        Ok(CachedSide { scene: CachedSide::compose(None, &picture), picture, under: None, owed, content: None })
    }

    /// Keeps a whole, solid picture put together outside the painter (a slide over a video's
    /// last picture, made from the display's own memory: a screen on a display's planes) as a
    /// side of a fade, as [`Painter::cache_whole`] keeps one it paints on the processor: its
    /// pixels are kept there ([`Painter::side_pixels`]), and its texture is sent them when
    /// something draws from it. Only a painter that paints on the processor keeps pixels.
    pub fn cache_pixels(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pixels: &Pixels,
    ) -> Result<CachedSide, PaintError> {
        self.cache_pixels_over(device, queue, None, pixels)
    }

    /// As [`Painter::cache_pixels`], for a slide's own part, clear where `under`, which is drawn
    /// live, shows: a side in two parts, as [`Painter::cache_split`] keeps one.
    pub fn cache_split_pixels(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        under: Scene,
        pixels: &Pixels,
    ) -> Result<CachedSide, PaintError> {
        self.cache_pixels_over(device, queue, Some(under), pixels)
    }

    fn cache_pixels_over(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        under: Option<Scene>,
        pixels: &Pixels,
    ) -> Result<CachedSide, PaintError> {
        if !self.paints_on_processor() {
            return Err(PaintError::Failed("pictures are not kept as pixels by this painter".to_owned()));
        }
        let (w, h) = (u32::from(pixels.0.width()), u32::from(pixels.0.height()));
        let picture = self.cache_texture(device, w, h)?;
        self.moved(&picture.picture.image, Some(pixels.0.clone()));
        let owed: Owed = Arc::new(Mutex::new(Some((pixels.0.clone(), under.is_some()))));
        if self.sides_late {
            self.unsent_sides.push((picture.texture.clone(), picture.picture.image.data.id(), owed.clone()));
        } else if send_owed(queue, &self.texture_of(device, &picture.texture, &picture.picture.image), &owed) {
            self.renderer.mark_override_image_dirty(&picture.picture.image);
        }
        Ok(CachedSide { scene: CachedSide::compose(under.as_ref(), &picture), picture, under, owed, content: None })
    }

    /// Keeps a picture already painted whole (a screen's window's, into a texture
    /// [`target_texture`] made) in a texture of its own, to be drawn from for as long as a fade
    /// lasts, as [`Painter::cache_whole`] keeps one it paints: a copy on the GPU, with nothing
    /// painted again.
    pub fn cache_copy(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        painted: &wgpu::Texture,
    ) -> Result<CachedSide, PaintError> {
        if painted.format() != wgpu::TextureFormat::Rgba8Unorm
            || !painted.usage().contains(wgpu::TextureUsages::COPY_SRC)
        {
            return Err(PaintError::Failed("the picture can't be copied".to_owned()));
        }
        let (w, h) = (painted.width(), painted.height());
        let picture = self.cache_texture(device, w, h)?;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_texture(
            painted.as_image_copy(),
            self.texture_of(device, &picture.texture, &picture.picture.image).as_image_copy(),
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        self.renderer.mark_override_image_dirty(&picture.picture.image);
        self.moved(&picture.picture.image, None);
        Ok(CachedSide {
            scene: CachedSide::compose(None, &picture),
            picture,
            under: None,
            owed: Owed::default(),
            content: None,
        })
    }

    /// Paints the part of a picture above its media (`over`, see [`Parts`](crate::Parts)) once
    /// into a texture on clear, to be drawn over `under`, which is drawn live each time.
    pub fn cache_split(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        under: Scene,
        over: &Scene,
        w: u32,
        h: u32,
    ) -> Result<CachedSide, PaintError> {
        let content = self.over_content(over, w, h);
        let picture = self.cache_texture(device, w, h)?;
        let owed = self.paint_into(device, queue, over, &picture, true)?;
        let scene = CachedSide::compose(Some(&under), &picture);
        Ok(CachedSide { scene, picture, under: Some(under), owed, content })
    }

    /// What decides the pixels of a slide's own part (`over`, see [`Parts`](crate::Parts))
    /// painted on clear at a size, to be held against a side kept before
    /// ([`CachedSide::over_is`]). `None` for a part drawn with a picture that moves (a video
    /// on a layer above the slide): its pixels are others each time.
    pub fn over_content(&self, over: &Scene, w: u32, h: u32) -> Option<OverContent> {
        let key = crate::worker::key_of(over, w, h, true, &self.moving_now(over));
        (!key.moves()).then_some(OverContent(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::{AdapterInfo, Backend, DeviceType};

    #[test]
    fn only_a_scene_that_changes_nothing_shows_nothing() {
        use vello::{kurbo::Affine, kurbo::Rect, peniko::Fill};
        let filled = |colours: &[Color]| {
            let mut scene = Scene::new();
            for colour in colours {
                scene.fill(Fill::NonZero, Affine::IDENTITY, *colour, None, &Rect::new(0.0, 0.0, 9.0, 9.0));
            }
            scene
        };
        assert!(shows_nothing(&filled(&[]), false) && shows_nothing(&filled(&[]), true));
        assert!(shows_nothing(&filled(&[Color::BLACK, Color::BLACK, Color::TRANSPARENT]), false));
        assert!(shows_nothing(&filled(&[Color::TRANSPARENT]), true));
        assert!(!shows_nothing(&filled(&[Color::BLACK]), true), "black on clear is seen");
        assert!(!shows_nothing(&filled(&[Color::BLACK, Color::from_rgb8(0, 0, 1)]), false));
        assert!(!shows_nothing(&filled(&[Color::BLACK.with_alpha(0.5)]), true));
        let mut cut = filled(&[Color::BLACK]);
        cut.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &Rect::new(0.0, 0.0, 9.0, 9.0));
        cut.pop_layer();
        assert!(!shows_nothing(&cut, false), "anything but plain fills is the renderer's");
    }

    /// Words with nothing under them, as on a see-through screen, are something to be seen.
    #[test]
    fn words_alone_are_never_nothing() {
        use sp_model::{Object, Rgba, Role, Slide, Theme};
        let slide = Slide::new(vec![Object::text(Role::primary(), "Grace")]);
        let mut fonts = crate::Fonts::bundled_only();
        let white = Rgba { r: 255, g: 255, b: 255, a: 255 };
        for fill in [white, Rgba { r: 0, g: 0, b: 0, a: 255 }] {
            let mut theme = Theme::builtin();
            for look in theme.templates.iter_mut().flat_map(|template| &mut template.boxes) {
                (look.fill, look.outline_width, look.shadow) = (fill, 0.0, false);
            }
            let layers = crate::Layers {
                media: None,
                ndi_media: None,
                media_fit: sp_model::ImageFit::Fill,
                slide: Some(&slide),
                overlay: None,
                time: 0.0,
                backdrop: None,
                backdrop_picture: None,
                mask: [0.0; 4],
                announcement: None,
                waiting: None,
                placement: crate::Placement::default(),
            };
            let words = crate::build_layer_parts(&mut fonts, &layers, &theme, 1920, 1080).over;
            assert!(!shows_nothing(&words, true), "{fill:?} on clear");
            assert!(fill != white || !shows_nothing(&words, false), "white on black");
        }
    }

    #[test]
    fn a_processor_painted_moving_picture_stays_while_a_scene_holds_it() {
        let mut kept = KeptMoving {
            image: ImageData {
                data: clear_pixels(1, 1).unwrap(),
                format: PixelOrder::Rgba.format(),
                alpha_type: ImageAlphaType::Alpha,
                width: 1,
                height: 1,
            },
            texture: MovingTexture::later(1, 1),
            held: Weak::new(),
            painted: false,
            version: 0,
            pixels: None,
        };
        let mut fade_start = Scene::new();
        fade_start.draw_image(&kept.image, vello::kurbo::Affine::IDENTITY);
        assert!(kept.still_used(&fade_start, false));
        assert!(!kept.painted);

        let next_slide = Scene::new();
        assert!(kept.still_used(&next_slide, false));
        drop(fade_start);
        assert!(!kept.still_used(&next_slide, false));
    }

    /// The Metal text of a compute shader, as the graphics library writes it for a Mac with
    /// macOS 11 (Metal's language 2.3), with or without the attribute that says how many
    /// threads its workgroup has.
    #[cfg(target_os = "macos")]
    fn metal_text(shader: &str, workgroup_attribute: bool) -> String {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(shader).expect("the shader parses");
        let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .expect("the shader is valid");
        let options = naga::back::msl::Options {
            lang_version: (2, 3),
            emit_workgroup_size_attribute: workgroup_attribute,
            ..Default::default()
        };
        naga::back::msl::write_string(&module, &info, &options, &naga::back::msl::PipelineOptions::default())
            .expect("written for Metal")
            .0
    }

    /// A video's next picture goes into its last one's texture only when nothing about it has
    /// changed: the size of the picture, the size of the texture, and the device.
    #[test]
    fn a_videos_next_picture_is_written_into_its_last_ones_texture_only_when_all_is_the_same() {
        let hd = (1920, 1080);
        assert!(written_again(hd, Some((true, 1920, 1080)), hd));
        assert!(!written_again(hd, Some((true, 1920, 1080)), (1280, 720)), "the video's size changed");
        assert!(!written_again((1280, 720), Some((true, 1280, 720)), hd), "the other way too");
        assert!(!written_again(hd, Some((false, 1920, 1080)), hd), "a texture of another device");
        assert!(!written_again(hd, Some((true, 1280, 720)), hd), "a texture of another size than its picture");
        assert!(!written_again(hd, None, hd), "a picture of copied pixels, or one whose texture was let go");
        assert!(!written_again((1080, 1920), Some((true, 1080, 1920)), hd), "turned on its side");
    }

    /// The compiler of an Intel Iris 5100 (a Mac mini of 2014, macOS 11.6) stops at
    /// `max_total_threads_per_threadgroup` on any compute shader, the app's own and the graphics
    /// library's, and the app could not start. For Intel's graphics the shaders are written
    /// without it (the copy of the graphics library's Metal layer sets the number on the
    /// pipeline instead); for every other GPU they are written as before.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_compute_shader_for_intel_graphics_is_written_without_the_workgroup_attribute() {
        for shader in [SWIZZLE_SHADER, TURNING_SHADER, "@compute @workgroup_size(1) fn main() {}"] {
            let with = metal_text(shader, true);
            let without = metal_text(shader, false);
            assert_eq!(with.matches("max_total_threads_per_threadgroup").count(), 1, "{with}");
            assert!(!without.contains("max_total_threads_per_threadgroup"), "{without}");
            // Nothing else changes: taking the attribute out of the one gives the other.
            let attribute = if shader.contains("workgroup_size(8, 8)") { 64 } else { 1 };
            assert_eq!(with.replace(&format!("[[max_total_threads_per_threadgroup({attribute})]] "), ""), without);
        }
    }

    /// Only Windows' software graphics (its DirectX 12 device that runs on the processor) and
    /// an Intel Mac's graphics (a Metal device that isn't Apple's) have the renderer's early
    /// stages taken off them. Every other GPU, Apple's own and the software Vulkan that Linux
    /// has, keep running every stage themselves.
    #[test]
    fn only_windows_software_graphics_and_intel_macs_leave_the_early_stages_to_the_processor() {
        let named =
            |name: &str, kind, backend| AdapterInfo { name: name.to_owned(), ..AdapterInfo::new(kind, backend) };
        assert!(early_stages_on_processor(&AdapterInfo::new(DeviceType::Cpu, Backend::Dx12)));
        for kind in [DeviceType::DiscreteGpu, DeviceType::IntegratedGpu, DeviceType::VirtualGpu, DeviceType::Other] {
            assert!(!early_stages_on_processor(&AdapterInfo::new(kind, Backend::Dx12)), "{kind:?} through DirectX 12");
        }
        for backend in [Backend::Vulkan, Backend::Gl] {
            for kind in [DeviceType::Cpu, DeviceType::IntegratedGpu, DeviceType::DiscreteGpu] {
                assert!(!early_stages_on_processor(&AdapterInfo::new(kind, backend)), "{kind:?} through {backend:?}");
            }
        }
        // A Raspberry Pi's GPU, by the name Mesa gives it; no other Vulkan device.
        for pi in ["V3D 7.1.7.0", "V3D 4.2.14.0"] {
            assert!(early_stages_on_processor(&named(pi, DeviceType::IntegratedGpu, Backend::Vulkan)), "{pi}");
            assert!(
                !early_stages_on_processor(&named(pi, DeviceType::IntegratedGpu, Backend::Gl)),
                "{pi} through OpenGL"
            );
        }
        assert!(!early_stages_on_processor(&named(
            "llvmpipe (LLVM 19.1.7, 256 bits)",
            DeviceType::Cpu,
            Backend::Vulkan
        )));
        for apple in ["Apple M1", "Apple M4 Max", "Apple Paravirtual device"] {
            let kind = DeviceType::IntegratedGpu;
            assert!(!early_stages_on_processor(&named(apple, kind, Backend::Metal)), "{apple}");
        }
        for (intel_mac, kind) in [
            ("AMD Radeon R9 M395", DeviceType::DiscreteGpu),
            ("AMD Radeon Pro 5500M", DeviceType::DiscreteGpu),
            ("Intel(R) Iris(TM) Plus Graphics", DeviceType::IntegratedGpu),
            ("Intel(R) UHD Graphics 630", DeviceType::IntegratedGpu),
        ] {
            assert!(early_stages_on_processor(&named(intel_mac, kind, Backend::Metal)), "{intel_mac}");
        }
    }

    #[test]
    fn windows_starts_vulkan_and_directx_and_leaves_opengl_for_later() {
        use vello::util::backends_to_start;
        use wgpu::Backends;
        // Windows, nothing asked for: OpenGL is not started with the others, and is what is
        // started if they give no device.
        assert_eq!(backends_to_start(true, false, None), (Backends::VULKAN | Backends::DX12, Backends::GL));
        // A WGPU_BACKEND left empty by the shell asks for nothing.
        assert_eq!(
            backends_to_start(true, false, Some(Backends::empty())),
            (Backends::VULKAN | Backends::DX12, Backends::GL)
        );
        // The person's own choice is wgpu's to carry out, as before: what WGPU_BACKEND names,
        // or every backend when only an adapter or a power preference was named (the adapter
        // named may be an OpenGL one). Nothing is left for later.
        assert_eq!(backends_to_start(true, true, Some(Backends::GL)), (Backends::GL, Backends::empty()));
        assert_eq!(backends_to_start(true, true, Some(Backends::DX12)), (Backends::DX12, Backends::empty()));
        assert_eq!(backends_to_start(true, true, None), (Backends::default(), Backends::empty()));
        // A Mac and Linux are as they were.
        assert_eq!(backends_to_start(false, false, None), (Backends::default(), Backends::empty()));
        assert_eq!(backends_to_start(false, true, Some(Backends::VULKAN)), (Backends::VULKAN, Backends::empty()));
    }

    #[test]
    fn a_real_gpu_through_vulkan_or_directx_is_tried_before_opengl_and_the_processor_last() {
        use vello::util::adapter_order;
        // Every pair a system can list, best first: the order the adapters are tried in.
        let wanted = [
            (DeviceType::DiscreteGpu, Backend::Vulkan),
            (DeviceType::DiscreteGpu, Backend::Dx12),
            (DeviceType::IntegratedGpu, Backend::Vulkan),
            (DeviceType::IntegratedGpu, Backend::Dx12),
            (DeviceType::VirtualGpu, Backend::Vulkan),
            (DeviceType::VirtualGpu, Backend::Dx12),
            (DeviceType::Other, Backend::Vulkan),
            (DeviceType::Other, Backend::Dx12),
            // OpenGL guesses the kind from a name: none of its guesses comes before an adapter
            // Vulkan or DirectX 12 vouches for.
            (DeviceType::DiscreteGpu, Backend::Gl),
            (DeviceType::IntegratedGpu, Backend::Gl),
            (DeviceType::VirtualGpu, Backend::Gl),
            (DeviceType::Other, Backend::Gl),
            // Graphics worked out on the processor are the last resort, through any backend.
            (DeviceType::Cpu, Backend::Vulkan),
            (DeviceType::Cpu, Backend::Dx12),
            (DeviceType::Cpu, Backend::Gl),
        ];
        let mut listed = wanted.to_vec();
        listed.reverse();
        listed.sort_by_key(|(kind, backend)| adapter_order(*kind, *backend));
        assert_eq!(listed, wanted);
        let before =
            |a: (DeviceType, Backend), b: (DeviceType, Backend)| adapter_order(a.0, a.1) < adapter_order(b.0, b.1);
        // What was wrong before: an OpenGL adapter of a "better" kind came before a Vulkan or
        // a DirectX 12 one. (Software graphics that OpenGL calls `Other` still come before
        // DirectX 12's own in this order, which goes by the kind: what keeps them behind is
        // that the choice knows them by their names too, and tries software graphics last.)
        assert!(before((DeviceType::IntegratedGpu, Backend::Vulkan), (DeviceType::DiscreteGpu, Backend::Gl)));
        assert!(before((DeviceType::Other, Backend::Dx12), (DeviceType::IntegratedGpu, Backend::Gl)));
        // Kept as it was: a discrete card before an integrated chip, and Vulkan before
        // DirectX 12 for the same chip.
        assert!(before((DeviceType::DiscreteGpu, Backend::Dx12), (DeviceType::IntegratedGpu, Backend::Vulkan)));
        assert!(before((DeviceType::IntegratedGpu, Backend::Vulkan), (DeviceType::IntegratedGpu, Backend::Dx12)));
        // Every pair has its own place, so the order never rests on how the system listed them.
        for (i, a) in wanted.iter().enumerate() {
            for b in &wanted[i + 1..] {
                assert!(before(*a, *b), "{a:?} before {b:?}");
            }
        }
    }

    /// What `vello::util::choose_adapter` chooses among adapters given as (kind, backend,
    /// whether it makes a device): `first` are those of the backends started with the app,
    /// `later` those of the backends started only if needed. The adapter chosen, and whether
    /// the later backends were started.
    fn chosen(
        first: &[(DeviceType, Backend, bool)],
        later: &[(DeviceType, Backend, bool)],
    ) -> (Option<(DeviceType, Backend)>, bool) {
        use vello::util::{adapter_order, choose_adapter, runs_on_processor};
        let in_order = |listed: &[(DeviceType, Backend, bool)]| {
            let mut listed = listed.to_vec();
            listed.sort_by_key(|(kind, backend, _)| adapter_order(*kind, *backend));
            listed.into_iter().map(|adapter| (adapter, runs_on_processor("", adapter.0))).collect::<Vec<_>>()
        };
        let mut asked = Vec::new();
        let (made, started) = choose_adapter(
            &mut asked,
            in_order(first),
            |_| in_order(later),
            |asked: &mut Vec<(DeviceType, Backend)>, (kind, backend, makes), _| {
                asked.push((kind, backend));
                makes.then_some((kind, backend))
            },
        );
        // An adapter is never asked twice, and none after the one that made a device.
        let mut once = asked.clone();
        once.dedup();
        assert_eq!(once, asked);
        assert_eq!(made.map(|(adapter, _)| adapter), asked.last().copied().filter(|_| made.is_some()));
        // The adapter chosen is said to be of the later backends exactly when it is.
        if let Some((adapter, of_later)) = made {
            assert_eq!(of_later, later.iter().any(|(kind, backend, _)| (*kind, *backend) == adapter));
        }
        (made.map(|(adapter, _)| adapter), started)
    }

    #[test]
    fn opengl_is_started_only_without_a_real_gpu_and_software_graphics_come_last() {
        use Backend::{Dx12, Gl, Vulkan};
        use DeviceType::{Cpu, DiscreteGpu, IntegratedGpu, Other};
        let warp = (Cpu, Dx12, true);
        // An ordinary PC: its Vulkan driver makes the device, and OpenGL is never started,
        // whatever it would have listed.
        assert_eq!(chosen(&[(IntegratedGpu, Vulkan, true)], &[]), (Some((IntegratedGpu, Vulkan)), false));
        assert_eq!(
            chosen(&[(IntegratedGpu, Vulkan, true), (IntegratedGpu, Dx12, true), warp], &[(DiscreteGpu, Gl, true)]),
            (Some((IntegratedGpu, Vulkan)), false)
        );
        // Vulkan refuses, DirectX 12 makes the device: still no OpenGL.
        assert_eq!(
            chosen(&[(IntegratedGpu, Vulkan, false), (IntegratedGpu, Dx12, true), warp], &[(IntegratedGpu, Gl, true)]),
            (Some((IntegratedGpu, Dx12)), false)
        );
        // A PC whose only real driver is an OpenGL one: DirectX 12 lists only Windows' software
        // graphics, so OpenGL is started and its GPU draws.
        assert_eq!(chosen(&[warp], &[(IntegratedGpu, Gl, true)]), (Some((IntegratedGpu, Gl)), true));
        assert_eq!(chosen(&[warp], &[(Other, Gl, true)]), (Some((Other, Gl)), true));
        assert_eq!(chosen(&[], &[(DiscreteGpu, Gl, true)]), (Some((DiscreteGpu, Gl)), true));
        // Its OpenGL adapter is refused (an old chip without compute shaders): the software
        // graphics found first draw, and the start does not fail.
        assert_eq!(chosen(&[warp], &[(IntegratedGpu, Gl, false)]), (Some((Cpu, Dx12)), true));
        // A real GPU that refuses, then nothing real through OpenGL either.
        assert_eq!(chosen(&[(IntegratedGpu, Dx12, false), warp], &[(Other, Gl, false)]), (Some((Cpu, Dx12)), true));
        // Only software graphics: OpenGL is started to look, lists nothing, and they draw.
        assert_eq!(chosen(&[warp], &[]), (Some((Cpu, Dx12)), true));
        // Software graphics of the first backends before software graphics through OpenGL.
        assert_eq!(chosen(&[warp], &[(Cpu, Gl, true)]), (Some((Cpu, Dx12)), true));
        assert_eq!(chosen(&[(Cpu, Dx12, false)], &[(Cpu, Gl, true)]), (Some((Cpu, Gl)), true));
        // Nothing at all, or nothing that makes a device: none is chosen (the app then says
        // this computer's graphics can't run it).
        assert_eq!(chosen(&[], &[]), (None, true));
        assert_eq!(chosen(&[(Cpu, Dx12, false)], &[(IntegratedGpu, Gl, false)]), (None, true));
        // The order among real GPUs is as it was: a discrete card before an integrated chip,
        // and Vulkan before DirectX 12 for the same chip.
        assert_eq!(
            chosen(&[(IntegratedGpu, Vulkan, true), (DiscreteGpu, Dx12, true)], &[]),
            (Some((DiscreteGpu, Dx12)), false)
        );
        assert_eq!(
            chosen(&[(IntegratedGpu, Dx12, true), (IntegratedGpu, Vulkan, true)], &[]),
            (Some((IntegratedGpu, Vulkan)), false)
        );
    }

    #[test]
    fn software_graphics_are_known_by_name_where_opengl_calls_them_something_else() {
        use vello::util::{choose_adapter, runs_on_processor};
        assert!(runs_on_processor("D3D12 (Microsoft Basic Render Driver)", DeviceType::Other));
        assert!(runs_on_processor("llvmpipe (LLVM 15.0.7, 256 bits)", DeviceType::IntegratedGpu));
        assert!(runs_on_processor("Anything", DeviceType::Cpu));
        assert!(!runs_on_processor("Intel(R) HD Graphics 4600", DeviceType::IntegratedGpu));
        // So Windows' software graphics shown through OpenGL as "other" do not come before
        // DirectX 12's own, on which the painters know to work the early stages out themselves.
        let first = vec![(
            "Microsoft Basic Render Driver",
            runs_on_processor("Microsoft Basic Render Driver", DeviceType::Cpu),
        )];
        let later = vec![(
            "D3D12 (Microsoft Basic Render Driver)",
            runs_on_processor("D3D12 (Microsoft Basic Render Driver)", DeviceType::Other),
        )];
        let (made, started) = choose_adapter(&mut (), first, |_| later, |_, name, _| Some(name));
        assert_eq!((made, started), (Some(("Microsoft Basic Render Driver", false)), true));
    }
}
