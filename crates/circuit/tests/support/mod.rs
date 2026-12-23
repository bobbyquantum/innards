//! Measuring circuits: run them, then look at levels, spectra and pitch.
#![allow(dead_code)]

pub mod theory;

use innards_circuit::{Circuit, CircuitSim, stock};

pub const SR: f32 = 48_000.0;

/// A circuit under test with its pots set by name.
pub struct Bench {
    pub circuit: Circuit,
    pub sim: CircuitSim,
    pub sr: f32,
    names: Vec<String>,
    audio: usize,
    values: Vec<f32>,
}

impl Bench {
    pub fn new(circuit: Circuit, sr: f32, os: u32) -> Bench {
        let sim = CircuitSim::new(&circuit, sr, os).unwrap();
        let ports = circuit.inputs();
        Bench {
            audio: ports.iter().filter(|p| p.min < 0.0).count(),
            names: ports.iter().map(|p| p.name.clone()).collect(),
            values: ports.iter().map(|p| p.default).collect(),
            circuit,
            sim,
            sr,
        }
    }
    pub fn stock(key: &str, os: u32) -> Bench {
        let s = stock::by_key(key).unwrap_or_else(|| panic!("no circuit `{key}`"));
        Bench::new(s.circuit, SR, os)
    }
    pub fn pots(&self) -> Vec<String> {
        self.names[self.audio..].to_vec()
    }
    pub fn set(&mut self, pot: &str, value: f32) -> &mut Bench {
        let i = self.names.iter().position(|n| n == pot);
        self.values[i.unwrap_or_else(|| panic!("no pot `{pot}`"))] = value;
        self
    }
    pub fn set_all(&mut self, value: f32) -> &mut Bench {
        self.values[self.audio..].fill(value);
        self
    }
    /// Position of a pot.
    pub fn at(&self, pot: &str) -> f32 {
        self.names.iter().position(|n| n == pot).map_or(0.0, |i| self.values[i])
    }
    /// Run with one signal per audio input; missing ones are silent.
    pub fn run(&mut self, audio: &[&[f32]], frames: usize) -> Vec<Vec<f32>> {
        let held: Vec<Vec<f32>> = self
            .values
            .iter()
            .enumerate()
            .map(|(i, v)| match audio.get(i) {
                Some(a) if i < self.audio => a.to_vec(),
                _ => vec![*v; frames],
            })
            .collect();
        let refs: Vec<&[f32]> = held.iter().map(|v| v.as_slice()).collect();
        self.run_ports(&refs, frames)
    }
    /// Run with every port given; block sizes vary on purpose.
    pub fn run_ports(&mut self, ports: &[&[f32]], frames: usize) -> Vec<Vec<f32>> {
        let mut outs = vec![vec![f32::NAN; frames]; self.circuit.outputs().len()];
        let sizes = [64, 1, 17, 64, 32, 3];
        let (mut at, mut i) = (0, 0);
        while at < frames {
            let n = sizes[i % sizes.len()].min(frames - at);
            i += 1;
            let ins: Vec<&[f32]> = ports.iter().map(|p| &p[at..at + n]).collect();
            let mut o: Vec<&mut [f32]> = outs.iter_mut().map(|v| &mut v[at..at + n]).collect();
            self.sim.process(&ins, &mut o);
            at += n;
        }
        outs
    }
    /// First output for a mono input, after `skip` seconds of settling.
    pub fn tone(&mut self, hz: f32, amp: f32, skip: f32, seconds: f32) -> Vec<f32> {
        let n = ((skip + seconds) * self.sr) as usize;
        let x = sine(hz, amp, self.sr, n);
        let y = self.run(&[&x], n).swap_remove(0);
        y[(skip * self.sr) as usize..].to_vec()
    }
    /// Small-signal gain in dB of output `out` at each frequency, from
    /// separate steady tones.
    pub fn response(&mut self, out: usize, amp: f32, freqs: &[f32]) -> Vec<f32> {
        freqs
            .iter()
            .map(|&hz| {
                self.sim.reset();
                let settle = (0.15 * self.sr) as usize;
                // A whole number of periods makes the measurement leak-free.
                let periods = (0.1 * hz).ceil().max(3.0);
                let len = (periods * self.sr / hz).round() as usize;
                let hz = periods * self.sr / len as f32;
                let x = sine(hz, amp, self.sr, settle + len);
                let y = self.run(&[&x], settle + len);
                db(level_at(&y[out][settle..], hz, self.sr) / amp)
            })
            .collect()
    }
}

pub fn sine(hz: f32, amp: f32, sr: f32, n: usize) -> Vec<f32> {
    let w = std::f64::consts::TAU * hz as f64 / sr as f64;
    (0..n).map(|i| (amp as f64 * (w * i as f64).sin()) as f32).collect()
}

pub fn db(x: f32) -> f32 {
    20.0 * x.max(1e-12).log10()
}

pub fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

pub fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt() as f32
}

/// Amplitude of the component at `hz` (Hann-windowed correlation).
pub fn level_at(x: &[f32], hz: f32, sr: f32) -> f32 {
    let w = std::f64::consts::TAU * hz as f64 / sr as f64;
    let n = x.len() as f64;
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let win = 1.0 - (std::f64::consts::TAU * (i as f64 + 0.5) / n).cos();
        re += *v as f64 * win * (w * i as f64).cos();
        im += *v as f64 * win * (w * i as f64).sin();
    }
    (2.0 * (re * re + im * im).sqrt() / n) as f32
}

/// Levels of harmonics 1..=n relative to the fundamental, in dB.
pub fn harmonics(x: &[f32], hz: f32, sr: f32, n: usize) -> Vec<f32> {
    let h: Vec<f32> = (1..=n).map(|k| level_at(x, hz * k as f32, sr)).collect();
    h.iter().map(|v| db(v / h[0])).collect()
}

/// Total harmonic distortion as a fraction, up to the 12th harmonic.
pub fn thd(x: &[f32], hz: f32, sr: f32) -> f32 {
    let h: Vec<f32> = (1..=12)
        .filter(|k| hz * (*k as f32) < 0.45 * sr)
        .map(|k| level_at(x, hz * k as f32, sr))
        .collect();
    (h[1..].iter().map(|v| v * v).sum::<f32>()).sqrt() / h[0]
}

/// Frequency from interpolated rising zero crossings.
pub fn pitch(x: &[f32], sr: f32) -> f32 {
    let mean = x.iter().sum::<f32>() / x.len() as f32;
    let mut first = None;
    let mut last = 0.0;
    let mut count = 0;
    for (i, w) in x.windows(2).enumerate() {
        let (a, b) = (w[0] - mean, w[1] - mean);
        if a <= 0.0 && b > 0.0 {
            let t = i as f64 + (-a / (b - a)) as f64;
            if first.is_none() {
                first = Some(t);
            } else {
                count += 1;
            }
            last = t;
        }
    }
    match first {
        Some(f) if count > 0 => (count as f64 * sr as f64 / (last - f)) as f32,
        _ => 0.0,
    }
}

/// Logarithmically spaced frequencies.
pub fn log_freqs(lo: f32, hi: f32, n: usize) -> Vec<f32> {
    (0..n).map(|i| lo * (hi / lo).powf(i as f32 / (n - 1) as f32)).collect()
}

/// Trigger pulses `len` seconds long at the given times.
pub fn hits(sr: f32, n: usize, at: &[f32], len: f32) -> Vec<f32> {
    let on = |t: f32| at.iter().any(|a| t >= *a && t < *a + len);
    (0..n).map(|i| if on(i as f32 / sr) { 1.0 } else { 0.0 }).collect()
}

/// White noise within ±1.
pub fn noise(n: usize) -> Vec<f32> {
    let mut s = 1u32;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            s as f32 / 2_147_483_648.0 - 1.0
        })
        .collect()
}
