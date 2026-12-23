//! A circuit nobody plays costs nothing, and nobody can tell.

mod support;

use innards_circuit::stock;
use support::{Bench, SR, peak};

fn seconds(t: f32) -> usize {
    (t * SR) as usize
}

/// A plucked note, or a drum stroke; the rest is silence.
fn note(category: &str, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| {
            let t = i as f32 / SR;
            if category == "Drum" {
                return if t < 0.002 { 1.0 } else { 0.0 };
            }
            if t > 0.5 { 0.0 } else { 0.5 * (-6.0 * t).exp() * (std::f32::consts::TAU * 110.0 * t).sin() }
        })
        .collect()
}

#[test]
fn circuits_rest_and_wake_unchanged() {
    for s in stock::all() {
        let phrase = note(s.category, seconds(0.7));
        let mut fresh = Bench::stock(s.key, 2);
        let before = fresh.run(&[&phrase], phrase.len()).swap_remove(0);
        // Everything dies away, except oscillators. Capacitors behind
        // megohms and diodes take their time.
        let mut waited = 0;
        while waited < 30 && !fresh.sim.at_rest() {
            fresh.run(&[], seconds(1.0));
            waited += 1;
        }
        println!("{:<18} rests after {waited} s", s.key);
        assert_eq!(fresh.sim.at_rest(), s.key != "cowbell", "{}", s.key);
        if s.key == "cowbell" {
            continue;
        }
        let steps = fresh.sim.newton_stats().steps;
        let silence = fresh.run(&[], seconds(1.0)).swap_remove(0);
        assert_eq!(fresh.sim.newton_stats().steps, steps, "{}", s.key);
        assert!(peak(&silence) < 1e-4, "{}", s.key);
        let after = fresh.run(&[&phrase], phrase.len()).swap_remove(0);
        let off = before.iter().zip(&after).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        println!("{:<18} differs by {off:.5} of {:.2}", s.key, peak(&before));
        assert!(off < 1e-6 + 0.02 * peak(&before), "{}: second note differs by {off}", s.key);
    }
}

#[test]
fn a_knob_wakes_it_up_and_oscillators_still_start_by_themselves() {
    let mut b = Bench::stock("transistor-ladder", 2);
    b.run(&[], seconds(3.0));
    assert!(b.sim.at_rest());
    b.set("Resonance", 1.0).set("Cutoff", 0.7);
    let y = b.run(&[], seconds(4.0)).swap_remove(0);
    assert!(!b.sim.at_rest());
    assert!(peak(&y[seconds(3.5)..]) > 0.1, "sings at {}", peak(&y[seconds(3.5)..]));
}

/// Next to one that never rests, because a whisper far below its own noise
/// keeps it awake: with the pots anywhere, also where an oscillation takes
/// its time to grow.
#[test]
fn no_oscillator_is_frozen_while_it_grows() {
    let all: Vec<&str> = stock::all().iter().map(|s| s.key).collect();
    let next = std::sync::Mutex::new(all.into_iter().enumerate());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let Some((i, key)) = next.lock().unwrap().next() else { return };
                    grows_all_the_same(key, i as u64 + 7);
                }
            });
        }
    });
}

fn grows_all_the_same(key: &str, mut seed: u64) {
    let mut unit = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 40) as f32 / 16_777_216.0
    };
    let whisper = vec![1e-20f32; seconds(1.0)];
    let pots: Vec<String> = Bench::stock(key, 1).pots();
    for _ in 0..if pots.is_empty() { 0 } else { 3 } {
        let (mut a, mut b) = (Bench::stock(key, 1), Bench::stock(key, 1));
        let mut at = Vec::new();
        for p in &pots {
            let v = [0.0, 1.0, unit(), unit(), 0.5 + unit() * 0.5][(unit() * 5.0) as usize];
            a.set(p, v);
            b.set(p, v);
            at.push(format!("{p} {v:.3}"));
        }
        let (mut x, mut y) = (0.0, 0.0);
        for _ in 0..8 {
            x = peak(&a.run(&[], whisper.len())[0]);
            y = peak(&b.run(&[&whisper], whisper.len())[0]);
        }
        assert!((x - y).abs() <= 1e-3 + 0.05 * y, "{key}: {x} instead of {y} with {}", at.join(", "));
    }
}
