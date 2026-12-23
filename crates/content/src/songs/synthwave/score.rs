//! What is played: chords, tunes, bass and drums. F♯ minor until the bridge,
//! which walks down D–C♯–C–B to E7 and lands in A minor for the last chorus.
//! The end resolves to A major, the relative of the key it all began in.

use crate::compose::*;
use innards_song::{Note, beats};

/// Chord symbols with their lengths in beats.
pub type Changes = &'static [(&'static str, f64)];

pub const THEME: Changes = &[
    ("F#m9", 4.0), ("Dmaj7", 4.0), ("A", 4.0), ("E/G#", 4.0),
    ("F#m9", 4.0), ("Dmaj7", 4.0), ("Bm7", 4.0), ("C#7sus4", 2.0), ("C#7", 2.0),
];
/// Vamp on the pedal, then G major out of nowhere: the flat second degree.
pub const VERSE: Changes = &[
    ("F#m9", 8.0), ("Dmaj9", 8.0), ("Bm9", 8.0), ("Gmaj7", 4.0), ("C#7sus4", 2.0), ("C#7", 2.0),
];
/// The bass climbs B C♯ D E E♯ into the chorus.
pub const PRE: Changes = &[("Bm9", 4.0), ("A/C#", 4.0), ("Dmaj7", 4.0), ("E", 2.0), ("C#7/E#", 2.0)];
/// Bar 6 is B major, borrowed from the dorian mode: its D♯ falls to the D
/// of bar 7 and the C♯ of bar 8.
pub const CHORUS: Changes = &[
    ("F#m9", 4.0), ("Dmaj7", 4.0), ("A", 4.0), ("E/G#", 4.0),
    ("F#m7", 4.0), ("B", 4.0), ("Dmaj7", 4.0), ("C#7sus4", 2.0), ("C#7", 2.0),
];
pub const TURN: Changes = &[("Dmaj9", 4.0), ("E", 4.0)];
pub const BRIDGE: Changes = &[
    ("Dmaj9", 8.0), ("C#m7", 8.0), ("Cmaj7#11", 8.0), ("Bm7b5", 4.0), ("E7sus4", 2.0), ("E7b9", 2.0),
];
pub const LAST: Changes = &[
    ("Am9", 4.0), ("Fmaj7", 4.0), ("C", 4.0), ("G/B", 4.0),
    ("Am7", 4.0), ("D", 4.0), ("Fmaj7", 4.0), ("E7sus4", 2.0), ("E7", 2.0),
];
/// Goes its own way after four bars: F, F♯, G, G♯ in the bass, up to A.
pub const CLIMB: Changes = &[
    ("Am9", 4.0), ("Fmaj7", 4.0), ("C", 4.0), ("G/B", 4.0),
    ("Fmaj7", 4.0), ("D/F#", 4.0), ("G", 4.0), ("E/G#", 4.0),
];
pub const HOME: Changes = &[
    ("Aadd9", 8.0), ("F#m9", 4.0), ("Dmaj9", 4.0), ("Aadd9", 4.0), ("Dm6", 4.0), ("Aadd9", 8.0),
];

fn starts(c: Changes) -> impl Iterator<Item = (&'static str, f64, f64)> {
    c.iter().scan(0.0, |at, (sym, len)| {
        let start = *at;
        *at += len;
        Some((*sym, start, *len))
    })
}

fn voices(c: Changes, center: u8) -> Vec<Vec<u8>> {
    let names: Vec<_> = c.iter().map(|x| x.0).collect();
    voice_lead(&names, center)
}

/// Held chords, voice-led; tones shared with the next chord are struck again
/// so that the pad breathes with the harmony.
pub fn pad(c: Changes, center: u8, vel: f32) -> Notes {
    let v = voices(c, center);
    starts(c)
        .zip(&v)
        .flat_map(|((_, at, len), keys)| keys.iter().map(move |k| Note::new(at, len * 0.98, *k, vel)))
        .collect()
}

/// Sixteenths through the chord; `order` counts chord tones upwards.
pub fn sparks(c: Changes, center: u8, order: &[usize]) -> Notes {
    let v = voices(c, center);
    let mut out = Vec::new();
    for ((_, at, len), keys) in starts(c).zip(&v) {
        for i in 0..(len * 4.0) as usize {
            // The pattern keeps running over the chord changes.
            let step = (at * 4.0) as usize + i;
            let tone = order[step % order.len()];
            let key = keys[tone % keys.len()] + 12 * (tone / keys.len()) as u8;
            let vel = match step % 16 {
                0 | 6 | 12 => 0.95,
                s if s % 2 == 0 => 0.68,
                _ => 0.5,
            };
            out.push(Note::new(at + i as f64 * 0.25, 0.2, key, vel));
        }
    }
    out
}

/// Chords struck in a rhythm: (beat in the bar, length, velocity).
pub fn stabs(c: Changes, center: u8, bars: &[&[(f64, f64, f32)]]) -> Notes {
    let v = voices(c, center);
    let total: f64 = c.iter().map(|x| x.1).sum();
    let mut out = Vec::new();
    for bar in 0..(total / 4.0) as usize {
        for (beat, len, vel) in bars[bar % bars.len()] {
            let at = bar as f64 * 4.0 + beat;
            let i = starts(c).position(|(_, s, l)| (s..s + l).contains(&at)).unwrap_or(0);
            out.extend(v[i].iter().map(|k| Note::new(at, *len, *k, *vel)));
        }
    }
    out
}

/// A bass line from a step pattern in sixteenths: `R` root, `O` octave,
/// `5` fifth, lower case softer, `_` holds, `.` rests. `center` is where the
/// roots like to lie.
pub fn bass(c: Changes, center: f32, pattern: &str) -> Notes {
    let steps: Vec<char> = pattern.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out: Notes = Vec::new();
    for (sym, at, len) in starts(c) {
        let (pc, _) = chord(sym);
        let root = nearest(pc, center);
        for i in 0..(len * 4.0) as usize {
            let step = (at * 4.0) as usize + i;
            let (key, vel) = match steps[step % steps.len()] {
                'R' => (root, 0.92),
                'r' => (root, 0.66),
                'O' => (root + 12, 0.86),
                'o' => (root + 12, 0.6),
                '5' => (root + 7, 0.75),
                '_' if i > 0 => {
                    if let Some(n) = out.last_mut() {
                        n.len += beats(0.25);
                    }
                    continue;
                }
                _ => continue,
            };
            out.push(Note::new(at + i as f64 * 0.25, 0.21, key, vel));
        }
    }
    out
}

// ---- tunes --------------------------------------------------------------------------

/// The hook: up a fifth, one more step, then down the scale in long–long–short.
pub fn theme() -> Notes {
    mel("c#5:1.5! f#5:1.5 g#5:1 | a5:1.5! g#5:.5 f#5:1.5 e5:.5 | c#5:2.5 b4:.5 c#5 e5 | b4:2.5 .:.5 g#4 b4
         c#5:1.5! f#5:1.5 g#5:1 | a5:1.5! g#5:.5 f#5:1.5 e5:.5 | d5:1.5 c#5:.5 b4:1 d5 | c#5:3.5~ .:.5")
}

/// Same start; bar 6 bends the answer to D♯, and the line climbs out.
pub fn chorus() -> Notes {
    mel("c#5:1.5! f#5:1.5 g#5:1 | a5:1.5! g#5:.5 f#5:1.5 e5:.5 | c#5:2.5 b4:.5 c#5 e5 | b4:2.5 .:.5 g#4 b4
         c#5:1.5! f#5:1.5 g#5:1 | a5:1.5! g#5:.5 f#5:1 d#5 | d5:1.5! c#5:.5 d5:1 e5 | f#5:2 f5:1.5~ .:.5")
}

/// The second half of the last chorus, in A minor: it doesn't come down.
pub fn climb() -> Notes {
    mel("e5:1.5! a5:1.5 b5:1 | c6:1.5! b5:.5 a5:1.5 g5:.5 | e5:2.5 d5:.5 e5 g5 | d5:2.5 .:.5 b4 d5
         c6:1.5! b5:.5 a5:1 c6 | d6:1.5! c6:.5 a5:1 f#5 | b5:1.5! a5:.5 g5:1 b5 | b5:2! g#5:1 b5")
}

/// Under the first half of the last chorus, mostly in thirds.
pub fn harmony() -> Notes {
    mel("c5:1.5 e5:1.5 g5:1 | a5:1.5 g5:.5 f5:1.5 e5:.5 | c5:2.5 b4:.5 c5 e5 | b4:2.5 .:.5 g4 b4
         c5:1.5 e5:1.5 g5:1 | a5:1.5 g5:.5 f#5:1 d5 | a4:1.5 g4:.5 a4:1 c5 | e5:2 d5:1.5 .:.5")
}

pub fn climb_harmony() -> Notes {
    mel("c5:1.5 e5:1.5 g5:1 | a5:1.5 g5:.5 f5:1.5 e5:.5 | c5:2.5 b4:.5 c5 e5 | b4:2.5 .:.5 g4 b4
         a5:1.5 g5:.5 f5:1 a5 | a5:1.5 a5:.5 f#5:1 d5 | g5:1.5 d5:.5 d5:1 g5 | g#5:2 e5:1 g#5")
}

/// Low and close, leaving room at the end of every second bar.
pub fn verse() -> Notes {
    mel(".:.5 f#4 a4 b4 c#5:1.5 b4:.5 | a4:1 g#4:.5 f#4:2 .:.5 | .:.5 f#4 a4 b4 c#5:1 e5 | d5:.5 c#5:1 a4:2 .:.5
         .:.5 b4 c#5 d5 e5:1 d5:.5 c#5 | b4:1.5 a4:.5 f#4:1.5 .:.5 | .:.5 g4 b4 d5 f#5:1.5 d5:.5 | c#5:3~ .:1")
}

pub fn verse_two() -> Notes {
    mel(".:.5 f#4 a4 b4 c#5:.75 c#5:.25 b4:.5 a4 | c#5:1 g#4:.5 f#4:2 .:.5 | .:.5 f#4 a4 b4 c#5:1 f#5 | e5:.5 c#5:1 a4:2 .:.5
         .:.5 b4 c#5 d5 e5:.75 e5:.25 d5:.5 c#5 | d5:1.5 a4:.5 f#4:1.5 .:.5 | .:.5 g4 b4 d5 f#5:1 g5:.5 f#5 | g#5:2 f5:1~ .:1")
}

/// Bells in the gaps of the verse.
pub fn answers() -> Notes {
    let first = mel("c#6:.5 a5 g#5:1.5").at(6.5);
    let second = mel("e6:.5 c#6 a5:1.5").at(14.5);
    let third = mel("d6:.5 b5 a5 f#5:1").at(21.75);
    let last = mel("f#6:.25 d6 b5 g5 f#5:1").at(26.75).with(mel("g#5:.5 c#6 f6:1").at(30.0));
    first.with(second).with(third).with(last)
}

/// Bells in the second chorus, while the tune holds its breath.
pub fn glances() -> Notes {
    let one = mel("e6:.5 c#6 a5 e6:1").at(8.5).with(mel("b5:.5 g#5 e5 b5:1").at(12.5));
    let two = mel("f#6:.5 d#6 b5:1").at(22.0).with(mel("g#5:.25 b5 c#6 f6 g#6:1").at(30.0));
    one.with(two)
}

/// A figure that starts a step higher in every bar.
pub fn pre() -> Notes {
    mel("f#4:.5 b4 d5:1.5! c#5:.5 b4:1 | a4:.5 c#5 e5:1.5! d5:.5 c#5:1 | a4:.5 d5 f#5:1.5! e5:.5 d5:1 | b4:.5 e5 g#5:1! g#5:.5 f5 c#5:.5 .:.5")
}

/// Alone in the bridge.
pub fn bridge() -> Notes {
    mel(".:2 e5:1 f#5 | c#5:2.5 a4:1.5~ | .:2 g#4:1 b4 | e5:3.5~ .:.5 | .:1 e5 f#5 g5 | b4:3~ .:1 | d5:2 f5 | e5:2 d5:1.5~ .:.5")
}

/// The hook as a memory: still in the old key, now a sixth degree.
pub fn farewell() -> Notes {
    mel(".:8 | c#5:1.5 f#5 g#5:1 | a5:1.5 g#5:.5 f#5:1.5 e5:.5 | c#5:3 .:1 | f5:2 e5:1 d5 | c#5:6~")
}

pub fn sax() -> Notes {
    mel("a4:3 .:.5 g4 | a4:1.5 c5:.5 a4:1.5 .:.5 | .:.5 g4 c5 d5 e5~ g5:1.5 | .:.5 g4 b4 d5 g5:1~ e5:.5 d5
         c5:1.5 a4:.5 c5:2 | d5:1.5~ c5:.5 a4:1 f#4 | b4:1.5 d5:.5~ g5:2 | g#5:2~ e5:1 d5
         c#5:3 .:1 | .:1 e5:.5 f#5 a5:1.5~ g#5:.5 | f#5:3 .:1")
}

// ---- drums --------------------------------------------------------------------------

pub const KICK: u8 = 36;
pub const SNARE: u8 = 38;
pub const CLAP: u8 = 39;
pub const HAT: u8 = 42;
pub const OPEN: u8 = 46;
pub const CRASH: u8 = 49;
pub const TAMB: u8 = 54;

/// `bars` bars of a one- or two-bar pattern; the last bar may differ.
pub fn beat(key: u8, bars: usize, pattern: &str, last: Option<&str>) -> Notes {
    let main = grid(pattern, key, 0.25);
    let steps = pattern.chars().filter(|c| !c.is_whitespace() && *c != '|').count();
    let long = (steps / 16).max(1);
    let all = main.times(bars.div_ceil(long), long as f64 * 4.0);
    match last {
        Some(l) => {
            let end = (bars - 1) as f64 * 4.0;
            all.cut(0.0, end).then(end, grid(l, key, 0.25))
        }
        None => all.cut(0.0, bars as f64 * 4.0),
    }
}

/// Toms down the kit in the rhythm of the hook: three, three, two.
pub fn three_three_two() -> Notes {
    mel("d3:.75! b2:.75! a2:.25 f2:.25!").vel(0.95)
}

/// Eight sixteenths across the whole kit.
pub fn tumble() -> Notes {
    mel("d3:.25 d3? c3! c3? a2! a2? g2! f2!").swell(0.75, 1.0)
}

/// Two beats of sixteenth triplets, falling.
pub fn cascade() -> Notes {
    let keys = [50, 50, 48, 50, 48, 47, 48, 45, 45, 43, 43, 41];
    let hit = |(i, k): (usize, &u8)| Note::new(i as f64 / 6.0, 0.15, *k, if i % 3 == 0 { 1.0 } else { 0.7 });
    keys.iter().enumerate().map(hit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn length(c: Changes) -> f64 {
        c.iter().map(|x| x.1).sum()
    }

    #[test]
    fn tunes_fit_their_chords() {
        for (name, tune, changes) in [
            ("theme", theme(), THEME),
            ("chorus", chorus(), CHORUS),
            ("verse", verse(), VERSE),
            ("verse two", verse_two(), VERSE),
            ("pre", pre(), PRE),
            ("bridge", bridge(), BRIDGE),
            ("last chorus", chorus().up(3), LAST),
            ("harmony", harmony(), LAST),
            ("climb", climb(), CLIMB),
            ("climb harmony", climb_harmony(), CLIMB),
            ("sax", sax().cut(0.0, 32.0), CLIMB),
            ("farewell", farewell(), HOME),
        ] {
            let end = tune.iter().map(|n| n.end()).max().unwrap();
            assert!(end <= beats(length(changes)), "{name} is too long");
            // Notes of a beat or more must not lie a semitone above a chord tone
            // (or be the ninth, sixth, or fourth of the scale at rest).
            for n in tune.iter().filter(|n| n.len >= beats(1.0)) {
                let at = n.start as f64 / 960.0;
                let (sym, ..) = starts(changes).find(|(_, s, l)| (*s..s + l).contains(&at)).unwrap();
                let (_, pcs) = chord(sym);
                let pc = n.key % 12;
                let clash = !pcs.contains(&pc) && pcs.contains(&((pc + 11) % 12));
                assert!(!clash, "{name}: {} over {sym} at beat {at}", n.key);
            }
        }
    }

    #[test]
    fn bass_stays_low() {
        for c in [THEME, VERSE, PRE, CHORUS, TURN, LAST, CLIMB] {
            assert!(bass(c, 33.0, "R").iter().all(|n| (28..=41).contains(&n.key)));
        }
    }
}
