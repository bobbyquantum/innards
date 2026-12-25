//! The boards of Old Voltage, drawn part by part.
//!
//! The ladder follows an idea from a patent of 1969 that ran out in 1986: rungs
//! of transistor pairs whose resistance the current sets. The drawings and all
//! the values here are our own, found by measuring.

use innards_circuit::model::{BjtKind, Circuit, DiodeKind, PartKind, Taper};
use innards_circuit::stock::draw::*;

const SI: DiodeKind = DiodeKind::Silicon;

fn npn() -> PartKind {
    PartKind::Npn(BjtKind::Silicon)
}
fn op() -> PartKind {
    PartKind::OpAmp { rail: 10.0 }
}
fn rheo(ohms: f64, set: f64) -> PartKind {
    PartKind::Rheostat { ohms, taper: Taper::Log, set }
}
fn dc(d: &mut Draw, label: &str, gain: f64, p: [i32; 2]) {
    d.part(label, PartKind::Output { gain, ac: false }, [p[0] + 2, p[1]]);
}

/// Two transistors that turn volts into a current, twice as much per volt.
fn exponential(d: &mut Draw) {
    d.input("Pitch", 1.0, 1.0, [0, 20]);
    d.wire(&[[0, 20], [4, 20]]);
    d.r("R1", 10e3, [4, 20], [10, 20]);
    d.r("R2", 184.8, [12, 20], [12, 26]);
    d.ground([12, 26]);
    // Holds the note down: at 0 V nothing flows and the board is off.
    d.r("R15", 12e3, [17, 20], [17, 28]);
    d.rail_below(-12.0, [17, 28]);
    d.wire(&[[10, 20], [22, 20]]);
    d.part("Q2", npn(), [24, 20]);
    d.mirrored("Q1", npn(), [36, 20]);
    d.wire(&[[38, 20], [40, 20]]);
    d.ground([40, 20]);
    d.wire(&[[25, 22], [25, 24], [35, 24], [35, 22]]);
    d.r("R3", 10e3, [30, 24], [30, 30]);
    d.rail(12.0, [35, 6]);
    d.r("R4", 1.2e6, [35, 6], [35, 14]);
    d.wire(&[[35, 14], [35, 18]]);
    d.wire(&[[35, 14], [44, 14], [44, 29], [47, 29]]);
    d.part("U1", op(), [50, 30]);
    d.wire(&[[47, 31], [46, 31], [46, 33]]);
    d.ground([46, 33]);
    d.wire(&[[53, 30], [56, 30], [56, 36], [30, 36], [30, 30]]);
    d.c("C3", 220e-12, [44, 26], [56, 26]);
    d.wire(&[[56, 26], [56, 30]]);
}

/// Sawtooth core. It flips by itself, so every flip has to take a few time
/// steps: run it at four times the sample rate.
pub fn saw_core() -> Circuit {
    let mut d = Draw::new("Volts become a tone. Q1 and Q2 turn the voltage from the keyboard into a current, twice as much for every octave; at 0 V there is none. It empties C1 at a steady pace, until U2 notices and lets Q3 fill it up again: a sawtooth.");
    exponential(&mut d);
    // The capacitor that Q2 empties.
    d.wire(&[[25, 18], [25, 0]]);
    d.wire(&[[25, 0], [77, 0]]);
    d.c("C1", 10e-9, [31, 0], [31, 6]);
    d.ground([31, 6]);
    d.output("Saw", 0.4, [36, -2]);
    d.wire(&[[36, -2], [36, 0]]);
    // Q3 fills it again. Q4 takes its current away the rest of the time.
    let pnp = PartKind::Pnp(BjtKind::Silicon);
    d.put("Q3", pnp.clone(), [52, -16], 0, true); // b [54,-16] c [51,-14] e [51,-18]
    d.wire(&[[51, -14], [51, 0]]);
    d.put("Q4", pnp, [64, -16], 0, true); // b [66,-16] c [63,-14] e [63,-18]
    d.wire(&[[51, -18], [51, -20], [63, -20], [63, -18]]);
    d.ground([63, -14]);
    d.r("R5", 6.8e3, [57, -20], [57, -28]);
    d.rail(12.0, [57, -28]);
    d.wire(&[[54, -16], [56, -16], [56, -8]]);
    d.r("R10", 11.6e3, [56, -8], [56, -4]);
    d.wire(&[[56, -4], [58, -4]]);
    d.ground([58, -4]);
    d.r("R11", 17e3, [56, -10], [48, -10]);
    d.rail(12.0, [48, -10]);
    d.wire(&[[66, -16], [78, -16]]);
    d.r("R12", 17e3, [70, -16], [70, -24]);
    d.rail(12.0, [70, -24]);
    d.r("R13", 12e3, [70, -16], [70, -10]);
    d.ground([70, -10]);
    d.r("R14", 130e3, [78, -16], [86, -16]);
    // Comparator: when the capacitor is low, X goes high, slowly.
    d.upended("U2", PartKind::Ota { gm: 0.75e-3, imax: 500e-6 }, [80, 1]); // p [77,0] n [77,2] a [83,1] b [80,-2]
    d.wire(&[[80, -2], [86, -2]]);
    d.ground([86, -2]);
    d.wire(&[[83, 1], [92, 1], [92, -16], [86, -16]]);
    d.c("C2", 2e-9, [92, 1], [92, 7]);
    d.ground([92, 7]);
    d.r("R6", 10e3, [97, 1], [97, 7]);
    d.wire(&[[92, 1], [97, 1]]);
    d.ground([97, 7]);
    // Reference 2 V, moved by X.
    d.r("R7", 100e3, [104, 1], [104, 9]);
    d.wire(&[[97, 1], [104, 1]]);
    d.wire(&[[77, 2], [76, 2], [76, 14], [104, 14], [104, 9]]);
    d.rail(12.0, [110, 2]);
    d.r("R8", 210e3, [110, 2], [110, 14]);
    d.wire(&[[104, 14], [110, 14]]);
    d.r("R9", 72e3, [100, 14], [100, 20]);
    d.ground([100, 20]);
    d.done()
}

/// Triangle and pulse out of a sawtooth.
pub fn shaper() -> Circuit {
    let mut d = Draw::new("Two waves out of a sawtooth. Q1 and Q2 let through whichever is higher, the sawtooth or its mirror image: a triangle, with a tiny nick where the sawtooth falls. Q3 and Q4 compare it with a voltage from the Width pot: a pulse.");
    d.input("Saw", 5.0, 100.0, [4, 10]);
    d.wire(&[[4, 10], [40, 10]]);
    d.wire(&[[10, 10], [10, 19]]);
    d.r("R1", 47e3, [10, 19], [18, 19]);
    d.wire(&[[18, 19], [25, 19]]);
    d.part("U1", op(), [28, 20]);
    d.wire(&[[19, 19], [19, 14]]);
    d.r("R2", 47e3, [19, 14], [33, 14]);
    d.wire(&[[33, 14], [33, 20]]);
    d.wire(&[[31, 20], [40, 20]]);
    d.wire(&[[25, 21], [24, 21], [24, 24]]);
    d.r("R3", 39e3, [16, 24], [24, 24]);
    d.rail(12.0, [16, 24]);
    d.r("R4", 1e3, [24, 24], [24, 30]);
    d.ground([24, 30]);
    d.part("Q1", npn(), [42, 10]);
    d.rail(12.0, [43, 8]);
    d.part("Q2", npn(), [42, 20]);
    d.wire(&[[43, 18], [47, 18]]);
    d.rail(12.0, [47, 18]);
    d.wire(&[[43, 12], [51, 12], [51, 22], [43, 22]]);
    d.r("R5", 10e3, [51, 22], [51, 30]);
    d.rail_below(-12.0, [51, 30]);
    d.r("R6", 1e3, [51, 16], [59, 16]);
    d.wire(&[[59, 16], [66, 16]]);
    d.c("C1", 10e-9, [62, 16], [62, 22]);
    d.ground([62, 22]);
    d.output("Triangle", 0.35, [66, 16]);
    // Pulse
    d.wire(&[[8, 10], [8, 40], [18, 40]]);
    d.part("Q3", npn(), [20, 40]);
    d.mirrored("Q4", npn(), [32, 40]);
    d.wire(&[[21, 42], [21, 44], [31, 44], [31, 42]]);
    d.r("R7", 12e3, [26, 44], [26, 52]);
    d.rail_below(-12.0, [26, 52]);
    d.rail(12.0, [21, 38]);
    d.r("R8", 5.6e3, [31, 32], [31, 38]);
    d.rail(12.0, [31, 32]);
    d.wire(&[[31, 38], [56, 38]]);
    d.output("Pulse", 0.14, [56, 38]);
    d.wire(&[[34, 40], [38, 40], [38, 48], [42, 48]]);
    d.pot("Width", 10e3, Taper::Linear, 0.5, [44, 44], [44, 52], LEFT);
    d.r("R9", 27e3, [54, 44], [44, 44]);
    d.rail(12.0, [54, 44]);
    d.r("R10", 29e3, [44, 52], [44, 60]);
    d.rail_below(-12.0, [44, 60]);
    d.done()
}

/// Four pots and an amplifier.
pub fn mixer() -> Circuit {
    let mut d = Draw::new("A volume control for every source, and one amplifier that adds them up. Turned up far it hands the filter more than the filter can take, which is half of the sound.");
    for (i, (name, set)) in [("One", 0.8), ("Two", 0.8), ("Noise", 0.0)].into_iter().enumerate() {
        let y = i as i32 * 14;
        d.input(&format!("{name} in"), 2.0, 100.0, [4, y]);
        d.wire(&[[4, y], [10, y]]);
        d.pot(name, 10e3, Taper::Log, set, [10, y], [10, y + 8], RIGHT);
        d.ground([10, y + 8]);
        d.wire(&[[12, y + 4], [18, y + 4]]);
        d.r(&format!("R{}", i + 1), 47e3, [18, y + 4], [26, y + 4]);
        d.wire(&[[26, y + 4], [30, y + 4]]);
    }
    d.wire(&[[30, 4], [30, 32]]);
    d.wire(&[[30, 17], [37, 17]]);
    d.part("U1", op(), [40, 18]);
    d.wire(&[[37, 19], [36, 19], [36, 22]]);
    d.ground([36, 22]);
    d.wire(&[[33, 17], [33, 10]]);
    d.r("R4", 47e3, [33, 10], [47, 10]);
    d.wire(&[[47, 10], [47, 18]]);
    d.wire(&[[43, 18], [54, 18]]);
    d.output("Mix", 0.5, [54, 18]);
    d.done()
}

/// Four rungs of transistors over a current source that listens to volts.
pub fn ladder() -> Circuit {
    let (y, t) = (42, 5);
    let mut d = Draw::new("Four rungs of transistor pairs. The more current flows down the ladder, the higher up it lets the sound through, and that current is set by a voltage: one more volt, one octave. Resonance feeds what comes out back in upside down until it sings by itself.");
    d.input("In", 1.0, 1e3, [4, y]);
    d.wire(&[[4, y], [16, y]]);
    d.r("R1", 4.7e3, [16, y], [24, y]);
    d.r("R2", 470.0, [26, y], [26, y + 6]);
    d.ground([26, y + 6]);
    d.wire(&[[24, y], [32, y]]);
    d.part("Q1", npn(), [34, y]);
    d.mirrored("Q2", npn(), [46, y]);
    d.wire(&[[35, y + 2], [35, y + 4], [45, y + 4], [45, y + 2]]);
    d.wire(&[[40, y + 4], [40, y + 12]]);
    d.part("Q3", npn(), [39, y + 14]);
    d.wire(&[[40, y + 16], [40, y + 22]]);
    d.rail_below(-12.0, [40, y + 22]);
    // Volts, added up
    d.rail(12.0, [31, 48]);
    d.r("R3", 1.5e6, [31, 48], [31, 54]);
    d.wire(&[[31, 54], [31, 80]]);
    d.wire(&[[31, 56], [37, 56]]);
    d.r("R4", 1.87e3, [31, 80], [31, 86]);
    d.rail_below(-12.0, [31, 86]);
    d.input("Contour in", 10.0, 10.0, [4, 58]);
    d.wire(&[[4, 58], [10, 58]]);
    d.pot("Contour", 1e3, Taper::Linear, 0.3, [10, 58], [10, 66], RIGHT);
    d.ground([10, 66]);
    d.wire(&[[12, 62], [18, 62]]);
    d.r("R16", 100e3, [18, 62], [26, 62]);
    d.wire(&[[26, 62], [31, 62]]);
    d.input("Volts", 1.0, 100.0, [4, 72]);
    d.wire(&[[4, 72], [18, 72]]);
    d.r("R17", 100e3, [18, 72], [26, 72]);
    d.wire(&[[26, 72], [31, 72]]);
    d.pot("Cutoff", 4.7e3, Taper::Linear, 0.5, [10, 80], [10, 88], RIGHT);
    d.rail(12.0, [10, 80]);
    d.rail_below(-12.0, [10, 88]);
    d.wire(&[[12, 84], [16, 84], [16, 77], [18, 77]]);
    d.r("R18", 240e3, [18, 77], [26, 77]);
    d.wire(&[[26, 77], [31, 77]]);
    // What comes out
    d.wire(&[[45, t], [50, t]]);
    d.wire(&[[35, t + 4], [50, t + 4]]);
    d.r("R5", 470e3, [50, t], [56, t]);
    d.r("R6", 470e3, [50, t + 4], [56, t + 4]);
    d.wire(&[[56, t], [58, t], [58, t + 1], [59, t + 1]]);
    d.wire(&[[56, t + 4], [58, t + 4], [58, t + 3], [59, t + 3]]);
    d.upended("U1", op(), [62, t + 2]);
    d.wire(&[[58, t], [58, t - 5]]);
    d.r("R7", 10e6, [58, t - 5], [66, t - 5]);
    d.wire(&[[66, t - 5], [68, t - 5]]);
    d.ground([68, t - 5]);
    d.wire(&[[58, t + 4], [58, t + 8]]);
    d.r("R8", 10e6, [58, t + 8], [68, t + 8]);
    d.wire(&[[68, t + 8], [68, t + 2]]);
    d.wire(&[[65, t + 2], [81, t + 2]]);
    d.wire(&[[72, t + 2], [72, y - 10]]);
    d.pot("Resonance", 5e3, Taper::Linear, 0.3, [72, y - 10], [72, y - 2], LEFT);
    d.ground([72, y - 2]);
    d.wire(&[[70, y - 6], [66, y - 6], [66, y], [64, y]]);
    d.r("R9", 1.2e3, [64, y], [56, y]);
    d.wire(&[[56, y], [48, y]]);
    d.r("R10", 470.0, [53, y], [53, y + 6]);
    d.ground([53, y + 6]);
    // The same pot's second track makes up for the bass that resonance takes.
    d.upended("U2", op(), [84, 8]);
    d.wire(&[[81, 9], [80, 9], [80, 14]]);
    d.r("R19", 10e3, [80, 14], [80, 20]);
    d.ground([80, 20]);
    d.between("Resonance", PartKind::Rheostat { ohms: 12e3, taper: Taper::Linear, set: 0.3 }, [80, 14], [90, 14]);
    d.wire(&[[90, 14], [90, 8]]);
    d.wire(&[[87, 8], [98, 8]]);
    d.output("Out", 3.0, [98, 8]);
    // The rungs
    d.rail(12.0, [40, -4]);
    d.wire(&[[35, 0], [35, -4], [45, -4], [45, 0]]);
    d.r("R11", 6.2e3, [40, -4], [40, 2]);
    let rows = [2, 12, 20, 28];
    for (k, y) in rows.into_iter().enumerate() {
        d.mirrored(&format!("Q{}", 10 - 2 * k), npn(), [36, y]);
        d.part(&format!("Q{}", 11 - 2 * k), npn(), [44, y]);
        d.wire(&[[38, y], [42, y]]);
        let ohms = if k == 3 { 2e3 } else { 1.2e3 };
        d.r(&format!("R{}", 12 + k), ohms, [40, y], [40, y + 4]);
        let (next, cap): (i32, i32) = match rows.get(k + 1) {
            Some(below) => { d.wire(&[[40, y + 4], [40, *below]]); (below - 2, y + 5) }
            None => (40, 36),
        };
        for x in [35, 45] { d.wire(&[[x, y + 2], [x, next]]); }
        d.c(&format!("C{}", 4 - k), 68e-9, [35, cap], [39, cap]);
        d.wire(&[[39, cap], [45, cap]]);
    }
    d.ground([40, 32]);
    d.done()
}

/// Attack, decay, sustain, release.
pub fn contour() -> Circuit {
    let mut d = Draw::new("One big capacitor, C2, and three ways to fill and empty it. A key makes U1 flip, and Q1 fills it through Attack. When it is full U1 flips back, and it runs out through Decay until the voltage from the Sustain pot stops it. Let go, and the rest leaves through Release. U3 looks at C2 without taking anything from it, so a held note stays.");
    d.input("Gate", 10.0, 100.0, [4, 0]);
    d.wire(&[[4, 0], [14, 0]]);
    d.r("R1", 22e3, [14, 0], [22, 0]);
    d.wire(&[[22, 0], [28, 0]]);
    d.input("Trigger", 15.0, 100.0, [4, 8]);
    d.wire(&[[4, 8], [14, 8]]);
    d.r("R2", 22e3, [14, 8], [22, 8]);
    d.wire(&[[22, 8], [28, 8]]);
    d.r("R3", 33e3, [14, 14], [22, 14]);
    d.rail_below(-12.0, [14, 14]);
    d.wire(&[[22, 14], [28, 14]]);
    d.wire(&[[28, -8], [28, 14]]);
    d.r("R4", 27e3, [28, -8], [44, -8]);
    d.upended("U1", PartKind::Ota { gm: 2e-3, imax: 1e-3 }, [34, 9]);
    d.wire(&[[31, 10], [28, 10]]);
    d.wire(&[[31, 8], [30, 8], [30, 48], [112, 48], [112, 26], [108, 26]]);
    d.wire(&[[34, 6], [38, 6]]);
    d.ground([38, 6]);
    d.wire(&[[37, 9], [54, 9]]);
    d.wire(&[[44, -8], [44, 9]]);
    d.c("C1", 10e-9, [44, 9], [44, 16]);
    d.ground([44, 16]);
    d.r("R5", 10e3, [48, 9], [48, 16]);
    d.ground([48, 16]);
    d.part("Q1", npn(), [56, 9]);
    d.rail(12.0, [57, 7]);
    d.wire(&[[57, 11], [57, 13], [62, 13]]);
    d.r("R6", 1.8e3, [62, 13], [68, 13]);
    d.between("Attack", rheo(4.7e6, 0.0), [68, 13], [78, 13]);
    d.wire(&[[78, 13], [102, 13]]);
    d.c("C2", 1e-6, [84, 13], [84, 20]);
    d.ground([84, 20]);
    d.upended("U3", op(), [105, 14]);
    d.wire(&[[108, 14], [108, 18], [102, 18], [102, 15]]);
    d.r("R7", 47e3, [108, 18], [108, 24]);
    d.wire(&[[108, 24], [108, 28]]);
    d.r("R8", 56e3, [108, 28], [108, 34]);
    d.ground([108, 34]);
    d.wire(&[[108, 14], [116, 14]]);
    d.between("Decay", rheo(4.7e6, 0.5), [88, 13], [88, 23]);
    d.diode("D1", SI, [88, 23], [88, 29]);
    d.wire(&[[88, 29], [88, 36]]);
    d.r("R9", 470.0, [80, 36], [88, 36]);
    d.part("U2", op(), [70, 36]);
    d.wire(&[[73, 36], [80, 36]]);
    d.wire(&[[75, 36], [75, 32], [66, 32], [66, 35], [67, 35]]);
    d.wire(&[[67, 37], [62, 37]]);
    d.r("R10", 100e3, [54, 37], [62, 37]);
    d.wire(&[[52, 37], [54, 37]]);
    d.pot("Sustain", 10e3, Taper::Linear, 0.6, [50, 33], [50, 41], RIGHT);
    d.ground([50, 41]);
    d.r("R11", 33e3, [42, 33], [50, 33]);
    d.rail(12.0, [42, 33]);
    d.wire(&[[52, 9], [52, 27]]);
    d.diode("D2", SI, [52, 27], [62, 27]);
    d.wire(&[[62, 27], [62, 37]]);
    d.between("Release", rheo(4.7e6, 0.4), [96, 13], [96, 23]);
    d.diode("D3", SI, [96, 23], [96, 29]);
    d.r("R12", 470.0, [96, 29], [96, 35]);
    d.wire(&[[96, 35], [96, 44], [8, 44], [8, 0]]);
    dc(&mut d, "Out", 1.0 / 3.0, [116, 14]);
    d.done()
}

/// The last pair of transistors: how much of the sound gets out.
pub fn amplifier() -> Circuit {
    let mut d = Draw::new("Two transistors share the current that Q3 allows them. The more there is of it, the more they make of the sound at the first one's base. U1 takes the difference, so the current itself is never heard.");
    d.input("In", 1.0, 100.0, [4, 10]);
    d.wire(&[[4, 10], [8, 10]]);
    d.r("R1", 8.2e3, [8, 10], [16, 10]);
    d.wire(&[[16, 10], [28, 10]]);
    d.r("R2", 220.0, [20, 10], [20, 16]);
    d.ground([20, 16]);
    d.part("Q1", npn(), [30, 10]);
    d.mirrored("Q2", npn(), [42, 10]);
    d.wire(&[[44, 10], [46, 10]]);
    d.r("R3", 220.0, [46, 10], [46, 16]);
    d.ground([46, 16]);
    d.wire(&[[31, 12], [31, 14], [41, 14], [41, 12]]);
    d.wire(&[[36, 14], [36, 20]]);
    d.part("Q3", npn(), [35, 22]);
    d.input("Loudness", 5.0, 100.0, [4, 22]);
    d.wire(&[[4, 22], [12, 22]]);
    d.r("R4", 8.7e3, [12, 22], [20, 22]);
    d.wire(&[[20, 22], [33, 22]]);
    d.r("R5", 10e3, [24, 22], [24, 30]);
    d.rail_below(-12.0, [24, 30]);
    d.r("R6", 4.7e3, [36, 24], [36, 30]);
    d.rail_below(-6.0, [36, 30]);
    d.r("R7", 10e3, [31, 0], [31, 8]);
    d.rail(12.0, [31, 0]);
    d.r("R8", 10e3, [41, 0], [41, 8]);
    d.rail(12.0, [41, 0]);
    d.wire(&[[41, 7], [50, 7]]);
    d.r("R9", 47e3, [50, 7], [58, 7]);
    d.wire(&[[58, 7], [63, 7], [63, 6]]);
    d.r("R10", 47e3, [60, 7], [60, 15]);
    d.ground([60, 15]);
    d.wire(&[[31, 7], [35, 7], [35, -4], [50, -4]]);
    d.r("R11", 47e3, [50, -4], [58, -4]);
    d.wire(&[[58, -4], [64, -4]]);
    d.wire(&[[61, -4], [61, 4], [63, 4]]);
    d.r("R12", 47e3, [64, -4], [72, -4]);
    d.wire(&[[72, -4], [72, 5]]);
    d.part("U1", op(), [66, 5]);
    d.wire(&[[69, 5], [80, 5]]);
    d.output("Out", 0.4, [80, 5]);
    d.done()
}
