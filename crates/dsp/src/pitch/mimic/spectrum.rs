//! How loud each overtone is at one moment.

use super::fit::{POINTS, Points, TOP};
use crate::math::log2;
use crate::pitch::tracker::Tracker;

/// Most samples on each side of the middle.
const HALF: usize = 220;

/// Measures overtones in a window that is a whole number of periods long:
/// then a Hann window hears each of them without a trace of its neighbours.
pub struct Spectrum {
    sum: [f32; HALF],
    diff: [f32; HALF],
    /// Correction for the tracker's band limit, dB, every 100 Hz.
    lift: Vec<f32>,
    top: f32,
}

impl Spectrum {
    pub fn new(tracker: &Tracker, sr: f32) -> Self {
        let lift = (0..64).map(|i| -20.0 * tracker.low_gain(i as f32 * 100.0).abs().max(1e-3).log10()).collect::<Vec<_>>();
        // As far up as the band limit leaves something to correct.
        let top = lift.iter().position(|l| *l > 4.5).unwrap_or(63) as f32 * 100.0;
        Self { sum: [0.0; HALF], diff: [0.0; HALF], lift, top: top.min(TOP).min(0.45 * sr) }
    }

    fn lift(&self, hz: f32) -> f32 {
        let x = (hz * 0.01).clamp(0.0, 62.9);
        let i = x as usize;
        self.lift[i] + (self.lift[i + 1] - self.lift[i]) * (x - i as f32)
    }

    /// Fill `out` with the multiples of `hz` around input time `time`, in dB
    /// where a full-scale sine is −3.
    pub fn listen(&mut self, t: &Tracker, sr: f32, time: f64, hz: f32, reach: f32, out: &mut Points) {
        let stride = t.stride();
        let rate = sr / stride as f32;
        let period = rate / hz;
        // At least two periods, and enough of a high voice for some calm.
        let periods = (0.018 * rate / period).ceil().max(2.0);
        let half = (0.5 * periods * period).min(reach / stride as f32).min(HALF as f32 - 1.0);
        let n = half as usize;
        let low = t.low();
        let middle = time.round() as i64 + t.low_delay();
        let far = (n * stride) as i64;
        let x = low.slice(middle - far, 2 * n * stride + 1);
        let centre = n * stride;
        let total = x[centre];
        let mut weight = 1.0;
        for i in 1..=n {
            let w = 0.5 + 0.5 * crate::math::sin2pi(0.5 * i as f32 / half + 0.25);
            let (a, b) = (x[centre + i * stride], x[centre - i * stride]);
            self.sum[i] = w * (a + b);
            self.diff[i] = w * (a - b);
            weight += 2.0 * w;
        }
        out.n = ((self.top / hz) as usize).min(POINTS);
        let used = out.n.div_ceil(8) * 8;
        let (mut re, mut im) = ([0.0f32; POINTS], [0.0f32; POINTS]);
        let (mut c, mut s) = ([1.0f32; POINTS], [0.0f32; POINTS]);
        let (mut dc, mut ds) = ([0.0f32; POINTS], [0.0f32; POINTS]);
        for k in 0..used {
            let a = std::f64::consts::TAU * ((k + 1) as f64 * hz as f64 / rate as f64);
            (dc[k], ds[k]) = (a.cos() as f32, a.sin() as f32);
        }
        re[..used].fill(total);
        for i in 1..=n {
            let (a, b) = (self.sum[i], self.diff[i]);
            for k in 0..used {
                let next = c[k] * dc[k] - s[k] * ds[k];
                s[k] = s[k] * dc[k] + c[k] * ds[k];
                c[k] = next;
                re[k] += a * next;
                im[k] += b * s[k];
            }
        }
        let scale = 2.0 / (weight * weight);
        for k in 0..out.n {
            let f = (k + 1) as f32 * hz;
            let p = (re[k] * re[k] + im[k] * im[k]) * scale;
            out.hz[k] = f;
            out.db[k] = 3.010_3 * log2(p + 1e-14) + self.lift(f);
        }
    }
}
