//! Look, No Instruments: a cappella with a beatbox, 104 bpm, F major and
//! finally G.
//!
//! Every sound comes out of the same synthetic throat (`anatomy` and
//! `choral`): kick, snare and hats are consonants, the bass is a man going
//! "doom", and the flute over the drone is one overtone of his voice that
//! the tongue picks out. There is no other instrument in the song.

use innards_song::*;

use super::Song;
use crate::compose::*;

pub const SONG: Song = Song {
    id: "mouths",
    title: "Look, No Instruments",
    style: "a cappella",
    blurb: "Drums, bass, flute and engine are all mouths. Open one of the singers and pull the tongue around while it plays.",
    hue: 0.95,
    build,
};

const BPM: f64 = 104.0;

// Sections, in bars.
const BEAT: f64 = 5.0;
const VERSE_1: f64 = 9.0;
const CHORUS_1: f64 = 17.0;
const WHISTLE: f64 = 25.0;
const VERSE_2: f64 = 29.0;
const CHORUS_2: f64 = 37.0;
const CELLAR: f64 = 45.0;
const CHORUS_3: f64 = 53.0;
const LAST: f64 = 61.0;
const END: f64 = 66.0;

// ---- harmony -------------------------------------------------------------------

const VERSE: [&str; 8] = ["F", "C", "Bb", "F", "Dm7", "Bb", "Gm7", "C7"];
const CHORUS: [&str; 8] = ["F", "Am7", "Bbadd9", "C", "F", "Dm7", "Bb", "C"];
const DRONE: [&str; 4] = ["F", "F", "Bb", "F"];
/// Everybody holds their breath in the cellar.
const DOWN: [&str; 8] = ["Dm7", "Dm7", "Gm7", "Gm7", "Bb", "Bb", "C", "C7"];

// ---- words ---------------------------------------------------------------------

type Lines = [(f64, &'static str, &'static str)];

/// (beat, words, tune); pickups lie before the bar.
const WORDS_1: &Lines = &[
    (-0.5, "I sold the old pia-no", "f3:.5 a3! g3? f3:1 c4:.5! a3:.75"),
    (3.5, "I lost the last guitar\\", "a3:.5 c4! a3? g3 f3 g3:1.25!"),
    (7.5, "The drummer took the money", "f3:.5 bb3! a3? bb3 g3? d4! bb3:.75"),
    (11.5, "and drove off in my car", "a3:.5 c4! a3? g3 f3? f3:1.25!"),
    (15.5, "So now I keep the music", "a3:.5 d4! c4? d4 a3? f3! g3:.75"),
    (19.5, "(where nobody can look)", "a3:.5 bb3! a3? g3 f3? d4:1.25!"),
    (23.5, "between my teeth and shoulders", "c4:.5 d4! c4? bb3 c4? d4! bb3:.75"),
    (27.5, "is all the noise it took!", "c4:.5 bb3! a3? g3 a3? g3:1.25!"),
];
const WORDS_2: &Lines = &[
    (-0.5, "My tongue can do the trumpet", "f3:.5 a3! g3? f3 g3? c4! a3:.75"),
    (3.5, "(my lips can do the rain)", "a3:.5 c4! a3? g3 f3? g3:1.25!"),
    (7.5, "My *throat* can do a *motor*", "f3:.5 bb3! a3? bb3 g3? d4! bb3:.75"),
    (11.5, "a tunnel and a train", "a3:.5 c4! a3? g3 f3? f3:1.25!"),
    (15.5, "So if you lose your treasure", "a3:.5 d4! c4? d4 a3? f4! d4:.75"),
    (19.5, "your hammer and your horn", "a3:.5 bb3! a3? g3 f3? d4:1.25!"),
    (23.5, "remember there's an organ", "c4:.5 d4! c4? bb3 c4? d4! f4:.75"),
    (27.5, "you had when you were born!", "f4:.5 e4! d4? c4 d4? c4:1.25!"),
];
/// The voice flips up where the room gets higher.
const HOOK: &Lines = &[
    (0.0, "No strings no /keys", "c4:.5 f4:1.25! .:.25 c4:.5 e4:1.25!"),
    (4.0, "only a mouth and a little breeze~", "c4:.5! c4? a3 c4! d4? c4 a3! g3? f3:2.5!"),
    (16.0, "No wood no wire", "c4:.5 f4:1.25! .:.25 c4:.5 e4:1.25!"),
    (20.0, "open it wide! and the room gets ^higher~", "c4:.5! c4? d4 e4! f4? e4 f4! g4? a4:1! g4:2.25"),
];
const LAST_HOOK: &Lines = &[(0.0, "No strings no /keys~", "c4:.5 f4:1.25! .:.25 c4:.5 e4:1.5!"), (5.0, "only a mouth\\", "c4:.5 c4? a3 f3:3!")];

/// The answers in the chorus, on the choir's own chords.
fn lay(lines: &Lines, up: i32) -> Notes {
    lines.iter().flat_map(|(at, words, tune)| lyrics(words, tune).at(4.0 + at)).collect::<Notes>().up(up)
}

// ---- the band ------------------------------------------------------------------

/// Notes with sounds instead of words: `(beat, length, velocity, sound)`.
fn says(key: u8, hits: &[(f64, f64, f32, &str)]) -> Notes {
    hits.iter().map(|(at, len, vel, what)| Note::new(*at, *len, key, *vel).lyric(what)).collect()
}

const DOOM: &str = "[D UW M]";
const DUH: &str = "[D AH]";
const BA: &str = "[B AH]";

fn bass(chords: &[&str], busy: bool, seed: u64) -> Notes {
    let mut out = Vec::new();
    for (i, c) in chords.iter().enumerate() {
        let root = nearest(chord(c).0, 41.0);
        let next = nearest(chord(chords[(i + 1) % chords.len()]).0, 41.0);
        // A step below or above where it goes next.
        let lead = if next > root { next - 2 } else { next + 2 };
        let fifth = if root > 40 { root - 5 } else { root + 7 };
        let mut hits = vec![(0.0, 1.1, root, 0.95, DOOM), (1.5, 0.4, root, 0.7, DUH), (2.5, 0.85, fifth, 0.85, DOOM), (3.5, 0.4, lead, 0.7, BA)];
        if busy && i % 2 == 1 {
            hits[2] = (2.0, 0.4, fifth, 0.8, DUH);
            hits.insert(3, (2.75, 0.6, root + 12, 0.85, DOOM));
        }
        out.extend(hits.into_iter().map(|(at, len, key, vel, what)| Note::new(4.0 * i as f64 + at, len, key, vel).lyric(what)));
    }
    out.human(0.008, 0.06, seed)
}

/// The off-beats, short.
fn doos(chords: &[&str], center: u8, seed: u64) -> Notes {
    let mut out = Vec::new();
    for (i, keys) in voice_lead(chords, center).iter().enumerate() {
        let hits: &[(f64, f64, f32, &str)] = match i % 4 {
            3 => &[(0.5, 0.3, 0.6, "[D UW]"), (1.5, 0.3, 0.7, "[D UW]"), (2.0, 0.3, 0.6, "[D AH]"), (2.5, 0.9, 0.85, "[B AA P]")],
            1 => &[(0.5, 0.3, 0.6, "[D UW]"), (1.5, 0.35, 0.8, "[W AA P]"), (3.0, 0.3, 0.55, "[D UW]")],
            _ => &[(0.5, 0.3, 0.6, "[D UW]"), (1.5, 0.35, 0.8, "[W AA P]")],
        };
        for (at, len, vel, what) in hits {
            out.extend(keys.iter().map(|k| Note::new(4.0 * i as f64 + at, *len, *k, *vel).lyric(what)));
        }
    }
    out.human(0.01, 0.06, seed)
}

/// Long vowels that carry the chorus.
fn aahs(chords: &[&str], center: u8) -> Notes {
    let mut out = Vec::new();
    for (i, keys) in voice_lead(chords, center).iter().enumerate() {
        let what = if i % 4 == 0 { "[AA]" } else { "-" };
        out.extend(keys.iter().map(|k| Note::new(4.0 * i as f64, 4.0, *k, 0.7).lyric(what)));
    }
    out
}

/// `B` kick, `K` snare, `t` closed hat, `s` open hat; sixteenths.
fn beat(pattern: &str, which: &[char], key: u8, seed: u64) -> Notes {
    let mut out = Vec::new();
    for (i, c) in pattern.chars().filter(|c| !" |".contains(*c)).enumerate() {
        if !which.contains(&c) {
            continue;
        }
        let at = i as f64 * 0.25;
        let on = if i % 4 == 0 { 1.0 } else if i % 2 == 0 { 0.85 } else { 0.6 };
        let (len, vel, what) = match c {
            'B' => (0.2, 0.95, "[B AH]"),
            'b' => (0.15, 0.6, "[B AH]"),
            'K' => (0.18, 0.95, "[K EH]"),
            'k' => (0.1, 0.45, "[K EH]"),
            't' => (0.08, 0.75 * on, "[T S]"),
            's' => (0.3, 0.8, "[T S S]"),
            _ => continue,
        };
        out.push(Note::new(at, len, key, vel).lyric(what));
    }
    out.swing(0.25, 0.16).human(0.006, 0.07, seed)
}

const GROOVE: &str = "B.t. K.tB  .tB. K.tt | B.t. Kt.B  .tB. K.s.";
const FILL: &str = "B.t. K.tB  .tB. K.tt | B.tb KtbB  KkB. KkKK";
const HALF: &str = "B... ..t.  K... ..t. | B..b ..t.  K... .ts.";

/// Bars of a two bar beat; the last two are a fill.
fn beats_for(bars: usize, pattern: &str, which: &[char], key: u8, seed: u64) -> Notes {
    (0..bars / 2)
        .flat_map(|i| {
            // Stay in half time under the tongue flute until the last bar.
            let short_fill;
            let p = if (i + 1) * 2 != bars {
                pattern
            } else if pattern == HALF && bars == 4 {
                let (first, _) = HALF.split_once('|').unwrap();
                let (_, last) = FILL.split_once('|').unwrap();
                short_fill = format!("{first}|{last}");
                &short_fill
            } else {
                FILL
            };
            beat(p, which, key, seed + i as u64).at(8.0 * i as f64)
        })
        .collect()
}

// ---- the overtones ---------------------------------------------------------------

/// Where the knob `tongue` has to be for the `n`th overtone of `key`: the
/// mouth on "oh" lies at `REST`, and the patch tunes the tongue to the
/// nearest overtone from there.
fn tongue(n: u32, key: u8) -> f32 {
    const REST: f32 = 0.18;
    let hz = 440.0 * ((key as f32 - 69.0) / 12.0).exp2() * n as f32;
    let at = ((hz / 600.0).log2() - 0.1125) / 2.0;
    ((at - REST) / 0.6).clamp(-1.0, 1.0)
}

/// (beat, overtone): 8 is the key itself, 9 and 10 the second and third
/// above it, 12 the fifth.
const FLUTE: [(f64, u32); 14] = [
    (0.0, 8), (2.0, 9), (3.0, 10), (4.0, 12), (6.5, 10), (7.0, 9), (8.0, 8), (9.5, 9), (10.0, 10), (11.0, 9), (12.0, 8), (14.0, 8), (15.0, 9), (15.5, 10),
];
const FLUTE_END: [(f64, u32); 6] = [(0.0, 8), (2.0, 9), (3.0, 10), (4.0, 12), (8.0, 10), (10.0, 8)];

/// The tongue jumps from one to the next.
fn picks(from_bar: f64, key: u8, tune: &[(f64, u32)]) -> Vec<(f64, f32)> {
    let mut out: Vec<(f64, f32)> = Vec::new();
    for (at, n) in tune {
        let (bar, v) = (from_bar + at / 4.0, tongue(*n, key));
        if let Some(before) = out.last().map(|p| p.1) {
            out.push((bar - 0.012, before));
        }
        out.push((bar, v));
    }
    out
}

// ---------------------------------------------------------------------------------

fn build() -> Project {
    let mut s = Composer::new(SONG.title, BPM, "F", "major");
    s.p.notes = "Nothing in here but voices. Open “Tongue flute”, stop the song, hold a low F and drag in the picture of the head: the whistle on top is you.".into();

    let beatbox = s.bus("Beatbox", 0.06);
    let crowd = s.bus("The others", 0.6);
    let room = s.bus("Stairwell", 0.55);
    let echo = s.bus("Echo", 0.5);

    let lead = s.synth("The singer", "anatomy", "taken apart, still singing", 0.95);
    s.tweak(lead, &[("double", 0.12), ("room", 0.05), ("diction", 0.15), ("presence", 3.0)]);
    let friend = s.synth("Her friend", "anatomy", "taken apart, still singing", 0.88);
    s.tweak(friend, &[("voice", 6.0), ("double", 0.3), ("presence", 1.0)]);
    let choir = s.synth("Doo wah", "choral", "four round a microphone", 0.62);
    let wide = s.synth("Everybody", "choral", "clap along", 0.68);
    let bass_ = s.synth("Doom", "anatomy", "taken apart, still singing", 0.75);
    s.tweak(bass_, &[("voice", 3.0), ("size", 0.25), ("reed", 0.3), ("vibrato", 0.0), ("slide", -0.2), ("looseness", -0.4), ("compress", 0.7), ("room", 0.0), ("body", 3.0), ("diction", -0.4), ("phrasing", 0.0), ("breaths", 0.0)]);
    let flute = s.synth("Tongue flute", "anatomy", "grass between the teeth", 0.36);
    s.tweak(flute, &[("phrasing", 0.0), ("breaths", 0.0)]);
    let engine = s.synth("Motor", "anatomy", "yoi yoi yoi", 0.14);
    s.tweak(engine, &[("phrasing", 0.0), ("breaths", 0.0)]);
    let trumpet = s.synth("Lip trumpet", "anatomy", "taken apart, still singing", 0.12);
    s.tweak(trumpet, &[("voice", 1.0), ("size", -0.25), ("effort", 1.0), ("growl", 0.25), ("reed", 0.35), ("tongue", 0.35), ("lips", -0.8), ("vibrato", 1.6), ("presence", 4.0), ("phrasing", 0.0), ("breaths", 0.0)]);
    let machine = s.synth("The machine", "anatomy", "a word with the machine", 0.52);
    let mouse = s.synth("The mouse", "anatomy", "mouse in the choir", 0.2);
    let cellar = s.synth("Under the stairs", "anatomy", "under the stairs", 0.0);

    // Drums, basses and flutes take no breath between two hits.
    let person: &[(&str, f32)] = &[("phrasing", 0.0), ("breaths", 0.0), ("vibrato", 0.0), ("looseness", -0.6), ("room", 0.0), ("compress", 0.2), ("diction", -1.0)];
    let kick = s.synth("Buh", "anatomy", "taken apart, still singing", 0.03);
    s.tweak(kick, person);
    s.tweak(kick, &[("voice", 3.0), ("size", 0.6), ("lips", -0.6), ("breath", 0.2), ("effort", -0.7), ("slide", -1.0)]);
    let snare = s.synth("Keh", "anatomy", "taken apart, still singing", 0.05);
    s.tweak(snare, person);
    s.tweak(snare, &[("voice", 1.0), ("breath", 1.0), ("effort", 0.6), ("air", 4.0)]);
    let hats = s.synth("Ts", "anatomy", "taken apart, still singing", 0.08);
    s.tweak(hats, person);
    s.tweak(hats, &[("voice", 2.0), ("breath", 0.6), ("de-ess", 0.0), ("air", 4.0)]);
    let breath = s.synth("Breath", "anatomy", "wind through a keyhole", 0.45);

    for t in [kick, snare, hats] {
        s.route(t, beatbox);
    }
    for t in [choir, wide, friend] {
        s.route(t, crowd);
    }

    // ---- the beat ----
    let sections: &[(f64, usize, &str, &str)] = &[
        (BEAT, 4, GROOVE, "Buh tss keh"),
        (VERSE_1, 8, GROOVE, "Buh tss keh"),
        (CHORUS_1, 8, GROOVE, "Buh tss keh"),
        (WHISTLE, 4, HALF, "Half as much"),
        (VERSE_2, 8, GROOVE, "Buh tss keh"),
        (CHORUS_2, 8, GROOVE, "Buh tss keh"),
        (CELLAR + 2.0, 6, HALF, "On tiptoe"),
        (CHORUS_3, 8, GROOVE, "Buh tss keh"),
    ];
    for (i, (at, bars, pattern, name)) in sections.iter().enumerate() {
        let (seed, long) = (20 * i as u64, *bars as f64);
        s.clip(kick, *at, long, name, long, beats_for(*bars, pattern, &['B', 'b'], 36, seed + 1));
        s.clip(snare, *at, long, name, long, beats_for(*bars, pattern, &['K', 'k'], 57, seed + 2));
        s.clip(hats, *at, long, name, long, beats_for(*bars, pattern, &['t', 's'], 72, seed + 3));
    }
    s.clip(kick, LAST, 1.0, "Buh", 1.0, says(36, &[(0.0, 0.3, 1.0, "[B AH]")]));
    s.clip(snare, END - 2.0, 1.0, "Keh!", 1.0, says(57, &[(2.0, 0.2, 0.9, "[K EH]")]));

    // ---- bass ----
    s.clip(bass_, BEAT, 4.0, "Doom duh", 4.0, bass(&DRONE, false, 5));
    s.clip(bass_, VERSE_1, 8.0, "Doom duh", 8.0, bass(&VERSE, false, 6));
    s.clip(bass_, CHORUS_1, 8.0, "Doom doom", 8.0, bass(&CHORUS, true, 7));
    s.clip(bass_, VERSE_2, 8.0, "Doom duh", 8.0, bass(&VERSE, true, 8));
    s.clip(bass_, CHORUS_2, 8.0, "Doom doom", 8.0, bass(&CHORUS, true, 9));
    s.clip(bass_, CHORUS_3, 8.0, "Doom, higher", 8.0, bass(&CHORUS, true, 10).up(2));

    // ---- the others ----
    s.clip(choir, VERSE_1 + 4.0, 4.0, "Doo wah", 4.0, doos(&VERSE[4..], 57, 11));
    s.clip(choir, CHORUS_1, 8.0, "Doo wah", 8.0, doos(&CHORUS, 58, 12));
    s.clip(choir, VERSE_2, 8.0, "Doo wah", 8.0, doos(&VERSE, 57, 13));
    s.clip(choir, CHORUS_2, 8.0, "Doo wah", 8.0, doos(&CHORUS, 58, 14));
    s.clip(choir, CHORUS_3, 8.0, "Doo wah, higher", 8.0, doos(&CHORUS, 58, 15).up(2));
    s.clip(wide, CHORUS_2, 8.0, "Aah", 8.0, aahs(&CHORUS, 62));
    s.clip(wide, CELLAR, 8.0, "Holding their breath", 8.0, aahs(&DOWN, 57).vel(0.6));
    s.clip(wide, CHORUS_3, 8.0, "Aah, higher", 8.0, aahs(&CHORUS, 62).up(2));
    s.clip(wide, LAST, 3.0, "Aah", 3.0, aahs(&["G", "G", "G"], 60).vel(0.7));

    // ---- words ----
    // Clips begin a bar early for the pickups.
    s.clip(lead, VERSE_1 - 1.0, 9.0, "I sold the old piano", 9.0, lay(WORDS_1, 0));
    s.clip(lead, CHORUS_1, 8.0, "No strings, no keys", 8.0, lay(HOOK, 0).at(-4.0));
    s.clip(lead, VERSE_2 - 1.0, 9.0, "My tongue can do the trumpet", 9.0, lay(WORDS_2, 0));
    s.clip(lead, CHORUS_2, 8.0, "No strings, no keys", 8.0, lay(HOOK, 0).at(-4.0));
    s.clip(lead, CHORUS_3, 8.0, "No strings, higher", 8.0, lay(HOOK, 2).at(-4.0));
    s.clip(lead, LAST, 4.0, "Only a mouth", 4.0, lay(LAST_HOOK, 2).at(-4.0));
    // A third above where it fits.
    const THIRDS: &Lines = &[
        (0.0, "No strings no keys", "a4:.5 c5:1.25! .:.25 a4:.5 g4:1.25!"),
        (4.0, "only a mouth and a little breeze", "g4:.5! g4? e4 g4! g4? g4 e4! d4? d4:2.5!"),
        (16.0, "No wood no wire", "a4:.5 c5:1.25! .:.25 a4:.5 g4:1.25!"),
        (20.0, "open it wide and the room gets higher", "a4:.5! a4? a4 c5! d5? c5 d5! e5? d5:1! e5:2.25"),
    ];
    s.clip(friend, CHORUS_2, 8.0, "No strings, above", 8.0, lay(THIRDS, 0).at(-4.0).up(-12));
    s.clip(friend, CHORUS_3, 8.0, "No strings, on top", 8.0, lay(THIRDS, 2).at(-4.0));

    // ---- what the second verse brags about ----
    s.clip(trumpet, VERSE_2, 1.0, "Trumpet", 1.0, mel("c5:.25 .:.25 c5:.25 d5 f5:.75! .:.25 d5:.25 f5:.75!").at(0.0).cut(0.0, 4.0).into_iter().map(|n| n.lyric("[P AE]")).collect());
    s.clip(breath, VERSE_2 + 1.0, 1.0, "Rain", 1.0, says(72, &[(0.0, 3.6, 0.8, "[SH SH SH SH SH]")]));
    s.clip(engine, VERSE_2 + 2.0, 1.0, "Motor", 1.0, mel("d2:3.8"));
    s.clip(breath, VERSE_2 + 3.0, 1.0, "Train", 1.0, (0..8).map(|i| Note::new(0.5 * i as f64, 0.2, 70, if i % 4 == 0 { 0.95 } else { 0.6 }).lyric("[CH]")).collect());
    s.clip(trumpet, CHORUS_2 + 3.0, 1.0, "Trumpet", 1.0, mel(".:1 g4:.25 c5 e5:.75! d5:.25 c5:.5 d5:.75!").into_iter().map(|n| n.lyric("[P AE]")).collect());
    s.clip(trumpet, CHORUS_3 + 3.0, 1.0, "Trumpet", 1.0, mel(".:1 a4:.25 d5 f#5:.75! e5:.25 d5:.5 e5:.75!").into_iter().map(|n| n.lyric("[P AE]")).collect());

    // ---- the cellar ----
    s.clip(machine, CELLAR, 2.0, "Nothing here is made of wire", 2.0, lyrics("Nothing here is made of wire", "d3:.5! d3? d3! d3? f3! d3? a3:1.5!"));
    s.clip(mouse, CELLAR + 2.0, 2.0, "Who said that?", 2.0, lyrics("Who said that", "d5:.5 f5:1! d5:1.25").at(1.0));
    s.clip(cellar, CELLAR + 3.0, 3.0, "I ate the old piano", 3.0, lyrics("I ate the old pia-no", "g2:.5 bb2! g2? bb2:1! g2:.75! d2:1.75").at(3.5));
    s.clip(mouse, CELLAR + 6.0, 1.0, "Oh dear", 1.0, lyrics("Oh dear", "g5:.75! e5:1.5").at(0.5));
    s.clip(engine, CELLAR + 4.0, 4.0, "Digesting", 4.0, mel("bb1:7.5 .:.5 c2:7.5"));
    s.clip(cellar, CELLAR + 7.0, 1.0, "And the drums", 1.0, lyrics("and the drums", "c2:.5 c2? c2:1.5!").at(1.0));

    // ---- one man, two voices ----
    s.clip(flute, 0.0, 9.0, "Two notes, one mouth", 9.0, says(41, &[(0.5, 15.0, 0.8, ""), (16.0, 19.5, 0.75, "")]));
    s.clip(flute, WHISTLE, 4.0, "Two notes, one mouth", 4.0, says(41, &[(0.0, 15.8, 0.95, "")]));
    s.clip(flute, LAST, 5.0, "Two notes, one mouth", 5.0, says(43, &[(0.0, 15.5, 0.8, "")]));
    let tongue_ = s.instrument(flute);
    s.set(tongue_, &[("overtones", 1.0), ("body", 2.0)]);
    let mut lane = picks(1.0, 41, &FLUTE);
    lane.extend(picks(BEAT, 41, &FLUTE));
    lane.extend(picks(WHISTLE, 41, &FLUTE));
    lane.extend(picks(LAST, 43, &FLUTE_END));
    s.automate(flute, tongue_, "tongue", &lane);

    // Breaths into the next section.
    for (at, vel) in [(BEAT, 0.5), (CHORUS_1, 0.7), (CHORUS_2, 0.7), (CHORUS_3, 0.9)] {
        s.clip(breath, at - 1.0, 1.0, "Breathe in", 1.0, says(70, &[(1.6, 2.2, vel, "[HH AA]")]));
    }

    for (bar, name) in [
        (0.0, "One mouth"), (BEAT, "Beatbox"), (VERSE_1, "Verse"), (CHORUS_1, "No strings"), (WHISTLE, "Tongue flute"), (VERSE_2, "What a mouth can do"),
        (CHORUS_2, "No strings"), (CELLAR, "Under the stairs"), (CHORUS_3, "Higher"), (LAST, "One mouth again"),
    ] {
        s.marker(bar, name);
    }

    // ---- desk ----
    let boom = s.fx(kick, "eq", "");
    s.set(boom, &[("low freq", 90.0), ("low gain", 9.0), ("freq 2", 450.0), ("gain 2", -6.0), ("high cut", 7000.0)]);
    let snap = s.fx(snare, "eq", "");
    s.set(snap, &[("low cut", 180.0), ("freq 3", 1900.0), ("gain 3", 3.0), ("high gain", 3.0)]);
    let thin = s.fx(hats, "eq", "");
    s.set(thin, &[("low cut", 3000.0), ("high gain", 3.0)]);
    let clear = s.fx(crowd, "eq", "");
    s.set(clear, &[("low cut", 130.0), ("freq 2", 350.0), ("gain 2", -2.5), ("freq 4", 3000.0), ("gain 4", -2.0)]);
    s.fx(crowd, "glue", "Mix bus");
    s.fx(beatbox, "glue", "Drum room");
    let tiles = s.fx(room, "room", "Tiled bathroom");
    let e = s.fx(echo, "echo", "Quarter note throw");
    for id in [tiles, e] {
        s.set(id, &[("mix", 1.0)]);
    }

    for (track, gain, pan, wet) in [
        (lead, 1.5, 0.0, -19.0), (friend, -6.0, 0.15, -14.0), (choir, -4.5, 0.0, -14.0), (wide, -9.0, 0.0, -14.0), (bass_, -2.0, 0.0, -30.0),
        (flute, -8.0, 0.0, -10.0), (engine, -7.0, -0.2, -18.0), (trumpet, -7.0, 0.3, -12.0), (machine, -3.0, -0.25, -12.0), (mouse, -5.0, 0.4, -8.0),
        (cellar, -1.0, -0.1, -8.0), (kick, 1.5, 0.0, -30.0), (snare, -2.0, 0.05, -16.0), (hats, -3.0, -0.2, -20.0), (breath, -12.0, 0.0, -12.0),
    ] {
        s.mix(track, gain, pan);
        s.send(track, room, wet);
    }
    s.send(lead, echo, -60.0);
    let throw = s.track(lead).sends.len() - 1;
    let mut lane = vec![(0.0, -60.0)];
    for at in [VERSE_1 + 7.4, CHORUS_1 + 2.0, CHORUS_1 + 6.3, VERSE_2 + 7.4, CHORUS_2 + 2.0, CHORUS_2 + 6.3, CHORUS_3 + 2.0, CHORUS_3 + 6.3, LAST + 1.6] {
        lane.extend([(at - 0.02, -60.0), (at, -9.0), (at + 0.5, -9.0), (at + 0.55, -60.0)]);
    }
    s.lane(lead, Target::Send(throw), &lane);
    s.send(mouse, echo, -10.0);
    s.lane(flute, Target::Gain, &[(0.0, -8.0), (WHISTLE - 0.1, -8.0), (WHISTLE, -5.0), (LAST - 0.1, -5.0), (LAST, -8.0)]);
    s.track(flute).show_automation = true;

    let last = s.fx(MASTER, "master", "Gentle finish");
    s.set(last, &[("loudness", 4.0), ("ceiling", -1.2)]);
    s.finish()
}
