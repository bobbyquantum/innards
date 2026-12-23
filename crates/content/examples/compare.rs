//! What changed between two renders of the same music?
//!
//! `cargo run --release -p innards-content --example compare -- A.wav B.wav`
//! prints the level of the difference (a null test) and, for changes that
//! move phases, how far loudness and third-octave spectra differ.

use innards_content::report::lufs;
use innards_dsp::Sample;
use innards_dsp::testkit::spectrum;

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| (v * v) as f64).sum::<f64>() / x.len().max(1) as f64).sqrt() as f32
}

/// Power in third octaves from 50 Hz.
fn thirds(x: &[f32], sr: f32) -> Vec<f32> {
    let (mut out, size) = (vec![1e-12; 26], 8192);
    for part in x.chunks_exact(size) {
        let (bin, amp) = spectrum(part, sr);
        for (i, a) in amp.iter().enumerate().skip(1) {
            let band = (i as f32 * bin / 50.0).log2() * 3.0;
            if (0.0..26.0).contains(&band) {
                out[band as usize] += a * a;
            }
        }
    }
    out
}

/// Largest difference in dB among bands within `range` dB of the loudest.
fn spectral(a: &[f32], b: &[f32], sr: f32, range: f32) -> f32 {
    let (a, b) = (thirds(a, sr), thirds(b, sr));
    let top = a.iter().copied().fold(0.0, f32::max) * 10f32.powf(-range / 10.0);
    a.iter().zip(&b).filter(|(a, _)| **a > top).map(|(a, b)| (10.0 * (b / a).log10()).abs()).fold(0.0, f32::max)
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [a, b] = &args[..] else { return Err("usage: compare A.wav B.wav".into()) };
    let load = |p: &String| Sample::load_wav(std::path::Path::new(p));
    let (a, b) = (load(a)?, load(b)?);
    let sr = a.sample_rate;
    let n = a.len().min(b.len());
    if a.len() != b.len() {
        println!("lengths differ: {} and {} frames", a.len(), b.len());
    }
    let d: Vec<f32> = [(a.left(), b.left()), (a.right(), b.right())]
        .iter()
        .flat_map(|(a, b)| a[..n].iter().zip(&b[..n]).map(|(a, b)| a - b))
        .collect();
    let peak = d.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    println!("difference: rms {:.1} dBFS, peak {:.1} dBFS", db(rms(&d)), db(peak));
    println!(
        "loudness: {:.2} and {:.2} LUFS; third octaves of everything within {:.2} dB",
        lufs(a.left(), a.right(), sr),
        lufs(b.left(), b.right(), sr),
        spectral(&a.left()[..n], &b.left()[..n], sr, 60.0).max(spectral(&a.right()[..n], &b.right()[..n], sr, 60.0)),
    );
    let quarter = (0.25 * sr) as usize;
    let mut loud: Vec<(f32, f32)> = (0..n / quarter)
        .map(|k| (db(rms(&d[k * quarter..(k + 1) * quarter])), k as f32 * 0.25))
        .filter(|(level, _)| *level > -80.0)
        .collect();
    if let Some((level, first)) = loud.first().copied() {
        println!("above -80 dBFS in {} of {} quarter seconds, first at {first} s ({level:.1} dBFS); loudest:", loud.len(), n / quarter);
        loud.sort_by(|a, b| b.0.total_cmp(&a.0));
        loud.iter().take(12).for_each(|(level, at)| print!("  {at} s {level:.0}"));
        println!();
    }
    // Two seconds at a time, where something plays.
    let part = (2.0 * sr) as usize;
    let mut worst = [(0.0f32, 0usize); 2];
    let mut all = Vec::new();
    for at in (0..n.saturating_sub(part)).step_by(part) {
        let (x, y) = (&a.left()[at..at + part], &b.left()[at..at + part]);
        if rms(x) > 1e-3 {
            let (level, colour) = ((db(rms(y)) - db(rms(x))).abs(), spectral(x, y, sr, 40.0));
            for (w, v) in worst.iter_mut().zip([level, colour]) {
                *w = if v > w.0 { (v, at / sr as usize) } else { *w };
            }
            all.push(colour);
        }
    }
    all.sort_by(f32::total_cmp);
    println!(
        "per 2 s: level within {:.2} dB (at {} s), third octaves median {:.2} dB, worst {:.2} dB (at {} s)",
        worst[0].0,
        worst[0].1,
        all.get(all.len() / 2).copied().unwrap_or(0.0),
        worst[1].0,
        worst[1].1
    );
    Ok(())
}
