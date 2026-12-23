//! What the editor does to a patch, on top of the engine's operations.

use std::collections::{HashMap, HashSet};

use innards_engine::{Edge, Fragment, NodeId, NodeKind, ParamSpec, Patch, Port, Prim, Section, View};

use crate::parts::nodeface::docks;

/// Write down where nodes are drawn, so that automatic places stay put once
/// something is edited. Docked constants stay without a place.
pub fn settle(p: &mut Patch, places: &HashMap<NodeId, [f32; 2]>) {
    for n in p.nodes.iter_mut().filter(|n| n.pos.is_none()) {
        n.pos = places.get(&n.id).copied();
    }
}

/// Constants that belonged to an input and lost it.
pub fn sweep(p: &mut Patch) {
    let used: HashSet<NodeId> = p.edges.iter().map(|e| e.from.node).collect();
    p.nodes.retain(|n| n.pos.is_some() || used.contains(&n.id) || !matches!(n.kind, NodeKind::Prim(Prim::Const(_))));
}

/// `ids` with the constants docked to them, without the patch's own
/// inputs and outputs.
pub fn with_docked(p: &Patch, ids: &HashSet<NodeId>) -> Vec<NodeId> {
    let docked = docks(p);
    let inside = |n: &NodeId| ids.contains(n) || docked.get(n).is_some_and(|to| ids.contains(&to.node));
    p.nodes.iter().map(|n| n.id).filter(|n| inside(n) && !p.is_boundary(*n)).collect()
}

/// Set an open input to a value of its own.
pub fn set_input(p: &mut Patch, to: Port, v: f32) {
    if let Some(e) = p.edge_into(to)
        && let Some(NodeKind::Prim(Prim::Const(c))) = p.node_mut(e.from.node).map(|n| &mut n.kind)
    {
        *c = v;
        return;
    }
    let name = p.fresh_label(&p.input_name(to));
    let id = p.add_node(name, NodeKind::Prim(Prim::Const(v)), [0.0; 2]);
    if let Some(n) = p.node_mut(id) {
        n.pos = None;
    }
    let _ = p.connect(Port { node: id, port: 0 }, to);
}

/// Back to the resting value.
pub fn clear_input(p: &mut Patch, to: Port) {
    p.disconnect(to);
    sweep(p);
}

/// Change the number of a constant node.
pub fn set_number(p: &mut Patch, id: NodeId, v: f32) {
    if let Some(NodeKind::Prim(Prim::Const(c))) = p.node_mut(id).map(|n| &mut n.kind) {
        *c = v;
    }
}

/// Another kind for a node, keeping the cables whose sockets have the same
/// name in both (or the same place, for the first one).
pub fn swap(p: &mut Patch, id: NodeId, kind: NodeKind, label: &str) {
    let Some(old) = p.node(id).cloned() else { return };
    let port = |i| Port { node: id, port: i };
    let ins: Vec<String> = (0..old.kind.num_inputs()).map(|i| p.input_name(port(i))).collect();
    let outs: Vec<String> = outputs(&old.kind);
    let (from, to): (Vec<Edge>, Vec<Edge>) =
        p.edges.iter().copied().filter(|e| e.to.node == id || e.from.node == id).partition(|e| e.to.node == id);
    p.edges.retain(|e| e.to.node != id && e.from.node != id);
    let fresh = if old.label.to_lowercase().starts_with(&kind_name(&old.kind).to_lowercase()) { Some(p.fresh_label(label)) } else { None };
    if let Some(n) = p.node_mut(id) {
        n.kind = kind.clone();
        if let Some(l) = fresh {
            n.label = l;
        }
    }
    let now: Vec<String> = (0..kind.num_inputs()).map(|i| p.input_name(port(i))).collect();
    let now_out = outputs(&kind);
    // "left" of one chip is "in" of another.
    let alike = |a: &str, b: &str| a == b || (matches!(a, "in" | "left" | "l") && matches!(b, "in" | "left" | "l"))
        || (matches!(a, "cutoff" | "freq" | "centre") && matches!(b, "cutoff" | "freq" | "centre"));
    for e in from {
        if let Some(i) = ins.get(e.to.port).and_then(|n| now.iter().position(|m| alike(n, m))) {
            let _ = p.connect(e.from, port(i));
        }
    }
    for e in to {
        let same = outs.get(e.from.port).and_then(|n| now_out.iter().position(|m| m == n));
        let i = same.unwrap_or(e.from.port.min(now_out.len().saturating_sub(1)));
        if !now_out.is_empty() {
            let _ = p.connect(port(i), e.to);
        }
    }
    sweep(p);
}

fn kind_name(k: &NodeKind) -> String {
    match k {
        NodeKind::Prim(p) => p.name(),
        NodeKind::Sub(p) => p.name.clone(),
        _ => "\0".into(),
    }
}

pub fn outputs(k: &NodeKind) -> Vec<String> {
    match k {
        NodeKind::Prim(p) => p.output_names(),
        NodeKind::Sub(p) => p.outputs.clone(),
        NodeKind::Input(_) => vec!["out".into()],
        NodeKind::Output(_) => vec![],
    }
}

/// Every name of a knob anywhere in a device.
pub fn knob_names(p: &Patch, into: &mut HashSet<String>) {
    for n in &p.nodes {
        match &n.kind {
            NodeKind::Prim(Prim::Param(s)) => {
                into.insert(s.name.clone());
            }
            NodeKind::Sub(s) => knob_names(s, into),
            _ => {}
        }
    }
}

/// Feed an input from a new knob.
pub fn add_knob(p: &mut Patch, to: Port, spec: ParamSpec, at: [f32; 2]) -> NodeId {
    let id = p.add_node(spec.name.clone(), NodeKind::Prim(Prim::Param(spec)), at);
    let _ = p.connect(Port { node: id, port: 0 }, to);
    sweep(p);
    id
}

/// Put a knob on the faceplate, in the section of that title.
pub fn show_on_front(root: &mut Patch, knob: &str, section: &str) {
    match root.meta.sections.iter_mut().find(|s| s.title == section) {
        Some(s) if s.params.iter().any(|p| p == knob) => {}
        Some(s) => s.params.push(knob.into()),
        None => root.meta.sections.push(Section { title: section.into(), view: View::Knobs, params: vec![knob.into()], source: None }),
    }
}

pub fn hide_from_front(root: &mut Patch, knob: &str) {
    for s in &mut root.meta.sections {
        s.params.retain(|p| p != knob);
    }
    root.meta.sections.retain(|s| !s.params.is_empty() || s.source.is_some());
}

/// Turn a knob into the number it has now.
pub fn knob_to_number(p: &mut Patch, id: NodeId, v: f32) {
    if let Some(n) = p.node_mut(id)
        && matches!(n.kind, NodeKind::Prim(Prim::Param(_)))
    {
        n.kind = NodeKind::Prim(Prim::Const(v));
    }
}

/// Change a knob's spec wherever that name is used.
pub fn respec(p: &mut Patch, name: &str, new: &ParamSpec) {
    for n in &mut p.nodes {
        match &mut n.kind {
            NodeKind::Prim(Prim::Param(s)) if s.name == name => {
                *s = new.clone();
                if n.label == name {
                    n.label = new.name.clone();
                }
            }
            NodeKind::Sub(s) => {
                let mut names = HashSet::new();
                knob_names(s, &mut names);
                if names.contains(name) {
                    respec(std::sync::Arc::make_mut(s), name, new);
                }
            }
            _ => {}
        }
    }
    for s in &mut p.meta.sections {
        for q in s.params.iter_mut().filter(|q| *q == name) {
            *q = new.name.clone();
        }
    }
}

/// Insert a node of `kind` into a cable.
pub fn insert(p: &mut Patch, e: Edge, label: &str, kind: NodeKind, at: [f32; 2]) -> NodeId {
    let label = p.fresh_label(label);
    let id = p.add_node(label, kind, at);
    let _ = p.splice(id, e);
    id
}

/// The size of a fragment: its top left corner.
pub fn corner(f: &Fragment) -> [f32; 2] {
    let at = f.nodes.iter().filter_map(|n| n.pos);
    at.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1])]).unwrap_or_default()
}

/// All cables before and after one, following the signal.
pub fn path_of(p: &Patch, start: Edge) -> HashSet<Port> {
    let mut lit: HashSet<Port> = [start.to].into();
    let mut up = vec![start.from.node];
    let mut down = vec![start.to.node];
    let mut seen: HashSet<(NodeId, bool)> = HashSet::new();
    while let Some(n) = up.pop() {
        if seen.insert((n, true)) {
            for e in p.edges.iter().filter(|e| e.to.node == n) {
                lit.insert(e.to);
                up.push(e.from.node);
            }
        }
    }
    while let Some(n) = down.pop() {
        if seen.insert((n, false)) {
            for e in p.edges.iter().filter(|e| e.from.node == n) {
                lit.insert(e.to);
                down.push(e.to.node);
            }
        }
    }
    lit
}
