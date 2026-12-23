//! A bank of up to 64 sine partials.

use super::LEVEL;
use super::util::{fin, hash, lane_seed, sine};
use crate::kernel::{Kernel, KernelDef, MakeCtx, port};
use crate::math::exp2;

const N: usize = 64;
/// Partials in groups the compiler can vectorise.
type Bank = [[f32; 8]; N / 8];
/// Frames between updates of the partial levels, which are ramped.
const HOP: usize = 32;

pub const DEF: KernelDef = KernelDef {
    kind: "additive",
    title: "Additive",
    group: "oscillator",
    doc: "Up to 64 sine partials shaped as a group: slope, odd/even balance, stretched tuning, and a comb that carves moving notches. Loudness stays constant.",
    inputs: &[
        port("hz", 220.0, 20.0, 4000.0, "frequency of the first partial"),
        port(
            "partials",
            32.0,
            1.0,
            64.0,
            "how many partials; fractions fade the last one in",
        ),
        port(
            "tilt",
            -6.0,
            -24.0,
            3.0,
            "slope in dB per octave: −6 saw-like, −12 mellow",
        ),
        port(
            "odd even",
            0.0,
            -1.0,
            1.0,
            "−1 only odd partials (hollow), 1 only even (octave up)",
        ),
        port(
            "stretch",
            0.0,
            -0.2,
            1.0,
            "spreads the partials apart: 0 harmonic, 0.2 piano wire, 1 bell",
        ),
        port("comb", 0.0, 0.0, 1.0, "depth of the notches"),
        port("comb width", 5.0, 2.0, 24.0, "partials from notch to notch"),
        port(
            "comb phase",
            0.0,
            0.0,
            1.0,
            "slides the notches; ramp it for a phaser-like sweep",
        ),
        port(
            "shimmer",
            0.0,
            0.0,
            1.0,
            "every partial breathes at its own pace",
        ),
        port(
            "spread",
            0.5,
            0.0,
            1.0,
            "stereo width: partials alternate sides",
        ),
    ],
    outputs: &["left", "right"],
    telemetry: "amplitude of each partial",
    make: |c, _| Box::new(Additive::new(c)),
};

struct Additive {
    sr: f32,
    seed: u64,
    p: Bank,
    p0: Bank,
    ratio: Bank,
    al: Bank,
    ar: Bank,
    dl: Bank,
    dr: Bank,
    pan_l: Bank,
    pan_r: Bank,
    /// Stretch and spread that `ratio` and the pans were made for.
    shape: (f32, f32),
    /// Shimmer phases (cycles) and speeds.
    slow: Bank,
    pace: Bank,
    log: Bank,
    count: usize,
    /// Groups with partials that are sounding or fading.
    active: usize,
    fresh: bool,
}

fn bank(f: impl Fn(usize) -> f32) -> Bank {
    std::array::from_fn(|c| std::array::from_fn(|j| f(c * 8 + j)))
}

impl Additive {
    fn new(c: &MakeCtx) -> Self {
        let seed = lane_seed(c);
        // Spread phases quadratically: same spectrum, far lower peaks.
        let p0 = bank(|k| {
            let k = k as f32;
            (k * k * 0.5 / N as f32 * 1.3 + 0.1 * hash(seed, k as i64) * (k / 64.0) + 1.0).fract()
        });
        Self {
            sr: c.sample_rate,
            seed,
            p: p0,
            p0,
            ratio: bank(|k| (k + 1) as f32),
            al: [[0.0; 8]; N / 8],
            ar: [[0.0; 8]; N / 8],
            dl: [[0.0; 8]; N / 8],
            dr: [[0.0; 8]; N / 8],
            pan_l: [[1.0; 8]; N / 8],
            pan_r: [[1.0; 8]; N / 8],
            shape: (0.0, 0.0),
            slow: bank(|k| hash(seed ^ 77, k as i64) * 0.5 + 0.5),
            pace: bank(|k| 0.25 + 0.9 * (hash(seed ^ 78, k as i64) * 0.5 + 0.5)),
            log: bank(|k| ((k + 1) as f32).log2()),
            count: 0,
            active: 0,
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
        if self.shape != (b, spread) {
            self.shape = (b, spread);
            self.ratio = bank(|k| {
                let h = (k + 1) as f32;
                h * (1.0 + b * (h * h - 1.0)).max(0.05).sqrt()
            });
            // Alternating sides; the lowest partials stay near the middle.
            let side = |k: usize| spread * (k.min(6) as f32 / 6.0) * [1.0, -1.0][k % 2];
            self.pan_l = bank(|k| (1.0 - side(k)).sqrt());
            self.pan_r = bank(|k| (1.0 + side(k)).sqrt());
        }
        let live = (count.ceil() as usize).div_ceil(8);
        let mut amp = [[0.0f32; 8]; N / 8];
        let mut power = [0.0f32; 8];
        for c in 0..live {
            for j in 0..8 {
                let h = (c * 8 + j + 1) as f32;
                let s = self.slow[c][j] + self.pace[c][j] * step;
                self.slow[c][j] = s - s.floor();
                let x = 0.5 + 0.5 * sine(h * width + slide + 0.25);
                let notch = 1.0 - depth * x * x;
                let breathe = 1.0 + shimmer * 0.9 * sine(self.slow[c][j]);
                // Silent before Nyquist, faded over the last few kHz.
                let room = ((0.47 - f0 * self.ratio[c][j]) * 12.0).clamp(0.0, 1.0);
                let whole = (count + 1.0 - h).clamp(0.0, 1.0);
                let a = exp2(self.log[c][j] * tilt)
                    * whole
                    * [odd, even][j % 2]
                    * notch
                    * breathe
                    * room;
                amp[c][j] = a;
                power[j] += a * a;
            }
        }
        let power: f32 = power.iter().sum();
        let g = LEVEL * 1.414_2 / power.max(1e-9).sqrt() * (power * 1e4).min(1.0);
        if self.fresh {
            for c in 0..N / 8 {
                for j in 0..8 {
                    self.al[c][j] = amp[c][j] * g * self.pan_l[c][j];
                    self.ar[c][j] = amp[c][j] * g * self.pan_r[c][j];
                }
            }
            self.fresh = false;
        }
        // Groups that were sounding fade out even if they are no longer wanted.
        let ramp = 1.0 / HOP as f32;
        let busy = live.max(self.active);
        for c in 0..busy {
            for j in 0..8 {
                self.dl[c][j] = (amp[c][j] * g * self.pan_l[c][j] - self.al[c][j]) * ramp;
                self.dr[c][j] = (amp[c][j] * g * self.pan_r[c][j] - self.ar[c][j]) * ramp;
            }
        }
        self.active = busy;
        if live < busy
            && self.al[busy - 1]
                .iter()
                .chain(&self.ar[busy - 1])
                .all(|a| a.abs() < 1e-6)
        {
            self.al[busy - 1] = [0.0; 8];
            self.ar[busy - 1] = [0.0; 8];
            self.active -= 1;
        }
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
            for c in 0..self.active {
                let p = &mut self.p[c];
                let (al, ar) = (&mut self.al[c], &mut self.ar[c]);
                let (dl, dr, ratio) = (&self.dl[c], &self.dr[c], &self.ratio[c]);
                for j in 0..8 {
                    let s = sine(p[j]);
                    let q = p[j] + (f * ratio[j]).min(0.5);
                    p[j] = q - if q >= 1.0 { 1.0 } else { 0.0 };
                    al[j] += dl[j];
                    ar[j] += dr[j];
                    l[j] += s * al[j];
                    r[j] += s * ar[j];
                }
            }
            out[0][i] = l.iter().sum();
            out[1][i] = r.iter().sum();
        }
    }

    fn reset(&mut self) {
        self.p = self.p0;
        self.slow = bank(|k| hash(self.seed ^ 77, k as i64) * 0.5 + 0.5);
        self.count = 0;
        self.fresh = true;
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(N);
        for k in 0..n {
            out[k] = self.al[k / 8][k % 8].max(self.ar[k / 8][k % 8]);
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
        assert!(
            (t(1.0) - t(2.0) - 6.02).abs() < 0.2,
            "{} {}",
            t(1.0),
            t(2.0)
        );
        assert!((t(1.0) - t(8.0) - 18.06).abs() < 0.2);
        assert!(alias_db(&o[0][1000..], 200.0, SR) < -85.0);
        let o = add(
            &[("hz", &[200.0]), ("odd even", &[-1.0]), ("spread", &[0.0])],
            40_000,
        );
        assert!(tone(&o[0][1000..], 400.0, SR) < 1e-4);
        let o = add(
            &[("hz", &[200.0]), ("comb", &[1.0]), ("comb width", &[4.0])],
            40_000,
        );
        assert!(db(tone(&o[0][1000..], 800.0, SR)) < -70.0);
    }

    #[test]
    fn loud_enough_anywhere_and_never_past_nyquist() {
        for (hz, tilt) in [
            (40.0f32, -3.0f32),
            (200.0, 0.0),
            (3000.0, -6.0),
            (200.0, -24.0),
        ] {
            let o = add(
                &[
                    ("hz", &[hz]),
                    ("tilt", &[tilt]),
                    ("partials", &[64.0]),
                    ("spread", &[0.0]),
                ],
                40_000,
            );
            let l = db(rms(&o[0][1000..]));
            println!("{hz} {tilt}: {l:.1} dB peak {:.2}", peak(&o[0]));
            assert!((l + 12.0).abs() < 0.5);
            assert!(alias_db(&o[0][1000..], hz, SR) < -80.0);
        }
        // Moving everything at once stays free of jumps.
        let n = 48_000;
        let s = sine(5.0, 1.0, SR, n);
        let part: Vec<f32> = s.iter().map(|x| 32.0 + 30.0 * x).collect();
        let o = add(
            &[
                ("hz", &[80.0]),
                ("partials", &part),
                ("odd even", &s),
                ("tilt", &[-12.0]),
            ],
            n,
        );
        assert!(max_step(&o[0]) < 0.06, "{}", max_step(&o[0]));
    }
}
