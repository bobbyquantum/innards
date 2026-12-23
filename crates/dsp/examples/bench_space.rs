//! CPU of every time and space kernel, as a share of one core at 48 kHz.
//! `cargo run --release -p innards-dsp --example bench_space`

use innards_dsp::{BLOCK, Config, MakeCtx, Rng, SamplePool, registry};
use std::time::Instant;

fn main() {
    let sr = 48_000.0;
    let pool = SamplePool::default();
    let only = std::env::args().nth(1);
    println!("{:<12} {:>7} {:>12} {:>12}", "kernel", "% core", "worst block", "of deadline");
    for d in registry().filter(|d| d.outputs.len() == 2 && matches!(d.group, "time" | "space")) {
        if only.as_ref().is_some_and(|o| o != d.kind) {
            continue;
        }
        let ctx = MakeCtx { sample_rate: sr, lane: 0, seed: 1, samples: &pool };
        let mut k = (d.make)(&ctx, &Config::default());
        let mut rng = Rng::new(3);
        let ins: Vec<Vec<f32>> = d
            .inputs
            .iter()
            .enumerate()
            .map(|(i, p)| (0..BLOCK).map(|_| if i < 2 { rng.bipolar() * 0.3 } else if p.name == "gate" { 1.0 } else { p.default }).collect())
            .collect();
        let ins: Vec<&[f32]> = ins.iter().map(|v| v.as_slice()).collect();
        let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
        let blocks = (10.0 * sr) as usize / BLOCK;
        let mut times = Vec::with_capacity(blocks);
        for b in 0..blocks + 2000 {
            let t = Instant::now();
            k.process(&ins, &mut [&mut l, &mut r]);
            if b >= 2000 {
                times.push(t.elapsed().as_secs_f64());
            }
        }
        let budget = BLOCK as f64 / sr as f64;
        let total: f64 = times.iter().sum();
        times.sort_by(f64::total_cmp);
        // 99.5th percentile: the scheduler, not the kernel, owns the rest.
        let worst = times[times.len() * 995 / 1000];
        println!("{:<12} {:>6.2}% {:>9.1} µs {:>11.2}%", d.kind, 100.0 * total / (times.len() as f64 * budget), worst * 1e6, 100.0 * worst / budget);
    }
}
