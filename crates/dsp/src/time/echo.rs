//! Stereo echo with a filtered, saturating, wobbling loop.

use super::parts::*;
use crate::kernel::{Config, MakeCtx};
use crate::math::{exp2, sin2pi, tanh};

effect! { Echo, "echo", "Echo", "time",
    "Stereo echo. Repeats lose lows and highs, saturate and wobble like tape. Turning the time bends the pitch; with `digital` on it crossfades instead. `cross` 0 keeps the sides apart, 1 is ping-pong. Feedback above 1 runs away into a bounded, singing drone.",
    "time left (s), time right (s), ducking gain 0..1, wet peak left, wet peak right";
    TIME_L = "time l", 0.375, 0.001, 4.0, "seconds until the left repeat";
    TIME_R = "time r", 0.375, 0.001, 4.0, "seconds until the right repeat";
    FEEDBACK = "feedback", 0.45, 0.0, 1.1, "how much of each repeat returns; above 1 it self-oscillates";
    CROSS = "cross", 1.0, 0.0, 1.0, "0: two separate echoes, 1: ping-pong";
    LOW_CUT = "low cut", 140.0, 20.0, 2000.0, "Hz, inside the loop";
    HIGH_CUT = "high cut", 5500.0, 200.0, 20_000.0, "Hz, inside the loop";
    DRIVE = "drive", 0.3, 0.0, 1.0, "saturation of the repeats";
    WOW = "wow", 0.15, 0.0, 1.0, "slow pitch drift";
    FLUTTER = "flutter", 0.1, 0.0, 1.0, "fast pitch shimmer";
    GLIDE = "glide", 0.15, 0.01, 2.0, "seconds the tape takes to settle on a new time";
    DIGITAL = "digital", 0.0, 0.0, 1.0, "above 0.5: time changes crossfade instead of bending the pitch";
    DUCK = "duck", 0.0, 0.0, 1.0, "turn the repeats down while the input plays";
    MIX = "mix", 0.3, 0.0, 1.0, "dry to wet";
}

/// Longest crossfade between two read heads, in seconds.
const FADE: f32 = 0.03;

/// One channel's playback position.
#[derive(Clone, Copy, Default)]
struct Head {
    /// Delay in samples. f64: 4 s at 192 kHz leaves f32 no fraction bits.
    at: f64,
    /// First stage of the two-pole glide.
    lag: f64,
    /// Where the running crossfade leads, and its progress (0 = none).
    next: f64,
    fade: f64,
}

impl Head {
    fn jump(&mut self, to: f64) {
        *self = Self { at: to, lag: to, next: to, fade: 0.0 };
    }
    /// Tape: chase the target, but never faster than the tape could move.
    #[inline(always)]
    fn glide(&mut self, target: f64, k: f64) {
        self.lag += (target - self.lag) * k;
        self.at += ((self.lag - self.at) * k).clamp(-1.0, 0.6);
    }
    /// Digital: stay put, then fade to the newest target.
    #[inline(always)]
    fn hop(&mut self, target: f64, step: f64) {
        if self.fade == 0.0 && (target - self.at).abs() > 0.5 {
            self.next = target;
            self.fade = step;
        }
    }
    #[inline(always)]
    fn read(&mut self, ring: &Ring, wobble: f64, step: f64) -> f32 {
        let a = ring.read((self.at + wobble).max(1.0));
        if self.fade == 0.0 {
            return a;
        }
        let b = ring.read((self.next + wobble).max(1.0));
        let t = self.fade as f32;
        let t = t * t * (3.0 - 2.0 * t);
        self.fade += step;
        if self.fade >= 1.0 {
            self.jump(self.next);
        }
        a + (b - a) * t
    }
}

struct Echo {
    sr: f32,
    rings: [Ring; 2],
    heads: [Head; 2],
    time: [f64; 2],
    wobble: [Wobble; 2],
    seed: u64,
    offset: Ramp<2>,
    cuts: Cuts,
    k: f64,
    digital: bool,
    fresh: bool,
    input: Follower,
    duck: f32,
    wet: Follower,
    wet_r: Follower,
}

impl Echo {
    fn wobbles(seed: u64, sr: f32) -> [Wobble; 2] {
        [Wobble::new(seed, sr), Wobble::new(seed ^ 0x55, sr)]
    }
}

impl Fx<N> for Echo {
    const MIX: Option<usize> = Some(MIX);
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let seed = c.seed ^ ((c.lane as u64) << 32);
        let ring = || Ring::seconds(4.0 + 2.0 * MAX_WOBBLE, sr);
        Self {
            sr,
            rings: [ring(), ring()],
            heads: [Head::default(); 2],
            time: [0.0; 2],
            wobble: Self::wobbles(seed, sr),
            seed,
            offset: Ramp::new(),
            cuts: Cuts::default(),
            k: 0.0,
            digital: false,
            fresh: true,
            input: Follower::new(0.004, 0.25, sr),
            duck: 1.0,
            wet: Follower::new(0.001, 0.2, sr),
            wet_r: Follower::new(0.001, 0.2, sr),
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        let sr = self.sr as f64;
        self.time = [c.target(TIME_L) as f64 * sr, c.target(TIME_R) as f64 * sr];
        if self.fresh {
            self.heads[0].jump(self.time[0]);
            self.heads[1].jump(self.time[1]);
            self.fresh = false;
        }
        self.digital = c.on(DIGITAL);
        // Two equal poles settle (to 90%) after about 3.9 time constants.
        self.k = 1.0 - (-3.9 / (c.target(GLIDE) as f64 * sr)).exp();
        self.cuts.set(c.v[LOW_CUT], c.v[HIGH_CUT], self.sr);
        // Both sides share most of the wobble, as on one machine.
        let a = self.wobble[0].next(c.v[WOW], c.v[FLUTTER], 0.7);
        let b = self.wobble[1].next(c.v[WOW], c.v[FLUTTER], 0.7);
        self.offset.aim(&[a * self.sr, (0.75 * a + 0.25 * b) * self.sr]);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        let step = 1.0 / (FADE * self.sr) as f64;
        for (x, y) in x.iter().zip(y) {
            c.tick();
            self.offset.tick();
            let mut wet = [0.0; 2];
            for i in 0..2 {
                let h = &mut self.heads[i];
                if self.digital {
                    h.hop(self.time[i], step);
                } else if h.fade == 0.0 {
                    h.glide(self.time[i], self.k);
                }
                wet[i] = h.read(&self.rings[i], self.offset.v[i] as f64, step);
            }
            let wet = self.cuts.tick(wet);
            // Unity gain for quiet repeats at any drive; the ceiling (1/g)
            // keeps self-oscillation in bounds.
            let g = 0.5 * exp2(3.0 * c.v[DRIVE]);
            let wet = wet.map(|v| tanh(v * g) / g);

            let cross = c.v[CROSS];
            let fb = c.v[FEEDBACK];
            let into_l = x[0] + (x[1] - x[0]) * 0.5 * cross;
            let into_r = x[1] * (1.0 - cross);
            self.rings[0].push(into_l + fb * (wet[0] + (wet[1] - wet[0]) * cross));
            self.rings[1].push(into_r + fb * (wet[1] + (wet[0] - wet[1]) * cross));

            let env = (self.input.tick(*x) * 4.0).min(1.0);
            self.duck = 1.0 - 0.9 * c.v[DUCK] * sin2pi(env * 0.25);
            let level = self.duck * (1.0 + 0.8 * c.v[DRIVE]);
            let wet = [wet[0] * level, wet[1] * level];
            self.wet.tick([wet[0]; 2]);
            self.wet_r.tick([wet[1]; 2]);
            *y = blend(*x, wet, c.v[MIX]);
        }
    }

    fn reset(&mut self) {
        self.rings.iter_mut().for_each(Ring::clear);
        self.wobble = Self::wobbles(self.seed, self.sr);
        self.offset = Ramp::new();
        self.cuts.clear();
        self.fresh = true;
        self.input.v = 0.0;
        self.wet.v = 0.0;
        self.wet_r.v = 0.0;
        self.duck = 1.0;
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let t = |i: usize| self.heads[i].at as f32 / self.sr;
        fill(out, &[t(0), t(1), self.duck, self.wet.v, self.wet_r.v])
    }
}
