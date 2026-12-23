//! The vocal tract: a cascade of formant resonators with nasal poles and
//! zeros for everything voiced or breathed, and a parallel branch for noise
//! made at a constriction.

use std::f32::consts::PI;

/// Formants that move with speech.
pub const FORMANTS: usize = 5;
/// Resonators in the cascade. The rest are the tube's higher resonances, all
/// the way to Nyquist: together with the images that sampling adds they make
/// up the endless series a real tube has. (With only a few formants the
/// highs would be missing tens of decibels, the "higher-pole correction".)
const STAGES: usize = 44;
/// Spacing of the higher resonances of an average man.
pub const SPACING: f32 = 1000.0;

/// The cascade, as rotating two-pole resonators without zeros and with unity
/// gain at DC. They are stable however fast they move. Each stage reads the
/// output its neighbour had one sample ago, so that all of them can be
/// computed at once; the half millisecond of delay doesn't matter.
///
/// Sound goes from the highest resonance down to F1, so that kinks in the
/// movement of a formant don't get the treble boost of the upper ones. That
/// boost, 100 dB and more before F1–F5 take it away again, is why this is
/// in double precision.
struct Cascade {
    used: usize,
    cos: [f64; STAGES],
    sin: [f64; STAGES],
    gain: [f64; STAGES],
    /// Change of all three per sample. Steps instead of ramps would add
    /// images of the voice around multiples of the control rate.
    ramp: [[f64; FORMANTS]; 3],
    u: [f64; STAGES],
    v: [f64; STAGES],
}

/// Coefficients (cos, sin, gain) of one resonance.
fn rotation(hz: f32, bw: f32, sr: f32) -> [f64; 3] {
    let r = (-std::f64::consts::PI * (bw / sr) as f64).exp();
    let (s, c) = (std::f64::consts::TAU * (hz / sr) as f64).sin_cos();
    [r * c, r * s, (1.0 - 2.0 * r * c + r * r) / (r * s)]
}

impl Cascade {
    fn new() -> Self {
        Self {
            used: FORMANTS,
            cos: [0.0; STAGES],
            sin: [0.0; STAGES],
            gain: [0.0; STAGES],
            ramp: [[0.0; FORMANTS]; 3],
            u: [0.0; STAGES],
            v: [0.0; STAGES],
        }
    }
    fn clear(&mut self) {
        (self.u, self.v) = ([0.0; STAGES], [0.0; STAGES]);
    }
    fn set(&mut self, i: usize, hz: f32, bw: f32, sr: f32) {
        [self.cos[i], self.sin[i], self.gain[i]] = rotation(hz, bw, sr);
    }
    /// Get there in `n` samples.
    fn glide(&mut self, i: usize, hz: f32, bw: f32, sr: f32, n: f32) {
        let to = rotation(hz, bw, sr);
        let now = [self.cos[i], self.sin[i], self.gain[i]];
        (0..3).for_each(|k| self.ramp[k][i] = (to[k] - now[k]) / n as f64);
    }
    /// Use `used` stages from now on.
    fn count(&mut self, used: usize) {
        self.used = used;
        for a in [&mut self.u, &mut self.v, &mut self.gain, &mut self.cos, &mut self.sin] {
            a[used..].fill(0.0);
        }
    }
    #[inline]
    fn tick(&mut self, x: f32, damp_first: f32) -> f32 {
        // Whole groups of four, so that this vectorises.
        let n = self.used.next_multiple_of(4).min(STAGES);
        let mut input = [0.0; STAGES];
        input[..n - 1].copy_from_slice(&self.v[1..n]);
        input[self.used - 1] = x as f64;
        self.u[0] *= damp_first as f64;
        self.v[0] *= damp_first as f64;
        for i in 0..n {
            let (u, v) = (self.u[i], self.v[i]);
            self.u[i] = self.cos[i] * u - self.sin[i] * v + self.gain[i] * input[i];
            self.v[i] = self.sin[i] * u + self.cos[i] * v;
        }
        for i in 0..FORMANTS {
            self.cos[i] += self.ramp[0][i];
            self.sin[i] += self.ramp[1][i];
            self.gain[i] += self.ramp[2][i];
        }
        self.v[0] as f32
    }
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
        !(self.s1.abs() + self.s2.abs() < 1e6)
    }
    fn flush(&mut self) {
        if self.s1.abs() + self.s2.abs() < 1e-15 {
            self.clear();
        }
    }
}

/// A resonance paired with an antiresonance, unity gain at DC. Moves by
/// ramping its coefficients, for the same reason as the cascade.
#[derive(Clone, Copy, Default)]
struct PoleZero {
    /// a1, a2, a3, k of the filter, then band and high gain.
    c: [f32; 6],
    ramp: [f32; 6],
    s: [f32; 2],
}

impl PoleZero {
    fn glide(&mut self, pole: [f32; 2], zero: [f32; 2], sr: f32, n: f32) {
        let mut f = Svf::default();
        f.set(pole[0], pole[1], sr);
        let r = pole[0] / zero[0];
        let to = [f.a1, f.a2, f.a3, f.k, zero[1] * pole[0] / (zero[0] * zero[0]), r * r];
        if self.c[0] == 0.0 {
            self.c = to;
        }
        self.ramp = std::array::from_fn(|i| (to[i] - self.c[i]) / n);
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        self.c.iter_mut().zip(&self.ramp).for_each(|(c, r)| *c += r);
        let [a1, a2, a3, k, band, high] = self.c;
        let v3 = x - self.s[1];
        let v1 = a1 * self.s[0] + a2 * v3;
        let v2 = self.s[1] + a2 * self.s[0] + a3 * v3;
        self.s = [2.0 * v1 - self.s[0], 2.0 * v2 - self.s[1]];
        high * (x - k * v1 - v2) + band * v1 + v2
    }
    fn size(&self) -> f32 {
        self.s[0].abs() + self.s[1].abs()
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
    pub noise: [[f32; 3]; 2],
    pub flat: f32,
}

pub struct Tract {
    sr: f32,
    /// Size the fixed resonances were computed for.
    size: f32,
    tube: Cascade,
    /// Two real poles at the very top, see `resize`.
    edge_pole: f32,
    edge: [f32; 2],
    leak: f32,
    nose: PoleZero,
    mouth: PoleZero,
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
            size: 0.0,
            tube: Cascade::new(),
            edge_pole: 0.0,
            edge: [0.0; 2],
            // While the glottis is open the first formant loses energy into
            // the trachea: up to 60 Hz more bandwidth.
            leak: PI * 60.0 / sr,
            nose: PoleZero::default(),
            mouth: PoleZero::default(),
            noise: [Svf::default(); 2],
            noise_gain: [0.0; 2],
            flat,
            flat_gain: 0.0,
        }
    }

    pub fn clear(&mut self) {
        self.tube.clear();
        self.edge = [0.0; 2];
        self.noise.iter_mut().for_each(Svf::clear);
        self.nose.s = [0.0; 2];
        self.mouth.s = [0.0; 2];
        self.flat.clear();
    }

    /// Take on a new shape over the next `n` samples.
    pub fn set(&mut self, s: &Shape, n: f32) {
        let sr = self.sr;
        let fresh = self.size == 0.0;
        for i in 0..FORMANTS {
            let hz = s.freq[i].min(0.47 * sr);
            if fresh {
                self.tube.set(i, hz, s.bw[i], sr);
            } else {
                self.tube.glide(i, hz, s.bw[i], sr, n);
            }
        }
        if (s.size - self.size).abs() > 1e-3 {
            self.resize(s.size);
        }
        // Coupling the nose in: a pole near 270 Hz and a zero that moves up
        // away from it.
        let open = s.nasal;
        self.nose.glide([280.0, 100.0], [280.0 + 190.0 * open, 100.0 + 40.0 * open], sr, n);
        let w = 0.35 * s.zero[0] + 150.0;
        self.mouth.glide([s.zero[0], w], [s.zero[0], w * (1.0 - 0.93 * s.zero[1])], sr, n);
        for i in 0..2 {
            let [hz, bw, gain] = s.noise[i];
            self.noise[i].set(hz, bw, sr);
            self.noise_gain[i] = gain * self.noise[i].k;
        }
        self.flat_gain = s.flat;
    }

    /// Place the higher resonances at 5½, 6½, 7½ … spacings, up to Nyquist.
    /// The one that is about to cross Nyquist fades out as a pair of real
    /// poles, so that the size can change without steps in the treble.
    fn resize(&mut self, size: f32) {
        self.size = size;
        let ny = 0.5 * self.sr;
        let step = (SPACING * size).max(ny / (STAGES as f32 - 0.5));
        let at = |k: usize| (k as f32 + FORMANTS as f32 + 0.5) * SPACING * size.max(step / SPACING);
        let room = STAGES - FORMANTS;
        let count = (0..room).take_while(|k| at(*k) < ny - 0.15 * step).count().max(FORMANTS);
        // Uneven losses, as in a real throat.
        let bw = |k: usize| 380.0 + 40.0 * k as f32 + 90.0 * (k as f32 * 2.4).sin();
        let beyond = ((at(count) - ny) / step + 0.15).clamp(0.0, 1.0);
        self.edge_pole = (1.0 - beyond) * (-PI * bw(count) / self.sr).exp();
        let t = &mut self.tube;
        let moved = t.used != count + FORMANTS;
        for j in 0..count {
            let i = FORMANTS + j;
            // Alternately from the top and the bottom of the range, which
            // boost and cut the extreme highs, to stay within f64's reach.
            let k = if j % 2 == 0 { j / 2 } else { count - 1 - j / 2 };
            t.set(i, at(k).min(0.499 * self.sr), bw(k), self.sr);
            if moved {
                // New stages start where the slow part of the signal would
                // have them.
                t.u[i] = t.v[i] * (1.0 - t.cos[i]) / t.sin[i];
            }
        }
        t.count(count + FORMANTS);
    }

    /// Periodic keep-alive: recover from garbage, flush denormals.
    pub fn check(&mut self) {
        let sum: f64 = self.tube.u.iter().chain(&self.tube.v).map(|x| x.abs()).sum();
        let mut bad = !(sum < 1e12);
        if sum < 1e-12 {
            self.tube.clear();
        }
        for p in [&mut self.nose, &mut self.mouth] {
            bad |= !(p.size() < 1e6);
            if p.size() < 1e-15 {
                p.s = [0.0; 2];
            }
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
        let p = self.edge_pole;
        self.edge[0] = (1.0 + p) * x - p * self.edge[0];
        self.edge[1] = (1.0 + p) * self.edge[0] - p * self.edge[1];
        let y = self.tube.tick(self.edge[1], 1.0 - self.leak * open);
        self.mouth.tick(self.nose.tick(y))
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
    /// Internal samples per four host samples: 8, 4, 2 or 1.
    pub per4: usize,
    taps: [f32; TAPS],
    hist: [f32; 2 * TAPS],
    at: usize,
}

const TAPS: usize = 48;

impl Rate {
    pub fn new(sr: f32) -> Self {
        let per4 = match sr {
            r if r < 36_000.0 => 8,
            r if r < 72_000.0 => 4,
            r if r < 144_000.0 => 2,
            _ => 1,
        };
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
            8 => {
                for (x, o) in input.chunks_exact(2).zip(out) {
                    self.feed(x[0]);
                    self.feed(x[1]);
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
                    noise: [[2000.0, 500.0, 0.0]; 2],
                    flat: 0.0,
                }, 1.0);
                let ir: Vec<f32> = (0..8192).map(|i| t.voice((i == 0) as u8 as f32, 0.0)).collect();
                let low = gain_db(&ir, 40.0, sr);
                assert!(low.abs() < 0.3, "sr {sr} size {size}: {low:.2} dB at 40 Hz");
                let highs: Vec<f64> = (6..15).map(|k| gain_db(&ir, k as f32 * 1000.0 * size, sr)).collect();
                let mean = highs.iter().sum::<f64>() / highs.len() as f64;
                assert!(mean.abs() < 7.0, "sr {sr} size {size}: {mean:.1} dB");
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
