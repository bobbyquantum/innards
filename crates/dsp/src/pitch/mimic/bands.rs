//! Three bands of the sound as it came in, kept until the analysis has made
//! up its mind: vocal cords live in the lowest, hiss in the highest.

use crate::pitch::util::{History, dot};

/// Where the bands meet, Hz.
const CROSS: [f32; 2] = [700.0, 3500.0];
/// Moments remembered.
const KEPT: usize = 64;

/// Two-pole filter splitting a signal in two, Butterworth.
#[derive(Clone, Copy, Default)]
struct Split {
    a: [f32; 3],
    s: [f32; 2],
}

impl Split {
    fn new(hz: f32, sr: f32) -> Self {
        let g = (std::f32::consts::PI * (hz / sr).min(0.45)).tan();
        let a1 = 1.0 / (1.0 + g * (g + std::f32::consts::SQRT_2));
        Self { a: [a1, g * a1, g * g * a1], s: [0.0; 2] }
    }
    /// (below, above)
    #[inline]
    fn run(&mut self, x: f32) -> (f32, f32) {
        let v3 = x - self.s[1];
        let v1 = self.a[0] * self.s[0] + self.a[1] * v3;
        let v2 = self.s[1] + self.a[1] * self.s[0] + self.a[2] * v3;
        self.s = [2.0 * v1 - self.s[0], 2.0 * v2 - self.s[1]];
        (v2, x - std::f32::consts::SQRT_2 * v1 - v2)
    }
}

/// Power in the three bands.
pub type Power = [f32; 3];

pub struct Bands {
    split: [Split; 2],
    /// The two bands hiss is taken from.
    pub mid: History,
    pub high: History,
    sum: Power,
    kept: [Power; KEPT],
    count: usize,
    hop: usize,
}

impl Bands {
    /// `hop`: samples per moment, `delay`: how long to remember the sound.
    pub fn new(sr: f32, hop: usize, delay: usize) -> Self {
        Self {
            split: CROSS.map(|f| Split::new(f, sr)),
            mid: History::new(delay + 4096),
            high: History::new(delay + 4096),
            sum: [0.0; 3],
            kept: [[0.0; 3]; KEPT],
            count: 0,
            hop,
        }
    }

    pub fn reset(&mut self) {
        self.split.iter_mut().for_each(|s| s.s = [0.0; 2]);
        self.mid.reset();
        self.high.reset();
        (self.sum, self.kept, self.count) = ([0.0; 3], [[0.0; 3]; KEPT], 0);
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        let (low, rest) = self.split[0].run(x);
        // What is left without the highs, so that both together are whole.
        let (_, high) = self.split[1].run(rest);
        let mid = rest - high;
        self.mid.push(mid);
        self.high.push(high);
        for (s, x) in self.sum.iter_mut().zip([low, mid, high]) {
            *s += x * x;
        }
    }

    /// The end of a moment.
    pub fn mark(&mut self) {
        let k = 1.0 / self.hop as f32;
        self.kept[self.count % KEPT] = self.sum.map(|s| s * k);
        self.count += 1;
        self.sum = [0.0; 3];
        for s in &mut self.split {
            if s.s[0].abs() + s.s[1].abs() < 1e-18 {
                s.s = [0.0; 2];
            }
        }
    }

    /// How well a band repeats after `period` samples around the moment `ago`
    /// samples back: 1 for a buzz, 0 for hiss.
    pub fn repeats(band: &History, ago: usize, period: f32) -> f32 {
        let lag = period.round() as i64;
        let n = (lag as usize).clamp(128, 640);
        // Swings are never equally long to the sample.
        let slack = (lag / 100).clamp(1, 4);
        let start = band.end() - (ago.min(3000) + n / 2) as i64 - lag / 2;
        let start = start.min(band.end() - n as i64 - lag - slack);
        let a = band.slice(start, n);
        let ea = dot(a, a);
        let mut best = 0.0f32;
        for k in lag - slack..=lag + slack {
            let b = band.slice(start + k, n);
            best = best.max(dot(a, b) / (ea * dot(b, b) + 1e-20).sqrt());
        }
        best
    }

    /// Mean power of `n` (odd) moments around the one `back` before the
    /// newest, those in the middle counting most.
    pub fn around(&self, back: usize, n: usize) -> Power {
        let half = (n / 2) as i64;
        let (mut sum, mut weight) = ([0.0; 3], 0.0);
        for d in -half..=half {
            let k = back as i64 + d;
            if k < 0 || k as usize >= self.count.min(KEPT) {
                continue;
            }
            let w = (half + 1 - d.abs()) as f32;
            weight += w;
            let p = &self.kept[(self.count - 1 - k as usize) % KEPT];
            for (s, p) in sum.iter_mut().zip(p) {
                *s += w * p;
            }
        }
        sum.map(|s| s / f32::max(weight, 1.0))
    }
}
