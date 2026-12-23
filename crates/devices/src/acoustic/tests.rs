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
        Exam { id: "upright", keys: &[28, 36, 43, 55, 67], brighter: 1.3, dies: true, gone: 1.0 },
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
