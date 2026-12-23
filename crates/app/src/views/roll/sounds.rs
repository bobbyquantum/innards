//! The sounds of a drum device: a row of the grid for each.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Weak};

use innards_dsp::Zone;
use innards_engine::{NodeKind, Patch, Prim};
use innards_song::{Note, Track, note_name};

#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub key: u8,
    pub name: String,
}

/// The usual drum map, for kits that don't name their sounds.
const USUAL: [(u8, &str); 25] = [
    (35, "Kick 2"),
    (36, "Kick"),
    (37, "Rim"),
    (38, "Snare"),
    (39, "Clap"),
    (40, "Snare 2"),
    (41, "Tom floor"),
    (42, "Hat closed"),
    (43, "Tom low"),
    (44, "Hat pedal"),
    (45, "Tom mid"),
    (46, "Hat open"),
    (47, "Tom mid 2"),
    (48, "Tom high"),
    (49, "Crash"),
    (50, "Tom high 2"),
    (51, "Ride"),
    (52, "China"),
    (53, "Ride bell"),
    (54, "Tambourine"),
    (55, "Splash"),
    (56, "Cowbell"),
    (57, "Crash 2"),
    (59, "Ride 2"),
    (70, "Shaker"),
];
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
    let usual = |k: u8| USUAL.iter().find(|u| u.0 == k).map_or_else(|| note_name(k), |u| u.1.into());
    let own = own.filter(|o| !o.is_empty());
    let mut rows = own.unwrap_or_else(|| ALWAYS.map(|k| Sound { key: k, name: usual(k) }).into());
    let played: BTreeSet<u8> = notes.iter().map(|n| n.key).collect();
    for k in played {
        if !rows.iter().any(|r| r.key == k) {
            rows.push(Sound { key: k, name: usual(k) });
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
        // The loudest layer has the plain name.
        let top = layers.iter().rev().max_by(|a, b| a.vel_hi.total_cmp(&b.vel_hi));
        let Some(top) = top else { continue };
        let usual = (lo..=hi).find(|k| ALWAYS.contains(k));
        let key = usual.or((lo..=hi).find(|k| USUAL.iter().any(|u| u.0 == *k))).unwrap_or(lo);
        let name = if one_sample { format!("Slice {}", n + 1) } else { sentence(&top.sample) };
        out.push(Sound { key, name });
    }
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

/// `factory/drums/tight/hat closed` → `Hat closed`
fn sentence(sample: &str) -> String {
    let s = sample.rsplit('/').next().unwrap_or(sample).replace('_', " ");
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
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
