//! Paints a scene on the processor, with Vello CPU, for graphics that cannot be trusted with a
//! slide: a Raspberry Pi's (see [`slides_on_processor`]). Every other computer paints on the
//! GPU, as [`Painter`](crate::Painter) always has.
//!
//! There is one description of a picture, the [`Scene`] that [`build_layers`](crate::build_layers)
//! and the rest make. Here it is read back draw by draw, as the GPU's renderer reads it, and
//! drawn again with Vello CPU: the same shapes, places, glyphs, colours and pictures. Nothing of
//! a slide's layout is worked out twice.
//!
//! The reading is strict. Anything in a scene this cannot draw (a picture kept only on the GPU,
//! a way of blending it has not been shown to do alike) is said as [`NotDrawn`], with nothing
//! painted, and the painter gives that scene to the GPU's renderer whole. A scene is never drawn
//! with a part left out.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use vello::Scene;
use vello::kurbo::{Affine, BezPath, Cap, Join, Rect, Stroke};
use vello::low_level::vello_encoding::{
    DrawBeginClip, DrawTag, Encoding, GlyphRun, Patch, PathSegmentType, PathTag, Style, math::f16_to_f32,
};
use vello::peniko::color::{AlphaColor, PremulRgba8, Srgb};
use vello::peniko::{
    self, BlendMode, Compose, Extend, Fill, Gradient, ImageAlphaType, ImageData, ImageFormat, ImageQuality,
    ImageSampler, Mix,
};
use vello::wgpu;
use vello_cpu::{Glyph, ImageSource, PaintType, Pixmap, RenderContext, RenderSettings, Resources};

/// True for graphics whose pictures of a slide cannot be trusted, so that every painter paints
/// its slides on the processor instead ([`ProcessorPainter`]) and hands the GPU only the
/// finished picture:
///
/// - A Raspberry Pi's GPU (V3D, through Vulkan). On a Pi 5 with Mesa 24.2.8 about one freshly
///   painted slide in sixteen came out black or with part of it missing, in the usual time and
///   with nothing saying so (the renderer's own counters said every one had room), so nothing
///   can catch them; a slide also took 0.7 to 1 s there. Painted on the processor the same slide
///   takes a few tens of milliseconds and was never seen wrong.
///
/// Every other graphics device paints on the GPU, as before.
///
/// Testing aid: SOFTPRESENTER_SLIDE_PAINTER=processor has every painter paint on the processor
/// whatever the graphics are, and =gpu on the GPU (a Pi's too), in any copy: to compare the two
/// ways on one computer, or to go back with no new build.
pub fn slides_on_processor(graphics: &wgpu::AdapterInfo) -> bool {
    let asked = std::env::var("SOFTPRESENTER_SLIDE_PAINTER").ok();
    painter_for(graphics, asked.as_deref())
}

/// What [`slides_on_processor`] says for these graphics when the switch says `asked`.
pub(crate) fn painter_for(graphics: &wgpu::AdapterInfo, asked: Option<&str>) -> bool {
    match asked.map(|asked| asked.trim().to_ascii_lowercase()).as_deref() {
        Some("processor") => true,
        Some("gpu") => false,
        // Anything else is not an answer: the graphics decide.
        _ => is_v3d(graphics),
    }
}

/// True for a Raspberry Pi's own GPU: Mesa names it "V3D" and its version ("V3D 7.1.7.0" on a
/// Pi 5, "V3D 4.2.14.0" on a Pi 4).
pub(crate) fn is_v3d(graphics: &wgpu::AdapterInfo) -> bool {
    graphics.backend == wgpu::Backend::Vulkan && graphics.name.starts_with("V3D")
}

/// Why a scene was not painted on the processor. Nothing was painted: the scene goes to the
/// GPU's renderer whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotDrawn {
    /// The scene draws a picture whose pixels are only on the GPU (a playing video, a side of a
    /// fade kept in a texture).
    OnGpu,
    /// The picture, or a picture drawn in it, is larger than the processor's painter can hold
    /// (65,535 pixels a side).
    TooLarge,
    /// The scene holds something this has not been taught to draw, named here.
    Unknown(&'static str),
    /// The scene's own streams do not agree with each other, in the way named here.
    Garbled(&'static str),
    /// The processor's painter stopped on a fault of its own.
    Faulted,
}

impl std::fmt::Display for NotDrawn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotDrawn::OnGpu => f.write_str("it draws a picture that is kept on the GPU"),
            NotDrawn::TooLarge => f.write_str("it is larger than the processor's painter can hold"),
            NotDrawn::Unknown(what) => write!(f, "it holds {what}, which the processor's painter does not draw"),
            NotDrawn::Garbled(what) => write!(f, "its description could not be read ({what})"),
            NotDrawn::Faulted => f.write_str("the processor's painter stopped on a fault"),
        }
    }
}

/// Paints scenes into pixels on the processor. It keeps its working memory, the glyphs it has
/// prepared between paintings; one per thread that paints. The pictures made ready for it are kept
/// with the pictures themselves, for every thread (`pictures.rs`).
pub struct ProcessorPainter {
    context: Option<RenderContext>,
    resources: Resources,
    /// The last picture [`ProcessorPainter::paint`] painted.
    last: Option<Arc<Painted>>,
    /// The painting under way, once it has drawn a picture ([`crate::pictures::next_painting`]).
    painting: Option<u64>,
}

impl Default for ProcessorPainter {
    fn default() -> Self {
        ProcessorPainter::new()
    }
}

/// A finished picture: its pixels as a texture takes them, and as the processor's painter
/// draws them again (a fade's side, drawn in the scenes of the fade).
pub(crate) struct Painted {
    /// Premultiplied, red first.
    pixmap: Arc<Pixmap>,
    /// Painted on clear: a texture takes each pixel's colour as it is, with how solid it is
    /// beside it. One painted on black is solid all over, and its premultiplied pixels are
    /// those already.
    on_clear: bool,
    /// Those straight pixels, made when first asked for ([`Painted::bytes`]). A screen on a
    /// display's planes never asks: it shows the premultiplied ones as they are. Made with
    /// every picture, each one kept for such a screen held its pixels twice (8 MB more for a
    /// 1080p slide over a video) and took a pass over them that nothing used.
    straight: OnceLock<Vec<u8>>,
}

impl Painted {
    /// Rows of four bytes a pixel, red first, straight alpha: what a texture is sent.
    pub(crate) fn bytes(&self) -> &[u8] {
        if self.on_clear {
            self.straight.get_or_init(|| straight_of(&self.pixmap))
        } else {
            self.pixmap.data_as_u8_slice()
        }
    }

    /// The pixels as the processor's painter draws them.
    pub(crate) fn pixmap(&self) -> &Arc<Pixmap> {
        &self.pixmap
    }

    /// How many bytes of memory the picture holds.
    pub(crate) fn bytes_held(&self) -> usize {
        self.pixmap.data_as_u8_slice().len() + self.straight.get().map_or(0, Vec::len)
    }
}

/// A picture whose pixels change under one name, in a texture on the GPU (a playing video's,
/// a fade's side): the name scenes draw it by, how many times its pixels have changed, and the
/// pixels themselves where they are kept on the processor's side too. A scene drawn with one
/// that has none cannot be painted here ([`NotDrawn::OnGpu`]).
#[derive(Clone)]
pub(crate) struct Moving {
    pub(crate) id: u64,
    pub(crate) version: u64,
    pub(crate) pixels: Option<Arc<Pixmap>>,
}

/// Pixels sent to a moving picture (rows of four bytes, straight alpha, in the order of bytes
/// said) as the processor's painter draws them. `None` for a picture larger than it can hold.
pub(crate) fn pixmap_of_rows(
    rows: &[u8],
    bytes_per_row: usize,
    width: u32,
    height: u32,
    blue_first: bool,
) -> Option<Arc<Pixmap>> {
    let (Ok(w), Ok(h)) = (u16::try_from(width), u16::try_from(height)) else { return None };
    if !crate::picture::rows_hold(width, height, rows.len(), bytes_per_row) {
        return None;
    }
    let mut ready: Vec<PremulRgba8> = Vec::with_capacity(usize::from(w) * usize::from(h));
    let mut clear = false;
    for row in rows.chunks(bytes_per_row).take(usize::from(h)) {
        let pixels = row[..usize::from(w) * 4].as_chunks::<4>().0;
        // A video's picture is solid nearly always, and comes thirty times a second: a row
        // that is solid is only copied (two passes with nothing to decide in them).
        if pixels.iter().fold(255, |solid, pixel| solid & pixel[3]) == 255 {
            ready.extend(pixels.iter().map(|&[first, g, third, a]| {
                let (r, b) = if blue_first { (third, first) } else { (first, third) };
                PremulRgba8 { r, g, b, a }
            }));
            continue;
        }
        ready.extend(pixels.iter().map(|pixel| ready_pixel(*pixel, blue_first, true, &mut clear)));
    }
    Some(Arc::new(Pixmap::from_parts_with_opacity(ready, w, h, clear)))
}

/// The fewest pixels of a picture whose turning into colours is shared out among cores.
const SHARED_OUT_FROM: usize = 640 * 360;

/// A video's picture in two planes as the processor's painter draws it: every pixel turned
/// into red, green and blue as the GPU's pass turns it (`yuv.rs`). `None` for a picture larger
/// than it can hold, or planes without their bytes.
pub(crate) fn pixmap_of_planes(planes: &crate::YuvPlanes<'_>) -> Option<Arc<Pixmap>> {
    let (Ok(w), Ok(h)) = (u16::try_from(planes.width), u16::try_from(planes.height)) else { return None };
    if !planes.hold() {
        return None;
    }
    let (wide, whole) = (usize::from(w), planes.colours.whole());
    // Every pixel is written in place, a row at a time, two pixels to each colour sample:
    // nothing grows and nothing is checked for room on the way (this runs for every picture
    // of a video that is painted).
    let mut ready = vec![PremulRgba8 { r: 0, g: 0, b: 0, a: 255 }; wide * usize::from(h)];
    let band = |first: usize, pixels: &mut [PremulRgba8], luma: &[u8]| {
        let rows = pixels.chunks_exact_mut(wide).zip(luma.chunks(planes.luma_row));
        for (row, (pixels, luma)) in rows.enumerate() {
            let (at, samples) = (((first + row) / 2) * planes.chroma_row, wide.div_ceil(2));
            let pairs = pixels.chunks_mut(2).zip(luma[..wide].chunks(2));
            let paint = |pair: &mut [PremulRgba8], bright: &[u8], cb: u8, cr: u8| {
                let colour = whole.of_colour(cb, cr);
                for (pixel, &y) in pair.iter_mut().zip(bright) {
                    [pixel.r, pixel.g, pixel.b] = whole.rgb(y, colour);
                }
            };
            // NV12 has each square's Cb and Cr side by side; YUV420P has them in planes of
            // their own, each `chroma_row` bytes a row.
            match planes.chroma {
                crate::YuvChroma::Interleaved(chroma) => {
                    for ((pair, bright), &[cb, cr]) in pairs.zip(chroma[at..][..samples * 2].as_chunks::<2>().0) {
                        paint(pair, bright, cb, cr);
                    }
                }
                crate::YuvChroma::Separate { cb, cr } => {
                    for ((pair, bright), (&cb, &cr)) in pairs.zip(cb[at..][..samples].iter().zip(&cr[at..][..samples]))
                    {
                        paint(pair, bright, cb, cr);
                    }
                }
            }
        }
    };
    // A large picture is shared out in bands of rows among the processor's cores, four at the
    // most: on a small computer this is most of what a painted video's picture costs.
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get).min(4);
    let rows = (usize::from(h).div_ceil(cores)).next_multiple_of(2);
    if cores == 1 || ready.len() < SHARED_OUT_FROM || wide == 0 {
        band(0, &mut ready, planes.luma);
    } else {
        std::thread::scope(|scope| {
            let bands = ready.chunks_mut(rows * wide).zip(planes.luma.chunks(rows * planes.luma_row));
            for (index, (pixels, luma)) in bands.enumerate() {
                let band = &band;
                scope.spawn(move || band(index * rows, pixels, luma));
            }
        });
    }
    Some(Arc::new(Pixmap::from_parts_with_opacity(ready, w, h, false)))
}

/// One pixel as the processor's painter takes it: red first, and premultiplied.
#[inline]
fn ready_pixel(pixel: [u8; 4], blue_first: bool, straight: bool, clear: &mut bool) -> PremulRgba8 {
    let [r, g, b, a] = if blue_first { [pixel[2], pixel[1], pixel[0], pixel[3]] } else { pixel };
    if a == 255 {
        return PremulRgba8 { r, g, b, a };
    }
    *clear = true;
    if straight {
        let times = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        PremulRgba8 { r: times(r), g: times(g), b: times(b), a }
    } else {
        PremulRgba8 { r, g, b, a }
    }
}

/// One shape of a scene: its outline, where it is placed, where its brush is placed (the same
/// place unless the brush was given one of its own) and the style it is drawn in.
struct Shape {
    outline: BezPath,
    placed: Option<usize>,
    brush_placed: Option<usize>,
    style: Option<usize>,
}

/// What a shape is filled or stroked with, or laid out as.
enum Brush {
    Paint(PaintType),
    /// A rectangle with rounded corners, blurred: its colour, width, height, corner radius and
    /// the blur's standard deviation (negative for the inverse).
    Blurred(AlphaColor<Srgb>, [f32; 4]),
}

impl ProcessorPainter {
    pub fn new() -> ProcessorPainter {
        ProcessorPainter { context: None, resources: Resources::new(), last: None, painting: None }
    }

    /// Paints a scene `w` by `h` pixels and gives its pixels: rows of four bytes, red first. On
    /// black (`see_through` false) every pixel is solid. On clear, each pixel's colour is as it
    /// is with how solid it is beside it (straight alpha), as
    /// [`Painter::paint_see_through`](crate::Painter::paint_see_through) leaves a texture.
    ///
    /// `on_gpu` names the pictures (by their pixels' names) that are kept only on the GPU: a
    /// scene drawn with one is [`NotDrawn::OnGpu`].
    pub fn paint(
        &mut self,
        scene: &Scene,
        w: u32,
        h: u32,
        see_through: bool,
        on_gpu: &[u64],
    ) -> Result<&[u8], NotDrawn> {
        let moving: Vec<Moving> = on_gpu.iter().map(|id| Moving { id: *id, version: 0, pixels: None }).collect();
        let painted = self.paint_kept(scene, w, h, see_through, &moving)?;
        Ok(self.last.insert(painted).bytes())
    }

    /// Paints as [`ProcessorPainter::paint`] does, and gives the finished picture to keep.
    /// `moving` are the pictures whose pixels are in textures: one with its pixels kept here
    /// too is drawn from those.
    pub(crate) fn paint_kept(
        &mut self,
        scene: &Scene,
        w: u32,
        h: u32,
        see_through: bool,
        moving: &[Moving],
    ) -> Result<Arc<Painted>, NotDrawn> {
        let (Ok(width), Ok(height)) = (u16::try_from(w), u16::try_from(h)) else { return Err(NotDrawn::TooLarge) };
        if width == 0 || height == 0 {
            return Err(NotDrawn::TooLarge);
        }
        // A fault inside the painter (it is new, and checks itself with asserts) must not stop
        // the thread that draws the screens: the scene goes to the GPU instead, and the painter
        // starts afresh.
        let painted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.paint_inner(scene.encoding(), width, height, see_through, moving)
        }));
        match painted {
            Ok(painted) => painted.map(Arc::new),
            Err(_) => {
                self.context = None;
                self.resources = Resources::new();
                Err(NotDrawn::Faulted)
            }
        }
    }

    fn paint_inner(
        &mut self,
        encoding: &Encoding,
        width: u16,
        height: u16,
        see_through: bool,
        moving: &[Moving],
    ) -> Result<Painted, NotDrawn> {
        // The ready copies of pictures nothing else holds any more are let go.
        crate::pictures::let_go_of_spare_copies();
        self.painting = None;
        // Read first, whole: nothing is drawn of a scene that cannot be drawn whole.
        let shapes = shapes(encoding)?;
        let draws = self.draws(encoding, &shapes, moving)?;

        // One thread: the picture is painted on the thread that asks for it.
        let context = self.context.get_or_insert_with(|| {
            RenderContext::new_with(width, height, RenderSettings { num_threads: 0, ..RenderSettings::default() })
        });
        context.reset_and_resize(width, height);
        let whole = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
        if !see_through {
            context.set_paint(AlphaColor::<Srgb>::new([0.0, 0.0, 0.0, 1.0]));
            context.fill_rect(&whole);
        }
        let transform =
            |index: Option<usize>| index.and_then(|index| encoding.transforms.get(index)).map(|t| t.to_kurbo());
        let mut open = 0usize;
        for draw in draws {
            match draw {
                Draw::Shape { shape, brush } => {
                    let Some(placed) = transform(shape.placed) else {
                        return Err(NotDrawn::Garbled("a shape with no place"));
                    };
                    let brush_placed = transform(shape.brush_placed).unwrap_or(placed);
                    // A shape squeezed to nothing shows nothing.
                    if placed.determinant().abs() < 1e-12 {
                        continue;
                    }
                    let style = shape.style.and_then(|index| encoding.styles.get(index)).copied().unwrap_or_default();
                    match brush {
                        Brush::Paint(paint) => {
                            context.set_transform(placed);
                            context.set_paint_transform(placed.inverse() * brush_placed);
                            context.set_paint(paint);
                            match stroke_of(style) {
                                Some(stroke) => {
                                    context.set_stroke(stroke);
                                    context.stroke_path(&shape.outline);
                                }
                                None => {
                                    context.set_fill_rule(fill_of(style));
                                    context.fill_path(&shape.outline);
                                }
                            }
                        }
                        // The blurred rectangle lies about the middle of its brush's place; the
                        // shape is only the room it takes, which the painter works out itself.
                        Brush::Blurred(colour, [w, h, radius, std_dev]) => {
                            context.set_transform(brush_placed);
                            context.reset_paint_transform();
                            context.set_paint(colour);
                            let (half_w, half_h) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
                            context.fill_blurred_rounded_rect(
                                &Rect::new(-half_w, -half_h, half_w, half_h),
                                radius,
                                std_dev.abs(),
                                std_dev.is_sign_negative(),
                            );
                        }
                    }
                }
                Draw::Run { run, paint } => {
                    context.set_transform(run.transform.to_kurbo());
                    context.set_paint_transform(run.brush_transform.map_or(Affine::IDENTITY, |t| t.to_kurbo()));
                    // The GPU's renderer draws a run's glyphs as one shape, so where two of them
                    // lie over each other (the wide soft lines of a shadow do, letter over
                    // letter) a colour that is not solid is laid once. Here each glyph is drawn
                    // by itself, so such a colour is drawn solid into a layer, and the layer
                    // laid once at the colour's own strength.
                    let layered = match &paint {
                        PaintType::Solid(colour) if colour.components[3] < 1.0 => Some(*colour),
                        _ => None,
                    };
                    match layered {
                        Some(colour) => {
                            context.push_layer(None, None, Some(colour.components[3]), None, None);
                            context.set_paint(colour.with_alpha(1.0));
                        }
                        None => context.set_paint(paint),
                    }
                    let coords = encoding.resources.normalized_coords.get(run.normalized_coords.clone()).unwrap_or(&[]);
                    let glyphs = encoding.resources.glyphs.get(run.glyphs.clone()).unwrap_or(&[]);
                    let glyphs = glyphs.iter().map(|glyph| Glyph { id: glyph.id, x: glyph.x, y: glyph.y });
                    let stroked = match &run.style {
                        peniko::Style::Stroke(stroke) => {
                            context.set_stroke(stroke.clone());
                            true
                        }
                        peniko::Style::Fill(rule) => {
                            context.set_fill_rule(*rule);
                            false
                        }
                    };
                    let mut builder = context
                        .glyph_run(&mut self.resources, &run.font)
                        .font_size(run.font_size)
                        .hint(run.hint)
                        .normalized_coords(coords);
                    if let Some(each) = run.glyph_transform {
                        builder = builder.glyph_transform(each.to_kurbo());
                    }
                    if stroked {
                        builder.stroke_glyphs(glyphs);
                    } else {
                        builder.fill_glyphs(glyphs);
                    }
                    if layered.is_some() {
                        context.pop_layer();
                    }
                }
                Draw::Begin { shape, blend, alpha } => {
                    let Some(placed) = transform(shape.placed) else {
                        return Err(NotDrawn::Garbled("a layer with no place"));
                    };
                    let style = shape.style.and_then(|index| encoding.styles.get(index)).copied().unwrap_or_default();
                    context.set_transform(placed);
                    context.set_fill_rule(fill_of(style));
                    match blend {
                        None => context.push_clip_layer(&shape.outline),
                        Some(blend) => context.push_layer(Some(&shape.outline), Some(blend), Some(alpha), None, None),
                    }
                    open += 1;
                }
                Draw::End => {
                    if open > 0 {
                        context.pop_layer();
                        open -= 1;
                    }
                }
            }
        }
        // A layer left open ends with the scene, as the GPU's renderer ends it.
        for _ in 0..open {
            context.pop_layer();
        }
        context.reset_transform();
        context.flush();
        let mut pixmap = Pixmap::new(width, height);
        context.render(&mut pixmap, &mut self.resources);
        if see_through {
            pixmap.set_may_have_transparency(true);
        } else {
            // Painted on black every pixel is solid; the painter's arithmetic in bytes leaves
            // some a step or two short of it.
            for pixel in pixmap.data_mut() {
                pixel.a = 255;
            }
            pixmap.set_may_have_transparency(false);
        }
        Ok(Painted { pixmap: Arc::new(pixmap), on_clear: see_through, straight: OnceLock::new() })
    }

    /// The scene's draws in their order, each with its shape and what it is drawn with, read
    /// whole before anything is painted. Every word of the scene's draw streams is accounted for.
    fn draws<'a>(
        &mut self,
        encoding: &'a Encoding,
        shapes: &'a [Shape],
        moving: &[Moving],
    ) -> Result<Vec<Draw<'a>>, NotDrawn> {
        let resources = &encoding.resources;
        let mut runs: HashMap<usize, &GlyphRun> = HashMap::new();
        let (mut ramps, mut images) = (HashMap::new(), HashMap::new());
        for patch in &resources.patches {
            match patch {
                Patch::GlyphRun { index } => {
                    let Some(run) = resources.glyph_runs.get(*index) else {
                        return Err(NotDrawn::Garbled("a run of glyphs that is not there"));
                    };
                    runs.insert(run.stream_offsets.draw_tags, run);
                }
                Patch::Ramp { draw_data_offset, stops, extend, interpolation_alpha_space } => {
                    ramps.insert(*draw_data_offset, (stops.clone(), *extend, *interpolation_alpha_space));
                }
                Patch::Image { draw_data_offset, image } => {
                    images.insert(*draw_data_offset, image);
                }
            }
        }
        let mut draws = Vec::with_capacity(encoding.draw_tags.len());
        let mut shapes = shapes.iter();
        let mut at = 0usize;
        for (index, tag) in encoding.draw_tags.iter().enumerate() {
            // How many words of the draw stream this draw takes.
            let words = ((tag.0 >> 2) & 0x7) as usize;
            let Some(data) = encoding.draw_data.get(at..at + words) else {
                return Err(NotDrawn::Garbled("a draw cut short"));
            };
            let float = |word: usize| f32::from_bits(data[word]);
            let point = |word: usize| (f64::from(float(word)), f64::from(float(word + 1)));
            let gradient = |made: Gradient| -> Result<Brush, NotDrawn> {
                let Some((stops, extend, alpha_space)) = ramps.get(&at) else {
                    return Err(NotDrawn::Garbled("a gradient with no colours"));
                };
                let Some(stops) = resources.color_stops.get(stops.clone()) else {
                    return Err(NotDrawn::Garbled("a gradient's colours"));
                };
                let mut made = made.with_extend(*extend).with_stops(stops);
                made.interpolation_alpha_space = *alpha_space;
                Ok(Brush::Paint(PaintType::Gradient(made)))
            };
            let brush = match *tag {
                DrawTag::COLOR => Some(Brush::Paint(PaintType::Solid(colour(data[0])))),
                DrawTag::LINEAR_GRADIENT => Some(gradient(Gradient::new_linear(point(1), point(3)))?),
                DrawTag::RADIAL_GRADIENT => {
                    Some(gradient(Gradient::new_two_point_radial(point(1), float(5), point(3), float(6)))?)
                }
                DrawTag::SWEEP_GRADIENT => {
                    let turn = std::f32::consts::TAU;
                    Some(gradient(Gradient::new_sweep(point(1), float(3) * turn, float(4) * turn))?)
                }
                DrawTag::IMAGE => {
                    let Some(image) = images.get(&at) else {
                        return Err(NotDrawn::Garbled("a picture that is not there"));
                    };
                    // A picture whose pixels are in a texture: drawn from the pixels kept
                    // beside it, if they are.
                    let name = image.data.id();
                    let stood_for = match moving.iter().find(|moving| moving.id == name) {
                        Some(Moving { pixels: None, .. }) => return Err(NotDrawn::OnGpu),
                        Some(Moving { pixels: Some(pixels), .. }) => {
                            if (u32::from(pixels.width()), u32::from(pixels.height())) != (image.width, image.height) {
                                return Err(NotDrawn::Garbled("a moving picture of another size than its pixels"));
                            }
                            Some(pixels.clone())
                        }
                        None => None,
                    };
                    let sampler = data[2];
                    let sampler = ImageSampler {
                        x_extend: extend_of(sampler >> 10)?,
                        y_extend: extend_of(sampler >> 8)?,
                        quality: quality_of(sampler >> 12)?,
                        alpha: (sampler & 0xff) as f32 / 255.0,
                    };
                    let pixmap = match stood_for {
                        Some(pixels) => pixels,
                        None => self.picture(image)?,
                    };
                    Some(Brush::Paint(PaintType::Image(vello_cpu::Image {
                        image: ImageSource::Pixmap(pixmap),
                        sampler,
                    })))
                }
                DrawTag::BLUR_RECT => Some(Brush::Blurred(colour(data[0]), [float(1), float(2), float(3), float(4)])),
                DrawTag::BEGIN_CLIP | DrawTag::END_CLIP => None,
                _ => return Err(NotDrawn::Unknown("a kind of draw it does not know")),
            };
            at += words;
            // A run of glyphs has no shape in the scene: its outlines come from its font.
            if let Some(run) = runs.remove(&index) {
                let Some(Brush::Paint(paint)) = brush else {
                    return Err(NotDrawn::Garbled("a run of glyphs with no brush"));
                };
                if run.font_embolden.amount.xx != 0.0 || run.font_embolden.amount.yy != 0.0 {
                    return Err(NotDrawn::Unknown("letters made bolder than their font"));
                }
                draws.push(Draw::Run { run, paint });
                continue;
            }
            let Some(shape) = shapes.next() else { return Err(NotDrawn::Garbled("a draw with no shape")) };
            let style = shape.style.and_then(|style| encoding.styles.get(style)).copied().unwrap_or_default();
            draws.push(match (*tag, brush) {
                (DrawTag::BEGIN_CLIP, _) => {
                    if stroke_of(style).is_some() {
                        return Err(NotDrawn::Unknown("a layer cut to a line's shape"));
                    }
                    let alpha = float(1).clamp(0.0, 1.0);
                    let blend = match data[0] {
                        DrawBeginClip::CLIP_BLEND_MODE => None,
                        blend => Some(blend_of(blend)?),
                    };
                    Draw::Begin { shape, blend, alpha }
                }
                (DrawTag::END_CLIP, _) => Draw::End,
                (_, Some(brush)) => {
                    if matches!(brush, Brush::Blurred(..)) && stroke_of(style).is_some() {
                        return Err(NotDrawn::Unknown("a blurred line"));
                    }
                    Draw::Shape { shape, brush }
                }
                (_, None) => return Err(NotDrawn::Garbled("a draw with no brush")),
            });
        }
        if at != encoding.draw_data.len() {
            return Err(NotDrawn::Garbled("words left over after the last draw"));
        }
        if shapes.next().is_some() {
            return Err(NotDrawn::Garbled("a shape nothing draws"));
        }
        if !runs.is_empty() {
            return Err(NotDrawn::Garbled("a run of glyphs nothing draws"));
        }
        Ok(draws)
    }

    /// A picture's pixels as the processor's painter takes them (premultiplied, red first),
    /// made once for as long as there is room for it ([`crate::pictures`]).
    fn picture(&mut self, image: &ImageData) -> Result<Arc<Pixmap>, NotDrawn> {
        let name = image.data.id();
        let painting = *self.painting.get_or_insert_with(crate::pictures::next_painting);
        if let Some(ready) = crate::pictures::ready_copy(name, painting) {
            return Ok(ready);
        }
        let (Ok(width), Ok(height)) = (u16::try_from(image.width), u16::try_from(image.height)) else {
            return Err(NotDrawn::TooLarge);
        };
        let blue_first = match image.format {
            ImageFormat::Rgba8 => false,
            ImageFormat::Bgra8 => true,
            _ => return Err(NotDrawn::Unknown("a picture in an order of bytes it does not know")),
        };
        let straight = match image.alpha_type {
            ImageAlphaType::Alpha => true,
            ImageAlphaType::AlphaPremultiplied => false,
        };
        let bytes = image.data.data();
        let pixels = usize::from(width) * usize::from(height);
        if pixels == 0 || bytes.len() < pixels * 4 {
            return Err(NotDrawn::Garbled("a picture shorter than its size"));
        }
        let mut clear = false;
        let ready: Vec<PremulRgba8> = bytes[..pixels * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| ready_pixel(*pixel, blue_first, straight, &mut clear))
            .collect();
        let ready = Arc::new(Pixmap::from_parts_with_opacity(ready, width, height, clear));
        crate::pictures::keep_ready_copy(&image.data, &ready, painting);
        Ok(ready)
    }
}

/// One draw of a scene, ready to be painted.
enum Draw<'a> {
    Shape {
        shape: &'a Shape,
        brush: Brush,
    },
    Run {
        run: &'a GlyphRun,
        paint: PaintType,
    },
    /// A layer begins, cut to a shape: only cut (`blend` none), or blended into what is under
    /// it at `alpha` when it ends.
    Begin {
        shape: &'a Shape,
        blend: Option<BlendMode>,
        alpha: f32,
    },
    End,
}

/// The scene's shapes in their order, read out of its path streams: one for each draw that is
/// not a run of glyphs. Every word of the path streams is accounted for.
fn shapes(encoding: &Encoding) -> Result<Vec<Shape>, NotDrawn> {
    let mut words = encoding.path_data.iter().map(|word| f64::from(f32::from_bits(*word)));
    let mut point = || match (words.next(), words.next()) {
        (Some(x), Some(y)) => Ok((x, y)),
        _ => Err(NotDrawn::Garbled("a shape cut short")),
    };
    // The transform and style in force: the last of each met so far.
    let (mut transform, mut style) = (None::<usize>, None::<usize>);
    let mut shapes = Vec::new();
    let empty = || Shape { outline: BezPath::new(), placed: None, brush_placed: None, style: None };
    let mut shape = empty();
    // Whether the shape has a segment yet, whether one of its outlines is under way, and
    // whether it is a line's (stroked) rather than an area's.
    let (mut begun, mut under_way, mut stroked) = (false, false, false);
    for tag in &encoding.path_tags {
        match *tag {
            PathTag::TRANSFORM => transform = Some(transform.map_or(0, |index| index + 1)),
            PathTag::STYLE => style = Some(style.map_or(0, |index| index + 1)),
            PathTag::PATH => {
                if under_way {
                    return Err(NotDrawn::Garbled("a shape ended inside an outline"));
                }
                // A brush given a place of its own has it set just before the shape ends.
                shape.brush_placed = transform;
                if !begun {
                    (shape.placed, shape.style) = (transform, style);
                }
                shapes.push(std::mem::replace(&mut shape, empty()));
                begun = false;
            }
            tag if tag.is_path_segment() && tag.is_f32() => {
                if !begun {
                    (shape.placed, shape.style) = (transform, style);
                    stroked = style
                        .and_then(|index| encoding.styles.get(index))
                        .is_some_and(|style| stroke_of(*style).is_some());
                    begun = true;
                }
                if !under_way {
                    shape.outline.move_to(point()?);
                    under_way = true;
                }
                let kind = tag.path_segment_type();
                let ends = tag.is_subpath_end();
                // A line's outline ends with one segment more than it has, which only says
                // which way it set out, and by its kind whether it is closed: never drawn.
                let marker = stroked && ends;
                match kind {
                    PathSegmentType::LINE_TO => {
                        let to = point()?;
                        if !marker {
                            shape.outline.line_to(to);
                        }
                    }
                    PathSegmentType::QUAD_TO => {
                        let (by, to) = (point()?, point()?);
                        if !marker {
                            shape.outline.quad_to(by, to);
                        }
                    }
                    PathSegmentType::CUBIC_TO => {
                        let (by, then, to) = (point()?, point()?, point()?);
                        if !marker {
                            shape.outline.curve_to(by, then, to);
                        }
                    }
                    _ => return Err(NotDrawn::Unknown("a kind of segment it does not know")),
                }
                if ends {
                    // An area's outline is always closed; a line's when its marker is a line.
                    if !stroked || kind == PathSegmentType::LINE_TO {
                        shape.outline.close_path();
                    }
                    under_way = false;
                }
            }
            _ => return Err(NotDrawn::Unknown("a kind of path tag it does not know")),
        }
    }
    if begun || under_way {
        return Err(NotDrawn::Garbled("a shape that never ends"));
    }
    if words.next().is_some() {
        return Err(NotDrawn::Garbled("points left over after the last shape"));
    }
    Ok(shapes)
}

/// The line a style draws, or `None` for a style that fills an area.
fn stroke_of(style: Style) -> Option<Stroke> {
    let flags = style.flags_and_miter_limit;
    if flags & Style::FLAGS_STYLE_BIT == 0 {
        return None;
    }
    let join = match flags & Style::FLAGS_JOIN_MASK {
        Style::FLAGS_JOIN_BITS_MITER => Join::Miter,
        Style::FLAGS_JOIN_BITS_ROUND => Join::Round,
        _ => Join::Bevel,
    };
    let cap = |bits: u32| match bits {
        Style::FLAGS_CAP_BITS_SQUARE => Cap::Square,
        Style::FLAGS_CAP_BITS_ROUND => Cap::Round,
        _ => Cap::Butt,
    };
    let miter_limit = f16_to_f32((flags & Style::MITER_LIMIT_MASK) as u16);
    Some(
        Stroke::new(f64::from(style.line_width))
            .with_join(join)
            .with_start_cap(cap((flags & Style::FLAGS_START_CAP_MASK) >> 2))
            .with_end_cap(cap(flags & Style::FLAGS_END_CAP_MASK))
            .with_miter_limit(f64::from(miter_limit)),
    )
}

/// How a style that fills an area decides what is inside.
fn fill_of(style: Style) -> Fill {
    if style.flags_and_miter_limit & Style::FLAGS_FILL_BIT == 0 { Fill::NonZero } else { Fill::EvenOdd }
}

/// A scene's colour (premultiplied, red in the lowest byte) as the colour it was made from.
fn colour(rgba: u32) -> AlphaColor<Srgb> {
    let [r, g, b, a] = rgba.to_le_bytes();
    if a == 0 {
        return AlphaColor::new([0.0; 4]);
    }
    let alpha = f32::from(a) / 255.0;
    let part = |c: u8| (f32::from(c) / 255.0 / alpha).min(1.0);
    AlphaColor::new([part(r), part(g), part(b), alpha])
}

fn extend_of(bits: u32) -> Result<Extend, NotDrawn> {
    match bits & 0x3 {
        0 => Ok(Extend::Pad),
        1 => Ok(Extend::Repeat),
        2 => Ok(Extend::Reflect),
        _ => Err(NotDrawn::Unknown("a way of repeating a picture it does not know")),
    }
}

fn quality_of(bits: u32) -> Result<ImageQuality, NotDrawn> {
    match bits & 0x3 {
        0 => Ok(ImageQuality::Low),
        1 => Ok(ImageQuality::Medium),
        2 => Ok(ImageQuality::High),
        _ => Err(NotDrawn::Unknown("a way of scaling a picture it does not know")),
    }
}

/// How a layer is blended into what is under it. Only the ways the app's scenes use, each
/// compared with the GPU's renderer in the picture tests: laid over, and added.
fn blend_of(blend: u32) -> Result<BlendMode, NotDrawn> {
    let (mix, compose) = (blend >> 8, blend & 0xff);
    if blend > 0xffff || mix != Mix::Normal as u32 {
        return Err(NotDrawn::Unknown("a way of mixing a layer it has not been shown to do alike"));
    }
    match compose {
        compose if compose == Compose::SrcOver as u32 => Ok(BlendMode::new(Mix::Normal, Compose::SrcOver)),
        compose if compose == Compose::Plus as u32 => Ok(BlendMode::new(Mix::Normal, Compose::Plus)),
        _ => Err(NotDrawn::Unknown("a way of laying a layer it has not been shown to do alike")),
    }
}

/// A picture painted on clear as a texture takes it: rows of four bytes a pixel, red first,
/// each pixel's colour as it is with how solid it is beside it ([`Painted::bytes`]).
pub(crate) fn straight_of(pixmap: &Pixmap) -> Vec<u8> {
    let mut straight = pixmap.data_as_u8_slice().to_vec();
    straighten(&mut straight);
    straight
}

/// Turns premultiplied pixels into straight ones, in place: each colour divided by how solid
/// its pixel is, as the GPU's renderer writes a picture painted on clear.
fn straighten(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let a = u32::from(pixel[3]);
        if a == 0 || a == 255 {
            continue;
        }
        for c in &mut pixel[..3] {
            *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    /// Every pixel of a picture in planes comes out as the standard gives its brightness with
    /// its square's colour, an odd side's last column and row with the samples of their own:
    /// in a small picture, and in one large enough to be shared out among the cores, whose
    /// rows have bytes after their pixels.
    #[test]
    fn planes_become_the_pixels_the_standard_gives() {
        for (w, h, luma_row) in [(5usize, 3usize, 5usize), (641, 363, 648)] {
            let chroma_row = w.div_ceil(2) * 2 + (luma_row - w) / 2 * 2;
            let luma: Vec<u8> = (0..luma_row * h).map(|at| (16 + at * 14 % 220) as u8).collect();
            let chroma: Vec<u8> = (0..chroma_row * h.div_ceil(2)).map(|at| (40 + at * 17 % 180) as u8).collect();
            let colours = crate::YuvColours { matrix: crate::YuvMatrix::Bt709, full_range: false };
            let (width, height) = (w as u32, h as u32);
            let planes = crate::YuvPlanes {
                width,
                height,
                luma: &luma,
                luma_row,
                chroma: crate::YuvChroma::Interleaved(&chroma),
                chroma_row,
                colours,
            };
            let pixels = super::pixmap_of_planes(&planes).expect("planes of their size");
            assert_eq!((usize::from(pixels.width()), usize::from(pixels.height())), (w, h));
            for (at, pixel) in pixels.data().iter().enumerate() {
                let (x, y) = (at % w, at / w);
                let sample = (y / 2) * chroma_row + (x / 2) * 2;
                let exact = colours.rgb(luma[y * luma_row + x], chroma[sample], chroma[sample + 1]);
                let near = |a: u8, b: u8| a.abs_diff(b) <= 1;
                assert!(
                    near(pixel.r, exact[0]) && near(pixel.g, exact[1]) && near(pixel.b, exact[2]) && pixel.a == 255,
                    "{w} x {h}, pixel {x},{y}: {pixel:?} for {exact:?}"
                );
            }
            // One byte fewer than the last row's pixels ask for (the bytes after them aren't needed).
            let short = &chroma[..chroma.len() - (chroma_row - w.div_ceil(2) * 2) - 1];
            let short = crate::YuvChroma::Interleaved(short);
            assert!(super::pixmap_of_planes(&crate::YuvPlanes { chroma: short, ..planes }).is_none());
        }
    }

    use super::*;

    /// Rows sent to a moving picture are kept as the painter draws them: red first whichever
    /// order they came in, the bytes after a row's pixels left out, a pixel that is not solid
    /// multiplied by how solid it is, and the picture known to be solid when every pixel is.
    #[test]
    fn rows_are_kept_as_the_painter_draws_them() {
        // Two rows of two pixels, with four bytes more after each row's.
        let rows = [10, 20, 30, 255, 40, 50, 60, 255, 9, 9, 9, 9, 70, 80, 90, 255, 100, 110, 120, 255, 9, 9, 9, 9];
        let solid = pixmap_of_rows(&rows, 12, 2, 2, false).expect("a pixmap");
        assert_eq!(solid.data_as_u8_slice(), [10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255]);
        assert!(!solid.may_have_transparency());
        let blue_first = pixmap_of_rows(&rows, 12, 2, 2, true).expect("a pixmap");
        assert_eq!(
            blue_first.data_as_u8_slice(),
            [30, 20, 10, 255, 60, 50, 40, 255, 90, 80, 70, 255, 120, 110, 100, 255]
        );
        let mut clear = rows;
        clear[16..20].copy_from_slice(&[200, 100, 50, 51]);
        let clear = pixmap_of_rows(&clear, 12, 2, 2, true).expect("a pixmap");
        assert_eq!(clear.data_as_u8_slice(), [30, 20, 10, 255, 60, 50, 40, 255, 90, 80, 70, 255, 10, 20, 40, 51]);
        assert!(clear.may_have_transparency());
        // (The last row needs only its pixels.)
        assert!(pixmap_of_rows(&rows[..20], 12, 2, 2, false).is_some());
        assert!(pixmap_of_rows(&rows[..19], 12, 2, 2, false).is_none(), "too few bytes");
    }
    use vello::kurbo::{Circle, RoundedRect};
    use vello::peniko::Color;
    use wgpu::{AdapterInfo, Backend, DeviceType};

    fn graphics(name: &str, backend: Backend, device_type: DeviceType) -> AdapterInfo {
        let mut info = AdapterInfo::new(device_type, backend);
        info.name = name.to_owned();
        info
    }

    /// A Raspberry Pi's GPU paints its slides on the processor; every other computer's graphics
    /// paint them on the GPU, as before. The switch forces either way on any of them.
    #[test]
    fn only_a_raspberry_pis_graphics_paint_slides_on_the_processor() {
        let pi5 = graphics("V3D 7.1.7.0", Backend::Vulkan, DeviceType::IntegratedGpu);
        let pi4 = graphics("V3D 4.2.14.0", Backend::Vulkan, DeviceType::IntegratedGpu);
        let others = [
            graphics("Apple M3 Max", Backend::Metal, DeviceType::IntegratedGpu),
            graphics("AMD Radeon R9 M395", Backend::Metal, DeviceType::DiscreteGpu),
            graphics("Intel(R) UHD Graphics 770", Backend::Dx12, DeviceType::IntegratedGpu),
            graphics("Microsoft Basic Render Driver", Backend::Dx12, DeviceType::Cpu),
            graphics("NVIDIA GeForce RTX 2080 Ti", Backend::Vulkan, DeviceType::DiscreteGpu),
            graphics("llvmpipe (LLVM 19.1.7, 256 bits)", Backend::Vulkan, DeviceType::Cpu),
            graphics("Intel(R) Graphics (ADL GT2)", Backend::Vulkan, DeviceType::IntegratedGpu),
            // The Pi's GPU through OpenGL is not what the app draws with there, and is left alone.
            graphics("V3D 7.1.7.0", Backend::Gl, DeviceType::IntegratedGpu),
        ];
        for pi in [&pi5, &pi4] {
            assert!(painter_for(pi, None), "{}", pi.name);
            assert!(painter_for(pi, Some("")), "an empty switch says nothing");
            assert!(painter_for(pi, Some("vello")), "a word that is no answer says nothing");
            assert!(!painter_for(pi, Some("gpu")), "the switch sends a Pi back to its GPU");
            assert!(!painter_for(pi, Some(" GPU ")));
        }
        for other in &others {
            assert!(!painter_for(other, None), "{} ({:?})", other.name, other.backend);
            assert!(!painter_for(other, Some("fast")));
            assert!(painter_for(other, Some("processor")), "the switch has any computer paint on the processor");
            assert!(painter_for(other, Some("Processor ")));
        }
    }

    fn pixel(pixels: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * w + x) * 4) as usize;
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }

    fn close(one: [u8; 4], other: [u8; 4]) -> bool {
        one.iter().zip(other).all(|(a, b)| a.abs_diff(b) <= 2)
    }

    /// Shapes, a line, a gradient, a picture cut to a shape and a see-through layer come out
    /// where the scene puts them and in its colours; the picture is solid on black, and twice
    /// painted it is the same to the byte.
    #[test]
    fn a_scene_is_painted_where_and_as_it_says() {
        let (w, h) = (200u32, 120u32);
        let mut scene = Scene::new();
        let whole = Rect::new(0.0, 0.0, 200.0, 120.0);
        // A red square, moved and doubled by its transform.
        scene.fill(
            Fill::NonZero,
            Affine::translate((10.0, 10.0)) * Affine::scale(2.0),
            Color::from_rgba8(200, 0, 0, 255),
            None,
            &Rect::new(0.0, 0.0, 20.0, 20.0),
        );
        // A green line 6 wide, open, along y = 80.
        scene.stroke(
            &Stroke::new(6.0),
            Affine::IDENTITY,
            Color::from_rgba8(0, 200, 0, 255),
            None,
            &vello::kurbo::Line::new((10.0, 80.0), (90.0, 80.0)),
        );
        // A closed blue outline of a rounded box: its inside stays black.
        scene.stroke(
            &Stroke::new(4.0),
            Affine::IDENTITY,
            Color::from_rgba8(0, 0, 220, 255),
            None,
            &RoundedRect::new(110.0, 10.0, 150.0, 50.0, 6.0),
        );
        // A gradient from white to black, left to right.
        let ramp = Gradient::new_linear((100.0, 0.0), (200.0, 0.0)).with_stops([Color::WHITE, Color::BLACK]);
        scene.fill(Fill::NonZero, Affine::IDENTITY, &ramp, None, &Rect::new(100.0, 60.0, 200.0, 80.0));
        // A picture of four pixels (blue first in memory), scaled up and cut to a circle.
        let picture = crate::Picture::from_rows(
            2,
            2,
            &[255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255],
            8,
            crate::PixelOrder::Bgra,
            false,
        )
        .expect("a picture");
        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &Circle::new((180.0, 100.0), 10.0));
        scene.draw_image(&picture.image, Affine::translate((160.0, 80.0)) * Affine::scale(20.0));
        scene.pop_layer();
        // Half-solid white over the red square's lower half.
        scene.push_layer(Fill::NonZero, Mix::Normal, 0.5, Affine::IDENTITY, &whole);
        scene.fill(Fill::NonZero, Affine::IDENTITY, Color::WHITE, None, &Rect::new(10.0, 30.0, 50.0, 50.0));
        scene.pop_layer();

        let mut painter = ProcessorPainter::new();
        let first = painter.paint(&scene, w, h, false, &[]).expect("painted").to_vec();
        assert_eq!(first.len(), (w * h * 4) as usize);
        assert!(first.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255), "painted on black, every pixel is solid");
        let at = |x, y| pixel(&first, w, x, y);
        assert!(close(at(30, 20), [200, 0, 0, 255]), "the square: {:?}", at(30, 20));
        assert!(close(at(5, 5), [0, 0, 0, 255]), "beside the square: {:?}", at(5, 5));
        assert!(close(at(55, 20), [0, 0, 0, 255]), "right of the square: {:?}", at(55, 20));
        assert!(close(at(50, 80), [0, 200, 0, 255]), "the line: {:?}", at(50, 80));
        assert!(close(at(50, 74), [0, 0, 0, 255]), "above the line: {:?}", at(50, 74));
        // An open line with butt caps stops at its ends, and has no piece closing it.
        assert!(close(at(5, 80), [0, 0, 0, 255]), "before the line: {:?}", at(5, 80));
        assert!(close(at(95, 80), [0, 0, 0, 255]), "after the line: {:?}", at(95, 80));
        assert!(close(at(130, 10), [0, 0, 220, 255]), "the outline's top: {:?}", at(130, 10));
        assert!(close(at(110, 30), [0, 0, 220, 255]), "the outline's left: {:?}", at(110, 30));
        assert!(close(at(130, 30), [0, 0, 0, 255]), "inside the outline: {:?}", at(130, 30));
        let (left, middle, right) = (at(105, 70), at(150, 70), at(195, 70));
        assert!(left[0] > 230 && right[0] < 25, "the gradient's ends: {left:?} {right:?}");
        assert!((110..=145).contains(&middle[0]), "the gradient's middle: {middle:?}");
        assert!(close(at(180, 100), [0, 0, 255, 255]), "the picture, its blue put first: {:?}", at(180, 100));
        assert!(close(at(162, 82), [0, 0, 0, 255]), "the picture's corner, cut off by the circle: {:?}", at(162, 82));
        assert!(close(at(30, 40), [228, 128, 128, 255]), "half-solid white over red: {:?}", at(30, 40));
        let name = picture.image.data.id();
        assert!(crate::pictures::ready_copy(name, 0).is_some(), "kept ready for the next painting");

        let again = painter.paint(&scene, w, h, false, &[]).expect("painted again").to_vec();
        assert!(first == again, "the same scene painted twice gives the same bytes");
        // Another painter, with nothing kept, paints the same bytes too.
        let other = ProcessorPainter::new().paint(&scene, w, h, false, &[]).expect("painted").to_vec();
        assert!(first == other, "a new painter gives the same bytes");

        // The picture's own pixels let go, the painter lets its copy go at the next painting.
        drop(picture);
        drop(scene);
        painter.paint(&Scene::new(), w, h, false, &[]).expect("an empty scene");
        assert!(crate::pictures::ready_copy(name, 0).is_none());
    }

    /// A picture painted on clear keeps its pixels once until its straight ones are asked for.
    #[test]
    fn a_see_through_pictures_straight_pixels_are_made_only_when_asked_for() {
        let mut scene = Scene::new();
        let half_red = Color::from_rgba8(255, 0, 0, 128);
        scene.fill(Fill::NonZero, Affine::IDENTITY, half_red, None, &Rect::new(0.0, 0.0, 8.0, 8.0));
        let painted = ProcessorPainter::new().paint_kept(&scene, 16, 8, true, &[]).expect("painted");
        assert_eq!(painted.bytes_held(), 16 * 8 * 4, "the premultiplied pixels alone");
        let premultiplied = painted.pixmap().data_as_u8_slice()[..4].to_vec();
        let straight = painted.bytes()[..4].to_vec();
        assert!(premultiplied[0] < 140 && straight[0] > 250, "{premultiplied:?} then {straight:?}");
        assert_eq!(painted.bytes_held(), 2 * 16 * 8 * 4, "both, once asked for");
        // One painted on black never has a second copy.
        let solid = ProcessorPainter::new().paint_kept(&scene, 16, 8, false, &[]).expect("painted");
        let _ = solid.bytes();
        assert_eq!(solid.bytes_held(), 16 * 8 * 4);
    }

    /// Painted on clear, a picture is clear where nothing is drawn, and a half-solid colour
    /// keeps its own strength beside how solid it is (straight alpha).
    #[test]
    fn a_see_through_picture_is_clear_where_nothing_is_drawn() {
        let (w, h) = (64u32, 64u32);
        let mut scene = Scene::new();
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(255, 255, 255, 128),
            None,
            &Rect::new(0.0, 0.0, 32.0, 64.0),
        );
        let mut painter = ProcessorPainter::new();
        let pixels = painter.paint(&scene, w, h, true, &[]).expect("painted").to_vec();
        let drawn = pixel(&pixels, w, 10, 10);
        assert!(close(drawn, [255, 255, 255, 128]), "straight alpha: {drawn:?}");
        assert_eq!(pixel(&pixels, w, 50, 10), [0, 0, 0, 0], "clear where nothing is drawn");
        // The same painter then paints on black again: nothing of the clear picture is left.
        let solid = painter.paint(&scene, w, h, false, &[]).expect("painted").to_vec();
        assert!(close(pixel(&solid, w, 10, 10), [128, 128, 128, 255]));
        assert_eq!(pixel(&solid, w, 50, 10), [0, 0, 0, 255]);
    }

    /// A scene drawn with a picture kept only on the GPU, or larger than the painter holds, is
    /// not painted at all: it is said, for the GPU's renderer to take it whole.
    #[test]
    fn what_cannot_be_painted_whole_is_not_painted() {
        let picture = crate::Picture::from_rgba(1, 1, vec![9, 9, 9, 255]).expect("a picture");
        let mut scene = Scene::new();
        scene.fill(Fill::NonZero, Affine::IDENTITY, Color::WHITE, None, &Rect::new(0.0, 0.0, 8.0, 8.0));
        scene.draw_image(&picture.image, Affine::IDENTITY);
        let mut painter = ProcessorPainter::new();
        assert_eq!(painter.paint(&scene, 16, 16, false, &[picture.image.data.id()]).err(), Some(NotDrawn::OnGpu));
        assert!(painter.paint(&scene, 16, 16, false, &[picture.image.data.id() + 1]).is_ok());
        assert_eq!(painter.paint(&scene, 70_000, 16, false, &[]).err(), Some(NotDrawn::TooLarge));
        assert_eq!(painter.paint(&scene, 0, 16, false, &[]).err(), Some(NotDrawn::TooLarge));
        // A way of mixing a layer that was never compared with the GPU's is refused.
        let mut mixed = Scene::new();
        mixed.push_layer(Fill::NonZero, Mix::Multiply, 1.0, Affine::IDENTITY, &Rect::new(0.0, 0.0, 8.0, 8.0));
        mixed.fill(Fill::NonZero, Affine::IDENTITY, Color::WHITE, None, &Rect::new(0.0, 0.0, 8.0, 8.0));
        mixed.pop_layer();
        assert!(matches!(painter.paint(&mixed, 16, 16, false, &[]), Err(NotDrawn::Unknown(_))));
        // And the painter paints on after each refusal.
        assert!(painter.paint(&scene, 16, 16, false, &[]).is_ok());
    }

    /// A line's style is read back as it was written: width, joins, caps and the miter limit.
    #[test]
    fn a_lines_style_is_read_back_as_written() {
        for (join, start, end) in [
            (Join::Round, Cap::Butt, Cap::Butt),
            (Join::Miter, Cap::Square, Cap::Round),
            (Join::Bevel, Cap::Round, Cap::Square),
        ] {
            let written =
                Stroke::new(7.5).with_join(join).with_start_cap(start).with_end_cap(end).with_miter_limit(3.0);
            let read = stroke_of(Style::from_stroke(&written).expect("a style")).expect("a line");
            assert_eq!((read.width, read.join, read.start_cap, read.end_cap), (7.5, join, start, end));
            assert!((read.miter_limit - 3.0).abs() < 0.01, "{}", read.miter_limit);
        }
        assert!(stroke_of(Style::from_fill(Fill::EvenOdd)).is_none());
        assert_eq!(fill_of(Style::from_fill(Fill::EvenOdd)), Fill::EvenOdd);
        assert_eq!(fill_of(Style::from_fill(Fill::NonZero)), Fill::NonZero);
    }

    /// The outlines read out of a scene are the ones put in: closed for an area, open or
    /// closed as drawn for a line, with nothing of the marker each line's outline ends with.
    #[test]
    fn outlines_are_read_back_as_drawn() {
        use vello::kurbo::{PathEl, Shape as _};
        let mut scene = Scene::new();
        let mut open = BezPath::new();
        open.move_to((0.0, 0.0));
        open.line_to((10.0, 0.0));
        open.quad_to((15.0, 5.0), (10.0, 10.0));
        open.move_to((20.0, 20.0));
        open.curve_to((25.0, 20.0), (30.0, 25.0), (30.0, 30.0));
        let mut closed = BezPath::new();
        closed.move_to((0.0, 0.0));
        closed.line_to((10.0, 0.0));
        closed.line_to((10.0, 10.0));
        closed.close_path();
        scene.stroke(&Stroke::new(2.0), Affine::IDENTITY, Color::WHITE, None, &open);
        scene.stroke(&Stroke::new(2.0), Affine::IDENTITY, Color::WHITE, None, &closed);
        scene.fill(
            Fill::NonZero,
            Affine::scale(2.0),
            Color::WHITE,
            Some(Affine::translate((3.0, 0.0))),
            &Rect::new(0.0, 0.0, 4.0, 4.0),
        );
        let read = shapes(scene.encoding()).expect("read");
        assert_eq!(read.len(), 3);
        assert_eq!(read[0].outline.elements(), open.elements());
        // The closing line is written out, then the outline closed.
        let closing: Vec<PathEl> = closed.elements()[..3]
            .iter()
            .copied()
            .chain([PathEl::LineTo((0.0, 0.0).into()), PathEl::ClosePath])
            .collect();
        assert_eq!(read[1].outline.elements(), &closing[..]);
        assert_eq!(read[2].outline.bounding_box(), Rect::new(0.0, 0.0, 4.0, 4.0));
        assert!(matches!(read[2].outline.elements().last(), Some(PathEl::ClosePath)));
        // The area's brush has a place of its own; the lines' brushes lie where their shapes do.
        assert_ne!(read[2].placed, read[2].brush_placed);
        assert_eq!(read[0].placed, read[0].brush_placed);
        let place = |index: Option<usize>| scene.encoding().transforms[index.expect("a place")].to_kurbo();
        assert_eq!(place(read[2].placed), Affine::scale(2.0));
        assert_eq!(place(read[2].brush_placed), Affine::scale(2.0) * Affine::translate((3.0, 0.0)));
    }
}
