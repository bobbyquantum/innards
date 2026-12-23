//! What the other tracks play meanwhile, faintly behind the notes.

use std::sync::{Arc, Weak};

use innards_song::{Project, Tick, Track};
use innards_ui::theme::Hue;

use super::scene::Scene;
use crate::parts::hue_of;

pub struct Other {
    /// Song time.
    pub from: Tick,
    pub to: Tick,
    pub key: u8,
    pub hue: Hue,
}

/// Kept until a track changes.
#[derive(Default)]
pub struct Others {
    clip: (u64, Tick, Tick),
    tracks: Vec<Weak<Track>>,
    pub notes: Vec<Other>,
}

impl Others {
    pub fn look(&mut self, p: &Project, s: &Scene) {
        let clip = (s.id, s.clip.start, s.clip.end());
        let others = || p.tracks.iter().filter(|t| t.id != s.track.id && !is_kit(t));
        let same = self.clip == clip
            && others().count() == self.tracks.len()
            && others().zip(&self.tracks).all(|(t, w)| std::ptr::eq(w.as_ptr(), Arc::as_ptr(t)));
        if same {
            return;
        }
        self.clip = clip;
        self.tracks = others().map(Arc::downgrade).collect();
        self.notes.clear();
        for t in others() {
            let hue = hue_of(t);
            for c in t.clips.iter().filter(|c| !c.muted && c.start < clip.2 && c.end() > clip.1) {
                let Some(notes) = c.notes() else { continue };
                let key = |i: usize| (notes[i].key as i32 + c.transpose as i32).clamp(0, 127) as u8;
                let all = c.sounding().into_iter().filter(|n| n.0 < clip.2 && n.1 > clip.1);
                self.notes.extend(all.map(|(from, to, i)| Other { from, to, key: key(i), hue }));
            }
        }
        // Many tracks on one key are still one faint line.
        self.notes.sort_by_key(|n| (n.key, n.from));
        let (mut key, mut end) = (255, 0);
        self.notes.retain_mut(|n| {
            if n.key != key {
                (key, end) = (n.key, Tick::MIN);
            }
            n.from = n.from.max(end);
            end = end.max(n.to);
            n.from < n.to
        });
    }
}

/// The keys of a drum kit are not pitches.
fn is_kit(t: &Track) -> bool {
    t.instrument.as_ref().is_some_and(|d| d.patch.meta.category == "drums")
}
