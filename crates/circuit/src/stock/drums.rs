//! Drum voices. Each has a trigger input: any pulse to 1.0, however short.

use super::Entry;
use super::draw::{DOWN, Draw, LEFT, RIGHT, UP};
use crate::model::{BjtKind, Circuit, DiodeKind, PartKind, Pt, Taper};

pub const LIST: &[Entry] = &[
    ("kick", "Bridged-T Kick", kick),
    ("tom", "Bridged-T Tom", tom),
    ("snare", "Snare", snare),
    ("cowbell", "Cowbell", cowbell),
    ("cowbell-gate", "Cowbell, Clocked", cowbell_gate),
];

const OPAMP: PartKind = PartKind::OpAmp { rail: 9.0 };

/// Trigger input at [4, `y`] and a capacitor that catches its peak through a
/// diode and bleeds off, so that the length of the pulse doesn't matter.
/// The envelope is on the node ([24, `y`]).
fn trigger(d: &mut Draw, y: i32) {
    d.input("Trigger", 9.0, 50.0, [4, y]);
    d.wire(&[[4, y], [8, y]]);
    envelope(d, y, 1, 100e-9, 10e3);
}

fn envelope(d: &mut Draw, y: i32, n: usize, farads: f64, ohms: f64) {
    d.diode(&format!("D{n}"), DiodeKind::Silicon, [8, y], [14, y]);
    d.wire(&[[14, y], [24, y]]);
    d.c(&format!("C{n}"), farads, [16, y], [16, y + 8]);
    d.ground([16, y + 8]);
    d.r(&format!("R{n}"), ohms, [23, y], [23, y + 8]);
    d.ground([23, y + 8]);
}

/// How long a resonator rings.
enum Decay {
    Fixed,
    Pot(&'static str, f64),
}

struct Resonator {
    /// Position of the bridge's left end.
    at: Pt,
    /// First number for the part labels.
    n: usize,
    cap: f64,
    /// The shunt leg: fixed plus variable resistance. The bridge has a
    /// hundred times that, which keeps the tone the same at every pitch.
    fixed: f64,
    pot: f64,
    pitch: &'static str,
    set: f64,
    decay: Decay,
    /// Resistor from the output to the decay control.
    regen: f64,
}

/// Right end of the resonator, where its output is.
const SPAN: i32 = 40;

/// An op-amp with a bridged-T network in its feedback path: a tuned circuit
/// without a coil. A little positive feedback stretches the ringing. Hit it
/// at [x + 16, y + 8]; its output is at [x + SPAN, y + 30].
fn resonator(d: &mut Draw, r: Resonator) {
    let [x, y] = r.at;
    let at = |dx: i32, dy: i32| [x + dx, y + dy];
    let label = |c: &str, k: usize| format!("{c}{}", r.n + k);
    d.wire(&[at(0, -2), at(0, 29), at(3, 29)]);
    d.r(&label("R", 0), r.fixed * 100.0, at(0, -2), at(10, -2));
    d.falling_with(r.pitch, r.pot * 100.0, Taper::Linear, r.set, at(10, -2), at(24, -2), UP);
    d.wire(&[at(24, -2), at(SPAN, -2), at(SPAN, 30)]);
    d.c(&label("C", 0), r.cap, at(0, 4), at(12, 4));
    d.wire(&[at(12, 4), at(16, 4)]);
    d.c(&label("C", 1), r.cap, at(16, 4), at(SPAN, 4));
    d.wire(&[at(16, 4), at(16, 9)]);
    d.r(&label("R", 1), r.fixed, at(16, 9), at(16, 15));
    d.falling_with(r.pitch, r.pot, Taper::Linear, r.set, at(16, 15), at(16, 23), RIGHT);
    d.ground(at(16, 23));
    d.part(&format!("U{}", r.n), OPAMP, at(6, 30));
    d.wire(&[at(9, 30), at(SPAN, 30)]);
    d.wire(&[at(SPAN, 30), at(SPAN, 36)]);
    d.r(&label("R", 2), r.regen, at(SPAN, 36), at(26, 36));
    d.wire(&[at(26, 36), at(18, 36)]);
    let tap = match r.decay {
        Decay::Fixed => {
            d.r(&label("R", 3), 6.8e3, at(18, 36), at(18, 42));
            d.ground(at(18, 42));
            at(18, 36)
        }
        Decay::Pot(name, set) => {
            d.pot(name, 10e3, Taper::ReverseLog, set, at(18, 36), at(18, 44), LEFT);
            d.ground(at(18, 44));
            at(16, 40)
        }
    };
    d.wire(&[tap, [x + 2, tap[1]], at(2, 31), at(3, 31)]);
}

fn kick() -> Circuit {
    let mut d = Draw::new(
        "An amplifier with a filter in its feedback path, on the brink of oscillating. A \
         pulse kicks it and it booms. Punch briefly shorts part of the filter, so the note \
         starts high and drops.",
    );
    trigger(&mut d, 8);
    d.wire(&[[24, 8], [30, 8]]);
    d.r("R3", 220e3, [30, 8], [38, 8]);
    d.wire(&[[38, 8], [60, 8]]);
    resonator(
        &mut d,
        Resonator {
            at: [44, 0],
            n: 4,
            cap: 33e-9,
            fixed: 3.3e3,
            pot: 10e3,
            pitch: "Pitch",
            set: 0.4,
            decay: Decay::Pot("Decay", 0.5),
            regen: 560e3,
        },
    );
    // Pitch envelope.
    d.wire(&[[6, 8], [6, 28], [8, 28]]);
    envelope(&mut d, 28, 2, 1e-6, 47e3);
    d.wire(&[[24, 28], [35, 28]]);
    d.pot("Punch", 100e3, Taper::Linear, 0.5, [35, 28], [35, 36], RIGHT);
    d.ground([35, 36]);
    d.r("R8", 100e3, [37, 32], [42, 32]);
    d.wire(&[[42, 32], [42, 17], [47, 17]]);
    d.part("Q1", PartKind::Npn(BjtKind::Silicon), [49, 17]);
    d.wire(&[[50, 15], [60, 15]]);
    d.wire(&[[50, 19], [50, 21]]);
    d.ground([50, 21]);
    // Take the click off, then out.
    d.wire(&[[84, 30], [88, 30]]);
    d.r("R9", 1e3, [88, 30], [94, 30]);
    d.falling("Tone", 47e3, 0.7, [94, 30], [104, 30], DOWN);
    d.c("C6", 47e-9, [106, 30], [106, 38]);
    d.ground([106, 38]);
    d.wire(&[[104, 30], [120, 30]]);
    d.pot("Level", 500e3, Taper::Log, 0.8, [120, 30], [120, 38], RIGHT);
    d.ground([120, 38]);
    d.wire(&[[122, 34], [126, 34]]);
    d.output("Out", 0.3, [126, 34]);
    d.done()
}

fn tom() -> Circuit {
    let mut d = Draw::new(
        "The kick's smaller sibling. While it is loud, two diodes conduct and tighten the \
         tuning, so the pitch sinks as the note dies away.",
    );
    trigger(&mut d, 8);
    d.wire(&[[24, 8], [30, 8]]);
    d.r("R3", 120e3, [30, 8], [38, 8]);
    d.wire(&[[38, 8], [60, 8]]);
    resonator(
        &mut d,
        Resonator {
            at: [44, 0],
            n: 4,
            cap: 15e-9,
            fixed: 3.3e3,
            pot: 10e3,
            pitch: "Pitch",
            set: 0.4,
            decay: Decay::Pot("Decay", 0.4),
            regen: 750e3,
        },
    );
    d.falling("Bend", 100e3, 0.7, [60, 15], [72, 15], UP);
    d.wire(&[[72, 15], [79, 15]]);
    d.diode("D2", DiodeKind::Germanium, [73, 15], [73, 20]);
    d.diode("D3", DiodeKind::Germanium, [79, 20], [79, 15]);
    d.wire(&[[73, 20], [79, 20]]);
    d.r("R8", 22e3, [76, 20], [76, 26]);
    d.ground([76, 26]);
    d.wire(&[[84, 30], [96, 30]]);
    d.pot("Level", 100e3, Taper::Log, 0.8, [96, 30], [96, 38], RIGHT);
    d.ground([96, 38]);
    d.wire(&[[98, 34], [102, 34]]);
    d.output("Out", 0.4, [102, 34]);
    d.done()
}

fn snare() -> Circuit {
    let mut d = Draw::new(
        "Two short resonators for the shell and gated noise for the wires. Feed noise into \
         the second input; the trigger opens it.",
    );
    trigger(&mut d, 8);
    d.wire(&[[24, 8], [30, 8]]);
    d.wire(&[[30, 8], [30, 64]]);
    for (k, (y, cap)) in [(0, 18e-9), (56, 10e-9)].into_iter().enumerate() {
        d.r(&format!("R{}", 21 + k), 220e3, [30, y + 8], [38, y + 8]);
        d.wire(&[[38, y + 8], [60, y + 8]]);
        resonator(
            &mut d,
            Resonator {
                at: [44, y],
                n: 4 + 4 * k,
                cap,
                fixed: 3.3e3,
                pot: 3.3e3,
                pitch: "Tune",
                set: 0.5,
                decay: Decay::Fixed,
                regen: 510e3,
            },
        );
    }
    // Noise: a transistor chops the envelope to ribbons.
    d.wire(&[[6, 8], [6, 114], [8, 114]]);
    d.diode("D2", DiodeKind::Silicon, [8, 114], [14, 114]);
    d.wire(&[[14, 114], [44, 114]]);
    d.c("C2", 4.7e-6, [16, 114], [16, 130]);
    d.ground([16, 130]);
    d.r("R2", 4.7e3, [24, 114], [24, 120]);
    let snap = PartKind::Rheostat { ohms: 220e3, taper: Taper::Log, set: 0.5 };
    d.between("Snap", snap, [24, 120], [24, 130]);
    d.ground([24, 130]);
    d.r("R12", 22e3, [44, 114], [44, 122]);
    d.input("Noise", 2.0, 1e3, [4, 138]);
    d.c("C12", 47e-9, [4, 138], [24, 138]);
    d.r("R13", 22e3, [24, 138], [36, 138]);
    d.wire(&[[36, 138], [41, 138]]);
    d.r("R14", 100e3, [37, 138], [37, 146]);
    d.ground([37, 146]);
    d.part("Q1", PartKind::Npn(BjtKind::Silicon), [43, 138]);
    d.wire(&[[44, 122], [44, 136]]);
    d.wire(&[[44, 140], [44, 142]]);
    d.ground([44, 142]);
    d.c("C13", 1e-9, [44, 128], [56, 128]);
    d.r("R15", 47e3, [58, 128], [58, 136]);
    d.ground([58, 136]);
    d.wire(&[[56, 128], [70, 128]]);
    d.pot("Wires", 100e3, Taper::Log, 0.7, [70, 128], [70, 136], RIGHT);
    d.ground([70, 136]);
    // Mixer.
    d.wire(&[[84, 30], [90, 30]]);
    d.r("R16", 22e3, [90, 30], [98, 30]);
    d.wire(&[[84, 86], [90, 86]]);
    d.r("R17", 47e3, [90, 86], [98, 86]);
    d.wire(&[[72, 132], [90, 132]]);
    d.r("R18", 22e3, [90, 132], [98, 132]);
    d.wire(&[[98, 30], [102, 30], [102, 132], [98, 132]]);
    d.wire(&[[98, 86], [102, 86]]);
    d.wire(&[[102, 60], [109, 60]]);
    d.part("U12", OPAMP, [112, 61]);
    d.wire(&[[109, 62], [108, 62], [108, 64]]);
    d.ground([108, 64]);
    d.wire(&[[106, 60], [106, 54]]);
    d.r("R19", 22e3, [106, 54], [118, 54]);
    d.wire(&[[118, 54], [118, 61]]);
    d.wire(&[[115, 61], [130, 61]]);
    d.pot("Level", 100e3, Taper::Log, 0.8, [130, 61], [130, 69], RIGHT);
    d.ground([130, 69]);
    d.wire(&[[132, 65], [136, 65]]);
    d.output("Out", 0.8, [136, 65]);
    d.done()
}

fn cowbell() -> Circuit {
    let mut d = Draw::new(
        "Two square-wave oscillators a rough fifth apart that never stop, each switching a \
         transistor. Only when a trigger charges the capacitor above them is there anything \
         to switch.",
    );
    for (k, (y, ohms)) in [(20, 39e3), (52, 27e3)].into_iter().enumerate() {
        // Astable: the capacitor chases the output between two thresholds.
        let n = 2 + 5 * k;
        d.part(&format!("U{}", k + 1), PartKind::OpAmp { rail: 6.0 }, [40, y + 7]);
        d.wire(&[[37, y + 6], [34, y + 6], [34, y]]);
        d.c(&format!("C{}", k + 2), 15e-9, [30, y + 6], [30, y + 14]);
        d.wire(&[[34, y + 6], [30, y + 6]]);
        d.ground([30, y + 14]);
        d.r(&format!("R{n}"), ohms, [34, y], [42, y]);
        d.falling_with("Tune", ohms, Taper::Linear, 0.5, [42, y], [54, y], UP);
        d.wire(&[[54, y], [54, y + 7]]);
        d.wire(&[[43, y + 7], [58, y + 7]]);
        d.wire(&[[37, y + 8], [36, y + 8], [36, y + 14], [44, y + 14]]);
        d.r(&format!("R{}", n + 1), 100e3, [44, y + 14], [54, y + 14]);
        d.wire(&[[54, y + 14], [54, y + 7]]);
        d.r(&format!("R{}", n + 2), 100e3, [42, y + 14], [42, y + 21]);
        d.ground([42, y + 21]);
    }
    cowbell_switches(&mut d);
    d.done()
}

/// The same without its oscillators, which take a lot of computing for what
/// any clock can supply.
fn cowbell_gate() -> Circuit {
    let mut d = Draw::new(
        "The switching half of a cowbell. Feed it two square waves a rough fifth apart, 545 and \
         815 hertz for instance; each switches a transistor. Only when a trigger charges the \
         capacitor above them is there anything to switch.",
    );
    cowbell_switches(&mut d);
    for (name, y) in [("Low", 20), ("High", 52)] {
        d.input(name, 6.0, 1e3, [50, y + 7]);
        d.wire(&[[50, y + 7], [58, y + 7]]);
    }
    d.done()
}

/// Trigger, two transistors that chop what its capacitor holds, and the
/// filter behind them. The square waves arrive at [58, 27] and [58, 59].
fn cowbell_switches(d: &mut Draw) {
    let npn = PartKind::Npn(BjtKind::Silicon);
    d.input("Trigger", 9.0, 50.0, [4, 0]);
    d.wire(&[[4, 0], [8, 0]]);
    d.diode("D1", DiodeKind::Silicon, [8, 0], [14, 0]);
    d.wire(&[[14, 0], [82, 0]]);
    d.c("C1", 4.7e-6, [16, 0], [16, 16]);
    d.ground([16, 16]);
    d.r("R1", 4.7e3, [24, 0], [24, 7]);
    let decay = PartKind::Rheostat { ohms: 470e3, taper: Taper::Log, set: 0.4 };
    d.between("Decay", decay, [24, 7], [24, 16]);
    d.ground([24, 16]);
    for (k, y) in [20, 52].into_iter().enumerate() {
        let n = 2 + 5 * k;
        d.r(&format!("R{}", n + 3), 47e3, [58, y + 7], [66, y + 7]);
        d.wire(&[[66, y + 7], [72, y + 7]]);
        d.part(&format!("Q{}", k + 1), npn.clone(), [74, y + 7]);
        d.wire(&[[75, y + 9], [75, y + 11]]);
        d.ground([75, y + 11]);
        d.wire(&[[75, y + 5], [75, y + 2], [82, y + 2]]);
        d.r(&format!("R{}", n + 4), 47e3, [82, y - 8], [82, y + 2]);
        d.wire(&[[82, y - 8], [82, y - 12]]);
        d.wire(&[[82, y + 2], [90, y + 2]]);
        d.c(&format!("C{}", k + 4), 10e-9, [90, y + 2], [98, y + 2]);
        d.r(&format!("R{}", 12 + k), 47e3, [98, y + 2], [106, y + 2]);
    }
    d.wire(&[[82, 0], [82, 8]]);
    d.wire(&[[82, 4], [88, 4], [88, 40], [82, 40]]);
    // Band-pass at 2.5 kHz.
    d.wire(&[[106, 22], [108, 22], [108, 54], [106, 54]]);
    d.wire(&[[108, 38], [114, 38]]);
    d.r("R14", 4.7e3, [112, 38], [112, 46]);
    d.ground([112, 46]);
    d.c("C6", 3.3e-9, [114, 38], [122, 38]);
    d.wire(&[[122, 38], [127, 38]]);
    d.part("U3", OPAMP, [130, 39]);
    d.wire(&[[127, 40], [126, 40], [126, 42]]);
    d.ground([126, 42]);
    d.wire(&[[124, 38], [124, 33]]);
    d.r("R15", 100e3, [124, 33], [137, 33]);
    d.wire(&[[112, 38], [112, 28]]);
    d.c("C7", 3.3e-9, [112, 28], [137, 28]);
    d.wire(&[[137, 28], [137, 39]]);
    d.wire(&[[133, 39], [148, 39]]);
    d.pot("Level", 100e3, Taper::Log, 0.8, [148, 39], [148, 47], RIGHT);
    d.ground([148, 47]);
    d.wire(&[[150, 43], [154, 43]]);
    d.output("Out", 0.7, [154, 43]);
}
