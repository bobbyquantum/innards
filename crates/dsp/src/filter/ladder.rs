//! Nonlinear ladders, solved without a feedback delay.
//!
//! Every saturating junction is replaced by the chord slope of its curve at
//! the previous state, which leaves a linear zero-delay system with an exact
//! closed-form solution per step. That keeps tuning exact and is
//! unconditionally stable, at the cost of a slight softening of the
//! nonlinearity near Nyquist, which running at 2x makes irrelevant.

use super::parts::{Os2, audio, flush, kick, lim, prewarp};
use crate::kernel::Kernel;
use crate::math::exp2;

/// Slope of the chord from the origin of a junction's transfer curve. The
/// curve x/√(1+⅔x²) has tanh's slope and curvature at zero but costs no
/// special case at zero and saturates properly for any input.
#[inline(always)]
fn chord<const N: usize>(x: [f32; N]) -> [f32; N] {
    std::array::from_fn(|i| 1.0 / (1.0 + x[i] * x[i] * (2.0 / 3.0)).sqrt())
}

/// Input and output gain for a drive setting. `volts` is what a signal of 1
/// puts across the input junction without drive. The output is compensated
/// for how much a signal of typical level gets squashed.
#[inline(always)]
fn drive_gains(volts: f32, drive: f32) -> (f32, f32) {
    let pre = volts * exp2(4.0 * lim(drive, 0.0, 1.0));
    let u = 0.35 * pre;
    (pre, (1.0 + u * u * (2.0 / 3.0)).sqrt() / pre)
}

/// Saturation makes a self-oscillating ladder go flat in proportion to how
/// far the loop gain `r` is beyond the onset, a little less so near Nyquist.
/// This is the measured (and fitted) inverse, within 4 cents up to 14 kHz.
#[inline(always)]
fn retune(g: f32, r: f32, onset: f32, full: f32, fit: (f32, f32)) -> f32 {
    let w = ((r - onset) / (full - onset)).max(0.0);
    g * (1.0 + w * (fit.0 - fit.1 * g / (1.0 + g)))
}

/// Nothing coming in, nothing left ringing, and not about to sing by itself:
/// the output is exactly zero, so the block can be skipped. Makes filters
/// that a patch has switched off (by muting their input) free.
#[inline]
fn silent(state: &[f32; 4], input: &[f32], loop_gain: f32, resonance: &[f32], onset: f32) -> bool {
    *state == [0.0; 4]
        && input.iter().all(|x| *x == 0.0)
        && resonance.iter().all(|r| loop_gain * r <= onset)
}

// ---------------------------------------------------------------------------

/// Loop gain at resonance 1. Linear theory puts self-oscillation at 4.
const LADDER_LOOP: f32 = 4.5;
/// Nominal level is warm but not audibly distorted.
const LADDER_VOLTS: f32 = 0.35;

pub struct Ladder {
    inv_sr: f32,
    s: [f32; 4],
    x1: f32,
    g1: f32,
    os: Os2<1, 4>,
}

impl Ladder {
    pub fn new(sr: f32) -> Self {
        Self {
            inv_sr: 0.5 / sr,
            s: [0.0; 4],
            x1: 0.0,
            g1: 0.0,
            os: Os2::new(),
        }
    }

    /// One high-rate step: prewarped cutoff `f`, loop gain `r`.
    #[inline(always)]
    fn step(&mut self, x: f32, f: f32, r: f32) -> [f32; 4] {
        let s = self.s;
        let mid = 0.5 * (x + self.x1) - r * s[3];
        self.x1 = x;
        let [t0, _, _, _] = chord([mid, 0.0, 0.0, 0.0]);
        let t = chord(s);
        let g: [f32; 4] = std::array::from_fn(|i| 1.0 / (1.0 + f * t[i]));
        // Each stage is v = g·(s + f·i_in) with output current t·v.
        let a3 = f * t[2] * g[3];
        let a2 = f * t[1] * g[2] * a3;
        let a1 = f * t[0] * g[1] * a2;
        let a0 = f * t0 * g[0] * a1;
        let open = g[3] * s[3] + a3 * g[2] * s[2] + a2 * g[1] * s[1] + a1 * g[0] * s[0];
        let v3 = (open + a0 * x) / (1.0 + r * a0);
        let i0 = t0 * (x - r * v3);
        let v0 = g[0] * (s[0] + f * i0);
        let v1 = g[1] * (s[1] + f * t[0] * v0);
        let v2 = g[2] * (s[2] + f * t[1] * v1);
        let v = [v0, v1, v2, v3];
        for i in 0..4 {
            self.s[i] = 2.0 * v[i] - s[i];
        }
        // Classic pole mixing.
        [
            v3,
            v1,
            2.0 * (v0 - v1),
            i0 - 4.0 * v0 + 6.0 * v1 - 4.0 * v2 + v3,
        ]
    }
}

impl Kernel for Ladder {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        if silent(&self.s, i[0], LADDER_LOOP, i[2], 4.0) {
            o.iter_mut().for_each(|o| o.fill(0.0));
            self.reset();
            return;
        }
        let g = prewarp(i[1], self.inv_sr, 5.0);
        for s in 0..o[0].len() {
            let r = LADDER_LOOP * lim(i[2][s], 0.0, 1.1);
            let (pre, post) = drive_gains(LADDER_VOLTS, i[3][s]);
            let x = (audio(i[0][s]) + kick(r > 4.0)) * pre * (1.0 + r * lim(i[4][s], 0.0, 1.0));
            let g = retune(g[s], r, 4.0, LADDER_LOOP, (0.0254, 0.082));
            let g1 = if self.g1 > 0.0 { self.g1 } else { g };
            self.g1 = g;
            let [a, b] = self.os.up([x]);
            let y0 = self.step(a[0], 0.5 * (g1 + g), r);
            let y1 = self.step(b[0], g, r);
            let y = self.os.down([y0, y1]);
            for (o, y) in o.iter_mut().zip(y) {
                o[s] = y * post;
            }
        }
        self.s.iter_mut().for_each(flush);
        self.os.flush();
    }
    fn reset(&mut self) {
        self.s = [0.0; 4];
        self.x1 = 0.0;
        self.g1 = 0.0;
        self.os.reset();
    }
}

// ---------------------------------------------------------------------------

/// Loop gain at resonance 1. A diode ladder whose first capacitor is half the
/// others oscillates at a gain of exactly 17, at √2 times its corner.
const ACID_LOOP: f32 = 18.5;
/// Low, because the input junction limits the resonance to 1/17 of its own
/// swing: at higher levels the squelch would drown in the signal.
const ACID_VOLTS: f32 = 0.12;

pub struct Acid {
    inv_sr: f32,
    s: [f32; 4],
    x1: f32,
    g1: f32,
    os: Os2<1, 1>,
}

impl Acid {
    pub fn new(sr: f32) -> Self {
        Self {
            inv_sr: 0.5 / sr,
            s: [0.0; 4],
            x1: 0.0,
            g1: 0.0,
            os: Os2::new(),
        }
    }

    /// One high-rate step. Unlike the transistor ladder every stage loads
    /// its neighbours, so the system is tridiagonal; it is eliminated from
    /// the top of the ladder down, then closed through the feedback.
    #[inline(always)]
    fn step(&mut self, x: f32, f: f32, k: f32) -> f32 {
        let [s1, s2, s3, s4] = self.s;
        let mid = 0.5 * (x + self.x1) - k * s4;
        self.x1 = x;
        let [t0, _, _, _] = chord([mid, 0.0, 0.0, 0.0]);
        let [t1, t2, t3, t4] = chord([s1 - s2, s2 - s3, s3 - s4, s4]);
        // v4 = a4 + b4·v3, v3 = a3 + b3·v2, v2 = a2 + b2·v1
        let d4 = 1.0 / (1.0 + f * (t3 + t4));
        let (a4, b4) = (s4 * d4, f * t3 * d4);
        let d3 = 1.0 / (1.0 + f * (t2 + t3 * (1.0 - b4)));
        let (a3, b3) = ((s3 + f * t3 * a4) * d3, f * t2 * d3);
        let d2 = 1.0 / (1.0 + f * (t1 + t2 * (1.0 - b3)));
        let (a2, b2) = ((s2 + f * t2 * a3) * d2, f * t1 * d2);
        // v4 = c + d·v1
        let c = a4 + b4 * (a3 + b3 * a2);
        let d = b4 * b3 * b2;
        let v1 = (s1 + 2.0 * f * (t1 * a2 + t0 * (x - k * c)))
            / (1.0 + 2.0 * f * (t1 * (1.0 - b2) + t0 * k * d));
        let v2 = a2 + b2 * v1;
        let v3 = a3 + b3 * v2;
        let v4 = a4 + b4 * v3;
        self.s = [2.0 * v1 - s1, 2.0 * v2 - s2, 2.0 * v3 - s3, 2.0 * v4 - s4];
        v4
    }
}

impl Kernel for Acid {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        if silent(&self.s, i[0], ACID_LOOP, i[2], 17.0) {
            o[0].fill(0.0);
            self.reset();
            return;
        }
        let g = prewarp(i[1], self.inv_sr, 5.0);
        for (s, y) in o[0].iter_mut().enumerate() {
            let k = ACID_LOOP * lim(i[2][s], 0.0, 1.05);
            let (pre, post) = drive_gains(ACID_VOLTS, i[3][s]);
            let x = (audio(i[0][s]) + kick(k > 17.0)) * pre * (1.0 + k * lim(i[4][s], 0.0, 1.0));
            let g = retune(g[s], k, 17.0, ACID_LOOP, (0.0117, 0.063)) * std::f32::consts::FRAC_1_SQRT_2;
            let g1 = if self.g1 > 0.0 { self.g1 } else { g };
            self.g1 = g;
            let [a, b] = self.os.up([x]);
            let y0 = self.step(a[0], 0.5 * (g1 + g), k);
            let y1 = self.step(b[0], g, k);
            *y = self.os.down([[y0], [y1]])[0] * post;
        }
        self.s.iter_mut().for_each(flush);
        self.os.flush();
    }
    fn reset(&mut self) {
        self.s = [0.0; 4];
        self.x1 = 0.0;
        self.g1 = 0.0;
        self.os.reset();
    }
}
