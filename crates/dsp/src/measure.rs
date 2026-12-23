//! Loudness, true peak, spectrum and other mix measurements (offline).
//!
//! [`Report::of`] measures a stereo buffer once and answers the questions a
//! mix engineer would ask by ear: how loud, how squashed, how wide, too
//! bright, too boomy? Print it, or feed [`compare_balance`] to get the tonal
//! verdict in words.

use std::fmt;

use crate::dynamics::InterPeak;
use crate::fft::{Fft, hann};

/// What meters show for silence.
pub const SILENCE_DB: f32 = -120.0;

fn db_amp(x: f64) -> f32 {
    (20.0 * x.max(1e-6).log10()) as f32
}
fn db_pow(x: f64) -> f32 {
    (10.0 * x.max(1e-12).log10()) as f32
}

// ---------------------------------------------------------------------------
// Loudness (ITU-R BS.1770-4, EBU Tech 3341/3342)

/// Direct form II transposed biquad in double precision.
#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The K-weighting pair: head shelf, then low cut. Derived from the analog
/// parameters behind the standard's 48 kHz coefficients, so it is right at
/// any sample rate.
fn k_weighting(sr: f64) -> [Biquad; 2] {
    let warp = |f0: f64, q: f64| {
        let k = (std::f64::consts::PI * f0 / sr).tan();
        let a0 = 1.0 + k / q + k * k;
        (k, a0, [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0])
    };
    let q = 0.707_175_236_955_419_6;
    let (k, a0, a) = warp(1_681.974_450_955_533, q);
    let vh = 10f64.powf(3.999_843_853_973_347 / 20.0);
    let vb = vh.powf(0.499_666_774_154_541_6);
    let shelf = Biquad {
        b: [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ],
        a,
        z: [0.0; 2],
    };
    let (_, _, a) = warp(38.135_470_876_024_44, 0.500_327_037_323_877_3);
    [shelf, Biquad { b: [1.0, -2.0, 1.0], a, z: [0.0; 2] }]
}

/// Hop between loudness blocks: 100 ms.
const HOPS_PER_SECOND: f32 = 10.0;

/// K-weighted power of left + right per 100 ms.
fn weighted_power(l: &[f32], r: &[f32], sr: f32) -> Vec<f64> {
    let hop = (sr / HOPS_PER_SECOND).round().max(1.0) as usize;
    let mut out = vec![0.0; l.len() / hop];
    for ch in [l, r] {
        let mut f = k_weighting(sr as f64);
        for (o, block) in out.iter_mut().zip(ch.chunks_exact(hop)) {
            let sum: f64 = block
                .iter()
                .map(|x| {
                    let y = f.iter_mut().fold(*x as f64, |v, f| f.run(v));
                    y * y
                })
                .sum();
            *o += sum / hop as f64;
        }
    }
    out
}

/// Sliding average over `len` hops.
fn windows(hops: &[f64], len: usize) -> Vec<f64> {
    hops.windows(len).map(|w| w.iter().sum::<f64>() / len as f64).collect()
}

fn lufs(power: f64) -> f32 {
    (-0.691 + 10.0 * power.max(1e-20).log10()) as f32
}
fn power_of(lufs: f64) -> f64 {
    10f64.powf((lufs + 0.691) / 10.0)
}

/// Blocks above −70 LUFS and above `rel` LU under their own average.
fn gated(blocks: &[f64], rel: f64) -> Vec<f64> {
    let loud: Vec<f64> = blocks.iter().copied().filter(|p| *p > power_of(-70.0)).collect();
    if loud.is_empty() {
        return loud;
    }
    let mean = loud.iter().sum::<f64>() / loud.len() as f64;
    let gate = mean * 10f64.powf(rel / 10.0);
    loud.into_iter().filter(|p| *p > gate).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Loudness {
    /// Whole-programme loudness with both gates.
    pub integrated: f32,
    /// Loudest 3 s.
    pub short_term_max: f32,
    /// Loudest 400 ms.
    pub momentary_max: f32,
    /// Loudness range in LU.
    pub range: f32,
}

/// Loudness of a stereo signal. Material shorter than a measuring window is
/// measured as a whole.
pub fn loudness(l: &[f32], r: &[f32], sr: f32) -> Loudness {
    let hops = weighted_power(l, r, sr);
    if hops.is_empty() {
        let quiet = lufs(0.0).max(SILENCE_DB);
        return Loudness { integrated: quiet, short_term_max: quiet, momentary_max: quiet, range: 0.0 };
    }
    let momentary = windows(&hops, 4.min(hops.len()));
    let short = windows(&hops, 30.min(hops.len()));
    let kept = gated(&momentary, -10.0);
    let integrated = kept.iter().sum::<f64>() / kept.len().max(1) as f64;
    let max = |v: &[f64]| lufs(v.iter().copied().fold(0.0, f64::max)).max(SILENCE_DB);
    let mut spread = gated(&short, -20.0);
    spread.sort_by(f64::total_cmp);
    let at = |q: f64| lufs(spread[((spread.len() - 1) as f64 * q).round() as usize]);
    Loudness {
        integrated: lufs(integrated).max(SILENCE_DB),
        short_term_max: max(&short),
        momentary_max: max(&momentary),
        range: if spread.is_empty() { 0.0 } else { at(0.95) - at(0.1) },
    }
}

/// Short-term (3 s) loudness every 100 ms, for drawing.
pub fn short_term(l: &[f32], r: &[f32], sr: f32) -> Vec<f32> {
    let hops = weighted_power(l, r, sr);
    if hops.is_empty() {
        return Vec::new();
    }
    windows(&hops, 30.min(hops.len())).into_iter().map(|p| lufs(p).max(SILENCE_DB)).collect()
}

/// Highest level between samples, in dBTP, from 4x interpolation.
pub fn true_peak(l: &[f32], r: &[f32]) -> f32 {
    let mut p = InterPeak::new();
    let tail = std::iter::repeat_n([0.0, 0.0], 12);
    let frames = l.iter().zip(r).map(|(a, b)| [*a, *b]).chain(tail);
    db_amp(frames.map(|x| p.push(x)).fold(0.0, f32::max) as f64)
}

// ---------------------------------------------------------------------------
// Spectrum

/// Centres of the octave bands, in Hz.
pub const BANDS: [f32; 10] = [31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16_000.0];
const FRAME: usize = 8192;

/// Averaged energies of one or two channels, per FFT bin.
struct Energies {
    /// Hz per bin.
    width: f32,
    left: Vec<f64>,
    right: Vec<f64>,
    /// Real part of the cross spectrum.
    cross: Vec<f64>,
}

/// Welch average with 50 % overlap. Short input is zero-padded.
fn energies(l: &[f32], r: &[f32], sr: f32) -> Energies {
    let (fft, win) = (Fft::new(FRAME), hann(FRAME));
    let half = FRAME / 2;
    let mut e = Energies {
        width: sr / FRAME as f32,
        left: vec![0.0; half],
        right: vec![0.0; half],
        cross: vec![0.0; half],
    };
    let frames = l.len().saturating_sub(FRAME / 2).div_ceil(half).max(1);
    let (mut re, mut im) = (vec![0.0; FRAME], vec![0.0; FRAME]);
    for f in 0..frames {
        let from = f * half;
        for i in 0..FRAME {
            // Two real signals share one transform.
            re[i] = l.get(from + i).copied().unwrap_or(0.0) * win[i];
            im[i] = r.get(from + i).copied().unwrap_or(0.0) * win[i];
        }
        fft.forward(&mut re, &mut im);
        for k in 1..half {
            let (a, b) = (re[k] as f64, im[k] as f64);
            let (c, d) = (re[FRAME - k] as f64, im[FRAME - k] as f64);
            let (lr, li) = (0.5 * (a + c), 0.5 * (b - d));
            let (rr, ri) = (0.5 * (b + d), 0.5 * (c - a));
            e.left[k] += lr * lr + li * li;
            e.right[k] += rr * rr + ri * ri;
            e.cross[k] += lr * rr + li * ri;
        }
    }
    // Scale so that the sum over all bins is the mean square.
    let scale = 2.0 / (frames as f64 * FRAME as f64 * FRAME as f64 * 0.375);
    for v in e.left.iter_mut().chain(&mut e.right).chain(&mut e.cross) {
        *v *= scale;
    }
    e
}

impl Energies {
    /// Sum of `v` over an octave around `centre`.
    fn octave(&self, v: &[f64], centre: f32) -> f64 {
        let (lo, hi) = (centre / 2f32.sqrt() / self.width, centre * 2f32.sqrt() / self.width);
        let a = (lo.round() as usize).clamp(1, v.len());
        let b = (hi.round() as usize).clamp(a, v.len());
        v[a..b].iter().sum()
    }
    fn total(&self) -> f64 {
        self.left.iter().chain(&self.right).sum()
    }
    fn centroid(&self) -> f32 {
        let (mut num, mut den) = (0.0, 0.0);
        for k in 1..self.left.len() {
            let a = (self.left[k] + self.right[k]).sqrt();
            num += a * k as f64 * self.width as f64;
            den += a;
        }
        if den > 1e-9 { (num / den) as f32 } else { 0.0 }
    }
}

fn correlation(cross: f64, l: f64, r: f64) -> f32 {
    if l * r > 1e-20 { (cross / (l * r).sqrt()).clamp(-1.0, 1.0) as f32 } else { 1.0 }
}

/// Side energy as a share of all energy: 0 mono, 0.5 unrelated channels,
/// 1 opposite phase.
fn width(cross: f64, l: f64, r: f64) -> f32 {
    if l + r > 1e-12 { (0.5 - cross / (l + r)).clamp(0.0, 1.0) as f32 } else { 0.0 }
}

// ---------------------------------------------------------------------------
// Onsets

/// Times in seconds where something new starts, from the spectral flux.
pub fn onsets(l: &[f32], r: &[f32], sr: f32) -> Vec<f32> {
    const N: usize = 1024;
    let hop = ((sr * 0.0107) as usize).max(1);
    let (fft, win) = (Fft::new(N), hann(N));
    let (mut re, mut im) = (vec![0.0; N], vec![0.0; N]);
    let mut last = vec![0.0f32; N / 2];
    let mut flux = Vec::new();
    let mut from = 0;
    // Start one window early, so that a hit on the first sample counts.
    while from < l.len() + N {
        for i in 0..N {
            let x = (from + i).checked_sub(N).and_then(|k| Some(l.get(k)? + r.get(k)?));
            re[i] = 0.5 * x.unwrap_or(0.0) * win[i];
        }
        im.fill(0.0);
        fft.forward(&mut re, &mut im);
        let mut rise = 0.0;
        for k in 1..N / 2 {
            // Compressed magnitudes, so quiet hats count next to loud kicks.
            let m = (1.0 + 20.0 * re[k].hypot(im[k]) / N as f32 * 4.0).ln();
            rise += (m - last[k]).max(0.0);
            last[k] = m;
        }
        flux.push(rise);
        from += hop;
    }
    let mut out: Vec<f32> = Vec::new();
    for i in 1..flux.len().saturating_sub(1) {
        let around = &flux[i.saturating_sub(12)..(i + 6).min(flux.len())];
        let mean = around.iter().sum::<f32>() / around.len() as f32;
        let is_peak = flux[i] >= flux[i - 1] && flux[i] > flux[i + 1];
        // The flux peaks as the window centre passes the hit.
        let at = ((i * hop) as f32 - N as f32 / 2.0) / sr;
        if is_peak && flux[i] > 1.0 + 1.8 * mean && out.last().is_none_or(|t| at - t > 0.04) {
            out.push(at.max(0.0));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Report

/// One octave band of a mix.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Band {
    pub hz: f32,
    /// Level relative to the whole signal. Equal numbers mean pink.
    pub db: f32,
    /// 1 mono, 0 unrelated channels, −1 opposite phase.
    pub correlation: f32,
    /// Share of side energy: 0 mono, 0.5 fully wide.
    pub width: f32,
}

/// Everything measured about a stereo recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub seconds: f32,
    pub loudness: Loudness,
    pub true_peak: f32,
    /// dBFS.
    pub sample_peak: f32,
    pub rms: f32,
    /// Sample peak over RMS, dB.
    pub crest: f32,
    /// Largest DC offset of the two channels.
    pub dc: f32,
    pub correlation: f32,
    pub width: f32,
    /// Left minus right, dB.
    pub lean: f32,
    pub bands: [Band; 10],
    pub centroid: f32,
    pub onsets: usize,
    /// Runs of three or more consecutive samples at or beyond full scale.
    pub clips: usize,
    /// Share of the time below −60 dBFS (50 ms windows).
    pub silence: f32,
    /// Longest silent stretch, seconds.
    pub longest_gap: f32,
    /// NaN or infinite samples.
    pub broken: usize,
}

fn count_clips(x: &[f32]) -> usize {
    let mut run = 0;
    let mut clips = 0;
    for v in x {
        run = if v.abs() >= 0.999_9 { run + 1 } else { 0 };
        clips += usize::from(run == 3);
    }
    clips
}

/// (share of silent windows, longest gap in seconds)
fn silence(l: &[f32], r: &[f32], sr: f32) -> (f32, f32) {
    let n = ((sr * 0.05) as usize).max(1);
    let (mut quiet, mut run, mut longest, mut all) = (0usize, 0usize, 0usize, 0usize);
    for (a, b) in l.chunks(n).zip(r.chunks(n)) {
        all += 1;
        if a.iter().chain(b).all(|v| v.abs() < 0.001) {
            quiet += 1;
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    (quiet as f32 / all.max(1) as f32, (longest * n) as f32 / sr)
}

impl Report {
    /// Measure a stereo signal. Channels are cut to the shorter one; pass
    /// the same slice twice for mono.
    pub fn of(l: &[f32], r: &[f32], sr: f32) -> Self {
        let n = l.len().min(r.len());
        let broken = l[..n].iter().chain(&r[..n]).filter(|v| !v.is_finite()).count();
        if broken > 0 {
            let fix = |c: &[f32]| c.iter().map(|v| if v.is_finite() { *v } else { 0.0 }).collect::<Vec<_>>();
            return Self { broken, ..Self::of(&fix(&l[..n]), &fix(&r[..n]), sr) };
        }
        let (l, r) = (&l[..n], &r[..n]);
        let count = n.max(1) as f64;
        let mean = |f: &dyn Fn(f64, f64) -> f64| {
            l.iter().zip(r).map(|(a, b)| f(*a as f64, *b as f64)).sum::<f64>() / count
        };
        let (ll, rr, lr) = (mean(&|a, _| a * a), mean(&|_, b| b * b), mean(&|a, b| a * b));
        let peak = l.iter().chain(r).fold(0.0f32, |m, v| m.max(v.abs()));
        let rms = db_amp((0.5 * (ll + rr)).sqrt());
        let sample_peak = db_amp(peak as f64);
        let e = energies(l, r, sr);
        let total = e.total();
        let bands = BANDS.map(|hz| {
            let (a, b, c) = (e.octave(&e.left, hz), e.octave(&e.right, hz), e.octave(&e.cross, hz));
            Band {
                hz,
                db: if total > 1e-12 { db_pow((a + b) / total) } else { SILENCE_DB },
                correlation: correlation(c, a, b),
                width: width(c, a, b),
            }
        });
        let (quiet, longest_gap) = silence(l, r, sr);
        Self {
            seconds: n as f32 / sr,
            loudness: loudness(l, r, sr),
            true_peak: true_peak(l, r),
            sample_peak,
            rms,
            crest: if peak > 0.0 { sample_peak - rms } else { 0.0 },
            dc: mean(&|a, _| a).abs().max(mean(&|_, b| b).abs()) as f32,
            correlation: correlation(lr, ll, rr),
            width: width(lr, ll, rr),
            lean: db_pow(ll) - db_pow(rr),
            bands,
            centroid: e.centroid(),
            onsets: onsets(l, r, sr).len(),
            clips: count_clips(l) + count_clips(r),
            silence: quiet,
            longest_gap,
            broken: 0,
        }
    }

    /// Things worth fixing, in words. Empty if nothing stands out.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.broken > 0 {
            out.push(format!("{} NaN/inf samples", self.broken));
        }
        if self.silence >= 1.0 {
            out.push("silent".into());
            return out;
        }
        if self.clips > 0 {
            out.push(format!("clipped {} times", self.clips));
        }
        if self.true_peak > 0.0 {
            out.push(format!("true peak {:+.1} dBTP will clip converters", self.true_peak));
        }
        if self.dc > 0.005 {
            out.push(format!("DC offset {:.3}", self.dc));
        }
        if self.correlation < 0.0 {
            out.push("channels cancel in mono".into());
        }
        if self.lean.abs() > 1.5 {
            let side = if self.lean > 0.0 { "left" } else { "right" };
            out.push(format!("leans {side} by {:.1} dB", self.lean.abs()));
        }
        for b in &self.bands[..2] {
            if b.db > -25.0 && b.correlation < 0.6 {
                out.push(format!("bass at {} Hz is wide, may vanish in mono", b.hz));
            }
        }
        if self.crest < 7.0 {
            out.push(format!("very squashed (crest {:.1} dB)", self.crest));
        }
        out.extend(compare_balance(&self.bands));
        out
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let l = &self.loudness;
        writeln!(
            f,
            "loudness  {:.1} LUFS integrated, {:.1} short-term max, {:.1} momentary max, range {:.1} LU",
            l.integrated, l.short_term_max, l.momentary_max, l.range
        )?;
        writeln!(
            f,
            "level     true peak {:.1} dBTP, sample peak {:.1}, rms {:.1} dBFS, crest {:.1} dB, dc {:.4}, clips {}",
            self.true_peak, self.sample_peak, self.rms, self.crest, self.dc, self.clips
        )?;
        writeln!(
            f,
            "stereo    correlation {:.2}, width {:.2}, lean {:+.1} dB",
            self.correlation, self.width, self.lean
        )?;
        writeln!(
            f,
            "time      {:.1} s, {} onsets ({:.1}/s), {:.0}% silent, longest gap {:.2} s",
            self.seconds,
            self.onsets,
            self.onsets as f32 / self.seconds.max(0.01),
            self.silence * 100.0,
            self.longest_gap
        )?;
        write!(f, "band Hz ")?;
        for b in &self.bands {
            write!(f, "{:>7}", if b.hz >= 1000.0 { format!("{}k", b.hz / 1000.0) } else { format!("{}", b.hz) })?;
        }
        write!(f, "\n  dB    ")?;
        for b in &self.bands {
            write!(f, "{:>7.1}", b.db)?;
        }
        write!(f, "\n  vs ref")?;
        for d in balance_error(&self.bands) {
            write!(f, "{d:>+7.1}")?;
        }
        write!(f, "\n  width ")?;
        for b in &self.bands {
            write!(f, "{:>7.2}", b.width)?;
        }
        writeln!(f, "\ncentroid  {:.0} Hz", self.centroid)?;
        let problems = self.problems();
        write!(f, "verdict   {}", if problems.is_empty() { "nothing stands out".into() } else { problems.join("; ") })
    }
}

// ---------------------------------------------------------------------------
// Tonal balance

/// Octave-band shape of a well-balanced modern mix, dB, only differences
/// matter: full lows, then falling gently (pink minus about 1.5 dB per
/// octave), faster above 8 kHz. A rule of thumb, not a law.
pub const REFERENCE: [f32; 10] = [-5.0, 0.0, 0.0, -2.0, -3.5, -5.0, -6.5, -8.5, -11.0, -16.0];

/// Deviation from [`REFERENCE`] per band in dB, once the overall level is
/// matched over the bands that matter most (63 Hz to 8 kHz).
pub fn balance_error(bands: &[Band; 10]) -> [f32; 10] {
    // Clamped, so one empty band does not shift all others.
    let d: [f32; 10] = std::array::from_fn(|i| bands[i].db - REFERENCE[i]);
    let mut mid: Vec<f32> = d[1..9].to_vec();
    mid.sort_by(f32::total_cmp);
    let centre = 0.25 * mid[2..6].iter().sum::<f32>();
    d.map(|v| (v - centre).clamp(-60.0, 60.0))
}

/// Compare the tonal balance with a pink-ish target and say what sticks
/// out, strongest first.
pub fn compare_balance(bands: &[Band; 10]) -> Vec<String> {
    if bands.iter().all(|b| b.db <= -60.0) {
        return Vec::new();
    }
    let e = balance_error(bands);
    let avg = |r: std::ops::Range<usize>| e[r.clone()].iter().sum::<f32>() / r.len() as f32;
    // (what, deviation, tolerance above, word above, tolerance below, word below)
    let areas = [
        ("20-45 Hz", e[0], 6.0, "rumbling", 14.0, "no sub"),
        ("45-180 Hz", avg(1..3), 4.0, "boomy", 5.0, "thin"),
        ("180-700 Hz", avg(3..5), 4.0, "muddy", 5.0, "hollow"),
        ("700-1400 Hz", e[5], 5.0, "honky", 6.0, "scooped"),
        ("1.4-5.7 kHz", avg(6..8), 4.0, "harsh", 5.0, "dull, lacks presence"),
        ("5.7-11 kHz", e[8], 5.0, "too bright", 6.0, "dark"),
        ("11-22 kHz", e[9], 7.0, "fizzy", 10.0, "no air"),
    ];
    let mut out: Vec<(f32, String)> = areas
        .iter()
        .filter_map(|(range, d, hi, above, lo, below)| {
            let word = if d > hi { above } else if -d > *lo { below } else { return None };
            Some((d.abs(), format!("{word} ({d:+.0} dB at {range})")))
        })
        .collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter().map(|(_, s)| s).collect()
}

// ---------------------------------------------------------------------------
// Spectrogram

/// Dynamic range shown by [`spectrogram`], in dB.
const PICTURE_RANGE: f32 = 80.0;

/// Log-frequency spectrogram for drawing: `rows × cols` values in 0..1, row
/// by row from the top. The top row is 20 kHz (or Nyquist), the bottom row
/// 20 Hz; 1 is the loudest point of the picture, 0 is 80 dB below it. A
/// 3 dB/octave tilt makes pink material look even.
pub fn spectrogram(x: &[f32], sr: f32, cols: usize, rows: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; cols * rows];
    if x.is_empty() || cols == 0 || rows == 0 {
        return out;
    }
    // Long windows resolve the bass, short ones keep the treble crisp.
    const SIZES: [usize; 3] = [8192, 2048, 512];
    let top = (0.499 * sr).min(20_000.0);
    let hz = |row: f32| 20.0 * (top / 20.0).powf(1.0 - row / rows as f32);
    let ffts = SIZES.map(|n| (Fft::new(n), hann(n)));
    for c in 0..cols {
        let centre = ((c as f64 + 0.5) / cols as f64 * x.len() as f64) as isize;
        let mags = ffts.each_ref().map(|(fft, win)| {
            let n = fft.size();
            let from = centre - n as isize / 2;
            let at = |i: usize| usize::try_from(from + i as isize).ok().and_then(|k| x.get(k));
            let mut re: Vec<f32> = (0..n).map(|i| at(i).copied().unwrap_or(0.0) * win[i]).collect();
            let mut im = vec![0.0; n];
            fft.forward(&mut re, &mut im);
            (0..n / 2).map(|k| re[k].hypot(im[k]) * 4.0 / n as f32).collect::<Vec<f32>>()
        });
        for row in 0..rows {
            let (hi, lo) = (hz(row as f32), hz(row as f32 + 1.0));
            let mid = (hi * lo).sqrt();
            let level = |which: usize| {
                let (m, w) = (&mags[which], sr / SIZES[which] as f32);
                // Highest bin in the row, or in between two when rows are finer.
                let (a, b) = ((lo / w).ceil() as usize, (hi / w) as usize);
                let v = if b >= a && b < m.len() {
                    m[a..=b].iter().fold(0.0f32, |p, v| p.max(*v))
                } else {
                    let p = mid / w;
                    let k = (p as usize).min(m.len() - 2);
                    m[k] + (m[k + 1] - m[k]) * (p - k as f32).clamp(0.0, 1.0)
                };
                20.0 * v.max(1e-9).log10()
            };
            // An octave around each split belongs to both windows, so that no
            // seam shows.
            let past = |split: f32| ((mid / split).log2() + 0.5).clamp(0.0, 1.0);
            let (low, t) = if mid < 1100.0 { (0, past(400.0)) } else { (1, past(3000.0)) };
            let db = match t {
                0.0 => level(low),
                1.0 => level(low + 1),
                _ => level(low) * (1.0 - t) + level(low + 1) * t,
            };
            out[row * cols + c] = db + 3.0 * (mid / 1000.0).log2();
        }
    }
    let loudest = out.iter().copied().fold(f32::MIN, f32::max);
    for v in &mut out {
        *v = if loudest < -100.0 { 0.0 } else { (1.0 + (*v - loudest) / PICTURE_RANGE).clamp(0.0, 1.0) };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::Rng;
    use crate::testkit::{make, run, sine};
    use crate::{Config, SamplePool};

    fn amp(db: f32) -> f32 {
        10f32.powf(db / 20.0)
    }
    fn pink(seconds: usize, seed: u64) -> Vec<f32> {
        let mut k = make("noise", &Config::default(), 48_000.0, &SamplePool::default());
        run("noise", k.as_mut(), &[], 48_000 * (seconds + seed as usize)).remove(1)[48_000 * seed as usize..].to_vec()
    }

    #[test]
    fn loudness_references() {
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            let n = 10 * sr as usize;
            // BS.1770: 997 Hz at 0 dBFS in one channel reads −3.01 LKFS.
            let one = sine(997.0, 1.0, sr, n);
            let l = loudness(&one, &vec![0.0; n], sr);
            assert!((l.integrated + 3.01).abs() < 0.05, "{sr}: {}", l.integrated);
            // EBU 3341 cases 1 and 2: stereo sine at −23 and −33 dBFS.
            for level in [-23.0, -33.0] {
                let s = sine(1000.0, amp(level), sr, n);
                let l = loudness(&s, &s, sr);
                assert!((l.integrated - level).abs() < 0.1, "{sr}: {}", l.integrated);
                assert!((l.short_term_max - level).abs() < 0.1 && (l.momentary_max - level).abs() < 0.1);
                assert!(l.range < 0.1);
            }
        }
    }

    /// Segments of a 1 kHz sine: (dBFS, seconds).
    fn staircase(parts: &[(f32, f32)]) -> Vec<f32> {
        let mut out = Vec::new();
        for (level, secs) in parts {
            out.extend(sine(1000.0, amp(*level), 48_000.0, (secs * 48_000.0) as usize));
        }
        out
    }

    #[test]
    fn loudness_gates_and_range() {
        // EBU 3341 case 3 (relative gate) and case 4 (both gates): −23.
        let a = staircase(&[(-36.0, 10.0), (-23.0, 60.0), (-36.0, 10.0)]);
        assert!((loudness(&a, &a, 48_000.0).integrated + 23.0).abs() < 0.1);
        let b = staircase(&[(-72.0, 10.0), (-36.0, 10.0), (-23.0, 60.0), (-36.0, 10.0), (-72.0, 10.0)]);
        assert!((loudness(&b, &b, 48_000.0).integrated + 23.0).abs() < 0.1);
        // EBU 3342 cases 1 to 3: ranges 10, 5 and 20 LU.
        for (parts, want) in [
            (vec![(-20.0, 20.0), (-30.0, 20.0)], 10.0),
            (vec![(-20.0, 20.0), (-15.0, 20.0)], 5.0),
            (vec![(-40.0, 20.0), (-20.0, 20.0)], 20.0),
        ] {
            let x = staircase(&parts);
            let got = loudness(&x, &x, 48_000.0).range;
            assert!((got - want).abs() < 1.0, "{got} vs {want}");
        }
    }

    #[test]
    fn peaks_and_levels() {
        // Quarter-rate sine at 45°: 3 dB between the samples.
        let x: Vec<f32> = (0..48_000)
            .map(|i| 0.5 * (std::f64::consts::FRAC_PI_2 * i as f64 + std::f64::consts::FRAC_PI_4).sin() as f32)
            .collect();
        let r = Report::of(&x, &x, 48_000.0);
        assert!((r.true_peak + 6.02).abs() < 0.2 && (r.sample_peak + 9.03).abs() < 0.05, "{r}");
        let s = sine(100.0, 0.5, 48_000.0, 96_000);
        let r = Report::of(&s, &s, 48_000.0);
        assert!((r.crest - 3.01).abs() < 0.05 && (r.rms + 9.03).abs() < 0.05 && r.clips == 0);
        let hot: Vec<f32> = s.iter().map(|v| (v * 4.0).clamp(-1.0, 1.0)).collect();
        assert_eq!(Report::of(&hot, &s, 48_000.0).clips, 400);
        let off: Vec<f32> = s.iter().map(|v| v + 0.1).collect();
        assert!((Report::of(&off, &s, 48_000.0).dc - 0.1).abs() < 1e-3);
    }

    #[test]
    fn spectrum_balance_and_stereo() {
        let (a, b) = (pink(10, 0), pink(10, 10));
        let mono = Report::of(&a, &a, 48_000.0);
        // Pink noise: every octave alike.
        let mid = mono.bands[5].db;
        for band in &mono.bands[1..9] {
            assert!((band.db - mid).abs() < 1.0, "{} Hz {}", band.hz, band.db);
        }
        assert!(mono.correlation > 0.999 && mono.width < 1e-3);
        let wide = Report::of(&a, &b, 48_000.0);
        assert!(wide.correlation.abs() < 0.1 && (wide.width - 0.5).abs() < 0.05);
        assert!(wide.bands.iter().skip(2).all(|b| b.correlation.abs() < 0.25));
        // A sine lands in its own band with all the energy.
        let s = sine(1000.0, 0.3, 48_000.0, 96_000);
        let r = Report::of(&s, &s, 48_000.0);
        assert!(r.bands[5].db.abs() < 0.1 && r.bands[7].db < -60.0);
        assert!((r.centroid - 1000.0).abs() < 100.0, "{}", r.centroid);
        let inv: Vec<f32> = s.iter().map(|v| -v).collect();
        let r = Report::of(&s, &inv, 48_000.0);
        assert!(r.correlation < -0.99 && r.problems().iter().any(|p| p.contains("mono")));
    }

    #[test]
    fn verdicts_use_the_right_words() {
        let with = |f: &dyn Fn(usize) -> f32| {
            let bands = std::array::from_fn(|i| Band { hz: BANDS[i], db: REFERENCE[i] - 8.0 + f(i), ..Default::default() });
            compare_balance(&bands)
        };
        assert!(with(&|_| 0.0).is_empty());
        assert!(with(&|i| if i == 1 || i == 2 { 7.0 } else { 0.0 })[0].starts_with("boomy"));
        assert!(with(&|i| if i == 6 || i == 7 { 6.0 } else { 0.0 })[0].starts_with("harsh"));
        assert!(with(&|i| if i == 8 { 9.0 } else { 0.0 })[0].starts_with("too bright"));
        assert!(with(&|i| if i > 5 { -9.0 } else { 0.0 }).iter().any(|s| s.starts_with("dull")));
        assert!(with(&|i| if i < 3 { -12.0 } else { 0.0 }).iter().any(|s| s.starts_with("thin")));
    }

    #[test]
    fn onsets_and_silence() {
        let sr = 48_000.0;
        let mut rng = Rng::new(4);
        // Eight noise hits half a second apart, then two seconds of nothing.
        let x: Vec<f32> = (0..6 * 48_000)
            .map(|i| {
                let t = (i % 24_000) as f32 / sr;
                if i < 4 * 48_000 { rng.bipolar() * 0.5 * (-t * 40.0).exp() } else { 0.0 }
            })
            .collect();
        let on = onsets(&x, &x, sr);
        assert_eq!(on.len(), 8, "{on:?}");
        for (i, t) in on.iter().enumerate() {
            assert!((t - i as f32 * 0.5).abs() < 0.02, "{on:?}");
        }
        let r = Report::of(&x, &x, sr);
        assert!((2.0..2.5).contains(&r.longest_gap) && r.silence > 0.3, "{r}");
        // Steady tones and noise have no onsets beyond the start.
        assert!(onsets(&sine(440.0, 0.5, sr, 96_000), &sine(440.0, 0.5, sr, 96_000), sr).len() <= 2);
        assert!(onsets(&pink(4, 0), &pink(4, 0), sr).len() <= 2);
    }

    #[test]
    fn degenerate_input_is_harmless() {
        for x in [vec![], vec![0.0; 10], vec![0.0; 100_000], vec![f32::NAN; 5000], vec![1e30; 3000]] {
            let r = Report::of(&x, &x, 48_000.0);
            assert!(r.loudness.integrated.is_finite() && r.crest.is_finite() && r.bands.iter().all(|b| b.db.is_finite()));
            assert!(!r.to_string().is_empty() && spectrogram(&x, 48_000.0, 8, 8).len() == 64);
        }
        assert!(Report::of(&[0.0; 9600], &[0.0; 9600], 48_000.0).problems().contains(&"silent".to_string()));
    }

    #[test]
    fn spectrogram_shows_where_the_sound_is() {
        let sr = 48_000.0;
        // Low note, then a high one.
        let mut x = sine(100.0, 0.5, sr, 48_000);
        x.extend(sine(5000.0, 0.5, sr, 48_000));
        let (cols, rows) = (40, 60);
        let p = spectrogram(&x, sr, cols, rows);
        assert!(p.iter().all(|v| (0.0..=1.0).contains(v)));
        for (col, hz) in [(8, 100.0f32), (30, 5000.0)] {
            let best = (0..rows).max_by(|a, b| p[a * cols + col].total_cmp(&p[b * cols + col])).unwrap();
            let want = rows as f32 * (1.0 - (hz / 20.0).log10() / 3.0);
            assert!((best as f32 + 0.5 - want).abs() < 1.6, "{hz}: row {best} vs {want}");
        }
    }

    #[test]
    fn report_reads_well() {
        let (a, b) = (pink(5, 0), pink(5, 5));
        let l: Vec<f32> = a.iter().zip(&b).map(|(m, s)| m + 0.3 * s).collect();
        let r: Vec<f32> = a.iter().zip(&b).map(|(m, s)| m - 0.3 * s).collect();
        let text = Report::of(&l, &r, 48_000.0).to_string();
        println!("{text}");
        assert!(text.contains("LUFS") && text.contains("vs ref") && text.lines().count() == 10);
    }
}
