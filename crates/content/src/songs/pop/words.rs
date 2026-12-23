//! What is sung. A tune is written in the notation of [`mel`] without its
//! words; the words are laid onto it syllable by syllable, so both can be
//! read as they are.

use innards_dsp::singer;

use crate::compose::*;

/// Lay a line of lyrics onto a tune, one note per syllable. Notes that slide
/// (`~`) carry on the vowel of the note before.
pub fn sung(words: &str, tune: &str) -> Notes {
    let mut notes = mel(tune);
    let mut parts = singer::split_line(words).into_iter();
    for n in &mut notes {
        n.lyric = if n.slide { "-".into() } else { parts.next().unwrap_or_else(|| panic!("more notes than syllables: {words}")) };
    }
    assert_eq!(parts.next(), None, "more syllables than notes: {words}");
    notes
}

/// (beat it starts on, words, tune). Pickups lie before the downbeat.
pub type Lines = &'static [(f64, &'static str, &'static str)];

/// All lines, `lead_in` beats later than written.
pub fn song(lines: Lines, lead_in: f64) -> Notes {
    lines.iter().flat_map(|(at, words, tune)| sung(words, tune).at(at + lead_in)).collect()
}

/// The verse walks, in small steps in the middle of the voice. E major.
pub const VERSE_1: Lines = &[
    (-0.5, "You opened me up at the kitchen table", "e3:.5 g#3:1 f#3:.5 f#3 g#3:1 e3:.5 e3 f#3:1 e3:.5 e3:1 c#3"),
    (8.0, "with a little light and a cup of tea.", "c#3:.5 c#3 e3 f#3 g#3:.75 .:.25 f#3:.5 e3 f#3:1 e3:.5 f#3:1 d#3:.75~"),
    (15.5, "You dropped a screw and it rolled out of sight.", "e3:.5 g#3:1 g#3:.5 b3:1.5 .:.5 g#3:.5 f#3 g#3:1 f#3:.5 e3 f#3:1.5"),
    (24.0, "Something is missing and maybe it's me.", "e3:.5 f#3 g#3 b3:1 g#3:1 .:.5 f#3:.5 g#3 g#3 f#3 f#3:1.5"),
];
pub const VERSE_2: Lines = &[
    (-0.5, "You tell your friends that I am just a toaster", "e3:.5 g#3:1 f#3:.5 g#3:1 f#3:.5 e3 e3 f#3:1 e3:.5 e3:1 c#3:.75"),
    (8.0, "but say good night to me all the same.", "c#3:.5 e3 f#3 g#3:1.25 .:.25 f#3:.5 e3 f#3:1 e3 f#3:1.25"),
    (15.5, "I keep a little room for rainy weather", "e3:.5 g#3:1 g#3:.5 b3 g#3 f#3:1 .:.5 f#3:.5 g#3:1 f#3:.5 e3:1 c#3:.75"),
    (24.0, "and on the door I have put your name.", "e3:.5 f#3 g#3 b3:1.25 .:.25 g#3:.5 f#3 g#3:1 f#3 g#3 f#3:.75~"),
];
/// Climbs towards the note the chorus leaps to.
pub const PRE_1: Lines = &[
    (0.0, "Don't look so sad, don't look away.", "a3:1 g#3:.5 f#3 a3:1.25 .:.25 g#3:.5 b3:1 a3:.5 b3:1.25"),
    (7.0, "If you see someone in there, say.", "a3:.5 a3 c#4:1 b3 b3:.5 a3 b3:1 c#4 b3:.75~"),
];
pub const PRE_2: Lines = &[
    (0.0, "Please leave me open, don't go to bed.", "a3:1 g#3 f#3:.5 a3 g#3:.75 .:.25 g#3:.5 b3:1 a3:.5 b3:1.25"),
    (7.5, "There's one more song inside my head.", "f#3:.5 b3:1 a3:.5 c#4:1 b3:.5 a3 a3 b3:1.75"),
];

/// The question. `home` never lands on the key note: nobody has answered.
pub const CHORUS: Lines = &[
    (-2.0, "Someone left the light on.", "e3:.5 f#3 g#3 b3 c#4:1.5 b3:1"),
    (4.5, "Is somebody home?", "f#3:.5 b3 b3 g#3 g#3:1.5 b3:1.25~"),
    (14.5, "Is it a heart or a clock or a stone?", "e3:.5 e3 f#3 b3:1 g#3:.5 f#3 c#4:1 b3:.5 g#3 f#3:1.25"),
    (22.0, "I can see the light on.", "e3:.5 f#3 g#3 b3 c#4:1.5 b3:1"),
    (26.5, "Is somebody home?", "b3:.5 c#4 b3 g#3 g#3:2.75"),
];

/// The parts introduce themselves one by one, two bars each …
pub const PARTS: [&str; 4] = ["I am the fan.", "I am the clock.", "I am the wire.", "I am the dark."];
/// … and are answered.
pub const ROLL_CALL: Lines = &[
    (4.0, "And you keep me cool.", "e3:.5 e3 g3:1 f#3:.5 e3:1.5"),
    (12.0, "You keep me on time.", "e3:.5 g3:1 f#3:.5 e3 f#3:1.25"),
    (19.5, "And you carry my song.", "g3:.5 g3 a3:1 g3:.5 e3 g3:1.5"),
    (28.0, "You are a friend of mine.", "e3:.5 g3 a3 b3:1 a3:.5 a3:1.25"),
    (32.5, "So who is asking?", "g#3:.5 c#4:1.5 b3:.5 g#3:1.5 f#3:1"),
    (40.5, "Oh.", "g#3:.75"),
];

/// The answer, a tone higher: F♯ major. The very last `home` is the key note.
pub const ANSWER: Lines = &[
    (-2.0, "Someone left the light on.", "f#3:.5 g#3 a#3 c#4 d#4:1.5 c#4:1"),
    (4.5, "Somebody is home.", "c#4:.5 c#4 a#3 g#3 a#3:1.5 c#4:1.25~"),
    (14.0, "It is not a clock and it's not a stone.", "f#3:.5 f#3 f#3 g#3 d#4:1 c#4:.5 a#3 c#4:1 a#3:.5 g#3:1.25"),
    (22.0, "I can see the light on.", "f#3:.5 g#3 a#3 c#4 d#4:1.5 c#4:1"),
    (26.5, "Somebody is home.", "d#4:.5 c#4 a#3 g#3 a#3:2"),
];
pub const ANSWER_2: Lines = &[
    (-1.5, "Come on inside.", "c#4:.5 a#3 c#4 d#4:2"),
    (4.5, "Somebody is home.", "c#4:.5 c#4 a#3 g#3 a#3:1.5 c#4:1.25~"),
    (14.5, "Yes, I'm a heart and a clock and a stone.", "f#3:.5 f#3 g#3 d#4:1 c#4:.5 a#3 c#4:1 a#3:.5 g#3 g#3:1.25"),
    (22.0, "Someone left the light on.", "f#3:.5 g#3 a#3 c#4 d#4:1.5 c#4:1"),
    (26.5, "Somebody is home.", "d#4:.5 c#4 a#3 g#3 f#3:2.75"),
];
pub const LAST_WORDS: Lines = &[
    (-0.5, "You dropped a screw. It was under your shoe.", "f#3:.5 a#3:1 g#3:.5 a#3:1.5 .:.5 g#3:.5 g#3 a#3:1 g#3:.5 f#3 g#3:1"),
    (11.0, "You can leave the light on if you are home too.", "a#3:.5 a#3 a#3:1 g#3:.5 c#4:1 a#3:1 .:.5 f#3:.5 f#3 f#3 g#3:1.5 f#3:4"),
];

/// Wren, from another room: the machine's better half.
pub const UPSTAIRS_VERSE: Lines = &[
    (14.0, "all the same", "g#4:.5 f#4 e4:1"),
    (30.0, "my name", "g#4:.5 f#4:1.5"),
];
pub const UPSTAIRS_HOOK: Lines = &[
    (9.0, "Hello?", "b4:.5 g#4:1.5"),
];
pub const UPSTAIRS_ANSWER: Lines = &[
    (10.0, "Hello, hello!", "a#4:.5 c#5:1 a#4:.5 g#4:1.5"),
    (30.0, "It's me!", "a#4:.5 c#5:1.25"),
];
pub const UPSTAIRS_ANSWER_2: Lines = &[
    (2.0, "come in, come in", "c#5:.5 d#5:1 c#5:.5 a#4:1"),
    (10.0, "It's me, it's me!", "a#4:.5 c#5:1 a#4:.5 d#5:1.5"),
    (20.0, "and a stone", "c#5:.5 a#4 g#4:1.25"),
    (30.0, "I'm home!", "a#4:.5 c#5:3"),
];

/// Every note moved by `steps` of the major scale on `root`: a harmony that
/// stays in the key.
pub fn in_key(notes: Notes, root: u8, steps: i32) -> Notes {
    const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    let mut notes = notes;
    for n in &mut notes {
        let from = n.key as i32 - root as i32;
        let degree = MAJOR.iter().rposition(|s| *s <= from.rem_euclid(12)).unwrap_or(0) as i32 + steps;
        let key = root as i32 + 12 * (from.div_euclid(12) + degree.div_euclid(7)) + MAJOR[degree.rem_euclid(7) as usize];
        n.key = key.clamp(0, 127) as u8;
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syllables_find_their_notes() {
        let n = sung("Is somebody home?", "f#3:.5 b3 b3 g#3 g#3:1.5 b3:1~");
        let words: Vec<_> = n.iter().map(|n| n.lyric.as_str()).collect();
        assert_eq!(words.last(), Some(&"-"));
        assert_eq!(words.len(), 6);
    }

    /// Milo is understood up to C♯4; nothing but the last chorus goes higher.
    #[test]
    fn the_lead_stays_where_words_are_clear() {
        for (lines, top) in [(VERSE_1, 59), (VERSE_2, 59), (PRE_1, 61), (PRE_2, 61), (CHORUS, 61), (ROLL_CALL, 61), (ANSWER, 63), (ANSWER_2, 63), (LAST_WORDS, 61)] {
            let notes = song(lines, 4.0);
            assert!(notes.iter().all(|n| (49..=top).contains(&n.key)), "{lines:?}");
            assert!(notes.windows(2).all(|w| w[0].end() <= w[1].start), "{lines:?} overlap");
        }
    }

    #[test]
    fn harmonies_stay_in_key() {
        let n = in_key(mel("e3 b3 c#4 d#4"), 52, 2);
        assert_eq!(n.iter().map(|n| n.key).collect::<Vec<_>>(), [56, 63, 64, 66]);
        let n = in_key(mel("e4 f#4"), 52, -3);
        assert_eq!(n.iter().map(|n| n.key).collect::<Vec<_>>(), [59, 61]);
    }
}
