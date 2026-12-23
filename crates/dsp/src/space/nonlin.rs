//! Gated and reverse reverb of the 1980s.

use super::parts::*;
use crate::kernel::{Config, MakeCtx, Rng};

effect! { Nonlin, "nonlin", "Gated reverb", "space",
    "Dense burst of reflections with a drawn envelope instead of a natural decay: flat and cut off (big gated drums), rising (reverse), or falling. It does not depend on the input level.",
    "envelope over the burst (16 values 0..1)";
    LENGTH = "length", 0.32, 0.04, 1.5, "seconds until the gate shuts";
    SHAPE = "shape", 0.12, -1.0, 1.0, "-1 reverse, 0 flat, 1 natural decay";
    CUT = "release", 0.08, 0.005, 0.5, "how abruptly it ends, as a share of the length";
    PREDELAY = "predelay", 0.0, 0.0, 0.25, "seconds";
    DIFFUSION = "diffusion", 0.75, 0.0, 1.0, "low: grainy, high: smooth";
    WIDTH = "width", 1.0, 0.0, 1.5, "0 mono, 1 natural, more is wider";
    LOW_CUT = "low cut", 90.0, 20.0, 1000.0, "Hz";
    HIGH_CUT = "high cut", 8500.0, 1000.0, 20_000.0, "Hz";
    MIX = "mix", 0.35, 0.0, 1.0, "dry to wet";
}

const TAPS: usize = 224;
/// The diffuser smears this much after the last tap, in seconds.
const SMEAR: f32 = 0.02;

/// Level of the burst at `t` (0..1).
fn envelope(t: f32, shape: f32, release: f32) -> f32 {
    let body = if shape < 0.0 { t.powf(-2.5 * shape) } else { 10f32.powf(-2.2 * shape * t) };
    let open = (t * 40.0).min(1.0);
    let shut = ((1.0 - t) / release).min(1.0);
    body * open * shut
}

struct Nonlin {
    sr: f32,
    /// Random place within its slot, sign and pan for each tap.
    luck: Vec<[f32; 3]>,
    rings: [Ring; 2],
    burst: TapBank<TAPS>,
    layout: [f32; 4],
    diffuser: Diffuser,
    cuts: Cuts,
}

impl Fx<N> for Nonlin {
    const MIX: Option<usize> = Some(MIX);
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let mut rng = Rng::new(0x805);
        let ring = || Ring::seconds(1.5 + 0.25, sr);
        Self {
            sr,
            luck: (0..TAPS).map(|_| [rng.unit(), rng.bipolar(), rng.unit()]).collect(),
            rings: [ring(), ring()],
            burst: TapBank::new(0.04, sr),
            layout: [f32::NAN; 4],
            diffuser: Diffuser::new([0.0031, 0.0053, 0.0083, 0.0127], sr),
            cuts: Cuts::default(),
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        let layout = [LENGTH, SHAPE, CUT, PREDELAY].map(|p| c.target(p));
        if self.burst.idle() && layout != self.layout {
            self.layout = layout;
            let [length, shape, release, predelay] = layout;
            let (sr, luck) = (self.sr, &self.luck);
            let span = (length - SMEAR).max(0.5 * length);
            // Each side gets every other tap; neighbours cover for it.
            let level = |i: usize| envelope((i as f32 + 0.5) / TAPS as f32, shape, release);
            let power: f32 = (0..TAPS).map(|i| level(i).powi(2)).sum::<f32>() * 0.5;
            let norm = 1.4 / power.max(1e-3).sqrt();
            self.burst.change(|t| {
                for (i, l) in luck.iter().enumerate() {
                    let at = (i as f32 + l[0]) / TAPS as f32 * span + predelay;
                    let g = norm * level(i) * l[1].signum();
                    // Mostly hard left or right: cheap, wide, decorrelated.
                    let leak = 0.25 * l[2];
                    let gain = if i % 8 < 2 { [g, g * leak] } else if i % 8 < 4 { [g * leak, g] } else if i % 2 == 0 { [g, 0.0] } else { [0.0, g] };
                    t.push(at * sr, gain);
                }
            });
        }
        self.cuts.set(c.v[LOW_CUT], c.v[HIGH_CUT], self.sr);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        let mut ctl = [[0.0; 2]; PERIOD];
        for (x, k) in x.iter().zip(&mut ctl) {
            c.tick();
            *k = [c.v[WIDTH], c.v[MIX]];
            let v = self.diffuser.tick(self.cuts.tick(*x), 0.75 * c.v[DIFFUSION]);
            self.rings[0].push(v[0]);
            self.rings[1].push(v[1]);
        }
        self.burst.run(&self.rings, y);
        for ((x, y), [width, mix]) in x.iter().zip(y).zip(ctl) {
            *y = blend(*x, widen(*y, width), mix);
        }
    }

    fn reset(&mut self) {
        self.rings.iter_mut().for_each(Ring::clear);
        self.burst.reset();
        self.layout = [f32::NAN; 4];
        self.diffuser.clear();
        self.cuts.clear();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        if self.layout[0].is_nan() {
            return 0;
        }
        let env: [f32; 16] = std::array::from_fn(|i| envelope((i as f32 + 0.5) / 16.0, self.layout[1], self.layout[2]));
        fill(out, &env)
    }
}
