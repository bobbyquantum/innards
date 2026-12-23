//! A bank of decaying resonators, eight at a time.
//!
//! Each mode is a complex number turned and shrunk every sample. Pitch and
//! decay are exact, may change while ringing, and nothing can blow up as
//! long as the radius is below one. Sound shaping happens at the *input*
//! (each mode takes its share of the striking force), never at the output, so
//! retuning or restriking a ringing bank cannot click.

use crate::math::exp2;
use crate::osc::util::sine;

pub(crate) type Eight = [f32; 8];

pub(crate) struct Modes<const G: usize> {
    pub re: [Eight; G],
    pub im: [Eight; G],
    cos: [Eight; G],
    sin: [Eight; G],
    /// Share of the input force.
    pub gain: [Eight; G],
    /// Frequency in cycles per sample at the nominal pitch, and decay as
    /// log2 of the radius per sample.
    pub freq: [Eight; G],
    pub fall: [Eight; G],
    /// Groups in use.
    pub used: usize,
}

/// Decay per sample (log2) for a T60 in seconds.
#[inline(always)]
pub(crate) fn fall(t60: f32, sr: f32) -> f32 {
    -9.965_784 / (t60.max(0.002) * sr)
}

impl<const G: usize> Modes<G> {
    pub fn new() -> Self {
        Self {
            re: [[0.0; 8]; G],
            im: [[0.0; 8]; G],
            cos: [[0.0; 8]; G],
            sin: [[0.0; 8]; G],
            gain: [[0.0; 8]; G],
            freq: [[0.0; 8]; G],
            fall: [[-1.0; 8]; G],
            used: G,
        }
    }
    pub fn clear(&mut self) {
        self.re = [[0.0; 8]; G];
        self.im = [[0.0; 8]; G];
    }

    /// Recompute the rotations with all frequencies scaled by `bend`. Modes
    /// that would pass Nyquist die at once and take no input.
    pub fn tune(&mut self, bend: f32) {
        for g in 0..self.used {
            for j in 0..8 {
                let f = self.freq[g][j] * bend;
                let ok = if f < 0.47 { 1.0 } else { 0.0 };
                let r = exp2(self.fall[g][j]) * ok;
                self.cos[g][j] = r * sine(f + 0.25);
                self.sin[g][j] = r * sine(f);
            }
        }
    }

    /// Advance one sample with force `x`; `keep` (≤ 1) damps everything.
    /// Returns the displacement (im) and velocity (re) sums per slot of eight,
    /// which the caller mixes to taste.
    #[inline(always)]
    pub fn tick(&mut self, x: f32, keep: f32) -> (Eight, Eight) {
        let (mut si, mut sr) = ([0.0f32; 8], [0.0f32; 8]);
        for g in 0..self.used.min(G) {
            let (re, im) = (&mut self.re[g], &mut self.im[g]);
            let (c, s, k) = (&self.cos[g], &self.sin[g], &self.gain[g]);
            for j in 0..8 {
                let a = (re[j] * c[j] - im[j] * s[j]) * keep + x * k[j];
                let b = (re[j] * s[j] + im[j] * c[j]) * keep;
                re[j] = a;
                im[j] = b;
                sr[j] += a;
                si[j] += b;
            }
        }
        (si, sr)
    }

    /// Sum of squared amplitudes.
    pub fn energy(&self) -> f32 {
        let sq = |v: &[Eight; G]| v.iter().flatten().map(|x| x * x).sum::<f32>();
        sq(&self.re) + sq(&self.im)
    }

    /// Scale the input shares so that a force pulse with spectrum `pulse`
    /// (gain at a frequency in cycles per sample) makes the bank ring at
    /// `rms`. Returns the resulting scale for the force.
    pub fn loudness(&self, bend: f32, pulse: impl Fn(f32) -> f32) -> f32 {
        let mut power = 0.0f32;
        for g in 0..self.used {
            for j in 0..8 {
                let f = self.freq[g][j] * bend;
                if f < 0.47 {
                    let a = self.gain[g][j] * pulse(f);
                    power += 0.5 * a * a;
                }
            }
        }
        1.0 / power.sqrt().max(1e-9)
    }
}

/// The force of a mallet, hammer or finger: a smooth pulse of unit area.
#[derive(Clone, Copy, Default)]
pub(crate) struct Strike {
    /// 0..1 through the pulse, and its speed.
    t: f32,
    dt: f32,
    area: f32,
}

impl Strike {
    /// Contact of `width` samples transferring `area`.
    pub fn hit(&mut self, width: f32, area: f32) {
        self.t = 0.0;
        self.dt = 1.0 / width.max(1.5);
        self.area = area;
    }
    #[inline(always)]
    pub fn next(&mut self) -> f32 {
        if self.dt == 0.0 {
            return 0.0;
        }
        self.t += self.dt;
        if self.t >= 1.0 {
            self.dt = 0.0;
            return 0.0;
        }
        self.area * self.dt * (1.0 + sine(self.t - 0.25))
    }
    pub fn active(&self) -> bool {
        self.dt != 0.0
    }
    /// Magnitude of the pulse's spectrum at `f` cycles per sample.
    #[inline(always)]
    pub fn spectrum(f: f32, width: f32) -> f32 {
        let x = f * width.max(1.5);
        if (x - 1.0).abs() < 1e-3 {
            return 0.5;
        }
        if x < 1e-3 {
            return 1.0;
        }
        (sine(0.5 * x) / (std::f32::consts::PI * x * (1.0 - x * x))).abs()
    }
}

/// Mix the eight slots into two channels. Slots get different phases, equal
/// and opposite left and right: wide, but fully mono compatible.
#[derive(Clone, Copy)]
pub(crate) struct Spread {
    width: f32,
    cos: Eight,
    sin: Eight,
}

impl Spread {
    pub fn new() -> Self {
        Self {
            width: 0.0,
            cos: [1.0; 8],
            sin: [0.0; 8],
        }
    }
    #[inline(always)]
    pub fn set(&mut self, width: f32) {
        if width != self.width {
            self.width = width;
            const TURN: Eight = [0.02, -0.13, 0.16, -0.08, 0.11, -0.17, 0.06, -0.15];
            self.cos = TURN.map(|t| sine(0.25 + t * width));
            self.sin = TURN.map(|t| sine(t * width));
        }
    }
    #[inline(always)]
    pub fn mix(&self, im: &Eight, re: &Eight) -> (f32, f32) {
        let (mut mid, mut side) = (0.0, 0.0);
        for j in 0..8 {
            mid += im[j] * self.cos[j];
            side += re[j] * self.sin[j];
        }
        (mid + side, mid - side)
    }
}
