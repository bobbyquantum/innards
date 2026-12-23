//! Percussion of the world's street corners, `drums/perc/…`.

use innards_dsp::{Rng, Sample, math};

use super::Recipe;
use super::drum::*;
use super::kits::{Hit, Kit};
use super::offline::*;

/// Two bent steel plates welded together.
pub fn cowbell(tune: f32, decay: f32, vel: f32, take: u64) -> Stereo {
    let tones = [
        (562.0, 0.8, 1.0),
        (845.0, 1.0, 0.9),
        (1520.0, 0.5, 0.5),
        (2070.0, 0.55, 0.45),
        (2680.0, 0.4, 0.35),
        (3510.0, 0.3, 0.25),
        (4390.0, 0.22, 0.2),
        (5900.0, 0.15, 0.12),
    ]
    .map(|(hz, a, t)| (hz * tune, a, t * decay));
    block(&tones, 0.4, 3400.0, vel, take)
}

/// One stroke of a shaker: seeds swept against the wall.
pub fn shaker(hz: f32, seconds: f32, vel: f32, take: u64) -> Stereo {
    let hz = hz * (0.8 + 0.2 * vel);
    let tone = [(hz * 0.3, -34.0), (hz * 0.6, -12.0), (hz, 0.0), (hz * 1.6, -4.0), (19_000.0, -20.0)];
    let top = seconds * 0.22;
    let mut x = grains(
        seconds * 1.7,
        26_000.0,
        &tone,
        |t| if t < top { 0.12 + 0.88 * (t / top).powi(2) } else { ring(t - top, seconds * 1.5).powi(2) },
        take,
    );
    x.width(0.6);
    x
}

/// Pairs of jingles, each clapping together a few times.
pub fn tambourine(tune: f32, vel: f32, take: u64) -> Stereo {
    let mut rng = Rng::new(take);
    let mut disc = Rng::new(9_001);
    let n = frames(0.34);
    let mut x = Stereo::new(n);
    let discs: Vec<Vec<(f32, f32, f32)>> = (0..7)
        .map(|_| {
            let hz = (3900.0 + 1700.0 * disc.unit()) * tune;
            [1.0, 1.43, 1.91, 2.34, 2.87]
                .iter()
                .map(|r| (hz * r * (1.0 + 0.05 * disc.bipolar()), 0.4 + 0.6 * disc.unit(), 0.05 + 0.13 * disc.unit()))
                .collect()
        })
        .collect();
    for (i, d) in discs.iter().enumerate() {
        let pan = 0.6 * (i as f32 / 3.0 - 1.0);
        let mut t = if i == 0 { 0.0 } else { 0.004 * rng.unit() };
        let mut a = 0.6 + 0.4 * rng.unit();
        while a > 0.05 {
            let ms: Vec<Mode> = d.iter().map(|(hz, g, t60)| Mode { phase: 0.0, ..Mode::new(*hz, g * a * 0.3, *t60) }).collect();
            let mut one = Stereo::new(n.saturating_sub(frames(t)));
            modes(&ms, &mut one);
            x.place(&one.l, frames(t), 1.0, pan);
            t += 0.011 + 0.019 * rng.unit();
            a *= 0.42 + 0.25 * vel * rng.unit();
        }
    }
    let mut slap = white(frames(0.04), take + 3);
    filter(&mut slap, Filter::Band, 1100.0, 0.7);
    shape(&mut slap, |t| ring(t, 0.02));
    x.place(&slap, 0, 0.5 * vel, 0.0);
    let mut rattle = hiss(n, &[(2500.0, -30.0), (6000.0, -4.0), (9500.0, 0.0), (18_000.0, -14.0)], take + 5);
    shape(&mut rattle, |t| ring(t, 0.12));
    x.place(&rattle, 0, 0.35, 0.0);
    x
}

fn conga(hz: f32, decay: f32, vel: f32, take: u64) -> Stereo {
    skin(&Skin { hz, decay, bend: 0.7, bend_time: 0.03, open: 0.45, hit: 0.35, hit_hz: 1500.0, drive: 2.0 }, vel, take)
}

/// Flat fingers that stay on the skin.
fn slap(hz: f32, vel: f32, take: u64) -> Stereo {
    let mut x = skin(&Skin { hz: hz * 1.9, decay: 0.12, bend: 1.0, bend_time: 0.01, open: 1.0, hit: 1.3, hit_hz: 3600.0, drive: 5.0 }, vel, take);
    x.filter(Filter::Bell(5.0), hz * 6.0, 1.5);
    x
}

/// Notches under a stick: `flow(t)` is how many pass per second.
fn guiro(seconds: f32, flow: impl Fn(f32) -> f32, take: u64) -> Stereo {
    let mut rng = Rng::new(take);
    let mut x = Stereo::new(frames(seconds + 0.05));
    let mut t = 0.0;
    while t < seconds {
        let a = (0.5 + 0.5 * rng.unit()) * (0.5 + 0.5 * (t / seconds)) * (1.0 - 0.7 * (t / seconds).powi(6));
        let tick = block(&[(2350.0, 1.0, 0.012), (3480.0, 0.8, 0.009), (5200.0, 0.5, 0.006), (980.0, 0.3, 0.016)], 0.7, 4200.0, 0.9, rng.next_u32() as u64);
        x.add(&tick, frames(t), a * 0.6);
        t += 1.0 / flow(t) * (1.0 + 0.12 * rng.bipolar());
    }
    x
}

fn whistle(seconds: f32, take: u64) -> Stereo {
    let mut rng = Rng::new(take);
    let n = frames(seconds + 0.06);
    // The pea chops the tone and shakes its pitch.
    let pea = |t: f32| math::sin2pi(38.0 * t + 0.3 * math::sin2pi(5.0 * t));
    let mut x = vec![0.0; n];
    for (hz, a) in [(2310.0, 1.0), (2475.0, 0.55), (4660.0, 0.12)] {
        let drift = 1.0 + 0.002 * rng.bipolar();
        add(&mut x, &sweep(n, |t| hz * drift * (1.0 + 0.012 * pea(t)) * (1.0 - 0.06 * (-t / 0.01).exp())), a);
    }
    let mut air = white(n, take);
    filter(&mut air, Filter::Band, 2700.0, 1.2);
    add(&mut x, &air, 0.7);
    shape(&mut x, |t| (0.68 + 0.32 * pea(t)) * (0.1 + 0.9 * rise(t, 0.006)) * (1.0 - rise((t - seconds).max(0.0), 0.01)));
    Stereo::mono(x)
}

fn vibraslap(take: u64) -> Stereo {
    let mut rng = Rng::new(take);
    let mut x = Stereo::new(frames(1.3));
    let (mut t, mut gap) = (0.0, 0.021);
    while t < 1.2 {
        let tick = block(&[(1850.0, 1.0, 0.02), (2720.0, 0.9, 0.018), (3890.0, 0.6, 0.012), (760.0, 0.35, 0.04)], 0.6, 3300.0, 0.9, rng.next_u32() as u64);
        x.add(&tick, frames(t), ring(t, 1.25) * (0.75 + 0.25 * rng.unit()));
        gap *= 1.004;
        t += gap * (1.0 + 0.05 * rng.bipolar());
    }
    x
}

fn triangle(open: bool, take: u64) -> Stereo {
    let k = if open { 1.0 } else { 0.07 };
    let tones = [
        (1172.0, 0.25, 2.6),
        (2496.0, 0.5, 2.3),
        (4178.0, 0.8, 2.1),
        (4231.0, 0.6, 1.9),
        (6140.0, 1.0, 1.6),
        (7770.0, 0.7, 1.2),
        (8395.0, 0.6, 1.0),
        (10_550.0, 0.6, 0.8),
        (12_900.0, 0.45, 0.6),
        (15_300.0, 0.3, 0.4),
    ]
    .map(|(hz, a, t)| (hz, a, t * k));
    block(&tones, 0.35, 7000.0, 0.95, take)
}

/// A wooden box with a snare behind the front plate.
fn cajon(slapped: bool, vel: f32, take: u64) -> Stereo {
    if !slapped {
        let mut x = kick(&Kick { hz: 74.0, drop: 3.0, fall: 0.03, snap: 4.0, decay: 0.3, punch: 0.45, skin: 0.6, click: 0.14, click_hz: 1500.0, thud: 0.55, drive: 3.0 }, vel, take);
        x.filter(Filter::Bell(3.0), 190.0, 1.0);
        return x;
    }
    let s = Snare { hz: 228.0, ring: 0.12, open: 1.0, bend: 0.8, body: 0.75, wires: 0.45, wire_decay: 0.13, wire_hz: 5200.0, crack: 0.7, drive: 3.0 };
    let mut x = snare(&s, vel, take);
    let wood = block(&[(540.0, 1.0, 0.05), (910.0, 0.8, 0.035), (1660.0, 0.5, 0.02)], 0.2, 2200.0, vel, take + 1);
    x.add(&wood, 0, 0.45);
    x
}

fn snap(take: u64) -> Stereo {
    let mut x = block(&[(1720.0, 0.8, 0.03), (2360.0, 1.0, 0.024), (3400.0, 0.4, 0.014)], 1.0, 2600.0, 0.9, take);
    let mut thumb = white(frames(0.03), take);
    filter(&mut thumb, Filter::Band, 2200.0, 1.5);
    shape(&mut thumb, |t| ring(t, 0.03));
    x.place(&thumb, 0, 1.2, 0.0);
    x
}

/// The same instruments as a kit, for patterns: `Tom` 0–2 congas (low, high,
/// slap), 3–4 bongos, 5 muted conga, 6–7 surdos (open, muted).
pub const STREET: Kit = Kit { hit: street, desk: |x, wet| x.room(7.0, 0.5, 0.5, 0.25 * wet), tail: 0.3 };

fn street(h: Hit, vel: f32, take: u64) -> Stereo {
    match h {
        Hit::Kick => cajon(false, vel, take),
        Hit::Snare => cajon(true, vel, take),
        Hit::Rim => block(CLAVE, 0.12, 4000.0, vel, take),
        Hit::Clap => clap(&HANDS, vel, take),
        Hit::Closed => shaker(6800.0, 0.085, vel, take),
        Hit::Pedal => shaker(9200.0, 0.055, vel, take),
        Hit::Open => shaker(6600.0, 0.2, vel, take),
        Hit::Ride => block(AGOGO_HIGH, 0.3, 4400.0, vel, take),
        Hit::Bell => block(AGOGO_LOW, 0.3, 3600.0, vel, take),
        Hit::Crash => triangle(true, take),
        Hit::Tom(0) => conga(168.0, 0.45, vel, take),
        Hit::Tom(1) => conga(218.0, 0.38, vel, take),
        Hit::Tom(2) => slap(218.0, vel, take),
        Hit::Tom(3) => conga(322.0, 0.24, vel, take),
        Hit::Tom(4) => conga(436.0, 0.17, vel, take),
        Hit::Tom(5) => conga(231.0, 0.1, vel, take),
        Hit::Tom(6) => skin(&SURDO, vel, take),
        Hit::Tom(_) => skin(&SURDO_MUTE, vel, take),
        Hit::Cowbell => cowbell(1.0, 0.28, vel, take),
        Hit::Shaker => shaker(7600.0, 0.07, vel, take),
        Hit::Tambourine => tambourine(1.0, vel, take),
    }
}

const SURDO: Skin = Skin { hz: 62.0, decay: 0.9, bend: 1.2, bend_time: 0.05, open: 0.3, hit: 0.12, hit_hz: 700.0, drive: 2.0 };
const SURDO_MUTE: Skin = Skin { hz: 66.0, decay: 0.2, bend: 1.5, bend_time: 0.04, open: 0.4, hit: 0.25, hit_hz: 900.0, drive: 2.0 };
const AGOGO_LOW: &[(f32, f32, f32)] = &[(672.0, 1.0, 0.42), (1795.0, 0.5, 0.25), (2660.0, 0.5, 0.2), (4310.0, 0.3, 0.12), (6020.0, 0.2, 0.08)];
const AGOGO_HIGH: &[(f32, f32, f32)] = &[(1008.0, 1.0, 0.36), (2690.0, 0.5, 0.22), (3985.0, 0.5, 0.17), (6440.0, 0.3, 0.1), (8900.0, 0.15, 0.07)];
const CLAVE: &[(f32, f32, f32)] = &[(2480.0, 1.0, 0.09), (6300.0, 0.18, 0.02), (4100.0, 0.12, 0.03)];
const HANDS: Clap = Clap { hands: 5, spread: 0.02, human: 1.0, hz: 1150.0, tail: 0.09, tail_level: 0.3 };

/// Everything stands in the same small wooden room.
fn shot(name: &str, x: Stereo) -> Sample {
    let mut x = x.level();
    x.resize(x.len() + frames(0.25));
    x.room(5.5, 0.35, 0.45, 0.2);
    balanced(name, x, -11.0)
}

macro_rules! perc {
    ($($name:literal $kind:literal $make:expr;)*) => {
        pub const PERC_KIT: &[Recipe] = &[$(Recipe {
            name: concat!("drums/perc/", $name),
            tags: &["drums", "one-shot", "perc", $kind, "acoustic"],
            make: || shot($name, $make),
        }),*];
    };
}

perc! {
    "cajon low" "kick" cajon(false, 1.0, 1);
    "cajon low soft" "kick" cajon(false, 0.45, 2);
    "cajon slap" "snare" cajon(true, 1.0, 3);
    "cajon slap 2" "snare" cajon(true, 0.95, 4);
    "cajon tap" "snare" cajon(true, 0.35, 5);
    "surdo" "tom" skin(&SURDO, 0.9, 6);
    "surdo mute" "tom" skin(&SURDO_MUTE, 0.9, 7);
    "conga low" "conga" conga(168.0, 0.5, 0.9, 8);
    "conga low soft" "conga" conga(167.0, 0.4, 0.4, 9);
    "conga high" "conga" conga(218.0, 0.42, 0.9, 10);
    "conga high soft" "conga" conga(217.0, 0.34, 0.4, 11);
    "conga mute" "conga" conga(231.0, 0.1, 0.8, 12);
    "conga slap" "conga" slap(218.0, 1.0, 13);
    "bongo low" "bongo" conga(322.0, 0.24, 0.9, 14);
    "bongo high" "bongo" conga(436.0, 0.19, 0.9, 15);
    "bongo high soft" "bongo" conga(434.0, 0.15, 0.4, 16);
    "timbale low" "timbale" skin(&Skin { hz: 262.0, decay: 0.45, bend: 1.0, bend_time: 0.02, open: 1.2, hit: 0.7, hit_hz: 4200.0, drive: 3.0 }, 0.95, 17);
    "timbale high" "timbale" skin(&Skin { hz: 358.0, decay: 0.38, bend: 1.0, bend_time: 0.02, open: 1.2, hit: 0.7, hit_hz: 4800.0, drive: 3.0 }, 0.95, 18);
    "agogo low" "metal" block(AGOGO_LOW, 0.3, 3600.0, 0.9, 19);
    "agogo high" "metal" block(AGOGO_HIGH, 0.3, 4400.0, 0.9, 20);
    "cowbell" "metal" cowbell(1.0, 0.28, 0.95, 21);
    "cowbell mute" "metal" cowbell(1.01, 0.07, 0.8, 22);
    "triangle" "metal" triangle(true, 23);
    "triangle mute" "metal" triangle(false, 24);
    "tambourine" "shaker" tambourine(1.0, 0.95, 25);
    "tambourine soft" "shaker" tambourine(0.97, 0.4, 26);
    "shaker" "shaker" shaker(7000.0, 0.09, 0.95, 27);
    "shaker back" "shaker" shaker(6100.0, 0.075, 0.6, 28);
    "shaker long" "shaker" shaker(6600.0, 0.2, 0.9, 29);
    "cabasa" "shaker" shaker(9200.0, 0.055, 0.95, 30);
    "maracas" "shaker" shaker(8300.0, 0.03, 0.9, 31);
    "guiro short" "scrape" guiro(0.09, |_| 190.0, 32);
    "guiro long" "scrape" guiro(0.42, |t| 95.0 + 190.0 * t, 33);
    "vibraslap" "scrape" vibraslap(34);
    "clave" "wood" block(CLAVE, 0.12, 4000.0, 0.95, 35);
    "block high" "wood" block(&[(1290.0, 1.0, 0.055), (2180.0, 0.45, 0.03), (3550.0, 0.25, 0.018)], 0.25, 2800.0, 0.95, 36);
    "block low" "wood" block(&[(860.0, 1.0, 0.07), (1480.0, 0.45, 0.035), (2500.0, 0.25, 0.02)], 0.25, 2200.0, 0.95, 37);
    "whistle short" "whistle" whistle(0.11, 38);
    "whistle long" "whistle" whistle(0.42, 39);
    "snap" "hands" snap(40);
    "clap" "hands" clap(&HANDS, 0.9, 41);
}
