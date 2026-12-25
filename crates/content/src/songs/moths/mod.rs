//! Moths at the Transformer: slow electronics, 88 bpm, G minor.
//!
//! The lowest G there is hums at 49 Hz, as the mains nearly do. Over it the
//! tune goes round one note like a moth round a lamp. Halfway the power goes,
//! and what goes on whistling is a filter with nothing going into it.
//!
//! Hum, floor, legs, filament and kettle are five of the same synth, and it is
//! soldered, not calculated: see `synth` and `boards`.

use innards_song::*;

use super::Song;
use crate::compose::*;

mod boards;
mod synth;

pub const SONG: Song = Song {
    id: "moths",
    title: "Moths at the Transformer",
    style: "slow electronics",
    blurb: "Five synths soldered out of transistors. Open “Filament”, then its filter, then the ladder, and watch the current climb. The kettle has no oscillators at all.",
    hue: 0.09,
    build,
};

const BPM: f64 = 88.0;

// Sections, in bars.
const LEGS: f64 = 8.0;
const THEME: f64 = 16.0;
const LIFT: f64 = 32.0;
const CUT: f64 = 40.0;
const BACK: f64 = 52.0;
const FULL: f64 = 60.0;
const FULL_LIFT: f64 = 68.0;
const OUT: f64 = 76.0;
const END: f64 = 83.0;

/// A chord to the bar.
const ROUND: [&str; 8] = ["Gm9", "Gm9", "Ebmaj7", "Ebmaj7", "Cm9", "Cm9", "Abmaj7", "D7b9"];
const HIGHER: [&str; 8] = ["Ebmaj9", "F", "Gm", "Bb/D", "Ebmaj9", "F", "Dm7", "D7"];

// ---- the tune --------------------------------------------------------------------

const CIRCLING: &str = "
    d5:1.5! eb5:.5~ d5:.5~ bb4:.5 a4:1 | bb4:2.75 .:1.25
    d5:1.5! eb5:.5~ d5:.5~ bb4:.5 g4:1 | f4:2.5 g4:.5? bb4:1
    eb5:1.5! f5:.5~ eb5:.5~ d5:.5 c5:1 | g4:2 .:1 c5:1?
    c5:1.5! d5:.5~ c5:.5~ ab4:.5 g4:1 | f#4:1.5 a4:.5 c5:1 eb5:.9~ .:.1";
const CLOSER: &str = "
    d5:1.5! eb5:.5~ d5:.5~ bb4:.5 d5:1 | g5:2.5 f5:.5~ d5:.9 .:.1
    eb5:1.5! f5:.5~ eb5:.5~ d5:.5 bb4:1 | g4:2.25 .:.25 bb4:.5? d5:1
    eb5:1.5! f5:.5~ eb5:.5~ d5:.5 c5:1 | g5:2 .:1 g5:1?
    ab5:1.5! g5:.5~ eb5:.5~ c5:.5 d5:1 | c5:1 a4:.5 f#4:.5 a4:1 c5:.9~ .:.1";
const UP_THERE: &str = "
    g5:2.5! f5:.5~ eb5:.5 d5:.5 | f5:1.5 c5:.5 a4:1.75 .:.25
    bb4:1 d5:1 g5:1.5! a5:.5~ | bb5:2.5! a5:.5~ f5:1
    g5:2.5! f5:.5~ eb5:.5 d5:.5 | f5:1 a5:1 c6:1.9!~ .:.1
    a5:2 f5:1 d5:1 | f#5:3! .:1";
/// The same, but it doesn't come down.
const INTO_IT: &str = "
    g5:2.5! f5:.5~ eb5:.5 d5:.5 | f5:1.5 c5:.5 a4:1.75 .:.25
    bb4:1 d5:1 g5:1.5! a5:.5~ | bb5:2.5! a5:.5~ f5:1
    g5:2.5! bb5:.5~ d6:1~ | c6:1.5! a5:.5~ f5:1.9 .:.1
    a5:1.5! bb5:.5~ a5:.5~ f5:.5 d5:1 | bb5:1! a5:1~ f#5:1.9~ .:.1";

// ---- underneath ------------------------------------------------------------------

/// Root, fifth, ninth, tenth and seventh of a chord.
fn steps(sym: &str) -> [u8; 5] {
    match sym {
        "Gm9" | "Gm" => ["g2", "d3", "a3", "bb3", "f3"],
        "Ebmaj7" | "Ebmaj9" => ["eb2", "bb2", "f3", "g3", "d3"],
        "Cm9" => ["c2", "g2", "d3", "eb3", "bb2"],
        "Abmaj7" => ["ab2", "eb3", "bb3", "c4", "g3"],
        "D7b9" | "D7" => ["d2", "a2", "eb3", "f#3", "c3"],
        "F" => ["f2", "c3", "g3", "a3", "c3"],
        "Bb/D" => ["d2", "bb2", "c3", "f3", "bb2"],
        "Dm7" => ["d2", "a2", "e3", "f3", "c3"],
        _ => panic!("no legs for {sym}"),
    }
    .map(key)
}

/// Sixteen legs to the bar.
fn legs(chords: &[&str], seed: u64) -> Notes {
    const WALK: [usize; 16] = [0, 0, 1, 0, 3, 0, 2, 1, 0, 0, 1, 0, 3, 2, 4, 1];
    const WEIGHT: [f32; 16] = [1.0, 0.45, 0.6, 0.45, 0.95, 0.4, 0.7, 0.5, 0.85, 0.45, 0.6, 0.45, 0.95, 0.65, 0.75, 0.5];
    let mut out = Notes::new();
    for (bar, sym) in chords.iter().enumerate() {
        let k = steps(sym);
        for i in 0..16 {
            let mut n = Note::new(bar as f64 * 4.0 + i as f64 * 0.25, 0.17, k[WALK[i]], WEIGHT[i]);
            // Now and then two legs at once.
            n.slide = i == 6 || (i == 14 && bar % 2 == 1);
            out.push(n);
        }
    }
    out.swing(0.25, 0.1).human(0.0, 0.08, seed)
}

/// The bottom of every chord, as low as it goes.
fn floor(chords: &[&str]) -> Notes {
    let mut out = Notes::new();
    for (bar, sym) in chords.iter().enumerate() {
        let (low, step) = match *sym {
            "Gm9" | "Gm" => ("g1", "d2"),
            "Ebmaj7" | "Ebmaj9" => ("eb1", "bb1"),
            "Cm9" => ("c2", "g1"),
            "Abmaj7" => ("ab1", "eb2"),
            "F" => ("f1", "c2"),
            "Bb/D" => ("d2", "f1"),
            "Dm7" => ("d2", "a1"),
            _ => ("d1", "a1"),
        };
        let line = if bar % 2 == 0 {
            format!("{low}:1.35! .:.15 {low}:.8? .:.2 {low}:1.4! .:.1")
        } else {
            format!("{low}:1.35! .:.15 {low}:.8? .:.2 {low}:.9! {step}:.5~ .:.1")
        };
        out.extend(mel(&line).at(4.0 * bar as f64));
    }
    out
}

// ---- drums -----------------------------------------------------------------------

const KICK: &str = "X.....x...x.....|X.....x...x..o..";
const KICK_FULL: &str = "X.....x...x..o..|X..o..x...x...x.";
const SNARE: &str = "....X.......X...|....X.......X..-";
const HATS: &str = "x.o-x.o.x.o-x.oo|x.o-x.o.x-o.x.o-";
const HATS_FULL: &str = "xooxo-oxxoo-xo-o|xooxo-oxx-ooxoxo";
const OPEN: &str = "..............x.|......x.........";
const GHOSTS: &str = "..-....-.-....-.|..-...--.-...-..";

fn beat(pattern: &str, key: u8, bars: f64, seed: u64) -> Notes {
    let period = pattern.bytes().filter(|c| *c != b'|').count() as f64 / 4.0;
    grid(pattern, key, 0.25).times((4.0 * bars / period).ceil() as usize, period).cut(0.0, 4.0 * bars).swing(0.25, 0.14).human(0.004, 0.1, seed)
}

/// Wings: `n` strokes that come nearer and go away.
fn flutter(at: f64, beats: f64, n: usize, near: f32) -> Notes {
    let one = |i: usize| {
        let x = (i as f32 + 0.5) / n as f32;
        Note::new(at + beats * i as f64 / n as f64, 0.05, 42, (near * (x * std::f32::consts::PI).sin()).max(0.03))
    };
    (0..n).map(one).collect()
}

/// `n` strokes of the snare in `len` beats.
fn roll(at: f64, len: f64, n: usize, from: f32, to: f32) -> Notes {
    (0..n).map(|i| Note::new(at + len * i as f64 / n as f64, 0.1, 38, from + (to - from) * i as f32 / n as f32)).collect()
}

struct Buses {
    drums: u64,
    echo: u64,
    hall: u64,
    plate: u64,
}

// ----------------------------------------------------------------------------------

fn build() -> Project {
    let mut s = Composer::new(SONG.title, BPM, "G", "minor");
    s.p.notes = "Hum, Floor, Legs, Filament and Kettle are the same synth with its pots in other places, and all of it is electronics: open one, go into “filter”, open the ladder and swap a part while it plays.\n\
        The Kettle's oscillators are turned down. What whistles is the resonance of its ladder, and the keyboard tunes it."
        .into();
    for (at, name) in [
        (0.0, "Fifty hertz"), (LEGS, "Legs"), (THEME, "Round the lamp"), (THEME + 8.0, "Closer"), (LIFT, "Up there"), (CUT, "The power goes"),
        (BACK, "It comes back"), (FULL, "Into the light"), (FULL_LIFT, "All the way in"), (OUT, "Fifty hertz"),
    ] {
        s.marker(at, name);
    }
    let to = buses(&mut s);
    let kick = drums(&mut s, &to);
    voltage(&mut s, &to, kick);
    around(&mut s, &to, kick);
    transitions(&mut s, &to);
    // The soldered ones first, so that they are what one sees first.
    for name in ["Hum", "Floor", "Legs", "Kettle", "Filament"] {
        let i = s.p.tracks.iter().position(|t| t.name == name).expect("just made it");
        let t = s.p.tracks.remove(i);
        s.p.tracks.insert(0, t);
    }
    let m = s.fx(MASTER, "master", "");
    s.set(m, &[("glue", 0.12), ("density", 0.05), ("mono below", 110.0), ("width", 1.05), ("ceiling", -1.2)]);
    s.automate(MASTER, m, "loudness", &[
        (0.0, 2.0), (THEME - 0.02, 3.0), (THEME, 3.6), (CUT - 0.02, 4.0), (CUT, 3.0), (FULL - 0.02, 3.5), (FULL, 4.8), (OUT - 0.02, 4.8), (OUT + 1.0, 2.5),
    ]);
    s.finish()
}

fn buses(s: &mut Composer) -> Buses {
    let b = Buses { drums: s.bus("Drums", 0.02), echo: s.bus("Echo", 0.5), hall: s.bus("Switchyard", 0.6), plate: s.bus("Plate", 0.08) };
    let glue = s.fx(b.drums, "glue", "Drum room");
    s.set(glue, &[("mix", 0.4), ("attack", 0.03)]);
    let clip = s.fx(b.drums, "clip", "Drum shaver");
    s.set(clip, &[("drive", 2.0), ("softness", 0.15)]);
    let echo = s.fx(b.echo, "echo", "Dark river");
    s.set(echo, &[("mix", 1.0), ("feedback", 0.52), ("low cut", 260.0), ("high cut", 4500.0), ("duck", 0.35)]);
    let hall = s.fx(b.hall, "hall", "Stone vault");
    s.set(hall, &[("mix", 1.0), ("low cut", 220.0), ("high cut", 7000.0)]);
    let plate = s.fx(b.plate, "plate", "Snare plate");
    s.set(plate, &[("mix", 1.0), ("low cut", 250.0)]);
    s.send(b.echo, b.hall, -12.0);
    b
}

/// Returns the kick, for side chains.
fn drums(s: &mut Composer, to: &Buses) -> u64 {
    let kick = s.synth("Kick", "breadboard", "first power-up", 0.0);
    s.tweak(kick, &[("kick tune", 5.0), ("kick decay", 4.0), ("kick click", 6.5)]);
    let snare = s.synth("Snare", "kit.tight", "", 0.02);
    s.tweak(snare, &[("snare tune", -1.0), ("snare decay", 0.6), ("punch", 0.55), ("room", 0.0), ("glue", 0.0)]);
    let clap = s.synth("Relay", "kit.nine", "", 0.05);
    s.tweak(clap, &[("room", 0.0), ("glue", 0.0)]);
    let hats = s.synth("Hats", "kit.nine", "", 0.12);
    s.tweak(hats, &[("hats decay", 0.45), ("touch", 0.4), ("room", 0.0), ("glue", 0.0)]);
    let ticks = s.synth("Contacts", "kit.perc", "", 0.09);
    let wings = s.synth("Wings", "kit.perc", "", 0.16);
    let crash = s.synth("Crash", "kit.metal", "", 0.15);
    s.tweak(crash, &[("room", 0.0), ("glue", 0.0)]);

    for (i, (at, bars, name, k, h)) in [
        (THEME, 8.0, "Round the lamp", KICK, HATS),
        (THEME + 8.0, 8.0, "Closer", KICK, HATS),
        (LIFT, 7.5, "Up there", KICK_FULL, HATS_FULL),
        (FULL, 8.0, "Into the light", KICK_FULL, HATS_FULL),
        (FULL_LIFT, 8.0, "All the way in", KICK_FULL, HATS_FULL),
    ]
    .into_iter()
    .enumerate()
    {
        let seed = 700 + 10 * i as u64;
        s.clip(kick, at, bars, name, bars, beat(k, 36, bars, seed));
        let hits = beat(SNARE, 38, bars, seed + 1);
        s.clip(snare, at, bars, name, bars, hits.clone());
        s.clip(clap, at, bars, name, bars, hits.into_iter().filter(|n| n.vel > 0.7).map(|n| Note { key: 39, ..n }).collect());
        let mut top = beat(h, 42, bars, seed + 2).with(beat(OPEN, 46, bars, seed + 3).vel(0.75));
        // A short circuit at the end of every fourth bar.
        for four in 0..(bars / 4.0) as usize {
            top.extend((0..6).map(|i| Note::new(16.0 * four as f64 + 15.0 + i as f64 / 6.0, 0.1, 42, 0.35 + 0.08 * i as f32)));
        }
        s.clip(hats, at, bars, name, bars, top);
        s.clip(ticks, at, bars, name, bars, beat(GHOSTS, 37, bars, seed + 4));
        s.clip(crash, at, 2.0, "Crash", 2.0, vec![Note::new(0.0, 6.0, if i % 2 == 0 { 49 } else { 57 }, 0.8)]);
    }
    s.clip(hats, LEGS + 4.0, 4.0, "Legs", 4.0, beat("..o...o...o...o.|..o...o...o.-.oo", 42, 4.0, 760).swell(0.4, 1.0));
    s.clip(kick, LEGS + 4.0, 4.0, "Legs", 4.0, beat("X...............|X.........o.....", 36, 4.0, 761).vel(0.85));
    let knocks = grid("X...X...X...X...|X...X...X...X...|X...X...X...X...|X.X.X.X.", 36, 0.25).swell(0.55, 1.0);
    s.clip(kick, BACK + 4.0, 3.5, "It comes back", 3.5, knocks);
    s.clip(hats, BACK + 2.0, 5.5, "It comes back", 5.5, beat(HATS, 42, 5.5, 762).swell(0.3, 1.0));
    s.clip(snare, FULL - 2.0, 1.5, "It comes back", 1.5, roll(0.0, 4.0, 16, 0.12, 0.45).with(roll(4.0, 2.0, 16, 0.45, 0.8)));
    // They are there before anything else is.
    for (bar, bars, seed) in [(0.0, 14.0, 771), (CUT + 1.0, 14.0, 772), (OUT, 6.0, 773)] {
        let mut r = innards_dsp::Rng::new(seed);
        let (mut all, mut at) = (Notes::new(), 1.0);
        while at < 4.0 * bars - 3.0 {
            let len = 0.6 + 1.6 * r.unit() as f64;
            all.extend(flutter(at, len, (len * 17.0) as usize, 0.25 + 0.6 * r.unit()));
            at += len + 0.5 + 3.5 * r.unit() as f64;
        }
        s.clip(wings, bar, bars, "Wings", bars, all);
    }
    let round: Vec<(f64, f32)> = (0..=4 * END as usize).map(|i| (i as f64 / 4.0, 0.75 * (i as f32 * 0.9).sin())).collect();
    s.lane(wings, Target::Pan, &round);

    let eq = s.fx(kick, "eq", "");
    s.set(eq, &[("low cut", 38.0), ("freq 1", 300.0), ("gain 1", -3.0), ("freq 3", 3500.0), ("gain 3", 2.5)]);
    for (t, low) in [(snare, 130.0), (clap, 700.0), (hats, 600.0), (ticks, 500.0), (wings, 1200.0), (crash, 400.0)] {
        let eq = s.fx(t, "eq", "");
        s.set(eq, &[("low cut", low)]);
    }
    for (t, db, pan, plate) in [
        (kick, -5.0, 0.0, None), (snare, -1.0, 0.0, Some(-10.0)), (clap, -5.0, 0.0, Some(-9.0)), (hats, 2.5, 0.15, None), (ticks, 5.0, -0.35, Some(-8.0)), (wings, -7.5, 0.0, None),
        (crash, -9.0, 0.0, Some(-14.0)),
    ] {
        if t != wings {
            s.route(t, to.drums);
        }
        s.mix(t, db, pan);
        if let Some(db) = plate {
            s.send(t, to.plate, db);
        }
    }
    s.send(wings, to.hall, -9.0);
    kick
}

/// The five that are soldered.
fn voltage(s: &mut Composer, to: &Buses, kick: u64) {
    let patch = synth::old_voltage();
    let mut soldered = |name: &str, hue: f32, knobs: &[(&str, f32)]| {
        let t = s.p.add_track(name, TrackKind::Instrument, hue);
        let d = s.p.set_instrument(t, &patch);
        s.set(d, knobs);
        (t, d)
    };
    let (filament, light) = soldered("Filament", 0.09, &[
        ("cutoff", 900.0), ("contour", 1.9), ("resonance", 3.5), ("f decay", 0.9), ("f sustain", 0.55), ("sustain", 1.0), ("release", 0.3), ("detune", 8.0), ("vibrato", 0.1), ("touch", 0.3),
    ]);
    let (kettle, _) = soldered("Kettle", 0.47, &[
        ("level 1", 0.0), ("level 2", 0.0), ("noise", 0.12), ("cutoff", 262.0), ("contour", 0.0), ("resonance", 10.0), ("key follow", 1.0), ("vibrato", 0.14), ("attack", 0.03), ("sustain", 1.0),
        ("release", 0.5), ("touch", 0.2), ("level", -8.0),
    ]);
    let (walk, joints) = soldered("Legs", 0.13, &[
        ("cutoff", 60.0), ("contour", 2.0), ("resonance", 6.2), ("f decay", 0.24), ("f sustain", 0.05), ("decay", 0.5), ("sustain", 0.4), ("release", 0.08), ("wave 2", 2.0), ("width", 0.35),
        ("interval", -12.0), ("key follow", 0.35), ("touch", 0.6),
    ]);
    let (low, _) = soldered("Floor", 0.03, &[
        ("wave 1", 0.45), ("cutoff", 180.0), ("contour", 1.6), ("resonance", 1.0), ("key follow", 0.3), ("f decay", 0.5), ("sustain", 0.95), ("release", 0.06),
        ("drift", 1.0), ("level 1", 1.0), ("level 2", 0.0), ("touch", 0.25),
    ]);
    let (hum, coil) = soldered("Hum", 0.0, &[
        ("range", 1.0), ("wave 2", 2.0), ("cutoff", 90.0), ("contour", 0.0), ("LFO", 0.8), ("cycle", 1.0), ("resonance", 4.5), ("attack", 1.2), ("sustain", 1.0), ("release", 1.5), ("detune", 7.0),
        ("level 1", 0.9), ("level 2", 0.8), ("touch", 0.0),
    ]);

    // Hum: the note the building is tuned to.
    s.clip(hum, 0.0, 15.5, "Fifty hertz", 15.5, mel("g2:62"));
    s.clip(hum, CUT, 12.0, "Fifty hertz", 12.0, mel("g2:16 eb2:8~ c2:8~ g2:16~"));
    s.clip(hum, OUT, 6.0, "Fifty hertz", 6.0, mel("g2:23"));
    s.automate(hum, coil, "cutoff", &[
        (0.0, 80.0), (6.0, 240.0), (LEGS + 4.0, 380.0), (LEGS + 7.5, 120.0), (CUT, 70.0), (CUT + 8.0, 190.0), (BACK - 0.2, 900.0), (BACK, 60.0), (OUT, 220.0), (OUT + 5.0, 50.0),
    ]);
    s.automate(hum, coil, "LFO", &[(0.0, 0.5), (LEGS, 1.3), (THEME, 0.5), (CUT, 0.3), (CUT + 6.0, 1.0), (BACK, 2.2), (OUT, 1.0), (OUT + 6.0, 0.2)]);
    // Two bars, one, a half, a quarter, an eighth: it wants to come back.
    s.switch(hum, coil, "cycle", &[(0.0, 1.0), (LEGS, 2.0), (CUT, 1.0), (CUT + 6.0, 2.0), (CUT + 8.0, 3.0), (CUT + 10.0, 4.0), (CUT + 11.0, 5.0), (OUT, 1.0)]);

    for (bar, bars, chords, name) in [
        (THEME, 8.0, &ROUND, "Round the lamp"), (THEME + 8.0, 8.0, &ROUND, "Closer"), (LIFT, 7.5, &HIGHER, "Up there"), (FULL, 8.0, &ROUND, "Into the light"), (FULL_LIFT, 8.0, &HIGHER, "All the way in"),
    ] {
        s.clip(low, bar, bars, name, bars, floor(chords).cut(0.0, 4.0 * bars));
    }
    s.clip(low, OUT, 3.0, "Fifty hertz", 3.0, mel("g1:10!"));

    // Legs: the whole song is somebody opening and closing this one filter.
    s.clip(walk, 4.0, 4.0, "Legs", 4.0, legs(&["Gm9"; 4], 800));
    for (bar, bars, chords, name, seed) in [
        (LEGS, 8.0, &ROUND, "Legs", 801), (THEME, 8.0, &ROUND, "Round the lamp", 802), (THEME + 8.0, 8.0, &ROUND, "Closer", 803), (LIFT, 7.5, &HIGHER, "Up there", 804),
        (BACK, 7.5, &ROUND, "It comes back", 805), (FULL, 8.0, &ROUND, "Into the light", 806), (FULL_LIFT, 8.0, &HIGHER, "All the way in", 807),
    ] {
        s.clip(walk, bar, bars, name, bars, legs(chords, seed).cut(0.0, 4.0 * bars));
    }
    s.clip(walk, OUT, 5.0, "Fifty hertz", 5.0, legs(&["Gm9"; 5], 808).swell(1.0, 0.4));
    s.automate(walk, joints, "cutoff", &[
        (4.0, 60.0), (LEGS, 95.0), (THEME - 0.5, 420.0), (THEME, 190.0), (THEME + 7.0, 360.0), (THEME + 8.0, 250.0), (LIFT - 0.5, 600.0), (LIFT, 420.0), (LIFT + 7.4, 950.0), (BACK, 50.0),
        (BACK + 4.0, 200.0), (BACK + 7.4, 1700.0), (FULL, 380.0), (FULL + 7.5, 650.0), (FULL_LIFT, 560.0), (OUT - 0.5, 1300.0), (OUT, 420.0), (OUT + 5.0, 45.0),
    ]);
    s.automate(walk, joints, "contour", &[
        (4.0, 1.2), (LEGS, 1.8), (THEME, 3.0), (LIFT, 3.8), (LIFT + 7.4, 4.2), (BACK, 1.0), (BACK + 7.4, 3.4), (FULL, 4.0), (OUT, 3.6), (OUT + 5.0, 1.0),
    ]);
    s.automate(walk, joints, "resonance", &[(4.0, 5.0), (THEME, 6.0), (LIFT, 6.6), (BACK, 5.0), (BACK + 7.4, 8.2), (FULL, 6.4), (OUT - 0.5, 7.2), (OUT + 5.0, 4.5)]);

    for (bar, name, tune) in [
        (THEME, "Round the lamp", CIRCLING), (THEME + 8.0, "Closer", CLOSER), (LIFT, "Up there", UP_THERE), (FULL, "Into the light", CLOSER), (FULL_LIFT, "All the way in", INTO_IT),
    ] {
        s.clip(filament, bar, 8.0, name, 8.0, mel(tune));
    }
    s.clip(filament, OUT, 4.0, "Fifty hertz", 4.0, mel("g5:3.5! f5:.5~ d5:1~ bb4:1~ g4:7~"));
    s.automate(filament, light, "cutoff", &[
        (THEME, 520.0), (THEME + 8.0, 800.0), (LIFT - 0.1, 1000.0), (LIFT, 1200.0), (CUT - 1.0, 1700.0), (CUT, 300.0), (FULL, 950.0), (FULL_LIFT, 1300.0), (OUT - 0.5, 2300.0), (OUT, 1500.0),
        (OUT + 3.0, 160.0),
    ]);
    // Two sawtooths that drift apart as it gets brighter.
    s.automate(filament, light, "detune", &[(THEME, 5.0), (LIFT - 0.02, 7.0), (LIFT, 11.0), (FULL, 9.0), (OUT, 14.0), (OUT + 3.0, 4.0)]);

    // Kettle: the tune again, from a filter with nothing in it.
    s.clip(kettle, CUT + 2.0, 8.0, "Nobody at home", 8.0, mel(CIRCLING).vel(0.85));
    s.clip(kettle, OUT + 3.0, 3.0, "Nobody at home", 3.0, mel(".:2 d5:1.5 eb5:.5~ d5:.5~ bb4:.5 g4:4"));

    for (t, knobs) in [
        (hum, &[("low cut", 30.0), ("freq 1", 280.0), ("gain 1", -2.0)][..]),
        (low, &[("low cut", 26.0)][..]),
        (walk, &[("low cut", 95.0), ("freq 1", 260.0), ("gain 1", -2.0)][..]),
        (filament, &[("low cut", 170.0), ("freq 2", 2600.0), ("gain 2", 1.0)][..]),
        (kettle, &[("low cut", 300.0)][..]),
    ] {
        let eq = s.fx(t, "eq", "");
        s.set(eq, knobs);
    }
    let wide = s.fx(filament, "chorus", "");
    s.set(wide, &[("mix", 0.25)]);
    for (t, depth, release) in [(low, 0.7, 0.14), (walk, 0.5, 0.16)] {
        let duck = s.fx(t, "duck", "Follow the kick track");
        s.set(duck, &[("depth", depth), ("release", release)]);
        s.sidechain(duck, kick);
    }
    for (t, db, pan, hall, echo) in [
        (hum, -11.0, 0.0, Some(-18.0), None), (low, -5.5, 0.0, None, None), (walk, -0.5, -0.12, Some(-17.0), Some(-13.0)), (filament, -9.0, 0.05, Some(-11.0), Some(-10.0)),
        (kettle, -13.0, 0.15, Some(-5.0), Some(-8.0)),
    ] {
        s.mix(t, db, pan);
        for (bus, db) in [(to.hall, hall), (to.echo, echo)] {
            if let Some(db) = db {
                s.send(t, bus, db);
            }
        }
    }
    s.track(low).strip.width = 0.0;
    s.track(walk).show_automation = true;
}

/// What stands round it in the dark.
fn around(s: &mut Composer, to: &Buses, kick: u64) {
    let night = s.synth("Dark", "haze", "long shadow", 0.62);
    for (bar, chords) in [(LEGS, &ROUND), (THEME, &ROUND), (THEME + 8.0, &ROUND), (LIFT, &HIGHER), (CUT + 2.0, &ROUND), (FULL, &ROUND), (FULL_LIFT, &HIGHER)] {
        // They hang on the same wire as everything else.
        s.clip(night, bar, if bar == LIFT { 7.5 } else { 8.0 }, "Dark", 8.0, voicing(chords, 58, 4.0).gate(0.97));
    }
    s.clip(night, OUT, 5.0, "Dark", 5.0, mel("(g3 bb3 d4 a4):19"));
    let strings = s.synth("Pylons", "silk", "cold cathedral", 0.55);
    s.clip(strings, LIFT, 7.5, "Up there", 8.0, voicing(&HIGHER, 67, 4.0).gate(0.97));
    s.clip(strings, BACK, 7.5, "It comes back", 7.5, mel("(d4 g4 a4):16 (eb4 g4 c5):8 (d4 f#4 c5):6").swell(0.5, 1.0));
    s.clip(strings, FULL_LIFT, 8.0, "All the way in", 8.0, voicing(&HIGHER, 67, 4.0).gate(0.97));
    let keys = s.synth("Kitchen, by torchlight", "tines", "", 0.4);
    let slow: Notes = voicing(&ROUND, 57, 4.0).into_iter().map(|n| Note { vel: 0.42, ..n }).collect();
    s.clip(keys, CUT + 2.0, 8.0, "By torchlight", 8.0, slow.gate(0.95).strum(0.06).human(0.02, 0.1, 820));
    let short: Notes = voicing(&ROUND, 60, 4.0).into_iter().map(|n| Note { len: beats(0.6), vel: 0.5, ..n }).collect();
    s.clip(keys, THEME + 8.0, 8.0, "Closer", 8.0, short.at(1.5).strum(0.02).human(0.01, 0.1, 821));
    s.clip(keys, OUT + 1.0, 4.0, "By torchlight", 4.0, mel("(g3 d4 a4 bb4):7 .:1 (g3 d4 f4 a4):8?").vel(0.6).strum(0.08));
    let sparks = s.synth("Sparks", "glass", "crystal bell", 0.17);
    s.clip(sparks, 2.0, 6.0, "Sparks", 6.0, mel(".:3.5 d6:.25? a6:.25? .:7 bb6:.5? .:5.25 g6:.25? d7:.25?").vel(0.7));
    for bar in [LIFT, FULL_LIFT] {
        s.clip(sparks, bar, 8.0, "Sparks", 8.0, arp(&HIGHER, 79, 4.0, 0.5, &[0, 2, 1, 3, 2, 4, 1, 3]).thin(0.62, 830 + bar as u64).vel(0.6));
    }
    for (t, db, pan, low, hall, echo) in [
        (night, -6.5, 0.0, 170.0, -12.0, None), (strings, -9.5, 0.0, 240.0, -10.0, None), (keys, -4.0, -0.2, 160.0, -10.0, Some(-13.0)), (sparks, -7.0, 0.3, 700.0, -7.0, Some(-8.0)),
    ] {
        let eq = s.fx(t, "eq", "");
        s.set(eq, &[("low cut", low), ("freq 1", 330.0), ("gain 1", -2.5)]);
        s.mix(t, db, pan);
        s.send(t, to.hall, hall);
        if let Some(db) = echo {
            s.send(t, to.echo, db);
        }
    }
    let duck = s.fx(night, "duck", "Follow the kick track");
    s.set(duck, &[("depth", 0.4), ("release", 0.2)]);
    s.sidechain(duck, kick);
}

/// Lay a sample so that it ends at `bar`.
fn into(s: &mut Composer, track: u64, bar: f64, seconds: f64, sample: &str, gain_db: f32) {
    let bars = seconds * BPM / 240.0;
    s.sample(track, bar - bars, bars, sample, gain_db);
}

fn transitions(s: &mut Composer, to: &Buses) {
    let air = s.audio("Night", 0.66);
    for (from, pieces, db) in [(0.0, 6, -14.0), (CUT, 5, -13.0), (OUT, 3, -14.0)] {
        // Seven seconds each, one fading into the next.
        for i in 0..pieces {
            let id = s.sample(air, from + 2.15 * i as f64, 2.5, "factory/fx/night air", db);
            if let Some(Content::Audio(a)) = s.p.clip_mut(id).map(|c| &mut c.content) {
                (a.fade_in, a.fade_out) = (if i == 0 { 0.4 } else { 1.0 }, if i + 1 == pieces { 3.0 } else { 1.0 });
            }
        }
    }
    let sweeps = s.audio("Draught", 0.52);
    into(s, sweeps, THEME, 3.2, "factory/fx/reverse crash long", -15.0);
    into(s, sweeps, LIFT, 1.9, "factory/fx/reverse crash", -15.0);
    into(s, sweeps, FULL - 0.5, 8.0, "factory/fx/riser air 8s", -16.0);
    into(s, sweeps, FULL_LIFT, 1.9, "factory/fx/reverse crash", -15.0);
    let hits = s.audio("Breakers", 0.7);
    s.sample(hits, THEME, 3.0, "factory/fx/impact deep", -11.0);
    s.sample(hits, CUT - 0.5, 1.0, "factory/fx/tape stop", -12.0);
    s.sample(hits, CUT, 3.0, "factory/fx/sub drop long", -8.0);
    s.sample(hits, FULL, 3.0, "factory/fx/impact deep", -8.0);
    s.sample(hits, FULL_LIFT, 2.0, "factory/fx/impact wide", -14.0);
    s.sample(hits, OUT, 3.0, "factory/fx/impact deep", -10.0);
    s.send(sweeps, to.hall, -14.0);
    s.send(hits, to.hall, -16.0);
}
