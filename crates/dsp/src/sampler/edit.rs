//! Offline analysis and edits. Host thread only.

use crate::fft::{Fft, hann};
use crate::sample::Sample;

fn mono(s: &Sample) -> Vec<f32> {
    s.left()
        .iter()
        .zip(s.right())
        .map(|(a, b)| 0.5 * (a + b))
        .collect()
}

/// Where the hits of a loop start, in frames, ascending. `sensitivity` 0
/// finds only the strongest, 1 also ghost notes; 0.5 suits most drum loops.
pub fn detect_slices(s: &Sample, sensitivity: f32) -> Vec<usize> {
    let x = mono(s);
    let sr = s.sample_rate.max(1.0);
    // About 21 ms windows, 5 ms apart, whatever the sample rate.
    let size = ((sr * 0.0213) as usize)
        .next_power_of_two()
        .clamp(256, 8192);
    let hop = size / 4;
    if x.len() < size {
        return if x.is_empty() { vec![] } else { vec![0] };
    }
    let flux = spectral_flux(&x, size, hop);
    let top = flux.iter().cloned().fold(0.0f32, f32::max);
    if top <= 0.0 {
        return vec![0];
    }
    let sens = sensitivity.clamp(0.0, 1.0);
    let floor = top * 0.35 * (0.06f32).powf(sens);
    let lead = 1.0 + 1.2 * (1.0 - sens);
    let gap = (0.045 * sr) as usize;
    let mut marks: Vec<usize> = vec![];
    for i in 0..flux.len() {
        let near = &flux[i.saturating_sub(3)..(i + 4).min(flux.len())];
        let is_peak = near.iter().all(|v| *v <= flux[i]);
        let mut around: Vec<f32> = flux[i.saturating_sub(12)..(i + 13).min(flux.len())].to_vec();
        around.sort_by(f32::total_cmp);
        let median = around[around.len() / 2];
        if is_peak && flux[i] > floor && flux[i] > lead * median + 0.02 * top {
            // The flux of frame i compares it with the one before.
            let from = (i * hop).saturating_sub(size);
            let at = refine(&x, from, (i * hop + size / 4).min(x.len()), sr);
            if marks.last().is_none_or(|m| at >= m + gap) {
                marks.push(at);
            }
        }
    }
    // Sound before the first hit belongs to a slice too.
    match marks.first().copied() {
        Some(m) if m > gap => marks.insert(0, 0),
        Some(_) => marks[0] = 0,
        None => marks.push(0),
    }
    marks
}

/// Increase of the log spectrum from frame to frame. Frame i starts at
/// `i·hop − size` (the signal is preceded by silence).
fn spectral_flux(x: &[f32], size: usize, hop: usize) -> Vec<f32> {
    let fft = Fft::new(size);
    let win = hann(size);
    let bins = size / 2;
    let mut last = vec![0.0f32; bins];
    let (mut re, mut im) = (vec![0.0; size], vec![0.0; size]);
    (0..(x.len() / hop + 2))
        .map(|f| {
            let start = (f * hop) as isize - size as isize;
            for i in 0..size {
                let k = start + i as isize;
                re[i] = if k >= 0 {
                    x.get(k as usize).copied().unwrap_or(0.0) * win[i]
                } else {
                    0.0
                };
            }
            im.fill(0.0);
            fft.forward(&mut re, &mut im);
            let mut sum = 0.0;
            for k in 1..bins {
                let m = (1.0 + 200.0 * re[k].hypot(im[k]) / size as f32).ln();
                sum += (m - last[k]).max(0.0);
                last[k] = m;
            }
            sum / bins as f32
        })
        .collect()
}

/// The sample where the level jumps most between `from` and `to`, moved back
/// to the quiet spot just before it.
fn refine(x: &[f32], from: usize, to: usize, sr: f32) -> usize {
    let step = ((sr * 0.0007) as usize).max(8);
    let level = |a: usize| {
        let b = (a + step).min(x.len());
        x[a.min(b)..b].iter().map(|v| v * v).sum::<f32>()
    };
    let loudest = (from..to).step_by(step).map(level).fold(1e-9, f32::max);
    let mut best = (0.0, from);
    let mut a = from;
    while a + step < to {
        let ratio = (level(a + step) + 0.001 * loudest) / (level(a) + 0.02 * loudest);
        // Prefer loud jumps over jumps out of near silence.
        let score = ratio * level(a + step).sqrt();
        if score > best.0 {
            best = (score, a + step);
        }
        a += step;
    }
    let at = best.1;
    let peak = x[at..(at + 4 * step).min(x.len())]
        .iter()
        .fold(0.0f32, |m, v| m.max(v.abs()));
    let onset = (at.saturating_sub(step)..(at + 4 * step).min(x.len()))
        .find(|i| x[*i].abs() > 0.15 * peak)
        .unwrap_or(at);
    // Back to the last zero crossing within a millisecond.
    let back = onset.saturating_sub((sr * 0.001) as usize);
    (back.max(1)..=onset)
        .rev()
        .find(|i| x[i - 1] * x[*i] <= 0.0)
        .unwrap_or(onset)
}

/// A loop region in the sustained part of a sample whose ends fit together.
/// `None` if nothing repeats well enough.
pub fn find_loop(s: &Sample) -> Option<(usize, usize)> {
    let x = mono(s);
    let n = x.len();
    if n < 2048 {
        return None;
    }
    let win = (s.sample_rate * 0.02) as usize;
    let win = win.clamp(128, n / 8);
    let rising: Vec<usize> = (1..n).filter(|i| x[i - 1] <= 0.0 && x[*i] > 0.0).collect();
    let within = |a: f32, b: f32| {
        let (a, b) = ((a * n as f32) as usize, (b * n as f32) as usize);
        rising
            .iter()
            .copied()
            .filter(move |i| *i >= a.max(win) && *i < b.min(n - win))
    };
    // Enough candidates to be thorough, few enough to be quick.
    let thin = |v: Vec<usize>, most: usize| {
        let step = v.len().div_ceil(most).max(1);
        v.into_iter().step_by(step).collect::<Vec<_>>()
    };
    let ends = thin(within(0.7, 0.92).collect(), 40);
    let starts = thin(within(0.2, 0.6).collect(), 600);
    let around = |c: usize| &x[c - win..c + win];
    let mut best = (0.0f32, None);
    for &e in &ends {
        let b = around(e);
        let eb: f32 = b.iter().map(|v| v * v).sum();
        for &a in &starts {
            let w = around(a);
            let (mut dot, mut ea) = (0.0f32, 0.0f32);
            for (p, q) in w.iter().zip(b) {
                dot += p * q;
                ea += p * p;
            }
            // Similar shape and similar loudness; longer loops win ties.
            let fit = 2.0 * dot / (ea + eb).max(1e-9);
            let score = fit + 0.01 * (e - a) as f32 / n as f32;
            if score > best.0 {
                best = (score, Some((a, e)));
            }
        }
    }
    best.1.filter(|_| best.0 > 0.8)
}

/// Keep only frames `from..to`; slices and loop move along.
pub fn trim(s: &mut Sample, from: usize, to: usize) {
    let to = to.min(s.len());
    let from = from.min(to);
    for c in &mut s.channels {
        c.truncate(to);
        c.drain(..from);
    }
    s.slices = s
        .slices
        .iter()
        .filter(|m| (from..to).contains(m))
        .map(|m| m - from)
        .collect();
    s.loop_points = s
        .loop_points
        .filter(|(a, b)| *a >= from && *b <= to)
        .map(|(a, b)| (a - from, b - from));
}

/// Remove what is quieter than `db` (relative to the peak) at both ends.
pub fn trim_silence(s: &mut Sample, db: f32) {
    let limit = s.peak() * 10f32.powf(db / 20.0);
    let loud = |i: &usize| s.channels.iter().any(|c| c[*i].abs() > limit);
    let n = s.len();
    if let (Some(a), Some(b)) = ((0..n).find(loud), (0..n).rev().find(loud)) {
        trim(s, a, b + 1);
    }
}

/// Scale so that the peak is at `db` below full scale. Silence stays silent.
pub fn normalize(s: &mut Sample, db: f32) {
    let peak = s.peak();
    if peak > 1e-9 && peak.is_finite() {
        let g = 10f32.powf(db / 20.0) / peak;
        s.channels.iter_mut().flatten().for_each(|v| *v *= g);
    }
}

/// Smooth fades at the start and end, lengths in frames.
pub fn fade(s: &mut Sample, fade_in: usize, fade_out: usize) {
    let n = s.len();
    let curve =
        |i: usize, len: usize| 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / len as f32).cos();
    for c in &mut s.channels {
        for i in 0..fade_in.min(n) {
            c[i] *= curve(i, fade_in);
        }
        for i in 0..fade_out.min(n) {
            c[n - 1 - i] *= curve(i, fade_out);
        }
    }
}

/// Play it backwards. Slices become the reversed slices, the loop is mirrored.
pub fn reverse(s: &mut Sample) {
    let n = s.len();
    s.channels.iter_mut().for_each(|c| c.reverse());
    s.loop_points = s.loop_points.map(|(a, b)| (n - b.min(n), n - a.min(n)));
    if !s.slices.is_empty() {
        let mut m: Vec<usize> = s
            .slices
            .iter()
            .filter(|m| **m > 0 && **m < n)
            .map(|m| n - m)
            .collect();
        m.push(0);
        m.sort();
        s.slices = m;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::sine;

    #[test]
    fn finds_a_loop_that_fits() {
        let sr = 44_100.0;
        // Two detuned partials that only line up now and then, decaying.
        let x: Vec<f32> = (0..88_200)
            .map(|i| {
                let t = i as f32 / sr;
                (-0.2 * t).exp()
                    * 0.4
                    * ((t * 1382.3).sin() + 0.5 * (t * 2790.0).sin())
                    * (t * 50.0).min(1.0)
            })
            .collect();
        let s = Sample::mono("x", sr, x);
        let (a, b) = find_loop(&s).unwrap();
        let c = s.left();
        let miss = (0..200).map(|i| (c[a + i] - c[b + i]).powi(2)).sum::<f32>()
            / (0..200).map(|i| c[a + i].powi(2)).sum::<f32>();
        println!("loop {a}..{b}, mismatch {miss:.4}");
        assert!(b - a > 5000 && miss < 0.05);
        let mut r = crate::Rng::new(1);
        let noise = Sample::mono("n", sr, (0..44_100).map(|_| r.bipolar()).collect());
        assert_eq!(find_loop(&noise), None);
    }

    #[test]
    fn edits_keep_marks_consistent() {
        let mut s = Sample::mono("x", 48_000.0, sine(480.0, 0.25, 48_000.0, 1000));
        s.slices = vec![0, 300, 700];
        s.loop_points = Some((400, 800));
        normalize(&mut s, 0.0);
        assert!((s.peak() - 1.0).abs() < 1e-3);
        trim(&mut s, 200, 900);
        assert_eq!(
            (s.len(), s.slices.clone(), s.loop_points),
            (700, vec![100, 500], Some((200, 600)))
        );
        reverse(&mut s);
        assert_eq!(
            (s.slices.clone(), s.loop_points),
            (vec![0, 200, 600], Some((100, 500)))
        );
        fade(&mut s, 50, 50);
        assert!(s.left()[0] == 0.0 && s.left()[699] == 0.0);
        let mut q = Sample::mono("q", 48_000.0, vec![0.0, 0.0, 0.5, 0.2, 0.0, 0.0, 0.0]);
        trim_silence(&mut q, -40.0);
        assert_eq!(q.left(), [0.5, 0.2]);
        let mut e = Sample::default();
        trim(&mut e, 0, 10);
        reverse(&mut e);
        fade(&mut e, 5, 5);
        normalize(&mut e, 0.0);
        trim_silence(&mut e, -60.0);
        assert!(detect_slices(&e, 0.5).is_empty() && find_loop(&e).is_none());
    }
}
