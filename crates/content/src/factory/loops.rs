//! Loops that ask to be cut up. Exactly as long as their bars, with a slice
//! mark on every hit, and the end rings into the beginning.

use std::collections::HashMap;

use innards_dsp::{Rng, Sample};

use super::Recipe;
use super::kits::*;
use super::offline::*;
use super::section::Section;
use super::{perc, tones};

/// One lane of a pattern. Sixteen characters per bar: `X` accent, `x` normal,
/// `o` softer, `-` ghost, `r` a drag of two ghosts, `.` nothing.
pub struct Lane {
    pub hit: Hit,
    pub steps: &'static str,
    pub gain_db: f32,
    /// Milliseconds this lane sits behind (+) or ahead (−) of the grid.
    pub lean: f32,
}

const fn lane(hit: Hit, gain_db: f32, lean: f32, steps: &'static str) -> Lane {
    Lane { hit, steps, gain_db, lean }
}

pub struct Groove {
    pub kit: &'static Kit,
    /// Must divide the bar into whole frames.
    pub bpm: f32,
    pub bars: usize,
    /// How much later every second sixteenth comes: 0 straight, 1 a triplet.
    pub swing: f32,
    /// Spread of the drummer's timing, milliseconds.
    pub loose: f32,
    pub lanes: &'static [Lane],
    /// After the kit's own desk.
    pub master: fn(&mut Stereo),
    pub seed: u64,
}

struct Stroke {
    at: usize,
    hit: Hit,
    vel: f32,
    gain: f32,
}

/// Frames of one sixteenth: must be exact, or the loop would drift.
fn sixteenth(bpm: f32) -> usize {
    let exact = 60.0 / bpm as f64 * SR as f64 / 4.0;
    assert!(exact.fract() == 0.0, "{bpm} bpm doesn't fit whole frames");
    exact as usize
}

/// The first of each bunch of hits, at least `gap` seconds apart.
fn marks(mut at: Vec<usize>, end: usize, gap: f32) -> Vec<usize> {
    at.push(0);
    at.sort_unstable();
    let mut out: Vec<usize> = Vec::new();
    for a in at.into_iter().filter(|a| a + frames(0.03) < end) {
        if out.last().is_none_or(|l| a >= l + frames(gap)) {
            out.push(a);
        }
    }
    out
}

impl Groove {
    fn strokes(&self) -> Vec<Stroke> {
        let (six, mut rng) = (sixteenth(self.bpm), Rng::new(self.seed));
        let end = six * 16 * self.bars;
        let mut out = Vec::new();
        for l in self.lanes {
            let steps: Vec<char> = l.steps.chars().filter(|c| !c.is_whitespace() && *c != '|').collect();
            assert!(steps.len() == 16 || steps.len() == 16 * self.bars, "{:?}: {} steps", l.hit, steps.len());
            for i in 0..16 * self.bars {
                let vel = match steps[i % steps.len()] {
                    'X' => 1.0,
                    'x' => 0.82,
                    'o' => 0.6,
                    '-' | 'r' => 0.32,
                    _ => continue,
                };
                let drags = if steps[i % steps.len()] == 'r' { 2 } else { 1 };
                for d in 0..drags {
                    let late = if i % 2 == 1 { self.swing * six as f32 / 3.0 } else { 0.0 };
                    let push = (l.lean + self.loose * (rng.unit() + rng.unit() - 1.0)) * SR / 1000.0;
                    let at = (i * six + d * six / 2) as f32 + late + if i == 0 { 0.0 } else { push };
                    // Hands are never twice the same.
                    let vel = (vel * (1.0 + 0.09 * rng.bipolar())).clamp(0.1, 1.0);
                    out.push(Stroke { at: (at.max(0.0) as usize).min(end - 1), hit: l.hit, vel, gain: gain(l.gain_db) });
                }
            }
        }
        out.sort_by_key(|s| s.at);
        out
    }

    pub fn render(&self, name: &str) -> Sample {
        let n = sixteenth(self.bpm) * 16 * self.bars;
        let strokes = self.strokes();
        let metal = |h: Hit| matches!(h, Hit::Closed | Hit::Pedal | Hit::Open);
        // A handful of takes of every stroke is enough to sound alive.
        let mut takes: HashMap<(String, u32, usize), Stereo> = HashMap::new();
        let mut x = Stereo::new(2 * n);
        for (i, s) in strokes.iter().enumerate() {
            let level = (s.vel * 5.0).round();
            let key = (format!("{:?}", s.hit), level as u32, i % 2);
            let one = takes.entry(key).or_insert_with_key(|k| (self.kit.hit)(s.hit, level / 5.0, self.seed * 31 + k.2 as u64).level());
            let mut one = one.clone();
            if metal(s.hit) {
                // The foot or the next stroke closes the hats.
                let next = (1..=strokes.len()).map(|k| (&strokes[(i + k) % strokes.len()], (i + k) / strokes.len() * n));
                if let Some(cut) = next.filter(|(o, _)| metal(o.hit)).map(|(o, wrap)| o.at + wrap - s.at).find(|d| *d > 0) {
                    let fade = frames(0.006);
                    one.resize(one.len().min(cut + fade));
                    let len = one.len();
                    if len == cut + fade {
                        one.shape(|t| (1.0 - (t - at(cut)).max(0.0) / at(fade)).max(0.0));
                    }
                }
            }
            let g = s.gain * s.vel.powf(1.4);
            x.add(&one, s.at, g);
            x.add(&one, s.at + n, g);
        }
        (self.kit.desk)(&mut x, 0.7);
        (self.master)(&mut x);
        // Strokes too soft to hear on their own don't deserve a pad.
        let heard = strokes.iter().filter(|s| s.gain * s.vel.powf(1.4) > 0.12).map(|s| s.at);
        looped(name, x, n, self.bpm, marks(heard.collect(), n, 0.025))
    }
}

/// Keep the second time round, in which the tail of the first is ringing.
fn looped(name: &str, mut x: Stereo, n: usize, bpm: f32, slices: Vec<usize>) -> Sample {
    x.filter(Filter::High, 22.0, 0.7);
    let blend = frames(0.004);
    x.each(|c| {
        // Wow and compressors never repeat exactly: lead the last moment into
        // what came just before the part that is kept.
        for i in 0..blend {
            let g = (i + 1) as f32 / blend as f32;
            let (end, start) = (2 * n - blend + i, n - blend + i);
            c[end] += (c[start] - c[end]) * g;
        }
        c.drain(..n);
        c.truncate(n);
    });
    let mut s = balanced_loop(sample(name, x));
    s.bpm = Some(bpm);
    s.slices = slices;
    s
}

fn balanced_loop(s: Sample) -> Sample {
    matched(s, -9.5)
}

fn as_is(_: &mut Stereo) {}

use Hit::*;

const CELLAR: Groove = Groove {
    kit: &DUSTY,
    bpm: 90.0,
    bars: 2,
    swing: 0.55,
    loose: 5.0,
    lanes: &[
        lane(Kick, 0.0, 0.0, "X.....x...x.....|X..x......x...o."),
        lane(Snare, -1.0, 7.0, "....X..-.-..X..-|....X..-.r..X.-."),
        lane(Closed, -9.0, -2.0, "x.o.x.o.x.o.x.o.|x.o.x.oox.o.x..."),
        lane(Open, -10.0, 0.0, "................|..............x."),
    ],
    master: |x| x.each(|c| warm(c, 5.0)),
    seed: 901,
};

const BRICKWORK: Groove = Groove {
    kit: &BREAK,
    bpm: 96.0,
    bars: 2,
    swing: 0.18,
    loose: 4.0,
    lanes: &[
        lane(Kick, 0.0, 0.0, "X.x.......x..x..|X.x.......xx...."),
        lane(Snare, -1.0, 3.0, "....X--.-x-.X--x|....X--.-x-.X-r."),
        lane(Closed, -9.0, -2.0, "X.x.X.x.X.x.X.x.|X.x.X.x.X.x.X..."),
        lane(Open, -10.0, 0.0, "................|..............X."),
    ],
    master: as_is,
    seed: 961,
};

const NIGHT_BUS: Groove = Groove {
    kit: &DUSTY,
    bpm: 80.0,
    bars: 2,
    swing: 0.85,
    loose: 7.0,
    lanes: &[
        lane(Kick, 0.0, 0.0, "X......o..x.....|X.....x..ox....."),
        lane(Rim, -3.0, 11.0, "....x.......x...|....x.......x..-"),
        lane(Snare, -9.0, 9.0, "......-....-....|......-..-....-."),
        lane(Closed, -10.0, 2.0, "x-o-x-o-x-o-x-o-|x-o-x-o-x-oox-o-"),
        lane(Shaker, -15.0, -3.0, "o.x.o.x.o.x.o.x."),
    ],
    master: |x| {
        x.through("vinyl", None, &[("crackle", 0.3), ("scratch", 0.0), ("noise", 0.2), ("rumble", 0.05), ("warp", 0.0), ("wear", 0.3)]);
        x.each(|c| warm(c, 4.0));
    },
    seed: 801,
};

const RUNAWAY: Groove = Groove {
    kit: &BREAK,
    bpm: 160.0,
    bars: 2,
    swing: 0.12,
    loose: 2.5,
    lanes: &[
        lane(Kick, 0.0, 0.0, "X.x.......xx....|X.x.......x....."),
        lane(Snare, 0.0, 1.0, "....X..x-x..X..x|-x..X..x-xr...X."),
        lane(Ride, -11.0, -1.0, "X.x.X.x.X.x.X.x."),
        lane(Pedal, -14.0, 0.0, "....x.......x..."),
        lane(Crash, -12.0, 0.0, "................|..........x....."),
    ],
    master: |x| {
        x.filter(Filter::HighShelf(3.0), 6000.0, 0.7);
        x.through("clipper", None, &[("drive", 4.0), ("ceiling", 0.0), ("soft", 0.6)]);
    },
    seed: 1601,
};

const WAREHOUSE: Groove = Groove {
    kit: &NINE,
    bpm: 125.0,
    bars: 2,
    swing: 0.3,
    loose: 0.8,
    lanes: &[
        lane(Kick, 0.0, 0.0, "X...X...X...X...|X...X...X...X..o"),
        lane(Clap, -5.0, 0.0, "....X.......X..."),
        lane(Snare, -13.0, 0.0, ".......-.-......|.......-.-....-."),
        lane(Closed, -12.0, 0.0, "x-.xx-.xx-.xx-.x"),
        lane(Open, -10.0, 0.0, "..X...X...X...X."),
        lane(Shaker, -17.0, 0.0, "oxoxoxoxoxoxoxox"),
    ],
    master: |x| x.through("glue", None, &[("threshold", -16.0), ("ratio", 4.0), ("attack", 0.01), ("release", 0.1), ("makeup", 3.0)]),
    seed: 1251,
};

const ARENA: Groove = Groove {
    kit: &ROOM,
    bpm: 100.0,
    bars: 2,
    swing: 0.0,
    loose: 4.0,
    lanes: &[
        lane(Kick, 0.0, 0.0, "X......xX.x.....|X......xX.x....."),
        lane(Snare, 0.0, 6.0, "....X.......X...|....X..-....X..."),
        lane(Closed, -11.0, 0.0, "X.x.X.x.X.x.X.x.|X.x.X.x.X.x....."),
        lane(Tom(2), -4.0, 0.0, "................|............xx.."),
        lane(Tom(0), -3.0, 0.0, "................|..............XX"),
    ],
    master: as_is,
    seed: 1001,
};

const POCKET: Groove = Groove {
    kit: &TIGHT,
    bpm: 120.0,
    bars: 2,
    swing: 0.1,
    loose: 2.5,
    lanes: &[
        lane(Kick, 0.0, 0.0, "X..x..x.x..x....|X..x..x...xx...."),
        lane(Snare, -1.0, 2.0, "....X..-.-..X..-|-...X..-.-..X.-x"),
        lane(Closed, -10.0, 0.0, "xoXoxoXoxoXoxoXo|xoXoxoXoxoXoxoX."),
        lane(Open, -11.0, 0.0, "................|...............x"),
        lane(Tambourine, -15.0, 2.0, "....x.......x..."),
    ],
    master: |x| x.through("glue", None, &[("threshold", -18.0), ("ratio", 4.0), ("attack", 0.008), ("release", 0.1), ("makeup", 4.0)]),
    seed: 1201,
};

const HALF_MOON: Groove = Groove {
    kit: &EIGHT,
    bpm: 75.0,
    bars: 2,
    swing: 0.0,
    loose: 0.0,
    lanes: &[
        lane(Kick, 0.0, 0.0, "X.....x....x....|X..x......x....."),
        lane(Clap, -4.0, 0.0, "........X.......|........X......."),
        lane(Snare, -7.0, 0.0, "........x.......|........x.....-x"),
        lane(Closed, -10.0, 0.0, "x.x.x.xrx.x.xrx.|x.xrx.x.x.xxrrx."),
        lane(Open, -12.0, 0.0, "................|......x........."),
        lane(Rim, -9.0, 0.0, "...x..........x.|.....x.........."),
    ],
    master: as_is,
    seed: 751,
};

const CARNIVAL: Groove = Groove {
    kit: &perc::STREET,
    bpm: 120.0,
    bars: 2,
    swing: 0.22,
    loose: 3.5,
    lanes: &[
        lane(Tom(6), 0.0, 0.0, "....X.......X...|....X.......X.x."),
        lane(Tom(7), -4.0, 0.0, "x.......x......."),
        lane(Ride, -8.0, 0.0, "x.x..x..x..x....|x.x..x...x..x..."),
        lane(Bell, -8.0, 0.0, "....x...........|......x........x"),
        lane(Tambourine, -10.0, 0.0, "XooxXooxXooxXoox"),
        lane(Snare, -7.0, 0.0, "x..x..x...x.x..."),
    ],
    master: |x| x.each(|c| warm(c, 3.0)),
    seed: 1202,
};

const PLAZA: Groove = Groove {
    kit: &perc::STREET,
    bpm: 100.0,
    bars: 2,
    swing: 0.12,
    loose: 4.0,
    lanes: &[
        lane(Tom(0), -1.0, 0.0, "......xx......xx|......xx....x.xx"),
        lane(Tom(1), -2.0, 0.0, "............x...|..........x....."),
        lane(Tom(2), -3.0, 0.0, "....X.......X...|....X..........."),
        lane(Tom(5), -8.0, 0.0, "x.o...o.x.o.....|x.o...o.x......."),
        lane(Tom(4), -5.0, 0.0, "X-o-X-oxX-o-X-o-"),
        lane(Rim, -9.0, 0.0, "x.....x.....x...|....x...x......."),
        lane(Closed, -13.0, 0.0, "x.oox.oox.oox.oo"),
    ],
    master: as_is,
    seed: 1002,
};

const SWAY: Groove = Groove {
    kit: &perc::STREET,
    bpm: 96.0,
    bars: 2,
    swing: 0.35,
    loose: 3.0,
    lanes: &[lane(Closed, 0.0, 0.0, "x-o-X-o-x-o-X-oo|x-o-X-o-x-o-Xoxo"), lane(Pedal, -9.0, 5.0, "....x.......x...")],
    master: as_is,
    seed: 962,
};

const STEADY: Groove = Groove {
    kit: &perc::STREET,
    bpm: 120.0,
    bars: 1,
    swing: 0.15,
    loose: 1.5,
    lanes: &[lane(Closed, 0.0, 0.0, "xoXoxoXoxoXoxoXo"), lane(Tambourine, -8.0, 0.0, "..x...x...x...x.")],
    master: as_is,
    seed: 1203,
};

// ---- melodic loops -----------------------------------------------------------------------

/// (start in beats, length in beats, note, velocity)
type Event = (f32, f32, f32, f32);

/// Play a phrase twice through `desk` and keep the second time.
fn phrase(name: &str, bpm: f32, bars: usize, events: &[Event], play: impl Fn(f32, f32, f32, u64) -> Stereo, desk: impl Fn(&mut Stereo)) -> Sample {
    let six = sixteenth(bpm);
    let n = six * 16 * bars;
    let mut x = Stereo::new(2 * n);
    let mut starts = Vec::new();
    for (i, (at, len, note, vel)) in events.iter().enumerate() {
        let from = (at * 4.0 * six as f32).round() as usize;
        let one = play(*note, len * 60.0 / bpm, *vel, i as u64 + 1);
        for pass in 0..2 {
            x.add(&one, from + pass * n, vel.powf(1.3));
        }
        starts.push(from);
    }
    let mut x = x.level();
    desk(&mut x);
    let mut s = looped(name, x, n, bpm, marks(starts, n, 0.09));
    s.root = 60.0;
    s
}

/// Several notes at once, rolled a little from the bottom.
fn chords(list: &[(f32, f32, &[f32], f32)], roll: f32) -> Vec<Event> {
    list.iter()
        .flat_map(|(at, len, notes, vel)| {
            notes.iter().enumerate().map(move |(i, k)| (at + roll * i as f32, *len, *k, vel * (1.0 - 0.05 * i as f32)))
        })
        .collect()
}

fn damped(mut x: Stereo, seconds: f32, fall: f32) -> Stereo {
    x.shape(|t| 1.0 - rise((t - seconds).max(0.0), fall));
    x
}

fn old_record(x: &mut Stereo) {
    x.through("tape", None, &[("speed", 7.5), ("drive", 0.6), ("wow", 0.35), ("flutter", 0.25), ("hiss", 0.25), ("age", 0.3)]);
    x.through("vinyl", None, &[("crackle", 0.4), ("scratch", 0.1), ("noise", 0.25), ("rumble", 0.1), ("warp", 0.2), ("wear", 0.35)]);
    x.through("lofi", None, &[("rate", 24_000.0), ("bits", 12.0), ("compand", 0.1), ("anti-alias", 0.7), ("smooth", 0.5)]);
}

fn rain_keys(name: &str) -> Sample {
    let ev = chords(
        &[
            (0.0, 1.6, &[41.0, 56.0, 60.0, 63.0, 67.0], 0.8),
            (1.75, 0.6, &[60.0, 63.0, 68.0], 0.5),
            (2.5, 1.4, &[46.0, 56.0, 61.0, 65.0, 72.0], 0.75),
            (4.0, 1.7, &[39.0, 55.0, 58.0, 62.0, 65.0], 0.8),
            (5.75, 0.5, &[62.0, 65.0, 70.0], 0.45),
            (6.5, 1.0, &[44.0, 55.0, 60.0, 63.0, 70.0], 0.75),
            (7.5, 0.45, &[48.0, 58.0, 64.0, 68.0], 0.6),
        ],
        0.02,
    );
    phrase(
        name,
        80.0,
        2,
        &ev,
        |k, len, v, s| damped(tones::keys_note(k, len + 0.5, v, s), len, 0.06),
        |x| {
            x.through("tremolo", None, &[("rate", 2.6666), ("depth", 0.25), ("phase", 1.0)]);
            x.each(|c| warm(c, 6.0));
            old_record(x);
        },
    )
}

fn felt_letters(name: &str) -> Sample {
    let line = [
        (0.0, 1.0, 45.0, 0.6), (0.0, 1.0, 64.0, 0.6), (0.5, 0.5, 60.0, 0.45), (1.0, 1.0, 71.0, 0.7), (1.5, 0.5, 64.0, 0.4), (2.0, 1.0, 69.0, 0.6), (2.75, 0.5, 67.0, 0.45), (3.0, 1.0, 64.0, 0.5), (3.5, 0.5, 60.0, 0.4),
        (4.0, 1.0, 41.0, 0.6), (4.0, 1.0, 69.0, 0.65), (4.5, 0.5, 60.0, 0.4), (5.0, 1.0, 72.0, 0.7), (5.5, 0.5, 64.0, 0.4), (6.0, 1.0, 43.0, 0.55), (6.0, 1.0, 71.0, 0.6), (6.75, 0.5, 69.0, 0.5), (7.0, 1.0, 62.0, 0.5), (7.5, 0.5, 59.0, 0.4),
    ];
    phrase(
        name,
        90.0,
        2,
        &line,
        |k, len, v, s| {
            let n = frames(len + 1.6);
            let (hz, trig) = ([innards_dsp::math::note_to_hz(k)], strike(n));
            let ports: [(&str, &[f32]); 6] = [("hz", &hz), ("trig", &trig), ("velocity", &[v]), ("hardness", &[0.2]), ("knock", &[0.7]), ("decay", &[6.0])];
            let mut o = play("piano", &Default::default(), n, s, &ports);
            damped(Stereo { r: o.swap_remove(1), l: o.swap_remove(0) }, len, 0.35)
        },
        |x| {
            x.filter(Filter::Low, 6500.0, 0.6);
            x.through("tape", None, &[("speed", 7.5), ("drive", 0.4), ("wow", 0.25), ("flutter", 0.15), ("hiss", 0.2)]);
            x.through("room", None, &[("size", 5.0), ("decay", 0.6), ("mix", 0.22)]);
        },
    )
}

fn glasshouse(name: &str) -> Sample {
    let notes = [62.0, 69.0, 74.0, 78.0, 73.0, 69.0, 66.0, 69.0, 59.0, 66.0, 71.0, 78.0, 74.0, 71.0, 66.0, 62.0];
    let line: Vec<Event> = (0..32)
        .filter(|i| i % 8 != 5)
        .map(|i| (i as f32 * 0.25, 0.25, notes[(i / 2 % 16) ^ ((i & 1) * 2)] + if i % 7 == 6 { 12.0 } else { 0.0 }, if i % 4 == 0 { 0.8 } else { 0.45 + 0.1 * (i % 3) as f32 }))
        .collect();
    phrase(
        name,
        120.0,
        2,
        &line,
        |k, _, v, s| {
            let n = frames(0.9);
            let (hz, trig) = ([innards_dsp::math::note_to_hz(k)], strike(n));
            let ports: [(&str, &[f32]); 6] = [("hz", &hz), ("trig", &trig), ("velocity", &[v]), ("model", &[1.0]), ("decay", &[0.8]), ("hardness", &[0.5])];
            let mut o = play("modal", &Default::default(), n, s, &ports);
            Stereo { r: o.swap_remove(1), l: o.swap_remove(0) }
        },
        |x| {
            x.through("echo", None, &[("time l", 0.375), ("time r", 0.25), ("feedback", 0.35), ("mix", 0.25)]);
            x.through("plate", None, &[("decay", 1.6), ("mix", 0.2)]);
        },
    )
}

fn sunday_stabs(name: &str) -> Sample {
    let ev = chords(
        &[
            (0.0, 0.7, &[45.0, 57.0, 64.0, 67.0, 72.0], 0.9),
            (1.5, 0.3, &[64.0, 67.0, 72.0], 0.7),
            (2.5, 0.9, &[50.0, 57.0, 65.0, 69.0, 76.0], 0.9),
            (4.0, 0.7, &[43.0, 59.0, 65.0, 69.0, 74.0], 0.9),
            (5.5, 0.3, &[65.0, 69.0, 74.0], 0.7),
            (6.0, 1.3, &[48.0, 55.0, 64.0, 67.0, 71.0], 0.85),
        ],
        0.0,
    );
    phrase(
        name,
        96.0,
        2,
        &ev,
        |k, len, v, s| {
            let horns = Section { players: 2, top: 6000.0, ..tones::BRASS };
            let n = frames(len + 0.25);
            let level = move |t: f32| (0.55 + 0.45 * v) * rise(t, 0.014) * (0.8 + 0.2 * (-t / 0.1).exp()) * (1.0 - rise((t - len).max(0.0), 0.05));
            let hz = innards_dsp::math::note_to_hz(k);
            let mut x = horns.play(hz, n, None, level, s);
            let bed = Section { players: 1, top: 6000.0, ..tones::STRINGS };
            x.add(&bed.play(hz, n, None, move |t| rise(t, 0.05) * (1.0 - rise((t - len).max(0.0), 0.07)), s + 50), 0, 0.6);
            x
        },
        |x| {
            x.each(|c| warm(c, 7.0));
            x.through("room", None, &[("size", 9.0), ("decay", 0.8), ("mix", 0.2)]);
            old_record(x);
        },
    )
}

fn slow_tide(name: &str) -> Sample {
    let ev = chords(&[(0.0, 3.9, &[38.0, 57.0, 62.0, 65.0, 72.0], 0.8), (4.0, 1.9, &[34.0, 58.0, 62.0, 65.0, 74.0], 0.8), (6.0, 1.9, &[36.0, 55.0, 60.0, 64.0, 74.0], 0.8)], 0.0);
    phrase(
        name,
        75.0,
        2,
        &ev,
        |k, len, _, s| {
            let bed = Section { players: 2, top: 6000.0, ..tones::STRINGS };
            let n = frames(len + 0.9);
            bed.play(innards_dsp::math::note_to_hz(k), n, None, move |t| 0.7 * rise(t, 0.12) * (1.0 - rise((t - len).max(0.0), 0.25)), s)
        },
        |x| {
            x.filter(Filter::Low, 5000.0, 0.6);
            x.through("chorus", None, &[("mix", 0.4)]);
            x.through("hall", None, &[("decay", 2.4), ("mix", 0.3)]);
        },
    )
}

fn corner_bass(name: &str) -> Sample {
    let line = [
        (0.0, 0.7, 33.0, 0.9), (0.75, 0.2, 33.0, 0.5), (1.5, 0.4, 40.0, 0.75), (2.0, 0.6, 43.0, 0.8), (2.75, 0.2, 40.0, 0.55), (3.25, 0.6, 38.0, 0.8),
        (4.0, 0.7, 29.0, 0.9), (4.75, 0.2, 36.0, 0.55), (5.5, 0.4, 41.0, 0.75), (6.0, 0.8, 31.0, 0.85), (7.0, 0.3, 38.0, 0.7), (7.5, 0.4, 32.0, 0.75),
    ];
    phrase(name, 90.0, 2, &line, |k, len, v, s| damped(tones::upright_note(k, len + 0.3, v, s), len, 0.04), |x| {
        x.through("comp", None, &[("threshold", -20.0), ("ratio", 3.0), ("makeup", 4.0)]);
        x.through("tape", None, &[("speed", 7.5), ("drive", 0.45), ("wow", 0.1), ("flutter", 0.1), ("hiss", 0.05)]);
    })
}

fn cane_flute(name: &str) -> Sample {
    let line = [(0.0, 1.4, 69.0, 0.85), (1.5, 0.4, 72.0, 0.7), (2.0, 0.9, 74.0, 0.85), (3.0, 0.45, 72.0, 0.7), (3.5, 0.45, 69.0, 0.7), (4.0, 1.9, 67.0, 0.85), (6.0, 0.45, 64.0, 0.65), (6.5, 0.45, 67.0, 0.7), (7.0, 0.9, 69.0, 0.8)];
    phrase(
        name,
        96.0,
        2,
        &line,
        |k, len, v, s| {
            let n = frames(len + 0.25);
            tones::FLUTE.play(innards_dsp::math::note_to_hz(k), n, None, move |t| v * rise(t, 0.03) * (1.0 - rise((t - len).max(0.0), 0.04)), s)
        },
        |x| {
            x.through("spring", None, &[("decay", 1.6), ("mix", 0.22)]);
            old_record(x);
        },
    )
}

macro_rules! loops {
    ($table:ident, $group:literal, $tags:expr, $($name:literal $make:expr;)*) => {
        pub const $table: &[Recipe] = &[$(Recipe { name: concat!($group, "/", $name), tags: &$tags, make: || $make($name) }),*];
    };
}

loops! { BREAKS, "loops/break", ["loop", "drums", "break"],
    "cellar 90" |n| CELLAR.render(n);
    "brickwork 96" |n| BRICKWORK.render(n);
    "night bus 80" |n| NIGHT_BUS.render(n);
    "runaway 160" |n| RUNAWAY.render(n);
    "warehouse 125" |n| WAREHOUSE.render(n);
    "arena 100" |n| ARENA.render(n);
    "pocket 120" |n| POCKET.render(n);
    "half moon 75" |n| HALF_MOON.render(n);
}

loops! { PERCUSSION, "loops/percussion", ["loop", "percussion"],
    "plaza 100" |n| PLAZA.render(n);
    "carnival 120" |n| CARNIVAL.render(n);
    "shaker sway 96" |n| SWAY.render(n);
    "shaker steady 120" |n| STEADY.render(n);
}

loops! { MELODIES, "loops/melody", ["loop", "melodic", "chop me"],
    "rain keys 80" rain_keys;
    "felt letters 90" felt_letters;
    "glasshouse 120" glasshouse;
    "sunday stabs 96" sunday_stabs;
    "slow tide 75" slow_tide;
    "corner bass 90" corner_bass;
    "cane flute 96" cane_flute;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_keep_their_distance() {
        assert_eq!(marks(vec![100, 300, 5000, 5100, 9900], 10_000, 0.025), vec![0, 5000]);
    }
}
