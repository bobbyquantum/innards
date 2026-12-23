//! Rewiring operations behind the patch editor. All of them keep a patch
//! structurally valid (ports exist, one cable per input); whether it makes
//! sense is for the compiler to say.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::graph::{Edge, Node, NodeId, NodeKind, Patch, Port};

/// Nodes with the cables between them, for copy and paste.
#[derive(Clone, Debug, Default)]
pub struct Fragment {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

fn port(node: NodeId, port: usize) -> Port {
    Port { node, port }
}

impl Patch {
    pub fn is_boundary(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| matches!(n.kind, NodeKind::Input(_) | NodeKind::Output(_)))
    }

    /// Remove nodes, joining the cables that ran through a node with a
    /// first input and a first output (so removing an effect from a chain
    /// keeps the chain). Boundary nodes stay.
    pub fn remove_healing(&mut self, ids: &[NodeId]) {
        for &id in ids.iter().filter(|id| !self.is_boundary(**id)).collect::<Vec<_>>() {
            let through = self.edge_into(port(id, 0)).filter(|e| e.from.node != id);
            if let Some(src) = through {
                for e in self.edges.iter_mut().filter(|e| e.from == port(id, 0) && e.to.node != id) {
                    e.from = src.from;
                }
            }
            self.remove_node(id);
        }
    }

    /// Put an existing node into a cable: its first input and output take
    /// the cable's ends.
    pub fn splice(&mut self, node: NodeId, edge: Edge) -> Result<(), String> {
        self.connect(edge.from, port(node, 0))?;
        self.connect(port(node, 0), edge.to)
    }

    pub fn copy(&self, ids: &[NodeId]) -> Fragment {
        let set: HashSet<NodeId> = ids.iter().copied().filter(|i| !self.is_boundary(*i)).collect();
        Fragment {
            nodes: self.nodes.iter().filter(|n| set.contains(&n.id)).cloned().collect(),
            edges: self
                .edges
                .iter()
                .filter(|e| set.contains(&e.from.node) && set.contains(&e.to.node))
                .copied()
                .collect(),
        }
    }

    /// Insert copies, moved by `by`. Returns the new ids.
    pub fn paste(&mut self, f: &Fragment, by: [f32; 2]) -> Vec<NodeId> {
        let mut map = HashMap::new();
        for n in &f.nodes {
            let id = self.fresh_id();
            map.insert(n.id, id);
            let pos = n.pos.map(|p| [p[0] + by[0], p[1] + by[1]]);
            let label = if matches!(n.kind, NodeKind::Prim(crate::Prim::Param(_))) {
                n.label.clone()
            } else {
                self.fresh_label(&n.label)
            };
            self.nodes.push(Node { id, label, kind: n.kind.clone(), pos });
        }
        for e in &f.edges {
            self.edges.push(Edge {
                from: port(map[&e.from.node], e.from.port),
                to: port(map[&e.to.node], e.to.port),
            });
        }
        f.nodes.iter().map(|n| map[&n.id]).collect()
    }

    /// `base`, or `base 2`, `base 3` … if taken.
    pub fn fresh_label(&self, base: &str) -> String {
        let taken = |l: &str| self.nodes.iter().any(|n| n.label == l);
        if !taken(base) {
            return base.into();
        }
        let stem = base.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
        (2..).map(|i| format!("{stem} {i}")).find(|l| !taken(l)).unwrap_or_default()
    }

    /// Add an input to this patch; returns its boundary node.
    pub fn add_input(&mut self, name: &str, pos: [f32; 2]) -> NodeId {
        let i = self.inputs.len();
        self.inputs.push(name.into());
        self.add_node(format!("in:{name}"), NodeKind::Input(i), pos)
    }

    /// Add an output to this patch; returns its boundary node.
    pub fn add_output(&mut self, name: &str, pos: [f32; 2]) -> NodeId {
        let i = self.outputs.len();
        self.outputs.push(name.into());
        self.add_node(format!("out:{name}"), NodeKind::Output(i), pos)
    }

    /// Move nodes into a new sub-patch wired exactly as before. Every
    /// distinct source from outside becomes an input, every inside output
    /// used outside becomes an output. `None` if nothing can be grouped.
    pub fn group(&mut self, ids: &[NodeId], name: &str) -> Option<NodeId> {
        let set: HashSet<NodeId> = ids.iter().copied().filter(|i| !self.is_boundary(*i)).collect();
        if set.is_empty() {
            return None;
        }
        let mut inner = Patch { name: name.into(), ..Default::default() };
        inner.nodes = self.nodes.iter().filter(|n| set.contains(&n.id)).cloned().collect();
        let place: Vec<[f32; 2]> = inner.nodes.iter().filter_map(|n| n.pos).collect();
        let n = place.len().max(1) as f32;
        let center = [place.iter().map(|p| p[0]).sum::<f32>() / n, place.iter().map(|p| p[1]).sum::<f32>() / n];
        let left = place.iter().map(|p| p[0]).fold(f32::MAX, f32::min).min(center[0]);
        let right = place.iter().map(|p| p[0]).fold(f32::MIN, f32::max).max(center[0]);

        let mut sources: Vec<Port> = Vec::new();
        let mut results: Vec<Port> = Vec::new();
        let mut outside: Vec<Edge> = Vec::new();
        let gid = self.fresh_id();
        for e in &self.edges {
            match (set.contains(&e.from.node), set.contains(&e.to.node)) {
                (true, true) => inner.edges.push(*e),
                (false, true) => {
                    let i = index_of(&mut sources, e.from);
                    if i == inner.inputs.len() {
                        let name = unique(&inner.inputs, &self.input_name(e.to));
                        inner.add_input(&name, [left - 220.0, center[1] + i as f32 * 60.0]);
                        outside.push(Edge { from: e.from, to: port(gid, i) });
                    }
                    let b = boundary(&inner, NodeKind::Input(i))?;
                    inner.edges.push(Edge { from: port(b, 0), to: e.to });
                }
                (true, false) => {
                    let i = index_of(&mut results, e.from);
                    if i == inner.outputs.len() {
                        let name = unique(&inner.outputs, &self.output_name(e.from));
                        let b = inner.add_output(&name, [right + 220.0, center[1] + i as f32 * 60.0]);
                        inner.edges.push(Edge { from: e.from, to: port(b, 0) });
                    }
                    outside.push(Edge { from: port(gid, i), to: e.to });
                }
                (false, false) => outside.push(*e),
            }
        }
        let label = self.fresh_label(name);
        self.nodes.retain(|n| !set.contains(&n.id));
        self.nodes.push(Node { id: gid, label, kind: NodeKind::Sub(Arc::new(inner)), pos: Some(center) });
        self.edges = outside;
        Some(gid)
    }

    /// Replace a sub-patch by its contents. Returns the ids of the nodes
    /// that came out.
    pub fn dissolve(&mut self, id: NodeId) -> Vec<NodeId> {
        let Some(NodeKind::Sub(inner)) = self.node(id).map(|n| n.kind.clone()) else { return Vec::new() };
        let at = self.node(id).and_then(|n| n.pos).unwrap_or_default();
        let ids: Vec<NodeId> = inner.nodes.iter().filter(|n| !inner.is_boundary(n.id)).map(|n| n.id).collect();
        let frag = inner.copy(&ids);
        let placed: Vec<[f32; 2]> = frag.nodes.iter().filter_map(|n| n.pos).collect();
        let k = placed.len().max(1) as f32;
        let mean = |c: usize| placed.iter().map(|p| p[c]).sum::<f32>() / k;
        let new = self.paste(&frag, [at[0] - mean(0), at[1] - mean(1)]);
        let map: HashMap<NodeId, NodeId> = frag.nodes.iter().map(|n| n.id).zip(new.iter().copied()).collect();

        // What drives an inner input port or output, following wires that
        // run straight from an input to an output.
        let source = |p: Port| -> Option<Port> {
            match inner.node(p.node)?.kind {
                NodeKind::Input(i) => self.edge_into(port(id, i)).map(|e| e.from),
                _ => Some(port(*map.get(&p.node)?, p.port)),
            }
        };
        let mut add = Vec::new();
        for e in &inner.edges {
            let Some(from) = source(e.from) else { continue };
            match inner.node(e.to.node).map(|n| &n.kind) {
                Some(NodeKind::Output(o)) => {
                    let users = self.edges.iter().filter(|x| x.from == port(id, *o));
                    add.extend(users.map(|x| Edge { from, to: x.to }));
                }
                Some(_) if inner.node(e.from.node).is_some_and(|n| matches!(n.kind, NodeKind::Input(_))) => {
                    add.push(Edge { from, to: port(map[&e.to.node], e.to.port) });
                }
                _ => {}
            }
        }
        self.remove_node(id);
        // A sub-patch wired to itself leaves cables from the removed node.
        add.retain(|e| self.node(e.from.node).is_some() && self.node(e.to.node).is_some());
        self.edges.extend(add);
        new
    }

    /// Display name of an input port.
    pub fn input_name(&self, p: Port) -> String {
        match self.node(p.node).map(|n| &n.kind) {
            Some(NodeKind::Prim(x)) => x.input_names().get(p.port).cloned().unwrap_or_default(),
            Some(NodeKind::Sub(s)) => s.inputs.get(p.port).cloned().unwrap_or_default(),
            Some(NodeKind::Output(i)) => self.outputs.get(*i).cloned().unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Display name of an output port.
    pub fn output_name(&self, p: Port) -> String {
        match self.node(p.node).map(|n| (&n.kind, &n.label)) {
            Some((NodeKind::Prim(x), label)) => {
                let names = x.output_names();
                if names.len() > 1 { names.get(p.port).cloned().unwrap_or_default() } else { label.clone() }
            }
            Some((NodeKind::Sub(s), _)) => s.outputs.get(p.port).cloned().unwrap_or_default(),
            Some((NodeKind::Input(i), _)) => self.inputs.get(*i).cloned().unwrap_or_default(),
            _ => String::new(),
        }
    }
}

fn boundary(p: &Patch, kind: NodeKind) -> Option<NodeId> {
    p.nodes
        .iter()
        .find(|n| match (&n.kind, &kind) {
            (NodeKind::Input(a), NodeKind::Input(b)) | (NodeKind::Output(a), NodeKind::Output(b)) => a == b,
            _ => false,
        })
        .map(|n| n.id)
}

fn index_of(list: &mut Vec<Port>, p: Port) -> usize {
    list.iter().position(|q| *q == p).unwrap_or_else(|| {
        list.push(p);
        list.len() - 1
    })
}

fn unique(taken: &[String], base: &str) -> String {
    let base = if base.is_empty() { "signal" } else { base };
    if !taken.iter().any(|t| t == base) {
        return base.into();
    }
    (2..).map(|i| format!("{base} {i}")).find(|n| !taken.contains(n)).unwrap_or_default()
}
