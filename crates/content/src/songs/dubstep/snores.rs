//! What it says in its sleep. A phrase is two bars; every word names the note,
//! how fast it breathes, how much it growls and how far it opens its mouth.

use innards_song::Note;

use crate::compose::*;

// Places on the knob `breath`.
pub const BAR: usize = 0;
pub const HALF: usize = 1;
pub const QUARTER: usize = 2;
pub const TRIP: usize = 3;
pub const EIGHTH: usize = 4;
pub const TRIP8: usize = 5;
pub const SIXTEENTH: usize = 6;
pub const HELD: usize = 7;

/// (beat, length, note, breath, rasp, mouth)
pub type Word = (f64, f64, &'static str, usize, f32, f32);
pub type Phrase = &'static [Word];
/// Points of an automation lane: (bar, value).
pub type Points = Vec<(f64, f32)>;

pub const BEATS: f64 = 8.0;

// The snare falls on beats 2 and 6; nearly everything makes room for it.

/// In and out, in and out.
pub const SNORE: Phrase = &[
    (0.0, 1.9, "f2", EIGHTH, 0.22, 0.25),
    (2.5, 1.4, "f2", TRIP8, 0.35, 0.35),
    (4.0, 1.9, "f2", QUARTER, 0.28, 0.6),
    (6.5, 0.45, "ab2", SIXTEENTH, 0.5, 0.3),
    (7.0, 0.95, "gb2", EIGHTH, 0.4, 0.6),
];
pub const TURNS_OVER: Phrase = &[
    (0.0, 1.9, "f2", TRIP, 0.25, 0.35),
    (2.5, 0.45, "f2", HELD, 0.6, 0.2),
    (3.25, 0.7, "eb2", SIXTEENTH, 0.55, 0.2),
    (4.0, 1.4, "f2", EIGHTH, 0.3, 0.5),
    (5.5, 0.45, "c3", SIXTEENTH, 0.6, 0.8),
    (6.5, 0.7, "bb2", TRIP8, 0.5, 0.7),
    (7.25, 0.7, "gb2", EIGHTH, 0.4, 0.4),
];
/// One very long breath.
pub const DEEP: Phrase = &[
    (0.0, 3.9, "f2", HALF, 0.2, 0.75),
    (4.0, 1.9, "db2", TRIP, 0.35, 0.5),
    (6.5, 1.4, "c2", TRIP8, 0.45, 0.4),
];
/// A dream about running.
pub const TWITCH: Phrase = &[
    (0.0, 0.7, "f2", SIXTEENTH, 0.5, 0.25),
    (0.75, 0.7, "f2", SIXTEENTH, 0.5, 0.35),
    (1.5, 0.45, "ab2", HELD, 0.7, 0.9),
    (2.5, 1.4, "f2", TRIP8, 0.4, 0.4),
    (4.0, 0.7, "f2", SIXTEENTH, 0.55, 0.3),
    (4.75, 0.7, "eb2", SIXTEENTH, 0.55, 0.4),
    (5.5, 0.45, "bb2", HELD, 0.7, 0.9),
    (6.5, 0.45, "c3", TRIP8, 0.65, 0.8),
    (7.0, 0.95, "gb2", TRIP8, 0.5, 0.5),
];
/// Triplets from wall to wall.
pub const GALLOP: Phrase = &[
    (0.0, 1.95, "f2", TRIP8, 0.35, 0.3),
    (2.333333, 0.6, "f2", TRIP8, 0.4, 0.5),
    (3.0, 0.95, "ab2", TRIP8, 0.45, 0.6),
    (4.0, 1.95, "f2", TRIP, 0.35, 0.7),
    (6.333333, 0.6, "bb2", TRIP8, 0.5, 0.6),
    (7.0, 0.95, "gb2", TRIP8, 0.5, 0.4),
];
/// Awake. It has a word for everybody.
pub const WORDS: Phrase = &[
    (0.0, 0.7, "f2", HELD, 0.75, 0.9),
    (0.75, 0.45, "f2", SIXTEENTH, 0.5, 0.4),
    (1.25, 0.7, "f3", QUARTER, 0.65, 1.0),
    (2.5, 0.45, "f2", HELD, 0.8, 0.7),
    (3.0, 0.95, "eb2", TRIP8, 0.55, 0.6),
    (4.0, 1.45, "f2", EIGHTH, 0.55, 0.9),
    (5.5, 0.45, "ab2", HELD, 0.85, 1.0),
    (6.5, 0.45, "b2", HELD, 0.85, 1.0),
    (7.0, 0.95, "bb2", SIXTEENTH, 0.7, 0.7),
];
/// And it is angry.
pub const ANSWER: Phrase = &[
    (0.0, 1.45, "f2", TRIP8, 0.6, 0.85),
    (1.5, 0.45, "c3", HELD, 0.9, 1.0),
    (2.5, 0.7, "f2", SIXTEENTH, 0.7, 0.5),
    (3.25, 0.7, "gb2", SIXTEENTH, 0.75, 0.6),
    (4.0, 0.95, "f2", QUARTER, 0.5, 1.0),
    (5.0, 0.95, "eb2", QUARTER, 0.55, 1.0),
    (6.5, 1.4, "db2", TRIP, 0.65, 0.8),
];
/// Everything stops but one breath.
pub const HOLE: Phrase = &[
    (0.0, 0.95, "f2", EIGHTH, 0.4, 0.5),
    (1.0, 0.45, "f2", HELD, 0.8, 0.8),
    (4.0, 0.95, "f2", TRIP8, 0.55, 0.6),
    (5.0, 0.95, "f3", TRIP8, 0.7, 1.0),
    (6.5, 0.45, "gb2", SIXTEENTH, 0.7, 0.6),
    (7.0, 0.95, "c2", EIGHTH, 0.6, 0.8),
];

pub fn spoken(script: &[Phrase]) -> Notes {
    each(script, |at, w| Note::new(at, w.1, key(w.2), 0.95))
}

/// The same words for the sub, all in the one octave where a big speaker
/// moves: from E flat 1 to D 2.
pub fn ground(script: &[Phrase]) -> Notes {
    each(script, |at, w| {
        let k = key(w.2) % 12;
        Note::new(at, w.1, if k < 3 { k + 36 } else { k + 24 }, 0.95)
    })
}

/// What the knobs do on every word, in bars from `bar`: breath, rasp, mouth.
pub fn moods(script: &[Phrase], bar: f64) -> [Points; 3] {
    let all = |f: fn(&Word) -> f32| -> Points {
        script.iter().enumerate().flat_map(|(i, p)| p.iter().map(move |w| (bar + (i as f64 * BEATS + w.0) / 4.0, f(w)))).collect()
    };
    [all(|w| w.3 as f32), all(|w| w.4), all(|w| w.5)]
}

fn each(script: &[Phrase], note: impl Fn(f64, &Word) -> Note) -> Notes {
    script.iter().enumerate().flat_map(|(i, p)| p.iter().map(move |w| (i as f64 * BEATS + w.0, w))).map(|(at, w)| note(at, w)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_word_at_a_time_and_the_sub_stays_down() {
        let all = [SNORE, TURNS_OVER, DEEP, TWITCH, GALLOP, WORDS, ANSWER, HOLE];
        for notes in [spoken(&all), ground(&all)] {
            assert!(notes.windows(2).all(|w| w[0].end() <= w[1].start));
        }
        assert!(ground(&all).iter().all(|n| (27..39).contains(&n.key)));
    }
}
