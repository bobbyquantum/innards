//! The name, written in one line, bold and thin, that carries the machine's
//! output.

use innards_ui::theme::{self, Hue};
use innards_ui::{Ui, Vec2, jack, rect, smoothstep, vec2};

/// Widths of the line, in heights of an "n": between letters, and pressed.
const THIN: f32 = 0.034;
const BOLD: f32 = 0.172;

/// One line that begins in the dot of the "i", writes the word and leaves at
/// the top of the "s". It is bold where a letter is and thin on the way to
/// the next. Units: the height of an "n"; up is positive here.
struct Pen {
    /// Points with the width there. A new run begins where the pen went back
    /// over a stem that is already there; that part is not drawn.
    runs: Vec<Vec<(Vec2, f32)>>,
    at: Vec2,
    width: f32,
}

impl Pen {
    /// A curve that ends in `to`, `width` wide.
    fn curve(&mut self, a: [f32; 2], b: [f32; 2], to: [f32; 2], width: f32) {
        const STEPS: usize = 48;
        let (from, a, b, to) = (self.at, vec2(a[0], a[1]), vec2(b[0], b[1]), vec2(to[0], to[1]));
        let run = self.runs.last_mut().expect("there is always one");
        // A run that goes on already has this point.
        for i in usize::from(!run.is_empty())..=STEPS {
            let t = i as f32 / STEPS as f32;
            run.push((innards_ui::cubic(from, a, b, to, t), self.width + (width - self.width) * smoothstep(0.0, 1.0, t)));
        }
        (self.at, self.width) = (to, width);
    }
    fn line(&mut self, x: f32, y: f32, width: f32) {
        let (a, d) = (self.at, vec2(x, y) - self.at);
        let (b, c) = (a + d * (1.0 / 3.0), a + d * (2.0 / 3.0));
        self.curve([b.x, b.y], [c.x, c.y], [x, y], width);
    }
    /// Go on somewhere under what is drawn already.
    fn lift(&mut self, x: f32, y: f32, width: f32) {
        (self.at, self.width) = (vec2(x, y), width);
        self.runs.push(Vec::new());
    }
    /// From a stem out along the base line.
    fn leave(&mut self, x: f32) {
        self.line(x, FOOT + 0.12, BOLD);
        self.curve([x, FOOT * 0.35], [x + FOOT * 0.4, 0.0], [x + FOOT, 0.0], THIN);
    }
    /// Along the base line and up into the foot of a stem.
    fn enter(&mut self, x: f32) {
        self.line(x - FOOT, 0.0, THIN);
        self.curve([x - FOOT * 0.4, 0.0], [x, FOOT * 0.4], [x, FOOT + 0.05], THIN);
    }
    /// The top of a stem of height `h`.
    fn top(&mut self, x: f32, h: f32) {
        self.lift(x, h - BOLD / 2.0, BOLD);
    }
    fn n(&mut self, x: f32) -> f32 {
        const W: f32 = 0.64;
        self.enter(x);
        self.top(x, 1.0);
        self.line(x, (BOLD - THIN) / 2.0, BOLD);
        self.lift(x, BRANCH, THIN);
        let top = 1.0 - THIN;
        self.curve([x + 0.04, BRANCH + 0.26], [x + W * 0.26, top], [x + W * 0.54, top], BOLD * 0.5);
        self.curve([x + W * 0.84, top], [x + W, 0.86], [x + W, 0.58], BOLD);
        self.leave(x + W);
        x + W
    }
    /// The bowl of "a" and "d" from its left edge, once around from below,
    /// then a stem of height `h`.
    fn bowl(&mut self, x: f32, h: f32) -> f32 {
        const R: f32 = 0.44;
        const K: f32 = 0.5523;
        let (c, x) = (x + R, x + 2.0 * R);
        self.line(c, 0.0, THIN);
        self.curve([c + K * R, 0.0], [x, 0.5 - K * 0.5], [x, 0.5], THIN);
        self.curve([x, 0.5 + K * 0.5], [c + K * R, 1.0], [c, 1.0], THIN);
        self.curve([c - K * R, 1.0], [c - R, 0.5 + K * 0.5], [c - R, 0.5], BOLD);
        self.curve([c - R, 0.5 - K * 0.5], [c - K * R, 0.0], [c, 0.0], THIN);
        self.top(x, h);
        self.leave(x);
        x
    }
    fn r(&mut self, x: f32) {
        self.enter(x);
        self.lift(x, BRANCH, THIN);
        self.curve([x + 0.04, BRANCH + 0.26], [x + 0.16, 0.97], [x + 0.40, 1.0 - BOLD * 0.45], BOLD * 0.9);
        self.top(x, 1.0);
        self.leave(x);
    }
    fn s(&mut self, x: f32) {
        const W: f32 = 0.56;
        let q = |a: f32, y: f32| [x + a * W, y];
        self.line(x + W * 0.45, 0.0, THIN);
        self.curve(q(0.80, 0.0), q(1.0, 0.11), q(1.0, 0.27), BOLD * 0.75);
        self.curve(q(1.0, 0.47), q(0.72, 0.47), q(0.50, 0.52), BOLD);
        self.curve(q(0.26, 0.575), q(0.04, 0.58), q(0.04, 0.76), BOLD * 0.75);
        self.curve(q(0.04, 0.91), q(0.24, 1.0), q(0.55, 1.0), THIN);
        self.curve(q(0.80, 1.0), q(0.93, 0.95), q(1.05, 0.86), THIN);
    }
}

/// How far a stem's foot reaches along the base line.
const FOOT: f32 = 0.26;
/// Where arches leave their stem.
const BRANCH: f32 = 0.52;

struct Point {
    at: Vec2,
    normal: Vec2,
    /// Distance from the beginning.
    along: f32,
    width: f32,
    /// How far it may swing: not at all where the line meets itself.
    free: f32,
}

pub struct Word {
    runs: Vec<Vec<Point>>,
    dot: Vec2,
    pub width: f32,
    /// Where the cable leaves.
    end: Vec2,
    /// Length of the whole line.
    length: f32,
}

/// Height above the base line, in units.
pub const RISE: f32 = 1.66;

impl Default for Word {
    fn default() -> Self {
        const NEXT: f32 = 0.52;
        let dot = vec2(0.0, 1.5);
        let mut pen = Pen { runs: vec![Vec::new()], at: dot, width: THIN };
        pen.line(0.0, 1.16, THIN);
        pen.line(0.0, 0.70, BOLD);
        pen.leave(0.0);
        let mut x = pen.n(NEXT);
        x = pen.n(x + NEXT);
        x = pen.bowl(x + NEXT * 0.95, 1.0) + NEXT;
        pen.r(x);
        x = pen.bowl(x + NEXT * 1.15, 1.62);
        pen.s(x + NEXT * 0.62);

        // From here on down is positive, and the left edge of the "i" is 0.
        let turn = |q: Vec2| vec2(q.x + BOLD / 2.0, -q.y);
        let mut along = 0.0;
        let mut runs = Vec::new();
        let last = pen.runs.len() - 1;
        let ends = pen.runs.iter().enumerate().flat_map(|(i, r)| [Some(r[0].0), r.last().filter(|_| i < last).map(|q| q.0)]);
        let knots: Vec<Vec2> = ends.flatten().map(turn).collect();
        for run in &pen.runs {
            let raw: Vec<Vec2> = run.iter().map(|q| turn(q.0)).collect();
            let n = raw.len();
            let mut points = Vec::with_capacity(n);
            for i in 0..n {
                let d = i.checked_sub(1).map_or(0.0, |j| raw[j].distance(raw[i]));
                along += d;
                // Not one for each hair's breadth.
                let near = points.last().is_some_and(|p: &Point| p.at.distance(raw[i]) < 0.018);
                if near && i + 1 < n {
                    continue;
                }
                let normal = (raw[(i + 1).min(n - 1)] - raw[i.saturating_sub(1)]).normalized().perp();
                let free = knots.iter().map(|k| smoothstep(0.0, 0.32, k.distance(raw[i]))).fold(1.0, f32::min);
                points.push(Point { at: raw[i], normal, along, width: run[i].1, free });
            }
            runs.push(points);
        }
        let end = turn(pen.at);
        Self { runs, dot: turn(dot), width: end.x, end, length: along }
    }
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
        let mut line: Vec<Vec2> = Vec::new();
        let (mut core, mut halo) = (Vec::new(), Vec::new());
        let mut widths: Vec<f32> = Vec::new();
        let mut now = 0.0;
        for run in &self.runs {
            line.clear();
            core.clear();
            halo.clear();
            widths.clear();
            for q in run {
                let (swing, level) = signal((self.length - q.along) * 76.0);
                let pressed = (q.width - THIN) / (BOLD - THIN);
                // What is thin swings further.
                line.push(base + q.at * size + q.normal * (swing * size * q.free * (0.032 - 0.020 * pressed)));
                widths.push(q.width * size);
                core.push(theme::BONE.mix(hue.bright, level.max(0.35 + 0.25 * (1.0 - pressed))));
                halo.push(hue.base.alpha(0.10 + 0.32 * level));
                now = level;
            }
            ui.p.with_glow(2.0, |p| p.polyline_pressed(&line, &halo, &widths));
            ui.p.with_glow(0.2, |p| p.polyline_pressed(&line, &core, &widths));
        }

        if let Some(to) = plug {
            let from = base + self.end * size;
            let reach = ((to.x - from.x).abs() * 0.5).clamp(60.0, 320.0);
            let length = from.distance(to).max(1.0);
            let steps = (length / 4.0).clamp(12.0, 260.0) as usize;
            // Leaves in the direction the pen was moving.
            let (c1, c2) = (from + vec2(reach * 0.5, reach * 0.55), to - vec2(reach, 0.0));
            let at = |t: f32| innards_ui::cubic(from, c1, c2, to, t);
            let (mut run, mut levels) = (Vec::new(), Vec::new());
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let n = (at((t + 0.01).min(1.0)) - at((t - 0.01).max(0.0))).normalized().perp();
                let (swing, level) = signal(-t * length / size * 76.0);
                let free = smoothstep(1.0, 0.8, t) * smoothstep(0.0, 0.1, t);
                run.push(at(t) + n * (swing * size * 0.09 * free));
                levels.push(level);
            }
            cable(ui, &run, &levels, hue, THIN * size);
            jack(&mut ui.p, to, 4.0, hue, true, now);
        }
        ui.p.with_glow(0.5 + now, |p| {
            let at = base + self.dot * size;
            jack(p, at, size * 0.13, Hue { base: theme::BONE.mix(hue.base, 0.3 + 0.7 * now), ..hue }, true, now);
        });
    }
}

fn cable(ui: &mut Ui, pts: &[Vec2], levels: &[f32], hue: Hue, w: f32) {
    let n = pts.len().max(2) - 1;
    // Leaves the word as bright as it is written.
    let lit = |(i, l): (usize, &f32)| {
        let far = smoothstep(0.0, 0.35, i as f32 / n as f32);
        theme::BONE.mix(hue.bright, l.max(0.45)).mix(hue.dim.mix(hue.base, (l * 1.5).min(1.0)).alpha(0.5 + 0.5 * l), far)
    };
    let colors: Vec<_> = levels.iter().enumerate().map(lit).collect();
    ui.p.with_glow(0.9, |p| p.polyline_colored(pts, &colors, w));
}
