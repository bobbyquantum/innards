use super::InterPeak;
use crate::kernel::Rng;
use crate::testkit::*;
use crate::{Config, Kernel, SamplePool};

const SR: f32 = 48_000.0;

fn build(kind: &str, mode: u32, sr: f32) -> Box<dyn Kernel> {
    make(kind, &Config { mode, ..Default::default() }, sr, &SamplePool::default())
}

/// Same signal on both channels, constant parameters.
fn stereo(kind: &str, params: &[(&str, f32)], x: &[f32]) -> Vec<Vec<f32>> {
    let vals: Vec<(&str, [f32; 1])> = params.iter().map(|(n, v)| (*n, [*v])).collect();
    let mut ins: Vec<(&str, &[f32])> = vals.iter().map(|(n, v)| (*n, v.as_slice())).collect();
    ins.push(("left", x));
    ins.push(("right", x));
    run(kind, build(kind, 0, SR).as_mut(), &ins, x.len())
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}
fn amp(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}
fn noise(n: usize, a: f32, seed: u64) -> Vec<f32> {
    let mut r = Rng::new(seed);
    (0..n).map(|_| r.bipolar() * a).collect()
}

/// A frequency near `hz` that sits on an FFT bin of 65536 frames but whose
/// aliases do not land on its own harmonics.
fn odd(hz: f32) -> f32 {
    ((hz / SR * 32_768.0).round() * 2.0 + 1.0) * SR / 65_536.0
}

/// Everything below 20 kHz that is not a harmonic of `hz`, relative to all
/// harmonics, in dB.
fn alias_db(y: &[f32], hz: f32) -> f32 {
    let (bw, a) = spectrum(y, SR);
    let bin = (hz / bw).round() as usize;
    let (mut bad, mut good) = (0.0f32, 0.0f32);
    for (i, a) in a.iter().enumerate().take((20_000.0 / bw) as usize).skip(4) {
        let d = i % bin;
        if d.min(bin - d) > 3 { bad += a * a } else { good += a * a }
    }
    db((bad / good).sqrt())
}

/// Peak at 8 times the rate, by a long windowed sinc.
fn fine_peak(x: &[f32]) -> f32 {
    let mut m = 0.0f32;
    for i in 32..x.len() - 32 {
        if x[i].abs().max(x[i + 1].abs()) < 0.3 {
            continue;
        }
        for p in 0..8 {
            let f = p as f64 / 8.0;
            let mut y = 0.0;
            for k in -31i32..=32 {
                let t = k as f64 - f;
                let s = if t.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * t).sin() / (std::f64::consts::PI * t) };
                y += x[(i as i32 + k) as usize] as f64 * s * (0.5 + 0.5 * (std::f64::consts::PI * t / 33.0).cos());
            }
            m = m.max(y.abs() as f32);
        }
    }
    m
}

fn curve(over: f32, ratio: f32, knee: f32) -> f32 {
    let s = 1.0 - 1.0 / ratio;
    if 2.0 * over <= -knee {
        0.0
    } else if 2.0 * over < knee {
        s * (over + knee / 2.0).powi(2) / (2.0 * knee)
    } else {
        s * over
    }
}

#[test]
fn compressor_static_curve() {
    let mut worst = 0.0f32;
    for (thr, ratio, knee) in [(-20.0, 4.0, 0.0), (-30.0, 2.0, 12.0), (-18.0, 20.0, 6.0)] {
        for rms_mix in [0.0, 0.5, 1.0] {
            for level in [-50.0, -32.0, -24.0, -18.0, -10.0, 0.0] {
                let x = sine(1000.0, amp(level), SR, 72_000);
                let y = stereo("comp", &[("threshold", thr), ("ratio", ratio), ("knee", knee), ("rms", rms_mix)], &x);
                let got = db(tone(&y[0][48_000..], 1000.0, SR));
                let want = level - curve(level - thr, ratio, knee);
                worst = worst.max((got - want).abs());
                assert!((got - want).abs() < 0.3, "thr {thr} ratio {ratio} knee {knee} rms {rms_mix} in {level}: {got} vs {want}");
            }
        }
    }
    println!("comp worst static error {worst:.3} dB");
}

#[test]
fn glue_static_curve() {
    let mut worst = 0.0f32;
    for ratio in [2.0, 4.0, 10.0] {
        for level in [-40.0, -26.0, -12.0, -6.0, 0.0] {
            let x = sine(1000.0, amp(level), SR, 96_000);
            let y = stereo("glue", &[("threshold", -20.0), ("ratio", ratio), ("color", 0.0)], &x);
            let got = db(tone(&y[0][72_000..], 1000.0, SR));
            let want = level - curve(level + 20.0, ratio, 0.0);
            worst = worst.max((got - want).abs());
            assert!((got - want).abs() < 0.3, "ratio {ratio} in {level}: {got} vs {want}");
        }
    }
    println!("glue worst static error {worst:.3} dB");
}

#[test]
fn compressor_timing() {
    // 20 dB over at ratio 2 = 10 dB reduction; 63 % is 6.32 dB.
    let n = 96_000;
    let x: Vec<f32> = (0..n).map(|i| if (24_000..48_000).contains(&i) { 1.0 } else { 0.001 }).collect();
    for (a, r) in [(0.001, 0.05), (0.01, 0.1), (0.05, 0.3)] {
        let y = stereo("comp", &[("threshold", -20.0), ("ratio", 2.0), ("knee", 0.0), ("rms", 0.0), ("auto", 0.0), ("attack", a), ("release", r)], &x);
        let gr: Vec<f32> = y[2].iter().map(|g| -db(*g)).collect();
        let full = gr[47_990];
        let up = (24_000..48_000).find(|i| gr[*i] > full * 0.632).unwrap() - 24_000;
        let down = (48_000..n).find(|i| gr[*i] < full * 0.368).unwrap() - 48_000;
        println!("attack {a}: {:.4} s, release {r}: {:.4} s", up as f32 / SR, down as f32 / SR);
        assert!((up as f32 / SR / a - 1.0).abs() < 0.05);
        // The attack smoothing follows the release, so it adds its own time.
        assert!(((down as f32 / SR) / (r + a) - 1.0).abs() < 0.08);
    }
    // Auto release: after a long loud passage recovery is much slower.
    let at = |auto| {
        let y = stereo("comp", &[("threshold", -20.0), ("ratio", 2.0), ("auto", auto), ("release", 0.05)], &x);
        -db(y[2][48_000 + 9600])
    };
    assert!(at(0.0) < 0.5 && at(1.0) > 5.0, "{} {}", at(0.0), at(1.0));
}

#[test]
fn sidechain_mix_and_linking() {
    let n = 48_000;
    let (quiet, loud) = (sine(300.0, 0.05, SR, n), sine(60.0, 1.0, SR, n));
    let go = |kind: &str, extra: &[(&str, f32)]| {
        let vals: Vec<(&str, [f32; 1])> = extra.iter().map(|(n, v)| (*n, [*v])).collect();
        let mut ins: Vec<(&str, &[f32])> = vals.iter().map(|(n, v)| (*n, v.as_slice())).collect();
        ins.extend([("left", quiet.as_slice()), ("right", &quiet), ("side l", &loud)]);
        let y = run(kind, build(kind, 0, SR).as_mut(), &ins, n);
        db(rms(&y[0][n / 2..]) / rms(&quiet[n / 2..]))
    };
    for kind in ["comp", "glue"] {
        let hp = ("side hp", 20.0);
        assert!(go(kind, &[hp]).abs() < 0.05);
        assert!(go(kind, &[("use side", 1.0), hp]) < -7.0, "{kind} {}", go(kind, &[("use side", 1.0), hp]));
        // High-passing the key above the bass note frees the signal.
        assert!(go(kind, &[("use side", 1.0), ("side hp", 500.0)]) > -1.0, "{kind}");
        assert!(go(kind, &[("use side", 1.0), hp, ("mix", 0.0)]).abs() < 0.01);
    }
    // One loud channel turns both down equally.
    let y = run("comp", build("comp", 0, SR).as_mut(), &[("left", &loud), ("right", &quiet)], n);
    assert!(db(rms(&y[1][n / 2..]) / rms(&quiet[n / 2..])) < -7.0);
}

#[test]
fn compressor_distortion_is_low() {
    let x = sine(100.0, 0.7, SR, 131_072);
    for (kind, p) in [("comp", vec![("threshold", -20.0)]), ("glue", vec![("threshold", -20.0), ("color", 0.0), ("side hp", 20.0)])] {
        let y = stereo(kind, &p, &x);
        let t = &y[0][48_000..];
        let thd = db((2..8).map(|k| tone(t, 100.0 * k as f32, SR).powi(2)).sum::<f32>().sqrt() / tone(t, 100.0, SR));
        println!("{kind} THD at 100 Hz: {thd:.1} dB");
        assert!(thd < -45.0, "{kind} {thd}");
    }
}

#[test]
fn limiter_holds_the_ceiling() {
    for mode in 0..3 {
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            let n = 96_000;
            // Noise bursts, spikes, high sines between samples, full-scale squares.
            let mut x = noise(n, 1.0, 5);
            for i in 0..n {
                x[i] *= if (i / 5000) % 2 == 0 { 0.1 } else { 3.0 };
                if i % 7919 == 0 { x[i] = 20.0 }
                if i > 60_000 { x[i] = 1.5 * (i as f32 * 0.7853 + 0.7).sin() }
                if i > 80_000 { x[i] = if (i / 50) % 2 == 0 { 2.0 } else { -2.0 } }
            }
            for ceiling in [-1.0, -6.0] {
                let mut k = build("limiter", mode, sr);
                let y = run("limiter", k.as_mut(), &[("left", &x), ("gain", &[6.0]), ("ceiling", &[ceiling])], n);
                assert!(peak(&y[0]) <= amp(ceiling) * 1.000_01, "{}", peak(&y[0]));
                let tp = db(fine_peak(&y[0][59_000..79_000])) - ceiling;
                println!("limiter mode {mode} sr {sr} ceiling {ceiling}: true peak {tp:+.2} dB");
                assert!(tp < 0.3, "true peak {tp}");
            }
        }
    }
}

#[test]
fn limiter_is_transparent_and_on_time() {
    let x = noise(48_000, 0.4, 9);
    let mut k = build("limiter", 0, SR);
    let d = k.latency();
    let y = run("limiter", k.as_mut(), &[("left", &x), ("right", &x), ("ceiling", &[0.0])], x.len());
    println!("limiter latency {d} samples = {:.2} ms", d as f32 / SR * 1000.0);
    assert!((d..x.len()).all(|i| (y[0][i] - x[i - d]).abs() < 1e-6));
    // Steady 6 dB of limiting on a bass note.
    for hz in [50.0, 200.0, 1000.0] {
        let y = stereo("limiter", &[("gain", 6.0), ("ceiling", 0.0)], &sine(hz, 1.0, SR, 144_000));
        let t = &y[0][96_000..];
        let thd = db((2..9).map(|k| tone(t, hz * k as f32, SR).powi(2)).sum::<f32>().sqrt() / tone(t, hz, SR));
        println!("limiter {hz} Hz 6 dB: THD {thd:.1} dB, level {:.2} dB", db(tone(t, hz, SR)));
        assert!(thd < -40.0 && db(tone(t, hz, SR)) > -0.6, "{hz}: {thd} {}", db(tone(t, hz, SR)));
    }
}

#[test]
fn inter_sample_meter_is_accurate() {
    // 12 kHz sampled at 45°: samples read 3 dB low.
    let x: Vec<f32> = (0..500).map(|i| (std::f32::consts::FRAC_PI_2 * i as f32 + std::f32::consts::FRAC_PI_4).sin()).collect();
    let mut p = InterPeak::new();
    let m = x.iter().map(|v| p.push([*v, 0.0])).skip(50).fold(0.0f32, f32::max);
    assert!(db(m).abs() < 0.1, "{}", db(m));
}

#[test]
fn gate_opens_holds_and_closes() {
    let n = 96_000;
    let seg = |i: usize| match i {
        0..24_000 => 0.001,       // −60: shut
        24_000..48_000 => 0.1,    // −20: open
        48_000..60_000 => 0.0079, // −42: inside the hysteresis, stays open
        _ => 0.001,
    };
    let x: Vec<f32> = sine(200.0, 1.0, SR, n).iter().enumerate().map(|(i, v)| v * seg(i)).collect();
    let y = stereo("gate", &[("hold", 0.05), ("release", 0.05), ("range", 40.0)], &x);
    let open = &y[2];
    assert!(open[23_000] < 0.05);
    let t = open[24_000..].iter().position(|v| *v > 0.9).unwrap();
    println!("gate opens in {:.2} ms", t as f32 / 48.0);
    assert!(t < 200, "{t}");
    assert!(open[59_900] > 0.99);
    let shut = open[60_000..].iter().position(|v| *v < 0.95).unwrap() as f32 / SR;
    println!("gate starts closing after {shut:.3} s");
    assert!((0.05..0.09).contains(&shut));
    assert!(db(rms(&y[0][90_000..]) / rms(&x[90_000..])) < -39.0);
    assert!(db(rms(&y[0][30_000..40_000]) / rms(&x[30_000..40_000])).abs() < 0.05);
    // Expander: 10 dB below the threshold at ratio 2 loses another 10 dB.
    let x = sine(500.0, amp(-50.0), SR, 48_000);
    let y = stereo("gate", &[("ratio", 2.0)], &x);
    let g = db(rms(&y[0][24_000..]) / rms(&x[24_000..]));
    assert!((g + 10.0).abs() < 0.6, "{g}");
}

/// Decaying noise hits.
fn hits(level: f32) -> Vec<f32> {
    noise(48_000, 1.0, 11).iter().enumerate().map(|(i, v)| level * v * (-((i % 24_000) as f32) / 4000.0).exp()).collect()
}

#[test]
fn transient_shaper_ignores_level() {
    for level in [1.0, 0.05] {
        let x = hits(level);
        let part = |y: &[f32], a: usize, b: usize| db(rms(&y[24_000 + a..24_000 + b]) / rms(&x[24_000 + a..24_000 + b]));
        for (att, sus) in [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let y = &stereo("transient", &[("attack", att), ("sustain", sus)], &x)[0];
            let (hit, body, tail) = (part(y, 24, 300), part(y, 2400, 4800), part(y, 9600, 14_400));
            println!("transient level {level} att {att} sus {sus}: hit {hit:+.1} body {body:+.1} tail {tail:+.1} dB");
            match (att as i32, sus as i32) {
                (0, 0) => assert!(hit.abs() < 0.01 && tail.abs() < 0.01),
                (1, _) => assert!(hit > 4.0 && tail.abs() < 1.5),
                (-1, _) => assert!(hit < -4.0 && tail.abs() < 1.5),
                (_, 1) => assert!(tail > 5.0 && hit.abs() < 2.5),
                _ => assert!(tail < -5.0 && hit.abs() < 2.5),
            }
        }
    }
}

#[test]
fn multiband_squashes_towards_the_middle() {
    let level = |a: f32, depth: f32| {
        let x = noise(96_000, a, 2);
        let y = stereo("multiband", &[("depth", depth)], &x);
        (db(rms(&x)), db(rms(&y[0][48_000..])))
    };
    for depth in [0.0, 0.4, 1.0] {
        let (l0, l1) = level(0.02, depth);
        let (h0, h1) = level(1.0, depth);
        println!("multiband depth {depth}: {l0:.1} -> {l1:.1}, {h0:.1} -> {h1:.1} dB, range {:.1} -> {:.1}", h0 - l0, h1 - l1);
        if depth == 0.0 {
            assert!((l1 - l0).abs() < 0.2 && (h1 - h0).abs() < 0.2);
        } else {
            assert!((h1 - l1) < (h0 - l0) * (1.0 - 0.6 * depth));
        }
    }
    // Turning up the depth must not just turn the music down.
    let pink = run("noise", build("noise", 0, SR).as_mut(), &[], 192_000).remove(1);
    for level in [-24.0, -18.0, -12.0] {
        let k = amp(level) / rms(&pink);
        let x: Vec<f32> = pink.iter().map(|v| v * k).collect();
        for depth in [0.4, 1.0] {
            let y = stereo("multiband", &[("depth", depth)], &x);
            let g = db(rms(&y[0][48_000..]) / rms(&x[48_000..]));
            println!("multiband pink {level} dB depth {depth}: {g:+.1} dB");
            assert!(g.abs() < 6.5 && (level != -18.0 || g.abs() < 1.0));
        }
    }
    // Hiss near the floor is not dragged up.
    let (a, b) = level(0.0001, 1.0);
    assert!(b - a < 8.0, "{a} {b}");
}

#[test]
fn clipper_never_exceeds_and_stays_clean() {
    let x = noise(48_000, 2.0, 4);
    for soft in [0.0, 0.5, 1.0] {
        let y = stereo("clipper", &[("drive", 12.0), ("soft", soft), ("ceiling", -1.0), ("tone", 0.5)], &x);
        assert!(peak(&y[0]) <= amp(-1.0) * 1.000_01);
    }
    // Quiet signals pass at unity.
    let x = sine(1000.0, 0.05, SR, 48_000);
    let y = stereo("clipper", &[], &x);
    assert!((tone(&y[0][24_000..], 1000.0, SR) / 0.05 - 1.0).abs() < 0.01);
    for hz in [odd(2200.0), odd(5000.0)] {
        let x = sine(hz, 1.0, SR, 65_536 + 8192);
        for soft in [0.0, 0.5, 1.0] {
            let y = stereo("clipper", &[("drive", 12.0), ("soft", soft), ("ceiling", 0.0)], &x);
            let a = alias_db(&y[0][8192..], hz);
            println!("clipper {hz:.0} Hz soft {soft}: alias {a:.1} dB");
            assert!(a < -48.0, "{hz} soft {soft}: {a}");
        }
    }
}

#[test]
fn saturator_quality() {
    for hz in [odd(700.0), odd(2200.0), odd(5000.0)] {
        let x = sine(hz, 0.5, SR, 65_536 + 48_000);
        for c in 0..5 {
            for drive in [6.0, 18.0, 36.0] {
                let y = stereo("sat", &[("drive", drive), ("curve", c as f32)], &x);
                let y = &y[0][48_000..];
                assert!(y.len() >= 65_536);
                let a = alias_db(y, hz);
                let naive: Vec<f32> = x[48_000..].iter().map(|v| (v * amp(drive)).clamp(-1.0, 1.0)).collect();
                println!("sat {hz:.0} Hz curve {c} drive {drive}: level {:+.1} dB, alias {a:.1} dB (naive hard clip {:.1})", db(rms(y) / rms(&x)), alias_db(&naive, hz));
                // Folding a sine 40 times over is noise by design.
                let limit = match (c, drive as i32) { (3, 36) => 10.0, (_, 36) => -30.0, _ => -45.0 };
                assert!(a < limit, "{hz} curve {c} drive {drive}: {a}");
                assert!(db(rms(y) / rms(&x)).abs() < if c == 3 { 14.0 } else { 7.0 });
                let dc = y.iter().sum::<f32>() / y.len() as f32;
                assert!(dc.abs() < 2e-3, "dc {dc}");
            }
        }
    }
    let x = sine(750.0, 0.5, SR, 96_000);
    let h2 = |b: f32| {
        let y = stereo("sat", &[("bias", b)], &x);
        db(tone(&y[0][48_000..], 1500.0, SR) / tone(&y[0][48_000..], 750.0, SR))
    };
    println!("sat second harmonic: bias 0 {:.1} dB, bias 0.5 {:.1} dB", h2(0.0), h2(0.5));
    assert!(h2(0.0) < -90.0 && h2(0.5) > -25.0);
    // Clean at mix 0, up to the top.
    for hz in [100.0, 5000.0, 15_000.0] {
        let x = sine(hz, 0.5, SR, 48_000);
        let y = stereo("sat", &[("mix", 0.0), ("drive", 30.0)], &x);
        assert!(db(tone(&y[0][24_000..], hz, SR) / 0.5).abs() < 0.15, "{hz}");
    }
}

#[test]
fn ducker_follows_the_beat() {
    // 120 bpm: a beat is 24000 samples.
    let n = 120_000;
    let beat: Vec<f32> = (0..n).map(|i| i as f32 / 24_000.0).collect();
    let x = vec![1.0; n];
    let y = run("duck", build("duck", 0, SR).as_mut(), &[("left", &x), ("beat", &beat), ("depth", &[1.0])], n);
    let g = &y[2];
    for b in 1..5 {
        let i = b * 24_000;
        assert!(g[i + 500] < 0.02, "beat {b}: {}", g[i + 500]);
        assert!(g[i + 15_000] > 0.98 && g[i - 10] > 0.99);
    }
    let step = g.windows(2).skip(48_000).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    assert!(step < 0.02, "click {step}");
    // Unwired or stopped: transparent.
    let y = run("duck", build("duck", 0, SR).as_mut(), &[("left", &x)], n);
    assert!(y[0].iter().all(|v| (*v - 1.0).abs() < 1e-5));
    // Trigger.
    let mut t = vec![0.0; n];
    t[50_000..51_000].fill(1.0);
    let y = run("duck", build("duck", 0, SR).as_mut(), &[("left", &x), ("trigger", &t), ("depth", &[1.0]), ("release", &[0.25])], n);
    assert!(y[2][49_999] > 0.999 && y[2][50_600] < 0.05 && y[2][62_600] > 0.99);
}

#[test]
fn follower_reads_levels() {
    for r in [0.0, 1.0] {
        for level in [-40.0, -12.0, 0.0] {
            let x = sine(500.0, amp(level), SR, 48_000);
            let y = run("follow", build("follow", 0, SR).as_mut(), &[("in", &x), ("rms", &[r])], x.len());
            let got = y[1][40_000..].iter().sum::<f32>() / 8000.0;
            assert!((got - level).abs() < 0.3, "rms {r}: {got} vs {level}");
        }
    }
}

/// The structural modes get the torture test too.
#[test]
fn modes_survive_torture() {
    for (kind, modes) in [("limiter", 1..3), ("eq8", 1..3), ("eqband", 1..5), ("allpass", 2..13)] {
        for mode in modes {
            torture(kind, &Config { mode, ..Default::default() }, &SamplePool::default());
        }
    }
}

/// Same input, same output: after a reset bit for bit, and whatever the
/// block sizes are to well below audibility.
#[test]
fn renders_repeat() {
    let n = 6000;
    let x = noise(n, 0.7, 3);
    for def in crate::filter::DEFS.iter().chain(super::DEFS) {
        let ins: Vec<(&str, &[f32])> = def.inputs.iter().take(1).map(|p| (p.name, x.as_slice())).collect();
        let mut k = build(def.kind, 0, SR);
        let first = run(def.kind, k.as_mut(), &ins, n);
        k.reset();
        assert_eq!(first, run(def.kind, k.as_mut(), &ins, n), "{} after reset", def.kind);
        k.reset();
        let consts: Vec<[f32; 1]> = def.inputs.iter().map(|p| [p.default]).collect();
        for i in 0..n {
            let mut frame: Vec<&[f32]> = consts.iter().map(|c| &c[..]).collect();
            frame[0] = &x[i..i + 1];
            let mut out = vec![[0.0f32; 1]; def.outputs.len()];
            let mut o: Vec<&mut [f32]> = out.iter_mut().map(|c| &mut c[..]).collect();
            k.process(&frame, &mut o);
            for (a, b) in out.iter().zip(&first) {
                assert!((a[0] - b[i]).abs() <= 1e-5 * b[i].abs().max(1.0), "{} frame {i}: {} vs {}", def.kind, a[0], b[i]);
            }
        }
    }
}
