//! What goes between the notes: risers, falls, impacts, weather, dust.

use innards_dsp::{Rng, Sample, math};

use super::Recipe;
use super::drum::*;
use super::kits::*;
use super::offline::*;
use super::section::Section;
use super::tones;

/// White noise through a band that moves: `hz(t)`, `q(t)`.
fn swept_noise(seconds: f32, hz: impl Fn(f32) -> f32, q: f32, seed: u64) -> Stereo {
    let n = frames(seconds);
    let cut: Vec<f32> = fill(n, &hz);
    let side = |s: u64| {
        let src = white(n, seed ^ s);
        play("svf", &Default::default(), n, s, &[("in", &src), ("cutoff", &cut), ("resonance", &[q])]).swap_remove(1)
    };
    Stereo { l: side(1), r: side(2) }
}

/// A sound that ends at its loudest: only the last few milliseconds fade.
fn swell(name: &str, mut x: Stereo) -> Sample {
    x.filter(Filter::High, 20.0, 0.7);
    let (n, out) = (x.len(), frames(0.012));
    x.shape(|t| ((at(n - 1) - t) / at(out)).clamp(0.0, 1.0).powi(2));
    sample(name, x)
}

/// Weather and dust: `over` seconds of the end melt into what came before
/// the start.
fn endless(name: &str, mut x: Stereo, over: f32) -> Sample {
    let over = frames(over);
    let n = x.len() - over;
    x.filter(Filter::High, 20.0, 0.7);
    x.each(|c| {
        let before = c[..over].to_vec();
        c.drain(..over);
        for (i, b) in before.iter().enumerate() {
            let t = 0.25 * i as f32 / over as f32;
            let k = n - over + i;
            c[k] = c[k] * math::sin2pi(0.25 + t) + b * math::sin2pi(t);
        }
    });
    let mut s = matched(sample(name, x), -20.0);
    s.loop_points = Some((0, n));
    s
}

/// Saw-like cluster gliding from one note to another.
fn climb(seconds: f32, from: f32, semis: f32, shake: f32, seed: u64) -> Stereo {
    let saws = Section {
        players: 6,
        detune: 22.0,
        vibrato: (0.0, 0.0),
        wander: 6.0,
        scoop: 0.0,
        tone: |p| 1.0 / p.h / (1.0 + (p.hz / (500.0 + 9000.0 * p.level * p.level)).powi(4)).sqrt(),
        air: 0.0,
        air_tone: &[],
        width: 1.0,
        top: 14_000.0,
    };
    let bend = move |t: f32| {
        let x = t / seconds;
        semis * x * x + shake * x * x * math::sin2pi((t * (3.0 + 7.0 * x)).fract())
    };
    saws.play_bent(math::note_to_hz(from), frames(seconds), None, move |t| 0.15 + 0.85 * (t / seconds), bend, seed)
}

fn riser_air(name: &str, seconds: f32) -> Sample {
    let mut x = swept_noise(seconds, |t| 300.0 * (t / seconds * 5.0).exp2(), 0.45, 5);
    x.shape(|t| (t / seconds).powf(1.8) + 0.004);
    x.through("plate", None, &[("decay", 1.2), ("mix", 0.25)]);
    swell(name, x)
}

fn riser_tone(name: &str, seconds: f32) -> Sample {
    let mut x = climb(seconds, 45.0, 24.0, 0.4, 6);
    x.add(&swept_noise(seconds, |t| 800.0 * (t / seconds * 3.5).exp2(), 0.3, 7), 0, 0.5);
    x.shape(|t| (t / seconds).powf(1.4) + 0.004);
    x.through("hall", None, &[("decay", 1.6), ("mix", 0.25)]);
    swell(name, x)
}

fn downer_air(name: &str) -> Sample {
    let mut x = swept_noise(3.0, |t| 9000.0 * (-t * 1.9).exp2(), 0.4, 8);
    x.shape(|t| ring(t, 3.2));
    x.through("hall", None, &[("decay", 2.0), ("mix", 0.3)]);
    one_shot(name, x)
}

fn downer_tone(name: &str) -> Sample {
    let mut x = climb(2.4, 69.0, -36.0, 0.0, 9);
    x.shape(|t| ring(t, 3.0) / (0.15 + 0.85 * t / 2.4).max(0.2));
    x.through("hall", None, &[("decay", 1.8), ("mix", 0.25)]);
    one_shot(name, x)
}

fn boom(seconds: f32, hz: f32) -> Stereo {
    let mut x = kick(&Kick { hz, drop: 14.0, fall: 0.06, snap: 10.0, decay: seconds, punch: 0.2, skin: 0.3, click: 0.3, click_hz: 1800.0, thud: 0.5, drive: 8.0 }, 1.0, 11);
    let mut dust = hiss(x.len(), &[(60.0, 0.0), (300.0, -6.0), (2000.0, -16.0), (8000.0, -30.0)], 12);
    shape(&mut dust, |t| ring(t, seconds * 0.6));
    x.place(&dust, 0, 0.5, 0.0);
    x
}

fn impact_deep(name: &str) -> Sample {
    let mut x = boom(2.0, 36.0);
    x.resize(frames(4.0));
    x.through("hall", None, &[("decay", 3.2), ("mix", 0.35), ("size", 0.9), ("bass", 1.4)]);
    x.each(|c| warm(c, 4.0));
    one_shot(name, x)
}

fn impact_metal(name: &str) -> Sample {
    let mut x = boom(0.9, 46.0).level();
    x.resize(frames(3.6));
    let mut rng = Rng::new(13);
    let plate: Vec<Mode> = (0..160)
        .map(|i| {
            let hz = 90.0 * (1.0 + i as f32 * 0.31).powf(1.18) * (1.0 + 0.03 * rng.bipolar());
            Mode { phase: 0.0, width: 0.3 * rng.bipolar(), ..Mode::new(hz, 0.16 * rng.unit() * (400.0 / (hz + 400.0)).sqrt(), 2.6 / (1.0 + hz / 2500.0)) }
        })
        .collect();
    modes(&plate, &mut x);
    x.each(|c| warm(c, 6.0));
    x.through("convolve", Some("warehouse"), &[("mix", 0.3)]);
    one_shot(name, x)
}

fn impact_wide(name: &str) -> Sample {
    let mut x = (METAL.hit)(Hit::Crash, 1.0, 3).level();
    x.resize(frames(3.4));
    x.add(&boom(1.2, 41.0).level(), 0, 0.9);
    x.add(&(ROOM.hit)(Hit::Snare, 1.0, 4).level(), 0, 0.6);
    x.through("plate", None, &[("decay", 2.4), ("mix", 0.3)]);
    x.each(|c| warm(c, 5.0));
    one_shot(name, x)
}

fn backwards(name: &str, mut x: Stereo, seconds: f32) -> Sample {
    x.resize(frames(seconds));
    x.shape(|t| ((seconds - t) / (0.3 * seconds)).min(1.0));
    x.reverse();
    swell(name, x)
}

fn reverse_pad(name: &str) -> Sample {
    let mut x = Stereo::new(frames(2.5));
    for k in [50.0f32, 57.0, 62.0, 65.0, 69.0] {
        let s = Section { players: 3, ..tones::STRINGS };
        x.add(&s.play(math::note_to_hz(k), frames(0.8), None, |t| rise(t, 0.01) * ring(t, 0.7), k as u64), 0, 0.5);
    }
    x.through("hall", None, &[("decay", 3.5), ("mix", 0.7)]);
    backwards(name, x, 2.5)
}

fn sub_drop(name: &str, seconds: f32) -> Sample {
    let mut x = sweep(frames(seconds), |t| 27.0 + 58.0 * (-t / (0.28 * seconds)).exp());
    shape(&mut x, |t| rise(t, 0.0015) * ring(t, seconds * 1.4) * (1.0 - (t / seconds).powi(6)));
    warm(&mut x, 7.0);
    one_shot(name, Stereo::mono(x))
}

fn whoosh(name: &str, seconds: f32) -> Sample {
    let hump = |t: f32| (t / seconds * std::f32::consts::PI).sin().max(0.0);
    let mut x = swept_noise(seconds, |t| 350.0 + 5200.0 * hump(t).powi(2), 0.35, 14);
    let n = x.len();
    // Flies past from left to right.
    for i in 0..n {
        let (g, p) = (hump(at(i)).powi(3), i as f32 / n as f32);
        x.l[i] *= g * (1.0 - 0.75 * p);
        x.r[i] *= g * (0.25 + 0.75 * p);
    }
    swell(name, x)
}

fn tape_stop(name: &str) -> Sample {
    // A chord on a machine whose plug was pulled.
    let fall = |t: f32| -40.0 * (t / 1.0).powi(2);
    let mut x = Stereo::new(frames(1.05));
    for k in [45.0f32, 57.0, 60.0, 64.0, 67.0] {
        let one = tones::STRINGS.play_bent(math::note_to_hz(k), x.len(), None, |_| 0.8, fall, k as u64);
        x.add(&one, 0, 0.5);
    }
    x.shape(|t| 1.0 - (t / 1.05).powi(4));
    x.each(|c| warm(c, 5.0));
    balanced(name, x, -9.0)
}

fn glitch_fill(name: &str) -> Sample {
    // One bar of sixteenths at 120, ever shorter pieces of the digital kit.
    let mut x = Stereo::new(frames(1.05));
    let (mut t, mut gap, mut i) = (0.0f32, 0.125f32, 0u64);
    let order = [Hit::Snare, Hit::Rim, Hit::Clap, Hit::Tom(1), Hit::Shaker, Hit::Tom(2), Hit::Cowbell];
    while t < 0.95 {
        let mut one = (GLITCH.hit)(order[i as usize % order.len()], 0.6 + 0.4 * t, i).level();
        one.resize(one.len().min(frames(gap * 1.5)));
        let len = one.len();
        one.shape(|u| 1.0 - (u / at(len)).powi(4));
        x.place(&one.l, frames(t), 0.5 + 0.5 * t, if i % 2 == 0 { -0.5 } else { 0.5 });
        t += gap;
        gap = (gap * 0.86).max(0.016);
        i += 1;
    }
    one_shot(name, x)
}

fn laser(name: &str) -> Sample {
    let mut x = sweep(frames(0.5), |t| 90.0 + 6000.0 * (-t / 0.055).exp());
    shape(&mut x, |t| ring(t, 0.5));
    warm(&mut x, 6.0);
    let mut x = Stereo::mono(x);
    x.resize(frames(1.6));
    x.through("echo", None, &[("time l", 0.12), ("time r", 0.18), ("feedback", 0.4), ("mix", 0.3)]);
    balanced(name, x, -9.0)
}

// ---- endless -------------------------------------------------------------------------

/// Sparse impacts, each a tiny resonance: dust, drops, embers.
fn sprinkle(x: &mut Stereo, per_second: f32, hz: (f32, f32), t60: (f32, f32), level: f32, seed: u64) {
    let mut rng = Rng::new(seed);
    let mut t = 0.0;
    let end = at(x.len());
    loop {
        t += -rng.unit().max(1e-6).ln() / per_second;
        if t >= end {
            return;
        }
        let f = hz.0 * (hz.1 / hz.0).powf(rng.unit());
        let len = t60.0 + (t60.1 - t60.0) * rng.unit();
        let mut one = Stereo::new(frames(len));
        modes(&[Mode { phase: 0.25 * rng.unit(), ..Mode::new(f, level * rng.unit().powi(3), len) }], &mut one);
        x.place(&one.l, frames(t), 1.0, 0.9 * rng.bipolar());
    }
}

fn bed(seconds: f32, tone: &[(f32, f32)], level: f32, seed: u64) -> Stereo {
    let n = frames(seconds);
    let mut x = Stereo { l: hiss(n, tone, seed), r: hiss(n, tone, seed + 1) };
    x.resize(n);
    x.scale(level);
    x
}

fn crackle(name: &str) -> Sample {
    let mut x = bed(6.8, &[(40.0, -6.0), (200.0, -14.0), (1500.0, -16.0), (6000.0, -12.0), (12_000.0, -24.0)], 0.05, 21);
    sprinkle(&mut x, 38.0, (900.0, 7000.0), (0.0008, 0.004), 0.5, 22);
    sprinkle(&mut x, 1.6, (500.0, 1800.0), (0.004, 0.012), 1.5, 23);
    endless(name, x, 0.8)
}

fn rain(name: &str) -> Sample {
    let mut x = bed(8.0, &[(150.0, -20.0), (600.0, -12.0), (2500.0, -5.0), (6000.0, 0.0), (11_000.0, -5.0), (18_000.0, -18.0)], 0.22, 24);
    sprinkle(&mut x, 260.0, (1400.0, 9000.0), (0.002, 0.012), 0.7, 25);
    sprinkle(&mut x, 14.0, (450.0, 1600.0), (0.01, 0.045), 0.9, 26);
    endless(name, x, 1.0)
}

fn room_tone(name: &str) -> Sample {
    let mut x = bed(7.0, &[(45.0, 0.0), (120.0, -5.0), (400.0, -17.0), (2000.0, -32.0), (9000.0, -44.0)], 0.3, 27);
    let hum: Vec<Mode> = [(50.0, 0.05), (100.0, 0.04), (150.0, 0.012), (300.0, 0.004)].map(|(hz, a)| Mode::new(hz, a, 1e4)).to_vec();
    modes(&hum, &mut x);
    endless(name, x, 1.0)
}

fn tape_hiss(name: &str) -> Sample {
    let x = bed(5.0, &[(80.0, -26.0), (500.0, -20.0), (2000.0, -9.0), (6000.0, 0.0), (12_000.0, -2.0), (18_000.0, -9.0)], 0.3, 29);
    endless(name, x, 0.8)
}

fn night_air(name: &str) -> Sample {
    let mut x = bed(8.0, &[(120.0, -4.0), (400.0, 0.0), (1200.0, -12.0), (4000.0, -26.0), (10_000.0, -36.0)], 0.25, 31);
    // Gusts: slow, and a whole number of them, so the seam stays calm.
    x.shape(|t| 0.65 + 0.35 * math::sin2pi((t / 7.0 * 2.0).fract()) * math::sin2pi((t / 7.0 * 3.0 + 0.2).fract()));
    // Crickets, two of them, not quite together.
    for (hz, rate, pan, a) in [(4350.0, 3.0, -0.6, 0.05), (4780.0, 2.571_428_6, 0.7, 0.035)] {
        let mut c = sweep(x.len(), |_| hz);
        shape(&mut c, |t| {
            let beat = (t * rate).fract();
            if beat < 0.4 { (beat * 7.5 * std::f32::consts::TAU).sin().max(0.0).powi(2) } else { 0.0 }
        });
        x.place(&c, 0, a, pan);
    }
    endless(name, x, 1.0)
}

macro_rules! fx {
    ($table:ident, $tags:expr, $($name:literal $make:expr;)*) => {
        pub const $table: &[Recipe] = &[$(Recipe { name: concat!("fx/", $name), tags: &$tags, make: || $make($name) }),*];
    };
}

fx! { MOVES, ["fx", "transition"],
    "riser air 4s" |n| riser_air(n, 4.0);
    "riser air 8s" |n| riser_air(n, 8.0);
    "riser tone 4s" |n| riser_tone(n, 4.0);
    "riser tone 2s" |n| riser_tone(n, 2.0);
    "reverse crash" |n| backwards(n, (TIGHT.hit)(Hit::Crash, 1.0, 5), 1.9);
    "reverse crash long" |n| backwards(n, (ROOM.hit)(Hit::Crash, 1.0, 6), 3.2);
    "reverse pad" reverse_pad;
    "whoosh short" |n| whoosh(n, 0.5);
    "whoosh" |n| whoosh(n, 1.4);
}

fx! { IMPACTS, ["fx", "impact"],
    "impact deep" impact_deep;
    "impact metal" impact_metal;
    "impact wide" impact_wide;
    "sub drop" |n| sub_drop(n, 1.6);
    "sub drop long" |n| sub_drop(n, 3.2);
    "downer air" downer_air;
    "downer tone" downer_tone;
    "tape stop" tape_stop;
    "glitch fill" glitch_fill;
    "laser" laser;
}

fx! { ENDLESS, ["fx", "texture", "looped"],
    "vinyl crackle" crackle;
    "rain" rain;
    "room tone" room_tone;
    "tape hiss" tape_hiss;
    "night air" night_air;
}
