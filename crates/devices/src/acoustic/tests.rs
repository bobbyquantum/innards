use super::DEVICES;
use innards_dsp::testkit::rms;
use innards_engine::Event;

use super::bench::*;
use crate::{DeviceDef, check};

/// The devices named in DEV=bowed,wind, or all of them.
fn chosen() -> Vec<DeviceDef> {
    let only = std::env::var("DEV").unwrap_or_default();
    let wanted = |d: &&DeviceDef| only.is_empty() || only.split(',').any(|o| o == d.id);
    DEVICES.iter().filter(wanted).map(|d| DeviceDef { ..*d }).collect()
}

#[test]
fn every_preset_passes() {
    check::check(&chosen(), &Default::default());
}

#[test]
fn they_play_like_instruments() {
    let exams = [
        Exam { id: "strum", keys: &[40, 52, 64, 76, 88], brighter: 1.3, dies: true, gone: 1.0 },
        Exam { id: "steel", keys: &[43, 52, 60, 69, 79], brighter: 1.3, dies: true, gone: 3.2 },
        Exam { id: "upright", keys: &[28, 36, 43, 55, 67], brighter: 1.3, dies: true, gone: 1.0 },
        Exam { id: "contrabass", keys: &[28, 33, 38, 43, 50, 55], brighter: 1.3, dies: true, gone: 1.0 },
        Exam { id: "bowed", keys: &[36, 48, 60, 72, 84, 96], brighter: 1.15, dies: false, gone: 1.8 },
        Exam { id: "ensemble.strings", keys: &[36, 48, 60, 72, 84, 96], brighter: 1.5, dies: false, gone: 2.0 },
        Exam { id: "wind", keys: &[48, 60, 72, 84], brighter: 1.15, dies: false, gone: 1.0 },
        Exam { id: "horns", keys: &[36, 48, 60, 72, 84], brighter: 1.3, dies: false, gone: 1.0 },
        Exam { id: "harp", keys: &[28, 40, 52, 64, 76, 88, 96], brighter: 1.3, dies: true, gone: 4.0 },
        Exam { id: "sitar", keys: &[43, 55, 67, 79, 84], brighter: 1.3, dies: true, gone: 1.0 },
        Exam { id: "mallets", keys: &[48, 60, 72, 84, 96], brighter: 1.3, dies: true, gone: 3.0 },
        Exam { id: "bells", keys: &[48, 60, 72, 84, 96], brighter: 1.3, dies: true, gone: 14.0 },
    ];
    sit(&chosen(), &exams);
}

#[test]
fn no_knob_blows_up() {
    turn_every_knob(&chosen());
}

/// Numbers to read, not to assert: `cargo test pages -- --ignored --nocapture`.
#[test]
#[ignore = "prints measurements"]
fn pages() {
    for d in chosen() {
        // PRE=name looks at a preset instead of the bare instrument.
        let name = std::env::var("PRE").unwrap_or_default();
        let preset = (d.presets)().into_iter().find(|p| p.name == name).unwrap_or_default();
        page(&Player::new(&d).preset(preset).dry(), &[28, 36, 48, 60, 72, 84, 96]);
    }
}

#[test]
#[ignore = "prints measurements"]
fn cost_of_chords() {
    for d in chosen() {
        let p = Player::new(&d);
        println!("{:<17} nothing {:.2} %  4 notes {:.2} %  8 notes {:.2} %", d.id, cost(&p, 0), cost(&p, 4), cost(&p, 8));
    }
}

/// Lowest to highest level of stretches of `seconds` between two times, dB.
fn unrest(x: &[f32], from: f32, to: f32, seconds: f32) -> f32 {
    let steps = ((to - from) / seconds) as usize;
    let levels: Vec<f32> = (0..steps).map(|i| from + i as f32 * seconds).map(|t| loudness(at(x, t, t + seconds))).collect();
    levels.iter().copied().fold(f32::MIN, f32::max) - levels.iter().copied().fold(f32::MAX, f32::min)
}

/// Loudness of the same note played eight times, lowest to highest, dB.
fn spread_of_repeats(p: &Player, key: u8) -> f32 {
    let score: Score = (0..8).flat_map(|i| note(key, 0.7, i as f32, i as f32 + 0.6)).collect();
    let x = p.mono(&score, 8.0);
    let levels: Vec<f32> = (0..8).map(|i| loudness(at(&x, i as f32, i as f32 + 0.9))).collect();
    levels.iter().copied().fold(f32::MIN, f32::max) - levels.iter().copied().fold(f32::MAX, f32::min)
}

#[test]
fn sections_are_even() {
    let find = |id: &str| DEVICES.iter().find(|d| d.id == id).expect("listed");
    for key in [48, 60, 72] {
        let steady = [("swell", 0.0), ("punch", 0.0), ("vibrato", 0.0), ("players", 1.0)];
        let horns = Player::new(find("horns")).dry().set(&steady).mono(&note(key, 0.7, 0.0, 5.0), 5.0);
        let wobble = unrest(&horns, 1.0, 4.8, 0.1);
        assert!(wobble < 3.2, "three horns on {key} wobble by {wobble} dB");
        let spread = spread_of_repeats(&Player::new(find("ensemble.strings")).dry().set(&[("playing", 1.0)]), key);
        assert!(spread < 5.0, "short bows on {key} differ by {spread} dB");
    }
}

#[test]
fn a_hunting_call_has_two_notes() {
    let horns = DEVICES.iter().find(|d| d.id == "horns").expect("listed");
    let call = (horns.presets)().into_iter().find(|p| p.name == "hunting call").expect("a preset");
    let p = Player::new(horns).preset(call).dry();
    let fifth = p.mono(&chord(&[55, 62], 0.7, 0.0, 1.5), 1.5);
    let strength = |x: &[f32], key: f32| partial(x, 440.0 * ((key - 69.0) / 12.0).exp2());
    let alone = p.mono(&note(55, 0.7, 0.0, 1.5), 1.5);
    let (both, one) = (at(&fifth, 0.6, 1.4), at(&alone, 0.6, 1.4));
    assert!(strength(both, 55.0) > strength(one, 55.0) - 6.0, "the lower horn stopped");
    assert!(strength(both, 62.0) > strength(one, 62.0) + 20.0, "the upper horn is missing");
}

#[test]
#[ignore = "prints measurements"]
fn how_even_sections_are() {
    let find = |id: &str| DEVICES.iter().find(|d| d.id == id).expect("listed");
    for key in [41, 48, 55, 60, 67, 72, 79] {
        let horns = |set: &[(&'static str, f32)]| {
            let p = Player::new(find("horns")).dry().set(&[("swell", 0.0), ("punch", 0.0), ("vibrato", 0.0)]).set(set);
            unrest(&p.mono(&note(key, 0.7, 0.0, 7.0), 7.0), 1.0, 6.8, 0.1)
        };
        let strings = |set: &[(&'static str, f32)]| spread_of_repeats(&Player::new(find("ensemble.strings")).dry().set(set), key);
        println!(
            "{key}: horns one {:.2} two {:.2} three {:.2} dB   strings {:.2}, 0 {:.2}, 1 {:.2}, short {:.2} dB",
            horns(&[("players", 0.0)]), horns(&[("players", 0.5)]), horns(&[("players", 1.0)]),
            strings(&[]), strings(&[("players", 0.0)]), strings(&[("players", 1.0)]), strings(&[("playing", 1.0)]),
        );
println!("long nofront {:.2} norosin {:.2} neither {:.2} no swell {:.2} no vib {:.2}", strings(&[("front desk",0.0)]), strings(&[("rosin",0.0)]), strings(&[("rosin",0.0),("front desk",0.0)]), strings(&[("rosin",0.0),("front desk",0.0),("swell",0.0)]), strings(&[("rosin",0.0),("front desk",0.0),("vibrato",0.0)]));
    }
}

#[test]
fn a_chord_on_the_guitar_is_a_strum() {
    let guitar = &DEVICES[0];
    // The low string alone rises before the high ones join.
    let level = |strum: f32| {
        let x = Player::new(guitar).dry().set(&[("strum", strum), ("scratch", 0.0)]).mono(&chord(&[40, 47, 52, 56, 59, 64], 0.8, 0.0, 1.0), 0.5);
        dbs(rms(at(&x, 0.0, 0.03))) - dbs(rms(at(&x, 0.1, 0.2)))
    };
    let (together, slow) = (level(0.0), level(0.15));
    assert!(slow < together - 4.0, "{slow} dB against {together}");
}

#[test]
fn the_mod_wheel_makes_players_lean_in() {
    for id in ["bowed", "ensemble.strings", "wind", "horns"] {
        let d = DEVICES.iter().find(|d| d.id == id).expect("listed");
        let sound = |wheel: f32| {
            let mut score = note(60, 0.6, 0.0, 1.5);
            score.push((0.0, Event::ModWheel(wheel)));
            let x = Player::new(d).dry().mono(&score, 1.5);
            (loudness(at(&x, 0.5, 1.4)), centroid(at(&x, 0.5, 1.2)))
        };
        let (rest, lean) = (sound(0.0), sound(1.0));
        assert!(lean.0 > rest.0 + 0.5 || lean.1 > rest.1 * 1.05, "{id}: {rest:?} {lean:?}");
    }
}

/// Partials of a bass early and late, how pitch and level move, note by note.
#[test]
#[ignore = "prints measurements"]
fn how_a_bass_sounds() {
    for (id, name) in [("upright", "round-wound pop"), ("contrabass", "corner of the stage"), ("contrabass", "up on two fingers")] {
        let d = DEVICES.iter().find(|d| d.id == id).expect("listed");
        let preset = (d.presets)().into_iter().find(|p| p.name == name).expect("a preset");
        let p = Player::new(d).preset(preset).dry();
        println!("== {name}");
        for key in [31u8, 36, 41, 45, 50] {
            let x = p.mono(&note(key, 0.85, 0.0, 3.0), 3.2);
            let hz = 440.0 * ((key as f32 - 69.0) / 12.0).exp2();
            let bar = |from: f32, to: f32| {
                let l: Vec<f32> = (1..=12).map(|k| partial(at(&x, from, to), hz * k as f32)).collect();
                l.iter().map(|v| format!("{v:>4.0}")).collect::<String>()
            };
            let level: Vec<String> = [0.02f32, 0.1, 0.25, 0.5, 1.0, 1.5, 2.0, 2.6].iter().map(|t| format!("{:.0}", dbs(rms(at(&x, *t, t + 0.08))))).collect();
            let bent = cents_off(at(&x, 0.0, 0.2), hz) - cents_off(at(&x, 1.0, 1.8), hz);
            println!("{key}  0-.12 s {}   .6-1 s {}   level {}   starts {bent:+.0} cents", bar(0.0, 0.12), bar(0.6, 1.0), level.join(" "));
        }
    }
}
