//! Draws a [`Painter`]'s frame with wgpu, into a window or a texture.
//!
//! Passes: shapes at full size; if anything glows, the same shapes at half
//! size as linear light, blurred through a mip chain; frosted plates split
//! the first pass and blur what is below them; a composite adds the light and
//! the film grain.

use std::collections::HashMap;

use anyhow::{Context, Result};
use wgpu::util::DeviceExt;

use crate::gfx::painter::{Batch, ClipGpu, Inst, Painter, TextureId, TextureKind, TextureOp};
use crate::gfx::text::{ATLAS, place};

#[cfg(not(target_family = "wasm"))]
#[path = "offscreen.rs"]
mod offscreen;
#[cfg(not(target_family = "wasm"))]
pub use offscreen::{Offscreen, write_png};

const SCENE: wgpu::TextureFormat = wgpu::TextureFormat::Rgb10a2Unorm;
const LIGHT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const BLOOM_LEVELS: usize = 6;
const FROST_LEVELS: usize = 4;
/// Overall strength of the bloom, and the share each level passes on to the
/// next wider one.
const BLOOM: f32 = 1.35;
const BLOOM_SPREAD: f64 = 0.62;
const GRAIN: f32 = 0.0075;

/// What may be used to draw. Wine doesn't know enough of Direct3D 12 yet, and
/// leaves Vulkan to the system.
#[cfg(not(target_family = "wasm"))]
pub fn backends() -> wgpu::Backends {
    if innards_host::on_wine() { wgpu::Backends::VULKAN } else { wgpu::Backends::all() }
}

/// Which of several graphics cards is asked first. Under Wine that is the one
/// that also drives the display: others often can't show anything there.
fn wanted() -> wgpu::PowerPreference {
    if innards_host::on_wine() { wgpu::PowerPreference::HighPerformance } else { wgpu::PowerPreference::LowPower }
}

/// The graphics that suit best. `surface` must be presentable if given.
pub async fn best_adapter(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<wgpu::Adapter> {
    let wanted = wgpu::RequestAdapterOptions { compatible_surface: surface, power_preference: wanted(), ..Default::default() };
    instance.request_adapter(&wanted).await.context("no graphics adapter")
}

/// All that say they can show something in this window, real ones first.
#[cfg(not(target_family = "wasm"))]
pub async fn all_adapters(instance: &wgpu::Instance, surface: &wgpu::Surface<'_>) -> Vec<wgpu::Adapter> {
    let mut all = instance.enumerate_adapters(backends()).await;
    all.retain(|a| a.is_surface_supported(surface));
    all.sort_by_key(|a| match a.get_info().device_type {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::Cpu => 3,
        _ => 2,
    });
    all
}

/// Create a device suitable for the renderer.
pub async fn open_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue)> {
    let mut timing = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
    if innards_host::WEB {
        // Nobody could wait for the result there.
        timing = wgpu::Features::empty();
    }
    // WebGL2 has less of everything, but pictures may be as large as they can.
    let required_limits = if adapter.limits().max_storage_buffers_per_shader_stage < LISTS {
        wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())
    } else {
        wgpu::Limits::default()
    };
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("innards"),
            required_features: timing,
            required_limits,
            ..Default::default()
        })
        .await?;
    Ok((device, queue))
}

/// Shapes, clips and values.
const LISTS: u32 = 3;

/// How the shader for the shapes gets its lists. The bytes are the same.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Feed {
    Buffers,
    /// For WebGL2, which has no buffers that a shader can read like that.
    Textures,
}

impl Feed {
    fn of(device: &wgpu::Device) -> Self {
        if device.limits().max_storage_buffers_per_shader_stage < LISTS {
            Self::Textures
        } else {
            Self::Buffers
        }
    }
}

const TEXEL: u32 = 16;

/// A list on the GPU that grows with its content.
struct List {
    store: Store,
    /// Texels in a row of the texture.
    row: u32,
    /// Bytes on their way to a texture.
    scratch: Vec<u8>,
}

enum Store {
    Buffer(wgpu::Buffer),
    Texture(wgpu::Texture, wgpu::TextureView),
}

impl Store {
    fn buffer(device: &wgpu::Device, size: u64) -> Self {
        Self::Buffer(device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }))
    }
    fn texture(device: &wgpu::Device, row: u32, rows: u32) -> Self {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let t = texture(device, (row, rows), wgpu::TextureFormat::Rgba32Uint, usage);
        let view = t.create_view(&Default::default());
        Self::Texture(t, view)
    }
}

impl List {
    fn new(device: &wgpu::Device, feed: Feed, row: u32, bytes: u64) -> Self {
        let rows = bytes.div_ceil((row * TEXEL) as u64) as u32;
        Self {
            store: match feed {
                Feed::Buffers => Store::buffer(device, bytes),
                Feed::Textures => Store::texture(device, row, rows),
            },
            row,
            scratch: Vec::new(),
        }
    }

    fn binding(&self) -> wgpu::BindingResource<'_> {
        match &self.store {
            Store::Buffer(b) => b.as_entire_binding(),
            Store::Texture(_, view) => wgpu::BindingResource::TextureView(view),
        }
    }

    /// Returns true if there had to be a larger one.
    fn write<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        parts: impl Iterator<Item = &'a [u8]> + Clone,
    ) -> bool {
        let bytes: u64 = parts.clone().map(|p| p.len() as u64).sum();
        let rows = bytes.div_ceil((self.row * TEXEL) as u64) as u32;
        let larger = match &self.store {
            Store::Buffer(b) => {
                (bytes > b.size()).then(|| Store::buffer(device, bytes.next_power_of_two()))
            }
            Store::Texture(t, _) => (rows > t.height())
                .then(|| Store::texture(device, self.row, rows.next_power_of_two())),
        };
        let moved = larger.is_some();
        if let Some(l) = larger {
            self.store = l;
        }
        match &self.store {
            Store::Buffer(b) => {
                let mut at = 0;
                for p in parts.filter(|p| !p.is_empty()) {
                    queue.write_buffer(b, at, p);
                    at += p.len() as u64;
                }
            }
            Store::Texture(t, _) if rows > 0 => {
                self.scratch.clear();
                parts.for_each(|p| self.scratch.extend_from_slice(p));
                self.scratch.resize((rows * self.row * TEXEL) as usize, 0);
                upload(queue, t, [0, 0], [self.row, rows], TEXEL, &self.scratch);
            }
            Store::Texture(..) => {}
        }
        moved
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
    insts: List,
    clips: List,
    data: List,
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

/// The size of a `T` in a list, in texels.
const fn texels<T>() -> u32 {
    std::mem::size_of::<T>() as u32 / TEXEL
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

fn layouts(device: &wgpu::Device, feed: Feed) -> Layouts {
    use wgpu::ShaderStages as S;
    let both = S::VERTEX_FRAGMENT;
    let list = match feed {
        Feed::Buffers => buffer(wgpu::BufferBindingType::Storage { read_only: true }),
        Feed::Textures => wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Uint,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
    };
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
            entry(1, both, list),
            entry(2, both, list),
            entry(3, S::FRAGMENT, list),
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

fn pipelines(
    device: &wgpu::Device,
    feed: Feed,
    l: &Layouts,
    out: wgpu::TextureFormat,
) -> Pipelines {
    let module = |label, src: &str| {
        device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(src.into()),
        })
    };
    let shapes = match feed {
        Feed::Buffers => concat!(include_str!("shapes.wgsl"), include_str!("from_buffers.wgsl")),
        Feed::Textures => concat!(include_str!("shapes.wgsl"), include_str!("from_textures.wgsl")),
    };
    let shapes = module("shapes", shapes);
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
        let feed = Feed::of(&device);
        Self::fed_by(feed, device, queue, out)
    }

    pub(crate) fn fed_by(
        feed: Feed,
        device: wgpu::Device,
        queue: wgpu::Queue,
        out: wgpu::TextureFormat,
    ) -> Self {
        let layouts = layouts(&device, feed);
        let pipelines = pipelines(&device, feed, &layouts, out);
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
            // The last only because `place` has to have it.
            wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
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
            // Rows as from_textures.wgsl has them: 256 shapes, 256 clips,
            // 4096 values.
            insts: List::new(&device, feed, 256 * texels::<Inst>(), 1 << 20),
            clips: List::new(&device, feed, 256 * texels::<ClipGpu>(), 1 << 14),
            data: List::new(&device, feed, 1024, 1 << 18),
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
            self.insts.binding(),
            self.clips.binding(),
            self.data.binding(),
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

    /// Returns true if something is in another place than before.
    fn upload_lists(&mut self, p: &Painter) -> bool {
        use bytemuck::cast_slice;
        let (d, q) = (&self.device, &self.queue);
        let insts = p.layers.values().map(|l| cast_slice(&l.insts));
        let mut moved = self.insts.write(d, q, insts);
        moved |= self.clips.write(d, q, [cast_slice(&p.clips)].into_iter());
        moved |= self.data.write(d, q, [cast_slice(&p.data)].into_iter());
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
        // Not every system has them.
        #[allow(unreachable_code, clippy::never_loop)]
        for (picture, at) in p.fonts.pictures.drain(..) {
            place(&self.queue, &self.atlas, picture, at);
        }
        let moved = self.upload_lists(p);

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
