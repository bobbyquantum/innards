//! A stack of detuned saws in stereo.

use super::LEVEL;
use super::blep::Blep;
use super::util::{fin, hash, lane_seed};
use crate::kernel::{Config, Kernel, KernelDef, MakeCtx, port};
use crate::simd::F4;

const MAX: usize = 9;
/// Groups of four that hold them.
const QUADS: usize = MAX.div_ceil(4);
const SEATS: usize = 4 * QUADS;

pub const DEF: KernelDef = KernelDef {
    kind: "supersaw",
    title: "Supersaw",
    group: "oscillator",
    doc: "Seven detuned, free-running saws (config mode sets 1 to 9) spread across the stereo field, at constant loudness whatever the mix. Phases differ per voice, so chords stay wide.",
    inputs: &[
        port("hz", 220.0, 20.0, 8000.0, "frequency of the middle saw"),
        port(
            "detune",
            0.35,
            0.0,
            1.0,
            "0 unison, 0.35 lush, 1 about ±a semitone",
        ),
        port(
            "mix",
            0.75,
            0.0,
            1.0,
            "level of the detuned saws against the middle one",
        ),
        port("spread", 0.8, 0.0, 1.0, "stereo width"),
        port("fm", 0.0, -1.0, 4.0, "linear FM: frequency × (1 + fm)"),
    ],
    outputs: &["left", "right"],
    telemetry: "phase of each saw (0..1)",
    make: |c, cfg| Box::new(SuperSaw::new(c, cfg)),
};

/// Detune positions: middle first, then outward pairs. Uneven on purpose, so
/// the beating never lines up.
const OFFSET: [f32; SEATS] = [
    0.0, 0.183, -0.179, 0.571, -0.587, 1.0, -0.973, 0.367, -0.391, 0.0, 0.0, 0.0,
];
/// Pan positions, neighbours in pitch on opposite sides.
const PAN: [f32; MAX] = [0.0, -0.45, 0.45, 0.75, -0.75, -1.0, 1.0, 0.95, -0.95];

struct SuperSaw {
    sr: f32,
    count: usize,
    p: [f32; SEATS],
    p0: [f32; SEATS],
    gl: [f32; SEATS],
    gr: [f32; SEATS],
    /// Mix and spread the gains were made for.
    key: (f32, f32),
    l: Blep,
    r: Blep,
}

impl SuperSaw {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let seed = lane_seed(c);
        let p0 = std::array::from_fn(|k| if k < MAX { (hash(seed, k as i64) * 0.5 + 0.5).min(0.999) } else { 0.0 });
        Self {
            sr: c.sample_rate,
            count: if cfg.mode == 0 {
                7
            } else {
                (cfg.mode as usize).min(MAX)
            },
            p: p0,
            p0,
            gl: [0.0; SEATS],
            gr: [0.0; SEATS],
            key: (f32::NAN, f32::NAN),
            l: Blep::new(),
            r: Blep::new(),
        }
    }

    fn gains(&mut self, mix: f32, spread: f32) {
        if self.key == (mix, spread) {
            return;
        }
        self.key = (mix, spread);
        let side = mix;
        let mid = 1.0 - 0.55 * mix;
        let power = mid * mid + (self.count - 1) as f32 * side * side;
        // A full-scale saw has an RMS of 1/√3.
        let g = LEVEL * 1.732 / power.sqrt();
        for k in 0..MAX {
            let a = if k >= self.count {
                0.0
            } else if k == 0 {
                mid * g
            } else {
                side * g
            };
            let pan = PAN[k] * spread;
            self.gl[k] = a * (1.0 - pan).max(0.0).sqrt();
            self.gr[k] = a * (1.0 + pan).max(0.0).sqrt();
        }
    }
}

impl SuperSaw {
    /// `Q` quads hold all saws that sound.
    fn run<const Q: usize>(&mut self, inp: &[&[f32]], n: usize) {
        let k_sr = 1.0 / self.sr;
        let load = |x: &[f32; SEATS]| -> [F4; Q] { std::array::from_fn(|q| F4::load(&x[4 * q..])) };
        let offset = load(&OFFSET);
        let one = F4::splat(1.0);
        let mut p = load(&self.p);
        for i in 0..n {
            let hz = fin(inp[0][i], 0.0, 20_000.0) * fin(1.0 + inp[4][i], 0.0, 64.0);
            let f = (hz * k_sr).min(0.4);
            let d = fin(inp[1][i], 0.0, 1.0);
            let depth = d * (0.012 + d * 0.048);
            self.gains(fin(inp[2][i], 0.0, 1.0), fin(inp[3][i], 0.0, 1.0));
            let (gl, gr) = (load(&self.gl), load(&self.gr));
            let (mut l, mut r, mut any) = (F4::ZERO, F4::ZERO, F4::ZERO);
            let mut inc = [F4::ZERO; Q];
            for q in 0..Q {
                inc[q] = F4::splat(f) * (one + offset[q] * F4::splat(depth));
                let next = p[q] + inc[q];
                let wrapped = next.ge(one).keep(one);
                any += wrapped;
                p[q] = next - wrapped;
                let v = p[q] + p[q] - one;
                l += v * gl[q];
                r += v * gr[q];
            }
            self.l.naive(i, l.sum());
            self.r.naive(i, r.sum());
            if any.sum() > 0.0 {
                for q in 0..Q {
                    let (p, inc) = (p[q].array(), inc[q].array());
                    for k in 0..4 {
                        // Just wrapped, if less than a step from zero.
                        let seat = 4 * q + k;
                        if p[k] < inc[k] && seat < self.count {
                            let height = [-2.0 * self.gl[seat], -2.0 * self.gr[seat]];
                            Blep::step_pair([&mut self.l, &mut self.r], i, p[k] / inc[k], height);
                        }
                    }
                }
            }
        }
        for (x, p) in self.p.chunks_exact_mut(4).zip(p) {
            p.store(x);
        }
    }
}

impl Kernel for SuperSaw {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let n = out[0].len();
        match self.count {
            0..=4 => self.run::<1>(inp, n),
            5..=8 => self.run::<2>(inp, n),
            _ => self.run::<QUADS>(inp, n),
        }
        self.l.finish(out[0]);
        self.r.finish(out[1]);
    }

    fn reset(&mut self) {
        self.p = self.p0;
        self.l.clear();
        self.r.clear();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(self.count);
        out[..n].copy_from_slice(&self.p[..n]);
        n
    }
}

#[cfg(test)]
mod tests {
    use crate::osc::measure::*;
    use crate::testkit::*;
    use crate::{Config, SamplePool};
    const SR: f32 = 48_000.0;

    fn saw(inputs: &[(&str, &[f32])], n: usize) -> Vec<Vec<f32>> {
        let mut k = make("supersaw", &Config::default(), SR, &SamplePool::default());
        run("supersaw", k.as_mut(), inputs, n)
    }

    #[test]
    fn clean_and_in_tune() {
        for hz in [220.7f32, 1201.0, 3917.0] {
            let o = saw(&[("hz", &[hz]), ("detune", &[0.0])], 70_000);
            let a = alias_db(&o[0][2000..], hz, SR);
            println!("{hz}: {a:.1} dB");
            assert!(a < -70.0, "{hz}: {a}");
            assert!(cents_off(&o[0], hz, SR).abs() < 0.2);
        }
    }

    #[test]
    fn loudness_is_steady_and_stereo_is_wide() {
        for mix in [0.0, 0.5, 1.0] {
            let o = saw(&[("mix", &[mix]), ("detune", &[0.8])], 96_000);
            let l = db(rms(&o[0]));
            println!("mix {mix}: {l:.1}");
            assert!((l + 12.0).abs() < 1.5, "{mix}: {l}");
        }
        let o = saw(&[("spread", &[1.0])], 48_000);
        let c: f32 = o[0].iter().zip(&o[1]).map(|(a, b)| a * b).sum::<f32>()
            / (48_000.0 * rms(&o[0]) * rms(&o[1]));
        println!("correlation {c:.2}");
        assert!(c < 0.6, "{c}");
    }
}
