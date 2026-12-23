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
    Align, Cable, CableKind, Face, Icon, Lane, Offscreen, Paint, Painter, Path, Radii, Renderer, Stroke,
    TextStyle, TextureId, TextureKind, cubic, jack, layer,
};
pub mod shell;
pub mod ui;
pub mod widgets;

pub use shell::{App, Headless, View, WindowOptions, run_window};
pub use ui::{
    Command, Cursor, Edit, Event, Id, Key, KeyEvent, Mods, MouseButton, Placement, Response, Sense,
    Shortcut, Spring, Tip, Toast, ToastKind, Ui, Waker,
};

/// Compiles the examples of the guide.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
