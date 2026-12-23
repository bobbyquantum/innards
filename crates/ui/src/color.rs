//! Colour. Values are sRGB-encoded and blended as such (like browsers and
//! design tools do); light added by glow is summed in linear light.

/// An sRGB colour with straight (not premultiplied) alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// Opaque colour from `0xRRGGBB`.
pub const fn rgb(hex: u32) -> Color {
    Color {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

impl Color {
    pub const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    pub const WHITE: Self = rgb(0xffffff);
    pub const BLACK: Self = rgb(0);

    /// The same colour with its alpha multiplied by `k`.
    pub const fn alpha(self, k: f32) -> Self {
        Self {
            a: self.a * k,
            ..self
        }
    }
    /// Blend towards `o`, alpha included.
    pub fn mix(self, o: Self, t: f32) -> Self {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Self {
            r: l(self.r, o.r),
            g: l(self.g, o.g),
            b: l(self.b, o.b),
            a: l(self.a, o.a),
        }
    }
    /// The opaque result of painting this colour over an opaque `below`.
    pub fn over(self, below: Self) -> Self {
        let a = self.a;
        Self {
            a: 1.0,
            ..below.mix(Self { a: 1.0, ..self }, a)
        }
    }
    /// WCAG relative luminance (ignores alpha).
    pub fn luminance(self) -> f32 {
        0.2126 * to_linear(self.r) + 0.7152 * to_linear(self.g) + 0.0722 * to_linear(self.b)
    }
    /// WCAG contrast ratio, 1..21.
    pub fn contrast(self, o: Self) -> f32 {
        let (a, b) = (self.luminance() + 0.05, o.luminance() + 0.05);
        a.max(b) / a.min(b)
    }
}

pub(crate) fn to_linear(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn oklch_linear(l: f32, c: f32, turns: f32) -> [f32; 3] {
    let (s, co) = (turns * std::f32::consts::TAU).sin_cos();
    let (a, b) = (c * co, c * s);
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
        -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
    ]
}

/// A colour from OKLCH: lightness 0..1, chroma 0..~0.3, hue in turns 0..1.
/// Out-of-gamut colours lose chroma, never lightness or hue.
pub fn oklch(l: f32, c: f32, hue: f32) -> Color {
    let ok = |v: &[f32; 3]| v.iter().all(|x| (-0.001..=1.001).contains(x));
    let mut lin = oklch_linear(l, c, hue);
    if !ok(&lin) {
        let (mut lo, mut hi) = (0.0, c);
        for _ in 0..12 {
            let mid = (lo + hi) * 0.5;
            if ok(&oklch_linear(l, mid, hue)) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lin = oklch_linear(l, lo, hue);
    }
    let [r, g, b] = lin.map(|v| to_srgb(v.clamp(0.0, 1.0)));
    Color { r, g, b, a: 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklch_grey_and_gamut() {
        let g = oklch(0.8, 0.0, 0.3);
        assert!((g.r - g.g).abs() < 1e-3 && (g.g - g.b).abs() < 1e-3);
        for i in 0..64 {
            let c = oklch(0.8, 0.3, i as f32 / 64.0);
            for v in [c.r, c.g, c.b] {
                assert!((0.0..=1.0).contains(&v));
            }
        }
    }
}
