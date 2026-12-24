use crate::testkit::*;
use crate::{Config, KernelDef, SamplePool};

const SR: f32 = 48_000.0;

fn fx(kind: &str, inputs: &[(&str, &[f32])], frames: usize) -> Vec<Vec<f32>> {
    let mut k = make(kind, &Config::default(), SR, &SamplePool::default());
    run(kind, k.as_mut(), inputs, frames)
}

fn impulse(n: usize) -> Vec<f32> {
    let mut x = vec![0.0; n];
    x[0] = 1.0;
    x
}

fn noise(n: usize, amp: f32) -> Vec<f32> {
    let mut r = crate::Rng::new(5);
    (0..n).map(|_| r.bipolar() * amp).collect()
}

/// Steps a signal from `a` to `b` at frame `at`.
fn step(a: f32, b: f32, at: usize, n: usize) -> Vec<f32> {
    (0..n).map(|i| if i < at { a } else { b }).collect()
}

fn argmax(x: &[f32]) -> usize {
    (0..x.len()).max_by(|a, b| x[*a].abs().total_cmp(&x[*b].abs())).unwrap()
}

/// Largest third difference: blind to low tones, about 3× the height of any
/// step.
fn roughness(x: &[f32]) -> f32 {
    x.windows(4).fold(0.0, |m, w| m.max((w[3] - 3.0 * w[2] + 3.0 * w[1] - w[0]).abs()))
}

/// Both time and space kernels, for the generic checks.
fn all() -> impl Iterator<Item = &'static KernelDef> {
    super::DEFS.iter().chain(crate::space::DEFS)
}

#[test]
fn rendering_does_not_depend_on_block_sizes() {
    let x = noise(6000, 0.3);
    for d in all() {
        let a = fx(d.kind, &[("left", &x), ("right", &x)], x.len());
        let mut k = make(d.kind, &Config::default(), SR, &SamplePool::default());
        let mut b = vec![Vec::new(); 2];
        for at in (0..x.len()).step_by(50) {
            let n = 50.min(x.len() - at);
            let ins: Vec<Vec<f32>> =
                (0..d.inputs.len()).map(|i| if i < 2 { x[at..at + n].to_vec() } else { vec![d.inputs[i].default; n] }).collect();
            let ins: Vec<&[f32]> = ins.iter().map(|v| v.as_slice()).collect();
            let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
            k.process(&ins, &mut [&mut l, &mut r]);
            b[0].extend(l);
            b[1].extend(r);
        }
        assert!(a == b, "{} depends on block sizes", d.kind);
        // … and a reset really starts over.
        k.reset();
        let c = run(d.kind, k.as_mut(), &[("left", &x), ("right", &x)], x.len());
        assert!(a == c, "{} remembers something after reset", d.kind);
    }
}

/// Jump every port of every kernel to both ends of its range and back while
/// a low tone plays. No jump may add an edge.
#[test]
fn parameter_jumps_do_not_click() {
    let n = 48_000;
    let x = sine(110.0, 0.4, SR, n);
    let quiet: &[(&str, &[(&str, f32)])] = &[
        ("vinyl", &[("crackle", 0.0), ("scratch", 0.0), ("noise", 0.0), ("rumble", 0.0)]),
        ("tape", &[("hiss", 0.0)]),
        // The steps are the point of it; without them the ports must be smooth.
        ("lofi", &[("bits", 16.0), ("rate", 48_000.0)]),
    ];
    let mut bad = Vec::new();
    for d in all() {
        let fixed = quiet.iter().find(|q| q.0 == d.kind).map_or(&[][..], |q| q.1);
        for p in &d.inputs[2..] {
            if fixed.iter().any(|f| f.0 == p.name) {
                continue;
            }
            for end in [p.min, p.max] {
                let there = step(p.default, end, 24_000, n);
                let run = |moving: &[f32]| {
                    let mut ins: Vec<(&str, &[f32])> = vec![("left", &x), ("right", &x), (p.name, moving)];
                    ins.extend(fixed.iter().map(|(k, v)| (*k, std::slice::from_ref(v))));
                    fx(d.kind, &ins, n)
                };
                let moved = run(&there);
                let (a, b) = (run(&[p.default]), run(&[end]));
                for c in 0..2 {
                    let normal = roughness(&a[c][8000..]).max(roughness(&b[c][8000..]));
                    let got = roughness(&moved[c][23_900..]);
                    if got > 1.5 * normal + 0.006 {
                        bad.push(format!("{}.{} → {end}: {got:.4} against {normal:.4}", d.kind, p.name));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "clicks:\n{}", bad.join("\n"));
}

/// Sweep every port over its whole range with a 2 Hz LFO: no zipper noise.
#[test]
fn modulation_is_smooth() {
    let n = 48_000;
    let x = sine(110.0, 0.4, SR, n);
    let mut bad = Vec::new();
    for d in all().filter(|d| !["lofi", "vinyl", "stutter"].contains(&d.kind)) {
        for p in &d.inputs[2..] {
            let lfo: Vec<f32> = sine(2.0, 0.5, SR, n).iter().map(|v| p.min + (p.max - p.min) * (v + 0.5)).collect();
            let mut ins: Vec<(&str, &[f32])> = vec![("left", &x), ("right", &x), (p.name, &lfo)];
            if d.kind == "tape" && p.name != "hiss" {
                ins.push(("hiss", &[0.0]));
            }
            let got = roughness(&fx(d.kind, &ins, n)[0][4800..]);
            if got > 0.02 && !(d.kind == "tape" && p.name == "hiss") {
                bad.push(format!("{}.{}: {got:.4}", d.kind, p.name));
            }
        }
    }
    assert!(bad.is_empty(), "zipper noise:\n{}", bad.join("\n"));
}

/// Nothing may add an offset, and everything must fall silent (or to its own
/// noise floor) after the input ends.
#[test]
fn no_offset_builds_up() {
    let n = 96_000;
    let x: Vec<f32> = noise(n, 0.5).iter().map(|v| v.max(0.0) - 0.125).collect();
    for d in all() {
        let out = fx(d.kind, &[("left", &x), ("right", &x)], n);
        for o in &out {
            let mean = o[n / 2..].iter().sum::<f32>() / (n / 2) as f32;
            assert!(mean.abs() < 0.03, "{} drifts to {mean}", d.kind);
        }
    }
}

#[test]
fn echo_repeats_on_time_and_bounces() {
    let x = impulse(SR as usize * 2);
    let still = [("wow", &[0.0f32][..]), ("flutter", &[0.0]), ("mix", &[1.0]), ("high cut", &[20_000.0])];
    let mut ins = vec![("left", &x[..]), ("right", &x[..]), ("time l", &[0.25]), ("time r", &[0.4])];
    ins.extend(still);
    let out = fx("echo", &ins, x.len());
    // Left after 0.25 s, right 0.4 s later, left again 0.25 s after that.
    let near = |c: usize, t: f32| {
        let a = (t * SR) as usize;
        a.abs_diff(a - 500 + argmax(&out[c][a - 500..a + 500]))
    };
    println!("echo late by {} {} {}", near(0, 0.25), near(1, 0.65), near(0, 0.9));
    assert!(near(0, 0.25) <= 2 && near(1, 0.65) <= 5 && near(0, 0.9) <= 6);
    assert!(peak(&out[1][..30_000]) < 1e-3, "right spoke too early");
}

#[test]
fn echo_runaway_is_bounded_and_alive() {
    let n = SR as usize * 20;
    let mut x = noise(n, 0.5);
    x[24_000..].fill(0.0);
    for drive in [0.0, 1.0] {
        let out = fx("echo", &[("left", &x), ("right", &x), ("feedback", &[1.1]), ("time l", &[0.05]), ("time r", &[0.07]), ("drive", &[drive]), ("mix", &[1.0])], n);
        let end = &out[0][n - 48_000..];
        assert!(peak(end) < 2.5 && rms(end) > 0.02, "drive {drive}: peak {}, rms {}", peak(end), rms(end));
    }
}

#[test]
fn echo_time_bends_or_crossfades() {
    let n = 96_000;
    let x = sine(1000.0, 0.5, SR, n);
    let t = step(0.3, 0.2, 48_000, n);
    let base = [("left", &x[..]), ("right", &x[..]), ("time l", &t[..]), ("cross", &[0.0]), ("feedback", &[0.0]), ("wow", &[0.0]), ("flutter", &[0.0]), ("mix", &[1.0])];
    let mut digital = base.to_vec();
    digital.push(("digital", &[1.0]));
    // While the tape shortens its loop everything sounds higher.
    let window = 49_000..50_500;
    let tape = pitch(&fx("echo", &base, n)[0][window.clone()], SR, 500.0, 3000.0);
    let dig = pitch(&fx("echo", &digital, n)[0][window], SR, 500.0, 3000.0);
    assert!(tape > 1200.0, "tape stayed at {tape}");
    assert!((dig - 1000.0).abs() < 15.0, "digital bent to {dig}");
}

#[test]
fn echo_ducks() {
    let n = 96_000;
    let x = sine(300.0, 0.5, SR, n);
    let level = |duck: f32| rms(&fx("echo", &[("left", &x), ("right", &x), ("duck", &[duck]), ("mix", &[1.0])], n)[0][48_000..]);
    assert!(level(1.0) < 0.2 * level(0.0));
}

#[test]
fn multitap_places_its_taps() {
    let x = impulse(60_000);
    let cfg = Config { points: vec![[1.0, 1.0], [3.0, 0.5], [4.5, 0.25]], ..Default::default() };
    let mut k = make("multitap", &cfg, SR, &SamplePool::default());
    let out = run("multitap", k.as_mut(), &[("left", &x), ("right", &x), ("step", &[0.1]), ("scatter", &[0.0]), ("spread", &[0.0]), ("feedback", &[0.0]), ("mix", &[1.0]), ("high cut", &[20_000.0])], 60_000);
    let p = |t: f32| peak(&out[0][(t * SR) as usize - 20..(t * SR) as usize + 20]);
    assert!((p(0.3) / p(0.1) - 0.5).abs() < 0.02 && (p(0.45) / p(0.1) - 0.25).abs() < 0.02);
    assert!(peak(&out[0][7000..14_000]) < 0.01);
}

/// Depth of the deepest dip between `lo` and `hi`, in dB below the median.
fn notch(x: &[f32], lo: f32, hi: f32) -> f32 {
    let (bin, amp) = spectrum(x, SR);
    let mut a: Vec<f32> = amp[(lo / bin) as usize..(hi / bin) as usize].to_vec();
    a.sort_by(f32::total_cmp);
    20.0 * (a[a.len() / 2] / a[0].max(1e-9)).log10()
}

#[test]
fn flanger_makes_a_comb_and_passes_through_zero() {
    let x = impulse(16_384);
    let common = [("left", &x[..]), ("right", &x[..]), ("rate", &[0.0][..]), ("depth", &[0.0]), ("feedback", &[0.0]), ("tone", &[20_000.0]), ("delay", &[1.0])];
    let out = fx("flanger", &common, x.len());
    // 1 ms comb: notches at 500, 1500 … Hz, peaks at 1000, 2000 …
    let f = |hz: f32| tone_of_impulse(&out[0], hz);
    assert!(20.0 * (f(500.0) / f(1000.0)).log10() < -25.0, "{} {}", f(500.0), f(1000.0));
    assert!(20.0 * (f(1500.0) / f(2000.0)).log10() < -20.0);
    // With the dry path delayed to match, the comb is gone.
    let mut zero = common.to_vec();
    zero.push(("through zero", &[1.0]));
    let out = fx("flanger", &zero, x.len());
    let g = |hz: f32| tone_of_impulse(&out[0], hz);
    assert!((g(500.0) / g(1000.0) - 1.0).abs() < 0.05);
}

/// Magnitude response of an impulse response at one frequency.
fn tone_of_impulse(h: &[f32], hz: f32) -> f32 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, v) in h.iter().enumerate() {
        let a = std::f64::consts::TAU * hz as f64 * i as f64 / SR as f64;
        re += *v as f64 * a.cos();
        im += *v as f64 * a.sin();
    }
    re.hypot(im) as f32
}

#[test]
fn phaser_has_one_notch_per_two_stages() {
    let x = impulse(16_384);
    for stages in [4.0f32, 8.0, 12.0] {
        let out = fx("phaser", &[("left", &x), ("right", &x), ("rate", &[0.0]), ("depth", &[0.0]), ("feedback", &[0.0]), ("centre", &[1000.0]), ("stages", &[stages])], x.len());
        let r: Vec<f32> = (0..2000).map(|i| tone_of_impulse(&out[0], 20.0 * 1000f32.powf(i as f32 / 2000.0))).collect();
        let top = peak(&r);
        let dips = r.windows(3).filter(|w| w[1] < w[0] && w[1] < w[2] && w[1] < 0.1 * top).count();
        assert_eq!(dips, stages as usize / 2, "{stages} stages");
    }
}

#[test]
fn chorus_detunes_in_stereo_and_survives_mono() {
    let n = SR as usize * 4;
    let x = noise(n, 0.3);
    for kind in ["chorus", "ensemble", "rotary"] {
        let out = fx(kind, &[("left", &x), ("right", &x), ("mix", &[1.0])], n);
        let (l, r) = (&out[0][SR as usize..], &out[1][SR as usize..]);
        let mono: Vec<f32> = l.iter().zip(r).map(|(a, b)| 0.5 * (a + b)).collect();
        let loss = 20.0 * (rms(&mono) / (0.5 * (rms(l).powi(2) + rms(r).powi(2))).sqrt().max(1e-9) / 0.5f32.sqrt()).log10();
        let level = 20.0 * (rms(l) / rms(&x)).log10();
        println!("{kind}: wet level {level:.1} dB, mono sum {loss:.1} dB from uncorrelated");
        assert!(loss > -1.5, "{kind} cancels in mono: {loss} dB");
        assert!(level.abs() < 9.0, "{kind} level {level}");
        assert!(notch(&out[0][n - 16_384..], 300.0, 5000.0) > 15.0);
    }
    // A pure tone gets sidebands: that is the detuning.
    let s = sine(1000.0, 0.5, SR, n);
    let out = fx("chorus", &[("left", &s), ("right", &s), ("mix", &[1.0])], n);
    let (bin, amp) = spectrum(&out[0][n - 131_072..], SR);
    let at = |lo: f32, hi: f32| amp[(lo / bin) as usize..(hi / bin) as usize].iter().map(|v| v * v).sum::<f32>().sqrt();
    assert!(at(990.0, 998.0) + at(1002.0, 1010.0) > 0.3 * at(998.0, 1002.0));
}

#[test]
fn rotary_spins_up_and_doppler_shifts() {
    let n = SR as usize * 6;
    let x = sine(2000.0, 0.3, SR, n);
    let speed = step(0.0, 1.0, SR as usize, n);
    let mut k = make("rotary", &Config::default(), SR, &SamplePool::default());
    let out = run("rotary", k.as_mut(), &[("left", &x), ("right", &x), ("speed", &speed)], n);
    let mut t = [0.0; 4];
    k.telemetry(&mut t);
    assert!((t[2] - 6.7).abs() < 0.1 && (t[3] - 5.7).abs() < 0.4, "{t:?}");
    // Sidebands spaced by the horn speed.
    let tail = &out[0][n - 131_072..];
    assert!(tone(tail, 2006.7, SR) > 0.1 * tone(tail, 2000.0, SR));
}

/// The fast sine undershoots -1 by a hair, and a rotor pointing exactly away
/// from a microphone once turned that into the root of a negative number and
/// the organ into silence for the rest of the song.
#[test]
fn rotary_keeps_turning_for_minutes() {
    let n = SR as usize * 240;
    let x: Vec<f32> = (0..n).map(|i| if i % 97 < 40 { 0.2 } else { -0.1 }).collect();
    let out = fx("rotary", &[("left", &x), ("right", &x)], n);
    for (i, half) in out[0].chunks(SR as usize / 2).enumerate() {
        assert!(rms(half) > 0.01, "silent after {} s", i as f32 / 2.0);
    }
}

#[test]
fn tremolo_pans_with_constant_rate() {
    let n = 96_000;
    let x = vec![0.5; n];
    let out = fx("tremolo", &[("left", &x), ("right", &x), ("rate", &[2.0]), ("depth", &[1.0]), ("shape", &[0.0]), ("phase", &[1.0])], n);
    // Opposite gains sum to a constant.
    assert!((4800..n).all(|i| (out[0][i] + out[1][i] - 0.5).abs() < 0.01));
    assert!((tone(&out[0], 2.0, SR) - 0.25).abs() < 0.01);
}

#[test]
fn tape_saturates_bumps_and_darkens() {
    let n = 65_536;
    let clean = [("wow", &[0.0f32][..]), ("flutter", &[0.0]), ("hiss", &[0.0]), ("age", &[0.0])];
    let play = |hz: f32, amp: f32, more: &[(&str, &[f32])]| {
        let x = sine(hz, amp, SR, n);
        let mut ins = vec![("left", &x[..]), ("right", &x[..])];
        ins.extend(clean);
        ins.extend(more.iter().copied());
        fx("tape", &ins, n)[0][8192..].to_vec()
    };
    let gain = |hz: f32, amp: f32, more: &[(&str, &[f32])]| {
        20.0 * (tone(&play(hz, amp, more), hz, SR) / amp).log10()
    };
    // Third harmonic: small at low level, tape-like when hot.
    let hd = |amp: f32| { let y = play(500.0, amp, &[]); tone(&y, 1500.0, SR) / tone(&y, 500.0, SR) };
    println!("tape 3rd harmonic: -30 dBFS {:.3}%, -6 dBFS {:.2}%, 0 dBFS {:.2}%", 100.0 * hd(0.03), 100.0 * hd(0.5), 100.0 * hd(1.0));
    assert!(hd(0.03) < 0.005 && hd(1.0) > 0.03 && hd(1.0) < 0.3);
    let bump = gain(80.0, 0.05, &[]) - gain(1000.0, 0.05, &[]);
    assert!((1.0..5.0).contains(&bump), "head bump {bump} dB");
    let top = |ips: f32| gain(12_000.0, 0.05, &[("speed", &[ips])]) - gain(1000.0, 0.05, &[("speed", &[ips])]);
    println!("tape 12 kHz: 30 ips {:.1} dB, 15 ips {:.1}, 7.5 ips {:.1}, 3.75 ips {:.1}", top(30.0), top(15.0), top(7.5), top(3.75));
    assert!(top(30.0) > -1.5 && top(15.0) > -4.0 && top(3.75) < -8.0);
    // The dry path lines up with the wet one.
    let y = play(300.0, 0.05, &[("mix", &[0.5])]);
    assert!(rms(&y) > 0.05 * 0.6);
}

#[test]
fn tape_wow_has_believable_depth() {
    let n = SR as usize * 6;
    let x = sine(3000.0, 0.1, SR, n);
    let out = fx("tape", &[("left", &x), ("right", &x), ("wow", &[1.0]), ("flutter", &[0.0]), ("hiss", &[0.0]), ("age", &[0.0])], n);
    let p: Vec<f32> = (1..11).map(|i| pitch(&out[0][i * 24_000..i * 24_000 + 6000], SR, 2000.0, 4000.0)).collect();
    let dev = p.iter().map(|f| (f / 3000.0 - 1.0).abs()).fold(0.0, f32::max);
    println!("full wow bends the pitch by up to {:.2}%", 100.0 * dev);
    assert!((0.002..0.03).contains(&dev), "{p:?}");
}

#[test]
fn vinyl_crackles_and_folds_bass() {
    let n = SR as usize * 4;
    let silent = vec![0.0; n];
    let out = fx("vinyl", &[("left", &silent), ("right", &silent)], n);
    let floor = 20.0 * rms(&out[0]).log10();
    println!("vinyl floor {floor:.1} dBFS, loudest tick {:.1} dBFS", 20.0 * peak(&out[0]).log10());
    assert!((-70.0..-38.0).contains(&floor) && peak(&out[0]) > 6.0 * rms(&out[0]));
    let quiet = [("crackle", &[0.0f32][..]), ("scratch", &[0.0]), ("noise", &[0.0]), ("rumble", &[0.0]), ("warp", &[0.0]), ("wear", &[0.0])];
    let bass = sine(40.0, 0.3, SR, n);
    let other: Vec<f32> = bass.iter().map(|v| -v).collect();
    let mut ins = vec![("left", &bass[..]), ("right", &other[..]), ("mono bass", &[300.0])];
    ins.extend(quiet);
    assert!(rms(&fx("vinyl", &ins, n)[0][9600..]) < 0.25 * rms(&bass));
}

#[test]
fn lofi_aliases_only_when_asked() {
    let n = 65_536;
    let x = sine(7000.0, 0.5, SR, n);
    let y = |aa: f32| {
        fx("lofi", &[("left", &x), ("right", &x), ("rate", &[10_000.0]), ("bits", &[16.0]), ("jitter", &[0.0]), ("anti-alias", &[aa])], n)[0].clone()
    };
    // 7 kHz sampled at 10 kHz folds to 3 kHz.
    let (raw, filtered) = (tone(&y(0.0), 3000.0, SR), tone(&y(1.0), 3000.0, SR));
    assert!(raw > 0.2 && filtered < 0.1 * raw, "{raw} {filtered}");
    // Bits: the noise of 6 bits is far above that of 12.
    let s = sine(440.0, 0.5, SR, n);
    let err = |bits: f32| {
        let o = fx("lofi", &[("left", &s), ("right", &s), ("rate", &[48_000.0]), ("bits", &[bits]), ("jitter", &[0.0]), ("compand", &[0.0]), ("smooth", &[0.0]), ("anti-alias", &[0.0])], n);
        let (bin, amp) = spectrum(&o[0][n / 2..], SR);
        let away = |i: usize| (i as f32 * bin - 440.0).abs() > 8.0 * bin;
        amp.iter().enumerate().filter(|(i, _)| away(*i)).map(|(_, a)| a * a).sum::<f32>().sqrt()
    };
    let ratio = 20.0 * (err(5.0) / err(9.0)).log10();
    assert!((15.0..33.0).contains(&ratio), "4 bits made {ratio} dB");
}

#[test]
fn stutter_repeats_the_slice() {
    let n = 48_000;
    // A ramp makes every source position recognisable.
    let x: Vec<f32> = (0..n).map(|i| i as f32 / n as f32).collect();
    let gate = step(0.0, 1.0, 10_000, n).iter().enumerate().map(|(i, g)| if i < 40_000 { *g } else { 0.0 }).collect::<Vec<_>>();
    let slice = [0.1f32];
    let base = [("left", &x[..]), ("right", &x[..]), ("gate", &gate[..]), ("length", &slice[..])];
    let out = fx("stutter", &base, n);
    assert_eq!(out[0][5000], x[5000]);
    assert_eq!(out[0][12_000], x[12_000]);
    for k in 1..5 {
        let at = 10_000 + k * 4800 + 2400;
        assert!((out[0][at] - x[12_400]).abs() < 2e-4, "repeat {k}: {} against {}", out[0][at], x[12_400]);
    }
    assert_eq!(out[0][45_000], x[45_000]);
    let mut back = base.to_vec();
    back.push(("reverse", &[1.0]));
    let out = fx("stutter", &back, n);
    assert!((out[0][10_000 + 4800 + 1000] - x[10_000 + 3800]).abs() < 2e-4);
}

#[test]
fn tapestop_stops_and_lands_on_time() {
    let n = 96_000;
    let x = sine(1000.0, 0.5, SR, n);
    let gate: Vec<f32> = (0..n).map(|i| if (20_000..60_000).contains(&i) { 1.0 } else { 0.0 }).collect();
    let out = fx("tapestop", &[("left", &x), ("right", &x), ("stop", &gate), ("stop time", &[0.5]), ("start time", &[0.3])], n);
    assert!(out[0][..20_000] == x[..20_000], "not transparent");
    let p = pitch(&out[0][28_000..30_000], SR, 200.0, 2000.0);
    assert!(p > 200.0 && p < 800.0, "pitch while stopping {p}");
    assert!(peak(&out[0][46_000..60_000]) < 1e-3, "still sounding");
    let late = 60_000 + 15_000;
    assert!((late..n).all(|i| (out[0][i] - x[i]).abs() < 1e-3), "did not land on the live signal");
}

#[test]
fn looper_loops_layers_and_clears() {
    let n = 48_000 * 3;
    // 100 Hz held for exactly half a second loops without a seam.
    let x: Vec<f32> = sine(100.0, 0.4, SR, n).iter().enumerate().map(|(i, v)| if (9600..33_600 + 300).contains(&i) { *v } else { 0.0 }).collect();
    let gate = |a: usize, b: usize| move |i: usize| if (a..b).contains(&i) { 1.0f32 } else { 0.0 };
    let record: Vec<f32> = (0..n).map(gate(9600, 33_600)).collect();
    let clear: Vec<f32> = (0..n).map(gate(120_000, 120_100)).collect();
    let out = fx("looper", &[("left", &x), ("right", &x), ("record", &record), ("clear", &clear)], n);
    let whole = sine(100.0, 0.4, SR, n);
    assert!((34_200..119_900).all(|i| (out[0][i] - whole[i]).abs() < 0.01), "loop differs from the held note");
    assert!(peak(&out[0][121_000..]) == 0.0);

    // A second layer adds up.
    let second: Vec<f32> = (0..n).map(|i| gate(9600, 33_600)(i) + gate(60_000, 90_000)(i)).collect();
    let x: Vec<f32> = (0..n).map(|i| if i < 50_000 { 0.2 } else if i < 95_000 { 0.1 } else { 0.0 }).collect();
    let out = fx("looper", &[("left", &x), ("right", &x), ("record", &second)], n);
    assert!((out[0][n - 5000] - 0.3).abs() < 0.01, "{}", out[0][n - 5000]);

    // A knob turned while layering doesn't leave a hard edge on the tape.
    let speed: Vec<f32> = (0..n).map(|i| if gate(70_000, 72_000)(i) > 0.0 { 1.5 } else { 1.0 }).collect();
    let second: Vec<f32> = (0..n).map(|i| gate(9600, 33_600)(i) + gate(60_000, 70_500)(i)).collect();
    let x: Vec<f32> = (0..n).map(|i| if i < 95_000 { 0.2 } else { 0.0 }).collect();
    let out = fx("looper", &[("left", &x), ("right", &x), ("record", &second), ("speed", &speed)], n);
    let step = crate::osc::measure::max_step(&out[0][96_000..]);
    assert!(step < 0.003, "the layer ends with a step of {step}");
}
