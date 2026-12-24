//! The cheapest way to show a fade between two pictures that are already in textures
//! ([`CachedSide`]): one pass that reads a texel of each and adds them up, with no scene to
//! encode or sort and none of the renderer's passes. Only the transitions that are a plain sum of
//! the two pictures (and perhaps a flat colour) are done this way ([`blend_weights`]); the rest
//! are drawn by the renderer from the same textures.
//!
//! The sums are the renderer's own for those transitions, taken in the same (non-linear) colour
//! values it blends in, and with the same ends: nothing but the old picture at 0 and the new
//! one at 1.
//!
//! Two slides kept over a playing video ([`Painter::cache_split`](crate::Painter::cache_split):
//! each slide's own part on clear, the video drawn live below) fade the same way, in one pass
//! over the video's picture ([`FadeBlend::draw_over`]). A step of such a fade is
//! `from * (video under old slide) + to * (video under new slide) + plus`, and a slide `S` with
//! alpha `s` over the video `V` is `S * s + V * (1 - s)`, so the step is the video times
//! `from * (1 - a) + to * (1 - b)` plus `from * A * a + to * B * b + plus`: what the pass adds
//! to the video's picture already in the target, with nothing of either slide drawn again.

use sp_model::TransitionKind;
use vello::wgpu;

use crate::CachedSide;
use crate::gpu::refused;

/// What a fade step is made of: `from * from + to * to + plus`, each colour value of a texel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weights {
    pub from: f32,
    pub to: f32,
    /// A flat colour added (a fade through black adds none, one through white adds its share).
    pub plus: [f32; 3],
}

/// The weights of a transition `amount` of the way through, for the kinds that are a sum of the
/// two pictures; `None` for the others (they move or cut one of the pictures).
pub fn blend_weights(kind: TransitionKind, amount: f32) -> Option<Weights> {
    let a = amount.clamp(0.0, 1.0);
    // The renderer lays one picture over the other with a share of its strength, so the old
    // picture keeps what the new one does not cover.
    Some(match kind {
        TransitionKind::Dissolve => Weights { from: 1.0 - a, to: a, plus: [0.0; 3] },
        // Each fades on its own over black: the old at 1 - a, then the new at a over that.
        TransitionKind::Fade => Weights { from: (1.0 - a) * (1.0 - a), to: a, plus: [0.0; 3] },
        TransitionKind::FadeBlack | TransitionKind::FadeWhite => {
            let through = if kind == TransitionKind::FadeBlack { 0.0 } else { 1.0 };
            if a < 0.5 {
                let t = a * 2.0;
                Weights { from: 1.0 - t, to: 0.0, plus: [through * t; 3] }
            } else {
                let t = a * 2.0 - 1.0;
                Weights { from: 0.0, to: t, plus: [through * (1.0 - t); 3] }
            }
        }
        _ => return None,
    })
}

const SHADER: &str = r"
struct Mixing {
    weights: vec4<f32>,
    plus: vec4<f32>,
}

@group(0) @binding(0) var from_picture: texture_2d<f32>;
@group(0) @binding(1) var to_picture: texture_2d<f32>;
@group(0) @binding(2) var<uniform> mixing: Mixing;

@vertex
fn whole(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn mix_pictures(@builtin(position) place: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(place.xy);
    let before = textureLoad(from_picture, at, 0).rgb;
    let after = textureLoad(to_picture, at, 0).rgb;
    return vec4<f32>(before * mixing.weights.x + after * mixing.weights.y + mixing.plus.rgb, 1.0);
}

// Two slides on clear (straight alpha) over the picture the target already holds: the colour
// to add, and with it how much of that picture to take away (the target keeps `1 - alpha`).
@fragment
fn mix_over(@builtin(position) place: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(place.xy);
    let before = textureLoad(from_picture, at, 0);
    let after = textureLoad(to_picture, at, 0);
    // (A whole picture before is solid.)
    let solid = max(before.a, mixing.weights.z);
    let below = mixing.weights.x * (1.0 - solid) + mixing.weights.y * (1.0 - after.a);
    let slides = before.rgb * (solid * mixing.weights.x) + after.rgb * (after.a * mixing.weights.y);
    return vec4<f32>(slides + mixing.plus.rgb, 1.0 - clamp(below, 0.0, 1.0));
}
";

/// Draws a fade step from two cached sides into a texture of the same size and of the format
/// [`target_texture`](crate::target_texture) makes. One for each thread that draws.
pub struct FadeBlend {
    pipeline: wgpu::RenderPipeline,
    /// The same over the picture the target holds (see [`FadeBlend::draw_over`]).
    over: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
}

impl FadeBlend {
    /// Fails if the graphics refuse one of its passes, saying why: a target drawn with that would
    /// only stay as it was, and the words be missing over a picture laid without the renderer.
    pub fn new(device: &wgpu::Device) -> Result<FadeBlend, String> {
        refused(device, || FadeBlend::with_shader(device, SHADER))
    }

    fn with_shader(device: &wgpu::Device, shader: &str) -> FadeBlend {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sp-render fade blend"),
            entries: &[
                entry(0, texture),
                entry(1, texture),
                entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sp-render fade blend"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sp-render fade blend"),
            source: wgpu::ShaderSource::Wgsl(shader.into()),
        });
        let pipeline_of = |entry_point: &'static str, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("sp-render fade blend"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("whole"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry_point),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = pipeline_of("mix_pictures", None);
        // What the pass gives is added to the target's picture, less the share of it the pass
        // says the slides cover.
        let over = pipeline_of("mix_over", Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING));
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sp-render fade blend"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        FadeBlend { pipeline, over, layout, uniform }
    }

    /// Draws `weights` of the two sides into `target` (a view of a texture made by
    /// [`target_texture`](crate::target_texture), the sides' size), filling it, and submits it.
    /// False, with nothing drawn, when the sides are not that size.
    pub fn draw(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        from: &CachedSide,
        to: &CachedSide,
        weights: Weights,
        target: &wgpu::Texture,
    ) -> bool {
        let size = (target.width(), target.height());
        if from.is_split() || to.is_split() || from.size() != size || to.size() != size {
            return false;
        }
        self.pass(device, queue, &self.pipeline, wgpu::LoadOp::Clear(wgpu::Color::BLACK), (from, to), weights, target);
        true
    }

    /// True when [`FadeBlend::draw_over`] can draw these two sides into `target`: `to` is a slide
    /// kept over a part drawn live ([`Painter::cache_split`](crate::Painter::cache_split)), `from`
    /// is another or a whole solid picture, and both are of the target's size.
    pub fn fits_over(&self, from: &CachedSide, to: &CachedSide, target: &wgpu::Texture) -> bool {
        let size = (target.width(), target.height());
        to.is_split() && from.size() == size && to.size() == size
    }

    /// Draws `weights` of two slides kept over a part drawn live (a playing video's picture)
    /// into `target`, over what it holds: the caller has just painted that lower part into it,
    /// whole and solid ([`CachedSide::under`], the same for both sides), and this adds the two
    /// slides' own parts and takes away the share of the lower part they cover. (A `from` that is
    /// a whole picture covers all of it, by its share of the step.) The result is
    /// the same sum [`FadeBlend::draw`] makes of the two whole pictures, with the lower part as
    /// it is now. Submits it. False, with nothing drawn, when [`FadeBlend::fits_over`] is.
    pub fn draw_over(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        from: &CachedSide,
        to: &CachedSide,
        weights: Weights,
        target: &wgpu::Texture,
    ) -> bool {
        if !self.fits_over(from, to, target) {
            return false;
        }
        self.pass(device, queue, &self.over, wgpu::LoadOp::Load, (from, to), weights, target);
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn pass(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline: &wgpu::RenderPipeline,
        load: wgpu::LoadOp<wgpu::Color>,
        (from, to): (&CachedSide, &CachedSide),
        weights: Weights,
        target: &wgpu::Texture,
    ) {
        let whole = if from.is_split() { 0.0 } else { 1.0 };
        let words = [weights.from, weights.to, whole, 0.0, weights.plus[0], weights.plus[1], weights.plus[2], 0.0];
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        queue.write_buffer(&self.uniform, 0, &bytes);
        // (A side painted on the processor may not have been sent to its texture yet.)
        from.send(device, queue);
        to.send(device, queue);
        let (from, to) = (from.view(device), to.view(device));
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sp-render fade blend"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&from) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&to) },
                wgpu::BindGroupEntry { binding: 2, resource: self.uniform.as_entire_binding() },
            ],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sp-render fade blend"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
        // The renderer looks at the device after each picture, which lets go of what the GPU has
        // finished with (the textures of fades that are over, and each step's own bindings);
        // a step that never calls it would leave all that held until something else did.
        let _ = device.poll(wgpu::PollType::Poll);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Either of its passes refused by the graphics is known as the blend is made.
    #[test]
    fn a_blend_the_graphics_refuse_is_no_blend() {
        let Some(device) = crate::media_pass::tests::device("a_blend_the_graphics_refuse_is_no_blend") else { return };
        assert!(FadeBlend::new(device).is_ok());
        for pass in ["fn mix_pictures(", "fn mix_over("] {
            assert!(SHADER.contains(pass), "{pass}");
            let other = SHADER.replace(pass, "fn another(");
            let made = refused(device, || FadeBlend::with_shader(device, &other));
            assert!(made.is_err_and(|why| why.contains("fade blend")), "{pass}: the refused pipeline is named");
        }
    }
}
