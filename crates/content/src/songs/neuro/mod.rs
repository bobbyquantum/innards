//! The Centipede Works Nights: neurofunk in E phrygian, for a factory with
//! one employee.
//!
//! The bass is the singer of this song. It is built in `centipede`, what it
//! says is written in `phrases`, and everything else keeps out of its way: the
//! sub plays the same rhythm in one octave, the drums are short and dry, and
//! the harmony is a drone with one wrong note in it.

mod centipede;
mod phrases;

use std::sync::Arc;

use innards_engine::Patch;
use innards_song::*;

use super::Song;
use super::jungle::breaks::{RUNAWAY, SWING, under};
use crate::compose::*;
use phrases::{DRILL, GIANT, OVERTIME, Phrase, SENTENCE, STAIRS, WHO, WHO_ELSE};

pub const SONG: Song = Song {
    id: "neuro",
    title: "The Centipede Works Nights",
    style: "Dark neurofunk",
    blurb: "One employee, a hundred legs, no windows. Open Centipede: six notches take the same step one after another, and that is how it walks.",
    hue: 0.27,
    build,
};

const BPM: f64 = 173.0;

// Where things happen, in bars.
const YARD: f64 = 0.0;
const BELT: f64 = 16.0;
const FIRST: f64 = 32.0;
const FIRST_B: f64 = 48.0;
const BREAK: f64 = 64.0;
const ALARM: f64 = 76.0;
const SECOND: f64 = 84.0;
const SECOND_B: f64 = 100.0;
const OVER: f64 = 116.0;
const LIGHTS_OUT: f64 = 132.0;
const END: f64 = 140.0;

// ---- the drums ----------------------------------------------------------------------------

/// Kick on one, and again just after the middle. Ghosts lean into the snare.
const D_MAIN: [&str; 8] = [
    "C.,. S.,g .gK. S..g", "K.,. S.,g .kK. S.g.", "K.,. S.,g .gK. S..g", "K..k S.,g .gK. S.(gg)s",
    "K.,. S.,g .gK. S..g", "K.,. S.,g .kK. S.g.", "K.,k S.,g .gK. S..g", "K.,. S.k. ,.S. S,(ss)S",
];
const D_BUSY: [&str; 8] = [
    "C..k S.g. .gK. S.gg", "K.k. S..g .kK. S.g.", "K..k S.g. .gK. S..s", "K.k. S.(gg)g .gK. S.k(gg)",
    "K..k S.g. .gK. S.gg", "K.k. S..g .kK. S.g.", "K..k S.g. S.K. S..s", "K.S. .kS. ,,,, (ss)S(ss)(sss)",
];
/// Half the speed: one snare to the bar, and a lot of machine around it.
const D_HALF: [&str; 8] = [
    "C.,. ..g. S.,. ..g.", "K..k ..g. S.,. .g..", "K.,. ..g. S.,g ..k.", "K..k ..gg S.,. K.(gg)g",
    "K.,. ..g. S.,. ..g.", "K..k ..g. S.,. .g..", "K.,. ..g. S.,g ..k.", "K..k S.g. S.S. SS(ss)(ss)",
];
const D_ROLL: [&str; 8] = [
    "C.K. S.g. .gK. S.gg", "K..K S..g .kK. S.g.", "K.K. S.g. .gK. S..s", "K..K S.(gg)g .gK. S.k(gg)",
    "K.K. S.g. .gK. S.gg", "K..K S..g .kK. S.g.", "K.K. S.g. S.K. S.gs", "K.S. .KS. S.S. (ss)(ss)(sss)(sss)",
];

// ---- the notes ----------------------------------------------------------------------------

/// E, its flat second, and a B flat that nobody ordered.
const TUNE: &str = "e5:3 f5:1 b4:4 | .:2 a#4:1 b4:1 g4:4 | e5:3 g5:1 f5:4 | .:2 d#5:2 e5:4";
const TUNE_HIGH: &str = "b5:3 c6:1 a#5:4 | .:2 g5:1 f5:1 e5:4";
const DARK_CHORDS: [&str; 6] = ["Em", "Fmaj7", "Em", "Cmaj7", "Am7", "Bb"];

const SCRIPT_1: [Phrase; 8] = [WHO, WHO_ELSE, WHO, STAIRS, WHO, WHO_ELSE, SENTENCE, STAIRS];
const SCRIPT_1B: [Phrase; 8] = [DRILL, WHO_ELSE, DRILL, SENTENCE, DRILL, WHO_ELSE, WHO, STAIRS];
const SCRIPT_2: [Phrase; 8] = [GIANT, SENTENCE, GIANT, STAIRS, GIANT, SENTENCE, GIANT, WHO_ELSE];
const SCRIPT_2B: [Phrase; 8] = [DRILL, OVERTIME, WHO, STAIRS, DRILL, OVERTIME, WHO_ELSE, STAIRS];
const SCRIPT_3: [Phrase; 8] = [OVERTIME, WHO_ELSE, OVERTIME, SENTENCE, OVERTIME, WHO_ELSE, DRILL, STAIRS];

/// (bar, words)
const SHIFTS: [(f64, &str, &[Phrase]); 5] = [
    (FIRST, "First shift", &SCRIPT_1),
    (FIRST_B, "First shift, drilling", &SCRIPT_1B),
    (SECOND, "Half speed", &SCRIPT_2),
    (SECOND_B, "Second shift", &SCRIPT_2B),
    (OVER, "Overtime", &SCRIPT_3),
];

// ---- small tools --------------------------------------------------------------------------

fn custom(c: &mut Composer, name: &str, patch: &Arc<Patch>, hue: f32) -> u64 {
    let t = c.p.add_track(name, TrackKind::Instrument, hue);
    c.p.set_instrument(t, patch);
    t
}

/// Lay a sample so that it ends at `bar`.
fn into(c: &mut Composer, track: u64, bar: f64, seconds: f64, sample: &str, gain_db: f32) {
    let bars = seconds * BPM / 240.0;
    c.sample(track, bar - bars, bars, sample, gain_db);
}

struct Buses {
    drums: u64,
    bass: u64,
    air: u64,
    echo: u64,
    hall: u64,
    room: u64,
}

// ---- the song -----------------------------------------------------------------------------

fn build() -> Project {
    let mut c = Composer::new(SONG.title, BPM, "E", "phrygian");
    c.p.notes = "The bass talks by changing the knobs “creature” and “gait” on every note: unfold the lanes of the track Centipede.\n\
        Then open it and go into “legs”."
        .into();
    for (bar, name) in [
        (YARD, "The yard"), (BELT, "The belt starts"), (FIRST, "First shift"), (FIRST_B, "Drilling"), (BREAK, "Break"),
        (ALARM, "Alarm"), (SECOND, "Half speed"), (SECOND_B, "Second shift"), (OVER, "Overtime"), (LIGHTS_OUT, "Lights out"),
    ] {
        c.marker(bar, name);
    }
    let to = buses(&mut c);
    // First in the list, so that it is what one sees first.
    let animal = custom(&mut c, "Centipede", &centipede::centipede(), 0.27);
    let (kick, snare) = drums(&mut c, &to);
    machines(&mut c, &to);
    bass(&mut c, &to, animal, kick, snare);
    air(&mut c, &to, kick, snare);
    foreman(&mut c, &to);
    transitions(&mut c, &to);

    let m = c.fx(MASTER, "master", "");
    c.set(m, &[("glue", 0.12), ("density", 0.05), ("mono below", 120.0), ("width", 1.05), ("loudness", 6.0), ("shave", 1.0), ("ceiling", -1.2)]);
    c.automate(MASTER, m, "loudness", &[
        (YARD, 5.0), (FIRST - 0.1, 5.0), (FIRST, 7.6), (BREAK - 0.1, 7.6), (BREAK, 5.0), (SECOND - 0.1, 5.0), (SECOND, 7.6), (LIGHTS_OUT - 0.1, 7.6), (LIGHTS_OUT, 5.0),
    ]);
    c.finish()
}

fn buses(c: &mut Composer) -> Buses {
    let b = Buses {
        drums: c.bus("Drums", 0.04),
        bass: c.bus("Bass", 0.27),
        air: c.bus("Air", 0.55),
        echo: c.bus("Echo", 0.48),
        hall: c.bus("Empty hall", 0.6),
        room: c.bus("Concrete", 0.1),
    };
    let glue = c.fx(b.drums, "glue", "Drum room");
    c.set(glue, &[("mix", 0.3), ("attack", 0.03)]);
    let clip = c.fx(b.drums, "clip", "Drum shaver");
    c.set(clip, &[("drive", 3.0), ("softness", 0.1)]);
    let echo = c.fx(b.echo, "echo", "Dark river");
    c.set(echo, &[("mix", 1.0), ("feedback", 0.45), ("low cut", 300.0), ("high cut", 4500.0), ("duck", 0.5)]);
    let hall = c.fx(b.hall, "hall", "Stone vault");
    c.set(hall, &[("mix", 1.0), ("low cut", 220.0), ("high cut", 7000.0)]);
    let room = c.fx(b.room, "room", "");
    c.set(room, &[("mix", 1.0)]);
    let short = c.fx(b.room, "eq", "");
    c.set(short, &[("low cut", 350.0), ("high cut", 9000.0)]);
    c.send(b.echo, b.hall, -12.0);
    b
}

/// Returns kick and snare, for side chains.
fn drums(c: &mut Composer, to: &Buses) -> (u64, u64) {
    let kick = c.synth("Kick", "kit.metal", "", 0.0);
    c.tweak(kick, &[("kick decay", 0.38), ("kick tune", 1.0), ("punch", 0.5), ("room", 0.0), ("glue", 0.0), ("drive", 0.15)]);
    let body = c.synth("Snare", "kit.metal", "", 0.02);
    c.tweak(body, &[("snare tune", 2.0), ("snare decay", 0.3), ("punch", 0.55), ("room", 0.0), ("glue", 0.0), ("drive", 0.2)]);
    // Everything that rises slower than a snap of the fingers is cut off.
    let snap = c.fx(body, "transient", "");
    c.set(snap, &[("attack", 0.6), ("sustain", -0.35), ("length", 0.008), ("output", -3.0)]);
    let tip = c.fx(body, "clip", "Drum shaver");
    c.set(tip, &[("drive", 0.0), ("ceiling", 0.0), ("softness", 0.1)]);
    let top = c.synth("Snare top", "kit.tight", "", 0.03);
    c.tweak(top, &[("snare tune", 3.0), ("snare decay", 0.28), ("punch", 0.6), ("room", 0.0), ("glue", 0.0), ("touch", 0.2)]);
    let ghosts = c.synth("Ghosts", "kit.tight", "", 0.05);
    c.tweak(ghosts, &[("snare tune", 4.0), ("snare decay", 0.22), ("punch", 0.5), ("room", 0.0), ("glue", 0.0), ("touch", 0.7)]);
    let broken = custom(c, "Runaway, filed down", &innards_devices::samplers::slices("runaway filed", RUNAWAY.sample), 0.06);
    let natural = 12.0 * (BPM as f32 / 160.0).log2();
    c.tweak(broken, &[("hold", 1.0), ("tune", natural + 1.0), ("press", 0.1), ("drive", 0.12), ("touch", 0.3)]);

    let mut beat = |bar: f64, name: &str, bars: &[&str]| {
        let n = bars.len() as f64;
        c.clip(kick, bar, n, name, n, under(bars, "KCk", 36));
        let hits = under(bars, "S", 38);
        c.clip(body, bar, n, name, n, hits.clone());
        c.clip(top, bar, n, name, n, hits);
        c.clip(ghosts, bar, n, name, n, under(bars, "g", 38).vel(0.6).with(under(bars, "s", 38).vel(0.9)).human(0.004, 0.12, 5));
        c.clip(broken, bar, n, name, n, RUNAWAY.cut(bars));
    };
    beat(FIRST, "Straight", &D_MAIN);
    beat(FIRST + 8.0, "Busy", &D_BUSY);
    beat(FIRST_B, "Straight", &D_MAIN);
    beat(FIRST_B + 8.0, "Busy", &D_BUSY);
    beat(SECOND, "Half speed", &D_HALF);
    beat(SECOND + 8.0, "Half speed", &D_HALF);
    beat(SECOND_B, "Busy", &D_BUSY);
    beat(SECOND_B + 8.0, "Rolling", &D_ROLL);
    beat(OVER, "Rolling", &D_ROLL);
    beat(OVER + 8.0, "Rolling", &D_ROLL);
    // The belt: kick and rim before there is a snare.
    c.clip(kick, BELT, 14.0, "Belt", 2.0, grid("X.........x.....|X.....x...x.....", 36, 0.25));
    c.clip(kick, ALARM, 7.0, "Alarm", 1.0, grid("X...X...X...X...", 36, 0.25));
    let roll = grid("x...x...x...x...|x...x...x...x...|x.x.x.x.x.x.x.x.|x.x.x.x.x.x.x.x.|xxxxxxxxxxxxxxxx|xxxxxxxxxxxxxxxx|xxxxxxxx........", 38, 0.25).swell(0.4, 1.0);
    c.clip(top, ALARM, 7.0, "Alarm", 7.0, roll);
    c.clip(kick, LIGHTS_OUT, 4.0, "Cooling down", 4.0, grid("X.........x.....|X...............|x.........o.....|o...............", 36, 0.25));

    let hats = c.synth("Hats", "kit.tight", "", 0.14);
    c.tweak(hats, &[("hats decay", 0.32), ("hats tune", 2.0), ("punch", 0.5), ("touch", 0.3), ("room", 0.0), ("glue", 0.0)]);
    let ticking = |p: &str| grid(p, 42, 0.25).swing(0.25, SWING).human(0.002, 0.1, 42);
    let sparse = ticking("X.x.o.X.x.o.X.xo|X.x.o.X.x.oxX.x.");
    let dense = ticking("XoxoXoxxXoxoXoxx|XoxoXoxxXoxoXx.x").vel(0.92);
    let open = grid("..X.......X.....|..X.......X...X.", 46, 0.25).vel(0.7);
    for (bar, bars, name, notes) in [
        (BELT + 8.0, 7.0, "Ticking", sparse.clone().vel(0.7)),
        (FIRST, 8.0, "Ticking", sparse.clone()),
        (FIRST + 8.0, 7.5, "Ticking and open", sparse.clone().with(open.clone())),
        (FIRST_B, 8.0, "Sixteenths", dense.clone()),
        (FIRST_B + 8.0, 7.5, "Sixteenths and open", dense.clone().with(open.clone())),
        (SECOND, 16.0, "Ticking", sparse),
        (SECOND_B, 15.5, "Sixteenths and open", dense.clone().with(open.clone())),
        (OVER, 2.0, "Sixteenths", dense.clone()),
        (OVER + 2.0, 13.5, "Sixteenths and open", dense.with(open)),
    ] {
        c.clip(hats, bar, bars, name, 2.0, notes);
    }
    let crash = c.synth("Crashes", "kit.metal", "", 0.16);
    c.tweak(crash, &[("cymbals decay", 0.6), ("room", 0.0), ("glue", 0.0)]);
    for (bar, key) in [(FIRST, 49), (FIRST + 8.0, 57), (FIRST_B, 49), (SECOND, 49), (SECOND + 8.0, 52), (SECOND_B, 49), (SECOND_B + 8.0, 57), (OVER, 49), (OVER + 8.0, 57), (LIGHTS_OUT, 52)] {
        c.clip(crash, bar, 2.0, "Crash", 2.0, vec![Note::new(0.0, 6.0, key, 0.9)]);
    }

    let eq = c.fx(kick, "eq", "");
    c.set(eq, &[("low cut", 38.0), ("freq 1", 280.0), ("gain 1", -4.0), ("freq 3", 4000.0), ("gain 3", 2.0)]);
    let eq = c.fx(body, "eq", "");
    c.set(eq, &[("low cut", 150.0), ("freq 1", 215.0), ("gain 1", 3.0), ("q 1", 1.6), ("freq 2", 450.0), ("gain 2", -5.0), ("freq 4", 3600.0), ("gain 4", 2.0)]);
    let eq = c.fx(top, "eq", "");
    c.set(eq, &[("low cut", 1100.0), ("high freq", 9000.0), ("high gain", 2.0)]);
    let eq = c.fx(ghosts, "eq", "");
    c.set(eq, &[("low cut", 400.0)]);
    let eq = c.fx(broken, "eq", "");
    c.set(eq, &[("low cut", 320.0), ("freq 3", 2484.0), ("gain 3", -6.0), ("q 3", 5.0)]);
    let snap = c.fx(broken, "transient", "");
    c.set(snap, &[("attack", 0.5), ("sustain", -0.8), ("length", 0.01)]);
    for (t, low) in [(hats, 600.0), (crash, 400.0)] {
        let eq = c.fx(t, "eq", "");
        c.set(eq, &[("low cut", low)]);
    }
    for (t, db, room) in [(kick, -2.0, None), (body, -3.0, Some(-22.0)), (top, -2.0, Some(-18.0)), (ghosts, -2.0, Some(-20.0)), (broken, -12.0, None), (hats, -9.0, None), (crash, -12.0, None)] {
        c.route(t, to.drums);
        c.mix(t, db, 0.0);
        if let Some(db) = room {
            c.send(t, to.room, db);
        }
    }
    (kick, body)
}

/// Everything in the factory that ticks and is not a drummer.
fn machines(c: &mut Composer, to: &Buses) {
    let relay = c.synth("Relays", "kit.glitch", "ticks", 0.2);
    let clicks = grid("x..x..x...x..x..|x..x..x..xx....x", 42, 0.25).with(grid("....o.......o...|....o..o....o.oo", 37, 0.25)).human(0.0, 0.2, 21);
    c.clip(relay, YARD + 4.0, 12.0, "Relays", 2.0, clicks.clone().vel(0.7));
    c.clip(relay, BELT, 14.0, "Relays", 2.0, clicks.clone());
    c.clip(relay, FIRST_B, 15.0, "Relays", 2.0, clicks.clone().vel(0.7));
    c.clip(relay, BREAK + 4.0, 8.0, "Relays", 2.0, clicks.clone().vel(0.5));
    c.clip(relay, SECOND, 31.0, "Relays", 2.0, clicks.clone().vel(0.8));
    c.clip(relay, OVER, 15.0, "Relays", 2.0, clicks.clone().vel(0.7));
    c.clip(relay, LIGHTS_OUT, 5.0, "Relays", 2.0, clicks.vel(0.6));

    // A press: bang on three, and a clank that is never quite with it.
    let press = c.synth("Stamping press", "kit.perc", "warehouse", 0.12);
    c.tweak(press, &[("touch", 0.5)]);
    let clank = grid("........X.......|........X....x..", 37, 0.25).with(grid("...o......o.....|......o.........", 56, 0.25));
    c.clip(press, YARD + 8.0, 8.0, "Press", 2.0, clank.clone().vel(0.8));
    c.clip(press, BELT, 14.0, "Press", 2.0, clank.clone());
    c.clip(press, SECOND, 16.0, "Press", 2.0, clank.clone().vel(0.9));
    c.clip(press, LIGHTS_OUT, 4.0, "Press", 2.0, clank.vel(0.6));

    for (t, db, pan, hall) in [(relay, -7.0, -0.3, -20.0), (press, -9.0, 0.25, -10.0)] {
        let eq = c.fx(t, "eq", "");
        c.set(eq, &[("low cut", if t == relay { 900.0 } else { 350.0 })]);
        c.route(t, to.air);
        c.send(t, to.hall, hall);
        c.mix(t, db, pan);
    }
    c.send(relay, to.echo, -14.0);
}

fn bass(c: &mut Composer, to: &Buses, animal: u64, kick: u64, snare: u64) {
    let sub = c.synth("Sub", "subline", "deep end", 0.96);
    c.tweak(sub, &[("wave", 0.15), ("cutoff", 220.0), ("release", 0.04), ("attack", 0.004)]);
    c.track(sub).strip.width = 0.0;
    let d = c.instrument(animal);
    c.set(d, &[("level", 6.0), ("width", 0.85)]);

    let (mut who, mut gait) = (vec![(0.0, 0.0)], vec![(0.0, phrases::HALF as f32)]);
    for (bar, name, script) in SHIFTS {
        c.clip(animal, bar, 16.0, name, 16.0, phrases::spoken(script));
        c.clip(sub, bar, 16.0, name, 16.0, phrases::ground(script));
        let (w, g) = phrases::duty(script, bar);
        who.extend(w);
        gait.extend(g);
    }
    // Before the shift it only turns over in its sleep, behind a door.
    c.clip(animal, BELT, 14.0, "Asleep", 4.0, mel("e2:6 .:2 f2:3 .:1 e2:3 .:1").vel(0.8));
    c.clip(sub, BELT + 8.0, 6.0, "Asleep", 4.0, mel("e1:6 .:2 f1:3 .:1 e1:3 .:1").vel(0.7));
    c.clip(animal, ALARM, 7.0, "Waking up", 7.0, mel("e2:28").vel(0.9));
    c.clip(animal, LIGHTS_OUT, 6.0, "Clocking off", 6.0, mel("e2:3 .:1 f2:3 .:1 e2:12").vel(0.8));
    c.clip(sub, LIGHTS_OUT, 6.0, "Clocking off", 6.0, mel("e1:3 .:1 f1:3 .:1 e1:12").vel(0.7));
    for (bar, creature, step) in [(BELT, phrases::CRAWL, phrases::HALF), (ALARM, phrases::CRAWL, phrases::HALF), (LIGHTS_OUT, phrases::CRAWL, phrases::HALF)] {
        who.push((bar, creature as f32));
        gait.push((bar, step as f32));
    }
    // The alarm makes it walk faster and faster.
    for (i, g) in [phrases::QUARTER, phrases::EIGHTH_D, phrases::EIGHTH, phrases::TRIPLET, phrases::SIXTEENTH].into_iter().enumerate() {
        gait.push((ALARM + 2.0 + i as f64, g as f32));
    }
    gait.push((LIGHTS_OUT + 3.0, 0.0));
    c.switch(animal, d, "creature", &who);
    c.switch(animal, d, "gait", &gait);
    c.automate(animal, d, "temper", &[
        (0.0, 0.0), (BELT, 0.0), (FIRST - 2.0, 0.5), (FIRST, 0.45), (FIRST_B, 0.5), (BREAK - 0.1, 0.65), (ALARM, 0.0), (SECOND - 1.0, 0.9),
        (SECOND, 0.45), (SECOND_B, 0.5), (OVER, 0.6), (LIGHTS_OUT - 0.1, 0.75), (LIGHTS_OUT, 0.4), (LIGHTS_OUT + 5.0, 0.0),
    ]);
    // In the second shift it walks backwards.
    c.switch(animal, d, "ripple", &[(0.0, 0.17), (FIRST_B, 0.12), (SECOND, -0.21), (SECOND_B, 0.17), (OVER, 0.25)]);
    c.automate(animal, d, "ring", &[(0.0, 230.0), (FIRST_B, 230.0), (BREAK, 330.0), (SECOND, 165.0), (SECOND_B, 230.0), (LIGHTS_OUT, 440.0)]);
    c.lane(animal, Target::Gain, &[
        (BELT, -20.0), (FIRST - 2.0, -11.0), (FIRST - 1.0, -4.0), (BREAK, -4.0), (ALARM, -18.0), (SECOND - 1.0, -6.0), (SECOND, -4.0), (LIGHTS_OUT, -4.0), (LIGHTS_OUT + 6.0, -22.0),
    ]);

    // Slow swirl over the whole animal, so that no bar repeats exactly.
    let swirl = c.fx(animal, "phaser", "Slow planet");
    c.set(swirl, &[("mix", 0.22), ("rate", 0.11), ("feedback", 0.3)]);
    let eq = c.fx(animal, "eq", "");
    c.set(eq, &[("low cut", 85.0), ("freq 4", 3400.0), ("gain 4", -2.0), ("high cut", 13_000.0)]);

    for t in [sub, animal] {
        for (from, depth, release) in [(kick, 0.8, 0.09), (snare, if t == sub { 0.55 } else { 0.65 }, 0.09)] {
            let duck = c.fx(t, "duck", "Follow the kick track");
            c.set(duck, &[("depth", depth), ("release", release)]);
            c.sidechain(duck, from);
        }
        c.route(t, to.bass);
    }
    c.mix(sub, -5.0, 0.0);
    c.send(animal, to.hall, -30.0);
    c.send(animal, to.echo, -60.0);
    // The last word before a hole is thrown into the hall.
    let throws: Vec<(f64, f32)> = SHIFTS
        .iter()
        .flat_map(|s| [7.0, 15.0].map(|b| s.0 + b))
        .flat_map(|b| [(b - 0.02, -60.0), (b, -9.0), (b + 0.3, -9.0), (b + 0.35, -60.0)])
        .collect();
    c.lane(animal, Target::Send(1), &throws);
}

fn air(c: &mut Composer, to: &Buses, kick: u64, snare: u64) {
    let hum = c.synth("Substation", "tangle", "harbour", 0.62);
    c.clip(hum, YARD, 32.0, "Hum", 8.0, mel("(e2 b2):30 .:2"));
    c.clip(hum, BREAK, 12.0, "Hum", 12.0, mel("(e2 b2):24 (e2 a#2):23"));
    c.clip(hum, SECOND, 16.0, "Hum", 8.0, mel("(e2 b2):31"));
    c.clip(hum, LIGHTS_OUT, 7.0, "Hum", 7.0, mel("(e2 b2):24"));

    let wires = c.synth("Wires", "kindred", "wires in the wind", 0.57);
    c.clip(wires, YARD + 4.0, 12.0, "Wind", 12.0, mel("b3:16 c4:16 b3:14").vel(0.8));
    c.clip(wires, FIRST_B, 16.0, "Wind", 8.0, mel("b4:16 c5:15").vel(0.6));
    c.clip(wires, LIGHTS_OUT, 6.0, "Wind", 6.0, mel("(b3 c4):20").vel(0.7));

    let strings = c.synth("Held breath", "ensemble.strings", "held breath", 0.52);
    c.clip(strings, BELT, 14.0, "One wrong note", 14.0, mel("(e4 b4):16 (f4 b4):16 (e4 a#4 b4):22").swell(0.5, 1.0));
    c.clip(strings, BREAK, 12.0, "Night", 12.0, voicing(&DARK_CHORDS, 60, 8.0).gate(0.98).swell(0.5, 0.9));
    c.clip(strings, ALARM, 7.0, "Alarm", 7.0, mel("(e4 b4 e5):16 (f4 b4 f5):12").swell(0.7, 1.2));
    c.clip(strings, OVER, 16.0, "Overtime", 8.0, mel("(e4 b4):8 (f4 c5):8 (e4 a#4):8 (d#4 b4):8").gate(0.98).vel(0.8));

    let bell = c.synth("Night porter", "glass", "temple", 0.45);
    c.clip(bell, YARD + 8.0, 8.0, "Keys on a ring", 8.0, mel(TUNE).vel(0.7));
    c.clip(bell, BREAK, 8.0, "Keys on a ring", 8.0, mel(TUNE));
    c.clip(bell, BREAK + 8.0, 4.0, "Keys on a ring", 4.0, mel(TUNE_HIGH));
    c.clip(bell, LIGHTS_OUT, 6.0, "Keys on a ring", 6.0, mel("e5:3 f5:1 b4:4 .:2 a#4:1 b4:1 e4:12").vel(0.6));
    let lead = c.synth("Theremin", "prism", "torn silk", 0.4);
    c.tweak(lead, &[("attack", 0.03), ("to pitch", 12.0)]);
    c.clip(lead, SECOND_B + 8.0, 8.0, "Tune", 8.0, mel(TUNE).vel(0.7));
    c.clip(lead, OVER, 16.0, "Tune", 8.0, mel(TUNE));

    for (t, db, pan, hall, echo) in [
        (hum, -9.0, 0.0, -16.0, None), (wires, -13.0, -0.15, -12.0, None), (strings, -10.0, 0.0, -12.0, None),
        (bell, -10.0, 0.12, -8.0, Some(-12.0)), (lead, -16.0, -0.1, -10.0, Some(-10.0)),
    ] {
        let eq = c.fx(t, "eq", "");
        c.set(eq, &[("low cut", if t == hum { 55.0 } else { 220.0 }), ("freq 1", 330.0), ("gain 1", -3.0)]);
        c.route(t, to.air);
        c.send(t, to.hall, hall);
        if let Some(db) = echo {
            c.send(t, to.echo, db);
        }
        c.mix(t, db, pan);
    }
    // While the animal works the substation keeps out of the cellar.
    c.lane(hum, Target::Gain, &[(YARD, -24.0), (YARD + 4.0, -9.0), (FIRST, -9.0), (BREAK, -9.0), (SECOND - 0.02, -9.0), (SECOND, -17.0), (LIGHTS_OUT, -12.0), (LIGHTS_OUT + 6.0, -26.0)]);
    for (from, depth) in [(kick, 0.5), (snare, 0.5)] {
        let duck = c.fx(to.air, "duck", "Follow the kick track");
        c.set(duck, &[("depth", depth), ("release", 0.12)]);
        c.sidechain(duck, from);
    }
}

/// The only voice in the building.
fn foreman(c: &mut Composer, to: &Buses) {
    let voice = c.synth("Foreman", "talkbox", "robot parade", 0.86);
    c.tweak(voice, &[("diction", 0.6), ("sub", 0.3), ("throat", -2.0), ("room", 0.0)]);
    let mut say = |bar: f64, words: &str| c.clip(voice, bar, 2.0, "Announcement", 2.0, mel(words).vel(0.95));
    say(YARD + 14.0, "e3:.75\"night\" .:.25 e3:.75\"shift\"");
    say(FIRST - 1.5, ".:1 e3:1.25\"clock\" .:.25 e3:1.5\"in\"");
    say(BREAK + 10.0, "e3:.5\"one\" e3\"hun\" e3\"dred\" e3:1\"legs\" .:.5 e3:.5\"no\" f3:1.5\"hands\"");
    say(SECOND - 1.0, ".:1 e3:1\"half\" e3:1.5\"speed\"");
    say(LIGHTS_OUT + 4.0, "e3:1.25\"clock\" .:.25 e3:1.5\"out\"");
    let eq = c.fx(voice, "eq", "");
    c.set(eq, &[("low cut", 140.0), ("freq 4", 3000.0), ("gain 4", 2.0)]);
    c.route(voice, to.air);
    c.send(voice, to.hall, -12.0);
    c.send(voice, to.echo, -14.0);
    c.mix(voice, -6.0, 0.0);
}

fn transitions(c: &mut Composer, to: &Buses) {
    let sweeps = c.audio("Steam", 0.42);
    into(c, sweeps, BELT, 3.2, "factory/fx/reverse crash long", -16.0);
    into(c, sweeps, FIRST - 1.5, 8.0, "factory/fx/riser air 8s", -18.0);
    into(c, sweeps, FIRST_B, 1.9, "factory/fx/reverse crash", -13.0);
    into(c, sweeps, BREAK, 1.9, "factory/fx/reverse crash", -13.0);
    into(c, sweeps, SECOND - 1.0, 8.0, "factory/fx/riser air 8s", -16.0);
    into(c, sweeps, SECOND - 1.0, 4.0, "factory/fx/riser tone 4s", -20.0);
    into(c, sweeps, SECOND_B, 1.9, "factory/fx/reverse crash", -12.0);
    into(c, sweeps, OVER, 1.9, "factory/fx/reverse crash", -12.0);
    let hits = c.audio("Impacts", 0.94);
    c.sample(hits, YARD, 3.0, "factory/fx/impact metal", -14.0);
    c.sample(hits, BELT, 3.0, "factory/fx/impact metal", -12.0);
    for bar in [FIRST, FIRST_B, SECOND, SECOND_B, OVER] {
        c.sample(hits, bar, 2.0, "factory/fx/impact metal", -14.0);
    }
    c.sample(hits, FIRST - 1.5, 1.5, "factory/fx/tape stop", -14.0);
    c.sample(hits, SECOND - 1.0, 1.0, "factory/fx/downer air", -14.0);
    c.sample(hits, BREAK, 3.0, "factory/fx/impact wide", -12.0);
    c.sample(hits, LIGHTS_OUT, 3.0, "factory/fx/impact deep", -12.0);
    c.sample(hits, END - 2.5, 2.0, "factory/fx/impact metal", -20.0);
    for t in [sweeps, hits] {
        c.send(t, to.hall, -10.0);
    }
}
