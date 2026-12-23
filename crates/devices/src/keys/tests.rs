use super::DEVICES;
use crate::acoustic::bench::*;
use crate::check;

#[test]
fn every_preset_passes() {
    check::check(DEVICES, &Default::default());
}

/// Numbers to read, not to assert: `cargo test pages -- --ignored --nocapture`.
#[test]
#[ignore = "prints measurements"]
fn pages() {
    let only = std::env::var("DEV").unwrap_or_default();
    for d in DEVICES.iter().filter(|d| only.is_empty() || d.id == only) {
        page(&Player::new(d).dry(), &[28, 36, 48, 60, 72, 84, 96]);
    }
}

#[test]
#[ignore = "scratch"]
fn scratch() {
    use innards_dsp::testkit::{peak, rms};
    for d in &DEVICES[4..] {
        for keys in [&[60u8][..], &[48, 55, 60, 64], &[36], &[84]] {
            let p = Player::new(d).dry();
            let x = p.mono(&chord(keys, 0.8, 0.0, 2.0), 2.0);
            println!("{} {keys:?} rms {:.1} peak {:.1} loud {:.1} centroid {:.0}", d.id, dbs(rms(&x)), dbs(peak(&x)), loudness(&x), centroid(&x));
        }
    }
}
