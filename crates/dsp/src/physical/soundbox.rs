//! What strings are tied to: a guitar's box, a banjo's skin, a dobro's cone.
//!
//! A wooden box is a few strong resonances that belong to it like a face
//! (the air in the sound hole, top and back moving together, the top moving
//! in halves), and above them hundreds that nobody could name, closer and
//! closer together. The first are listed below, the others are dealt out by
//! chance, once per model. Every note is louder or softer, longer or shorter
//! depending on where its overtones fall among them.

use super::modes::{Modes, Spread, fall};
use crate::kernel::{Kernel, KernelDef, MakeCtx, port};
use crate::osc::util::{bi, fin, hash};

pub const DEF: KernelDef = KernelDef {
    kind: "soundbox",
    title: "Soundbox",
    group: "physical",
    doc: "The body strings are tied to, as 48 resonances: feed it strings (or knock on it) through `in`. `model`: 0 big flat-top guitar, 1 small old guitar, 2 banjo skin, 3 metal cone, 4 double bass.",
    inputs: &[
        port("in", 0.0, -1.0, 1.0, "what shakes the bridge"),
        port("model", 0.0, 0.0, 4.0, "0 flat-top, 1 parlour, 2 banjo, 3 cone, 4 double bass"),
        port("size", 1.0, 0.5, 2.0, "bigger is deeper"),
        port("ring", 1.0, 0.25, 4.0, "how long the body itself rings"),
        port("width", 0.5, 0.0, 1.0, "two microphones, further and further apart"),
    ],
    outputs: &["left", "right"],
    telemetry: "amplitude of each of the 48 resonances, low to high",
    make: |c, _| Box::new(Soundbox::new(c)),
};

const GROUPS: usize = 6;
const N: usize = GROUPS * 8;

struct Model {
    /// (Hz, sharpness Q, level in dB; a minus sign on Q turns it round).
    face: &'static [(f32, f32, f32)],
    /// Level of the crowd above, dB at Hz, straight lines in between.
    crowd: &'static [(f32, f32)],
    /// Q of the crowd where it starts and at the top.
    q: [f32; 2],
    /// How far chance moves a level, dB.
    rough: f32,
}

const MODELS: [Model; 5] = [
    // A dreadnought: air near 100 Hz, top near 200, back just above.
    Model {
        face: &[
            (101.0, 8.0, 5.0),
            (196.0, -13.0, 5.0),
            (238.0, 18.0, 0.5),
            (289.0, -14.0, -4.0),
            (379.0, 18.0, -1.0),
            (452.0, -18.0, -3.5),
            (531.0, 22.0, -3.5),
            (612.0, -24.0, -5.0),
        ],
        crowd: &[(690.0, -5.5), (1000.0, -7.0), (1800.0, -10.0), (2800.0, -10.0), (4500.0, -10.5), (7000.0, -14.0), (10_000.0, -21.0)],
        q: [24.0, 8.0],
        rough: 3.0,
    },
    // A small-bodied guitar from the attic: little below, a voice in the middle.
    Model {
        face: &[
            (128.0, 8.0, -1.0),
            (236.0, -12.0, 3.5),
            (301.0, 15.0, 0.0),
            (418.0, -16.0, 2.0),
            (507.0, 18.0, 0.0),
            (640.0, -18.0, -1.0),
        ],
        crowd: &[(740.0, -3.0), (1100.0, -5.0), (1900.0, -8.0), (3000.0, -10.5), (4500.0, -14.0), (7000.0, -21.0), (10_000.0, -30.0)],
        q: [20.0, 7.0],
        rough: 3.5,
    },
    // Calfskin on a hoop: nothing below 200 Hz, everything above at once.
    Model {
        face: &[(238.0, 6.0, -7.0), (318.0, -9.0, -1.0), (452.0, 11.0, 1.5), (583.0, -12.0, 0.0), (702.0, 13.0, 2.0), (846.0, -14.0, 0.5)],
        crowd: &[(960.0, 0.0), (1500.0, -1.0), (2600.0, -2.0), (3800.0, -5.0), (5500.0, -9.0), (8000.0, -15.0), (10_000.0, -21.0)],
        q: [14.0, 7.0],
        rough: 2.5,
    },
    // Spun aluminium under a grille: nasal, loud, singing by itself.
    Model {
        face: &[(148.0, 6.0, -5.0), (262.0, -12.0, -2.0), (431.0, 16.0, 2.0), (598.0, -20.0, 1.0), (842.0, 24.0, 3.0)],
        crowd: &[(1010.0, 2.0), (1500.0, 1.5), (2300.0, -1.5), (3400.0, -4.0), (5000.0, -8.0), (7500.0, -15.0), (10_000.0, -23.0)],
        q: [28.0, 10.0],
        rough: 3.5,
    },
    // A three-quarter double bass: air near 60 Hz, the top near 100, and thin
    // plates as large as a door that have little to say above 1 kHz.
    Model {
        face: &[
            // The loudest where both microphones hear nearly the same.
            (98.0, 7.0, 2.5),
            (187.0, -13.0, -2.0),
            (283.0, -15.0, -5.0),
            (61.0, 5.0, 1.0),
            (121.0, -10.0, -1.0),
            (346.0, 16.0, -4.5),
            (154.0, 12.0, 0.5),
            (229.0, 14.0, -2.5),
        ],
        crowd: &[(410.0, -7.0), (640.0, -9.0), (1000.0, -13.0), (1700.0, -19.0), (2800.0, -24.0), (5000.0, -33.0), (10_000.0, -50.0)],
        q: [15.0, 7.0],
        rough: 3.0,
    },
];

fn along(line: &[(f32, f32)], hz: f32) -> f32 {
    let next = line.iter().position(|p| p.0 >= hz).unwrap_or(line.len() - 1).max(1);
    let (a, b) = (line[next - 1], line[next]);
    a.1 + (b.1 - a.1) * (hz / a.0).ln() / (b.0 / a.0).ln()
}

/// (Hz, Q, gain) of every resonance of a model.
fn resonances(m: &Model) -> [(f32, f32, f32); N] {
    let crowd = N - m.face.len();
    let (from, to) = (m.crowd[0].0, m.crowd[m.crowd.len() - 1].0);
    std::array::from_fn(|k| {
        let (hz, q, db, sign) = match m.face.get(k) {
            Some(&(hz, q, db)) => (hz, q.abs(), db, q.signum()),
            None => {
                let i = (k - m.face.len()) as f32;
                let t = (i + 0.7 * hash(7, k as i64)) / (crowd - 1) as f32;
                let hz = from * (to / from).powf(t.clamp(0.0, 1.0));
                let q = m.q[0] * (m.q[1] / m.q[0]).powf(t.clamp(0.0, 1.0));
                // Neighbours pull in opposite directions, or every gap
                // between two of them would be a hole.
                (hz, q, along(m.crowd, hz) + m.rough * hash(11, k as i64), if k % 2 == 0 { 1.0 } else { -1.0 })
            }
        };
        (hz, q, sign * 10f32.powf(db / 20.0))
    })
}

struct Soundbox {
    sr: f32,
    modes: Modes<GROUPS>,
    spread: Spread,
    /// model, size, ring in use.
    built: [f32; 3],
    quiet: u32,
}

impl Soundbox {
    fn new(c: &MakeCtx) -> Self {
        let mut s = Self { sr: c.sample_rate, modes: Modes::new(), spread: Spread::new(), built: [0.0; 3], quiet: u32::MAX };
        s.build([0.0, 1.0, 1.0]);
        s
    }

    fn build(&mut self, to: [f32; 3]) {
        self.built = to;
        let [model, size, ring] = to;
        for (k, (hz, q, gain)) in resonances(&MODELS[model as usize]).into_iter().enumerate() {
            let (g, j) = (k / 8, k % 8);
            let hz = hz / size;
            // T60 of a resonance is 6.9·Q / (π·f).
            let f = fall(2.2 * q * ring / hz, self.sr);
            self.modes.freq[g][j] = hz / self.sr;
            self.modes.fall[g][j] = f;
            self.modes.gain[g][j] = gain * 2.0 * (1.0 - f.exp2()) / ring.sqrt();
        }
        self.modes.tune(1.0);
    }
}

impl Kernel for Soundbox {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let to = [fin(inp[1][0], 0.0, 4.0).round(), fin(inp[2][0], 0.5, 2.0), fin(inp[3][0], 0.25, 4.0)];
        if to.iter().zip(&self.built).any(|(a, b)| (a - b).abs() > 1e-4) {
            self.build(to);
        }
        self.spread.set(fin(inp[4][0], 0.0, 1.0));
        let [left, right, ..] = out else { return };
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let x = bi(inp[0][i], 16.0);
            if x.abs() > 1e-9 {
                self.quiet = 0;
            } else if self.quiet > self.sr as u32 {
                (*l, *r) = (0.0, 0.0);
                continue;
            } else {
                self.quiet += 1;
                if self.quiet > self.sr as u32 {
                    self.modes.clear();
                }
            }
            let (im, re) = self.modes.tick(x, 1.0);
            // The resonances answer with their velocity; what each microphone
            // hears of one is turned a little in phase.
            (*l, *r) = self.spread.mix(&re, &im);
        }
    }

    fn reset(&mut self) {
        self.modes.clear();
        self.quiet = u32::MAX;
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let m = &self.modes;
        let all = m.re.iter().flatten().zip(m.im.iter().flatten());
        out.iter_mut().zip(all).map(|(o, (a, b))| *o = a.hypot(*b)).count()
    }
}

#[cfg(test)]
mod tests {
    use crate::osc::measure::db;
    use crate::testkit::*;
    use crate::{Config, SamplePool};
    const SR: f32 = 48_000.0;

    /// Left and right after a knock.
    fn knock(inputs: &[(&str, &[f32])]) -> Vec<Vec<f32>> {
        let n = 48_000;
        let mut x = vec![0.0; n];
        x[0] = 1.0;
        let mut k = make("soundbox", &Config::default(), SR, &SamplePool::default());
        let mut v = vec![("in", x.as_slice())];
        v.extend_from_slice(inputs);
        run("soundbox", k.as_mut(), &v, n)
    }

    /// Gain at a frequency, dB.
    fn gain(x: &[f32], hz: f32) -> f32 {
        let (re, im) = x.iter().enumerate().fold((0.0f64, 0.0f64), |(a, b), (i, v)| {
            let p = std::f64::consts::TAU * (hz * i as f32 / SR) as f64;
            (a + *v as f64 * p.cos(), b - *v as f64 * p.sin())
        });
        db(re.hypot(im) as f32)
    }

    #[test]
    fn a_box_has_a_face() {
        let x = knock(&[("width", &[0.0])]).remove(0);
        let at = |hz: f32| gain(&x, hz);
        println!("{}", [60.0, 82.0, 101.0, 140.0, 196.0, 250.0, 330.0, 380.0, 500.0].map(|f| format!("{f:.0} Hz {:.1}", at(f))).join("  "));
        // Air and top stand out of what lies below and between.
        assert!(at(101.0) > at(60.0) + 8.0 && at(101.0) > at(145.0) + 4.0);
        assert!(at(196.0) > at(145.0) + 5.0 && at(196.0) > at(330.0) + 3.0);
        // And there is little up where a guitar has nothing to say.
        let mean = |a: f32, b: f32| (0..40).map(|i| at(a * (b / a).powf(i as f32 / 39.0))).sum::<f32>() / 40.0;
        let (mid, high, top) = (mean(500.0, 1000.0), mean(2000.0, 4000.0), mean(6000.0, 9000.0));
        println!("500-1000 {mid:.1}, 2-4k {high:.1}, 6-9k {top:.1}");
        assert!(mid > high + 2.0 && high > top + 3.0);
    }

    #[test]
    fn models_differ_and_mono_loses_nothing() {
        let mut faces = Vec::new();
        for model in 0..5 {
            let x = knock(&[("model", &[model as f32]), ("width", &[1.0])]);
            let m: Vec<f32> = x[0].iter().zip(&x[1]).map(|(a, b)| 0.5 * (a + b)).collect();
            let one = knock(&[("model", &[model as f32]), ("width", &[0.0])]).remove(0);
            assert!((db(rms(&m)) - db(rms(&one))).abs() < 1.5, "model {model}");
            let low: f32 = [90.0, 100.0, 110.0].iter().map(|f| gain(&one, *f)).fold(-99.0, f32::max);
            faces.push(low);
            assert!(rms(&one[24_000..]) < 1e-5, "model {model} rings on");
        }
        println!("around 100 Hz: {faces:.1?}");
        assert!(faces[0] > faces[1] + 3.0 && faces[1] > faces[2] + 6.0);
    }
}
