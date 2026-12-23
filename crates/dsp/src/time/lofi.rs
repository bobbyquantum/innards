//! Early-sampler grit.

use super::parts::*;
use crate::kernel::{Config, MakeCtx, Rng};
use crate::math::exp2;

effect! { Lofi, "lofi", "Lo-fi", "time",
    "Fewer samples, fewer bits, shaky clock. Without the filters it aliases like a cheap toy; with them it is the soft crunch of an early drum machine.",
    "held value left, held value right";
    RATE = "rate", 11_000.0, 200.0, 48_000.0, "sample rate in Hz";
    BITS = "bits", 8.0, 1.5, 16.0, "resolution, may be fractional";
    COMPAND = "compand", 0.4, 0.0, 1.0, "spend the bits on quiet sounds, as phones and old samplers do";
    JITTER = "jitter", 0.05, 0.0, 1.0, "unsteady sample clock";
    ANTIALIAS = "anti-alias", 0.3, 0.0, 1.0, "filter before sampling: 0 lets everything fold down";
    SMOOTH = "smooth", 0.4, 0.0, 1.0, "filter after sampling: 0 keeps the steps";
    MIX = "mix", 1.0, 0.0, 1.0, "dry to crushed";
}

struct Lofi {
    sr: f32,
    seed: u64,
    rng: Rng,
    before: [Svf; 3],
    after: [Svf; 3],
    clock: f32,
    due: f32,
    last: Frame,
    held: Frame,
}

/// Quantise to `q` steps per unit, on a curve that is finer near zero.
#[inline(always)]
fn crush(x: f32, q: f32, bend: f32) -> f32 {
    let x = x.clamp(-1.0, 1.0);
    let a = x.abs().powf(1.0 / bend);
    let a = ((a * q + 0.5).floor() / q).powf(bend);
    a.copysign(x)
}

/// Cutoff that slides from the limit of hearing down to the new Nyquist.
fn cutoff(amount: f32, rate: f32, sr: f32) -> f32 {
    let top = 0.49 * sr;
    let nyquist = (0.42 * rate).min(top);
    top * (nyquist / top).powf(amount)
}

impl Fx<N> for Lofi {
    const MIX: Option<usize> = Some(MIX);
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let seed = c.seed ^ ((c.lane as u64) << 32);
        Self {
            sr: c.sample_rate,
            seed,
            rng: Rng::new(seed),
            before: Default::default(),
            after: Default::default(),
            clock: 0.0,
            due: 1.0,
            last: [0.0; 2],
            held: [0.0; 2],
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        let a = cutoff(c.v[ANTIALIAS], c.v[RATE], self.sr);
        let b = cutoff(c.v[SMOOTH], c.v[RATE], self.sr);
        // Sixth-order Butterworth.
        for (i, q) in [0.517_6, 0.707_1, 1.931_9].into_iter().enumerate() {
            self.before[i].set(a, q, self.sr);
            self.after[i].set(b, q, self.sr);
        }
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for (x, y) in x.iter().zip(y) {
            c.tick();
            let input = self.before.iter_mut().fold(*x, |v, f| f.low(v));
            let step = (c.v[RATE] / self.sr).min(1.0);
            self.clock += step;
            let mut out = self.held;
            if self.clock >= self.due {
                // The tick fell this fraction of a frame ago. Sampling and
                // stepping at that exact moment leaves only the aliasing a
                // real converter would make.
                let ago = ((self.clock - self.due) / step).clamp(0.0, 1.0);
                self.clock = (self.clock - self.due).min(1.0);
                self.due = 1.0 + 0.6 * c.v[JITTER] * self.rng.bipolar();
                let q = exp2(c.v[BITS] - 1.0);
                let bend = 1.0 + 1.5 * c.v[COMPAND];
                for i in 0..2 {
                    let v = input[i] + (self.last[i] - input[i]) * ago;
                    self.held[i] = crush(v, q, bend);
                    out[i] += (self.held[i] - out[i]) * ago;
                }
            }
            self.last = input;
            let wet = self.after.iter_mut().fold(out, |v, f| f.low(v));
            *y = blend(*x, wet, c.v[MIX]);
        }
    }

    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.before.iter_mut().chain(&mut self.after).for_each(Svf::clear);
        (self.clock, self.due) = (0.0, 1.0);
        self.last = [0.0; 2];
        self.held = [0.0; 2];
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &self.held)
    }
}
