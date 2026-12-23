//! Phase-modulation operators.

use super::LEVEL;
use super::blep::windowed_sinc;
use super::util::{DcBlock, Declick, Edge, bi, fin, sine};
use crate::kernel::{Config, Kernel, KernelDef, MakeCtx, port};

pub const OP: KernelDef = KernelDef {
    kind: "op",
    title: "Operator",
    group: "oscillator",
    doc: "One FM operator: a sine whose phase can be modulated by others. Output is ±level; feed it to another operator's `pm` or use it as sound.",
    inputs: &[
        port("hz", 220.0, 20.0, 8000.0, "frequency"),
        port("pm", 0.0, -2.0, 2.0, "phase modulation in cycles"),
        port(
            "feedback",
            0.0,
            0.0,
            1.0,
            "self modulation: 0 sine, 0.5 saw-like, 1 noisy",
        ),
        port("level", 1.0, 0.0, 1.0, "output amplitude"),
        port("trig", 0.0, 0.0, 1.0, "restarts the phase without a click"),
    ],
    outputs: &["out"],
    telemetry: "",
    make: |c, _| {
        Box::new(Op {
            sr: c.sample_rate,
            p: 0.0,
            y: [0.0; 2],
            edge: Edge::default(),
            click: Declick::new(0.0015, c.sample_rate),
        })
    },
};

struct Op {
    sr: f32,
    p: f32,
    y: [f32; 2],
    edge: Edge,
    click: Declick,
}

impl Kernel for Op {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let f = bi(inp[0][i] / self.sr, 0.5);
            // Averaging two samples keeps strong feedback from ringing at
            // half the sample rate.
            let fb = 0.17 * fin(inp[2][i], 0.0, 1.5) * (self.y[0] + self.y[1]);
            let pm = bi(inp[1][i], 1000.0) + fb;
            if self.edge.rise(inp[4][i]) {
                let old = sine(self.p + pm);
                self.p = 0.0;
                self.click.jump(old, sine(pm));
            }
            let y = sine(self.p + pm);
            self.y = [y, self.y[0]];
            self.p += f;
            self.p -= self.p.floor();
            out[0][i] = (y + self.click.next()) * bi(inp[3][i], 100.0);
        }
    }
    fn reset(&mut self) {
        self.p = 0.0;
        self.y = [0.0; 2];
        self.edge = Edge::default();
        self.click.clear();
    }
}

pub const FM4: KernelDef = KernelDef {
    kind: "fm4",
    title: "FM, 4 operators",
    group: "oscillator",
    doc: "Four sine operators modulating each other, 2× oversampled; high notes limit their own modulation before it aliases. Config mode picks one of 12 wirings: 0 stack 4›3›2›1, 1 (3+4)›2›1, 2 4›3›1 + 2›1, 3 4›3 | 2›1, 4 4›all | 1+2+3, 5 (2+3+4)›1, 6 4›3 | 1+2, 7 all carriers, 8 4›(2+3)›1, 9 4›3›2 | 1, 10 4›3›(1+2), 11 ring 4›2›1 + 3›1. Drive the levels with envelopes. Feedback is on operator 4.",
    inputs: &[
        port("hz", 220.0, 20.0, 8000.0, "frequency"),
        port("ratio 1", 1.0, 0.25, 16.0, "operator 1 frequency × hz"),
        port("ratio 2", 1.0, 0.25, 16.0, "operator 2 frequency × hz"),
        port("ratio 3", 2.0, 0.25, 16.0, "operator 3 frequency × hz"),
        port("ratio 4", 1.0, 0.25, 16.0, "operator 4 frequency × hz"),
        port(
            "level 1",
            1.0,
            0.0,
            1.0,
            "operator 1 level; as a modulator 1 = 1.5 cycles",
        ),
        port("level 2", 0.3, 0.0, 1.0, "operator 2 level"),
        port("level 3", 0.2, 0.0, 1.0, "operator 3 level"),
        port("level 4", 0.15, 0.0, 1.0, "operator 4 level"),
        port("feedback", 0.0, 0.0, 1.0, "self modulation of operator 4"),
        port(
            "detune",
            0.1,
            0.0,
            1.0,
            "spreads the operators by up to ±8 cents",
        ),
        port(
            "pm",
            0.0,
            -2.0,
            2.0,
            "extra phase modulation of the carriers, cycles",
        ),
        port("trig", 0.0, 0.0, 1.0, "restarts all phases without a click"),
    ],
    outputs: &["out"],
    telemetry: "amplitude of operators 1..4",
    make: |c, cfg| Box::new(Fm4::new(c, cfg)),
};

/// Bit k of `by[o]`: operator k+1 modulates operator o+1. Modulators always
/// have higher numbers.
struct Algo {
    by: [u8; 4],
    carriers: u8,
}
const fn algo(by: [u8; 4], carriers: u8) -> Algo {
    Algo { by, carriers }
}
const ALGOS: [Algo; 12] = [
    algo([0b0010, 0b0100, 0b1000, 0], 0b0001),
    algo([0b0010, 0b1100, 0, 0], 0b0001),
    algo([0b0110, 0, 0b1000, 0], 0b0001),
    algo([0b0010, 0, 0b1000, 0], 0b0101),
    algo([0b1000, 0b1000, 0b1000, 0], 0b0111),
    algo([0b1110, 0, 0, 0], 0b0001),
    algo([0, 0, 0b1000, 0], 0b0111),
    algo([0, 0, 0, 0], 0b1111),
    algo([0b0110, 0b1000, 0b1000, 0], 0b0001),
    algo([0, 0b0100, 0b1000, 0], 0b0011),
    algo([0b0100, 0b0100, 0b1000, 0], 0b0011),
    algo([0b0110, 0b1000, 0, 0], 0b0001),
];

/// Odd taps of a 23-tap halfband lowpass (the even ones are zero, the centre
/// is ½): −70 dB above 33 kHz at a 96 kHz input rate.
fn halfband() -> [f32; 6] {
    let h: [f64; 6] = std::array::from_fn(|k| windowed_sinc((2 * k + 1) as f64, 12.0, 0.25, 6.5));
    let sum: f64 = h.iter().sum();
    h.map(|v| (v * 0.25 / sum) as f32)
}

struct Decimator {
    h: [f32; 6],
    x: [f32; 48],
    w: usize,
}

impl Decimator {
    fn new() -> Self {
        Self {
            h: halfband(),
            x: [0.0; 48],
            w: 0,
        }
    }
    #[inline(always)]
    fn push(&mut self, a: f32, b: f32) -> f32 {
        // Written twice so the newest 24 are always contiguous.
        for v in [a, b] {
            self.x[self.w] = v;
            self.x[self.w + 24] = v;
            self.w = (self.w + 1) % 24;
        }
        let x: &[f32; 24] = self.x[self.w..self.w + 24].try_into().expect("in range");
        let mut y = 0.5 * x[12];
        for k in 0..6 {
            y += self.h[k] * (x[12 - 2 * k - 1] + x[12 + 2 * k + 1]);
        }
        y
    }
}

struct Fm4 {
    sr: f32,
    /// wires[k][o]: 1 where operator k modulates operator o.
    wires: [[f32; 4]; 4],
    /// 1 for operators that are heard.
    carrier: [f32; 4],
    /// Loudness correction for the number of carriers.
    gain: f32,
    p: [f32; 4],
    amp: [f32; 4],
    y: [f32; 4],
    /// Increments and levels the modulation depths were computed for.
    key: [[f32; 4]; 2],
    index: [f32; 4],
    fb: [f32; 2],
    edge: Edge,
    click: Declick,
    last: f32,
    dec: Decimator,
    dc: DcBlock,
}

impl Fm4 {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let algo = &ALGOS[cfg.mode as usize % ALGOS.len()];
        Self {
            sr: c.sample_rate,
            wires: std::array::from_fn(|k| std::array::from_fn(|o| ((algo.by[o] >> k) & 1) as f32)),
            carrier: std::array::from_fn(|o| ((algo.carriers >> o) & 1) as f32),
            gain: LEVEL * 1.414_2 / (algo.carriers.count_ones() as f32).sqrt(),
            p: [0.0; 4],
            amp: [0.0; 4],
            y: [0.0; 4],
            key: [[f32::NAN; 4]; 2],
            index: [1.5; 4],
            fb: [0.0; 2],
            edge: Edge::default(),
            click: Declick::new(0.0015, c.sample_rate),
            last: 0.0,
            dec: Decimator::new(),
            dc: DcBlock::new(c.sample_rate),
        }
    }

    /// Modulation depth into each operator, in cycles. Normally 1.5, less
    /// where the highest frequency it would sweep up to leaves the
    /// oversampled band: high notes get purer instead of turning into hash.
    /// The entry for operator 4 scales its feedback.
    #[inline(always)]
    fn index(&self, inc: &[f32; 4], amp: &[f32; 4]) -> [f32; 4] {
        // Cycles per (oversampled) sample.
        const ROOM: f32 = 0.34;
        let mut top = [0.0f32; 4];
        let mut index = [1.5f32; 4];
        top[3] = inc[3].abs() * 3.0;
        index[3] = ((0.1 - inc[3].abs()) * 20.0).clamp(0.0, 1.0);
        for o in (0..3).rev() {
            let mut sweep = 1e-9;
            for k in o + 1..4 {
                sweep += self.wires[k][o] * amp[k].abs() * top[k];
            }
            let sweep = sweep * std::f32::consts::TAU * 1.5;
            let fit = ((ROOM - inc[o].abs()).max(0.0) / sweep).min(1.0);
            index[o] = 1.5 * fit;
            top[o] = inc[o].abs() + sweep * fit;
        }
        index
    }

    /// One oversampled step. All four operators are computed at once from
    /// each other's previous outputs; being 10 µs late changes nothing
    /// audible and is several times faster than a chain.
    #[inline(always)]
    fn tick(
        &mut self,
        inc: &[f32; 4],
        amp: &[f32; 4],
        index: &[f32; 4],
        feedback: f32,
        pm: f32,
    ) -> f32 {
        let mut m = [0.0f32; 4];
        for k in 1..4 {
            for o in 0..4 {
                m[o] += self.wires[k][o] * self.y[k];
            }
        }
        let own = 0.17 * feedback * (self.fb[0] + self.fb[1]);
        let mut s = [0.0f32; 4];
        for o in 0..4 {
            let ext = if o == 3 { own } else { 0.0 } + pm * self.carrier[o];
            s[o] = sine(self.p[o] + index[o] * m[o] + ext);
            let p = self.p[o] + inc[o];
            self.p[o] = p - p.floor();
        }
        self.fb = [s[3], self.fb[0]];
        let mut out = 0.0;
        for o in 0..4 {
            self.y[o] = s[o] * amp[o];
            out += self.y[o] * self.carrier[o];
        }
        out
    }
}

impl Kernel for Fm4 {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        const SPREAD: [f32; 4] = [0.0, 1.0, -0.7, 0.45];
        let half = 0.5 / self.sr;
        for i in 0..out[0].len() {
            let f = bi(inp[0][i] * half, 0.25);
            let d = fin(inp[10][i], 0.0, 1.0) * 0.004_6;
            let mut inc = [0.0; 4];
            let mut next = [0.0; 4];
            for o in 0..4 {
                inc[o] = bi(f * bi(inp[1 + o][i], 64.0) * (1.0 + SPREAD[o] * d), 0.25);
                next[o] = bi(inp[5 + o][i], 8.0);
            }
            let mid: [f32; 4] = std::array::from_fn(|o| 0.5 * (self.amp[o] + next[o]));
            self.amp = next;
            let (fb, pm) = (fin(inp[9][i], 0.0, 1.5), bi(inp[11][i], 1000.0));
            if self.key != [inc, next] {
                self.key = [inc, next];
                self.index = self.index(&inc, &next);
            }
            let index = self.index;
            let fb = fb * index[3];
            let trig = self.edge.rise(inp[12][i]);
            if trig {
                self.p = [0.0; 4];
                self.y = [0.0; 4];
                self.fb = [0.0; 2];
            }
            let a = self.tick(&inc, &mid, &index, fb, pm);
            if trig {
                self.click.jump(self.last, a);
            }
            let a = a + self.click.next();
            let b = self.tick(&inc, &next, &index, fb, pm);
            self.last = b;
            let b = b + self.click.next();
            // Modulation at simple ratios produces dc of its own.
            out[0][i] = self.gain * self.dc.next(self.dec.push(a, b));
        }
    }
    fn reset(&mut self) {
        self.p = [0.0; 4];
        self.amp = [0.0; 4];
        self.y = [0.0; 4];
        self.fb = [0.0; 2];
        self.edge = Edge::default();
        self.click.clear();
        self.last = 0.0;
        self.dec.x = [0.0; 48];
        self.dc.clear();
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(4);
        for o in 0..n {
            out[o] = self.amp[o].abs();
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SamplePool;
    use crate::osc::measure::*;
    use crate::testkit::*;
    const SR: f32 = 48_000.0;

    fn fm(mode: u32, inputs: &[(&str, &[f32])], n: usize) -> Vec<f32> {
        let cfg = Config {
            mode,
            ..Default::default()
        };
        let mut k = make("fm4", &cfg, SR, &SamplePool::default());
        run("fm4", k.as_mut(), inputs, n).remove(0)
    }

    #[test]
    fn halfband_is_a_halfband() {
        // Measure passband and stopband of the decimator at 96 kHz.
        let gain = |hz: f64| {
            let mut re = 0.5;
            for (k, h) in halfband().iter().enumerate() {
                let w = std::f64::consts::TAU * hz / 96_000.0 * (2 * k + 1) as f64;
                re += 2.0 * *h as f64 * w.cos();
            }
            20.0 * re.abs().max(1e-9).log10()
        };
        for hz in [100.0, 8000.0, 14_000.0] {
            assert!(gain(hz).abs() < 0.05, "{hz}: {}", gain(hz));
        }
        for hz in [34_000.0, 40_000.0, 48_000.0] {
            assert!(gain(hz) < -60.0, "{hz}: {}", gain(hz));
        }
    }

    #[test]
    fn every_algorithm_sounds_in_tune() {
        for mode in 0..12 {
            let x = fm(mode, &[("hz", &[330.0]), ("detune", &[0.0])], 70_000);
            let (l, c) = (db(rms(&x[9000..])), cents_off(&x, 330.0, SR));
            let a = alias_db(&x[2000..], 330.0, SR);
            println!("algo {mode}: {l:.1} dB, {c:.2} cents, alias {a:.0}");
            assert!((-17.0..-10.0).contains(&l) && c.abs() < 0.5 && a < -70.0);
        }
    }

    #[test]
    fn hard_modulation_aliases_little() {
        for hz in [220.0f32, 880.0, 1760.0] {
            let x = fm(
                0,
                &[
                    ("hz", &[hz]),
                    ("detune", &[0.0]),
                    ("level 2", &[0.6]),
                    ("level 3", &[0.4]),
                ],
                70_000,
            );
            let a = alias_db(&x[2000..], hz, SR);
            println!("{hz}: {a:.0} dB");
            assert!(a < -48.0, "{hz}: {a}");
        }
    }

    #[test]
    fn retrigger_does_not_click() {
        let mut trig = vec![0.0; 20_000];
        trig[7013] = 1.0;
        let lv: [(&str, &[f32]); 2] = [("hz", &[100.0]), ("level 2", &[0.0])];
        let x = fm(7, &[lv[0], lv[1], ("trig", &trig)], 20_000);
        let base = max_step(&x[2000..6900]);
        let at = max_step(&x[6990..7100]);
        println!("step {base:.4} -> {at:.4}");
        assert!(at < 4.0 * base);
        let mut k = make("op", &Config::default(), SR, &SamplePool::default());
        let o = run(
            "op",
            k.as_mut(),
            &[("hz", &[100.0]), ("trig", &trig)],
            20_000,
        );
        assert!(max_step(&o[0]) < 0.06, "{}", max_step(&o[0]));
    }
}
