//! The Tide Took the Drummer: dub reggae in C minor, 74 bpm.
//!
//! The band plays its tune over and over, as if it were already on tape.
//! What one hears of it from bar 20 on is decided at the desk: nearly every
//! part has a fader lane, and what a fader lets through for a moment is
//! thrown into the echoes. Take the lanes away and the tune is still there.

mod siren;

use innards_song::*;

use super::Song;
use crate::compose::*;
use crate::factory;

pub const SONG: Song = Song {
    id: "dub",
    title: "The Tide Took the Drummer",
    style: "dub reggae",
    blurb: "A reggae tune, then the same tape again with somebody at the mixing desk. Follow the automation, and hold a key on the siren box.",
    hue: 0.44,
    build,
};

const BPM: f64 = 74.0;

// Sections, in bars.
const TUNE: f64 = 4.0;
const TURN: f64 = 20.0;
const FATHOMS: f64 = 36.0;
const HIGH: f64 = 44.0;
const GONE: f64 = 52.0;
const ASHORE: f64 = 56.0;
const LAST: f64 = 64.0;
const END: f64 = 68.0;

// ---- harmony -------------------------------------------------------------------

const A: [&str; 4] = ["Cm7", "Cm7", "Fm7", "Gm7"];
/// Ends on the dominant with its sharp leading note.
const A_TURN: [&str; 4] = ["Cm7", "Cm7", "Fm7", "G7"];
const B: [&str; 4] = ["Abmaj7", "Eb/G", "Fm7", "G7"];
/// Two chords a semitone apart, far down.
const DEEP: [&str; 2] = ["Cm", "Dbmaj7"];

/// The guitar on every "and", now and then twice.
fn skank(chords: &[&str], seed: u64) -> Notes {
    let mut out = Vec::new();
    for (bar, keys) in voice_lead(chords, 65).iter().enumerate() {
        let mut hits = vec![(0.5, 0.8), (1.5, 0.95), (2.5, 0.8), (3.5, 0.95)];
        if bar % 4 == 1 {
            hits.push((1.75, 0.5));
        }
        if bar % 4 == 3 {
            hits.push((3.75, 0.55));
        }
        for (at, vel) in hits {
            out.extend(keys.iter().map(|k| Note::new(4.0 * bar as f64 + at, 0.17, *k, vel)));
        }
    }
    out.swing(0.25, 0.2).at(0.012).human(0.006, 0.08, seed)
}

/// The organ bubble: the left hand runs around the right one.
fn bubble(chords: &[&str], seed: u64) -> Notes {
    let mut out = Vec::new();
    let (low, high) = (voice_lead(chords, 53), voice_lead(chords, 64));
    for (bar, (low, high)) in low.iter().zip(&high).enumerate() {
        for beat in 0..4 {
            let at = 4.0 * bar as f64 + beat as f64;
            for (step, len, keys, vel) in [(0.25, 0.14, &low[..2], 0.5), (0.5, 0.2, &high[..], 0.75), (0.75, 0.14, &low[..2], 0.55)] {
                out.extend(keys.iter().map(|k| Note::new(at + step, len, *k, vel)));
            }
        }
    }
    out.swing(0.25, 0.2).human(0.006, 0.08, seed)
}

// ---- bass -----------------------------------------------------------------------

/// The other tune. It steps aside on the first beat of every second bar.
const BASS: &str = "
    c2:1! .:.5 g1:.5 bb1 c2:1! .:.5 | .:.5 eb2 f2! eb2? c2:.75 .:.25 bb1:.5 g1?
    f1:1! .:.5 c2:.5 eb2 f2:1! .:.5 | .:.5 g1 bb1 d2! g2:.75 .:.25 f2:.5? d2";
/// With a word more here and there, when nobody else is talking.
const BASS_TALKS: &str = "
    c2:1! .:.5 g1:.5 bb1 c2:.5! eb2:.25? c2? .:.5 | .:.5 eb2 f2! g2:.25 f2? eb2:.5 c2? bb1 g1?
    f1:1! .:.5 c2:.5 eb2 f2:.5! ab2:.25? f2? .:.5 | .:.5 g1 bb1 d2! g2:.5 f2:.25? d2? bb1:.5 d2?";
const BASS_TURN: &str = "
    c2:1! .:.5 g1:.5 bb1 c2:1! .:.5 | .:.5 eb2 f2! eb2? c2:.75 .:.25 bb1:.5 g1?
    f1:1! .:.5 c2:.5 eb2 f2:1! .:.5 | .:.5 g1 b1 d2! f2:.75 .:.25 d2:.5? b1";
const BASS_BRIDGE: &str = "
    ab1:1! .:.5 c2:.5 eb2 ab1:1! .:.5 | .:.5 g1 bb1 eb2! g1:.75 .:.25 bb1:.5? g1
    f1:1! .:.5 ab1:.5 c2 f1:1! .:.5 | .:.5 g1 b1 d2! g1:.75 .:.25 a1:.5? b1";
const BASS_DEEP: &str = "
    c2:.5! .:.25 c2:.25? eb2:.5 c2 .:.5 g1! bb1 c2? | db2:.5! .:.25 db2:.25? f2:.5 db2 .:.5 ab1! c2 bb1?";

/// The same line for the floor of the room: nothing above 62 Hz.
fn deep(mut line: Notes) -> Notes {
    line.iter_mut().filter(|n| n.key >= 36).for_each(|n| n.key -= 12);
    line
}

// ---- melody ---------------------------------------------------------------------

/// Four notes up, a long one, and a small sigh; then the same a step higher.
const TUNE_A: &str = "
    .:.5 g4 c5 d5 eb5:1.5! d5:.25? c5 | d5:.75 bb4:.25? g4:2 .:1
    .:.5 ab4 c5 eb5 f5:1.5! eb5:.25? d5 | eb5:.75 c5:.25? d5:2 .:1";
const TUNE_TURN: &str = "
    .:.5 g4 c5 d5 eb5:1! f5:.5 g5 | f5:.75 eb5:.25? d5:.5 c5 d5:1.5 .:.5
    .:.5 ab4 c5 d5? eb5:1! d5:.5 c5? | b4:.75! d5:.25? b4:.5 ab4 g4:1.5 .:.5";
const TUNE_B: &str = "
    c5:1.5! eb5:.5 g5:1.5! f5:.25? eb5 | bb4:1.5! eb5:.5 g5:1 f5:.5? eb5
    c5:1.5! d5:.5 f5:1! eb5:.5? d5 | d5:1 f5:.5 d5? b4:1 .:1";
const TUNE_HOME: &str = "
    .:.5 g4 c5 d5 eb5:1.5! d5:.25? c5 | d5:.75 bb4:.25? g4:2 .:1
    .:.5 ab4 c5 eb5 f5:1! eb5:.5? d5 | d5:.5! b4 d5 f5 eb5? d5 b4:.75 .:.25";
/// In the gaps of the horns.
const TUNE_ANSWERS: &str = "
    .:3 g5:.25 f5? eb5:.5 | .:3 f5:.25 eb5? d5:.5 | .:3 ab5:.25 g5? f5:.5 | .:3 d5:.25 eb5? d5:.5";

/// What the brass has to say between the lines; the last bar fits both
/// kinds of G.
const HORN_ANSWERS: &str = "
    .:4 | .:3.25 (g4 bb4 eb5):.25? (g4 c5 eb5):.5!
    .:4 | .:3 (f4 g4 d5):.25! . (g4 d5 g5):.5?";
const HORN_BRIDGE: &str = "
    (c4 eb4 ab4):3.25 .:.75 | (bb3 eb4 g4):3.25 .:.75 | (c4 f4 ab4):3.25 .:.75 | (b3 f4 g4):2.5 .:.5 (b3 f4 g4):.25! . (b3 f4 g4):.5!";
/// Their own tune, at high water.
const HORN_TUNE: &str = "
    .:.5 (eb4 g4 c5)! (eb4 g4 c5):.25 (d4 g4 bb4)? (eb4 g4 c5):.5 (g4 c5 eb5):1! .:1
    .:.5 (f4 bb4 d5)! (eb4 g4 c5):.25 (d4 g4 bb4)? (bb3 eb4 g4):.5 (d4 g4 bb4):1! .:1
    .:.5 (f4 ab4 c5)! (f4 ab4 c5):.25 (eb4 ab4 bb4)? (f4 ab4 c5):.5 (ab4 c5 f5):1! .:1
    .:.5 (g4 bb4 eb5)! (f4 bb4 d5):.25 (eb4 g4 c5)? (f4 bb4 d5):.5 (d4 f4 g4):1! .:1";

/// Rubber strings with the wah pedal under them.
const CLAVI_DEEP: &str = "
    .:.25 c4! . eb4? f4 . eb4? c4 . bb3! c4 . g3? bb3 . .
    . c4! . db4? f4 . ab4? f4 . db4! c4 . ab3? bb3 . .";
const CLAVI_TUNE: &str = "
    .:.25 c4! . c4? eb4:.5 .:.25 g3? . c4! . bb3? c4:.5 .:.5 | .:.25 c4! . c4? eb4:.5 .:.25 g3? . bb3! . g3? bb3:.5 .:.5
    .:.25 c4! . c4? f4:.5 .:.25 c4? . ab3! . c4? eb4:.5 .:.5 | .:.25 d4! . d4? f4:.5 .:.25 g3? . d4! . f4? g3:.5 .:.5";

// ---- drums ----------------------------------------------------------------------

/// Four bars per lane, sixteenths. Nothing happens on the first beat: the
/// foot and the stick drop together on two and four.
struct Riddim {
    foot: &'static str,
    stick: &'static str,
    hats: &'static str,
    open: &'static str,
}

const ONE_DROP: Riddim = Riddim {
    foot: "....X.......X...|....X.......X...|....X.......X...|....X.....o.X...",
    stick: "....X.......X...|....X..-.-..X...|....X.......X..-|....X..-.o-.X...",
    hats: "x.o-x.o.x.o-x-o.|x.o-x.o.x-o.x.o-|x.o-x.o.x.o-x-o.|x-o.x.o-x.o.x.-.",
    open: "................|..............x.|................|..............x.",
};
/// The bridge walks.
const ROCKERS: Riddim = Riddim {
    foot: "x.....o.X.....o.|x.....o.X...o...|x.....o.X.....o.|x.....o.X..o..x.",
    stick: "....X.......X...|....X..-.-..X...|....X.......X.-.|....X..-....X.oo",
    hats: "x-o.x.o-x-o.x.o-|x.o-x.o.x-o.x-o-|x-o.x.o-x-o.x.o-|x.o-x-o.x-o.x.-.",
    open: "................|..............x.|................|..............x.",
};
const STEPPERS: Riddim = Riddim {
    foot: "X...X...X...X...|X...X...X...X..o",
    stick: "....X..-.-..X...|....X..-.-o.X.-.|....X..-.-..X...|..-.X..-.-o.X-oo",
    hats: "x-o-x-o-x-o-x-o.|x-o-x-o-x-o-x.o-",
    open: "..x.......x.....|..x.......x...x.",
};
/// What is left of him.
const FAR_AWAY: Riddim = Riddim {
    foot: "....X.......X...|....X...........|....X.......X...|....X...........",
    stick: "....X.......X...|....X.......x...|....X.......X..-|....X..-....x...",
    hats: "..o...o...o...o.|..o...o...o...o-",
    open: "................",
};

/// Repeat a lane for `bars` bars and loosen it.
fn lane(pattern: &str, key: u8, bars: usize, loose: f64, seed: u64) -> Notes {
    let period = pattern.bytes().filter(|c| *c != b'|').count() as f64 / 4.0;
    let whole = 4.0 * bars as f64;
    grid(pattern, key, 0.25).times((whole / period).ceil() as usize, period).cut(0.0, whole).swing(0.25, 0.2).human(loose, 0.1, seed)
}

/// A roll across the toms in triplets, growing.
const ROLL: &str = "
    d3:.166667! d3? d3 d3! d3? d3 b2! b2? b2 b2! b2? b2 g2! g2? g2 g2! g2? g2 f2! f2? f2 f2:.5!";
/// Two beats of it: high, middle, low, down.
const SHORT_ROLL: &str = "d3:.166667! d3? d3 b2! b2? b2 g2! g2? g2 f2:.5!";

// ---- the desk -------------------------------------------------------------------

/// Off, for faders and sends.
const SHUT: f32 = -60.0;
/// From … to, in bars.
type Windows = Vec<(f64, f64)>;
/// How long a hand needs for a button, in bars.
const HAND: f64 = 0.004;

/// A song position from bar and beat, both counted from 0.
fn at(bar: f64, beat: f64) -> f64 {
    bar + beat / 4.0
}

/// A control that rests at one value and is moved now and then:
/// (from, to, value there).
fn moves(rest: f32, hands: &[(f64, f64, f32)]) -> Vec<(f64, f32)> {
    let mut out = vec![(0.0, if hands.first().is_some_and(|h| h.0 == 0.0) { hands[0].2 } else { rest })];
    for &(from, to, value) in hands {
        if from > 0.0 {
            out.extend([(from - HAND, rest), (from, value)]);
        }
        out.extend([(to, value), (to + HAND, rest)]);
    }
    out
}

/// A fader that is open only from … to, at `level`.
fn open(level: f32, windows: &[(f64, f64)]) -> Vec<(f64, f32)> {
    let hands: Vec<_> = windows.iter().map(|w| (w.0, w.1, level)).collect();
    moves(SHUT, &hands)
}

/// A send thrown open for single hits: (bar, beat, beats, level).
fn throws(rest: f32, hits: &[(f64, f64, f64, f32)]) -> Vec<(f64, f32)> {
    let hands: Vec<_> = hits.iter().map(|h| (at(h.0, h.1 - 0.04).max(0.0), at(h.0, h.1 + h.2), h.3)).collect();
    moves(rest, &hands)
}

// Every part has its sends in this order.
const TO_ECHO: Target = Target::Send(0);
const TO_ALLEY: Target = Target::Send(1);
const TO_SPRING: Target = Target::Send(2);
/// Taken before the fader: the echo of somebody who isn't there.
const GHOST: Target = Target::Send(3);

// ---- the song -------------------------------------------------------------------

fn build() -> Project {
    let mut s = Composer::new(SONG.title, BPM, "C", "minor");
    s.p.notes = "The band plays from bar 5 to the end; the desk decides what is heard of it. Switch off the fader lanes to hear the whole tape. Keys on “Siren box”: hold one and turn “speed”.".into();
    for (bar, name) in [
        (0.0, "Low water"),
        (TUNE, "The tune"),
        (TURN, "Tide turns"),
        (TURN + 8.0, "Undertow"),
        (FATHOMS, "Fathoms"),
        (HIGH, "High water"),
        (GONE, "Drummer gone"),
        (ASHORE, "Washed ashore"),
        (LAST, "Foghorn"),
    ] {
        s.marker(bar, name);
    }

    // ---- desk ----
    let riddim = s.bus("Riddim: drums and bass", 0.03);
    let drums = s.bus("Drum bus", 0.0);
    let band = s.bus("Band", 0.3);
    let echo = s.bus("Tape echo", 0.46);
    let alley = s.bus("Siren alley", 0.52);
    let spring = s.bus("Spring tank", 0.58);
    s.route(drums, riddim);

    // ---- players ----
    let kick = s.synth("Kick", "kit.dusty", "", 0.98);
    let stick = s.synth("Side stick and snare", "kit.dusty", "", 0.0);
    let hats = s.synth("Hats", "kit.room", "", 0.03);
    let toms = s.synth("Tom rolls", "kit.room", "", 0.06);
    let hands = s.synth("Congas and timbales", "kit.perc", "", 0.09);
    let bass = s.synth("Bass", "upright", "flat-wound thumb", 0.05);
    let sub = s.synth("Under the floor", "subline", "deep end", 0.03);
    let guitar = s.synth("Skank guitar", "strum", "clean single coil", 0.3);
    let ticking = s.synth("Ticking guitar", "strum", "chug", 0.27);
    let organ = s.synth("Bubble organ", "drawbar", "late candle", 0.34);
    let clavi = s.synth("Clavi with wah", "clavi", "talking pedal", 0.38);
    let melodica = s.synth("Melodica", "wind", "snake charm", 0.62);
    let horns = s.synth("Horns", "horns", "city stabs", 0.13);
    let voices = s.synth("Voices on the tape", "sampler.chops", "", 0.7);
    let box_ = s.p.add_track("Siren box", TrackKind::Instrument, 0.93);
    s.p.set_instrument(box_, &siren::patch());
    let sea = s.audio("The sea", 0.55);

    for t in [kick, stick, hats, toms, hands] {
        s.route(t, drums);
    }
    s.route(bass, riddim);
    s.route(sub, riddim);
    s.track(sub).strip.width = 0.0;
    let players = [guitar, ticking, organ, clavi, melodica, horns, voices];
    for t in players {
        s.route(t, band);
    }
    for t in [stick, hats, toms, hands, bass, box_].into_iter().chain(players) {
        for bus in [echo, alley, spring] {
            s.send(t, bus, SHUT);
        }
        s.track(t).sends.push(Send { to: echo, gain_db: SHUT, pre: true });
    }

    // ---- the tape ----
    // The band plays its sixteen bars twice, goes deep for eight, comes back
    // up with the horns in front, and plays on to the end.
    let play = |s: &mut Composer, track, bar: f64, name: &str, notes: Notes| s.clip(track, bar, 4.0, name, 4.0, notes);
    let line = |t: &str, seed| mel(t).swing(0.25, 0.2).at(0.015).human(0.008, 0.05, seed);
    let sung = |t: &str, seed| mel(t).swing(0.25, 0.2).at(0.03).human(0.014, 0.06, seed);

    let form: [(f64, &[&str], &str, &str, &str); 13] = [
        (4.0, &A, BASS, TUNE_A, "Tune"),
        (8.0, &A_TURN, BASS_TURN, TUNE_TURN, "Tune, over the top"),
        (12.0, &B, BASS_BRIDGE, TUNE_B, "Bridge"),
        (16.0, &A_TURN, BASS_TURN, TUNE_HOME, "Tune, home"),
        (20.0, &A, BASS_TALKS, TUNE_A, "Tune"),
        (24.0, &A_TURN, BASS_TURN, TUNE_TURN, "Tune, over the top"),
        (28.0, &B, BASS_BRIDGE, TUNE_B, "Bridge"),
        (32.0, &A_TURN, BASS_TURN, TUNE_HOME, "Tune, home"),
        (44.0, &A, BASS, TUNE_ANSWERS, "Tune"),
        (48.0, &B, BASS_BRIDGE, TUNE_B, "Bridge"),
        (52.0, &A, BASS_TALKS, TUNE_A, "Tune"),
        (56.0, &A, BASS, TUNE_A, "Tune"),
        (60.0, &A_TURN, BASS_TURN, TUNE_HOME, "Tune, home"),
    ];
    for (i, (bar, chords, low, tune, name)) in form.into_iter().enumerate() {
        let seed = 100 + 10 * i as u64;
        play(&mut s, bass, bar, name, line(low, seed));
        play(&mut s, sub, bar, name, deep(line(low, seed)));
        play(&mut s, guitar, bar, name, skank(chords, seed + 1));
        play(&mut s, organ, bar, name, bubble(chords, seed + 2));
        // The phrase before leans on the leading note. It lands here, in the
        // moment the desk takes everything away.
        let landing = if bar == TURN || bar == GONE { mel("c5:.45!") } else { Vec::new() };
        play(&mut s, melodica, bar, name, sung(tune, seed + 3).with(landing));
        play(&mut s, ticking, bar, name, line(low, seed + 4).up(12).gate(0.6));
        if chords[0] != B[0] {
            play(&mut s, clavi, bar, name, line(CLAVI_TUNE, seed + 5));
        }
        let (brass, title) = match bar {
            HIGH => (HORN_TUNE, "Their own tune"),
            _ if chords[0] == B[0] => (HORN_BRIDGE, "Long notes"),
            _ => (HORN_ANSWERS, "Answers"),
        };
        play(&mut s, horns, bar, title, sung(brass, seed + 6));
    }
    s.clip(bass, FATHOMS, 8.0, "A semitone apart", 2.0, line(BASS_DEEP, 30));
    s.clip(sub, FATHOMS, 8.0, "A semitone apart", 2.0, deep(line(BASS_DEEP, 30)));
    s.clip(guitar, FATHOMS, 8.0, "A semitone apart", 2.0, skank(&DEEP, 31));
    s.clip(organ, FATHOMS, 8.0, "A semitone apart", 2.0, bubble(&DEEP, 32));
    s.clip(clavi, FATHOMS, 8.0, "Rubber", 2.0, line(CLAVI_DEEP, 33));
    s.clip(melodica, 2.0, 1.0, "From far away", 1.0, sung(".:.5 g4 c5 d5 eb5:1.5", 34));
    // Where every phrase was heading.
    for (track, notes) in [(bass, "c2:3!"), (sub, "c1:3!"), (guitar, ".:.5 (g4 c5 eb5):.2!"), (melodica, "c5:3?")] {
        s.clip(track, LAST, 1.0, "Home", 1.0, mel(notes));
    }

    // Somebody sang on this once. All that is left is a few syllables.
    for (bar, beat, key, name) in [
        (12.0, 0.0, 62, "ooh"), (14.0, 0.0, 64, "ah"), (19.0, 3.0, 52, "hey"),
        (24.0, 2.5, 52, "hey"), (28.0, 0.0, 62, "ooh"), (31.0, 1.5, 65, "down"), (34.0, 0.5, 64, "ah"),
        (37.0, 1.5, 55, "wo"), (39.0, 2.5, 50, "oh"), (42.0, 0.5, 52, "hey"),
        (48.0, 0.0, 62, "ooh"), (50.0, 0.0, 64, "ah"),
        (53.0, 1.5, 65, "down"), (55.0, 0.5, 52, "hey"), (58.0, 0.0, 64, "ah"), (62.0, 0.0, 64, "ah"),
    ] {
        s.clip(voices, bar, 1.0, name, 1.0, vec![Note::new(beat, 1.5, key, 0.8)]);
    }

    // ---- drums ----
    for (bar, bars, name, r, seed) in [
        (TUNE, 8usize, "One drop", &ONE_DROP, 40),
        (TUNE + 8.0, 4, "Walking", &ROCKERS, 44),
        (TUNE + 12.0, 4, "One drop", &ONE_DROP, 48),
        (TURN, 8, "One drop", &ONE_DROP, 52),
        (TURN + 8.0, 4, "Walking", &ROCKERS, 56),
        (TURN + 12.0, 4, "One drop", &ONE_DROP, 58),
        (FATHOMS, 8, "Steppers", &STEPPERS, 60),
        (HIGH, 8, "Steppers", &STEPPERS, 70),
        (ASHORE, 8, "What is left of him", &FAR_AWAY, 80),
    ] {
        let n = bars as f64;
        s.clip(kick, bar, n, name, n, lane(r.foot, 36, bars, 0.004, seed));
        s.clip(stick, bar, n, name, n, lane(r.stick, 37, bars, 0.006, seed + 1));
        s.clip(hats, bar, n, name, n, lane(r.hats, 42, bars, 0.008, seed + 2).with(lane(r.open, 46, bars, 0.004, seed + 3)));
    }
    // Snares proper are rare, so they mean something.
    for (bar, name, notes) in [
        (1.0, "One hit", ".:3 c#2:.25!"),
        (3.0, "Come in", ".:1.5 d2:.25? d2! ."),
        (GONE, "The last thing he did", "d2:.25"),
        (LAST, "Goodnight", "c#2:.25!"),
    ] {
        s.clip(stick, bar, 1.0, name, 1.0, mel(notes));
    }
    s.clip(kick, GONE, 1.0, "Down", 1.0, mel("c2:.5!"));
    let crash = |s: &mut Composer, bar: f64| {
        s.clip(hats, bar, 1.0, "Crash", 1.0, mel("c#3:2").vel(0.75));
    };
    crash(&mut s, GONE);
    for (bar, beat, roll, name) in [
        (3.0, 2.0, SHORT_ROLL, "Roll in"),
        (11.0, 2.0, SHORT_ROLL, "Roll"),
        (19.0, 2.0, SHORT_ROLL, "Roll"),
        (27.0, 0.0, ROLL, "Long roll"),
        (31.0, 2.0, SHORT_ROLL, "Roll"),
        (43.0, 0.0, ROLL, "Long roll"),
        (47.0, 2.0, SHORT_ROLL, "Roll"),
        (51.0, 0.0, ROLL, "Long roll"),
    ] {
        s.clip(toms, bar, 1.0, name, 1.0, mel(roll).at(beat).swell(0.65, 1.0).human(0.006, 0.08, bar as u64));
    }
    let conga = "..o-..x...o-x.o.|..o-..x..-o.X..-";
    let congas = |bars, seed| lane(conga, 47, bars, 0.01, seed).with(lane("x.......x.......|x.......x..x....", 45, bars, 0.01, seed + 1));
    s.clip(hands, 12.0, 8.0, "Congas", 8.0, congas(8, 90));
    s.clip(hands, FATHOMS + 2.0, 5.0, "Congas", 5.0, congas(5, 92));
    s.clip(hands, HIGH, 8.0, "Congas", 8.0, congas(8, 94));
    for (bar, name, notes) in [
        (7.0, "Timbale", ".:2.75 f4:.25! f4?"),
        (22.0, "Timbale", ".:3.5 f4:.25! f#4"),
        (30.0, "Timbale", ".:1 f4:.25! f4? f#4"),
        (GONE + 2.0, "Rattle", ".:2 a#3:1!"),
    ] {
        s.clip(hands, bar, 1.0, name, 1.0, mel(notes));
    }

    // ---- siren box ----
    // (bar, beat, beats, key, name): what it is each time is up to the knobs.
    for (bar, beat, len, key, name) in [
        (0.0, 0.0, 3.0, 48, "Foghorn"),
        (1.0, 0.0, 2.0, 43, "Foghorn"),
        (20.0, 2.0, 0.2, 96, "Sonar"),
        (24.0, 2.0, 0.2, 96, "Sonar"),
        (30.0, 2.5, 0.4, 60, "Zap"),
        (37.0, 1.5, 0.4, 55, "Zap"),
        (38.0, 3.5, 0.4, 60, "Zap"),
        (40.0, 0.0, 0.4, 48, "Zap"),
        (42.0, 0.0, 7.6, 67, "Alarm"),
        (47.0, 0.0, 1.8, 72, "Alarm"),
        (50.0, 2.5, 0.4, 60, "Zap"),
        (58.0, 2.0, 0.2, 96, "Sonar"),
        (62.0, 2.0, 0.2, 96, "Sonar"),
        (65.0, 0.0, 2.0, 43, "Foghorn"),
        (65.0, 3.0, 4.0, 48, "Foghorn"),
    ] {
        s.clip(box_, bar, ((beat + len) / 4.0f64).ceil(), name, 2.0, vec![Note::new(beat, len, key, 0.8)]);
    }

    // The surf: hiss off a tape, breathing in the fader lane below.
    let c = s.sample(sea, 0.0, END, "factory/fx/tape hiss", 0.0);
    let seconds = factory::get("factory/fx/tape hiss").map_or(4.0, |x| x.seconds() as f64);
    let c = s.p.clip_mut(c).expect("just made it");
    c.loop_len = Some(beats(seconds * BPM / 60.0));
    c.name = "Surf".into();

    // ---- sound ----
    s.tweak(kick, &[("kick tune", -2.0), ("drive", 0.15), ("room", 0.0)]);
    s.tweak(stick, &[("snare tune", 1.0), ("drive", 0.2), ("room", 0.12), ("glue", 0.1)]);
    s.tweak(hats, &[("hats decay", 0.55), ("hats tune", 1.0), ("room", 0.0)]);
    s.tweak(toms, &[("toms tune", 1.0), ("toms decay", 0.75), ("room", 0.1)]);
    s.tweak(hands, &[("percussion decay", 0.8), ("room", 0.1)]);
    let swirl = s.fx(hats, "phaser", "Slow planet");
    s.set(swirl, &[("rate", 0.13), ("depth", 0.9), ("centre", 3200.0), ("feedback", 0.7), ("stages", 8.0), ("spread", 0.6)]);
    s.automate(hats, swirl, "mix", &[(0.0, 0.0), (TURN - 0.1, 0.0), (TURN, 0.55), (HIGH - 0.1, 0.55), (HIGH, 0.2), (ASHORE, 0.55)]);

    s.tweak(bass, &[("bottom", 1.0), ("definition", -5.0), ("room", 0.0), ("finger noise", 0.1), ("evenness", 0.5)]);
    let strip = s.fx(bass, "channel", "Bass");
    s.set(strip, &[("low cut", 70.0), ("drive", 5.0)]);
    // Fingers above, floor below: the string leaves the lowest octave to a sine.
    s.tweak(sub, &[("wave", 0.5), ("cutoff", 160.0), ("attack", 0.008), ("release", 0.09), ("velocity", 0.25)]);

    let cut = s.fx(guitar, "eq", "");
    s.set(cut, &[("low cut", 280.0), ("freq 3", 1900.0), ("gain 3", 2.0), ("high cut", 9000.0)]);
    s.tweak(guitar, &[("release", 0.05), ("strum", 0.009), ("palm mute", 0.15)]);
    let cut = s.fx(voices, "eq", "Kitchen telephone");
    s.set(cut, &[("high cut", 5200.0)]);
    let cut = s.fx(organ, "eq", "");
    s.set(cut, &[("low cut", 150.0)]);
    let cut = s.fx(ticking, "eq", "");
    s.set(cut, &[("low cut", 140.0), ("high cut", 3500.0)]);
    s.tweak(melodica, &[("scoop", 0.25), ("vibrato", 0.16), ("vibrato rate", 5.4), ("air", 0.3), ("room", 0.12), ("brightness", 0.0), ("body", 0.35)]);

    let scoop = s.fx(band, "eq", "");
    s.set(scoop, &[("low cut", 90.0), ("freq 2", 850.0), ("gain 2", -3.0), ("freq 3", 3200.0), ("gain 3", 2.0), ("high gain", 1.5)]);

    // The big knob over drums and bass. Its low cut clicks through steps.
    let knob = s.fx(riddim, "eq", "");
    let steps = |from: f64, hz: &[f32]| {
        let mut out = Vec::new();
        for (i, f) in hz.iter().enumerate() {
            let a = from + 0.25 * i as f64;
            out.extend([(a, *f), (a + 0.25 - HAND, *f)]);
        }
        out
    };
    let mut climb = vec![(0.0, 10.0), (34.0 - HAND, 10.0)];
    climb.extend(steps(34.0, &[70.0, 100.0, 150.0, 220.0, 320.0, 450.0, 650.0, 900.0]));
    climb.extend([(FATHOMS, 10.0), (42.0 - HAND, 10.0)]);
    climb.extend(steps(42.0, &[70.0, 150.0, 320.0, 650.0]));
    climb.push((43.0, 10.0));
    s.automate(riddim, knob, "low cut", &climb);
    s.automate(riddim, knob, "high cut", &[
        (0.0, 22_000.0), (25.9, 22_000.0), (27.7, 260.0), (28.0 - HAND, 260.0), (28.0, 22_000.0),
        (ASHORE - 0.1, 22_000.0), (ASHORE, 5000.0),
    ]);
    let glue = s.fx(drums, "glue", "Drum room");
    s.set(glue, &[("mix", 0.5)]);

    // ---- returns ----
    let tape = s.fx(echo, "echo", "");
    s.set(tape, &[("sync", 0.0), ("ping-pong", 0.85), ("low cut", 220.0), ("high cut", 2900.0), ("drive", 0.4), ("wobble", 0.3), ("duck", 0.1), ("mix", 1.0)]);
    let dotted = (0.75 * 60.0 / BPM) as f32;
    s.automate(echo, tape, "time", &[
        (0.0, dotted),
        (21.25, dotted), (21.4, dotted * 0.6), (21.9, dotted * 0.6), (22.0, dotted),
        (24.5, dotted), (24.9, dotted * 1.5), (25.5, dotted * 1.5), (25.6, dotted),
        (30.5, dotted), (30.7, dotted * 0.5), (31.3, dotted * 0.5), (31.8, dotted),
        (35.0, dotted), (35.95, dotted / 3.0), (36.1, dotted),
        (43.0, dotted), (43.9, dotted / 4.0), (44.1, dotted),
        (52.6, dotted), (54.5, dotted * 1.9), (55.5, dotted * 1.9), (56.0, dotted),
        (65.0, dotted), (67.5, dotted * 2.0),
    ]);
    s.automate(echo, tape, "feedback", &moves(0.42, &[
        (1.7, 3.0, 0.65),
        (20.0, 21.7, 0.78),
        (23.7, 24.8, 0.8),
        (30.0, 31.6, 0.82),
        (34.9, 35.95, 0.95),
        (39.0, 40.0, 0.7),
        (43.0, 43.9, 1.0),
        (52.0, 54.5, 0.93),
        (54.6, 55.9, 0.7),
        (ASHORE, 64.0, 0.58),
        (64.1, 65.5, 0.72),
    ]));
    let dub = s.fx(alley, "dub", "Return track");
    s.set(dub, &[("note", 9.0), ("wobble", 0.35), ("spring", 0.35)]);
    let tank = s.fx(spring, "spring", "Rocksteady snare");
    s.set(tank, &[("mix", 1.0), ("width", 0.9), ("decay", 2.2)]);
    s.automate(spring, tank, "kick", &moves(0.0, &[(24.0, 24.1, 1.0), (36.0, 36.1, 1.0), (52.0, 52.1, 1.0)]));
    for bus in [echo, alley, spring] {
        let safe = s.fx(bus, "limiter", "Safety net");
        s.set(safe, &[("ceiling", -9.0)]);
    }

    // ---- balance ----
    for (track, gain, pan) in [
        (kick, -4.5, 0.0), (stick, -2.5, 0.0), (hats, -3.0, 0.25), (toms, -9.0, 0.0), (hands, -9.0, -0.3), (bass, -5.0, 0.0), (sub, -0.5, 0.0),
        (guitar, -10.0, 0.35), (ticking, -4.0, -0.45), (organ, -5.0, -0.3), (clavi, -12.0, -0.4), (melodica, -9.0, 0.0), (horns, -9.0, 0.15), (voices, -8.0, -0.1), (box_, -14.0, 0.0),
        (echo, 4.0, 0.0), (alley, 2.0, 0.0), (spring, 2.0, 0.0),
    ] {
        s.mix(track, gain, pan);
    }

    // ---- hands on the faders ----
    let single = |bar, beat| (at(bar, beat - 0.1), at(bar, beat + 0.42));
    // On and off with two fingers, a beat at a time.
    let chop = |bar, beat: i32| (at(bar, beat as f64), at(bar, beat as f64 + 0.62));
    let low_end: Windows = vec![(4.0, at(22.0, 2.4)), (23.0, 31.0), (32.0, 35.0), (36.0, at(39.0, 1.9)), (40.0, 43.0), (44.0, 60.0), (61.0, 65.0)];
    let faders: [(u64, f32, Windows); 12] = [
        (kick, -4.5, vec![(3.0, 24.0), (25.0, at(29.0, 1.9)), (30.0, 35.5), (36.0, 43.0), (44.0, 52.3), (56.0, 62.0)]),
        (stick, -2.5, vec![(0.0, 24.0), (25.0, at(29.0, 1.9)), (30.0, 35.5), (36.0, 43.0), (44.0, 52.3), (56.0, 65.0)]),
        (hats, -3.0, vec![(4.0, 23.9), (25.0, 35.0), (36.0, 43.0), (44.0, 53.0), (57.0, 63.0)]),
        (hands, -9.0, vec![(0.0, 43.0), (44.0, 60.0)]),
        (bass, -5.0, low_end.clone()),
        (sub, -0.5, low_end),
        (guitar, -10.0, vec![
            (4.0, at(20.0, 0.92)), single(21.0, 2.5), (23.0, 24.0), single(25.0, 1.5), (at(26.0, 2.4), 27.0), (28.0, at(30.0, 0.92)),
            single(32.0, 0.5), (at(33.0, 2.4), 34.0), single(35.0, 0.5), single(37.0, 3.5), single(39.0, 1.5), (40.0, 42.0), single(43.0, 0.5),
            (44.0, at(52.0, 0.92)), single(54.0, 2.5), single(57.0, 0.5), (at(59.0, 2.4), 60.0), single(61.0, 1.5), single(63.0, 2.5), single(64.0, 0.5),
        ]),
        (ticking, -4.0, vec![(8.0, 20.0), (26.0, 28.0), (44.0, 52.0)]),
        (organ, -5.0, vec![(4.0, 20.0), (25.0, 26.0), (28.0, 30.0), chop(33.0, 0), chop(33.0, 1), chop(33.0, 2), chop(33.0, 3), (40.0, 41.0), chop(41.0, 0), chop(41.0, 1), chop(41.0, 2), chop(41.0, 3), (44.0, 52.0), (58.0, 60.0), (62.0, 63.0)]),
        (clavi, -12.0, vec![(16.0, 20.0), (at(34.0, 0.0), 35.0), (39.0, 43.0), (44.0, 48.0)]),
        (melodica, -9.0, vec![(4.0, at(20.0, 0.5)), (22.0, at(22.0, 2.4)), (at(26.0, 2.0), 27.0), (28.0, 30.0), (32.0, at(32.0, 2.4)), (44.0, at(52.0, 0.5)), (at(63.0, 2.9), 65.0)]),
        (horns, -9.0, vec![(8.0, 20.0), (at(21.0, 3.0), 22.0), (28.0, 30.0), (at(33.0, 3.0), 34.0), (44.0, 52.2), (at(57.0, 3.0), 58.0)]),
    ];
    for (track, level, windows) in faders {
        s.lane(track, Target::Gain, &open(level, &windows));
    }

    // The whole band leans back for the first dub and forward at high water;
    // the echo is ridden up when there is nothing else left.
    // Give the returning kit a clear downbeat while the upright keeps moving.
    s.lane(sub, Target::Gain, &[(ASHORE - 1.2, -0.5), (ASHORE - 1.0, -3.5), (ASHORE - 0.06, -3.5), (ASHORE, -0.5)]);
    s.lane(band, Target::Gain, &[(0.0, 0.0), (TURN, 0.0), (TURN + 0.1, -1.0), (HIGH - 0.1, -1.0), (HIGH, 1.5), (GONE, 1.5), (GONE + 1.0, -1.0), (ASHORE, -4.0)]);
    s.lane(riddim, Target::Gain, &[(0.0, 0.0), (HIGH - 0.1, 0.0), (HIGH, 0.7), (GONE, 0.7), (GONE + 0.5, -3.5), (ASHORE, -5.0)]);
    s.lane(alley, Target::Gain, &[(0.0, 2.0), (GONE, 2.0), (ASHORE, -2.0)]);
    s.lane(echo, Target::Gain, &[(0.0, 3.0), (GONE, 3.0), (GONE + 1.5, 6.0), (GONE + 3.5, 4.0), (ASHORE, 3.0)]);

    // ---- throws ----
    for (track, bus, level) in [(guitar, spring, -15.0), (melodica, spring, -16.0), (horns, spring, -15.0), (voices, spring, -10.0), (box_, echo, -6.0)] {
        for send in s.track(track).sends.iter_mut().filter(|x| x.to == bus && !x.pre) {
            send.gain_db = level;
        }
    }
    s.lane(stick, TO_ECHO, &throws(SHUT, &[
        (1.0, 3.0, 0.4, 0.0), (7.0, 3.0, 0.3, -6.0), (15.0, 3.0, 0.3, -5.0), (21.0, 3.0, 0.3, -2.0), (23.0, 3.0, 0.4, 0.0), (26.0, 1.0, 0.3, -3.0),
        (31.0, 1.0, 0.3, -2.0), (33.0, 3.0, 0.3, -3.0), (35.0, 1.0, 0.4, 0.0), (37.0, 3.0, 0.3, -3.0), (41.0, 3.0, 0.3, -3.0), (42.0, 3.0, 0.4, 0.0),
        (47.0, 1.0, 0.3, -5.0), (51.0, 3.0, 1.6, 2.0), (57.0, 1.0, 0.3, -2.0), (59.0, 1.0, 0.3, -2.0), (61.0, 3.0, 0.3, 0.0), (64.0, 0.0, 0.5, 0.0),
    ]));
    s.lane(stick, TO_SPRING, &throws(-18.0, &[
        (11.0, 1.0, 0.3, -4.0), (24.0 - 1.0, 3.0, 0.4, 0.0), (25.0, 1.0, 0.3, -3.0), (29.0, 3.0, 0.3, -3.0), (32.0, 1.0, 0.3, 0.0), (36.0, 1.0, 0.3, 0.0),
        (39.0, 1.0, 0.3, -2.0), (44.0, 1.0, 0.3, -2.0), (52.0, 0.0, 0.6, 2.0), (56.0, 1.0, 0.3, -2.0), (60.0, 1.0, 0.3, 0.0),
    ]));
    s.lane(hats, TO_ECHO, &throws(SHUT, &[(23.0, 3.5, 0.3, 0.0), (52.0, 0.0, 1.2, -6.0)]));
    s.lane(toms, TO_ECHO, &moves(SHUT, &[(3.0, 4.0, -10.0), (27.0, 28.0, -9.0), (31.0, 32.0, -6.0), (43.0, 44.0, -10.0), (51.0, 52.0, -2.0)]));
    s.lane(toms, TO_SPRING, &moves(-14.0, &[(27.0, 28.0, -6.0), (43.0, 44.0, -4.0)]));
    s.lane(hands, TO_ECHO, &moves(SHUT, &[(7.0, 8.0, -6.0), (22.8, 23.0, -2.0), (30.0, 31.0, -2.0), (54.0, 55.0, -4.0)]));
    s.lane(hands, TO_ALLEY, &moves(-24.0, &[(38.0, 43.0, -12.0)]));
    s.lane(guitar, TO_ECHO, &throws(SHUT, &[
        (20.0, 0.5, 0.4, 0.0), (21.0, 2.5, 0.4, 0.0), (30.0, 0.5, 0.4, 0.0), (32.0, 0.5, 0.4, -2.0), (35.0, 0.5, 0.4, 0.0), (39.0, 1.5, 0.4, 0.0),
        (43.0, 0.5, 0.4, 2.0), (52.0, 0.5, 0.4, 0.0), (57.0, 0.5, 0.4, 0.0), (61.0, 1.5, 0.4, 0.0), (64.0, 0.5, 0.4, 0.0),
    ]));
    s.lane(guitar, TO_ALLEY, &throws(SHUT, &[
        (15.0, 3.5, 0.5, -4.0), (23.0, 3.5, 0.5, 0.0), (25.0, 1.5, 0.4, 0.0), (33.0, 3.5, 0.4, -2.0), (37.0, 3.5, 0.4, 0.0), (41.0, 3.5, 0.4, 0.0),
        (54.0, 2.5, 0.4, 2.0), (59.0, 3.5, 0.4, 0.0), (63.0, 2.5, 0.4, 0.0),
    ]));
    s.lane(organ, TO_ALLEY, &throws(SHUT, &[(25.0, 3.0, 1.0, -4.0), (29.0, 3.0, 1.0, -6.0), (33.0, 3.0, 1.0, -4.0), (59.0, 3.0, 1.0, -2.0)]));
    s.lane(clavi, TO_ALLEY, &throws(-14.0, &[(19.0, 2.5, 1.0, -4.0), (34.0, 2.0, 2.0, -2.0), (42.0, 2.0, 2.0, 0.0)]));
    s.lane(melodica, TO_ECHO, &throws(-20.0, &[
        (5.0, 1.0, 2.0, -9.0), (7.0, 1.0, 2.0, -8.0), (11.0, 2.0, 1.5, -5.0), (15.0, 2.0, 1.0, -4.0), (20.0, 0.0, 0.5, 0.0), (22.0, 1.5, 0.9, 0.0), (26.0, 3.0, 1.0, -3.0),
        (29.0, 3.0, 1.0, -3.0), (32.0, 1.5, 0.9, 0.0), (47.0, 3.0, 1.0, -4.0), (52.0, 0.0, 0.5, 0.0), (64.0, 0.0, 3.0, -4.0),
    ]));
    s.lane(melodica, GHOST, &moves(SHUT, &[(2.0, 3.0, -19.0), (ASHORE, at(63.0, 2.8), -13.5)]));
    s.lane(horns, TO_ALLEY, &throws(-22.0, &[(9.0, 3.5, 0.6, -5.0), (19.0, 3.5, 0.5, -4.0), (21.0, 3.5, 0.6, 0.0), (33.0, 3.5, 0.5, 0.0), (45.0, 2.0, 1.0, -8.0), (51.0, 3.5, 0.6, -2.0), (57.0, 3.5, 0.6, 0.0)]));
    s.lane(voices, TO_ECHO, &throws(-9.0, &[(24.0, 2.5, 1.0, 0.0), (31.0, 1.5, 1.5, 0.0), (42.0, 0.5, 1.0, 0.0), (53.0, 1.5, 1.5, 0.0)]));
    s.lane(voices, TO_ALLEY, &throws(-14.0, &[(19.0, 3.0, 1.0, -3.0), (37.0, 1.5, 1.5, 0.0), (39.0, 2.5, 1.3, 0.0), (55.0, 0.5, 1.5, 0.0)]));
    s.lane(box_, TO_ALLEY, &moves(-8.0, &[(36.0, 43.0, -3.0)]));
    s.lane(bass, TO_ECHO, &throws(SHUT, &[(60.0 - 1.0, 2.0, 0.9, -8.0)]));

    // The siren box is a different animal every time.
    let tin = s.instrument(box_);
    s.set(tin, &[("let go", 0.25)]);
    s.automate(box_, tin, "tone", &[(0.0, 420.0), (4.0, 420.0), (19.0, 2500.0), (42.0, 900.0), (43.9, 5000.0), (46.0, 2600.0), (64.0, 2600.0), (64.5, 420.0)]);
    s.automate(box_, tin, "reach", &moves(0.0, &[(42.0, 44.0, 9.0), (47.0, 48.0, 5.0)]));
    s.automate(box_, tin, "speed", &[(0.0, 1.0), (42.0, 1.2), (43.9, 14.0), (46.9, 6.0), (47.5, 2.0)]);
    s.automate(box_, tin, "slide", &moves(0.0, &[(30.0, 41.0, 36.0), (50.0, 51.0, 36.0)]));
    s.automate(box_, tin, "throat", &moves(2.4, &[(20.0, 21.0, 0.0), (24.0, 25.0, 0.0), (58.0, 63.0, 0.0)]));

    // The second echo is played with its filter.
    s.automate(alley, dub, "sweep", &[
        (0.0, 0.0), (23.5, 0.0), (24.8, -0.6), (25.2, 0.0), (33.5, 0.0), (35.5, 0.6), (36.0, -0.6), (42.0, 0.35), (43.0, 0.0),
        (54.5, 0.0), (56.0, -0.5), (60.0, 0.4), (66.0, -0.3),
    ]);
    s.automate(alley, dub, "feedback", &moves(0.5, &[(23.8, 24.8, 0.8), (33.8, 35.5, 0.85), (41.5, 42.9, 0.85), (54.5, 56.0, 0.8), (59.8, 61.0, 0.75)]));

    // Waves, about eight seconds each.
    let mut surf = vec![(0.0, SHUT), (0.5, -10.0), (1.4, -24.0), (2.5, -12.0), (3.6, -26.0), (4.5, -40.0), (6.0, SHUT), (51.0, SHUT)];
    for (i, high) in [-16.0, -11.0, -13.0].into_iter().enumerate() {
        let a = 52.5 + 2.2 * i as f64;
        surf.extend([(a, -26.0), (a + 0.9, high)]);
    }
    surf.extend([(59.5, -34.0), (62.0, -30.0), (63.5, -15.0), (64.6, -26.0), (65.6, -11.0), (66.6, -24.0), (67.2, -17.0), (END, SHUT)]);
    s.lane(sea, Target::Gain, &surf);
    let foam = s.fx(sea, "eq", "");
    s.set(foam, &[("low cut", 200.0), ("high cut", 3500.0), ("low gain", 6.0), ("output", 11.0)]);

    // Only the lanes worth watching; the others are a click away.
    for t in [echo, alley, riddim, guitar, melodica] {
        s.track(t).show_automation = true;
    }

    let last = s.fx(MASTER, "master", "Gentle finish");
    s.set(last, &[("air", 2.5), ("glue", 0.12), ("loudness", 6.2), ("ceiling", -1.2)]);
    s.finish()
}
