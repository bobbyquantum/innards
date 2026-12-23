//! What mouths usually do, and how large the person is.
//!
//! Between two overtones of a high voice a formant can hide anywhere. People
//! use only some combinations, those of the vowels of their languages, and
//! this knows which: a map of published averages, blurred so that everything
//! near them is fine and only the outlandish is expensive. The same map tells
//! the size of a throat. All formants of a child are higher than those of a
//! man, so there is one size at which what somebody sings falls on vowels.

use crate::math::{exp2, log2};
use crate::singer::Phone::{self, *};
use crate::singer::mouth::{MAN, SIZE_OCTAVES};
use crate::singer::phone::tract;

/// Sounds with a clear throat, and how much time people spend on them.
const KNOWN: [(Phone, f32); 20] = [
    (AA, 2.0),
    (AE, 1.5),
    (AH, 2.0),
    (AO, 1.5),
    (AX, 1.0),
    (EH, 2.0),
    (ER, 1.0),
    (IH, 1.5),
    (IY, 2.0),
    (OW, 2.0),
    (UH, 1.5),
    (UW, 2.0),
    (L, 0.5),
    (R, 0.7),
    (W, 0.5),
    (Y, 0.5),
    (M, 0.4),
    (N, 0.4),
    (NG, 0.3),
    (EY, 1.0),
];
/// How far people stray from the averages, octaves.
const SPREAD: [f32; 3] = [0.17, 0.13, 0.09];

/// Octaves between points of the map.
const STEP: f32 = 0.05;
/// log2 Hz of its corner for an average man, and its size.
const CORNER: [f32; 2] = [7.4, 8.8];
const ROWS: usize = 66;
const COLS: usize = 62;

pub struct Prior {
    /// Badness of a pair of formants, the third one that goes with it, and
    /// how firmly it does.
    map: Vec<[f32; 3]>,
}

impl Prior {
    pub fn new() -> Self {
        let known = KNOWN.map(|(p, w)| (tract(p).male.map(log2), w));
        let total: f32 = known.iter().map(|k| k.1).sum();
        let cell = |i: usize| -> [f32; 3] {
            let f = [CORNER[0] + STEP * (i / COLS) as f32, CORNER[1] + STEP * (i % COLS) as f32];
            let far = |k: &[f32; 3]| (0..2).map(|a| ((f[a] - k[a]) / SPREAD[a]).powi(2)).sum::<f32>();
            let near = known.iter().map(|k| far(&k.0)).fold(f32::MAX, f32::min);
            // How much of each known sound there is here.
            let share = known.map(|k| k.1 / total * (-0.5 * (far(&k.0) - near)).exp());
            let sum: f32 = share.iter().sum();
            let mean = share.iter().zip(&known).map(|(s, k)| s * k.0[2]).sum::<f32>() / sum;
            let var = share.iter().zip(&known).map(|(s, k)| s * (k.0[2] - mean).powi(2)).sum::<f32>() / sum;
            [near - 2.0 * sum.ln() - 3.0, mean, 1.0 / (var + SPREAD[2] * SPREAD[2])]
        };
        Self { map: (0..ROWS * COLS).map(cell).collect() }
    }

    /// How much higher than an average man's the formants of this size are.
    pub fn scale(size: f32) -> f32 {
        exp2(SIZE_OCTAVES * (size - MAN))
    }

    /// For the first two formants (log2 Hz) of a throat of this size: their
    /// badness (−2·log of a probability), the third formant expected with
    /// them, and the badness per square octave of finding it elsewhere.
    pub fn pair(&self, a: f32, b: f32, size: f32) -> (f32, f32, f32) {
        let shift = SIZE_OCTAVES * (size - MAN);
        let place = |x: f32, corner: f32, n: usize| {
            let x = ((x - shift - corner) / STEP).clamp(0.0, n as f32 - 1.001);
            (x as usize, x.fract())
        };
        let ((i, s), (j, t)) = (place(a, CORNER[0], ROWS), place(b, CORNER[1], COLS));
        let at = |i: usize, j: usize| &self.map[i * COLS + j];
        let (p, q, r, u) = (at(i, j), at(i, j + 1), at(i + 1, j), at(i + 1, j + 1));
        let mix = |k: usize| {
            let (x, y) = (p[k] + (q[k] - p[k]) * t, r[k] + (u[k] - r[k]) * t);
            x + (y - x) * s
        };
        (soft(mix(0)), mix(1) + shift, mix(2))
    }

    /// Badness of three formants (log2 Hz) for a throat of this size.
    pub fn cost(&self, f: [f32; 3], size: f32) -> f32 {
        let (bad, middle, firm) = self.pair(f[0], f[1], size);
        bad + stray(firm, f[2] - middle)
    }
}

/// Badness of a third formant this far (octaves) from where it was expected.
/// It has a limit: some voices hardly have a third formant, and then the
/// fourth passes for it.
#[inline(always)]
pub fn stray(firm: f32, off: f32) -> f32 {
    const MOST: f32 = 12.0;
    let bad = firm * off * off;
    bad / (1.0 + bad / MOST)
}

/// Strange is not impossible: far away the badness grows at half the pace.
fn soft(bad: f32) -> f32 {
    if bad > 8.0 { 4.0 + 0.5 * bad } else { bad }
}

const SIZES: usize = 30;
const SMALLEST: f32 = -1.4;
const SIZE_STEP: f32 = 0.1;

/// Learns the size of a person from the formants they sing.
pub struct Size {
    /// Badness of every size, the best at 0.
    votes: [f32; SIZES],
    pub now: f32,
}

impl Size {
    pub fn new() -> Self {
        let mut s = Self { votes: [0.0; SIZES], now: 0.0 };
        s.settle();
        s
    }

    fn at(i: usize) -> f32 {
        SMALLEST + SIZE_STEP * i as f32
    }

    /// Formants (log2 Hz) heard for `dt` seconds on this note, and how
    /// clearly (0..1).
    pub fn hear(&mut self, prior: &Prior, f: [f32; 3], note: f32, clear: f32, dt: f32) {
        // A mouth takes about an eighth of a second to say something new, and
        // half a minute ago it may have been somebody else.
        let weight = clear * dt / 0.12;
        let keep = (-clear * dt / 30.0).exp();
        // Low voices belong to large people, with many exceptions.
        let likely = ((note - 57.0) / 16.0).clamp(-0.9, 0.9);
        for (i, v) in self.votes.iter_mut().enumerate() {
            let s = Self::at(i);
            let vowel = prior.cost(f, s).min(14.0);
            let body = 0.25 * ((s - likely) / 0.6).powi(2);
            *v = *v * keep + weight * (vowel + body);
        }
        self.settle();
    }

    fn settle(&mut self) {
        let least = self.votes.iter().copied().fold(f32::MAX, f32::min);
        let (mut sum, mut mean) = (0.0, 0.0);
        for (i, v) in self.votes.iter_mut().enumerate() {
            *v -= least;
            let s = Self::at(i);
            // Without evidence everybody is of average size.
            let p = (-0.5 * (*v + (s / 0.8).powi(2))).exp();
            sum += p;
            mean += p * s;
        }
        self.now = mean / sum;
    }
}
