//! What is played. Everything grows from one bar: four accents, D C B A,
//! each closer to the next than the one before. Three muted strokes lead to
//! the second, two to the third, one to the fourth.
//!
//! The riff is 14 beats long: 4 + 4 + 4 and a bar of two that throws it
//! forward. It has 14 accents. In the finale every accent becomes a bar.

use innards_song::{Note, beats};

use crate::compose::{Notes, Shape, mel};

/// Muted strokes are this soft; [`super::hands::palm`] lays the hand on.
pub const MUTED: f32 = 0.45;

// ---- the riff ------------------------------------------------------------------

/// Where the accents of a full bar fall, how long they ring, and how many
/// muted strokes follow, in sixteenths.
const COUNTDOWN: [(f64, f64, usize); 4] = [(0.0, 3.0, 3), (6.0, 3.0, 2), (11.0, 2.0, 1), (14.0, 2.0, 0)];
/// The bar of two.
const HALF: [(f64, f64, usize); 3] = [(0.0, 2.0, 1), (3.0, 2.0, 1), (6.0, 2.0, 0)];

const D: u8 = 50;
/// The accents of the riff as roots, bar by bar.
pub const LINE: [[u8; 4]; 3] = [[D, 48, 47, 45], [D, 48, 53, 55], [D, 48, 47, 45]];
const TURN: [u8; 3] = [46, 48, 49];

fn hammer(shape: &[(f64, f64, usize)], chords: &[Vec<u8>], pedal: &[u8]) -> Notes {
    let mut out = Notes::new();
    for ((step, len, muted), keys) in shape.iter().zip(chords) {
        out.extend(keys.iter().map(|k| Note::new(step * 0.25, len * 0.25, *k, 0.95)));
        for i in 0..*muted {
            let at = (step + len + i as f64) * 0.25;
            // The strokes lean towards the accent they lead to.
            let vel = MUTED + 0.05 * (i as f32 - *muted as f32 + 1.0);
            out.extend(pedal.iter().map(|k| Note::new(at, 0.22, *k, vel)));
        }
    }
    out
}

/// One bar of countdown on chords.
pub fn countdown(chords: &[Vec<u8>], pedal: &[u8]) -> Notes {
    hammer(&COUNTDOWN, chords, pedal)
}

#[derive(Clone, Copy, PartialEq)]
pub enum End {
    /// Up by semitones, back to D.
    Turn,
    /// Two hits and a hole for the drums.
    Hole,
}

/// The whole riff. `shape` holds the intervals above each root, `pedal` the
/// muted string; `octave` moves the line but not the pedal.
pub fn riff(shape: &[i32], pedal: &[u8], octave: i32, end: End) -> Notes {
    let chord = |root: u8| -> Vec<u8> { shape.iter().map(|i| (root as i32 + octave + i) as u8).collect() };
    let mut out = Notes::new();
    for (bar, roots) in LINE.iter().enumerate() {
        out.extend(countdown(&roots.map(chord), pedal).at(bar as f64 * 4.0));
    }
    let turn = hammer(&HALF, &TURN.map(chord), pedal);
    out.extend(if end == End::Turn { turn } else { turn.cut(0.0, 1.2) }.at(12.0));
    out
}

// ---- chords --------------------------------------------------------------------

/// Chord symbols and beats.
pub type Chart = &'static [(&'static str, f64)];

pub const ROAD: Chart =
    &[("Dm9", 4.0), ("Dm9", 4.0), ("Bbmaj7", 4.0), ("Cadd9", 4.0), ("Dm9", 4.0), ("Dm9", 4.0), ("G/B", 4.0), ("Bb", 2.0), ("C", 2.0)];
pub const HOOK: Chart =
    &[("Bb", 4.0), ("F/A", 4.0), ("G", 4.0), ("Dm", 4.0), ("Bb", 4.0), ("F/A", 4.0), ("C", 4.0), ("C", 4.0)];
pub const QUIET: Chart = &[
    ("Dsus2", 4.0), ("Cadd9", 4.0), ("G/B", 4.0), ("Bbmaj7", 4.0),
    ("Bbmaj7", 4.0), ("F/A", 4.0), ("G/B", 4.0), ("Dm9", 4.0),
    ("Bbmaj7", 4.0), ("F/A", 4.0), ("Cadd9", 4.0), ("A7sus4", 2.0), ("A7", 2.0),
];
pub const CLIMB: Chart =
    &[("D5", 4.0), ("C", 4.0), ("G/B", 4.0), ("Bb", 4.0), ("Dm", 4.0), ("C", 4.0), ("Bb", 4.0), ("A7", 4.0)];
/// The accents of the riff, a bar each, with their thirds at last.
pub const FINALE: Chart = &[
    ("D", 4.0), ("C", 4.0), ("G/B", 4.0), ("A", 4.0),
    ("D", 4.0), ("C", 4.0), ("F", 4.0), ("G", 4.0),
    ("D", 4.0), ("C", 4.0), ("G/B", 4.0), ("A", 4.0),
    ("Bb", 4.0), ("C", 4.0),
];

/// How a left hand holds these on a guitar whose lowest string is D.
pub fn grip(chord: &str) -> &'static [u8] {
    match chord {
        "D" => &[38, 45, 50, 57, 62, 66],
        "D5" => &[38, 45, 50, 57],
        "Dm" => &[38, 45, 50, 57, 62, 65],
        "Dm9" => &[50, 57, 60, 64, 65],
        "Dsus2" => &[50, 57, 62, 64, 69],
        "C" => &[48, 55, 60, 64],
        "Cadd9" => &[48, 55, 62, 64, 67],
        "G" => &[43, 50, 55, 59, 62],
        "G/B" => &[47, 55, 59, 62, 67],
        "Bb" => &[46, 53, 58, 62],
        "Bbmaj7" => &[46, 53, 57, 62, 65],
        "A" => &[45, 52, 57, 61, 64],
        "A7" => &[45, 52, 55, 61, 64],
        "A7sus4" => &[45, 52, 55, 62, 64],
        "F" => &[41, 48, 53, 57, 60],
        "F/A" => &[45, 53, 57, 60, 65],
        _ => panic!("nobody showed me {chord}"),
    }
}

/// Root, fifth and octave: all that survives a lot of gain.
pub fn power(chord: &str) -> Vec<u8> {
    let root = root(chord);
    vec![root, root + 7, root + 12]
}

/// The root on the lowest strings (not the bass note).
pub fn root(chord: &str) -> u8 {
    match chord.as_bytes()[0] {
        b'D' => 38,
        b'C' => 48,
        b'G' => 43,
        b'A' => 45,
        b'F' => 41,
        _ => 46,
    }
}

/// What the bass plays under it.
pub fn floor(chord: &str) -> u8 {
    match chord {
        "G/B" => 35,
        "F/A" | "A" | "A7" | "A7sus4" => 33,
        "Bb" | "Bbmaj7" => 34,
        "C" | "Cadd9" => 36,
        "F" => 29,
        "G" => 31,
        _ => 26,
    }
}

pub fn starts(c: Chart) -> impl Iterator<Item = (&'static str, f64, f64)> {
    c.iter().scan(0.0, |at, (sym, len)| {
        let start = *at;
        *at += len;
        Some((*sym, start, *len))
    })
}

/// Chords in rhythm, sixteenths: `X x o` strike and ring until the next
/// stroke, `m` is a muted root, `/` stops the strings.
pub fn strum(c: Chart, bars: &[&str], keys: impl Fn(&str) -> Vec<u8>) -> Notes {
    let mut out = Notes::new();
    let mut ringing = 0..0;
    for (sym, at, len) in starts(c) {
        for i in 0..(len * 4.0) as usize {
            let step = (at * 4.0) as usize + i;
            let now = step as f64 * 0.25;
            let mark = bars[step / 16 % bars.len()].as_bytes()[step % 16];
            if mark == b'.' {
                continue;
            }
            for n in &mut out[ringing.clone()] {
                n.len = beats(now) - n.start;
            }
            let first = out.len();
            let to_end = c.iter().map(|c| c.1).sum::<f64>() - now;
            match mark {
                b'm' => out.push(Note::new(now, 0.22, root(sym), MUTED)),
                b'/' => {}
                _ => {
                    let vel = [(b'X', 0.95), (b'x', 0.8), (b'o', 0.64)].iter().find(|v| v.0 == mark).unwrap_or_else(|| panic!("`{}` in a strum", mark as char)).1;
                    out.extend(keys(sym).iter().map(|k| Note::new(now, to_end, *k, vel)));
                }
            }
            ringing = if mark == b'm' { out.len()..out.len() } else { first..out.len() };
        }
    }
    out
}

/// Broken chords in eighths; every note rings into the next few.
pub fn pick(c: Chart, order: &[usize]) -> Notes {
    let mut out = Notes::new();
    for (sym, at, len) in starts(c) {
        let keys = grip(sym);
        for i in 0..(len * 2.0) as usize {
            let step = (at * 2.0) as usize + i;
            let left = len - i as f64 * 0.5;
            let vel = [0.78, 0.5, 0.56, 0.72, 0.5, 0.58, 0.7, 0.52][step % 8];
            out.push(Note::new(at + i as f64 * 0.5, left.min(1.9), keys[order[step % order.len()] % keys.len()], vel));
        }
    }
    out
}

// ---- bass ----------------------------------------------------------------------

/// `R r` the low root, `O o` an octave up, `5` the fifth, `_` holds, `.`
/// rests; sixteenths.
pub fn bass(c: Chart, bars: &[&str]) -> Notes {
    let mut out = Notes::new();
    for (sym, at, len) in starts(c) {
        for i in 0..(len * 4.0) as usize {
            let step = (at * 4.0) as usize + i;
            let low = floor(sym);
            let (key, vel) = match bars[step / 16 % bars.len()].as_bytes()[step % 16] {
                b'R' => (low, 0.95),
                b'r' => (low, 0.72),
                b'O' => (low + 12, 0.9),
                b'o' => (low + 12, 0.68),
                b'5' => (low + 7, 0.8),
                b'_' => {
                    if let Some(n) = out.last_mut() {
                        n.len += beats(0.25);
                    }
                    continue;
                }
                _ => continue,
            };
            out.push(Note::new(step as f64 * 0.25, 0.22, key, vel));
        }
    }
    out
}

// ---- tunes -----------------------------------------------------------------------

/// The verse: a low voice that climbs the same four steps and each time
/// finds another way down.
pub fn road() -> Notes {
    mel(".:.5 a3 d4 e4 f4:1! e4:.5~ d4~ | a3:2.5 .:1.5 |
         .:.5 a3 d4 e4 f4:1! g4:.5~ f4~ | e4:1.5 c4:.5 g3:1 .:1 |
         .:.5 a3 d4 e4 f4:1! g4:.5 a4:.5~ | _:1.5 g4:.5 f4:.5 d4:1 .:.5 |
         b3:1! d4:.5 g4:1.5! f4:.5 d4:.5 | d4:1 f4:1 e4:1 g4:1~")
}

/// The tune. Up a third and somewhere else, four times.
pub fn hook() -> Notes {
    mel("d5:1.5! f5:1 c5:1.5! | _:3 a4:1 | b4:1.5! d5:1 a4:1.5! | _:4 |
         d5:1.5! f5:1 a5:1.5! | _:2 g5:1 f5:1 | e5:1.5! g5:1 d5:1.5! | _:3.5 .:.5")
}

/// The same tune, whispered. At the very end the D gives way to a C sharp,
/// the first in the song.
pub fn whisper() -> Notes {
    mel("d5:1.5 f5:1 c5:1.5 | _:3 a4:1 | b4:1.5 d5:1 a4:1.5 | _:3.5 .:.5 |
         d5:1.5 f5:1 a5:1.5 | _:2 g5:1 f5:1 | e5:1.5 g5:1 d5:1.5 | _:2 c#5:2~")
}

/// The tune over the slow riff, in D major. Fourteen bars.
pub fn anthem() -> Notes {
    mel("f#5:1.5! a5:1 e5:1.5! | _:3 d5:1 | b4:1.5! d5:1 a4:1.5! | _:3 c#5:.5 e5:.5 |
         f#5:1.5! a5:2.5! | g5:2 e5:1 g5:1 | a5:1.5! c6:1 b5:1.5! | _:3 g5:1 |
         f#5:1.5! a5:1 e5:1.5! | _:3 d5:1 | b5:1.5! d6:1 c#6:1.5! | _:2 a5:1 c#6:1 |
         d6:1.5! f6:1! e6:1.5! | _:4")
}

/// A second voice below it.
pub fn harmony() -> Notes {
    mel("d5:1.5 f#5:1 c5:1.5 | _:3 g4:1 | g4:1.5 b4:1 e4:1.5 | _:3 a4:.5 c#5:.5 |
         d5:1.5 f#5:2.5 | e5:2 c5:1 e5:1 | f5:1.5 a5:1 g5:1.5 | _:3 d5:1 |
         d5:1.5 f#5:1 c5:1.5 | _:3 g4:1 | g5:1.5 b5:1 a5:1.5 | _:2 e5:1 a5:1 |
         a#5:1.5 d6:1 c6:1.5 | _:4")
}

/// The solo starts on the riff's own rhythm and forgets it by and by.
pub fn solo() -> Notes {
    mel("a4:.75! g4:.25 f4 g4 a4:.75! c5:.25 a4 d5:.5! c5:.25 a4:.5 |
         c5:.5 d5 f5:1.5! d5:.25 c5 a4:.5 g4:.5 |
         a#4:.75! a4:.25 g4 f4 g4:.75! f4:.25 d4 f4:.5! d4:.25 c4:.5 |
         c4:.25 d4 e4 g4 a4 c5 d5 e5 g5:1! e5:.5 c5 |
         a5:.75! g5:.25 f5 g5 a5:.75! g5:.25 f5 d5:.5! f5:.25 d5:.5 |
         f5:.25! d5 c5 f5! d5 c5 f5! d5 c5 f5! d5 c5 a4 c5 d5 f5 |
         d5:.5 g5 b5:2! a5:.5 g5 |
         a#5:1! a5:.5 f5 g5 a5 c6:1!")
}

/// Bowed or blown up from nothing, over the climb: the way to the C sharp.
pub fn rising() -> Notes {
    mel("a4:4 | c5:4 | d5:4 | f5:4 | a5:4 | g5:4 | a#5:4 | c#6:2")
}

/// Long tones behind the quiet part.
pub fn mist() -> Notes {
    mel("(a3 e4):4 | (g3 e4):4 | (g3 d4):4 | (f3 d4):4 |
         (f3 d4):4 | (f3 c4):4 | (g3 b3):4 | (a3 f4):4 |
         (f3 a4):4 | (f3 c5):4 | (g3 d5):4 | (g3 d5):2 (g3 c#5):2")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Length of the riff in beats.
    const RIFF: f64 = 14.0;

    fn length(c: Chart) -> f64 {
        c.iter().map(|c| c.1).sum()
    }

    fn end(n: &Notes) -> f64 {
        n.iter().map(|n| n.end()).max().unwrap_or(0) as f64 / innards_song::PPQ as f64
    }

    #[test]
    fn everything_adds_up() {
        let r = riff(&[0, 7], &[38], 0, End::Turn);
        assert_eq!(end(&r), RIFF);
        assert_eq!(length(FINALE), RIFF * 4.0);
        for (tune, chart) in [(road(), ROAD), (hook().with(mel(".:31.5 a4:.5")), HOOK), (whisper(), &QUIET[4..]), (anthem(), FINALE), (harmony(), FINALE), (solo(), ROAD), (mist(), QUIET)] {
            assert_eq!(end(&tune), length(chart), "{chart:?}");
        }
    }

    /// The finale really is the riff, four times as slow.
    #[test]
    fn the_finale_is_the_riff() {
        let accents: Vec<u8> = LINE.iter().flatten().copied().chain(TURN[..2].iter().copied()).collect();
        let slow: Vec<u8> = FINALE.iter().map(|(c, _)| floor(c) % 12).collect();
        assert_eq!(accents.iter().map(|k| k % 12).collect::<Vec<_>>(), slow);
    }

    /// Long notes of the tunes fit the chords under them.
    #[test]
    fn no_sour_landings() {
        for (tune, chart) in [(hook(), HOOK), (anthem(), FINALE), (harmony(), FINALE), (whisper(), &QUIET[4..])] {
            for n in &tune {
                for (sym, at, len) in starts(chart) {
                    let (from, to) = (beats(at).max(n.start), beats(at + len).min(n.end()));
                    if to - from < beats(1.4) {
                        continue;
                    }
                    for k in grip(sym) {
                        let clash = (n.key as i32 - *k as i32).rem_euclid(12);
                        // A semitone above a chord tone hurts; below it is a major seventh.
                        assert!(clash != 1, "{} over {sym} at {at}", innards_song::note_name(n.key));
                    }
                }
            }
        }
    }
}
