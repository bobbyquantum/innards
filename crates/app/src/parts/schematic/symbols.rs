//! The symbols, drawn in grid units around the part's centre. Leads and
//! bodies take the colour of the voltage on them, so a resistor shows the
//! voltage falling along it and a transistor lights up where it conducts.

use std::f32::consts::{PI, TAU};

use innards_circuit::model::DiodeKind;
use innards_circuit::{Part, PartKind};
use innards_ui::theme;
use innards_ui::{Color, Paint, Painter, Rect, Stroke, Vec2, vec2};

use super::board::GRID;

/// How to draw one part.
#[derive(Clone, Copy)]
pub struct Ink {
    /// Colour and glow of each terminal's voltage.
    pub pins: [(Color, f32); 4],
    /// Bodies without a voltage of their own.
    pub bone: Color,
    pub width: f32,
    /// Position of a pot, 0..1.
    pub turn: f32,
    /// How strongly it conducts, 0..1.
    pub light: f32,
    /// Charge of a capacitor, field of a coil, 0..1.
    pub field: f32,
    /// Dissipation, 0..1, 1 = too hot to touch.
    pub heat: f32,
    /// Running valves have a glowing heater.
    pub powered: bool,
}

impl Ink {
    /// One colour, no signal.
    pub fn plain(c: Color, width: f32) -> Ink {
        Ink { pins: [(c, 0.0); 4], bone: c, width, turn: 0.5, light: 0.0, field: 0.0, heat: 0.0, powered: false }
    }
}

type P = (f32, f32);

struct Pen<'a> {
    p: &'a mut Painter,
    part: &'a Part,
    at: Vec2,
    ink: Ink,
}

/// Half the length of a zigzag or coil body.
const BODY: f32 = 1.15;

fn zigzag() -> Vec<P> {
    let n = 6;
    let step = 2.0 * BODY / n as f32;
    let mut v = vec![(-BODY, 0.0)];
    v.extend((0..n).map(|i| (-BODY + step * (i as f32 + 0.5), if i % 2 == 0 { -0.42 } else { 0.42 })));
    v.push((BODY, 0.0));
    v
}

/// Where the light and the photoresistor stand in their common case.
const LAMP: f32 = -0.85;
const CELL: f32 = 0.9;

fn upright_zigzag() -> Vec<P> {
    zigzag().into_iter().map(|(x, y)| (CELL + 0.8 * y, 0.9 * x)).collect()
}

fn humps() -> Vec<P> {
    let r = BODY / 4.0;
    let hump = |i: usize| (0..=8).map(move |k| k as f32 / 8.0 * PI).map(move |a| (-BODY + r * (2.0 * i as f32 + 1.0) - r * a.cos(), -1.35 * r * a.sin()));
    (0..4).flat_map(hump).collect()
}

fn circle(c: P, r: f32) -> Vec<P> {
    (0..32).map(|i| i as f32 / 32.0 * TAU).map(|a| (c.0 + r * a.cos(), c.1 + r * a.sin())).collect()
}

/// Paths of the charges through a symbol: from the terminal inwards.
pub fn paths(kind: &PartKind, turn: f32) -> Vec<(usize, Vec<P>)> {
    use PartKind::*;
    let through = |mid: Vec<P>| {
        let mut v = vec![(-2.0, 0.0)];
        v.extend(mid);
        v.push((2.0, 0.0));
        vec![(0, v)]
    };
    match kind {
        Resistor(_) | Rheostat { .. } => through(zigzag()),
        Inductor(_) => through(humps()),
        Diode(_) => through(vec![]),
        Capacitor(_) => vec![(0, vec![(-2.0, 0.0), (-0.2, 0.0)]), (1, vec![(2.0, 0.0), (0.2, 0.0)])],
        Pot { .. } => {
            let x = wiper(turn);
            let (left, right): (Vec<P>, Vec<P>) = zigzag().into_iter().partition(|q| q.0 < x);
            let mut a = vec![(-2.0, 0.0)];
            a.extend(left);
            a.push((x, 0.0));
            let mut b = vec![(2.0, 0.0)];
            b.extend(right.into_iter().rev());
            b.push((x, 0.0));
            vec![(0, a), (2, b), (1, vec![(0.0, 2.0), (0.0, 1.25), (x, 1.25), (x, 0.45)])]
        }
        Npn(_) => vec![
            (0, vec![(-2.0, 0.0), (-0.45, 0.0)]),
            (1, vec![(1.0, -2.0), (1.0, -1.15), (-0.45, -0.35)]),
            (2, vec![(1.0, 2.0), (1.0, 1.15), (-0.45, 0.35)]),
        ],
        Pnp(_) => vec![
            (0, vec![(-2.0, 0.0), (-0.45, 0.0)]),
            (1, vec![(1.0, 2.0), (1.0, 1.15), (-0.45, 0.35)]),
            (2, vec![(1.0, -2.0), (1.0, -1.15), (-0.45, -0.35)]),
        ],
        Njf | Nmos => vec![
            (1, vec![(1.0, -2.0), (1.0, -0.65), (-0.3, -0.65), (-0.3, 0.0)]),
            (2, vec![(1.0, 2.0), (1.0, 0.65), (-0.3, 0.65), (-0.3, 0.0)]),
        ],
        Pmos => vec![
            (1, vec![(1.0, 2.0), (1.0, 0.65), (-0.3, 0.65), (-0.3, 0.0)]),
            (2, vec![(1.0, -2.0), (1.0, -0.65), (-0.3, -0.65), (-0.3, 0.0)]),
        ],
        Triode(_) => vec![
            (0, vec![(-2.0, 0.0), (-1.1, 0.0)]),
            (1, vec![(0.0, -3.0), (0.0, 0.7)]),
            (2, vec![(0.0, 3.0), (0.0, 2.3), (0.7, 2.3), (0.7, 0.8)]),
        ],
        OpAmp { .. } => vec![
            (0, vec![(-3.0, 1.0), (-2.0, 1.0)]),
            (1, vec![(-3.0, -1.0), (-2.0, -1.0)]),
            (2, vec![(3.0, 0.0), (2.0, 0.0)]),
        ],
        Ota { .. } => vec![(2, vec![(3.0, 0.0), (2.0, 0.0)]), (3, vec![(0.0, 3.0), (0.0, 1.0)])],
        Transformer { .. } => vec![
            (0, vec![(-2.0, -2.0), (-0.9, -2.0), (-0.9, 0.0)]),
            (1, vec![(-2.0, 2.0), (-0.9, 2.0), (-0.9, 0.0)]),
            (2, vec![(2.0, -2.0), (0.9, -2.0), (0.9, 0.0)]),
            (3, vec![(2.0, 2.0), (0.9, 2.0), (0.9, 0.0)]),
        ],
        Opto { .. } => {
            let mut cell = vec![(2.0, -2.0), (CELL, -2.0)];
            cell.extend(upright_zigzag());
            cell.extend([(CELL, 2.0), (2.0, 2.0)]);
            vec![(0, vec![(-2.0, -2.0), (LAMP, -2.0), (LAMP, 2.0), (-2.0, 2.0)]), (2, cell)]
        }
        Battery(_) => vec![(0, vec![(0.0, -2.0), (0.0, -0.5)]), (1, vec![(0.0, 2.0), (0.0, 0.5)])],
        Rail(_) => vec![(0, vec![(0.0, 1.0), (0.0, 0.0)])],
        Ground => vec![(0, vec![(0.0, -1.0), (0.0, 0.0)])],
        Input { .. } => vec![(0, vec![(2.0, 0.0), (0.6, 0.0)])],
        Output { .. } => vec![(0, vec![(-2.0, 0.0), (-0.6, 0.0)])],
    }
}

/// Where the wiper touches the body.
fn wiper(turn: f32) -> f32 {
    BODY * 0.86 * (1.0 - 2.0 * turn.clamp(0.0, 1.0))
}

/// Symbol coordinates to drawing units.
pub fn place(part: &Part, at: Vec2, (mut x, mut y): P) -> Vec2 {
    if part.flip {
        x = -x;
    }
    for _ in 0..part.rot % 4 {
        (x, y) = (-y, x);
    }
    at + vec2(x, y) * GRID
}

impl Pen<'_> {
    fn pt(&self, q: P) -> Vec2 {
        place(self.part, self.at, q)
    }
    fn pts(&self, v: &[P]) -> Vec<Vec2> {
        v.iter().map(|q| self.pt(*q)).collect()
    }
    fn line(&mut self, v: &[P], c: Color, w: f32) {
        let v = self.pts(v);
        self.p.polyline(&v, (w, c));
    }
    fn bone(&mut self, v: &[P]) {
        self.line(v, self.ink.bone, self.ink.width);
    }
    /// A lead in the colour of terminal `t`.
    fn lead(&mut self, t: usize, v: &[P]) {
        let (c, glow) = self.ink.pins[t];
        let v = self.pts(v);
        let w = self.ink.width;
        self.p.with_glow(glow, |p| p.polyline(&v, (w, c)));
    }
    /// A body along which the voltage falls from terminal `a` to `b`.
    fn fall(&mut self, a: usize, b: usize, v: &[P]) {
        let ((ca, ga), (cb, gb)) = (self.ink.pins[a], self.ink.pins[b]);
        let n = v.len().max(2) - 1;
        let colors: Vec<Color> = (0..=n).map(|i| ca.mix(cb, i as f32 / n as f32)).collect();
        let v = self.pts(v);
        let w = self.ink.width * 1.1;
        self.p.with_glow((ga + gb) / 2.0, |p| p.polyline_colored(&v, &colors, w));
    }
    fn fill(&mut self, v: &[P], c: Color) {
        let v = self.pts(v);
        self.p.polygon(&v, c);
    }
    /// Light around `q` reaching `r`.
    fn halo(&mut self, q: P, r: f32, c: Color, k: f32) {
        if k > 0.01 {
            let at = self.pt(q);
            let r = r * GRID;
            let paint = Paint::radial(c.alpha(k), c.alpha(0.0), r);
            self.p.with_additive(|p| p.circle(at, r, paint));
        }
    }
    fn arrow(&mut self, from: P, tip: P, size: f32, c: Color) {
        let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
        let l = dx.hypot(dy).max(1e-3);
        let (dx, dy) = (dx / l * size, dy / l * size);
        let back = (tip.0 - dx, tip.1 - dy);
        let side = 0.55;
        self.fill(&[tip, (back.0 - dy * side, back.1 + dx * side), (back.0 + dy * side, back.1 - dx * side)], c);
    }
    /// The glass or case around a device.
    fn case(&mut self, c: P, r: f32) {
        let at = self.pt(c);
        let bone = self.ink.bone;
        self.p.circle(at, r * GRID, theme::PLATE.mix(EMBER, 0.14 * self.ink.heat).alpha(0.8));
        self.p.ring(at, r * GRID, self.ink.width * 0.55, bone.alpha(0.42));
    }
}

/// Hot things.
pub const EMBER: Color = innards_ui::rgb(0xFF7A2E);

pub fn draw(p: &mut Painter, part: &Part, at: Vec2, ink: Ink) {
    let mut pen = Pen { p, part, at, ink };
    let q = &mut pen;
    if ink.heat > 0.02 {
        let r = if matches!(part.kind, PartKind::Triode(_)) { 3.2 } else { 2.3 };
        q.halo((0.0, 0.0), r, EMBER, 0.55 * ink.heat);
    }
    use PartKind::*;
    match &part.kind {
        Resistor(_) => {
            q.lead(0, &[(-2.0, 0.0), (-BODY, 0.0)]);
            q.lead(1, &[(2.0, 0.0), (BODY, 0.0)]);
            q.fall(0, 1, &zigzag());
        }
        Rheostat { .. } => {
            q.lead(0, &[(-2.0, 0.0), (-BODY, 0.0)]);
            q.lead(1, &[(2.0, 0.0), (BODY, 0.0)]);
            q.fall(0, 1, &zigzag());
            let x = -0.3 + 0.9 * ink.turn;
            q.bone(&[(-0.75, 0.85), (x + 0.2, -0.85)]);
            q.arrow((-0.75, 0.85), (x + 0.32, -1.05), 0.42, ink.bone);
        }
        Pot { .. } => pot(q),
        Capacitor(_) => {
            let k = ink.field;
            q.halo((0.0, 0.0), 1.1, ink.pins[0].0.mix(ink.pins[1].0, 0.5), 0.5 * k);
            for (t, x) in [(0, -0.2), (1, 0.2)] {
                q.lead(t, &[(x * 10.0, 0.0), (x, 0.0)]);
                let (c, glow) = ink.pins[t];
                let v = q.pts(&[(x, -0.75), (x, 0.75)]);
                q.p.with_glow(glow + 0.5 * k, |p| p.polyline(&v, Stroke::new(ink.width * 1.5, c).butt()));
            }
        }
        Inductor(_) => {
            q.halo((0.0, -0.1), 1.9, ink.pins[0].0, 0.4 * ink.field);
            q.lead(0, &[(-2.0, 0.0), (-BODY, 0.0)]);
            q.lead(1, &[(2.0, 0.0), (BODY, 0.0)]);
            q.fall(0, 1, &humps());
        }
        Diode(kind) => diode(q, *kind),
        Npn(_) => bipolar(q, 1.0),
        Pnp(_) => bipolar(q, -1.0),
        Njf => fet(q, 1.0, true),
        Nmos => fet(q, 1.0, false),
        Pmos => fet(q, -1.0, false),
        Triode(_) => triode(q),
        OpAmp { .. } => {
            amplifier(q);
            q.lead(2, &[(3.0, 0.0), (2.2, 0.0)]);
        }
        Ota { .. } => {
            amplifier(q);
            q.lead(2, &[(3.0, 0.0), (2.2, 0.0)]);
            q.lead(3, &[(0.0, 3.0), (0.0, 0.95)]);
            for x in [0.55, 0.95] {
                let v = circle((x, 0.0), 0.34);
                let v = q.pts(&v);
                q.p.closed_polyline(&v, (ink.width * 0.7, ink.bone.alpha(0.8)));
            }
        }
        Transformer { .. } => transformer(q),
        Opto { .. } => opto(q),
        Battery(_) => {
            q.lead(0, &[(0.0, -2.0), (0.0, -0.45)]);
            q.lead(1, &[(0.0, 2.0), (0.0, 0.45)]);
            for (y, w, t) in [(-0.45, 0.8, 0), (-0.15, 0.4, 0), (0.15, 0.8, 1), (0.45, 0.4, 1)] {
                let c = ink.pins[t].0;
                q.line(&[(-w, y), (w, y)], c, ink.width * 1.2);
            }
            q.line(&[(0.75, -0.95), (0.75, -1.35)], ink.bone, ink.width * 0.7);
            q.line(&[(0.55, -1.15), (0.95, -1.15)], ink.bone, ink.width * 0.7);
        }
        Rail(_) => {
            q.lead(0, &[(0.0, 1.0), (0.0, 0.15)]);
            let (c, glow) = ink.pins[0];
            let v = q.pts(&[(-0.75, 0.15), (0.75, 0.15)]);
            q.p.with_glow(glow, |p| p.polyline(&v, (ink.width * 1.8, c)));
        }
        Ground => {
            q.lead(0, &[(0.0, -1.0), (0.0, 0.0)]);
            for (y, w) in [(0.0, 0.8), (0.32, 0.5), (0.64, 0.2)] {
                q.line(&[(-w, y), (w, y)], ink.pins[0].0, ink.width * 1.1);
            }
        }
        Input { .. } => socket(q, 1.0),
        Output { .. } => socket(q, -1.0),
    }
}

fn pot(q: &mut Pen) {
    let ink = q.ink;
    q.lead(0, &[(-2.0, 0.0), (-BODY, 0.0)]);
    q.lead(2, &[(2.0, 0.0), (BODY, 0.0)]);
    q.fall(0, 2, &zigzag());
    let x = wiper(ink.turn);
    q.lead(1, &[(0.0, 2.0), (0.0, 1.25), (x, 1.25), (x, 0.8)]);
    q.arrow((x, 1.25), (x, 0.42), 0.5, ink.pins[1].0);
}

fn diode(q: &mut Pen, kind: DiodeKind) {
    let ink = q.ink;
    let led = kind == DiodeKind::RedLed;
    let shine = if led { theme::HOT } else { ink.pins[0].0 };
    q.halo((0.0, 0.0), if led { 2.6 } else { 1.5 }, shine, ink.light * if led { 0.95 } else { 0.55 });
    q.lead(0, &[(-2.0, 0.0), (-0.55, 0.0)]);
    q.lead(1, &[(2.0, 0.0), (0.5, 0.0)]);
    let body = [(-0.55, -0.62), (0.5, 0.0), (-0.55, 0.62)];
    let tint = theme::PLATE.mix(shine, 0.12 + 0.75 * ink.light);
    q.fill(&body, tint);
    let v = q.pts(&body);
    q.p.closed_polyline(&v, (ink.width, ink.bone));
    let bar: &[P] = match kind {
        DiodeKind::Zener5V1 => &[(0.25, -0.85), (0.5, -0.65), (0.5, 0.65), (0.75, 0.85)],
        DiodeKind::Schottky => &[(0.25, -0.42), (0.25, -0.65), (0.5, -0.65), (0.5, 0.65), (0.75, 0.65), (0.75, 0.42)],
        _ => &[(0.5, -0.65), (0.5, 0.65)],
    };
    q.line(bar, ink.bone, ink.width * 1.25);
    if led {
        for x in [-0.15, 0.35] {
            let (from, to) = ((x, -0.85), (x + 0.45, -1.4));
            q.line(&[from, to], theme::HOT, ink.width * 0.7);
            q.arrow(from, to, 0.3, theme::HOT);
        }
    }
}

/// `up` is 1 for NPN (collector on top), −1 for PNP.
fn bipolar(q: &mut Pen, up: f32) {
    let ink = q.ink;
    q.case((0.15, 0.0), 1.5);
    // The stream past the base: as wide as it is strong.
    let stream = [(0.86, -1.05), (-0.3, -0.45), (-0.3, 0.45), (0.86, 1.05)];
    let v = q.pts(&stream);
    let c = ink.pins[1].0;
    q.halo((0.1, 0.0), 1.45, c, 0.4 * ink.light);
    // Soft at the edges: thin streams within wide ones.
    for k in [1.0, 0.66, 0.33] {
        let stroke = Stroke::new(GRID * k * (0.1 + 0.6 * ink.light), c.alpha(0.2 * ink.light)).butt();
        q.p.with_additive(|p| p.bezier(v[0], v[1], v[2], v[3], stroke));
    }
    q.lead(0, &[(-2.0, 0.0), (-0.45, 0.0)]);
    let (cg, bone) = (ink.pins[0].1, ink.bone);
    let bar = q.pts(&[(-0.45, -0.85), (-0.45, 0.85)]);
    q.p.with_glow(cg * 0.6, |p| p.polyline(&bar, Stroke::new(ink.width * 1.9, bone).butt()));
    q.lead(1, &[(1.0, -2.0 * up), (1.0, -1.15 * up), (-0.45, -0.35 * up)]);
    q.lead(2, &[(1.0, 2.0 * up), (1.0, 1.15 * up), (-0.45, 0.35 * up)]);
    let c = ink.pins[2].0;
    if up > 0.0 {
        q.arrow((-0.45, 0.35), (0.72, 0.995), 0.58, c);
    } else {
        q.arrow((1.0, -1.15), (-0.12, -0.53), 0.58, c);
    }
}

/// `up` is 1 with the drain on top.
fn fet(q: &mut Pen, up: f32, junction: bool) {
    let ink = q.ink;
    q.case((0.1, 0.0), 1.5);
    let c = ink.pins[1].0;
    q.halo((0.1, 0.0), 1.45, c, 0.35 * ink.light);
    let open = q.pts(&[(-0.3, -0.65), (-0.3, 0.65)]);
    let w = GRID * (0.1 + 0.6 * ink.light);
    q.p.with_additive(|p| p.polyline(&open, (w, c.alpha(0.5 * ink.light))));
    q.lead(1, &[(1.0, -2.0 * up), (1.0, -0.65 * up), (-0.3, -0.65 * up)]);
    q.lead(2, &[(1.0, 2.0 * up), (1.0, 0.65 * up), (-0.3, 0.65 * up)]);
    let (g, bone) = (ink.pins[0].0, ink.bone);
    if junction {
        q.line(&[(-0.3, -0.95), (-0.3, 0.95)], bone, ink.width * 1.8);
        q.lead(0, &[(-2.0, 0.0), (-0.6, 0.0)]);
        q.arrow((-2.0, 0.0), (-0.36, 0.0), 0.55, g);
        return;
    }
    q.lead(0, &[(-2.0, 0.0), (-0.7, 0.0)]);
    q.lead(0, &[(-0.7, -0.75), (-0.7, 0.75)]);
    for (a, b) in [(-0.95, -0.4), (-0.25, 0.25), (0.4, 0.95)] {
        q.line(&[(-0.3, a), (-0.3, b)], bone, ink.width * 1.8);
    }
    q.line(&[(-0.3, 0.0), (0.55, 0.0), (0.55, 0.65 * up)], ink.pins[2].0, ink.width * 0.8);
    if up > 0.0 {
        q.arrow((1.0, 0.0), (-0.22, 0.0), 0.5, bone);
    } else {
        q.arrow((-0.3, 0.0), (0.4, 0.0), 0.5, bone);
    }
}

fn triode(q: &mut Pen) {
    let ink = q.ink;
    if ink.powered {
        q.halo((0.0, 1.2), 2.1, EMBER, 0.42);
    }
    q.case((0.0, 0.0), 1.95);
    // The cloud of electrons between cathode and plate.
    let c = ink.pins[1].0;
    let w = 1.4 * (0.25 + 0.75 * ink.light);
    let cloud = q.pts(&[(-w / 2.0, 0.72), (-w / 2.0 * 0.8, -0.95), (w / 2.0 * 0.8, -0.95), (w / 2.0, 0.72)]);
    q.p.with_additive(|p| p.polygon(&cloud, c.alpha(0.3 * ink.light)));
    q.lead(1, &[(0.0, -3.0), (0.0, -1.0)]);
    let (pc, pg) = ink.pins[1];
    let plate = q.pts(&[(-0.95, -1.0), (0.95, -1.0)]);
    q.p.with_glow(pg, |p| p.polyline(&plate, (ink.width * 2.0, pc)));
    q.lead(0, &[(-2.0, 0.0), (-1.1, 0.0)]);
    let (gc, gg) = ink.pins[0];
    let grid = q.pts(&[(-1.1, 0.0), (1.1, 0.0)]);
    let dash = Stroke::new(ink.width * 1.2, gc).dashed(0.3 * GRID, 0.22 * GRID);
    q.p.with_glow(gg, |p| p.polyline(&grid, dash));
    q.lead(2, &[(0.0, 3.0), (0.0, 2.3), (0.7, 2.3), (0.7, 0.8), (-0.7, 0.8), (-0.7, 1.05)]);
    let wire = q.pts(&[(-0.28, 1.62), (0.0, 1.08), (0.28, 1.62)]);
    let (color, glow) = if ink.powered { (innards_ui::rgb(0xFFB066), 1.6) } else { (ink.bone.alpha(0.5), 0.0) };
    q.p.with_glow(glow, |p| p.polyline(&wire, (ink.width, color)));
}

fn amplifier(q: &mut Pen) {
    let ink = q.ink;
    let body = [(-2.0, -1.95), (2.2, 0.0), (-2.0, 1.95)];
    q.fill(&body, theme::PLATE);
    let glow = ink.pins[2].0.alpha(0.05 + 0.12 * ink.light);
    q.fill(&body, glow);
    let v = q.pts(&body);
    q.p.closed_polyline(&v, (ink.width, ink.bone));
    q.lead(0, &[(-3.0, 1.0), (-2.0, 1.0)]);
    q.lead(1, &[(-3.0, -1.0), (-2.0, -1.0)]);
    let w = ink.width * 0.8;
    q.line(&[(-1.7, 1.0), (-1.2, 1.0)], ink.bone, w);
    q.line(&[(-1.45, 0.75), (-1.45, 1.25)], ink.bone, w);
    q.line(&[(-1.7, -1.0), (-1.2, -1.0)], ink.bone, w);
}

fn transformer(q: &mut Pen) {
    let ink = q.ink;
    q.halo((0.0, 0.0), 2.0, ink.pins[0].0, 0.3 * ink.field);
    for (side, a, b) in [(-1.0, 0, 1), (1.0, 2, 3)] {
        q.lead(a, &[(2.0 * side, -2.0), (0.9 * side, -2.0), (0.9 * side, -1.5)]);
        q.lead(b, &[(2.0 * side, 2.0), (0.9 * side, 2.0), (0.9 * side, 1.5)]);
        let coil: Vec<P> = humps().into_iter().map(|(x, y)| ((0.9 + y * 1.2) * side, x * 1.5 / BODY)).collect();
        q.fall(a, b, &coil);
        q.line(&[(0.14 * side, -1.5), (0.14 * side, 1.5)], ink.bone, ink.width * 0.8);
    }
}

/// A light-emitting diode shining on a resistor, in one dark case.
fn opto(q: &mut Pen) {
    let ink = q.ink;
    let (w, h, r) = (1.6, 1.6, 0.45);
    let corners = [(w - r, h - r, 0.0), (r - w, h - r, 0.25), (r - w, r - h, 0.5), (w - r, r - h, 0.75)];
    let case: Vec<P> = corners
        .into_iter()
        .flat_map(|(x, y, from)| (0..=6).map(move |i| (from + i as f32 / 24.0) * TAU).map(move |a| (x + r * a.cos(), y + r * a.sin())))
        .collect();
    q.fill(&case, theme::PLATE.mix(EMBER, 0.14 * ink.heat).alpha(0.85));
    q.halo((LAMP, 0.0), 1.9, theme::HOT, 0.95 * ink.light);
    let v = q.pts(&case);
    q.p.closed_polyline(&v, (ink.width * 0.55, ink.bone.alpha(0.42)));
    q.lead(0, &[(-2.0, -2.0), (LAMP, -2.0), (LAMP, -0.4)]);
    q.lead(1, &[(-2.0, 2.0), (LAMP, 2.0), (LAMP, 0.4)]);
    let body = [(LAMP - 0.45, -0.4), (LAMP + 0.45, -0.4), (LAMP, 0.4)];
    q.fill(&body, theme::PLATE.mix(theme::HOT, 0.12 + 0.75 * ink.light));
    let v = q.pts(&body);
    q.p.closed_polyline(&v, (ink.width, ink.bone));
    q.line(&[(LAMP - 0.45, 0.4), (LAMP + 0.45, 0.4)], ink.bone, ink.width * 1.25);
    for y in [-0.15, 0.4] {
        let (from, to) = ((-0.25, y), (0.4, y - 0.25));
        q.line(&[from, to], theme::HOT, ink.width * 0.7);
        q.arrow(from, to, 0.3, theme::HOT);
    }
    let zigzag = upright_zigzag();
    let (top, bottom) = (zigzag[0], zigzag[zigzag.len() - 1]);
    q.lead(2, &[(2.0, -2.0), (CELL, -2.0), top]);
    q.lead(3, &[(2.0, 2.0), (CELL, 2.0), bottom]);
    q.fall(2, 3, &zigzag);
}

/// Input (`side` 1: signal leaves to the right) or output.
fn socket(q: &mut Pen, side: f32) {
    let ink = q.ink;
    q.lead(0, &[(2.0 * side, 0.0), (0.62 * side, 0.0)]);
    let at = q.pt((0.0, 0.0));
    let (c, glow) = ink.pins[0];
    q.p.disc(at, 0.62 * GRID, theme::FILM, ink.width, ink.bone);
    q.p.with_glow(glow + ink.light, |p| p.circle(at, 0.26 * GRID, c));
    let x = 1.25 * side;
    q.arrow((x - 0.5, 0.0), (x + 0.28, 0.0), 0.5, c);
}

/// A symbol fitted into `r`, for buttons.
pub fn icon(p: &mut Painter, kind: &PartKind, r: Rect, c: Color) {
    let part = Part { id: 0, label: String::new(), kind: kind.clone(), at: [0, 0], rot: 0, flip: false };
    let (mut lo, mut hi) = (super::board::body(&part).min(), super::board::body(&part).max());
    for t in part.terminal_points() {
        let t = super::board::world(t);
        lo = vec2(lo.x.min(t.x), lo.y.min(t.y));
        hi = vec2(hi.x.max(t.x), hi.y.max(t.y));
    }
    let b = Rect::from_points(lo, hi);
    let k = (r.w / b.w).min(r.h / b.h).min(0.62);
    let t = innards_ui::Transform { offset: r.center() - b.center() * k, scale: k };
    p.with_transform(t, |p| draw(p, &part, Vec2::ZERO, Ink { powered: false, ..Ink::plain(c, 1.25 / k) }));
}
