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
