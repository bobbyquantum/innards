//! Resistors, capacitors and coils only.

use super::Entry;
use super::draw::{DOWN, Draw, RIGHT};
use crate::model::{Circuit, PartKind, Taper};

pub const LIST: &[Entry] = &[
    ("rc-lowpass", "RC Low-Pass", rc_lowpass),
    ("rc-highpass", "RC High-Pass", rc_highpass),
    ("tone-stack", "Passive Tone Stack", tone_stack),
    ("lc-resonator", "LC Resonator", lc_resonator),
];

/// 40 Hz to 10 kHz, one pole.
fn rc_lowpass() -> Circuit {
    let mut d = Draw::new(
        "One resistor, one capacitor: the simplest filter there is. It loses 6 dB per octave \
         above the cutoff.",
    );
    d.input("In", 1.0, 50.0, [4, 0]);
    d.wire(&[[4, 0], [6, 0]]);
    d.falling("Cutoff", 100e3, 0.6, [6, 0], [14, 0], DOWN);
    d.r("R1", 330.0, [14, 0], [22, 0]);
    d.c("C1", 39e-9, [24, 0], [24, 8]);
    d.ground([24, 8]);
    d.wire(&[[22, 0], [30, 0]]);
    d.output("Out", 1.0, [30, 0]);
    d.done()
}

/// 40 Hz to 10 kHz, one pole.
fn rc_highpass() -> Circuit {
    let mut d = Draw::new(
        "The low-pass turned around: the capacitor lets highs through, the resistors drain \
         the lows to ground.",
    );
    d.input("In", 1.0, 50.0, [4, 0]);
    d.c("C1", 39e-9, [4, 0], [14, 0]);
    d.r("R1", 330.0, [18, 0], [18, 6]);
    d.falling("Cutoff", 100e3, 0.35, [18, 6], [18, 14], RIGHT);
    d.ground([18, 14]);
    d.wire(&[[14, 0], [26, 0]]);
    d.output("Out", 1.0, [26, 0]);
    d.done()
}

/// The classic three-knob network between two valve stages.
fn tone_stack() -> Circuit {
    let mut d = Draw::new(
        "The three-knob network found in countless guitar amplifiers. The controls interact, \
         and with everything at noon it scoops the mids.",
    );
    d.input("In", 4.0, 1e3, [4, 0]);
    d.wire(&[[4, 0], [8, 0]]);
    d.c("C1", 270e-12, [8, 0], [18, 0]);
    d.r("R1", 56e3, [8, 0], [8, 10]);
    d.pot("Treble", 250e3, Taper::Linear, 0.5, [18, 0], [18, 10], RIGHT);
    d.c("C2", 22e-9, [8, 10], [18, 10]);
    d.pot("Bass", 1e6, Taper::Log, 0.5, [18, 10], [18, 20], RIGHT);
    // Wiper to the top: turning up puts resistance in.
    d.wire(&[[20, 15], [22, 15], [22, 11], [18, 11]]);
    d.wire(&[[8, 10], [8, 20]]);
    d.c("C3", 22e-9, [8, 20], [18, 20]);
    d.pot("Mid", 25e3, Taper::Linear, 0.5, [18, 20], [18, 30], RIGHT);
    d.wire(&[[20, 25], [22, 25], [22, 21], [18, 21]]);
    d.ground([18, 30]);
    d.wire(&[[20, 5], [28, 5]]);
    d.output("Out", 0.5, [28, 5]);
    d.done()
}

/// Series coil into a capacitor to ground; a second capacitor can be faded
/// in to tune the pair down.
fn lc_resonator() -> Circuit {
    let mut d = Draw::new(
        "A coil and a capacitor passing energy back and forth. Ring takes the brakes off; \
         Tune fades out a second, larger capacitor, sliding the peak from 1 kHz up to 5 kHz.",
    );
    d.input("In", 0.5, 50.0, [4, 0]);
    d.wire(&[[4, 0], [6, 0]]);
    d.falling("Ring", 4.7e3, 0.5, [6, 0], [14, 0], DOWN);
    d.between("L1", PartKind::Inductor(0.1), [16, 0], [24, 0]);
    d.wire(&[[14, 0], [16, 0]]);
    d.c("C1", 10e-9, [26, 0], [26, 8]);
    d.ground([26, 8]);
    d.c("C2", 220e-9, [34, 0], [34, 6]);
    let tune = PartKind::Rheostat { ohms: 100e3, taper: Taper::Log, set: 1.0 };
    d.between("Tune", tune, [34, 6], [34, 14]);
    d.ground([34, 14]);
    d.wire(&[[24, 0], [42, 0]]);
    d.output("Out", 1.0, [42, 0]);
    d.done()
}
