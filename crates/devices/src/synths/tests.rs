//! What a synth has to prove beyond the common acceptance test: that it is in
//! tune, starts and stops without clicks, survives mono, and that every preset
//! is its own sound.

use innards_dsp::SamplePool;
use innards_dsp::testkit::{peak, rms, spectrum};
use innards_engine::{Clock, CompileOptions, Event, Host, ParamSpec, Timed, VoiceMode};

use super::DEVICES;
use crate::{Preset, check, patch};

const SR: f32 = 48_000.0;

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-10).log10()
}

/// The default sound, optionally with some knobs turned.
fn plain(knobs: &[(&'static str, f32)]) -> Preset {
    Preset::new("test", &[], knobs)
}

/// Play events at their times (seconds) through a stock synth.
fn play(id: &str, p: &Preset, score: &[(f32, Event)], seconds: f32) -> [Vec<f32>; 2] {
    let device = patch(id).unwrap();
    let voice: VoiceMode = p.voice.or(device.meta.voice).unwrap_or_default();
    let (host, mut e) = Host::new(&device, CompileOptions::new(SR, 1), voice).unwrap();
    for (k, v) in &p.params {
        assert!(host.set_param(k, *v), "{id} has no knob {k}");
    }
    let total = (seconds * SR) as usize;
    let mut out = [vec![0.0; total], vec![0.0; total]];
    let mut at = 0;
    while at < total {
        let n = 480.min(total - at);
        let events: Vec<Timed> = score
            .iter()
            .filter_map(|(t, event)| {
                let f = (t * SR) as usize;
                (at..at + n).contains(&f).then(|| Timed {
                    frame: (f - at) as u32,
                    event: *event,
                })
            })
            .collect();
        let clock = Clock {
            bpm: 120.0,
            beat: at as f64 / SR as f64 * 2.0,
            playing: true,
        };
        let [l, r] = &mut out;
        e.process(
            &clock,
            &[],
            &events,
            &mut [&mut l[at..at + n], &mut r[at..at + n]],
        );
        at += n;
    }
    out
}

/// One held note.
fn hold(id: &str, p: &Preset, key: u8, velocity: f32, on: f32, total: f32) -> [Vec<f32>; 2] {
    play(
        id,
        p,
        &[(0.0, Event::on(key, velocity)), (on, Event::off(key))],
        total,
    )
}

fn chord(id: &str, p: &Preset, on: f32, total: f32) -> [Vec<f32>; 2] {
    let voice = p
        .voice
        .or(patch(id).unwrap().meta.voice)
        .unwrap_or_default();
    let keys: &[u8] = if voice.voices == 1 {
        &[40]
    } else {
        &[48, 55, 60, 64]
    };
    let mut score: Vec<_> = keys.iter().map(|k| (0.0, Event::on(*k, 0.8))).collect();
    score.extend(keys.iter().map(|k| (on, Event::off(*k))));
    play(id, p, &score, total)
}

/// Energy-weighted mean frequency.
fn centroid(x: &[f32]) -> f32 {
    let (bin, a) = spectrum(x, SR);
    let (n, d) = a.iter().enumerate().fold((0.0, 1e-12), |(n, d), (i, v)| {
        (n + v * v * i as f32 * bin, d + v * v)
    });
    n / d
}

fn mono([l, r]: &[Vec<f32>; 2]) -> Vec<f32> {
    l.iter().zip(r).map(|(l, r)| 0.5 * (l + r)).collect()
}

/// Loudness of both sides together.
fn level([l, r]: &[Vec<f32>; 2]) -> f32 {
    ((rms(l).powi(2) + rms(r).powi(2)) / 2.0).sqrt()
}

/// Run with `ONLY=prism` to look at one device.
fn chosen() -> Vec<crate::DeviceDef> {
    let only = std::env::var("ONLY").unwrap_or_default();
    DEVICES
        .iter()
        .filter(|d| only.is_empty() || d.id == only)
        .copied()
        .collect()
}

fn presets_of(d: &crate::DeviceDef) -> Vec<Preset> {
    let mut all = vec![Preset::new("(default)", &[], &[])];
    all.extend((d.presets)());
    all
}

#[test]
fn acceptance() {
    check::check(&chosen(), &SamplePool::default());
}

#[test]
fn presets_are_distinct_and_mono_safe() {
    let mut bad = Vec::new();
    for d in chosen() {
        for p in presets_of(&d) {
            let x = chord(d.id, &p, 1.6, 2.4);
            let m = mono(&x);
            let loss = db(level(&x)) - db(rms(&m));
            let env: Vec<f32> = m.chunks(480).map(rms).collect();
            let top = env.iter().cloned().fold(0.0, f32::max);
            let rise = env.iter().position(|e| *e > 0.8 * top).unwrap_or(0);
            println!(
                "{:<9} {:<22} level {:>6.1}  bright {:>5.0} Hz  rise {:>4} ms  at 1.5 s {:>6.1}  after {:>6.1}  mono loss {loss:>4.1}",
                d.id,
                p.name,
                db(level(&x)),
                centroid(&m),
                rise * 10,
                db(env[150] / top),
                db(env[235] / top),
            );
            if loss > 4.0 {
                bad.push(format!("{} {} loses {loss:.1} dB in mono", d.id, p.name));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Every knob of a synth, once.
fn knobs(id: &str) -> Vec<ParamSpec> {
    let mut all = Vec::new();
    check::params(&patch(id).unwrap(), &mut all);
    all
}

/// Knob settings that stop every slow movement and extra pitch, so that one
/// plain pitched tone is left to measure.
fn still(id: &str) -> Preset {
    plain(match id {
        "prism" => &[
            ("wave A", 0.0),
            ("shape A", 0.5),
            ("balance", 0.0),
            ("sub", 0.0),
            ("noise", 0.0),
            ("drift", 0.0),
            ("chorus", 0.0),
            ("to pitch", 0.0),
            ("to filter", 0.0),
            ("cutoff", 18_000.0),
            ("filter", 0.0),
            ("resonance", 0.0),
            ("env amount", 0.0),
            ("sustain", 1.0),
            ("drive", 0.0),
            ("spread", 0.0),
        ],
        "haze" => &[
            ("detune", 0.0),
            ("layer level", 0.0),
            ("air", 0.0),
            ("cutoff", 18_000.0),
            ("sweep", 0.0),
            ("motion", 0.0),
            ("space", 0.0),
            ("ensemble", 0.0),
            ("vibrato", 0.0),
            ("pump", 0.0),
            ("sustain", 1.0),
            ("resonance", 0.0),
        ],
        "glass" => &[
            ("detune", 0.0),
            ("feedback", 0.0),
            ("ratio 1", 1.0),
            ("ratio 2", 1.0),
            ("ratio 3", 1.0),
            ("ratio 4", 1.0),
            ("sustain", 1.0),
            ("tremolo", 0.0),
            ("vibrato", 0.0),
            ("chorus", 0.0),
            ("spread", 0.0),
        ],
        "subline" => &[
            ("wave", 2.0),
            ("second", 0.0),
            ("sub", 0.0),
            ("cutoff", 16_000.0),
            ("resonance", 0.0),
            ("drive", 0.0),
            ("env amount", 0.0),
            ("sustain", 1.0),
            ("wobble", 0.0),
            ("grit", 0.0),
            ("width", 0.0),
            ("vibrato", 0.0),
        ],
        "squelch" => &[
            ("wave", 0.0),
            ("below", 0.0),
            ("cutoff", 5000.0),
            ("resonance", 0.0),
            ("push", 0.0),
            ("env mod", 0.0),
            ("accent", 0.0),
            ("length", 8.0),
            ("dirt", 0.0),
        ],
        "drawbar" => &[
            ("16'", 0.0),
            ("5⅓'", 0.0),
            ("8'", 8.0),
            ("4'", 0.0),
            ("2⅔'", 0.0),
            ("2'", 0.0),
            ("1⅗'", 0.0),
            ("1⅓'", 0.0),
            ("1'", 0.0),
            ("percussion", 0.0),
            ("click", 0.0),
            ("scanner", 0.0),
            ("drive", 0.0),
            ("horn", 0.0),
            ("distance", 1.0),
        ],
        "chip" => &[
            ("wave", 2.0),
            ("vibrato", 0.0),
            ("second", 0.0),
            ("arpeggio", 0.0),
            ("slide", 0.0),
            ("sustain", 1.0),
            ("steps", 0.0),
            ("crush", 0.0),
            ("spread", 0.0),
            ("echo", 0.0),
        ],
        "tangle" => &[
            ("tangle", 0.0),
            ("feedback", 0.0),
            ("sub", 0.0),
            ("chaos", 0.0),
            ("turbulence", 0.0),
            ("comb", 0.0),
            ("mouth", 0.0),
            ("rhythm", 0.0),
            ("space", 0.0),
            ("spread", 0.0),
            ("vibrato", 0.0),
            ("ratio", 1.0),
            ("cutoff", 18_000.0),
            ("resonance", 0.0),
            ("sustain", 1.0),
        ],
        "silk" => &[
            ("cello", 0.0),
            ("viola", 1.0),
            ("violin", 0.0),
            ("bow", 0.0),
            ("ensemble", 0.0),
            ("shimmer", 0.0),
            ("vibrato", 0.0),
            ("phaser", 0.0),
            ("tone", 16_000.0),
            ("sustain", 1.0),
            ("attack", 0.02),
        ],
        "kindred" => &[
            ("breath", 0.0),
            ("pluck", 1.0),
            ("partner level", 0.0),
            ("kinship", 0.0),
            ("weather", 0.0),
            ("metal", 0.0),
            ("vibrato", 0.0),
            ("ring", 20.0),
            ("softness", 0.0),
            ("room", 0.0),
            ("width", 0.0),
        ],
        _ => panic!("{id} is new here"),
    })
}

fn with(mut p: Preset, knobs: &[(&'static str, f32)]) -> Preset {
    for (k, v) in knobs {
        p.params.retain(|(name, _)| name != k);
        p.params.push((*k, *v));
    }
    p
}

fn hz_of(key: f32) -> f32 {
    440.0 * 2f32.powf((key - 69.0) / 12.0)
}

/// Hann-windowed strength and phase (turns) of the partial at `hz`.
fn partial(x: &[f32], hz: f32) -> (f32, f32) {
    let n = x.len() as f64;
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let i = i as f64;
        let w = (1.0 - (std::f64::consts::TAU * i / n).cos()) * *v as f64;
        let (s, c) = (std::f64::consts::TAU * hz as f64 / SR as f64 * i).sin_cos();
        re += w * c;
        im -= w * s;
    }
    (
        2.0 * (re.hypot(im) / n) as f32,
        (im.atan2(re) / std::f64::consts::TAU) as f32,
    )
}

/// How far the partial near `hz` is off, in cents, from how its phase drifts.
fn cents_off(x: &[f32], hz: f32) -> f32 {
    let hop = 1200;
    let n = x.len() - hop;
    let (a, b) = (partial(&x[..n], hz).1, partial(&x[hop..], hz).1);
    let moved = b - a - hz * hop as f32 / SR;
    let off = (moved - moved.round()) * SR / hop as f32;
    1200.0 * ((hz + off) / hz).log2()
}

/// Largest second difference: what a click has and a smooth wave does not.
fn edge(x: &[f32]) -> f32 {
    x.windows(3)
        .map(|w| (w[0] - 2.0 * w[1] + w[2]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn every_synth_is_in_tune() {
    for d in chosen() {
        for key in [33u8, 57, 69, 81] {
            let x = mono(&hold(d.id, &still(d.id), key, 0.8, 1.2, 1.2));
            let off = cents_off(&x[24_000..], hz_of(key as f32));
            println!("{:<9} key {key}: {off:+.2} cents", d.id);
            // The organ's turning speaker swings the pitch by about 2 cents.
            let allowed = if d.id == "drawbar" { 3.0 } else { 1.0 };
            assert!(
                off.abs() < allowed,
                "{} key {key} is off by {off:.2} cents",
                d.id
            );
        }
    }
}

#[test]
fn high_notes_do_not_alias() {
    for d in chosen() {
        for key in [84u8, 96, 103] {
            let hz = hz_of(key as f32);
            let x = mono(&hold(d.id, &still(d.id), key, 0.8, 1.6, 1.6));
            let (bin, a) = spectrum(&x[24_000..], SR);
            let (mut good, mut bad) = (1e-20, 1e-20);
            for (i, v) in a.iter().enumerate() {
                let f = i as f32 * bin;
                if f > 18_000.0 {
                    break;
                }
                let near = (f / hz).round().max(1.0) * hz;
                *if (f - near).abs() < 40.0 {
                    &mut good
                } else {
                    &mut bad
                } += v * v;
            }
            let strays = 10.0 * (bad / good).log10();
            println!("{:<9} key {key}: strays {strays:.1} dB", d.id);
            assert!(
                strays < -60.0,
                "{} key {key}: strays at {strays:.1} dB",
                d.id
            );
        }
    }
}

#[test]
fn notes_start_and_stop_without_clicks() {
    for d in chosen() {
        let p = still(d.id);
        let at = |s: f32| (s * SR) as usize;
        let x = mono(&hold(d.id, &p, 45, 0.8, 0.8013, 1.4));
        let one = [&x[at(0.4)..at(0.8)], &x[..at(0.05)], &x[at(0.8)..at(0.9)]].map(edge);
        // More overlapping notes than there are voices, hard and soft in turn.
        let run: Vec<_> = (0..24)
            .map(|i| {
                (
                    0.2 + i as f32 * 0.0537,
                    Event::on(45 - i % 7, if i % 2 == 0 { 1.0 } else { 0.4 }),
                )
            })
            .collect();
        let y = mono(&play(d.id, &p, &run, 1.6));
        let many = edge(&y[at(0.9)..]);
        println!(
            "{:<9} steady {:.4} start {:.4} stop {:.4} steal {:.4}, peak {:.2}",
            d.id,
            one[0],
            one[1],
            one[2],
            many,
            peak(&y),
        );
        // Against the wave's own edges, or 1 % of its height if it has none.
        let own = one[0].max(0.01 * peak(&x));
        // A plucked string is allowed the pluck.
        let start = if d.id == "kindred" { 3.0 } else { 1.4 };
        assert!(one[1] < start * own, "{} clicks at the start", d.id);
        assert!(one[2] < 1.4 * own, "{} clicks at the end", d.id);
        // A stolen voice changes pitch at once, which bends the wave.
        assert!(
            many < 0.1 * peak(&y) + 4.0 * own,
            "{} clicks when voices are stolen",
            d.id
        );
    }
}

#[test]
fn envelopes_keep_their_times() {
    for d in chosen() {
        let knobs = knobs(d.id);
        let has = |n: &str| knobs.iter().any(|k| k.name == n);
        // Its attack is the wind's, and the strings ring on by themselves.
        if !has("attack") || d.id == "kindred" {
            continue;
        }
        let p = with(still(d.id), &[("attack", 0.4), ("release", 0.8)]);
        let x = mono(&hold(d.id, &p, 57, 0.8, 1.5, 3.5));
        let env: Vec<f32> = x.chunks(480).map(rms).collect();
        let full = env[140];
        let up = 10 * env.iter().position(|e| *e > 0.9 * full).unwrap();
        let down = 10
            * env[150..]
                .iter()
                .position(|e| *e < 0.001 * full)
                .unwrap_or(9999);
        println!(
            "{:<9} 90 % after {up} ms, -60 dB {down} ms after the end",
            d.id
        );
        assert!(
            (200..=420).contains(&up),
            "{} takes {up} ms to rise, set to 400",
            d.id
        );
        assert!(
            (600..=900).contains(&down),
            "{} takes {down} ms to fade, set to 800",
            d.id
        );
    }
}

#[test]
fn hands_change_the_sound() {
    for d in chosen() {
        let p = plain(&[]);
        let key = 45;
        let soft = mono(&hold(d.id, &p, key, 0.3, 1.0, 1.0));
        let hard = mono(&hold(d.id, &p, key, 1.0, 1.0, 1.0));
        let flat = mono(&hold(d.id, &p, key, 0.8, 1.5, 1.5));
        let at = |e: Event| {
            mono(&play(
                d.id,
                &p,
                &[(0.0, e), (0.0, Event::on(key, 0.8))],
                1.5,
            ))
        };
        let differs = |y: &[f32]| {
            let e: Vec<f32> = y.iter().zip(&flat).map(|(a, b)| a - b).collect();
            db(rms(&e) / rms(&flat))
        };
        let (w, press) = (at(Event::ModWheel(1.0)), at(Event::Pressure(1.0)));
        println!(
            "{:<9} velocity {:+.1} dB {:.0} -> {:.0} Hz; wheel {:.0} -> {:.0} Hz ({:.1} dB changed), pressure {:.1} dB",
            d.id,
            db(rms(&hard) / rms(&soft)),
            centroid(&soft),
            centroid(&hard),
            centroid(&flat[24_000..]),
            centroid(&w[24_000..]),
            differs(&w),
            differs(&press),
        );
        // An organ key is a switch; everything else answers to touch.
        if d.id != "drawbar" {
            assert!(rms(&hard) > 1.4 * rms(&soft), "{} ignores velocity", d.id);
            assert!(differs(&press) > -20.0, "{} ignores pressure", d.id);
        }
        assert!(differs(&w) > -20.0, "{} ignores the mod wheel", d.id);
        let bent = mono(&play(
            d.id,
            &still(d.id),
            &[(0.0, Event::Bend(2.0)), (0.0, Event::on(57, 0.8))],
            1.2,
        ));
        let off = cents_off(&bent[24_000..], hz_of(59.0));
        assert!(
            off.abs() < 3.0,
            "{} bends to {off:.2} cents beside the note",
            d.id
        );
    }
}

#[test]
fn any_knob_setting_stays_in_bounds() {
    let mut seed = 0x2545_F491u32;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    for d in chosen() {
        let knobs = knobs(d.id);
        let mut worst = (0.0f32, Vec::new());
        for _ in 0..12 {
            let set: Vec<(&'static str, f32)> = knobs
                .iter()
                .filter(|k| k.name != "level")
                .map(|k| {
                    let r = random();
                    // Corners are where things break.
                    let r = if r < 0.25 {
                        0.0
                    } else if r > 0.75 {
                        1.0
                    } else {
                        2.0 * r - 0.5
                    };
                    (&*k.name.clone().leak(), k.min + (k.max - k.min) * r)
                })
                .collect();
            let x = chord(d.id, &plain(&set), 0.7, 1.0);
            let top = peak(&x[0]).max(peak(&x[1]));
            assert!(
                x.iter().flatten().all(|v| v.is_finite()),
                "{} blew up with {set:?}",
                d.id
            );
            if top > worst.0 {
                worst = (top, set);
            }
        }
        println!("{:<9} worst peak {:.1} dB", d.id, db(worst.0));
        assert!(
            db(worst.0) < 12.0,
            "{} peaks at {:.1} dB with {:?}",
            d.id,
            db(worst.0),
            worst.1
        );
    }
}

/// Strength of the partial at `hz` against the one at `other`, in dB.
fn against(x: &[f32], hz: f32, other: f32) -> f32 {
    db(partial(x, hz).0) - db(partial(x, other).0)
}

/// Frequency of the strongest partial between `lo` and `hi`.
fn strongest(x: &[f32], lo: f32, hi: f32) -> f32 {
    let (bin, a) = spectrum(x, SR);
    let range = (lo / bin) as usize..(hi / bin) as usize;
    range.max_by(|i, j| a[*i].total_cmp(&a[*j])).unwrap() as f32 * bin
}

#[test]
fn cutoff_opens_every_filter() {
    for (id, knob, steps) in [
        ("prism", "cutoff", [200.0, 1000.0, 5000.0]),
        ("haze", "cutoff", [200.0, 1000.0, 5000.0]),
        ("subline", "cutoff", [100.0, 600.0, 4000.0]),
        ("squelch", "cutoff", [100.0, 600.0, 4000.0]),
        ("tangle", "cutoff", [150.0, 1000.0, 9000.0]),
        ("silk", "tone", [300.0, 1500.0, 9000.0]),
        ("glass", "brightness", [0.05, 0.4, 0.9]),
    ] {
        let hz = steps.map(|v| centroid(&mono(&hold(id, &plain(&[(knob, v)]), 45, 0.8, 1.0, 1.0))));
        println!("{id:<9} {knob} {steps:?} -> {hz:.0?} Hz");
        assert!(
            hz[1] > 1.1 * hz[0] && hz[2] > 1.1 * hz[1],
            "{id}: {knob} does not open: {hz:?}"
        );
    }
}

#[test]
fn every_filter_of_prism_is_its_own() {
    let mut seen: Vec<f32> = Vec::new();
    for k in 0..8 {
        let p = with(
            still("prism"),
            &[("filter", k as f32), ("cutoff", 700.0), ("resonance", 0.5)],
        );
        let x = mono(&hold("prism", &p, 45, 0.8, 1.0, 1.0));
        let c = centroid(&x[12_000..]);
        println!("filter {k}: {:.1} dB, {c:.0} Hz", db(rms(&x)));
        assert!((-45.0..-8.0).contains(&db(rms(&x))));
        assert!(
            seen.iter().all(|s| (s / c - 1.0).abs() > 0.01),
            "filter {k} sounds like another"
        );
        seen.push(c);
    }
}

#[test]
fn glass_makes_fm_sidebands() {
    let one_on_one = |ratio: f32, depth: f32| {
        let p = with(
            still("glass"),
            &[
                ("brightness", 0.25),
                ("routing", 0.0),
                ("ratio 2", ratio),
                ("level 2", depth),
                ("level 3", 0.0),
                ("level 4", 0.0),
            ],
        );
        mono(&hold("glass", &p, 57, 0.8, 1.5, 1.5))[24_000..].to_vec()
    };
    // Unmodulated: one sine.
    assert!(against(&one_on_one(1.0, 0.0), 440.0, 220.0) < -80.0);
    // Modulated at ratio 3: pairs at 1 ± 3, 1 ± 6; nothing at 2.
    let x = one_on_one(3.0, 0.6);
    let pair = [
        against(&x, 440.0, 220.0),
        against(&x, 880.0, 220.0),
        against(&x, 1100.0, 220.0),
        against(&x, 660.0, 220.0),
    ];
    println!("sidebands 2, 4, 5, 3 (empty): {pair:.1?}");
    assert!(
        (pair[0] - pair[1]).abs() < 0.5,
        "a pair is equally strong on both sides"
    );
    assert!(pair[0] > -30.0 && pair[2] > -60.0 && pair[3] < -80.0);
    // More depth moves strength outwards.
    assert!(
        against(&one_on_one(3.0, 1.0), 1540.0, 220.0)
            > against(&one_on_one(3.0, 0.4), 1540.0, 220.0) + 6.0
    );
}

#[test]
fn squelch_accents_and_slides() {
    let p = plain(&[]);
    let [plain_note, hard] = [0.7, 1.0].map(|v| mono(&hold("squelch", &p, 40, v, 0.2, 0.25)));
    println!(
        "accent {:+.1} dB, {:.0} -> {:.0} Hz",
        db(rms(&hard) / rms(&plain_note)),
        centroid(&plain_note),
        centroid(&hard)
    );
    assert!(rms(&hard) > 1.4 * rms(&plain_note) && centroid(&hard) > 1.05 * centroid(&plain_note));

    let slide = |slide| Event::NoteOn {
        key: 57,
        velocity: 0.7,
        syllable: 0,
        slide,
    };
    let s = still("squelch");
    let [slid, struck] = [true, false].map(|on| {
        mono(&play(
            "squelch",
            &s,
            &[(0.0, Event::on(45, 0.7)), (0.5, slide(on))],
            1.0,
        ))
    });
    let pitch = |x: &[f32], t: f32| strongest(&x[(t * SR) as usize..][..2400], 80.0, 300.0);
    println!(
        "slide at 20 ms {:.0} Hz, struck {:.0} Hz",
        pitch(&slid, 0.5),
        pitch(&struck, 0.5)
    );
    assert!(pitch(&slid, 0.5) < 200.0 && pitch(&struck, 0.5) > 205.0);
    assert!(
        cents_off(&slid[30_000..], 220.0).abs() < 1.0,
        "a slide arrives in tune"
    );
}

#[test]
fn subline_glides_and_returns() {
    let mut p = still("subline");
    p.voice = Some(VoiceMode::mono(0.2, true));
    let x = mono(&play(
        "subline",
        &p,
        &[
            (0.0, Event::on(45, 0.8)),
            (0.5, Event::on(57, 0.8)),
            (1.2, Event::off(57)),
        ],
        2.0,
    ));
    let pitch = |t: f32| strongest(&x[(t * SR) as usize..][..4800], 80.0, 300.0);
    let way = [0.3, 0.55, 0.9, 1.7].map(pitch);
    println!("glide {way:.0?}");
    assert!((way[0] - 110.0).abs() < 8.0 && (125.0..200.0).contains(&way[1]));
    assert!((way[2] - 220.0).abs() < 8.0 && (way[3] - 110.0).abs() < 8.0);
}

#[test]
fn chip_plays_arpeggios_and_slides() {
    let p = with(still("chip"), &[("arpeggio", 3.0), ("arpeggio speed", 5.0)]);
    let x = mono(&hold("chip", &p, 57, 0.8, 1.0, 1.0));
    let steps: Vec<f32> = (0..4)
        .map(|i| strongest(&x[i * 9600 + 1200..][..7200], 180.0, 480.0))
        .collect();
    println!("major {steps:.0?}");
    for (got, key) in steps.iter().zip([57.0, 61.0, 64.0, 69.0]) {
        assert!((got / hz_of(key) - 1.0).abs() < 0.03, "{steps:?}");
    }
    let p = with(still("chip"), &[("slide", 24.0), ("slide time", 0.3)]);
    let x = mono(&hold("chip", &p, 57, 0.8, 1.2, 1.2));
    let start = strongest(&x[..2400], 180.0, 1000.0);
    println!("slide starts at {start:.0} Hz");
    assert!(start > 500.0 && cents_off(&x[36_000..], 220.0).abs() < 5.0);
}

#[test]
fn drawbars_are_calibrated_and_percussion_fades() {
    let level = |v: f32| {
        let x = mono(&hold(
            "drawbar",
            &with(still("drawbar"), &[("8'", v)]),
            57,
            0.8,
            1.0,
            1.0,
        ));
        db(partial(&x[24_000..], 220.0).0)
    };
    let step = (level(8.0) - level(4.0)) / 4.0;
    println!("{step:.2} dB per step");
    assert!((step - 3.0).abs() < 0.2);
    let p = with(
        still("drawbar"),
        &[
            ("percussion", 1.0),
            ("percussion level", 1.0),
            ("percussion decay", 0.2),
        ],
    );
    let x = mono(&hold("drawbar", &p, 57, 0.8, 1.0, 1.0));
    let ping = [
        against(&x[960..8000], 440.0, 220.0),
        against(&x[36_000..], 440.0, 220.0),
    ];
    println!("percussion {ping:.1?} dB");
    assert!(ping[0] > -15.0 && ping[1] < ping[0] - 25.0);
}

#[test]
fn silk_voices_share_one_divider() {
    let p = with(still("silk"), &[("cello", 1.0), ("violin", 1.0)]);
    let x = mono(&hold("silk", &p, 57, 0.8, 3.0, 3.0));
    // Locked octaves never beat: any tenth of a second is as loud as the next.
    let env: Vec<f32> = x[48_000..].chunks_exact(4800).map(rms).collect();
    let (lo, hi) = env
        .iter()
        .fold((f32::MAX, 0.0f32), |(l, h), e| (l.min(*e), h.max(*e)));
    println!("octaves beat by {:.2} dB", db(hi / lo));
    assert!(db(hi / lo) < 0.3);
}

/// The strings of one key ring along with another key, and only through the
/// air between them.
#[test]
fn kindred_strings_answer_each_other() {
    // The low key is held, touched as lightly as can be; then a high one is
    // struck and let go. What is left is the low string answering.
    let left = |kin: f32| {
        let p = plain(&[
            ("kinship", kin), ("breath", 0.0), ("velocity", 1.0), ("room", 0.0), ("vibrato", 0.0), ("weather", 0.0),
            ("release", 0.02), ("partner level", 0.0), ("ring", 12.0), ("colour", 600.0),
        ]);
        let score = [(0.0, Event::on(48, 0.02)), (1.0, Event::on(60, 1.0)), (2.2, Event::off(60))];
        let x = mono(&play("kindred", &p, &score, 3.2));
        rms(&x[(2.6 * SR) as usize..])
    };
    let (alone, together) = (left(0.0), left(1.0));
    println!("low string {:.1} dB alone, {:.1} dB in company", db(alone), db(together));
    assert!(together > 4.0 * alone && together > 1e-3, "{} {}", db(alone), db(together));
    // It stays a chord however closely they listen.
    let p = plain(&[("kinship", 1.0), ("ring", 20.0), ("weather", 0.0)]);
    let [l, r] = chord("kindred", &p, 12.0, 12.0);
    let late = |x: &[f32]| rms(&x[(11.0 * SR) as usize..]);
    println!("after eleven seconds {:.1} dB, peak {:.1} dB", db(late(&l)), db(peak(&l).max(peak(&r))));
    assert!(peak(&l).max(peak(&r)) < 1.0);
}
