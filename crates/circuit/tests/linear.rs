//! Circuits without distortion must match the theory.

mod support;

use support::{Bench, log_freqs, theory};

/// Worst disagreement with theory in dB over the given frequencies.
fn error(b: &mut Bench, out: usize, amp: f32, freqs: &[f32]) -> f32 {
    let measured = b.response(out, amp, freqs);
    let mut worst = 0.0f32;
    for (hz, got) in freqs.iter().zip(measured) {
        let want = theory::gain_db(&b.circuit, |p| b.at(p) as f64, out, *hz as f64) as f32;
        // Deep in a stop-band only the order of magnitude counts.
        let weight = if want < -60.0 { 0.1 } else { 1.0 };
        worst = worst.max((got - want).abs() * weight);
    }
    worst
}

/// `skip` names pots to leave alone.
fn check(key: &str, os: u32, out: usize, amp: f32, top: f32, tolerance: f32, skip: &str) {
    let freqs = log_freqs(30.0, top, 14);
    let pots = Bench::stock(key, os).pots();
    let mut worst = 0.0f32;
    for setting in [0.0, 0.3, 0.5, 0.8, 1.0] {
        for pot in pots.iter().filter(|p| *p != skip) {
            let mut b = Bench::stock(key, os);
            b.set(pot, setting);
            let e = error(&mut b, out, amp, &freqs);
            assert!(e < tolerance, "{key}: {e} dB off with {pot} at {setting}");
            worst = worst.max(e);
        }
    }
    println!("{key} at {os}x: within {worst:.3} dB of theory up to {top} Hz");
}

#[test]
fn passive_circuits_match_theory() {
    for key in ["rc-lowpass", "rc-highpass", "tone-stack"] {
        // The bilinear transform squeezes the top octaves; oversampling
        // moves them out of the way.
        check(key, 1, 0, 0.5, 3_000.0, 0.15, "");
        check(key, 4, 0, 0.5, 12_000.0, 0.15, "");
    }
    check("lc-resonator", 4, 0, 0.2, 12_000.0, 0.5, "");
}

#[test]
fn active_filters_match_theory() {
    for out in 0..3 {
        check("state-variable", 4, out, 0.001, 10_000.0, 0.3, "");
    }
    // Its resonance oscillates when turned up.
    check("screaming-filter", 4, 0, 0.001, 10_000.0, 0.3, "Resonance");
}
