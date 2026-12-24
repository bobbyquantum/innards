//! From drawing to netlist: which terminals and wires are joined, and what
//! looks wrong about it.
//!
//! Extraction never fails. A half-drawn circuit gets warnings, not errors:
//! the solver keeps every net tied to ground through a tiny leak, so the
//! sound goes on while the user edits.

use std::collections::HashMap;

use crate::model::{Circuit, Part, PartKind, Pt};

/// Something the user should know about a drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    /// Ids of the parts concerned, to highlight.
    pub parts: Vec<u32>,
    pub message: String,
}

/// The electrical connectivity of a [`Circuit`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Netlist {
    /// Number of nets. Net 0 is always ground, even if none is drawn.
    pub count: usize,
    /// Net of each terminal, `[part][terminal]`, indexed like
    /// `Circuit::parts` and `PartKind::terminals`.
    pub terminals: Vec<Vec<usize>>,
    /// Net of each wire. A wire that touches no terminal has its own net.
    pub wires: Vec<usize>,
    pub warnings: Vec<Warning>,
}

impl Netlist {
    /// Position of the first terminal of each part in a flat list of all
    /// terminals (the layout of `CircuitSim::terminal_currents`).
    pub fn terminal_offsets(&self) -> Vec<usize> {
        let mut at = 0;
        self.terminals
            .iter()
            .map(|t| {
                at += t.len();
                at - t.len()
            })
            .collect()
    }
}

/// Ground's net index.
pub const GROUND: usize = 0;

struct Union(Vec<usize>);

impl Union {
    fn find(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a.max(b)] = a.min(b);
    }
}

/// Does `p` lie on the segment `a`..`b`? Works for any slope.
fn on_segment(p: Pt, a: Pt, b: Pt) -> bool {
    let [px, py] = p.map(i64::from);
    let [ax, ay] = a.map(i64::from);
    let [bx, by] = b.map(i64::from);
    (bx - ax) * (py - ay) == (by - ay) * (px - ax)
        && (ax.min(bx)..=ax.max(bx)).contains(&px)
        && (ay.min(by)..=ay.max(by)).contains(&py)
}

/// Work out the nets of a drawing. See the rule at the top of
/// [`crate::model`].
pub fn nets(circuit: &Circuit) -> Netlist {
    // Every distinct point that can make a connection is a union-find item.
    let mut index: HashMap<Pt, usize> = HashMap::new();
    let mut points: Vec<Pt> = Vec::new();
    let mut item = |p: Pt| {
        *index.entry(p).or_insert_with(|| {
            points.push(p);
            points.len() - 1
        })
    };
    let part_items: Vec<Vec<usize>> = circuit
        .parts
        .iter()
        .map(|p| p.terminal_points().into_iter().map(&mut item).collect())
        .collect();
    let wire_items: Vec<Vec<usize>> = circuit
        .wires
        .iter()
        .map(|w| w.points.iter().map(|p| item(*p)).collect())
        .collect();

    let mut set = Union((0..points.len()).collect());
    for (wire, items) in circuit.wires.iter().zip(&wire_items) {
        for (seg, ends) in wire.points.windows(2).zip(items.windows(2)) {
            for (i, p) in points.iter().enumerate() {
                if on_segment(*p, seg[0], seg[1]) {
                    set.join(i, ends[0]);
                }
            }
        }
    }
    let mut ground: Option<usize> = None;
    for (part, items) in circuit.parts.iter().zip(&part_items) {
        if matches!(part.kind, PartKind::Ground) {
            match ground {
                Some(g) => set.join(g, items[0]),
                None => ground = Some(items[0]),
            }
        }
    }

    // Number the nets in order of appearance, ground first.
    let mut number: HashMap<usize, usize> = HashMap::new();
    let mut count = 1;
    if let Some(g) = ground {
        number.insert(set.find(g), GROUND);
    }
    let mut net_of = |i: usize, set: &mut Union| {
        *number.entry(set.find(i)).or_insert_with(|| {
            count += 1;
            count - 1
        })
    };
    let terminals: Vec<Vec<usize>> = part_items
        .iter()
        .map(|items| items.iter().map(|i| net_of(*i, &mut set)).collect())
        .collect();
    let wires = wire_items
        .iter()
        .map(|items| items.first().map_or(GROUND, |i| net_of(*i, &mut set)))
        .collect();

    let mut list = Netlist {
        count,
        terminals,
        wires,
        warnings: Vec::new(),
    };
    list.warnings = diagnose(circuit, &list, ground.is_some());
    list
}

/// Pairs of terminals between which direct current can flow.
fn conducting_pairs(kind: &PartKind) -> &'static [(usize, usize)] {
    use PartKind::*;
    match kind {
        Resistor(_) | Inductor(_) | Rheostat { .. } | Diode(_) | Battery(_) => &[(0, 1)],
        Pot { .. } => &[(0, 1), (1, 2)],
        Npn(_) | Pnp(_) => &[(0, 2), (1, 2)],
        // Gates and grids do leak, but a stage that relies on it is a mistake.
        Njf | Nmos | Pmos | Triode(_) => &[(1, 2)],
        Transformer { .. } | Opto { .. } => &[(0, 1), (2, 3)],
        Ota { .. } => &[(2, 3)],
        Capacitor(_) | OpAmp { .. } | Rail(_) | Ground | Input { .. }
        | Output { .. } => &[],
    }
}

/// Terminals held at a potential by the part itself, against ground.
fn driven_terminals(kind: &PartKind) -> &'static [usize] {
    use PartKind::*;
    match kind {
        OpAmp { .. } => &[2],
        Rail(_) | Ground | Input { .. } => &[0],
        _ => &[],
    }
}

fn name(part: &Part) -> String {
    if part.label.is_empty() {
        format!("Part {}", part.id)
    } else {
        part.label.clone()
    }
}

fn diagnose(circuit: &Circuit, list: &Netlist, grounded: bool) -> Vec<Warning> {
    let mut out = Vec::new();
    let mut warn = |parts: Vec<u32>, message: String| out.push(Warning { parts, message });

    if circuit.parts.is_empty() {
        return out;
    }
    if !grounded {
        warn(vec![], "No ground: add a ground symbol for the circuit to refer to".into());
    }
    if !circuit.parts.iter().any(|p| matches!(p.kind, PartKind::Output { .. })) {
        warn(vec![], "No output: add an output to hear this circuit".into());
    }
    let mut seen = HashMap::new();
    for p in &circuit.parts {
        if let Some(first) = seen.insert(p.id, name(p)) {
            warn(vec![p.id], format!("{first} and {} share the id {}", name(p), p.id));
        }
    }

    let mut members: Vec<Vec<(usize, usize)>> = vec![Vec::new(); list.count];
    for (i, nets) in list.terminals.iter().enumerate() {
        for (t, n) in nets.iter().enumerate() {
            members[*n].push((i, t));
        }
    }

    // Loose ends: a net with a single terminal on it.
    let mut loose = vec![false; list.count];
    for (n, m) in members.iter().enumerate() {
        let &[(i, t)] = m.as_slice() else { continue };
        let part = &circuit.parts[i];
        loose[n] = n != GROUND || !grounded;
        let what = match part.kind.terminals() {
            [_] => "is not connected".to_string(),
            all => format!("has nothing connected to its {} terminal", spoken(all[t].0)),
        };
        warn(vec![part.id], format!("{} {what}", name(part)));
    }

    // Parts with both ends on one net do nothing.
    for (part, nets) in circuit.parts.iter().zip(&list.terminals) {
        if nets.len() > 1 && nets.iter().all(|n| *n == nets[0]) {
            warn(vec![part.id], format!("{} is short-circuited", name(part)));
        }
        if matches!(part.kind, PartKind::Rail(_)) && nets[0] == GROUND && grounded {
            warn(vec![part.id], format!("{} is shorted to ground", name(part)));
        }
    }
    for m in &members[1..] {
        let rails: Vec<(u32, f64)> = m
            .iter()
            .filter_map(|(i, _)| match circuit.parts[*i].kind {
                PartKind::Rail(v) => Some((circuit.parts[*i].id, v)),
                _ => None,
            })
            .collect();
        if rails.iter().any(|r| r.1 != rails[0].1) {
            let ids = rails.iter().map(|r| r.0).collect();
            warn(ids, "Supply rails of different voltage are joined".into());
        }
    }

    // Nets without any path for direct current have no defined voltage:
    // typically a gate or op-amp input that lacks its bias resistor.
    let mut set = Union((0..list.count).collect());
    for (part, nets) in circuit.parts.iter().zip(&list.terminals) {
        for (a, b) in conducting_pairs(&part.kind) {
            set.join(nets[*a], nets[*b]);
        }
        for t in driven_terminals(&part.kind) {
            set.join(nets[*t], GROUND);
        }
    }
    let mut islands: HashMap<usize, Vec<u32>> = HashMap::new();
    for n in 1..list.count {
        if set.find(n) != GROUND && !loose[n] && !members[n].is_empty() {
            let ids = islands.entry(set.find(n)).or_default();
            ids.extend(members[n].iter().map(|(i, _)| circuit.parts[*i].id));
        }
    }
    let mut islands: Vec<Vec<u32>> = islands.into_values().collect();
    for ids in &mut islands {
        ids.sort_unstable();
        ids.dedup();
    }
    islands.sort();
    for ids in islands {
        let names: Vec<String> =
            ids.iter().filter_map(|id| circuit.part(*id)).map(name).collect();
        warn(ids, format!("No DC path to ground: the net at {} floats", names.join(", ")));
    }

    for part in &circuit.parts {
        if let Some(what) = bad_value(&part.kind) {
            warn(vec![part.id], format!("{} {what}", name(part)));
        }
    }
    out
}

fn spoken(terminal: &str) -> &str {
    match terminal {
        "g" => "gate/grid",
        "d" => "drain",
        "s" => "source",
        "c" => "collector",
        "e" => "emitter",
        "k" => "cathode",
        other => other,
    }
}

fn bad_value(kind: &PartKind) -> Option<&'static str> {
    use PartKind::*;
    if let Opto { dark, lit, .. } = kind
        && dark < lit
    {
        return Some("needs more resistance in the dark than in the light");
    }
    let bad = |v: f64| !v.is_finite() || v <= 0.0;
    let wrong = match kind {
        Resistor(v) | Capacitor(v) | Inductor(v) => bad(*v),
        Pot { ohms, .. } | Rheostat { ohms, .. } => bad(*ohms),
        OpAmp { rail } => bad(*rail),
        Transformer { ratio } => bad(ratio.abs()),
        Ota { gm, imax } => bad(gm.abs()) || bad(*imax),
        Opto { dark, lit, fall } => bad(*dark) || bad(*lit) || bad(*fall),
        _ => false,
    };
    wrong.then_some("needs a value above zero")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Wire;

    fn part(id: u32, label: &str, kind: PartKind, at: Pt, rot: u8) -> Part {
        Part {
            id,
            label: label.into(),
            kind,
            at,
            rot,
            flip: false,
        }
    }

    fn wire(points: &[Pt]) -> Wire {
        Wire {
            points: points.to_vec(),
        }
    }

    /// In -> R1 -> C1 to ground, output at the middle.
    fn divider() -> Circuit {
        Circuit {
            parts: vec![
                part(1, "In", PartKind::Input { volts: 1.0, ohms: 100.0 }, [0, 0], 0),
                part(2, "R1", PartKind::Resistor(1e3), [6, 0], 0),
                part(3, "R2", PartKind::Resistor(1e3), [10, 4], 1),
                part(4, "", PartKind::Ground, [10, 7], 0),
                part(5, "Out", PartKind::Output { gain: 1.0, ac: false }, [16, 0], 0),
            ],
            wires: vec![
                wire(&[[2, 0], [4, 0]]),
                wire(&[[8, 0], [14, 0]]),
                wire(&[[10, 0], [10, 2]]),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn t_junction_and_coincident_terminals_connect() {
        let n = nets(&divider());
        assert_eq!(n.warnings, vec![]);
        assert_eq!(n.count, 3);
        assert_eq!(n.terminals[0][0], n.terminals[1][0]);
        // The vertical wire starts in the middle of the horizontal one.
        assert_eq!(n.terminals[1][1], n.terminals[2][0]);
        assert_eq!(n.terminals[1][1], n.terminals[4][0]);
        assert_eq!(n.terminals[2][1], GROUND);
        assert_eq!(n.wires[1], n.wires[2]);
    }

    #[test]
    fn plain_crossings_do_not_connect() {
        let mut c = divider();
        c.wires.push(wire(&[[12, -4], [12, 4]]));
        let n = nets(&c);
        assert_ne!(n.wires[3], n.wires[1]);
        // A vertex in the crossing makes it a junction.
        c.wires[3].points.insert(1, [12, 0]);
        let n = nets(&c);
        assert_eq!(n.wires[3], n.wires[1]);
    }

    #[test]
    fn half_drawn_circuits_are_diagnosed() {
        let mut c = divider();
        c.parts.remove(3);
        c.wires.remove(0);
        let messages: Vec<String> = nets(&c).warnings.into_iter().map(|w| w.message).collect();
        let has = |s: &str| messages.iter().any(|m| m.contains(s));
        assert!(has("No ground"), "{messages:?}");
        assert!(has("In is not connected"), "{messages:?}");
        assert!(has("R1 has nothing connected to its a terminal"), "{messages:?}");
        assert!(has("R2 has nothing connected to its b terminal"), "{messages:?}");
        assert!(nets(&Circuit::default()).warnings.is_empty());
    }

    #[test]
    fn missing_bias_and_shorts_are_diagnosed() {
        let mut c = divider();
        c.parts.push(part(6, "C1", PartKind::Capacitor(1e-6), [20, 0], 0));
        c.parts.push(part(7, "M1", PartKind::Nmos, [26, 0], 0));
        c.parts.push(part(8, "R3", PartKind::Resistor(1.0), [30, 10], 0));
        c.wires.push(wire(&[[14, 0], [18, 0]]));
        c.wires.push(wire(&[[22, 0], [24, 0]]));
        c.wires.push(wire(&[[28, 10], [28, 12], [32, 12], [32, 10]]));
        let w = nets(&c).warnings;
        let floats = w.iter().find(|w| w.message.contains("No DC path")).unwrap();
        assert_eq!(floats.parts, vec![6, 7]);
        assert!(w.iter().any(|w| w.message == "R3 is short-circuited"));
    }

    #[test]
    fn rotation_and_flip_move_terminals() {
        let p = part(1, "R", PartKind::Resistor(1.0), [5, 5], 1);
        assert_eq!(p.terminal_points(), vec![[5, 3], [5, 7]]);
        let mut q = part(1, "Q", PartKind::Npn(crate::model::BjtKind::Silicon), [0, 0], 0);
        q.flip = true;
        assert_eq!(q.terminal_points(), vec![[2, 0], [-1, -2], [-1, 2]]);
    }
}
