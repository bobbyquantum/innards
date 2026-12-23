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
    /// Braided strands.
    Poly,
    /// Thin dots: a value that doesn't change.
    Constant,
    /// Barely there: connected but unused.
    Unused,
    /// Dashes: gates and triggers, which are events rather than signals.
    /// `true` while the gate is open: the dashes join.
    Event(bool),
}

/// A street a cable takes: level at height `y` from `x1` to `x2`, so that it
/// passes above or below what is in between. With `x2 < x1` it runs back to
/// the left, in a loop around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lane {
    pub x1: f32,
    pub x2: f32,
    pub y: f32,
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
    pub lane: Option<Lane>,
    /// Beads of light on their way: place along the cable (0..1) and
    /// strength. For events, such as a key being struck.
    pub beads: &'a [(f32, f32)],
    /// Strands of a [`CableKind::Poly`] cable: as many as voices sound.
    pub strands: usize,
    /// How much of it is there yet, from its source: 1 is all.
    pub grown: f32,
}

/// The parts of a resting cable: one curve, or curve, street, curve.
#[derive(Clone, Copy)]
struct Course {
    first: [Vec2; 4],
    /// Where the street ends and the last curve, if there is a street.
    rest: Option<[Vec2; 4]>,
    /// Lengths of the first curve, the street, and everything.
    len: [f32; 3],
}

fn curve_length(c: &[Vec2; 4]) -> f32 {
    let hull = c[0].distance(c[1]) + c[1].distance(c[2]) + c[2].distance(c[3]);
    (hull + c[0].distance(c[3])) * 0.5
}

impl Course {
    fn at(&self, t: f32) -> Vec2 {
        let on = |c: &[Vec2; 4], t: f32| cubic(c[0], c[1], c[2], c[3], t);
        let Some(last) = &self.rest else { return on(&self.first, t) };
        let [a, b, all] = self.len;
        let s = t * all;
        if s < a {
            on(&self.first, s / a)
        } else if s < a + b {
            self.first[3].lerp(last[0], (s - a) / b.max(1e-3))
        } else {
            on(last, ((s - a - b) / (all - a - b).max(1e-3)).min(1.0))
        }
    }
    fn steps(&self, k: f32) -> usize {
        let of = |c: &[Vec2; 4]| cubic_steps(c[0], c[1], c[2], c[3], k);
        match &self.rest {
            None => of(&self.first),
            // Even steps along everything, dense enough for the curves.
            Some(last) => {
                let (a, b) = (self.len[0], self.len[2] - self.len[0] - self.len[1]);
                let fine = (a / of(&self.first) as f32).min(b / of(last) as f32);
                (self.len[2] / fine.max(1.0)).ceil() as usize
            }
        }
    }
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
            lane: None,
            beads: &[],
            strands: 3,
            grown: 1.0,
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

    pub fn lane(self, lane: Option<Lane>) -> Self {
        Self { lane, ..self }
    }
    pub fn beads(self, beads: &'a [(f32, f32)]) -> Self {
        Self { beads, ..self }
    }
    pub fn strands(self, strands: usize) -> Self {
        Self { strands, ..self }
    }
    pub fn grown(self, grown: f32) -> Self {
        Self { grown, ..self }
    }

    fn course(&self) -> Course {
        let Some(l) = self.lane else {
            let (c1, c2) = self.controls();
            let first = [self.from, c1, c2, self.to];
            return Course { first, rest: None, len: [0.0; 3] };
        };
        let (p, q) = (Vec2 { x: l.x1, y: l.y }, Vec2 { x: l.x2, y: l.y });
        let x = |x: f32| Vec2 { x, y: 0.0 };
        let (first, last) = if l.x2 < l.x1 {
            // Out, around and back; and the same at the other end.
            let turn = |dy: f32| (dy.abs() * 0.62).clamp(18.0, 74.0);
            let (r, s) = (turn(l.y - self.from.y), turn(l.y - self.to.y));
            ([self.from, self.from + x(r), p + x(r), p], [q, q - x(s), self.to - x(s), self.to])
        } else {
            let (r, s) = ((l.x1 - self.from.x) * 0.55, (self.to.x - l.x2) * 0.55);
            ([self.from, self.from + x(r), p - x(r), p], [q, q + x(s), self.to - x(s), self.to])
        };
        let (a, b) = (curve_length(&first).max(1e-3), p.distance(q));
        Course { first, rest: Some(last), len: [a, b, a + b + curve_length(&last)] }
    }

    fn length(&self) -> f32 {
        if self.lane.is_some() { self.course().len[2] } else { self.from.distance(self.to) }.max(1.0)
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
        self.course().at(t)
    }

    /// Distance from `p` to the resting curve, for hit testing.
    pub fn distance(&self, p: Vec2) -> f32 {
        let mut best = f32::MAX;
        let mut a = self.from;
        let course = self.course();
        let n = if self.lane.is_some() { 72 } else { 32 };
        for i in 1..=n {
            let b = course.at(i as f32 / n as f32);
            let e = b - a;
            let t = ((p - a).dot(e) / e.dot(e).max(1e-9)).clamp(0.0, 1.0);
            best = best.min(p.distance(a + e * t));
            a = b;
        }
        best
    }

    /// A rectangle that the resting cable never leaves.
    pub fn reaches(&self) -> Rect {
        let c = self.course();
        let of = |c: &[Vec2; 4]| Rect::from_points(c[0], c[3]).union(Rect::from_points(c[1], c[2]));
        c.rest.iter().fold(of(&c.first), |r, l| r.union(of(l)))
    }

    /// A close rectangle around the resting cable.
    pub fn swept(&self) -> Rect {
        let c = self.course();
        let points = [Some(c.first), c.rest].into_iter().flatten();
        let points = points.flat_map(|c| (0..=8).map(move |i| cubic(c[0], c[1], c[2], c[3], i as f32 / 8.0)));
        points.fold(Rect::from_points(self.from, self.to), |r, q| r.union(Rect::from_points(q, q)))
    }

    fn bounds(&self) -> Rect {
        self.reaches().inset(-(self.swing + self.width + 4.0))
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
                let c = self.hue.dim.alpha(if self.lit { 0.9 } else { 0.6 });
                self.line(p, Stroke::new(self.width * 0.7, c));
            }
            CableKind::Constant => {
                let c = self.hue.base.alpha(if self.lit { 1.0 } else { 0.6 });
                self.line(p, Stroke::new(self.width * 0.9, c).dotted(self.width * 3.4));
            }
            CableKind::Event(false) => {
                let c = self.hue.base.alpha(if self.lit { 1.0 } else { 0.6 });
                self.line(p, Stroke::new(self.width * 0.9, c).dashed(self.width * 3.6, self.width * 3.4));
            }
            CableKind::Event(true) => {
                let c = self.hue.bright.alpha(0.9);
                p.with_glow(0.9, |p| self.line(p, Stroke::new(self.width, c)));
            }
            CableKind::Mono => self.strand(p, 0.0, 0.0, 1.0),
            CableKind::Poly => {
                let n = self.strands.clamp(2, 5);
                // Many strands make a thicker rope of finer threads.
                let wide = (n as f32 / 3.0).powf(0.3);
                for i in 0..n {
                    self.strand(p, wide, i as f32 / n as f32 * TAU, 0.72 / wide.sqrt());
                }
            }
        }
        self.comets(p);
    }

    /// The resting curve in one stroke.
    fn line(&self, p: &mut Painter, stroke: Stroke) {
        if self.lane.is_none() && self.grown >= 1.0 {
            let (c1, c2) = self.controls();
            return p.bezier(self.from, c1, c2, self.to, stroke);
        }
        let c = self.course();
        let n = c.steps(p.to_window().scale * p.scale()).max(24);
        let points: Vec<Vec2> = (0..=n).map(|i| c.at(i as f32 / n as f32 * self.grown.clamp(0.0, 1.0))).collect();
        p.polyline(&points, stroke);
    }

    /// Every bead is a point of light with a tail.
    fn comets(&self, p: &mut Painter) {
        if self.beads.is_empty() {
            return;
        }
        let course = self.course();
        let tail = (90.0 / self.length()).min(0.5);
        for &(t, strength) in self.beads {
            if !(0.0..1.0 + tail).contains(&t) || strength <= 0.0 {
                continue;
            }
            const N: usize = 18;
            let mut points = Vec::with_capacity(N + 1);
            let mut colors = Vec::with_capacity(N + 1);
            for i in 0..=N {
                let u = i as f32 / N as f32;
                points.push(course.at((t - tail * (1.0 - u)).clamp(0.0, 1.0)));
                colors.push(self.hue.bright.alpha(u * u * strength));
            }
            p.with_glow(1.6 * strength, |p| {
                p.polyline_colored(&points, &colors, self.width * 1.9);
                if t <= 1.0 {
                    p.circle(points[N], self.width * 1.8, theme::BONE.alpha(strength));
                }
            });
        }
    }

    /// One strand: the resting curve displaced by braid and signal, its
    /// brightness following the signal's strength.
    fn strand(&self, p: &mut Painter, braid: f32, phase: f32, width: f32) {
        let course = self.course();
        let k = p.to_window().scale * p.scale();
        let length = self.length();
        let grown = self.grown.clamp(0.0, 1.0);
        let live = self.signal.len() > 1;
        let smooth = course.steps(k);
        // A moving or braided strand needs a point every few pixels.
        let fine = (length * k / 3.5) as usize;
        let n = if live || braid > 0.0 {
            fine.max(smooth)
        } else {
            smooth
        };
        let n = n.clamp(2, if self.lane.is_some() { 640 } else { 400 });
        let turns = (length / 26.0).max(1.0).round();
        let mut points = Vec::with_capacity(n + 1);
        let mut colors = Vec::with_capacity(n + 1);
        let mut peak = 0.0f32;
        let rest = if self.lit { 0.95 } else { 0.62 };
        for i in 0..=n {
            let t = i as f32 / n as f32 * grown;
            let at = course.at(t);
            let normal = (course.at((t + 0.005).min(1.0)) - course.at((t - 0.005).max(0.0))).normalized().perp();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::vec2;

    #[test]
    fn a_street_leads_around_things() {
        let (a, b) = (vec2(300.0, 100.0), vec2(0.0, 60.0));
        let c = Cable::new(a, b, theme::NEUTRAL).lane(Some(Lane { x1: 304.0, x2: -4.0, y: 200.0 }));
        assert!(c.point(0.0).distance(a) < 0.1 && c.point(1.0).distance(b) < 0.1);
        assert!((c.point(0.5).y - 200.0).abs() < 0.1);
        assert!(c.distance(vec2(150.0, 200.0)) < 0.5);
        // No jumps, and inside its bounds.
        let mut last = a;
        for i in 1..=400 {
            let q = c.point(i as f32 / 400.0);
            assert!(q.distance(last) < 4.0, "{i}: {last:?} {q:?}");
            assert!(c.reaches().inset(-0.1).contains(q));
            last = q;
        }
    }
}
