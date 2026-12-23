//! The drum kits: which drums, hit how, in which room.
//!
//! Every kit has the same set of sounds under `drums/<kit>/…`, so patterns
//! and note maps fit all of them. The percussion lives in [`super::perc`].

use innards_dsp::Sample;

use super::drum::*;
use super::offline::*;
use super::{Recipe, perc};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Kick,
    Snare,
    Rim,
    Clap,
    Closed,
    Pedal,
    Open,
    Ride,
    Bell,
    Crash,
    /// 0 low, 1 middle, 2 high.
    Tom(usize),
    Cowbell,
    Shaker,
    Tambourine,
}

pub struct Kit {
    /// One stroke, close and dry: (drum, velocity, which of endless takes).
    pub hit: fn(Hit, f32, u64) -> Stereo,
    /// The room, the desk and the tape; the number says how much of the room.
    pub desk: fn(&mut Stereo, f32),
    /// Seconds the desk rings on.
    pub tail: f32,
}

impl Kit {
    /// A finished one-shot.
    pub fn shot(&self, name: &str, hit: Hit, vel: f32, take: u64) -> Sample {
        let mut x = (self.hit)(hit, vel, take).level();
        x.resize(x.len() + frames(self.tail));
        (self.desk)(&mut x, hit.wet());
        balanced(name, x, hit.loudness())
    }
}

impl Hit {
    /// Metal and shakers would drown in the room that flatters a snare.
    fn wet(self) -> f32 {
        match self {
            Hit::Kick => 0.6,
            Hit::Closed | Hit::Pedal | Hit::Open | Hit::Shaker | Hit::Tambourine => 0.35,
            Hit::Ride | Hit::Bell | Hit::Crash => 0.5,
            _ => 1.0,
        }
    }
    /// What a dense sound may measure at most, so that one kit's ride isn't
    /// twice as loud as another's.
    fn loudness(self) -> f32 {
        match self {
            Hit::Kick | Hit::Tom(_) => -8.0,
            Hit::Snare => -9.0,
            Hit::Crash => -10.0,
            Hit::Clap => -12.0,
            Hit::Open | Hit::Ride | Hit::Bell => -14.0,
            _ => -17.0,
        }
    }
}

macro_rules! kit {
    ($table:ident, $kit:literal, $mood:literal, $def:expr) => {
        kit!(@ $table, $kit, $mood, $def,
            "kick", "kick", Hit::Kick, 1.0, 1;
            "kick soft", "kick", Hit::Kick, 0.45, 2;
            "snare", "snare", Hit::Snare, 1.0, 3;
            "snare 2", "snare", Hit::Snare, 0.97, 4;
            "snare soft", "snare", Hit::Snare, 0.4, 5;
            "rim", "rim", Hit::Rim, 0.9, 6;
            "clap", "clap", Hit::Clap, 0.9, 7;
            "hat closed", "hat", Hit::Closed, 0.95, 8;
            "hat closed 2", "hat", Hit::Closed, 0.9, 9;
            "hat soft", "hat", Hit::Closed, 0.45, 10;
            "hat pedal", "hat", Hit::Pedal, 0.8, 11;
            "hat open", "hat", Hit::Open, 0.9, 12;
            "ride", "cymbal", Hit::Ride, 0.8, 13;
            "ride bell", "cymbal", Hit::Bell, 0.9, 14;
            "crash", "cymbal", Hit::Crash, 1.0, 15;
            "tom low", "tom", Hit::Tom(0), 0.95, 16;
            "tom mid", "tom", Hit::Tom(1), 0.95, 17;
            "tom high", "tom", Hit::Tom(2), 0.95, 18;
            "cowbell", "percussion", Hit::Cowbell, 0.9, 19;
            "shaker", "percussion", Hit::Shaker, 0.8, 20;
            "tambourine", "percussion", Hit::Tambourine, 0.85, 21;
        );
    };
    (@ $table:ident, $kit:literal, $mood:literal, $def:expr, $($name:literal, $kind:literal, $hit:expr, $vel:expr, $take:expr;)*) => {
        pub const $table: &[Recipe] = &[$(Recipe {
            name: concat!("drums/", $kit, "/", $name),
            tags: &["drums", "one-shot", $kit, $kind, $mood],
            make: || $def.shot($name, $hit, $vel, $take),
        }),*];
    };
}

kit!(TIGHT_KIT, "tight", "natural", TIGHT);
kit!(ROOM_KIT, "room", "big", ROOM);
kit!(DUSTY_KIT, "dusty", "lo-fi", DUSTY);
kit!(EIGHT_KIT, "eight", "analog", EIGHT);
kit!(NINE_KIT, "nine", "club", NINE);
kit!(BREAK_KIT, "break", "raw", BREAK);
kit!(METAL_KIT, "metal", "heavy", METAL);
kit!(GLITCH_KIT, "glitch", "digital", GLITCH);

// ---- acoustic: tight --------------------------------------------------------------

pub const TIGHT: Kit = Kit {
    hit: tight,
    desk: |x, wet| {
        x.filter(Filter::Bell(-3.5), 330.0, 1.0);
        x.filter(Filter::HighShelf(2.0), 9000.0, 0.7);
        x.room(4.5, 0.28, 0.4, 0.16 * wet);
    },
    tail: 0.25,
};

const TIGHT_HAT: Cymbal = Cymbal {
    id: 101,
    count: 420,
    spectrum: &[(350.0, -36.0), (1200.0, -27.0), (3200.0, -15.0), (5500.0, -5.0), (8000.0, 0.0), (11_500.0, -1.0), (15_000.0, -7.0), (19_000.0, -18.0)],
    decay: (0.075, 0.085),
    bloom: 0.0,
    stick: 0.55,
    ping: &[(4180.0, 0.05, 0.03), (6900.0, 0.05, 0.03)],
    noise: 0.25,
};

const TIGHT_RIDE: Cymbal = Cymbal {
    id: 103,
    count: 700,
    spectrum: &[(280.0, -22.0), (700.0, -17.0), (2000.0, -12.0), (4000.0, -7.0), (7000.0, -4.0), (11_000.0, -8.0), (17_000.0, -22.0)],
    decay: (2.3, 1.1),
    bloom: 0.012,
    stick: 0.5,
    ping: &[(2730.0, 0.30, 0.5), (3910.0, 0.26, 0.42), (5220.0, 0.22, 0.36), (6680.0, 0.15, 0.25)],
    noise: 0.05,
};

const TIGHT_CRASH: Cymbal = Cymbal {
    id: 107,
    count: 900,
    spectrum: &[(230.0, -16.0), (600.0, -9.0), (1500.0, -6.0), (3500.0, -3.0), (6500.0, 0.0), (10_000.0, -2.0), (14_000.0, -8.0), (19_000.0, -20.0)],
    decay: (2.6, 1.2),
    bloom: 0.02,
    stick: 0.35,
    ping: &[],
    noise: 0.3,
};

/// The same bronze as a closed pair of hats: opened, or shut with the foot.
fn opened(c: &Cymbal, low: f32, high: f32) -> Cymbal {
    Cymbal { count: c.count * 3 / 2, decay: (low, high), bloom: 0.003, noise: c.noise + 0.35, ..*c }
}

fn pedalled(c: &Cymbal) -> Cymbal {
    Cymbal { bloom: 0.0035, stick: 0.06, decay: (0.05, 0.075), ..*c }
}

/// Struck on the bell: the pings take over.
fn bell(c: &Cymbal, ping: &'static [(f32, f32, f32)]) -> Cymbal {
    Cymbal { ping, stick: 0.35, noise: 0.0, ..*c }
}

fn toms(low: f32, i: usize, s: Skin) -> Skin {
    // Low to high: about a fourth and then a third apart.
    let r = [1.0, 1.36, 1.74][i.min(2)];
    Skin { hz: low * r, decay: s.decay / r.sqrt(), hit_hz: s.hit_hz * r.sqrt(), ..s }
}

fn tight(h: Hit, vel: f32, take: u64) -> Stereo {
    match h {
        Hit::Kick => kick(&Kick { hz: 58.0, decay: 0.42, click: 0.55, click_hz: 3400.0, ..KICK }, vel, take),
        Hit::Snare => snare(&SNARE, vel, take),
        Hit::Rim => block(&[(1710.0, 1.0, 0.035), (2480.0, 0.5, 0.025), (820.0, 0.55, 0.05), (415.0, 0.4, 0.06), (3900.0, 0.3, 0.015)], 0.5, 3000.0, vel, take),
        Hit::Clap => clap(&Clap { hands: 6, spread: 0.022, human: 0.8, hz: 1250.0, tail: 0.13, tail_level: 0.35 }, vel, take),
        Hit::Closed => cymbal(&TIGHT_HAT, vel, take),
        Hit::Pedal => cymbal(&pedalled(&TIGHT_HAT), vel, take),
        Hit::Open => cymbal(&opened(&TIGHT_HAT, 0.8, 0.75), vel, take),
        Hit::Ride => cymbal(&TIGHT_RIDE, vel, take),
        Hit::Bell => cymbal(&bell(&TIGHT_RIDE, &[(1120.0, 0.7, 1.4), (1890.0, 0.8, 1.1), (2730.0, 0.9, 0.9), (3910.0, 0.6, 0.6), (5220.0, 0.4, 0.4)]), vel, take),
        Hit::Crash => cymbal(&TIGHT_CRASH, vel, take),
        Hit::Tom(i) => skin(&toms(84.0, i, Skin { decay: 0.6, ..TOM }), vel, take),
        Hit::Cowbell => perc::cowbell(1.0, 0.22, vel, take),
        Hit::Shaker => perc::shaker(7200.0, 0.11, vel, take),
        Hit::Tambourine => perc::tambourine(1.0, vel, take),
    }
}

// ---- acoustic: room -----------------------------------------------------------------

pub const ROOM: Kit = Kit {
    hit: room,
    desk: |x, wet| {
        x.room(15.0, 1.15, 0.72, 0.9 * wet);
        x.through("glue", None, &[("threshold", -20.0), ("ratio", 4.0), ("attack", 0.008), ("release", 0.12), ("makeup", 5.0), ("color", 0.35)]);
        x.through("clipper", None, &[("drive", 4.5), ("ceiling", 0.0), ("soft", 0.7)]);
    },
    tail: 1.1,
};

const ROOM_HAT: Cymbal = Cymbal {
    id: 201,
    count: 480,
    spectrum: &[(260.0, -30.0), (900.0, -21.0), (2600.0, -11.0), (4500.0, -3.0), (7000.0, 0.0), (10_000.0, -2.5), (14_000.0, -10.0), (18_500.0, -22.0)],
    decay: (0.1, 0.11),
    bloom: 0.0,
    stick: 0.4,
    ping: &[(3350.0, 0.06, 0.05)],
    noise: 0.3,
};

const ROOM_CRASH: Cymbal = Cymbal {
    id: 207,
    count: 1000,
    spectrum: &[(170.0, -13.0), (450.0, -6.0), (1100.0, -3.0), (2800.0, -1.0), (5000.0, 0.0), (8500.0, -4.0), (13_000.0, -11.0), (18_000.0, -24.0)],
    decay: (3.2, 1.3),
    bloom: 0.03,
    stick: 0.25,
    ping: &[],
    noise: 0.25,
};

const ROOM_RIDE: Cymbal = Cymbal {
    id: 203,
    count: 800,
    spectrum: &[(200.0, -15.0), (500.0, -11.0), (1500.0, -8.0), (3000.0, -5.0), (6000.0, -5.0), (10_000.0, -10.0), (16_000.0, -24.0)],
    decay: (2.8, 1.2),
    bloom: 0.02,
    stick: 0.4,
    ping: &[(2310.0, 0.24, 0.6), (3270.0, 0.2, 0.5), (4550.0, 0.16, 0.4)],
    noise: 0.08,
};

fn room(h: Hit, vel: f32, take: u64) -> Stereo {
    match h {
        Hit::Kick => kick(&Kick { hz: 49.0, decay: 0.75, drop: 7.0, fall: 0.03, skin: 0.5, click: 0.2, click_hz: 2400.0, thud: 0.35, punch: 0.4, ..KICK }, vel, take),
        Hit::Snare => snare(&Snare { hz: 178.0, ring: 0.42, open: 0.85, wires: 1.5, wire_decay: 0.34, wire_hz: 3500.0, crack: 0.5, ..SNARE }, vel, take),
        Hit::Rim => block(&[(1480.0, 1.0, 0.05), (2150.0, 0.5, 0.03), (690.0, 0.6, 0.07), (365.0, 0.6, 0.1)], 0.45, 2600.0, vel, take),
        Hit::Clap => clap(&Clap { hands: 9, spread: 0.035, human: 1.0, hz: 1050.0, tail: 0.12, tail_level: 0.3 }, vel, take),
        Hit::Closed => cymbal(&ROOM_HAT, vel, take),
        Hit::Pedal => cymbal(&pedalled(&ROOM_HAT), vel, take),
        Hit::Open => cymbal(&opened(&ROOM_HAT, 1.2, 0.9), vel, take),
        Hit::Ride => cymbal(&ROOM_RIDE, vel, take),
        Hit::Bell => cymbal(&bell(&ROOM_RIDE, &[(890.0, 0.8, 1.8), (1540.0, 0.9, 1.4), (2310.0, 0.8, 1.1), (3270.0, 0.6, 0.7), (4550.0, 0.4, 0.5)]), vel, take),
        Hit::Crash => cymbal(&ROOM_CRASH, vel, take),
        Hit::Tom(i) => skin(&toms(68.0, i, Skin { decay: 1.05, open: 0.6, hit: 0.25, ..TOM }), vel, take),
        Hit::Cowbell => perc::cowbell(0.88, 0.3, vel, take),
        Hit::Shaker => perc::shaker(5800.0, 0.13, vel, take),
        Hit::Tambourine => perc::tambourine(0.9, vel, take),
    }
}

// ---- dusty: sampled from a worn record, twice --------------------------------------------

pub const DUSTY: Kit = Kit {
    hit: dusty,
    desk: |x, wet| {
        x.room(7.0, 0.35, 0.5, 0.2 * wet);
        x.through("tape", None, &[("speed", 7.5), ("drive", 0.6), ("wow", 0.0), ("flutter", 0.0), ("hiss", 0.0), ("age", 0.25)]);
        x.through("lofi", None, &[("rate", 22_000.0), ("bits", 11.0), ("compand", 0.2), ("jitter", 0.0), ("anti-alias", 0.45), ("smooth", 0.35)]);
        x.filter(Filter::Low, 10_500.0, 0.7);
        x.width(0.5);
    },
    tail: 0.3,
};

const DUSTY_HAT: Cymbal = Cymbal {
    id: 301,
    count: 300,
    spectrum: &[(400.0, -30.0), (1200.0, -20.0), (2800.0, -9.0), (4500.0, -2.0), (6500.0, 0.0), (8500.0, -3.0), (12_000.0, -12.0), (16_000.0, -26.0)],
    decay: (0.06, 0.065),
    bloom: 0.0,
    stick: 0.4,
    ping: &[(3720.0, 0.1, 0.03)],
    noise: 0.35,
};

fn dusty(h: Hit, vel: f32, take: u64) -> Stereo {
    let muffled = |c: &Cymbal, low: f32, high: f32| Cymbal { id: 303, decay: (low, high), ..*c };
    match h {
        Hit::Kick => kick(&Kick { hz: 64.0, decay: 0.34, drop: 6.0, fall: 0.03, snap: 7.0, skin: 0.45, click: 0.12, click_hz: 1900.0, thud: 0.5, drive: 7.0, punch: 0.45 }, vel, take),
        Hit::Snare => snare(&Snare { hz: 205.0, ring: 0.2, open: 0.45, bend: 1.5, wires: 1.9, wire_decay: 0.2, wire_hz: 2900.0, crack: 0.45, drive: 7.0, body: 0.9 }, vel, take),
        Hit::Rim => block(&[(1190.0, 1.0, 0.04), (1900.0, 0.4, 0.02), (560.0, 0.7, 0.06)], 0.4, 2000.0, vel, take),
        Hit::Clap => clap(&Clap { hands: 5, spread: 0.028, human: 0.9, hz: 950.0, tail: 0.11, tail_level: 0.4 }, vel, take),
        Hit::Closed => cymbal(&DUSTY_HAT, vel, take),
        Hit::Pedal => cymbal(&pedalled(&DUSTY_HAT), vel, take),
        Hit::Open => cymbal(&opened(&DUSTY_HAT, 0.5, 0.45), vel, take),
        Hit::Ride => cymbal(&muffled(&TIGHT_RIDE, 1.4, 0.7), vel, take),
        Hit::Bell => cymbal(&bell(&muffled(&TIGHT_RIDE, 1.1, 0.5), &[(980.0, 0.9, 0.9), (1660.0, 0.8, 0.7), (2590.0, 0.6, 0.5)]), vel, take),
        Hit::Crash => cymbal(&muffled(&TIGHT_CRASH, 1.6, 0.8), vel, take),
        Hit::Tom(i) => skin(&toms(92.0, i, Skin { decay: 0.4, open: 0.35, drive: 7.0, hit_hz: 1800.0, ..TOM }), vel, take),
        Hit::Cowbell => perc::cowbell(0.94, 0.16, vel, take),
        Hit::Shaker => perc::shaker(4800.0, 0.1, vel, take),
        Hit::Tambourine => perc::tambourine(0.8, vel, take),
    }
}

// ---- eight: a warm analog box ------------------------------------------------------------

pub const EIGHT: Kit = Kit { hit: eight, desk: |_, _| {}, tail: 0.0 };

/// Filtered squares under an envelope: every metal sound of the box.
fn tin(seconds: f32, tune: f32, bands: [(f32, f32); 2], low: f32, take: u64, env: impl Fn(f32) -> f32) -> Stereo {
    let src = squares(frames(seconds), tune, take);
    let mut x = vec![0.0; src.len()];
    for (hz, level) in bands {
        let mut b = src.clone();
        filter(&mut b, Filter::Band, hz, 1.6);
        add(&mut x, &b, level);
    }
    filter(&mut x, Filter::High, low, 0.8);
    filter(&mut x, Filter::High, low * 0.8, 0.8);
    warm(&mut x, 6.0);
    shape(&mut x, env);
    Stereo::mono(x)
}

fn eight(h: Hit, vel: f32, take: u64) -> Stereo {
    let bright = 0.6 + 0.4 * vel;
    let hat = |t60: f32| {
        let mut x = tin(t60 * 1.1, 1.0, [(7200.0 * bright, 1.0), (10_400.0, 0.9 * vel)], 6200.0 * bright, take, |t| rise(t, 0.0003) * ring(t, t60));
        x.filter(Filter::HighShelf(-6.0 * (1.0 - vel)), 8000.0, 0.7);
        x
    };
    match h {
        Hit::Kick => {
            // A resonator pinged by a pulse: pure, long, hardly any click.
            let k = Kick { hz: 46.0, drop: 5.0, fall: 0.012, snap: 13.0, decay: 1.7, punch: 0.25, skin: 0.0, click: 0.09, click_hz: 1500.0, thud: 0.0, drive: 5.0 };
            kick(&k, vel, take)
        }
        Hit::Snare => {
            let n = frames(0.32);
            let mut x = bent(&[Mode::new(178.0, 0.62, 0.2), Mode::new(331.0, 0.4 * bright, 0.13)], n, |t| 1.0 + 0.25 * (-t / 0.004).exp());
            let mut w = white(n, take);
            filter(&mut w, Filter::High, 1500.0, 0.7);
            filter(&mut w, Filter::Bell(4.0), 5200.0, 0.6);
            filter(&mut w, Filter::Low, 6000.0 + 9000.0 * vel, 0.6);
            shape(&mut w, |t| rise(t, 0.0004) * ring(t, 0.2));
            add(&mut x, &w, 0.6 * (0.4 + 0.6 * vel));
            Stereo::mono(x)
        }
        Hit::Rim => block(&[(1690.0, 1.0, 0.022), (460.0, 0.8, 0.03)], 0.15, 2500.0, vel, take),
        Hit::Clap => clap(&Clap { hands: 4, spread: 0.033, human: 0.0, hz: 1080.0, tail: 0.28, tail_level: 0.45 }, vel, take),
        Hit::Closed => hat(0.095),
        Hit::Pedal => hat(0.15),
        Hit::Open => hat(0.75),
        Hit::Ride => tin(1.5, 1.13, [(3600.0, 0.55), (8200.0, 1.0)], 2600.0, take, |t| rise(t, 0.0003) * (0.6 * ring(t, 0.3) + 0.4 * ring(t, 1.3))),
        Hit::Bell => {
            let mut x = tin(0.9, 1.13, [(3600.0, 0.5), (7600.0, 0.4)], 2400.0, take, |t| ring(t, 0.5));
            let ping = [Mode::new(918.0, 0.35, 0.7), Mode::new(1377.0, 0.3, 0.6)];
            modes(&ping, &mut x);
            x
        }
        Hit::Crash => tin(2.6, 0.96, [(3300.0, 0.8), (7400.0, 1.0)], 1900.0, take, |t| rise(t, 0.0005) * (0.5 * ring(t, 0.5) + 0.5 * ring(t, 2.4))),
        Hit::Tom(i) => {
            let hz = [82.0, 122.0, 172.0][i.min(2)];
            let mut x = skin(&Skin { hz, decay: 0.55 - 0.08 * i as f32, bend: 4.0, bend_time: 0.03, open: 0.0, hit: 0.05, hit_hz: 1200.0, drive: 2.0 }, vel, take);
            // A breath of noise stands in for the room.
            let mut air = white(x.len(), take + 7);
            filter(&mut air, Filter::Low, 900.0, 0.7);
            shape(&mut air, |t| rise(t, 0.002) * ring(t, 0.3));
            x.place(&air, 0, 0.18, 0.0);
            x
        }
        Hit::Cowbell => {
            let n = frames(0.45);
            let mut x = Stereo::new(n);
            for (hz, a) in [(541.0f32, 0.6), (807.0, 0.75)] {
                let ms: Vec<Mode> = (0..14).map(|k| Mode::new(hz * (2 * k + 1) as f32, a / (2 * k + 1) as f32, 1e4)).collect();
                modes(&ms, &mut x);
            }
            x.filter(Filter::Band, 2300.0 * bright, 0.7);
            x.filter(Filter::High, 450.0, 0.8);
            x.shape(|t| rise(t, 0.0002) * (0.65 * ring(t, 0.06) + 0.35 * ring(t, 0.4)));
            x
        }
        Hit::Shaker => {
            let mut x = white(frames(0.07), take);
            filter(&mut x, Filter::High, 5200.0 * bright, 0.9);
            shape(&mut x, |t| rise(t, 0.003) * ring(t, 0.06));
            Stereo::mono(x)
        }
        Hit::Tambourine => tin(0.2, 1.6, [(8800.0, 1.0), (11_800.0, 0.8)], 7000.0, take, |t| rise(t, 0.0003) * (ring(t, 0.05) + 0.4 * ring((t - 0.028).max(0.0), 0.14) * (t > 0.028) as u8 as f32)),
    }
}

// ---- nine: built for clubs -------------------------------------------------------------------

pub const NINE: Kit = Kit {
    hit: nine,
    desk: |x, _| x.through("clipper", None, &[("drive", 3.5), ("ceiling", 0.0), ("soft", 0.6)]),
    tail: 0.0,
};

const NINE_HAT: Cymbal = Cymbal {
    id: 501,
    count: 520,
    spectrum: &[(900.0, -36.0), (3000.0, -20.0), (6000.0, -7.0), (9000.0, -1.0), (11_500.0, 0.0), (14_500.0, -2.0), (19_000.0, -10.0)],
    decay: (0.06, 0.08),
    bloom: 0.0,
    stick: 0.3,
    ping: &[],
    noise: 0.7,
};

const NINE_CRASH: Cymbal = Cymbal {
    id: 507,
    count: 900,
    spectrum: &[(420.0, -20.0), (1200.0, -12.0), (3000.0, -6.0), (6000.0, -2.0), (10_000.0, 0.0), (14_000.0, -3.0), (19_000.0, -14.0)],
    decay: (1.6, 1.5),
    bloom: 0.004,
    stick: 0.3,
    ping: &[],
    noise: 0.6,
};

/// Early digital memory: few bits, no filter to hide them.
fn six_bits(mut x: Stereo) -> Stereo {
    x = x.level();
    x.through("lofi", None, &[("rate", 30_000.0), ("bits", 6.5), ("compand", 0.9), ("jitter", 0.0), ("anti-alias", 0.8), ("smooth", 0.1)]);
    x
}

fn nine(h: Hit, vel: f32, take: u64) -> Stereo {
    match h {
        Hit::Kick => kick(&Kick { hz: 51.0, drop: 24.0, fall: 0.021, snap: 9.0, decay: 0.55, punch: 0.3, skin: 0.0, click: 0.36, click_hz: 4200.0, thud: 0.06, drive: 9.0 }, vel, take),
        Hit::Snare => {
            let n = frames(0.3);
            let mut x = bent(&[Mode::new(196.0, 0.7, 0.16), Mode::new(338.0, 0.45, 0.11)], n, |t| semitones(7.0 * vel * (-t / 0.012).exp()));
            let mut w = white(n, take);
            filter(&mut w, Filter::High, 1100.0, 0.7);
            filter(&mut w, Filter::Low, 5000.0 + 8500.0 * vel, 0.7);
            shape(&mut w, |t| 0.45 * ring(t, 0.05) + 0.55 * ring(t, 0.24));
            add(&mut x, &w, 0.9 * (0.5 + 0.5 * vel));
            warm(&mut x, 6.0);
            Stereo::mono(x)
        }
        Hit::Rim => block(&[(1150.0, 0.8, 0.03), (1730.0, 1.0, 0.02), (232.0, 0.5, 0.035)], 0.6, 3800.0, vel, take),
        Hit::Clap => clap(&Clap { hands: 4, spread: 0.03, human: 0.12, hz: 1240.0, tail: 0.2, tail_level: 0.55 }, vel, take),
        Hit::Closed => six_bits(cymbal(&NINE_HAT, vel, take)),
        Hit::Pedal => six_bits(cymbal(&pedalled(&NINE_HAT), vel, take)),
        Hit::Open => six_bits(cymbal(&opened(&NINE_HAT, 0.5, 0.6), vel, take)),
        Hit::Ride => six_bits(cymbal(&Cymbal { ping: &[(3150.0, 0.5, 0.35), (4480.0, 0.45, 0.35), (6120.0, 0.4, 0.3)], decay: (1.1, 1.0), noise: 0.15, ..NINE_CRASH }, vel, take)),
        Hit::Bell => six_bits(cymbal(&bell(&NINE_CRASH, &[(1310.0, 1.0, 0.8), (2170.0, 0.9, 0.7), (3150.0, 0.8, 0.6)]), vel, take)),
        Hit::Crash => six_bits(cymbal(&NINE_CRASH, vel, take)),
        Hit::Tom(i) => {
            let hz = [78.0, 112.0, 158.0][i.min(2)];
            skin(&Skin { hz, decay: 0.42, bend: 11.0, bend_time: 0.022, open: 0.15, hit: 0.2, hit_hz: 2600.0, drive: 6.0 }, vel, take)
        }
        Hit::Cowbell => perc::cowbell(1.12, 0.12, vel, take),
        Hit::Shaker => six_bits(perc::shaker(8800.0, 0.07, vel, take)),
        Hit::Tambourine => six_bits(perc::tambourine(1.2, vel, take)),
    }
}

// ---- break: three microphones and a hot tape ------------------------------------------------------

pub const BREAK: Kit = Kit {
    hit: funk,
    desk: |x, wet| {
        x.room(6.5, 0.5, 0.65, 0.5 * wet);
        x.through("comp", None, &[("threshold", -24.0), ("ratio", 5.0), ("attack", 0.006), ("release", 0.09), ("makeup", 9.0), ("mix", 0.8)]);
        x.through("tape", None, &[("speed", 15.0), ("drive", 0.7), ("wow", 0.0), ("flutter", 0.0), ("hiss", 0.0), ("age", 0.1)]);
        x.filter(Filter::High, 45.0, 0.7);
        x.filter(Filter::Bell(3.0), 3800.0, 0.8);
        x.filter(Filter::Low, 12_500.0, 0.7);
        x.width(0.3);
    },
    tail: 0.4,
};

const BREAK_HAT: Cymbal = Cymbal {
    id: 601,
    count: 360,
    spectrum: &[(300.0, -26.0), (1000.0, -17.0), (2500.0, -8.0), (4800.0, -1.0), (7500.0, 0.0), (10_000.0, -3.0), (13_000.0, -10.0), (17_000.0, -24.0)],
    decay: (0.085, 0.08),
    bloom: 0.0,
    stick: 0.5,
    ping: &[(3480.0, 0.08, 0.04), (5210.0, 0.06, 0.04)],
    noise: 0.3,
};

fn funk(h: Hit, vel: f32, take: u64) -> Stereo {
    match h {
        Hit::Kick => kick(&Kick { hz: 72.0, decay: 0.36, drop: 5.0, fall: 0.025, snap: 8.0, skin: 0.7, click: 0.25, click_hz: 2700.0, thud: 0.5, punch: 0.5, drive: 4.0 }, vel, take),
        Hit::Snare => snare(&Snare { hz: 234.0, ring: 0.3, open: 0.9, bend: 1.4, wires: 1.5, wire_decay: 0.25, wire_hz: 4600.0, crack: 0.7, drive: 4.0, body: 0.9 }, vel, take),
        Hit::Rim => block(&[(1620.0, 1.0, 0.045), (2700.0, 0.6, 0.03), (610.0, 0.7, 0.08)], 0.6, 3100.0, vel, take),
        Hit::Clap => clap(&Clap { hands: 7, spread: 0.03, human: 1.0, hz: 1400.0, tail: 0.1, tail_level: 0.3 }, vel, take),
        Hit::Closed => cymbal(&BREAK_HAT, vel, take),
        Hit::Pedal => cymbal(&pedalled(&BREAK_HAT), vel, take),
        Hit::Open => cymbal(&opened(&BREAK_HAT, 0.55, 0.5), vel, take),
        Hit::Ride => cymbal(&Cymbal { id: 603, decay: (1.6, 0.9), ..ROOM_RIDE }, vel, take),
        Hit::Bell => cymbal(&bell(&Cymbal { id: 603, decay: (1.4, 0.7), ..ROOM_RIDE }, &[(1240.0, 0.9, 1.0), (2040.0, 0.8, 0.8), (3300.0, 0.6, 0.6)]), vel, take),
        Hit::Crash => cymbal(&Cymbal { id: 607, decay: (1.9, 0.9), ..TIGHT_CRASH }, vel, take),
        Hit::Tom(i) => skin(&toms(98.0, i, Skin { decay: 0.55, open: 0.8, hit: 0.35, ..TOM }), vel, take),
        Hit::Cowbell => perc::cowbell(1.05, 0.2, vel, take),
        Hit::Shaker => perc::shaker(6200.0, 0.1, vel, take),
        Hit::Tambourine => perc::tambourine(1.05, vel, take),
    }
}

// ---- metal: all attack ----------------------------------------------------------------------------------

pub const METAL: Kit = Kit {
    hit: metal,
    desk: |x, wet| {
        let mut gate = x.clone();
        gate.through("nonlin", None, &[("length", 0.28), ("shape", 0.35), ("mix", 1.0), ("low cut", 160.0), ("high cut", 9500.0)]);
        x.add(&gate, 0, 0.45 * wet);
        x.filter(Filter::Bell(-5.0), 420.0, 0.8);
        x.filter(Filter::Bell(3.0), 5200.0, 0.8);
        x.through("clipper", None, &[("drive", 4.0), ("ceiling", 0.0), ("soft", 0.35)]);
    },
    tail: 0.35,
};

const METAL_CRASH: Cymbal = Cymbal {
    id: 707,
    count: 1000,
    spectrum: &[(260.0, -14.0), (700.0, -5.0), (1600.0, -2.0), (3200.0, 0.0), (6000.0, -1.0), (10_000.0, -2.0), (15_000.0, -8.0), (19_500.0, -18.0)],
    decay: (2.6, 1.6),
    bloom: 0.012,
    stick: 0.5,
    ping: &[],
    noise: 0.35,
};

fn metal(h: Hit, vel: f32, take: u64) -> Stereo {
    match h {
        Hit::Kick => kick(&Kick { hz: 54.0, decay: 0.38, drop: 13.0, fall: 0.012, snap: 18.0, skin: 0.15, click: 0.85, click_hz: 5200.0, thud: 0.1, punch: 0.62, drive: 6.0 }, vel, take),
        Hit::Snare => snare(&Snare { hz: 188.0, ring: 0.3, open: 0.6, bend: 3.0, body: 1.15, wires: 1.5, wire_decay: 0.27, wire_hz: 5200.0, crack: 1.4, drive: 7.0 }, vel, take),
        Hit::Rim => block(&[(1930.0, 1.0, 0.03), (2890.0, 0.6, 0.02), (930.0, 0.4, 0.05)], 0.8, 4000.0, vel, take),
        Hit::Clap => clap(&Clap { hands: 8, spread: 0.02, human: 0.7, hz: 1500.0, tail: 0.12, tail_level: 0.4 }, vel, take),
        Hit::Closed => cymbal(&Cymbal { id: 701, decay: (0.09, 0.1), stick: 0.8, ..TIGHT_HAT }, vel, take),
        Hit::Pedal => cymbal(&pedalled(&Cymbal { id: 701, ..TIGHT_HAT }), vel, take),
        Hit::Open => cymbal(&opened(&Cymbal { id: 701, stick: 0.6, ..ROOM_HAT }, 0.9, 1.1), vel, take),
        Hit::Ride => cymbal(&Cymbal { id: 703, stick: 0.8, ping: &[(3420.0, 0.5, 0.5), (4830.0, 0.45, 0.45), (6420.0, 0.35, 0.35)], ..TIGHT_RIDE }, vel, take),
        Hit::Bell => cymbal(&bell(&Cymbal { id: 703, ..TIGHT_RIDE }, &[(1470.0, 1.0, 1.3), (2380.0, 1.0, 1.0), (3420.0, 0.8, 0.8), (4830.0, 0.5, 0.6)]), vel, take),
        Hit::Crash => cymbal(&METAL_CRASH, vel, take),
        Hit::Tom(i) => skin(&toms(70.0, i, Skin { hz: 70.0, decay: 0.6, bend: 4.0, bend_time: 0.03, open: 0.35, hit: 0.8, hit_hz: 4500.0, drive: 5.0 }), vel, take),
        Hit::Cowbell => perc::cowbell(1.2, 0.25, vel, take),
        Hit::Shaker => perc::shaker(8000.0, 0.08, vel, take),
        Hit::Tambourine => perc::tambourine(1.15, vel, take),
    }
}

// ---- glitch: no drum was harmed ------------------------------------------------------------------------------

pub const GLITCH: Kit = Kit { hit: glitch, desk: |_, _| {}, tail: 0.0 };

/// A sine modulating a sine, both free to sweep: zaps, blips, broken modems.
fn zap(seconds: f32, hz: impl Fn(f32) -> f32, ratio: f32, index: impl Fn(f32) -> f32) -> Vec<f32> {
    let (mut p, mut q) = (0.0f64, 0.0f64);
    fill(frames(seconds), |t| {
        let f = hz(t) as f64 / SR as f64;
        p = (p + f).fract();
        q = (q + f * ratio as f64).fract();
        innards_dsp::math::sin2pi(p as f32 + index(t) * innards_dsp::math::sin2pi(q as f32))
    })
}

/// Random values held for `hold` frames: the sound of a wrong pointer.
fn data(seconds: f32, hold: usize, take: u64) -> Vec<f32> {
    let w = white(frames(seconds) / hold + 1, take);
    (0..frames(seconds)).map(|i| (w[i / hold] * 4.0).round() / 4.0).collect()
}

fn crushed(x: Vec<f32>, rate: f32, bits: f32) -> Stereo {
    let mut x = Stereo::mono(x).level();
    x.through("lofi", None, &[("rate", rate), ("bits", bits), ("compand", 0.0), ("jitter", 0.0), ("anti-alias", 0.0), ("smooth", 0.0)]);
    x
}

fn glitch(h: Hit, vel: f32, take: u64) -> Stereo {
    let edge = 0.4 + 0.6 * vel;
    match h {
        Hit::Kick => {
            let mut x = zap(0.26, |t| 47.0 + 400.0 * edge * (-t / 0.009).exp(), 2.0, |t| 0.35 * edge * ring(t, 0.05));
            shape(&mut x, |t| ring(t, 0.24));
            let mut d = data(0.012, 5, take);
            shape(&mut d, |t| ring(t, 0.012));
            add(&mut x, &d, 0.35 * vel);
            crushed(x, 26_000.0, 9.0)
        }
        Hit::Snare => {
            let mut x = data(0.13, 3, take);
            filter(&mut x, Filter::Bell(8.0), 2600.0 + 60.0 * take as f32, 3.0);
            shape(&mut x, |t| if (t * 95.0).fract() < 0.72 { ring(t, 0.12) } else { 0.0 });
            let mut b = zap(0.13, |t| 205.0 + 500.0 * edge * (-t / 0.004).exp(), 1.41, |t| 0.5 * edge * ring(t, 0.03));
            shape(&mut b, |t| ring(t, 0.09));
            add(&mut b, &x, 0.5 * edge);
            crushed(b, 32_000.0, 7.0)
        }
        Hit::Rim => {
            let mut x = zap(0.03, |_| 2600.0, 1.5, |_| 0.2);
            shape(&mut x, |t| ring(t, 0.022));
            Stereo::mono(x)
        }
        Hit::Clap => {
            // One splinter of noise, stuttering ever faster.
            let mut x = data(0.16, 2, take);
            filter(&mut x, Filter::Band, 1900.0, 0.8);
            let starts = [0.0, 0.026, 0.046, 0.061, 0.072, 0.08];
            shape(&mut x, |t| {
                let s = starts.iter().rev().find(|s| t >= **s).copied().unwrap_or(0.0);
                ring(t - s, if s >= 0.08 { 0.07 } else { 0.014 })
            });
            Stereo::mono(x)
        }
        Hit::Closed => {
            let mut x = white(frames(0.03), take);
            filter(&mut x, Filter::High, 8200.0 * edge.sqrt(), 1.2);
            shape(&mut x, |t| ring(t, 0.02));
            add(&mut x, &data(0.03, 2, take).iter().enumerate().map(|(i, v)| v * ring(at(i), 0.008)).collect::<Vec<_>>(), 0.25 * vel);
            Stereo::mono(x)
        }
        Hit::Pedal => {
            let mut x = zap(0.04, |t| 9000.0 - 60_000.0 * t, 1.31, |_| 0.3);
            shape(&mut x, |t| ring(t, 0.03));
            Stereo::mono(x)
        }
        Hit::Open => {
            let mut x = white(frames(0.3), take);
            filter(&mut x, Filter::High, 6500.0, 1.0);
            shape(&mut x, |t| if (t * 62.0).fract() < 0.55 { ring(t, 0.3) } else { 0.12 * ring(t, 0.3) });
            crushed(x, 24_000.0, 6.0)
        }
        Hit::Ride => {
            let mut x = zap(0.5, |_| 3140.0, 1.732, |t| 0.6 * edge * ring(t, 0.4));
            shape(&mut x, |t| ring(t, 0.45) * (0.6 + 0.4 * (t * 48.0).fract()));
            Stereo::mono(x)
        }
        Hit::Bell => {
            let mut x = zap(0.7, |_| 1568.0, 3.51, |t| 0.35 * edge * ring(t, 0.3));
            shape(&mut x, |t| ring(t, 0.65));
            crushed(x, 38_000.0, 10.0)
        }
        Hit::Crash => {
            let mut x = zap(1.1, |t| 5200.0 * (0.3 + 0.7 * ring(t, 2.0)), 1.618, |t| 2.5 * ring(t, 1.6));
            shape(&mut x, |t| ring(t, 1.0) * if (t * 23.0).fract() < 0.8 { 1.0 } else { 0.3 });
            crushed(x, 30_000.0, 6.0)
        }
        Hit::Tom(i) => {
            let hz = [98.0, 147.0, 220.0][i.min(2)];
            let mut x = zap(0.22, |t| hz * (1.0 + 2.5 * (-t / 0.012).exp()), 0.5, |t| 0.3 * edge * ring(t, 0.15));
            shape(&mut x, |t| ring(t, 0.2));
            crushed(x, 20_000.0, 8.0)
        }
        Hit::Cowbell => {
            let mut x = zap(0.12, |_| 880.0, 1.498, |t| 0.7 * edge * ring(t, 0.1));
            shape(&mut x, |t| ring(t, 0.1).max(0.35 * ring((t - 0.05).max(0.0), 0.06) * (t > 0.05) as u8 as f32));
            crushed(x, 22_000.0, 8.0)
        }
        Hit::Shaker => {
            let mut x = data(0.045, 1, take);
            filter(&mut x, Filter::Band, 9500.0, 2.0);
            shape(&mut x, |t| if (t * 260.0).fract() < 0.4 { ring(t, 0.05) } else { 0.0 });
            Stereo::mono(x)
        }
        Hit::Tambourine => {
            // A short message in a protocol nobody remembers.
            let bits = data(0.1, 240, take);
            let mut x = zap(0.1, |_| 4200.0, 0.5, |_| 0.0);
            for (v, b) in x.iter_mut().zip(&bits) {
                *v *= if *b > 0.0 { 1.0 } else { 0.1 };
            }
            shape(&mut x, |t| ring(t, 0.12));
            crushed(x, 28_000.0, 7.0)
        }
    }
}
