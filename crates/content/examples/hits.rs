//! Are the drums crisp? Every hit of a song, measured in the mix.
//!
//! `cargo run --release -p innards-content --example hits -- ID from_bar to_bar [BUS] [SNARE]`
//! renders the bars and prints for every drum track, the drum bus, everything
//! else and the master: loudness, crest factor and the share of mud
//! (200–500 Hz), crack (2–5 kHz) and air (7–14 kHz). Then for the hits of the
//! kick, snare and hat tracks: how fast they rise, how far they jump out of
//! what was there just before, and by how much the drums beat the music in
//! the same band at that moment. BUS is the drum bus (default: the first bus
//! with "drum" in its name), SNARE a part of a track name (default "snare").

use innards_content::report::lufs;
use innards_content::songs;
use innards_dsp::measure::true_peak;
use innards_song::{PPQ, Project, RenderOptions, Tick, TrackKind, render};

const MUD: (f32, f32) = (200.0, 500.0);
const CRACK: (f32, f32) = (2000.0, 5000.0);
const AIR: (f32, f32) = (7000.0, 14_000.0);

type Stereo = (Vec<f32>, Vec<f32>);

fn db(power: f64) -> f64 {
    10.0 * power.max(1e-12).log10()
}

fn power(x: &[f32]) -> f64 {
    x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64
}

/// Fourth-order band pass.
fn band(x: &[f32], (lo, hi): (f32, f32), sr: f32) -> Vec<f32> {
    let mut y = x.to_vec();
    for (hz, high) in [(lo, true), (lo, true), (hi, false), (hi, false)] {
        let w = std::f64::consts::TAU * (hz / sr) as f64;
        let (s, c) = w.sin_cos();
        let alpha = s / std::f64::consts::SQRT_2;
        let b = if high { [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0] } else { [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0] };
        let a0 = 1.0 + alpha;
        let (mut z1, mut z2) = (0.0f64, 0.0f64);
        for v in &mut y {
            let x = *v as f64;
            let out = b[0] / a0 * x + z1;
            z1 = b[1] / a0 * x + 2.0 * c / a0 * out + z2;
            z2 = b[2] / a0 * x - (1.0 - alpha) / a0 * out;
            *v = out as f32;
        }
    }
    y
}

fn mid(x: &Stereo) -> Vec<f32> {
    x.0.iter().zip(&x.1).map(|(a, b)| 0.5 * (a + b)).collect()
}

fn sum(parts: &[&Stereo]) -> Stereo {
    let n = parts.iter().map(|p| p.0.len()).max().unwrap_or(0);
    let mut out = (vec![0.0; n], vec![0.0; n]);
    for p in parts {
        out.0.iter_mut().zip(&p.0).for_each(|(a, b)| *a += b);
        out.1.iter_mut().zip(&p.1).for_each(|(a, b)| *a += b);
    }
    out
}

fn line(name: &str, x: &Stereo, sr: f32) {
    let m = mid(x);
    let all = power(&m);
    if all < 1e-9 {
        return;
    }
    let peak = m.iter().fold(0.0f32, |a, v| a.max(v.abs())) as f64;
    // Crest per hit: the usual peak against the usual level, not one freak.
    let part = (0.35 * sr) as usize;
    let mut crests: Vec<f64> = m
        .chunks_exact(part)
        .filter(|c| power(c) > all * 0.1)
        .map(|c| db((c.iter().fold(0.0f32, |a, v| a.max(v.abs())) as f64).powi(2)) - db(power(c)))
        .collect();
    crests.sort_by(f64::total_cmp);
    let share = |b| db(power(&band(&m, b, sr)));
    println!(
        "{name:<18}{:>8.1}{:>8.1}{:>8.1} |{:>7.1}{:>7.1}{:>7.1} |{:>7.1}{:>7.1}",
        lufs(&x.0, &x.1, sr),
        db(peak * peak) - db(all),
        crests.get(crests.len() / 2).copied().unwrap_or(0.0),
        share(MUD),
        share(CRACK),
        share(AIR),
        share(CRACK) - share(MUD),
        share(AIR) - share(MUD),
    );
}

/// When a track's louder notes start, in seconds from `from`.
fn starts(p: &Project, track: u64, from: Tick, to: Tick, keys: Option<u8>) -> Vec<f64> {
    let map = p.tempo_map();
    let mut out = Vec::new();
    for c in &p.track(track).expect("a track").clips {
        let Some(notes) = c.notes() else { continue };
        for (start, _, i) in c.sounding() {
            let loud = notes[i].vel > 0.7 && keys.is_none_or(|k| k == notes[i].key);
            if loud && (from + PPQ / 4..to - PPQ / 4).contains(&start) {
                out.push(map.seconds(start as f64) - map.seconds(from as f64));
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 0.03);
    out
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
}

/// Milliseconds from a tenth to nine tenths of the first peak of the
/// envelope of `x` after `at`.
fn rise(x: &[f32], at: usize, sr: f32) -> f64 {
    let hop = (sr * 0.00025) as usize;
    let to = (at + (sr * 0.045) as usize).min(x.len());
    let env: Vec<f32> = x[at.saturating_sub(hop * 8)..to].chunks(hop).map(|c| c.iter().fold(0.0f32, |a, v| a.max(v.abs()))).collect();
    let top = env.iter().copied().fold(0.0, f32::max);
    let peak = env.iter().position(|v| *v > 0.9 * top).unwrap_or(0);
    let foot = env[..=peak].iter().rposition(|v| *v < 0.2 * top).unwrap_or(0);
    (peak - foot) as f64 * 0.25
}

fn hits(name: &str, at: &[f64], own: &Stereo, drums: &Stereo, rest: &Stereo, mix: &Stereo, sr: f32) {
    if at.is_empty() {
        return;
    }
    let ms = |x: f32| (x * 0.001 * sr) as usize;
    let [own, drums, rest, mix] = [own, drums, rest, mix].map(mid);
    let ok: Vec<usize> = at.iter().map(|t| (*t * sr as f64) as usize).filter(|i| *i > ms(40.0) && i + ms(120.0) < mix.len()).collect();
    println!("\n{name}: {} hits, rises in {:.2} ms alone, {:.2} ms in the mix", ok.len(), median(ok.iter().map(|i| rise(&own, *i, sr)).collect()), median(ok.iter().map(|i| rise(&mix, *i, sr)).collect()));
    for (what, b) in [("mud", MUD), ("crack", CRACK), ("air", AIR)] {
        let [d, r, m] = [&drums, &rest, &mix].map(|x| band(x, b, sr));
        let jump = |x: &[f32]| median(ok.iter().map(|i| db(power(&x[*i..i + ms(12.0)])) - db(power(&x[i - ms(30.0)..i - ms(4.0)]))).collect());
        let over = median(ok.iter().map(|i| db(power(&d[*i..i + ms(25.0)])) - db(power(&r[*i..i + ms(25.0)]))).collect());
        // Crisp is loud and then gone.
        let gone = |x: &[f32]| median(ok.iter().map(|i| db(power(&x[*i..i + ms(12.0)])) - db(power(&x[i + ms(55.0)..i + ms(80.0)]))).collect());
        println!(
            "  {what:<6} jumps {:>5.1} dB on the drum bus, {:>5.1} dB in the mix, and is {:>5.1} / {:>5.1} dB down after 55 ms; drums {over:>5.1} dB over the music",
            jump(&d),
            jump(&m),
            gone(&d),
            gone(&m)
        );
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [id, a, b, more @ ..] = &args[..] else { return Err("usage: hits ID from_bar to_bar [BUS] [SNARE]".into()) };
    let p = (songs::find(id).ok_or("no such song")?.build)();
    let bars = |s: &String| s.parse::<f64>().map(|x| (x * p.bar() as f64) as Tick).map_err(|e| e.to_string());
    let (from, to) = (bars(a)?, bars(b)?);
    let named = |t: &str, part: &str| t.to_lowercase().contains(&part.to_lowercase());
    let bus = more.first().map_or("drum", |s| s);
    let bus = p.tracks.iter().find(|t| t.kind == TrackKind::Bus && named(&t.name, bus)).ok_or("no such bus")?.id;
    let r = render(&p, &RenderOptions { stems: true, range: Some((from, to)), tail: 0.0, ..Default::default() }, |_| true);
    let sr = r.sample_rate;
    let stem = |id: u64| r.stems.iter().find(|s| s.0 == id).map(|s| (s.1.clone(), s.2.clone())).unwrap_or_default();
    let mix = (r.left.clone(), r.right.clone());
    let drums = stem(bus);
    let others: Vec<Stereo> = p.tracks.iter().filter(|t| t.id != bus && t.id != innards_song::MASTER && t.output.is_none_or(|o| o == innards_song::MASTER)).map(|t| stem(t.id)).collect();
    let rest = sum(&others.iter().collect::<Vec<_>>());
    println!("{:<18}{:>8}{:>8}{:>8} |{:>7}{:>7}{:>7} |{:>7}{:>7}", "", "LUFS", "crest", "per hit", "mud", "crack", "air", "cr-mud", "air-mud");
    for t in p.tracks.iter().filter(|t| t.output == Some(bus)) {
        line(&t.name, &stem(t.id), sr);
    }
    line("= drum bus", &drums, sr);
    line("the music", &rest, sr);
    line("master", &mix, sr);
    println!("true peak {:.2} dB", true_peak(&mix.0, &mix.1));
    let snare = more.get(1).map_or("snare", |s| s);
    for (part, key) in [(snare, Some(38)), ("kick", Some(36)), ("hat", Some(42))] {
        for t in p.tracks.iter().filter(|t| t.kind != TrackKind::Bus && t.output == Some(bus) && named(&t.name, part)) {
            hits(&t.name, &starts(&p, t.id, from, to, key), &stem(t.id), &drums, &rest, &mix, sr);
        }
    }
    Ok(())
}
