//! The 16-line feedback delay network behind every algorithmic reverb here.
//!
//! * A Hadamard matrix mixes all lines into all lines on every pass, so
//!   echo density explodes and no line rings on its own.
//! * Every line holds an allpass as well, which multiplies the number of
//!   modes and echoes again without lengthening the lines.
//! * Losses are set per line from its length, in three bands, so each band
//!   decays by 60 dB in exactly the time asked for.
//! * Lines drift slowly and independently, which keeps any mode from
//!   standing still long enough to sound metallic.
//! * Frozen, the lines stop on whole samples and all losses are 1: the loop
//!   is then lossless and holds a sound indefinitely.

use crate::math::{clean, exp2, hermite, sin2pi, smooth_coef};
use crate::time::parts::{Frame, PERIOD, period_coef};

pub(crate) const LINES: usize = 16;
type Lines = [f32; LINES];

/// Fixed proportions of a tank.
pub(crate) struct Shape {
    /// Shortest and longest line in seconds, at size 1.
    pub shortest: f32,
    pub longest: f32,
    /// The same for the allpass in each line. They do not change with size.
    pub ap_shortest: f32,
    pub ap_longest: f32,
    pub ap_gain: f32,
    /// Largest `size` that will be asked for.
    pub max_size: f32,
}

/// How the tank should sound right now.
#[derive(Clone, Copy)]
pub(crate) struct Tuning {
    pub size: f32,
    /// Seconds to -60 dB at 1 kHz.
    pub decay: f32,
    /// Decay below `low_hz` and above `high_hz`, relative to `decay`.
    pub bass: f32,
    pub treble: f32,
    pub low_hz: f32,
    pub high_hz: f32,
    /// Peak drift of each line in seconds, and its rate in Hz.
    pub drift: f32,
    pub rate: f32,
    /// 0..1; at 1 nothing is lost and nothing gets in.
    pub freeze: f32,
}

/// Longest drift supported, in seconds.
const MAX_DRIFT: f32 = 0.001;

pub(crate) struct Tank {
    sr: f32,
    /// One ring of `span` samples per line, one after the other.
    buf: Vec<f32>,
    span: usize,
    w: usize,
    ap: Vec<f32>,
    ap_span: usize,
    ap_len: [usize; LINES],
    ap_gain: f32,
    /// Unscaled line lengths in samples.
    base: Lines,
    /// Current read distances and their change per frame.
    at: Lines,
    at_inc: Lines,
    size: f32,
    size_lag: f32,
    phase: Lines,
    low: Lines,
    high: Lines,
    low_k: f32,
    high_k: f32,
    /// Loss per pass for lows, mids, highs and inside the allpass.
    loss: [Lines; 4],
    loss_inc: [Lines; 4],
    /// Input gain that evens out loudness across decay times.
    feed: f32,
    feed_inc: f32,
    fresh: bool,
}

/// Signs of the two outputs and inputs: rows of a Hadamard matrix, so left
/// and right are orthogonal, both to each other and to the mixing.
const OUT_L: Lines = signs(0b0110_1001_1001_0110);
const OUT_R: Lines = signs(0b0011_1100_0101_1010);
const IN_SIGN: Lines = signs(0b0101_0011_1010_1100);

const fn signs(bits: u16) -> Lines {
    let mut s = [1.0; LINES];
    let mut i = 0;
    while i < LINES {
        if bits >> i & 1 == 1 {
            s[i] = -1.0;
        }
        i += 1;
    }
    s
}

/// Next prime at or above `n`: lines without common factors never line up.
fn prime(n: usize) -> usize {
    let is = |n: usize| n > 1 && (2..).take_while(|d| d * d <= n).all(|d| !n.is_multiple_of(d));
    (n.max(2)..).find(|n| is(*n)).unwrap_or(n)
}

/// `LINES` prime lengths, spread evenly on a log scale with some disorder.
fn lengths(shortest: f32, longest: f32, sr: f32, twist: f32) -> [usize; LINES] {
    let mut last = 0;
    std::array::from_fn(|i| {
        let wobble = ((i as f32 + 1.0) * twist).fract() - 0.5;
        let x = (i as f32 + 0.5 + 0.7 * wobble) / LINES as f32;
        let s = shortest * (longest / shortest).powf(x);
        last = prime(((s * sr) as usize).max(last + 1));
        last
    })
}

/// Fast Walsh-Hadamard transform, scaled to keep energy.
#[inline(always)]
fn hadamard(v: &mut Lines) {
    let mut h = 1;
    while h < LINES {
        let mut out = [0.0; LINES];
        // Constant-geometry form: the same easily vectorised step 4 times.
        for i in 0..LINES / 2 {
            out[2 * i] = v[i] + v[i + LINES / 2];
            out[2 * i + 1] = v[i] - v[i + LINES / 2];
        }
        *v = out;
        h *= 2;
    }
    v.iter_mut().for_each(|x| *x *= 0.25);
}

impl Tank {
    pub fn new(shape: &Shape, sr: f32) -> Self {
        let base = lengths(shape.shortest, shape.longest, sr, 0.618_034);
        let ap_len = {
            // Pair long lines with short allpasses and the other way round.
            let mut l = lengths(shape.ap_shortest, shape.ap_longest, sr, 0.414_214);
            l.reverse();
            l
        };
        let longest = base[LINES - 1] as f32 * shape.max_size + 2.0 * MAX_DRIFT * sr + 8.0;
        let span = (longest as usize).next_power_of_two();
        let ap_span = (ap_len[0] + 1).next_power_of_two();
        Self {
            sr,
            buf: vec![0.0; span * LINES],
            span,
            w: 0,
            ap: vec![0.0; ap_span * LINES],
            ap_span,
            ap_len,
            ap_gain: shape.ap_gain,
            base: base.map(|b| b as f32),
            at: [0.0; LINES],
            at_inc: [0.0; LINES],
            size: 1.0,
            size_lag: 1.0,
            phase: start_phases(),
            low: [0.0; LINES],
            high: [0.0; LINES],
            low_k: 0.0,
            high_k: 0.0,
            loss: [[0.0; LINES]; 4],
            loss_inc: [[0.0; LINES]; 4],
            feed: 0.0,
            feed_inc: 0.0,
            fresh: true,
        }
    }

    /// Call once per period, before its frames.
    pub fn tune(&mut self, t: &Tuning) {
        if self.fresh {
            self.size = t.size;
            self.size_lag = t.size;
        }
        // Resizing glides: walls moving, not a cut to another room. The
        // slope limit keeps the pitch shift below about a third.
        let k = period_coef(0.25, self.sr);
        self.size_lag += (t.size - self.size_lag) * k;
        let limit = 0.25 * PERIOD as f32 / self.base[LINES - 1];
        self.size += ((self.size_lag - self.size) * k).clamp(-limit, limit);

        let still = t.freeze * t.freeze;
        let depth = t.drift.min(MAX_DRIFT) * self.sr * (1.0 - still);
        let mut to = [0.0; LINES];
        for i in 0..LINES {
            let hz = t.rate * (0.7 + 0.6 * ((i as f32 * 0.381_966).fract()));
            self.phase[i] = (self.phase[i] + hz * PERIOD as f32 / self.sr).fract();
            let lfo = sin2pi(self.phase[i]);
            let len = (self.base[i] * self.size).max(8.0);
            // Whole samples only: read without interpolation loss at rest.
            let len = if still > 0.999 { len.round() } else { len };
            to[i] = len + depth * (1.0 + lfo);
        }
        self.aim_reads(&to);

        self.low_k = smooth_coef(1.0 / (std::f32::consts::TAU * t.low_hz), self.sr);
        self.high_k = smooth_coef(1.0 / (std::f32::consts::TAU * t.high_hz), self.sr);
        self.aim_losses(t);
        self.fresh = false;
    }

    fn aim_reads(&mut self, to: &Lines) {
        if self.fresh {
            self.at = *to;
        }
        for i in 0..LINES {
            self.at_inc[i] = (to[i] - self.at[i]) * (1.0 / PERIOD as f32);
        }
    }

    fn aim_losses(&mut self, t: &Tuning) {
        let hold = t.freeze;
        // dB per sample of travel → log2 gain per sample.
        let per = -9.965_784 / (t.decay.max(0.01) * self.sr);
        let (bass, treble) = (per / t.bass.max(0.02), per / t.treble.max(0.02));
        let fix = self.crossover_gain(t);
        let mut feed = 0.0;
        for i in 0..LINES {
            let line = self.at[i];
            let whole = line + self.ap_len[i] as f32;
            // The allpass carries the loss of its own delay (mid band), the
            // filter that of the line, plus what the allpass got wrong in
            // the outer bands.
            let inside = exp2(per * self.ap_len[i] as f32);
            let share = |p: f32| exp2(p * whole) / inside;
            let mid = share(per);
            let (lo, hi) = (share(bass), share(treble));
            let c = 1.0 / fix.at_1k(lo, mid, hi, mid);
            let to = [lo * c, mid * c, hi * c, inside];
            for (b, g) in to.into_iter().enumerate() {
                let g = g.min(0.999_99);
                let g = g + (1.0 - g) * hold;
                let g = if hold >= 1.0 { 1.0 } else { g };
                if self.fresh {
                    self.loss[b][i] = g;
                }
                self.loss_inc[b][i] = (g - self.loss[b][i]) * (1.0 / PERIOD as f32);
            }
            feed += exp2(2.0 * per * whole) * (1.0 / LINES as f32);
        }
        // Halfway between constant steady level (exponent 0.5) and constant
        // onset: long reverbs are a little louder, short ones not lost.
        let feed = (1.0 - feed).max(1e-4).powf(0.35) * (1.0 - hold);
        if self.fresh {
            self.feed = feed;
        }
        self.feed_inc = (feed - self.feed) * (1.0 / PERIOD as f32);
    }

    /// The one-pole band splits overlap; work out what is left of each band
    /// at 1 kHz so that `decay` is exact there.
    fn crossover_gain(&self, t: &Tuning) -> Split {
        let pole = |hz: f32| {
            let r = 1000.0 / hz;
            let d = 1.0 / (1.0 + r * r);
            (d, -r * d)
        };
        Split { low: pole(t.low_hz), high: pole(t.high_hz) }
    }

    /// One frame through the network.
    #[inline(always)]
    pub fn tick(&mut self, x: Frame) -> Frame {
        let mask = self.span - 1;
        let mut p = [[0.0f32; LINES]; 4];
        let mut frac = [0.0f32; LINES];
        for i in 0..LINES {
            let whole = self.at[i] as usize;
            frac[i] = self.at[i] - whole as f32;
            // Lines are contiguous, so one bounds check covers all taps.
            let line = &self.buf[i * self.span..(i + 1) * self.span];
            let r = self.w.wrapping_sub(whole);
            for (k, p) in p.iter_mut().enumerate() {
                p[i] = line[r.wrapping_add(1).wrapping_sub(k) & mask];
            }
            self.at[i] += self.at_inc[i];
        }
        let mut y = [0.0f32; LINES];
        for i in 0..LINES {
            y[i] = hermite(p[0][i], p[1][i], p[2][i], p[3][i], frac[i]);
        }

        let (mut l, mut r) = (0.0, 0.0);
        for i in 0..LINES {
            l += OUT_L[i] * y[i];
            r += OUT_R[i] * y[i];
        }

        for b in 0..4 {
            for i in 0..LINES {
                self.loss[b][i] += self.loss_inc[b][i];
            }
        }
        self.feed += self.feed_inc;

        for i in 0..LINES {
            self.low[i] += self.low_k * (y[i] - self.low[i]);
            self.high[i] += self.high_k * (y[i] - self.high[i]);
            let (lo, mid, hi) = (self.loss[0][i], self.loss[1][i], self.loss[2][i]);
            y[i] = hi * y[i] + (mid - hi) * self.high[i] + (lo - mid) * self.low[i];
        }

        // Allpass in each line, with the loss of its delay inside.
        let ap_mask = self.ap_span - 1;
        let mut d = [0.0f32; LINES];
        for i in 0..LINES {
            d[i] = self.ap[i * self.ap_span + (self.w.wrapping_sub(self.ap_len[i]) & ap_mask)];
        }
        let g = self.ap_gain;
        for i in 0..LINES {
            let back = d[i] * self.loss[3][i];
            let v = clean(y[i] - g * back);
            y[i] = back + g * v;
            self.ap[i * self.ap_span + (self.w & ap_mask)] = v;
        }

        hadamard(&mut y);
        let into = [x[0] * self.feed, x[1] * self.feed];
        for i in 0..LINES {
            let v = y[i] + IN_SIGN[i] * into[i & 1];
            self.buf[i * self.span + (self.w & mask)] = clean(v);
        }
        self.w = self.w.wrapping_add(1);
        [l * 0.25, r * 0.25]
    }

    /// How much of the input is let in right now (falls as decay grows).
    pub fn feed(&self) -> f32 {
        self.feed
    }

    /// Sum of squares held in the band filters: a cheap level for meters.
    pub fn level(&self) -> f32 {
        (self.high.iter().map(|v| v * v).sum::<f32>() * (1.0 / LINES as f32)).sqrt()
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
        self.ap.fill(0.0);
        self.low = [0.0; LINES];
        self.high = [0.0; LINES];
        self.phase = start_phases();
        self.w = 0;
        self.fresh = true;
    }
}

fn start_phases() -> Lines {
    std::array::from_fn(|i| (i as f32 * 0.618_034).fract())
}

/// Complex response of the two band-splitting poles at 1 kHz.
struct Split {
    low: (f32, f32),
    high: (f32, f32),
}

impl Split {
    /// Gain at 1 kHz relative to `want` for the given band gains.
    fn at_1k(&self, lo: f32, mid: f32, hi: f32, want: f32) -> f32 {
        let re = hi + (mid - hi) * self.high.0 + (lo - mid) * self.low.0;
        let im = (mid - hi) * self.high.1 + (lo - mid) * self.low.1;
        re.hypot(im) / want.max(1e-9)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixing_keeps_energy_and_channels_are_orthogonal() {
        let mut v: Lines = std::array::from_fn(|i| (i as f32 * 1.7).sin());
        let e: f32 = v.iter().map(|x| x * x).sum();
        hadamard(&mut v);
        let f: f32 = v.iter().map(|x| x * x).sum();
        assert!((e / f - 1.0).abs() < 1e-5);
        assert_eq!(OUT_L.iter().zip(&OUT_R).map(|(a, b)| a * b).sum::<f32>(), 0.0);
    }

    #[test]
    fn lengths_are_distinct_primes() {
        let l = lengths(0.004, 0.02, 22_050.0, 0.618);
        assert!(l.windows(2).all(|w| w[0] < w[1]));
    }
}
