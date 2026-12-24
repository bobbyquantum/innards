//! Syllables as numbers. Notes reach the synth through an `f32` port, so the
//! host interns each [`Syllable`] and sends its index; the audio thread looks
//! it up without locking.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use super::phone::Phone;
use super::text::Syllable;

/// Slots in the table, all lyrics of a session together. A song needs a few
/// hundred, but half-typed words take some, too, and none is ever freed.
pub const CAPACITY: usize = 8192;

static SLOTS: [OnceLock<Syllable>; CAPACITY] = [const { OnceLock::new() }; CAPACITY];
static PLAIN: Syllable = Syllable::AH;
static INDEX: Mutex<Option<Index>> = Mutex::new(None);

#[derive(Default)]
struct Index {
    ids: HashMap<Syllable, u32>,
    /// What came too late, and the number it got instead.
    late: HashMap<Syllable, u32>,
}

/// Number of a syllable, the same every time in one process. Host thread
/// only (locks and allocates). Ids are not stable between runs: save the
/// lyrics, not the ids. 0 is never given out, it stands for "no lyric". When
/// the table is full, a new syllable is sung as the most similar old one.
pub fn intern(s: &Syllable) -> u32 {
    let mut guard = INDEX.lock().unwrap_or_else(PoisonError::into_inner);
    let index = guard.get_or_insert_with(Index::default);
    if let Some(id) = index.ids.get(s).or_else(|| index.late.get(s)) {
        return *id;
    }
    let id = index.ids.len() + 1;
    if id >= CAPACITY {
        let id = nearest(s, index.ids.iter().map(|(s, id)| (s, *id)));
        if index.late.len() > CAPACITY {
            index.late.clear();
        }
        index.late.insert(*s, id);
        return id;
    }
    SLOTS[id].get_or_init(|| *s);
    index.ids.insert(*s, id as u32);
    id as u32
}

/// The syllable a listener would confuse with this one most easily. That it
/// goes on from the note before matters most, then its sounds, and how it is
/// sung last.
fn nearest<'a>(s: &Syllable, all: impl Iterator<Item = (&'a Syllable, u32)>) -> u32 {
    let apart = |a: &[Phone], b: &[Phone]| a.len().abs_diff(b.len()) + a.iter().zip(b).filter(|(a, b)| a != b).count();
    all.min_by_key(|(o, id)| {
        let sounds = apart(&s.onset, &o.onset) + apart(&s.coda, &o.coda);
        let manner = (s.way != o.way) as u8 + (s.first != o.first) as u8 + (s.stress != o.stress) as u8;
        (s.tie != o.tie, s.vowel != o.vowel, sounds, s.open != o.open, manner, *id)
    })
    .map_or(0, |(_, id)| id)
}

/// The number without the plan it may carry, see [`super::Idea::onto`].
pub fn bare(id: u32) -> u32 {
    id & (CAPACITY as u32 - 1)
}

/// The syllable with this number; "ah" if there is none. Never blocks.
pub fn get(id: u32) -> &'static Syllable {
    let id = bare(id);
    SLOTS.get(id as usize).and_then(OnceLock::get).unwrap_or(&PLAIN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::singer::text::line;

    #[test]
    fn round_trips_and_deduplicates() {
        assert_ne!(intern(&Syllable::AH), 0, "a written ah is not the same as no lyric");
        let s = line("interning works from several threads interning");
        let ids: Vec<u32> = s.iter().map(intern).collect();
        assert_eq!(ids[0], ids[ids.len() - 3]);
        std::thread::scope(|t| {
            for _ in 0..4 {
                t.spawn(|| assert_eq!(s.iter().map(intern).collect::<Vec<_>>(), ids));
            }
        });
        for (s, id) in s.iter().zip(&ids) {
            assert_eq!(get(*id), s);
        }
        assert_eq!(*get(CAPACITY as u32 - 1), Syllable::AH);
    }

    #[test]
    fn a_full_table_gives_the_most_similar_syllable() {
        let all = line("stray love (night) no - day");
        let table = || all.iter().zip(1..);
        for (word, like) in [("stray!", 1), ("glove", 2), ("night", 3), ("say", 6), ("know", 4)] {
            assert_eq!(nearest(&line(word)[0], table()), like, "{word}");
        }
        assert_eq!(nearest(&line("so -")[1], table()), 5, "a held note stays one");
    }
}
