//! The bench's circuit inside its patch: replacing it without losing the
//! cables, and what its knobs are wired to.

use std::sync::Arc;

use innards_circuit::Circuit;
use innards_engine::{NodeId, NodeKind, ParamSpec, Patch, Port, Prim, patch_at};

use crate::desk::Desk;

/// Where a circuit lives.
#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub device: u64,
    pub path: Vec<NodeId>,
    pub node: NodeId,
}

impl Site {
    pub fn patch<'a>(&self, desk: &'a Desk) -> Option<&'a Patch> {
        patch_at(&desk.p.device(self.device)?.1.patch, &self.path)
    }
    pub fn circuit(&self, desk: &Desk) -> Option<(Arc<Circuit>, u32)> {
        circuit(self.patch(desk)?, self.node).map(|(c, o)| (c.clone(), o))
    }
}

pub fn circuit(p: &Patch, node: NodeId) -> Option<(&Arc<Circuit>, u32)> {
    match &p.node(node)?.kind {
        NodeKind::Prim(Prim::Circuit { circuit, oversample }) => Some((circuit, *oversample)),
        _ => None,
    }
}

/// Other nodes of the patch with the same circuit, like the board for the
/// other channel.
pub fn siblings(p: &Patch, node: NodeId) -> Vec<NodeId> {
    let Some((mine, _)) = circuit(p, node) else { return vec![] };
    let same = |n: &NodeId| circuit(p, *n).is_some_and(|(c, _)| Arc::ptr_eq(c, mine) || **c == **mine);
    p.nodes.iter().map(|n| n.id).filter(|n| *n != node && same(n)).collect()
}

/// Which input port the pot or input `part` belongs to.
pub fn port_of(c: &Circuit, part: u32) -> Option<usize> {
    let p = c.part(part).filter(|p| p.is_port())?;
    let ports = c.inputs();
    let own = ports.iter().position(|i| i.part == part);
    own.or_else(|| ports.iter().position(|i| i.min >= 0.0 && i.name == p.label))
}

/// Put `new` in place of a circuit. Cables stay with their parts; those of
/// another circuit go to the port of the same name, or to the same input
/// or output in order.
pub fn replace(p: &mut Patch, node: NodeId, new: &Arc<Circuit>) {
    let Some(NodeKind::Prim(Prim::Circuit { circuit, .. })) = p.node_mut(node).map(|n| &mut n.kind) else { return };
    let old = std::mem::replace(circuit, new.clone());
    let (ins, outs) = (new.inputs(), new.outputs());
    let same_part = |id: u32| old.part(id).zip(new.part(id)).is_some_and(|(a, b)| kind(a) == kind(b));
    let input: Vec<Option<usize>> = (old.inputs().iter().enumerate())
        .map(|(i, was)| {
            let audio = was.min < 0.0;
            let named = || ins.iter().position(|n| (n.min < 0.0) == audio && n.name.eq_ignore_ascii_case(&was.name));
            let place = || Some(i).filter(|i| audio && ins.get(*i).is_some_and(|n| n.min < 0.0));
            if same_part(was.part) { port_of(new, was.part) } else { named().or_else(place) }
        })
        .collect();
    let output: Vec<Option<usize>> = (old.outputs().iter().enumerate())
        .map(|(i, (id, name))| {
            let own = outs.iter().position(|o| o.0 == *id && same_part(*id));
            let named = || outs.iter().position(|o| o.1.eq_ignore_ascii_case(name));
            let place = || (!outs.is_empty()).then(|| i.min(outs.len() - 1));
            own.or_else(named).or_else(place)
        })
        .collect();
    let mut taken = vec![false; ins.len()];
    p.edges.retain_mut(|e| {
        if e.to.node == node {
            match input.get(e.to.port).copied().flatten() {
                Some(i) if !taken[i] => {
                    taken[i] = true;
                    e.to.port = i;
                }
                _ => return false,
            }
        }
        if e.from.node == node {
            match output.get(e.from.port).copied().flatten() {
                Some(o) => e.from.port = o,
                None => return false,
            }
        }
        true
    });
}

/// Inputs, outputs and knobs are different things even with equal ids.
fn kind(p: &innards_circuit::Part) -> u8 {
    use innards_circuit::PartKind::*;
    match p.kind {
        Input { .. } => 0,
        Output { .. } => 1,
        Pot { .. } | Rheostat { .. } => 2,
        _ => 3,
    }
}

/// What sets a pot or feeds an input.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// Nothing: a pot stays where it is `set`.
    Free,
    /// A knob on the front of the device.
    Knob { name: String, min: f32, max: f32, default: f32 },
    /// Some other signal, from the node of this name.
    Signal { from: Port, name: String },
}

pub fn source(p: &Patch, node: NodeId, port: usize) -> Source {
    let Some(e) = p.edge_into(Port { node, port }) else { return Source::Free };
    match p.node(e.from.node) {
        Some(n) => match &n.kind {
            NodeKind::Prim(Prim::Param(s)) => {
                Source::Knob { name: s.name.clone(), min: s.min, max: s.max, default: s.default }
            }
            _ => Source::Signal { from: e.from, name: n.label.clone() },
        },
        None => Source::Free,
    }
}

/// Give a pot a knob on the front of the device, for all `nodes` at once.
pub fn add_knob(p: &mut Patch, nodes: &[NodeId], part: u32) -> Option<String> {
    let (c, _) = circuit(p, *nodes.first()?)?;
    let port = port_of(c, part)?;
    let info = c.inputs().into_iter().nth(port)?;
    let used = |s: &str| p.nodes.iter().any(|n| matches!(&n.kind, NodeKind::Prim(Prim::Param(x)) if x.name == s));
    let stem = info.name.to_lowercase();
    let name = std::iter::once(stem.clone()).chain((2..).map(|i| format!("{stem} {i}"))).find(|n| !used(n))?;
    let at = p.node(*nodes.first()?).and_then(|n| n.pos).unwrap_or_default();
    let spec = ParamSpec::new(&name, info.default, 0.0, 1.0);
    let knob = p.add_node(name.clone(), NodeKind::Prim(Prim::Param(spec)), [at[0] - 220.0, at[1] + 60.0 * port as f32]);
    for node in nodes {
        // Can't fail: both ends were just looked up.
        let _ = p.connect(Port { node: knob, port: 0 }, Port { node: *node, port });
    }
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::super::edit::{self, Picked};
    use super::*;
    use crate::parts::schematic::tidy::tidy;
    use innards_circuit::{PartKind, stock};

    fn patch() -> (Patch, NodeId) {
        let p = (*crate::fixture::clipper()).clone();
        let n = p.nodes.iter().find(|n| n.label == "board left").expect("board").id;
        (p, n)
    }

    #[test]
    fn cables_follow_their_parts() {
        let (mut p, node) = patch();
        let c = circuit(&p, node).expect("circuit").0.clone();
        let before = source(&p, node, 1);
        assert!(matches!(before, Source::Knob { .. }), "{before:?}");
        // An input more: all pots move to other ports.
        let (more, _) = edit::add(&tidy(&c), PartKind::Input { volts: 1.0, ohms: 1e3 }, [-30, 0], 0, false);
        replace(&mut p, node, &Arc::new(more.clone()));
        assert_eq!(source(&p, node, 2), before);
        assert_eq!(source(&p, node, 1), Source::Free);
        let pot = more.inputs()[2].part;
        let less = edit::delete(&more, &Picked::part(pot));
        replace(&mut p, node, &Arc::new(less));
        assert!(p.edges.iter().all(|e| e.to.node != node || e.to.port < 2 || source(&p, node, e.to.port) != before));
    }

    #[test]
    fn any_stock_circuit_fits_in() {
        for s in stock::all() {
            let (mut p, node) = patch();
            let new = Arc::new(s.circuit);
            replace(&mut p, node, &new);
            let (ins, outs) = (new.inputs().len(), new.outputs().len());
            for e in &p.edges {
                assert!(e.to.node != node || e.to.port < ins, "{}", s.key);
                assert!(e.from.node != node || e.from.port < outs, "{}", s.key);
            }
            assert!(p.edges.iter().any(|e| e.from.node == node), "{}: silent", s.key);
        }
    }

    #[test]
    fn a_pot_gets_a_knob() {
        let (mut p, node) = patch();
        let new = Arc::new(stock::by_key("tone-stack").expect("stock").circuit);
        replace(&mut p, node, &new);
        let pot = new.inputs().last().map(|i| i.part).expect("pot");
        let port = port_of(&new, pot).expect("port");
        assert_eq!(source(&p, node, port), Source::Free);
        let name = add_knob(&mut p, &[node], pot).expect("knob");
        assert!(matches!(source(&p, node, port), Source::Knob { name: n, .. } if n == name));
    }
}
