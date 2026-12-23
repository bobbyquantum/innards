//! Renderer, theme and widgets of innards.
//!
//! See `README.md` in this crate for the guide.

pub mod color;
pub mod geom;
pub mod gfx;
pub mod theme;

pub use color::{Color, oklch, rgb};
pub use geom::{Flow, Rect, Transform, Vec2, ease_out_expo, lerp, rect, smoothstep, vec2};
pub use gfx::{
    Align, Cable, CableKind, Face, Icon, Offscreen, Paint, Painter, Path, Radii, Renderer, Stroke,
    TextStyle, TextureId, TextureKind, layer,
};
