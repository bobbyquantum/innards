//! Every stock device with its knobs at the ends of their ranges, thrown
//! about while it plays: it may sound awful, but it stays finite and is fine
//! again once the knobs are back.

use std::sync::Arc;

use innards_content::factory;
use innards_dsp::{Rng, Sample};
use innards_song::*;

const SR: f32 = 48_000.0;

fn run(a: &mut AudioSide, seconds: f32) -> f32 {
    let (mut l, mut r) = ([0.0f32; 512], [0.0f32; 512]);
    let (mut sum, n) = (0.0f64, (seconds * SR) as usize / 512);
    for _ in 0..n {
        a.process(&mut l, &mut r);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
        sum += l.iter().chain(&r).map(|x| (x * x) as f64).sum::<f64>();
    }
    (sum / (n * 1024) as f64).sqrt() as f32
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// Loud chords, or a loud track to work on.
fn song(def: &innards_devices::DeviceDef) -> (Project, u64) {
    let mut p = Project::new(def.id, 120.0);
    let patch = innards_devices::patch(def.id).unwrap();
    let device;
    if def.is_effect() {
        let t = p.add_track("a", TrackKind::Audio, 0.0);
        let mut rng = Rng::new(3);
        let noisy = |i: usize| (i as f32 * 0.03).sin() * 0.5 * (1.0 - (i % 12_000) as f32 / 12_000.0);
        let x: Vec<f32> = (0..96_000).map(|i| noisy(i) + rng.bipolar() * 0.05).collect();
        p.samples.insert("x", Arc::new(Sample::mono("x", SR, x)));
        let id = p.fresh_id();
        let audio = AudioClip { sample: "x".into(), ..Default::default() };
        let c = Clip { id, len: 4 * PPQ, loop_len: Some(4 * PPQ), content: Content::Audio(audio), ..Default::default() };
        p.track_mut(t).unwrap().clips.push(Arc::new(c));
        device = p.add_insert(t, &patch);
        if patch.inputs.len() > 2 {
            p.device_mut(device).unwrap().sidechain = Some(t);
        }
    } else {
        let t = p.add_track("a", TrackKind::Instrument, 0.0);
        device = p.set_instrument(t, &patch);
        let keys = [36, 38, 42, 48, 60, 64, 67, 72];
        let note = |i: usize| Note::new(i as f64 * 0.25, 0.4, keys[i % keys.len()], 1.0).lyric("la");
        p.add_notes(t, 0, 4 * PPQ, "", (0..16).map(note).collect());
    }
    (p.loop_on, p.loop_range) = (true, (0, 4 * PPQ));
    factory::fill(&mut p);
    (p, device)
}

#[test]
fn devices_survive_their_own_knobs() {
    let mut worst = Vec::new();
    for def in innards_devices::devices() {
        let (mut p, device) = song(def);
        let normal = p.device_mut(device).unwrap().params.clone();
        let (mut s, mut a) = Studio::new(SR, 0);
        s.sync(&p);
        assert_eq!(s.error(device), None, "{}", def.id);
        s.play();
        run(&mut a, 1.0);
        let before = run(&mut a, 2.0);
        let specs = p.device(device).unwrap().1.param_specs();
        let mut rng = Rng::new(7);
        for round in 0..24 {
            // What the denoiser learns, it is meant to remember.
            for spec in specs.iter().filter(|s| s.name != "learn") {
                let v = match round {
                    0..4 => spec.max,
                    4..8 => spec.min,
                    8..20 => [spec.min, spec.max][(rng.bipolar() > 0.0) as usize],
                    _ => spec.from_unit(rng.bipolar() * 0.5 + 0.5),
                };
                p.device_mut(device).unwrap().params.insert(spec.name.clone(), v);
            }
            s.sync(&p);
            run(&mut a, 0.12);
        }
        p.device_mut(device).unwrap().params = normal;
        s.sync(&p);
        // Long reverbs take their time to forget.
        let mut after = 0.0;
        let back = (0..9).any(|_| {
            after = run(&mut a, 2.0);
            after > 1e-5 && (db(after) - db(before)).abs() < 3.0
        });
        if !back {
            worst.push(format!("{}: {:.1} dB before, {:.1} dB after", def.id, db(before), db(after)));
        }
    }
    assert!(worst.is_empty(), "{}", worst.join("\n"));
}
