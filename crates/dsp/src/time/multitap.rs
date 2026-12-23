//! Many echoes in a pattern.

use super::parts::*;
use crate::kernel::{Config, MakeCtx, Rng};
use crate::math::{exp2, sin2pi, tanh};

effect! { Multitap, "multitap", "Multi-tap delay", "time",
    "Up to 16 echoes from one line, spread across the stereo field. `curve` makes them rush or drag, `ramp` lets them swell or fade. Draw your own rhythm with config points: [time in steps, level] per tap.",
    "per tap: time (s), level left, level right";
    STEP = "step", 0.125, 0.005, 0.5, "seconds between taps";
    TAPS = "taps", 8.0, 1.0, 16.0, "how many echoes (ignored when points are drawn)";
    CURVE = "curve", 0.0, -1.0, 1.0, "below 0 the taps rush, above 0 they slow down";
    RAMP = "ramp", -0.5, -1.0, 1.0, "below 0 the taps fade away, above 0 they swell";
    SCATTER = "scatter", 0.1, 0.0, 1.0, "human timing and level variation";
    SPREAD = "spread", 0.8, 0.0, 1.0, "how far taps alternate between the sides";
    FEEDBACK = "feedback", 0.25, 0.0, 0.95, "repeat the whole pattern";
    LOW_CUT = "low cut", 120.0, 20.0, 2000.0, "Hz";
    HIGH_CUT = "high cut", 8000.0, 200.0, 20_000.0, "Hz";
    MIX = "mix", 0.35, 0.0, 1.0, "dry to wet";
}

const MAX: usize = 16;
/// The pattern may span 16 steps of up to 0.5 s, plus scatter.
const LONGEST: f32 = 8.5;

struct Multitap {
    sr: f32,
    pattern: Vec<[f32; 2]>,
    rings: [Ring; 2],
    taps: TapBank<MAX>,
    shape: [f32; 6],
    /// Feedback read positions: now, and the one being faded to.
    loops: [usize; 2],
    cuts: Cuts,
    /// Fixed random offsets per tap (time, level).
    luck: [[f32; 2]; MAX],
}

impl Multitap {
    /// Position of tap `i` of `n` in steps and its level.
    fn tap(&self, i: usize, n: f32, curve: f32, ramp: f32) -> (f32, f32) {
        if let Some(p) = self.pattern.get(i) {
            return (p[0].clamp(0.0, 16.0), p[1].clamp(-2.0, 2.0));
        }
        let x = (i as f32 + 1.0) / n;
        let at = n * x.powf(exp2(-curve));
        // The last, partial tap fades in as `taps` grows.
        let part = (n - i as f32).clamp(0.0, 1.0);
        let level = if ramp < 0.0 { exp2(4.0 * ramp * x) } else { exp2(4.0 * ramp * (x - 1.0)) };
        (at, level * part)
    }

    fn arrange(&mut self) {
        let [step, taps, curve, ramp, scatter, spread] = self.shape;
        let n = if self.pattern.is_empty() { taps } else { self.pattern.len() as f32 };
        let count = (n.ceil() as usize).min(MAX);
        let mut list = [(0.0f32, 0.0f32); MAX];
        let mut power = 1e-6;
        for (i, slot) in list[..count].iter_mut().enumerate() {
            let (at, level) = self.tap(i, n, curve, ramp);
            let at = (at + 0.35 * scatter * self.luck[i][0]).max(0.0) * step * self.sr;
            *slot = (at, level * (1.0 - 0.6 * scatter * self.luck[i][1].abs()));
            power += slot.1 * slot.1;
        }
        // Constant energy, so the shape controls do not change loudness much.
        let norm = 1.2 / power.sqrt().max(1.0);
        self.taps.change(|t| {
            for (i, (at, level)) in list[..count].iter().enumerate() {
                let side = if i % 2 == 0 { -1.0 } else { 1.0 };
                let pan = 0.125 + 0.125 * spread * side;
                let g = level * norm * std::f32::consts::SQRT_2;
                t.push(*at, [g * sin2pi(0.25 - pan), g * sin2pi(pan)]);
            }
        });
        let whole = (n * step * self.sr).min(LONGEST * self.sr) as usize;
        self.loops = [self.loops[1], whole.max(PERIOD)];
        if self.loops[0] == 0 {
            self.loops[0] = self.loops[1];
        }
    }
}

impl Fx<N> for Multitap {
    const MIX: Option<usize> = Some(MIX);
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let sr = c.sample_rate;
        let mut rng = Rng::new(c.seed);
        let ring = || Ring::seconds(LONGEST, sr);
        Self {
            sr,
            pattern: cfg.points.iter().copied().filter(|p| p[0].is_finite() && p[1].is_finite()).take(MAX).collect(),
            rings: [ring(), ring()],
            taps: TapBank::new(0.04, sr),
            shape: [f32::NAN; 6],
            loops: [0; 2],
            cuts: Cuts::default(),
            luck: std::array::from_fn(|_| [rng.bipolar(), rng.bipolar()]),
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        self.cuts.set(c.v[LOW_CUT], c.v[HIGH_CUT], self.sr);
        let shape = [STEP, TAPS, CURVE, RAMP, SCATTER, SPREAD].map(|p| c.target(p));
        if self.taps.idle() && shape != self.shape {
            self.shape = shape;
            self.arrange();
        }
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        let mut mix = [0.0; PERIOD];
        for (k, x) in x.iter().enumerate() {
            c.tick();
            mix[k] = c.v[MIX];
            let fade = self.taps.progress(k);
            // The loop is never shorter than a period, so reading before
            // writing is safe.
            let mut back = [0.0; 2];
            for (b, r) in back.iter_mut().zip(&self.rings) {
                let (old, new) = (r.at(self.loops[0] - 1), r.at(self.loops[1] - 1));
                *b = old + (new - old) * fade;
            }
            let sum = |i: usize| x[i] + 1.5 * tanh(c.v[FEEDBACK] * back[i] * (1.0 / 1.5));
            let into = self.cuts.tick([sum(0), sum(1)]);
            self.rings[0].push(into[0]);
            self.rings[1].push(into[1]);
        }
        self.taps.run(&self.rings, y);
        for ((x, y), m) in x.iter().zip(y).zip(mix) {
            *y = blend(*x, *y, m);
        }
    }

    fn reset(&mut self) {
        self.rings.iter_mut().for_each(Ring::clear);
        self.taps.reset();
        self.shape = [f32::NAN; 6];
        self.loops = [0; 2];
        self.cuts.clear();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let t = self.taps.layout();
        let n = t.n.min(out.len() / 3);
        for i in 0..n {
            out[3 * i] = t.delay[i] as f32 / self.sr;
            out[3 * i + 1] = t.gain[i][0];
            out[3 * i + 2] = t.gain[i][1];
        }
        3 * n
    }
}
