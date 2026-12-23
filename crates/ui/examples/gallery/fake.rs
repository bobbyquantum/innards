//! Made-up signals.

use std::f32::consts::TAU;

/// Repeatable noise, −1..1.
pub struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9) | 1)
    }
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
    pub fn unit(&mut self) -> f32 {
        self.next() * 0.5 + 0.5
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Drums,
    Bass,
    Pad,
    Voice,
}

/// Peaks of `n` columns over `beats` beats.
pub fn columns(kind: Kind, n: usize, beats: f32, seed: u32) -> Vec<[f32; 2]> {
    let mut noise = Noise::new(seed + 7);
    let mut slow = 0.0f32;
    (0..n)
        .map(|i| {
            let beat = i as f32 / n as f32 * beats;
            slow += (noise.next() - slow) * 0.08;
            let hit = |every: f32, offset: f32, decay: f32| {
                let t = (beat - offset).rem_euclid(every);
                (-t * decay).exp() * (t * 60.0).min(1.0)
            };
            let env = match kind {
                Kind::Drums => {
                    let kick = hit(1.0, 0.0, 7.0) * 0.95;
                    let snare = hit(2.0, 1.0, 9.0) * 0.8;
                    let hat = hit(0.25, 0.0, 26.0) * 0.3;
                    let ghost = hit(4.0, 2.75, 14.0) * 0.5;
                    kick.max(snare).max(hat).max(ghost)
                }
                Kind::Bass => {
                    let n = [
                        (0.0, 0.75),
                        (0.75, 0.5),
                        (1.5, 0.4),
                        (2.0, 1.0),
                        (3.25, 0.7),
                    ];
                    let t = beat % 4.0;
                    n.iter()
                        .filter(|(s, l)| t >= *s && t < s + l)
                        .map(|(s, l)| {
                            let x = (t - s) / l;
                            (x * 40.0).min(1.0) * (1.0 - x * 0.45) * ((1.0 - x) * 12.0).min(1.0)
                        })
                        .fold(0.0, f32::max)
                        * 0.72
                }
                Kind::Pad => {
                    let t = beat / 8.0;
                    0.34 + 0.24 * (t * TAU).sin() + 0.1 * (t * 3.1 * TAU).sin()
                }
                Kind::Voice => {
                    let phrase = ((beat * 0.5 * TAU / 2.0).sin() * 1.6).clamp(0.0, 1.0);
                    let word = (beat * TAU * 1.37).sin() * 0.5 + 0.5;
                    phrase * (0.2 + 0.6 * word * word) + 0.02
                }
            };
            let rough = 0.82 + 0.18 * noise.unit();
            let up = env * rough * (1.0 + slow * 0.5);
            let down = env * (0.82 + 0.18 * noise.unit()) * (0.92 - slow * 0.3);
            [-down.min(1.0), up.min(1.0)]
        })
        .collect()
}

/// A tone with a few harmonics, at `cycles` per `n` samples.
pub fn tone(n: usize, cycles: f32, bright: f32, phase: f32) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let t = (i as f32 / n as f32 * cycles + phase) * TAU;
            let mut v = 0.0;
            let mut a = 0.8 * (1.0 - bright);
            for k in 1..14 {
                v += a * (t * k as f32 + 0.5 * k as f32).sin();
                a *= bright;
            }
            (v * 1.4).clamp(-1.0, 1.0)
        })
        .collect()
}

/// Something like a mix's spectrum in dB, 2048 bins to 24 kHz.
pub fn spectrum(seed: u32) -> Vec<f32> {
    let mut noise = Noise::new(seed);
    let mut wander = 0.0f32;
    (0..2048)
        .map(|i| {
            let hz = i as f32 * 24_000.0 / 2048.0;
            let oct = (hz.max(20.0) / 60.0).log2();
            let mut db = -14.0 - 4.2 * oct.max(0.0) - 22.0 * (-oct).max(0.0);
            for (f, gain, q) in [
                (82.0, 9.0, 0.22),
                (330.0, 7.0, 0.1),
                (660.0, 6.0, 0.07),
                (1980.0, 8.0, 0.09),
            ] {
                let d = (hz.max(1.0) / f as f32).log2() / q;
                db += gain * (-d * d).exp();
            }
            wander += (noise.next() * 5.0 - wander) * 0.35;
            db + wander - 30.0 * (hz / 17_000.0).powi(8)
        })
        .collect()
}
