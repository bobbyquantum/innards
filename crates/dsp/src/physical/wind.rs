//! Sustained tones: bow on string, reed on pipe, breath across a flute.
//!
//! Each is a delay loop closed by a nonlinear exchange of energy at the point
//! where it is played. How hard it is played changes the pitch such a loop
//! settles at, so every one carries a [`Tuner`] that keeps it honest.

use super::line::{Doze, Line, Loss, MIN_DELAY, Tuner};
use super::string::BodyFilter;
use crate::kernel::{Config, Kernel, KernelDef, MakeCtx, Rng, port};
use crate::osc::LEVEL;
use crate::osc::util::{DcBlock, fin, lane_seed};

pub const BOW: KernelDef = KernelDef {
    kind: "bow",
    title: "Bowed string",
    group: "physical",
    doc: "A string kept moving by a bow that sticks and slips. Shape `bow` with an envelope: it is how fast the bow moves, and the note dies away by itself when it stops. Config mode picks the body: 0 cello, 1 double bass, 2 violin, 3 metal resonator.",
    inputs: &[
        port("hz", 220.0, 30.0, 2000.0, "pitch"),
        port("bow", 0.7, 0.0, 1.0, "bow speed: loudness"),
        port(
            "pressure",
            0.5,
            0.0,
            1.0,
            "0 airy, 0.5 full, 1 pressed and rough",
        ),
        port(
            "position",
            0.4,
            0.0,
            1.0,
            "0 at the bridge (glassy), 1 over the fingerboard (soft)",
        ),
        port("damping", 0.4, 0.0, 1.0, "0 bright steel, 1 dull gut"),
        port("noise", 0.2, 0.0, 1.0, "rosin"),
        port("body", 0.5, 0.0, 1.0, "resonance of the instrument's body"),
    ],
    outputs: &["out"],
    telemetry: "string speed under the bow, pitch correction in cents",
    make: |c, cfg| Box::new(Bow::new(c, cfg)),
};

pub const REED: KernelDef = KernelDef {
    kind: "reed",
    title: "Reed & pipe",
    group: "physical",
    doc: "A reed driving an air column. `bore` goes from a cone (saxophone) to a cylinder (clarinet). Shape `breath` with an envelope.",
    inputs: &[
        port("hz", 220.0, 40.0, 1500.0, "pitch"),
        port("breath", 0.7, 0.0, 1.0, "loudness and edge"),
        port(
            "bore",
            0.25,
            0.0,
            1.0,
            "0 conical: all overtones; 1 cylindrical: hollow, odd ones",
        ),
        port("reed", 0.4, 0.0, 1.0, "0 soft and buzzy, 1 stiff and dark"),
        port("damping", 0.35, 0.0, 1.0, "0 brassy, 1 mellow"),
        port("noise", 0.15, 0.0, 1.0, "breath noise"),
        port("growl", 0.0, 0.0, 1.0, "humming into the instrument"),
    ],
    outputs: &["out"],
    telemetry: "pressure at the reed, pitch correction in cents",
    make: |c, _| Box::new(Reed::new(c)),
};

pub const FLUTE: KernelDef = KernelDef {
    kind: "flute",
    title: "Flute",
    group: "physical",
    doc: "A jet of air flipping in and out of a pipe. Shape `breath` with an envelope. Ranges from pan pipe to shakuhachi with noise and jet.",
    inputs: &[
        port("hz", 440.0, 80.0, 2500.0, "pitch"),
        port("breath", 0.6, 0.0, 1.0, "loudness and edge"),
        port(
            "jet",
            0.4,
            0.0,
            1.0,
            "distance of the lips: 0 focused, 1 loose and breathy",
        ),
        port("damping", 0.4, 0.0, 1.0, "0 metal, 1 wood"),
        port("noise", 0.25, 0.0, 1.0, "breath noise"),
    ],
    outputs: &["out"],
    telemetry: "pressure in the pipe, pitch correction in cents",
    make: |c, _| Box::new(Flute::new(c)),
};

/// Loop filter that follows its ports at a relaxed pace.
struct Damper {
    key: (f32, f32),
    loss: Loss,
    y: f32,
    /// Phase delay at the fundamental.
    delay: f32,
}

impl Damper {
    fn new() -> Self {
        Self {
            key: (f32::NAN, f32::NAN),
            loss: Loss::default(),
            y: 0.0,
            delay: 0.0,
        }
    }
    /// `cut`: frequency (cycles per sample) where the loop loses 3 dB a turn.
    #[inline(always)]
    fn set(&mut self, cut: f32, f: f32) {
        let old = self.key;
        if (cut - old.0).abs() > 1e-4 * cut || (f - old.1).abs() > 1e-3 * f || old.0.is_nan() {
            self.key = (cut, f);
            self.loss = Loss::with_gain(0.707, std::f32::consts::TAU * cut.min(0.45));
            self.delay = self.loss.delay(std::f32::consts::TAU * f);
        }
    }
    #[inline(always)]
    fn next(&mut self, x: f32) -> f32 {
        self.y = x + (self.y - x) * self.loss.a;
        self.y
    }
}

fn telemetry(out: &mut [f32], v: f32, t: &Tuner) -> usize {
    let v = [v, -1200.0 * t.trim.log2()];
    let n = out.len().min(2);
    out[..n].copy_from_slice(&v[..n]);
    n
}

struct Bow {
    sr: f32,
    doze: Doze,
    seed: u64,
    rng: Rng,
    neck: Line,
    bridge: Line,
    damp: Damper,
    tuner: Tuner,
    body: BodyFilter,
    dc: DcBlock,
    speed: f32,
    noise: f32,
}

impl Bow {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let seed = lane_seed(c);
        let longest = c.sample_rate / 20.0;
        // Body numbers are shared with `string`; its small body is a violin.
        Self {
            sr: c.sample_rate,
            doze: Doze::default(),
            seed,
            rng: Rng::new(seed),
            neck: Line::new(longest),
            bridge: Line::new(longest * 0.5),
            damp: Damper::new(),
            tuner: Tuner::new(),
            body: BodyFilter::new(cfg.mode as usize, c.sample_rate),
            dc: DcBlock::new(c.sample_rate),
            speed: 0.0,
            noise: 0.0,
        }
    }
}

impl Bow {
    /// Forget everything that moves.
    fn silence(&mut self) {
        self.neck.clear();
        self.bridge.clear();
        self.damp.y = 0.0;
        self.tuner.clear();
        self.body.clear();
        self.dc.clear();
        self.noise = 0.0;
        self.speed = 0.0;
    }
}

impl Kernel for Bow {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let f = fin(inp[0][i], 20.0, 0.1 * self.sr) / self.sr;
            let bow = fin(inp[1][i], 0.0, 1.0);
            if self.doze.sleeps(bow > 0.0) {
                out[0][i] = 0.0;
                continue;
            }
            let pressure = fin(inp[2][i], 0.0, 1.0);
            let damping = fin(inp[4][i], 0.0, 1.0);
            let cut = (9000.0 - 6500.0 * damping) / self.sr;
            self.damp.set(cut.max(1.5 * f), f);
            let trim = self.tuner.trim;
            let total = (1.0 / f - self.damp.delay) * trim;
            let beta = 0.11 + 0.12 * fin(inp[3][i], 0.0, 1.0);
            let near = (beta * total).max(MIN_DELAY).min(0.5 * total);
            let from_bridge = -0.985 * self.damp.next(self.bridge.read(near));
            let from_nut = -0.995 * self.neck.read(total - near);
            // Rosin noise lives in the bow's speed, smoothed a little.
            self.noise += (self.rng.bipolar() - self.noise) * 0.3;
            let v = 0.2 * bow.sqrt() * (1.0 + 0.9 * fin(inp[5][i], 0.0, 1.0) * self.noise);
            let string = from_bridge + from_nut;
            let slip = v - string;
            // Friction: grips at low relative speed, slides beyond.
            let steep = 3.9 - 2.5 * pressure;
            let g = (slip.abs() * steep + 0.75).powi(-4).min(0.98);
            // A bow at rest lies off the string.
            let push = slip * g * (bow * 40.0).min(1.0);
            self.neck.push(from_bridge + push);
            self.bridge.push(from_nut + push);
            self.speed = string;
            self.tuner.next(from_bridge, f);
            let y = self.dc.next(from_bridge) * (0.35 + 0.65 * bow);
            let y = self.body.next(y, fin(inp[6][i], 0.0, 1.0)) * BOW_GAIN;
            out[0][i] = y;
            if self.doze.hear(y.abs().max(string.abs()), 1.0 / f) {
                self.silence();
            }
        }
    }
    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.doze = Doze::default();
        self.silence();
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        telemetry(out, self.speed, &self.tuner)
    }
}

const BOW_GAIN: f32 = LEVEL * 4.7;

struct Reed {
    sr: f32,
    doze: Doze,
    seed: u64,
    rng: Rng,
    a: Line,
    b: Line,
    damp: Damper,
    tuner: Tuner,
    dc: DcBlock,
    noise: f32,
    hum: f32,
    p: f32,
}

impl Reed {
    fn new(c: &MakeCtx) -> Self {
        let seed = lane_seed(c);
        Self {
            sr: c.sample_rate,
            doze: Doze::default(),
            seed,
            rng: Rng::new(seed),
            a: Line::new(c.sample_rate / 20.0),
            b: Line::new(c.sample_rate / 30.0),
            damp: Damper::new(),
            tuner: Tuner::new(),
            dc: DcBlock::new(c.sample_rate),
            noise: 0.0,
            hum: 0.0,
            p: 0.0,
        }
    }
}

impl Reed {
    /// Forget everything that moves.
    fn silence(&mut self) {
        self.a.clear();
        self.b.clear();
        self.damp.y = 0.0;
        self.tuner.clear();
        self.dc.clear();
        self.noise = 0.0;
        self.hum = 0.0;
        self.p = 0.0;
    }
}

impl Kernel for Reed {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let f = fin(inp[0][i], 25.0, 0.08 * self.sr) / self.sr;
            let breath = fin(inp[1][i], 0.0, 1.0);
            if self.doze.sleeps(breath > 0.0) {
                out[0][i] = 0.0;
                continue;
            }
            let stiff = fin(inp[3][i], 0.0, 1.0);
            let damping = fin(inp[4][i], 0.0, 1.0);
            let cut = (6500.0 - 4700.0 * damping) / self.sr;
            self.damp.set(cut.min(16.0 * f).max(2.0 * f), f);
            let total = (1.0 / f - self.damp.delay) * self.tuner.trim;
            // Nearer to a true cone (0.2) the octave takes over.
            let split = 0.36 + 0.14 * fin(inp[2][i], 0.0, 1.0);
            let near = (split * total).max(MIN_DELAY);
            self.noise += (self.rng.bipolar() - self.noise) * 0.35;
            self.hum += f * 0.498;
            self.hum -= self.hum.floor();
            let growl = fin(inp[6][i], 0.0, 1.0) * crate::osc::util::sine(self.hum);
            // The model is scale-free: loudness follows the pressure, while
            // the product of pressure and reed slope decides the regime. It
            // speaks from about 0.18 and chokes at 0.29.
            let push = 0.9 * breath.powf(0.75);
            let regime = 0.2 + 0.05 * breath + 0.02 * (1.0 - stiff);
            let press = push * (1.0 + 0.5 * fin(inp[5][i], 0.0, 1.0) * self.noise + 0.3 * growl);
            let back = -0.95 * self.damp.next(self.a.read(total - near));
            let inside = back - self.b.read(near);
            let diff = press - inside;
            // Between closed and wide open; beyond that the table would feed
            // energy in after the player has stopped.
            let gate = (0.7 + regime / push.max(1e-3) * diff).clamp(0.0, 1.0);
            self.b.push(back);
            self.a.push((press - diff * gate - back).clamp(-8.0, 8.0));
            self.p = inside;
            self.tuner.next(inside, f);
            let y = self.dc.next(inside) * REED_GAIN;
            out[0][i] = y;
            if self.doze.hear(y.abs().max(inside.abs()), 1.0 / f) {
                self.silence();
            }
        }
    }
    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.doze = Doze::default();
        self.silence();
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        telemetry(out, self.p, &self.tuner)
    }
}

const REED_GAIN: f32 = LEVEL * 2.0;

struct Flute {
    sr: f32,
    doze: Doze,
    seed: u64,
    rng: Rng,
    bore: Line,
    jet: Line,
    damp: Damper,
    tuner: Tuner,
    dc: DcBlock,
    out_dc: DcBlock,
    noise: f32,
    p: f32,
}

impl Flute {
    fn new(c: &MakeCtx) -> Self {
        let seed = lane_seed(c);
        Self {
            sr: c.sample_rate,
            doze: Doze::default(),
            seed,
            rng: Rng::new(seed),
            bore: Line::new(c.sample_rate / 20.0),
            jet: Line::new(c.sample_rate / 20.0),
            damp: Damper::new(),
            tuner: Tuner::new(),
            dc: DcBlock::new(c.sample_rate),
            out_dc: DcBlock::new(c.sample_rate),
            noise: 0.0,
            p: 0.0,
        }
    }
}

impl Flute {
    /// Forget everything that moves.
    fn silence(&mut self) {
        self.bore.clear();
        self.jet.clear();
        self.damp.y = 0.0;
        self.tuner.clear();
        self.dc.clear();
        self.out_dc.clear();
        self.noise = 0.0;
        self.p = 0.0;
    }
}

impl Kernel for Flute {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let f = fin(inp[0][i], 25.0, 0.08 * self.sr) / self.sr;
            let breath = fin(inp[1][i], 0.0, 1.0);
            if self.doze.sleeps(breath > 0.0) {
                out[0][i] = 0.0;
                continue;
            }
            let loose = fin(inp[2][i], 0.0, 1.0);
            let damping = fin(inp[3][i], 0.0, 1.0);
            let cut = (7000.0 - 5000.0 * damping) / self.sr;
            self.damp.set(cut.max(2.0 * f), f);
            let period = 1.0 / f;
            // The jet pushes a little early; this is where it ends up on average.
            let early = 1.0133 + 0.705 / period - 0.055 * (loose - 0.4);
            let total = (period - self.damp.delay) * early * self.tuner.trim;
            let jet = (0.5 * period * (0.92 + 0.19 * loose)).max(MIN_DELAY);
            self.noise += (self.rng.bipolar() - self.noise) * 0.4;
            let push = (breath * 20.0).min(1.0) * (0.86 + 0.19 * breath);
            let rough = fin(inp[4][i], 0.0, 1.0) * (0.25 + 0.5 * loose);
            let press = push * (1.0 + rough * self.noise);
            let back = self
                .dc
                .next(self.damp.next(self.bore.read(total.max(MIN_DELAY))));
            self.jet.push(press - 0.5 * back);
            let x = self.jet.read(jet).clamp(-1.6, 1.6);
            let flow = x * (x * x - 1.0);
            self.bore
                .push((flow.clamp(-1.0, 1.0) + 0.5 * back).clamp(-4.0, 4.0));
            self.p = back;
            self.tuner.next(back, f);
            let y = self.out_dc.next(back) * (0.1 + 0.9 * breath) * FLUTE_GAIN;
            out[0][i] = y;
            if self.doze.hear(y.abs().max(back.abs()), 1.0 / f) {
                self.silence();
            }
        }
    }
    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.doze = Doze::default();
        self.silence();
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        telemetry(out, self.p, &self.tuner)
    }
}

const FLUTE_GAIN: f32 = LEVEL * 1.25;

#[cfg(test)]
mod tests {
    use crate::osc::measure::*;
    use crate::testkit::*;
    use crate::{Config, SamplePool};
    const SR: f32 = 48_000.0;

    fn play(kind: &str, inputs: &[(&str, &[f32])], n: usize) -> (Vec<f32>, f32) {
        let mut k = make(kind, &Config::default(), SR, &SamplePool::default());
        let x = run(kind, k.as_mut(), inputs, n).remove(0);
        let mut t = [0.0; 2];
        k.telemetry(&mut t);
        (x, t[1])
    }

    /// Every corner of the ports must speak, on the right note.
    #[test]
    fn speaks_in_tune_everywhere() {
        type Set<'a> = &'a [(&'a str, &'a [f32])];
        let sets: &[(&str, &[i32], &[Set])] = &[
            (
                "reed",
                &[40, 60, 76, 88],
                &[
                    &[],
                    &[("bore", &[0.0])],
                    &[("bore", &[1.0])],
                    &[("breath", &[0.15])],
                    &[("breath", &[1.0]), ("damping", &[0.0])],
                    &[("reed", &[0.0])],
                    &[("reed", &[1.0])],
                    &[("noise", &[1.0])],
                ],
            ),
            (
                "flute",
                &[52, 64, 76, 88, 97],
                &[
                    &[],
                    &[("breath", &[0.15])],
                    &[("breath", &[1.0])],
                    &[("jet", &[0.0])],
                    &[("jet", &[1.0])],
                    &[("damping", &[0.0])],
                    &[("damping", &[1.0])],
                ],
            ),
            (
                "bow",
                &[28, 40, 60, 76, 91],
                &[
                    &[],
                    &[("bow", &[0.15])],
                    &[("bow", &[1.0])],
                    &[("pressure", &[0.15])],
                    &[("pressure", &[1.0])],
                    &[("position", &[0.1])],
                    &[("position", &[1.0])],
                    &[("damping", &[0.0])],
                ],
            ),
        ];
        let mut bad = 0;
        for (kind, notes, sets) in sets {
            for set in *sets {
                print!("{kind} {set:?}: ");
                for note in *notes {
                    let hz = crate::math::note_to_hz(*note as f32);
                    let h = [hz];
                    let mut v: Vec<(&str, &[f32])> = set.to_vec();
                    v.push(("hz", &h));
                    let (x, trim) = play(kind, &v, 72_000);
                    let end = &x[36_000..];
                    let (c, l) = (cents_off(end, hz, SR), db(rms(end)));
                    let ratio = pitch(end, SR, hz * 0.4, hz * 3.3) / hz;
                    let ok =
                        c.abs() < 3.0 && (ratio - 1.0).abs() < 0.02 && l > -30.0 && peak(&x) < 1.5;
                    bad += !ok as i32;
                    print!(
                        "[{c:.1}c x{ratio:.2} trim {trim:.0} {l:.0} dB{}] ",
                        if ok { "" } else { " BAD" }
                    );
                }
                println!();
            }
        }
        assert_eq!(bad, 0);
    }

    #[test]
    fn follows_bends_and_stays_level() {
        for kind in ["bow", "reed", "flute"] {
            let n = 96_000;
            let hz: Vec<f32> = (0..n)
                .map(|i| if i < 48_000 { 294.0 } else { 440.0 })
                .collect();
            let (x, _) = play(kind, &[("hz", &hz)], n);
            let early = cents_off(&x[55_000..65_000], 440.0, SR);
            let (l, dc) = (db(rms(&x[60_000..])), mean(&x[60_000..]));
            println!("{kind}: {early:.1} cents 150 ms after a jump, {l:.1} dB, dc {dc:.4}");
            assert!(early.abs() < 8.0 && (l + 12.0).abs() < 2.5 && dc.abs() < 0.01);
        }
        // Costs nothing while nobody plays, and still speaks afterwards.
        for (kind, port) in [("bow", "bow"), ("reed", "breath"), ("flute", "breath")] {
            let v: Vec<f32> = (0..48_000).map(|i| if i < 24_000 { 0.0 } else { 0.7 }).collect();
            let (x, _) = play(kind, &[(port, &v)], 48_000);
            assert!(x[1000..24_000].iter().all(|v| *v == 0.0), "{kind}");
            assert!(db(rms(&x[40_000..])) > -20.0, "{kind}");
        }
        // Lets go when the player stops.
        for (kind, port) in [("bow", "bow"), ("reed", "breath"), ("flute", "breath")] {
            let v: Vec<f32> = (0..96_000)
                .map(|i| if i < 24_000 { 0.7 } else { 0.0 })
                .collect();
            let (x, _) = play(kind, &[(port, &v)], 96_000);
            println!("{kind} after stopping: {:.0} dB", db(rms(&x[90_000..])));
            assert!(db(rms(&x[90_000..])) < -45.0, "{kind}");
        }
    }
}
