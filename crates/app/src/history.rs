//! Undo by snapshots. A project is a tree of `Arc`s, so a step costs a few
//! pointers plus whatever was really changed.

use std::collections::HashMap;
use std::sync::Arc;

use innards_song::{Group, Project, Track};

use crate::versions;

const LIMIT: usize = 500;

struct Step {
    name: String,
    before: Project,
}

#[derive(Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// While set, further edits with the same key belong to the last step.
    open: Option<u64>,
    /// Counts up with every change; for "unsaved changes".
    pub revision: u64,
    /// Counts the steps ever made, taken back and made again.
    turns: u64,
}

impl History {
    /// Call before changing `p`. Edits with the same `gesture` merge until
    /// [`Self::seal`].
    pub fn record(&mut self, name: &str, gesture: Option<u64>, p: &Project) {
        self.revision += 1;
        if gesture.is_some() && gesture == self.open {
            return;
        }
        self.open = gesture;
        self.turns += 1;
        self.redo.clear();
        self.undo.push(Step { name: name.into(), before: p.clone() });
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
    }

    /// The last steps began with a sample in the pool that nothing played:
    /// let them begin without it.
    pub fn never_had(&mut self, sample: &str) {
        for s in self.undo.iter_mut().rev() {
            if s.before.samples.get(sample).is_none() || versions::uses(&s.before, sample) != (0, 0) {
                return;
            }
            s.before.drop_sound(sample);
        }
    }

    /// Change how some tracks are shown, now and in every step: as if it had
    /// always been so. Steps go on sharing what they have in common.
    pub fn look(&mut self, p: &mut Project, tracks: &[u64], f: &dyn Fn(&mut Track)) {
        // Old and new, by address; the old ones are kept so that none is used twice.
        let mut done: HashMap<*const Track, (Arc<Track>, Arc<Track>)> = HashMap::new();
        let steps = self.undo.iter_mut().chain(&mut self.redo).map(|s| &mut s.before);
        for p in steps.chain([p]) {
            for t in p.tracks.iter_mut().chain([&mut p.master]).filter(|t| tracks.contains(&t.id)) {
                let pair = done.entry(Arc::as_ptr(t)).or_insert_with(|| {
                    let mut new = (**t).clone();
                    f(&mut new);
                    (t.clone(), Arc::new(new))
                });
                *t = pair.1.clone();
            }
        }
    }

    /// The same for a group of tracks.
    pub fn look_group(&mut self, p: &mut Project, group: u64, f: &dyn Fn(&mut Group)) {
        let steps = self.undo.iter_mut().chain(&mut self.redo).map(|s| &mut s.before);
        steps.chain([p]).flat_map(|p| &mut p.groups).filter(|g| g.id == group).for_each(f);
    }

    /// Something came to light that was true all the time.
    pub fn all(&mut self, f: impl FnMut(&mut Project)) {
        self.undo.iter_mut().chain(&mut self.redo).map(|s| &mut s.before).for_each(f);
    }

    /// The same number as long as the last step is the same one.
    pub fn top(&self) -> u64 {
        self.turns
    }

    /// Take the last step up again: edits with this key belong to it.
    pub fn go_on(&mut self, name: &str, gesture: u64) {
        if let Some(s) = self.undo.last_mut() {
            s.name = name.into();
            self.open = Some(gesture);
        }
    }

    /// The song before the gesture that an edit with this key goes on with.
    pub fn began(&self, gesture: u64) -> Option<&Project> {
        self.undo.last().filter(|_| self.open == Some(gesture)).map(|s| &s.before)
    }

    /// The gesture that further edits would belong to.
    pub fn open(&self) -> Option<u64> {
        self.open
    }

    /// The gesture is over.
    pub fn seal(&mut self) {
        self.open = None;
    }

    pub fn undo(&mut self, p: &mut Project) -> Option<String> {
        self.turns += 1;
        swap(&mut self.undo, &mut self.redo, p, &mut self.revision, &mut self.open)
    }

    pub fn redo(&mut self, p: &mut Project) -> Option<String> {
        self.turns += 1;
        swap(&mut self.redo, &mut self.undo, p, &mut self.revision, &mut self.open)
    }

    pub fn can_undo(&self) -> Option<&str> {
        self.undo.last().map(|s| s.name.as_str())
    }
    pub fn can_redo(&self) -> Option<&str> {
        self.redo.last().map(|s| s.name.as_str())
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.open = None;
    }
}

fn swap(from: &mut Vec<Step>, to: &mut Vec<Step>, p: &mut Project, rev: &mut u64, open: &mut Option<u64>) -> Option<String> {
    let s = from.pop()?;
    *open = None;
    *rev += 1;
    let now = std::mem::replace(p, s.before);
    // Ids are never reused, not even after undo.
    p.next_id = p.next_id.max(now.next_id);
    to.push(Step { name: s.name.clone(), before: now });
    Some(s.name)
}
