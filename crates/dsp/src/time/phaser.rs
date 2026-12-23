//! Allpass phaser, 2 to 12 stages.

use super::parts::*;
use crate::kernel::{Config, MakeCtx};
use crate::math::{clean, exp2, sin2pi, tanh};

effect! { Phaser, "phaser", "Phaser", "time",
    "Swirling notches from a chain of up to 12 allpass stages; every two stages add one notch. Set `rate` to 0 and drive `mod` with an envelope or LFO of your own.",
    "sweep frequency left (Hz), sweep frequency right (Hz), stages";
    RATE = "rate", 0.35, 0.0, 10.0, "Hz; 0 stops the built-in LFO";
    DEPTH = "depth", 0.7, 0.0, 1.0, "sweep range, up to two octaves each way";
    CENTRE = "centre", 700.0, 80.0, 6000.0, "middle of the sweep in Hz";
    FEEDBACK = "feedback", 0.45, -0.95, 0.95, "sharpens the peaks; negative shifts them";
    STAGES = "stages", 6.0, 2.0, 12.0, "allpass stages (in between, neighbours blend)";
    SPREAD = "spread", 0.35, 0.0, 1.0, "LFO offset between left and right; 1 is opposite";
    MOD = "mod", 0.0, -1.0, 1.0, "external sweep, added to the LFO";
    MIX = "mix", 0.5, 0.0, 1.0, "0.5 gives the deepest notches, 1 is vibrato";
}

const STAGE: usize = 12;

struct Phaser {
    sr: f32,
    phase: f32,
    lfo: Ramp<2>,
    moved: f32,
    fast: f32,
    /// Weight of the output after each pair of stages.
    weight: Ramp<6>,
    /// Pairs of stages that are heard now; the rest rests.
    used: usize,
    need: usize,
    state: [Frame; STAGE],
    back: Frame,
    hz: Frame,
    stages: f32,
}

impl Fx<N> for Phaser {
    const MIX: Option<usize> = Some(MIX);
    const RAW: &'static [usize] = &[MOD];

    fn new(c: &MakeCtx, _: &Config) -> Self {
        Self {
            sr: c.sample_rate,
            phase: 0.0,
            lfo: Ramp::new(),
            moved: 0.0,
            fast: crate::math::smooth_coef(0.001, c.sample_rate),
            weight: Ramp::new(),
            used: 0,
            need: 0,
            state: [[0.0; 2]; STAGE],
            back: [0.0; 2],
            hz: [0.0; 2],
            stages: 0.0,
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        self.phase = (self.phase + c.v[RATE] * PERIOD as f32 / self.sr).fract();
        self.lfo.aim(&[sin2pi(self.phase), sin2pi(self.phase + 0.5 * c.v[SPREAD])]);
        self.stages = c.v[STAGES];
        let pairs = 0.5 * self.stages - 1.0;
        // Stages on their way out are still heard until this period ends.
        let need = (pairs.ceil() as usize + 1).min(6);
        self.used = need.max(self.need);
        self.need = need;
        self.weight.aim(&std::array::from_fn(|i| (1.0 - (pairs - i as f32).abs()).max(0.0)));
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for (x, y) in x.iter().zip(y) {
            c.tick();
            self.lfo.tick();
            self.weight.tick();
            self.moved += (c.v[MOD] - self.moved) * self.fast;
            let mut g = [0.0; 2];
            let mut v = [0.0; 2];
            for ch in 0..2 {
                let sweep = (self.lfo.v[ch] * c.v[DEPTH] + self.moved).clamp(-1.0, 1.0);
                let hz = (c.v[CENTRE] * exp2(2.0 * sweep)).min(0.45 * self.sr);
                self.hz[ch] = hz;
                let turn = 0.5 * hz / self.sr;
                let tan = sin2pi(turn) / sin2pi(turn + 0.25);
                g[ch] = tan / (1.0 + tan);
                v[ch] = x[ch] - 1.5 * tanh(c.v[FEEDBACK] * self.back[ch] * (1.0 / 1.5));
            }
            let mut wet = [0.0; 2];
            for (pair, w) in self.state[..2 * self.used].chunks_exact_mut(2).zip(&self.weight.v) {
                for s in pair {
                    for ch in 0..2 {
                        // Trapezoidal one-pole lowpass turned into an allpass.
                        let d = (v[ch] - s[ch]) * g[ch];
                        let low = d + s[ch];
                        s[ch] = clean(low + d);
                        v[ch] = 2.0 * low - v[ch];
                    }
                }
                wet[0] += v[0] * w;
                wet[1] += v[1] * w;
            }
            self.back = wet;
            let m = c.v[MIX];
            let trim = 1.0 + 1.2 * m * (1.0 - m) - 0.3 * c.v[FEEDBACK].abs() * m;
            *y = lerp(*x, wet, m).map(|v| v * trim);
        }
    }

    fn rest(&mut self, c: &Ctl<N>) {
        self.phase = (self.phase + c.v[RATE] * PERIOD as f32 / self.sr).fract();
    }

    fn forget(&mut self) {
        let phase = self.phase;
        self.reset();
        self.phase = phase;
    }

    fn reset(&mut self) {
        self.phase = 0.0;
        self.need = 0;
        self.lfo = Ramp::new();
        self.weight = Ramp::new();
        self.moved = 0.0;
        self.state = [[0.0; 2]; STAGE];
        self.back = [0.0; 2];
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &[self.hz[0], self.hz[1], self.stages])
    }
}
