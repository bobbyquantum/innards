//! Sustained tones: bow on string, reed on pipe, breath across a flute.
//!
//! Each is a delay loop closed by a nonlinear exchange of energy at the point
//! where it is played. How hard it is played changes the pitch such a loop
//! settles at, so every one carries a [`Tuner`] that keeps it honest.

use super::line::{Doze, Line, Loss, MIN_DELAY, Tuner};
use super::string::BodyFilter;
use crate::kernel::{BLOCK, Batch, Config, Job, Kernel, KernelDef, MakeCtx, Rng, port};
use crate::osc::LEVEL;
use crate::osc::util::{DcBlock, Dull, fin, lane_seed};
use crate::simd::F4;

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
    dull: Dull,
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
            dull: Dull::new(0.3, c.sample_rate),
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

/// A number for each of four strings.
type Four = [f32; 4];

/// What moves in four bowed strings, lane by lane, while a block is computed.
struct FourBows {
    noise: F4,
    damp: F4,
    loss: F4,
    delay: F4,
    key: [F4; 2],
    trim: F4,
    phase: F4,
    turns: F4,
    z: [F4; 4],
    dc: [F4; 2],
    dc_k: F4,
    quiet: F4,
}

impl FourBows {
    fn load(b: &[Option<&mut Bow>; 4]) -> Self {
        let get = |f: fn(&Bow) -> f32| {
            let mut x: Four = [0.0; 4];
            x.iter_mut().zip(b).for_each(|(x, b)| *x = b.as_ref().map_or(0.0, |b| f(b)));
            F4::new(x)
        };
        Self {
            noise: get(|b| b.noise),
            damp: get(|b| b.damp.y),
            loss: get(|b| b.damp.loss.a),
            delay: get(|b| b.damp.delay),
            key: [get(|b| b.damp.key.0), get(|b| b.damp.key.1)],
            trim: get(|b| b.tuner.trim),
            phase: get(|b| b.tuner.phase),
            turns: get(|b| b.tuner.turns),
            z: [get(|b| b.tuner.z[0].0), get(|b| b.tuner.z[0].1), get(|b| b.tuner.z[1].0), get(|b| b.tuner.z[1].1)],
            dc: [get(|b| b.dc.x), get(|b| b.dc.y)],
            dc_k: get(|b| b.dc.k),
            quiet: get(|b| b.doze.quiet),
        }
    }

    fn store(&self, b: &mut [Option<&mut Bow>; 4]) {
        let mut put = |x: F4, f: fn(&mut Bow) -> &mut f32| {
            for (b, x) in b.iter_mut().zip(x.array()) {
                if let Some(b) = b {
                    *f(b) = x;
                }
            }
        };
        put(self.noise, |b| &mut b.noise);
        put(self.damp, |b| &mut b.damp.y);
        put(self.phase, |b| &mut b.tuner.phase);
        put(self.turns, |b| &mut b.tuner.turns);
        put(self.z[0], |b| &mut b.tuner.z[0].0);
        put(self.z[1], |b| &mut b.tuner.z[0].1);
        put(self.z[2], |b| &mut b.tuner.z[1].0);
        put(self.z[3], |b| &mut b.tuner.z[1].1);
        put(self.dc[0], |b| &mut b.dc.x);
        put(self.dc[1], |b| &mut b.dc.y);
        put(self.quiet, |b| &mut b.doze.quiet);
    }

    /// [`Damper::set`]
    #[inline(always)]
    fn set_damper(&mut self, b: &mut [Option<&mut Bow>; 4], cut: F4, f: F4) {
        let off = |x: F4, key: F4, by: f32| (x - key).abs().gt(F4::splat(by) * x);
        // A key that is NaN has never been set.
        let same = self.key[0].ge(F4::ZERO);
        if off(cut, self.key[0], 1e-4).any() || off(f, self.key[1], 1e-3).any() || !same.all() {
            for (b, (cut, f)) in b.iter_mut().zip(cut.array().into_iter().zip(f.array())) {
                if let Some(b) = b {
                    b.damp.set(cut, f);
                }
            }
            let now = Self::load(b);
            (self.loss, self.delay, self.key) = (now.loss, now.delay, now.key);
        }
    }

    /// [`Tuner::next`]
    #[inline(always)]
    fn tune(&mut self, b: &mut [Option<&mut Bow>; 4], x: F4, f: F4) {
        self.phase += f;
        self.phase -= self.phase.floor();
        let (c, s) = ((self.phase + F4::splat(0.25)).sine(), self.phase.sine());
        let k = (f * F4::splat(0.7)).min(F4::splat(0.2));
        let z = &mut self.z;
        let (re, im) = (x * c, -x * s);
        z[0] += (re - z[0]) * k;
        z[1] += (im - z[1]) * k;
        z[2] += (z[0] - z[2]) * k;
        z[3] += (z[1] - z[3]) * k;
        self.turns += f;
        if self.turns.ge(F4::splat(Tuner::TURNS)).any() {
            let turns = self.turns.array();
            self.store(b);
            for (b, turns) in b.iter_mut().zip(turns) {
                if let Some(b) = b.as_mut().filter(|_| turns >= Tuner::TURNS) {
                    b.tuner.compare();
                }
            }
            let now = Self::load(b);
            (self.turns, self.trim) = (now.turns, now.trim);
        }
    }
}

/// Inputs of four strings, by port and frame.
type Ports4 = [[F4; BLOCK]; 7];

impl Bow {
    /// Will the string certainly sound for the whole block? Then it can be
    /// computed together with others.
    fn sounds(&self, bow: &[f32]) -> bool {
        bow.iter().all(|b| *b > 0.0) || self.doze.awake_for(bow.len())
    }

    fn batch(jobs: &mut [Job]) {
        let mut group: [Option<&mut Job>; 4] = Default::default();
        let mut count = 0;
        for j in jobs {
            let bow = j.inputs[1];
            if !j.get::<Self>().is_some_and(|b| b.sounds(bow)) {
                j.alone(7, 1);
                continue;
            }
            group[count] = Some(j);
            count += 1;
            if count == 4 {
                Self::run4(&mut group);
                (group, count) = (Default::default(), 0);
            }
        }
        match &mut group {
            [Some(j), None, ..] => j.alone(7, 1),
            [None, ..] => {}
            _ => Self::run4(&mut group),
        }
    }

    /// [`Kernel::process`] for two to four strings, all awake.
    fn run4(group: &mut [Option<&mut Job>; 4]) {
        let mut ports: Ports4 = [[F4::ZERO; BLOCK]; 7];
        let mut n = 0;
        const REST: [f32; BLOCK] = [0.0; BLOCK];
        for (p, port) in ports.iter_mut().enumerate() {
            let mut x: [&[f32]; 4] = [&REST; 4];
            for (x, j) in x.iter_mut().zip(group.iter()) {
                if let Some(j) = j {
                    *x = j.inputs[p];
                    n = x.len();
                }
            }
            for (s, v) in port[..n].iter_mut().enumerate() {
                *v = F4::new([x[0][s], x[1][s], x[2][s], x[3][s]]);
            }
        }
        let mut bows: [Option<&mut Bow>; 4] = [None, None, None, None];
        let mut outs: [Option<&mut [f32]>; 4] = [None, None, None, None];
        for (l, j) in group.iter_mut().enumerate() {
            if let Some(j) = j {
                let Job { kernel, outputs, .. } = &mut **j;
                bows[l] = kernel.as_any_mut().and_then(|k| k.downcast_mut());
                outs[l] = Some(&mut *outputs[0]);
            }
        }
        let sr = bows.iter().flatten().next().map_or(48_000.0, |b| b.sr);
        let dull = Dull::new(0.3, sr);
        let mut m = FourBows::load(&bows);
        let s4 = F4::splat;
        let one = s4(1.0);
        for s in 0..n {
            let f = ports[0][s].lim(20.0, 0.1 * sr).div(s4(sr));
            let bow = ports[1][s].lim(0.0, 1.0);
            let pressure = ports[2][s].lim(0.0, 1.0);
            let damping = ports[4][s].lim(0.0, 1.0);
            let cut = (s4(9000.0) - s4(6500.0) * damping).div(s4(sr));
            m.set_damper(&mut bows, cut.max(s4(1.5) * f), f);
            let total = (one.div(f) - m.delay) * m.trim;
            let beta = s4(0.11) + s4(0.12) * ports[3][s].lim(0.0, 1.0);
            let near = (beta * total).max(s4(MIN_DELAY)).min(s4(0.5) * total);
            let (at_bridge, at_nut) = (near.array(), (total - near).array());
            let mut read = [[0.0f32; 4]; 3];
            for (l, b) in bows.iter_mut().enumerate() {
                if let Some(b) = b {
                    read[0][l] = b.bridge.read(at_bridge[l]);
                    read[1][l] = b.neck.read(at_nut[l]);
                    read[2][l] = b.rng.bipolar();
                }
            }
            let [bridge, neck, rosin] = [F4::new(read[0]), F4::new(read[1]), F4::new(read[2])];
            m.damp = bridge + (m.damp - bridge) * m.loss;
            let from_bridge = s4(-0.985) * m.damp;
            let from_nut = s4(-0.995) * neck;
            m.noise += (rosin * s4(dull.gain) - m.noise) * s4(dull.k);
            let v = s4(0.2) * bow.sqrt() * (one + s4(0.9) * ports[5][s].lim(0.0, 1.0) * m.noise);
            let string = from_bridge + from_nut;
            let slip = v - string;
            let steep = s4(3.9) - s4(2.5) * pressure;
            let g = slip.abs() * steep + s4(0.75);
            let g = g * g;
            let g = one.div(g * g).min(s4(0.98));
            let push = slip * g * (bow * s4(40.0)).min(one);
            let (to_neck, to_bridge) = ((from_bridge + push).array(), (from_nut + push).array());
            m.tune(&mut bows, from_bridge, f);
            let y = from_bridge - m.dc[0] + m.dc_k * m.dc[1];
            m.dc = [from_bridge, y.abs().gt(s4(1e-15)).keep(y)];
            let y = (m.dc[1] * (s4(0.35) + s4(0.65) * bow)).array();
            let amount = ports[6][s].lim(0.0, 1.0).array();
            let speed = string.array();
            let mut loud = [0.0f32; 4];
            for (l, (b, o)) in bows.iter_mut().zip(&mut outs).enumerate() {
                if let (Some(b), Some(o)) = (b, o) {
                    b.neck.push(to_neck[l]);
                    b.bridge.push(to_bridge[l]);
                    b.speed = speed[l];
                    o[s] = b.body.next(y[l], amount[l]) * BOW_GAIN;
                    loud[l] = o[s];
                }
            }
            let driven = bow.gt(F4::ZERO);
            let quiet = driven.pick(F4::ZERO, m.quiet);
            let loud = F4::new(loud).abs().max(string.abs());
            m.quiet = loud.lt(s4(Doze::SILENCE)).keep(quiet + one);
        }
        for (b, bow) in bows.iter_mut().zip(ports[1][n - 1].array()) {
            if let Some(b) = b.as_mut().filter(|_| bow > 0.0) {
                b.doze.sleeps(true);
            }
        }
        m.store(&mut bows);
    }
}

impl Kernel for Bow {
    fn batch(&self) -> Option<Batch> {
        Some(Self::batch)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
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
            self.noise = self.dull.next(self.noise, self.rng.bipolar());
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
    dull: Dull,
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
            dull: Dull::new(0.35, c.sample_rate),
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
            self.noise = self.dull.next(self.noise, self.rng.bipolar());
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
    dull: Dull,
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
            dull: Dull::new(0.4, c.sample_rate),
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
            self.noise = self.dull.next(self.noise, self.rng.bipolar());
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
