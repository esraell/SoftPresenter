//! The cheapest way to show a picture behind a slide that stands still: a live input's or a
//! playing video's picture put into the screen's picture by one pass, with none of the
//! renderer's passes. The slide above it, drawn once into a texture
//! ([`Painter::cache_split`](crate::Painter::cache_split)), is laid over it by another
//! ([`FadeBlend::draw_over`](crate::FadeBlend::draw_over)), or by none where it draws nothing.
//!
//! The renderer works out the whole target anew for each picture and copies the picture into its
//! own texture of pictures first. On an Intel Iris 5100 that was some 35 ms at 1920 x 1080, more
//! than a video's picture lasts.
//!
//! What it draws is what the renderer draws of the same lower part, within a level: a picture
//! of its place's own size texel for texel, another between its nearest four texels, each
//! multiplied by its alpha, over one flat colour. Only a lower part that is just that is drawn
//! this way ([`UnderOf::lone_media`](crate::UnderOf::lone_media)).

use sp_model::Rgba;
use vello::wgpu;

use crate::gpu::{Behind, refused};
use crate::{Painter, Picture};

/// Where a picture that is all of a screen's lower part goes, and the colour under and beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoneMedia {
    /// Left, top, width and height in the target's pixels, inside it.
    pub place: [u32; 4],
    /// Solid.
    pub base: Rgba,
}

const SHADER: &str = r"
struct Placing {
    // Left and top of the place, and how many of the picture's texels one pixel is, across and down.
    place: vec4<f32>,
    // x: 1 when the picture's bytes have blue first. y: 1 when it is of its place's own size.
    how: vec4<f32>,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var<uniform> placing: Placing;

@vertex
fn whole(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn texel(at: vec2<i32>) -> vec4<f32> {
    let last = vec2<i32>(textureDimensions(picture)) - vec2<i32>(1, 1);
    let colour = textureLoad(picture, clamp(at, vec2<i32>(0, 0), last), 0);
    return vec4<f32>(colour.rgb * colour.a, colour.a);
}

@fragment
fn lay(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let inside = position.xy - placing.place.xy;
    var colour: vec4<f32>;
    if placing.how.y > 0.5 {
        colour = texel(vec2<i32>(floor(inside)));
    } else {
        let at = inside * placing.place.zw - vec2<f32>(0.5, 0.5);
        let first = vec2<i32>(floor(at));
        let share = fract(at);
        let above = mix(texel(first), texel(first + vec2<i32>(1, 0)), share.x);
        let below = mix(texel(first + vec2<i32>(0, 1)), texel(first + vec2<i32>(1, 1)), share.x);
        colour = mix(above, below, share.y);
    }
    if placing.how.x > 0.5 {
        colour = colour.bgra;
    }
    return colour;
}
";

/// Draws a lone picture into a texture that [`target_texture`](crate::target_texture) makes. One
/// for each thread that draws.
pub struct MediaPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    /// The texture that a picture whose pixels are in memory was last sent into, and that
    /// picture, whose pixels are kept: another can't be taken for it. Several screens showing
    /// one picture have it sent once.
    sent: Option<(Picture, wgpu::Texture)>,
    uploads: u64,
}

impl MediaPass {
    /// Fails if the graphics refuse the pass, saying why: drawn with it, a target would only stay
    /// as it was. The renderer then draws every picture.
    pub fn new(device: &wgpu::Device) -> Result<MediaPass, String> {
        refused(device, || MediaPass::with_shader(device, SHADER))
    }

    fn with_shader(device: &wgpu::Device, shader: &str) -> MediaPass {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sp-render media pass"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sp-render media pass"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sp-render media pass"),
            source: wgpu::ShaderSource::Wgsl(shader.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sp-render media pass"),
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
                entry_point: Some("lay"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sp-render media pass"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        MediaPass { pipeline, layout, uniform, sent: None, uploads: 0 }
    }

    /// How many pictures whose pixels are in memory were sent to the GPU, for tests.
    pub fn uploads(&self) -> u64 {
        self.uploads
    }

    /// Lets go of the texture and the picture kept for a live input, which is on no more.
    pub fn let_go(&mut self) {
        self.sent = None;
    }

    /// Draws `picture` into `target` as `at` says, filling the target, and submits it. A picture
    /// whose pixels are in a texture already (a playing video's) is drawn from it as `painter`
    /// was last sent it; one whose pixels are in memory is sent to the GPU first. False, with
    /// nothing drawn, for a place outside the target, a picture too large for a texture, or one
    /// with its pixels only where this painter or device can't reach them.
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        painter: &Painter,
        picture: &Picture,
        at: LoneMedia,
        target: &wgpu::Texture,
    ) -> bool {
        let [left, top, wide, high] = at.place;
        let inside = |from: u32, long: u32, all: u32| long > 0 && from.checked_add(long).is_some_and(|end| end <= all);
        if !inside(left, wide, target.width()) || !inside(top, high, target.height()) || at.base.a != 255 {
            return false;
        }
        let texture = match painter.behind(device, picture) {
            Behind::Texture(texture) => texture,
            Behind::Memory => match self.send(device, queue, picture) {
                Some(texture) => texture,
                None => return false,
            },
            Behind::Elsewhere => return false,
        };
        let (across, down) = (picture.width() as f32 / wide as f32, picture.height() as f32 / high as f32);
        let own_size = (picture.width(), picture.height()) == (wide, high);
        let yes = |is: bool| if is { 1.0 } else { 0.0 };
        let words = [left as f32, top as f32, across, down, yes(picture.blue_first()), yes(own_size), 0.0, 0.0];
        let bytes: Vec<u8> = words.iter().flat_map(|word: &f32| word.to_le_bytes()).collect();
        queue.write_buffer(&self.uniform, 0, &bytes);
        let from = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sp-render media pass"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&from) },
                wgpu::BindGroupEntry { binding: 1, resource: self.uniform.as_entire_binding() },
            ],
        });
        let into = target.create_view(&wgpu::TextureViewDescriptor::default());
        let part = |byte: u8| f64::from(byte) / 255.0;
        let base = wgpu::Color { r: part(at.base.r), g: part(at.base.g), b: part(at.base.b), a: 1.0 };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sp-render media pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &into,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(base), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_scissor_rect(left, top, wide, high);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
        // (As after a fade's blend: what the GPU has finished with is let go of.)
        let _ = device.poll(wgpu::PollType::Poll);
        true
    }

    /// The texture with the pixels of a picture that has them in memory, sent if it is not the
    /// one sent last; the texture is made again only for another size.
    fn send(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, picture: &Picture) -> Option<wgpu::Texture> {
        if let Some((have, texture)) = &self.sent
            && have.same_as(picture)
        {
            return Some(texture.clone());
        }
        let (width, height) = (picture.width(), picture.height());
        let most = device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > most || height > most {
            return None;
        }
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let kept = self.sent.take().map(|(_, texture)| texture).filter(|texture| texture.size() == size);
        let texture = kept.unwrap_or_else(|| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("sp-render media pass"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        });
        queue.write_texture(
            texture.as_image_copy(),
            picture.pixels(),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None },
            size,
        );
        self.uploads += 1;
        self.sent = Some((picture.clone(), texture.clone()));
        Some(texture)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// One device for the tests here that need one, never destroyed; `None`, said, with no GPU.
    pub(crate) fn device(test: &str) -> Option<&'static wgpu::Device> {
        static MADE: std::sync::OnceLock<Option<wgpu::Device>> = std::sync::OnceLock::new();
        let made = MADE.get_or_init(|| {
            let context: &'static mut _ = Box::leak(Box::new(vello::util::RenderContext::new()));
            let at = pollster::block_on(context.device(None))?;
            Some(context.devices[at].device.clone())
        });
        if made.is_none() {
            println!("SKIPPED: {test}: no GPU here");
        }
        made.as_ref()
    }

    /// The graphics give back a pipeline that can never be used where they refuse one, and
    /// drawing with it would say that a picture was drawn: it is known as the pass is made.
    #[test]
    fn a_pass_the_graphics_refuse_is_no_pass() {
        let Some(device) = device("a_pass_the_graphics_refuse_is_no_pass") else { return };
        assert!(MediaPass::new(device).is_ok());
        let other = SHADER.replace("fn lay(", "fn another(");
        let made = refused(device, || MediaPass::with_shader(device, &other));
        assert!(made.is_err_and(|why| why.contains("media pass")), "the refused pipeline is named");
    }
}
