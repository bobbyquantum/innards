//! Streaming fundamental tracker.
//!
//! Normalised square difference (McLeod's NSDF, the bounded cousin of YIN)
//! on a decimated copy of the signal gives several period candidates per
//! analysis frame; a causal Viterbi search picks the path that is both strong
//! and smooth, which is what kills octave errors; the winner is then refined
//! to a fraction of a cent on the full-rate signal.
//!
//! One small analysis runs every ~2.7 ms, so the load is even whatever the
//! block size. Each frame is stamped with the time its window is centred on:
//! kernels that delay the audio can line pitch and sound up exactly.

use super::util::{History, dot, kaiser, sinc};
use crate::math::{hz_to_note, log2, sin2pi};

/// Pitch at one moment.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    /// Centre of the analysis window in input samples.
    pub time: f64,
    /// Hz. While unvoiced this holds the last voiced value.
    pub hz: f32,
    /// Fractional MIDI note, held likewise.
    pub note: f32,
    /// 0..1, how periodic the signal is.
    pub clarity: f32,
    pub voiced: bool,
    /// RMS over the window.
    pub level: f32,
}

const SILENT: Frame = Frame {
    time: 0.0,
    hz: 220.0,
    note: 57.0,
    clarity: 0.0,
    voiced: false,
    level: 0.0,
};

/// A possible period in one analysis frame.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Cand {
    /// Lag in decimated samples; 0 means unvoiced.
    pub lag: f32,
    /// log2 of the lag.
    pub oct: f32,
    /// NSDF at the lag.
    pub clarity: f32,
    /// Local cost before path smoothing.
    pub local: f32,
    /// Accumulated path cost.
    pub cost: f32,
}

/// Candidates kept per frame, the last slot always being "unvoiced".
pub(crate) const CANDS: usize = 9;
pub(crate) type CandSet = ([Cand; CANDS], usize);

/// Preference for short periods, per octave. Without it the double period
/// scores as well as the true one.
const OCTAVE_COST: f32 = 0.035;
/// Path cost of an octave jump between frames; smaller moves pro rata.
const JUMP_COST: f32 = 1.2;
const JUMP_MAX: f32 = 0.28;
/// Path cost of changing between voiced and unvoiced.
const VOICING_COST: f32 = 0.10;
/// Below this RMS nothing counts as voiced.
const FLOOR: f32 = 1.5e-4;
/// Frames remembered, about 0.7 s.
pub(crate) const HISTORY: usize = 256;

/// Cost of moving from candidate `a` to `b` in one frame.
pub(crate) fn transition(a: &Cand, b: &Cand) -> f32 {
    match (a.lag > 0.0, b.lag > 0.0) {
        (true, true) => (JUMP_COST * (a.oct - b.oct).abs()).min(JUMP_MAX),
        (false, false) => 0.0,
        _ => VOICING_COST,
    }
}

pub(crate) struct Tracker {
    sr: f32,
    /// Decimation factor.
    dec: usize,
    fir: Vec<f32>,
    hp: HighPass,
    /// High-passed input, low-passed input, decimated low-passed input.
    raw: History,
    low: History,
    small: History,
    phase: usize,
    hop: usize,
    until: usize,
    lag_lo: usize,
    lag_hi: usize,
    win: usize,
    nsdf: Vec<f32>,
    energy: Vec<f32>,
    prev: CandSet,
    now: CandSet,
    /// Cost of calling a frame unvoiced: higher = more eager to hear pitch.
    unvoiced_cost: f32,
    frames: Vec<Frame>,
    count: usize,
    last: Frame,
}

impl Tracker {
    /// Follow pitches from `lo` to `hi` Hz.
    pub fn new(sr: f32, lo: f32, hi: f32) -> Self {
        let dec = ((sr / 12_000.0).round() as usize).max(1);
        let low_sr = sr / dec as f32;
        let lag_hi = (low_sr / lo).ceil() as usize + 1;
        let lag_lo = ((low_sr / hi).floor() as usize).max(3);
        let win = lag_hi * 5 / 4;
        let hop = ((low_sr / 375.0).round() as usize).max(1);
        let span = win + lag_hi + 8;
        Self {
            sr,
            dec,
            fir: lowpass(dec),
            hp: HighPass::new(45.0, sr),
            raw: History::new(8 * dec + 2),
            // Room for the pitch marker, which looks a few periods back.
            low: History::new(span * dec * 3),
            small: History::new(span + 4),
            phase: 0,
            hop,
            until: hop,
            lag_lo,
            lag_hi,
            win,
            nsdf: vec![0.0; lag_hi + 1],
            energy: vec![0.0; span + 1],
            prev: ([Cand::default(); CANDS], 1),
            now: ([Cand::default(); CANDS], 1),
            unvoiced_cost: 0.42,
            frames: vec![SILENT; HISTORY],
            count: 0,
            last: SILENT,
        }
    }

    pub fn reset(&mut self) {
        self.hp.reset();
        self.raw.reset();
        self.low.reset();
        self.small.reset();
        self.phase = 0;
        self.until = self.hop;
        self.prev = ([Cand::default(); CANDS], 1);
        self.now = self.prev;
        self.frames.fill(SILENT);
        self.count = 0;
        self.last = SILENT;
    }

    /// Delay from input to the centre of the newest frame, in samples.
    pub fn lag(&self) -> f64 {
        ((self.win + self.lag_hi) / 2 * self.dec + self.fir.len() / 2) as f64
    }

    /// Samples between frames.
    pub fn hop(&self) -> usize {
        self.hop * self.dec
    }

    /// Frames produced so far.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Longest period the tracker reports, in samples.
    pub fn longest(&self) -> f32 {
        (self.lag_hi * self.dec) as f32
    }

    /// 0 = only call clearly periodic sound voiced, 1 = follow anything.
    pub fn set_sensitivity(&mut self, s: f32) {
        self.unvoiced_cost = 0.27 + 0.3 * s;
    }

    /// The band-limited signal; index `t + low_delay()` holds input time `t`.
    pub fn low(&self) -> &History {
        &self.low
    }
    pub fn low_delay(&self) -> i64 {
        (self.fir.len() / 2) as i64
    }
    /// Every how many samples [`Self::low`] can be read without aliasing.
    pub fn stride(&self) -> usize {
        self.dec
    }
    /// How much the band limit weakens this frequency, as a gain.
    pub fn low_gain(&self, hz: f32) -> f32 {
        let mid = (self.fir.len() / 2) as f32;
        let turn = |i: usize| (i as f32 - mid) * hz / self.sr;
        self.fir.iter().enumerate().map(|(i, h)| h * sin2pi(turn(i) + 0.25)).sum()
    }

    /// Feed one sample. True if a new [`Frame`] is ready.
    pub fn push(&mut self, x: f32) -> bool {
        self.raw.push(self.hp.run(x));
        let n = self.fir.len();
        let y = dot(self.raw.slice(self.raw.end() - n as i64, n), &self.fir);
        self.low.push(y);
        self.phase += 1;
        if self.phase < self.dec {
            return false;
        }
        self.phase = 0;
        self.small.push(y);
        self.until -= 1;
        if self.until > 0 {
            return false;
        }
        self.until = self.hop;
        self.analyse();
        true
    }

    pub fn latest(&self) -> &Frame {
        &self.last
    }

    /// Fractional frame index for an input time, for looking up per-frame data
    /// kept alongside: (older index, newer index, blend). Clamped to what
    /// exists.
    pub fn locate(&self, time: f64) -> (usize, usize, f32) {
        if self.count == 0 {
            return (0, 0, 0.0);
        }
        let newest = self.count - 1;
        let back = ((self.last.time - time) / self.hop() as f64).clamp(0.0, HISTORY as f64 - 2.0);
        let whole = back as usize;
        let hi = newest.saturating_sub(whole);
        let lo = hi.saturating_sub(1);
        (lo, hi, 1.0 - (back - whole as f64) as f32)
    }

    pub fn frame(&self, index: usize) -> &Frame {
        &self.frames[index % HISTORY]
    }

    /// Pitch at an input time (clamped to the analysed range).
    pub fn at(&self, time: f64) -> Frame {
        let (a, b, t) = self.locate(time);
        let (a, b) = (self.frame(a), self.frame(b));
        let near = if t < 0.5 { a } else { b };
        if !(a.voiced && b.voiced) || (a.note - b.note).abs() > 3.0 {
            return Frame { time, ..*near };
        }
        let mix = |x: f32, y: f32| x + (y - x) * t;
        Frame {
            time,
            hz: mix(a.hz, b.hz),
            note: mix(a.note, b.note),
            clarity: mix(a.clarity, b.clarity),
            voiced: true,
            level: mix(a.level, b.level),
        }
    }

    /// Length of one period at an input time, in samples.
    pub fn period(&self, time: f64) -> f64 {
        (self.sr / self.at(time).hz.max(20.0)) as f64
    }

    /// The candidates of the newest frame, for offline path search.
    pub fn candidates(&self) -> &CandSet {
        &self.now
    }

    /// Period of a candidate of the newest frame, measured on the full-rate
    /// signal: (Hz, clarity).
    pub fn refine(&self, lag: f32) -> (f32, f32) {
        let win = self.win * self.dec;
        // Window centre in low-passed samples.
        let centre = self.low.end() - ((self.win + self.lag_hi) / 2 * self.dec) as i64;
        let lo = self.lag_lo as i64 * self.dec as i64 / 2;
        let hi = (self.lag_hi * self.dec) as i64;
        let value = |k: i64| -> f32 {
            let start = centre - (win as i64 + k) / 2;
            let (a, b) = (self.low.slice(start, win), self.low.slice(start + k, win));
            2.0 * dot(a, b) / (dot(a, a) + dot(b, b) + 1e-12)
        };
        let mut k = ((lag * self.dec as f32).round() as i64).clamp(lo.max(2), hi);
        let (mut a, mut b, mut c) = (value(k - 1), value(k), value(k + 1));
        for _ in 0..self.dec.max(4) {
            if a > b && a >= c && k > lo.max(2) {
                k -= 1;
                (a, b, c) = (value(k - 1), a, b);
            } else if c > b && k < hi {
                k += 1;
                (a, b, c) = (b, c, value(k + 1));
            } else {
                break;
            }
        }
        let (off, top) = parabola(a, b, c);
        (self.sr / (k as f32 + off), top.clamp(0.0, 1.0))
    }

    fn analyse(&mut self) {
        let level = self.correlate();
        self.pick_candidates(level);
        self.advance_path();
        let best = (0..self.now.1)
            .min_by(|a, b| self.now.0[*a].cost.total_cmp(&self.now.0[*b].cost))
            .map_or(Cand::default(), |i| self.now.0[i]);
        let mut f = Frame {
            time: (self.low.end() - 1) as f64 - self.lag(),
            clarity: best.clarity,
            voiced: best.lag > 0.0,
            level,
            ..self.last
        };
        if f.voiced {
            let (hz, clarity) = self.refine(best.lag);
            (f.hz, f.note, f.clarity) = (hz, hz_to_note(hz), clarity);
        } else {
            // Show how periodic the best rejected candidate was.
            f.clarity = self.now.0[..self.now.1]
                .iter()
                .fold(0.0, |m, c| m.max(c.clarity));
        }
        self.last = f;
        self.frames[self.count % HISTORY] = f;
        self.count += 1;
    }

    /// Fill `nsdf`; returns the RMS of the analysed span. Every lag is
    /// measured on windows centred on the same instant.
    fn correlate(&mut self) -> f32 {
        let span = self.win + self.lag_hi + 1;
        let x = self.small.slice(self.small.end() - span as i64, span);
        let mut sum = 0.0;
        for (i, v) in x.iter().enumerate() {
            self.energy[i] = sum;
            sum += v * v;
        }
        self.energy[span] = sum;
        for lag in self.lag_lo - 1..=self.lag_hi {
            let a = (self.lag_hi - lag) / 2;
            let (p, q) = (&x[a..a + self.win], &x[a + lag..a + lag + self.win]);
            let e = |i: usize| self.energy[i + self.win] - self.energy[i];
            self.nsdf[lag] = 2.0 * dot(p, q) / (e(a) + e(a + lag) + 1e-9);
        }
        (sum / span as f32).sqrt()
    }

    /// Local maxima of the NSDF, best first cut to the slots available.
    fn pick_candidates(&mut self, level: f32) {
        let (set, n) = (&mut self.now.0, &mut self.now.1);
        *n = 0;
        let full = CANDS - 1;
        let first = log2(self.lag_lo as f32);
        for lag in self.lag_lo..self.lag_hi {
            let (a, b, c) = (self.nsdf[lag - 1], self.nsdf[lag], self.nsdf[lag + 1]);
            if b < 0.3 || a > b || c >= b || level < FLOOR {
                continue;
            }
            let (off, top) = parabola(a, b, c);
            let oct = log2(lag as f32 + off);
            let clarity = top.min(1.0);
            let cand = Cand {
                lag: lag as f32 + off,
                oct,
                clarity,
                local: 1.0 - clarity + OCTAVE_COST * (oct - first),
                cost: 0.0,
            };
            if *n < full {
                set[*n] = cand;
                *n += 1;
            } else if let Some(worst) = set[..full]
                .iter_mut()
                .max_by(|a, b| a.local.total_cmp(&b.local))
                && worst.local > cand.local
            {
                *worst = cand;
            }
        }
        set[*n] = Cand {
            local: self.unvoiced_cost,
            ..Cand::default()
        };
        *n += 1;
    }

    fn advance_path(&mut self) {
        let (prev, np) = &self.prev;
        let mut least = f32::MAX;
        for c in &mut self.now.0[..self.now.1] {
            let come = prev[..*np]
                .iter()
                .map(|p| p.cost + transition(p, c))
                .fold(f32::MAX, f32::min);
            c.cost = c.local + come;
            least = least.min(c.cost);
        }
        // Costs are relative; capping them bounds how long an old belief can
        // outvote the present.
        for c in &mut self.now.0[..self.now.1] {
            c.cost = (c.cost - least).min(0.5);
        }
        self.prev = self.now;
    }
}

/// Vertex of the parabola through three equally spaced points.
fn parabola(a: f32, b: f32, c: f32) -> (f32, f32) {
    let d = a - 2.0 * b + c;
    if d.abs() < 1e-12 {
        return (0.0, b);
    }
    let off = (0.5 * (a - c) / d).clamp(-0.5, 0.5);
    (off, b - 0.25 * (a - c) * off)
}

/// Linear-phase decimation filter, −6 dB at 0.42 of the decimated rate.
fn lowpass(dec: usize) -> Vec<f32> {
    let half = 4 * dec as i64;
    let cut = 0.42 / dec as f64;
    let h: Vec<f64> = (-half..=half)
        .map(|i| sinc(2.0 * cut * i as f64) * kaiser(i as f64 / (half + 1) as f64, 5.0))
        .collect();
    let sum: f64 = h.iter().sum();
    h.iter().map(|v| (v / sum) as f32).collect()
}

/// Second-order Butterworth high-pass: rumble and DC would drag the NSDF.
struct HighPass {
    b: f64,
    a1: f64,
    a2: f64,
    z: [f64; 2],
}

impl HighPass {
    fn new(hz: f32, sr: f32) -> Self {
        let k = (std::f64::consts::PI * hz as f64 / sr as f64).tan();
        let norm = 1.0 / (1.0 + std::f64::consts::SQRT_2 * k + k * k);
        Self {
            b: norm,
            a1: 2.0 * (k * k - 1.0) * norm,
            a2: (1.0 - std::f64::consts::SQRT_2 * k + k * k) * norm,
            z: [0.0; 2],
        }
    }
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let x = x as f64;
        let y = self.b * x + self.z[0];
        self.z[0] = -2.0 * self.b * x - self.a1 * y + self.z[1];
        self.z[1] = self.b * x - self.a2 * y;
        if self.z[0].abs() < 1e-25 {
            self.z = [0.0; 2];
        }
        y as f32
    }
    fn reset(&mut self) {
        self.z = [0.0; 2];
    }
}
