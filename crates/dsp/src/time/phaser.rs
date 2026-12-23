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
    state: [[f32; STAGE]; 2],
    back: Frame,
    hz: Frame,
    stages: f32,
}

impl Fx<N> for Phaser {
    const RAW: &'static [usize] = &[MOD];

    fn new(c: &MakeCtx, _: &Config) -> Self {
        Self {
            sr: c.sample_rate,
            phase: 0.0,
            lfo: Ramp::new(),
            moved: 0.0,
            fast: crate::math::smooth_coef(0.001, c.sample_rate),
            weight: Ramp::new(),
            state: [[0.0; STAGE]; 2],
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
        self.weight.aim(&std::array::from_fn(|i| (1.0 - (pairs - i as f32).abs()).max(0.0)));
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for (x, y) in x.iter().zip(y) {
            c.tick();
            self.lfo.tick();
            self.weight.tick();
            self.moved += (c.v[MOD] - self.moved) * self.fast;
            let mut wet = [0.0; 2];
            for ch in 0..2 {
                let sweep = (self.lfo.v[ch] * c.v[DEPTH] + self.moved).clamp(-1.0, 1.0);
                let hz = (c.v[CENTRE] * exp2(2.0 * sweep)).min(0.45 * self.sr);
                self.hz[ch] = hz;
                let turn = 0.5 * hz / self.sr;
                let g = sin2pi(turn) / sin2pi(turn + 0.25);
                let g = g / (1.0 + g);
                let mut v = x[ch] - 1.5 * tanh(c.v[FEEDBACK] * self.back[ch] * (1.0 / 1.5));
                for (i, s) in self.state[ch].iter_mut().enumerate() {
                    // Trapezoidal one-pole lowpass turned into an allpass.
                    let d = (v - *s) * g;
                    let low = d + *s;
                    *s = clean(low + d);
                    v = 2.0 * low - v;
                    if i % 2 == 1 {
                        wet[ch] += v * self.weight.v[i / 2];
                    }
                }
                self.back[ch] = wet[ch];
            }
            let m = c.v[MIX];
            let trim = 1.0 + 1.2 * m * (1.0 - m) - 0.3 * c.v[FEEDBACK].abs() * m;
            *y = lerp(*x, wet, m).map(|v| v * trim);
        }
    }

    fn reset(&mut self) {
        self.phase = 0.0;
        self.lfo = Ramp::new();
        self.weight = Ramp::new();
        self.moved = 0.0;
        self.state = [[0.0; STAGE]; 2];
        self.back = [0.0; 2];
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &[self.hz[0], self.hz[1], self.stages])
    }
}
