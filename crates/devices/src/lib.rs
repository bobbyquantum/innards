//! Stock devices, built as open patches.
//!
//! Each family lives in its own module with a `DEVICES` table. A device is a
//! [`DeviceDef`]: how to build its patch, plus presets. [`patch`] builds each
//! one once and shares it, so every project uses the same `Arc`.
//!
//! What makes a good stock device:
//! * opened up, it reads like a drawing: a few well-named sub-patches;
//! * its knobs are named for what you hear, all positions are useful;
//! * default settings sound finished at about −14 dBFS RMS for a chord;
//! * `Meta` has sections covering every knob, each with a fitting [`View`].
//!
//! [`View`]: innards_engine::View
//!
//! [`check::check`] holds every device and preset to that.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use innards_engine::{Patch, VoiceMode};

pub mod acoustic;
pub mod blocks;
pub mod check;
pub mod circuits;
pub mod drums;
pub mod effects;
pub mod keys;
mod names;
pub mod samplers;
pub mod synths;
pub mod voice;

#[derive(Clone, Copy)]
pub struct DeviceDef {
    /// Stable, lower case: `"glass"`.
    pub id: &'static str,
    pub build: fn() -> Arc<Patch>,
    pub presets: fn() -> Vec<Preset>,
}

/// Knob settings with a name. Knobs not mentioned are at their default.
#[derive(Clone, Debug, Default)]
pub struct Preset {
    pub name: &'static str,
    /// For browsing: `"pad"`, `"dark"`, `"lead"` …
    pub tags: &'static [&'static str],
    pub params: Vec<(&'static str, f32)>,
    pub voice: Option<VoiceMode>,
}

impl Preset {
    pub fn new(name: &'static str, tags: &'static [&'static str], params: &[(&'static str, f32)]) -> Self {
        Self { name, tags, params: params.to_vec(), voice: None }
    }
    pub fn voice(mut self, v: VoiceMode) -> Self {
        self.voice = Some(v);
        self
    }
}

/// Every family's table.
const FAMILIES: &[&[DeviceDef]] = &[
    synths::DEVICES,
    voice::DEVICES,
    keys::DEVICES,
    acoustic::DEVICES,
    drums::KITS,
    drums::MACHINES,
    samplers::DEVICES,
    effects::DEVICES,
    circuits::DEVICES,
];

pub fn devices() -> impl Iterator<Item = &'static DeviceDef> {
    FAMILIES.iter().flat_map(|f| f.iter())
}

pub fn find(id: &str) -> Option<&'static DeviceDef> {
    devices().find(|d| d.id == id)
}

/// The shared patch of a stock device.
pub fn patch(id: &str) -> Option<Arc<Patch>> {
    static BUILT: OnceLock<Mutex<HashMap<&'static str, Arc<Patch>>>> = OnceLock::new();
    let def = find(id)?;
    let mut built = BUILT.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let build = || {
        let mut p = (def.build)();
        let name = names::name(def.id, &p.name);
        if p.name != name {
            Arc::make_mut(&mut p).name = name;
        }
        p
    };
    Some(built.entry(def.id).or_insert_with(build).clone())
}

/// Which stock device is this patch, if it hasn't been edited?
pub fn identify(p: &Arc<Patch>) -> Option<&'static DeviceDef> {
    devices().find(|d| patch(d.id).is_some_and(|q| Arc::ptr_eq(&q, p)))
}

impl DeviceDef {
    pub fn is_effect(&self) -> bool {
        patch(self.id).is_some_and(|p| !p.inputs.is_empty())
    }
    pub fn preset(&self, name: &str) -> Option<Preset> {
        (self.presets)().into_iter().find(|p| p.name == name)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids_are_unique() {
        let mut seen = std::collections::HashSet::new();
        assert!(super::devices().all(|d| seen.insert(d.id)));
    }

    /// An open input of a sub-patch reads 0. Where the part behind it takes
    /// something else for granted, somebody was mistaken.
    #[test]
    fn what_is_left_open_is_meant_to_be_zero() {
        use innards_engine::{NodeKind, Patch, Port};
        fn rests(p: &Patch, input: usize) -> bool {
            let door = p.nodes.iter().find(|n| matches!(n.kind, NodeKind::Input(i) if i == input)).map(|n| n.id);
            p.edges.iter().filter(|e| Some(e.from.node) == door).all(|e| match &p.node(e.to.node).unwrap().kind {
                NodeKind::Prim(x) => x.input_default(e.to.port) == 0.0,
                NodeKind::Sub(s) => rests(s, e.to.port),
                _ => true,
            })
        }
        fn walk(p: &Patch, at: &str, bad: &mut Vec<String>) {
            for n in &p.nodes {
                let NodeKind::Sub(s) = &n.kind else { continue };
                let at = format!("{at}/{}", n.label);
                let open = (0..s.inputs.len()).filter(|i| p.edge_into(Port { node: n.id, port: *i }).is_none() && !rests(s, *i));
                bad.extend(open.map(|i| format!("{at}.{}", s.inputs[i])));
                walk(s, &at, bad);
            }
        }
        let mut bad = Vec::new();
        for d in super::devices() {
            walk(&super::patch(d.id).unwrap(), d.id, &mut bad);
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
