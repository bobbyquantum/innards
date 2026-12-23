//! What every factory circuit costs and does:
//! `cargo run --release -p innards-circuit --example report [-- KEY…]`.

use std::time::Instant;

use innards_circuit::{CircuitSim, stock};

const SR: f32 = 48_000.0;
const BLOCK: usize = 64;

struct Run {
    cpu: f64,
    peak_in: f32,
    peak_out: f32,
    iterations: f64,
    worst: u32,
    trouble: u64,
}

/// Ten seconds of a decaying two-note phrase, or trigger pulses for drums.
fn excitation(drum: bool, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let t = i as f32 / SR;
            if drum {
                return if t % 0.5 < 0.002 { 1.0 } else { 0.0 };
            }
            let env = (-(t % 0.5) * 5.0).exp();
            let w = std::f32::consts::TAU * t;
            env * 0.5 * ((w * 110.0).sin() + (w * 164.8).sin())
        })
        .collect()
}

fn run(s: &stock::StockCircuit, os: u32, wobble: bool) -> Run {
    let mut sim = CircuitSim::new(&s.circuit, SR, os).expect(s.key);
    let ports = s.circuit.inputs();
    let n = 10 * SR as usize / BLOCK * BLOCK;
    let x = excitation(s.category == "Drum", n);
    let mut outs = vec![vec![0.0f32; BLOCK]; s.circuit.outputs().len()];
    let mut held: Vec<Vec<f32>> = ports.iter().map(|p| vec![p.default; BLOCK]).collect();
    let mut first_pot = ports.iter().position(|p| p.min >= 0.0);
    if !wobble {
        first_pot = None;
    }
    let mut peak_out = 0.0f32;
    // Other programs steal time: the quickest half second counts.
    let mut quickest = f64::MAX;
    let mut start = Instant::now();
    for at in (0..n).step_by(BLOCK) {
        if let Some(p) = first_pot {
            for (i, v) in held[p].iter_mut().enumerate() {
                *v = 0.5 + 0.4 * (std::f32::consts::TAU * 5.0 * (at + i) as f32 / SR).sin();
            }
        }
        let ins: Vec<&[f32]> = ports
            .iter()
            .zip(&held)
            .map(|(p, h)| if p.min < 0.0 { &x[at..at + BLOCK] } else { h.as_slice() })
            .collect();
        let mut o: Vec<&mut [f32]> = outs.iter_mut().map(|v| v.as_mut_slice()).collect();
        sim.process(&ins, &mut o);
        peak_out = outs[0].iter().fold(peak_out, |m, v| m.max(v.abs()));
        if (at + BLOCK).is_multiple_of(SR as usize / 2) {
            quickest = quickest.min(start.elapsed().as_secs_f64());
            start = Instant::now();
        }
    }
    let stats = sim.newton_stats();
    Run {
        cpu: quickest * 200.0,
        peak_in: x.iter().fold(0.0, |m, v| m.max(v.abs())),
        peak_out,
        iterations: stats.average(),
        worst: stats.worst,
        trouble: stats.unconverged + stats.recoveries,
    }
}

fn main() {
    let only: Vec<String> = std::env::args().skip(1).collect();
    println!(
        "{:<22} {:>5} {:>4} {:>7} {:>7} {:>8} {:>6} {:>6} {:>6} {:>5} {:>4}",
        "circuit", "parts", "nl", "cpu 1x", "cpu 2x", "2x+knob", "in", "out", "iter", "worst", "bad"
    );
    for s in stock::all() {
        if !only.is_empty() && !only.iter().any(|k| k == s.key) {
            continue;
        }
        let sim = CircuitSim::new(&s.circuit, SR, 1).expect(s.key);
        let (one, two, knob) = (run(&s, 1, false), run(&s, 2, false), run(&s, 2, true));
        println!(
            "{:<22} {:>5} {:>4} {:>6.2}% {:>6.2}% {:>7.2}% {:>6.2} {:>6.2} {:>6.2} {:>5} {:>4}",
            s.key,
            s.circuit.parts.len(),
            sim.nonlinear_ports(),
            one.cpu,
            two.cpu,
            knob.cpu,
            two.peak_in,
            two.peak_out,
            two.iterations,
            two.worst,
            two.trouble + knob.trouble,
        );
    }
}
