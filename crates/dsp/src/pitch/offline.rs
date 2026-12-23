//! Offline tools for audio clips: time stretching and pitch curves.
//! These allocate freely; never call them on the audio thread.

use super::tracker::{CANDS, CandSet, Tracker, transition};
use super::util::{kaiser, sinc};
use crate::fft::hann;
use crate::math::hz_to_note;
use crate::sample::Sample;
use crate::spectral::fast::Fast;
use crate::spectral::{Onsets, Peaks, size_for};

/// Change the length of a clip by `ratio_time` (2.0 = twice as long) and its
/// pitch by `semitones`, independently.
///
/// The sound is separated into tonal and percussive layers. The tonal layer
/// goes through a phase vocoder with identity phase locking that starts
/// afresh at every attack; the percussive layer is copied, unstretched, to
/// where each attack belongs. Channels share all phase decisions, so the
/// stereo image is kept. The result is exactly
/// `(len * ratio_time).round()` frames long; slices, loop points, tempo and
/// root follow.
pub fn stretch(sample: &Sample, ratio_time: f64, semitones: f32) -> Sample {
    let ratio = if ratio_time.is_finite() {
        ratio_time.clamp(0.02, 50.0)
    } else {
        1.0
    };
    let semitones = if semitones.is_finite() {
        semitones.clamp(-48.0, 48.0)
    } else {
        0.0
    };
    let pitch = (semitones as f64 / 12.0).exp2();
    let len = (sample.len() as f64 * ratio).round() as usize;
    // Stretch by both ratios, then play faster by the pitch ratio.
    let factor = ratio * pitch;
    let longer = if (factor - 1.0).abs() < 1e-9 || sample.is_empty() {
        sample.channels.clone()
    } else {
        let frames = (len as f64 * pitch).ceil() as usize + 1;
        Stretcher::new(sample, factor).run(frames)
    };
    let channels = longer
        .into_iter()
        .map(|c| {
            if pitch == 1.0 {
                fit(c, len)
            } else {
                resample(&c, pitch, len)
            }
        })
        .collect();
    let at = |i: usize| ((i as f64 * ratio).round() as usize).min(len);
    Sample {
        name: sample.name.clone(),
        sample_rate: sample.sample_rate,
        channels,
        root: sample.root + semitones,
        loop_points: sample.loop_points.map(|(a, b)| (at(a), at(b))),
        slices: sample.slices.iter().map(|s| at(*s)).collect(),
        bpm: sample.bpm.map(|b| (b as f64 / ratio) as f32),
    }
}

fn fit(mut x: Vec<f32>, len: usize) -> Vec<f32> {
    x.resize(len, 0.0);
    x
}

/// `len` samples of `x` read at `step` per sample, band-limited.
fn resample(x: &[f32], step: f64, len: usize) -> Vec<f32> {
    const FINE: usize = 512;
    const HALF: f64 = 16.0;
    let cut = 0.97 / step.max(1.0);
    let reach = (HALF / cut).ceil();
    // One side of the kernel, finely sampled.
    let size = reach as usize * FINE;
    let table: Vec<f32> = (0..=size + 1)
        .map(|i| {
            let t = i as f64 / FINE as f64;
            (cut * sinc(cut * t) * kaiser(t / reach, 9.0)) as f32
        })
        .collect();
    (0..len)
        .map(|i| {
            let at = i as f64 * step;
            let first = (at - reach).ceil().max(0.0) as usize;
            let last = ((at + reach) as usize).min(x.len().saturating_sub(1));
            (first..=last)
                .map(|k| {
                    let p = (k as f64 - at).abs() * FINE as f64;
                    let j = (p as usize).min(size);
                    let t = (p - j as f64) as f32;
                    x.get(k)
                        .map_or(0.0, |v| v * (table[j] + (table[j + 1] - table[j]) * t))
                })
                .sum()
        })
        .collect()
}

/// Piecewise linear map from output time to input time.
struct TimeMap {
    /// (output, input), ascending.
    knots: Vec<(f64, f64)>,
    /// Attacks as (output, input).
    attacks: Vec<(f64, f64)>,
}

impl TimeMap {
    /// Time runs at normal speed from `before` samples ahead of an attack to
    /// `after` behind it; the parts in between make up for it.
    fn new(attacks: &[usize], len: usize, factor: f64, before: f64, after: f64) -> Self {
        let end = len as f64;
        let mut knots = vec![(0.0, 0.0)];
        let mut placed = vec![];
        for (i, a) in attacks.iter().enumerate() {
            let t = *a as f64;
            let next = attacks.get(i + 1).map_or(end, |n| *n as f64);
            let (px, py) = knots.last().copied().unwrap_or_default();
            // Islands may use at most half of the room on either side, in
            // both time scales, or neighbours would have no time left.
            let room = (0.5 * (t * factor - px)).min(0.5 * (t - py)).max(0.0);
            let lead = before.min(room);
            let tail = after.min(0.4 * (next - t) * factor.min(1.0)).max(0.0);
            if t - lead > py {
                knots.push((t * factor - lead, t - lead));
            }
            knots.push((t * factor + tail, t + tail));
            placed.push((t * factor, t));
        }
        let (px, py) = knots.last().copied().unwrap_or_default();
        if end > py {
            knots.push(((end * factor).max(px + 1.0), end));
        }
        Self {
            knots,
            attacks: placed,
        }
    }

    fn input(&self, out: f64) -> f64 {
        let i = self
            .knots
            .partition_point(|k| k.0 <= out)
            .clamp(1, self.knots.len() - 1);
        let (a, b) = (self.knots[i - 1], self.knots[i]);
        a.1 + (b.1 - a.1) * (out - a.0) / (b.0 - a.0).max(1e-9)
    }

    /// The stretch between attacks that an output time falls in:
    /// (start, end) in output and in input time.
    fn segment(&self, out: f64) -> ((f64, f64), (f64, f64)) {
        let i = self.attacks.partition_point(|a| a.0 <= out);
        let from = if i == 0 {
            (f64::MIN, f64::MIN)
        } else {
            self.attacks[i - 1]
        };
        let to = self.attacks.get(i).copied().unwrap_or((f64::MAX, f64::MAX));
        ((from.0, to.0), (from.1, to.1))
    }
}

struct Stretcher {
    tonal: Vec<Vec<f32>>,
    percussive: Vec<Vec<f32>>,
    map: TimeMap,
    sr: f32,
}

impl Stretcher {
    fn new(s: &Sample, factor: f64) -> Self {
        let sr = s.sample_rate.clamp(4_000.0, 768_000.0);
        let mut onsets = Onsets::new(sr);
        let mut attacks: Vec<usize> = vec![];
        for i in 0..s.len() {
            onsets.push(s.channels.iter().map(|c| c[i]).sum());
            let at = i as i64 - onsets.age();
            if at > 0 && attacks.last().is_none_or(|a| *a as i64 != at) {
                attacks.push(at as usize);
            }
        }
        let (tonal, percussive) = separate(&s.channels, size_for(sr, 2048));
        // A little lead-in, as the attack is located by its steepest slope.
        let map = TimeMap::new(
            &attacks
                .iter()
                .map(|a| a.saturating_sub((0.0015 * sr) as usize))
                .collect::<Vec<_>>(),
            s.len(),
            factor,
            0.012 * sr as f64,
            0.025 * sr as f64,
        );
        Self {
            tonal,
            percussive,
            map,
            sr,
        }
    }

    fn run(&self, frames: usize) -> Vec<Vec<f32>> {
        let mut out = self.vocode(frames);
        for (o, p) in out.iter_mut().zip(&self.percussive) {
            self.overlap(p, o);
        }
        out
    }

    /// Short plain grains for the percussive layer.
    fn overlap(&self, x: &[f32], out: &mut [f32]) {
        let n = size_for(self.sr, 512);
        let window = hann(n);
        let half = n as i64 / 2;
        let mut centre = 0i64;
        while centre < out.len() as i64 + half {
            let from = self.map.input(centre as f64).round() as i64;
            for (i, w) in window.iter().enumerate() {
                let k = i as i64 - half;
                let v = usize::try_from(from + k).ok().and_then(|i| x.get(i));
                let o = usize::try_from(centre + k)
                    .ok()
                    .and_then(|i| out.get_mut(i));
                if let (Some(v), Some(o)) = (v, o) {
                    *o += v * w;
                }
            }
            centre += half;
        }
    }

    /// Phase vocoder with identity phase locking for the tonal layer.
    fn vocode(&self, frames: usize) -> Vec<Vec<f32>> {
        let n = size_for(self.sr, 4096);
        let (half, hop) = (n as i64 / 2, n / 8);
        let bins = n / 2 + 1;
        let window = hann(n);
        let mut fft = Fast::new(n);
        let stereo = self.tonal.len() > 1;
        let pair = |i: usize| [&self.tonal[0], &self.tonal[if stereo { 1 } else { 0 }]][i];
        let (mut now, mut before) = (Frame::new(n), Frame::new(n));
        let mut played = Frame::new(n);
        let mut power = vec![0.0; bins];
        let mut peaks = Peaks::new(bins);
        let mut out = vec![vec![0.0f32; frames]; 2];
        let mut weight = vec![0.0f32; frames];
        let mut last_start = f64::NAN;
        let mut centre = 0i64;
        while centre < frames as i64 + half {
            let from = self.map.input(centre as f64).round() as i64;
            let ((so, eo), (si, ei)) = self.map.segment(centre as f64);
            let fresh = so != last_start;
            last_start = so;
            // Never look across an attack, or it would be heard early.
            now.load([pair(0), pair(1)], from, (si, ei), &window, &mut fft);
            before.load(
                [pair(0), pair(1)],
                from - hop as i64,
                (si, ei),
                &window,
                &mut fft,
            );
            for (k, p) in power.iter_mut().enumerate() {
                *p = now.power(k);
            }
            peaks.find(&power);
            for r in (0..peaks.len()).map(|i| peaks.region(i)) {
                // Rotate the whole region so its peak carries on from where
                // the last output frame left it, having turned as far as the
                // input did over the same time.
                let (c, s) = if fresh {
                    (1.0, 0.0)
                } else {
                    played.lead_over(&before, r.peak)
                };
                now.rotate(r.from, r.to, c, s);
            }
            played.keep(&now);
            now.synthesise(&mut fft);
            for (i, w) in window.iter().enumerate() {
                let k = i as i64 - half;
                let (o, x) = (centre + k, from + k);
                let inside =
                    (o as f64) >= so && (o as f64) < eo && (x as f64) >= si && (x as f64) < ei;
                if !inside || o < 0 || o >= frames as i64 {
                    continue;
                }
                let j = i ^ (n / 2);
                out[0][o as usize] += now.re[j] * w;
                out[1][o as usize] += now.im[j] * w;
                weight[o as usize] += w * w;
            }
            centre += hop as i64;
        }
        out.truncate(self.tonal.len());
        for c in &mut out {
            c.iter_mut()
                .zip(&weight)
                .for_each(|(x, w)| *x /= w.max(0.05));
        }
        out
    }
}

/// A stereo frame: time domain packed as one complex signal, and its two
/// half spectra.
struct Frame {
    re: Vec<f32>,
    im: Vec<f32>,
    /// [left re, left im, right re, right im]
    bins: Vec<[f32; 4]>,
}

impl Frame {
    fn new(n: usize) -> Self {
        Self {
            re: vec![0.0; n],
            im: vec![0.0; n],
            bins: vec![[0.0; 4]; n / 2 + 1],
        }
    }

    /// Window and transform the input around `centre`, ignoring everything
    /// outside `limits`.
    fn load(
        &mut self,
        x: [&Vec<f32>; 2],
        centre: i64,
        limits: (f64, f64),
        window: &[f32],
        fft: &mut Fast,
    ) {
        let n = window.len();
        for (i, w) in window.iter().enumerate() {
            let at = centre + i as i64 - n as i64 / 2;
            let ok = (at as f64) >= limits.0 && (at as f64) < limits.1;
            let get = |c: &Vec<f32>| {
                let v = usize::try_from(at).ok().and_then(|k| c.get(k)).copied();
                if ok { v.unwrap_or(0.0) } else { 0.0 }
            };
            let j = i ^ (n / 2);
            self.re[j] = get(x[0]) * w;
            self.im[j] = get(x[1]) * w;
        }
        fft.forward(&mut self.re, &mut self.im);
        for (k, b) in self.bins.iter_mut().enumerate() {
            let m = (n - k) & (n - 1);
            *b = [
                0.5 * (self.re[k] + self.re[m]),
                0.5 * (self.im[k] - self.im[m]),
                0.5 * (self.im[k] + self.im[m]),
                0.5 * (self.re[m] - self.re[k]),
            ];
        }
    }

    fn power(&self, k: usize) -> f32 {
        self.bins[k].iter().map(|v| v * v).sum()
    }

    fn rotate(&mut self, from: usize, to: usize, c: f32, s: f32) {
        for b in &mut self.bins[from..to] {
            let [lr, li, rr, ri] = *b;
            *b = [
                lr * c - li * s,
                lr * s + li * c,
                rr * c - ri * s,
                rr * s + ri * c,
            ];
        }
    }

    fn keep(&mut self, o: &Frame) {
        self.bins.copy_from_slice(&o.bins);
    }

    /// Unit rotation that takes `o` to `self` at bin `k`.
    fn lead_over(&self, o: &Frame, k: usize) -> (f32, f32) {
        let (a, b) = (self.bins[k], o.bins[k]);
        let re = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
        let im = a[1] * b[0] - a[0] * b[1] + a[3] * b[2] - a[2] * b[3];
        let size = re.hypot(im);
        if size > 1e-20 {
            (re / size, im / size)
        } else {
            (1.0, 0.0)
        }
    }

    /// Back to the time domain, left in `re`, right in `im`.
    fn synthesise(&mut self, fft: &mut Fast) {
        let n = self.re.len();
        let half = n / 2;
        for (k, [lr, li, rr, ri]) in self.bins.iter().copied().enumerate() {
            if k == 0 || k == half {
                (self.re[k], self.im[k]) = (lr, rr);
                continue;
            }
            (self.re[k], self.im[k]) = (lr - ri, li + rr);
            (self.re[n - k], self.im[n - k]) = (lr + ri, rr - li);
        }
        fft.inverse(&mut self.re, &mut self.im);
    }
}

/// Frames and bins either side taken into the medians.
const REACH: usize = 8;

/// Split into tonal and percussive layers that add up to the input: tones
/// are ridges along time, attacks are ridges along frequency (Fitzgerald).
fn separate(channels: &[Vec<f32>], n: usize) -> (Vec<Vec<f32>>, Vec<Vec<f32>>) {
    let len = channels[0].len();
    let (hop, bins) = (n / 4, n / 2 + 1);
    let window = hann(n);
    let mut fft = Fast::new(n);
    let pair = [&channels[0], channels.last().unwrap_or(&channels[0])];
    let everything = (f64::MIN, f64::MAX);
    let frames = len / hop + 5;
    // Ring of frames so long clips don't need a spectrogram in memory.
    let ring = 2 * REACH + 1;
    let mut spectra: Vec<Frame> = (0..ring).map(|_| Frame::new(n)).collect();
    let mut mags = vec![vec![0.0f32; bins]; ring];
    let mut tonal = vec![vec![0.0f32; len]; channels.len()];
    let mut line = [0.0f32; 2 * REACH + 1];
    for t in 0..frames + REACH {
        let slot = t % ring;
        let centre = |t: usize| (t * hop) as i64 - hop as i64;
        spectra[slot].load(pair, centre(t), everything, &window, &mut fft);
        for (k, m) in mags[slot].iter_mut().enumerate() {
            *m = spectra[slot].power(k).sqrt();
        }
        let Some(mid) = t.checked_sub(REACH) else {
            continue;
        };
        let here = mid % ring;
        for k in 0..bins {
            for (l, m) in line.iter_mut().zip(&mags) {
                *l = m[k];
            }
            let along = median(&mut line);
            for (j, l) in line.iter_mut().enumerate() {
                let at = (k + j).saturating_sub(REACH).min(bins - 1);
                *l = mags[here][at];
            }
            let across = median(&mut line);
            let (a, b) = (along * along, across * across);
            let mask = (a + 1e-20) / (a + b + 1e-20);
            spectra[here].bins[k].iter_mut().for_each(|v| *v *= mask);
        }
        spectra[here].synthesise(&mut fft);
        for (i, w) in window.iter().enumerate() {
            let at = centre(mid) + i as i64 - n as i64 / 2;
            let Some(at) = usize::try_from(at).ok().filter(|a| *a < len) else {
                continue;
            };
            let j = i ^ (n / 2);
            // Squared Hann at four-fold overlap adds up to 1.5.
            tonal[0][at] += spectra[here].re[j] * w / 1.5;
            if let Some(r) = tonal.get_mut(1) {
                r[at] += spectra[here].im[j] * w / 1.5;
            }
        }
    }
    let rest = channels
        .iter()
        .zip(&tonal)
        .map(|(x, t)| x.iter().zip(t).map(|(x, t)| x - t).collect())
        .collect();
    (tonal, rest)
}

fn median(x: &mut [f32]) -> f32 {
    let mid = x.len() / 2;
    *x.select_nth_unstable_by(mid, f32::total_cmp).1
}

/// One point of a pitch curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PitchPoint {
    /// Seconds from the start of the clip.
    pub time: f32,
    /// Fractional MIDI note; 0 where there is no pitch.
    pub note: f32,
    pub voiced: bool,
    /// 0..1.
    pub confidence: f32,
    /// RMS level.
    pub level: f32,
}

/// Pitch curve of a monophonic clip, a point every ~5 ms. Looks at the whole
/// clip before deciding, so it is more reliable than the live tracker.
pub fn track_pitch(x: &[f32], sr: f32) -> Vec<PitchPoint> {
    let sr = if sr.is_finite() {
        sr.clamp(4_000.0, 768_000.0)
    } else {
        48_000.0
    };
    let mut tracker = Tracker::new(sr, 50.0, 1500.0_f32.min(sr / 8.0));
    let mut seen: Vec<Seen> = vec![];
    let tail = tracker.lag() as usize + tracker.hop();
    for v in x.iter().copied().chain(std::iter::repeat_n(0.0, tail)) {
        if !tracker.push(super::util::audio(v)) {
            continue;
        }
        let f = tracker.latest();
        let (set, n) = *tracker.candidates();
        let mut fine = [(0.0, 0.0); CANDS];
        for (c, out) in set[..n].iter().zip(&mut fine) {
            if c.lag > 0.0 {
                *out = tracker.refine(c.lag);
            }
        }
        seen.push(Seen {
            time: f.time,
            level: f.level,
            clarity: f.clarity,
            set: (set, n),
            fine,
        });
    }
    let path = best_path(&seen);
    seen.iter()
        .zip(path)
        .filter(|(s, _)| s.time >= 0.0 && s.time < x.len() as f64)
        .step_by(2)
        .map(|(s, choice)| {
            let (hz, clarity) = s.fine[choice];
            let voiced = hz > 0.0;
            PitchPoint {
                time: (s.time / sr as f64) as f32,
                note: if voiced { hz_to_note(hz) } else { 0.0 },
                voiced,
                confidence: if voiced { clarity } else { s.clarity },
                level: s.level,
            }
        })
        .collect()
}

/// A tracker frame with every candidate refined.
struct Seen {
    time: f64,
    level: f32,
    clarity: f32,
    set: CandSet,
    /// (Hz, clarity) per candidate; 0 Hz for "unvoiced".
    fine: [(f32, f32); CANDS],
}

/// Full Viterbi search over the clip: index of the chosen candidate.
fn best_path(seen: &[Seen]) -> Vec<usize> {
    let mut cost = vec![0.0f64; CANDS];
    let mut back: Vec<[u8; CANDS]> = Vec::with_capacity(seen.len());
    for (t, s) in seen.iter().enumerate() {
        let mut next = vec![f64::MAX; CANDS];
        let mut from = [0u8; CANDS];
        for (j, c) in s.set.0[..s.set.1].iter().enumerate() {
            let options: &[_] = if t == 0 {
                &[]
            } else {
                &seen[t - 1].set.0[..seen[t - 1].set.1]
            };
            let (i, come) = options
                .iter()
                .enumerate()
                .map(|(i, p)| (i, cost[i] + transition(p, c) as f64))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, 0.0));
            next[j] = come + c.local as f64;
            from[j] = i as u8;
        }
        cost = next;
        back.push(from);
    }
    let mut at = (0..CANDS)
        .min_by(|a, b| cost[*a].total_cmp(&cost[*b]))
        .unwrap_or(0);
    let mut path = vec![0; seen.len()];
    for (t, p) in path.iter_mut().enumerate().rev() {
        *p = at;
        at = back[t][at] as usize;
    }
    path
}
