//! Finds the first three formants of one moment of a voice.
//!
//! Linear prediction, the usual way, fits an envelope to the whole spectrum
//! and then falls for the harmonics of high voices: with a soprano's overtones
//! 500 Hz apart, its peaks are overtones, not formants. This looks at the
//! overtones only, where the spectrum is known, and asks which mouth would
//! have made them that loud. In decibels a voice is a sum: loudness, tilt of
//! the vocal cords, one resonance curve per formant. So the squared error of
//! any combination of three formants is a sum of numbers that can be worked
//! out for pairs of them, and all ten thousand combinations on a grid can be
//! compared in microseconds, with the best loudness and tilt for each. The
//! best few are then moved off the grid by Gauss–Newton steps.

use super::prior::{Prior, stray};
use crate::math::{exp2, log2};

/// Most overtones looked at.
pub const POINTS: usize = 64;
/// Candidates returned.
pub const BEST: usize = 10;
/// Of these with a closed mouth: m, n and ng.
const CLOSED: usize = 3;
/// First three formants of an average man's m, n and ng, how firmly they are
/// there (1/octaves²), and where the closed mouth swallows sound, Hz.
const MURMUR: [([f32; N], f32); CLOSED] =
    [([265.0, 1100.0, 2200.0], 900.0), ([265.0, 1550.0, 2500.0], 1600.0), ([265.0, 1950.0, 2450.0], 3000.0)];
const MURMUR_FIRM: [f32; N] = [70.0, 35.0, 60.0];
/// Formants looked for.
pub const N: usize = 3;
/// Shapes of the voice source: loudness, tilt, bend, lowest overtones.
const SOURCE: usize = 4;

/// What cords usually sound like: tilt at 1 kHz (dB per octave), bend of it,
/// and how far the lowest overtones stick out (dB), with how much each of them
/// varies (squared). Firm opinions: a real voice bent through a microphone is
/// closer to them than to whatever a free fit would blame on the cords.
const USUAL: [(f32, f32); SOURCE - 1] = [(-7.5, 3.0), (0.3, 0.15), (-1.0, 3.0)];
/// dB by which overtones miss the model.
const SIGMA: f32 = 2.5;
/// Badness of any closed mouth: people mostly sing with an open one.
const RARE: f32 = 2.0;

/// Grid step in octaves.
pub const STEP: f32 = 0.1;
/// log2 Hz of the lowest formant and number of steps, for each formant:
/// 200–1280 Hz, 520–3400 Hz, 1370–4500 Hz.
pub const AXES: [(f32, usize); N] = [(7.644, 28), (9.022, 28), (10.42, 18)];
const CELLS: usize = AXES[0].1 + AXES[1].1 + AXES[2].1;
const FIRST: [usize; N] = [0, AXES[0].1, AXES[0].1 + AXES[1].1];
/// Closest neighbours, octaves.
const APART: [f32; 2] = [0.28, 0.12];

/// What nose and closed mouth do to the spectrum on top of the formants: a
/// low resonance of the nose, and a hole where the mouth is a dead end.
fn murmur(hz: f32, hole: f32, scale: f32) -> f32 {
    let (hole, wide) = (hole * scale, 0.35 * hole * scale + 150.0);
    resonance(hz, 280.0 * scale, 100.0) - resonance(hz, 470.0 * scale, 140.0) + resonance(hz, hole, wide)
        - resonance(hz, hole, 0.25 * wide)
}

/// What to expect of a candidate's formants.
fn badness(prior: &Prior, f: [f32; N], size: f32, nose: u8) -> f32 {
    match nose.checked_sub(1) {
        None => prior.cost(f, size),
        Some(z) => {
            let up = log2(Prior::scale(size));
            RARE + (0..N).map(|i| MURMUR_FIRM[i] * (f[i] - log2(MURMUR[z as usize].0[i]) - up).powi(2)).sum::<f32>()
        }
    }
}

/// Spacing and number of frequencies in the table of resonance curves.
const BIN: f32 = 25.0;
const BINS: usize = 232;
/// Highest frequency anything here can be asked about.
pub const TOP: f32 = BIN * (BINS - 2) as f32;

/// The overtones of one moment.
#[derive(Clone)]
pub struct Points {
    pub n: usize,
    pub hz: [f32; POINTS],
    pub db: [f32; POINTS],
    /// How much each counts, 0..1.
    pub weight: [f32; POINTS],
}

impl Points {
    pub fn new() -> Self {
        Self { n: 0, hz: [0.0; POINTS], db: [0.0; POINTS], weight: [0.0; POINTS] }
    }
}

/// A mouth that would explain what was heard.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cand {
    /// log2 Hz.
    pub f: [f32; N],
    /// Badness, comparable to −2·log(probability).
    pub cost: f32,
    /// How fast the overtones of the cords fall, dB per octave.
    pub tilt: f32,
    /// 0: the mouth is open. Otherwise closed for m, n or ng, and the sound
    /// goes through the nose.
    pub nose: u8,
    /// How much louder this mouth makes the overtones, dB.
    pub gain: f32,
}

/// A spectrum with what the best fitting source says about it.
#[derive(Clone, Copy)]
struct Curve {
    y: [f32; POINTS],
    s: [f32; SOURCE],
}

const FLAT: Curve = Curve { y: [0.0; POINTS], s: [0.0; SOURCE] };

pub struct Fit {
    /// dB of each resonance on the grid, over frequency.
    table: Vec<[f32; BINS]>,
    /// dB of all resonances above the third, by frequency over tube spacing.
    above: Vec<f32>,
    curves: Vec<Curve>,
    pairs: [Vec<f32>; N],
    surface: Vec<f32>,
    root: [f32; POINTS],
    /// Overtones of an average voice behind an open mouth.
    usual: [f32; POINTS],
    chol: [[f32; SOURCE]; SOURCE],
    basis: [[f32; POINTS]; SOURCE],
    mean: [f32; SOURCE],
    firm: [f32; SOURCE],
}

/// The lowest overtones stand out in a loose voice and hide in a pressed one.
fn first(k: usize) -> f32 {
    [1.0, 0.35][..].get(k).copied().unwrap_or(0.0)
}

/// Losses, Hz.
fn width(i: usize, hz: f32) -> f32 {
    match i {
        0 => 55.0 + 0.04 * hz,
        1 => 60.0 + 0.035 * hz,
        _ => 70.0 + 0.045 * hz,
    }
}

/// log2 for positive normal numbers, good to 1e-4, and made of steps that a
/// compiler can do eight at a time.
#[inline(always)]
fn quick_log2(x: f32) -> f32 {
    let bits = x.to_bits();
    let e = ((bits >> 23) as i32 - 127) as f32;
    let m = f32::from_bits(bits & 0x007f_ffff | 0x3f80_0000) - 1.5;
    // log2(1.5 + m), Taylor series around the middle of the octave.
    let t = m * (2.0 / 3.0);
    let series = t * (1.0 - t * (0.5 - t * (1.0 / 3.0 - t * (0.25 - t * (0.2 - t * (1.0 / 6.0 - t / 7.0))))));
    e + 0.584_962_5 + 1.442_695_1 * series
}

/// dB per octave of power.
const DB: f32 = 3.010_3;

#[inline(always)]
fn resonance(hz: f32, centre: f32, width: f32) -> f32 {
    let r = hz / centre;
    let (a, b) = (1.0 - r * r, r * width / centre);
    -DB * quick_log2(a * a + b * b)
}

fn dot(a: &[f32; POINTS], b: &[f32; POINTS], n: usize) -> f32 {
    let mut acc = [0.0f32; 8];
    for (x, y) in a[..n].chunks_exact(8).zip(b[..n].chunks_exact(8)) {
        for i in 0..8 {
            acc[i] += x[i] * y[i];
        }
    }
    acc.iter().sum()
}

impl Fit {
    pub fn new() -> Self {
        let table = (0..N)
            .flat_map(|i| (0..AXES[i].1).map(move |k| (i, exp2(AXES[i].0 + STEP * k as f32))))
            .map(|(i, f)| std::array::from_fn(|b| resonance(b as f32 * BIN, f, width(i, f))))
            .collect();
        // A tube has resonances at 3½, 4½ … spacings, and no end of them.
        let above = (0..160)
            .map(|x| {
                let x = x as f32 / 16.0;
                (3..80).map(|k| k as f32 + 0.5).map(|k| resonance(x, k, 0.05 * k + 0.02)).sum()
            })
            .collect();
        Self {
            table,
            above,
            curves: vec![FLAT; CELLS],
            pairs: [(0, 1), (0, 2), (1, 2)].map(|(a, b): (usize, usize)| vec![0.0; AXES[a].1 * AXES[b].1]),
            surface: vec![f32::MAX; AXES[0].1 * AXES[1].1],
            root: [0.0; POINTS],
            usual: [0.0; POINTS],
            chol: [[0.0; SOURCE]; SOURCE],
            basis: [[0.0; POINTS]; SOURCE],
            mean: [0.0, USUAL[0].0, USUAL[1].0, USUAL[2].0],
            firm: [1e-4, 1.0 / USUAL[0].1, 1.0 / USUAL[1].1, 1.0 / USUAL[2].1],
        }
    }

    /// dB of the resonances above the third for a throat of this scale.
    fn upper(&self, hz: f32, scale: f32) -> f32 {
        let x = (hz / (1000.0 * scale) * 16.0).min(self.above.len() as f32 - 2.0);
        let i = x as usize;
        self.above[i] + (self.above[i + 1] - self.above[i]) * (x - i as f32)
    }

    /// Weigh a spectrum and find the source that explains most of it.
    fn curve(&self, n: usize, y: impl Fn(usize) -> f32) -> Curve {
        let mut c = FLAT;
        for k in 0..n {
            c.y[k] = self.root[k] * y(k);
        }
        for i in 0..SOURCE {
            let mut s = dot(&self.basis[i], &c.y, n);
            for j in 0..i {
                s -= self.chol[i][j] * c.s[j];
            }
            c.s[i] = s / self.chol[i][i];
        }
        c
    }

    /// Product of two spectra once the source is taken out.
    fn product(a: &Curve, b: &Curve, n: usize) -> f32 {
        dot(&a.y, &b.y, n) - a.s.iter().zip(&b.s).map(|(x, y)| x * y).sum::<f32>()
    }

    /// Weights and source shapes for these overtones.
    fn prepare(&mut self, p: &Points) {
        for k in 0..POINTS {
            self.root[k] = if k < p.n { (p.weight[k].max(0.0)).sqrt() / SIGMA } else { 0.0 };
            let x = if k < p.n { log2(p.hz[k]) - 9.965_784 } else { 0.0 };
            self.basis[0][k] = self.root[k];
            self.basis[1][k] = self.root[k] * x;
            self.basis[2][k] = self.root[k] * x * x;
            self.basis[3][k] = self.root[k] * first(k);
        }
        for i in 0..SOURCE {
            for j in 0..=i {
                let mut v = dot(&self.basis[i], &self.basis[j], POINTS);
                if i == j {
                    v += self.firm[i];
                }
                for m in 0..j {
                    v -= self.chol[i][m] * self.chol[j][m];
                }
                self.chol[i][j] = if i == j { v.max(1e-6).sqrt() } else { v / self.chol[j][j] };
            }
        }
    }

    /// The likeliest mouths for these overtones, best first; returns how many.
    /// `size` is that of the throat as far as is known.
    pub fn search(&mut self, p: &Points, prior: &Prior, size: f32, out: &mut [Cand; BEST]) -> usize {
        self.prepare(p);
        let n = p.n.div_ceil(8) * 8;
        let scale = Prior::scale(size);
        let mut rest = [0.0; POINTS];
        for k in 0..p.n {
            let x = log2(p.hz[k]) - 9.965_784;
            let expected = self.mean[1] * x + self.mean[2] * x * x + self.mean[3] * first(k);
            self.usual[k] = self.upper(p.hz[k], scale) + expected;
            rest[k] = p.db[k] - self.usual[k];
        }
        let heard = self.curve(n, |k| rest[k]);

        let mut at = [(0usize, 0.0f32); POINTS];
        for k in 0..p.n {
            let x = p.hz[k].clamp(0.0, TOP) / BIN;
            at[k] = (x as usize, x.fract());
        }
        for c in 0..CELLS {
            let row = &self.table[c];
            self.curves[c] = self.curve(n, |k| {
                let (i, t) = at[k];
                row[i] + (row[i + 1] - row[i]) * t
            });
        }
        self.compare(&heard, n);
        let found = self.minima(prior, size, out);
        for c in &mut out[..found] {
            self.refine(p, n, &rest, prior, size, c);
        }
        let mut found = found;
        for z in 0..CLOSED {
            let mut hole = [0.0; POINTS];
            for k in 0..p.n {
                hole[k] = murmur(p.hz[k], MURMUR[z].1, scale);
            }
            let left: [f32; POINTS] = std::array::from_fn(|k| rest[k] - hole[k]);
            let extra = self.curve(n, |k| hole[k]);
            if let Some(mut c) = self.hum(&extra, n, size, z) {
                self.refine(p, n, &left, prior, size, &mut c);
                out[found] = c;
                found += 1;
            }
        }
        let set = &mut out[..found];
        set.sort_unstable_by(|a, b| a.cost.total_cmp(&b.cost));
        found
    }

    /// The best closed mouth of one kind on the grid; `extra` is what the
    /// nose adds.
    fn hum(&self, extra: &Curve, n: usize, size: f32, z: usize) -> Option<Cand> {
        // The grid knows the errors of an open mouth; these come on top.
        let more = |i: usize| 2.0 * Self::product(&self.curves[i], extra, n);
        let up = log2(Prior::scale(size));
        let at = |i: usize, k: usize| AXES[i].0 + STEP * k as f32;
        let firm = |i: usize, k: usize| MURMUR_FIRM[i] * (at(i, k) - log2(MURMUR[z].0[i]) - up).powi(2);
        let third: [f32; AXES[2].1] = std::array::from_fn(|k| more(FIRST[2] + k) + firm(2, k));
        let mut best: Option<(f32, [usize; N])> = None;
        for i in 0..AXES[0].1 {
            let a = more(FIRST[0] + i) + firm(0, i);
            if firm(0, i) > 6.0 {
                continue;
            }
            for j in (0..AXES[1].1).filter(|j| firm(1, *j) < 9.0) {
                let b = a + more(FIRST[1] + j) + firm(1, j) + self.pairs[0][i * AXES[1].1 + j];
                for k in (0..AXES[2].1).filter(|k| at(2, *k) - at(1, j) >= APART[1]) {
                    let e = b + third[k] + self.pairs[1][i * AXES[2].1 + k] + self.pairs[2][j * AXES[2].1 + k];
                    if best.is_none_or(|b| e < b.0) {
                        best = Some((e, [i, j, k]));
                    }
                }
            }
        }
        best.map(|(cost, k)| Cand { f: std::array::from_fn(|i| at(i, k[i])), cost, nose: z as u8 + 1, ..Cand::default() })
    }

    /// Error of all pairs of formants; that of single ones goes to `heard`
    /// terms on the way.
    fn compare(&mut self, heard: &Curve, n: usize) {
        let part = |i: usize| FIRST[i]..FIRST[i] + AXES[i].1;
        for (t, (a, b)) in [(0, 1), (0, 2), (1, 2)].into_iter().enumerate() {
            let mut it = self.pairs[t].iter_mut();
            for i in part(a) {
                for j in part(b) {
                    if let Some(o) = it.next() {
                        *o = 2.0 * Self::product(&self.curves[i], &self.curves[j], n);
                    }
                }
            }
        }
        // Each formant alone, added to one of the pairs it is in.
        let alone = |i: usize| Self::product(&self.curves[i], &self.curves[i], n) - 2.0 * Self::product(&self.curves[i], heard, n);
        let all = Self::product(heard, heard, n);
        let third: [f32; AXES[2].1] = std::array::from_fn(|k| alone(FIRST[2] + k));
        for i in 0..AXES[0].1 {
            let first = alone(FIRST[0] + i) + all;
            for j in 0..AXES[1].1 {
                self.pairs[0][i * AXES[1].1 + j] += first;
            }
            for k in 0..AXES[2].1 {
                self.pairs[1][i * AXES[2].1 + k] += third[k];
            }
        }
        for j in 0..AXES[1].1 {
            let second = alone(FIRST[1] + j);
            for i in 0..AXES[0].1 {
                self.pairs[0][i * AXES[1].1 + j] += second;
            }
        }
    }

    /// Valleys of the error over the first two formants, each with its best
    /// third one.
    fn minima(&mut self, prior: &Prior, size: f32, out: &mut [Cand; BEST]) -> usize {
        const J: usize = AXES[1].1;
        const K: usize = AXES[2].1;
        let mut third = [0u8; AXES[0].1 * J];
        for i in 0..AXES[0].1 {
            let a = AXES[0].0 + STEP * i as f32;
            for j in 0..J {
                let b = AXES[1].0 + STEP * j as f32;
                let cell = i * J + j;
                self.surface[cell] = f32::MAX;
                if b - a < APART[0] {
                    continue;
                }
                let (cost, middle, firm) = prior.pair(a, b, size);
                let p13 = &self.pairs[1][i * K..(i + 1) * K];
                let p23 = &self.pairs[2][j * K..(j + 1) * K];
                let mut best = (f32::MAX, 0);
                for k in 0..K {
                    let c = AXES[2].0 + STEP * k as f32;
                    if c - b < APART[1] {
                        continue;
                    }
                    let e = p13[k] + p23[k] + stray(firm, c - middle);
                    if e < best.0 {
                        best = (e, k);
                    }
                }
                if best.0 < f32::MAX {
                    self.surface[cell] = best.0 + self.pairs[0][cell] + cost;
                    third[cell] = best.1 as u8;
                }
            }
        }
        let mut found = 0;
        for i in 0..AXES[0].1 {
            for j in 0..J {
                let e = self.surface[i * J + j];
                if e == f32::MAX || !self.lowest_around(i, j, e) {
                    continue;
                }
                let k = third[i * J + j] as usize;
                let c = Cand {
                    f: [AXES[0].0 + STEP * i as f32, AXES[1].0 + STEP * j as f32, AXES[2].0 + STEP * k as f32],
                    cost: e,
                    tilt: 0.0,
                    gain: 0.0,
                    nose: 0,
                };
                if found < BEST - CLOSED {
                    out[found] = c;
                    found += 1;
                } else if let Some(worst) = out[..BEST - CLOSED].iter_mut().max_by(|a, b| a.cost.total_cmp(&b.cost))
                    && worst.cost > e
                {
                    *worst = c;
                }
            }
        }
        found
    }

    fn lowest_around(&self, i: usize, j: usize, e: f32) -> bool {
        let (ni, nj) = (AXES[0].1, AXES[1].1);
        for a in i.saturating_sub(1)..(i + 2).min(ni) {
            for b in j.saturating_sub(1)..(j + 2).min(nj) {
                let o = self.surface[a * nj + b];
                // Of equal neighbours the first one wins.
                if o < e || (o == e && (a, b) < (i, j)) {
                    return false;
                }
            }
        }
        true
    }

    /// Move a candidate from the grid to the bottom of its valley.
    fn refine(&self, p: &Points, n: usize, rest: &[f32; POINTS], prior: &Prior, size: f32, c: &mut Cand) {
        const NUDGE: f32 = 0.02;
        let shape = |i: usize, f: f32| -> [f32; POINTS] {
            let hz = exp2(f);
            let w = width(i, hz);
            let mut y = [0.0; POINTS];
            for k in 0..n {
                y[k] = resonance(p.hz[k].max(1.0), hz, w);
            }
            y
        };
        let start = c.f;
        for round in 0..3 {
            let now: [[f32; POINTS]; N] = std::array::from_fn(|i| shape(i, c.f[i]));
            let error = self.curve(n, |k| rest[k] - now[0][k] - now[1][k] - now[2][k]);
            let bad = badness(prior, c.f, size, c.nose);
            c.cost = Self::product(&error, &error, n) + bad;
            if round == 2 {
                let power = |k: usize| exp2((now[0][k] + now[1][k] + now[2][k] + self.usual[k]) / DB);
                c.gain = DB * log2((0..p.n).map(power).sum::<f32>());
                c.tilt = self.mean[1] + self.slope(&error.y);
                break;
            }
            let slope: [Curve; N] = std::array::from_fn(|i| {
                let (up, down) = (shape(i, c.f[i] + NUDGE), shape(i, c.f[i] - NUDGE));
                self.curve(n, |k| (up[k] - down[k]) / (2.0 * NUDGE))
            });
            let mut a = [[0.0f32; N]; N];
            let mut b = [0.0f32; N];
            for i in 0..N {
                for j in 0..N {
                    a[i][j] = Self::product(&slope[i], &slope[j], n);
                }
                let mut moved = c.f;
                moved[i] += NUDGE;
                let up = badness(prior, moved, size, c.nose);
                moved[i] -= 2.0 * NUDGE;
                let down = badness(prior, moved, size, c.nose);
                b[i] = Self::product(&slope[i], &error, n) - 0.5 * (up - down) / (2.0 * NUDGE);
                let bend = 0.5 * (up + down - 2.0 * bad) / (NUDGE * NUDGE);
                a[i][i] += bend.max(0.0) + 20.0;
            }
            let step = solve(a, b);
            for i in 0..N {
                let to = c.f[i] + step[i].clamp(-0.6 * STEP, 0.6 * STEP);
                c.f[i] = to.clamp(start[i] - STEP, start[i] + STEP);
            }
        }
    }

    /// Slope in dB per octave of what the formants left over. The search has
    /// firm opinions about the source, which this must not have.
    fn slope(&self, y: &[f32; POINTS]) -> f32 {
        let [one, x, ..] = &self.basis;
        let of = |a, b| dot(a, b, POINTS);
        let (n, mx, my) = (of(one, one).max(1e-3), of(one, x), of(one, y));
        (of(x, y) - mx * my / n) / (of(x, x) - mx * mx / n).max(0.1)
    }
}

/// Three equations by elimination; the matrix is symmetric and positive.
fn solve(mut a: [[f32; N]; N], mut b: [f32; N]) -> [f32; N] {
    for i in 0..N {
        let d = 1.0 / a[i][i].max(1e-6);
        for r in i + 1..N {
            let k = a[r][i] * d;
            for c in i..N {
                a[r][c] -= k * a[i][c];
            }
            b[r] -= k * b[i];
        }
    }
    for i in (0..N).rev() {
        for c in i + 1..N {
            b[i] -= a[i][c] * b[c];
        }
        b[i] /= a[i][i].max(1e-6);
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_log2_is_close() {
        for i in 1..5000 {
            let x = i as f32 * 0.037;
            assert!((quick_log2(x) - x.log2()).abs() < 3e-4, "{x}: {} {}", quick_log2(x), x.log2());
        }
    }

    /// Overtones made by the model itself lead back to its formants.
    #[test]
    fn finds_what_the_model_made() {
        let mut fit = Fit::new();
        let prior = Prior::new();
        for (f0, want) in [(110.0, [500.0, 1500.0, 2500.0]), (220.0, [310.0, 2300.0, 3000.0]), (330.0, [700.0, 1150.0, 2450.0])] {
            let mut p = Points::new();
            let mut k = 1.0;
            while k * f0 < 4400.0 && p.n < POINTS {
                let hz = k * f0;
                let x = log2(hz / 1000.0);
                let peaks: f32 = (0..N).map(|i| resonance(hz, want[i], width(i, want[i]))).sum();
                p.hz[p.n] = hz;
                p.db[p.n] = peaks + fit.upper(hz, 1.0) - 30.0 + USUAL[0].0 * x + USUAL[1].0 * x * x;
                p.weight[p.n] = 1.0;
                p.n += 1;
                k += 1.0;
            }
            let mut out = [Cand::default(); BEST];
            let n = fit.search(&p, &prior, -0.5, &mut out);
            assert!(n > 0);
            for i in 0..N {
                let hz = exp2(out[0].f[i]);
                assert!((hz / want[i] - 1.0).abs() < 0.07, "{f0} Hz: {:?}", out[0]);
            }
        }
    }
}
