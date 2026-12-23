use super::sing::{AH, EE, Sound, Take, sing};
use super::tracker::Tracker;
use super::{stretch, track_pitch};
use crate::math::{hz_to_note, note_to_hz, sin2pi};
use crate::testkit::*;
use crate::{Config, Sample, SamplePool};

const SR: f32 = 48_000.0;

fn vibrato(note: f32, t: f32) -> f32 {
    note + 0.5 * (t * 5.5 * std::f32::consts::TAU).sin()
}

/// Two sung notes with vibrato and drift, an "s" between them, then silence.
fn phrase(low: f32, formants: &[(f32, f32)]) -> Take {
    sing(SR, 2.4, formants, |t| match t {
        t if t < 0.1 => Sound::Silence,
        t if t < 1.0 => Sound::Voice(vibrato(low + 0.3 * t, t)),
        t if t < 1.15 => Sound::Hiss,
        t if t < 2.0 => Sound::Voice(vibrato(low + 5.0 - 0.4 * t, t)),
        _ => Sound::Silence,
    })
}

fn build(kind: &str) -> Box<dyn crate::Kernel> {
    make(kind, &Config::default(), SR, &SamplePool::default())
}

/// Cents between a tracked note track (delayed by `lag`) and the truth.
fn errors(note: &[f32], voiced: &[f32], truth: &[f32], lag: usize) -> (Vec<f32>, f32) {
    let mut err = vec![];
    let (mut sung, mut hits) = (0, 0);
    for i in 0..truth.len() - lag {
        let steady = truth[i] > 0.0
            && truth[i.saturating_sub(1800)] > 0.0
            && truth.get(i + 1800).is_some_and(|x| *x > 0.0);
        if !steady {
            continue;
        }
        sung += 1;
        if voiced[i + lag] > 0.5 {
            hits += 1;
            err.push((note[i + lag] - truth[i]) * 100.0);
        }
    }
    (err, hits as f32 / sung.max(1) as f32)
}

#[test]
fn tracker_follows_singing() {
    for (low, vowel) in [
        (40.0, AH),
        (48.0, AH),
        (48.0, EE),
        (60.0, EE),
        (60.0, AH),
        (72.0, AH),
        (76.0, EE),
    ] {
        let take = phrase(low, vowel);
        let mut t = Tracker::new(SR, 65.0, 1100.0);
        let (mut note, mut voiced) = (vec![], vec![]);
        for x in &take.audio {
            t.push(*x);
            // Without the frame-rate staircase: look the time up.
            let f = t.at((note.len() as f64) - t.lag() - t.hop() as f64);
            note.push(f.note);
            voiced.push(f.voiced as u8 as f32);
        }
        let lag = t.lag() as usize + t.hop();
        let (err, found) = errors(&note, &voiced, &take.note, lag);
        let worst = err.iter().fold(0.0f32, |m, e| m.max(e.abs()));
        let mean = err.iter().map(|e| e.abs()).sum::<f32>() / err.len() as f32;
        println!("note {low}: mean {mean:.2} worst {worst:.2} cents, voiced {found:.3}, lag {lag}");
        let quiet = voiced[lag + 96_000 + 4000..]
            .iter()
            .filter(|v| **v > 0.5)
            .count();
        let hiss = voiced[lag + 50_500..lag + 53_500]
            .iter()
            .filter(|v| **v > 0.5)
            .count();
        println!("   false voicing: silence {quiet}, hiss {hiss}");
        assert!(worst < 10.0 && found > 0.995 && quiet == 0 && hiss == 0);
    }
}

/// Run a kernel on the same signal left and right.
fn both(kind: &str, x: &[f32], more: &[(&str, &[f32])]) -> (Vec<Vec<f32>>, usize) {
    let mut k = build(kind);
    let mut inputs: Vec<(&str, &[f32])> = vec![("left", x), ("right", x)];
    inputs.extend_from_slice(more);
    (run(kind, k.as_mut(), &inputs, x.len()), k.latency())
}

/// Note numbers measured every 20 ms, 0 where unclear.
fn notes(x: &[f32], from: usize, to: usize) -> Vec<(usize, f32)> {
    (from..to - 3200)
        .step_by(960)
        .map(|a| {
            let hz = pitch(&x[a..a + 3200], SR, 70.0, 1300.0);
            (a + 1600, if hz > 0.0 { hz_to_note(hz) } else { 0.0 })
        })
        .collect()
}

/// Long-term spectral envelope peak nearest to `near` Hz.
fn formant_peak(x: &[f32], near: f32) -> f32 {
    let n = 2048;
    let mut sum = vec![0.0f32; n / 2];
    let mut bin = 0.0;
    for a in (0..x.len() - n).step_by(n / 2) {
        let (hz, amp) = spectrum(&x[a..a + n], SR);
        bin = hz;
        sum.iter_mut().zip(&amp).for_each(|(s, a)| *s += a * a);
    }
    // Centroid of the power above half of the local maximum: steadier than
    // the maximum, which sits on whichever harmonic was loudest.
    let r = |f: f32| (f / bin) as usize;
    let (lo, hi) = (r(near * 0.8), r(near * 1.25));
    let smooth: Vec<f32> = (0..sum.len())
        .map(|k| {
            let w = (90.0 / bin) as usize;
            let (a, b) = (k.saturating_sub(w), (k + w + 1).min(sum.len()));
            sum[a..b].iter().sum::<f32>() / (b - a) as f32
        })
        .collect();
    let top = smooth[lo..hi].iter().fold(0.0f32, |m, x| m.max(*x));
    let (mut c, mut w) = (0.0, 0.0);
    for k in lo..hi {
        if smooth[k] > 0.6 * top {
            c += k as f32 * smooth[k];
            w += smooth[k];
        }
    }
    c / w * bin
}

fn step(x: &[f32]) -> f32 {
    x.windows(2).fold(0.0, |m, w| m.max((w[1] - w[0]).abs()))
}

/// Lag at which `y` matches `x` best, by cross-correlation.
fn best_lag(x: &[f32], y: &[f32], from: usize, len: usize, max: usize) -> usize {
    let score = |lag: usize| -> f32 { (from..from + len).map(|i| x[i] * y[i + lag]).sum() };
    (0..max)
        .max_by(|a, b| score(*a).total_cmp(&score(*b)))
        .unwrap()
}

#[test]
fn hard_tune_lands_on_the_scale() {
    for (low, scale, key) in [
        (41.0, 0.0, 0.0),
        (45.0, 1.0, 2.0),
        (57.3, 1.0, 0.0),
        (60.0, 10.0, 9.0),
        (69.4, 2.0, 4.0),
    ] {
        for vowel in [AH, EE] {
            let take = phrase(low, vowel);
            let (out, lag) = both(
                "autotune",
                &take.audio,
                &[
                    ("speed", &[0.0]),
                    ("humanize", &[0.0]),
                    ("scale", &[scale]),
                    ("key", &[key]),
                ],
            );
            let s = super::scale::Scale::from_ports(key, scale);
            let (mut worst, mut seen) = (0.0f32, 0);
            // Correction steps between notes are part of the effect: skip
            // windows that contain one.
            for (at, n) in notes(&out[0], 4800, 96_000) {
                let near = &out[2][at - 1900..at + 1900];
                let fix = &out[4][at - 1900..at + 1900];
                let total: Vec<f32> = near.iter().zip(fix).map(|(a, b)| a + b).collect();
                let flat = total.iter().all(|t| (t - total[0]).abs() < 0.3);
                let sung = take.note[at - lag - 1900..at - lag + 1900]
                    .iter()
                    .all(|n| *n > 0.0);
                if !flat || !sung {
                    continue;
                }
                seen += 1;
                worst = worst.max((n - s.nearest(n) as f32).abs() * 100.0);
                assert!(
                    (total[0] - n).abs() < 0.3,
                    "reported {} measured {n}",
                    total[0]
                );
            }
            println!("low {low} scale {scale}: worst {worst:.2} cents over {seen}");
            assert!(seen >= 12 && worst < 8.0);
        }
    }
}

#[test]
fn autotune_keeps_formants() {
    // A slow glide sweeps the harmonics across the formants, which makes
    // the envelope measurable.
    let vowel = &[(620.0, 90.0), (1450.0, 110.0), (2600.0, 150.0)];
    for base in [43.0f32, 52.0] {
        let take = sing(SR, 4.0, vowel, |t| {
            Sound::Voice(base + 5.0 * (t * 3.0).sin())
        });
        let plain = &take.audio[4800..];
        for shift in [-5.0f32, 5.0] {
            let (out, _) = both(
                "autotune",
                &take.audio,
                &[("amount", &[0.0]), ("transpose", &[shift])],
            );
            let y = &out[0][4800..];
            // The same singer really singing the shifted notes.
            let real = sing(SR, 4.0, vowel, |t| {
                Sound::Voice(base + shift + 5.0 * (t * 3.0).sin())
            })
            .audio;
            for f in [620.0f32, 1450.0, 2600.0] {
                let (a, b) = (formant_peak(&real[4800..], f), formant_peak(y, f));
                println!(
                    "{base} {shift}: {f} {a:.0} -> {b:.0} ({:.1}%)",
                    100.0 * (b / a - 1.0)
                );
                assert!((b / a - 1.0).abs() < 0.05);
            }
            let level = rms(y) / rms(plain);
            println!("   level {level:.2}");
            assert!((0.7..1.4).contains(&level));
        }
        let (out, _) = both(
            "autotune",
            &take.audio,
            &[("amount", &[0.0]), ("formant", &[4.0])],
        );
        let r = formant_peak(&out[0][4800..], 2600.0 * 1.26) / formant_peak(plain, 2600.0);
        println!("formant +4: x{r:.3}");
        assert!((r - 1.26).abs() < 0.07);
    }
    let held = sing(SR, 1.0, AH, |_| Sound::Voice(50.3)).audio;
    let (out, _) = both(
        "autotune",
        &held,
        &[("amount", &[0.0]), ("formant", &[-6.0])],
    );
    assert!(
        notes(&out[0], 9600, 48_000)
            .iter()
            .all(|(_, n)| (n - 50.3).abs() < 0.05),
        "formant shift moved the pitch"
    );
}

#[test]
fn autotune_works_at_every_rate_and_in_noise() {
    for sr in [22_050.0f32, 44_100.0, 96_000.0, 192_000.0] {
        let take = sing(sr, 1.0, AH, |t| Sound::Voice(vibrato(56.8, t)));
        let mut rng = crate::Rng::new(4);
        // Hiss 20 dB below the voice.
        let hiss = 0.1 * rms(&take.audio) * 1.7;
        let x: Vec<f32> = take
            .audio
            .iter()
            .map(|x| x + hiss * rng.bipolar())
            .collect();
        let mut k = make("autotune", &Config::default(), sr, &SamplePool::default());
        let out = run(
            "autotune",
            k.as_mut(),
            &[
                ("left", &x),
                ("right", &x),
                ("speed", &[0.0]),
                ("humanize", &[0.0]),
            ],
            x.len(),
        );
        let len = (0.07 * sr) as usize;
        for at in [0.3f32, 0.5, 0.7, 0.85] {
            let a = (at * sr) as usize;
            let n = hz_to_note(pitch(&out[0][a..a + len], sr, 100.0, 600.0));
            assert!((n - 57.0).abs() < 0.08, "{sr}: {n}");
        }
        let ms = k.latency() as f32 / sr * 1e3;
        assert!((22.0..24.0).contains(&ms));
    }
    // The low-delay mode for higher voices.
    let take = phrase(62.0, AH);
    let cfg = Config {
        mode: 1,
        ..Config::default()
    };
    let mut k = make("autotune", &cfg, SR, &SamplePool::default());
    let out = run(
        "autotune",
        k.as_mut(),
        &[
            ("left", &take.audio),
            ("right", &take.audio),
            ("speed", &[0.0]),
            ("humanize", &[0.0]),
            ("note", &[64.0]),
        ],
        take.audio.len(),
    );
    assert!(k.latency() == 600);
    assert!(
        notes(&out[0], 9600, 46_000)
            .iter()
            .all(|(_, n)| (n - 64.0).abs() < 0.08)
    );
}

#[test]
fn autotune_is_clean_and_on_time() {
    let take = phrase(52.0, AH);
    // Untouched in, untouched out.
    let (out, lag) = both("autotune", &take.audio, &[("amount", &[0.0])]);
    let err: Vec<f32> = (0..take.audio.len() - lag)
        .map(|i| out[0][i + lag] - take.audio[i])
        .collect();
    let null = 20.0 * (rms(&err) / rms(&take.audio)).log10();
    println!("null {null:.1} dB, latency {lag}");
    assert!(null < -40.0 && lag <= 1200);
    for more in [
        [("speed", 0.0f32), ("transpose", 0.0)],
        [("speed", 0.0), ("transpose", 5.0)],
        [("speed", 20.0), ("transpose", -7.0)],
        [("speed", 20.0), ("transpose", 12.0)],
    ] {
        let ports: Vec<(&str, Vec<f32>)> = more.iter().map(|(n, v)| (*n, vec![*v])).collect();
        let ports: Vec<(&str, &[f32])> = ports.iter().map(|(n, v)| (*n, v.as_slice())).collect();
        let (out, _) = both("autotune", &take.audio, &ports);
        let y = &out[0];
        println!(
            "{more:?}: step {:.4} vs {:.4}, peak {:.3} vs {:.3}",
            step(y),
            step(&take.audio),
            peak(y),
            peak(&take.audio)
        );
        assert!(step(y) < 1.6 * step(&take.audio));
        // The "s" passes in place.
        let l = best_lag(&take.audio, y, 50_500, 3000, 2400);
        assert_eq!(l, lag);
        assert!(peak(&y[102_000..]) < 1e-4, "tail {}", peak(&y[102_000..]));
    }
    let zeros = vec![0.0; 24_000];
    let (out, _) = both("autotune", &zeros, &[]);
    assert_eq!(peak(&out[0]), 0.0);
}

#[test]
fn autotune_obeys_note_speed_and_humanize() {
    let n = 96_000;
    let take = sing(SR, 2.0, AH, |t| Sound::Voice(vibrato(57.2, t)));
    let melody: Vec<f32> = (0..n)
        .map(|i| if i < 48_000 { 60.0 } else { 55.0 })
        .collect();
    let (out, _) = both(
        "autotune",
        &take.audio,
        &[("speed", &[0.0]), ("humanize", &[0.0]), ("note", &melody)],
    );
    for (at, m) in notes(&out[0], 9600, 90_000) {
        if (46_000..53_000).contains(&at) {
            continue;
        }
        let want = if at < 48_000 { 60.0 } else { 55.0 };
        assert!((m - want).abs() < 0.08, "{at}: {m} instead of {want}");
    }
    // Vibrato depth that survives, and the mean, on a held note.
    let depth = |speed: f32, humanize: f32| {
        let (out, _) = both(
            "autotune",
            &take.audio,
            &[("speed", &[speed]), ("humanize", &[humanize])],
        );
        let v: Vec<f32> = notes(&out[0], 38_400, 90_000).iter().map(|n| n.1).collect();
        let (lo, hi) = v
            .iter()
            .fold((999.0f32, 0.0f32), |(a, b), x| (a.min(*x), b.max(*x)));
        (hi - lo, v.iter().sum::<f32>() / v.len() as f32)
    };
    let (hard, slow, human) = (depth(0.0, 0.0), depth(400.0, 0.0), depth(0.0, 1.0));
    println!("vibrato left: hard {hard:?}, slow {slow:?}, humanized {human:?}");
    assert!(hard.0 < 0.1 && slow.0 > 0.6 && human.0 > 0.6);
    assert!((slow.1 - 57.0).abs() < 0.1 && (human.1 - 57.0).abs() < 0.1);
}

#[test]
fn stereo_stays_linked() {
    let take = phrase(55.0, AH);
    let half: Vec<f32> = take.audio.iter().map(|x| 0.4 * x).collect();
    let mut k = build("autotune");
    let out = run(
        "autotune",
        k.as_mut(),
        &[
            ("left", &take.audio),
            ("right", &half),
            ("transpose", &[3.0]),
        ],
        half.len(),
    );
    assert!(
        out[0]
            .iter()
            .zip(&out[1])
            .all(|(l, r)| (0.4 * l - r).abs() < 1e-4)
    );
}

#[test]
fn harmony_sings_the_right_intervals() {
    // C major: E, F, G sung a little flat.
    let take = sing(SR, 2.4, AH, |t| {
        Sound::Voice([52.0, 53.0, 55.0][(t / 0.8) as usize] - 0.1)
    });
    for (steps, want) in [
        (2.0, [55.0, 57.0, 59.0]),
        (4.0, [59.0, 60.0, 62.0]),
        (-3.0, [47.0, 48.0, 50.0]),
        (7.0, [64.0, 65.0, 67.0]),
    ] {
        let mut k = build("harmony");
        let out = run(
            "harmony",
            k.as_mut(),
            &[
                ("in", &take.audio),
                ("dry", &[0.0]),
                ("steps 1", &[steps]),
                ("level 1", &[1.0]),
                ("level 2", &[0.0]),
                ("level 3", &[0.0]),
                ("tight", &[1.0]),
                ("humanize", &[0.0]),
            ],
            take.audio.len(),
        );
        for (i, w) in want.iter().enumerate() {
            let at = i * 38_400 + 12_000;
            for (_, n) in notes(&out[0], at, at + 20_000) {
                assert!(
                    (n - w).abs() < 0.08,
                    "steps {steps}, part {i}: {n} instead of {w}"
                );
            }
        }
        assert!(rms(&out[0]) > 2.0 * rms(&out[1]), "voice 1 sits left");
    }
    let mut k = build("harmony");
    let out = run(
        "harmony",
        k.as_mut(),
        &[("in", &take.audio)],
        take.audio.len(),
    );
    println!(
        "harmony level {:.3} from {:.3}, step {:.3} from {:.3}",
        rms(&out[0]),
        rms(&take.audio),
        step(&out[0]),
        step(&take.audio)
    );
    assert!(step(&out[0]) < 3.0 * step(&take.audio));
}

#[test]
fn track_kernel_reports() {
    let take = phrase(57.0, AH);
    let mut k = build("pitch.track");
    let out = run(
        "pitch.track",
        k.as_mut(),
        &[("in", &take.audio)],
        take.audio.len(),
    );
    let lag = 1150;
    let (err, found) = errors(&out[0], &out[2], &take.note, lag);
    let mean = err.iter().map(|e| e.abs()).sum::<f32>() / err.len() as f32;
    println!("mean {mean:.1} cents, found {found}");
    assert!(mean < 6.0 && found > 0.99);
    let i = 30_000;
    assert!(
        (hz_to_note(out[1][i]) - out[0][i]).abs() < 0.01 && out[3][i] > 0.9 && out[4][i] > 0.05
    );
    // Bass mode hears a low E string.
    let cfg = Config {
        mode: 2,
        ..Config::default()
    };
    let mut k = make("pitch.track", &cfg, SR, &SamplePool::default());
    let e: Vec<f32> = (0..48_000)
        .map(|i| {
            (1..8)
                .map(|h| {
                    sin2pi((i as f64 * 41.2 / 48e3 * h as f64).fract() as f32) * 0.2 / h as f32
                })
                .sum()
        })
        .collect();
    let out = run("pitch.track", k.as_mut(), &[("in", &e)], 48_000);
    assert!(
        (out[1][40_000] - 41.2).abs() < 0.1 && out[2][40_000] == 1.0,
        "{}",
        out[1][40_000]
    );
}

const CHORD: [f32; 3] = [220.0, 277.18, 329.63];

fn chord(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            CHORD
                .iter()
                .map(|f| 0.2 * sin2pi((*f as f64 * i as f64 / 48e3).fract() as f32))
                .sum()
        })
        .collect()
}

/// Amplitudes at `freqs`, and everything else in dB below their power.
fn purity(y: &[f32], freqs: &[f32]) -> (Vec<f32>, f32) {
    let n = 32_768;
    let (bin, amp) = spectrum(&y[..n], SR);
    let tones: Vec<f32> = freqs.iter().map(|f| tone(&y[..n], *f, SR)).collect();
    let near = |k: usize| freqs.iter().any(|f| (k as f32 * bin - f).abs() < 4.5 * bin);
    // A Hann window spreads a tone's power over 1.5 bins.
    let junk: f32 = amp
        .iter()
        .enumerate()
        .filter(|(k, _)| !near(*k))
        .map(|(_, a)| a * a / 1.5)
        .sum();
    let good: f32 = tones.iter().map(|a| a * a).sum();
    (tones, 10.0 * (junk.max(1e-14) / good).log10())
}

#[test]
fn shifter_transposes_chords_cleanly() {
    let x = chord(60_000);
    for st in [-24.0f32, -12.0, -5.0, -0.5, 0.0, 0.3, 3.0, 7.0, 12.0, 24.0] {
        let (y, _) = both("pitch.shift", &x, &[("shift", &[st])]);
        let want = CHORD.map(|f| f * (st / 12.0).exp2());
        let (tones, junk) = purity(&y[0][12_000..], &want);
        println!("{st:+}: {tones:.3?} junk {junk:.1} dB");
        assert!(tones.iter().all(|a| (a / 0.2 - 1.0).abs() < 0.12) && junk < -24.0);
    }
}

#[test]
fn shifter_keeps_attacks_sharp_and_in_place() {
    // Damped 1.8 kHz pings.
    let x: Vec<f32> = (0..48_000)
        .map(|i| {
            let t = (i % 12_000) as f32 / SR;
            0.8 * (-t * 60.0).exp() * sin2pi((1800.0 * t).fract())
        })
        .collect();
    for (st, mix) in [(-7.0f32, 1.0f32), (5.0, 1.0), (12.0, 1.0)] {
        let (y, lag) = both("pitch.shift", &x, &[("shift", &[st]), ("mix", &[mix])]);
        for hit in [12_000, 24_000, 36_000] {
            let t0 = hit + lag;
            let before = rms(&y[0][t0 - 900..t0 - 150]);
            let after = rms(&y[0][t0..t0 + 750]);
            let from = rms(&x[hit..hit + 750]);
            println!(
                "{st}: pre-echo {:.1} dB, level {:.2}",
                20.0 * (before / after).log10(),
                after / from
            );
            assert!(before < 0.13 * after && after > 0.7 * from);
        }
    }
}

#[test]
fn shifter_can_keep_formants() {
    let take = sing(SR, 3.0, AH, |t| Sound::Voice(52.0 + 2.0 * (t * 4.0).sin()));
    let plain = formant_peak(&take.audio, 2440.0);
    for (keep, want) in [(0.0f32, 1.335f32), (1.0, 1.0)] {
        let (y, _) = both(
            "pitch.shift",
            &take.audio,
            &[("shift", &[5.0]), ("keep formants", &[keep])],
        );
        let r = formant_peak(&y[0][6000..], 2440.0 * want) / plain;
        println!(
            "keep {keep}: x{r:.3}, level {:.2}",
            rms(&y[0]) / rms(&take.audio)
        );
        assert!((r / want - 1.0).abs() < 0.05);
    }
}

#[test]
fn octaver_adds_octaves() {
    let mut k = build("octaver");
    let y = run(
        "octaver",
        k.as_mut(),
        &[("in", &sine(300.0, 0.5, SR, 60_000))],
        60_000,
    );
    for (o, r) in [(1, 0.5f32), (2, 0.25), (3, 2.0)] {
        let (t, junk) = purity(&y[o][12_000..], &[300.0 * r]);
        println!("single x{r}: {t:.3?} junk {junk:.1}");
        assert!(t[0] > 0.4 && t[0] < 0.6 && junk < -40.0);
    }
    let burst: Vec<f32> = sine(300.0, 0.5, SR, 9600);
    let mut k = build("octaver");
    let y = run("octaver", k.as_mut(), &[("in", &burst)], 9600);
    let half = y[1].iter().position(|v| v.abs() > 0.25).unwrap();
    println!("sub at half level after {:.1} ms", half as f32 / 48.0);
    assert!(half < 1400);
    let mut k = build("octaver");
    let y = run("octaver", k.as_mut(), &[("in", &chord(60_000))], 60_000);
    for (o, r) in [(1, 0.5f32), (2, 0.25), (3, 2.0)] {
        let (t, junk) = purity(&y[o][12_000..], &CHORD.map(|f| f * r));
        println!("chord x{r}: {t:.3?} junk {junk:.1}");
    }
}

#[test]
fn freqshift_is_single_sideband() {
    for f in [60.0, 1000.0, 15_000.0] {
        let mut k = build("freqshift");
        let y = run(
            "freqshift",
            k.as_mut(),
            &[("in", &sine(f, 0.5, SR, 48_000)), ("shift", &[23.0])],
            48_000,
        );
        for (o, s) in [(0, 23.0), (1, -23.0)] {
            let y = &y[o][12_000..];
            assert!((tone(y, f + s, SR) - 0.5).abs() < 0.01);
            assert!(tone(y, f - s, SR) < 0.5e-3 && tone(y, f, SR) < 0.5e-3);
        }
    }
}

fn length_and_pitch(ratio: f64, st: f32) {
    let x: Vec<f32> = (0..72_000)
        .map(|i| {
            CHORD
                .iter()
                .map(|f| 0.2 * sin2pi((*f as f64 * i as f64 / 48e3).fract() as f32))
                .sum()
        })
        .collect();
    let r: Vec<f32> = x.iter().map(|v| -0.5 * v).collect();
    let s = Sample::stereo("c", SR, x, r);
    let y = stretch(&s, ratio, st);
    assert_eq!(y.len(), (72_000.0 * ratio).round() as usize);
    let mid = y.len() / 2;
    let len = 32_768.min(y.len() - 8000);
    let part = &y.left()[mid - len / 2..mid + len / 2];
    // Frequency from the phase drift between two halves, to well under a cent.
    for f in CHORD.map(|f| f * (st / 12.0).exp2()) {
        let a = tone(part, f, SR);
        let sharp = tone(part, f * 1.0017, SR);
        let flat = tone(part, f / 1.0017, SR);
        println!("x{ratio} {st:+}: {f:.1} Hz level {a:.3} (±3 cents {flat:.3} {sharp:.3})");
        assert!((a / 0.2 - 1.0).abs() < 0.1 && a >= sharp * 0.999 && a >= flat * 0.999);
    }
    let (l, r) = (y.left(), y.right());
    assert!(
        l.iter().zip(r).all(|(l, r)| (l * -0.5 - r).abs() < 2e-3),
        "stereo image moved"
    );
}

#[test]
fn stretch_is_exact() {
    for (ratio, st) in [
        (0.5, 0.0),
        (0.8, 0.0),
        (1.0, 3.0),
        (1.25, 0.0),
        (2.0, 0.0),
        (1.5, -4.0),
        (3.0, 0.0),
    ] {
        length_and_pitch(ratio, st);
    }
    let one = Sample {
        bpm: Some(120.0),
        slices: vec![100],
        ..Sample::mono("x", SR, chord(5000))
    };
    let same = stretch(&one, 1.0, 0.0);
    assert_eq!(same, one);
    let slow = stretch(&one, 2.0, 0.0);
    assert!(slow.bpm == Some(60.0) && slow.slices == [200]);
    assert!(stretch(&Sample::mono("e", SR, vec![]), 2.0, 1.0).is_empty());
    let _ = stretch(&Sample::mono("e", SR, vec![0.5; 3]), 2.0, 1.0);
}

#[test]
fn stretch_keeps_hits_sharp_and_on_the_beat() {
    // Clicks with a tonal bed, a hit every quarter second.
    let x: Vec<f32> = (0..96_000)
        .map(|i| {
            let k = i % 12_000;
            let hit = if i >= 12_000 {
                0.7 * (-(k as f32) / 300.0).exp() * sin2pi((k as f32 * 0.043).fract())
            } else {
                0.0
            };
            hit + 0.1 * sin2pi((i as f32 * 0.005).fract())
        })
        .collect();
    let sharpness = |x: &[f32], at: usize| {
        let e = |a: usize, b: usize| rms(&x[a..b]);
        (e(at, at + 240), e(at - 480, at - 120))
    };
    let s = Sample::mono("hits", SR, x.clone());
    for ratio in [0.6, 0.85, 1.3, 2.0] {
        let y = stretch(&s, ratio, 0.0);
        for hit in 1..8 {
            let at = (hit as f64 * 12_000.0 * ratio) as usize;
            let (a, b) = sharpness(&x, hit * 12_000);
            let (c, d) = sharpness(y.left(), at);
            println!(
                "x{ratio} hit {hit}: attack {:.2} of the original, before it {:.3} vs {:.3}",
                c / a,
                d,
                b
            );
            assert!((c / a - 1.0).abs() < 0.2 && d < b * 1.6);
        }
    }
}

#[test]
fn offline_curve_matches_the_song() {
    let take = phrase(57.0, EE);
    let curve = track_pitch(&take.audio, SR);
    let mut worst = 0.0f32;
    for p in &curve {
        let i = (p.time * SR) as usize;
        let around = &take.note[i.saturating_sub(1500)..(i + 1500).min(take.note.len())];
        if around.iter().all(|n| *n > 0.0) {
            assert!(p.voiced, "lost at {}", p.time);
            worst = worst.max((p.note - take.note[i]).abs());
        }
        if around.iter().all(|n| *n == 0.0) {
            assert!(!p.voiced, "imagined at {}", p.time);
        }
    }
    println!(
        "{} points, worst {worst:.3} st, note {:.1} Hz",
        curve.len(),
        note_to_hz(57.0)
    );
    assert!(worst < 0.1 && curve.len() > 400);
    assert!(track_pitch(&[], SR).is_empty());
}

#[test]
fn tracker_survives_leaps_slides_and_strong_harmonics() {
    // First formant exactly on the second harmonic, 60 Hz wide: the classic
    // octave trap. Then octave leaps and a fast slide.
    let trap = &[(note_to_hz(57.0) * 2.0, 60.0), (1800.0, 120.0)];
    let score = |t: f32| match t {
        t if t < 0.6 => 57.0,
        t if t < 1.0 => 69.0,
        t if t < 1.4 => 57.0,
        t if t < 1.55 => 57.0 + (t - 1.4) * 60.0,
        _ => 66.0,
    };
    let take = sing(SR, 2.0, trap, |t| Sound::Voice(score(t)));
    let curve = |x: &[f32]| {
        let mut t = Tracker::new(SR, 65.0, 1100.0);
        let mut f = vec![];
        for v in x {
            if t.push(*v) {
                f.push(*t.latest());
            }
        }
        f
    };
    let (mut late, mut wrong) = (0.0f64, 0);
    for f in curve(&take.audio) {
        let s = f.time / SR as f64;
        if !(0.05..1.95).contains(&s) {
            continue;
        }
        let want = score(s as f32);
        if (f.note - want).abs() < 1.0 && f.voiced {
            continue;
        }
        wrong += 1;
        let since = [0.6, 1.0]
            .iter()
            .map(|c| s - c)
            .filter(|d| *d > -0.03)
            .fold(9.0, f64::min);
        assert!(
            since < 0.06,
            "wrong at {s:.3}: {} instead of {want}",
            f.note
        );
        late = late.max(since);
    }
    println!(
        "{wrong} frames wrong, settled within {:.0} ms of a leap",
        late * 1e3
    );
}

#[test]
fn modulating_ports_is_smooth() {
    let n = 96_000;
    let x = sine(500.0, 0.5, SR, n);
    let lfo = |hz: f32, depth: f32| -> Vec<f32> {
        (0..n)
            .map(|i| depth * sin2pi((hz * i as f32 / SR).fract()))
            .collect()
    };
    let above = |y: &[f32]| {
        let (bin, amp) = spectrum(&y[20_000..20_000 + 65_536], SR);
        20.0 * amp
            .iter()
            .enumerate()
            .filter(|(k, _)| *k as f32 * bin > 1500.0)
            .map(|(_, a)| a * a)
            .sum::<f32>()
            .sqrt()
            .max(1e-9)
            .log10()
    };
    let (y, _) = both("pitch.shift", &x, &[("shift", &lfo(5.0, 2.0))]);
    println!("pitch.shift vibrato: {:.1} dB above 1.5 kHz", above(&y[0]));
    assert!(above(&y[0]) < -50.0);
    for port in ["transpose", "formant"] {
        let (y, _) = both(
            "autotune",
            &x,
            &[("amount", &[0.0]), (port, &lfo(3.0, 4.0))],
        );
        println!("autotune {port}: {:.1} dB", above(&y[0]));
        assert!(above(&y[0]) < -38.0);
    }
}

#[test]
fn autotune_reports_for_the_display() {
    let take = sing(SR, 1.0, AH, |_| Sound::Voice(57.3));
    let mut k = build("autotune");
    let _ = run(
        "autotune",
        k.as_mut(),
        &[
            ("left", &take.audio),
            ("right", &take.audio),
            ("speed", &[0.0]),
            ("humanize", &[0.0]),
        ],
        take.audio.len(),
    );
    let mut t = [0.0; 8];
    assert_eq!(k.telemetry(&mut t), 5);
    assert!(
        (t[0] - 57.3).abs() < 0.05
            && t[1] == 57.0
            && (t[2] - 57.0).abs() < 1e-3
            && t[3] > 0.95
            && t[4] == 1.0,
        "{t:?}"
    );
}
