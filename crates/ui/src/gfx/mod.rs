//! The renderer: record shapes with a [`Painter`], draw them with a
//! [`Renderer`].

pub mod cable;
pub mod icons;
pub mod paint;
pub mod painter;
pub mod renderer;
pub mod text;

pub use cable::{Cable, CableKind, Lane, jack};
pub use icons::Icon;
pub use paint::{Align, Paint, Path, Radii, Stroke, cubic};
pub use painter::{Painter, TextureId, TextureKind, layer};
pub use renderer::{Offscreen, Renderer, write_png};
pub use text::{Face, TextStyle};
