//! "Four Pixels of Moon": a console tune that outgrows its console.
//!
//! For 44 bars there are five voices, one speaker and a handful of bits.
//! Then a leftover A♭ slides up to A and the same tune stands there with an
//! orchestra, a band and a sky around it. All that the opening half does
//! small comes back large: the falling stairs climb, the lullaby gets real
//! strings, and the A♭ gets a second, better answer.

mod frames;
mod score;

use innards_engine::VoiceMode;
use innards_song::{MASTER, Point, Project, Target, TempoPoint, TrackKind, beats};

use super::Song;
use crate::compose::*;
use score::*;

pub const SONG: Song = Song {
    id: "chip",
    title: "Four Pixels of Moon",
    style: "Chiptune, then everything",
    blurb: "Five tiny voices in a box, until the walls fall. Open Pulse two: a counter and three little tables make its arpeggio, vibrato and sweep.",
    hue: 0.47,
    build,
};

const BPM: f64 = 164.0;

/// Where each section begins, in bars from 0.
const QUESTION: f64 = 0.0;
const TUNE_1: f64 = 2.0;
const TUNE_2: f64 = 10.0;
const ANTHEM_1: f64 = 18.0;
const DOWNSTAIRS: f64 = 26.0;
const LULLABY_1: f64 = 34.0;
const ZOOM: f64 = 42.0;
const WIDE: f64 = 44.0;
const SOLO: f64 = 52.0;
const ANTHEM_2: f64 = 60.0;
const UPSTAIRS: f64 = 68.0;
const LULLABY_2: f64 = 76.0;
const SAME: f64 = 84.0;
const BOTH: f64 = 86.0;
const CLIMB: f64 = 94.0;
const TAG_AT: f64 = 104.0;
const PLUG: f64 = 106.5;
const ALONE: f64 = 108.0;

/// The anthem is played a major third below D, in B♭.
const IN_B_FLAT: i32 = -4;
/// The finale is a whole tone up, in E.
const IN_E: i32 = 2;
/// Bars in four flights of stairs, seven eighths to the step.
const STAIRS: f64 = 7.0;

struct Buses {
    cartridge: u64,
    drums: u64,
    world: u64,
    hall: u64,
    echo: u64,
}

fn build() -> Project {
    let mut s = Composer::new(SONG.title, BPM, "D", "major");
    s.p.notes = "Pulse two runs on a frame counter. Open it, turn 'frames' down to 10 and listen to the arpeggio, the vibrato and the sweep take single steps.".into();
    for (bar, name) in [
        (QUESTION, "Press start"),
        (TUNE_1, "Tune"),
        (TUNE_2, "Tune, two at once"),
        (ANTHEM_1, "Anthem, B♭"),
        (DOWNSTAIRS, "Stairs with a step missing"),
        (LULLABY_1, "Lullaby, D♭"),
        (ZOOM, "A♭ becomes A"),
        (WIDE, "The walls fall"),
        (SOLO, "Solo"),
        (ANTHEM_2, "Anthem for everyone"),
        (UPSTAIRS, "Upstairs"),
        (LULLABY_2, "Lullaby, by moonlight"),
        (SAME, "A♭ stays"),
        (BOTH, "Both tunes, E"),
        (CLIMB, "It keeps climbing"),
        (TAG_AT, "Curtain"),
        (ALONE, "Still on"),
    ] {
        s.marker(bar, name);
    }
    // The second lullaby takes its time and the finale is a shade faster.
    for (bar, bpm) in [
        (LULLABY_2, 156.0), (82.0, 150.0), (83.0, 142.0), (SAME, 136.0), (85.0, 142.0), (85.5, 154.0), (BOTH, 167.0), (TAG_AT, 162.0), (ALONE, 160.0),
        (ALONE + 2.0, 140.0),
    ] {
        s.p.tempo.push(TempoPoint::new(beats(bar * 4.0), bpm));
    }

    let cartridge = s.bus("Cartridge", 0.45);
    let world = s.bus("The world", 0.6);
    let drums = s.bus("Drum bus", 0.04);
    let hall = s.bus("Hall", 0.62);
    let echo = s.bus("Echo", 0.52);
    let to = Buses { cartridge, drums, world, hall, echo };

    pulse_one(&mut s, &to);
    pulse_two(&mut s, &to);
    triangle(&mut s, &to);
    noise(&mut s, &to);
    let kick = drum_kit(&mut s, &to);
    bass_line(&mut s, &to, kick);
    saws(&mut s, &to, kick);
    strings(&mut s, &to);
    brass(&mut s, &to);
    colours(&mut s, &to);
    transitions(&mut s, &to);
    returns(&mut s, &to);
    levels(&mut s, &to);
    s.p.tracks.sort_by_key(|t| t.kind == TrackKind::Bus);
    s.finish()
}

/// Knob positions that jump instead of travelling: (bar, value).
fn switch(s: &mut Composer, track: u64, device: u64, knob: &str, points: &[(f64, f32)]) {
    assert!(s.p.device(device).is_some_and(|d| d.1.param(knob).is_some()), "no knob `{knob}`");
    let l = s.track(track).lane_mut(Target::Param { device, name: knob.into() });
    for (bar, v) in points {
        l.insert(Point { hold: true, ..Point::new(bar * 4.0, *v) });
    }
}

/// In the fourth bar of the solo the band hits once and leaves the chip alone.
fn stop(section: f64, notes: Notes) -> Notes {
    if section == SOLO { notes.hush(12.5, 15.5) } else { notes }
}

/// Bars 7 and 8 of the last tune are the ones nobody expects. The drums
/// step back to half time to look at them.
fn wait(section: f64, notes: Notes, half_time: Notes) -> Notes {
    if section == CLIMB { notes.hush(24.0, 32.0).then(24.0, half_time) } else { notes }
}

/// Faders that jump at the start of a section: (bar, dB).
fn ride(s: &mut Composer, track: u64, target: Target, points: &[(f64, f32)]) {
    let steps: Vec<_> = points.windows(2).flat_map(|w| [w[0], (w[1].0 - 0.02, w[0].1)]).chain(points.last().copied()).collect();
    s.lane(track, target, &steps);
}

// ---- the cartridge ----------------------------------------------------------------------

fn pulse_one(s: &mut Composer, to: &Buses) {
    let t = s.p.add_track("Pulse one", TrackKind::Instrument, 0.42);
    let d = s.p.set_instrument(t, &frames::patch());
    s.track(t).instrument.as_mut().expect("just made").voice = VoiceMode::mono(0.0, true);
    s.set(d, &[
        ("vibrato", 0.42), ("vibrato wait", 15.0), ("frames", 50.0), ("decay", 0.35), ("sustain", 0.75), ("release", 0.04), ("spread", 0.0), ("echo", 0.0),
        ("velocity", 0.5), ("detune", 9.0),
    ]);
    let half = |n: Notes| n.cut(0.0, 6.5);
    s.clip(t, QUESTION, 2.0, "A question", 2.0, half(tune()).breathe());
    s.clip(t, TUNE_1, 8.0, "The tune", 8.0, tune().breathe());
    s.clip(t, TUNE_2, 8.0, "The tune, tipping over", 8.0, tune_out().breathe());
    s.clip(t, ANTHEM_1, 8.0, "The anthem", 8.0, anthem_out().up(IN_B_FLAT).breathe());
    s.clip(t, DOWNSTAIRS, STAIRS, "Down four flights in 7/8", STAIRS, stairs(flight(), DOWN).breathe());
    s.clip(t, DOWNSTAIRS + STAIRS, 1.0, "The step that isn't there", 1.0, mel("d4:1 c#4:1.5~ .:1.5"));
    s.clip(t, LULLABY_1, 8.0, "The tune, asleep", 8.0, tender().breathe());
    s.clip(t, ZOOM, 2.0, "A♭ … A", 2.0, mel("ab4:2 a4:6").breathe());
    s.clip(t, WIDE, 8.0, "The tune, outdoors", 8.0, tune().breathe());
    s.clip(t, SOLO, 8.0, "Solo", 8.0, solo().breathe());
    s.clip(t, ANTHEM_2, 8.0, "Garlands", 8.0, garlands().up(IN_B_FLAT).breathe());
    s.clip(t, UPSTAIRS, STAIRS, "Up four flights in 7/8", STAIRS, stairs(flight(), UP).breathe());
    s.clip(t, UPSTAIRS + STAIRS, 1.0, "Landing", 1.0, mel("eb6:.25! db6 c6 bb5 ab5 gb5 f5 eb5 db5:1 .:1").breathe());
    s.clip(t, LULLABY_2 + 4.0, 4.0, "The tune, half asleep", 4.0, tender().cut(16.0, 32.0).breathe());
    s.clip(t, SAME, 2.0, "G♯, which was A♭", 2.0, mel("ab4:7.5"));
    s.clip(t, BOTH, 8.0, "The tune, in E", 8.0, tune().up(IN_E).breathe());
    s.clip(t, CLIMB, 10.0, "The tune, climbing on", 10.0, tune_long().up(IN_E).breathe());
    s.clip(t, TAG_AT, 4.0, "The last light", 4.0, mel("e5:3 d5:1 | f#5:3 e5:1 | g#5:7.75"));
    s.clip(t, ALONE, 2.0, "The question again", 2.0, half(tune()).up(IN_E).breathe());
    s.clip(t, ALONE + 2.0, 1.75, "Wrong. Right.", 1.75, mel(".:1.5 d#5:.75 .:1.75 e5:.25!"));

    // The A is struck a semitone low and climbs in forty small steps; the
    // chord under it follows when it gets there.
    switch(s, t, d, "sweep", &[(QUESTION, 0.0), (ZOOM + 0.45, -1.0 / 40.0), (WIDE - 0.05, 0.0)]);
    switch(s, t, d, "sweep frames", &[(QUESTION, 0.0), (ZOOM + 0.45, 40.0), (WIDE - 0.05, 0.0)]);
    // Hollow and quiet for the lullabies, nasal for the solo.
    switch(s, t, d, "wave", &[(QUESTION, 1.0), (ANTHEM_1, 0.0), (DOWNSTAIRS, 1.0), (LULLABY_1, 2.0), (WIDE, 1.0), (SOLO, 3.0), (ANTHEM_2, 1.0), (LULLABY_2, 2.0), (BOTH, 1.0)]);
    // Out in the open the voice gets a twin, and each of them a side.
    s.automate(t, d, "second", &[(ZOOM, 0.0), (WIDE, 0.55), (UPSTAIRS + STAIRS, 0.55), (LULLABY_2, 0.15), (SAME, 0.15), (BOTH, 0.55), (PLUG, 0.55), (PLUG + 1.0, 0.0)]);
    s.automate(t, d, "spread", &[(ZOOM, 0.0), (WIDE, 0.45), (PLUG, 0.45), (PLUG + 1.0, 0.0)]);
    s.automate(t, d, "vibrato", &[(ZOOM - 0.1, 0.42), (ZOOM + 0.9, 0.62), (ZOOM + 1.3, 0.3), (ZOOM + 1.9, 0.66), (WIDE, 0.45), (SAME, 0.4), (SAME + 1.9, 0.66), (BOTH, 0.45)]);
    s.route(t, to.cartridge);
}

fn pulse_two(s: &mut Composer, to: &Buses) {
    let t = s.p.add_track("Pulse two", TrackKind::Instrument, 0.47);
    let d = s.p.set_instrument(t, &frames::patch());
    s.set(d, &[
        ("wave", 0.0), ("decay", 0.3), ("sustain", 0.55), ("release", 0.03), ("spread", 0.0), ("echo", 0.0), ("velocity", 0.75), ("vibrato", 0.3),
        ("frames per note", 2.0), ("chord notes", 1.0),
    ]);
    let ripple: &[usize] = &[0, 2, 1, 3, 2, 4, 3, 5, 4, 3, 5, 4, 2, 3, 1, 2];
    let climb: &[usize] = &[0, 1, 2, 3, 2, 1, 2, 3, 4, 3, 2, 3, 4, 5];

    // Chords from the table on the beats of the tune; every second bar the
    // channel stops being a chord and becomes the echo of Pulse one.
    let beat = "x..x..x.x..x..x. x..x..x.x.......";
    let echo = tune().iter().filter(|n| n.start % beats(8.0) == beats(6.5)).cloned().collect::<Notes>().at(0.75).vel(0.55).gate(0.45);
    s.clip(t, TUNE_1, 8.0, "Chords from a table, and an echo", 8.0, table_chords(TUNE, 60, beat, 0.4).with(echo.clone()).breathe());
    s.clip(t, TUNE_2, 8.0, "Ripples, echo between them", 8.0, weave(broken(TUNE_OUT, 58, 0.25, ripple), &tune_out()));
    let gallop = "X.xxX.xxX.xxX.xx";
    let holes = [6.0, 14.0, 22.0];
    s.clip(t, ANTHEM_1, 8.0, "Gallop, and runs in the holes", 8.0, holes.iter().fold(table_chords(ANTHEM_OUT, 63, gallop, 0.2), |n, at| n.hush(*at, at + 2.0)).with(garlands().cut(0.0, 24.0).up(-12)).up(IN_B_FLAT));
    s.clip(t, DOWNSTAIRS, STAIRS, "Somebody going up", STAIRS, stairs(broken(FLIGHT, 60, 0.25, climb), [-12, -4, 4, 12]).breathe());
    s.clip(t, LULLABY_1, 8.0, "Music box", 8.0, broken(TENDER, 58, 0.5, &[0, 2, 1, 3, 2, 4, 3, 1]).gate(0.9).vel(0.8));
    s.clip(t, ZOOM, 2.0, "Held breath", 2.0, table_chords(ZOOM_OUT, 58, "x...x...x...x... x.x.x.x.xxxxxx..", 0.22).swell(0.5, 1.2));
    s.clip(t, WIDE, 8.0, "Ripples", 8.0, weave(broken(TUNE, 69, 0.25, ripple), &tune()));
    s.clip(t, SOLO, 8.0, "Chords from a table", 8.0, stop(SOLO, table_chords(TUNE_OUT, 62, "x..x..x.x..x..x.", 0.5)));
    s.clip(t, ANTHEM_2, 8.0, "Gallop", 8.0, table_chords(TUNE, 70, gallop, 0.2).up(IN_B_FLAT));
    s.clip(t, UPSTAIRS, STAIRS, "A sixth below", STAIRS, stairs(under_flight(), UP).breathe());
    s.clip(t, LULLABY_2 + 4.0, 4.0, "Music box", 4.0, broken(TENDER, 70, 0.5, &[0, 2, 1, 3, 2, 4, 3, 1]).cut(16.0, 32.0).gate(0.9).vel(0.8));
    s.clip(t, BOTH, 8.0, "A second voice", 8.0, under_tune().up(IN_E).breathe());
    s.clip(t, CLIMB, 10.0, "Ripples to the top", 10.0, weave(broken(TUNE_LONG, 71, 0.25, ripple), &tune_long()).up(IN_E));

    // The song writes a new table for every chord, and says how long it is.
    let mut size = vec![(QUESTION, 1.0)];
    let mut table = vec![];
    for (at, c, center) in [(TUNE_1, TUNE, 60), (ANTHEM_1, ANTHEM_OUT, 63), (ZOOM, ZOOM_OUT, 58), (SOLO, TUNE_OUT, 62), (ANTHEM_2, TUNE, 70)] {
        table.extend(tables(c, center).into_iter().map(|(beat, _, steps)| (at + beat / 4.0, steps)));
        size.extend(tables(c, center).into_iter().map(|(beat, notes, _)| (at + beat / 4.0, notes)));
    }
    for k in 0..3 {
        let points: Vec<_> = table.iter().map(|(bar, steps)| (*bar, steps[k])).collect();
        switch(s, t, d, &format!("step {}", k + 2), &points);
    }
    // One note is no chord: for the echoes and wherever the channel sings.
    size.extend(echo.iter().map(|n| (TUNE_1 + n.start as f64 / beats(4.0) as f64 - 0.02, 1.0)));
    size.extend(holes.iter().flat_map(|at| [(ANTHEM_1 + at / 4.0 - 0.01, 1.0), (ANTHEM_1 + at / 4.0 + 0.49, 3.0)]));
    size.extend([TUNE_2, DOWNSTAIRS, WIDE, UPSTAIRS].map(|bar| (bar, 1.0)));
    switch(s, t, d, "chord notes", &size);
    switch(s, t, d, "frames per note", &[(QUESTION, 2.0), (ANTHEM_1, 1.0), (ZOOM, 3.0), (ZOOM + 1.0, 2.0), (ZOOM + 1.5, 1.0), (SOLO, 2.0), (ANTHEM_2, 1.0)]);
    switch(s, t, d, "wave", &[(QUESTION, 0.0), (DOWNSTAIRS, 1.0), (LULLABY_1, 2.0), (ZOOM, 1.0), (WIDE, 0.0), (LULLABY_2, 2.0), (BOTH, 1.0)]);
    s.automate(t, d, "spread", &[(ZOOM, 0.0), (WIDE, 0.0)]);
    s.route(t, to.cartridge);
}

fn triangle(s: &mut Composer, to: &Buses) {
    let t = s.synth("Triangle", "chip", "triangle floor", 0.36);
    s.tweak(t, &[("sustain", 1.0), ("release", 0.015)]);
    let walk = "R.r.O.r.R.5.O.A.";
    let busy = "R.rRO.r.R.5RO.A.";
    s.clip(t, TUNE_1, 8.0, "Walking", 8.0, bass(TUNE, 38.0, walk, 0.8));
    s.clip(t, TUNE_2, 8.0, "Walking faster", 8.0, bass(TUNE_OUT, 38.0, busy, 0.8));
    s.clip(t, ANTHEM_1, 8.0, "Gallop", 8.0, bass(ANTHEM_OUT, 42.0, "R.rrO.rrR.rrO.5A", 0.8).up(IN_B_FLAT));
    s.clip(t, DOWNSTAIRS, STAIRS, "Seven to the bar", STAIRS, stairs(bass(FLIGHT, 38.0, "R.r.O.R.r.O.5.", 0.8), [0, -4, 4, 0]));
    s.clip(t, LULLABY_1, 8.0, "Night bass", 8.0, bass(TENDER, 41.0, "R.......5.....O.", 0.95).vel(0.8));
    s.clip(t, ZOOM, 2.0, "Heartbeat", 2.0, bass(ZOOM_OUT, 41.0, "R.......R....... R...R...R.R.RR..", 0.7).hush(7.5, 8.0));
    // Outdoors it is no longer the bass: it sings under Pulse one.
    s.clip(t, SOLO, 8.0, "Second voice", 8.0, under_tune().cut(0.0, 28.0).then(28.0, mel("f#5:1 .:.5 f#5 | f5:2")).breathe().hush(12.5, 15.5));
    s.clip(t, BOTH, 8.0, "The tune, an octave below", 8.0, tune().up(IN_E - 12).breathe());
    s.clip(t, CLIMB, 10.0, "A second voice", 10.0, under_tune_long().up(IN_E).breathe());
    s.route(t, to.cartridge);
}

fn noise(s: &mut Composer, to: &Buses) {
    // One channel: the key is the brightness, the length is the drum.
    const SN: u8 = 71;
    const TICK: u8 = 98;
    let t = s.synth("Noise", "chip", "static snare", 0.3);
    s.track(t).instrument.as_mut().expect("just made").voice = VoiceMode::mono(0.0, false);
    s.tweak(t, &[("decay", 0.2), ("release", 0.012), ("echo", 0.0), ("spread", 0.0), ("slide", 7.0), ("velocity", 0.8)]);
    let kit = |bars: usize, snare: &str, last: Option<&str>, hat: &str| {
        let sn = beat(SN, bars, snare, last).gate(1.5);
        // The snare wins where both want the channel.
        let free = beat(TICK, bars, hat, None).gate(0.28).vel(0.6).into_iter().filter(|h| !sn.iter().any(|n| (n.start..n.start + beats(0.25)).contains(&h.start))).collect::<Notes>();
        sn.with(free).breathe()
    };
    s.clip(t, TUNE_1, 8.0, "Beat", 8.0, kit(8, "....X.......X...", Some("....X.....x.XxXX"), "x.o.x.o.x.o.x.o."));
    s.clip(t, TUNE_2, 8.0, "Beat, busier", 8.0, kit(8, "....X.......X..o ....X..o....X...", Some("....X...X.X.XXXX"), "xoo.xoo.xoo.xoox"));
    s.clip(t, ANTHEM_1, 8.0, "March", 8.0, kit(8, "....X..o....X.oo", Some("X...X...XxxxXxxx"), "x.oox.oox.oox.oo"));
    let seven = grid("......X.......", SN, 0.25).gate(1.5).with(grid("x.o.o...o.x.o.", TICK, 0.25).gate(0.28).vel(0.6)).breathe();
    s.clip(t, DOWNSTAIRS, STAIRS, "Limp", STAIRS / 8.0, seven);
    s.clip(t, DOWNSTAIRS + STAIRS, 1.0, "Bump", 1.0, grid("x.......", SN - 24, 0.25).gate(2.0).vel(0.7));
    s.clip(t, LULLABY_1 + 4.0, 4.0, "Crickets", 1.0, grid("....-..-....-...", TICK, 0.25).gate(0.2));
    s.clip(t, ZOOM + 1.0, 1.0, "Roll", 1.0, grid("x.x.x.x.xxxxxx..", SN, 0.25).swell(0.3, 1.0));
    s.clip(t, SOLO, 8.0, "Sixteenths", 8.0, stop(SOLO, beat(TICK, 8, "xoooxoooxoooxooo", None)).gate(0.28).vel(0.6));
    s.clip(t, CLIMB, 10.0, "Sixteenths", 10.0, beat(TICK, 10, "xoooxoooxoooxooo", None).gate(0.28).vel(0.6));
    s.clip(t, ALONE + 3.0, 0.75, "Bop", 0.75, mel(".:1.25 b4:.1!"));
    s.route(t, to.cartridge);

    let k = s.synth("Crushed drum", "chip", "tin kick", 0.33);
    s.track(k).instrument.as_mut().expect("just made").voice = VoiceMode::mono(0.0, false);
    s.tweak(k, &[("crush", 0.42), ("slide time", 0.07), ("decay", 0.22)]);
    let fill = mel("d3:.25! d3 c3 a2! a2 f2 e2! d2").gate(0.9);
    let on = |bars: usize, p: &str| beat(38, bars, p, None);
    s.clip(k, TUNE_1, 8.0, "Kick", 8.0, on(8, "X.....X.X....... X.....X...X....."));
    s.clip(k, TUNE_2, 8.0, "Kick and toms", 8.0, on(8, "X.....X.X.....x. X.....X...X.....").cut(0.0, 28.0).then(28.0, grid("X.....X.", 38, 0.25)).then(30.0, fill.clone()));
    s.clip(k, ANTHEM_1, 8.0, "Four", 8.0, on(8, "X...X...X...X...").cut(0.0, 30.0).then(30.0, fill));
    s.clip(k, DOWNSTAIRS, STAIRS, "Three, two, two", STAIRS / 8.0, grid("X.........X...", 38, 0.25));
    s.clip(k, ZOOM, 2.0, "Heartbeat", 2.0, grid("x.......x....... x...x...x.x.xx..", 38, 0.25).swell(0.5, 1.0));
    s.route(k, to.cartridge);
}

// ---- the band ----------------------------------------------------------------------------

/// Kick on the long notes of the tune.
const DRIVE: &str = "X.....X.X.....X. X.....X...X..x..";

fn drum_kit(s: &mut Composer, to: &Buses) -> u64 {
    let kick = s.synth("Kick", "thump", "four walls", 0.0);
    s.tweak(kick, &[("kick tune", 49.0), ("kick decay", 0.24), ("kick click", 0.55), ("kick sweep", 0.5), ("room", 0.0), ("drive", 0.15), ("glue", 0.1)]);
    let snare = s.synth("Snare", "kit.room", "pressed", 0.03);
    s.tweak(snare, &[("snare tune", 1.0), ("snare decay", 0.6), ("room", 0.05), ("punch", 0.35)]);
    let cymbals = s.synth("Cymbals", "kit.room", "", 0.08);
    s.tweak(cymbals, &[("room", 0.0), ("hats decay", 0.6), ("touch", 0.6)]);
    let toms = s.synth("Toms", "kit.room", "pressed", 0.06);
    s.tweak(toms, &[("room", 0.12), ("room size", 0.6)]);

    let seven_k = grid("X.........X...", KICK, 0.25);
    let seven_s = grid("......X.......", SNARE, 0.25);
    let half_time = "X.....x...x..... X.....x...x...x.";
    for (at, bars, name, pattern, last) in [
        (WIDE, 8, "Drive", DRIVE, Some("X.....X.X.X.X.X.")),
        (SOLO, 8, "Drive", DRIVE, Some("X.....X.X...X...")),
        (ANTHEM_2, 8, "Half time", half_time, Some("X.....X.X.X.X.X.")),
        (BOTH, 8, "Drive", DRIVE, Some("X.....X.X.....X.")),
        (CLIMB, 10, "Four", "X...X...X...X.x. X...X...X.X.X...", Some("X...X...X.X.X.X.")),
        (TAG_AT, 2, "Curtain", "X.....X.X.....X.", None),
    ] {
        s.clip(kick, at, bars as f64, name, bars as f64, stop(at, wait(at, beat(KICK, bars, pattern, last), grid("X.....x...x..... X.....x...x.x.x.", KICK, 0.25))));
    }
    s.clip(kick, UPSTAIRS, STAIRS, "Seven", STAIRS / 8.0, seven_k);
    s.clip(kick, UPSTAIRS + STAIRS, 1.0, "Stop", 1.0, grid("X", KICK, 0.25));
    s.clip(kick, TAG_AT + 2.0, 1.0, "Last one", 1.0, grid("X", KICK, 0.25));

    let ghost = "....X..-.-..X... ....X..-....X.-.";
    for (at, bars, name, pattern, last) in [
        (WIDE, 8, "Backbeat", ghost, Some("....X..-x-xxXxXX")),
        (SOLO, 8, "Backbeat", ghost, Some("....X.......X-xx")),
        (ANTHEM_2, 8, "Half time", "........X....... ........X.....--", Some("........X...xxXX")),
        (BOTH, 8, "Backbeat", ghost, Some("....X..-X.-.XxXx")),
        (CLIMB, 10, "Backbeat", "....X..-.-..X..- ....X..-.x..X.--", Some("X...X...XxXxXXXX")),
        (TAG_AT, 2, "Curtain", "....X.......X.-- ....X...X.X.XXXX", None),
    ] {
        s.clip(snare, at, bars as f64, name, bars as f64, stop(at, wait(at, beat(SNARE, bars, pattern, last), grid("........X....... ........X.-.xxXX", SNARE, 0.25))).at(0.01).human(0.004, 0.06, at as u64));
    }
    s.clip(snare, UPSTAIRS, STAIRS, "Seven", STAIRS, seven_s.times(8, 3.5).cut(0.0, 24.5).then(24.5, grid("x-x-X-xxXxXXXX", SNARE, 0.25)));
    s.clip(snare, SAME + 1.0, 1.0, "Roll", 1.0, grid("--------oooooxxx", SNARE, 0.25).swell(0.5, 1.0));

    let hats = |bars: usize, closed: &str, open: &str, seed: u64| beat(HAT, bars, closed, None).with(beat(OPEN, bars, open, None).gate(0.9)).human(0.005, 0.1, seed);
    s.clip(cymbals, WIDE, 8.0, "Hats", 8.0, hats(8, "x-o-x-o-x-o-x-..", "..............x.", 1));
    s.clip(cymbals, SOLO, 8.0, "Off-beats", 8.0, stop(SOLO, hats(8, "x-.-x-.-x-.-x-.-", "..x...x...x...x.", 2)));
    s.clip(cymbals, ANTHEM_2, 8.0, "Ride", 8.0, beat(RIDE, 8, "X...x...x...x.o.", None).human(0.005, 0.08, 3));
    s.clip(cymbals, UPSTAIRS, STAIRS, "Seven", STAIRS / 4.0, grid("X.o.o.X.o.x.o. X.o.o.X.o.x.oo", HAT, 0.25).human(0.005, 0.08, 4));
    s.clip(cymbals, BOTH, 8.0, "Off-beats", 8.0, hats(8, "x-.-x-.-x-.-x-.-", "..x...x...x...x.", 5));
    s.clip(cymbals, CLIMB, 10.0, "Ride", 10.0, beat(RIDE, 10, "X.o.x.o.x.o.x.o.", None).with(beat(OPEN, 10, "..o...o...o...o.", None)).human(0.005, 0.08, 6));
    let crashes = s.synth("Crashes", "kit.room", "", 0.1);
    s.tweak(crashes, &[("room", 0.0)]);
    let crash = |len: f64, vel: f32| vec![innards_song::Note::new(0.0, len, CRASH, vel)];
    for (at, vel) in [(WIDE, 1.0), (WIDE + 4.0, 0.7), (SOLO, 0.9), (ANTHEM_2, 1.0), (ANTHEM_2 + 4.0, 0.8), (UPSTAIRS, 0.9), (UPSTAIRS + STAIRS, 1.0), (BOTH, 1.0), (BOTH + 4.0, 0.8), (CLIMB, 1.0), (CLIMB + 4.0, 0.8), (CLIMB + 6.0, 0.9), (TAG_AT, 1.0), (TAG_AT + 1.0, 1.0), (TAG_AT + 2.0, 1.0)] {
        s.clip(crashes, at, 1.0, "Crash", 1.0, crash(3.9, vel));
    }

    let tumble = mel("d3:.25! d3? c3! c3? b2! a2? g2! f2!");
    let long = mel("d3:.25! d3 d3? c3! c3 c3? b2! b2 a2! a2 g2? g2! f2! f2 f2! f2!");
    for at in [WIDE + 3.5, SOLO + 3.5, SOLO + 7.5, UPSTAIRS + STAIRS, BOTH + 3.5, BOTH + 7.5, CLIMB + 5.5] {
        s.clip(toms, at, 0.5, "Tumble", 0.5, tumble.clone());
    }
    s.clip(toms, SAME + 1.0, 1.0, "Here it comes", 1.0, long.clone().swell(0.5, 1.0));
    s.clip(toms, TAG_AT + 1.0, 1.0, "All of them", 1.0, long.clone());
    // Low and slow under the second anthem.
    s.clip(toms, ANTHEM_2, 7.0, "Drummers on a hill", 1.0, mel("f2:.75! f2:.5? f2:.25 .:1 a2:.5? f2:.5 g2:.5"));
    s.clip(toms, ANTHEM_2 + 7.0, 1.0, "Drummers running", 1.0, long);

    for t in [kick, snare, cymbals, crashes, toms] {
        s.route(t, to.drums);
    }
    s.fx(snare, "clip", "Drum shaver");
    s.send(snare, to.hall, -15.0);
    s.send(toms, to.hall, -13.0);
    s.send(crashes, to.hall, -20.0);
    kick
}

fn bass_line(s: &mut Composer, to: &Buses, kick: u64) {
    let t = s.synth("Bass", "subline", "warm coil", 0.65);
    s.tweak(t, &[
        ("sub octave", 2.0), ("sub", 0.45), ("detune", 8.0), ("cutoff", 700.0), ("resonance", 0.15), ("env amount", 0.32), ("filter decay", 0.16),
        ("sustain", 0.8), ("release", 0.05), ("grit", 0.35), ("width", 0.15),
    ]);
    let drive = "R.r.r.R.R.r.r.A. R.r.r.R.r.R.O.A.";
    s.clip(t, WIDE, 8.0, "Drive", 8.0, bass(TUNE, 38.0, drive, 0.85));
    s.clip(t, SOLO, 8.0, "Restless", 8.0, stop(SOLO, bass(TUNE_OUT, 38.0, "R.rRO.R.R.rR5.A.", 0.8)));
    s.clip(t, ANTHEM_2, 8.0, "Broad", 8.0, bass(TUNE, 42.0, "R.....r.R...5.A.", 0.95).up(IN_B_FLAT));
    s.clip(t, UPSTAIRS, STAIRS, "Seven to the bar", STAIRS, stairs(bass(FLIGHT, 38.0, "R.r.O.R.r.R.5.", 0.8), [-4, 0, 4, -4]));
    s.clip(t, UPSTAIRS + STAIRS, 1.0, "Stop", 1.0, mel("ab1:.75! .:3"));
    s.clip(t, LULLABY_2 + 4.0, 4.0, "Night bass", 4.0, bass(TENDER, 38.0, "R.......5.......", 0.95).cut(16.0, 32.0).vel(0.6));
    s.clip(t, SAME, 2.0, "A♭ … B", 2.0, bass(SAME_NOTE, 38.0, "R............... R.......R.r.rrrr", 0.95).swell(0.6, 1.0));
    s.clip(t, BOTH, 8.0, "Drive", 8.0, bass(TUNE, 38.0, drive, 0.85).up(IN_E));
    s.clip(t, CLIMB, 10.0, "Drive, climbing", 10.0, bass(TUNE_LONG, 38.0, "R.rRO.R.R.rRO.A.", 0.8).up(IN_E));
    s.clip(t, TAG_AT, 4.0, "Curtain", 4.0, bass(&[("C", 4.0), ("D", 4.0)], 38.0, "R.r.r.R.R.r.r.R.", 0.85).with(mel("e2:7!").at(8.0)));
    let d = s.instrument(t);
    s.automate(t, d, "cutoff", &[(WIDE, 700.0), (ANTHEM_2, 700.0), (ANTHEM_2 + 0.1, 520.0), (UPSTAIRS, 560.0), (UPSTAIRS + STAIRS, 1100.0), (LULLABY_2, 260.0), (SAME, 260.0), (BOTH - 0.05, 900.0), (BOTH, 760.0), (CLIMB, 850.0)]);
    let eq = s.fx(t, "eq", "");
    s.set(eq, &[("low cut", 30.0), ("freq 1", 250.0), ("gain 1", -2.5), ("freq 3", 1300.0), ("gain 3", 2.0)]);
    let duck = s.fx(t, "duck", "Follow the kick track");
    s.set(duck, &[("depth", 0.6), ("release", 0.1)]);
    s.sidechain(duck, kick);
    s.route(t, to.world);
}

fn saws(s: &mut Composer, to: &Buses, kick: u64) {
    let t = s.synth("Wide saws", "haze", "fifth avenue", 0.7);
    s.tweak(t, &[("thin", 190.0), ("release", 0.18), ("space", 0.12), ("cutoff", 3200.0), ("width", 1.0)]);
    let push = "X.....x.X.....x. X.....x...x.....";
    s.clip(t, WIDE, 8.0, "Walls of light", 8.0, stabs(TUNE, 62, push, 0.9));
    s.clip(t, SOLO, 8.0, "Short", 8.0, stop(SOLO, stabs(TUNE_OUT, 60, "X..x..x.X..x..x.", 0.3)));
    s.clip(t, ANTHEM_2, 8.0, "Held", 8.0, pad(TUNE, 64, 0.6).up(IN_B_FLAT));
    s.clip(t, UPSTAIRS, STAIRS, "Seven", STAIRS, stairs(stabs(FLIGHT, 60, "X.....x...x...", 0.7), UP));
    s.clip(t, UPSTAIRS + STAIRS, 1.0, "Stop", 1.0, stabs(&[("Ab7sus4", 4.0)], 62, "X", 0.75));
    s.clip(t, SAME + 1.0, 1.0, "Opening", 1.0, pad(&[("B13", 4.0)], 60, 0.6));
    s.clip(t, BOTH, 8.0, "Walls of light", 8.0, stabs(TUNE, 62, push, 0.9).up(IN_E));
    s.clip(t, CLIMB, 10.0, "Walls of light", 10.0, stabs(TUNE_LONG, 62, "X.....x.X.....x.", 0.9).up(IN_E));
    s.clip(t, TAG_AT, 3.5, "Curtain", 3.5, pad(TAG, 64, 0.8));
    let d = s.instrument(t);
    s.automate(t, d, "cutoff", &[(WIDE, 3400.0), (SOLO, 3400.0), (SOLO + 0.1, 1900.0), (SOLO + 7.0, 2400.0), (ANTHEM_2, 2600.0), (UPSTAIRS, 1500.0), (UPSTAIRS + STAIRS, 4500.0), (SAME + 1.0, 500.0), (BOTH, 4500.0), (BOTH + 1.0, 3300.0), (CLIMB, 3300.0), (TAG_AT, 4800.0)]);
    let duck = s.fx(t, "duck", "Follow the kick track");
    s.set(duck, &[("depth", 0.4), ("release", 0.12)]);
    s.sidechain(duck, kick);
    s.route(t, to.world);
    s.send(t, to.hall, -20.0);
}

// ---- the orchestra ------------------------------------------------------------------------

fn strings(s: &mut Composer, to: &Buses) {
    let long = s.synth("Strings", "ensemble.strings", "velvet curtain", 0.78);
    s.tweak(long, &[("attack", 0.09), ("release", 0.35), ("hall", 0.2), ("players", 0.8), ("width", 0.8)]);
    // They were outside all along: one low chord under the last held note.
    s.clip(long, ZOOM, 2.0, "Something out there", 2.0, pad(ZOOM_OUT, 58, 0.7).swell(0.25, 1.0).hush(7.4, 8.0));
    s.clip(long, WIDE + 4.0, 4.0, "A line on the horizon", 4.0, against_anthem().cut(16.0, 32.0).with(against_anthem().cut(16.0, 32.0).up(-12).vel(0.8)));
    s.clip(long, ANTHEM_2, 8.0, "Against the anthem", 8.0, against_anthem().up(IN_B_FLAT).with(against_anthem().up(IN_B_FLAT - 12).vel(0.8)));
    s.clip(long, LULLABY_2, 8.0, "Moonlight", 8.0, pad(TENDER, 60, 0.4));
    s.clip(long, SAME, 2.0, "The floor moves", 2.0, pad(SAME_NOTE, 62, 0.6).swell(0.5, 1.0));
    s.clip(long, BOTH, 8.0, "Sky", 8.0, against_anthem().up(IN_E).with(pad(TUNE, 62, 0.5).up(IN_E)));
    s.clip(long, CLIMB, 10.0, "The tune, everybody", 10.0, tune_long().up(IN_E).breathe().with(tune_long().up(IN_E - 12).breathe()));
    s.clip(long, TAG_AT, 3.5, "Curtain", 3.5, pad(TAG, 67, 0.9));
    s.send(long, to.hall, -10.0);
    s.route(long, to.world);

    let short = s.synth("Short bows", "ensemble.strings", "sharp corners", 0.82);
    let run: &[usize] = &[0, 1, 2, 3, 2, 1, 2, 3, 4, 3, 2, 1, 2, 3, 2, 1];
    s.clip(short, WIDE, 8.0, "Running along", 8.0, broken(TUNE, 60, 0.25, run));
    s.clip(short, UPSTAIRS, STAIRS, "Running upstairs", STAIRS, stairs(broken(FLIGHT, 60, 0.25, &[0, 1, 2, 3, 4, 3, 2, 1, 2, 3, 4, 5, 4, 3]), UP));
    s.clip(short, BOTH, 8.0, "Running along", 8.0, broken(TUNE, 62, 0.25, run).up(IN_E));
    s.send(short, to.hall, -13.0);
    s.route(short, to.world);

    let solo = s.synth("One violin", "bowed", "", 0.86);
    s.tweak(solo, &[("instrument", 1.0)]);
    s.clip(solo, LULLABY_2, 4.0, "The tune, awake", 4.0, tender().cut(0.0, 16.0).vel(0.85).breathe());
    s.clip(solo, LULLABY_2 + 4.0, 4.0, "Above it", 4.0, mel("db5:4 | c5:2 a4:2 | bb4:2 gb4:2 | db5:2 c5:2").vel(0.6));
    s.send(solo, to.hall, -7.0);
    s.route(solo, to.world);
}

fn brass(s: &mut Composer, to: &Buses) {
    let horns = s.synth("Horns", "horns", "hunting call", 0.12);
    s.track(horns).instrument.as_mut().expect("just made").voice = VoiceMode::poly(6);
    s.tweak(horns, &[("players", 1.0), ("width", 0.6), ("vibrato", 0.05), ("scoop", 0.15), ("attack", 0.035)]);
    s.clip(horns, WIDE, 8.0, "Calls", 8.0, stabs(TUNE, 57, "................ ..........X.x.X.", 0.45));
    s.clip(horns, ANTHEM_2, 8.0, "The anthem", 8.0, anthem().up(IN_B_FLAT - 12).with(anthem().up(IN_B_FLAT)).breathe());
    s.clip(horns, LULLABY_2 + 6.0, 4.0, "Far hills", 4.0, mel("db4:2 gb3:2 | ab3:4 | gb3:4 | a3:4").vel(0.5).swell(0.8, 1.6));
    s.clip(horns, BOTH, 8.0, "The anthem, under the tune", 8.0, anthem().up(IN_E - 12).breathe());
    s.clip(horns, CLIMB, 10.0, "The anthem, climbing on", 10.0, anthem_long().up(IN_E - 12).breathe());
    s.clip(horns, TAG_AT, 3.5, "Curtain call", 3.5, tag().up(-12).breathe());

    let trumpets = s.synth("Trumpets", "horns", "polished chrome", 0.15);
    let answer = "................ ..........X.x.X.";
    s.clip(trumpets, SOLO, 8.0, "Shouts", 8.0, stop(SOLO, stabs(TUNE_OUT, 64, "X..x............ ..........X.x.X.", 0.35)));
    s.clip(trumpets, UPSTAIRS, STAIRS, "Seven", STAIRS, stairs(stabs(FLIGHT, 60, "X.....X...x...", 0.4), UP));
    s.clip(trumpets, UPSTAIRS + STAIRS, 1.0, "Stop", 1.0, stabs(&[("Ab7sus4", 4.0)], 64, "X", 0.75));
    s.clip(trumpets, BOTH, 8.0, "Shouts", 8.0, stabs(TUNE, 62, answer, 0.4).up(IN_E));
    s.clip(trumpets, CLIMB, 10.0, "The anthem, on top", 10.0, anthem_long().up(IN_E).breathe());
    s.clip(trumpets, TAG_AT, 3.5, "Curtain call", 3.5, tag().breathe());
    for t in [horns, trumpets] {
        s.send(t, to.hall, -10.0);
        s.route(t, to.world);
    }
}

/// Choir, piano, hits.
fn colours(s: &mut Composer, to: &Buses) {
    let choir = s.synth("Choir", "sampler.choir", "cathedral", 0.75);
    s.tweak(choir, &[("hall", 0.2)]);
    s.clip(choir, WIDE + 4.0, 4.0, "Oo", 4.0, pad(TUNE, 64, 0.5).cut(16.0, 32.0));
    s.clip(choir, ANTHEM_2, 8.0, "Ah", 8.0, pad(TUNE, 66, 0.75).up(IN_B_FLAT));
    s.clip(choir, SAME, 2.0, "Oo to ah", 2.0, pad(SAME_NOTE, 65, 0.8).swell(0.3, 1.0));
    s.clip(choir, CLIMB, 10.0, "Ah", 10.0, pad(TUNE_LONG, 66, 0.85).up(IN_E));
    s.clip(choir, TAG_AT, 3.5, "Curtain", 3.5, pad(TAG, 68, 0.95));
    let eq = s.fx(choir, "eq", "");
    s.set(eq, &[("low cut", 200.0), ("freq 2", 450.0), ("gain 2", -2.0)]);

    let piano = s.synth("Piano", "grand", "far balcony", 0.9);
    s.tweak(piano, &[("pedal", 1.0)]);
    let low = bass(TENDER, 41.0, "R...............", 1.0).vel(0.55);
    let box_ = broken(TENDER, 60, 0.5, &[0, 2, 1, 3, 2, 4, 3, 1]).vel(0.62).human(0.012, 0.12, 9);
    s.clip(piano, LULLABY_2, 8.0, "The music box, full size", 8.0, low.with(box_));
    s.clip(piano, SAME, 1.0, "And waits", 1.0, stabs(&[("Ab7", 4.0)], 60, "x", 3.9).vel(0.6).strum(0.06));

    let hits = s.synth("Orchestra hit", "sampler.hits", "curtain", 0.95);
    s.tweak(hits, &[("hall", 0.15)]);
    for (at, k) in [(WIDE, "d1"), (ANTHEM_2, "bb1"), (UPSTAIRS + STAIRS, "ab1"), (BOTH, "e1"), (CLIMB, "e1"), (CLIMB + 6.0, "bb1"), (TAG_AT, "c1"), (TAG_AT + 1.0, "d1"), (TAG_AT + 2.0, "e1")] {
        s.clip(hits, at, 0.5, "Hit", 0.5, vec![innards_song::Note::new(0.0, 1.8, key(k), 0.9)]);
    }
    for (i, k) in ["bb1", "d1", "f#1", "bb1"].into_iter().enumerate() {
        s.clip(hits, UPSTAIRS + 1.75 * i as f64, 0.5, "Next floor", 0.5, vec![innards_song::Note::new(0.0, 1.4, key(k), 0.8)]);
    }
    for (t, hall) in [(choir, -11.0), (piano, -12.0), (hits, -16.0)] {
        s.send(t, to.hall, hall);
        s.route(t, to.world);
    }
}

// ---- transitions ----------------------------------------------------------------------------

fn transitions(s: &mut Composer, to: &Buses) {
    let t = s.audio("Air", 0.57);
    // Keep the reverse crash close until the walls fall.
    let spread = s.fx(t, "utility", "");
    s.automate(t, spread, "width", &[(ZOOM - 0.5, 1.0), (ZOOM, 0.42), (WIDE - 0.125, 0.42), (WIDE, 1.0)]);
    // Placed by seconds, whatever the tempo does.
    let map = s.p.tempo_map();
    let sec = |bar: f64| map.seconds(beats(bar * 4.0) as f64);
    let bar_at = |seconds: f64| map.tick(seconds) / beats(4.0) as f64;
    let mut place = |from: f64, seconds: f64, sample: &str, gain: f32| {
        s.sample(t, bar_at(from), bar_at(from + seconds) - bar_at(from), sample, gain);
    };
    let mut into = |bar: f64, seconds: f64, sample: &str, gain: f32| place(sec(bar) - seconds, seconds, sample, gain);
    // Both stop short: for half a beat there is only the held note.
    into(WIDE - 0.125, 2.0, "factory/fx/riser tone 2s", -15.0);
    into(WIDE - 0.125, 3.2, "factory/fx/reverse crash long", -6.0);
    into(ANTHEM_2, 1.9, "factory/fx/reverse crash", -10.0);
    into(BOTH, 4.0, "factory/fx/riser air 4s", -16.0);
    into(BOTH, 3.2, "factory/fx/reverse crash long", -8.0);
    into(CLIMB, 1.9, "factory/fx/reverse crash", -10.0);
    into(TAG_AT, 1.9, "factory/fx/reverse crash", -10.0);
    place(sec(WIDE), 2.7, "factory/fx/impact wide", -7.0);
    place(sec(WIDE), 1.5, "factory/fx/sub drop", -12.0);
    place(sec(UPSTAIRS + STAIRS), 2.9, "factory/fx/downer air", -16.0);
    place(sec(BOTH), 2.7, "factory/fx/impact wide", -7.0);
    place(sec(TAG_AT + 2.0), 2.7, "factory/fx/impact wide", -9.0);
    s.route(t, to.world);
}

// ---- mix --------------------------------------------------------------------------------------

/// The faders, in one place: (track, dB, pan).
fn levels(s: &mut Composer, to: &Buses) {
    let find = |s: &Composer, name: &str| s.p.tracks.iter().find(|t| t.name == name).expect("track exists").id;
    for (name, gain, pan) in [
        ("Pulse one", 0.0, 0.0),
        ("Pulse two", -5.0, 0.0),
        ("Triangle", -1.0, 0.0),
        ("Noise", 0.0, 0.0),
        ("Crushed drum", 4.5, 0.0),
        ("Kick", 0.0, 0.0),
        ("Snare", 6.5, 0.0),
        ("Cymbals", -4.0, 0.0),
        ("Crashes", -5.0, 0.0),
        ("Toms", -1.5, 0.0),
        ("Bass", -2.0, 0.0),
        ("Wide saws", -4.5, 0.0),
        ("Strings", -4.0, 0.0),
        ("Short bows", -3.0, 0.0),
        ("One violin", -3.0, -0.1),
        ("Horns", -3.0, 0.15),
        ("Trumpets", -6.0, -0.15),
        ("Choir", -5.0, 0.0),
        ("Piano", -4.5, 0.0),
        ("Orchestra hit", -5.0, 0.0),
        ("Air", 0.0, 0.0),
    ] {
        let id = find(s, name);
        s.mix(id, gain, pan);
    }
    let id = find(s, "Pulse one");
    ride(s, id, Target::Gain, &[(QUESTION, -3.0), (TUNE_1, 0.0), (LULLABY_1, -4.0), (WIDE, 1.0), (LULLABY_2, -3.0), (BOTH, 1.0), (ALONE, -4.0)]);
    let id = find(s, "Pulse two");
    ride(s, id, Target::Gain, &[(QUESTION, 0.0), (LULLABY_1, -3.0), (ZOOM, -1.0), (WIDE, -4.5), (LULLABY_2, -6.0), (BOTH, -4.0), (CLIMB, -5.0)]);
    let id = find(s, "Triangle");
    ride(s, id, Target::Gain, &[(QUESTION, -3.0), (LULLABY_1, -9.0), (ZOOM, -5.0), (SOLO, -7.0), (BOTH, -7.0)]);
    let id = find(s, "Horns");
    ride(s, id, Target::Gain, &[(WIDE, -9.0), (ANTHEM_2, -3.0), (LULLABY_2, -8.0), (BOTH, -3.0)]);
    let id = find(s, "Bass");
    ride(s, id, Target::Gain, &[(WIDE, -2.0), (LULLABY_2, -7.0), (SAME, -4.0), (BOTH, -1.0)]);
    // The box is a small thing in a quiet room.
    ride(s, to.cartridge, Target::Gain, &[(QUESTION, -12.0), (WIDE, -3.0), (LULLABY_2, -5.0), (BOTH, -3.0), (ALONE, -9.0)]);
    ride(s, to.world, Target::Gain, &[(QUESTION, -3.0), (LULLABY_2, -7.0), (SAME, -5.5), (BOTH, -3.0)]);
}

/// What the cartridge plays through, and how it stops being one.
fn cartridge(s: &mut Composer, to: &Buses) {
    let c = to.cartridge;
    let bits = s.fx(c, "lofi", "Pocket toy");
    s.set(bits, &[("jitter", 0.0), ("compand", 0.2), ("clean in", 0.6), ("smooth out", 0.5)]);
    s.automate(c, bits, "bits", &[(QUESTION, 5.0), (LULLABY_1, 5.0), (ZOOM, 6.0), (WIDE, 12.0), (PLUG, 12.0), (PLUG + 1.0, 4.0)]);
    s.automate(c, bits, "rate", &[(QUESTION, 13_000.0), (ZOOM, 13_000.0), (WIDE, 36_000.0), (PLUG, 36_000.0), (PLUG + 1.0, 11_000.0)]);
    s.automate(c, bits, "mix", &[(QUESTION, 1.0), (ZOOM + 1.0, 1.0), (WIDE, 0.0), (PLUG, 0.0), (PLUG + 0.8, 1.0)]);
    let speaker = s.fx(c, "eq", "");
    s.set(speaker, &[("freq 3", 1100.0), ("freq 4", 3600.0)]);
    s.automate(c, speaker, "low cut", &[(QUESTION, 160.0), (TUNE_1, 90.0), (ZOOM, 90.0), (WIDE, 45.0), (PLUG, 45.0), (PLUG + 1.0, 220.0)]);
    s.automate(c, speaker, "high cut", &[(QUESTION, 3500.0), (TUNE_1, 6500.0), (LULLABY_1, 5000.0), (ZOOM, 5000.0), (WIDE, 12_000.0), (PLUG, 12_000.0), (PLUG + 1.0, 3500.0)]);
    s.automate(c, speaker, "gain 4", &[(ZOOM, 0.0), (WIDE, -3.0), (PLUG, -3.0), (PLUG + 1.0, 0.0)]);
    let walls = s.fx(c, "utility", "");
    s.automate(c, walls, "width", &[(QUESTION, 0.0), (ZOOM, 0.0), (WIDE, 1.3), (PLUG, 1.3), (PLUG + 1.0, 0.0)]);
    s.send(c, to.hall, -60.0);
    s.send(c, to.echo, -60.0);
    // A little air leaks in while the first lullaby ends.
    s.lane(c, Target::Send(0), &[(LULLABY_1 + 3.0, -60.0), (LULLABY_1 + 6.0, -24.0), (ZOOM + 1.9, -8.0), (WIDE, -16.0), (UPSTAIRS + STAIRS, -10.0), (LULLABY_2, -9.0), (SAME + 1.9, -9.0), (BOTH, -17.0), (PLUG, -17.0), (PLUG + 0.7, -60.0)]);
    s.lane(c, Target::Send(1), &[(ZOOM, -60.0), (ZOOM + 1.9, -12.0), (WIDE, -14.0), (SOLO, -12.0), (LULLABY_2, -10.0), (BOTH, -15.0), (PLUG, -15.0), (PLUG + 0.5, -60.0)]);
}

fn returns(s: &mut Composer, to: &Buses) {
    cartridge(s, to);
    let glue = s.fx(to.drums, "glue", "Drum room");
    s.set(glue, &[("mix", 0.7)]);
    s.fx(to.drums, "clip", "Round shoulders");
    s.mix(to.drums, 2.5, 0.0);
    s.route(to.drums, to.world);
    s.route(to.hall, to.world);

    // Everything that isn't the cartridge ends when somebody pulls the plug.
    let plug = s.fx(to.world, "stutter", "Hands only");
    s.set(plug, &[("stop time", 5.0)]);
    switch(s, to.world, plug, "stop", &[(QUESTION, 0.0), (PLUG, 1.0)]);

    let shine = s.fx(to.world, "eq", "");
    s.set(shine, &[("freq 2", 330.0), ("gain 2", -1.5), ("high gain", 2.5)]);

    let hall = s.fx(to.hall, "hall", "Front row");
    s.set(hall, &[("mix", 1.0), ("decay", 2.0), ("low cut", 220.0), ("high cut", 8500.0)]);
    let echo = s.fx(to.echo, "echo", "Dotted ping-pong");
    s.set(echo, &[("mix", 1.0), ("feedback", 0.35), ("low cut", 350.0), ("high cut", 4500.0), ("clean jumps", 1.0)]);

    let end = s.fx(MASTER, "master", "Gentle finish");
    s.set(end, &[("glue", 0.3), ("density", 0.12), ("air", 1.0), ("loudness", 9.0)]);
}
