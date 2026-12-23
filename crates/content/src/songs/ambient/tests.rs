//! What the self-playing instruments write, read back as notes.

use std::sync::Arc;

use innards_devices::check;
use innards_engine::Patch;
use innards_song::*;

use super::{SLACK, UNDERTOW, build, clock, harp, parts::P};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Strike {
    bar: f64,
    key: u8,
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

/// What a clock writes between two bars of the song.
fn written(track: &str, from: f64, to: f64) -> Vec<Strike> {
    const SR: f64 = 24_000.0;
    let mut p = build();
    p.tracks.retain(|t| t.name == track);
    p.master = Default::default();
    let id = p.tracks[0].id;
    let t = p.track_mut(id).expect("just found");
    t.strip = Strip::default();
    t.sends.clear();
    t.automation.retain(|l| l.target != Target::Gain);
    t.instrument.as_mut().expect("a clock").patch = composer_alone();
    let bar = p.bar() as f64;
    let start = (from * bar) as Tick;
    let o = RenderOptions { sample_rate: SR as f32, stems: true, tail: 0.0, helpers: 0, range: Some((start, (to * bar) as Tick)) };
    let map = p.tempo_map();
    let zero = map.seconds(start as f64);
    let r = render(&p, &o, |_| true);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let (_, l, _) = &r.stems[0];
    let heard = l.iter().enumerate().filter(|(_, x)| **x > 0.05);
    heard.map(|(i, x)| Strike { bar: map.tick(zero + i as f64 / SR) / bar, key: (x * 256.0).round() as u8 }).collect()
}

#[test]
fn devices_are_complete() {
    for p in [clock::build(), harp::build()] {
        assert_eq!(check::structure(&p, &[]), Vec::<String>::new(), "{}", p.name);
        let r = check::measure(&p.name, &p, &Default::default(), &Default::default());
        assert!((-26.0..-10.0).contains(&r.rms_db) && r.peak_db < 3.0, "{r:?}");
    }
}

#[test]
fn the_clock_writes_the_same_music_every_time() {
    let a = written("Short hand", 15.0, SLACK);
    assert_eq!(a, written("Short hand", 15.0, SLACK));
    assert!(a.len() > 60, "only {} strikes", a.len());

    // Every note belongs to the water it is played in.
    for s in &a {
        let (key, sand): (u8, &[u8]) = match s.bar {
            b if b < super::DROWNED => (2, &[0, 2, 3, 7, 9]),
            b if b < UNDERTOW => (10, &[0, 2, 4, 6, 7, 11]),
            _ => (9, &[0, 1, 4, 5, 7, 10]),
        };
        assert!(sand.contains(&((s.key + 12 - key) % 12)), "{s:?}");
    }
    // It never says the same thing twice in a row, but does come back.
    let same = a.windows(2).filter(|w| w[0].key == w[1].key).count();
    assert!(same < 4, "{same} repeated notes");
    // The undertow is a storm compared with what came before.
    let density = |from: f64, to: f64| a.iter().filter(|s| (from..to).contains(&s.bar)).count() as f64 / (to - from);
    assert!(density(31.0, 34.0) > 2.5 * density(18.0, 26.0));
}
