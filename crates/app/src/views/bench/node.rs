//! The bench's circuit inside its patch: replacing it without losing the
//! cables, and what its knobs are wired to.

use std::collections::HashSet;
use std::sync::Arc;

use innards_circuit::Circuit;
use innards_engine::{NodeId, NodeKind, ParamSpec, Patch, Port, Prim, patch_at, patch_at_mut};
use innards_song::Target;

use crate::desk::Desk;
use crate::views::patch::edits;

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

/// What comes in place of a circuit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Put {
    /// The same one after an edit: a part that is gone takes its cable along.
    Edited,
    /// Another one, which should be plugged in as far as it goes.
    Another,
}

/// Put `new` in place of a circuit. Cables stay with their parts. With
/// another circuit, those without a part go to the port of the same name, or
/// to the same input or output in order.
pub fn replace(p: &mut Patch, node: NodeId, new: &Arc<Circuit>, put: Put) {
    let Some(NodeKind::Prim(Prim::Circuit { circuit, .. })) = p.node_mut(node).map(|n| &mut n.kind) else { return };
    let old = std::mem::replace(circuit, new.clone());
    let (ins, outs) = (new.inputs(), new.outputs());
    let same_part = |id: u32| old.part(id).zip(new.part(id)).is_some_and(|(a, b)| kind(a) == kind(b));
    let was = old.inputs();
    // The parts behind each port: one, or all pots of a gang.
    let mut behind: Vec<Vec<u32>> = vec![vec![]; was.len()];
    for part in old.parts.iter().filter(|p| p.is_port()) {
        if let Some(i) = port_of(&old, part.id) {
            behind[i].push(part.id);
        }
    }
    // The surest first, so that nobody takes the place of a part that stayed.
    // A pot that got another name leaves the cable to the rest of its gang.
    let mut input: Vec<Option<usize>> = vec![None; was.len()];
    let mut taken = vec![false; ins.len()];
    for way in 0..if put == Put::Another { 4 } else { 2 } {
        for (i, was) in was.iter().enumerate().filter(|(i, _)| input[*i].is_none()).collect::<Vec<_>>() {
            let audio = was.min < 0.0;
            let like = |n: &innards_circuit::PortInfo| (n.min < 0.0) == audio;
            let stayed = || behind[i].iter().filter(|id| same_part(**id));
            let to = match way {
                0 => stayed().filter(|id| new.part(**id).is_some_and(|p| p.label == was.name)).find_map(|id| port_of(new, *id)),
                1 => stayed().find_map(|id| port_of(new, *id)),
                2 => ins.iter().enumerate().position(|(k, n)| !taken[k] && like(n) && n.name.eq_ignore_ascii_case(&was.name)),
                _ => Some(i).filter(|i| audio && ins.get(*i).is_some_and(like)),
            };
            if let Some(k) = to.filter(|k| !taken[*k]) {
                (input[i], taken[k]) = (Some(k), true);
            }
        }
    }
    let output: Vec<Option<usize>> = (old.outputs().iter().enumerate())
        .map(|(i, (id, name))| {
            let own = outs.iter().position(|o| o.0 == *id && same_part(*id));
            let named = || outs.iter().position(|o| o.1.eq_ignore_ascii_case(name));
            let place = || (!outs.is_empty()).then(|| i.min(outs.len() - 1));
            if put == Put::Another { own.or_else(named).or_else(place) } else { own }
        })
        .collect();
    p.edges.retain_mut(|e| {
        if e.to.node == node {
            match input.get(e.to.port).copied().flatten() {
                Some(i) => e.to.port = i,
                None => return false,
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

/// Give pots knobs on the front of the device, for all `nodes` at once.
pub fn add_knobs(desk: &mut Desk, site: &Site, nodes: &[NodeId], parts: &[u32]) {
    let Some(root) = desk.p.device(site.device).map(|d| d.1.patch.clone()) else { return };
    let mut taken = HashSet::new();
    edits::knob_names(&root, &mut taken);
    desk.edit(if parts.len() == 1 { "Add knob" } else { "Add knobs" }, |project| {
        let mut new = Vec::new();
        if let Some(p) = project.device_mut(site.device).and_then(|d| patch_at_mut(&mut d.patch, &site.path)) {
            new.extend(parts.iter().filter_map(|part| add_knob(p, nodes, *part, &mut taken)));
        }
        // What a knob of that name left behind long ago is not for this one.
        if let Some(d) = project.device_mut(site.device) {
            d.params.retain(|name, _| !new.contains(name));
        }
        let old = |t: &Target| matches!(t, Target::Param { device, name } if *device == site.device && new.contains(name));
        let track = project.device(site.device).map(|d| d.0.id);
        if let Some(t) = track.and_then(|t| project.track_mut(t)) {
            t.automation.retain(|l| !old(&l.target));
        }
    });
}

/// Knobs are one and the same by name anywhere in a device: a new one needs
/// a name that is not `taken`.
fn add_knob(p: &mut Patch, nodes: &[NodeId], part: u32, taken: &mut HashSet<String>) -> Option<String> {
    let (c, _) = circuit(p, *nodes.first()?)?;
    let port = port_of(c, part)?;
    let info = c.inputs().into_iter().nth(port)?;
    let stem = info.name.to_lowercase();
    let name = std::iter::once(stem.clone()).chain((2..).map(|i| format!("{stem} {i}"))).find(|n| !taken.contains(n))?;
    taken.insert(name.clone());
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
        replace(&mut p, node, &Arc::new(more.clone()), Put::Edited);
        assert_eq!(source(&p, node, 2), before);
        assert_eq!(source(&p, node, 1), Source::Free);
        let pot = more.inputs()[2].part;
        let less = edit::delete(&more, &Picked::part(pot));
        replace(&mut p, node, &Arc::new(less), Put::Edited);
        assert!(p.edges.iter().all(|e| e.to.node != node || e.to.port < 2 || source(&p, node, e.to.port) != before));
    }

    /// A deleted input takes its own cable along, not its neighbour's.
    #[test]
    fn whoever_stays_keeps_the_cable() {
        let (mut p, node) = patch();
        let ring = tidy(&stock::by_key("ring-modulator").expect("stock").circuit);
        replace(&mut p, node, &Arc::new(ring.clone()), Put::Another);
        let signal = p.edge_into(Port { node, port: 0 }).expect("a cable").from;
        let carrier = Port { node: p.add_node("carrier".into(), NodeKind::Prim(Prim::Const(0.5)), [0.0; 2]), port: 0 };
        p.connect(carrier, Port { node, port: 1 }).expect("fits");
        let ins = ring.inputs();
        assert!(ins[0].min < 0.0 && ins[1].min < 0.0, "two inputs: {ins:?}");
        for (gone, stays) in [(0, carrier), (1, signal)] {
            for turned in [false, true] {
                let mut p = p.clone();
                if turned {
                    p.edges.reverse();
                }
                replace(&mut p, node, &Arc::new(edit::delete(&ring, &Picked::part(ins[gone].part))), Put::Edited);
                assert_eq!(p.edge_into(Port { node, port: 0 }).map(|e| e.from), Some(stays));
            }
        }

        // The cable of an output goes with it, too.
        let filter = tidy(&stock::by_key("state-variable").expect("stock").circuit);
        let (mut p, node) = patch();
        replace(&mut p, node, &Arc::new(filter.clone()), Put::Another);
        let outs = filter.outputs();
        let last = outs.len() - 1;
        p.edges.iter_mut().filter(|e| e.from.node == node).for_each(|e| e.from.port = last);
        replace(&mut p, node, &Arc::new(edit::delete(&filter, &Picked::part(outs[last].0))), Put::Edited);
        assert!(p.edges.iter().all(|e| e.from.node != node));
    }

    /// Knobs go by name, whatever numbers the parts of two circuits share.
    #[test]
    fn another_circuit_is_plugged_in_by_name() {
        let (mut p, node) = patch();
        let first = tidy(&stock::by_key("triode-preamp").expect("stock").circuit);
        replace(&mut p, node, &Arc::new(first.clone()), Put::Another);
        let at = |c: &Circuit, name: &str| c.inputs().iter().position(|i| i.name == name);
        let port = at(&first, "Level").expect("a Level pot");
        p.edges.retain(|e| e.to != Port { node, port });
        let knob = p.add_node("the level".into(), NodeKind::Prim(Prim::Const(0.5)), [0.0; 2]);
        p.connect(Port { node: knob, port: 0 }, Port { node, port }).expect("fits");
        for s in stock::all() {
            let mut p = p.clone();
            let new = tidy(&s.circuit).renumbered_after(&first);
            assert!(new.parts.iter().all(|n| first.part(n.id).is_none()), "{}", s.key);
            replace(&mut p, node, &Arc::new(new.clone()), Put::Another);
            let to = p.edges.iter().find(|e| e.from.node == knob).map(|e| e.to.port);
            assert_eq!(to, at(&new, "Level"), "{}", s.key);
        }
    }

    /// One pot of a gang deleted or renamed: the cable stays with the rest.
    #[test]
    fn a_gang_keeps_its_cable() {
        let (mut p, node) = patch();
        let filter = tidy(&stock::by_key("state-variable").expect("stock").circuit);
        replace(&mut p, node, &Arc::new(filter.clone()), Put::Another);
        let gang: Vec<u32> = filter.parts.iter().filter(|p| p.label == "Cutoff").map(|p| p.id).collect();
        assert!(gang.len() > 1);
        let port = port_of(&filter, gang[0]).expect("port");
        p.edges.retain(|e| e.to != Port { node, port });
        let knob = p.add_node("the cutoff".into(), NodeKind::Prim(Prim::Const(0.5)), [0.0; 2]);
        p.connect(Port { node: knob, port: 0 }, Port { node, port }).expect("fits");
        for id in &gang {
            let other = gang.iter().find(|x| *x != id).expect("another");
            let mut renamed = filter.clone();
            renamed.part_mut(*id).expect("part").label = "Tone".into();
            for new in [renamed, edit::delete(&filter, &Picked::part(*id))] {
                let mut p = p.clone();
                replace(&mut p, node, &Arc::new(new.clone()), Put::Edited);
                let to = p.edges.iter().find(|e| e.from.node == knob).map(|e| e.to.port);
                assert_eq!(to, port_of(&new, *other));
            }
        }
    }

    #[test]
    fn any_stock_circuit_fits_in() {
        for s in stock::all() {
            let (mut p, node) = patch();
            let new = Arc::new(s.circuit);
            replace(&mut p, node, &new, Put::Another);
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
        replace(&mut p, node, &new, Put::Another);
        let pot = new.inputs().last().map(|i| i.part).expect("pot");
        let port = port_of(&new, pot).expect("port");
        assert_eq!(source(&p, node, port), Source::Free);
        let name = add_knob(&mut p, &[node], pot, &mut HashSet::new()).expect("knob");
        assert!(matches!(source(&p, node, port), Source::Knob { name: n, .. } if n == name));
    }
}
