//! Delay line for waveguides, and tuning helpers.

use std::sync::OnceLock;

const PHASES: usize = 256;

/// 7th-order Lagrange interpolation between the middle two of eight samples.
/// Unlike a windowed sinc its gain never exceeds one, so a string loop with
/// losses close to zero stays stable, and unlike an allpass it can be
/// modulated freely.
fn weights() -> &'static [[f32; 8]; PHASES + 1] {
    static T: OnceLock<Box<[[f32; 8]; PHASES + 1]>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Box::new([[0.0; 8]; PHASES + 1]);
        for (p, row) in t.iter_mut().enumerate() {
            let x = p as f64 / PHASES as f64;
            for (k, w) in row.iter_mut().enumerate() {
                let xk = k as f64 - 3.0;
                *w = (0..8)
                    .filter(|j| *j != k)
                    .map(|j| {
                        let xj = j as f64 - 3.0;
                        (x - xj) / (xk - xj)
                    })
                    .product::<f64>() as f32;
            }
        }
        t
    })
}

/// Shortest delay [`Line::read`] can give.
pub(crate) const MIN_DELAY: f32 = 4.0;

pub(crate) struct Line {
    w: &'static [[f32; 8]; PHASES + 1],
    /// Everything is stored twice, `size` apart, so reads are contiguous.
    /// Newest first: a sample at delay d sits at `at + d − 1`.
    buf: Vec<f32>,
    size: usize,
    at: usize,
}

impl Line {
    pub fn new(max_delay: f32) -> Self {
        let size = (max_delay as usize + 16).next_power_of_two();
        Self {
            w: weights(),
            buf: vec![0.0; size * 2],
            size,
            at: 0,
        }
    }
    pub fn max_delay(&self) -> f32 {
        (self.size - 8) as f32
    }
    /// Value `d` pushes ago: 1 is the latest. Clamped to what is possible.
    #[inline(always)]
    pub fn read(&self, d: f32) -> f32 {
        let d = d.max(MIN_DELAY).min(self.max_delay());
        let i = d as usize;
        let x = (d - i as f32) * PHASES as f32;
        let p = x as usize;
        let f = x - p as f32;
        let (a, b) = (&self.w[p], &self.w[p + 1]);
        let from = self.at + i - 4;
        let s: &[f32; 8] = self.buf[from..from + 8].try_into().expect("in range");
        let mut acc = [0.0f32; 4];
        for k in 0..4 {
            let wa = a[k] + (b[k] - a[k]) * f;
            let wb = a[k + 4] + (b[k + 4] - a[k + 4]) * f;
            acc[k] = s[k] * wa + s[k + 4] * wb;
        }
        (acc[0] + acc[1]) + (acc[2] + acc[3])
    }
    #[inline(always)]
    pub fn push(&mut self, x: f32) {
        self.at = if self.at == 0 {
            self.size - 1
        } else {
            self.at - 1
        };
        let x = if x.abs() > 1e-15 { x } else { 0.0 };
        self.buf[self.at] = x;
        self.buf[self.at + self.size] = x;
    }
    /// Add to what was pushed `d` samples ago, spread over two samples.
    #[inline(always)]
    pub fn add(&mut self, d: f32, x: f32) {
        let d = d.max(1.0).min(self.max_delay()) - 1.0;
        let i = d as usize;
        let f = d - i as f32;
        for (k, v) in [(i, x * (1.0 - f)), (i + 1, x * f)] {
            let k = (self.at + k) & (self.size - 1);
            self.buf[k] += v;
            self.buf[k + self.size] += v;
        }
    }
    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// One-pole lowpass y = (1−a)·x + a·y₋₁, designed for a gain at one frequency.
#[derive(Clone, Copy, Default)]
pub(crate) struct Loss {
    pub a: f32,
}

impl Loss {
    /// Gain `g` (< 1) at `w` radians per sample, 1 at dc.
    pub fn with_gain(g: f32, w: f32) -> Self {
        let g2 = (g * g).clamp(1e-6, 0.999_999) as f64;
        let b = (1.0 - g2 * (w as f64).cos()) / (1.0 - g2);
        Self {
            a: (b - (b * b - 1.0).max(0.0).sqrt()).clamp(0.0, 0.98) as f32,
        }
    }
    pub fn gain(self, w: f32) -> f32 {
        (1.0 - self.a)
            / (1.0 - 2.0 * self.a * w.cos() + self.a * self.a)
                .max(1e-9)
                .sqrt()
    }
    /// Phase delay in samples.
    pub fn delay(self, w: f32) -> f32 {
        (self.a * w.sin()).atan2(1.0 - self.a * w.cos()) / w.max(1e-6)
    }
}

/// Phase delay in samples of the first-order allpass (c + z⁻¹)/(1 + c·z⁻¹).
pub(crate) fn allpass_delay(c: f32, w: f32) -> f32 {
    let w = w.max(1e-6);
    let num = (-w.sin()).atan2(c + w.cos());
    let den = (-c * w.sin()).atan2(1.0 + c * w.cos());
    let ph = -(num - den);
    (if ph < 0.0 {
        ph + std::f32::consts::TAU
    } else {
        ph
    }) / w
}

/// Notices when a loop has nothing left to say, so that strings and pipes
/// nobody plays cost nothing.
#[derive(Clone, Copy, Default)]
pub(crate) struct Doze {
    pub quiet: f32,
    asleep: bool,
}

impl Doze {
    /// Awake, and certain to stay so for the next `n` frames.
    pub fn awake_for(&self, n: usize) -> bool {
        !self.asleep && self.quiet + (n as f32) < 64.0
    }
    /// Well below what 24 bits can hold.
    pub const SILENCE: f32 = 1e-7;

    /// True while there is nothing to compute. `driven`: something excites
    /// the loop right now.
    #[inline(always)]
    pub fn sleeps(&mut self, driven: bool) -> bool {
        if driven {
            *self = Self::default();
        }
        self.asleep
    }
    /// Listen to the loop. Returns true once, when it has been silent for a
    /// few turns of `period` samples: time to clear out what is left.
    #[inline(always)]
    pub fn hear(&mut self, x: f32, period: f32) -> bool {
        self.quiet = if x.abs() < Self::SILENCE { self.quiet + 1.0 } else { 0.0 };
        self.asleep = self.quiet > 3.0 * period + 64.0;
        self.asleep
    }
}

/// Holds a self-oscillating model on pitch. The frequency such a loop settles
/// at depends on how hard it is driven; this listens to the output against a
/// reference at the wanted frequency and trims the loop length by the drift
/// between the two, slowly enough to leave vibrato and bends alone.
pub(crate) struct Tuner {
    pub phase: f32,
    pub z: [(f32, f32); 2],
    angle: f32,
    /// Cycles since the last comparison.
    pub turns: f32,
    settle: u32,
    pub trim: f32,
}

impl Tuner {
    pub fn new() -> Self {
        Self {
            phase: 0.0,
            z: [(0.0, 0.0); 2],
            angle: 0.0,
            turns: 0.0,
            settle: 0,
            trim: 1.0,
        }
    }
    /// `f` in cycles per sample. Returns the factor for the loop length.
    #[inline(always)]
    pub fn next(&mut self, x: f32, f: f32) -> f32 {
        use crate::osc::util::sine;
        self.phase += f;
        self.phase -= self.phase.floor();
        let (c, s) = (sine(self.phase + 0.25), sine(self.phase));
        let k = (f * 0.7).min(0.2);
        let (re, im) = (x * c, -x * s);
        self.z[0].0 += (re - self.z[0].0) * k;
        self.z[0].1 += (im - self.z[0].1) * k;
        self.z[1].0 += (self.z[0].0 - self.z[1].0) * k;
        self.z[1].1 += (self.z[0].1 - self.z[1].1) * k;
        self.turns += f;
        if self.turns >= Self::TURNS {
            self.compare();
        }
        self.trim
    }
    /// Cycles between comparisons.
    pub const TURNS: f32 = 8.0;

    #[cold]
    pub fn compare(&mut self) {
        let (re, im) = self.z[1];
        let angle = im.atan2(re);
        let mut d = (angle - self.angle) / std::f32::consts::TAU;
        d -= d.round();
        self.angle = angle;
        if re.hypot(im) < 1e-3 {
            self.settle = 0;
        } else {
            self.settle += 1;
            // Sharp by d cycles in `turns`: lengthen the loop accordingly.
            if self.settle > 2 {
                let e = (d / self.turns).clamp(-0.01, 0.01);
                self.trim = (self.trim * (1.0 + 0.4 * e)).clamp(0.94, 1.06);
            }
        }
        self.turns = 0.0;
    }
    pub fn clear(&mut self) {
        *self = Self::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolation_is_accurate_and_passive() {
        let mut l = Line::new(100.0);
        let w = 0.7f32;
        for i in 0..300 {
            l.push((w * i as f32).sin());
        }
        for d in [4.0f32, 7.3, 20.5, 63.99] {
            let want = (w * (300.0 - d)).sin();
            assert!((l.read(d) - want).abs() < 1e-4, "{d}: {} {want}", l.read(d));
        }
        for row in weights() {
            for k in 1..40 {
                let w = std::f64::consts::PI * k as f64 / 40.0;
                let (re, im) = row.iter().enumerate().fold((0.0, 0.0), |(r, i), (n, c)| {
                    (
                        r + *c as f64 * (w * n as f64).cos(),
                        i + *c as f64 * (w * n as f64).sin(),
                    )
                });
                assert!(re.hypot(im) < 1.000_01);
            }
        }
    }

    #[test]
    fn phase_delays_are_right() {
        assert!((allpass_delay(0.0, 0.3) - 1.0).abs() < 1e-5);
        assert!((allpass_delay(-0.5, 0.001) - 3.0).abs() < 1e-3);
        assert!((Loss { a: 0.5 }.delay(0.001) - 1.0).abs() < 1e-3);
        let l = Loss::with_gain(0.8, 0.5);
        assert!((l.gain(0.5) - 0.8).abs() < 1e-3);
    }
}
