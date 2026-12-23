//! Look-ahead true-peak limiter.
//!
//! The gain each instant needs is held at its minimum over a window, released
//! exponentially, then smoothed by two running averages whose combined length
//! is the look-ahead. An average of values that are all low enough is low
//! enough, so the ceiling holds by construction, while the gain moves along
//! a smooth S-shaped ramp that ends exactly at the peak.

use super::comp::{Meter, write_meters};
use crate::filter::parts::{audio, lim, time_coef, to_db};
use crate::kernel::Kernel;
use crate::math::db_to_gain;

const TAPS: usize = 12;
/// Delay from a sample to the interpolator outputs that follow it.
const CENTRE: usize = TAPS / 2;

/// 4x interpolator that finds peaks between samples: three fractional-delay
/// filters (Kaiser-windowed sinc), shared with the offline true-peak meter.
#[derive(Clone)]
pub struct InterPeak {
    taps: [[f32; TAPS]; 3],
    /// History written twice, so the newest `TAPS` are always contiguous.
    hist: [[f32; TAPS * 2]; 2],
    at: usize,
}

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..30 {
        term *= (x / (2.0 * k as f64)).powi(2);
        sum += term;
    }
    sum
}

impl InterPeak {
    pub fn new() -> Self {
        use std::f64::consts::PI;
        let taps = std::array::from_fn(|p| {
            let frac = (p + 1) as f64 / 4.0;
            // hist[0] is the oldest; the point lies `frac` after entry CENTRE−1.
            let h: [f64; TAPS] = std::array::from_fn(|i| {
                let t = i as f64 - (CENTRE - 1) as f64 - frac;
                let w = 1.0 - (t / CENTRE as f64).powi(2);
                let win = bessel_i0(5.0 * w.max(0.0).sqrt()) / bessel_i0(5.0);
                (PI * t).sin() / (PI * t) * win
            });
            let sum: f64 = h.iter().sum();
            h.map(|v| (v / sum) as f32)
        });
        Self { taps, hist: [[0.0; TAPS * 2]; 2], at: 0 }
    }

    /// Take in a frame; returns the largest magnitude of both channels over
    /// the interval between the samples `CENTRE` and `CENTRE − 1` frames ago,
    /// ends included.
    #[inline(always)]
    pub fn push(&mut self, x: [f32; 2]) -> f32 {
        let mut peak = 0.0f32;
        for (h, x) in self.hist.iter_mut().zip(x) {
            h[self.at] = x;
            h[self.at + TAPS] = x;
            let w = &h[self.at + 1..self.at + 1 + TAPS];
            peak = peak.max(w[CENTRE - 1].abs()).max(w[CENTRE].abs());
            for t in &self.taps {
                let mut y = 0.0;
                for k in 0..TAPS {
                    y += w[k] * t[k];
                }
                peak = peak.max(y.abs());
            }
        }
        self.at = (self.at + 1) % TAPS;
        peak
    }
    pub fn reset(&mut self) {
        self.hist = [[0.0; TAPS * 2]; 2];
        self.at = 0;
    }
}

/// Minimum over the last `len` values (monotonic queue, amortised O(1)).
struct SlidingMin {
    val: Vec<f32>,
    when: Vec<u64>,
    head: usize,
    size: usize,
    len: u64,
    now: u64,
}

impl SlidingMin {
    fn new(len: usize) -> Self {
        Self {
            val: vec![0.0; len + 1],
            when: vec![0; len + 1],
            head: 0,
            size: 0,
            len: len as u64,
            now: 0,
        }
    }
    #[inline(always)]
    fn push(&mut self, x: f32) -> f32 {
        let cap = self.val.len();
        let slot = |head: usize, k: usize| {
            let i = head + k;
            if i >= cap { i - cap } else { i }
        };
        self.now += 1;
        if self.size > 0 && self.when[self.head] + self.len <= self.now {
            self.head = slot(self.head, 1);
            self.size -= 1;
        }
        while self.size > 0 && self.val[slot(self.head, self.size - 1)] >= x {
            self.size -= 1;
        }
        let i = slot(self.head, self.size);
        self.val[i] = x;
        self.when[i] = self.now;
        self.size += 1;
        self.val[self.head]
    }
    fn reset(&mut self) {
        self.head = 0;
        self.size = 0;
        self.now = 0;
    }
}

/// Running mean. Double precision sums of values in 0..1 stay accurate for
/// years without a refresh.
struct Mean {
    buf: Vec<f32>,
    at: usize,
    sum: f64,
    scale: f64,
}

impl Mean {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![1.0; len],
            at: 0,
            sum: len as f64,
            scale: 1.0 / len as f64,
        }
    }
    #[inline(always)]
    fn push(&mut self, x: f32) -> f32 {
        self.sum += x as f64 - self.buf[self.at] as f64;
        self.buf[self.at] = x;
        self.at += 1;
        if self.at == self.buf.len() {
            self.at = 0;
        }
        (self.sum * self.scale) as f32
    }
    fn reset(&mut self) {
        self.buf.fill(1.0);
        self.at = 0;
        self.sum = self.buf.len() as f64;
    }
}

/// A miniature of the limiter for trimming the few per cent by which a
/// band-limited clipped wave rings above ±1: half a millisecond of smooth
/// gain dip instead of a second, aliasing clip. It reads the peaks between
/// samples, because the sampled ones wobble from cycle to cycle.
pub struct Guard {
    inter: InterPeak,
    min: SlidingMin,
    means: [Mean; 2],
    delay: Vec<[f32; 2]>,
    at: usize,
}

impl Guard {
    pub fn new(sr: f32) -> Self {
        let window = ((0.0005 * sr) as usize).max(8);
        Self {
            inter: InterPeak::new(),
            min: SlidingMin::new(window),
            means: [Mean::new(window / 2), Mean::new(window - window / 2)],
            delay: vec![[0.0; 2]; window - 2 + CENTRE],
            at: 0,
        }
    }
    #[inline(always)]
    pub fn run(&mut self, x: [f32; 2]) -> [f32; 2] {
        let need = 1.0 / self.inter.push(x).max(1.0);
        let [a, b] = &mut self.means;
        let gain = b.push(a.push(self.min.push(need)));
        let late = std::mem::replace(&mut self.delay[self.at], x);
        self.at += 1;
        if self.at == self.delay.len() {
            self.at = 0;
        }
        late.map(|v| (v * gain).clamp(-1.0, 1.0))
    }
    pub fn latency(&self) -> usize {
        self.delay.len()
    }
    pub fn reset(&mut self) {
        self.inter.reset();
        self.min.reset();
        self.means.iter_mut().for_each(Mean::reset);
        self.delay.fill([0.0; 2]);
        self.at = 0;
    }
}

pub struct Limiter {
    sr: f32,
    inter: InterPeak,
    min: SlidingMin,
    fast: f32,
    slow: f32,
    means: [Mean; 2],
    delay: Vec<[f32; 2]>,
    at: usize,
    charge: f32,
    drain: f32,
    gain: f32,
    meters: [Meter; 2],
}

impl Limiter {
    pub fn new(sr: f32, mode: u32) -> Self {
        let ms = match mode {
            1 => 1.5,
            2 => 8.0,
            _ => 4.0,
        };
        let window = ((ms * 0.001 * sr) as usize).max(8);
        let first = window * 3 / 5;
        Self {
            sr,
            inter: InterPeak::new(),
            min: SlidingMin::new(window),
            fast: 1.0,
            slow: 1.0,
            means: [Mean::new(first), Mean::new(window - first)],
            // The averages reach back `window − 2`; the interval peaks add
            // CENTRE and cover one more sample on their late side.
            delay: vec![[0.0; 2]; window - 2 + CENTRE],
            at: 0,
            charge: time_coef(0.5, sr),
            drain: time_coef(0.8, sr),
            gain: 1.0,
            meters: [Meter::new(sr); 2],
        }
    }
}

impl Kernel for Limiter {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        let mut peaks = [0.0f32; 2];
        let mut lowest = 1.0f32;
        for s in 0..n {
            // Work relative to the ceiling, so that moving it is safe too.
            let ceiling = db_to_gain(lim(i[3][s], -60.0, 0.0));
            let push = db_to_gain(lim(i[2][s], -60.0, 60.0)) / ceiling;
            let x = [audio(i[0][s]) * push, audio(i[1][s]) * push];
            let need = 1.0 / self.inter.push(x).max(1.0);
            let hold = self.min.push(need);
            // Recover quickly from single peaks, slowly from a sustained push.
            self.fast = hold.min(self.fast + time_coef(i[4][s], self.sr) * (hold - self.fast));
            let c = if self.fast < self.slow { self.charge } else { self.drain };
            self.slow += c * (self.fast - self.slow);
            let [a, b] = &mut self.means;
            let gain = b.push(a.push(self.fast.min(self.slow)));
            let late = std::mem::replace(&mut self.delay[self.at], x);
            self.at += 1;
            if self.at == self.delay.len() {
                self.at = 0;
            }
            lowest = lowest.min(gain);
            for l in 0..2 {
                // The clamp only ever trims rounding errors.
                o[l][s] = (late[l] * gain).clamp(-1.0, 1.0) * ceiling;
                peaks[0] = peaks[0].max(x[l].abs() * ceiling);
                peaks[1] = peaks[1].max(o[l][s].abs());
            }
        }
        self.gain = lowest;
        for (m, p) in self.meters.iter_mut().zip(peaks) {
            m.block(p, n);
        }
    }
    fn reset(&mut self) {
        self.inter.reset();
        self.min.reset();
        self.means.iter_mut().for_each(Mean::reset);
        self.delay.fill([0.0; 2]);
        (self.fast, self.slow, self.gain, self.at) = (1.0, 1.0, 1.0, 0);
        self.meters.iter_mut().for_each(Meter::reset);
    }
    fn latency(&self) -> usize {
        self.delay.len()
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        write_meters(out, [-to_db(self.gain), self.meters[0].db(), self.meters[1].db()])
    }
}
