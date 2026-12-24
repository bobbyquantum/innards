//! Something Under the Stairs: dubstep, 140 bpm in half time, F minor.
//!
//! Somebody goes down to the cellar to see what that noise is. It is asleep,
//! and the wobble is its breath: see `sleeper` for the animal and `snores`
//! for what it says. Under it lies a plain sine wave between 39 and 73 Hz.

use innards_song::*;

use super::Song;
use crate::compose::*;

mod sleeper;
mod snores;

use snores::{ANSWER, DEEP, GALLOP, HOLE, Phrase, SNORE, TURNS_OVER, TWITCH, WORDS};

pub const SONG: Song = Song {
    id: "dubstep",
    title: "Something Under the Stairs",
    style: "dubstep",
    blurb: "The wobble is somebody breathing. Open “Sleeper”, turn “breath”, and use speakers that go down to 40 Hz.",
    hue: 0.78,
    build,
};

const BPM: f64 = 140.0;

// Sections, in bars.
const DOWN: f64 = 8.0;
const LISTEN: f64 = 16.0;
const DROP_1: f64 = 24.0;
const GALLOPS: f64 = 40.0;
const WARM: f64 = 48.0;
const AGAIN: f64 = 60.0;
const HOLD: f64 = 68.0;
const DROP_2: f64 = 70.0;
const RUN: f64 = 86.0;
const UP: f64 = 94.0;
const END: f64 = 102.0;

const CHORDS: [&str; 8] = ["Fm", "Fm9", "Dbmaj7", "Dbmaj7", "Bbm7", "Bbm9", "Fm", "C7"];

// ---- words ---------------------------------------------------------------------

type Lines = [(f64, &'static str, &'static str)];

const STAIRS: &Lines = &[
    (0.0, "There's a light beneath the stairs", "c4:1? c4 ab4:1.5! g4:.5 f4:1 eb4:.5? f4:2"),
    (8.0, "no one ever put it there", "c4:1 c4 bb4:1.5! ab4:.5 g4:1 f4:.5? g4:2"),
    (16.0, "Put your ear against the floor", "c5:1! bb4 ab4:1.5! g4:.5 f4:1 eb4:.5? db4:2"),
    (24.0, "something's sleeping hear it snore", "f4:1 f4 ab4:1.5! g4:.5 f4:1! f4:.5? e4:2.5"),
];
const PIPES: &Lines = &[
    (0.0, "All the pipes are breathing slow", "c4:1 c4? ab4:1.5! g4:.5? f4:1! eb4:.5? f4:2"),
    (8.0, "something big is down below", "c4:1 c4? bb4:1.5! ab4:.5? g4:1! f4:.5? g4:2"),
    (16.0, "Put your hand against the wall", "c5:1! bb4 ab4:1.5! g4:.5 f4:1 eb4:.5? db4:2"),
    (24.0, "that is not the wind at all", "f4:1! f4 ab4:1.5! g4:.5 f4:1 f4:.5? e4:2.5!"),
];

fn lay(lines: &Lines) -> Notes {
    lines.iter().flat_map(|(at, words, tune)| lyrics(words, tune).at(*at)).collect()
}

/// A little box somebody left down there.
const BOX: &str = "
    c6:.5! ab5? f5? c6 . g5:1 .:.5 f5:.5? | .:1 eb6:.5! c6? ab5:1 .:1
    c6:.5! ab5? f5? db6 . c6:1 .:.5 ab5:.5? | .:1 f6:.5! db6? c6:1 .:1";

// ---- drums ---------------------------------------------------------------------

const K_1: &str = "X.........x.....|x..x......X.....|X.....x...x.....|X..x......x..x..";
const K_2: &str = "X..x......x...x.|x..x......X..x..|X.x...x...x.....|X..x..x...x.x.x.";
const S_1: &str = "........X.......|........X.......|........X.......|........X.....oo";
const GHOSTS: &str = "...-......-..-..|..-..-.......-..|...-......-..-..|..-..-...-...-..";
const H_1: &str = "x.o-x.oox.o.x.o-|x.o-x.o.x-o.xooo|x.o-x.oox.o.x.o-|x.o-x.o.x-o.x.x.";
const O_1: &str = "......x.........|..............x.|......x.........|................";
/// Twice as fast: everybody up the stairs.
const K_RUN: &str = "X.......X.x.....|X.....x.X.......|X.......X.x.....|X..x....X.x...x.";
const S_RUN: &str = "....X.......X...|....X.......X..o|....X.......X...|....X..o....X.oo";
const H_RUN: &str = "xoxoxoxoxoxoxoxo|xoxoxoxoxoxoxoxo";

fn lane(pattern: &str, key: u8, bars: f64, seed: u64) -> Notes {
    let period = pattern.bytes().filter(|c| *c != b'|').count() as f64 / 4.0;
    grid(pattern, key, 0.25).times((4.0 * bars / period).ceil() as usize, period).cut(0.0, 4.0 * bars).swing(0.25, 0.16).human(0.003, 0.08, seed)
}

/// `n` hits in `beats`, growing.
fn roll(key: u8, at: f64, beats: f64, n: usize) -> Notes {
    (0..n).map(|i| Note::new(at + beats * i as f64 / n as f64, beats / n as f64 * 0.8, key, 0.35 + 0.5 * i as f32 / n as f32)).collect()
}

/// Lay a sample so that it ends at `bar`.
fn into(s: &mut Composer, track: u64, bar: f64, seconds: f64, sample: &str, gain_db: f32) {
    let bars = seconds * BPM / 240.0;
    s.sample(track, bar - bars, bars, sample, gain_db);
}

const FIRST: [Phrase; 8] = [SNORE, TURNS_OVER, SNORE, DEEP, SNORE, TWITCH, SNORE, HOLE];
const TRIPLETS: [Phrase; 4] = [GALLOP, TURNS_OVER, GALLOP, TWITCH];
const SECOND: [Phrase; 8] = [WORDS, ANSWER, WORDS, HOLE, WORDS, ANSWER, TWITCH, HOLE];
const RUNNING: [Phrase; 4] = [ANSWER, GALLOP, WORDS, TWITCH];

struct Buses {
    drums: u64,
    bass: u64,
    air: u64,
    echo: u64,
    cellar: u64,
    plate: u64,
}

// ---------------------------------------------------------------------------------

fn build() -> Project {
    let mut s = Composer::new(SONG.title, BPM, "F", "minor");
    s.p.notes = "The bass is asleep and the wobble is its breath. Every word has its own “breath”, “rasp” and “mouth”: unfold the lanes of the track Sleeper, or open it and go into “breathing”.".into();
    for (at, name) in [
        (0.0, "The door"), (DOWN, "A light beneath the stairs"), (LISTEN, "Breathe in"), (DROP_1, "Asleep"), (GALLOPS, "Dreaming"),
        (WARM, "The pipes"), (AGAIN, "Breathe in"), (HOLD, "Hold it"), (DROP_2, "Awake"), (RUN, "Run"), (UP, "Upstairs"),
    ] {
        s.marker(at, name);
    }
    let to = buses(&mut s);
    // First in the list, so that it is what one sees first.
    let animal = s.p.add_track("Sleeper", TrackKind::Instrument, 0.78);
    s.p.set_instrument(animal, &sleeper::patch());
    let (kick, snare) = drums(&mut s, &to);
    bass(&mut s, &to, animal, kick, snare);
    voices(&mut s, &to);
    cellar(&mut s, &to, kick, snare);
    transitions(&mut s, &to);

    let m = s.fx(MASTER, "master", "");
    s.set(m, &[("glue", 0.12), ("density", 0.06), ("mono below", 120.0), ("width", 1.05), ("shave", 0.8), ("ceiling", -1.2)]);
    s.automate(MASTER, m, "loudness", &[
        (0.0, 2.0), (LISTEN, 2.0), (DROP_1 - 2.0, 5.0), (DROP_1 - 0.02, 3.0), (DROP_1, 7.0), (WARM - 0.02, 7.0), (WARM, 2.0), (AGAIN, 2.0), (HOLD - 2.0, 5.0), (DROP_2 - 0.02, 3.0), (DROP_2, 7.5), (UP - 0.02, 7.5), (UP, 2.0),
    ]);
    s.finish()
}

fn buses(s: &mut Composer) -> Buses {
    let b = Buses {
        drums: s.bus("Drums", 0.03),
        bass: s.bus("Bass", 0.78),
        air: s.bus("Everything else", 0.55),
        echo: s.bus("Echo", 0.48),
        cellar: s.bus("Cellar", 0.62),
        plate: s.bus("Snare plate", 0.1),
    };
    let glue = s.fx(b.drums, "glue", "Drum room");
    s.set(glue, &[("mix", 0.35), ("attack", 0.03)]);
    let clip = s.fx(b.drums, "clip", "Drum shaver");
    s.set(clip, &[("drive", 2.5), ("softness", 0.1)]);
    let echo = s.fx(b.echo, "echo", "Dark river");
    s.set(echo, &[("mix", 1.0), ("feedback", 0.5), ("low cut", 280.0), ("high cut", 4200.0), ("duck", 0.4)]);
    let hall = s.fx(b.cellar, "hall", "Stone vault");
    s.set(hall, &[("mix", 1.0), ("low cut", 200.0), ("high cut", 6500.0)]);
    let plate = s.fx(b.plate, "plate", "Snare plate");
    s.set(plate, &[("mix", 1.0), ("low cut", 260.0)]);
    s.send(b.echo, b.cellar, -12.0);
    b
}

/// Returns kick and snare, for side chains.
fn drums(s: &mut Composer, to: &Buses) -> (u64, u64) {
    let kick = s.synth("Kick", "kit.metal", "", 0.0);
    s.tweak(kick, &[("kick decay", 0.42), ("punch", 0.45), ("room", 0.0), ("glue", 0.0), ("drive", 0.15)]);
    // Three snares are one snare: wood, a crack and a room full of hands.
    let body = s.synth("Snare", "kit.metal", "", 0.02);
    s.tweak(body, &[("snare tune", 0.5), ("snare decay", 0.6), ("punch", 0.5), ("room", 0.0), ("glue", 0.0), ("drive", 0.2)]);
    let crack = s.synth("Snare crack", "kit.tight", "", 0.03);
    s.tweak(crack, &[("snare tune", 3.0), ("snare decay", 0.35), ("punch", 0.6), ("room", 0.0), ("glue", 0.0)]);
    let clap = s.synth("Hands", "kit.nine", "", 0.05);
    s.tweak(clap, &[("room", 0.0), ("glue", 0.0)]);
    let hats = s.synth("Hats", "kit.nine", "", 0.12);
    s.tweak(hats, &[("hats decay", 0.4), ("hats tune", 1.0), ("touch", 0.35), ("room", 0.0), ("glue", 0.0)]);
    let ghosts = s.synth("Rattling pans", "kit.perc", "", 0.09);
    let crash = s.synth("Crashes", "kit.metal", "", 0.15);
    s.tweak(crash, &[("room", 0.0), ("glue", 0.0)]);

    for (i, (at, bars, name, k, sn, h)) in [
        (DROP_1, 8.0, "Half time", K_1, S_1, H_1),
        (DROP_1 + 8.0, 8.0, "Half time, busier", K_2, S_1, H_1),
        (GALLOPS, 8.0, "Dreaming", K_1, S_1, H_1),
        (DROP_2, 8.0, "Awake", K_2, S_1, H_1),
        (DROP_2 + 8.0, 8.0, "Awake", K_2, S_1, H_1),
        (RUN, 8.0, "Up the stairs", K_RUN, S_RUN, H_RUN),
    ]
    .into_iter()
    .enumerate()
    {
        let seed = 300 + 10 * i as u64;
        s.clip(kick, at, bars, name, bars, lane(k, 36, bars, seed));
        let hits = lane(sn, 38, bars, seed + 1);
        s.clip(body, at, bars, name, bars, hits.clone());
        s.clip(crack, at, bars, name, bars, hits.clone());
        s.clip(clap, at, bars, name, bars, hits.into_iter().filter(|n| n.vel > 0.7).map(|n| Note { key: 39, ..n }).collect());
        let mut ticks = lane(h, 42, bars, seed + 2);
        if h == H_1 {
            ticks = ticks.with(lane(O_1, 46, bars, seed + 3).vel(0.7));
            // A triplet shake at the end of every fourth bar.
            for four in 0..(bars / 4.0) as usize {
                ticks.extend(roll(42, 16.0 * four as f64 + 7.0, 1.0, if four % 2 == 0 { 6 } else { 8 }));
            }
        }
        s.clip(hats, at, bars, name, bars, ticks);
        s.clip(ghosts, at, bars, name, bars, lane(GHOSTS, 56, bars, seed + 4).with(lane("..........o.....|....o...........", 37, bars, seed + 5)).vel(0.8));
        s.clip(crash, at, 2.0, "Crash", 2.0, vec![Note::new(0.0, 6.0, if i % 2 == 0 { 49 } else { 57 }, 0.9)]);
    }
    // Steps on the way down, and a heart.
    s.clip(ghosts, DOWN, 8.0, "One step at a time", 2.0, grid("x.......o.......|x.......o.....-.", 37, 0.25).human(0.02, 0.1, 340));
    s.clip(kick, LISTEN, 6.0, "Heart", 1.0, grid("X..o............", 36, 0.25).vel(0.75));
    s.clip(kick, AGAIN, 6.0, "Heart", 1.0, grid("X..o............", 36, 0.25).vel(0.75));
    for at in [LISTEN, AGAIN] {
        let rising = roll(38, 0.0, 16.0, 16).with(roll(38, 16.0, 4.0, 8)).with(roll(38, 20.0, 4.0, 16)).swell(0.35, 1.0);
        s.clip(crack, at, 6.0, "Knocking", 6.0, rising);
    }
    s.clip(hats, WARM + 4.0, 8.0, "Dripping", 2.0, lane("..o...o...o...o.|..o...o...o.-.o.", 42, 2.0, 350).vel(0.7));
    s.clip(kick, UP, 1.0, "The door shuts", 1.0, mel("c2:1!"));
    s.clip(crash, UP, 2.0, "The door shuts", 2.0, vec![Note::new(0.0, 6.0, 49, 0.8)]);

    let eq = s.fx(kick, "eq", "");
    s.set(eq, &[("low cut", 36.0), ("freq 1", 300.0), ("gain 1", -4.0), ("freq 3", 3800.0), ("gain 3", 2.0)]);
    let eq = s.fx(body, "eq", "");
    s.set(eq, &[("low cut", 130.0), ("freq 1", 195.0), ("gain 1", 4.0), ("q 1", 1.4), ("freq 2", 480.0), ("gain 2", -4.0)]);
    let eq = s.fx(crack, "eq", "");
    s.set(eq, &[("low cut", 900.0), ("high freq", 9000.0), ("high gain", 2.0)]);
    let eq = s.fx(clap, "eq", "");
    s.set(eq, &[("low cut", 600.0)]);
    for (t, low) in [(hats, 700.0), (ghosts, 500.0), (crash, 400.0)] {
        let eq = s.fx(t, "eq", "");
        s.set(eq, &[("low cut", low)]);
    }
    for (t, db, pan, plate) in [(kick, 0.0, 0.0, None), (body, -2.5, 0.0, Some(-11.0)), (crack, 0.5, 0.0, Some(-12.0)), (clap, -5.0, 0.0, Some(-10.0)), (hats, -3.5, 0.12, None), (ghosts, -5.0, -0.3, Some(-10.0)), (crash, -10.0, 0.0, None)] {
        s.route(t, to.drums);
        s.mix(t, db, pan);
        if let Some(db) = plate {
            s.send(t, to.plate, db);
        }
    }
    (kick, body)
}

fn bass(s: &mut Composer, to: &Buses, animal: u64, kick: u64, snare: u64) {
    let sub = s.synth("Foundations", "subline", "deep end", 0.72);
    s.tweak(sub, &[("wave", 0.1), ("cutoff", 180.0), ("attack", 0.004), ("release", 0.05), ("grit", 0.1), ("width", 0.0)]);
    s.track(sub).strip.width = 0.0;
    let d = s.instrument(animal);
    let mut moods: [snores::Points; 3] = [vec![(0.0, snores::BAR as f32)], vec![(0.0, 0.1)], vec![(0.0, 0.5)]];
    for (bar, name, script) in [(DROP_1, "Asleep", &FIRST[..]), (GALLOPS, "Dreaming", &TRIPLETS), (DROP_2, "Awake", &SECOND), (RUN, "Up the stairs", &RUNNING)] {
        let bars = 2.0 * script.len() as f64;
        s.clip(animal, bar, bars, name, bars, snores::spoken(script));
        s.clip(sub, bar, bars, name, bars, snores::ground(script));
        // Asleep again until the next time.
        for (all, (more, rest)) in moods.iter_mut().zip(snores::moods(script, bar).into_iter().zip([snores::BAR as f32, 0.1, 0.5])) {
            all.extend(more);
            all.push((bar + bars, rest));
        }
    }
    // Behind the door: one breath to the bar.
    for (bar, bars, name) in [(2.0, 21.0, "Behind the door"), (WARM, 18.0, "Behind the wall"), (UP + 1.0, 6.0, "Still there")] {
        s.clip(animal, bar, bars, name, bars, vec![Note::new(0.0, 4.0 * bars, key("f2"), 0.8)]);
    }
    s.clip(sub, WARM, 8.0, "The pipes", 8.0, mel("f1:7 .:1 db2:7 .:1 bb1:7 .:1 f1:3.5 .:.5 c2:3.5"));
    s.clip(sub, UP, 7.0, "Still there", 7.0, mel("f1:6! .:2 f1:6 .:2 f1:8?"));
    // Before the drop it breathes faster and faster, and then not at all.
    for at in [LISTEN, AGAIN] {
        for (i, pace) in [snores::HALF, snores::QUARTER, snores::EIGHTH, snores::TRIP8].into_iter().enumerate() {
            moods[0].push((at + 2.0 + i as f64, pace as f32));
        }
    }
    moods[0].sort_by(|a, b| a.0.total_cmp(&b.0));
    let [breath, rasp, mouth] = moods;
    s.switch(animal, d, "breath", &breath);
    s.switch(animal, d, "rasp", &rasp);
    s.switch(animal, d, "mouth", &mouth);
    s.track(animal).show_automation = true;
    s.automate(animal, d, "wheeze", &[(0.0, 0.9), (DROP_1 - 0.02, 0.9), (DROP_1, 0.12), (WARM - 0.02, 0.12), (WARM, 0.9), (DROP_2 - 0.02, 0.9), (DROP_2, 0.1), (UP, 0.1), (UP + 0.5, 0.9)]);
    s.automate(animal, d, "depth", &[
        (0.0, 1.6), (LISTEN, 1.8), (LISTEN + 6.0, 4.0), (DROP_1 - 0.02, 4.0), (DROP_1, 5.0), (WARM - 0.02, 5.6), (WARM, 1.4), (AGAIN, 1.8), (AGAIN + 6.0, 4.4),
        (DROP_2 - 0.02, 4.4), (DROP_2, 5.4), (UP - 0.02, 6.2), (UP, 1.4),
    ]);
    s.switch(animal, d, "ratio", &[(0.0, 1.0), (DROP_1 + 8.0, 0.0), (GALLOPS, 1.0), (DROP_2, 2.0), (RUN, 1.0)]);
    s.lane(animal, Target::Gain, &[
        (0.0, -20.0), (DOWN, -15.0), (LISTEN, -14.0), (LISTEN + 6.0, -5.0), (DROP_1 - 0.5, -5.0), (DROP_1, 1.0), (WARM - 0.02, 1.0), (WARM, -16.0), (AGAIN, -14.0), (AGAIN + 6.0, -5.0),
        (DROP_2 - 0.5, -5.0), (DROP_2, 1.0), (UP - 0.02, 1.0), (UP, -14.0), (UP + 7.0, -26.0),
    ]);

    let eq = s.fx(animal, "eq", "");
    s.set(eq, &[("low cut", 80.0), ("freq 2", 380.0), ("gain 2", -2.0), ("high cut", 14_000.0)]);
    for t in [sub, animal] {
        for (from, depth, release) in [(kick, 0.75, 0.1), (snare, 0.6, 0.1)] {
            let duck = s.fx(t, "duck", "Follow the kick track");
            s.set(duck, &[("depth", depth), ("release", release)]);
            s.sidechain(duck, from);
        }
        s.route(t, to.bass);
    }
    s.mix(sub, -2.0, 0.0);
    s.send(animal, to.cellar, -24.0);
    s.send(animal, to.echo, -60.0);
    // The last word of every fourth bar goes down the drain.
    let mut points = vec![(0.0, -60.0)];
    for at in [DROP_1 + 7.62, DROP_1 + 15.25, GALLOPS + 7.75, DROP_2 + 7.25, DROP_2 + 15.25, UP - 0.25] {
        points.extend([(at - 0.01, -60.0), (at, -8.0), (at + 0.2, -8.0), (at + 0.22, -60.0)]);
    }
    s.lane(animal, Target::Send(1), &points);
}

fn voices(s: &mut Composer, to: &Buses) {
    let singer = s.synth("On the stairs", "singer", "ada, by the lamp", 0.93);
    s.tweak(singer, &[("breath", 0.25), ("double", 0.15), ("presence", 4.0)]);
    s.clip(singer, DOWN, 8.0, "A light beneath the stairs", 8.0, lay(STAIRS));
    s.clip(singer, WARM, 8.0, "All the pipes", 8.0, lay(PIPES));
    let child = s.synth("Her echo", "singer", "almost a whisper", 0.86);
    s.clip(child, DOWN + 4.0, 4.0, "(hear it snore)", 4.0, lyrics("(hear it snore)", "f5:1 f5:.5? e5:2").at(13.0));
    s.clip(child, WARM + 4.0, 4.0, "(not the wind)", 4.0, lyrics("(not the wind)", "f5:1! ab5:.5? g5:1.5").at(13.0));
    // The one who gives the orders, and the breath everybody takes.
    let deep = s.synth("The cellar itself", "anatomy", "under the stairs", 0.66);
    s.tweak(deep, &[("phrasing", 0.0)]);
    let lungs = s.synth("Everybody's lungs", "anatomy", "wind through a keyhole", 0.5);
    for (at, hold) in [(LISTEN + 6.0, false), (AGAIN + 6.0, true)] {
        s.clip(deep, at, 2.0, "Breathe in", 2.0, lyrics("Breathe in", "f2:1.25! c3:2!"));
        s.clip(lungs, at + 1.0, 1.0, "In", 1.0, vec![Note::new(0.6, 2.9, 70, 0.95).lyric("[HH AA]")]);
        if hold {
            s.clip(deep, HOLD, 2.0, "Hold it", 2.0, lyrics("hold it hold it", "f2:1! f2:.75 .:2.25 ab2:1! f2:.75"));
        }
    }
    s.clip(deep, UP - 0.5, 1.5, "Out", 1.5, lyrics("and out", "ab2:.75 f2:3!").at(1.25));
    s.clip(singer, UP + 2.0, 4.0, "There's a light", 4.0, lyrics("There's a light beneath the stairs", "c4:1? c4 ab4:1.5! g4:.5 f4:1 eb4:.5? f4:3"));
    // While it plays, one word at the end of every eight bars.
    for (bar, word, tune) in [(DROP_1 + 7.0, "in", "c3:1!"), (DROP_1 + 15.0, "out", "f2:1.5!"), (DROP_2 + 7.0, "awake", "ab2:.5! f2:1.25!"), (DROP_2 + 15.0, "run", "f2:1.5!")] {
        s.clip(deep, bar, 1.0, word, 1.0, lyrics(word, tune).at(2.25));
    }
    for (t, db, pan, cellar, echo) in [(singer, -3.0, 0.0, -13.0, -20.0), (child, -8.0, 0.3, -6.0, -10.0), (deep, -1.0, 0.0, -14.0, -16.0), (lungs, -7.0, 0.0, -14.0, -60.0)] {
        let eq = s.fx(t, "eq", "");
        s.set(eq, &[("low cut", if t == deep { 60.0 } else { 160.0 })]);
        s.mix(t, db, pan);
        s.send(t, to.cellar, cellar);
        s.send(t, to.echo, echo);
    }
}

/// Everything else that is down there.
fn cellar(s: &mut Composer, to: &Buses, kick: u64, snare: u64) {
    let hum = s.synth("Boiler", "tangle", "harbour", 0.6);
    s.clip(hum, 0.0, 22.0, "Boiler", 8.0, mel("(f2 c3):31 .:1"));
    s.clip(hum, WARM, 18.0, "Boiler", 8.0, mel("(f2 c3):15 .:1 (bb2 f3):7 .:1 (f2 c3):7 .:1"));
    s.clip(hum, UP, 7.0, "Boiler", 7.0, mel("(f2 c3):26"));

    let pad = s.synth("Dark", "haze", "long shadow", 0.57);
    s.clip(pad, 4.0, 4.0, "Dark", 4.0, voicing(&["Fm9", "Dbmaj7"], 60, 8.0).gate(0.97));
    s.clip(pad, DOWN, 8.0, "Dark", 8.0, voicing(&CHORDS, 60, 4.0).gate(0.98));
    s.clip(pad, LISTEN, 6.0, "Dark", 6.0, mel("(f3 c4 g4 ab4):12 (gb3 db4 f4 bb4):12").swell(0.7, 1.0));
    s.clip(pad, WARM, 12.0, "Dark", 8.0, voicing(&CHORDS, 60, 4.0).gate(0.98));
    s.clip(pad, AGAIN, 6.0, "Dark", 6.0, mel("(f3 c4 g4 ab4):12 (gb3 db4 f4 bb4):12").swell(0.7, 1.0));

    let piano = s.synth("Piano upstairs", "grand", "felt at midnight", 0.4);
    s.clip(piano, WARM, 12.0, "Upstairs", 8.0, arp(&CHORDS, 62, 4.0, 1.0, &[0, 2, 3, 1]).vel(0.75).human(0.02, 0.08, 400));
    s.clip(piano, UP + 1.0, 5.0, "Upstairs", 5.0, mel("(f3 c4 ab4):4 (f3 db4 ab4):4 (f3 c4 g4):8?").human(0.02, 0.06, 401));

    let toy = s.synth("Music box", "glass", "music box", 0.45);
    s.clip(toy, 0.0, 8.0, "Somebody left it running", 4.0, mel(BOX).vel(0.7));
    s.clip(toy, LISTEN, 6.0, "Somebody left it running", 4.0, mel(BOX).vel(0.6));
    s.clip(toy, WARM + 8.0, 10.0, "Somebody left it running", 4.0, mel(BOX).vel(0.75));
    s.clip(toy, RUN, 8.0, "Still running", 4.0, mel(BOX));
    s.clip(toy, UP + 2.0, 5.0, "Running down", 5.0, mel("c6:.5! ab5? f5? c6 . g5:1.5 .:1 f5:1? .:2 eb6:1 c6:2? .:2 ab5:3?").vel(0.6));

    // The chord that says where we are, once every four bars.
    let stab = s.synth("Lamp swings", "haze", "paper planes", 0.5);
    for (bar, bars) in [(DROP_1, 16.0), (GALLOPS, 8.0), (DROP_2, 16.0), (RUN, 8.0)] {
        s.clip(stab, bar, bars, "Lamp swings", 4.0, mel("(f4 ab4 c5 g5):.4! .:3.1 (f4 ab4 c5 g5):.25? .:8.25 (gb4 bb4 db5 f5):.4 .:3.6"));
    }
    // Two notes far up, for the second time.
    let siren = s.synth("Teeth on glass", "prism", "torn silk", 0.34);
    s.clip(siren, DROP_1 + 8.0, 8.0, "Teeth", 4.0, mel(".:6.5 c6:.5! db6:1! .:6.5 ab5:.5 c6:1!"));
    s.clip(siren, DROP_2, 16.0, "Teeth", 4.0, mel(".:2.5 f6:.5! gb6:.5 f6:.5 .:2.5 c6:.5! db6:1! .:2.5 f6:.5! gb6:.5 f6:.5 .:2 ab5:.5! c6 ab5:1"));
    s.clip(siren, RUN, 8.0, "Teeth", 4.0, mel("f5:3 gb5:1 f5:2 c5:2 | ab5:3 gb5:1 f5:4"));

    for (t, db, pan, low, hall, echo) in [
        (hum, -14.0, 0.0, 60.0, -16.0, None), (pad, -11.0, 0.0, 180.0, -12.0, None), (piano, 4.0, -0.2, 160.0, -10.0, Some(-16.0)), (toy, -12.0, 0.2, 500.0, -9.0, Some(-12.0)),
        (stab, -8.0, -0.1, 260.0, -8.0, Some(-9.0)), (siren, -20.0, 0.15, 500.0, -9.0, Some(-9.0)),
    ] {
        let eq = s.fx(t, "eq", "");
        s.set(eq, &[("low cut", low), ("freq 1", 330.0), ("gain 1", -2.5)]);
        s.route(t, to.air);
        s.send(t, to.cellar, hall);
        if let Some(db) = echo {
            s.send(t, to.echo, db);
        }
        s.mix(t, db, pan);
    }
    for (from, depth) in [(kick, 0.45), (snare, 0.5)] {
        let duck = s.fx(to.air, "duck", "Follow the kick track");
        s.set(duck, &[("depth", depth), ("release", 0.14)]);
        s.sidechain(duck, from);
    }
}

fn transitions(s: &mut Composer, to: &Buses) {
    let sweeps = s.audio("Draught", 0.52);
    into(s, sweeps, DOWN, 3.2, "factory/fx/reverse crash long", -16.0);
    for end in [DROP_1 - 1.0, HOLD - 1.0] {
        into(s, sweeps, end, 8.0, "factory/fx/riser air 8s", -15.0);
    }
    into(s, sweeps, AGAIN + 6.0, 4.0, "factory/fx/riser tone 4s", -20.0);
    for at in [GALLOPS, WARM, RUN, UP] {
        into(s, sweeps, at, 1.9, "factory/fx/reverse crash", -13.0);
    }
    let hits = s.audio("Doors", 0.72);
    s.sample(hits, 0.0, 3.0, "factory/fx/impact deep", -10.0);
    s.sample(hits, DOWN, 3.0, "factory/fx/impact wide", -16.0);
    for at in [DROP_1, GALLOPS, DROP_2, RUN] {
        s.sample(hits, at, 2.0, "factory/fx/impact metal", -13.0);
    }
    s.sample(hits, DROP_1 - 1.0, 1.0, "factory/fx/tape stop", -15.0);
    s.sample(hits, WARM, 2.0, "factory/fx/sub drop long", -9.0);
    s.sample(hits, HOLD + 0.5, 1.0, "factory/fx/impact deep", -18.0);
    s.sample(hits, UP, 3.0, "factory/fx/impact deep", -8.0);
    s.sample(hits, END - 1.0, 1.0, "factory/fx/impact deep", -20.0);
    for t in [sweeps, hits] {
        s.send(t, to.cellar, -10.0);
    }
}
