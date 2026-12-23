//! Cost of every oscillator, physical-model and sampler kernel, in percent of
//! one core per lane at 48 kHz, in 64-frame blocks. "steady" holds the ports
//! still, "moving" wiggles all of them at audio rate.
//!
//! `cargo run --release -p innards-dsp --example bench_osc [filter]`

use std::sync::Arc;
use std::time::Instant;

use innards_dsp::testkit::make;
use innards_dsp::{BLOCK, Config, KernelDef, Sample, SamplePool, registry};

const SR: f32 = 48_000.0;
const SECONDS: usize = 3;

/// Nanoseconds per frame. Every block counts with the best of its runs, which
/// keeps other programs on the machine out of the result.
fn cost(
    def: &KernelDef,
    cfg: &Config,
    pool: &SamplePool,
    moving: bool,
    set: &[(&str, f32)],
) -> f64 {
    let mut k = make(def.kind, cfg, SR, pool);
    let base: Vec<f32> = def
        .inputs
        .iter()
        .map(|p| {
            set.iter()
                .find(|(n, _)| *n == p.name)
                .map_or(p.default, |(_, v)| *v)
        })
        .collect();
    let mut ins: Vec<Vec<f32>> = base.iter().map(|b| vec![*b; BLOCK]).collect();
    let mut outs = vec![vec![0.0f32; BLOCK]; def.outputs.len()];
    let blocks = SECONDS * SR as usize / BLOCK;
    let mut best = vec![f64::MAX; blocks];
    for _ in 0..10 {
        for (b, best) in best.iter_mut().enumerate() {
            // A note every half second, held for most of it.
            let phase = b % (SR as usize / 2 / BLOCK);
            for ((p, base), x) in def.inputs.iter().zip(&base).zip(&mut ins) {
                match p.name {
                    "trig" => x[0] = (phase == 0) as u8 as f32,
                    "gate" if p.max == 1.0 => x.fill((phase < 300) as u8 as f32),
                    "beats" => (0..BLOCK).for_each(|i| x[i] = (b * BLOCK + i) as f32 / 24_000.0),
                    _ if moving => (0..BLOCK).for_each(|i| {
                        let t = ((b * BLOCK + i) as f32 * 0.01).sin();
                        x[i] = base + 0.01 * (p.max - p.min).min(base.abs() + 0.1) * t;
                    }),
                    _ => {}
                }
            }
            let ir: Vec<&[f32]> = ins.iter().map(|v| v.as_slice()).collect();
            let mut or: Vec<&mut [f32]> = outs.iter_mut().map(|v| v.as_mut_slice()).collect();
            let t = Instant::now();
            k.process(&ir, &mut or);
            *best = best.min(t.elapsed().as_secs_f64());
            std::hint::black_box(&mut or);
        }
    }
    best.iter().sum::<f64>() / (blocks * BLOCK) as f64 * 1e9
}

fn main() {
    let filter = std::env::args().nth(1).unwrap_or_default();
    let mut pool = SamplePool::default();
    let wave = |k: f32| -> Vec<f32> {
        (0..96_000)
            .map(|i| (i as f32 * k).sin() * 0.5 * (-(i % 12_000) as f32 / 4000.0).exp())
            .collect()
    };
    pool.insert(
        "loop",
        Arc::new(Sample::stereo("loop", 44_100.0, wave(0.031), wave(0.037))),
    );
    let cfg = |mode| Config {
        sample: Some("loop".into()),
        mode,
        ..Default::default()
    };
    println!(
        "{:<30}{:>9}{:>9}   % of a core per lane",
        "kernel", "steady", "moving"
    );
    let row = |name: &str, def: &KernelDef, mode: u32, set: &[(&str, f32)]| {
        if name.contains(&filter) {
            let pct = |moving| cost(def, &cfg(mode), &pool, moving, set) * SR as f64 * 1e-7;
            println!("{name:<30}{:>9.3}{:>9.3}", pct(false), pct(true));
        }
    };
    let groups = ["oscillator", "modulation", "physical", "sampler"];
    for def in registry().filter(|d| groups.contains(&d.group)) {
        row(def.kind, def, 0, &[]);
        match def.kind {
            "additive" => row("additive, 64 partials", def, 0, &[("partials", 64.0)]),
            "sampler" => row("sampler, 2 octaves up", def, 0, &[("pitch", 24.0)]),
            "granular" => {
                row("granular, live input", def, 1, &[]);
                row(
                    "granular, 48 grains",
                    def,
                    0,
                    &[("density", 200.0), ("size", 0.25)],
                );
            }
            _ => {}
        }
    }
}
