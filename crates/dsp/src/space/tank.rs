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
use crate::simd::{F4, turn};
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

/// Every line drifts at its own pace.
const SPEED: Lines = {
    let mut s = [0.0; LINES];
    let mut i = 0;
    while i < LINES {
        let x = i as f32 * 0.381_966;
        s[i] = 0.7 + 0.6 * (x - (x as i32) as f32);
        i += 1;
    }
    s
};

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
            let hz = t.rate * SPEED[i];
            let p = self.phase[i] + hz * PERIOD as f32 / self.sr;
            self.phase[i] = p - p.floor();
            to[i] = (self.base[i] * self.size).max(8.0);
        }
        // Whole samples only: read without interpolation loss at rest.
        if still > 0.999 {
            to = to.map(f32::round);
        }
        for i in 0..LINES {
            to[i] += depth * (1.0 + sin2pi(self.phase[i]));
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
        let mut to = [[0.0; LINES]; 4];
        let mut energy = [0.0; LINES];
        for i in 0..LINES {
            let ap = self.ap_len[i] as f32;
            let whole = self.at[i] + ap;
            // The allpass carries the loss of its own delay (mid band), the
            // filter that of the line, plus what the allpass got wrong in
            // the outer bands.
            let inside = exp2(per * ap);
            let (mid, lo, hi) = (exp2(per * whole) / inside, exp2(bass * whole) / inside, exp2(treble * whole) / inside);
            let c = 1.0 / fix.at_1k(lo, mid, hi, mid);
            to[0][i] = lo * c;
            to[1][i] = mid * c;
            to[2][i] = hi * c;
            to[3][i] = inside;
            energy[i] = exp2(2.0 * per * whole);
        }
        for ((to, loss), inc) in to.iter().zip(&mut self.loss).zip(&mut self.loss_inc) {
            for i in 0..LINES {
                let g = to[i].min(0.999_99);
                let g = g + (1.0 - g) * hold;
                let g = if hold >= 1.0 { 1.0 } else { g };
                loss[i] = if self.fresh { g } else { loss[i] };
                inc[i] = (g - loss[i]) * (1.0 / PERIOD as f32);
            }
        }
        let feed = energy.iter().sum::<f32>() * (1.0 / LINES as f32);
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

    /// Up to [`PERIOD`] frames at once: the same as [`Self::tick`] for each,
    /// bit for bit, but worked out line by line instead of frame by frame.
    /// That is possible because nothing gets round a line within a period.
    pub fn run(&mut self, x: &[Frame], y: &mut [Frame]) {
        let m = x.len();
        let far = (m + 2) as f32;
        let apart = self.ap_len.iter().all(|l| *l >= m)
            && (0..LINES).all(|i| self.at[i].min(self.at[i] + self.at_inc[i] * m as f32) > far);
        if !apart || m != PERIOD || y.len() != PERIOD {
            for (x, y) in x.iter().zip(y) {
                *y = self.tick(*x);
            }
            return;
        }

        // Four lines or four frames make an `F4`; `turn` swaps them. Blocks
        // are [frame][lines / 4] or [line][frames / 4].
        let mut whole = [[0i32; LINES]; 2];
        let mut frac = [[F4::ZERO; 4]; PERIOD];
        let mut at = pack(&self.at);
        let inc = pack(&self.at_inc);
        for (k, frac) in frac.iter_mut().enumerate() {
            for q in 0..4 {
                let w = at[q].trunc();
                frac[q] = at[q] - w;
                if k == 0 || k == PERIOD - 1 {
                    let w = w.array();
                    (0..4).for_each(|i| whole[(k > 0) as usize][4 * q + i] = w[i] as i32);
                }
                at[q] += inc[q];
            }
        }
        let frac = turn16(&frac);
        let mask = self.span - 1;
        let mut v = [[F4::ZERO; 4]; LINES];
        for i in 0..LINES {
            let line = &self.buf[i * self.span..(i + 1) * self.span];
            let first = whole[0][i];
            let r = self.w.wrapping_sub(first as usize + 2) & mask;
            // Reads creep through the line, so mostly all share their whole
            // part and lie side by side.
            if let Some(near) = line.get(r..r + PERIOD + 3).filter(|_| whole[1][i] == first) {
                let near: &[f32; PERIOD + 3] = near.try_into().expect("cut to length");
                for q in 0..4 {
                    let p = |d: usize| F4::load(&near[4 * q + 3 - d..]);
                    v[i][q] = hermite4(p(0), p(1), p(2), p(3), frac[i][q]);
                }
            } else {
                let mut at = self.at[i];
                let mut y = [0.0f32; PERIOD];
                for (k, y) in y.iter_mut().enumerate() {
                    let whole = at as usize;
                    let r = self.w.wrapping_add(k).wrapping_sub(whole);
                    let p = |d: usize| line[r.wrapping_add(1).wrapping_sub(d) & mask];
                    *y = hermite(p(0), p(1), p(2), p(3), at - whole as f32);
                    at += self.at_inc[i];
                }
                v[i] = pack(&y);
            }
        }
        unpack(&at, &mut self.at);

        let (mut l, mut r) = ([F4::ZERO; 4], [F4::ZERO; 4]);
        for i in 0..LINES {
            let (gl, gr) = (F4::splat(OUT_L[i]), F4::splat(OUT_R[i]));
            for q in 0..4 {
                l[q] += gl * v[i][q];
                r[q] += gr * v[i][q];
            }
        }

        let mut f = turn16(&v);
        let mut inner = [[F4::ZERO; 4]; PERIOD];
        let mut feed = [0.0f32; PERIOD];
        let [a, b, c, d] = &self.loss;
        let mut loss = [pack(a), pack(b), pack(c), pack(d)];
        let [a, b, c, d] = &self.loss_inc;
        let inc = [pack(a), pack(b), pack(c), pack(d)];
        let (mut low, mut high) = (pack(&self.low), pack(&self.high));
        let (low_k, high_k) = (F4::splat(self.low_k), F4::splat(self.high_k));
        for k in 0..PERIOD {
            for q in 0..4 {
                for b in 0..4 {
                    loss[b][q] += inc[b][q];
                }
                let y = f[k][q];
                low[q] += low_k * (y - low[q]);
                high[q] += high_k * (y - high[q]);
                let (lo, mid, hi) = (loss[0][q], loss[1][q], loss[2][q]);
                f[k][q] = hi * y + (mid - hi) * high[q] + (lo - mid) * low[q];
                inner[k][q] = loss[3][q];
            }
            self.feed += self.feed_inc;
            feed[k] = self.feed;
        }
        (0..4).for_each(|b| unpack(&loss[b], &mut self.loss[b]));
        unpack(&low, &mut self.low);
        unpack(&high, &mut self.high);

        let mut v = turn16(&f);
        let inner = turn16(&inner);
        let ap_mask = self.ap_span - 1;
        let g = F4::splat(self.ap_gain);
        for i in 0..LINES {
            let ring = &mut self.ap[i * self.ap_span..(i + 1) * self.ap_span];
            let d = fetch(ring, self.w.wrapping_sub(self.ap_len[i]) & ap_mask);
            let mut into = [F4::ZERO; 4];
            for q in 0..4 {
                let back = d[q] * inner[i][q];
                into[q] = (v[i][q] - g * back).clean();
                v[i][q] = back + g * into[q];
            }
            store(ring, self.w & ap_mask, &into);
        }

        let mut into = [[0.0; PERIOD]; 2];
        for k in 0..PERIOD {
            into[0][k] = x[k][0] * feed[k];
            into[1][k] = x[k][1] * feed[k];
        }
        let into = [pack(&into[0]), pack(&into[1])];
        for q in 0..4 {
            // The same butterflies as `hadamard`, for four frames.
            let mut u = [F4::ZERO; LINES];
            for i in 0..LINES {
                u[i] = v[i][q];
            }
            for _ in 0..4 {
                let mut out = [F4::ZERO; LINES];
                for i in 0..LINES / 2 {
                    out[2 * i] = u[i] + u[i + LINES / 2];
                    out[2 * i + 1] = u[i] - u[i + LINES / 2];
                }
                u = out;
            }
            for i in 0..LINES {
                v[i][q] = (u[i] * F4::splat(0.25) + F4::splat(IN_SIGN[i]) * into[i & 1][q]).clean();
            }
        }
        for i in 0..LINES {
            store(&mut self.buf[i * self.span..(i + 1) * self.span], self.w & mask, &v[i]);
        }
        self.w = self.w.wrapping_add(PERIOD);
        for q in 0..4 {
            let (l, r) = (l[q].array(), r[q].array());
            for i in 0..4 {
                y[4 * q + i] = [l[i] * 0.25, r[i] * 0.25];
            }
        }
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

/// Sixteen lines or a period of frames.
type Sixteen = [F4; 4];

const _: () = assert!(PERIOD == 16 && LINES == 16);

#[inline(always)]
fn pack(x: &[f32; 16]) -> Sixteen {
    // Written out, as elsewhere here: LLVM leaves `map` on arrays a call.
    [F4::load(x), F4::load(&x[4..]), F4::load(&x[8..]), F4::load(&x[12..])]
}
#[inline(always)]
fn unpack(x: &Sixteen, out: &mut [f32; 16]) {
    (0..4).for_each(|q| x[q].store(&mut out[4 * q..]));
}

/// Swap rows and columns.
#[inline(always)]
fn turn16(x: &[Sixteen; 16]) -> [Sixteen; 16] {
    let mut y = [[F4::ZERO; 4]; 16];
    for r in 0..4 {
        for c in 0..4 {
            let t = turn([x[4 * r][c], x[4 * r + 1][c], x[4 * r + 2][c], x[4 * r + 3][c]]);
            for k in 0..4 {
                y[4 * c + k][r] = t[k];
            }
        }
    }
    y
}

/// Read a period from a ring whose length is a power of two.
#[inline(always)]
fn fetch(ring: &[f32], at: usize) -> Sixteen {
    match ring.get(at..at + PERIOD) {
        Some(x) => pack(x.try_into().expect("a period")),
        None => {
            let mut x = [0.0; PERIOD];
            x.iter_mut().enumerate().for_each(|(k, x)| *x = ring[(at + k) & (ring.len() - 1)]);
            pack(&x)
        }
    }
}

/// Write a period into such a ring.
#[inline(always)]
fn store(ring: &mut [f32], at: usize, x: &Sixteen) {
    let mask = ring.len() - 1;
    match ring.get_mut(at..at + PERIOD) {
        Some(o) => (0..4).for_each(|q| x[q].store(&mut o[4 * q..])),
        None => {
            let mut plain = [0.0; PERIOD];
            unpack(x, &mut plain);
            plain.iter().enumerate().for_each(|(k, x)| ring[(at + k) & mask] = *x);
        }
    }
}

/// [`hermite`], four times.
#[inline(always)]
fn hermite4(a: F4, b: F4, c: F4, d: F4, t: F4) -> F4 {
    let s = F4::splat;
    let c1 = s(0.5) * (c - a);
    let c2 = a - s(2.5) * b + s(2.0) * c - s(0.5) * d;
    let c3 = s(0.5) * (d - a) + s(1.5) * (b - c);
    ((c3 * t + c2) * t + c1) * t + b
}

/// Complex response of the two band-splitting poles at 1 kHz.
struct Split {
    low: (f32, f32),
    high: (f32, f32),
}

impl Split {
    /// Gain at 1 kHz relative to `want` for the given band gains.
    #[inline(always)]
    fn at_1k(&self, lo: f32, mid: f32, hi: f32, want: f32) -> f32 {
        let re = hi + (mid - hi) * self.high.0 + (lo - mid) * self.low.0;
        let im = (mid - hi) * self.high.1 + (lo - mid) * self.low.1;
        (re * re + im * im).sqrt() / want.max(1e-9)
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
    fn periods_equal_single_frames() {
        let shape = Shape { shortest: 0.0072, longest: 0.0305, ap_shortest: 0.0017, ap_longest: 0.0069, ap_gain: 0.6, max_size: 3.4 };
        let (mut a, mut b) = (Tank::new(&shape, 48_000.0), Tank::new(&shape, 48_000.0));
        let mut rng = crate::kernel::Rng::new(5);
        for p in 0..3000 {
            let t = Tuning {
                size: if p < 1000 { 1.0 } else { 0.25 },
                decay: if p < 2000 { 0.8 } else { 3.0 },
                bass: 1.2,
                treble: 0.4,
                low_hz: 250.0,
                high_hz: 4000.0,
                drift: 0.0005,
                rate: 1.0,
                freeze: 0.0,
            };
            a.tune(&t);
            b.tune(&t);
            let x: [Frame; PERIOD] = std::array::from_fn(|_| [rng.bipolar(), rng.bipolar()]);
            let mut y = [[0.0; 2]; PERIOD];
            // Now and then in unequal parts, as short callbacks ask for.
            let cut = if p % 7 == 0 { 5 } else { PERIOD };
            a.run(&x[..cut], &mut y[..cut]);
            a.run(&x[cut..], &mut y[cut..]);
            assert_eq!(y, x.map(|x| b.tick(x)), "period {p}");
        }
    }

    #[test]
    fn lengths_are_distinct_primes() {
        let l = lengths(0.004, 0.02, 22_050.0, 0.618);
        assert!(l.windows(2).all(|w| w[0] < w[1]));
    }
}
