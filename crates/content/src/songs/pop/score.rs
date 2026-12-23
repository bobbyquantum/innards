//! What the band plays: chords, bass, drums and the hook. E major until the
//! lid comes off the bridge (E minor, borrowed), then F♯ for the answer.

use innards_song::Note;

use crate::compose::*;

/// Chord symbols with their lengths in beats.
pub type Changes = &'static [(&'static str, f64)];

/// The key chord only ever appears on its third: nobody is home yet.
pub const INTRO: Changes = &[("Amaj9", 4.0), ("B6", 4.0), ("C#m7", 4.0), ("G#m7", 4.0)];
pub const VERSE: Changes = &[
    ("C#m9", 4.0), ("Amaj9", 4.0), ("E/G#", 4.0), ("B7sus4", 4.0),
    ("C#m9", 4.0), ("Amaj9", 4.0), ("F#m7", 4.0), ("B7sus4", 2.0), ("B", 2.0),
];
pub const PRE: Changes = &[("F#m7", 4.0), ("G#m7", 4.0), ("Amaj7", 4.0), ("B7sus4", 4.0)];
pub const CHORUS: Changes = &[
    ("Amaj9", 4.0), ("B", 4.0), ("G#m7", 4.0), ("C#m7", 4.0),
    ("Amaj9", 4.0), ("B", 4.0), ("A", 2.0), ("B", 2.0), ("C#m7", 2.0), ("B/D#", 2.0),
];
pub const HOOK: Changes = INTRO;
/// Two bars per part of the machine. F with a sharp eleventh is the dark.
pub const ROLL_CALL: Changes = &[
    ("Cmaj7", 4.0), ("Cmaj7", 4.0), ("D6", 4.0), ("D6", 4.0),
    ("Am9", 4.0), ("Am9", 4.0), ("Fmaj7#11", 4.0), ("Fmaj7#11", 4.0),
];
pub const ANSWER: Changes = &[
    ("Badd9", 4.0), ("C#", 4.0), ("A#m7", 4.0), ("D#m7", 4.0),
    ("Badd9", 4.0), ("C#", 4.0), ("B", 2.0), ("C#", 2.0), ("D#m7", 2.0), ("C#/F", 2.0),
];
pub const ANSWER_2: Changes = &[
    ("Badd9", 4.0), ("C#", 4.0), ("A#m7", 4.0), ("D#m7", 4.0),
    ("G#m7", 4.0), ("A#m7", 4.0), ("B", 2.0), ("C#", 2.0), ("F#add9", 4.0),
];
pub const OUTRO: Changes = &[("F#add9", 4.0), ("D#m7", 4.0), ("Bmaj7", 4.0), ("Bm6", 4.0), ("F#add9", 8.0)];

fn starts(c: Changes) -> impl Iterator<Item = (&'static str, f64, f64)> {
    c.iter().scan(0.0, |at, (sym, len)| {
        let start = *at;
        *at += len;
        Some((*sym, start, *len))
    })
}

/// A rhythm in sixteenths over a progression: letters strike, `_` holds,
/// `.` rests; the pattern repeats and notes end with their chord. `keys`
/// turns chord number and letter into notes with velocities.
fn over(c: Changes, pattern: &str, keys: impl Fn(usize, char) -> Vec<(u8, f32)>) -> Notes {
    let steps: Vec<char> = pattern.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out: Notes = Vec::new();
    for (i, (_, at, len)) in starts(c).enumerate() {
        let mut last = 0..0;
        for k in 0..(len * 4.0) as usize {
            let beat = at + k as f64 * 0.25;
            match steps[(beat * 4.0) as usize % steps.len()] {
                '.' => last = 0..0,
                '_' if k > 0 => out[last.clone()].iter_mut().for_each(|n| n.len += innards_song::beats(0.25)),
                // A hold across a chord change strikes the new chord.
                c => {
                    let from = out.len();
                    out.extend(keys(i, if c == '_' { 'x' } else { c }).into_iter().map(|(k, v)| Note::new(beat, 0.25, k, v)));
                    last = from..out.len();
                }
            }
        }
    }
    out
}

/// Chords in a rhythm: `X` accent, `x` normal, `o` soft.
pub fn chords(c: Changes, center: u8, pattern: &str) -> Notes {
    let names: Vec<_> = c.iter().map(|x| x.0).collect();
    let v = voice_lead(&names, center);
    over(c, pattern, |i, how| {
        let vel = match how {
            'X' => 0.92,
            'o' => 0.45,
            _ => 0.7,
        };
        v[i].iter().map(|k| (*k, vel)).collect()
    })
}

/// Bass: `R` root, `O` octave, `5` fifth, lower case softer.
pub fn bass(c: Changes, center: f32, pattern: &str) -> Notes {
    over(c, pattern, |i, how| {
        let root = nearest(chord(c[i].0).0, center);
        let (up, vel) = match how {
            'O' => (12, 0.85),
            'o' => (12, 0.6),
            '5' => (7, 0.75),
            'r' => (0, 0.66),
            _ => (0, 0.9),
        };
        vec![(root + up, vel)]
    })
}

/// Broken chords: digits count chord tones upwards from the lowest.
pub fn broken(c: Changes, center: u8, pattern: &str) -> Notes {
    let names: Vec<_> = c.iter().map(|x| x.0).collect();
    let v = voice_lead(&names, center);
    over(c, pattern, |i, how| {
        let tone = how.to_digit(10).unwrap_or(0) as usize;
        let k = v[i][tone % v[i].len()] + 12 * (tone / v[i].len()) as u8;
        vec![(k, if tone.is_multiple_of(3) { 0.8 } else { 0.62 })]
    })
}

/// Drum pattern over some bars, with another last bar.
pub fn beat(key: u8, bars: usize, pattern: &str, last: Option<&str>) -> Notes {
    let main = grid(pattern, key, 0.25);
    let long = pattern.chars().filter(|c| !c.is_whitespace()).count().div_ceil(16);
    let all = main.times(bars.div_ceil(long), long as f64 * 4.0);
    let end = (bars - usize::from(last.is_some())) as f64 * 4.0;
    all.cut(0.0, end).with(last.map(|l| grid(l, key, 0.25).at(end)).unwrap_or_default())
}

/// Voices that follow a tune at a fixed distance now and then come to rest a
/// semitone from the chord. Notes of a beat or more move onto it; `at` is the
/// beat of the progression on which the notes begin.
pub fn settle(notes: Notes, c: Changes, at: f64) -> Notes {
    let mut notes = notes;
    for n in notes.iter_mut().filter(|n| n.len >= innards_song::beats(1.0)) {
        let beat = at + n.start as f64 / innards_song::PPQ as f64;
        let Some((name, ..)) = starts(c).find(|(_, from, len)| (*from..from + len).contains(&beat)) else { continue };
        let tones = chord(name).1;
        let far = |k: u8| tones.iter().map(|t| (*t as i32 - k as i32).rem_euclid(12)).map(|d| if d > 6 { d - 12 } else { d }).min_by_key(|d| d.abs());
        if let Some(d) = far(n.key).filter(|d| d.abs() == 1) {
            n.key = (n.key as i32 + d) as u8;
        }
    }
    notes
}

/// The hook, for chopped voices: eight beats that ask, eight that answer.
pub fn hook() -> Notes {
    mel("c#5:.75 e5:.75! c#5:.5 b4:.75 g#4:.25? b4:.75 .:.25 \
         .:.5 f#4:.25? g#4:.25? b4:.5 c#5:.5! b4:.75 f#4:.25? g#4:1 \
         c#5:.75 e5:.75! c#5:.5 g#5:.75! e5:.25? f#5:.75 .:.25 \
         .:.5 e5:.25? f#5:.25? e5:.5 c#5:.5! b4:1 .:1")
        .gate(0.92)
}

/// The tune of the chorus on a music box, as if remembered.
pub fn music_box() -> Notes {
    mel("e5:.5? f#5? g#5? b5 c#6:1.5 b5:1 | .:1.5 g#5:.5? e5:1 | b5:.5 b5 g#5 f#5 g#5:2").vel(0.9)
}
