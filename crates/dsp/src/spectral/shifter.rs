//! Moving partials: a phase-locked phase vocoder in the style of Laroche &
//! Dolson. Every spectral peak is moved, with the region around it, straight
//! to its new frequency. The time grid stays put, so modulating the shift is
//! smooth and attacks stay where they are; phases are lined up at attacks so
//! they stay sharp too.

use super::stft::{Shape, Spectrum};
use super::tools::{Envelope, Peaks, Region, sample_at};
use crate::math::sin2pi;

/// How spectral envelope and pitch relate after a shift.
#[derive(Clone, Copy)]
pub(crate) struct Formants {
    /// Frequency ratio applied to the envelope.
    pub ratio: f32,
}

pub(crate) struct Shifter {
    n: usize,
    hop: usize,
    prev: Spectrum,
    out: Spectrum,
    power: Vec<f32>,
    before: Vec<f32>,
    /// Phase offset in cycles per input bin, from the last frame.
    turn: Vec<f32>,
    peaks: Peaks,
    envelope: Envelope,
    mag: Vec<f32>,
    env: Vec<f32>,
    /// Level lost when the exact shift is `i/16` bins off the whole-bin one.
    makeup: [f32; 9],
}

impl Shifter {
    pub fn new(shape: Shape, sr: f32) -> Self {
        let Shape { n, hop, .. } = shape;
        let bins = n / 2 + 1;
        Self {
            n,
            hop,
            prev: Spectrum::new(bins),
            out: Spectrum::new(bins),
            power: vec![0.0; bins],
            before: vec![0.0; bins],
            turn: vec![0.0; bins],
            peaks: Peaks::new(bins),
            envelope: Envelope::new(bins, sr / n as f32),
            mag: vec![0.0; bins],
            env: vec![0.0; bins],
            makeup: makeup(shape),
        }
    }

    pub fn reset(&mut self) {
        self.prev.clear();
        self.before.fill(0.0);
        self.turn.fill(0.0);
    }

    /// Move every partial from `f` to `map(f)` (both in bins). `attack` is
    /// how many samples after the phase origin an attack sits.
    pub fn run(
        &mut self,
        s: &mut Spectrum,
        map: impl Fn(f32) -> f32,
        formants: Option<Formants>,
        attack: Option<f32>,
    ) {
        s.power(&mut self.power);
        self.peaks.find(&self.power);
        if formants.is_some() {
            for (m, p) in self.mag.iter_mut().zip(&self.power) {
                *m = p.sqrt();
            }
            self.envelope.run(&self.mag, &mut self.env);
        }
        self.out.clear();
        for i in 0..self.peaks.len() {
            let r = self.peaks.region(i);
            self.move_region(s, r, &map, formants, attack);
        }
        if self.peaks.len() == 0 {
            self.turn.fill(0.0);
        }
        self.prev.copy_from(s);
        std::mem::swap(&mut self.before, &mut self.power);
        std::mem::swap(s, &mut self.out);
    }

    fn move_region(
        &mut self,
        s: &Spectrum,
        Region { from, peak: p, to }: Region,
        map: &impl Fn(f32) -> f32,
        formants: Option<Formants>,
        attack: Option<f32>,
    ) {
        let f = self.frequency(s, p);
        let target = map(f);
        let delta = target - f;
        let whole = delta.round();
        let mut turn = self.turn[p] + delta * self.hop as f32 / self.n as f32;
        turn -= turn.round();
        if delta.abs() < 1e-3 {
            // Nothing to move: relax to the untouched signal.
            turn *= 0.8;
        }
        let near = self.before[p.saturating_sub(1)..(p + 2).min(self.before.len())]
            .iter()
            .fold(0.0f32, |m, x| m.max(*x));
        if let Some(at) = attack
            && self.power[p] > 1.6 * near
        {
            // Make the shifted parts agree at the instant of the attack.
            turn = -whole * at / self.n as f32;
            turn -= turn.round();
        }
        self.turn[from..to].fill(turn);
        let gain = self.makeup[(((delta - whole).abs() * 16.0).round() as usize).min(8)];
        let (c, d) = (sin2pi(turn + 0.25) * gain, sin2pi(turn) * gain);
        let whole = whole as i64;
        let bins = s.bins() as i64;
        let a = (from as i64).max(-whole).min(to as i64);
        let b = (to as i64).min(bins - whole).max(a);
        let (a, b) = (a as usize, b as usize);
        if a == b {
            return;
        }
        let dst = (a as i64 + whole) as usize;
        for ch in 0..2 {
            let (xr, xi) = (&s.re[ch][a..b], &s.im[ch][a..b]);
            let yr = &mut self.out.re[ch][dst..dst + b - a];
            let yi = &mut self.out.im[ch][dst..dst + b - a];
            match formants {
                None => {
                    for k in 0..xr.len() {
                        yr[k] += xr[k] * c - xi[k] * d;
                        yi[k] += xr[k] * d + xi[k] * c;
                    }
                }
                Some(form) => {
                    for k in 0..xr.len() {
                        let want = sample_at(&self.env, (dst + k) as f32 / form.ratio);
                        let g = (want / (self.env[a + k] + 1e-9)).min(30.0);
                        yr[k] += (xr[k] * c - xi[k] * d) * g;
                        yi[k] += (xr[k] * d + xi[k] * c) * g;
                    }
                }
            }
        }
    }

    /// Exact frequency of the partial at a peak, in bins, from the phase
    /// advance since the last frame (both channels together).
    fn frequency(&self, s: &Spectrum, p: usize) -> f32 {
        let (mut re, mut im) = (0.0, 0.0);
        for ch in 0..2 {
            let (a, b) = (s.re[ch][p], s.im[ch][p]);
            let (c, d) = (self.prev.re[ch][p], self.prev.im[ch][p]);
            re += a * c + b * d;
            im += b * c - a * d;
        }
        if re == 0.0 && im == 0.0 {
            return p as f32;
        }
        let per_hop = self.hop as f32 / self.n as f32;
        let expected = (p * self.hop % self.n) as f32 / self.n as f32;
        let off = im.atan2(re) / std::f32::consts::TAU - expected;
        // A main lobe is four bins wide, so more than two is not this peak.
        p as f32 + ((off - off.round()) / per_hop).clamp(-2.0, 2.0)
    }
}

/// Moving by a whole number of bins leaves up to half a bin that only the
/// frame-to-frame phase follows, so overlapping frames disagree a little at
/// their edges. This is the level that costs, inverted.
fn makeup(shape: Shape) -> [f32; 9] {
    let (front, back) = shape.windows();
    let origin = (shape.n - shape.span / 2) as f64;
    std::array::from_fn(|k| {
        let off = k as f64 / 16.0;
        let (mut all, mut kept) = (0.0, 0.0);
        for (i, (a, b)) in front.iter().zip(&back).enumerate() {
            let p = (a * b) as f64;
            all += p;
            kept += p * (std::f64::consts::TAU * off * (i as f64 - origin) / shape.n as f64).cos();
        }
        (all / kept) as f32
    })
}
