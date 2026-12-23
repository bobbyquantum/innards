//! A stack of detuned saws in stereo.

use std::sync::OnceLock;

use super::LEVEL;
use super::blep::Blep;
use super::util::{Edge, fin, hash, lane_seed};
use crate::kernel::{Config, Kernel, KernelDef, MakeCtx, port};
use crate::math::sin2pi;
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
        port(
            "trig",
            0.0,
            0.0,
            1.0,
            "optional: every rise starts the saws anew, so that all notes come out equally loud",
        ),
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

/// How many different starts a note can have.
const STARTS: usize = 8;

/// Phases for `count` saws to start from. Chance makes some notes 10 dB
/// louder than others, as the saws happen to agree or to cancel out. These
/// begin with chance, too, but then move single saws for as long as that
/// brings the lowest partials closer to their average strength.
fn starts(count: usize) -> &'static [[f32; SEATS]; STARTS] {
    const TRIES: u64 = 3 * STARTS as u64;
    static ALL: [OnceLock<[[f32; SEATS]; STARTS]>; MAX + 1] = [const { OnceLock::new() }; MAX + 1];
    let climb = |seed: u64| {
        let mut best = std::array::from_fn(|k| if k < count { hash(seed, k as i64) * 0.499 + 0.5 } else { 0.0 });
        let mut least = unevenness(&best, count);
        for n in 0..240 {
            let (mut p, k) = (best, n % count);
            p[k] = (p[k] + 0.3 * hash(seed, 1000 + n as i64)).rem_euclid(1.0).min(0.999);
            let now = unevenness(&p, count);
            if now < least {
                (least, best) = (now, p);
            }
        }
        // All begin with the fundamental at the same point of its cycle, so
        // that it always adds up in the same way with whatever else sounds.
        let sum = |quarter: f32| best[..count].iter().map(|p| sin2pi(p + quarter)).sum::<f32>();
        let lead = sum(0.0).atan2(sum(0.25)) / std::f32::consts::TAU;
        best[..count].iter_mut().for_each(|p| *p = (*p - lead).rem_euclid(1.0).min(0.999));
        (least, best)
    };
    ALL[count.min(MAX)].get_or_init(|| {
        let mut all: Vec<_> = (0..TRIES).map(climb).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        std::array::from_fn(|i| all[i].1)
    })
}

/// How far, in dB, the first partials stray from their average level: left,
/// right and in the middle, while the outer saws gain one cycle on the middle
/// one. The start of a note and the fundamental count most.
fn unevenness(p: &[f32; SEATS], count: usize) -> f32 {
    const STEPS: usize = 6;
    let mut worst = 0.0f32;
    for side in [-0.8, 0.0, 0.8] {
        let gain: [f32; MAX] =
            std::array::from_fn(|k| if k == 0 { 0.7 } else { (1.0 + side * PAN[k]).max(0.0).sqrt() });
        let average: f32 = gain[..count].iter().map(|g| g * g).sum();
        for partial in [1.0, 2.0, 3.0] {
            for step in 0..=STEPS {
                let apart = step as f32 / STEPS as f32;
                let (mut x, mut y) = (0.0, 0.0);
                for k in 0..count {
                    let turn = partial * (p[k] + apart * OFFSET[k]);
                    x += gain[k] * sin2pi(turn + 0.25);
                    y += gain[k] * sin2pi(turn);
                }
                let level = 10.0 * ((x * x + y * y) / average).max(1e-6).log10();
                worst = worst.max(level.abs() / partial * (1.0 - 0.8 * apart));
            }
        }
    }
    worst
}

struct SuperSaw {
    sr: f32,
    count: usize,
    p: [f32; SEATS],
    p0: [f32; SEATS],
    gl: [f32; SEATS],
    gr: [f32; SEATS],
    /// Mix and spread the gains were made for.
    key: (f32, f32),
    trig: Edge,
    /// Which of the [`starts`] comes next.
    turn: usize,
    first: usize,
    l: Blep,
    r: Blep,
}

impl SuperSaw {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let seed = lane_seed(c);
        let count = if cfg.mode == 0 { 7 } else { (cfg.mode as usize).min(MAX) };
        // Worked out here, because there is no time for it later.
        starts(count);
        let first = seed as usize % STARTS;
        let p0 = std::array::from_fn(|k| if k < MAX { (hash(seed, k as i64) * 0.5 + 0.5).min(0.999) } else { 0.0 });
        Self {
            sr: c.sample_rate,
            count,
            p: p0,
            p0,
            gl: [0.0; SEATS],
            gr: [0.0; SEATS],
            key: (f32::NAN, f32::NAN),
            trig: Edge::default(),
            turn: first,
            first,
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
    /// Jump to the next starting phases, right before sample `i`.
    fn start(&mut self, i: usize) {
        self.turn = (self.turn + 1) % STARTS;
        let new = &starts(self.count)[self.turn];
        for k in 0..self.count {
            let jump = 2.0 * (new[k] - self.p[k]);
            Blep::step_pair([&mut self.l, &mut self.r], i, 0.999, [jump * self.gl[k], jump * self.gr[k]]);
        }
        self.p = *new;
    }

    /// Samples `from..to`. `Q` quads hold all saws that sound.
    fn run<const Q: usize>(&mut self, inp: &[&[f32]], from: usize, to: usize) {
        let k_sr = 1.0 / self.sr;
        let load = |x: &[f32; SEATS]| -> [F4; Q] { std::array::from_fn(|q| F4::load(&x[4 * q..])) };
        let offset = load(&OFFSET);
        let one = F4::splat(1.0);
        let mut p = load(&self.p);
        for i in from..to {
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
        let mut from = 0;
        while from < n {
            if self.trig.rise(inp[5][from]) {
                self.gains(fin(inp[2][from], 0.0, 1.0), fin(inp[3][from], 0.0, 1.0));
                self.start(from);
            }
            // Up to the next change of the trigger.
            let high = inp[5][from] > 0.5;
            let to = (from + 1..n).find(|i| (inp[5][*i] > 0.5) != high).unwrap_or(n);
            match self.count {
                0..=4 => self.run::<1>(inp, from, to),
                5..=8 => self.run::<2>(inp, from, to),
                _ => self.run::<QUADS>(inp, from, to),
            }
            from = to;
        }
        self.l.finish(out[0]);
        self.r.finish(out[1]);
    }

    fn reset(&mut self) {
        self.p = self.p0;
        self.trig = Edge::default();
        self.turn = self.first;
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
    fn triggered_notes_are_equally_loud() {
        // One note a second, looked at below the third partial.
        let mut trig = vec![0.0; 8 * 48_000];
        (0..8).for_each(|k| trig[k * 48_000] = 1.0);
        for detune in [0.1, 0.25] {
            let spread = |trig: &[f32]| {
                let o = saw(&[("hz", &[330.0]), ("detune", &[detune]), ("trig", trig)], trig.len());
                let level = |k: usize| {
                    let mut low = 0.0;
                    let x: Vec<f32> = (k * 48_000..k * 48_000 + 24_000)
                        .map(|i| {
                            low += (o[0][i] + o[1][i] - low) * 0.05;
                            low
                        })
                        .collect();
                    20.0 * rms(&x).log10()
                };
                let levels: Vec<f32> = (0..8).map(level).collect();
                levels.iter().copied().fold(f32::MIN, f32::max) - levels.iter().copied().fold(f32::MAX, f32::min)
            };
            let (free, started) = (spread(&vec![0.0; trig.len()]), spread(&trig));
            println!("detune {detune}: {free} dB, with trigger {started} dB");
            assert!(started < 3.5 && started < 0.7 * free, "detune {detune}: {started} dB, was {free}");
        }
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
