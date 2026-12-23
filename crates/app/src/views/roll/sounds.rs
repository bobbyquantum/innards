//! The sounds of a drum device: a row of the grid for each.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Weak};

use innards_dsp::Zone;
use innards_engine::{NodeKind, Patch, Prim};
use innards_song::{Note, Track};

use crate::parts::drums::{self, USUAL};
pub use crate::parts::drums::Sound;

/// Rows an unnamed kit shows even when nothing plays them.
const ALWAYS: [u8; 10] = [36, 37, 38, 39, 42, 43, 46, 48, 49, 51];

/// Remembers the rows until the device or the notes change.
#[derive(Default)]
pub struct Sounds {
    patch: Weak<Patch>,
    notes: Weak<Vec<Note>>,
    /// Of the device alone; `None` if it isn't a drum device.
    own: Option<Vec<Sound>>,
    rows: Arc<Vec<Sound>>,
}

impl Sounds {
    /// Bring up to date. Returns whether the track's instrument is a kit.
    pub fn look(&mut self, track: &Track, notes: &Arc<Vec<Note>>) -> bool {
        let patch = track.instrument.as_ref().map(|d| &d.patch);
        let known = patch.is_some_and(|p| std::ptr::eq(self.patch.as_ptr(), Arc::as_ptr(p)));
        if !known {
            self.patch = patch.map(Arc::downgrade).unwrap_or_default();
            self.own = patch.and_then(|p| of_patch(p));
        }
        if !known || !std::ptr::eq(self.notes.as_ptr(), Arc::as_ptr(notes)) {
            self.notes = Arc::downgrade(notes);
            let rows = with_played(self.own.clone(), notes);
            if *self.rows != rows {
                self.rows = Arc::new(rows);
            }
        }
        self.own.is_some()
    }
    pub fn rows(&self) -> Arc<Vec<Sound>> {
        self.rows.clone()
    }
}

/// Every key that is played gets a row, named or not.
fn with_played(own: Option<Vec<Sound>>, notes: &[Note]) -> Vec<Sound> {
    let own = own.filter(|o| !o.is_empty());
    let mut rows = own.unwrap_or_else(|| ALWAYS.map(|k| Sound { key: k, name: drums::usual(k) }).into());
    let played: BTreeSet<u8> = notes.iter().map(|n| n.key).collect();
    for k in played {
        if !rows.iter().any(|r| r.key == k) {
            rows.push(Sound { key: k, name: drums::usual(k) });
        }
    }
    rows.sort_by_key(|r| r.key);
    rows
}

/// The sounds of a kit, empty if it has no names; `None` for other
/// instruments.
fn of_patch(p: &Patch) -> Option<Vec<Sound>> {
    let mut zones = Vec::new();
    walk(p, &mut zones);
    let mut keys: BTreeMap<(u8, u8), Vec<&Zone>> = BTreeMap::new();
    for z in &zones {
        keys.entry((z.lo, z.hi)).or_default().push(z);
    }
    let kit = p.meta.category == "drums";
    // Sliced loops: many zones of a key or two.
    let pads = keys.len() >= 4 && keys.keys().all(|(lo, hi)| hi.saturating_sub(*lo) <= 1);
    if !kit && !pads {
        return None;
    }
    let one_sample = zones.iter().all(|z| z.sample == zones[0].sample);
    let mut out = Vec::new();
    for (n, ((lo, hi), layers)) in keys.into_iter().enumerate() {
        if hi - lo > 11 {
            continue;
        }
        let Some(top) = drums::loudest(&layers) else { continue };
        let usual = (lo..=hi).find(|k| ALWAYS.contains(k));
        let key = usual.or((lo..=hi).find(|k| USUAL.iter().any(|u| u.0 == *k))).unwrap_or(lo);
        let name = if one_sample { format!("Slice {}", n + 1) } else { drums::called(key, &top.sample) };
        out.push(Sound { key, name });
    }
    drums::tell_apart(&mut out);
    Some(out)
}

fn walk(p: &Patch, out: &mut Vec<Zone>) {
    for n in &p.nodes {
        match &n.kind {
            NodeKind::Prim(Prim::Kernel(k)) => out.extend(k.config.zones.iter().cloned()),
            NodeKind::Sub(c) => walk(c, out),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    #[test]
    fn a_kit_names_its_rows() {
        let s = of_patch(&fixture::kit()).expect("a kit");
        assert_eq!(s.len(), 8);
        assert_eq!(s[0], Sound { key: 36, name: "Kick".into() });
        assert_eq!(s[4].name, "Hat closed");
        assert_eq!(of_patch(&fixture::synth()), None);
    }

    #[test]
    fn unnamed_and_foreign_keys_get_rows() {
        let notes = [Note { key: 40, ..Default::default() }, Note { key: 90, ..Default::default() }];
        let r = with_played(Some(vec![]), &notes);
        assert_eq!(r.len(), 12);
        assert!(r.iter().any(|s| s.name == "Snare 2"));
        assert_eq!(r[11].name, "F♯6");
    }
}
