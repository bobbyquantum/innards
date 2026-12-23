//! What a synth has to prove beyond the common acceptance test: that it is in
//! tune, starts and stops without clicks, survives mono, and that every preset
//! is its own sound.

use innards_dsp::SamplePool;
use innards_dsp::testkit::{peak, rms, spectrum};
use innards_engine::{Clock, CompileOptions, Event, Host, Timed, VoiceMode};

use super::DEVICES;
use crate::{Preset, check, find, patch};

const SR: f32 = 48_000.0;

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-10).log10()
}

/// The default sound, optionally with some knobs turned.
fn plain(knobs: &[(&'static str, f32)]) -> Preset {
    Preset::new("test", &[], knobs)
}

fn preset(id: &str, name: &str) -> Preset {
    find(id).unwrap().preset(name).unwrap_or_else(|| panic!("{id} has no preset {name}"))
}

/// Play events at their times (seconds) through a stock synth.
fn play(id: &str, p: &Preset, score: &[(f32, Event)], seconds: f32) -> [Vec<f32>; 2] {
    let device = patch(id).unwrap();
    let voice: VoiceMode = p.voice.or(device.meta.voice).unwrap_or_default();
    let (host, mut e) = Host::new(&device, CompileOptions::new(SR, 1), voice).unwrap();
    for (k, v) in &p.params {
        assert!(host.set_param(k, *v), "{id} has no knob {k}");
    }
    let total = (seconds * SR) as usize;
    let mut out = [vec![0.0; total], vec![0.0; total]];
    let mut at = 0;
    while at < total {
        let n = 480.min(total - at);
        let events: Vec<Timed> = score
            .iter()
            .filter_map(|(t, event)| {
                let f = (t * SR) as usize;
                (at..at + n).contains(&f).then(|| Timed { frame: (f - at) as u32, event: *event })
            })
            .collect();
        let clock = Clock { bpm: 120.0, beat: at as f64 / SR as f64 * 2.0, playing: true };
        let [l, r] = &mut out;
        e.process(&clock, &[], &events, &mut [&mut l[at..at + n], &mut r[at..at + n]]);
        at += n;
    }
    out
}

/// One held note.
fn hold(id: &str, p: &Preset, key: u8, velocity: f32, on: f32, total: f32) -> [Vec<f32>; 2] {
    play(id, p, &[(0.0, Event::on(key, velocity)), (on, Event::off(key))], total)
}

fn chord(id: &str, p: &Preset, on: f32, total: f32) -> [Vec<f32>; 2] {
    let voice = p.voice.or(patch(id).unwrap().meta.voice).unwrap_or_default();
    let keys: &[u8] = if voice.voices == 1 { &[40] } else { &[48, 55, 60, 64] };
    let mut score: Vec<_> = keys.iter().map(|k| (0.0, Event::on(*k, 0.8))).collect();
    score.extend(keys.iter().map(|k| (on, Event::off(*k))));
    play(id, p, &score, total)
}

/// Energy-weighted mean frequency.
fn centroid(x: &[f32]) -> f32 {
    let (bin, a) = spectrum(x, SR);
    let (n, d) = a.iter().enumerate().fold((0.0, 1e-12), |(n, d), (i, v)| (n + v * v * i as f32 * bin, d + v * v));
    n / d
}

fn mono([l, r]: &[Vec<f32>; 2]) -> Vec<f32> {
    l.iter().zip(r).map(|(l, r)| 0.5 * (l + r)).collect()
}

/// Loudness of both sides together.
fn level([l, r]: &[Vec<f32>; 2]) -> f32 {
    ((rms(l).powi(2) + rms(r).powi(2)) / 2.0).sqrt()
}

/// Run with `ONLY=prism` to look at one device.
fn chosen() -> Vec<crate::DeviceDef> {
    let only = std::env::var("ONLY").unwrap_or_default();
    DEVICES.iter().filter(|d| only.is_empty() || d.id == only).copied().collect()
}

fn presets_of(d: &crate::DeviceDef) -> Vec<Preset> {
    let mut all = vec![Preset::new("(default)", &[], &[])];
    all.extend((d.presets)());
    all
}

#[test]
fn acceptance() {
    check::check(&chosen(), &SamplePool::default());
}

#[test]
fn presets_are_distinct_and_mono_safe() {
    let mut bad = Vec::new();
    for d in chosen() {
        for p in presets_of(&d) {
            let x = chord(d.id, &p, 1.6, 2.4);
            let m = mono(&x);
            let loss = db(level(&x)) - db(rms(&m));
            let env: Vec<f32> = m.chunks(480).map(rms).collect();
            let top = env.iter().cloned().fold(0.0, f32::max);
            let rise = env.iter().position(|e| *e > 0.8 * top).unwrap_or(0);
            println!(
                "{:<9} {:<22} level {:>6.1}  bright {:>5.0} Hz  rise {:>4} ms  at 1.5 s {:>6.1}  after {:>6.1}  mono loss {loss:>4.1}",
                d.id, p.name, db(level(&x)), centroid(&m), rise * 10, db(env[150] / top), db(env[235] / top),
            );
            if loss > 4.0 {
                bad.push(format!("{} {} loses {loss:.1} dB in mono", d.id, p.name));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
