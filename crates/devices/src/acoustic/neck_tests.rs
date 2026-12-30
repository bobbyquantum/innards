//! A long look at fretted and slid strings: what a listener would notice in a
//! guitar that has to carry a song alone.

use super::DEVICES;
use super::bench::*;
use crate::Preset;

const OPEN: [u8; 6] = [40, 45, 50, 55, 59, 64];

fn find(id: &str) -> &'static crate::DeviceDef {
    DEVICES.iter().find(|d| d.id == id).expect("listed")
}

fn preset(id: &str, name: &str) -> Preset {
    (find(id).presets)().into_iter().find(|p| p.name == name).unwrap_or_default()
}

fn hz(key: u8) -> f32 {
    440.0 * ((key as f32 - 69.0) / 12.0).exp2()
}

/// Where the `n`th overtone really is, relative to n·f0, in cents.
fn stretch(x: &[f32], f0: f32, n: u32) -> f32 {
    cents_off(x, f0 * n as f32)
}

/// FNV over the bits of everything the presets of the guitar play.
fn fingerprint(p: Preset) -> u64 {
    let mut score = chord(&[40, 47, 52, 56, 59, 64], 0.8, 0.0, 0.9);
    score.extend(note(59, 0.5, 1.0, 1.4));
    score.extend(note(45, 0.95, 1.2, 1.3));
    let (l, r, _) = Player::new(find("strum")).preset(p).play(&score, 2.0);
    l.iter().chain(&r).fold(0xcbf2_9ce4_8422_2325, |h, v| (h ^ v.to_bits() as u64).wrapping_mul(0x100_0000_01b3))
}

#[test]
#[ignore = "prints measurements"]
fn fingerprints() {
    println!("(\"\", {:#x}),", fingerprint(Preset::default()));
    for p in (find("strum").presets)() {
        let name = p.name;
        println!("(\"{name}\", {:#x}),", fingerprint(p));
    }
}

/// `PRE="campfire" cargo test -p innards-devices neck_page -- --ignored --nocapture`
#[test]
#[ignore = "prints measurements"]
fn neck_page() {
    let name = std::env::var("PRE").unwrap_or_default();
    let id = std::env::var("DEV").unwrap_or("strum".into());
    let p = Player::new(find(&id)).preset(preset(&id, &name)).dry();
    println!("key   T60 of partials 1, 2, 3, 5, 8, 12: early (.1-.5 s) / late (1.5-3 s) | overtones 3 6 10 sharp by cents");
    for key in OPEN {
        let x = p.mono(&note(key, 0.75, 0.0, 6.0), 6.0);
        print!("{key:>3} ");
        for n in [1, 2, 3, 5, 8, 12] {
            let f = hz(key) * n as f32;
            let lev = |a: f32| partial(at(&x, a, a + 0.12), f);
            let slope = |a: f32, b: f32| 60.0 * (b - a) / (lev(a) - lev(b)).max(0.05);
            print!(" {:>4.1}/{:<4.1}", slope(0.1, 0.5).min(99.0), slope(1.5, 3.0).min(99.0));
        }
        println!(" | {}", [3, 6, 10].map(|n| format!("{:>5.1}", stretch(at(&x, 0.05, 0.8), hz(key), n))).join(" "));
    }
    println!("beats: how far partials 1-3 swing around their fall between .3 and 3 s, dB");
    for key in OPEN {
        let x = p.mono(&note(key, 0.75, 0.0, 4.0), 4.0);
        let swing = [1, 2, 3].map(|n| {
            let lev: Vec<f32> = (0..27).map(|i| 0.3 + 0.1 * i as f32).map(|t| partial(at(&x, t, t + 0.15), hz(key) * n as f32)).collect();
            let (a, b) = (lev[0], lev[26]);
            lev.iter().enumerate().map(|(i, v)| (v - (a + (b - a) * i as f32 / 26.0)).abs()).fold(0.0, f32::max)
        });
        println!("{key:>3} {swing:.1?}");
    }
    println!("touch: centroid of the first .15 s and level at velocity .2 .4 .6 .8 1");
    for key in [45, 59, 67] {
        let t = [0.2, 0.4, 0.6, 0.8, 1.0].map(|v| {
            let x = p.mono(&note(key, v, 0.0, 1.0), 0.6);
            format!("{:.0} Hz {:.1} dB", centroid(at(&x, 0.0, 0.15)), loudness(&x))
        });
        println!("{key:>3} {}", t.join("  "));
    }
    // Every key played alike: what the box adds shows in the levels.
    println!("box: level of the fundamental, key by key (dB)");
    for row in (40..=76).collect::<Vec<u8>>().chunks(13) {
        println!("{}", row.iter().map(|k| {
            let x = p.mono(&note(*k, 0.7, 0.0, 0.5), 0.5);
            format!("{:.0}Hz {:.0}", hz(*k), partial(at(&x, 0.02, 0.3), hz(*k)))
        }).collect::<Vec<_>>().join("  "));
    }
    println!("cpu: 1 note {:.2} %, 6 notes {:.2} %", cost(&p, 1), cost(&p, 6));
}

/// What these presets sounded like before the guitar learned to play alone.
/// Songs rest on them. Other processors round differently in the last digit;
/// what songs sound like there is compared in `old.rs` of innards-content.
#[test]
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn old_presets_have_not_moved() {
    let was = [
        ("", 0xa5dda1749887bb22u64),
        ("campfire", 0x40802947ef2c70f3),
        ("fingers on nylon", 0x67888237d49be2c3),
        ("twelve in open air", 0x70d1c12aa97b3447),
        ("two takes", 0xe28f13b35eabc133),
        ("clean single coil", 0x57035a3b2bada300),
        ("ready for the amp", 0x488860634893d6d1),
        ("chug", 0xd8bc8570d508a07d),
        ("muted arpeggio", 0xfb74d520572651fa),
        ("smoky archtop", 0xf8d2321ccdc2c0df),
        ("small and old", 0xf1eed77bfc1550fb),
    ];
    let moved: Vec<_> = was.iter().filter(|(name, print)| fingerprint(preset("strum", name)) != *print).map(|w| w.0).collect();
    assert!(moved.is_empty(), "{moved:?} sound different");
}

/// Third-octave balance of a strummed E chord against what microphones in
/// front of steel strings usually hear, and what the left hand adds.
#[test]
#[ignore = "prints measurements"]
fn strummed_balance() {
    let only = std::env::var("PRE").unwrap_or_default();
    for p in (find("strum").presets)().into_iter().filter(|p| only.is_empty() || only.contains(p.name)) {
        let name = p.name;
        let p = Player::new(find("strum")).preset(p).dry();
        let mut score = Score::new();
        for beat in 0..4 {
            for (i, k) in [40u8, 47, 52, 56, 59, 64].iter().enumerate() {
                let t = beat as f32 * 0.5 + i as f32 * 0.008;
                score.extend(note(*k, 0.7, t, t + 0.48));
            }
        }
        let (l, r, _) = p.play(&score, 2.4);
        let x: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
        let (bin, a) = innards_dsp::testkit::spectrum(&x[..65536], SR);
        let band = |f: f32| {
            let (lo, hi) = ((f * 0.841 / bin) as usize, (f * 1.189 / bin) as usize);
            10.0 * a[lo..hi].iter().map(|v| v * v).sum::<f32>().max(1e-20).log10()
        };
        let bands = [100.0, 141.0, 200.0, 283.0, 400.0, 566.0, 800.0, 1131.0, 1600.0, 2263.0, 3200.0, 4525.0, 6400.0, 9050.0];
        let top = bands.iter().map(|f| band(*f)).fold(-200.0, f32::max);
        let row: String = bands.iter().map(|f| format!("{:>5.0}", band(*f) - top)).collect();
        println!("{name:<26} loud {:>6.1} peak {:.2} {row}", loudness(&x), innards_dsp::testkit::peak(&x));
    }
}

/// Pitch in cents above `from`, every 20 ms.
fn path(x: &[f32], from: u8, start: f32, end: f32) -> Vec<f32> {
    let steps = ((end - start) / 0.02) as usize;
    (0..steps)
        .map(|i| {
            let w = at(x, start + i as f32 * 0.02, start + i as f32 * 0.02 + 0.06);
            let scan = |c: f32| partial(w, hz(from) * (c / 1200.0).exp2());
            (-60..=260).step_by(10).map(|c| c as f32).max_by(|a, b| scan(*a).total_cmp(&scan(*b))).unwrap_or(0.0)
        })
        .collect()
}

fn slid(key: u8, vel: f32, on: f32, off: f32) -> Score {
    vec![(on, innards_engine::Event::NoteOn { key, velocity: vel, syllable: 0, slide: true }), (off, innards_engine::Event::off(key))]
}

/// A hammer-on is there at once and quieter than a pluck; a slide passes the
/// frets; a bend passes everything.
#[test]
fn the_left_hand_plays_too() {
    let p = Player::new(find("strum")).preset(preset("strum", "porch dreadnought")).dry();
    let mut score = note(69, 0.7, 0.0, 0.5);
    score.extend(slid(71, 0.7, 0.5, 1.2));
    let x = p.mono(&score, 1.2);
    let way = path(&x, 69, 0.3, 0.8);
    assert!(way[0].abs() < 20.0 && (way[way.len() - 1] - 200.0).abs() < 20.0, "{way:?}");
    let passing = way.iter().filter(|c| (40.0..160.0).contains(*c)).count();
    assert!(passing <= 3, "a hammer-on doesn't glide: {way:?}");
    let plucked = p.mono(&note(71, 0.7, 0.0, 0.7), 0.7);
    let (tapped, plucked) = (centroid(at(&x, 0.5, 0.6)), centroid(at(&plucked, 0.0, 0.1)));
    assert!(tapped < plucked, "{tapped} Hz tapped, {plucked} Hz plucked");

    let steel = Player::new(find("steel")).dry().set(&[("vibrato", 0.0), ("settle", 0.0), ("springs", 0.0)]);
    // One string goes up a whole tone, one a semitone, one stays.
    let mut score = chord(&[50, 59, 64], 0.7, 0.0, 0.5);
    for (key, vel) in [(50, 0.05), (61, 0.05), (65, 0.05)] {
        score.extend(slid(key, vel, 0.5, 1.6));
    }
    let x = steel.mono(&score, 1.6);
    let end = at(&x, 1.0, 1.5);
    for goal in [50, 61, 65] {
        let level = |cents: f32| partial(end, hz(goal) * (cents / 1200.0).exp2());
        let beside = [-100.0, -60.0, 60.0].map(level);
        assert!(beside.iter().all(|b| level(0.0) > b + 6.0), "nothing arrived at {goal}: {} and {beside:?} beside it", level(0.0));
    }
}

#[test]
fn a_real_string_blooms() {
    let fall = |name: &str| {
        let p = Player::new(find("strum")).preset(preset("strum", name)).dry().set(&[("open strings", 0.0)]);
        let x = p.mono(&note(45, 0.8, 0.0, 6.0), 6.0);
        t60(&x, 2.5, 5.0) / t60(&x, 0.1, 0.7)
    };
    let (light, whole) = (fall("campfire"), fall("porch dreadnought"));
    println!("late against early decay: campfire {light:.2}, porch dreadnought {whole:.2}");
    assert!(whole > light * 1.2, "{whole} against {light}");
}

/// How long the steel sings: one chord left alone, and one that keeps moving.
#[test]
fn a_slid_chord_sings_on() {
    let p = Player::new(find("steel")).preset(preset("steel", "last light on the wires")).dry().set(&[("springs", 0.0)]);
    let still = chord(&[60, 64, 72], 0.6, 0.0, 9.0);
    let mut moving = Score::new();
    for (i, (at, keys)) in [(0.0, [59, 62, 74]), (3.0, [60, 64, 72]), (6.0, [59, 67, 71])].iter().enumerate() {
        for k in keys {
            if i == 0 { moving.extend(note(*k, 0.6, *at, 3.0)) } else { moving.extend(slid(*k, 0.5, *at, at + 3.0)) }
        }
    }
    let level = |x: &[f32]| -> Vec<f32> { (0..9).map(|s| dbs(innards_dsp::testkit::rms(at(x, s as f32 + 0.3, s as f32 + 0.9)))).collect() };
    let (still, moving) = (level(&p.mono(&still, 9.0)), level(&p.mono(&moving, 9.0)));
    println!("still  {:.1?}", level(&p.mono(&chord(&[60, 64, 72], 0.6, 0.0, 9.0), 9.0)));
    println!("still  {still:.1?}\nmoving {moving:.1?}");
    assert!(still[6] > still[1] - 24.0, "{still:?}");
    assert!(moving[7] > moving[1] - 16.0, "{moving:?}");
}

/// Nobody plays to the tick: a slide that comes a little early or late still
/// ends on its note.
#[test]
fn slides_need_not_touch_exactly() {
    let p = Player::new(find("steel")).preset(preset("steel", "hubcap")).dry().set(&[("vibrato", 0.0), ("settle", 0.0)]);
    for (from, to) in [(67, 69), (66, 64)] {
        for gap in [-0.02, -0.003, 0.0, 0.003, 0.02] {
            let mut score = note(from, 0.7, 0.0, 0.3);
            score.extend(slid(to, 0.7, 0.3 + gap, 1.3));
            let x = p.mono(&score, 1.3);
            let end = at(&x, 0.7, 1.2);
            let level = |k: f32| partial(end, 440.0 * ((k - 69.0) / 12.0).exp2());
            let row: Vec<f32> = (-4..=4).map(|c| level(to as f32 + c as f32 * 0.5)).collect();
            assert!(row.iter().enumerate().all(|(i, l)| i == 4 || *l < row[4] - 12.0), "{from} to {to} with a gap of {gap} s: {row:.0?}");
        }
    }
}

/// A note picked on a string that still rings starts like any other. The
/// volume pedal used to stand open then, and the pick burst out through it, up
/// to 18 dB too loud.
#[test]
fn a_pick_on_a_ringing_string_is_no_louder() {
    use innards_dsp::testkit::{peak, rms};
    // The knobs need a moment to arrive.
    const ON: f32 = 0.3;
    for p in (find("steel").presets)() {
        let name = p.name;
        let p = Player::new(find("steel")).preset(p).dry().set(&[("springs", 0.0), ("vibrato", 0.0), ("settle", 0.0)]);
        let alone = p.mono(&note(64, 0.6, ON, ON + 1.0), ON + 1.0);
        let first = |x: &[f32], t: f32| dbs(peak(at(x, t, t + 0.25)));
        let stands = |x: &[f32], t: f32| dbs(rms(at(x, t + 0.5, t + 1.0)));
        for long in [0.4, 2.0, 7.0] {
            let again = ON + long;
            let mut score = note(60, 0.6, ON, again);
            score.extend(note(64, 0.6, again, again + 1.0));
            let x = p.mono(&score, again + 1.0);
            let before = dbs(peak(at(&x, again - 0.1, again)));
            let pick = [first(&x, again), first(&alone, ON)];
            let level = [stands(&x, again), stands(&alone, ON)];
            println!("{name:<26} after {long} s: {before:.1} before; pick {pick:.1?}, level {level:.1?}");
            assert!(pick[0] < pick[1].max(before) + 2.0, "{name}: the pick after {long} s is at {pick:.1?} dB");
            assert!((level[0] - level[1]).abs() < 4.0, "{name}: after {long} s the note stands at {level:.1?} dB");
        }
    }
}
