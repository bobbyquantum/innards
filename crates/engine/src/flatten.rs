//! Flattening: expand every sub-patch instance until only primitives remain.
//!
//! Sub-patch boundaries (Input/Output nodes) become plain wires. Each
//! primitive gets a stable key derived from its full path, which is what
//! lets compiled state survive recompiles.

use std::collections::HashMap;

use crate::CompileError;
use crate::graph::{NodeId, NodeKind, Patch, Port, hash_str, path_key};
use crate::prim::Prim;

const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug)]
pub struct FlatNode {
    pub key: u64,
    pub path: String,
    pub prim: Prim,
    /// `None` = unconnected (reads the primitive's default).
    pub inputs: Vec<Option<FlatRef>>,
}

/// One output of a flat node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FlatRef {
    pub node: usize,
    pub port: usize,
}

#[derive(Clone, Debug)]
pub struct Flat {
    pub nodes: Vec<FlatNode>,
    pub outputs: Vec<Option<FlatRef>>,
    /// For every output port at every level — keyed by (node key, port) —
    /// the primitive it ultimately carries. Lets the editor colour cables.
    pub sources: HashMap<(u64, usize), FlatRef>,
}

#[derive(Clone, Copy, Debug)]
enum SymRef {
    Flat(FlatRef),
    /// A sub-patch input port, filled in when the parent wires it.
    Alias(usize),
    Unconnected,
}

struct Ctx {
    nodes: Vec<(FlatNode, Vec<SymRef>)>,
    aliases: Vec<SymRef>,
    sources: Vec<((u64, usize), SymRef)>,
}

pub fn flatten(top: &Patch) -> Result<Flat, CompileError> {
    let mut ctx = Ctx {
        nodes: Vec::new(),
        aliases: Vec::new(),
        sources: Vec::new(),
    };
    // The device's own audio inputs become source nodes.
    let bindings: Vec<SymRef> = top
        .inputs
        .iter()
        .enumerate()
        .map(|(i, name)| {
            ctx.nodes.push((
                FlatNode {
                    key: hash_str("audio in") ^ i as u64,
                    path: format!("/{name}"),
                    prim: Prim::AudioIn(i),
                    inputs: Vec::new(),
                },
                Vec::new(),
            ));
            SymRef::Flat(FlatRef { node: i, port: 0 })
        })
        .collect();
    let outs = expand(&mut ctx, top, 0, "", &bindings, 0)?;

    let resolve = |aliases: &[SymRef], mut r: SymRef| -> Option<FlatRef> {
        // Follow alias chains (input wired straight to output, nested).
        for _ in 0..=aliases.len() {
            match r {
                SymRef::Flat(i) => return Some(i),
                SymRef::Unconnected => return None,
                SymRef::Alias(a) => r = aliases[a],
            }
        }
        None // alias cycle: wire loop with no node in it
    };

    let aliases = ctx.aliases;
    let nodes = ctx
        .nodes
        .into_iter()
        .map(|(mut n, syms)| {
            n.inputs = syms.into_iter().map(|s| resolve(&aliases, s)).collect();
            n
        })
        .collect();
    let outputs = outs.into_iter().map(|s| resolve(&aliases, s)).collect();
    let sources = ctx
        .sources
        .into_iter()
        .filter_map(|(k, s)| resolve(&aliases, s).map(|i| (k, i)))
        .collect();
    Ok(Flat {
        nodes,
        outputs,
        sources,
    })
}

fn expand(
    ctx: &mut Ctx,
    patch: &Patch,
    key: u64,
    path: &str,
    bindings: &[SymRef],
    depth: usize,
) -> Result<Vec<SymRef>, CompileError> {
    if depth > MAX_DEPTH {
        return Err(CompileError(format!("{path}: nesting too deep")));
    }

    let by_id: HashMap<NodeId, usize> = patch
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id, i))
        .collect();
    if by_id.len() != patch.nodes.len() {
        return Err(CompileError(format!(
            "{path}/{}: duplicate node ids",
            patch.name
        )));
    }

    // Phase 1: materialise primitives and expand sub-patches.
    enum Slot {
        Prim(usize),
        Sub { in_aliases: Vec<usize>, outs: Vec<SymRef> },
        Boundary,
    }
    let mut slots = Vec::with_capacity(patch.nodes.len());
    for node in &patch.nodes {
        let node_key = path_key(key, node.id);
        let node_path = format!("{path}/{}", node.label);
        if node.off && !patch.is_boundary(node.id) {
            let in_aliases: Vec<usize> = (0..node.kind.num_inputs())
                .map(|_| {
                    ctx.aliases.push(SymRef::Unconnected);
                    ctx.aliases.len() - 1
                })
                .collect();
            let outs: Vec<SymRef> = (0..node.kind.num_outputs())
                .map(|p| node.kind.through(p).map_or_else(|| silence(ctx), |i| SymRef::Alias(in_aliases[i])))
                .collect();
            for (p, s) in outs.iter().enumerate() {
                ctx.sources.push(((node_key, p), *s));
            }
            slots.push(Slot::Sub { in_aliases, outs });
            continue;
        }
        slots.push(match &node.kind {
            NodeKind::Prim(p) => {
                let idx = ctx.nodes.len();
                ctx.nodes.push((
                    FlatNode {
                        key: node_key,
                        path: node_path,
                        prim: p.clone(),
                        inputs: Vec::new(),
                    },
                    vec![SymRef::Unconnected; p.arity()],
                ));
                for port in 0..p.num_outputs() {
                    ctx.sources
                        .push(((node_key, port), SymRef::Flat(FlatRef { node: idx, port })));
                }
                Slot::Prim(idx)
            }
            NodeKind::Sub(child) => {
                let in_aliases: Vec<usize> = (0..child.inputs.len())
                    .map(|_| {
                        ctx.aliases.push(SymRef::Unconnected);
                        ctx.aliases.len() - 1
                    })
                    .collect();
                let child_bindings: Vec<SymRef> =
                    in_aliases.iter().map(|&a| SymRef::Alias(a)).collect();
                let outs = expand(ctx, child, node_key, &node_path, &child_bindings, depth + 1)?;
                for (p, s) in outs.iter().enumerate() {
                    ctx.sources.push(((node_key, p), *s));
                }
                Slot::Sub { in_aliases, outs }
            }
            NodeKind::Input(i) if *i >= patch.inputs.len() => {
                return Err(CompileError(format!("{node_path}: no patch input {i}")));
            }
            NodeKind::Output(i) if *i >= patch.outputs.len() => {
                return Err(CompileError(format!("{node_path}: no patch output {i}")));
            }
            NodeKind::Input(i) => {
                let b = bindings.get(*i).copied().unwrap_or(SymRef::Unconnected);
                ctx.sources.push(((node_key, 0), b));
                Slot::Boundary
            }
            NodeKind::Output(_) => Slot::Boundary,
        });
    }

    // Phase 2: wire edges.
    let mut outputs = vec![SymRef::Unconnected; patch.outputs.len()];
    let mut seen_inputs = std::collections::HashSet::new();
    for e in &patch.edges {
        let err = |msg: &str| CompileError(format!("{path}/{}: {msg} ({e:?})", patch.name));
        let (&fi, &ti) = match (by_id.get(&e.from.node), by_id.get(&e.to.node)) {
            (Some(f), Some(t)) => (f, t),
            _ => return Err(err("edge references a missing node")),
        };
        let (from, to) = (&patch.nodes[fi], &patch.nodes[ti]);
        if e.from.port >= from.kind.num_outputs() || e.to.port >= to.kind.num_inputs() {
            return Err(err("edge references a missing port"));
        }
        if !seen_inputs.insert(e.to) {
            return Err(err("input port has more than one cable"));
        }

        let src = match (&from.kind, &slots[fi]) {
            (NodeKind::Prim(_), Slot::Prim(idx)) => SymRef::Flat(FlatRef {
                node: *idx,
                port: e.from.port,
            }),
            (_, Slot::Sub { outs, .. }) => outs[e.from.port],
            (NodeKind::Input(i), _) => bindings.get(*i).copied().unwrap_or(SymRef::Unconnected),
            _ => unreachable!(),
        };
        match (&to.kind, &slots[ti]) {
            (NodeKind::Prim(_), Slot::Prim(idx)) => ctx.nodes[*idx].1[e.to.port] = src,
            (_, Slot::Sub { in_aliases, .. }) => {
                ctx.aliases[in_aliases[e.to.port]] = src
            }
            (NodeKind::Output(i), _) => outputs[*i] = src,
            _ => unreachable!(),
        }
    }
    // An open input of a sub-patch is silent. Without this it would read
    // whatever the part behind it takes for granted, such as the 1 of an
    // open multiplier.
    for (n, slot) in patch.nodes.iter().zip(&slots) {
        let Slot::Sub { in_aliases, .. } = slot else { continue };
        for (i, &a) in in_aliases.iter().enumerate() {
            if !seen_inputs.contains(&Port { node: n.id, port: i }) {
                ctx.aliases[a] = silence(ctx);
            }
        }
    }
    Ok(outputs)
}

/// Nothing at all, as a signal.
fn silence(ctx: &mut Ctx) -> SymRef {
    let key = hash_str("silence");
    let i = ctx.nodes.iter().position(|n| n.0.key == key).unwrap_or_else(|| {
        ctx.nodes.push((FlatNode { key, path: "/silence".into(), prim: Prim::Const(0.0), inputs: Vec::new() }, Vec::new()));
        ctx.nodes.len() - 1
    });
    SymRef::Flat(FlatRef { node: i, port: 0 })
}
