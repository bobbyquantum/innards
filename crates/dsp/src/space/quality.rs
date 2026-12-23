//! Reverb measurements: decay per band, echo density, modal peakiness,
//! stereo decorrelation. For tests and tools, not for the audio thread.

use crate::testkit::{rms, spectrum};

/// Two cascaded band-passes, about an octave wide.
pub fn band(x: &[f32], hz: f32, sr: f32) -> Vec<f32> {
    let w = std::f64::consts::TAU * hz as f64 / sr as f64;
    let alpha = w.sin() / (2.0 * 1.4);
    let a0 = 1.0 + alpha;
    let (b0, a1, a2) = (alpha / a0, -2.0 * w.cos() / a0, (1.0 - alpha) / a0);
    let mut out: Vec<f64> = x.iter().map(|v| *v as f64).collect();
    for _ in 0..2 {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for v in &mut out {
            let y = b0 * (*v - x2) - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, *v, y1, y);
            *v = y;
        }
    }
    out.iter().map(|v| *v as f32).collect()
}

/// Seconds to fall by 60 dB, from the slope of the backward-integrated
/// energy between -5 and -35 dB. NaN if it never falls that far.
pub fn rt60(ir: &[f32], sr: f32) -> f32 {
    let mut sum = 0.0f64;
    let mut curve: Vec<f64> = ir
        .iter()
        .rev()
        .map(|v| {
            sum += (*v as f64).powi(2);
            sum
        })
        .collect();
    curve.reverse();
    let db = |i: usize| 10.0 * (curve[i] / curve[0]).log10();
    let find = |level: f64| (0..curve.len()).find(|i| db(*i) < level);
    match (find(-5.0), find(-35.0)) {
        (Some(a), Some(b)) if b > a => {
            // Least squares over 200 points.
            let pts: Vec<(f64, f64)> = (0..200).map(|k| a + (b - a) * k / 199).map(|i| (i as f64 / sr as f64, db(i))).collect();
            let n = pts.len() as f64;
            let (mx, my) = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n);
            let slope = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / pts.iter().map(|p| (p.0 - mx).powi(2)).sum::<f64>();
            (-60.0 / slope) as f32
        }
        _ => f32::NAN,
    }
}

/// Decay time of the octave around `hz`.
pub fn band_rt60(ir: &[f32], hz: f32, sr: f32) -> f32 {
    rt60(&band(ir, hz, sr), sr)
}

/// Normalised echo density around `at` seconds (30 ms window): the share of
/// samples outside one standard deviation, relative to Gaussian noise. 0 is
/// a few echoes, 1 is a fully diffuse tail.
pub fn echo_density(ir: &[f32], at: f32, sr: f32) -> f32 {
    let half = (0.015 * sr) as usize;
    let mid = (at * sr) as usize;
    let w = &ir[mid.saturating_sub(half)..(mid + half).min(ir.len())];
    let s = rms(w);
    w.iter().filter(|v| v.abs() > s).count() as f32 / w.len() as f32 / 0.317_3
}

/// First time the echo density reaches 0.9, in seconds after the first
/// sound.
pub fn mixing_time(ir: &[f32], sr: f32) -> f32 {
    let top = ir.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let start = ir.iter().position(|v| v.abs() > 0.01 * top).unwrap_or(0) as f32 / sr;
    let n = (ir.len() as f32 / sr / 0.005) as usize;
    (3..n).map(|i| i as f32 * 0.005).find(|t| echo_density(ir, start + t, sr) > 0.9).unwrap_or(f32::INFINITY)
}

/// How far the strongest partial between 200 Hz and 6 kHz stands above its
/// surroundings, in dB. Decaying noise scores about 11; ringing scores more.
pub fn peakiness(x: &[f32], sr: f32) -> f32 {
    let (bin, amp) = spectrum(x, sr);
    let (lo, hi) = ((200.0 / bin) as usize, (6000.0 / bin) as usize);
    let half = 60;
    (lo.max(half)..hi)
        .map(|i| 20.0 * (amp[i] / rms(&amp[i - half..i + half])).log10())
        .fold(0.0, f32::max)
}

/// -1..1.
pub fn correlation(l: &[f32], r: &[f32]) -> f32 {
    let dot: f64 = l.iter().zip(r).map(|(a, b)| (*a * *b) as f64).sum();
    (dot / (l.len() as f64 * rms(l) as f64 * rms(r) as f64).max(1e-30)) as f32
}

/// Largest departure (dB) of the level in 100 ms steps from a straight
/// decay: slow pumping, beating or double slopes show up here.
pub fn unevenness(x: &[f32], sr: f32) -> f32 {
    let step = (0.1 * sr) as usize;
    let lv: Vec<f32> = x.chunks_exact(step).map(|c| 20.0 * rms(c).max(1e-12).log10()).collect();
    let n = lv.len() as f32;
    let (mx, my) = ((n - 1.0) / 2.0, lv.iter().sum::<f32>() / n);
    let (mut a, mut b) = (0.0, 0.0);
    for (i, v) in lv.iter().enumerate() {
        a += (i as f32 - mx) * (v - my);
        b += (i as f32 - mx).powi(2);
    }
    let s = a / b.max(1e-9);
    lv.iter().enumerate().fold(0.0, |m, (i, v)| m.max((v - my - s * (i as f32 - mx)).abs()))
}
