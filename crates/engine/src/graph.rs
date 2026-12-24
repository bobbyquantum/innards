//! The editable, hierarchical patch model.
//!
//! This is what a UI edits and what gets saved. It is never run directly:
//! it gets flattened and compiled into a [`crate::Program`].

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::prim::Prim;
use crate::voices::VoiceMode;

/// Stable identity of a node within its patch.
///
/// Stability matters: compiled state (oscillator phase, filter memory) is
/// keyed by the *path* of IDs from the root, so editing a patch and
/// recompiling keeps the state of every node that still exists.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct NodeId(pub u64);

#[derive(Clone, Debug)]
pub enum NodeKind {
    Prim(Prim),
    /// An instance of another patch (a "device" or macro).
    Sub(Arc<Patch>),
    /// Boundary node: exposes the enclosing patch's input `n` inside it.
    Input(usize),
    /// Boundary node: whatever is wired into it becomes the patch's output `n`.
    Output(usize),
}

impl NodeKind {
    pub fn num_inputs(&self) -> usize {
        match self {
            NodeKind::Prim(p) => p.arity(),
            NodeKind::Sub(p) => p.inputs.len(),
            NodeKind::Input(_) => 0,
            NodeKind::Output(_) => 1,
        }
    }

    pub fn num_outputs(&self) -> usize {
        match self {
            NodeKind::Prim(p) => p.num_outputs(),
            NodeKind::Sub(p) => p.outputs.len(),
            NodeKind::Input(_) => 1,
            NodeKind::Output(_) => 0,
        }
    }

    /// The input that a switched-off node passes on to output `port`:
    /// the one of the same name, or the first one of whatever changes a
    /// signal. Sound sources have none and fall silent.
    pub fn through(&self, port: usize) -> Option<usize> {
        let (ins, outs) = match self {
            NodeKind::Prim(p) => (p.input_names(), p.output_names()),
            NodeKind::Sub(p) => (p.inputs.clone(), p.outputs.clone()),
            _ => return None,
        };
        if let Some(i) = ins.iter().position(|n| Some(n) == outs.get(port)) {
            return Some(i);
        }
        let source = matches!(self, NodeKind::Prim(Prim::Kernel(k)) if k.def().is_none_or(|d| {
            matches!(d.group, "oscillator" | "physical" | "sampler" | "voice")
        }));
        let sound = |n: &str| ["in", "left", "right", "l", "r"].contains(&n);
        let first = match self {
            NodeKind::Sub(_) => ins.iter().position(|n| sound(n)),
            _ => Some(0),
        };
        first.filter(|_| !source && !ins.is_empty())
    }

    /// The input whose cable goes on in place of output `port` when the node
    /// is removed: where a signal runs through. Not where something else is
    /// made of the input, as a tone of a pitch or a level of a sound.
    pub(crate) fn heals(&self, port: usize) -> Option<usize> {
        let i = self.through(port)?;
        let (ins, outs) = match self {
            NodeKind::Prim(Prim::Select | Prim::Gt) => return None,
            NodeKind::Prim(p @ (Prim::Kernel(_) | Prim::Circuit { .. })) => (p.input_names(), p.output_names()),
            NodeKind::Sub(p) => (p.inputs.clone(), p.outputs.clone()),
            _ => return Some(i),
        };
        let (from, to) = (ins.get(i)?.as_str(), outs.get(port)?.as_str());
        let made = matches!(to, "env" | "note" | "hz" | "gate" | "trig");
        // Of several others, such as the bands of a filter, one goes on:
        // together they would be louder than what went in.
        let one = port == 0 || matches!(to, "right" | "r");
        let signal = match self {
            NodeKind::Prim(Prim::Kernel(_)) => matches!(from, "in" | "left" | "right" | "note" | "voice" | "a left"),
            _ => true,
        };
        (signal && (from == to || one && !made && from != "note")).then_some(i)
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub id: NodeId,
    pub label: String,
    pub kind: NodeKind,
    /// Position in the editor, if it has been placed.
    pub pos: Option<[f32; 2]>,
    /// Switched off: takes no part in the sound. See [`NodeKind::through`].
    pub off: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Port {
    pub node: NodeId,
    pub port: usize,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub from: Port,
    pub to: Port,
}

/// What a faceplate section shows above its knobs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum View {
    #[default]
    Knobs,
    /// Four params: attack, decay, sustain, release.
    Envelope,
    /// Params: cutoff, resonance (then anything else).
    Filter,
    /// Oscilloscope of the node named by `source`.
    Scope,
    Spectrum,
    /// EQ curve; `source` is the eq kernel.
    Eq,
    /// Gain reduction meter/curve; `source` is the dynamics kernel.
    Reduction,
    /// Pitch trace; `source` is a pitch kernel.
    Pitch,
    /// Waveform of the sample used by `source`.
    Sample,
    /// Drum pads for the zones of `source`.
    Pads,
    Grains,
    /// Bars from the points of `source`.
    Steps,
    /// Band levels (vocoder).
    Bands,
    /// Schematic of the circuit `source`, live.
    Circuit,
    /// Decaying space, drawn from size/decay params.
    Space,
    /// Phoneme/mouth display of the singer.
    Voice,
    /// Large choice selector for the first param.
    Selector,
}

/// A titled group of controls on a device's faceplate.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub title: String,
    #[serde(default)]
    pub view: View,
    /// Parameter names, in order.
    #[serde(default)]
    pub params: Vec<String>,
    /// Node path below the device root, labels joined by `/`
    /// (`"voice/osc"`), for views that look at a node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// Presentation and hints. Doesn't affect sound, except `voice` which is
/// the voice mode a new instance starts with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    /// `"synth"`, `"bass"`, `"keys"`, `"drums"`, `"sampler"`, `"voice"`,
    /// `"circuit"` … or for effects `"eq"`, `"dynamics"`, `"space"` …
    pub category: String,
    /// One sentence: what it is good for.
    pub blurb: String,
    /// 0..1, see the design doc.
    pub hue: f32,
    pub sections: Vec<Section>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<VoiceMode>,
    /// Whose work is in it, if they kept a say in what becomes of it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<Origin>,
}

/// Somebody's work that something is made of. It stays with it wherever it
/// goes, as some licences ask for.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(default)]
pub struct Origin {
    /// What it was, and by whom.
    pub work: String,
    /// It may be passed on by everybody who names it and does so in the same
    /// way, under CC BY-SA 4.0. Otherwise its maker wants to be asked.
    pub alike: bool,
    /// What it is based on itself, or the maker's own terms.
    pub words: String,
}

#[derive(Clone, Debug, Default)]
pub struct Patch {
    pub name: String,
    pub meta: Meta,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

impl Patch {
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// An id not used by any node (never collides with name-derived ids,
    /// which have the top bit set).
    pub fn fresh_id(&self) -> NodeId {
        NodeId(
            self.nodes
                .iter()
                .map(|n| n.id.0)
                .filter(|&i| i < 1 << 63)
                .max()
                .map_or(0, |m| m + 1),
        )
    }

    pub fn add_node(&mut self, label: String, kind: NodeKind, pos: [f32; 2]) -> NodeId {
        let id = self.fresh_id();
        self.nodes.push(Node {
            id,
            label,
            kind,
            pos: Some(pos),
            off: false,
        });
        id
    }

    /// Remove a node and every cable touching it.
    pub fn remove_node(&mut self, id: NodeId) -> bool {
        let before = self.nodes.len();
        self.nodes.retain(|n| n.id != id);
        self.edges.retain(|e| e.from.node != id && e.to.node != id);
        self.nodes.len() != before
    }

    pub fn edge_into(&self, to: Port) -> Option<Edge> {
        self.edges.iter().copied().find(|e| e.to == to)
    }

    /// Connect `from` → `to`, replacing whatever was plugged into `to`.
    pub fn connect(&mut self, from: Port, to: Port) -> Result<(), String> {
        let src = self.node(from.node).ok_or("no such source node")?;
        let dst = self.node(to.node).ok_or("no such destination node")?;
        if from.port >= src.kind.num_outputs() {
            return Err("no such output port".into());
        }
        if to.port >= dst.kind.num_inputs() {
            return Err("no such input port".into());
        }
        self.edges.retain(|e| e.to != to);
        self.edges.push(Edge { from, to });
        Ok(())
    }

    pub fn disconnect(&mut self, to: Port) -> Option<Edge> {
        let e = self.edge_into(to)?;
        self.edges.retain(|x| x.to != to);
        Some(e)
    }

    /// Pretty-print the hierarchy (devices inside devices).
    pub fn tree(&self) -> String {
        let mut s = String::new();
        self.tree_into(&mut s, 0);
        s
    }

    fn tree_into(&self, s: &mut String, depth: usize) {
        use std::fmt::Write;
        let prims = self
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, NodeKind::Prim(_)))
            .count();
        let _ = writeln!(
            s,
            "{}{} ({} in, {} out, {} primitives)",
            "  ".repeat(depth),
            self.name,
            self.inputs.len(),
            self.outputs.len(),
            prims
        );
        for n in &self.nodes {
            if let NodeKind::Sub(p) = &n.kind {
                let _ = write!(s, "{}[{}] ", "  ".repeat(depth + 1), n.label);
                p.tree_into(s, depth + 1);
            }
        }
    }
}

/// The patch at `path` (a chain of sub-patch node ids from the root).
pub fn patch_at<'a>(root: &'a Patch, path: &[NodeId]) -> Option<&'a Patch> {
    let mut cur = root;
    for id in path {
        match &cur.node(*id)?.kind {
            NodeKind::Sub(p) => cur = p,
            _ => return None,
        }
    }
    Some(cur)
}

/// Copy-on-write access to the patch at `path`. Shared definitions along
/// the path are cloned, so an edit only affects this one instance — the
/// "open up this particular synth and rewire it" semantics.
pub fn patch_at_mut<'a>(root: &'a mut Arc<Patch>, path: &[NodeId]) -> Option<&'a mut Patch> {
    let mut cur: &mut Patch = Arc::make_mut(root);
    for id in path {
        let node = cur.nodes.iter_mut().find(|n| n.id == *id)?;
        match &mut node.kind {
            NodeKind::Sub(p) => cur = Arc::make_mut(p),
            _ => return None,
        }
    }
    Some(cur)
}

/// Stable key of the patch level at `path` (matches the flattener).
pub fn level_key(path: &[NodeId]) -> u64 {
    path.iter().fold(0, |k, id| path_key(k, *id))
}

/// Stable key of node `id` within the level whose key is `level`.
pub fn node_key(level: u64, id: NodeId) -> u64 {
    path_key(level, id)
}

// ---- hashing helpers for stable keys ----------------------------------

pub(crate) fn hash_str(s: &str) -> u64 {
    // FNV-1a
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Combine a parent path key with a child node id.
pub(crate) fn path_key(parent: u64, id: NodeId) -> u64 {
    splitmix(parent ^ splitmix(id.0))
}

/// Resolve a label path like `"voice/osc"` to the enclosing level's id path
/// and the node itself.
pub fn find_by_labels(root: &Patch, path: &str) -> Option<(Vec<NodeId>, NodeId)> {
    let mut ids = Vec::new();
    let mut cur = root;
    let mut parts = path.split('/').peekable();
    while let Some(label) = parts.next() {
        let n = cur.nodes.iter().find(|n| n.label == label)?;
        if parts.peek().is_none() {
            return Some((ids, n.id));
        }
        match &n.kind {
            NodeKind::Sub(p) => cur = p,
            _ => return None,
        }
        ids.push(n.id);
    }
    None
}
