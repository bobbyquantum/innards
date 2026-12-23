//! Filters and equalisers.
//!
//! Everything recursive here is a zero-delay (TPT) structure whose cutoff can
//! be modulated every sample. The equalisers use magnitude-matched designs
//! instead, updated every eight samples with interpolated coefficients.

pub(crate) mod basic;
mod eq;
mod ladder;
pub(crate) mod parts;
#[cfg(test)]
mod tests;

pub use eq::{EQ_CURVE_POINTS, eq_curve_hz};

use crate::kernel::{KernelDef, port};

pub const DEFS: &[KernelDef] = &[
    KernelDef {
        kind: "svf",
        title: "State variable filter",
        group: "filter",
        doc: "Clean, fast 12 dB/oct filter with low, band, high and notch at once. Resonance 1 is the edge of self-oscillation, above it the filter sings on its own. Cutoff takes audio-rate FM.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "signal"),
            port("cutoff", 1000.0, 20.0, 20_000.0, "Hz"),
            port("resonance", 0.2, 0.0, 1.0, "0 none, 1 rings forever, up to 1.2 self-oscillates"),
            port("drive", 0.0, 0.0, 1.0, "saturation in front of the filter, level compensated"),
        ],
        outputs: &["low", "band", "high", "notch"],
        telemetry: "",
        make: |c, _| Box::new(basic::Svf::new(c.sample_rate)),
    },
    KernelDef {
        kind: "ladder",
        title: "Transistor ladder",
        group: "filter",
        doc: "Warm four-pole ladder that saturates in every stage and self-oscillates in tune from about 0.9 resonance. Oversampled.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "signal"),
            port("cutoff", 1000.0, 20.0, 20_000.0, "Hz"),
            port("resonance", 0.3, 0.0, 1.0, "self-oscillates above about 0.9"),
            port("drive", 0.0, 0.0, 1.0, "0..24 dB into the ladder, level compensated"),
            port("bass", 0.5, 0.0, 1.0, "how much of the bass lost to resonance is given back"),
        ],
        outputs: &["lp4", "lp2", "bp", "hp"],
        telemetry: "",
        make: |c, _| Box::new(ladder::Ladder::new(c.sample_rate)),
    },
    KernelDef {
        kind: "acid",
        title: "Acid filter",
        group: "filter",
        doc: "Diode ladder low-pass: soft slope, rubbery squelching resonance. Made for short decaying cutoff envelopes on a saw or square. Oversampled.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "signal"),
            port("cutoff", 600.0, 20.0, 12_000.0, "Hz"),
            port("resonance", 0.7, 0.0, 1.0, "squelch; whistles by itself at the very top"),
            port("drive", 0.3, 0.0, 1.0, "0..24 dB into the diodes, level compensated"),
            port("bass", 0.5, 0.0, 1.0, "how much of the bass lost to resonance is given back"),
        ],
        outputs: &["out"],
        telemetry: "",
        make: |c, _| Box::new(ladder::Acid::new(c.sample_rate)),
    },
    KernelDef {
        kind: "comb",
        title: "Comb filter",
        group: "filter",
        doc: "Tuned comb: positive feedback rings at the frequency like a string, negative an octave lower and hollow; feedforward alone cuts notches. `out` is level compensated, `tap` is the bare delayed signal.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "signal"),
            port("freq", 220.0, 20.0, 8000.0, "Hz of the first peak, tuned including the damping"),
            port("feedback", 0.8, -1.0, 1.0, "ring; 1 holds forever"),
            port("feedforward", 0.0, -1.0, 1.0, "amount of the delayed signal added to the output"),
            port("damp", 0.2, 0.0, 1.0, "how much faster the treble dies"),
        ],
        outputs: &["out", "tap"],
        telemetry: "",
        make: |c, _| Box::new(basic::Comb::new(c.sample_rate)),
    },
    KernelDef {
        kind: "formant",
        title: "Vowel filter",
        group: "filter",
        doc: "Five vocal-tract resonances that morph through a, e, i, o, u. Feed it something bright.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "signal"),
            port("vowel", 0.0, 0.0, 4.0, "0 a, 1 e, 2 i, 3 o, 4 u, everything between is a morph"),
            port("size", 1.0, 0.5, 2.0, "size of the singer: small is a child, large a giant"),
            port("focus", 0.5, 0.0, 1.0, "breathy and wide to narrow and ringing"),
        ],
        outputs: &["out"],
        telemetry: "",
        make: |c, _| Box::new(basic::Formant::new(c.sample_rate)),
    },
    KernelDef {
        kind: "eq8",
        title: "Equaliser",
        group: "filter",
        doc: "Eight-band stereo EQ: low cut, low shelf, four bells, high shelf, high cut. Curves follow the analog shape all the way to the top. Mode sets the slope of the cuts: 0 = 12, 1 = 24, 2 = 48 dB/oct.",
        inputs: &[
            port("left", 0.0, -1.0, 1.0, "signal"),
            port("right", 0.0, -1.0, 1.0, "signal"),
            port("low cut", 10.0, 10.0, 1000.0, "Hz; off at 10"),
            port("low freq", 100.0, 20.0, 1000.0, "low shelf Hz"),
            port("low gain", 0.0, -18.0, 18.0, "low shelf dB"),
            port("freq 1", 200.0, 20.0, 20_000.0, "bell 1 Hz"),
            port("gain 1", 0.0, -18.0, 18.0, "bell 1 dB"),
            port("q 1", 0.7, 0.1, 18.0, "bell 1 sharpness"),
            port("freq 2", 600.0, 20.0, 20_000.0, "bell 2 Hz"),
            port("gain 2", 0.0, -18.0, 18.0, "bell 2 dB"),
            port("q 2", 0.7, 0.1, 18.0, "bell 2 sharpness"),
            port("freq 3", 2000.0, 20.0, 20_000.0, "bell 3 Hz"),
            port("gain 3", 0.0, -18.0, 18.0, "bell 3 dB"),
            port("q 3", 0.7, 0.1, 18.0, "bell 3 sharpness"),
            port("freq 4", 5000.0, 20.0, 20_000.0, "bell 4 Hz"),
            port("gain 4", 0.0, -18.0, 18.0, "bell 4 dB"),
            port("q 4", 0.7, 0.1, 18.0, "bell 4 sharpness"),
            port("high freq", 8000.0, 1000.0, 20_000.0, "high shelf Hz"),
            port("high gain", 0.0, -18.0, 18.0, "high shelf dB"),
            port("high cut", 22_000.0, 500.0, 22_000.0, "Hz; off at 22000"),
            port("output", 0.0, -18.0, 18.0, "dB"),
        ],
        outputs: &["left", "right"],
        telemetry: "48 values: the response in dB at `filter::eq_curve_hz(i)`, 20 Hz to 20 kHz log-spaced",
        make: |c, cfg| Box::new(eq::Eq8::new(c.sample_rate, cfg.mode)),
    },
    KernelDef {
        kind: "eqband",
        title: "EQ band",
        group: "filter",
        doc: "One mono EQ band for building your own. Mode: 0 bell, 1 low shelf, 2 high shelf, 3 low cut, 4 high cut.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "signal"),
            port("freq", 1000.0, 20.0, 20_000.0, "Hz"),
            port("gain", 0.0, -24.0, 24.0, "dB; ignored by the cuts"),
            port("q", 0.707, 0.1, 18.0, "sharpness"),
        ],
        outputs: &["out"],
        telemetry: "",
        make: |c, cfg| Box::new(eq::EqBand::new(c.sample_rate, cfg.mode)),
    },
    KernelDef {
        kind: "tilt",
        title: "Tilt EQ",
        group: "filter",
        doc: "One knob from dark to bright: turns the whole spectrum around a pivot that keeps its level.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "signal"),
            port("tilt", 0.0, -12.0, 12.0, "dB at the top; the bottom gets the opposite"),
            port("pivot", 700.0, 100.0, 5000.0, "Hz that stays put"),
        ],
        outputs: &["out"],
        telemetry: "",
        make: |c, _| Box::new(basic::Tilt::new(c.sample_rate)),
    },
    KernelDef {
        kind: "crossover",
        title: "Three-band split",
        group: "filter",
        doc: "Splits stereo into low, mid and high (24 dB/oct Linkwitz-Riley). Add the bands back together and the level is exactly flat.",
        inputs: &[
            port("left", 0.0, -1.0, 1.0, "signal"),
            port("right", 0.0, -1.0, 1.0, "signal"),
            port("low split", 200.0, 20.0, 2000.0, "Hz between low and mid"),
            port("high split", 2500.0, 200.0, 18_000.0, "Hz between mid and high"),
        ],
        outputs: &["low l", "low r", "mid l", "mid r", "high l", "high r"],
        telemetry: "",
        make: |c, _| Box::new(eq::Crossover::new(c.sample_rate)),
    },
    KernelDef {
        kind: "dcblock",
        title: "DC blocker",
        group: "filter",
        doc: "Removes any constant offset and leaves the rest alone. Put it after asymmetric distortion or inside feedback loops.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "signal"),
            port("freq", 8.0, 1.0, 100.0, "Hz, −3 dB point"),
        ],
        outputs: &["out"],
        telemetry: "",
        make: |c, _| Box::new(basic::DcBlock::new(c.sample_rate)),
    },
    KernelDef {
        kind: "allpass",
        title: "Allpass",
        group: "filter",
        doc: "Turns phase without touching level. Mix its output with the input and sweep the frequency: a phaser. Mode is the number of stages in series (0 = one, up to 12); two stages make one notch.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "signal"),
            port("freq", 800.0, 20.0, 20_000.0, "Hz where each stage has turned 90°"),
        ],
        outputs: &["out"],
        telemetry: "",
        make: |c, cfg| Box::new(basic::Allpass::new(c.sample_rate, cfg.mode)),
    },
];
