//! Electric piano: a struck tine or reed in front of a pickup.

use super::modes::{Modes, Strike, fall};
use crate::kernel::{Config, Kernel, KernelDef, MakeCtx, Rng, port};
use crate::osc::LEVEL;
use crate::osc::util::{DcBlock, Declick, Dull, Edge, fin, lane_seed, sine};

pub const DEF: KernelDef = KernelDef {
    kind: "epiano",
    title: "Electric piano",
    group: "physical",
    doc: "A tine swinging past a magnetic pickup: mellow when touched, barking when hit. Config mode 1 swaps in a reed with an electrostatic pickup, which is reedier and grittier.",
    inputs: &[
        port("hz", 220.0, 40.0, 2100.0, "pitch"),
        port("trig", 0.0, 0.0, 1.0, "hammer blow"),
        port("velocity", 0.7, 0.0, 1.0, "louder, and much more overtones"),
        port("gate", 1.0, 0.0, 1.0, "below ½ the damper falls"),
        port("bark", 0.5, 0.0, 1.0, "how close the pickup is"),
        port(
            "align",
            0.45,
            0.0,
            1.0,
            "tine against pickup: 0 centred (hollow, octave), 1 far off (round)",
        ),
        port(
            "bell",
            0.4,
            0.0,
            1.0,
            "ringing overtones of the tine's attack",
        ),
        port("hardness", 0.5, 0.0, 1.0, "hammer tip"),
        port("decay", 7.0, 0.3, 20.0, "seconds to −60 dB for middle C"),
        port("release", 0.18, 0.02, 2.0, "seconds the damper takes"),
    ],
    outputs: &["out"],
    telemetry: "position of the tine at the pickup, current level",
    make: |c, cfg| Box::new(EPiano::new(c, cfg)),
};

const HOP: u32 = 32;

struct EPiano {
    sr: f32,
    seed: u64,
    rng: Rng,
    reed: bool,
    m: Modes<1>,
    strike: Strike,
    trig: Edge,
    count: u32,
    base: f32,
    hz: f32,
    keep: f32,
    /// Pickup: distance off centre, sensitivity, output gain; smoothed.
    pickup: [f32; 3],
    goal: [f32; 3],
    /// Tine swing for the note's velocity.
    swing: f32,
    level: f32,
    thump: f32,
    lp: f32,
    x: f32,
    last: f32,
    slip: Declick,
    dc: DcBlock,
    idle: bool,
}

/// Ratios of a clamped bar's modes; the tone bar pulls them a little.
const TINE: [(f32, f32, f32); 8] = [
    // (ratio, share, decay relative to the fundamental)
    (1.0, 1.0, 1.0),
    (1.0007, 0.25, 1.5),
    (6.27, 0.05, 0.075),
    (6.31, 0.03, 0.05),
    (17.55, 0.018, 0.03),
    (3.02, 0.012, 0.12),
    (0.41, 0.05, 0.02),
    (11.2, 0.012, 0.03),
];
const REED: [(f32, f32, f32); 8] = [
    (1.0, 1.0, 0.45),
    (1.0005, 0.2, 0.7),
    (6.1, 0.025, 0.05),
    (6.2, 0.02, 0.04),
    (16.9, 0.01, 0.02),
    (2.0, 0.03, 0.2),
    (0.55, 0.04, 0.02),
    (9.8, 0.01, 0.03),
];

impl EPiano {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let seed = lane_seed(c);
        Self {
            sr: c.sample_rate,
            seed,
            rng: Rng::new(seed),
            reed: cfg.mode == 1,
            m: Modes::new(),
            strike: Strike::default(),
            trig: Edge::default(),
            count: 0,
            base: 0.0,
            hz: 0.0,
            keep: 1.0,
            pickup: [0.5, 1.0, 0.0],
            goal: [0.5, 1.0, 0.0],
            swing: 0.0,
            level: 1.0,
            thump: 0.0,
            lp: 0.0,
            x: 0.0,
            last: 0.0,
            slip: Declick::new(0.004, c.sample_rate),
            dc: DcBlock::new(c.sample_rate),
            idle: true,
        }
    }

    /// Voltage for a tine at `x` moving at `v` (both in units of full swing).
    #[inline(always)]
    fn sense(&self, x: f32, v: f32, off: f32, near: f32) -> f32 {
        if self.reed {
            // A plate capacitor: 1/distance, on one side only.
            let gap = (1.0 - (0.35 + 0.5 * near) * x * (1.2 - 0.5 * off)).max(0.12);
            v / (gap * gap)
        } else {
            // Flux of a small pole piece falls off around its axis.
            let u = (x * (0.6 + 1.9 * near)) + off * 1.35;
            let q = 1.0 / (1.0 + u * u);
            v * (0.6 + 1.9 * near) * u * q * q
        }
    }

    fn control(&mut self, inp: &[&[f32]], i: usize) {
        let hz = fin(inp[0][i], 16.0, 0.3 * self.sr);
        if hz != self.hz && self.base > 0.0 {
            self.hz = hz;
            self.m.tune(hz / self.base);
        }
        self.keep = if inp[3][i] > 0.5 {
            1.0
        } else {
            fall(fin(inp[9][i], 0.005, 60.0), self.sr).exp2()
        };
        let (off, near) = (
            0.02 + 0.98 * fin(inp[5][i], 0.0, 1.0),
            fin(inp[4][i], 0.0, 1.0),
        );
        if self.goal[0] != off || self.goal[1] != near || self.goal[2] == 0.0 {
            // Full swing should be equally loud wherever the pickup sits.
            let power: f32 = (0..32)
                .map(|k| {
                    let t = k as f32 / 32.0;
                    self.sense(sine(t), sine(t + 0.25), off, near).powi(2)
                })
                .sum();
            self.goal = [off, near, LEVEL * 1.7 / (power / 32.0).sqrt().max(1e-3)];
        }
        self.idle = !self.strike.active() && self.thump < 1e-6 && self.m.energy() < 1e-12;
    }

    fn hit(&mut self, inp: &[&[f32]], i: usize) {
        let hz = fin(inp[0][i], 16.0, 0.3 * self.sr);
        let vel = fin(inp[2][i], 0.0, 1.0);
        let hard = fin(inp[7][i], 0.0, 1.0);
        if (hz / self.base.max(1.0) - 1.0).abs() > 0.004 || self.idle {
            self.slip.jump(self.last, 0.0);
            self.m.clear();
            self.pickup = self.goal;
            self.x = 0.0;
        }
        self.base = hz;
        self.hz = hz;
        let decay = fin(inp[8][i], 0.05, 120.0) * (hz / 261.63).powf(-0.6);
        let bell = fin(inp[6][i], 0.0, 1.0) * (0.5 + 1.5 * vel) * 1.8;
        let table = if self.reed { &REED } else { &TINE };
        for (k, (ratio, share, life)) in table.iter().enumerate() {
            self.m.freq[0][k] = hz * ratio / self.sr;
            self.m.fall[0][k] = fall((decay * life).max(0.03), self.sr);
            self.m.gain[0][k] = share * if k >= 2 { bell } else { 1.0 };
        }
        self.m.tune(1.0);
        let contact = 0.0024 * (0.12f32).powf(hard) * (1.3 - 0.6 * vel);
        let width = (contact * self.sr).min(0.8 * self.sr / hz).max(2.0);
        // Bass tines swing wider than treble ones.
        let reach = (220.0 / hz).powf(0.22).clamp(0.5, 1.3);
        self.swing = vel.powf(1.3) * reach;
        // …but should not be louder for it, and the quick decay of the top
        // notes deserves some help.
        self.level = reach.powf(-1.6) * if self.reed { 1.3 } else { 0.9 };
        let force = 1.0 / Strike::spectrum(self.m.freq[0][0], width).max(0.05);
        self.strike.hit(width, self.swing * force / 1.25);
        self.thump = 0.03 * vel;
        self.idle = false;
    }
}

impl Kernel for EPiano {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let slow = 1.0 / (0.005 * self.sr);
        let thump_k = (-1.0 / (0.006 * self.sr)).exp();
        let felt = Dull::new(0.12, self.sr);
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
            if self.idle {
                out[0][i] = 0.0;
                self.last = 0.0;
                continue;
            }
            for k in 0..3 {
                self.pickup[k] += (self.goal[k] - self.pickup[k]) * slow;
            }
            let (im, re) = self.m.tick(self.strike.next(), self.keep);
            let x: f32 = im.iter().sum();
            // Speed relative to the fundamental's: overtones move faster.
            let v = re[0]
                + re[1]
                + 2.5 * (re[2] + re[3])
                + 4.0 * (re[4] + re[7])
                + 2.0 * re[5]
                + 0.4 * re[6];
            self.x = x.clamp(-4.0, 4.0);
            self.lp = felt.next(self.lp, self.rng.bipolar() * self.thump);
            self.thump *= thump_k;
            let y =
                self.sense(self.x, v, self.pickup[0], self.pickup[1]) * self.pickup[2] * self.level;
            self.last = self.dc.next(y) + self.lp;
            out[0][i] = self.last + self.slip.next();
        }
    }
    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.m.clear();
        self.strike = Strike::default();
        self.trig = Edge::default();
        self.count = 0;
        self.base = 0.0;
        self.hz = 0.0;
        self.thump = 0.0;
        self.lp = 0.0;
        self.x = 0.0;
        self.last = 0.0;
        self.slip.clear();
        self.dc.clear();
        self.idle = true;
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let v = [self.x, self.m.energy().sqrt()];
        let n = out.len().min(2);
        out[..n].copy_from_slice(&v[..n]);
        n
    }
}

#[cfg(test)]
mod tests {
    use crate::osc::measure::*;
    use crate::testkit::*;
    use crate::{Config, SamplePool};
    const SR: f32 = 48_000.0;

    fn tine(mode: u32, inputs: &[(&str, &[f32])], n: usize) -> Vec<f32> {
        let cfg = Config {
            mode,
            ..Default::default()
        };
        let mut k = make("epiano", &cfg, SR, &SamplePool::default());
        let mut t = vec![0.0; n];
        t[0] = 1.0;
        let mut v = vec![("trig", t.as_slice())];
        v.extend_from_slice(inputs);
        run("epiano", k.as_mut(), &v, n).remove(0)
    }

    #[test]
    fn keyboard() {
        for mode in 0..2 {
            for note in (28..=96).step_by(6) {
                let hz = crate::math::note_to_hz(note as f32);
                let x = tine(mode, &[("hz", &[hz])], 96_000);
                let c = cents_off(&x[2000..60_000], hz, SR);
                let l = db(rms(&x[..12_000]));
                let a = alias_db(&x[16_000..], hz, SR);
                println!(
                    "{mode} {note}: {c:.2} cents, {l:.1} dB, peak {:.2}, unrelated {a:.0} dB",
                    peak(&x)
                );
                assert!(c.abs() < 2.0 && (-18.0..-9.0).contains(&l) && peak(&x) < 1.6);
            }
        }
    }

    #[test]
    fn barks_with_velocity() {
        for mode in 0..2 {
            let ratio = |v: f32| {
                let x = tine(mode, &[("velocity", &[v]), ("bell", &[0.0])], 24_000);
                let h: f32 = (2..9)
                    .map(|n| tone(&x[2000..], 220.0 * n as f32, SR).powi(2))
                    .sum();
                db(h.sqrt() / tone(&x[2000..], 220.0, SR))
            };
            println!(
                "mode {mode}: harmonics soft {:.0}, hard {:.0} dB",
                ratio(0.2),
                ratio(1.0)
            );
            assert!(ratio(1.0) > ratio(0.2) + 6.0);
        }
    }

    #[test]
    fn restrike_is_clean() {
        let n = 30_000;
        let mut t = vec![0.0; n];
        (t[0], t[15_003]) = (1.0, 1.0);
        let hz: Vec<f32> = (0..n)
            .map(|i| if i < 15_003 { 110.0 } else { 146.8 })
            .collect();
        let mut k = make("epiano", &Config::default(), SR, &SamplePool::default());
        let x = run(
            "epiano",
            k.as_mut(),
            &[("trig", &t), ("hz", &hz), ("bell", &[0.0])],
            n,
        )
        .remove(0);
        let (a, b) = (max_step(&x[..3000]), max_step(&x[14_990..18_000]));
        println!("steps {a:.4} {b:.4}");
        assert!(b < 2.0 * a);
    }
}
