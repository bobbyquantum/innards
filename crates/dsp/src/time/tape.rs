//! Tape machine.

use super::parts::*;
use crate::osc::util::hiss_gain;
use crate::kernel::{Config, MakeCtx, Rng};
use crate::math::{db_to_gain, exp2, tanh};

effect! { Tape, "tape", "Tape machine", "time",
    "Reel-to-reel: magnetic saturation with memory, head bump, treble loss, wow, flutter, hiss and dropouts. Slower `speed` is darker with a lower, fatter bump; `age` wears the tape out.",
    "wow and flutter offset (ms), magnetisation -1..1, dropout gain 0..1";
    SPEED = "speed", 15.0, 1.875, 30.0, "inches per second: 30 is clean, 7.5 warm, 1.9 a dictaphone";
    DRIVE = "drive", 0.32, 0.0, 1.0, "recording level into the tape";
    WOW = "wow", 0.15, 0.0, 1.0, "slow pitch drift";
    FLUTTER = "flutter", 0.15, 0.0, 1.0, "fast pitch shimmer";
    BUMP = "bump", 0.5, 0.0, 1.0, "bass resonance of the playback head";
    HISS = "hiss", 0.15, 0.0, 1.0, "tape noise, up to -40 dBFS";
    AGE = "age", 0.15, 0.0, 1.0, "treble loss, more noise and dropouts";
    MIX = "mix", 1.0, 0.0, 1.0, "dry (time-aligned) to tape";
}

/// Distance between the record and playback heads: room for the wobble.
const HEADS: f32 = 0.005;

/// Magnetisation with memory. The reversible part follows a Langevin-like
/// curve; the irreversible part only moves while the field moves, which
/// opens a hysteresis loop as the level rises. This is Jiles-Atherton
/// reduced to its rate-independent core and integrated exactly, so no
/// input can make it unstable.
#[derive(Clone, Copy, Default)]
struct Magnet {
    field: f32,
    pinned: f32,
}

/// Share of the irreversible part, and the field needed to move it.
const PINNED: f32 = 0.3;
const COERCIVITY: f32 = 0.35;

impl Magnet {
    #[inline(always)]
    fn tick(&mut self, h: f32) -> f32 {
        let free = tanh(h);
        let moved = (h - self.field).abs() * (1.0 / COERCIVITY);
        self.pinned += (free - self.pinned) * (moved / (1.0 + moved)).min(1.0);
        self.field = h;
        // Unity slope for small signals, where the pinned part stays put.
        (free * (1.0 - PINNED) + self.pinned * PINNED) * (1.0 / (1.0 - PINNED))
    }
}

struct Tape {
    sr: f32,
    seed: u64,
    rng: Rng,
    magnet: [Magnet; 2],
    over: [Over2; 2],
    bump: Svf,
    below: Svf,
    loss: [Svf; 2],
    rings: [Ring; 2],
    dry: [Ring; 2],
    wobble: [Wobble; 2],
    offset: Ramp<2>,
    hiss_tone: Svf,
    /// Dropouts: seconds left, depth, and the smoothed gain.
    drop: (f32, f32),
    dropout: Ramp<1>,
    gain: Ramp<2>,
}

impl Tape {
    fn wobbles(seed: u64, sr: f32) -> [Wobble; 2] {
        [Wobble::new(seed ^ 0x7a9e, sr), Wobble::new(seed ^ 0x11, sr)]
    }

    /// Next dropout gain target: occasional dips of 20 to 150 ms.
    fn drop_gain(&mut self, age: f32) -> f32 {
        let dt = PERIOD as f32 / self.sr;
        if self.drop.0 > 0.0 {
            self.drop.0 -= dt;
        } else if self.rng.unit() < 2.5 * age * age * dt {
            self.drop = (0.02 + 0.13 * self.rng.unit(), age * (0.3 + 0.6 * self.rng.unit()));
        }
        if self.drop.0 > 0.0 { 1.0 - self.drop.1 } else { 1.0 }
    }
}

impl Fx<N> for Tape {
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let seed = c.seed ^ ((c.lane as u64) << 32);
        let ring = || Ring::seconds(HEADS + MAX_WOBBLE + 0.001, sr);
        let mut hiss_tone = Svf::default();
        hiss_tone.set(4500.0, 0.6, sr);
        Self {
            sr,
            seed,
            rng: Rng::new(seed),
            magnet: Default::default(),
            over: Default::default(),
            bump: Svf::default(),
            below: Svf::default(),
            loss: Default::default(),
            rings: [ring(), ring()],
            dry: [ring(), ring()],
            wobble: Self::wobbles(seed, sr),
            offset: Ramp::new(),
            hiss_tone,
            drop: (0.0, 0.0),
            dropout: Ramp::new(),
            gain: Ramp::new(),
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        let (speed, age) = (c.v[SPEED], c.v[AGE]);
        // Slow machines wobble more.
        let shaky = (15.0 / speed).powf(0.25).min(1.4);
        let (wow, flutter) = ((c.v[WOW] * shaky).min(1.0), (c.v[FLUTTER] * shaky).min(1.0));
        let a = self.wobble[0].next(wow, flutter, 0.55);
        let b = self.wobble[1].next(wow, flutter, 0.55);
        // The right track weaves slightly against the left.
        self.offset.aim(&[a, 0.97 * a + 0.03 * b].map(|o| (HEADS + o) * self.sr));

        self.bump.set((5.2 * speed).clamp(24.0, 160.0), 1.1, self.sr);
        self.below.set((1.6 * speed).clamp(14.0, 40.0), BUTTERWORTH, self.sr);
        let top = 21_000.0 * (speed / 15.0).powf(0.62) * (1.0 - 0.72 * age);
        self.loss[0].set(top.min(0.47 * self.sr), 0.6, self.sr);
        self.loss[1].set((1.7 * top).min(0.48 * self.sr), 0.6, self.sr);

        let g = 0.35 * exp2(4.5 * c.v[DRIVE]);
        let hiss = c.v[HISS];
        let level = hiss * hiss * db_to_gain(-36.0) * (1.0 + age) * (15.0 / speed).sqrt().min(2.0) * hiss_gain(self.sr);
        self.gain.aim(&[g, level]);
        // Fades of a few milliseconds around each dropout.
        let goal = self.drop_gain(age);
        let d = if self.dropout.v[0] == 0.0 { 1.0 } else { self.dropout.v[0] };
        self.dropout.aim(&[d + (goal - d) * period_coef(0.006, self.sr)]);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        let heads = (HEADS * self.sr) as usize;
        for (x, y) in x.iter().zip(y) {
            c.tick();
            self.offset.tick();
            self.dropout.tick();
            self.gain.tick();
            let [g, hiss] = self.gain.v;
            // Hotter recordings come back somewhat louder, not 27 dB.
            let back = g.powf(-0.8);
            let mut v = *x;
            for i in 0..2 {
                let m = &mut self.magnet[i];
                v[i] = back * self.over[i].run(v[i] * g, |h| m.tick(h));
                self.dry[i].push(x[i]);
            }
            let v = self.bump.bell(self.below.high(v), 0.75 * c.v[BUMP]);
            let v = self.loss[0].low(v);
            let v = self.loss[1].low(v);
            for i in 0..2 {
                self.rings[i].push(v[i]);
            }
            let noise = self.hiss_tone.tick([self.rng.bipolar(), self.rng.bipolar()]);
            let mut wet = [0.0; 2];
            for i in 0..2 {
                let play = self.rings[i].read(self.offset.v[i] as f64) * self.dropout.v[0];
                wet[i] = play + hiss * (noise.band[i] + 0.3 * noise.low[i]);
            }
            // Same path, dry against wet: a straight blend keeps level.
            let dry = [self.dry[0].at(heads), self.dry[1].at(heads)];
            *y = lerp(dry, wet, c.v[MIX]);
        }
    }

    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.magnet = Default::default();
        self.over = Default::default();
        self.bump.clear();
        self.below.clear();
        self.loss.iter_mut().for_each(Svf::clear);
        self.hiss_tone.clear();
        self.rings.iter_mut().chain(&mut self.dry).for_each(Ring::clear);
        self.wobble = Self::wobbles(self.seed, self.sr);
        self.offset = Ramp::new();
        self.dropout = Ramp::new();
        self.gain = Ramp::new();
        self.drop = (0.0, 0.0);
    }

    fn latency(&self) -> usize {
        (HEADS * self.sr) as usize
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let ms = self.offset.v[0] / self.sr * 1000.0 - HEADS * 1000.0;
        fill(out, &[ms, tanh(self.magnet[0].field), self.dropout.v[0]])
    }
}
