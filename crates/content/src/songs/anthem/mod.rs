//! The Last Train Can Wait: drum and bass for a field full of people.
//!
//! B♭ major that never stands on B♭: the hook walks IV, V, vi and ends on
//! I with its third in the bass, so it always wants to go round again. The
//! sunrise lifts everything a tone, and the first C chord that stands on a C
//! is the last chord of the song.

mod rails;
mod words;

use std::sync::Arc;

use innards_engine::Patch;
use innards_song::*;

use super::Song;
use super::jungle::breaks::{RUNAWAY, SWING, under};
use crate::compose::*;
use words::{Lines, song};

pub const SONG: Song = Song {
    id: "anthem",
    title: "The Last Train Can Wait",
    style: "Anthem drum & bass",
    blurb: "A field, a sunrise and a tune everybody knows by the second time. Open Rails: every joint in the track shakes the bass twice, da-dum.",
    hue: 0.12,
    build,
};

const BPM: f64 = 174.0;

// Where things happen, in bars.
const FIELD: f64 = 0.0;
const VERSE: f64 = 12.0;
const RUMOUR: f64 = 28.0;
const DROP: f64 = 44.0;
const AGAIN: f64 = 60.0;
const SUNRISE: f64 = 76.0;
const ALONE: f64 = 92.0;
const SECOND: f64 = 100.0;
const EVERYONE: f64 = 116.0;
const NEWS: f64 = 132.0;
const END: f64 = 144.0;

/// From the sunrise on the song stands a tone higher.
const LIFT: i32 = 2;

// ---- the notes ----------------------------------------------------------------------------

/// Two bars to a chord, everywhere.
const VERSE_CHORDS: [&str; 8] = ["Gm7", "Ebmaj9", "Bb/D", "Fadd9", "Gm7", "Ebmaj9", "Cm9", "F7sus4"];
const RUMOUR_CHORDS: [&str; 8] = ["Cm9", "Gm7", "Ebmaj9", "Fadd9", "Cm9", "Bb/D", "Ebmaj9", "F7sus4"];
const HOOK_CHORDS: [&str; 4] = ["Ebmaj9", "Fadd9", "Gm7", "Bb/D"];
const CROWD_CHORDS: [&str; 4] = ["Ebmaj9", "Cm9", "Gm9", "F7sus4"];
const NEWS_CHORDS: [&str; 6] = ["Gm7", "Ebmaj9", "Ebmaj9", "F7sus4", "Bbadd9", "Bbadd9"];

/// The ground under the hook: long, short short, and a fifth on the way out.
const SUB_HOOK: &str = "eb1:3 .:.5 eb1 eb1:2 bb1:1 eb1:.5 .:.5 | f1:3 .:.5 f1 f1:2 c2:1 f1:.5 .:.5 | g1:3 .:.5 g1 g1:2 d2:1 g1:.5 .:.5 | d2:3 .:.5 d2 d2:2 f1:1 d2:.5 .:.5";
const SUB_CROWD: &str = "eb1:3 .:.5 eb1 eb1:2 bb1:1 eb1:.5 .:.5 | c2:3 .:.5 c2 c2:2 g1:1 c2:.5 .:.5 | g1:3 .:.5 g1 g1:2 d2:1 g1:.5 .:.5 | f1:3 .:.5 f1 f1:2 c2:1 a1:1";
/// The second drop gives the bass the first word, and leaves room for an answer.
const SUB_CALL: &str = "eb1:1.5 .:.5 eb1 eb2:1~ .:.5 bb1:1 g1:.5~ eb1:1.5 .:1 | f1:1.5 .:.5 f1 f2:1~ .:.5 c2:1 a1:.5~ f1:1.5 .:1 |\
     g1:1.5 .:.5 g1 g2:1~ .:.5 d2:1 bb1:.5~ g1:1.5 .:1 | d2:1.5 .:.5 d2 f2:1~ .:.5 bb1:1 f1:.5~ d2:1.5 .:1";

/// Strings above everything: one step up per chord.
const HIGH_HOOK: &str = "g5:6 f5:2 | a5:6 g5:2 | a#5:6 a5:2 | d6:8";
const HIGH_CROWD: &str = "d6:6 a#5:2 | c6:6 d#6:2 | d6:8 | c6:4 a5:4";

// ---- the drums ----------------------------------------------------------------------------

/// Two-step: kick on one and just before three, snare on two and four.
const B_FAR: [&str; 8] = [
    "K... S... ..K. S...", "K... S..g ..K. S...", "K... S... ..K. S.g.", "K... S..g .gK. S.gg",
    "K... S... ..K. S...", "K... S..g ..K. S.g.", "K... S... .kK. S..g", "K... S... S.S. SSSS",
];
const B_DROP: [&str; 8] = [
    "C.h. S.hg h.K. S.hg", "K.h. S.hg h.K. S.hs", "K.h. S.hg h.K. S.hg", "K.hk S.hg hgK. S.gs",
    "K.h. S.hg h.K. S.hg", "K.h. S.hg h.K. S.(gg)g", "K.h. S.hg hkK. S.hg", "K.h. S.k. h.S. S.(ss)S",
];
const B_DROP_ON: [&str; 8] = [
    "C.h. S.hg hgK. S.hg", "K.hk S.hg h.K. S.kg", "K.h. S.hg hgK. S.hs", "K.h. S.gg hkK. S.hg",
    "K.h. S.hg hgK. S.hg", "K.hk S.hg h.K. S.(gg)s", "K.h. S.kg h.K. S.hg", "K.S. S.K. (ss)S(ss)S SSSS",
];
/// Rolling kicks for the second drop.
const B_ROLL: [&str; 8] = [
    "C.K. S.hg hKh. S.hg", "K.hK S.hg h.K. S.kg", "K.K. S.hg hKh. S.hs", "K.hK S.gg h.K. S.k(gg)",
    "K.K. S.hg hKh. S.hg", "K.hK S.hg h.K. S.kg", "K.K. S.hg SKh. S.hg", "K.S. .K.S ,,,, S(ss)(sss)(sss)",
];
const B_EVERYONE: [&str; 8] = [
    "C.h. S.hg hgK. S.hg", "K.hK S.hg h.K. S.ks", "K.h. S.hg hKK. S.hg", "K.hk S.gs h.K. S.(gg)g",
    "C.h. S.hg hgK. S.hg", "K.hK S.hg h.K. S.ks", "K.h. S.kg hKK. S.hg", "K.S. K.S. S.S. (ss)(ss)(sss)(sss)",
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

/// Sung lines, counted from `bar`; the clip begins with the bar or the pickup
/// of the first one.
fn lay(c: &mut Composer, track: u64, bar: f64, name: &str, lines: Lines, up: i32) {
    let first = lines[0].0;
    let from = if first < 0.0 { first } else { (first / 4.0).floor() * 4.0 };
    let mut notes = song(lines, -from).up(up);
    // Juno holds the open vowel of "wait" and closes it with the final T.
    if c.track(track).name == "Juno" {
        for note in &mut notes {
            if note.lyric.trim_end_matches(['.', ',']) == "wait" && note.len >= 3 * PPQ {
                note.lyric.insert_str("wait".len(), "[W EH Y T]");
            }
        }
    }
    let end = notes.iter().map(|n| n.end()).max().unwrap_or(0) as f64 / PPQ as f64;
    let bars = end.ceil() / 4.0;
    c.clip(track, bar + from / 4.0, bars, name, bars, notes);
}

/// The tune of some lines for somebody without a mouth.
fn hummed(lines: Lines) -> Notes {
    let mut notes = song(lines, 0.0);
    notes.iter_mut().for_each(|n| n.lyric.clear());
    notes
}

fn long(chords: &[&str], center: u8) -> Notes {
    voicing(chords, center, 8.0).gate(0.99)
}

/// Every chord of a progression in a rhythm of its own: (beat, length, velocity).
fn rhythm(chords: &[&str], center: u8, hits: &[(f64, f64, f32)]) -> Notes {
    let mut out = Vec::new();
    for (i, keys) in voice_lead(chords, center).iter().enumerate() {
        for (at, len, vel) in hits {
            out.extend(keys.iter().map(|k| Note::new(8.0 * i as f64 + at, *len, *k, *vel)));
        }
    }
    out
}

struct Buses {
    drums: u64,
    bass: u64,
    band: u64,
    voices: u64,
    echo: u64,
    hall: u64,
    plate: u64,
}

// ---- the song -----------------------------------------------------------------------------

fn build() -> Project {
    let mut c = Composer::new(SONG.title, BPM, "Bb", "major");
    c.p.notes = "The words are on the notes of the track Juno. The hook goes up five steps of the scale and stays there.\n\
        Open Rails and go into “wheels”: a sequencer plays the joints of the track, a delay makes the second axle."
        .into();
    for (bar, name) in [
        (FIELD, "The field"), (VERSE, "Glitter in the coffee"), (RUMOUR, "Rumours"), (DROP, "Drop"), (AGAIN, "Drop, rolling"),
        (SUNRISE, "Sunrise, in C"), (ALONE, "Without the drums"), (SECOND, "Second drop"), (EVERYONE, "Everyone"), (NEWS, "News from the station"),
    ] {
        c.marker(bar, name);
    }
    let to = buses(&mut c);
    let lead = voices(&mut c, &to);
    let (kick, snare) = drums(&mut c, &to);
    bass(&mut c, &to, kick, snare);
    band(&mut c, &to, kick, snare, lead);
    transitions(&mut c, &to);

    let m = c.fx(MASTER, "master", "");
    c.set(m, &[("glue", 0.2), ("density", 0.08), ("mono below", 110.0), ("width", 1.05), ("loudness", 6.0), ("shave", 1.0), ("ceiling", -1.2)]);
    // The field is quiet. Without that nobody would notice the drop.
    c.automate(MASTER, m, "loudness", &[
        (FIELD, 3.5), (VERSE, 2.5), (RUMOUR, 3.0), (RUMOUR + 14.0, 4.0), (DROP - 0.1, 4.0), (DROP, 6.3), (SUNRISE - 0.1, 6.3), (SUNRISE, 3.0),
        (SECOND - 0.1, 3.0), (SECOND, 6.3), (EVERYONE, 5.3), (NEWS - 0.1, 5.3), (NEWS, 3.0),
    ]);
    c.finish()
}

fn buses(c: &mut Composer) -> Buses {
    let b = Buses {
        drums: c.bus("Drums", 0.04),
        bass: c.bus("Bass", 0.98),
        band: c.bus("Band", 0.55),
        voices: c.bus("Voices", 0.88),
        echo: c.bus("Echo", 0.48),
        hall: c.bus("Open air", 0.52),
        plate: c.bus("Plate", 0.1),
    };
    let glue = c.fx(b.drums, "glue", "Drum room");
    c.set(glue, &[("mix", 0.35), ("attack", 0.03)]);
    let clip = c.fx(b.drums, "clip", "Drum shaver");
    c.set(clip, &[("drive", 3.0), ("softness", 0.15)]);
    let echo = c.fx(b.echo, "echo", "Dotted ping-pong");
    c.set(echo, &[("mix", 1.0), ("feedback", 0.4), ("low cut", 350.0), ("high cut", 5500.0), ("duck", 0.4)]);
    let hall = c.fx(b.hall, "hall", "Pad halo");
    c.set(hall, &[("mix", 1.0), ("decay", 3.6), ("low cut", 260.0)]);
    let plate = c.fx(b.plate, "plate", "Snare plate");
    c.set(plate, &[("mix", 1.0), ("decay", 0.9), ("low cut", 300.0)]);
    c.send(b.echo, b.hall, -14.0);
    b
}

fn voices(c: &mut Composer, to: &Buses) -> u64 {
    let juno = c.synth("Juno", "singer", "juno, top of the bill", 0.9);
    c.tweak(juno, &[("diction", 0.35), ("compress", 0.65), ("presence", 2.5), ("air", 4.0), ("room", 0.06)]);
    lay(c, juno, VERSE, "Glitter in my coffee", words::VERSE_1, 0);
    lay(c, juno, RUMOUR, "They say", words::RUMOUR, 0);
    lay(c, juno, DROP, "Stay", words::HOOK, 0);
    lay(c, juno, DROP + 8.0, "The last train", words::HOOK_TAIL, 0);
    lay(c, juno, AGAIN + 8.0, "The last train", words::HOOK_TAIL, 0);
    lay(c, juno, SUNRISE, "The sun comes up", words::VERSE_2, LIFT);
    lay(c, juno, ALONE, "Stay", words::ALONE, LIFT);
    lay(c, juno, SECOND, "Wait", words::WAIT, LIFT);
    lay(c, juno, SECOND + 8.0, "The last train", words::HOOK_TAIL, LIFT);
    lay(c, juno, EVERYONE, "Stay", words::HOOK, LIFT);
    lay(c, juno, EVERYONE + 8.0, "Stay", words::HOOK, LIFT);
    lay(c, juno, NEWS, "We never heard it go", words::NEWS, LIFT);
    let d = c.instrument(juno);
    c.switch(juno, d, "effort", &[(0.0, -0.25), (RUMOUR, 0.0), (DROP - 0.5, 0.35), (SUNRISE - 0.5, -0.25), (ALONE, 0.1), (SECOND, 0.4), (NEWS - 0.5, -0.35)]);
    c.switch(juno, d, "double", &[(0.0, 0.0), (DROP - 0.5, 0.3), (SUNRISE - 0.5, 0.0), (SECOND, 0.35), (NEWS - 0.5, 0.0)]);

    // An octave below, so that everybody finds a place to sing.
    let milo = c.synth("Milo, below", "singer", "milo, clear lead", 0.93);
    c.tweak(milo, &[("double", 0.6), ("presence", 1.0), ("compress", 0.65)]);
    lay(c, milo, DROP, "Stay", words::HOOK, -12);
    lay(c, milo, DROP + 8.0, "The last train", words::HOOK_TAIL, -12);
    lay(c, milo, EVERYONE, "Stay", words::HOOK, LIFT - 12);
    lay(c, milo, EVERYONE + 8.0, "Stay", words::HOOK, LIFT - 12);

    // The field. It has one word.
    let crowd = c.synth("The field", "choral", "whole stadium", 0.84);
    c.tweak(crowd, &[("vowel", 4.0), ("hall", 0.25)]);
    let mut shout = |bar: f64, name: &str, lines: Lines, up: i32| {
        let two = song(lines, 0.0).up(up);
        let two = two.clone().with(two.up(-12).vel(0.9));
        let bars = 8.0;
        c.clip(crowd, bar, bars, name, bars, two);
    };
    shout(DROP + 8.0, "Oh", words::CROWD, 0);
    shout(AGAIN + 8.0, "Oh", words::CROWD, 0);
    shout(SECOND + 8.0, "Oh", words::CROWD, LIFT);
    shout(EVERYONE, "Oh, under the hook", words::CROWD_UNDER, LIFT);
    shout(EVERYONE + 8.0, "Oh, under the hook", words::CROWD_UNDER, LIFT);
    shout(ALONE, "Oh, far off", words::CROWD_UNDER, LIFT);
    c.clip(crowd, SUNRISE + 14.0, 2.0, "Somebody hums", 2.0, song(words::CROWD, 0.0).cut(0.0, 7.0).up(LIFT).vel(0.5));

    for (t, db, hall, echo) in [(juno, -1.0, -16.0, -18.0), (milo, -7.0, -16.0, -24.0), (crowd, -4.0, -10.0, -22.0)] {
        let eq = c.fx(t, "eq", "");
        c.set(eq, &[("low cut", 130.0), ("freq 1", 330.0), ("gain 1", -2.0)]);
        c.route(t, to.voices);
        c.send(t, to.hall, hall);
        c.send(t, to.echo, echo);
        c.mix(t, db, 0.0);
    }
    // "Wait" waits.
    let waits = [RUMOUR + 14.0, DROP + 2.75, DROP + 6.75, DROP + 14.75, AGAIN + 14.75, ALONE + 2.75, SECOND + 14.75, EVERYONE + 2.75, EVERYONE + 14.75, NEWS + 2.75, NEWS + 6.0];
    let throws: Vec<(f64, f32)> = waits.iter().flat_map(|b| [(b - 0.02, -18.0), (*b, -5.0), (b + 0.7, -5.0), (b + 0.75, -18.0)]).collect();
    c.lane(juno, Target::Send(1), &throws);
    // Over the drums and the wide saws she needs more than over a piano.
    let louder = [(0.0, -0.5), (DROP - 0.52, -0.5), (DROP - 0.5, 3.0), (SUNRISE - 0.52, 3.0), (SUNRISE - 0.5, -0.5), (SECOND - 0.52, -0.5), (SECOND - 0.5, 3.0), (NEWS - 0.52, 3.0), (NEWS - 0.5, -0.5)];
    c.lane(juno, Target::Gain, &louder);
    juno
}

/// Returns kick and snare, for side chains.
fn drums(c: &mut Composer, to: &Buses) -> (u64, u64) {
    let kick = c.synth("Kick", "kit.metal", "", 0.0);
    c.tweak(kick, &[("kick decay", 0.6), ("punch", 0.35), ("room", 0.0), ("glue", 0.0), ("drive", 0.15)]);
    let body = c.synth("Snare", "kit.break", "", 0.02);
    c.tweak(body, &[("snare tune", -1.0), ("snare decay", 0.5), ("punch", 0.45), ("room", 0.04), ("glue", 0.0), ("drive", 0.15)]);
    let top = c.synth("Snare top", "kit.tight", "", 0.03);
    c.tweak(top, &[("snare tune", 1.5), ("snare decay", 0.4), ("punch", 0.5), ("room", 0.0), ("glue", 0.0), ("touch", 0.2)]);
    let broken = custom(c, "Runaway, cut", &innards_devices::samplers::slices("runaway cuts", RUNAWAY.sample), 0.06);
    let natural = 12.0 * (BPM as f32 / 160.0).log2();
    c.tweak(broken, &[("hold", 1.0), ("tune", natural), ("press", 0.1), ("drive", 0.1), ("touch", 0.3)]);

    let mut beat = |bar: f64, name: &str, bars: &[&str]| {
        let n = bars.len() as f64;
        c.clip(kick, bar, n, name, n, under(bars, "KCk", 36));
        let hits = under(bars, "S", 38).with(under(bars, "s", 38).vel(0.55));
        c.clip(body, bar, n, name, n, hits.clone());
        c.clip(top, bar, n, name, n, hits);
        c.clip(broken, bar, n, name, n, RUNAWAY.cut(bars));
    };
    beat(DROP, "Two-step", &B_DROP);
    beat(DROP + 8.0, "Two-step, on", &B_DROP_ON);
    beat(AGAIN, "Two-step", &B_DROP);
    beat(AGAIN + 8.0, "Two-step, on", &B_DROP_ON);
    beat(SECOND, "Rolling", &B_ROLL);
    beat(SECOND + 8.0, "Two-step, on", &B_DROP_ON);
    beat(EVERYONE, "Everyone", &B_EVERYONE);
    beat(EVERYONE + 8.0, "Everyone", &B_EVERYONE);
    // Behind a hill until the drop.
    c.clip(broken, VERSE + 8.0, 8.0, "Behind the hill", 8.0, RUNAWAY.cut(&B_FAR));
    c.clip(broken, RUMOUR, 8.0, "Coming closer", 8.0, RUNAWAY.cut(&B_FAR));
    c.clip(kick, RUMOUR, 8.0, "Four to the bar", 1.0, grid("X...X...X...X...", 36, 0.25).vel(0.8));
    c.clip(kick, RUMOUR + 8.0, 6.0, "Four to the bar", 1.0, grid("X...X...X...X...", 36, 0.25));
    // The build: quarters, eighths, sixteenths, nothing.
    let roll = grid("x...x...x...x...|x...x...x...x...|x.x.x.x.x.x.x.x.|x.x.x.x.x.x.x.x.|xxxxxxxxxxxxxxxx|xxxxxxxxxxxxxxxx", 38, 0.25).swell(0.45, 1.05);
    for t in [body, top] {
        c.clip(t, RUMOUR + 8.0, 6.0, "Build", 6.0, roll.clone());
        c.clip(t, RUMOUR + 14.0, 1.0, "One more", 1.0, grid("X...............", 38, 0.25));
    }
    let cutter = c.instrument(broken);
    c.automate(broken, cutter, "cutoff", &[(0.0, 350.0), (VERSE + 8.0, 350.0), (RUMOUR, 900.0), (RUMOUR + 7.9, 5000.0), (DROP - 0.02, 5000.0), (DROP, 18_000.0)]);

    let hats = c.synth("Hats", "kit.tight", "", 0.14);
    c.tweak(hats, &[("hats decay", 0.45), ("hats tune", 1.0), ("punch", 0.4), ("touch", 0.3), ("room", 0.02), ("cymbals", -6.0), ("glue", 0.0)]);
    let metal = |p: &str, key: u8| grid(p, key, 0.25).swing(0.25, SWING).human(0.003, 0.1, key as u64);
    let eighths = metal("o.X.o.X.o.X.o.Xo", 42);
    let sixteenths = metal("oxXxoxXxoxXxoxXx", 42).vel(0.9);
    let ride = metal("X...X...X...X...", 51);
    let open = metal("..x...x...x...x.", 46).vel(0.7);
    c.clip(hats, RUMOUR, 14.0, "Eighths", 1.0, eighths.clone().vel(0.7));
    c.clip(hats, DROP, 15.5, "Eighths", 1.0, eighths.clone());
    c.clip(hats, AGAIN, 8.0, "Sixteenths", 1.0, sixteenths.clone());
    c.clip(hats, AGAIN + 8.0, 7.5, "Sixteenths and ride", 1.0, sixteenths.clone().with(ride.clone()));
    c.clip(hats, SECOND, 7.5, "Eighths", 1.0, eighths.clone().with(open.clone()));
    c.clip(hats, SECOND + 8.0, 7.5, "Sixteenths", 1.0, sixteenths.clone());
    c.clip(hats, EVERYONE, 15.5, "Everything", 1.0, sixteenths.with(ride).with(open));
    let crash = c.synth("Crashes", "kit.tight", "", 0.16);
    c.tweak(crash, &[("room", 0.1), ("glue", 0.0)]);
    for (bar, key) in [(DROP, 49), (DROP + 8.0, 57), (AGAIN, 49), (AGAIN + 8.0, 57), (SUNRISE, 49), (SECOND, 49), (SECOND + 8.0, 57), (EVERYONE, 49), (EVERYONE + 4.0, 57), (EVERYONE + 8.0, 49), (EVERYONE + 12.0, 57), (NEWS, 49)] {
        c.clip(crash, bar, 2.0, "Crash", 2.0, vec![Note::new(0.0, 6.0, key, 0.95)]);
    }
    let claps = c.synth("Ten thousand hands", "kit.room", "", 0.08);
    c.clip(claps, ALONE, 7.0, "Hands up", 1.0, grid("....X.......X...", 39, 0.25).human(0.02, 0.1, 3));
    c.clip(claps, EVERYONE, 16.0, "Hands up", 1.0, grid("....X.......X...", 39, 0.25));

    let eq = c.fx(kick, "eq", "");
    c.set(eq, &[("low cut", 36.0), ("freq 1", 260.0), ("gain 1", -4.0), ("freq 3", 4200.0), ("gain 3", 4.0)]);
    let eq = c.fx(body, "eq", "");
    c.set(eq, &[("low cut", 140.0), ("freq 1", 205.0), ("gain 1", 2.5), ("q 1", 1.4), ("freq 2", 430.0), ("gain 2", -5.0), ("freq 4", 3600.0), ("gain 4", 2.0)]);
    let eq = c.fx(top, "eq", "");
    c.set(eq, &[("low cut", 1000.0), ("freq 4", 4200.0), ("gain 4", 1.5), ("high freq", 9000.0), ("high gain", 3.0)]);
    let eq = c.fx(broken, "eq", "");
    c.set(eq, &[("low cut", 220.0), ("freq 1", 330.0), ("gain 1", -4.0), ("freq 3", 2484.0), ("gain 3", -6.0), ("q 3", 5.0)]);
    let snap = c.fx(broken, "transient", "");
    c.set(snap, &[("attack", 0.45), ("sustain", -0.5), ("length", 0.012)]);
    for (t, low) in [(hats, 500.0), (crash, 350.0), (claps, 500.0)] {
        let eq = c.fx(t, "eq", "");
        c.set(eq, &[("low cut", low)]);
    }
    for (t, db, plate) in [(kick, -0.5, None), (body, -1.5, Some(-16.0)), (top, -1.5, Some(-17.0)), (broken, -8.5, None), (hats, -7.5, None), (crash, -10.0, Some(-20.0)), (claps, -10.0, Some(-10.0))] {
        c.route(t, to.drums);
        c.mix(t, db, 0.0);
        if let Some(db) = plate {
            c.send(t, to.plate, db);
        }
    }
    (kick, body)
}

fn bass(c: &mut Composer, to: &Buses, kick: u64, snare: u64) {
    let sub = c.synth("Sub", "subline", "deep end", 0.96);
    c.tweak(sub, &[("wave", 0.4), ("cutoff", 260.0), ("release", 0.07)]);
    c.track(sub).strip.width = 0.0;
    let reese = custom(c, "Rails", &rails::rails(), 0.99);

    let ground = |l: &str| mel(l).gate(0.97);
    let (hook, crowd, call) = (ground(SUB_HOOK), ground(SUB_CROWD), ground(SUB_CALL));
    let soft = |chords: &[&str]| -> Notes { roots(chords, 32, 8.0).gate(0.93) };
    c.clip(sub, VERSE + 8.0, 8.0, "Far off", 8.0, soft(&VERSE_CHORDS[4..]).vel(0.7));
    c.clip(sub, RUMOUR, 14.0, "Coming closer", 14.0, soft(&RUMOUR_CHORDS[..7]).vel(0.8));
    for (bar, up) in [(DROP, 0), (AGAIN, 0), (EVERYONE, LIFT)] {
        c.clip(sub, bar, 8.0, "Under the hook", 8.0, hook.clone().up(up));
        let (name, second) = if bar == EVERYONE { ("Under the hook", hook.clone()) } else { ("Under the crowd", crowd.clone()) };
        c.clip(sub, bar + 8.0, 8.0, name, 8.0, second.up(up));
    }
    c.clip(sub, SECOND, 8.0, "First word", 8.0, call.clone().up(LIFT));
    c.clip(sub, SECOND + 8.0, 8.0, "Under the crowd", 8.0, crowd.clone().up(LIFT));
    c.clip(sub, SUNRISE + 8.0, 6.0, "Far off", 6.0, soft(&VERSE_CHORDS[4..7]).up(LIFT).vel(0.6));
    c.clip(sub, NEWS, 11.0, "Last ground", 11.0, soft(&NEWS_CHORDS).up(LIFT).vel(0.6).cut(0.0, 40.0));

    let up = 12;
    for (bar, lift) in [(DROP, 0), (AGAIN, 0), (EVERYONE, LIFT)] {
        c.clip(reese, bar, 8.0, "Under the hook", 8.0, hook.clone().up(up + lift));
        let second = if bar == EVERYONE { hook.clone() } else { crowd.clone() };
        c.clip(reese, bar + 8.0, 8.0, if bar == EVERYONE { "Under the hook" } else { "Under the crowd" }, 8.0, second.up(up + lift));
    }
    c.clip(reese, SECOND, 8.0, "First word", 8.0, call.up(up + LIFT));
    c.clip(reese, SECOND + 8.0, 8.0, "Under the crowd", 8.0, crowd.up(up + LIFT));
    c.clip(reese, NEWS + 7.0, 5.0, "There it goes", 5.0, mel("c2:19").vel(0.7));
    let d = c.instrument(reese);
    c.automate(reese, d, "cutoff", &[(DROP, 380.0), (AGAIN - 0.1, 600.0), (AGAIN, 500.0), (SUNRISE - 0.1, 1100.0), (SECOND, 700.0), (SECOND + 7.9, 1400.0), (SECOND + 8.0, 600.0), (EVERYONE, 700.0), (NEWS - 0.1, 1200.0), (NEWS + 7.0, 500.0), (END - 1.0, 90.0)]);
    c.switch(reese, d, "speed", &[(0.0, 1.0), (SECOND, 2.0), (SECOND + 8.0, 1.0), (NEWS, 1.0)]);
    c.switch(reese, d, "joints", &[(0.0, 0.5), (AGAIN, 0.7), (SECOND, 0.9), (EVERYONE, 0.7), (NEWS, 0.8)]);

    for t in [sub, reese] {
        let duck = c.fx(t, "duck", "Follow the kick track");
        c.set(duck, &[("depth", if t == sub { 0.75 } else { 0.6 }), ("release", 0.12)]);
        c.sidechain(duck, kick);
        c.route(t, to.bass);
    }
    let hole = c.fx(reese, "duck", "Follow the kick track");
    c.set(hole, &[("depth", 0.45), ("release", 0.1)]);
    c.sidechain(hole, snare);
    // Harmonics, so that the line survives on small speakers.
    let warm = c.fx(sub, "sat", "Bass you hear on a phone");
    c.set(warm, &[("drive", 12.0), ("mix", 0.6)]);
    c.track(sub).inserts.rotate_right(1);
    c.mix(sub, -5.0, 0.0);
    c.lane(reese, Target::Gain, &[(DROP, -4.0), (NEWS - 0.1, -4.0), (NEWS + 7.0, -14.0), (END - 3.0, -12.0), (END - 0.5, -40.0)]);
}

fn band(c: &mut Composer, to: &Buses, kick: u64, snare: u64, lead: u64) {
    let piano = c.synth("Piano", "grand", "cuts through", 0.16);
    let bed = |chords: &[&str]| rhythm(chords, 58, &[(0.0, 2.9, 0.5), (3.0, 2.4, 0.36), (5.5, 2.4, 0.42)]).with(roots(chords, 41, 8.0).vel(0.75)).strum(0.02).human(0.012, 0.08, 7);
    // The crowd's tune, before there is a crowd.
    let alone = hummed(words::CROWD).vel(0.8).human(0.015, 0.08, 9);
    c.clip(piano, FIELD, 8.0, "Nobody is singing yet", 8.0, alone.with(bed(&CROWD_CHORDS).vel(0.9)));
    c.clip(piano, FIELD + 8.0, 4.0, "Chords", 4.0, bed(&["Ebmaj9", "F7sus4"]));
    c.clip(piano, VERSE, 16.0, "Verse", 16.0, bed(&VERSE_CHORDS));
    c.clip(piano, RUMOUR, 14.0, "Rumours", 14.0, bed(&RUMOUR_CHORDS[..7]).swell(0.9, 1.3));
    c.clip(piano, SUNRISE, 16.0, "Sunrise", 16.0, bed(&VERSE_CHORDS).up(LIFT));
    c.clip(piano, ALONE, 7.0, "Chords", 7.0, rhythm(&HOOK_CHORDS, 60, &[(0.0, 7.5, 0.6)]).with(roots(&HOOK_CHORDS, 41, 8.0)).up(LIFT).strum(0.03).cut(0.0, 28.0));
    let dance = [(0.0, 0.9, 0.85), (1.5, 0.4, 0.7), (3.0, 0.9, 0.8), (4.5, 0.4, 0.7), (6.0, 0.9, 0.8), (7.0, 0.4, 0.65)];
    c.clip(piano, EVERYONE, 16.0, "Dancing", 8.0, rhythm(&HOOK_CHORDS, 67, &dance).up(LIFT).human(0.006, 0.06, 12));
    c.clip(piano, NEWS, 12.0, "News", 12.0, bed(&NEWS_CHORDS).up(LIFT).cut(0.0, 34.0).with(mel(".:32 (c2 g2 e3 b3 d4 g4):14").strum(0.05).vel(0.8)));

    let strings = c.synth("Strings", "ensemble.strings", "rising action", 0.6);
    c.clip(strings, RUMOUR + 8.0, 6.0, "Rising", 6.0, long(&RUMOUR_CHORDS[4..7], 65).swell(0.6, 1.1));
    c.clip(strings, SUNRISE, 16.0, "First light", 16.0, long(&VERSE_CHORDS, 63).up(LIFT).swell(0.5, 1.1));
    c.clip(strings, AGAIN + 8.0, 8.0, "Above", 8.0, mel(HIGH_CROWD));
    c.clip(strings, SECOND + 8.0, 8.0, "Above", 8.0, mel(HIGH_CROWD).up(LIFT));
    c.clip(strings, EVERYONE, 16.0, "Above", 8.0, mel(HIGH_HOOK).up(LIFT));
    c.clip(strings, NEWS, 11.0, "Going home", 11.0, long(&NEWS_CHORDS, 60).up(LIFT).vel(0.55).cut(0.0, 40.0));

    let pad = c.synth("Morning mist", "haze", "soft horizon", 0.56);
    c.clip(pad, FIELD, 12.0, "Mist", 12.0, long(&["Ebmaj9", "Cm9", "Gm9", "F7sus4", "Ebmaj9", "F7sus4"], 58).vel(0.7));
    c.clip(pad, VERSE + 8.0, 8.0, "Mist", 8.0, long(&VERSE_CHORDS[4..], 58).vel(0.7));

    let saws = c.synth("Wide saws", "haze", "fifth avenue", 0.52);
    c.tweak(saws, &[("space", 0.12), ("release", 0.25), ("thin", 220.0)]);
    c.clip(saws, RUMOUR + 8.0, 6.0, "Opening", 6.0, long(&RUMOUR_CHORDS[4..7], 62));
    c.clip(saws, ALONE + 4.0, 3.0, "Opening", 3.0, long(&HOOK_CHORDS[2..], 62).up(LIFT).cut(0.0, 12.0));
    let hits = [(0.0, 2.9, 0.85), (3.0, 1.4, 0.75), (4.5, 1.4, 0.8), (6.0, 1.9, 0.8)];
    for (bar, up) in [(DROP, 0), (AGAIN, 0), (EVERYONE, LIFT)] {
        c.clip(saws, bar, 8.0, "Hook chords", 8.0, rhythm(&HOOK_CHORDS, 62, &hits).up(up));
        let second = if bar == EVERYONE { &HOOK_CHORDS } else { &CROWD_CHORDS };
        c.clip(saws, bar + 8.0, 8.0, "Hook chords", 8.0, rhythm(second, 62, &hits).up(up));
    }
    // Answers to the bass, where it leaves room.
    c.clip(saws, SECOND, 8.0, "Answers", 8.0, rhythm(&HOOK_CHORDS, 66, &[(3.0, 0.4, 0.85), (6.5, 0.4, 0.8), (7.0, 0.9, 0.95)]).up(LIFT));
    c.clip(saws, SECOND + 8.0, 8.0, "Crowd chords", 8.0, rhythm(&CROWD_CHORDS, 62, &hits).up(LIFT));
    let d = c.instrument(saws);
    c.automate(saws, d, "cutoff", &[
        (0.0, 700.0), (RUMOUR + 8.0, 600.0), (DROP - 2.0, 7000.0), (DROP, 5000.0), (AGAIN, 6000.0), (SUNRISE - 0.1, 9000.0), (ALONE + 4.0, 600.0), (SECOND - 1.0, 8000.0), (SECOND, 7000.0), (NEWS, 9000.0),
    ]);

    let high = c.synth("Sunrise lead", "haze", "sunrise stack", 0.48);
    c.tweak(high, &[("space", 0.15), ("thin", 300.0)]);
    let tune = |lines: Lines| hummed(lines).up(12);
    c.clip(high, AGAIN, 8.0, "The hook, without words", 8.0, tune(words::HOOK));
    c.clip(high, AGAIN + 8.0, 8.0, "With the crowd", 8.0, tune(words::CROWD).with(tune(words::HOOK_TAIL)));
    c.clip(high, SECOND + 8.0, 8.0, "With the crowd", 8.0, tune(words::CROWD).with(tune(words::HOOK_TAIL)).up(LIFT));
    c.clip(high, EVERYONE + 8.0, 8.0, "With the crowd", 8.0, tune(words::CROWD_UNDER).up(LIFT));

    let glints = c.synth("Glints", "prism", "glass stairs", 0.44);
    let order = [0, 2, 4, 6, 3, 5, 7, 4];
    c.clip(glints, RUMOUR, 14.0, "Glints", 14.0, arp(&RUMOUR_CHORDS[..7], 70, 8.0, 0.5, &order).swell(0.5, 1.0));
    c.clip(glints, DROP + 8.0, 8.0, "Glints", 8.0, arp(&CROWD_CHORDS, 72, 8.0, 0.5, &order));
    c.clip(glints, AGAIN, 8.0, "Glints", 8.0, arp(&HOOK_CHORDS, 72, 8.0, 0.5, &order));

    for (t, db, pan, hall, echo) in [
        (piano, -5.0, 0.0, -14.0, None), (strings, -7.0, 0.0, -14.0, None), (pad, -8.0, 0.0, -16.0, None), (saws, -6.5, 0.0, -18.0, None),
        (high, -9.0, 0.0, -14.0, Some(-14.0)), (glints, -15.0, 0.15, -12.0, Some(-10.0)),
    ] {
        let eq = c.fx(t, "eq", "");
        c.set(eq, &[("low cut", if t == piano { 60.0 } else { 180.0 }), ("freq 1", 330.0), ("gain 1", -2.5), ("freq 4", 3000.0), ("gain 4", if t == saws { -4.5 } else { 0.0 })]);
        c.route(t, to.band);
        c.send(t, to.hall, hall);
        if let Some(db) = echo {
            c.send(t, to.echo, db);
        }
        c.mix(t, db, pan);
    }
    c.lane(piano, Target::Gain, &[(EVERYONE - 0.02, -5.0), (EVERYONE, -13.0), (NEWS - 0.02, -13.0), (NEWS, -5.0)]);
    // The band makes room: for the kick, for the snare, and a little for whoever sings.
    for (from, depth, release) in [(kick, 0.45, 0.16), (snare, 0.35, 0.12), (lead, 0.34, 0.25)] {
        let duck = c.fx(to.band, "duck", "Follow the kick track");
        c.set(duck, &[("depth", depth), ("release", release)]);
        c.sidechain(duck, from);
    }
}

fn transitions(c: &mut Composer, to: &Buses) {
    let sweeps = c.audio("Sweeps", 0.42);
    into(c, sweeps, VERSE, 3.2, "factory/fx/reverse crash long", -16.0);
    into(c, sweeps, RUMOUR, 1.9, "factory/fx/reverse crash", -14.0);
    into(c, sweeps, DROP - 1.0, 8.0, "factory/fx/riser air 8s", -15.0);
    into(c, sweeps, DROP - 1.0, 4.0, "factory/fx/riser tone 4s", -16.0);
    into(c, sweeps, DROP + 8.0, 1.9, "factory/fx/reverse crash", -12.0);
    into(c, sweeps, AGAIN, 1.9, "factory/fx/reverse crash", -11.0);
    into(c, sweeps, SUNRISE, 3.2, "factory/fx/reverse crash long", -12.0);
    into(c, sweeps, ALONE, 2.5, "factory/fx/reverse pad", -12.0);
    into(c, sweeps, SECOND - 0.5, 4.0, "factory/fx/riser air 4s", -13.0);
    into(c, sweeps, SECOND + 8.0, 1.9, "factory/fx/reverse crash", -11.0);
    into(c, sweeps, EVERYONE, 3.2, "factory/fx/reverse crash long", -9.0);
    let hits = c.audio("Impacts", 0.94);
    for (bar, db) in [(DROP, -9.0), (AGAIN, -12.0), (SECOND, -8.0), (EVERYONE, -9.0)] {
        c.sample(hits, bar, 2.5, "factory/fx/impact deep", db);
    }
    c.sample(hits, SUNRISE, 2.5, "factory/fx/impact wide", -11.0);
    c.sample(hits, NEWS, 2.5, "factory/fx/impact wide", -11.0);
    c.sample(hits, DROP - 1.0, 1.5, "factory/fx/downer air", -14.0);
    let night = c.audio("Night air", 0.5);
    c.sample(night, FIELD, 5.0, "factory/fx/night air", -16.0);
    c.sample(night, FIELD + 5.0, 5.0, "factory/fx/night air", -18.0);
    c.sample(night, NEWS + 5.0, 5.0, "factory/fx/night air", -18.0);
    for t in [sweeps, hits] {
        c.send(t, to.hall, -12.0);
    }
    let eq = c.fx(sweeps, "eq", "");
    c.set(eq, &[("low cut", 250.0)]);
}
