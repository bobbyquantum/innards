use super::sing::{AH, EE, Sound, Take, sing};
use super::tracker::Tracker;
use crate::math::hz_to_note;
use crate::testkit::*;
use crate::{Config, SamplePool};

const SR: f32 = 48_000.0;

fn vibrato(note: f32, t: f32) -> f32 {
    note + 0.5 * (t * 5.5 * std::f32::consts::TAU).sin()
}

/// Two sung notes with vibrato and drift, an "s" between them, then silence.
fn phrase(low: f32, formants: &[(f32, f32)]) -> Take {
    sing(SR, 2.4, formants, |t| match t {
        t if t < 0.1 => Sound::Silence,
        t if t < 1.0 => Sound::Voice(vibrato(low + 0.3 * t, t)),
        t if t < 1.15 => Sound::Hiss,
        t if t < 2.0 => Sound::Voice(vibrato(low + 5.0 - 0.4 * t, t)),
        _ => Sound::Silence,
    })
}

fn build(kind: &str) -> Box<dyn crate::Kernel> {
    make(kind, &Config::default(), SR, &SamplePool::default())
}

/// Cents between a tracked note track (delayed by `lag`) and the truth.
fn errors(note: &[f32], voiced: &[f32], truth: &[f32], lag: usize) -> (Vec<f32>, f32) {
    let mut err = vec![];
    let (mut sung, mut hits) = (0, 0);
    for i in 0..truth.len() - lag {
        let steady = truth[i] > 0.0 && truth[i.saturating_sub(1800)] > 0.0 && truth.get(i + 1800).is_some_and(|x| *x > 0.0);
        if !steady {
            continue;
        }
        sung += 1;
        if voiced[i + lag] > 0.5 {
            hits += 1;
            err.push((note[i + lag] - truth[i]) * 100.0);
        }
    }
    (err, hits as f32 / sung.max(1) as f32)
}

#[test]
fn tracker_follows_singing() {
    for (low, vowel) in [(40.0, AH), (48.0, AH), (48.0, EE), (60.0, EE), (60.0, AH), (72.0, AH), (76.0, EE)] {
        let take = phrase(low, vowel);
        let mut t = Tracker::new(SR, 65.0, 1100.0);
        let (mut note, mut voiced) = (vec![], vec![]);
        for x in &take.audio {
            t.push(*x);
            // Without the frame-rate staircase: look the time up.
            let f = t.at((note.len() as f64) - t.lag() - t.hop() as f64);
            note.push(f.note);
            voiced.push(f.voiced as u8 as f32);
        }
        let lag = t.lag() as usize + t.hop();
        let (err, found) = errors(&note, &voiced, &take.note, lag);
        let worst = err.iter().fold(0.0f32, |m, e| m.max(e.abs()));
        let mean = err.iter().map(|e| e.abs()).sum::<f32>() / err.len() as f32;
        println!("note {low}: mean {mean:.2} worst {worst:.2} cents, voiced {found:.3}, lag {lag}");
        let quiet = voiced[lag + 96_000 + 4000..].iter().filter(|v| **v > 0.5).count();
        let hiss = voiced[lag + 50_500..lag + 53_500].iter().filter(|v| **v > 0.5).count();
        println!("   false voicing: silence {quiet}, hiss {hiss}");
        assert!(worst < 10.0 && found > 0.995 && quiet == 0 && hiss == 0);
    }
}

#[test]
fn autotune_first_look() {
    for low in [45.0, 60.0, 69.0] {
        let take = phrase(low, AH);
        let mut k = build("autotune");
        let out = run(
            "autotune",
            k.as_mut(),
            &[("left", &take.audio), ("right", &take.audio), ("speed", &[0.0]), ("humanize", &[0.0])],
            take.audio.len(),
        );
        for at in [0.3, 0.5, 0.7, 1.4, 1.6, 1.8] {
            let a = (at * SR) as usize;
            let p = hz_to_note(pitch(&out[0][a..a + 4096], SR, 70.0, 900.0));
            print!("{:.1}->{p:.3} ", take.note[a]);
        }
        println!();
    }
}
