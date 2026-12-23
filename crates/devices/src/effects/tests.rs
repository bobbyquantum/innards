use std::f32::consts::TAU;

use innards_dsp::measure::loudness;
use innards_dsp::pitch::sing::{AH, Sound, sing};
use innards_dsp::testkit::{peak, pitch, rms, sine, tone};
use innards_dsp::{Rng, SamplePool};
use innards_engine::{Clock, CompileOptions, Engine, Host, NodeKind, ParamSpec, Patch, Prim, VoiceMode};

use super::DEVICES;
use crate::{DeviceDef, check, patch};

const SR: f32 = 48_000.0;
const BPM: f32 = 120.0;

type Pair = (Vec<f32>, Vec<f32>);

/// A device with a stereo source plugged in.
struct Rig {
    host: Host,
    engine: Engine,
    at: usize,
}

impl Rig {
    fn new(id: &str, knobs: &[(&str, f32)]) -> Self {
        Self::at_rate(id, knobs, SR)
    }
    fn at_rate(id: &str, knobs: &[(&str, f32)], sr: f32) -> Self {
        let p = patch(id).unwrap_or_else(|| panic!("no device {id}"));
        let (host, engine) = Host::new(&p, CompileOptions::new(sr, 1), VoiceMode::default()).expect(id);
        for (k, v) in knobs {
            assert!(host.set_param(k, *v), "{id} has no knob `{k}`");
        }
        Self { host, engine, at: 0 }
    }
    fn run(&mut self, x: &Pair, side: Option<&[f32]>) -> Pair {
        let mut out = (vec![0.0; x.0.len()], vec![0.0; x.0.len()]);
        for from in (0..x.0.len()).step_by(480) {
            let to = (from + 480).min(x.0.len());
            let silence = [0.0; 480];
            let side = side.map_or(&silence[..to - from], |s| &s[from..to]);
            let clock = Clock { bpm: BPM, beat: self.at as f64 / SR as f64 * BPM as f64 / 60.0, playing: true };
            self.engine.process(
                &clock,
                &[&x.0[from..to], &x.1[from..to], side, side],
                &[],
                &mut [&mut out.0[from..to], &mut out.1[from..to]],
            );
            self.at += to - from;
        }
        out
    }
}

fn play(id: &str, knobs: &[(&str, f32)], x: &Pair) -> Pair {
    Rig::new(id, knobs).run(x, None)
}

fn frames(seconds: f32) -> usize {
    (seconds * SR) as usize
}
fn both(x: Vec<f32>) -> Pair {
    (x.clone(), x)
}
fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// A bar of band music: saw chords, bass, kick, snare and hats, about
/// −17 LUFS with peaks near −4 dBFS.
fn music(seconds: f32) -> Pair {
    let mut rng = Rng::new(5);
    let mut hiss = 0.0;
    let mut out: Pair = Default::default();
    for i in 0..frames(seconds) {
        let t = i as f32 / SR;
        let beat = (t * 2.0).fract() / 2.0;
        let half = ((t * 2.0 + 1.0) / 2.0).fract();
        let hat = (t * 4.0).fract() / 4.0;
        let white = rng.bipolar();
        let bright = white - hiss;
        hiss = white;
        let kick = 0.42 * (-beat * 12.0).exp() * (TAU * (52.0 * beat + 5.0 * (1.0 - (-beat * 45.0).exp()))).sin();
        let snare = 0.16 * (-half * 14.0).exp() * white + 0.1 * (-half * 18.0).exp() * (TAU * 190.0 * half).sin();
        let hats = 0.035 * (-hat * 40.0).exp() * bright;
        let root = if (t * 0.5).fract() < 0.5 { 0.0 } else { -2.0f32 };
        let shift = (root / 12.0).exp2();
        let bass = 0.11 * (TAU * 55.0 * shift * t).sin() + 0.04 * (TAU * 110.0 * shift * t).sin();
        let mut c = [0.0f32; 2];
        for (k, f) in [220.0f32, 261.6, 329.6, 440.0].iter().enumerate() {
            let env = 0.05 * (-beat * 3.0).exp() + 0.02;
            for h in 1..=14 {
                let x = env * (TAU * f * shift * h as f32 * t).sin() / h as f32;
                c[k % 2] += x;
                c[1 - k % 2] += 0.5 * x;
            }
        }
        let mid = kick + snare + hats + bass;
        out.0.push(mid + c[0]);
        out.1.push(mid + c[1]);
    }
    out
}

/// A synthetic singer holding `note`, with an "s" at the end of every second,
/// at about −18 LUFS.
fn voice(seconds: f32, note: impl Fn(f32) -> f32) -> Pair {
    let take = sing(SR, seconds, AH, |t| match t.fract() {
        p if p < 0.02 => Sound::Silence,
        p if p < 0.86 => Sound::Voice(note(t)),
        p if p < 0.97 => Sound::Hiss,
        _ => Sound::Silence,
    });
    both(take.audio.iter().map(|x| 0.27 * x).collect())
}

/// A little tune, one note a second.
fn melody(t: f32) -> f32 {
    [57.0, 60.0, 62.0, 64.0][t as usize % 4]
}

fn is_vocal(id: &str) -> bool {
    ["tune", "choir", "vocoder", "robot", "vocal"].contains(&id)
}

fn material(id: &str, seconds: f32) -> Pair {
    if is_vocal(id) { voice(seconds, melody) } else { music(seconds) }
}

fn knobs(p: &Patch) -> Vec<ParamSpec> {
    let mut out: Vec<ParamSpec> = Vec::new();
    for n in &p.nodes {
        let found = match &n.kind {
            NodeKind::Prim(Prim::Param(s)) => vec![s.clone()],
            NodeKind::Sub(c) => knobs(c),
            _ => vec![],
        };
        for s in found {
            if !out.iter().any(|o| o.name == s.name) {
                out.push(s);
            }
        }
    }
    out
}

fn has_mix(d: &DeviceDef) -> bool {
    patch(d.id).is_some_and(|p| knobs(&p).iter().any(|k| k.name == "mix"))
}

// ---- every device --------------------------------------------------------

/// In thirds, so that they can run side by side.
fn checked(part: usize) {
    let n = DEVICES.len().div_ceil(3);
    check::check(DEVICES.chunks(n).nth(part).unwrap(), &SamplePool::default());
}
#[test]
fn first_third_passes_the_check() {
    checked(0);
}
#[test]
fn second_third_passes_the_check() {
    checked(1);
}
#[test]
fn last_third_passes_the_check() {
    checked(2);
}

fn loudness_change(id: &str, knobs: &[(&str, f32)], seconds: f32) -> f32 {
    let x = material(id, seconds);
    let y = play(id, knobs, &x);
    let skip = frames(1.0);
    loudness(&y.0[skip..], &y.1[skip..], SR).integrated - loudness(&x.0[skip..], &x.1[skip..], SR).integrated
}

/// Loudness is their purpose, or (`duck`) its absence.
const LOUDER_ON_PURPOSE: [&str; 2] = ["master", "duck"];

#[test]
fn inserting_an_effect_keeps_the_loudness() {
    let mut bad = Vec::new();
    for x in [music(3.0), voice(3.0, melody)] {
        println!("material: {:.1} LUFS, peak {:.1} dB", loudness(&x.0, &x.1, SR).integrated, db(peak(&x.0)));
    }
    for d in DEVICES {
        let own = loudness_change(d.id, &[], 6.0);
        println!("{:<10} {own:>5.1} LU", d.id);
        if own.abs() > 2.0 && !LOUDER_ON_PURPOSE.contains(&d.id) {
            bad.push(format!("{} {own:.1}", d.id));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
#[ignore = "a table for tuning presets"]
fn preset_loudness() {
    for d in DEVICES {
        for p in (d.presets)() {
            let c = loudness_change(d.id, &p.params, 4.0);
            println!("{} {:<10} {:<28} {c:>5.1} LU", if c.abs() > 4.0 { "!" } else { " " }, d.id, p.name);
        }
    }
}

// ---- transparency and latency --------------------------------------------

/// Knobs that take the processing out of the way.
fn neutral(id: &str) -> Vec<(&'static str, f32)> {
    let p = patch(id).unwrap();
    let have = |n: &str| knobs(&p).iter().any(|k| k.name == n);
    [("mix", 0.0), ("output", 0.0), ("gain", 0.0)]
        .into_iter()
        .filter(|(n, _)| have(n))
        .collect()
}

/// What is left in dB after taking away the input, delayed by the latency
/// the device reports.
fn residue(id: &str, knobs: &[(&str, f32)], sr: f32) -> f32 {
    let x = material(id, 2.0);
    let mut rig = Rig::at_rate(id, knobs, sr);
    let y = rig.run(&x, None);
    let late = rig.host.latency();
    let from = frames(0.5) + late;
    let left: Vec<f32> = (from..y.0.len()).map(|i| y.0[i] - x.0[i - late]).collect();
    db(rms(&left)) - db(rms(&x.0[from - late..]))
}

/// Their kernels send the dry signal through the same oversampling filters as
/// the wet one, so that a half mix has no holes. That turns phases, but it
/// must not change the level of anything.
const DRY_IS_OVERSAMPLED: [&str; 2] = ["sat", "clip"];

#[test]
fn oversampled_dry_paths_are_flat() {
    for id in DRY_IS_OVERSAMPLED {
        for hz in [50.0, 200.0, 1000.0, 5000.0, 12_000.0, 17_000.0] {
            let n = frames(1.0);
            let y = play(id, &neutral(id), &both(sine(hz, 0.5, SR, n)));
            let off = db(tone(&y.0[n / 2..], hz, SR) / 0.5);
            assert!(off.abs() < 0.3, "{id}: {off:.2} dB at {hz} Hz");
        }
    }
}

#[test]
fn no_mix_means_untouched() {
    let mut bad = Vec::new();
    for d in DEVICES.iter().filter(|d| has_mix(d) && !DRY_IS_OVERSAMPLED.contains(&d.id)) {
        // `taps` adds to the dry signal, the others blend.
        let left = residue(d.id, &neutral(d.id), SR);
        println!("{:<10} {left:>6.1} dB", d.id);
        if left > -60.0 {
            bad.push(format!("{} {left:.1} dB", d.id));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn neutral_settings_are_transparent() {
    for (id, knobs) in [
        ("eq", vec![]),
        ("utility", vec![]),
        ("limiter", vec![("ceiling", 0.0)]),
        ("gate", vec![("threshold", -70.0)]),
        ("squash", vec![("depth", 0.0)]),
        ("duck", vec![("depth", 0.0)]),
        ("tremolo", vec![("depth", 0.0)]),
        ("dub", vec![("send", 0.0)]),
        ("octaver", vec![("one down", 0.0), ("dry", 0.0)]),
        ("choir", vec![("choir", -40.0), ("level 1", 0.0), ("level 2", 0.0), ("level 3", 0.0)]),
        ("freeze", vec![("catch every", 0.0)]),
    ] {
        let left = residue(id, &knobs, SR);
        println!("{id:<10} {left:>6.1} dB");
        // The multiband splitter turns phases; it is only flat in level.
        assert!(left < -60.0 || id == "squash", "{id}: {left:.1} dB");
    }
}

#[test]
fn dry_and_wet_stay_in_step_at_other_sample_rates() {
    for sr in [44_100.0, 96_000.0] {
        for id in ["tune", "shift", "blur", "denoise", "robot", "mangle", "tape"] {
            let left = residue(id, &neutral(id), sr);
            assert!(left < -60.0, "{id} at {sr}: {left:.1} dB");
        }
    }
}

/// Lag in samples at which the output looks most like the input.
/// (judged by the treble; splitting filters shift the bass on top of that).
fn lag(x: &[f32], y: &[f32], most: usize) -> usize {
    let treble = |x: &[f32]| x.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>();
    let (x, y) = (treble(x), treble(y));
    let n = 12_000;
    // Includes the singer's hiss, which unlike a held note has only one place.
    let at = 36_000;
    let score = |d: usize| -> f64 { (0..n).map(|i| x[at + i] as f64 * y[at + i + d] as f64).sum::<f64>().abs() };
    (0..most).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap()
}

#[test]
fn wet_signals_arrive_when_the_host_expects_them() {
    for (id, knobs) in [
        ("sat", vec![("drive", 0.0)]),
        ("clip", vec![]),
        ("channel", vec![]),
        ("master", vec![]),
        ("tape", vec![("wow", 0.0), ("flutter", 0.0)]),
        ("vinyl", vec![("warp", 0.0)]),
        ("tune", vec![("amount", 0.0)]),
        ("vocal", vec![("tuning amount", 0.0)]),
        ("shift", vec![("semitones", 0.0), ("mix", 1.0)]),
        ("blur", vec![("time", 0.0), ("mix", 1.0)]),
        ("denoise", vec![]),
    ] {
        let x = material(id, 1.5);
        let mut rig = Rig::new(id, &knobs);
        let y = rig.run(&x, None);
        let (want, got) = (rig.host.latency(), lag(&x.0, &y.0, 2400));
        println!("{id:<10} reports {want}, measured {got}");
        // Steep filters hold the topmost octave back a little longer.
        assert!(got.abs_diff(want) <= 8, "{id}: reports {want}, measured {got}");
    }
}

// ---- robustness ----------------------------------------------------------

/// Loudest treble (fourth difference, about 6 kHz up) of a stretch.
fn sharpness(x: &[f32]) -> f32 {
    x.windows(5).map(|w| (w[0] - 4.0 * w[1] + 6.0 * w[2] - 4.0 * w[3] + w[4]).abs() / 16.0).fold(0.0, f32::max)
}

/// Turning these is supposed to make a noise (fewer `bits` are steps).
fn meant_to_jump(id: &str, knob: &str) -> bool {
    matches!((id, knob), ("spring" | "dub", "kick") | ("stutter", _) | ("lofi", "bits"))
}

#[test]
fn no_knob_clicks_when_it_jumps() {
    let mut bad = Vec::new();
    let n = frames(1.6);
    let x = (sine(196.0, 0.12, SR, n), sine(233.0, 0.12, SR, n));
    let cut = |x: &Pair, a: f32, b: f32| Pair::from((x.0[frames(a)..frames(b)].to_vec(), x.1[frames(a)..frames(b)].to_vec()));
    for d in DEVICES {
        for k in knobs(&patch(d.id).unwrap()).iter().filter(|k| !meant_to_jump(d.id, &k.name)) {
            let mut rig = Rig::new(d.id, &[(&k.name, k.min)]);
            let mut y = rig.run(&cut(&x, 0.0, 0.8), None);
            rig.host.set_param(&k.name, k.max);
            let z = rig.run(&cut(&x, 0.8, 1.6), None);
            y.0.extend(z.0);
            // Neither the old nor the new sound may be mistaken for a click.
            let at = |a: f32, b: f32| sharpness(&y.0[frames(a)..frames(b)]);
            let click = at(0.8, 1.0);
            let normal = at(0.5, 0.8).max(at(1.2, 1.6));
            if click > 0.004 && click > 2.5 * normal {
                bad.push(format!("{:<10} {:<16} {:>6.1} dB, normally {:>6.1} dB", d.id, k.name, db(click), db(normal)));
            }
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// Every knob at its top (or bottom, or anywhere), loud noise and music in.
#[test]
fn extreme_settings_stay_bounded() {
    let mut rng = Rng::new(77);
    let x = music(3.0);
    let loud: Pair = (x.0.iter().map(|x| 1.5 * x).collect(), x.1.iter().map(|x| 1.5 * x).collect());
    for d in DEVICES {
        let all = knobs(&patch(d.id).unwrap());
        for round in 0..5 {
            let set: Vec<(&str, f32)> = all
                .iter()
                // A level knob at +18 dB does what it says.
                .filter(|k| k.unit != innards_engine::Unit::Db || !(k.max > 0.0 && k.min < 0.0))
                .map(|k| (k.name.as_str(), match round {
                    0 => k.max,
                    1 => k.min,
                    _ => k.from_unit(rng.unit()),
                }))
                .collect();
            let y = play(d.id, &set, &loud);
            let top = peak(&y.0).max(peak(&y.1));
            assert!(top.is_finite() && top < 12.0, "{} round {round}: peak {top} with {set:?}", d.id);
        }
    }
}

#[test]
fn runaway_feedback_settles() {
    for (id, knobs) in [
        ("echo", vec![("feedback", 1.1), ("mix", 1.0), ("duck", 0.0), ("drive", 1.0)]),
        ("dub", vec![("feedback", 1.1), ("send", 1.0), ("return", 0.0), ("spring", 0.6)]),
        ("freqshift", vec![("feedback", 0.92), ("mix", 1.0), ("fine", 0.0)]),
        ("mangle", vec![("mangle", 1.0), ("feedback", 1.0), ("comb", 1.0), ("crush", 1.0), ("shift", 0.0)]),
        ("flanger", vec![("feedback", 0.95), ("mix", 1.0)]),
        ("phaser", vec![("feedback", 0.95), ("mix", 1.0)]),
        ("taps", vec![("repeat", 1.0), ("mix", 1.0), ("drive", 1.0)]),
        ("shimmer", vec![("decay", 40.0), ("shimmer", 1.0), ("fifth", 1.0), ("mix", 1.0)]),
        ("cloud", vec![("feedback", 0.95), ("decay", 40.0), ("mix", 1.0)]),
    ] {
        let y = play(id, &knobs, &music(14.0));
        let level = |a: f32, b: f32| rms(&y.0[frames(a)..frames(b)]);
        let (middle, end) = (level(6.0, 8.0), level(12.0, 14.0));
        println!("{id:<10} middle {:.1} dB, end {:.1} dB, peak {:.1} dB", db(middle), db(end), db(peak(&y.0)));
        assert!(end < 0.9 && peak(&y.0) < 4.0, "{id} too loud");
        assert!(db(end) - db(middle) < 6.0, "{id} keeps growing");
    }
}

/// Opened up, a device reads like a drawing: a handful of boxes with names.
#[test]
fn patches_are_readable() {
    fn walk(path: &str, p: &Patch, bad: &mut Vec<String>) {
        for n in &p.nodes {
            if n.label.is_empty() || n.label.contains('#') {
                bad.push(format!("{path}: `{}`", n.label));
            }
            if let NodeKind::Sub(c) = &n.kind {
                walk(&format!("{path}/{}", n.label), c, bad);
            }
        }
    }
    let mut bad = Vec::new();
    for d in DEVICES {
        let p = patch(d.id).unwrap();
        walk(d.id, &p, &mut bad);
        let boxes = p.nodes.iter().filter(|n| !matches!(&n.kind, NodeKind::Input(_) | NodeKind::Output(_) | NodeKind::Prim(Prim::Param(_) | Prim::Const(_)))).count();
        if boxes > 24 {
            bad.push(format!("{}: {boxes} boxes at the top", d.id));
        }
        let presets = (d.presets)();
        if !(4..=10).contains(&presets.len()) || presets.iter().any(|p| p.tags.is_empty()) {
            bad.push(format!("{}: presets", d.id));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// ---- what each one is for ------------------------------------------------

#[test]
fn note_lengths_are_what_they_say() {
    let names = super::parts::note("x", 0, super::parts::BAR, "").choices;
    let mut b = innards_engine::PatchBuilder::new("t");
    let k = b.knob(super::parts::note("x", 0, super::parts::BAR, "").doc("x"));
    let o = b.instance("n", &super::parts::note_length(), &[k]);
    b.output("beats", o[0]);
    b.output("seconds", o[1]);
    let (host, mut e) = Host::new(&b.build(), CompileOptions::new(SR, 1), VoiceMode::default()).unwrap();
    let as_beats = ParamSpec::new("", 1.0, 0.0, 8.0).unit(innards_engine::Unit::Beats);
    for (k, name) in names.iter().enumerate() {
        host.set_param("x", k as f32);
        let (mut beats, mut secs) = ([0.0; 64], [0.0; 64]);
        let clock = Clock { bpm: 90.0, beat: 0.0, playing: true };
        e.process(&clock, &[], &[], &mut [&mut beats, &mut secs]);
        let shown = as_beats.format(beats[63]);
        assert_eq!(shown.replace("1 bar", "1"), name.replace("1 bar", "1"), "{}", beats[63]);
        assert!((secs[63] - beats[63] / 1.5).abs() < 1e-4);
    }
}

/// A tone with a loud second track that comes in halfway.
fn with_side(id: &str, knobs: &[(&str, f32)]) -> (f32, f32) {
    let n = frames(2.0);
    let x = both(sine(440.0, 0.1, SR, n));
    let side: Vec<f32> = sine(100.0, 0.8, SR, n).iter().enumerate().map(|(i, s)| if i > n / 2 { *s } else { 0.0 }).collect();
    let y = Rig::new(id, knobs).run(&x, Some(&side));
    let level = |a: f32, b: f32| tone(&y.0[frames(a)..frames(b)], 440.0, SR);
    (db(level(0.5, 0.95)), db(level(1.05, 1.15)))
}

#[test]
fn side_chains_are_heard() {
    for (id, knobs, change) in [
        ("comp", vec![("sidechain", 1.0), ("threshold", -30.0), ("ratio", 6.0)], -10.0),
        ("glue", vec![("sidechain", 1.0), ("threshold", -30.0), ("ratio", 4.0), ("ignore below", 20.0)], -8.0),
        ("duck", vec![("sidechain", 1.0), ("depth", 0.9), ("release", 0.5)], -8.0),
        ("gate", vec![("sidechain", 1.0)], 40.0),
        ("filter", vec![("sidechain", 1.0), ("cutoff", 1500.0), ("touch", -4.0), ("movement", 0.0)], -10.0),
    ] {
        let (before, after) = with_side(id, &knobs);
        println!("{id:<8} {before:.1} dB → {after:.1} dB");
        assert!(if change < 0.0 { after - before < change } else { after - before > change }, "{id}: {before} → {after}");
        // And ignored unless asked for.
        let off: Vec<_> = knobs.iter().map(|(k, v)| (*k, if *k == "sidechain" { 0.0 } else { *v })).collect();
        if !["duck"].contains(&id) {
            let (before, after) = with_side(id, &off);
            assert!((after - before).abs() < 1.0, "{id} listens without being asked: {before} → {after}");
        }
    }
}

fn cents(hz: f32, note: f32) -> f32 {
    1200.0 * (hz / 440.0).log2() - 100.0 * (note - 69.0)
}

#[test]
fn tune_pulls_a_flat_singer_up() {
    let x = voice(0.86, |_| 59.7);
    let off = cents(pitch(&x.0[frames(0.4)..], SR, 100.0, 500.0), 60.0);
    assert!((off + 30.0).abs() < 4.0, "the singer is {off} cents off");
    for (speed, amount, want) in [(0.0, 1.0, 0.0), (0.02, 1.0, 0.0), (0.0, 0.5, -15.0), (0.0, 0.0, -30.0)] {
        let y = play("tune", &[("speed", speed), ("humanise", 0.0), ("amount", amount)], &x);
        let off = cents(pitch(&y.0[frames(0.4)..], SR, 100.0, 500.0), 60.0);
        println!("speed {speed}, amount {amount}: {off:.1} cents");
        assert!((off - want).abs() < 5.0, "speed {speed}, amount {amount}: {off} cents");
    }
}

#[test]
fn choir_sings_thirds_inside_the_key() {
    // In C major a third above C is four semitones, above D only three.
    for (sung, third) in [(60.0, 64.0), (62.0, 65.0)] {
        let x = voice(0.86, |_| sung);
        let solo = [("lead", -60.0), ("level 2", 0.0), ("level 3", 0.0), ("crowd", 0.0), ("shimmer", 0.0), ("humanise", 0.0), ("tight", 1.0), ("spread", 0.0)];
        let y = play("choir", &solo, &x);
        let off = cents(pitch(&y.0[frames(0.4)..frames(0.85)], SR, 150.0, 600.0), third);
        assert!(off.abs() < 12.0, "over {sung}: {off} cents from {third}");
    }
}

#[test]
fn vocoder_puts_the_voice_on_the_chord() {
    let n = frames(2.0);
    // Silence says nothing, whatever the carrier does.
    let quiet = play("vocoder", &[], &both(vec![0.0; n]));
    assert!(db(rms(&quiet.0[n / 2..])) < -70.0);
    // Hiss around 1 kHz opens the bands there and no others.
    let mut rng = Rng::new(3);
    let mut z = [0.0f32; 2];
    let (b, c) = (2.0 * 0.998 * (TAU * 1000.0 / SR).cos(), -0.998f32 * 0.998);
    let band: Vec<f32> = (0..n)
        .map(|_| {
            let y = 0.002 * rng.bipolar() + b * z[0] + c * z[1];
            z = [y, z[0]];
            y
        })
        .collect();
    let y = play("vocoder", &[("chord", 0.0), ("note", 45.0), ("consonants", 0.0), ("own hiss", 0.0), ("even out", 0.0)], &both(band));
    let (bin, amp) = innards_dsp::testkit::spectrum(&y.0[n / 2..], SR);
    let power = |lo: f32, hi: f32| amp[(lo / bin) as usize..(hi / bin) as usize].iter().map(|a| a * a).sum::<f32>();
    let (inside, outside) = (power(750.0, 1350.0), power(100.0, 500.0) + power(2000.0, 8000.0));
    println!("inside / outside: {:.1} dB", 10.0 * (inside / outside).log10());
    assert!(inside > 10.0 * outside);
    // A side-chain carrier gives the voice its own note.
    let saw: Vec<f32> = (0..n).map(|i| 0.4 * (2.0 * (i as f32 * 130.0 / SR).fract() - 1.0)).collect();
    let y = Rig::new("vocoder", &[("carrier", 2.0), ("own hiss", 0.0), ("consonants", 0.0)]).run(&voice(2.0, |_| 57.0), Some(&saw));
    let hz = pitch(&y.0[frames(0.3)..frames(0.8)], SR, 60.0, 400.0);
    assert!((hz - 130.0).abs() < 1.5, "speaks at {hz} Hz");
}

fn first_echoes(id: &str, knobs: &[(&str, f32)], n: usize) -> Vec<(f32, f32)> {
    // A short blip, long after everything has settled.
    let mut x = vec![0.0; frames(3.5)];
    x[SR as usize] = 0.9;
    let y = play(id, knobs, &both(x));
    let sum: Vec<f32> = y.0.iter().zip(&y.1).map(|(a, b)| a.abs() + b.abs()).collect();
    let mut found = Vec::new();
    let mut i = SR as usize + 240;
    let top = sum[i..].iter().fold(0.0f32, |m, v| m.max(*v));
    while i < sum.len() && found.len() < n {
        if sum[i] > 0.12 * top {
            let end = (i + 480).min(sum.len());
            let at = (i..end).max_by(|a, b| sum[*a].total_cmp(&sum[*b])).unwrap();
            found.push(((at as f32 / SR - 1.0) * BPM / 60.0, sum[at]));
            i = end + 960;
        } else {
            i += 1;
        }
    }
    found
}

#[test]
fn echoes_land_on_the_beat() {
    let e = first_echoes("echo", &[("wobble", 0.0), ("duck", 0.0), ("drive", 0.0)], 2);
    println!("echo {e:?}");
    assert!((e[0].0 - 0.75).abs() < 0.01 && (e[1].0 - 1.5).abs() < 0.01);
    let t = first_echoes("taps", &[("repeat", 0.0)], 3);
    println!("taps {t:?}");
    for (got, want) in t.iter().zip([0.75, 1.5, 2.0]) {
        assert!((got.0 - want).abs() < 0.01, "{t:?}");
    }
    let t = first_echoes("taps", &[("repeat", 0.0), ("swing", 1.0), ("tap 1", 0.8)], 2);
    println!("swung {t:?}");
    assert!((t[0].0 - 0.25 * 1.34).abs() < 0.01 && (t[1].0 - 0.835).abs() < 0.01, "{t:?}");
}

#[test]
fn stutter_repeats_the_slice_before_the_downbeat() {
    // Two bars at 120 bpm are four seconds; the fill is the last beat.
    let mut rng = Rng::new(21);
    let x = both((0..frames(4.5)).map(|_| 0.2 * rng.bipolar()).collect());
    let y = play("stutter", &[], &x);
    let slice = frames(0.125);
    let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3);
    let fill = frames(3.5);
    assert!(same(&y.0[..fill + slice - 10], &x.0[..fill + slice - 10]), "changes the music before the fill");
    let part = |k: usize| &y.0[fill + k * slice + 300..fill + (k + 1) * slice - 300];
    for k in 1..4 {
        assert!(same(part(k), part(0)), "repeat {k}");
    }
    let after = frames(4.0) + 600;
    assert!(same(&y.0[after..], &x.0[after..]), "comes back late");
}

/// A tape that stands still has dragged everything down through the sub range.
#[test]
fn a_tape_stop_stays_out_of_the_cellar() {
    let x = both(sine(220.0, 0.3, SR, frames(2.5)));
    let y = play("stutter", &[("every", 0.0), ("stop", 1.0), ("stop time", 12.0)], &x);
    // What is left under 40 Hz, at its loudest.
    let mut low = [0.0f32; 4];
    let cellar: Vec<f32> = y.0.iter().map(|x| low.iter_mut().fold(*x, |x, l| { *l += (x - *l) * TAU * 40.0 / SR; *l })).collect();
    let deepest = cellar.chunks(2400).map(rms).fold(0.0, f32::max);
    println!("under 40 Hz {:.1} dB, whole {:.1} dB", db(deepest), db(rms(&y.0[..frames(0.2)])));
    assert!(db(deepest) < db(rms(&x.0)) - 14.0, "{:.1} dB", db(deepest));
}

#[test]
fn master_respects_the_ceiling_and_gets_louder() {
    let x = music(4.0);
    let mut last = -100.0;
    for push in [0.0, 4.0, 8.0, 12.0] {
        let y = play("master", &[("loudness", push), ("ceiling", -1.0)], &x);
        let top = innards_dsp::measure::true_peak(&y.0, &y.1);
        let loud = loudness(&y.0, &y.1, SR).integrated;
        println!("push {push}: {loud:.1} LUFS, {top:.2} dBTP");
        assert!(top < -0.8, "{top}");
        assert!(loud > last + 1.0);
        last = loud;
    }
}

/// The blade belongs behind the tone stage. In front of it, the low cut turns
/// flat tops into new peaks, which cost loudness.
#[test]
fn master_shaves_after_the_tone() {
    let x = music(4.0);
    let measure = |y: &Pair| (loudness(&y.0, &y.1, SR).integrated, innards_dsp::measure::true_peak(&y.0, &y.1));
    let flat = [("glue", 0.0), ("density", 0.0), ("ceiling", -1.0)];
    let inside = |push: f32, shave: f32| play("master", &[&flat[..], &[("loudness", push), ("shave", shave)]].concat(), &x);
    let before = play("clip", &[("drive", 10.0), ("softness", 0.35), ("ceiling", -1.0), ("level match", 0.0)], &x);
    let before = play("master", &[&flat[..], &[("loudness", 0.0)]].concat(), &before);
    let (limited, shaved) = (measure(&inside(10.0, 0.0)), measure(&inside(10.0, 1.0)));
    let before = measure(&before);
    println!("limiter {limited:?}, shaved {shaved:?}, clipper in front {before:?}");
    assert!(shaved.0 > before.0 + 0.7 && shaved.0 > limited.0 - 0.3);
    assert!(shaved.1 < -0.8 && limited.1 < -0.8);
    // Standing by, the blade is not there.
    let quiet: Pair = (sine(12_000.0, 0.1, SR, frames(1.0)), sine(50.0, 0.1, SR, frames(1.0)));
    let y = play("master", &[&flat[..], &[("loudness", 0.0), ("width", 1.0), ("mono below", 20.0)]].concat(), &quiet);
    let half = frames(0.5);
    for (y, hz) in [(&y.0, 12_000.0), (&y.1, 50.0)] {
        let level = tone(&y[half..], hz, SR) / 0.1;
        assert!((level - 1.0).abs() < 0.06, "{hz} Hz: {level}");
    }
}

#[test]
fn utility_does_the_small_jobs() {
    let n = frames(1.0);
    let x: Pair = (sine(60.0, 0.2, SR, n), sine(3000.0, 0.2, SR, n));
    let part = |x: &[f32], hz| tone(&x[n / 2..], hz, SR);
    let y = play("utility", &[("width", 0.0)], &x);
    assert!(y.0[n / 2..].iter().zip(&y.1[n / 2..]).all(|(a, b)| (a - b).abs() < 1e-6));
    let y = play("utility", &[("mono below", 300.0)], &x);
    assert!((part(&y.0, 60.0) / part(&y.1, 60.0) - 1.0).abs() < 0.1, "bass is mono");
    assert!(part(&y.1, 3000.0) > 10.0 * part(&y.0, 3000.0), "treble is not");
    let y = play("utility", &[("pan", 1.0), ("gain", -6.02)], &x);
    assert!(peak(&y.0[n / 2..]) < 1e-5 && (part(&y.1, 3000.0) - 0.1).abs() < 1e-3);
}
