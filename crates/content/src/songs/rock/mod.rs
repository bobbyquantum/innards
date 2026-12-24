//! Miles of Humming Wire: loud guitars, a long quiet, and louder guitars.
//!
//! `score` is what is played, `hands` is how, `workbench` is what was done to
//! the amplifiers. This file puts the band in a room and rides the faders.

mod hands;
mod score;
mod workbench;

use innards_engine::VoiceMode;
use innards_song::{MASTER, Point, Project, Target, TempoPoint, TrackKind, beats};

use super::Song;
use crate::Composer;
use crate::compose::{Notes, Shape, mel};
use hands::*;
use score::*;

pub const SONG: Song = Song {
    id: "rock",
    title: "Miles of Humming Wire",
    style: "Desert rock",
    blurb: "Five simulated amplifiers, and one of them has been under the soldering iron: open Guitar left, then its preamp, and starve the valves yourself.",
    hue: 0.07,
    build,
};

// ---- form, in bars ------------------------------------------------------------------

const HUM: f64 = 0.0;
const WIRE: f64 = 2.0;
const RIFF_1: f64 = 9.0;
const ROAD: f64 = 16.0;
const HOOK: f64 = 24.0;
const RIFF_2: f64 = 32.0;
const SOLO: f64 = 39.0;
const QUIET: f64 = 47.0;
const CLIMB: f64 = 59.0;
const SLOW_RIFF: f64 = 67.0;
const EVERYONE: f64 = 81.0;
const LAST: f64 = 95.0;
/// The last chord; the riff is three and a half bars long.
const RING: f64 = 98.5;
const END: f64 = 103.0;

struct Band {
    hum: u64,
    kick: u64,
    skins: u64,
    metal: u64,
    shaker: u64,
    bass: u64,
    left: u64,
    right: u64,
    clean: u64,
    lead: u64,
    second: u64,
    bow: u64,
    air: u64,
    /// Amplifiers that several guitars share.
    clean_amp: u64,
    lead_amp: u64,
    guitars: u64,
    crowd: u64,
    gear: Gear,
}

/// Devices that are turned during the song.
struct Gear {
    left_amp: u64,
    right_amp: u64,
    clean_combo: u64,
    lead_stack: u64,
    wah: u64,
    boost: u64,
    phaser: u64,
    bass_amp: u64,
}

fn build() -> Project {
    let mut s = Composer::new("Miles of Humming Wire", BPM, "D", "dorian");
    s.p.notes = "One bar, four accents, each closer to the next: D, C, B, A. Three muted strokes, two, one, none.\n\n\
        The riff has fourteen accents in fourteen beats. In the finale each of them becomes a bar with a chord on it, \
        while the guitars go on playing the riff's rhythm at full speed.\n\n\
        Worth opening: the preamp of “Guitar left”. C1 is three times its old size (more low D into the second valve), \
        Rk2 went from 1.8 to 5.6 kΩ (V2 idles nearly shut and barks), and both valves drink from one supply through \
        the new knob “starve”. The last chord dies because somebody turns it.\n\n\
        “Lead” is a string that hears its own loudspeaker: raise “howl” and hold a note. “Power line” is a mains \
        transformer, four diodes and a tired capacitor."
        .into();
    for (at, name) in [
        (HUM, "Hum"),
        (WIRE, "Wire"),
        (RIFF_1, "Riff"),
        (ROAD, "Road"),
        (HOOK, "Tune"),
        (RIFF_2, "Riff again"),
        (SOLO, "Solo"),
        (QUIET, "Engine off"),
        (CLIMB, "Climb"),
        (SLOW_RIFF, "The riff, slowly"),
        (EVERYONE, "Everyone"),
        (LAST, "Last riff"),
        (RING, "Power cut"),
    ] {
        s.marker(at, name);
    }
    // Loud makes them run, quiet makes them wait.
    for (bar, bpm) in [
        (HUM, 112.0), (RIFF_1, 116.0), (HOOK, 117.0), (RIFF_2, 116.0), (SOLO, 118.0), (QUIET, 104.0), (QUIET + 4.0, 102.0),
        (CLIMB, 104.0), (CLIMB + 2.0, 107.0), (CLIMB + 4.0, 111.0), (CLIMB + 6.0, 114.0), (CLIMB + 7.5, 108.0),
        (SLOW_RIFF, 114.0), (EVERYONE, 118.0), (LAST, 119.0), (RING, 100.0),
    ] {
        let tick = beats(bar * 4.0);
        s.p.tempo.retain(|t| t.tick != tick);
        s.p.tempo.push(TempoPoint::new(tick, bpm));
    }
    let b = stage(&mut s);
    drums(&mut s, &b);
    low_end(&mut s, &b);
    wall(&mut s, &b);
    clean(&mut s, &b);
    voices(&mut s, &b);
    turn_knobs(&mut s, &b);
    ride_the_faders(&mut s, &b);
    s.finish()
}

fn put(s: &mut Composer, track: u64, at: f64, bars: f64, name: &str, notes: Notes, who: &Player) {
    // Every place in the song is another take.
    let mut notes = who.play(notes, (at * 4.0) as u64);
    // Who pushes the first beat would fall out of the clip.
    let len = beats(bars * 4.0);
    notes.iter_mut().for_each(|n| n.start = n.start.min(len - 1));
    s.clip(track, at, bars, name, bars, notes);
}

// ---- drums and bass --------------------------------------------------------------------

fn drums(s: &mut Composer, b: &Band) {
    let mut part = |at: f64, bars: f64, name: &str, beat: Notes| {
        let p = split(beat);
        for (track, notes, who) in [(b.kick, p.kick, &KICK), (b.skins, p.skins, &SNARE), (b.metal, p.metal, &CYMBALS)] {
            if !notes.is_empty() {
                put(s, track, at, bars, name, notes, who);
            }
        }
    };
    let crash = |n: Notes| n.with(tab(&[(CRASH, "X")]));
    let heartbeat = tab(&[(K, "x.....x....x..x. x.....x....x..x. x.....x....x..x. x..x..X."), (PEDAL, "....x.......x... ....x.......x... ....x.......x... ....x...")]);
    part(WIRE + 3.5, 3.5, "Foot", heartbeat.vel(0.6).with(tab(&[(S, "..-xxxXX")]).at(12.0)));
    part(RIFF_1, 3.5, "Riff", crash(riff_beat(false, OPEN)));
    part(RIFF_1 + 3.5, 3.5, "Riff, round the toms", crash(riff_beat(true, OPEN)));
    part(ROAD, 8.0, "Road", crash(road_beat()));
    part(HOOK, 8.0, "Tune", hook_beat());
    part(RIFF_2, 3.5, "Riff on the crash", crash(riff_beat(false, CRASH2)));
    part(RIFF_2 + 3.5, 3.5, "Riff, round the toms", crash(riff_beat(true, CRASH2)));
    part(SOLO, 8.0, "Bell", solo_beat());
    part(QUIET, 12.0, "Heart", tab(&[(CRASH, "x")]).vel(0.6).with(quiet_beat().vel(0.55)));
    part(CLIMB, 8.0, "Toms", climb_beat());
    part(SLOW_RIFF, 14.0, "Half time", wide_beat());
    part(EVERYONE, 14.0, "Full time", tall_beat());
    part(LAST, 3.5, "Riff on the crash", crash(riff_beat(false, CRASH2)));
    let end = tab(&[(K, "X"), (S, "X"), (CRASH, "X"), (CRASH2, "X")]);
    let roll = tab(&[(RIDE, "..-.-.-.---.-.--.-.-..-...-")]).vel(0.7);
    part(RING, 2.5, "The last one", end.with(roll));

    let shake = tab(&[(54, "x.-.X.-.x.-.X.-o")]);
    for at in [HOOK, EVERYONE] {
        let bars = if at == HOOK { 8 } else { 14 };
        put(s, b.shaker, at, bars as f64, "Two and four", shake.clone().times(bars, 4.0), &SNARE);
    }

    for (at, long, db) in [(RIFF_1, false, 0.0), (HOOK, false, -3.0), (QUIET + 4.0, true, -10.0), (SLOW_RIFF, true, -2.0), (EVERYONE, false, 0.0)] {
        let (bars, name) = if long { (1.55, "factory/fx/reverse crash long") } else { (0.9, "factory/fx/reverse crash") };
        s.sample(b.air, at - bars, bars, name, db);
    }
}

fn low_end(s: &mut Composer, b: &Band) {
    let hum = |s: &mut Composer, at: f64, bars: f64, name: &str| {
        s.clip(b.hum, at, bars, name, bars, mel("d2:1").gate(bars * 4.0 - 0.3));
    };
    hum(s, HUM, RIFF_1, "Switch on");
    hum(s, QUIET, CLIMB - QUIET, "Still on");
    hum(s, LAST + 3.0, END - LAST - 3.3, "Switch off");

    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.bass, at, bars, name, n, &BASS);
    let low_riff = |end| riff(&[0], &[26], -12, end);
    part(WIRE + 3.5, 3.5, "One note", mel("d1:4 | d1:4 | d1:4 | a#0:1 c1:1").with(mel(".:3.5 d2:.5? | .:3.5 d2:.5? | .:3.5 a1:.5?")));
    part(RIFF_1, 3.5, "Riff", low_riff(End::Turn));
    part(RIFF_1 + 3.5, 3.5, "Riff, hole", low_riff(End::Hole));
    part(ROAD, 8.0, "Road", bass(score::ROAD, &["R_.r..R_.rr.O.5.", "R_.r..R_.r.oR.r.", "R_.r..R_.rr.O.5.", "R_.r..R_r.r.5.o."]));
    part(HOOK, 8.0, "Tune", bass(score::HOOK, &["R___r.R_r.R_r.5.", "R___r.R_r.R_o.r."]).with(mel(".:30.5 c2:.25 a1 g1 e1 d1 c1")));
    part(RIFF_2, 3.5, "Riff", low_riff(End::Turn));
    part(RIFF_2 + 3.5, 3.5, "Riff, hole", low_riff(End::Hole));
    part(SOLO, 8.0, "Solo", bass(SOLO_ROAD, &["R_.rr.R_.r.R.rO.", "R_.rr.R_.r.R.or."]));
    part(QUIET + 4.0, 8.0, "Long notes", mel("a#0:3.5 f1:.5 | a0:4 | b0:3.5 d1:.5 | d1:4 | a#0:3.5 f1:.5 | a0:4 | c1:4 | a0:4").vel(0.75));
    part(CLIMB, 7.5, "Climb", bass(score::CLIMB, &["R.r.r.r.r.r.r.r."]).cut(0.0, 29.0).swell(0.55, 1.0).with(mel(".:29 a0:1!")));
    part(SLOW_RIFF, 14.0, "The riff, slowly", bass(FINALE, &["R____.R____R_.R_", "R____.R____R_.O_"]));
    part(EVERYONE, 14.0, "Both riffs", bass(FINALE, &["R_.rrrR_.rrR_rR_", "R_.rrrR_.rrR_rO_"]));
    part(LAST, 3.5, "Riff", low_riff(End::Turn));
    part(RING, 3.0, "The last one", mel("d1:11!"));
}

/// Chords of the solo: the road without its colours.
const SOLO_ROAD: Chart = &[("D5", 4.0), ("D5", 4.0), ("Bb", 4.0), ("C", 4.0), ("D5", 4.0), ("D5", 4.0), ("G/B", 4.0), ("Bb", 2.0), ("C", 2.0)];

// ---- the two loud guitars ----------------------------------------------------------------

fn wall(s: &mut Composer, b: &Band) {
    let wide: &[i32] = &[0, 7, 12];
    let mut left = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.left, at, bars, name, n, &LEFT);
    left(RIFF_1, 3.5, "Riff", riff(wide, &[38], 0, End::Turn));
    left(RIFF_1 + 3.5, 3.5, "Riff, hole", riff(wide, &[38], 0, End::Hole));
    left(ROAD, 8.0, "Sparks", strum(score::ROAD, &["................", "........m.mm..m.", "................", "..........m.m.mm"], power));
    let tune = ["X_....x...X.x.x.", "X.....x...X.o.x.", "X.....x...X.x.x.", "X.....x...X.x.xo"].map(|b| b.replace('_', "."));
    let tune: Vec<&str> = tune.iter().map(String::as_str).collect();
    left(HOOK, 8.0, "Open chords", strum(score::HOOK, &tune, |c| grip(c).to_vec()));
    left(RIFF_2, 3.5, "Riff", riff(wide, &[38], 0, End::Turn));
    left(RIFF_2 + 3.5, 3.5, "Riff, hole", riff(wide, &[38], 0, End::Hole));
    left(SOLO, 8.0, "Chugs", strum(SOLO_ROAD, &["X..mmmx..mmx.mx.", "X..mmmx../......"], power));
    left(CLIMB, 7.5, "Climb", strum(score::CLIMB, &["o.mmm.o.mmo.m.o."], power).swell(0.55, 1.0).cut(0.0, 28.0).with(strum(&[("A7", 2.0)], &["X..............."], power).at(28.0)));
    left(SLOW_RIFF, 14.0, "Open chords", strum(FINALE, &["X.....X....X..X.", "X.....X....X..xo"], |c| grip(c).to_vec()));
    left(EVERYONE, 14.0, "Open chords", strum(FINALE, &["X.o.o.X.o..X.oX.", "X.o.o.X.o..X.oXx"], |c| grip(c).to_vec()));
    left(LAST, 3.5, "Riff", riff(wide, &[38], 0, End::Turn));
    left(RING, 3.75, "D major", grip("D").iter().flat_map(|k| vec![innards_song::Note::new(0.0, 15.0, *k, 0.97)]).collect::<Notes>());

    let mut right = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.right, at, bars, name, n, &RIGHT);
    let tight: &[i32] = &[0, 7];
    right(RIFF_1, 3.5, "Riff", riff(tight, &[38], 0, End::Turn));
    right(RIFF_1 + 3.5, 3.5, "Riff, hole", riff(tight, &[38], 0, End::Hole));
    right(ROAD + 4.0, 4.0, "Chugs", strum(&[("D5", 8.0), ("G", 4.0), ("Bb", 2.0), ("C", 2.0)], &["m.mm.m.mm.m.mm.m"], power));
    right(HOOK, 8.0, "Fifths", strum(score::HOOK, &["X.....X...X.mmm.", "X.....X...X.m.X."], power));
    right(RIFF_2, 3.5, "Riff", riff(tight, &[38], 0, End::Turn));
    right(RIFF_2 + 3.5, 3.5, "Riff, hole", riff(tight, &[38], 0, End::Hole));
    right(SOLO, 8.0, "Chugs", strum(SOLO_ROAD, &["X..mmmX..mmX.mX.", "X..mmmX..mmX.mX."], power));
    right(CLIMB + 4.0, 3.5, "Climb", strum(&score::CLIMB[4..], &["m.mmmmm.mmmmmmmm"], power).cut(0.0, 12.0).with(strum(&[("A7", 2.0)], &["X..............."], power).at(12.0)));
    right(SLOW_RIFF, 14.0, "Riff on one chord", strum(FINALE, &["X..mmmX..mmX.mX."], power));
    right(EVERYONE, 14.0, "Riff on one chord", strum(FINALE, &["X..mmmX..mmX.mX."], power));
    right(LAST, 3.5, "Riff", riff(tight, &[38], 0, End::Turn));
    right(RING, 3.75, "D", power("D").iter().map(|k| innards_song::Note::new(0.0, 14.0, *k, 0.97)).collect());

    palm(s, b.left, 0.68);
    palm(s, b.right, 0.74);
}

// ---- clean guitar --------------------------------------------------------------------------

fn clean(s: &mut Composer, b: &Band) {
    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.clean, at, bars, name, n, &CLEAN);
    // The riff as somebody finds it, on one string over a droning D.
    let found = |end| riff(&[0, 12], &[50], 0, end);
    part(WIRE, 3.5, "Finding it", found(End::Turn).vel(0.7));
    part(WIRE + 3.5, 3.5, "Got it", found(End::Turn).vel(0.8));
    part(ROAD, 8.0, "Wires going by", pick(score::ROAD, &[0, 2, 4, 1, 3, 4, 2, 3]).gate(1.2));
    part(HOOK, 8.0, "High wires", pick(score::HOOK, &[2, 3, 4, 3, 2, 4, 3, 2]).up(12).vel(0.8));
    part(QUIET, 12.0, "Engine off", pick(score::QUIET, &[0, 2, 4, 1, 3, 2, 4, 3]).gate(1.6).vel(0.9));
    part(CLIMB, 7.0, "Going up", pick(score::CLIMB, &[0, 2, 3, 1, 2, 3, 1, 3]).up(12).swell(0.8, 1.2).cut(0.0, 28.0));

    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.second, at, bars, name, n, &CLEAN);
    part(EVERYONE, 14.0, "Below the tune", harmony());
}

// ---- lead ---------------------------------------------------------------------------------------

fn voices(s: &mut Composer, b: &Band) {
    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.lead, at, bars, name, n, &LEAD);
    part(ROAD, 8.0, "A low voice", road());
    part(HOOK, 8.0, "The tune", hook());
    part(RIFF_2, 7.0, "Answers", mel(
        ".:4 | .:2 a4:.25 c5 d5:.5 f5:1! | _:1 d5:1 c5:.5 a4:1.5 | .:2 |
         .:3 c5:.25 d5 f5:.5 | g5:3! f5:.5 d5:.5 | a5:4! | _:1",
    ));
    part(SOLO, 8.0, "Solo", score::solo());
    // The howl settles an octave above the string. Any higher and it is no
    // longer a guitar that sings but a whistle that hurts.
    part(QUIET, 4.0, "Feedback", mel("d5:14!"));
    part(QUIET + 4.0, 8.0, "The tune, whispered", whisper().vel(0.62));
    part(CLIMB + 7.0, 1.0, "Hold your breath", mel("c#5:2.4! .:.6 d5:.5 e5:.5"));
    part(SLOW_RIFF, 14.0, "The tune, in the sun", anthem().up(-12));
    part(EVERYONE, 14.0, "The tune, on the roof", anthem());
    part(LAST, 3.5, "Feedback", mel("d5:12! a#4:1 c5:1"));
    part(RING, 3.75, "The last wire", mel("f#4:14.6!"));
    // Nobody told them to, but by now everybody knows it.
    let mut oh = anthem().up(-12);
    oh.iter_mut().for_each(|n| n.lyric = "oh".into());
    put(s, b.crowd, EVERYONE, 14.0, "Oh", oh.gate(0.96), &LEAD);
    sing(s, b.lead, 2.0);
    sing(s, b.second, 1.0);

    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.bow, at, bars, name, n, &LEAD);
    part(QUIET, 12.0, "Mist", mist().gate(0.98));
    part(CLIMB, 7.0, "Rising", rising().cut(0.0, 28.0).swell(0.7, 1.2));
}

// ---- knobs -------------------------------------------------------------------------------------

/// Automation that jumps instead of gliding.
fn steps(s: &mut Composer, track: u64, device: u64, knob: &str, points: &[(f64, f32)]) {
    let lane = s.track(track).lane_mut(Target::Param { device, name: knob.into() });
    for (at, value) in points {
        lane.insert(Point { hold: true, ..Point::new(at * 4.0, *value) });
    }
}

fn turn_knobs(s: &mut Composer, b: &Band) {
    let g = &b.gear;
    // Guitar left: somebody turns the amp up between the sections, and at the
    // end somebody takes its supply away.
    s.automate(b.left, g.left_amp, "gain", &[
        (0.0, 5.2), (ROAD - 0.1, 5.2), (ROAD, 3.6), (HOOK - 0.1, 3.6), (HOOK, 4.8), (RIFF_2, 5.6), (CLIMB, 2.5), (CLIMB + 7.0, 6.0),
        (SLOW_RIFF, 5.0), (EVERYONE, 5.6), (LAST, 6.2),
    ]);
    s.automate(b.left, g.left_amp, "starve", &[(0.0, 0.0), (RING + 0.6, 0.0), (RING + 1.6, 6.5), (RING + 3.2, 10.0)]);
    s.automate(b.right, g.right_amp, "gain", &[(0.0, 4.6), (CLIMB + 3.9, 4.6), (CLIMB + 4.0, 3.0), (CLIMB + 7.0, 5.0), (LAST, 5.4)]);

    // The clean amplifier: tremolo when the engine is off, and pushed into
    // singing for the second voice at the end.
    s.automate(b.clean_amp, g.clean_combo, "tremolo", &[(0.0, 0.35), (RIFF_1, 0.35), (RIFF_1 + 0.1, 0.0), (QUIET - 0.1, 0.0), (QUIET, 0.55), (CLIMB, 0.5), (CLIMB + 6.0, 0.0)]);
    s.automate(b.clean_amp, g.clean_combo, "gain", &[(0.0, 3.0), (SLOW_RIFF, 3.0), (EVERYONE - 0.1, 8.5)]);
    s.automate(b.clean_amp, g.clean_combo, "reverb", &[(0.0, 0.3), (RIFF_1, 0.3), (ROAD, 0.12), (QUIET - 0.1, 0.12), (QUIET, 0.35), (EVERYONE - 1.0, 0.3), (EVERYONE - 0.1, 0.05)]);
    steps(s, b.clean, g.phaser, "sweep", &[(0.0, 0.25), (ROAD, 0.6), (QUIET, 0.35)]);

    // Lead: a warm voice in the verse, more for the tune, everything later.
    s.automate(b.lead_amp, g.lead_stack, "gain", &[
        (0.0, 3.5), (HOOK - 0.1, 3.5), (HOOK, 7.5), (QUIET + 3.9, 8.0), (QUIET + 4.0, 2.2), (CLIMB, 2.2), (CLIMB + 7.0, 8.0), (SLOW_RIFF, 7.0), (EVERYONE, 8.5),
    ]);
    steps(s, b.lead, g.boost, "blend", &[(0.0, 0.0), (HOOK, 1.0), (QUIET + 4.0, 0.0), (CLIMB + 7.0, 1.0)]);
    // The wah is only switched on for the solo. The foot follows the phrases.
    steps(s, b.lead, g.wah, "mix", &[(0.0, 0.0), (SOLO, 1.0), (QUIET + 1.0, 0.0)]);
    let foot = [
        (0.0, 0.25), (0.19, 0.7), (0.4, 0.3), (0.6, 0.75), (0.8, 0.45), (1.1, 0.3), (1.35, 0.85), (1.8, 0.35),
        (2.0, 0.3), (2.2, 0.65), (2.5, 0.25), (3.0, 0.2), (3.5, 0.85), (3.9, 0.5), (4.0, 0.35), (4.2, 0.85), (4.4, 0.4),
        (4.6, 0.85), (4.9, 0.45), (5.0, 0.3), (5.75, 0.95), (6.0, 0.4), (6.4, 0.95), (6.9, 0.55), (7.0, 0.5), (7.3, 0.8), (7.5, 0.55), (7.8, 1.0), (8.0, 0.75), (9.0, 0.6),
    ];
    s.automate(b.lead, g.wah, "pedal", &foot.map(|(at, v)| (SOLO + at, v)));

    // Held notes step up to the loudspeaker.
    let d = s.instrument(b.lead);
    let howl: Vec<(f64, f32)> = [
        (HOOK + 7.0, HOOK + 7.85, 0.25), (RIFF_2 + 5.5, RIFF_2 + 6.7, 0.3), (QUIET, QUIET + 2.4, 0.6), (CLIMB + 7.0, CLIMB + 7.6, 0.5),
        (SLOW_RIFF + 13.0, SLOW_RIFF + 13.9, 0.2), (EVERYONE + 13.0, EVERYONE + 13.9, 0.3), (LAST, LAST + 2.9, 0.6), (RING + 0.2, RING + 3.6, 0.55),
    ]
    .iter()
    .flat_map(|(from, to, much)| [(from - 0.01, 0.0), (from + 0.12, *much), (*to, *much), (to + 0.02, 0.0)])
    .collect();
    s.automate(b.lead, d, "howl", &[&[(0.0, 0.0)], &howl[..]].concat());

    s.automate(b.bass, g.bass_amp, "gain", &[(0.0, 5.0), (QUIET + 3.9, 6.0), (QUIET + 4.0, 2.5), (CLIMB, 3.0), (CLIMB + 7.0, 7.0), (EVERYONE, 8.0)]);
}

fn ride(s: &mut Composer, track: u64, points: &[(f64, f32)]) {
    let home = s.track(track).strip.gain_db;
    let points: Vec<_> = points.iter().map(|(at, db)| (*at, home + db)).collect();
    s.lane(track, Target::Gain, &points);
}

fn ride_the_faders(s: &mut Composer, b: &Band) {
    ride(s, b.hum, &[(0.0, 0.0), (WIRE, -2.0), (RIFF_1 - 1.0, -6.0), (QUIET, -4.0), (CLIMB, -8.0), (LAST, -10.0), (RING + 1.5, -8.0), (RING + 3.0, 0.0)]);
    ride(s, b.guitars, &[(0.0, 2.5), (ROAD - 0.05, 2.5), (ROAD, -1.0), (HOOK - 0.05, -1.0), (HOOK, -0.5), (RIFF_2 - 0.05, -0.5), (RIFF_2, 2.0), (SOLO, 0.0), (CLIMB, -5.0), (CLIMB + 7.0, 0.0), (EVERYONE, 0.0), (LAST, 1.0)]);
    ride(s, b.lead_amp, &[(0.0, -1.5), (HOOK - 0.05, -1.5), (HOOK, 0.0), (SOLO - 0.05, 0.0), (SOLO, 2.0), (QUIET, 0.0), (QUIET + 2.0, -7.0), (QUIET + 3.9, -14.0), (QUIET + 4.0, -9.5), (CLIMB, -6.0), (CLIMB + 7.0, 0.0), (EVERYONE - 0.1, 1.0), (EVERYONE, 0.0), (EVERYONE + 2.0, 0.0), (EVERYONE + 4.0, 0.77), (RING, 0.0), (RING + 0.6, -3.0), (RING + 3.5, -6.0)]);
    ride(s, b.clean_amp, &[(0.0, -1.0), (WIRE + 3.4, -1.0), (WIRE + 3.5, 2.5), (RIFF_1, 2.5), (ROAD - 0.05, 2.5), (ROAD, 4.5), (HOOK - 0.05, 4.5), (HOOK, 2.0), (QUIET - 0.05, 0.0), (QUIET, -0.5), (CLIMB, -1.0), (EVERYONE - 0.1, -6.0)]);
    ride(s, b.bass, &[(0.0, -4.5), (RIFF_1 - 0.05, -4.5), (RIFF_1, 0.0), (QUIET + 3.9, 0.0), (QUIET + 4.0, -9.0), (CLIMB, -7.0), (CLIMB + 6.9, 0.0)]);
}

// ---- the room ------------------------------------------------------------------------------------

fn stage(s: &mut Composer) -> Band {
    let drums = s.bus("Drums", 0.02);
    let crush = s.bus("Crushed drums", 0.99);
    let guitars = s.bus("Wall", 0.07);
    let clean_amp = s.bus("Clean amp", 0.47);
    let lead_amp = s.bus("Lead amp", 0.13);
    let hall = s.bus("Hall", 0.6);
    let echo = s.bus("Echo", 0.56);

    let kick = s.synth("Kick", "kit.metal", "dry and close", 0.0);
    let skins = s.synth("Snare and toms", "kit.room", "dry and close", 0.02);
    let metal = s.synth("Cymbals", "kit.room", "dry and close", 0.04);
    let shaker = s.synth("Tambourine", "kit.room", "dry and close", 0.06);
    let bass = s.synth("Bass", "upright", "picked and driven", 0.75);
    let left = s.synth("Guitar left", "strum", "ready for the amp", 0.07);
    let right = s.synth("Guitar right", "strum", "ready for the amp", 0.1);
    let lead = s.synth("Lead", "strum", "ready for the amp", 0.14);
    let second = s.synth("Second lead", "strum", "ready for the amp", 0.18);
    let clean = s.synth("Clean guitar", "strum", "clean single coil", 0.47);
    let bow = s.synth("Bow on a guitar", "bowed", "under the breath", 0.42);
    let crowd = s.synth("Everyone", "choral", "whole stadium", 0.9);
    let hum = s.p.add_track("Power line", TrackKind::Instrument, 0.65);
    s.p.set_instrument(hum, &workbench::hum());
    let air = s.audio("Backwards", 0.5);

    // ---- signal chains
    let left_amp = s.fx(left, "crunchamp", "rolling chords");
    workbench::rebuild_preamp(s.p.device_mut(left_amp).expect("just plugged in"));
    s.set(left_amp, &[("input", 2.0), ("bass", 4.0), ("middle", 7.0), ("treble", 3.8), ("presence", 3.5), ("mic", 3.6), ("speaker", 2.0), ("room", 0.1)]);
    let right_amp = s.fx(right, "highgain", "left and right");
    s.set(right_amp, &[("speaker", 1.0), ("tight", 95.0), ("bass", 6.0), ("treble", 3.4), ("presence", 3.5), ("mic", 3.6), ("room", 0.1)]);

    let d = s.instrument(lead);
    let string = s.p.device_mut(d).expect("just made");
    workbench::stand_close(string);
    // One string at a time, so that slides are slides.
    string.voice = VoiceMode::mono(0.0, false);
    s.tweak(lead, &[("decay", 13.0), ("position", 0.14), ("level", 1.0)]);
    let d = s.instrument(second);
    s.p.device_mut(d).expect("just made").voice = VoiceMode::mono(0.0, false);
    s.tweak(second, &[("decay", 13.0), ("position", 0.2)]);
    let wah = s.fx(lead, "wah", "by foot");
    let boost = s.fx(lead, "overdrive", "singing middle");
    let phaser = s.fx(clean, "fetphaser", "barely moving");
    let clean_combo = s.fx(clean_amp, "cleanamp", "glass picking");
    let lead_stack = s.fx(lead_amp, "crunchamp", "violin tone");
    let bass_amp = s.fx(bass, "bassamp", "under the wall");
    s.set(bass_amp, &[("blend", 0.36), ("clean top", 420.0), ("hold", 0.8), ("split", 160.0), ("treble", 3.0), ("presence", 2.5), ("mic", 3.0), ("output", 0.0)]);
    s.tweak(bass, &[("bottom", 5.0), ("definition", -3.0), ("age", 0.35)]);

    // ---- who goes where
    for t in [kick, skins, metal, shaker] {
        s.route(t, drums);
        s.send(t, crush, if t == metal { -14.0 } else { -4.0 });
    }
    s.route(crush, drums);
    for t in [left, right] {
        s.route(t, guitars);
    }
    s.route(lead, lead_amp);
    s.route(clean, clean_amp);
    s.route(second, clean_amp);

    // ---- faders
    for (t, db, pan) in [
        (hum, -2.0, 0.0),
        (kick, -5.0, 0.0),
        (skins, 0.5, 0.0),
        (metal, -8.5, 0.0),
        (shaker, -17.0, 0.25),
        (bass, 0.0, 0.0),
        (left, -6.0, -0.85),
        (right, -6.0, 0.85),
        (clean, 0.0, 0.0),
        (second, 0.0, 0.0),
        (lead, 0.0, 0.0),
        (bow, -18.0, 0.0),
        (crowd, -1.5, 0.0),
        (air, -14.0, 0.0),
        (lead_amp, -4.0, 0.0),
        (clean_amp, -10.0, -0.15),
        (crush, -5.0, 0.0),
        (drums, 1.5, 0.0),
        (hall, -6.0, 0.0),
        (echo, -8.0, 0.0),
    ] {
        s.mix(t, db, pan);
    }

    // ---- buses
    // The low end belongs to the kick for a tenth of a second, then to the bass.
    let duck = s.fx(bass, "comp", "Duck under the kick");
    s.set(duck, &[("threshold", -15.0), ("ratio", 3.0), ("release", 0.09)]);
    s.sidechain(duck, kick);
    let slam = s.fx(crush, "fetcomp", "parallel crush");
    s.set(slam, &[("mix", 1.0)]);
    let d = s.fx(drums, "glue", "Drum room");
    s.set(d, &[("threshold", -11.0), ("ratio", 3.0), ("attack", 0.02)]);
    let d = s.fx(drums, "clip", "Round shoulders");
    s.set(d, &[("drive", 5.0)]);
    let eq = |s: &mut Composer, t: u64, knobs: &[(&str, f32)]| {
        let d = s.fx(t, "eq", "");
        s.set(d, knobs);
    };
    eq(s, kick, &[("low cut", 30.0), ("freq 1", 330.0), ("gain 1", -4.0)]);
    eq(s, skins, &[("low cut", 60.0), ("freq 1", 420.0), ("gain 1", -2.0)]);
    eq(s, metal, &[("low cut", 300.0)]);
    eq(s, bass, &[("low cut", 28.0), ("low freq", 95.0), ("low gain", 9.0), ("freq 1", 210.0), ("gain 1", -3.5)]);
    eq(s, guitars, &[("output", 3.0), ("low cut", 75.0), ("low freq", 160.0), ("low gain", 2.0), ("freq 1", 330.0), ("gain 1", -1.5), ("freq 3", 1500.0), ("gain 3", -1.0), ("freq 4", 3000.0), ("gain 4", -4.0)]);
    // Two leads and two walls of guitar meet at 2 kHz; the leads step back
    // there and keep their bite above and their body below.
    eq(s, lead_amp, &[("low cut", 130.0), ("freq 3", 1900.0), ("gain 3", -2.0), ("q 3", 0.7), ("freq 4", 2900.0), ("gain 4", -2.0)]);
    eq(s, clean_amp, &[("low cut", 110.0), ("freq 3", 1800.0), ("gain 3", -1.5), ("q 3", 0.7), ("freq 4", 2900.0), ("gain 4", -2.0)]);
    eq(s, bow, &[("low cut", 160.0)]);
    eq(s, crowd, &[("low cut", 220.0), ("freq 1", 350.0), ("gain 1", -3.0)]);

    let d = s.fx(hall, "hall", "Stone vault");
    s.set(d, &[("mix", 1.0), ("low cut", 220.0), ("high cut", 7000.0), ("decay", 2.8)]);
    let d = s.fx(echo, "echo", "Dotted ping-pong");
    s.set(d, &[("mix", 1.0), ("low cut", 300.0), ("high cut", 4500.0), ("feedback", 0.35)]);
    for (t, db) in [(lead_amp, -14.0), (clean_amp, -12.0), (skins, -14.0), (bow, -2.0), (guitars, -22.0), (hum, -12.0)] {
        s.send(t, hall, db);
    }
    for (t, db) in [(lead_amp, -12.0), (clean_amp, -16.0)] {
        s.send(t, echo, db);
    }
    s.send(echo, hall, -10.0);

    let d = s.fx(MASTER, "master", "Pop, ready to go");
    // Loudness comes from shaved drum peaks, not from a limiter that ducks.
    s.set(d, &[("tilt", 0.0), ("weight", 0.0), ("air", 0.0), ("glue", 0.2), ("density", 0.05), ("loudness", 5.0), ("shave", 1.0), ("width", 1.0), ("ceiling", -1.2)]);
    // Everything before the finale leaves it some room to be bigger.
    s.automate(MASTER, d, "loudness", &[(0.0, 5.0), (SLOW_RIFF - 0.05, 5.0), (SLOW_RIFF, 5.4), (EVERYONE + 2.0, 5.4), (EVERYONE + 4.0, 6.6), (END, 6.6)]);
    let gear = Gear { left_amp, right_amp, clean_combo, lead_stack, wah, boost, phaser, bass_amp };
    Band { hum, kick, skins, metal, shaker, bass, left, right, clean, lead, second, bow, air, clean_amp, lead_amp, guitars, crowd, gear }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_do_not_cover_each_other() {
        for t in &build().tracks {
            let mut c: Vec<_> = t.clips.iter().map(|c| (c.start, c.end(), &c.name)).collect();
            c.sort();
            for w in c.windows(2) {
                assert!(w[0].1 <= w[1].0, "{}: {} runs into {}", t.name, w[0].2, w[1].2);
            }
        }
    }

    /// Doubles are only wide if the two takes differ.
    #[test]
    fn the_two_walls_are_two_people() {
        let p = build();
        let takes = |name: &str| -> Vec<(i64, f32)> {
            let t = p.tracks.iter().find(|t| t.name == name).expect("on stage");
            let c = t.clips.iter().find(|c| c.name == "Riff").expect("plays the riff");
            c.notes().expect("notes").iter().map(|n| (n.start, n.vel)).collect()
        };
        let (l, r) = (takes("Guitar left"), takes("Guitar right"));
        assert!(r.iter().filter(|n| l.contains(n)).count() < r.len() / 10);
    }
}
