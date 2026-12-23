//! Patch cables that carry a visible signal.

use std::f32::consts::TAU;

use crate::color::Color;
use crate::geom::{Rect, Vec2, smoothstep};
use crate::gfx::paint::{Stroke, cubic, cubic_steps};
use crate::gfx::painter::Painter;
use crate::theme::{self, Hue};

/// What a cable carries; told apart by form, not colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CableKind {
    /// One strand.
    #[default]
    Mono,
    /// Three braided strands.
    Poly,
    /// Thin dots: a value that doesn't change.
    Constant,
    /// Barely there: connected but unused.
    Unused,
}

/// A cable between two points, leaving horizontally to the right of `from`
/// and arriving from the left at `to`.
///
/// ```no_run
/// # use innards_ui::{Cable, Painter, theme, vec2};
/// # fn demo(p: &mut Painter, recent: &[f32]) {
/// Cable::new(vec2(100.0, 80.0), vec2(300.0, 160.0), theme::hue(0.55))
///     .signal(recent) // newest sample last; it travels along the cable
///     .draw(p);
/// # }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Cable<'a> {
    pub from: Vec2,
    pub to: Vec2,
    pub hue: Hue,
    pub kind: CableKind,
    /// Recent samples, about ±1, newest last. The newest is at `from`.
    pub signal: &'a [f32],
    /// The length in pixels that all of `signal` takes up, so that it looks
    /// and moves the same on short and long cables. Longer ones stretch it.
    pub reach: f32,
    /// Sideways movement in pixels for a sample of 1.
    pub swing: f32,
    pub width: f32,
    /// Hovered or selected: drawn stronger.
    pub lit: bool,
}

impl<'a> Cable<'a> {
    pub fn new(from: Vec2, to: Vec2, hue: Hue) -> Self {
        Self {
            from,
            to,
            hue,
            kind: CableKind::Mono,
            signal: &[],
            reach: 480.0,
            swing: 5.0,
            width: 1.5,
            lit: false,
        }
    }
    pub fn kind(self, kind: CableKind) -> Self {
        Self { kind, ..self }
    }
    pub fn signal(self, signal: &'a [f32]) -> Self {
        Self { signal, ..self }
    }
    pub fn reach(self, reach: f32) -> Self {
        Self { reach, ..self }
    }
    pub fn swing(self, swing: f32) -> Self {
        Self { swing, ..self }
    }
    pub fn width(self, width: f32) -> Self {
        Self { width, ..self }
    }
    pub fn lit(self, lit: bool) -> Self {
        Self { lit, ..self }
    }

    fn controls(&self) -> (Vec2, Vec2) {
        let d = self.to - self.from;
        // Backward cables need room to turn around.
        let reach = if d.x >= 0.0 {
            (d.x * 0.5 + d.y.abs() * 0.12).max(24.0)
        } else {
            (d.x.abs() * 0.55 + d.y.abs() * 0.2).clamp(40.0, 220.0)
        };
        let out = Vec2 { x: reach, y: 0.0 };
        (self.from + out, self.to - out)
    }

    /// The point at `t` in 0..1 along the resting curve.
    pub fn point(&self, t: f32) -> Vec2 {
        let (c1, c2) = self.controls();
        cubic(self.from, c1, c2, self.to, t)
    }

    /// Distance from `p` to the resting curve, for hit testing.
    pub fn distance(&self, p: Vec2) -> f32 {
        let mut best = f32::MAX;
        let mut a = self.from;
        for i in 1..=32 {
            let b = self.point(i as f32 / 32.0);
            let e = b - a;
            let t = ((p - a).dot(e) / e.dot(e).max(1e-9)).clamp(0.0, 1.0);
            best = best.min(p.distance(a + e * t));
            a = b;
        }
        best
    }

    fn bounds(&self) -> Rect {
        let (c1, c2) = self.controls();
        Rect::from_points(self.from, self.to)
            .union(Rect::from_points(c1, c2))
            .inset(-(self.swing + self.width + 4.0))
    }

    /// The signal `t` of the way along a cable of this length, by linear
    /// interpolation.
    fn sample(&self, t: f32, length: f32) -> f32 {
        let n = self.signal.len();
        let shown = (length / self.reach).min(1.0);
        let x = (1.0 - t * shown) * (n - 1) as f32;
        let i = (x as usize).min(n.saturating_sub(2));
        let (a, b) = (self.signal[i], self.signal[(i + 1).min(n - 1)]);
        let v = a + (b - a) * (x - i as f32);
        if v.is_finite() {
            v.clamp(-1.5, 1.5)
        } else {
            0.0
        }
    }

    pub fn draw(&self, p: &mut Painter) {
        if !p.clip_bounds().intersects(self.bounds()) {
            return;
        }
        match self.kind {
            CableKind::Unused => {
                let (c1, c2) = self.controls();
                let c = self.hue.dim.alpha(if self.lit { 0.8 } else { 0.35 });
                p.bezier(self.from, c1, c2, self.to, (self.width * 0.6, c));
            }
            CableKind::Constant => {
                let (c1, c2) = self.controls();
                let c = self.hue.base.alpha(if self.lit { 1.0 } else { 0.6 });
                let s = Stroke::new(self.width * 0.9, c).dotted(self.width * 3.4);
                p.bezier(self.from, c1, c2, self.to, s);
            }
            CableKind::Mono => self.strand(p, 0.0, 0.0, 1.0),
            CableKind::Poly => {
                for i in 0..3 {
                    self.strand(p, 1.0, i as f32 / 3.0 * TAU, 0.72);
                }
            }
        }
    }

    /// One strand: the resting curve displaced by braid and signal, its
    /// brightness following the signal's strength.
    fn strand(&self, p: &mut Painter, braid: f32, phase: f32, width: f32) {
        let (c1, c2) = self.controls();
        let k = p.to_window().scale * p.scale();
        let length = self.from.distance(self.to).max(1.0);
        let live = self.signal.len() > 1;
        let smooth = cubic_steps(self.from, c1, c2, self.to, k);
        // A moving or braided strand needs a point every few pixels.
        let fine = (length * k / 3.5) as usize;
        let n = if live || braid > 0.0 {
            fine.max(smooth)
        } else {
            smooth
        };
        let n = n.clamp(2, 400);
        let turns = (length / 26.0).max(1.0).round();
        let mut points = Vec::with_capacity(n + 1);
        let mut colors = Vec::with_capacity(n + 1);
        let mut peak = 0.0f32;
        let rest = if self.lit { 0.95 } else { 0.62 };
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let at = cubic(self.from, c1, c2, self.to, t);
            let next = cubic(self.from, c1, c2, self.to, t + 0.01);
            let normal = (next - at).normalized().perp();
            // Held still where it is plugged in.
            let free = smoothstep(0.0, 0.12, t) * smoothstep(1.0, 0.88, t);
            let twist = t * turns * TAU + phase;
            let mut offset = braid * twist.sin() * 2.6 * self.width / 1.5;
            let depth = if braid > 0.0 {
                0.72 + 0.28 * twist.cos()
            } else {
                1.0
            };
            let mut color = self.hue.base.alpha(rest * depth);
            if live {
                let s = self.sample(t, length);
                offset += s * self.swing;
                let level = s.abs().sqrt().min(1.0);
                peak = peak.max(level);
                let hot = self.hue.base.mix(self.hue.bright, level);
                color = Color {
                    a: (rest * 0.55 + level) * depth,
                    ..hot
                };
            }
            points.push(at + normal * (offset * free));
            colors.push(color);
        }
        let w = self.width * width * if self.lit { 1.25 } else { 1.0 };
        let glow = if self.lit { 0.55 } else { 0.35 } + peak * 0.75;
        p.with_glow(glow, |p| p.polyline_colored(&points, &colors, w));
    }
}

/// A socket that cables plug into. `level` (0..1) is how strongly it is lit
/// by what runs through it.
pub fn jack(p: &mut Painter, c: Vec2, r: f32, hue: Hue, plugged: bool, level: f32) {
    let rim = if plugged { hue.base } else { theme::BONE_DIM };
    p.disc(c, r, theme::FILM, (r * 0.28).max(1.0), rim);
    if plugged {
        let core = hue.base.mix(hue.bright, level);
        p.with_glow(0.4 + level, |p| p.circle(c, r * 0.42, core));
    }
}
