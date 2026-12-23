use crate::pitch::sing::{AH, EE, Sound, sing};
use crate::testkit::*;
use crate::{Config, SamplePool};

const SR: f32 = 48_000.0;

fn go(kind: &str, inputs: &[(&str, &[f32])], n: usize) -> (Vec<Vec<f32>>, usize) {
    let mut k = make(kind, &Config::default(), SR, &SamplePool::default());
    let out = run(kind, k.as_mut(), inputs, n);
    (out, k.latency())
}

fn stereo(kind: &str, x: &[f32], more: &[(&str, &[f32])]) -> (Vec<Vec<f32>>, usize) {
    let mut inputs: Vec<(&str, &[f32])> = vec![("left", x), ("right", x)];
    inputs.extend_from_slice(more);
    go(kind, &inputs, x.len())
}

fn saw(hz: f32, amp: f32, n: usize) -> Vec<f32> {
    let top = (12_000.0 / hz) as usize;
    (0..n)
        .map(|i| {
            let p = i as f64 * hz as f64 / SR as f64;
            amp * 0.6
                * (1..=top)
                    .map(|h| crate::math::sin2pi((p * h as f64).fract() as f32) / h as f32)
                    .sum::<f32>()
        })
        .collect()
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// Power in a frequency range.
fn band(x: &[f32], lo: f32, hi: f32) -> f32 {
    let (bin, amp) = spectrum(x, SR);
    amp.iter()
        .enumerate()
        .filter(|(k, _)| (lo..hi).contains(&(*k as f32 * bin)))
        .map(|(_, a)| a * a)
        .sum::<f32>()
        .sqrt()
}

#[test]
fn vocoder_speaks_the_vowel() {
    let n = 48_000;
    let carrier = saw(110.0, 0.4, n);
    let speak = |vowel: &[(f32, f32)], formant: f32| {
        let v: Vec<f32> = sing(SR, 1.0, vowel, |_| Sound::Voice(45.0))
            .audio
            .iter()
            .map(|x| 0.3 * x)
            .collect();
        let (y, lag) = go(
            "vocoder",
            &[
                ("voice", &v),
                ("carrier l", &carrier),
                ("carrier r", &carrier),
                ("tilt", &[0.0]),
                ("formant", &[formant]),
            ],
            n,
        );
        assert_eq!(lag, 0);
        println!(
            "voice {:.3} -> {:.3}",
            rms(&v[24_000..]),
            rms(&y[0][24_000..])
        );
        assert!((0.4..2.5).contains(&(rms(&y[0][24_000..]) / rms(&v[24_000..]))));
        y[0][15_000..].to_vec()
    };
    let (ah, ee, big) = (speak(AH, 0.0), speak(EE, 0.0), speak(AH, 5.0));
    // Energy moves where the vowel's formants are.
    let mid = |x: &[f32]| db(band(x, 600.0, 1250.0) / band(x, 200.0, 400.0));
    let high = |x: &[f32]| db(band(x, 1900.0, 3300.0) / band(x, 600.0, 1250.0));
    println!(
        "mid ah {:.1} ee {:.1}, high ah {:.1} ee {:.1}",
        mid(&ah),
        mid(&ee),
        high(&ah),
        high(&ee)
    );
    assert!(mid(&ah) > mid(&ee) + 20.0 && high(&ee) > high(&ah) + 15.0);
    let above = |x: &[f32]| db(band(x, 1300.0, 1700.0) / band(x, 600.0, 900.0));
    assert!(
        above(&big) > above(&ah) + 6.0,
        "formant port: {} {}",
        above(&big),
        above(&ah)
    );
}

#[test]
fn vocoder_bands_follow() {
    // A tone in the voice opens its band and only its neighbourhood; it
    // opens and closes at the set speed.
    let n = 48_000;
    let v: Vec<f32> = sine(1000.0, 0.3, SR, n)
        .iter()
        .enumerate()
        .map(|(i, x)| {
            if (12_000..30_000).contains(&i) {
                *x
            } else {
                0.0
            }
        })
        .collect();
    let mut rng = crate::Rng::new(8);
    let noise: Vec<f32> = (0..n).map(|_| 0.3 * rng.bipolar()).collect();
    let mut k = make("vocoder", &Config::default(), SR, &SamplePool::default());
    let at = |x: &[f32], to: usize| x[..to].to_vec();
    let (v1, n1) = (at(&v, 28_000), at(&noise, 28_000));
    let y = run(
        "vocoder",
        k.as_mut(),
        &[
            ("voice", &v1),
            ("carrier l", &n1),
            ("carrier r", &n1),
            ("tilt", &[0.0]),
        ],
        28_000,
    );
    let mut t = [0.0; 64];
    assert_eq!(k.telemetry(&mut t), 28);
    let top = (0..28).max_by(|a, b| t[*a].total_cmp(&t[*b])).unwrap();
    println!(
        "levels {:?}",
        &t[..28].iter().map(|x| db(*x).round()).collect::<Vec<_>>()
    );
    assert!((0.2..0.4).contains(&t[top]));
    assert!((0..28usize).all(|b| b.abs_diff(top) < 5 || t[b] < 0.05 * t[top]));
    assert!(band(&y[0][16_000..], 800.0, 1200.0) > 20.0 * band(&y[0][16_000..], 3000.0, 3400.0));
    let (y, _) = go(
        "vocoder",
        &[("voice", &v), ("carrier l", &noise), ("carrier r", &noise)],
        n,
    );
    assert!(rms(&y[0][11_000..12_000]) < 1e-4);
    let steady = rms(&y[0][20_000..29_000]);
    assert!(
        rms(&y[0][12_480..13_440]) > 0.5 * steady,
        "opens within 10 ms"
    );
    assert!(rms(&y[0][40_000..]) < 0.01 * steady, "closes");
}

#[test]
fn vocoder_consonants_and_silence() {
    let n = 48_000;
    let s = sing(SR, 1.0, AH, |_| Sound::Hiss).audio;
    let dull = saw(110.0, 0.4, n);
    let inputs = |noise: &'static [f32]| {
        go(
            "vocoder",
            &[
                ("voice", &s),
                ("carrier l", &dull),
                ("carrier r", &dull),
                ("noise", noise),
                ("sibilance", noise),
            ],
            n,
        )
        .0
    };
    let (with, without) = (inputs(&[1.0]), inputs(&[0.0]));
    let hf = |x: &[f32]| band(&x[12_000..], 5000.0, 12_000.0);
    println!(
        "hiss {:.4} without {:.4}, source {:.4}",
        hf(&with[0]),
        hf(&without[0]),
        hf(&s)
    );
    assert!(hf(&with[0]) > 1.5 * hf(&without[0]) && hf(&with[0]) > 0.4 * hf(&s));
    // No carrier, no sound: noise must not leak.
    let (y, _) = go("vocoder", &[("voice", &s)], n);
    assert!(peak(&y[0]) < 1e-4);
}

#[test]
fn freeze_holds_a_steady_tone() {
    let n = 144_000;
    let x: Vec<f32> = (0..n)
        .map(|i| {
            if i < 48_000 {
                0.3 * crate::math::sin2pi((i as f32 * 0.00625).fract())
            } else {
                0.0
            }
        })
        .collect();
    let gate: Vec<f32> = (0..n)
        .map(|i| ((24_000..120_000).contains(&i)) as u8 as f32)
        .collect();
    let (y, lag) = stereo("spectral.freeze", &x, &[("freeze", &gate), ("dry", &[0.0])]);
    assert_eq!(lag, 0);
    assert!(peak(&y[0][..24_000]) < 1e-6);
    for a in [40_000, 80_000, 110_000] {
        let part = &y[0][a..a + 9600];
        println!("held {:.3}", tone(part, 300.0, SR));
        assert!((tone(part, 300.0, SR) - 0.3).abs() < 0.05);
    }
    assert!(peak(&y[0][130_000..]) < 1e-3);
}

#[test]
fn blur_smears_and_time_zero_is_clean() {
    let x: Vec<f32> = sine(500.0, 0.4, SR, 96_000)
        .iter()
        .enumerate()
        .map(|(i, x)| if i < 24_000 { *x } else { 0.0 })
        .collect();
    let (y, lag) = stereo("spectral.blur", &x, &[("time", &[0.0]), ("mix", &[1.0])]);
    let err: Vec<f32> = (5000..90_000).map(|i| y[0][i + lag] - x[i]).collect();
    assert!(rms(&err) < 1e-3, "{}", rms(&err));
    let (y, _) = stereo("spectral.blur", &x, &[("time", &[0.5]), ("mix", &[1.0])]);
    let level = |a: usize| rms(&y[0][a..a + 4800]);
    let drop = db(level(52_000) / level(28_000));
    println!("half a second later: {drop:.1} dB");
    // One time constant is 8.7 dB.
    assert!((-10.5..-7.0).contains(&drop));
}

#[test]
fn denoiser_learns_and_removes() {
    let mut rng = crate::Rng::new(3);
    let n = 144_000;
    let hiss: Vec<f32> = (0..n).map(|_| 0.02 * rng.bipolar()).collect();
    let tone_in: Vec<f32> = sine(700.0, 0.2, SR, n);
    let x: Vec<f32> = (0..n)
        .map(|i| hiss[i] + if i > 96_000 { tone_in[i] } else { 0.0 })
        .collect();
    let learn: Vec<f32> = (0..n)
        .map(|i| ((8000..48_000).contains(&i)) as u8 as f32)
        .collect();
    let (y, _) = stereo("spectral.gate", &x, &[("learn", &learn)]);
    let cut = db(rms(&y[0][60_000..90_000]) / rms(&hiss));
    let kept = tone(&y[0][110_000..], 700.0, SR);
    let rest = band(&y[0][110_000..], 2000.0, 20_000.0) / band(&x[110_000..], 2000.0, 20_000.0);
    println!(
        "noise {cut:.1} dB, tone {kept:.3}, noise beside the tone {:.1} dB",
        db(rest)
    );
    assert!(cut < -20.0 && (kept - 0.2).abs() < 0.01 && db(rest) < -20.0);
}

#[test]
fn partial_shifter_maps_frequencies() {
    let x: Vec<f32> = (0..60_000)
        .map(|i| {
            [220.0f64, 660.0, 1540.0]
                .iter()
                .map(|f| 0.2 * crate::math::sin2pi((f * i as f64 / 48e3).fract() as f32))
                .sum()
        })
        .collect();
    let (y, _) = stereo(
        "spectral.shift",
        &x,
        &[("stretch", &[0.0]), ("shift", &[133.0])],
    );
    for f in [353.0, 793.0, 1673.0] {
        assert!((tone(&y[0][12_000..44_768], f, SR) - 0.2).abs() < 0.015);
    }
    let (y, _) = stereo("spectral.shift", &x, &[("stretch", &[0.1])]);
    for f in [220.0f32, 660.0, 1540.0] {
        let to = 110.0 * (f / 110.0).powf(1.1);
        assert!(
            (tone(&y[0][12_000..44_768], to, SR) - 0.2).abs() < 0.02,
            "{f} -> {to}"
        );
    }
    let (y, _) = stereo(
        "spectral.shift",
        &x,
        &[("stretch", &[0.0]), ("tilt", &[6.0])],
    );
    let r = tone(&y[0][12_000..44_768], 1540.0, SR) / tone(&y[0][12_000..44_768], 220.0, SR);
    assert!((db(r) - 6.0 * 7f32.log2()).abs() < 1.0, "{}", db(r));
}

#[test]
fn morph_crosses_pitch_and_body_separately() {
    let a = sing(SR, 1.5, AH, |_| Sound::Voice(45.0)).audio;
    let b = sing(SR, 1.5, EE, |_| Sound::Voice(52.0)).audio;
    let mix = |partials: f32, body: f32| {
        let i: &[(&str, &[f32])] = &[
            ("a left", &a),
            ("a right", &a),
            ("b left", &b),
            ("b right", &b),
        ];
        let (p, q) = ([partials], [body]);
        let mut i = i.to_vec();
        i.push(("partials", &p));
        i.push(("body", &q));
        let (y, lag) = go("morph", &i, a.len());
        (y[0][20_000..].to_vec(), lag)
    };
    let (same, lag) = mix(0.0, 0.0);
    let err: Vec<f32> = same
        .iter()
        .zip(&a[20_000 - lag..])
        .map(|(x, y)| x - y)
        .collect();
    println!("null {:.1} dB", db(rms(&err) / rms(&a)));
    assert!(rms(&err) < 0.01 * rms(&a));
    let (cross, _) = mix(0.0, 1.0);
    let p = pitch(&cross, SR, 80.0, 400.0);
    assert!((p - 110.0).abs() < 0.7, "pitch of A, not {p}");
    let mid = |x: &[f32]| db(band(x, 600.0, 1250.0) / band(x, 200.0, 400.0));
    println!(
        "mids: a {:.1} b {:.1} cross {:.1}",
        mid(&a),
        mid(&b),
        mid(&cross)
    );
    assert!(mid(&cross) < mid(&a) - 18.0, "vowel of B");
    let (other, _) = mix(1.0, 1.0);
    let p = pitch(&other, SR, 80.0, 400.0);
    assert!((p - 164.8).abs() < 1.0);
}

#[test]
fn robot_is_monotone_and_whisper_has_no_pitch() {
    let v = sing(SR, 1.5, AH, |t| {
        if t < 1.0 {
            Sound::Voice(57.0 + 3.0 * (t * 9.0).sin())
        } else {
            Sound::Hiss
        }
    })
    .audio;
    let (y, lag) = go("robot", &[("in", &v), ("note", &[50.0])], v.len());
    for a in [12_000, 24_000, 36_000] {
        let hz = pitch(&y[0][a..a + 6000], SR, 70.0, 400.0);
        assert!((hz - crate::math::note_to_hz(50.0)).abs() < 0.5, "{hz}");
    }
    let level = db(rms(&y[0][12_000..44_000]) / rms(&v[12_000..44_000]));
    let hiss = db(rms(&y[0][56_000..68_000]) / rms(&v[56_000..68_000]));
    println!(
        "level {level:.1} dB, hiss {hiss:.1} dB, peak {:.2} vs {:.2}, latency {lag}",
        peak(&y[0]),
        peak(&v)
    );
    assert!(level.abs() < 2.0 && hiss.abs() < 2.0 && peak(&y[0]) < 1.8 * peak(&v));
    // On time: where the vowel gives way to the "s".
    let (w, _) = go("robot", &[("in", &v), ("whisper", &[1.0])], v.len());
    assert_eq!(pitch(&w[0][12_000..20_000], SR, 70.0, 400.0), 0.0);
}

#[test]
fn stft_kernels_are_on_time() {
    let mut x = vec![0.0; 24_000];
    x[9000] = 0.8;
    for (kind, more) in [
        ("spectral.blur", [("time", [0.0f32]), ("mix", [1.0])]),
        ("spectral.gate", [("reduction", [0.0]), ("release", [80.0])]),
        ("spectral.shift", [("stretch", [0.0]), ("mix", [1.0])]),
        ("pitch.shift", [("shift", [0.0]), ("mix", [1.0])]),
    ] {
        let more: Vec<(&str, &[f32])> = more.iter().map(|(n, v)| (*n, v.as_slice())).collect();
        let (y, lag) = stereo(kind, &x, &more);
        let at = (0..y[0].len())
            .max_by(|a, b| y[0][*a].total_cmp(&y[0][*b]))
            .unwrap();
        assert_eq!(at, 9000 + lag, "{kind}");
    }
}
