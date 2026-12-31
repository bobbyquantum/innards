//! Pictures and measurements for which somebody waits: not in a browser.

use anyhow::{Context, Result};

use super::{Feed, Renderer, backends, best_adapter, open_device, texture};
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
    format: wgpu::TextureFormat,
}

impl Offscreen {
    pub fn new() -> Result<Self> {
        Self::fed_by(None, wgpu::TextureFormat::Rgba8Unorm)
    }

    /// Blue comes first in its pixels, as Windows has it.
    pub fn blue_first() -> Result<Self> {
        Self::fed_by(None, wgpu::TextureFormat::Bgra8Unorm)
    }

    /// `None`: as the device can.
    fn fed_by(feed: Option<Feed>, format: wgpu::TextureFormat) -> Result<Self> {
        let mut with = wgpu::InstanceDescriptor::new_without_display_handle();
        with.backends = backends();
        let instance = wgpu::Instance::new(with);
        let (device, queue) = pollster::block_on(async { open_device(&best_adapter(&instance, None).await?).await })?;
        let feed = feed.unwrap_or(Feed::of(&device));
        Ok(Self {
            renderer: Renderer::fed_by(feed, device, queue, format),
            texture: None,
            format,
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
            self.texture = Some((texture(&self.renderer.device, size, self.format, usage), size));
        }
        if let Some((t, _)) = &self.texture {
            let view = t.create_view(&Default::default());
            self.renderer.render(p, &view, size);
        }
    }

    /// Draw a frame and return its pixels, tightly packed.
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
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        data.chunks(row as usize).for_each(|r| out.extend_from_slice(&r[..(w * 4) as usize]));
        Ok(out)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{Color, rgb};
    use crate::geom::{rect, vec2};
    use crate::gfx::{Align, Path, Stroke, TextureKind};

    const SIZE: (u32, u32) = (640, 480);

    /// Something of every kind, and more of it than there is room for at first.
    fn draw(p: &mut Painter, many: usize) {
        p.begin(vec2(SIZE.0 as f32, SIZE.1 as f32), 1.0);
        p.film(rect(0.0, 0.0, 640.0, 480.0));
        for i in 0..many {
            let (x, y) = ((i % 128) as f32 * 5.0, (i / 128 % 96) as f32 * 5.0);
            p.with_clip(rect(x, y, 4.0, 3.0), 1.0, |p| p.fill(rect(x, y, 5.0, 5.0), 1.0, rgb(0x3080e0).alpha(0.1)));
        }
        let (red, blue) = (rgb(0xff4d33).alpha(0.9), rgb(0x3399ff).alpha(0.7));
        p.plate(rect(20.0, 20.0, 120.0, 60.0), 8.0, red, 1.0, blue);
        p.with_glow(0.8, |p| {
            p.arc(vec2(200.0, 60.0), 30.0, 0.3, 4.0, Stroke::new(5.0, red));
            p.line(vec2(250.0, 20.0), vec2(330.0, 90.0), Stroke::new(1.5, blue));
            let wave: Vec<_> = (0..200).map(|i| [(i as f32 * 0.1).sin() - 0.1, (i as f32 * 0.1).sin() + 0.1]).collect();
            p.wave(rect(20.0, 120.0, 300.0, 80.0), &wave, blue, red);
        });
        let hills: Vec<_> = (0..60).map(|i| vec2(340.0 + i as f32 * 4.0, 150.0 + 30.0 * (i as f32 * 0.3).cos())).collect();
        p.area(&hills, 200.0, red, blue);
        p.polyline(&hills, Stroke::new(2.0, Color::WHITE));
        let mut path = Path::new();
        path.move_to(vec2(400.0, 20.0)).line_to(vec2(470.0, 40.0)).cubic_to(vec2(480.0, 90.0), vec2(420.0, 60.0), vec2(390.0, 100.0)).close();
        p.fill_path(&path, blue);
        let style = crate::theme::body().size(20.0).color(Color::WHITE);
        p.text_in(rect(20.0, 220.0, 300.0, 40.0), Align::Left, "Somebody Asleep Next Door", &style);
        let grey = p.create_texture(16, 16, TextureKind::Value);
        p.update_texture(grey, [0, 0], [16, 16], (0..=255).collect());
        p.heatmap(grey, rect(20.0, 280.0, 160.0, 120.0), rect(0.0, 0.0, 1.0, 1.0), 6.0, [Color::BLACK, blue, red]);
        p.with_layer(5, |p| p.frosted(rect(100.0, 90.0, 260.0, 220.0), 12.0, rgb(0x1a1a33).alpha(0.4), blue));
    }

    #[test]
    fn blue_can_come_first() {
        let picture = |mut o: Offscreen| {
            let mut p = Painter::new().expect("fonts");
            draw(&mut p, 10);
            o.pixels(&mut p, SIZE).expect("a picture")
        };
        let (a, b) = (picture(Offscreen::new().unwrap()), picture(Offscreen::blue_first().unwrap()));
        assert!(a.chunks(4).zip(b.chunks(4)).all(|(a, b)| [a[2], a[1], a[0], a[3]] == b));
    }

    /// WebGL2 gets its lists from textures. That shows nowhere on a computer
    /// that has WebGPU, so somebody has to look.
    #[test]
    fn a_picture_from_textures_is_the_same() {
        for many in [10, 30_000] {
            let picture = |feed| {
                let mut p = Painter::new().expect("fonts");
                let mut o = Offscreen::fed_by(Some(feed), wgpu::TextureFormat::Rgba8Unorm).expect("graphics");
                // The second picture has the lists in their new places.
                draw(&mut p, 10);
                o.draw(&mut p, SIZE);
                draw(&mut p, many);
                o.pixels(&mut p, SIZE).expect("a picture")
            };
            let (a, b) = (picture(Feed::Buffers), picture(Feed::Textures));
            assert!(a.chunks(4).filter(|c| c[0] > 100).count() > 5000, "there is something to see");
            let off = a.iter().zip(&b).filter(|(a, b)| a != b).count();
            assert_eq!(off, 0, "{off} of {} values are different", a.len());
        }
    }
}
