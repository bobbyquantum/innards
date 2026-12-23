//! Listening without ears: numbers and pictures of a finished render.

use std::fmt::Write;
use std::path::Path;

use innards_dsp::fft::{Fft, hann};
use innards_song::{Project, Rendered};

/// Third-octave-ish regions people mix by.
pub const BANDS: [(&str, f32, f32); 7] = [
    ("sub", 20.0, 60.0),
    ("bass", 60.0, 150.0),
    ("lowmid", 150.0, 500.0),
    ("mid", 500.0, 2000.0),
    ("pres", 2000.0, 5000.0),
    ("high", 5000.0, 10_000.0),
    ("air", 10_000.0, 20_000.0),
];

/// Average band levels of finished, balanced masters, in dB relative to
/// the total: a rough target with a tolerance of about ±5 dB.
pub const TYPICAL: [f32; 7] = [-8.0, -4.5, -7.0, -10.5, -16.0, -20.0, -25.0];

fn db(x: f64) -> f32 {
    (10.0 * x.max(1e-20).log10()) as f32
}

/// K-weighted energy per 100 ms, both channels summed.
fn k_energy(l: &[f32], r: &[f32], sr: f32) -> Vec<f64> {
    let hop = (sr / 10.0) as usize;
    let mut out = vec![0.0f64; l.len().div_ceil(hop)];
    for ch in [l, r] {
        let mut shelf = Biquad::shelf(sr as f64);
        let mut hp = Biquad::highpass(sr as f64);
        for (i, x) in ch.iter().enumerate() {
            let y = hp.run(shelf.run(*x as f64));
            out[i / hop] += y * y / hop as f64;
        }
    }
    out
}

struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    /// The two stages of ITU-R BS.1770, for any sample rate.
    fn shelf(sr: f64) -> Self {
        let (f, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
        let k = (std::f64::consts::PI * f / sr).tan();
        let vh = 10f64.powf(g / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        Self {
            b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
            a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
            z: [0.0; 2],
        }
    }
    fn highpass(sr: f64) -> Self {
        let (f, q) = (38.13547087602444, 0.5003270373238773);
        let k = (std::f64::consts::PI * f / sr).tan();
        let a0 = 1.0 + k / q + k * k;
        Self { b: [1.0, -2.0, 1.0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0], z: [0.0; 2] }
    }
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Integrated loudness (gated, LUFS).
pub fn lufs(l: &[f32], r: &[f32], sr: f32) -> f32 {
    let e = k_energy(l, r, sr);
    let blocks: Vec<f64> = e.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let gate = |x: f64| -0.691 + 10.0 * x.max(1e-20).log10();
    let loud: Vec<f64> = blocks.iter().copied().filter(|x| gate(*x) > -70.0).collect();
    let rel = gate(mean(&loud)) - 10.0;
    let kept: Vec<f64> = loud.into_iter().filter(|x| gate(*x) > rel).collect();
    if kept.is_empty() { -99.0 } else { gate(mean(&kept)) as f32 }
}

/// Average power spectrum of the mid signal, 4096-point frames.
fn spectrum(x: &[f32]) -> Vec<f64> {
    const N: usize = 4096;
    let (fft, win) = (Fft::new(N), hann(N));
    let mut acc = vec![0.0f64; N / 2];
    let mut frames = 0;
    let mut at = 0;
    while at + N <= x.len() {
        let mut re: Vec<f32> = x[at..at + N].iter().zip(&win).map(|(a, b)| a * b).collect();
        let mut im = vec![0.0; N];
        fft.forward(&mut re, &mut im);
        for (a, (r, i)) in acc.iter_mut().zip(re.iter().zip(&im)) {
            *a += (r * r + i * i) as f64;
        }
        frames += 1;
        at += N;
    }
    let k = 8.0 / 3.0 / (N as f64 * N as f64 / 2.0) / frames.max(1) as f64;
    acc.iter_mut().for_each(|a| *a *= k);
    acc
}

/// Level in each of [`BANDS`], dB.
pub fn bands(x: &[f32], sr: f32) -> [f32; 7] {
    let s = spectrum(x);
    let hz = sr / 4096.0;
    BANDS.map(|(_, lo, hi)| db(s.iter().enumerate().filter(|(i, _)| (lo..hi).contains(&(*i as f32 * hz))).map(|x| x.1).sum()))
}

fn mid(l: &[f32], r: &[f32]) -> Vec<f32> {
    l.iter().zip(r).map(|(a, b)| (a + b) * 0.5).collect()
}

/// Correlation of left and right: 1 mono, 0 wide, below 0 cancels in mono.
pub fn correlation(l: &[f32], r: &[f32]) -> f32 {
    let (mut lr, mut ll, mut rr) = (0.0f64, 1e-12, 1e-12);
    for (a, b) in l.iter().zip(r) {
        lr += (*a * *b) as f64;
        ll += (*a * *a) as f64;
        rr += (*b * *b) as f64;
    }
    (lr / (ll * rr).sqrt()) as f32
}

/// Everything worth knowing about a mix, as text. Per marker section:
/// loudness, balance and (if rendered with stems) who is how loud.
pub fn describe(p: &Project, r: &Rendered) -> String {
    let (l, rr, sr) = (&r.left[..], &r.right[..], r.sample_rate);
    let mut o = String::new();
    let peak = l.iter().chain(rr).fold(0.0f32, |m, x| m.max(x.abs()));
    let clipped = l.iter().chain(rr).filter(|x| x.abs() >= 0.9999).count();
    let rms = (l.iter().chain(rr).map(|x| (x * x) as f64).sum::<f64>() / (2 * l.len()).max(1) as f64).sqrt();
    let _ = writeln!(
        o,
        "{}: {:.0} s, {:.1} LUFS, peak {:.1} dB, crest {:.1} dB, correlation {:.2}, {} samples at full scale, rendered at {:.0}× real time",
        p.name,
        r.seconds(),
        lufs(l, rr, sr),
        20.0 * peak.max(1e-9).log10(),
        20.0 * (peak as f64 / rms.max(1e-9)).log10(),
        correlation(l, rr),
        clipped,
        r.seconds() / r.took.max(1e-6)
    );
    for (id, e) in &r.errors {
        let _ = writeln!(o, "✗ device {id}: {e}");
    }
    let total = bands(&mid(l, rr), sr);
    let sum = db(total.iter().map(|x| 10f64.powf(*x as f64 / 10.0)).sum());
    let _ = write!(o, "{:<14}", "balance");
    for (b, x) in BANDS.iter().zip(total) {
        let _ = write!(o, "{:>8}", format!("{} {:.0}", b.0, x - sum));
    }
    let _ = write!(o, "\n{:<14}", "vs typical");
    for (t, x) in TYPICAL.iter().zip(total) {
        let _ = write!(o, "{:>8}", format!("{:+.0}", x - sum - t));
    }
    let side: Vec<f32> = l.iter().zip(rr).map(|(a, b)| (a - b) * 0.5).collect();
    let low = bands(&side, sr);
    let _ = writeln!(o, "\nside below 150 Hz: {:.0} dB under mid", total[1] - low[1]);

    // Sections between markers.
    let map = p.tempo_map();
    let mut cuts: Vec<(f64, String)> = p.markers.iter().map(|m| (map.seconds(m.tick as f64), m.name.clone())).collect();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    if cuts.first().is_none_or(|c| c.0 > 0.01) {
        cuts.insert(0, (0.0, "start".into()));
    }
    cuts.push((r.seconds() as f64, String::new()));
    let _ = write!(o, "\n{:<14}{:>7}{:>7}{:>6}  ", "section", "from s", "LUFS", "corr");
    let _ = writeln!(o, "{}", BANDS.map(|b| format!("{:>7}", b.0)).concat());
    let range = |a: f64, b: f64, n: usize| ((a * sr as f64) as usize).min(n)..((b * sr as f64) as usize).min(n);
    for w in cuts.windows(2) {
        let s = range(w[0].0, w[1].0, l.len());
        if s.len() < 8192 {
            continue;
        }
        let (a, b) = (&l[s.clone()], &rr[s]);
        let _ = write!(o, "{:<14}{:>7.1}{:>7.1}{:>6.2}  ", w[0].1, w[0].0, lufs(a, b, sr), correlation(a, b));
        let _ = writeln!(o, "{}", bands(&mid(a, b), sr).map(|x| format!("{x:>7.0}")).concat());
    }
    if !r.stems.is_empty() {
        let _ = write!(o, "\nloudness per track (LUFS, post fader)\n{:<16}", "");
        for w in &cuts[..cuts.len() - 1] {
            let _ = write!(o, "{:>10}", w.1.chars().take(9).collect::<String>());
        }
        let _ = writeln!(o, "   strongest band");
        for (id, sl, srr) in &r.stems {
            let _ = write!(o, "{:<16}", p.track(*id).map_or("", |t| &t.name));
            for w in cuts.windows(2) {
                let s = range(w[0].0, w[1].0, sl.len());
                let x = if s.len() < 24_000 { -99.0 } else { lufs(&sl[s.clone()], &srr[s], sr) };
                let _ = if x < -70.0 { write!(o, "{:>10}", "·") } else { write!(o, "{x:>10.1}") };
            }
            let b = bands(&mid(sl, srr), sr);
            let top = (0..7).max_by(|i, j| b[*i].total_cmp(&b[*j])).unwrap_or(0);
            let _ = writeln!(o, "   {}", BANDS[top].0);
        }
    }
    o
}

/// Log-frequency spectrogram (20 Hz … 20 kHz, 90 dB) with loudness on top
/// and lines at the markers.
pub fn spectrogram(p: &Project, r: &Rendered, path: &Path) -> Result<(), String> {
    const N: usize = 8192;
    let (w, h, top) = (1600usize, 560usize, 80usize);
    let x = mid(&r.left, &r.right);
    let (fft, win) = (Fft::new(N), hann(N));
    let mut img = vec![0u8; w * h * 3];
    let mut put = |x: usize, y: usize, c: [u8; 3]| img[(y * w + x) * 3..][..3].copy_from_slice(&c);
    let hz = r.sample_rate / N as f32;
    for col in 0..w {
        let center = col * x.len() / w;
        let from = center.saturating_sub(N / 2);
        let mut re: Vec<f32> = (0..N).map(|i| x.get(from + i).copied().unwrap_or(0.0) * win[i]).collect();
        let mut im = vec![0.0; N];
        fft.forward(&mut re, &mut im);
        for y in 0..h - top {
            let t = 1.0 - y as f32 / (h - top) as f32;
            let f = |t: f32| 20.0 * 1000f32.powf(t) / hz;
            let (a, b) = (f(t) as usize, (f(t + 1.0 / (h - top) as f32) as usize + 1).min(N / 2));
            let m = (a..b.max(a + 1)).map(|k| re[k.min(N / 2)].powi(2) + im[k.min(N / 2)].powi(2)).fold(0.0, f32::max);
            let level = 10.0 * (m * 4.0 / (N as f32 / 2.0).powi(2)).max(1e-20).log10();
            put(col, top + y, heat(((level + 90.0) / 85.0).clamp(0.0, 1.0)));
        }
        let end = ((col + 1) * x.len() / w).max(center + 1).min(x.len());
        let pk = x[center..end].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let bar = (pk * (top - 4) as f32) as usize;
        for y in 0..bar.min(top - 4) {
            put(col, top - 3 - y, [227, 236, 242]);
        }
    }
    let map = p.tempo_map();
    for m in &p.markers {
        let col = (map.seconds(m.tick as f64) / r.seconds() as f64 * w as f64) as usize;
        for y in (0..h).step_by(2).filter(|_| col < w) {
            put(col, y, [255, 90, 60]);
        }
    }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    let mut out = e.write_header().map_err(|e| e.to_string())?;
    out.write_image_data(&img).map_err(|e| e.to_string())
}

fn heat(t: f32) -> [u8; 3] {
    const STOPS: [[f32; 3]; 5] = [[7., 10., 15.], [40., 30., 90.], [190., 45., 95.], [255., 130., 60.], [255., 250., 220.]];
    let x = t * 4.0;
    let i = (x as usize).min(3);
    std::array::from_fn(|c| (STOPS[i][c] + (STOPS[i + 1][c] - STOPS[i][c]) * (x - i as f32)) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loudness_of_a_reference_tone() {
        // BS.1770: a 997 Hz sine at full scale in one channel is −3.01 LUFS.
        let x: Vec<f32> = (0..480_000).map(|i| (std::f32::consts::TAU * 997.0 * i as f32 / 48_000.0).sin()).collect();
        let l = lufs(&x, &vec![0.0; x.len()], 48_000.0);
        assert!((l + 3.01).abs() < 0.05, "{l}");
        let b = bands(&x, 48_000.0);
        assert!((b[3] + 3.01).abs() < 0.3, "{b:?}");
    }
}
