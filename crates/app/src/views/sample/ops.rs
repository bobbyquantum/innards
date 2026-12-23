//! What can be done to a sample or a part of it. Pure functions: they run on
//! a thread of their own, and long ones may take seconds.

use std::sync::Arc;

use innards_dsp::pitch::stretch;
use innards_dsp::{Sample, math, sampler};

/// Frames from where to where; `0 <= .0 <= .1 <= len`.
pub type Range = (usize, usize);

#[derive(Clone)]
pub enum Op {
    /// Keep only the range.
    Trim,
    Cut,
    Silence,
    Normalize,
    /// dB.
    Gain(f32),
    FadeIn,
    FadeOut,
    Reverse,
    RemoveDc,
    /// New length as a ratio, and semitones, independent of each other.
    Stretch { time: f64, semitones: f32 },
    /// Blend the end of the loop into what comes before its start; frames.
    SmoothLoop(usize),
    /// Put this in place of the range.
    Insert(Arc<Sample>),
}

/// Peak after normalising: a hair below full scale.
const TOP_DB: f32 = -0.3;

impl Op {
    /// As undo shows it.
    pub fn name(&self) -> &'static str {
        match self {
            Op::Trim => "Trim sample",
            Op::Cut => "Cut from sample",
            Op::Silence => "Silence",
            Op::Normalize => "Normalise",
            Op::Gain(_) => "Change level",
            Op::FadeIn => "Fade in",
            Op::FadeOut => "Fade out",
            Op::Reverse => "Reverse",
            Op::RemoveDc => "Remove DC offset",
            Op::Stretch { semitones, .. } if *semitones == 0.0 => "Stretch",
            Op::Stretch { time, .. } if *time == 1.0 => "Shift pitch",
            Op::Stretch { .. } => "Stretch and shift pitch",
            Op::SmoothLoop(_) => "Smooth loop",
            Op::Insert(_) => "Paste into sample",
        }
    }

    /// While it is being worked on.
    pub fn doing(&self) -> &'static str {
        match self {
            Op::Stretch { semitones, .. } if *semitones == 0.0 => "Stretching",
            Op::Stretch { .. } => "Shifting pitch",
            _ => "Working",
        }
    }

    pub fn apply(&self, s: &Sample, (a, b): Range) -> Sample {
        let mut out = s.clone();
        let (n, sr) = (s.len(), s.sample_rate);
        let (a, b) = (a.min(n), b.min(n));
        let all = a == 0 && b == n;
        // Long enough against clicks, too short to hear.
        let edge = ((sr * 0.002) as usize).min((b - a) / 2);
        match self {
            Op::Trim => {
                sampler::trim(&mut out, a, b);
                let e = edge / 4;
                sampler::fade(&mut out, if a > 0 { e } else { 0 }, if b < n { e } else { 0 });
            }
            Op::Cut => {
                for c in &mut out.channels {
                    let e = edge.min(a);
                    for i in 0..e {
                        let t = (i + 1) as f32 / (e + 1) as f32;
                        c[a - e + i] += (c[b - e + i] - c[a - e + i]) * t;
                    }
                    c.drain(a..b);
                }
            }
            Op::Silence => ramp(&mut out, (a, b), edge, |x| x * 0.0),
            Op::Gain(db) => {
                let g = math::db_to_gain(*db);
                ramp(&mut out, (a, b), if all { 0 } else { edge }, |x| x * g);
            }
            Op::Normalize => {
                let peak = s.channels.iter().flat_map(|c| &c[a..b]).fold(0.0f32, |m, x| m.max(x.abs()));
                if peak > 1e-9 && peak.is_finite() {
                    let g = math::db_to_gain(TOP_DB) / peak;
                    ramp(&mut out, (a, b), if all { 0 } else { edge }, |x| x * g);
                }
            }
            Op::FadeIn => fade(&mut out, (a, b), |t| t),
            Op::FadeOut => fade(&mut out, (a, b), |t| 1.0 - t),
            Op::Reverse if all => sampler::reverse(&mut out),
            Op::Reverse => out.channels.iter_mut().for_each(|c| c[a..b].reverse()),
            Op::RemoveDc => {
                for c in &mut out.channels {
                    let mean = (c[a..b].iter().map(|x| *x as f64).sum::<f64>() / (b - a).max(1) as f64) as f32;
                    c[a..b].iter_mut().for_each(|x| *x -= mean);
                }
            }
            Op::Stretch { time, semitones } if all => return stretch(s, *time, *semitones),
            Op::Stretch { time, semitones } => {
                let mut part = s.clone();
                sampler::trim(&mut part, a, b);
                let part = stretch(&part, *time, *semitones);
                splice(&mut out, (a, b), &part, edge);
            }
            Op::SmoothLoop(frames) => smooth_loop(&mut out, *frames),
            Op::Insert(piece) => splice(&mut out, (a, b), piece, 0),
        }
        if !matches!(self, Op::Trim) {
            let len = out.len();
            let m = |x: usize| self.moved((a, b), n, len, x as f64).round() as usize;
            let gone = |x: usize| matches!(self, Op::Cut) && x > a && x < b;
            let mut slices: Vec<usize> = s.slices.iter().filter(|x| !gone(**x)).map(|x| m(*x)).collect();
            slices.retain(|x| *x < len);
            slices.sort_unstable();
            slices.dedup();
            if !(matches!(self, Op::Reverse) && all) {
                out.slices = slices;
                out.loop_points = s.loop_points.map(|(x, y)| (m(x), m(y))).filter(|(x, y)| x < y);
            }
        }
        out
    }

    /// Where a position of the old sample lies in the new one.
    pub fn moved(&self, (a, b): Range, old: usize, new: usize, x: f64) -> f64 {
        let (fa, fb) = (a as f64, b as f64);
        match self {
            Op::Trim => (x - fa).clamp(0.0, fb - fa),
            Op::Reverse if x >= fa && x <= fb => fa + fb - x,
            Op::Cut | Op::Stretch { .. } | Op::Insert(_) => {
                let grown = new as f64 - old as f64;
                let inside = fb - fa + grown;
                if x <= fa {
                    x
                } else if x >= fb {
                    x + grown
                } else {
                    fa + (x - fa) * inside / (fb - fa).max(1.0)
                }
            }
            _ => x,
        }
    }
}

/// Apply `f` to the range, eased in and out over `edge` frames.
fn ramp(s: &mut Sample, (a, b): Range, edge: usize, f: impl Fn(f32) -> f32) {
    for c in &mut s.channels {
        for (i, x) in c[a..b].iter_mut().enumerate() {
            let near = i.min(b - a - 1 - i);
            let t = if near >= edge { 1.0 } else { (near + 1) as f32 / (edge + 1) as f32 };
            *x += (f(*x) - *x) * t;
        }
    }
}

fn fade(s: &mut Sample, (a, b): Range, shape: impl Fn(f32) -> f32) {
    let len = (b - a).max(1) as f32;
    for c in &mut s.channels {
        for (i, x) in c[a..b].iter_mut().enumerate() {
            let t = shape((i as f32 + 0.5) / len);
            // Starts and lands softly.
            *x *= 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
        }
    }
}

/// Put `piece` in place of the range; its ends blend with what was there.
fn splice(s: &mut Sample, (a, b): Range, piece: &Sample, edge: usize) {
    let n = piece.len();
    let edge = edge.min(n / 2);
    for (k, c) in s.channels.iter_mut().enumerate() {
        let mut x = if k == 0 { piece.left().to_vec() } else { piece.right().to_vec() };
        for i in 0..edge {
            let t = (i + 1) as f32 / (edge + 1) as f32;
            x[i] = c[a + i] + (x[i] - c[a + i]) * t;
            x[n - 1 - i] = c[b - 1 - i] + (x[n - 1 - i] - c[b - 1 - i]) * t;
        }
        c.splice(a..b, x);
    }
}

/// The longest blend that fits before the loop's start and inside it.
pub fn longest_blend(s: &Sample) -> usize {
    s.loop_points.map_or(0, |(a, b)| a.min(b.saturating_sub(a)))
}

fn smooth_loop(s: &mut Sample, frames: usize) {
    let Some((a, b)) = s.loop_points.filter(|(a, b)| a < b && *b <= s.len()) else { return };
    let n = frames.min(a).min(b - a);
    let (mut ab, mut aa, mut bb) = (0.0f64, 1e-12f64, 1e-12f64);
    for c in &s.channels {
        for i in 0..n {
            let (x, y) = (c[b - n + i] as f64, c[a - n + i] as f64);
            (ab, aa, bb) = (ab + x * y, aa + x * x, bb + y * y);
        }
    }
    // Alike sounds add up, unlike ones only in power: keep the level even.
    let alike = (ab / (aa * bb).sqrt()).clamp(0.0, 1.0) as f32;
    for c in &mut s.channels {
        for i in 0..n {
            let t = (i + 1) as f32 / n as f32;
            let k = (t * t + (1.0 - t) * (1.0 - t) + 2.0 * t * (1.0 - t) * alike).sqrt();
            c[b - n + i] = (c[b - n + i] * (1.0 - t) + c[a - n + i] * t) / k;
        }
    }
}

/// The nearest place within `reach` frames where cutting makes no click.
pub fn quiet_spot(s: &Sample, at: usize, reach: usize) -> usize {
    let (l, r) = (s.left(), s.right());
    let v = |i: usize| l[i] + r[i];
    let crosses = |i: &usize| *i > 0 && *i < l.len() && v(i - 1) * v(*i) <= 0.0;
    let near = (0..=reach).flat_map(|d| [at.checked_sub(d), at.checked_add(d)]).flatten();
    near.into_iter().find(crosses).unwrap_or(at).min(s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone() -> Sample {
        let x: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.0576).sin() * 0.5).collect();
        let mut s = Sample::stereo("t", 48_000.0, x.clone(), x);
        s.slices = vec![0, 10_000, 20_000, 40_000];
        s.loop_points = Some((12_000, 36_000));
        s
    }

    #[test]
    fn marks_stay_with_their_sound() {
        let s = tone();
        let cut = Op::Cut.apply(&s, (15_000, 25_000));
        assert_eq!((cut.len(), &cut.slices[..], cut.loop_points), (38_000, &[0, 10_000, 30_000][..], Some((12_000, 26_000))));
        let trim = Op::Trim.apply(&s, (5000, 45_000));
        assert_eq!((trim.len(), &trim.slices[..], trim.loop_points), (40_000, &[5000, 15_000, 35_000][..], Some((7000, 31_000))));
        let slow = Op::Stretch { time: 2.0, semitones: 0.0 }.apply(&s, (10_000, 20_000));
        assert_eq!((slow.len(), &slow.slices[..]), (58_000, &[0, 10_000, 30_000, 50_000][..]));
        let back = Op::Reverse.apply(&s, (0, 48_000));
        assert_eq!(back.slices, [0, 8000, 28_000, 38_000]);
        assert_eq!(Op::Reverse.moved((0, 48_000), 48_000, 48_000, 12_000.0), 36_000.0);
    }

    #[test]
    fn edits_do_not_click() {
        let s = tone();
        let rough = |s: &Sample| s.left().windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        // The steepest the tone itself gets, and some room.
        let limit = rough(&s) * 1.5;
        let range = (10_013, 20_171);
        let hush = [Op::Cut, Op::Silence, Op::Gain(-9.0), Op::Normalize, Op::Stretch { time: 1.3, semitones: 0.0 }];
        for op in hush {
            let out = op.apply(&s, range);
            let louder = (out.peak() / s.peak()).max(1.0);
            assert!(rough(&out) < limit * louder, "{}: {}", op.name(), rough(&out));
        }
    }

    #[test]
    fn a_smoothed_loop_repeats_without_a_step() {
        let mut s = tone();
        s.loop_points = Some((12_030, 36_080));
        let seam = |s: &Sample| {
            let (a, b) = s.loop_points.expect("loop");
            (s.left()[b - 1] - s.left()[a - 1]).abs()
        };
        assert!(seam(&s) > 0.1);
        let out = Op::SmoothLoop(4000).apply(&s, (0, s.len()));
        assert!(seam(&out) < 1e-3);
        assert!((out.peak() - 0.5).abs() < 0.08, "{}", out.peak());
    }

    #[test]
    fn levels() {
        let mut s = tone();
        s.channels.iter_mut().flatten().for_each(|x| *x = *x * 0.2 + 0.1);
        let flat = Op::RemoveDc.apply(&s, (0, s.len()));
        assert!(flat.left().iter().sum::<f32>().abs() / 48_000.0 < 1e-4);
        assert!((Op::Normalize.apply(&s, (0, s.len())).peak() - 0.966).abs() < 0.01);
        let faded = Op::FadeOut.apply(&s, (40_000, 48_000));
        assert!(faded.left()[47_990].abs() < 1e-4 && faded.left()[39_000] == s.left()[39_000]);
        let near = quiet_spot(&tone(), 10_010, 60);
        assert!(tone().left()[near].abs() < 0.03, "{near}");
    }
}
