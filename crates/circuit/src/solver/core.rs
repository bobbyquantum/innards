//! The reduced circuit in motion: one call of [`Core::step`] per sample.

use super::NewtonStats;
use crate::device::{Law, fma};
use crate::mna::{Memory, Reduced, System};

/// Newton stops when a step is this fraction of a junction's own scale; the
/// remaining error is the square of it. In a chain of overdriven valves
/// that comes to 120 dB below the signal.
const TOLERANCE: f64 = 1e-2;
/// Accepted error in solving for a Newton step with an old factorisation,
/// as a fraction of a junction's scale.
const REFINED: f64 = 1e-5;
/// Solves with the same factors before working out their inverse.
const INVERT_AFTER: u32 = 8;
const REFINEMENTS: usize = 5;
/// Newton iterations before falling back to more patient methods.
const PLAIN_ITERATIONS: usize = 12;
/// Hard limit on Newton iterations per step, fallback included.
const MAX_ITERATIONS: usize = 160;
/// Iterations given to source stepping.
const STEPPING: usize = 48;
/// Iterations given to a circuit that is falling over (see
/// [`Core::topple`]), and how hard they are braked: a deviation grows
/// 1 / (1 − 1 / BRAKE) times per iteration.
const TOPPLING: usize = 60;
const BRAKE: f64 = 1.1;
/// It has come to rest when no junction moves more than this in units of
/// its sharpness.
const AT_REST: f64 = 0.05;
/// Steps to put up with an unstable solution when there seems to be no other.
const TRUCE: u32 = 256;
/// Relative change of slopes that old factors are used for.
const DRIFT: f64 = 0.05;
/// A port may sleep while its current stays below this many amperes (a
/// microvolt or two into 10 MΩ) and its slope below this many siemens.
const SILENT_AMPS: f64 = 2e-13;
const SILENT_SLOPE: f64 = 1e-11;
/// Steps between looks at which ports to put to sleep or tilt.
const HOUSEKEEPING: u64 = 16;
/// Successive searches a port must be found silent in.
const NAP_PATIENCE: u8 = 4;

/// A port is tilted (see [`Core::tilt`]) when its slope times the impedance
/// it looks into exceeds this.
const STIFF: f64 = 1000.0;
/// Go back to the reference matrix after this many rank-one corrections, so
/// that rounding errors don't pile up.
const REFRESH: u32 = 2048;

/// Hot loops work on blocks of four lanes, so every matrix is padded.
const LANES: usize = 4;

fn padded(n: usize) -> usize {
    n.next_multiple_of(LANES)
}

/// `y += Σ x[k] · column k` for padded columns `rows` apart in `z`; `y` may
/// be shorter than a column.
#[inline(always)]
fn multiply_add(z: &[f64], rows: usize, x: &[f64], y: &mut [f64]) {
    if rows == 0 {
        return;
    }
    let (y, _) = y.as_chunks_mut::<LANES>();
    let mut cols = z.chunks_exact(rows).map(|c| c.as_chunks::<LANES>().0);
    let (quads, rest) = x.as_chunks::<4>();
    for q in quads {
        let (Some(a), Some(b), Some(c), Some(d)) =
            (cols.next(), cols.next(), cols.next(), cols.next())
        else {
            return;
        };
        for ((((y, a), b), c), d) in y.iter_mut().zip(a).zip(b).zip(c).zip(d) {
            for i in 0..LANES {
                let t = fma(a[i], q[0], y[i]);
                let t = fma(b[i], q[1], t);
                let t = fma(c[i], q[2], t);
                y[i] = fma(d[i], q[3], t);
            }
        }
    }
    for (k, a) in rest.iter().zip(cols) {
        add_scaled(*k, a, y);
    }
}

/// `y += k · x` on blocks.
#[inline(always)]
fn add_scaled(k: f64, x: &[[f64; LANES]], y: &mut [[f64; LANES]]) {
    for (y, x) in y.iter_mut().zip(x) {
        for i in 0..LANES {
            y[i] = fma(x[i], k, y[i]);
        }
    }
}

/// `y += k · x` for padded slices.
#[inline(always)]
pub fn axpy(k: f64, x: &[f64], y: &mut [f64]) {
    add_scaled(k, x.as_chunks().0, y.as_chunks_mut().0);
}

/// LU factors of a small matrix, column-major and padded. Both triangles are
/// stored with explicit zeros so that whole blocks can be processed.
#[derive(Clone)]
struct Factors {
    n: usize,
    lower: Vec<f64>,
    upper: Vec<f64>,
    inv: Vec<f64>,
    /// Row exchanges, rarely any.
    swaps: Vec<(usize, usize)>,
    /// The inverse, worked out once the factors have proved long-lived:
    /// multiplying is several times faster than substituting.
    inverse: Vec<f64>,
    uses: u32,
    /// The determinant's sign.
    negative: bool,
}

impl Factors {
    fn new(max: usize) -> Factors {
        Factors {
            n: 0,
            lower: vec![0.0; max * padded(max)],
            upper: vec![0.0; max * padded(max)],
            inv: vec![0.0; max],
            swaps: Vec::with_capacity(max),
            inverse: vec![0.0; max * padded(max)],
            uses: 0,
            negative: false,
        }
    }

    /// Factor the matrix in `upper`.
    #[inline(always)]
    fn factor(&mut self, n: usize) {
        self.n = n;
        self.swaps.clear();
        self.uses = 0;
        self.negative = false;
        let stride = padded(n);
        let upper = &mut self.upper[..n * stride];
        let lower = &mut self.lower[..n * stride];
        for k in 0..n {
            // The diagonal is 1 plus something positive in passive networks;
            // only feedback can make another pivot worthwhile.
            if upper[k * stride + k].abs() < 0.3 {
                pivot(upper, lower, stride, k, &mut self.swaps);
            }
            let (done, rest) = upper.split_at_mut((k + 1) * stride);
            let column = &mut done[k * stride..];
            let d = column[k];
            self.negative ^= d < 0.0;
            // A singular pivot must not be fatal.
            let inv = 1.0 / if d.abs() < 1e-14 { 1e-14f64.copysign(d) } else { d };
            self.inv[k] = inv;
            let l = &mut lower[k * stride..][..stride];
            l[..=k].fill(0.0);
            for i in k + 1..stride {
                l[i] = column[i] * inv;
            }
            column[k..].fill(0.0);
            let from = (k + 1) / LANES * LANES;
            let l = l[from..].as_chunks::<LANES>().0;
            for c in rest.chunks_exact_mut(stride) {
                let f = c[k];
                add_scaled(-f, l, c[from..].as_chunks_mut().0);
            }
        }
        self.negative ^= !self.swaps.len().is_multiple_of(2);
    }

    /// Solve for the right-hand side `b`.
    #[inline(always)]
    fn solve(&mut self, b: &[f64], x: &mut [f64]) {
        let stride = padded(self.n);
        if self.uses < INVERT_AFTER {
            self.uses += 1;
            x[..stride].copy_from_slice(&b[..stride]);
            self.substitute(x);
            if self.uses == INVERT_AFTER {
                self.invert();
            }
        } else {
            x[..stride].fill(0.0);
            multiply_add(&self.inverse, stride, &b[..self.n], &mut x[..stride]);
        }
    }

    #[inline(never)]
    fn invert(&mut self) {
        let stride = padded(self.n);
        let mut inverse = std::mem::take(&mut self.inverse);
        for (k, col) in inverse.chunks_exact_mut(stride).take(self.n).enumerate() {
            col.fill(0.0);
            col[k] = 1.0;
            self.substitute(col);
        }
        self.inverse = inverse;
    }

    #[inline(always)]
    fn substitute(&self, x: &mut [f64]) {
        let n = self.n;
        let stride = padded(n);
        for (a, b) in &self.swaps {
            x.swap(*a, *b);
        }
        for (k, l) in self.lower[..n * stride].chunks_exact(stride).enumerate() {
            let from = (k + 1) / LANES * LANES;
            axpy(-x[k], &l[from..], &mut x[from..stride]);
        }
        for (k, u) in self.upper[..n * stride].chunks_exact(stride).enumerate().rev() {
            let v = x[k] * self.inv[k];
            let to = padded(k);
            axpy(-v, &u[..to], &mut x[..to]);
            x[k] = v;
        }
    }
}

/// Bring the largest entry of column `k` to the diagonal.
#[cold]
#[inline(never)]
fn pivot(
    upper: &mut [f64],
    lower: &mut [f64],
    stride: usize,
    k: usize,
    swaps: &mut Vec<(usize, usize)>,
) {
    let n = upper.len() / stride;
    let column = &upper[k * stride..][..n];
    let best = (k..n).max_by(|a, b| column[*a].abs().total_cmp(&column[*b].abs()));
    let Some(p) = best.filter(|p| *p != k) else { return };
    for c in upper.chunks_exact_mut(stride) {
        c.swap(k, p);
    }
    for c in lower.chunks_exact_mut(stride).take(k) {
        c.swap(k, p);
    }
    swaps.push((k, p));
}

/// Everything about a running circuit that evolves, in physical units.
#[derive(Clone, Default)]
pub struct Snapshot {
    w: Vec<f64>,
    y: Vec<f64>,
    v: Vec<f64>,
    v1: Vec<f64>,
    is: Vec<f64>,
}

impl Snapshot {
    pub fn of(core: &Core) -> Snapshot {
        let mut s = Snapshot {
            w: core.w.clone(),
            y: core.y.clone(),
            v: core.v.clone(),
            v1: core.v1.clone(),
            is: core.is.clone(),
        };
        core.save(&mut s);
        s
    }
}

/// The reduced circuit and its running state.
#[derive(Clone)]
pub struct Core {
    /// Counts of ports, states, inputs, outputs, pot segments.
    pub np: usize,
    pub ns: usize,
    pub ni: usize,
    pub no: usize,
    pub nq: usize,
    /// Padded height of `z`.
    pub rows: usize,
    /// Readings × injections, column-major. Rows: ports, states, outputs,
    /// segments, padding. Columns: ports, states, inputs, supply, segments.
    pub z: Vec<f64>,
    /// `z` without tilts, at the reference pot settings.
    z_ref: Vec<f64>,
    /// Segment conductances of `z_ref` and `z`.
    pub seg_ref: Vec<f64>,
    pub seg_now: Vec<f64>,
    corrections: u32,
    row: Vec<f64>,
    /// Would the network run away without its junctions (see
    /// [`Reduced::runaway`])? For `z_ref` and `z`.
    ///
    /// [`Reduced::runaway`]: crate::mna::Reduced::runaway
    runaway_ref: bool,
    runaway: bool,
    truce: u32,
    /// Which ports hold an op-amp within its rails.
    clamps: Vec<bool>,
    /// The part of each port's law that has been moved into the network: a
    /// conductance `tilt` such that the port's current is `w + tilt · v`.
    /// Nodes held only by transistors (a cascode, a ladder rung) float when
    /// the network is looked at alone; lending it some of the junctions' own
    /// conductance keeps the numbers tame and refinement quick.
    pub tilt: Vec<f64>,
    /// Running mean of each port's slope, to choose tilts by.
    mean: Vec<f64>,
    laws: Vec<Law>,
    /// One over the voltage across which each port's law bends.
    sharpness: Vec<f64>,
    /// Voltages at which each junction starts to dominate the network.
    corners: Vec<[f64; 2]>,
    /// Voltages between which a port may sleep.
    quiet: Vec<(f64, f64)>,
    pub cap: Vec<bool>,
    /// Companion conductance and damping of each state.
    g: Vec<f64>,
    beta: Vec<f64>,

    /// Injections: port currents, history currents, inputs, 1.
    pub w: Vec<f64>,
    /// Readings without and with the port currents.
    base: Vec<f64>,
    pub y: Vec<f64>,
    /// Port voltages now and one step ago.
    pub v: Vec<f64>,
    pub v1: Vec<f64>,
    /// Current through each state (physical, for display and hand-over).
    pub is: Vec<f64>,

    /// Ports awake, ascending. Ports that carry nothing sleep: they cost one
    /// glance per step until their voltage says otherwise.
    live: Vec<usize>,
    asleep: Vec<usize>,
    naps: Vec<u8>,
    /// `z` between live ports, and whether it is out of date.
    k: Vec<f64>,
    pub stale: bool,
    lu: Factors,
    /// Slopes (own, then cross) the factors were made with; empty if there
    /// are none.
    lu_slope: Vec<f64>,

    // Newton's variables, one per live port.
    u: Vec<f64>,
    p: Vec<f64>,
    i: Vec<f64>,
    slope: Vec<f64>,
    cross: Vec<f64>,
    /// See `iterate`.
    brake: Vec<f64>,
    slow_amps: bool,
    f: Vec<f64>,
    r: Vec<f64>,
    x: Vec<f64>,
    du: Vec<f64>,
    good: Vec<f64>,
    home: Vec<f64>,
    /// The last step was given up on.
    lost: bool,
    p0: Vec<f64>,
    p1: Vec<f64>,
    pub stats: NewtonStats,
}

impl Core {
    pub fn new(sys: &System) -> Core {
        let laws: Vec<Law> = sys.ports.iter().map(|p| p.law).collect();
        let (np, ns, ni) = (sys.ports.len(), sys.states.len(), sys.inputs.len());
        let (no, nq) = (sys.outputs.len(), sys.seg_count());
        let rows = padded(sys.rows());
        let mut w = vec![0.0; np + ns + ni + 1];
        w[np + ns + ni] = 1.0;
        let live = || vec![0.0; padded(np)];
        Core {
            np,
            ns,
            ni,
            no,
            nq,
            rows,
            z: vec![0.0; rows * sys.cols()],
            z_ref: vec![0.0; rows * sys.cols()],
            seg_ref: vec![0.0; nq],
            seg_now: vec![0.0; nq],
            corrections: 0,
            row: vec![0.0; sys.cols()],
            runaway_ref: false,
            runaway: false,
            truce: 0,
            clamps: sys.ports.iter().map(|p| p.clamp).collect(),
            tilt: vec![0.0; np],
            mean: vec![0.0; np],
            sharpness: laws.iter().map(|l| 1.0 / l.scale()).collect(),
            laws,
            corners: vec![[0.0; 2]; np],
            quiet: vec![(0.0, 0.0); np],
            cap: sys.states.iter().map(|s| matches!(s.memory, Memory::Cap(_))).collect(),
            g: vec![0.0; ns],
            beta: vec![0.0; ns],
            w,
            base: vec![0.0; padded(np + ns + no)],
            y: vec![0.0; padded(np + ns + no)],
            v: vec![0.0; np],
            v1: vec![0.0; np],
            is: vec![0.0; ns],
            live: (0..np).collect(),
            asleep: Vec::with_capacity(np),
            naps: vec![0; np],
            k: vec![0.0; np * padded(np)],
            stale: true,
            lu: Factors::new(np),
            lu_slope: Vec::with_capacity(2 * np),
            u: live(),
            p: live(),
            i: live(),
            slope: live(),
            cross: live(),
            brake: live(),
            slow_amps: false,
            f: live(),
            r: live(),
            x: live(),
            du: live(),
            good: live(),
            home: live(),
            lost: false,
            p0: live(),
            p1: live(),
            stats: NewtonStats::default(),
        }
    }

    /// Switch to a network solution for step `h` made with pot segments
    /// `segs`, keeping the physical state (capacitor voltages, inductor
    /// currents). Host thread.
    pub fn load(&mut self, sys: &System, net: &Reduced, h: f64, beta: f64, segs: &[f64]) {
        self.runaway_ref = net.runaway;
        self.runaway = net.runaway;
        self.truce = 0;
        let z = &net.z;
        if self.rows > 0 {
            let from = z.chunks_exact(sys.rows());
            for (to, from) in self.z_ref.chunks_exact_mut(self.rows).zip(from) {
                to[..from.len()].copy_from_slice(from);
            }
        }
        self.z.copy_from_slice(&self.z_ref);
        self.seg_ref.copy_from_slice(segs);
        self.seg_now.copy_from_slice(segs);
        for j in 0..self.np {
            self.w[j] = self.port_amps(j);
            self.tilt[j] = 0.0;
        }
        for (k, s) in sys.states.iter().enumerate() {
            self.g[k] = s.conductance(h, beta);
            self.beta[k] = s.damping(beta);
        }
        for j in 0..self.np {
            let col = &self.z[j * self.rows..][..self.np];
            self.quiet[j] = self.laws[j].quiet(SILENT_AMPS, SILENT_SLOPE);
            self.corners[j] = self.laws[j].corners(1.0 / col[j].abs().max(1e-3));
        }
        self.wake_all();
        for k in 0..self.ns {
            self.set_state(k, self.y[self.np + k], self.is[k]);
        }
    }

    /// Tilt every port that needs it at the present voltages. Host thread.
    pub fn settle_tilts(&mut self) {
        let mut prev = 0.0;
        for j in 0..self.np {
            self.mean[j] = self.laws[j].eval(self.v[j], prev).1;
            prev = self.v[j];
        }
        while self.retilt() {}
    }

    /// Set the conductance of a pot segment.
    pub fn set_segment(&mut self, q: usize, g: f64) {
        let row = self.np + self.ns + self.no + q;
        let col = self.np + self.ns + self.ni + 1 + q;
        if self.correct(row, col, g - self.seg_now[q]) {
            self.seg_now[q] = g;
        }
        if self.corrections > REFRESH {
            self.refresh();
        }
    }

    /// Move some of port `j`'s law into the network, or back.
    fn set_tilt(&mut self, j: usize, g: f64) {
        if self.correct(j, j, self.tilt[j] - g) {
            // What a linear readout calls the port's current changes too.
            self.w[j] += (self.tilt[j] - g) * self.v[j];
            self.tilt[j] = g;
        }
        self.lu_slope.clear();
    }

    /// Correct the matrix for a conductance `dg` added between a reading and
    /// its injection (Sherman–Morrison).
    fn correct(&mut self, r: usize, c: usize, dg: f64) -> bool {
        let rows = self.rows;
        for (v, col) in self.row.iter_mut().zip(self.z.chunks_exact(rows)) {
            *v = col[r];
        }
        // The factor by which the network's determinant changes.
        let ratio = 1.0 + dg * self.row[c];
        let k = dg / ratio;
        if !k.is_finite() || k.abs() > 1e12 {
            return false;
        }
        self.runaway ^= ratio < 0.0;
        let (before, rest) = self.z.split_at_mut(c * rows);
        let (column, after) = rest.split_at_mut(rows);
        let others = before.chunks_exact_mut(rows).zip(&self.row);
        let others = others.chain(after.chunks_exact_mut(rows).zip(&self.row[c + 1..]));
        for (col, v) in others {
            axpy(-k * v, column, col);
        }
        let own = 1.0 - k * self.row[c];
        for v in column {
            *v *= own;
        }
        self.corrections += 1;
        self.stale = true;
        true
    }

    #[cold]
    fn refresh(&mut self) {
        self.z.copy_from_slice(&self.z_ref);
        self.runaway = self.runaway_ref;
        for q in 0..self.nq {
            let g = self.seg_now[q];
            self.seg_now[q] = self.seg_ref[q];
            let (row, col) = (self.np + self.ns + self.no + q, self.np + self.ns + self.ni + 1 + q);
            if self.correct(row, col, g - self.seg_now[q]) {
                self.seg_now[q] = g;
            }
        }
        for j in 0..self.np {
            let g = std::mem::take(&mut self.tilt[j]);
            if g != 0.0 && self.correct(j, j, -g) {
                self.tilt[j] = g;
            }
        }
        self.corrections = 0;
    }

    pub fn wake_all(&mut self) {
        self.live.clear();
        self.live.extend(0..self.np);
        self.asleep.clear();
        self.naps.fill(0);
        self.stale = true;
    }

    /// Give state `k` a voltage and current; computes its history current.
    pub fn set_state(&mut self, k: usize, volts: f64, amps: f64) {
        let gv = self.g[k] * volts;
        self.w[self.np + k] = if self.cap[k] {
            gv + self.beta[k] * amps
        } else {
            amps + self.beta[k] * gv
        };
        self.y[self.np + k] = volts;
        self.is[k] = amps;
    }

    /// The history current that state `k` was solved with in the last step
    /// (`w` already holds the next one).
    pub fn history(&self, k: usize) -> f64 {
        let gv = self.g[k] * self.y[self.np + k];
        if self.cap[k] { gv - self.is[k] } else { self.is[k] - gv }
    }

    /// What row `r` reads for the given injections; `push` has the layout of
    /// `w`, without pot corrections: those are part of `z` already.
    pub fn reading(&self, r: usize, push: &[f64]) -> f64 {
        push.iter().zip(self.z[r..].iter().step_by(self.rows)).map(|(w, z)| w * z).sum()
    }

    /// The physical current of port `j`.
    pub fn port_amps(&self, j: usize) -> f64 {
        self.w[j] + self.tilt[j] * self.y[j]
    }

    /// Put the running state into `to`.
    pub fn save(&self, to: &mut Snapshot) {
        to.w.copy_from_slice(&self.w);
        for j in 0..self.np {
            to.w[j] = self.port_amps(j);
        }
        to.y.copy_from_slice(&self.y);
        to.v.copy_from_slice(&self.v);
        to.v1.copy_from_slice(&self.v1);
        to.is.copy_from_slice(&self.is);
    }

    pub fn restore(&mut self, from: &Snapshot) {
        self.w.copy_from_slice(&from.w);
        self.y.copy_from_slice(&from.y);
        for j in 0..self.np {
            self.w[j] -= self.tilt[j] * self.y[j];
        }
        self.v.copy_from_slice(&from.v);
        self.v1.copy_from_slice(&from.v1);
        self.is.copy_from_slice(&from.is);
        self.truce = 0;
        self.lu_slope.clear();
        self.wake_all();
    }

    /// Is every number in the running state usable?
    pub fn healthy(&self) -> bool {
        let fine = |v: &f64| v.abs() < 1e9;
        self.w.iter().all(fine) && self.y.iter().all(fine)
    }

    pub fn outputs(&self) -> &[f64] {
        &self.y[self.np + self.ns..][..self.no]
    }

    /// Advance one step. Inputs are already in `w`.
    #[inline(always)]
    pub fn step(&mut self) {
        let (np, rows) = (self.np, self.rows);
        self.base.fill(0.0);
        multiply_add(&self.z[np * rows..], rows, &self.w[np..], &mut self.base);
        if np > 0 {
            self.solve_devices();
        } else {
            self.y.copy_from_slice(&self.base);
        }
        for k in 0..self.ns {
            let gv = self.g[k] * self.y[np + k];
            let h = &mut self.w[np + k];
            if self.cap[k] {
                let i = gv - *h;
                *h = gv + self.beta[k] * i;
                self.is[k] = i;
            } else {
                let i = gv + *h;
                *h = i + self.beta[k] * gv;
                self.is[k] = i;
            }
        }
        self.stats.steps += 1;
        self.truce = self.truce.saturating_sub(1);
    }

    /// Find the port currents that agree with the port voltages they cause,
    /// and with them all readings.
    #[inline(always)]
    fn solve_devices(&mut self) {
        let np = self.np;
        // Extrapolate: junction voltages move smoothly at this rate.
        for (n, &j) in self.live.iter().enumerate() {
            let v = self.v[j];
            self.good[n] = v;
            self.u[n] = self.laws[j].limit(2.0 * v - self.v1[j], v, &self.corners[j]);
        }
        let mut spent = 0;
        loop {
            if self.stale {
                self.gather();
            }
            for (n, &j) in self.live.iter().enumerate() {
                self.p[n] = self.base[j];
            }
            let found = self.newton(PLAIN_ITERATIONS, &mut spent);
            if !found || self.falling() {
                self.rescue(found, &mut spent);
            }
            self.y.copy_from_slice(&self.base);
            for (n, &j) in self.live.iter().enumerate() {
                self.w[j] = self.i[n];
                axpy(self.i[n], &self.z[j * self.rows..], &mut self.y);
            }
            if !self.wake() || spent >= MAX_ITERATIONS {
                break;
            }
        }
        std::mem::swap(&mut self.v, &mut self.v1);
        self.v.copy_from_slice(&self.y[..np]);
        if std::mem::take(&mut self.lost) {
            for (n, &j) in self.live.iter().enumerate() {
                self.v[j] = self.u[n];
                self.v1[j] = self.u[n];
            }
        }
        if self.stats.steps.is_multiple_of(HOUSEKEEPING) {
            self.housekeeping();
        }
        self.stats.iterations += spent as u64;
        self.stats.worst = self.stats.worst.max(spent as u32);
    }

    #[inline(always)]
    fn is_quiet(&self, j: usize, v: f64) -> bool {
        let (lo, hi) = self.quiet[j];
        v > lo && v < hi
    }

    /// Did a sleeping port come to life? Then let it join the solution.
    #[inline(always)]
    fn wake(&mut self) -> bool {
        let quiet = |j: &usize| self.is_quiet(*j, self.y[*j]);
        if self.asleep.iter().all(quiet) {
            return false;
        }
        self.wake_sleepers();
        true
    }

    #[cold]
    #[inline(never)]
    fn wake_sleepers(&mut self) {
        for n in (0..self.asleep.len()).rev() {
            let j = self.asleep[n];
            if !self.is_quiet(j, self.y[j]) {
                self.asleep.swap_remove(n);
                self.naps[j] = 0;
                let u = self.laws[j].limit(self.y[j], self.v[j], &self.corners[j]);
                // Insert in order; there is room, for capacity is `np`.
                let at = self.live.partition_point(|l| *l < j);
                self.live.insert(at, j);
                let m = self.live.len();
                for t in [&mut self.u, &mut self.good] {
                    t.copy_within(at..m - 1, at + 1);
                }
                self.u[at] = u;
                self.good[at] = self.v[j];
            }
        }
        self.stale = true;
    }

    fn housekeeping(&mut self) {
        for (n, &j) in self.live.iter().enumerate() {
            let slope = self.slope[n] + self.tilt[j];
            self.mean[j] += 0.2 * (slope - self.mean[j]);
        }
        if self.asleep.iter().any(|&j| self.regenerative(j)) {
            self.wake_all();
            return;
        }
        self.retilt();
        self.nap();
    }

    /// Adjust the tilt of one port, if any needs it.
    fn retilt(&mut self) -> bool {
        let wanted = self.live.iter().find_map(|&j| {
            let (g, tilt) = (self.mean[j], self.tilt[j]);
            let impedance = self.z[j * self.rows + j].abs();
            if g < tilt {
                Some((j, if g > 1e-9 { 0.5 * g } else { 0.0 }))
            } else if impedance * g > STIFF && g > 3.0 * tilt && g > 1e-9 {
                Some((j, 0.5 * g))
            } else {
                None
            }
        });
        if let Some((j, g)) = wanted {
            self.set_tilt(j, g);
        }
        wanted.is_some()
    }

    /// Put ports that have carried nothing for a while to sleep.
    fn nap(&mut self) {
        let mut tired = false;
        for &j in &self.live {
            let off = self.tilt[j] == 0.0
                && self.is_quiet(j, self.v[j])
                && !self.regenerative(j);
            self.naps[j] = if off { self.naps[j].saturating_add(1) } else { 0 };
            tired |= self.naps[j] >= NAP_PATIENCE;
        }
        if tired {
            let (naps, asleep, w) = (&self.naps, &mut self.asleep, &mut self.w);
            self.live.retain(|&j| {
                let stay = naps[j] < NAP_PATIENCE;
                if !stay {
                    w[j] = 0.0;
                    asleep.push(j);
                }
                stay
            });
            self.stale = true;
        }
    }

    /// Collect the part of `z` between live ports.
    fn gather(&mut self) {
        let stride = padded(self.live.len());
        for (c, &j) in self.live.iter().enumerate() {
            let col = &self.z[j * self.rows..][..self.np];
            for (r, &i) in self.live.iter().enumerate() {
                self.k[c * stride + r] = col[i];
            }
        }
        if self.lu.n != self.live.len() {
            self.lu_slope.clear();
        }
        self.stale = false;
    }

    /// Newton's method from `u` for the open-circuit voltages `p`.
    #[inline(always)]
    fn newton(&mut self, budget: usize, spent: &mut usize) -> bool {
        for _ in 0..budget {
            *spent += 1;
            if self.iterate::<false>() {
                return true;
            }
        }
        false
    }

    /// One Newton iteration. Updates `u` and the port currents; true when
    /// done, in which case the currents are linearised about the last point,
    /// so that the linear network is satisfied exactly.
    ///
    /// With `BRAKED`, iterations follow the circuit's own movement in fast
    /// motion: op-amps get a capacitor that slows them down. In circuits
    /// without any, junctions are held back instead, but only in what they
    /// are expected to do, not in the currents that result.
    #[inline(always)]
    fn iterate<const BRAKED: bool>(&mut self) -> bool {
        let m = self.live.len();
        if m == 0 {
            return true;
        }
        let stride = padded(m);
        let mut prev = 0.0;
        for (n, &j) in self.live.iter().enumerate() {
            let u = self.u[n];
            let (i, slope, cross) = self.laws[j].eval(u, prev);
            self.i[n] = i - self.tilt[j] * u;
            self.slope[n] = slope - self.tilt[j];
            self.cross[n] = cross;
            prev = u;
        }
        // f = p + K·i − u
        for ((f, p), u) in self.f[..m].iter_mut().zip(&self.p).zip(&self.u) {
            *f = p - u;
        }
        multiply_add(&self.k, stride, &self.i[..m], &mut self.f[..stride]);

        // Solve (1 − K·D) du = f, if possible with the factors at hand,
        // refining; the step it takes ends in `f`, linearised currents in `i`.
        let mut fresh = false;
        if BRAKED {
            self.apply_brakes(1.0);
        }
        if BRAKED || !self.factors_fit() {
            self.factorise();
            fresh = true;
        }
        if BRAKED && !self.slow_amps {
            self.apply_brakes(-1.0);
        }
        self.r[..stride].copy_from_slice(&self.f[..stride]);
        self.du[..stride].fill(0.0);
        let mut exact = fresh;
        for _ in 0..REFINEMENTS {
            self.lu.solve(&self.r, &mut self.x);
            for n in 0..m {
                let mut di = self.slope[n] * self.x[n];
                if self.cross[n] != 0.0 {
                    di += self.cross[n] * self.x[n - 1];
                }
                self.i[n] += di;
                axpy(di, &self.k[n * stride..], &mut self.f[..stride]);
            }
            if fresh {
                break;
            }
            // `f` is now the step taken by the network, `du` the step the
            // currents assumed; the difference is the next right-hand side.
            let mut left = 0.0f64;
            for (n, &j) in self.live.iter().enumerate() {
                self.du[n] += self.x[n];
                self.r[n] = self.f[n] - self.du[n];
                left = left.max(self.r[n].abs() * self.sharpness[j]);
            }
            if left < REFINED {
                exact = true;
                break;
            }
        }
        if BRAKED && self.slow_amps {
            self.apply_brakes(-1.0);
        }
        if !exact {
            self.lu_slope.clear();
        }

        // A braked iteration is done when it has all but come to rest.
        let tolerance = if BRAKED { AT_REST } else { TOLERANCE };
        let mut done = exact;
        for (n, &j) in self.live.iter().enumerate() {
            let old = self.u[n];
            let want = old + self.f[n];
            let new = self.laws[j].limit(want, old, &self.corners[j]);
            done &= (want - old).abs() * self.sharpness[j] < tolerance && new == want;
            self.u[n] = new;
        }
        done
    }

    fn apply_brakes(&mut self, sign: f64) {
        for (g, brake) in self.slope.iter_mut().zip(&self.brake[..self.live.len()]) {
            *g += sign * brake;
        }
    }

    /// Are the slopes close enough to those the factors were made with for
    /// refinement to converge quickly?
    #[inline(always)]
    fn factors_fit(&self) -> bool {
        let m = self.live.len();
        if self.lu_slope.len() != 2 * m {
            return false;
        }
        let stride = padded(m);
        let (own, cross) = self.lu_slope.split_at(m);
        let mut fit = true;
        for n in 0..m {
            let k = self.k[n * stride + n];
            fit &= ((self.slope[n] - own[n]) * k).abs() <= DRIFT * (1.0 - own[n] * k).abs();
            fit &= (self.cross[n] - cross[n]).abs() <= DRIFT * cross[n];
        }
        fit
    }

    /// Factor 1 − K·D at the present slopes.
    #[inline(always)]
    fn factorise(&mut self) {
        let m = self.live.len();
        let stride = padded(m);
        for n in 0..m {
            let col = &mut self.lu.upper[n * stride..][..stride];
            let g = -self.slope[n];
            for (to, k) in col.iter_mut().zip(&self.k[n * stride..]) {
                *to = g * k;
            }
            if n + 1 < m && self.cross[n + 1] != 0.0 {
                axpy(-self.cross[n + 1], &self.k[(n + 1) * stride..], col);
            }
            col[n] += 1.0;
        }
        self.lu.factor(m);
        self.lu_slope.clear();
        self.lu_slope.extend_from_slice(&self.slope[..m]);
        self.lu_slope.extend_from_slice(&self.cross[..m]);
    }

    /// Does op-amp clamp `j` sit in a loop of positive feedback that is
    /// faster than the step size?
    fn regenerative(&self, j: usize) -> bool {
        self.clamps[j] && self.z[j * self.rows + j] > 0.0
    }

    /// Is the solution one that the real circuit would fall away from
    /// within a step, like a trigger half way between its rails? Integrating
    /// with steps this long would balance it there for ever.
    #[inline(always)]
    fn falling(&mut self) -> bool {
        if self.live.is_empty() || self.truce > 0 {
            return false;
        }
        self.runaway != self.lu.negative || self.between_rails()
    }

    /// Is there an op-amp with fast positive feedback that neither its rails
    /// nor anything else holds?
    #[inline(always)]
    fn between_rails(&mut self) -> bool {
        let stride = padded(self.live.len());
        for n in 0..self.live.len() {
            let k = self.k[n * stride + n];
            let loose = self.clamps[self.live[n]] && k > 0.0 && self.slope[n] * k < 1.0;
            if loose && self.pushes_back(n) {
                return true;
            }
        }
        false
    }

    /// Would live port `n` answer a current with the wrong sign, all other
    /// junctions considered?
    #[cold]
    #[inline(never)]
    fn pushes_back(&mut self, n: usize) -> bool {
        let stride = padded(self.live.len());
        self.lu.solve(&self.k[n * stride..][..stride], &mut self.x);
        self.x[n] > 0.0
    }

    /// Newton's method found nothing near the last solution, or something
    /// unstable (`falling`).
    #[cold]
    #[inline(never)]
    fn rescue(&mut self, falling: bool, spent: &mut usize) {
        self.stats.fallbacks += 1;
        self.home.copy_from_slice(&self.good);
        self.p1.copy_from_slice(&self.p);
        if !falling && self.step_sources(spent) && !self.falling() {
            return;
        }
        self.p.copy_from_slice(&self.p1);
        if self.topple(spent) {
            if self.falling() {
                self.truce = TRUCE;
            }
            return;
        }
        // Give up on this step: go where the tangents at the last solution
        // lead, but remember believable junction voltages.
        self.stats.unconverged += 1;
        self.u.copy_from_slice(&self.home);
        self.lu_slope.clear();
        self.iterate::<false>();
        self.lost = true;
    }

    /// Follow the way the circuit falls until it comes to rest.
    fn topple(&mut self, spent: &mut usize) -> bool {
        self.u.copy_from_slice(&self.home);
        let stride = padded(self.live.len());
        // Op-amps are the slowest part of any loop they are in.
        self.slow_amps = self.live.iter().any(|&j| self.clamps[j]);
        for (n, &j) in self.live.iter().enumerate() {
            let slow = self.clamps[j] == self.slow_amps;
            let impedance = self.k[n * stride + n].abs().max(1e-3);
            self.brake[n] = if slow { BRAKE / impedance } else { 0.0 };
            if self.clamps[j] {
                // A nudge, in case it is balanced perfectly.
                self.u[n] += 1e-3f64.copysign(self.home[n] - self.p[n]);
            }
        }
        for _ in 0..TOPPLING {
            *spent += 1;
            if self.iterate::<true>() {
                // Beware: it starts slowly, too.
                self.factorise();
                if !self.falling() {
                    break;
                }
            }
        }
        self.lu_slope.clear();
        self.newton(PLAIN_ITERATIONS, spent)
    }

    /// Walk from the last solution to the new target in steps small enough
    /// to follow.
    fn step_sources(&mut self, spent: &mut usize) -> bool {
        let m = self.live.len();
        let stride = padded(m);
        // The last voltages solve the circuit exactly for this target.
        let mut prev = 0.0;
        self.p0.copy_from_slice(&self.good);
        for (n, &j) in self.live.iter().enumerate() {
            let i = self.laws[j].eval(self.good[n], prev).0 - self.tilt[j] * self.good[n];
            prev = self.good[n];
            axpy(-i, &self.k[n * stride..], &mut self.p0[..stride]);
        }
        let (mut t, mut dt) = (0.0, 0.25);
        let end = *spent + STEPPING;
        while t < 1.0 {
            let next = f64::min(t + dt, 1.0);
            for n in 0..m {
                self.p[n] = self.p0[n] + (self.p1[n] - self.p0[n]) * next;
            }
            self.u.copy_from_slice(&self.good);
            if self.newton(6, spent) {
                t = next;
                dt *= 2.0;
                self.good.copy_from_slice(&self.u);
            } else if *spent < end {
                dt *= 0.25;
            } else {
                return false;
            }
        }
        true
    }
}
