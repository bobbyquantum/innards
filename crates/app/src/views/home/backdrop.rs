//! The living x-ray behind the start screen: a real synthesizer and a real
//! circuit, opened all the way down, turning slowly in space while the
//! signal recorded from them runs through every cable in slow motion.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use innards_circuit::{Circuit, PartKind};
use innards_song::Device;
use innards_ui::theme::{self, Hue};
use innards_ui::{Color, Painter, Rect, Ui, Vec2, cubic, rect, smoothstep, vec2};

use super::capture::{self, Shape, Trace};
use crate::parts::xray::{self, GRID, Part, Thing, Wire};

/// Distance between planes, in plan units.
const GAP: f32 = 62.0;
/// Between devices.
const APART: f32 = 130.0;
/// How far changes travel along the cables per second, in plan units.
const TRAVEL: f32 = 900.0;
/// Length of one cycle on a cable, in plan units.
const WAVE: f32 = 46.0;
/// Cycles that pass a point per second.
const PACE: f32 = 0.9;

/// Everything that stands still: positions and what is wired to what.
struct Scene {
    parts: Vec<(usize, Part, Option<usize>)>,
    wires: Vec<(usize, Wire, Option<usize>)>,
    hues: Vec<Hue>,
    size: Vec2,
    /// Where the signal enters and leaves.
    entry: Vec2,
    exit: Vec2,
    keys: HashMap<capture::Key, usize>,
    /// Signal at the very end.
    last: Option<usize>,
}

enum News {
    Scene(Box<Scene>),
    Traces(Vec<Option<Trace>>),
}

#[derive(Default)]
pub struct Backdrop {
    started: bool,
    news: Option<Receiver<News>>,
    scene: Option<Box<Scene>>,
    traces: Vec<Option<Trace>>,
    /// Pointer, −1..1 from the middle, smoothed.
    lean: Vec2,
    /// When structure and signal appeared.
    built: Option<f64>,
    lit: Option<f64>,
}

/// How to look at it.
pub struct Look {
    /// Where the middle of the machine is on screen, and its diameter.
    pub at: Vec2,
    pub width: f32,
    /// 0..1
    pub strength: f32,
    /// Colour everything takes on, and how much.
    pub tint: Option<(Hue, f32)>,
}

/// Looks at the chain wound into a slowly turning helix, like a strip of
/// film: deeper planes lie further inside.
struct Camera {
    at: Vec2,
    middle: Vec2,
    scale: f32,
    spin: f32,
    pitch: (f32, f32),
}

/// Distance of the eye from the axis, in screen units per unit of scale.
const EYE: f32 = 3400.0;
/// Radius of the outermost plane, in plan units.
const RADIUS: f32 = 640.0;
/// How much lower the strip lies after one radian.
const CLIMB: f32 = 100.0;

impl Camera {
    /// Screen position and nearness: 1 in front, 0 at the back.
    fn see(&self, p: Vec2, plane: f32) -> (Vec2, f32) {
        let turn = (p.x - self.middle.x) / RADIUS;
        let radius = RADIUS - plane * GAP;
        let (sin, cos) = (turn + self.spin).sin_cos();
        let (x, y, z) = (radius * sin, p.y - self.middle.y + CLIMB * turn, -radius * cos);
        let (s, c) = self.pitch;
        let (y, z) = (y * c - z * s, z * c + y * s);
        let k = EYE / (EYE + z).max(400.0);
        (self.at + vec2(x, y) * (k * self.scale), (1.0 - z / RADIUS) * 0.5)
    }
    /// Pixels per plan unit there.
    fn zoom(&self, near: f32) -> f32 {
        self.scale * EYE / (EYE + (1.0 - 2.0 * near) * RADIUS)
    }
}

impl Backdrop {
    /// Load in the background, once.
    fn start(&mut self, ui: &Ui) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        let (tx, rx) = channel();
        self.news = Some(rx);
        let waker = ui.waker();
        std::thread::spawn(move || {
            let chain = capture::machine();
            let scene = Scene::of(&chain);
            let keys = scene.keys.clone();
            if tx.send(News::Scene(Box::new(scene))).is_err() {
                return;
            }
            waker.wake();
            let wanted: HashSet<_> = keys.keys().copied().collect();
            let mut got = capture::record(&chain, &wanted);
            let mut traces: Vec<Option<Trace>> = vec![None; keys.len()];
            for (k, i) in keys {
                traces[i] = got.remove(&k);
            }
            let _ = tx.send(News::Traces(traces));
            waker.wake();
        });
    }

    fn collect(&mut self, now: f64) {
        let Some(rx) = &self.news else { return };
        loop {
            match rx.try_recv() {
                Ok(News::Scene(s)) => (self.scene, self.built) = (Some(s), Some(now)),
                Ok(News::Traces(t)) => {
                    (self.traces, self.lit) = (t, Some(now));
                    self.news = None;
                    return;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    // Without signal it is still a picture of the wiring.
                    self.news = None;
                    return;
                }
            }
        }
    }

    pub fn ready(&self) -> bool {
        self.started && self.news.is_none()
    }

    /// Seconds since the light came on.
    fn age(&self, now: f64) -> f32 {
        self.lit.map_or(0.0, |t| (now - t) as f32)
    }

    /// The machine's output as it is now, for whoever wants to show it:
    /// displacement and level at `along` plan units before the entry.
    pub fn output(&self, now: f64, along: f32) -> (f32, f32) {
        let trace = self.scene.as_ref().and_then(|s| self.traces.get(s.last?)?.as_ref());
        let Some(trace) = trace else { return (0.0, 0.0) };
        let on = smoothstep(0.0, 1.2, self.age(now));
        let t = now as f32 - along / TRAVEL;
        let level = trace.level(t) * on;
        // Its strongest movement only: fine detail would make letters ragged.
        let phase = along / WAVE * 0.6 - now as f32 * PACE;
        let swing = (-3..=3).map(|i| trace.swing(t, phase + i as f32 * 0.05)).sum::<f32>() / 5.0;
        (swing * level, level)
    }

    /// Draws it and returns where a cable can be plugged into its entry.
    /// `now` is in seconds of its own clock.
    pub fn show(&mut self, ui: &mut Ui, r: Rect, now: f64, look: &Look) -> Option<Vec2> {
        self.start(ui);
        self.collect(now);
        let p = ui.pointer().filter(|p| r.contains(*p));
        let goal = p.map_or(Vec2::ZERO, |p| vec2((p.x - r.x) / r.w * 2.0 - 1.0, (p.y - r.y) / r.h * 2.0 - 1.0));
        self.lean = self.lean.lerp(goal, 1.0 - (-3.0 * ui.dt()).exp());
        let scene = self.scene.as_ref()?;
        let t = now as f32;
        let camera = Camera {
            at: look.at,
            middle: scene.size * 0.5,
            scale: look.width / (2.0 * RADIUS),
            spin: t * 0.05 - 0.9 + 0.22 * self.lean.x,
            pitch: (-0.16 + 0.04 * (t * 0.083).sin() - 0.10 * self.lean.y).sin_cos(),
        };
        let born = smoothstep(0.0, 1.0, self.built.map_or(0.0, |b| (now - b) as f32));
        let view = View {
            scene,
            traces: &self.traces,
            camera,
            time: t,
            on: smoothstep(0.0, 1.2, self.age(now)),
            tint: look.tint,
            visible: r.inset(-40.0),
        };
        ui.p.with_clip(r, 0.0, |p| p.with_opacity(born * look.strength, |p| view.draw(p)));
        Some(view.camera.see(scene.entry, 0.0).0)
    }
}

impl Scene {
    fn of(chain: &[Device]) -> Self {
        let mut s = Self {
            parts: Vec::new(),
            wires: Vec::new(),
            hues: Vec::new(),
            size: Vec2::ZERO,
            entry: Vec2::ZERO,
            exit: Vec2::ZERO,
            keys: HashMap::new(),
            last: None,
        };
        let plans: Vec<_> = chain.iter().map(|d| xray::plan(&d.patch, 4)).collect();
        let tallest = plans.iter().map(|p| p.size.y).fold(0.0, f32::max) + 60.0;
        let mut x = 0.0;
        let mut before: Vec<(Vec2, Option<usize>)> = Vec::new();
        for (i, (d, plan)) in chain.iter().zip(&plans).enumerate() {
            let size = plan.size + vec2(60.0, 60.0);
            let frame = rect(x, (tallest - size.y) / 2.0, size.x, size.y);
            let off = frame.min() + vec2(30.0, 30.0);
            s.hues.push(theme::hue(d.patch.meta.hue));
            let thing = Thing::Frame(d.name.clone());
            s.parts.push((i, Part { thing, at: frame, plane: 0, signal: (0, 0) }, None));
            let mut index = |sig| {
                let n = s.keys.len();
                *s.keys.entry((d.id, sig)).or_insert(n)
            };
            for q in &plan.parts {
                let part = Part { at: q.at.translate(off), plane: q.plane + 1, ..q.clone() };
                s.parts.push((i, part, Some(index(q.signal))));
            }
            for w in &plan.wires {
                let w = Wire { from: w.from + off, to: w.to + off, plane: w.plane + 1, ..*w };
                s.wires.push((i, w, Some(index(w.signal))));
            }
            // From the device before into this one.
            let ends = plan.inputs.iter().map(|y| vec2(frame.x, off.y + y));
            for (from, to) in before.iter().zip(ends) {
                let w = Wire { from: from.0, to, plane: 0, signal: (0, 0) };
                s.wires.push((i.max(1) - 1, w, from.1));
            }
            before = plan
                .outputs
                .iter()
                .enumerate()
                .map(|(port, y)| {
                    let at = vec2(frame.right(), off.y + y);
                    // What is wired into that output.
                    let end = plan.wires.iter().find(|w| w.plane == 0 && (w.to.y - y).abs() < 0.5 && w.to.x > plan.size.x - 12.0);
                    (at, end.or(plan.wires.get(port)).map(|w| index(w.signal)))
                })
                .collect();
            if i == 0 {
                s.entry = vec2(frame.x, frame.center().y);
            }
            x = frame.right() + APART;
        }
        s.exit = before.first().map_or(Vec2::ZERO, |b| b.0);
        s.last = before.first().and_then(|b| b.1);
        s.size = vec2(x - APART, tallest);
        // Far planes first.
        s.parts.sort_by_key(|p| std::cmp::Reverse(p.1.plane));
        s.wires.sort_by_key(|w| std::cmp::Reverse(w.1.plane));
        s
    }
}

struct View<'a> {
    scene: &'a Scene,
    traces: &'a [Option<Trace>],
    camera: Camera,
    time: f32,
    on: f32,
    tint: Option<(Hue, f32)>,
    visible: Rect,
}

impl View<'_> {
    fn hue(&self, device: usize) -> Hue {
        let h = self.scene.hues[device];
        let Some((to, k)) = self.tint else { return h };
        Hue {
            h: h.h,
            base: h.base.mix(to.base, k),
            dim: h.dim.mix(to.dim, k),
            bright: h.bright.mix(to.bright, k),
            ink: h.ink.mix(to.ink, k),
        }
    }

    fn trace(&self, i: Option<usize>) -> Option<&Trace> {
        self.traces.get(i?)?.as_ref()
    }

    /// Haze: far things are fainter.
    fn near(&self, k: f32) -> f32 {
        smoothstep(0.02, 1.0, k)
    }

    fn draw(&self, p: &mut Painter) {
        let deepest = self.scene.parts.first().map_or(0, |q| q.1.plane);
        for plane in (0..=deepest).rev() {
            for (d, part, s) in self.scene.parts.iter().filter(|q| q.1.plane == plane) {
                self.part(p, *d, part, *s);
            }
            for (d, w, s) in self.scene.wires.iter().filter(|q| q.1.plane == plane) {
                self.wire(p, *d, w, *s);
            }
        }
    }

    /// The outline of `r` as it lies on the strip, and its nearness.
    fn outline(&self, r: Rect, plane: u8) -> (Vec<Vec2>, f32) {
        let n = (r.w / 60.0).ceil().max(1.0) as usize;
        let edge = |y: f32| (0..=n).map(move |i| vec2(r.x + r.w * i as f32 / n as f32, y));
        let points = edge(r.y).chain(edge(r.bottom()).rev());
        let near = self.camera.see(r.center(), plane as f32).1;
        (points.map(|q| self.camera.see(q, plane as f32).0).collect(), near)
    }

    fn part(&self, p: &mut Painter, device: usize, q: &Part, signal: Option<usize>) {
        let (corners, k) = self.outline(q.at, q.plane);
        let bounds = corners.iter().fold(rect(corners[0].x, corners[0].y, 0.0, 0.0), |b, c| {
            Rect::from_points(vec2(b.x.min(c.x), b.y.min(c.y)), vec2(b.right().max(c.x), b.bottom().max(c.y)))
        });
        if !bounds.inset(-4.0).intersects(self.visible) {
            return;
        }
        let near = self.near(k);
        let hue = self.hue(device);
        let s = self.camera.zoom(k);
        let delay = q.at.x / TRAVEL;
        let level = self.trace(signal).map_or(0.0, |t| t.level(self.time - delay)) * self.on;
        let mid = self.camera.see(q.at.center(), q.plane as f32).0;
        match &q.thing {
            Thing::Frame(name) => {
                if q.at.w < RADIUS * 1.2 {
                    p.polygon(&corners, theme::PLATE_HI.alpha(0.16 * near));
                }
                p.closed_polyline(&corners, (0.8, theme::BONE_DIM.alpha(0.12 + 0.30 * near)));
                self.ticks(p, &corners, near);
                if s > 0.30 {
                    let st = theme::engraved().color(theme::BONE_DIM.alpha(0.25 + 0.5 * near));
                    p.text(corners[0].x + 7.0, corners[0].y + 14.0, name, &st);
                }
            }
            Thing::Chip(icon) => {
                p.polygon(&corners, theme::FILM.alpha(0.55));
                let edge = theme::BONE_DIM.mix(hue.base, level).alpha((0.28 + 0.5 * level) * (0.4 + 0.6 * near));
                p.with_glow(0.5 * level, |p| p.closed_polyline(&corners, (0.9, edge)));
                let c = theme::BONE_DIM.mix(hue.bright, level).alpha(0.4 + 0.6 * near);
                p.with_glow(0.5 * level, |p| p.icon(*icon, mid, (24.0 * s).max(7.0), c));
            }
            Thing::Knob(v) => {
                let r = q.at.w * 0.5 * s;
                let c = theme::BONE_DIM.alpha(0.20 + 0.35 * near);
                let (a0, a1) = (std::f32::consts::PI * 0.75, std::f32::consts::PI * 2.25);
                p.arc(mid, r, a0, a1, (0.7, c));
                let a = a0 + (a1 - a0) * v;
                p.arc(mid, r, a0, a, (1.2, hue.dim.alpha(0.4 + 0.5 * near)));
                p.line(mid + Vec2::polar(a, r * 0.35), mid + Vec2::polar(a, r * 0.85), (1.0, theme::BONE.alpha(0.3 + 0.5 * near)));
            }
            Thing::Dot => {
                p.disc(mid, q.at.w * 0.42 * s, theme::FILM.alpha(0.7), 0.8, theme::BONE_DIM.mix(hue.base, level).alpha(0.25 + 0.5 * near));
                p.with_glow(0.8 * level, |p| p.circle(mid, q.at.w * 0.15 * s, hue.base.alpha(0.2 + 0.8 * level)));
            }
            Thing::Port => {
                p.with_glow(level, |p| p.circle(mid, (3.0 * s).max(0.8), hue.base.alpha(0.3 + 0.7 * level)));
            }
            Thing::Board(c) => self.board(p, c, q, hue, level, near),
        }
    }

    /// Registration marks at the corners, as on an x-ray plate.
    fn ticks(&self, p: &mut Painter, c: &[Vec2], near: f32) {
        let n = c.len();
        for i in [0, n / 2 - 1, n / 2, n - 1] {
            let (a, b, d) = (c[i], c[(i + 1) % n], c[(i + n - 1) % n]);
            let color = theme::BONE.alpha(0.15 + 0.45 * near);
            for to in [b, d] {
                p.line(a, a + (to - a).normalized() * 6.0, (1.1, color));
            }
        }
    }

    fn wire(&self, p: &mut Painter, device: usize, w: &Wire, signal: Option<usize>) {
        let plane = w.plane as f32;
        let (a, near) = self.camera.see(w.from, plane);
        let (b, _) = self.camera.see(w.to, plane);
        if !Rect::from_points(a, b).inset(-30.0).intersects(self.visible) {
            return;
        }
        let hue = self.hue(device);
        let near = self.near(near);
        let reach = ((w.to.x - w.from.x).abs() * 0.5 + (w.to.y - w.from.y).abs() * 0.12).max(16.0);
        let (c1, c2) = (w.from + vec2(reach, 0.0), w.to - vec2(reach, 0.0));
        let at = |t: f32| cubic(w.from, c1, c2, w.to, t);
        let length = w.from.distance(w.to).max(1.0);
        let on_screen = a.distance(b);
        let Some(trace) = self.trace(signal).filter(|_| self.on > 0.0) else {
            let n = ((on_screen / 14.0) as usize).clamp(4, 24);
            let pts: Vec<Vec2> = (0..=n).map(|i| self.camera.see(at(i as f32 / n as f32), plane).0).collect();
            p.polyline(&pts, (0.7, hue.dim.alpha(0.22 + 0.38 * near)));
            return;
        };
        let fast = matches!(trace.shape, Shape::Fast(_));
        let n = ((on_screen / if fast { 4.0 } else { 9.0 }) as usize).clamp(6, 110);
        let mut pts = Vec::with_capacity(n + 1);
        let mut colors = Vec::with_capacity(n + 1);
        let mut peak = 0.0_f32;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let q = at(t);
            let x = w.from.x + length * t;
            let when = self.time - x / TRAVEL;
            let level = trace.level(when) * self.on;
            let free = smoothstep(0.0, 0.15, t) * smoothstep(1.0, 0.85, t);
            let off = if fast { trace.swing(when, x / WAVE - self.time * PACE) * level * 7.0 } else { 0.0 };
            let normal = (at((t + 0.02).min(1.0)) - at((t - 0.02).max(0.0))).normalized().perp();
            pts.push(self.camera.see(q + normal * (off * free), plane).0);
            peak = peak.max(level);
            let c = hue.dim.mix(hue.base, (level * 1.6).min(1.0)).mix(hue.bright, (level - 0.45).max(0.0) * 1.4);
            colors.push(c.alpha((0.30 + 0.70 * level) * (0.35 + 0.65 * near)));
        }
        let width = (if fast { 1.5 } else { 1.0 }) * (0.55 + 0.75 * near);
        p.with_glow((0.15 + peak) * (0.25 + 0.75 * near), |p| p.polyline_colored(&pts, &colors, width));
    }

    /// A schematic, simplified: what matters at this size is its shape.
    fn board(&self, p: &mut Painter, c: &Circuit, q: &Part, hue: Hue, level: f32, near: f32) {
        let b = xray::board(c);
        let place = |x: f32, y: f32| {
            let at = q.at.min() + vec2(x - b.x, y - b.y) * GRID;
            self.camera.see(at, q.plane as f32).0
        };
        let (corners, _) = self.outline(q.at, q.plane);
        p.polygon(&corners, theme::FILM.alpha(0.5));
        p.closed_polyline(&corners, (0.8, theme::BONE_DIM.alpha(0.15 + 0.3 * near)));
        let live: Color = hue.dim.mix(hue.base, level).alpha((0.45 + 0.55 * level) * (0.4 + 0.6 * near));
        p.with_glow(0.7 * level, |p| {
            for w in &c.wires {
                let pts: Vec<Vec2> = w.points.iter().map(|q| place(q[0] as f32, q[1] as f32)).collect();
                p.polyline(&pts, (1.0, live));
            }
        });
        let ink = theme::BONE.alpha(0.35 + 0.45 * near);
        for part in &c.parts {
            symbol(p, part, &place, ink);
        }
    }
}

fn symbol(p: &mut Painter, part: &innards_circuit::Part, place: &impl Fn(f32, f32) -> Vec2, ink: Color) {
    let ends = part.terminal_points();
    let at = |q: &[i32; 2]| place(q[0] as f32, q[1] as f32);
    let mid = place(part.at[0] as f32, part.at[1] as f32);
    let line = |p: &mut Painter, a: Vec2, b: Vec2| p.line(a, b, (0.9, ink));
    match (&part.kind, &ends[..]) {
        (PartKind::Resistor(_) | PartKind::Rheostat { .. } | PartKind::Pot { .. }, [a, .., b]) => {
            let (a, b) = (at(a), at(b));
            let n = (b - a).perp() * 0.16;
            let zig = [0.0, 0.2, 0.26, 0.38, 0.5, 0.62, 0.74, 0.8, 1.0].map(|t| (t, a.lerp(b, t)));
            let side = [0.0, 0.0, 1.0, -1.0, 1.0, -1.0, 1.0, 0.0, 0.0];
            let pts: Vec<Vec2> = zig.iter().zip(side).map(|((_, q), s)| *q + n * s).collect();
            p.polyline(&pts, (0.9, ink));
        }
        (PartKind::Capacitor(_), [a, b]) => {
            let (a, b) = (at(a), at(b));
            let n = (b - a).perp() * 0.24;
            for (from, t) in [(a, 0.44), (b, 0.56)] {
                let c = a.lerp(b, t);
                line(p, from, c);
                p.line(c - n, c + n, (1.2, ink));
            }
        }
        (PartKind::Diode(_), [a, b]) => {
            let (a, b) = (at(a), at(b));
            let n = (b - a).perp() * 0.2;
            let (u, v) = (a.lerp(b, 0.34), a.lerp(b, 0.66));
            line(p, a, b);
            p.polygon(&[u - n, u + n, v], ink);
            line(p, v - n, v + n);
        }
        (PartKind::Ground, [a]) => {
            let a = at(a);
            line(p, a, mid);
            for (i, w) in [0.9, 0.55, 0.2].iter().enumerate() {
                let y = i as f32 * 0.4;
                let c = [part.at[0] as f32, part.at[1] as f32 + y];
                line(p, place(c[0] - w, c[1]), place(c[0] + w, c[1]));
            }
        }
        _ => {
            for e in &ends {
                line(p, mid, at(e));
            }
            let r = mid.distance(place(part.at[0] as f32 + 0.9, part.at[1] as f32));
            p.disc(mid, r, theme::FILM.alpha(0.8), 0.9, ink);
        }
    }
}

