//! Resistors, capacitors and coils only.

use super::Entry;
use super::draw::{DOWN, Draw, RIGHT, UP};
use crate::model::{Circuit, PartKind, Taper};

pub const LIST: &[Entry] = &[
    ("rc-lowpass", "RC Low-Pass", rc_lowpass),
    ("rc-highpass", "RC High-Pass", rc_highpass),
    ("tone-stack", "Passive Tone Stack", tone_stack),
    ("lc-resonator", "LC Resonator", lc_resonator),
];

/// 48 Hz to 10 kHz, one pole.
fn rc_lowpass() -> Circuit {
    let mut d = Draw::new(
        "One resistor, one capacitor: the simplest filter there is. 6 dB per octave above \
         the cutoff.",
    );
    d.input("In", 1.0, 100.0, [4, 0]);
    d.pot("Cutoff", 100e3, Taper::ReverseLog, 0.6, [14, 0], [6, 0], DOWN);
    d.wire(&[[4, 0], [6, 0]]);
    d.wire(&[[10, 2], [10, 4], [15, 4], [15, 0]]);
    d.wire(&[[14, 0], [16, 0]]);
    d.r("R1", 390.0, [16, 0], [22, 0]);
    d.c("C1", 33e-9, [24, 0], [24, 8]);
    d.ground([24, 8]);
    d.wire(&[[22, 0], [30, 0]]);
    d.output("Out", 1.0, [30, 0]);
    d.done()
}

/// 48 Hz to 10 kHz, one pole.
fn rc_highpass() -> Circuit {
    let mut d = Draw::new(
        "The low-pass turned around: the capacitor lets highs through, the pot drains the \
         lows to ground.",
    );
    d.input("In", 1.0, 100.0, [4, 0]);
    d.c("C1", 33e-9, [4, 0], [12, 0]);
    d.r("R1", 390.0, [16, 0], [16, 6]);
    d.pot("Cutoff", 100e3, Taper::ReverseLog, 0.35, [16, 8], [16, 14], RIGHT);
    d.wire(&[[16, 6], [16, 8]]);
    d.wire(&[[18, 11], [20, 11], [20, 7], [16, 7]]);
    d.ground([16, 14]);
    d.wire(&[[12, 0], [24, 0]]);
    d.output("Out", 1.0, [24, 0]);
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
    d.wire(&[[18, 10], [18, 12]]);
    d.pot("Bass", 1e6, Taper::Log, 0.5, [18, 18], [18, 12], RIGHT);
    d.wire(&[[20, 15], [22, 15], [22, 18], [18, 18]]);
    d.wire(&[[8, 10], [8, 20]]);
    d.c("C3", 22e-9, [8, 20], [18, 20]);
    d.wire(&[[18, 18], [18, 20]]);
    d.pot("Mid", 25e3, Taper::Linear, 0.5, [18, 20], [18, 28], RIGHT);
    d.wire(&[[20, 24], [22, 24], [22, 28], [18, 28]]);
    d.ground([18, 28]);
    d.wire(&[[20, 5], [28, 5]]);
    d.output("Out", 1.0, [28, 5]);
    d.done()
}

/// Series RLC, 1.6 kHz.
fn lc_resonator() -> Circuit {
    let mut d = Draw::new(
        "A coil and a capacitor swapping energy at 1.6 kHz. Turn Ring up to let it swing \
         freely, and Shape to slide from low-pass through peak to high-pass.",
    );
    d.input("In", 0.5, 50.0, [4, 0]);
    d.pot("Ring", 5e3, Taper::ReverseLog, 0.6, [12, 0], [4, 0], DOWN);
    d.wire(&[[8, 2], [8, 4], [13, 4], [13, 0]]);
    d.wire(&[[12, 0], [16, 0]]);
    d.between("L1", PartKind::Inductor(0.1), [16, 0], [24, 0]);
    d.c("C1", 100e-9, [26, 0], [26, 8]);
    d.ground([26, 8]);
    d.wire(&[[24, 0], [30, 0]]);
    d.pot("Shape", 1e6, Taper::Linear, 0.0, [38, 0], [30, 0], UP);
    d.output("Out", 1.0, [44, 0]);
    d.done()
}
