//! Rotating speaker: horn and drum in a cabinet, two microphones.

use super::parts::*;
use crate::kernel::{Config, MakeCtx};
use crate::math::{sin2pi, tanh};

effect! { Rotary, "rotary", "Rotary speaker", "time",
    "Organ cabinet with a spinning treble horn and bass drum. Flip `speed` between 0 (slow) and 1 (fast) and they spin up and down at their own pace.",
    "horn angle (turns), drum angle (turns), horn speed (Hz), drum speed (Hz)";
    SPEED = "speed", 0.0, 0.0, 1.0, "0 slow (chorale), 1 fast (tremolo), anything between";
    BRAKE = "brake", 0.0, 0.0, 1.0, "above 0.5 the rotors stop";
    ACCEL = "inertia", 1.0, 0.1, 4.0, "how long speed changes take; 1 is a real cabinet";
    DRIVE = "drive", 0.3, 0.0, 1.0, "tube amplifier";
    BALANCE = "horn", 0.5, 0.0, 1.0, "balance from drum to horn";
    DISTANCE = "distance", 0.35, 0.0, 1.0, "microphone distance: near is choppy, far is smooth";
    WIDTH = "width", 0.8, 0.0, 1.0, "angle between the two microphones";
    MIX = "mix", 1.0, 0.0, 1.0, "dry to cabinet";
}

const SOUND: f32 = 343.0;
const HORN: Rotor = Rotor { slow: 0.80, fast: 6.7, up: 0.55, down: 0.8, radius: 0.19 };
const DRUM: Rotor = Rotor { slow: 0.67, fast: 5.7, up: 1.7, down: 1.2, radius: 0.12 };

/// Speeds in Hz, time constants in seconds, radius in metres.
struct Rotor {
    slow: f32,
    fast: f32,
    up: f32,
    down: f32,
    radius: f32,
}

/// What one microphone hears of a rotor: delay in samples, level, and how
/// much of the top end reaches it, for the direct sound and for the
/// reflection off the cabinet's back wall.
#[derive(Default, Clone, Copy)]
struct Heard {
    delay: f32,
    level: f32,
    air: f32,
}

struct Rotary {
    sr: f32,
    cross: Svf,
    cross2: Svf,
    /// Splits off the horn's top end, which only reaches a mic it faces.
    dull: Svf,
    /// Horn full band, horn without its top end, drum.
    rings: [Ring; 3],
    angle: [f32; 2],
    hz: [f32; 2],
    /// Per mic: horn direct, horn reflected, drum (delay, level, air).
    heard: [Ramp<9>; 2],
    cabinet: Cuts,
    fresh: bool,
}

/// `angle` is in turns, 0 when the rotor faces the microphone.
fn hear(r: &Rotor, angle: f32, distance: f32, focus: f32, sr: f32) -> Heard {
    let facing = sin2pi(angle + 0.25);
    // `sin2pi` may undershoot -1, and there is a square root below.
    let near = (0.5 + 0.5 * facing).max(0.0);
    Heard {
        delay: (0.4 + r.radius * (1.0 - facing)) / SOUND * sr,
        level: 1.0 - focus * (1.0 - near * near.sqrt()) * (1.0 - 0.6 * distance),
        air: near * near,
    }
}

impl Fx<N> for Rotary {
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let mut s = Self {
            sr,
            cross: Svf::default(),
            cross2: Svf::default(),
            dull: Svf::default(),
            rings: std::array::from_fn(|_| Ring::seconds(0.012, sr)),
            angle: [0.0, 0.3],
            hz: [HORN.slow, DRUM.slow],
            heard: [Ramp::new(), Ramp::new()],
            cabinet: Cuts::default(),
            fresh: true,
        };
        s.cross.set(800.0, BUTTERWORTH, sr);
        s.cross2.set(800.0, BUTTERWORTH, sr);
        s.dull.set(1900.0, 0.6, sr);
        s.cabinet.set(38.0, 7500.0, sr);
        s
    }

    fn update(&mut self, c: &Ctl<N>) {
        let dt = PERIOD as f32 / self.sr;
        for (i, r) in [&HORN, &DRUM].into_iter().enumerate() {
            let goal = if c.on(BRAKE) { 0.0 } else { r.slow + (r.fast - r.slow) * c.target(SPEED) };
            let tau = if goal > self.hz[i] { r.up } else { r.down } * c.v[ACCEL];
            self.hz[i] = if self.fresh { goal } else { self.hz[i] + (goal - self.hz[i]) * (dt / tau).min(1.0) };
            // The drum turns against the horn.
            let way = if i == 0 { 1.0 } else { -1.0 };
            self.angle[i] = (self.angle[i] + way * self.hz[i] * dt).rem_euclid(1.0);
        }
        self.fresh = false;
        let d = c.v[DISTANCE];
        let mic = 0.25 * c.v[WIDTH];
        for (m, side) in [-0.5f32, 0.5].into_iter().enumerate() {
            let a = self.angle.map(|a| a + side * mic);
            let direct = hear(&HORN, a[0], d, 0.85, self.sr);
            // The mouth facing away reaches the mic later, via the wood.
            let mut wall = hear(&HORN, 0.5 - a[0] + side * 0.1, d, 0.7, self.sr);
            wall.delay += 0.0019 * self.sr;
            wall.level *= 0.25 + 0.2 * d;
            let drum = hear(&DRUM, a[1], d, 0.55, self.sr);
            self.heard[m].aim(&[
                direct.delay, direct.level, direct.air,
                wall.delay, wall.level, wall.air * 0.5,
                drum.delay, drum.level, 0.0,
            ]);
        }
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for (x, y) in x.iter().zip(y) {
            c.tick();
            self.heard[0].tick();
            self.heard[1].tick();
            let g = 0.4 + 3.6 * c.v[DRIVE] * c.v[DRIVE];
            // A little bias gives the tube its even harmonics; the crossover
            // and cabinet filters take care of the resulting offset.
            let v = g * 0.5 * (x[0] + x[1]);
            let v = (tanh(v + 0.15) - 0.148_885) / g.powf(0.8);

            // Linkwitz-Riley crossover: two Butterworth stages, sums flat.
            let b = self.cross.tick([v, v]);
            let b = self.cross2.tick([b.low[0], b.high[0]]);
            let (drum, horn) = (b.low[0], b.high[1]);
            let dull = self.dull.low([horn, horn])[0];
            self.rings[0].push(horn - dull);
            self.rings[1].push(dull);
            self.rings[2].push(drum);

            let balance = c.v[BALANCE];
            let (gh, gd) = (2.0 * balance.min(0.5), 2.0 * (1.0 - balance).min(0.5));
            let mut wet = [0.0; 2];
            for (w, h) in wet.iter_mut().zip(&self.heard) {
                let h = &h.v;
                let horn = |d: f32, level: f32, air: f32| {
                    level * (self.rings[1].read(d as f64) + (0.15 + 1.1 * air) * self.rings[0].read(d as f64))
                };
                *w = 1.25 * gh * (horn(h[0], h[1], h[2]) + horn(h[3], h[4], h[5]))
                    + 1.15 * gd * h[7] * self.rings[2].read(h[6] as f64);
            }
            *y = blend(*x, self.cabinet.tick(wet), c.v[MIX]);
        }
    }

    fn reset(&mut self) {
        self.rings.iter_mut().for_each(Ring::clear);
        self.cross.clear();
        self.cross2.clear();
        self.dull.clear();
        self.cabinet.clear();
        self.angle = [0.0, 0.3];
        self.heard = [Ramp::new(), Ramp::new()];
        self.fresh = true;
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &[self.angle[0], self.angle[1], self.hz[0], self.hz[1]])
    }
}
