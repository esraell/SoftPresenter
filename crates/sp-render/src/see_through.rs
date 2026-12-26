//! See-through screens, for a church that streams: the words over a camera picture in a video
//! switcher. Their picture is painted on clear ([`Painter::paint_see_through`](crate::Painter)),
//! which leaves each pixel's colour as it is with how solid it is beside it (straight alpha).
//! Here: how one such picture gives way to the next, and how one is shown in a window, which a
//! display can only show solid: its colours as they are or premultiplied, or its key (how solid
//! each pixel is, as a grey) for a switcher that takes the colours and the key as two inputs.

use sp_model::TransitionKind;
use vello::kurbo::{Affine, Rect};
use vello::peniko::{BlendMode, Compose, Fill, Mix};
use vello::{Scene, wgpu};

/// One see-through picture giving way to another, `amount` of the way through (0 is all `from`,
/// 1 is all `to`). Both must have been built for a target of this size.
///
/// On a solid screen every transition hides the old picture under the new one's solid
/// background as it comes. A see-through picture has none, so a push or a wipe would leave the
/// old words showing under the new until the end, and a dissolve would lay the new words over
/// the old at full strength. So here every transition but a cut is a true cross-fade: the old
/// picture fades out exactly as the new one fades in, so a pixel clear in both stays clear and
/// one solid in both stays solid. A fade through black or white goes through clear instead:
/// on a stream, that is the camera alone.
pub fn see_through_transition(kind: TransitionKind, from: &Scene, to: &Scene, amount: f32, w: u32, h: u32) -> Scene {
    let a = amount.clamp(0.0, 1.0);
    let whole = Rect::new(0.0, 0.0, f64::from(w), f64::from(h));
    let mut scene = Scene::new();
    let mut lay = |picture: &Scene, alpha: f32, blend: BlendMode| {
        if alpha <= 0.0 {
            return;
        }
        scene.push_layer(Fill::NonZero, blend, alpha, Affine::IDENTITY, &whole);
        scene.append(picture, None);
        scene.pop_layer();
    };
    match kind {
        TransitionKind::Cut => lay(to, 1.0, Mix::Normal.into()),
        TransitionKind::FadeBlack | TransitionKind::FadeWhite if a < 0.5 => {
            lay(from, 1.0 - a * 2.0, Mix::Normal.into())
        }
        TransitionKind::FadeBlack | TransitionKind::FadeWhite => lay(to, a * 2.0 - 1.0, Mix::Normal.into()),
        _ => {
            // The old at 1 − a, and the new added to it at a (not laid over it): every pixel
            // is the old one's share and the new one's together, its alpha too.
            lay(from, 1.0 - a, Mix::Normal.into());
            lay(to, a, BlendMode::new(Mix::Normal, Compose::Plus));
        }
    }
    scene
}

/// The step of [`see_through_transition`] as a sum of its two pictures, each with its colours
/// multiplied by its alpha (as [`Painter::paint_pixels_clear`](crate::Painter) paints one):
/// `from * weights.from + to * weights.to`, colours and alpha alike. Every kind is such a sum,
/// and none adds a colour: what a display's two planes show of two such pictures at these
/// alphas, with nothing painted.
pub fn see_through_weights(kind: TransitionKind, amount: f32) -> crate::Weights {
    let a = amount.clamp(0.0, 1.0);
    let (from, to) = match kind {
        TransitionKind::Cut => (0.0, 1.0),
        TransitionKind::FadeBlack | TransitionKind::FadeWhite if a < 0.5 => (1.0 - a * 2.0, 0.0),
        TransitionKind::FadeBlack | TransitionKind::FadeWhite => (0.0, a * 2.0 - 1.0),
        _ => (1.0 - a, a),
    };
    crate::Weights { from, to, plus: [0.0; 3] }
}

/// How a picture painted see-through is shown in a window: solid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Solid {
    /// The colours as they are, at full strength right to the soft edges of the words; black
    /// where it is clear. The fill for a switcher that multiplies it by the key itself.
    Straight,
    /// The colours multiplied by how solid each pixel is: the picture laid over black. The fill
    /// for a switcher whose key is set to premultiplied.
    Premultiplied,
    /// How solid each pixel is, as a grey: white where solid, black where clear, greys at the
    /// soft edges. The key.
    Key,
    /// As it is, how solid it is beside it: a picture that is solid already, copied.
    AsIs,
}

const SHADER: &str = r"
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) place: vec2<f32>,
}

// One triangle that covers the whole target, the picture the right way up.
@vertex
fn whole(@builtin(vertex_index) index: u32) -> Out {
    var out: Out;
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    out.position = vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
    out.place = vec2<f32>(corner.x, 1.0 - corner.y);
    return out;
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var sampled: sampler;

@fragment
fn as_is(in: Out) -> @location(0) vec4<f32> {
    return textureSample(picture, sampled, in.place);
}

@fragment
fn straight(in: Out) -> @location(0) vec4<f32> {
    let colour = textureSample(picture, sampled, in.place);
    return vec4<f32>(colour.rgb, 1.0);
}

@fragment
fn premultiplied(in: Out) -> @location(0) vec4<f32> {
    let colour = textureSample(picture, sampled, in.place);
    return vec4<f32>(colour.rgb * colour.a, 1.0);
}

@fragment
fn key(in: Out) -> @location(0) vec4<f32> {
    let colour = textureSample(picture, sampled, in.place);
    return vec4<f32>(colour.a, colour.a, colour.a, 1.0);
}
";

/// Draws a picture painted see-through into a target of another format (a window's next
/// picture), filling it, solid as [`Solid`] says: what is written is never see-through, so a
/// window can't show what is behind it. A picture of another size than the target is scaled,
/// smoothly. One for each window, made for the format of its pictures.
pub struct SolidPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// Between the picture's pixels where it is scaled, and one of them for each of the
    /// target's where it is not, so what is copied at its own size is copied to the bit.
    sampler: wgpu::Sampler,
    exact: wgpu::Sampler,
    shown: Solid,
    format: wgpu::TextureFormat,
}

impl SolidPass {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, shown: Solid) -> SolidPass {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sp-render solid pass"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let exact = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sp-render solid pass, pixel for pixel"),
            ..Default::default()
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sp-render solid pass"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sp-render solid pass"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sp-render solid pass"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let fragment = match shown {
            Solid::AsIs => "as_is",
            Solid::Straight => "straight",
            Solid::Premultiplied => "premultiplied",
            Solid::Key => "key",
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sp-render solid pass"),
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
                entry_point: Some(fragment),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        SolidPass { pipeline, layout, sampler, exact, shown, format }
    }

    /// How it shows pictures.
    pub fn shown(&self) -> Solid {
        self.shown
    }

    /// The format of the targets it draws into.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Records drawing `picture` (a view of a texture made by [`target_texture`](crate::target_texture)
    /// and painted see-through) into `target`, which it fills.
    pub fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        picture: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) {
        self.record(device, encoder, (picture, &self.sampler), target, None, None);
    }

    /// Records drawing `picture` into a part of `target` (left, top, width, height in its
    /// pixels, inside it), with black everywhere else, or nothing at all there where `clear`
    /// asks. A picture of the part's own size is copied pixel for pixel. A part of no size
    /// leaves the target empty.
    pub fn draw_in(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        picture: &wgpu::Texture,
        target: &wgpu::TextureView,
        part: [u32; 4],
        clear: bool,
    ) {
        let own_size = (picture.width(), picture.height()) == (part[2], part[3]);
        let sampler = if own_size { &self.exact } else { &self.sampler };
        let picture = picture.create_view(&wgpu::TextureViewDescriptor::default());
        self.record(device, encoder, (&picture, sampler), target, Some((part, clear)), None);
    }

    /// As [`SolidPass::draw_in`], with black over `without` too (left, top, width, height in the
    /// target's pixels): nothing of the picture is drawn there, in the same pass.
    pub fn draw_in_without(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        picture: &wgpu::Texture,
        target: &wgpu::TextureView,
        part: [u32; 4],
        without: [u32; 4],
    ) {
        let own_size = (picture.width(), picture.height()) == (part[2], part[3]);
        let sampler = if own_size { &self.exact } else { &self.sampler };
        let picture = picture.create_view(&wgpu::TextureViewDescriptor::default());
        self.record(device, encoder, (&picture, sampler), target, Some((part, false)), Some(without));
    }

    fn record(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (picture, sampler): (&wgpu::TextureView, &wgpu::Sampler),
        target: &wgpu::TextureView,
        part: Option<([u32; 4], bool)>,
        without: Option<[u32; 4]>,
    ) {
        let around = if part.is_some_and(|(_, clear)| clear) { wgpu::Color::TRANSPARENT } else { wgpu::Color::BLACK };
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sp-render solid pass"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(picture) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sp-render solid pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(around), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        let Some(([left, top, wide, tall], _)) = part else {
            pass.draw(0..3, 0..1);
            return;
        };
        if wide == 0 || tall == 0 {
            return;
        }
        // The picture fills the part, and is drawn only in the pieces of it that are wanted.
        pass.set_viewport(left as f32, top as f32, wide as f32, tall as f32, 0.0, 1.0);
        let pieces = pieces_around([left, top, wide, tall], without);
        for [left, top, wide, tall] in pieces.into_iter().flatten() {
            pass.set_scissor_rect(left, top, wide, tall);
            pass.draw(0..3, 0..1);
        }
    }
}

/// The pieces of `part` that lie outside `without` (each left, top, width, height): all of the
/// part when nothing is left out or it lies beside the part; else what is above it and below
/// it, across the part, and what is left and right of it between those. None has no size.
fn pieces_around(part: [u32; 4], without: Option<[u32; 4]>) -> [Option<[u32; 4]>; 4] {
    let ends = |[left, top, wide, tall]: [u32; 4]| (left, top, left.saturating_add(wide), top.saturating_add(tall));
    let (x0, y0, x1, y1) = ends(part);
    let piece = |left: u32, top: u32, right: u32, bottom: u32| {
        (left < right && top < bottom).then(|| [left, top, right - left, bottom - top])
    };
    let whole = [piece(x0, y0, x1, y1), None, None, None];
    let Some((left, top, right, bottom)) = without.map(ends) else { return whole };
    let (left, top, right, bottom) = (left.max(x0), top.max(y0), right.min(x1), bottom.min(y1));
    if left >= right || top >= bottom {
        return whole;
    }
    [piece(x0, y0, x1, top), piece(x0, bottom, x1, y1), piece(x0, top, left, bottom), piece(right, top, x1, bottom)]
}

#[cfg(test)]
mod tests {
    use super::pieces_around;

    /// A picture drawn without a place in it is drawn in the pieces around that place: together
    /// they are the part but for the place, and no two of them share a pixel.
    #[test]
    fn the_pieces_around_a_place_are_the_part_without_it() {
        let part = [10, 20, 100, 50];
        let whole = [Some(part), None, None, None];
        assert_eq!(pieces_around(part, None), whole);
        assert_eq!(pieces_around(part, Some([0, 0, 10, 20])), whole, "a place beside the part");
        assert_eq!(pieces_around(part, Some([40, 30, 0, 9])), whole, "a place of no size");
        assert_eq!(pieces_around([10, 20, 0, 50], None), [None; 4], "a part of no size");
        assert_eq!(pieces_around(part, Some([0, 0, 500, 500])), [None; 4], "all of it left out");
        // In a corner, in the middle, and over an edge.
        for without in [[80, 50, 30, 20], [40, 30, 20, 10], [90, 60, 400, 400], [0, 0, 20, 30]] {
            let pieces = pieces_around(part, Some(without));
            let within = |[left, top, wide, tall]: [u32; 4], x: u32, y: u32| {
                (left..left + wide).contains(&x) && (top..top + tall).contains(&y)
            };
            for (x, y) in (0..130).flat_map(|x| (0..90).map(move |y| (x, y))) {
                let drawn = pieces.iter().flatten().filter(|piece| within(**piece, x, y)).count();
                let wanted = within(part, x, y) && !within(without, x, y);
                assert_eq!(drawn, usize::from(wanted), "{without:?} at {x}, {y}: {pieces:?}");
            }
        }
    }
}
