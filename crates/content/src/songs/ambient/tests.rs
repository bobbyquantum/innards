//! What the self-playing instruments write, read back as notes.

use std::sync::Arc;

use innards_engine::Patch;
use innards_song::*;

use super::{build, clock, parts::P};

struct Strike {
    beat: f64,
    key: u8,
    force: f32,
}

/// The clock without its strings: note numbers left, force right.
fn composer_alone() -> Arc<Patch> {
    let mut b = P::new("composer alone");
    let [strike, note, force] = clock::composer(&mut b);
    let note = b.mul(strike, note);
    let note = b.scale(note, 1.0 / 256.0);
    let force = b.mul(strike, force);
    let force = b.scale(force, 0.5);
    let (l, r) = (b.voice_sum(note), b.voice_sum(force));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

/// Everything a clock writes in the song.
fn written(track: &str, almanac: Option<f32>) -> Vec<Strike> {
    let mut p = build();
    p.tracks.retain(|t| t.name == track);
    let t = p.tracks[0].id;
    p.master = Default::default();
    let alone = composer_alone();
    let t = p.track_mut(t).expect("just found");
    t.strip = Strip::default();
    t.sends.clear();
    t.output = None;
    t.automation.retain(|l| l.target != Target::Gain);
    let d = t.instrument.as_mut().expect("a clock");
    d.patch = alone;
    if let Some(a) = almanac {
        d.params.insert("almanac".into(), a);
    }
    let map = p.tempo_map();
    let o = RenderOptions { sample_rate: 24_000.0, stems: true, tail: 0.0, helpers: 0, ..Default::default() };
    let r = render(&p, &o, |_| true);
    let (_, l, right) = &r.stems[0];
    let strike = |i: usize| Strike {
        beat: map.tick(i as f64 / 24_000.0) as f64 / PPQ as f64,
        key: (l[i] * 256.0).round() as u8,
        force: right[i] * 2.0,
    };
    (0..l.len()).filter(|i| l[*i] > 0.05).map(strike).collect()
}

#[test]
#[ignore]
fn print() {
    let want: Vec<f32> = std::env::var("ALMANAC").unwrap_or_default().split_whitespace().map(|x| x.parse().unwrap()).collect();
    for a in want {
        for name in ["Short Hand", "Long Hand"] {
            let s = written(name, Some(a));
            println!("== {name}, almanac {a}: {} strikes", s.len());
            let mut bar = -1;
            for x in &s {
                let b = (x.beat / 4.0) as i32;
                if b != bar {
                    print!("\n{:>3} ", b);
                    bar = b;
                }
                print!("{:.1}:{} ", x.beat - b as f64 * 4.0, note_name(x.key));
            }
            println!();
        }
    }
}

#[test]
#[ignore]
fn search() {
    let mut best = Vec::new();
    for a in 0..40 {
        let s = written("Short Hand", Some(a as f32));
        let part = |from: f64, to: f64| -> Vec<i32> { s.iter().filter(|x| (from * 4.0..to * 4.0).contains(&x.beat)).map(|x| x.key as i32).collect() };
        let early = part(2.0, 18.0);
        let pc = |k: &[i32], want: [i32; 3]| k.windows(3).filter(|w| w.iter().zip(want).all(|(a, b)| a.rem_euclid(12) == b)).count();
        let calls = pc(&early, [9, 2, 4]) + 2 * pc(&part(39.0, 47.0), [1, 6, 8]) + pc(&part(47.0, 57.0), [9, 2, 4]);
        let all: Vec<i32> = s.iter().map(|x| x.key as i32).collect();
        let share = |f: &dyn Fn(i32) -> bool| all.windows(2).filter(|w| f((w[1] - w[0]).abs())).count() as f32 / all.len() as f32;
        let (step, same, leap) = (share(&|d| d == 1 || d == 2), share(&|d| d == 0), share(&|d| d > 9));
        best.push((calls as f32 + step * 6.0 - same * 8.0 - leap * 6.0, a, calls, step, same, leap));
    }
    best.sort_by(|a, b| b.0.total_cmp(&a.0));
    for b in &best[..8] {
        println!("{b:?}");
    }
}

#[test]
#[ignore]
fn cost() {
    for (kind, cfg) in [("string", super::parts::mode(3)), ("string", super::parts::mode(0)), ("modal", Default::default()), ("quantize", super::parts::text("0 2 7")), ("noise", Default::default()), ("chaos", super::parts::mode(0)), ("lfo", Default::default()), ("svf", Default::default()), ("adsr", Default::default()), ("s&h", Default::default())] {
        let mut b = P::new(kind);
        let (n, t) = (b.voice_note(), b.voice_trigger());
        let ins: &[(&str, _)] = match kind {
            "string" | "modal" => &[("hz", n), ("trig", t)],
            "quantize" => &[("note", n)],
            _ => &[],
        };
        let mut xs = Vec::new();
        for i in 0..5 {
            xs.push(b.kernel(&format!("k{i}"), kind, cfg.clone(), ins).first());
        }
        let x = b.sum(&xs);
        let x = b.voice_sum(x);
        b.output("left", x);
        b.output("right", x);
        b.voice_mode(innards_engine::VoiceMode::poly(2));
        let p = b.build();
        println!("{kind} x10: {:.2}%", innards_devices::check::measure(kind, &p, &Default::default(), &Default::default()).cpu);
    }
    for (n, p) in [("clock", clock::build()), ("harp", super::harp::build())] {
        println!("{:?}", innards_devices::check::structure(&p, &[]));
        println!("{:?}", innards_devices::check::measure(n, &p, &Default::default(), &Default::default()));
    }
}
