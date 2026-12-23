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
