//! The basic kernels: delay line, noise, sample reader.

use crate::kernel::{Kernel, KernelDef, MakeCtx, Rng, port};
use crate::math::{clean, hermite};
use crate::sample::Sample;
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
        make: |c, _| Box::new(Noise::new(c.seed ^ (c.lane as u64 + 1).wrapping_mul(0x9e37_79b9))),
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

struct Noise {
    seed: u64,
    rng: Rng,
    b: [f32; 7],
}

impl Noise {
    fn new(seed: u64) -> Self {
        Self {
            seed,
            rng: Rng::new(seed),
            b: [0.0; 7],
        }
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
            *wo = w;
            *po = p * 0.18;
        }
    }
    fn reset(&mut self) {
        *self = Self::new(self.seed);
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
}
