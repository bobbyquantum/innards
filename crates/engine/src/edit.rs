//! Rewiring operations behind the patch editor. All of them keep a patch
//! structurally valid (ports exist, one cable per input); whether it makes
//! sense is for the compiler to say.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::graph::{Edge, Node, NodeId, NodeKind, Patch, Port};
use crate::prim::Prim;

/// Nodes with the cables between them, for copy and paste.
#[derive(Clone, Debug, Default)]
pub struct Fragment {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// Whose work it is, for whoever takes it to another device.
    pub from: Vec<crate::graph::Origin>,
}

fn port(node: NodeId, port: usize) -> Port {
    Port { node, port }
}

impl Patch {
    pub fn is_boundary(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| matches!(n.kind, NodeKind::Input(_) | NodeKind::Output(_)))
    }

    /// Remove nodes, joining the cables of a signal that ran through one (so
    /// removing an effect from a chain keeps the chain). The pitch that drove
    /// an oscillator doesn't take its place. Boundary nodes stay.
    pub fn remove_healing(&mut self, ids: &[NodeId]) {
        for &id in ids.iter().filter(|id| !self.is_boundary(**id)).collect::<Vec<_>>() {
            let Some(kind) = self.node(id).map(|n| n.kind.clone()) else { continue };
            for out in 0..kind.num_outputs() {
                let from = kind.heals(out).and_then(|i| self.edge_into(port(id, i))).map(|e| e.from);
                let Some(from) = from.filter(|p| p.node != id) else { continue };
                for e in self.edges.iter_mut().filter(|e| e.from == port(id, out) && e.to.node != id) {
                    e.from = from;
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
            from: Vec::new(),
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
            self.nodes.push(Node { id, label, kind: n.kind.clone(), pos, off: n.off });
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
        // Whoever's work this is, it stays that when it leaves as a part.
        inner.meta.from = self.meta.from.clone();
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
        self.nodes.push(Node { id: gid, label, kind: NodeKind::Sub(Arc::new(inner)), pos: Some(center), off: false });
        self.edges = outside;
        Some(gid)
    }

    /// Replace a sub-patch by its contents. Returns the ids of the nodes
    /// that came out. A switched-off one stays as it is: its parts would sound
    /// again, or, switched off one by one, not pass on the same.
    pub fn dissolve(&mut self, id: NodeId) -> Vec<NodeId> {
        let Some(NodeKind::Sub(inner)) = self.node(id).filter(|n| !n.off).map(|n| n.kind.clone()) else {
            return Vec::new();
        };
        let at = self.node(id).and_then(|n| n.pos).unwrap_or_default();
        let ids: Vec<NodeId> = inner.nodes.iter().filter(|n| !inner.is_boundary(n.id)).map(|n| n.id).collect();
        let frag = inner.copy(&ids);
        let placed: Vec<[f32; 2]> = frag.nodes.iter().filter_map(|n| n.pos).collect();
        let k = placed.len().max(1) as f32;
        let mean = |c: usize| placed.iter().map(|p| p[c]).sum::<f32>() / k;
        let mut new = self.paste(&frag, [at[0] - mean(0), at[1] - mean(1)]);
        let map: HashMap<NodeId, NodeId> = frag.nodes.iter().map(|n| n.id).zip(new.iter().copied()).collect();

        // What drives an inner input port or output, following wires that
        // run straight from an input to an output.
        let source = |p: Port| -> Option<Port> {
            match inner.node(p.node)?.kind {
                NodeKind::Input(i) => self.edge_into(port(id, i)).map(|e| e.from),
                _ => Some(port(*map.get(&p.node)?, p.port)),
            }
        };
        // An open input of a sub-patch is silent, and so is an output that
        // nothing drives, but a socket of a part may take something else for
        // granted, such as the 1 of an open multiplier.
        let (mut add, mut silent) = (Vec::new(), Vec::new());
        for (o, _) in inner.outputs.iter().enumerate() {
            let driven = |e: &Edge| matches!(inner.node(e.to.node).map(|n| &n.kind), Some(NodeKind::Output(i)) if *i == o);
            if !inner.edges.iter().any(driven) {
                silent.extend(self.edges.iter().filter(|x| x.from == port(id, o)).map(|x| x.to));
            }
        }
        for e in &inner.edges {
            let Some(from) = source(e.from) else {
                match inner.node(e.to.node).map(|n| &n.kind) {
                    Some(NodeKind::Output(o)) => {
                        silent.extend(self.edges.iter().filter(|x| x.from == port(id, *o)).map(|x| x.to));
                    }
                    _ => silent.extend(map.get(&e.to.node).map(|n| port(*n, e.to.port))),
                }
                continue;
            };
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
        // Whose work was in it is in this one now.
        for o in &inner.meta.from {
            if !self.meta.from.contains(o) {
                self.meta.from.push(o.clone());
            }
        }
        self.remove_node(id);
        silent.retain(|p| {
            matches!(self.node(p.node).map(|n| &n.kind), Some(NodeKind::Prim(x)) if x.input_default(p.port) != 0.0)
        });
        if !silent.is_empty() {
            let left = new.iter().filter_map(|n| self.node(*n)?.pos).map(|p| p[0]).fold(at[0], f32::min);
            let zero = self.add_node(self.fresh_label("0"), NodeKind::Prim(Prim::Const(0.0)), [left - 160.0, at[1]]);
            add.extend(silent.into_iter().map(|to| Edge { from: port(zero, 0), to }));
            new.push(zero);
        }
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

/// A version of `root` whose outputs carry what comes out of `port`, found
/// in the sub-patch at `path`: for listening inside a device. `poly` tells
/// whether voices have to be summed first.
pub fn listen_at(root: &Arc<Patch>, path: &[NodeId], at: Port, poly: bool) -> Option<Arc<Patch>> {
    let mut top = Patch::clone(root);
    let mut from = at;
    if let Some((first, rest)) = path.split_first() {
        let NodeKind::Sub(inner) = &mut top.node_mut(*first)?.kind else { return None };
        *inner = tap(inner, rest, at)?;
        from = port(*first, inner.outputs.len() - 1);
    }
    top.node(from.node)?;
    if poly {
        let sum = top.add_node("listen sum".into(), NodeKind::Prim(Prim::VoiceSum), [0.0; 2]);
        top.connect(from, port(sum, 0)).ok()?;
        from = port(sum, 0);
    }
    // Control signals can be thousands: keep them from hurting anyone.
    let safe = top.add_node("listen clamp".into(), NodeKind::Prim(Prim::Clamp), [0.0; 2]);
    let low = top.add_node("listen low".into(), NodeKind::Prim(Prim::Const(-1.0)), [0.0; 2]);
    let soft = top.add_node("listen level".into(), NodeKind::Prim(Prim::Mul), [0.0; 2]);
    let level = top.add_node("listen half".into(), NodeKind::Prim(Prim::Const(0.5)), [0.0; 2]);
    top.connect(from, port(safe, 0)).ok()?;
    top.connect(port(low, 0), port(safe, 1)).ok()?;
    top.connect(port(safe, 0), port(soft, 0)).ok()?;
    top.connect(port(level, 0), port(soft, 1)).ok()?;
    let outs: Vec<NodeId> =
        top.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Output(_))).map(|n| n.id).collect();
    for o in outs {
        top.connect(port(soft, 0), port(o, 0)).ok()?;
    }
    Some(Arc::new(top))
}

/// `p` with one more output, carrying `at` from the sub-patch at `path`.
fn tap(p: &Arc<Patch>, path: &[NodeId], at: Port) -> Option<Arc<Patch>> {
    let mut p = Patch::clone(p);
    let mut from = at;
    if let Some((first, rest)) = path.split_first() {
        let NodeKind::Sub(inner) = &mut p.node_mut(*first)?.kind else { return None };
        *inner = tap(inner, rest, at)?;
        from = port(*first, inner.outputs.len() - 1);
    }
    let out = p.add_output("listen", [0.0; 2]);
    p.connect(from, port(out, 0)).ok()?;
    Some(Arc::new(p))
}
