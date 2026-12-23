//! Models of drums: each a struct of what you would choose in a shop and a
//! function that hits it. `vel` changes the tone, `seed` is this one hit:
//! no two are the same.

use super::offline::*;
use innards_dsp::{Rng, math};

/// Sound of a stroke gets duller, not only quieter: gain at `hz` for `vel`.
fn touch(vel: f32, hz: f32) -> f32 {
    let octaves = (hz / 700.0).max(1.0).log2();
    gain(-(1.0 - vel) * 5.5 * octaves)
}

// ---- kick ---------------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct Kick {
    /// Where the pitch settles.
    pub hz: f32,
    /// Semitones it starts above that, and how long the fall takes.
    pub drop: f32,
    pub fall: f32,
    /// A much faster, higher drop: the knock.
    pub snap: f32,
    /// T60 of the boom.
    pub decay: f32,
    /// How much of the level goes into the first instant.
    pub punch: f32,
    /// Overtones of the skin.
    pub skin: f32,
    pub click: f32,
    pub click_hz: f32,
    /// Noise of the air and the shell, 200–900 Hz.
    pub thud: f32,
    pub drive: f32,
}

pub const KICK: Kick = Kick {
    hz: 56.0,
    drop: 9.0,
    fall: 0.02,
    snap: 14.0,
    decay: 0.5,
    punch: 0.5,
    skin: 0.25,
    click: 0.3,
    click_hz: 3200.0,
    thud: 0.2,
    drive: 3.0,
};

pub fn kick(k: &Kick, vel: f32, seed: u64) -> Stereo {
    let mut rng = Rng::new(seed);
    let n = frames(k.decay * 1.1 + 0.05);
    let hit = 0.55 + 0.45 * vel;
    let bend = |t: f32| semitones(k.drop * hit * (-t / k.fall).exp() + k.snap * vel * (-t / 0.0035).exp());
    let mut x = sweep(n, |t| k.hz * bend(t));
    let p = k.punch * (0.6 + 0.4 * vel);
    shape(&mut x, |t| {
        rise(t, 0.0004) * (p * ring(t, 0.13 + 0.1 * k.decay) + (1.0 - p) * ring(t, k.decay))
    });
    // The beater leaves the skin's overtones ringing only for a moment.
    let skins: Vec<Mode> = [(1.62, 1.0), (2.2, 0.7), (2.61, 0.45), (3.3, 0.5), (4.05, 0.3), (5.3, 0.25), (6.6, 0.2)]
        .iter()
        .map(|(r, a)| {
            let hz = k.hz * r * (1.0 + 0.01 * rng.bipolar());
            Mode::new(hz, a * k.skin * 0.5 * touch(vel, hz * 6.0), (0.55 * k.decay / r).min(0.35))
        })
        .collect();
    add(&mut x, &bent(&skins, n, |t| 1.0 + (bend(t) - 1.0) * 0.35), 1.0);
    let mut thud = white(n.min(frames(0.12)), rng.next_u32() as u64);
    filter(&mut thud, Filter::Band, 380.0, 0.8);
    shape(&mut thud, |t| ring(t, 0.05));
    add(&mut x, &thud, 1.6 * k.thud * hit);
    let c = k.click * vel.powf(1.4);
    let mut click = white(n.min(frames(0.04)), rng.next_u32() as u64);
    filter(&mut click, Filter::Band, k.click_hz, 0.75);
    filter(&mut click, Filter::High, 700.0, 0.7);
    shape(&mut click, |t| 0.75 * ring(t, 0.009) + 0.25 * ring(t, 0.03));
    add(&mut x, &click, 2.6 * c);
    // Wood on plastic has a pitch of its own.
    let tick = [Mode::new(k.click_hz * 0.62, 0.5 * c, 0.011), Mode::new(k.click_hz * 1.31, 0.4 * c, 0.007)];
    let mut x = Stereo::mono(x);
    modes(&tick, &mut x);
    x.each(|c| warm(c, k.drive * hit));
    x
}

// ---- skins: snare, toms, hand drums --------------------------------------------

/// Two skins on a shell: frequencies over the lowest, level, relative decay.
const HEADS: [(f32, f32, f32); 11] = [
    (1.0, 1.0, 1.0),
    (1.51, 0.5, 0.75),
    (1.78, 0.6, 0.6),
    (2.09, 0.3, 0.55),
    (2.55, 0.28, 0.42),
    (2.93, 0.22, 0.38),
    (3.42, 0.2, 0.3),
    (3.95, 0.16, 0.26),
    (4.7, 0.13, 0.2),
    (5.6, 0.1, 0.17),
    (6.8, 0.08, 0.14),
];

#[derive(Clone, Copy)]
pub struct Snare {
    pub hz: f32,
    /// T60 of the shell.
    pub ring: f32,
    /// How much of the overtones is left: 0 gelled down, 1 wide open.
    pub open: f32,
    pub bend: f32,
    pub body: f32,
    pub wires: f32,
    pub wire_decay: f32,
    /// Where the wires sit, Hz.
    pub wire_hz: f32,
    /// Stick on the skin.
    pub crack: f32,
    pub drive: f32,
}

pub const SNARE: Snare = Snare {
    hz: 192.0,
    ring: 0.24,
    open: 0.5,
    bend: 2.0,
    body: 1.0,
    wires: 1.4,
    wire_decay: 0.23,
    wire_hz: 4200.0,
    crack: 0.9,
    drive: 3.0,
};

pub fn snare(s: &Snare, vel: f32, seed: u64) -> Stereo {
    let mut rng = Rng::new(seed);
    let n = frames(s.ring.max(s.wire_decay) * 1.15 + 0.04);
    let ms: Vec<Mode> = HEADS
        .iter()
        .enumerate()
        .map(|(i, (r, a, d))| {
            let hz = s.hz * r;
            let spot = 1.0 + 0.25 * rng.bipolar();
            let keep = if i == 0 { 1.0 } else { 0.45 + 0.75 * s.open };
            Mode::new(hz, a * spot * keep * touch(vel, hz * 2.0), s.ring * d * keep)
        })
        .collect();
    let mut x = bent(&ms, n, |t| semitones(s.bend * vel * (-t / 0.012).exp()));
    shape(&mut x, |t| 0.6 * rise(t, 0.0003));
    let peak = x.iter().fold(1e-6f32, |m, v| m.max(v.abs()));
    x.iter_mut().for_each(|v| *v *= 0.8 * s.body / peak);

    // The wires answer the lower skin: they jump off it on the way up.
    let hz = s.wire_hz;
    let spectrum = [
        (250.0, -30.0),
        (hz * 0.2, -9.0),
        (hz * 0.45, -2.0),
        (hz * 0.7, -1.0),
        (hz, 0.0),
        (hz * 1.8, -2.0 - 6.0 * (1.0 - vel)),
        (hz * 2.8, -9.0 - 12.0 * (1.0 - vel)),
        (19_000.0, -30.0),
    ];
    let mut w = Stereo { l: hiss(n, &spectrum, rng.next_u32() as u64), r: hiss(n, &spectrum, rng.next_u32() as u64) };
    w.width(0.45);
    w.resize(n);
    let late = 0.0012 + 0.001 * (1.0 - vel);
    let buzz = s.hz * 2.0;
    w.shape(|t| {
        let rattle = 0.72 + 0.28 * math::sin2pi(buzz * t);
        let long = 0.32 + 0.12 * (1.0 - vel);
        (0.25 + 0.75 * rise(t, late)) * rattle * ((1.0 - long) * ring(t, 0.4 * s.wire_decay) + long * ring(t, s.wire_decay))
    });
    w.scale(1.25 * s.wires * (0.75 + 0.25 * vel));

    let mut crack = white(n.min(frames(0.03)), rng.next_u32() as u64);
    filter(&mut crack, Filter::High, 1400.0, 0.7);
    filter(&mut crack, Filter::Low, 4000.0 + 9000.0 * vel, 0.7);
    shape(&mut crack, |t| 0.8 * ring(t, 0.006) + 0.2 * ring(t, 0.02));
    w.place(&x, 0, 1.0, 0.0);
    w.place(&crack, 0, 1.5 * s.crack * vel.powf(1.3), 0.0);
    w.each(|c| warm(c, s.drive * (0.5 + 0.5 * vel)));
    w
}

#[derive(Clone, Copy)]
pub struct Skin {
    pub hz: f32,
    pub decay: f32,
    pub bend: f32,
    pub bend_time: f32,
    /// Overtones, 0 round to 1 open.
    pub open: f32,
    /// Stick or fingers, and their brightness.
    pub hit: f32,
    pub hit_hz: f32,
    pub drive: f32,
}

pub const TOM: Skin =
    Skin { hz: 110.0, decay: 0.7, bend: 2.5, bend_time: 0.05, open: 0.4, hit: 0.35, hit_hz: 3000.0, drive: 2.0 };

/// Toms, congas, bongos, timbales: whatever has a skin and no wires.
pub fn skin(s: &Skin, vel: f32, seed: u64) -> Stereo {
    let mut rng = Rng::new(seed);
    let n = frames(s.decay * 1.1 + 0.05);
    let ms: Vec<Mode> = HEADS
        .iter()
        .enumerate()
        .map(|(i, (r, a, d))| {
            let spot = 1.0 + 0.2 * rng.bipolar();
            let keep = if i == 0 { 1.0 } else { s.open };
            let mut m = Mode::new(s.hz * r, a * spot * keep * touch(vel, s.hz * r * 2.0), s.decay * d * (0.35 + 0.65 * keep));
            m.phase = 0.0;
            m
        })
        .collect();
    let mut x = bent(&ms, n, |t| semitones(s.bend * (0.4 + 0.6 * vel) * (-t / s.bend_time).exp()));
    let peak = x.iter().fold(1e-6f32, |m, v| m.max(v.abs()));
    shape(&mut x, |t| rise(t, 0.0003) / peak);
    let mut hit = white(n.min(frames(0.05)), rng.next_u32() as u64);
    filter(&mut hit, Filter::Band, s.hit_hz * (0.6 + 0.4 * vel), 0.7);
    shape(&mut hit, |t| 0.8 * ring(t, 0.01) + 0.2 * ring(t, 0.04));
    add(&mut x, &hit, 2.4 * s.hit * vel.powf(1.2));
    warm(&mut x, s.drive * vel);
    Stereo::mono(x)
}

// ---- metal ----------------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct Cymbal {
    /// Which piece of bronze: fixes the resonances.
    pub id: u64,
    pub count: usize,
    /// (Hz, dB): the spectrum, and with it the range of the resonances.
    pub spectrum: &'static [(f32, f32)],
    /// T60 in seconds at 400 Hz and at 10 kHz.
    pub decay: (f32, f32),
    /// Seconds until the energy has climbed into the highs.
    pub bloom: f32,
    /// Tip of the stick.
    pub stick: f32,
    /// Clear tones over the wash: (Hz, level, T60).
    pub ping: &'static [(f32, f32, f32)],
    /// Share of plain noise, for the parts too dense to count.
    pub noise: f32,
}

pub fn cymbal(c: &Cymbal, vel: f32, seed: u64) -> Stereo {
    let (mut metal, mut rng) = (Rng::new(c.id), Rng::new(seed));
    let longest = c.decay.0.max(c.decay.1);
    let longest = c.ping.iter().fold(longest, |m, p| m.max(p.2));
    let n = frames(longest * 1.05 + 0.03);
    let (lo, hi) = (c.spectrum[0].0, c.spectrum[c.spectrum.len() - 1].0);
    let t60 = |hz: f32| {
        let t = ((hz / 400.0).ln() / 25f32.ln()).clamp(-0.3, 1.3);
        c.decay.0 * (c.decay.1 / c.decay.0).powf(t)
    };
    let mut ms = Vec::with_capacity(c.count * 2);
    let step = (hi - lo) / c.count as f32;
    for i in 0..c.count {
        // Plates have as many resonances per hertz at the top as at the bottom.
        let hz = lo + (i as f32 + metal.unit()) * step;
        let own = 0.35 + 0.65 * metal.unit();
        let amp = gain(curve(c.spectrum, hz)) * own * (0.6 + 0.8 * rng.unit()) * touch(vel, hz * 0.7);
        let m = Mode { hz, amp, t60: t60(hz) * (0.7 + 0.6 * metal.unit()), phase: rng.unit(), width: 0.3 * rng.bipolar() };
        ms.push(m);
        if c.bloom > 0.0 {
            // Rise = the same tone, inverted, dying quickly.
            let up = c.bloom * (hz / 6000.0).clamp(0.15, 1.6) * 6.9;
            ms.push(Mode { amp: -m.amp * 0.85, t60: 1.0 / (1.0 / m.t60 + 1.0 / up), ..m });
        }
    }
    let mut x = Stereo::new(n);
    modes(&ms, &mut x);
    let size = x.peak().max(1e-6);
    x.scale(1.0 / size);
    if c.noise > 0.0 {
        let mid = t60(6000.0);
        for (side, s) in [&mut x.l, &mut x.r].into_iter().zip([1u64, 2]) {
            let mut h = hiss(n, c.spectrum, seed.wrapping_mul(77) ^ c.id ^ s);
            shape(&mut h, |t| (1.0 - 0.8 * (-t / c.bloom.max(1e-4)).exp()) * ring(t, mid));
            add(side, &h, c.noise * 1.2);
        }
    }
    let pings: Vec<Mode> = c
        .ping
        .iter()
        .map(|(hz, a, t)| Mode { phase: 0.0, width: 0.08 * rng.bipolar(), ..Mode::new(*hz, a * (0.8 + 0.4 * rng.unit()) * touch(vel, *hz * 0.5), *t) })
        .collect();
    modes(&pings, &mut x);
    let mut tip = white(n.min(frames(0.03)), rng.next_u32() as u64);
    filter(&mut tip, Filter::High, 2500.0, 0.7);
    shape(&mut tip, |t| 0.8 * ring(t, 0.004) + 0.2 * ring(t, 0.02));
    x.place(&tip, 0, 1.1 * c.stick * vel, 0.0);
    x
}

/// Six square oscillators that share no common pitch, as in the hats of
/// analog drum machines. Levels in `mix` belong to the oscillators.
pub fn squares(n: usize, tune: f32, seed: u64) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut ms = Vec::new();
    for hz in [207.0f32, 293.0, 371.0, 523.0, 547.0, 812.0] {
        let hz = hz * tune;
        let phase = rng.unit();
        let mut h = 1.0;
        while hz * h < 21_000.0 {
            ms.push(Mode { phase: (phase * h).fract(), ..Mode::new(hz * h, 0.2 / h, 1e4) });
            h += 2.0;
        }
    }
    let mut x = Stereo::new(n);
    modes(&ms, &mut x);
    x.l
}

// ---- wood, hands, small things -----------------------------------------------------

/// A solid body: its tones as (Hz, level, T60), and the knock that sets them off.
pub fn block(tones: &[(f32, f32, f32)], knock: f32, knock_hz: f32, vel: f32, seed: u64) -> Stereo {
    let mut rng = Rng::new(seed);
    let longest = tones.iter().fold(0.03f32, |m, t| m.max(t.2));
    let n = frames(longest * 1.1 + 0.02);
    let ms: Vec<Mode> = tones
        .iter()
        .map(|(hz, a, t)| {
            let a = a * (1.0 + 0.12 * rng.bipolar()) * touch(vel, *hz);
            Mode { width: 0.05 * rng.bipolar(), ..Mode::new(hz * (1.0 + 0.002 * rng.bipolar()), a, *t) }
        })
        .collect();
    let mut x = Stereo::new(n);
    modes(&ms, &mut x);
    let mut x = x.level();
    let mut k = white(n.min(frames(0.025)), rng.next_u32() as u64);
    filter(&mut k, Filter::Band, knock_hz, 0.7);
    shape(&mut k, |t| ring(t, 0.007));
    x.place(&k, 0, 2.2 * knock * vel, 0.0);
    x
}

#[derive(Clone, Copy)]
pub struct Clap {
    pub hands: usize,
    /// Seconds between the first and the last pair of hands.
    pub spread: f32,
    /// 0 machine-like, 1 a crowd.
    pub human: f32,
    pub hz: f32,
    /// T60 of the last clap, and its level.
    pub tail: f32,
    pub tail_level: f32,
}

pub fn clap(c: &Clap, vel: f32, seed: u64) -> Stereo {
    let mut rng = Rng::new(seed);
    let mut x = Stereo::new(frames(c.spread + c.tail * 1.1 + 0.05));
    for i in 0..c.hands {
        let last = i + 1 == c.hands;
        let even = i as f32 / (c.hands - 1).max(1) as f32;
        let t = if i == 0 { 0.0 } else { c.spread * (even + (rng.unit().powi(2) - even) * c.human * !last as u8 as f32) };
        let mut h = white(frames(if last { c.tail * 1.1 } else { 0.05 }), rng.next_u32() as u64);
        // Cupped or flat: every pair of hands is a different small room.
        let hz = c.hz * semitones(5.0 * c.human * rng.bipolar());
        let mut high = h.clone();
        filter(&mut h, Filter::Band, hz, 1.3);
        filter(&mut high, Filter::Band, hz * 2.4, 0.9);
        add(&mut h, &high, 0.55 * (0.4 + 0.6 * vel));
        filter(&mut h, Filter::High, hz * 0.45, 0.7);
        let own = 1.0 - 0.4 * c.human * rng.unit();
        shape(&mut h, |t| {
            let tail = if last { c.tail_level * ring(t, c.tail) } else { 0.0 };
            ring(t, 0.02) + tail
        });
        x.place(&h, frames(t), own * 2.0, 0.7 * c.human * rng.bipolar());
    }
    x.each(|c| warm(c, 4.0 * vel));
    x
}

/// Seeds, jingles, shot: thousands of tiny collisions. `flow` is their
/// density over time (0..1), `tone` the spectrum of one.
pub fn grains(seconds: f32, per_second: f32, tone: &[(f32, f32)], flow: impl Fn(f32) -> f32, seed: u64) -> Stereo {
    let n = frames(seconds);
    let mut rng = Rng::new(seed);
    let mut dust = Stereo::new(n);
    for i in 0..n {
        let f = flow(at(i));
        if rng.unit() < f * per_second / SR {
            let a = rng.bipolar() * (0.3 + 0.7 * f);
            let pan = 0.5 + 0.25 * rng.bipolar();
            dust.l[i] += a * (1.0 - pan);
            dust.r[i] += a * pan;
        }
    }
    // Colour the clicks by convolving with a millisecond of shaped noise.
    let mut ir = hiss(256, tone, seed ^ 5);
    shape(&mut ir, |t| ring(t, 0.004));
    dust.each(|c| {
        let src = std::mem::replace(c, vec![0.0; n]);
        for (i, v) in src.iter().enumerate().filter(|(_, v)| **v != 0.0) {
            add(&mut c[i..], &ir, *v);
        }
    });
    dust
}
