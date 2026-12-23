//! Draws a [`Painter`]'s frame with wgpu, into a window or a texture.
//!
//! Passes: shapes at full size; if anything glows, the same shapes at half
//! size as linear light, blurred through a mip chain; frosted plates split
//! the first pass and blur what is below them; a composite adds the light and
//! the film grain.

use std::collections::HashMap;

use anyhow::{Context, Result};
use bytemuck::Pod;
use wgpu::util::DeviceExt;

use crate::gfx::painter::{Batch, ClipGpu, Inst, Painter, TextureId, TextureKind, TextureOp};
use crate::gfx::text::ATLAS;

const SCENE: wgpu::TextureFormat = wgpu::TextureFormat::Rgb10a2Unorm;
const LIGHT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const BLOOM_LEVELS: usize = 6;
const FROST_LEVELS: usize = 4;
/// Overall strength of the bloom, and the share each level passes on to the
/// next wider one.
const BLOOM: f32 = 1.35;
const BLOOM_SPREAD: f64 = 0.62;
const GRAIN: f32 = 0.0075;

/// Create a device suitable for the renderer. `surface` must be presentable
/// if given.
pub fn open_device(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        compatible_surface: surface,
        power_preference: wgpu::PowerPreference::LowPower,
        ..Default::default()
    }))
    .context("no graphics adapter")?;
    let timing = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("innards"),
        required_features: timing,
        ..Default::default()
    }))?;
    Ok((adapter, device, queue))
}

/// A GPU buffer that grows with its content.
struct Growable {
    buffer: wgpu::Buffer,
    usage: wgpu::BufferUsages,
}

impl Growable {
    fn new(device: &wgpu::Device, label: &str, bytes: u64) -> Self {
        let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
        Self {
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes,
                usage,
                mapped_at_creation: false,
            }),
            usage,
        }
    }
    /// Returns true if the buffer was replaced.
    fn reserve(&mut self, device: &wgpu::Device, bytes: u64) -> bool {
        if bytes <= self.buffer.size() {
            return false;
        }
        self.buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: bytes.next_power_of_two(),
            usage: self.usage,
            mapped_at_creation: false,
        });
        true
    }
}

/// A chain of ever smaller textures for wide blurs.
struct Chain {
    views: Vec<wgpu::TextureView>,
    /// Bind group reading level i.
    reads: Vec<wgpu::BindGroup>,
}

impl Chain {
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        (w, h): (u32, u32),
        levels: usize,
    ) -> Self {
        let views: Vec<_> = (0..levels)
            .map(|i| target(device, (w >> i, h >> i), LIGHT))
            .collect();
        let reads = views
            .iter()
            .map(|v| read_group(device, layout, sampler, v))
            .collect();
        Self { views, reads }
    }
}

fn target(
    device: &wgpu::Device,
    (w, h): (u32, u32),
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    texture(device, (w.max(1), h.max(1)), format, usage).create_view(&Default::default())
}

pub(crate) fn texture(
    device: &wgpu::Device,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

fn read_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    view: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

struct Targets {
    size: (u32, u32),
    scene: wgpu::TextureView,
    scene_read: wgpu::BindGroup,
    bloom: Chain,
    /// Present once something frosted was drawn.
    frost: Option<Chain>,
    composite: wgpu::BindGroup,
    shapes: wgpu::BindGroup,
    shapes_glow: wgpu::BindGroup,
}

struct Image {
    texture: wgpu::Texture,
    group: wgpu::BindGroup,
    kind: TextureKind,
}

struct Pipelines {
    shapes: wgpu::RenderPipeline,
    glow: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
}

struct Layouts {
    shapes: wgpu::BindGroupLayout,
    read: wgpu::BindGroupLayout,
    composite: wgpu::BindGroupLayout,
}

/// GPU state; independent of where the picture goes.
pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pipelines: Pipelines,
    layouts: Layouts,
    clamp: wgpu::Sampler,
    repeat: wgpu::Sampler,
    globals: wgpu::Buffer,
    globals_glow: wgpu::Buffer,
    composite_params: wgpu::Buffer,
    insts: Growable,
    clips: Growable,
    data: Growable,
    atlas: wgpu::Texture,
    atlas_view: wgpu::TextureView,
    black: wgpu::TextureView,
    blank_image: wgpu::BindGroup,
    images: HashMap<TextureId, Image>,
    targets: Option<Targets>,
    timer: Option<Timer>,
}

struct Timer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
}

fn entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    ty: wgpu::BindingType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    }
}

const TEXTURE: wgpu::BindingType = wgpu::BindingType::Texture {
    sample_type: wgpu::TextureSampleType::Float { filterable: true },
    view_dimension: wgpu::TextureViewDimension::D2,
    multisampled: false,
};
const SAMPLER: wgpu::BindingType = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);

const fn buffer(ty: wgpu::BufferBindingType) -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty,
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

fn layouts(device: &wgpu::Device) -> Layouts {
    use wgpu::ShaderStages as S;
    let both = S::VERTEX_FRAGMENT;
    let storage = buffer(wgpu::BufferBindingType::Storage { read_only: true });
    let uniform = buffer(wgpu::BufferBindingType::Uniform);
    let make = |entries: &[wgpu::BindGroupLayoutEntry]| {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries,
        })
    };
    Layouts {
        shapes: make(&[
            entry(0, both, uniform),
            entry(1, both, storage),
            entry(2, both, storage),
            entry(3, S::FRAGMENT, storage),
            entry(4, S::FRAGMENT, TEXTURE),
            entry(5, S::FRAGMENT, SAMPLER),
            entry(6, S::FRAGMENT, TEXTURE),
        ]),
        read: make(&[
            entry(0, S::FRAGMENT, TEXTURE),
            entry(1, S::FRAGMENT, SAMPLER),
        ]),
        composite: make(&[
            entry(0, S::FRAGMENT, TEXTURE),
            entry(1, S::FRAGMENT, uniform),
        ]),
    }
}

fn pipelines(device: &wgpu::Device, l: &Layouts, out: wgpu::TextureFormat) -> Pipelines {
    let module = |label, src: &str| {
        device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(src.into()),
        })
    };
    let shapes = module("shapes", include_str!("shapes.wgsl"));
    let post = module("post", include_str!("post.wgsl"));
    let premultiplied = wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
    let share = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Constant,
        dst_factor: wgpu::BlendFactor::OneMinusConstant,
        operation: wgpu::BlendOperation::Add,
    };
    let spread = wgpu::BlendState {
        color: share,
        alpha: share,
    };
    let make = |module: &wgpu::ShaderModule,
                fs: &str,
                groups: &[&wgpu::BindGroupLayout],
                format,
                blend,
                topology| {
        let groups: Vec<_> = groups.iter().map(|g| Some(*g)).collect();
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &groups,
            ..Default::default()
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(fs),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    use wgpu::PrimitiveTopology::{TriangleList, TriangleStrip};
    let shape_groups = [&l.shapes, &l.read];
    let pre = Some(premultiplied);
    Pipelines {
        shapes: make(&shapes, "fs", &shape_groups, SCENE, pre, TriangleStrip),
        glow: make(&shapes, "fs_glow", &shape_groups, LIGHT, pre, TriangleStrip),
        down: make(&post, "fs_down", &[&l.read], LIGHT, None, TriangleList),
        up: make(
            &post,
            "fs_up",
            &[&l.read],
            LIGHT,
            Some(spread),
            TriangleList,
        ),
        composite: make(
            &post,
            "fs_composite",
            &[&l.read, &l.composite],
            out,
            None,
            TriangleList,
        ),
    }
}

impl Renderer {
    /// `out` is the format of the views passed to [`Renderer::render`]; it
    /// should not be an `…Srgb` one, since colours are already encoded.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, out: wgpu::TextureFormat) -> Self {
        let layouts = layouts(&device);
        let pipelines = pipelines(&device, &layouts, out);
        let sampler = |mode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: mode,
                address_mode_v: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            })
        };
        let clamp = sampler(wgpu::AddressMode::ClampToEdge);
        let repeat = sampler(wgpu::AddressMode::Repeat);
        let uniform = |bytes| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("globals"),
                size: bytes,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let atlas = texture(
            &device,
            (ATLAS, ATLAS),
            wgpu::TextureFormat::R8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let black = target(&device, (1, 1), LIGHT);
        let blank_image = read_group(&device, &layouts.read, &repeat, &black);
        let timer = device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
            .then(|| Timer::new(&device));
        Self {
            pipelines,
            globals: uniform(16),
            globals_glow: uniform(16),
            composite_params: uniform(16),
            insts: Growable::new(&device, "shapes", 1 << 20),
            clips: Growable::new(&device, "clips", 1 << 14),
            data: Growable::new(&device, "data", 1 << 18),
            atlas_view: atlas.create_view(&Default::default()),
            atlas,
            black,
            blank_image,
            images: HashMap::new(),
            targets: None,
            timer,
            layouts,
            clamp,
            repeat,
            device,
            queue,
        }
    }

    fn shape_group(&self, globals: &wgpu::Buffer, backdrop: &wgpu::TextureView) -> wgpu::BindGroup {
        let view = wgpu::BindingResource::TextureView;
        let entries = [
            globals.as_entire_binding(),
            self.insts.buffer.as_entire_binding(),
            self.clips.buffer.as_entire_binding(),
            self.data.buffer.as_entire_binding(),
            view(&self.atlas_view),
            wgpu::BindingResource::Sampler(&self.clamp),
            view(backdrop),
        ];
        let entries: Vec<_> = entries
            .into_iter()
            .enumerate()
            .map(|(i, resource)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource,
            })
            .collect();
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layouts.shapes,
            entries: &entries,
        })
    }

    fn build_targets(&self, size: (u32, u32), frosted: bool) -> Targets {
        let (d, l) = (&self.device, &self.layouts);
        let scene = target(d, size, SCENE);
        let half = (size.0.div_ceil(2), size.1.div_ceil(2));
        let quarter = (size.0.div_ceil(4), size.1.div_ceil(4));
        let bloom = Chain::new(d, &l.read, &self.clamp, half, BLOOM_LEVELS);
        let frost = frosted.then(|| Chain::new(d, &l.read, &self.clamp, quarter, FROST_LEVELS));
        let composite = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &l.composite,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&bloom.views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.composite_params.as_entire_binding(),
                },
            ],
        });
        let backdrop = frost.as_ref().map_or(&self.black, |f| &f.views[0]);
        Targets {
            size,
            scene_read: read_group(d, &l.read, &self.clamp, &scene),
            shapes: self.shape_group(&self.globals, backdrop),
            shapes_glow: self.shape_group(&self.globals_glow, &self.black),
            scene,
            bloom,
            frost,
            composite,
        }
    }

    fn apply_texture_ops(&mut self, ops: &mut Vec<TextureOp>) {
        for op in ops.drain(..) {
            match op {
                TextureOp::Create { id, w, h, kind } => {
                    let format = match kind {
                        TextureKind::Rgba => wgpu::TextureFormat::Rgba8Unorm,
                        TextureKind::Value => wgpu::TextureFormat::R8Unorm,
                    };
                    let usage =
                        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
                    let texture = texture(&self.device, (w.max(1), h.max(1)), format, usage);
                    let view = texture.create_view(&Default::default());
                    let group = read_group(&self.device, &self.layouts.read, &self.repeat, &view);
                    let image = Image {
                        texture,
                        group,
                        kind,
                    };
                    self.images.insert(id, image);
                }
                TextureOp::Update { id, at, size, data } => {
                    let Some(img) = self.images.get(&id) else {
                        continue;
                    };
                    let texel = if img.kind == TextureKind::Rgba { 4 } else { 1 };
                    let fits = at[0] + size[0] <= img.texture.width()
                        && at[1] + size[1] <= img.texture.height()
                        && data.len() == (size[0] * size[1] * texel) as usize;
                    debug_assert!(fits, "texture update out of bounds or of the wrong length");
                    if fits && !data.is_empty() {
                        upload(&self.queue, &img.texture, at, size, texel, &data);
                    }
                }
                TextureOp::Free(id) => {
                    self.images.remove(&id);
                }
            }
        }
    }

    fn upload_buffers(&mut self, p: &Painter) -> bool {
        fn bytes<T: Pod>(n: usize) -> u64 {
            (n * std::mem::size_of::<T>()) as u64
        }
        let count: usize = p.layers.values().map(|l| l.insts.len()).sum();
        let d = &self.device;
        let mut moved = self.insts.reserve(d, bytes::<Inst>(count));
        moved |= self.clips.reserve(d, bytes::<ClipGpu>(p.clips.len()));
        moved |= self.data.reserve(d, bytes::<f32>(p.data.len()));
        let mut at = 0;
        for l in p.layers.values().filter(|l| !l.insts.is_empty()) {
            self.queue
                .write_buffer(&self.insts.buffer, at, bytemuck::cast_slice(&l.insts));
            at += bytes::<Inst>(l.insts.len());
        }
        self.queue
            .write_buffer(&self.clips.buffer, 0, bytemuck::cast_slice(&p.clips));
        if !p.data.is_empty() {
            self.queue
                .write_buffer(&self.data.buffer, 0, bytemuck::cast_slice(&p.data));
        }
        moved
    }

    /// Draw the painter's frame into `view`, `size` physical pixels large.
    /// The painter keeps its content, so the same frame can be drawn again.
    pub fn render(&mut self, p: &mut Painter, view: &wgpu::TextureView, size: (u32, u32)) {
        self.apply_texture_ops(&mut p.texture_ops);
        if let Some((lo, hi)) = p.fonts.dirty.take() {
            let rows = &p.fonts.atlas[(lo * ATLAS) as usize..(hi.min(ATLAS) * ATLAS) as usize];
            let extent = [ATLAS, hi.min(ATLAS) - lo];
            upload(&self.queue, &self.atlas, [0, lo], extent, 1, rows);
        }
        let moved = self.upload_buffers(p);

        let mut batches: Vec<Batch> = Vec::new();
        let mut base = 0;
        for l in p.layers.values() {
            batches.extend(l.batches.iter().map(|b| Batch {
                start: b.start + base,
                end: b.end + base,
                ..*b
            }));
            base += l.insts.len() as u32;
        }
        let glows = p
            .layers
            .values()
            .any(|l| l.insts.iter().any(|i| i.glow > 0.0));
        let frosted = batches.iter().any(|b| b.snapshot);
        let stale = self
            .targets
            .as_ref()
            .is_none_or(|t| moved || t.size != size || (frosted && t.frost.is_none()));
        if stale {
            self.targets = Some(self.build_targets(size, frosted));
        }

        let (w, h) = (size.0 as f32, size.1 as f32);
        let write = |b, v: [f32; 4]| self.queue.write_buffer(b, 0, bytemuck::cast_slice(&v));
        write(&self.globals, [w, h, 1.0, 0.0]);
        write(&self.globals_glow, [w, h, 0.5, 1.0]);
        let bloom = if glows { BLOOM } else { 0.0 };
        write(&self.composite_params, [bloom, GRAIN, 0.0, 0.0]);

        let mut enc = self.device.create_command_encoder(&Default::default());
        self.encode(&mut enc, view, &batches, glows);
        if let Some(t) = &self.timer {
            enc.resolve_query_set(&t.set, 0..2, &t.resolve, 0);
            enc.copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, 16);
        }
        self.queue.submit([enc.finish()]);
    }

    fn encode(
        &self,
        enc: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        batches: &[Batch],
        glows: bool,
    ) {
        let Some(t) = &self.targets else { return };
        // A pass needs at least one of the two stamps, or none at all.
        let stamps = |begin: Option<u32>, end: Option<u32>| {
            self.timer
                .as_ref()
                .filter(|_| begin.or(end).is_some())
                .map(|t| wgpu::RenderPassTimestampWrites {
                    query_set: &t.set,
                    beginning_of_pass_write_index: begin,
                    end_of_pass_write_index: end,
                })
        };
        // Shapes, interrupted wherever a frosted plate needs a picture of
        // what is below it.
        let mut rest = batches;
        let mut first = true;
        loop {
            let run = rest
                .iter()
                .skip(1)
                .position(|b| b.snapshot)
                .map_or(rest.len(), |i| i + 1);
            if let (true, Some(f)) = (rest.first().is_some_and(|b| b.snapshot), &t.frost) {
                if first {
                    begin(enc, &t.scene, CLEAR, stamps(Some(0), None));
                    first = false;
                }
                self.blur(enc, f, Some(&t.scene_read), 0.75);
            }
            let load = if first { CLEAR } else { wgpu::LoadOp::Load };
            let mut pass = begin(enc, &t.scene, load, stamps(first.then_some(0), None));
            self.draw_batches(&mut pass, &self.pipelines.shapes, &t.shapes, &rest[..run]);
            first = false;
            rest = &rest[run..];
            if rest.is_empty() {
                break;
            }
        }
        if glows {
            let mut pass = begin(enc, &t.bloom.views[0], CLEAR, None);
            self.draw_batches(&mut pass, &self.pipelines.glow, &t.shapes_glow, batches);
            drop(pass);
            self.blur(enc, &t.bloom, None, BLOOM_SPREAD);
        }
        let mut pass = begin(enc, view, CLEAR, stamps(None, Some(1)));
        pass.set_pipeline(&self.pipelines.composite);
        pass.set_bind_group(0, &t.scene_read, &[]);
        pass.set_bind_group(1, &t.composite, &[]);
        pass.draw(0..3, 0..1);
    }

    fn draw_batches(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        group: &wgpu::BindGroup,
        batches: &[Batch],
    ) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        for b in batches {
            let image = b
                .texture
                .and_then(|id| self.images.get(&id))
                .map_or(&self.blank_image, |i| &i.group);
            pass.set_bind_group(1, image, &[]);
            pass.draw(0..4, b.start..b.end);
        }
    }

    /// Blur level 0 of a chain, or `source` if given, into its level 0.
    fn blur(
        &self,
        enc: &mut wgpu::CommandEncoder,
        chain: &Chain,
        source: Option<&wgpu::BindGroup>,
        spread: f64,
    ) {
        let mut step = |to: &wgpu::TextureView, from: &wgpu::BindGroup, up: bool| {
            let load = if up { wgpu::LoadOp::Load } else { CLEAR };
            let mut pass = begin(enc, to, load, None);
            pass.set_pipeline(if up {
                &self.pipelines.up
            } else {
                &self.pipelines.down
            });
            let c = wgpu::Color {
                r: spread,
                g: spread,
                b: spread,
                a: spread,
            };
            pass.set_blend_constant(c);
            pass.set_bind_group(0, from, &[]);
            pass.draw(0..3, 0..1);
        };
        if let Some(s) = source {
            step(&chain.views[0], s, false);
        }
        let n = chain.views.len();
        for i in 1..n {
            step(&chain.views[i], &chain.reads[i - 1], false);
        }
        for i in (0..n - 1).rev() {
            step(&chain.views[i], &chain.reads[i + 1], true);
        }
    }

    /// GPU time of the last rendered frame in milliseconds; waits for it.
    /// `None` if the GPU can't tell.
    pub fn gpu_time_ms(&self) -> Option<f32> {
        let t = self.timer.as_ref()?;
        let bytes = read_buffer(&self.device, &t.read).ok()?;
        t.read.unmap();
        let v: &[u64] = bytemuck::cast_slice(&bytes);
        let ns = v[1].saturating_sub(v[0]) as f32 * self.queue.get_timestamp_period();
        Some(ns * 1e-6)
    }
}

impl Timer {
    fn new(device: &wgpu::Device) -> Self {
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("timer"),
                size: 16,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            set: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: None,
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("timer"),
                contents: &[0; 16],
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            }),
            read: buffer(wgpu::BufferUsages::MAP_READ),
        }
    }
}

const CLEAR: wgpu::LoadOp<wgpu::Color> = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);

fn begin<'e>(
    enc: &'e mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
    timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
) -> wgpu::RenderPass<'e> {
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        timestamp_writes,
        ..Default::default()
    })
}

fn upload(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    at: [u32; 2],
    size: [u32; 2],
    texel: u32,
    data: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: at[0],
                y: at[1],
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size[0] * texel),
            rows_per_image: Some(size[1]),
        },
        wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
    );
}

/// Map a buffer, wait, and copy it out. The buffer stays mapped.
fn read_buffer(device: &wgpu::Device, buf: &wgpu::Buffer) -> Result<Vec<u8>> {
    let slice = buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device.poll(wgpu::PollType::wait_indefinitely())?;
    rx.recv()??;
    Ok(slice.get_mapped_range()?.to_vec())
}

/// Renders into memory instead of a window.
pub struct Offscreen {
    pub renderer: Renderer,
    texture: Option<(wgpu::Texture, (u32, u32))>,
}

impl Offscreen {
    pub fn new() -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let (_, device, queue) = open_device(&instance, None)?;
        Ok(Self {
            renderer: Renderer::new(device, queue, wgpu::TextureFormat::Rgba8Unorm),
            texture: None,
        })
    }

    /// How long the GPU worked on the last frame, in milliseconds.
    pub fn gpu_time_ms(&self) -> Option<f32> {
        self.renderer.gpu_time_ms()
    }

    /// Draw a frame without reading it back.
    pub fn draw(&mut self, p: &mut Painter, size: (u32, u32)) {
        if self.texture.as_ref().is_none_or(|(_, s)| *s != size) {
            let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
            let format = wgpu::TextureFormat::Rgba8Unorm;
            self.texture = Some((texture(&self.renderer.device, size, format, usage), size));
        }
        if let Some((t, _)) = &self.texture {
            let view = t.create_view(&Default::default());
            self.renderer.render(p, &view, size);
        }
    }

    /// Draw a frame and return tightly packed RGBA pixels.
    pub fn pixels(&mut self, p: &mut Painter, size: (u32, u32)) -> Result<Vec<u8>> {
        self.draw(p, size);
        let (w, h) = size;
        let (texture, _) = self.texture.as_ref().context("nothing drawn")?;
        let device = &self.renderer.device;
        let row = (w * 4).next_multiple_of(256);
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.renderer.queue.submit([enc.finish()]);
        let data = read_buffer(device, &buf)?;
        Ok(data
            .chunks(row as usize)
            .flat_map(|r| &r[..(w * 4) as usize])
            .copied()
            .collect())
    }
}

/// Write RGBA pixels as a PNG file.
pub fn write_png(path: &std::path::Path, pixels: &[u8], (w, h): (u32, u32)) -> Result<()> {
    let file =
        std::fs::File::create(path).with_context(|| format!("can't write {}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(pixels)?;
    Ok(())
}
