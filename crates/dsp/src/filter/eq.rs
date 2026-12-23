//! Equalisers and the crossover.
//!
//! EQ bands use the matched design of Vicanek: poles by impulse invariance,
//! zeros so that the magnitude equals the analog prototype at DC, at the
//! centre and at Nyquist. The result is realised as a state variable section
//! rather than a direct form, so coefficients can be interpolated freely.

use super::parts::{ThreeBand, audio, flush, lim, prewarp};
use crate::kernel::{BLOCK, Kernel};
use crate::math::db_to_gain;
use std::f64::consts::PI;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Bell,
    LowShelf,
    HighShelf,
    LowCut,
    HighCut,
}

/// State variable realisation: cutoff, damping and output mix.
#[derive(Clone, Copy, Debug)]
pub struct Coefs {
    pub g: f32,
    pub k: f32,
    pub hp: f32,
    pub bp: f32,
    pub lp: f32,
}

const FLAT: Coefs = Coefs { g: 0.1, k: 1.0, hp: 1.0, bp: 1.0, lp: 1.0 };

impl Coefs {
    fn zip(self, o: Self, f: impl Fn(f32, f32) -> f32) -> Self {
        Self {
            g: f(self.g, o.g),
            k: f(self.k, o.k),
            hp: f(self.hp, o.hp),
            bp: f(self.bp, o.bp),
            lp: f(self.lp, o.lp),
        }
    }
    /// Squared magnitude at the frequency whose tan(ω/2) is `t`.
    pub fn power(&self, t: f32) -> f32 {
        let u = t / self.g;
        let (a, b) = (self.lp - self.hp * u * u, self.bp * u);
        let (c, d) = (1.0 - u * u, self.k * u);
        (a * a + b * b) / (c * c + d * d).max(1e-20)
    }
}

/// Biquad with `a0 = 1` to the state variable form with the same response.
fn realise(a1: f64, a2: f64, b: [f64; 3]) -> Coefs {
    let (dc, ny) = (1.0 + a1 + a2, 1.0 - a1 + a2);
    let g = (dc / ny).sqrt();
    let side = 2.0 / (ny * g);
    Coefs {
        g: g as f32,
        k: ((1.0 - a2) * side) as f32,
        hp: ((b[0] - b[1] + b[2]) / ny) as f32,
        bp: ((b[0] - b[2]) * side) as f32,
        lp: ((b[0] + b[1] + b[2]) / dc) as f32,
    }
}

/// Matched digital poles for an analog pole pair at `w` rad/sample.
fn poles(w: f64, q: f64) -> (f64, f64) {
    let z = 0.5 / q;
    let e = (-z * w).exp();
    let c = if z <= 1.0 {
        ((1.0 - z * z).sqrt() * w).cos()
    } else {
        ((z * z - 1.0).sqrt() * w).cosh()
    };
    (-2.0 * e * c, e * e)
}

/// Magnitude basis of a biquad at one frequency (φ₀, φ₁, φ₂).
fn phi(w: f64) -> [f64; 3] {
    let p1 = (0.5 * w).sin().powi(2);
    [1.0 - p1, p1, 4.0 * p1 * (1.0 - p1)]
}

/// Design one band. `hz` and `q` must already be in a sane range.
pub fn design(shape: Shape, hz: f32, gain_db: f32, q: f32, sr: f32) -> Coefs {
    let w = 2.0 * PI * (hz as f64 / sr as f64).min(0.47);
    let q = q as f64;
    match shape {
        Shape::LowCut | Shape::HighCut => cut(shape, w, q),
        _ if gain_db.abs() < 1e-4 => {
            let (a1, a2) = poles(w, q);
            realise(a1, a2, [1.0, a1, a2])
        }
        _ => boost(shape, w, gain_db as f64, q),
    }
}

fn cut(shape: Shape, w: f64, q: f64) -> Coefs {
    let (a1, a2) = poles(w, q);
    let p = phi(w);
    let (dc, ny) = (1.0 + a1 + a2, 1.0 - a1 + a2);
    let at = dc * dc * p[0] + ny * ny * p[1] - 4.0 * a2 * p[2];
    if shape == Shape::LowCut {
        let b0 = q * at.sqrt() / (4.0 * p[1]);
        realise(a1, a2, [b0, -2.0 * b0, b0])
    } else {
        let r = ((at * q * q - dc * dc * p[0]) / p[1]).max(0.0).sqrt();
        let b0 = 0.5 * (dc + r);
        realise(a1, a2, [b0, dc - b0, 0.0])
    }
}

/// Bells and shelves. Only one direction of each is designed directly (the
/// one whose poles lie at or below the corner, away from Nyquist); the other
/// is its exact inverse, so boost and cut of the same amount cancel.
fn boost(shape: Shape, w: f64, db: f64, q: f64) -> Coefs {
    let up = shape != Shape::HighShelf;
    let direct = (db > 0.0) == up;
    let db = if direct { db } else { -db };
    let a = 10f64.powf(db / 40.0);
    // Analog prototype at the normalised frequency x: squared magnitude.
    let mag = |x: f64| -> f64 {
        let x2 = x * x;
        let ratio = |n: (f64, f64), d: (f64, f64)| (n.0 * n.0 + n.1 * n.1) / (d.0 * d.0 + d.1 * d.1);
        let side = a.sqrt() / q * x;
        match shape {
            Shape::Bell => ratio((1.0 - x2, x * a / q), (1.0 - x2, x / (a * q))),
            Shape::LowShelf => a * a * ratio((a - x2, side), (1.0 - a * x2, side)),
            _ => a * a * ratio((1.0 - a * x2, side), (a - x2, side)),
        }
    };
    let (pole_w, pole_q) = match shape {
        Shape::Bell => (w, a * q),
        Shape::LowShelf => (w / a.sqrt(), q),
        _ => (w * a.sqrt(), q),
    };
    let (a1, a2) = poles(pole_w, pole_q);
    let (dc, ny) = (1.0 + a1 + a2, 1.0 - a1 + a2);
    let p = phi(w);
    let at = dc * dc * p[0] + ny * ny * p[1] - 4.0 * a2 * p[2];
    let b_dc = dc * dc * mag(0.0);
    let b_ny = ny * ny * mag(PI / w);
    let b2 = (at * mag(1.0) - b_dc * p[0] - b_ny * p[1]) / p[2];
    let (r0, r1) = (b_dc.sqrt(), b_ny.sqrt());
    let h = 0.5 * (r0 + r1);
    let b0 = 0.5 * (h + (h * h + b2).max(0.0).sqrt());
    let b = [b0, 0.5 * (r0 - r1), -b2 / (4.0 * b0)];
    if direct {
        realise(a1, a2, b)
    } else {
        realise(b[1] / b0, b[2] / b0, [1.0 / b0, a1 / b0, a2 / b0])
    }
}

// ---------------------------------------------------------------------------

/// Frames between coefficient updates; they are interpolated in between.
const HOP: usize = 8;

/// One section for `L` channels with ramped coefficients.
#[derive(Clone, Copy)]
struct Band<const L: usize> {
    now: Coefs,
    target: Coefs,
    step: Coefs,
    moving: bool,
    s1: [f32; L],
    s2: [f32; L],
}

impl<const L: usize> Band<L> {
    fn new() -> Self {
        Self {
            now: FLAT,
            target: FLAT,
            step: FLAT,
            moving: false,
            s1: [0.0; L],
            s2: [0.0; L],
        }
    }

    /// Head for `to` over the next hop, or jump there on the first block.
    fn aim(&mut self, to: Coefs, jump: bool) {
        self.target = to;
        self.now = if jump { to } else { self.now };
        self.step = to.zip(self.now, |t, n| (t - n) * (1.0 / HOP as f32));
        self.moving = !jump;
    }

    /// Finish the ramp exactly at the hop boundary.
    fn arrive(&mut self) {
        self.now = self.target;
        self.moving = false;
    }

    /// Unity at every frequency, so the section can be skipped.
    fn is_flat(&self) -> bool {
        !self.moving && self.now.hp == 1.0 && self.now.lp == 1.0 && self.now.bp == self.now.k
    }

    fn run(&mut self, x: &mut [[f32; L]]) {
        if self.is_flat() {
            self.s1 = [0.0; L];
            self.s2 = [0.0; L];
            return;
        }
        let mut c = self.now;
        let (mut s1, mut s2) = (self.s1, self.s2);
        let mut d = 1.0 / (1.0 + c.g * (c.g + c.k));
        for x in x.iter_mut() {
            if self.moving {
                c = c.zip(self.step, |a, b| a + b);
                d = 1.0 / (1.0 + c.g * (c.g + c.k));
            }
            for l in 0..L {
                let hp = (x[l] - (c.g + c.k) * s1[l] - s2[l]) * d;
                let v1 = c.g * hp;
                let bp = v1 + s1[l];
                s1[l] = bp + v1;
                let v2 = c.g * bp;
                let lp = v2 + s2[l];
                s2[l] = lp + v2;
                x[l] = c.hp * hp + c.bp * bp + c.lp * lp;
            }
        }
        self.now = c;
        (self.s1, self.s2) = (s1, s2);
    }

    fn flush(&mut self) {
        self.s1.iter_mut().chain(&mut self.s2).for_each(flush);
    }

    fn still(&self) -> bool {
        self.s1.iter().chain(&self.s2).all(|s| *s == 0.0)
    }
}

/// A section at rest, multiplied out: the next state and the output as plain
/// sums of input and state. The usual form waits for seven operations in a
/// row before it can start on the next sample, this one for three.
#[derive(Clone, Copy)]
struct Resting<const L: usize> {
    /// Weights of (input, s1, s2) in the next s1, the next s2 and the output.
    to1: [f32; 3],
    to2: [f32; 3],
    out: [f32; 3],
    s1: [f32; L],
    s2: [f32; L],
}

impl<const L: usize> Resting<L> {
    const NONE: Self = Self { to1: [0.0; 3], to2: [0.0; 3], out: [0.0; 3], s1: [0.0; L], s2: [0.0; L] };

    fn new(b: &Band<L>) -> Self {
        // In double precision: some weights are close to one.
        let [g, k, hp, bp, lp] = [b.now.g, b.now.k, b.now.hp, b.now.bp, b.now.lp].map(f64::from);
        let d = 1.0 / (1.0 + g * (g + k));
        let high = [d, -d * (g + k), -d];
        let band = [g * high[0], g * high[1] + 1.0, g * high[2]];
        let low = [g * band[0], g * band[1], g * band[2] + 1.0];
        let sum = |i: usize| (hp * high[i] + bp * band[i] + lp * low[i]) as f32;
        Self {
            to1: [2.0 * band[0], 2.0 * band[1] - 1.0, 2.0 * band[2]].map(|v| v as f32),
            to2: [2.0 * low[0], 2.0 * low[1], 2.0 * low[2] - 1.0].map(|v| v as f32),
            out: [sum(0), sum(1), sum(2)],
            s1: b.s1,
            s2: b.s2,
        }
    }

    #[inline(always)]
    fn tick(&mut self, x: [f32; L]) -> [f32; L] {
        let mut y = [0.0; L];
        for l in 0..L {
            let (x, s1, s2) = (x[l], self.s1[l], self.s2[l]);
            self.s1[l] = (x * self.to1[0] + s2 * self.to1[2]) + s1 * self.to1[1];
            self.s2[l] = (x * self.to2[0] + s1 * self.to2[1]) + s2 * self.to2[2];
            y[l] = (x * self.out[0] + s1 * self.out[1]) + s2 * self.out[2];
        }
        y
    }
}

/// Run `N` resting sections one after the other, side by side in time: while
/// one waits for its feedback the others use the adders.
fn cascade<const L: usize, const N: usize>(mut bands: [&mut Band<L>; N], x: &mut [[f32; L]]) {
    let mut parts = [Resting::NONE; N];
    for (p, b) in parts.iter_mut().zip(&bands) {
        *p = Resting::new(b);
    }
    for x in x {
        for p in &mut parts {
            *x = p.tick(*x);
        }
    }
    for (p, b) in parts.iter().zip(&mut bands) {
        (b.s1, b.s2) = (p.s1, p.s2);
        b.flush();
    }
}

/// Split a block at hop boundaries: calls `f(from, len, at_boundary)`.
#[inline(always)]
fn hops(phase: &mut usize, n: usize, mut f: impl FnMut(usize, usize, bool)) {
    let mut at = 0;
    while at < n {
        let len = (HOP - *phase).min(n - at);
        f(at, len, *phase == 0);
        at += len;
        *phase = (*phase + len) % HOP;
    }
}

// ---------------------------------------------------------------------------

pub struct EqBand {
    sr: f32,
    shape: Shape,
    band: Band<1>,
    key: Option<[f32; 3]>,
    phase: usize,
}

impl EqBand {
    pub fn new(sr: f32, mode: u32) -> Self {
        let shape = match mode {
            1 => Shape::LowShelf,
            2 => Shape::HighShelf,
            3 => Shape::LowCut,
            4 => Shape::HighCut,
            _ => Shape::Bell,
        };
        Self { sr, shape, band: Band::new(), key: None, phase: 0 }
    }
}

impl Kernel for EqBand {
    fn process_steady(&mut self, steady: u32, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        let key = || [lim(i[1][0], 10.0, 24_000.0), lim(i[2][0], -48.0, 48.0), lim(i[3][0], 0.05, 40.0)];
        if steady & 0b1110 != 0b1110 || self.band.moving || n > BLOCK || self.key != Some(key()) {
            return self.process(i, o);
        }
        self.phase = (self.phase + n) % HOP;
        let mut x = [[0.0; 1]; BLOCK];
        for (x, s) in x.iter_mut().zip(i[0]) {
            x[0] = audio(*s);
        }
        let resting = self.band.still() && x[..n].iter().all(|x| x[0] == 0.0);
        if !(self.band.is_flat() || resting) {
            cascade([&mut self.band], &mut x[..n]);
        }
        for (o, x) in o[0].iter_mut().zip(&x) {
            *o = x[0];
        }
    }
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        let mut x = [[0.0; 1]; BLOCK];
        for (x, s) in x.iter_mut().zip(i[0]) {
            x[0] = audio(*s);
        }
        let mut phase = self.phase;
        hops(&mut phase, n, |at, len, boundary| {
            if boundary {
                self.band.arrive();
            }
            if boundary || self.key.is_none() {
                let key = [
                    lim(i[1][at], 10.0, 24_000.0),
                    lim(i[2][at], -48.0, 48.0),
                    lim(i[3][at], 0.05, 40.0),
                ];
                if self.key != Some(key) {
                    let c = design(self.shape, key[0], key[1], key[2], self.sr);
                    self.band.aim(c, self.key.is_none());
                    self.key = Some(key);
                }
            }
            self.band.run(&mut x[at..at + len]);
        });
        self.phase = phase;
        for (o, x) in o[0].iter_mut().zip(&x) {
            *o = x[0];
        }
        self.band.flush();
    }
    fn reset(&mut self) {
        self.band = Band::new();
        self.key = None;
        self.phase = 0;
    }
}

// ---------------------------------------------------------------------------

/// Number of points in the response curve that `eq8` exports.
pub const EQ_CURVE_POINTS: usize = 48;

/// Frequency of point `i` of the response curve `eq8` exports.
pub fn eq_curve_hz(i: usize) -> f32 {
    20.0 * 1000f32.powf(i as f32 / (EQ_CURVE_POINTS - 1) as f32)
}

/// Low shelf, four bells, high shelf: shape and first port.
const TONE: [(Shape, usize); 6] = [
    (Shape::LowShelf, 3),
    (Shape::Bell, 5),
    (Shape::Bell, 8),
    (Shape::Bell, 11),
    (Shape::Bell, 14),
    (Shape::HighShelf, 17),
];
const LOW_CUT: usize = 2;
const HIGH_CUT: usize = 19;
const OUTPUT: usize = 20;
const MAX_CUT: usize = 4;
const MAX_SECTIONS: usize = TONE.len() + 2 * MAX_CUT;

/// Butterworth Qs for 2, 4 and 8 poles.
fn cut_qs(mode: u32) -> &'static [f32] {
    match mode {
        0 => &[0.707_106_8],
        1 => &[0.541_196_1, 1.306_563],
        _ => &[0.509_795_6, 0.601_344_9, 0.899_976_2, 2.562_915_4],
    }
}

pub struct Eq8 {
    sr: f32,
    qs: &'static [f32],
    tone: [Band<2>; 6],
    tone_key: [[f32; 3]; 6],
    cuts: [[Band<2>; MAX_CUT]; 2],
    cut_key: [f32; 2],
    phase: usize,
    fresh: bool,
    out_db: f32,
    /// tan(ω/2) of the points of the exported curve.
    curve: [f32; EQ_CURVE_POINTS],
}

impl Eq8 {
    pub fn new(sr: f32, mode: u32) -> Self {
        Self {
            sr,
            qs: cut_qs(mode),
            tone: [Band::new(); 6],
            tone_key: [[f32::NAN; 3]; 6],
            cuts: [[Band::new(); MAX_CUT]; 2],
            cut_key: [f32::NAN; 2],
            phase: 0,
            fresh: true,
            out_db: 0.0,
            curve: std::array::from_fn(|i| (PI as f32 * (eq_curve_hz(i) / sr).min(0.499)).tan()),
        }
    }

    /// Frequency, gain and Q of a band at frame `at`.
    fn tone_at(i: &[&[f32]], b: usize, at: usize) -> [f32; 3] {
        let (shape, p) = TONE[b];
        let q = if shape == Shape::Bell { i[p + 2][at] } else { 0.707 };
        [lim(i[p][at], 10.0, 24_000.0), lim(i[p + 1][at], -36.0, 36.0), lim(q, 0.05, 40.0)]
    }

    fn cuts_at(i: &[&[f32]], at: usize) -> [f32; 2] {
        [LOW_CUT, HIGH_CUT].map(|p| lim(i[p][at], 10.0, 22_000.0))
    }

    /// Is every band where the ports want it?
    fn settled(&self, i: &[&[f32]]) -> bool {
        !self.fresh
            && self.cut_key == Self::cuts_at(i, 0)
            && (0..TONE.len()).all(|b| self.tone_key[b] == Self::tone_at(i, b, 0))
            && !self.cuts.iter().flatten().chain(&self.tone).any(|b| b.moving)
    }

    /// Read the parameters at frame `at` and aim the bands that changed.
    fn update(&mut self, i: &[&[f32]], at: usize) {
        for (b, (shape, _)) in TONE.iter().enumerate() {
            let key = Self::tone_at(i, b, at);
            if key != self.tone_key[b] {
                self.tone_key[b] = key;
                let c = design(*shape, key[0], key[1], key[2], self.sr);
                self.tone[b].aim(c, self.fresh);
            }
        }
        for (b, hz) in Self::cuts_at(i, at).into_iter().enumerate() {
            if hz == self.cut_key[b] {
                continue;
            }
            self.cut_key[b] = hz;
            // Fade the cut in over the last bit of its range, so "off" is
            // truly flat and sweeping into it is seamless.
            let (shape, on) = if b == 0 {
                (Shape::LowCut, (hz - 10.0) / 10.0)
            } else {
                (Shape::HighCut, (22_000.0 - hz) / 2_000.0)
            };
            let on = lim(on, 0.0, 1.0);
            for (band, q) in self.cuts[b].iter_mut().zip(self.qs) {
                let mut c = design(shape, hz, 0.0, *q, self.sr);
                c.hp = 1.0 + (c.hp - 1.0) * on;
                c.lp = 1.0 + (c.lp - 1.0) * on;
                c.bp = c.k + (c.bp - c.k) * on;
                band.aim(c, self.fresh);
            }
        }
        self.fresh = false;
    }

    fn sections(&mut self) -> impl Iterator<Item = &mut Band<2>> {
        let n = self.qs.len();
        self.cuts.iter_mut().flat_map(move |c| &mut c[..n]).chain(&mut self.tone)
    }
}

/// All ports of `eq8` but the audio.
const EQ8_KNOBS: u32 = (1 << (OUTPUT + 1)) - 4;

impl Kernel for Eq8 {
    fn process_steady(&mut self, steady: u32, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        if steady & EQ8_KNOBS != EQ8_KNOBS || n > BLOCK || !self.settled(i) {
            return self.process(i, o);
        }
        self.phase = (self.phase + n) % HOP;
        self.out_db = lim(i[OUTPUT][0], -60.0, 36.0);
        let silent = i[0].iter().chain(i[1]).all(|x| *x == 0.0);
        if silent && self.sections().all(|b| b.still()) {
            o.iter_mut().for_each(|o| o.fill(0.0));
            return;
        }
        let mut x = [[0.0; 2]; BLOCK];
        for (s, x) in x[..n].iter_mut().enumerate() {
            *x = [audio(i[0][s]), audio(i[1][s])];
        }
        let g = db_to_gain(self.out_db);
        let mut active: [Option<&mut Band<2>>; MAX_SECTIONS] = Default::default();
        let mut count = 0;
        for b in self.sections().filter(|b| !b.is_flat()) {
            active[count] = Some(b);
            count += 1;
        }
        // Four at a time is as much as the processor can look ahead.
        for part in active[..count].chunks_mut(4) {
            match part {
                [Some(a), Some(b), Some(c), Some(d)] => cascade([a, b, c, d], &mut x[..n]),
                [Some(a), Some(b), Some(c)] => cascade([a, b, c], &mut x[..n]),
                [Some(a), Some(b)] => cascade([a, b], &mut x[..n]),
                _ => part.iter_mut().flatten().for_each(|a| cascade([a], &mut x[..n])),
            }
        }
        for s in 0..n {
            o[0][s] = x[s][0] * g;
            o[1][s] = x[s][1] * g;
        }
    }
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        let mut x = [[0.0; 2]; BLOCK];
        for (s, x) in x[..n].iter_mut().enumerate() {
            *x = [audio(i[0][s]), audio(i[1][s])];
        }
        let mut phase = self.phase;
        hops(&mut phase, n, |at, len, boundary| {
            if boundary {
                self.sections().for_each(Band::arrive);
            }
            if boundary || self.fresh {
                self.update(i, at);
            }
            for b in self.sections() {
                b.run(&mut x[at..at + len]);
            }
        });
        self.phase = phase;
        for s in 0..n {
            let g = db_to_gain(lim(i[OUTPUT][s], -60.0, 36.0));
            o[0][s] = x[s][0] * g;
            o[1][s] = x[s][1] * g;
        }
        self.out_db = lim(i[OUTPUT][n - 1], -60.0, 36.0);
        self.sections().for_each(Band::flush);
    }
    fn reset(&mut self) {
        *self = Self {
            sr: self.sr,
            qs: self.qs,
            curve: self.curve,
            tone: [Band::new(); 6],
            tone_key: [[f32::NAN; 3]; 6],
            cuts: [[Band::new(); MAX_CUT]; 2],
            cut_key: [f32::NAN; 2],
            phase: 0,
            fresh: true,
            out_db: 0.0,
        };
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(EQ_CURVE_POINTS);
        for (o, t) in out[..n].iter_mut().zip(&self.curve) {
            let cuts = self.cuts.iter().flat_map(|c| &c[..self.qs.len()]);
            let p: f32 = cuts.chain(&self.tone).filter(|b| !b.is_flat()).map(|b| b.now.power(*t)).product();
            *o = self.out_db + 10.0 * p.max(1e-12).log10();
        }
        n
    }
}

// ---------------------------------------------------------------------------

pub struct Crossover {
    inv_sr: f32,
    bands: ThreeBand,
}

impl Crossover {
    pub fn new(sr: f32) -> Self {
        Self { inv_sr: 1.0 / sr, bands: ThreeBand::default() }
    }
}

impl Kernel for Crossover {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let lo = prewarp(i[2], self.inv_sr, 10.0);
        let hi = prewarp(i[3], self.inv_sr, 10.0);
        for s in 0..o[0].len() {
            let x = [audio(i[0][s]), audio(i[1][s])];
            // Crossed splits would leave a hole in the middle.
            let b = self.bands.split(x, lo[s], hi[s].max(lo[s]));
            for (k, o) in o.iter_mut().enumerate() {
                o[s] = b[k / 2][k % 2];
            }
        }
        self.bands.flush();
    }
    fn reset(&mut self) {
        self.bands = ThreeBand::default();
    }
}
