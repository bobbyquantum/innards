use super::DEVICES;
use super::bench::*;
use crate::check;

#[test]
fn every_preset_passes() {
    // DEV=bowed,wind checks only those.
    let only = std::env::var("DEV").unwrap_or_default();
    for d in DEVICES.iter().filter(|d| only.is_empty() || only.split(',').any(|o| o == d.id)) {
        check::check(std::slice::from_ref(d), &Default::default());
    }
}

/// Numbers to read, not to assert: `cargo test pages -- --ignored --nocapture`.
#[test]
#[ignore = "prints measurements"]
fn pages() {
    let only = std::env::var("DEV").unwrap_or_default();
    for d in DEVICES.iter().filter(|d| only.is_empty() || only.split(',').any(|o| o == d.id)) {
        page(&Player::new(d).dry(), &[28, 36, 48, 60, 72, 84, 96]);
    }
}
