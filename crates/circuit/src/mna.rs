//! Circuit equations: modified nodal analysis, reduced to the few voltages
//! and currents the solver has to track from sample to sample.
//!
//! All memory (capacitors, inductors) is discretised into a conductance plus
//! a history current, so at every instant the circuit is a resistive network
//! with injected currents. [`System::reduce`] solves that network once for
//! each possible injection and keeps only what is looked at: the result is a
//! small dense matrix from injections (columns: device currents, history
//! currents, inputs, supplies, corrections for pots and photoresistors) to
//! readings (rows: junction voltages, capacitor voltages, outputs, the
//! voltages across pots and photoresistors).
//!
//! This is host-thread code; it allocates freely.

use crate::device::{self, Junction, Law, Photocell, opamp};
use crate::model::{Circuit, DiodeKind, PartKind, Taper};
use crate::net::Netlist;

/// Leak from every net to ground, siemens.
const GMIN: f64 = 1e-10;
/// Resistance of rails and batteries, ohms: a short stays finite.
const SUPPLY_OHMS: f64 = 0.1;
/// Magnetising inductance of a transformer's primary, henries. Blocks DC
/// like a real one and is otherwise out of the way.
const MAGNETISING: f64 = 60.0;
const WINDING_OHMS: f64 = 0.5;
/// Leak past the diode of a light-controlled resistor, siemens.
const LED_LEAK: f64 = 1e-7;

/// Weighted sum of node voltages, or a current pushed into those nodes.
type Sparse = Vec<(usize, f64)>;

/// Identifies a piece of a part across edits: (part id, piece).
pub type Key = (u32, u8);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Memory {
    Cap(f64),
    Ind(f64),
}

pub struct State {
    pub key: Key,
    pub a: usize,
    pub b: usize,
    pub memory: Memory,
    /// Integrate with backward Euler: for poles far above the sample rate.
    pub stiff: bool,
}

impl State {
    pub fn damping(&self, beta: f64) -> f64 {
        if self.stiff { 0.0 } else { beta }
    }
    /// Companion conductance for a step of `h` seconds.
    pub fn conductance(&self, h: f64, beta: f64) -> f64 {
        let k = 1.0 + self.damping(beta);
        match self.memory {
            Memory::Cap(c) => k * c / h,
            Memory::Ind(l) => h / (k * l),
        }
    }
    /// Sign of the history current pushed into `a`.
    fn sign(&self) -> f64 {
        match self.memory {
            Memory::Cap(_) => 1.0,
            Memory::Ind(_) => -1.0,
        }
    }
}

pub struct Port {
    pub key: Key,
    pub law: Law,
    /// Controlling voltage.
    read: Sparse,
    /// Where one unit of the port's current enters the network.
    inject: Sparse,
    /// Series resistance inside the junction.
    rs: f64,
    /// Holds an op-amp's output within its rails.
    pub clamp: bool,
}

/// One term of the current into a part terminal.
#[derive(Clone, Copy, Debug)]
pub enum Term {
    /// Conductance between two nodes.
    Cond { a: usize, b: usize, g: f64 },
    /// `k` times a device current.
    Port { port: usize, k: f64 },
    /// The same, for the half of a merged antiparallel pair that conducts
    /// `way` (±1) only.
    Half { port: usize, way: f64, k: f64 },
    State { state: usize, k: f64 },
    Seg { seg: usize, k: f64 },
    /// An unknown branch current.
    Branch { node: usize, k: f64 },
    Input { input: usize, k: f64 },
    Const(f64),
}

/// A pot or rheostat: up to two variable resistors on one shaft.
#[derive(Clone, Debug)]
pub struct Shaft {
    pub part: u32,
    pub ohms: f64,
    pub taper: Taper,
    pub set: f64,
    pub rheostat: bool,
    /// Variable conductances: a–wiper, wiper–b.
    pub segs: [Option<usize>; 2],
}

impl Shaft {
    /// Conductances of the two segments at position `t`.
    pub fn conductances(&self, t: f64) -> [f64; 2] {
        let (a, b) = pot_ohms(self.ohms, self.taper, t);
        if self.rheostat { [1.0 / b, 0.0] } else { [1.0 / a, 1.0 / b] }
    }
}

/// Resistances (a–wiper, wiper–b) of a pot at `t` in 0..=1. A rheostat is the
/// second of the two. Includes a little end resistance.
pub fn pot_ohms(ohms: f64, taper: Taper, t: f64) -> (f64, f64) {
    /// End-to-end ratio of the exponential tapers: 9% at half way.
    const CURVE: f64 = 100.0;
    let log = |t: f64| (CURVE.powf(t) - 1.0) / (CURVE - 1.0);
    let t = t.clamp(0.0, 1.0);
    let f = match taper {
        Taper::Linear => t,
        Taper::Log => log(t),
        Taper::ReverseLog => 1.0 - log(1.0 - t),
    };
    let end = (ohms * 1e-4).max(0.1);
    (ohms * (1.0 - f) + end, ohms * f + end)
}

/// The photoresistor of a light-controlled resistor and what shines on it.
#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub part: u32,
    pub law: Photocell,
    /// The port of its light-emitting diode.
    pub led: usize,
    /// Its variable conductance.
    pub seg: usize,
}

pub struct Input {
    pub part: u32,
    node: usize,
    volts: f64,
    ohms: f64,
}

pub struct Output {
    pub part: u32,
    pub node: usize,
    pub gain: f64,
    pub ac: bool,
}

/// The circuit as stamps, ready to be solved for any step size.
pub struct System {
    /// Unknowns including ground (index 0) and internal nodes and branches.
    pub nodes: usize,
    /// Constant part of the network matrix, `nodes` × `nodes`, row-major.
    fixed: Vec<f64>,
    /// Constant injection from supplies.
    supply: Vec<f64>,
    pub states: Vec<State>,
    pub ports: Vec<Port>,
    segs: Vec<(usize, usize)>,
    pub shafts: Vec<Shaft>,
    pub cells: Vec<Cell>,
    pub inputs: Vec<Input>,
    pub outputs: Vec<Output>,
    /// (flat terminal index, term)
    pub terms: Vec<(usize, Term)>,
    pub terminals: usize,
    /// Unknown currents (transformers): each turns the sign of the
    /// determinant around.
    branches: usize,
}

/// Network solution at one step size and pot setting. Matrices are
/// column-major.
pub struct Reduced {
    /// Readings × injections.
    pub z: Vec<f64>,
    /// Node voltages × injections.
    pub x: Vec<f64>,
    /// The determinant of the nodal matrix is negative: without its
    /// junctions the network would run away faster than the step size.
    pub runaway: bool,
}

fn sane(v: f64, lo: f64, hi: f64) -> f64 {
    if v.is_finite() { v.abs().clamp(lo, hi) } else { lo }
}

struct Builder {
    fixed: Vec<Vec<f64>>,
    supply: Vec<f64>,
    states: Vec<State>,
    ports: Vec<Port>,
    segs: Vec<(usize, usize)>,
    terms: Vec<(usize, Term)>,
    branches: usize,
}

impl Builder {
    fn node(&mut self) -> usize {
        for r in &mut self.fixed {
            r.push(0.0);
        }
        self.supply.push(0.0);
        self.fixed.push(vec![0.0; self.supply.len()]);
        self.supply.len() - 1
    }
    fn conductance(&mut self, a: usize, b: usize, g: f64) {
        self.fixed[a][a] += g;
        self.fixed[b][b] += g;
        self.fixed[a][b] -= g;
        self.fixed[b][a] -= g;
    }
    fn state(&mut self, key: Key, a: usize, b: usize, memory: Memory) -> usize {
        self.states.push(State {
            key,
            a,
            b,
            memory,
            stiff: false,
        });
        self.states.len() - 1
    }
    /// A port reading v(`hi`) − v(`lo`), pushing its current as `inject`.
    fn port(&mut self, key: Key, law: Law, hi: usize, lo: usize, inject: Sparse) -> usize {
        self.ports.push(Port {
            key,
            law,
            read: vec![(hi, 1.0), (lo, -1.0)],
            inject,
            rs: 0.0,
            clamp: false,
        });
        self.ports.len() - 1
    }
    fn seg(&mut self, a: usize, b: usize) -> Option<usize> {
        (a != b).then(|| {
            self.segs.push((a, b));
            self.segs.len() - 1
        })
    }
}

impl System {
    pub fn new(circuit: &Circuit, nets: &Netlist) -> System {
        let mut b = Builder {
            fixed: vec![vec![0.0; nets.count]; nets.count],
            supply: vec![0.0; nets.count],
            states: Vec::new(),
            ports: Vec::new(),
            segs: Vec::new(),
            terms: Vec::new(),
            branches: 0,
        };
        let mut shafts = Vec::new();
        let mut cells = Vec::new();
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        // Diodes already placed, to pair up antiparallel ones.
        let mut diodes: Vec<(usize, usize, usize)> = Vec::new();

        let mut at = 0;
        for (part, t) in circuit.parts.iter().zip(&nets.terminals) {
            let id = part.id;
            let t0 = at;
            at += t.len();
            match &part.kind {
                PartKind::Resistor(r) => {
                    let g = 1.0 / sane(*r, 1e-3, 1e12);
                    b.conductance(t[0], t[1], g);
                    b.through(t0, t0 + 1, |k| Term::Cond { a: t[0], b: t[1], g: k * g });
                }
                PartKind::Capacitor(c) => {
                    let state = b.state((id, 0), t[0], t[1], Memory::Cap(sane(*c, 1e-15, 1e3)));
                    b.through(t0, t0 + 1, |k| Term::State { state, k });
                }
                PartKind::Inductor(l) => {
                    let state = b.state((id, 0), t[0], t[1], Memory::Ind(sane(*l, 1e-9, 1e6)));
                    b.through(t0, t0 + 1, |k| Term::State { state, k });
                }
                PartKind::Pot { ohms, taper, set } => {
                    let segs = [b.seg(t[0], t[1]), b.seg(t[1], t[2])];
                    for (s, seg) in segs.iter().enumerate() {
                        if let Some(seg) = *seg {
                            b.through(t0 + s, t0 + s + 1, |k| Term::Seg { seg, k });
                        }
                    }
                    shafts.push(Shaft {
                        part: id,
                        ohms: sane(*ohms, 1.0, 1e12),
                        taper: *taper,
                        set: *set,
                        rheostat: false,
                        segs,
                    });
                }
                PartKind::Rheostat { ohms, taper, set } => {
                    let segs = [b.seg(t[0], t[1]), None];
                    if let Some(seg) = segs[0] {
                        b.through(t0, t0 + 1, |k| Term::Seg { seg, k });
                    }
                    shafts.push(Shaft {
                        part: id,
                        ohms: sane(*ohms, 1.0, 1e12),
                        taper: *taper,
                        set: *set,
                        rheostat: true,
                        segs,
                    });
                }
                PartKind::Opto { dark, lit, fall } => {
                    let (junction, rs) = device::diode(DiodeKind::RedLed);
                    b.junction((id, 0), Law::Junction(junction), (t[0], t0), (t[1], t0 + 1));
                    let led = b.ports.len() - 1;
                    b.ports[led].rs = rs;
                    // Lights are often strung together, and with all of them
                    // dark only this holds the nodes in between.
                    b.conductance(t[0], t[1], LED_LEAK);
                    b.through(t0, t0 + 1, |k| Term::Cond { a: t[0], b: t[1], g: k * LED_LEAK });
                    if let Some(seg) = b.seg(t[2], t[3]) {
                        b.through(t0 + 2, t0 + 3, |k| Term::Seg { seg, k });
                        cells.push(Cell { part: id, law: Photocell::new(*dark, *lit, *fall), led, seg });
                    }
                }
                PartKind::Diode(kind) => {
                    let (junction, rs) = device::diode(*kind);
                    b.diode(&mut diodes, (id, 0), junction, rs, (t[0], t[1]), t0);
                }
                PartKind::Npn(kind) => b.bjt(id, *kind, t, t0, 1.0),
                PartKind::Pnp(kind) => b.bjt(id, *kind, t, t0, -1.0),
                PartKind::Njf => {
                    b.fet(id, device::jfet(), t, t0, 1.0);
                    let gate = Law::Junction(device::jfet_gate());
                    for (k, far) in [(2, 2), (3, 1)] {
                        let to = (t[far], t0 + far);
                        b.junction((id, k), gate, (t[0], t0), to);
                    }
                }
                PartKind::Nmos => {
                    b.fet(id, device::mosfet(), t, t0, 1.0);
                    let body = Law::Junction(device::body_diode());
                    b.junction((id, 2), body, (t[2], t0 + 2), (t[1], t0 + 1));
                }
                PartKind::Pmos => {
                    b.fet(id, device::mosfet(), t, t0, -1.0);
                    let body = Law::Junction(device::body_diode());
                    b.junction((id, 2), body, (t[1], t0 + 1), (t[2], t0 + 2));
                }
                PartKind::Triode(kind) => {
                    let (grid, plate) = device::triode(*kind);
                    b.junction((id, 0), grid, (t[0], t0), (t[2], t0 + 2));
                    b.junction((id, 1), plate, (t[1], t0 + 1), (t[2], t0 + 2));
                }
                PartKind::OpAmp { rail } => b.opamp(id, sane(*rail, 0.1, 1e4), t, t0),
                PartKind::Transformer { ratio } => {
                    let n = sane(*ratio, 1e-3, 1e3) * ratio.signum();
                    b.transformer(id, n, t, t0);
                }
                PartKind::Battery(v) => {
                    let v = if v.is_finite() { *v } else { 0.0 };
                    let g = 1.0 / SUPPLY_OHMS;
                    b.conductance(t[0], t[1], g);
                    b.supply[t[0]] += v * g;
                    b.supply[t[1]] -= v * g;
                    b.through(t0, t0 + 1, |k| Term::Cond { a: t[0], b: t[1], g: k * g });
                    b.through(t0, t0 + 1, |k| Term::Const(-k * v * g));
                }
                PartKind::Rail(v) => {
                    let v = if v.is_finite() { *v } else { 0.0 };
                    let g = 1.0 / SUPPLY_OHMS;
                    b.conductance(t[0], 0, g);
                    b.supply[t[0]] += v * g;
                    b.terms.push((t0, Term::Cond { a: t[0], b: 0, g }));
                    b.terms.push((t0, Term::Const(-v * g)));
                }
                PartKind::Ground => {}
                PartKind::Input { volts, ohms } => {
                    let ohms = sane(*ohms, 0.1, 1e12);
                    let volts = if volts.is_finite() { *volts } else { 0.0 };
                    b.conductance(t[0], 0, 1.0 / ohms);
                    b.terms.push((t0, Term::Cond { a: t[0], b: 0, g: 1.0 / ohms }));
                    // The input's index is fixed up once they are sorted.
                    b.terms.push((t0, Term::Input { input: id as usize, k: -volts / ohms }));
                    inputs.push(Input {
                        part: id,
                        node: t[0],
                        volts,
                        ohms,
                    });
                }
                PartKind::Output { gain, ac } => outputs.push(Output {
                    part: id,
                    node: t[0],
                    gain: if gain.is_finite() { *gain } else { 0.0 },
                    ac: *ac,
                }),
                PartKind::Ota { gm, imax } => {
                    let imax = sane(*imax, 1e-12, 1e3);
                    let gm = if gm.is_finite() { *gm } else { 0.0 };
                    let law = Law::Tanh {
                        imax: imax * if gm < 0.0 { -1.0 } else { 1.0 },
                        gain: gm.abs().max(1e-12) / imax,
                    };
                    let inject = vec![(t[2], -1.0), (t[3], 1.0)];
                    let port = b.port((id, 0), law, t[0], t[1], inject);
                    b.through(t0 + 2, t0 + 3, |k| Term::Port { port, k });
                }
            }
        }

        inputs.sort_by_key(|i| i.part);
        outputs.sort_by_key(|o| o.part);
        for (_, term) in &mut b.terms {
            if let Term::Input { input, .. } = term {
                *input = inputs.iter().position(|i| i.part as usize == *input).unwrap_or(0);
            }
        }
        let n = b.supply.len();
        for i in 1..nets.count {
            b.fixed[i][i] += GMIN;
        }
        // Ground is held at zero by an identity row.
        for i in 0..n {
            b.fixed[0][i] = 0.0;
            b.fixed[i][0] = 0.0;
        }
        b.fixed[0][0] = 1.0;
        b.supply[0] = 0.0;
        System {
            nodes: n,
            fixed: b.fixed.concat(),
            supply: b.supply,
            states: b.states,
            ports: b.ports,
            segs: b.segs,
            shafts,
            cells,
            inputs,
            outputs,
            terms: b.terms,
            terminals: at,
            branches: b.branches,
        }
    }

    pub fn rows(&self) -> usize {
        self.ports.len() + self.states.len() + self.outputs.len() + self.segs.len()
    }
    pub fn cols(&self) -> usize {
        self.ports.len() + self.states.len() + self.inputs.len() + 1 + self.segs.len()
    }
    pub fn seg_count(&self) -> usize {
        self.segs.len()
    }

    /// Solve the network for a step of `h` seconds, damping `beta` and pot
    /// segment conductances `segs`.
    pub fn reduce(&self, h: f64, beta: f64, segs: &[f64]) -> Result<Reduced, String> {
        let n = self.nodes;
        let mut a = self.fixed.clone();
        let mut stamp = |i: usize, j: usize, g: f64| {
            for (r, c, g) in [(i, i, g), (j, j, g), (i, j, -g), (j, i, -g)] {
                if r != 0 && c != 0 {
                    a[r * n + c] += g;
                }
            }
        };
        for s in &self.states {
            stamp(s.a, s.b, s.conductance(h, beta));
        }
        for (s, g) in self.segs.iter().zip(segs) {
            stamp(s.0, s.1, *g);
        }

        // Injections, one column each.
        let cols = self.cols();
        let mut x = vec![0.0; n * cols];
        let mut c = 0;
        let mut column = |entries: &[(usize, f64)]| {
            for (node, k) in entries {
                if *node != 0 {
                    x[c * n + node] += k;
                }
            }
            c += 1;
        };
        for p in &self.ports {
            column(&p.inject);
        }
        for s in &self.states {
            column(&[(s.a, s.sign()), (s.b, -s.sign())]);
        }
        for i in &self.inputs {
            column(&[(i.node, i.volts / i.ohms)]);
        }
        let supply: Sparse = self.supply.iter().copied().enumerate().collect();
        column(&supply);
        for s in &self.segs {
            column(&[(s.0, 1.0), (s.1, -1.0)]);
        }

        let lu = Lu::new(a, n).ok_or("the circuit equations have no solution")?;
        let runaway = lu.negative() != (self.branches % 2 == 1);
        for col in x.chunks_exact_mut(n) {
            lu.solve(col);
        }

        // Readings.
        let rows = self.rows();
        let mut z = Vec::with_capacity(rows * cols);
        for col in x.chunks_exact(n) {
            z.extend(self.ports.iter().map(|p| p.read.iter().map(|(i, k)| k * col[*i]).sum::<f64>()));
            z.extend(self.states.iter().map(|s| col[s.a] - col[s.b]));
            z.extend(self.outputs.iter().map(|o| col[o.node]));
            z.extend(self.segs.iter().map(|s| col[s.0] - col[s.1]));
        }
        for (j, p) in self.ports.iter().enumerate() {
            z[j * rows + j] -= p.rs;
        }
        if z.iter().any(|v| !v.is_finite()) {
            return Err("the circuit equations have no solution".into());
        }
        Ok(Reduced { z, x, runaway })
    }
}

impl Builder {
    /// A current that enters at one terminal and leaves at another.
    fn through(&mut self, from: usize, to: usize, term: impl Fn(f64) -> Term) {
        self.terms.push((from, term(1.0)));
        self.terms.push((to, term(-1.0)));
    }

    /// A two-terminal nonlinearity from `(node, terminal)` to another.
    fn junction(&mut self, key: Key, law: Law, from: (usize, usize), to: (usize, usize)) {
        let port = self.port(key, law, from.0, to.0, vec![(from.0, -1.0), (to.0, 1.0)]);
        self.through(from.1, to.1, |k| Term::Port { port, k });
    }

    fn diode(
        &mut self,
        placed: &mut Vec<(usize, usize, usize)>,
        key: Key,
        junction: Junction,
        rs: f64,
        (a, k): (usize, usize),
        t0: usize,
    ) {
        // A partner the other way round shares its port: one unknown less.
        let partner = placed.iter().position(|p| p.0 == k && p.1 == a);
        if let Some(i) = partner {
            let port = placed[i].2;
            let merged = match self.ports[port].law {
                Law::Junction(j) => j.antiparallel(junction),
                _ => None,
            };
            if let Some(m) = merged {
                self.ports[port].law = Law::Junction(m);
                self.ports[port].rs = 0.5 * (self.ports[port].rs + rs);
                placed.remove(i);
                // Hand the first diode its own half of the current.
                for (_, term) in &mut self.terms {
                    if let Term::Port { port: p, k } = *term
                        && p == port
                    {
                        *term = Term::Half { port, way: 1.0, k };
                    }
                }
                self.through(t0, t0 + 1, |k| Term::Half { port, way: -1.0, k });
                return;
            }
        }
        self.junction(key, Law::Junction(junction), (a, t0), (k, t0 + 1));
        let port = self.ports.len() - 1;
        self.ports[port].rs = rs;
        placed.push((a, k, port));
    }

    /// `sign` is 1 for NPN and −1 for PNP. Terminals: b, c, e.
    fn bjt(&mut self, id: u32, kind: crate::model::BjtKind, t: &[usize], t0: usize, sign: f64) {
        let q = device::bjt(kind);
        let law = Law::Junction(q.junction);
        for (piece, out, far, beta) in [(0, 2, 1, q.beta_f), (1, 1, 2, q.beta_r)] {
            // The junction from base to `out` carries its transport current
            // out of `out`, all of it from `far` except the base's share.
            let (hi, lo) = if sign > 0.0 { (t[0], t[out]) } else { (t[out], t[0]) };
            let flows = [(0, 1.0 / beta), (far, 1.0), (out, -1.0 - 1.0 / beta)];
            let inject = flows.iter().map(|(n, k)| (t[*n], -sign * k)).collect();
            let port = self.port((id, piece), law, hi, lo, inject);
            for (n, k) in flows {
                self.terms.push((t0 + n, Term::Port { port, k: sign * k }));
            }
        }
    }

    /// Two opposed square laws. Terminals: g, d, s.
    fn fet(&mut self, id: u32, law: Law, t: &[usize], t0: usize, sign: f64) {
        for (piece, out, far) in [(0, 2, 1), (1, 1, 2)] {
            let (hi, lo) = if sign > 0.0 { (t[0], t[out]) } else { (t[out], t[0]) };
            let inject = vec![(t[far], -sign), (t[out], sign)];
            let port = self.port((id, piece), law, hi, lo, inject);
            self.terms.push((t0 + far, Term::Port { port, k: sign }));
            self.terms.push((t0 + out, Term::Port { port, k: -sign }));
        }
    }

    fn opamp(&mut self, id: u32, rail: f64, t: &[usize], t0: usize) {
        let x = self.node();
        // Input stage: gm·(v+ − v−) into the compensation capacitor.
        self.fixed[x][t[0]] -= opamp::GM;
        self.fixed[x][t[1]] += opamp::GM;
        self.fixed[x][x] += opamp::LEAK;
        self.supply[x] += opamp::GM * opamp::OFFSET;
        let state = self.state((id, 0), x, 0, Memory::Cap(opamp::CC));
        self.states[state].stiff = true;
        let clamp = Law::Junction(opamp::clamp(rail));
        let port = self.port((id, 0), clamp, x, 0, vec![(x, -1.0)]);
        self.ports[port].clamp = true;
        // Output buffer.
        let g = 1.0 / opamp::OUT_OHMS;
        self.fixed[t[2]][t[2]] += g;
        self.fixed[t[2]][x] -= g;
        self.terms.push((t0 + 2, Term::Cond { a: t[2], b: x, g }));
    }

    /// Terminals: p1, p2, s1, s2. The unknown is the primary current.
    fn transformer(&mut self, id: u32, n: f64, t: &[usize], t0: usize) {
        let j = self.node();
        self.branches += 1;
        for (node, k) in [(t[0], 1.0), (t[1], -1.0), (t[2], -n), (t[3], n)] {
            self.fixed[node][j] += k;
            self.fixed[j][node] += k;
        }
        self.fixed[j][j] -= WINDING_OHMS;
        let state = self.state((id, 0), t[0], t[1], Memory::Ind(MAGNETISING));
        self.through(t0, t0 + 1, |k| Term::Branch { node: j, k });
        self.through(t0, t0 + 1, |k| Term::State { state, k });
        self.through(t0 + 2, t0 + 3, |k| Term::Branch { node: j, k: -n * k });
    }
}

/// LU factors with partial pivoting.
struct Lu {
    a: Vec<f64>,
    n: usize,
    perm: Vec<usize>,
}

impl Lu {
    /// Is the determinant negative?
    fn negative(&self) -> bool {
        let swapped = self.perm.iter().enumerate().filter(|(k, p)| k != *p).count();
        let below = (0..self.n).filter(|k| self.a[k * self.n + k] < 0.0).count();
        (swapped + below) % 2 == 1
    }
    fn new(mut a: Vec<f64>, n: usize) -> Option<Lu> {
        let mut perm = Vec::with_capacity(n);
        for k in 0..n {
            let pivot = (k..n).max_by(|i, j| {
                a[i * n + k].abs().total_cmp(&a[j * n + k].abs())
            })?;
            perm.push(pivot);
            if pivot != k {
                for c in 0..n {
                    a.swap(k * n + c, pivot * n + c);
                }
            }
            let d = a[k * n + k];
            if d == 0.0 || !d.is_finite() {
                return None;
            }
            for r in k + 1..n {
                let f = a[r * n + k] / d;
                a[r * n + k] = f;
                if f != 0.0 {
                    for c in k + 1..n {
                        a[r * n + c] -= f * a[k * n + c];
                    }
                }
            }
        }
        Some(Lu { a, n, perm })
    }
    fn solve(&self, b: &mut [f64]) {
        let n = self.n;
        for k in 0..n {
            b.swap(k, self.perm[k]);
        }
        for r in 1..n {
            let sum: f64 = (0..r).map(|c| self.a[r * n + c] * b[c]).sum();
            b[r] -= sum;
        }
        for r in (0..n).rev() {
            let sum: f64 = (r + 1..n).map(|c| self.a[r * n + c] * b[c]).sum();
            b[r] = (b[r] - sum) / self.a[r * n + r];
        }
    }
}
