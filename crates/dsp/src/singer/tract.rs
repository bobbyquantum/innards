//! The vocal tract: a cascade of formant resonators with nasal poles and
//! zeros for everything voiced or breathed, and a parallel branch for noise
//! made at a constriction.
//!
//! A real tract has an endless series of resonances. Leave out all but the
//! first few, as formant synthesisers do, and the highs come out tens of
//! decibels too weak (the "higher-pole correction"). So this one starts from
//! a complete neutral tube, resonances at ½, 1½, 2½ … spacings right up to
//! Nyquist, which has a flat envelope. Then five pole-zero sections each
//! take one of its low resonances out and put a formant of speech in.

use std::f32::consts::PI;

/// Formants that move with speech.
pub const FORMANTS: usize = 5;
/// Most resonances in the neutral tube.
const STAGES: usize = 44;
/// Their spacing for an average man.
pub const SPACING: f32 = 1000.0;

/// Seconds it takes to exchange the neutral tube for another.
const CHANGE: f32 = 0.012;

/// Losses of the neutral tube's resonances: growing, uneven, as in a throat.
fn neutral_bw(k: usize) -> f32 {
    let k = k as f32;
    100.0 + 55.0 * k + 25.0 * (k * 2.4).sin()
}

/// Coefficients (cos, sin, gain) of a rotating two-pole resonance: its pole
/// is at the given frequency and bandwidth, its gain at DC is 1.
fn rotation(hz: f32, bw: f32, sr: f32) -> [f64; 3] {
    let r = (-std::f64::consts::PI * (bw / sr) as f64).exp();
    let (s, c) = (std::f64::consts::TAU * (hz / sr) as f64).sin_cos();
    [r * c, r * s, (1.0 - 2.0 * r * c + r * r) / (r * s)]
}

/// The neutral tube, all-pole. Each stage reads the output its neighbour had
/// one sample ago, so that all of them can be computed at once; the half
/// millisecond of delay doesn't matter. In double precision, because single
/// stages boost and cut the treble by up to 60 dB.
struct Neutral {
    used: usize,
    cos: [f64; STAGES],
    sin: [f64; STAGES],
    gain: [f64; STAGES],
    u: [f64; STAGES],
    v: [f64; STAGES],
    /// Two real poles at Nyquist, see `resize`.
    edge_pole: f32,
    edge: [f32; 2],
}

impl Neutral {
    fn new() -> Self {
        Self {
            used: 1,
            cos: [0.0; STAGES],
            sin: [0.0; STAGES],
            gain: [0.0; STAGES],
            u: [0.0; STAGES],
            v: [0.0; STAGES],
            edge_pole: 0.0,
            edge: [0.0; 2],
        }
    }
    fn clear(&mut self) {
        (self.u, self.v) = ([0.0; STAGES], [0.0; STAGES]);
        self.edge = [0.0; 2];
    }

    /// Resonances below Nyquist for a size.
    fn count(size: f32, sr: f32) -> usize {
        let step = SPACING * size;
        (0..STAGES).take_while(|k| (*k as f32 + 0.5) * step < 0.5 * sr - 0.15 * step).count().max(FORMANTS)
    }
    fn is_empty(&self) -> bool {
        self.edge == [0.0; 2] && self.v.iter().chain(&self.u).all(|x| *x == 0.0)
    }

    /// The one resonance that is about to cross Nyquist fades out as a pair
    /// of real poles, so that the size can change without steps in the
    /// treble. Only for a tube without sound in it.
    fn resize(&mut self, size: f32, sr: f32) {
        let ny = 0.5 * sr;
        let step = SPACING * size;
        let at = |k: usize| (k as f32 + 0.5) * step;
        let count = Self::count(size, sr);
        let beyond = ((at(count) - ny) / step + 0.15).clamp(0.0, 1.0);
        self.edge_pole = (1.0 - beyond) * (-PI * neutral_bw(count) / sr).exp();
        for i in 0..count {
            // Alternately from the bottom and the top, which cut and boost
            // the extreme highs, to stay near level all along the way.
            let k = if i % 2 == 0 { i / 2 } else { count - 1 - i / 2 };
            [self.cos[i], self.sin[i], self.gain[i]] = rotation(at(k), neutral_bw(k), sr);
        }
        self.used = count;
        for a in [&mut self.u, &mut self.v, &mut self.gain, &mut self.cos, &mut self.sin] {
            a[count..].fill(0.0);
        }
    }

    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let p = self.edge_pole;
        self.edge[0] = (1.0 + p) * x - p * self.edge[0];
        self.edge[1] = (1.0 + p) * self.edge[0] - p * self.edge[1];
        // Four stages at a time, last first, so that each finds its
        // neighbour's previous output still in place.
        let first = self.edge[1] as f64;
        for g in (0..self.used.div_ceil(4)).rev() {
            let i = 4 * g;
            let before = if g > 0 { self.v[i - 1] } else { first };
            let four = |a: &[f64; STAGES]| -> [f64; 4] { [a[i], a[i + 1], a[i + 2], a[i + 3]] };
            let (u, v, c, s, k) = (four(&self.u), four(&self.v), four(&self.cos), four(&self.sin), four(&self.gain));
            let input = [before, v[0], v[1], v[2]];
            let (mut nu, mut nv) = ([0.0; 4], [0.0; 4]);
            for j in 0..4 {
                nu[j] = c[j] * u[j] - s[j] * v[j] + k[j] * input[j];
                nv[j] = s[j] * u[j] + c[j] * v[j];
            }
            self.u[i..i + 4].copy_from_slice(&nu);
            self.v[i..i + 4].copy_from_slice(&nv);
        }
        self.v[self.used - 1] as f32
    }
}

/// Filter state that no sound could have brought about.
fn blown(x: f32) -> bool {
    x.is_nan() || x > 1e6
}

/// Two-pole state-variable filter (trapezoidal), which stays well-behaved
/// while its frequency is moving.
#[derive(Clone, Copy, Default)]
pub struct Svf {
    g: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    s1: f32,
    s2: f32,
}

impl Svf {
    pub fn set(&mut self, hz: f32, bw: f32, sr: f32) {
        let hz = hz.clamp(20.0, 0.45 * sr);
        self.g = (PI * hz / sr).tan();
        self.widen(bw / hz);
    }
    #[inline]
    fn widen(&mut self, k: f32) {
        self.k = k;
        self.a1 = 1.0 / (1.0 + self.g * (self.g + k));
        self.a2 = self.g * self.a1;
        self.a3 = self.g * self.a2;
    }
    /// (band, low)
    #[inline]
    pub fn tick(&mut self, x: f32) -> (f32, f32) {
        let v3 = x - self.s2;
        let v1 = self.a1 * self.s1 + self.a2 * v3;
        let v2 = self.s2 + self.a2 * self.s1 + self.a3 * v3;
        self.s1 = 2.0 * v1 - self.s1;
        self.s2 = 2.0 * v2 - self.s2;
        (v1, v2)
    }
    pub fn clear(&mut self) {
        (self.s1, self.s2) = (0.0, 0.0);
    }
    fn broken(&self) -> bool {
        blown(self.s1.abs() + self.s2.abs())
    }
    fn flush(&mut self) {
        if self.s1.abs() + self.s2.abs() < 1e-15 {
            self.clear();
        }
    }
}

/// Frequency and damping of the bilinear prototype whose digital pole (or
/// zero) sits exactly where [`rotation`] would put it.
fn prototype([hz, bw]: [f32; 2], sr: f32) -> (f32, f32) {
    let r = (-PI * bw / sr).exp();
    let c = 2.0 * r * (2.0 * PI * hz / sr).cos();
    let d = 1.0 + c + r * r;
    let g = ((1.0 - c + r * r) / d).sqrt();
    (g, 2.0 * (1.0 - r * r) / d / g)
}

/// Sections computed at once: five formants, nose, mouth and ring.
const SECTIONS: usize = 8;
const NOSE: usize = FORMANTS;
const MOUTH: usize = FORMANTS + 1;
const RING: usize = FORMANTS + 2;
/// Bandwidth of the ring in Hz.
const RING_WIDE: f32 = 520.0;

/// Resonances, each paired with an antiresonance, unity gain at DC. They
/// glide by ramping their coefficients every sample: steps at control rate
/// would add images of the voice around multiples of 6 kHz.
/// Like the stages of the neutral tube
/// each reads what its neighbour put out one sample ago.
#[derive(Clone, Copy, Default)]
struct Sections {
    c: [[f32; SECTIONS]; 6],
    ramp: [[f32; SECTIONS]; 6],
    s: [[f32; SECTIONS]; 2],
    out: [f32; SECTIONS],
}

impl Sections {
    /// Pole and zero of section `i` as Hz and bandwidth, reached in `n`
    /// samples.
    fn glide(&mut self, i: usize, pole: [f32; 2], (gz, kz): (f32, f32), sr: f32, n: f32) {
        let (g, k) = prototype(pole, sr);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let r = g / gz;
        let to = [a1, g * a1, g * g * a1, k, kz * r, r * r];
        let fresh = self.c[0][i] == 0.0;
        for (j, to) in to.into_iter().enumerate() {
            if fresh {
                self.c[j][i] = to;
            }
            self.ramp[j][i] = (to - self.c[j][i]) / n;
        }
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        for (c, r) in self.c.iter_mut().zip(&self.ramp) {
            for i in 0..SECTIONS {
                c[i] += r[i];
            }
        }
        let mut input = [x; SECTIONS];
        input[1..].copy_from_slice(&self.out[..SECTIONS - 1]);
        let [a1, a2, a3, k, band, high] = &self.c;
        let [s1, s2] = &mut self.s;
        for i in 0..SECTIONS {
            let v3 = input[i] - s2[i];
            let v1 = a1[i] * s1[i] + a2[i] * v3;
            let v2 = s2[i] + a2[i] * s1[i] + a3[i] * v3;
            s1[i] = 2.0 * v1 - s1[i];
            s2[i] = 2.0 * v2 - s2[i];
            self.out[i] = high[i] * (input[i] - k[i] * v1 - v2) + band[i] * v1 + v2;
        }
        self.out[RING]
    }
    fn clear(&mut self) {
        (self.s, self.out) = ([[0.0; SECTIONS]; 2], [0.0; SECTIONS]);
    }
}

/// Everything the tract needs for one control step.
#[derive(Clone, Copy)]
pub struct Shape {
    pub freq: [f32; FORMANTS],
    pub bw: [f32; FORMANTS],
    /// Scale of the whole tract, 1 = average man.
    pub size: f32,
    /// 0 = velum closed, 1 = open.
    pub nasal: f32,
    /// Antiresonance of the closed mouth: Hz and depth 0..1.
    pub zero: [f32; 2],
    /// The little tube right above the cords, which makes a trained voice
    /// carry: Hz and how many dB it lifts what is there.
    pub ring: [f32; 2],
    pub noise: [[f32; 3]; 2],
    pub flat: f32,
}

/// How much more ring than its formants give a voice should have, in dB, for
/// a `knob` from 0 to 1, an `effort` from 0 to 1 and the second formant of
/// an average man's mouth. People keep their ring in "oh" and "oo", where a
/// bare tube loses it, and "ee" has enough of its own (measured in VocalSet, see `docs/SINGING.md`).
pub fn ring_db(knob: f32, effort: f32, f2: f32) -> f32 {
    let part = |x: f32| x.clamp(0.0, 1.0).powi(2) * (3.0 - 2.0 * x.clamp(0.0, 1.0));
    let back = part((1350.0 - f2) / 450.0);
    let front = part((f2 - 1600.0) / 500.0);
    (2.5 + 4.0 * knob + 7.0 * (effort - 0.5) + 6.0 * back - 5.0 * front).clamp(0.0, 14.0)
}

/// Squared gain of the ring at `x` Hz.
pub fn ring_gain(x: f32, [hz, db]: [f32; 2]) -> f32 {
    let far = (2.0 * (x - hz) / RING_WIDE).powi(2);
    (far + 10f32.powf(0.1 * db)) / (far + 1.0)
}

pub struct Tract {
    sr: f32,
    /// Size the neutral tube was computed for.
    size: f32,
    tube: Neutral,
    /// A tube with other stages that will take over: it first hears the
    /// voice for a while, then fades in.
    coming: Neutral,
    /// Samples until it has, 0 if there is none.
    change: usize,
    sections: Sections,
    /// The neutral resonances that the formants replace.
    replaced: [(f32, f32); FORMANTS],
    /// Size they were computed for.
    fits: f32,
    leak: f32,
    noise: [Svf; 2],
    noise_gain: [f32; 2],
    flat: Svf,
    flat_gain: f32,
}

impl Tract {
    pub fn new(sr: f32) -> Self {
        let mut flat = Svf::default();
        flat.set(3500.0, 5000.0, sr);
        Self {
            sr,
            size: 1e-3,
            tube: Neutral::new(),
            coming: Neutral::new(),
            change: 0,
            sections: Sections::default(),
            replaced: [(1.0, 1.0); FORMANTS],
            fits: 0.0,
            // While the glottis is open the first formant loses energy into
            // the trachea: up to 60 Hz more bandwidth.
            leak: PI * 60.0 / sr,
            noise: [Svf::default(); 2],
            noise_gain: [0.0; 2],
            flat,
            flat_gain: 0.0,
        }
    }

    pub fn clear(&mut self) {
        self.tube.clear();
        self.change = 0;
        self.noise.iter_mut().for_each(Svf::clear);
        self.sections.clear();
        self.flat.clear();
    }

    /// Take on a new shape over the next `n` samples.
    pub fn set(&mut self, s: &Shape, n: f32) {
        let sr = self.sr;
        if self.change == 0 && (s.size / self.size - 1.0).abs() > 0.004 {
            self.resize(s.size);
        }
        // The formants stand in for resonances of the tube that is heard.
        if self.fits != self.size && self.change as f32 <= CHANGE * sr / 3.0 {
            self.fits = self.size;
            self.replaced = std::array::from_fn(|i| prototype([(i as f32 + 0.5) * SPACING * self.size, neutral_bw(i)], sr));
        }
        for i in 0..FORMANTS {
            self.sections.glide(i, [s.freq[i].min(0.47 * sr), s.bw[i]], self.replaced[i], sr, n);
        }
        // Coupling the nose in: a pole near 270 Hz and a zero that moves up
        // away from it.
        let open = s.nasal;
        let zero = prototype([280.0 + 190.0 * open, 100.0 + 40.0 * open], sr);
        self.sections.glide(NOSE, [280.0, 100.0], zero, sr, n);
        let w = 0.35 * s.zero[0] + 150.0;
        let zero = prototype([s.zero[0], w * (1.0 - 0.93 * s.zero[1])], sr);
        self.sections.glide(MOUTH, [s.zero[0], w], zero, sr, n);
        let [hz, db] = s.ring;
        let zero = prototype([hz, RING_WIDE * 10f32.powf(0.05 * db)], sr);
        self.sections.glide(RING, [hz, RING_WIDE], zero, sr, n);
        for i in 0..2 {
            let [hz, bw, gain] = s.noise[i];
            self.noise[i].set(hz, bw, sr);
            self.noise_gain[i] = gain * self.noise[i].k;
        }
        self.flat_gain = s.flat;
    }

    /// Exchange the neutral tube for one of another size. A step in the
    /// coefficients of a tube that sounds would click, and its later stages
    /// make such clicks up to 60 dB louder.
    fn resize(&mut self, size: f32) {
        if self.tube.is_empty() {
            self.change = 0;
            self.tube.resize(size, self.sr);
        } else {
            self.coming.clear();
            self.coming.resize(size, self.sr);
            self.change = (CHANGE * self.sr) as usize;
        }
        self.size = size;
    }

    /// Periodic keep-alive: recover from garbage, flush denormals.
    pub fn check(&mut self) {
        let sum: f64 = self.tube.u.iter().chain(&self.tube.v).map(|x| x.abs()).sum();
        let mut bad = blown(sum as f32);
        if sum < 1e-12 {
            self.tube.clear();
        }
        let ringing: f32 = self.sections.s.iter().flatten().map(|x| x.abs()).sum();
        bad |= blown(ringing);
        if ringing < 1e-15 {
            self.sections.clear();
        }
        for f in self.noise.iter_mut().chain([&mut self.flat]) {
            bad |= f.broken();
            f.flush();
        }
        if bad {
            self.clear();
        }
    }

    /// Sound from the glottis through mouth and nose. `open` is how far the
    /// glottis is open right now (0..1).
    #[inline]
    pub fn voice(&mut self, x: f32, open: f32) -> f32 {
        let mut y = self.tube.tick(x);
        if self.change > 0 {
            let new = self.coming.tick(x);
            self.change -= 1;
            // Fades in during the last third.
            let old = (self.change as f32 * 3.0 / (CHANGE * self.sr)).min(1.0);
            y = new + old * (y - new);
            if self.change == 0 {
                std::mem::swap(&mut self.tube, &mut self.coming);
            }
        }
        let loss = 1.0 - self.leak * open;
        self.sections.s[0][0] *= loss;
        self.sections.s[1][0] *= loss;
        self.sections.tick(y)
    }

    /// Noise from a constriction near the front of the mouth.
    #[inline]
    pub fn hiss(&mut self, n: f32) -> f32 {
        let a = self.noise[0].tick(n).0 * self.noise_gain[0];
        let b = self.noise[1].tick(n).0 * self.noise_gain[1];
        let (fb, fl) = self.flat.tick(n);
        a + b + (n - self.flat.k * fb - fl) * self.flat_gain
    }
}

/// Squared gain of the whole tube at `hz`, up to about F5.
pub fn tube_gain(hz: f32, freq: &[f32; FORMANTS], bw: &[f32; FORMANTS], size: f32) -> f32 {
    let g = freq.iter().zip(bw).fold(1.0, |g, (f, b)| {
        let x = hz / f;
        let d = 1.0 - x * x;
        let r = x * b / f;
        g / (d * d + r * r).max(1e-6)
    });
    // All higher resonances together, far below their frequencies.
    let above = hz * hz / (SPACING * SPACING * FORMANTS as f32 * size * size);
    g * crate::math::exp2(2.0 * 1.4427 * above.min(4.0))
}

/// Converts the voice's internal rate (44.1–72 kHz) to the host's.
pub struct Rate {
    /// Samples in per four samples out: 8, 4, 2 or 1; 16 on the way [`back`](Self::back).
    pub per4: usize,
    taps: [f32; TAPS],
    hist: [f32; 2 * TAPS],
    at: usize,
}

const TAPS: usize = 48;

impl Rate {
    pub fn new(sr: f32) -> Self {
        Self::with(match sr {
            r if r < 36_000.0 => 8,
            r if r < 72_000.0 => 4,
            r if r < 144_000.0 => 2,
            _ => 1,
        })
    }
    /// The other way: from the host's rate to the internal one.
    pub fn back(&self) -> Self {
        Self::with(16 / self.per4)
    }
    fn with(per4: usize) -> Self {
        // Windowed sinc at the higher of both rates, cutting at the lower
        // rate's Nyquist.
        let ratio = match per4 {
            8 | 2 => 2.0,
            _ => 4.0,
        };
        let mut taps = [0.0; TAPS];
        for (i, t) in taps.iter_mut().enumerate() {
            let x = i as f32 - 0.5 * (TAPS - 1) as f32;
            let w = 0.5 + 0.5 * (2.0 * PI * x / TAPS as f32).cos();
            let a = PI * x * 0.92 / ratio;
            *t = w * a.sin() / a;
        }
        let sum: f32 = taps.iter().sum();
        // Upsampling spreads every sample over `ratio` outputs.
        let gain = if per4 < 4 { ratio } else { 1.0 };
        taps.iter_mut().for_each(|t| *t *= gain / sum);
        Self {
            per4,
            taps,
            hist: [0.0; 2 * TAPS],
            at: 0,
        }
    }
    fn feed(&mut self, x: f32) {
        self.at = if self.at == 0 { TAPS - 1 } else { self.at - 1 };
        self.hist[self.at] = x;
        self.hist[self.at + TAPS] = x;
    }
    fn taste(&self) -> f32 {
        let h = &self.hist[self.at..self.at + TAPS];
        h.iter().zip(&self.taps).map(|(a, b)| a * b).sum()
    }
    /// `out.len() * per4 == input.len() * 4`.
    pub fn convert(&mut self, input: &[f32], out: &mut [f32]) {
        match self.per4 {
            4 => out.copy_from_slice(input),
            8 | 16 => {
                for (x, o) in input.chunks_exact(self.per4 / 4).zip(out) {
                    x.iter().for_each(|x| self.feed(*x));
                    *o = self.taste();
                }
            }
            p => {
                let up = 4 / p;
                for (i, o) in out.iter_mut().enumerate() {
                    self.feed(if i % up == 0 { input[i / up] } else { 0.0 });
                    *o = self.taste();
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn gain_db(ir: &[f32], hz: f32, sr: f32) -> f64 {
        let (mut a, mut b) = (0.0f64, 0.0f64);
        for (i, x) in ir.iter().enumerate() {
            let p = std::f64::consts::TAU * hz as f64 * i as f64 / sr as f64;
            a += *x as f64 * p.cos();
            b += *x as f64 * p.sin();
        }
        20.0 * a.hypot(b).log10()
    }

    /// An evenly spaced tube has equal resonances all the way up, whatever
    /// its size: nothing is lost or gained in the highs.
    #[test]
    fn neutral_tube_is_flat() {
        for sr in [44_100.0, 48_000.0, 64_000.0] {
            for size in [0.85f32, 0.92, 0.975, 1.02, 1.15, 1.3, 1.43] {
                let mut t = Tract::new(sr);
                t.set(&Shape {
                    freq: [500.0, 1500.0, 2500.0, 3500.0, 4500.0].map(|f| f * size),
                    bw: [70.0, 90.0, 140.0, 190.0, 260.0],
                    size,
                    nasal: 0.0,
                    zero: [1000.0, 0.0],
                    ring: [2850.0, 0.0],
                    noise: [[2000.0, 500.0, 0.0]; 2],
                    flat: 0.0,
                }, 1.0);
                let ir: Vec<f32> = (0..8192).map(|i| t.voice((i == 0) as u8 as f32, 0.0)).collect();
                let low = gain_db(&ir, 40.0, sr);
                assert!(low.abs() < 0.3, "sr {sr} size {size}: {low:.2} dB at 40 Hz");
                let highs: Vec<f64> = (5..15).map(|k| gain_db(&ir, k as f32 * 1000.0 * size, sr)).collect();
                let mean = highs.iter().sum::<f64>() / highs.len() as f64;
                assert!(mean.abs() < 5.0, "sr {sr} size {size}: {mean:.1} dB");
            }
        }
    }

    #[test]
    fn rate_conversion_keeps_level_and_pitch() {
        for sr in [24_000.0, 48_000.0, 96_000.0, 192_000.0] {
            let mut r = Rate::new(sr);
            let inner = sr * r.per4 as f32 / 4.0;
            let x = crate::testkit::sine(1000.0, 0.5, inner, 16_384);
            let mut out = Vec::new();
            for c in x.chunks(8) {
                let mut o = [0.0; 32];
                let n = 8 * 4 / r.per4;
                r.convert(c, &mut o[..n]);
                out.extend_from_slice(&o[..n]);
            }
            let a = crate::testkit::tone(&out[2000..], 1000.0, sr);
            assert!((a - 0.5).abs() < 0.01, "{sr}: {a}");
        }
    }
}
