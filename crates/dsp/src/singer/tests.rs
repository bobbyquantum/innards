//! Nobody can listen to this in a test run, so the voice is measured the way
//! a phonetics lab would: linear prediction for formants, band energies for
//! consonants, autocorrelation for pitch.

use super::phone::{Phone, Phone::*, inherent, tract};
use super::presets::{PRESETS, Preset, preset};
use super::{assign, intern, sing_with, syllabify};
use crate::kernel::{Config, SamplePool};
use crate::testkit::*;

pub(super) const SR: f32 = 48_000.0;

/// An average man without any embellishment.
pub(super) const PLAIN: Preset = Preset {
    name: "plain",
    blurb: "",
    range: (36, 72),
    ports: &[
        ("gender", -0.5),
        ("breath", 0.0),
        ("vibrato", 0.0),
        ("drift", 0.0),
        ("scoop", 0.0),
        ("ring", 0.0),
    ],
};

fn plain(notes: &[(f64, f64, f32, &str)], ports: &[(&str, f32)]) -> Vec<f32> {
    sing_with(notes, &PLAIN, SR, ports, 1)
}

/// By how many dB `x[i]` stands out of what lies up to `far` places away on
/// both sides. Noise, such as the breath in every voice, has no such peaks.
fn stands_out(x: &[f32], i: usize, far: usize) -> f32 {
    let mut near = x[i.saturating_sub(far)..(i + far + 1).min(x.len())].to_vec();
    near.sort_by(f32::total_cmp);
    db(x[i] / near[near.len() / 2].max(1e-9))
}

pub(super) fn part(x: &[f32], from: f64, to: f64) -> &[f32] {
    let at = |t: f64| ((t * SR as f64) as usize).min(x.len());
    &x[at(from)..at(to)]
}

pub(super) fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// Mean energy spectrum with 2048-point windows.
pub(super) fn power(x: &[f32]) -> (f32, Vec<f32>) {
    let mut p = vec![0.0; 1024];
    let mut bin = 0.0;
    for w in x.windows(2048).step_by(512) {
        let (b, s) = spectrum(w, SR);
        bin = b;
        p.iter_mut().zip(s).for_each(|(p, s)| *p += s * s);
    }
    (bin, p)
}

pub(super) fn centroid(x: &[f32], from: f32, to: f32) -> f32 {
    let (bin, p) = power(x);
    let (mut a, mut b) = (0.0, 1e-20);
    for (i, e) in p.iter().enumerate() {
        let f = i as f32 * bin;
        if f >= from && f <= to {
            a += f * e;
            b += e;
        }
    }
    a / b
}

/// Energy share of a band, in dB below the whole.
pub(super) fn share(x: &[f32], from: f32, to: f32) -> f32 {
    let (bin, p) = power(x);
    let all: f32 = p.iter().sum::<f32>() + 1e-20;
    let band: f32 = p.iter().enumerate().filter(|(i, _)| (from..to).contains(&(*i as f32 * bin))).map(|(_, e)| e).sum();
    10.0 * (band / all + 1e-12).log10()
}

/// Roots of a real monic polynomial (Durand–Kerner); `c[0]` is the constant.
fn roots(c: &[f64]) -> Vec<(f64, f64)> {
    let n = c.len();
    let mul = |a: (f64, f64), b: (f64, f64)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    let mut z: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let a = 0.4 + std::f64::consts::TAU * i as f64 / n as f64;
            (0.9 * a.cos(), 0.9 * a.sin())
        })
        .collect();
    for _ in 0..300 {
        for i in 0..n {
            let mut v = (1.0, 0.0);
            for k in (0..n).rev() {
                v = mul(v, z[i]);
                v.0 += c[k];
            }
            let mut d = (1.0, 0.0);
            for j in (0..n).filter(|j| *j != i) {
                d = mul(d, (z[i].0 - z[j].0, z[i].1 - z[j].1));
            }
            let m = d.0 * d.0 + d.1 * d.1;
            let q = mul(v, (d.0 / m, -d.1 / m));
            z[i] = (z[i].0 - q.0, z[i].1 - q.1);
        }
    }
    z
}

/// Formants (Hz, bandwidth) by linear prediction on a signal decimated to
/// 8 kHz.
pub(super) fn formants(x: &[f32]) -> Vec<(f64, f64)> {
    const D: usize = 6;
    let fs = SR as f64 / D as f64;
    // Windowed-sinc low-pass, then decimate and pre-emphasise.
    let taps: Vec<f64> = (0..121)
        .map(|i| {
            let t = i as f64 - 60.0;
            let a = std::f64::consts::PI * t * 0.94 / D as f64;
            let w = 0.54 + 0.46 * (std::f64::consts::PI * t / 61.0).cos();
            w * if t == 0.0 { 1.0 } else { a.sin() / a }
        })
        .collect();
    let mut y: Vec<f64> = (0..(x.len() - 121) / D)
        .map(|k| taps.iter().enumerate().map(|(i, t)| t * x[k * D + i] as f64).sum())
        .collect();
    for i in (1..y.len()).rev() {
        y[i] -= 0.95 * y[i - 1];
    }
    let n = y.len();
    for (i, v) in y.iter_mut().enumerate() {
        *v *= 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
    }
    const P: usize = 10;
    let r: Vec<f64> = (0..=P).map(|l| (0..n - l).map(|i| y[i] * y[i + l]).sum()).collect();
    let mut a = [0.0f64; P + 1];
    a[0] = 1.0;
    let mut e = r[0] * 1.000_01;
    for i in 1..=P {
        let k = -(0..i).map(|j| a[j] * r[i - j]).sum::<f64>() / e;
        let old = a;
        for j in 1..=i {
            a[j] = old[j] + k * old[i - j];
        }
        e *= 1.0 - k * k;
    }
    let c: Vec<f64> = (0..P).map(|i| a[P - i]).collect();
    let mut f: Vec<(f64, f64)> = roots(&c)
        .into_iter()
        .filter(|z| z.1 > 0.01)
        .map(|z| {
            let m = z.0.hypot(z.1);
            (z.1.atan2(z.0) * fs / std::f64::consts::TAU, -m.ln() * fs / std::f64::consts::PI)
        })
        .filter(|f| f.0 > 150.0 && f.1 < 500.0)
        .collect();
    f.sort_by(|a, b| a.0.total_cmp(&b.0));
    f
}

pub(super) const MONOPHTHONGS: [Phone; 11] = [IY, IH, EH, AE, AA, AO, UH, UW, AH, AX, ER];

/// A very low note, so that harmonics sample the formants densely.
fn held(p: Phone, note: f32, ports: &[(&str, f32)]) -> Vec<f32> {
    let text = format!("[{}]", if p == AX { "AX" } else { p.name() });
    let x = plain(&[(0.2, 1.0, note, &text)], ports);
    part(&x, 0.5, 1.0).to_vec()
}

#[test]
fn vowels_have_the_published_formants() {
    for (sex, gender) in [("man", -0.5), ("woman", 0.5)] {
        for v in MONOPHTHONGS {
            let [f1, f2, f3] = if gender < 0.0 { tract(v).male } else { tract(v).female };
            // By now it has gone where it goes when it is held.
            let drift = inherent(v).map(f32::exp2);
            let want = [f1 * drift[0], f2 * drift[1], f3];
            let got = formants(&held(v, 31.0, &[("gender", gender)]));
            println!("{sex:5} {} want {want:?} got {:?}", v.name(), got.iter().map(|f| (f.0.round(), f.1.round())).collect::<Vec<_>>());
            for (i, w) in want.iter().enumerate().filter(|(_, w)| **w < 3600.0) {
                let near = got.iter().min_by(|a, b| (a.0 - *w as f64).abs().total_cmp(&(b.0 - *w as f64).abs())).unwrap();
                let tol = [0.12, 0.09, 0.07][i];
                assert!((near.0 / *w as f64 - 1.0).abs() < tol, "{sex} {} F{}: {want:?} vs {got:?}", v.name(), i + 1);
                assert!((20.0..420.0).contains(&near.1), "{sex} {} B{}: {got:?}", v.name(), i + 1);
            }
        }
    }
}

/// A listener that knows nothing but the published averages must hear the
/// right vowel, also at real singing pitches.
#[test]
fn vowels_are_told_apart() {
    let mut wrong = Vec::new();
    let known: Vec<Phone> = MONOPHTHONGS.into_iter().filter(|v| *v != AX).collect();
    for note in [40.0, 45.0, 50.0] {
        for v in &known {
            let f = formants(&held(*v, note, &[]));
            let f: Vec<f32> = f.iter().take(3).map(|f| f.0 as f32).collect();
            let dist = |p: Phone| {
                let w = tract(p).male;
                (0..3).map(|i| ((f.get(i).unwrap_or(&9000.0) / w[i]).ln() * [1.0, 1.4, 2.0][i]).powi(2)).sum::<f32>()
            };
            let heard = *known.iter().min_by(|a, b| dist(**a).total_cmp(&dist(**b))).unwrap();
            if heard != *v {
                wrong.push(format!("{}→{} at {note}", v.name(), heard.name()));
            }
        }
    }
    println!("misheard: {wrong:?}");
    assert!(wrong.len() <= 3, "{wrong:?}");
}

/// Where a consonant sits before the vowel at 0.5 s: from the first sound.
fn onset(c: Phone) -> Vec<f32> {
    plain(&[(0.5, 0.5, 45.0, &format!("[{} AA]", c.name()))], &[])
}

#[test]
fn fricatives_have_their_own_colour_level_and_voicing() {
    let vowel = db(rms(part(&onset(S), 0.62, 0.9)));
    let hiss = |p: Phone| {
        let x = onset(p);
        // The steady middle, before the vowel at 0.5.
        let x = part(&x, 0.5 - 0.075, 0.5 - 0.022).to_vec();
        let c = centroid(&x, 700.0, 14_000.0);
        let (level, low) = (db(rms(&x)) - vowel, share(&x, 60.0, 600.0));
        println!("{:2} centroid {c:5.0} level {level:5.1} dB, low band {low:5.1} dB", p.name());
        (c, level, low)
    };
    let [s, sh, f, th, z, v] = [S, SH, F, TH, Z, V].map(hiss);
    assert!(s.0 > 5000.0 && (2500.0..4600.0).contains(&sh.0), "s {} sh {}", s.0, sh.0);
    assert!(s.0 - sh.0 > 1200.0);
    // The hissers are far louder than f and th, but softer than a vowel.
    assert!(s.1 > f.1 + 5.0 && sh.1 > th.1 + 5.0);
    for (l, _) in [(s.1, S), (sh.1, SH), (f.1, F), (th.1, TH)] {
        assert!((-30.0..-3.0).contains(&l), "{l}");
    }
    // Voicing: energy at the bottom.
    assert!(z.2 > s.2 + 15.0 && v.2 > f.2 + 15.0);
}

#[test]
fn stops_close_and_burst() {
    for p in [P, T, K, B, D, G] {
        let x = plain(&[(0.3, 0.4, 45.0, "[AA]"), (0.7, 0.4, 45.0, &format!("[{} AA]", p.name()))], &[]);
        let frames: Vec<f32> = part(&x, 0.45, 0.75).chunks(240).map(|w| db(rms(w))).collect();
        let vowel = db(rms(part(&x, 0.85, 1.0)));
        let low = frames.iter().cloned().fold(0.0, f32::min) - vowel;
        let closed = frames.iter().filter(|f| **f < vowel - 11.0).count() * 5;
        println!("{} closure {closed} ms, {low:.0} dB", p.name());
        assert!((25..=150).contains(&closed), "{}: closed {closed} ms", p.name());
        assert!(low < if p.voiced() { -11.0 } else { -28.0 }, "{}: {low}", p.name());
    }
    // Bursts differ in colour: t high, k in the middle, p low.
    let burst = |p: Phone| {
        let x = onset(p);
        let first = x.iter().position(|v| v.abs() > 0.004).unwrap();
        let mut b = x[first..first + 480].to_vec();
        b.resize(2048, 0.0);
        centroid(&b, 200.0, 12_000.0)
    };
    let [p, t, k] = [P, T, K].map(burst);
    println!("burst centroids p {p:.0} t {t:.0} k {k:.0}");
    assert!(t > k + 800.0 && t > p + 800.0);
}

#[test]
fn nasals_murmur_and_h_breathes() {
    for p in [M, N] {
        let x = onset(p);
        let m = part(&x, 0.5 - 0.055, 0.5 - 0.012);
        let v = part(&x, 0.65, 0.9);
        let level = db(rms(m)) - db(rms(v));
        assert!((-12.0..2.0).contains(&level), "{} {level}", p.name());
        assert!(share(m, 700.0, 4000.0) < share(v, 700.0, 4000.0) - 8.0);
    }
    let x = onset(HH);
    let h = part(&x, 0.5 - 0.06, 0.5 - 0.015);
    let level = db(rms(h)) - db(rms(part(&x, 0.65, 0.9)));
    println!("h {level:.1} dB");
    assert!((-30.0..-4.0).contains(&level));
    assert_eq!(pitch(part(&x, 0.45, 0.485), SR, 90.0, 400.0), 0.0);
}

#[test]
fn diphthongs_move() {
    let x = plain(&[(0.2, 0.9, 31.0, "[AY]")], &[]);
    let a = formants(part(&x, 0.3, 0.45));
    let b = formants(part(&x, 1.10, 1.17));
    println!("AY {:?} → {:?}", a, b);
    assert!(a[0].0 > 600.0 && a[1].0 < 1500.0);
    assert!(b[0].0 < 560.0 && b[1].0 > 1700.0);
}

#[test]
fn pitch_is_exact() {
    for note in [36.0, 45.0, 52.0, 60.5, 67.0, 74.0, 81.0, 88.0] {
        for v in ["[AA]", "[IY]", "[UW]"] {
            let x = plain(&[(0.2, 1.0, note, v)], &[]);
            let want = crate::math::note_to_hz(note);
            let got = pitch(part(&x, 0.6, 1.0), SR, 0.7 * want, 1.6 * want);
            let cents = 1200.0 * (got / want).log2();
            assert!(cents.abs() < 6.0, "{note} {v}: {cents} cents");
        }
    }
}

#[test]
fn vibrato_has_its_depth_and_rate() {
    let x = plain(&[(0.2, 2.5, 57.0, "[AA]")], &[("vibrato", 0.5), ("vibrato rate", 5.5), ("vibrato delay", 0.2)]);
    let track: Vec<f32> = part(&x, 1.2, 2.6)
        .windows(1800)
        .step_by(240)
        .map(|w| 12.0 * (pitch(w, SR, 150.0, 330.0) / 220.0).log2())
        .collect();
    let (lo, hi) = track.iter().fold((9.0f32, -9.0f32), |(l, h), v| (l.min(*v), h.max(*v)));
    let ups = track.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f32;
    let rate = ups / (track.len() as f32 * 0.005);
    println!("vibrato {lo:.2}..{hi:.2} at {rate:.1} Hz");
    assert!((0.38..0.56).contains(&(0.5 * (hi - lo))) && (rate - 5.5).abs() < 0.9);
}

#[test]
fn levels_are_even() {
    for p in PRESETS {
        let mut all = Vec::new();
        for note in (p.range.0..=p.range.1).step_by(6) {
            for v in ["[AA]", "[IY]", "[UW]", "[EH]", "[OW]", "[ER]"] {
                let x = sing_with(&[(0.2, 0.8, note as f32, v)], p, SR, &[("drift", 0.0), ("growl", 0.0)], 1);
                assert!(peak(&x) < 0.8, "{} {v} {note} peaks at {}", p.name, peak(&x));
                all.push(db(rms(part(&x, 0.4, 0.95))));
            }
        }
        let (lo, hi) = all.iter().fold((0.0f32, -99.0f32), |(l, h), v| (l.min(*v), h.max(*v)));
        println!("{:7} {lo:.1} .. {hi:.1} dB", p.name);
        assert!(hi - lo < 9.0 && hi < -16.0 && lo > -32.0, "{}: {lo} .. {hi}", p.name);
    }
}

/// No sound may burst out while formants, voice and noise change over.
#[test]
fn syllables_have_no_bumps() {
    for c in ["P", "T", "K", "B", "D", "G", "S", "SH", "F", "CH", "JH", "HH", "Z", "M", "N", "L", "R", "W", "Y", "T R", "S T", "P L"] {
        for v in [AA, IY, UW, EH] {
            let x = plain(&[(0.3, 0.5, 50.0, &format!("[{c} {}]", v.name()))], &[]);
            let vowel = peak(part(&x, 0.55, 0.75));
            let all = peak(&x);
            assert!(all < 2.0 * vowel, "{c} {}: {all} against {vowel}", v.name());
        }
    }
}

/// Voiced speech sound has almost nothing at 14–20 kHz, so a step anywhere
/// would stand out there.
#[test]
fn no_clicks_between_voiced_sounds() {
    let line = ["we", "will", "row", "a-", "way", "you", "roam", "a-", "lone", "now"];
    let notes: Vec<_> = line.iter().enumerate().map(|(i, l)| (0.2 + 0.35 * i as f64, 0.35, 50.0 + (i % 4) as f32 * 2.0, *l)).collect();
    let x = plain(&notes, &[]);
    let frames: Vec<f32> = x.windows(512).step_by(256).map(|w| {
        let (bin, s) = spectrum(w, SR);
        let a = (14_000.0 / bin) as usize;
        s[a..(20_000.0 / bin) as usize].iter().map(|v| v * v).sum::<f32>().sqrt()
    }).collect();
    for (i, f) in frames.iter().enumerate() {
        let (level, out) = (db(*f), stands_out(&frames, i, 8));
        assert!(level < -58.0 || (level < -44.0 && out < 10.0), "{level:.1} dB at {:.3} s, {out:.1} above the breath", i as f32 * 256.0 / SR);
    }
    assert!(x[..4000].iter().all(|v| v.abs() < 1e-3));
}

#[test]
fn high_notes_do_not_alias() {
    let x = plain(&[(0.2, 1.4, 84.0, "[AA]")], &[("tension", 0.9)]);
    let x = part(&x, 0.7, 1.4);
    let hz = crate::math::note_to_hz(84.0);
    let (bin, p) = power(x);
    let level: Vec<f32> = p.iter().map(|p| p.sqrt()).collect();
    let top = level.iter().cloned().fold(0.0, f32::max);
    for i in 8..(20_000.0 / bin) as usize {
        let h = i as f32 * bin / hz;
        if (h - h.round()).abs() * hz < 6.0 * bin {
            continue;
        }
        let (down, out) = (db(level[i] / top), stands_out(&level, i, 5));
        assert!(down < -62.0 || out < 6.0, "{down:.1} dB at {:.0} Hz, {out:.1} above the breath", i as f32 * bin);
    }
}

#[test]
fn vowels_land_on_the_beat() {
    for (text, name) in [("[AA]", "bare"), ("[T AA]", "t"), ("[S T R AA]", "str"), ("[M AA]", "m")] {
        let x = plain(&[(0.5, 0.5, 50.0, text)], &[]);
        // First moment with full-strength energy of an open vowel.
        let v = rms(part(&x, 0.7, 0.9));
        let hop = 0.002;
        let at = (0..300).map(|i| 0.35 + i as f64 * hop).find(|t| {
            let w = part(&x, *t, *t + 0.012);
            share(&{ let mut w = w.to_vec(); w.resize(2048, 0.0); w }, 500.0, 1300.0) > -6.0 && rms(w) > 0.5 * v
        }).unwrap();
        println!("{name}: vowel at {:+.0} ms", (at + 0.006 - 0.5) * 1000.0);
        assert!((at + 0.006 - 0.5).abs() < 0.05, "{name} {at}");
    }
}

#[test]
fn melisma_flows_and_live_mode_answers_at_once() {
    let x = plain(&[(0.2, 0.5, 50.0, "[L AA]"), (0.7, 0.5, 55.0, "-")], &[]);
    let v = rms(part(&x, 0.4, 0.6));
    let dip = part(&x, 0.6, 1.0).chunks(480).map(rms).fold(9.0, f32::min);
    assert!(db(dip / v) > -7.0, "{}", db(dip / v));
    let got = pitch(part(&x, 0.95, 1.15), SR, 100.0, 300.0);
    assert!((12.0 * (got / crate::math::note_to_hz(55.0)).log2()).abs() < 0.1);

    // Live: no latency; the vowel comes right after a short consonant.
    let mut k = make("singer", &Config::default(), SR, &SamplePool::default());
    assert_eq!(k.latency(), 0);
    let n = 48_000;
    let gate: Vec<f32> = (0..n).map(|i| (i < 30_000) as u8 as f32).collect();
    let mut trig = vec![0.0; n];
    trig[0] = 1.0;
    let id = intern(&syllabify("stay")[0]) as f32;
    let out = run("singer", k.as_mut(), &[("note", &[50.0]), ("gate", &gate), ("trig", &trig), ("syllable", &[id])], n);
    let x = &out[0];
    assert!(rms(&x[1200..3600]) > 0.002, "the s is late");
    assert!(rms(&x[9600..14_400]) > 0.03, "the vowel is late");
    assert!(rms(&x[46_500..]) < 1e-3, "does not stop");
    assert!((out[1][20_000] - 50.0).abs() < 0.8);
}

#[test]
fn every_rate_sounds_the_same() {
    let render = |sr: f32| {
        let x = sing_with(&[(0.1, 0.8, 50.0, "[EH]")], &PLAIN, sr, &[], 1);
        x[(0.4 * sr) as usize..(0.9 * sr) as usize].to_vec()
    };
    let base = render(48_000.0);
    let hz = crate::math::note_to_hz(50.0);
    for sr in [22_050.0, 44_100.0, 96_000.0, 192_000.0] {
        let x = render(sr);
        for h in [1.0, 4.0, 12.0, 20.0, 50.0] {
            let d = db(tone(&x, h * hz, sr) / tone(&base, h * hz, SR));
            assert!(d.abs() < 1.8, "{sr} Hz, harmonic {h}: {d:.1} dB");
        }
    }
}

#[test]
fn renders_repeat_exactly() {
    let notes = [(0.1, 0.4, 57.0, "stay"), (0.5, 0.4, 59.0, "with"), (0.9, 0.5, 60.0, "me")];
    let ada = preset("Ada").unwrap();
    let a = sing_with(&notes, ada, SR, &[], 1);
    assert_eq!(a, sing_with(&notes, ada, SR, &[], 1));
    assert_ne!(a, sing_with(&notes, ada, SR, &[], 2));

    let mut k = make("singer", &Config { mode: 1, ..Config::default() }, SR, &SamplePool::default());
    let id = intern(&assign(&["stay"])[0]) as f32;
    let mut go = || run("singer", k.as_mut(), &[("gate", &[1.0]), ("syllable", &[id])], 20_000);
    let first = go();
    k.reset();
    let mut again = || run("singer", k.as_mut(), &[("gate", &[1.0]), ("syllable", &[id])], 20_000);
    assert_eq!(first, again());
}

/// Without a lyric the mouth follows a knob, also while a note is held.
#[test]
fn a_note_without_lyric_follows_the_mouth() {
    let n = 96_000;
    let sing = |mouth: Vec<f32>| {
        let mut k = make("singer", &Config { mode: 1, ..Config::default() }, SR, &SamplePool::default());
        let fixed = [("note", [45.0]), ("gate", [1.0]), ("gender", [-0.5]), ("vibrato", [0.0]), ("drift", [0.0])];
        let mut ins: Vec<(&str, &[f32])> = fixed.iter().map(|(n, v)| (*n, &v[..])).collect();
        ins.push(("mouth", &mouth));
        run("singer", k.as_mut(), &ins, n).swap_remove(0)
    };
    // (mouth, F1, F2) of an average man.
    for (mouth, f1, f2) in [(1.0, 310.0, 890.0), (3.0, 730.0, 1100.0), (5.0, 280.0, 2250.0)] {
        let x = sing(vec![mouth]);
        let f = formants(part(&x, 0.8, 1.3));
        println!("mouth {mouth}: {:?}", &f[..3]);
        assert!((f[0].0 / f1).log2().abs() < 0.35 && f.iter().any(|f| (f.0 / f2).log2().abs() < 0.25), "{mouth}: {f:?}");
    }
    // A slow morph from ooh to ah ends as ah and never drops out.
    let x = sing((0..n).map(|i| 1.0 + 2.0 * ((i as f32 - 40_000.0) / 24_000.0).clamp(0.0, 1.0)).collect());
    let f = formants(part(&x, 1.7, 2.0));
    assert!((f[0].0 / 730.0).log2().abs() < 0.35, "{f:?}");
    let levels: Vec<f32> = part(&x, 0.7, 2.0).chunks(2400).map(rms).collect();
    let (lo, hi) = levels.iter().fold((9.0f32, 0.0f32), |(l, h), v| (l.min(*v), h.max(*v)));
    assert!(db(hi / lo) < 6.0, "{:.1} dB", db(hi / lo));
}

/// Every start out of silence finds its level at once, whatever was sung
/// before and wherever between two control steps the note falls.
#[test]
fn first_syllables_do_not_burst() {
    for who in PRESETS {
        for (i, word) in ["ver", "keep", "stars", "ning", "do"].iter().enumerate() {
            let at = 0.3 + i as f64 * 1.0 / 12_000.0;
            let note = (who.range.0 + 6) as f32;
            let x = sing_with(&[(at, 0.4, note, word), (at + 1.2, 0.4, note, word)], who, SR, &[], 1);
            for t in [at, at + 1.2] {
                let (start, held) = (peak(part(&x, t - 0.2, t + 0.05)), peak(part(&x, t + 0.12, t + 0.3)));
                assert!(start < 2.4 * held, "{} {word}: {start} against {held}", who.name);
            }
        }
    }
}

/// A host that lets the voice sleep between phrases sends its settings only
/// from the moment of the note; consonants before the beat must use them.
#[test]
fn settings_count_from_the_note_on() {
    let id = intern(&syllabify("shoes")[0]) as f32;
    let n = 48_000;
    let on = 4_800;
    let sing = |early: f32| {
        let mut k = make("singer", &Config { mode: 1, ..Config::default() }, SR, &SamplePool::default());
        let step = |a: f32, b: f32| -> Vec<f32> { (0..n).map(|i| if i < on { a } else { b }).collect() };
        let (gate, gender, vel) = (step(0.0, 1.0), step(early, 0.6), step(0.1, 0.8));
        run("singer", k.as_mut(), &[("gate", &gate), ("gender", &gender), ("velocity", &vel), ("syllable", &[id])], n).swap_remove(0)
    };
    assert_eq!(sing(-1.0), sing(0.6));
}

/// A knob turned under a held note, or a singer swapped between two notes,
/// must not make the tube ring.
#[test]
fn a_body_that_changes_does_not_burst() {
    let id = intern(&syllabify("ah")[0]) as f32;
    let n = 72_000;
    for port in ["gender", "tension", "brightness", "ring", "breath"] {
        for (a, b) in [(-0.4, 0.5), (0.5, -0.4), (0.0, 0.08), (0.08, 0.0)] {
            let mut k = make("singer", &Config { mode: 1, ..Config::default() }, SR, &SamplePool::default());
            let steps: Vec<f32> = (0..n).map(|i| if i / 9_600 % 2 == 0 { a } else { b }).collect();
            let gate: Vec<f32> = (0..n).map(|i| if i > 100 { 1.0 } else { 0.0 }).collect();
            let y = run("singer", k.as_mut(), &[("gate", &gate), (port, &steps), ("syllable", &[id]), ("note", &[55.0])], n).swap_remove(0);
            let (all, usual) = (peak(part(&y, 0.43, 1.5)), peak(part(&y, 0.32, 0.43)));
            println!("{port} {a} {b}: {:.1} dB", db(all) - db(usual));
            assert!(all < 2.0 * usual, "{port} from {a} to {b}: {all} against {usual}");
        }
    }
}

/// How far the voice drops where a word that begins with a vowel follows
/// another one, in dB.
fn seam(attack: f32) -> f32 {
    let notes = [(0.3, 0.4, 50.0, "[L OW]"), (0.7, 0.6, 50.0, "ah")];
    let x = plain(&notes, &[("attack", attack)]);
    let level: Vec<f32> = part(&x, 0.55, 0.85).chunks(480).map(rms).collect();
    db(level.iter().copied().fold(9.0, f32::min) / rms(part(&x, 0.9, 1.2)))
}

#[test]
fn a_vowel_can_be_set_off_from_the_word_before() {
    let (melted, set_off) = (seam(0.0), seam(1.0));
    println!("between two vowels: {melted:.1} dB without, {set_off:.1} dB with attack");
    assert!(melted > -6.0 && set_off < melted - 4.0);
}

#[test]
fn breath_is_drawn_where_there_is_room() {
    let sung = |at: f64, breaths: f32| plain(&[(0.3, 0.4, 50.0, "may"), (at, 0.4, 50.0, "may")], &[("breaths", breaths)]);
    let gap = |x: &[f32], at: f64| db(rms(part(x, at - 0.25, at - 0.08)));
    let (none, some) = (sung(1.6, 0.0), sung(1.6, 1.0));
    println!("before a line: {:.0} dB without, {:.0} dB with breath, voice {:.0} dB", gap(&none, 1.6), gap(&some, 1.6), db(rms(part(&some, 1.7, 1.9))));
    assert!(gap(&none, 1.6) < -80.0 && (-65.0..-35.0).contains(&gap(&some, 1.6)));
    // Air, not voice.
    assert!(share(part(&some, 1.35, 1.52), 50.0, 400.0) < -8.0);
    // Notes that touch leave no time for it.
    assert!((gap(&sung(0.7, 0.0), 0.7) - gap(&sung(0.7, 1.0), 0.7)).abs() < 1.0);
}

#[test]
fn high_notes_can_leave_the_chest() {
    let first = |note: f32, register: f32| {
        let x = held(AA, note, &[("register", register)]);
        let hz = crate::math::note_to_hz(note);
        db(tone(&x, hz, SR) / tone(&x, 2.0 * hz, SR))
    };
    let (chest, head) = (first(69.0, 0.0), first(69.0, 1.0));
    println!("first against second harmonic at A4: {chest:.1} dB in chest, {head:.1} dB in head voice");
    assert!(head > chest + 3.0);
    assert!((first(48.0, 0.0) - first(48.0, 1.0)).abs() < 0.5, "low notes have no head voice");
}

#[test]
fn other_people_sound_like_others() {
    let sung = |other: f32, seed: u64| sing_with(&[(0.2, 1.0, 50.0, "[AA]")], &PLAIN, SR, &[("other", other)], seed);
    let away = |other: f32| {
        let f: Vec<_> = (1..5).map(|s| formants(part(&sung(other, s), 0.5, 1.0))[0].0).collect();
        f.iter().fold(0.0, |m, x| f64::max(m, (x / f[0]).log2().abs()))
    };
    let (same, others) = (away(0.0), away(1.0));
    println!("F1 of four people differs by {same:.3} octaves as siblings, {others:.3} as strangers");
    assert!(others > same + 0.02);
}

/// The end of a tired line creaks, and every singer survives all of it at
/// once.
#[test]
fn everything_at_once_stays_sane() {
    let all = [("phrasing", 1.4), ("attack", 1.0), ("register", 1.0), ("breaths", 2.0), ("other", 1.0), ("drift", 1.0)];
    for who in PRESETS {
        let low = who.range.0 as f32;
        let notes: Vec<_> = ["o-", "ver", "the", "arms", "a-", "gain"]
            .iter()
            .enumerate()
            .map(|(i, w)| (0.6 + 0.35 * i as f64 + if i > 3 { 0.6 } else { 0.0 }, 0.35, low + [0.0, 19.0, 7.0][i % 3], *w))
            .collect();
        let x = sing_with(&notes, who, SR, &all, 3);
        assert!(all_finite(&x) && peak(&x) < 1.0, "{}: {}", who.name, peak(&x));
        assert!(rms(part(&x, 0.7, 1.9)) > 0.01, "{} is silent", who.name);
    }
}

/// With `phrasing` at 0 it makes no difference what a line is about; above
/// it, the word it is about is louder than it would be otherwise.
#[test]
fn a_plan_is_followed_as_far_as_one_likes() {
    let line = |marked: usize, amount: f32| {
        let words = ["sold", "my", "old", "blue", "car"];
        let own: Vec<String> = words.iter().enumerate().map(|(i, w)| if i == marked { format!(">{w}") } else { w.to_string() }).collect();
        let notes: Vec<_> = own.iter().enumerate().map(|(i, w)| (0.6 + 0.4 * i as f64, 0.4, 50.0 + i as f32 % 2.0, w.as_str())).collect();
        sing_with(&notes, &PLAIN, SR, &[("phrasing", amount)], 3)
    };
    assert_eq!(line(0, 0.0), line(4, 0.0));
    let at = |i: usize| (0.6 + 0.4 * i as f64 + 0.12, 0.6 + 0.4 * i as f64 + 0.36);
    for i in [0, 2, 4] {
        let level = |x: &[f32]| 20.0 * rms(part(x, at(i).0 as _, at(i).1 as _)).log10();
        let (about, passing) = (level(&line(i, 1.0)), level(&line((i + 2) % 6, 1.0)));
        println!("word {i}: {about:.1} dB if the line is about it, else {passing:.1}");
        assert!(about > passing + 1.0);
    }
}
