//! The `cords` kernel: vocal cords by themselves. A pulse for every swing,
//! breath in puffs, roughness, and nothing of the mouth above them.

use crate::kernel::{Kernel, KernelDef, MakeCtx, Rng, port};
use crate::math::{note_to_hz, smooth_coef};

use super::glottis::{Glottis, Tone};
use super::words::{VOICE_GAIN, rd};

pub const DEF: KernelDef = KernelDef {
    kind: "cords",
    title: "Vocal cords",
    group: "voice",
    doc: "The buzz a singer makes before the mouth shapes it. `note` and `voice` may move as fast as you like: anything can sing \
          through these cords. Goes into `throat`, or into any filter.",
    inputs: &[
        port("note", 60.0, 24.0, 96.0, "MIDI note the cords swing at"),
        port("voice", 1.0, 0.0, 1.5, "how strongly they swing; 0 is silence, or a whisper with `breath`"),
        port("press", 0.5, 0.0, 1.0, "0 loose and soft, 0.5 normal, 1 pressed and bright"),
        port("breath", 0.0, 0.0, 1.5, "air that hisses through them, voice or not"),
        port("airy", 0.15, 0.0, 1.0, "breathiness of the voice: air that comes in puffs with every swing"),
        port("growl", 0.0, 0.0, 1.0, "every other swing falls short, and all of them stumble"),
        port("unrest", 0.1, 0.0, 1.0, "tiny differences from swing to swing; 0 is a machine"),
        port("creak", 0.0, 0.0, 1.0, "slow, uneven swings, from `words`: the start of an \"ah!\", the end of a tired line"),
    ],
    outputs: &["out", "open"],
    telemetry: "0 MIDI note, 1 voice, 2 press, 3 breath, 4 phase of the swing",
    make: |c, _| Box::new(Cords::new(c)),
};

/// Samples between looks at the slow inputs.
const EVERY: usize = 8;

struct Cords {
    seed: u64,
    sr: f32,
    glottis: &'static Glottis,
    rng: Rng,
    tone: Tone,
    phase: f32,
    odd: bool,
    amp: f32,
    rate: f32,
    growl: f32,
    unrest: f32,
    creak: f32,
    wait: usize,
    air_low: f32,
    air_k: f32,
    noise_gain: f32,
    seen: [f32; 4],
}

impl Cords {
    fn new(c: &MakeCtx) -> Self {
        Self::build(c.seed ^ (c.lane as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15), c.sample_rate.clamp(8000.0, 384_000.0))
    }

    fn build(seed: u64, sr: f32) -> Self {
        let mut rng = Rng::new(seed);
        Self {
            seed,
            sr,
            glottis: Glottis::shared(),
            phase: rng.unit(),
            rng,
            tone: Tone::default(),
            odd: false,
            amp: 1.0,
            rate: 1.0,
            growl: 0.0,
            unrest: 0.0,
            creak: 0.0,
            wait: 0,
            air_low: 0.0,
            air_k: smooth_coef(1.0 / (std::f32::consts::TAU * 900.0), sr),
            noise_gain: (sr / 48_000.0).sqrt(),
            seen: [60.0, 0.0, 0.5, 0.0],
        }
    }

    fn new_swing(&mut self) {
        self.odd = !self.odd;
        let short = if self.odd { self.growl.max(self.creak) * (0.42 + 0.2 * self.rng.bipolar()) } else { 0.0 };
        self.amp = (1.0 + (0.12 * self.unrest + 0.12 * self.growl + 0.15 * self.creak) * self.rng.bipolar() - short).max(0.0);
        self.rate = 1.0 + (0.01 * self.unrest + 0.035 * self.growl + 0.06 * self.creak) * self.rng.bipolar();
    }
}

impl Kernel for Cords {
    fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
        let [out, open] = outputs else {
            return;
        };
        let read = |k: usize, i: usize| {
            let p = &DEF.inputs[k];
            let v = inputs.get(k).map_or(p.default, |x| x[i]);
            if v.is_finite() { v } else { p.default }
        };
        for i in 0..out.len() {
            // Below 0 Hz there is nothing, and above this no throat follows.
            let note = read(0, i).clamp(-20.0, 127.0);
            let voice = read(1, i).clamp(0.0, 4.0);
            let breath = read(3, i).clamp(0.0, 4.0);
            let airy = read(4, i).clamp(0.0, 1.0);
            let hz = note_to_hz(note);
            if self.wait == 0 {
                self.wait = EVERY;
                let press = read(2, i).clamp(-0.5, 1.5);
                self.growl = read(5, i).clamp(0.0, 1.0);
                self.unrest = read(6, i).clamp(0.0, 1.0);
                self.creak = read(7, i).clamp(0.0, 1.0);
                self.tone = Glottis::tone(rd(press) + 0.75 * airy, hz, self.sr);
                self.seen = [note, voice, press, breath];
            }
            self.wait -= 1;
            if voice <= 1e-5 && breath <= 1e-5 {
                (out[i], open[i]) = (0.0, 1.0);
                continue;
            }
            self.phase += hz / self.sr * self.rate;
            if self.phase >= 1.0 {
                self.phase -= self.phase.floor();
                self.new_swing();
            }
            let (pulse, gap) = self.glottis.read(self.tone, self.phase);
            // Pushing air costs a little voice.
            let v = pulse * voice * self.amp * (1.0 - 0.35 * airy);
            let n = self.rng.bipolar() * self.noise_gain;
            self.air_low += self.air_k * (n - self.air_low);
            let puff = voice * (0.012 + 0.1 * airy + 0.75 * airy * airy) * 0.55 * (0.15 + 1.1 * gap * gap);
            let air = (n - 0.8 * self.air_low) * (puff + breath);
            out[i] = (v + air) * VOICE_GAIN;
            // Cords that don't swing stand open.
            open[i] = 1.0 - (voice * 1.5).min(1.0) * (1.0 - gap);
        }
    }

    fn reset(&mut self) {
        *self = Self::build(self.seed, self.sr);
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let [a, b, c, d] = self.seen;
        let v = [a, b, c, d, self.phase];
        let n = v.len().min(out.len());
        out[..n].copy_from_slice(&v[..n]);
        n
    }
}
