//! Pitch tracking, correction, shifting, harmonies.

pub mod mimic;
pub mod notes;
mod psola;
pub mod scale;
mod offline;
mod shift;
#[doc(hidden)]
pub mod sing;
mod tracker;
mod tune;
pub(crate) mod util;

use crate::kernel::{KernelDef, port};
pub use offline::{PitchPoint, stretch, track_pitch};
pub use scale::SCALES;
use scale::SCALE_MAX;

const SCALE_DOC: &str = "0 chromatic, 1 major, 2 minor, 3 harmonic minor, 4 melodic minor, 5 dorian, 6 phrygian, 7 lydian, 8 mixolydian, 9 major pentatonic, 10 minor pentatonic, 11 blues, 12 whole tone";

pub const DEFS: &[KernelDef] = &[
    mimic::DEF,
    KernelDef {
        kind: "autotune",
        title: "Autotune",
        group: "pitch",
        doc: "Real-time vocal tuning: pulls singing onto a scale, or onto the note you play, and keeps the vowels natural. Speed 0 is the hard robotic effect. For a mono voice wire it to both inputs. Config: mode 0 for any voice (23 ms delay), mode 1 for voices above C3 (12.5 ms); text = custom scale such as \"C Eb F G Bb\".",
        inputs: &[
            port("left", 0.0, -1.0, 1.0, "voice, left (one singer: both sides are tuned together)"),
            port("right", 0.0, -1.0, 1.0, "voice, right"),
            port("key", 0.0, 0.0, 11.0, "root of the scale, 0 = C … 11 = B"),
            port("scale", 0.0, 0.0, SCALE_MAX, SCALE_DOC),
            port("note", 0.0, 0.0, 127.0, "sing this MIDI note instead of the scale; 0 = use the scale"),
            port("speed", 15.0, 0.0, 400.0, "time to reach the note in ms: 0 robot, 20 pop, 100+ natural"),
            port("humanize", 0.15, 0.0, 1.0, "lets vibrato and drift through on held notes"),
            port("amount", 1.0, 0.0, 1.0, "how much of the error is corrected"),
            port("transpose", 0.0, -24.0, 24.0, "semitones added after tuning"),
            port("formant", 0.0, -12.0, 12.0, "vocal tract size in semitones: down = bigger, up = smaller"),
            port("sensitivity", 0.5, 0.0, 1.0, "how readily breathy or noisy sound counts as sung"),
            port("mix", 1.0, 0.0, 1.0, "0 = untouched voice (same delay), 1 = tuned"),
        ],
        outputs: &["left", "right", "pitch", "voiced", "correction"],
        telemetry: "detected note, target note, corrected note, confidence 0..1, voiced 0/1",
        make: |c, cfg| Box::new(tune::Autotune::new(c, cfg)),
    },
    KernelDef {
        kind: "harmony",
        title: "Harmony voices",
        group: "pitch",
        doc: "Three backing singers that follow the lead at intervals counted in scale steps (2 = a third up, 4 = a fifth up, −3 = a fourth down). Config: mode 1 halves the delay for voices above C3; text = custom scale.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "lead voice"),
            port("key", 0.0, 0.0, 11.0, "root of the scale, 0 = C … 11 = B"),
            port("scale", 1.0, 0.0, SCALE_MAX, SCALE_DOC),
            port("steps 1", 2.0, -14.0, 14.0, "voice 1: scale steps from the lead"),
            port("steps 2", 4.0, -14.0, 14.0, "voice 2: scale steps from the lead"),
            port("steps 3", -3.0, -14.0, 14.0, "voice 3: scale steps from the lead"),
            port("level 1", 0.5, 0.0, 1.0, "voice 1 level"),
            port("level 2", 0.5, 0.0, 1.0, "voice 2 level"),
            port("level 3", 0.4, 0.0, 1.0, "voice 3 level"),
            port("tight", 0.5, 0.0, 1.0, "0 = copy the lead's tuning, 1 = exactly on the scale"),
            port("humanize", 0.4, 0.0, 1.0, "drifting tuning and late entries, so it sounds like people"),
            port("spread", 0.7, 0.0, 1.0, "stereo width of the voices"),
            port("formant", 0.0, -12.0, 12.0, "vocal tract size of the voices in semitones"),
            port("dry", 1.0, 0.0, 1.0, "level of the lead in the output"),
        ],
        outputs: &["left", "right", "note 1", "note 2", "note 3"],
        telemetry: "lead note, voiced 0/1, note of voice 1, 2, 3",
        make: |c, cfg| Box::new(tune::Harmony::new(c, cfg)),
    },
    KernelDef {
        kind: "pitch.track",
        title: "Pitch tracker",
        group: "pitch",
        doc: "Listens to one voice or instrument and says which note it is, so audio can play a synth. The answer lags the sound by about 20 ms. Config mode: 0 voice (65–1200 Hz), 1 high and fast (from 128 Hz, 10 ms), 2 bass (from 30 Hz, 40 ms).",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "one voice at a time"),
            port("sensitivity", 0.5, 0.0, 1.0, "how readily noisy sound counts as pitched"),
        ],
        outputs: &["note", "hz", "voiced", "confidence", "level"],
        telemetry: "note, confidence 0..1, voiced 0/1",
        make: |c, cfg| Box::new(tune::Track::new(c, cfg)),
    },
    KernelDef {
        kind: "pitch.shift",
        title: "Pitch shifter",
        group: "pitch",
        doc: "Transposes anything, chords included, by up to two octaves. Attacks stay sharp and the stereo image stays put. Config mode: 0 balanced (43 ms delay), 1 tight, for drums and playing live (21 ms), 2 smooth, for pads and bass (85 ms).",
        inputs: &[
            port("left", 0.0, -1.0, 1.0, "signal, left"),
            port("right", 0.0, -1.0, 1.0, "signal, right"),
            port("shift", 12.0, -24.0, 24.0, "semitones"),
            port("keep formants", 0.0, 0.0, 1.0, "0 = everything moves (chipmunk), 1 = the body of the sound stays"),
            port("formant", 0.0, -12.0, 12.0, "moves the body of the sound by itself, semitones"),
            port("mix", 1.0, 0.0, 1.0, "0 = dry (same delay), 1 = shifted"),
        ],
        outputs: &["left", "right"],
        telemetry: "",
        make: |c, cfg| Box::new(shift::PitchShift::new(c, cfg)),
    },
    KernelDef {
        kind: "octaver",
        title: "Octaver",
        group: "pitch",
        doc: "Adds octaves below and above, for chords as well as single notes, with no delay. Each octave also has its own output.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "signal"),
            port("dry", 1.0, 0.0, 1.0, "level of the input"),
            port("sub 1", 0.7, 0.0, 1.0, "one octave down"),
            port("sub 2", 0.0, 0.0, 1.0, "two octaves down"),
            port("up", 0.0, 0.0, 1.0, "one octave up"),
            port("tone", 2000.0, 200.0, 8000.0, "low-pass on the sub octaves, Hz"),
        ],
        outputs: &["mix", "sub 1", "sub 2", "up"],
        telemetry: "",
        make: |c, _| Box::new(shift::Octaver::new(c)),
    },
    KernelDef {
        kind: "freqshift",
        title: "Frequency shifter",
        group: "pitch",
        doc: "Adds a number of hertz to every partial (single-sideband), which turns harmony into metal; a few hertz give endless phasing. Feed the output back through a delay for barber-pole spirals.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "signal"),
            port("shift", 100.0, -2000.0, 2000.0, "Hz, negative = down"),
        ],
        outputs: &["up", "down"],
        telemetry: "",
        make: |c, _| Box::new(shift::FreqShift::new(c)),
    },
];

#[cfg(test)]
mod tests;
