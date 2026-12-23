//! What a sample is like, in numbers.

use innards_dsp::fft::{Fft, hann};
use innards_dsp::{Sample, testkit};

use super::offline::{Filter, SR, filter, frames};

/// Band edges in Hz: sub, bass, low mids, mids, presence, highs, air.
pub const EDGES: [f32; 8] = [20.0, 60.0, 150.0, 500.0, 2000.0, 5000.0, 10_000.0, 20_000.0];

#[derive(Clone, Debug)]
pub struct Facts {
    pub seconds: f32,
    pub peak_db: f32,
    /// Loudest 100 ms, roughly as the ear weighs it, dB.
    pub loud_db: f32,
    /// Centre of gravity of the spectrum, Hz.
    pub centroid: f32,
    /// Strongest component below 1 kHz.
    pub lowest: f32,
    /// Seconds until it has fallen by 40 dB for good.
    pub fall: f32,
    /// Seconds until it first comes within 40 dB of its peak.
    pub onset: f32,
    /// Share of the energy in each band, dB.
    pub bands: [f32; 7],
    pub dc: f32,
    /// Level of the last millisecond against the peak, dB.
    pub end_db: f32,
}

pub fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

pub fn mono(s: &Sample) -> Vec<f32> {
    s.left().iter().zip(s.right()).map(|(a, b)| 0.5 * (a + b)).collect()
}

/// Power spectrum of the whole signal: (Hz per bin, power).
pub fn power(x: &[f32]) -> (f32, Vec<f32>) {
    let n = 8192;
    let (fft, win) = (Fft::new(n), hann(n));
    let mut acc = vec![0.0f32; n / 2];
    let mut from = 0;
    while from < x.len().max(1) {
        // Start with half a window of silence, so the attack counts.
        let get = |i: usize| (i + from).checked_sub(n / 2).and_then(|k| x.get(k)).copied().unwrap_or(0.0);
        let mut re: Vec<f32> = (0..n).map(|i| get(i) * win[i]).collect();
        let mut im = vec![0.0; n];
        fft.forward(&mut re, &mut im);
        for (a, (r, i)) in acc.iter_mut().zip(re.iter().zip(&im)) {
            *a += r * r + i * i;
        }
        from += n / 2;
    }
    (SR / n as f32, acc)
}

/// Loudest 100 ms, roughly as the ear weighs it, dB.
pub fn loudness(x: &[f32]) -> f32 {
    let mut k = x.to_vec();
    filter(&mut k, Filter::High, 60.0, 0.6);
    filter(&mut k, Filter::HighShelf(4.0), 1700.0, 0.7);
    let e: Vec<f32> = k.chunks(frames(0.025)).map(|c| c.iter().map(|v| v * v).sum()).collect();
    let most = (0..e.len()).map(|i| e[i..(i + 4).min(e.len())].iter().sum::<f32>()).fold(0.0f32, f32::max);
    10.0 * (most / frames(0.1) as f32).max(1e-12).log10()
}

pub fn facts(s: &Sample) -> Facts {
    let x = mono(s);
    let peak = s.peak().max(1e-9);
    let (bin, p) = power(&x);
    let hz = |i: usize| i as f32 * bin;
    let total: f32 = p.iter().sum::<f32>().max(1e-20);
    let share = |lo: f32, hi: f32| p.iter().enumerate().filter(|(i, _)| (lo..hi).contains(&hz(*i))).map(|v| v.1).sum::<f32>() / total;
    // The centroid of amplitudes is closer to what "bright" means.
    let (num, den) = p.iter().enumerate().skip(2).fold((0.0f32, 1e-12f32), |(n, d), (i, v)| (n + hz(i) * v.sqrt(), d + v.sqrt()));
    let low = (2..(1000.0 / bin) as usize).max_by(|a, b| p[*a].total_cmp(&p[*b])).unwrap_or(0);
    let level = |i: usize| s.left()[i].abs().max(s.right()[i].abs());
    let n = s.len();
    let above = |i: &usize| level(*i) > 0.01 * peak;
    Facts {
        seconds: s.seconds(),
        peak_db: db(peak),
        loud_db: loudness(&x),
        centroid: num / den,
        lowest: hz(low),
        fall: (0..n).rev().find(above).unwrap_or(0) as f32 / SR,
        onset: (0..n).find(above).unwrap_or(n) as f32 / SR,
        bands: std::array::from_fn(|b| 10.0 * share(EDGES[b], EDGES[b + 1]).max(1e-9).log10()),
        dc: x.iter().sum::<f32>() / n.max(1) as f32,
        end_db: db(testkit::peak(&x[n.saturating_sub(48)..]) / peak),
    }
}

/// One line of the table printed by `cargo run --example samples`.
pub fn line(name: &str, f: &Facts) -> String {
    let bands: Vec<String> = f.bands.iter().map(|b| format!("{:>4.0}", b.max(-99.0))).collect();
    format!(
        "{name:<34} {:>6.2}s fall {:>5.2} pk {:>5.1} loud {:>6.1} cent {:>6.0} low {:>4.0} | {}",
        f.seconds,
        f.fall,
        f.peak_db,
        f.loud_db,
        f.centroid,
        f.lowest,
        bands.join(" ")
    )
}
