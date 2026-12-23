use super::DEVICES;
use crate::acoustic::bench::*;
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
        Exam { id: "grand", keys: &[28, 40, 52, 64, 76, 88, 96], brighter: 1.3, dies: true, gone: 1.2 },
        Exam { id: "tines", keys: &[40, 52, 64, 76, 88, 96], brighter: 1.5, dies: true, gone: 1.0 },
        Exam { id: "reeds", keys: &[40, 52, 64, 76, 88], brighter: 1.5, dies: true, gone: 1.0 },
        Exam { id: "clavi", keys: &[36, 48, 60, 72, 84, 96], brighter: 1.3, dies: true, gone: 1.0 },
        Exam { id: "harpsi", keys: &[29, 41, 53, 65, 77, 89], brighter: 1.1, dies: true, gone: 1.0 },
        Exam { id: "celesta", keys: &[48, 60, 72, 84, 96], brighter: 1.3, dies: true, gone: 1.5 },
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
