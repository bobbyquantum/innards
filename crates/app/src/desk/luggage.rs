//! Sounds that go along with what was copied. Clips and devices only know the
//! names of their sounds. Another song may have others by the same names, and
//! this one may have dropped them since.

use std::collections::BTreeMap;
use std::sync::Arc;

use innards_dsp::Sample;
use innards_engine::graph::Origin;

use innards_song::{Content, Project, pack};

use super::Desk;
use crate::packs;

#[derive(Clone, Default)]
pub struct Luggage {
    /// Which of the songs opened so far it comes from.
    song: u64,
    /// Each with whose it is, if it came from others.
    sounds: Vec<(String, Arc<Sample>, Vec<Origin>)>,
}

/// What sounds are called where they have been put, if not as before.
pub type Names = BTreeMap<String, String>;

impl Luggage {
    /// Make the sounds part of a song.
    pub fn unpack(&self, p: &mut Project) -> Names {
        let mut names = Names::new();
        for (name, s, whose) in &self.sounds {
            // The same one is still there: no need to compare what is in it.
            if p.samples.get(name).is_some_and(|there| Arc::ptr_eq(there, s)) {
                continue;
            }
            let called = pack::take_sound(p, name, s.clone());
            packs::credit(p, &called, whose);
            if called != *name {
                names.insert(name.clone(), called);
            }
        }
        names
    }
}

/// Let a clip play the same sound by another name.
pub fn rename(c: &mut Content, names: &Names) {
    if let Content::Audio(a) = c
        && let Some(new) = names.get(&a.sample)
    {
        a.sample = new.clone();
    }
}

impl Desk {
    /// Together with what goes to the clipboard: the sounds it plays.
    pub fn pack_sounds(&mut self, names: impl IntoIterator<Item = String>) {
        let mut names: Vec<String> = names.into_iter().collect();
        names.sort();
        names.dedup();
        let whose = |n: &String| self.p.whose.get(n).cloned().unwrap_or_default();
        let sounds = names.into_iter().filter_map(|n| self.p.samples.get(&n).cloned().map(|s| (whose(&n), n, s)));
        let sounds = sounds.map(|(whose, n, s)| (n, s, whose)).collect();
        self.luggage = Luggage { song: self.songs, sounds };
    }

    /// What was copied comes from the open song, so that numbers of tracks and
    /// devices in it mean something here.
    pub fn copied_here(&self) -> bool {
        self.luggage.song == self.songs
    }
}
