//! Building blocks shared by the filter and dynamics kernels: NaN-proof
//! clamps, cheap prewarping, time constants, half-band resampling and the
//! Linkwitz-Riley split.

// `max().min()` is deliberate everywhere below: unlike `clamp` it maps NaN to
// the lower bound, which is what keeps bad control signals out of the state.
#![allow(clippy::manual_clamp)]

use crate::kernel::BLOCK;
use crate::simd::F4;

/// Clamp a control value; NaN becomes `lo`.
#[inline(always)]
pub fn lim(x: f32, lo: f32, hi: f32) -> f32 {
    x.max(lo).min(hi)
}

/// Make an audio sample safe to put into a recursive state.
#[inline(always)]
pub fn audio(x: f32) -> f32 {
    let x = if x.is_nan() { 0.0 } else { x };
    x.max(-1e6).min(1e6)
}

/// Flush a state variable once per block, so tails do not linger in the
/// denormal range.
#[inline(always)]
pub fn flush(x: &mut f32) {
    if x.abs() < 1e-18 {
        *x = 0.0;
    }
}

/// The noise floor real circuits have, reduced to an offset of −120 dB: it
/// lets a self-oscillating filter start on its own from digital silence.
#[inline(always)]
pub fn kick(singing: bool) -> f32 {
    if singing { 1e-6 } else { 0.0 }
}

/// tan(π·x) for 0 ≤ x < 0.5: the bilinear prewarp of a cutoff given as a
/// fraction of the sample rate. Continued fraction, relative error < 2e-3 at
/// 0.49 and < 1e-5 below 0.4. Autovectorises.
#[inline(always)]
pub fn tan_pi(x: f32) -> f32 {
    let x = x * std::f32::consts::PI;
    let z = x * x;
    x * (945.0 + z * (z - 105.0)) / (945.0 + z * (15.0 * z - 420.0))
}

/// Prewarp a block of cutoffs in Hz.
#[inline]
pub fn prewarp(hz: &[f32], inv_sr: f32, lo: f32) -> [f32; BLOCK] {
    let mut g = [0.0; BLOCK];
    let lo = lo * inv_sr;
    for (g, f) in g.iter_mut().zip(hz) {
        *g = tan_pi(lim(f * inv_sr, lo, 0.49));
    }
    g
}

/// log2 for positive finite x. Error < 1e-6; vectorises, unlike `f32::log2`.
#[inline(always)]
pub fn log2_fast(x: f32) -> f32 {
    let b = x.to_bits();
    let e = (b.wrapping_sub(0x3f35_04f3) as i32) >> 23;
    let m = f32::from_bits(b.wrapping_sub((e << 23) as u32));
    let t = (m - 1.0) / (m + 1.0);
    let z = t * t;
    e as f32 + t * (2.885_390_1 + z * (0.961_796_7 + z * (0.577_078 + z * 0.412_198_6)))
}

/// Amplitude to dB with a floor of −200 dB.
#[inline(always)]
pub fn to_db(x: f32) -> f32 {
    6.020_6 * log2_fast(x.max(1e-10))
}

/// One-pole coefficient for a time constant in seconds: a Padé form of
/// 1 − exp(−1/T) that keeps full precision for very long times and costs one
/// division, so times can be modulated per sample.
#[inline(always)]
pub fn time_coef(seconds: f32, sr: f32) -> f32 {
    let t = lim(seconds * sr, 0.3, 1e8);
    12.0 * t / ((12.0 * t + 6.0) * t + 1.0)
}

// ---------------------------------------------------------------------------
// 2x resampling

const HB: usize = 6;

/// Coefficients of a polyphase IIR half-band low-pass (elliptic, after
/// Valenzuela & Constantinides). `transition` is the width of the transition
/// band as a fraction of the high sample rate.
fn half_band_coefs(transition: f64) -> [f32; HB] {
    use std::f64::consts::PI;
    let k = ((1.0 - transition * 2.0) * PI / 4.0).tan().powi(2);
    let kk = (1.0 - k * k).powf(0.25);
    let e = 0.5 * (1.0 - kk) / (1.0 + kk);
    let e4 = e.powi(4);
    let q = e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4)));
    let order = (HB * 2 + 1) as f64;
    std::array::from_fn(|i| {
        let c = (i + 1) as f64;
        let (mut num, mut den, mut sign) = (0.0, 0.5, 1.0);
        for j in 0..12 {
            let j = j as f64;
            num += sign * q.powf(j * (j + 1.0)) * ((2.0 * j + 1.0) * c * PI / order).sin();
            if j > 0.0 {
                den += sign * q.powf(j * j) * (2.0 * j * c * PI / order).cos();
            }
            sign = -sign;
        }
        let ww = (num * q.powf(0.25) / den).powi(2);
        let x = ((1.0 - ww * k) * (1.0 - ww / k)).sqrt() / (1.0 + ww);
        ((1.0 - x) / (1.0 + x)) as f32
    })
}

/// The two allpass chains of the half-band filter for `L` parallel signals.
#[derive(Clone)]
struct HalfBand<const L: usize> {
    a: [f32; HB],
    x: [[f32; L]; HB],
    y: [[f32; L]; HB],
}

impl<const L: usize> HalfBand<L> {
    #[inline(always)]
    fn run(&mut self, mut even: [f32; L], mut odd: [f32; L]) -> ([f32; L], [f32; L]) {
        if L == 2 {
            return self.run_stereo(even, odd);
        }
        for s in (0..HB).step_by(2) {
            for l in 0..L {
                let e = (even[l] - self.y[s][l]) * self.a[s] + self.x[s][l];
                self.x[s][l] = even[l];
                self.y[s][l] = e;
                even[l] = e;
                let o = (odd[l] - self.y[s + 1][l]) * self.a[s + 1] + self.x[s + 1][l];
                self.x[s + 1][l] = odd[l];
                self.y[s + 1][l] = o;
                odd[l] = o;
            }
        }
        (even, odd)
    }

    /// [`Self::run`] for two signals: both chains of both side by side.
    #[inline(always)]
    fn run_stereo(&mut self, mut even: [f32; L], mut odd: [f32; L]) -> ([f32; L], [f32; L]) {
        let pack = |a: &[f32; L], b: &[f32; L]| F4::new([a[0], a[1], b[0], b[1]]);
        let mut v = pack(&even, &odd);
        for s in (0..HB).step_by(2) {
            // Read and written in one piece: anything else would wait for
            // the pieces to reach memory, every sample.
            let x = self.x[s..s + 2].as_flattened_mut();
            let y = self.y[s..s + 2].as_flattened_mut();
            let k = F4::new([self.a[s], self.a[s], self.a[s + 1], self.a[s + 1]]);
            let out = (v - F4::load(y)) * k + F4::load(x);
            v.store(x);
            out.store(y);
            v = out;
        }
        let v = v.array();
        even.copy_from_slice(&v[..2]);
        odd.copy_from_slice(&v[2..]);
        (even, odd)
    }
    fn still(&self) -> bool {
        self.x.iter().chain(&self.y).flatten().all(|v| *v == 0.0)
    }
    fn reset(&mut self) {
        self.x = [[0.0; L]; HB];
        self.y = [[0.0; L]; HB];
    }
    fn flush(&mut self) {
        self.x.iter_mut().chain(&mut self.y).flatten().for_each(flush);
    }
}

/// 2x up/down sampler pair: `I` signals in, `O` signals out. Passband to
/// 20 kHz at 48 kHz, no latency beyond the filter's own phase (about
/// [`OS_LATENCY`] samples at low frequencies for the round trip).
#[derive(Clone)]
pub struct Os2<const I: usize, const O: usize> {
    up: HalfBand<I>,
    down: HalfBand<O>,
}

/// Low-frequency group delay of up + down sampling, in samples.
pub const OS_LATENCY: usize = 3;

impl<const I: usize, const O: usize> Os2<I, O> {
    pub fn new() -> Self {
        let a = half_band_coefs(0.083);
        Self {
            up: HalfBand { a, x: [[0.0; I]; HB], y: [[0.0; I]; HB] },
            down: HalfBand { a, x: [[0.0; O]; HB], y: [[0.0; O]; HB] },
        }
    }
    /// One input frame to two high-rate frames, in time order.
    #[inline(always)]
    pub fn up(&mut self, x: [f32; I]) -> [[f32; I]; 2] {
        let (a, b) = self.up.run(x, x);
        [a, b]
    }
    /// Two high-rate frames to one output frame.
    #[inline(always)]
    pub fn down(&mut self, x: [[f32; O]; 2]) -> [f32; O] {
        let (a, b) = self.down.run(x[1], x[0]);
        std::array::from_fn(|l| 0.5 * (a[l] + b[l]))
    }
    pub fn reset(&mut self) {
        self.up.reset();
        self.down.reset();
    }
    pub fn flush(&mut self) {
        self.up.flush();
        self.down.flush();
    }
    /// Nothing left ringing.
    pub fn still(&self) -> bool {
        self.up.still() && self.down.still()
    }
}

// ---------------------------------------------------------------------------
// Two-pole sections

/// Linear TPT state variable section for `L` parallel signals.
#[derive(Clone, Copy)]
pub struct Tpt2<const L: usize> {
    s1: [f32; L],
    s2: [f32; L],
}

impl<const L: usize> Default for Tpt2<L> {
    fn default() -> Self {
        Self { s1: [0.0; L], s2: [0.0; L] }
    }
}

impl<const L: usize> Tpt2<L> {
    /// (high, band, low). `g` is the prewarped cutoff, `k` = 1/Q.
    #[inline(always)]
    pub fn run(&mut self, x: [f32; L], g: f32, k: f32) -> ([f32; L], [f32; L], [f32; L]) {
        let gk = g + k;
        let d = 1.0 / (1.0 + g * gk);
        let (mut hp, mut bp, mut lp) = ([0.0; L], [0.0; L], [0.0; L]);
        for l in 0..L {
            hp[l] = (x[l] - gk * self.s1[l] - self.s2[l]) * d;
            let v1 = g * hp[l];
            bp[l] = v1 + self.s1[l];
            self.s1[l] = bp[l] + v1;
            let v2 = g * bp[l];
            lp[l] = v2 + self.s2[l];
            self.s2[l] = lp[l] + v2;
        }
        (hp, bp, lp)
    }
    pub fn flush(&mut self) {
        self.s1.iter_mut().chain(&mut self.s2).for_each(flush);
    }
    pub fn still(&self) -> bool {
        self.s1.iter().chain(&self.s2).all(|s| *s == 0.0)
    }
}

const SQRT2: f32 = std::f32::consts::SQRT_2;

/// Fourth-order Linkwitz-Riley split of a stereo signal. The high band is
/// formed as allpass − low, which is algebraically the LR4 high-pass and
/// makes low + high an exact allpass whatever the cutoff does.
#[derive(Clone, Copy, Default)]
pub struct Lr4 {
    a: Tpt2<2>,
    b: Tpt2<2>,
}

impl Lr4 {
    #[inline(always)]
    pub fn split(&mut self, x: [f32; 2], g: f32) -> ([f32; 2], [f32; 2]) {
        let (_, bp, lp) = self.a.run(x, g, SQRT2);
        let (_, _, low) = self.b.run(lp, g, SQRT2);
        let high = std::array::from_fn(|l| x[l] - 2.0 * SQRT2 * bp[l] - low[l]);
        (low, high)
    }
    /// The phase response of the split, without splitting: keeps bands that
    /// skip this crossover aligned with those that went through it.
    #[inline(always)]
    pub fn align(&mut self, x: [f32; 2], g: f32) -> [f32; 2] {
        let (_, bp, _) = self.a.run(x, g, SQRT2);
        std::array::from_fn(|l| x[l] - 2.0 * SQRT2 * bp[l])
    }
    pub fn flush(&mut self) {
        self.a.flush();
        self.b.flush();
    }
}

/// Three Linkwitz-Riley bands that sum to an allpass.
#[derive(Clone, Copy, Default)]
pub struct ThreeBand {
    hi: Lr4,
    lo: Lr4,
    al: Lr4,
}

impl ThreeBand {
    /// `[low, mid, high]` from prewarped split frequencies.
    #[inline(always)]
    pub fn split(&mut self, x: [f32; 2], g_lo: f32, g_hi: f32) -> [[f32; 2]; 3] {
        let (rest, high) = self.hi.split(x, g_hi);
        let (low, mid) = self.lo.split(rest, g_lo);
        [low, mid, self.al.align(high, g_lo)]
    }
    pub fn flush(&mut self) {
        self.hi.flush();
        self.lo.flush();
        self.al.flush();
    }
}

// ---------------------------------------------------------------------------

/// Undoes the treble loss of first-order antiderivative antialiasing: with
/// the two-point average it leaves 0.85·(1+z⁻¹)/(1+0.7z⁻¹), flat within 0.1 dB
/// up to 0.2 of the rate it runs at, and never above unity.
#[derive(Clone, Copy, Default)]
pub struct Brighten(f32);

impl Brighten {
    #[inline(always)]
    pub fn run(&mut self, x: f32) -> f32 {
        self.0 = 1.7 * x - 0.7 * self.0;
        self.0
    }
    pub fn flush(&mut self) {
        flush(&mut self.0);
    }
    pub fn still(&self) -> bool {
        self.0 == 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{sine, tone};

    #[test]
    fn approximations_are_close() {
        for i in 1..490 {
            let x = i as f64 / 1000.0;
            let t = (std::f64::consts::PI * x).tan();
            let e = (tan_pi(x as f32) as f64 / t - 1.0).abs();
            assert!(e < if x < 0.4 { 1e-5 } else { 2e-3 }, "tan {x} {e}");
        }
        for i in -200..200 {
            let x = (i as f32 * 0.21).exp2();
            assert!((log2_fast(x) - x.log2()).abs() < 1e-5, "log2 {x}");
        }
        for t in [1.0f32, 3.0, 50.0, 1e4, 1e6] {
            let e = -(-1.0 / t as f64).exp_m1();
            assert!((time_coef(t, 1.0) as f64 / e - 1.0).abs() < 0.01, "coef {t}");
        }
    }

    #[test]
    fn half_band_rejects_images_and_is_flat() {
        let sr = 48_000.0;
        for hz in [100.0, 1000.0, 10_000.0, 20_000.0] {
            let mut os = Os2::<1, 1>::new();
            let x = sine(hz, 1.0, sr, 8192);
            let mut hi = Vec::new();
            let mut back = Vec::new();
            for v in &x {
                let u = os.up([*v]);
                hi.extend([u[0][0], u[1][0]]);
                back.push(os.down(u)[0]);
            }
            let image = tone(&hi[4096..], sr - hz, 2.0 * sr);
            assert!(image < 1e-4, "{hz} Hz image {image}");
            let t = tone(&back[2048..], hz, sr);
            assert!((t - 1.0).abs() < 0.003, "{hz} Hz round trip {t}");
        }
        // Out-of-band energy at the high rate must not fold back.
        let mut os = Os2::<1, 1>::new();
        let x = sine(30_000.0, 1.0, 96_000.0, 16_384);
        let y: Vec<f32> = x.chunks(2).map(|c| os.down([[c[0]], [c[1]]])[0]).collect();
        assert!(tone(&y[2048..], 18_000.0, sr) < 1e-4);
        // Impulse centroid = low-frequency group delay.
        let mut os = Os2::<1, 1>::new();
        let (mut m, mut a) = (0.0, 0.0);
        for i in 0..400 {
            let u = os.up([if i == 0 { 1.0 } else { 0.0 }]);
            let y = os.down(u)[0];
            m += y * i as f32;
            a += y;
        }
        assert!((m / a - OS_LATENCY as f32).abs() < 0.6, "group delay {}", m / a);
    }
}
