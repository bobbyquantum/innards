//! Measurement helpers for tests and tools. Not for the audio thread.

use crate::fft::{Fft, hann};
use crate::kernel::{BLOCK, Config, Kernel, KernelSpec, MakeCtx, SamplePool};

/// Build one lane of `kind` at `sr`. Panics on unknown kinds.
pub fn make(kind: &str, config: &Config, sr: f32, samples: &SamplePool) -> Box<dyn Kernel> {
    let def = KernelSpec::new(kind).def().unwrap_or_else(|| panic!("no kernel `{kind}`"));
    (def.make)(
        &MakeCtx {
            sample_rate: sr,
            lane: 0,
            seed: 1,
            samples,
        },
        config,
    )
}

/// Run a kernel over whole buffers. `inputs` pairs port names with signals;
/// anything unnamed gets its default. Block sizes vary on purpose.
pub fn run(
    kind: &str,
    k: &mut dyn Kernel,
    inputs: &[(&str, &[f32])],
    frames: usize,
) -> Vec<Vec<f32>> {
    let def = KernelSpec::new(kind).def().unwrap();
    for (n, _) in inputs {
        assert!(def.inputs.iter().any(|p| p.name == *n), "{kind} has no input `{n}`");
    }
    let ins: Vec<Vec<f32>> = def
        .inputs
        .iter()
        .map(|p| match inputs.iter().find(|(n, _)| *n == p.name) {
            Some((_, s)) if s.len() == 1 => vec![s[0]; frames],
            Some((_, s)) => {
                let mut v = s.to_vec();
                v.resize(frames, 0.0);
                v
            }
            None => vec![p.default; frames],
        })
        .collect();
    let mut outs = vec![vec![f32::NAN; frames]; def.outputs.len()];
    let sizes = [BLOCK, 1, 17, BLOCK, 32, 3];
    let (mut at, mut i) = (0, 0);
    while at < frames {
        let n = sizes[i % sizes.len()].min(frames - at);
        i += 1;
        let ir: Vec<&[f32]> = ins.iter().map(|v| &v[at..at + n]).collect();
        let mut or: Vec<&mut [f32]> = outs.iter_mut().map(|v| &mut v[at..at + n]).collect();
        k.process(&ir, &mut or);
        at += n;
    }
    outs
}

pub fn sine(hz: f32, amp: f32, sr: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| amp * (std::f64::consts::TAU * hz as f64 * i as f64 / sr as f64).sin() as f32)
        .collect()
}

pub fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt() as f32
}
pub fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}
pub fn all_finite(x: &[f32]) -> bool {
    x.iter().all(|v| v.is_finite())
}

/// Amplitude of the `hz` component (Hann-windowed single-bin DFT). A sine
/// of amplitude A gives ≈ A.
pub fn tone(x: &[f32], hz: f32, sr: f32) -> f32 {
    let (mut re, mut im, mut w) = (0.0f64, 0.0f64, 0.0f64);
    let n = x.len() as f64;
    for (i, v) in x.iter().enumerate() {
        let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n).cos();
        let a = std::f64::consts::TAU * hz as f64 * i as f64 / sr as f64;
        re += *v as f64 * h * a.cos();
        im += *v as f64 * h * a.sin();
        w += h;
    }
    (2.0 * (re * re + im * im).sqrt() / w) as f32
}

/// Hann-windowed amplitude spectrum of the first power-of-two samples:
/// (bin width in Hz, amplitudes).
pub fn spectrum(x: &[f32], sr: f32) -> (f32, Vec<f32>) {
    let n = (x.len() + 1).next_power_of_two() / 2;
    let n = n.max(2);
    let w = hann(n);
    let mut re: Vec<f32> = (0..n).map(|i| x.get(i).copied().unwrap_or(0.0) * w[i]).collect();
    let mut im = vec![0.0; n];
    Fft::new(n).forward(&mut re, &mut im);
    let k = 4.0 / n as f32;
    let amp = (0..n / 2).map(|i| re[i].hypot(im[i]) * k).collect();
    (sr / n as f32, amp)
}

/// Fundamental in Hz by normalised autocorrelation with parabolic
/// refinement. 0 if there is no clear pitch.
pub fn pitch(x: &[f32], sr: f32, lo: f32, hi: f32) -> f32 {
    let (a, b) = ((sr / hi) as usize, (sr / lo) as usize);
    let n = x.len().saturating_sub(b + 1).min(16384);
    if n < b || a < 2 {
        return 0.0;
    }
    let corr = |lag: usize| -> f64 {
        let (mut c, mut e0, mut e1) = (0.0f64, 1e-12f64, 1e-12f64);
        for i in 0..n {
            let (p, q) = (x[i] as f64, x[i + lag] as f64);
            c += p * q;
            e0 += p * p;
            e1 += q * q;
        }
        c / (e0 * e1).sqrt()
    };
    let c: Vec<f64> = (a - 1..=b + 1).map(corr).collect();
    let best = c.iter().cloned().fold(0.0, f64::max);
    if best < 0.5 {
        return 0.0;
    }
    // First strong local peak, to avoid octave-down errors.
    for i in 1..c.len() - 1 {
        if c[i] > 0.95 * best && c[i] >= c[i - 1] && c[i] >= c[i + 1] {
            let d = c[i - 1] - 2.0 * c[i] + c[i + 1];
            let off = if d.abs() > 1e-12 { 0.5 * (c[i - 1] - c[i + 1]) / d } else { 0.0 };
            return sr / ((a - 1 + i) as f64 + off) as f32;
        }
    }
    0.0
}

/// Torture test every kernel must pass: silence, noise, huge values, NaN,
/// extreme parameter values, single-frame blocks. Output stays finite and
/// bounded, and recovers after garbage.
pub fn torture(kind: &str, config: &Config, samples: &SamplePool) {
    let def = KernelSpec::new(kind).def().unwrap();
    for sr in [22_050.0, 48_000.0, 192_000.0] {
        let mut k = make(kind, config, sr, samples);
        let mut rng = crate::kernel::Rng::new(7);
        for round in 0..6 {
            let frames = 6000;
            let sigs: Vec<Vec<f32>> = def
                .inputs
                .iter()
                .map(|p| {
                    (0..frames)
                        .map(|i| match round {
                            0 => p.default,
                            1 => p.min,
                            2 => p.max,
                            3 => p.min + (p.max - p.min) * rng.unit(),
                            4 if i % 97 == 0 => f32::NAN,
                            4 if i % 89 == 0 => f32::INFINITY,
                            4 => rng.bipolar() * 1e6,
                            _ => p.default,
                        })
                        .collect()
                })
                .collect();
            let named: Vec<(&str, &[f32])> = def
                .inputs
                .iter()
                .zip(&sigs)
                .map(|(p, s)| (p.name, s.as_slice()))
                .collect();
            for (o, out) in run(kind, k.as_mut(), &named, frames).iter().enumerate() {
                assert!(all_finite(out), "{kind}.{} not finite, round {round}, sr {sr}", def.outputs[o]);
            }
        }
        k.reset();
        let named: Vec<(&str, &[f32])> = vec![];
        let out = run(kind, k.as_mut(), &named, 2000);
        for o in &out {
            assert!(all_finite(o) && peak(o) < 1e5, "{kind} did not recover after reset");
        }
        let mut t = [0.0f32; 64];
        let n = k.telemetry(&mut t);
        assert!(n <= t.len() && t[..n].iter().all(|v| v.is_finite()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measurements_are_right() {
        let s = sine(440.0, 0.5, 48_000.0, 16_384);
        assert!((tone(&s, 440.0, 48_000.0) - 0.5).abs() < 0.005);
        assert!((rms(&s) - 0.3535).abs() < 0.002);
        assert!((pitch(&s, 48_000.0, 60.0, 2000.0) - 440.0).abs() < 0.5);
    }
    /// Every registered kernel is well-formed and unbreakable.
    #[test]
    fn every_kernel_survives_torture() {
        let mut seen = std::collections::HashSet::new();
        for d in crate::registry() {
            assert!(seen.insert(d.kind), "duplicate kind {}", d.kind);
            assert!(d.inputs.len() <= crate::MAX_INPUTS && d.outputs.len() <= crate::MAX_OUTPUTS);
            assert!(!d.outputs.is_empty() && !d.doc.is_empty());
            torture(d.kind, &Config::default(), &SamplePool::default());
        }
    }
}
