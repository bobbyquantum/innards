//! What the Ice Kept: a score without a film.
//!
//! One theme, eight bars long, goes through the whole orchestra. It is heard
//! alone, upside down (the mirror of D minor is D♭ major), in canon at the
//! ninth, in the basses, in F minor in the horns, as a canon again at the
//! summit, and finally with its first leap turned from minor to major.

mod orchestra;
mod score;

use innards_engine::VoiceMode;
use innards_song::tempo::TempoPoint;
use innards_song::{MASTER, Project, Target, beats};

use super::Song;
use crate::compose::*;
use orchestra::{HAND, conducted, kettledrums};
use score::*;

pub const SONG: Song = Song {
    id: "cinema",
    title: "What the Ice Kept",
    style: "Cinematic score",
    blurb: "One felt piano becomes a full orchestra and goes home again. Follow the first five notes: they return upside down, in canon, in the basses and in the horns.",
    hue: 0.56,
    build,
};

/// Where the sections begin, counted from 0 as everywhere in this file (the
/// app counts from 1). The theme always starts with a pickup, a beat
/// before the bar line.
const FELT: f64 = 1.0;
const THAW: f64 = 9.0;
const MIRROR: f64 = 17.0;
const CANON: f64 = 25.0;
const DEEP: f64 = 33.0;
const PEDAL: f64 = 37.0;
const BREATH: f64 = 42.0;
const SUMMIT: f64 = 43.0;
const HIGHER: f64 = 51.0;
const LIGHT: f64 = 59.0;
const AFTER: f64 = 63.0;
const END: f64 = 74.0;
/// The pickup beat, in bars.
const UP: f64 = 0.25;

/// (bar, beats per minute), with straight lines in between.
const TEMPO: &[(f64, f32)] = &[
    (0.0, 63.0),
    (1.0, 63.0),
    (3.5, 68.0),
    (4.75, 62.0),
    (6.5, 71.0),
    (7.5, 69.0),
    (8.75, 57.0),
    (9.0, 69.0),
    (14.5, 74.0),
    (16.75, 62.0),
    (17.0, 76.0),
    (23.0, 78.0),
    (24.9, 70.0),
    (25.0, 84.0),
    (32.0, 87.0),
    (33.0, 86.0),
    (37.0, 92.0),
    (41.9, 116.0),
    (42.0, 72.0),
    (42.9, 62.0),
    (43.0, 86.0),
    (50.0, 88.0),
    (50.9, 82.0),
    (51.0, 92.0),
    (57.0, 94.0),
    (58.9, 68.0),
    (59.0, 78.0),
    (62.0, 74.0),
    (62.9, 56.0),
    (63.0, 62.0),
    (65.5, 69.0),
    (67.75, 52.0),
    (68.0, 62.0),
    (69.75, 49.0),
    (70.0, 57.0),
    (73.0, 52.0),
];

/// The model's tempo jumps; a jump every half beat is a curve to the ear.
fn tempo_map() -> Vec<TempoPoint> {
    let points: Vec<(f64, f32)> = TEMPO.iter().map(|p| (p.0 * 4.0, p.1)).collect();
    let mut out: Vec<TempoPoint> = Vec::new();
    for i in 0..(END * 8.0) as i64 {
        let beat = i as f64 / 2.0;
        let bpm = (curve(&points, beat) as f64 * 4.0).round() / 4.0;
        if out.last().is_none_or(|p| p.bpm != bpm) {
            out.push(TempoPoint::new(beats(beat), bpm));
        }
    }
    out
}

fn build() -> Project {
    let mut s = Composer::new(SONG.title, 60.0, "D", "minor");
    s.p.tempo = tempo_map();
    s.p.notes = "A theme of eight bars: from the same low A it leaps a sixth, a seventh, an octave. \
        Bar 18 turns it upside down, and minor becomes major. Bar 26 is a canon at the ninth. \
        At bar 71 the piano finds the note the theme was looking for.\n\
        Open a string or horn track: the mod wheel inside was rewired to a knob, `conductor`, that the arrangement plays."
        .into();
    for (bar, name) in [
        (0.0, "One lamp"),
        (THAW, "Thaw"),
        (MIRROR, "Mirror"),
        (CANON, "Canon"),
        (DEEP, "Under the ice"),
        (PEDAL, "Pressure"),
        (BREATH, "Held breath"),
        (SUMMIT, "Break-up"),
        (HIGHER, "Higher"),
        (LIGHT, "Daylight"),
        (AFTER, "What it kept"),
    ] {
        s.marker(bar, name);
    }
    let o = seat(&mut s);
    one_lamp(&mut s, &o);
    thaw(&mut s, &o);
    mirrored(&mut s, &o);
    canon(&mut s, &o);
    under_the_ice(&mut s, &o);
    summit(&mut s, &o);
    daylight(&mut s, &o);
    afterwards(&mut s, &o);
    mix(&mut s, &o);
    s.finish()
}

/// Everybody's track.
struct Orchestra {
    piano: u64,
    cello: u64,
    flute: u64,
    clarinet: u64,
    horns: u64,
    trumpets: u64,
    low_brass: u64,
    violins: u64,
    violas: u64,
    cellos: u64,
    basses: u64,
    short: u64,
    tremolo: u64,
    pizz: u64,
    contrabass: u64,
    marimba: u64,
    harp: u64,
    celesta: u64,
    bells: u64,
    choir: u64,
    timpani: u64,
    taiko: u64,
    cymbals: u64,
    pulse: u64,
    sub: u64,
    effects: u64,
    /// Returns.
    stage: u64,
    hall: u64,
}

/// Hire the players and give them chairs.
fn seat(s: &mut Composer) -> Orchestra {
    // Their own rooms stay shut: everybody plays in the same hall.
    let dry = [("room", 0.0)];

    let piano = s.synth("Felt piano", "grand", "felt at midnight", 0.09);
    s.tweak(piano, &[("room", 0.06), ("resonance", 0.5), ("hardness", 0.07), ("knock", 0.55)]);

    let solo = |s: &mut Composer, name: &str, device: &str, preset: &str, hue: f32, reach: f32, knobs: &[(&str, f32)]| {
        let t = s.synth(name, device, preset, hue);
        s.rewire(t, name, |p| conducted(p, reach));
        s.tweak(t, &dry);
        s.tweak(t, knobs);
        t
    };
    let cello = solo(s, "Solo cello", "bowed", "lonely cello", 0.03, 13.0, &[("vibrato", 0.3), ("attack", 0.09), ("unsteady", 0.22)]);
    let flute = solo(s, "Flute", "wind", "silver morning", 0.40, 12.0, &[("air", 0.3), ("scoop", 0.1), ("tongue", 0.25)]);
    let clarinet = solo(s, "Clarinet", "wind", "black clarinet", 0.44, 12.0, &[("scoop", 0.05), ("tongue", 0.2), ("attack", 0.06)]);
    let horns = solo(s, "Horns", "horns", "hunting call", 0.12, 7.0, &[("players", 1.0), ("brass", 0.45), ("attack", 0.06), ("width", 0.8), ("scoop", 0.15), ("level", 0.0)]);
    // The preset is one player with one breath; a section can play chords.
    let d = s.instrument(horns);
    s.p.device_mut(d).expect("just hired").voice = VoiceMode::poly(6);
    let trumpets = solo(s, "Trumpets", "horns", "polished chrome", 0.14, 7.0, &[("scoop", 0.1), ("brightness", 0.0), ("width", 0.4), ("attack", 0.045)]);
    let low_brass = solo(s, "Low brass", "horns", "impending", 0.10, 6.0, &[("instrument", 1.0), ("growl", 0.0), ("crackle", 0.35), ("brass", 0.6), ("scoop", 0.1), ("attack", 0.07), ("width", 0.3), ("level", 0.0)]);

    let strings = |s: &mut Composer, name: &str, preset: &str, hue: f32, knobs: &[(&str, f32)]| {
        let t = s.synth(name, "ensemble.strings", preset, hue);
        s.rewire(t, name, |p| conducted(p, 6.0));
        s.tweak(t, &[("hall", 0.0), ("width", 0.25)]);
        s.tweak(t, knobs);
        t
    };
    let violins = strings(s, "Violins", "velvet curtain", 0.98, &[("attack", 0.12), ("release", 0.35), ("vibrato", 0.24), ("players", 0.6), ("front desk", 0.45), ("warmth", 1.0)]);
    let violas = strings(s, "Seconds and violas", "velvet curtain", 0.0, &[("attack", 0.2), ("release", 0.5), ("players", 0.6)]);
    let cellos = strings(s, "Cellos", "velvet curtain", 0.02, &[("attack", 0.13), ("release", 0.4), ("vibrato", 0.2), ("front desk", 0.5)]);
    let basses = strings(s, "Basses", "low tide", 0.04, &[("attack", 0.14), ("release", 0.4), ("basses", 0.35), ("brightness", -4.0)]);
    let short = strings(s, "Short bows", "sharp corners", 0.96, &[("release", 0.3), ("rosin", 0.3)]);
    let tremolo = strings(s, "Tremolo", "held breath", 0.94, &[("release", 0.4), ("brightness", 0.0)]);
    let pizz = strings(s, "Plucked strings", "tiptoe", 0.92, &[]);

    let contrabass = s.synth("Double bass", "upright", "gut strings", 0.05);
    s.tweak(contrabass, &[("room", 0.0), ("definition", 2.0)]);
    let marimba = s.synth("Marimba", "mallets", "rosewood", 0.11);
    s.tweak(marimba, &[("room", 0.0), ("mallet", 0.35), ("width", 0.35)]);

    let harp = s.synth("Harp", "harp", "orchestra pit", 0.20);
    s.tweak(harp, &[("room", 0.0), ("ring on", 2.4)]);
    let celesta = s.synth("Celesta", "celesta", "sugar and felt", 0.52);
    s.tweak(celesta, &[("room", 0.0), ("release", 1.6)]);
    let bells = s.synth("Tubular bells", "bells", "tubular morning", 0.17);
    s.tweak(bells, &[("hall", 0.0)]);
    let choir = s.synth("Choir", "sampler.choir", "", 0.62);
    s.tweak(choir, &[("hall", 0.0), ("attack", 0.45), ("release", 1.2)]);

    let timpani = s.p.add_track("Timpani", innards_song::TrackKind::Instrument, 0.07);
    s.p.set_instrument(timpani, &kettledrums());
    let taiko = s.synth("Taikos", "kit.perc", "slow motion", 0.06);
    s.tweak(taiko, &[("room", 0.0), ("glue", 0.35), ("punch", 0.15), ("touch", 0.8)]);
    let cymbals = s.synth("Cymbals", "kit.room", "slow motion", 0.16);
    s.tweak(cymbals, &[("room", 0.0), ("cymbals tune", -3.0), ("touch", 0.9)]);

    let pulse = s.synth("Glass pulse", "glass", "music box", 0.55);
    let sub = s.synth("Sub", "subline", "deep end", 0.70);
    let effects = s.audio("Backwards and falling", 0.76);

    let stage = s.bus("Stage", 0.58);
    let hall = s.bus("Hall", 0.60);
    Orchestra {
        piano, cello, flute, clarinet, horns, trumpets, low_brass, violins, violas, cellos, basses, short, tremolo,
        pizz, contrabass, marimba, harp, celesta, bells, choir, timpani, taiko, cymbals, pulse, sub, effects, stage, hall,
    }
}

// ---- the piece -----------------------------------------------------------------

/// Bars 1–8: the theme, handed from the piano to the cello halfway.
fn one_lamp(s: &mut Composer, o: &Orchestra) {
    ends_at(s, o.effects, FELT - UP, "factory/hits/piano octave", 2.0, -15.0);

    let alone = sung(theme().cut(0.0, 16.0), &[(0.0, 0.42), (1.0, 0.6), (4.5, 0.46), (9.0, 0.66), (13.0, 0.5), (15.0, 0.44)], &[1.0, 5.0, 8.0, 9.0, 13.0]);
    s.clip(o.piano, FELT - UP, 4.0, "Theme, alone", 4.0, alone);
    let ground = mel(". . . . | . . . . | (g2 d3):4? | (db3 bb3):4? ").vel(0.95);
    s.clip(o.cello, 4.75, 4.0, "Theme, answered", 4.0, sung(theme().cut(16.0, 32.0), &[(0.0, 0.5), (1.0, 0.62), (6.0, 0.72), (7.5, 0.78), (11.0, 0.6), (13.0, 0.56), (15.0, 0.4)], &[1.0, 5.0, 9.0, 13.0]));
    // Under the first half two low notes, under the second a chord to each step.
    let left = ground.then(16.0, mel(
        "(c3 f3 c4):2 (e2 g3 c4) | (f2 c3 a3) (eb2 ab3 c4) | (d2 bb2 g3) (g2 d3 a3) | (a1 e3 a3 d4):2 c#4:2",
    ).vel(0.62));
    s.clip(o.piano, FELT + 1e-9, 8.0, "Left hand", 8.0, left.strum(0.05).human(0.012, 0.06, 3));
    // Pedal down through every harmony, and up for a moment when it changes.
    pedal(s, o.piano, &[(3.75, 0.1), (12.0, 0.1), (16.0, 0.1), (20.0, 0.1), (22.0, 0.1), (24.0, 0.1), (26.0, 0.1), (28.0, 0.1), (30.0, 0.1), (32.0, 0.1), (36.0, 8.0),
        ((AFTER + 5.0) * 4.0, 0.1), ((AFTER + 6.0) * 4.0, 0.1), ((AFTER + 7.0) * 4.0, 0.1)]);
    // The first strings: one inner line, hardly there.
    s.clip(o.violas, 6.0, 3.0, "First light", 3.0, mel("c4:4 | bb3:2 a3:2 | d4:2 c#4:2").vel(0.42));
    s.clip(o.cellos, 7.0, 2.0, "First light", 2.0, mel("d3:2 d3:2 | a2:4").vel(0.42));
}

/// Bars 9–16: flute over harp and divided strings; the cello walks against it.
fn thaw(s: &mut Composer, o: &Orchestra) {
    let line = sung(theme().up(12), &[(0.0, 0.4), (1.0, 0.56), (8.0, 0.5), (9.0, 0.62), (16.0, 0.55), (17.0, 0.66), (23.0, 0.8), (26.0, 0.66), (29.0, 0.5), (32.0, 0.42)], &[1.0, 5.0, 9.0, 13.0, 17.0, 25.0, 29.0]);
    s.clip(o.flute, THAW - UP, 8.0, "Theme", 8.0, line);

    let against = mel("d3:3 f3:1 | c3:1 g3:.5 a3:.5 c4:2 | b3:2.5 a3:.5 g3:1 | a3:1 f3:.5 g3:.5 a3:2 \
        | c4:2 a3:1 c4:1 | d4:3 c4:1 | bb3:2 d4:2 | d4:2 c#4:2");
    s.clip(o.cello, THAW, 8.0, "Against it", 8.0, sung(against, &[(0.0, 0.4), (6.0, 0.62), (12.0, 0.48), (14.0, 0.6), (22.0, 0.72), (28.0, 0.55), (32.0, 0.4)], &[4.0, 8.0, 12.0, 16.0, 20.0, 24.0, 28.0]));

    // Divided strings. Dissonances arrive on the beat and give way late.
    let seconds = mel("f4:5 e4:3 | d4:4 | d4:2 c4:6 | c4:4 | bb3:2 d4:4 | c#4:2");
    let first = mel("d4:4 | c4:4 | b3:4 | a3:4 | a3:4 | a3:4 | g3:4 | a3:4");
    let second = mel("a3:4 | g3:4 | g3:4 | f3:4 | f3:2 e3:2 | f#3:4 | f3:2 d3:2 | e3:4");
    s.clip(o.violas, THAW, 8.0, "Divided", 8.0, seconds.with(first).with(second).vel(0.62));
    s.clip(o.violins, THAW + 4.0, 4.0, "A thread above", 4.0, mel("c5:4 | d5:3 c5:1 | bb4:2 d5:2 | a4:4").vel(0.5));
    s.clip(o.cellos, THAW, 8.0, "Ground", 8.0, mel("bb2:4 | a2:4 | g2:4 | f2:4 | a2:4 | f#2:4 | g2:2 bb2:2 | a2:4").vel(0.6));
    s.clip(o.contrabass, THAW, 8.0, "Ground, plucked", 8.0, mel("bb1:2 f2:2 | a1:2 e2 | g1 d2 | f2 c2 | a1 e2 | f#1 d2 | g1 bb1 | a1 .").vel(0.72).human(0.01, 0.08, 4));

    let waves = broken(HARP, &[0, 1, 2, 3, 4, 3, 2, 1], 0.5).swell(0.66, 0.95);
    let up = mel("a2:.25 c#3 e3 a3 c#4 e4 a4 c#5").swell(0.7, 1.0);
    s.clip(o.harp, THAW, 8.0, "Waves", 8.0, waves.then(30.0, up).human(0.014, 0.08, 5));
    // Drips from the icicles, always where the flute holds its breath.
    let drips = mel(". . e5:.5 a5 c6:1 | .:4 | . . a5:.5 d6 f6:1 | .:4 | .:4 f#5:.5? a5? d6? .:.5 | .:4 . . e5:1 a5:1?").vel(0.7);
    s.clip(o.celesta, THAW + 1.0, 7.0, "Drips", 7.0, drips);
    s.clip(o.choir, THAW + 4.0, 4.0, "Ooh", 4.0, mel("(a3 f4):2 (a3 e4):2 | (a3 f#4):4 | (bb3 f4):2 (bb3 g4):2 | (a3 e4):4").vel(0.5));
}

/// Bars 17–24: the theme upside down in D♭ major, on plucked strings, while
/// the machines wake up.
fn mirrored(s: &mut Composer, o: &Orchestra) {
    let line = sung(mirror(theme()), &[(0.0, 0.5), (1.0, 0.56), (5.0, 0.5), (9.0, 0.6), (17.0, 0.64), (24.0, 0.7), (28.0, 0.62), (32.0, 0.5)], &[1.0, 5.0, 9.0, 13.0, 17.0, 21.0, 25.0, 29.0]);
    s.clip(o.clarinet, MIRROR - UP, 8.0, "Theme, mirrored", 8.0, line);
    let replies = mel(". bb5:1 ab5:.5 f5:.5 _:1 | .:4 | .:1 c6:1 bb5:.5 ab5:.5 f5:1 | .:4 | .:2 g5:.5 bb5 db6 f6");
    s.clip(o.flute, MIRROR + 1.0, 5.0, "Replies", 5.0, sung(replies, &[(0.0, 0.5), (18.0, 0.6), (20.0, 0.72)], &[]));

    // Three, three, two.
    let steps = broken(MIRROR_CHORDS, &[0, 2, 3, 1, 2, 3, 1, 2], 0.5).swell(0.8, 1.1);
    s.clip(o.pizz, MIRROR, 8.0, "Three, three, two", 8.0, steps.human(0.01, 0.1, 6));
    s.clip(o.contrabass, MIRROR, 8.0, "Three, three, two", 8.0, mel(MIRROR_BASS).vel(0.9).human(0.01, 0.08, 7));
    // Wood under the glass: from the fifth bar a marimba counts along.
    s.clip(o.marimba, MIRROR + 4.0, 4.0, "Counting", 4.0, broken(&MIRROR_CHORDS[4..], &[2, 1, 3, 2, 1, 3, 2, 1], 0.5).up(12).swell(0.45, 0.75).human(0.008, 0.08, 17));
    s.clip(o.harp, MIRROR, 8.0, "First of each bar", 8.0, mel(
        "(f2 db3 ab3):4 | (eb2 bb2 gb3) | (b1 gb2 eb3) | (bb1 f2 db3) | (gb2 db3 bb3) | (g2 db3 bb3) | (ab2 eb3 c4):2 (ab2 gb3 db4) | (ab2 gb3 db4) (a2 f#3 d4)",
    ).vel(0.62).strum(0.06));
    s.clip(o.cellos, MIRROR + 2.0, 6.0, "Long shadows", 6.0, mel("b2:4 | bb2:4 | gb2:4 | g2:4 | ab2:4 | ab2:2 a2:2").vel(0.5));
    // One high note, held for seven bars, that moves by a semitone.
    s.clip(o.violins, MIRROR, 8.0, "Horizon", 8.0, mel("ab5:20 bb5:4 ab5:6 a5:2").vel(0.42));
    s.clip(o.choir, MIRROR + 4.0, 4.0, "Ooh", 4.0, mel("(bb4 db5):4 | (bb4 db5):4 | (c5 eb5):2 (bb4 db5):2 | (ab4 db5):2 (a4 d5):2").vel(0.46));

    let glint: Vec<(&str, f64)> = MIRROR_CHORDS[2..].to_vec();
    s.clip(o.pulse, MIRROR + 2.0, 6.0, "Pulse", 6.0, broken(&glint, &[1, 2, 3, 2, 1, 3, 2, 3], 0.25).up(12).swell(0.45, 0.8));
    s.clip(o.celesta, MIRROR, 8.0, "Splinters", 8.0, mel("db6:.5? ab5? .:15 | db6:.5? bb5? .:7 | . . . f6:.5? db6?").vel(0.7));
}

/// Bars 25–32: violins lead, violas and cellos follow a bar later and a
/// ninth lower; short bows and skins push from below.
fn canon(s: &mut Composer, o: &Orchestra) {
    let breaths = [1.0, 5.0, 9.0, 13.0, 17.0, 21.0, 25.0, 29.0];
    let growing = [(0.0, 0.6), (8.0, 0.64), (16.0, 0.7), (25.0, 0.84), (32.0, 0.8)];
    let lead = sung(theme().up(12), &growing, &breaths);
    s.clip(o.violins, CANON - UP, 8.0, "Canon: first voice", 8.0, lead.clone());
    s.clip(o.flute, CANON + 3.75, 4.0, "With the first", 4.0, lead.cut(16.0, 32.0).vel(0.6));
    let follow = sung(answer(theme().up(12), 2), &growing, &breaths);
    s.clip(o.cellos, CANON + 1.0 - UP, 8.0, "Canon: second voice", 8.0, follow.clone());
    s.clip(o.clarinet, CANON + 1.0 - UP, 8.0, "With the second", 8.0, follow.vel(0.55));

    let engine = broken(CANON_CHORDS, &[0, 1, 2, 1, 3, 1, 2, 1], 0.5).cut(0.0, 16.0);
    let faster = broken(&CANON_CHORDS[5..], &[0, 0, 1, 1, 2, 2, 1, 1, 3, 3, 1, 1, 2, 2, 1, 1], 0.25);
    let engine = engine.then(16.0, faster).gate(0.7).swell(0.72, 1.05).human(0.006, 0.07, 8);
    s.clip(o.short, CANON, 8.0, "Motor", 8.0, engine);
    let ground = mel("d2:4 | a1:4 | g1:2 c2:2 | bb1:4 | a1:2 c2:2 | f2:4 | g2:2 bb1:2 | a1:4");
    s.clip(o.basses, CANON, 7.75, "Ground", 7.75, ground.vel(0.8));
    s.clip(o.violas, CANON + 4.0, 4.0, "Filling in", 4.0, mel("(c4 e4):4 | (a3 c4):4 | (bb3 d4):4 | (a3 d4):2 (a3 c#4):2").vel(0.75));
    s.clip(o.horns, CANON + 4.0, 4.0, "Far away", 4.0, mel("(a3 e4):4 | (c4 f4):4 | (bb3 d4):4 | (a3 d4):2 (a3 c#4):2").vel(0.38));
    s.clip(o.pulse, CANON, 8.0, "Pulse", 8.0, broken(CANON_CHORDS, &[1, 2, 3, 2, 1, 3, 2, 3], 0.25).up(12).vel(0.95));
    s.clip(o.marimba, CANON, 8.0, "Counting", 8.0, broken(CANON_CHORDS, &[3, 1, 2, 3, 1, 2, 3, 2, 1, 3, 2, 1, 3, 1, 2, 1], 0.25).up(12).swell(0.45, 0.8).human(0.006, 0.09, 18));
    s.clip(o.harp, CANON, 4.0, "First of each bar", 4.0, mel("(d2 a2 f3):4 | (a2 e3 c4) | (g2 d3 bb3):2 (c3 g3 e4):2 | (bb2 f3 d4):4").vel(0.7).strum(0.04));

    let skins = taiko(
        "o...........o... o.........-..... o...........o... o.....o...o.....",
        "................ ............-.-. ................ ............o.o.",
        "",
    ).then(16.0, taiko(
        "x.....o...o..... x.....o...o..... x.....o...o...o. x...o...x...x...",
        "............-.o. ......-.....o.-. ............o.-. ......o.....oxxx",
        "....-...-...-... ....-...-...-... ....-..--...-... ....-..--.--....",
    ));
    s.clip(o.taiko, CANON, 8.0, "Footsteps", 8.0, skins.human(0.008, 0.08, 9));
    let kettles = mel("d3:2? .:2 | a2:2? .:2 | . . c3:1? g2? | bb2:2? .:2 | a2:2 .:1 e2:1 | f2:2 .:1 c3:.5 c3 | g2:2 bb2").vel(0.9);
    s.clip(o.timpani, CANON, 8.0, "Roots", 8.0, kettles.with(roll(45, 28.0, 32.0, 0.1, &[(28.0, 0.12), (32.0, 0.6)])));
    s.clip(o.cymbals, CANON + 7.0, 1.0, "Swell", 1.0, roll(52, 0.0, 4.0, 0.125, &[(0.0, 0.05), (4.0, 0.42)]));
}

/// Bars 33–42: the theme sinks into the basses, then everything leans on one
/// A while its beginning climbs from desk to desk.
fn under_the_ice(s: &mut Composer, o: &Orchestra) {
    let deep = theme().cut(0.0, 16.0).up(-24);
    let deep = sung(deep, &[(0.0, 0.7), (1.0, 0.85), (9.0, 0.95), (16.0, 0.85)], &[1.0, 5.0, 8.0, 9.0, 13.0]);
    s.clip(o.basses, DEEP - UP, 4.0, "Theme, in the deep", 4.0, deep.clone());
    s.clip(o.low_brass, DEEP - UP, 4.0, "Theme, in the deep", 4.0, deep.clone().up(12).vel(0.85));
    s.clip(o.cellos, DEEP + 1.0, 2.75, "Theme, in the deep", 2.75, deep.cut(8.0, 16.0).up(12).at(3.0));

    s.clip(o.tremolo, DEEP, 9.0, "Shiver", 9.0, held(PEDAL_CHORDS, 1).up(12).with(mel(".:32 | (e5 a5):2 (g5 c#6):2")).swell(0.6, 1.05));
    let motor = broken(PEDAL_CHORDS, &[0, 1, 2, 3, 2, 1, 2, 3, 2, 1, 2, 3, 2, 3, 1, 2], 0.25);
    s.clip(o.short, DEEP, 9.0, "Motor", 9.0, motor.gate(0.7).swell(0.72, 1.2).human(0.005, 0.07, 11));
    s.clip(o.basses, PEDAL, 5.0, "Pedal", 5.0, grid("X.o.o.o.x.o.o.o.", 33, 0.25).times(5, 4.0).gate(1.6).swell(0.7, 1.0));
    s.clip(o.cellos, PEDAL, 5.0, "Pedal", 5.0, mel("a2:20").vel(0.95));

    // The first five notes climb: horns, then violins and trumpets, by turns.
    s.clip(o.horns, PEDAL - UP, 5.25, "Climbing", 5.25, sung(
        mel("a3:1 | f4:2.5 e4:.5 d4:1 | eb4:3 c4:1 | bb4:2.5 a4:.5 g4:1 | f4:2 f4:2 | e4:2 g4:2"),
        &[(0.0, 0.55), (1.0, 0.72), (12.0, 0.72), (13.0, 0.84), (21.0, 0.95)],
        &[1.0, 5.0, 8.0, 9.0, 13.0, 15.0, 17.0, 19.0],
    ));
    let climb = sung(
        mel("bb4:1 | g5:2.5 f5:.5 eb5:1 | d5:3 d5:1 | bb5:1.5 a5:.5 f5:1 f5:1 | c#6:1.5 bb5:.5 e6:2"),
        &[(0.0, 0.66), (1.0, 0.8), (9.0, 0.9), (17.0, 1.0)],
        &[1.0, 5.0, 8.0, 9.0, 12.0, 13.0, 15.0],
    );
    s.clip(o.violins, PEDAL + 0.75, 4.25, "Climbing", 4.25, climb.clone());
    s.clip(o.flute, PEDAL + 0.75, 4.25, "Climbing", 4.25, climb.clone());
    s.clip(o.trumpets, PEDAL + 0.75, 4.25, "Climbing", 4.25, climb.up(-12).vel(0.8));
    s.clip(o.low_brass, PEDAL + 1.0, 4.0, "Leaning", 4.0, mel("(a2 eb3 g3):4 | (a2 d3 g3):4 | (a2 d3 f3):2 (a2 db3 f3):2 | (a2 e3 g3):4").vel(0.85));
    s.clip(o.choir, PEDAL + 1.0, 4.0, "Aah", 4.0, mel("(g4 bb4):4 | (g4 d5):4 | (f4 d5):2 (f4 db5):2 | (g4 c#5):4").swell(0.75, 1.0));
    s.clip(o.pulse, DEEP, 9.0, "Pulse", 9.0, broken(PEDAL_CHORDS, &[1, 2, 3, 2, 1, 3, 2, 3], 0.25).up(12).vel(0.95));

    let skins = taiko(
        "X.........x..... X.........x.x... X.........x..... X.....x...x...x.",
        "......o.....o.o. ......o......... ......o.....o.o. ..o.......o...x.",
        "",
    ).then(16.0, taiko(
        "X.....x...x..... X.....x...x...x. X...x...X...x... X...x...X...x.x. X...X...X.X.X.X.",
        "..o...o.o...o.o. ..o...o.o...o.o. ..o.o.o...o.o.o. ..o.o.x...o.x.x. ..x.x.x.x.x.x.x.",
        "....o.......o... ....o.......o... ....o..oo...o..o ....o..oo..oo..o oooooooooooooooo",
    ).swell(0.72, 1.0));
    s.clip(o.taiko, DEEP, 9.0, "Closer", 9.0, skins.human(0.007, 0.07, 12));
    let kettles = mel("d3:1 .:2 d3:.5? d3? | a2:1! .:3 | g2:1 .:2 g2:.5? g2? | f2:1 .:2 f2:.5 f2").vel(0.95);
    s.clip(o.timpani, DEEP, 9.0, "The A", 9.0, kettles.with(roll(45, 16.0, 36.0, 1.0 / 8.0, &[(16.0, 0.16), (26.0, 0.32), (36.0, 0.92)])));
    s.clip(o.cymbals, PEDAL + 2.0, 3.0, "Swell", 3.0, roll(52, 4.0, 12.0, 0.125, &[(4.0, 0.03), (12.0, 0.62)]));
    ends_at(s, o.effects, BREATH, "factory/fx/riser tone 4s", 0.0, -19.0);
    ends_at(s, o.effects, BREATH, "factory/fx/reverse crash long", -2.0, -13.0);

    // Everybody stops on one stroke. Then a single horn call in the empty hall.
    let stroke = |keys: &str| mel(&format!("({keys}):.3!"));
    s.clip(o.short, BREATH, 0.25, "Stop", 0.25, stroke("a3 c#4 g4 bb4 e5"));
    s.clip(o.low_brass, BREATH, 0.25, "Stop", 0.25, stroke("a1 a2 e3 g3"));
    s.clip(o.trumpets, BREATH, 0.25, "Stop", 0.25, stroke("bb4 e5"));
    s.clip(o.basses, BREATH, 0.25, "Stop", 0.25, stroke("a1"));
    s.clip(o.taiko, BREATH, 0.25, "Stop", 0.25, taiko("X", "X", "X"));
    s.clip(o.timpani, BREATH, 0.5, "Stop", 0.5, mel("a2:2!"));
    ends_at(s, o.effects, SUMMIT, "factory/hits/piano octave", 5.0, -13.0);
}

/// Bars 43–58. No more A: the theme stands in F minor, as far from A major as
/// a chord can be, in the horns with everybody around them. Then a major
/// third higher as a canon of violins and horns.
fn summit(s: &mut Composer, o: &Orchestra) {
    let breaths = [1.0, 5.0, 8.0, 9.0, 13.0, 17.0, 21.0, 25.0, 29.0];
    let call = sung(theme().up(3), &[(0.0, 0.6), (1.0, 0.9), (8.0, 0.84), (9.0, 0.95), (16.0, 0.86), (17.0, 0.95), (23.0, 1.0), (32.0, 0.9)], &breaths);
    s.clip(o.horns, SUMMIT - UP, 8.0, "Theme, all horns", 8.0, call);

    let above = mel("c6:3 f5:.5 g5:.5 | f5:2 c6:2 | db6:3 c6:1 | ab5:2 b5:2 | eb6:2 bb5:1 g5:1 | c6:2 b5:2 | f6:6 | e6:1.75");
    let above = sung(above, &[(0.0, 0.8), (8.0, 0.86), (16.0, 0.92), (24.0, 1.0)], &[4.0, 8.0, 12.0, 16.0, 20.0, 24.0]);
    s.clip(o.violins, SUMMIT, 7.75, "Over the horns", 7.75, above.clone().with(above.up(-12).vel(0.9)));

    let peak = theme().up(19);
    let end = beats(29.0);
    // The last note climbs instead of falling: this time it gets there.
    let peak: Notes = peak.into_iter().map(|mut n| {
        if n.start == end {
            n.key = key("e6");
        }
        n
    }).collect();
    let peak = sung(peak, &[(0.0, 0.84), (1.0, 0.96), (16.0, 0.92), (23.0, 1.0), (32.0, 1.0)], &breaths);
    s.clip(o.violins, HIGHER - UP, 8.0, "Theme, higher", 8.0, peak.clone().with(peak.clone().up(-12).vel(0.92)));
    s.clip(o.flute, HIGHER - UP, 8.0, "Theme, higher", 8.0, peak.clone());
    s.clip(o.trumpets, HIGHER - UP, 8.0, "Theme, higher", 8.0, peak.up(-12).vel(0.8));
    let reply = answer(theme(), 2).up(19).cut(0.0, 28.0);
    let reply = sung(reply.then(28.0, mel("e5:1.5 d5:.5 c#5:1")).cut(0.0, 31.0), &[(0.0, 0.85), (1.0, 0.95), (24.0, 1.0)], &breaths);
    s.clip(o.horns, HIGHER + 1.0 - UP, 7.0, "Canon", 7.0, reply.cut(0.0, 28.0));

    let f_ground = mel("f1:4 | db2:4 | bb1:4 | e2:4 | eb2:2 g2:2 | ab2:2 gb2:2 | f2:2 bb1:2 | c2:4");
    let a_ground = mel("a1:4 | e2:4 | d2:2 g1:2 | f1:4 | e2:2 g1:2 | e2:4 | d2:2 f2:2 | a1:4");
    let ground = f_ground.then(32.0, a_ground).vel(1.2);
    s.clip(o.basses, SUMMIT, 16.0, "Ground", 16.0, ground.clone());
    s.clip(o.cellos, SUMMIT, 16.0, "Ground", 16.0, ground.clone().up(12));
    let chords: Vec<(&str, f64)> = PEAK_F.iter().chain(PEAK_A).copied().collect();
    let tuba = ground.clone().vel(0.85);
    s.clip(o.low_brass, SUMMIT, 16.0, "Pillars", 16.0, held(&chords, 1).up(-12).into_iter().filter(|n| n.key >= 46).collect::<Notes>().vel(1.05).with(tuba));
    s.clip(o.violas, SUMMIT, 16.0, "Filling", 16.0, held(&chords, 0).swell(0.95, 1.25));
    // The choir waits four bars: something has to be left.
    s.clip(o.choir, SUMMIT + 4.0, 12.0, "Aah", 12.0, held(&chords[4..], 1).into_iter().map(|mut n| {
        n.key += if n.key < 60 { 12 } else { 0 };
        n
    }).collect::<Notes>().vel(1.15));
    let motor = broken(&chords, &[0, 1, 2, 3, 2, 1, 3, 2, 0, 1, 2, 3, 2, 3, 1, 2], 0.25);
    // The motor stops for two bars when the canon begins, then winds up again.
    let motor = motor.gate(0.7).human(0.005, 0.07, 14);
    s.clip(o.short, SUMMIT, 8.0, "Motor", 8.0, motor.clone().cut(0.0, 32.0).vel(1.15));
    s.clip(o.short, HIGHER + 2.0, 6.0, "Motor, winding up", 6.0, motor.cut(40.0, 64.0).swell(0.85, 1.35));
    s.clip(o.pulse, SUMMIT, 16.0, "Pulse", 16.0, broken(&chords, &[1, 2, 3, 2, 1, 3, 2, 3], 0.25).up(12));
    s.clip(o.sub, SUMMIT, 16.0, "Floor", 16.0, ground.vel(0.8));

    // Full arms, but never the same bar twice in a row; where the canon
    // starts the drums step back and leave it the floor.
    let skins = taiko(
        "X.....x.X....... x.....x.X...x... X.....x.X.....x. X.....x.X.x...x.",
        "..o.......o.o... ..o.o.....o...x. ..o.......o.o... ..o.o.....o.o.xx",
        "................ ............o..o ................ ....x..o....xoxo",
    ).then(16.0, taiko(
        "X.....x.X.....x. X.....x.X...x... X...x...X...x... X.....x.X.x.x.x.",
        "..o.o.....o.o... ..o.o...o.o...x. ..o...o...o...o. ..o.o.....o.o.xx",
        "....x.......x... ....x.......x..o ....x..o....x..o ....x..o....xoxo",
    )).then(32.0, taiko(
        "X............... X.........x..... X.......X....... X.......X...x...",
        "................ ............o.o. ......o.......o. ....o.o.....o.o.",
        "",
    )).then(48.0, taiko(
        "X.....x.X.....x. X.....x.X...x... X...x...X...x... X...X...X.X.X.X.",
        "..o.o.....o.o... ..o.o...o.o...x. ..o...o...o...x. ..x...x...x.x.x.",
        "....x.......x... ....x.......x..o ....x..o....x..o ....xooo....xxxx",
    ));
    s.clip(o.taiko, SUMMIT, 16.0, "Full arms", 16.0, skins.human(0.006, 0.06, 15));
    let kettles = mel("f2:1.5! f2:.5 f2:1.5 f2:.5 | ab2:1.5! ab2:.5 db3:2 | bb2:1.5! bb2:.5 bb2:1 f2:1 | e2:1.5! e2:.5 e2:2 \
        | eb2:2! g2:2 | ab2:2! gb2:2 | f2:2! bb2:2").then(28.0, roll(48, 0.0, 4.0, 0.125, &[(0.0, 0.5), (4.0, 0.95)]))
        .then(32.0, mel("a2:1.5! a2:.5 a2:1.5 a2:.5 | e2:1.5! e2:.5 e2:2 | d3:2! g2:2 | f2:1.5! f2:.5 f2:1 c3:1 | e2:2! g2:2 | e2:1.5! e2:.5 c3:2 | d3:2! f2:2"))
        .then(60.0, roll(45, 0.0, 4.0, 0.125, &[(0.0, 0.5), (4.0, 1.0)]));
    s.clip(o.timpani, SUMMIT, 16.0, "Roots", 16.0, kettles);
    let crashes = mel("a3:4 .:12 | g3:4 .:8 ").up(0);
    let crashes: Notes = crashes.into_iter().map(|mut n| {
        n.key = if n.key == 57 { 49 } else { 57 };
        n.vel = 0.85;
        n
    }).collect();
    let swell = roll(52, 28.0, 32.0, 0.125, &[(28.0, 0.05), (32.0, 0.55)]);
    let hits = crashes.with(swell);
    s.clip(o.cymbals, SUMMIT, 16.0, "Crashes", 8.0, hits);
    s.clip(o.bells, SUMMIT, 16.0, "Tolling", 16.0, mel("c5:8 | bb4:4 ab4:4 | eb5:8 | f5:4 c5:4 | e5:8 | d5:8 | e5:8 | d5:4 e5:4").vel(0.85));
    s.clip(o.harp, HIGHER + 7.0, 1.0, "Sweep", 1.0, mel("a2:.25 d3 e3 g3 a3 d4 e4 g4 a4 c#5 e5 g5 a5 c#6 e6 g6").swell(0.8, 1.3));
    ends_at(s, o.effects, LIGHT, "factory/fx/reverse crash long", 0.0, -15.0);
    starts_at(s, o.effects, SUMMIT, "factory/fx/sub drop long", 0.0, -11.0);
}

/// Bars 59–62: the first leap, major at last.
fn daylight(s: &mut Composer, o: &Orchestra) {
    let head = mel("a3:1 | f#4:2.5 e4:.5 d4:1 | e4:3 a3:1 | g4:2.5 f#4:.5 e4:1 | f#4:4");
    let head = sung(head, &[(0.0, 0.9), (1.0, 1.0), (9.0, 0.95), (13.0, 0.85), (17.0, 0.5)], &[1.0, 5.0, 8.0, 9.0, 13.0]);
    let high = head.clone().up(24);
    s.clip(o.violins, LIGHT - UP, 4.25, "Major at last", 4.25, high.clone().with(high.clone().up(-12)));
    s.clip(o.flute, LIGHT - UP, 4.25, "Major at last", 4.25, high);
    s.clip(o.trumpets, LIGHT - UP, 4.25, "Major at last", 4.25, head.clone().up(12).vel(0.85));
    s.clip(o.horns, LIGHT - UP, 4.25, "Major at last", 4.25, head.clone().with(head.up(12).cut(0.0, 16.9).vel(0.7)));
    let fading = |n: Notes| n.into_iter().map(|mut n| {
        if n.start >= beats(12.0) {
            n.vel *= 0.72;
        }
        n
    }).collect::<Notes>();
    let chords = held(PEAK_D, 0);
    s.clip(o.violas, LIGHT, 4.0, "Filling", 4.0, fading(chords.clone().vel(1.2)));
    s.clip(o.low_brass, LIGHT, 4.0, "Pillars", 4.0, fading(mel("(d2 a2 d3 f#3):4 | (bb1 bb2 d3 a3) | (g1 b2 d3 g3) | (d2 a2 d3)").vel(1.15)));
    let ground = mel("d2:4 | bb1:4 | g1:4 | d2:4");
    s.clip(o.basses, LIGHT, 4.0, "Ground", 4.0, fading(ground.clone().vel(1.25)));
    s.clip(o.cellos, LIGHT, 4.0, "Ground", 4.0, fading(ground.clone().up(12).vel(1.2)));
    s.clip(o.sub, LIGHT, 4.0, "Floor", 4.0, fading(ground.vel(0.85)));
    s.clip(o.choir, LIGHT, 4.0, "Aah", 4.0, fading(mel("(d4 a4 d5 f#5):4 | (d4 a4 d5 e5) | (d4 b4 d5 g5) | (d4 a4 d5)").vel(1.2)));
    s.clip(o.tremolo, LIGHT, 4.0, "Glitter", 4.0, fading(mel("(a5 d6):4 | (a5 d6) | (b5 d6) | (a5 d6)").vel(0.95)));
    s.clip(o.harp, LIGHT, 4.0, "Both hands", 4.0, broken(&[
        ("d3 f#3 a3 d4 f#4 a4 d5 f#5", 4.0),
        ("bb2 e3 a3 d4 e4 a4 d5 e5", 4.0),
        ("g2 g3 b3 d4 g4 b4 d5 g5", 4.0),
        ("d3 f#3 a3 d4 f#4 a4 d5 f#5", 4.0),
    ], &[0, 1, 2, 3, 4, 5, 6, 7, 6, 5, 4, 3, 2, 3, 4, 5], 0.25).swell(1.3, 0.7));
    s.clip(o.bells, LIGHT, 4.0, "Tolling", 4.0, mel("(d5 a5):4! | (d5 a4):4 | (d5 g5):4 | d5:4?"));
    s.clip(o.timpani, LIGHT, 4.0, "Roots", 4.0, mel("d3:2! a2:1 d3:1 | bb2:3! f2:1 | g2:3 d2:1").with(roll(38, 12.0, 16.0, 0.125, &[(12.0, 0.6), (16.0, 0.08)])));
    let skins = taiko("X.....x.X....... X.......X....... X.........x..... o...............", "..o.o.....o.o... ..........o.o... ................ ", "");
    s.clip(o.taiko, LIGHT, 4.0, "Letting go", 4.0, skins.human(0.006, 0.06, 16));
    s.clip(o.cymbals, LIGHT, 4.0, "Crash", 4.0, vec![innards_song::Note::new(0.0, 4.0, 49, 1.0), innards_song::Note::new(4.0, 4.0, 57, 0.7)]);
    starts_at(s, o.effects, LIGHT, "factory/fx/impact deep", 0.0, -12.0);
}

/// Bars 63–73: the hall empties. Cello, piano, and the mirror as an echo.
fn afterwards(s: &mut Composer, o: &Orchestra) {
    // The violins let the major third sink back to minor.
    s.clip(o.violins, AFTER, 1.0, "Sinking", 1.0, mel("(f4 f5):4").vel(0.62));
    s.clip(o.violas, AFTER, 5.0, "Embers", 5.0, mel(
        "(bb3 d4):3 (a3 d4):1 | (f3 a3 c4):2 (e3 g3 c4):2 | (f3 a3 c4):2 (eb3 ab3 c4):2 | (f3 g3 bb3):2 (d3 g3 a3):2 | (e3 a3 d4):2 (e3 a3 c#4):2",
    ).vel(0.62));
    s.clip(o.cellos, AFTER, 5.0, "Embers", 5.0, mel("d3:4 | c3:2 e3:2 | f3:2 eb3:2 | d3:2 g2:2 | a2:4").vel(0.62));
    s.clip(o.basses, AFTER, 5.0, "Embers", 5.0, mel("bb1:4 | c2:2 e2:2 | f2:2 eb2:2 | d2:2 g1:2 | a1:4").vel(0.6));
    s.clip(o.choir, AFTER, 2.0, "Ooh", 2.0, mel("(d4 f4 bb4):3 (d4 f4 a4):1 | (c4 f4 a4):2 (c4 e4 g4):2").vel(0.62));
    let memory = sung(theme().cut(16.0, 32.0), &[(0.0, 0.55), (1.0, 0.72), (6.0, 0.8), (7.5, 0.84), (11.0, 0.62), (13.0, 0.5), (15.0, 0.34)], &[1.0, 5.0, 9.0, 13.0]);
    s.clip(o.cello, AFTER + 0.75, 4.0, "Theme, remembered", 4.0, memory);
    s.clip(o.harp, AFTER, 5.0, "Rolled", 5.0, mel(
        "(bb2 f3 a3 d4):4 | (c3 f3 a3 c4):2 (e3 g3 c4) | (f2 c3 a3 c4) (eb3 ab3 c4) | (d3 g3 bb3) (g2 d3 a3) | (a2 e3 a3 d4) c#4",
    ).vel(0.6).strum(0.09));

    let last = mel("a3:1 | f4:2.5 e4:.5 d4:1 | e4:3 a3:1 | f#4:8");
    let last = sung(last, &[(0.0, 0.42), (1.0, 0.56), (5.0, 0.46), (8.0, 0.36), (9.0, 0.6)], &[1.0, 5.0, 8.0, 9.0]);
    let left = mel(".:4 | (bb1 f2 d3):4 | .:.12 (d2 a2 d3):11.8").vel(0.55).strum(0.07);
    s.clip(o.piano, AFTER + 4.75, 6.25, "Theme, found", 6.25, last.with(left.at(1.0)));
    // The major sixth, held by almost nobody.
    s.clip(o.violins, AFTER + 7.0, 3.75, "Last light", 3.75, mel("f#5:2 (a5 f#5):13").vel(0.42));
    s.clip(o.violas, AFTER + 6.0, 4.75, "Last light", 4.75, mel("(f3 bb3):3 (f3 a3):1 | (a3 d4):14").vel(0.46));
    s.clip(o.basses, AFTER + 7.0, 3.75, "Last light", 3.75, mel("d2:13").vel(0.5));
    s.clip(o.choir, AFTER + 8.0, 2.25, "Ooh", 2.25, mel("(d4 f#4 a4):9").vel(0.5));
    let echo = mel("a5:1 | c#5:2.5 d5:.5 e5:1 | d5:4").vel(0.62);
    s.clip(o.celesta, AFTER + 7.75, 3.0, "The mirror, once more", 3.0, echo);
}

/// Sustain pedal: down, but lifted at these (beat, beats).
fn pedal(s: &mut Composer, piano: u64, lifted: &[(f64, f64)]) {
    let points: Vec<(f64, f32)> = lifted.iter().flat_map(|(at, long)| [(at / 4.0, 0.0), ((at + long) / 4.0, 1.0)]).collect();
    let d = s.instrument(piano);
    s.automate(piano, d, "pedal", &points);
}

/// Put a sample backwards (or a riser as it is) so that it ends exactly at
/// `bar`; `semitones` tunes it.
fn ends_at(s: &mut Composer, track: u64, bar: f64, sample: &str, semitones: f64, gain_db: f32) {
    let rate = (semitones / 12.0).exp2();
    let seconds = length(sample) / rate;
    let map = s.p.tempo_map();
    let end = map.seconds((bar * s.p.bar() as f64).round());
    let from = map.tick((end - seconds).max(0.0)) / s.p.bar() as f64;
    let id = s.sample(track, from, bar - from, sample, gain_db);
    adjust(s, id, rate, sample.contains("/hits/"));
}

fn starts_at(s: &mut Composer, track: u64, bar: f64, sample: &str, semitones: f64, gain_db: f32) {
    let rate = (semitones / 12.0).exp2();
    let map = s.p.tempo_map();
    let start = map.seconds((bar * s.p.bar() as f64).round());
    let to = map.tick(start + length(sample) / rate) / s.p.bar() as f64;
    let id = s.sample(track, bar, to - bar, sample, gain_db);
    adjust(s, id, rate, false);
}

fn length(sample: &str) -> f64 {
    let x = crate::factory::get(sample).unwrap_or_else(|| panic!("no sample {sample}"));
    x.seconds() as f64
}

fn adjust(s: &mut Composer, clip: u64, rate: f64, reverse: bool) {
    let Some(c) = s.p.clip_mut(clip) else { return };
    if reverse {
        c.name = format!("{}, backwards", c.name);
    }
    if let innards_song::Content::Audio(a) = &mut c.content {
        (a.rate, a.reverse) = (rate, reverse);
    }
}

// ---- the desk ------------------------------------------------------------------

fn mix(s: &mut Composer, o: &Orchestra) {
    use Target::Gain;
    // Centre the shared melody just before the horn pickup.
    s.lane(o.horns, Target::Pan, &[(LIGHT - 1.0, -0.32), (LIGHT - UP, -0.1), (LIGHT + 4.0, -0.1), (LIGHT + 5.0, -0.32)]);
    let strings = s.bus("Strings", 0.99);
    let winds = s.bus("Winds and brass", 0.13);
    let skins = s.bus("Percussion", 0.07);

    // (track, group, fader, seat, stage, hall): near players get more of the
    // stage, far ones more of the hall.
    let desk = [
        (o.piano, None, 3.0, -0.12, -14.0, -15.0),
        (o.cello, None, -4.5, 0.16, -12.0, -13.0),
        (o.flute, Some(winds), -8.0, -0.16, -10.0, -9.0),
        (o.clarinet, Some(winds), -7.5, 0.14, -10.0, -10.0),
        (o.horns, Some(winds), -3.5, -0.32, -12.0, -5.0),
        (o.trumpets, Some(winds), -7.0, 0.18, -12.0, -6.0),
        (o.low_brass, Some(winds), -8.0, 0.36, -12.0, -8.0),
        (o.violins, Some(strings), -4.5, -0.42, -10.0, -9.0),
        (o.violas, Some(strings), -9.5, -0.02, -10.0, -9.0),
        (o.cellos, Some(strings), -6.0, 0.34, -10.0, -10.0),
        (o.basses, Some(strings), 0.0, 0.22, -12.0, -15.0),
        (o.short, Some(strings), -5.5, 0.08, -9.0, -12.0),
        (o.tremolo, Some(strings), -12.0, -0.24, -10.0, -8.0),
        (o.pizz, Some(strings), -3.0, 0.1, -8.0, -11.0),
        (o.contrabass, Some(strings), -5.0, 0.24, -10.0, -14.0),
        (o.marimba, None, -5.0, -0.28, -10.0, -10.0),
        (o.harp, None, -5.0, -0.5, -10.0, -9.0),
        (o.celesta, None, -6.5, 0.42, -12.0, -7.0),
        (o.bells, Some(skins), -3.0, 0.48, -14.0, -5.0),
        (o.choir, None, -7.0, 0.0, -16.0, -4.0),
        (o.timpani, Some(skins), -3.5, -0.14, -12.0, -8.0),
        (o.taiko, Some(skins), -4.5, 0.06, -10.0, -9.0),
        (o.cymbals, Some(skins), -11.0, 0.2, -14.0, -9.0),
        (o.pulse, None, -12.0, 0.0, -40.0, -14.0),
        (o.sub, None, -7.5, 0.0, -60.0, -60.0),
        (o.effects, None, -6.0, 0.0, -40.0, -12.0),
    ];
    for (track, group, gain, pan, stage, hall) in desk {
        s.mix(track, gain, pan);
        if let Some(g) = group {
            s.route(track, g);
        }
        s.send(track, o.stage, stage - 1.5);
        s.send(track, o.hall, hall - 2.0);
    }

    let r = s.fx(o.stage, "room", "");
    s.set(r, &[("mix", 1.0), ("size", 15.0), ("decay", 1.1), ("distance", 0.35), ("damping", 0.5), ("low cut", 130.0), ("high cut", 9000.0)]);
    let h = s.fx(o.hall, "hall", "Last row");
    s.set(h, &[("mix", 1.0), ("decay", 3.3), ("size", 0.8), ("early", 0.15), ("predelay", 0.036), ("low cut", 140.0), ("high cut", 7000.0), ("bass", 1.05)]);
    s.send(o.stage, o.hall, -10.0);

    // A hand on the bigger swells, no more.
    let g = s.fx(strings, "glue", "Mix bus");
    s.set(g, &[("ratio", 1.6), ("threshold", -14.0), ("auto gain", 0.0)]);
    let g = s.fx(skins, "glue", "Drum room");
    s.set(g, &[("mix", 0.5), ("auto gain", 0.0)]);

    // The conductor. Phrases rise towards their highest note and sink again.
    let hands: [(u64, &[(f64, f32)]); 12] = [
        (o.cello, &[(4.75, 0.1), (5.4, 0.3), (6.5, 0.6), (7.2, 0.45), (8.7, 0.0), (9.0, 0.0), (10.5, 0.3), (11.0, 0.15), (13.0, 0.35), (14.6, 0.6), (16.7, 0.05), (63.75, 0.15), (64.4, 0.45), (65.6, 0.8), (66.3, 0.45), (67.7, 0.0)]),
        (o.flute, &[(8.75, 0.15), (9.4, 0.35), (10.6, 0.1), (11.4, 0.45), (12.6, 0.15), (13.4, 0.5), (14.6, 0.85), (15.4, 0.5), (16.7, 0.05), (18.0, 0.2), (22.7, 0.5), (28.75, 0.1), (30.6, 0.4), (32.7, 0.1), (37.75, 0.0), (41.9, 0.3), (50.75, 0.0), (56.8, 0.35), (60.0, 0.4), (62.9, 0.0)]),
        (o.clarinet, &[(16.75, 0.1), (17.4, 0.4), (18.7, 0.15), (19.4, 0.45), (20.7, 0.2), (22.5, 0.7), (24.7, 0.1), (25.75, 0.0), (31.5, 0.35), (33.7, 0.0)]),
        (o.horns, &[(29.0, 0.0), (31.5, 0.3), (32.9, 0.1), (36.75, 0.2), (41.9, 0.7), (42.72, 0.05), (43.0, 0.5), (44.7, 0.35), (45.2, 0.6), (46.7, 0.45), (48.6, 0.85), (50.6, 0.45), (51.75, 0.4), (57.5, 0.75), (59.5, 0.85), (61.0, 0.7), (62.9, 0.0)]),
        (o.trumpets, &[(37.75, 0.2), (41.9, 0.8), (50.75, 0.2), (54.7, 0.4), (57.5, 0.8), (59.5, 0.8), (62.9, 0.0)]),
        (o.low_brass, &[(32.75, 0.3), (35.2, 0.6), (36.7, 0.3), (38.0, 0.1), (41.9, 0.8), (43.0, 0.35), (48.5, 0.6), (50.9, 0.4), (51.0, 0.1), (54.0, 0.35), (57.8, 0.9), (59.5, 0.85), (62.9, 0.0)]),
        (o.violins, &[(13.0, 0.0), (15.0, 0.4), (16.9, 0.1), (17.0, 0.0), (22.0, 0.25), (24.6, 0.1), (25.0, 0.3), (26.7, 0.2), (27.4, 0.45), (28.7, 0.3), (30.7, 0.85), (32.7, 0.35), (37.75, 0.2), (41.9, 0.8), (43.0, 0.1), (45.5, 0.3), (46.9, 0.15), (49.5, 0.65), (50.7, 0.4), (51.4, 0.55), (52.7, 0.35), (56.8, 0.9), (59.5, 1.0), (61.0, 0.85), (62.9, 0.1), (63.9, 0.0), (69.9, 0.0), (71.5, 0.3), (73.7, 0.0)]),
        (o.violas, &[(6.0, 0.0), (7.5, 0.3), (8.7, 0.05), (9.0, 0.05), (10.6, 0.2), (11.0, 0.05), (14.6, 0.6), (16.7, 0.0), (29.0, 0.1), (31.5, 0.6), (32.9, 0.3), (43.0, 0.3), (48.6, 0.65), (50.9, 0.3), (51.0, 0.1), (57.8, 0.95), (59.5, 0.9), (62.9, 0.05), (65.6, 0.4), (67.7, 0.0), (71.5, 0.25), (73.5, 0.0)]),
        (o.cellos, &[(7.0, 0.0), (8.0, 0.2), (9.0, 0.05), (14.6, 0.5), (16.7, 0.05), (22.0, 0.3), (24.7, 0.05), (25.75, 0.15), (31.7, 0.6), (33.7, 0.4), (37.0, 0.3), (41.9, 1.0), (43.0, 0.45), (50.9, 0.5), (57.8, 1.0), (59.5, 0.9), (62.9, 0.05), (65.6, 0.4), (67.7, 0.0)]),
        (o.basses, &[(25.0, 0.2), (32.7, 0.6), (37.0, 0.3), (41.9, 1.0), (43.0, 0.5), (57.8, 1.0), (59.5, 0.9), (62.9, 0.05), (65.6, 0.3), (67.7, 0.0), (71.5, 0.2), (73.2, 0.0)]),
        (o.short, &[(25.0, 0.0), (32.9, 0.6), (33.0, 0.15), (41.9, 1.0), (43.0, 0.5), (50.9, 0.7), (53.0, 0.2), (58.9, 1.0)]),
        (o.tremolo, &[(33.0, 0.0), (36.9, 0.4), (37.0, 0.05), (41.9, 1.0), (59.0, 0.6), (62.9, 0.0)]),
    ];
    for (track, points) in hands {
        let d = s.instrument(track);
        s.automate(track, d, HAND, points);
    }

    // At the very end the bows leave the strings one after the other, slowly.
    for (track, normal) in [(o.violins, 0.35), (o.violas, 0.5), (o.basses, 0.4)] {
        let d = s.instrument(track);
        s.automate(track, d, "release", &[(69.0, normal), (70.0, 3.0)]);
    }

    // And the desk helps them, so that nobody hears where the last note ends.
    for (track, fader) in [(o.violins, -4.5), (o.violas, -9.5), (o.basses, 0.0), (o.choir, -7.0)] {
        s.lane(track, Gain, &[(71.5, fader), (72.5, fader - 3.0), (73.4, fader - 12.0), (74.5, fader - 30.0)]);
    }

    // The machines breathe with the orchestra, a long way behind it.
    let pulse = s.instrument(o.pulse);
    s.set(pulse, &[("release", 0.25)]);
    s.automate(o.pulse, pulse, "brightness", &[(19.0, 0.15), (32.9, 0.4), (33.0, 0.25), (41.9, 0.7), (43.0, 0.45), (58.9, 0.6)]);
    s.fx(o.pulse, "echo", "Dotted ping-pong");
    s.lane(o.pulse, Gain, &[(19.0, -24.0), (24.0, -13.0), (32.9, -12.0), (41.9, -8.0), (43.0, -13.0), (58.9, -10.0)]);

    let m = s.fx(MASTER, "eq", "");
    s.set(m, &[("low cut", 24.0), ("freq 2", 480.0), ("gain 2", -2.0), ("high freq", 6500.0), ("high gain", 2.0), ("output", -3.6)]);
    let m = s.fx(MASTER, "limiter", "Safety net");
    s.set(m, &[("ceiling", -1.2)]);
}
