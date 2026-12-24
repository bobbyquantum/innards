//! Small shared pieces: input sanitising, edges, declicking.

/// Clamp that also turns NaN into `lo`, so nothing downstream has to care.
#[inline(always)]
pub(crate) fn fin(x: f32, lo: f32, hi: f32) -> f32 {
    x.max(lo).min(hi)
}

/// Clamp to ±`lim`, NaN becomes 0.
#[inline(always)]
pub(crate) fn bi(x: f32, lim: f32) -> f32 {
    if x.is_nan() { 0.0 } else { x.clamp(-lim, lim) }
}

/// `math::sin2pi` with its polynomial evaluated in parallel halves: the same
/// values to a rounding error, but twice as fast where each sine waits for
/// the previous one, as in FM feedback.
#[inline(always)]
pub(crate) fn sine(x: f32) -> f32 {
    let x = x - (x + 0.5).floor();
    let a = x.abs();
    let folded = if a > 0.25 { 0.5 - a } else { a };
    let y = if x < 0.0 { -folded } else { folded };
    let z = y * y;
    let z2 = z * z;
    let lo = 6.283_185_3 - 41.341_702 * z;
    let mid = 81.605_23 - 76.704_4 * z;
    let hi = 42.011_79 - 14.406_17 * z;
    y * (lo + z2 * (mid + z2 * hi))
}

/// Gain for white noise that gives it the same power per Hz at every sample
/// rate: what its filters let through is then as loud as at 48 kHz.
pub(crate) fn hiss_gain(sr: f32) -> f32 {
    (sr / 48_000.0).sqrt()
}

/// White noise through a simple lowpass, alike at every sample rate.
#[derive(Clone, Copy)]
pub(crate) struct Dull {
    pub k: f32,
    pub gain: f32,
}

impl Dull {
    /// `k` is the share of the way to go in each frame at 48 kHz.
    pub fn new(k: f32, sr: f32) -> Self {
        Self { k: 1.0 - (1.0 - k).powf(48_000.0 / sr), gain: hiss_gain(sr) }
    }
    #[inline(always)]
    pub fn next(self, y: f32, white: f32) -> f32 {
        y + (white * self.gain - y) * self.k
    }
}

/// Rising edges through 0.5.
#[derive(Clone, Copy, Default)]
pub(crate) struct Edge(bool);

impl Edge {
    #[inline(always)]
    pub fn rise(&mut self, x: f32) -> bool {
        let hi = x > 0.5;
        let r = hi && !self.0;
        self.0 = hi;
        r
    }
}

/// Hides a jump in a signal by adding the difference back and letting it
/// decay over a couple of milliseconds.
#[derive(Clone, Copy, Default)]
pub(crate) struct Declick {
    v: f32,
    k: f32,
}

impl Declick {
    pub fn new(seconds: f32, sr: f32) -> Self {
        Self {
            v: 0.0,
            k: (-1.0 / (seconds * sr)).exp(),
        }
    }
    /// The signal, without this correction, is about to go from `old` to
    /// `new`.
    #[inline(always)]
    pub fn jump(&mut self, old: f32, new: f32) {
        self.v += old - new;
    }
    pub fn is_over(&self) -> bool {
        self.v == 0.0
    }
    #[inline(always)]
    pub fn next(&mut self) -> f32 {
        let v = self.v;
        self.v *= self.k;
        if self.v.abs() < 1e-9 {
            self.v = 0.0;
        }
        v
    }
    pub fn clear(&mut self) {
        self.v = 0.0;
    }
}

/// Removes dc with a gentle highpass at 5 Hz.
#[derive(Clone, Copy)]
pub(crate) struct DcBlock {
    pub x: f32,
    pub y: f32,
    pub k: f32,
}

impl DcBlock {
    pub fn new(sr: f32) -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            k: 1.0 - std::f32::consts::TAU * 5.0 / sr,
        }
    }
    #[inline(always)]
    pub fn next(&mut self, x: f32) -> f32 {
        let y = x - self.x + self.k * self.y;
        self.x = x;
        self.y = if y.abs() > 1e-15 { y } else { 0.0 };
        self.y
    }
    pub fn clear(&mut self) {
        self.x = 0.0;
        self.y = 0.0;
    }
}

/// Seed that differs per node and per lane.
pub(crate) fn lane_seed(c: &crate::MakeCtx) -> u64 {
    c.seed ^ (c.lane as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

/// Repeatable random number in −1..1 for an integer position.
#[inline(always)]
pub(crate) fn hash(seed: u64, n: i64) -> f32 {
    let mut x = seed ^ (n as u64).wrapping_mul(0xd6e8_feb8_6659_fd93);
    x = (x ^ (x >> 32)).wrapping_mul(0xd6e8_feb8_6659_fd93);
    x = (x ^ (x >> 32)).wrapping_mul(0xd6e8_feb8_6659_fd93);
    ((x >> 40) as f32) * (2.0 / 16_777_216.0) - 1.0
}
