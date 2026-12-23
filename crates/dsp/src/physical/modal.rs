//! Struck bars, tines, glasses and bells.

use super::modes::{Modes, Spread, Strike, fall};
use crate::kernel::{Kernel, KernelDef, MakeCtx, port};
use crate::osc::LEVEL;
use crate::osc::util::{Edge, bi, fin, sine};

pub const DEF: KernelDef = KernelDef {
    kind: "modal",
    title: "Mallets & bells",
    group: "physical",
    doc: "32 tuned resonances struck by a mallet, or driven by any sound through `in`. `model` glides between materials: 0 marimba, 1 kalimba, 2 vibraphone, 3 glockenspiel, 4 glass, 5 singing bowl, 6 church bell, 7 gong.",
    inputs: &[
        port("hz", 440.0, 50.0, 4000.0, "pitch"),
        port("trig", 0.0, 0.0, 1.0, "strikes"),
        port("velocity", 0.8, 0.0, 1.0, "louder and brighter"),
        port("gate", 1.0, 0.0, 1.0, "below ½ it is damped over `release`"),
        port("in", 0.0, -1.0, 1.0, "external excitation"),
        port("model", 0.0, 0.0, 7.0, "material, morphs in between"),
        port(
            "position",
            0.3,
            0.0,
            1.0,
            "striking point: 0 edge (all modes), 1 centre",
        ),
        port("hardness", 0.4, 0.0, 1.0, "0 yarn mallet, 1 metal beater"),
        port(
            "decay",
            1.5,
            0.05,
            30.0,
            "seconds to −60 dB at the fundamental",
        ),
        port("damping", 0.3, 0.0, 1.0, "how much sooner high modes die"),
        port("release", 0.3, 0.01, 5.0, "seconds to −60 dB when damped"),
        port("width", 0.7, 0.0, 1.0, "stereo width"),
    ],
    outputs: &["left", "right"],
    telemetry: "amplitude of each of the 32 modes",
    make: |c, _| Box::new(Modal::new(c)),
};

/// One material: 16 modes of (frequency ratio, gain, decay relative to the
/// fundamental), and how far twin modes are split, as a frequency fraction.
struct Material {
    modes: [(f32, f32, f32); 16],
    split: f32,
}

const MATERIALS: [Material; 8] = [
    // Marimba: undercut bar tuned 1 : 4 : 10, resonator tube on the first.
    Material {
        modes: [
            (1.0, 1.0, 1.0),
            (3.98, 0.32, 0.28),
            (9.9, 0.16, 0.12),
            (16.8, 0.08, 0.07),
            (24.6, 0.05, 0.05),
            (33.0, 0.03, 0.04),
            (1.62, 0.02, 0.1),
            (2.9, 0.03, 0.1),
            (5.7, 0.03, 0.08),
            (7.3, 0.03, 0.07),
            (12.9, 0.03, 0.06),
            (14.2, 0.02, 0.05),
            (20.1, 0.02, 0.04),
            (28.0, 0.02, 0.03),
            (38.0, 0.015, 0.03),
            (44.0, 0.01, 0.03),
        ],
        split: 0.0004,
    },
    // Kalimba: clamped tine over a box.
    Material {
        modes: [
            (1.0, 1.0, 1.0),
            (5.95, 0.30, 0.22),
            (16.9, 0.12, 0.09),
            (32.0, 0.05, 0.05),
            (2.02, 0.10, 0.6),
            (3.01, 0.05, 0.4),
            (0.52, 0.08, 0.08),
            (4.1, 0.03, 0.2),
            (7.9, 0.04, 0.12),
            (10.6, 0.03, 0.1),
            (13.3, 0.03, 0.08),
            (20.5, 0.03, 0.06),
            (24.8, 0.02, 0.05),
            (28.1, 0.02, 0.05),
            (37.0, 0.015, 0.04),
            (45.0, 0.01, 0.03),
        ],
        split: 0.0008,
    },
    // Vibraphone: aluminium, long, 1 : 4 : 10.
    Material {
        modes: [
            (1.0, 1.0, 1.0),
            (4.0, 0.28, 0.45),
            (10.1, 0.12, 0.18),
            (17.6, 0.06, 0.1),
            (26.9, 0.04, 0.07),
            (37.0, 0.02, 0.05),
            (2.0, 0.02, 0.5),
            (3.0, 0.01, 0.4),
            (6.7, 0.03, 0.2),
            (8.2, 0.02, 0.2),
            (12.4, 0.02, 0.12),
            (15.0, 0.02, 0.1),
            (20.6, 0.02, 0.08),
            (23.0, 0.02, 0.07),
            (30.7, 0.01, 0.05),
            (42.0, 0.01, 0.04),
        ],
        split: 0.0005,
    },
    // Glockenspiel: plain free bar.
    Material {
        modes: [
            (1.0, 1.0, 1.0),
            (2.756, 0.55, 0.75),
            (5.404, 0.42, 0.5),
            (8.933, 0.3, 0.33),
            (13.34, 0.2, 0.22),
            (18.64, 0.13, 0.16),
            (24.81, 0.08, 0.12),
            (31.87, 0.05, 0.1),
            (3.6, 0.08, 0.4),
            (7.1, 0.07, 0.3),
            (10.7, 0.06, 0.2),
            (15.9, 0.05, 0.15),
            (21.2, 0.04, 0.12),
            (28.0, 0.03, 0.1),
            (35.0, 0.02, 0.08),
            (40.0, 0.02, 0.06),
        ],
        split: 0.0007,
    },
    // Glass: rim modes, roughly n².
    Material {
        modes: [
            (1.0, 1.0, 1.0),
            (2.32, 0.7, 0.8),
            (4.25, 0.5, 0.6),
            (6.63, 0.36, 0.45),
            (9.38, 0.26, 0.35),
            (12.6, 0.18, 0.28),
            (16.2, 0.13, 0.22),
            (20.3, 0.09, 0.18),
            (24.8, 0.06, 0.14),
            (29.7, 0.05, 0.12),
            (3.1, 0.1, 0.4),
            (5.6, 0.08, 0.3),
            (8.1, 0.06, 0.25),
            (14.3, 0.05, 0.2),
            (18.1, 0.04, 0.15),
            (35.0, 0.03, 0.1),
        ],
        split: 0.0016,
    },
    // Singing bowl: strongly beating pairs.
    Material {
        modes: [
            (1.0, 1.0, 1.0),
            (2.71, 0.75, 0.7),
            (4.98, 0.48, 0.45),
            (7.74, 0.27, 0.3),
            (10.94, 0.15, 0.2),
            (14.5, 0.09, 0.15),
            (18.4, 0.05, 0.11),
            (22.6, 0.03, 0.08),
            (1.51, 0.06, 0.3),
            (3.7, 0.06, 0.3),
            (6.2, 0.05, 0.2),
            (9.2, 0.04, 0.16),
            (12.8, 0.03, 0.12),
            (16.4, 0.02, 0.1),
            (20.5, 0.02, 0.08),
            (27.0, 0.015, 0.06),
        ],
        split: 0.0042,
    },
    // Church bell: hum, prime, minor third, fifth, nominal, …
    Material {
        modes: [
            (1.0, 0.85, 0.7),
            (0.5, 0.5, 1.4),
            (1.19, 0.75, 0.62),
            (1.5, 0.35, 0.4),
            (2.0, 1.0, 0.45),
            (2.51, 0.3, 0.3),
            (2.66, 0.35, 0.3),
            (3.01, 0.55, 0.28),
            (4.17, 0.5, 0.22),
            (5.43, 0.4, 0.17),
            (6.8, 0.3, 0.13),
            (8.22, 0.22, 0.1),
            (9.65, 0.16, 0.08),
            (11.1, 0.12, 0.07),
            (13.6, 0.09, 0.06),
            (16.2, 0.06, 0.05),
        ],
        split: 0.0021,
    },
    // Gong: dense plate modes.
    Material {
        modes: [
            (1.0, 1.0, 1.0),
            (1.41, 0.7, 0.9),
            (1.93, 0.8, 0.8),
            (2.37, 0.65, 0.75),
            (2.89, 0.7, 0.7),
            (3.46, 0.6, 0.65),
            (4.11, 0.6, 0.6),
            (4.73, 0.55, 0.55),
            (5.57, 0.5, 0.5),
            (6.31, 0.45, 0.45),
            (7.42, 0.42, 0.42),
            (8.63, 0.38, 0.38),
            (9.91, 0.33, 0.34),
            (11.7, 0.28, 0.3),
            (14.2, 0.22, 0.25),
            (17.8, 0.16, 0.2),
        ],
        split: 0.0045,
    },
];

const HOP: u32 = 16;

struct Modal {
    sr: f32,
    m: Modes<4>,
    strike: Strike,
    spread: Spread,
    trig: Edge,
    count: u32,
    /// model, position, decay, damping the bank was built for; and the pitch.
    key: [f32; 4],
    hz: f32,
    /// Balances the level of external excitation.
    drive: f32,
    keep: f32,
    idle: bool,
}

impl Modal {
    fn new(c: &MakeCtx) -> Self {
        Self {
            sr: c.sample_rate,
            m: Modes::new(),
            strike: Strike::default(),
            spread: Spread::new(),
            trig: Edge::default(),
            count: 0,
            key: [f32::NAN; 4],
            hz: f32::NAN,
            drive: 0.0,
            keep: 1.0,
            idle: true,
        }
    }

    fn build(&mut self, key: [f32; 4], hz: f32) {
        self.key = key;
        self.hz = hz;
        let [model, position, decay, damping] = key;
        let a = (model as usize).min(MATERIALS.len() - 1);
        let b = (a + 1).min(MATERIALS.len() - 1);
        let t = model - a as f32;
        let (a, b) = (&MATERIALS[a], &MATERIALS[b]);
        let blend = |x: f32, y: f32| x * (y / x).powf(t);
        // Twins beat at a musical rate: relatively closer together up high.
        let split = blend(a.split, b.split) * (440.0 / hz).sqrt().clamp(0.3, 1.0);
        for k in 0..16 {
            let (x, y) = (a.modes[k], b.modes[k]);
            let ratio = blend(x.0, y.0);
            // Towards the centre the even-numbered shapes lose their grip.
            let shape = sine(0.25 + 0.5 * position * (0.31 * k as f32).fract() * 1.9).abs();
            let shape = if k == 0 {
                1.0
            } else {
                1.0 + position * (shape - 1.0)
            };
            let gain = blend(x.1, y.1) * shape;
            let t60 = decay * blend(x.2, y.2) * ratio.max(1.0).powf(0.45 - 1.5 * damping);
            for (twin, sign) in [(0, -1.0), (1, 1.0)] {
                let (g, j) = (k / 8 + 2 * twin, k % 8);
                self.m.freq[g][j] = ratio * hz * (1.0 + 0.5 * sign * split) / self.sr;
                self.m.gain[g][j] = gain * if twin == 0 { 1.0 } else { 0.7 };
                self.m.fall[g][j] = fall(t60 * if twin == 0 { 1.0 } else { 1.15 }, self.sr);
            }
        }
        self.m.tune(1.0);
        // Peak gain of the fundamental driven at resonance, tamed by its root.
        self.drive = 0.35 * (1.0 - self.m.fall[0][0].exp2()).sqrt();
    }

    fn control(&mut self, inp: &[&[f32]], i: usize) {
        let hz = fin(inp[0][i], 8.0, 0.45 * self.sr);
        let key = [
            fin(inp[5][i], 0.0, 7.0),
            fin(inp[6][i], 0.0, 1.0),
            fin(inp[8][i], 0.01, 120.0),
            fin(inp[9][i], 0.0, 1.0),
        ];
        if key != self.key {
            self.build(key, hz);
        } else if hz != self.hz {
            let k = hz / self.hz;
            self.hz = hz;
            self.m.freq.iter_mut().flatten().for_each(|f| *f *= k);
            self.m.tune(1.0);
        }
        self.keep = if inp[3][i] > 0.5 {
            1.0
        } else {
            fall(fin(inp[10][i], 0.005, 120.0), self.sr).exp2()
        };
        self.spread.set(fin(inp[11][i], 0.0, 1.0));
        self.idle = !self.strike.active() && self.m.energy() < 1e-12;
    }

    fn hit(&mut self, inp: &[&[f32]], i: usize) {
        let vel = fin(inp[2][i], 0.0, 1.0);
        let hard = fin(inp[7][i], 0.0, 1.0);
        let contact = 0.0035 * (0.02f32).powf(hard) * (1.4 - 0.7 * vel);
        // A mallet much slower than the note would hardly start it.
        let width = (contact * self.sr).min(0.9 * self.sr / self.hz).max(1.5);
        let force = self.m.loudness(1.0, |f| Strike::spectrum(f, width));
        self.strike.hit(width, LEVEL * 1.6 * vel.powf(1.5) * force);
        self.idle = false;
    }
}

impl Kernel for Modal {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let hit = self.trig.rise(inp[1][i]);
            if self.count == 0 || hit {
                self.control(inp, i);
                self.count = HOP;
            }
            self.count -= 1;
            if hit {
                self.hit(inp, i);
            }
            let x = bi(inp[4][i], 4.0) * self.drive;
            if self.idle && x == 0.0 {
                out[0][i] = 0.0;
                out[1][i] = 0.0;
                continue;
            }
            let (im, re) = self.m.tick(x + self.strike.next(), self.keep);
            (out[0][i], out[1][i]) = self.spread.mix(&im, &re);
        }
    }
    fn reset(&mut self) {
        self.m.clear();
        self.strike = Strike::default();
        self.trig = Edge::default();
        self.count = 0;
        self.idle = true;
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(32);
        for (k, o) in out[..n].iter_mut().enumerate() {
            *o = self.m.re[k / 8][k % 8].hypot(self.m.im[k / 8][k % 8]);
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

    fn strike(inputs: &[(&str, &[f32])], n: usize) -> Vec<Vec<f32>> {
        let mut k = make("modal", &Config::default(), SR, &SamplePool::default());
        let mut t = vec![0.0; n];
        t[0] = 1.0;
        let mut v = vec![("trig", t.as_slice())];
        v.extend_from_slice(inputs);
        run("modal", k.as_mut(), &v, n)
    }

    #[test]
    fn tuned_level_and_decay() {
        for model in 0..8 {
            for note in [36, 60, 84, 96] {
                let hz = crate::math::note_to_hz(note as f32);
                let o = strike(
                    &[
                        ("hz", &[hz]),
                        ("model", &[model as f32]),
                        ("decay", &[4.0]),
                        ("width", &[0.0]),
                    ],
                    96_000,
                );
                let c = cents_off(&o[0][..if model < 5 { 12_000 } else { 48_000 }], hz, SR);
                let l = db(rms(&o[0][..9600]));
                println!(
                    "model {model} note {note}: {c:.2} cents, {l:.1} dB, peak {:.2}",
                    peak(&o[0])
                );
                // Beating twins pull the momentary pitch of bowl and gong.
                let limit = if model >= 5 { 7.0 } else { 2.0 };
                assert!(c.abs() < limit, "model {model} note {note}: {c}");
                assert!((-17.0..-9.0).contains(&l), "model {model} note {note}: {l}");
                assert!(peak(&o[0]) < 1.6);
            }
        }
        let o = strike(&[("decay", &[1.0]), ("width", &[0.0])], 48_000);
        let (a, b) = (
            tone(&o[0][4800..9600], 440.0, SR),
            tone(&o[0][28_800..33_600], 440.0, SR),
        );
        let t = 0.5 * 60.0 / (db(a) - db(b));
        println!("T60 {t:.2}");
        assert!((t - 1.0).abs() < 0.12);
    }

    #[test]
    fn restrike_is_smooth_and_hardness_brightens() {
        let mut t = vec![0.0; 24_000];
        (t[0], t[9001]) = (1.0, 1.0);
        let mut k = make("modal", &Config::default(), SR, &SamplePool::default());
        let hz: Vec<f32> = (0..24_000)
            .map(|i| if i < 9001 { 220.0 } else { 330.0 })
            .collect();
        let o = run(
            "modal",
            k.as_mut(),
            &[
                ("trig", &t),
                ("hz", &hz),
                ("hardness", &[0.0]),
                ("decay", &[5.0]),
            ],
            24_000,
        );
        let (a, b) = (max_step(&o[0][..2000]), max_step(&o[0][8900..11_000]));
        println!("steps {a:.4} {b:.4}");
        assert!(b < 2.5 * a);
        let bright = |h: f32| {
            let o = strike(
                &[("hardness", &[h]), ("model", &[3.0]), ("hz", &[300.0])],
                16_384,
            );
            let (bin, a) = spectrum(&o[0], SR);
            let e = |lo: f32, hi: f32| {
                a[(lo / bin) as usize..(hi / bin) as usize]
                    .iter()
                    .map(|v| v * v)
                    .sum::<f32>()
            };
            db((e(2000.0, 20_000.0) / e(100.0, 20_000.0)).sqrt())
        };
        println!("highs: soft {:.0}, hard {:.0} dB", bright(0.0), bright(1.0));
        assert!(bright(1.0) > bright(0.0) + 15.0);
    }
}
