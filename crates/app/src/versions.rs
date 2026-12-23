//! Edited samples. An edit never touches the sample it began with: the
//! result goes into the pool under a name of its own, and what used the old
//! one uses the new one. Undo brings back the old state of both.

use std::sync::Arc;

use innards_engine::{NodeKind, Patch, Prim};
use innards_song::{Content, Project};

/// Which sample was made from which, as long as the song is open.
#[derive(Default)]
pub struct Versions {
    /// (from, to), in the order of the edits. Names are never used twice.
    made: Vec<(String, String)>,
    /// Left by undo, to return to by redo.
    left: Vec<String>,
}

impl Versions {
    pub fn add(&mut self, from: &str, to: &str) {
        self.left.clear();
        self.made.push((from.into(), to.into()));
    }

    /// Made by an edit: nobody misses it once a later edit replaced it.
    pub fn is_made(&self, name: &str) -> bool {
        self.made.iter().any(|m| m.1 == name)
    }

    /// Where to look after undo or redo, if not at `now` any longer.
    pub fn follow(&mut self, now: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
        let parent = |of: &str| self.made.iter().find(|m| m.1 == of).map(|m| m.0.clone());
        if let Some(next) = self.left.last().filter(|n| exists(n) && parent(n).as_deref() == Some(now)) {
            let next = next.clone();
            self.left.pop();
            return Some(next);
        }
        let mut at = now.to_string();
        while !exists(&at) {
            let up = parent(&at)?;
            self.left.push(std::mem::replace(&mut at, up));
        }
        (at != now).then_some(at)
    }
}

/// The part of a sample's name that its edited versions keep.
pub fn stem(name: &str) -> &str {
    let last = name.rsplit('/').next().unwrap_or(name);
    match last.rsplit_once(" edit ") {
        Some((s, n)) if n.chars().all(|c| c.is_ascii_digit()) => s,
        _ => last,
    }
}

/// How many clips and devices of the song play a sample.
pub fn uses(p: &Project, name: &str) -> (usize, usize) {
    let clips = p.all_tracks().flat_map(|t| &t.clips).filter(|c| matches!(&c.content, Content::Audio(a) if a.sample == name));
    let devices = p.devices().filter(|d| plays(&d.patch, name));
    (clips.count(), devices.count())
}

fn plays(p: &Patch, name: &str) -> bool {
    p.nodes.iter().any(|n| match &n.kind {
        NodeKind::Prim(Prim::Kernel(k)) => {
            k.config.sample.as_deref() == Some(name) || k.config.zones.iter().any(|z| z.sample == name)
        }
        NodeKind::Sub(p) => plays(p, name),
        _ => false,
    })
}

/// Everything that plays `from` plays `to` instead.
pub fn repoint(p: &mut Project, from: &str, to: &str) {
    let clip = |c: &Arc<innards_song::Clip>| matches!(&c.content, Content::Audio(a) if a.sample == from);
    let clips: Vec<u64> = p.all_tracks().flat_map(|t| &t.clips).filter(|c| clip(c)).map(|c| c.id).collect();
    for id in clips {
        if let Some(Content::Audio(a)) = p.clip_mut(id).map(|c| &mut c.content) {
            a.sample = to.into();
        }
    }
    let devices: Vec<u64> = p.devices().filter(|d| plays(&d.patch, from)).map(|d| d.id).collect();
    for id in devices {
        if let Some(d) = p.device_mut(id) {
            repoint_patch(&mut d.patch, from, to);
        }
    }
}

fn repoint_patch(p: &mut Arc<Patch>, from: &str, to: &str) {
    if !plays(p, from) {
        return;
    }
    for n in &mut Arc::make_mut(p).nodes {
        match &mut n.kind {
            NodeKind::Prim(Prim::Kernel(k)) => {
                let zones = k.config.zones.iter_mut().map(|z| &mut z.sample);
                k.config.sample.iter_mut().chain(zones).filter(|s| *s == from).for_each(|s| *s = to.into());
            }
            NodeKind::Sub(p) => repoint_patch(p, from, to),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_find_the_right_version() {
        let mut v = Versions::default();
        v.add("a", "a edit 1");
        v.add("a edit 1", "a edit 2");
        let has = |names: &'static [&'static str]| move |n: &str| names.contains(&n);
        // The version in between left the pool with the second edit.
        assert_eq!(v.follow("a edit 2", has(&["a", "a edit 1"])).as_deref(), Some("a edit 1"));
        assert_eq!(v.follow("a edit 1", has(&["a"])).as_deref(), Some("a"));
        assert_eq!(v.follow("a", has(&["a", "a edit 1"])).as_deref(), Some("a edit 1"));
        assert_eq!(v.follow("a edit 1", has(&["a", "a edit 2"])).as_deref(), Some("a edit 2"));
        assert_eq!(v.follow("a edit 2", has(&["a", "a edit 2"])), None);
        assert_eq!(v.follow("b", has(&["a"])), None);
        assert_eq!((stem("factory/loops/x 90"), stem("x 90 edit 12"), stem("my edit")), ("x 90", "x 90", "my edit"));
    }

    #[test]
    fn devices_follow_into_their_depths() {
        let mut p = crate::fixture::groove();
        assert_eq!((uses(&p, "kit/kick"), uses(&p, "hats").0 > 0), ((0, 1), true));
        repoint(&mut p, "kit/kick", "kick edit 1");
        repoint(&mut p, "hats", "hats edit 1");
        assert_eq!((uses(&p, "kit/kick"), uses(&p, "kick edit 1"), uses(&p, "hats").0), ((0, 0), (0, 1), 0));
    }
}
