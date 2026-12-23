//! What the centipede says. A phrase is two bars; every word of it names the
//! note, the creature that speaks and the gait it walks in, because in this
//! kind of music the timbre is the tune.

use innards_song::Note;

use crate::compose::*;

pub const CRAWL: usize = 0;
pub const TALK: usize = 1;
pub const SCREECH: usize = 2;
pub const BORE: usize = 3;

// Places on the `gait` knob: the length of one step.
pub const HALF: usize = 1;
pub const DOTTED: usize = 2;
pub const QUARTER: usize = 3;
pub const EIGHTH_D: usize = 4;
pub const EIGHTH: usize = 5;
pub const TRIPLET: usize = 6;
pub const SIXTEENTH: usize = 7;

/// (beat, length, note, creature, gait)
pub type Phrase = &'static [(f64, f64, &'static str, usize, usize)];

/// Points of an automation lane: (bar, value).
pub type Points = Vec<(f64, f32)>;

pub const BEATS: f64 = 8.0;

/// It puts one foot after the other.
pub const WHO: Phrase = &[
    (0.0, 0.95, "e2", CRAWL, EIGHTH_D),
    (1.5, 0.45, "e2", TALK, EIGHTH),
    (2.25, 0.5, "f2", TALK, EIGHTH),
    (3.5, 0.2, "e2", BORE, SIXTEENTH),
    (4.0, 1.7, "e2", CRAWL, TRIPLET),
    (6.0, 0.45, "g2", TALK, QUARTER),
    (6.75, 0.2, "bb2", SCREECH, SIXTEENTH),
];
/// The same question, and it does not wait for an answer.
pub const WHO_ELSE: Phrase = &[
    (0.0, 0.95, "e2", CRAWL, EIGHTH_D),
    (1.5, 0.45, "e2", TALK, EIGHTH),
    (2.25, 0.5, "f2", TALK, EIGHTH),
    (3.5, 0.2, "e2", BORE, SIXTEENTH),
    (4.0, 0.7, "e2", SCREECH, QUARTER),
    (5.25, 0.2, "e2", BORE, SIXTEENTH),
    (5.5, 0.2, "e2", BORE, SIXTEENTH),
    (6.0, 0.7, "bb2", SCREECH, EIGHTH_D),
    (7.0, 0.45, "a2", TALK, EIGHTH),
    (7.5, 0.45, "f2", TALK, EIGHTH),
];
/// Drilling, with its head down.
pub const DRILL: Phrase = &[
    (0.0, 0.2, "e2", BORE, SIXTEENTH),
    (0.5, 0.2, "e2", BORE, SIXTEENTH),
    (0.75, 0.7, "e2", CRAWL, EIGHTH),
    (2.0, 0.2, "e2", BORE, SIXTEENTH),
    (2.5, 0.7, "f2", TALK, EIGHTH_D),
    (4.0, 0.2, "e2", BORE, SIXTEENTH),
    (4.5, 0.2, "e2", BORE, SIXTEENTH),
    (4.75, 0.7, "e2", CRAWL, TRIPLET),
    (6.0, 0.9, "d2", TALK, QUARTER),
    (7.25, 0.2, "e2", SCREECH, SIXTEENTH),
];
/// One long sentence.
pub const SENTENCE: Phrase = &[
    (0.0, 2.9, "e2", CRAWL, DOTTED),
    (3.0, 0.9, "g2", TALK, EIGHTH_D),
    (4.0, 1.4, "f2", TALK, EIGHTH_D),
    (5.5, 0.4, "f2", BORE, SIXTEENTH),
    (6.0, 1.4, "bb1", SCREECH, TRIPLET),
];
/// Half as fast, twice the size.
pub const GIANT: Phrase = &[
    (0.0, 1.9, "e2", CRAWL, HALF),
    (2.5, 0.45, "e2", TALK, EIGHTH),
    (3.0, 0.7, "f2", TALK, QUARTER),
    (4.0, 0.2, "e2", BORE, SIXTEENTH),
    (4.5, 1.9, "e2", TALK, DOTTED),
    (6.5, 0.7, "bb1", SCREECH, QUARTER),
];
/// Something falls down the stairs, a hundred feet at a time.
pub const STAIRS: Phrase = &[
    (0.0, 0.7, "e2", CRAWL, QUARTER),
    (1.5, 0.45, "e3", SCREECH, EIGHTH),
    (2.0, 0.45, "d3", SCREECH, EIGHTH),
    (2.5, 0.45, "bb2", SCREECH, EIGHTH),
    (3.0, 0.45, "g2", TALK, EIGHTH),
    (3.5, 0.45, "f2", TALK, EIGHTH),
    (4.0, 1.2, "e2", CRAWL, TRIPLET),
];
/// Rolling: no holes for the last quarter of an hour of the shift.
pub const OVERTIME: Phrase = &[
    (0.0, 1.45, "e2", CRAWL, EIGHTH_D),
    (1.5, 0.95, "e2", TALK, QUARTER),
    (2.5, 0.95, "e2", CRAWL, EIGHTH),
    (3.5, 0.45, "g2", SCREECH, EIGHTH),
    (4.0, 1.45, "f2", CRAWL, EIGHTH_D),
    (5.5, 0.95, "f2", TALK, QUARTER),
    (6.5, 0.7, "f2", CRAWL, EIGHTH),
    (7.25, 0.7, "bb1", SCREECH, EIGHTH_D),
];

/// The phrases one after another, for the animal.
pub fn spoken(script: &[Phrase]) -> Notes {
    each(script, |at, (_, len, note, who, _)| Note::new(at, *len, key(note), if *who == BORE { 0.8 } else { 1.0 }))
}

/// The same rhythm for the sub: one octave only, and every silence kept.
pub fn ground(script: &[Phrase]) -> Notes {
    each(script, |at, (_, len, note, ..)| {
        let k = key(note) % 12;
        // D1 is the lowest note that still has a body.
        Note::new(at, *len, if k < 2 { k + 36 } else { k + 24 }, 0.9)
    })
}

/// When which animal is on duty, and in which gait, in bars from `bar`.
pub fn duty(script: &[Phrase], bar: f64) -> (Points, Points) {
    let place = |i: usize, at: f64| bar + (i as f64 * BEATS + at) / 4.0;
    let all = || script.iter().enumerate().flat_map(|(i, p)| p.iter().map(move |w| (i, w)));
    (
        all().map(|(i, w)| (place(i, w.0), w.3 as f32)).collect(),
        all().map(|(i, w)| (place(i, w.0), w.4 as f32)).collect(),
    )
}

fn each(script: &[Phrase], note: impl Fn(f64, &(f64, f64, &str, usize, usize)) -> Note) -> Notes {
    script.iter().enumerate().flat_map(|(i, p)| p.iter().map(move |w| (i as f64 * BEATS + w.0, w))).map(|(at, w)| note(at, w)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_talks_over_themselves_and_the_sub_stays_down() {
        let all = [WHO, WHO_ELSE, DRILL, SENTENCE, GIANT, STAIRS, OVERTIME];
        for notes in [spoken(&all), ground(&all)] {
            assert!(notes.windows(2).all(|w| w[0].end() <= w[1].start));
        }
        assert!(ground(&all).iter().all(|n| (26..38).contains(&n.key)));
    }
}
