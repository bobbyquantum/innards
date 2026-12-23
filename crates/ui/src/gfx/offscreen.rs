//! Pictures and measurements for which somebody waits: not in a browser.

use anyhow::{Context, Result};

use super::{Renderer, open_device, texture};
use crate::gfx::painter::Painter;

impl Renderer {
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
        let (_, device, queue) = pollster::block_on(open_device(&instance, None))?;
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
