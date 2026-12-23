//! How well `mimic` sees a mouth whose every movement is known: the project's
//! own singers, each in the lower, middle and upper part of their range.
//!
//! `cargo run --release -p innards-dsp --example bench_mimic [learn]`

use std::time::{Duration, Instant};

use innards_dsp::pitch::mimic::truth;
use innards_dsp::singer::{PRESETS, Preset};
use innards_dsp::testkit::make;
use innards_dsp::{BLOCK, Config, SamplePool};

const SR: f32 = 48_000.0;
const WORDS: [&str; 25] = [
    "ver", "moon", "light", "on", "the", "wa-", "ter", "sing", "for", "me", "now", "catch", "a", "fal-", "ling", "fea-", "ther", "good",
    "boys", "see", "too", "far", "bed", "man", "her",
];

#[derive(Default)]
struct Score {
    /// Error of the first three formants, percent, summed.
    formants: [f32; 3],
    seen: f32,
    cents: Vec<f32>,
    press: f32,
    /// Moments [sung, silent], and how many of each were mistaken.
    moments: [f32; 2],
    mistaken: [f32; 2],
    /// The same for closed and open mouths.
    hums: [f32; 2],
    noses: [f32; 2],
    size: f32,
    spent: Duration,
}

fn listen(t: &truth::Take, size: f32, learn: bool) -> Score {
    let mut k = make("mimic", &Config::default(), SR, &SamplePool::default());
    let late = k.latency();
    let knobs = [size, learn as u8 as f32, 0.5, 0.0].map(|v| [v; BLOCK]);
    let mut o = vec![[0.0; BLOCK]; 11];
    let mut seen = [0.0; 16];
    let mut r = Score::default();
    for (b, x) in t.audio.chunks_exact(BLOCK).enumerate() {
        let ins: Vec<&[f32]> = std::iter::once(x).chain(knobs.iter().map(|k| k.as_slice())).collect();
        let mut outs: Vec<&mut [f32]> = o.iter_mut().map(|o| o.as_mut_slice()).collect();
        let start = Instant::now();
        k.process(&ins, &mut outs);
        r.spent += start.elapsed();
        k.telemetry(&mut seen);
        let Some(at) = ((b + 1) * BLOCK - 1).checked_sub(late) else { continue };
        let want = |w: usize| t.wires[w][at];
        let got = |w: usize| o[w][BLOCK - 1];
        // Between a tenth and nothing nobody could say.
        if want(1) > 0.1 || want(1) < 0.001 {
            let (which, heard) = ((want(1) < 0.1) as usize, got(1) > 0.05);
            r.moments[which] += 1.0;
            r.mistaken[which] += (heard != (which == 0)) as u8 as f32;
        }
        if want(1) < 0.2 || got(1) < 0.05 {
            continue;
        }
        r.cents.push(100.0 * (got(0) - want(0)).abs());
        r.press += (got(2) - want(2)).abs();
        if want(7) > 0.9 || want(7) < 0.1 {
            let which = (want(7) < 0.1) as usize;
            r.hums[which] += 1.0;
            r.noses[which] += ((got(7) > 0.5) != (which == 0)) as u8 as f32;
        }
        if want(7) < 0.4 && want(8) < 0.1 {
            for i in 0..3 {
                r.formants[i] += 100.0 * (seen[2 + i] / t.formants[at / BLOCK][i] - 1.0).abs();
            }
            r.seen += 1.0;
        }
    }
    r.cents.sort_by(f32::total_cmp);
    r.size = seen[7];
    r
}

fn song(who: &Preset, low: f32) -> truth::Take {
    let notes: Vec<_> =
        WORDS.iter().enumerate().map(|(i, w)| (0.3 + 0.35 * i as f64, 0.35, (low + [0.0, 2.0, 4.0, 5.0][i % 4]).round(), *w)).collect();
    truth::sing(&notes, who, &[], SR)
}

fn main() {
    let learn = std::env::args().any(|a| a == "learn");
    println!("voice    from   F1    F2    F3 %   cents 50 % 95 %   press   voice missed imagined   hum missed imagined   size   cpu");
    let mut all = [0.0; 3];
    for who in PRESETS {
        for part in [0.05, 0.4, 0.75] {
            let (a, b) = (who.range.0 as f32, who.range.1 as f32);
            let low = a + (b - a) * part;
            let t = song(who, low);
            let size = who.get("gender").unwrap_or(0.0);
            let r = listen(&t, size, learn);
            let f = r.formants.map(|f| f / r.seen);
            (0..3).for_each(|i| all[i] += f[i] / (3 * PRESETS.len()) as f32);
            let cents = |q: f32| r.cents[(q * r.cents.len() as f32) as usize];
            let share = |bad: [f32; 2], of: [f32; 2], i: usize| 100.0 * bad[i] / of[i].max(1.0);
            println!(
                "{:7} {:5.0} {:5.1} {:5.1} {:5.1}     {:6.0} {:6.0}   {:5.2}        {:4.1} % {:6.1} %     {:5.0} % {:6.1} %  {:+.2}{} {:4.2} %",
                who.name, low, f[0], f[1], f[2], cents(0.5), cents(0.95), r.press / r.cents.len() as f32,
                share(r.mistaken, r.moments, 0), share(r.mistaken, r.moments, 1),
                share(r.noses, r.hums, 0), share(r.noses, r.hums, 1), size,
                if learn { format!(" as {:+.2}", r.size) } else { String::new() },
                100.0 * r.spent.as_secs_f32() * SR / t.audio.len() as f32,
            );
        }
    }
    println!("all           {:5.1} {:5.1} {:5.1}", all[0], all[1], all[2]);
}
