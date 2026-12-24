//! Channel vocoder.
//!
//! The voice is split into 16–40 ERB-spaced bands; the level of each drives
//! the same band of the carrier. Details that make words come through:
//! ripple-free envelopes from a quadrature pair per band, optional
//! flattening of the carrier so dull pads still speak, and noise that takes
//! over while the voice is hissing.

use crate::kernel::{Config, Kernel, MakeCtx, Rng};
use crate::math::{db_to_gain, exp2};
use crate::osc::util::hiss_gain;
use crate::pitch::util::{audio, ctl};
use crate::spectral::tools::log2_rough;

const MAX: usize = 40;
/// Samples between envelope-to-gain updates (ramped in between).
const TICK: usize = 8;

type Bands = [f32; MAX];

/// Two cascaded state-variable band-passes per band, unity at the centre.
#[derive(Clone)]
struct Bank {
    a1: Bands,
    a2: Bands,
    a3: Bands,
    k: Bands,
    z: [[Bands; 2]; 2],
    /// Band-pass output and the same 90° away.
    out: Bands,
    quad: Bands,
}

impl Bank {
    fn new(centres: &[f32], widths: &[f32], sr: f32) -> Self {
        let mut b = Self {
            a1: [0.0; MAX],
            a2: [0.0; MAX],
            a3: [0.0; MAX],
            k: [0.0; MAX],
            z: [[[0.0; MAX]; 2]; 2],
            out: [0.0; MAX],
            quad: [0.0; MAX],
        };
        for (i, (f, w)) in centres.iter().zip(widths).enumerate() {
            let g = (std::f32::consts::PI * f / sr).tan();
            let k = w / f;
            b.k[i] = k;
            b.a1[i] = 1.0 / (1.0 + g * (g + k));
            b.a2[i] = g * b.a1[i];
            b.a3[i] = g * b.a2[i];
        }
        b
    }

    #[inline]
    fn run(&mut self, x: f32) {
        self.out = [x; MAX];
        for [z1, z2] in &mut self.z {
            for b in 0..MAX {
                let v3 = self.out[b] - z2[b];
                let v1 = self.a1[b] * z1[b] + self.a2[b] * v3;
                let v2 = z2[b] + self.a2[b] * z1[b] + self.a3[b] * v3;
                z1[b] = 2.0 * v1 - z1[b];
                z2[b] = 2.0 * v2 - z2[b];
                self.out[b] = self.k[b] * v1;
                self.quad[b] = self.k[b] * v2;
            }
        }
    }

    fn reset(&mut self) {
        self.z = [[[0.0; MAX]; 2]; 2];
    }
}

pub(super) struct Vocoder {
    bands: usize,
    voice: Bank,
    left: Bank,
    right: Bank,
    centres: Vec<f32>,
    /// Slowest useful smoothing per band: one period of its bandwidth.
    settle: Bands,
    /// +1/−1 so neighbouring bands add instead of cancelling, 0 if unused.
    sign: Bands,
    /// Smoothed level of every voice band and carrier band.
    level: Bands,
    carrier: Bands,
    gain: Bands,
    step: Bands,
    tick: usize,
    rise: Bands,
    fall: Bands,
    timing: [f32; 2],
    hiss: f32,
    /// Overall carrier level, for scaling noise and sibilance.
    loud: f32,
    split: [usize; 2],
    air: [f32; 2],
    air_coef: f32,
    seed: u64,
    rng: Rng,
    sr: f32,
}

/// ERB-rate scale and back: how the ear spaces frequencies.
fn erb(hz: f32) -> f32 {
    21.4 * (1.0 + 0.004_37 * hz).log10()
}
fn erb_hz(e: f32) -> f32 {
    (10f32.powf(e / 21.4) - 1.0) / 0.004_37
}

const LOWEST: f32 = 90.0;

impl Vocoder {
    pub fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let sr = c.sample_rate;
        let bands = match cfg.mode {
            0 => 28,
            n => n.clamp(16, MAX as u32) as usize,
        };
        let (lo, hi) = (erb(LOWEST), erb(12_500.0f32.min(0.42 * sr)));
        let pitch = (hi - lo) / (bands - 1) as f32;
        let centres: Vec<f32> = (0..bands).map(|b| erb_hz(lo + pitch * b as f32)).collect();
        // Cascading two sections narrows them by 0.64; this makes neighbours
        // cross near −3 dB.
        let widths: Vec<f32> = (0..bands)
            .map(|b| {
                (erb_hz(lo + pitch * (b as f32 + 0.5)) - erb_hz(lo + pitch * (b as f32 - 0.5)))
                    * 1.55
            })
            .collect();
        let mut settle = [1.0; MAX];
        for (s, w) in settle.iter_mut().zip(&widths) {
            *s = 0.35 / w;
        }
        let bank = Bank::new(&centres, &widths, sr);
        let first_above = |hz: f32| centres.iter().position(|f| *f > hz).unwrap_or(bands - 1);
        let seed = c.seed ^ (c.lane as u64) << 9;
        Self {
            bands,
            voice: bank.clone(),
            left: bank.clone(),
            right: bank,
            split: [first_above(1200.0), first_above(3500.0)],
            settle,
            sign: std::array::from_fn(|b| match b {
                b if b >= bands => 0.0,
                b if b % 2 == 0 => 1.0,
                _ => -1.0,
            }),
            centres,
            level: [0.0; MAX],
            carrier: [0.0; MAX],
            gain: [0.0; MAX],
            step: [0.0; MAX],
            tick: 0,
            rise: [0.0; MAX],
            fall: [0.0; MAX],
            timing: [-1.0; 2],
            hiss: 0.0,
            loud: 0.0,
            air: [0.0; 2],
            air_coef: 1.0 - (-std::f32::consts::TAU * 5000.0 / sr).exp(),
            seed,
            rng: Rng::new(seed),
            sr,
        }
    }

    fn set_timing(&mut self, attack: f32, release: f32) {
        if self.timing == [attack, release] {
            return;
        }
        self.timing = [attack, release];
        for b in 0..MAX {
            let k = |s: f32| 1.0 - (-1.0 / (s.max(self.settle[b]) * self.sr)).exp();
            self.rise[b] = k(attack);
            self.fall[b] = k(release);
        }
    }

    /// Turn band levels into carrier gains; runs every `TICK` samples.
    fn update(&mut self, formant: f32, tilt: f32, flatten: f32) {
        let n = self.bands;
        let square = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        let low = square(&self.level[..self.split[0]]);
        let high = square(&self.level[self.split[1]..n]);
        // An "s" has next to nothing below 1.2 kHz; vowels have the opposite.
        let hiss = ((high / (high + 0.5 * low + 1e-9)) * 2.0 - 0.7).clamp(0.0, 1.0);
        self.hiss += (hiss - self.hiss) * 0.08;
        self.loud = square(&self.carrier[..n]).sqrt();
        let average = self.loud / (n as f32).sqrt();
        let (lo, hi) = (erb(LOWEST), erb(self.centres[n - 1]));
        let ratio = exp2(-formant / 12.0);
        let scale = (n - 1) as f32 / (hi - lo);
        for b in 0..n {
            let f = self.centres[b];
            let level = if formant == 0.0 {
                self.level[b]
            } else {
                let at = (erb(f * ratio) - lo) * scale;
                let i = at.floor();
                let get = |i: f32| {
                    if i >= 0.0 && i < n as f32 {
                        self.level[i as usize]
                    } else {
                        0.0
                    }
                };
                get(i) + (get(i + 1.0) - get(i)) * (at - i)
            };
            let mut g = level * OUTPUT;
            if tilt != 0.0 {
                g *= db_to_gain(tilt * log2_rough(f / 1000.0));
            }
            if flatten > 0.0 {
                // Pull the carrier band towards the average level; limited,
                // or silence would be amplified.
                let r = (average + 1e-5) / (self.carrier[b] + 0.03 * average + 1e-5);
                g *= exp2(flatten * log2_rough(r));
            }
            self.step[b] = (g * self.sign[b] - self.gain[b]) / TICK as f32;
        }
    }
}

/// Makes a normal voice on a normal carrier come out about as loud as the
/// voice went in.
const OUTPUT: f32 = 14.0;

/// Port order of `vocoder`.
mod at {
    pub const VOICE: usize = 0;
    pub const LEFT: usize = 1;
    pub const RIGHT: usize = 2;
    pub const FORMANT: usize = 3;
    pub const ATTACK: usize = 4;
    pub const RELEASE: usize = 5;
    pub const TILT: usize = 6;
    pub const FLATTEN: usize = 7;
    pub const NOISE: usize = 8;
    pub const SIBILANCE: usize = 9;
    pub const HOLD: usize = 10;
}

impl Kernel for Vocoder {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        self.set_timing(
            ctl(i[at::ATTACK][0], 0.1, 2000.0, 2.0) * 1e-3,
            ctl(i[at::RELEASE][0], 1.0, 10_000.0, 30.0) * 1e-3,
        );
        let follow = 1.0 - (-1.0 / (0.02 * self.sr)).exp();
        let white = 1.5 * hiss_gain(self.sr);
        for s in 0..o[0].len() {
            let voice = audio(i[at::VOICE][s]);
            let noise = self.rng.bipolar()
                * self.hiss
                * ctl(i[at::NOISE][s], 0.0, 2.0, 0.0)
                * self.loud
                * white;
            self.voice.run(voice);
            self.left.run(audio(i[at::LEFT][s]) + noise);
            self.right.run(audio(i[at::RIGHT][s]) + noise);
            let hold = i[at::HOLD][s] > 0.5;
            for b in 0..MAX {
                let (x, y) = (self.voice.out[b], self.voice.quad[b]);
                let now = (x * x + y * y).sqrt();
                let k = if now > self.level[b] {
                    self.rise[b]
                } else {
                    self.fall[b]
                };
                let k = if hold { 0.0 } else { k };
                self.level[b] += (now - self.level[b]) * k;
                let (l, r) = (self.left.out[b], self.right.out[b]);
                let (m, n) = (self.left.quad[b], self.right.quad[b]);
                let c = (0.5 * (l * l + r * r + m * m + n * n) + 1e-20).sqrt();
                self.carrier[b] += (c - self.carrier[b]) * follow;
            }
            if self.tick == 0 {
                self.tick = TICK;
                self.update(
                    ctl(i[at::FORMANT][s], -24.0, 24.0, 0.0),
                    ctl(i[at::TILT][s], -12.0, 12.0, 0.0),
                    ctl(i[at::FLATTEN][s], 0.0, 1.0, 0.0),
                );
            }
            self.tick -= 1;
            let mut parts = [[0.0f32; MAX]; 2];
            for b in 0..MAX {
                self.gain[b] += self.step[b];
                parts[0][b] = self.left.out[b] * self.gain[b];
                parts[1][b] = self.right.out[b] * self.gain[b];
            }
            // The voice's own top end, only while it hisses and only if there
            // is a carrier to speak for.
            for a in 0..2 {
                let x = if a == 0 { voice } else { voice - self.air[0] };
                self.air[a] += (x - self.air[a]) * self.air_coef;
            }
            let top = voice - self.air[0] - self.air[1];
            let present = (self.loud * 20.0).min(1.0);
            let direct = top * self.hiss * present * ctl(i[at::SIBILANCE][s], 0.0, 2.0, 0.0);
            o[0][s] = parts[0].iter().sum::<f32>() + direct;
            o[1][s] = parts[1].iter().sum::<f32>() + direct;
        }
    }

    fn reset(&mut self) {
        for b in [&mut self.voice, &mut self.left, &mut self.right] {
            b.reset();
        }
        for v in [
            &mut self.level,
            &mut self.carrier,
            &mut self.gain,
            &mut self.step,
        ] {
            v.fill(0.0);
        }
        self.tick = 0;
        self.hiss = 0.0;
        self.loud = 0.0;
        self.air = [0.0; 2];
        self.rng = Rng::new(self.seed);
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = self.bands.min(out.len());
        out[..n].copy_from_slice(&self.level[..n]);
        n
    }
}
