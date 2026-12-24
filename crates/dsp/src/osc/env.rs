//! Envelopes with analog curves.
//!
//! Each stage heads exponentially for a target beyond its goal, like a
//! capacitor charging towards the supply rail; how far beyond sets the curve.

use super::util::{Edge, bi, fin};
use crate::kernel::{Config, Kernel, KernelDef, MakeCtx, port};

pub const ADSR: KernelDef = KernelDef {
    kind: "adsr",
    title: "Envelope ADSR",
    group: "modulation",
    doc: "Attack, decay, sustain, release with analog curves. Times are how long each stage takes. A new trigger starts from wherever the level is, so retriggering never clicks.",
    inputs: &[
        port("gate", 0.0, 0.0, 1.0, "held while above ½"),
        port(
            "trig",
            0.0,
            0.0,
            1.0,
            "restarts the attack during a held gate",
        ),
        port("attack", 0.005, 0.0, 10.0, "seconds to full level"),
        port(
            "decay",
            0.3,
            0.001,
            20.0,
            "seconds from full level to sustain",
        ),
        port("sustain", 0.7, 0.0, 1.0, "level while held"),
        port(
            "release",
            0.2,
            0.001,
            20.0,
            "seconds from full level to silence",
        ),
        port(
            "curve",
            0.7,
            0.0,
            1.0,
            "0 straight lines, 1 sharply exponential",
        ),
    ],
    outputs: &["out"],
    telemetry: "level, stage (0 idle, 1 attack, 2 decay/sustain, 3 release)",
    make: |c, _| Box::new(Adsr::new(c)),
};

pub const AHD: KernelDef = KernelDef {
    kind: "ahd",
    title: "Envelope AHD",
    group: "modulation",
    doc: "One-shot envelope for drums and accents: attack, hold, decay. Needs only a trigger; restarts without a click.",
    inputs: &[
        port("trig", 0.0, 0.0, 1.0, "starts it"),
        port("attack", 0.001, 0.0, 5.0, "seconds to full level"),
        port("hold", 0.0, 0.0, 5.0, "seconds at full level"),
        port("decay", 0.3, 0.001, 20.0, "seconds to silence"),
        port(
            "curve",
            0.7,
            0.0,
            1.0,
            "0 straight lines, 1 sharply exponential",
        ),
        port(
            "level",
            1.0,
            0.0,
            1.0,
            "peak, taken at the trigger; wire velocity here",
        ),
    ],
    outputs: &["out"],
    telemetry: "level, stage (0 idle, 1 attack, 2 hold, 3 decay)",
    make: |c, _| Box::new(Ahd::new(c)),
};

pub const POINTS: KernelDef = KernelDef {
    kind: "env.points",
    title: "Envelope, drawn",
    group: "modulation",
    doc: "Envelope through the points in its config: (seconds, level), up to 64. Config mode n holds at the nth point while the gate is up (0 plays straight through); `loop` repeats the part before it.",
    inputs: &[
        port(
            "gate",
            0.0,
            0.0,
            1.0,
            "starts on the way up, moves on from the held point on the way down",
        ),
        port(
            "trig",
            0.0,
            0.0,
            1.0,
            "restarts during a held gate, or starts without one",
        ),
        port("time", 1.0, 0.1, 10.0, "stretches the whole envelope"),
        port(
            "curve",
            0.0,
            -1.0,
            1.0,
            "bends the segments: −1 slow start, 0 straight, 1 fast start",
        ),
        port(
            "loop",
            0.0,
            0.0,
            1.0,
            "above ½: repeat up to the held (or last) point while the gate is up",
        ),
    ],
    outputs: &["out"],
    telemetry: "level, position in seconds",
    make: |c, cfg| Box::new(Drawn::new(c, cfg)),
};

/// How far beyond its goal a stage aims, for a curve amount.
fn overshoot(curve: f32) -> f64 {
    // 0 → 30 (straight within 1%), 1 → 0.001 (−60 dB before the end)
    30.0 * (-10.3 * fin(curve, 0.0, 1.0) as f64).exp()
}

/// Per-sample approach for a stage of `seconds` with overshoot `o`.
fn approach(seconds: f32, o: f64, sr: f32) -> f64 {
    let n = (fin(seconds, 0.0, 1000.0) * sr).max(1.0) as f64;
    1.0 - (-((1.0 + o) / o).ln() / n).exp()
}

/// Recomputes a coefficient only when its inputs change.
#[derive(Clone, Copy)]
struct Rate {
    key: (f32, f64),
    k: f64,
}

impl Rate {
    const NEW: Self = Self {
        key: (f32::NAN, f64::NAN),
        k: 1.0,
    };
    #[inline(always)]
    fn get(&mut self, seconds: f32, o: f64, sr: f32) -> f64 {
        if self.key != (seconds, o) {
            self.key = (seconds, o);
            self.k = approach(seconds, o, sr);
        }
        self.k
    }
}

/// Curve port → overshoot, cached.
#[derive(Clone, Copy)]
struct Curve {
    key: f32,
    o: f64,
}

impl Curve {
    const NEW: Self = Self {
        key: f32::NAN,
        o: 1.0,
    };
    #[inline(always)]
    fn get(&mut self, curve: f32) -> f64 {
        if self.key != curve {
            self.key = curve;
            self.o = overshoot(curve);
        }
        self.o
    }
}

/// Shortest attack: still immediate, but not a step.
const MIN_ATTACK: f32 = 0.0004;
const MIN_FALL: f32 = 0.001;

fn show(out: &mut [f32], v: [f32; 2]) -> usize {
    let n = out.len().min(2);
    out[..n].copy_from_slice(&v[..n]);
    n
}

struct Adsr {
    sr: f32,
    /// Double precision: slow stages move by less than an f32 can count.
    v: f64,
    stage: u8,
    gate: Edge,
    trig: Edge,
    curve: Curve,
    a: Rate,
    d: Rate,
    r: Rate,
}

impl Adsr {
    fn new(c: &MakeCtx) -> Self {
        Self {
            sr: c.sample_rate,
            v: 0.0,
            stage: 0,
            gate: Edge::default(),
            trig: Edge::default(),
            curve: Curve::NEW,
            a: Rate::NEW,
            d: Rate::NEW,
            r: Rate::NEW,
        }
    }
}

impl Kernel for Adsr {
    fn process_steady(&mut self, steady: u32, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let n = out[0].len();
        if steady & 0b111_1111 != 0b111_1111 || n < 2 {
            return self.process(inp, out);
        }
        // Gate and trigger can only do something in the first frame; an
        // envelope at rest after that stays there.
        let (first, rest) = out[0].split_at_mut(1);
        let part = |r: std::ops::Range<usize>| -> [&[f32]; 7] { std::array::from_fn(|p| &inp[p][r.clone()]) };
        self.process(&part(0..1), &mut [first]);
        let sustain = fin(inp[4][0], 0.0, 1.0) as f64;
        if self.stage == 0 || self.stage == 2 && self.v == sustain {
            rest.fill(self.v as f32);
        } else {
            self.process(&part(1..n), &mut [rest]);
        }
    }
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let held = inp[0][i] > 0.5;
            let up = self.gate.rise(inp[0][i]);
            let hit = self.trig.rise(inp[1][i]);
            if up || (hit && held) {
                self.stage = 1;
            } else if !held && self.stage != 0 {
                self.stage = 3;
            }
            let s = fin(inp[4][i], 0.0, 1.0) as f64;
            // Attacks are rounder than decays, as in most analog circuits.
            let o = self.curve.get(inp[6][i]);
            match self.stage {
                1 => {
                    let o = o.max(0.25);
                    let k = self.a.get(inp[2][i].max(MIN_ATTACK), o, self.sr);
                    self.v += (1.0 + o - self.v) * k;
                    if self.v >= 1.0 {
                        self.v = 1.0;
                        self.stage = 2;
                    }
                }
                2 => {
                    let k = self.d.get(inp[3][i].max(MIN_FALL), o, self.sr);
                    if self.v > s {
                        self.v = (self.v + (s - (1.0 - s) * o - self.v) * k).max(s);
                    } else {
                        // Sustain was raised: climb, don't jump.
                        self.v = (self.v + (s + o * s - self.v) * k).min(s);
                    }
                }
                3 => {
                    let k = self.r.get(inp[5][i].max(MIN_FALL), o, self.sr);
                    self.v += (-o - self.v) * k;
                    if self.v <= 1e-6 {
                        self.v = 0.0;
                        self.stage = 0;
                    }
                }
                _ => {}
            }
            out[0][i] = self.v as f32;
        }
    }
    fn reset(&mut self) {
        self.v = 0.0;
        self.stage = 0;
        self.gate = Edge::default();
        self.trig = Edge::default();
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        show(out, [self.v as f32, self.stage as f32])
    }
}

struct Ahd {
    sr: f32,
    v: f64,
    stage: u8,
    left: f32,
    top: f64,
    trig: Edge,
    curve: Curve,
    a: Rate,
    d: Rate,
}

impl Ahd {
    fn new(c: &MakeCtx) -> Self {
        Self {
            sr: c.sample_rate,
            v: 0.0,
            stage: 0,
            left: 0.0,
            top: 1.0,
            trig: Edge::default(),
            curve: Curve::NEW,
            a: Rate::NEW,
            d: Rate::NEW,
        }
    }
}

impl Kernel for Ahd {
    fn process_steady(&mut self, _: u32, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        // Idle, and no trigger in sight.
        if self.stage == 0 && inp[0].iter().all(|t| *t <= 0.5) {
            self.trig.rise(0.0);
            out[0].fill(self.v as f32);
        } else {
            self.process(inp, out);
        }
    }
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            if self.trig.rise(inp[0][i]) {
                self.stage = 1;
                self.top = fin(inp[5][i], 0.0, 1.0) as f64;
            }
            let o = self.curve.get(inp[4][i]);
            let top = self.top;
            match self.stage {
                1 => {
                    let o = o.max(0.25);
                    let k = self.a.get(inp[1][i].max(MIN_ATTACK), o, self.sr);
                    // A softer hit than the level still ringing falls to it.
                    let goal = if self.v <= top {
                        top * (1.0 + o) + 1e-6
                    } else {
                        top * (1.0 - o) - 1e-6
                    };
                    let below = self.v <= top;
                    self.v += (goal - self.v) * k;
                    if below == (self.v >= top) {
                        self.v = top;
                        self.stage = 2;
                        self.left = 0.0;
                    }
                }
                2 => {
                    self.left += 1.0;
                    if self.left >= fin(inp[2][i], 0.0, 1000.0) * self.sr {
                        self.stage = 3;
                    }
                }
                3 => {
                    let k = self.d.get(inp[3][i].max(MIN_FALL), o, self.sr);
                    self.v += (-o * top - self.v) * k;
                    if self.v <= 1e-6 {
                        self.v = 0.0;
                        self.stage = 0;
                    }
                }
                _ => {}
            }
            out[0][i] = self.v as f32;
        }
    }
    fn reset(&mut self) {
        self.v = 0.0;
        self.stage = 0;
        self.trig = Edge::default();
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        show(out, [self.v as f32, self.stage as f32])
    }
}

struct Drawn {
    sr: f32,
    /// Ascending in time, first at 0.
    pts: Vec<[f32; 2]>,
    /// Index of the held point.
    hold: Option<usize>,
    /// In double precision: minutes into a slow shape, a frame is less than
    /// single precision can add.
    t: f64,
    seg: usize,
    running: bool,
    v: f32,
    /// Remainder of the jump at a restart, faded out.
    slip: super::util::Declick,
    gate: Edge,
    trig: Edge,
}

impl Drawn {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let mut pts: Vec<[f32; 2]> = cfg
            .points
            .iter()
            .take(64)
            .map(|p| [fin(p[0], 0.0, 600.0), bi(p[1], 100.0)])
            .collect();
        pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
        if pts.len() < 2 {
            pts = vec![[0.0, 0.0], [0.01, 1.0], [0.2, 0.4], [0.6, 0.0]];
        }
        let t0 = pts[0][0];
        pts.iter_mut().for_each(|p| p[0] -= t0);
        let hold = (cfg.mode as usize)
            .checked_sub(1)
            .map(|h| h.min(pts.len() - 1));
        Self {
            sr: c.sample_rate,
            pts,
            hold,
            t: 0.0,
            seg: 0,
            running: false,
            v: 0.0,
            slip: super::util::Declick::new(0.002, c.sample_rate),
            gate: Edge::default(),
            trig: Edge::default(),
        }
    }

    fn start(&mut self) {
        self.slip.jump(self.v, self.pts[0][1]);
        self.v = self.pts[0][1];
        self.t = 0.0;
        self.seg = 0;
        self.running = true;
    }
}

/// Bends 0..1 onto itself; positive curves rise early.
#[inline(always)]
fn shape(x: f32, curve: f32) -> f32 {
    let k = fin(curve, -1.0, 1.0) * 0.95;
    // A rational curve: monotonic, exact at both ends, no transcendentals.
    if k >= 0.0 {
        x * (1.0 + 4.0 * k) / (1.0 + 4.0 * k * x)
    } else {
        x / (1.0 - 4.0 * k * (1.0 - x))
    }
}

impl Kernel for Drawn {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let last = self.pts.len() - 1;
        for i in 0..out[0].len() {
            let held = inp[0][i] > 0.5;
            let up = self.gate.rise(inp[0][i]);
            if self.trig.rise(inp[1][i]) || up {
                self.start();
            }
            if self.running {
                let stop = self.hold.unwrap_or(last);
                if held && self.t >= self.pts[stop][0] as f64 && (self.hold.is_some() || inp[4][i] > 0.5) {
                    if inp[4][i] > 0.5 && stop > 0 {
                        self.start();
                    } else {
                        self.t = self.pts[stop][0] as f64;
                    }
                }
                while self.seg < last && self.t >= self.pts[self.seg + 1][0] as f64 {
                    self.seg += 1;
                }
                if self.seg >= last {
                    self.v = self.pts[last][1];
                    self.running = held && self.hold == Some(last);
                } else {
                    let (a, b) = (self.pts[self.seg], self.pts[self.seg + 1]);
                    let x = (self.t - a[0] as f64) as f32 / (b[0] - a[0]).max(1e-6);
                    self.v = a[1] + (b[1] - a[1]) * shape(x.clamp(0.0, 1.0), inp[3][i]);
                }
                self.t += 1.0 / (self.sr as f64 * fin(inp[2][i], 0.001, 1000.0) as f64);
            }
            out[0][i] = self.v + self.slip.next();
        }
    }
    fn reset(&mut self) {
        self.v = 0.0;
        self.t = 0.0;
        self.seg = 0;
        self.running = false;
        self.slip.clear();
        self.gate = Edge::default();
        self.trig = Edge::default();
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        show(out, [self.v, if self.running { self.t as f32 } else { 0.0 }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SamplePool;
    use crate::osc::measure::*;
    use crate::testkit::*;
    const SR: f32 = 48_000.0;

    fn env(kind: &str, cfg: &Config, inputs: &[(&str, &[f32])], n: usize) -> Vec<f32> {
        let mut k = make(kind, cfg, SR, &SamplePool::default());
        run(kind, k.as_mut(), inputs, n).remove(0)
    }
    fn gate(on: usize, off: usize, n: usize) -> Vec<f32> {
        (0..n).map(|i| (i >= on && i < off) as u8 as f32).collect()
    }

    #[test]
    fn stage_times_are_true() {
        for curve in [0.0, 0.5, 1.0] {
            let g = gate(100, 48_100, 96_000);
            let x = env(
                "adsr",
                &Config::default(),
                &[
                    ("gate", &g),
                    ("attack", &[0.1]),
                    ("decay", &[0.4]),
                    ("sustain", &[0.5]),
                    ("release", &[0.3]),
                    ("curve", &[curve]),
                ],
                96_000,
            );
            let top = x.iter().position(|v| *v >= 1.0).unwrap() as f32 / SR - 100.0 / SR;
            let sus = x.iter().skip(5000).position(|v| *v <= 0.5).unwrap() as f32 / SR
                + 4900.0 / SR
                - 0.1;
            let end = x[48_100..].iter().position(|v| *v == 0.0).unwrap() as f32 / SR;
            println!("curve {curve}: attack {top:.3} decay {sus:.3} release {end:.3}");
            assert!((top - 0.1).abs() < 0.002 && (sus - 0.4).abs() < 0.002);
            assert!(end <= 0.302 && end > 0.15);
            assert!(max_step(&x) < 0.01);
        }
    }

    #[test]
    fn retriggers_are_smooth() {
        let g = gate(0, 20_000, 30_000);
        let mut t = vec![0.0; 30_000];
        for k in [0, 3000, 3100, 9000, 21_000] {
            t[k] = 1.0;
        }
        let x = env(
            "adsr",
            &Config::default(),
            &[("gate", &g), ("trig", &t), ("attack", &[0.0])],
            30_000,
        );
        assert!(max_step(&x) < 0.12, "{}", max_step(&x));
        assert!(peak(&x) <= 1.0);
        let v: Vec<f32> = (0..30_000)
            .map(|i| if i < 5000 { 1.0 } else { 0.3 })
            .collect();
        let x = env(
            "ahd",
            &Config::default(),
            &[("trig", &t), ("level", &v), ("attack", &[0.0])],
            30_000,
        );
        assert!(
            max_step(&x) < 0.12 && peak(&x) <= 1.0,
            "{} {}",
            max_step(&x),
            peak(&x)
        );
        assert!(x[29_999] < 0.1);
    }

    #[test]
    fn drawn_envelope_holds_loops_and_ends() {
        let cfg = |mode| Config {
            points: vec![[0.0, 0.0], [0.1, 1.0], [0.2, 0.6], [0.5, 0.0]],
            mode,
            ..Default::default()
        };
        let g = gate(0, 48_000, 96_000);
        let x = env("env.points", &cfg(3), &[("gate", &g)], 96_000);
        assert!((x[4800] - 1.0).abs() < 0.01 && (x[40_000] - 0.6).abs() < 1e-3);
        assert!((x[48_000 + 7200] - 0.3).abs() < 0.01 && x[80_000] == 0.0);
        let x = env("env.points", &cfg(0), &[("gate", &g)], 96_000);
        assert_eq!(x[40_000], 0.0);
        let x = env(
            "env.points",
            &cfg(3),
            &[("gate", &g), ("loop", &[1.0])],
            96_000,
        );
        assert!((x[4800 + 9600] - 1.0).abs() < 0.02 && (x[4800 + 19_200] - 1.0).abs() < 0.02);
        assert!(max_step(&x) < 0.02, "{}", max_step(&x));
    }

    #[test]
    fn a_long_drawn_envelope_ends_on_time() {
        let cfg = Config { points: vec![[0.0, 1.0], [16.0, 1.0], [20.0, 0.0]], ..Default::default() };
        // Stretched ten times, at a rate where single precision stood still.
        // Two minutes in, the shape is at 16 of its 20 seconds.
        let sr = 192_000.0;
        let mut k = make("env.points", &cfg, sr, &SamplePool::default());
        let n = (180.0 * sr) as usize;
        let x = run("env.points", k.as_mut(), &[("gate", &[1.0]), ("time", &[10.0])], n).remove(0);
        for (seconds, want) in [(159.0, 1.0f32), (170.0, 0.75), (179.0, 0.525)] {
            let v = x[(seconds * sr) as usize];
            assert!((v - want).abs() < 0.01, "{seconds} s: {v}, not {want}");
        }
    }
}
