//! Synthesiser filters.

use super::Entry;
use super::draw::{Draw, LEFT, RIGHT};
use crate::model::{BjtKind, Circuit, PartKind, Pt, Taper};

pub const LIST: &[Entry] = &[("transistor-ladder", "Transistor Ladder", transistor_ladder)];

/// Four transistor pairs stacked on a differential driver. The standing
/// current sets every pair's emitter resistance and so the cutoff.
fn transistor_ladder() -> Circuit {
    let npn = PartKind::Npn(BjtKind::Silicon);
    let mut d = Draw::new(
        "Four rungs of transistor pairs, each a one-pole low-pass whose resistance is set by \
         the current through the stack. Resonance feeds the output back upside down until \
         it sings.",
    );
    d.input("In", 1.0, 1e3, [4, 42]);
    d.wire(&[[4, 42], [10, 42]]);
    d.pot("Drive", 10e3, Taper::Linear, 0.4, [10, 42], [10, 48], RIGHT);
    d.ground([10, 48]);
    d.wire(&[[12, 45], [15, 45], [15, 42], [16, 42]]);
    d.r("R1", 4.7e3, [16, 42], [24, 42]);
    d.r("R2", 470.0, [26, 42], [26, 48]);
    d.ground([26, 48]);
    d.wire(&[[24, 42], [32, 42]]);

    // The rungs, top down. Bases meet on the bias string in the middle.
    let rows = [2, 12, 20, 28];
    d.rail(12.0, [40, -4]);
    d.wire(&[[35, 0], [35, -4], [45, -4], [45, 0]]);
    d.r("R3", 6.2e3, [40, -4], [40, 2]);
    for (k, y) in rows.into_iter().enumerate() {
        d.mirrored(&format!("Q{}", 9 - 2 * k), npn.clone(), [36, y]);
        d.part(&format!("Q{}", 10 - 2 * k), npn.clone(), [44, y]);
        d.wire(&[[38, y], [42, y]]);
        let ohms = if k == 3 { 2e3 } else { 1.2e3 };
        d.r(&format!("R{}", 4 + k), ohms, [40, y], [40, y + 4]);
        let below: Pt = [40, rows.get(k + 1).copied().unwrap_or(0)];
        let next = if k == 3 { 38 } else { below[1] - 2 };
        if k < 3 {
            d.wire(&[[40, y + 4], below]);
        }
        d.wire(&[[35, y + 2], [35, next + if k == 3 { 2 } else { 0 }]]);
        d.wire(&[[45, y + 2], [45, next + if k == 3 { 2 } else { 0 }]]);
        let row = if k == 3 { 36 } else { y + 5 };
        d.c(&format!("C{}", 4 - k), 68e-9, [35, row], [39, row]);
        d.wire(&[[39, row], [45, row]]);
    }
    d.ground([40, 32]);

    // Differential driver and the exponential current source.
    d.part("Q1", npn.clone(), [34, 42]);
    d.mirrored("Q2", npn.clone(), [46, 42]);
    d.wire(&[[35, 44], [35, 46], [45, 46], [45, 44]]);
    d.wire(&[[40, 46], [40, 52]]);
    d.part("Q11", npn, [39, 54]);
    d.wire(&[[40, 56], [40, 60]]);
    d.rail_below(-12.0, [40, 60]);
    d.rail(12.0, [30, 47]);
    d.r("R8", 160e3, [30, 47], [30, 52]);
    d.pot("Cutoff", 1e3, Taper::Linear, 0.6, [30, 52], [30, 56], RIGHT);
    d.r("R9", 3.2e3, [30, 56], [30, 60]);
    d.rail_below(-12.0, [30, 60]);
    d.wire(&[[32, 54], [37, 54]]);

    // Differential to single-ended.
    d.wire(&[[45, 5], [48, 5]]);
    d.wire(&[[35, 9], [48, 9]]);
    d.r("R10", 220e3, [48, 5], [54, 5]);
    d.r("R11", 220e3, [48, 9], [54, 9]);
    d.wire(&[[54, 5], [56, 5], [56, 6], [57, 6]]);
    d.wire(&[[54, 9], [56, 9], [56, 8], [57, 8]]);
    d.upended("U1", PartKind::OpAmp { rail: 10.0 }, [60, 7]);
    d.wire(&[[56, 5], [56, 1]]);
    d.r("R12", 4.7e6, [56, 1], [62, 1]);
    d.wire(&[[62, 1], [64, 1]]);
    d.ground([64, 1]);
    d.wire(&[[56, 9], [56, 13]]);
    d.r("R13", 4.7e6, [56, 13], [66, 13]);
    d.wire(&[[66, 13], [66, 7]]);
    d.wire(&[[63, 7], [74, 7]]);
    d.output("Out", 1.0, [74, 7]);

    // Resonance.
    d.wire(&[[70, 7], [70, 32]]);
    d.pot("Resonance", 10e3, Taper::Linear, 0.3, [70, 32], [70, 38], LEFT);
    d.ground([70, 38]);
    d.wire(&[[68, 35], [64, 35], [64, 42], [62, 42]]);
    d.r("R14", 1.8e3, [62, 42], [56, 42]);
    d.wire(&[[56, 42], [48, 42]]);
    d.r("R15", 470.0, [52, 42], [52, 48]);
    d.ground([52, 48]);
    d.done()
}
