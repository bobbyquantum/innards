//! Tremolo, auto-pan and harmonic tremolo.

use super::parts::*;
use crate::kernel::{Config, MakeCtx};
use crate::math::{sin2pi, tanh};

effect! { Tremolo, "tremolo", "Tremolo / pan", "time",
    "Volume wobble. `phase` 1 turns it into an auto-panner; `harmonic` moves lows and highs in opposite directions like old amplifiers, close to a gentle phaser.",
    "gain left, gain right";
    RATE = "rate", 4.5, 0.02, 20.0, "Hz";
    DEPTH = "depth", 0.6, 0.0, 1.0, "how deep the volume drops";
    SHAPE = "shape", 0.2, 0.0, 1.0, "from sine to nearly square";
    PHASE = "phase", 0.0, 0.0, 1.0, "0: both sides together, 1: opposite (auto-pan)";
    HARMONIC = "harmonic", 0.0, 0.0, 1.0, "lows and highs in opposite directions";
    SPLIT = "split", 750.0, 200.0, 3000.0, "where harmonic mode divides lows from highs, Hz";
}

struct Tremolo {
    sr: f32,
    phase: f32,
    split: Svf,
    gain: Frame,
}

/// 0..1 LFO: a sine pressed into a rounded square by `shape`.
#[inline(always)]
fn lfo(phase: f32, shape: f32) -> f32 {
    let g = 0.01 + 6.0 * shape * shape;
    0.5 + 0.5 * tanh(g * sin2pi(phase)) / tanh(g)
}

impl Fx<N> for Tremolo {
    fn new(c: &MakeCtx, _: &Config) -> Self {
        Self {
            sr: c.sample_rate,
            phase: 0.0,
            split: Svf::default(),
            gain: [1.0; 2],
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        // Q of 0.5 makes low + high (one flipped) an allpass: no notch.
        self.split.set(c.v[SPLIT], 0.5, self.sr);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        if c.rests_at(DEPTH, 0.0) && c.rests_at(HARMONIC, 0.0) {
            c.skip(x.len());
            self.phase = (self.phase + c.v[RATE] * x.len() as f32 / self.sr).fract();
            self.split.clear();
            self.gain = [1.0; 2];
            y.copy_from_slice(x);
            return;
        }
        for (x, y) in x.iter().zip(y) {
            c.tick();
            self.phase = (self.phase + c.v[RATE] / self.sr).fract();
            let b = self.split.tick(*x);
            for i in 0..2 {
                let p = self.phase + 0.25 + 0.5 * c.v[PHASE] * i as f32;
                let up = 1.0 - c.v[DEPTH] * (1.0 - lfo(p, c.v[SHAPE]));
                let down = 1.0 - c.v[DEPTH] * lfo(p, c.v[SHAPE]);
                let split = b.low[i] * up - b.high[i] * down;
                y[i] = x[i] * up + (split - x[i] * up) * c.v[HARMONIC];
                self.gain[i] = up;
            }
        }
    }

    fn reset(&mut self) {
        self.phase = 0.0;
        self.split.clear();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &self.gain)
    }
}
