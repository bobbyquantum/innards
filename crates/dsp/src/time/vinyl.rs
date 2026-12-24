//! A record and the deck it plays on.

use super::parts::*;
use crate::osc::util::hiss_gain;
use crate::kernel::{Config, MakeCtx, Rng};
use crate::math::{exp2, sin2pi, tanh};

effect! { Vinyl, "vinyl", "Vinyl", "time",
    "Worn record: dust crackle, a scratch that comes round with every turn, rumble, surface noise, warped pitch, tracing distortion and bass folded to mono.",
    "platter angle (turns), crackle level";
    CRACKLE = "crackle", 0.3, 0.0, 1.0, "dust: how many ticks and how loud";
    SCRATCH = "scratch", 0.15, 0.0, 1.0, "clicks that repeat every turn";
    NOISE = "noise", 0.25, 0.0, 1.0, "surface hiss";
    RUMBLE = "rumble", 0.2, 0.0, 1.0, "motor and bearing";
    WARP = "warp", 0.2, 0.0, 1.0, "pitch bending with every turn";
    WEAR = "wear", 0.25, 0.0, 1.0, "dull, distorted groove";
    MONO = "mono bass", 150.0, 20.0, 500.0, "Hz below which both sides are the same";
    RPM = "rpm", 33.3, 16.0, 78.0, "revolutions per minute";
    MIX = "mix", 1.0, 0.0, 1.0, "clean to record";
}

const CENTRE: f32 = 0.0055;
const SCRATCHES: usize = 5;

struct Vinyl {
    sr: f32,
    seed: u64,
    rng: Rng,
    rings: [Ring; 2],
    dry: [Ring; 2],
    angle: f32,
    offset: Ramp<1>,
    /// (angle, level, pan) of each scratch.
    scratches: [[f32; 3]; SCRATCHES],
    /// Rings with each tick: small, bright and slightly different every time.
    needle: [Svf; 2],
    tick: Frame,
    shown: f32,
    bass: Svf,
    wear: Cuts,
    hiss: Svf,
    rumble: Svf,
    hum: f32,
}

impl Vinyl {
    /// Impulses for this frame: Poisson dust plus passing scratches.
    #[inline(always)]
    fn clicks(&mut self, crackle: f32, scratch: f32, before: f32) -> Frame {
        let mut hit = [0.0; 2];
        // 2 to 60 ticks per second, most of them tiny.
        if self.rng.unit() < crackle * exp2(1.0 + 5.0 * crackle) / self.sr {
            let u = self.rng.unit();
            let level = (0.08 + 0.92 * u * u * u * u) * (0.3 + 0.7 * crackle);
            let pan = self.rng.unit();
            let sign = if self.rng.unit() < 0.5 { -1.0 } else { 1.0 };
            hit = [sign * level * (1.0 - 0.8 * pan), sign * level * (0.2 + 0.8 * pan)];
            self.needle[1].set(2200.0 + 5000.0 * self.rng.unit(), 0.9, self.sr);
        }
        if scratch > 0.0 {
            for [at, level, pan] in self.scratches {
                let passed = if self.angle >= before { before < at && at <= self.angle } else { at > before || at <= self.angle };
                if passed {
                    let l = 1.3 * level * scratch * (0.8 + 0.4 * self.rng.unit());
                    hit[0] += l * (1.0 - 0.6 * pan);
                    hit[1] += l * (0.4 + 0.6 * pan);
                }
            }
        }
        hit
    }

    fn tune_fixed(&mut self) {
        self.needle[0].set(1100.0, 0.8, self.sr);
        self.needle[1].set(4000.0, 0.9, self.sr);
        self.hiss.set(5200.0, 0.5, self.sr);
        self.rumble.set(32.0, 1.4, self.sr);
    }
}

impl Fx<N> for Vinyl {
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let seed = c.seed ^ ((c.lane as u64) << 32);
        let mut rng = Rng::new(seed ^ 0x5c7a);
        let ring = || Ring::seconds(2.0 * CENTRE, sr);
        let mut v = Self {
            sr,
            seed,
            scratches: std::array::from_fn(|i| {
                // One long radial scratch and a few strays.
                [rng.unit(), if i == 0 { 1.0 } else { 0.15 + 0.4 * rng.unit() }, rng.unit()]
            }),
            rng: Rng::new(seed),
            rings: [ring(), ring()],
            dry: [ring(), ring()],
            angle: 0.0,
            offset: Ramp::new(),
            needle: Default::default(),
            tick: [0.0; 2],
            shown: 0.0,
            bass: Svf::default(),
            wear: Cuts::default(),
            hiss: Svf::default(),
            rumble: Svf::default(),
            hum: 0.0,
        };
        v.tune_fixed();
        v
    }

    fn update(&mut self, c: &Ctl<N>) {
        let a = self.angle;
        let warp = 0.62 * sin2pi(a) + 0.28 * sin2pi(2.0 * a + 0.3) + 0.1 * sin2pi(5.0 * a);
        // An off-centre hole swings the pitch by the same ratio at any speed.
        let turn = 60.0 / c.v[RPM];
        let swing = (0.0045 * turn / 1.8).min(0.9 * CENTRE) * c.v[WARP] * c.v[WARP].sqrt();
        self.offset.aim(&[(CENTRE + swing * warp) * self.sr]);
        self.bass.set(c.v[MONO], 0.5, self.sr);
        self.wear.set(16.0, 19_000.0 * exp2(-2.6 * c.v[WEAR]), self.sr);
        self.shown *= 0.995;
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        let centre = (CENTRE * self.sr) as usize;
        let white = hiss_gain(self.sr);
        for (x, y) in x.iter().zip(y) {
            c.tick();
            self.offset.tick();
            let before = self.angle;
            self.angle = (self.angle + c.v[RPM] / (60.0 * self.sr)).fract();
            for i in 0..2 {
                self.rings[i].push(x[i]);
                self.dry[i].push(x[i]);
            }
            let d = self.offset.v[0] as f64;
            let groove = [self.rings[0].read(d), self.rings[1].read(d)];

            // Low side signal would throw the needle out: cut to mono.
            let side = 0.5 * (groove[0] - groove[1]);
            let mid = 0.5 * (groove[0] + groove[1]);
            let b = self.bass.tick([side, 0.0]);
            // At Q 0.5 this sum is a one-pole high-pass, gentle as the
            // elliptic equaliser of a cutting lathe.
            let side = b.high[0] + b.band[0];

            // Tracing distortion grows with level and wear, mostly even.
            let wear = c.v[WEAR];
            let g = 0.4 + 1.8 * wear;
            let trace = |v: f32| {
                let v = tanh(g * v) / g;
                v + 0.18 * wear * v * v.abs().min(1.0) - 0.22 * wear * v * v
            };
            let music = self.wear.tick([trace(mid + side), trace(mid - side)]);

            let hit = self.clicks(c.v[CRACKLE], c.v[SCRATCH], before);
            self.shown = self.shown.max(hit[0].abs() + hit[1].abs());
            // A short burst rather than a single sample carries energy.
            self.tick = [0, 1].map(|i| self.tick[i] * (1.0 - 9000.0 / self.sr).max(0.0) + hit[i]);
            let body = self.needle[0].tick(self.tick).band;
            let edge = self.needle[1].tick(self.tick).band;

            let noise = self.hiss.tick([self.rng.bipolar() * white, self.rng.bipolar() * white]);
            let hiss = 0.02 * c.v[NOISE] * c.v[NOISE];
            let n = 0.5 * (noise.low[0] + noise.low[1]);
            self.hum = (self.hum + 50.0 / self.sr).fract();
            let low = self.rumble.low([n, noise.low[1]]);
            let rumble = c.v[RUMBLE] * c.v[RUMBLE];
            let mut wet = [0.0; 2];
            for i in 0..2 {
                wet[i] = music[i]
                    + 0.22 * body[i]
                    + 0.30 * edge[i]
                    + hiss * (0.6 * noise.band[i] + 0.5 * noise.low[i])
                    + rumble * (0.9 * low[0] + 0.25 * low[i] + 0.004 * sin2pi(self.hum));
            }
            let dry = [self.dry[0].at(centre), self.dry[1].at(centre)];
            *y = lerp(dry, wet, c.v[MIX]);
        }
    }

    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.rings.iter_mut().chain(&mut self.dry).for_each(Ring::clear);
        self.angle = 0.0;
        self.offset = Ramp::new();
        self.tick = [0.0; 2];
        self.shown = 0.0;
        self.hum = 0.0;
        self.needle.iter_mut().for_each(Svf::clear);
        self.bass.clear();
        self.wear.clear();
        self.hiss.clear();
        self.rumble.clear();
        self.tune_fixed();
    }

    fn latency(&self) -> usize {
        (CENTRE * self.sr) as usize
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &[self.angle, self.shown])
    }
}
