//! CPU cost of the filter and dynamics kernels: percent of one core per lane
//! at 48 kHz, with constant parameters and with every parameter modulated at
//! audio rate.
//!
//! `cargo run --release -p innards-dsp --example bench_mix`

use innards_dsp::{BLOCK, Config, Kernel, KernelDef, MakeCtx, Rng, SamplePool, find};
use std::time::Instant;

const SR: f32 = 48_000.0;
const BLOCKS: usize = 4000;
const AUDIO_PORTS: [&str; 5] = ["in", "left", "right", "side l", "side r"];

fn build(def: &KernelDef, mode: u32) -> Box<dyn Kernel> {
    let samples = SamplePool::default();
    let ctx = MakeCtx { sample_rate: SR, lane: 0, seed: 1, samples: &samples };
    (def.make)(&ctx, &Config { mode, ..Default::default() })
}

/// Percent of real time spent; best of eight runs.
fn cost(def: &KernelDef, mode: u32, set: &[(&str, f32)], modulate: bool) -> f64 {
    let mut rng = Rng::new(1);
    let ins: Vec<Vec<f32>> = def
        .inputs
        .iter()
        .map(|p| {
            let base = set.iter().find(|(n, _)| *n == p.name).map_or(p.default, |s| s.1);
            (0..BLOCK * 16)
                .map(|i| match () {
                    _ if AUDIO_PORTS.contains(&p.name) => rng.bipolar() * 0.5,
                    _ if modulate => {
                        let lfo = (i as f32 / (BLOCK * 16) as f32 * std::f32::consts::TAU).sin();
                        (base + 0.1 * lfo * (p.max - p.min)).clamp(p.min, p.max)
                    }
                    _ => base,
                })
                .collect()
        })
        .collect();
    let mut outs = vec![[0.0f32; BLOCK]; def.outputs.len()];
    let mut k = build(def, mode);
    let mut best = f64::MAX;
    for _ in 0..8 {
        let t = Instant::now();
        for b in 0..BLOCKS {
            let at = (b % 16) * BLOCK;
            let i: Vec<&[f32]> = ins.iter().map(|v| &v[at..at + BLOCK]).collect();
            let mut o: Vec<&mut [f32]> = outs.iter_mut().map(|v| &mut v[..]).collect();
            k.process(&i, &mut o);
            std::hint::black_box(&o);
        }
        best = best.min(t.elapsed().as_secs_f64());
    }
    best / ((BLOCKS * BLOCK) as f64 / SR as f64) * 100.0
}

fn main() {
    type Case = (&'static str, u32, &'static [(&'static str, f32)], &'static str);
    let cases: [Case; 25] = [
        ("svf", 0, &[], ""),
        ("svf", 0, &[("drive", 0.5)], "driven"),
        ("ladder", 0, &[], ""),
        ("acid", 0, &[], ""),
        ("comb", 0, &[], ""),
        ("formant", 0, &[("vowel", 1.5)], ""),
        ("eq8", 0, &[], "flat"),
        ("eq8", 1, &[("low cut", 40.0), ("low gain", 3.0), ("gain 1", -3.0), ("gain 2", 2.0), ("gain 3", 2.0), ("gain 4", -2.0), ("high gain", 3.0), ("high cut", 18_000.0)], "all bands, 24 dB cuts"),
        ("eqband", 0, &[("gain", 6.0)], ""),
        ("tilt", 0, &[("tilt", 3.0)], ""),
        ("crossover", 0, &[], ""),
        ("dcblock", 0, &[], ""),
        ("allpass", 0, &[], "1 stage"),
        ("allpass", 8, &[], "8 stages"),
        ("comp", 0, &[], ""),
        ("glue", 0, &[], ""),
        ("limiter", 0, &[("gain", 6.0)], ""),
        ("gate", 0, &[], ""),
        ("transient", 0, &[("attack", 0.5), ("sustain", 0.5)], ""),
        ("multiband", 0, &[], ""),
        ("clipper", 0, &[("drive", 6.0)], ""),
        ("sat", 0, &[], "soft"),
        ("sat", 0, &[("curve", 3.5)], "fold/octave blend"),
        ("duck", 0, &[], ""),
        ("follow", 0, &[], ""),
    ];
    println!("{:<12}{:>10}{:>12}   (% of a core at 48 kHz)", "kernel", "constant", "modulated");
    for (kind, mode, set, note) in cases {
        let Some(def) = find(kind) else { continue };
        println!("{kind:<12}{:>10.3}{:>12.3}   {note}", cost(def, mode, set, false), cost(def, mode, set, true));
    }
}
