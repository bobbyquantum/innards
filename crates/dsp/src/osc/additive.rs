//! A bank of up to 64 sine partials.

use super::LEVEL;
use super::util::{fin, hash, lane_seed, sine};
use crate::kernel::{Kernel, KernelDef, MakeCtx, port};
use crate::math::{exp2, sin2pi};

const N: usize = 64;
/// Frames between updates of the partial levels, which are ramped.
const HOP: usize = 16;

pub const DEF: KernelDef = KernelDef {
    kind: "additive",
    title: "Additive",
    group: "oscillator",
    doc: "Up to 64 sine partials shaped as a group: slope, odd/even balance, stretched tuning, and a comb that carves moving notches. Loudness stays constant.",
    inputs: &[
        port("hz", 220.0, 20.0, 4000.0, "frequency of the first partial"),
        port("partials", 32.0, 1.0, 64.0, "how many partials; fractions fade the last one in"),
        port("tilt", -6.0, -24.0, 3.0, "slope in dB per octave: −6 saw-like, −12 mellow"),
        port("odd even", 0.0, -1.0, 1.0, "−1 only odd partials (hollow), 1 only even (octave up)"),
        port("stretch", 0.0, -0.2, 1.0, "spreads the partials apart: 0 harmonic, 0.2 piano wire, 1 bell"),
        port("comb", 0.0, 0.0, 1.0, "depth of the notches"),
        port("comb width", 5.0, 2.0, 24.0, "partials from notch to notch"),
        port("comb phase", 0.0, 0.0, 1.0, "slides the notches; ramp it for a phaser-like sweep"),
        port("shimmer", 0.0, 0.0, 1.0, "every partial breathes at its own pace"),
        port("spread", 0.5, 0.0, 1.0, "stereo width: partials alternate sides"),
    ],
    outputs: &["left", "right"],
    telemetry: "amplitude of each partial",
    make: |c, _| Box::new(Additive::new(c)),
};

struct Additive {
    sr: f32,
    seed: u64,
    p: [f32; N],
    p0: [f32; N],
    ratio: [f32; N],
    al: [f32; N],
    ar: [f32; N],
    dl: [f32; N],
    dr: [f32; N],
    /// Shimmer phases (cycles) and speeds.
    slow: [f32; N],
    pace: [f32; N],
    log: [f32; N],
    count: usize,
    /// Partials that are sounding or fading, in eights.
    active: usize,
    fresh: bool,
}

impl Additive {
    fn new(c: &MakeCtx) -> Self {
        let seed = lane_seed(c);
        // Spread phases quadratically: same spectrum, far lower peaks.
        let p0 = std::array::from_fn(|k| {
            let k = k as f32;
            (k * k * 0.5 / N as f32 * 1.3 + 0.1 * hash(seed, k as i64) * (k / 64.0) + 1.0).fract()
        });
        Self {
            sr: c.sample_rate,
            seed,
            p: p0,
            p0,
            ratio: std::array::from_fn(|k| (k + 1) as f32),
            al: [0.0; N],
            ar: [0.0; N],
            dl: [0.0; N],
            dr: [0.0; N],
            slow: std::array::from_fn(|k| hash(seed ^ 77, k as i64) * 0.5 + 0.5),
            pace: std::array::from_fn(|k| 0.25 + 0.9 * (hash(seed ^ 78, k as i64) * 0.5 + 0.5)),
            log: std::array::from_fn(|k| ((k + 1) as f32).log2()),
            count: 0,
            active: N,
            fresh: true,
        }
    }

    /// New partial levels from the ports, reached after `HOP` frames.
    fn control(&mut self, inp: &[&[f32]], i: usize) {
        let v = |k: usize, lo: f32, hi: f32| fin(inp[k][i], lo, hi);
        let f0 = v(0, 0.0, 20_000.0) / self.sr;
        let count = v(1, 0.0, N as f32);
        let tilt = v(2, -96.0, 24.0) * 0.166_096_4;
        let balance = v(3, -1.0, 1.0);
        let (odd, even) = ((1.0 - balance).min(1.0), (1.0 + balance).min(1.0));
        let stretch = v(4, -0.2, 1.0);
        let b = stretch * stretch.abs() * 0.02;
        let depth = v(5, 0.0, 1.0);
        let width = 1.0 / v(6, 1.0, 256.0);
        let slide = v(7, -1e4, 1e4);
        let slide = slide - slide.floor();
        let (shimmer, spread) = (v(8, 0.0, 1.0), v(9, 0.0, 1.0));
        let step = HOP as f32 / self.sr;
        let mut amp = [0.0f32; N];
        let mut power = 0.0f32;
        for k in 0..N {
            let h = (k + 1) as f32;
            self.ratio[k] = h * (1.0 + b * (h * h - 1.0)).max(0.05).sqrt();
            let s = self.slow[k] + self.pace[k] * step;
            self.slow[k] = s - s.floor();
            let x = 0.5 + 0.5 * sin2pi(h * width + slide + 0.25);
            let notch = 1.0 - depth * x * x;
            let breathe = 1.0 + shimmer * 0.9 * sin2pi(self.slow[k]);
            // Silent before Nyquist, faded over the last few kHz.
            let room = ((0.47 - f0 * self.ratio[k]) * 12.0).clamp(0.0, 1.0);
            let a = exp2(self.log[k] * tilt)
                * (count - k as f32).clamp(0.0, 1.0)
                * if k % 2 == 0 { odd } else { even }
                * notch
                * breathe
                * room;
            amp[k] = a;
            power += a * a;
        }
        let g = LEVEL * 1.414_2 / power.max(1e-9).sqrt() * (power * 1e4).min(1.0);
        let ramp = if self.fresh { 0.0 } else { 1.0 / HOP as f32 };
        for k in 0..N {
            // The fundamental stays in the middle.
            let side = if k % 2 == 0 { spread } else { -spread } * (k.min(6) as f32 / 6.0);
            let l = amp[k] * g * (1.0 - side).sqrt();
            let r = amp[k] * g * (1.0 + side).sqrt();
            if self.fresh {
                self.al[k] = l;
                self.ar[k] = r;
            }
            self.dl[k] = (l - self.al[k]) * ramp;
            self.dr[k] = (r - self.ar[k]) * ramp;
        }
        self.fresh = false;
        let last = (0..N).rev().find(|k| amp[*k] > 0.0 || self.al[*k] + self.ar[*k] > 1e-7);
        self.active = (last.map_or(0, |k| k + 1)).next_multiple_of(8);
    }
}

impl Kernel for Additive {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let k_sr = 1.0 / self.sr;
        for i in 0..out[0].len() {
            if self.count == 0 {
                self.control(inp, i);
                self.count = HOP;
            }
            self.count -= 1;
            let f = fin(inp[0][i], 0.0, 20_000.0) * k_sr;
            // Eight running sums let the compiler use vector lanes.
            let (mut l, mut r) = ([0.0f32; 8], [0.0f32; 8]);
            for c in (0..self.active).step_by(8) {
                for j in 0..8 {
                    let k = c + j;
                    let s = sine(self.p[k]);
                    let p = self.p[k] + (f * self.ratio[k]).min(0.5);
                    self.p[k] = p - (p >= 1.0) as u8 as f32;
                    self.al[k] += self.dl[k];
                    self.ar[k] += self.dr[k];
                    l[j] += s * self.al[k];
                    r[j] += s * self.ar[k];
                }
            }
            out[0][i] = l.iter().sum();
            out[1][i] = r.iter().sum();
        }
    }

    fn reset(&mut self) {
        self.p = self.p0;
        self.slow = std::array::from_fn(|k| hash(self.seed ^ 77, k as i64) * 0.5 + 0.5);
        self.count = 0;
        self.fresh = true;
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(N);
        for k in 0..n {
            out[k] = self.al[k].max(self.ar[k]);
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use crate::osc::measure::*;
    use crate::testkit::*;
    use crate::{Config, SamplePool};
    const SR: f32 = 48_000.0;

    fn add(inputs: &[(&str, &[f32])], n: usize) -> Vec<Vec<f32>> {
        let mut k = make("additive", &Config::default(), SR, &SamplePool::default());
        run("additive", k.as_mut(), inputs, n)
    }

    #[test]
    fn spectrum_follows_the_ports() {
        let o = add(&[("hz", &[200.0]), ("spread", &[0.0])], 40_000);
        let t = |n: f32| db(tone(&o[0][1000..], 200.0 * n, SR));
        assert!((t(1.0) - t(2.0) - 6.02).abs() < 0.2, "{} {}", t(1.0), t(2.0));
        assert!((t(1.0) - t(8.0) - 18.06).abs() < 0.2);
        assert!(alias_db(&o[0][1000..], 200.0, SR) < -85.0);
        let o = add(&[("hz", &[200.0]), ("odd even", &[-1.0]), ("spread", &[0.0])], 40_000);
        assert!(tone(&o[0][1000..], 400.0, SR) < 1e-4);
        let o = add(&[("hz", &[200.0]), ("comb", &[1.0]), ("comb width", &[4.0])], 40_000);
        assert!(db(tone(&o[0][1000..], 800.0, SR)) < -70.0);
    }

    #[test]
    fn loud_enough_anywhere_and_never_past_nyquist() {
        for (hz, tilt) in [(40.0f32, -3.0f32), (200.0, 0.0), (3000.0, -6.0), (200.0, -24.0)] {
            let o = add(&[("hz", &[hz]), ("tilt", &[tilt]), ("partials", &[64.0]), ("spread", &[0.0])], 40_000);
            let l = db(rms(&o[0][1000..]));
            println!("{hz} {tilt}: {l:.1} dB peak {:.2}", peak(&o[0]));
            assert!((l + 12.0).abs() < 0.5);
            assert!(alias_db(&o[0][1000..], hz, SR) < -80.0);
        }
        // Moving everything at once stays free of jumps.
        let n = 48_000;
        let s = sine(5.0, 1.0, SR, n);
        let part: Vec<f32> = s.iter().map(|x| 32.0 + 30.0 * x).collect();
        let o = add(&[("hz", &[80.0]), ("partials", &part), ("odd even", &s), ("tilt", &[-12.0])], n);
        assert!(max_step(&o[0]) < 0.06, "{}", max_step(&o[0]));
    }
}
