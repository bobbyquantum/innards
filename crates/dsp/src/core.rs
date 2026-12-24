//! The basic kernels: delay line, noise, sample reader.

use crate::kernel::{Kernel, KernelDef, MakeCtx, Rng, port};
use crate::math::{clean, hermite};
use crate::sample::Sample;
use crate::simd::F4;
use std::sync::Arc;

pub const DEFS: &[KernelDef] = &[
    KernelDef {
        kind: "delay",
        title: "Delay line",
        group: "time",
        doc: "Plain delay with smooth fractional time, up to 4 s. No feedback of its own: wire one through a z⁻¹.",
        inputs: &[
            port("in", 0.0, -1.0, 1.0, "signal"),
            port("time", 0.25, 0.0, 4.0, "seconds"),
        ],
        outputs: &["out"],
        telemetry: "",
        make: |c, _| Box::new(Delay::new(c)),
    },
    KernelDef {
        kind: "noise",
        title: "Noise",
        group: "oscillator",
        doc: "White and pink noise. Every voice gets its own stream.",
        inputs: &[],
        outputs: &["white", "pink"],
        telemetry: "",
        make: |c, _| Box::new(Noise::new(c.seed ^ (c.lane as u64 + 1).wrapping_mul(0x9e37_79b9), c.sample_rate)),
    },
    KernelDef {
        kind: "sample.read",
        title: "Sample reader",
        group: "sampler",
        doc: "Reads the sample in its config at a position in seconds. Drive it with a phasor or a ramp and you have built a sampler.",
        inputs: &[port("position", 0.0, 0.0, 10.0, "seconds from the start")],
        outputs: &["left", "right", "length"],
        telemetry: "",
        make: |c, cfg| Box::new(Reader { s: cfg.sample.as_ref().and_then(|n| c.samples.get(n)).cloned() }),
    },
];

struct Delay {
    buf: Vec<f32>,
    w: usize,
    sr: f32,
}

impl Delay {
    fn new(c: &MakeCtx) -> Self {
        let n = ((4.0 * c.sample_rate) as usize + 8).next_power_of_two();
        Self {
            buf: vec![0.0; n],
            w: 0,
            sr: c.sample_rate,
        }
    }
}

impl Kernel for Delay {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let mask = self.buf.len() - 1;
        let max = 4.0 * self.sr;
        for s in 0..o[0].len() {
            self.buf[self.w] = clean(i[0][s]);
            let d = i[1][s] * self.sr;
            let d = if d.is_finite() { d.clamp(0.0, max) } else { 0.0 };
            let whole = d as usize;
            let f = d - whole as f32;
            let at = |k: isize| {
                self.buf[(self.w as isize - whole as isize - k) as usize & mask]
            };
            o[0][s] = if whole == 0 {
                at(0) + (at(1) - at(0)) * f
            } else {
                hermite(at(-1), at(0), at(1), at(2), f)
            };
            self.w = (self.w + 1) & mask;
        }
    }
    fn reset(&mut self) {
        self.buf.fill(0.0);
    }
}

/// Taps of the filter that makes white noise between its frames.
const SPAN: usize = 32;

/// White noise is as wide as the sample rate allows. So that its audible part
/// is as loud at 96 kHz as at 48, it is thrown there for every second frame
/// and filled in between: louder noise instead would change what `s&h` makes
/// of it. Pink noise is alike at any rate as it is.
struct Noise {
    seed: u64,
    rng: Rng,
    b: [f32; 7],
    /// Frames per throw, and the one we are in.
    every: usize,
    at: usize,
    /// The last throws, twice, so that they can be read in a row.
    thrown: [f32; 2 * SPAN],
    newest: usize,
    /// One row of taps for each frame of a throw.
    between: Vec<[f32; SPAN]>,
}

impl Noise {
    fn new(seed: u64, sr: f32) -> Self {
        let every = ((sr / 44_100.0) as usize).clamp(1, 8);
        let row = |k: usize| -> [f32; SPAN] {
            let half = SPAN as f64 / 2.0;
            std::array::from_fn(|i| {
                let t = i as f64 - half + k as f64 / every as f64;
                crate::osc::blep::windowed_sinc(t, half, 0.5, 6.0) as f32
            })
        };
        Self {
            seed,
            rng: Rng::new(seed),
            b: [0.0; 7],
            every,
            at: 0,
            thrown: [0.0; 2 * SPAN],
            newest: 0,
            between: (0..every).map(row).collect(),
        }
    }

    /// `w` is new white noise at the full rate, of which every nth counts.
    #[inline(always)]
    fn white(&mut self, w: f32) -> f32 {
        if self.every == 1 {
            return w;
        }
        if self.at == 0 {
            self.newest = (self.newest + SPAN - 1) % SPAN;
            self.thrown[self.newest] = w;
            self.thrown[self.newest + SPAN] = w;
        }
        let taps = &self.between[self.at];
        self.at = (self.at + 1) % self.every;
        let thrown = self.thrown[self.newest..].chunks_exact(4);
        taps.chunks_exact(4).zip(thrown).fold(F4::ZERO, |sum, (a, b)| sum + F4::load(a) * F4::load(b)).sum()
    }
}

impl Kernel for Noise {
    fn process(&mut self, _: &[&[f32]], o: &mut [&mut [f32]]) {
        let (white, pink) = o.split_at_mut(1);
        for (wo, po) in white[0].iter_mut().zip(pink[0].iter_mut()) {
            let w = self.rng.bipolar();
            // Paul Kellet's pinking filter.
            let b = &mut self.b;
            b[0] = 0.998_86 * b[0] + w * 0.055_517_9;
            b[1] = 0.993_32 * b[1] + w * 0.075_075_9;
            b[2] = 0.969 * b[2] + w * 0.153_852;
            b[3] = 0.8665 * b[3] + w * 0.310_485_6;
            b[4] = 0.55 * b[4] + w * 0.532_952_2;
            b[5] = -0.7616 * b[5] - w * 0.016_898;
            let p = b.iter().sum::<f32>() + w * 0.5362;
            b[6] = w * 0.115_926;
            *wo = self.white(w);
            *po = p * 0.18;
        }
    }
    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.b = [0.0; 7];
        self.at = 0;
        self.thrown = [0.0; 2 * SPAN];
        self.newest = 0;
    }
}

struct Reader {
    s: Option<Arc<Sample>>,
}

impl Kernel for Reader {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let Some(s) = &self.s else {
            o.iter_mut().for_each(|c| c.fill(0.0));
            return;
        };
        let secs = s.seconds();
        for f in 0..i[0].len() {
            let p = i[0][f] * s.sample_rate;
            o[2][f] = secs;
            if !(p >= 0.0 && p < s.len() as f32) {
                o[0][f] = 0.0;
                o[1][f] = 0.0;
                continue;
            }
            let k = p as usize;
            let t = p - k as f32;
            let rd = |c: &[f32]| {
                let g = |j: isize| c.get((k as isize + j).max(0) as usize).copied().unwrap_or(0.0);
                hermite(g(-1), g(0), g(1), g(2), t)
            };
            o[0][f] = clean(rd(s.left()));
            o[1][f] = clean(rd(s.right()));
        }
    }
    fn reset(&mut self) {}
}

#[cfg(test)]
mod tests {
    use crate::osc::measure::db;
    use crate::testkit::*;
    use crate::{Config, SamplePool};

    #[test]
    fn delay_is_on_time() {
        let mut k = make("delay", &Config::default(), 48_000.0, &SamplePool::default());
        let mut imp = vec![0.0; 2000];
        imp[10] = 1.0;
        let out = run("delay", k.as_mut(), &[("in", &imp), ("time", &[0.01])], 2000);
        let at = out[0].iter().position(|x| *x > 0.9).unwrap();
        assert_eq!(at, 490);
    }

    /// Level of a kernel between two frequencies, at a sample rate.
    fn band(kind: &str, set: &[(&str, &[f32])], out: usize, (lo, hi): (f32, f32), sr: f32) -> f32 {
        let n = (4.0 * sr) as usize;
        let mut k = make(kind, &Config::default(), sr, &SamplePool::default());
        let x = run(kind, k.as_mut(), set, n).swap_remove(out);
        let (bin, all) = spectrum(&x[n / 4..], sr);
        all[(lo / bin) as usize..(hi / bin) as usize].iter().map(|v| v * v).sum::<f32>().sqrt()
    }

    #[test]
    fn noise_is_as_loud_at_every_sample_rate() {
        // Kernel, inputs, output.
        type Case<'a> = (&'a str, &'a [(&'a str, &'a [f32])], usize);
        let half: &[f32] = &[0.5];
        let one: &[f32] = &[1.0];
        let zero: &[f32] = &[0.0];
        let all: [Case; 4] = [
            ("noise", &[], 0),
            ("noise", &[], 1),
            ("tape", &[("hiss", one), ("age", half), ("mix", one)], 0),
            ("vinyl", &[("noise", one), ("rumble", one), ("crackle", zero), ("scratch", zero), ("mix", one)], 0),
        ];
        for (kind, set, out) in all {
            for about in [(200.0, 800.0), (3000.0, 9000.0)] {
                let want = band(kind, set, out, about, 48_000.0);
                for sr in [44_100.0, 88_200.0, 96_000.0, 192_000.0] {
                    let off = db(band(kind, set, out, about, sr) / want);
                    println!("{kind} {out} {about:?} at {sr}: {off:+.2} dB");
                    assert!(off.abs() < 0.8, "{kind} {out} at {sr}: {off} dB");
                }
            }
        }
    }

    #[test]
    fn noise_picked_at_random_stays_in_its_range() {
        for sr in [48_000.0, 96_000.0, 192_000.0] {
            let mut k = make("noise", &Config::default(), sr, &SamplePool::default());
            let x = run("noise", k.as_mut(), &[], 200_000).swap_remove(0);
            // Even throws of ±1 have an rms of 1/√3.
            let level = rms(&x[1000..]);
            assert!((level * 3f32.sqrt() - 1.0).abs() < 0.03, "{sr}: {level}");
        }
    }
}
