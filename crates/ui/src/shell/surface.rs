//! Where the picture is shown: a window, or a canvas in a page.

use anyhow::{Context, Result};

use crate::gfx::Renderer;
use crate::gfx::renderer::{best_adapter, open_device};
use crate::shell::Driver;

/// What became of a frame.
#[derive(Clone, Copy, PartialEq)]
pub enum Shown {
    Yes,
    /// There was nothing to draw on; there may be in a moment.
    Again,
    /// Nobody can see the window: it is covered, or put away.
    Hidden,
}

/// `T` is the window; it can be asked for another surface if one is lost.
pub struct Surface<T> {
    window: T,
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
}

impl<T: Into<wgpu::SurfaceTarget<'static>> + Clone> Surface<T> {
    /// `size` is in physical pixels. `backends` may be used to draw.
    pub async fn open(window: T, size: (u32, u32), backends: wgpu::Backends) -> Result<Self> {
        let mut with = wgpu::InstanceDescriptor::new_without_display_handle();
        with.backends = backends;
        let instance = wgpu::Instance::new(with);
        let surface = instance.create_surface(window.clone())?;
        let first = match best_adapter(&instance, Some(&surface)).await {
            Ok(a) => Self::set_up(&a, &surface, size).await,
            Err(e) => Err(e),
        };
        // Some say they can and then refuse. Another one may do it.
        #[cfg(not(target_family = "wasm"))]
        let first = match first {
            Err(why) => {
                let mut found = Err(why);
                for a in crate::gfx::renderer::all_adapters(&instance, &surface).await {
                    if let Ok(done) = Self::set_up(&a, &surface, size).await {
                        found = Ok(done);
                        break;
                    }
                }
                found
            }
            done => done,
        };
        let (config, renderer) = first?;
        Ok(Self { window, instance, surface, config, renderer })
    }

    async fn set_up(adapter: &wgpu::Adapter, surface: &wgpu::Surface<'static>, size: (u32, u32)) -> Result<(wgpu::SurfaceConfiguration, Renderer)> {
        let (device, queue) = open_device(adapter).await?;
        let caps = surface.get_capabilities(adapter);
        // Colours are already encoded: the target must not encode again.
        let plain = caps.formats.iter().copied().find(|f| !f.is_srgb());
        let format = plain.or(caps.formats.first().copied()).context("no colours to show")?;
        // Tag the content as sRGB where possible, so that wide displays
        // don't oversaturate it.
        let srgb = wgpu::SurfaceColorSpaces::SRGB;
        let color_space = if caps.color_spaces(format).contains(srgb) {
            wgpu::SurfaceColorSpace::Srgb
        } else {
            wgpu::SurfaceColorSpace::Auto
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.0.max(1),
            height: size.1.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space,
        };
        // Without this a refusal would end the program.
        #[cfg(not(target_family = "wasm"))]
        let trouble = device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(&device, &config);
        #[cfg(not(target_family = "wasm"))]
        if let Some(e) = trouble.pop().await {
            return Err(anyhow::Error::msg(e.to_string()).context(format!("{} doesn't reach the window", adapter.get_info().name)));
        }
        Ok((config, Renderer::new(device, queue, format)))
    }

    /// Tells when the graphics are gone for good, which a browser does after
    /// trouble with a driver.
    #[cfg(target_family = "wasm")]
    pub fn on_lost(&self, tell: impl Fn() + Send + 'static) {
        self.renderer.device.set_device_lost_callback(move |_, _| tell());
    }

    /// Tells when what was drawn last is painted.
    #[cfg(target_family = "wasm")]
    pub fn on_painted(&self, tell: impl FnOnce() + Send + 'static) {
        self.renderer.queue.on_submitted_work_done(tell);
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        (self.config.width, self.config.height) = (w.max(1), h.max(1));
        self.surface.configure(&self.renderer.device, &self.config);
    }

    /// Calls `soon` just before the frame is shown.
    pub(crate) fn present(&mut self, driver: &mut Driver, soon: impl FnOnce()) -> Shown {
        use wgpu::CurrentSurfaceTexture as T;
        let frame = match self.surface.get_current_texture() {
            T::Success(f) | T::Suboptimal(f) => f,
            T::Outdated => {
                self.surface.configure(&self.renderer.device, &self.config);
                return Shown::Again;
            }
            // Setting it up again is not enough then.
            T::Lost => {
                if let Ok(s) = self.instance.create_surface(self.window.clone()) {
                    self.surface = s;
                    self.surface.configure(&self.renderer.device, &self.config);
                }
                return Shown::Again;
            }
            T::Occluded => return Shown::Hidden,
            _ => return Shown::Again,
        };
        let view = frame.texture.create_view(&Default::default());
        let size = (self.config.width, self.config.height);
        self.renderer.render(&mut driver.ui.p, &view, size);
        soon();
        self.renderer.queue.present(frame);
        Shown::Yes
    }
}
