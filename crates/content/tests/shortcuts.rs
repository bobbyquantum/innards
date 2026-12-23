//! Every stock device twice: with all shortcuts the engine takes (resting
//! signals, side by side, notes and circuits at rest), and computed the long
//! way. Knobs, notes, pauses and edits come at random, and the sound has to
//! be the same.
//!
//! In a pause a knob moves at least every two seconds, so nothing falls
//! asleep as a whole. What runs freely in a device (an LFO, noise) stands
//! still while it sleeps and goes on from another place than the long way,
//! which nobody can call wrong. Waking up is tested in the engine.

use std::sync::Arc;

use innards_content::factory;
use innards_devices::DeviceDef;
use innards_dsp::{Rng, SamplePool};
use innards_engine::{Clock, CompileOptions, Engine, Event, Host, NodeKind, ParamSpec, Patch, Prim, Timed};

const SR: f32 = 48_000.0;
const N: usize = 512;

fn knobs(p: &Patch, out: &mut Vec<ParamSpec>) {
    for n in &p.nodes {
        match &n.kind {
            NodeKind::Prim(Prim::Param(s)) if !out.iter().any(|o| o.name == s.name) => out.push(s.clone()),
            NodeKind::Sub(c) => knobs(c, out),
            _ => {}
        }
    }
}

struct Pair {
    hosts: [Host; 2],
    engines: [Engine; 2],
}

impl Pair {
    fn new(p: &Patch) -> Self {
        let mut names = Vec::new();
        factory::mentioned(p, &mut names);
        let mut opts = CompileOptions::new(SR, 1);
        let mut pool = SamplePool::default();
        for n in names {
            if let Some(s) = factory::get(&n) {
                pool.insert(n, s);
            }
        }
        opts.samples = pool;
        let make = || Host::new(p, opts.clone(), p.meta.voice.unwrap_or_default()).expect("compiles");
        let ((h1, e1), (h2, mut e2)) = (make(), make());
        e2.take_no_shortcuts();
        Self { hosts: [h1, h2], engines: [e1, e2] }
    }
}

/// How far the short way strays from the long one, in dB below the loudest
/// sound so far, and when.
fn stray(def: &DeviceDef, seed: u64, seconds: f32) -> (f32, f32) {
    let patch = innards_devices::patch(def.id).expect("a stock device");
    let mut specs = Vec::new();
    knobs(&patch, &mut specs);
    let mut x = Pair::new(&patch);
    let mut rng = Rng::new(seed);
    let mut dice = |n: usize| (rng.unit() * n as f32) as usize % n;
    let effect = def.is_effect();
    let (mut playing, mut held) = (true, Vec::<u8>::new());
    let (mut top, mut worst, mut when) = (1e-3f32, 0.0f32, 0.0);
    let mut noise = Rng::new(seed + 1);
    let (mut beat, mut still) = (0.0, 0);
    for step in 0..(seconds * SR) as usize / N {
        let t = step as f32 * N as f32 / SR;
        // A second of sound, then seven where little or nothing comes in.
        let busy = t % 8.0 < 1.0;
        let mut events = Vec::new();
        if !effect && busy && dice(12) == 0 {
            let key = [36, 38, 42, 46, 48, 55, 60, 64, 67][dice(9)];
            held.push(key);
            events.push(Timed { frame: dice(N) as u32, event: Event::on(key, 0.2 + 0.1 * dice(8) as f32) });
        } else if !held.is_empty() && (!busy || dice(20) == 0) {
            events.push(Timed { frame: dice(N) as u32, event: Event::off(held.remove(0)) });
        }
        still += 1;
        if (dice(if busy { 20 } else { 200 }) == 0 || still > 2 * SR as usize / N) && !specs.is_empty() {
            still = 0;
            let s = &specs[dice(specs.len())];
            let to = [s.min, s.max, s.default, s.default, s.from_unit(0.001 * dice(1000) as f32)][dice(5)];
            for h in &x.hosts {
                h.set_param(&s.name, to);
            }
        }
        if dice(400) == 0 {
            playing = !playing;
        }
        if dice(300) == 0 {
            // An edit that changes nothing one could hear.
            let mut p = (*patch).clone();
            p.name = format!("v{step}");
            for h in &mut x.hosts {
                h.load(&Arc::new(p.clone())).expect("compiles");
            }
        }
        let mut input = [[0.0f32; N]; 2];
        if effect && busy {
            let [l, r] = &mut input;
            for (i, (l, r)) in l.iter_mut().zip(r).enumerate() {
                let k = (step * N + i) as f32;
                let tone = (k * 0.031).sin() * 0.4 * (1.0 - (k % 12_000.0) / 12_000.0);
                *l = tone + noise.bipolar() * 0.05;
                *r = tone + noise.bipolar() * 0.05;
            }
        }
        let ins: [&[f32]; 4] = [&input[0], &input[1], &input[0], &input[1]];
        let clock = Clock { bpm: 120.0, beat, playing };
        beat += N as f64 / SR as f64 * 2.0;
        let mut out = [[[0.0f32; N]; 2]; 2];
        for (e, o) in x.engines.iter_mut().zip(&mut out) {
            let [l, r] = o;
            e.process(&clock, &ins[..patch.inputs.len().min(4)], &events, &mut [l, r]);
        }
        for h in &x.hosts {
            h.collect_garbage();
        }
        let [short, long] = &out;
        for (a, b) in short.iter().flatten().zip(long.iter().flatten()) {
            top = top.max(b.abs());
            if (a - b).abs() > worst {
                (worst, when) = ((a - b).abs(), t);
            }
        }
    }
    (20.0 * (worst.max(1e-9) / top).log10(), when)
}

#[test]
fn shortcuts_change_nothing_whatever_happens() {
    // A look for new trouble: `SEEDS=20 SECONDS=60 cargo test ...`.
    let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|x| x.parse().ok()).unwrap_or(or);
    let (seeds, seconds) = (number("SEEDS", 1), number("SECONDS", 9) as f32);
    let next = std::sync::Mutex::new(innards_devices::devices());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let Some(d) = next.lock().unwrap().next() else { return };
                    // It decides which note it hears, and between two of them
                    // the last bit of a number can tip the scales.
                    let most = if d.id == "tune" { -15.0 } else { -60.0 };
                    for seed in 1..=seeds {
                        let (db, t) = stray(d, seed, seconds);
                        assert!(db < most, "{} (seed {seed}) strays by {db:.1} dB at {t:.2} s", d.id);
                    }
                }
            });
        }
    });
}
