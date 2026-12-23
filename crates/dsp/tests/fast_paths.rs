//! Every shortcut a kernel offers has to give what plain `process` gives:
//! telling it which inputs stand still, and running it side by side with
//! others of its kind. Nearly all do so bit for bit.

use innards_dsp::kernel::{BATCH, BATCH_INPUTS, BATCH_OUTPUTS, Job};
use innards_dsp::{BLOCK, Config, Kernel, KernelDef, MakeCtx, Rng, SamplePool, registry};

/// Kernels that calculate the same thing in another order while their knobs
/// rest, and by how much that may show (0 dBFS is 1).
const ROUNDED: [(&str, f32); 3] = [("osc", 1e-5), ("eq8", 1e-4), ("eqband", 1e-4)];

type Ports = Vec<[f32; BLOCK]>;

/// Inputs for one block: mostly resting ports, some that move, now and then
/// one that jumps in the middle of the block.
struct Player {
    rng: Rng,
    level: Vec<f32>,
}

impl Player {
    fn block(&mut self, def: &KernelDef, n: usize) -> (Ports, u32) {
        let mut steady = 0;
        let silent = self.rng.unit() < 0.2;
        // Kernels with many knobs take their shortcuts when all of them rest.
        let rest = self.rng.unit() < 0.6;
        let ports = def.inputs.iter().enumerate().map(|(i, p)| {
            let gate = matches!(p.name, "gate" | "trig" | "note" | "on" | "strike" | "pluck");
            let random = |r: &mut Rng| match r.unit() {
                _ if gate => (r.unit() > 0.5) as u8 as f32,
                x if x < 0.4 => p.default,
                x if x < 0.5 => p.min,
                x if x < 0.6 => p.max,
                _ => p.min + (p.max - p.min) * r.unit().powi(2),
            };
            if !rest && self.rng.unit() < 0.1 {
                self.level[i] = random(&mut self.rng);
            }
            let from = self.level[i];
            let mut x = [from; BLOCK];
            let audio = matches!(p.name, "in" | "left" | "right");
            if audio && !silent {
                x = std::array::from_fn(|_| self.rng.bipolar() * 0.5);
            } else if audio {
                x = [0.0; BLOCK];
            } else if rest {
                // Stays where it is.
            } else if !gate && self.rng.unit() < 0.15 {
                let to = random(&mut self.rng);
                x = std::array::from_fn(|k| from + (to - from) * k as f32 / BLOCK as f32);
                self.level[i] = x[n - 1];
            } else if self.rng.unit() < 0.1 {
                self.level[i] = random(&mut self.rng);
                x[n / 2..].fill(self.level[i]);
            }
            if x[..n].iter().all(|v| v.to_bits() == x[0].to_bits()) {
                steady |= 1 << i;
            }
            x
        });
        (ports.collect(), steady)
    }
}

fn check(def: &KernelDef, mode: u32) {
    let samples = SamplePool::default();
    let config = Config { mode, ..Default::default() };
    let make = |lane: usize| (def.make)(&MakeCtx { sample_rate: 48_000.0, lane, seed: 5, samples: &samples }, &config);
    let mut plain: Vec<Box<dyn Kernel>> = (0..BATCH).map(make).collect();
    let mut fast: Vec<Box<dyn Kernel>> = (0..BATCH).map(make).collect();
    let mut players: Vec<Player> = (0..BATCH)
        .map(|i| Player { rng: Rng::new(i as u64 + 99), level: def.inputs.iter().map(|p| p.default).collect() })
        .collect();
    let mut rng = Rng::new(3);
    let slack = ROUNDED.iter().find(|(k, _)| *k == def.kind).map_or(0.0, |(_, s)| *s);
    let mut worst = 0.0f32;
    for round in 0..600 {
        let n = [BLOCK, BLOCK, BLOCK, 17, 1, 34][round % 6];
        let count = 1 + (rng.unit() * BATCH as f32) as usize % BATCH;
        let (ins, steady): (Vec<Ports>, Vec<u32>) = players.iter_mut().map(|p| p.block(def, n)).unzip();
        let mut want = vec![vec![[7.0f32; BLOCK]; def.outputs.len()]; BATCH];
        let mut got = want.clone();
        for l in 0..count {
            let i: Vec<&[f32]> = ins[l].iter().map(|x| &x[..n]).collect();
            let mut o: Vec<&mut [f32]> = want[l].iter_mut().map(|x| &mut x[..n]).collect();
            plain[l].process(&i, &mut o);
        }
        // Which ones are together changes from call to call.
        if let Some(batch) = fast[0].batch()
            && round % 5 != 0
        {
            assert!(def.inputs.len() <= BATCH_INPUTS && def.outputs.len() <= BATCH_OUTPUTS, "{}", def.kind);
            let mut jobs: Vec<Job> = Vec::new();
            for (l, (kernel, got)) in fast.iter_mut().zip(&mut got).take(count).enumerate() {
                let mut job = Job {
                    kernel: kernel.as_mut(),
                    steady: steady[l],
                    inputs: [&[]; BATCH_INPUTS],
                    outputs: Default::default(),
                };
                job.inputs.iter_mut().zip(&ins[l]).for_each(|(i, x)| *i = &x[..n]);
                job.outputs.iter_mut().zip(got).for_each(|(o, x)| *o = &mut x[..n]);
                jobs.push(job);
            }
            batch(&mut jobs);
        } else {
            for l in 0..count {
                let i: Vec<&[f32]> = ins[l].iter().map(|x| &x[..n]).collect();
                let mut o: Vec<&mut [f32]> = got[l].iter_mut().map(|x| &mut x[..n]).collect();
                fast[l].process_steady(steady[l], &i, &mut o);
            }
        }
        for l in 0..count {
            for (p, name) in def.outputs.iter().enumerate() {
                for k in 0..n {
                    let (a, b) = (want[l][p][k], got[l][p][k]);
                    worst = worst.max((a - b).abs());
                    assert!(
                        a.to_bits() == b.to_bits() || (a - b).abs() <= slack * a.abs().max(1.0),
                        "{} mode {mode}: `{name}` of lane {l} is {b} instead of {a} in round {round}, frame {k} of {n}, steady {:b}",
                        def.kind, steady[l]
                    );
                }
            }
        }
    }
    if slack > 0.0 {
        println!("{} mode {mode}: {worst:e}", def.kind);
    }
}

#[test]
fn shortcuts_change_nothing() {
    for def in registry() {
        for mode in [0, 1, 4] {
            check(def, mode);
        }
    }
}
