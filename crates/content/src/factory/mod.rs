//! Factory samples: synthesised, never downloaded.
//!
//! A project stores only their names (`factory/…`); [`fill`] supplies the
//! audio again after loading.
//!
//! * [`offline`] — the workbench: modes, noise, filters, our own kernels.
//! * [`drum`], [`kits`], [`perc`] — drums and the kits they stand in.
//! * [`section`], [`tones`] — players, singers and other pitched things.
//! * [`measure`] — what a sample is like, in numbers.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use innards_dsp::Sample;
use innards_engine::{NodeKind, Patch, Prim};
use innards_song::file::FACTORY;
use innards_song::{Content, Project};

pub mod drum;
pub mod fx;
pub mod kits;
pub mod loops;
pub mod measure;
pub mod offline;
pub mod perc;
pub mod section;
pub mod tones;

/// How to make one sample. Must be deterministic.
#[derive(Clone, Copy)]
pub struct Recipe {
    /// Without the `factory/` prefix: `"drums/tight/kick"`.
    pub name: &'static str,
    pub tags: &'static [&'static str],
    pub make: fn() -> Sample,
}

/// Every family's table.
const FAMILIES: &[&[Recipe]] = &[
    kits::TIGHT_KIT,
    kits::ROOM_KIT,
    kits::DUSTY_KIT,
    kits::EIGHT_KIT,
    kits::NINE_KIT,
    kits::BREAK_KIT,
    kits::METAL_KIT,
    kits::GLITCH_KIT,
    perc::PERC_KIT,
    tones::CHOIRS,
    tones::STRING_SECTION,
    tones::BRASSES,
    tones::FLUTES,
    tones::UPRIGHTS,
    tones::GUITARS,
    tones::KEYS,
    tones::CHOPS,
    tones::TEXTURES,
    tones::HITS,
    loops::BREAKS,
    loops::PERCUSSION,
    loops::MELODIES,
    fx::MOVES,
    fx::IMPACTS,
    fx::ENDLESS,
];

pub fn recipes() -> impl Iterator<Item = &'static Recipe> {
    FAMILIES.iter().flat_map(|f| f.iter())
}

/// Is there a factory sample with this full name?
pub fn exists(name: &str) -> bool {
    recipes().any(|r| Some(r.name) == name.strip_prefix(FACTORY))
}

type Cell = Arc<OnceLock<Arc<Sample>>>;

/// Where a factory sample is kept once somebody has made it.
fn place(name: &str) -> Option<(&'static Recipe, Cell)> {
    static MADE: OnceLock<Mutex<HashMap<&'static str, Cell>>> = OnceLock::new();
    let r = recipes().find(|r| Some(r.name) == name.strip_prefix(FACTORY))?;
    let mut m = MADE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    Some((r, m.entry(r.name).or_default().clone()))
}

/// A factory sample by full name (`factory/…`), rendered once per run.
pub fn get(name: &str) -> Option<Arc<Sample>> {
    let (r, cell) = place(name)?;
    // Rendered outside the map's lock, so several can be made at once.
    let s = cell.get_or_init(|| {
        let mut s = (r.make)();
        s.name = name.into();
        Arc::new(s)
    });
    Some(s.clone())
}

/// The same, but only if it has been made already.
pub fn at_hand(name: &str) -> Option<Arc<Sample>> {
    place(name)?.1.get().cloned()
}

/// Another program has made this one, by the same recipe.
pub fn put(s: Sample) {
    if let Some((_, cell)) = place(&s.name) {
        let _ = cell.set(Arc::new(s));
    }
}

/// Add every factory sample the project mentions but doesn't have yet.
pub fn fill(p: &mut Project) {
    let mut names = Vec::new();
    for t in p.all_tracks() {
        for d in t.devices() {
            mentioned(&d.patch, &mut names);
        }
        for c in &t.clips {
            if let Content::Audio(a) = &c.content {
                names.push(a.sample.clone());
            }
        }
    }
    names.retain(|n| n.starts_with(FACTORY) && p.samples.get(n).is_none());
    names.sort();
    names.dedup();
    for (n, s) in make_all(&names) {
        p.samples.insert(n, s);
    }
}

/// Render several at once.
pub fn make_all(names: &[String]) -> Vec<(String, Arc<Sample>)> {
    if cfg!(target_family = "wasm") {
        // No threads there.
        return names.iter().filter_map(|n| Some((n.clone(), get(n)?))).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..names.len().min(4) {
            s.spawn(|| {
                while let Some(n) = names.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    if let Some(x) = get(n) {
                        done.lock().unwrap_or_else(|e| e.into_inner()).push((n.clone(), x));
                    }
                }
            });
        }
    });
    done.into_inner().unwrap_or_else(|e| e.into_inner())
}

/// Names of all samples a patch plays.
pub fn mentioned(p: &Patch, out: &mut Vec<String>) {
    for n in &p.nodes {
        match &n.kind {
            NodeKind::Prim(Prim::Kernel(k)) => {
                out.extend(k.config.sample.clone());
                out.extend(k.config.zones.iter().map(|z| z.sample.clone()));
            }
            NodeKind::Sub(c) => mentioned(c, out),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
