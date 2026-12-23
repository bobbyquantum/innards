use innards_dsp::SamplePool;
use innards_dsp::testkit::{peak, rms, sine};

use super::DEVICES;
use super::bench::*;
use crate::{Preset, check};

fn list(v: &[f32]) -> String {
    v.iter().map(|x| format!("{x:6.1}")).collect::<Vec<_>>().join(" ")
}

const OCTAVES: [f32; 9] = [44.0, 88.0, 177.0, 354.0, 707.0, 1414.0, 2828.0, 5657.0, 11314.0];

/// Energy in the octaves around 62, 125 … 8k Hz, dB relative to the sum.
fn octaves(y: &[f32]) -> Vec<f32> {
    let total = band(y, 20.0, 20_000.0);
    OCTAVES.windows(2).map(|w| band(y, w[0], w[1]) - total).collect()
}

/// The same for a single hit, which the analysis window would fade in if it
/// stood at the start.
fn hit_octaves(y: &[f32]) -> Vec<f32> {
    octaves(&centred(y))
}
fn centred(y: &[f32]) -> Vec<f32> {
    let mut late = vec![0.0; 65536];
    late[32768..].copy_from_slice(&y[..32768]);
    late
}

/// A figure or two about one take.
fn describe(y: &[f32]) -> String {
    format!("{:6.1} LUFS  peak {:5.1}  crest {:4.1}  octaves {}", lufs(y), db(peak(y)), db(peak(y)) - db(rms(y)), list(&octaves(y)))
}

/// Everything there is to know about an amplifier, for the person tuning it.
#[test]
#[ignore = "prints, doesn't judge"]
fn bench_amps() {
    let di = riff();
    let four: Vec<Pluck> = [48.0, 55.0, 60.0, 64.0].iter().map(|k| pluck(0.0, *k, 0.9)).collect();
    println!("four-note chord: rms {:.1}", db(rms(&guitar(1.0, &four))));
    println!("guitar          {}", describe(&di));
    let chord = guitar(1.5, &power_chord(0.0, 40.0, 1.4));
    let mutes = guitar(1.6, &chugs(8, 40.0));
    println!("mutes           {}", describe(&mutes));
    for id in ["crunchamp", "highgain"] {
        println!("== {id}");
        println!("chord           {}", describe(&play(id, &[], &chord)));
        println!("mutes           {}", describe(&play(id, &[], &mutes)));
        for knob in ["gain", "master", "input"] {
            for v in if knob == "input" { [-12.0, -6.0, 0.0, 6.0, 12.0] } else { [0.0, 2.5, 5.0, 7.5, 10.0] } {
                let y = play(id, &[(knob, v), ("room", 0.0)], &di);
                let s = sine(220.0, 0.2, SR, frames(1.0));
                let t = play(id, &[(knob, v), ("room", 0.0), ("speaker", 1.0)], &s);
                println!("{knob:>7} {v:5.1}  {}  harm {}", describe(&y), list(&harmonics(&t[frames(0.4)..], 220.0, 7)[1..]));
            }
        }
        let at = [40.0, 60.0, 80.0, 110.0, 160.0, 250.0, 400.0, 600.0, 900.0, 1400.0, 2000.0, 3000.0, 4000.0, 5000.0, 6500.0, 8000.0, 10000.0];
        println!("  Hz {}", list(&at));
        println!("  dB {}", list(&response(id, &[("room", 0.0), ("gain", 2.0), ("master", 2.0)], 0.002, &at)));
    }
}

#[test]
fn every_device_passes() {
    check::check(DEVICES, &SamplePool::default());
}

#[test]
#[ignore = "prints, doesn't judge"]
fn bench_cpu() {
    use innards_engine::Event;
    // `DEVICE=highgain,crunchamp` for some of them.
    let only = std::env::var("DEVICE").unwrap_or_default();
    let x = &riff()[..frames(2.0)];
    // Something for the instruments: a busy beat, or a line.
    let beat = [36u8, 42, 38, 46, 41, 39, 48, 56];
    for d in DEVICES.iter().filter(|d| only.is_empty() || only.split(',').any(|id| id == d.id)) {
        let mut costs = Vec::new();
        for p in std::iter::once(Preset::new("(default)", &[], &[])).chain((d.presets)()) {
            let rig = || {
                let mut r = Rig::with(d, &p, &[]);
                // Whatever has nothing to do comes to rest first.
                r.notes(3.0, &[]);
                r.warm_up(x);
                r.notes = (0..16).map(|i| (r.now() + i as f32 * 0.125, Event::on(if d.id == "breadboard" { beat[i % 8] } else { 36 + (i % 5) as u8 }, 0.9))).collect();
                r
            };
            costs.push((cpu(rig, x), p.name));
        }
        let dearest = costs.iter().max_by(|a, b| a.0.total_cmp(&b.0)).expect("a preset");
        println!("{:<14} default {:5.2} %  dearest {:5.2} % ({})", d.id, costs[0].0, dearest.0, dearest.1);
    }
}

#[test]
#[ignore = "prints, doesn't judge"]
fn bench_kit_cpu() {
    use innards_engine::Event;
    let x = vec![0.0; frames(2.0)];
    for keys in [&[][..], &[36], &[38], &[39], &[45], &[42], &[56]] {
        let rig = || {
            let mut r = Rig::new("breadboard", &[]);
            // Long enough for everything else to come to rest.
            r.notes(3.0, &[]);
            r.notes = (0..8).flat_map(|i| keys.iter().map(move |k| (3.0 + i as f32 * 0.25, Event::on(*k, 0.9)))).collect();
            r
        };
        println!("{keys:?} {:.2} %", cpu(rig, &x));
    }
}

#[test]
#[ignore = "prints, doesn't judge"]
fn bench_kernels() {
    use innards_dsp::Config;
    use innards_engine::PatchBuilder;
    let x = riff();
    for k in ["dcblock", "delay", "eqband", "eq8", "room", "gate", "spring", "follow", "comp", "tremolo", "lfo", "osc", "slew", "instep", "svf"] {
        let mut b = PatchBuilder::new("t");
        let (l, r) = (b.input("left"), b.input("right"));
        let d = innards_dsp::KernelSpec::new(k).def().unwrap();
        let mut out = b.add(l, r);
        for n in 0..10 {
            let mut w = vec![(d.inputs[0].name, l)];
            if d.inputs.get(1).is_some_and(|p| p.name == "right") {
                w.push(("right", r));
            }
            let c = b.kernel(&format!("k{n}"), k, Config::default(), &w);
            out = b.add(out, c.first());
        }
        b.output("left", out);
        b.output("right", out);
        let patch = b.build();
        let rig = || {
            let (host, engine) = innards_engine::Host::new(&patch, innards_engine::CompileOptions::new(SR, 1), Default::default()).unwrap();
            Rig::from(host, engine)
        };
        println!("{k:<10} {:.3} %", cpu(rig, &x) / 10.0);
    }
}

/// Knobs from the environment: `SET="mix=0.5,level=3"`.
fn settings() -> Vec<(&'static str, f32)> {
    let set: &'static str = std::env::var("SET").unwrap_or_default().leak();
    set.split(',').filter_map(|p| p.split_once('=')).map(|(k, v)| (k, v.parse().expect("a number"))).collect()
}

/// Turns knobs one after the other: `DEVICE=wah KNOBS=pedal,push SOURCE=riff`.
/// `SET` holds others in place.
#[test]
#[ignore = "prints, doesn't judge"]
fn bench_knobs() {
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let set = settings();
    for id in var("DEVICE").split(',') {
        let p = crate::patch(id).expect("DEVICE");
        let mut specs = Vec::new();
        check::params(&p, &mut specs);
        let x = source(&var("SOURCE"));
        let s = sine(220.0, 0.25, SR, frames(1.0));
        println!("{:<28} {}", var("SOURCE"), describe(&x));
        let look = |name: &str, v: f32| {
            let knobs: Vec<(&str, f32)> = set.iter().copied().chain((!name.is_empty()).then_some((name, v))).collect();
            let y = play(id, &knobs, &x);
            let t = play(id, &knobs, &s);
            let dc = y.iter().sum::<f32>() / y.len() as f32;
            println!("{:<28} {}  dc {dc:6.3}  harm {}", format!("{id} {name} {v:.2}"), describe(&y), list(&harmonics(&t[frames(0.4)..], 220.0, 6)[1..]));
        };
        look("", 0.0);
        for name in var("KNOBS").split(',').filter(|n| !n.is_empty()) {
            let k = specs.iter().find(|k| k.name == name).expect("KNOBS");
            for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                look(name, k.min + (k.max - k.min) * t);
            }
        }
    }
}

/// Devices that mix the clean sound back in do so in step and the right way
/// up: half and half is never much quieter than the quieter of the two.
#[test]
fn blends_dont_hollow_out() {
    let mut bad = Vec::new();
    for d in DEVICES {
        let mut specs = Vec::new();
        check::params(&(d.build)(), &mut specs);
        let Some(k) = specs.iter().find(|k| ["mix", "blend"].contains(&k.name.as_str())) else { continue };
        for hz in [90.0, 220.0, 700.0] {
            let x = sine(hz, 0.05, SR, frames(1.0));
            let level = |v: f32| db(innards_dsp::testkit::tone(&play(d.id, &[(&k.name, v)], &x)[frames(0.5)..], hz, SR) / 0.05);
            let at = [0.0, 0.5, 1.0].map(level);
            println!("{:<14} {hz:4.0} Hz  dry {:6.1}  both {:6.1}  wet {:6.1}", d.id, at[0], at[1], at[2]);
            // Filters turn the phase by design.
            if at[1] < at[0].min(at[2]) - 3.0 && !["circuitfilter", "wah", "ringmod"].contains(&d.id) {
                bad.push(format!("{} at {hz} Hz", d.id));
            }
        }
    }
    assert!(bad.is_empty(), "hollow: {bad:?}");
}

/// Seconds until a sound has died down by `db`.
fn fades(y: &[f32], down: f32) -> f32 {
    let top = peak(y);
    let floor = top * 10f32.powf(-down / 20.0);
    (y.chunks(240).rposition(|c| peak(c) > floor).unwrap_or(0) + 1) as f32 * 0.005
}

/// Loudest partial between two frequencies.
fn main_tone(y: &[f32], lo: f32, hi: f32) -> f32 {
    let (bin, a) = innards_dsp::testkit::spectrum(y, SR);
    let top = a.iter().enumerate().filter(|(i, _)| (lo..hi).contains(&(*i as f32 * bin))).max_by(|x, y| x.1.total_cmp(y.1));
    top.map_or(0.0, |(i, _)| i as f32 * bin)
}

#[test]
#[ignore = "prints, doesn't judge"]
fn bench_kit() {
    use innards_engine::Event;
    let set = settings();
    for (name, key) in [("kick", 36), ("snare", 38), ("clap", 39), ("low tom", 41), ("mid tom", 45), ("high tom", 48), ("closed", 42), ("open", 46), ("cowbell", 56)] {
        let hit = |v: f32| Rig::new("breadboard", &set).notes(3.0, &[(0.1, Event::on(key, v)), (0.2, Event::off(key))])[frames(0.1)..].to_vec();
        let y = hit(0.8);
        let roll: Vec<_> = (0..32).flat_map(|i| [(0.1 + i as f32 * 0.05, Event::on(key, 0.8)), (0.12 + i as f32 * 0.05, Event::off(key))]).collect();
        let r = Rig::new("breadboard", &set).notes(2.0, &roll);
        println!(
            "{name:<9} peak {:5.1}  soft {:5.1}  hard {:5.1}  -20 dB {:.3} s  -60 dB {:.3} s  tone {:5.0} Hz  roll peak {:5.1}  octaves {}",
            db(peak(&y)), db(peak(&hit(0.3))), db(peak(&hit(1.0))), fades(&y, 20.0), fades(&y, 60.0),
            main_tone(&centred(&y), 30.0, 15000.0), db(peak(&r)), list(&hit_octaves(&y))
        );
    }
    let rest = Rig::new("breadboard", &set).notes(4.0, &[(0.1, Event::on(56, 0.8))]);
    println!("silence {:.1} dB", db(peak(&rest[frames(3.0)..])));
}

#[test]
#[ignore = "prints, doesn't judge"]
fn bench_mono() {
    use innards_engine::Event;
    let look = |knob: &str, v: f32| {
        let knobs = if knob.is_empty() { vec![] } else { vec![(knob, v)] };
        for key in [28u8, 40, 64] {
            let y = Rig::new("laddermono", &knobs).notes(1.6, &[(0.0, Event::on(key, 0.8)), (1.2, Event::off(key))]);
            println!("{knob:>10} {v:6.1} key {key} {}", describe(&y));
        }
    };
    look("", 0.0);
    for r in [0.0, 5.0, 8.0, 10.0] {
        look("resonance", r);
    }
    for p in [-18.0, 18.0] {
        look("push", p);
    }
}

// ---- what must stay true --------------------------------------------------

const AMPS: [&str; 4] = ["cleanamp", "crunchamp", "highgain", "bassamp"];
const PEDALS: [&str; 5] = ["overdrive", "distortion", "germanium", "silicon", "octavefuzz"];

fn is_effect(id: &str) -> bool {
    crate::patch(id).is_some_and(|p| !p.inputs.is_empty())
}

/// What each effect is meant to be fed with.
fn food(id: &str) -> Vec<f32> {
    source(match id {
        "bassamp" => "bass",
        "fetcomp" => "drums",
        _ => "riff",
    })
}

/// Switching a device on changes the sound, not the volume.
#[test]
fn defaults_are_as_loud_as_bypass() {
    let mut bad = Vec::new();
    for d in DEVICES.iter().filter(|d| is_effect(d.id)) {
        let x = food(d.id);
        let y = play(d.id, &[], &x);
        let (jump, top) = (lufs(&y) - lufs(&x), db(peak(&y)));
        let dc = db(y.iter().sum::<f32>().abs() / y.len() as f32);
        println!("{:<14} {jump:+5.1} LU  peak {top:5.1} dB  dc {dc:6.1} dB", d.id);
        if jump.abs() > 3.0 || top > 0.0 || dc > -50.0 {
            bad.push(d.id);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Nothing hums, whistles or drifts while nobody plays.
#[test]
fn silence_stays_silent() {
    for d in DEVICES {
        let quiet = vec![0.0; frames(2.0)];
        let y = Rig::new(d.id, &[]).stereo(&quiet, &quiet, &[]).0;
        let floor = db(peak(&y[frames(1.0)..]));
        println!("{:<14} {floor:6.1} dB", d.id);
        assert!(floor < -80.0, "{}: {floor}", d.id);
    }
}

#[test]
fn cabinets_end_where_speakers_do() {
    for id in ["cleanamp", "crunchamp", "highgain"] {
        let r = response(id, &[("room", 0.0), ("gain", 1.0), ("gate", -80.0)][..if id == "highgain" { 3 } else { 2 }], 0.002, &[110.0, 400.0, 1000.0, 3000.0, 8000.0, 12_000.0]);
        println!("{id:<10} {}", list(&r));
        assert!(r[4] < r[2] - 12.0 && r[5] < r[2] - 24.0, "{id}: fizz above the speaker");
        assert!(r[0] > r[2] - 15.0, "{id}: no body");
    }
}

/// More gain is more harmonics, over the whole travel.
#[test]
fn drive_knobs_work_all_the_way() {
    let x = sine(220.0, 0.15, SR, frames(1.0));
    for (id, knob) in AMPS.map(|a| (a, "gain")).into_iter().chain([("overdrive", "drive"), ("distortion", "drive"), ("germanium", "fuzz"), ("silicon", "fuzz")]) {
        let dirt: Vec<f32> = [0.0, 3.3, 6.7, 10.0]
            .iter()
            .map(|v| {
                let mut knobs = vec![(knob, *v)];
                knobs.push(if id == "bassamp" { ("blend", 1.0) } else if AMPS.contains(&id) { ("room", 0.0) } else { ("tone", 5.0) });
                knobs.retain(|k| k.0 != "tone" || id != "distortion");
                let y = play(id, &knobs, &x);
                let h = harmonics(&y[frames(0.5)..], 220.0, 8);
                10.0 * h[1..].iter().map(|d| 10f32.powf(d / 10.0)).sum::<f32>().log10()
            })
            .collect();
        println!("{id:<12} harmonics {} dB", list(&dirt));
        assert!(dirt.windows(2).all(|w| w[1] > w[0] - 1.5), "{id}: {dirt:?}");
        assert!(dirt[3] > dirt[0] + 5.0, "{id}: {dirt:?}");
    }
}

/// Root and fifth beat against each other in every distortion; what they
/// make below the root must stay well under the chord.
#[test]
fn power_chords_stay_defined() {
    let x = guitar(1.5, &power_chord(0.0, 45.0, 1.4));
    for id in ["cleanamp", "crunchamp", "highgain"] {
        let y = play(id, &[("room", 0.0)], &x);
        let body = &y[frames(0.1)..];
        let mud = band(body, 25.0, 85.0) - band(body, 85.0, 5000.0);
        let first = db(rms(&y[frames(0.1)..frames(0.4)]));
        let last = db(rms(&y[frames(0.9)..frames(1.2)]));
        println!("{id:<10} mud {mud:5.1} dB  sustain {:5.1} dB", last - first);
        assert!(mud < -10.0, "{id}: {mud}");
    }
}

/// Palm mutes stop dead, are as loud as the chords, and the pauses of a
/// noisy guitar are quiet.
#[test]
fn high_gain_is_tight() {
    let chord = guitar(1.5, &power_chord(0.0, 40.0, 1.4));
    let mutes = guitar(1.6, &chugs(8, 40.0));
    let (loud, muted) = (lufs(&play("highgain", &[], &chord)), lufs(&play("highgain", &[], &mutes)));
    println!("chord {loud:.1} LUFS, mutes {muted:.1} LUFS");
    assert!((loud - muted).abs() < 5.0);
    let mut x = guitar(2.0, &power_chord(0.0, 40.0, 0.5));
    for (i, v) in x.iter_mut().enumerate() {
        *v += 0.0008 * (i as f32 * 12.9898).sin() * (i as f32 * 0.7).cos();
    }
    let open = play("highgain", &[("gate", -80.0), ("room", 0.0)], &x);
    let gated = play("highgain", &[("room", 0.0)], &x);
    let tail = frames(1.6)..;
    println!("hiss {:.1} dB, gated {:.1} dB", db(rms(&open[tail.clone()])), db(rms(&gated[tail.clone()])));
    assert!(db(rms(&gated[tail.clone()])) < db(rms(&open[tail])) - 30.0);
}

#[test]
fn distortion_doesnt_fold_back() {
    let hz = 1244.5;
    let x = sine(hz, 0.4, SR, frames(1.0));
    let mut bad = Vec::new();
    for (id, knob) in AMPS.map(|a| (a, "gain")).into_iter().chain(PEDALS.map(|p| (p, if ["overdrive", "distortion"].contains(&p) { "drive" } else { "fuzz" }))) {
        // Springs answer with tones of their own; that is not aliasing.
        let dry: &[(&str, f32)] = if id == "cleanamp" { &[("reverb", 0.0)] } else { &[] };
        let full: Vec<_> = dry.iter().copied().chain([(knob, 10.0)]).collect();
        let worst = impurity(&play(id, &full, &x)[frames(0.5)..], hz);
        let normal = impurity(&play(id, dry, &x)[frames(0.5)..], hz);
        println!("{id:<12} default {normal:6.1} dB  full {worst:6.1} dB");
        // A folded wave has the most overtones of all.
        if normal > if id == "octavefuzz" { -30.0 } else { -40.0 } {
            bad.push(id);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Turning a knob while a low tone plays adds nothing up high that neither
/// end of the turn has.
#[test]
fn knobs_turn_without_zipper() {
    let mut bad = Vec::new();
    let x = sine(110.0, 0.1, SR, frames(1.0));
    let steps = 60;
    for d in DEVICES.iter().filter(|d| is_effect(d.id)) {
        let mut specs = Vec::new();
        check::params(&(d.build)(), &mut specs);
        for k in specs.iter().filter(|k| k.max - k.min > 1.0 || k.max <= 1.0) {
            // Selectors and switches are meant to jump, and speeds move by themselves.
            if ["sync", "cycle", "speaker", "circuit"].contains(&k.name.as_str()) || k.name.contains("rate") {
                continue;
            }
            let fizz = |y: &[f32]| db(rms(&high(&y[frames(0.25)..])));
            let range = |t: f32| k.min + (k.max - k.min) * t;
            let ends = [0.25, 0.5, 0.75].map(|t| fizz(&play(d.id, &[(&k.name, range(t))], &x)));
            let mut rig = Rig::new(d.id, &[(&k.name, range(0.25))]);
            let mut y = rig.play(&x[..frames(0.25)]);
            for (i, part) in x[frames(0.25)..].chunks(frames(0.75) / steps).enumerate() {
                rig.set(&k.name, range(0.25 + 0.5 * (i as f32 / steps as f32).min(1.0)));
                y.extend(rig.play(part));
            }
            let (moving, still) = (fizz(&y), ends.into_iter().fold(-200.0, f32::max));
            if moving > (still + 6.0).max(-72.0) {
                bad.push(format!("{} {}: {moving:.0} dB, at rest {still:.0}", d.id, k.name));
            }
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// What lies above 9 kHz.
fn high(x: &[f32]) -> Vec<f32> {
    use innards_dsp::testkit::spectrum;
    let (bin, a) = spectrum(x, SR);
    a.iter().skip((9000.0 / bin) as usize).copied().collect()
}

/// The kit: every drum at its pitch, soft notes soft but there, rolls no
/// louder than twice a hit, true silence in between.
#[test]
fn kit_behaves() {
    use innards_engine::Event;
    let play = |notes: &[(f32, Event)], s: f32| Rig::new("breadboard", &[]).notes(s, notes);
    let mut toms = Vec::new();
    for (name, key, lo, hi) in [("kick", 36, 40.0, 75.0), ("snare", 38, 140.0, 400.0), ("clap", 39, 700.0, 3000.0), ("low tom", 41, 70.0, 120.0), ("mid tom", 45, 110.0, 170.0), ("high tom", 48, 150.0, 260.0), ("closed hat", 42, 5000.0, 16_000.0), ("open hat", 46, 5000.0, 16_000.0), ("cowbell", 56, 500.0, 3000.0)] {
        let hit = |v: f32| play(&[(0.1, Event::on(key, v)), (0.2, Event::off(key))], 2.5)[frames(0.1)..].to_vec();
        let (soft, y) = (db(peak(&hit(0.25))), hit(0.9));
        let hard = db(peak(&y));
        let hz = main_tone(&centred(&y), 30.0, 16_000.0);
        let roll: Vec<_> = (0..40).flat_map(|i| [(0.1 + i as f32 * 0.04, Event::on(key, 0.9)), (0.12 + i as f32 * 0.04, Event::off(key))]).collect();
        let rolled = db(peak(&play(&roll, 2.0)));
        println!("{name:<10} {hz:5.0} Hz  soft {soft:5.1}  hard {hard:5.1}  roll {rolled:5.1} dB  gone after {:.2} s", fades(&y, 60.0));
        assert!((lo..hi).contains(&hz), "{name} at {hz} Hz");
        assert!((4.0..25.0).contains(&(hard - soft)), "{name}: velocity makes {} dB", hard - soft);
        assert!(rolled < hard + 6.0 && rolled < 2.0, "{name}: roll at {rolled}");
        assert!(peak(&y[y.len() - 4800..]) < 1e-4, "{name} doesn't end");
        if name.contains("tom") {
            toms.push(hz);
        }
    }
    assert!(toms[0] * 1.15 < toms[1] && toms[1] * 1.15 < toms[2]);
}

/// The closed hat shuts the open one.
#[test]
fn hats_choke() {
    use innards_engine::Event;
    let open = [(0.1, Event::on(46, 0.9)), (0.12, Event::off(46))];
    let mut both = open.to_vec();
    both.extend([(0.2, Event::on(42, 0.3)), (0.22, Event::off(42))]);
    let late = |n: &[(f32, Event)]| rms(&Rig::new("breadboard", &[]).notes(0.5, n)[frames(0.32)..frames(0.4)]);
    assert!(late(&both) < 0.1 * late(&open));
}

/// The ladder is tuned: with full resonance it whistles where the cutoff
/// knob says, and an octave higher an octave up the keyboard.
#[test]
fn ladder_mono_whistles_in_tune() {
    use innards_engine::Event;
    let whistle = |key: u8| {
        let knobs = [("resonance", 10.0), ("cutoff", 800.0), ("env", 0.0), ("key follow", 1.0), ("wave 1", 0.0), ("level 2", 0.0), ("sub", 0.0), ("noise", 0.02), ("push", -18.0)];
        let y = Rig::new("laddermono", &knobs).notes(1.5, &[(0.0, Event::on(key, 0.8))]);
        main_tone(&y[frames(0.3)..], 300.0, 8000.0)
    };
    let (low, high) = (whistle(48), whistle(60));
    println!("whistles at {low:.0} Hz, an octave up at {high:.0} Hz");
    assert!((low / 800.0).log2().abs() < 0.15, "{low}");
    assert!(((high / low).log2() - 1.0).abs() < 0.1, "{high}");
}

/// Both sides of the compressor duck together, whichever one is loud.
#[test]
fn compressor_keeps_the_picture() {
    let n = frames(1.0);
    let steady = sine(500.0, 0.1, SR, n);
    let loud: Vec<f32> = sine(90.0, 0.9, SR, n).iter().enumerate().map(|(i, v)| if i > n / 2 { *v } else { 0.0 }).collect();
    let (_, right) = Rig::new("fetcomp", &[("squeeze", 8.0)]).stereo(&loud, &steady, &[]);
    let at = |from: f32| db(innards_dsp::testkit::tone(&right[frames(from)..frames(from + 0.25)], 500.0, SR));
    println!("right side {:.1} dB, {:.1} dB while the left is loud", at(0.2), at(0.7));
    assert!(at(0.7) < at(0.2) - 3.0);
}

/// An unselected filter costs nothing, and choosing another one doesn't click.
#[test]
fn filter_circuits_change_places_quietly() {
    let x = sine(110.0, 0.1, SR, frames(0.5));
    let mut rig = Rig::new("circuitfilter", &[("follow", 0.0)]);
    rig.play(&x);
    for k in [1.0, 2.0, 3.0, 0.0] {
        rig.set("circuit", k);
        let y = rig.play(&x);
        assert!(peak(&y) < 0.35, "circuit {k}: {}", peak(&y));
        assert!(db(rms(&high(&y))) < -70.0, "circuit {k} clicks: {}", db(rms(&high(&y))));
    }
}
