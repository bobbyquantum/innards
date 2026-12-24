//! Words on notes: a chord sings one word together, as the voices do it, and
//! a phrase reads as one line.

use innards_dsp::singer::{self, Sign, Way, split_line};
use innards_song::Note;
use innards_song::score::chords;

use super::Phrase;

/// A chord (mostly of one note) and what it sings.
struct Place {
    notes: Vec<usize>,
    lyric: String,
    /// How many syllables of the line it holds.
    holds: usize,
}

/// The words of a phrase to be typed over, and which note holds what of them.
pub struct Line {
    pub text: String,
    syllables: Vec<String>,
    places: Vec<Place>,
    /// Some of it is sung in more than one voice.
    pub chords: bool,
}

/// Whether `l` goes on with the word that `line` ends in.
fn goes_on(line: &str, l: &str) -> bool {
    let last = line.rsplit(' ').next().unwrap_or("");
    let word = last.ends_with('-') && last != "-" && !last.contains(['[', ']']);
    word && !l.starts_with('-') && !l.contains('[') && l.chars().any(char::is_alphanumeric)
}

/// Put `l` behind words that one note sings: the rest of a word, or another.
pub(super) fn add(words: &mut String, l: &str) {
    if !goes_on(words, l) {
        // Sounds in brackets are words of their own.
        let open = words.ends_with('-') && words != "-" && !words.ends_with(" -");
        if open && (words.ends_with("]-") || l.contains('[')) {
            words.pop();
        }
        if !words.is_empty() {
            words.push(' ');
        }
        return words.push_str(l);
    }
    words.pop();
    // What stands after a word stays behind all of it: hel!- lo is hello!
    let core = words.trim_end_matches(['!', '~', '\\', ')', '"', '*']).len();
    let signs = words.split_off(core);
    let (l, hyphen) = l.strip_suffix('-').map_or((l, ""), |l| (l, "-"));
    words.push_str(l);
    words.extend(signs.chars().filter(|c| !l.contains(*c)));
    words.push_str(hyphen);
}

impl Line {
    fn new(places: Vec<Place>) -> Self {
        let chords = places.iter().any(|p| p.notes.len() > 1);
        let mut line = Self { text: String::new(), syllables: Vec::new(), places, chords };
        line.read(true);
        if line.places.iter().map(|p| p.holds).sum::<usize>() != line.syllables.len() {
            line.read(false);
        }
        line
    }

    /// Write the line down; words over several notes in one piece if `whole`.
    fn read(&mut self, whole: bool) {
        self.text.clear();
        let end = self.places.iter().rposition(|p| !p.lyric.is_empty()).map_or(0, |i| i + 1);
        // A note without words holds the one before, and must be seen to: the
        // words after it are not for it.
        let lyric = |p: &Place| if p.lyric.is_empty() { "-".to_string() } else { p.lyric.clone() };
        let mut before = false;
        for i in 0..end {
            let l = lyric(&self.places[i]);
            let after = whole && i + 1 < end && goes_on(&l, &lyric(&self.places[i + 1]));
            if !self.text.is_empty() && !before {
                self.text.push(' ');
            }
            self.text.push_str(&l);
            // Counted as it is cut among its neighbours.
            let (a, b) = (if before { "x-" } else { "" }, if after { "x" } else { "" });
            let n = split_line(&format!("{a}{l}{b}")).len();
            self.places[i].holds = n.saturating_sub(before as usize + after as usize).max(1);
            before = after;
        }
        self.syllables = split_line(&self.text);
    }

    /// How many notes or chords there are to sing on.
    pub fn count(&self) -> usize {
        self.places.len()
    }

    /// What each place sings once the line reads `text`; more than there are
    /// places if they run out. What didn't change stays on its notes, and
    /// what comes after moves only if there are more or fewer syllables.
    pub fn changed(&self, text: &str) -> Vec<String> {
        let (old, new) = (&self.syllables, split_line(text));
        let front = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let most = old.len().min(new.len()) - front;
        let back = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| a == b).count();

        let sung = self.places.iter().take_while(|p| p.holds > 0).count();
        let (mut first, mut from) = (0, 0);
        while first < sung && from + self.places[first].holds <= front {
            from += self.places[first].holds;
            first += 1;
        }
        let (mut last, mut tail) = (sung, 0);
        while last > first && tail + self.places[last - 1].holds <= back {
            tail += self.places[last - 1].holds;
            last -= 1;
        }
        let lyrics = |p: &[Place]| p.iter().map(|p| p.lyric.clone()).collect::<Vec<_>>();
        let mut out = lyrics(&self.places[..first]);
        let mut was = &old[from..old.len() - tail];
        let mut now = &new[from..new.len() - tail];
        let as_many = was.len() == now.len();
        for p in &self.places[first..last] {
            let mine;
            (mine, was) = was.split_at(p.holds.min(was.len()));
            // A note that sang whole words does so with the new ones.
            let ends = |s: &[String]| s.iter().filter(|s| !s.ends_with('-')).count().max(1);
            let n = match p.holds {
                n if as_many || n == 1 => n,
                _ => (1..now.len()).find(|n| ends(&now[..*n]) >= ends(mine) && !now[n - 1].ends_with('-')).unwrap_or(now.len()),
            };
            let new;
            (new, now) = now.split_at(n.min(now.len()));
            match new {
                [] => break,
                _ if new == mine => out.push(p.lyric.clone()),
                _ => out.push(new.iter().fold(String::new(), |mut all, s| {
                    add(&mut all, s);
                    all
                })),
            }
        }
        out.extend(now.iter().cloned());
        out.extend(lyrics(&self.places[last..sung]));
        out
    }
}

impl Phrase {
    /// Chords with any picked note, or all. What one sings is what the voices
    /// make of it: the words of the lowest that has some; but if only others
    /// are picked, with words of their own, it is those.
    fn places(&self, all: bool) -> Vec<Place> {
        let picked = |c: &Vec<usize>| c.iter().any(|i| self.pick.contains(i));
        let place = |c: Vec<usize>| {
            let lyric = |i: &usize| self.notes[*i].lyric.as_str();
            let shared = c.iter().map(lyric).find(|l| !l.is_empty()).unwrap_or("");
            let mut mine = c.iter().filter(|i| self.pick.contains(i)).map(lyric);
            let own = mine.next().filter(|l| ![shared, ""].contains(l) && mine.all(|l| ![shared, ""].contains(&l)));
            Place { lyric: own.unwrap_or(shared).to_string(), notes: c, holds: 0 }
        };
        chords(&self.notes).into_iter().filter(|c| all || picked(c)).map(place).collect()
    }

    /// The words on the picked notes.
    pub fn line(&self) -> Line {
        Line::new(self.places(false))
    }

    /// Put words on the places of a line; those without one are cleared.
    pub fn sing(&mut self, line: &Line, lyrics: &[String]) {
        for (i, place) in line.places.iter().enumerate() {
            self.write(place, lyrics.get(i).map_or("", |l| l));
        }
    }

    /// Voices of a chord with words of their own keep them.
    fn write(&mut self, place: &Place, lyric: &str) {
        let own = |n: &Note| !n.lyric.is_empty() && n.lyric != place.lyric;
        let others = place.notes.iter().any(|i| own(&self.notes[*i]));
        // With none, theirs would become the words of the chord.
        let lyric = if lyric.is_empty() && others { "-" } else { lyric };
        for i in &place.notes {
            if self.notes[*i].lyric == place.lyric {
                self.notes[*i].lyric = lyric.to_string();
            }
        }
    }

    /// Words of all chords in order, and which are picked.
    fn lyrics(places: &[Place], pick: &super::Pick) -> (Vec<String>, Vec<usize>) {
        let picked = (0..places.len()).filter(|n| places[*n].notes.iter().any(|i| pick.contains(i))).collect();
        (places.iter().map(|p| p.lyric.clone()).collect(), picked)
    }

    /// Whether all picked notes with words on them are sung this way.
    pub fn is_sung(&self, way: Way) -> bool {
        let (words, picked) = Self::lyrics(&self.places(true), &self.pick);
        singer::is_marked(&words.iter().map(String::as_str).collect::<Vec<_>>(), &picked, way)
    }

    /// Write or take away a sign for how the picked notes are sung.
    pub fn sing_like(&mut self, sign: &Sign, on: bool) {
        let places = self.places(true);
        let (words, picked) = Self::lyrics(&places, &self.pick);
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        for (place, l) in places.iter().zip(singer::mark(&words, &picked, sign, on)) {
            self.write(place, &l);
        }
    }

    /// The note to type on in the chord after (or before) the one of `i`.
    pub fn next_sung(&self, i: usize, back: bool) -> Option<usize> {
        let places = self.places(true);
        let at = places.iter().position(|p| p.notes.contains(&i))?;
        let next = places.get(if back { at.checked_sub(1)? } else { at + 1 })?;
        next.notes.iter().copied().find(|i| self.notes[*i].lyric == next.lyric)
    }
}
