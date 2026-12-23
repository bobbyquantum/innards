//! What to fill with and how to stroke.

use crate::color::Color;
use crate::geom::{Vec2, vec2};

/// The colour of a filled shape. A plain [`Color`] converts into one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    Solid(Color),
    /// From one side to the other at `angle` (radians; 0 = left to right,
    /// π/2 = top to bottom).
    Linear {
        from: Color,
        to: Color,
        angle: f32,
    },
    /// From `from` at `center` (relative, 0..1) to `to` at distance
    /// `radius` (logical pixels).
    Radial {
        from: Color,
        to: Color,
        center: Vec2,
        radius: f32,
    },
}

impl Paint {
    pub const fn vertical(top: Color, bottom: Color) -> Self {
        Self::Linear {
            from: top,
            to: bottom,
            angle: std::f32::consts::FRAC_PI_2,
        }
    }
    pub const fn horizontal(left: Color, right: Color) -> Self {
        Self::Linear {
            from: left,
            to: right,
            angle: 0.0,
        }
    }
    pub const fn radial(center: Color, edge: Color, radius: f32) -> Self {
        Self::Radial {
            from: center,
            to: edge,
            center: vec2(0.5, 0.5),
            radius,
        }
    }
}

impl From<Color> for Paint {
    fn from(c: Color) -> Self {
        Self::Solid(c)
    }
}

/// Corner radii: top left, top right, bottom right, bottom left. A single
/// `f32` converts into four equal ones.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Radii(pub [f32; 4]);

impl From<f32> for Radii {
    fn from(r: f32) -> Self {
        Self([r; 4])
    }
}
impl From<[f32; 4]> for Radii {
    fn from(r: [f32; 4]) -> Self {
        Self(r)
    }
}

impl Radii {
    pub const fn top(r: f32) -> Self {
        Self([r, r, 0.0, 0.0])
    }
    pub const fn bottom(r: f32) -> Self {
        Self([0.0, 0.0, r, r])
    }
    pub const fn left(r: f32) -> Self {
        Self([r, 0.0, 0.0, r])
    }
    pub const fn right(r: f32) -> Self {
        Self([0.0, r, r, 0.0])
    }
}

/// A line style. `(width, color)` converts into a plain one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub color: Color,
    /// Colour at the far end, for a gradient along the line.
    pub to: Option<Color>,
    /// `(on, off, phase)` lengths. `on = 0` gives round dots.
    pub dash: Option<(f32, f32, f32)>,
    /// Square-cut instead of round ends.
    pub butt: bool,
}

impl Stroke {
    pub const fn new(width: f32, color: Color) -> Self {
        Self {
            width,
            color,
            to: None,
            dash: None,
            butt: false,
        }
    }
    /// Fade to another colour along the line.
    pub const fn to(self, c: Color) -> Self {
        Self {
            to: Some(c),
            ..self
        }
    }
    pub const fn dashed(self, on: f32, off: f32) -> Self {
        Self {
            dash: Some((on, off, 0.0)),
            ..self
        }
    }
    /// Round dots `gap` apart (centre to centre).
    pub const fn dotted(self, gap: f32) -> Self {
        Self {
            dash: Some((0.0, gap, 0.0)),
            ..self
        }
    }
    /// Shift the dash pattern, e.g. to make it travel.
    pub fn phase(self, phase: f32) -> Self {
        Self {
            dash: self.dash.map(|(a, b, _)| (a, b, phase)),
            ..self
        }
    }
    pub const fn butt(self) -> Self {
        Self { butt: true, ..self }
    }
}

impl From<(f32, Color)> for Stroke {
    fn from((width, color): (f32, Color)) -> Self {
        Self::new(width, color)
    }
}

/// Horizontal text alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Lines, curves and arcs to stroke or fill.
#[derive(Clone, Debug, Default)]
pub struct Path {
    segs: Vec<Seg>,
}

#[derive(Clone, Copy, Debug)]
enum Seg {
    Move(Vec2),
    Line(Vec2),
    Cubic(Vec2, Vec2, Vec2),
    Arc {
        center: Vec2,
        r: f32,
        a0: f32,
        a1: f32,
    },
    Close,
}

/// A flattened piece of a [`Path`].
#[derive(Clone, Debug, Default)]
pub struct SubPath {
    pub points: Vec<Vec2>,
    pub closed: bool,
}

impl Path {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn move_to(&mut self, p: impl Into<Vec2>) -> &mut Self {
        self.segs.push(Seg::Move(p.into()));
        self
    }
    pub fn line_to(&mut self, p: impl Into<Vec2>) -> &mut Self {
        self.segs.push(Seg::Line(p.into()));
        self
    }
    pub fn cubic_to(
        &mut self,
        c1: impl Into<Vec2>,
        c2: impl Into<Vec2>,
        p: impl Into<Vec2>,
    ) -> &mut Self {
        self.segs.push(Seg::Cubic(c1.into(), c2.into(), p.into()));
        self
    }
    /// Arc around `center` from angle `a0` to `a1` (radians, clockwise on
    /// screen). Connects from the current point if there is one.
    pub fn arc(&mut self, center: impl Into<Vec2>, r: f32, a0: f32, a1: f32) -> &mut Self {
        self.segs.push(Seg::Arc {
            center: center.into(),
            r,
            a0,
            a1,
        });
        self
    }
    pub fn close(&mut self) -> &mut Self {
        self.segs.push(Seg::Close);
        self
    }

    /// Points along the path; `scale` = physical pixels per path unit.
    pub fn flatten(&self, scale: f32) -> Vec<SubPath> {
        let mut out: Vec<SubPath> = Vec::new();
        let mut cur = SubPath::default();
        let mut finish = |cur: &mut SubPath, closed: bool| {
            if cur.points.len() > 1 {
                cur.closed = closed;
                out.push(std::mem::take(cur));
            } else {
                cur.points.clear();
            }
        };
        for s in &self.segs {
            match *s {
                Seg::Move(p) => {
                    finish(&mut cur, false);
                    cur.points.push(p);
                }
                Seg::Line(p) => cur.points.push(p),
                Seg::Cubic(c1, c2, p) => {
                    let a = cur.points.last().copied().unwrap_or(c1);
                    let n = cubic_steps(a, c1, c2, p, scale);
                    cur.points
                        .extend((1..=n).map(|i| cubic(a, c1, c2, p, i as f32 / n as f32)));
                }
                Seg::Arc { center, r, a0, a1 } => {
                    let n = arc_steps(r * scale, a1 - a0);
                    cur.points
                        .extend((0..=n).map(|i| {
                            center + Vec2::polar(a0 + (a1 - a0) * i as f32 / n as f32, r)
                        }));
                }
                Seg::Close => finish(&mut cur, true),
            }
        }
        finish(&mut cur, false);
        out
    }
}

/// The point at `t` of a cubic Bézier.
pub fn cubic(a: Vec2, c1: Vec2, c2: Vec2, b: Vec2, t: f32) -> Vec2 {
    let u = 1.0 - t;
    a * (u * u * u) + c1 * (3.0 * u * u * t) + c2 * (3.0 * u * t * t) + b * (t * t * t)
}

/// Segments needed for a visually smooth cubic.
pub(crate) fn cubic_steps(a: Vec2, c1: Vec2, c2: Vec2, b: Vec2, scale: f32) -> usize {
    // Wang's bound for a flatness of 0.15 physical pixels.
    let d1 = (a - c1 * 2.0 + c2).len();
    let d2 = (c1 - c2 * 2.0 + b).len();
    let dev = d1.max(d2) * 6.0 * scale;
    ((dev / (8.0 * 0.15)).sqrt().ceil() as usize).clamp(2, 160)
}

pub(crate) fn arc_steps(r_px: f32, sweep: f32) -> usize {
    let step = 2.0 * (1.0 - 0.1 / r_px.max(0.3)).clamp(-0.9, 1.0).acos();
    ((sweep.abs() / step.max(0.02)).ceil() as usize).clamp(2, 256)
}
