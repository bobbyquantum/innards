//! Look for mistakes an ear would catch at once.
//!
//! `cargo run --release -p innards-content --example ear -- ID [OUT_DIR] [from_bar to_bar]`
//! reads the score (semitone clashes, notes outside the key, equal repeats,
//! notes cut by a clip edge) and, with OUT_DIR, renders the song, writes
//! `ID.wav` and lists clicks, notes out of tune or missing, tones that whistle
//! and the loudness of every bar. Everything here is a hint where to look:
//! a clash can be a chord, a click can be a stick.

use std::collections::BTreeMap;

use innards_content::{report, songs};
use innards_dsp::testkit::{spectrum, tone};
use innards_song::*;

/// Two notes that rub: track and key of the lower, then of the upper.
type Pair = (usize, i32, usize, i32);

struct Ev {
    track: usize,
    start: Tick,
    end: Tick,
    /// Where the note would end without the clip's edge.
    wants: Tick,
    key: i32,
    vel: f32,
    slide: bool,
}

fn pitched(t: &Track) -> bool {
    t.instrument.as_ref().is_some_and(|d| d.patch.meta.category != "drums")
}

fn events(p: &Project) -> Vec<Ev> {
    let mut out = Vec::new();
    for (track, t) in p.tracks.iter().enumerate() {
        for c in t.clips.iter().filter(|c| !c.muted) {
            let Some(notes) = c.notes() else { continue };
            for (start, end, i) in c.sounding() {
                let n = &notes[i];
                let key = n.key as i32 + c.transpose as i32;
                out.push(Ev { track, start, end, wants: start + n.len, key, vel: n.vel, slide: n.slide });
            }
        }
    }
    out.sort_by_key(|e| e.start);
    out
}

fn score(p: &Project, ev: &[Ev]) {
    let at = |t: Tick| format!("{:.2}", t as f64 / p.bar() as f64);
    let name = |i: usize| p.tracks[i].name.as_str();
    println!("== score, key {}", p.key.name());
    for (i, t) in p.tracks.iter().enumerate() {
        let mine: Vec<&Ev> = ev.iter().filter(|e| e.track == i).collect();
        if mine.is_empty() {
            continue;
        }
        let device = t.instrument.as_ref().map_or("", |d| d.patch.name.as_str());
        let (lo, hi) = mine.iter().fold((127, 0), |m, e| (m.0.min(e.key), m.1.max(e.key)));
        let vel: Vec<f32> = mine.iter().map(|e| e.vel).collect();
        let mean = vel.iter().sum::<f32>() / vel.len() as f32;
        print!("{:<20} {device:<16} {:>4} notes, keys {lo}-{hi}, velocity {mean:.2}", t.name, mine.len());
        if pitched(t) {
            let mut odd: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for e in mine.iter().filter(|e| !p.key.contains(e.key as u8)) {
                odd.entry(p.key.note_name(e.key as u8)).or_default().push(at(e.start));
            }
            for (k, v) in odd {
                print!(" | {k} ×{} at {}", v.len(), v.iter().take(3).cloned().collect::<Vec<_>>().join(" "));
            }
        }
        println!();
        let short = |e: &&&Ev| e.wants - e.end > PPQ / 8 && (e.end - e.start) * 2 < e.wants - e.start;
        let cut: Vec<String> = mine.iter().filter(short).map(|e| format!("{} ({})", at(e.start), e.key)).collect();
        if !cut.is_empty() {
            println!("    cut to less than half by the clip: {}", cut.iter().take(8).cloned().collect::<Vec<_>>().join(", "));
        }
        let double: Vec<String> = mine
            .iter()
            .enumerate()
            .flat_map(|(k, a)| mine[k + 1..].iter().take_while(|b| b.start < a.end - PPQ / 8).filter(|b| b.key == a.key && b.start < a.end && !b.slide).map(|b| format!("{} ({})", at(b.start), b.key)))
            .collect();
        if pitched(t) && !double.is_empty() {
            println!("    same key again while held ×{}: {}", double.len(), double.iter().take(6).cloned().collect::<Vec<_>>().join(", "));
        }
        let mut keys: BTreeMap<i32, Vec<&&Ev>> = BTreeMap::new();
        mine.iter().for_each(|e| keys.entry(e.key).or_default().push(e));
        for (k, v) in keys {
            let mut best = (0, 0);
            let mut run = 0;
            for w in v.windows(3) {
                let (d, e) = (w[1].start - w[0].start, w[2].start - w[1].start);
                run = if d == e && d <= PPQ && (w[1].vel - w[2].vel).abs() < 0.004 { run + 1 } else { 0 };
                best = best.max((run, w[2].start));
            }
            if best.0 >= 7 {
                println!("    key {k}: {} equal repeats up to {}", best.0 + 2, at(best.1));
            }
        }
    }
    // Minor seconds and ninths that no single part plays as a chord itself.
    let long: Vec<&Ev> = ev.iter().filter(|e| pitched(&p.tracks[e.track])).collect();
    let mut pairs: Vec<(Tick, Tick, &Ev, &Ev)> = Vec::new();
    for (i, a) in long.iter().enumerate() {
        for b in long[i + 1..].iter().take_while(|b| b.start - a.start < 32 * PPQ).filter(|b| b.start < a.end) {
            let (lo, hi) = if a.key < b.key { (a, b) } else { (b, a) };
            let both = a.end.min(b.end) - b.start;
            if (hi.key - lo.key) % 12 == 1 && hi.key - lo.key < 40 && both >= PPQ * 2 / 5 {
                pairs.push((b.start, both, lo, hi));
            }
        }
    }
    let chordal = |t: Tick, lo: &Ev, hi: &Ev| {
        pairs.iter().any(|(s, both, a, b)| a.track == b.track && *s <= t + PPQ / 8 && s + both > t && (a.key - lo.key) % 12 == 0 && (b.key - hi.key) % 12 == 0)
    };
    let mut clash: BTreeMap<Pair, Vec<(Tick, Tick)>> = BTreeMap::new();
    for (t, both, lo, hi) in pairs.iter().filter(|(t, _, lo, hi)| lo.track != hi.track && !chordal(*t, lo, hi)) {
        clash.entry((lo.track, lo.key, hi.track, hi.key)).or_default().push((*t, *both));
    }
    let beats = |v: &[(Tick, Tick)]| v.iter().map(|x| x.1).sum::<Tick>() as f64 / PPQ as f64;
    let mut list: Vec<_> = clash.into_iter().collect();
    list.sort_by(|a, b| beats(&b.1).total_cmp(&beats(&a.1)));
    println!("-- semitones and minor ninths between parts, longest first (bar:beats)");
    for ((a, k, b, l), v) in list.iter().take(45) {
        let spots: Vec<String> = v.iter().take(7).map(|x| format!("{}:{:.1}", at(x.0), x.1 as f64 / PPQ as f64)).collect();
        println!("  {:<18} {:<4} {:<18} {:<4} {:5.1} beats ×{}: {}", name(*a), p.key.note_name(*k as u8), name(*b), p.key.note_name(*l as u8), beats(v), v.len(), spots.join(" "));
    }
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-9).log10()
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

/// Single samples that jump far out of what surrounds them on both sides.
fn clicks(x: &[f32]) -> Vec<(usize, f64)> {
    let d: Vec<f32> = std::iter::once(0.0).chain(x.windows(3).map(|w| w[0] - 2.0 * w[1] + w[2])).collect();
    let (gap, side) = (48, 480);
    let mut out: Vec<(usize, f64)> = Vec::new();
    let mut n = side + gap;
    while n + side + gap < d.len() {
        let v = d[n].abs();
        if v > 0.006 {
            let around = rms(&d[n - gap - side..n - gap]).max(rms(&d[n + gap..n + gap + side]));
            if v as f64 > 14.0 * around {
                out.push((n, db(v as f64)));
                n += 2400;
                continue;
            }
        }
        n += 1;
    }
    out
}

/// Cents between what sounds and `hz`, by the first harmonics.
fn detune(x: &[f32], hz: f32, sr: f32) -> (f32, f32) {
    let sum = |c: f32| (1..=5).map(|h| h as f32 * hz * 2f32.powf(c / 1200.0)).filter(|f| *f < 9000.0).map(|f| tone(x, f, sr)).sum::<f32>();
    let best = (-40..=40).map(|c| (c as f32 * 2.5, sum(c as f32 * 2.5))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or_default();
    (best.0, best.1)
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [id, rest @ ..] = &args[..] else { return Err("usage: ear ID [OUT_DIR] [from_bar to_bar]".into()) };
    let p = (songs::find(id).ok_or("no such song")?.build)();
    let ev = events(&p);
    score(&p, &ev);
    let [dir, range @ ..] = rest else { return Ok(()) };
    let bar = p.bar();
    let n = |s: &String| s.parse::<f64>().map(|x| (x * bar as f64) as Tick).map_err(|e| e.to_string());
    let range = if let [a, b] = range { Some((n(a)?, n(b)?)) } else { None };
    let r = render(&p, &RenderOptions { stems: true, range, ..Default::default() }, |_| true);
    let dir = std::path::Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    r.save_wav(&dir.join(format!("{id}.wav")))?;
    report::spectrogram(&p, &r, &dir.join(format!("{id}.png")))?;
    println!("\n== mix\n{}", report::describe(&p, &r));
    println!("{}", innards_dsp::measure::Report::of(&r.left, &r.right, r.sample_rate));

    let (map, sr) = (p.tempo_map(), r.sample_rate);
    let zero = map.seconds(range.map_or(0, |r| r.0) as f64);
    let sample = |t: Tick| ((map.seconds(t as f64) - zero) * sr as f64).max(0.0) as usize;
    let first = range.map_or(0, |r| r.0 / bar);
    let bars: Vec<usize> = (first..).map(|b| sample(b * bar)).take_while(|s| *s < r.left.len()).collect();
    let place = |s: usize| {
        let i = bars.partition_point(|b| *b <= s).max(1) - 1;
        let len = bars.get(i + 1).map_or(sr as usize * 2, |b| b - bars[i]);
        first as f64 + i as f64 + (s - bars[i]) as f64 / len as f64
    };
    println!("== loudness of every bar");
    for (i, b) in bars.iter().enumerate() {
        let end = bars.get(i + 1).copied().unwrap_or(r.left.len());
        if i % 8 == 0 {
            print!("\n{:>4} ", first as usize + i);
        }
        if end - b > 24_000 {
            print!("{:7.1}", report::lufs(&r.left[*b..end], &r.right[*b..end], sr));
        }
    }
    println!("\n\n== clicks (bar, size of the jump)");
    let list = |name: &str, x: &[f32]| {
        let c = clicks(x);
        if !c.is_empty() {
            let v: Vec<String> = c.iter().take(14).map(|(s, l)| format!("{:.3}:{l:.0}", place(*s))).collect();
            println!("{name:<20} ×{} {}", c.len(), v.join(" "));
        }
    };
    list("mix left", &r.left);
    for (id, l, _) in &r.stems {
        if let Some(t) = p.track(*id) {
            list(&t.name, l);
        }
    }
    println!("\n== tuning (cents) and notes that don't sound");
    for (i, t) in p.tracks.iter().enumerate().filter(|(_, t)| pitched(t)) {
        let Some((_, l, rr)) = r.stems.iter().find(|s| s.0 == t.id) else { continue };
        let mono: Vec<f32> = l.iter().zip(rr).map(|(a, b)| a + b).collect();
        let mine: Vec<&Ev> = ev.iter().filter(|e| e.track == i && sample(e.end) < mono.len() && range.is_none_or(|r| e.start >= r.0)).collect();
        let level: Vec<f64> = mine.iter().map(|e| db(rms(&mono[sample(e.start)..(sample(e.end) + 2400).min(mono.len())]))).collect();
        let mut sorted = level.clone();
        sorted.sort_by(f64::total_cmp);
        let usual = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
        let lost: Vec<String> = mine.iter().zip(&level).filter(|(_, l)| **l < (usual - 30.0).min(-55.0)).map(|(e, _)| format!("{:.2}", e.start as f64 / bar as f64)).collect();
        let alone: Vec<&&Ev> = mine
            .iter()
            .filter(|e| sample(e.end) - sample(e.start) > (0.22 * sr) as usize && !mine.iter().any(|o| !std::ptr::eq(*o, **e) && o.start < e.end && o.end > e.start))
            .collect();
        let step = alone.len().div_ceil(80).max(1);
        let mut cents: Vec<(f32, f64, i32)> = Vec::new();
        for e in alone.iter().step_by(step) {
            let a = sample(e.start) + (0.05 * sr) as usize;
            let b = sample(e.end).min(a + (0.4 * sr) as usize);
            if rms(&mono[a..b]) > 1e-4 {
                cents.push((detune(&mono[a..b], 440.0 * 2f32.powf((e.key - 69) as f32 / 12.0), sr).0, e.start as f64 / bar as f64, e.key));
            }
        }
        cents.sort_by(|a, b| a.0.total_cmp(&b.0));
        print!("{:<20} {:>3} single notes", t.name, cents.len());
        if !cents.is_empty() {
            let far: Vec<String> = cents.iter().filter(|c| c.0.abs() >= 25.0).map(|c| format!("{:.2}({}):{:+.0}", c.1, c.2, c.0)).collect();
            print!(", {:+.0} … {:+.0} … {:+.0}", cents[0].0, cents[cents.len() / 2].0, cents[cents.len() - 1].0);
            if !far.is_empty() {
                print!("; {} far off: {}", far.len(), far.iter().take(10).cloned().collect::<Vec<_>>().join(" "));
            }
        }
        if !lost.is_empty() {
            print!("; NOT HEARD ×{}: {}", lost.len(), lost.iter().take(12).cloned().collect::<Vec<_>>().join(" "));
        }
        println!();
    }
    println!("\n== tones that stick out of everything above 700 Hz for 0.4 s or more");
    let mid: Vec<f32> = r.left.iter().zip(&r.right).map(|(a, b)| 0.5 * (a + b)).collect();
    let mut open: Option<(usize, usize, f32, f64, f64)> = None;
    for (k, part) in mid.windows(8192).step_by(4096).enumerate().map(|(k, w)| (k * 4096, w)).chain(std::iter::once((usize::MAX, &mid[..0]))) {
        let mut found = None;
        if !part.is_empty() {
            let (bin, amp) = spectrum(part, sr);
            let from = (700.0 / bin) as usize;
            let top = (from..amp.len() - 2).max_by(|a, b| amp[*a].total_cmp(&amp[*b])).unwrap_or(from);
            let pow = |r: std::ops::Range<usize>| amp[r].iter().map(|a| (*a as f64).powi(2)).sum::<f64>();
            let (own, all) = (pow(top - 2..top + 3), pow(from..amp.len()));
            if own > 0.6 * all && own.sqrt() > 0.012 {
                found = Some((top as f32 * bin, own / (all - own).max(1e-12), own.sqrt()));
            }
        }
        match (&mut open, found) {
            (Some(o), Some((hz, ratio, lev))) if (hz / o.2).log2().abs() < 0.06 => {
                o.1 = k;
                o.3 = o.3.max(ratio);
                o.4 = o.4.max(lev);
            }
            (o, f) => {
                if let Some((a, b, hz, ratio, lev)) = o.take()
                    && b - a >= (0.33 * sr) as usize
                {
                    println!("  bar {:.2} to {:.2}: {hz:.0} Hz, {:+.0} dB over the rest, {:.0} dBFS", place(a), place(b), 10.0 * ratio.log10(), db(lev));
                }
                *o = f.map(|(hz, ratio, lev)| (k, k, hz, ratio, lev));
            }
        }
    }
    let tail = &mid[mid.len().saturating_sub((0.5 * sr) as usize)..];
    println!("\nlast half second: {:.0} dBFS; {:.1} s after the last clip", db(rms(tail)), mid.len() as f64 / sr as f64 - (map.seconds(range.map_or(p.end(), |r| r.1) as f64) - zero));
    Ok(())
}
