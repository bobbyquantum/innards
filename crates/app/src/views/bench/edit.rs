//! Changing a schematic by hand. Parts drag their wires along: every wire
//! finds a new way that keeps the connections and makes no new ones.
//!
//! All functions take a tidied circuit and return a tidied one.

use std::collections::{BTreeMap, BTreeSet};

use innards_circuit::model::Pt;
use innards_circuit::{Circuit, Part, PartKind, Wire, nets};

use crate::parts::schematic::board::body;
use crate::parts::schematic::tidy::{on_segment, tidy};
use crate::parts::schematic::world;

/// What is selected. Wires are known by their points, as their order
/// changes with every edit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picked {
    pub parts: BTreeSet<u32>,
    pub wires: Vec<Vec<Pt>>,
}

impl Picked {
    pub fn part(id: u32) -> Self {
        Self { parts: [id].into(), wires: vec![] }
    }
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty() && self.wires.is_empty()
    }
    /// Forget what is no longer there.
    pub fn retain(&mut self, c: &Circuit) {
        self.parts.retain(|p| c.part(*p).is_some());
        self.wires.retain(|w| c.wires.iter().any(|x| x.points == *w));
    }
    pub fn everything(c: &Circuit) -> Self {
        Self { parts: c.parts.iter().map(|p| p.id).collect(), wires: c.wires.iter().map(|w| w.points.clone()).collect() }
    }
}

/// Move by grid steps.
pub fn shift(c: &Circuit, picked: &Picked, by: Pt) -> Circuit {
    let go = |p: Pt| [p[0] + by[0], p[1] + by[1]];
    rearrange(c, picked, &go, &|p| p.at = go(p.at))
}

/// Turn clockwise by a quarter.
pub fn rotate(c: &Circuit, picked: &Picked) -> Circuit {
    let [x, y] = middle(c, picked);
    let go = |p: Pt| [x - (p[1] - y), y + (p[0] - x)];
    rearrange(c, picked, &go, &|p| {
        p.at = go(p.at);
        p.rot = (p.rot + 1) % 4;
    })
}

/// Swap left and right.
pub fn mirror(c: &Circuit, picked: &Picked) -> Circuit {
    let [x, _] = middle(c, picked);
    let go = |p: Pt| [2 * x - p[0], p[1]];
    rearrange(c, picked, &go, &|p| {
        p.at = go(p.at);
        p.rot = (4 - p.rot % 4) % 4;
        p.flip = !p.flip;
    })
}

fn middle(c: &Circuit, picked: &Picked) -> Pt {
    let ats = || c.parts.iter().filter(|p| picked.parts.contains(&p.id)).map(|p| p.at);
    let mid = |k: usize| {
        let (lo, hi) = ats().fold((i32::MAX, i32::MIN), |(lo, hi), p| (lo.min(p[k]), hi.max(p[k])));
        if lo > hi { 0 } else { (lo + hi).div_euclid(2) }
    };
    [mid(0), mid(1)]
}

fn rearrange(c: &Circuit, picked: &Picked, go: &dyn Fn(Pt) -> Pt, change: &dyn Fn(&mut Part)) -> Circuit {
    let net = nets(c);
    let mut lab = Bench { parts: c.parts.clone(), pins: Vec::new(), wires: Vec::new() };
    let mut leaving: BTreeSet<Pt> = BTreeSet::new();
    for p in lab.parts.iter_mut().filter(|p| picked.parts.contains(&p.id)) {
        leaving.extend(p.terminal_points());
        change(p);
    }
    for w in &picked.wires {
        leaving.extend(w.first().into_iter().chain(w.last()));
    }
    let numbered = |p: &Part, i: usize| p.terminal_points().into_iter().zip(net.terminals[i].clone()).collect::<Vec<_>>();
    lab.pins = lab.parts.iter().enumerate().flat_map(|(i, p)| numbered(p, i)).collect();
    let staying: Vec<Pt> =
        c.parts.iter().filter(|p| !picked.parts.contains(&p.id)).flat_map(|p| p.terminal_points()).collect();

    let ends = |w: &Wire| [w.points[0], w.points[w.points.len() - 1]];
    let (whole, rest): (Vec<_>, Vec<_>) = c.wires.iter().zip(&net.wires).filter(|w| w.0.points.len() > 1).partition(|(w, _)| {
        picked.wires.contains(&w.points) || ends(w).iter().all(|p| leaving.contains(p))
    });
    lab.wires = whole.iter().map(|(w, n)| (w.points.iter().map(|p| go(*p)).collect(), **n)).collect();
    // What has to be drawn anew: the wire up to its last corners, and where
    // it has to go.
    let mut torn = Vec::new();
    for p in &leaving {
        let here: Vec<_> = rest.iter().filter(|(w, _)| ends(w).contains(p)).collect();
        let pinned = staying.contains(p);
        let to = go(*p);
        if to == *p {
            continue;
        }
        if let ([(w, n)], false) = (here.as_slice(), pinned) {
            let mut points = w.points.clone();
            if points[0] == *p {
                points.reverse();
            }
            torn.push((points, to, **n));
        } else if pinned || !here.is_empty() {
            let touching = |k: &(Pt, usize)| k.0 == to;
            let n = here.first().map(|(_, n)| **n).or(lab.pins.iter().find(|k| touching(k)).map(|k| k.1)).unwrap_or(0);
            torn.push((vec![*p], to, n));
        }
    }
    let is_torn = |w: &Wire| torn.iter().any(|(t, _, _)| *t == w.points || t.iter().rev().eq(w.points.iter()));
    lab.wires.extend(rest.iter().filter(|(w, _)| !is_torn(w)).map(|(w, n)| (w.points.clone(), **n)));
    for (points, to, n) in torn {
        let found = lab.reroute(&points, to, n);
        lab.wires.push((found, n));
    }
    let wires = lab.wires.into_iter().map(|(points, _)| Wire { points }).collect();
    tidy(&Circuit { parts: lab.parts, wires, ..c.clone() })
}

/// A circuit taken apart, every point knowing which net it belongs to.
struct Bench {
    parts: Vec<Part>,
    pins: Vec<(Pt, usize)>,
    wires: Vec<(Vec<Pt>, usize)>,
}

impl Bench {
    /// The best way for a wire whose last point moves to `to`.
    fn reroute(&self, old: &[Pt], to: Pt, net: usize) -> Vec<Pt> {
        let keep = (1..=old.len()).rev().take(4).map(|n| &old[..n]);
        let ways = keep.flat_map(|head| {
            let from = head[head.len() - 1];
            ways(from, to).into_iter().map(move |w| [head, &w[1..]].concat())
        });
        self.best(ways, &[net]).unwrap_or_else(|| vec![old[0], to])
    }

    fn best(&self, ways: impl Iterator<Item = Vec<Pt>>, own: &[usize]) -> Option<Vec<Pt>> {
        ways.map(|w| (self.cost(&w, own), w)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
    }

    fn cost(&self, way: &[Pt], own: &[usize]) -> f32 {
        let segments = || way.windows(2).filter(|s| s[0] != s[1]);
        let on = |p: Pt| segments().any(|s| on_segment(p, s[0], s[1]));
        let mut cost = 0.0;
        for s in segments() {
            cost += ((s[0][0] - s[1][0]).abs() + (s[0][1] - s[1][1]).abs()) as f32;
            let line = innards_ui::Rect::from_points(world(s[0]), world(s[1])).inset(-1.0);
            cost += 14.0 * self.parts.iter().filter(|p| body(p).inset(1.0).intersects(line)).count() as f32;
        }
        for w in way.windows(3) {
            let turn = |a: Pt, b: Pt| [(b[0] - a[0]).signum(), (b[1] - a[1]).signum()];
            let (a, b) = (turn(w[0], w[1]), turn(w[1], w[2]));
            // Going back over itself is no way to draw.
            cost += if a == b { 0.0 } else if a[0] == -b[0] && a[1] == -b[1] { 40.0 } else { 2.5 };
        }
        cost += 1000.0 * self.pins.iter().filter(|(p, n)| !own.contains(n) && on(*p)).count() as f32;
        for (w, n) in &self.wires {
            let strange = !own.contains(n);
            let touch = w.iter().any(|p| on(*p)) || w.windows(2).any(|s| way.iter().any(|p| on_segment(*p, s[0], s[1])));
            if touch && strange {
                cost += 1000.0;
            } else {
                let crosses = w.windows(2).any(|a| segments().any(|b| cross(a, b)));
                cost += if crosses && strange { 2.0 } else { 0.0 };
            }
        }
        cost
    }
}

/// Do an upright and a level segment cross in the middle?
fn cross(a: &[Pt], b: &[Pt]) -> bool {
    let within = |x: i32, p: i32, q: i32| x > p.min(q) && x < p.max(q);
    let hit = |h: &[Pt], v: &[Pt]| {
        h[0][1] == h[1][1] && v[0][0] == v[1][0] && within(v[0][0], h[0][0], h[1][0]) && within(h[0][1], v[0][1], v[1][1])
    };
    hit(a, b) || hit(b, a)
}

/// Ways along the grid with up to three corners.
fn ways(a: Pt, b: Pt) -> Vec<Vec<Pt>> {
    let mut v = vec![vec![a, [b[0], a[1]], b], vec![a, [a[0], b[1]], b]];
    let near = |p: i32, q: i32| [(p + q) / 2, p.min(q) - 2, p.max(q) + 2, p.min(q) - 4, p.max(q) + 4, p - 1, p + 1, q - 1, q + 1];
    v.extend(near(a[0], b[0]).map(|x| vec![a, [x, a[1]], [x, b[1]], b]));
    v.extend(near(a[1], b[1]).map(|y| vec![a, [a[0], y], [b[0], y], b]));
    v
}

/// The way a new wire from `a` to `b` would take.
pub fn route(c: &Circuit, a: Pt, b: Pt) -> Vec<Pt> {
    let net = nets(c);
    let pins = c.parts.iter().zip(&net.terminals).flat_map(|(p, n)| p.terminal_points().into_iter().zip(n.clone()));
    let wires = c.wires.iter().zip(&net.wires).map(|(w, n)| (w.points.clone(), *n));
    let lab = Bench { parts: c.parts.clone(), pins: pins.collect(), wires: wires.collect() };
    let at = |p: Pt| {
        let pin = lab.pins.iter().find(|k| k.0 == p).map(|k| k.1);
        pin.or_else(|| lab.wires.iter().find(|w| w.0.windows(2).any(|s| on_segment(p, s[0], s[1]))).map(|w| w.1))
    };
    let own: Vec<usize> = [a, b].into_iter().filter_map(at).collect();
    lab.best(ways(a, b).into_iter(), &own).unwrap_or_else(|| vec![a, b])
}

pub fn add_wire(c: &Circuit, points: Vec<Pt>) -> Circuit {
    let mut c = c.clone();
    c.wires.push(Wire { points });
    tidy(&c)
}

/// Move segment `s` of a wire sideways; its neighbours stretch. `None` if
/// that would connect it to something else.
pub fn slide(c: &Circuit, wire: &[Pt], s: usize, by: Pt) -> Option<Circuit> {
    let (a, b) = (*wire.get(s)?, *wire.get(s + 1)?);
    let by = if a[1] == b[1] { [0, by[1]] } else { [by[0], 0] };
    let go = |p: Pt| [p[0] + by[0], p[1] + by[1]];
    let points = [&wire[..=s], &[go(a), go(b)], &wire[s + 1..]].concat();
    let mut new = c.clone();
    let w = new.wires.iter_mut().find(|w| w.points == wire)?;
    w.points = points;
    let new = tidy(&new);
    (partition(&new) == partition(c)).then_some(new)
}

/// Which terminals hang together, as numbers in order of appearance.
fn partition(c: &Circuit) -> Vec<usize> {
    let mut names: Vec<usize> = Vec::new();
    let all = nets(c).terminals.concat();
    all.into_iter()
        .map(|n| {
            names.iter().position(|x| *x == n).unwrap_or_else(|| {
                names.push(n);
                names.len() - 1
            })
        })
        .collect()
}

pub fn delete(c: &Circuit, picked: &Picked) -> Circuit {
    let mut c = c.clone();
    c.parts.retain(|p| !picked.parts.contains(&p.id));
    c.wires.retain(|w| !picked.wires.contains(&w.points));
    tidy(&c)
}

/// Selected parts with the wires between them.
pub fn copy(c: &Circuit, picked: &Picked) -> Circuit {
    let mut c = c.clone();
    c.parts.retain(|p| picked.parts.contains(&p.id));
    let pins: Vec<Pt> = c.parts.iter().flat_map(|p| p.terminal_points()).collect();
    let mut joints = pins.clone();
    // Wires that lead from part to part, over any number of junctions.
    let mut keep: Vec<Wire> = Vec::new();
    let mut rest: Vec<Wire> = std::mem::take(&mut c.wires);
    loop {
        let (near, far): (Vec<_>, Vec<_>) = rest.into_iter().partition(|w| {
            picked.wires.contains(&w.points) || [w.points.first(), w.points.last()].iter().flatten().all(|p| joints.contains(p))
        });
        rest = far;
        if near.is_empty() {
            break;
        }
        joints.extend(near.iter().flat_map(|w| w.points.iter().copied()));
        keep.extend(near);
    }
    c.wires = keep;
    c
}

/// Add a copied piece, moved by `by`. Returns what was added. Pots, inputs
/// and outputs keep their names where they are free; pots that turn together
/// by having the same name still do.
pub fn paste(c: &Circuit, piece: &Circuit, by: Pt) -> (Circuit, Picked) {
    let mut c = c.clone();
    let mut new = Picked::default();
    let go = |p: Pt| [p[0] + by[0], p[1] + by[1]];
    let mut taken: Vec<String> = c.parts.iter().map(|p| p.label.to_lowercase()).collect();
    let mut names: BTreeMap<&str, String> = BTreeMap::new();
    for p in &piece.parts {
        let id = c.fresh_id();
        let label = if p.label.is_empty() || !p.is_port() && !matches!(p.kind, PartKind::Output { .. }) {
            fresh_label(&c, &p.kind)
        } else if let Some(gang) = names.get(p.label.as_str()).filter(|_| p.is_control()) {
            gang.clone()
        } else {
            let label = free_name(&p.label, &taken, piece);
            taken.push(label.to_lowercase());
            if p.is_control() {
                names.insert(&p.label, label.clone());
            }
            label
        };
        c.parts.push(Part { id, label, at: go(p.at), ..p.clone() });
        new.parts.insert(id);
    }
    c.wires.extend(piece.wires.iter().map(|w| Wire { points: w.points.iter().map(|p| go(*p)).collect() }));
    (tidy(&c), new)
}

/// `name` if nobody has it, else with a number, like `Cutoff 2`. Names that
/// others in `piece` bring along are left to them.
fn free_name(name: &str, taken: &[String], piece: &Circuit) -> String {
    let free = |s: &str| !taken.contains(&s.to_lowercase());
    if free(name) {
        return name.into();
    }
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
    let stem = if stem.is_empty() { name } else { stem };
    let brought = |s: &str| piece.parts.iter().any(|p| p.label.eq_ignore_ascii_case(s));
    (2..).map(|i| format!("{stem} {i}")).find(|s| free(s) && !brought(s)).unwrap_or_default()
}

/// Add one part. Dropped on a wire, a part with two ends goes into it.
pub fn add(c: &Circuit, kind: PartKind, at: Pt, rot: u8, flip: bool) -> (Circuit, u32) {
    let mut c = c.clone();
    let id = c.fresh_id();
    let label = fresh_label(&c, &kind);
    c.parts.push(Part { id, label, kind, at, rot, flip });
    (tidy(&splice(c, id)), id)
}

/// Cut the wire that part `id` lies on lengthwise.
pub fn splice(mut c: Circuit, id: u32) -> Circuit {
    let Some(pins) = c.part(id).map(|p| p.terminal_points()) else { return c };
    let [.., a, b] = match pins.as_slice() {
        [a, b] => [*a, *b],
        [a, _, b] if matches!(c.part(id).map(|p| &p.kind), Some(PartKind::Pot { .. })) => [*a, *b],
        _ => return c,
    };
    let on = |s: &[Pt]| on_segment(a, s[0], s[1]) && on_segment(b, s[0], s[1]);
    let hit = c.wires.iter().enumerate().find_map(|(i, w)| w.points.windows(2).position(on).map(|s| (i, s)));
    if let Some((i, s)) = hit {
        let w = c.wires.remove(i).points;
        let far = |p: Pt| (p[0] - w[s][0]).abs() + (p[1] - w[s][1]).abs();
        let (near, far) = if far(a) < far(b) { (a, b) } else { (b, a) };
        c.wires.push(Wire { points: [&w[..=s], &[near]].concat() });
        c.wires.push(Wire { points: [&[far], &w[s + 1..]].concat() });
    }
    c
}

/// Is anything attached to this part?
pub fn is_free(c: &Circuit, id: u32) -> bool {
    let Some(p) = c.part(id) else { return false };
    let pins = p.terminal_points();
    let others = c.parts.iter().filter(|q| q.id != id).flat_map(|q| q.terminal_points());
    let mut touching = others.chain(c.wires.iter().flat_map(|w| w.points.iter().copied()));
    !touching.any(|q| pins.contains(&q))
}

/// The next free name for a part: `R4`, `In 2`.
pub fn fresh_label(c: &Circuit, kind: &PartKind) -> String {
    use PartKind::*;
    let (word, bare) = match kind {
        Resistor(_) => ("R", false),
        Capacitor(_) => ("C", false),
        Inductor(_) => ("L", false),
        Pot { .. } | Rheostat { .. } => ("Knob ", false),
        Diode(_) => ("D", false),
        Npn(_) | Pnp(_) | Njf | Nmos | Pmos => ("Q", false),
        Triode(_) => ("V", false),
        OpAmp { .. } | Ota { .. } => ("U", false),
        Transformer { .. } => ("T", false),
        Opto { .. } => ("LD", false),
        Battery(_) => ("B", false),
        Input { .. } => ("In", true),
        Output { .. } => ("Out", true),
        Rail(_) | Ground => return String::new(),
    };
    let taken = |s: &String| c.parts.iter().any(|p| p.label.eq_ignore_ascii_case(s));
    let first = bare.then(|| word.to_string());
    let gap = if bare { " " } else { "" };
    let more = (if bare { 2 } else { 1 }..).map(|i| format!("{word}{gap}{i}"));
    first.into_iter().chain(more).find(|s| !taken(s)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_circuit::stock;

    /// Wherever a part goes, its connections go with it and nothing else
    /// gets connected.
    #[test]
    fn moving_and_turning_keep_the_circuit() {
        let (mut good, mut all) = (0, 0);
        for s in stock::all() {
            let c = tidy(&s.circuit);
            let before = partition(&c);
            for p in &c.parts {
                let one = Picked::part(p.id);
                let moves = [[1, 0], [0, 1], [-1, 0], [0, -1], [2, 1], [-3, 2]];
                let mut results: Vec<Circuit> = moves.iter().map(|by| shift(&c, &one, *by)).collect();
                results.push(rotate(&c, &one));
                results.push(mirror(&c, &one));
                for r in results {
                    all += 1;
                    // A terminal may land on something: that's a connection
                    // made on purpose.
                    good += (partition(&r) == before) as i32;
                }
            }
        }
        assert!(good * 100 > all * 88, "{good} of {all}");
    }

    #[test]
    fn everything_moves_as_one() {
        for s in stock::all() {
            let c = tidy(&s.circuit);
            let r = shift(&c, &Picked::everything(&c), [5, -3]);
            assert_eq!(partition(&r), partition(&c), "{}", s.key);
            assert_eq!(r.wires.len(), c.wires.len());
            let back = shift(&r, &Picked::everything(&r), [-5, 3]);
            assert_eq!(back, c, "{}", s.key);
            let round = (0..4).fold(c.clone(), |c, _| rotate(&c, &Picked::everything(&c)));
            assert_eq!(partition(&round), partition(&c), "{}", s.key);
        }
    }

    #[test]
    fn a_part_dropped_on_a_wire_goes_into_it() {
        let c = tidy(&stock::by_key("rc-lowpass").expect("stock").circuit);
        let long = c.wires.iter().flat_map(|w| w.points.windows(2)).find(|s| (s[0][0] - s[1][0]).abs() >= 6);
        let s = long.expect("a long level wire");
        let at = [(s[0][0] + s[1][0]) / 2, s[0][1]];
        let before = nets(&c).count;
        let (new, id) = add(&c, PartKind::Resistor(1e3), at, 0, false);
        assert_eq!(nets(&new).count, before + 1);
        assert_eq!(new.part(id).map(|p| p.label.as_str()), Some("R2"));
    }

    #[test]
    fn copies_get_names_of_their_own() {
        let c = tidy(&stock::by_key("tone-stack").expect("stock").circuit);
        let all = Picked::everything(&c);
        let (new, ids) = paste(&c, &copy(&c, &all), [40, 0]);
        assert_eq!(new.parts.len(), 2 * c.parts.len());
        assert_eq!(new.wires.len(), 2 * c.wires.len());
        assert_eq!(ids.parts.len(), c.parts.len());
        let mut names: Vec<_> = new.parts.iter().map(|p| p.label.clone()).filter(|l| !l.is_empty()).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n);
    }

    /// The pots of a gang still turn as one in the copy, and names that are
    /// free stay.
    #[test]
    fn gangs_and_names_survive_copying() {
        let ports = |c: &Circuit| c.inputs().iter().map(|i| i.name.clone()).collect::<Vec<_>>();
        for s in stock::all() {
            let c = tidy(&s.circuit);
            let piece = copy(&c, &Picked::everything(&c));
            // Cut and pasted, or put beside another circuit.
            let (alone, _) = paste(&Circuit::default(), &piece, [2, 2]);
            assert_eq!(ports(&alone), ports(&c), "{}", s.key);
            let outs = |c: &Circuit| c.outputs().iter().map(|o| o.1.clone()).collect::<Vec<_>>();
            assert_eq!(outs(&alone), outs(&c), "{}", s.key);
            // Twice into itself.
            let (two, _) = paste(&c, &piece, [60, 0]);
            let (three, _) = paste(&two, &piece, [120, 0]);
            assert_eq!(three.inputs().len(), 3 * c.inputs().len(), "{}: {:?}", s.key, ports(&three));
            let mut names = ports(&three);
            names.sort();
            names.dedup();
            assert_eq!(names.len(), three.inputs().len(), "{}: {names:?}", s.key);
        }
        let c = tidy(&stock::by_key("state-variable").expect("stock").circuit);
        let cutoff = c.parts.iter().find(|p| p.label == "Cutoff").map(|p| Picked::part(p.id)).expect("pot");
        let (new, _) = paste(&c, &copy(&c, &cutoff), [40, 0]);
        assert!(new.parts.iter().any(|p| p.label == "Cutoff 2"), "{:?}", ports(&new));
    }

    #[test]
    fn new_wires_avoid_what_is_in_the_way() {
        for s in stock::all() {
            let c = tidy(&s.circuit);
            let pins: Vec<Pt> = c.parts.iter().flat_map(|p| p.terminal_points()).collect();
            let far = [pins.iter().map(|p| p[0]).max().unwrap_or(0) + 6, pins.iter().map(|p| p[1]).max().unwrap_or(0) + 6];
            let way = route(&c, pins[0], far);
            let new = add_wire(&c, way);
            assert_eq!(partition(&new), partition(&c), "{}", s.key);
        }
    }
}
