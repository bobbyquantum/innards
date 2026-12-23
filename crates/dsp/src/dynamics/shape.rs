//! Level-independent shaping: transient designer, ducker, envelope follower.

use super::comp::{Meter, write_meters};
use crate::filter::parts::{audio, flush, lim, log2_fast, time_coef, to_db};
use crate::kernel::Kernel;
use crate::math::{db_to_gain, exp2};

/// Most the transient shaper changes the level, in dB.
const MAX_SHAPE: f32 = 15.0;
/// Below this amplitude the sustain stage lets go, so it cannot dig up noise.
const SHAPE_FLOOR: f32 = 0.0005;

/// Compares envelopes of different speed. Where the fast one leads the slow
/// one is the hit; where the slow-falling one stays above the fast-falling
/// one is the tail. Only ratios count, so level does not matter.
pub struct Transient {
    sr: f32,
    /// Peak envelope with a fall long enough to bridge low notes.
    ride: f32,
    quick: f32,
    slow: f32,
    short: f32,
    long: f32,
    db: f32,
    meters: [Meter; 2],
}

impl Transient {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            ride: 0.0,
            quick: 0.0,
            slow: 0.0,
            short: 0.0,
            long: 0.0,
            db: 0.0,
            meters: [Meter::new(sr); 2],
        }
    }
}

#[inline(always)]
fn ratio_db(a: f32, b: f32) -> f32 {
    6.020_6 * log2_fast((a + 1e-6) / (b + 1e-6))
}

impl Kernel for Transient {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        let sr = self.sr;
        let (fall, snap) = (time_coef(0.015, sr), time_coef(0.0005, sr));
        let (gone, stay) = (time_coef(0.03, sr), time_coef(0.5, sr));
        let mut peaks = [0.0f32; 2];
        for s in 0..n {
            let x = [audio(i[0][s]), audio(i[1][s])];
            let p = x[0].abs().max(x[1].abs());
            self.ride = p.max(self.ride - fall * self.ride);
            let e = self.ride;
            self.quick += snap * (e - self.quick);
            // Once the hit is over the slow envelope drops along with the
            // quick one and is ready for the next hit.
            let c = if e > self.slow { time_coef(i[4][s], sr) } else { fall };
            self.slow += c * (e - self.slow);
            self.short = e.max(self.short + gone * (e - self.short));
            self.long = e.max(self.long + stay * (e - self.long));
            let hit = lim(ratio_db(self.quick, self.slow), 0.0, 20.0);
            let alive = lim(self.short / SHAPE_FLOOR - 1.0, 0.0, 1.0);
            let tail = lim(ratio_db(self.long, self.short), 0.0, 30.0) * alive;
            let want = lim(i[2][s], -1.0, 1.0) * hit + lim(i[3][s], -1.0, 1.0) * tail;
            self.db += snap * (lim(want, -MAX_SHAPE, MAX_SHAPE) - self.db);
            let g = db_to_gain(self.db + lim(i[5][s], -60.0, 24.0));
            o[0][s] = x[0] * g;
            o[1][s] = x[1] * g;
            peaks[0] = peaks[0].max(p);
            peaks[1] = peaks[1].max(o[0][s].abs()).max(o[1][s].abs());
        }
        for v in [&mut self.ride, &mut self.quick, &mut self.slow, &mut self.short, &mut self.long, &mut self.db] {
            flush(v);
        }
        for (m, p) in self.meters.iter_mut().zip(peaks) {
            m.block(p, n);
        }
    }
    fn reset(&mut self) {
        *self = Self::new(self.sr);
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        write_meters(out, [-self.db, self.meters[0].db(), self.meters[1].db()])
    }
}

// ---------------------------------------------------------------------------

pub struct Duck {
    sr: f32,
    last_beat: f32,
    /// Seconds since the song position last moved.
    still: f32,
    /// Fades the beat-driven envelope out while the song stands still.
    running: f32,
    /// Position in the triggered envelope, 1 = finished.
    shot: f32,
    armed: bool,
    gain: f32,
    phase: f32,
}

impl Duck {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            last_beat: 0.0,
            still: 1.0,
            running: 0.0,
            shot: 1.0,
            armed: true,
            gain: 1.0,
            phase: 0.0,
        }
    }
}

/// Recovery from 0 to 1 over `t` in 0..1: flat at both ends, bent early or
/// late by `curve`.
#[inline(always)]
fn swell(t: f32, curve: f32) -> f32 {
    let t = lim(t, 0.0, 1.0);
    let p = exp2(2.0 * curve);
    let u = exp2(log2_fast(t.max(1e-4)) * p);
    u * u * (3.0 - 2.0 * u)
}

impl Kernel for Duck {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let tick = 1.0 / self.sr;
        // Rounds off the drop at each beat: quick enough to feel instant,
        // slow enough not to click.
        let smooth = time_coef(0.002, self.sr);
        for s in 0..o[0].len() {
            let beat = lim(i[2][s], -1e6, 1e6);
            self.still = if beat != self.last_beat { 0.0 } else { self.still + tick };
            self.last_beat = beat;
            let playing = if self.still < 0.05 { 1.0 } else { 0.0 };
            self.running += time_coef(0.02, self.sr) * (playing - self.running);
            let curve = lim(i[7][s], -1.0, 1.0);

            let at = (beat - lim(i[4][s], -16.0, 16.0)) / lim(i[3][s], 1.0 / 32.0, 64.0);
            self.phase = at - at.floor();
            let synced = swell(self.phase / lim(i[6][s], 0.01, 1.0), curve);
            let synced = 1.0 + self.running * (synced - 1.0);

            let high = i[8][s] > 0.5;
            if high && self.armed {
                self.shot = 0.0;
            }
            self.armed = !high;
            let shot = if self.shot < 1.0 { swell(self.shot, curve) } else { 1.0 };
            self.shot = (self.shot + tick / lim(i[9][s], 0.001, 60.0)).min(1.0);

            let want = 1.0 - lim(i[5][s], 0.0, 1.0) * (1.0 - synced.min(shot));
            self.gain += smooth * (want - self.gain);
            o[0][s] = audio(i[0][s]) * self.gain;
            o[1][s] = audio(i[1][s]) * self.gain;
            o[2][s] = self.gain;
        }
        flush(&mut self.running);
    }
    fn reset(&mut self) {
        *self = Self::new(self.sr);
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        write_meters(out, [self.gain, self.phase])
    }
}

// ---------------------------------------------------------------------------

pub struct Follow {
    sr: f32,
    power: f32,
    held: f32,
    env: f32,
}

impl Follow {
    pub fn new(sr: f32) -> Self {
        Self { sr, power: 0.0, held: 0.0, env: 0.0 }
    }
}

impl Kernel for Follow {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let avg = time_coef(0.01, self.sr);
        for s in 0..o[0].len() {
            let x = audio(i[0][s]).abs();
            self.power += avg * (x * x - self.power);
            let x = x + ((2.0 * self.power).sqrt() - x) * lim(i[3][s], 0.0, 1.0);
            self.held = x.max(self.held + time_coef(i[2][s], self.sr) * (x - self.held));
            self.env += time_coef(i[1][s], self.sr) * (self.held - self.env);
            o[0][s] = self.env;
            o[1][s] = to_db(self.env).max(-120.0);
        }
        flush(&mut self.power);
        flush(&mut self.held);
        flush(&mut self.env);
    }
    fn reset(&mut self) {
        *self = Self::new(self.sr);
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        write_meters(out, [to_db(self.env).max(-120.0)])
    }
}
