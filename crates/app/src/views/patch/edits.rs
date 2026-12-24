//! What the editor does to a patch, on top of the engine's operations.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use innards_devices::blocks;
use innards_engine::graph::Origin;
use innards_engine::{Edge, Fragment, NodeId, NodeKind, ParamSpec, Patch, Port, Prim, Section, View, patch_at};

use crate::parts::nodeface::docks;
use crate::parts::plate::anatomy;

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
/// name in both (or the same place, for the first one). Returns the parts
/// that some of the cables needed, and which cables those were.
pub fn swap(p: &mut Patch, id: NodeId, kind: NodeKind, label: &str) -> Vec<(NodeId, Edge)> {
    let mut new = Vec::new();
    let Some(old) = p.node(id).cloned() else { return new };
    let port = |i| Port { node: id, port: i };
    let names = |p: &Patch, n: usize| (0..n).map(|i| p.input_name(port(i)).to_lowercase()).collect::<Vec<_>>();
    let tops = |p: &Patch, n: usize| (0..n).map(|i| crate::parts::nodeface::input_facts(p, port(i)).map_or(1.0, |f| f.0.max)).collect::<Vec<f32>>();
    let (ins, reach) = (names(p, old.kind.num_inputs()), tops(p, old.kind.num_inputs()));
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
    let (now, limit) = (names(p, kind.num_inputs()), tops(p, kind.num_inputs()));
    let now_out = outputs(&kind);
    // "left" of one chip is "in" of another.
    let alike = |a: &str, b: &str| a == b || (matches!(a, "in" | "left" | "l") && matches!(b, "in" | "left" | "l"))
        || (matches!(a, "cutoff" | "freq" | "centre") && matches!(b, "cutoff" | "freq" | "centre"));
    for e in from {
        let Some(i) = ins.get(e.to.port).and_then(|n| now.iter().position(|m| alike(n, m))) else { continue };
        // Hertz on one side, a dial from 0 to 1 on the other.
        let block = match (reach[e.to.port] > 1000.0, limit[i] > 1000.0) {
            (true, false) if limit[i] <= 1.0 => Some(blocks::TO_DIAL),
            (false, true) if reach[e.to.port] <= 1.0 => Some(blocks::FROM_DIAL),
            _ => None,
        };
        let value = p.node(e.from.node).and_then(|n| match n.kind {
            NodeKind::Prim(Prim::Const(v)) => Some(v),
            _ => None,
        });
        match (block, value) {
            (None, _) => {
                let _ = p.connect(e.from, port(i));
            }
            (Some(b), Some(v)) => set_input(p, port(i), if b == blocks::TO_DIAL { blocks::to_dial(v) } else { blocks::from_dial(v) }),
            (Some(b), None) => {
                let _ = p.connect(e.from, port(i));
                if let Some(b) = blocks::find(b) {
                    let at = p.node(id).and_then(|n| n.pos).unwrap_or_default();
                    let e = Edge { from: e.from, to: port(i) };
                    new.push((insert(p, e, &b.patch.name, NodeKind::Sub(b.patch.clone()), [at[0] - 190.0, at[1] + 40.0]), e));
                }
            }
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
    new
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

/// `s` was once the same as `this`. For a long time all groups had the same
/// name, so that alone says little; and cables from outside need the same
/// sockets.
fn is_copy(s: &Patch, this: &Patch) -> bool {
    s.name == this.name && s.inputs == this.inputs && s.outputs == this.outputs
}

/// Where a part inside `p` is on the way to the patch at `path`, if it is:
/// what is left of the way behind it.
fn on_the_way(id: NodeId, path: &[NodeId]) -> Option<&[NodeId]> {
    path.split_first().filter(|(first, _)| **first == id).map(|(_, rest)| rest)
}

/// Copies of `this`, which is at `path`, that differ from it. What it is in
/// itself isn't one of them.
pub fn unlike(p: &Patch, path: &[NodeId], this: &Patch) -> usize {
    let count = |x: &innards_engine::Node| match (&x.kind, on_the_way(x.id, path)) {
        (NodeKind::Sub(_), Some([])) => 0,
        (NodeKind::Sub(s), Some(rest)) => unlike(s, rest, this),
        (NodeKind::Sub(s), None) if is_copy(s, this) => !same(s, this) as usize,
        (NodeKind::Sub(s), None) => unlike(s, &[], this),
        _ => 0,
    };
    p.nodes.iter().map(count).sum()
}

/// Make all of them the same as `this`; tells how many weren't.
pub fn make_alike(p: &mut Arc<Patch>, path: &[NodeId], this: &Arc<Patch>) -> usize {
    let n = unlike(p, path, this);
    if n > 0 {
        for x in &mut Arc::make_mut(p).nodes {
            let NodeKind::Sub(s) = &mut x.kind else { continue };
            match on_the_way(x.id, path) {
                Some([]) => {}
                Some(rest) => _ = make_alike(s, rest, this),
                None if is_copy(s, this) => *s = this.clone(),
                None => _ = make_alike(s, &[], this),
            }
        }
    }
    n
}

/// A name for a new group in `p` that no other patch of the device has, so
/// that only its copies are called like it.
pub fn group_name(root: &Patch, p: &Patch, base: &str) -> String {
    fn names(p: &Patch, into: &mut HashSet<String>) {
        for n in &p.nodes {
            if let NodeKind::Sub(s) = &n.kind {
                into.insert(s.name.clone());
                names(s, into);
            }
        }
    }
    let mut taken: HashSet<String> = p.nodes.iter().map(|n| n.label.clone()).collect();
    names(root, &mut taken);
    let numbered = (2..).map(|i| format!("{base} {i}"));
    std::iter::once(base.to_string()).chain(numbered).find(|n| !taken.contains(n)).unwrap_or_default()
}

/// Whose work the patch at `path` is part of: what is in it says so itself.
pub fn owed(root: &Patch, path: &[NodeId]) -> Vec<Origin> {
    let mut all: Vec<Origin> = Vec::new();
    for p in (0..=path.len()).filter_map(|i| patch_at(root, &path[..i])) {
        for o in &p.meta.from {
            if !all.contains(o) {
                all.push(o.clone());
            }
        }
    }
    all
}

/// Pictures on the front find their part by its names, from the outside in.
/// Where an edit has changed the names on that way or moved the part, they
/// follow it: `moved` tells where the part at a path is now, if it is.
pub fn follow(before: &Patch, after: &mut Patch, moved: impl Fn(&[NodeId]) -> Option<Vec<NodeId>>) {
    let mut new = Vec::new();
    for (i, text) in before.meta.sections.iter().enumerate().filter_map(|(i, s)| Some((i, s.source.as_ref()?))) {
        let Some(was) = anatomy::source(before, text) else { continue };
        let Some(now) = moved(&[was.path, vec![was.node]].concat()) else { continue };
        let leads_there = |text: &str| anatomy::source(after, text).is_some_and(|s| now.split_last() == Some((&s.node, &s.path[..])));
        let labels = (0..now.len()).filter_map(|i| Some(patch_at(after, &now[..i])?.node(now[i])?.label.as_str()));
        let names = labels.collect::<Vec<_>>().join("/");
        if !leads_there(text) && leads_there(&names) {
            new.push((i, names));
        }
    }
    for (i, names) in new {
        if let Some(s) = after.meta.sections.get_mut(i) {
            s.source = Some(names);
        }
    }
}

/// The same wiring; where things stand doesn't matter.
fn same(a: &Patch, b: &Patch) -> bool {
    std::ptr::eq(a, b)
        || a.nodes.len() == b.nodes.len()
            && a.edges == b.edges
            && (a.inputs == b.inputs && a.outputs == b.outputs)
            && a.nodes.iter().zip(&b.nodes).all(|(x, y)| {
                x.id == y.id
                    && x.off == y.off
                    && match (&x.kind, &y.kind) {
                        (NodeKind::Sub(s), NodeKind::Sub(t)) => same(s, t),
                        (NodeKind::Prim(s), NodeKind::Prim(t)) => format!("{s:?}") == format!("{t:?}"),
                        (NodeKind::Input(s), NodeKind::Input(t)) | (NodeKind::Output(s), NodeKind::Output(t)) => s == t,
                        _ => false,
                    }
            })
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
