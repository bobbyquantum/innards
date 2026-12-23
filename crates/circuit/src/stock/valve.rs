//! Valve stages. Plate voltages are real, so inputs and outputs are scaled.

use super::Entry;
use super::draw::{Draw, RIGHT};
use crate::model::{Circuit, PartKind, Pt, Taper, TriodeKind};

pub const LIST: &[Entry] = &[
    ("triode-preamp", "Triode Stage", triode_preamp),
    ("valve-preamp", "Two-Stage Valve Preamp", valve_preamp),
    ("power-stage", "Push-Pull Power Stage", power_stage),
    ("power-pair", "Push-Pull Pair, Transformer Fed", power_pair),
];

/// A common-cathode stage around a triode at `at`, with plate resistor to
/// `volts`, and cathode resistor bypassed by a capacitor. Labels count up
/// from `n`. The plate node is at `at` + [0, -5].
fn triode(d: &mut Draw, at: Pt, n: usize, volts: f64, plate: f64, cathode: f64, bypass: f64) {
    let [x, y] = at;
    d.part(&format!("V{n}"), PartKind::Triode(TriodeKind::HighMu), at);
    d.rail(volts, [x, y - 15]);
    d.r(&format!("Rp{n}"), plate, [x, y - 15], [x, y - 7]);
    d.wire(&[[x, y - 7], [x, y - 3]]);
    d.wire(&[[x, y + 3], [x, y + 6]]);
    d.r(&format!("Rk{n}"), cathode, [x, y + 6], [x, y + 12]);
    d.ground([x, y + 12]);
    if bypass > 0.0 {
        d.wire(&[[x, y + 5], [x + 7, y + 5]]);
        d.c(&format!("Ck{n}"), bypass, [x + 7, y + 5], [x + 7, y + 12]);
        d.ground([x + 7, y + 12]);
    }
}

fn triode_preamp() -> Circuit {
    let mut d = Draw::new(
        "One valve, as it sits at the front of every old amplifier. It leans: one side of the \
         wave rounds off against the grid, the other stretches towards cut-off.",
    );
    d.input("In", 6.0, 10e3, [4, 0]);
    d.wire(&[[4, 0], [9, 0]]);
    d.pot("Drive", 1e6, Taper::Log, 0.6, [9, 0], [9, 8], RIGHT);
    d.ground([9, 8]);
    d.wire(&[[11, 4], [14, 4]]);
    d.r("R1", 68e3, [14, 4], [20, 4]);
    d.wire(&[[20, 4], [23, 4]]);
    triode(&mut d, [25, 4], 1, 250.0, 100e3, 1.5e3, 22e-6);
    d.c("C1", 22e-9, [25, -1], [37, -1]);
    d.wire(&[[37, -1], [41, -1]]);
    d.pot("Level", 1e6, Taper::Log, 0.8, [41, -1], [41, 7], RIGHT);
    d.ground([41, 7]);
    d.wire(&[[43, 3], [47, 3]]);
    d.output("Out", 0.04, [47, 3]);
    d.done()
}

fn valve_preamp() -> Circuit {
    let mut d = Draw::new(
        "Two stages with a gain control between them and a tone stack behind. The first warms \
         the signal up, the second takes the beating.",
    );
    d.input("In", 0.5, 10e3, [4, 4]);
    d.r("R1", 1e6, [6, 4], [6, 12]);
    d.ground([6, 12]);
    d.wire(&[[4, 4], [11, 4]]);
    d.r("R2", 68e3, [11, 4], [17, 4]);
    d.wire(&[[17, 4], [19, 4]]);
    triode(&mut d, [21, 4], 1, 250.0, 100e3, 1.5e3, 22e-6);
    d.c("C1", 22e-9, [21, -1], [33, -1]);
    d.wire(&[[33, -1], [36, -1]]);
    d.pot("Gain", 1e6, Taper::Log, 0.6, [36, -1], [36, 9], RIGHT);
    d.ground([36, 9]);
    d.wire(&[[38, 4], [40, 4]]);
    d.r("R3", 220e3, [40, 4], [46, 4]);
    d.wire(&[[46, 4], [48, 4]]);
    triode(&mut d, [50, 4], 2, 250.0, 100e3, 1.8e3, 1e-6);
    // Tone stack.
    d.wire(&[[50, -1], [62, -1]]);
    d.c("C2", 270e-12, [62, -1], [78, -1]);
    d.r("R4", 100e3, [62, -1], [62, 9]);
    d.pot("Treble", 250e3, Taper::Linear, 0.5, [78, -1], [78, 9], RIGHT);
    d.c("C3", 47e-9, [62, 9], [78, 9]);
    d.pot("Bass", 1e6, Taper::Log, 0.5, [78, 9], [78, 19], RIGHT);
    d.wire(&[[80, 14], [82, 14], [82, 10], [78, 10]]);
    d.wire(&[[62, 9], [62, 19]]);
    d.c("C4", 22e-9, [62, 19], [78, 19]);
    d.pot("Middle", 25e3, Taper::Linear, 0.5, [78, 19], [78, 29], RIGHT);
    d.wire(&[[80, 24], [82, 24], [82, 20], [78, 20]]);
    d.ground([78, 29]);
    d.wire(&[[80, 4], [88, 4]]);
    d.pot("Master", 1e6, Taper::Log, 0.8, [88, 4], [88, 12], RIGHT);
    d.ground([88, 12]);
    d.wire(&[[90, 8], [94, 8]]);
    d.output("Out", 0.12, [94, 8]);
    d.done()
}

/// Phase splitter, two output triodes and a transformer with a centre tap
/// (two transformers in series).
fn power_stage() -> Circuit {
    let mut d = Draw::new(
        "One valve splits the signal into two mirror images, two more take turns pushing the \
         transformer. Even harmonics cancel, and pushed hard it sags into a soft square.",
    );
    d.input("In", 25.0, 10e3, [4, 4]);
    d.wire(&[[4, 4], [9, 4]]);
    d.pot("Drive", 1e6, Taper::Log, 0.7, [9, 4], [9, 12], RIGHT);
    d.ground([9, 12]);
    d.c("C1", 22e-9, [11, 8], [19, 8]);
    d.wire(&[[19, 8], [25, 8]]);
    // The splitter's grid is biased from a tap on its cathode resistor.
    d.part("V1", PartKind::Triode(TriodeKind::HighMu), [27, 8]);
    d.rail(300.0, [27, -11]);
    d.r("R1", 56e3, [27, -11], [27, -1]);
    d.wire(&[[27, -1], [27, 5]]);
    d.r("R2", 1.5e3, [27, 12], [27, 18]);
    d.wire(&[[27, 11], [27, 12]]);
    d.r("R3", 56e3, [27, 19], [27, 27]);
    d.wire(&[[27, 18], [27, 19]]);
    d.ground([27, 27]);
    d.r("R4", 1e6, [21, 8], [21, 18]);
    d.wire(&[[21, 18], [27, 18]]);
    d.c("C2", 100e-9, [27, 1], [39, 1]);
    d.wire(&[[27, 12], [32, 12], [32, 19]]);
    d.c("C3", 100e-9, [32, 19], [40, 19]);
    output_pair(&mut d);
    d.done()
}

/// The same output valves with a transformer in place of the splitter: two
/// junctions fewer to solve, for a very similar sound.
fn power_pair() -> Circuit {
    let mut d = Draw::new(
        "A transformer turns the signal into two mirror images for a pair of valves, which take \
         turns pushing the next one. Pushed hard, their grids draw current and choke.",
    );
    d.input("In", 28.0, 1e3, [2, 6]);
    d.wire(&[[2, 6], [7, 6]]);
    d.pot("Drive", 47e3, Taper::Log, 0.7, [7, 6], [7, 14], RIGHT);
    d.ground([7, 14]);
    // Two windings: the lower one is grounded at the other end.
    d.wire(&[[9, 10], [13, 10]]);
    d.wire(&[[13, 10], [13, 2], [16, 2]]);
    d.wire(&[[13, 10], [13, 14], [16, 14]]);
    d.part("T3", PartKind::Transformer { ratio: 1.0 }, [18, 4]);
    d.part("T4", PartKind::Transformer { ratio: 1.0 }, [18, 16]);
    d.ground([16, 6]);
    d.ground([16, 18]);
    d.ground([20, 6]);
    d.wire(&[[20, 14], [24, 14]]);
    d.ground([24, 14]);
    // Without these the grids would load the capacitors in no time and the
    // valves would choke on every loud note.
    d.wire(&[[20, 2], [20, 1], [22, 1]]);
    d.r("R1", 47e3, [22, 1], [30, 1]);
    d.c("C2", 100e-9, [30, 1], [39, 1]);
    d.wire(&[[20, 18], [20, 19], [23, 19]]);
    d.r("R2", 47e3, [23, 19], [31, 19]);
    d.c("C3", 100e-9, [31, 19], [40, 19]);
    output_pair(&mut d);
    d.done()
}

/// Two power valves from their coupling capacitors to the loudspeaker.
fn output_pair(d: &mut Draw) {
    d.wire(&[[39, 1], [44, 1]]);
    d.wire(&[[40, 19], [44, 19]]);
    d.r("R5", 220e3, [41, 1], [41, 8]);
    d.r("R6", 220e3, [41, 12], [41, 19]);
    d.wire(&[[41, 8], [41, 12]]);
    d.wire(&[[41, 10], [37, 10]]);
    d.ground([37, 10]);
    let power = PartKind::Triode(TriodeKind::MediumMu);
    d.r("R7", 4.7e3, [44, 1], [50, 1]);
    d.r("R8", 4.7e3, [44, 19], [50, 19]);
    d.wire(&[[50, 1], [52, 1]]);
    d.wire(&[[50, 19], [52, 19]]);
    d.part("V2", power.clone(), [54, 1]);
    d.upended("V3", power, [54, 19]);
    d.wire(&[[54, 4], [54, 16]]);
    d.wire(&[[54, 10], [58, 10]]);
    d.r("R9", 390.0, [58, 10], [58, 18]);
    d.ground([58, 18]);
    // Output transformer.
    d.wire(&[[54, -2], [54, -4], [68, -4], [68, 2]]);
    d.wire(&[[54, 22], [54, 24], [68, 24], [68, 18]]);
    d.part("T1", PartKind::Transformer { ratio: 40.0 }, [70, 4]);
    d.part("T2", PartKind::Transformer { ratio: 40.0 }, [70, 16]);
    d.wire(&[[68, 6], [68, 14]]);
    d.wire(&[[68, 10], [65, 10]]);
    d.rail(300.0, [65, 10]);
    d.wire(&[[72, 6], [72, 14]]);
    d.wire(&[[72, 2], [72, 0], [80, 0]]);
    d.wire(&[[72, 18], [72, 20], [80, 20]]);
    d.r("Speaker", 8.0, [80, 0], [80, 20]);
    d.ground([80, 20]);
    d.wire(&[[80, 0], [88, 0]]);
    d.output("Out", 0.5, [88, 0]);
}
