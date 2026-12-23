//! Design tokens: colours, hues, type styles, sizes. See `docs/DESIGN.md`.

use crate::color::{Color, oklch, rgb};
use crate::gfx::text::{Face, TextStyle};

/// The stage.
pub const FILM: Color = rgb(0x070A0F);
/// Panels and faceplates, often translucent.
pub const PLATE: Color = rgb(0x0E131B);
/// Raised or hovered surfaces.
pub const PLATE_HI: Color = rgb(0x161D28);
/// Hairlines.
pub const EDGE: Color = rgb(0x263142);
/// Primary text and structure.
pub const BONE: Color = rgb(0xE3ECF2);
/// Secondary text.
pub const BONE_DIM: Color = rgb(0x8FA0B2);
/// Ticks, disabled things. Too dark for text that must be read.
pub const BONE_FAINT: Color = rgb(0x4C5A6B);
/// The contrast dye: selection, record, focus. The one accent.
pub const DYE: Color = rgb(0xFF5A3C);
pub const OK: Color = rgb(0x57D9A3);
pub const WARN: Color = rgb(0xFFC24B);
pub const HOT: Color = rgb(0xFF3B5C);

/// Corner radii.
pub const R_CONTROL: f32 = 3.0;
pub const R_PLATE: f32 = 8.0;
pub const R_BIG: f32 = 14.0;

/// Standard control heights.
pub const H_SMALL: f32 = 22.0;
pub const H_CONTROL: f32 = 28.0;
pub const H_LARGE: f32 = 36.0;

/// The type scale.
pub const T_TINY: f32 = 10.0;
pub const T_SMALL: f32 = 11.5;
pub const T_BODY: f32 = 13.0;
pub const T_TITLE: f32 = 16.0;
pub const T_LARGE: f32 = 22.0;
pub const T_HUGE: f32 = 34.0;

/// The colours of one track or device, all of the same hue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hue {
    /// The hue itself, in turns.
    pub h: f32,
    /// The signal colour: arcs, cables, clip outlines, text on dark.
    pub base: Color,
    /// Unlit parts, clip edges, inactive arcs.
    pub dim: Color,
    /// The core of something glowing.
    pub bright: Color,
    /// A very dark tint for fills under `base` content; also the text
    /// colour on a `base` fill.
    pub ink: Color,
}

/// The [`Hue`] for `h` in turns (0..1, wraps).
pub fn hue(h: f32) -> Hue {
    let h = h.rem_euclid(1.0);
    Hue {
        h,
        base: oklch(0.80, 0.13, h),
        dim: oklch(0.50, 0.085, h),
        bright: oklch(0.94, 0.055, h),
        ink: oklch(0.235, 0.04, h),
    }
}

/// Bone-white "hue" for things that belong to no track.
pub const NEUTRAL: Hue = Hue {
    h: 0.0,
    base: rgb(0xC9D6E0),
    dim: rgb(0x5F7082),
    bright: rgb(0xF6FAFC),
    ink: rgb(0x18202B),
};

/// [`DYE`] as a [`Hue`]: record, arm, and other uses of the accent.
pub const DYE_HUE: Hue = Hue {
    h: 0.09,
    base: DYE,
    dim: rgb(0x8E3A2C),
    bright: rgb(0xFFC4B5),
    ink: rgb(0x2B0B06),
};

/// Twelve default track hues of equal visual weight. Neighbours in the list
/// are far apart on the wheel, and the arc around [`DYE`] is left free.
pub const TRACK_HUES: [f32; 12] = [
    0.555, // ice
    0.235, // amber
    0.855, // orchid
    0.425, // jade
    0.975, // rose
    0.655, // azure
    0.295, // citron
    0.755, // iris
    0.490, // lagoon
    0.180, // apricot
    0.360, // leaf
    0.915, // fuchsia
];
pub const TRACK_HUE_NAMES: [&str; 12] = [
    "Ice",
    "Amber",
    "Orchid",
    "Jade",
    "Rose",
    "Azure",
    "Citron",
    "Iris",
    "Lagoon",
    "Apricot",
    "Leaf",
    "Fuchsia",
];

/// Default hue of the `i`-th track.
pub fn track_hue(i: usize) -> Hue {
    hue(TRACK_HUES[i % TRACK_HUES.len()])
}

const fn style(face: Face, size: f32, color: Color, tracking: f32, caps: bool) -> TextStyle {
    TextStyle {
        face,
        size,
        color,
        tracking,
        caps,
    }
}

/// Running text, 13.
pub const fn body() -> TextStyle {
    style(Face::Regular, T_BODY, BONE, 0.0, false)
}
/// Names of things, 13 medium.
pub const fn strong() -> TextStyle {
    style(Face::Medium, T_BODY, BONE, 0.0, false)
}
/// Secondary text, 11.5.
pub const fn small() -> TextStyle {
    style(Face::Medium, T_SMALL, BONE_DIM, 0.002, false)
}
/// Headings, 16 demi.
pub const fn title() -> TextStyle {
    style(Face::Demi, T_TITLE, BONE, -0.005, false)
}
/// Big headings, 22.
pub const fn large() -> TextStyle {
    style(Face::Demi, T_LARGE, BONE, -0.01, false)
}
/// The biggest, 34.
pub const fn huge() -> TextStyle {
    style(Face::Medium, T_HUGE, BONE, -0.02, false)
}
/// Engraved plate lettering: small tracked DIN capitals.
pub const fn engraved() -> TextStyle {
    style(Face::Din, T_TINY, BONE_DIM, 0.09, true)
}
/// Numbers in DIN.
pub const fn number() -> TextStyle {
    style(Face::Din, T_SMALL, BONE, 0.015, false)
}
/// Code-like values.
pub const fn mono() -> TextStyle {
    style(Face::Mono, T_TINY + 0.5, BONE_DIM, 0.0, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_text_colours() {
        for bg in [FILM, PLATE, PLATE_HI] {
            assert!(BONE.contrast(bg) > 7.0);
            assert!(BONE_DIM.contrast(bg) > 4.5);
            assert!(DYE.contrast(bg) > 4.5);
            for i in 0..12 {
                assert!(track_hue(i).base.contrast(bg) > 4.5);
            }
        }
        for i in 0..12 {
            let h = track_hue(i);
            assert!(h.base.contrast(h.ink) > 4.5, "hue {i}");
        }
    }
}
