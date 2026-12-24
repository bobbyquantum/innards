//! The Other Nickel: a ferryman's story for guitar, brushes and pedal steel.
//!
//! The guitar is written as strings and frets, so every chord lies under a
//! hand and every note rings until its string is used again. The steel is
//! written as chords that lean into each other: tones that move are slid, and
//! tones that stay keep ringing.

use innards_song::{MASTER, Project, Target, TempoPoint, beats};

use super::Song;
use crate::Composer;
use crate::compose::{Notes, Shape as _, mel};
use crate::fretboard::{STANDARD, Shape, Take, Touch};

pub const SONG: Song = Song {
    id: "americana",
    title: "The Other Nickel",
    style: "Americana",
    blurb: "A ferryman's son, one flat-top guitar and a promise: open Flat-top, then its soundbox, and turn the wood up and down while he sings.",
    hue: 0.1,
    build,
};

// ---- form, in bars ---------------------------------------------------------------

const INTRO: f64 = 0.0;
const VERSE_1: f64 = 4.0;
const CHORUS_1: f64 = 20.0;
const LINK: f64 = 28.0;
const VERSE_2: f64 = 30.0;
const CHORUS_2: f64 = 38.0;
const BREAK: f64 = 46.0;
const VERSE_3: f64 = 54.0;
const CHORUS_3: f64 = 62.0;
const TAG: f64 = 70.0;
const OUT: f64 = 72.0;
const BELL: f64 = 77.0;
const END: f64 = 80.0;

const BPM: f64 = 80.0;

/// Two chords in a bar are separated by a space, bars by `|`.
const VERSE_A: &str = "G | C9 | G | D/F# | Em | C9 | G D | G";
const VERSE_B: &str = "G | C9 | G/B | D | Em | C9 | Am7 D7 | G";
const VERSE: &str = "G | C9 | G/B | D | Em | C9 | G D | G";
const CHORUS: &str = "C | G | D/F# | Em | C | G/B | Am7 D7 | G";
const LAST_CHORUS: &str = "C | G | D/F# | Em | C | G/B | Am7 D7 | Em";
const SOLO: &str = "G | B7 | Em | C | G/B | C9 | Am7 D | G";

fn bars(chords: &str) -> Vec<Vec<&str>> {
    chords.split('|').map(|b| b.split_whitespace().collect()).collect()
}

/// How each chord is held, and the string the thumb starts on.
fn grip(chord: &str) -> (Shape, usize) {
    let (frets, thumb) = match chord {
        "G" => ("320003", 6),
        "G/B" => ("x20033", 5),
        "C" => ("x32010", 5),
        "C9" => ("x32033", 5),
        "Cm" => ("x35543", 5),
        "D" => ("xx0232", 4),
        "D7" => ("xx0212", 4),
        "D/F#" => ("2x0232", 6),
        "Em" => ("022000", 6),
        "Am7" => ("x02010", 5),
        "B7" => ("x21202", 5),
        _ => panic!("nobody showed him {chord}"),
    };
    (STANDARD.shape(frets), thumb)
}

// ---- the guitar --------------------------------------------------------------------

const FERRYMAN: Touch = Touch { late: 0.0, loose: 6.0, uneven: 0.09, seed: 61 };

/// Thumb on the beat, fingers between. Two bars never come out quite alike:
/// the hand has favourite turns for every chord.
fn picking(chords: &str, variant: usize) -> Take {
    let mut t = Take::new(STANDARD);
    for (i, bar) in bars(chords).iter().enumerate() {
        let at = i as f64 * 4.0;
        let turn = (i + variant) % 4;
        for (h, chord) in bar.iter().enumerate() {
            let (shape, _) = grip(chord);
            let whole = match (*chord, turn) {
                ("G", 0) => "6+2! . 4 3 6? 2 4 1",
                ("G", 1) => "6 3 4+2 . 5=0>2 3 4 2",
                ("G", 2) => "6+1! 3? 4 2 6? 3 4 2",
                ("G", _) => "6 . 4+2 3 6? 1 4 2",
                ("G/B", 0 | 2) => "5+2! . 4 3 5? 2 4 1",
                ("G/B", _) => "5 3 4 2 5+1 3? 4 2",
                ("C9" | "C", 0) => "5+2! . 4=0>2 3 5? 2 4 1",
                ("C9" | "C", 1) => "5 3 4+2 . 5? 3 4 1",
                ("C9" | "C", 2) => "5+1! 3? 4 2 5? 4=0>2 3 2",
                ("C9" | "C", _) => "5 . 4+2 3 5? 1 4 2",
                ("D", 0 | 2) => "4+1! . 3 2 4? 1=0>2 3 2",
                ("D", _) => "4 2 3+1 . 4? 2 3 1",
                ("D/F#", 0 | 2) => "6+1! . 4 3 6? 2 4 1",
                ("D/F#", _) => "6 3 4+2 . 6? 1 4 2",
                ("Em", 0 | 2) => "6+2! . 4=0>2 3 6? 2 4 1",
                ("Em", _) => "6 3 4+2 . 6? 3 4 1",
                ("B7", _) => "5+2! . 4 3 5? 2 4 1",
                ("Cm", _) => "5+1! 3 4 2 5? 3 2 1",
                _ => "5+2! . 4 3 5? 2 4 1",
            };
            if bar.len() == 1 {
                t.pick(at, 0.5, shape, whole);
            } else {
                let half = match *chord {
                    "D" | "D7" => "4+1 3 2 1?",
                    "Am7" => "5+2! . 4 3",
                    _ => "6+2! . 4 3",
                };
                t.pick(at + 2.0 * h as f64, 0.5, shape, half);
            }
        }
    }
    t
}

/// Chords left to ring, for when the song holds its breath.
fn slow_picking(chords: &str) -> Take {
    let mut t = Take::new(STANDARD);
    for (i, bar) in bars(chords).iter().enumerate() {
        for (h, chord) in bar.iter().enumerate() {
            let (shape, thumb) = grip(chord);
            let at = i as f64 * 4.0 + h as f64 * 2.0;
            let next = if thumb == 6 { 4 } else { thumb - 1 };
            let after = if next == 4 { 3 } else { 2 };
            let part = if bar.len() == 2 {
                format!("{thumb} {next}? {after}+1 .")
            } else if i % 2 == 0 {
                format!("{thumb}! {next}? {after} 2 1! . . 2?")
            } else {
                format!("{thumb} . {next}+2 . 1? . {after}? .")
            };
            t.pick(at, 0.5, shape, &part);
        }
    }
    t
}

/// The second guitar: the same chords five frets up in D shapes, strummed.
fn strummed(chords: &str, lift: f32) -> Take {
    let neck = STANDARD.capo(5);
    let mut t = Take::new(neck);
    let list = bars(chords);
    for (i, bar) in list.iter().enumerate() {
        for (h, chord) in bar.iter().enumerate() {
            let shape = neck.shape(match *chord {
                "G" => "xx0232",
                "G/B" => "2x0232",
                "C" | "C9" => "320033",
                "D" | "D/F#" => "x02220",
                "D7" => "x02020",
                "Em" => "x24432",
                "Am7" => "022030",
                "Cm" => "355333",
                _ => panic!("no shape for {chord}"),
            });
            let at = i as f64 * 4.0 + h as f64 * 2.0;
            let half = bar.len() == 2;
            // Sixteenths; most of them only move the hand.
            let stroke = match (half, i % 4, i + 1 == list.len()) {
                (true, ..) => if h == 0 { "B... d.du" } else { "D..u d.du" },
                (_, _, true) => "D... .... d... ....",
                (_, 3, _) => "B... D..u .ud. D.xu",
                (_, 1, _) => "B... D... .ud. D..u",
                _ => "B... D..u ..d. D.du",
            };
            t.strum(at, 0.25, shape, stroke);
        }
    }
    let end = list.len() as f64 * 4.0;
    t.shape_level(&[(0.0, 0.85 * lift), (end - 4.0, lift), (end, 0.9 * lift)]);
    t
}

// ---- bass and drums ------------------------------------------------------------------

fn bass_note(chord: &str) -> (u8, u8) {
    // The root, and the fifth under or over it.
    match chord {
        "G" => (43, 38),
        "G/B" => (35, 43),
        "C" | "C9" => (36, 43),
        "Cm" => (36, 43),
        "D" | "D7" => (38, 45),
        "D/F#" => (42, 38),
        "Em" => (40, 35),
        "Am7" => (33, 40),
        "B7" => (35, 42),
        _ => panic!("no bass for {chord}"),
    }
}

/// `busy` 0 holds long notes, 1 plays two to a bar, 2 walks into the next chord.
fn bass(chords: &str, busy: u8, after: &str) -> Notes {
    let mut out = Notes::new();
    let list: Vec<_> = bars(chords);
    let mut add = |at: f64, len: f64, key: u8, vel: f32| {
        out.push(innards_song::Note::new(at, len, key, vel));
    };
    for (i, bar) in list.iter().enumerate() {
        let at = i as f64 * 4.0;
        let next = bass_note(list.get(i + 1).map_or(after, |b| b[0])).0;
        if bar.len() == 2 {
            add(at, 1.85, bass_note(bar[0]).0, 0.74);
            add(at + 2.0, 1.4, bass_note(bar[1]).0, 0.68);
            if busy == 2 {
                add(at + 3.5, 0.45, step_to(next, bass_note(bar[1]).0), 0.55);
            }
            continue;
        }
        let (root, fifth) = bass_note(bar[0]);
        match (busy, i % 2) {
            (0, _) => add(at, 3.6, root, 0.66),
            (1, _) => {
                add(at, 1.8, root, 0.75);
                add(at + 2.0, 1.7, fifth, 0.62);
            }
            (_, 0) => {
                add(at, 1.45, root, 0.8);
                add(at + 1.5, 0.45, root, 0.5);
                add(at + 2.0, 1.4, fifth, 0.7);
                add(at + 3.5, 0.45, step_to(next, fifth), 0.6);
            }
            _ => {
                add(at, 1.85, root, 0.8);
                add(at + 2.0, 0.9, fifth, 0.68);
                add(at + 3.0, 0.9, step_to(next, fifth), 0.64);
            }
        }
    }
    out
}

/// A note of G major next to `to`, on the side of `from`.
fn step_to(to: u8, from: u8) -> u8 {
    let up = from > to;
    (1..=2).map(|d| if up { to + d } else { to - d }).find(|k| [0, 2, 4, 6, 7, 9, 11].contains(&(k % 12))).unwrap_or(to)
}

const KICK: u8 = 36;
const TAP: u8 = 38;
const SWEEP: u8 = 39;
const SLAP: u8 = 40;
const FOOT: u8 = 44;
const RIDE: u8 = 51;
const SWELL: u8 = 49;

/// One hand draws circles, the other taps two and four.
fn brushes(n_bars: usize, busy: u8) -> Notes {
    let mut out = Notes::new();
    let mut hit = |at: f64, len: f64, key: u8, vel: f32| out.push(innards_song::Note::new(at, len, key, vel));
    for i in 0..n_bars {
        let at = i as f64 * 4.0;
        for (b, v) in [(0.0, 0.42), (1.0, 0.72), (2.0, 0.45), (3.0, 0.76)] {
            hit(at + b, 0.86, SWEEP, v);
        }
        hit(at + 1.0, 0.2, FOOT, 0.4);
        hit(at + 3.0, 0.2, FOOT, 0.44);
        if busy == 0 {
            hit(at, 0.3, KICK, 0.34);
            hit(at + 3.0, 0.2, TAP, 0.36);
            if i % 2 == 1 {
                hit(at + 3.75, 0.2, TAP, 0.18);
            }
            continue;
        }
        let k = busy as f32;
        hit(at, 0.3, KICK, 0.52 + 0.06 * k);
        hit(at + if i % 2 == 0 { 2.5 } else { 2.0 }, 0.3, KICK, 0.4 + 0.06 * k);
        let (key, loud) = if busy == 2 { (SLAP, 0.62) } else { (TAP, 0.56) };
        hit(at + 1.0, 0.2, key, loud);
        hit(at + 3.0, 0.2, key, loud + 0.05);
        for (b, v) in [(0.5, 0.2), (1.75, 0.17), (2.5, 0.24), (2.75, 0.16), (3.5, 0.26)] {
            if !(i * 7 + (b * 4.0) as usize).is_multiple_of(5) {
                hit(at + b, 0.2, TAP, v);
            }
        }
        if busy == 2 {
            for (b, v) in [(0.0, 0.5), (1.0, 0.36), (2.0, 0.46), (2.75, 0.24), (3.0, 0.38)] {
                hit(at + b, 0.5, RIDE, v);
            }
        }
        if i + 1 == n_bars {
            // Round the drums and into the next part.
            for (b, key, v) in [(3.25, TAP, 0.4), (3.5, 45, 0.5), (3.75, 41, 0.56)] {
                hit(at + b, 0.3, key, v);
            }
        }
    }
    out
}

// ---- the steel -------------------------------------------------------------------------

/// Chords on the steel: when, which strings, from low to high, and how hard.
/// A chord with 0 for loudness is only slid to. Strings keep their place in
/// the list; one that stays where it is rings on.
fn steel(chords: &[(f64, &[u8], f32)], end: f64) -> Notes {
    let mut out: Notes = Vec::new();
    // Which note each string is sounding.
    let mut strings: Vec<usize> = Vec::new();
    for (i, (at, keys, vel)) in chords.iter().enumerate() {
        let stop = chords.get(i + 1).map_or(end, |c| c.0);
        let picked = *vel > 0.0;
        let loud = if picked { *vel } else { 0.5 };
        let mut now = Vec::new();
        for (s, key) in keys.iter().enumerate() {
            let before = strings.get(s).copied().filter(|n| !picked && out[*n].end() == beats(*at));
            if let Some(n) = before.filter(|n| out[*n].key == *key) {
                out[n].len = beats(stop) - out[n].start;
                now.push(n);
                continue;
            }
            // Fingerpicks reach the strings one after another.
            let late = if picked { s as f64 * 0.035 } else { 0.0 };
            let mut n = innards_song::Note::new(*at, stop - at, *key, loud);
            n.start += beats(late);
            n.len -= beats(late);
            n.slide = before.is_some();
            now.push(out.len());
            out.push(n);
        }
        strings = now;
    }
    out
}

// ---- singing -----------------------------------------------------------------------------

/// When the syllables of a line begin, in beats from the bar it belongs to,
/// and when it ends.
type Meter = (&'static [f64], f64);
const LONG: Meter = (&[-0.5, 0.0, 1.0, 1.5, 2.5, 3.0, 3.5, 4.0], 5.7);
const OVER: Meter = (&[-0.5, 0.0, 1.0, 1.5, 2.5, 3.0, 4.0], 5.6);
const SHORT: Meter = (&[-0.5, 0.0, 1.0, 2.0, 3.5, 4.0], 6.0);
const TALE: Meter = (&[-1.0, -0.5, 0.0, 1.0, 1.5, 2.5, 3.0], 5.8);
const KNEE: Meter = (&[-1.0, -0.5, 0.0, 1.0, 1.5, 3.5, 4.0], 5.9);
const MORE: Meter = (&[-1.0, -0.5, 0.0, 1.0, 1.5, 2.5, 3.0, 4.0], 6.2);
const NOBODY: Meter = (&[0.0, 1.0, 1.5, 2.0, 3.0, 3.5, 4.0, 5.0, 5.5], 7.1);
const STILL: Meter = (&[-0.5, 0.0, 1.0, 1.5, 2.0, 3.0, 3.5, 4.0, 5.0, 5.5], 7.1);

struct Verse {
    notes: Notes,
}

impl Verse {
    fn new() -> Self {
        Self { notes: Vec::new() }
    }
    /// `at` in beats; as many keys as syllables, more keys carry the last one on.
    fn line(mut self, at: f64, meter: Meter, words: &str, keys: &[u8]) -> Self {
        let syllables: Vec<&str> = words.split_whitespace().collect();
        let (times, end) = meter;
        assert_eq!(syllables.len(), times.len(), "{words}");
        assert!(keys.len() >= times.len(), "{words}");
        for (i, t) in times.iter().enumerate() {
            let stop = times.get(i + 1).copied().unwrap_or(end);
            let tail = if i + 1 == times.len() { &keys[i..] } else { &keys[i..=i] };
            for (k, key) in tail.iter().enumerate() {
                // A turn at the end of the word takes a quarter beat a note.
                let turn = 0.3 * (tail.len() - 1) as f64;
                let (from, to) = match (k, tail.len()) {
                    (0, 1) => (*t, stop),
                    (0, _) => (*t, t + 0.5),
                    (k, n) if k + 1 == n => (t + 0.2 + turn, stop),
                    (k, _) => (t + 0.2 + 0.3 * k as f64, t + 0.5 + 0.3 * k as f64),
                };
                let vel = if t.fract() == 0.0 { 0.78 } else { 0.68 };
                let text = if k == 0 { syllables[i] } else { "-" };
                self.notes.push(innards_song::Note::new(at + from, to - from, *key, vel).lyric(text));
            }
        }
        self
    }
}

/// Every vocal clip starts a bar early, so that pickups fit in.
const PICKUP: f64 = 4.0;

fn verse_1() -> Notes {
    let l = |n: f64| PICKUP + n * 8.0;
    Verse::new()
        .line(l(0.0), LONG, "My fa- ther ran the fer- ry here", &[50, 55, 55, 59, 59, 62, 60, 60])
        .line(l(1.0), SHORT, "For thir- ty years and four", &[59, 62, 59, 55, 55, 57])
        .line(l(2.0), OVER, "A ni- ckel took you o- ver", &[57, 62, 62, 64, 62, 62, 60])
        .line(l(3.0), TALE, "And a sto- ry cost no more", &[55, 57, 59, 57, 55, 54, 55])
        .line(l(4.0), LONG, "Two rings came from the oth- er side", &[50, 55, 55, 59, 59, 62, 62, 64])
        .line(l(5.0), SHORT, "And he would get his coat", &[62, 62, 59, 55, 55, 57])
        .line(l(6.0), LONG, "And half the love in two small towns", &[59, 62, 62, 64, 62, 60, 59, 60])
        .line(l(7.0), SHORT, "Was car- ried in that boat", &[57, 60, 59, 57, 54, 55])
        .notes
}

fn verse_2() -> Notes {
    let l = |n: f64| PICKUP + n * 8.0;
    Verse::new()
        .line(l(0.0), OVER, "You took the last one o- ver", &[50, 55, 55, 59, 59, 62, 60])
        .line(l(1.0), KNEE, "With your suit- case on your knee", &[57, 59, 62, 59, 55, 55, 57])
        .line(l(2.0), LONG, "One ni- ckel out one ni- ckel home", &[59, 62, 62, 64, 59, 62, 59, 60])
        .line(l(3.0), SHORT, "Is what you gave to me", &[57, 59, 57, 55, 54, 55])
        .notes
}

fn verse_3() -> Notes {
    let l = |n: f64| PICKUP + n * 8.0;
    Verse::new()
        .line(l(0.0), OVER, "I've kept your oth- er ni- ckel", &[50, 55, 55, 59, 59, 62, 60])
        .line(l(1.0), KNEE, "In a jar a- bove the door", &[57, 59, 62, 59, 55, 55, 57])
        .line(l(2.0), OVER, "The high- way's full of head- lights", &[59, 62, 62, 64, 62, 62, 60])
        .line(l(3.0), MORE, "And they don't need me a- ny more", &[55, 57, 59, 57, 55, 55, 54, 55])
        .notes
}

fn chorus(third: bool, high: bool) -> Notes {
    let l = |n: f64| PICKUP + n * 8.0;
    // The other voice keeps to thirds and sixths above.
    let (a, b, c, d): (&[u8], &[u8], &[u8], &[u8]) = if high {
        (&[67, 67, 66, 67, 66, 64, 67, 62, 62], &[60, 66, 64, 62, 62, 64], &[64, 67, 67, 66, 67, 66, 64, 67, 62, 67], &[64, 64, 62, 60, 57, 59])
    } else {
        (&[64, 64, 62, 64, 62, 60, 62, 59, 59], &[57, 62, 60, 57, 57, 59], &[60, 64, 64, 62, 64, 62, 60, 62, 59, 62], &[60, 60, 59, 57, 54, 55])
    };
    let window = if third { "But I'll keep a light in the win- dow love" } else { "I still keep a light in the win- dow though" };
    Verse::new()
        .line(l(0.0), NOBODY, "No- bo- dy rings for the fer- ry now", a)
        .line(l(1.0), SHORT, "The ri- ver runs the same", b)
        .line(l(2.0), STILL, window, c)
        .line(l(3.0), SHORT, "In case you ring a- gain", d)
        .notes
}

fn tag() -> Notes {
    const FARE: Meter = (&[-0.5, 0.0, 1.0, 1.5], 3.6);
    const HOME: Meter = (&[0.5, 2.0], 6.4);
    Verse::new()
        .line(PICKUP + 4.0, FARE, "Your fare is paid", &[60, 60, 60, 63])
        .line(PICKUP + 8.0, HOME, "Come home", &[62, 59, 57, 55])
        .notes
}

// ---- the session ---------------------------------------------------------------------------

fn build() -> Project {
    let mut s = Composer::new("The Other Nickel", BPM, "G", "major");
    s.p.notes = "The fare was a nickel each way. She paid for both and used one.\n\n\
        Two rings of the bell on the far bank meant somebody wanted to come across. \
        They are in the song twice: once in the first verse, when he tells it, and once more.\n\n\
        Flat-top: every note rings until its string is played again, as on a real neck. Notes marked as slides are \
        hammered on or slid along the frets with the left hand. Open “soundbox” for the forty-eight resonances of the wood.\n\n\
        Steel: chords that touch are not picked again. Each string slides to its nearest new note, and the ones that stay, stay."
        .into();
    for (at, name) in [
        (INTRO, "River bank"),
        (VERSE_1, "My father"),
        (CHORUS_1, "Nobody rings"),
        (LINK, "Oars"),
        (VERSE_2, "Last one over"),
        (CHORUS_2, "Nobody rings"),
        (BREAK, "Fiddle, then steel"),
        (VERSE_3, "A jar above the door"),
        (CHORUS_3, "Nobody rings"),
        (TAG, "Paid"),
        (OUT, "Far bank"),
        (BELL, "Two rings"),
    ] {
        s.marker(at, name);
    }
    // He waits at the ends of lines and hurries a little when he sings out.
    for (bar, bpm) in [
        (INTRO, 77.0), (3.5, 75.0), (VERSE_1, 78.0), (12.0, 79.5), (19.5, 77.5), (CHORUS_1, 81.0), (LINK, 80.0), (VERSE_2, 80.0),
        (CHORUS_2, 82.0), (BREAK, 82.0), (53.5, 78.0), (VERSE_3, 76.5), (61.5, 73.0), (CHORUS_3, 81.5), (69.0, 80.0), (TAG, 76.0),
        (TAG + 1.0, 72.0), (OUT, 74.0), (75.0, 71.0), (76.0, 66.0),
    ] {
        let tick = beats(bar * 4.0);
        s.p.tempo.retain(|t| t.tick != tick);
        s.p.tempo.push(TempoPoint::new(tick, bpm));
    }

    // ---- players
    let flat_top = s.synth("Flat-top", "strum", "bare fingertips", 0.1);
    let second = s.synth("Second guitar", "strum", "attic parlour", 0.13);
    let bass_t = s.synth("Upright", "upright", "walking home", 0.72);
    let drums = s.synth("Brushes", "brushes", "after closing time", 0.03);
    let steel_t = s.synth("Steel", "steel", "last light on the wires", 0.55);
    let fiddle = s.synth("Fiddle", "bowed", "village fiddle", 0.92);
    let low = s.synth("Low strings", "bowed", "lonely cello", 0.86);
    let piano = s.synth("Parlour piano", "grand", "practice upright", 0.62);
    let lead = s.synth("Ferryman", "singer", "rook, gravel road", 0.0);
    let other = s.synth("From the other side", "singer", "milo, clear lead", 0.48);
    let bell = s.synth("Bell on the far bank", "bells", "hand bell", 0.17);
    let night = s.audio("Night air", 0.4);
    let voices = s.bus("Voices", 0.98);
    let band = s.bus("Band", 0.08);
    let room = s.bus("Porch", 0.3);
    let hall = s.bus("Valley", 0.45);

    // ---- flat-top
    let play = |s: &mut Composer, at: f64, chords: &str, name: &str, slow: bool, level: &[(f64, f32)]| {
        let mut t = if slow { slow_picking(chords) } else { picking(chords, at as usize / 2) };
        t.shape_level(level);
        let n = bars(chords).len() as f64;
        let who = Touch { seed: FERRYMAN.seed + at as u64, ..FERRYMAN };
        s.clip(flat_top, at, n, name, n, t.notes(n * 4.0, BPM, &who));
    };
    play(&mut s, INTRO, "G | C9 | G | D", "By himself", false, &[(0.0, 0.95), (8.0, 1.12), (16.0, 0.9)]);
    play(&mut s, VERSE_1, VERSE_A, "First verse", false, &[(0.0, 0.8), (32.0, 0.9)]);
    play(&mut s, VERSE_1 + 8.0, VERSE_B, "First verse, on", false, &[(0.0, 0.85), (32.0, 1.0)]);
    play(&mut s, CHORUS_1, CHORUS, "Chorus", false, &[(0.0, 1.05)]);
    play(&mut s, LINK, "G | C9", "Oars", false, &[(0.0, 1.05), (8.0, 0.9)]);
    play(&mut s, VERSE_2, VERSE, "Second verse", false, &[(0.0, 0.9)]);
    play(&mut s, CHORUS_2, CHORUS, "Chorus", false, &[(0.0, 1.1)]);
    play(&mut s, BREAK, SOLO, "Behind the fiddle", false, &[(0.0, 1.0), (28.0, 1.05), (32.0, 0.8)]);
    play(&mut s, VERSE_3, VERSE, "Nearly alone", true, &[(0.0, 0.8), (24.0, 0.85), (32.0, 1.0)]);
    play(&mut s, CHORUS_3, LAST_CHORUS, "Chorus", false, &[(0.0, 1.15)]);
    play(&mut s, TAG, "C | Cm", "Paid", true, &[(0.0, 0.9)]);
    let mut t = picking("G | C9 | G | C9", 0);
    t.pick(16.0, 0.5, STANDARD.shape("320003"), "6 5? 4? 3 2 1!");
    t.shape_level(&[(0.0, 0.85), (16.0, 0.6), (20.0, 0.75)]);
    s.clip(flat_top, OUT, END - OUT, "Home", END - OUT, t.notes(30.0, BPM, &FERRYMAN));

    // ---- second guitar
    for (at, chords, lift) in [(CHORUS_1, CHORUS, 0.78), (CHORUS_2, CHORUS, 0.9), (BREAK + 4.0, "G/B | C9 | Am7 D | G", 0.85), (CHORUS_3, LAST_CHORUS, 1.0)] {
        let n = bars(chords).len() as f64;
        let who = Touch { late: 7.0, loose: 6.0, uneven: 0.12, seed: 7 + at as u64 };
        s.clip(second, at, n, "Strummed, capo five", n, strummed(chords, lift).notes(n * 4.0, BPM, &who));
    }

    // ---- bass
    for (at, chords, busy, after, name) in [
        (VERSE_1 + 8.0, VERSE_B, 0, "C", "Long ones"),
        (CHORUS_1, CHORUS, 2, "G", "Chorus"),
        (LINK, "G | C9", 1, "G", "Oars"),
        (VERSE_2, VERSE, 1, "C", "Two to a bar"),
        (CHORUS_2, CHORUS, 2, "G", "Chorus"),
        (BREAK, SOLO, 2, "G", "Behind the fiddle"),
        (VERSE_3 + 4.0, "Em | C9 | G D | G", 0, "C", "Long ones"),
        (CHORUS_3, LAST_CHORUS, 2, "C", "Chorus"),
        (TAG, "C | Cm", 0, "G", "Paid"),
        (OUT, "G | C9 | G | C9 | G", 0, "G", "Home"),
    ] {
        let n = bars(chords).len() as f64;
        let mut notes = bass(chords, busy, after).human(0.012, 0.07, 300 + at as u64);
        // A double bass sits a hair behind the guitar.
        notes.iter_mut().for_each(|n| n.start += beats(0.012));
        s.clip(bass_t, at, n, name, n, notes);
    }

    // ---- brushes
    for (at, n, busy, name) in [
        (VERSE_1 + 8.0, 8, 0, "Circles"),
        (CHORUS_1, 8, 1, "Chorus"),
        (LINK, 2, 0, "Oars"),
        (VERSE_2, 8, 1, "Second verse"),
        (CHORUS_2, 8, 2, "Chorus"),
        (BREAK, 8, 2, "Behind the fiddle"),
        (CHORUS_3, 8, 2, "Chorus"),
    ] {
        let mut notes = brushes(n, busy).human(0.012, 0.12, 500 + at as u64);
        if busy == 2 {
            notes.push(innards_song::Note::new(0.0, 1.0, 57, 0.4));
        }
        // Two and four lean back.
        notes.iter_mut().filter(|n| matches!(n.key, TAP | SLAP) && n.vel > 0.35).for_each(|n| n.start += beats(0.018));
        // The pedal steel takes over from the fiddle halfway through the break.
        if at == BREAK {
            for note in notes.iter_mut().filter(|n| n.key == SLAP && n.start >= beats(16.0)) {
                note.vel *= 0.75;
            }
        }
        s.clip(drums, at, n as f64, name, n as f64, notes);
    }
    let roll = vec![innards_song::Note::new(0.0, 4.0, SWELL, 0.7), innards_song::Note::new(2.0, 1.8, SWEEP, 0.7)];
    s.clip(drums, VERSE_3 + 7.0, 1.0, "Wind gets up", 1.0, roll);
    s.clip(drums, TAG, 2.0, "Paid", 2.0, vec![innards_song::Note::new(0.0, 0.3, KICK, 0.5), innards_song::Note::new(0.0, 1.0, RIDE, 0.45), innards_song::Note::new(4.0, 3.5, SWEEP, 0.35)]);

    // ---- steel: long sighs in the gaps between the lines
    let gaps = steel(&[(0.0, &[59, 67, 71], 0.5), (2.0, &[60, 67, 72], 0.0), (4.5, &[60, 64, 72], 0.0), (6.5, &[62, 67, 71], 0.0), (8.0, &[62, 66, 69], 0.0)], 10.5);
    s.clip(steel_t, INTRO + 1.5, 2.75, "First light", 2.75, gaps);
    let first = steel(&[(13.8, &[57, 66], 0.42), (14.6, &[62, 69], 0.0)], 16.6)
        .with(steel(&[(21.8, &[60, 67], 0.44), (22.5, &[64, 72], 0.0)], 24.5))
        .with(steel(&[(29.6, &[59, 67], 0.5), (30.5, &[62, 71], 0.0), (31.2, &[62, 67], 0.0)], 32.8));
    s.clip(steel_t, VERSE_1, 8.5, "Sighs", 8.5, first);
    let second_half = steel(&[(1.8, &[64, 72], 0.4), (2.8, &[67, 76], 0.0), (3.6, &[67, 72], 0.0)], 5.0)
        .with(steel(&[(10.0, &[62, 66], 0.45), (10.8, &[66, 69], 0.0), (11.4, &[62, 66], 0.0)], 12.6))
        .with(steel(&[(17.9, &[60, 67], 0.45), (18.7, &[64, 72], 0.0)], 20.4))
        .with(steel(&[(25.8, &[55, 62, 71], 0.5), (26.4, &[59, 62, 74], 0.0)], 28.0));
    s.clip(steel_t, VERSE_1 + 8.5 + 0.5, 7.0, "Sighs", 7.0, second_half);
    let pads = |last: &[u8]| {
        steel(
            &[(0.0, &[55, 64, 72], 0.5), (3.6, &[55, 62, 71], 0.0), (7.6, &[57, 62, 66], 0.0), (9.6, &[57, 62, 69], 0.0), (11.6, &[55, 64, 67], 0.0),
              (13.8, &[59, 64, 71], 0.0), (15.6, &[60, 64, 72], 0.45), (19.6, &[59, 67, 71], 0.0), (21.8, &[59, 67, 74], 0.0), (23.6, &[60, 67, 72], 0.0), (25.7, &[60, 66, 69], 0.0), (27.6, last, 0.0)],
            31.4,
        )
    };
    s.clip(steel_t, CHORUS_1, 8.0, "Leaning", 8.0, pads(&[59, 67, 71]));
    s.clip(steel_t, LINK, 2.0, "Oars", 2.0, steel(&[(0.2, &[59, 67, 74], 0.62), (1.5, &[59, 67, 71], 0.0), (3.6, &[60, 67, 72], 0.0), (5.0, &[60, 64, 76], 0.0), (6.0, &[60, 64, 72], 0.0)], 7.6));
    let v2 = steel(&[(13.8, &[57, 66], 0.42), (14.6, &[62, 74], 0.0), (15.2, &[62, 69], 0.0)], 16.6)
        .with(steel(&[(21.8, &[60, 67], 0.46), (22.5, &[64, 72], 0.0)], 24.4));
    s.clip(steel_t, VERSE_2, 7.0, "Sighs", 7.0, v2);
    s.clip(steel_t, CHORUS_2, 8.0, "Leaning", 8.0, pads(&[59, 67, 71]));
    // Its own four bars of the break.
    let solo = steel(
        &[(0.0, &[62, 71, 74], 0.72), (1.0, &[62, 69, 72], 0.0), (1.5, &[59, 67, 71], 0.0), (2.5, &[59, 67, 74], 0.6), (3.5, &[60, 67, 76], 0.0)],
        5.0,
    )
    .with(steel(&[(5.0, &[60, 67, 79], 0.7), (5.75, &[60, 67, 76], 0.0), (6.5, &[60, 67, 74], 0.0), (7.0, &[60, 64, 72], 0.0)], 8.0))
    .with(steel(&[(8.0, &[60, 64, 69], 0.66), (9.0, &[60, 67, 72], 0.0), (10.0, &[60, 66, 74], 0.0), (11.0, &[60, 66, 69], 0.0), (12.0, &[59, 62, 67], 0.0), (13.2, &[59, 67, 71], 0.0)], 15.6));
    s.clip(steel_t, BREAK + 4.0, 4.0, "Steel alone", 4.0, solo);
    let v3 = steel(&[(5.6, &[60, 67], 0.36), (6.6, &[64, 74], 0.0)], 8.6)
        .with(steel(&[(21.6, &[64, 72], 0.4), (22.6, &[67, 76], 0.0)], 24.6))
        .with(steel(&[(29.6, &[55, 62, 71], 0.5), (30.6, &[58, 64, 72], 0.0)], 32.0));
    s.clip(steel_t, VERSE_3, 8.0, "Far off", 8.0, v3);
    s.clip(steel_t, CHORUS_3, 8.0, "Leaning", 8.0, pads(&[59, 67, 76]));
    s.clip(steel_t, TAG, 2.0, "Paid", 2.0, steel(&[(0.0, &[60, 64, 72], 0.5), (3.7, &[60, 63, 72], 0.0), (5.5, &[60, 63, 75], 0.0)], 8.0));
    s.clip(steel_t, OUT, 5.5, "Home", 5.5, steel(&[(0.0, &[59, 62, 74], 0.45), (4.0, &[60, 64, 72], 0.0), (8.0, &[59, 67, 71], 0.4), (11.8, &[60, 64, 72], 0.0), (14.0, &[60, 63, 72], 0.0), (16.0, &[59, 62, 71], 0.0)], 21.0));

    // ---- fiddle
    let under = mel("g4:3.5? a4:.5? b4:4? | d5:3? c5:1? | a4:4? | g4:3.5? .:.5 e4:4? | d4:2? f#4:2? g4:3.5?");
    s.clip(fiddle, VERSE_2, 8.0, "Under the verse", 8.0, under.up(-12).human(0.02, 0.08, 71));
    let answer = "e5:3 d5:.5 c5:.5 | b4:2.5 .:.5 g4:.5 a4:.5 | a4:3 f#4:1 | g4:2 b4:1.5 .:.5 | c5:1.5 d5:.5 e5:1.5 d5:.5 | d5:2.5 .:.5 b4:.5 c5:.5 | c5:1.5 a4:.5 f#4:1.5 a4:.5 | ";
    s.clip(fiddle, CHORUS_2, 8.0, "Answering", 8.0, mel(&format!("{answer} g4:3 .:1")).vel(0.8).human(0.02, 0.08, 72));
    let solo = mel(
        "d5:.25 e5:.25~ | d5:1! b4:.5 a4:.5 g4:.75 a4:.25 b4:.5 d5:.5 | d#5:1 c5:.25 b4:.25 a4:.5 f#4:.75 a4:.25 b4:1 | \
         e5:1.5! d5:.25 e5:.25 g5:.5 e5:.5 d5:.5 b4:.5 | c5:.75 b4:.25 a4:.5 g4:.5 e4:.5 g4:.5 a4:.5 c5:.5 | b4:1.6",
    );
    s.clip(fiddle, BREAK - 0.125, 4.7, "Fiddle", 4.7, solo.human(0.014, 0.1, 73));
    s.clip(fiddle, CHORUS_3, 8.0, "Answering", 8.0, mel(&format!("{answer} b4:1.5 d5:.5 e5:1.6 .:.4")).human(0.02, 0.08, 74));
    s.clip(fiddle, OUT, 5.0, "Home", 5.0, mel("b4:3.5? a4:.5? | g4:3.5? e4:.5? | d4:4? | g4:2? d#4:2? | d4:3.5?").vel(0.8));

    // ---- low strings and piano
    s.clip(low, VERSE_3, 8.0, "Current", 8.0, mel("g2:4? c3:4? b2:4? d3:4? e3:4? c3:4? d3:4? g2:3.8?"));
    s.clip(low, CHORUS_3, 10.0, "Chorus", 10.0, mel("(c3 g3):4 (b2 d3):4 (a2 f#3):4 (b2 e3):4 (c3 g3):4 (b2 d3):4 (c3 e3):2 (c3 f#3):2 (b2 e3):4 (c3 g3):4 (c3 eb3):4").vel(0.75));
    s.clip(low, OUT, 5.0, "Home", 5.0, mel("(g2 d3):4? (g2 c3):4? (g2 d3):4? (c3 eb3):4? (g2 d3):3.8?").vel(0.85));
    let chimes = |last: &str| mel(&format!("(g4 c5 e5):3 .:.5 d5:.5? | (g4 b4 d5):3.5 .:.5 | (f#4 a4 d5):3 e5:1? | (g4 b4 e5):3.5 .:.5 | (g4 c5 e5):3 .:.5 g5:.5? | (g4 b4 d5):3.5 .:.5 | (e4 g4 c5):2 (f#4 a4 c5):2 | {last}"));
    s.clip(piano, CHORUS_2, 8.0, "Chords", 8.0, chimes("(d4 g4 b4):3.5").vel(0.62).strum(0.03).human(0.012, 0.1, 81));
    s.clip(piano, CHORUS_3, 10.0, "Chords", 10.0, chimes("(e4 g4 b4):4 | (e4 g4 c5):4 | (eb4 g4 c5):3.8").vel(0.75).strum(0.03).human(0.012, 0.1, 82));
    s.clip(piano, OUT + 4.0, 3.0, "Last", 3.0, mel("(d4 g4 b4):3? .:.5 d5:.5? g5:7?").strum(0.05));

    // ---- voices
    for (at, n, name, notes) in [
        (VERSE_1, 17.0, "My father ran the ferry", verse_1()),
        (CHORUS_1, 9.0, "Nobody rings", chorus(false, false)),
        (VERSE_2, 9.0, "You took the last one over", verse_2()),
        (CHORUS_2, 9.0, "Nobody rings", chorus(false, false)),
        (VERSE_3, 9.0, "The other nickel", verse_3()),
        (CHORUS_3, 9.0, "But I'll keep a light", chorus(true, false)),
        (TAG, 5.0, "Come home", tag()),
    ] {
        // Out of the previous clip's way: its last bar belongs to the pickup.
        let from = if notes.iter().any(|n| n.start < beats(PICKUP)) { 1.0 } else { 0.0 };
        let notes = notes.at(-PICKUP + from * 1.0);
        let start = at - from * 0.25;
        s.clip(lead, start, n - 1.0 - 0.25 + if from > 0.0 { 0.25 } else { 0.0 }, name, n, notes);
    }
    for (at, third) in [(CHORUS_1, false), (CHORUS_2, false), (CHORUS_3, true)] {
        s.clip(other, at, 7.75, "Nobody rings", 7.75, chorus(third, true).at(-PICKUP));
    }

    // ---- the bell, and the night around it
    let rings = |v: f32| mel("g5:.9 g5:5").vel(v);
    s.tweak(bell, &[("decay", 14.0), ("damping", 0.2), ("release", 6.0)]);
    s.clip(bell, VERSE_1 + 9.45, 1.5, "Two rings", 1.5, rings(0.3));
    s.clip(bell, BELL, 2.0, "Two rings", 2.0, rings(0.75));
    // Two bars and a bit each, end to end.
    for at in [0.0, 2.25, 4.5, 6.75, VERSE_3 - 1.0, VERSE_3 + 1.25, VERSE_3 + 3.5, VERSE_3 + 5.75, OUT, OUT + 2.0, OUT + 4.0, OUT + 6.0] {
        s.sample(night, at, if at >= OUT { 2.0 } else { 2.25 }, "factory/fx/night air", 0.0);
    }
    s.lane(night, Target::Gain, &[(0.0, -24.0), (1.0, -13.0), (5.0, -16.0), (8.0, -50.0), (VERSE_3 - 1.0, -50.0), (VERSE_3 + 1.0, -15.0), (VERSE_3 + 6.0, -19.0), (VERSE_3 + 7.0, -50.0), (OUT, -50.0), (OUT + 3.0, -13.0), (BELL + 1.0, -12.0), (END - 0.2, -60.0)]);

    // ---- the desk
    for t in [flat_top, second, bass_t, drums, steel_t, fiddle, low, piano] {
        s.route(t, band);
    }
    for t in [lead, other] {
        s.route(t, voices);
    }
    for (t, db, pan) in [
        (flat_top, -1.0, -0.12), (second, -2.5, 0.55), (bass_t, -1.0, 0.0), (drums, 0.0, 0.05), (steel_t, -2.0, 0.32), (fiddle, -8.0, -0.4),
        (low, -12.0, -0.15), (piano, -5.0, -0.5), (lead, 1.0, 0.0), (other, -5.0, 0.18), (bell, 0.5, 0.6), (night, -22.0, 0.0),
        (voices, 0.0, 0.0), (band, -3.0, 0.0), (room, -6.0, 0.0), (hall, -8.0, 0.0),
    ] {
        s.mix(t, db, pan);
    }
    s.tweak(lead, &[("growl", -0.35), ("effort", -0.15), ("room", 0.08), ("diction", 0.5), ("presence", 4.0)]);
    s.tweak(other, &[("effort", -0.2), ("breath", 0.15), ("room", 0.1)]);
    s.tweak(bass_t, &[("bottom", 5.0), ("definition", -3.0)]);
    for (t, knobs) in [
        (flat_top, &[("low cut", 60.0), ("freq 1", 210.0), ("gain 1", -1.5), ("high freq", 5000.0), ("high gain", 2.0)][..]),
        (bass_t, &[("low freq", 105.0), ("low gain", 5.0), ("freq 2", 450.0), ("gain 2", -4.0)]),
        (second, &[("low cut", 170.0), ("freq 1", 400.0), ("gain 1", -2.0)]),
        (steel_t, &[("low cut", 160.0), ("freq 4", 2600.0), ("gain 4", -2.0)]),
        (fiddle, &[("low cut", 170.0), ("freq 4", 2800.0), ("gain 4", -3.0)]),
        (piano, &[("low cut", 220.0)]),
    ] {
        let d = s.fx(t, "eq", "");
        s.set(d, knobs);
    }
    let d = s.fx(band, "glue", "");
    s.set(d, &[("threshold", -14.0), ("ratio", 2.0)]);
    let d = s.fx(room, "room", "Living room");
    s.set(d, &[("mix", 1.0), ("size", 7.0), ("decay", 0.7)]);
    let d = s.fx(hall, "hall", "Last row");
    s.set(d, &[("mix", 1.0), ("low cut", 220.0), ("high cut", 6500.0), ("decay", 3.2)]);
    for (t, porch, valley) in [
        (flat_top, -12.0, -22.0), (second, -12.0, -24.0), (drums, -12.0, -26.0), (bass_t, -20.0, -60.0), (steel_t, -18.0, -10.0), (fiddle, -12.0, -12.0),
        (low, -14.0, -14.0), (piano, -12.0, -16.0), (lead, -16.0, -22.0), (other, -14.0, -18.0), (bell, -60.0, 0.0),
    ] {
        s.send(t, room, porch);
        s.send(t, hall, valley);
    }
    s.lane(fiddle, Target::Gain, &[(0.0, -8.0), (BREAK - 0.2, -8.0), (BREAK, -2.5), (BREAK + 4.5, -2.5), (BREAK + 5.0, -7.0), (CHORUS_3, -6.5), (OUT, -8.0)]);
    // The band steps back while he tells the last verse.
    s.lane(voices, Target::Gain, &[(0.0, 0.0), (CHORUS_1 - 0.1, 0.0), (CHORUS_1, 0.6), (LINK, 0.0), (CHORUS_2, 1.0), (BREAK, 0.0), (VERSE_3, -0.8), (CHORUS_3 - 0.1, -0.8), (CHORUS_3, 1.4), (TAG, 0.0)]);
    let d = s.fx(MASTER, "master", "Quiet and open");
    s.set(d, &[("weight", 1.5), ("loudness", 2.5), ("air", 1.5), ("ceiling", -1.2)]);
    s.finish()
}
