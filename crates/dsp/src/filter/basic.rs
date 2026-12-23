//! The per-voice filters: state variable, comb, vowel, tilt, DC, allpass.

use super::parts::{Brighten, Os2, audio, flush, kick, lim, prewarp, tan_pi};
use crate::kernel::{BLOCK, Kernel};
use crate::math::{exp2, sin2pi};

// ---------------------------------------------------------------------------

/// Resonance-dependent, signal-dependent damping: gentle amplitude limiting
/// for high resonance. At zero resonance the filter is exactly linear.
const SELF_LIMIT: f32 = 0.1;

pub struct Svf {
    inv_sr: f32,
    s1: f32,
    s2: f32,
    drive: Drive,
}

impl Svf {
    pub fn new(sr: f32) -> Self {
        Self { inv_sr: 1.0 / sr, s1: 0.0, s2: 0.0, drive: Drive::new(sr) }
    }
}

/// The saturator in front of the state variable filter. The curve is
/// u/√(1+u²), whose first-order antialiased form (x₁+x₀)/(S₁+S₀) needs no
/// special cases; it runs at 2x. While the drive is zero it costs nothing,
/// and it fades in and out over 2 ms because resampling shifts the phase.
struct Drive {
    os: Os2<1, 1>,
    x1: f32,
    bright: Brighten,
    wet: f32,
    fade: f32,
}

impl Drive {
    fn new(sr: f32) -> Self {
        Self { os: Os2::new(), x1: 0.0, bright: Brighten::default(), wet: 0.0, fade: 500.0 / sr }
    }

    fn run(&mut self, x: &mut [f32], drive: &[f32]) {
        if self.wet == 0.0 && !drive.iter().any(|d| *d > 0.0) {
            return;
        }
        for (x, d) in x.iter_mut().zip(drive) {
            let d = lim(*d, 0.0, 1.0);
            let p = 16.0 * d * d;
            let up = self.os.up([*x]);
            let y = up.map(|[v]| {
                let (u0, u1) = (self.x1 * p, v * p);
                let y = (v + self.x1) / ((1.0 + u1 * u1).sqrt() + (1.0 + u0 * u0).sqrt());
                self.x1 = v;
                [self.bright.run(y)]
            });
            let y = self.os.down(y)[0] * (1.0 + (0.35 * p) * (0.35 * p)).sqrt();
            let step = if d > 0.0 { self.fade } else { -self.fade };
            self.wet = (self.wet + step).clamp(0.0, 1.0);
            *x += (y - *x) * self.wet;
        }
        self.bright.flush();
        self.os.flush();
    }

    fn reset(&mut self) {
        self.os.reset();
        self.x1 = 0.0;
        self.bright = Brighten::default();
        self.wet = 0.0;
    }
}

impl Kernel for Svf {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        let g = prewarp(i[1], self.inv_sr, 5.0);
        let mut x = [0.0; BLOCK];
        for (x, s) in x.iter_mut().zip(i[0]) {
            *x = audio(*s);
        }
        self.drive.run(&mut x[..n], i[3]);
        let [low, band, high, notch] = o else { return };
        let (mut s1, mut s2) = (self.s1, self.s2);
        for s in 0..n {
            let r = lim(i[2][s], 0.0, 1.2);
            let k = 2.0 - 2.0 * r + SELF_LIMIT * r * r * s1 * s1;
            let (x, g) = (x[s] + kick(r > 1.0), g[s]);
            let gk = g + k;
            let hp = (x - gk * s1 - s2) / (1.0 + g * gk);
            let v1 = g * hp;
            let bp = v1 + s1;
            s1 = bp + v1;
            let v2 = g * bp;
            let lp = v2 + s2;
            s2 = lp + v2;
            low[s] = lp;
            band[s] = bp;
            high[s] = hp;
            notch[s] = hp + lp;
        }
        (self.s1, self.s2) = (s1, s2);
        flush(&mut self.s1);
        flush(&mut self.s2);
    }
    fn reset(&mut self) {
        (self.s1, self.s2) = (0.0, 0.0);
        self.drive.reset();
    }
}

// ---------------------------------------------------------------------------

/// Shortest loop the six-point interpolator can read.
const MIN_COMB: f32 = 3.0;

pub struct Comb {
    sr: f32,
    buf: Vec<f32>,
    w: usize,
    lp: f32,
    /// Zeros written in a row. Once the whole loop is silent and nothing
    /// comes in, there is nothing to compute.
    quiet: usize,
    /// Cache of the tuning: (freq, damp) → (delay in samples, damping pole).
    key: (f32, f32),
    tuned: (f32, f32),
}

impl Comb {
    pub fn new(sr: f32) -> Self {
        let n = ((sr / 15.0) as usize + 16).next_power_of_two();
        Self {
            sr,
            buf: vec![0.0; n],
            w: 0,
            lp: 0.0,
            quiet: n,
            key: (f32::NAN, f32::NAN),
            tuned: (100.0, 0.0),
        }
    }

    /// Loop delay for `freq` once the damping filter's own phase delay at
    /// that frequency is taken off, so damping does not detune.
    fn tune(&mut self, freq: f32, damp: f32) {
        if (freq, damp) == self.key {
            return;
        }
        self.key = (freq, damp);
        let f = lim(freq, 15.0, self.sr / (MIN_COMB + 0.5));
        let d = lim(damp, 0.0, 1.0);
        let fc = lim(24_000.0 * exp2(-7.0 * d), 1.0, 0.5 * self.sr);
        let b = exp2(-9.064_72 * fc / self.sr) * (d * 20.0).min(1.0);
        let w = f / self.sr;
        let (s, c) = (sin2pi(w), sin2pi(w + 0.25));
        let phase = (b * s).atan2(1.0 - b * c) * std::f32::consts::FRAC_1_PI * 0.5;
        self.tuned = ((1.0 - phase) / w, b);
    }
}

/// Weights of the 5th-order Lagrange interpolator, `t` in 0..1 between the
/// two middle points. In that interval its gain never exceeds one, so it is
/// safe in a loop with full feedback.
#[inline(always)]
fn lagrange6(t: f32) -> [f32; 6] {
    let (a, b, c, d, e) = (t + 2.0, t + 1.0, t - 1.0, t - 2.0, t - 3.0);
    [
        -b * t * c * d * e * (1.0 / 120.0),
        a * t * c * d * e * (1.0 / 24.0),
        -a * b * c * d * e * (1.0 / 12.0),
        a * b * t * d * e * (1.0 / 12.0),
        -a * b * t * c * e * (1.0 / 24.0),
        a * b * t * c * d * (1.0 / 120.0),
    ]
}

/// Transparent below ±2, then bends towards ±4: keeps full feedback bounded.
#[inline(always)]
fn soft_ceiling(x: f32) -> f32 {
    let over = (x.abs() - 2.0).max(0.0);
    let y = x.abs() - over + over / (1.0 + 0.5 * over);
    if x < 0.0 { -y } else { y }
}

impl Kernel for Comb {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        if self.quiet >= self.buf.len() && i[0].iter().all(|x| *x == 0.0) {
            self.lp = 0.0;
            o.iter_mut().for_each(|o| o.fill(0.0));
            return;
        }
        let mask = self.buf.len() - 1;
        let max = (self.buf.len() - 8) as f32;
        for s in 0..o[0].len() {
            self.tune(i[1][s], i[4][s]);
            let (delay, b) = self.tuned;
            let fb = lim(i[2][s], -1.0, 1.0);
            let ff = lim(i[3][s], -1.0, 1.0);
            let d = lim(delay, MIN_COMB, max);
            let whole = d as usize;
            let c = lagrange6(d - whole as f32);
            // buf[w-1] is the sample one step back.
            let base = self.w.wrapping_sub(whole);
            let mut y = 0.0;
            for (j, c) in c.iter().enumerate() {
                y += c * self.buf[base.wrapping_add(2).wrapping_sub(j) & mask];
            }
            self.lp = y + (self.lp - y) * b;
            let v = soft_ceiling(audio(i[0][s]) + fb * self.lp);
            let v = if v.abs() < 1e-15 { 0.0 } else { v };
            self.quiet = if v == 0.0 { self.quiet + 1 } else { 0 };
            self.buf[self.w] = v;
            self.w = (self.w + 1) & mask;
            // Noise through a comb of feedback fb gains 1/√(1−fb²).
            o[0][s] = v * (1.0 - fb * fb).max(0.04).sqrt() + ff * self.lp;
            o[1][s] = self.lp;
        }
        flush(&mut self.lp);
    }
    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.lp = 0.0;
        self.w = 0;
        self.quiet = self.buf.len();
    }
}

// ---------------------------------------------------------------------------

/// Rounded averages of sung vowels: per vowel, five formants as
/// (Hz, level in dB, bandwidth in Hz).
const VOWELS: [[(f32, f32, f32); 5]; 5] = [
    [(660., 0., 80.), (1100., -5., 90.), (2650., -9., 120.), (2950., -11., 130.), (3400., -20., 140.)],
    [(420., 0., 70.), (1750., -11., 85.), (2550., -12., 100.), (3150., -15., 120.), (3650., -20., 120.)],
    [(290., 0., 55.), (2050., -14., 90.), (2850., -15., 100.), (3300., -19., 120.), (3700., -25., 120.)],
    [(420., 0., 70.), (820., -7., 80.), (2600., -16., 100.), (2850., -18., 130.), (3200., -26., 135.)],
    [(340., 0., 50.), (640., -12., 65.), (2500., -20., 100.), (2850., -21., 120.), (3250., -28., 120.)],
];

const FORMANTS: usize = 5;

/// Formant targets as (log2 Hz, log2 gain, log2 bandwidth): all three morph
/// best on a log scale.
type Tract = [[f32; FORMANTS]; 3];

#[derive(Clone)]
pub struct Formant {
    inv_sr: f32,
    table: [Tract; 5],
    s1: [f32; FORMANTS],
    s2: [f32; FORMANTS],
    key: [f32; 3],
    g: [f32; FORMANTS],
    /// Damping, and output gain times damping (constant peak level).
    k: [f32; FORMANTS],
    a: [f32; FORMANTS],
}

impl Formant {
    pub fn new(sr: f32) -> Self {
        let table = VOWELS.map(|v| {
            [
                v.map(|f| f.0.log2()),
                v.map(|f| f.1 / 6.020_6),
                v.map(|f| f.2.log2()),
            ]
        });
        Self {
            inv_sr: 1.0 / sr,
            table,
            s1: [0.0; FORMANTS],
            s2: [0.0; FORMANTS],
            key: [f32::NAN; 3],
            g: [0.0; FORMANTS],
            k: [1.0; FORMANTS],
            a: [0.0; FORMANTS],
        }
    }

    fn tune(&mut self, key: [f32; 3]) {
        if key == self.key {
            return;
        }
        self.key = key;
        let v = lim(key[0], 0.0, 4.0);
        let from = (v as usize).min(3);
        let t = v - from as f32;
        let (a, b) = (&self.table[from], &self.table[from + 1]);
        let scale = 1.0 / lim(key[1], 0.25, 4.0);
        let width = exp2(4.0 * (0.5 - lim(key[2], 0.0, 1.0)));
        for f in 0..FORMANTS {
            let at = |p: usize| exp2(a[p][f] + (b[p][f] - a[p][f]) * t);
            let hz = at(0) * scale;
            self.g[f] = tan_pi(lim(hz * self.inv_sr, 1e-4, 0.45));
            self.k[f] = lim(at(2) * width / at(0), 0.002, 2.0);
            // Narrower peaks pass less of a broadband source: make up half.
            // Alternating signs keep the skirts from cancelling in between.
            let sign = if f % 2 == 0 { 3.4 } else { -3.4 };
            self.a[f] = sign * at(1) * self.k[f] / width.sqrt();
        }
    }
}

impl Kernel for Formant {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let still = self.s1.iter().chain(&self.s2).all(|s| *s == 0.0);
        if still && i[0].iter().all(|x| *x == 0.0) {
            o[0].fill(0.0);
            return;
        }
        for s in 0..o[0].len() {
            self.tune([i[1][s], i[2][s], i[3][s]]);
            let x = audio(i[0][s]);
            let mut band = [0.0; FORMANTS];
            for f in 0..FORMANTS {
                let g = self.g[f];
                let gk = g + self.k[f];
                let hp = (x - gk * self.s1[f] - self.s2[f]) / (1.0 + g * gk);
                let v1 = g * hp;
                let bp = v1 + self.s1[f];
                self.s1[f] = bp + v1;
                self.s2[f] += 2.0 * g * bp;
                band[f] = bp * self.a[f];
            }
            o[0][s] = band.iter().sum();
        }
        self.s1.iter_mut().chain(&mut self.s2).for_each(flush);
    }
    fn reset(&mut self) {
        self.s1 = [0.0; FORMANTS];
        self.s2 = [0.0; FORMANTS];
    }
}

// ---------------------------------------------------------------------------

/// First-order section (A·s + 1)/(s + A) around the pivot: ±tilt at the ends,
/// exactly 0 dB at the pivot.
#[derive(Clone, Copy)]
pub struct TiltCore<const L: usize> {
    s: [f32; L],
}

impl<const L: usize> TiltCore<L> {
    pub fn new() -> Self {
        Self { s: [0.0; L] }
    }
    /// `a` is the gain at the top, `g` the prewarped pivot.
    #[inline(always)]
    pub fn run(&mut self, x: [f32; L], a: f32, g: f32) -> [f32; L] {
        let g = g * a;
        let (h, inv) = (g / (1.0 + g), 1.0 / a);
        std::array::from_fn(|l| {
            let v = (x[l] - self.s[l]) * h;
            let lp = v + self.s[l];
            self.s[l] = lp + v;
            a * (x[l] - lp) + inv * lp
        })
    }
    pub fn flush(&mut self) {
        self.s.iter_mut().for_each(flush);
    }
}

pub struct Tilt {
    inv_sr: f32,
    core: TiltCore<1>,
}

impl Tilt {
    pub fn new(sr: f32) -> Self {
        Self { inv_sr: 1.0 / sr, core: TiltCore::new() }
    }
}

impl Kernel for Tilt {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let g = prewarp(i[2], self.inv_sr, 10.0);
        for (s, y) in o[0].iter_mut().enumerate() {
            let a = exp2(lim(i[1][s], -24.0, 24.0) * 0.166_096_4);
            *y = self.core.run([audio(i[0][s])], a, g[s])[0];
        }
        self.core.flush();
    }
    fn reset(&mut self) {
        self.core = TiltCore::new();
    }
}

// ---------------------------------------------------------------------------

pub struct DcBlock {
    inv_sr: f32,
    /// Double precision: the pole sits within 1e-4 of the unit circle.
    s: f64,
}

impl DcBlock {
    pub fn new(sr: f32) -> Self {
        Self { inv_sr: 1.0 / sr, s: 0.0 }
    }
}

impl Kernel for DcBlock {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let g = prewarp(i[1], self.inv_sr, 0.1);
        for (s, y) in o[0].iter_mut().enumerate() {
            let (x, g) = (audio(i[0][s]) as f64, g[s] as f64);
            let v = (x - self.s) * (g / (1.0 + g));
            let lp = v + self.s;
            self.s = lp + v;
            *y = (x - lp) as f32;
        }
        if self.s.abs() < 1e-18 {
            self.s = 0.0;
        }
    }
    fn reset(&mut self) {
        self.s = 0.0;
    }
}

// ---------------------------------------------------------------------------

const MAX_STAGES: usize = 12;

pub struct Allpass {
    inv_sr: f32,
    stages: usize,
    s: [f32; MAX_STAGES],
}

impl Allpass {
    pub fn new(sr: f32, mode: u32) -> Self {
        Self {
            inv_sr: 1.0 / sr,
            stages: (mode as usize).clamp(1, MAX_STAGES),
            s: [0.0; MAX_STAGES],
        }
    }
}

impl Kernel for Allpass {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let g = prewarp(i[1], self.inv_sr, 5.0);
        for (s, y) in o[0].iter_mut().enumerate() {
            let h = g[s] / (1.0 + g[s]);
            let mut x = audio(i[0][s]);
            for z in &mut self.s[..self.stages] {
                let v = (x - *z) * h;
                let lp = v + *z;
                *z = lp + v;
                x = 2.0 * lp - x;
            }
            *y = x;
        }
        self.s.iter_mut().for_each(flush);
    }
    fn reset(&mut self) {
        self.s = [0.0; MAX_STAGES];
    }
}
