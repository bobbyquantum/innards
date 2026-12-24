//! Missed the Last Bus: ska, 148 bpm, G minor and B flat, finally C.
//!
//! The bus leaves in the first bars and the bass has to walk home, four steps
//! to the bar. The guitar plays nothing but the “and”; three horns do the
//! laughing. In the last chorus everybody starts to run.

use innards_song::*;

use super::Song;
use crate::compose::*;

mod bus;

pub const SONG: Song = Song {
    id: "ska",
    title: "Missed the Last Bus",
    style: "ska",
    blurb: "The bus is gone, so the bass walks home, four steps to the bar. Open “Last bus” and drive it yourself.",
    hue: 0.12,
    build,
};

const BPM: f64 = 148.0;
/// Running for it.
const LATE: f64 = 164.0;

// Sections, in bars.
const RIFF_1: f64 = 8.0;
const VERSE_1: f64 = 16.0;
const CHORUS_1: f64 = 32.0;
const RIFF_2: f64 = 40.0;
const VERSE_2: f64 = 44.0;
const CHORUS_2: f64 = 60.0;
const BONE: f64 = 68.0;
const SAX: f64 = 76.0;
const HUSH: f64 = 84.0;
const CHORUS_3: f64 = 92.0;
const RIFF_3: f64 = 108.0;
const STOP: f64 = 116.0;
const END: f64 = 120.0;

/// Everything is written in A minor and C and played two lower, until the
/// last chorus.
const HOME: i32 = -2;

// ---- harmony -------------------------------------------------------------------

const RIFF: [&str; 8] = ["Am", "Am", "Dm", "E7", "Am", "Am", "E7", "Am"];
const VERSE: [&str; 16] = ["Am", "Am", "Dm", "Dm", "G", "G", "C", "E7", "Am", "Am", "Dm", "Dm", "F", "F", "G", "G7"];
const CHORUS: [&str; 8] = ["C", "G", "Am", "F", "C", "G", "F", "C"];
const BONE_CHORDS: [&str; 8] = ["Am", "Am", "Dm", "Dm", "G", "G", "C", "E7"];
const SAX_CHORDS: [&str; 8] = ["Am", "Am", "Dm", "Dm", "F", "F", "E7", "E7"];
const HUSH_CHORDS: [&str; 8] = ["Am", "Am", "F", "E7", "Am", "Am", "F", "G"];

// ---- words ---------------------------------------------------------------------

type Lines = [(f64, &'static str, &'static str)];

/// (beat, words, tune); pickups lie before the bar.
const WORDS_1: &Lines = &[
    (-1.0, "The last bus left at ten", "e3:1 a3:1! c4:1 b3:.5 a3 e4:1.75!"),
    (7.0, "I saw the lights go round the bend", "d4:1? f4:1! e4:.5 d4:1! c4:.5 d4:1! c4:.5? a3:1.5!"),
    (15.0, "My coat is full of rain", "g3:1 b3:1! d4:1 c4:.5 b3 d4:1.75!"),
    (23.0, "my shoes are talking once again", "d4:1? e4:1! d4:.5 e4:1! c4:.5 d4:1! b3:.5? b3:1.5!"),
    (31.0, "The driver waved goodbye", "e3:1 a3:1! c4:1 b3:.5! c4 e4:1.75!"),
    (39.0, "he looked me in the eye", "d4:1? f4:1! e4:1 d4:.5 e4 f4:1.75!"),
    (48.0, "Nobody rides for free", "f4:1! e4:.5 c4 d4:1! c4 a3:1.75!"),
    (56.0, "so it's the pavement and it's me", "g3:1! b3:.5 b3 d4:1! d4:.5 e4:1 f4:.5 g4:2.5!"),
];
const WORDS_2: &Lines = &[
    (-1.0, "The fox behind the bins", "e3:1 a3:1! c4:1 b3:.5 a3 e4:1.75!"),
    (7.0, "looked at my shoes and gave a grin", "d4:1! f4:1 e4:.5 d4:1! c4:.5 d4:1! c4:.5? a3:1.5!"),
    (15.0, "The moon was in the lake", "g3:1 b3:1! d4:1 c4:.5 b3 d4:1.75!"),
    (23.0, "the baker's light was wide awake", "d4:1? e4:1! d4:.5 e4:1! c4:.5 d4:1! b3:.5? b3:1.5!"),
    (31.0, "I counted every door", "e3:1 a3:1! c4:1 b3:.5! c4 e4:1.75!"),
    (39.0, "from ninety nine to sixty four", "d4:1? f4:1! e4:.5 f4:1! d4:.5 e4:1! d4:.5? f4:1.5!"),
    (47.0, "The wind came out to sing", "c4:1? f4:1! e4:1 d4:.5! c4 a3:1.75!"),
    (55.0, "and both my feet began to swing", "g3:1 b3:1! b3:.5 d4:1! d4:.5 e4:1! f4:.5 g4:2.5!"),
];
const HOOK: &Lines = &[
    (0.0, "Walk it", "e4:.5! g4:1!"),
    (4.0, "Walk it home", "d4:.5! e4 g4:1!"),
    (8.0, "Left foot right foot on my own", "e4:1! c4 e4! g4 f4:.5 e4 c4:2!"),
    (16.0, "Walk it", "e4:.5! g4:1!"),
    (20.0, "Walk it slow", "d4:.5! e4 g4:1!"),
    (24.0, "only two more miles to go", "f4:.5 e4 f4:1! g4! f4 e4:.5 c4:2.25!"),
];
/// He gets there at last, and so does the bus.
const HOOK_LAST: &Lines = &[
    (0.0, "Walk it", "e4:.5! g4:1!"),
    (4.0, "Walk it home", "d4:.5! e4 g4:1!"),
    (8.0, "Left foot right foot garden gate", "e4:1! c4 e4! g4 f4:.5 e4 c4:2!"),
    (16.0, "Walk it", "e4:.5! g4:1!"),
    (20.0, "Walk it straight", "d4:.5! e4 g4:1!"),
    (24.0, "here comes the morning bus too late", "f4:.5 f4 f4 g4:1! g4:.5 g4:1! e4:.5 c4:2.5!"),
];
/// The street answers: (beat, words, chord, lengths).
const STREET: &[(f64, &str, &str)] = &[
    (2.0, "Walk it", "(e4 g4 c5):.5! (e4 g4 c5):.9!"),
    (6.0, "Walk it home", "(d4 g4 b4):.5! (d4 g4 b4) (d4 g4 b4):.9!"),
    (18.0, "Walk it", "(e4 g4 c5):.5! (e4 g4 c5):.9!"),
];
const HUSH_WORDS: &Lines = &[
    (0.0, "Quiet now the street's asleep", "e3:1! e3:.5 g3:1.5! .:1 g3:.5 c4:1! b3:.5 a3:2!"),
    (16.0, "only the bass and both my feet", "e3:1! e3:.5 g3 a3:1.5! .:.5 g3:.5 f3:1! e3:.5 e3:2!"),
];

fn lay(lines: &Lines) -> Notes {
    lines.iter().flat_map(|(at, words, tune)| lyrics(words, tune).at(4.0 + at)).collect()
}

/// The same line on the next tone of the chord above it.
fn above(line: Notes, chords: &[&str]) -> Notes {
    line.into_iter()
        .map(|n| {
            let tones = chord(chords[bar_of(&n) % chords.len()]).1;
            Note { key: (n.key + 3..n.key + 10).find(|k| tones.contains(&(k % 12))).unwrap_or(n.key), ..n }
        })
        .collect()
}

/// The bar a note belongs to: whoever comes early is already in the next one.
fn bar_of(n: &Note) -> usize {
    ((n.start as f64 / beats(1.0) as f64 + 0.5) / 4.0) as usize
}

// ---- the horns -----------------------------------------------------------------

/// What everybody whistles afterwards.
const LAUGH: &str = "
    a4:.5! a4? .:.5 c5 . e5:1! .:.5 | d5:.5 c5? .:.5 b4 . a4:1! .:.5
    f5:.5! f5? .:.5 e5 . d5:1! .:.5 | e5:.5 d5? .:.5 c5 b4:1.5! .:.5
    a4:.5! a4? .:.5 c5 . e5:1! .:.5 | d5:.5 c5? .:.5 b4 . a4:1! .:.5
    f5:.5! e5 d5 c5? b4:1! g#4 | a4:.5! e5? .:.5 a5:.5! .:2";
/// Between the lines of the verse, four bars at a time.
const NUDGE: &str = ".:5.5 a4:.25! a4? c5:.5! .:1.5 | .:6.5 f5:.25! f5? d5:.5! .:.5";
const NUDGE_G: &str = ".:5.5 b4:.25! b4? d5:.5! .:1.5 | .:6.5 e5:.25! e5? d5:.5! .:.5";
const NUDGE_F: &str = ".:5.5 c5:.25! c5? f5:.5! .:1.5 | .:8";
const CHEER: &str = "
    .:3.5 g5:.25! g5? | .:3.5 g5:.25! g5? | .:.5 a4 c5 e5! . e5:.5? d5 c5 | a4:1.5! c5:.5 f5:1! .:1
    .:3.5 g5:.25! g5? | .:3.5 g5:.25! g5? | a4:.5! . c5 . f5:1! e5:.5 d5 | e5:.5! . e5 d5? c5:1! .:1";

const BONE_SOLO: &str = "
    .:.5 e4:.5 a4:1! a4:.5? g4 e4:1 | c4:.5 d4? e4:1.5! .:1.5
    .:.5 d4:.5 f4:1! f4:.5? e4 d4:1 | a3:.5 c4? d4:2! .:1
    .:.5 d4:.5 g4! g4? b4:1! a4:.5 g4? | d4:1! .:.5 b3:.5? d4 f4 d4:1
    e4:.5! e4? . c4 e4 g4:1! e4:.5 | g#4:1.5! e4:.5~ b3:1! .:1";
const SAX_SOLO: &str = "
    a4:.5! c5 e5 d5? c5 a4? g4 e4 | a4:1.5! .:.5 a4:.5 c5 d5 d#5?
    e5:.5! d5? a4 f5:1! e5:.5? d5 a4 | c5:.5 d5:1.5! .:1 a4:.5? c5
    f5:1! f5:.5? e5 c5 a4? c5 d5 | c5:.5! a4? f4:1 .:.5 a4 c5 e5
    g#5:1.5! f5:.5 e5 d5 b4? g#4 | b4:.5 d5 e5:2! .:1";

/// Three players on one tune: the others take the next tones of the chord
/// below it, the trombone an octave further down if it would be crowded.
fn three(tune: Notes, chords: &[&str]) -> [Notes; 3] {
    let below = |n: &Note, from: u8| {
        let tones = chord(chords[bar_of(n) % chords.len()]).1;
        (from - 9..=from - 3).rev().find(|k| tones.contains(&(k % 12))).unwrap_or(from - 5)
    };
    let second: Notes = tune.iter().map(|n| Note { key: below(n, n.key), ..n.clone() }).collect();
    let third = second.iter().map(|n| Note { key: below(n, n.key), ..n.clone() }).map(|n| Note { key: if n.key > 60 { n.key - 12 } else { n.key }, ..n }).collect();
    [tune, second, third]
}

// ---- rhythm section --------------------------------------------------------------

/// Swing of the whole band, in parts of an eighth.
const SWING: f64 = 0.14;

/// Four steps to the bar: up the chord and down again when it stays, and a
/// half step into the next one when it goes.
fn walk(chords: &[&str], after: &str, seed: u64) -> Notes {
    let root = |c: &str| nearest(chord(c).0, 36.0) as i32;
    let mut out = Vec::new();
    let mut second = false;
    for (i, c) in chords.iter().enumerate() {
        let next = chords.get(i + 1).copied().unwrap_or(after);
        let (r, to) = (root(c), root(next));
        let tones = chord(c).1;
        let third = if tones.contains(&((r + 3) as u8 % 12)) { 3 } else { 4 };
        let sixth = if third == 3 { 10 } else { 9 };
        let stays = next == *c && !second;
        let mut steps = match (stays, second) {
            (true, _) => [r, r + third, r + 7, r + sixth],
            (false, true) => [r + 12, r + sixth, r + 7, 0],
            (false, false) if i % 2 == 0 => [r, r + third, r + 7, 0],
            (false, false) => [r, r + 7, r + third, 0],
        };
        if steps[3] == 0 {
            steps[3] = if steps[2] > to { to + 1 } else { to - 1 };
        }
        second = stays;
        for (beat, k) in steps.into_iter().enumerate() {
            let short = i % 4 == 3 && beat == 3;
            let vel = if beat % 2 == 0 { 0.92 } else { 0.8 };
            out.push(Note::new(4.0 * i as f64 + beat as f64, if short { 0.4 } else { 0.88 }, k as u8, vel));
            if short {
                out.push(Note::new(4.0 * i as f64 + 3.5, 0.36, k as u8, 0.6));
            }
        }
    }
    out.swing(0.5, SWING).human(0.012, 0.06, seed)
}

/// Every “and” and nothing else.
fn skank(chords: &[&str], center: u8, len: f64, seed: u64) -> Notes {
    let mut out = Vec::new();
    for (bar, keys) in voice_lead(chords, center).iter().enumerate() {
        for beat in 0..4 {
            let vel = if beat % 2 == 1 { 0.92 } else { 0.78 };
            out.extend(keys.iter().map(|k| Note::new((4 * bar + beat) as f64 + 0.5, len, *k, vel)));
        }
    }
    out.swing(0.5, SWING).human(0.007, 0.06, seed)
}

/// The left hand of the organ runs around the right one.
fn bubble(chords: &[&str], seed: u64) -> Notes {
    let mut out = Vec::new();
    let (low, high) = (voice_lead(chords, 55), voice_lead(chords, 67));
    for (bar, (low, high)) in low.iter().zip(&high).enumerate() {
        for beat in 0..4 {
            let at = (4 * bar + beat) as f64;
            for (step, len, keys, vel) in [(0.0, 0.3, &low[..2], 0.45), (0.5, 0.28, &high[..], 0.8)] {
                out.extend(keys.iter().map(|k| Note::new(at + step, len, *k, vel)));
            }
        }
    }
    out.swing(0.5, SWING).human(0.007, 0.07, seed)
}

/// Four bars per lane, sixteenths.
struct Beat {
    foot: &'static str,
    stick: &'static str,
    snare: &'static str,
    hats: &'static str,
    open: &'static str,
}

/// Foot and stick together on two and four.
const STROLL: Beat = Beat {
    foot: "....X.......X...|....X.......X...|....X.......X...|....X.......X.x.",
    stick: "....X.......X...|....X.......X...|....X.......X...|....X.....o.X...",
    snare: "................|................|................|................",
    hats: "x.X.x.X.x.X.x.X.|x.X.x.X.x.X.x.Xo|x.X.x.X.x.X.x.X.|x.X.x.X.x.X.x...",
    open: "................|................|................|..............x.",
};
const MARCH: Beat = Beat {
    foot: "X.......X.x.....|X.......X.......|X.......X.x.....|X.......X.....x.",
    stick: "................|................|................|................",
    snare: "....X.......X...|....X.......X..-|....X.......X...|....X..-....X.oo",
    hats: "x...x...x...x...|x...x...x...x...|x...x...x...x...|x...x...x...x...",
    open: "..X...X...X...X.|..X...X...X...X.|..X...X...X...X.|..X...X...X.....",
};
const STAMP: Beat = Beat {
    foot: "X...X...X...X...|X...X...X...X...|X...X...X...X...|X...X...X...X.x.",
    stick: "................|................|................|................",
    snare: "....X.......X...|....X..-....X.-.|....X.......X...|....X..-..X.X.XX",
    hats: "x...x...x...x...|x...x...x...x...|x...x...x...x...|x...x...x...x...",
    open: "..X...X...X...X.|..X...X...X...X.|..X...X...X...X.|..X...X...X.....",
};
/// Half as fast, and on the third beat only.
const TIPTOE: Beat = Beat {
    foot: "........X.......|........X.......|........X.......|........X.....x.",
    stick: "........X.......|........X....-..|........X.......|........X..-....",
    snare: "................|................|................|................",
    hats: "..x...x...x...x.|..x...x...x.o.x.|..x...x...x...x.|..x...x...x.....",
    open: "................|................|................|..............x.",
};

fn lane(pattern: &str, key: u8, bars: f64, seed: u64) -> Notes {
    grid(pattern, key, 0.25).times((bars / 4.0).ceil() as usize, 16.0).cut(0.0, 4.0 * bars).swing(0.5, SWING).human(0.006, 0.08, seed)
}

/// Two beats of timbales, and four.
const TUMBLE: &str = "f#4:.25! f#4? f#4 f4! . f4 f4:.5!";
const TUMBLE_LONG: &str = "f#4:.25! f#4? f#4 f#4! . f#4 f4! f4? f4 f4! f#4 f#4 f4:.5! f4:.5!";

// ---------------------------------------------------------------------------------

fn build() -> Project {
    let mut s = Composer::new(SONG.title, BPM, "Bb", "major");
    s.p.notes = "The bass walks four steps to every bar and never stops until the street falls asleep. “Last bus” is a whole diesel engine: hold a key and turn “throttle”.".into();
    // The last sixteen bars are run, not walked.
    let bar = s.p.bar();
    s.p.tempo.push(TempoPoint { tick: (CHORUS_3 as i64 + 8) * bar, bpm: BPM, glide: true });
    s.p.tempo.push(TempoPoint::new(STOP as i64 * bar, LATE));

    let drums = s.bus("Drum bus", 0.0);
    let brass = s.bus("Horn section", 0.13);
    let band = s.bus("Band", 0.3);
    let voices = s.bus("Voices", 0.9);
    let room = s.bus("Town hall", 0.55);
    let echo = s.bus("Tape echo", 0.47);
    let spring = s.bus("Spring tank", 0.6);

    let lead = s.synth("Walker", "singer", "rook, gravel road", 0.95);
    let friend = s.synth("Upstairs window", "singer", "juno, top of the bill", 0.86);
    let street = s.synth("Whole street", "choral", "whole stadium", 0.8);
    let trumpet = s.synth("Trumpet", "horns", "city stabs", 0.13);
    s.tweak(trumpet, &[("instrument", 0.0), ("players", 0.0), ("scoop", 0.3), ("fall", 0.0), ("brightness", 1.5)]);
    let sax = s.synth("Tenor sax", "wind", "back alley sax", 0.17);
    s.tweak(sax, &[("room", 0.12), ("attack", 0.02)]);
    let bone = s.synth("Trombone", "horns", "city stabs", 0.09);
    s.tweak(bone, &[("instrument", 1.0), ("players", 0.0), ("scoop", 0.8), ("vibrato", 0.2)]);
    let guitar = s.synth("Off-beat guitar", "strum", "clean single coil", 0.33);
    s.tweak(guitar, &[("strum", 0.012), ("palm mute", 0.12), ("release", 0.04), ("tone", 2.0), ("room", 0.05)]);
    let piano = s.synth("Pub piano", "grand", "corner saloon", 0.38);
    let organ = s.synth("Organ", "drawbar", "squabble", 0.42);
    let bass = s.synth("Walking bass", "upright", "round-wound pop", 0.03);
    s.tweak(bass, &[("bottom", 2.5), ("definition", 2.0), ("evenness", 0.6), ("release", 0.05), ("room", 0.04)]);
    let kick = s.synth("Kick", "kit.tight", "", 0.0);
    let snare = s.synth("Snare and stick", "kit.tight", "", 0.02);
    s.tweak(snare, &[("snare tune", 2.5), ("punch", 0.35), ("room", 0.12)]);
    let hats = s.synth("Hats", "kit.tight", "", 0.05);
    s.tweak(hats, &[("hats decay", 0.55)]);
    let timbales = s.synth("Timbales", "kit.perc", "", 0.07);
    let steps = s.synth("Footsteps", "kit.perc", "", 0.7);
    let bell = s.synth("Bus bell", "glass", "crystal bell", 0.5);
    let bus = s.p.add_track("Last bus", TrackKind::Instrument, 0.03);
    s.p.set_instrument(bus, &bus::patch());

    for t in [kick, snare, hats, timbales] {
        s.route(t, drums);
    }
    for t in [trumpet, sax, bone] {
        s.route(t, brass);
    }
    for t in [guitar, piano, organ] {
        s.route(t, band);
    }
    for t in [lead, friend, street] {
        s.route(t, voices);
    }

    // ---- bass, guitar, keys ----
    let parts: [(f64, &[&str], &str, &str, i32); 11] = [
        (RIFF_1, &RIFF, "Am", "Walking", HOME),
        (VERSE_1, &VERSE, "C", "Station Road", HOME),
        (CHORUS_1, &CHORUS, "Am", "Left foot, right foot", HOME),
        (RIFF_2, &RIFF[..4], "Am", "Walking", HOME),
        (VERSE_2, &VERSE, "C", "Station Road", HOME),
        (CHORUS_2, &CHORUS, "Am", "Left foot, right foot", HOME),
        (BONE, &BONE_CHORDS, "Am", "Past the brass shop", HOME),
        (SAX, &SAX_CHORDS, "Am", "Down the back alley", HOME),
        (CHORUS_3, &CHORUS, "C", "Faster", 0),
        (CHORUS_3 + 8.0, &CHORUS, "Am", "Running", 0),
        (RIFF_3, &RIFF, "Am", "Running", 0),
    ];
    for (i, (at, chords, after, name, up)) in parts.into_iter().enumerate() {
        let (n, seed) = (chords.len() as f64, 100 + 10 * i as u64);
        s.clip(bass, at, n, name, n, walk(chords, after, seed).up(up));
        s.clip(guitar, at, n, name, n, skank(chords, 66, 0.2, seed + 1).up(up));
        s.clip(organ, at, n, name, n, bubble(chords, seed + 2).up(up));
        if ![VERSE_1, BONE].contains(&at) {
            s.clip(piano, at, n, name, n, skank(chords, 60, 0.24, seed + 3).with(skank(chords, 72, 0.24, seed + 3)).up(up));
        }
    }
    // The bass alone, from the bus stop.
    s.clip(bass, 4.0, 4.0, "Home it is, then", 4.0, walk(&["Am", "Am", "Dm", "E7"], "Am", 90).up(HOME));
    s.clip(guitar, 6.0, 2.0, "Home it is, then", 2.0, skank(&["Dm", "E7"], 66, 0.2, 91).up(HOME));
    // Everybody is asleep.
    const TIPTOE_BASS: &str = "
        a2:1.5! .:.5 e2:.5 g2 a2:.75 .:.25 | .:1 a2:.5! c3? a2:1 g2:.5 e2
        f2:1.5! .:.5 c2:.5 e2 f2:.75 .:.25 | e2:1! g#2:.5 b2 e2:1 .:1
        a2:1.5! .:.5 e2:.5 g2 a2:.75 .:.25 | .:1 a2:.5! c3? a2:1 g2:.5 e2
        f2:1.5! .:.5 c2:.5 e2 f2:.75 .:.25 | g2:.5! .:3.5";
    s.clip(bass, HUSH, 8.0, "On tiptoe", 8.0, mel(TIPTOE_BASS).swing(0.5, SWING).human(0.012, 0.05, 95).up(HOME));
    let slow = |center: u8| -> Notes {
        voice_lead(&HUSH_CHORDS[..7], center).iter().enumerate().flat_map(|(i, keys)| [1.0, 3.0].map(|b| keys.iter().map(move |k| Note::new(4.0 * i as f64 + b, 0.22, *k, 0.8)))).flatten().collect()
    };
    s.clip(guitar, HUSH, 8.0, "On tiptoe", 8.0, slow(66).human(0.01, 0.05, 96).up(HOME));
    s.clip(organ, HUSH, 7.0, "On tiptoe", 7.0, voicing(&HUSH_CHORDS[..7], 62, 4.0).gate(0.95).vel(0.6).up(HOME));

    // ---- horns ----
    // Trumpet on top, sax in the middle, trombone underneath.
    let blow = |s: &mut Composer, at: f64, bars: f64, name: &str, tune: Notes, chords: &[&str], up: i32| {
        for (i, (t, part)) in [trumpet, sax, bone].into_iter().zip(three(tune, chords)).enumerate() {
            s.clip(t, at, bars, name, bars, part.swing(0.5, SWING).human(0.012, 0.05, at as u64 + 31 * i as u64).up(up));
        }
    };
    blow(&mut s, RIFF_1, 8.0, "The street laughs", mel(LAUGH), &RIFF, HOME);
    blow(&mut s, RIFF_2, 4.0, "The street laughs", mel(LAUGH).cut(0.0, 16.0), &RIFF, HOME);
    blow(&mut s, RIFF_3, 8.0, "Last laugh", mel(LAUGH), &RIFF, 0);
    // They wait half a verse before they say anything.
    blow(&mut s, VERSE_1 + 8.0, 4.0, "Nudge", mel(NUDGE), &VERSE[8..12], HOME);
    blow(&mut s, VERSE_1 + 12.0, 4.0, "Nudge", mel(NUDGE_F), &VERSE[12..], HOME);
    blow(&mut s, VERSE_2, 4.0, "Nudge", mel(NUDGE), &VERSE[..4], HOME);
    blow(&mut s, VERSE_2 + 4.0, 4.0, "Nudge", mel(NUDGE_G), &VERSE[4..8], HOME);
    blow(&mut s, VERSE_2 + 8.0, 4.0, "Nudge", mel(NUDGE), &VERSE[8..12], HOME);
    blow(&mut s, VERSE_2 + 12.0, 4.0, "Nudge", mel(NUDGE_F), &VERSE[12..], HOME);
    for (at, up) in [(CHORUS_1, HOME), (CHORUS_2, HOME), (CHORUS_3, 0), (CHORUS_3 + 8.0, 0)] {
        blow(&mut s, at, 8.0, "Cheer", mel(CHEER), &CHORUS, up);
    }
    // While one of them stands up, the others keep pushing.
    const PUSH: &str = ".:3.5 a4:.5! | .:8 | .:3.5 d5:.5! | .:8";
    let push = |chords: &[&str]| three(mel(PUSH).cut(0.0, 32.0), chords);
    let [high, middle, _] = push(&BONE_CHORDS);
    s.clip(trumpet, BONE, 8.0, "Push", 8.0, high.up(HOME));
    s.clip(sax, BONE, 8.0, "Push", 8.0, middle.up(HOME));
    s.clip(bone, BONE, 8.0, "Trombone stands up", 8.0, mel(BONE_SOLO).swing(0.5, SWING).human(0.015, 0.06, 7).up(HOME));
    let [high, _, low] = push(&SAX_CHORDS);
    s.clip(trumpet, SAX, 8.0, "Push", 8.0, high.up(HOME));
    s.clip(bone, SAX, 8.0, "Push", 8.0, low.up(HOME));
    s.clip(sax, SAX, 8.0, "Sax stands up", 8.0, mel(SAX_SOLO).swing(0.5, SWING).human(0.015, 0.06, 8).up(HOME));

    // ---- voices ----
    // Clips begin a bar early for the pickups.
    s.clip(lead, VERSE_1 - 1.0, 17.0, "The last bus left at ten", 17.0, lay(WORDS_1).up(HOME));
    s.clip(lead, VERSE_2 - 1.0, 17.0, "The fox behind the bins", 17.0, lay(WORDS_2).up(HOME));
    s.clip(lead, HUSH - 1.0, 8.0, "Quiet now", 8.0, lay(HUSH_WORDS).up(HOME));
    for (at, words, name, up) in [
        (CHORUS_1, HOOK, "Walk it home", HOME),
        (CHORUS_2, HOOK, "Walk it home", HOME),
        (CHORUS_3, HOOK, "Walk it home, higher", 0),
        (CHORUS_3 + 8.0, HOOK_LAST, "Garden gate", 0),
    ] {
        s.clip(lead, at, 8.0, name, 8.0, lay(words).at(-4.0).up(up));
        if at > CHORUS_1 {
            s.clip(friend, at, 8.0, name, 8.0, above(lay(words).at(-4.0), &CHORUS).up(up));
        }
        let mut answers: Notes = STREET.iter().flat_map(|(b, words, tune)| sung_by_all(words, tune).at(*b)).collect();
        let last = if up == HOME || at == CHORUS_3 { "Walk it slow" } else { "Walk it straight" };
        answers.extend(sung_by_all(last, STREET[1].2).at(22.0));
        s.clip(street, at, 8.0, name, 8.0, answers.up(up));
    }
    s.clip(street, HUSH + 7.0, 1.0, "Good morning!", 1.0, sung_by_all("Good morning", "(b3 d4 g4):.5! (d4 g4 b4):1! (d4 g4 b4):.75!").at(1.5).up(HOME));
    let hey = |at: f64| mel("(e4 a4 c5):.4!").into_iter().map(|n| n.lyric("hey")).collect::<Notes>().at(at);
    s.clip(street, RIFF_3, 8.0, "Hey!", 4.0, hey(3.5).with(hey(7.5)).with(hey(11.5)).with(hey(15.5)));
    s.clip(street, RIFF_1 + 4.0, 4.0, "Hey!", 4.0, hey(3.5).with(hey(7.5)).up(HOME));

    // ---- drums ----
    for (i, (at, bars, name, b)) in [
        (RIFF_1, 8.0, "March", &MARCH),
        (VERSE_1, 16.0, "Stroll", &STROLL),
        (CHORUS_1, 8.0, "March", &MARCH),
        (RIFF_2, 4.0, "Stamp", &STAMP),
        (VERSE_2, 16.0, "Stroll", &STROLL),
        (CHORUS_2, 8.0, "March", &MARCH),
        (BONE, 8.0, "Stroll", &STROLL),
        (SAX, 8.0, "March", &MARCH),
        (HUSH, 7.0, "On tiptoe", &TIPTOE),
        (CHORUS_3, 16.0, "Stamp", &STAMP),
        (RIFF_3, 8.0, "Stamp", &STAMP),
    ]
    .into_iter()
    .enumerate()
    {
        let seed = 200 + 10 * i as u64;
        s.clip(kick, at, bars, name, bars, lane(b.foot, 36, bars, seed));
        s.clip(snare, at, bars, name, bars, lane(b.stick, 37, bars, seed + 1).with(lane(b.snare, 38, bars, seed + 2)));
        s.clip(hats, at, bars, name, bars, lane(b.hats, 42, bars, seed + 3).with(lane(b.open, 46, bars, seed + 4)));
    }
    s.clip(hats, 6.0, 2.0, "Ticking", 2.0, lane("..x...x...x...x.|..x...x...x...x.", 42, 2.0, 290));
    for (at, beat, roll) in [
        (RIFF_1 - 1.0, 0.0, TUMBLE_LONG), (VERSE_1 - 1.0, 2.0, TUMBLE), (VERSE_1 + 7.0, 2.0, TUMBLE), (CHORUS_1 - 1.0, 0.0, TUMBLE_LONG), (VERSE_2 - 1.0, 2.0, TUMBLE),
        (CHORUS_2 - 1.0, 0.0, TUMBLE_LONG), (SAX - 1.0, 2.0, TUMBLE), (HUSH - 1.0, 2.0, TUMBLE), (CHORUS_3 + 7.0, 2.0, TUMBLE), (RIFF_3 - 1.0, 0.0, TUMBLE_LONG),
    ] {
        s.clip(timbales, at, 1.0, "Tumble", 1.0, mel(roll).at(beat).human(0.006, 0.08, at as u64));
    }
    for at in [RIFF_1, CHORUS_1, CHORUS_2, SAX, CHORUS_3, CHORUS_3 + 8.0, RIFF_3, STOP] {
        s.clip(hats, at, 1.0, "Crash", 1.0, mel("c#3:3").vel(0.7));
    }

    // Left, right, left, right: heard whenever there is nobody else about.
    let feet = |bars: usize| -> Notes { (0..4 * bars).map(|i| Note::new(i as f64, 0.2, if i % 2 == 0 { 38 } else { 37 }, if i % 2 == 0 { 0.55 } else { 0.45 })).collect::<Notes>().human(0.015, 0.1, 5) };
    s.clip(steps, 3.0, 5.0, "Left, right", 5.0, feet(5));
    s.clip(steps, HUSH, 7.0, "Left, right", 7.0, feet(7));
    s.clip(steps, STOP + 1.0, 1.5, "Stands still", 1.5, feet(1));

    // ---- the last note ----
    let hit = |s: &mut Composer, t: u64, notes: &str| s.clip(t, STOP, 1.0, "Stop!", 1.0, mel(notes));
    hit(&mut s, bass, "a2:.5! .:.5 a1:.5!");
    hit(&mut s, guitar, "(a4 c5 e5):.25! .:.75 (a4 c5 e5):.25!");
    hit(&mut s, piano, "(a3 e4 a4 c5):.25! .:.75 (a3 e4 a4 c5):.25!");
    hit(&mut s, organ, "(a4 c5 e5):.25! .:.75 (a4 c5 e5):.25!");
    hit(&mut s, trumpet, "a5:.25! .:.75 a5:.3!");
    hit(&mut s, sax, "e5:.25! .:.75 e5:.3!");
    hit(&mut s, bone, "a3:.25! .:.75 a3:.3!");
    hit(&mut s, kick, "c2:.25! .:.75 c2:.25!");
    hit(&mut s, snare, "d2:.25! .:.75 d2:.25!");

    // ---- the bus ----
    s.clip(bell, 0.0, 1.0, "Ding ding", 1.0, mel(".:.5 e6:.5! e6:1!"));
    s.clip(bell, STOP + 1.0, 1.0, "Ding ding", 1.0, mel(".:.5 f#6:.5! f#6:1!"));
    s.clip(bus, 0.0, 7.0, "Gone", 7.0, mel("a2:27"));
    s.clip(bus, STOP - 2.0, END - STOP + 2.0, "Too late", END - STOP + 2.0, mel("a2:23"));
    let d = s.instrument(bus);
    // Through the gears and away; and twenty minutes later round the corner.
    s.automate(bus, d, "throttle", &[
        (0.0, 0.05), (1.0, 0.05), (1.9, 0.75), (2.0, 0.35), (3.4, 0.9), (3.5, 0.5), (6.5, 0.95),
        (STOP - 2.0, 0.6), (STOP, 0.3), (STOP + 1.0, 0.0), (STOP + 2.0, 0.05), (STOP + 2.6, 0.7), (STOP + 2.7, 0.35), (STOP + 4.0, 0.9),
    ]);
    s.automate(bus, d, "distance", &[(0.0, 0.0), (1.4, 0.0), (6.5, 1.0), (STOP - 2.0, 1.0), (STOP + 0.5, 0.05), (STOP + 2.2, 0.05), (STOP + 4.0, 1.0)]);
    s.automate(bus, d, "air brake", &[(0.0, 0.0), (0.7, 0.0), (0.71, 0.8), (0.95, 0.0), (STOP + 0.6, 0.0), (STOP + 0.62, 0.9), (STOP + 0.85, 0.0), (STOP + 2.0, 0.0), (STOP + 2.02, 0.7), (STOP + 2.2, 0.0)]);
    s.lane(bus, Target::Pan, &[(0.0, -0.1), (1.4, -0.1), (5.0, 0.8), (STOP - 2.0, -0.8), (STOP + 0.5, 0.0), (STOP + 2.2, 0.0), (STOP + 4.0, 0.85)]);
    s.track(bus).show_automation = true;

    for (at, name) in [
        (0.0, "The bus leaves"), (RIFF_1, "The street laughs"), (VERSE_1, "Left at ten"), (CHORUS_1, "Walk it home"), (RIFF_2, "Laugh again"), (VERSE_2, "Fox and moon"),
        (CHORUS_2, "Walk it home"), (BONE, "Trombone"), (SAX, "Sax"), (HUSH, "Everyone's asleep"), (CHORUS_3, "Good morning!"), (CHORUS_3 + 8.0, "Run"), (RIFF_3, "Last laugh"), (STOP, "Too late"),
    ] {
        s.marker(at, name);
    }

    // ---- desk ----
    let eq = s.fx(kick, "eq", "Kick weight");
    s.set(eq, &[("low cut", 35.0)]);
    let eq = s.fx(guitar, "eq", "");
    s.set(eq, &[("low cut", 260.0), ("freq 3", 2600.0), ("gain 3", -1.0)]);
    s.fx(guitar, "cleanamp", "short and funky");
    let eq = s.fx(piano, "eq", "");
    s.set(eq, &[("low cut", 280.0), ("freq 2", 500.0), ("gain 2", -3.0)]);
    let eq = s.fx(organ, "eq", "");
    s.set(eq, &[("low cut", 200.0), ("freq 4", 3000.0), ("gain 4", -2.0)]);
    let eq = s.fx(bass, "eq", "");
    s.set(eq, &[("low cut", 34.0), ("freq 1", 85.0), ("gain 1", 5.0), ("freq 2", 320.0), ("gain 2", -3.0), ("freq 3", 1100.0), ("gain 3", -1.0)]);
    let eq = s.fx(bell, "eq", "");
    s.set(eq, &[("low cut", 500.0)]);
    s.fx(drums, "glue", "Drum room");
    s.fx(brass, "glue", "Mix bus");
    let eq = s.fx(brass, "eq", "");
    s.set(eq, &[("low cut", 120.0), ("freq 3", 2800.0), ("gain 3", 1.5)]);
    s.fx(voices, "glue", "Mix bus");
    let hall = s.fx(room, "room", "Living room");
    let tape = s.fx(echo, "echo", "Quarter note throw");
    let tank = s.fx(spring, "spring", "Rocksteady snare");
    for id in [hall, tape, tank] {
        s.set(id, &[("mix", 1.0)]);
    }
    for (t, gain, pan, wet) in [
        (lead, 4.0, 0.0, -20.0), (friend, -3.0, 0.2, -15.0), (street, -4.0, 0.0, -13.0), (trumpet, 2.0, 0.25, -15.0), (sax, -5.0, -0.05, -15.0), (bone, -1.0, -0.3, -15.0),
        (guitar, -9.0, -0.4, -20.0), (piano, -8.5, 0.45, -18.0), (organ, -7.5, 0.3, -18.0), (bass, -1.5, 0.0, -40.0), (kick, 2.5, 0.0, -30.0), (snare, 2.5, 0.05, -17.0),
        (hats, -5.0, 0.2, -24.0), (timbales, -4.0, -0.25, -16.0), (steps, -3.0, 0.0, -10.0), (bell, -13.0, 0.1, -10.0), (bus, -4.0, 0.0, -14.0),
    ] {
        s.mix(t, gain, pan);
        s.send(t, room, wet);
    }
    s.send(guitar, spring, -18.0);
    s.send(timbales, spring, -9.0);
    // Echoes only where somebody leaves a hole.
    for (t, throws) in [
        (lead, &[VERSE_1 + 15.4, VERSE_2 + 15.4, HUSH + 1.3, HUSH + 5.3][..]),
        (guitar, &[HUSH + 0.7, HUSH + 1.7, HUSH + 2.7, HUSH + 3.7, HUSH + 4.7, HUSH + 5.7][..]),
        (snare, &[HUSH + 0.5, HUSH + 3.5, HUSH + 6.5][..]),
        (trumpet, &[RIFF_1 + 7.3, BONE + 0.85, STOP + 0.2][..]),
        (bone, &[BONE + 1.4, BONE + 3.4, SAX - 0.8][..]),
        (sax, &[SAX + 1.3, HUSH - 0.8][..]),
        (street, &[HUSH + 7.5][..]),
    ] {
        s.send(t, echo, -60.0);
        let n = s.track(t).sends.len() - 1;
        let mut points = vec![(0.0, -60.0)];
        for at in throws {
            points.extend([(at - 0.02, -60.0), (*at, -8.0), (at + 0.35, -8.0), (at + 0.38, -60.0)]);
        }
        s.lane(t, Target::Send(n), &points);
    }
    // Whoever stands up steps to the microphone.
    s.lane(bone, Target::Gain, &[(0.0, -1.0), (BONE - 0.02, -1.0), (BONE, 3.0), (SAX - 0.1, 3.0), (SAX, -1.0)]);
    s.lane(sax, Target::Gain, &[(0.0, -5.0), (SAX - 0.02, -5.0), (SAX, -1.0), (HUSH - 0.1, -1.0), (HUSH, -5.0)]);

    let last = s.fx(MASTER, "master", "Pop, ready to go");
    s.set(last, &[("ceiling", -1.2)]);
    s.automate(MASTER, last, "loudness", &[
        (0.0, 5.0), (RIFF_1 - 0.1, 5.0), (RIFF_1, 8.0), (VERSE_1 - 0.1, 8.0), (VERSE_1, 6.5), (CHORUS_1 - 0.1, 6.5), (CHORUS_1, 8.0), (VERSE_2 - 0.1, 8.0), (VERSE_2, 6.5),
        (CHORUS_2 - 0.1, 6.5), (CHORUS_2, 8.0), (HUSH - 0.1, 8.0), (HUSH, 2.5), (CHORUS_3 - 0.6, 2.5), (CHORUS_3 - 0.5, 8.5), (STOP + 0.4, 8.5), (STOP + 0.6, 5.0),
    ]);
    s.finish()
}

/// Words on chords: every singer of a chord gets the same syllable.
fn sung_by_all(words: &str, tune: &str) -> Notes {
    let syllables = innards_dsp::singer::split_line(words);
    let mut notes = mel(tune);
    let mut starts: Vec<Tick> = notes.iter().map(|n| n.start).collect();
    starts.dedup();
    for n in &mut notes {
        let i = starts.iter().position(|s| *s == n.start).unwrap_or(0);
        *n = n.clone().lyric(&syllables[i]);
    }
    notes
}
