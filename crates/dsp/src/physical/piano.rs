//! Piano: up to three strings per note as banks of partials.
//!
//! Partials get their stiffness-stretched frequencies and individual decays
//! directly. The hammer is a force pulse whose width follows felt hardness,
//! note and velocity, so touch changes the tone, not just the level. Strings
//! of a note differ slightly in pitch and strongly in decay, which gives the
//! quick drop and long, slowly beating aftersound of a real piano.

use super::modes::{Modes, Spread, Strike, fall};
use crate::kernel::{Kernel, KernelDef, MakeCtx, Rng, port};
use crate::osc::LEVEL;
use crate::osc::util::{Declick, Dull, Edge, fin, lane_seed};

pub const DEF: KernelDef = KernelDef {
    kind: "piano",
    title: "Piano strings",
    group: "physical",
    doc: "Felt hammer on two or three strings per note, with inharmonicity, double decay, dampers and the knock of the action. `hardness` goes from a muffled felt piano to a bright concert grand.",
    inputs: &[
        port("hz", 261.63, 27.5, 4186.0, "pitch"),
        port("trig", 0.0, 0.0, 1.0, "hammer blow"),
        port("velocity", 0.7, 0.0, 1.0, "louder and brighter"),
        port(
            "gate",
            1.0,
            0.0,
            1.0,
            "below ½ the damper falls, unless the pedal is down",
        ),
        port("pedal", 0.0, 0.0, 1.0, "above ½ holds the dampers up"),
        port(
            "hardness",
            0.35,
            0.0,
            1.0,
            "0 thick felt, 0.6 grand, 1 tacks",
        ),
        port(
            "decay",
            9.0,
            0.5,
            30.0,
            "seconds to −60 dB for middle C; bass rings longer, treble shorter",
        ),
        port(
            "detune",
            0.2,
            0.0,
            1.0,
            "between the strings: 0 perfect, 0.2 tuned, 1 saloon",
        ),
        port("stretch", 1.0, 0.0, 6.0, "stiffness of the wire, 1 = real"),
        port("release", 0.25, 0.02, 3.0, "seconds the dampers take"),
        port("knock", 0.35, 0.0, 1.0, "wood and mechanics"),
        port("width", 0.7, 0.0, 1.0, "stereo width"),
    ],
    outputs: &["left", "right"],
    telemetry: "summed amplitude of the first partials (as many as fit, up to 32)",
    make: |c, _| Box::new(Piano::new(c)),
};

const GROUPS: usize = 16;
const MODES: usize = GROUPS * 8;
const HOP: u32 = 32;

struct Piano {
    sr: f32,
    seed: u64,
    rng: Rng,
    m: Modes<GROUPS>,
    knock: Modes<1>,
    strike: Strike,
    spread: Spread,
    trig: Edge,
    count: u32,
    strings: usize,
    /// Pitch the partials were laid out for, and the current one.
    base: f32,
    hz: f32,
    /// Decay, detune and stretch the partials were laid out with.
    knobs: [f32; 3],
    keep: f32,
    knock_gain: f32,
    noise: f32,
    noise_k: f32,
    lp: f32,
    slip: [Declick; 2],
    last: (f32, f32),
    idle: bool,
}

/// Stiffness coefficient of a well-scaled piano.
fn inharmonicity(hz: f32) -> f32 {
    // Lowest around the bass break, rising steeply into the treble.
    let x = (hz / 130.0).log2();
    1.6e-4 * (1.15 * x.max(0.0)).exp2() + 1.2e-4 * (-x).max(0.0)
}

/// What the soundboard makes of a partial at `hz`: nothing much below 60 Hz,
/// uneven in the middle, falling at the top.
fn soundboard(hz: f32) -> f32 {
    let low = hz * hz / (hz * hz + 75.0 * 75.0);
    let x = hz.max(20.0).ln();
    let ripple =
        (x * 9.1).sin() * 0.16 + (x * 23.7 + 1.0).sin() * 0.14 + (x * 51.3 + 2.0).sin() * 0.1;
    low * (1.0 + ripple) / (1.0 + (hz / 5200.0).powi(2)).sqrt()
}

impl Piano {
    fn new(c: &MakeCtx) -> Self {
        let sr = c.sample_rate;
        let seed = lane_seed(c);
        let mut knock = Modes::<1>::new();
        const WOOD: [(f32, f32, f32); 8] = [
            (72.0, 0.16, 1.0),
            (118.0, 0.14, 0.9),
            (173.0, 0.1, 0.7),
            (246.0, 0.08, 0.6),
            (331.0, 0.07, 0.45),
            (472.0, 0.05, 0.35),
            (742.0, 0.035, 0.25),
            (1130.0, 0.025, 0.2),
        ];
        for (k, (hz, t60, g)) in WOOD.into_iter().enumerate() {
            knock.freq[0][k] = hz / sr;
            knock.fall[0][k] = fall(t60, sr);
            knock.gain[0][k] = g;
        }
        knock.tune(1.0);
        Self {
            sr,
            seed,
            rng: Rng::new(seed),
            m: Modes::new(),
            knock,
            strike: Strike::default(),
            spread: Spread::new(),
            trig: Edge::default(),
            count: 0,
            strings: 1,
            base: 0.0,
            hz: 0.0,
            knobs: [0.0; 3],
            keep: 1.0,
            knock_gain: 0.0,
            noise: 0.0,
            noise_k: 0.0,
            lp: 0.0,
            slip: [Declick::new(0.004, sr); 2],
            last: (0.0, 0.0),
            idle: true,
        }
    }

    fn knobs(inp: &[&[f32]], i: usize) -> [f32; 3] {
        [fin(inp[6][i], 0.05, 120.0), fin(inp[7][i], 0.0, 1.0), fin(inp[8][i], 0.0, 20.0)]
    }

    /// Lay out strings and partials for a new note.
    fn build(&mut self, inp: &[&[f32]], i: usize, hz: f32) {
        self.base = hz;
        self.hz = hz;
        self.knobs = Self::knobs(inp, i);
        let [decay, detune, stretch] = self.knobs;
        let top = (0.46 * self.sr).min(11_000.0);
        let wanted = (top / hz) as usize + 1;
        self.strings = if hz < 55.0 {
            1
        } else if hz < 130.0 {
            2
        } else {
            3
        };
        let per = (MODES / self.strings).min(wanted.next_multiple_of(8 / gcd(self.strings, 8)));
        self.m.used = (per * self.strings).div_ceil(8).min(GROUPS);
        let b = inharmonicity(hz) * stretch;
        let first = decay * (hz / 261.63).powf(if hz < 261.63 { -0.45 } else { -0.85 });
        let cents = 0.35 * detune + 9.0 * detune * detune;
        // (pitch offset, share of the blow, decay): the first string couples
        // best to the bridge and is spent first.
        const STRINGS: [[(f32, f32, f32); 3]; 3] = [
            [(0.0, 1.0, 1.0), (0.0, 0.0, 1.0), (0.0, 0.0, 1.0)],
            [(-0.5, 0.62, 0.55), (0.75, 0.42, 1.25), (0.0, 0.0, 1.0)],
            [(0.1, 0.55, 0.45), (-1.0, 0.36, 1.05), (0.9, 0.32, 1.35)],
        ];
        let set = &STRINGS[self.strings - 1];
        let point = 0.122;
        let norm = (1.0 + b).sqrt();
        for slot in 0..self.m.used * 8 {
            let (g, j) = (slot / 8, slot % 8);
            let n = (slot / self.strings + 1) as f32;
            let (offset, share, life) = set[slot % self.strings];
            let f = n * hz * (1.0 + b * n * n).sqrt() / norm;
            let f = f * (offset * cents / 1200.0).exp2();
            // Losses to the air and in the wire grow with frequency.
            let khz = f * 1e-3;
            let t60 = 1.0 / (1.0 / (first * life) + 0.035 * khz + 0.028 * khz * khz);
            let shape = (std::f32::consts::PI * n * point).sin();
            let shape = shape.abs().max(0.04).copysign(shape);
            self.m.freq[g][j] = f / self.sr;
            self.m.fall[g][j] = fall(t60, self.sr);
            self.m.gain[g][j] = if f < top {
                share * shape * soundboard(f)
            } else {
                0.0
            };
        }
        self.m.tune(1.0);
    }

    fn control(&mut self, inp: &[&[f32]], i: usize) {
        let hz = fin(inp[0][i], 16.0, 0.4 * self.sr);
        if hz != self.hz && self.base > 0.0 {
            self.hz = hz;
            self.m.tune(hz / self.base);
        }
        let held = inp[3][i] > 0.5 || inp[4][i] > 0.5 || self.hz > 1500.0;
        self.keep = if held {
            1.0
        } else {
            fall(fin(inp[9][i], 0.005, 60.0), self.sr).exp2()
        };
        self.spread.set(fin(inp[11][i], 0.0, 1.0));
        self.idle = !self.strike.active()
            && self.noise < 1e-6
            && self.m.energy() + self.knock.energy() < 1e-11;
    }

    fn hit(&mut self, inp: &[&[f32]], i: usize) {
        let hz = fin(inp[0][i], 16.0, 0.4 * self.sr);
        let vel = fin(inp[2][i], 0.0, 1.0);
        let hard = fin(inp[5][i], 0.0, 1.0);
        if (hz / self.base.max(1.0) - 1.0).abs() > 0.004 || self.idle {
            // A different key: the strings of the old one stop here.
            self.slip[0].jump(self.last.0, 0.0);
            self.slip[1].jump(self.last.1, 0.0);
            self.m.clear();
            self.build(inp, i, hz);
        } else {
            // Same key again: the felt soaks up part of what still rings.
            for v in self.m.re.iter_mut().chain(self.m.im.iter_mut()).flatten() {
                *v *= 0.75;
            }
            // Its knobs were turned: the partials move and ring on.
            if self.knobs != Self::knobs(inp, i) {
                self.build(inp, i, self.base);
                self.hz = hz;
                self.m.tune(hz / self.base);
            }
        }
        // Contact time: about 4 ms in the bass, under 1 at the top; felt
        // stiffens as it is compressed, so hard blows are shorter.
        let contact = 0.0046
            * (hz / 55.0).max(0.5).powf(-0.36)
            * (0.17f32).powf(hard - 0.35)
            * (1.45 - 0.85 * vel);
        let width = (contact * self.sr).min(0.9 * self.sr / hz).max(2.0);
        let level = LEVEL
            * [1.6, 1.35, 1.25][self.strings - 1]
            * (hz / 1000.0).max(1.0).powf(0.25)
            * vel.powf(1.5);
        let force = self.m.loudness(1.0, |f| Strike::spectrum(f, width));
        self.strike.hit(width, level * force);
        self.knock_gain = fin(inp[10][i], 0.0, 1.0) * level * 0.5 / (level * force).max(1e-9);
        self.noise = fin(inp[10][i], 0.0, 1.0) * level * 0.12;
        self.noise_k = (-1.0 / (0.004 * self.sr)).exp();
        self.idle = false;
    }
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

impl Kernel for Piano {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let felt = Dull::new(0.25, self.sr);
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
                out[1][i] = 0.0;
                self.last = (0.0, 0.0);
                continue;
            }
            let x = self.strike.next();
            let (im, re) = self.m.tick(x, self.keep);
            self.last = self.spread.mix(&im, &re);
            // The action: a woody thud and a breath of felt.
            self.lp = felt.next(self.lp, self.rng.bipolar() * self.noise);
            self.noise *= self.noise_k;
            let (thud, _) = self.knock.tick(x * self.knock_gain, 1.0);
            let thud = thud.iter().sum::<f32>() + self.lp;
            out[0][i] = self.last.0 + thud + self.slip[0].next();
            out[1][i] = self.last.1 + thud + self.slip[1].next();
        }
    }
    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.m.clear();
        self.knock.clear();
        self.strike = Strike::default();
        self.trig = Edge::default();
        self.count = 0;
        self.base = 0.0;
        self.hz = 0.0;
        self.noise = 0.0;
        self.lp = 0.0;
        self.slip.iter_mut().for_each(Declick::clear);
        self.last = (0.0, 0.0);
        self.idle = true;
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(32);
        out[..n].fill(0.0);
        for slot in 0..(n * self.strings).min(self.m.used * 8) {
            let (g, j) = (slot / 8, slot % 8);
            out[slot / self.strings] += self.m.re[g][j].hypot(self.m.im[g][j]);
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

    fn piano(inputs: &[(&str, &[f32])], n: usize) -> Vec<Vec<f32>> {
        let mut k = make("piano", &Config::default(), SR, &SamplePool::default());
        let mut t = vec![0.0; n];
        t[0] = 1.0;
        let mut v = vec![("trig", t.as_slice())];
        v.extend_from_slice(inputs);
        run("piano", k.as_mut(), &v, n)
    }
    fn centroid(x: &[f32]) -> f32 {
        let (bin, a) = spectrum(x, SR);
        let (n, d) = a
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(n, d), (i, v)| (n + i as f32 * bin * v, d + v));
        n / d
    }

    #[test]
    fn whole_keyboard_is_tuned_level_and_decays() {
        for note in (21..=108).step_by(3) {
            let hz = crate::math::note_to_hz(note as f32);
            let o = piano(
                &[("hz", &[hz]), ("width", &[0.0]), ("knock", &[0.0])],
                144_000,
            );
            let x = &o[0];
            let c = cents_off(&x[2000..60_000], hz, SR);
            let l = db(rms(&x[..12_000]));
            let slope = |a: usize, b: usize| {
                (db(rms(&x[a..a + 4800])) - db(rms(&x[b..b + 4800]))) / ((b - a) as f32 / SR)
            };
            println!(
                "{note}: {c:.2} cents, {l:.1} dB, peak {:.2}, centroid {:.0} Hz, falls {:.0} then {:.0} dB/s",
                peak(x),
                centroid(&x[..32_768]),
                slope(2400, 24_000),
                slope(72_000, 139_000)
            );
            assert!(c.abs() < 3.0, "{note}: {c}");
            assert!((-19.0..-10.0).contains(&l), "{note}: {l}");
            assert!(peak(x) < 1.6);
        }
    }

    #[test]
    fn touch_changes_the_tone() {
        let c = |v: f32, h: f32| {
            centroid(
                &piano(
                    &[("velocity", &[v]), ("hardness", &[h]), ("knock", &[0.0])],
                    32_768,
                )[0],
            )
        };
        println!(
            "centroid soft {:.0}, hard {:.0}, tacks {:.0}",
            c(0.2, 0.35),
            c(1.0, 0.35),
            c(1.0, 1.0)
        );
        assert!(c(1.0, 0.35) > 1.3 * c(0.2, 0.35) && c(1.0, 1.0) > 1.3 * c(1.0, 0.35));
    }

    #[test]
    fn a_repeated_key_follows_the_knobs() {
        let n = 96_000;
        let trig: Vec<f32> = (0..n).map(|i| (i == 0 || i == 24_000) as u8 as f32).collect();
        // The knob goes from one value to another before the second blow.
        let play = |knob: &str, from: f32, to: f32| {
            let way: Vec<f32> = (0..n).map(|i| if i < 24_000 { from } else { to }).collect();
            let mut k = make("piano", &Config::default(), SR, &SamplePool::default());
            run("piano", k.as_mut(), &[("trig", &trig), (knob, &way)], n).remove(0)
        };
        let late = |to: f32| rms(&play("decay", 8.0, to)[72_000..]);
        assert!(late(0.5) < 0.1 * late(8.0), "{} {}", late(0.5), late(8.0));
        // Turned while it rings, without a click.
        let (moved, still) = (max_step(&play("detune", 1.0, 0.2)), max_step(&play("detune", 1.0, 1.0)));
        assert!(moved < 1.3 * still, "{moved} {still}");
    }

    #[test]
    fn dampers_and_new_notes_are_clean() {
        let n = 48_000;
        let gate: Vec<f32> = (0..n).map(|i| (i < 24_000) as u8 as f32).collect();
        let o = piano(&[("gate", &gate)], n);
        assert!(db(rms(&o[0][38_000..40_000])) < db(rms(&o[0][20_000..24_000])) - 45.0);
        let o = piano(&[("gate", &gate), ("pedal", &[1.0])], n);
        assert!(db(rms(&o[0][38_000..40_000])) > db(rms(&o[0][20_000..24_000])) - 12.0);
        let mut t = vec![0.0; n];
        (t[0], t[20_011]) = (1.0, 1.0);
        let hz: Vec<f32> = (0..n)
            .map(|i| if i < 20_011 { 110.0 } else { 164.8 })
            .collect();
        let mut k = make("piano", &Config::default(), SR, &SamplePool::default());
        let x = run(
            "piano",
            k.as_mut(),
            &[("trig", &t), ("hz", &hz), ("hardness", &[0.0])],
            n,
        )
        .remove(0);
        let (a, b) = (max_step(&x[..3000]), max_step(&x[19_990..23_000]));
        println!("steps {a:.4} {b:.4}");
        assert!(b < 2.0 * a);
    }
}
