//! Hall with a choir of octaves climbing out of it.

use super::parts::*;
use super::tank::{Shape, Tank, Tuning};
use crate::kernel::{Config, MakeCtx, Rng};
use crate::math::{clean, exp2, sin2pi, tanh};

effect! { Shimmer, "shimmer", "Shimmer", "space",
    "A long hall whose tail is pitched up and fed back, so every chord grows a glowing halo of octaves. `fifth` adds a second voice for organ-like colours. Cannot run away.",
    "decay (s), tank level, shifted level";
    PREDELAY = "predelay", 0.03, 0.0, 0.5, "seconds before the reverb starts";
    SIZE = "size", 0.65, 0.0, 1.0, "size of the hall";
    DECAY = "decay", 5.0, 0.5, 60.0, "seconds to fall by 60 dB, without the halo";
    SHIMMER = "shimmer", 0.5, 0.0, 1.0, "how much of the tail climbs on";
    PITCH = "pitch", 12.0, -12.0, 24.0, "semitones of the halo";
    FIFTH = "fifth", 0.2, 0.0, 1.0, "second halo, `fifth pitch` semitones away";
    FIFTH_PITCH = "fifth pitch", 7.0, -12.0, 24.0, "semitones of the second halo";
    TONE = "tone", 5500.0, 1000.0, 14_000.0, "high cut of the halo in Hz: silky or glassy";
    BASS = "bass", 0.9, 0.25, 3.0, "decay of the lows, relative to `decay`";
    DAMPING = "damping", 0.4, 0.0, 1.0, "how much faster the highs die";
    MOTION = "motion", 0.6, 0.0, 1.0, "slow drift inside the tail";
    WIDTH = "width", 1.1, 0.0, 1.5, "0 mono, 1 natural, more is wider";
    LOW_CUT = "low cut", 120.0, 20.0, 1000.0, "Hz, on the reverb only";
    FREEZE = "freeze", 0.0, 0.0, 1.0, "1 holds the tail";
    MIX = "mix", 0.35, 0.0, 1.0, "dry to wet";
}

const SHAPE: Shape = Shape {
    shortest: 0.031,
    longest: 0.103,
    ap_shortest: 0.0049,
    ap_longest: 0.0153,
    ap_gain: 0.58,
    max_size: 1.7,
};

const GRAINS: usize = 4;
/// Length of a grain in seconds: long enough for bass, short enough not to
/// echo.
const GRAIN: f32 = 0.11;

/// Pitch shifter with four overlapping, slightly irregular grains per side.
/// Its roughness disappears in the reverb around it.
pub(crate) struct Shifter {
    sr: f32,
    rings: [Ring; 2],
    rng: Rng,
    seed: u64,
    phase: f32,
    /// Delay in samples of each grain, per side.
    delay: [[f32; GRAINS]; 2],
    /// Which quarter the phase was in, to restart grains when silent.
    turn: usize,
}

impl Shifter {
    pub fn new(seed: u64, sr: f32) -> Self {
        let ring = || Ring::seconds(3.2 * GRAIN + 0.05, sr);
        Self {
            sr,
            rings: [ring(), ring()],
            rng: Rng::new(seed),
            seed,
            phase: 0.0,
            delay: [[1.0; GRAINS]; 2],
            turn: 0,
        }
    }
    pub fn clear(&mut self) {
        self.rings.iter_mut().for_each(Ring::clear);
        self.rng = Rng::new(self.seed);
        self.phase = 0.0;
        self.turn = 0;
        self.delay = [[1.0; GRAINS]; 2];
    }
    /// `ratio` is the frequency ratio, up to 4.
    #[inline(always)]
    pub fn tick(&mut self, x: Frame, ratio: f32) -> Frame {
        self.rings[0].push(x[0]);
        self.rings[1].push(x[1]);
        let len = GRAIN * self.sr;
        self.phase += 1.0 / len;
        self.phase -= self.phase.floor();
        let turn = (self.phase * GRAINS as f32) as usize % GRAINS;
        if turn != self.turn {
            self.turn = turn;
            // The grain that is silent right now starts over.
            let g = (GRAINS - turn) % GRAINS;
            let ahead = (ratio - 1.0).max(0.0) * len + 2.0;
            for side in &mut self.delay {
                side[g] = ahead + 0.02 * self.sr * self.rng.unit();
            }
        }
        let mut y = [0.0; 2];
        for g in 0..GRAINS {
            let s = sin2pi(0.5 * (self.phase + g as f32 / GRAINS as f32).fract());
            let w = s * s;
            for c in 0..2 {
                let d = &mut self.delay[c][g];
                y[c] += w * self.rings[c].read(*d as f64);
                *d = (*d + 1.0 - ratio).max(1.0);
            }
        }
        // Four squared sines add up to 2 in phase, √1.5 at random.
        [y[0] * 0.7, y[1] * 0.7]
    }
}

struct Shimmer {
    sr: f32,
    before: [Ring; 2],
    door: TapBank<1>,
    predelay: f32,
    diffuser: Diffuser,
    tank: Tank,
    shift: [Shifter; 2],
    tone: [Cuts; 2],
    ratio: Ramp<2>,
    cuts: Cuts,
    back: Frame,
    halo: f32,
    decay: f32,
}

impl Fx<N> for Shimmer {
    const MIX: Option<usize> = Some(MIX);
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let seed = c.seed ^ ((c.lane as u64) << 32);
        Self {
            sr,
            before: [Ring::seconds(0.5, sr), Ring::seconds(0.5, sr)],
            door: TapBank::new(0.04, sr),
            predelay: f32::NAN,
            diffuser: Diffuser::new([0.0047, 0.0036, 0.0127, 0.0093], sr),
            tank: Tank::new(&SHAPE, sr),
            shift: [Shifter::new(seed, sr), Shifter::new(seed ^ 0xf1f, sr)],
            tone: Default::default(),
            ratio: Ramp::new(),
            cuts: Cuts::default(),
            back: [0.0; 2],
            halo: 0.0,
            decay: 0.0,
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        let predelay = c.target(PREDELAY);
        if self.door.idle() && predelay != self.predelay {
            self.predelay = predelay;
            self.door.change(|t| t.push(predelay * self.sr, [1.0; 2]));
        }
        self.decay = c.v[DECAY];
        self.tank.tune(&Tuning {
            size: 0.3 * (1.7f32 / 0.3).powf(c.target(SIZE)),
            decay: c.v[DECAY],
            bass: c.v[BASS],
            treble: damping(c.v[DAMPING]),
            low_hz: 220.0,
            high_hz: 5000.0,
            drift: 0.0008 * c.v[MOTION],
            rate: 0.35 + 0.6 * c.v[MOTION],
            freeze: c.v[FREEZE],
        });
        self.ratio.aim(&[exp2(c.v[PITCH] / 12.0), exp2(c.v[FIFTH_PITCH] / 12.0)]);
        // Twice, because everything above the cut would alias when pitched.
        for t in &mut self.tone {
            t.set(140.0, c.v[TONE], self.sr);
        }
        self.cuts.set(c.v[LOW_CUT], 16_000.0, self.sr);
        self.halo *= 0.997;
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for x in x {
            self.before[0].push(x[0]);
            self.before[1].push(x[1]);
        }
        let mut into = [[0.0; 2]; PERIOD];
        self.door.run(&self.before, &mut into[..x.len()]);
        for ((x, y), into) in x.iter().zip(y).zip(into) {
            c.tick();
            self.ratio.tick();
            let v = [into[0] + self.back[0], into[1] + self.back[1]];
            let tail = self.tank.tick(self.diffuser.tick(v, 0.65));

            let halo = self.tone[0].tick(tail);
            let halo = self.tone[1].tick(halo);
            let a = self.shift[0].tick(halo, self.ratio.v[0]);
            let b = self.shift[1].tick(halo, self.ratio.v[1]);
            // Keep the loop's power constant while blending in the fifth.
            let fifth = c.v[FIFTH];
            let norm = 1.0 / (1.0 + fifth * fifth).sqrt();
            // The tank is louder the longer it rings; the square root undoes
            // that here so that the halo builds equally at any decay, and
            // the soft limit bounds whatever is left.
            let g = 1.45 * c.v[SHIMMER] * norm * self.tank.feed().sqrt();
            for i in 0..2 {
                let v = clean(g * (a[i] + fifth * b[i]));
                self.back[i] = tanh(v);
                self.halo = self.halo.max(v.abs());
            }
            let wet = self.cuts.tick(tail);
            *y = blend(*x, widen(wet, c.v[WIDTH]), c.v[MIX]);
        }
    }

    fn reset(&mut self) {
        self.before.iter_mut().for_each(Ring::clear);
        self.door.reset();
        self.predelay = f32::NAN;
        self.diffuser.clear();
        self.tank.clear();
        self.shift.iter_mut().for_each(Shifter::clear);
        self.tone.iter_mut().for_each(Cuts::clear);
        self.ratio = Ramp::new();
        self.cuts.clear();
        self.back = [0.0; 2];
        self.halo = 0.0;
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &[self.decay, self.tank.level(), self.halo])
    }
}
