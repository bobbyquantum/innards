//! Circuits that want a second signal or a moving control.

use super::Entry;
use super::draw::{Draw, LEFT, RIGHT};
use crate::model::{Circuit, DiodeKind, PartKind, Taper};

pub const LIST: &[Entry] = &[
    ("ring-modulator", "Diode Ring Modulator", ring_modulator),
    ("jfet-phaser", "JFET Phaser", jfet_phaser),
];

fn ring_modulator() -> Circuit {
    let coil = PartKind::Transformer { ratio: 1.0 };
    let mut d = Draw::new(
        "Four diodes chasing round in a ring. The carrier decides which pair conducts and so \
         flips the signal's sign thousands of times a second: only sums and differences come \
         out.",
    );
    d.input("Signal", 0.6, 100.0, [4, 9]);
    d.wire(&[[4, 9], [8, 9]]);
    d.part("T1", coil.clone(), [10, 11]);
    d.wire(&[[8, 13], [8, 15]]);
    d.ground([8, 15]);
    d.wire(&[[12, 9], [13, 9], [13, 2], [28, 2]]);
    d.wire(&[[12, 13], [13, 13], [13, 20], [28, 20]]);
    d.r("R1", 680.0, [18, 2], [18, 11]);
    d.r("R2", 680.0, [18, 11], [18, 20]);
    d.wire(&[[18, 11], [15, 11], [15, 12]]);
    d.ground([15, 12]);
    // The ring: A (top left) → C (top right) → B (bottom left) → D → A.
    d.diode("D1", DiodeKind::Schottky, [28, 2], [46, 2]);
    d.wire(&[[46, 2], [46, 8]]);
    d.diode("D2", DiodeKind::Schottky, [46, 8], [32, 8]);
    d.wire(&[[32, 8], [32, 20]]);
    d.diode("D3", DiodeKind::Schottky, [28, 20], [46, 20]);
    d.wire(&[[46, 20], [46, 14]]);
    d.diode("D4", DiodeKind::Schottky, [46, 14], [28, 14]);
    d.wire(&[[28, 14], [28, 2]]);
    d.wire(&[[46, 2], [62, 2], [62, 9]]);
    d.wire(&[[46, 20], [62, 20], [62, 13]]);
    d.r("R3", 680.0, [52, 2], [52, 11]);
    d.r("R4", 680.0, [52, 11], [52, 20]);
    d.part("T2", coil, [64, 11]);
    d.wire(&[[66, 13], [66, 15]]);
    d.ground([66, 15]);
    d.wire(&[[66, 9], [76, 9]]);
    d.r("R5", 2.2e3, [70, 9], [70, 15]);
    d.ground([70, 15]);
    d.output("Out", 2.4, [76, 9]);
    // Carrier into the middle of the right-hand side.
    d.input("Carrier", 4.0, 50.0, [4, 26]);
    d.wire(&[[4, 26], [30, 26]]);
    d.pot("Depth", 1e3, Taper::Linear, 0.8, [30, 26], [30, 34], RIGHT);
    d.ground([30, 34]);
    d.wire(&[[32, 30], [57, 30], [57, 11], [52, 11]]);
    d.done()
}

fn jfet_phaser() -> Circuit {
    let opamp = PartKind::OpAmp { rail: 9.0 };
    let mut d = Draw::new(
        "Four stages that shift phase without changing level, each tuned by a field-effect \
         transistor acting as a resistor. Mixed with the dry signal, two notches glide with \
         Sweep: drive it with an LFO.",
    );
    // Input mixer, turning the level down to what a JFET stays linear at.
    d.input("In", 1.0, 1e3, [4, 0]);
    d.r("R1", 47e3, [4, 0], [11, 0]);
    d.wire(&[[11, 0], [16, 0]]);
    d.part("U1", opamp.clone(), [19, 1]);
    d.wire(&[[16, 2], [15, 2], [15, 4]]);
    d.ground([15, 4]);
    d.wire(&[[14, 0], [14, -5]]);
    d.r("R2", 4.7e3, [14, -5], [24, -5]);
    d.wire(&[[24, -5], [24, 1]]);
    d.wire(&[[22, 1], [28, 1]]);
    for k in 0..4 {
        let x = 28 + 24 * k;
        let n = 2 * k as usize;
        d.wire(&[[x, 0], [x, 8]]);
        d.r(&format!("R{}", 3 + n), 10e3, [x, 0], [x + 9, 0]);
        d.wire(&[[x + 9, 0], [x + 12, 0]]);
        d.part(&format!("U{}", k + 2), opamp.clone(), [x + 15, 1]);
        d.wire(&[[x + 10, 0], [x + 10, -5]]);
        d.r(&format!("R{}", 4 + n), 10e3, [x + 10, -5], [x + 20, -5]);
        d.wire(&[[x + 20, -5], [x + 20, 1]]);
        d.wire(&[[x + 18, 1], [x + 24, 1]]);
        d.c(&format!("C{}", k + 1), 100e-9, [x, 8], [x + 8, 8]);
        d.wire(&[[x + 8, 8], [x + 15, 8]]);
        d.wire(&[[x + 10, 8], [x + 10, 2], [x + 12, 2]]);
        d.part(&format!("J{}", k + 1), PartKind::Njf, [x + 9, 12]);
        d.wire(&[[x + 10, 8], [x + 10, 10]]);
        d.ground([x + 10, 14]);
        d.r(&format!("R{}", 11 + k), 22e3, [x + 15, 8], [x + 15, 14]);
        d.ground([x + 15, 14]);
        d.wire(&[[x + 7, 12], [x + 5, 12], [x + 5, 22]]);
    }
    // Sweep: gate voltage from pinched off to wide open.
    d.rail_below(-1.95, [8, 26]);
    d.wire(&[[8, 18], [5, 18]]);
    d.ground([5, 18]);
    d.pot("Sweep", 10e3, Taper::Log, 0.55, [8, 18], [8, 26], RIGHT);
    d.wire(&[[10, 22], [105, 22]]);
    // Feedback around the four stages.
    d.wire(&[[121, 1], [121, 28], [112, 28]]);
    d.pot("Feedback", 10e3, Taper::Linear, 0.4, [112, 28], [112, 36], LEFT);
    d.ground([112, 36]);
    d.wire(&[[110, 32], [70, 32]]);
    d.r("R15", 5.6e3, [70, 32], [60, 32]);
    d.wire(&[[60, 32], [12, 32], [12, 0]]);
    // Output mixer.
    d.wire(&[[124, 1], [128, 1]]);
    d.pot("Depth", 10e3, Taper::Linear, 1.0, [128, 1], [128, 9], RIGHT);
    d.ground([128, 9]);
    d.r("R16", 10e3, [130, 5], [136, 5]);
    d.wire(&[[136, 5], [138, 5], [138, 0]]);
    d.wire(&[[24, -5], [24, -12], [126, -12]]);
    d.r("R17", 10e3, [126, -12], [134, -12]);
    d.wire(&[[134, -12], [138, -12], [138, 0]]);
    d.wire(&[[138, 0], [143, 0]]);
    d.part("U6", opamp, [146, 1]);
    d.wire(&[[143, 2], [142, 2], [142, 4]]);
    d.ground([142, 4]);
    d.wire(&[[141, 0], [141, -5]]);
    d.r("R18", 100e3, [141, -5], [151, -5]);
    d.wire(&[[151, -5], [151, 1]]);
    d.wire(&[[149, 1], [156, 1]]);
    d.output("Out", 1.0, [156, 1]);
    d.done()
}
