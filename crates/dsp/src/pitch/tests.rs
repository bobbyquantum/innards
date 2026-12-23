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

#[test]
fn shifters_first_look() {
    let n = 48_000;
    let x: Vec<f32> = (0..n).map(|i| [220.0f32, 277.2, 329.6].iter().map(|f| 0.2 * crate::math::sin2pi((*f as f64 * i as f64 / 48e3).fract() as f32)).sum()).collect();
    for st in [-24.0f32, -12.0, -5.0, -0.5, 0.0, 0.3, 3.0, 7.0, 12.0, 24.0] {
        let mut k = build("pitch.shift");
        let y = run("pitch.shift", k.as_mut(), &[("left", &x), ("right", &x), ("shift", &[st])], n);
        let r = (st / 12.0).exp2();
        let y = &y[0][12_000..12_000 + 32_768];
        let t: Vec<f32> = [220.0f32, 277.2, 329.6].iter().map(|f| tone(y, f * r, SR)).collect();
        let all = rms(y).powi(2);
        let good: f32 = t.iter().map(|a| a * a / 2.0).sum();
        println!("{st}: {t:.3?} junk {:.1} dB", 10.0 * ((all - good).max(1e-12) / good).log10());
    }
    let mut k = build("octaver");
    let y = run("octaver", k.as_mut(), &[("in", &x)], n);
    let mut k = build("octaver");
    let s1 = run("octaver", k.as_mut(), &[("in", &sine(300.0, 0.5, SR, n))], n);
    println!("single {:.3} {:.3} {:.3}", tone(&s1[1][12000..], 150.0, SR), tone(&s1[2][12000..], 75.0, SR), tone(&s1[3][12000..], 600.0, SR));
    for (o, r) in [(1, 0.5), (2, 0.25), (3, 2.0)] {
        let y = &y[o][12_000..12_000 + 32_768];
        let t: Vec<f32> = [220.0f32, 277.2, 329.6].iter().map(|f| tone(y, f * r, SR)).collect();
        let good: f32 = t.iter().map(|a| a * a / 2.0).sum();
        println!("oct {r}: {t:.3?} junk {:.1}", 10.0 * ((rms(y).powi(2) - good).max(1e-12) / good).log10());
    }
    for f in [40.0, 100.0, 1000.0, 10_000.0, 18_000.0] {
        let x = sine(f, 0.5, SR, n);
        let mut k = build("freqshift");
        let y = run("freqshift", k.as_mut(), &[("in", &x), ("shift", &[23.0])], n);
        for o in 0..2 {
            let y = &y[o][12_000..];
            println!("fs {f} out{o}: up {:.4} down {:.6} carrier {:.6}", tone(y, f + 23.0, SR), tone(y, f - 23.0, SR), tone(y, f, SR));
        }
    }
}
