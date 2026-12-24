//! Syllables as numbers. Notes reach the synth through an `f32` port, so the
//! host interns each [`Syllable`] and sends its index; the audio thread looks
//! it up without locking.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use super::text::Syllable;

/// Slots in the table, all lyrics of a session together. English has fewer
/// distinct sung syllables than this.
pub const CAPACITY: usize = 8192;

static SLOTS: [OnceLock<Syllable>; CAPACITY] = [const { OnceLock::new() }; CAPACITY];
static PLAIN: Syllable = Syllable::AH;
static INDEX: Mutex<Option<HashMap<Syllable, u32>>> = Mutex::new(None);

/// Number of a syllable, the same every time in one process. Host thread
/// only (locks and allocates). Ids are not stable between runs: save the
/// lyrics, not the ids. 0 is never given out, it stands for "no lyric". When
/// the table is full, new syllables become 0.
pub fn intern(s: &Syllable) -> u32 {
    let mut guard = INDEX.lock().unwrap_or_else(PoisonError::into_inner);
    let map = guard.get_or_insert_with(HashMap::new);
    if let Some(id) = map.get(s) {
        return *id;
    }
    let id = map.len() + 1;
    if id >= CAPACITY {
        return 0;
    }
    SLOTS[id].get_or_init(|| *s);
    map.insert(*s, id as u32);
    id as u32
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
}
