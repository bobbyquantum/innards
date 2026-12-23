//! String-machine ensemble: three lines, two three-phase LFOs.

use super::parts::*;
use crate::kernel::{Config, MakeCtx};
use crate::math::{sin2pi, tanh};

effect! { Ensemble, "ensemble", "Ensemble", "time",
    "The shimmer of old string machines: three delay lines moved by a slow and a fast LFO, each a third of a turn apart. Turns a plain sawtooth pad into strings.",
    "delays of the three lines in ms";
    SLOW_RATE = "slow rate", 0.6, 0.05, 3.0, "Hz";
    SLOW_DEPTH = "slow depth", 0.6, 0.0, 1.0, "the wide, lazy chorus";
    FAST_RATE = "fast rate", 5.8, 2.0, 12.0, "Hz";
    FAST_DEPTH = "fast depth", 0.4, 0.0, 1.0, "the nervous vibrato on top";
    WARMTH = "warmth", 0.35, 0.0, 1.0, "bucket-brigade saturation";
    TONE = "tone", 8500.0, 1000.0, 20_000.0, "high cut in Hz";
    WIDTH = "width", 0.9, 0.0, 1.0, "stereo spread of the three lines";
    MIX = "mix", 0.85, 0.0, 1.0, "dry to ensemble";
}

/// Centre delay in ms, and how far each LFO swings it at full depth.
const CENTRE: f32 = 7.0;
const SLOW_SWING: f32 = 3.6;
const FAST_SWING: f32 = 0.45;

struct Ensemble {
    sr: f32,
    rings: [Ring; 2],
    slow: f32,
    fast: f32,
    delay: Ramp<3>,
    before: Svf,
    after: Svf,
}

impl Fx<N> for Ensemble {
    const MIX: Option<usize> = Some(MIX);
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let ring = || Ring::seconds(0.02, c.sample_rate);
        Self {
            sr: c.sample_rate,
            rings: [ring(), ring()],
            slow: 0.0,
            fast: 0.0,
            delay: Ramp::new(),
            before: Svf::default(),
            after: Svf::default(),
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        self.rest(c);
        // Keep the detune constant when the rates change, within the line.
        let slow = c.v[SLOW_DEPTH] * SLOW_SWING * (0.6 / c.v[SLOW_RATE]).clamp(0.2, 1.4);
        let fast = c.v[FAST_DEPTH] * FAST_SWING * (5.8 / c.v[FAST_RATE]).clamp(0.4, 1.6);
        self.delay.aim(&std::array::from_fn(|i| {
            let third = i as f32 / 3.0;
            let ms = CENTRE + slow * sin2pi(self.slow + third) + fast * sin2pi(self.fast + third);
            ms * 0.001 * self.sr
        }));
        self.before.set((c.v[TONE] * 1.4).min(0.45 * self.sr), BUTTERWORTH, self.sr);
        self.after.set(c.v[TONE], BUTTERWORTH, self.sr);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for (x, y) in x.iter().zip(y) {
            c.tick();
            self.delay.tick();
            let g = 0.3 + 1.7 * c.v[WARMTH];
            let input = self.before.low(*x);
            self.rings[0].push(tanh(g * input[0]) / g);
            self.rings[1].push(tanh(g * input[1]) / g);
            let voice = |i: usize| {
                let d = self.delay.v[i] as f64;
                [self.rings[0].read(d), self.rings[1].read(d)]
            };
            let (a, b, m) = (voice(0), voice(1), voice(2));
            // Line one sits left, two right, three in the middle.
            let near = 0.5 + 0.5 * c.v[WIDTH];
            let far = 1.0 - near;
            let mix = |i: usize, p: f32, q: f32| 0.9 * (p * a[i] + q * b[i] + 0.6 * m[i]);
            let wet = self.after.low([mix(0, near, far), mix(1, far, near)]);
            *y = blend(*x, wet, c.v[MIX]);
        }
    }

    fn rest(&mut self, c: &Ctl<N>) {
        let dt = PERIOD as f32 / self.sr;
        self.slow = (self.slow + c.v[SLOW_RATE] * dt).fract();
        self.fast = (self.fast + c.v[FAST_RATE] * dt).fract();
    }

    fn forget(&mut self) {
        let phases = (self.slow, self.fast);
        self.reset();
        (self.slow, self.fast) = phases;
    }

    fn reset(&mut self) {
        self.rings.iter_mut().for_each(Ring::clear);
        (self.slow, self.fast) = (0.0, 0.0);
        self.delay = Ramp::new();
        self.before.clear();
        self.after.clear();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &self.delay.v.map(|d| d * 1000.0 / self.sr))
    }
}
