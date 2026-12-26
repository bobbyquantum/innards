//! The same typefaces in a browser. It doesn't hand out font files, and ours
//! may not be passed on; but it draws text with whatever is installed, so
//! the page is asked for pictures of the characters (see `page.js`).

use std::cell::RefCell;
use std::collections::HashMap;

use innards_host::web;

use super::{Bitmap, FACES};

/// A CSS font without its size, as weight and families.
pub type Source = (&'static str, &'static str);

const AVENIR: &str = "'Avenir Next', Avenir, 'Segoe UI', 'Noto Sans', 'Helvetica Neue', Arial, sans-serif";

pub const SOURCES: [&[Source]; FACES] = [
    &[("400", AVENIR)],
    &[("500", AVENIR)],
    &[("600", AVENIR)],
    &[("700", "'DIN Alternate', Bahnschrift, 'Barlow Semi Condensed', 'Segoe UI', 'Noto Sans', 'Helvetica Neue', Arial, sans-serif")],
    &[("400", "Menlo, Consolas, 'DejaVu Sans Mono', monospace")],
];

/// The browser finds missing characters by itself.
pub const FALLBACKS: &[Source] = &[];

/// A character that only the graphics may see.
pub type Picture = web_sys::ImageBitmap;

/// Put it into a texture.
pub fn place(queue: &wgpu::Queue, texture: &wgpu::Texture, picture: Picture, at: [u32; 2]) {
    let size = wgpu::Extent3d { width: picture.width(), height: picture.height(), depth_or_array_layers: 1 };
    let from = wgpu::CopyExternalImageSourceInfo {
        source: wgpu::ExternalImageSource::ImageBitmap(picture),
        origin: wgpu::Origin2d::ZERO,
        flip_y: false,
    };
    let to = wgpu::CopyExternalImageDestInfo {
        texture,
        mip_level: 0,
        origin: wgpu::Origin3d { x: at[0], y: at[1], z: 0 },
        aspect: wgpu::TextureAspect::All,
        color_space: wgpu::PredefinedColorSpace::Srgb,
        premultiplied_alpha: false,
    };
    queue.copy_external_image_to_texture(&from, to, size);
}

pub struct Typeface {
    font: Source,
    kerns: RefCell<HashMap<(char, char), f32>>,
}

impl Typeface {
    pub fn load(font: Source) -> Option<Self> {
        Some(Self { font, kerns: RefCell::default() })
    }

    pub fn has(&self, _: char) -> bool {
        true
    }

    fn width(&self, text: &str) -> f32 {
        web::text_width(self.font.0, self.font.1, text)
    }

    /// In em, like all lengths here.
    pub fn advance(&self, ch: char) -> f32 {
        self.width(ch.encode_utf8(&mut [0; 4]))
    }

    pub fn kern(&self, a: char, b: char) -> Option<f32> {
        let new = || self.width(&String::from_iter([a, b])) - self.advance(a) - self.advance(b);
        Some(*self.kerns.borrow_mut().entry((a, b)).or_insert_with(new))
    }

    pub fn cap_height(&self) -> f32 {
        web::cap_height(self.font.0, self.font.1)
    }

    /// A character `px` pixels large, moved to the right by a part of one.
    pub fn draw(&self, ch: char, px: f32, shift: f32) -> Bitmap {
        let g = web::draw_text(self.font.0, self.font.1, ch.encode_utf8(&mut [0; 4]), px, shift);
        Bitmap { w: g.w, h: g.h, left: g.left, top: g.top, data: g.data, picture: g.picture }
    }
}
