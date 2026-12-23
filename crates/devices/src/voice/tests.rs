//! A producer's checklist, measured: is the vowel on the beat, are the words
//! there, does the s hurt, does the voice cut through, is it even.

use innards_dsp::singer::{PRESETS, assign, intern};
use innards_dsp::testkit::{peak, pitch, rms, spectrum};
use innards_dsp::SamplePool;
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
    let only = std::env::var("ONLY").unwrap_or_default();
    // Effects have nobody to sing for them here; `puppet` tests its own.
    let sings = |id| patch(id).is_some_and(|p| p.inputs.is_empty());
    for d in DEVICES.iter().filter(|d| d.id.contains(&only) && sings(d.id)) {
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

/// Seconds from `on` until the vowel (its body below 1.2 kHz) is half as
/// strong as it gets.
fn vowel_after(x: &[f32], on: f64) -> f64 {
    let mut lp = [0.0f32; 2];
    let k = 1.0 - (-2.0 * std::f32::consts::PI * 1200.0 / SR).exp();
    let low: Vec<f32> = x.iter().map(|x| { lp[0] += k * (x - lp[0]); lp[1] += k * (lp[0] - lp[1]); lp[1] }).collect();
    let level = |t: f64| rms(part(&low, t - 0.008, t + 0.008));
    let full = level(on + 0.2).max(level(on + 0.25));
    let mut t = on + 0.12;
    while t > on - 0.2 && level(t) > 0.5 * full {
        t -= 0.002;
    }
    t - on
}

#[test]
fn vowels_fall_on_the_beat() {
    let singer = [("room", 0.0), ("double", 0.0)];
    let pop = [("echo", 0.0), ("plate", 0.0), ("double", 0.0)];
    let choir = [("hall", 0.0), ("crowd", 0.0), ("looseness", -1.0)];
    let mut worst = 0.0f64;
    for (id, key, knobs) in [("singer", 58, &singer[..]), ("popvox", 64, &pop[..]), ("choral", 60, &choir[..]), ("talkbox", 52, &[("chorus", 0.0), ("room", 0.0)][..]), ("anatomy", 58, &singer[..])] {
        for word in ["[S AA]", "[T AA]", "[K AA]", "[SH AA]", "[P AA]", "[F AA]"] {
            // Two choristers on one pitch beat, which can hide one start:
            // the middle one of several keys tells.
            let mut off: Vec<f64> = (0..5)
                .map(|k| vowel_after(&perform(id, "", knobs, &[(1.0, 0.5, key - 4 + 2 * k, 0.8, word)], 2.0).mono(), 1.0))
                .collect();
            off.sort_by(f64::total_cmp);
            println!("{id} {word}: {:.0} ms, from {:.0} to {:.0}", off[2] * 1000.0, off[0] * 1000.0, off[4] * 1000.0);
            worst = worst.max(off[2].abs());
        }
    }
    assert!(worst < 0.035, "{worst}");
}

/// The quietest moment around `t` against the note after it, in dB.
fn dip(x: &[f32], t: f64) -> f32 {
    let quiet = (0..30).map(|i| rms(part(x, t - 0.10 + i as f64 * 0.005, t - 0.08 + i as f64 * 0.005))).fold(f32::MAX, f32::min);
    db(quiet) - db(rms(part(x, t + 0.15, t + 0.3)))
}

#[test]
fn melismas_connect_and_words_separate() {
    let dry = [("room", 0.0), ("compress", 0.0), ("breaths", 0.0)];
    let two = |gap: f64, b: &'static str| perform("singer", "", &dry, &[(1.0, 0.5 - gap, 57, 0.8, "[L AA]"), (1.5, 0.5, 60, 0.8, b)], 2.6).mono();
    let (tied, new, rest) = (dip(&two(0.0, "-"), 1.5), dip(&two(0.0, "[T AA]"), 1.5), dip(&two(0.25, "[L AA]"), 1.5));
    println!("tied {tied:.1} dB, new word {new:.1} dB, after a rest {rest:.1} dB");
    assert!(tied > -7.0 && new < -12.0 && rest < -25.0);
    // Overlapping keys are one breath as well, and end on the new pitch.
    let x = perform("singer", "", &dry, &[(1.0, 0.6, 57, 0.8, "[L AA]"), (1.5, 0.6, 60, 0.8, "-")], 2.6).mono();
    assert!(dip(&x, 1.5) > -7.0);
    let hz = pitch(part(&x, 1.75, 2.0), SR, 80.0, 500.0);
    assert!((12.0 * (hz / hz_of(60.0)).log2()).abs() < 0.5, "{hz}");
    // The same word twice on one pitch is heard twice.
    let x = perform("singer", "", &dry, &[(1.0, 0.5, 57, 0.8, "[D AA]"), (1.5, 0.5, 57, 0.8, "[D AA]")], 2.6).mono();
    assert!(dip(&x, 1.5) < -8.0, "{}", dip(&x, 1.5));
}

/// The engine puts silent voices to sleep; the look-ahead must not be cut.
#[test]
fn short_and_quiet_notes_are_sung() {
    for (id, key) in [("singer", 58), ("singer.live", 58), ("choral", 60), ("popvox", 64), ("talkbox", 52), ("anatomy", 58)] {
        let full = perform(id, "", &[], &[(0.5, 0.5, key, 0.8, "[S T AA P S]")], 2.0).mono();
        let short = perform(id, "", &[], &[(0.5, 0.03, key, 0.8, "[S T AA P S]")], 2.0).mono();
        let quiet = perform(id, "", &[], &[(0.5, 0.5, key, 0.02, "[S T AA P S]")], 2.0).mono();
        let [f, s, q] = [&full, &short, &quiet].map(|x| db(x.iter().fold(0.0f32, |m, v| m.max(v.abs()))));
        println!("{id}: full {f:.1}, 30 ms {s:.1}, velocity 0.02 {q:.1} dB peak");
        assert!(s > f - 14.0 && q > f - 45.0 && q < f - 3.0);
    }
}

#[test]
fn even_across_the_range() {
    for (i, p) in PRESETS.iter().enumerate() {
        let levels: Vec<f32> = (0..=4)
            .map(|k| {
                let key = p.range.0 + (p.range.1 - p.range.0) * k / 4;
                let x = perform("singer", "", &[("voice", i as f32), ("room", 0.0)], &[(0.5, 1.0, key, 0.8, "[AA]")], 2.0).mono();
                db(rms(part(&x, 0.8, 1.4)))
            })
            .collect();
        println!("{}: {levels:.1?}", p.name);
        let (lo, hi) = levels.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        assert!(hi - lo < 6.0 && lo > -22.0 && hi < -12.0);
    }
}

#[test]
fn the_vowel_knob_morphs() {
    for (id, key) in [("choral", 57), ("talkbox", 45), ("anatomy", 50)] {
        // Weight of 600 Hz–1.5 kHz (ah) and 1.8–3.5 kHz (ee) against the low end.
        let at = |v: f32| {
            let x = perform(id, "", &[("vowel", v)], &[(0.5, 1.2, key, 0.8, "")], 2.0).mono();
            let x = part(&x, 1.0, 1.6).to_vec();
            (band(&x, 600.0, 1500.0) - band(&x, 100.0, 550.0), band(&x, 1800.0, 3500.0) - band(&x, 600.0, 1500.0))
        };
        let (mm, ooh, ah, ee) = (at(0.0), at(1.0), at(3.0), at(5.0));
        println!("{id} mm {mm:.0?} ooh {ooh:.0?} ah {ah:.0?} ee {ee:.0?}");
        assert!(ah.0 > ooh.0 + 6.0 && ah.0 > mm.0 + 6.0 && ee.1 > ah.1 + 6.0);
    }
}

/// The corrector must reach the played note within a few cents, and backing
/// voices must stay in the key.
#[test]
fn popvox_is_in_tune() {
    let dry = [("echo", 0.0), ("plate", 0.0), ("double", 0.0), ("human", 1.0)];
    for key in [57, 62, 67] {
        let x = perform("popvox", "", &dry, &[(0.5, 1.0, key, 0.8, "[L AA]")], 2.0).mono();
        let cents: Vec<f32> = (0..8)
            .map(|i| pitch(part(&x, 0.7 + 0.1 * i as f64, 0.78 + 0.1 * i as f64), SR, 100.0, 800.0))
            .map(|hz| 1200.0 * (hz / hz_of(key as f32)).log2())
            .collect();
        println!("{key}: {cents:.0?} cents");
        assert!(cents.iter().all(|c| c.abs() < 12.0));
    }
}

fn hz_of(note: f32) -> f32 {
    440.0 * ((note - 69.0) / 12.0).exp2()
}

#[test]
fn a_swelling_choir_changes_chords_without_a_click() {
    let t = perform("choral", "ooh behind the band", &[("hall", 0.0)], &[(0.0, 2.0, 57, 0.8, ""), (2.0, 2.0, 59, 0.8, "")], 4.0);
    // A broken wave has a corner: far more curvature than singing around it.
    let kink = |from, to| part(&t.left, from, to).windows(3).fold(0.0f32, |m, w| m.max((w[0] - 2.0 * w[1] + w[2]).abs()));
    let (change, usual) = (kink(1.8, 2.1), kink(1.2, 1.7));
    println!("curvature {usual:.5}, at the change {change:.5}");
    assert!(change < 1.6 * usual, "{change} against {usual}");
}

/// Wires that were cut open must still do what their knobs say.
#[test]
fn anatomy_moves_what_it_names() {
    let dry = |more: &[(&'static str, f32)], key: u8| {
        let mut k = vec![("voice", 1.0), ("room", 0.0), ("vibrato", 0.0), ("looseness", -1.0)];
        k.extend_from_slice(more);
        let x = perform("anatomy", "", &k, &[(0.5, 1.6, key, 0.8, "")], 2.4).mono();
        part(&x, 1.0, 1.9).to_vec()
    };
    let plain = dry(&[], 50);
    // The tongue moves the second resonance, the jaw the first.
    let high = |x: &[f32]| band(x, 1700.0, 2800.0) - band(x, 700.0, 1400.0);
    let (back, front) = (high(&dry(&[("tongue", -0.6)], 50)), high(&dry(&[("tongue", 0.8)], 50)));
    println!("tongue back {back:.1}, rest {:.1}, front {front:.1} dB", high(&plain));
    assert!(front > high(&plain) + 6.0 && back < high(&plain));
    let low = |x: &[f32]| band(x, 100.0, 450.0) - band(x, 600.0, 1100.0);
    let (closed, open) = (low(&dry(&[("jaw", -0.8)], 50)), low(&dry(&[("jaw", 0.6)], 50)));
    println!("jaw closed {closed:.1}, open {open:.1} dB");
    assert!(closed > open + 8.0);
    // One overtone stands above its neighbours and moves with the tongue.
    let whistle = |tongue: f32| {
        let x = dry(&[("overtones", 1.0), ("tongue", tongue)], 45);
        let f0 = hz_of(45.0);
        let at = |n: usize| band(&x, f0 * (n as f32 - 0.3), f0 * (n as f32 + 0.3));
        let n = (6..=16).max_by(|a, b| at(*a).total_cmp(&at(*b))).unwrap();
        (n, at(n) - at(n - 1).max(at(n + 1)))
    };
    let (a, b) = (whistle(-0.35), whistle(0.3));
    println!("overtones {a:?} and {b:?}");
    assert!(a.0 < b.0 && a.1 > 8.0 && b.1 > 8.0);
    // The second pair of cords sings an octave lower.
    let sub = |x: &[f32]| band(x, 60.0, 85.0) - band(x, 130.0, 165.0);
    let (without, with) = (sub(&plain), sub(&dry(&[("undertone", 1.0)], 50)));
    println!("an octave below {without:.1} and {with:.1} dB");
    assert!(with > without + 15.0);
}
