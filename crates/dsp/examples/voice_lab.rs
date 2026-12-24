//! A phonetics lab for the singers: the figures by which people describe
//! voices, taken from the sound alone, next to what is published for people.
//!
//! `cargo run --release -p innards-dsp --example voice_lab -- [voice …] [port=value …]`
//!
//! Published values, for orientation: jitter 0.2–1 %, shimmer 0.15–0.4 dB,
//! harmonics to noise 15–25 dB (breathy 8–15) in held vowels; H1−H2 falls by
//! 3–8 dB from soft to loud, and energy above 1 kHz grows about 1.5 times as
//! fast as level; vibrato 5–6.5 Hz, ±0.3–1 semitone, starting 0.2–0.6 s into
//! a note, its rate uneven by 5–10 %; voice onset b, d, g 0–25 ms, p, t, k
//! 40–90 ms; formants cross from a stop in 20–60 ms, from r and w in
//! 80–150 ms; the envelope of words moves most at 2–8 Hz.

use innards_dsp::singer::{PRESETS, Preset, SIGNS, sing_with, split_line};
use innards_dsp::testkit::{pitch, rms, spectrum};

const SR: f32 = 48_000.0;
const TAKES: u64 = 6;
/// Lowest and highest Hz.
type Band = (f32, f32);

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

fn cut(x: &[f32], from: f64, to: f64) -> &[f32] {
    let at = |t: f64| ((t * SR as f64) as usize).min(x.len());
    &x[at(from)..at(to)]
}

fn energy(x: &[f32], (lo, hi): Band) -> f32 {
    let mut sum = 1e-12;
    for w in x.windows(4096).step_by(2048) {
        let (bin, s) = spectrum(w, SR);
        sum += s.iter().enumerate().filter(|(i, _)| (lo..hi).contains(&(*i as f32 * bin))).map(|(_, v)| v * v).sum::<f32>();
    }
    sum
}

fn mean(x: &[f32]) -> f32 {
    x.iter().sum::<f32>() / x.len().max(1) as f32
}

fn deviation(x: &[f32]) -> f32 {
    let m = mean(x);
    (x.iter().map(|v| (v - m).powi(2)).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn hz(note: f32) -> f32 {
    440.0 * 2f32.powf((note - 69.0) / 12.0)
}

/// Period by period, as a phonetician's program does it: each period is laid
/// over the next one, and where it fits best is how long it was.
struct Cycles {
    /// Mean difference between neighbouring periods, percent.
    jitter: f32,
    /// The same of their size, dB.
    shimmer: f32,
    /// Harmonics to noise, dB.
    clear: f32,
}

fn cycles(x: &[f32], f0: f32) -> Cycles {
    let t0 = (SR / f0) as usize;
    let (mut at, mut length, mut size, mut fit) = (0, Vec::new(), Vec::new(), Vec::new());
    while at + 3 * t0 < x.len() {
        let a = &x[at..at + t0];
        let like = |lag: usize| {
            let b = &x[at + lag..at + lag + t0];
            let (ab, aa, bb) = a.iter().zip(b).fold((0.0, 1e-12, 1e-12), |s, (p, q)| (s.0 + p * q, s.1 + p * p, s.2 + q * q));
            ab / (aa * bb).sqrt()
        };
        let (lo, hi) = (t0 * 4 / 5, t0 * 5 / 4);
        let best = (lo..=hi).max_by(|a, b| like(*a).total_cmp(&like(*b))).unwrap_or(t0);
        let (l, m, r) = (like(best - 1), like(best), like(best + 1));
        let bend = l - 2.0 * m + r;
        length.push(best as f32 + if bend < 0.0 { 0.5 * (l - r) / bend } else { 0.0 });
        size.push(db(a.iter().fold(0.0f32, |s, v| s.max(v.abs()))));
        fit.push(m.clamp(0.0, 0.99999));
        at += best;
    }
    let step = |v: &[f32]| mean(&v.windows(2).map(|w| (w[1] - w[0]).abs()).collect::<Vec<_>>());
    let r = mean(&fit);
    Cycles { jitter: 100.0 * step(&length) / mean(&length), shimmer: step(&size), clear: 10.0 * (r / (1.0 - r)).log10() }
}

/// Sung pitch in semitones around `note`, a value every 5 ms.
fn track(x: &[f32], note: f32) -> Vec<f32> {
    let f = hz(note);
    let n = (3.2 * SR / f) as usize;
    x.windows(n.max(700)).step_by(240).map(|w| 12.0 * (pitch(w, SR, 0.68 * f, 1.6 * f).max(1.0) / f).log2()).collect()
}

struct Vibrato {
    rate: f32,
    depth: f32,
    /// Unevenness of rate and depth, percent.
    uneven: [f32; 2],
    /// Seconds until it has half its depth.
    from: f32,
}

fn vibrato(p: &[f32]) -> Option<Vibrato> {
    // Without the slow wandering underneath.
    let flat: Vec<f32> = (0..p.len()).map(|i| p[i] - mean(&p[i.saturating_sub(20)..(i + 20).min(p.len())])).collect();
    let mut turn: Vec<(usize, f32)> = Vec::new();
    for i in 3..flat.len() - 3 {
        let near = &flat[i - 3..=i + 3];
        let top = near.iter().all(|v| *v <= flat[i]) && flat[i] > 0.0;
        let low = near.iter().all(|v| *v >= flat[i]) && flat[i] < 0.0;
        if (top || low) && turn.last().is_none_or(|t| (t.1 > 0.0) != (flat[i] > 0.0)) {
            turn.push((i, flat[i]));
        }
    }
    let late: Vec<_> = turn.iter().filter(|t| t.0 > flat.len() / 2).collect();
    if late.len() < 5 {
        return None;
    }
    let half: Vec<f32> = late.windows(2).map(|w| (w[1].0 - w[0].0) as f32 * 0.005).collect();
    let depth: Vec<f32> = late.iter().map(|t| t.1.abs()).collect();
    let (h, d) = (mean(&half), mean(&depth));
    // The first swing that is followed by others of its kind.
    let from = turn.windows(3).find(|w| w.iter().all(|t| t.1.abs() > 0.5 * d)).map_or(0.0, |w| w[0].0 as f32 * 0.005);
    Some(Vibrato { rate: 0.5 / h, depth: d, uneven: [100.0 * deviation(&half) / h, 100.0 * deviation(&depth) / d], from })
}

fn held(who: &Preset, note: f32, vel: f32, secs: f64, ports: &[(&str, f32)], take: u64) -> Vec<f32> {
    let mut p = vec![("velocity", vel)];
    p.extend(ports);
    let x = sing_with(&[(0.3, secs, note, "[AA]")], who, SR, &p, take);
    cut(&x, 0.3, 0.3 + secs).to_vec()
}

fn voice(who: &Preset, ports: &[(&str, f32)]) {
    let middle = (who.range.0 as f32 + who.range.1 as f32) / 2.0;
    println!("\n{}: {}", who.name, who.blurb);

    println!("  held ah       level   H1-H2  >1k/<1k   HNR  jitter  shimmer");
    let still: Vec<(&str, f32)> = ports.iter().copied().chain([("vibrato", 0.0)]).collect();
    for (what, note) in [("low", who.range.0 as f32 + 2.0), ("middle", middle), ("high", who.range.1 as f32 - 1.0)] {
        for vel in [0.3, 0.6, 1.0] {
            if what != "middle" && vel != 0.6 {
                continue;
            }
            let f = hz(note);
            let mut m = [0.0; 6];
            // The mean of some takes: a mouth never stands twice the same.
            for take in 1..=TAKES {
                let x = held(who, note, vel, 1.6, &still, take);
                let x = cut(&x, 0.6, 1.5);
                let near = |h: f32| 10.0 * energy(x, ((h - 0.3) * f, (h + 0.3) * f)).log10();
                let tilt = 10.0 * (energy(x, (1000.0, 5000.0)) / energy(x, (50.0, 1000.0))).log10();
                let c = cycles(x, f);
                for (m, v) in m.iter_mut().zip([db(rms(x)), near(1.0) - near(2.0), tilt, c.clear, c.jitter, c.shimmer]) {
                    *m += v / TAKES as f32;
                }
            }
            let [level, first, tilt, clear, jitter, shimmer] = m;
            println!("  {what:6} v{vel:.1}  {level:6.1}  {first:6.1}  {tilt:7.1}  {clear:5.1}  {jitter:5.2}%  {shimmer:5.2} dB");
        }
    }

    let x = held(who, middle, 0.8, 3.5, ports, 1);
    let p = track(&x, middle);
    if let Some(v) = vibrato(&p).filter(|v| v.uneven[0] < 50.0) {
        println!(
            "  vibrato {:.1} Hz, ±{:.2} semitones, from {:.2} s, uneven {:.0}% in time {:.0}% in depth",
            v.rate, v.depth, v.from, v.uneven[0], v.uneven[1]
        );
    }
    let level: Vec<f32> = x.chunks(4800).map(|c| db(rms(c))).collect();
    println!("  level along a note of 3.5 s: {}", level.iter().step_by(3).map(|l| format!("{l:.1}")).collect::<Vec<_>>().join(" "));

    // The first moments of a note, and how it goes.
    let x = sing_with(&[(0.3, 0.9, middle, "[AA]")], who, SR, ports, 1);
    let p: Vec<f32> = track(cut(&x, 0.29, 1.35), middle);
    let at = |t: f32| p.get((t / 0.005) as usize).copied().unwrap_or(0.0);
    println!("  pitch at 20 60 120 200 ms: {:+.2} {:+.2} {:+.2} {:+.2}; around the end: {:+.2} {:+.2} {:+.2}", at(0.02), at(0.06), at(0.12), at(0.2), at(0.85), at(0.92), at(0.97));
    let loud: Vec<f32> = x.chunks(240).map(|c| db(rms(c))).collect();
    let full = loud.iter().copied().fold(-99.0, f32::max);
    let when = |from: usize, under: f32| loud[from..].iter().position(|l| *l < full - under).map_or(0.0, |i| (from + i) as f32 * 5.0 - 1200.0);
    println!("  dies away: -6 dB {:+.0} ms, -20 dB {:+.0} ms, -40 dB {:+.0} ms from the end of the note", when(200, 6.0), when(200, 20.0), when(200, 40.0));

    // A leap up and one down.
    for leap in [2.0, 7.0, -5.0] {
        let x = sing_with(&[(0.3, 0.6, middle, "[AA]"), (0.9, 0.6, middle + leap, "-")], who, SR, &still, 1);
        let p: Vec<f32> = track(cut(&x, 0.7, 1.4), middle).iter().map(|v| v / leap).collect();
        let pass = |v: f32| p.iter().skip(20).position(|x| *x > v).unwrap_or(0) as f32 * 5.0;
        let most = p[40..120].iter().copied().fold(0.0, f32::max);
        println!("  leap {leap:+.0}: 10-90% in {:.0} ms, half way at {:+.0} ms, overshoot {:.0}%", pass(0.9) - pass(0.1), pass(0.5) - 100.0 + 7.0, 100.0 * (most - 1.0));
    }

    song(who, middle, ports);
    ways(who, middle, ports);
}

/// The same word in every way it can be marked, between two plain ones.
fn ways(who: &Preset, note: f32, ports: &[(&str, f32)]) {
    println!("  one word        level   H1-H2  >1k/<1k   HNR   pitch at 30, 100, 300, 600, 830, 900 ms");
    let plain = [("", "", "as written")];
    for (before, after, name) in plain.into_iter().chain(SIGNS.iter().map(|s| (s.before, s.after, s.name))) {
        let word = format!("{before}love{after}");
        let x = sing_with(&[(0.4, 0.4, note - 2.0, "my"), (0.8, 0.9, note, &word), (2.2, 0.4, note, "is")], who, SR, ports, 1);
        let f = hz(note);
        let y = cut(&x, 1.15, 1.45);
        let near = |h: f32| 10.0 * energy(y, ((h - 0.4) * f, (h + 0.4) * f)).log10();
        let tilt = 10.0 * (energy(y, (1000.0, 5000.0)) / energy(y, (50.0, 1000.0))).log10();
        let p = track(cut(&x, 0.79, 1.85), note);
        let at = |t: f32| p.get((t / 0.005) as usize).copied().unwrap_or(0.0);
        let bends = [0.03, 0.1, 0.3, 0.6, 0.83, 0.9].map(|t| format!("{:+.1}", at(t))).join(" ");
        println!("  {name:12}  {:6.1}  {:6.1}  {tilt:7.1}  {:5.1}   {bends}", db(rms(y)), near(1.0) - near(2.0), cycles(y, f).clear);
    }
}

/// Whole lines: how even they are, their long-term spectrum and rhythm.
fn song(who: &Preset, middle: f32, ports: &[(&str, f32)]) {
    let tune = [-2.0, 0.0, 2.0, 2.0, 5.0, 3.0, 2.0, 0.0, 2.0, 0.0];
    let mut all = Vec::new();
    let (mut spread, mut arch) = (Vec::new(), [0.0; 3]);
    let lines = ["the river runs down to the open sea", "every morning brings another chance", "nobody knows the way back home", "take my hand and show me how to fly"];
    for l in lines {
        let w = split_line(l);
        let n = w.len();
        let notes: Vec<(f64, f64, f32, &str)> =
            w.iter().enumerate().map(|(i, s)| (0.4 * (i + 1) as f64, 0.4, middle + tune[i % 10], s.as_str())).collect();
        let x = sing_with(&notes, who, SR, ports, 1);
        let level: Vec<f32> = notes.iter().map(|n| db(rms(cut(&x, n.0 + 0.05, n.0 + 0.25)))).collect();
        spread.push(deviation(&level));
        for (k, a) in arch.iter_mut().enumerate() {
            *a += mean(&level[k * n / 3..(k + 1) * n / 3]) / lines.len() as f32;
        }
        all.extend(x);
    }
    let bands = [(50.0, 200.0), (200.0, 500.0), (500.0, 1000.0), (1000.0, 2000.0), (2000.0, 4000.0), (4000.0, 8000.0), (8000.0, 16_000.0)];
    let e: Vec<f32> = bands.iter().map(|b| 10.0 * energy(&all, *b).log10()).collect();
    let sum = 10.0 * energy(&all, (50.0, 16_000.0)).log10();
    println!("  words: octaves from 100 Hz {} dB", e.iter().map(|v| format!("{:.0}", v - sum)).collect::<Vec<_>>().join(" "));
    println!("  notes differ by {:.1} dB; thirds of a line {:+.1} {:+.1} {:+.1} dB", mean(&spread), arch[0] - arch[1], 0.0, arch[2] - arch[1]);
    // Modulation spectrum of the envelope.
    let env: Vec<f32> = all.chunks(480).map(rms).collect();
    let m = mean(&env);
    let at = |f: f32| {
        let (mut a, mut b) = (0.0, 0.0);
        for (i, e) in env.iter().enumerate() {
            let p = std::f32::consts::TAU * f * i as f32 * 0.01;
            a += (e - m) * p.cos();
            b += (e - m) * p.sin();
        }
        (a * a + b * b).sqrt() * 2.0 / env.len() as f32 / m
    };
    let around = |c: f32| (0..24).map(|i| at(c * 2f32.powf((i as f32 / 23.0 - 0.5) * 1.0)).powi(2)).sum::<f32>().sqrt();
    println!("  envelope moves at 1 2 4 8 16 Hz by {}", [1.0, 2.0, 4.0, 8.0, 16.0].map(|f| format!("{:.2}", around(f))).join(" "));
}

/// Milliseconds from the burst to the voice.
fn onset(who: &Preset, c: &str, ports: &[(&str, f32)]) -> f32 {
    let note = who.range.0 as f32 + 7.0;
    let quiet: Vec<(&str, f32)> = ports.iter().copied().filter(|p| p.0 != "breaths").chain([("breaths", 0.0)]).collect();
    let x = sing_with(&[(0.5, 0.4, note, &format!("[{c} AA]"))], who, SR, &quiet, 1);
    // Everything above 1.5 kHz, and everything below 600 Hz.
    let (mut l, mut high, mut low) = (0.0, Vec::new(), Vec::new());
    for v in &x {
        l += 0.075 * (v - l);
        low.push(l);
        high.push(v - l);
    }
    let ms = |x: &[f32]| -> Vec<f32> { x.chunks(48).map(rms).collect() };
    let (high, low) = (ms(&high), ms(&low));
    let (h, v) = (high[560..700].iter().copied().fold(0.0, f32::max), low[600..700].iter().copied().fold(0.0, f32::max));
    let burst = high.iter().position(|e| *e > 0.10 * h).unwrap_or(0) as f32;
    // The voice is there when the lows are, for a whole period on end.
    let begin = (0..low.len() - 12).find(|i| low[*i..*i + 10].iter().copied().fold(9.0, f32::min) > 0.12 * v || low[*i..*i + 8].iter().sum::<f32>() > 1.6 * v);
    begin.unwrap_or(0) as f32 - burst
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ports: Vec<(&str, f32)> = args.iter().filter_map(|a| a.split_once('=')).filter_map(|(k, v)| Some((k, v.parse().ok()?))).collect();
    let names: Vec<&String> = args.iter().filter(|a| !a.contains('=')).collect();
    for who in PRESETS.iter().filter(|p| names.is_empty() || names.iter().any(|n| p.name.eq_ignore_ascii_case(n))) {
        // The devices sing this loosely.
        let mut ports = ports.clone();
        if !ports.iter().any(|p| p.0 == "drift") {
            ports.push(("drift", (who.get("drift").unwrap_or(0.0) + 1.0).min(1.0)));
        }
        voice(who, &ports);
        let vot: Vec<String> = ["B", "D", "G", "P", "T", "K"].iter().map(|c| format!("{c} {:.0}", onset(who, c, &ports))).collect();
        println!("  voice after the burst, ms: {}", vot.join("  "));
    }
}
