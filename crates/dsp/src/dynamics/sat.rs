//! Waveshapers: the saturator and the clipper.
//!
//! Both run at 2x with first-order antiderivative antialiasing on top: the
//! output is the average of the curve along the straight line between two
//! input samples, (F(x₁) − F(x₀)) / (x₁ − x₀), which suppresses the infinite
//! harmonics of hard edges far better than the same cost in oversampling.
//! Antiderivatives are evaluated in double precision, as they are
//! subtracted from each other.

use super::comp::{Meter, write_meters};
use super::limiter::Guard;
use crate::filter::basic::TiltCore;
use crate::filter::parts::{Brighten, OS_LATENCY, Os2, audio, lim, prewarp, time_coef, to_db};
use crate::kernel::Kernel;
use crate::math::db_to_gain;

/// Largest value a curve is evaluated at.
const RAIL: f64 = 1e4;

/// A curve and its antiderivative.
trait Curve {
    fn f(&self, x: f64) -> f64;
    fn area(&self, x: f64) -> f64;

    /// Average of the curve between two points.
    #[inline(always)]
    fn mean(&self, x0: f64, x1: f64) -> f64 {
        let d = x1 - x0;
        if d.abs() < 1e-4 {
            self.f(0.5 * (x0 + x1))
        } else {
            (self.area(x1) - self.area(x0)) / d
        }
    }
}

// ---------------------------------------------------------------------------

/// The saturator's morphing curve: a blend of two neighbours.
#[derive(Clone, Copy)]
struct Blend {
    first: usize,
    t: f64,
}

impl Blend {
    #[inline(always)]
    fn new(pos: f32) -> Self {
        let p = lim(pos, 0.0, 4.0);
        let first = (p as usize).min(3);
        Self { first, t: (p - first as f32) as f64 }
    }
    #[inline(always)]
    fn blend(&self, c: impl Fn(usize) -> f64) -> f64 {
        let a = c(self.first);
        if self.t == 0.0 { a } else { a + (c(self.first + 1) - a) * self.t }
    }
}

/// How far the tube curve swings on its short side.
const TUBE: f64 = 0.45;

#[inline(always)]
fn shape(kind: usize, x: f64) -> f64 {
    let root = |x: f64| (1.0 + x * x).sqrt();
    match kind {
        0 => x / root(x),
        1 if x >= 0.0 => x / root(x),
        1 => x / root(x / TUBE),
        2 => x.clamp(-1.0, 1.0),
        3 => (x * std::f64::consts::FRAC_PI_2).sin(),
        // Folds the negative half up: the octave above, plus grit.
        _ => 1.6 * x * x / (1.0 + x * x) - 0.6 * x / root(x),
    }
}

/// Antiderivatives of [`shape`], all zero at zero.
#[inline(always)]
fn shape_area(kind: usize, x: f64) -> f64 {
    let root = |x: f64| (1.0 + x * x).sqrt();
    match kind {
        0 => root(x) - 1.0,
        1 if x >= 0.0 => root(x) - 1.0,
        1 => TUBE * TUBE * (root(x / TUBE) - 1.0),
        2 => {
            let a = x.abs();
            if a <= 1.0 { 0.5 * x * x } else { a - 0.5 }
        }
        3 => (1.0 - (x * std::f64::consts::FRAC_PI_2).cos()) * std::f64::consts::FRAC_2_PI,
        _ => 1.6 * (x - x.atan()) - 0.6 * (root(x) - 1.0),
    }
}

impl Curve for Blend {
    #[inline(always)]
    fn f(&self, x: f64) -> f64 {
        self.blend(|k| shape(k, x))
    }
    #[inline(always)]
    fn area(&self, x: f64) -> f64 {
        self.blend(|k| shape_area(k, x))
    }
}

/// Amplitude at which the automatic gain keeps the level constant.
const TYPICAL: f32 = 0.35;

pub struct Sat {
    sr: f32,
    os: Os2<2, 2>,
    x1: [f64; 2],
    bright: [Brighten; 2],
    dc: [f64; 2],
    dc_coef: f64,
    tone: TiltCore<2>,
    push: Meter,
    meters: [Meter; 2],
}

impl Sat {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            os: Os2::new(),
            x1: [0.0; 2],
            bright: Default::default(),
            dc: [0.0; 2],
            dc_coef: time_coef(0.03, sr) as f64,
            tone: TiltCore::new(),
            push: Meter::new(sr),
            meters: [Meter::new(sr); 2],
        }
    }
}

impl Kernel for Sat {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        let g = prewarp(&[1500.0], 1.0 / self.sr, 10.0)[0];
        let mut peaks = [0.0f32; 3];
        for s in 0..n {
            let x = [audio(i[0][s]), audio(i[1][s])];
            let drive = db_to_gain(lim(i[2][s], 0.0, 60.0));
            let curve = Blend::new(i[3][s]);
            let bias = 0.7 * lim(i[4][s], -1.0, 1.0) as f64;
            let rest = curve.f(bias);
            let u = TYPICAL * drive;
            let auto = lim(i[7][s], 0.0, 1.0);
            // Full compensation for a typical level, none at auto 0.
            let level = 1.0 + auto * ((1.0 + u * u).sqrt() / drive - 1.0);
            let mix = lim(i[6][s], 0.0, 1.0);
            let wet_gain = (level * mix) as f64;

            let up = self.os.up(x);
            let hi = up.map(|v| {
                std::array::from_fn(|l| {
                    let now = v[l] as f64;
                    let at = |x: f64| (x * drive as f64 + bias).clamp(-RAIL, RAIL);
                    let wet = curve.mean(at(self.x1[l]), at(now)) - rest;
                    // The clean part takes the same path, so the mix stays
                    // in phase at every frequency.
                    let dry = 0.5 * (now + self.x1[l]) * (1.0 - mix) as f64;
                    self.x1[l] = now;
                    self.bright[l].run((wet * wet_gain + dry) as f32)
                })
            });
            let mut y = self.os.down(hi);
            for l in 0..2 {
                // Bias and lopsided curves leave an offset behind.
                self.dc[l] += self.dc_coef * (y[l] as f64 - self.dc[l]);
                y[l] -= self.dc[l] as f32;
            }
            let tilt = db_to_gain(9.0 * lim(i[5][s], -1.0, 1.0));
            let y = self.tone.run(y, tilt, g);
            let out = db_to_gain(lim(i[8][s], -60.0, 24.0));
            o[0][s] = y[0] * out;
            o[1][s] = y[1] * out;
            let p = x[0].abs().max(x[1].abs());
            peaks[0] = peaks[0].max(p * drive);
            peaks[1] = peaks[1].max(p);
            peaks[2] = peaks[2].max(o[0][s].abs()).max(o[1][s].abs());
        }
        self.os.flush();
        self.bright.iter_mut().for_each(Brighten::flush);
        self.tone.flush();
        for l in 0..2 {
            if self.dc[l].abs() < 1e-18 {
                self.dc[l] = 0.0;
            }
        }
        self.push.block(peaks[0], n);
        self.meters[0].block(peaks[1], n);
        self.meters[1].block(peaks[2], n);
    }
    fn reset(&mut self) {
        *self = Self::new(self.sr);
    }
    fn latency(&self) -> usize {
        OS_LATENCY
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        write_meters(out, [self.push.db(), self.meters[0].db(), self.meters[1].db()])
    }
}

// ---------------------------------------------------------------------------

/// Clip at ±1 with a parabolic knee from `a` to `b` = 2 − a: the slope runs
/// linearly from one to zero.
#[derive(Clone, Copy)]
struct Knee {
    a: f64,
    b: f64,
    /// 1 / (2·(b − a))
    w: f64,
}

impl Knee {
    #[inline(always)]
    fn new(soft: f32) -> Self {
        let k = lim(soft, 0.02, 1.0) as f64;
        Self { a: 1.0 - k, b: 1.0 + k, w: 0.25 / k }
    }
}

impl Curve for Knee {
    #[inline(always)]
    fn f(&self, x: f64) -> f64 {
        let v = x.abs();
        let (p, q) = ((v - self.a).max(0.0), (v - self.b).max(0.0));
        (v - (p * p - q * q) * self.w).copysign(x)
    }
    #[inline(always)]
    fn area(&self, x: f64) -> f64 {
        let v = x.abs();
        let (p, q) = ((v - self.a).max(0.0), (v - self.b).max(0.0));
        0.5 * v * v - (p * p * p - q * q * q) * self.w * (1.0 / 3.0)
    }
}

pub struct Clipper {
    sr: f32,
    os: Os2<2, 2>,
    x1: [f64; 2],
    bright: [Brighten; 2],
    pre: TiltCore<2>,
    post: TiltCore<2>,
    guard: Guard,
    /// Last gain through the clipper, for the meter.
    shaved: f32,
    meters: [Meter; 2],
}

impl Clipper {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            os: Os2::new(),
            x1: [0.0; 2],
            bright: Default::default(),
            pre: TiltCore::new(),
            post: TiltCore::new(),
            guard: Guard::new(sr),
            shaved: 0.0,
            meters: [Meter::new(sr); 2],
        }
    }
}

impl Kernel for Clipper {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        let g = prewarp(&[900.0], 1.0 / self.sr, 10.0)[0];
        let mut peaks = [0.0f32; 3];
        for s in 0..n {
            let x = [audio(i[0][s]), audio(i[1][s])];
            let ceiling = db_to_gain(lim(i[3][s], -60.0, 0.0));
            let drive = db_to_gain(lim(i[2][s], 0.0, 60.0));
            let knee = Knee::new(i[4][s]);
            let tilt = db_to_gain(6.0 * lim(i[5][s], -1.0, 1.0));
            let mix = lim(i[6][s], 0.0, 1.0) as f64;
            let push = (drive / ceiling) as f64;
            // Tilting before and back after the curve decides what gets hit.
            let up = self.os.up(self.pre.run(x, tilt, g));
            let hi = up.map(|v| {
                std::array::from_fn(|l| {
                    let now = v[l] as f64;
                    let at = |x: f64| (x * push).clamp(-RAIL, RAIL);
                    let wet = knee.mean(at(self.x1[l]), at(now));
                    let dry = 0.5 * (now + self.x1[l]) / ceiling as f64;
                    peaks[2] = peaks[2].max(at(now).abs() as f32);
                    self.x1[l] = now;
                    self.bright[l].run((dry + mix * (wet - dry)) as f32)
                })
            });
            let y = self.post.run(self.os.down(hi), 1.0 / tilt, g);
            let y = self.guard.run(y);
            for l in 0..2 {
                o[l][s] = y[l] * ceiling;
                peaks[0] = peaks[0].max(x[l].abs());
                peaks[1] = peaks[1].max(o[l][s].abs());
            }
        }
        self.shaved = to_db(peaks[2].max(1.0));
        self.os.flush();
        self.bright.iter_mut().for_each(Brighten::flush);
        self.pre.flush();
        self.post.flush();
        self.meters[0].block(peaks[0], n);
        self.meters[1].block(peaks[1], n);
    }
    fn reset(&mut self) {
        self.os.reset();
        self.x1 = [0.0; 2];
        self.bright = Default::default();
        self.pre = TiltCore::new();
        self.post = TiltCore::new();
        self.guard.reset();
        self.shaved = 0.0;
        self.meters.iter_mut().for_each(Meter::reset);
    }
    fn latency(&self) -> usize {
        OS_LATENCY + self.guard.latency()
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        write_meters(out, [self.shaved, self.meters[0].db(), self.meters[1].db()])
    }
}
