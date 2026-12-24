//! The singers next to people: takes the same figures from recordings of
//! people and from the voices, held notes and steps between notes alike.
//!
//! `cargo run --release -p innards-dsp --example voice_people -- ours [port=value …]`
//! `cargo run --release -p innards-dsp --example voice_people -- FILE.wav …`
//!
//! Prints a table separated by tabs, a line for everything found. Files are
//! told apart by their names, as in VocalSet (Wilkins, Seetharaman, Wahl and
//! Pardo, 2018): singer, exercise, technique, vowel, with `_` between them.
//! No recording is part of innards; see `docs/CREDITS.md`.

use innards_dsp::singer::{PRESETS, Preset, sing_with};
use innards_dsp::testkit::{pitch, rms, spectrum};

/// Seconds between two values of a pitch curve.
const STEP: f32 = 0.005;

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

fn hz(note: f32) -> f32 {
    440.0 * 2f32.powf((note - 69.0) / 12.0)
}

fn mean(x: &[f32]) -> f32 {
    x.iter().sum::<f32>() / x.len().max(1) as f32
}

fn deviation(x: &[f32]) -> f32 {
    let m = mean(x);
    (x.iter().map(|v| (v - m).powi(2)).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn median(x: &[f32]) -> f32 {
    let mut v = x.to_vec();
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// How much `y` grows when `x` grows by one.
fn slope(x: &[f32], y: &[f32]) -> f32 {
    let (mx, my) = (mean(x), mean(y));
    let (xy, xx) = x.iter().zip(y).fold((0.0, 1e-9), |s, (a, b)| (s.0 + (a - mx) * (b - my), s.1 + (a - mx).powi(2)));
    xy / xx
}

/// Means over `2 * by + 1` values.
fn smooth(x: &[f32], by: usize) -> Vec<f32> {
    (0..x.len()).map(|i| mean(&x[i.saturating_sub(by)..(i + by + 1).min(x.len())])).collect()
}

struct Sound {
    x: Vec<f32>,
    sr: f32,
}

impl Sound {
    /// 16, 24 or 32 bits, any number of channels, of which the first is read.
    fn read(path: &str) -> Option<Self> {
        let b = std::fs::read(path).ok()?;
        let long = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize);
        let short = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize);
        if b.get(..4)? != b"RIFF" {
            return None;
        }
        let (mut at, mut kind) = (12, None);
        while let Some(name) = b.get(at..at + 4) {
            let len = long(at + 4)?;
            let body = at + 8;
            match name {
                b"fmt " => kind = Some((short(body)?, short(body + 2)?.max(1), long(body + 4)?, short(body + 14)?)),
                b"data" => {
                    let (code, channels, sr, bits) = kind?;
                    let size = bits / 8;
                    let data = &b[body..(body + len).min(b.len())];
                    let x = data
                        .chunks_exact(size * channels)
                        .map(|f| match size {
                            2 => i16::from_le_bytes([f[0], f[1]]) as f32 / 32768.0,
                            3 => (i32::from_le_bytes([0, f[0], f[1], f[2]]) >> 8) as f32 / 8_388_608.0,
                            4 if code == 1 => i32::from_le_bytes([f[0], f[1], f[2], f[3]]) as f32 / 2_147_483_648.0,
                            4 => f32::from_le_bytes([f[0], f[1], f[2], f[3]]),
                            _ => 0.0,
                        })
                        .collect();
                    return Some(Self { x, sr: sr as f32 });
                }
                _ => {}
            }
            at = body + len + (len & 1);
        }
        None
    }

    fn cut(&self, from: f32, to: f32) -> &[f32] {
        let at = |t: f32| ((t.max(0.0) * self.sr) as usize).min(self.x.len());
        &self.x[at(from)..at(to).max(at(from))]
    }

    /// The pitch as a MIDI note every [`STEP`] seconds, where there is one.
    fn curve(&self, lo: f32, hi: f32) -> Vec<Option<f32>> {
        let every = (self.sr * STEP) as usize;
        let loud = self.x.chunks(every).map(rms).fold(0.0, f32::max);
        let wide = (self.sr * 2.5 / lo) as usize;
        // Found roughly in every fourth sample, then exactly in all of them.
        let few: Vec<f32> = self.x.chunks_exact(4).map(mean).collect();
        let raw: Vec<Option<f32>> = (0..self.x.len().saturating_sub(wide + 8) / every)
            .map(|i| {
                let w = &self.x[i * every..i * every + wide];
                if rms(w) < 0.02 * loud {
                    return None;
                }
                let f = pitch(&few[i * every / 4..(i * every + wide) / 4], self.sr / 4.0, lo, hi);
                let f = if f > 0.0 { exact(w, self.sr / f).map_or(0.0, |t| self.sr / t) } else { 0.0 };
                (f > 0.0).then(|| 69.0 + 12.0 * (f / 440.0).log2())
            })
            .collect();
        // What stands alone against its neighbours is a mistake.
        (0..raw.len())
            .map(|i| {
                let near: Vec<f32> = raw[i.saturating_sub(4)..(i + 5).min(raw.len())].iter().flatten().copied().collect();
                raw[i].filter(|n| near.len() >= 5 && (n - median(&near)).abs() < 1.5)
            })
            .collect()
    }
}

/// The period next to `t0` that fits best, in samples.
fn exact(x: &[f32], t0: f32) -> Option<f32> {
    let like = |lag: usize| {
        let (ab, aa, bb) = x.iter().zip(&x[lag..]).fold((0.0, 1e-12, 1e-12), |s, (p, q)| (s.0 + p * q, s.1 + p * p, s.2 + q * q));
        ab / f32::sqrt(aa * bb)
    };
    // In every fourth sample a high note can look like the one an octave below.
    let t0 = if t0 > 60.0 && like((0.5 * t0).round() as usize) > 0.96 * like(t0.round() as usize) { 0.5 * t0 } else { t0 };
    let about = t0 as usize;
    let best = (about.saturating_sub(5).max(2)..=about + 6).max_by(|a, b| like(*a).total_cmp(&like(*b)))?;
    let (l, m, r) = (like(best - 1), like(best), like(best + 1));
    let bend = l - 2.0 * m + r;
    Some(best as f32 + if bend < 0.0 { 0.5 * (l - r) / bend } else { 0.0 })
}

/// Stretches in which one note is sung: first and last value of the curve,
/// and the note.
fn held(curve: &[Option<f32>], least: f32) -> Vec<(usize, usize, f32)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < curve.len() {
        let Some(_) = curve[at] else {
            at += 1;
            continue;
        };
        let end = (at..curve.len()).find(|i| curve[*i].is_none()).unwrap_or(curve.len());
        let run: Vec<f32> = curve[at..end].iter().flatten().copied().collect();
        // Vibrato goes, notes stay.
        let slow = smooth(&run, 18);
        let mut from = 0;
        while from < slow.len() {
            let mut to = from;
            let (mut lo, mut hi) = (slow[from], slow[from]);
            while to < slow.len() {
                (lo, hi) = (lo.min(slow[to]), hi.max(slow[to]));
                if hi - lo > 0.7 {
                    break;
                }
                to += 1;
            }
            if (to - from) as f32 * STEP >= least {
                out.push((at + from, at + to, median(&run[from..to])));
                from = to;
            } else {
                from += 4;
            }
        }
        at = end;
    }
    out
}

/// Energy in a band as dB.
fn band(spectra: &[(f32, Vec<f32>)], lo: f32, hi: f32) -> f32 {
    let mut sum = 1e-12;
    for (bin, s) in spectra {
        let (a, b) = ((lo / bin).ceil() as usize, (hi / bin) as usize);
        sum += s[a.min(s.len())..(b + 1).min(s.len())].iter().map(|v| v * v).sum::<f32>();
    }
    10.0 * (sum / spectra.len().max(1) as f32).log10()
}

fn spectra(x: &[f32], sr: f32) -> Vec<(f32, Vec<f32>)> {
    x.windows(4096).step_by(2048).map(|w| spectrum(w, sr)).collect()
}

/// Jitter in percent, shimmer in dB and harmonics to noise in dB: each period
/// is laid over the next, and where it fits best is how long it was.
fn cycles(x: &[f32], t0: f32) -> [f32; 3] {
    let n = t0 as usize;
    let (mut at, mut length, mut size, mut fit) = (0, Vec::new(), Vec::new(), Vec::new());
    while at + 3 * n < x.len() {
        let a = &x[at..at + n];
        let like = |lag: usize| {
            let b = &x[at + lag..at + lag + n];
            let (ab, aa, bb) = a.iter().zip(b).fold((0.0, 1e-12, 1e-12), |s, (p, q)| (s.0 + p * q, s.1 + p * p, s.2 + q * q));
            ab / (aa * bb).sqrt()
        };
        let best = (n * 4 / 5..=n * 5 / 4).max_by(|a, b| like(*a).total_cmp(&like(*b))).unwrap_or(n);
        let (l, m, r) = (like(best - 1), like(best), like(best + 1));
        let bend = l - 2.0 * m + r;
        let off = if bend < 0.0 { 0.5 * (l - r) / bend } else { 0.0 };
        length.push(best as f32 + off);
        size.push(db(a.iter().map(|v| v * v).sum::<f32>().sqrt()));
        fit.push((m - 0.25 * (l - r) * off).clamp(0.0, 0.99999));
        at += best;
    }
    let step = |v: &[f32]| median(&v.windows(2).map(|w| (w[1] - w[0]).abs()).collect::<Vec<_>>());
    let r = median(&fit);
    [100.0 * step(&length) / mean(&length).max(1.0), step(&size), 10.0 * (r / (1.0 - r)).log10()]
}

struct Vibrato {
    rate: f32,
    /// Semitones to either side.
    depth: f32,
    /// Unevenness of rate and depth in percent.
    uneven: [f32; 2],
    /// Seconds until it has half its depth.
    from: f32,
}

fn vibrato(p: &[f32]) -> Option<Vibrato> {
    let p = smooth(p, 2);
    let slow = smooth(&smooth(&p, 18), 18);
    let flat: Vec<f32> = p.iter().zip(&slow).map(|(a, b)| a - b).collect();
    // The furthest point between two crossings of the middle.
    let mut turn: Vec<(usize, f32)> = Vec::new();
    for (i, v) in flat.iter().enumerate() {
        match turn.last_mut() {
            Some(t) if (t.1 > 0.0) == (*v > 0.0) => {
                if v.abs() > t.1.abs() {
                    *t = (i, *v);
                }
            }
            _ => turn.push((i, *v)),
        }
    }
    let late: Vec<_> = turn.iter().filter(|t| t.0 > flat.len() / 2 && t.0 + 12 < flat.len()).collect();
    if late.len() < 5 {
        return None;
    }
    let half: Vec<f32> = late.windows(2).map(|w| (w[1].0 - w[0].0) as f32 * STEP).collect();
    let depth: Vec<f32> = late.iter().map(|t| t.1.abs()).collect();
    let (h, d) = (mean(&half), mean(&depth));
    let from = turn.windows(3).find(|w| w.iter().all(|t| t.1.abs() > 0.5 * d)).map_or(0.0, |w| w[0].0 as f32 * STEP);
    Some(Vibrato { rate: 0.5 / h, depth: d, uneven: [100.0 * deviation(&half) / h, 100.0 * deviation(&depth) / d], from })
}

/// Everything about one take, a line for each thing found.
fn study(who: &str, what: &str, how: &str, vowel: &str, s: &Sound, lo: f32, hi: f32) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let curve = s.curve(lo, hi);
    let notes = held(&curve, if what == "long" { 1.0 } else { 0.25 });
    for (from, to, note) in &notes {
        let (a, b) = (*from as f32 * STEP, *to as f32 * STEP);
        // The middle, without beginning and end.
        let edge = (0.15 * (b - a)).min(0.4);
        let x = s.cut(a + edge, b - edge);
        if x.len() < 6000 {
            continue;
        }
        let e = spectra(x, s.sr);
        let f = hz(*note);
        let level = db(rms(x));
        let near = |h: f32| band(&e, (h - 0.4) * f, (h + 0.4) * f);
        let low = band(&e, 50.0, 1000.0);
        let [jitter, shimmer, clear] = cycles(x, s.sr / f);
        let p: Vec<f32> = curve[*from..*to].iter().flatten().copied().collect();
        let v = vibrato(&p).unwrap_or(Vibrato { rate: 0.0, depth: 0.0, uneven: [0.0; 2], from: 0.0 });
        // What moves slower than a vibrato, without the first moments.
        let calm = smooth(&p, 18);
        let wander = deviation(&calm[(calm.len() / 6).min(40)..calm.len() - (calm.len() / 8).min(20)]);
        // And the level in time with the vibrato.
        let beat = (s.sr * 0.02) as usize;
        let l: Vec<f32> = x.windows(beat).step_by(beat / 4).map(|w| db(rms(w))).collect();
        let slow = smooth(&l, 18);
        let tremble = deviation(&l.iter().zip(&slow).map(|(a, b)| a - b).collect::<Vec<_>>()) * std::f32::consts::SQRT_2;
        let _ = writeln!(
            out,
            "note\t{who}\t{what}\t{how}\t{vowel}\t{note:.2}\t{:.2}\t{level:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{clear:.1}\t{jitter:.2}\t{shimmer:.2}\t{:.2}\t{:.2}\t{:.0}\t{:.0}\t{:.2}\t{tremble:.2}\t{wander:.3}",
            b - a,
            near(1.0) - near(2.0),
            band(&e, 1000.0, 5000.0) - low,
            band(&e, 2300.0, 3800.0) - low,
            band(&e, 6000.0, 12_000.0) - low,
            v.rate,
            v.depth,
            v.uneven[0],
            v.uneven[1],
            v.from,
        );
        // How the sound changes while it swells: moments of a tenth of a second.
        if what == "long" && b - a > 2.0 {
            let n = (0.1 * s.sr) as usize;
            let x = s.cut(a + 0.1, b - 0.1);
            let moments: Vec<[f32; 3]> = x
                .chunks_exact(n)
                .map(|w| {
                    let e = [spectrum(w, s.sr)];
                    let near = |h: f32| band(&e, (h - 0.4) * f, (h + 0.4) * f);
                    [band(&e, 50.0, 1000.0), band(&e, 1000.0, 5000.0), near(1.0) - near(2.0)]
                })
                .collect();
            let of = |k: usize| moments.iter().map(|m| m[k]).collect::<Vec<f32>>();
            let l = smooth(&of(0), 1);
            let (top, bottom) = (l.iter().copied().fold(-200.0, f32::max), l.iter().copied().fold(200.0, f32::min));
            let when = l.iter().position(|v| *v == top).unwrap_or(0) as f32 / l.len().max(1) as f32;
            let _ = writeln!(out, "swell\t{who}\t{what}\t{how}\t{vowel}\t{note:.2}\t{:.2}\t{:.1}\t{when:.2}\t{:.2}\t{:.2}", b - a, top - bottom, slope(&l, &of(1)), slope(&l, &of(2)));
        }
    }
    // From one note to the next without a gap.
    for w in notes.windows(2) {
        let ((a0, a1, a), (b0, b1, b)) = (w[0], w[1]);
        let leap = b - a;
        if !(0.8..8.0).contains(&leap.abs()) || b0 > a1 + 60 {
            continue;
        }
        let from = a1.saturating_sub(40).max(a0);
        let to = (b0 + 40).min(b1);
        let part: Vec<f32> = curve[from..to].iter().flatten().map(|v| (v - a) / leap).collect();
        if part.len() < to - from {
            continue;
        }
        let Some(half) = (1..part.len()).rfind(|i| part[i - 1] < 0.5 && part[*i] >= 0.5) else { continue };
        let begin = (0..half).rev().find(|i| part[*i] < 0.1);
        let done = (half..part.len()).find(|i| part[*i] > 0.9);
        if let (Some(i), Some(k)) = (begin, done) {
            let most = part[k..].iter().take(30).copied().fold(0.0, f32::max);
            let _ = writeln!(out, "step\t{who}\t{what}\t{how}\t{vowel}\t{a:.2}\t{leap:.2}\t{:.0}\t{:.2}", (k - i) as f32 * STEP * 1000.0, (most - 1.0) * leap.abs());
        }
    }
    out
}

/// One of the voices doing the exercises.
fn ours(who: &Preset, ports: &[(&str, f32)]) -> String {
    const SR: f32 = 44_100.0;
    let mut out = String::new();
    let own = |name: &str| who.get(name).unwrap_or(0.0);
    let loose = ("drift", (own("drift") + 1.0).min(1.0));
    let ways: [(&str, &[(&str, f32)]); 7] = [
        ("straight", &[("vibrato", 0.0)]),
        ("vibrato", &[]),
        ("forte", &[("velocity", 1.0), ("tension", 0.75)]),
        ("pp", &[("velocity", 0.25), ("tension", 0.2)]),
        ("belt", &[("velocity", 1.0), ("tension", 1.0), ("register", 0.0)]),
        ("breathy", &[("breath", 0.6), ("tension", 0.3)]),
        ("fry", &[("growl", 0.6)]),
    ];
    let (low, high) = (who.range.0 as f32, who.range.1 as f32);
    for (how, set) in ways {
        let mut p = vec![loose, ("breaths", 0.0)];
        p.extend(set);
        p.extend(ports);
        for (vowel, sound) in [("a", "[AA]"), ("e", "[EH]"), ("i", "[IY]"), ("o", "[AO]"), ("u", "[UW]")] {
            for (k, part) in [0.15, 0.5, 0.85].into_iter().enumerate() {
                let note = (low + part * (high - low)).round();
                let x = sing_with(&[(0.3, 4.0, note, sound)], who, SR, &p, 1 + k as u64);
                out += &study(who.name, "long", how, vowel, &Sound { x, sr: SR }, 60.0, 1300.0);
            }
            let root = (low + 0.25 * (high - low)).round();
            let tune = [0.0, 2.0, 4.0, 5.0, 7.0, 9.0, 11.0, 12.0, 11.0, 9.0, 7.0, 5.0, 4.0, 2.0, 0.0];
            let notes: Vec<_> = tune.iter().enumerate().map(|(i, t)| (0.3 + 0.5 * i as f64, 0.5, root + t, if i == 0 { sound } else { "-" })).collect();
            let x = sing_with(&notes, who, SR, &p, 9);
            out += &study(who.name, "scales", how, vowel, &Sound { x, sr: SR }, 60.0, 1300.0);
        }
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ports: Vec<(&str, f32)> = args.iter().filter_map(|a| a.split_once('=')).filter_map(|(k, v)| Some((k, v.parse().ok()?))).collect();
    let jobs: Vec<String> = if args.first().is_some_and(|a| a == "ours") {
        PRESETS.iter().map(|p| p.name.to_string()).collect()
    } else {
        args.iter().filter(|a| a.ends_with(".wav")).cloned().collect()
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while let Some(job) = jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let text = if let Some(p) = PRESETS.iter().find(|p| p.name == *job) {
                        ours(p, &ports)
                    } else {
                        let name = job.rsplit('/').next().unwrap_or(job).trim_end_matches(".wav");
                        let part: Vec<&str> = name.split('_').collect();
                        let Some(sound) = Sound::read(job) else {
                            eprintln!("not read: {job}");
                            continue;
                        };
                        let [who, what, .., vowel] = part[..] else { continue };
                        let how = part[2..part.len() - 1].join("_");
                        let how = how.split('-').next().unwrap_or(&how);
                        let (lo, hi) = if who.starts_with('f') { (110.0, 1400.0) } else { (60.0, 800.0) };
                        study(who, what, how, vowel, &sound, lo, hi)
                    };
                    print!("{text}");
                }
            });
        }
    });
}
