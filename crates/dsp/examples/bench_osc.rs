//! Cost of every oscillator, physical-model and sampler kernel: percent of
//! one core per lane at 48 kHz, in 64-frame blocks, all ports connected.
//!
//! `cargo run --release -p innards-dsp --example bench_osc [filter]`

use std::sync::Arc;
use std::time::Instant;

use innards_dsp::testkit::make;
use innards_dsp::{BLOCK, Config, Sample, SamplePool, registry};

const SR: f32 = 48_000.0;
const SECONDS: usize = 4;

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
    let groups = ["oscillator", "modulation", "sampler", "physical"];
    println!(
        "{:<14}{:>10}{:>12}{:>14}",
        "kernel", "mode", "ns/frame", "% core/lane"
    );
    for def in registry().filter(|d| groups.contains(&d.group) && d.kind.contains(&filter)) {
        let modes: &[u32] = if def.group == "sampler" || def.group == "physical" {
            &[0, 1]
        } else {
            &[0]
        };
        for &mode in modes {
            let cfg = Config {
                sample: Some("loop".into()),
                mode,
                ..Default::default()
            };
            let mut k = make(def.kind, &cfg, SR, &pool);
            let mut ins: Vec<Vec<f32>> =
                def.inputs.iter().map(|p| vec![p.default; BLOCK]).collect();
            let mut outs = vec![vec![0.0f32; BLOCK]; def.outputs.len()];
            let at = |name: &str| def.inputs.iter().position(|p| p.name == name);
            // Granular mode 0 at its limit of 48 grains, mode 1 as it comes.
            if let (Some(d), 0) = (at("density"), mode) {
                ins[d].fill(200.0);
                ins[at("size").unwrap_or(d)].fill(0.25);
            }
            let blocks = SECONDS * SR as usize / BLOCK;
            let mut best = f64::MAX;
            for _ in 0..6 {
                let t = Instant::now();
                for b in 0..blocks {
                    // A note every half second, held for most of it.
                    let phase = b % (SR as usize / 2 / BLOCK);
                    if let Some(p) = at("trig") {
                        ins[p][0] = (phase == 0) as u8 as f32;
                    }
                    if let Some(p) = at("gate").filter(|p| def.inputs[*p].max == 1.0) {
                        ins[p].fill((phase < 300) as u8 as f32);
                    }
                    if let Some(p) = at("beats") {
                        ins[p]
                            .iter_mut()
                            .enumerate()
                            .for_each(|(i, x)| *x = (b * BLOCK + i) as f32 / 24_000.0);
                    }
                    let ir: Vec<&[f32]> = ins.iter().map(|v| v.as_slice()).collect();
                    let mut or: Vec<&mut [f32]> =
                        outs.iter_mut().map(|v| v.as_mut_slice()).collect();
                    k.process(&ir, &mut or);
                    std::hint::black_box(&mut or);
                }
                best = best.min(t.elapsed().as_secs_f64());
            }
            let frames = (blocks * BLOCK) as f64;
            println!(
                "{:<14}{:>10}{:>12.1}{:>14.3}",
                def.kind,
                mode,
                best / frames * 1e9,
                best / SECONDS as f64 * 100.0
            );
        }
    }
}
