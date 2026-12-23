//! Band-limited discontinuities.
//!
//! Oscillators write their naive waveform and tell this buffer where between
//! two samples it jumped (`step`), bent (`kink`) or spiked (`spike`). The
//! difference between the ideal and the band-limited event, tabulated from a
//! windowed sinc, is added around it. That costs a dozen nanoseconds per event
//! and nothing in between, and rejects aliases by about 80 dB, which
//! two-point polynomial corrections are far from.
//!
//! Output is [`HALF`] samples late.

use std::sync::OnceLock;

use super::util::fin;
use crate::kernel::BLOCK;

pub(crate) const HALF: usize = 12;
const TAPS: usize = 2 * HALF;
const PHASES: usize = 64;

type Rows = [[f32; TAPS]; PHASES + 1];

struct Tables {
    step: Rows,
    kink: Rows,
    spike: Rows,
}

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..40 {
        term *= (x / (2.0 * k as f64)).powi(2);
        sum += term;
    }
    sum
}

/// Kaiser-windowed sinc, `t` in samples, `cut` in cycles per sample.
pub(crate) fn windowed_sinc(t: f64, half: f64, cut: f64, beta: f64) -> f64 {
    let u = t / half;
    if u.abs() >= 1.0 {
        return 0.0;
    }
    let x = std::f64::consts::TAU * cut * t;
    let s = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
    2.0 * cut * s * bessel_i0(beta * (1.0 - u * u).sqrt()) / bessel_i0(beta)
}

fn tables() -> &'static Tables {
    static T: OnceLock<Box<Tables>> = OnceLock::new();
    T.get_or_init(|| {
        // Integrate on a fine grid (trapezoid), then pick the values needed.
        const FINE: usize = 16;
        let per = PHASES * FINE;
        let n = TAPS * per;
        let dt = 1.0 / per as f64;
        let h: Vec<f64> = (0..=n)
            .map(|i| windowed_sinc(i as f64 * dt - HALF as f64, HALF as f64, 0.45, 8.0))
            .collect();
        let cum = |f: &[f64]| {
            let mut acc = 0.0;
            let mut v = vec![0.0; f.len()];
            for i in 1..f.len() {
                acc += 0.5 * (f[i] + f[i - 1]) * dt;
                v[i] = acc;
            }
            v
        };
        let mut int1 = cum(&h);
        let total = int1[n];
        int1.iter_mut().for_each(|v| *v /= total);
        let int2 = cum(&int1);
        let mut t = Box::new(Tables {
            step: [[0.0; TAPS]; PHASES + 1],
            kink: [[0.0; TAPS]; PHASES + 1],
            spike: [[0.0; TAPS]; PHASES + 1],
        });
        for p in 0..=PHASES {
            for k in 0..TAPS {
                let i = k * per + p * FINE;
                let time = i as f64 * dt - HALF as f64;
                let after = k >= HALF;
                t.step[p][k] = (int1[i] - after as u8 as f64) as f32;
                t.kink[p][k] = (int2[i] - if after { time } else { 0.0 }) as f32;
                t.spike[p][k] = (h[i] / total) as f32;
            }
        }
        t
    })
}

/// Output accumulator for one channel.
#[derive(Clone)]
pub(crate) struct Blep {
    t: &'static Tables,
    buf: [f32; BLOCK + TAPS],
}

impl Blep {
    pub fn new() -> Self {
        Self {
            t: tables(),
            buf: [0.0; BLOCK + TAPS],
        }
    }
    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }
    /// Add the uncorrected waveform for frame `i` of this block.
    #[inline(always)]
    pub fn naive(&mut self, i: usize, v: f32) {
        self.buf[i + HALF] += v;
    }
    /// The place for the uncorrected waveform of all `n` frames.
    #[inline(always)]
    pub fn naive_block(&mut self, n: usize) -> &mut [f32] {
        &mut self.buf[HALF..HALF + n]
    }
    #[inline(always)]
    fn add(&mut self, rows: &Rows, i: usize, ago: f32, gain: f32) {
        let x = fin(ago, 0.0, 0.999_99) * PHASES as f32;
        let p = x as usize;
        let f = x - p as f32;
        let (a, b) = (&rows[p], &rows[p + 1]);
        let dst: &mut [f32; TAPS] = (&mut self.buf[i..i + TAPS]).try_into().expect("in range");
        for k in 0..TAPS {
            dst[k] += (a[k] + (b[k] - a[k]) * f) * gain;
        }
    }
    /// The waveform jumped by `height`, `ago` (0..1) samples before frame `i`.
    #[inline]
    pub fn step(&mut self, i: usize, ago: f32, height: f32) {
        self.add(&self.t.step, i, ago, height);
    }
    /// [`Self::step`] at the same moment in two channels.
    #[inline]
    pub fn step_pair(pair: [&mut Self; 2], i: usize, ago: f32, height: [f32; 2]) {
        let [l, r] = pair;
        let x = fin(ago, 0.0, 0.999_99) * PHASES as f32;
        let p = x as usize;
        let f = x - p as f32;
        let (a, b) = (&l.t.step[p], &l.t.step[p + 1]);
        let row: [f32; TAPS] = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * f);
        for (o, height) in [(l, height[0]), (r, height[1])] {
            for (y, x) in o.buf[i..i + TAPS].iter_mut().zip(&row) {
                *y += x * height;
            }
        }
    }
    /// The slope changed by `slope` per sample.
    #[inline]
    pub fn kink(&mut self, i: usize, ago: f32, slope: f32) {
        self.add(&self.t.kink, i, ago, slope);
    }
    /// A band-limited impulse of the given area.
    #[inline]
    pub fn spike(&mut self, i: usize, ago: f32, area: f32) {
        self.add(&self.t.spike, i, ago, area);
    }
    /// Emit a finished block and move on.
    #[inline]
    pub fn finish(&mut self, out: &mut [f32]) {
        let n = out.len();
        out.copy_from_slice(&self.buf[..n]);
        self.advance(n);
    }
    #[inline]
    pub fn advance(&mut self, n: usize) {
        self.buf.copy_within(n..n + TAPS, 0);
        self.buf[TAPS..TAPS + n].fill(0.0);
    }
    /// Finished samples of the current block, before [`Self::advance`].
    #[inline(always)]
    pub fn ready(&self, i: usize) -> f32 {
        self.buf[i]
    }
}
