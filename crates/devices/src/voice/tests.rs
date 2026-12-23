//! A producer's checklist, measured: is the vowel on the beat, are the words
//! there, does the s hurt, does the voice cut through, is it even.

use innards_dsp::singer::{PRESETS, assign, intern};
use innards_dsp::testkit::{peak, pitch, rms, spectrum};
use innards_dsp::{SamplePool, math};
use innards_engine::{Clock, CompileOptions, Event, Host, Timed, VoiceMode};

use super::DEVICES;
use crate::{check, find, patch};

const SR: f32 = 48_000.0;
const BPM: f32 = 120.0;

/// A note to sing: start and length in seconds, key, velocity, lyric.
type N<'a> = (f64, f64, u8, f32, &'a str);

struct Take {
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Take {
    fn mono(&self) -> Vec<f32> {
        self.left.iter().zip(&self.right).map(|(l, r)| 0.5 * (l + r)).collect()
    }
}

/// Play notes through a device as the mixer would, its latency taken out.
/// Notes starting together share the words of the first.
fn perform(id: &str, preset: &str, knobs: &[(&str, f32)], notes: &[N], seconds: f64) -> Take {
    let p = patch(id).unwrap_or_else(|| panic!("no device {id}"));
    let pr = (!preset.is_empty()).then(|| find(id).unwrap().preset(preset).unwrap_or_else(|| panic!("no preset {preset}")));
    let voice: VoiceMode = pr.as_ref().and_then(|p| p.voice).or(p.meta.voice).unwrap_or_default();
    let (host, mut engine) = Host::new(&p, CompileOptions::new(SR, 1), voice).expect(id);
    for (k, v) in pr.iter().flat_map(|p| p.params.iter()).chain(knobs) {
        assert!(host.set_param(k, *v), "{id} has no knob `{k}`");
    }
    let mut starts: Vec<(f64, &str)> = Vec::new();
    for n in notes {
        if starts.last().is_none_or(|s| s.0 != n.0) {
            starts.push((n.0, n.4));
        }
    }
    let ids: Vec<u32> = assign(&starts.iter().map(|s| s.1).collect::<Vec<_>>()).iter().map(intern).collect();
    let at = |t: f64| (t * SR as f64).round() as usize;
    // At equal times keys go up before others come down.
    let mut events: Vec<(usize, u8, Event)> = Vec::new();
    for n in notes {
        let k = starts.iter().position(|s| s.0 == n.0).unwrap();
        let syllable = if starts[k].1.is_empty() { 0 } else { ids[k] };
        events.push((at(n.0), 1, Event::NoteOn { key: n.2, velocity: n.3, syllable, slide: false }));
        events.push((at(n.0 + n.1), 0, Event::off(n.2)));
    }
    events.sort_by_key(|e| (e.0, e.1));
    let late = host.latency();
    let total = at(seconds) + late;
    let (mut left, mut right) = (vec![0.0; total], vec![0.0; total]);
    for from in (0..total).step_by(480) {
        let to = (from + 480).min(total);
        let now: Vec<Timed> = events
            .iter()
            .filter(|e| (from..to).contains(&e.0))
            .map(|e| Timed { frame: (e.0 - from) as u32, event: e.2 })
            .collect();
        let clock = Clock { bpm: BPM, beat: from as f64 / SR as f64 * BPM as f64 / 60.0, playing: true };
        engine.process(&clock, &[], &now, &mut [&mut left[from..to], &mut right[from..to]]);
    }
    Take { left: left[late..].to_vec(), right: right[late..].to_vec() }
}

fn part(x: &[f32], from: f64, to: f64) -> &[f32] {
    let at = |t: f64| ((t * SR as f64) as usize).min(x.len());
    &x[at(from)..at(to)]
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// Loudness of a band in dBFS RMS.
fn band(x: &[f32], from: f32, to: f32) -> f32 {
    const W: usize = 2048;
    let mut e = 0.0;
    let mut n = 0;
    for w in x.windows(W).step_by(W / 2) {
        let (bin, s) = spectrum(w, SR);
        e += s.iter().enumerate().filter(|(i, _)| (from..to).contains(&(*i as f32 * bin))).map(|(_, a)| a * a).sum::<f32>();
        n += 1;
    }
    10.0 * (e / n.max(1) as f32 + 1e-18).log10()
}

const LINE: [N; 9] = [
    (0.5, 0.42, 58, 0.8, "sil-"),
    (0.92, 0.42, 60, 0.8, "ver"),
    (1.34, 0.42, 62, 0.8, "stars"),
    (1.76, 0.42, 60, 0.8, "keep"),
    (2.18, 0.42, 58, 0.8, "shi-"),
    (2.6, 0.42, 57, 0.8, "ning"),
    (3.02, 0.42, 58, 0.8, "on"),
    (3.44, 0.42, 60, 0.8, "the"),
    (3.86, 0.9, 58, 0.8, "sea"),
];

#[test]
fn every_preset_passes_the_check() {
    check::check(DEVICES, &SamplePool::default());
}

/// The numbers a mixing engineer would look at.
fn sheet(id: &str, preset: &str, knobs: &[(&str, f32)]) -> String {
    let t = perform(id, preset, knobs, &LINE, 6.0);
    let x = t.mono();
    let (held, s, phrase) = (part(&x, 4.0, 4.7), part(&x, 1.22, 1.30), part(&x, 0.5, 4.7));
    let e = |a, b| band(held, a, b) - band(held, 60.0, 16_000.0);
    let all = |a, b| band(phrase, a, b) - band(phrase, 60.0, 16_000.0);
    format!(
        "{id:<12}{preset:<24} phrase {:>6.1} held {:>6.1} peak {:>5.1} | rumble {:>6.1} | phrase body {:>5.1} mid {:>5.1} presence {:>5.1} air {:>5.1} | s 5-9k {:>5.1} vs phrase",
        db(rms(phrase)), db(rms(held)), db(peak(&t.left).max(peak(&t.right))),
        e(10.0, 60.0), all(100.0, 400.0), all(400.0, 2000.0), all(2000.0, 5000.0), all(8000.0, 16_000.0),
        band(s, 5000.0, 9000.0) - db(rms(phrase)),
    )
}

#[test]
fn balance_sheet() {
    for d in DEVICES {
        println!("{}", sheet(d.id, "", &[]));
        for p in (d.presets)() {
            println!("{}", sheet(d.id, p.name, &[]));
        }
    }
}

/// Try knob settings from the command line:
/// `TRY="singer::de-ess=0.6,compress=0.5;singer::" cargo test … try_knobs`.
#[test]
fn try_knobs() {
    for job in std::env::var("TRY").unwrap_or_default().split(';').filter(|j| !j.is_empty()) {
        let mut it = job.split(':');
        let (id, preset, knobs) = (it.next().unwrap(), it.next().unwrap_or(""), it.next().unwrap_or(""));
        let knobs: Vec<(&str, f32)> = knobs.split(',').filter_map(|k| k.split_once('=')).map(|(k, v)| (k, v.parse().unwrap())).collect();
        println!("{}", sheet(id, preset, &knobs));
    }
}

#[test]
fn dbg() {
    for l in ["sil-", "ver", "stars", "keep", "shi-", "ning", "[AA]", "[S AA]", "[AA T]"] {
        for k in [48u8, 58] {
            let t = perform("choral", "", &[("hall", 0.0), ("crowd", 0.0)], &[(0.5, 0.5, k, 0.8, l)], 2.0);
            let x = t.mono();
            let p = peak(&x);
            let at = x.iter().position(|v| v.abs() == p).unwrap() as f32 / SR;
            println!("{l} {k} peak {:.1} at {at:.3}  hf {:.1}", db(p), band(&x, 8000.0, 16000.0));
        }
    }
}
