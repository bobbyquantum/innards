//! The wires of a drawing, cut into branches: every wire then runs from one
//! meeting point (terminal, junction, loose end) to the next.

use std::collections::{BTreeMap, BTreeSet};

use innards_circuit::model::Pt;
use innards_circuit::{Circuit, Wire};

/// Does `p` lie on the segment `a`..`b`?
pub fn on_segment(p: Pt, a: Pt, b: Pt) -> bool {
    let [px, py] = p.map(i64::from);
    let [ax, ay] = a.map(i64::from);
    let [bx, by] = b.map(i64::from);
    (bx - ax) * (py - ay) == (by - ay) * (px - ax)
        && (ax.min(bx)..=ax.max(bx)).contains(&px)
        && (ay.min(by)..=ay.max(by)).contains(&py)
}

/// The same circuit, electrically and to the eye, with one wire per branch
/// and nothing drawn twice.
pub fn tidy(c: &Circuit) -> Circuit {
    let wires = branches(c);
    Circuit { wires, ..Circuit { name: c.name.clone(), blurb: c.blurb.clone(), parts: c.parts.clone(), wires: vec![] } }
}

fn branches(c: &Circuit) -> Vec<Wire> {
    let terminals: BTreeSet<Pt> = c.parts.iter().flat_map(|p| p.terminal_points()).collect();
    let mut points = terminals.clone();
    points.extend(c.wires.iter().flat_map(|w| w.points.iter().copied()));

    // Pieces between neighbouring points, each once.
    let mut next: BTreeMap<Pt, BTreeSet<Pt>> = BTreeMap::new();
    for w in &c.wires {
        for s in w.points.windows(2).filter(|s| s[0] != s[1]) {
            let mut on: Vec<Pt> = points.iter().copied().filter(|p| on_segment(*p, s[0], s[1])).collect();
            let far = |p: &Pt| (p[0] - s[0][0]).abs() + (p[1] - s[0][1]).abs();
            on.sort_by_key(far);
            for q in on.windows(2) {
                next.entry(q[0]).or_default().insert(q[1]);
                next.entry(q[1]).or_default().insert(q[0]);
            }
        }
    }

    let meets = |next: &BTreeMap<Pt, BTreeSet<Pt>>, p: &Pt| terminals.contains(p) || next.get(p).is_none_or(|n| n.len() != 2);
    let stops: BTreeSet<Pt> = next.keys().filter(|p| meets(&next, p)).copied().collect();
    let mut wires = Vec::new();
    // Closed loops without a meeting point come last and start anywhere.
    let starts: Vec<Pt> = stops.iter().chain(next.keys()).copied().collect();
    for start in starts {
        while let Some(first) = next.get_mut(&start).and_then(|n| n.pop_first()) {
            let mut points = vec![start];
            let (mut from, mut at) = (start, first);
            loop {
                if let Some(back) = next.get_mut(&at) {
                    back.remove(&from);
                }
                extend(&mut points, at);
                if stops.contains(&at) || at == start {
                    break;
                }
                let Some(on) = next.get_mut(&at).and_then(|n| n.pop_first()) else { break };
                (from, at) = (at, on);
            }
            wires.push(Wire { points });
        }
    }
    wires
}

/// Add a point, dropping the last one if it is on the straight way.
fn extend(points: &mut Vec<Pt>, p: Pt) {
    if let [.., a, b] = points[..]
        && on_segment(b, a, p)
    {
        points.pop();
    }
    points.push(p);
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_circuit::{nets, stock};

    /// Which terminals hang together, independent of numbering.
    pub fn partition(c: &Circuit) -> Vec<usize> {
        nets(c).terminals.concat()
    }

    #[test]
    fn tidying_changes_nothing_electrical() {
        for s in stock::all() {
            let t = tidy(&s.circuit);
            assert_eq!(partition(&t), partition(&s.circuit), "{}", s.key);
            assert_eq!(tidy(&t), t, "{}", s.key);
        }
    }

    #[test]
    fn crossings_stay_crossings_and_doubles_vanish() {
        let w = |p: &[Pt]| Wire { points: p.to_vec() };
        let mut c = Circuit { wires: vec![w(&[[0, 0], [10, 0]]), w(&[[5, -5], [5, 5]])], ..Default::default() };
        assert_eq!(tidy(&c).wires.len(), 2);
        c.wires[1].points.insert(1, [5, 0]);
        assert_eq!(tidy(&c).wires.len(), 4);
        c.wires = vec![w(&[[0, 0], [10, 0]]), w(&[[4, 0], [12, 0]]), w(&[[12, 0], [12, 3]])];
        assert_eq!(tidy(&c).wires, vec![w(&[[0, 0], [12, 0], [12, 3]])]);
        c.wires = vec![w(&[[0, 0], [4, 0], [4, 4], [0, 4], [0, 0]])];
        assert_eq!(tidy(&c).wires.len(), 1);
    }
}
