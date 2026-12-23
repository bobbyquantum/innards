//! Spring tank.

use super::parts::*;
use crate::kernel::{Config, MakeCtx, Rng};
use crate::math::{clean, sin2pi, tanh};

effect! { Spring, "spring", "Spring", "space",
    "Guitar-amp spring tank: four coils in which high notes travel slower than low ones, so every hit turns into a string of boings. Trigger `shake` to kick the amp.",
    "level of each of the four springs";
    DECAY = "decay", 2.2, 0.3, 8.0, "seconds to fall by 60 dB";
    TENSION = "tension", 0.5, 0.0, 1.0, "slack and slow to tight and quick";
    DRIP = "drip", 0.6, 0.0, 1.0, "how far the highs lag behind: from plain echo to boing";
    DRIVE = "drive", 0.25, 0.0, 1.0, "input transformer and tube";
    TONE = "tone", 3800.0, 800.0, 4500.0, "high cut in Hz; springs carry nothing above 4.5 kHz";
    LOW_CUT = "low cut", 130.0, 20.0, 800.0, "Hz";
    SHAKE = "shake", 0.0, 0.0, 1.0, "rising past 0.5 kicks the tank";
    WIDTH = "width", 0.7, 0.0, 1.0, "spread of the springs";
    MIX = "mix", 0.35, 0.0, 1.0, "dry to wet";
}

const SPRINGS: usize = 4;
type Coils = [f32; SPRINGS];

/// Allpass stages per coil and pass.
const STAGES: usize = 100;
/// Springs carry nothing above 4 to 5 kHz, so they run at a rate near this.
const RATE: f32 = 9600.0;
/// One-pole coefficient of the losses in the wire.
const WIRE: f32 = 0.88;
/// Round trip of each coil in seconds at half tension.
const TRIP: Coils = [0.0353, 0.0427, 0.0391, 0.0478];

/// Steep low-pass for both ends of the slow section (6th order).
#[derive(Default)]
struct Gate([Svf; 3]);

impl Gate {
    fn new(hz: f32, sr: f32) -> Self {
        let mut g = Self::default();
        for (f, q) in g.0.iter_mut().zip([0.517_6, 0.707_1, 1.931_9]) {
            f.set(hz, q, sr);
        }
        g
    }
    #[inline(always)]
    fn tick(&mut self, x: Frame) -> Frame {
        self.0.iter_mut().fold(x, |v, f| f.low(v))
    }
    fn clear(&mut self) {
        self.0.iter_mut().for_each(Svf::clear);
    }
}

struct Spring {
    sr: f32,
    /// Every `every`-th frame runs the springs, at `slow` Hz.
    every: usize,
    slow: f32,
    count: usize,
    down: Gate,
    up: Gate,
    input: Cuts,
    chirp: Chirp<SPRINGS>,
    rings: [Ring; SPRINGS],
    /// Delay in slow samples, loop gain.
    trip: Coils,
    gain: Coils,
    lag: f32,
    damp: Coils,
    dc: [Coils; 2],
    rng: Rng,
    seed: u64,
    wander: [Coils; 2],
    kick: f32,
    kick_phase: f32,
    shaken: bool,
    out: Frame,
    level: Coils,
    fresh: bool,
}

impl Spring {
    /// One step of all four coils.
    fn coils(&mut self, x: Frame, a: f32, width: f32) -> Frame {
        // Coils never hang quite still.
        for i in 0..SPRINGS {
            self.wander[0][i] += 0.004 * (self.rng.bipolar() - self.wander[0][i]);
            self.wander[1][i] += 0.004 * (self.wander[0][i] - self.wander[1][i]);
        }
        let mut back = [0.0; SPRINGS];
        let mut heard = [0.0; SPRINGS];
        for i in 0..SPRINGS {
            let d = self.trip[i] + 12.0 * self.wander[1][i];
            back[i] = self.rings[i].read(d as f64);
            heard[i] = self.rings[i].read(0.5 * d as f64);
        }
        // Wire losses: highs fade a little faster than the rest.
        for i in 0..SPRINGS {
            self.damp[i] += WIRE * (back[i] - self.damp[i]);
            // Both coils of a side hear it, wound in opposite directions.
            let sign = if i < 2 { 1.0 } else { -1.0 };
            back[i] = sign * x[i & 1] + self.gain[i] * self.damp[i];
        }
        let v = self.chirp.tick(back, a);
        for i in 0..SPRINGS {
            // Blocks the offset the loop would otherwise collect.
            self.dc[1][i] = clean(v[i] - self.dc[0][i] + 0.995 * self.dc[1][i]);
            self.dc[0][i] = v[i];
            self.rings[i].push(self.dc[1][i]);
            self.level[i] = (0.999 * self.level[i]).max(heard[i].abs());
        }
        let l = heard[0] - heard[2];
        let r = heard[1] - heard[3];
        let near = 0.5 + 0.5 * width;
        [near * l + (1.0 - near) * r, near * r + (1.0 - near) * l]
    }

    /// The bang of a kicked amplifier: thump plus rattle.
    #[inline(always)]
    fn shake(&mut self, on: bool) -> f32 {
        if on && !self.shaken {
            self.kick = 1.0;
            self.kick_phase = 0.0;
        }
        self.shaken = on;
        if self.kick < 1e-4 {
            return 0.0;
        }
        self.kick *= 1.0 - 22.0 / self.sr;
        self.kick_phase += (90.0 + 160.0 * self.kick) / self.sr;
        self.kick * (0.9 * sin2pi(self.kick_phase) + 0.7 * self.kick * self.kick * self.rng.bipolar())
    }
}

impl Fx<N> for Spring {
    const MIX: Option<usize> = Some(MIX);
    const RAW: &'static [usize] = &[SHAKE];

    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let every = ((sr / RATE).round() as usize).max(1);
        let slow = sr / every as f32;
        let seed = c.seed ^ ((c.lane as u64) << 32);
        let edge = 0.43 * slow;
        Self {
            sr,
            every,
            slow,
            count: 0,
            down: Gate::new(edge, sr),
            up: Gate::new(edge, sr),
            input: Cuts::default(),
            chirp: Chirp::new(STAGES),
            rings: std::array::from_fn(|_| Ring::seconds(0.12, slow)),
            trip: [0.0; SPRINGS],
            gain: [0.0; SPRINGS],
            lag: 0.0,
            damp: [0.0; SPRINGS],
            dc: [[0.0; SPRINGS]; 2],
            rng: Rng::new(seed),
            seed,
            wander: [[0.0; SPRINGS]; 2],
            kick: 0.0,
            kick_phase: 0.0,
            shaken: false,
            out: [0.0; 2],
            level: [0.0; SPRINGS],
            fresh: true,
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        let stretch = 2f32.powf(1.0 - 2.0 * c.target(TENSION));
        self.lag = if self.fresh { stretch } else { self.lag + (stretch - self.lag) * period_coef(0.12, self.sr) };
        self.fresh = false;
        let through = self.chirp.delay(dispersion(c.v[DRIP]), 1000.0 / self.slow);
        let w = (std::f32::consts::TAU * 1000.0 / self.slow).cos();
        let wire = WIRE / (1.0 - 2.0 * (1.0 - WIRE) * w + (1.0 - WIRE).powi(2)).sqrt();
        for i in 0..SPRINGS {
            self.trip[i] = TRIP[i] * self.lag * self.slow;
            let seconds = (self.trip[i] + through) / self.slow;
            // The wire filter below takes its share at 1 kHz, too.
            self.gain[i] = (10f32.powf(-3.0 * seconds / c.v[DECAY]) / wire).min(0.985);
        }
        self.input.set(c.v[LOW_CUT], c.v[TONE], self.sr);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for (x, y) in x.iter().zip(y) {
            c.tick();
            let kick = self.shake(c.v[SHAKE] > 0.5);
            let g = 0.5 + 3.5 * c.v[DRIVE];
            let hot = |v: f32| tanh(g * v + kick) / g.sqrt();
            let v = self.input.tick([hot(x[0]), hot(x[1])]);
            let v = self.down.tick(v);
            // Zero-stuffing: only every n-th frame carries the springs, and
            // the low-pass behind fills in the rest.
            let mut slow = [0.0; 2];
            if self.count == 0 {
                self.out = self.coils(v, dispersion(c.v[DRIP]), c.v[WIDTH]);
                slow = self.out.map(|v| v * self.every as f32);
            }
            self.count = (self.count + 1) % self.every;
            let wet = self.up.tick(slow).map(|v| 0.65 * v);
            *y = blend(*x, wet, c.v[MIX]);
        }
    }

    fn reset(&mut self) {
        self.count = 0;
        self.down.clear();
        self.up.clear();
        self.input.clear();
        self.chirp.clear();
        self.rings.iter_mut().for_each(Ring::clear);
        self.damp = [0.0; SPRINGS];
        self.dc = [[0.0; SPRINGS]; 2];
        self.rng = Rng::new(self.seed);
        self.wander = [[0.0; SPRINGS]; 2];
        self.kick = 0.0;
        self.shaken = false;
        self.level = [0.0; SPRINGS];
        self.fresh = true;
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &self.level)
    }
}

/// Allpass coefficient for the drip knob.
fn dispersion(drip: f32) -> f32 {
    0.15 + 0.6 * drip
}
