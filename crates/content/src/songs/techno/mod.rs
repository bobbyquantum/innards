//! Ceiling Rain: acid techno for a warehouse at four in the morning.
//!
//! The story: rain in the street and a kick behind a wall; a door; one acid
//! line that is revealed note by note. In the second breakdown its G is frozen
//! and five chords pass underneath, so the same note means something else
//! every time. The last drop keeps those moving basses. Then the door again,
//! and the rain, and the brightest of the chords.

mod ladder;

use super::Song;
use crate::compose::*;
use innards_song::{Point, Project, Target};

pub const SONG: Song = Song {
    id: "techno",
    title: "Ceiling Rain",
    style: "acid techno",
    blurb: "One acid line, learned note by note, through a diode ladder with a few parts soldered in by hand: \
            open the track Line, then its filter.",
    hue: 0.33,
    build,
};

// ---- form, in bars ------------------------------------------------------------

const STREET: f64 = 0.0;
const DOOR: f64 = 8.0;
const LINE: f64 = 24.0;
const STEAM: f64 = 40.0;
const DROP: f64 = 48.0;
const TWO: f64 = 56.0;
const LIGHTS: f64 = 72.0;
const ALONE: f64 = 88.0;
const FOUR: f64 = 89.0;
const LEAVING: f64 = 113.0;
const DAWN: f64 = 121.0;
const END: f64 = 126.0;

// ---- the line ------------------------------------------------------------------

/// Sixteenths for the acid box. Notes stop short unless the next one slides,
/// which is where the bounce comes from.
fn acid(steps: &str) -> Notes {
    let mut n = mel(steps);
    for i in 0..n.len() {
        let tied = n.get(i + 1).is_some_and(|next| next.slide && next.start == n[i].end());
        if !tied {
            n[i].len = n[i].len * 58 / 100;
        }
    }
    n
}

// Accents alone sing the tune: G, B♭ G, F …
const CALL: &str = "g2:.25 g2? . g3!  g2~ . a#3! g3~  g2 g2? g3! .  f2 f3! . g2? ";
const REPLY: &str = "g2:.25 g2? . g3!  g2~ . a#3! .  g2 g2? g#3! g3~  . d3! c#3~ f2 ";
const CLIMB: &str = "g2:.25 g2? . g3!  g2~ . a#3! g3~  g2 d3 f3! g3~  a#3! g#3~ g3? f2 ";

// Later it leaps: an octave up on a slide, and in the rain wherever it can.
const LEAP: &str = "g2:.25 g2? . g3!  g4~ g3~ a#3! g3~  g2 g2? g3! .  f2 f3! g3~ g2? ";
const RAIN: &str = "g3:.25! g2? . g4!  g3~ . a#3! g3~  g2 g4! g3~ .  f2 f3! f4~ g2? ";
const POUR: &str = "g2:.25 g2? . g3!  g2~ g3? a#3! a#4~  g3~ g2? g#3! g3~  g2? d4! c#4~ f2 ";

// The same line with most of its lamps still off.
const ONE_NOTE: &str = "g2:.25 . . .  . . . .  g2 . g3 .  . . . . ";
const TWO_NOTES: &str = "g2:.25 . . g3!  g2~ . . .  g2 . g3! .  . . . g2? ";
const THE_F: &str = "g2:.25 g2? . g3!  g2~ . . .  g2 g2? g3! .  f2 f3! . g2? ";

fn line(bars: &[&str]) -> Notes {
    acid(&bars.concat())
}

/// The second machine speaks where the first one breathes.
const ANSWER: &str = "\
    .:.25 . d4! .  . f4! . .  . d4? . g4!  d#4~ . d4! . \
    .:.25 . d4! .  . f4! . .  . g4! f4~ .  d#4! . . c4? ";

/// Every eighth bar it has more to say, and comes down in slides.
const ANSWER_TURN: &str = "\
    .:.25 . d4! .  . f4! . .  . g#4! g4~ .  f4! . d#4! . \
    .:.25 . d4! .  . c4! . .  . d4! d#4~ .  d4! c4~ a#3! . ";

/// What the breakdown turns the tune into: the accents, eight times slower.
const LAMP: &str = "d5:3 f#5:5 | f#5:3 e5:5 | f5:3 d5:5 | d5:3 c5:5 | b4:3 f#5:5 | d5:3 d#5:5 | c5:4 d#5:4 ";

/// Two bars each. G4 is in all of them until the last, where it gives way.
fn lights() -> Notes {
    let chords: [&[u8]; 7] = [
        &[40, 52, 59, 62, 67],     // Em9
        &[36, 48, 55, 59, 64, 67], // Cmaj7♯11
        &[39, 51, 58, 62, 67],     // E♭maj9
        &[44, 51, 56, 60, 63, 67], // A♭maj7♯11
        &[40, 52, 59, 62, 67, 71], // Em again, with its B on top
        &[36, 48, 55, 58, 63, 67], // Cm9
        &[38, 50, 57, 60, 67],     // D7sus4
    ];
    let mut out = Notes::new();
    for (i, keys) in chords.iter().enumerate() {
        let len = if i == 6 { 4.0 } else { 8.0 };
        out.extend(keys.iter().map(|k| innards_song::Note::new(i as f64 * 8.0, len, *k, 0.62)));
    }
    // The G finally moves: D7♭9.
    out.extend([38, 50, 57, 60, 63, 66].map(|k| innards_song::Note::new(52.0, 4.0, k, 0.72)));
    out
}

fn build() -> Project {
    let mut s = Composer::new("Ceiling Rain", 138.0, "G", "phrygian");
    s.p.notes = "Four in the morning, and the ceiling has started to drip.\n\n\
        Worth opening: the filter of the track “Line”. It is a diode ladder with a capacitor in the resonance path \
        (the bass stays when it screams) and a wire from the oscillator to the cutoff transistor (the growl). \
        Then the bus “Rumble”, which is nothing but the kick in a big room, closed down and ducked by itself.\n\n\
        In the second breakdown one G is held while five chords pass under it."
        .into();
    for (bar, name) in [
        (STREET, "Street"),
        (DOOR, "Door"),
        (LINE, "The line"),
        (STEAM, "Steam"),
        (DROP, "Drop"),
        (TWO, "Two machines"),
        (LIGHTS, "Lights"),
        (ALONE, "Not yet"),
        (FOUR, "Four a.m."),
        (105.0, "Ceiling rain"),
        (LEAVING, "Leaving"),
        (DAWN, "Dawn"),
    ] {
        s.marker(bar, name);
    }

    let b = Buses::new(&mut s);
    let kick = kick(&mut s, &b);
    drums(&mut s, &b);
    metal(&mut s, &b);
    first_machine(&mut s, &b, kick);
    second_machine(&mut s, &b, kick);
    undertow(&mut s, &b, kick);
    chords(&mut s, &b, kick);
    weather(&mut s, &b);
    b.finish(&mut s, kick);
    let mut p = s.finish();
    // Buses had to exist first, but a reader wants to see the kick on top.
    p.tracks.rotate_left(5);
    p
}

// ---- helpers --------------------------------------------------------------------

/// Hold a switch down between some bars.
fn press(s: &mut Composer, track: u64, device: u64, knob: &str, spans: &[(f64, f64)]) {
    let bar = s.bar_beats();
    let lane = s.track(track).lane_mut(Target::Param { device, name: knob.into() });
    let mut put = |at: f64, v: f32| lane.insert(Point { hold: true, ..Point::new(at * bar, v) });
    put(0.0, 0.0);
    for (from, to) in spans {
        put(*from, 1.0);
        put(*to, 0.0);
    }
}

/// Fader moves relative to the level it has now.
fn ride(s: &mut Composer, track: u64, points: &[(f64, f32)]) {
    let base = s.track(track).strip.gain_db;
    let points: Vec<_> = points.iter().map(|(at, v)| (*at, base + v)).collect();
    s.lane(track, Target::Gain, &points);
}

/// Follow the kick: `depth` of the dip and how long it takes to come back.
fn pump(s: &mut Composer, track: u64, kick: u64, depth: f32, release: f32) -> u64 {
    let d = s.fx(track, "duck", "Follow the kick track");
    s.set(d, &[("depth", depth), ("release", release)]);
    s.sidechain(d, kick);
    d
}

// ---- buses ------------------------------------------------------------------------

struct Buses {
    /// Everything inside the building. Its door is an EQ.
    house: u64,
    drums: u64,
    rumble: u64,
    echo: u64,
    hall: u64,
}

impl Buses {
    fn new(s: &mut Composer) -> Self {
        Self {
            house: s.bus("House", 0.60),
            drums: s.bus("Drum bus", 0.05),
            rumble: s.bus("Rumble", 0.02),
            echo: s.bus("Echo", 0.52),
            hall: s.bus("Hall", 0.56),
        }
    }

    fn finish(&self, s: &mut Composer, kick: u64) {
        for b in [self.drums, self.rumble, self.echo, self.hall] {
            s.route(b, self.house);
        }
        let glue = s.fx(self.drums, "glue", "Drum room");
        s.set(glue, &[("threshold", -16.0), ("mix", 0.6)]);
        let stutter = s.fx(self.drums, "stutter", "Hands only");
        s.set(stutter, &[("every", 0.0), ("slice", 3.0)]);
        press(s, self.drums, stutter, "repeat", &[(71.75, 72.0), (104.5, 105.0), (112.75, 113.0)]);

        // Rumble: the kick in a big room, only its bottom, warmed, ducked by
        // the kick it came from, and in the middle.
        let room = s.fx(self.rumble, "hall", "Night fog");
        s.set(room, &[("predelay", 0.0), ("decay", 1.1), ("size", 0.45), ("damping", 0.8), ("low cut", 20.0), ("high cut", 900.0), ("mix", 1.0)]);
        let shut = s.fx(self.rumble, "eq", "");
        s.set(shut, &[("low cut", 34.0), ("high cut", 105.0)]);
        let warm = s.fx(self.rumble, "sat", "Warm the bus");
        s.set(warm, &[("drive", 13.0), ("character", 0.7), ("mix", 1.0), ("tone", -0.4)]);
        let trim = s.fx(self.rumble, "eq", "");
        s.set(trim, &[("low cut", 32.0), ("high cut", 170.0)]);
        pump(s, self.rumble, kick, 1.0, 0.19);
        let mono = s.fx(self.rumble, "utility", "");
        s.set(mono, &[("width", 0.0)]);
        s.mix(self.rumble, -4.0, 0.0);
        ride(s, self.rumble, &[(DOOR, -8.0), (12.0, -2.0), (16.0, 0.0), (96.9, 0.0), (97.0, -5.0), (LEAVING, -5.0), (113.1, 0.0), (120.0, -6.0)]);

        let echo = s.fx(self.echo, "echo", "Dotted ping-pong");
        s.set(echo, &[("mix", 1.0), ("feedback", 0.45), ("low cut", 350.0), ("high cut", 4200.0), ("duck", 0.45)]);
        s.automate(self.echo, echo, "feedback", &[
            (0.0, 0.45), (39.0, 0.45), (47.5, 0.88), (48.0, 0.42), (70.5, 0.45), (72.0, 0.86), (75.0, 0.5),
            (86.0, 0.55), (87.8, 0.9), (88.0, 0.3), (104.0, 0.4), (105.0, 0.7), (107.0, 0.42), (112.0, 0.5), (113.5, 0.85), (117.0, 0.5),
        ]);
        s.mix(self.echo, -6.0, 0.0);

        let hall = s.fx(self.hall, "hall", "Stone vault");
        s.set(hall, &[("mix", 1.0), ("decay", 3.4), ("low cut", 240.0), ("high cut", 7000.0)]);
        s.mix(self.hall, -8.0, 0.0);

        // The door: a wall takes everything above 180 Hz.
        let door = s.fx(self.house, "eq", "");
        s.automate(self.house, door, "high cut", &[
            (0.0, 170.0), (4.0, 210.0), (7.0, 320.0), (7.75, 420.0), (8.0, 22_000.0),
            (120.0, 22_000.0), (120.75, 5000.0), (121.0, 260.0), (124.0, 120.0),
        ]);
        ride(s, self.house, &[(0.0, -7.0), (7.9, -5.0), (8.0, -1.5), (24.0, -0.7), (47.9, -1.0), (48.0, 0.3), (71.9, 0.3), (72.0, -0.5), (88.9, -1.0), (89.0, 0.4), (113.0, 0.0), (120.9, -2.0), (121.0, -7.0), (124.5, -22.0), (125.0, -60.0)]);

        let m = innards_song::MASTER;
        let tone = s.fx(m, "master", "Club system");
        s.set(tone, &[("loudness", 0.0), ("density", 0.05), ("ceiling", 0.0), ("glue", 0.12), ("weight", -1.0), ("air", -1.5), ("mono below", 110.0), ("width", 1.15)]);
        // The loudness is made last: filters behind a clipper would turn its
        // flat tops into new peaks, and a limiter would duck the mix for them.
        let clip = s.fx(m, "clip", "Loud and proud");
        s.set(clip, &[("drive", 7.2), ("ceiling", -1.2), ("softness", 0.4), ("level match", 0.0)]);
        let safety = s.fx(m, "limiter", "Safety net");
        s.set(safety, &[("ceiling", -1.2)]);
    }
}

// ---- drums ----------------------------------------------------------------------

fn kick(s: &mut Composer, b: &Buses) -> u64 {
    let t = s.synth("Kick", "kit.nine", "", 0.0);
    // The sample rests at A♭; G is 1.36 semitones lower.
    s.tweak(t, &[("kick tune", -1.36), ("kick decay", 0.8), ("room", 0.0), ("glue", 0.0), ("drive", 0.25), ("punch", 0.25)]);
    let eq = s.fx(t, "eq", "");
    s.set(eq, &[("low cut", 26.0), ("freq 1", 260.0), ("gain 1", -3.0), ("freq 3", 1800.0), ("gain 3", 3.0), ("freq 4", 3800.0), ("gain 4", 6.0)]);
    let clip = s.fx(t, "clip", "Kick into the red");
    s.set(clip, &[("drive", 5.0)]);
    s.route(t, b.house);
    s.send(t, b.rumble, 1.0);
    s.mix(t, -2.0, 0.0);
    let four = |bars: usize| grid("X...x...X...x...", 36, 0.25).times(bars, 4.0);
    // Eight bars: the last one trips.
    let eight = four(7).then(28.0, grid("X...x...X...x.o.", 36, 0.25));
    let cut = four(7).then(28.0, grid("X...x...........", 36, 0.25));
    s.clip(t, STREET, 8.0, "Behind the wall", 1.0, four(1));
    s.clip(t, DOOR, 8.0, "Four", 8.0, eight.clone());
    s.clip(t, 16.0, 8.0, "Four, cut", 8.0, cut.clone());
    s.clip(t, LINE, 8.0, "Four", 8.0, eight.clone());
    s.clip(t, 32.0, 8.0, "Four, cut", 8.0, cut.clone());
    s.clip(t, DROP, 8.0, "Four", 8.0, eight.clone());
    s.clip(t, TWO, 8.0, "Four, cut", 8.0, cut.clone());
    s.clip(t, 64.0, 8.0, "Four", 8.0, eight.clone());
    s.clip(t, FOUR, 8.0, "Four", 8.0, eight.clone());
    s.clip(t, 97.0, 8.0, "Four, cut", 8.0, cut);
    s.clip(t, 105.0, 8.0, "Four", 8.0, eight);
    s.clip(t, LEAVING, 12.0, "Four, walking away", 1.0, four(1));
    t
}

fn drums(s: &mut Composer, b: &Buses) {
    // Hats: open ones between the kicks, sixteenths that lean on the "a".
    let hats = s.synth("Hats", "kit.nine", "", 0.12);
    s.tweak(hats, &[("hats decay", 0.62), ("room", 0.05), ("glue", 0.0), ("drive", 0.08)]);
    let eq = s.fx(hats, "eq", "");
    s.set(eq, &[("low cut", 400.0), ("freq 4", 7500.0), ("gain 4", -2.0), ("q 4", 1.2)]);
    s.route(hats, b.drums);
    // Two bars that repeat, and an eighth bar that doesn't.
    let phrase = |two: Notes, last: Notes| two.clone().times(4, 8.0).cut(0.0, 28.0).then(28.0, last);
    let open = || {
        phrase(grid("..x...x...x...x. ..x...x...x...x.", 46, 0.25), grid("..x...x...x..xx.", 46, 0.25))
    };
    let ticks = || {
        let two = grid("x-.ox-.ox-.ox-.o x-.ox-.ox-.oo-xo", 42, 0.25);
        phrase(two, grid("x-.ox-.oxo.oX...", 42, 0.25)).vel(0.75).human(0.004, 0.12, 4).swing(0.25, 0.07)
    };
    let shaker = || grid("-ox--ox--ox--oxo", 70, 0.25).times(8, 4.0).vel(0.8).human(0.005, 0.15, 6).swing(0.25, 0.07);
    s.clip(hats, 12.0, 4.0, "Offbeats", 4.0, open().cut(0.0, 16.0));
    for at in [16.0, LINE, 32.0, DROP, TWO, 64.0, FOUR, 97.0] {
        s.clip(hats, at, 8.0, "Offbeats and ticks", 8.0, open().with(ticks()));
    }
    s.clip(hats, 44.0, 3.5, "Ticks", 4.0, ticks().cut(0.0, 16.0).vel(0.6));
    s.clip(hats, 105.0, 8.0, "Offbeats, ticks, shaker", 8.0, open().with(ticks()).with(shaker()));
    s.clip(hats, LEAVING, 4.0, "Offbeats", 4.0, open().cut(0.0, 16.0));

    let claps = s.synth("Claps", "kit.nine", "", 0.07);
    s.tweak(claps, &[("room", 0.16), ("room size", 0.6), ("glue", 0.1), ("snare tune", -1.0)]);
    let eq = s.fx(claps, "eq", "");
    s.set(eq, &[("low cut", 180.0), ("freq 3", 3200.0), ("gain 3", -1.5)]);
    s.route(claps, b.drums);
    s.send(claps, b.hall, -14.0);
    let clap = || {
        let main = grid("....x.......x... ....x.......x...", 39, 0.25);
        let ghosts = grid("......-..-...... .......-.-....-o", 39, 0.25).vel(0.55);
        let under = grid("....o.......o... ....o.......o..-", 40, 0.25).vel(0.7);
        let two = main.with(ghosts).with(under);
        let last = grid("....x.......x..x", 39, 0.25).with(grid("....o..-.-..o.-.", 40, 0.25).vel(0.7));
        phrase(two, last).human(0.005, 0.08, 9).at(0.006)
    };
    s.clip(claps, 20.0, 4.0, "Clap and ghosts", 4.0, clap().cut(16.0, 32.0));
    s.clip(claps, 52.0, 4.0, "Clap and ghosts", 4.0, clap().cut(16.0, 32.0));
    for at in [LINE, 32.0, TWO, 64.0, FOUR, 97.0, 105.0] {
        s.clip(claps, at, 8.0, "Clap and ghosts", 8.0, clap());
    }
    s.clip(claps, LEAVING, 2.0, "Clap and ghosts", 2.0, clap().cut(0.0, 8.0));

    let ride_t = s.synth("Ride", "kit.nine", "", 0.14);
    s.tweak(ride_t, &[("cymbals decay", 0.7), ("room", 0.06), ("glue", 0.0)]);
    let eq = s.fx(ride_t, "eq", "");
    s.set(eq, &[("low cut", 500.0), ("freq 4", 4200.0), ("gain 4", -4.0), ("high freq", 9000.0), ("high gain", 1.0)]);
    s.route(ride_t, b.drums);
    let ride_bar = || grid("x.o.X.o.x.o.X.o.", 51, 0.25).human(0.003, 0.08, 2);
    s.clip(ride_t, 64.0, 7.5, "Ride", 1.0, ride_bar().vel(0.75));
    s.clip(ride_t, FOUR, 16.0, "Ride", 1.0, ride_bar());
    s.clip(ride_t, 105.0, 8.0, "Ride and bell", 1.0, ride_bar().with(grid("...o..o...o..o..", 53, 0.25).vel(0.7)));

    // Rolls and fills.
    let rolls = s.synth("Rolls", "kit.nine", "", 0.09);
    s.tweak(rolls, &[("room", 0.2), ("room size", 0.7), ("snare", -2.0)]);
    let eq = s.fx(rolls, "eq", "");
    s.set(eq, &[("low cut", 220.0)]);
    s.automate(rolls, eq, "low cut", &[(44.0, 160.0), (47.9, 900.0), (48.0, 180.0), (84.0, 160.0), (87.9, 1100.0), (88.0, 180.0)]);
    s.route(rolls, b.drums);
    s.send(rolls, b.hall, -12.0);
    let roll = grid("x...x...x...x... x...x...x...x.x. x.x.x.x.x.x.x.x. xxxxxxxxxxxx....", 38, 0.25).swell(0.35, 1.0);
    s.clip(rolls, 44.0, 4.0, "Roll", 4.0, roll.clone());
    s.clip(rolls, 84.0, 4.0, "Roll", 4.0, roll);
    let toms = grid("..........x..x.x", 47, 0.25).with(grid("............x.x.", 43, 0.25));
    for at in [31.0, 63.0, 96.0, 104.0] {
        s.clip(rolls, at, 1.0, "Tom fill", 1.0, toms.clone().vel(0.85));
    }
    for (at, v) in [(DROP, 0.8), (FOUR, 0.95), (97.0, 0.6), (105.0, 0.85)] {
        s.clip(rolls, at, 1.0, "Crash", 1.0, grid("X", 49, 0.25).vel(v));
    }
    s.clip(rolls, 23.5, 0.5, "Pick-up", 1.0, grid("..-o.oxx", 38, 0.25));
    s.clip(rolls, 71.0, 0.75, "Pick-up", 1.0, grid("..-...o...-o", 38, 0.25));

    for (t, gain) in [(hats, -4.2), (claps, -3.5), (ride_t, -7.0), (rolls, -8.0)] {
        s.mix(t, gain, 0.0);
    }
}

/// Percussion that counts to three and to five while the kick counts to four.
fn metal(s: &mut Composer, b: &Buses) {
    let threes = s.synth("Threes", "kit.metal", "", 0.17);
    s.tweak(threes, &[("percussion tune", 3.0), ("snare tune", 2.0), ("room", 0.12), ("drive", 0.2)]);
    let ring = s.fx(threes, "freqshift", "Bell metal");
    s.set(ring, &[("mix", 0.3), ("feedback", 0.2), ("shift", 20.0)]);
    s.automate(threes, ring, "shift", &[(24.0, 0.0), (40.0, 180.0), (48.0, 40.0), (72.0, 260.0), (89.0, 60.0), (113.0, 420.0), (120.0, 20.0)]);
    let f = s.fx(threes, "filter", "");
    s.set(f, &[("character", 1.0), ("type", 1.0), ("cutoff", 900.0), ("resonance", 0.35), ("movement", 0.9), ("cycle", 0.0), ("touch", 0.0), ("shape", 1.0), ("stereo", 0.4), ("output", 4.0)]);
    s.automate(threes, f, "cutoff", &[(24.0, 500.0), (40.0, 2400.0), (48.0, 800.0), (72.0, 3000.0), (89.0, 1200.0), (113.0, 3600.0), (120.0, 500.0)]);
    s.route(threes, b.drums);
    s.send(threes, b.echo, -9.0);
    let three = || grid("x..o..x..-..", 37, 0.25).with(grid("...-.....o..", 56, 0.25));
    s.clip(threes, LINE, 16.0, "Three against four", 0.75, three());
    s.clip(threes, STEAM, 5.0, "Three against four", 0.75, three().vel(0.6));
    s.clip(threes, DROP, 24.0, "Three against four", 0.75, three());
    s.clip(threes, FOUR, 28.0, "Three against four", 0.75, three());
    s.mix(threes, -4.5, -0.45);

    let fives = s.synth("Fives", "kit.tight", "ticks", 0.20);
    s.tweak(fives, &[("percussion decay", 0.5), ("room", 0.1)]);
    let eq = s.fx(fives, "eq", "");
    s.set(eq, &[("low cut", 300.0)]);
    s.route(fives, b.drums);
    s.send(fives, b.echo, -12.0);
    s.send(fives, b.hall, -14.0);
    let five = || {
        grid("x....o....x....o....", 76, 0.25)
            .with(grid("...o....-....o....x.", 77, 0.25))
            .with(grid("..-....-....-....-..", 62, 0.25))
    };
    s.clip(fives, 32.0, 8.0, "Five against four", 1.25, five());
    s.clip(fives, 60.0, 12.0, "Five against four", 1.25, five());
    s.clip(fives, 97.0, 20.0, "Five against four", 1.25, five());
    s.mix(fives, -4.5, 0.45);
}

// ---- the machines --------------------------------------------------------------

fn first_machine(s: &mut Composer, b: &Buses, kick: u64) {
    let t = s.synth("Line", "squelch", "silver box", 0.33);
    let box_ = s.p.make_device(&ladder::leaky_squelch());
    let id = box_.id;
    s.track(t).instrument = Some(box_);
    s.set(id, &[("push", 0.55), ("accent", 0.6), ("length", 1.6), ("release", 0.03), ("bite", 0.9), ("level", 0.0)]);

    // Long arcs. Every section starts lower than the last one ended, and
    // higher than the last one started.
    s.automate(t, id, "cutoff", &[
        (0.0, 260.0), (8.0, 220.0), (16.0, 280.0), (24.0, 360.0), (32.0, 560.0), (40.0, 980.0),
        (41.0, 620.0), (44.0, 300.0), (47.75, 2200.0), (48.0, 460.0), (56.0, 760.0), (64.0, 620.0), (71.0, 1500.0),
        (72.0, 420.0), (81.9, 300.0), (82.0, 380.0), (88.0, 1000.0), (88.05, 560.0), (89.0, 600.0), (97.0, 760.0), (105.0, 900.0), (112.5, 2100.0),
        (113.0, 1000.0), (121.0, 200.0),
    ]);
    s.automate(t, id, "resonance", &[
        (0.0, 0.5), (16.0, 0.62), (24.0, 0.7), (40.0, 0.82), (47.5, 0.95), (48.0, 0.76), (71.0, 0.88), (72.0, 0.8),
        (82.0, 0.6), (88.0, 0.86), (97.0, 0.82), (112.0, 0.96), (113.0, 0.85), (121.0, 0.6),
    ]);
    s.automate(t, id, "env mod", &[
        (0.0, 0.3), (24.0, 0.42), (40.0, 0.58), (48.0, 0.5), (72.0, 0.66), (82.0, 0.35), (88.0, 0.62), (105.0, 0.66), (113.0, 0.6), (121.0, 0.25),
    ]);
    s.automate(t, id, "decay", &[
        (0.0, 0.18), (24.0, 0.2), (32.0, 0.34), (40.0, 0.6), (44.0, 0.16), (48.0, 0.24), (64.0, 0.42), (72.0, 0.8),
        (88.0, 0.3), (97.0, 0.26), (105.0, 0.45), (113.0, 0.7), (121.0, 0.14),
    ]);
    s.automate(t, id, "dirt", &[
        (0.0, 0.1), (24.0, 0.14), (40.0, 0.24), (48.0, 0.28), (72.0, 0.36), (82.0, 0.08), (88.0, 0.3), (105.0, 0.42), (112.9, 0.6), (113.0, 0.35), (121.0, 0.1),
    ]);
    s.automate(t, id, "growl", &[(0.0, 0.0), (60.0, 0.0), (71.9, 0.55), (72.0, 0.0), (88.0, 0.0), (96.0, 0.25), (105.0, 0.4), (112.9, 0.8), (113.0, 0.4), (117.0, 0.0)]);

    let eq = s.fx(t, "eq", "");
    s.set(eq, &[("low cut", 75.0), ("freq 1", 230.0), ("gain 1", -3.5), ("freq 2", 1000.0), ("gain 2", 3.5), ("freq 4", 3600.0), ("gain 4", -3.0), ("q 4", 0.9), ("high cut", 9000.0)]);
    // Liquid in the breakdown, dry in front of the kick.
    let phaser = s.fx(t, "phaser", "One bar round");
    s.automate(t, phaser, "mix", &[(0.0, 0.0), (36.0, 0.0), (44.0, 0.5), (47.9, 0.5), (48.0, 0.0), (72.0, 0.25), (88.0, 0.35), (88.01, 0.0), (113.0, 0.0), (119.0, 0.5)]);
    let stutter = s.fx(t, "stutter", "Hands only");
    s.set(stutter, &[("every", 0.0), ("slice", 3.0)]);
    press(s, t, stutter, "repeat", &[(39.75, 40.0), (47.5, 48.0), (63.75, 64.0), (96.75, 97.0), (112.5, 113.0)]);
    // The G before the lights stays in the air.
    let freeze = s.fx(t, "freeze", "Pedal");
    s.set(freeze, &[("catch every", 0.0), ("drift", 0.3), ("low cut", 180.0), ("high cut", 3200.0), ("held", -4.0)]);
    press(s, t, freeze, "freeze", &[(72.05, 83.9)]);
    s.automate(t, freeze, "held", &[(0.0, -4.0), (76.0, -4.0), (83.5, -30.0)]);
    pump(s, t, kick, 0.5, 0.11);
    s.route(t, b.house);
    s.send(t, b.echo, -16.0);
    s.send(t, b.hall, -20.0);
    s.lane(t, Target::Send(0), &[
        (0.0, -14.0), (40.0, -14.0), (44.0, -4.0), (47.9, -3.0), (48.0, -18.0), (71.0, -16.0), (72.0, -4.0), (76.0, -8.0),
        (87.9, -6.0), (88.0, -40.0), (89.0, -18.0), (105.0, -13.0), (113.0, -10.0), (121.0, -3.0),
    ]);
    s.lane(t, Target::Send(1), &[(0.0, -18.0), (40.0, -18.0), (44.0, -9.0), (47.9, -8.0), (48.0, -22.0), (72.0, -8.0), (87.9, -10.0), (88.0, -40.0), (89.0, -20.0), (121.0, -8.0)]);

    let whole = line(&[CALL, REPLY, CALL, CLIMB]);
    s.clip(t, 4.0, 4.0, "One note", 1.0, line(&[ONE_NOTE]));
    s.clip(t, DOOR, 8.0, "Two notes", 1.0, line(&[TWO_NOTES]));
    s.clip(t, 16.0, 8.0, "And an F", 1.0, line(&[THE_F]));
    s.clip(t, LINE, 4.0, "Almost", 2.0, line(&[THE_F, CALL]));
    s.clip(t, 28.0, 12.0, "The whole line", 4.0, whole.clone());
    s.clip(t, STEAM, 4.0, "In steam", 2.0, line(&[CALL, REPLY]));
    s.clip(t, 44.0, 4.0, "One note again", 1.0, line(&["g2:.25 . g3! .  g2 . g3! .  g2 . g3! .  g2 . g3! . "]));
    let leaping = line(&[LEAP, REPLY, LEAP, CLIMB]);
    s.clip(t, DROP, 16.0, "The whole line", 4.0, whole.clone());
    s.clip(t, 64.0, 8.0, "Leaping", 4.0, leaping.clone());
    s.clip(t, LIGHTS, 0.5, "Held", 1.0, mel("g3:.75! g3:.25~"));
    // The tune in daylight: B instead of B♭ for two bars, then back.
    s.clip(t, 82.0, 2.0, "The line in major", 2.0, line(&[
        "g2:.25 . . g3!  g2~ . b3! g3~  e2 . g3! .  f#2 f#3! . g2? ",
        "g2:.25 . . g3!  g2~ . b3! .  e2 . a3! g3~  . f#3! e3~ d2 ",
    ]));
    s.clip(t, 84.0, 4.0, "Coming back", 4.0, line(&[TWO_NOTES, THE_F, CALL, "g2:.25 g2? . g3!  g2~ . a#3! g3~  g2! g3! g2! g3!  . . . . "]));
    s.clip(t, ALONE, 1.0, "Alone", 1.0, line(&["g2:.25 g2? . g3!  g2~ . a#3! g3~  g2 g2? g#3! g3~  . . . . "]));
    s.clip(t, FOUR, 8.0, "The whole line", 4.0, whole);
    s.clip(t, 97.0, 8.0, "Leaping", 4.0, leaping);
    s.clip(t, 105.0, 8.0, "Pouring", 4.0, line(&[RAIN, REPLY, RAIN, POUR]));
    s.clip(t, LEAVING, 4.0, "And an F", 1.0, line(&[THE_F]));
    s.clip(t, 117.0, 4.0, "Two notes", 1.0, line(&[TWO_NOTES]));
    s.clip(t, DAWN, 3.0, "One note", 1.0, line(&[ONE_NOTE]));
    s.mix(t, -4.0, -0.06);
    // The wider the filter opens, the more the fader gives way to the kick.
    ride(s, t, &[(0.0, 0.0), (64.0, 0.0), (71.0, -0.8), (72.0, 0.0), (97.0, -0.5), (105.0, -1.8), (112.5, -2.8), (113.0, 0.0)]);
}

fn second_machine(s: &mut Composer, b: &Buses, kick: u64) {
    let t = s.synth("Answer", "squelch", "rubber square", 0.42);
    let id = s.instrument(t);
    s.set(id, &[("decay", 0.22), ("resonance", 0.8), ("dirt", 0.2), ("length", 0.5)]);
    s.automate(t, id, "cutoff", &[(56.0, 300.0), (72.0, 1300.0), (89.0, 420.0), (105.0, 900.0), (113.0, 2200.0), (117.0, 400.0)]);
    s.automate(t, id, "env mod", &[(56.0, 0.35), (72.0, 0.6), (89.0, 0.45), (113.0, 0.65), (117.0, 0.3)]);
    let eq = s.fx(t, "eq", "");
    s.set(eq, &[("low cut", 260.0), ("freq 4", 3300.0), ("gain 4", -2.0), ("high cut", 8000.0)]);
    let ph = s.fx(t, "phaser", "Slow planet");
    s.set(ph, &[("mix", 0.3)]);
    pump(s, t, kick, 0.45, 0.13);
    s.route(t, b.house);
    s.send(t, b.echo, -9.0);
    s.send(t, b.hall, -16.0);
    let answers = || line(&[ANSWER, ANSWER, ANSWER, ANSWER_TURN]);
    s.clip(t, TWO, 8.0, "The answer", 2.0, acid(ANSWER));
    s.clip(t, 64.0, 8.0, "The answer, longer", 8.0, answers());
    s.clip(t, 97.0, 16.0, "The answer, longer", 8.0, answers());
    s.clip(t, LEAVING, 2.0, "The answer", 2.0, acid(ANSWER));
    s.mix(t, -5.0, 0.4);
}

/// The bass that moves in the last third, so that the line, which doesn't,
/// changes its meaning.
fn undertow(s: &mut Composer, b: &Buses, kick: u64) {
    let t = s.synth("Undertow", "subline", "rolling dark", 0.68);
    s.tweak(t, &[("width", 0.0)]);
    let eq = s.fx(t, "eq", "");
    s.set(eq, &[("low cut", 27.0), ("high cut", 1600.0)]);
    pump(s, t, kick, 0.95, 0.12);
    s.route(t, b.house);
    // Never on the kick.
    let roll = |key: u8| grid(".oxx.oxx.oxx.oxx", key, 0.25).gate(0.85);
    let still = roll(31).times(8, 4.0);
    let mut moving = Notes::new();
    for (i, key) in [31, 31, 27, 27, 32, 32, 36, 26].into_iter().enumerate() {
        moving = moving.then(i as f64 * 4.0, roll(key));
    }
    s.clip(t, 64.0, 7.75, "On G", 8.0, still.clone());
    s.clip(t, FOUR, 8.0, "On G", 8.0, still);
    s.clip(t, 97.0, 16.0, "G, E♭, A♭, C, D", 8.0, moving);
    s.mix(t, -7.0, 0.0);
}

// ---- chords ------------------------------------------------------------------------

fn chords(s: &mut Composer, b: &Buses, kick: u64) {
    // Dark stabs, three to the bar.
    let stab = s.synth("Stabs", "haze", "paper planes", 0.62);
    s.tweak(stab, &[("space", 0.1), ("thin", 220.0)]);
    let id = s.instrument(stab);
    s.automate(stab, id, "cutoff", &[(32.0, 500.0), (40.0, 1500.0), (56.0, 600.0), (72.0, 2200.0), (97.0, 900.0), (113.0, 3800.0)]);
    let ph = s.fx(stab, "phaser", "Slow planet");
    s.set(ph, &[("mix", 0.4)]);
    pump(s, stab, kick, 0.6, 0.18);
    s.route(stab, b.house);
    s.send(stab, b.echo, -5.0);
    s.send(stab, b.hall, -10.0);
    let hits = |keys: &[u8], pattern: &str| -> Notes { keys.iter().flat_map(|k| grid(pattern, *k, 0.25)).collect() };
    let gm: &[u8] = &[55, 58, 62, 65];
    let dub = hits(gm, "...x..o......... ......x..o......").gate(1.2);
    s.clip(stab, 32.0, 8.0, "Gm7", 2.0, dub.clone());
    s.clip(stab, 64.0, 7.5, "Gm7", 2.0, dub);
    // The same four fingers over G, E♭, A♭, C and D; only one or two move.
    let (eb, high): (&[u8], &[u8]) = (&[55, 58, 62, 63], &[55, 58, 60, 63]);
    let mut turn = Notes::new();
    for (i, keys) in [gm, gm, eb, eb, high, high, high, high].into_iter().enumerate() {
        turn = turn.then(i as f64 * 4.0, hits(keys, "...x..x...o..x.."));
    }
    s.clip(stab, 97.0, 16.0, "Gm7, E♭maj7, A♭maj9, Cm7, D7sus", 8.0, turn);
    s.mix(stab, -3.5, 0.0);

    let pad = s.synth("Lights", "haze", "soft horizon", 0.76);
    s.tweak(pad, &[("attack", 1.2), ("release", 2.0), ("thin", 60.0)]);
    let id = s.instrument(pad);
    s.automate(pad, id, "cutoff", &[(73.0, 700.0), (82.0, 2600.0), (84.0, 1800.0), (87.9, 6500.0), (120.0, 2600.0)]);
    s.clip(pad, 74.0, 14.0, "Five lights on one G", 14.0, lights());
    let chord = |keys: &[u8], len: f64| -> Notes { keys.iter().map(|k| innards_song::Note::new(0.0, len, *k, 0.6)).collect() };
    s.clip(pad, 120.0, 4.5, "Em9", 5.0, chord(&[40, 52, 59, 62, 67, 71], 18.0).strum(0.08));
    s.mix(pad, -11.0, 0.0);
    ride(s, pad, &[(74.0, -4.0), (78.0, -1.0), (86.0, 1.0), (88.0, 0.0)]);

    let lamp = s.synth("Lamp", "glass", "frost pad", 0.82);
    let echo = s.fx(lamp, "echo", "Dark river");
    s.set(echo, &[("mix", 0.25)]);
    let hall = s.fx(lamp, "hall", "Pad halo");
    s.set(hall, &[("mix", 0.35)]);
    s.clip(lamp, 74.0, 14.0, "The tune, eight times slower", 14.0, mel(LAMP));
    s.clip(lamp, 121.0, 3.5, "F♯", 4.0, mel("d5:3 f#5:9"));
    s.mix(lamp, -12.5, 0.0);
}

// ---- weather ------------------------------------------------------------------------

fn weather(s: &mut Composer, b: &Buses) {
    // Drops from the ceiling, five steps apart, falling into the echo.
    let drips = s.synth("Drips", "glass", "crystal bell", 0.47);
    s.tweak(drips, &[("decay 1", 0.5), ("chorus", 0.0)]);
    s.route(drips, b.house);
    s.send(drips, b.echo, -4.0);
    s.send(drips, b.hall, -6.0);
    let drops = || mel("g5:1.25 d6? . a#5 . | d6:1.25? . g5 . f6? | . a#5?:1.25 . d6 .").gate(0.2).human(0.02, 0.2, 5);
    s.clip(drips, 16.0, 8.0, "Drops", 4.6875, drops());
    s.clip(drips, STEAM, 7.0, "Drops", 4.6875, drops());
    s.clip(drips, 64.0, 8.0, "Drops", 4.6875, drops());
    s.clip(drips, 72.0, 2.0, "Drops", 4.6875, drops().vel(0.8));
    s.clip(drips, 88.75, 0.25, "One drop", 1.0, mel("d6:.25!"));
    s.clip(drips, 105.0, 14.0, "Drops", 4.6875, drops());
    s.mix(drips, -10.0, -0.2);

    let steel = s.synth("Steel", "tangle", "bowed wire", 0.90);
    let id = s.instrument(steel);
    s.automate(steel, id, "chaos", &[(0.0, 0.2), (40.0, 0.6), (48.0, 0.3), (72.0, 0.8), (113.0, 0.4), (121.0, 0.9)]);
    let eq = s.fx(steel, "eq", "");
    s.set(eq, &[("low cut", 180.0), ("freq 4", 3000.0), ("gain 4", -3.0)]);
    s.route(steel, b.house);
    s.send(steel, b.hall, -8.0);
    s.clip(steel, DOOR, 16.0, "Girders", 8.0, mel("g3:16 (g3 d4):16"));
    s.clip(steel, STEAM, 8.0, "Girders, closer", 8.0, mel("(g3 c#4):16 (g#3 d4):15"));
    s.clip(steel, TWO, 16.0, "Girders", 8.0, mel("g3:16 (g3 d4):16"));
    s.clip(steel, LEAVING, 8.0, "Girders", 8.0, mel("(g3 d4):16 g3:15"));
    s.mix(steel, -13.0, 0.1);

    // Outside, straight to the master: the wall doesn't touch it.
    let rain = s.audio("Rain", 0.55);
    let sec = s.p.tempo[0].bpm / 60.0 / 4.0;
    let bars = 7.0 * sec;
    for (from, to) in [(0.0, 8.2), (72.0, 76.0), (120.5, END)] {
        let mut at = from;
        while at < to {
            let id = s.sample(rain, at, bars.min(to - at), "factory/fx/rain", 0.0);
            if let Some(c) = s.p.clip_mut(id)
                && let innards_song::Content::Audio(a) = &mut c.content
            {
                (a.fade_in, a.fade_out) = (0.5, 0.5);
            }
            at += bars - 0.5 * sec;
        }
    }
    s.mix(rain, -8.0, 0.0);
    ride(s, rain, &[(0.0, -20.0), (0.6, 0.0), (6.0, 0.0), (8.0, -3.0), (8.2, -30.0), (72.0, -30.0), (73.0, -4.0), (76.0, -30.0), (120.5, -30.0), (121.0, 0.0), (124.0, 0.0), (END, -40.0)]);

    // Sweeps and impacts; each lands on a downbeat.
    let sweeps = s.audio("Sweeps", 0.95);
    let phaser = s.fx(sweeps, "phaser", "Slow planet");
    s.set(phaser, &[("mix", 0.35)]);
    s.route(sweeps, b.house);
    s.send(sweeps, b.hall, -12.0);
    let until = |s: &mut Composer, bar: f64, seconds: f64, name: &str, gain: f32| {
        s.sample(sweeps, bar - seconds * sec, seconds * sec, name, gain);
    };
    until(s, DOOR, 1.9, "factory/fx/reverse crash", -4.0);
    until(s, LINE, 4.0, "factory/fx/riser air 4s", -8.0);
    until(s, DROP, 8.0, "factory/fx/riser air 8s", -9.0);
    until(s, 64.0, 1.9, "factory/fx/reverse crash", -8.0);
    until(s, 74.0, 2.5, "factory/fx/reverse pad", -6.0);
    until(s, ALONE, 8.0, "factory/fx/riser air 8s", -8.5);
    until(s, 97.0, 1.9, "factory/fx/reverse crash", -7.0);
    until(s, 105.0, 4.0, "factory/fx/riser air 4s", -8.0);
    let hits = s.audio("Impacts", 0.98);
    s.route(hits, b.house);
    s.send(hits, b.hall, -10.0);
    for (bar, bars, name, gain) in [
        (DOOR, 2.0, "factory/fx/impact metal", -8.0),
        (STEAM, 1.7, "factory/fx/downer air", -8.0),
        (DROP, 2.0, "factory/fx/impact deep", -9.0),
        (LIGHTS, 2.0, "factory/fx/impact metal", -8.0),
        (FOUR, 2.0, "factory/fx/impact deep", -8.0),
        (105.0, 1.5, "factory/fx/impact wide", -10.0),
        (LEAVING, 1.7, "factory/fx/downer air", -9.0),
        (121.0, 2.0, "factory/fx/impact metal", -9.0),
    ] {
        s.sample(hits, bar, bars, name, gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_do_not_cover_each_other() {
        let p = build();
        for t in p.tracks.iter().filter(|t| t.name != "Rain") {
            let mut c: Vec<_> = t.clips.iter().map(|c| (c.start, c.end(), &c.name)).collect();
            c.sort();
            for w in c.windows(2) {
                assert!(w[0].1 <= w[1].0, "{}: {} runs into {}", t.name, w[0].2, w[1].2);
            }
        }
    }

    #[test]
    fn slides_have_something_to_slide_from() {
        for text in [CALL, REPLY, CLIMB, LEAP, RAIN, POUR, TWO_NOTES, THE_F, ANSWER, ANSWER_TURN] {
            let n = acid(text);
            for w in n.windows(2).filter(|w| w[1].slide) {
                assert_eq!(w[0].end(), w[1].start, "{text}");
                assert_ne!(w[0].key, w[1].key, "a slide to the same key ends the note: {text}");
            }
            assert!(n.iter().all(|n| (29..=79).contains(&n.key)));
        }
    }
}
