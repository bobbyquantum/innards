//! Pull the plug on the tape deck.

use super::parts::*;
use crate::kernel::{Config, MakeCtx};
use crate::math::sin2pi;

effect! { TapeStop, "tapestop", "Tape stop", "time",
    "While `stop` is up the sound slows down to a standstill; when it falls the tape spins up again and lands exactly on the live signal. Completely transparent while running.",
    "speed 0..1";
    STOP = "stop", 0.0, 0.0, 1.0, "above 0.5 the machine stops";
    STOP_TIME = "stop time", 0.8, 0.02, 4.0, "seconds until it stands still";
    START_TIME = "start time", 0.35, 0.02, 2.0, "seconds until it is back at speed";
    CURVE = "curve", 0.35, 0.0, 1.0, "0 drops in a straight line, 1 plunges first and lingers";
}

const LONGEST: f32 = 4.0;
/// Handover between the stopping and the starting playback, in seconds.
const FADE: f32 = 0.012;

/// A playback head on a prescribed speed curve. Delay is computed from the
/// curve instead of summed up, so spinning up ends at exactly zero.
#[derive(Clone, Copy)]
struct Head {
    /// Progress 0..1 along the curve.
    u: f64,
    step: f64,
    power: f64,
    frames: f64,
    starting: bool,
    /// Delay already present when a stop began.
    base: f64,
}

/// Already running at full speed.
const LIVE: Head = Head { u: 1.0, step: 0.0, power: 1.0, frames: 1.0, starting: true, base: 0.0 };

impl Head {
    /// Begin at the point of the curve where the speed is `speed`.
    fn new(starting: bool, speed: f64, seconds: f32, curve: f32, sr: f32) -> Self {
        let power = 1.0 + 2.0 * curve as f64;
        let frames = (seconds * sr) as f64;
        let x = speed.clamp(0.0, 1.0).powf(1.0 / power);
        Self {
            u: if starting { x } else { 1.0 - x },
            step: 1.0 / frames,
            power,
            frames,
            starting,
            base: 0.0,
        }
    }
    fn speed(&self) -> f64 {
        let x = if self.starting { self.u } else { 1.0 - self.u };
        if x >= 1.0 { 1.0 } else { x.max(0.0).powf(self.power) }
    }
    /// Samples behind the live signal.
    fn delay(&self) -> f64 {
        let p = self.power + 1.0;
        let u = self.u;
        let lost = if self.starting {
            (1.0 - u) - (1.0 - u.powf(p)) / p
        } else {
            u - (1.0 - (1.0 - u).powf(p)) / p
        };
        self.base + self.frames * lost.max(0.0)
    }
    fn advance(&mut self) {
        self.u = (self.u + self.step).min(1.0);
    }
}

struct TapeStop {
    sr: f32,
    rings: [Ring; 2],
    head: Head,
    old: Head,
    fade: f32,
    stopped: bool,
    filter: Svf,
}

impl TapeStop {
    fn play(&self, h: &Head) -> Frame {
        let d = h.delay();
        // Output of a head on standing tape is nothing, not a constant.
        let v = h.speed() as f32 * 5.0;
        let g = if v < 1.0 { sin2pi(0.25 * v) } else { 1.0 };
        [self.rings[0].read(d) * g, self.rings[1].read(d) * g]
    }
}

impl Fx<N> for TapeStop {
    const RAW: &'static [usize] = &[STOP];

    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let ring = || Ring::seconds(LONGEST + 2.1, sr);
        Self {
            sr,
            rings: [ring(), ring()],
            head: LIVE,
            old: LIVE,
            fade: 1.0,
            stopped: false,
            filter: Svf::default(),
        }
    }

    fn update(&mut self, _: &Ctl<N>) {
        let speed = self.head.speed() as f32;
        self.filter.set(80.0 + 16_000.0 * speed, BUTTERWORTH, self.sr);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for (x, y) in x.iter().zip(y) {
            c.tick();
            self.rings[0].push(x[0]);
            self.rings[1].push(x[1]);
            let stop = c.v[STOP] > 0.5;
            // A fade in progress finishes first, or its head would jump.
            if stop != self.stopped && self.fade >= 1.0 {
                self.stopped = stop;
                let speed = self.head.speed();
                let port = if stop { STOP_TIME } else { START_TIME };
                let mut next = Head::new(!stop, speed, c.target(port), c.target(CURVE), self.sr);
                if stop {
                    // Slowing down continues from where the head is now.
                    next.base = self.head.delay() - next.delay();
                } else {
                    self.old = self.head;
                    self.fade = 0.0;
                }
                self.head = next;
            }
            let speed = self.head.speed() as f32;
            let mut out = self.play(&self.head);
            self.head.advance();
            if self.fade < 1.0 {
                out = lerp(self.play(&self.old), out, self.fade);
                self.old.advance();
                self.fade = (self.fade + 1.0 / (FADE * self.sr)).min(1.0);
            }
            let dull = self.filter.low(out);
            let s2 = speed * speed;
            *y = if speed < 1.0 { lerp(dull, out, s2 * s2) } else { out };
        }
    }

    fn reset(&mut self) {
        self.rings.iter_mut().for_each(Ring::clear);
        self.head = LIVE;
        self.old = LIVE;
        self.fade = 1.0;
        self.stopped = false;
        self.filter.clear();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &[self.head.speed() as f32])
    }
}
