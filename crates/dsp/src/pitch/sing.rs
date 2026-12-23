//! A synthetic singer with known pitch and formants, for tests and
//! benchmarks. Not an instrument: see the `singer` module for that.

use crate::kernel::Rng;
use crate::math::{note_to_hz, sin2pi};

/// Formant frequencies and bandwidths of an open vowel, Hz.
pub const AH: &[(f32, f32)] = &[
    (730.0, 90.0),
    (1090.0, 110.0),
    (2440.0, 170.0),
    (3400.0, 250.0),
];
/// A close front vowel: low first formant, the hard case for octave errors.
pub const EE: &[(f32, f32)] = &[
    (290.0, 60.0),
    (2250.0, 120.0),
    (3000.0, 180.0),
    (3700.0, 250.0),
];

/// Rendered singing and the truth about it.
pub struct Take {
    pub audio: Vec<f32>,
    /// MIDI note per sample; 0 where unvoiced or silent.
    pub note: Vec<f32>,
}

/// What the singer does at a moment.
#[derive(Clone, Copy, PartialEq)]
pub enum Sound {
    /// Sung at this fractional MIDI note.
    Voice(f32),
    /// An "s".
    Hiss,
    Silence,
}

/// Glottal pulses through formant resonators, with a little breath.
pub fn sing(sr: f32, seconds: f32, formants: &[(f32, f32)], score: impl Fn(f32) -> Sound) -> Take {
    let n = (sr * seconds) as usize;
    let mut rng = Rng::new(99);
    let (mut voice, mut hiss) = (0.0f32, 0.0f32);
    let fade = 1.0 / (0.012 * sr);
    let (mut phase, mut last_note, mut noise_z) = (0.0f64, 60.0f32, 0.0f32);
    let mut bank: Vec<Resonator> = formants.iter().map(|f| Resonator::new(*f, sr)).collect();
    let top = (0.45 * sr).min(14_000.0);
    let mut take = Take {
        audio: Vec::with_capacity(n),
        note: Vec::with_capacity(n),
    };
    for i in 0..n {
        let now = score(i as f32 / sr);
        if let Sound::Voice(p) = now {
            last_note = p;
        }
        let toward = |x: f32, on: bool| (x + if on { fade } else { -fade }).clamp(0.0, 1.0);
        voice = toward(voice, matches!(now, Sound::Voice(_)));
        hiss = toward(hiss, now == Sound::Hiss);
        let hz = note_to_hz(last_note);
        phase = (phase + hz as f64 / sr as f64).fract();
        // Band-limited pulse train falling 6 dB per octave, i.e. a glottal
        // flow derivative after lip radiation.
        let mut pulse = 0.0;
        if voice > 0.0 {
            for k in 1..=(top / hz) as usize {
                pulse += sin2pi((phase * k as f64).fract() as f32 + 0.25) / k as f32;
            }
        }
        let white = rng.bipolar();
        let mut x = pulse + 0.01 * white;
        for r in &mut bank {
            x = r.run(x);
        }
        let bright = white - noise_z;
        noise_z = white;
        take.audio.push(0.12 * voice * x + 0.06 * hiss * bright);
        take.note.push(if voice > 0.9 { last_note } else { 0.0 });
    }
    take
}

/// Two-pole resonator with unity gain at DC.
struct Resonator {
    a: f32,
    b: f32,
    c: f32,
    z: [f32; 2],
}

impl Resonator {
    fn new((hz, bw): (f32, f32), sr: f32) -> Self {
        let r = (-std::f32::consts::PI * bw / sr).exp();
        let b = 2.0 * r * (std::f32::consts::TAU * hz / sr).cos();
        let c = -r * r;
        Self {
            a: 1.0 - b - c,
            b,
            c,
            z: [0.0; 2],
        }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.a * x + self.b * self.z[0] + self.c * self.z[1];
        self.z = [y, self.z[0]];
        y
    }
}
