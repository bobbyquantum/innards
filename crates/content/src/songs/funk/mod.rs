//! Shoes in Hand: disco funk played by a band.
//!
//! `groove` is how the players sit in the beat, `parts` is what they play,
//! `rewire` opens two of their instruments, and this file puts the band on
//! stage, tells them when to come in and mixes them.

mod groove;
mod parts;
mod rewire;

use std::sync::Arc;

use innards_song::{Point, Project, Target, TempoPoint, beats};

use super::Song;
use crate::Composer;
use crate::compose::{Notes, Shape, mel};
use groove::*;
use parts::*;

pub const SONG: Song = Song {
    id: "funk",
    title: "Shoes in Hand",
    style: "Disco funk",
    blurb: "A nine-piece band at two in the morning. Open the clavi: its wah pedal was moved inside the voice, so every key has its own.",
    hue: 0.1,
    build,
};

// Where the sections start, in bars.
const LICK: f64 = 0.0;
const GROOVE: f64 = 2.0;
const THEME_1: f64 = 10.0;
const CLIMB_1: f64 = 18.0;
const CHORUS_1: f64 = 22.0;
const THEME_2: f64 = 30.0;
const CLIMB_2: f64 = 38.0;
const CHORUS_2: f64 = 42.0;
const AWAY: f64 = 50.0;
const BREAK: f64 = 58.0;
const SOLO_1: f64 = 70.0;
const SOLO_2: f64 = 74.0;
const OUT_1: f64 = 78.0;
const OUT_2: f64 = 86.0;
const LAST: f64 = 94.0;
const END: f64 = 96.0;

/// The stage: who is on which track.
struct Band {
    kick: u64,
    snare: u64,
    hats: u64,
    claps: u64,
    hands: u64,
    bass: u64,
    guitar: u64,
    ticker: u64,
    clavi: u64,
    tines: u64,
    organ: u64,
    flute: u64,
    cup: u64,
    lead: u64,
    violins: u64,
    machine: u64,
    trumpets: u64,
    bones: u64,
    air: u64,
    /// Buses for drums, guitars and keys, strings and brass.
    groups: [u64; 3],
}

fn build() -> Project {
    let mut s = Composer::new("Shoes in Hand", BPM, "E", "dorian");
    s.p.notes = "The party is over, the band isn't. Listen for who is early (hats), who is late (snare, bass) and who is the clock (guitar).".into();
    for (at, name) in [
        (LICK, "Lick"),
        (GROOVE, "Groove"),
        (THEME_1, "Theme"),
        (CLIMB_1, "Climb"),
        (CHORUS_1, "Chorus"),
        (THEME_2, "Theme 2"),
        (CLIMB_2, "Climb 2"),
        (CHORUS_2, "Chorus 2"),
        (AWAY, "Far from home"),
        (BREAK, "Breakdown"),
        (SOLO_1, "Solo"),
        (OUT_1, "Everybody"),
        (OUT_2, "Everybody, louder"),
        (LAST, "Lick, last time"),
    ] {
        s.marker(at, name);
    }
    let band = stage(&mut s);
    rhythm(&mut s, &band);
    comping(&mut s, &band);
    tunes(&mut s, &band);
    hole(&mut s, OUT_2 + 3.5, OUT_2 + 4.0, &[band.violins]);
    ride_the_faders(&mut s, &band);
    s.finish()
}

/// Everybody stops, except `soloists`.
fn hole(s: &mut Composer, from: f64, to: f64, soloists: &[u64]) {
    let bar = s.bar_beats();
    // Players are never exactly on the line.
    let (from, to) = (beats(from * bar - 0.1), beats(to * bar - 0.1));
    for t in s.p.tracks.iter_mut().map(Arc::make_mut).filter(|t| !soloists.contains(&t.id)) {
        for c in t.clips.iter_mut().filter(|c| c.start < to && c.end() > from).map(Arc::make_mut) {
            let (from, to) = (from - c.start, to - c.start);
            if let Some(notes) = c.notes_mut() {
                notes.retain(|n| !(from..to).contains(&n.start));
                for n in notes.iter_mut().filter(|n| n.start < from && n.end() > from) {
                    n.len = from - n.start;
                }
            }
        }
    }
}

/// Automation: what a mixing engineer's hands do during the song.
fn ride_the_faders(s: &mut Composer, b: &Band) {
    // A band plays choruses a hair faster and doesn't notice.
    for (bar, bpm) in [(LICK, 113.0), (CHORUS_1, 114.5), (THEME_2, 114.0), (CHORUS_2, 115.0), (AWAY, 114.0), (BREAK, 113.5), (SOLO_1, 115.0), (OUT_1, 115.5), (LAST, 114.5)] {
        let tick = beats(bar * 4.0);
        s.p.tempo.retain(|t| t.tick != tick);
        s.p.tempo.push(TempoPoint::new(tick, bpm));
    }

    // Verses sit back so that choruses can step forward.
    let level = [(LICK, 0.0), (GROOVE, -2.5), (THEME_1, -2.2), (CLIMB_1, -1.5), (CHORUS_1, 0.0), (THEME_2, -1.4), (CLIMB_2, -0.8), (CHORUS_2, 0.5), (AWAY, -1.2), (BREAK, -2.0), (SOLO_1, -0.3), (OUT_1, 0.8), (OUT_2, 1.6), (LAST, 1.2)];
    for g in b.groups.into_iter().chain([b.bass]) {
        let home = s.track(g).strip.gain_db;
        steps(s, g, Target::Gain, &level.map(|(at, db)| (at, home + db)));
    }

    // Let the violins through the octave double on each answer.
    let flute = s.track(b.flute).strip.gain_db;
    for bar in [OUT_2, OUT_2 + 4.0] {
        s.lane(b.flute, Target::Gain, &[(bar + 0.2, flute), (bar + 0.32, flute - 2.5), (bar + 0.65, flute - 2.5), (bar + 0.8, flute)]);
    }

    // Brass: swells grow out of nothing, last words fall off the edge.
    let grow = [(GROOVE + 7.0, GROOVE + 7.75), (AWAY + 1.25, AWAY + 2.0), (AWAY + 3.25, AWAY + 4.0), (AWAY + 5.25, AWAY + 6.0), (BREAK + 10.0, SOLO_1)];
    let falls = [CLIMB_1 + 3.5, CLIMB_2 + 3.5, AWAY + 7.5, SOLO_2 + 3.5, OUT_1 + 7.62, OUT_2 + 7.62, END + 0.2];
    for t in [b.trumpets, b.bones] {
        let home = s.track(t).strip.gain_db;
        let mut points = vec![(0.0, home)];
        for (from, to) in grow {
            points.extend([(from - 0.01, home), (from, home - 14.0), (to - 0.03, home + 1.0), (to, home)]);
        }
        s.lane(t, Target::Gain, &points);
        let d = s.instrument(t);
        for (knob, plain, falling) in [("fall", 0.0, 8.0), ("release", 0.09, 0.45)] {
            let windows: Vec<(f64, f32)> = falls.iter().flat_map(|at| [(at - 0.03, falling), (at + 0.4, plain)]).collect();
            steps(s, t, Target::Param { device: d, name: knob.into() }, &[&[(0.0, plain)], &windows[..]].concat());
        }
    }

    // The breakdown's pedals open bar by bar, and swirl at the end.
    let d = s.instrument(b.clavi);
    s.automate(b.clavi, d, "wah position", &[(0.0, 0.1), (BREAK, 0.02), (BREAK + 11.5, 0.42), (SOLO_1, 0.12)]);
    s.automate(b.clavi, d, "phaser", &[(0.0, 0.0), (OUT_2 - 0.1, 0.0), (OUT_2, 0.6)]);
    let d = s.instrument(b.machine);
    s.automate(b.machine, d, "tone", &[(0.0, 3800.0), (BREAK + 7.9, 3800.0), (BREAK + 8.0, 700.0), (SOLO_1, 6500.0), (SOLO_2, 4200.0)]);
    // Slow rotor for the tune, fast for the last push of each chorus.
    let d = s.instrument(b.organ);
    let fast = [CHORUS_2 + 4.0, BREAK + 10.0, OUT_1 + 4.0, OUT_2 + 4.0].iter().flat_map(|at| [(*at, 1.0), (at + 4.0, 0.0)]).collect::<Vec<_>>();
    steps(s, b.organ, Target::Param { device: d, name: "fast".into() }, &fast);

    for at in [CHORUS_1, CHORUS_2, SOLO_1, OUT_1, OUT_2 + 4.0] {
        s.sample(b.air, at - 0.9, 0.9, "factory/fx/reverse crash", 0.0);
    }
}

/// Automation that jumps instead of gliding.
fn steps(s: &mut Composer, track: u64, target: Target, points: &[(f64, f32)]) {
    let bar = s.bar_beats();
    let lane = s.track(track).lane_mut(target);
    for (at, value) in points {
        lane.insert(Point { hold: true, ..Point::new(at * bar, *value) });
    }
}

fn put(s: &mut Composer, track: u64, at: f64, bars: f64, name: &str, notes: Notes, feel: &Feel) {
    s.clip(track, at, bars, name, bars, play(notes, feel));
}

// ---- drums, hands, bass -------------------------------------------------------------

fn rhythm(s: &mut Composer, b: &Band) {
    let kit = |s: &mut Composer, at: f64, bars: f64, name: &str, k: Kit| {
        put(s, b.kick, at, bars, name, k.kick, &KICK);
        put(s, b.snare, at, bars, name, k.snare, &SNARE);
        put(s, b.hats, at, bars, name, k.hats, &HATS);
    };
    kit(s, LICK, 2.0, "Together", lick_drums(false));
    kit(s, GROOVE, 8.0, "Pocket", drums(8, Beat::Pocket, Fill::Round));
    kit(s, THEME_1, 8.0, "Pocket", with_crash(drums(8, Beat::Pocket, Fill::Small)));
    kit(s, CLIMB_1, 4.0, "Climb and stop", with_crash(drums(4, Beat::Pocket, Fill::Stop)));
    kit(s, CHORUS_1, 8.0, "Chorus", with_crash(drums(8, Beat::Chorus, Fill::Round)));
    kit(s, THEME_2, 8.0, "Pocket", with_crash(drums(8, Beat::Pocket, Fill::Small)));
    kit(s, CLIMB_2, 4.0, "Climb and stop", with_crash(drums(4, Beat::Pocket, Fill::Stop)));
    kit(s, CHORUS_2, 8.0, "Chorus", with_crash(drums(8, Beat::Chorus, Fill::Round)));
    kit(s, AWAY, 8.0, "Rim and ride", with_crash(drums(8, Beat::Away, Fill::Stop)));
    // The breakdown gives the kit back piece by piece.
    put(s, b.hats, BREAK + 6.0, 2.0, "Hats creep in", drums(2, Beat::Pocket, Fill::None).hats.vel(0.6), &HATS);
    kit(s, BREAK + 8.0, 4.0, "The kit is back", drums(4, Beat::Pocket, Fill::Round));
    kit(s, SOLO_1, 4.0, "Pocket", with_crash(drums(4, Beat::Chorus, Fill::None)));
    kit(s, SOLO_2, 4.0, "Climb and stop", with_crash(drums(4, Beat::Chorus, Fill::Stop)));
    kit(s, OUT_1, 8.0, "Chorus", with_crash(drums(8, Beat::Chorus, Fill::Round)));
    kit(s, OUT_2, 8.0, "Chorus", with_crash(drums(8, Beat::Chorus, Fill::Round)));
    kit(s, LAST, 2.0, "Together", lick_drums(true));
    put(s, b.kick, END, 1.0, "And", tab(&[(36, "X")]), &KICK);
    put(s, b.snare, END, 1.0, "And", tab(&[(38, "X")]), &SNARE);
    put(s, b.hats, END, 1.0, "And", mel("(c#3 a3):4!"), &HATS);

    let claps = |bars: usize| tab(&[(39, "....X.......X...")]).times(bars, 4.0);
    for (at, bars) in [(CHORUS_1, 8), (CHORUS_2, 8), (OUT_1, 8), (OUT_2, 8)] {
        put(s, b.claps, at, bars as f64, "Two and four", claps(bars), &SNARE);
    }
    let busy = tab(&[(39, "....X..o....X.o.")]).with(tab(&[(39, "....X..o..o.X...")]).at(4.0));
    put(s, b.claps, BREAK, 12.0, "Just hands", busy.times(6, 8.0), &SNARE);

    for (at, bars, bell, tambourine) in [
        (GROOVE + 4.0, 4, false, false),
        (THEME_1, 8, false, false),
        (CLIMB_1, 4, true, false),
        (CHORUS_1, 8, false, true),
        (THEME_2, 8, false, false),
        (CLIMB_2, 4, true, false),
        (CHORUS_2, 8, false, true),
        (AWAY, 8, false, false),
        (BREAK + 4.0, 8, true, false),
        (SOLO_1, 4, true, false),
        (SOLO_2, 4, true, false),
        (OUT_1, 8, false, true),
        (OUT_2, 8, true, true),
    ] {
        let stop = [CLIMB_1, CLIMB_2, SOLO_2, AWAY].contains(&at);
        let end = bars as f64 * 4.0 - if stop { 1.75 } else { 0.0 };
        put(s, b.hands, at, bars as f64, "Congas", hands(bars, bell, tambourine).cut(0.0, end), &HANDS);
    }

    let mut bass = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.bass, at, bars, name, n, &BASS);
    bass(LICK, 2.0, "Lick", lick().up(-24));
    bass(GROOVE, 8.0, "Thumb on E", bass_vamp().times(2, 16.0));
    bass(THEME_1, 8.0, "Theme", bass_theme());
    bass(CLIMB_1, 4.0, "G to B by semitones", bass_climb());
    bass(CHORUS_1, 8.0, "Octaves", bass_chorus());
    bass(THEME_2, 8.0, "Theme, answer first", bass_theme().cut(16.0, 32.0).then(16.0, bass_theme().cut(0.0, 16.0)));
    bass(CLIMB_2, 4.0, "G to B by semitones", bass_climb());
    bass(CHORUS_2, 8.0, "Octaves", bass_chorus());
    bass(AWAY, 8.0, "Long notes, D flat", bass_bridge());
    bass(BREAK, 12.0, "Thumb on E", bass_vamp().times(3, 16.0));
    bass(SOLO_1, 4.0, "Theme", bass_theme().cut(0.0, 16.0));
    bass(SOLO_2, 4.0, "G to B by semitones", bass_climb());
    bass(OUT_1, 8.0, "Octaves", bass_chorus());
    bass(OUT_2, 8.0, "Octaves", bass_chorus());
    bass(LAST, 2.0, "Lick", last_lick().up(-24));
    bass(END, 1.0, "And", mel("e1:3.5!"));
}

fn with_crash(mut k: Kit) -> Kit {
    k.hats.retain(|n| n.start > 0);
    k.hats.extend(tab(&[(CRASH, "X")]).vel(0.85));
    k
}

// ---- guitars and keys ------------------------------------------------------------------

const SCRATCH: [&str; 4] = ["--x---xx--x---x-", "--x---x--xx---x>", "--x---xx--x-x-x-", "--x-x-x--xx---x>"];
/// In the chorus the upstrokes ring.
const UPSTROKES: [&str; 2] = ["--X_--x---X_-xx-", "--X_--x---X_--x>"];
const STRUT: [&str; 4] = ["R..-O.C.-.r.C-.c", "R..-O.C..cC.-.O-", "R..-O.C.-.r.C-.c", "R.-CO.C..cC.-.R-"];
const PADS: [&str; 2] = ["x__....x_.......", "..x_....x__....>"];
const PUSHES: [&str; 2] = ["x_____.x________", "..x____.x_____>_"];

/// Chop a part off where the band stops on beat three of the last bar.
fn stop(n: Notes, chart: Chart) -> Notes {
    n.cut(0.0, length(chart) - 1.75)
}

fn comping(s: &mut Composer, b: &Band) {
    let guitar = |chart, bars: &[&str]| comp(chart, 66, true, bars);
    let hit = || comp(&[("Em9", 4.0)], 66, true, &["X___............"]);
    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.guitar, at, bars, name, n, &GUITAR);
    part(LICK, 2.0, "Lick", lick());
    part(GROOVE + 2.0, 6.0, "Scratch", guitar(VAMP, &SCRATCH).with(guitar(VAMP, &SCRATCH).cut(0.0, 8.0).at(16.0)));
    part(THEME_1, 8.0, "Scratch", guitar(THEME, &SCRATCH).times(2, 16.0));
    part(CLIMB_1, 4.0, "Climb", stop(guitar(CLIMB, &["X--x--x-X--x--x-"]), CLIMB));
    part(CHORUS_1, 8.0, "Upstrokes", guitar(CHORUS, &UPSTROKES));
    part(THEME_2, 8.0, "Scratch", guitar(THEME, &SCRATCH).times(2, 16.0));
    part(CLIMB_2, 4.0, "Climb", stop(guitar(CLIMB, &["X--x--x-X--x--x-"]), CLIMB));
    part(CHORUS_2, 8.0, "Upstrokes", guitar(CHORUS, &UPSTROKES));
    part(AWAY, 8.0, "Sparks", stop(guitar(BRIDGE, &["....x_...---....", "......x_....x_.."]), BRIDGE));
    part(BREAK + 4.0, 8.0, "Scratch", guitar(VAMP, &SCRATCH).times(2, 16.0));
    part(SOLO_1, 4.0, "Scratch", guitar(THEME, &SCRATCH));
    part(SOLO_2, 4.0, "Climb", stop(guitar(CLIMB, &["X--x--x-X--x--x-"]), CLIMB));
    part(OUT_1, 8.0, "Upstrokes", guitar(CHORUS, &UPSTROKES));
    part(OUT_2, 8.0, "Upstrokes", guitar(CHORUS, &UPSTROKES));
    part(LAST, 2.0, "Lick", last_lick());
    part(END, 1.0, "And", hit());

    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.ticker, at, bars, name, n, &GUITAR);
    part(THEME_2, 8.0, "Ticking", ticker().times(4, 8.0).cut(0.0, 30.0));
    part(CHORUS_2, 7.0, "Ticking", ticker().times(4, 8.0).cut(0.0, 28.0));
    part(BREAK + 10.0, 2.0, "Ticking", ticker());
    part(SOLO_1, 4.0, "Ticking", ticker().times(2, 8.0));
    part(OUT_1, 7.0, "Ticking", ticker().times(4, 8.0).cut(0.0, 28.0));
    part(OUT_2, 7.0, "Ticking", ticker().times(4, 8.0).cut(0.0, 28.0));

    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.clavi, at, bars, name, n, &KEYS);
    part(LICK, 2.0, "Lick", lick());
    part(GROOVE + 4.0, 4.0, "Hambone", hambone(VAMP, &STRUT));
    part(THEME_2, 8.0, "Hambone", hambone(THEME, &STRUT).times(2, 16.0));
    part(CLIMB_2, 4.0, "Hambone", stop(hambone(CLIMB, &STRUT), CLIMB));
    part(BREAK, 12.0, "Answers", clavi_answers().times(3, 16.0));
    part(SOLO_1, 4.0, "Hambone", hambone(THEME, &STRUT));
    part(SOLO_2, 4.0, "Hambone", stop(hambone(CLIMB, &STRUT), CLIMB));
    part(OUT_2, 8.0, "Hambone", hambone(CHORUS, &STRUT));
    part(LAST, 2.0, "Lick", last_lick());

    let tines = |chart, bars: &[&str]| comp(chart, 63, true, bars);
    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.tines, at, bars, name, n, &KEYS);
    part(GROOVE + 6.0, 2.0, "Pads", tines(VAMP, &PADS).cut(0.0, 8.0));
    part(THEME_1, 8.0, "Pads", tines(THEME, &PADS).times(2, 16.0));
    part(CLIMB_1, 4.0, "Climb", stop(tines(CLIMB, &["x_____..x_____.."]), CLIMB));
    part(CHORUS_1, 8.0, "Pushes", tines(CHORUS, &PUSHES));
    part(THEME_2, 8.0, "Pads", tines(THEME, &PADS).times(2, 16.0));
    part(CLIMB_2, 4.0, "Climb", stop(tines(CLIMB, &["x_____..x_____.."]), CLIMB));
    part(CHORUS_2, 8.0, "Pushes", tines(CHORUS, &PUSHES));
    part(AWAY, 8.0, "Broken chords", stop(tines(BRIDGE, &["x_____x____x____"]).strum(0.06), BRIDGE));
    part(SOLO_1, 4.0, "Pads", tines(THEME, &PADS));
    part(SOLO_2, 4.0, "Climb", stop(tines(CLIMB, &["x_____..x_____.."]), CLIMB));
    part(OUT_1, 8.0, "Pushes", tines(CHORUS, &PUSHES));
    part(OUT_2, 8.0, "Pushes", tines(CHORUS, &PUSHES));
    part(END, 1.0, "And", comp(&[("Em9", 4.0)], 63, false, &["X_____________.."]));

    let smear = || mel("d5:.125 e5 f#5 g5 a5 b5 c6 d6").vel(0.8);
    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.organ, at, bars, name, n, &KEYS);
    part(CHORUS_2, 8.0, "Held", hold(CHORUS, 62, 0.95, 0.7));
    part(BREAK + 8.0, 4.0, "One voice climbs", hold(LADDER, 62, 0.98, 0.7).cut(0.0, 15.0).with(smear().at(15.0)));
    part(SOLO_1, 4.0, "Stabs", comp(THEME, 62, false, &["....x.......x.x.", "....x.....x....."]));
    part(OUT_1, 8.0, "Held", hold(CHORUS, 62, 0.95, 0.7).with(smear().at(31.0)));
    part(OUT_2, 8.0, "Held", hold(CHORUS, 66, 0.95, 0.75));
    part(END, 1.0, "And", hold(&[("Em9", 3.5)], 62, 1.0, 0.8));
}

// ---- flute, solo, strings, horns ----------------------------------------------------------

/// The front desks double the tune an octave up, softly.
fn octaves(tune: Notes) -> Notes {
    let above = tune.clone().up(12).vel(0.6);
    tune.with(above)
}

fn tunes(s: &mut Composer, b: &Band) {
    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.flute, at, bars, name, n.gate(0.9), &SOLO);
    part(THEME_1, 8.0, "Theme", theme());
    part(THEME_2, 8.0, "Theme, octave up", theme().up(12).vel(0.85));
    part(CHORUS_2, 8.0, "In the gaps", counter());
    part(AWAY, 7.0, "Shadow", bridge_strings().cut(0.0, 28.0).up(12).vel(0.7));
    part(OUT_1, 8.0, "In the gaps", counter());
    part(OUT_2, 8.0, "In the gaps", counter().up(12).vel(0.8));

    put(s, b.cup, THEME_2, 8.0, "Theme", theme(), &SOLO);

    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.lead, at, bars, name, n, &SOLO);
    part(SOLO_1, 8.0, "Solo", solo().gate(0.86));
    part(OUT_2, 8.0, "In the gaps", counter());

    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.violins, at, bars, name, n, &BOWS);
    part(LICK, 2.0, "Lick", lick().up(12));
    part(GROOVE + 7.0, 1.0, "Run", mel(".:3 b4:.125 c#5 d5 e5 f#5 g5 a5 b5"));
    part(THEME_1, 8.0, "Tumble", tumble("b5").at(13.5).with(tumble("a5").at(29.5)));
    part(CLIMB_1, 4.0, "Climb", climb_strings());
    part(CHORUS_1, 8.0, "Chorus", chorus());
    part(THEME_2, 8.0, "Answer", theme_answer());
    part(CLIMB_2, 4.0, "Climb", climb_strings());
    part(CHORUS_2, 8.0, "Chorus in octaves", octaves(chorus()));
    part(AWAY, 8.0, "Far from home", bridge_strings());
    part(BREAK + 8.0, 4.0, "One voice climbs", ladder_strings());
    part(SOLO_2, 4.0, "Climb", climb_strings());
    part(OUT_1, 8.0, "Chorus in octaves", octaves(chorus()));
    part(OUT_2, 8.0, "Chorus, dressed up", octaves(last_chorus()));
    part(LAST, 2.0, "Lick", last_lick().up(12));
    part(END, 1.0, "And", mel("(e5 b5 e6):.5!"));

    let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, b.machine, at, bars, name, n, &BOWS);
    part(CLIMB_1, 4.0, "Climb", stop(hold(CLIMB, 58, 0.95, 0.6), CLIMB));
    part(CHORUS_1, 8.0, "Bed", hold(CHORUS, 58, 0.97, 0.7));
    part(CLIMB_2, 4.0, "Climb", stop(hold(CLIMB, 58, 0.95, 0.6), CLIMB));
    part(CHORUS_2, 8.0, "Bed", hold(CHORUS, 58, 0.97, 0.7));
    part(AWAY, 8.0, "Bed", stop(hold(BRIDGE, 58, 0.97, 0.7), BRIDGE));
    part(BREAK + 8.0, 4.0, "One voice climbs", hold(LADDER, 58, 0.98, 0.7));
    part(SOLO_2, 4.0, "Climb", stop(hold(CLIMB, 58, 0.95, 0.6), CLIMB));
    part(OUT_1, 8.0, "Bed", hold(CHORUS, 58, 0.97, 0.7));
    part(OUT_2, 8.0, "Bed", hold(CHORUS, 58, 0.97, 0.7));

    let climb = ["X..x....X..x....", "X..x....X..x....", "X..x..x.X..x..x.", "X..x....X......."];
    let quiet = ["................", "................", "................", "..........X.X..."];
    let answers = ["................", "......x.X.......", "......x.X.......", "........X..x.xX."];
    let chorus_hits = ["................", "..........X.x...", "................", "........X..X...."];
    let louder = ["......X.........", "..........X.xX..", "......X.........", "........X..X..x."];
    for (track, center, feel) in [(b.trumpets, 69, &HORNS), (b.bones, 57, &HORNS)] {
        let brass = |chart, bars: &[&str]| comp(chart, center, true, bars);
        let mut part = |at: f64, bars: f64, name: &str, n: Notes| put(s, track, at, bars, name, n, feel);
        let octave = if track == b.bones { -12 } else { 0 };
        part(LICK, 2.0, "Lick", lick().up(octave));
        part(GROOVE + 7.0, 1.0, "Swell", hold(&[("B7#9", 3.0)], center, 1.0, 0.7).with(hold(&[("B7#9", 0.25)], center, 1.0, 1.0).at(3.25)));
        part(THEME_1, 8.0, "Two words", brass(THEME, &quiet).times(2, 16.0));
        part(CLIMB_1, 4.0, "Climb", brass(CLIMB, &climb));
        part(CHORUS_1, 8.0, "Answers", brass(CHORUS, &chorus_hits));
        part(THEME_2, 8.0, "Answers", brass(THEME, &answers).times(2, 16.0));
        part(CLIMB_2, 4.0, "Climb", brass(CLIMB, &climb));
        part(CHORUS_2, 8.0, "Answers", brass(CHORUS, &chorus_hits));
        part(AWAY, 8.0, "Swells", brass(BRIDGE, &["................", "....o___________", "................", "....o___________", "................", "....o___________", "................", "X..x....X......."]));
        part(BREAK + 8.0, 4.0, "One voice climbs", hold(LADDER, center, 0.95, 0.6).cut(8.0, 16.0).at(8.0));
        part(SOLO_1, 4.0, "Two words", brass(THEME, &quiet));
        part(SOLO_2, 4.0, "Climb", brass(CLIMB, &climb));
        part(OUT_1, 8.0, "Answers", brass(CHORUS, &louder));
        part(OUT_2, 8.0, "Answers", brass(CHORUS, &louder));
        part(LAST, 2.0, "Lick", last_lick().up(octave));
        part(END, 1.0, "And", hold(&[("Em9", 1.0)], center, 1.0, 1.0));
    }
}

// ---- the stage and the desk ------------------------------------------------------------------

fn stage(s: &mut Composer) -> Band {
    let room = s.bus("Room", 0.55);
    let repeats = s.bus("Echo", 0.58);

    let drum_bus = s.bus("Drums", 0.02);
    let players = s.bus("Rhythm players", 0.12);
    let section = s.bus("Strings and brass", 0.8);

    let kick = s.synth("Kick", "kit.tight", "dry and close", 0.0);
    let snare = s.synth("Snare and toms", "kit.room", "dry and close", 0.02);
    let hats = s.synth("Hats and cymbals", "kit.tight", "dry and close", 0.04);
    let claps = s.synth("Claps", "kit.perc", "dry and close", 0.06);
    let hands = s.synth("Hands", "kit.perc", "dry and close", 0.08);
    let bass = s.synth("Bass", "upright", "round-wound pop", 0.62);
    let guitar = s.synth("Scratch guitar", "strum", "clean single coil", 0.12);
    let ticker = s.synth("Ticking guitar", "strum", "chug", 0.15);
    let clavi = s.synth("Clavi", "clavi", "talking pedal", 0.18);
    let tines = s.synth("Tines", "tines", "suitcase sunday", 0.21);
    let organ = s.synth("Organ", "drawbar", "squabble", 0.24);
    let flute = s.synth("Flute", "wind", "silver morning", 0.42);
    let cup = s.synth("Cup trumpet", "horns", "smoke-filled cup", 0.45);
    let lead = s.synth("Solo", "prism", "torn silk", 0.9);
    let violins = s.synth("Violins", "ensemble.strings", "disco section", 0.76);
    let machine = s.synth("String machine", "silk", "winter strings", 0.81);
    let trumpets = s.synth("Trumpets", "horns", "polished chrome", 0.94);
    let bones = s.synth("Trombones", "horns", "city stabs", 0.97);
    let air = s.audio("Cymbals backwards", 0.5);

    for t in [kick, snare, hats, claps, hands] {
        s.route(t, drum_bus);
    }
    for t in [guitar, ticker, clavi, tines, organ] {
        s.route(t, players);
    }
    for t in [violins, machine, trumpets, bones] {
        s.route(t, section);
    }

    let d = s.instrument(clavi);
    rewire::wah_per_key(s.p.device_mut(d).expect("just made"));
    let d = s.instrument(guitar);
    let strings = s.p.device_mut(d).expect("just made");
    rewire::left_hand(strings);
    // Two chords' worth: a stroke stops the one before.
    strings.voice.voices = 8;

    // Faders and pans.
    for (t, db, pan) in [
        (kick, -3.5, 0.0),
        (snare, -5.0, 0.0),
        (hats, -11.5, 0.0),
        (claps, -10.5, 0.0),
        (hands, -13.0, 0.0),
        (bass, -1.0, 0.0),
        (guitar, -8.5, -0.55),
        (ticker, -1.0, 0.65),
        (clavi, -6.5, 0.4),
        (tines, -7.5, -0.15),
        (organ, -9.0, 0.1),
        (flute, -5.0, 0.05),
        (cup, -10.5, -0.1),
        (lead, -8.0, 0.0),
        (violins, -4.0, 0.0),
        (machine, -10.5, 0.0),
        (trumpets, -6.5, 0.25),
        (bones, -7.5, -0.25),
        (air, -15.0, 0.0),
    ] {
        s.mix(t, db, pan);
    }

    s.mix(drum_bus, 3.5, 0.0);
    s.mix(section, -1.5, 0.0);

    // Knobs that make the presets fit this band.
    s.tweak(kick, &[("kick decay", 0.8), ("punch", 0.25)]);
    s.tweak(snare, &[("snare decay", 0.75), ("punch", 0.2), ("toms", -2.0)]);
    s.tweak(hats, &[("hats decay", 0.6), ("cymbals", 4.0)]);
    s.tweak(hands, &[("percussion decay", 0.8)]);
    s.tweak(bass, &[("bottom", 6.0), ("position", 0.26), ("definition", -3.5), ("release", 0.05), ("slap", 0.35), ("age", 0.35)]);
    s.tweak(guitar, &[("release", 0.03), ("strum", 0.008), ("room", 0.04), ("tone", 1.0)]);
    s.tweak(ticker, &[("palm mute", 0.6), ("release", 0.05), ("level", 10.0)]);
    s.tweak(clavi, &[("wah position", 0.1), ("wah peak", 0.65), ("room", 0.05)]);
    s.tweak(tines, &[("tremolo", 0.15), ("room", 0.05), ("bark", 0.55)]);
    s.tweak(flute, &[("room", 0.12), ("air", 0.35), ("level", 1.0)]);
    s.tweak(lead, &[("cutoff", 4200.0), ("link amount", 0.5)]);
    s.tweak(violins, &[("brightness", 2.0), ("level", 3.0)]);
    s.tweak(machine, &[("attack", 0.08), ("release", 0.25)]);
    s.tweak(trumpets, &[("attack", 0.014), ("punch", 0.7), ("room", 0.15)]);
    s.tweak(bones, &[("room", 0.15), ("release", 0.1)]);

    // Everything but bass and kick keeps out of the cellar.
    let cut = |s: &mut Composer, t: u64, knobs: &[(&str, f32)]| {
        let d = s.fx(t, "eq", "");
        s.set(d, knobs);
    };
    cut(s, kick, &[("low cut", 30.0), ("low freq", 70.0), ("low gain", 3.0), ("freq 1", 330.0), ("gain 1", -4.0), ("freq 3", 3500.0), ("gain 3", 2.0)]);
    cut(s, snare, &[("low cut", 90.0), ("freq 1", 450.0), ("gain 1", -2.5), ("freq 4", 5500.0), ("gain 4", 2.5)]);
    cut(s, hats, &[("low cut", 350.0), ("high gain", 1.0)]);
    cut(s, hands, &[("low cut", 130.0)]);
    cut(s, bass, &[("low cut", 32.0), ("low freq", 110.0), ("low gain", 5.0), ("freq 1", 280.0), ("gain 1", -1.5), ("freq 2", 800.0), ("gain 2", -5.0), ("q 2", 0.5), ("freq 3", 2200.0), ("gain 3", -1.0), ("high cut", 6500.0)]);
    cut(s, guitar, &[("low cut", 220.0), ("freq 2", 700.0), ("gain 2", -2.0), ("freq 3", 2600.0), ("gain 3", -1.5)]);
    cut(s, ticker, &[("low cut", 250.0)]);
    // Palm mutes are all peak: shave them, then they can be loud enough to tick.
    let d = s.fx(ticker, "clip", "Round shoulders");
    s.set(d, &[("drive", 14.0)]);
    cut(s, clavi, &[("low cut", 150.0), ("freq 2", 900.0), ("gain 2", -2.0)]);
    cut(s, tines, &[("low cut", 140.0), ("freq 1", 300.0), ("gain 1", -3.0)]);
    cut(s, organ, &[("low cut", 180.0), ("freq 1", 350.0), ("gain 1", -2.0)]);
    cut(s, machine, &[("low cut", 170.0), ("freq 1", 320.0), ("gain 1", -2.5)]);
    cut(s, bones, &[("low cut", 110.0)]);
    cut(s, violins, &[("low cut", 200.0), ("freq 4", 3600.0), ("gain 4", -1.5)]);

    // Kick and bass are one instrument: the bass leans back 2-3 dB for every
    // kick, then a slow compressor holds it still.
    let duck = s.fx(bass, "comp", "Duck under the kick");
    s.sidechain(duck, kick);
    s.set(duck, &[("threshold", -32.0), ("ratio", 1.6), ("release", 0.09)]);
    let rails = s.fx(bass, "comp", "Bass on rails");
    s.set(rails, &[("ratio", 3.0), ("gain", 1.0)]);

    let glue = s.fx(drum_bus, "glue", "Drum room");
    s.set(glue, &[("threshold", -22.0), ("ratio", 3.0), ("attack", 0.025), ("mix", 0.6)]);
    let up = s.fx(drum_bus, "utility", "");
    s.set(up, &[("gain", 6.0)]);
    s.fx(drum_bus, "clip", "Round shoulders");
    s.fx(players, "glue", "Mix bus");
    s.fx(section, "glue", "Mix bus");

    // One small plate and one echo for everybody.
    let d = s.fx(room, "plate", "Snare plate");
    s.set(d, &[("mix", 1.0), ("low cut", 260.0), ("high cut", 9000.0)]);
    let d = s.fx(repeats, "echo", "Dotted ping-pong");
    s.set(d, &[("mix", 1.0), ("low cut", 350.0), ("feedback", 0.3), ("duck", 0.6)]);
    for (t, db) in [(snare, -7.0), (claps, -4.0), (hands, -9.0), (guitar, -20.0), (clavi, -20.0), (flute, -13.0), (cup, -12.0), (lead, -14.0), (section, -14.0)] {
        s.send(t, room, db);
    }
    for (t, db) in [(flute, -16.0), (cup, -16.0), (lead, -12.0)] {
        s.send(t, repeats, db);
    }

    let d = s.fx(innards_song::MASTER, "master", "Pop, ready to go");
    s.set(d, &[("tilt", 0.0), ("weight", 1.5), ("air", 0.0), ("glue", 0.25), ("density", 0.1), ("loudness", 5.5), ("width", 1.05)]);
    Band {
        kick,
        snare,
        hats,
        claps,
        hands,
        bass,
        guitar,
        ticker,
        clavi,
        tines,
        organ,
        flute,
        cup,
        lead,
        violins,
        machine,
        trumpets,
        bones,
        air,
        groups: [drum_bus, players, section],
    }
}
