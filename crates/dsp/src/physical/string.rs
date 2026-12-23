//! Plucked string: a waveguide loop with separate control of the decay of the
//! fundamental and of the highs, stiffness, plucking point and body.

use super::line::{Doze, Line, Loss, MIN_DELAY, allpass_delay};
use super::modes::{Modes, Strike, fall};
use crate::kernel::{Config, Kernel, KernelDef, MakeCtx, Rng, port};
use crate::osc::LEVEL;
use crate::osc::util::{DcBlock, Edge, bi, fin, lane_seed};

pub const DEF: KernelDef = KernelDef {
    kind: "string",
    title: "String",
    group: "physical",
    doc: "A plucked string you can also drive with any sound through `in`. Config mode picks the body: 0 guitar, 1 bass, 2 small and bright, 3 metal resonator.",
    inputs: &[
        port("hz", 220.0, 30.0, 2000.0, "pitch; bend it freely"),
        port("trig", 0.0, 0.0, 1.0, "plucks"),
        port("velocity", 0.8, 0.0, 1.0, "louder and brighter"),
        port(
            "gate",
            1.0,
            0.0,
            1.0,
            "below ½ the string is muted over `release`",
        ),
        port(
            "in",
            0.0,
            -1.0,
            1.0,
            "excites the string where it is plucked",
        ),
        port(
            "position",
            0.18,
            0.02,
            0.5,
            "plucking point: near 0 thin, 0.5 hollow",
        ),
        port("hardness", 0.55, 0.0, 1.0, "0 thumb, 0.5 fingertip, 1 pick"),
        port(
            "noise",
            0.25,
            0.0,
            1.0,
            "irregularity of the pluck: every note a little different",
        ),
        port(
            "decay",
            4.0,
            0.1,
            20.0,
            "seconds to −60 dB at the fundamental",
        ),
        port(
            "damping",
            0.5,
            0.0,
            1.0,
            "how much sooner the highs die: 0 steel, 1 felt",
        ),
        port(
            "stiffness",
            0.1,
            0.0,
            1.0,
            "spreads the overtones: wire, bar, almost bell",
        ),
        port("release", 0.12, 0.01, 2.0, "seconds to −60 dB when muted"),
        port("body", 0.4, 0.0, 1.0, "resonance of the instrument's body"),
    ],
    outputs: &["out"],
    telemetry: "one period of the string's wave (as many points as fit)",
    make: |c, cfg| Box::new(PluckedString::new(c, cfg)),
};

const HOP: u32 = 16;
const STAGES: usize = 4;
const LONG_HOP: u32 = 12 * HOP;
/// A change of loop length, in frames, that has to be hidden.
const JUMP: f32 = 0.75;

/// (Hz, T60 seconds, gain) of the resonances that make a body.
type Body = [(f32, f32, f32); 8];
const BODIES: [Body; 4] = [
    [
        (98.0, 0.16, 1.0),
        (196.0, 0.12, 0.9),
        (248.0, 0.10, 0.5),
        (390.0, 0.08, 0.55),
        (560.0, 0.06, 0.4),
        (820.0, 0.045, 0.3),
        (1450.0, 0.03, 0.3),
        (2600.0, 0.02, 0.35),
    ],
    [
        (62.0, 0.12, 1.0),
        (105.0, 0.12, 0.9),
        (170.0, 0.09, 0.6),
        (310.0, 0.07, 0.4),
        (640.0, 0.04, 0.3),
        (980.0, 0.03, 0.25),
        (1700.0, 0.02, 0.2),
        (2400.0, 0.02, 0.15),
    ],
    [
        (280.0, 0.09, 0.9),
        (440.0, 0.08, 1.0),
        (560.0, 0.07, 0.6),
        (870.0, 0.05, 0.5),
        (1250.0, 0.04, 0.45),
        (2100.0, 0.03, 0.5),
        (3100.0, 0.02, 0.5),
        (4600.0, 0.015, 0.3),
    ],
    [
        (180.0, 0.30, 0.6),
        (410.0, 0.35, 0.8),
        (655.0, 0.35, 0.8),
        (980.0, 0.3, 0.7),
        (1510.0, 0.25, 0.7),
        (2230.0, 0.2, 0.6),
        (3390.0, 0.15, 0.5),
        (5100.0, 0.1, 0.4),
    ],
];

/// The fixed resonances an instrument adds to its strings.
pub(crate) struct BodyFilter {
    m: Modes<1>,
}

impl BodyFilter {
    pub fn new(kind: usize, sr: f32) -> Self {
        let mut m = Modes::<1>::new();
        for (k, (hz, t60, g)) in BODIES[kind % BODIES.len()].into_iter().enumerate() {
            m.freq[0][k] = hz / sr;
            m.fall[0][k] = fall(t60, sr);
            // Peak gain of a resonator is 1/(1 − r); aim for `g` at the peak.
            m.gain[0][k] = g * 2.0 * (1.0 - m.fall[0][k].exp2());
        }
        m.tune(1.0);
        Self { m }
    }
    #[inline(always)]
    pub fn next(&mut self, x: f32, amount: f32) -> f32 {
        let (_, re) = self.m.tick(x, 1.0);
        // Alternate signs, so neighbours don't cancel between their peaks.
        let sum = re[0] - re[1] + re[2] - re[3] + re[4] - re[5] + re[6] - re[7];
        x * (1.0 - 0.45 * amount) + sum * amount * 1.1
    }
    pub fn clear(&mut self) {
        self.m.clear();
    }
}

struct PluckedString {
    sr: f32,
    seed: u64,
    rng: Rng,
    line: Line,
    lp: f32,
    ap: [f32; STAGES],
    /// Loop coefficients now, and their change per sample.
    loss: f32,
    gain: f32,
    disp: f32,
    comp: f32,
    slope: [f32; 4],
    count: u32,
    fresh: bool,
    /// Loop length in use; big jumps crossfade from the old one.
    d: f32,
    old: f32,
    fade: f32,
    strike: Strike,
    /// Noise burst left in this pluck, frames, and its level and tone.
    burst: f32,
    burst_gain: f32,
    burst_lp: [f32; 2],
    burst_k: f32,
    point: f32,
    trig: Edge,
    body: BodyFilter,
    dc: DcBlock,
    doze: Doze,
}

impl PluckedString {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let sr = c.sample_rate;
        let seed = lane_seed(c);
        Self {
            sr,
            seed,
            rng: Rng::new(seed),
            line: Line::new(sr / 18.0),
            lp: 0.0,
            ap: [0.0; STAGES],
            loss: 0.0,
            gain: 0.0,
            disp: 0.0,
            comp: 0.0,
            slope: [0.0; 4],
            count: 0,
            fresh: true,
            d: 100.0,
            old: 100.0,
            fade: 0.0,
            strike: Strike::default(),
            burst: 0.0,
            burst_gain: 0.0,
            burst_lp: [0.0; 2],
            burst_k: 1.0,
            point: 0.2,
            trig: Edge::default(),
            body: BodyFilter::new(cfg.mode as usize, sr),
            dc: DcBlock::new(sr),
            doze: Doze::default(),
        }
    }

    /// Loop filter for the ports at frame `i`, ramped to over `HOP` frames.
    fn control(&mut self, inp: &[&[f32]], i: usize) {
        let sr = self.sr;
        let hz = fin(inp[0][i], 18.0, 0.2 * sr);
        let w = std::f32::consts::TAU * hz / sr;
        let open = inp[3][i] > 0.5;
        let decay = fin(inp[8][i], 0.02, 120.0);
        let decay = if open {
            decay
        } else {
            decay.min(fin(inp[11][i], 0.005, 120.0))
        };
        let damping = fin(inp[9][i], 0.0, 1.0);
        // Highs are pinned at one frequency, so the brightness of the decay
        // is the same all over the keyboard.
        let high = (4000.0f32).max(5.0 * hz).min(0.42 * sr);
        let ratio = 0.7 * (-4.0 * damping).exp();
        let per_turn = |t60: f32| (-6.9078 / (t60 * hz)).exp();
        let g0 = per_turn(decay);
        let target = (per_turn(decay * ratio) / g0).clamp(0.02, 0.9999);
        let loss = Loss::with_gain(target, std::f32::consts::TAU * high / sr);
        let gain = (g0 / loss.gain(w)).min(0.999_99);
        // Stiffness, as far as the period has room for its delay.
        let period = sr / hz;
        let stiff = fin(inp[10][i], 0.0, 1.0);
        let room = ((period - MIN_DELAY - loss.delay(w) - 1.0) / STAGES as f32).max(1.0);
        let most = (room - 1.0) / (room + 1.0);
        let c = -(stiff.sqrt() * 0.85).min(most * 0.9);
        let comp = loss.delay(w) + STAGES as f32 * allpass_delay(c, w);
        let to = [loss.a, gain, c, comp];
        self.count = HOP;
        if self.fresh {
            [self.loss, self.gain, self.disp, self.comp] = to;
            self.slope = [0.0; 4];
            self.d = period - comp;
            self.fresh = false;
        } else {
            // Lifting or lowering a damper changes the length of the loop by
            // many frames. Getting there in no time would tear the wave.
            if (comp - self.comp).abs() > JUMP {
                self.count = LONG_HOP;
            }
            let k = 1.0 / self.count as f32;
            let now = [self.loss, self.gain, self.disp, self.comp];
            self.slope = std::array::from_fn(|j| (to[j] - now[j]) * k);
        }
    }

    /// Forget everything that moves.
    fn silence(&mut self) {
        self.line.clear();
        self.lp = 0.0;
        self.ap = [0.0; STAGES];
        self.count = 0;
        self.fresh = true;
        self.fade = 0.0;
        self.strike = Strike::default();
        self.burst = 0.0;
        self.burst_lp = [0.0; 2];
        self.body.clear();
        self.dc.clear();
    }

    fn pluck(&mut self, inp: &[&[f32]], i: usize) {
        let vel = fin(inp[2][i], 0.0, 1.0);
        let hard = fin(inp[6][i], 0.0, 1.0);
        let noise = fin(inp[7][i], 0.0, 1.0);
        let period = self.sr / fin(inp[0][i], 18.0, 0.2 * self.sr);
        // Contact from 3 ms (thumb) to 0.1 ms (pick), shorter when harder hit,
        // and never so long that the fundamental itself is lost.
        // Heavy strings take longer to leave the finger.
        let heavy = (period * 220.0 / self.sr).max(1.0).powf(0.45);
        let contact = 0.003 * (0.033f32).powf(hard) * (1.35 - 0.5 * vel) * heavy;
        let width = (contact * self.sr).min(0.55 * period).max(2.0);
        // Two pulses of this width per period should carry the wanted level.
        // Short strings fade so fast that they need a head start.
        let quick = (self.sr / period / 350.0).max(1.0).powf(0.4);
        let level = LEVEL * 1.45 * quick * vel.powf(1.4);
        let height = level / (0.75 * width / period).sqrt();
        self.strike
            .hit(width, 0.5 * height * width * (1.0 - 0.75 * noise));
        self.burst = period;
        self.burst_k = (1.0 - (-5.0 / width).exp()).clamp(0.02, 1.0);
        self.burst_gain = level * 1.3 * noise / self.burst_k.sqrt();
        self.point = fin(inp[5][i], 0.0, 1.0) + (self.rng.bipolar() * 0.015) * noise;
    }
}

impl Kernel for PluckedString {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let most = self.line.max_delay();
        for i in 0..out[0].len() {
            let hit = self.trig.rise(inp[1][i]);
            if self.doze.sleeps(hit || inp[4][i] != 0.0) {
                out[0][i] = 0.0;
                continue;
            }
            if self.count == 0 || hit {
                self.control(inp, i);
            }
            if hit {
                self.pluck(inp, i);
            }
            self.count -= 1;
            self.loss += self.slope[0];
            self.gain += self.slope[1];
            self.disp += self.slope[2];
            self.comp += self.slope[3];

            let period = self.sr / fin(inp[0][i], 18.0, 0.2 * self.sr);
            let d = (period - self.comp).max(MIN_DELAY).min(most);
            if self.fade <= 0.0 && (d - self.d).abs() > JUMP.min(0.04 * self.d) {
                self.old = self.d;
                self.fade = 1.0;
            }
            self.d = d;
            let mut y = self.line.read(d);
            if self.fade > 0.0 {
                y += (self.line.read(self.old) - y) * self.fade;
                self.fade -= 1.0 / (0.004 * self.sr);
            }
            self.lp = y + (self.lp - y) * self.loss;
            y = self.lp * self.gain;
            for s in &mut self.ap {
                // Transposed form: one state per stage.
                let v = self.disp * y + *s;
                *s = y - self.disp * v;
                y = v;
            }

            let mut x = bi(inp[4][i], 4.0) + self.strike.next();
            if self.burst > 0.0 {
                self.burst -= 1.0;
                let n = self.rng.bipolar();
                self.burst_lp[0] += (n - self.burst_lp[0]) * self.burst_k;
                self.burst_lp[1] += (self.burst_lp[0] - self.burst_lp[1]) * self.burst_k;
                x += self.burst_lp[1] * self.burst_gain;
            }
            y = bi(y, 16.0);
            self.line.push(y + x);
            if x != 0.0 {
                // The wave towards the other end returns inverted.
                let point = if hit || self.strike.active() || self.burst > 0.0 {
                    self.point
                } else {
                    fin(inp[5][i], 0.0, 1.0)
                };
                self.line.add(1.0 + point.clamp(0.01, 0.99) * d, -x);
            }
            let v = self.dc.next(y);
            let v = self.body.next(v, fin(inp[12][i], 0.0, 1.0));
            out[0][i] = v;
            if self.doze.hear(v.abs().max(y.abs()), d) {
                self.silence();
            }
        }
    }

    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.silence();
        self.trig = Edge::default();
        self.doze = Doze::default();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let k = (self.d - MIN_DELAY).max(0.0) / out.len().max(1) as f32;
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.line.read(MIN_DELAY + i as f32 * k);
        }
        out.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SamplePool;
    use crate::osc::measure::*;
    use crate::testkit::*;
    const SR: f32 = 48_000.0;

    fn pluck(inputs: &[(&str, &[f32])], n: usize) -> Vec<f32> {
        let mut k = make("string", &Config::default(), SR, &SamplePool::default());
        let mut t = vec![0.0; n];
        t[0] = 1.0;
        let mut v = vec![("trig", t.as_slice())];
        v.extend_from_slice(inputs);
        run("string", k.as_mut(), &v, n).remove(0)
    }

    #[test]
    fn plucked_again_without_a_tear() {
        let n = 24_000;
        // The sharpest corner of the wave.
        let snap = |x: &[f32]| x.windows(3).fold(0.0f32, |m, w| m.max((w[2] - 2.0 * w[1] + w[0]).abs()));
        // Muted before the second pluck or not, on the same pitch or a little off.
        for (muted, second) in [(false, 98.0), (true, 98.0), (false, 97.0), (true, 97.0), (true, 110.0)] {
            let mut t = vec![0.0; n];
            (t[0], t[4320]) = (1.0, 1.0);
            let gate: Vec<f32> = (0..n).map(|i| !(muted && (2880..4320).contains(&i)) as u8 as f32).collect();
            let hz: Vec<f32> = (0..n).map(|i| if i < 4320 { 98.0 } else { second }).collect();
            let mut k = make("string", &Config::default(), SR, &SamplePool::default());
            let x = run("string", k.as_mut(), &[("trig", &t), ("gate", &gate), ("hz", &hz), ("noise", &[0.0]), ("body", &[0.0])], n).remove(0);
            let (first, again) = (snap(&x[..2880]), snap(&x[2880..]));
            assert!(again < first * 1.8, "muted {muted}, then {second} Hz: {again} against {first}");
        }
    }

    #[test]
    fn in_tune_across_the_neck() {
        for sr_note in (28..=96).step_by(4) {
            let hz = crate::math::note_to_hz(sr_note as f32);
            for (damping, stiffness) in [(0.4, 0.1), (0.0, 0.0), (0.8, 0.5)] {
                let x = pluck(
                    &[
                        ("hz", &[hz]),
                        ("damping", &[damping]),
                        ("stiffness", &[stiffness]),
                        ("body", &[0.0]),
                    ],
                    48_000,
                );
                let c = cents_off(&x[2400..40_000], hz, SR);
                if stiffness == 0.1 {
                    println!(
                        "{sr_note}: {c:.2} cents, first 0.3 s {:.1} dB, peak {:.2}",
                        db(rms(&x[..14_400])),
                        peak(&x)
                    );
                }
                assert!(c.abs() < 2.0, "{sr_note} d{damping} s{stiffness}: {c}");
            }
        }
    }

    #[test]
    fn decay_times_are_true() {
        for (hz, t60) in [
            (110.0f32, 2.0f32),
            (440.0, 1.0),
            (440.0, 6.0),
            (1760.0, 1.5),
        ] {
            let x = pluck(
                &[("hz", &[hz]), ("decay", &[t60]), ("body", &[0.0])],
                96_000,
            );
            let (a, b) = (
                tone(&x[9600..19_200], hz, SR),
                tone(&x[57_600..67_200], hz, SR),
            );
            let got = 60.0 / (db(a) - db(b));
            println!("{hz} Hz, wanted {t60}: {got:.2} s");
            assert!((got / t60 - 1.0).abs() < 0.08, "{got} vs {t60}");
        }
        let gate: Vec<f32> = (0..48_000).map(|i| (i < 24_000) as u8 as f32).collect();
        let x = pluck(&[("gate", &gate), ("decay", &[8.0])], 48_000);
        assert!(db(rms(&x[24_000 + 7200..24_000 + 9600])) < db(rms(&x[20_000..24_000])) - 45.0);
    }

    #[test]
    fn repluck_and_pitch_jumps_do_not_click() {
        let n = 48_000;
        let mut t = vec![0.0; n];
        (t[0], t[20_000]) = (1.0, 1.0);
        let hz: Vec<f32> = (0..n)
            .map(|i| if i < 20_000 { 110.0 } else { 185.0 })
            .collect();
        let soft: [(&str, &[f32]); 4] = [
            ("hardness", &[0.0]),
            ("noise", &[0.0]),
            ("stiffness", &[0.0]),
            ("damping", &[0.9]),
        ];
        let mut k = make("string", &Config::default(), SR, &SamplePool::default());
        let mut v: Vec<(&str, &[f32])> = vec![("trig", &t), ("hz", &hz)];
        v.extend_from_slice(&soft);
        let x = run("string", k.as_mut(), &v, n).remove(0);
        println!(
            "steps: first {:.4}, second {:.4}",
            max_step(&x[..2000]),
            max_step(&x[19_900..22_000])
        );
        assert!(max_step(&x[19_900..22_000]) < 1.6 * max_step(&x[..2000]));
        // Vibrato stays free of zipper noise.
        let vib: Vec<f32> = (0..n)
            .map(|i| 220.0 * (1.0 + 0.02 * (i as f32 * 0.0007).sin()))
            .collect();
        let x = pluck(&[("hz", &vib), ("damping", &[1.0])], n);
        let (bin, a) = spectrum(&x[14_000..], SR);
        let hiss: f32 = a[(9000.0 / bin) as usize..]
            .iter()
            .map(|v| v * v)
            .sum::<f32>()
            .sqrt();
        let ring = db(rms(&x[14_000..]));
        println!("ringing at {ring:.0} dB, ");
        assert!(ring > -45.0);
        println!("vibrato hiss {:.0} dB", db(hiss));
        assert!(db(hiss) < -75.0);
    }

    #[test]
    fn sleeps_in_silence_and_wakes_unchanged() {
        let n = 96_000;
        let (mut t, mut late) = (vec![0.0; n], vec![0.0; n]);
        (t[0], t[90_000], late[90_000]) = (1.0, 1.0, 1.0);
        let gate: Vec<f32> = (0..n).map(|i| !(4000..80_000).contains(&i) as u8 as f32).collect();
        // No randomness, or the second pluck could not equal a first one.
        let play = |t: &[f32]| {
            let mut k = make("string", &Config::default(), SR, &SamplePool::default());
            run("string", k.as_mut(), &[("trig", t), ("gate", &gate), ("noise", &[0.0])], n).remove(0)
        };
        let (x, fresh) = (play(&t), play(&late));
        assert!(peak(&x[..4000]) > 0.05);
        assert!(x[60_000..90_000].iter().all(|v| *v == 0.0), "still computing");
        assert!(x[90_000..].iter().zip(&fresh[90_000..]).all(|(a, b)| a == b));
    }

    #[test]
    fn rings_forever_without_blowing_up() {
        for hz in [30.0f32, 800.0, 4000.0] {
            let x = pluck(
                &[
                    ("hz", &[hz]),
                    ("decay", &[120.0]),
                    ("damping", &[0.0]),
                    ("stiffness", &[1.0]),
                ],
                480_000,
            );
            assert!(peak(&x[400_000..]) <= peak(&x[..100_000]) * 1.001, "{hz}");
        }
    }
}
