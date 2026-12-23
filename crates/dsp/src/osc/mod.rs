//! Oscillators, wavetables, and the control sources that go with them:
//! LFOs, envelopes, step sequencing.

use crate::kernel::KernelDef;

pub mod additive;
pub(crate) mod blep;
pub mod chaos;
pub mod env;
pub mod fm;
pub mod lfo;
pub mod seq;
pub mod supersaw;
pub(crate) mod util;
pub mod vco;
pub mod wavetable;

/// RMS every sounding kernel aims for at its defaults: −12 dBFS.
pub(crate) const LEVEL: f32 = 0.251_189;

pub const DEFS: &[KernelDef] = &[
    vco::DEF,
    supersaw::DEF,
    wavetable::DEF,
    fm::OP,
    fm::FM4,
    additive::DEF,
    chaos::DEF,
    seq::PULSE_TRAIN,
    seq::CLICK,
    lfo::DEF,
    env::ADSR,
    env::AHD,
    env::POINTS,
    seq::STEPS,
    seq::SAMPLE_HOLD,
    seq::SLEW,
    seq::QUANTIZE,
];

#[cfg(test)]
pub(crate) mod measure {
    use crate::testkit::*;

    /// Worst alias in dB relative to the strongest partial: everything between
    /// 20 Hz and 18 kHz that isn't within a few bins of a harmonic of `hz`.
    pub fn alias_db(x: &[f32], hz: f32, sr: f32) -> f32 {
        let (bin, amp) = blackman_spectrum(x, sr);
        let peak = amp.iter().fold(1e-12f32, |m, v| m.max(*v));
        let mut worst = 1e-12f32;
        for (i, a) in amp.iter().enumerate() {
            let f = i as f32 * bin;
            let off = (f / hz - (f / hz).round()).abs() * hz;
            if f > 20.0 && f < 18_000.0 && off > 6.0 * bin {
                worst = worst.max(*a);
            }
        }
        20.0 * (worst / peak).log10()
    }

    /// Like `testkit::spectrum`, with a window whose sidelobes stay out of
    /// the way of −90 dB measurements (4-term Blackman-Harris).
    pub fn blackman_spectrum(x: &[f32], sr: f32) -> (f32, Vec<f32>) {
        let n = (x.len() + 1).next_power_of_two() / 2;
        let w = |i: usize| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()
        };
        let mut re: Vec<f32> = (0..n).map(|i| (x[i] as f64 * w(i)) as f32).collect();
        let mut im = vec![0.0; n];
        crate::fft::Fft::new(n).forward(&mut re, &mut im);
        let k = 2.0 / (n as f32 * 0.35875);
        (sr / n as f32, (0..n / 2).map(|i| re[i].hypot(im[i]) * k).collect())
    }

    /// Cents between the strongest partial near `hz` and `hz`, by phase
    /// advance between two windows: precise to well under 0.1 cent.
    pub fn cents_off(x: &[f32], hz: f32, sr: f32) -> f32 {
        let phase = |from: usize, len: usize, f: f64| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for i in 0..len {
                let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / len as f64).cos();
                let a = std::f64::consts::TAU * f * (from + i) as f64 / sr as f64;
                re += x[from + i] as f64 * h * a.cos();
                im -= x[from + i] as f64 * h * a.sin();
            }
            (im.atan2(re), re.hypot(im))
        };
        // Coarse search over ±60 cents, then two rounds of phase refinement.
        let len = (x.len() / 2).max(256);
        let mut f = (-24..=24)
            .map(|c| hz as f64 * (c as f64 * 2.5 / 1200.0).exp2())
            .max_by(|a, b| phase(0, len, *a).1.total_cmp(&phase(0, len, *b).1))
            .unwrap();
        for hop in [len / 8, len / 2, x.len() - len] {
            let hop = hop.max(1);
            let (a, b) = (phase(0, len, f).0, phase(hop, len, f).0);
            let d = (b - a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                - std::f64::consts::PI;
            f += d * sr as f64 / (std::f64::consts::TAU * hop as f64);
        }
        (1200.0 * (f / hz as f64).log2()) as f32
    }

    /// Largest jump between neighbouring samples.
    pub fn max_step(x: &[f32]) -> f32 {
        x.windows(2).fold(0.0, |m, w| m.max((w[1] - w[0]).abs()))
    }

    pub fn db(x: f32) -> f32 {
        20.0 * x.max(1e-12).log10()
    }

    pub fn mean(x: &[f32]) -> f32 {
        x.iter().sum::<f32>() / x.len() as f32
    }

    #[test]
    fn cents_are_measured_right() {
        let x = sine(441.0, 0.5, 48_000.0, 32_768);
        let want = 1200.0 * (441.0f32 / 440.0).log2();
        assert!((cents_off(&x, 440.0, 48_000.0) - want).abs() < 0.02);
    }

    #[test]
    fn levels_match() {
        for (kind, lo, hi) in [
            ("osc", -12.8, -11.2),
            ("supersaw", -13.5, -10.5),
            ("wavetable", -13.0, -11.0),
            ("fm4", -13.5, -10.5),
            ("additive", -13.0, -11.0),
            ("chaos", -13.5, -10.5),
        ] {
            let mut k = make(kind, &Default::default(), 48_000.0, &Default::default());
            let o = run(kind, k.as_mut(), &[], 192_000);
            let l = db(rms(&o[0][48_000..]));
            println!("{kind}: {l:.1} dB, dc {:.4}", mean(&o[0][48_000..]));
            assert!((lo..hi).contains(&l), "{kind} at {l} dB");
            assert!(mean(&o[0][48_000..]).abs() < 0.01, "{kind} has dc");
        }
    }
}
