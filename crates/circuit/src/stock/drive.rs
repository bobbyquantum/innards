//! Boosts, overdrives and fuzzes.

use super::Entry;
use super::draw::{DOWN, Draw, RIGHT};
use crate::model::{BjtKind, Circuit, DiodeKind, PartKind, Taper};

pub const LIST: &[Entry] = &[
    ("diode-clipper", "Diode Clipper", diode_clipper),
    ("overdrive", "Soft-Clip Overdrive", overdrive),
    ("distortion", "Hard-Clip Distortion", distortion),
    ("fuzz-germanium", "Germanium Fuzz", fuzz_germanium),
    ("fuzz-silicon", "Silicon Fuzz", fuzz_silicon),
    ("octave-fuzz", "Octave Fuzz", octave_fuzz),
    ("jfet-boost", "JFET Boost", jfet_boost),
    ("inverter-drive", "Inverter Drive", inverter_drive),
];

const OPAMP: PartKind = PartKind::OpAmp { rail: 4.5 };

fn diode_clipper() -> Circuit {
    let mut d = Draw::new(
        "Two diodes back to back hold the signal between ±0.6 volts. Nothing else in audio \
         does so much with so little.",
    );
    d.input("In", 10.0, 100.0, [4, 0]);
    d.wire(&[[4, 0], [8, 0]]);
    d.pot("Drive", 10e3, Taper::Log, 0.5, [8, 0], [8, 8], RIGHT);
    d.ground([8, 8]);
    d.wire(&[[10, 4], [12, 4]]);
    d.r("R1", 1e3, [12, 4], [18, 4]);
    d.diode("D1", DiodeKind::Silicon, [21, 4], [21, 12]);
    d.diode("D2", DiodeKind::Silicon, [27, 12], [27, 4]);
    d.c("C1", 10e-9, [33, 4], [33, 12]);
    d.wire(&[[18, 4], [42, 4]]);
    d.wire(&[[21, 12], [33, 12]]);
    d.ground([27, 12]);
    d.pot("Level", 100e3, Taper::Log, 0.8, [42, 4], [42, 12], RIGHT);
    d.ground([42, 12]);
    d.wire(&[[44, 8], [48, 8]]);
    d.output("Out", 1.8, [48, 8]);
    d.done()
}

/// Input coupling and a non-inverting op-amp whose gain is set by a pot in
/// the feedback path. Leaves the output on the node (`out`, 1); the feedback
/// network hangs below on row 8 between x = 24 and `out`.
fn gain_stage(d: &mut Draw, out: i32, pot: &str, set: f64, leg: f64, cap: f64) {
    d.input("In", 0.3, 10e3, [4, 0]);
    d.c("C1", 47e-9, [4, 0], [12, 0]);
    d.r("R1", 510e3, [12, 0], [12, 6]);
    d.ground([12, 6]);
    d.wire(&[[12, 0], [18, 0]]);
    d.upended("U1", OPAMP, [21, 1]);
    d.wire(&[[18, 2], [17, 2], [17, 8]]);
    d.r("R2", leg, [17, 8], [17, 14]);
    d.c("C2", cap, [17, 14], [17, 20]);
    d.ground([17, 20]);
    d.wire(&[[17, 8], [26, 8]]);
    let kind = PartKind::Rheostat { ohms: 500e3, taper: Taper::Log, set };
    d.between(pot, kind, [26, 8], [34, 8]);
    d.r("R3", 10e3, [34, 8], [out, 8]);
    d.wire(&[[out, 8], [out, 1]]);
    d.wire(&[[24, 1], [out, 1]]);
}

fn overdrive() -> Circuit {
    let mut d = Draw::new(
        "Diodes in the feedback loop round the peaks off instead of cutting them, and the \
         clean signal always rides on top. Bass stays tight because only the mids get the \
         full gain.",
    );
    gain_stage(&mut d, 42, "Drive", 0.6, 4.7e3, 47e-9);
    d.wire(&[[24, 8], [24, 20]]);
    d.wire(&[[42, 8], [42, 20]]);
    d.diode("D1", DiodeKind::Silicon, [24, 12], [42, 12]);
    d.diode("D2", DiodeKind::Silicon, [42, 16], [24, 16]);
    d.c("C3", 51e-12, [24, 20], [42, 20]);
    // Fixed low-pass, then an active tilt.
    d.wire(&[[42, 1], [44, 1]]);
    d.r("R4", 1e3, [44, 1], [50, 1]);
    d.c("C4", 220e-9, [51, 1], [51, 9]);
    d.ground([51, 9]);
    d.wire(&[[50, 1], [54, 1]]);
    d.r("R5", 1e3, [54, 1], [60, 1]);
    d.wire(&[[60, 1], [68, 1]]);
    d.upended("U2", OPAMP, [71, 2]);
    d.wire(&[[68, 3], [67, 3], [67, 7]]);
    d.r("R6", 1e3, [67, 7], [77, 7]);
    d.wire(&[[77, 7], [77, 2]]);
    d.wire(&[[61, 1], [61, 13]]);
    d.pot("Tone", 5e3, Taper::Linear, 0.5, [73, 13], [61, 13], DOWN);
    d.wire(&[[67, 7], [67, 10], [73, 10], [73, 13]]);
    d.r("R7", 220.0, [67, 15], [67, 21]);
    d.c("C5", 220e-9, [67, 21], [67, 27]);
    d.ground([67, 27]);
    d.wire(&[[74, 2], [84, 2]]);
    d.pot("Level", 100e3, Taper::Log, 0.8, [84, 2], [84, 10], RIGHT);
    d.ground([84, 10]);
    d.wire(&[[86, 6], [90, 6]]);
    d.output("Out", 4.0, [90, 6]);
    d.done()
}

fn distortion() -> Circuit {
    let mut d = Draw::new(
        "A lot of clean gain, then two diodes to ground that chop the tops flat. Harder and \
         buzzier than clipping in the loop; Filter takes the edge off.",
    );
    gain_stage(&mut d, 42, "Drive", 0.5, 1e3, 1e-6);
    d.c("C3", 1e-6, [42, 1], [50, 1]);
    d.r("R4", 1e3, [50, 1], [56, 1]);
    d.wire(&[[56, 1], [66, 1]]);
    d.diode("D1", DiodeKind::Silicon, [58, 1], [58, 9]);
    d.diode("D2", DiodeKind::Silicon, [64, 9], [64, 1]);
    d.wire(&[[58, 9], [64, 9]]);
    d.ground([61, 9]);
    d.falling("Filter", 100e3, 0.7, [66, 1], [74, 1], DOWN);
    d.r("R5", 1.5e3, [74, 1], [80, 1]);
    d.c("C4", 3.3e-9, [81, 1], [81, 9]);
    d.ground([81, 9]);
    d.wire(&[[80, 1], [94, 1]]);
    d.pot("Level", 1e6, Taper::Log, 0.8, [94, 1], [94, 9], RIGHT);
    d.ground([94, 9]);
    d.wire(&[[96, 5], [100, 5]]);
    d.output("Out", 3.0, [100, 5]);
    d.done()
}

/// Two transistors, the second one feeding its emitter back to the first
/// one's base.
fn fuzz(blurb: &str, kind: BjtKind, bias: f64) -> Circuit {
    let mut d = Draw::new(blurb);
    let npn = PartKind::Npn(kind);
    d.input("In", 0.2, 10e3, [4, 0]);
    d.c("C1", 2.2e-6, [4, 0], [14, 0]);
    d.wire(&[[14, 0], [18, 0]]);
    d.part("Q1", npn.clone(), [20, 0]);
    d.wire(&[[21, 2], [21, 4]]);
    d.ground([21, 4]);
    d.rail(9.0, [21, -26]);
    d.r("R1", 33e3, [21, -26], [21, -14]);
    d.wire(&[[21, -14], [21, -2]]);
    d.wire(&[[21, -6], [28, -6]]);
    d.part("Q2", npn, [30, -6]);
    d.rail(9.0, [31, -26]);
    d.r("R2", 1e3, [31, -26], [31, -20]);
    d.r("R4", 3.3e3, [31, -20], [31, -14]);
    let rheostat = PartKind::Rheostat { ohms: 20e3, taper: Taper::Linear, set: bias };
    d.between("Bias", rheostat, [31, -14], [31, -8]);
    d.wire(&[[31, -4], [31, 2]]);
    d.pot("Fuzz", 1e3, Taper::ReverseLog, 0.8, [31, 2], [31, 10], RIGHT);
    d.ground([31, 10]);
    d.wire(&[[33, 6], [38, 6]]);
    d.c("C2", 22e-6, [38, 6], [38, 14]);
    d.ground([38, 14]);
    d.wire(&[[31, 0], [26, 0], [26, 10]]);
    d.r("R3", 100e3, [26, 10], [16, 10]);
    d.wire(&[[16, 10], [16, 0]]);
    d.c("C3", 22e-9, [31, -20], [45, -20]);
    d.wire(&[[45, -20], [47, -20]]);
    d.pot("Level", 500e3, Taper::Log, 0.8, [47, -20], [47, -12], RIGHT);
    d.ground([47, -12]);
    d.wire(&[[49, -16], [53, -16]]);
    d.output("Out", 2.4, [53, -16]);
    d.done()
}

fn fuzz_germanium() -> Circuit {
    fuzz(
        "Two leaky germanium transistors chasing each other's tails. Woolly, uneven and warm; \
         play softer and it cleans up.",
        BjtKind::Germanium,
        0.25,
    )
}

fn fuzz_silicon() -> Circuit {
    fuzz(
        "The same two-transistor loop with silicon parts: more gain, harder edges, a brighter \
         snarl. Turn Bias to starve it until it sputters.",
        BjtKind::Silicon,
        0.1,
    )
}

fn octave_fuzz() -> Circuit {
    let mut d = Draw::new(
        "One transistor makes a copy of the signal and its mirror image, two diodes keep \
         whichever is higher. Every half-wave becomes a whole one, and the note jumps up an \
         octave.",
    );
    gain_stage(&mut d, 42, "Fuzz", 0.5, 4.7e3, 470e-9);
    d.c("C3", 1e-6, [42, 1], [50, 1]);
    d.wire(&[[50, 1], [59, 1]]);
    d.rail(12.0, [53, -14]);
    d.r("R4", 470e3, [53, -14], [53, -4]);
    d.wire(&[[53, -4], [53, 1]]);
    d.r("R5", 200e3, [53, 1], [53, 11]);
    d.ground([53, 11]);
    d.part("Q1", PartKind::Npn(BjtKind::Silicon), [61, 1]);
    d.rail(12.0, [62, -14]);
    d.r("R6", 4.7e3, [62, -14], [62, -6]);
    d.wire(&[[62, -6], [62, -1]]);
    d.r("R7", 4.7e3, [62, 5], [62, 11]);
    d.wire(&[[62, 3], [62, 5]]);
    d.ground([62, 11]);
    d.c("C4", 1e-6, [62, -4], [74, -4]);
    d.c("C5", 1e-6, [62, 5], [74, 5]);
    d.r("R8", 47e3, [75, -4], [75, 2]);
    d.ground([75, 2]);
    d.wire(&[[74, -4], [81, -4]]);
    d.diode("D1", DiodeKind::Germanium, [81, -4], [89, -4]);
    d.wire(&[[74, 5], [75, 5], [75, 7]]);
    d.pot("Octave", 47e3, Taper::Linear, 1.0, [75, 7], [75, 15], RIGHT);
    d.ground([75, 15]);
    d.wire(&[[77, 11], [81, 11]]);
    d.diode("D2", DiodeKind::Germanium, [81, 11], [89, 11]);
    d.wire(&[[89, -4], [89, 11]]);
    d.wire(&[[89, 3], [103, 3]]);
    d.r("R9", 47e3, [92, 3], [92, 11]);
    d.ground([92, 11]);
    d.pot("Level", 500e3, Taper::Log, 0.8, [103, 3], [103, 11], RIGHT);
    d.ground([103, 11]);
    d.wire(&[[105, 7], [109, 7]]);
    d.output("Out", 1.6, [109, 7]);
    d.done()
}

fn jfet_boost() -> Circuit {
    let mut d = Draw::new(
        "A single field-effect transistor run like a valve: gentle, mostly second harmonic. \
         Boost lets the source capacitor do its work.",
    );
    d.input("In", 0.8, 10e3, [4, 0]);
    d.c("C1", 47e-9, [4, 0], [12, 0]);
    d.r("R1", 1e6, [15, 0], [15, 8]);
    d.ground([15, 8]);
    d.wire(&[[12, 0], [21, 0]]);
    d.part("J1", PartKind::Njf, [23, 0]);
    d.rail(15.0, [24, -16]);
    d.r("R2", 4.7e3, [24, -16], [24, -8]);
    d.wire(&[[24, -8], [24, -2]]);
    d.wire(&[[24, 2], [24, 6]]);
    d.r("R3", 1e3, [24, 6], [24, 14]);
    d.ground([24, 14]);
    d.wire(&[[24, 4], [32, 4]]);
    d.c("C2", 22e-6, [32, 4], [32, 10]);
    d.falling("Boost", 10e3, 0.6, [32, 10], [32, 18], RIGHT);
    d.ground([32, 18]);
    d.c("C3", 1e-6, [24, -5], [36, -5]);
    d.wire(&[[36, -5], [40, -5]]);
    d.pot("Level", 100e3, Taper::Log, 0.8, [40, -5], [40, 3], RIGHT);
    d.ground([40, 3]);
    d.wire(&[[42, -1], [46, -1]]);
    d.output("Out", 0.7, [46, -1]);
    d.done()
}

fn inverter_drive() -> Circuit {
    let mut d = Draw::new(
        "A logic inverter talked into being an amplifier. Its two transistors hand over \
         smoothly, so it squashes long before it clips.",
    );
    d.input("In", 1.0, 10e3, [4, 0]);
    d.c("C1", 47e-9, [4, 0], [12, 0]);
    d.r("R1", 22e3, [12, 0], [20, 0]);
    d.wire(&[[20, 0], [23, 0]]);
    d.wire(&[[25, -5], [23, -5], [23, 12], [26, 12]]);
    d.wire(&[[25, 5], [23, 5]]);
    d.part("M1", PartKind::Pmos, [27, -5]);
    d.part("M2", PartKind::Nmos, [27, 5]);
    d.wire(&[[28, -3], [28, 3]]);
    d.rail(5.0, [28, -9]);
    d.wire(&[[28, -9], [28, -7]]);
    d.ground([28, 7]);
    let drive = PartKind::Rheostat { ohms: 1e6, taper: Taper::Log, set: 0.6 };
    d.between("Drive", drive, [26, 12], [34, 12]);
    d.r("R2", 47e3, [34, 12], [42, 12]);
    d.wire(&[[42, 12], [42, 0]]);
    d.wire(&[[28, 0], [44, 0]]);
    d.r("R3", 1e3, [36, 0], [36, 7]);
    d.ground([36, 7]);
    d.c("C2", 1e-6, [44, 0], [52, 0]);
    d.falling("Tone", 100e3, 0.7, [52, 0], [60, 0], DOWN);
    d.c("C3", 2.2e-9, [64, 0], [64, 8]);
    d.ground([64, 8]);
    d.wire(&[[60, 0], [77, 0]]);
    d.pot("Level", 1e6, Taper::Log, 0.8, [77, 0], [77, 8], RIGHT);
    d.ground([77, 8]);
    d.wire(&[[79, 4], [83, 4]]);
    d.output("Out", 0.9, [83, 4]);
    d.done()
}
