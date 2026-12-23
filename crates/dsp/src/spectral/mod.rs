//! Vocoder and FFT-domain effects.

mod effects;
pub(crate) mod fast;
mod shifter;
mod stft;
mod tools;
mod vocoder;

use crate::kernel::{KernelDef, port};
pub(crate) use shifter::{Formants, Shifter};
pub(crate) use stft::{Shape, Stft, size_for};
pub(crate) use tools::{Onsets, Peaks};

pub const DEFS: &[KernelDef] = &[
    KernelDef {
        kind: "vocoder",
        title: "Vocoder",
        group: "spectral",
        doc: "Makes the carrier speak with the voice. Bright synths (saws, strings, noise) talk best. Config mode = number of bands, 16 (vintage) to 40 (clear); 0 = 28.",
        inputs: &[
            port("voice", 0.0, -1.0, 1.0, "the words"),
            port("carrier l", 0.0, -1.0, 1.0, "the sound that will speak, left"),
            port("carrier r", 0.0, -1.0, 1.0, "the sound that will speak, right"),
            port("formant", 0.0, -12.0, 12.0, "semitones: down = giant, up = child"),
            port("attack", 2.0, 0.5, 100.0, "ms; how fast bands open"),
            port("release", 30.0, 5.0, 1000.0, "ms; long smears the words into the chord"),
            port("tilt", 1.5, -6.0, 6.0, "dB per octave, up = brighter"),
            port("flatten", 0.5, 0.0, 1.0, "evens out the carrier's spectrum so every band can speak"),
            port("noise", 0.6, 0.0, 1.0, "noise in place of the carrier for s, t, f"),
            port("sibilance", 0.3, 0.0, 1.0, "the voice's own hiss mixed through"),
            port("hold", 0.0, 0.0, 1.0, "above ½: keep the current vowel"),
        ],
        outputs: &["left", "right"],
        telemetry: "level of each band, low to high, linear (0..~0.5)",
        make: |c, cfg| Box::new(vocoder::Vocoder::new(c, cfg)),
    },
    KernelDef {
        kind: "spectral.freeze",
        title: "Spectral freeze",
        group: "spectral",
        doc: "A sustain pedal for any sound: while freeze is up, the last moment is held as an endless tone.",
        inputs: &[
            port("left", 0.0, -1.0, 1.0, "signal, left"),
            port("right", 0.0, -1.0, 1.0, "signal, right"),
            port("freeze", 0.0, 0.0, 1.0, "above ½: hold"),
            port("drift", 0.3, 0.0, 1.0, "slow movement in the held sound; 0 = a perfect loop"),
            port("level", 1.0, 0.0, 1.0, "level of the held sound"),
            port("dry", 1.0, 0.0, 1.0, "level of the live sound (not delayed)"),
        ],
        outputs: &["left", "right"],
        telemetry: "",
        make: |c, _| Box::new(effects::Freeze::new(c)),
    },
    KernelDef {
        kind: "spectral.blur",
        title: "Spectral blur",
        group: "spectral",
        doc: "Smears every partial in time and frequency: from a soft halo to an infinite cloud, without the echoes of a reverb.",
        inputs: &[
            port("left", 0.0, -1.0, 1.0, "signal, left"),
            port("right", 0.0, -1.0, 1.0, "signal, right"),
            port("time", 0.5, 0.0, 8.0, "seconds a partial takes to come and go"),
            port("spread", 0.0, 0.0, 2000.0, "Hz a partial bleeds to either side; melts tones into noise"),
            port("mix", 0.5, 0.0, 1.0, "0 = dry (same delay), 1 = blurred"),
        ],
        outputs: &["left", "right"],
        telemetry: "",
        make: |c, _| Box::new(effects::Blur::new(c)),
    },
    KernelDef {
        kind: "spectral.gate",
        title: "Denoiser",
        group: "spectral",
        doc: "A gate on every partial. Hold learn up while only the noise is playing and it is taken out from under the music; without learning it removes everything quieter than the threshold.",
        inputs: &[
            port("left", 0.0, -1.0, 1.0, "signal, left"),
            port("right", 0.0, -1.0, 1.0, "signal, right"),
            port("learn", 0.0, 0.0, 1.0, "above ½: listen to the noise"),
            port("threshold", 10.0, -20.0, 60.0, "dB above the learnt noise (before learning: above −60 dBFS)"),
            port("reduction", 24.0, 0.0, 80.0, "dB taken off closed partials"),
            port("release", 80.0, 5.0, 1000.0, "ms a partial takes to close"),
        ],
        outputs: &["left", "right"],
        telemetry: "gain of 32 bands from ~50 Hz up, log-spaced, 0..1",
        make: |c, _| Box::new(effects::Gate::new(c)),
    },
    KernelDef {
        kind: "spectral.shift",
        title: "Partial shifter",
        group: "spectral",
        doc: "Moves partials by hertz, stretches them apart or together, and tilts the balance. Small stretches turn strings into bells and pianos into gongs.",
        inputs: &[
            port("left", 0.0, -1.0, 1.0, "signal, left"),
            port("right", 0.0, -1.0, 1.0, "signal, right"),
            port("shift", 0.0, -2000.0, 2000.0, "Hz added to every partial"),
            port("stretch", 0.1, -0.5, 0.5, "spreads partials away from 110 Hz; 0 = natural"),
            port("tilt", 0.0, -12.0, 12.0, "dB per octave around 1 kHz"),
            port("mix", 1.0, 0.0, 1.0, "0 = dry (same delay), 1 = effect"),
        ],
        outputs: &["left", "right"],
        telemetry: "",
        make: |c, _| Box::new(effects::Partials::new(c)),
    },
    KernelDef {
        kind: "morph",
        title: "Morph",
        group: "spectral",
        doc: "Blends sound A into sound B by partial, not by volume. Partials and body move separately: partials 0 with body 1 is A singing through B's mouth.",
        inputs: &[
            port("a left", 0.0, -1.0, 1.0, "sound A, left"),
            port("a right", 0.0, -1.0, 1.0, "sound A, right"),
            port("b left", 0.0, -1.0, 1.0, "sound B, left"),
            port("b right", 0.0, -1.0, 1.0, "sound B, right"),
            port("partials", 0.0, 0.0, 1.0, "pitch and texture: 0 = A, 1 = B"),
            port("body", 1.0, 0.0, 1.0, "vowel, resonance and brightness: 0 = A, 1 = B"),
        ],
        outputs: &["left", "right"],
        telemetry: "",
        make: |c, _| Box::new(effects::Morph::new(c)),
    },
    KernelDef {
        kind: "robot",
        title: "Robot voice",
        group: "spectral",
        doc: "Rebuilds a voice on a steady buzz at the note you give it, or on breath alone. Consonants stay clear.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "voice"),
            port("note", 45.0, 24.0, 84.0, "MIDI note of the buzz"),
            port("whisper", 0.0, 0.0, 1.0, "0 = buzz, 1 = whisper"),
            port("formant", 0.0, -12.0, 12.0, "size of the robot in semitones: down = bigger"),
        ],
        outputs: &["out"],
        telemetry: "",
        make: |c, _| Box::new(effects::Robot::new(c)),
    },
];

#[cfg(test)]
mod tests;
