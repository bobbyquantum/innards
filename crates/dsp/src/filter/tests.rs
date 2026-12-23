use crate::kernel::Rng;
use crate::testkit::*;
use crate::{Config, KernelSpec, SamplePool};

const SR: f32 = 48_000.0;

fn mode(m: u32) -> Config {
    Config { mode: m, ..Default::default() }
}

/// Run `kind` with constant parameters over an input signal.
fn through(kind: &str, cfg: &Config, params: &[(&str, f32)], x: &[f32], sr: f32) -> Vec<Vec<f32>> {
    let mut k = make(kind, cfg, sr, &SamplePool::default());
    let vals: Vec<(&str, [f32; 1])> = params.iter().map(|(n, v)| (*n, [*v])).collect();
    let input = KernelSpec::new(kind).def().unwrap().inputs[0].name;
    let mut ins: Vec<(&str, &[f32])> = vals.iter().map(|(n, v)| (*n, v.as_slice())).collect();
    ins.push((input, x));
    run(kind, k.as_mut(), &ins, x.len())
}

/// Small-signal gain in dB of output `out` at `hz`.
fn gain_db(kind: &str, cfg: &Config, params: &[(&str, f32)], out: usize, hz: f32) -> f32 {
    let x = sine(hz, 0.01, SR, 24_000);
    let y = through(kind, cfg, params, &x, SR);
    20.0 * (tone(&y[out][12_000..], hz, SR) / 0.01).max(1e-9).log10()
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

fn impulse(n: usize, a: f32) -> Vec<f32> {
    let mut x = vec![0.0; n];
    x[0] = a;
    x
}

fn cents(a: f32, b: f32) -> f32 {
    1200.0 * (a / b).log2()
}

/// Frequency from positive zero crossings; precise for near-sines.
fn crossing_hz(x: &[f32], sr: f32) -> f32 {
    let mut at = Vec::new();
    for i in 1..x.len() {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            at.push(i as f64 - x[i] as f64 / (x[i] - x[i - 1]) as f64);
        }
    }
    if at.len() < 2 {
        return 0.0;
    }
    ((at.len() - 1) as f64 / (at[at.len() - 1] - at[0]) * sr as f64) as f32
}

/// A frequency on an FFT bin of 32768 frames whose aliases do not land on its
/// own harmonics.
const ODD: f32 = 1501.0 * SR / 32_768.0;

/// Everything below 20 kHz that is not a harmonic of [`ODD`], relative to the
/// fundamental, in dB.
fn alias_db(y: &[f32]) -> f32 {
    let (bw, amp) = spectrum(&y[..32_768], SR);
    let mut bad = 0.0f32;
    for (i, a) in amp.iter().enumerate().take((20_000.0 / bw) as usize).skip(4) {
        let d = i % 1501;
        if d.min(1501 - d) > 3 {
            bad += a * a;
        }
    }
    db(bad.sqrt() / amp[1501])
}

#[test]
fn svf_matches_theory() {
    let warp = |f: f32| (std::f32::consts::PI * f / SR).tan();
    for (fc, r) in [(200.0, 0.0), (1000.0, 0.5), (1000.0, 0.9), (9000.0, 0.7)] {
        let k = 2.0 - 2.0 * r;
        for hz in [50.0, 200.0, 700.0, 1000.0, 4000.0, 12_000.0] {
            let u = warp(hz) / warp(fc);
            let den = (1.0 - u * u).hypot(k * u);
            let want = [1.0, u, u * u, (1.0 - u * u).abs()].map(|n| db(n / den));
            for (o, w) in want.into_iter().enumerate() {
                if w > -70.0 {
                    let got = gain_db("svf", &mode(0), &[("cutoff", fc), ("resonance", r)], o, hz);
                    assert!((got - w).abs() < 0.15, "fc {fc} r {r} hz {hz} out {o}: {got} vs {w}");
                }
            }
        }
    }
}

#[test]
fn svf_edge_of_self_oscillation() {
    for fc in [110.0, 1000.0, 7000.0] {
        let ring = |r: f32| through("svf", &mode(0), &[("cutoff", fc), ("resonance", r)], &impulse(96_000, 1.0), SR);
        let y = &ring(1.0)[1];
        let (a, b) = (rms(&y[24_000..48_000]), rms(&y[72_000..]));
        // Only the amplitude limiter, which fades with level, eats the ring.
        assert!(b > a * 0.6, "{fc}: ring dies {a} {b}");
        let y = &ring(1.05)[0];
        let hz = crossing_hz(&y[72_000..], SR);
        println!("svf {fc}: self-oscillation {:.2} cents, peak {:.2}", cents(hz, fc), peak(&y[72_000..]));
        assert!(cents(hz, fc).abs() < 3.0 + fc / 300.0, "{fc}: {hz}");
        assert!((0.3..1.6).contains(&peak(&y[72_000..])));
    }
    // A loud sine right on the resonance stays bounded.
    let y = through("svf", &mode(0), &[("cutoff", 1000.0), ("resonance", 1.0)], &sine(1000.0, 1.0, SR, 96_000), SR);
    assert!(peak(&y[0]) < 3.5, "{}", peak(&y[0]));
}

#[test]
fn svf_drive_is_level_and_clean() {
    let x = sine(ODD, 0.5, SR, 65_536);
    for d in [0.0, 0.05, 0.3, 0.6, 1.0] {
        let y = through("svf", &mode(0), &[("cutoff", 20_000.0), ("resonance", 0.3), ("drive", d)], &x, SR);
        let a = alias_db(&y[0][8192..]);
        println!("svf drive {d}: level {:.2} dB, alias {a:.1} dB", db(rms(&y[0][8192..]) / rms(&x)));
        assert!(db(rms(&y[0][8192..]) / rms(&x)).abs() < 3.0);
        assert!(a < -45.0, "drive {d}: alias {a}");
    }
    // The saturator does not dull small signals.
    let g = gain_db("svf", &mode(0), &[("cutoff", 20_000.0), ("resonance", 0.3), ("drive", 0.1)], 0, 8000.0)
        - gain_db("svf", &mode(0), &[("cutoff", 20_000.0), ("resonance", 0.3)], 0, 8000.0);
    assert!(g.abs() < 0.3, "{g}");
}

#[test]
fn cutoff_modulation_has_no_zipper() {
    // A slow, wide sweep must not add anything between the harmonics that a
    // per-block update would.
    let n = 65_536;
    let x = sine(375.0, 0.5, SR, n);
    let sweep: Vec<f32> = (0..n).map(|i| 1500.0 * 2f32.powf((i as f32 / n as f32 * 6.283 * 2.0).sin())).collect();
    for (kind, r) in [("svf", 0.5), ("ladder", 0.4), ("acid", 0.4)] {
        let mut k = make(kind, &mode(0), SR, &SamplePool::default());
        let y = run(kind, k.as_mut(), &[("in", &x), ("cutoff", &sweep), ("resonance", &[r]), ("drive", &[0.0])], n);
        let (bw, amp) = spectrum(&y[0], SR);
        let at = |lo: f32, hi: f32| amp[(lo / bw) as usize..(hi / bw) as usize].iter().fold(0.0f32, |m, a| m.max(*a));
        let floor = db(at(12_100.0, 12_300.0) / at(300.0, 450.0));
        println!("{kind}: sweep floor {floor:.1} dB");
        assert!(floor < -95.0, "{kind} {floor}");
    }
}

#[test]
fn ladder_slope_and_bass() {
    let p = |r: f32, bass: f32| [("cutoff", 1000.0), ("resonance", r), ("bass", bass)];
    let g = |r, bass, o, hz| gain_db("ladder", &mode(0), &p(r, bass), o, hz);
    assert!(g(0.0, 0.5, 0, 50.0).abs() < 0.3, "{}", g(0.0, 0.5, 0, 50.0));
    assert!((g(0.0, 0.5, 0, 1000.0) + 12.04).abs() < 0.3);
    assert!((g(0.0, 0.5, 0, 8000.0) - g(0.0, 0.5, 0, 4000.0) + 24.0).abs() < 2.5);
    assert!((g(0.0, 0.5, 1, 1000.0) + 6.02).abs() < 0.3);
    assert!((g(0.0, 0.5, 2, 1000.0)).abs() < 0.3, "bp {}", g(0.0, 0.5, 2, 1000.0));
    assert!((g(0.0, 0.5, 3, 12_000.0)).abs() < 1.0, "hp {}", g(0.0, 0.5, 3, 12_000.0));
    assert!((g(0.0, 0.5, 3, 125.0) + 72.0).abs() < 4.0, "hp {}", g(0.0, 0.5, 3, 125.0));
    // Full compensation keeps the bass, none loses 1/(1+r).
    assert!(g(0.8, 1.0, 0, 50.0).abs() < 0.5);
    assert!((g(0.8, 0.0, 0, 50.0) + 12.8).abs() < 0.5, "{}", g(0.8, 0.0, 0, 50.0));
    let a = |r, bass, hz| gain_db("acid", &mode(0), &[("cutoff", 1000.0), ("resonance", r), ("bass", bass), ("drive", 0.0)], 0, hz);
    assert!(a(0.0, 0.5, 20.0).abs() < 0.3);
    assert!(a(0.8, 1.0, 20.0).abs() < 0.5, "{}", a(0.8, 1.0, 20.0));
    assert!(a(0.8, 0.5, 1000.0) - a(0.8, 0.5, 50.0) > 10.0);
}

#[test]
fn ladders_sing_in_tune() {
    for kind in ["ladder", "acid"] {
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            for fc in [55.0, 220.0, 880.0, 3520.0, 9000.0, 14_000.0] {
                let y = through(kind, &mode(0), &[("cutoff", fc), ("resonance", 1.0), ("drive", 0.0)], &impulse(3 * sr as usize, 1.0), sr);
                let tail = &y[0][2 * sr as usize..];
                let c = cents(crossing_hz(tail, sr), fc);
                println!("{kind} sr {sr} fc {fc}: {c:.1} cents, peak {:.3}", peak(tail));
                assert!(c.abs() < 4.0 && (0.2..0.6).contains(&peak(tail)), "{kind} {fc}: {c} cents, peak {}", peak(tail));
            }
        }
    }
}

#[test]
fn self_oscillation_starts_from_silence() {
    for (kind, r) in [("svf", 1.1), ("ladder", 1.0), ("acid", 1.0)] {
        let y = through(kind, &mode(0), &[("cutoff", 440.0), ("resonance", r)], &[0.0; 96_000], SR);
        assert!(peak(&y[0][72_000..]) > 0.1, "{kind}");
        let y = through(kind, &mode(0), &[("resonance", 0.8)], &[0.0; 4800], SR);
        assert_eq!(peak(&y[0]), 0.0, "{kind}");
    }
}

#[test]
fn ladder_drive_level_and_aliasing() {
    let x = sine(ODD, 0.5, SR, 65_536);
    for kind in ["ladder", "acid"] {
        for d in [0.0, 0.3, 0.6, 1.0] {
            let y = through(kind, &mode(0), &[("cutoff", 12_000.0), ("resonance", 0.2), ("drive", d)], &x, SR);
            let y = &y[0][8192..];
            let a = alias_db(y);
            println!("{kind} drive {d}: level {:.2} dB, h3 {:.1} dB, alias {a:.1} dB", db(rms(y) / rms(&x)), db(tone(y, 3.0 * ODD, SR) / tone(y, ODD, SR)));
            assert!(a < -55.0, "{kind} drive {d}: alias {a}");
            assert!(db(rms(y) / rms(&x)).abs() < 5.0);
        }
    }
}

#[test]
fn comb_is_in_tune_and_decays_right() {
    for hz in [55.0, 220.0, 1234.5, 4000.0] {
        for damp in [0.0, 0.2, 0.6] {
            let y = through("comb", &mode(0), &[("freq", hz), ("feedback", 0.98), ("damp", damp)], &impulse(48_000, 1.0), SR);
            if damp > 0.5 && hz > 1000.0 {
                continue; // hardly rings, so its peak says little
            }
            // Strongest response near the target on a fine grid.
            let (mut best, mut at) = (0.0, 0.0);
            for c in -60..=60 {
                let f = hz * 2f32.powf(c as f32 * 0.5 / 1200.0);
                let t = tone(&y[1], f, SR);
                if t > best {
                    (best, at) = (t, c as f32 * 0.5);
                }
            }
            println!("comb {hz} damp {damp}: {at} cents");
            assert!(at.abs() <= 2.0, "{hz} damp {damp}: {at} cents");
        }
    }
    // Decay: feedback^periods.
    let y = through("comb", &mode(0), &[("freq", 480.0), ("feedback", 0.95), ("damp", 0.0)], &impulse(48_000, 1.0), SR);
    let env = |p: usize| peak(&y[1][p * 100 - 50..p * 100 + 50]);
    let got = env(41) / env(1);
    assert!((db(got) - db(0.95f32.powi(40))).abs() < 0.1, "{got}");
    // Full feedback with a resonant sine stays bounded.
    let y = through("comb", &mode(0), &[("freq", 480.0), ("feedback", 1.0), ("damp", 0.0)], &sine(480.0, 1.0, SR, 96_000), SR);
    assert!(peak(&y[1]) < 6.0);
}

#[test]
fn vowels_have_their_formants() {
    let mut rng = Rng::new(3);
    let x: Vec<f32> = (0..96_000).map(|_| rng.bipolar() * 0.5).collect();
    for (v, f1, f2) in [(0.0, 660.0f32, 1100.0f32), (2.0, 290.0, 2050.0), (3.0, 420.0, 820.0)] {
        let g = |hz| gain_db("formant", &mode(0), &[("vowel", v)], 0, hz);
        let dip = g((f1 * f2).sqrt());
        println!("vowel {v}: F1 {:.1} F2 {:.1} dip {dip:.1} dB", g(f1), g(f2));
        assert!(g(f1) > dip + 6.0 && g(f2) > dip + 2.0, "vowel {v}");
    }
    // Noise in, usable level out for every position.
    for v in 0..=8 {
        for focus in [0.0, 0.5, 1.0] {
            let y = through("formant", &mode(0), &[("vowel", v as f32 * 0.5), ("focus", focus)], &x, SR);
            let saw: Vec<f32> = (0..48_000).map(|i| (i as f32 * 110.0 / SR).fract() - 0.5).collect();
            let z = through("formant", &mode(0), &[("vowel", v as f32 * 0.5), ("focus", focus)], &saw, SR);
            println!("vowel {} focus {focus}: noise {:.1} dB, saw {:.1} dB", v as f32 * 0.5, db(rms(&y[0]) / rms(&x)), db(rms(&z[0]) / rms(&saw)));
        }
    }
}

/// Analog magnitude in dB of the prototypes the EQ promises.
fn analog(shape: u32, x: f64, gain: f64, q: f64) -> f64 {
    let a = 10f64.powf(gain / 40.0);
    let x2 = x * x;
    let s = a.sqrt() / q * x;
    let (n, d, k) = match shape {
        0 => ((1.0 - x2, x * a / q), (1.0 - x2, x / a / q), 1.0),
        1 => ((a - x2, s), (1.0 - a * x2, s), a),
        2 => ((1.0 - a * x2, s), (a - x2, s), a),
        3 => ((x2, 0.0), (1.0 - x2, x / q), 1.0),
        _ => ((1.0, 0.0), (1.0 - x2, x / q), 1.0),
    };
    20.0 * (k * n.0.hypot(n.1) / d.0.hypot(d.1)).log10()
}

#[test]
fn eq_follows_the_analog_curve_to_the_top() {
    let mut worst = [0.0f32; 5];
    for m in 0..5 {
        for f0 in [100.0, 1000.0, 8000.0, 14_000.0] {
            for gain in [-12.0, 6.0, 12.0] {
                for q in [0.5, 0.707, 3.0] {
                    if (m > 0 && q > 1.0) || (m > 2 && gain != 6.0) {
                        continue;
                    }
                    for hz in [40.0, 100.0, 500.0, 1000.0, 3000.0, 8000.0, 12_000.0, 16_000.0, 20_000.0] {
                        let want = analog(m, (hz / f0) as f64, gain as f64, q as f64) as f32;
                        if want < -40.0 {
                            continue;
                        }
                        let got = gain_db("eqband", &mode(m), &[("freq", f0), ("gain", gain), ("q", q)], 0, hz);
                        let e = (got - want).abs();
                        if e > worst[m as usize] {
                            worst[m as usize] = e;
                            println!("mode {m} f0 {f0} gain {gain} q {q} at {hz}: {got:.2} vs {want:.2}");
                        }
                    }
                }
            }
        }
    }
    println!("worst error bell, low shelf, high shelf, low cut, high cut: {worst:?}");
    for (m, limit) in [0.8, 0.8, 0.8, 1.2, 1.2].into_iter().enumerate() {
        assert!(worst[m] < limit, "mode {m}: {}", worst[m]);
    }
}

#[test]
fn eq8_flat_by_default_and_curve_export_is_true() {
    let x: Vec<f32> = { let mut r = Rng::new(1); (0..4000).map(|_| r.bipolar()).collect() };
    let y = through("eq8", &mode(1), &[], &x, SR);
    assert!(y[0].iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-6));

    let p = [
        ("low cut", 60.0), ("low gain", 4.0), ("freq 1", 250.0), ("gain 1", -6.0), ("q 1", 2.0),
        ("freq 3", 3000.0), ("gain 3", 5.0), ("high gain", -4.0), ("high cut", 15_000.0), ("output", 2.0),
    ];
    let mut k = make("eq8", &mode(1), SR, &SamplePool::default());
    let vals: Vec<(&str, [f32; 1])> = p.iter().map(|(n, v)| (*n, [*v])).collect();
    let ins: Vec<(&str, &[f32])> = vals.iter().map(|(n, v)| (*n, v.as_slice())).collect();
    run("eq8", k.as_mut(), &ins, 256);
    let mut t = [0.0; 64];
    assert_eq!(k.telemetry(&mut t), super::EQ_CURVE_POINTS);
    for i in (0..48).step_by(5) {
        let hz = super::eq_curve_hz(i);
        let got = gain_db("eq8", &mode(1), &p, 0, hz);
        assert!((got - t[i]).abs() < 0.2, "{hz}: {got} vs {}", t[i]);
    }
    // Cut slopes per mode, an octave below.
    for (m, slope) in [(0, 12.3), (1, 24.1), (2, 48.2)] {
        let g = gain_db("eq8", &mode(m), &[("low cut", 800.0)], 0, 400.0);
        assert!((g + slope).abs() < 0.4, "mode {m}: {g}");
        let g = gain_db("eq8", &mode(m), &[("low cut", 800.0)], 0, 800.0);
        assert!((g + 3.01).abs() < 0.2, "mode {m}: {g}");
    }
}

#[test]
fn eq_moves_without_clicks() {
    // Jump a band by 12 dB in the middle of a low sine: the output may not
    // step by more than the ramp allows.
    let n = 9600;
    let x = sine(100.0, 0.5, SR, n);
    let gain: Vec<f32> = (0..n).map(|i| if i < 4803 { 0.0 } else { 12.0 }).collect();
    let mut k = make("eqband", &mode(0), SR, &SamplePool::default());
    let y = run("eqband", k.as_mut(), &[("in", &x), ("freq", &[100.0]), ("gain", &gain), ("q", &[0.7])], n);
    let jump = y[0].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    println!("largest step {jump}");
    assert!(jump < 0.04, "{jump}");
}

#[test]
fn crossover_sums_flat_with_steep_bands() {
    for hz in [50.0, 200.0, 700.0, 2500.0, 10_000.0] {
        let x = sine(hz, 0.5, SR, 24_000);
        let y = through("crossover", &mode(0), &[], &x, SR);
        let sum: Vec<f32> = (0..x.len()).map(|i| y[0][i] + y[2][i] + y[4][i]).collect();
        let g = db(tone(&sum[12_000..], hz, SR) / 0.5);
        assert!(g.abs() < 0.02, "{hz}: {g}");
    }
    let g = |o, hz| gain_db("crossover", &mode(0), &[], o, hz);
    assert!((g(0, 200.0) + 6.02).abs() < 0.1 && (g(0, 800.0) + 48.0).abs() < 1.5, "{}", g(0, 800.0));
    assert!((g(4, 2500.0) + 6.02).abs() < 0.1 && (g(4, 625.0) + 48.0).abs() < 1.5, "{}", g(4, 625.0));
    assert!((g(2, 50.0) + 48.0).abs() < 1.5);
}

#[test]
fn small_filters() {
    let t = |tilt, hz| gain_db("tilt", &mode(0), &[("tilt", tilt)], 0, hz);
    assert!((t(6.0, 20_000.0) - 6.0).abs() < 0.2 && (t(6.0, 25.0) + 6.0).abs() < 0.2);
    assert!(t(-9.0, 700.0).abs() < 0.05 && t(0.0, 5000.0).abs() < 0.01);

    let mut x = sine(100.0, 0.2, SR, 96_000);
    x.iter_mut().for_each(|v| *v += 0.5);
    let y = &through("dcblock", &mode(0), &[], &x, SR)[0][48_000..];
    assert!((y.iter().sum::<f32>() / y.len() as f32).abs() < 1e-4);
    assert!((tone(y, 100.0, SR) - 0.2).abs() < 0.002);

    for hz in [100.0, 800.0, 9000.0] {
        assert!(gain_db("allpass", &mode(4), &[], 0, hz).abs() < 0.01);
    }
    // Two stages against the dry signal: a notch at the frequency.
    let x = sine(800.0, 0.5, SR, 24_000);
    let y = through("allpass", &mode(2), &[("freq", 800.0)], &x, SR);
    let mix: Vec<f32> = y[0].iter().zip(&x).map(|(a, b)| a + b).collect();
    assert!(peak(&mix[12_000..]) < 1e-3);
}

#[test]
fn filters_sleep_in_silence_and_wake_up_unchanged() {
    // A burst, a second of silence (long enough to fall asleep), a burst.
    let burst = sine(220.0, 0.5, SR, 9600);
    let mut x = burst.clone();
    x.resize(57_600, 0.0);
    x.extend(&burst);
    let tones = [("cutoff", 900.0), ("resonance", 0.6)];
    for (kind, p) in [("ladder", &tones[..]), ("acid", &tones), ("formant", &[("vowel", 1.3)]), ("comb", &[("freq", 311.0)])] {
        let y = &through(kind, &mode(0), p, &x, SR)[0];
        assert!(y[50_000..57_600].iter().all(|v| *v == 0.0), "{kind} never slept");
        let d = (0..9600).map(|i| (y[i] - y[57_600 + i]).abs()).fold(0.0, f32::max);
        assert!(d < 1e-3, "{kind} woke up different by {d}");
    }
    // Singing on its own must still work from silence.
    for kind in ["ladder", "acid"] {
        let y = &through(kind, &mode(0), &[("cutoff", 900.0), ("resonance", 1.0)], &vec![0.0; 96_000], SR)[0];
        assert!(rms(&y[80_000..]) > 0.01, "{kind} is asleep at full resonance");
    }
}

/// A loop that ran away leaves enormous numbers in a filter. Once the loop is
/// mended the filter has to come back at once, not after minutes.
#[test]
fn every_filter_recovers_from_a_blow() {
    let mut x = vec![0.0; 96_000];
    x[..4800].iter_mut().enumerate().for_each(|(i, x)| *x = if i / 50 % 2 == 0 { 1e9 } else { -1e9 });
    for def in crate::kernel::registry().filter(|d| d.group == "filter") {
        let modes = if def.kind == "allpass" { 1 } else { 4 };
        for m in 0..modes {
            let y = through(def.kind, &mode(m), &[], &x, SR);
            for (o, y) in y.iter().enumerate() {
                let left = peak(&y[52_800..]);
                assert!(left < 0.01, "{} mode {m} output {o}: {left} a second later", def.kind);
            }
        }
    }
}
