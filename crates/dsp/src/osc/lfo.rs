//! Low-frequency oscillator.

use super::util::{Edge, bi, fin, hash, lane_seed};
use crate::kernel::{Kernel, KernelDef, MakeCtx, port};
use crate::math::sin2pi;

pub const DEF: KernelDef = KernelDef {
    kind: "lfo",
    title: "LFO",
    group: "modulation",
    doc: "Slow movement in many shapes. Runs at `hz`, or locked to the song: wire the transport to `beats` and set `cycle` to a length in beats. Locked random shapes repeat identically every time the song plays.",
    inputs: &[
        port("hz", 1.0, 0.01, 30.0, "speed when `cycle` is 0"),
        port("beats", 0.0, 0.0, 1024.0, "song position, for locked use"),
        port(
            "cycle",
            0.0,
            0.0,
            16.0,
            "length of a cycle in beats; 0 runs freely at hz",
        ),
        port(
            "shape",
            0.0,
            0.0,
            6.0,
            "0 sine, 1 triangle, 2 rising, 3 square, 4 falling, 5 random steps, 6 random curve; blends in between",
        ),
        port("phase", 0.0, 0.0, 1.0, "starting point in the cycle"),
        port(
            "trig",
            0.0,
            0.0,
            1.0,
            "restarts the cycle (when free) and the fade-in",
        ),
        port("fade", 0.0, 0.0, 5.0, "seconds to fade in after a trigger"),
        port("smooth", 0.001, 0.0, 0.5, "rounds off corners, seconds"),
    ],
    outputs: &["out", "unipolar", "phase"],
    telemetry: "phase (0..1), value (−1..1)",
    make: |c, _| Box::new(Lfo::new(c)),
};

struct Lfo {
    sr: f32,
    seed: u64,
    p: f64,
    cycle: i64,
    fade: f32,
    y: f32,
    fresh: bool,
    edge: Edge,
    shown: [f32; 2],
    /// Smoothing time and its coefficient.
    smooth: (f32, f32),
}

impl Lfo {
    fn new(c: &MakeCtx) -> Self {
        Self {
            sr: c.sample_rate,
            seed: lane_seed(c),
            p: 0.0,
            cycle: 0,
            fade: 0.0,
            y: 0.0,
            fresh: true,
            edge: Edge::default(),
            shown: [0.0; 2],
            smooth: (0.0, 1.0),
        }
    }

    fn shape(&self, kind: u32, p: f32, cycle: i64) -> f32 {
        match kind {
            0 => sin2pi(p),
            1 => {
                let t = p + 0.25;
                1.0 - 4.0 * (t - t.floor() - 0.5).abs()
            }
            2 => 2.0 * p - 1.0,
            3 => {
                if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            4 => 1.0 - 2.0 * p,
            5 => hash(self.seed, cycle),
            _ => {
                let at = |k: i64| hash(self.seed, cycle + k);
                crate::math::hermite(at(-1), at(0), at(1), at(2), p).clamp(-1.0, 1.0)
            }
        }
    }
}

impl Kernel for Lfo {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let trig = self.edge.rise(inp[5][i]);
            let length = fin(inp[2][i], 0.0, 1e6);
            if trig {
                self.fade = 0.0;
            }
            let phase = bi(inp[4][i], 1e4) as f64;
            let turns = if length > 0.0 {
                bi(inp[1][i], 1e7) as f64 / length as f64 + phase
            } else {
                if trig {
                    self.p = 0.0;
                    self.cycle += 1;
                }
                self.cycle as f64 + self.p + phase
            };
            let whole = turns.floor();
            let (p, cycle) = ((turns - whole) as f32, whole as i64);
            let s = fin(inp[3][i], 0.0, 6.0);
            let k = s as u32;
            let mut v = self.shape(k, p, cycle);
            let t = s - k as f32;
            if t > 0.0 {
                v += (self.shape(k + 1, p, cycle) - v) * t;
            }
            let time = fin(inp[7][i], 0.0, 100.0);
            if time != self.smooth.0 {
                let k = if time > 0.0 {
                    1.0 - (-2.0 / (time * self.sr)).exp()
                } else {
                    1.0
                };
                self.smooth = (time, k);
            }
            let k = if self.fresh || trig && length == 0.0 {
                1.0
            } else {
                self.smooth.1
            };
            self.fresh = false;
            self.y += (v - self.y) * k;
            let fade = fin(inp[6][i], 0.0, 1000.0);
            self.fade = (self.fade + 1.0 / (fade * self.sr).max(1.0)).min(1.0);
            let y = self.y * self.fade * self.fade * (3.0 - 2.0 * self.fade);
            out[0][i] = y;
            out[1][i] = 0.5 + 0.5 * y;
            out[2][i] = p;
            self.shown = [p, y];
            self.p += (bi(inp[0][i], self.sr) / self.sr) as f64;
            let w = self.p.floor();
            self.p -= w;
            self.cycle += w as i64;
        }
    }
    fn reset(&mut self) {
        self.p = 0.0;
        self.cycle = 0;
        self.fade = 0.0;
        self.fresh = true;
        self.edge = Edge::default();
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(2);
        out[..n].copy_from_slice(&self.shown[..n]);
        n
    }
}

#[cfg(test)]
mod tests {
    use crate::osc::measure::*;
    use crate::testkit::*;
    use crate::{Config, SamplePool};
    const SR: f32 = 48_000.0;

    fn lfo(inputs: &[(&str, &[f32])], n: usize) -> Vec<Vec<f32>> {
        let mut k = make("lfo", &Config::default(), SR, &SamplePool::default());
        run("lfo", k.as_mut(), inputs, n)
    }

    #[test]
    fn free_and_locked_rates() {
        let o = lfo(&[("hz", &[4.0])], 96_000);
        assert!((tone(&o[0], 4.0, SR) - 1.0).abs() < 0.01);
        // 120 bpm, a cycle every half beat: 4 Hz again, and phase-locked.
        let beats: Vec<f32> = (0..96_000).map(|i| i as f32 / 24_000.0).collect();
        let l = lfo(
            &[("beats", &beats), ("cycle", &[0.5]), ("smooth", &[0.0])],
            96_000,
        );
        assert!((tone(&l[0], 4.0, SR) - 1.0).abs() < 0.01);
        assert!(l[2][12_000] < 1e-3 || l[2][12_000] > 0.999);
    }

    #[test]
    fn shapes_fade_and_repeat() {
        for s in [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 4.5] {
            let o = lfo(&[("shape", &[s]), ("hz", &[5.0])], 192_000);
            let (lo, hi) = o[0]
                .iter()
                .fold((9.0f32, -9.0f32), |(a, b), v| (a.min(*v), b.max(*v)));
            println!("shape {s}: {lo:.2}..{hi:.2}");
            assert!(hi <= 1.001 && lo >= -1.001 && hi - lo > 0.8);
        }
        // Random curve has no jumps; locked random is a function of position.
        let o = lfo(&[("shape", &[6.0]), ("hz", &[5.0])], 96_000);
        assert!(max_step(&o[0]) < 0.001);
        let beats: Vec<f32> = (0..9600).map(|i| 8.0 + i as f32 / 24_000.0).collect();
        let a = lfo(
            &[("beats", &beats), ("cycle", &[0.1]), ("shape", &[5.0])],
            9600,
        );
        let b = lfo(
            &[("beats", &beats), ("cycle", &[0.1]), ("shape", &[5.0])],
            9600,
        );
        assert_eq!(a[0], b[0]);
        let o = lfo(
            &[("shape", &[3.0]), ("hz", &[50.0]), ("fade", &[1.0])],
            48_000,
        );
        assert!(peak(&o[0][..4800]) < 0.05 && peak(&o[0][43_000..]) > 0.95);
    }
}
