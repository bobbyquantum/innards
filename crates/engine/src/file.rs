//! Patch files (RON).
//!
//! Every distinct device definition is stored once, by name; instances refer
//! to it. Shared definitions stay shared on load, so copy-on-write editing
//! keeps working after a round trip.
//!
//! Files stay readable for good: see `docs/FORMAT.md` before changing anything
//! that is written here.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::graph::{Edge, Meta, Node, NodeId, NodeKind, Patch, Port};
use crate::prim::Prim;
use crate::tree::{self, Step, Tree};

/// The first version that anybody outside has files of.
pub const OLDEST: u32 = 2;
/// What makes the wiring in a file of one version into that of the next; each
/// gets the map of [`PatchFile::devices`]. Songs and packs hold the same.
const STEPS: &[Step] = &[];
/// How devices are written today.
pub const FORMAT_VERSION: u32 = OLDEST + STEPS.len() as u32;

/// Why a file of another version isn't opened.
pub const NEWER: &str = "it was made with a newer version of innards";
const TOO_OLD: &str = "it was made with a very early version of innards";

/// Can files of this version be read?
pub fn readable(version: u32, oldest: u32, newest: u32) -> Result<(), String> {
    match version {
        v if v > newest => Err(NEWER.into()),
        v if v < oldest => Err(TOO_OLD.into()),
        _ => Ok(()),
    }
}

/// Bring the devices in a file to the present. `file` has a field `devices`.
pub fn upgrade_devices(file: &mut Tree, from: u32) {
    if let Some(devices) = file.get_mut("devices") {
        tree::upgrade(devices, from, OLDEST, STEPS);
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct PatchFile {
    pub version: u32,
    pub root: String,
    pub devices: BTreeMap<String, DeviceDef>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DeviceDef {
    pub name: String,
    #[serde(default)]
    pub meta: Meta,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub nodes: Vec<NodeDef>,
    /// ((from node, port), (to node, port))
    pub edges: Vec<((u64, usize), (u64, usize))>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct NodeDef {
    pub id: u64,
    pub label: String,
    pub kind: KindDef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum KindDef {
    Prim(Prim),
    Device(String),
    Input(usize),
    Output(usize),
}

pub fn save(root: &Arc<Patch>) -> String {
    let mut lib = LibraryWriter::default();
    let root_key = lib.add(root);
    let file = PatchFile {
        version: FORMAT_VERSION,
        root: root_key,
        devices: lib.finish(),
    };
    ron::ser::to_string_pretty(&file, ron::ser::PrettyConfig::new().depth_limit(4))
        .expect("patch serialises")
}

/// Collects device definitions, storing shared ones once. Projects use one
/// writer for all their devices.
#[derive(Default)]
pub struct LibraryWriter {
    /// Keeps every visited patch alive so pointers stay unique.
    seen: Vec<Arc<Patch>>,
    by_ptr: HashMap<*const Patch, String>,
    used: HashSet<String>,
    devices: BTreeMap<String, DeviceDef>,
}

impl LibraryWriter {
    pub fn finish(self) -> BTreeMap<String, DeviceDef> {
        self.devices
    }

    /// Add a device (and everything inside it); returns its key.
    pub fn add(&mut self, p: &Arc<Patch>) -> String {
        if let Some(k) = self.by_ptr.get(&Arc::as_ptr(p)) {
            return k.clone();
        }
        let mut key = p.name.clone();
        let mut n = 2;
        while self.used.contains(&key) {
            key = format!("{} #{n}", p.name);
            n += 1;
        }
        self.used.insert(key.clone());
        self.by_ptr.insert(Arc::as_ptr(p), key.clone());
        self.seen.push(p.clone());

        let nodes = p
            .nodes
            .iter()
            .map(|n| NodeDef {
                id: n.id.0,
                label: n.label.clone(),
                kind: match &n.kind {
                    NodeKind::Prim(pr) => KindDef::Prim(pr.clone()),
                    NodeKind::Sub(c) => KindDef::Device(self.add(c)),
                    NodeKind::Input(i) => KindDef::Input(*i),
                    NodeKind::Output(i) => KindDef::Output(*i),
                },
                pos: n.pos,
                off: n.off,
            })
            .collect();
        let edges = p
            .edges
            .iter()
            .map(|e| ((e.from.node.0, e.from.port), (e.to.node.0, e.to.port)))
            .collect();
        self.devices.insert(
            key.clone(),
            DeviceDef {
                name: p.name.clone(),
                meta: p.meta.clone(),
                inputs: p.inputs.clone(),
                outputs: p.outputs.clone(),
                nodes,
                edges,
            },
        );
        key
    }
}

pub fn load(text: &str) -> Result<Arc<Patch>, String> {
    /// Read before anything else: the rest may look different.
    #[derive(Deserialize)]
    struct Head {
        version: u32,
    }
    let damaged = |line: usize| format!("its file is damaged in line {line}");
    let err = |e: ron::error::SpannedError| damaged(e.span.start.line);
    let version = ron::from_str::<Head>(text).map_err(err)?.version;
    readable(version, OLDEST, FORMAT_VERSION)?;
    let mut newer = None;
    if version < FORMAT_VERSION {
        let mut tree = Tree::read(text).map_err(damaged)?;
        upgrade_devices(&mut tree, version);
        newer = Some(tree.to_string());
    }
    let file: PatchFile = ron::from_str(newer.as_deref().unwrap_or(text)).map_err(err)?;
    LibraryReader::new(&file.devices).get(&file.root)
}

/// Rebuilds devices from stored definitions, sharing what was shared.
pub struct LibraryReader<'a> {
    defs: &'a BTreeMap<String, DeviceDef>,
    /// With the number of parts in it, all the way down.
    cache: HashMap<String, (Arc<Patch>, usize)>,
    stack: Vec<String>,
}

/// Devices in devices in devices: more than anybody builds, and few enough for
/// the stack.
const DEEPEST: usize = 64;
/// Parts of a device, all the way down. A few lines can stand for billions.
const MOST: usize = 200_000;

impl<'a> LibraryReader<'a> {
    pub fn new(defs: &'a BTreeMap<String, DeviceDef>) -> Self {
        Self {
            defs,
            cache: HashMap::new(),
            stack: Vec::new(),
        }
    }

    pub fn get(&mut self, key: &str) -> Result<Arc<Patch>, String> {
        if let Some((p, _)) = self.cache.get(key) {
            return Ok(p.clone());
        }
        if self.stack.len() >= DEEPEST {
            return Err(format!("device `{key}` lies too deep"));
        }
        if self.stack.iter().any(|k| k == key) {
            return Err(format!("device `{key}` contains itself"));
        }
        let def = self
            .defs
            .get(key)
            .ok_or_else(|| format!("missing device `{key}`"))?;
        // Much is done with a circuit before it would be simulated: looking
        // for its nets, drawing it.
        let large = def.nodes.iter().find_map(|n| match &n.kind {
            KindDef::Prim(Prim::Circuit { circuit, .. }) => circuit.too_large(),
            _ => None,
        });
        if let Some(why) = large {
            return Err(format!("device `{key}`: {why}"));
        }
        self.stack.push(key.to_string());
        let mut nodes = Vec::with_capacity(def.nodes.len());
        for n in &def.nodes {
            nodes.push(Node {
                id: NodeId(n.id),
                label: n.label.clone(),
                kind: match &n.kind {
                    KindDef::Prim(p) => NodeKind::Prim(p.clone()),
                    KindDef::Device(k) => NodeKind::Sub(self.get(k)?),
                    KindDef::Input(i) => NodeKind::Input(*i),
                    KindDef::Output(i) => NodeKind::Output(*i),
                },
                pos: n.pos,
                off: n.off,
            });
        }
        self.stack.pop();
        let inside = |n: &NodeDef| match &n.kind {
            KindDef::Device(k) => self.cache.get(k).map_or(1, |c| c.1),
            _ => 1,
        };
        let size = def.nodes.iter().map(inside).fold(1, usize::saturating_add);
        if size > MOST {
            return Err(format!("device `{key}` is too large"));
        }
        let patch = Arc::new(Patch {
            name: def.name.clone(),
            meta: def.meta.clone(),
            inputs: def.inputs.clone(),
            outputs: def.outputs.clone(),
            nodes,
            edges: def
                .edges
                .iter()
                .map(|&((fnode, fport), (tnode, tport))| Edge {
                    from: Port {
                        node: NodeId(fnode),
                        port: fport,
                    },
                    to: Port {
                        node: NodeId(tnode),
                        port: tport,
                    },
                })
                .collect(),
        });
        self.cache.insert(key.to_string(), (patch.clone(), size));
        Ok(patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `n` devices, each made of `each` of the next.
    fn nested(n: usize, each: usize) -> String {
        let nodes = |i: usize| if i + 1 == n { String::new() } else { (0..each).map(|k| format!("(id: {k}, label: \"\", kind: Device(\"{}\")),", i + 1)).collect() };
        let device = |i| format!("\"{i}\": (name: \"{i}\", inputs: [], outputs: [], nodes: [{}], edges: []),", nodes(i));
        format!("(version: {FORMAT_VERSION}, root: \"0\", devices: {{{}}})", (0..n).map(device).collect::<String>())
    }

    #[test]
    fn files_that_unfold_without_end_are_refused() {
        assert!(load(&nested(10, 3)).is_ok());
        assert!(load(&nested(40, 1)).is_ok());
        assert!(load(&nested(100_000, 1)).unwrap_err().contains("too deep"));
        assert!(load(&nested(40, 10)).unwrap_err().contains("too large"));
        let own = nested(2, 1).replace("nodes: []", "nodes: [(id: 0, label: \"\", kind: Device(\"0\"))]");
        assert!(load(&own).unwrap_err().contains("contains itself"));
    }

    #[test]
    fn circuits_beyond_all_measure_are_refused() {
        let of = |parts: usize| {
            let part = |i| format!("(id: {i}, label: \"\", kind: Resistor(1000.0), at: ({i}, 0), rot: 0, flip: false),");
            let parts: String = (0..parts).map(part).collect();
            let circuit = format!("(id: 0, label: \"\", kind: Prim(Circuit(circuit: (name: \"\", blurb: \"\", parts: [{parts}], wires: []), oversample: 1)))");
            load(&nested(2, 1).replace("nodes: []", &format!("nodes: [{circuit}]")))
        };
        assert_eq!(of(100).map(|p| p.nodes.len()), Ok(1));
        assert!(of(5_000).unwrap_err().contains("circuit is too large"));
    }

    #[test]
    fn other_versions_are_told_apart() {
        let of = |v: u32| load(&nested(1, 1).replace(&format!("version: {FORMAT_VERSION}"), &format!("version: {v}")));
        assert!(of(OLDEST).is_ok() && of(FORMAT_VERSION).is_ok());
        assert_eq!(of(FORMAT_VERSION + 1).unwrap_err(), NEWER);
        assert_eq!(of(OLDEST - 1).unwrap_err(), TOO_OLD);
    }
}
