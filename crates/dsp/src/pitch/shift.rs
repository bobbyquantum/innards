//! Shifters for any material: pitch, octaves, frequency.

use super::util::{audio, ctl};
use crate::kernel::{Config, Kernel, MakeCtx};
use crate::math::{exp2, sin2pi, smooth_coef};
use crate::spectral::{Formants, Onsets, Shape, Shifter, Stft, size_for};

pub(super) struct PitchShift {
    stft: Stft<1>,
    shifter: Shifter,
    onsets: Onsets,
    /// Half the played-back span.
    half: i64,
}

impl PitchShift {
    pub fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let span = size_for(
            c.sample_rate,
            match cfg.mode {
                1 => 1024,
                2 => 4096,
                _ => 2048,
            },
        );
        let shape = Shape::sharp(span, 8);
        Self {
            shifter: Shifter::new(shape, c.sample_rate),
            stft: Stft::new(shape),
            half: span as i64 / 2,
            onsets: Onsets::new(c.sample_rate),
        }
    }
}

impl Kernel for PitchShift {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let half = self.half;
        for s in 0..o[0].len() {
            let x = [audio(i[0][s]), audio(i[1][s])];
            self.onsets.push(0.5 * (x[0] + x[1]));
            let (shifter, onsets) = (&mut self.shifter, &self.onsets);
            let y = self.stft.run([x], |spec| {
                let shift = ctl(i[2][s], -24.0, 24.0, 0.0);
                let keep = ctl(i[3][s], 0.0, 1.0, 0.0);
                let formant = ctl(i[4][s], -12.0, 12.0, 0.0);
                let ratio = exp2(shift / 12.0);
                let formants =
                    (keep * shift.abs() > 0.01 || formant.abs() > 0.01).then(|| Formants {
                        ratio: exp2((shift * (1.0 - keep) + formant) / 12.0),
                    });
                let ahead = half - onsets.age();
                let attack = (ahead > 0 && ahead < half).then_some(ahead as f32);
                shifter.run(&mut spec[0], |f| f * ratio, formants, attack);
            });
            let dry = self.stft.dry();
            let mix = ctl(i[5][s], 0.0, 1.0, 1.0);
            for c in 0..2 {
                o[c][s] = dry[c] + (y[c] - dry[c]) * mix;
            }
        }
    }

    fn reset(&mut self) {
        self.stft.reset();
        self.shifter.reset();
        self.onsets.reset();
    }

    fn latency(&self) -> usize {
        self.stft.latency()
    }
}

/// Subbands of the octaver.
const BANDS: usize = 64;
/// Bandwidth relative to the spacing of the bands.
const WIDTH: f32 = 1.0;
/// Cascaded one-pole stages per band.
const STAGES: usize = 4;

/// Polyphonic octaves without a pitch tracker: split into narrow analytic
/// bands (each holds about one partial), then double or halve the phase of
/// every band. After Thuillier's ERB-band octaver, with one addition: the
/// first and second half of a band's filter tell how far off centre its partial is, so
/// the filters' own phase can be taken out and all bands that share a
/// partial agree.
pub(super) struct Octaver {
    /// Complex one-pole coefficients and input gain.
    pole: [[f32; BANDS]; 2],
    gain: [f32; BANDS],
    /// Filter state: stages, re/im.
    z: [[[f32; BANDS]; 2]; STAGES],
    /// Last unit phasor of the halved bands: −1 oct and −2 oct.
    half: [[[f32; BANDS]; 2]; 2],
    /// Output gain: makes overlapping bands add up to one.
    level: [f32; BANDS],
    /// The same, for bands whose doubled frequency fits below Nyquist.
    up: [f32; BANDS],
    tone: [f32; 2],
    sr: f32,
}

impl Octaver {
    pub fn new(c: &MakeCtx) -> Self {
        let sr = c.sample_rate;
        let mut k = Self {
            pole: [[0.0; BANDS]; 2],
            gain: [0.0; BANDS],
            z: [[[0.0; BANDS]; 2]; STAGES],
            half: [[[0.0; BANDS]; 2]; 2],
            level: [0.0; BANDS],
            up: [0.0; BANDS],
            tone: [0.0; 2],
            sr,
        };
        // ERB-spaced centres from 45 Hz to 5 kHz: above that there is little
        // to transpose and the bands get too wide for single partials.
        let erb = |f: f32| 21.4 * (1.0 + 0.004_37 * f).log10();
        let hz = |e: f32| (10f32.powf(e / 21.4) - 1.0) / 0.004_37;
        let (lo, hi) = (erb(45.0), erb(5000.0f32.min(0.4 * sr)));
        let mut centres = [(0.0f32, 0.0f32); BANDS];
        for b in 0..BANDS {
            let f = hz(lo + (hi - lo) * b as f32 / (BANDS - 1) as f32);
            let next = hz(lo + (hi - lo) * (b + 1) as f32 / (BANDS - 1) as f32);
            let width = (next - f).max(14.0) * WIDTH;
            centres[b] = (f, width);
            let r = (-std::f32::consts::TAU * width / sr).exp();
            let a = std::f32::consts::TAU * f / sr;
            k.pole[0][b] = r * a.cos();
            k.pole[1][b] = r * a.sin();
            k.gain[b] = 1.0 - r;
        }
        for b in 0..BANDS {
            let f = centres[b].0;
            let sum: f32 = centres
                .iter()
                .map(|(g, w)| (1.0 + ((f - g) / w).powi(2)).powi(-4))
                .sum();
            // Real input: half of it is at negative frequencies.
            let sum = 0.5 * sum;
            k.level[b] = 1.0 / sum;
            k.up[b] = if 2.0 * f < 0.45 * sr { 1.0 / sum } else { 0.0 };
        }
        k
    }

    /// Advance the filterbank by one sample.
    #[inline]
    fn split(&mut self, x: f32) {
        let mut re = [x + 1e-18; BANDS];
        let mut im = [0.0f32; BANDS];
        for [zr, zi] in &mut self.z {
            for b in 0..BANDS {
                let (pr, pi, g) = (self.pole[0][b], self.pole[1][b], self.gain[b]);
                let r = re[b] * g + zr[b] * pr - zi[b] * pi;
                let i = im[b] * g + zr[b] * pi + zi[b] * pr;
                (zr[b], zi[b]) = (r, i);
                (re[b], im[b]) = (r, i);
            }
        }
    }
}

/// Unit phasor with half the angle of `(c, s)`, on the side nearest `last`.
#[inline(always)]
fn halve(c: f32, s: f32, last: (f32, f32)) -> (f32, f32) {
    let hc = (0.5 * (1.0 + c)).max(0.0).sqrt();
    let hs = (0.5 * (1.0 - c)).max(0.0).sqrt().copysign(s);
    let side = 1.0f32.copysign(hc * last.0 + hs * last.1);
    (hc * side, hs * side)
}

impl Kernel for Octaver {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        for s in 0..o[0].len() {
            let x = audio(i[0][s]);
            self.split(x);
            let (mut one, mut two, mut up) = (0.0f32, 0.0f32, 0.0f32);
            let [_, [ar, ai], _, [br, bi]] = &self.z;
            let [h1, h2] = &mut self.half;
            let [h1r, h1i] = h1;
            let [h2r, h2i] = h2;
            let mut lanes = [[0.0f32; BANDS]; 3];
            let [l1, l2, lu] = &mut lanes;
            for b in 0..BANDS {
                // Two stages give X·h², four X·h⁴: (X·h²)²·conj(X·h⁴) has
                // the phase of X itself.
                let (sr, si) = (ar[b] * ar[b] - ai[b] * ai[b], 2.0 * ar[b] * ai[b]);
                let (r, m) = (sr * br[b] + si * bi[b], si * br[b] - sr * bi[b]);
                let norm = 1.0 / (r * r + m * m + 1e-36).sqrt();
                let (c, d) = (r * norm, m * norm);
                // |X·h⁴| / |X·h²| = |h|² says how central the partial is;
                // weighting by its square mutes bands caught between two
                // partials, which would only warble.
                let size = br[b] * br[b] + bi[b] * bi[b];
                let central = (size / (ar[b] * ar[b] + ai[b] * ai[b] + 1e-24)).min(1.0);
                let size = size.sqrt() * central;
                let a = halve(c, d, (h1r[b], h1i[b]));
                (h1r[b], h1i[b]) = a;
                let q = halve(a.0, a.1, (h2r[b], h2i[b]));
                (h2r[b], h2i[b]) = q;
                l1[b] = size * a.0 * self.level[b];
                l2[b] = size * q.0 * self.level[b];
                lu[b] = size * (c * c - d * d) * self.up[b];
            }
            for b in 0..BANDS {
                one += l1[b];
                two += l2[b];
                up += lu[b];
            }
            let k = smooth_coef(
                1.0 / (std::f32::consts::TAU * ctl(i[5][s], 200.0, 8000.0, 2000.0)),
                self.sr,
            );
            self.tone[0] += (one - self.tone[0]) * k;
            self.tone[1] += (two - self.tone[1]) * k;
            let level = |p: usize| ctl(i[p][s], 0.0, 2.0, 0.0);
            o[0][s] =
                x * level(1) + self.tone[0] * level(2) + self.tone[1] * level(3) + up * level(4);
            o[1][s] = self.tone[0];
            o[2][s] = self.tone[1];
            o[3][s] = up;
        }
    }

    fn reset(&mut self) {
        self.z = [[[0.0; BANDS]; 2]; STAGES];
        self.half = [[[0.0; BANDS]; 2]; 2];
        self.tone = [0.0; 2];
    }
}

/// All-pass sections per branch of the phase splitter.
const SECTIONS: usize = 6;

/// Bode shifter: a wideband 90° phase splitter and a quadrature oscillator.
pub(super) struct FreqShift {
    coef: [[f32; SECTIONS]; 2],
    /// Two-sample memories of the sections: in and out.
    x: [[[f32; 2]; SECTIONS]; 2],
    y: [[[f32; 2]; SECTIONS]; 2],
    late: f32,
    phase: f32,
    sr: f32,
}

impl FreqShift {
    pub fn new(c: &MakeCtx) -> Self {
        // 90° from ~0.0008 to ~0.4992 of the sample rate (38 Hz at 48 kHz).
        let all = halfband_poles(2 * SECTIONS, 0.0016);
        Self {
            coef: std::array::from_fn(|b| std::array::from_fn(|k| all[2 * k + b])),
            x: Default::default(),
            y: Default::default(),
            late: 0.0,
            phase: 0.0,
            sr: c.sample_rate,
        }
    }

    /// The signal and a copy of it 90° later.
    #[inline]
    fn split(&mut self, input: f32) -> (f32, f32) {
        let mut out = [0.0f32; 2];
        for b in 0..2 {
            let mut v = input;
            for k in 0..SECTIONS {
                let (x, y) = (&mut self.x[b][k], &mut self.y[b][k]);
                let r = self.coef[b][k] * (v + y[1]) - x[1];
                *x = [v, x[0]];
                *y = [if r.abs() < 1e-20 { 0.0 } else { r }, y[0]];
                v = y[0];
            }
            out[b] = v;
        }
        let quadrature = std::mem::replace(&mut self.late, out[1]);
        (out[0], quadrature)
    }
}

impl Kernel for FreqShift {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        for s in 0..o[0].len() {
            let (re, im) = self.split(audio(i[0][s]));
            self.phase += ctl(i[1][s], -20_000.0, 20_000.0, 0.0) / self.sr;
            self.phase -= self.phase.round();
            let (c, d) = (sin2pi(self.phase + 0.25), sin2pi(self.phase));
            o[0][s] = re * c - im * d;
            o[1][s] = re * c + im * d;
        }
    }
    fn reset(&mut self) {
        self.x = Default::default();
        self.y = Default::default();
        self.late = 0.0;
        self.phase = 0.0;
    }
}

/// Coefficients of an elliptic half-band filter built from two all-pass
/// chains (Valenzuela & Constantinides), interleaved between the chains.
/// Used here rotated by 90° as a phase splitter. `transition` is relative to
/// the sample rate of the half-band design.
fn halfband_poles(count: usize, transition: f64) -> Vec<f32> {
    let k = ((1.0 - 2.0 * transition) * std::f64::consts::FRAC_PI_4)
        .tan()
        .powi(2);
    let root = (1.0 - k * k).powf(0.25);
    let e = 0.5 * (1.0 - root) / (1.0 + root);
    let e4 = e.powi(4);
    let q = e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4)));
    let order = (2 * count + 1) as f64;
    (1..=count)
        .map(|c| {
            let a = c as f64 * std::f64::consts::PI / order;
            let (mut num, mut den) = (0.0, 0.5);
            for i in 0..24 {
                let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
                let j = i as f64;
                num += sign * q.powf(j * (j + 1.0)) * ((2.0 * j + 1.0) * a).sin();
                den -= sign * q.powf((j + 1.0).powi(2)) * (2.0 * (j + 1.0) * a).cos();
            }
            let w2 = (num * q.powf(0.25) / den).powi(2);
            let x = ((1.0 - w2 * k) * (1.0 - w2 / k)).sqrt() / (1.0 + w2);
            ((1.0 - x) / (1.0 + x)) as f32
        })
        .collect()
}
