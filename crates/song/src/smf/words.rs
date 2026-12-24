//! Lyrics of MIDI files on notes. Every program has its own way to say where
//! a word ends: “hel-” and “lo”, “hel” and “lo ”, or “ hel” and “lo”.

use innards_dsp::singer::split_line;

use crate::model::{Note, PPQ, Tick};

/// Words and notes this far from each other belong together.
const NEAR: Tick = PPQ / 8;
/// Longest lyric of a note.
const LONGEST: usize = 60;

/// What a karaoke file says about itself, or a heading: nothing to sing.
pub fn is_remark(text: &str) -> bool {
    text.trim_start().starts_with(['@', '['])
}

/// Signs that mean a new line or paragraph, or how the singer should sing.
/// Whoever wrote “love!” elsewhere didn't mean that it is to be belted.
fn is_sign(c: char) -> bool {
    c.is_control() || "/\\()[]{}<>\"“”„*^~!|#".contains(c)
}

fn is_hold(s: &str) -> bool {
    s.chars().all(|c| "-_+=–—".contains(c))
}

/// One event as the note editor writes it, before the end of words is known.
struct Syllable {
    tick: Tick,
    text: String,
    /// It begins or ends with a space or a new line.
    apart: (bool, bool),
}

fn syllables(words: &[(Tick, String)]) -> Vec<Syllable> {
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_whitespace() || "/\\".contains(c));
    let one = |(tick, raw): &(Tick, String)| {
        let text: String = raw.replace('’', "'").chars().map(|c| if is_sign(c) { ' ' } else { c }).collect();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST).collect();
        Syllable { tick: *tick, text, apart: (edge(raw.chars().next()), edge(raw.chars().next_back())) }
    };
    words.iter().map(one).collect()
}

/// What each event says on the notes: `hel-`, `lo`; several if it is a line.
fn lyrics(words: &[(Tick, String)]) -> Vec<(Tick, Vec<String>)> {
    let all = syllables(words);
    let goes_on = |s: &Syllable| s.text.ends_with('-') && !is_hold(&s.text);
    let hyphens = all.iter().any(goes_on);
    let spaces = all.iter().any(|s| s.apart.0 || s.apart.1);
    let mut out = Vec::new();
    for (i, s) in all.iter().enumerate() {
        if s.text.is_empty() {
            continue;
        }
        if is_hold(&s.text) {
            out.push((s.tick, vec!["-".to_string()]));
            continue;
        }
        let next = all.get(i + 1).filter(|n| !n.text.is_empty());
        let joined = match next {
            Some(n) if n.text.starts_with('-') && !is_hold(&n.text) => true,
            Some(n) if !hyphens && spaces => !s.apart.1 && !n.apart.0 && !is_hold(&n.text),
            _ => goes_on(s),
        };
        let text = s.text.trim_matches('-');
        // A line of words on its first note: one for every note.
        let mut parts = if text.contains(' ') { split_line(text) } else { vec![text.to_string()] };
        if let Some(last) = parts.last_mut().filter(|_| joined) {
            last.push('-');
        }
        out.push((s.tick, parts));
    }
    out
}

/// The first note of each moment, and the highest of those that begin with it.
fn onsets(notes: &[Note]) -> Vec<(Tick, usize)> {
    let mut out: Vec<(Tick, usize)> = Vec::new();
    for (i, n) in notes.iter().enumerate() {
        match out.last_mut() {
            Some(o) if o.0 == n.start => *o = (n.start, i),
            _ => out.push((n.start, i)),
        }
    }
    out
}

/// Share of the words that have a note.
pub fn fit(words: &[(Tick, String)], notes: &[Note]) -> f32 {
    let on = onsets(notes);
    let near = |t: Tick| {
        let i = on.partition_point(|o| o.0 < t - NEAR);
        on.get(i).is_some_and(|o| o.0 <= t + NEAR)
    };
    words.iter().filter(|w| near(w.0)).count() as f32 / words.len().max(1) as f32
}

/// Put words onto notes, which are in order of start and key.
pub fn lay(words: &[(Tick, String)], notes: &mut [Note]) {
    let on = onsets(notes);
    let said = lyrics(words);
    let mut free = 0;
    for (i, (tick, parts)) in said.iter().enumerate() {
        let from = free + on[free..].partition_point(|o| o.0 < tick - NEAR);
        // Of two notes nearby the closer one.
        let closer = |a: &usize| on.get(a + 1).is_some_and(|b| (b.0 - tick).abs() < (on[*a].0 - tick).abs());
        let Some(mut at) = (from < on.len()).then_some(from) else { break };
        while closer(&at) {
            at += 1;
        }
        if (on[at].0 - tick).abs() > NEAR {
            continue;
        }
        let until = said.get(i + 1).map_or(Tick::MAX, |n| n.0 - NEAR);
        let mut parts = parts.iter();
        while let Some(p) = parts.next() {
            let lyric = &mut notes[on[at].1].lyric;
            lyric.clone_from(p);
            at += 1;
            if on.get(at).is_none_or(|o| o.0 >= until) {
                // More syllables than notes: the last one takes the rest.
                parts.by_ref().for_each(|p| *lyric = format!("{} {p}", lyric.trim_end_matches('-')));
                break;
            }
        }
        free = at;
        if free >= on.len() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sung(words: &[&str]) -> Vec<String> {
        let words: Vec<_> = words.iter().enumerate().map(|(i, w)| (i as Tick * PPQ, w.to_string())).collect();
        let mut notes: Vec<Note> = (0..words.len()).map(|i| Note::new(i as f64, 1.0, 60, 0.8)).collect();
        lay(&words, &mut notes);
        notes.into_iter().map(|n| n.lyric).collect()
    }

    #[test]
    fn every_way_to_end_a_word_is_understood() {
        let want = ["hel-", "lo", "my", "dar-", "ling"];
        for way in [
            ["hel-", "lo", "my", "dar-", "ling"],
            ["hel- ", "lo ", "my ", "dar- ", "ling "],
            ["hel", "lo ", "my ", "dar", "ling "],
            ["Hel", "lo", " my", " dar", "ling"],
            ["\\Hel", "lo ", "my ", "/dar", "ling"],
            ["hel", "lo ", "(my) ", "dar", "ling!\r"],
            ["hel", "-lo", "my", "dar", "-ling"],
        ] {
            assert_eq!(sung(&way).map_lower(), want, "{way:?}");
        }
        assert_eq!(sung(&["love", "me", "do"]), ["love", "me", "do"]);
        assert_eq!(sung(&["oh ", "-", "_", "yes "]), ["oh", "-", "-", "yes"]);
    }

    trait Lower {
        fn map_lower(self) -> Vec<String>;
    }
    impl Lower for Vec<String> {
        fn map_lower(self) -> Vec<String> {
            self.into_iter().map(|s| s.to_lowercase()).collect()
        }
    }

    #[test]
    fn a_line_on_one_note_goes_over_the_notes_after_it() {
        let mut notes: Vec<Note> = (0..8).map(|i| Note::new(i as f64, 1.0, 60, 0.8)).collect();
        lay(&[(0, "hello my friend".into()), (4 * PPQ, "good night to all of you".into())], &mut notes);
        let got: Vec<&str> = notes.iter().map(|n| n.lyric.as_str()).collect();
        assert_eq!(got, ["hel-", "lo", "my", "friend", "good", "night", "to", "all of you"]);
    }

    #[test]
    fn a_chord_has_its_words_on_top() {
        let mut notes = vec![Note::new(0.0, 1.0, 60, 0.8), Note::new(0.0, 1.0, 64, 0.8), Note::new(1.0, 1.0, 62, 0.8)];
        lay(&[(3, "la".into())], &mut notes);
        assert_eq!(notes.iter().map(|n| n.lyric.as_str()).collect::<Vec<_>>(), ["", "la", ""]);
    }
}
