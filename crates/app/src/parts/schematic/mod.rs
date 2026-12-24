//! Schematics that are alive: wires take colour and glow from their
//! voltage, charges move along them with the real current, parts that
//! dissipate get hot.
//!
//! Other views use [`draw`]. The bench keeps a [`Board`], [`Moment`] and
//! [`Motion`] itself and calls [`paint`].

pub mod board;
pub mod symbols;
pub mod tidy;
pub mod value;

use std::hash::{Hash, Hasher};

use innards_circuit::{Circuit, PartKind};
use innards_ui::theme::{self, Hue};
use innards_ui::{Align, Color, Painter, Rect, Transform, Ui, Vec2};

pub use board::{Board, GRID, grid, world};
use symbols::Ink;

/// How much to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Detail {
    /// Lines only, for tiny pictures.
    Sketch,
    /// Symbols with moving charges.
    Parts,
    /// With names and values.
    Full,
}

/// The electrical state of a circuit at one time.
#[derive(Clone, Debug, Default)]
pub struct Moment {
    /// Voltage of every net.
    pub volts: Vec<f32>,
    /// How far it swings around that, if known.
    pub swing: Vec<f32>,
    /// Current into every terminal, flat.
    pub amps: Vec<f32>,
    /// Position of every pot, by part; empty: as drawn.
    pub turns: Vec<f32>,
}

impl Moment {
    /// Average the raw telemetry of a running circuit (`Host::read_watch`;
    /// layout in `innards_engine::chip`) into this one.
    pub fn follow(&mut self, b: &Board, raw: &[f32], dt: f32) {
        let (nets, parts, pins) = (b.source.1, b.circuit.parts.len(), b.terminals());
        if raw.len() < 2 * nets + parts + pins {
            return;
        }
        let from = |start: usize| b.source.0.iter().map(move |n| raw[start + n]);
        let amps = &raw[2 * nets + parts..][..pins];
        if self.volts.len() != b.nets.count || self.amps.len() != pins {
            (self.volts, self.amps) = (from(0).collect(), amps.to_vec());
        }
        let k = 1.0 - (-dt / 0.08).exp();
        self.volts.iter_mut().zip(from(0)).for_each(|(x, t)| *x += (t - *x) * k);
        self.amps.iter_mut().zip(amps).for_each(|(x, t)| *x += (t - *x) * k);
        self.swing = from(nets + parts).zip(&self.volts).map(|(p, v)| (p - v.abs()).max(0.0)).collect();
    }

    /// The largest voltage anywhere.
    pub fn top(&self) -> f32 {
        let swing = self.swing.iter().copied().chain(std::iter::repeat(0.0));
        self.volts.iter().zip(swing).fold(0.3, |m, (v, s)| m.max(v.abs() + s))
    }

    pub fn fits(&self, b: &Board) -> bool {
        self.volts.len() >= b.nets.count && self.amps.len() >= b.terminals()
    }

    /// Voltages, currents into the terminals of part `i`.
    pub fn part<'a>(&'a self, b: &'a Board, i: usize) -> impl Iterator<Item = (f32, f32)> + 'a {
        let nets = b.nets.terminals[i].iter();
        nets.enumerate().map(move |(t, n)| (self.volts[*n], self.amps[b.offsets[i] + t]))
    }

    /// Power part `i` turns into heat (negative: it delivers power).
    pub fn power(&self, b: &Board, i: usize) -> f32 {
        self.part(b, i).map(|(v, a)| v * a).sum()
    }
}

/// What builds up over time: charges on their way, heat, the voltage scale.
#[derive(Clone, Debug, Default)]
pub struct Motion {
    along: Vec<f32>,
    pins: Vec<f32>,
    grounds: Vec<f32>,
    pub heat: Vec<f32>,
    /// The largest voltage around: the end of the colour scale.
    pub scale: f32,
    /// Where the scale should end, if known; else it follows the peaks.
    pub limit: Option<f32>,
    /// The fastest charge, pixels per second.
    pub fastest: f32,
}

/// Pixels per second for a current: a microamp creeps, ten milliamps run.
fn speed(amps: f32) -> f32 {
    amps.signum() * 14.0 * (1.0 + amps.abs() / 3e-7).log10()
}

fn sum(mix: &[(usize, f32)], amps: &[f32]) -> f32 {
    mix.iter().map(|(t, w)| amps[*t] * w).sum()
}

impl Motion {
    pub fn advance(&mut self, b: &Board, m: &Moment, dt: f32) {
        if !m.fits(b) {
            return;
        }
        self.along.resize(b.branches.len(), 0.0);
        self.pins.resize(b.terminals(), 0.0);
        self.grounds.resize(b.grounds.len(), 0.0);
        self.heat.resize(b.circuit.parts.len(), 0.0);
        self.fastest = 0.0;
        let mut go = |x: &mut f32, amps: f32| {
            let v = speed(amps);
            self.fastest = self.fastest.max(v.abs());
            *x = (*x + v * dt).rem_euclid(SPACING);
        };
        for (x, br) in self.along.iter_mut().zip(&b.branches) {
            go(x, sum(&br.flow, &m.amps));
        }
        for (x, a) in self.pins.iter_mut().zip(&m.amps) {
            go(x, *a);
        }
        for (x, g) in self.grounds.iter_mut().zip(&b.grounds) {
            go(x, sum(&g.1, &m.amps));
        }
        let k = 1.0 - (-dt / 0.5).exp();
        for (i, h) in self.heat.iter_mut().enumerate() {
            let sources = matches!(b.circuit.parts[i].kind, PartKind::Rail(_) | PartKind::Battery(_) | PartKind::Input { .. });
            let watts = if sources { 0.0 } else { m.power(b, i).max(0.0) };
            *h += (warmth(watts) - *h) * k;
        }
        let top = self.limit.unwrap_or_else(|| m.top());
        self.scale = if top > self.scale { top } else { self.scale + (top - self.scale) * (1.0 - (-dt / 1.5).exp()) };
    }

    /// Something visibly moves.
    pub fn alive(&self) -> bool {
        self.fastest > 0.6
    }
}

/// 0 at a milliwatt, 1 at a quarter of a watt, where small parts burn.
pub fn warmth(watts: f32) -> f32 {
    ((watts / 1e-3).max(1e-6).log10() / 2.4).clamp(0.0, 1.25)
}

const SPACING: f32 = 13.0;

/// Positive voltages are warm, negative ones cold, ground is grey.
pub fn positive() -> Hue {
    theme::hue(0.215)
}
pub fn negative() -> Hue {
    theme::hue(0.635)
}

/// Colour and glow of a voltage on a scale that ends at `scale` volts.
pub fn volt_color(v: f32, scale: f32) -> (Color, f32) {
    let m = (v.abs() / scale.max(1e-6)).min(1.0).powf(0.42);
    let hue = if v >= 0.0 { positive() } else { negative() };
    let rest = theme::BONE_FAINT.mix(theme::BONE_DIM, 0.35);
    let c = if m < 0.6 { rest.mix(hue.base, m / 0.6) } else { hue.base.mix(hue.bright, (m - 0.6) * 0.9) };
    (c, 0.85 * m * m)
}

/// Settings of [`paint`].
pub struct Style<'a> {
    pub detail: Detail,
    /// Net to emphasise.
    pub net: Option<usize>,
    /// Parts to fade or mark; by index.
    pub part_alpha: &'a dyn Fn(usize) -> f32,
    /// Leave out the lettering of this part (it is being edited).
    pub hide_label: Option<usize>,
}

impl Default for Style<'_> {
    fn default() -> Self {
        Style { detail: Detail::Full, net: None, part_alpha: &|_| 1.0, hide_label: None }
    }
}

/// A board so small that only its outline can be told: hairlines for the
/// wires, dots for the parts. `px` is the size of a pixel.
fn speck(p: &mut Painter, b: &Board, px: f32, ink: Color) {
    for br in &b.branches {
        p.polyline(&br.points, (0.8 * px, ink));
    }
    for [from, to] in &b.stubs {
        p.line(*from, *to, (0.8 * px, ink));
    }
    // Too small for symbols: every part is a block on the line.
    for part in b.circuit.parts.iter().filter(|p| !matches!(p.kind, PartKind::Ground)) {
        let r = board::body(part);
        if r.w.min(r.h) > 1.5 * px {
            p.plate(r, 1.0 * px, theme::PLATE, 0.8 * px, theme::BONE.alpha(0.75));
        } else {
            p.circle(world(part.at), 0.75 * px, theme::BONE.alpha(0.8));
        }
    }
}

/// Draw a board in its own units; the caller sets the transform.
pub fn paint(p: &mut Painter, b: &Board, now: Option<(&Moment, &Motion)>, s: &Style) {
    let now = now.filter(|(m, _)| m.fits(b));
    let zoom = p.to_window().scale;
    let width = 1.5f32.max(1.0 / zoom);
    let still = theme::BONE_DIM.mix(theme::BONE_FAINT, 0.3);
    let color = |net: usize| match now {
        Some((m, t)) => {
            let swing = m.swing.get(net).copied().unwrap_or(0.0);
            let (c, glow) = volt_color(m.volts[net], t.scale);
            let (lit, more) = volt_color(m.volts[net].signum() * (m.volts[net].abs() + swing), t.scale);
            (c.mix(lit, 0.6), glow.max(more * 0.9))
        }
        None => (still, 0.0),
    };
    if s.detail == Detail::Sketch && zoom < 0.16 {
        return speck(p, b, 1.0 / zoom, still);
    }
    if let Some(n) = s.net {
        for br in b.branches.iter().filter(|b| b.net == n) {
            p.polyline(&br.points, (width + 7.0 / zoom.max(1.0), theme::BONE.alpha(0.13)));
        }
    }
    for br in &b.branches {
        let (c, glow) = color(br.net);
        p.with_glow(glow, |p| p.polyline(&br.points, (width, c)));
    }
    let moving = s.detail > Detail::Sketch && zoom > 0.4;
    if let Some((m, t)) = now.filter(|_| moving) {
        for (br, at) in b.branches.iter().zip(&t.along) {
            charges(p, &br.points, *at, sum(&br.flow, &m.amps), color(br.net).0);
        }
    }
    for (at, net) in &b.junctions {
        let (c, glow) = color(*net);
        p.with_glow(glow, |p| p.circle(*at, 1.9 * width, c));
    }
    for at in &b.loose {
        p.disc(*at, 3.0, theme::FILM, 1.0, theme::WARN);
    }
    let powered = b.circuit.parts.iter().any(|p| matches!(p.kind, PartKind::Rail(_) | PartKind::Battery(_)));
    for (i, part) in b.circuit.parts.iter().enumerate() {
        let alpha = (s.part_alpha)(i);
        let mut ink = Ink::plain(if now.is_some() { theme::BONE.alpha(0.82) } else { theme::BONE.alpha(0.7) }, width);
        ink.powered = powered;
        for (t, n) in b.nets.terminals[i].iter().enumerate() {
            ink.pins[t] = color(*n);
        }
        ink.turn = turn(&part.kind);
        if let Some((m, t)) = now {
            ink.turn = m.turns.get(i).copied().unwrap_or(ink.turn);
            ink.heat = t.heat.get(i).copied().unwrap_or(0.0);
            (ink.light, ink.field) = activity(&part.kind, b, m, i, t.scale);
        }
        let at = world(part.at);
        p.with_opacity(alpha, |p| symbols::draw(p, part, at, ink));
        if let Some((m, t)) = now.filter(|_| moving) {
            for (pin, path) in symbols::paths(&part.kind, ink.turn) {
                let path: Vec<Vec2> = path.iter().map(|q| symbols::place(part, at, *q)).collect();
                let k = b.offsets[i] + pin;
                let (amps, phase) = match b.grounds.iter().position(|g| g.0 == i) {
                    Some(g) => (sum(&b.grounds[g].1, &m.amps), t.grounds[g]),
                    None => (m.amps[k], t.pins[k]),
                };
                p.with_opacity(alpha, |p| charges(p, &path, phase, amps, ink.pins[pin].0));
            }
        }
    }
    if s.detail == Detail::Full && zoom > 0.42 {
        for (i, l) in b.labels.iter().enumerate() {
            if let Some(l) = l.as_ref().filter(|_| s.hide_label != Some(i)) {
                p.with_opacity((s.part_alpha)(i), |p| lettering(p, l, b.text));
            }
        }
    }
}

pub fn turn(k: &PartKind) -> f32 {
    match k {
        PartKind::Pot { set, .. } | PartKind::Rheostat { set, .. } => *set as f32,
        _ => 0.5,
    }
}

/// How strongly a part conducts, and how strong its field is, 0..1.
fn activity(k: &PartKind, b: &Board, m: &Moment, i: usize, scale: f32) -> (f32, f32) {
    use PartKind::*;
    let v: Vec<(f32, f32)> = m.part(b, i).collect();
    let flow = |amps: f32| ((amps.abs() / 1e-6).max(1.0).log10() / 4.0).min(1.0);
    match k {
        Opto { .. } => (if v[0].0 > v[1].0 { flow(v[0].1) } else { 0.0 }, 0.0),
        Diode(_) => (if v[0].0 > v[1].0 { flow(v[0].1) } else { flow(v[0].1) * 0.7 }, 0.0),
        Npn(_) | Pnp(_) | Njf | Nmos | Pmos | Triode(_) | OpAmp { .. } | Ota { .. } => (flow(v[1].1.abs().max(v.get(2).map_or(0.0, |x| x.1.abs()))), 0.0),
        Capacitor(_) => (0.0, ((v[0].0 - v[1].0).abs() / scale).min(1.0).sqrt()),
        Inductor(_) | Transformer { .. } => (0.0, flow(v[0].1)),
        Input { .. } | Output { .. } => ((v[0].0.abs() / scale).min(1.0).sqrt(), 0.0),
        _ => (0.0, 0.0),
    }
}

/// Moving dots along a path; `phase` is how far they have come.
fn charges(p: &mut Painter, path: &[Vec2], phase: f32, amps: f32, c: Color) {
    let strength = (1.0 + amps.abs() / 1e-7).log10();
    let alpha = ((strength - 0.2) * 0.42).clamp(0.0, 1.0);
    if alpha <= 0.02 {
        return;
    }
    let r = 0.7 + 0.2 * strength;
    let c = c.mix(Color::WHITE, 0.72).alpha(alpha);
    let mut next = phase;
    p.with_glow(0.55 * alpha, |p| {
        for s in path.windows(2) {
            let len = s[0].distance(s[1]);
            while next < len {
                p.circle(s[0].lerp(s[1], next / len), r, c);
                next += SPACING;
            }
            next -= len;
        }
    });
}

fn lettering(p: &mut Painter, l: &board::Label, size: f32) {
    p.text_in(l.name_at.inset_xy(-1.0, 0.0), Align::Center, &l.name, &board::name_style(size));
    p.text_in(l.value_at.inset_xy(-1.0, 0.0), Align::Center, &l.value, &board::value_style(size));
}

/// A fingerprint that changes when the drawing does, or the way the circuit
/// works.
pub fn fingerprint(c: &Circuit) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in &c.parts {
        (p.id, &p.label, p.at, p.rot, p.flip, std::mem::discriminant(&p.kind)).hash(&mut h);
        // Every kind by name, so that a new one isn't forgotten here.
        use PartKind::*;
        let mut numbers = |a: f64, b: f64| (a.to_bits(), b.to_bits()).hash(&mut h);
        match &p.kind {
            Resistor(v) | Capacitor(v) | Inductor(v) | Battery(v) | Rail(v) => numbers(*v, 0.0),
            OpAmp { rail: v } | Transformer { ratio: v } => numbers(*v, 0.0),
            Pot { ohms, taper, set } | Rheostat { ohms, taper, set } => {
                numbers(*ohms, *set);
                std::mem::discriminant(taper).hash(&mut h);
            }
            Input { volts: a, ohms: b } | Ota { gm: a, imax: b } => numbers(*a, *b),
            Opto { dark, lit, fall } => {
                numbers(*dark, *lit);
                numbers(*fall, 0.0);
            }
            Output { gain, ac } => numbers(*gain, *ac as u8 as f64),
            Diode(k) => std::mem::discriminant(k).hash(&mut h),
            Npn(k) | Pnp(k) => std::mem::discriminant(k).hash(&mut h),
            Triode(k) => std::mem::discriminant(k).hash(&mut h),
            Njf | Nmos | Pmos | Ground => {}
        }
    }
    c.wires.iter().for_each(|w| w.points.hash(&mut h));
    h.finish()
}

#[derive(Default)]
struct Mini {
    print: u64,
    board: Option<Board>,
    now: Moment,
    motion: Motion,
}

/// A small schematic fitted into `r`. `live` is the raw telemetry of the
/// running circuit as `Host::read_watch` gives it. Wrap several in one
/// scope in `ui.scope`s of their own: each keeps some state.
pub fn draw(ui: &mut Ui, circuit: &Circuit, r: Rect, live: Option<&[f32]>, detail: Detail) {
    let id = ui.id("schematic");
    let mut mini = std::mem::take(ui.state::<Mini>(id));
    let print = fingerprint(circuit);
    if mini.board.is_none() || mini.print != print {
        mini = Mini { print, board: Some(Board::new(circuit, &mut ui.p)), ..mini };
    }
    if let Some(b) = &mini.board {
        let dt = ui.dt();
        if let Some(raw) = live {
            mini.now.follow(b, raw, dt);
            mini.motion.advance(b, &mini.now, dt);
            if mini.motion.alive() {
                ui.request_redraw();
            }
        }
        let now = live.map(|_| (&mini.now, &mini.motion));
        let t = fit(b.bounds, r, 1.6);
        ui.p.with_clip(r, 0.0, |p| {
            p.with_transform(t, |p| paint(p, b, now, &Style { detail, ..Default::default() }))
        });
    }
    *ui.state::<Mini>(id) = mini;
}

/// Show all of `world` in the middle of `r`, at most `most` times enlarged.
pub fn fit(world: Rect, r: Rect, most: f32) -> Transform {
    let k = (r.w / world.w.max(1.0)).min(r.h / world.h.max(1.0)).min(most);
    Transform { offset: r.center() - world.center() * k, scale: k }
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_circuit::stock;
    use innards_ui::{Headless, View, rect};

    #[test]
    fn small_schematics_draw_and_come_to_rest() {
        let all = stock::all();
        let mut app = View(|ui: &mut Ui| {
            for (i, s) in all.iter().enumerate() {
                let r = rect(20.0 + 180.0 * (i % 4) as f32, 20.0 + 120.0 * (i / 4) as f32, 170.0, 110.0);
                ui.scope(i, |ui| draw(ui, &s.circuit, r, None, Detail::Full));
            }
        });
        let mut h = Headless::new(800, 800, 1.0).expect("headless");
        assert!(h.frame(&mut app).settle(&mut app, 1000));
    }

    /// Pictures of every stock circuit at work, to look at:
    /// `SHEETS=dir cargo test -p innards sheets -- --ignored`.
    #[test]
    #[ignore]
    fn sheets() {
        let Ok(dir) = std::env::var("SHEETS") else { return };
        let all = stock::all();
        for (page, four) in all.chunks(4).enumerate() {
            let mut h = Headless::new(1440, 900, 2.0).expect("headless");
            let live: Vec<Vec<f32>> = four.iter().map(|s| telemetry(&s.circuit)).collect();
            let mut app = View(|ui: &mut Ui| {
                let w = ui.window();
                ui.p.film(w);
                for (i, s) in four.iter().enumerate() {
                    let mut r = w.grid(2, 2, 8.0, i).inset(14.0);
                    ui.p.text_in(r.take_top(20.0), Align::Left, s.title, &theme::strong());
                    ui.scope(i, |ui| draw(ui, &s.circuit, r, Some(&live[i]), Detail::Full));
                }
            });
            h.frame(&mut app).wait(1500).frame(&mut app);
            h.screenshot(std::path::Path::new(&format!("{dir}/sheet-{page}.png"))).expect("written");
        }
    }

    fn telemetry(c: &Circuit) -> Vec<f32> {
        let mut sim = innards_circuit::CircuitSim::new(c, 48e3, 2).expect("solvable");
        let ports = c.inputs();
        let x: Vec<Vec<f32>> = ports
            .iter()
            .map(|p| (0..9600).map(|i| if p.min < 0.0 { 0.4 * (i as f32 * 0.02).sin() } else { p.default }).collect())
            .collect();
        let x: Vec<&[f32]> = x.iter().map(|v| v.as_slice()).collect();
        let mut out = vec![vec![0.0; 9600]; c.outputs().len()];
        sim.process(&x, &mut out.iter_mut().map(|v| v.as_mut_slice()).collect::<Vec<_>>());
        [sim.net_voltages(), sim.part_currents(), sim.net_peaks(), sim.terminal_currents()].concat()
    }
}
