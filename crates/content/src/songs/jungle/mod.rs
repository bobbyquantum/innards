//! Understorey: atmospheric drum and bass with breaks cut by hand.
//!
//! F♯ minor until the clearing, where the bass walks down from D to E and
//! comes out a minor third higher. The tune is one rhythm, 3 + 3 + 6
//! sixteenth-pairs, four times over four chords; the bass of the second drop
//! takes that rhythm over.

pub(super) mod breaks;
mod undertow;

use std::sync::Arc;

use innards_devices::samplers::{Character, PLAIN, with_character};
use innards_dsp::Zone;
use innards_engine::Patch;
use innards_song::*;

use super::Song;
use crate::compose::*;
use breaks::{BRICKWORK, RUNAWAY, SWING, under};

pub const SONG: Song = Song {
    id: "jungle",
    title: "Understorey",
    style: "Atmospheric jungle",
    blurb: "Two breaks cut sixteenth by sixteenth over a bass with a river inside: open Undertow and follow the wires of “current”.",
    hue: 0.36,
    build,
};

const BPM: f64 = 172.0;
/// Seconds per bar.
const BAR: f64 = 240.0 / BPM;

// Where things happen, in bars.
const MIST: f64 = 0.0;
const DROPS: f64 = 12.0;
const CANOPY: f64 = 20.0;
const UNDERTOW: f64 = 36.0;
const CLEARING: f64 = 60.0;
const PEDAL: f64 = 76.0;
const FLOOD: f64 = 80.0;
const TUNE: f64 = 88.0;
const SLOW: f64 = 96.0;
const HIGH: f64 = 104.0;
const LAST: f64 = 112.0;
const STILL: f64 = 124.0;
const END: f64 = 128.0;

// ---- the notes ---------------------------------------------------------------------------------

/// The tune, eight bars: up the chord to its ninth, and each time home by
/// another way.
const TUNE_HEAD: &str = "c#5:1.5 e5 g#5:3! e5:1 c#5 | c#5:1.5 e5 g#5:2! f#5:3 | d5:1.5 c#5 a4:3! b4:1 c#5 |";
const TUNE_REST: &str = "b4:1.5 a4 f#4:3! .:2";
const TUNE_LIFT: &str = "b4:1.5 c#5 e5:3! f#5:2";
const HOME: [&str; 4] = ["F#m9", "Dmaj7#11", "Bm9", "E9sus4"];
const AWAY: [&str; 4] = ["Am9", "Fmaj7#11", "Dm9", "G9sus4"];

/// Drop one: the ground hardly moves, one bar leans on the flat second.
const DARK: [(&str, f64); 4] = [("F#m9", 16.0), ("Dmaj9", 8.0), ("E9sus4", 4.0), ("Gmaj7#11", 4.0)];
const FLOODED: [(&str, f64); 5] = [("Am9", 12.0), ("Bbmaj7#11", 4.0), ("Fmaj9", 8.0), ("G69", 4.0), ("E7#9", 4.0)];

/// The clearing: a bass that walks down eight steps, and the long tune.
const OPEN: [&str; 8] = ["Dmaj9", "A/C#", "Bm11", "Amaj9", "Gmaj9", "D/F#", "Fmaj7#11", "E7"];
const LONG_TUNE: &str = "c#5:1.5 e5 a5:3! g#5:1 f#5 | e5:3 c#5:1 e5:4 | b4:1.5 d5 f#5:3! e5:1 d5 | c#5:3 b4:1 g#4:4 |\
     a4:1.5 d5 f#5:3! e5:1 d5 | a5:3! f#5:1 e5:4 | e5:1.5 g5 b5:3! a5:1 g5 | a5:3! g#5:5";

const SUB_HOME: &str = "f#1:3 .:.5 e1 f#1:2.5 c#2:1 a1:.5 | d2:3 .:.5 c#2 d2:2.5 a1:1.5 | b1:3 .:.5 a1 b1:2.5 f#1:1.5 | e1:3 .:.5 e1 e1:2 b1:1 d2:.5 e2";

/// The reese of drop one, eight bars. It asks for six and answers for two.
const REESE_ONE: &str = "f#1:3 .:.5 e1 | f#1:1.5 a1:1~ g1:1.5~ | f#1:3 .:.5 c#2 | b1:1 a1:.5~ f#1:1 e1:.5~ .:1 |\
     d2:3 .:.5 c#2 | d2:1.5 c#2:1~ a1:1.5~ | e1:3 .:.5 e1 | g1:2 f#1:.5~ e1~ .:1";
const REESE_TWO: &str = "f#1:2 .:.5 f#1 a1:1~ | f#1:1 .:.5 c#2 b1:.5~ a1~ f#1:1~ | f#1:2 .:.5 e1 g1:1~ | f#1:1.5 .:.5 e1:.5 f#1 .:1 |\
     d2:2 .:.5 d2 c#2:1~ | a1:1.5 b1:1~ d2:1.5~ | e1:1.5 e2:.5 b1:1~ e1 | g1:1.5 .:.5 g1:.5 f#1~ g1:1~";

/// Drop two starts from scratch: short, off the beat, diving.
const REESE_FLOOD: &str = "a1:1.5 .:.5 a1 g1 a1:1 | c2:1.5 a1:.5~ . e1 g1:1~ | a1:1 .:.5 a1 . a1 c2~ d2~ | bb1:2.5 a1:.5~ g1:1~ |\
     f1:1.5 .:.5 f1 e1 f1:1 | a1:1.5 f1:.5~ . c2 a1:1~ | g1:1 .:.5 g1 . g1 a1~ b1~ | e1:1.5 e2:.5 g#1~ .:1.5";
/// The rhythm of the tune, in the bass.
const REESE_TUNE: &str = "a1:1.5 a1 e1:1 | a1:3 g1:1~ | f1:1.5 f1 c2:1 | f1:3 e1:1~ | d2:1.5 d2 a1:1 | d2:3 c2:1~ | g1:1.5 g1 d2:1 | g1:2 .:.5 b1 e1:1";
const REESE_SLOW: &str = "a1:7 e1:1~ | f1:6 g1:2~";
const REESE_CLIMB: &str = "a1:1.5 .:.5 a1:1.5 c2:.5~ | d2:1.5 .:.5 d2:1.5 e2:.5~ | f1:1.5 .:.5 f1:1.5 g1:.5~ | e1:1 e1:.5 e1 e2 .:1.5";

// ---- the drums ---------------------------------------------------------------------------------

const B_MIST: [&str; 8] = [
    "K.k. S.hg qgkk S.hg", "qgk. S.hg qgC. h.S.", "K.k. S.hg qgkk S.hg", "qgk. S.hg qgC. h.Sg",
    "K.k. S.hg qgkk S.hg", "qgk. S.hg qgC. h.S.", "K.k. S.hg qgk. S.hg", "hgk. S.gg k.S. h.S(gg)",
];
const B_DROPS: [&str; 8] = [
    "K.k. S.hg qgkk S.hg", "K.h. S.hg qgk. S.hs", "K.k. S.gg hgk. S.hg", "hgk. S.hg qgC. h.S.",
    "K.kg S.hg qgk. S.hg", "K.h. S.k. h.S. k.Sg", "K.k. S.hg qSk. S.(gg)g", "K... S... ,,,, ,,,,",
];
const B_CANOPY: [&str; 16] = [
    "C.k. S.hg qgk. S.hg", "K.h. S.hg qgkk S.hs", "K.k. S.hg qgk. S.hg", "hgk. S.hg qgC. h.S.",
    "K.k. S.gg hgk. S.hg", "K.hk S.hg qgk. S.(gg)g", "K.k. S.hs q.kk S.hg", "K.h. S.k. .S.k (ss)S(ss)S",
    "C.k. S.hg qgk. S.hg", "K.hg S.hg kgk. S.hs", "K.k. S.(gg)g qgkk S.hg", "hgk. S.hg S.k. h.S.",
    "K.kg S.hg qgk. S.gs", "K.h. S.kg hSk. S.hg", "K.k. S.hg k.S. kkS.", "(KK)K(SS)S ,,,, ,,g(gg) s(ss)S(SSS)",
];
/// Runaway in the first drop; empty bars are Brickwork's.
const B_UNDER_A: [&str; 24] = [
    "C.k. S.hg qgk. S.hg", "K.hk S.hg hgk. S.(gg)s", "K.k. S.hg qgkk S.hg", "",
    "K.k. S.hg qSk. S.hg", "hgk. S.hg S.kk h.S.", "K.(hh)g S.hg qgk. S.hs", "K,,, S,,, (kk)(kk)(kk)(kk) S(ss)(SS)(SSS)",
    "C.k. S.hg qgk. S.hg", "K.hg S.k. hSk. S.gg", "", "hgk. S.hg S.C. h.S.",
    "K.k. S.hS .gk. S.hg", "K.k. S.(ggg)g qgkk S.hs", "", "K,,K ,,S, (ss)(ss),, (SSSS)(SS)S,",
    "C.k. S.hg kgk. S.hg", "K.kS .ghS .gk. S.hg", "K.k. S.hg qgkk S(gg)hs", "",
    "K.k. S.hg S.k. S.hg", "hgkg S.hg qS.k h.S.", "K.k. SgSg k.S. kkS(ss)", "K.S. k,S, (kk)S(kk)S ,,,,",
];
const B_UNDER_B: [&str; 24] = [
    "", "", "", "K.k. S.gg gsK. S(gg)SR",
    "", "", "", "",
    "K... S..g ..K. S...", "", "K.kg S.gs gkK. S.gR", "",
    "", "K... S... .... ....", "KkK. S.gs k.S. kSR.", "",
    "K... S... ..K. S...", "", "", "K.k. S.gs g.Kk S.R.",
    "K... S... ..K. S...", "", "", "",
];
const B_PEDAL: [&str; 4] = ["h.h. h.hg h.h. h.hg", "hgh. S.hg hgh. S.gg", "K.kk K.kk S.S. SsSs", "(KK)(SS)(KK)(SS) (SSS)(SSS)(SSSS)(SSSS) S,,, ,,,,"];
const B_FLOOD_A: [&str; 8] = [
    "C.k. S.hg kgk. S.hg", "K.kS .gS. hgk. S.(ss)g", "K.k. S.hg qgkk S.hs", "K.(ss). S.k. S.(kk). S(gg)Sg",
    "K.k. S.hg qSkS .ghg", "", "K.k. S.gg S.k. S.hg", "K.S. .S.S ,,,, (KK)(KK)(SSS)(SSS)",
];
const B_FLOOD_B: [&str; 8] = [
    "K... S... ..K. S...", "", "K... S..g ..K. S..g", "", "K... S... ..K. ....", "K.kg S.kk g.S. kSgR", "K... S... ..K. S...", "",
];
const B_TUNE_A: [&str; 8] = [
    "C.k. S.hg qgk. S.hg", "K.hg S.hg kgk. S.gs", "K.k. S.hg qgkk S.hg", "hgk. S.hg qgC. h.S.",
    "K.kg S.hg qSk. S.hg", "K.h. S.k. S.k. S.(gg)g", "K.k. S.(ggg)g hgkk S.hs", "K.k. S.S. (kk)(gg)S. S,,,",
];
const B_TUNE_B: [&str; 8] = ["K... S... ..K. S...", "", "", "K... S..g ..K. S.R.", "K... S... ..K. S...", "", "K... S... ..K. S..g", ""];
/// Half time: one snare a bar, the ghosts keep the old speed.
const B_SLOW_A: [&str; 8] = [
    "C... ..gg S... ..hg", "K... .k.g S... (gg)g..", "K..k ..gg S... ..hg", "K... ..k. S... (ggg)(ggg)(gggg)(gggg)",
    "K.k. S.hg qgk. S.hg", "K.k. S.hg qgkk S.gs", "K.S. k.S. K.S. k.Ss", "KKSS KKSS (KS)(KS)(SS)(SS) (SSS)(SSSS),,",
];
const B_SLOW_B: [&str; 8] = [
    "K... .... S... ....", "K... .... S..g ....", "K... .... S... ....", "K... .... S... ....", "K... S... ..K. S...", "", "", "",
];
const B_HIGH_A: [&str; 8] = [
    "C.k. S.hg kgk. S.hg", "K.kS .ghS .gk. S.hs", "K.k. S.(gg)g qgkk S.hg", "hgk. S.hg S.C. h.S(ss)",
    "K.kg S.hS .gkk S.hg", "K.k. S.k. .S.k (ss)S.g", "K.k. SgSg kgS. kkS.", "K.kS .kS. (kk)S(kk)S (SSS)(SS)S,",
];
const B_HIGH_B: [&str; 8] = [
    "K.k. S..g ..K. S...", "K... S... ..K. S..g", "K... S.gs ..K. S...", "K... S... ..K. S.R.",
    "K.k. S..g ..K. S...", "K... S... ..K. ....", "K... S... ..K. S.R.", "K... ..S. ..K. ....",
];
const B_LAST: [&str; 12] = [
    "C.k. S.hg qgk. S.hg", "K.h. S.hg qgk. S.hs", "K.k. S.hg qgkk S.hg", "hgk. S.hg qgC. h.S.",
    "K.k. S.hg qgk. S.hg", "K.h. S.gg hgk. S.(gg)g", "K.k. S.hg qgk. S.hg", "K.h. S.k. h.S. k.Ss",
    "K.k. S.hg qgkk S.hg", "qgk. S.hg qgC. h.S.", "K.k. S.hg qgk. S.hg", "hgk. S.gg k.S. ,,,,",
];

// ---- small tools -------------------------------------------------------------------------------

fn custom(c: &mut Composer, name: &str, patch: &Arc<Patch>, hue: f32) -> u64 {
    let t = c.p.add_track(name, TrackKind::Instrument, hue);
    c.p.set_instrument(t, patch);
    t
}

/// Automation that jumps: (bar, value).
fn jumps(c: &mut Composer, track: u64, device: u64, knob: &str, points: &[(f64, f32)]) {
    let bar = c.bar_beats();
    let lane = c.track(track).lane_mut(Target::Param { device, name: knob.into() });
    for (at, v) in points {
        lane.insert(Point { hold: true, ..Point::new(at * bar, *v) });
    }
}

/// Lay a sample so that it ends at `bar`.
fn into(c: &mut Composer, track: u64, bar: f64, seconds: f64, sample: &str, gain_db: f32) {
    let bars = seconds / BAR;
    c.sample(track, bar - bars, bars, sample, gain_db);
}

/// Chords of different lengths, voice-led.
fn chords(list: &[(&str, f64)], center: u8, vel: f32) -> Notes {
    let names: Vec<&str> = list.iter().map(|c| c.0).collect();
    let mut at = 0.0;
    let mut out = Vec::new();
    for (keys, (_, len)) in voice_lead(&names, center).iter().zip(list) {
        out.extend(keys.iter().map(|k| Note::new(at, *len, *k, vel)));
        at += len;
    }
    out
}

fn even<'a>(names: &[&'a str], len: f64) -> Vec<(&'a str, f64)> {
    names.iter().map(|n| (*n, len)).collect()
}

/// Every eighth or sixteenth of a pattern, in the swing of the breaks.
fn metal(pattern: &str, key: u8) -> Notes {
    grid(pattern, key, 0.25).swing(0.25, SWING).human(0.004, 0.12, key as u64)
}

/// Pieces of the breaks the slicer can't play: backwards, and tuned.
fn mirror() -> Arc<Patch> {
    // From the speed of the recording to ours.
    let speed = 12.0 * (BPM as f32 / 160.0).log2();
    let heavy = 12.0 * (BPM as f32 / 96.0).log2();
    let backwards = |key: u8, l: &breaks::Loop, from: usize, to: usize, tune: f32| {
        let (start, end) = l.stretch(from, to);
        Zone { sample: l.sample.into(), lo: key, hi: key, root: key as f32, tune, start, end, reverse: true, ..Default::default() }
    };
    let tuned = |lo: u8, hi: u8, l: &breaks::Loop, from: usize, to: usize| {
        let (start, end) = l.stretch(from, to);
        Zone { sample: l.sample.into(), lo, hi, root: (lo + 12) as f32, start, end, ..Default::default() }
    };
    let zones = vec![
        backwards(36, &RUNAWAY, 4, 8, speed),
        backwards(37, &RUNAWAY, 0, 4, speed),
        backwards(38, &RUNAWAY, 0, 16, speed),
        backwards(40, &BRICKWORK, 4, 8, heavy),
        // Two octaves of snare, natural on 60; two of kick, natural on 84.
        tuned(48, 71, &RUNAWAY, 4, 6),
        tuned(72, 96, &BRICKWORK, 0, 2),
    ];
    let c = Character { blurb: "Breaks backwards on 36 to 40, a snare to play tunes on from 48, a kick from 72.", hue: 0.08, release: 0.02, hall: 0.04, ..PLAIN };
    with_character("mirror", zones, &c)
}

/// Rain and night air that never end.
fn weather() -> Arc<Patch> {
    let zone = |key: u8, name: &str| Zone { sample: format!("factory/fx/{name}"), lo: key, hi: key, root: key as f32, looped: true, ..Default::default() };
    let c = Character { blurb: "Rain on 60, night air on 62, a tape running on 64.", hue: 0.5, attack: 2.0, release: 3.0, hall: 0.0, ..PLAIN };
    with_character("weather", vec![zone(60, "rain"), zone(62, "night air"), zone(64, "tape hiss")], &c)
}

/// Two sung chords. Keys are the root that sounds: major sevenths up to 59,
/// minor sevenths two octaves up from there.
fn voices() -> Arc<Patch> {
    let zone = |lo: u8, hi: u8, root: f32, name: &str| Zone { sample: format!("factory/chops/{name}"), lo, hi, root, ..Default::default() };
    let c = Character { blurb: "Sung chords on single keys: major sevenths below 60, minor sevenths above (their root sounds two octaves lower).", hue: 0.7, release: 0.35, hall: 0.3, cutoff: 5000.0, ..PLAIN };
    with_character("voices", vec![zone(40, 59, 56.0, "ooh together"), zone(60, 88, 77.0, "ah together")], &c)
}

/// A snare rolling up or down a scale of semitones, `n` hits from `beat`.
fn roll(beat: f64, step: f64, n: usize, from: i32, to: i32) -> Notes {
    (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1).max(1) as f32;
            Note::new(beat + i as f64 * step, step, (from as f32 + (to - from) as f32 * t).round() as u8, 0.55 + 0.35 * t)
        })
        .collect()
}

// ---- the song ----------------------------------------------------------------------------------

struct Buses {
    drums: u64,
    bass: u64,
    music: u64,
    dub: u64,
    hall: u64,
    plate: u64,
}

pub fn build() -> Project {
    let mut c = Composer::new("Understorey", BPM, "F#", "minor");
    c.p.notes = "The whole song grows from one rhythm: 3 + 3 + 6. The Rhodes has it first; in the second drop the bass takes it.\n\
        Open Undertow and go into “current”: a slow wave drags a fast one about, and the bass pushes back at both.\n\
        The break clips are real slices of two loops. Move a note one key and you have another beat."
        .into();
    for (bar, name) in [
        (MIST, "Mist"), (DROPS, "First drops"), (CANOPY, "Canopy"), (UNDERTOW, "Undertow"), (CLEARING, "Clearing"), (PEDAL, "Holding breath"),
        (FLOOD, "Flood"), (TUNE, "Flood, singing"), (SLOW, "Slow water"), (HIGH, "High water"), (LAST, "Last leaves"), (STILL, "Still"),
    ] {
        c.marker(bar, name);
    }
    let bus = buses(&mut c);
    let (kick, snare) = drums(&mut c, &bus);
    bass(&mut c, &bus, kick, snare);
    harmony(&mut c, &bus, snare);
    melody(&mut c, &bus);
    air(&mut c, &bus);
    let m = c.fx(MASTER, "master", "");
    c.set(m, &[("glue", 0.25), ("density", 0.05), ("mono below", 110.0), ("width", 1.05), ("weight", -1.0), ("loudness", 8.0), ("shave", 1.0), ("ceiling", -1.2)]);
    // Rain and rooms are close by; where the drums come in, they get the space.
    c.automate(MASTER, m, "loudness", &[
        (MIST, 10.0), (DROPS, 9.0), (CANOPY - 0.05, 9.0), (CANOPY, 7.2), (UNDERTOW, 6.5), (CLEARING - 0.05, 6.5), (CLEARING, 10.0), (PEDAL, 9.0),
        (FLOOD - 0.05, 9.0), (FLOOD, 6.3), (LAST, 7.2), (STILL, 10.0),
    ]);
    c.finish()
}

fn buses(c: &mut Composer) -> Buses {
    let b = Buses {
        drums: c.bus("Drums", 0.06),
        bass: c.bus("Bass", 0.98),
        music: c.bus("Music", 0.55),
        dub: c.bus("Dub echo", 0.46),
        hall: c.bus("Hall", 0.5),
        plate: c.bus("Plate", 0.12),
    };
    // Crisp means loud and then gone. The compressor runs beside the drums, not
    // in their way, and the blade only takes the very tips.
    let shine = c.fx(b.drums, "eq", "");
    c.set(shine, &[("freq 1", 320.0), ("gain 1", -2.5), ("q 1", 0.9)]);
    let glue = c.fx(b.drums, "glue", "Drum room");
    c.set(glue, &[("mix", 0.3), ("attack", 0.03)]);
    let clip = c.fx(b.drums, "clip", "Drum shaver");
    c.set(clip, &[("drive", 3.0), ("softness", 0.15)]);
    let dub = c.fx(b.dub, "dub", "Return track");
    c.set(dub, &[("note", 4.0), ("feedback", 0.52)]);
    let hall = c.fx(b.hall, "hall", "Pad halo");
    c.set(hall, &[("mix", 1.0), ("decay", 4.5), ("low cut", 220.0)]);
    let plate = c.fx(b.plate, "plate", "Snare plate");
    c.set(plate, &[("mix", 1.0), ("low cut", 280.0)]);
    c.send(b.dub, b.hall, -14.0);
    b
}

/// Returns the kick and the snare, for side chains.
fn drums(c: &mut Composer, bus: &Buses) -> (u64, u64) {
    // Runaway and Brickwork, cut on the slicer.
    let a = custom(c, "Runaway cuts", &innards_devices::samplers::slices("runaway cuts", RUNAWAY.sample), 0.05);
    let natural = 12.0 * (BPM as f32 / 160.0).log2();
    c.tweak(a, &[("hold", 1.0), ("tune", natural), ("press", 0.08), ("drive", 0.08), ("touch", 0.25)]);
    let b = custom(c, "Brickwork cuts", &innards_devices::samplers::slices("brickwork cuts", BRICKWORK.sample), 0.09);
    c.tweak(b, &[("hold", 1.0), ("tune", 4.0), ("press", 0.12), ("drive", 0.15), ("touch", 0.25)]);
    let edits = custom(c, "Mirror edits", &mirror(), 0.12);
    c.tweak(edits, &[("key follow", 0.0), ("cutoff", 15_000.0)]);
    for t in [a, b, edits] {
        let eq = c.fx(t, "eq", "");
        c.set(eq, &[("low cut", 160.0), ("freq 1", 260.0), ("gain 1", -5.0), ("q 1", 1.0), ("freq 3", 2484.0), ("gain 3", -7.0), ("q 3", 6.0), ("high freq", 7000.0), ("high gain", -0.5)]);
        // The one-shots bring the weight; the breaks are sticks and air.
        let snap = c.fx(t, "transient", "");
        c.set(snap, &[("attack", 0.45), ("sustain", -0.55), ("length", 0.012)]);
        c.route(t, bus.drums);
        c.send(t, bus.plate, -22.0);
        c.send(t, bus.dub, -60.0);
    }

    let parts: [(f64, &str, &[&str], &[&str]); 9] = [
        (MIST + 4.0, "Mist, behind a door", &B_MIST, &[]),
        (DROPS, "First drops", &B_DROPS, &[]),
        (CANOPY, "Canopy", &B_CANOPY, &[]),
        (UNDERTOW, "Undertow", &B_UNDER_A, &B_UNDER_B),
        (PEDAL, "Holding breath", &B_PEDAL, &[]),
        (FLOOD, "Flood", &B_FLOOD_A, &B_FLOOD_B),
        (TUNE, "Flood, singing", &B_TUNE_A, &B_TUNE_B),
        (SLOW, "Half the speed, and back", &B_SLOW_A, &B_SLOW_B),
        (HIGH, "High water", &B_HIGH_A, &B_HIGH_B),
    ];
    let kick = c.synth("Kick", "kit.tight", "", 0.02);
    let snare = c.synth("Snare", "kit.break", "", 0.03);
    let top = c.synth("Snare top", "kit.tight", "", 0.04);
    for (bar, name, one, two) in parts {
        // Clips of eight bars are easier to read and to move about.
        for (i, part) in one.chunks(8).enumerate() {
            let at = bar + 8.0 * i as f64;
            let (n, len) = (part.len() as f64, part.len() as f64);
            c.clip(a, at, len, name, n, RUNAWAY.cut(part));
            let other = two.chunks(8).nth(i).unwrap_or(&[]);
            if other.iter().any(|b| !b.is_empty()) {
                c.clip(b, at, len, name, n, BRICKWORK.cut(other));
            }
            if bar < CANOPY {
                continue;
            }
            // The one-shots follow whichever break has the bar.
            let both: Vec<&str> = part.iter().enumerate().map(|(k, x)| if x.is_empty() { other.get(k).copied().unwrap_or("") } else { x }).collect();
            c.clip(kick, at, len, name, n, under(&both, "KkC", 36));
            let hits = under(&both, "S", 38).with(under(&both, "s", 38).vel(0.6));
            c.clip(snare, at, len, name, n, hits.clone());
            c.clip(top, at, len, name, n, hits);
        }
    }
    let last: Vec<&str> = B_LAST.to_vec();
    c.clip(a, LAST, 12.0, "Last leaves", 12.0, RUNAWAY.cut(&last));
    c.clip(kick, LAST, 8.0, "Last leaves", 8.0, under(&last[..8], "KkC", 36));
    for t in [snare, top] {
        c.clip(t, LAST, 8.0, "Last leaves", 8.0, under(&last[..8], "S", 38));
    }

    c.tweak(kick, &[("kick decay", 0.62), ("punch", 0.3), ("room", 0.0), ("glue", 0.1), ("drive", 0.2)]);
    let eq = c.fx(kick, "eq", "");
    c.set(eq, &[("low cut", 38.0), ("freq 1", 280.0), ("gain 1", -4.0), ("freq 3", 4200.0), ("gain 3", 5.0)]);
    c.tweak(snare, &[("snare tune", 1.0), ("snare decay", 0.45), ("punch", 0.4), ("room", 0.03), ("drive", 0.12), ("glue", 0.0)]);
    let eq = c.fx(snare, "eq", "Snare crack");
    c.set(eq, &[("low cut", 150.0), ("freq 2", 420.0), ("gain 2", -3.0), ("q 2", 1.2), ("gain 4", 5.0)]);
    // Wires and stick only, short: the crack in front of the body.
    c.tweak(top, &[("snare tune", 2.0), ("snare decay", 0.32), ("punch", 0.5), ("room", 0.0), ("glue", 0.0), ("touch", 0.2)]);
    let eq = c.fx(top, "eq", "");
    c.set(eq, &[("low cut", 1100.0), ("freq 4", 4200.0), ("gain 4", 1.5), ("high freq", 9000.0), ("high gain", 3.0)]);
    c.route(top, bus.drums);
    c.route(kick, bus.drums);
    c.route(snare, bus.drums);
    c.send(snare, bus.plate, -15.0);
    c.send(snare, bus.dub, -60.0);

    // Doors opening and closing in front of the break.
    let cutter = c.instrument(a);
    c.automate(a, cutter, "cutoff", &[
        (0.0, 260.0), (6.0, 420.0), (DROPS, 900.0), (DROPS + 6.0, 7000.0), (CANOPY - 1.0, 18_000.0),
        (PEDAL - 0.01, 18_000.0), (PEDAL, 500.0), (PEDAL + 3.0, 9000.0), (FLOOD - 0.02, 18_000.0),
        (LAST + 8.0, 18_000.0), (STILL, 300.0),
    ]);
    // Pitched edits: the turntable slips for a beat or two.
    let slip = |bars: &[(f64, f32)]| bars.iter().map(|(b, s)| (*b, natural + s)).collect::<Vec<_>>();
    let u = UNDERTOW;
    jumps(c, a, cutter, "tune", &slip(&[
        (0.0, 0.0),
        (CANOPY + 7.75, 2.0), (CANOPY + 7.875, 4.0), (CANOPY + 8.0, 0.0),
        (u + 7.5, 2.0), (u + 7.5625, 0.0), (u + 7.625, -2.0), (u + 7.6875, -4.0), (u + 7.75, 0.0), (u + 7.875, 3.0), (u + 7.9375, 5.0), (u + 8.0, 0.0),
        (u + 15.5, -3.0), (u + 15.75, 0.0), (u + 15.8125, 4.0), (u + 16.0, 0.0),
        (u + 23.5, -2.0), (u + 23.625, -5.0), (CLEARING, 0.0),
        (PEDAL + 3.0, 0.0), (PEDAL + 3.125, 2.0), (PEDAL + 3.25, 4.0), (PEDAL + 3.375, 7.0), (PEDAL + 3.5, -7.0), (FLOOD, 0.0),
        (FLOOD + 3.5, 3.0), (FLOOD + 3.75, 0.0), (FLOOD + 7.75, -4.0), (FLOOD + 7.8125, -2.0), (FLOOD + 7.875, 1.0), (FLOOD + 7.9375, 4.0), (TUNE, 0.0),
        (SLOW, -3.0), (SLOW + 4.0, 0.0), (SLOW + 7.5, 1.0), (SLOW + 7.625, 3.0), (SLOW + 7.75, 6.0), (HIGH, 0.0),
        (HIGH + 5.5, 3.0), (HIGH + 6.0, 0.0), (HIGH + 7.5, -3.0), (HIGH + 7.75, 2.0), (LAST, 0.0),
    ]));

    // Backwards hits into gaps and downbeats; a tuned snare for the rolls.
    let back = |beat: f64, key: u8| vec![Note::new(beat, 1.0, key, 0.85)];
    c.clip(edits, DROPS + 7.0, 1.0, "Pulled back", 1.0, vec![Note::new(2.0, 1.0, 40, 0.8), Note::new(3.0, 1.0, 36, 0.95)]);
    c.clip(edits, CANOPY + 4.0, 4.0, "Mirror", 4.0, back(15.0, 37).with(back(7.0, 36).vel(0.7)));
    c.clip(edits, CANOPY + 12.0, 4.0, "Stop, roll", 4.0, back(7.0, 37).with(back(13.0, 40)).with(roll(14.0, 0.125, 16, 53, 65)));
    c.clip(edits, u + 4.0, 4.0, "Mirror", 4.0, back(7.0, 36).with(back(12.5, 40)));
    c.clip(edits, u + 12.0, 4.0, "Falling snares", 4.0, back(3.0, 37).with(roll(13.0, 1.0 / 6.0, 6, 66, 56)).with(back(15.5, 36)));
    c.clip(edits, u + 20.0, 4.0, "Back into the light", 4.0, back(7.0, 36).with(vec![Note::new(15.0, 1.0, 40, 1.0)]));
    c.clip(edits, PEDAL + 2.0, 2.0, "Held breath", 2.0, roll(0.0, 0.25, 16, 48, 60).vel(0.7).with(vec![Note::new(6.5, 1.5, 40, 1.0)]));
    c.clip(edits, FLOOD + 4.0, 4.0, "Answer from below", 4.0, back(3.0, 37).with(roll(14.0, 0.25, 4, 78, 90)).with(back(11.0, 36)));
    c.clip(edits, TUNE + 4.0, 4.0, "Mirror", 4.0, back(7.0, 40).with(back(15.0, 36)).with(roll(13.5, 0.125, 8, 64, 54)));
    c.clip(edits, SLOW, 4.0, "A bar backwards", 4.0, vec![Note::new(12.0, 4.0, 38, 0.9), Note::new(7.0, 1.0, 40, 0.8)]);
    c.clip(edits, SLOW + 6.0, 2.0, "Climb", 2.0, roll(4.0, 0.125, 24, 50, 66));
    c.clip(edits, HIGH + 4.0, 4.0, "Mirror", 4.0, back(3.0, 36).with(back(11.0, 40)).with(roll(14.0, 1.0 / 6.0, 9, 55, 67)));
    c.clip(edits, LAST + 7.0, 1.0, "Goodbye", 1.0, back(3.0, 37));
    c.clip(edits, LAST + 11.0, 1.0, "Goodbye", 1.0, vec![Note::new(3.0, 1.0, 40, 0.9)]);

    let hats = c.synth("Hats", "kit.tight", "", 0.14);
    c.tweak(hats, &[("hats decay", 0.5), ("hats tune", 1.0), ("punch", 0.4), ("touch", 0.3), ("room", 0.02), ("cymbals", -7.0), ("glue", 0.0)]);
    c.mix(hats, -10.0, 0.0);
    let soft = metal("x.X-x.X-x.X-x.Xo", 42);
    let busy = metal("oxX-oxX-oxX-oxXx", 42);
    let ride = metal("x.o.X.o.x.o.X.oo", 51);
    let open = metal("..x...x...x...x.", 46);
    c.clip(hats, DROPS + 4.0, 3.0, "Drip", 1.0, soft.clone().vel(0.7));
    c.clip(hats, CANOPY, 15.0, "Leaves", 1.0, soft.clone());
    c.clip(hats, UNDERTOW, 8.0, "Leaves, busy", 1.0, busy.clone());
    c.clip(hats, UNDERTOW + 8.0, 7.0, "Ride", 1.0, soft.clone().with(ride.clone()));
    c.clip(hats, UNDERTOW + 16.0, 7.0, "Off the beat", 1.0, busy.clone().with(open.clone().vel(0.7)));
    c.clip(hats, PEDAL + 1.0, 2.0, "Tense", 1.0, metal("oooooooooooooooo", 42).swell(0.5, 1.0));
    c.clip(hats, FLOOD, 7.0, "Off the beat", 1.0, busy.clone().with(open.clone()));
    c.clip(hats, TUNE, 7.0, "Ride", 1.0, busy.clone().with(ride.clone()));
    c.clip(hats, SLOW, 4.0, "Half the speed", 1.0, metal("o...x...o...x.o.", 51));
    c.clip(hats, SLOW + 4.0, 3.0, "Leaves", 1.0, busy.clone());
    c.clip(hats, HIGH, 8.0, "Everything", 1.0, busy.with(ride).with(open));
    c.clip(hats, LAST, 11.0, "Leaves", 1.0, soft);

    let hands = c.synth("Hand drums", "kit.perc", "", 0.1);
    c.tweak(hands, &[("room", 0.3), ("room size", 0.6)]);
    c.mix(hands, -5.5, 0.0);
    let congas = grid("..o...x..o.o..x.|....o.x...oo..x-", 63, 0.25).with(grid("......-..x......|..x......x......", 64, 0.25)).with(grid("....-.......-...", 60, 0.25));
    let congas = congas.swing(0.25, SWING).human(0.008, 0.2, 5);
    c.clip(hands, CANOPY + 8.0, 7.0, "Far hands", 2.0, congas.clone());
    c.clip(hands, UNDERTOW + 16.0, 7.0, "Far hands", 2.0, congas.clone());
    c.clip(hands, TUNE, 8.0, "Near hands", 2.0, congas.clone().vel(1.15));
    c.clip(hands, HIGH, 8.0, "Near hands", 2.0, congas.clone().vel(1.15));
    c.clip(hands, LAST + 4.0, 8.0, "Hands, leaving", 2.0, congas);
    for t in [hats, hands] {
        let eq = c.fx(t, "eq", "");
        c.set(eq, &[("low cut", 300.0), ("freq 4", 7500.0), ("gain 4", -2.0)]);
        c.route(t, bus.drums);
    }
    c.send(hands, bus.hall, -12.0);

    c.mix(a, -7.5, 0.0);
    c.mix(b, -5.5, 0.0);
    c.mix(top, -6.0, 0.0);
    c.mix(edits, -4.0, 0.0);
    c.mix(kick, -3.5, 0.0);
    c.mix(snare, -2.0, 0.0);
    c.lane(a, Target::Gain, &[(0.0, -17.5), (DROPS, -13.5), (CANOPY - 1.0, -8.0), (CANOPY, -7.5), (LAST + 8.0, -7.5), (STILL, -14.0)]);
    // The first drop has company but not yet its full weight.
    c.lane(bus.drums, Target::Gain, &[(0.0, 0.0), (CANOPY, -2.0), (UNDERTOW - 1.0, -2.5), (UNDERTOW - 0.02, -4.0), (UNDERTOW, 0.0),
        (CLEARING, 0.0), (PEDAL, -2.0), (FLOOD - 0.02, -4.5), (FLOOD, 0.0), (LAST, 0.0), (LAST + 1.0, -1.5)]);
    // Single hits thrown into the echo.
    let throw = |at: &[f64], db: f32| at.iter().flat_map(|b| [(b - 0.01, -60.0), (*b, db), (b + 0.2, db), (b + 0.22, -60.0)]).collect::<Vec<_>>();
    c.lane(snare, Target::Send(1), &throw(&[CANOPY + 7.75, UNDERTOW + 3.75, UNDERTOW + 11.25, CLEARING - 0.625, FLOOD + 7.125, SLOW + 1.5, SLOW + 2.5, HIGH + 5.25, LAST + 7.25], -3.0));
    c.lane(a, Target::Send(1), &throw(&[DROPS + 7.25, LAST + 3.625, LAST + 11.5], -8.0));
    (kick, snare)
}

/// A sub belongs below 62 Hz, where one feels it: whatever lies higher goes an octave down.
fn deep(mut line: Notes) -> Notes {
    line.iter_mut().filter(|n| n.key >= 36).for_each(|n| n.key -= 12);
    line
}

fn bass(c: &mut Composer, bus: &Buses, kick: u64, snare: u64) {
    let sub = c.synth("Sub", "subline", "deep end", 0.96);
    c.tweak(sub, &[("wave", 0.6), ("cutoff", 240.0), ("release", 0.09)]);
    c.track(sub).strip.width = 0.0;
    let reese = custom(c, "Undertow", &undertow::undertow(), 0.0);
    for t in [sub, reese] {
        let d = c.fx(t, "duck", "Follow the kick track");
        c.set(d, &[("depth", if t == sub { 0.45 } else { 0.6 }), ("release", if t == sub { 0.07 } else { 0.13 })]);
        c.sidechain(d, kick);
        c.route(t, bus.bass);
    }
    c.lane(bus.bass, Target::Gain, &[(DROPS, -5.0), (CANOPY - 0.05, -5.0), (CANOPY, -2.5), (UNDERTOW - 0.05, -2.5), (UNDERTOW, 0.0),
        (CLEARING, 0.0), (CLEARING + 4.0, -7.0), (PEDAL, -7.0), (FLOOD - 0.05, -7.0), (FLOOD, 0.0), (LAST, 0.0), (LAST + 1.0, -1.5)]);
    let hole = c.fx(reese, "duck", "Follow the kick track");
    c.set(hole, &[("depth", 0.4), ("release", 0.1)]);
    c.sidechain(hole, snare);
    let body = c.fx(reese, "eq", "");
    c.set(body, &[("freq 1", 140.0), ("gain 1", 4.0), ("q 1", 0.8), ("freq 4", 2400.0), ("gain 4", 2.0)]);
    c.mix(sub, -2.5, 0.0);
    // Harmonics, so that the line survives on small speakers.
    let warm = c.fx(sub, "sat", "Bass you hear on a phone");
    c.set(warm, &[("drive", 14.0), ("mix", 0.7)]);
    c.track(sub).inserts.rotate_right(1);
    c.mix(reese, -3.5, 0.0);

    let home = deep(mel(SUB_HOME)).gate(0.96);
    c.clip(sub, DROPS + 4.0, 3.5, "One long root", 3.5, mel("b1:8 e1:6").vel(0.8));
    c.clip(sub, CANOPY, 16.0, "Roots", 8.0, home.clone());
    let floor = |line: &str| deep(mel(line)).gate(0.97);
    c.clip(sub, UNDERTOW, 8.0, "Under the reese", 8.0, floor(REESE_ONE));
    c.clip(sub, UNDERTOW + 8.0, 8.0, "Under the reese", 8.0, floor(REESE_TWO));
    c.clip(sub, UNDERTOW + 16.0, 7.0, "Under the reese", 7.0, floor(REESE_ONE).cut(0.0, 28.0));
    c.clip(sub, CLEARING + 8.0, 8.0, "Walking down", 8.0, mel("g1:7.5 .:.5 f#1:7.5 .:.5 f1:7.5 .:.5 e1:7.5").vel(0.5));
    c.clip(sub, FLOOD, 8.0, "Under the reese", 8.0, floor(REESE_FLOOD));
    c.clip(sub, TUNE, 8.0, "The rhythm of the tune", 8.0, floor(REESE_TUNE));
    c.clip(sub, SLOW, 4.0, "Slow water", 4.0, floor(REESE_SLOW));
    c.clip(sub, SLOW + 4.0, 4.0, "Climb", 4.0, floor(REESE_CLIMB));
    c.clip(sub, HIGH, 8.0, "The rhythm of the tune", 8.0, floor(REESE_TUNE));
    c.clip(sub, LAST, 10.0, "Home by the back door", 4.0, mel("a1:3 .:.5 g1 a1:2.5 e1:1.5 | f#1:3 .:.5 e1 f#1:2.5 a1:1.5").gate(0.96));

    c.clip(reese, UNDERTOW, 8.0, "Six ask, two answer", 8.0, mel(REESE_ONE));
    c.clip(reese, UNDERTOW + 8.0, 8.0, "Leaning on the flat second", 8.0, mel(REESE_TWO));
    c.clip(reese, UNDERTOW + 16.0, 7.0, "Six ask", 7.0, mel(REESE_ONE).cut(0.0, 28.0));
    c.clip(reese, FLOOD, 8.0, "Diving", 8.0, mel(REESE_FLOOD));
    c.clip(reese, TUNE, 8.0, "The rhythm of the tune", 8.0, mel(REESE_TUNE));
    c.clip(reese, SLOW, 4.0, "Slow water", 4.0, mel(REESE_SLOW));
    c.clip(reese, SLOW + 4.0, 4.0, "Climb", 4.0, mel(REESE_CLIMB));
    c.clip(reese, HIGH, 8.0, "The rhythm of the tune", 8.0, mel(REESE_TUNE));

    let d = c.instrument(reese);
    let u = UNDERTOW;
    c.automate(reese, d, "talk", &[
        (u, 0.18), (u + 2.0, 0.3), (u + 3.0, 0.62), (u + 3.9, 0.35), (u + 4.0, 0.2), (u + 5.5, 0.45), (u + 6.0, 0.25), (u + 7.0, 0.75), (u + 7.9, 0.2),
        (u + 8.0, 0.4), (u + 9.0, 0.25), (u + 10.5, 0.6), (u + 11.5, 0.3), (u + 13.0, 0.7), (u + 14.0, 0.3), (u + 15.5, 0.85),
        (u + 16.0, 0.35), (u + 19.0, 0.6), (u + 20.0, 0.4), (u + 23.0, 0.95),
        (FLOOD, 0.5), (FLOOD + 1.5, 0.3), (FLOOD + 3.0, 0.8), (FLOOD + 3.9, 0.3), (FLOOD + 5.0, 0.6), (FLOOD + 6.0, 0.35), (FLOOD + 7.4, 0.95),
        (TUNE, 0.2), (TUNE + 1.0, 0.55), (TUNE + 2.0, 0.25), (TUNE + 3.0, 0.7), (TUNE + 4.0, 0.3), (TUNE + 5.5, 0.6), (TUNE + 6.0, 0.3), (TUNE + 7.75, 0.9),
        (SLOW, 0.2), (SLOW + 1.0, 0.6), (SLOW + 2.0, 0.25), (SLOW + 3.5, 0.8), (SLOW + 4.0, 0.3), (SLOW + 7.4, 1.0),
        (HIGH, 0.4), (HIGH + 3.8, 0.65), (HIGH + 4.0, 0.45), (HIGH + 8.0, 0.8),
    ]);
    jumps(c, reese, d, "flow", &[(0.0, 2.0), (u + 7.0, 4.0), (u + 8.0, 3.0), (u + 15.0, 5.0), (u + 16.0, 2.0), (FLOOD, 3.0), (FLOOD + 3.0, 4.0), (FLOOD + 4.0, 3.0), (TUNE, 2.0), (SLOW, 4.0), (SLOW + 2.0, 5.0), (SLOW + 4.0, 3.0), (HIGH, 3.0)]);
}

fn harmony(c: &mut Composer, bus: &Buses, snare: u64) {
    let pad = c.synth("Haze pad", "haze", "soft horizon", 0.56);
    c.tweak(pad, &[("thin", 190.0), ("release", 1.8), ("space", 0.35)]);
    let d = c.instrument(pad);
    let home = even(&HOME, 8.0);
    let away = even(&AWAY, 8.0);
    let two = [home.clone(), home.clone()].concat();
    c.clip(pad, MIST, 12.0, "Mist", 12.0, chords(&[("F#m9", 16.0), ("Dmaj7#11", 16.0), ("F#m9", 16.0)], 58, 0.6));
    c.clip(pad, DROPS, 8.0, "First drops", 8.0, chords(&home, 58, 0.6));
    c.clip(pad, CANOPY, 16.0, "Canopy", 16.0, chords(&two, 58, 0.65));
    c.clip(pad, UNDERTOW, 16.0, "Dark water", 8.0, chords(&DARK, 57, 0.6));
    c.clip(pad, UNDERTOW + 16.0, 8.0, "The tune comes back", 8.0, chords(&home, 58, 0.65));
    let open = [&even(&OPEN[..7], 8.0)[..], &[("E7sus4", 3.0), ("E7", 5.0), ("E7sus4", 8.0), ("Fmaj7/E", 4.0), ("E7b9", 3.0)]].concat();
    c.clip(pad, CLEARING, 20.0, "Walking down", 20.0, chords(&open, 60, 0.75));
    c.clip(pad, FLOOD, 8.0, "Flood", 8.0, chords(&FLOODED, 58, 0.6));
    c.clip(pad, TUNE, 8.0, "Flood, singing", 8.0, chords(&away, 60, 0.7));
    c.clip(pad, SLOW, 8.0, "Slow water", 8.0, chords(&[("Am9", 8.0), ("Fmaj9", 8.0), ("Am9", 4.0), ("Dm9", 4.0), ("Fmaj9", 4.0), ("E7#9", 3.0)], 60, 0.65));
    // The flute answers the Rhodes one bar into High water.
    c.lane(pad, Target::Gain, &[(HIGH + 0.75, -7.0), (HIGH + 1.0, -9.0), (HIGH + 4.0, -9.0), (HIGH + 4.5, -7.0)]);
    c.clip(pad, HIGH, 8.0, "High water", 8.0, chords(&away, 60, 0.75));
    c.clip(pad, LAST, 16.0, "Last leaves", 16.0, chords(&[("Am9", 8.0), ("D/F#", 8.0), ("Am9", 8.0), ("D/F#", 8.0), ("Am9", 16.0), ("Dmaj7#11", 14.0)], 58, 0.65));
    c.automate(pad, d, "cutoff", &[
        (0.0, 500.0), (DROPS, 1100.0), (CANOPY, 1500.0), (UNDERTOW - 0.1, 2200.0), (UNDERTOW, 700.0), (UNDERTOW + 16.0, 1200.0), (CLEARING, 1300.0),
        (CLEARING + 12.0, 4200.0), (PEDAL, 2600.0), (FLOOD - 0.3, 6000.0), (FLOOD, 800.0), (TUNE, 1600.0), (SLOW, 900.0), (HIGH - 0.1, 3500.0), (HIGH, 2400.0), (LAST, 1600.0), (END, 500.0),
    ]);

    let mist = custom(c, "Glass mist", &innards_devices::samplers::grains("glass mist", "factory/textures/glass garden"), 0.52);
    c.tweak(mist, &[("travel", 0.12), ("drift", 0.2), ("size", 0.24), ("density", 16.0), ("octaves", 0.25), ("attack", 1.4), ("release", 2.6), ("hall", 0.5), ("cutoff", 6500.0)]);
    c.clip(mist, MIST, 12.0, "Glints", 12.0, mel("(f#4 c#5):16 (a4 e5) (f#4 c#5)").vel(0.8));
    c.clip(mist, CLEARING, 16.0, "Glints", 16.0, mel("(a4 e5):16 (f#4 c#5) (d5 a5) (c5 e5):8 (b4 e5)").vel(0.8));
    c.clip(mist, SLOW, 4.0, "Glints", 4.0, mel("(a4 e5):8 (c5 g5)").vel(0.8));
    c.clip(mist, LAST + 8.0, 8.0, "Glints", 8.0, mel("(a4 e5):16 (f#4 c#5):15").vel(0.8));

    let choir = c.synth("Choir", "sampler.choir", "cathedral", 0.62);
    c.tweak(choir, &[("hall", 0.45), ("cutoff", 6000.0)]);
    c.clip(choir, UNDERTOW + 16.0, 8.0, "Oo", 8.0, mel("c#4:8 a3 b3:6 a3:2 b3:7").vel(0.7));
    c.clip(choir, CLEARING + 8.0, 12.0, "Opening", 12.0, mel("(b3 f#4):8 (a3 f#4) (c4 e4) (b3 e4) (b3 d4) (c4 e4):4 (b3 f4):3").vel(0.85).swell(0.7, 1.15));
    c.clip(choir, HIGH, 8.0, "Ah", 8.0, mel("(c4 e4 g4):8 (c4 e4 a4) (a3 f4 a4) (c4 d4 g4):7.5").vel(0.75));
    c.clip(choir, STILL, 3.0, "Oo", 3.0, mel("(a3 c#4 f#4):11").vel(0.7));

    let sung = custom(c, "Sung chords", &voices(), 0.68);
    c.clip(sung, CANOPY, 16.0, "Far away", 16.0, mel(".:4 .:2.5 f#5:.75 .:.75 | .:4 .:2.5 d3:.75 .:.75 | .:4 .:2.5 b4:.75 .:.75 | .:8 | .:4 .:2.5 f#5:.75 .:.75 | .:4 .:2.5 d3:.75 .:.75 | .:4 .:2.5 b4:.75 .:.75 | .:8"));
    c.clip(sung, UNDERTOW, 16.0, "Calls", 8.0, mel(".:12 .:3 f#5:.75 .:.25 | .:8 .:3 d3:.75 .:.25"));
    c.clip(sung, FLOOD, 8.0, "Calls", 8.0, mel("a5:.75 .:11.25 .:3 a5:.5 .:.5 | .:1.5 f3:.75 .:9.75"));
    c.clip(sung, HIGH, 8.0, "Calls", 8.0, mel(".:6.5 a5:.75 .:.75 | .:6.5 f3:.75 .:.75 | .:6.5 d5:.75 .:.75"));

    // Every snare opens a small hole in the music and stands in it.
    let bus_duck = c.fx(bus.music, "duck", "Follow the kick track");
    c.set(bus_duck, &[("depth", 0.3), ("release", 0.11)]);
    c.sidechain(bus_duck, snare);
    for (t, db, hall) in [(pad, -7.0, -14.0), (mist, -10.0, -12.0), (choir, -5.0, -12.0), (sung, -2.5, -10.0)] {
        let eq = c.fx(t, "eq", "");
        c.set(eq, &[("low cut", 170.0), ("freq 1", 330.0), ("gain 1", -2.5)]);
        c.route(t, bus.music);
        c.send(t, bus.hall, hall);
        c.mix(t, db, 0.0);
    }
    c.send(sung, bus.dub, -5.0);
    // The music steps back for the drops, and lower still when it is alone.
    c.lane(bus.music, Target::Gain, &[
        (0.0, -8.0), (DROPS, -7.0), (CANOPY, -4.0), (UNDERTOW, -1.5), (CLEARING - 0.1, -1.5), (CLEARING, -8.5), (CLEARING + 8.0, -9.5), (PEDAL - 1.0, -7.0), (PEDAL, -9.0),
        (FLOOD - 0.05, -9.0), (FLOOD, -1.5), (TUNE, -2.0), (LAST, -2.0), (LAST + 2.0, -4.0), (STILL - 0.05, -4.0), (STILL, -10.5),
    ]);
    c.lane(bus.hall, Target::Gain, &[(0.0, -3.0), (CANOPY, -1.0), (UNDERTOW, 0.0), (CLEARING, -2.5), (CLEARING + 8.0, -4.0), (FLOOD - 0.05, -5.0), (FLOOD, 0.0), (STILL, -2.5)]);
    c.lane(bus.dub, Target::Gain, &[(0.0, 0.0), (PEDAL, 0.0), (PEDAL + 1.5, -5.0), (FLOOD - 0.05, -7.0), (FLOOD, 0.0), (STILL, -4.0)]);
}

fn melody(c: &mut Composer, bus: &Buses) {
    let keys = c.synth("Rhodes", "tines", "slow lighthouse", 0.15);
    c.tweak(keys, &[("tremolo", 0.4), ("decay", 9.0), ("release", 0.5), ("bell", 0.55), ("room", 0.2)]);
    let bell = c.synth("Glass bell", "glass", "crystal bell", 0.18);
    let flute = c.synth("Tape flute", "sampler.flute", "choppy tape", 0.4);

    let tune = |rest: &str| mel(&format!("{TUNE_HEAD}{rest}")).human(0.012, 0.08, 3);
    // Left hand: low, soft, off the beat the second time.
    let left = |names: &[&str]| -> Notes {
        voice_lead(names, 55)
            .iter()
            .enumerate()
            .flat_map(|(i, keys)| {
                let at = 8.0 * i as f64;
                keys.iter().take(3).flat_map(move |k| [Note::new(at, 3.0, *k, 0.42), Note::new(at + 5.5, 2.0, *k, 0.32)]).collect::<Vec<_>>()
            })
            .collect::<Notes>()
            .strum(0.03)
    };
    c.clip(keys, MIST, 12.0, "Half remembered", 12.0, mel(".:4 c#5:1.5 e5 g#5:5? .:4 | .:8 c#5:1.5 e5 g#5:2 f#5:3 | d5:1.5? c#5? a4:5?").with(left(&["F#m9"]).at(0.0).vel(0.8)));
    c.clip(keys, DROPS, 8.0, "The tune", 8.0, tune(TUNE_REST).vel(0.9).with(left(&HOME)));
    c.clip(keys, CANOPY, 8.0, "The tune", 8.0, tune(TUNE_LIFT).with(left(&HOME)));
    c.clip(keys, CANOPY + 8.0, 8.0, "The tune", 8.0, tune(TUNE_REST).with(left(&HOME)));
    c.clip(keys, UNDERTOW + 6.0, 2.0, "Two bars of it", 2.0, mel(".:4 b4:1.5 a4 f#4:1").vel(0.85));
    c.clip(keys, UNDERTOW + 16.0, 8.0, "The tune, over dark water", 8.0, tune(TUNE_LIFT));
    c.clip(keys, CLEARING, 16.0, "The long tune", 16.0, mel(LONG_TUNE).human(0.015, 0.08, 4).with(left(&OPEN)));
    c.clip(keys, PEDAL, 4.0, "Asking", 4.0, mel("e5:1.5 b4 d5:5 | c5:1.5 b4 a4:1 g#4:3").vel(0.8));
    c.clip(keys, FLOOD + 6.0, 2.0, "Two bars of it", 2.0, mel(".:4 d5:1.5 b4 g#4:1").vel(0.9));
    c.clip(keys, TUNE, 8.0, "The tune, a third up", 8.0, tune(TUNE_LIFT).up(3).with(left(&AWAY)));
    c.clip(keys, SLOW, 4.0, "Half remembered", 4.0, mel("e5:3 g5 b5:2? | .:2 a5:3 g5:3?").vel(0.85));
    // Thirds and sixths below.
    let under = mel("a4:1.5 c5 e5:3 c5:1 a4 | a4:1.5 c5 e5:2 c5:3 | d5:1.5 c5 a4:3 a4:1 c5 | a4:1.5 c5 d5:3 f5:2").vel(0.75).human(0.012, 0.08, 8);
    c.clip(keys, HIGH, 8.0, "The tune, in two voices", 8.0, tune(TUNE_LIFT).up(3).with(under));
    c.clip(keys, LAST, 12.0, "Falling apart", 12.0, mel("e5:1.5 g5 b5:3 g5:1 e5 | .:8 | .:4 e5:1.5 g5 b5:1 | a5:5? .:3 | f5:1.5 e5 c5:5 | .:8").vel(0.85).with(left(&["Am9", "D/F#", "Am9", "D/F#", "Am9"]).vel(0.9)));
    c.clip(keys, STILL, 4.0, "The last words", 4.0, mel(".:2 c#5:1.5 e5 g#5:2 f#5:7").vel(0.8).with(left(&["Dmaj7#11"]).gate(3.0)));

    c.clip(bell, MIST + 6.0, 6.0, "Drops", 6.0, mel("g#6:1.5? c#6? .:13 | f#6:1.5? e6?").vel(0.9));
    c.clip(bell, DROPS + 6.0, 2.0, "Answer", 2.0, mel(".:5 e6:.5 f#6 a6:2"));
    c.clip(bell, CANOPY + 8.0, 8.0, "Leaves in the light", 8.0, mel(".:3 g#6:3? .:2 | .:3 g#6:2? f#6:1? .:2 | .:3 a5:3? .:2 | .:5 e6:.5 f#6 a6:1 g#6"));
    c.clip(bell, UNDERTOW, 16.0, "Cold drops", 8.0, mel(".:14 g#5:.5 c#6 e6:1? | .:13 b5:.5 f#6 c#6:1? .:1"));
    c.clip(bell, CLEARING + 4.0, 12.0, "Above the tune", 12.0, mel(".:3 f#6:3? .:2 | .:4 g#5:1.5? c#6? e6:1? | .:3 f#6:3? .:2 | a6:3? .:5 | .:3 b6:3? .:2 | .:3 g#6:5?").vel(1.1));
    c.clip(bell, FLOOD, 8.0, "Cold drops", 8.0, mel(".:14 a5:.5 e6 g6:1? | .:13 a5:.5 c6 g#5:1? .:1"));
    c.clip(bell, TUNE + 4.0, 4.0, "Answer", 4.0, mel(".:3 c6:3? .:2 | .:5 g6:.5 a6 c7:2"));
    c.clip(bell, HIGH, 8.0, "Leaves in the light", 8.0, mel("e6:1.5? g6? b6:3? .:2 | e6:1.5? g6? b6:2? a6:3? | f6:1.5? e6? c6:3? .:2 | d6:1.5? e6? g6:3? a6:2?").vel(1.2));
    c.clip(bell, STILL + 2.0, 2.0, "One more drop", 2.0, mel("g#6:1.5? c#7:6?").vel(0.8));

    c.clip(flute, CLEARING + 8.0, 8.0, "Second voice", 8.0, mel("b4:6 a4:2 | a4:4 d5 | c5:5 b4:1 a4:2 | b4:3 d5 b4:2").vel(0.9));
    c.clip(flute, HIGH, 8.0, "Second voice", 8.0, mel(".:4 e4:2 g4 | a4:6 g4:2 | f4:5 a4:3 | d5:3 c5 a4:2").vel(1.0));
    c.clip(flute, LAST + 6.0, 5.0, "Alone", 5.0, mel("a4:3 b4:1 c5:3 b4:1 | a4:5 g4:1 e4:5").vel(0.8));

    for (t, db, pan) in [(keys, -2.5, 0.0), (bell, -11.0, 0.25), (flute, -8.0, -0.25)] {
        let eq = c.fx(t, "eq", "");
        c.set(eq, &[("low cut", 150.0), ("freq 1", 320.0), ("gain 1", -2.0)]);
        c.route(t, bus.music);
        c.send(t, bus.hall, -11.0);
        c.send(t, bus.dub, -16.0);
        c.mix(t, db, pan);
    }
    // The last note of a phrase goes into the echo.
    let out = |bars: &[f64]| bars.iter().flat_map(|b| [(b - 0.3, -16.0), (*b, -5.0), (b + 0.6, -5.0), (b + 0.9, -16.0)]).collect::<Vec<_>>();
    c.lane(keys, Target::Send(1), &out(&[5.0, 9.5, DROPS + 6.8, CANOPY + 14.8, UNDERTOW + 7.6, PEDAL + 2.0, FLOOD + 7.6, LAST + 1.0, LAST + 5.5, STILL + 1.5]));
}

fn air(c: &mut Composer, bus: &Buses) {
    let rain = custom(c, "Rain", &weather(), 0.48);
    c.clip(rain, MIST, 20.0, "Rain", 20.0, mel("c4:80").with(mel("d4:80")));
    c.clip(rain, CLEARING - 1.0, 20.0, "Rain", 20.0, mel("c4:78").with(mel("d4:78")));
    c.clip(rain, LAST + 4.0, 11.0, "Rain", 11.0, mel("c4:42").with(mel("d4:42")));
    c.mix(rain, -12.0, 0.0);
    c.lane(rain, Target::Gain, &[(0.0, -5.0), (DROPS, -7.0), (CANOPY, -14.0), (CLEARING, -7.0), (PEDAL, -9.0), (LAST + 4.0, -9.0), (STILL, -5.0)]);

    let sweeps = c.audio("Sweeps", 0.44);
    into(c, sweeps, CANOPY, 3.2, "factory/fx/reverse crash long", -11.0);
    into(c, sweeps, UNDERTOW, 4.0, "factory/fx/riser air 4s", -15.0);
    into(c, sweeps, UNDERTOW, 1.9, "factory/fx/reverse crash", -11.0);
    into(c, sweeps, UNDERTOW + 16.0, 1.9, "factory/fx/reverse crash", -9.0);
    into(c, sweeps, FLOOD, 8.0, "factory/fx/riser air 8s", -18.0);
    into(c, sweeps, FLOOD, 2.5, "factory/fx/reverse pad", -11.0);
    into(c, sweeps, TUNE, 1.9, "factory/fx/reverse crash", -9.0);
    into(c, sweeps, HIGH, 4.0, "factory/fx/riser tone 4s", -14.0);
    into(c, sweeps, HIGH, 3.2, "factory/fx/reverse crash long", -7.0);
    into(c, sweeps, STILL, 2.5, "factory/fx/reverse pad", -8.0);
    let hits = c.audio("Impacts", 0.94);
    c.sample(hits, CANOPY, 2.0, "factory/fx/impact wide", -12.0);
    c.sample(hits, UNDERTOW, 2.5, "factory/fx/impact deep", -9.0);
    c.sample(hits, CLEARING, 2.5, "factory/fx/impact wide", -11.0);
    c.sample(hits, CLEARING - 0.25, 2.0, "factory/fx/downer air", -14.0);
    c.sample(hits, FLOOD, 2.5, "factory/fx/impact deep", -8.0);
    c.sample(hits, SLOW, 2.0, "factory/fx/impact metal", -13.0);
    c.sample(hits, SLOW, 2.2, "factory/fx/sub drop long", -14.0);
    c.sample(hits, HIGH, 2.0, "factory/fx/impact wide", -10.0);
    c.sample(hits, STILL, 2.0, "factory/fx/impact wide", -17.0);
    for t in [sweeps, hits] {
        c.send(t, bus.hall, -12.0);
    }
    let eq = c.fx(sweeps, "eq", "");
    c.set(eq, &[("low cut", 250.0)]);
}
