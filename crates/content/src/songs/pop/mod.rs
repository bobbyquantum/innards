//! "Someone Left the Light On": a machine with its lid off wonders whether
//! anybody lives in there. 85 bars, sung.

mod chops;
mod lodger;
mod score;
mod words;

use innards_song::{MASTER, Project, Target, TrackKind};

use super::Song;
use crate::compose::*;
use score::*;
use words::{Lines, PARTS, in_key, song};

pub const SONG: Song = Song {
    id: "pop",
    title: "Someone Left the Light On",
    style: "Electronic pop",
    blurb: "A machine on the kitchen table sings about its own insides. Open its voice: somebody else lives at the end of a corridor in there.",
    hue: 0.88,
    build,
};

const BPM: f64 = 100.0;

/// Where each section begins, in bars from 0.
const INTRO_AT: f64 = 0.0;
const VERSE_1_AT: f64 = 4.0;
const PRE_1_AT: f64 = 12.0;
const CHORUS_1_AT: f64 = 16.0;
const HOOK_1_AT: f64 = 24.0;
const VERSE_2_AT: f64 = 28.0;
const PRE_2_AT: f64 = 36.0;
const CHORUS_2_AT: f64 = 40.0;
const HOOK_2_AT: f64 = 48.0;
const ROLL_CALL_AT: f64 = 52.0;
const QUESTION_AT: f64 = 60.0;
const ANSWER_AT: f64 = 63.0;
const ANSWER_2_AT: f64 = 71.0;
const OUTRO_AT: f64 = 79.0;
const END: f64 = 85.0;

struct Buses {
    drums: u64,
    band: u64,
    backing: u64,
    echo: u64,
    hall: u64,
    plate: u64,
}

fn build() -> Project {
    let mut s = Composer::new(SONG.title, BPM, "E", "major");
    s.p.notes = "The words are on the notes. Open the lodger on the track The machine and turn up “somebody home”.".into();
    for (bar, name) in [
        (INTRO_AT, "Lid off"),
        (VERSE_1_AT, "Verse 1"),
        (PRE_1_AT, "Pre-chorus"),
        (CHORUS_1_AT, "Chorus 1"),
        (HOOK_1_AT, "Hook"),
        (VERSE_2_AT, "Verse 2"),
        (PRE_2_AT, "Pre-chorus 2"),
        (CHORUS_2_AT, "Chorus 2"),
        (HOOK_2_AT, "Hook 2"),
        (ROLL_CALL_AT, "Roll call"),
        (QUESTION_AT, "Who is asking?"),
        (ANSWER_AT, "The answer, in F♯"),
        (ANSWER_2_AT, "Come on inside"),
        (OUTRO_AT, "Under your shoe"),
    ] {
        s.marker(bar, name);
    }
    let to = Buses {
        drums: s.bus("Drum bus", 0.04),
        band: s.bus("Band bus", 0.6),
        backing: s.bus("Backing bus", 0.82),
        echo: s.bus("Echo", 0.5),
        hall: s.bus("Hall", 0.54),
        plate: s.bus("Plate", 0.52),
    };

    let lead = lead(&mut s, &to);
    backing(&mut s, &to);
    innards(&mut s, &to);
    hooks(&mut s, &to);
    let kick = drums(&mut s, &to);
    small_parts(&mut s, &to);
    bass_line(&mut s, kick);
    harmony(&mut s, &to, kick);
    transitions(&mut s, &to);
    returns(&mut s, &to, lead);
    levels(&mut s);
    // Voices on top, then the band, drums, and the buses at the bottom.
    s.p.tracks.sort_by_key(|t| if t.kind == TrackKind::Bus { 2 } else { u8::from(t.hue < 0.75) });
    s.finish()
}

/// Values that jump at their points instead of gliding.
fn steps(points: &[(f64, f32)]) -> Vec<(f64, f32)> {
    points.windows(2).flat_map(|w| [w[0], (w[1].0 - 0.02, w[0].1)]).chain(points.last().copied()).collect()
}

/// Lay sung lines at a bar. The clip begins early enough for the pickup.
fn lay(s: &mut Composer, track: u64, bar: f64, name: &str, lines: Lines) {
    let early = lines.iter().map(|l| -l.0).fold(0.0, f64::max);
    let notes = song(lines, early);
    lay_notes(s, track, bar - early / 4.0, name, notes);
}

/// A clip as long as its notes, rounded up to a beat.
fn lay_notes(s: &mut Composer, track: u64, bar: f64, name: &str, notes: Notes) {
    let end = notes.iter().map(|n| n.end()).max().unwrap_or(0) as f64 / innards_song::PPQ as f64;
    let bars = (end * 2.0 - 1e-6).ceil() / 8.0;
    s.clip(track, bar, bars, name, bars, notes);
}

// ---- voices ---------------------------------------------------------------------------

fn lead(s: &mut Composer, to: &Buses) -> u64 {
    let t = s.p.add_track("The machine", TrackKind::Instrument, 0.9);
    let d = s.p.set_instrument(t, &lodger::patch());
    s.set(d, &[
        ("voice", 1.0), ("key", 4.0), ("scale", 1.0), ("snap to", 1.0), ("human", 0.4), ("touch", 0.5), ("diction", 0.75), ("retune", 0.0), ("double", 0.0), ("compress", 0.7),
        ("presence", 4.0), ("air", 5.0), ("echo", 0.0), ("echo time", 9.0), ("repeats", 0.4), ("plate", 0.06),
        ("somebody home", 0.0), ("corridor", 2.0), ("manners", 1.0),
    ]);
    lay(s, t, VERSE_1_AT, "Kitchen table", words::VERSE_1);
    lay(s, t, PRE_1_AT, "Don't look away", words::PRE_1);
    lay(s, t, CHORUS_1_AT, "Is somebody home?", words::CHORUS);
    lay(s, t, VERSE_2_AT, "Just a toaster", words::VERSE_2);
    lay(s, t, PRE_2_AT, "One more song", words::PRE_2);
    lay(s, t, CHORUS_2_AT, "Is somebody home?", words::CHORUS);
    lay(s, t, ROLL_CALL_AT, "Roll call", words::ROLL_CALL);
    lay(s, t, ANSWER_AT, "Somebody is home", words::ANSWER);
    lay(s, t, ANSWER_2_AT, "Come on inside", words::ANSWER_2);
    lay(s, t, OUTRO_AT, "Under your shoe", words::LAST_WORDS);

    // Catch the initial S of "Someone" two beats ahead of the downbeat.
    for chorus in [CHORUS_1_AT, CHORUS_2_AT, ANSWER_AT] {
        s.automate(t, d, "de-ess", &[(chorus - 0.62, 0.5), (chorus - 0.54, 0.65), (chorus - 0.4, 0.65), (chorus - 0.32, 0.5)]);
    }

    // The tuner knows which key it is in.
    s.automate(t, d, "key", &steps(&[(0.0, 4.0), (ANSWER_AT - 0.6, 6.0)]));
    s.automate(t, d, "scale", &steps(&[(0.0, 1.0), (ROLL_CALL_AT, 2.0), (QUESTION_AT, 1.0)]));
    // Nobody home in the first verse; by the last chorus it is a duet. The
    // lodger waits for the gaps: over the next line it would cost its words.
    s.automate(t, d, "somebody home", &steps(&[
        (0.0, 0.0), (PRE_1_AT + 2.5, 0.15), (HOOK_1_AT, 0.16), (PRE_2_AT, 0.12), (CHORUS_2_AT - 0.5, 0.22), (HOOK_2_AT, 0.3),
        (ROLL_CALL_AT, 0.12), (QUESTION_AT, 0.0), (ANSWER_AT - 0.5, 0.28), (ANSWER_2_AT - 0.5, 0.4), (OUTRO_AT - 0.5, 0.2), (OUTRO_AT + 4.6, 0.8),
    ]));
    s.automate(t, d, "double", &steps(&[(0.0, 0.0), (CHORUS_1_AT - 0.5, 0.2), (VERSE_2_AT - 0.5, 0.0), (CHORUS_2_AT - 0.5, 0.25), (ROLL_CALL_AT, 0.0), (ANSWER_AT - 0.5, 0.3), (OUTRO_AT - 0.2, 0.0)]));
    // Single words fly off into the echo, where the next line leaves them
    // room to: (bar, beats).
    let mut throws = vec![(0.0, 0.0)];
    for (bar, at, len) in [
        (VERSE_1_AT, 30.0, 1.0), (CHORUS_1_AT, 6.6, 2.4), (CHORUS_1_AT, 28.6, 2.4), (VERSE_2_AT, 30.0, 1.0), (CHORUS_2_AT, 6.6, 2.4),
        (CHORUS_2_AT, 28.6, 2.4), (ROLL_CALL_AT, 6.0, 1.0), (ROLL_CALL_AT, 14.5, 1.0), (ROLL_CALL_AT, 22.0, 1.0), (ANSWER_AT, 6.6, 2.4),
        (ANSWER_2_AT, 0.0, 1.8), (ANSWER_2_AT, 6.6, 2.4), (ANSWER_2_AT, 28.6, 3.2), (OUTRO_AT, 18.6, 3.5),
    ] {
        let (a, b) = (bar + at / 4.0, bar + (at + len) / 4.0);
        throws.extend([(a - 0.03, 0.0), (a, 0.35), (b, 0.35), (b + 0.03, 0.0)]);
    }
    s.automate(t, d, "throw", &throws);

    // "Who is asking?" comes through an old telephone line and stands alone.
    let phone = s.fx(t, "lofi", "Soft dust");
    s.set(phone, &[("mix", 0.0)]);
    s.automate(t, phone, "mix", &steps(&[(0.0, 0.0), (QUESTION_AT, 0.55), (ANSWER_AT - 0.5, 0.0)]));
    let eq = s.fx(t, "eq", "Vocal clarity");
    s.set(eq, &[("low cut", 95.0), ("freq 2", 380.0), ("gain 2", -3.0), ("freq 3", 2800.0), ("gain 3", 0.5), ("q 3", 0.6), ("high gain", 1.5)]);
    s.send(t, to.hall, -24.0);
    s.lane(t, Target::Send(0), &[
        (0.0, -24.0), (PRE_1_AT + 3.1, -24.0), (PRE_1_AT + 3.3, -15.0), (CHORUS_1_AT - 0.5, -19.0), (VERSE_2_AT - 0.5, -24.0), (PRE_2_AT + 3.0, -24.0),
        (PRE_2_AT + 3.2, -15.0), (CHORUS_2_AT - 0.5, -18.0), (ROLL_CALL_AT, -18.0), (QUESTION_AT - 0.2, -18.0), (QUESTION_AT, -40.0), (ANSWER_AT - 0.6, -40.0),
        (ANSWER_AT, -17.0), (OUTRO_AT, -20.0), (OUTRO_AT + 4.5, -20.0), (OUTRO_AT + 4.7, -8.0),
    ]);
    t
}

fn popvox(s: &mut Composer, name: &str, who: f32, hue: f32, pan: f32) -> u64 {
    let t = s.synth(name, "popvox", "", hue);
    s.tweak(t, &[("voice", who), ("human", 0.3), ("key", 4.0), ("body", -5.0), ("presence", 0.5), ("double", 0.4), ("echo", 0.0), ("plate", 0.2), ("compress", 0.75), ("de-ess", 0.7)]);
    s.track(t).strip.pan = pan;
    t
}

/// The lines of a chorus that others join in on, as harmonies in the key.
fn join(lines: Lines, which: std::ops::Range<usize>, root: u8, steps: i32) -> (f64, Notes) {
    let first = lines[which.start].0;
    let notes = lines[which].iter().flat_map(|(at, words, tune)| lyrics(words, tune).at(at - first)).collect();
    (first, in_key(notes, root, steps))
}

fn backing(s: &mut Composer, to: &Buses) {
    let high = popvox(s, "Juno, a third above", 6.0, 0.86, 0.45);
    let low = popvox(s, "Ada, a fourth below", 0.0, 0.94, -0.45);
    for (track, steps, name) in [(high, 2, "A third above"), (low, -3, "A fourth below")] {
        let mut put = |bar: f64, lines: Lines, which: std::ops::Range<usize>, root: u8| {
            let changes = if bar == ANSWER_AT { ANSWER } else if bar == ANSWER_2_AT { ANSWER_2 } else { CHORUS };
            let (first, notes) = join(lines, which, root, steps);
            let notes = settle(notes, changes, first);
            lay_notes(s, track, bar + first / 4.0, name, notes);
        };
        // The machine asks alone; the others join in where it says "home".
        put(CHORUS_1_AT, words::CHORUS, 4..5, 52);
        put(CHORUS_2_AT, words::CHORUS, 1..2, 52);
        put(CHORUS_2_AT, words::CHORUS, 4..5, 52);
        put(ANSWER_AT, words::ANSWER, 1..2, 54);
        put(ANSWER_AT, words::ANSWER, 4..5, 54);
        put(ANSWER_2_AT, words::ANSWER_2, 0..2, 54);
        put(ANSWER_2_AT, words::ANSWER_2, 4..5, 54);
    }
    let up = popvox(s, "Wren, upstairs", 2.0, 0.8, 0.15);
    s.tweak(up, &[("body", -3.0), ("breath", 0.2), ("double", 0.5), ("echo", 0.22), ("repeats", 0.45), ("plate", 0.25)]);
    lay(s, up, VERSE_2_AT, "All the same", words::UPSTAIRS_VERSE);
    lay(s, up, HOOK_1_AT, "Hello?", words::UPSTAIRS_HOOK);
    lay(s, up, HOOK_2_AT, "Hello?", words::UPSTAIRS_HOOK);
    lay(s, up, ANSWER_AT, "Hello, hello!", words::UPSTAIRS_ANSWER);
    lay(s, up, ANSWER_2_AT, "It's me!", words::UPSTAIRS_ANSWER_2);
    for t in [high, low, up] {
        s.route(t, to.backing);
        s.send(t, to.hall, -14.0);
    }

    let choir = s.synth("Everybody in the case", "choral", "ooh behind the band", 0.78);
    let mut oohs = |bar: f64, bars: f64, name: &str, c: Changes, center: u8, vel: f32| {
        s.clip(choir, bar, bars, name, bars, chords(c, center, "x_______________").vel(vel));
    };
    oohs(PRE_1_AT, 3.5, "Ooh", &PRE[..3], 57, 0.7);
    oohs(PRE_2_AT, 3.5, "Ooh", &PRE[..3], 59, 0.8);
    oohs(CHORUS_2_AT, 8.0, "Ooh, wide", CHORUS, 60, 0.8);
    oohs(ROLL_CALL_AT, 8.0, "In the dark", ROLL_CALL, 57, 0.4);
    oohs(ANSWER_AT, 8.0, "Ah", ANSWER, 62, 0.95);
    oohs(ANSWER_2_AT, 8.0, "Ah, all of them", ANSWER_2, 62, 1.0);
    oohs(OUTRO_AT, 5.5, "Good night", OUTRO, 57, 0.6);
    let d = s.instrument(choir);
    s.automate(choir, d, "vowel", &steps(&[(0.0, 1.0), (CHORUS_2_AT, 2.0), (ROLL_CALL_AT, 1.0), (ANSWER_AT, 3.0), (OUTRO_AT, 1.2)]));
    s.route(choir, to.backing);
}

/// The parts of the machine, who speak through one tube.
fn innards(s: &mut Composer, to: &Buses) {
    let t = s.synth("The innards", "talkbox", "robot parade", 0.96);
    s.tweak(t, &[("vibrato", 0.0), ("drive", 8.0)]);
    let rhythm = [(0.0, 1.0), (1.0, 0.5), (1.5, 0.5), (2.0, 1.75)];
    for (i, (line, keys)) in PARTS.iter().zip([[48u8, 52, 55], [50, 54, 57], [45, 52, 57], [41, 48, 52]]).enumerate() {
        let words = innards_dsp::singer::split_line(line);
        let notes = words
            .iter()
            .zip(rhythm)
            .flat_map(|(w, (at, len))| keys.map(|k| innards_song::Note::new(at, len, k, 0.85).lyric(w)))
            .collect();
        let name = line.trim_start_matches("I am ").trim_end_matches('.');
        lay_notes(s, t, ROLL_CALL_AT + 2.0 * i as f64, &format!("Here is {name}"), notes);
    }
    let hello = |low: [u8; 3], high: [u8; 3]| -> Notes {
        let say = |keys: [u8; 3], at: f64, len: f64, w: &str| keys.map(|k| innards_song::Note::new(at, len, k, 0.85).lyric(w));
        say(low, 0.0, 0.5, "hel-").into_iter().chain(say(high, 0.5, 1.25, "lo")).collect()
    };
    for bar in [CHORUS_1_AT, CHORUS_2_AT] {
        lay_notes(s, t, bar + 2.75, "Hello?", hello([49, 52, 56], [52, 56, 59]));
    }
    for bar in [HOOK_1_AT, HOOK_2_AT] {
        lay_notes(s, t, bar + 3.25, "Hello?", hello([47, 51, 54], [51, 54, 59]));
    }
    lay_notes(s, t, ANSWER_AT + 2.75, "Hello!", hello([51, 54, 58], [54, 58, 61]));
    lay_notes(s, t, OUTRO_AT + 5.0, "Good night", "good night".split(' ').zip([(0.0, 0.75), (0.75, 2.0)]).flat_map(|(w, (at, len))| [42u8, 49, 58].map(|k| innards_song::Note::new(at, len, k, 0.6).lyric(w))).collect());
    s.send(t, to.echo, -22.0);
    s.send(t, to.plate, -18.0);
}

fn hooks(s: &mut Composer, to: &Buses) {
    let patch = chops::keyboard(&mut s.p);
    let t = s.p.add_track("Chopped home", TrackKind::Instrument, 0.84);
    let d = s.p.set_instrument(t, &patch);
    s.clip(t, INTRO_AT + 2.0, 2.0, "Far away", 2.0, hook().cut(0.0, 8.0));
    s.clip(t, HOOK_1_AT, 4.0, "Home, chopped", 4.0, hook());
    s.clip(t, HOOK_2_AT, 4.0, "Home, chopped", 4.0, hook().with(hook().up(-12).vel(0.8)));
    s.clip(t, ANSWER_2_AT, 8.0, "Home, chopped, in F♯", 8.0, hook().up(2).vel(0.6).cut(0.0, 16.0).times(2, 16.0).cut(0.0, 28.0));
    s.clip(t, OUTRO_AT, 2.0, "Far away", 2.0, hook().up(2).cut(8.0, 16.0).vel(0.7));
    s.automate(t, d, "cutoff", &[
        (INTRO_AT, 500.0), (VERSE_1_AT, 1500.0), (HOOK_1_AT, 9000.0), (VERSE_2_AT, 9000.0), (HOOK_2_AT, 10_000.0), (ANSWER_2_AT, 6000.0), (OUTRO_AT, 6000.0), (OUTRO_AT + 2.0, 700.0),
    ]);
    let wreck = s.fx(t, "mangle", "Slightly wrong");
    s.set(wreck, &[("mix", 0.18)]);
    let cut = s.fx(t, "stutter", "Sixteenth fill");
    s.set(cut, &[("every", 1.0)]);
    let eq = s.fx(t, "eq", "");
    s.set(eq, &[("low cut", 200.0), ("freq 4", 4500.0), ("gain 4", 2.0)]);
    s.route(t, to.backing);
    s.send(t, to.echo, -10.0);
    s.send(t, to.plate, -12.0);
}

// ---- drums ----------------------------------------------------------------------------

const KICK: u8 = 36;
const RIM: u8 = 37;
const SNARE: u8 = 38;
const CLAP: u8 = 39;
const HAT: u8 = 42;
const OPEN: u8 = 46;
const CRASH: u8 = 49;
const TAMB: u8 = 54;
const BLOCK_HIGH: u8 = 76;
const BLOCK_LOW: u8 = 77;

/// Three, three, two: the rhythm of the hook.
const GROOVE: &str = "X..x..X...x..... X..x..X...x...x.";

fn drums(s: &mut Composer, to: &Buses) -> u64 {
    let kick = s.synth("Kick", "kit.nine", "pressed", 0.0);
    s.tweak(kick, &[("kick decay", 0.6), ("kick tune", 1.0), ("room", 0.0)]);
    // Before anybody asks, there is already something like a heart.
    let heart = "o..-............";
    s.clip(kick, VERSE_1_AT + 4.0, 4.0, "Heart, or clock", 4.0, beat(KICK, 4, heart, None));
    s.clip(kick, PRE_1_AT, 3.5, "Heart, faster", 3.5, beat(KICK, 4, "o..-....o..-....", Some("x...x...")).swell(0.8, 1.0));
    s.clip(kick, CHORUS_1_AT, 8.0, "Three three two", 8.0, beat(KICK, 8, GROOVE, Some("X..x..X...X.X...")));
    s.clip(kick, HOOK_1_AT, 4.0, "Three three two", 4.0, beat(KICK, 4, GROOVE, Some("X..x..X.........")));
    s.clip(kick, VERSE_2_AT, 4.0, "Easy", 4.0, beat(KICK, 4, "x.........o.....", None).vel(0.85));
    s.clip(kick, VERSE_2_AT + 4.0, 4.0, "Easy, but going", 4.0, beat(KICK, 4, "X.....x...x.....", Some("X.....x...x...x.")).vel(0.85));
    s.clip(kick, PRE_2_AT, 3.5, "Heart, faster", 3.5, beat(KICK, 4, "x..-....x..-....", Some("X...X...")).swell(0.8, 1.0));
    s.clip(kick, CHORUS_2_AT, 8.0, "Three three two", 8.0, beat(KICK, 8, GROOVE, Some("X..x..X...X.X...")));
    s.clip(kick, HOOK_2_AT, 4.0, "Three three two", 4.0, beat(KICK, 4, GROOVE, Some("X..x..X...x.....")));
    s.clip(kick, ROLL_CALL_AT, 8.0, "Heart", 8.0, beat(KICK, 8, "x..o............", None).vel(0.9));
    s.clip(kick, ANSWER_AT, 8.0, "Three three two", 8.0, beat(KICK, 8, GROOVE, Some("X..x..X...X.X...")));
    s.clip(kick, ANSWER_2_AT, 8.0, "Four and more", 8.0, beat(KICK, 8, "X..xX...X..xX... X..xX...X..xX.x.", Some("X..x..X.........")));
    s.clip(kick, OUTRO_AT, 5.0, "Heart", 5.0, beat(KICK, 5, heart, Some("o..-....")).swell(1.0, 0.7));

    let snare = s.synth("Snare and clap", "kit.tight", "pressed", 0.03);
    s.tweak(snare, &[("snare tune", -1.0), ("snare decay", 0.7), ("room", 0.12)]);
    let back = "....X.......X...";
    let ghost = "....X..-.-..X..- ....X..-....X.-.";
    let mut hit = |bar: f64, bars: usize, name: &str, pattern: &str, last: Option<&str>, clap: bool| {
        let mut n = beat(SNARE, bars, pattern, last).at(0.01);
        if clap {
            n = n.with(beat(CLAP, bars, back, None));
        }
        s.clip(snare, bar, bars as f64, name, bars as f64, n.human(0.004, 0.06, bar as u64));
    };
    hit(CHORUS_1_AT, 8, "Backbeat", back, Some("....X.....x.X.xx"), true);
    hit(HOOK_1_AT, 4, "Backbeat", ghost, Some("....X..........."), true);
    hit(PRE_2_AT, 3, "Push", "....x.......x...", Some("x.x.x.x.xxxxXXXX"), false);
    hit(CHORUS_2_AT, 8, "Backbeat", ghost, Some("....X.....x.X.xx"), true);
    hit(HOOK_2_AT, 4, "Backbeat", ghost, Some("....X.......X..."), true);
    hit(ANSWER_AT, 8, "Backbeat", ghost, Some("....X.....x.XxXX"), true);
    hit(ANSWER_2_AT, 8, "Backbeat, all hands", ghost, Some("....X.......X..."), true);
    s.clip(snare, PRE_1_AT, 3.0, "Hands", 3.0, beat(CLAP, 3, "............x...", Some("....x...x.x.xxxx")).swell(0.5, 0.9));
    s.clip(snare, VERSE_2_AT, 8.0, "Knuckles", 8.0, beat(RIM, 8, back, Some("....X.......X.x.")).vel(0.55).at(0.008));

    let hats = s.synth("Hats and tambourine", "kit.nine", "", 0.07);
    s.tweak(hats, &[("hats decay", 0.6), ("cymbals", -2.0), ("percussion", 3.0), ("touch", 0.7), ("room", 0.03)]);
    // Sections that open wide begin with a crash and rattle on.
    let wide = [CHORUS_1_AT, HOOK_1_AT, CHORUS_2_AT, HOOK_2_AT, ANSWER_AT, ANSWER_2_AT];
    let mut hat = |bar: f64, bars: usize, name: &str, closed: &str, open: Option<&str>| {
        let mut n = beat(HAT, bars, closed, None);
        if bar >= CHORUS_2_AT {
            n = n.with(beat(TAMB, bars, "-.o-x.o--.o-x.oo", None));
        }
        if let Some(o) = open {
            n = n.with(beat(OPEN, bars, o, None).gate(0.7));
        }
        n = n.swing(0.25, 0.08).human(0.004, 0.12, bar as u64 + 3);
        if wide.contains(&bar) {
            // Under the title line it stays small: the word there is "light".
            let hook = bar == HOOK_1_AT || bar == HOOK_2_AT;
            n.push(innards_song::Note::new(0.0, 3.8, CRASH, if hook { 0.9 } else { 0.35 }));
        }
        s.clip(hats, bar, bars as f64, name, bars as f64, n);
    };
    hat(PRE_1_AT + 2.0, 1, "Coming closer", "..o...o...o.o.oo", None);
    hat(CHORUS_1_AT, 8, "Sixteenths", "x-o-x-o-x-o-x-oo", Some("..............x. ................"));
    hat(HOOK_1_AT, 4, "Sixteenths", "x-o-x-o-x-o-x-oo", Some("..x...x...x...x."));
    hat(VERSE_2_AT, 8, "Whisper", "o.-.o.-.o.-.o.-o", None);
    hat(PRE_2_AT + 1.0, 2, "Coming closer", "..x...x.o-x-o-x-", None);
    hat(CHORUS_2_AT, 8, "Sixteenths", "x-oox-o-x-oox-oo", Some("..x...x...x...x."));
    hat(HOOK_2_AT, 4, "Sixteenths", "x-oox-o-x-oox-oo", Some("..x...x...x...x."));
    hat(ANSWER_AT, 8, "Sixteenths", "x-oox-o-x-oox-oo", Some("..x...x...x...x."));
    hat(ANSWER_2_AT, 8, "Wide open", "xoooxoooxoooxooo", Some("..X...X...X...X."));

    for t in [kick, snare, hats] {
        s.route(t, to.drums);
    }
    s.send(snare, to.plate, -13.0);
    kick
}

/// The clockwork and whoever knocks.
fn small_parts(s: &mut Composer, to: &Buses) {
    let t = s.synth("Clockwork", "kit.perc", "", 0.12);
    s.tweak(t, &[("percussion decay", 0.5), ("room", 0.25), ("room size", 0.2)]);
    let tick = || grid("x...............", BLOCK_HIGH, 0.25).with(grid("........o.......", BLOCK_LOW, 0.25)).vel(0.55);
    let quick = || grid("x.-.o.-.x.-.o.--", BLOCK_HIGH, 0.25).with(grid("....x.......x...", BLOCK_LOW, 0.25)).vel(0.5);
    s.clip(t, INTRO_AT, 4.0, "Tick", 1.0, tick());
    s.clip(t, VERSE_1_AT, 8.0, "Tick", 1.0, tick());
    s.clip(t, PRE_1_AT, 3.0, "Quicker", 1.0, quick());
    s.clip(t, VERSE_2_AT, 8.0, "Busy", 1.0, quick());
    s.clip(t, ROLL_CALL_AT, 8.0, "Tick", 1.0, tick().vel(1.2));
    s.clip(t, QUESTION_AT + 0.0, 2.5, "Alone", 1.0, tick().vel(1.1));
    s.clip(t, OUTRO_AT, 4.0, "Tick", 1.0, tick());
    // Somebody at the door.
    let knock = || mel("f2:.25! f2! . f2!").vel(0.5);
    for bar in [CHORUS_1_AT + 3.25, CHORUS_2_AT + 3.25] {
        s.clip(t, bar, 0.25, "Knock knock", 0.25, knock().up(24));
    }
    s.clip(t, OUTRO_AT + 5.75, 0.25, "Lid on", 0.25, mel("f4:.5! . ."));
    s.send(t, to.hall, -14.0);
}

// ---- band -----------------------------------------------------------------------------

fn bass_line(s: &mut Composer, kick: u64) {
    let t = s.synth("Bass", "subline", "warm coil", 0.62);
    s.tweak(t, &[("cutoff", 380.0), ("env amount", 0.38), ("filter decay", 0.22), ("sub", 0.35), ("grit", 0.28), ("release", 0.09), ("detune", 7.0)]);
    let groove = "R_.R_.R_..r_..O. R_.R_.R_..r_.5O.";
    s.clip(t, VERSE_1_AT + 4.0, 4.0, "Warm", 4.0, bass(&VERSE[4..], 33.0, "R______________.").vel(0.75));
    s.clip(t, PRE_1_AT, 3.25, "Climb", 3.25, bass(PRE, 33.0, "R_______R_______").cut(0.0, 13.0).swell(0.7, 1.0));
    s.clip(t, CHORUS_1_AT, 8.0, "Three three two", 8.0, bass(CHORUS, 33.0, groove));
    s.clip(t, HOOK_1_AT, 4.0, "Three three two", 4.0, bass(HOOK, 33.0, groove));
    s.clip(t, VERSE_2_AT, 8.0, "Easy", 8.0, bass(VERSE, 33.0, "R__...r_..R_..o."));
    s.clip(t, PRE_2_AT, 3.25, "Climb", 3.25, bass(PRE, 33.0, "R___r_o_R___r_o_").cut(0.0, 13.0).swell(0.7, 1.0));
    s.clip(t, CHORUS_2_AT, 8.0, "Three three two", 8.0, bass(CHORUS, 33.0, groove));
    s.clip(t, HOOK_2_AT, 4.0, "Three three two", 4.0, bass(HOOK, 33.0, groove));
    s.clip(t, ROLL_CALL_AT, 8.0, "Deep", 8.0, bass(ROLL_CALL, 33.0, "R______________. ................").vel(0.85));
    s.clip(t, ANSWER_AT, 8.0, "Three three two, up a tone", 8.0, bass(ANSWER, 34.0, groove));
    s.clip(t, ANSWER_2_AT, 8.0, "Four and more", 8.0, bass(ANSWER_2, 34.0, "R_rrR_O.R_rrR_O. R_rrR_O.R_rrR.5O"));
    s.clip(t, OUTRO_AT, 5.5, "Warm", 5.5, bass(OUTRO, 33.0, "R______________.").vel(0.7));
    let d = s.instrument(t);
    s.automate(t, d, "cutoff", &[
        (VERSE_1_AT, 240.0), (PRE_1_AT, 260.0), (CHORUS_1_AT - 0.5, 700.0), (CHORUS_1_AT, 420.0), (VERSE_2_AT - 0.1, 460.0), (VERSE_2_AT, 320.0), (PRE_2_AT, 300.0),
        (CHORUS_2_AT - 0.5, 800.0), (CHORUS_2_AT, 450.0), (ROLL_CALL_AT - 0.1, 500.0), (ROLL_CALL_AT, 200.0), (QUESTION_AT, 220.0), (ANSWER_AT, 480.0),
        (OUTRO_AT - 0.1, 600.0), (OUTRO_AT, 260.0),
    ]);
    let eq = s.fx(t, "eq", "");
    s.set(eq, &[("low cut", 28.0), ("freq 1", 270.0), ("gain 1", -2.5), ("freq 2", 95.0), ("gain 2", 3.5), ("q 2", 0.8), ("freq 3", 1100.0), ("gain 3", 2.5)]);
    let duck = s.fx(t, "duck", "Follow the kick track");
    s.set(duck, &[("depth", 0.75), ("release", 0.13)]);
    s.sidechain(duck, kick);
}

fn harmony(s: &mut Composer, to: &Buses, kick: u64) {
    let keys = s.synth("Kitchen piano", "tines", "suitcase sunday", 0.4);
    s.clip(keys, VERSE_1_AT, 8.0, "By the lamp", 8.0, chords(VERSE, 59, "o______.........").strum(0.02));
    s.clip(keys, VERSE_2_AT, 8.0, "Still by the lamp", 8.0, chords(VERSE, 59, "o_____.....o____").strum(0.012).human(0.008, 0.1, 9));
    s.clip(keys, ROLL_CALL_AT, 8.0, "Low light", 8.0, chords(ROLL_CALL, 59, "o_______________").strum(0.03));
    s.clip(keys, OUTRO_AT, 6.0, "By the lamp", 6.0, chords(OUTRO, 59, "o_______________").strum(0.03));
    s.send(keys, to.plate, -12.0);

    let stabs = s.synth("Bright boxes", "haze", "paper planes", 0.66);
    s.tweak(stabs, &[("space", 0.12), ("thin", 220.0), ("release", 0.16)]);
    let push = "X_.x_.X_..x_x_..";
    let answer = "X_.x_.X_..x_.... X_.x_.X_..x_x_x_";
    s.clip(stabs, CHORUS_1_AT, 8.0, "Boxes", 8.0, chords(CHORUS, 62, answer));
    s.clip(stabs, HOOK_1_AT, 4.0, "Boxes", 4.0, chords(HOOK, 62, push));
    s.clip(stabs, CHORUS_2_AT, 8.0, "Boxes", 8.0, chords(CHORUS, 62, answer));
    s.clip(stabs, HOOK_2_AT, 4.0, "Boxes", 4.0, chords(HOOK, 62, push));
    s.clip(stabs, ANSWER_AT, 8.0, "Boxes in F♯", 8.0, chords(ANSWER, 63, answer));
    s.clip(stabs, ANSWER_2_AT, 8.0, "Boxes, stacked", 8.0, chords(ANSWER_2, 64, "X_.x_.X_x_.x_.x_"));

    let pad = s.synth("Lamp glow", "prism", "first light", 0.7);
    s.tweak(pad, &[("attack", 0.25), ("release", 0.9), ("spread", 0.8)]);
    let long = "x_______________";
    s.clip(pad, INTRO_AT, 4.0, "Glow", 4.0, chords(INTRO, 57, long).vel(0.7).swell(0.5, 1.0));
    s.clip(pad, PRE_1_AT, 3.25, "Lift", 3.25, chords(PRE, 57, long).cut(0.0, 13.0).swell(0.6, 1.0));
    s.clip(pad, CHORUS_1_AT, 8.0, "Wide", 8.0, chords(CHORUS, 60, long));
    s.clip(pad, HOOK_1_AT, 4.0, "Wide", 4.0, chords(HOOK, 60, long));
    s.clip(pad, PRE_2_AT, 3.25, "Lift", 3.25, chords(PRE, 59, long).cut(0.0, 13.0).swell(0.6, 1.0));
    s.clip(pad, CHORUS_2_AT, 8.0, "Wide", 8.0, chords(CHORUS, 60, long));
    s.clip(pad, HOOK_2_AT, 4.0, "Wide", 4.0, chords(HOOK, 60, long));
    s.clip(pad, ROLL_CALL_AT, 8.0, "Low glow", 8.0, chords(ROLL_CALL, 55, long).vel(0.8));
    s.clip(pad, ANSWER_AT, 8.0, "Wide, up a tone", 8.0, chords(ANSWER, 61, long));
    s.clip(pad, ANSWER_2_AT, 8.0, "Wide, up a tone", 8.0, chords(ANSWER_2, 61, long));
    s.clip(pad, OUTRO_AT, 6.0, "Glow", 6.0, chords(OUTRO, 58, long).vel(0.7));
    let d = s.instrument(pad);
    s.automate(pad, d, "cutoff", &[
        (INTRO_AT, 300.0), (VERSE_1_AT, 1500.0), (PRE_1_AT, 500.0), (CHORUS_1_AT - 0.5, 2600.0), (CHORUS_1_AT, 3000.0), (VERSE_2_AT, 2600.0), (PRE_2_AT, 500.0),
        (CHORUS_2_AT - 0.5, 3000.0), (ROLL_CALL_AT, 3000.0), (ROLL_CALL_AT + 0.5, 600.0), (QUESTION_AT, 900.0), (ANSWER_AT, 3400.0), (OUTRO_AT, 3400.0),
        (OUTRO_AT + 1.0, 900.0), (END, 350.0),
    ]);

    let pluck = s.synth("Wires", "prism", "glass stairs", 0.56);
    s.tweak(pluck, &[("release", 0.2), ("spread", 0.8)]);
    let run = "0.2.4.1.3.5.2.4.";
    let busy = "0243152405364251";
    s.clip(pluck, PRE_1_AT, 3.0, "Current", 3.0, broken(&PRE[..3], 64, run).swell(0.4, 1.0));
    s.clip(pluck, CHORUS_1_AT, 8.0, "Current", 8.0, broken(CHORUS, 66, busy).vel(0.85));
    s.clip(pluck, VERSE_2_AT, 8.0, "Thin wire", 8.0, broken(VERSE, 64, "......1.......2.").vel(0.8));
    s.clip(pluck, PRE_2_AT, 3.0, "Current", 3.0, broken(&PRE[..3], 66, busy).swell(0.4, 1.0));
    s.clip(pluck, CHORUS_2_AT, 8.0, "Current", 8.0, broken(CHORUS, 66, busy).vel(0.85));
    s.clip(pluck, ANSWER_AT, 8.0, "Current", 8.0, broken(ANSWER, 67, busy).vel(0.9));
    s.clip(pluck, ANSWER_2_AT, 8.0, "Full current", 8.0, broken(ANSWER_2, 67, busy));

    let music_box = s.synth("Music box", "celesta", "wind-up box", 0.46);
    s.clip(music_box, INTRO_AT, 4.0, "Someone left the light on", 4.0, score::music_box());
    s.clip(music_box, ROLL_CALL_AT + 6.0, 2.0, "In the dark", 2.0, mel("e5:.5? g5? a5? b5 e6:2 b5:2 a5:1 g5:1?").vel(0.7));
    s.clip(music_box, OUTRO_AT + 3.5, 2.5, "Someone left the light on", 2.5, mel("f#5:.5? g#5? a#5? c#6 d#6:1.5 c#6:1.5 a#5:2 f#5:2.5?").vel(0.85));
    s.send(music_box, to.echo, -12.0);
    s.send(music_box, to.hall, -10.0);

    for (t, depth) in [(stabs, 0.6), (pad, 0.6), (pluck, 0.35)] {
        let duck = s.fx(t, "duck", "Follow the kick track");
        s.set(duck, &[("depth", depth), ("release", 0.2)]);
        s.sidechain(duck, kick);
    }
    s.send(pluck, to.echo, -13.0);
    s.send(stabs, to.hall, -18.0);
    for t in [keys, stabs, pad, pluck, music_box] {
        s.route(t, to.band);
    }
}

fn transitions(s: &mut Composer, to: &Buses) {
    let t = s.audio("Air", 0.58);
    let bars = |seconds: f64| seconds * BPM / 240.0;
    let mut place = |at: f64, seconds: f64, sample: &str, gain: f32| {
        s.sample(t, at, bars(seconds), sample, gain);
    };
    let into = |bar: f64, seconds: f64| bar - bars(seconds);
    place(INTRO_AT, 6.0, "factory/fx/room tone", -14.0);
    place(into(CHORUS_1_AT - 0.5, 4.0), 4.0, "factory/fx/riser air 4s", -25.0);
    place(into(CHORUS_2_AT - 0.5, 4.0), 4.0, "factory/fx/riser air 4s", -23.0);
    for bar in [CHORUS_1_AT, CHORUS_2_AT, ANSWER_AT, ANSWER_2_AT] {
        place(into(bar, 1.9), 1.9, "factory/fx/reverse crash", -22.0);
    }
    place(CHORUS_1_AT, 2.76, "factory/fx/impact wide", -20.0);
    place(CHORUS_2_AT, 2.76, "factory/fx/impact wide", -19.0);
    place(ANSWER_AT, 2.76, "factory/fx/impact wide", -17.0);
    place(into(VERSE_2_AT, 1.05), 1.05, "factory/fx/tape stop", -16.0);
    place(ROLL_CALL_AT, 1.59, "factory/fx/sub drop", -10.0);
    place(QUESTION_AT, 6.0, "factory/fx/room tone", -14.0);
    place(OUTRO_AT + 2.0, 6.0, "factory/fx/room tone", -14.0);
    s.send(t, to.hall, -18.0);
}

/// The faders, in one place. The voice comes closer where it has company.
fn levels(s: &mut Composer) {
    let machine = track(s, "The machine");
    s.lane(machine, Target::Gain, &steps(&[
        (0.0, -1.5), (PRE_1_AT, 0.5), (CHORUS_1_AT - 0.5, 4.0), (VERSE_2_AT - 0.2, 1.3), (PRE_2_AT, 1.5), (CHORUS_2_AT - 0.5, 4.0),
        (ROLL_CALL_AT, 1.0), (QUESTION_AT, -2.0), (ANSWER_AT - 0.5, 4.0), (ANSWER_2_AT - 0.5, 4.2), (OUTRO_AT - 0.2, 1.0),
    ]));
    // The band steps back when the machine is alone with its thoughts.
    let bass = track(s, "Bass");
    s.lane(bass, Target::Gain, &steps(&[
        (0.0, -8.5), (PRE_1_AT, -9.0), (CHORUS_1_AT, -2.0), (VERSE_2_AT, -6.5), (PRE_2_AT, -6.0), (CHORUS_2_AT, -2.0), (ROLL_CALL_AT, -9.0),
        (ANSWER_AT, -2.0), (OUTRO_AT, -10.0),
    ]));
    let kick = track(s, "Kick");
    s.lane(kick, Target::Gain, &steps(&[
        (0.0, -4.0), (PRE_1_AT, -2.5), (CHORUS_1_AT, 3.5), (VERSE_2_AT, -1.0), (PRE_2_AT, -1.0), (CHORUS_2_AT, 3.5), (ROLL_CALL_AT, -3.0),
        (ANSWER_AT, 3.5), (OUTRO_AT, -4.0),
    ]));
    let clock = track(s, "Clockwork");
    s.lane(clock, Target::Gain, &steps(&[
        (0.0, 0.0), (VERSE_1_AT, -3.0), (PRE_1_AT, -10.0), (CHORUS_1_AT, -1.0), (VERSE_2_AT, -9.0), (CHORUS_2_AT, -1.0), (ROLL_CALL_AT, -5.0),
        (QUESTION_AT + 0.9, 0.0), (OUTRO_AT, -4.0), (OUTRO_AT + 5.5, 0.0),
    ]));
    for (name, gain, pan) in [
        ("The machine", 0.0, 0.0),
        ("Juno, a third above", -7.5, 0.45),
        ("Ada, a fourth below", -7.5, -0.45),
        ("Wren, upstairs", -7.0, 0.15),
        ("Everybody in the case", -8.0, 0.0),
        ("The innards", -5.0, 0.0),
        ("Chopped home", 0.0, 0.0),
        ("Kick", 3.0, 0.0),
        ("Snare and clap", 1.5, 0.0),
        ("Hats and tambourine", -5.0, 0.0),
        ("Clockwork", 0.0, 0.3),
        ("Bass", -2.0, 0.0),
        ("Kitchen piano", -7.0, 0.0),
        ("Bright boxes", -3.0, 0.0),
        ("Lamp glow", -9.0, 0.0),
        ("Wires", -5.0, 0.0),
        ("Music box", -5.0, -0.1),
        ("Air", 0.0, 0.0),
        ("Drum bus", 3.0, 0.0),
        ("Band bus", 2.0, 0.0),
    ] {
        let id = track(s, name);
        s.mix(id, gain, pan);
    }
}

fn track(s: &Composer, name: &str) -> u64 {
    s.p.tracks.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("no track {name}")).id
}

fn returns(s: &mut Composer, to: &Buses, lead: u64) {
    let glue = s.fx(to.drums, "glue", "Drum room");
    s.set(glue, &[("mix", 0.55)]);
    s.fx(to.drums, "clip", "Round shoulders");

    // A window for the words, cut into everything that plays chords.
    let eq = s.fx(to.band, "eq", "Make room for bass");
    s.set(eq, &[("freq 1", 320.0), ("gain 1", -2.0), ("freq 3", 2300.0), ("gain 3", -5.0), ("q 3", 0.6)]);
    let polite = s.fx(to.band, "glue", "Mix bus");
    s.set(polite, &[("sidechain", 1.0), ("auto gain", 0.0), ("threshold", -28.0), ("ratio", 1.6), ("attack", 0.01), ("release", 0.2)]);
    s.sidechain(polite, lead);
    s.track(to.band).strip.width = 1.3;

    let eq = s.fx(to.backing, "eq", "");
    s.set(eq, &[("low cut", 180.0), ("freq 3", 2300.0), ("gain 3", -6.0), ("q 3", 0.6), ("high gain", 1.5)]);
    let polite = s.fx(to.backing, "glue", "Mix bus");
    s.set(polite, &[("sidechain", 1.0), ("auto gain", 0.0), ("threshold", -28.0), ("ratio", 1.6), ("attack", 0.01), ("release", 0.2)]);
    s.sidechain(polite, lead);
    s.track(to.backing).strip.width = 1.25;

    let echo = s.fx(to.echo, "echo", "Dotted ping-pong");
    s.set(echo, &[("mix", 1.0), ("feedback", 0.4), ("low cut", 350.0), ("high cut", 4200.0), ("duck", 0.6)]);
    let hall = s.fx(to.hall, "hall", "Front row");
    s.set(hall, &[("mix", 1.0), ("decay", 2.4), ("low cut", 250.0), ("predelay", 0.03)]);
    let plate = s.fx(to.plate, "plate", "Vocal sheen");
    s.set(plate, &[("mix", 1.0), ("decay", 1.5), ("low cut", 280.0)]);
    s.send(to.echo, to.hall, -14.0);

    let end = s.fx(MASTER, "master", "Pop, ready to go");
    s.set(end, &[("glue", 0.15), ("density", 0.0), ("ceiling", -1.4), ("loudness", 7.0), ("shave", 0.6)]);
    s.automate(MASTER, end, "loudness", &[
        (INTRO_AT, 4.6), (VERSE_1_AT, 4.6), (PRE_1_AT, 4.1), (CHORUS_1_AT - 0.5, 4.6), (CHORUS_1_AT, 8.3), (VERSE_2_AT - 0.1, 8.3), (VERSE_2_AT, 5.6),
        (PRE_2_AT, 4.8), (CHORUS_2_AT - 0.5, 5.4), (CHORUS_2_AT, 8.6), (ROLL_CALL_AT - 0.1, 8.6), (ROLL_CALL_AT, 4.6), (QUESTION_AT, 4.1),
        (ANSWER_AT - 0.5, 5.1), (ANSWER_AT, 8.6), (ANSWER_2_AT, 8.8), (OUTRO_AT - 0.1, 8.8), (OUTRO_AT + 0.5, 4.6), (END, 4.1),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_song::{RenderOptions, render};

    #[test]
    fn clips_do_not_cover_each_other() {
        let p = build();
        for t in p.tracks.iter().filter(|t| t.name != "Air") {
            let mut c: Vec<_> = t.clips.iter().map(|c| (c.start, c.end(), &c.name)).collect();
            c.sort();
            for w in c.windows(2) {
                assert!(w[0].1 <= w[1].0, "{}: {} runs into {}", t.name, w[0].2, w[1].2);
            }
        }
    }

    /// Takes a minute or more: `cargo test --release -p innards-content pop -- --ignored`.
    #[test]
    #[ignore]
    fn the_whole_song_is_clean() {
        let p = build();
        let r = render(&p, &RenderOptions { stems: true, ..Default::default() }, |_| true);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |a, x| a.max(x.abs()));
        // Reading between the samples, four times over.
        let between = |x: &[f32]| {
            let sinc = |t: f32| if t.abs() < 1e-6 { 1.0 } else { (std::f32::consts::PI * t).sin() / (std::f32::consts::PI * t) };
            x.windows(24).flat_map(|w| [0.25f32, 0.5, 0.75].map(|f| w.iter().enumerate().map(|(i, v)| {
                let t = i as f32 - 11.0 - f;
                v * sinc(t) * (0.5 + 0.5 * (std::f32::consts::PI * t / 12.5).cos())
            }).sum::<f32>())).fold(0.0f32, |a, x| a.max(x.abs()))
        };
        for side in [&r.left, &r.right] {
            let top = 20.0 * peak(side).max(between(side)).log10();
            println!("true peak {top:.2} dB");
            assert!(top < -1.0, "true peak {top} dB");
            assert!(peak(&side[side.len() - 4800..]) < 1e-3, "does not end in silence");
        }
        for (id, l, _) in &r.stems {
            assert!(peak(l) > 1e-2, "{} is never heard", p.track(*id).unwrap().name);
        }
    }
}
