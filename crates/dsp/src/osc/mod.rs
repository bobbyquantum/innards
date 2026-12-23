//! Oscillators, wavetables, and the control sources that go with them:
//! LFOs, envelopes, step sequencing.

use crate::kernel::KernelDef;

pub mod additive;
pub(crate) mod blep;
pub mod chaos;
pub mod env;
pub mod fm;
pub mod lfo;
pub mod seq;
pub mod supersaw;
pub(crate) mod util;
pub mod vco;
pub mod wavetable;

/// RMS every sounding kernel aims for at its defaults: −12 dBFS.
pub(crate) const LEVEL: f32 = 0.251_189;

pub const DEFS: &[KernelDef] = &[
    vco::DEF,
    supersaw::DEF,
    wavetable::DEF,
    fm::OP,
    fm::FM4,
    additive::DEF,
    chaos::DEF,
    seq::PULSE_TRAIN,
    seq::CLICK,
    lfo::DEF,
    env::ADSR,
    env::AHD,
    env::POINTS,
    seq::STEPS,
    seq::SAMPLE_HOLD,
    seq::SLEW,
    seq::QUANTIZE,
];

#[cfg(test)]
pub(crate) mod measure {
    use crate::testkit::*;

    /// Worst alias in dB relative to the strongest partial: everything between
    /// 20 Hz and 18 kHz that isn't within a few bins of a harmonic of `hz`.
    pub fn alias_db(x: &[f32], hz: f32, sr: f32) -> f32 {
        let (bin, amp) = blackman_spectrum(x, sr);
        let peak = amp.iter().fold(1e-12f32, |m, v| m.max(*v));
        let mut worst = 1e-12f32;
        for (i, a) in amp.iter().enumerate() {
            let f = i as f32 * bin;
            let off = (f / hz - (f / hz).round()).abs() * hz;
            if f > 20.0 && f < 18_000.0 && off > 6.0 * bin {
                worst = worst.max(*a);
            }
        }
        20.0 * (worst / peak).log10()
    }

    /// Like `testkit::spectrum`, with a window whose sidelobes stay out of
    /// the way of −90 dB measurements (4-term Blackman-Harris).
    pub fn blackman_spectrum(x: &[f32], sr: f32) -> (f32, Vec<f32>) {
        let n = (x.len() + 1).next_power_of_two() / 2;
        let w = |i: usize| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()
        };
        let mut re: Vec<f32> = (0..n).map(|i| (x[i] as f64 * w(i)) as f32).collect();
        let mut im = vec![0.0; n];
        crate::fft::Fft::new(n).forward(&mut re, &mut im);
        let k = 2.0 / (n as f32 * 0.35875);
        (
            sr / n as f32,
            (0..n / 2).map(|i| re[i].hypot(im[i]) * k).collect(),
        )
    }

    /// Cents between the strongest partial near `hz` and `hz`, by phase
    /// advance between two windows: precise to well under 0.1 cent.
    pub fn cents_off(x: &[f32], hz: f32, sr: f32) -> f32 {
        let phase = |from: usize, len: usize, f: f64| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for i in 0..len {
                let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / len as f64).cos();
                let a = std::f64::consts::TAU * f * (from + i) as f64 / sr as f64;
                re += x[from + i] as f64 * h * a.cos();
                im -= x[from + i] as f64 * h * a.sin();
            }
            (im.atan2(re), re.hypot(im))
        };
        // Coarse search over ±60 cents, then two rounds of phase refinement.
        let len = (x.len() / 2).max(256);
        let mut f = (-24..=24)
            .map(|c| hz as f64 * (c as f64 * 2.5 / 1200.0).exp2())
            .max_by(|a, b| phase(0, len, *a).1.total_cmp(&phase(0, len, *b).1))
            .unwrap();
        for hop in [len / 8, len / 2, x.len() - len] {
            let hop = hop.max(1);
            let (a, b) = (phase(0, len, f).0, phase(hop, len, f).0);
            let d = (b - a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                - std::f64::consts::PI;
            f += d * sr as f64 / (std::f64::consts::TAU * hop as f64);
        }
        (1200.0 * (f / hz as f64).log2()) as f32
    }

    /// Largest jump between neighbouring samples.
    pub fn max_step(x: &[f32]) -> f32 {
        x.windows(2).fold(0.0, |m, w| m.max((w[1] - w[0]).abs()))
    }

    pub fn db(x: f32) -> f32 {
        20.0 * x.max(1e-12).log10()
    }

    pub fn mean(x: &[f32]) -> f32 {
        x.iter().sum::<f32>() / x.len() as f32
    }

    #[test]
    fn cents_are_measured_right() {
        let x = sine(441.0, 0.5, 48_000.0, 32_768);
        let want = 1200.0 * (441.0f32 / 440.0).log2();
        assert!((cents_off(&x, 440.0, 48_000.0) - want).abs() < 0.02);
    }

    /// Every configuration of the kernels in this part of the crate.
    fn everything() -> (crate::SamplePool, Vec<(&'static str, crate::Config)>) {
        use crate::{Config, Sample, Zone};
        let mut pool = crate::SamplePool::default();
        let mut stereo = Sample::stereo(
            "st",
            44_100.0,
            sine(200.0, 0.5, 44_100.0, 9000),
            sine(300.0, 0.5, 44_100.0, 9000),
        );
        stereo.loop_points = Some((2000, 8000));
        pool.insert("st", std::sync::Arc::new(stereo));
        pool.insert(
            "tiny",
            std::sync::Arc::new(Sample::mono("tiny", 48_000.0, vec![0.5, -0.5, 0.1])),
        );
        pool.insert(
            "void",
            std::sync::Arc::new(Sample::mono("void", 48_000.0, vec![])),
        );
        let mode = |mode| Config {
            mode,
            ..Default::default()
        };
        let of = |name: &str, mode| Config {
            sample: Some(name.into()),
            mode,
            ..Default::default()
        };
        let mut all: Vec<(&str, Config)> = vec![];
        for d in super::DEFS
            .iter()
            .chain(crate::physical::DEFS)
            .chain(crate::sampler::DEFS)
        {
            all.extend((0..13).map(|m| (d.kind, mode(m))));
        }
        for d in crate::sampler::DEFS {
            for name in ["st", "tiny", "void", "missing"] {
                all.extend((0..4).map(|m| (d.kind, of(name, m))));
            }
        }
        for name in super::wavetable::bank_names() {
            all.push((
                "wavetable",
                Config {
                    text: Some(name.into()),
                    ..Default::default()
                },
            ));
        }
        let wild = vec![
            [f32::NAN, 1.0],
            [3.0, f32::INFINITY],
            [-1.0, -1.0],
            [3.0, 2.0],
        ];
        for kind in ["wavetable", "env.points", "steps"] {
            all.push((
                kind,
                Config {
                    points: wild.clone(),
                    mode: 2,
                    ..Default::default()
                },
            ));
        }
        let zone = |looped, reverse, start, end| Zone {
            sample: "st".into(),
            looped,
            reverse,
            start,
            end,
            choke: 1,
            round_robin: 1,
            ..Default::default()
        };
        let zones = vec![
            zone(true, true, 0.0, 1.0),
            zone(true, false, 0.9, 0.1),
            zone(false, true, 0.2, 0.3),
            zone(false, false, 0.5, 0.5),
            zone(true, false, f32::NAN, 9.0),
        ];
        all.push((
            "sampler",
            Config {
                zones,
                ..Default::default()
            },
        ));
        (pool, all)
    }

    #[test]
    fn every_configuration_survives_torture() {
        let (pool, all) = everything();
        for (kind, cfg) in &all {
            torture(kind, cfg, &pool);
        }
    }

    /// A reset kernel is a new kernel, bit for bit, whatever happened before.
    #[test]
    fn reset_restores_everything() {
        let (pool, all) = everything();
        for (kind, cfg) in &all {
            let def = crate::find(kind).unwrap();
            let n = 6000;
            let hits: Vec<f32> = (0..n).map(|i| (i % 1500 == 7) as u8 as f32).collect();
            let moves = |s: f32| -> Vec<Vec<f32>> {
                def.inputs
                    .iter()
                    .map(|p| match p.name {
                        "trig" => hits.clone(),
                        _ => (0..n)
                            .map(|i| {
                                p.default
                                    + (p.max - p.default)
                                        * s
                                        * (0.5 - 0.5 * (i as f32 * 0.003).cos())
                            })
                            .collect(),
                    })
                    .collect()
            };
            let play = |k: &mut dyn crate::Kernel, s: f32| {
                let v = moves(s);
                let ins: Vec<(&str, &[f32])> = def
                    .inputs
                    .iter()
                    .zip(&v)
                    .map(|(p, x)| (p.name, x.as_slice()))
                    .collect();
                run(kind, k, &ins, n)
            };
            let mut k = make(kind, cfg, 48_000.0, &pool);
            let first = play(k.as_mut(), 0.3);
            play(k.as_mut(), 0.9);
            k.reset();
            assert!(
                first == play(k.as_mut(), 0.3),
                "{kind} {cfg:?} remembers something"
            );
        }
    }

    /// Places where a signal bends far more sharply than anywhere within 50 ms.
    fn clicks(x: &[f32]) -> Vec<usize> {
        let bend: Vec<f32> = x
            .windows(3)
            .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
            .collect();
        let w: Vec<f32> = bend
            .chunks(480)
            .map(|c| c.iter().fold(0.0f32, |a, b| a.max(*b)))
            .collect();
        (12..w.len() - 5)
            .filter(|i| {
                let mut near = w[i - 5..=i + 5].to_vec();
                near.sort_by(f32::total_cmp);
                w[*i] > 4.0 * near[5] + 0.004
            })
            .map(|i| i * 480)
            .collect()
    }

    #[test]
    fn clicks_are_found() {
        let mut x = sine(220.0, 0.4, 48_000.0, 48_000);
        assert!(clicks(&x).is_empty());
        x[20_000..].iter_mut().for_each(|v| *v += 0.02);
        assert_eq!(clicks(&x), [41 * 480]);
    }

    /// Glide every port of every sounding kernel through its range and look
    /// for moments far rougher than their surroundings.
    #[test]
    fn ports_move_without_clicks() {
        let mut pool = crate::SamplePool::default();
        let tone = crate::Sample::mono("s", 48_000.0, sine(220.0, 0.4, 48_000.0, 96_000));
        pool.insert("s", std::sync::Arc::new(tone));
        let cfg = crate::Config {
            sample: Some("s".into()),
            ..Default::default()
        };
        let n = 48_000;
        let mut bad = vec![];
        for d in super::DEFS
            .iter()
            .chain(crate::physical::DEFS)
            .chain(crate::sampler::DEFS)
        {
            if ["modulation"].contains(&d.group)
                || ["pulse.train", "click", "slicer", "membrane"].contains(&d.kind)
            {
                continue;
            }
            for p in d.inputs {
                // Switches, and things that are read only at a trigger.
                if [
                    "trig", "gate", "in", "sync", "scrub", "freeze", "velocity", "pedal",
                    "in left", "in right",
                ]
                .contains(&p.name)
                {
                    continue;
                }
                let up: Vec<f32> = (0..n)
                    .map(|i| p.min + (p.max - p.min) * i as f32 / n as f32)
                    .collect();
                let mut hit = vec![0.0; n];
                hit[0] = 1.0;
                let mut ins: Vec<(&str, &[f32])> = vec![(p.name, &up)];
                if d.inputs.iter().any(|p| p.name == "trig") {
                    ins.push(("trig", &hit));
                }
                let x = run(
                    d.kind,
                    make(d.kind, &cfg, 48_000.0, &pool).as_mut(),
                    &ins,
                    n,
                )
                .remove(0);
                bad.extend(
                    clicks(&x)
                        .iter()
                        .map(|i| format!("{}.{} at {:.2}", d.kind, p.name, up[(*i).min(n - 1)])),
                );
            }
        }
        println!("{bad:#?}");
        assert!(bad.is_empty());
    }

    #[test]
    fn in_tune_at_any_sample_rate() {
        for kind in [
            "osc",
            "supersaw",
            "wavetable",
            "op",
            "fm4",
            "additive",
            "string",
            "bow",
            "reed",
            "flute",
            "modal",
            "piano",
            "epiano",
        ] {
            let mut worst = 0.0f32;
            for sr in [44_100.0f32, 96_000.0] {
                for note in [40, 57, 74, 88] {
                    let hz = crate::math::note_to_hz(note as f32);
                    let mut k = make(kind, &Default::default(), sr, &Default::default());
                    let n = (1.2 * sr) as usize;
                    let mut hit = vec![0.0; n];
                    hit[0] = 1.0;
                    let mut ins: Vec<(&str, &[f32])> = vec![("hz", std::slice::from_ref(&hz))];
                    let def = crate::find(kind).unwrap();
                    let has = |name: &str| def.inputs.iter().any(|p| p.name == name);
                    if has("trig") {
                        ins.push(("trig", &hit));
                    }
                    if has("detune") && kind != "piano" {
                        ins.push(("detune", &[0.0]));
                    }
                    let x = run(kind, k.as_mut(), &ins, n).remove(0);
                    // Struck sounds early, before they fade; driven ones settled.
                    let from = if has("trig") { 0.05 } else { 0.8 };
                    let from = (from * sr) as usize;
                    let c = cents_off(&x[from..from + (0.35 * sr) as usize], hz, sr);
                    worst = worst.max(c.abs());
                }
            }
            println!("{kind}: worst {worst:.2} cents");
            assert!(worst < 3.0, "{kind}: {worst}");
        }
    }

    #[test]
    fn levels_match() {
        for (kind, lo, hi) in [
            ("osc", -12.8, -11.2),
            ("supersaw", -13.5, -10.5),
            ("wavetable", -13.0, -11.0),
            ("fm4", -13.5, -10.5),
            ("additive", -13.0, -11.0),
            ("chaos", -13.5, -10.5),
        ] {
            let mut k = make(kind, &Default::default(), 48_000.0, &Default::default());
            let o = run(kind, k.as_mut(), &[], 192_000);
            let l = db(rms(&o[0][48_000..]));
            println!("{kind}: {l:.1} dB, dc {:.4}", mean(&o[0][48_000..]));
            assert!((lo..hi).contains(&l), "{kind} at {l} dB");
            assert!(mean(&o[0][48_000..]).abs() < 0.01, "{kind} has dc");
        }
    }
}
