//! Goat on the Church Roof: a fast tune for flat-top, banjo, mandolin, dobro
//! and bass, with one electric guitar that has other ideas.
//!
//! The tune is thought in G, on necks with a capo at the second fret, so it
//! sounds in A. Everything is tablature: a string and a fret for every note.

use innards_engine::VoiceMode;
use innards_song::{MASTER, Note, Project, Target, TempoPoint, beats};

use super::Song;
use crate::Composer;
use crate::compose::{Notes, Shape as _, mel};
use crate::fretboard::{BANJO, MANDOLIN, STANDARD, Take, Touch};

pub const SONG: Song = Song {
    id: "porch",
    title: "Goat on the Church Roof",
    style: "Porch picking",
    blurb: "Five pickers and no drummer: one string model is the flat-top, the banjo, the mandolin and the electric. Open any of them and change the box it is built on.",
    hue: 0.12,
    build,
};

// ---- form, in bars -----------------------------------------------------------------

const KICK_OFF: f64 = 0.0;
const TUNE: f64 = 2.0;
const BANJO_TURN: f64 = 18.0;
const LOOKS_DOWN: f64 = 34.0;
const DOBRO_TURN: f64 = 42.0;
const ALL: f64 = 50.0;
const LADDER: f64 = 66.0;
const END: f64 = 71.0;

const BPM: f64 = 118.0;
const CAPO: u8 = 2;

// ---- the tune, sixteen notes to the bar ------------------------------------------------

/// A part. The last bar comes in two endings.
const A: [&str; 3] = [
    "3=0! 3=2 2=0 3=0 2=3! 2=0 3=2 3=0 1=0! 2=3 2=0 3=2 3=0! 3=2 2=0 2=3",
    "1=3! 1=0 2=3 2=0 3=2! 3=0 3=2 2=0 2=1! 3=2 4=3 3=2 2=1! 2=3 2=1 3=2",
    "3=0! 3=2 2=0 3=0 2=3! 2=0 3=2 3=0 1=0! 2=3 2=0 2=3 1=3! 1=0 2=3 2=0",
];
/// The same road with a drone beside it and slides into the third.
const A_AGAIN: [&str; 3] = [
    "3=2>4! 2=0? 1=0 2=0? 3=2>4! 2=0? 1=0 2=3 1=3! 1=0 2=3 2=0 3=2! 3=0 4=2 3=0",
    "1=3! 1=0 2=3 2=0 3=2! 3=0 3=2 2=0 2=1! 3=2 4=3 3=2 2=1! 1=0 1=1 2=3",
    "3=2>4! 2=0? 1=0 2=0? 3=2>4! 2=0? 1=0 2=3 1=3! 1=5 1=3 1=0 2=3! 2=0 3=2 3=0",
];
const HOME: &str = "3=2! 2=0 2=1 3=2 4=4! 3=2 4=4 4=0 3=0! 4=2 4=0 5=2 6=3! . 4=0? 4=2?";
const UPSTAIRS: &str = "3=2! 2=0 2=1 3=2 4=4! 3=2 4=4 4=0 3=0! 4=2 4=0 5=2 6=3! . 1=0>3! 1=0";
const B: [&str; 3] = [
    "1=3! 1=0 2=1 1=0 1=3! 1=0 2=3 2=1 1=0! 2=1 3=0 2=1 1=0! 2=3 2=1 2=0",
    "2=3! 2=0 3=0 2=0 2=3! 1=0 2=3 2=0 3=2! 3=0 4=2 3=0 3=2! 2=0 3=2 3=0",
    "2=1! 3=2 4=3 3=2 2=1! 1=0 1=1 1=0 2=1! 3=2 2=1 2=3 1=1! 1=0 2=3 2=1",
];

/// The banjo's way: thumb, index, middle, never the same string twice running.
const ROLL_A: [&str; 4] = [
    "3=0! 2 5? 1 3=2>4! 2 5? 1 1=2! 2 5? 1 3=0! 2 5? 1",
    "1=5! 5? 2=3 1=5 3=2>4! 2 5? 1 4=3! 3=2 2=1 1=3 3=2! 2=1 5? 1=3",
    "3=0! 2 5? 1 3=2>4! 2 5? 1 1=2! 2 5? 1 2=3! 1=5 5? 1=2",
    "3=2! 2=1 5? 1 4=4! 3=2 5? 1 3=2>3! 2 5? 1 4=0! 3 5? 1",
];
const ROLL_B: [&str; 4] = [
    "1=5! 2=1 5? 1=2 3=0! 2=1 5? 1=2 1=5! 2=1 5? 3=0 1=2! 5? 2=1 3=0",
    "1=0! 2 5? 3 1=0! 2 5? 3 3=2>4! 5? 1 2 4=2! 3=0 5? 1",
    "2=1! 3=2 5? 1=3 2=1! 3=2 5? 1=3 4=3! 3=2 2=1 1=3 5? 2=1 3=2 1=3",
    "3=2! 2=1 5? 1 4=4! 3=2 5? 1 3=2>3! 2 5? 1 4=0! 3 5? 1",
];

const CHORDS_A: &str = "G | G F | G | D G";
const CHORDS_B: &str = "C | G | F | D G";

fn bars(chords: &str) -> Vec<Vec<&str>> {
    chords.split('|').map(|b| b.split_whitespace().collect()).collect()
}

/// A, A, B, B.
fn whole_tune() -> String {
    format!("{CHORDS_A} | {CHORDS_A} | {CHORDS_B} | {CHORDS_B}")
}

fn sixteenths(t: &mut Take, bar: f64, lines: &[&str]) {
    for (i, line) in lines.iter().enumerate() {
        t.pick((bar + i as f64) * 4.0, 0.25, STANDARD.shape("000000"), line);
    }
}

fn flat_top_tune(first: bool) -> Take {
    let mut t = Take::new(STANDARD.capo(CAPO));
    let (one, two) = if first { (A, A_AGAIN) } else { (A_AGAIN, A) };
    sixteenths(&mut t, 0.0, &one);
    sixteenths(&mut t, 3.0, &[HOME]);
    sixteenths(&mut t, 4.0, &two);
    sixteenths(&mut t, 7.0, &[UPSTAIRS]);
    sixteenths(&mut t, 8.0, &B);
    sixteenths(&mut t, 11.0, &[UPSTAIRS]);
    sixteenths(&mut t, 12.0, &B);
    sixteenths(&mut t, 15.0, &[HOME]);
    t
}

fn banjo_tune() -> Take {
    let mut t = Take::new(BANJO.capo(CAPO));
    for (at, part) in [(0.0, ROLL_A), (4.0, ROLL_A), (8.0, ROLL_B), (12.0, ROLL_B)] {
        for (i, line) in part.iter().enumerate() {
            t.pick((at + i as f64) * 4.0, 0.25, BANJO.shape("000000"), line);
        }
    }
    t
}

// ---- those who keep time --------------------------------------------------------------------

/// Bass note, chord, bass note, chord: the guitar as a drum kit.
fn boom_chuck(chords: &str) -> Take {
    let neck = STANDARD.capo(CAPO);
    let mut t = Take::new(neck);
    for (i, bar) in bars(chords).iter().enumerate() {
        let beats_each = 4 / bar.len();
        for (h, chord) in bar.iter().enumerate() {
            let (frets, low, high) = match *chord {
                "G" => ("320003", "6!", "4"),
                "F" => ("133211", "6!", "4"),
                "C" => ("x32010", "5!", "4"),
                "D" => ("xx0232", "4!", "3"),
                "Em" => ("022000", "6!", "5"),
                "Am" => ("x02210", "5!", "4"),
                _ => panic!("no shape for {chord}"),
            };
            let shape = neck.shape(frets);
            // The strokes leave the thumb's string to the thumb.
            let mut top = shape;
            top[..3].fill(None);
            for b in 0..beats_each {
                let at = (i * 4 + h * beats_each + b) as f64;
                t.pick(at, 0.5, shape, if b % 2 == 0 { low } else { high });
                t.strum(at + 0.5, 0.25, top, if (i + b) % 3 == 2 { "du" } else { "D." });
            }
        }
    }
    t
}

fn chop(chords: &str) -> Take {
    let mut t = Take::new(MANDOLIN);
    for (i, bar) in bars(chords).iter().enumerate() {
        let beats_each = 4 / bar.len();
        for (h, chord) in bar.iter().enumerate() {
            let shape = MANDOLIN.shape(match *chord {
                "G" => "xx2245",
                "F" => "xx4523",
                "C" => "xx7455",
                "D" => "xx1224",
                "Em" => "xx6442",
                "Am" => "xx4422",
                _ => panic!("no chop for {chord}"),
            });
            for b in 0..beats_each {
                t.strum((i * 4 + h * beats_each + b) as f64 + 0.5, 0.25, shape, if (i + b) % 7 == 6 { "Cx" } else { "C." });
            }
        }
    }
    t
}

fn bass(chords: &str, walk: bool) -> Notes {
    let mut out = Notes::new();
    let list = bars(chords);
    let low = |c: &str| match c {
        "G" => (33u8, 40u8),
        "F" => (43, 38),
        "C" => (38, 33),
        "D" => (40, 35),
        "Em" => (42, 37),
        "Am" => (35, 42),
        _ => panic!("no bass for {c}"),
    };
    for (i, bar) in list.iter().enumerate() {
        let each = 4 / bar.len();
        for (h, chord) in bar.iter().enumerate() {
            let (root, fifth) = low(chord);
            for b in 0..each {
                let key = if b % 2 == 0 { root } else { fifth };
                let at = (i * 4 + h * each + b) as f64;
                let last = walk && bar.len() == 1 && b == 3;
                out.push(Note::new(at, if last { 0.45 } else { 0.8 }, key, if b % 2 == 0 { 0.8 } else { 0.68 }));
                if last {
                    let next = low(list.get(i + 1).map_or("G", |b| b[0])).0;
                    out.push(Note::new(at + 0.5, 0.42, if next > key { next - 1 } else { next + 2 }, 0.62));
                }
            }
        }
    }
    out
}

/// A heel on a board, and a toe.
fn foot(n: usize) -> Notes {
    (0..n * 4).map(|b| Note::new(b as f64, 0.3, if b % 2 == 0 { 36 } else { 35 }, if b % 2 == 0 { 0.5 } else { 0.4 })).collect()
}

// ---- the electric guitar ------------------------------------------------------------------------

/// Low strings, slowly, with a bend where a word would be.
const DOWN_THERE: &[(f64, u8, u8, f32)] = &[
    (0.0, 6, 0, 0.88), (1.0, 6, 3, 0.7), (1.5, 5, 0, 0.78), (2.5, 5, 1, 0.66), (2.75, 5, 2, -0.6), (3.5, 5, 0, 0.6),
    (4.0, 5, 3, 0.88), (5.0, 4, 0, 0.64), (5.5, 4, 2, 0.78), (7.0, 4, 0, 0.6), (7.5, 5, 3, 0.62),
    (8.0, 5, 2, 0.86), (9.0, 5, 0, 0.62), (9.5, 6, 3, 0.82), (11.0, 5, 0, 0.6), (11.5, 5, 2, 0.66),
    (12.0, 5, 0, 0.84), (12.5, 5, 2, -0.6), (13.0, 5, 0, -0.55), (13.5, 6, 2, 0.82), (15.0, 6, 3, 0.62), (15.5, 6, 2, 0.58),
    (16.0, 6, 0, 0.92), (17.0, 5, 2, 0.74), (17.5, 4, 2, 0.82), (18.5, 3, 0, 0.7), (19.0, 3, 2, 0.78), (19.25, 3, 4, -0.7),
    (20.0, 2, 1, 0.88), (21.0, 3, 0, 0.62), (21.5, 3, 2, 0.74), (22.5, 3, 0, 0.62), (23.0, 4, 2, 0.72),
    (24.0, 3, 2, 0.86), (25.0, 3, 0, 0.6), (25.5, 4, 2, 0.74), (26.5, 4, 0, 0.64), (27.0, 5, 3, 0.7),
    (28.0, 4, 0, 0.9),
    (30.0, 4, 0, 0.6), (30.25, 4, 2, 0.62), (30.5, 4, 4, 0.65), (30.75, 3, 0, 0.68), (31.0, 3, 2, 0.72), (31.25, 3, 4, 0.76), (31.5, 2, 1, 0.8), (31.75, 2, 3, 0.85),
];

// ---- the dobro --------------------------------------------------------------------------------------

/// Beat, length, key, loudness; a negative loudness slides on from the note before.
fn slides(line: &[(f64, f64, u8, f32)], seed: u64) -> Notes {
    let written: Notes = line
        .iter()
        .map(|&(at, len, key, vel)| {
            let mut n = Note::new(at, len, key, vel.abs());
            n.slide = vel < 0.0;
            n
        })
        .collect();
    let mut out = written.human(0.007, 0.08, seed);
    // Whoever slides doesn't lift the bar: the string goes on without a gap.
    for i in 1..out.len() {
        if out[i].slide {
            out[i - 1].len = out[i].start - out[i - 1].start;
        }
    }
    out
}

/// The B part twice, sung by a bar of steel, in A.
const DOBRO: &[(f64, f64, u8, f32)] = &[
    (0.0, 0.25, 67, 0.7), (0.25, 1.25, 69, -0.8), (1.5, 0.5, 66, 0.6), (2.0, 1.0, 66, 0.75), (3.0, 0.5, 64, -0.6), (3.5, 0.5, 62, 0.6),
    (4.0, 0.25, 62, 0.7), (4.25, 1.25, 64, -0.8), (5.5, 0.5, 61, 0.6), (6.0, 0.25, 59, 0.7), (6.25, 0.75, 61, -0.7), (7.0, 0.5, 59, 0.6), (7.5, 0.5, 57, 0.65),
    (8.0, 1.5, 62, 0.8), (9.5, 0.5, 64, 0.6), (10.0, 0.25, 65, 0.7), (10.25, 1.25, 67, -0.8), (11.5, 0.5, 64, 0.6),
    (12.0, 0.5, 64, 0.75), (12.5, 0.5, 62, 0.6), (13.0, 0.25, 59, 0.7), (13.25, 0.75, 61, -0.7), (14.0, 1.5, 57, 0.8), (15.5, 0.5, 64, 0.6),
    (16.0, 0.25, 72, 0.75), (16.25, 1.25, 74, -0.85), (17.5, 0.5, 73, 0.6), (18.0, 1.0, 71, 0.75), (19.0, 1.0, 69, -0.7),
    (20.0, 0.25, 67, 0.7), (20.25, 1.75, 69, -0.8), (22.0, 0.5, 64, 0.7), (22.5, 0.5, 66, 0.62), (23.0, 1.0, 69, 0.7),
    (24.0, 0.25, 69, 0.75), (24.25, 1.25, 71, -0.8), (25.5, 0.5, 67, 0.6), (26.0, 1.0, 67, 0.75), (27.0, 1.0, 64, -0.65),
    (28.0, 0.5, 64, 0.75), (28.5, 0.5, 66, 0.62), (29.0, 0.5, 64, 0.65), (29.5, 0.5, 59, 0.62), (30.0, 0.25, 55, 0.7), (30.25, 1.6, 57, -0.8),
];

// ---- the porch ----------------------------------------------------------------------------------------

fn build() -> Project {
    let mut s = Composer::new("Goat on the Church Roof", BPM, "A", "mixolydian");
    s.p.notes = "Nobody knows how it got up there. It took five people two and a half minutes to get it down again.\n\n\
        Flat-top, banjo, mandolin and the electric guitar are the same device: twelve strings’ worth of delay lines in front of a box. \
        What makes them different is on the page “Soundbox”: spruce, a small box, a drum skin, or no box at all.\n\n\
        A turn each. The tune is eight bars of A and eight of B, sixteen notes to the bar, and the flat seventh (G in the key of A) is the step that isn’t there when the goat looks down."
        .into();
    for (at, name) in [
        (KICK_OFF, "Somebody starts"),
        (TUNE, "Up it goes"),
        (BANJO_TURN, "Banjo"),
        (LOOKS_DOWN, "It looks down"),
        (DOBRO_TURN, "Dobro"),
        (ALL, "Everybody"),
        (LADDER, "The ladder"),
    ] {
        s.marker(at, name);
    }
    // They can't help it: every turn is a little faster.
    for (bar, bpm) in [
        (KICK_OFF, 114.0), (TUNE, 117.0), (10.0, 118.0), (BANJO_TURN, 119.0), (LOOKS_DOWN - 0.5, 116.0), (LOOKS_DOWN, 108.0), (LOOKS_DOWN + 7.0, 110.0), (LOOKS_DOWN + 7.5, 115.0),
        (DOBRO_TURN, 118.0), (ALL, 121.0), (58.0, 122.0), (LADDER, 121.0), (LADDER + 1.5, 112.0), (LADDER + 2.0, 104.0),
    ] {
        let tick = beats(bar * 4.0);
        s.p.tempo.retain(|t| t.tick != tick);
        s.p.tempo.push(TempoPoint::new(tick, bpm));
    }

    let flat_top = s.synth("Flat-top", "strum", "porch dreadnought", 0.1);
    let banjo = s.synth("Banjo", "strum", "five strings and a skin", 0.16);
    let mandolin = s.synth("Mandolin", "strum", "eight small strings", 0.05);
    let rhythm = s.synth("Other flat-top", "strum", "attic parlour", 0.13);
    let dobro = s.synth("Dobro", "steel", "hubcap", 0.55);
    let electric = s.synth("Electric", "strum", "dust and chrome", 0.93);
    let bass_t = s.synth("Upright", "upright", "slap that wood", 0.72);
    let boot = s.synth("Boot", "brushes", "paper and pencil", 0.02);
    let bell = s.synth("Goat bell", "bells", "hand bell", 0.2);
    let porch = s.bus("Porch", 0.3);
    let yard = s.bus("Church yard", 0.45);

    let who = |late: f64, loose: f64, uneven: f32, seed: u64| Touch { late, loose, uneven, seed };
    let tune = whole_tune();

    // ---- flat-top
    let mut t = Take::new(STANDARD.capo(CAPO));
    let g = STANDARD.shape("320003");
    t.pick(0.0, 0.25, g, "6! . 3+2+1? . 4 . 3+2+1? 2? 6! . 3+2+1? . 5=0 . 5=2 .");
    t.pick(4.0, 0.25, g, "6! . 3+2+1? . 4 . 3+2+1? . 6=3! 5=0 5=2 5=3 4=0! 4=2 4=4 4=2");
    s.clip(flat_top, KICK_OFF, 2.0, "Follow me", 2.0, t.notes(8.0, BPM, &who(0.0, 4.0, 0.08, 1)));
    s.clip(flat_top, TUNE, 16.0, "The tune", 16.0, flat_top_tune(true).notes(64.0, BPM, &who(0.0, 4.5, 0.1, 2)));
    let back = |t: Take, k: f32| {
        let mut t = t;
        t.shape_level(&[(0.0, k)]);
        t
    };
    s.clip(flat_top, BANJO_TURN, 16.0, "Boom-chuck", 16.0, back(boom_chuck(&tune), 0.72).notes(64.0, BPM, &who(2.0, 4.0, 0.1, 3)));
    s.clip(flat_top, LOOKS_DOWN, 8.0, "Holding the ladder", 8.0, {
        let mut t = Take::new(STANDARD.capo(CAPO));
        for (i, c) in ["022000", "x32010", "320003", "xx0232", "022000", "x32010", "x02210", "xx0232"].iter().enumerate() {
            t.strum(i as f64 * 4.0, 1.0, STANDARD.shape(c), if i % 2 == 0 { "D..." } else { "d.d." });
        }
        back(t, 0.62).notes(32.0, 110.0, &who(4.0, 5.0, 0.1, 4))
    });
    let two_bs = format!("{CHORDS_B} | {CHORDS_B}");
    s.clip(flat_top, DOBRO_TURN, 8.0, "Boom-chuck", 8.0, back(boom_chuck(&two_bs), 0.74).notes(32.0, BPM, &who(2.0, 4.0, 0.1, 5)));
    s.clip(flat_top, ALL, 16.0, "The tune, again", 16.0, back(flat_top_tune(false), 1.06).notes(64.0, BPM, &who(-1.0, 4.0, 0.09, 6)));
    let mut t = Take::new(STANDARD.capo(CAPO));
    t.pick(0.0, 0.25, STANDARD.shape("000000"), "3=2! 2=0 2=1 3=2 4=4! 3=2 4=4 4=0 3=0! 3=0 4=3 4=2 4=0! 5=3 5=2 5=0");
    t.pick(4.0, 0.25, g, "6! . . . . . . .");
    t.strum(10.0, 1.0, g, "D");
    s.clip(flat_top, LADDER, END - LADDER, "Down", END - LADDER, t.notes(17.0, BPM, &who(0.0, 4.0, 0.08, 7)));

    // ---- rhythm guitar joins for the last time through
    s.clip(rhythm, ALL, 16.0, "Boom-chuck", 16.0, back(boom_chuck(&tune), 0.8).notes(64.0, BPM, &who(3.0, 4.0, 0.1, 8)));

    // ---- banjo
    s.clip(banjo, BANJO_TURN, 16.0, "Banjo's turn", 16.0, banjo_tune().notes(64.0, BPM, &who(-2.0, 3.0, 0.1, 9)));
    let half = |cut: f64, k: f32, seed: u64| {
        let mut t = Take::new(BANJO.capo(CAPO));
        for (i, line) in ROLL_B.iter().chain(&ROLL_B).enumerate() {
            t.pick(i as f64 * 4.0, 0.25, BANJO.shape("000000"), line);
        }
        t.shape_level(&[(0.0, k), (cut, k)]);
        t.notes(32.0, BPM, &who(-1.0, 3.0, 0.12, seed))
    };
    s.clip(banjo, DOBRO_TURN, 8.0, "Behind the dobro", 8.0, half(32.0, 0.55, 10));
    s.clip(banjo, ALL, 16.0, "Everybody", 16.0, back(banjo_tune(), 0.85).notes(64.0, BPM, &who(-1.0, 3.0, 0.1, 11)));
    let mut t = Take::new(BANJO.capo(CAPO));
    t.pick(0.0, 0.25, BANJO.shape("000000"), "3=2! 2=1 5? 1 4=4! 3=2 5? 1 3=0! 2 5? 1 4=0! 2 5? 1 | 3=0! . . . . . . .");
    t.pick(9.0, 0.125, BANJO.shape("000000"), "4? 3? 2 1 5 . . . 4+3+2+1!");
    s.clip(banjo, LADDER, END - LADDER, "Down", END - LADDER, t.notes(17.0, BPM, &who(0.0, 3.0, 0.08, 12)));

    // ---- mandolin
    s.clip(mandolin, TUNE + 4.0, 12.0, "Chop", 12.0, chop(&format!("{CHORDS_A} | {two_bs}")).notes(48.0, BPM, &who(1.0, 3.5, 0.1, 13)));
    s.clip(mandolin, BANJO_TURN, 16.0, "Chop", 16.0, chop(&tune).notes(64.0, BPM, &who(1.0, 3.5, 0.1, 14)));
    // Trembling double stops above the electric guitar.
    let shiver = |pairs: &[(f64, f64, u8, u8, u8)]| {
        let mut t = Take::new(MANDOLIN);
        for &(at, len, string, a, b) in pairs {
            let n = (len * 6.0) as usize;
            for i in 0..n {
                let arc = (i as f32 / n as f32 * std::f32::consts::PI).sin();
                let vel = 0.2 + 0.2 * arc + if i % 2 == 0 { 0.05 } else { 0.0 };
                t.line(at + i as f64 / 6.0, &[(0.0, string + 1, a, vel), (0.006, string, b, vel * 0.9)]);
            }
        }
        t
    };
    s.clip(mandolin, LOOKS_DOWN + 4.0, 4.0, "Shiver", 4.0, shiver(&[(0.0, 3.5, 1, 9, 9), (4.0, 3.5, 1, 9, 10), (8.0, 3.5, 1, 9, 10), (12.0, 2.0, 1, 7, 7)]).notes(16.0, 110.0, &who(0.0, 5.0, 0.12, 15)));
    s.clip(mandolin, DOBRO_TURN, 8.0, "Chop", 8.0, chop(&two_bs).notes(32.0, BPM, &who(1.0, 3.5, 0.1, 16)));
    // For the last time through it doubles the tune an octave up.
    let above = flat_top_tune(false).notes(64.0, BPM, &who(2.0, 5.0, 0.12, 17)).up(12).vel(0.82).cut(32.0, 64.0);
    s.clip(mandolin, ALL, 8.0, "Chop", 8.0, chop(&format!("{CHORDS_A} | {CHORDS_A}")).notes(32.0, BPM, &who(1.0, 3.5, 0.1, 18)));
    s.clip(mandolin, ALL + 8.0, 8.0, "The tune, upstairs", 8.0, above);
    let mut t = Take::new(MANDOLIN);
    t.strum(0.0, 1.0, MANDOLIN.shape("xx1224"), "C.").strum(2.0, 1.0, MANDOLIN.shape("xx2245"), "C.C").strum(10.0, 1.0, MANDOLIN.shape("xx2245"), "D");
    s.clip(mandolin, LADDER, END - LADDER, "Down", END - LADDER, t.notes(16.0, BPM, &who(0.0, 3.0, 0.08, 19)));

    // ---- dobro
    s.clip(dobro, TUNE + 8.0, 8.0, "Leaning in", 8.0, slides(&[
        (1.5, 0.25, 64, 0.5), (1.75, 1.9, 66, -0.5), (5.5, 0.25, 59, 0.5), (5.75, 2.0, 61, -0.5), (9.5, 0.25, 69, 0.5), (9.75, 2.0, 71, -0.5),
        (17.5, 0.25, 72, 0.55), (17.75, 1.9, 74, -0.55), (21.5, 0.25, 71, 0.5), (21.75, 2.0, 69, -0.5), (25.5, 0.25, 65, 0.5), (25.75, 2.0, 67, -0.5), (30.0, 0.25, 55, 0.6), (30.25, 1.5, 57, -0.6),
    ], 20));
    s.clip(dobro, LOOKS_DOWN, 4.0, "Far below", 4.0, slides(&[(2.0, 0.5, 66, 0.4), (2.5, 1.4, 69, -0.4), (6.0, 0.5, 66, 0.4), (6.5, 1.4, 62, -0.4), (10.0, 0.5, 64, 0.4), (10.5, 1.4, 69, -0.4), (14.0, 0.5, 68, 0.45), (14.5, 1.4, 64, -0.4)], 34));
    s.clip(dobro, DOBRO_TURN, 8.0, "Dobro's turn", 8.0, slides(DOBRO, 21));
    s.clip(dobro, ALL + 8.0, 8.0, "Everybody", 8.0, slides(DOBRO, 22).vel(0.72));
    s.clip(dobro, LADDER + 1.0, 4.0, "Down", 4.0, slides(&[(2.0, 2.0, 81, 0.5), (4.0, 0.5, 57, -0.6), (6.0, 5.0, 69, 0.55)], 35));

    // ---- electric
    let mut t = Take::new(STANDARD.capo(CAPO));
    t.line(0.0, DOWN_THERE);
    s.clip(electric, LOOKS_DOWN, 8.0, "It looks down", 8.0, t.notes(32.0, 110.0, &who(8.0, 6.0, 0.08, 23)));
    // It keeps to the back of the porch after that, two strings at a time.
    let mut t = Take::new(STANDARD.capo(CAPO));
    for (i, bar) in bars(&tune).iter().enumerate().skip(8) {
        let (string, fret) = match bar[0] {
            "C" => (5, 3),
            "F" => (4, 3),
            "D" => (4, 0),
            _ => (6, 3),
        };
        let at = i as f64 * 4.0;
        t.line(at, &[(0.0, string, fret, 0.7), (1.5, string, fret, 0.55), (2.0, string, fret, 0.66), (3.5, string, fret, 0.5)]);
    }
    s.clip(electric, ALL, 16.0, "At the back", 16.0, t.notes(64.0, BPM, &who(3.0, 4.0, 0.08, 24)));
    let mut t = Take::new(STANDARD.capo(CAPO));
    t.line(0.0, &[(4.0, 6, 3, 0.8), (6.0, 6, 1, 0.7), (8.0, 6, 3, -0.6), (10.0, 6, 3, 0.8)]);
    s.clip(electric, LADDER, END - LADDER, "Down", END - LADDER, t.notes(17.0, 110.0, &who(4.0, 4.0, 0.08, 25)));

    // ---- bass and boot
    s.clip(bass_t, TUNE + 4.0, 12.0, "Two-beat", 12.0, bass(&format!("{CHORDS_A} | {two_bs}"), true).human(0.008, 0.07, 26));
    s.clip(bass_t, BANJO_TURN, 16.0, "Two-beat", 16.0, bass(&tune, true).human(0.008, 0.07, 27));
    s.clip(bass_t, LOOKS_DOWN, 8.0, "Slowly", 8.0, mel("f#2:3 c#2:1 d2:3 a1:1 a1:3 c#2:1 e2:3 g#1:1 f#2:3 c#2:1 d2:3 a1:1 b1:3 f#2:1 e2:2 e2:.5 f#2 g2 g#2").vel(0.95).human(0.01, 0.06, 28));
    s.clip(bass_t, DOBRO_TURN, 8.0, "Two-beat", 8.0, bass(&two_bs, true).human(0.008, 0.07, 29));
    s.clip(bass_t, ALL, 16.0, "Two-beat", 16.0, bass(&tune, true).human(0.008, 0.07, 30));
    s.clip(bass_t, LADDER, 5.0, "Down", 5.0, mel("e2:1 b1:1 a1:1 e1:1 a1:1.5! .:4.5 a1:5!"));
    s.clip(boot, BANJO_TURN, 16.0, "Boot", 16.0, foot(16).human(0.008, 0.1, 31));
    s.clip(boot, DOBRO_TURN, 8.0, "Boot", 8.0, foot(8).human(0.008, 0.1, 32));
    s.clip(boot, ALL, 17.0, "Boot", 17.0, foot(17).vel(1.15).human(0.008, 0.1, 33));

    // ---- the goat
    s.clip(bell, LOOKS_DOWN - 1.0, 9.0, "Goat", 9.0, mel(".:3.5 e6:.25? e6:.5? .:7.6 e6:.3? .:12 e6:.25? .:.2 e6:.5? .:3 e6:.3?"));
    s.clip(bell, LADDER + 1.0, 2.0, "Goat", 2.0, mel(".:3 e6:.25? e6:.5? .:.4 e6:.5"));

    // ---- the desk
    let d = s.instrument(electric);
    s.p.device_mut(d).expect("just made").voice = VoiceMode { legato: true, ..VoiceMode::poly(6) };
    let amp = s.fx(electric, "cleanamp", "slow pulse");
    s.set(amp, &[("input", 3.0), ("gain", 4.5), ("treble", 5.0), ("speed", 5.6), ("tremolo", 0.55), ("reverb", 0.38)]);
    for (t, db, pan) in [
        (flat_top, -6.5, -0.1), (banjo, 7.5, 0.35), (mandolin, -4.0, -0.5), (rhythm, -4.0, 0.6), (dobro, 2.5, -0.3), (electric, -7.0, 0.15),
        (bass_t, -3.5, 0.0), (boot, 4.0, 0.0), (bell, -9.0, 0.5), (porch, -5.0, 0.0), (yard, -9.0, 0.0),
    ] {
        s.mix(t, db, pan);
    }
    s.tweak(bass_t, &[("bottom", 5.0), ("definition", -2.0)]);
    for (t, knobs) in [
        (flat_top, &[("low cut", 70.0), ("freq 1", 210.0), ("gain 1", -1.5), ("high freq", 5000.0), ("high gain", 3.0)][..]),
        (banjo, &[("low cut", 140.0), ("freq 4", 2800.0), ("gain 4", -1.0), ("high freq", 5500.0), ("high gain", 3.0)]),
        (mandolin, &[("low cut", 180.0), ("high freq", 5000.0), ("high gain", 2.0)]),
        (rhythm, &[("low cut", 140.0), ("freq 1", 350.0), ("gain 1", -2.0)]),
        (dobro, &[("low cut", 150.0)]),
        (electric, &[("low cut", 70.0)]),
    ] {
        let d = s.fx(t, "eq", "");
        s.set(d, knobs);
    }
    let d = s.fx(porch, "room", "Living room");
    s.set(d, &[("mix", 1.0), ("size", 6.0), ("decay", 0.55)]);
    let d = s.fx(yard, "hall", "Small chapel");
    s.set(d, &[("mix", 1.0), ("low cut", 250.0), ("high cut", 7000.0), ("decay", 1.9)]);
    for (t, near, far) in [
        (flat_top, -12.0, -22.0), (banjo, -11.0, -24.0), (mandolin, -10.0, -18.0), (rhythm, -10.0, -26.0), (dobro, -12.0, -16.0), (electric, -20.0, -14.0),
        (bass_t, -18.0, -60.0), (boot, -10.0, -30.0), (bell, -30.0, 0.0),
    ] {
        s.send(t, porch, near);
        s.send(t, yard, far);
    }
    // Whoever has the tune takes a step towards the microphone.
    for (t, points) in [
        (flat_top, &[(0.0, -2.5), (BANJO_TURN - 0.1, -2.5), (BANJO_TURN, -5.5), (ALL - 0.1, -5.5), (ALL, -3.0), (ALL + 8.0, -2.5)][..]),
        (banjo, &[(BANJO_TURN, 5.5), (DOBRO_TURN - 0.1, 5.5), (DOBRO_TURN, 2.5), (ALL - 0.1, 2.5), (ALL, 1.0), (ALL + 2.0, 1.0), (ALL + 4.0, 3.125), (LADDER, 3.5)]),
        (dobro, &[(0.0, -3.0), (DOBRO_TURN - 0.1, -3.0), (DOBRO_TURN, 0.0), (ALL - 0.1, 0.0), (ALL, -2.0), (LADDER, 0.0)]),
        (electric, &[(0.0, -3.0), (DOBRO_TURN, -3.0), (ALL, -7.0), (LADDER, -4.0)]),
    ] {
        s.lane(t, Target::Gain, points);
    }
    // Five boxes that all like to talk around 1 kHz.
    let d = s.fx(MASTER, "eq", "");
    s.set(d, &[("low freq", 120.0), ("low gain", 3.0), ("freq 2", 1400.0), ("gain 2", -5.0), ("q 2", 0.5), ("high freq", 6500.0), ("high gain", 6.0)]);
    let d = s.fx(MASTER, "master", "Gentle finish");
    s.set(d, &[("loudness", 4.5), ("air", 2.0), ("ceiling", -1.2)]);
    s.finish()
}
