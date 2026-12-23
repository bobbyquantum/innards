//! Oscillators that are differential equations.

use super::LEVEL;
use super::util::{bi, fin, hash, lane_seed};
use crate::kernel::{Config, Kernel, KernelDef, MakeCtx, port};

pub const DEF: KernelDef = KernelDef {
    kind: "chaos",
    title: "Chaos",
    group: "oscillator",
    doc: "Strange attractors at audio or LFO rate. `chaos` goes from a steady tone through period doubling to turbulence. Config mode: 0 Rössler (growling), 1 Lorenz (rumbling, jumps sides), 2 Duffing (locked to hz, gritty), 3 double scroll (torn).",
    inputs: &[
        port("hz", 110.0, 0.1, 4000.0, "speed: roughly the pitch"),
        port("chaos", 0.6, 0.0, 1.0, "order to turbulence"),
        port("force", 0.0, -1.0, 1.0, "pushes the system; try audio here"),
    ],
    outputs: &["x", "y"],
    telemetry: "x, y (plot them against each other)",
    make: |c, cfg| Box::new(Chaos::new(c, cfg)),
};

type V = [f64; 3];

#[derive(Clone, Copy)]
enum System {
    Rossler,
    Lorenz,
    Duffing,
    Scroll,
}

impl System {
    /// Time units per cycle of the dominant oscillation.
    fn period(self, k: f64) -> f64 {
        match self {
            System::Rossler => 5.85 + 0.2 * k,
            System::Lorenz => 0.33 + 0.33 * k,
            System::Duffing => std::f64::consts::TAU / 1.2,
            System::Scroll => 2.6 - 0.2 * k,
        }
    }
    fn start(self) -> V {
        match self {
            System::Rossler => [-3.0, -3.0, 0.02],
            System::Lorenz => [5.0, 7.0, 25.0],
            System::Duffing => [1.0, 0.0, 0.0],
            System::Scroll => [0.4, 0.05, -0.4],
        }
    }
    #[inline(always)]
    fn slope(self, s: V, k: f64, rho: f64, force: f64) -> V {
        let [x, y, z] = s;
        match self {
            System::Rossler => {
                let c = 2.6 + 6.0 * k;
                [-y - z + force * 4.0, x + 0.2 * y, 0.2 + z * (x - c)]
            }
            System::Lorenz => [
                10.0 * (y - x) + force * 200.0,
                x * (rho - z) - y,
                x * y - 8.0 / 3.0 * z,
            ],
            System::Duffing => {
                let drive = (0.2 + 0.3 * k) * z.cos() + force * 0.6;
                [y, -0.3 * y + x - x * x * x + drive, 1.2]
            }
            System::Scroll => {
                let alpha = 8.6 + 1.9 * k;
                let f = -x / 6.0 + x * x * x / 16.0;
                [alpha * (y - f) + force * 3.0, x - y + z, -14.28 * y]
            }
        }
    }
    /// Offsets and gains that centre x and y and bring them to about ±1.
    fn output(self, s: V, k: f64, rho: f64) -> (f64, f64) {
        match self {
            System::Rossler => {
                let g = 1.0 / (2.6 + 6.0 * k + 1.0);
                (s[0] * g, s[1] * g)
            }
            System::Lorenz => {
                let r = rho;
                (s[0] / (0.7 * r.sqrt() + 0.28 * r), (s[2] - r) / (0.85 * r))
            }
            System::Duffing => (s[0], s[1] * 1.3),
            System::Scroll => (s[0] * 0.45, s[1] * 3.5),
        }
    }
}

/// High ρ has a wide periodic window; 28 is the classic butterfly.
fn lorenz_rho(k: f64) -> f64 {
    160.0 * (28.0f64 / 160.0).powf(k)
}

struct Chaos {
    sr: f32,
    sys: System,
    s: V,
    s0: V,
    /// `chaos` and the Lorenz ρ that belongs to it.
    rho: (f64, f64),
    /// Slow level measurement, so every setting is equally loud.
    power: [f32; 2],
    /// DC blockers.
    dc: [(f32, f32); 2],
    last: [f32; 2],
}

impl Chaos {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let sys = match cfg.mode % 4 {
            0 => System::Rossler,
            1 => System::Lorenz,
            2 => System::Duffing,
            _ => System::Scroll,
        };
        let mut s0 = sys.start();
        // A hair of difference between voices is all chaos needs.
        s0[0] += hash(lane_seed(c), 0) as f64 * 0.05;
        Self {
            sr: c.sample_rate,
            sys,
            s: s0,
            s0,
            rho: (f64::NAN, 0.0),
            power: [0.25; 2],
            dc: [(0.0, 0.0); 2],
            last: [0.0; 2],
        }
    }

    #[inline(always)]
    fn step(&mut self, h: f64, k: f64, force: f64) {
        let (s, rho) = (self.s, self.rho.1);
        let at = |a: V, m: f64| -> V { std::array::from_fn(|i| s[i] + a[i] * m) };
        let a = self.sys.slope(s, k, rho, force);
        let b = self.sys.slope(at(a, 0.5 * h), k, rho, force);
        let c = self.sys.slope(at(b, 0.5 * h), k, rho, force);
        let d = self.sys.slope(at(c, h), k, rho, force);
        for i in 0..3 {
            self.s[i] += h / 6.0 * (a[i] + 2.0 * b[i] + 2.0 * c[i] + d[i]);
        }
        if !self.s.iter().all(|v| v.abs() < 1e3) {
            self.s = self.s0;
        }
        if matches!(self.sys, System::Duffing) && self.s[2] > std::f64::consts::TAU {
            self.s[2] -= std::f64::consts::TAU;
        }
    }
}

impl Kernel for Chaos {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let hz = fin(inp[0][i], 0.0, 8000.0);
            let k = fin(inp[1][i], 0.0, 1.0) as f64;
            // Level meter and dc blocker have to be slower than the motion,
            // or weather at LFO rates would be taken for an offset.
            let slow = 1.0 / ((2.0 / hz.max(0.01)).max(0.3) * self.sr);
            let block = 1.0 - (1.2 * hz).min(60.0) / self.sr;
            let force = bi(inp[2][i], 4.0) as f64;
            if self.rho.0 != k {
                self.rho = (k, lorenz_rho(k));
            }
            let rho = self.rho.1;
            let cycles = (hz / self.sr) as f64;
            // Forty steps a cycle keep the integrator accurate.
            let steps = ((cycles * 40.0).ceil() as usize).clamp(1, 16);
            let h = cycles * self.sys.period(k) / steps as f64;
            for _ in 0..steps {
                self.step(h, k, force);
            }
            let (x, y) = self.sys.output(self.s, k, rho);
            for (c, v) in [x as f32, y as f32].into_iter().enumerate() {
                let (px, py) = self.dc[c];
                let v = bi(v, 8.0);
                let y = v - px + block * py;
                self.dc[c] = (v, if y.abs() > 1e-15 { y } else { 0.0 });
                self.power[c] += (y * y - self.power[c]) * slow;
                let g = LEVEL / self.power[c].max(0.01).sqrt();
                out[c][i] = (y * g).clamp(-2.0, 2.0);
                self.last[c] = out[c][i];
            }
        }
    }
    fn reset(&mut self) {
        self.s = self.s0;
        self.power = [0.25; 2];
        self.dc = [(0.0, 0.0); 2];
        self.last = [0.0; 2];
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(2);
        out[..n].copy_from_slice(&self.last[..n]);
        n
    }
}

#[cfg(test)]
mod tests {
    use crate::osc::measure::*;
    use crate::testkit::*;
    use crate::{Config, SamplePool};
    const SR: f32 = 48_000.0;

    /// Energy outside the harmonics of `hz`, relative to all of it.
    fn roughness(x: &[f32]) -> f32 {
        let (_, a) = spectrum(x, SR);
        let e: f32 = a.iter().map(|v| v * v).sum();
        let mut s = a.clone();
        s.sort_by(|a, b| b.total_cmp(a));
        1.0 - s[..60].iter().map(|v| v * v).sum::<f32>() / e
    }

    #[test]
    fn moves_as_far_at_lfo_rate_as_at_audio_rate() {
        for m in 0..4 {
            for hz in [0.2f32, 1.0, 5.0, 110.0] {
                let mut k = make(
                    "chaos",
                    &Config {
                        mode: m,
                        ..Default::default()
                    },
                    SR,
                    &SamplePool::default(),
                );
                let o = run("chaos", k.as_mut(), &[("hz", &[hz])], 48_000 * 24);
                for (c, o) in o.iter().enumerate() {
                    let l = db(rms(&o[480_000..]));
                    assert!(
                        (-16.0..-9.0).contains(&l),
                        "mode {m} at {hz} Hz, output {c}: {l:.1} dB"
                    );
                    assert!(peak(o) < 1.5);
                }
            }
        }
    }

    #[test]
    fn order_to_chaos_at_steady_level() {
        for mode in 0..4 {
            for k in [0.0f32, 0.5, 1.0] {
                let cfg = Config {
                    mode,
                    ..Default::default()
                };
                let mut c = make("chaos", &cfg, SR, &SamplePool::default());
                let o = run(
                    "chaos",
                    c.as_mut(),
                    &[("chaos", &[k]), ("hz", &[220.0])],
                    192_000,
                );
                let x = &o[0][96_000..];
                let (bin, a) = spectrum(x, SR);
                let top = a
                    .iter()
                    .enumerate()
                    .skip(4)
                    .max_by(|p, q| p.1.total_cmp(q.1))
                    .unwrap()
                    .0;
                println!(
                    "mode {mode} chaos {k}: {:.1} / {:.1} dB, strongest {:.0} Hz, roughness {:.2}, peak {:.2}",
                    db(rms(x)),
                    db(rms(&o[1][96_000..])),
                    top as f32 * bin,
                    roughness(x),
                    peak(x)
                );
                assert!((db(rms(x)) + 12.0).abs() < 1.5);
                assert!(mean(x).abs() < 0.01);
            }
        }
    }
}
