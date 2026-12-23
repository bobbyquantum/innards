//! A small custom 2D renderer on wgpu.
//!
//! The UI records shapes into a [`Painter`] in logical pixels; [`Gpu`]
//! draws the whole list with one instanced draw call.

pub mod text;

use std::sync::Arc;

use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};

pub use text::Text;
use text::ATLAS;

pub type Color = [f32; 4];

pub const fn rgb(hex: u32) -> Color {
    rgba(hex, 1.0)
}

pub const fn rgba(hex: u32, a: f32) -> Color {
    [
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
        a,
    ]
}

pub fn with_alpha(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Inst {
    a: [f32; 4],
    color: [f32; 4],
    border: [f32; 4],
    p: [f32; 4],
    uv: [f32; 4],
}

const KIND_RECT: f32 = 0.0;
const KIND_GLYPH: f32 = 1.0;
const KIND_LINE: f32 = 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[0] < self.x + self.w && p[1] >= self.y && p[1] < self.y + self.h
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// Records shapes for one frame.
pub struct Painter {
    insts: Vec<Inst>,
    pub text: Text,
    pub scale: f32,
}

impl Painter {
    pub fn new(scale: f32) -> Result<Self> {
        Ok(Self {
            insts: Vec::with_capacity(16 * 1024),
            text: Text::new()?,
            scale,
        })
    }

    pub fn rect(&mut self, r: Rect, color: Color, radius: f32) {
        self.rect_border(r, color, radius, color, 0.0);
    }

    pub fn rect_border(&mut self, r: Rect, color: Color, radius: f32, border: Color, bw: f32) {
        self.insts.push(Inst {
            a: [r.x, r.y, r.w, r.h],
            color,
            border,
            p: [radius, bw, KIND_RECT, 0.0],
            uv: [0.0; 4],
        });
    }

    pub fn circle(&mut self, c: [f32; 2], r: f32, color: Color) {
        self.rect(Rect::new(c[0] - r, c[1] - r, r * 2.0, r * 2.0), color, r);
    }

    pub fn circle_border(&mut self, c: [f32; 2], r: f32, color: Color, border: Color, bw: f32) {
        self.rect_border(
            Rect::new(c[0] - r, c[1] - r, r * 2.0, r * 2.0),
            color,
            r,
            border,
            bw,
        );
    }

    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], thickness: f32, color: Color) {
        self.insts.push(Inst {
            a: [a[0], a[1], b[0], b[1]],
            color,
            border: color,
            p: [0.0, 0.0, KIND_LINE, thickness],
            uv: [0.0; 4],
        });
    }

    /// Cubic bezier with horizontal tangents — the classic patch cable.
    pub fn cable(&mut self, a: [f32; 2], b: [f32; 2], thickness: f32, color: Color) {
        let dx = (b[0] - a[0]).abs().max(30.0) * 0.5 + (b[1] - a[1]).abs() * 0.15;
        let c1 = [a[0] + dx, a[1]];
        let c2 = [b[0] - dx, b[1]];
        let n = 28;
        let mut prev = a;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let p = [
                u * u * u * a[0] + 3.0 * u * u * t * c1[0] + 3.0 * u * t * t * c2[0] + t * t * t * b[0],
                u * u * u * a[1] + 3.0 * u * u * t * c1[1] + 3.0 * u * t * t * c2[1] + t * t * t * b[1],
            ];
            self.line(prev, p, thickness, color);
            prev = p;
        }
    }

    /// Arc from angle `a0` to `a1` (radians, 0 = right, clockwise on screen).
    pub fn arc(&mut self, c: [f32; 2], r: f32, a0: f32, a1: f32, thickness: f32, color: Color) {
        let n = (((a1 - a0).abs() * r / 4.0).ceil() as usize).clamp(2, 96);
        let pt = |a: f32| [c[0] + r * a.cos(), c[1] + r * a.sin()];
        let mut prev = pt(a0);
        for i in 1..=n {
            let p = pt(a0 + (a1 - a0) * i as f32 / n as f32);
            self.line(prev, p, thickness, color);
            prev = p;
        }
    }

    fn px(&self, size: f32) -> u32 {
        (size * self.scale).round().max(1.0) as u32
    }

    pub fn text_width(&self, s: &str, size: f32) -> f32 {
        self.text.advance(s, self.px(size)) / self.scale
    }

    /// Draw text with its top-left at (x, y). Returns the width drawn.
    pub fn text(&mut self, x: f32, y: f32, size: f32, color: Color, s: &str) -> f32 {
        let px = self.px(size);
        let sc = self.scale;
        let baseline = (y * sc + self.text.ascent(px)).round();
        let mut pen = (x * sc).round();
        for ch in s.chars() {
            let g = self.text.glyph(ch, px);
            if g.w > 0.0 && g.h > 0.0 {
                let gx = pen + g.xmin;
                let gy = baseline - g.h - g.ymin;
                self.insts.push(Inst {
                    a: [gx / sc, gy / sc, g.w / sc, g.h / sc],
                    color,
                    border: color,
                    p: [0.0, 0.0, KIND_GLYPH, 0.0],
                    uv: g.uv,
                });
            }
            pen += g.advance;
        }
        pen / sc - x
    }

    /// Text clipped to `max_w`, with an ellipsis if it doesn't fit.
    pub fn text_fit(&mut self, x: f32, y: f32, size: f32, color: Color, s: &str, max_w: f32) {
        if self.text_width(s, size) <= max_w {
            self.text(x, y, size, color, s);
            return;
        }
        let mut t: String = s.to_string();
        while !t.is_empty() && self.text_width(&format!("{t}…"), size) > max_w {
            t.pop();
        }
        self.text(x, y, size, color, &format!("{t}…"));
    }

    pub fn text_centered(&mut self, cx: f32, y: f32, size: f32, color: Color, s: &str) {
        let w = self.text_width(s, size);
        self.text(cx - w / 2.0, y, size, color, s);
    }
}

/// GPU state independent of where we draw (window or offscreen).
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    atlas: wgpu::Texture,
    instances: wgpu::Buffer,
    capacity: usize,
}

impl Gpu {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyph atlas"),
            size: wgpu::Extent3d {
                width: ATLAS,
                height: ATLAS,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_view = atlas.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui"),
            bind_group_layouts: &[Some(&bgl)],
            ..Default::default()
        });
        const ATTRS: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Inst>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &ATTRS,
                })],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let capacity = 16 * 1024;
        let instances = Self::make_instances(&device, capacity);
        Self {
            device,
            queue,
            pipeline,
            globals,
            bind_group,
            atlas,
            instances,
            capacity,
        }
    }

    fn make_instances(device: &wgpu::Device, n: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: (n * std::mem::size_of::<Inst>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Draw everything recorded in `painter` into `view` and clear it.
    pub fn draw(
        &mut self,
        painter: &mut Painter,
        view: &wgpu::TextureView,
        size_px: (u32, u32),
        clear: Color,
    ) -> wgpu::CommandEncoder {
        if painter.text.dirty {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &painter.text.atlas,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ATLAS),
                    rows_per_image: Some(ATLAS),
                },
                wgpu::Extent3d {
                    width: ATLAS,
                    height: ATLAS,
                    depth_or_array_layers: 1,
                },
            );
            painter.text.dirty = false;
        }
        let s = painter.scale;
        let globals = [size_px.0 as f32 / s, size_px.1 as f32 / s, s, 0.0];
        self.queue
            .write_buffer(&self.globals, 0, bytemuck::cast_slice(&globals));
        if painter.insts.len() > self.capacity {
            self.capacity = painter.insts.len().next_power_of_two();
            self.instances = Self::make_instances(&self.device, self.capacity);
        }
        self.queue
            .write_buffer(&self.instances, 0, bytemuck::cast_slice(&painter.insts));

        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear[0] as f64,
                            g: clear[1] as f64,
                            b: clear[2] as f64,
                            a: clear[3] as f64,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, self.instances.slice(..));
            pass.draw(0..6, 0..painter.insts.len() as u32);
        }
        painter.insts.clear();
        enc
    }
}

/// Rendering into a window.
pub struct WindowGfx {
    pub gpu: Gpu,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

impl WindowGfx {
    pub fn new(window: Arc<winit::window::Window>) -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .context("no GPU adapter")?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))?;
        let caps = surface.get_capabilities(&adapter);
        // A non-sRGB target: colours are specified and blended as-is.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space: Default::default(),
        };
        surface.configure(&device, &config);
        Ok(Self {
            gpu: Gpu::new(device, queue, format),
            surface,
            config,
        })
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        self.config.width = w.max(1);
        self.config.height = h.max(1);
        self.surface.configure(&self.gpu.device, &self.config);
    }

    pub fn present(&mut self, painter: &mut Painter, clear: Color) {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.gpu.device, &self.config);
                painter.insts.clear();
                return;
            }
            _ => {
                painter.insts.clear();
                return;
            }
        };
        let view = frame.texture.create_view(&Default::default());
        let enc = self.gpu.draw(
            painter,
            &view,
            (self.config.width, self.config.height),
            clear,
        );
        self.gpu.queue.submit([enc.finish()]);
        self.gpu.queue.present(frame);
    }
}

/// Render one frame offscreen and return tightly packed RGBA8 pixels.
pub fn render_offscreen(
    painter: &mut Painter,
    w: u32,
    h: u32,
    clear: Color,
) -> Result<Vec<u8>> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
        .context("no GPU adapter")?;
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))?;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut gpu = Gpu::new(device, queue, format);
    let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    let mut enc = gpu.draw(painter, &view, (w, h), clear);
    let row = (w * 4).div_ceil(256) * 256;
    let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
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
    gpu.queue.submit([enc.finish()]);
    let slice = buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
    rx.recv()??;
    let data = slice.get_mapped_range()?;
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let start = (y * row) as usize;
        out.extend_from_slice(&data[start..start + (w * 4) as usize]);
    }
    Ok(out)
}
