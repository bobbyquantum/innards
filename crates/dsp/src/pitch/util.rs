//! Buffers and interpolation shared by the pitch kernels.

use crate::math::sin2pi;

/// Power-of-two history of a signal, addressed by absolute sample index.
/// Stored twice so any recent range is one contiguous slice.
pub(crate) struct History {
    buf: Vec<f32>,
    n: usize,
    /// Index the next pushed sample will get.
    end: i64,
}

impl History {
    /// Remembers at least `len` samples.
    pub fn new(len: usize) -> Self {
        let n = len.next_power_of_two();
        Self {
            buf: vec![0.0; n * 2],
            n,
            end: 0,
        }
    }
    #[inline]
    pub fn push(&mut self, x: f32) {
        let i = self.end as usize & (self.n - 1);
        self.buf[i] = x;
        self.buf[i + self.n] = x;
        self.end += 1;
    }
    #[inline]
    pub fn end(&self) -> i64 {
        self.end
    }
    /// `len` samples from absolute index `start`. Indices before the
    /// beginning read as silence. `len` must not exceed the capacity.
    #[inline]
    pub fn slice(&self, start: i64, len: usize) -> &[f32] {
        let i = start as usize & (self.n - 1);
        &self.buf[i..i + len]
    }
    #[inline]
    pub fn get(&self, i: i64) -> f32 {
        self.buf[i as usize & (self.n - 1)]
    }
    pub fn reset(&mut self) {
        self.buf.fill(0.0);
        self.end = 0;
    }
}

/// Dot product written so it vectorises without fast-math.
#[inline]
pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    let (a, b) = (&a[..n], &b[..n]);
    let mut acc = [0.0f32; 16];
    let (ca, cb) = (a.chunks_exact(16), b.chunks_exact(16));
    let tail: f32 = ca
        .remainder()
        .iter()
        .zip(cb.remainder())
        .map(|(x, y)| x * y)
        .sum();
    for (x, y) in ca.zip(cb) {
        for i in 0..16 {
            acc[i] += x[i] * y[i];
        }
    }
    acc.iter().sum::<f32>() + tail
}

/// Sinc taps per interpolated sample.
pub(crate) const TAPS: usize = 16;
const PHASES: usize = 256;

/// Windowed-sinc fractional reader: flat to about 0.42 of the sample rate.
pub(crate) struct Sinc {
    rows: Vec<[f32; TAPS]>,
}

impl Sinc {
    pub fn new() -> Self {
        let half = TAPS as f64 / 2.0;
        let rows = (0..=PHASES)
            .map(|p| {
                let frac = p as f64 / PHASES as f64;
                let mut row = [0.0f32; TAPS];
                for (i, r) in row.iter_mut().enumerate() {
                    let x = i as f64 - (half - 1.0) - frac;
                    *r = (sinc(x) * kaiser(x / half, 7.0)) as f32;
                }
                let sum: f32 = row.iter().sum();
                row.map(|v| v / sum)
            })
            .collect();
        Self { rows }
    }
    /// Interpolation weights for a fractional position 0..1.
    #[inline]
    pub fn weights(&self, frac: f32) -> [f32; TAPS] {
        let p = frac.clamp(0.0, 1.0) * PHASES as f32;
        let i = (p as usize).min(PHASES - 1);
        let t = p - i as f32;
        let (a, b) = (&self.rows[i], &self.rows[i + 1]);
        std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
    }
    /// Value of `h` between `i` and `i + 1`, with weights for the fraction.
    #[inline]
    pub fn read(h: &History, i: i64, w: &[f32; TAPS]) -> f32 {
        let s = h.slice(i - (TAPS as i64 / 2 - 1), TAPS);
        let mut acc = [0.0f32; 4];
        for (x, y) in s.chunks_exact(4).zip(w.chunks_exact(4)) {
            for k in 0..4 {
                acc[k] += x[k] * y[k];
            }
        }
        acc.iter().sum()
    }
}

pub(crate) fn sinc(x: f64) -> f64 {
    let p = std::f64::consts::PI * x;
    if p.abs() < 1e-9 { 1.0 } else { p.sin() / p }
}

/// Kaiser window, `x` in −1..1.
pub(crate) fn kaiser(x: f64, beta: f64) -> f64 {
    let bessel = |v: f64| {
        let (mut sum, mut term) = (1.0, 1.0);
        for k in 1..32 {
            term *= (v / (2.0 * k as f64)).powi(2);
            sum += term;
        }
        sum
    };
    if x.abs() >= 1.0 {
        0.0
    } else {
        bessel(beta * (1.0 - x * x).sqrt()) / bessel(beta)
    }
}

/// Rising half of a Hann window, `x` 0..1.
#[inline]
pub(crate) fn rise(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    0.5 - 0.5 * sin2pi(0.5 * x + 0.25)
}

/// Read a control input: NaN and infinities become `fallback`.
#[inline]
pub(crate) fn ctl(x: f32, lo: f32, hi: f32, fallback: f32) -> f32 {
    if x.is_finite() {
        x.clamp(lo, hi)
    } else {
        fallback
    }
}

/// Audio input guard: finite and within a range where sums stay finite.
#[inline]
pub(crate) fn audio(x: f32) -> f32 {
    crate::math::clean(x).clamp(-1e3, 1e3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sinc_reads_between_samples() {
        let table = Sinc::new();
        let mut h = History::new(256);
        for i in 0..200 {
            h.push(sin2pi(i as f32 * 0.3));
        }
        for k in 0..50 {
            let t = 100.0 + k as f32 * 0.173;
            let i = t.floor();
            let y = Sinc::read(&h, i as i64, &table.weights(t - i));
            assert!((y - sin2pi(t * 0.3)).abs() < 2e-3, "{t}: {y}");
        }
        assert!(
            (rise(0.0)).abs() < 1e-6
                && (rise(1.0) - 1.0).abs() < 1e-6
                && (rise(0.5) - 0.5).abs() < 1e-6
        );
    }
}
