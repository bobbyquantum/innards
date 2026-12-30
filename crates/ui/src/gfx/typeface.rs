//! Typefaces of the operating system, read from its files.

use fontdue::{Font, FontSettings};

use super::{Bitmap, FACES};

pub type Source = (&'static str, u32);

const SUPPLEMENTAL_DIN: &str = "/System/Library/Fonts/Supplemental/DIN Alternate Bold.ttf";
const AVENIR: &str = "/System/Library/Fonts/Avenir Next.ttc";
const HELVETICA: &str = "/System/Library/Fonts/HelveticaNeue.ttc";
const DEJAVU: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf";
const DEJAVU_BOLD: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf";
const DEJAVU_MONO: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf";

/// Wine has none of the good ones of Windows, but it shows us those of the
/// Linux around it as drive Z. What comes last here, both have.
macro_rules! windows {
    ($file:literal) => {
        (concat!("C:\\Windows\\Fonts\\", $file), 0)
    };
}
macro_rules! wine {
    ($file:literal) => {
        (concat!("Z:\\usr\\share\\fonts\\", $file), 0)
    };
}

/// There is none: these characters are always `data`.
pub type Picture = std::convert::Infallible;

pub fn place(_: &wgpu::Queue, _: &wgpu::Texture, picture: Picture, _: [u32; 2]) {
    match picture {}
}

/// Candidates for each [`super::Face`], best first.
pub const SOURCES: [&[Source]; FACES] = [
    &[
        (AVENIR, 7),
        (HELVETICA, 0),
        (DEJAVU, 0),
        windows!("segoeui.ttf"),
        wine!("noto\\NotoSans-Regular.ttf"),
        wine!("TTF\\DejaVuSans.ttf"),
        wine!("truetype\\dejavu\\DejaVuSans.ttf"),
        windows!("arial.ttf"),
    ],
    &[
        (AVENIR, 5),
        (HELVETICA, 10),
        (DEJAVU, 0),
        windows!("segoeui.ttf"),
        wine!("noto\\NotoSans-Medium.ttf"),
        wine!("TTF\\DejaVuSans.ttf"),
        wine!("truetype\\dejavu\\DejaVuSans.ttf"),
        windows!("arial.ttf"),
    ],
    &[
        (AVENIR, 2),
        (HELVETICA, 1),
        (DEJAVU_BOLD, 0),
        windows!("seguisb.ttf"),
        wine!("noto\\NotoSans-Bold.ttf"),
        wine!("TTF\\DejaVuSans-Bold.ttf"),
        wine!("truetype\\dejavu\\DejaVuSans-Bold.ttf"),
        windows!("arialbd.ttf"),
    ],
    &[
        (SUPPLEMENTAL_DIN, 0),
        (HELVETICA, 1),
        (DEJAVU_BOLD, 0),
        windows!("bahnschrift.ttf"),
        wine!("noto\\NotoSans-Bold.ttf"),
        wine!("TTF\\DejaVuSans-Bold.ttf"),
        wine!("truetype\\dejavu\\DejaVuSans-Bold.ttf"),
        windows!("arialbd.ttf"),
    ],
    &[
        ("/System/Library/Fonts/Menlo.ttc", 0),
        ("/System/Library/Fonts/Monaco.ttf", 0),
        (DEJAVU_MONO, 0),
        windows!("consola.ttf"),
        wine!("TTF\\DejaVuSansMono.ttf"),
        wine!("truetype\\dejavu\\DejaVuSansMono.ttf"),
        windows!("lucon.ttf"),
        windows!("cour.ttf"),
    ],
];

/// Tried in order for characters that no face has; loaded when first needed.
pub const FALLBACKS: &[Source] = &[
    ("/System/Library/Fonts/LucidaGrande.ttc", 0),
    ("/System/Library/Fonts/Apple Symbols.ttf", 0),
    ("/System/Library/Fonts/Supplemental/Arial Unicode.ttf", 0),
    (DEJAVU, 0),
    windows!("segoeui.ttf"),
    windows!("seguisym.ttf"),
    wine!("TTF\\DejaVuSans.ttf"),
    wine!("truetype\\dejavu\\DejaVuSans.ttf"),
    wine!("noto\\NotoSansSymbols2-Regular.ttf"),
];

/// One of them.
pub struct Typeface(Font);

impl Typeface {
    pub fn load((path, collection_index): Source) -> Option<Self> {
        let data = std::fs::read(path).ok()?;
        let settings = FontSettings {
            collection_index,
            scale: 34.0,
            load_substitutions: false,
        };
        Font::from_bytes(data, settings).ok().map(Self)
    }

    pub fn has(&self, ch: char) -> bool {
        self.0.lookup_glyph_index(ch) != 0
    }

    /// In em, like all lengths here.
    pub fn advance(&self, ch: char) -> f32 {
        self.0.metrics(ch, 1000.0).advance_width / 1000.0
    }

    pub fn kern(&self, a: char, b: char) -> Option<f32> {
        self.0.horizontal_kern(a, b, 1.0)
    }

    pub fn cap_height(&self) -> f32 {
        let m = self.0.metrics('H', 100.0);
        (m.bounds.ymin + m.bounds.height) / 100.0
    }

    /// A character `px` pixels large, moved to the right by a part of one.
    pub fn draw(&self, ch: char, px: f32, shift: f32) -> Bitmap {
        let (m, sub) = self.0.rasterize_subpixel(ch, px);
        resample(&m, &sub, shift)
    }
}

/// Box-filter fontdue's 3× wide coverage to pixels at a sub-pixel phase.
fn resample(m: &fontdue::Metrics, sub: &[u8], shift: f32) -> Bitmap {
    if m.width == 0 || m.height == 0 {
        return Bitmap {
            w: 0,
            h: 0,
            left: 0,
            top: 0,
            data: Vec::new(),
            picture: None,
        };
    }
    let sw = m.width * 3;
    // fontdue puts the outline's left edge at `fract(xmin)` *sub*pixels.
    let sub_left = m.bounds.xmin - m.bounds.xmin.floor();
    let x_min = m.bounds.xmin + shift;
    let left = x_min.floor() as i32;
    let w = ((x_min + m.bounds.width).ceil() as i32 - left).max(1) as usize;
    let mut data = vec![0u8; w * m.height];
    let mut sums = vec![0.0f32; sw + 1];
    for row in 0..m.height {
        let src = &sub[row * sw..(row + 1) * sw];
        for (i, v) in src.iter().enumerate() {
            sums[i + 1] = sums[i] + *v as f32;
        }
        let integral = |x: f32| {
            let x = x.clamp(0.0, sw as f32);
            let i = (x as usize).min(sw - 1);
            sums[i] + (x - i as f32) * (sums[i + 1] - sums[i])
        };
        let at = |col: usize| ((left + col as i32) as f32 - x_min) * 3.0 + sub_left;
        for col in 0..w {
            let v = (integral(at(col + 1)) - integral(at(col))) / 3.0;
            data[row * w + col] = v.round().clamp(0.0, 255.0) as u8;
        }
    }
    Bitmap {
        w,
        h: m.height,
        left,
        top: m.ymin + m.height as i32,
        data,
        picture: None,
    }
}

