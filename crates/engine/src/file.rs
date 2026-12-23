//! Patch files (RON).
//!
//! Every distinct device definition is stored once, by name; instances refer
//! to it. Shared definitions stay shared on load, so copy-on-write editing
//! keeps working after a round trip.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::graph::{Edge, Meta, Node, NodeId, NodeKind, Patch, Port};
use crate::prim::Prim;

pub const FORMAT_VERSION: u32 = 2;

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
    let file: PatchFile = ron::from_str(text).map_err(|e| format!("its file is damaged in line {}", e.span.start.line))?;
    if file.version != FORMAT_VERSION {
        return Err("it was made with another version of innards".into());
    }
    LibraryReader::new(&file.devices).get(&file.root)
}

/// Rebuilds devices from stored definitions, sharing what was shared.
pub struct LibraryReader<'a> {
    defs: &'a BTreeMap<String, DeviceDef>,
    cache: HashMap<String, Arc<Patch>>,
    stack: Vec<String>,
}

impl<'a> LibraryReader<'a> {
    pub fn new(defs: &'a BTreeMap<String, DeviceDef>) -> Self {
        Self {
            defs,
            cache: HashMap::new(),
            stack: Vec::new(),
        }
    }

    pub fn get(&mut self, key: &str) -> Result<Arc<Patch>, String> {
        if let Some(p) = self.cache.get(key) {
            return Ok(p.clone());
        }
        if self.stack.iter().any(|k| k == key) {
            return Err(format!("device `{key}` contains itself"));
        }
        let def = self
            .defs
            .get(key)
            .ok_or_else(|| format!("missing device `{key}`"))?;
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
        self.cache.insert(key.to_string(), patch.clone());
        Ok(patch)
    }
}
