use super::quality::*;
use crate::testkit::*;
use crate::{Config, SamplePool};

const SR: f32 = 48_000.0;

/// Wet impulse response with some ports set.
fn ir(kind: &str, cfg: &Config, ports: &[(&str, f32)], seconds: f32) -> Vec<Vec<f32>> {
    let n = (seconds * SR) as usize;
    let mut x = vec![0.0; n];
    x[0] = 1.0;
    let mut k = make(kind, cfg, SR, &SamplePool::default());
    let mut ins: Vec<(&str, &[f32])> = vec![("left", &x), ("right", &x), ("mix", &[1.0])];
    ins.extend(ports.iter().map(|(n, v)| (*n, std::slice::from_ref(v))));
    run(kind, k.as_mut(), &ins, n)
}

fn noise(n: usize, amp: f32) -> Vec<f32> {
    let mut r = crate::Rng::new(5);
    (0..n).map(|_| r.bipolar() * amp).collect()
}

/// About the spectrum of music.
fn pink(n: usize) -> Vec<f32> {
    let mut k = make("noise", &Config::default(), SR, &SamplePool::default());
    run("noise", k.as_mut(), &[], n).swap_remove(1)
}

/// Prints everything worth knowing about a reverb and returns
/// (peakiness of the tail, mixing time, correlation).
fn portrait(kind: &str, ports: &[(&str, f32)], seconds: f32, tail: (f32, f32)) -> (f32, f32, f32) {
    let h = ir(kind, &Config::default(), ports, seconds);
    let part = |c: usize| &h[c][(tail.0 * SR) as usize..(tail.1 * SR) as usize];
    let rts: Vec<String> = [125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0].iter().map(|f| format!("{:.2}", band_rt60(&h[0], *f, SR))).collect();
    let dens: Vec<String> = [0.03, 0.06, 0.1, 0.2, 0.4].iter().map(|t| format!("{:.2}", echo_density(&h[0], *t, SR))).collect();
    let (p, m, c) = (peakiness(part(0), SR), mixing_time(&h[0], SR), correlation(part(0), part(1)));
    let x = pink(SR as usize * 4);
    let mut k = make(kind, &Config::default(), SR, &SamplePool::default());
    let y = run(kind, k.as_mut(), &[("left", &x), ("right", &x), ("mix", &[1.0])], x.len());
    let level = 20.0 * (rms(&y[0][x.len() / 2..]) / rms(&x)).log10();
    println!("{kind}: RT60 {} | density {} | mixing {:.0} ms | peak {p:.1} dB | corr {c:.2} | uneven {:.1} dB | wet level {level:.1} dB", rts.join(" "), dens.join(" "), m * 1000.0, unevenness(&band(part(0), 1000.0, SR), SR));
    (p, m, c)
}

#[test]
fn yardsticks_read_noise_correctly() {
    let n = noise(SR as usize * 3, 1.0);
    let d: Vec<f32> = n.iter().enumerate().map(|(i, v)| v * 10f32.powf(-3.0 * i as f32 / SR / 1.5)).collect();
    assert!((rt60(&d, SR) - 1.5).abs() < 0.03 && (band_rt60(&d, 1000.0, SR) - 1.5).abs() < 0.12);
    println!("decaying noise: peak {:.1} dB, uneven {:.1} dB", peakiness(&d[24_000..90_000], SR), unevenness(&band(&d[24_000..90_000], 1000.0, SR), SR));
    assert!(peakiness(&d[24_000..90_000], SR) < 13.0);
}

#[test]
fn decay_time_is_what_the_knob_says() {
    let flat = [("damping", 0.0), ("bass", 1.0)];
    for (kind, times) in [("hall", [0.8, 3.0, 9.0]), ("plate", [0.5, 2.0, 8.0]), ("room", [0.3, 0.8, 3.0]), ("shimmer", [1.0, 3.0, 8.0])] {
        for t in times {
            let mut ports = vec![("decay", t)];
            ports.extend(flat);
            if kind == "shimmer" {
                ports.push(("shimmer", 0.0));
            }
            let h = ir(kind, &Config::default(), &ports, 1.3 * t + 0.5);
            for hz in [250.0, 1000.0, 4000.0] {
                let got = band_rt60(&h[0], hz, SR);
                assert!((got / t - 1.0).abs() < 0.14, "{kind}: {hz} Hz decays in {got:.2} s, not {t}");
            }
        }
    }
    // Bands move on their own and leave 1 kHz alone.
    let h = ir("hall", &Config::default(), &[("decay", 2.0), ("bass", 2.0), ("damping", 0.6)], 5.0);
    let [low, mid, high] = [70.0, 1000.0, 9000.0].map(|f| band_rt60(&h[0], f, SR));
    assert!(low > 2.8 && (mid - 2.0).abs() < 0.2 && high < 0.9, "{low} {mid} {high}");
}

#[test]
fn tails_are_noise_not_notes() {
    for (kind, ports, tail) in [
        ("hall", &[("size", 0.2f32)][..], (0.3, 1.7)),
        ("hall", &[], (0.3, 1.7)),
        ("hall", &[("decay", 12.0)], (3.0, 9.0)),
        ("plate", &[], (0.15, 1.5)),
        ("plate", &[("size", 0.0)], (0.15, 1.5)),
        ("plate", &[("decay", 8.0)], (2.0, 6.0)),
        ("room", &[], (0.05, 0.4)),
        ("room", &[("decay", 2.0)], (0.3, 1.7)),
        ("shimmer", &[], (0.5, 3.2)),
        ("cloud", &[], (0.6, 2.0)),
        ("convolve", &[], (0.3, 3.0)),
    ] {
        let (peak, _, corr) = portrait(kind, ports, tail.1 + 1.0, tail);
        assert!(peak < 14.0, "{kind} {ports:?} rings: {peak} dB");
        assert!(corr.abs() < 0.2, "{kind} {ports:?} is narrow: {corr}");
    }
}

#[test]
fn tails_get_dense_quickly_and_stay_dense() {
    for (kind, limit) in [("plate", 0.03), ("room", 0.06), ("hall", 0.15), ("convolve", 0.12)] {
        let h = ir(kind, &Config::default(), &[], 2.0);
        let t = mixing_time(&h[0], SR);
        assert!(t < limit, "{kind} needs {t} s");
        assert!(echo_density(&h[0], 0.45, SR) > 0.85);
    }
}

/// Seconds `a..b` of the left output after a burst of noise, then silence.
fn after_burst(kind: &str, burst: f32, ports: &[(&str, &[f32])], seconds: f32) -> Vec<Vec<f32>> {
    let n = (seconds * SR) as usize;
    let mut x = noise(n, 0.5);
    x[(burst * SR) as usize..].fill(0.0);
    let mut k = make(kind, &Config::default(), SR, &SamplePool::default());
    let mut ins: Vec<(&str, &[f32])> = vec![("left", &x), ("right", &x), ("mix", &[1.0])];
    ins.extend(ports);
    run(kind, k.as_mut(), &ins, n)
}

#[test]
fn freeze_holds_for_ever_and_shuts_the_door() {
    let n = 60 * SR as usize;
    let on: Vec<f32> = (0..n).map(|i| if i < SR as usize { 0.0 } else { 1.0 }).collect();
    for kind in ["hall", "plate", "shimmer"] {
        let y = after_burst(kind, 1.5, &[("freeze", &on)], 60.0);
        let part = |t: usize| &y[0][t * 48_000..(t + 4) * 48_000];
        let hiss = |t: usize| rms(&band(part(t), 8000.0, SR));
        let (drift, top) = (20.0 * (rms(part(55)) / rms(part(4))).log10(), 20.0 * (hiss(55) / hiss(4)).log10());
        println!("{kind} frozen for 50 s: level {drift:+.2} dB, 8 kHz {top:+.2} dB");
        assert!(rms(part(55)) > 0.01 && drift.abs() < 0.5 && top.abs() < 1.0);
        let mean = part(55).iter().sum::<f32>() / 192_000.0;
        assert!(mean.abs() < 1e-3, "{kind} offset {mean}");
    }
    let on: Vec<f32> = (0..n).map(|i| if i < 2 * SR as usize { 0.0 } else { 1.0 }).collect();
    let y = after_burst("cloud", 2.0, &[("freeze", &on)], 30.0);
    assert!(rms(&y[0][28 * 48_000..]) > 0.02, "the cloud forgot its moment");
}

#[test]
fn longest_decay_and_full_feedback_stay_bounded() {
    for (kind, ports) in [
        ("hall", &[("decay", 60.0f32), ("bass", 3.0), ("damping", 0.0)][..]),
        ("plate", &[("decay", 30.0), ("bass", 3.0), ("damping", 0.0)]),
        ("room", &[("decay", 5.0), ("bass", 3.0), ("damping", 0.0)]),
        ("shimmer", &[("decay", 60.0), ("shimmer", 1.0), ("fifth", 1.0), ("damping", 0.0), ("tone", 14_000.0)]),
        ("shimmer", &[("decay", 60.0), ("shimmer", 1.0), ("fifth", 1.0), ("pitch", 0.0), ("fifth pitch", 0.0), ("damping", 0.0), ("bass", 3.0)]),
        ("shimmer", &[("decay", 60.0), ("shimmer", 1.0), ("pitch", -12.0), ("fifth pitch", -12.0), ("fifth", 1.0), ("bass", 3.0)]),
        ("spring", &[("decay", 8.0), ("drip", 1.0)]),
        ("spring", &[("decay", 8.0), ("drip", 0.0), ("tension", 1.0)]),
        ("cloud", &[("decay", 60.0), ("feedback", 0.95), ("density", 1.0), ("damping", 0.0)]),
        ("cloud", &[("decay", 60.0), ("feedback", 0.95), ("grain", 1.0), ("sparkle", 1.0), ("density", 0.0)]),
    ] {
        let ports: Vec<(&str, &[f32])> = ports.iter().map(|(n, v)| (*n, std::slice::from_ref(v))).collect();
        let y = after_burst(kind, 15.0, &ports, 24.0);
        let level = |t: usize| 20.0 * rms(&y[0][t * 48_000..(t + 2) * 48_000]).max(1e-9).log10();
        println!("{kind}: {:.1} dBFS after 5 s of noise, {:.1} after 13 s, {:.1} 7 s later, peak {:.2}", level(4), level(12), level(21), peak(&y[0]));
        assert!(peak(&y[0]) < 8.0, "{kind} {ports:?}: peak {}", peak(&y[0]));
        assert!(level(21) < level(12), "{kind} does not die away");
    }
}

#[test]
fn reverbs_survive_mono() {
    for kind in super::DEFS.iter().map(|d| d.kind) {
        let y = after_burst(kind, 3.0, &[], 3.0);
        let mono: Vec<f32> = y[0].iter().zip(&y[1]).map(|(a, b)| 0.5 * (a + b)).collect();
        let loss = 20.0 * (rms(&mono[48_000..]) / rms(&y[0][48_000..])).log10();
        println!("{kind}: mono sum {loss:.1} dB");
        assert!(loss > -4.5, "{kind} loses {loss} dB in mono");
    }
}

#[test]
fn shimmer_grows_octaves() {
    let n = 6 * SR as usize;
    let x = sine(440.0, 0.3, SR, n);
    let at = |amount: f32, hz: f32| {
        let mut k = make("shimmer", &Config::default(), SR, &SamplePool::default());
        let y = run("shimmer", k.as_mut(), &[("left", &x), ("right", &x), ("mix", &[1.0]), ("shimmer", &[amount])], n);
        let (bin, amp) = spectrum(&y[0][n - 131_072..], SR);
        let c = (hz / bin) as usize;
        amp[c - 30..c + 30].iter().map(|v| v * v).sum::<f32>().sqrt()
    };
    let up = |hz: f32| 20.0 * (at(0.5, hz) / at(0.5, 440.0)).log10();
    println!("shimmer over 440 Hz: 880 Hz {:.1} dB, 1760 Hz {:.1} dB, 659 Hz {:.1} dB", up(880.0), up(1760.0), up(659.3));
    assert!(up(880.0) > -20.0 && up(1760.0) > -40.0 && up(659.3) > -45.0);
    assert!(at(0.0, 880.0) < 1e-3 * at(0.0, 440.0));
}

/// When the energy of a band first peaks, in seconds.
fn arrival(h: &[f32], hz: f32, until: f32) -> f32 {
    let b = band(&h[..(until * SR) as usize], hz, SR);
    let w = (0.003 * SR) as usize;
    let e: Vec<f32> = b.windows(w).step_by(16).map(|w| w.iter().map(|v| v * v).sum()).collect();
    let i = (0..e.len()).max_by(|a, b| e[*a].total_cmp(&e[*b])).unwrap();
    (i * 16 + w / 2) as f32 / SR
}

#[test]
fn springs_chirp() {
    let h = ir("spring", &Config::default(), &[], 1.0);
    let t: Vec<f32> = [400.0, 1000.0, 2000.0, 3000.0, 4000.0].iter().map(|f| 1000.0 * arrival(&h[0], *f, 0.06)).collect();
    println!("spring: first arrival at 0.4/1/2/3/4 kHz: {t:.1?} ms");
    assert!(t[4] > t[0] + 5.0 && t[3] > t[1] + 1.0, "{t:?}");
    let rt = band_rt60(&ir("spring", &Config::default(), &[("decay", 3.0)], 6.0)[0], 1000.0, SR);
    assert!((rt / 3.0 - 1.0).abs() < 0.2, "decays in {rt} s");
    // A kick with no input at all.
    let n = 48_000;
    let kick: Vec<f32> = (0..n).map(|i| if i > 4800 { 1.0 } else { 0.0 }).collect();
    let silent = vec![0.0; n];
    let mut k = make("spring", &Config::default(), SR, &SamplePool::default());
    let y = run("spring", k.as_mut(), &[("left", &silent), ("right", &silent), ("shake", &kick), ("mix", &[1.0])], n);
    let p = peak(&y[0]);
    assert!((0.05..1.5).contains(&p), "kick peaks at {p}");
}

#[test]
fn plates_lead_with_the_highs() {
    let h = ir("plate", &Config::default(), &[("zing", 1.0)], 1.0);
    let start = |hz: f32| {
        let b = band(&h[0], hz, SR);
        let top = peak(&b);
        b.iter().position(|v| v.abs() > 0.2 * top).unwrap() as f32 / 48.0
    };
    assert!(start(8000.0) + 1.0 < start(300.0), "{} {}", start(8000.0), start(300.0));
}

#[test]
fn gated_reverb_shuts_and_reverses() {
    let level = |h: &[f32], a: f32, b: f32| 20.0 * rms(&h[(a * SR) as usize..(b * SR) as usize]).max(1e-9).log10();
    let flat = &ir("nonlin", &Config::default(), &[("shape", 0.0), ("length", 0.4)], 1.0)[0];
    println!("gate: {:.1} {:.1} {:.1} | after {:.1} dB", level(flat, 0.05, 0.1), level(flat, 0.15, 0.2), level(flat, 0.3, 0.35), level(flat, 0.46, 0.6));
    assert!((level(flat, 0.05, 0.1) - level(flat, 0.3, 0.35)).abs() < 3.0);
    assert!(level(flat, 0.46, 0.6) < level(flat, 0.3, 0.35) - 35.0);
    let back = &ir("nonlin", &Config::default(), &[("shape", -1.0), ("length", 0.4)], 1.0)[0];
    assert!(level(back, 0.3, 0.35) > level(back, 0.05, 0.1) + 15.0);
}

#[test]
fn convolution_can_be_shortened_and_named() {
    let cfg = |t: &str| Config { text: Some(t.into()), ..Default::default() };
    let rt = |d: f32| band_rt60(&ir("convolve", &cfg("cathedral"), &[("decay", d)], 8.0)[0], 500.0, SR);
    let (full, half) = (rt(1.0), rt(0.5));
    println!("cathedral {full:.2} s, at decay 0.5 {half:.2} s");
    assert!((half / full - 0.5).abs() < 0.12);
    assert!(rms(&ir("convolve", &cfg("tin can"), &[], 1.0)[0]) > 0.0);
}

#[test]
fn sample_rate_changes_nothing_audible() {
    for sr in [44_100.0f32, 96_000.0] {
        for (kind, want) in [("hall", 2.8f32), ("plate", 1.9), ("spring", 2.2)] {
            let n = (3.5 * sr) as usize;
            let mut x = vec![0.0; n];
            x[0] = 1.0;
            let mut k = make(kind, &Config::default(), sr, &SamplePool::default());
            let h = run(kind, k.as_mut(), &[("left", &x), ("right", &x), ("mix", &[1.0])], n);
            let rt = band_rt60(&h[0], 1000.0, sr);
            assert!((rt / want - 1.0).abs() < 0.15, "{kind} at {sr}: {rt} s");
        }
    }
}
