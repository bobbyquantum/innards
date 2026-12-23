//! What is sung. The tune is written in the notation of [`mel`] and the
//! words are laid onto it syllable by syllable. Everything is in B♭; from the
//! sunrise on it is played a tone higher.

use innards_dsp::singer;

use crate::compose::*;

/// (beat it starts on, words, tune). Pickups lie before the downbeat.
pub type Lines = &'static [(f64, &'static str, &'static str)];

/// Lay a line of lyrics onto a tune, one note per syllable.
fn sung(words: &str, tune: &str) -> Notes {
    let mut notes = mel(tune);
    let parts = singer::split_line(words);
    assert_eq!(parts.len(), notes.len(), "syllables and notes of `{words}`: {parts:?}");
    notes.iter_mut().zip(parts).for_each(|(n, p)| n.lyric = p);
    notes
}

/// All lines, `lead_in` beats later than written.
pub fn song(lines: Lines, lead_in: f64) -> Notes {
    lines.iter().flat_map(|(at, words, tune)| sung(words, tune).at(at + lead_in)).collect()
}

/// A field at one in the morning. Low in the voice, nearly spoken.
pub const VERSE_1: Lines = &[
    (-1.0, "There's glitter in my coffee", "d4:1 f4:1.5 d4:.5 f4:1 g4 f4:1.5 d4:1"),
    (7.0, "and straw stuck to my knees.", "c4:1 d4:1.5 f4:1 f4:.5 d4:1 a#3:2.5"),
    (15.0, "You lost your phone at sunset,", "d4:1 f4:1.5 d4:.5 f4:1 a4 g4:1.5 f4:1"),
    (23.0, "you found it next to me.", "d4:1 c4:1.5 f4:1 g4:.5 f4:1 f4:2.5"),
    (31.0, "The food van shuts its window,", "d4:1 f4:1.5 d4:.5 f4:1 g4 a#4:1.5 g4:1"),
    (39.0, "the grass is wet and cold,", "f4:1 g4:1.5 f4:1 d4:.5 c4:1 a#3:2.5"),
    (47.0, "but no one here is tired yet", "c4:1 d4:1.5 d#4:.5 f4:1 g4 a#4:1.5 a4:1"),
    (55.0, "and no one here is old.", "f4:1 a4:1.5 g4:1 f4:.5 g4:1 f4:3"),
];

/// Two rumours and an answer; the answer climbs into the hook.
pub const RUMOUR: Lines = &[
    (-1.0, "They say the last train's at midnight,", "c4:1 g4:2 f4:1 d#4 f4:1.5 d#4:.5 d4:1 a#3:2"),
    (15.0, "they say the gates shut at two.", "d4:1 g4:2 f4:1 d4 g4:1.5 f4:.5 f4:3"),
    (31.0, "But I say wait for the morning,", "d4:1 a#4 a4 g4:2 f4:1 g4 a4:1.5 f4"),
    (47.0, "the last train can wait for you.", "f4:1 g4:1.5 a4 a#4:1 c5:3! a#4:1 a4:3"),
];

/// Five steps up the scale and stay there: anybody can sing that by the
/// second time.
pub const HOOK: Lines = &[
    (0.0, "Stay till the morning comes,", "a#4:2.5! f4:.5 g4:1 a4 g4:.5 f4:1.5"),
    (7.5, "the last train can wait.", "f4:.5 g4:1 a4 a#4 c5:3!"),
    (16.0, "Stay till the stars go home,", "a#4:2.5! f4:.5 g4:1 a#4 a4:.5 g4:1.5"),
    (23.5, "the last train can wait.", "f4:.5 a#4:1 a4 f4 a#4:3!"),
];
/// The last quarter of the crowd's eight bars belongs to the lead again.
pub const HOOK_TAIL: Lines = &[(23.5, "the last train can wait.", "f4:.5 g4:1 a4 a#4 c5:3!")];

/// The crowd has no words to remember.
pub const CROWD: Lines = &[
    (0.0, "oh oh oh oh oh", "g4:1 a#4 d5:2! c5:1 a#4:2"),
    (8.0, "oh oh oh oh oh", "g4:1 a#4 d5:2! c5:1 g4:2"),
    (16.0, "oh oh oh oh oh", "g4:1 a#4 d5:2! c5:1 a#4:2"),
];
/// The same shape over the chords of the hook, for when both are sung at once.
pub const CROWD_UNDER: Lines = &[
    (0.0, "oh oh oh oh oh", "g4:1 a#4 d5:2! c5:1 a#4:2"),
    (8.0, "oh oh oh oh", "f4:1 a4 c5:2! a4:3"),
    (16.0, "oh oh oh oh oh", "g4:1 a#4 d5:2! c5:1.5 a#4"),
    (24.0, "oh oh oh", "f4:2 d5! a#4:3"),
];

pub const VERSE_2: Lines = &[
    (-1.0, "The sun comes up behind us,", "d4:1 f4:1.5 d4:.5 f4:1 g4 f4:1.5 d4:1"),
    (7.0, "the tents are made of light.", "c4:1 d4:1.5 f4:1 f4:.5 d4:1 a#3:2.5"),
    (15.0, "My voice is gone from singing,", "d4:1 f4:1.5 d4:.5 f4:1 a4 g4:1.5 f4:1"),
    (23.0, "my shoes went in the night.", "d4:1 c4:1.5 f4:1 g4:.5 f4:1 f4:2.5"),
    (31.0, "Some stranger cuts an orange", "d4:1 f4:1.5 d4:.5 f4:1 g4 a#4:1.5 g4:1"),
    (39.0, "and someone starts to hum,", "f4:1 g4:1.5 f4:1 d4:.5 c4:1 a#3:2.5"),
    (47.0, "and everyone is singing it", "c4:1 d4:1 d#4 f4:1 g4 a#4:1.5 a4:.5 g4:1"),
    (55.0, "before the drums have come.", "f4:1 a4:1.5 g4:1 f4:.5 g4:1 c5:3"),
];

/// Before the second drop, already in C, with nothing under it.
pub const ALONE: Lines = &[
    (0.0, "Stay till the morning comes,", "a#4:2.5! f4:.5 g4:1 a4 g4:.5 f4:1.5"),
    (7.5, "the last train can wait.", "f4:.5 g4:1 a4 a#4 c5:3!"),
    (16.0, "Stay till the stars go home,", "a#4:2.5! f4:.5 g4:1 a#4 a4:.5 g4:1.5"),
    (23.5, "the last train can", "f4:.5 g4:1 a4 a#4:2"),
];

/// The missing word, on the first beat of the second drop.
pub const WAIT: Lines = &[(0.0, "wait", "c5:5!")];

/// The news from the station.
pub const NEWS: Lines = &[
    (-1.0, "The last train left at midnight.", "d4:1 f4:1.5 g4 f4:1 d4 c4:1.5 a#3:2"),
    (15.0, "We never heard it go.", "d4:1 f4:1.5 g4:1 a4:1.5 c5:2 a#4:6"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_syllable_has_a_note_and_nobody_sings_over_themselves() {
        for (lines, top) in [(VERSE_1, 70), (RUMOUR, 72), (HOOK, 72), (HOOK_TAIL, 72), (CROWD, 74), (CROWD_UNDER, 74), (VERSE_2, 72), (ALONE, 72), (NEWS, 72)] {
            let notes = song(lines, 4.0);
            assert!(notes.iter().all(|n| (58..=top).contains(&n.key)), "{lines:?}");
            assert!(notes.windows(2).all(|w| w[0].end() <= w[1].start), "{lines:?} overlap");
        }
    }
}
