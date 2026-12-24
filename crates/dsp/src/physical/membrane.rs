//! Drum heads.

use super::modes::{Modes, Spread, Strike, fall};
use crate::kernel::{Kernel, KernelDef, MakeCtx, Rng, port};
use crate::math::exp2;
use crate::osc::LEVEL;
use crate::osc::util::{Edge, bi, fin, hiss_gain, lane_seed};

pub const DEF: KernelDef = KernelDef {
    kind: "membrane",
    title: "Drum head",
    group: "physical",
    doc: "A struck skin with 24 modes, from tom and timpani to tabla (`loaded` tunes its overtones to a harmonic series), with the pitch drop of a hard hit and optional snare wires.",
    inputs: &[
        port("hz", 110.0, 30.0, 800.0, "pitch of the lowest mode"),
        port("trig", 0.0, 0.0, 1.0, "strikes"),
        port("velocity", 0.8, 0.0, 1.0, "louder, brighter, deeper bend"),
        port("in", 0.0, -1.0, 1.0, "external excitation"),
        port("position", 0.35, 0.0, 1.0, "0 centre (thud), 1 rim (ring)"),
        port(
            "hardness",
            0.5,
            0.0,
            1.0,
            "0 felt beater, 0.5 hand, 1 stick",
        ),
        port(
            "decay",
            0.8,
            0.05,
            6.0,
            "seconds to −60 dB at the lowest mode",
        ),
        port(
            "damping",
            0.4,
            0.0,
            1.0,
            "how much sooner the overtones die",
        ),
        port(
            "loaded",
            0.0,
            0.0,
            1.0,
            "weight in the middle of the skin: 1 is a tabla",
        ),
        port(
            "bend",
            2.0,
            -12.0,
            24.0,
            "semitones the pitch starts higher on a full hit",
        ),
        port(
            "bend time",
            0.06,
            0.005,
            1.0,
            "seconds for most of the bend",
        ),
        port(
            "wires",
            0.0,
            0.0,
            1.0,
            "snare wires rattling against the skin",
        ),
        port("mute", 0.0, 0.0, 1.0, "a hand resting on the skin"),
        port("width", 0.4, 0.0, 1.0, "stereo width"),
    ],
    outputs: &["left", "right"],
    telemetry: "current pitch in Hz, then the amplitude of the 24 modes",
    make: |c, _| Box::new(Membrane::new(c)),
};

const N: usize = 24;
/// (diameters m, frequency ratio, harmonic it is pulled to when loaded).
/// Ratios are zeros of Bessel functions over the first one, 2.4048.
const HEAD: [(u32, f32, f32); N] = [
    (0, 1.0, 1.0),
    (1, 1.593, 2.0),
    (2, 2.136, 3.0),
    (0, 2.296, 3.01),
    (3, 2.653, 4.0),
    (1, 2.918, 4.02),
    (4, 3.156, 5.0),
    (2, 3.501, 5.02),
    (0, 3.600, 5.05),
    (5, 3.652, 6.0),
    (3, 4.060, 6.03),
    (6, 4.154, 7.0),
    (1, 4.231, 6.08),
    (4, 4.601, 7.05),
    (7, 4.651, 8.0),
    (2, 4.832, 7.1),
    (0, 4.903, 7.15),
    (5, 5.131, 8.06),
    (8, 5.147, 9.0),
    (3, 5.412, 8.1),
    (1, 5.541, 8.15),
    (6, 5.651, 9.05),
    (4, 5.977, 9.1),
    (2, 6.153, 9.2),
];

/// Bessel function Jₘ(x) by its power series; plenty for x < 16.
fn bessel(m: u32, x: f32) -> f32 {
    let q = (0.25 * x * x) as f64;
    let mut term = (1..=m).fold(1.0f64, |t, k| t * 0.5 * x as f64 / k as f64);
    let mut sum = term;
    for k in 1..40 {
        term *= -q / (k as f64 * (k + m) as f64);
        sum += term;
        if term.abs() < 1e-9 {
            break;
        }
    }
    sum as f32
}

const HOP: u32 = 16;

struct Membrane {
    sr: f32,
    seed: u64,
    rng: Rng,
    m: Modes<3>,
    strike: Strike,
    spread: Spread,
    trig: Edge,
    count: u32,
    /// position, loaded, decay, damping, hz the bank was built for.
    key: [f32; 5],
    drive: f32,
    keep: f32,
    /// Remaining bend in semitones and its decay per hop.
    bend: f32,
    hz_now: f32,
    /// Wire rattle: level, filter memories.
    rattle: f32,
    hp: [f32; 2],
    slap: f32,
    idle: bool,
}

impl Membrane {
    fn new(c: &MakeCtx) -> Self {
        let seed = lane_seed(c);
        Self {
            sr: c.sample_rate,
            seed,
            rng: Rng::new(seed),
            m: Modes::new(),
            strike: Strike::default(),
            spread: Spread::new(),
            trig: Edge::default(),
            count: 0,
            key: [f32::NAN; 5],
            drive: 0.0,
            keep: 1.0,
            bend: 0.0,
            hz_now: 0.0,
            rattle: 0.0,
            hp: [0.0; 2],
            slap: 0.0,
            idle: true,
        }
    }

    fn build(&mut self, key: [f32; 5]) {
        let place = key[0] != self.key[0] || self.key[0].is_nan();
        self.key = key;
        let [position, loaded, decay, damping, hz] = key;
        for (k, (m, open, tabla)) in HEAD.into_iter().enumerate() {
            let (g, j) = (k / 8, k % 8);
            let ratio = open * (tabla / open).powf(loaded);
            self.m.freq[g][j] = hz * ratio / self.sr;
            // Axisymmetric modes radiate strongly and die first.
            let radiates = if m == 0 && k > 0 { 0.6 } else { 1.0 };
            let t60 = decay * radiates * ratio.powf(-0.3 - 2.0 * damping);
            self.m.fall[g][j] = fall(t60, self.sr);
            if place {
                let r = 0.02 + 0.93 * position;
                self.m.gain[g][j] = bessel(m, 2.4048 * open * r) / (1.0 + 0.15 * m as f32);
            }
        }
        self.drive = 0.4 * (1.0 - self.m.fall[0][0].exp2()).sqrt();
    }

    fn control(&mut self, inp: &[&[f32]], i: usize) {
        let v = |k: usize, lo: f32, hi: f32| fin(inp[k][i], lo, hi);
        let key = [
            v(4, 0.0, 1.0),
            v(8, 0.0, 1.0),
            v(6, 0.01, 60.0),
            v(7, 0.0, 1.0),
            v(0, 5.0, 0.2 * self.sr),
        ];
        let moved = key != self.key;
        if moved {
            self.build(key);
        }
        if moved || self.bend != 0.0 {
            let bend = exp2(self.bend / 12.0);
            self.m.tune(bend);
            self.hz_now = key[4] * bend;
        }
        // Three time constants in the given time.
        self.bend *= (-3.0 * HOP as f32 / (v(10, 0.001, 30.0) * self.sr)).exp();
        if self.bend.abs() < 1e-3 {
            self.bend = 0.0;
        }
        let mute = v(12, 0.0, 1.0);
        self.keep = if mute > 0.0 {
            fall(0.04 / (mute * mute), self.sr).exp2()
        } else {
            1.0
        };
        self.spread.set(v(13, 0.0, 1.0));
        self.idle = !self.strike.active() && self.m.energy() < 1e-12 && self.rattle < 1e-6;
    }

    fn hit(&mut self, inp: &[&[f32]], i: usize) {
        let vel = fin(inp[2][i], 0.0, 1.0);
        let hard = fin(inp[5][i], 0.0, 1.0);
        self.bend = bi(inp[9][i], 48.0) * vel * vel;
        let bend = exp2(self.bend / 12.0);
        self.m.tune(bend);
        let contact = 0.007 * (0.045f32).powf(hard) * (1.3 - 0.5 * vel);
        let width = (contact * self.sr)
            .min(0.9 * self.sr / self.key[4])
            .max(2.0);
        let force = self.m.loudness(bend, |f| Strike::spectrum(f, width));
        let level = LEVEL * 2.0 * vel.powf(1.5);
        self.strike.hit(width, level * force);
        self.slap = level * hard * 0.8;
        self.idle = false;
    }
}

impl Kernel for Membrane {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let slap_k = (-1.0 / (0.0025 * self.sr)).exp();
        let follow = 1.0 / (0.004 * self.sr);
        let hp_k = (std::f32::consts::TAU * 1800.0 / self.sr).min(0.8);
        let hiss = hiss_gain(self.sr);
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
            let x = bi(inp[3][i], 4.0) * self.drive;
            if self.idle && x == 0.0 {
                out[0][i] = 0.0;
                out[1][i] = 0.0;
                continue;
            }
            let (im, re) = self.m.tick(x + self.strike.next(), self.keep);
            let (l, r) = self.spread.mix(&im, &re);
            // Contact noise of the stick, and wires bouncing off the skin.
            let noise = self.rng.bipolar() * hiss;
            let wires = fin(inp[11][i], 0.0, 1.0);
            let shake = (l + r).abs() * 0.5;
            self.rattle += (shake - self.rattle)
                * if shake > self.rattle {
                    6.0 * follow
                } else {
                    0.25 * follow
                };
            let buzz = noise * (self.slap + wires * 2.2 * self.rattle);
            self.slap *= slap_k;
            self.hp[0] += (buzz - self.hp[0]) * hp_k;
            self.hp[1] += (buzz - self.hp[0] - self.hp[1]) * hp_k;
            let n = buzz - self.hp[0] - self.hp[1];
            let dry = 1.0 - 0.3 * wires;
            out[0][i] = l * dry + n;
            out[1][i] = r * dry + n;
        }
    }
    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.m.clear();
        self.strike = Strike::default();
        self.trig = Edge::default();
        self.count = 0;
        self.bend = 0.0;
        self.rattle = 0.0;
        self.hp = [0.0; 2];
        self.slap = 0.0;
        self.key = [f32::NAN; 5];
        self.idle = true;
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(1 + N);
        for (k, o) in out[..n].iter_mut().enumerate() {
            *o = match k {
                0 => self.hz_now,
                _ => {
                    let k = k - 1;
                    self.m.re[k / 8][k % 8].hypot(self.m.im[k / 8][k % 8])
                }
            };
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::bessel;
    use crate::osc::measure::*;
    use crate::testkit::*;
    use crate::{Config, SamplePool};
    const SR: f32 = 48_000.0;

    fn drum(inputs: &[(&str, &[f32])], n: usize) -> Vec<Vec<f32>> {
        let mut k = make("membrane", &Config::default(), SR, &SamplePool::default());
        let mut t = vec![0.0; n];
        t[0] = 1.0;
        let mut v = vec![("trig", t.as_slice())];
        v.extend_from_slice(inputs);
        run("membrane", k.as_mut(), &v, n)
    }

    #[test]
    fn bessel_values() {
        assert!((bessel(0, 2.4048)).abs() < 1e-4);
        assert!((bessel(1, 1.0) - 0.440_05).abs() < 1e-4);
        assert!((bessel(0, 11.0) + 0.171_19).abs() < 1e-3);
    }

    #[test]
    fn pitch_bend_and_level() {
        for hz in [60.0f32, 110.0, 220.0, 440.0] {
            let o = drum(
                &[
                    ("hz", &[hz]),
                    ("bend", &[0.0]),
                    ("decay", &[3.0]),
                    ("position", &[0.1]),
                ],
                48_000,
            );
            let c = cents_off(&o[0][..40_000], hz, SR);
            let l = db(rms(&o[0][..9600]));
            println!("{hz}: {c:.2} cents, {l:.1} dB, peak {:.2}", peak(&o[0]));
            assert!(c.abs() < 1.0 && (-18.0..-8.0).contains(&l) && peak(&o[0]) < 1.8);
        }
        let o = drum(
            &[
                ("bend", &[12.0]),
                ("velocity", &[1.0]),
                ("damping", &[1.0]),
                ("position", &[0.0]),
                ("decay", &[4.0]),
            ],
            48_000,
        );
        let early = pitch(&o[0][100..2800], SR, 60.0, 400.0);
        let late = pitch(&o[0][20_000..], SR, 60.0, 400.0);
        println!("bends {early:.0} -> {late:.1}");
        assert!(early > 130.0 && (late - 110.0).abs() < 0.5);
    }

    #[test]
    fn tabla_is_harmonic_and_wires_rattle() {
        let o = drum(
            &[
                ("loaded", &[1.0]),
                ("bend", &[0.0]),
                ("position", &[0.6]),
                ("decay", &[3.0]),
                ("damping", &[0.0]),
            ],
            32_768,
        );
        for h in [2.0, 3.0, 4.0] {
            assert!(
                db(tone(&o[0], 110.0 * h, SR)) > -45.0,
                "{h}: {}",
                db(tone(&o[0], 110.0 * h, SR))
            );
        }
        let highs = |w: f32| {
            let o = drum(&[("wires", &[w]), ("hz", &[180.0])], 8192);
            let (bin, a) = spectrum(&o[0], SR);
            db(a[(3000.0 / bin) as usize..]
                .iter()
                .map(|v| v * v)
                .sum::<f32>()
                .sqrt())
        };
        println!("highs dry {:.0}, wires {:.0}", highs(0.0), highs(1.0));
        assert!(highs(1.0) > highs(0.0) + 8.0);
    }
}
