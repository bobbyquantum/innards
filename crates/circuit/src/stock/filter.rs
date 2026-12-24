//! Synthesiser and pedal filters.

use super::Entry;
use super::draw::{DOWN, Draw, LEFT, RIGHT};
use crate::model::{BjtKind, Circuit, DiodeKind, PartKind, Pt, Taper};

pub const LIST: &[Entry] = &[
    ("transistor-ladder", "Transistor Ladder", transistor_ladder),
    ("diode-ladder", "Diode Ladder", diode_ladder),
    ("screaming-filter", "Screaming Low-Pass", screaming_filter),
    ("ota-filter", "OTA Two-Pole", ota_filter),
    ("state-variable", "State-Variable Filter", state_variable),
    ("wah", "Inductor Wah", wah),
    ("low-pass-gate", "Low-Pass Gate", low_pass_gate),
];

/// What the two ladders have in common: the differential driver on row `y`
/// under the columns at x = 35 and 45, its exponential current source, the
/// output amplifier fed from taps on rows `top` (right column) and `top` + 4
/// (left column), and the resonance path.
struct Frame {
    y: i32,
    top: i32,
    /// Resistors that divide the resonance signal: series and to ground.
    series: f64,
    shunt: f64,
    gain: f64,
    out: f64,
    resonance: f64,
}

fn ladder_frame(d: &mut Draw, f: Frame) {
    let npn = PartKind::Npn(BjtKind::Silicon);
    let (y, t) = (f.y, f.top);
    d.input("In", 1.0, 1e3, [4, y]);
    d.wire(&[[4, y], [10, y]]);
    d.pot("Drive", 10e3, Taper::Linear, 0.4, [10, y], [10, y + 8], RIGHT);
    d.ground([10, y + 8]);
    d.wire(&[[12, y + 4], [15, y + 4], [15, y], [16, y]]);
    d.r("R1", 4.7e3, [16, y], [24, y]);
    d.r("R2", 470.0, [26, y], [26, y + 6]);
    d.ground([26, y + 6]);
    d.wire(&[[24, y], [32, y]]);

    d.part("Q1", npn.clone(), [34, y]);
    d.mirrored("Q2", npn.clone(), [46, y]);
    d.wire(&[[35, y + 2], [35, y + 4], [45, y + 4], [45, y + 2]]);
    d.wire(&[[40, y + 4], [40, y + 12]]);
    d.part("Q3", npn, [39, y + 14]);
    d.wire(&[[40, y + 16], [40, y + 22]]);
    d.rail_below(-12.0, [40, y + 22]);
    d.rail(12.0, [31, y + 6]);
    d.r("R3", 160e3, [31, y + 6], [31, y + 10]);
    // The voltage across a junction sets its current exponentially, so a
    // linear pot gives an even sweep.
    d.pot("Cutoff", 1.1e3, Taper::Linear, 0.6, [31, y + 10], [31, y + 18], RIGHT);
    d.r("R4", 3.2e3, [31, y + 18], [31, y + 22]);
    d.rail_below(-12.0, [31, y + 22]);
    d.wire(&[[33, y + 14], [37, y + 14]]);

    d.wire(&[[45, t], [50, t]]);
    d.wire(&[[35, t + 4], [50, t + 4]]);
    d.r("R5", 470e3, [50, t], [56, t]);
    d.r("R6", 470e3, [50, t + 4], [56, t + 4]);
    d.wire(&[[56, t], [58, t], [58, t + 1], [59, t + 1]]);
    d.wire(&[[56, t + 4], [58, t + 4], [58, t + 3], [59, t + 3]]);
    d.upended("U1", PartKind::OpAmp { rail: 10.0 }, [62, t + 2]);
    d.wire(&[[58, t], [58, t - 5]]);
    d.r("R7", f.gain, [58, t - 5], [66, t - 5]);
    d.wire(&[[66, t - 5], [68, t - 5]]);
    d.ground([68, t - 5]);
    d.wire(&[[58, t + 4], [58, t + 8]]);
    d.r("R8", f.gain, [58, t + 8], [68, t + 8]);
    d.wire(&[[68, t + 8], [68, t + 2]]);
    d.wire(&[[65, t + 2], [78, t + 2]]);
    d.output("Out", f.out, [78, t + 2]);

    d.wire(&[[72, t + 2], [72, y - 10]]);
    d.pot("Resonance", 5e3, Taper::Linear, f.resonance, [72, y - 10], [72, y - 2], LEFT);
    d.ground([72, y - 2]);
    d.wire(&[[70, y - 6], [66, y - 6], [66, y], [64, y]]);
    d.r("R9", f.series, [64, y], [56, y]);
    d.wire(&[[56, y], [48, y]]);
    d.r("R10", f.shunt, [53, y], [53, y + 6]);
    d.ground([53, y + 6]);
}

/// Four transistor pairs stacked on a differential driver. The standing
/// current sets every pair's emitter resistance and so the cutoff.
fn transistor_ladder() -> Circuit {
    let npn = PartKind::Npn(BjtKind::Silicon);
    let mut d = Draw::new(
        "Four rungs of transistor pairs, each a one-pole low-pass whose resistance is set by \
         the current through the stack. Resonance feeds the output back upside down until \
         it sings.",
    );
    ladder_frame(
        &mut d,
        Frame {
            y: 42,
            top: 5,
            series: 1.2e3,
            shunt: 470.0,
            gain: 10e6,
            out: 3.0,
            resonance: 0.3,
        },
    );
    d.rail(12.0, [40, -4]);
    d.wire(&[[35, 0], [35, -4], [45, -4], [45, 0]]);
    d.r("R11", 6.2e3, [40, -4], [40, 2]);
    // Bases meet on the bias string in the middle.
    let rows = [2, 12, 20, 28];
    for (k, y) in rows.into_iter().enumerate() {
        d.mirrored(&format!("Q{}", 10 - 2 * k), npn.clone(), [36, y]);
        d.part(&format!("Q{}", 11 - 2 * k), npn.clone(), [44, y]);
        d.wire(&[[38, y], [42, y]]);
        let ohms = if k == 3 { 2e3 } else { 1.2e3 };
        d.r(&format!("R{}", 12 + k), ohms, [40, y], [40, y + 4]);
        let (next, cap): (i32, i32) = match rows.get(k + 1) {
            Some(below) => {
                d.wire(&[[40, y + 4], [40, *below]]);
                (below - 2, y + 5)
            }
            None => (40, 36),
        };
        for x in [35, 45] {
            d.wire(&[[x, y + 2], [x, next]]);
        }
        d.c(&format!("C{}", 4 - k), 68e-9, [35, cap], [39, cap]);
        d.wire(&[[39, cap], [45, cap]]);
    }
    d.ground([40, 32]);
    d.done()
}

/// The same idea with plain diodes. Without transistors to isolate them the
/// rungs load each other, which gives the softer slope and the squelch.
fn diode_ladder() -> Circuit {
    let mut d = Draw::new(
        "Diodes instead of transistors, so every rung leans on its neighbours. The slope is \
         gentler, the resonance rubbery: the acid sound.",
    );
    ladder_frame(
        &mut d,
        Frame {
            y: 36,
            top: 3,
            series: 220.0,
            shunt: 1e3,
            gain: 10e6,
            out: 3.5,
            resonance: 0.5,
        },
    );
    d.rail(12.0, [40, -5]);
    d.wire(&[[35, -5], [45, -5]]);
    let rows: [Pt; 4] = [[-5, 1], [8, 14], [16, 22], [24, 30]];
    for (k, [a, b]) in rows.into_iter().enumerate() {
        for (side, x) in [35, 45].into_iter().enumerate() {
            let label = format!("D{}", 7 - 2 * k + side);
            d.diode(&label, DiodeKind::Silicon, [x, a], [x, b]);
            d.wire(&[[x, b], [x, rows.get(k + 1).map_or(34, |r| r[0])]]);
        }
        // The rung next to the output has half the capacitance.
        let farads = if k == 0 { 15e-9 } else { 33e-9 };
        let row = if k == 0 { 5 } else { b + 1 };
        d.c(&format!("C{}", 4 - k), farads, [35, row], [45, row]);
    }
    d.done()
}

fn screaming_filter() -> Circuit {
    let mut d = Draw::new(
        "Two poles around one amplifier. Past a point the resonance would run away, but two \
         diodes catch it, and wrestling with them is what makes it scream.",
    );
    d.input("In", 0.6, 50.0, [4, 0]);
    d.wire(&[[4, 0], [6, 0]]);
    d.falling("Cutoff", 100e3, 0.6, [6, 0], [14, 0], DOWN);
    d.r("R1", 330.0, [14, 0], [20, 0]);
    d.wire(&[[20, 0], [26, 0]]);
    d.falling("Cutoff", 100e3, 0.6, [26, 0], [34, 0], DOWN);
    d.r("R2", 330.0, [34, 0], [40, 0]);
    d.c("C2", 27e-9, [42, 0], [42, 7]);
    d.ground([42, 7]);
    d.wire(&[[40, 0], [48, 0]]);
    d.upended("U1", PartKind::OpAmp { rail: 9.0 }, [51, 1]);
    d.wire(&[[54, 1], [72, 1]]);
    d.wire(&[[23, 0], [23, -6]]);
    d.c("C1", 56e-9, [23, -6], [66, -6]);
    d.wire(&[[66, -6], [66, 1]]);
    // Gain just past 2 makes it oscillate; the diodes pull it back.
    d.wire(&[[48, 2], [47, 2], [47, 10]]);
    d.r("R3", 9.1e3, [47, 10], [47, 16]);
    d.ground([47, 16]);
    let kind = PartKind::Rheostat { ohms: 10e3, taper: Taper::Linear, set: 0.7 };
    d.wire(&[[47, 6], [55, 6]]);
    d.between("Resonance", kind, [55, 6], [66, 6]);
    d.wire(&[[66, 6], [66, 1]]);
    d.wire(&[[54, 6], [54, 16]]);
    d.wire(&[[66, 6], [66, 16]]);
    d.diode("D1", DiodeKind::Silicon, [54, 11], [66, 11]);
    d.diode("D2", DiodeKind::Silicon, [66, 16], [54, 16]);
    d.output("Out", 1.2, [72, 1]);
    d.done()
}

fn ota_filter() -> Circuit {
    let ota = PartKind::Ota { gm: 2e-3, imax: 100e-6 };
    let buffer = PartKind::OpAmp { rail: 9.0 };
    let mut d = Draw::new(
        "Two transconductance amplifiers charging two capacitors. They can only push so much \
         current, so loud signals slur and the resonance stays round.",
    );
    // Summing node: input, low-pass and damping come together.
    d.input("In", 1.0, 1e3, [4, 0]);
    d.r("R1", 220e3, [4, 0], [12, 0]);
    d.wire(&[[12, 0], [18, 0]]);
    d.wire(&[[14, 0], [14, 28]]);
    // First integrator (inverting).
    d.pot("Cutoff", 4.7e3, Taper::Log, 0.65, [18, 0], [18, 8], RIGHT);
    d.r("R4", 15.0, [18, 8], [18, 14]);
    d.ground([18, 14]);
    d.wire(&[[20, 4], [25, 4]]);
    d.part("U1", ota.clone(), [28, 3]);
    d.wire(&[[25, 2], [24, 2], [24, -2], [27, -2]]);
    d.ground([27, -2]);
    d.ground([28, 6]);
    d.wire(&[[31, 3], [40, 3]]);
    d.c("C1", 470e-12, [34, 3], [34, 11]);
    d.ground([34, 11]);
    d.upended("U2", buffer.clone(), [43, 4]);
    d.wire(&[[46, 4], [47, 4], [47, 9], [39, 9], [39, 5], [40, 5]]);
    // Second integrator (not inverting).
    d.r("R5", 220e3, [47, 4], [55, 4]);
    d.wire(&[[55, 4], [58, 4]]);
    d.pot("Cutoff", 4.7e3, Taper::Log, 0.65, [58, 4], [58, 12], RIGHT);
    d.r("R6", 15.0, [58, 12], [58, 18]);
    d.ground([58, 18]);
    d.wire(&[[60, 8], [65, 8]]);
    d.part("U3", ota, [68, 9]);
    d.wire(&[[65, 10], [64, 10], [64, 12]]);
    d.ground([64, 12]);
    d.ground([68, 12]);
    d.wire(&[[71, 9], [80, 9]]);
    d.c("C2", 470e-12, [74, 9], [74, 17]);
    d.ground([74, 17]);
    d.upended("U4", buffer, [83, 10]);
    d.wire(&[[86, 10], [87, 10], [87, 15], [79, 15], [79, 11], [80, 11]]);
    d.wire(&[[87, 10], [94, 10]]);
    d.output("Low", 1.0, [94, 10]);
    d.wire(&[[47, 4], [47, -4], [94, -4]]);
    d.output("Band", 1.0, [94, -4]);
    // Feedback: the low-pass closes the loop, the band-pass damps it.
    d.wire(&[[87, 15], [87, 28]]);
    d.r("R2", 220e3, [87, 28], [14, 28]);
    d.wire(&[[47, 9], [47, 14]]);
    d.pot("Resonance", 10e3, Taper::Linear, 0.6, [47, 22], [47, 14], LEFT);
    d.ground([47, 22]);
    d.wire(&[[45, 18], [35, 18]]);
    d.r("R3", 100e3, [35, 18], [27, 18]);
    d.wire(&[[27, 18], [14, 18]]);
    d.done()
}

fn state_variable() -> Circuit {
    let opamp = PartKind::OpAmp { rail: 12.0 };
    let mut d = Draw::new(
        "One summing amplifier and two integrators in a ring give low-pass, band-pass and \
         high-pass at once. Two LEDs keep the resonance from hitting the rails.",
    );
    d.input("In", 0.8, 50.0, [4, 0]);
    d.r("R1", 10e3, [4, 0], [11, 0]);
    d.wire(&[[11, 0], [17, 0]]);
    d.part("U1", opamp.clone(), [20, 1]);
    d.wire(&[[14, 0], [14, -14]]);
    d.r("R2", 10e3, [14, -6], [26, -6]);
    d.wire(&[[26, -6], [26, 1]]);
    d.wire(&[[23, 1], [28, 1]]);
    // Band-pass.
    d.falling("Cutoff", 100e3, 0.6, [28, 1], [36, 1], DOWN);
    d.r("R4", 330.0, [36, 1], [44, 1]);
    d.wire(&[[44, 1], [48, 1]]);
    d.part("U2", opamp.clone(), [51, 2]);
    d.wire(&[[48, 3], [47, 3], [47, 5]]);
    d.ground([47, 5]);
    d.wire(&[[45, 1], [45, -11]]);
    d.wire(&[[57, 2], [57, -11]]);
    d.c("C1", 39e-9, [45, -3], [57, -3]);
    d.diode("D1", DiodeKind::RedLed, [45, -7], [57, -7]);
    d.diode("D2", DiodeKind::RedLed, [57, -11], [45, -11]);
    d.wire(&[[54, 2], [60, 2]]);
    // Low-pass.
    d.falling("Cutoff", 100e3, 0.6, [60, 2], [68, 2], DOWN);
    d.r("R5", 330.0, [68, 2], [76, 2]);
    d.wire(&[[76, 2], [80, 2]]);
    d.part("U3", opamp, [83, 3]);
    d.wire(&[[80, 4], [79, 4], [79, 6]]);
    d.ground([79, 6]);
    d.wire(&[[77, 2], [77, -3]]);
    d.c("C2", 39e-9, [77, -3], [89, -3]);
    d.wire(&[[89, 3], [89, -14]]);
    d.wire(&[[86, 3], [96, 3]]);
    d.output("Low", 1.25, [96, 3]);
    d.r("R3", 10e3, [89, -14], [14, -14]);
    // Damping: how much band-pass reaches the summing amplifier.
    d.wire(&[[57, 2], [57, 18], [96, 18]]);
    d.output("Band", 1.25, [96, 18]);
    d.r("R6", 10e3, [57, 11], [29, 11]);
    d.wire(&[[29, 11], [16, 11]]);
    d.pot("Resonance", 10e3, Taper::Linear, 0.6, [16, 19], [16, 11], LEFT);
    d.ground([16, 19]);
    d.wire(&[[14, 15], [12, 15], [12, 2], [17, 2]]);
    d.wire(&[[26, 1], [26, 24], [96, 24]]);
    d.output("High", 1.25, [96, 24]);
    d.done()
}

fn wah() -> Circuit {
    let mut d = Draw::new(
        "A coil and a capacitor make a peak, and a transistor makes the capacitor look up to \
         forty times bigger than it is. The pedal decides how much, so the peak glides.",
    );
    d.input("In", 0.4, 10e3, [4, 0]);
    d.r("R1", 68e3, [4, 0], [10, 0]);
    d.c("C1", 10e-9, [10, 0], [16, 0]);
    d.wire(&[[16, 0], [25, 0]]);
    d.r("R2", 1.5e3, [25, 0], [31, 0]);
    d.wire(&[[31, 0], [39, 0]]);
    // The tank, standing on the bias node.
    d.wire(&[[18, 0], [18, 2]]);
    d.r("R3", 33e3, [18, 2], [18, 11]);
    d.wire(&[[24, 0], [24, 2]]);
    d.between("L1", PartKind::Inductor(0.5), [24, 2], [24, 11]);
    d.wire(&[[18, 11], [35, 11]]);
    d.c("C2", 4.7e-6, [24, 11], [24, 18]);
    d.ground([24, 18]);
    d.r("R4", 82e3, [30, 11], [30, 18]);
    d.ground([30, 18]);
    d.wire(&[[42, -5], [35, -5], [35, 3]]);
    d.r("R5", 470e3, [35, 3], [35, 11]);
    // Gain.
    d.part("Q1", PartKind::Npn(BjtKind::Silicon), [41, 0]);
    d.rail(9.0, [42, -16]);
    d.r("R6", 22e3, [42, -16], [42, -8]);
    d.wire(&[[42, -8], [42, -2]]);
    d.r("R7", 390.0, [42, 2], [42, 10]);
    d.ground([42, 10]);
    d.wire(&[[42, -5], [84, -5]]);
    d.output("Out", 0.8, [84, -5]);
    // The pedal feeds an emitter follower that drives the capacitor.
    d.c("C3", 220e-9, [50, -5], [50, 1]);
    d.pot("Wah", 100e3, Taper::Linear, 0.5, [50, 9], [50, 1], RIGHT);
    d.ground([50, 9]);
    d.wire(&[[52, 5], [54, 5]]);
    d.c("C4", 220e-9, [54, 5], [62, 5]);
    d.wire(&[[62, 5], [68, 5]]);
    d.rail(9.0, [65, -1]);
    d.r("R8", 470e3, [65, -1], [65, 5]);
    d.part("Q2", PartKind::Npn(BjtKind::Silicon), [70, 5]);
    d.rail(9.0, [71, 1]);
    d.wire(&[[71, 1], [71, 3]]);
    d.wire(&[[71, 7], [71, 11]]);
    d.r("R9", 10e3, [71, 11], [71, 18]);
    d.ground([71, 18]);
    d.wire(&[[71, 9], [77, 9], [77, 24]]);
    d.c("C5", 10e-9, [77, 24], [16, 24]);
    d.wire(&[[16, 24], [16, 0]]);
    d.done()
}

fn low_pass_gate() -> Circuit {
    let mut d = Draw::new(
        "Two photoresistors and two capacitors make a filter; what shines on them is the control \
         signal. A short pulse opens it at once, but the photoresistors take their time to forget \
         the light, so every sound rings down like something struck: quieter and darker together. \
         Gate chooses between a pure filter, both, and a pure volume control.",
    );
    // Dark long after the light is a hundred times weaker than with it.
    let cell = PartKind::Opto { dark: 10e6, lit: 1e3, fall: 0.2 };
    d.input("In", 1.0, 100.0, [4, 4]);
    d.wire(&[[4, 4], [18, 4]]);
    d.put("LD1", cell.clone(), [20, 6], 3, false);
    d.wire(&[[22, 4], [32, 4]]);
    d.put("LD2", cell, [34, 6], 3, false);
    d.wire(&[[36, 4], [56, 4]]);
    // The first capacitor hangs on the output, which keeps the corner sharp.
    d.c("C1", 22e-9, [27, 4], [27, -2]);
    d.wire(&[[27, -10], [66, -10], [66, 5]]);
    d.c("C2", 4.7e-9, [42, 4], [42, 10]);
    // Turned up, both are lifted out of the way while a load is added that
    // the photoresistors divide the signal with.
    let lift = PartKind::Rheostat { ohms: 47e3, taper: Taper::Log, set: 0.5 };
    d.between("Gate", lift.clone(), [27, -2], [27, -10]);
    d.between("Gate", lift, [42, 10], [42, 18]);
    d.ground([42, 18]);
    d.r("R1", 10e3, [50, 4], [50, 10]);
    d.falling("Gate", 1e6, 0.5, [50, 10], [50, 18], RIGHT);
    d.ground([50, 18]);
    d.upended("U1", PartKind::OpAmp { rail: 12.0 }, [59, 5]);
    d.wire(&[[56, 6], [56, 10], [62, 10], [62, 5]]);
    d.wire(&[[62, 5], [70, 5]]);
    d.output("Out", 1.0, [70, 5]);

    // The current through both lights follows the control voltage.
    d.input("Control", 10.0, 1e3, [4, 14]);
    d.r("R2", 100e3, [4, 14], [14, 14]);
    d.rail(12.0, [6, 18]);
    d.pot("Open", 10e3, Taper::Log, 0.2, [6, 18], [6, 26], RIGHT);
    d.ground([6, 26]);
    d.r("R3", 100e3, [8, 22], [14, 22]);
    d.wire(&[[14, 22], [14, 14]]);
    d.wire(&[[14, 14], [20, 14]]);
    // A little pull the other way, so that no control means no light at all.
    d.r("R4", 22e6, [17, 14], [17, 24]);
    d.rail_below(-12.0, [17, 24]);
    d.upended("U2", PartKind::OpAmp { rail: 12.0 }, [23, 15]);
    d.wire(&[[26, 15], [26, 12], [16, 12], [16, 8], [18, 8]]);
    d.wire(&[[22, 8], [32, 8]]);
    d.wire(&[[36, 8], [36, 20]]);
    d.wire(&[[20, 16], [20, 20], [36, 20]]);
    d.r("R5", 470.0, [36, 20], [36, 26]);
    d.ground([36, 26]);
    d.done()
}
