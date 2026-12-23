//! The name, written with one patch cable that carries the machine's
//! output.

use innards_ui::theme::{self, Hue};
use innards_ui::{Path, Ui, Vec2, jack, rect, smoothstep, vec2};

/// How a piece of the stroke is drawn.
#[derive(Clone, Copy, PartialEq)]
enum Pressure {
    Letter,
    /// The cable between two letters.
    Link,
    /// Back over a stem that is already there.
    Lifted,
}

/// One stroke that comes in from the left on the base line, writes the word
/// and leaves at the top of the "s". Units: the height of an "n".
struct Pen {
    pieces: Vec<(Pressure, Path)>,
    at: Vec2,
}

impl Pen {
    fn put(&mut self, how: Pressure, draw: impl FnOnce(&mut Path, Vec2) -> Vec2) {
        let mut p = Path::new();
        p.move_to(self.at);
        self.at = draw(&mut p, self.at);
        self.pieces.push((how, p));
    }
    /// A letter's curve, relative to the pen.
    fn by(&mut self, curves: &[[[f32; 2]; 3]]) {
        self.put(Pressure::Letter, |p, mut o| {
            for [a, b, c] in curves {
                let q = |d: &[f32; 2]| o + vec2(d[0], d[1]);
                p.cubic_to(q(a), q(b), q(c));
                o = q(c);
            }
            o
        });
    }
    /// Straight up (or down, if negative).
    fn stem(&mut self, how: Pressure, up: f32) {
        self.put(how, |p, o| {
            let to = o - vec2(0.0, up);
            p.line_to(to);
            to
        });
    }
    /// The cable to the next letter hangs a little.
    fn link(&mut self, w: f32, rise: f32) {
        self.put(Pressure::Link, |p, o| {
            let to = o + vec2(w, -rise);
            let sag = 0.55 * w;
            p.cubic_to(o + vec2(0.02, sag), to + vec2(-0.02, sag), to);
            to
        });
    }
    /// A stem and back down.
    fn mast(&mut self, h: f32) {
        self.stem(Pressure::Letter, h);
        self.stem(Pressure::Lifted, -h);
    }
    fn n(&mut self) {
        self.stem(Pressure::Letter, 1.0);
        self.stem(Pressure::Lifted, -0.46);
        self.by(&[[[0.0, -0.28], [0.17, -0.46], [0.41, -0.46]], [[0.24, 0.0], [0.38, 0.16], [0.38, 0.42]]]);
        self.stem(Pressure::Letter, -0.58);
    }
    /// The bowl of "a" and "d", once around from where the cable arrives,
    /// then the stem.
    fn bowl(&mut self, h: f32) {
        const R: f32 = 0.5;
        const K: f32 = 0.5523 * R;
        let quarter = [
            [[K, 0.0], [R, K - R], [R, -R]],
            [[0.0, -K], [K - R, -R], [-R, -R]],
            [[-K, 0.0], [-R, R - K], [-R, R]],
            [[0.0, K], [R - K, R], [R, R]],
        ];
        self.by(&quarter);
        self.put(Pressure::Lifted, |p, o| {
            let to = o + vec2(R, 0.0);
            p.line_to(to);
            to
        });
        self.mast(h);
    }
    fn s(&mut self) {
        self.by(&[
            [[0.06, 0.09], [0.15, 0.14], [0.25, 0.14]],
            [[0.17, 0.0], [0.28, -0.11], [0.28, -0.26]],
            [[0.0, -0.17], [-0.14, -0.22], [-0.27, -0.26]],
            [[-0.13, -0.04], [-0.24, -0.10], [-0.24, -0.24]],
            [[0.0, -0.15], [0.11, -0.24], [0.26, -0.24]],
            [[0.10, 0.0], [0.17, 0.03], [0.23, 0.10]],
        ]);
    }
}

struct Point {
    at: Vec2,
    normal: Vec2,
    /// Distance from the beginning.
    along: f32,
    how: Pressure,
}

pub struct Word {
    points: Vec<Point>,
    /// The little arm of the "r".
    arm: Vec<Vec2>,
    dot: Vec2,
    pub width: f32,
    /// Where the cable leaves.
    end: Vec2,
}

/// Height above the base line, in units.
pub const RISE: f32 = 1.66;

impl Default for Word {
    fn default() -> Self {
        let mut pen = Pen { pieces: Vec::new(), at: vec2(-3.0, 0.0) };
        const NEXT: f32 = 0.40;
        pen.put(Pressure::Link, |p, _| {
            p.line_to(Vec2::ZERO);
            Vec2::ZERO
        });
        let dot = pen.at - vec2(0.0, 1.44);
        pen.mast(1.0);
        for _ in 0..2 {
            pen.link(NEXT, 0.0);
            pen.n();
        }
        pen.link(0.34 + 0.5, 0.0);
        pen.bowl(1.0);
        pen.link(NEXT, 0.0);
        let arm = pen.at - vec2(0.0, 0.54);
        pen.mast(1.0);
        pen.link(0.50 + 0.5, 0.0);
        pen.bowl(RISE);
        pen.link(0.34, 0.14);
        pen.s();
        let end = pen.at;

        let mut a = Path::new();
        a.move_to(arm).cubic_to(arm + vec2(0.0, -0.26), arm + vec2(0.13, -0.46), arm + vec2(0.40, -0.44));
        let arm = a.flatten(200.0).swap_remove(0).points;
        let mut points = Vec::new();
        let mut along = 0.0;
        for (how, path) in &pen.pieces {
            let raw = path.flatten(400.0).swap_remove(0).points;
            let line = even(&raw, 0.03);
            let n = line.len();
            // A line that goes on already has this point.
            let known = points.last().is_some_and(|p: &Point| p.how == *how) as usize;
            for (i, (at, d)) in line.iter().enumerate().skip(known) {
                let normal = (line[(i + 1).min(n - 1)].0 - line[i.saturating_sub(1)].0).normalized().perp();
                points.push(Point { at: *at, normal, along: along + d, how: *how });
            }
            along += line.last().map_or(0.0, |l| l.1);
        }
        Self { points, arm, dot, width: end.x, end }
    }
}

fn even(raw: &[Vec2], step: f32) -> Vec<(Vec2, f32)> {
    let mut out = vec![(raw[0], 0.0)];
    let (mut gone, mut next) = (0.0, step);
    for w in raw.windows(2) {
        let d = w[0].distance(w[1]);
        while gone + d >= next {
            out.push((w[0].lerp(w[1], (next - gone) / d.max(1e-6)), next));
            next += step;
        }
        gone += d;
    }
    if let Some(end) = raw.last() {
        out.push((*end, gone));
    }
    out
}

impl Word {
    /// Write it with an "n" of `size` pixels, standing on `base` (left end).
    /// `signal` gives displacement and level at a distance before
    /// the cable's end; the cable goes on to `plug` if there is one.
    pub fn show(
        &self,
        ui: &mut Ui,
        base: Vec2,
        size: f32,
        hue: Hue,
        plug: Option<Vec2>,
        signal: impl Fn(f32) -> (f32, f32),
    ) {
        ui.name("innards", rect(base.x, base.y - RISE * size, self.width * size, RISE * size));
        let total = self.points.last().map_or(0.0, |p| p.along);
        let left = ui.p.clip_bounds().x;
        let seen = |x: f32| smoothstep(left, left + size * 0.8, x);
        let mut run: Vec<Vec2> = Vec::new();
        let mut levels: Vec<f32> = Vec::new();
        let w = size * 0.062;
        let mut i = 0;
        let mut now = 0.0;
        while i < self.points.len() {
            let how = self.points[i].how;
            run.clear();
            levels.clear();
            // Pieces of the same kind that follow each other are one line.
            while let Some(q) = self.points.get(i).filter(|q| q.how == how) {
                let (swing, level) = signal((total - q.along) * 76.0);
                let give = if how == Pressure::Letter { 0.018 } else { 0.050 };
                run.push(base + q.at * size + q.normal * (swing * size * give));
                levels.push(level);
                i += 1;
            }
            now = levels.last().copied().unwrap_or(now);
            match how {
                Pressure::Lifted => {}
                Pressure::Link => cable(ui, &run, &levels, hue, w * 0.42, seen),
                Pressure::Letter => letter(ui, &run, &levels, hue, w),
            }
        }
        let arm: Vec<Vec2> = self.arm.iter().map(|q| base + *q * size).collect();
        letter(ui, &arm, &vec![now; arm.len()], hue, w);

        if let Some(to) = plug {
            let from = base + self.end * size;
            let reach = ((to.x - from.x).abs() * 0.5).clamp(60.0, 320.0);
            let length = from.distance(to).max(1.0);
            let steps = (length / 4.0).clamp(12.0, 260.0) as usize;
            // Leaves in the direction the pen was moving.
            let (c1, c2) = (from + vec2(reach * 0.5, reach * 0.55), to - vec2(reach, 0.0));
            let at = |t: f32| innards_ui::cubic(from, c1, c2, to, t);
            run.clear();
            levels.clear();
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let n = (at((t + 0.01).min(1.0)) - at((t - 0.01).max(0.0))).normalized().perp();
                let (swing, level) = signal(-t * length / size * 76.0);
                let free = smoothstep(1.0, 0.8, t) * smoothstep(0.0, 0.1, t);
                run.push(at(t) + n * (swing * size * 0.09 * free));
                levels.push(level);
            }
            cable(ui, &run, &levels, hue, w * 0.42, |_| 1.0);
            jack(&mut ui.p, to, 4.0, hue, true, now);
        }
        ui.p.with_glow(0.5 + now, |p| {
            let at = base + self.dot * size;
            jack(p, at, size * 0.10, Hue { base: theme::BONE.mix(hue.base, 0.3 + 0.7 * now), ..hue }, true, now);
        });
    }
}

fn letter(ui: &mut Ui, pts: &[Vec2], levels: &[f32], hue: Hue, w: f32) {
    let halo: Vec<_> = levels.iter().map(|l| hue.base.alpha(0.06 + 0.34 * l)).collect();
    let core: Vec<_> = levels.iter().map(|l| theme::BONE.mix(hue.bright, *l)).collect();
    ui.p.with_glow(1.2, |p| p.polyline_colored(pts, &halo, w * 1.8));
    ui.p.with_glow(0.25, |p| p.polyline_colored(pts, &core, w));
}

fn cable(ui: &mut Ui, pts: &[Vec2], levels: &[f32], hue: Hue, w: f32, seen: impl Fn(f32) -> f32) {
    let lit = |(q, l): (&Vec2, &f32)| hue.dim.mix(hue.base, (l * 1.5).min(1.0)).alpha((0.5 + 0.5 * l) * seen(q.x));
    let colors: Vec<_> = pts.iter().zip(levels).map(lit).collect();
    ui.p.with_glow(0.9, |p| p.polyline_colored(pts, &colors, w));
}
