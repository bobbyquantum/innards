//! Drum machines: [`kit`] plays samples, [`thump`] makes its own,
//! [`brushes`] strokes skins and bronze.

use std::sync::Arc;

use innards_engine::Patch;

use crate::DeviceDef;

mod brushes;
mod kit;
mod thump;

pub use kit::{kit, pad};

macro_rules! kits {
    ($($id:literal),*) => {
        &[$(DeviceDef { id: $id, build: || kit::factory($id), presets: kit::presets }),*]
    };
}

pub const KITS: &[DeviceDef] = kits!["kit", "kit.tight", "kit.room", "kit.dusty", "kit.eight", "kit.nine", "kit.break", "kit.metal", "kit.glitch", "kit.perc"];

pub const MACHINES: &[DeviceDef] = &[
    DeviceDef { id: "thump", build: thump as fn() -> Arc<Patch>, presets: thump::presets },
    DeviceDef { id: "brushes", build: brushes::brushes, presets: brushes::presets },
];

#[cfg(test)]
mod tests {
    #[test]
    fn brushes_pass() {
        crate::check::check(&super::MACHINES[1..], &Default::default());
    }

    /// The circles last as long as the key is down, a tap is over in a tenth
    /// of a second, and neither is as sharp as a stick.
    #[test]
    fn wires_brush_instead_of_clicking() {
        use crate::acoustic::bench::{Player, at, centroid, dbs, note};
        use innards_dsp::testkit::{peak, rms};
        let p = Player::new(&super::MACHINES[1]).dry();
        for (key, name) in [(36, "kick"), (37, "rim"), (38, "tap"), (40, "slap"), (39, "circle"), (45, "tom"), (42, "hat"), (44, "foot"), (51, "ride"), (49, "swell")] {
            for vel in [0.3, 0.8] {
                let x = p.mono(&note(key, vel, 0.0, 0.8), 1.6);
                let level = |a: f32, b: f32| dbs(rms(at(&x, a, b)));
                println!("{name:<7} {vel} peak {:>6.1}  0-.1 {:>6.1}  .1-.3 {:>6.1}  .4-.7 {:>6.1}  1-1.5 {:>6.1}  centroid {:.0}", dbs(peak(&x)), level(0.0, 0.1), level(0.1, 0.3), level(0.4, 0.7), level(1.0, 1.5), centroid(at(&x, 0.0, 0.2)));
            }
        }
        let x = p.mono(&note(39, 0.7, 0.0, 1.5), 2.2);
        let level = |a: f32, b: f32| dbs(rms(at(&x, a, b)));
        assert!(level(1.0, 1.4) > level(0.1, 0.4) - 12.0 && level(1.9, 2.1) < level(1.0, 1.4) - 30.0);
        let tap = p.mono(&note(38, 0.7, 0.0, 0.3), 0.4);
        let top = tap.iter().position(|v| v.abs() == peak(&tap)).unwrap_or(0) as f32 / 48.0;
        assert!((1.0..25.0).contains(&top), "the tap peaks after {top} ms");
    }
}

fn thump() -> Arc<Patch> {
    thump::thump()
}
