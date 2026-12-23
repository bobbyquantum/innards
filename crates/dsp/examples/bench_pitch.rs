//! CPU cost of the pitch and spectral kernels: average and worst 64-frame
//! block, in percent of one core at 48 kHz.
//!
//! `cargo run --release -p innards-dsp --example bench_pitch`

use innards_dsp::pitch::sing::{AH, Sound, sing};
use innards_dsp::testkit::make;
use innards_dsp::{BLOCK, Config, Sample, SamplePool, find, pitch};
use std::time::Instant;

const SR: f32 = 48_000.0;
/// Every block is timed this often and the fastest taken, so other programs
/// don't show up as spikes.
const PASSES: usize = 9;

fn main() {
    // A low voice is the hard case for the pitch-synchronous kernels.
    let voice = sing(SR, 6.0, AH, |t| match t {
        t if t % 2.0 < 1.6 => Sound::Voice(45.0 + 5.0 * (t * 0.7).sin() + 0.4 * (t * 34.0).sin()),
        t if t % 2.0 < 1.8 => Sound::Hiss,
        _ => Sound::Silence,
    })
    .audio;
    println!(
        "{:<18}{:>9}{:>9}{:>12}",
        "kernel", "avg %", "worst %", "latency ms"
    );
    for (kind, mode, inputs) in [
        ("autotune", 0, &[("speed", 0.0)][..]),
        (
            "autotune",
            0,
            &[("speed", 0.0), ("transpose", 12.0), ("formant", 3.0)],
        ),
        ("autotune", 1, &[]),
        ("harmony", 0, &[]),
        ("pitch.track", 0, &[]),
        ("pitch.shift", 0, &[]),
        ("pitch.shift", 0, &[("shift", 5.0), ("keep formants", 1.0)]),
        ("pitch.shift", 1, &[]),
        ("pitch.shift", 2, &[]),
        ("octaver", 0, &[]),
        ("freqshift", 0, &[]),
        ("vocoder", 0, &[("formant", 3.0)]),
        ("spectral.freeze", 0, &[("freeze", 1.0)]),
        ("spectral.blur", 0, &[("spread", 100.0)]),
        ("spectral.gate", 0, &[]),
        ("spectral.shift", 0, &[("tilt", 3.0)]),
        ("morph", 0, &[("partials", 0.5)]),
        ("robot", 0, &[]),
    ] {
        kernel(kind, mode, inputs, &voice);
    }
    let clip = Sample::stereo("clip", SR, voice.clone(), voice.clone());
    let seconds = clip.seconds() as f64;
    let t = Instant::now();
    std::hint::black_box(pitch::stretch(&clip, 1.3, 2.0));
    println!(
        "stretch: {:.0}x real time (stereo)",
        seconds / t.elapsed().as_secs_f64()
    );
    let t = Instant::now();
    std::hint::black_box(pitch::track_pitch(&voice, SR));
    println!(
        "track_pitch: {:.0}x real time",
        seconds / t.elapsed().as_secs_f64()
    );
}

fn kernel(kind: &str, mode: u32, set: &[(&str, f32)], voice: &[f32]) {
    let Some(def) = find(kind) else { return };
    let config = Config {
        mode,
        ..Config::default()
    };
    let blocks = voice.len() / BLOCK;
    let mut best = vec![f64::MAX; blocks];
    let mut latency = 0;
    let constants: Vec<Vec<f32>> = def
        .inputs
        .iter()
        .map(|p| {
            let v = set
                .iter()
                .find(|s| s.0 == p.name)
                .map_or(p.default, |s| s.1);
            vec![v; BLOCK]
        })
        .collect();
    // Audio inputs are the ones declared −1..1 with a default of 0.
    let audio: Vec<bool> = def
        .inputs
        .iter()
        .map(|p| p.min == -1.0 && p.max == 1.0)
        .collect();
    let mut outs = vec![vec![0.0f32; BLOCK]; def.outputs.len()];
    for _ in 0..PASSES {
        let mut k = make(kind, &config, SR, &SamplePool::default());
        latency = k.latency();
        for (b, best) in best.iter_mut().enumerate() {
            let x = &voice[b * BLOCK..(b + 1) * BLOCK];
            let ins: Vec<&[f32]> = constants
                .iter()
                .zip(&audio)
                .map(|(c, a)| if *a { x } else { c.as_slice() })
                .collect();
            let mut or: Vec<&mut [f32]> = outs.iter_mut().map(|o| o.as_mut_slice()).collect();
            let t = Instant::now();
            k.process(&ins, &mut or);
            *best = best.min(t.elapsed().as_secs_f64());
        }
    }
    let budget = BLOCK as f64 / SR as f64;
    let avg = best.iter().sum::<f64>() / blocks as f64 / budget * 100.0;
    let worst = best.iter().fold(0.0f64, |m, t| m.max(*t)) / budget * 100.0;
    let name = if mode == 0 {
        kind.to_string()
    } else {
        format!("{kind} m{mode}")
    };
    println!(
        "{name:<18}{avg:>9.2}{worst:>9.2}{:>12.1}",
        latency as f32 / SR * 1e3
    );
}
