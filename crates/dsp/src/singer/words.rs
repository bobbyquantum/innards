//! The `words` kernel: a singer without a throat. It reads notes and
//! syllables like `singer` and puts out what cords, tongue and lips should
//! do, as signals that can be wired, bent and replaced on the way. The names
//! and scales are those of [`super::mouth`].

use crate::kernel::{BLOCK, Config, Kernel, KernelDef, MakeCtx, port};

use super::kernel::{Ctl, DEF as SINGER, FULL, MOST, Ramp, Singer, inp, sane};
use super::mouth;

/// The singer's inputs that matter before the throat, in this order.
const TAKES: [usize; 19] = [
    inp::NOTE,
    inp::GATE,
    inp::TRIG,
    inp::VEL,
    inp::SYLLABLE,
    inp::VIB,
    inp::VIB_RATE,
    inp::VIB_DELAY,
    inp::TENSION,
    inp::GENDER,
    inp::SPEED,
    inp::DRIFT,
    inp::SCOOP,
    inp::MOUTH,
    inp::PHRASING,
    inp::ATTACK,
    inp::REGISTER,
    inp::BREATHS,
    inp::OTHER,
];

/// Signals before the audio one.
const SIGNALS: usize = 9;
/// And the one after it.
const CREAK: usize = SIGNALS + 1;

pub const DEF: KernelDef = KernelDef {
    kind: "words",
    title: "Words",
    group: "voice",
    doc: "Reads the words on the notes and moves a mouth: signals for `cords` and `throat`, to be bent on the way. \
          Knows the same `syllable` numbers as `singer`; 0 means no lyric, then `mouth` picks the vowel. Mode 1 looks 0.24 s ahead \
          (compensated latency) so that vowels land on the beat; mode 0 answers at once.",
    inputs: &[
        port("note", 60.0, 36.0, 84.0, "MIDI note, may glide"),
        port("gate", 0.0, 0.0, 1.0, "sing while high; the last consonants follow its end"),
        port("trig", 0.0, 0.0, 1.0, "starts a syllable; while the gate is high, legato"),
        port("velocity", 0.8, 0.0, 1.0, "loudness, and with it effort"),
        port("syllable", 0.0, 0.0, super::lines::LARGEST as f32, "number of the syllable in the lyric table"),
        port("vibrato", 0.3, 0.0, 2.0, "vibrato depth in semitones"),
        port("vibrato rate", 5.6, 0.1, 9.0, "Hz"),
        port("vibrato delay", 0.35, 0.0, 2.0, "seconds of straight tone before vibrato grows"),
        port("tension", 0.45, 0.0, 1.0, "effort: moves `press`"),
        port("gender", 0.0, -1.0, 1.0, "size of the throat that will follow: −1 bass, −0.5 man, 0.5 woman, 1 child"),
        port("consonants", 1.0, 0.5, 2.0, "speed of consonants"),
        port("drift", 0.35, 0.0, 1.0, "human imprecision; 0 is a machine"),
        port("scoop", 0.35, 0.0, 1.0, "slides into notes, overshoot on jumps"),
        port("mouth", 3.0, 0.0, 5.0, "vowel of notes without a lyric: 0 mm, 1 ooh, 2 oh, 3 ah, 4 eh, 5 ee"),
        port("phrasing", 0.0, 0.0, 1.0, "what a singer does unasked: lines that swell and sink, small words in passing, held notes that open up and let go"),
        port("attack", 0.0, 0.0, 1.0, "how firmly the cords set off words that begin with a vowel"),
        port("register", 0.0, 0.0, 1.0, "how much `press` gives way above the bridge of the voice"),
        port("breaths", 0.0, 0.0, 1.0, "breath drawn before a line, where there is time for it; mode 1 only"),
        port("other", 0.0, 0.0, 1.0, "somebody else of the same kind: other mouth, other habits"),
    ],
    outputs: &["note", "voice", "press", "breath", "jaw", "tongue", "lips", "nose", "shut", "consonants", "creak"],
    telemetry: "as `singer`; the formants are those of the words, before anything bends them",
    make: |c, cfg| Box::new(Words::new(c, cfg)),
};

struct Words {
    singer: Singer,
    signal: [Ramp; SIGNALS],
    hiss: [f32; MOST],
    creak: Ramp,
}

impl Words {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let mut w = Self {
            singer: Singer::new(c, cfg.mode == 1),
            signal: [Ramp::default(); SIGNALS],
            hiss: [0.0; MOST],
            creak: Ramp::default(),
        };
        w.settle();
        w
    }

    /// A mouth at rest, slightly open.
    fn settle(&mut self) {
        let rest = [60.0, 0.0, 0.5, 0.0, 0.5, 0.66, 0.64, 0.0, 0.0];
        self.signal = rest.map(Ramp::at);
    }

    fn control(&mut self, c: Ctl) {
        let n = self.singer.every as f32;
        if self.singer.control(c) {
            let w = self.singer.wish;
            self.creak.to(w.creak, n);
            let [jaw, tongue, lips] = mouth::position(w.formants, c[inp::GENDER]);
            let to = [self.singer.sung, w.voice, press(w.rd), w.breath, jaw, tongue, lips, w.nose, w.shut];
            // Out of silence the mouth is already where it has to be.
            let fresh = self.signal[1].now < 1e-4 && self.signal[3].now < 1e-4;
            for (i, (r, to)) in self.signal.iter_mut().zip(to).enumerate() {
                if fresh && i != 1 && i != 3 {
                    r.now = to;
                }
                r.to(to, n);
            }
            self.noise();
        } else {
            for r in &mut self.signal {
                r.to(r.now, n);
            }
            self.creak.to(0.0, n);
            self.signal[1].to(0.0, n);
            self.signal[3].to(0.0, n);
            self.hiss = [0.0; MOST];
        }
    }

    /// Hiss of the front of the mouth, already coloured.
    fn noise(&mut self) {
        let s = &mut self.singer;
        let mut raw = [0.0; MOST];
        for o in &mut raw[..s.inner] {
            let level = s.hiss.next();
            let n = if level > 1e-6 { s.rng.bipolar() * s.noise_gain * level } else { 0.0 };
            *o = s.tract.hiss(n);
        }
        s.rate.convert(&raw[..s.inner], &mut self.hiss[..s.every]);
    }
}

/// Pulse shape as `press`: the inverse of [`rd`].
pub fn press(rd: f32) -> f32 {
    (2.6 - rd) / 2.3
}

/// Pulse shape for `press`: 0 loose, 1 pressed.
pub fn rd(press: f32) -> f32 {
    2.6 - 2.3 * press
}

impl Kernel for Words {
    fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
        let n = outputs.first().map_or(0, |o| o.len());
        debug_assert!(n <= BLOCK);
        let edge = |k: usize, i: usize| inputs.get(k).map_or(0.0, |x| if x[i].is_finite() { x[i] } else { 0.0 });
        for i in 0..n {
            self.singer.listen(edge(1, i), edge(2, i));
            if self.singer.used >= self.singer.every {
                self.control(gather(inputs, i));
                self.singer.used = 0;
            }
            for (o, r) in outputs.iter_mut().zip(&mut self.signal) {
                o[i] = r.next();
            }
            if let Some(o) = outputs.get_mut(SIGNALS) {
                o[i] = self.hiss[self.singer.used];
            }
            let creak = self.creak.next();
            if let Some(o) = outputs.get_mut(CREAK) {
                o[i] = creak;
            }
            self.singer.used += 1;
        }
    }

    fn reset(&mut self) {
        self.singer.reset();
        self.settle();
        self.hiss = [0.0; MOST];
    }

    fn latency(&self) -> usize {
        self.singer.latency()
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        self.singer.telemetry(out)
    }
}

/// The singer's inputs, the ones we don't have at their defaults.
fn gather(inputs: &[&[f32]], at: usize) -> Ctl {
    let mut one: [[f32; 1]; inp::COUNT] = std::array::from_fn(|k| [SINGER.inputs[k].default]);
    for (k, x) in TAKES.iter().zip(inputs) {
        one[*k] = [x[at]];
    }
    sane(&one.each_ref().map(|v| v.as_slice()), 0)
}

/// Level of `cords` for a `voice` of 1.
pub const VOICE_GAIN: f32 = FULL;
