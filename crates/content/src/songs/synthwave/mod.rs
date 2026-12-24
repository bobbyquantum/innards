//! "Every Light Turns Green": a night drive in 87 bars.

mod lamplight;
mod score;

use innards_song::{Content, Project, Target, TempoPoint, TrackKind, beats};

use super::Song;
use crate::compose::*;
use score::*;

pub const SONG: Song = Song {
    id: "synthwave",
    title: "Every Light Turns Green",
    style: "Synthwave",
    blurb: "A night drive with a tune to sing on the way home. Open the lead: a hidden bell plays its filter like passing street lamps.",
    hue: 0.93,
    build,
};

const BPM: f64 = 104.0;

/// Where each section begins, in bars from 0.
const INTRO: f64 = 0.0;
const THEME_AT: f64 = 4.0;
const VERSE_1: f64 = 12.0;
const PRE_1: f64 = 20.0;
const CHORUS_1: f64 = 24.0;
const TURN_AT: f64 = 32.0;
const VERSE_2: f64 = 34.0;
const PRE_2: f64 = 42.0;
const CHORUS_2: f64 = 46.0;
const BRIDGE_AT: f64 = 54.0;
const BREATH: f64 = 62.0;
const LAST_AT: f64 = 63.0;
const CLIMB_AT: f64 = 71.0;
const HOME_AT: f64 = 79.0;
const REST: f64 = 85.0;
const END: f64 = 87.0;

struct Buses {
    drums: u64,
    synths: u64,
    gate: u64,
    plate: u64,
    echo: u64,
}

fn build() -> Project {
    let mut s = Composer::new(SONG.title, BPM, "F#", "minor");
    s.p.notes = "The street lamps in the lead are real: open lamplight, unplug the hidden bell from the eye, and the filter goes dark.".into();
    for (bar, name) in [
        (INTRO, "Ignition"),
        (THEME_AT, "City limits"),
        (VERSE_1, "Verse 1"),
        (PRE_1, "On-ramp"),
        (CHORUS_1, "Chorus 1"),
        (TURN_AT, "Turn"),
        (VERSE_2, "Verse 2"),
        (PRE_2, "On-ramp 2"),
        (CHORUS_2, "Chorus 2"),
        (BRIDGE_AT, "Tunnel"),
        (BREATH, "Red light"),
        (LAST_AT, "Green, A minor"),
        (CLIMB_AT, "Climb"),
        (HOME_AT, "Home, A major"),
    ] {
        s.marker(bar, name);
    }
    // The last bar before home eases off the pedal.
    for (i, bpm) in [102.0, 99.0, 95.0, 90.0].into_iter().enumerate() {
        s.p.tempo.push(TempoPoint::new(beats(84.0 * 4.0 + i as f64), bpm));
    }

    let drums = s.bus("Drum bus", 0.04);
    let synths = s.bus("Synth bus", 0.66);
    let gate = s.bus("Gated room", 0.08);
    let plate = s.bus("Plate", 0.55);
    let echo = s.bus("Tape echo", 0.52);
    let to = Buses { drums, synths, gate, plate, echo };

    let kick = kick(&mut s, &to);
    snares(&mut s, &to);
    cymbals(&mut s, &to);
    toms(&mut s, &to);
    bass_line(&mut s, kick);
    arpeggios(&mut s, &to, kick);
    chords(&mut s, &to, kick);
    colours(&mut s, &to);
    leads(&mut s, &to);
    transitions(&mut s, &to);
    returns(&mut s, &to);
    levels(&mut s);
    // Tunes on top, buses at the bottom.
    let rank = |hue: f32, bus: bool| if bus { 2 } else if hue > 0.8 { 0 } else { 1 };
    s.p.tracks.sort_by_key(|t| rank(t.hue, t.kind == TrackKind::Bus));
    s.finish()
}

// ---- drums --------------------------------------------------------------------------

const FOUR: &str = "X...X...X...X...";

fn kick(s: &mut Composer, to: &Buses) -> u64 {
    let t = s.synth("Kick", "thump", "four walls", 0.0);
    s.tweak(t, &[("kick tune", 47.0), ("kick decay", 0.3), ("kick click", 0.45), ("kick sweep", 0.5), ("room", 0.0), ("drive", 0.15), ("glue", 0.1)]);
    s.route(t, to.drums);
    let verse = "X.....x.X.....x.";
    let verse_b = "X.....x.X.x...x. X.....x.X...X.x.";
    s.clip(t, 2.0, 2.0, "Heartbeat", 2.0, beat(KICK, 2, FOUR, Some("X...X...X.......")).swell(0.6, 0.9));
    s.clip(t, THEME_AT, 8.0, "Four", 8.0, beat(KICK, 8, FOUR, Some("X...X...X..x..X.")));
    s.clip(t, VERSE_1, 8.0, "Cruise", 8.0, beat(KICK, 8, verse, Some("X.....x.X..X..X.")).vel(0.84));
    s.clip(t, PRE_1, 4.0, "Lift", 4.0, beat(KICK, 4, FOUR, Some("X...X...X.......")));
    s.clip(t, CHORUS_1, 8.0, "Four", 8.0, beat(KICK, 8, "X...X...X...X.x. X...X...X..xX...", Some("X...X...X..X..X.")));
    s.clip(t, TURN_AT, 2.0, "Turn", 2.0, grid("X.....X.....X... X.....X.....X...", KICK, 0.25));
    s.clip(t, VERSE_2, 8.0, "Cruise 2", 8.0, beat(KICK, 8, verse_b, Some("X.....x.X..X..X.")).vel(0.86));
    s.clip(t, PRE_2, 4.0, "Lift", 4.0, beat(KICK, 4, FOUR, Some("X.X.X.X.X.......")));
    s.clip(t, CHORUS_2, 8.0, "Four", 8.0, beat(KICK, 8, "X...X...X...X.x. X...X...X..xX...", Some("X...X...X.......")));
    s.clip(t, BRIDGE_AT + 4.0, 4.0, "Far away", 4.0, beat(KICK, 4, "x..-............", Some("x..-....x..-..x.")).vel(0.5));
    s.clip(t, LAST_AT, 8.0, "Four", 8.0, beat(KICK, 8, "X...X...X...X.x. X...X...X..xX...", Some("X...X...X..X..X.")));
    s.clip(t, CLIMB_AT, 8.0, "Four, climbing", 8.0, beat(KICK, 8, "X...X...X...X.x. X..xX...X..xX.x.", Some("X...X...X.X.X.X.")));
    s.clip(t, HOME_AT, 5.0, "Coasting", 5.0, beat(KICK, 5, "X...x...X...x...", Some("X.......x.......")).swell(1.0, 0.75));
    s.clip(t, REST, 1.0, "Parked", 1.0, grid("x", KICK, 0.25));
    let d = s.instrument(t);
    // The drum follows the key: F♯ until the bridge, then A.
    s.automate(t, d, "kick tune", &[(BREATH, 47.0), (LAST_AT, 52.0)]);
    t
}

fn snares(s: &mut Composer, to: &Buses) {
    let back = "....X.......X...";
    let snare = s.synth("Snare", "kit.room", "pressed", 0.03);
    s.tweak(snare, &[("snare tune", -1.0), ("snare decay", 0.55), ("room", 0.0), ("glue", 0.3), ("punch", 0.3)]);
    let clap = s.synth("Clap", "kit.eight", "", 0.05);
    s.tweak(clap, &[("room", 0.0), ("drive", 0.2)]);
    for (at, bars, last) in [
        (THEME_AT, 8, Some("....X.......X.-x")),
        (VERSE_1, 8, Some("....X.......X..-")),
        (PRE_1, 4, Some("x.x.x.x.xxxx....")),
        (CHORUS_1, 8, Some("....X.....-.X.xx")),
        (VERSE_2, 8, Some("....X..-....X..-")),
        (PRE_2, 4, Some("x.x.x.xxxxxx....")),
        (CHORUS_2, 8, Some("....X.....-.X...")),
        (LAST_AT, 8, Some("....X.....-.X.xx")),
        (CLIMB_AT, 8, Some("X...X...X.X.XxXX")),
        (HOME_AT, 5, Some("....x...........")),
    ] {
        let ghosts = if at == VERSE_2 || at == CLIMB_AT { "....X..-.-..X... ....X..-....X.-." } else { back };
        let softly = if at == VERSE_1 || at == VERSE_2 { 0.85 } else { 1.0 };
        let notes = beat(SNARE, bars, ghosts, last).vel(softly).at(0.012).human(0.004, 0.06, at as u64);
        s.clip(snare, at, bars as f64, "Backbeat", bars as f64, notes);
    }
    s.clip(snare, TURN_AT, 2.0, "Turn", 2.0, grid("....X.......X... ....X...........", SNARE, 0.25).at(0.012));
    s.clip(snare, BREATH, 1.0, "One hit", 1.0, grid("..............X.", SNARE, 0.25));
    for (at, bars) in [(CHORUS_1, 8.0), (CHORUS_2, 8.0), (LAST_AT, 8.0), (CLIMB_AT, 8.0)] {
        s.clip(clap, at, bars, "Clap", 1.0, grid(back, CLAP, 0.25).at(0.004));
    }
    for t in [snare, clap] {
        s.route(t, to.drums);
    }
    s.send(snare, to.gate, -1.5);
    // A smaller room in the verses.
    let near = |from: f64, to: f64| [(from - 0.05, -1.5), (from, -8.0), (to - 0.05, -8.0), (to, -1.5)];
    s.lane(snare, Target::Send(0), &[near(VERSE_1, PRE_1), near(VERSE_2, PRE_2)].concat());
    let bite = s.fx(snare, "eq", "");
    s.set(bite, &[("freq 2", 420.0), ("gain 2", -2.5), ("freq 4", 4200.0), ("gain 4", 3.0)]);
    s.fx(snare, "clip", "Drum shaver");
    s.send(snare, to.plate, -16.0);
    s.send(clap, to.gate, -12.0);
}

fn cymbals(s: &mut Composer, to: &Buses) {
    let hats = s.synth("Hats", "kit.nine", "", 0.07);
    s.tweak(hats, &[("room", 0.04), ("hats decay", 0.7), ("touch", 0.7)]);
    let eighths = "x.o.x.o.x.o.x.o.";
    let running = "xoo-xoo-xoo-xoox";
    let lifting = "o-X-o-X-o-X-o-X-";
    let mut hat = |at: f64, bars: usize, name: &str, closed: &str, open: Option<&str>| {
        let mut n = beat(HAT, bars, closed, None);
        if let Some(o) = open {
            n = n.with(beat(OPEN, bars, o, None).gate(0.8));
        }
        s.clip(hats, at, bars as f64, name, bars as f64, n.human(0.006, 0.12, at as u64 + 7));
    };
    hat(2.0, 2, "Ticking", "o.-.o.-.o.-.o.-.", None);
    hat(THEME_AT, 8, "Eighths", eighths, Some("..............o. ................"));
    hat(VERSE_1, 8, "Sixteenths, soft", "x-o-x-o-x-o-x-oo", None);
    hat(PRE_1, 4, "Off-beats", "x.-.x.-.x.-.x.-.", Some("..o...o...o...o."));
    hat(CHORUS_1, 8, "Running", running, Some("..x...x...x...x."));
    hat(VERSE_2, 8, "Sixteenths", "x-ooo-x-x-ooo-xo", Some("................ ..............o."));
    hat(PRE_2, 4, "Off-beats", "x-o-x-o-x-o-x-o-", Some("..o...o...o...o."));
    hat(CHORUS_2, 8, "Running", running, Some("..x...x...x...x."));
    hat(LAST_AT, 8, "Running", running, Some("..x...x...x...x."));
    hat(CLIMB_AT, 8, "Lifting", lifting, Some("..X...X...X...X."));
    hat(HOME_AT, 5, "Coasting", "x.o.x.o.x.o.x.o.", None);

    let crash = s.synth("Cymbals", "kit.room", "", 0.09);
    s.tweak(crash, &[("room", 0.0), ("cymbals tune", -1.0)]);
    let tamb = "..o-x..-..o-x..-";
    s.clip(crash, VERSE_2, 8.0, "Tambourine", 1.0, grid(tamb, TAMB, 0.25).human(0.006, 0.1, 5));
    s.clip(crash, CLIMB_AT, 8.0, "Tambourine", 1.0, grid("o-x-o-x-o-x-o-x-", TAMB, 0.25).with(grid("x", 57, 0.25)));
    for at in [THEME_AT, CHORUS_1, TURN_AT, CHORUS_2, LAST_AT, HOME_AT] {
        let loud = if at == HOME_AT { 0.7 } else { 0.9 };
        s.clip(crash, at, 1.0, "Crash", 1.0, vec![innards_song::Note::new(0.0, 3.9, CRASH, loud)]);
    }
    for t in [hats, crash] {
        s.route(t, to.drums);
    }
    s.send(crash, to.plate, -18.0);
}

fn toms(s: &mut Composer, to: &Buses) {
    let t = s.synth("Toms", "kit.eight", "", 0.11);
    s.tweak(t, &[("toms tune", -2.0), ("room", 0.0), ("drive", 0.3), ("punch", 0.25)]);
    s.route(t, to.drums);
    s.send(t, to.gate, -2.0);
    let half = 0.5;
    for bar in [THEME_AT, CHORUS_1, HOME_AT] {
        s.clip(t, bar - half, half, "Tumble", half, tumble());
    }
    for bar in [CHORUS_2, CLIMB_AT] {
        s.clip(t, bar - half, half, "Cascade", half, cascade());
    }
    for bar in [VERSE_1, TURN_AT, TURN_AT + 1.0, VERSE_2, THEME_AT + 4.0, CHORUS_1 + 4.0, CHORUS_2 + 4.0, LAST_AT + 4.0, CLIMB_AT + 4.0] {
        s.clip(t, bar - half, half, "Three three two", half, three_three_two());
    }
    s.clip(t, LAST_AT - 0.25, 0.25, "Go", 0.25, mel(".:.5 c3:.25! f2!"));
}

// ---- bass -----------------------------------------------------------------------------

fn bass_line(s: &mut Composer, kick: u64) {
    let t = s.synth("Bass", "subline", "warm coil", 0.6);
    s.tweak(t, &[
        ("sub octave", 2.0), ("sub", 0.42), ("interval", 0.0), ("detune", 8.0), ("cutoff", 420.0), ("resonance", 0.24),
        ("env amount", 0.34), ("filter decay", 0.2), ("sustain", 0.75), ("release", 0.07), ("grit", 0.2), ("width", 0.18),
    ]);
    let gallop = "R.rO R.rr R.rO R.Oo";
    let rolling = "RroO RroO RroO RrOo";
    let eighths = "R.r.R.O.R.r.R.r. R.r.R.O.R.r.5.O.";
    s.clip(t, INTRO, 4.0, "Engine", 4.0, bass(&[("F#m9", 16.0)], 33.0, gallop).swell(0.8, 1.0));
    s.clip(t, THEME_AT, 8.0, "Gallop", 8.0, bass(THEME, 33.0, gallop));
    s.clip(t, VERSE_1, 8.0, "Cruise", 8.0, bass(VERSE, 33.0, eighths));
    s.clip(t, PRE_1, 4.0, "Climb", 4.0, bass(PRE, 38.0, "R.r.R.r.R.r.R.rr"));
    s.clip(t, CHORUS_1, 8.0, "Rolling", 8.0, bass(CHORUS, 33.0, rolling));
    s.clip(t, TURN_AT, 2.0, "Turn", 2.0, bass(TURN, 33.0, "R.....R.....R.rr"));
    s.clip(t, VERSE_2, 8.0, "Cruise 2", 8.0, bass(VERSE, 33.0, "R.rrR.O.R.r.R.rO R.rrR.O.r.R.5.Oo"));
    s.clip(t, PRE_2, 4.0, "Climb", 4.0, bass(PRE, 38.0, "R.rrR.rrR.rrR.rr"));
    s.clip(t, CHORUS_2, 8.0, "Rolling", 8.0, bass(CHORUS, 33.0, rolling));
    s.clip(t, LAST_AT, 8.0, "Rolling, in A", 8.0, bass(LAST, 33.0, rolling));
    s.clip(t, CLIMB_AT, 8.0, "Climb to A", 8.0, bass(CLIMB, 33.0, rolling));
    s.clip(t, HOME_AT, 5.0, "Coasting", 5.0, bass(HOME, 33.0, gallop).cut(0.0, 20.0).swell(1.0, 0.7));
    s.clip(t, HOME_AT + 5.0, 1.0, "Easing off", 1.0, bass(&[("Dm6", 4.0)], 33.0, "R_______________").vel(0.75));
    s.clip(t, REST, 1.5, "Parked", 1.5, mel("a1:6").vel(0.8));
    // The engine dies away under the last chord.
    s.lane(t, Target::Gain, &[(REST + 0.3, -4.5), (REST + 1.5, -40.0)]);
    let d = s.instrument(t);
    s.automate(t, d, "cutoff", &[
        (INTRO, 130.0), (THEME_AT - 0.1, 620.0), (THEME_AT, 460.0), (VERSE_1 - 0.5, 520.0), (VERSE_1, 300.0), (PRE_1, 340.0),
        (CHORUS_1 - 0.1, 760.0), (CHORUS_1, 520.0), (TURN_AT, 620.0), (VERSE_2, 330.0), (PRE_2, 380.0), (CHORUS_2 - 0.1, 820.0),
        (CHORUS_2, 540.0), (LAST_AT, 580.0), (CLIMB_AT, 600.0), (HOME_AT - 0.1, 900.0), (HOME_AT, 520.0), (REST, 190.0),
    ]);
    let eq = s.fx(t, "eq", "");
    s.set(eq, &[("low cut", 28.0), ("freq 1", 240.0), ("gain 1", -2.5), ("freq 3", 1500.0), ("gain 3", 1.5)]);
    let duck = s.fx(t, "duck", "Follow the kick track");
    s.set(duck, &[("depth", 0.8), ("release", 0.16)]);
    s.sidechain(duck, kick);
}

// ---- harmony --------------------------------------------------------------------------

fn arpeggios(s: &mut Composer, to: &Buses, kick: u64) {
    let up: &[usize] = &[0, 2, 4, 1, 3, 5, 2, 4, 6, 3, 5, 2, 4, 1, 3, 2];
    let turn: &[usize] = &[4, 2, 3, 1, 2, 0, 3, 1];
    let t = s.synth("Sparks", "prism", "paper lantern", 0.5);
    s.tweak(t, &[
        ("shape A", 0.5), ("wave B", 0.0), ("shape B", 0.62), ("tune B", 0.0), ("fine B", 9.0), ("balance", 0.5), ("cutoff", 700.0),
        ("resonance", 0.24), ("env amount", 0.42), ("filter decay", 0.24), ("decay", 0.42), ("release", 0.22), ("spread", 0.75),
    ]);
    s.clip(t, INTRO, 4.0, "Sparks", 4.0, sparks(&[("F#m9", 16.0)], 69, up).swell(0.7, 1.0));
    s.clip(t, THEME_AT, 8.0, "Sparks", 8.0, sparks(THEME, 69, up));
    s.clip(t, VERSE_1, 8.0, "Low sparks", 8.0, sparks(VERSE, 64, turn).vel(0.85));
    s.clip(t, PRE_1, 4.0, "Rising", 4.0, sparks(PRE, 69, up).swell(0.7, 1.05));
    s.clip(t, CHORUS_1, 8.0, "Sparks", 8.0, sparks(CHORUS, 69, up));
    s.clip(t, TURN_AT, 2.0, "Sparks", 2.0, sparks(TURN, 69, turn));
    s.clip(t, VERSE_2, 8.0, "Low sparks", 8.0, sparks(VERSE, 64, turn).thin(0.8, 4).vel(0.85));
    s.clip(t, PRE_2, 4.0, "Rising", 4.0, sparks(PRE, 69, up).swell(0.7, 1.05));
    s.clip(t, CHORUS_2, 8.0, "Sparks", 8.0, sparks(CHORUS, 69, up));
    s.clip(t, LAST_AT, 8.0, "Sparks in A minor", 8.0, sparks(LAST, 72, up));
    s.clip(t, CLIMB_AT, 8.0, "Sparks, climbing", 8.0, sparks(CLIMB, 72, up));
    s.clip(t, HOME_AT, 6.0, "Last sparks", 6.0, sparks(HOME, 69, turn).cut(0.0, 24.0).swell(1.0, 0.45));
    let d = s.instrument(t);
    s.automate(t, d, "cutoff", &[
        (INTRO, 260.0), (THEME_AT, 1300.0), (THEME_AT + 0.1, 850.0), (VERSE_1 - 0.1, 1000.0), (VERSE_1, 480.0), (PRE_1, 560.0),
        (CHORUS_1, 1500.0), (TURN_AT, 1500.0), (VERSE_2, 520.0), (PRE_2, 600.0), (CHORUS_2, 1600.0), (BRIDGE_AT, 1600.0),
        (LAST_AT, 1500.0), (HOME_AT, 2300.0), (HOME_AT + 2.0, 1100.0), (REST, 380.0),
    ]);
    let duck = s.fx(t, "duck", "Follow the kick track");
    s.set(duck, &[("depth", 0.4), ("release", 0.14)]);
    s.sidechain(duck, kick);
    s.route(t, to.synths);
    s.send(t, to.echo, -9.0);
    s.send(t, to.plate, -15.0);

    let high = s.synth("High sparks", "haze", "candle pluck", 0.47);
    s.tweak(high, &[("cutoff", 1200.0), ("space", 0.25)]);
    let thirds: &[usize] = &[6, 4, 5, 3, 7, 4, 6, 5];
    let off = |c: Changes| sparks(c, 69, thirds).thin(0.72, 11).vel(0.9);
    s.clip(high, CHORUS_1, 8.0, "Glitter", 8.0, off(CHORUS));
    s.clip(high, CHORUS_2, 8.0, "Glitter", 8.0, off(CHORUS));
    s.clip(high, LAST_AT, 8.0, "Glitter in A minor", 8.0, off(LAST));
    s.clip(high, CLIMB_AT, 8.0, "Glitter, climbing", 8.0, off(CLIMB));
    s.route(high, to.synths);
    s.send(high, to.echo, -14.0);
}

fn chords(s: &mut Composer, to: &Buses, kick: u64) {
    let t = s.synth("Night sky", "haze", "soft horizon", 0.7);
    s.tweak(t, &[("thin", 170.0), ("space", 0.35), ("release", 1.2), ("layer level", 0.15), ("attack", 0.35)]);
    let mut lay = |at: f64, bars: f64, name: &str, c: Changes, center: u8, vel: f32| {
        s.clip(t, at, bars, name, bars, pad(c, center, vel));
    };
    lay(INTRO, 4.0, "Horizon", &[("F#m7", 16.0)], 58, 0.6);
    lay(THEME_AT, 8.0, "Night sky", THEME, 60, 0.7);
    lay(VERSE_1, 8.0, "Low clouds", VERSE, 57, 0.55);
    lay(PRE_1, 4.0, "Opening", PRE, 60, 0.7);
    lay(CHORUS_1, 8.0, "Wide open", CHORUS, 62, 0.8);
    lay(TURN_AT, 2.0, "Turn", TURN, 62, 0.75);
    lay(VERSE_2, 8.0, "Low clouds", VERSE, 57, 0.55);
    lay(PRE_2, 4.0, "Opening", PRE, 60, 0.7);
    lay(CHORUS_2, 8.0, "Wide open", CHORUS, 62, 0.8);
    lay(BRIDGE_AT, 8.0, "Tunnel", BRIDGE, 57, 0.5);
    lay(LAST_AT, 8.0, "Wide open, in A minor", LAST, 63, 0.85);
    lay(CLIMB_AT, 8.0, "Climbing", CLIMB, 63, 0.9);
    lay(HOME_AT, 8.0, "Home", HOME, 60, 0.65);
    let d = s.instrument(t);
    s.automate(t, d, "cutoff", &[
        (INTRO, 500.0), (THEME_AT, 2600.0), (THEME_AT + 1.0, 1700.0), (VERSE_1, 900.0), (PRE_1, 1000.0), (CHORUS_1, 3200.0),
        (TURN_AT, 2800.0), (VERSE_2, 950.0), (PRE_2, 1100.0), (CHORUS_2, 3400.0), (BRIDGE_AT, 2400.0), (BRIDGE_AT + 1.0, 700.0),
        (BRIDGE_AT + 6.0, 800.0), (BREATH, 3200.0), (LAST_AT, 3200.0), (CLIMB_AT, 3600.0), (HOME_AT, 4200.0), (REST, 1500.0), (END, 500.0),
    ]);
    let duck = s.fx(t, "duck", "Follow the kick track");
    s.set(duck, &[("depth", 0.55), ("release", 0.24)]);
    s.sidechain(duck, kick);
    s.route(t, to.synths);

    let brass = s.synth("Chrome brass", "prism", "copper brass", 0.12);
    s.tweak(brass, &[("spread", 0.8), ("chorus", 0.5), ("release", 0.16)]);
    // Speaks where the tune holds its breath: bars 3 and 4 of every four.
    const LONG: &[(f64, f64, f32)] = &[(0.0, 1.1, 0.9)];
    const PUSH: &[(f64, f64, f32)] = &[(0.0, 0.4, 0.95), (1.5, 0.4, 0.8), (3.0, 0.8, 0.9)];
    const REPLY: &[(f64, f64, f32)] = &[(0.0, 0.9, 0.9), (1.0, 0.3, 0.8), (1.5, 0.9, 0.95)];
    const RUN: &[(f64, f64, f32)] = &[(0.0, 0.4, 0.9), (0.75, 0.4, 0.85), (1.5, 0.4, 0.95), (2.0, 1.2, 0.9)];
    let pattern: &[&[(f64, f64, f32)]] = &[LONG, PUSH, REPLY, PUSH, LONG, PUSH, REPLY, RUN];
    s.clip(brass, THEME_AT + 6.0, 2.0, "Fanfare", 2.0, stabs(&[("Bm7", 4.0), ("C#7sus4", 2.0), ("C#7", 2.0)], 60, &[REPLY, RUN]));
    s.clip(brass, CHORUS_1, 8.0, "Stabs", 8.0, stabs(CHORUS, 60, pattern));
    s.clip(brass, TURN_AT, 2.0, "Turn", 2.0, stabs(TURN, 62, &[&[(0.0, 0.5, 1.0), (1.5, 0.5, 0.95), (3.0, 0.8, 1.0)]]));
    s.clip(brass, CHORUS_2, 8.0, "Stabs", 8.0, stabs(CHORUS, 60, pattern));
    s.clip(brass, LAST_AT, 8.0, "Stabs in A minor", 8.0, stabs(LAST, 62, pattern));
    s.clip(brass, CLIMB_AT, 8.0, "Stabs, climbing", 8.0, stabs(CLIMB, 62, &[LONG, PUSH, REPLY, PUSH, PUSH, PUSH, PUSH, RUN]));
    s.clip(brass, HOME_AT, 1.0, "Arrival", 1.0, stabs(&[("Aadd9", 4.0)], 62, &[&[(0.0, 3.2, 0.85)]]));
    s.route(brass, to.synths);
    s.send(brass, to.plate, -12.0);

    let choir = s.synth("Choir", "sampler.choir", "cathedral", 0.76);
    s.tweak(choir, &[("hall", 0.45)]);
    s.clip(choir, BRIDGE_AT, 8.0, "Tunnel voices", 8.0, pad(BRIDGE, 62, 0.35));
    s.clip(choir, LAST_AT, 8.0, "Ah", 8.0, pad(LAST, 67, 0.75));
    s.clip(choir, CLIMB_AT, 8.0, "Ah, climbing", 8.0, pad(CLIMB, 67, 0.85));
    s.clip(choir, HOME_AT, 2.0, "Arrival", 2.0, pad(&[("Aadd9", 8.0)], 67, 0.6));
    let low = s.fx(choir, "eq", "");
    s.set(low, &[("low cut", 220.0), ("freq 2", 500.0), ("gain 2", -2.0)]);
    s.route(choir, to.synths);
}

/// The small parts: bells, muted guitar, electric piano.
fn colours(s: &mut Composer, to: &Buses) {
    let bells = s.synth("Signs", "glass", "crystal bell", 0.44);
    s.tweak(bells, &[("release", 1.4), ("decay 1", 3.5), ("decay 2", 2.0)]);
    s.clip(bells, VERSE_1, 8.0, "Passing signs", 8.0, answers());
    s.clip(bells, VERSE_2, 8.0, "Passing signs", 8.0, answers());
    s.clip(bells, CHORUS_2, 8.0, "Signs in the gaps", 8.0, glances());
    s.clip(bells, HOME_AT, 8.0, "The hook, remembered", 9.0, farewell().vel(0.9));
    s.send(bells, to.echo, -8.0);
    s.send(bells, to.plate, -9.0);

    let chug = s.synth("Muted guitar", "sampler.guitar", "ticking", 0.3);
    let line = bass(VERSE, 45.0, "R.rr.r5. R.rr.rO. R.rr.r5. R.rO.5r.").gate(0.8).human(0.006, 0.1, 21);
    s.clip(chug, VERSE_2, 8.0, "Dashboard rattle", 8.0, line);
    s.clip(chug, PRE_2, 4.0, "Climb", 4.0, bass(PRE, 50.0, "R.rrR.rrR.rrR.rr").gate(0.8).swell(0.7, 1.1).human(0.005, 0.1, 22));
    s.send(chug, to.echo, -13.0);

    let keys = s.synth("Cabin light", "glass", "stage piano", 0.4);
    let slow: &[&[(f64, f64, f32)]] = &[&[(0.0, 3.8, 0.5)], &[(2.0, 1.9, 0.3)]];
    s.clip(keys, BRIDGE_AT, 8.0, "Cabin light", 8.0, stabs(BRIDGE, 62, slow).strum(0.03));
    s.clip(keys, HOME_AT + 4.0, 4.0, "Cabin light", 4.0, stabs(&[("Aadd9", 4.0), ("Dm6", 4.0), ("Aadd9", 4.0)], 62, &[&[(0.0, 3.8, 0.6)]]).strum(0.04));
    s.send(keys, to.plate, -8.0);
    s.send(keys, to.echo, -14.0);
}

// ---- tunes ----------------------------------------------------------------------------

fn lamplight(s: &mut Composer, name: &str, hue: f32) -> (u64, u64) {
    let t = s.p.add_track(name, TrackKind::Instrument, hue);
    let d = s.p.set_instrument(t, &lamplight::patch());
    (t, d)
}

fn leads(s: &mut Composer, to: &Buses) {
    let (t, d) = lamplight(s, "Lamplight lead", 0.93);
    s.clip(t, INTRO, 2.0, "Far headlights", 2.0, mel("c#5:1.5 f#5:1.5 g#5:1 | a5:3.5 .:.5").vel(0.8));
    s.clip(t, THEME_AT - 0.25, 0.25, "Pickup", 0.25, mel("g#4:.5 b4"));
    s.clip(t, THEME_AT, 8.0, "The hook", 8.0, theme());
    s.clip(t, PRE_1, 4.0, "On-ramp", 4.0, pre());
    s.clip(t, CHORUS_1, 8.0, "The hook, bent", 8.0, chorus());
    s.clip(t, PRE_2, 4.0, "On-ramp", 4.0, pre());
    s.clip(t, CHORUS_2, 8.0, "The hook, bent", 8.0, chorus());
    s.clip(t, BRIDGE_AT, 8.0, "Alone", 8.0, bridge().vel(0.62));
    s.clip(t, BREATH + 0.75, 0.25, "Pickup, in A minor", 0.25, mel("b4:.5 d5"));
    s.clip(t, LAST_AT, 8.0, "The hook, up a third", 8.0, chorus().up(3));
    s.clip(t, CLIMB_AT, 8.0, "Climb", 8.0, climb());
    s.clip(t, HOME_AT, 2.0, "Arrival", 2.0, mel("c#6:6 .:2"));
    s.automate(t, d, "darkness", &[
        (INTRO, 420.0), (2.0, 420.0), (THEME_AT, 1700.0), (PRE_1, 1000.0), (CHORUS_1, 2300.0), (TURN_AT, 2300.0), (PRE_2, 1000.0),
        (CHORUS_2, 2500.0), (BRIDGE_AT, 2500.0), (BRIDGE_AT + 0.4, 520.0), (BREATH, 700.0), (LAST_AT, 2700.0), (HOME_AT, 3000.0), (HOME_AT + 1.5, 500.0),
    ]);
    sing(s, t, d, &[
        (1.0, 3.5), (THEME_AT + 2.0, 2.5), (THEME_AT + 3.0, 2.5), (THEME_AT + 7.0, 3.5), (CHORUS_1 + 2.0, 2.5), (CHORUS_1 + 3.0, 2.5),
        (CHORUS_1 + 7.0, 3.5), (CHORUS_2 + 2.0, 2.5), (CHORUS_2 + 3.0, 2.5), (CHORUS_2 + 7.0, 3.5), (BRIDGE_AT + 1.0, 2.5),
        (BRIDGE_AT + 3.0, 3.5), (BRIDGE_AT + 5.0, 3.0), (LAST_AT + 2.0, 2.5), (LAST_AT + 3.0, 2.5), (LAST_AT + 7.0, 3.5), (CLIMB_AT + 2.0, 2.5),
        (CLIMB_AT + 3.0, 2.5), (CLIMB_AT + 7.0, 2.0), (HOME_AT, 6.0),
    ]);
    s.send(t, to.echo, -12.0);
    s.send(t, to.plate, -11.0);
    // The echo leans in where the line leaves a hole.
    let throw = |at: f64| [(at, -12.0), (at + 0.4, -4.0), (at + 0.95, -4.0), (at + 1.0, -12.0)];
    let mut points = vec![(INTRO, -5.0), (2.0, -5.0), (THEME_AT - 0.3, -12.0)];
    for at in [THEME_AT + 3.0, THEME_AT + 7.0, CHORUS_1 + 3.0, CHORUS_1 + 7.0, CHORUS_2 + 3.0, CHORUS_2 + 7.0] {
        points.extend(throw(at));
    }
    points.extend([(BRIDGE_AT, -5.0), (BREATH, -5.0), (LAST_AT, -12.0)]);
    points.extend(throw(LAST_AT + 3.0));
    points.extend(throw(HOME_AT));
    s.lane(t, Target::Send(0), &points);

    let (h, d) = lamplight(s, "Second lead", 0.97);
    s.set(d, &[("detune", 18.0), ("darkness", 1000.0), ("lamps every", 3.0), ("bell level", 0.0), ("hollow", 0.2), ("octave below", 0.0), ("hand", 0.3)]);
    s.clip(h, LAST_AT, 8.0, "Harmony", 8.0, harmony());
    s.clip(h, CLIMB_AT, 8.0, "Harmony, climbing", 8.0, climb_harmony());
    s.clip(h, HOME_AT, 2.0, "Arrival", 2.0, mel("a5:6 .:2"));
    s.track(h).strip.width = 1.4;
    s.send(h, to.plate, -10.0);

    let low = s.synth("Verse voice", "subline", "square dance", 0.88);
    s.tweak(low, &[("cutoff", 1000.0), ("env amount", 0.2), ("vibrato", 0.3), ("interval", 0.0), ("detune", 7.0), ("release", 0.2)]);
    s.clip(low, VERSE_1, 8.0, "Low voice", 8.0, verse());
    s.clip(low, VERSE_2, 8.0, "Low voice, restless", 8.0, verse_two());
    s.send(low, to.echo, -13.0);
    s.send(low, to.plate, -12.0);

    let sax = s.synth("Sax", "wind", "late night tenor", 0.15);
    s.tweak(sax, &[("air", 0.35), ("growl", 0.15), ("brightness", 3.0)]);
    s.clip(sax, CLIMB_AT, 11.0, "Passing car, windows down", 11.0, score::sax());
    s.send(sax, to.plate, -8.0);
    s.send(sax, to.echo, -12.0);
}

/// Vibrato that grows into each long note: (bar, beats held).
fn sing(s: &mut Composer, track: u64, device: u64, long: &[(f64, f64)]) {
    let points: Vec<(f64, f32)> = long
        .iter()
        .flat_map(|(at, len)| {
            let held = len / 4.0;
            [(*at, 0.12), (at + held * 0.35, 0.15), (at + held * 0.95, 0.62), (at + held, 0.12)]
        })
        .collect();
    s.automate(track, device, "hand", &points);
}

// ---- transitions ----------------------------------------------------------------------

fn transitions(s: &mut Composer, to: &Buses) {
    let t = s.audio("Tyres and air", 0.58);
    let bars = |seconds: f64| seconds * BPM / 240.0;
    let mut place = |at: f64, seconds: f64, sample: &str, gain: f32| {
        let id = s.sample(t, at, bars(seconds), sample, gain);
        // Weather comes and goes; everything else starts and stops by itself.
        if sample.ends_with("night air")
            && let Some(Content::Audio(a)) = s.p.clip_mut(id).map(|c| &mut c.content)
        {
            (a.fade_in, a.fade_out) = (1.5, 2.5);
        }
    };
    let into = |bar: f64, seconds: f64| bar - bars(seconds);
    for bar in [THEME_AT, CHORUS_1, CHORUS_2, CLIMB_AT] {
        place(into(bar, 1.9), 1.9, "factory/fx/reverse crash", -9.0);
    }
    place(into(BREATH, 8.0), 8.0, "factory/fx/riser air 8s", -19.0);
    place(into(HOME_AT, 3.2), 3.2, "factory/fx/reverse crash long", -9.0);
    place(into(BRIDGE_AT, 1.05), 1.05, "factory/fx/tape stop", -13.0);
    place(BRIDGE_AT, 4.0, "factory/fx/impact deep", -17.0);
    place(BRIDGE_AT + 2.0, 7.0, "factory/fx/night air", -14.0);
    place(BRIDGE_AT + 5.0, 7.0, "factory/fx/night air", -14.0);
    place(BREATH, 3.0, "factory/fx/downer air", -14.0);
    place(LAST_AT, 2.7, "factory/fx/impact wide", -9.0);
    place(HOME_AT, 2.7, "factory/fx/impact wide", -12.0);
    place(REST, 7.0, "factory/fx/night air", -16.0);
    s.send(t, to.plate, -14.0);
}

/// The faders, in one place: (track, dB, pan). Drums and bass step back in
/// the verses so that the choruses can arrive.
fn levels(s: &mut Composer) {
    let ride = |s: &mut Composer, name: &str, points: &[(f64, f32)]| {
        let id = s.p.tracks.iter().find(|t| t.name == name).expect("track exists").id;
        let steps: Vec<_> = points.windows(2).flat_map(|w| [w[0], (w[1].0 - 0.02, w[0].1)]).chain(points.last().copied()).collect();
        s.lane(id, Target::Gain, &steps);
    };
    // Leave the first two bars of the climb to the tenor.
    ride(s, "Second lead", &[(INTRO, -1.0), (CLIMB_AT, -3.5), (CLIMB_AT + 2.0, -1.0)]);
    ride(s, "Drum bus", &[
        (INTRO, 0.5), (THEME_AT, 1.8), (VERSE_1, -0.8), (PRE_1, 0.4), (CHORUS_1, 2.2), (VERSE_2, -0.6), (PRE_2, 0.6),
        (CHORUS_2, 2.4), (BRIDGE_AT, 0.0), (LAST_AT, 2.4), (CLIMB_AT, 2.8), (HOME_AT, 0.5),
    ]);
    ride(s, "Bass", &[
        (INTRO, -4.0), (THEME_AT, -2.0), (VERSE_1, -3.8), (PRE_1, -2.4), (CHORUS_1, -1.8), (VERSE_2, -3.6), (PRE_2, -2.4),
        (CHORUS_2, -1.6), (LAST_AT, -1.6), (HOME_AT, -3.0), (REST, -4.5),
    ]);
    ride(s, "Lamplight lead", &[(INTRO, 3.0), (BRIDGE_AT, -1.5), (BREATH, 1.5), (LAST_AT, 3.0)]);
    for (name, gain, pan) in [
        ("Kick", 0.0, 0.0),
        ("Snare", 3.0, 0.0),
        ("Clap", -4.5, 0.0),
        ("Hats", -2.5, 0.0),
        ("Cymbals", -5.5, 0.0),
        ("Toms", -1.0, 0.0),
        ("Drum bus", 2.0, 0.0),
        ("Bass", -2.0, 0.0),
        ("Sparks", 1.0, 0.0),
        ("High sparks", -6.0, 0.0),
        ("Night sky", -7.5, 0.0),
        ("Chrome brass", -7.0, 0.0),
        ("Choir", -7.0, 0.0),
        ("Signs", -4.5, 0.15),
        ("Muted guitar", -3.0, 0.35),
        ("Cabin light", -4.0, 0.0),
        ("Lamplight lead", 3.0, 0.0),
        ("Second lead", -1.0, 0.0),
        ("Verse voice", -5.5, 0.0),
        ("Sax", -3.5, -0.2),
    ] {
        let id = s.p.tracks.iter().find(|t| t.name == name).expect("track exists").id;
        s.mix(id, gain, pan);
    }
}

// ---- buses and master -----------------------------------------------------------------

fn returns(s: &mut Composer, to: &Buses) {
    let glue = s.fx(to.drums, "glue", "Drum room");
    s.set(glue, &[("mix", 0.7)]);
    s.fx(to.drums, "clip", "Round shoulders");

    let eq = s.fx(to.synths, "eq", "Make room for bass");
    s.set(eq, &[("freq 1", 320.0), ("gain 1", -2.0), ("freq 2", 900.0), ("gain 2", -1.5), ("high gain", 1.5)]);
    let tape = s.fx(to.synths, "tape", "Studio machine");
    s.set(tape, &[("wow", 0.15), ("flutter", 0.12), ("hiss", 0.0)]);
    s.automate(to.synths, tape, "wow", &[(BRIDGE_AT, 0.15), (BRIDGE_AT + 1.0, 0.5), (BREATH, 0.5), (LAST_AT, 0.15), (HOME_AT + 4.0, 0.15), (REST, 0.45)]);

    let gate = s.fx(to.gate, "gated", "Stadium snare");
    s.set(gate, &[("mix", 1.0), ("length", 0.34), ("low cut", 160.0)]);
    let plate = s.fx(to.plate, "plate", "Vocal sheen");
    s.set(plate, &[("mix", 1.0), ("decay", 2.2), ("low cut", 260.0)]);
    let echo = s.fx(to.echo, "echo", "Dotted ping-pong");
    s.set(echo, &[("mix", 1.0), ("feedback", 0.42), ("low cut", 320.0), ("clean jumps", 1.0)]);
    s.send(to.echo, to.plate, -14.0);

    let master = innards_song::MASTER;
    let tape = s.fx(master, "tape", "Studio machine");
    s.set(tape, &[("hiss", 0.0), ("wow", 0.03), ("flutter", 0.03)]);
    let end = s.fx(master, "master", "Gentle finish");
    s.set(end, &[("glue", 0.3), ("density", 0.1), ("air", 1.8), ("tilt", 0.4), ("loudness", 4.5), ("shave", 0.4), ("ceiling", -1.2)]);
    // Verses drive with the lights dimmed, so that a chorus is a chorus.
    let steps: Vec<_> = [
        (INTRO, 4.2), (THEME_AT, 4.8), (VERSE_1, 3.6), (PRE_1, 3.6), (CHORUS_1, 5.6), (VERSE_2, 3.7), (PRE_2, 3.7), (CHORUS_2, 5.8),
        (BRIDGE_AT, 4.5), (LAST_AT, 6.1), (CLIMB_AT, 6.3), (HOME_AT, 4.5),
    ]
    .windows(2)
    .flat_map(|w| [w[0], (w[1].0 - 0.02, w[0].1)])
    .chain([(HOME_AT, 4.5)])
    .collect();
    s.automate(master, end, "loudness", &steps);
}
