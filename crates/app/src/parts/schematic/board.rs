//! A circuit prepared for drawing: branches, nets, how currents spread over
//! the wires, junction dots, and places for the lettering.

use innards_circuit::model::Pt;
use innards_circuit::{Circuit, Netlist, Part, PartKind, nets};
use innards_ui::{Align, Painter, Rect, TextStyle, Vec2, rect, theme, vec2};

use super::tidy::tidy;
use super::value;

/// Drawing units per grid step.
pub const GRID: f32 = 16.0;

pub fn world(p: Pt) -> Vec2 {
    vec2(p[0] as f32 * GRID, p[1] as f32 * GRID)
}

/// The grid point nearest to `p`.
pub fn grid(p: Vec2) -> Pt {
    [(p.x / GRID).round() as i32, (p.y / GRID).round() as i32]
}

/// A sum of terminal currents.
type Mix = Vec<(usize, f32)>;

pub struct Branch {
    pub points: Vec<Vec2>,
    pub len: f32,
    pub net: usize,
    /// Current from the first to the last point.
    pub flow: Mix,
}

#[derive(Clone, Debug)]
pub struct Label {
    /// The whole block.
    pub rect: Rect,
    pub name: String,
    pub name_at: Rect,
    pub value: String,
    /// Where the value is written: it can be dragged and typed over.
    pub value_at: Rect,
    pub align: Align,
}

pub struct Board {
    /// The tidied circuit: `branches` match its wires.
    pub circuit: Circuit,
    pub nets: Netlist,
    /// Which net of the circuit as given each net here is, and how many it
    /// had: tidying may number them differently.
    pub source: (Vec<usize>, usize),
    /// First terminal of each part in flat lists of terminals.
    pub offsets: Vec<usize>,
    pub branches: Vec<Branch>,
    /// Current out of the wires into each ground symbol: (part, sum).
    pub grounds: Vec<(usize, Mix)>,
    pub junctions: Vec<(Vec2, usize)>,
    pub loose: Vec<Vec2>,
    /// From each terminal to the middle of its part: the parts seen from afar.
    pub stubs: Vec<[Vec2; 2]>,
    pub labels: Vec<Option<Label>>,
    /// Size of the lettering, 1 = normal.
    pub text: f32,
    /// Everything drawn, lettering included.
    pub bounds: Rect,
}

/// The area a symbol covers, in drawing units.
pub fn body(part: &Part) -> Rect {
    let (x, y): (f32, f32) = match part.kind {
        PartKind::OpAmp { .. } | PartKind::Ota { .. } => (2.2, 2.0),
        PartKind::Triode(_) => (1.9, 1.9),
        PartKind::Transformer { .. } => (1.5, 2.0),
        PartKind::Opto { .. } => (1.6, 1.6),
        PartKind::Resistor(_) | PartKind::Inductor(_) => (1.3, 0.5),
        PartKind::Pot { .. } | PartKind::Rheostat { .. } => (1.3, 0.9),
        PartKind::Capacitor(_) => (0.45, 0.85),
        PartKind::Diode(_) => (0.75, 0.75),
        PartKind::Ground | PartKind::Rail(_) => (0.95, 0.8),
        PartKind::Input { .. } | PartKind::Output { .. } => (0.75, 0.75),
        PartKind::Battery(_) => (0.9, 0.9),
        _ => (1.5, 1.5),
    };
    let (w, h) = if part.rot % 2 == 1 { (y, x) } else { (x, y) };
    Rect::from_center(world(part.at), 2.0 * w * GRID, 2.0 * h * GRID)
}

/// The area to grab a part by.
pub fn grip(part: &Part) -> Rect {
    let b = body(part);
    Rect::from_center(b.center(), b.w.max(1.5 * GRID), b.h.max(1.5 * GRID))
}

impl Board {
    pub fn new(circuit: &Circuit, p: &mut Painter) -> Board {
        let given = nets(circuit);
        let circuit = tidy(circuit);
        let nets = nets(&circuit);
        let mut source = vec![0; nets.count];
        for (new, old) in nets.terminals.iter().flatten().zip(given.terminals.iter().flatten()) {
            source[*new] = *old;
        }
        let offsets = nets.terminal_offsets();
        let (mut branches, joints) = wires(&circuit, &nets);
        let grounds = spread(&circuit, &offsets, &mut branches, &joints);
        let (junctions, loose) = dots(&circuit, &nets, &joints);
        let stub = |p: &Part| p.terminal_points().into_iter().map(|t| [world(t), world(p.at)]).collect::<Vec<_>>();
        let mut b = Board {
            stubs: circuit.parts.iter().flat_map(stub).collect(),
            labels: Vec::new(),
            text: 1.0,
            bounds: Rect::default(),
            circuit,
            nets,
            source: (source, given.count),
            offsets,
            branches,
            grounds,
            junctions,
            loose,
        };
        b.labels = letter(&b, p);
        b.bounds = b.extent();
        b
    }

    /// Set the lettering larger, to stay legible from afar.
    pub fn letter(&mut self, size: f32, p: &mut Painter) {
        if self.text != size {
            self.text = size;
            self.labels = letter(self, p);
        }
    }

    fn extent(&self) -> Rect {
        let parts = self.circuit.parts.iter().map(body);
        let ends = self.circuit.parts.iter().flat_map(|p| p.terminal_points()).map(world);
        let corners = self.branches.iter().flat_map(|b| b.points.iter().copied());
        let dots = ends.chain(corners).map(|p| Rect::from_center(p, 2.0, 2.0));
        let labels = self.labels.iter().flatten().map(|l| l.rect);
        parts.chain(dots).chain(labels).reduce(|a, b| a.union(b)).unwrap_or(rect(-160.0, -100.0, 320.0, 200.0))
    }

    pub fn terminals(&self) -> usize {
        self.nets.terminals.iter().map(Vec::len).sum()
    }

    /// The branch passing within `reach` of `p`, nearest first.
    pub fn branch_at(&self, p: Vec2, reach: f32) -> Option<usize> {
        let far = |b: &Branch| b.points.windows(2).map(|s| distance(p, s[0], s[1])).fold(f32::MAX, f32::min);
        let all = self.branches.iter().enumerate().map(|(i, b)| (i, far(b)));
        all.filter(|x| x.1 <= reach).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    }

    /// (part, terminal) near `p`.
    pub fn terminal_at(&self, p: Vec2, reach: f32) -> Option<(usize, usize)> {
        let all = self.circuit.parts.iter().enumerate();
        let all = all.flat_map(|(i, q)| q.terminal_points().into_iter().enumerate().map(move |(t, at)| (i, t, at)));
        let far = all.map(|(i, t, at)| (i, t, world(at).distance(p)));
        far.filter(|x| x.2 <= reach).min_by(|a, b| a.2.total_cmp(&b.2)).map(|x| (x.0, x.1))
    }
}

pub fn distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    let t = ((p - a).dot(d) / d.dot(d).max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + d * t)
}

/// Meeting points of branches, each with the terminals on it.
struct Joint {
    at: Pt,
    /// (branch, leaves here)
    ends: Vec<(usize, bool)>,
    /// (part, terminal)
    pins: Vec<(usize, usize)>,
}

fn wires(c: &Circuit, nets: &Netlist) -> (Vec<Branch>, Vec<Joint>) {
    let mut joints: Vec<Joint> = Vec::new();
    let find = |at: Pt, joints: &mut Vec<Joint>| {
        joints.iter().position(|j| j.at == at).unwrap_or_else(|| {
            joints.push(Joint { at, ends: vec![], pins: vec![] });
            joints.len() - 1
        })
    };
    for (i, p) in c.parts.iter().enumerate() {
        for (t, at) in p.terminal_points().into_iter().enumerate() {
            let j = find(at, &mut joints);
            joints[j].pins.push((i, t));
        }
    }
    let mut out = Vec::new();
    for (i, w) in c.wires.iter().enumerate() {
        for (at, leaves) in [(w.points.first(), true), (w.points.last(), false)] {
            if let Some(at) = at {
                let j = find(*at, &mut joints);
                joints[j].ends.push((i, leaves));
            }
        }
        let points: Vec<Vec2> = w.points.iter().map(|p| world(*p)).collect();
        let len = points.windows(2).map(|s| s[0].distance(s[1])).sum();
        out.push(Branch { points, len, net: nets.wires.get(i).copied().unwrap_or(0), flow: vec![] });
    }
    (out, joints)
}

/// Kirchhoff on the drawing: given the currents into all terminals, how much
/// runs along each branch? Where wires form loops they share the current as
/// if made of equal wire. Returns what each ground symbol takes.
fn spread(c: &Circuit, offsets: &[usize], branches: &mut [Branch], joints: &[Joint]) -> Vec<(usize, Mix)> {
    let n = joints.len();
    let mut ends = vec![(0, 0); branches.len()];
    for (j, joint) in joints.iter().enumerate() {
        for (b, leaves) in &joint.ends {
            if *leaves { ends[*b].0 = j } else { ends[*b].1 = j }
        }
    }
    // Pieces of drawing that hang together.
    let mut group: Vec<usize> = (0..n).collect();
    for _ in 0..n {
        let mut calm = true;
        for (a, b) in &ends {
            let least = group[*a].min(group[*b]);
            calm &= group[*a] == group[*b];
            (group[*a], group[*b]) = (least, least);
        }
        if calm {
            break;
        }
    }
    let is_ground = |j: usize| joints[j].pins.iter().any(|(p, _)| matches!(c.parts[*p].kind, PartKind::Ground));
    let mut taken = Vec::new();
    for g in 0..n {
        let all: Vec<usize> = (0..n).filter(|j| group[*j] == g).collect();
        if all.is_empty() {
            continue;
        }
        let sink = if all.iter().any(|j| is_ground(*j)) { None } else { all.first().copied() };
        let free: Vec<usize> = all.iter().copied().filter(|j| !is_ground(*j) && Some(*j) != sink).collect();
        let mine: Vec<usize> = (0..branches.len()).filter(|b| group[ends[*b].0] == g).collect();
        let place = |j: usize| free.iter().position(|f| *f == j);
        let m = free.len();
        let mut k = vec![vec![0.0f64; 2 * m]; m];
        for b in &mine {
            let y = 1.0 / branches[*b].len.max(1.0) as f64;
            let (p, q) = (place(ends[*b].0), place(ends[*b].1));
            for (x, z) in [(p, q), (q, p)] {
                if let Some(x) = x {
                    k[x][x] += y;
                    if let Some(z) = z {
                        k[x][z] -= y;
                    }
                }
            }
        }
        invert(&mut k);
        // A current into a terminal leaves the wires there.
        let volts = |j: usize| -> Vec<f64> {
            place(j).map_or(vec![0.0; m], |i| k[i][m..].iter().map(|v| -v).collect())
        };
        for b in &mine {
            let y = 1.0 / branches[*b].len.max(1.0) as f64;
            let (p, q) = (volts(ends[*b].0), volts(ends[*b].1));
            let mix = free.iter().enumerate().flat_map(|(i, j)| {
                let w = ((p[i] - q[i]) * y) as f32;
                joints[*j].pins.iter().filter(move |_| w.abs() > 1e-4).map(move |(part, t)| (offsets[*part] + t, w))
            });
            branches[*b].flow = mix.collect();
        }
        for j in all.iter().copied().filter(|j| is_ground(*j)) {
            let mut mix: Mix = Vec::new();
            for (b, leaves) in &joints[j].ends {
                let sign = if *leaves { -1.0 } else { 1.0 };
                mix.extend(branches[*b].flow.iter().map(|(t, w)| (*t, w * sign)));
            }
            mix.extend(joints[j].pins.iter().map(|(p, t)| (offsets[*p] + t, -1.0)));
            if let Some((p, _)) = joints[j].pins.iter().find(|(p, _)| matches!(c.parts[*p].kind, PartKind::Ground)) {
                taken.push((*p, mix));
            }
        }
    }
    taken
}

/// Gauss-Jordan: `k` holds a matrix and room for its inverse beside it.
fn invert(k: &mut [Vec<f64>]) {
    let n = k.len();
    for (i, row) in k.iter_mut().enumerate() {
        row[n + i] = 1.0;
    }
    for i in 0..n {
        let best = (i..n).max_by(|a, b| k[*a][i].abs().total_cmp(&k[*b][i].abs())).unwrap_or(i);
        k.swap(i, best);
        let d = k[i][i];
        if d.abs() < 1e-12 {
            continue;
        }
        k[i].iter_mut().for_each(|v| *v /= d);
        let row = k[i].clone();
        for (_, other) in k.iter_mut().enumerate().filter(|(j, _)| *j != i) {
            let f = other[i];
            if f != 0.0 {
                other.iter_mut().zip(&row).for_each(|(a, b)| *a -= f * b);
            }
        }
    }
}

fn dots(c: &Circuit, nets: &Netlist, joints: &[Joint]) -> (Vec<(Vec2, usize)>, Vec<Vec2>) {
    let net = |j: &Joint| match (j.pins.first(), j.ends.first()) {
        (Some((p, t)), _) => nets.terminals[*p][*t],
        (_, Some((w, _))) => nets.wires[*w],
        _ => 0,
    };
    // Symbols of one terminal sit on the wire, they don't branch off it.
    let weight = |j: &Joint| j.ends.len() + j.pins.len();
    let ground = |j: &Joint| j.pins.iter().all(|(p, _)| c.parts[*p].kind.terminals().len() == 1);
    let junctions = joints.iter().filter(|j| weight(j) > 2 && !(ground(j) && j.ends.len() < 2));
    let junctions = junctions.map(|j| (world(j.at), net(j))).collect();
    let loose = joints.iter().filter(|j| weight(j) == 1 && j.pins.is_empty()).map(|j| world(j.at)).collect();
    (junctions, loose)
}

pub fn name_style(size: f32) -> TextStyle {
    theme::small().size(8.5 * size)
}
pub fn value_style(size: f32) -> TextStyle {
    theme::number().size(9.0 * size)
}

/// Find a place for the lettering of every part where it covers nothing.
fn letter(b: &Board, p: &mut Painter) -> Vec<Option<Label>> {
    let parts = &b.circuit.parts;
    let bodies: Vec<Rect> = parts.iter().map(body).collect();
    let segments: Vec<Rect> = b
        .branches
        .iter()
        .flat_map(|b| b.points.windows(2))
        .map(|s| Rect::from_points(s[0], s[1]).inset(-1.0))
        .chain(parts.iter().zip(&bodies).flat_map(|(q, body)| {
            let c = body.center();
            q.terminal_points().into_iter().map(move |t| lead(world(t), c).inset(-1.0))
        }))
        .collect();
    let mut done: Vec<Rect> = Vec::new();
    let mut order: Vec<usize> = (0..parts.len()).collect();
    // Those with the least choice first.
    order.sort_by_key(|i| match parts[*i].kind {
        PartKind::Input { .. } | PartKind::Output { .. } | PartKind::Rail(_) => 0,
        PartKind::Pot { .. } => 1,
        _ => 2,
    });
    let mut out = vec![None; parts.len()];
    for i in order {
        let part = &parts[i];
        let (name, value) = wording(part);
        if name.is_empty() && value.is_empty() {
            continue;
        }
        let cost = |l: &Label| {
            let r = l.rect;
            let area = |o: &Rect| {
                let x = r.intersect(*o);
                if x.is_empty() { 0.0 } else { x.w * x.h + 6.0 }
            };
            let own = area(&bodies[i]) * 0.5;
            let others: f32 = bodies.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, b)| area(b)).sum();
            2.0 * segments.iter().map(area).sum::<f32>() + own + others + 3.0 * done.iter().map(area).sum::<f32>()
        };
        let mut best: Option<(f32, Label)> = None;
        for (rank, l) in candidates(part, &bodies[i], &name, &value, b.text, p).into_iter().enumerate() {
            let c = cost(&l) + rank as f32 * 2.5;
            if best.as_ref().is_none_or(|b| c < b.0) {
                best = Some((c, l));
            }
        }
        if let Some((_, l)) = best {
            done.push(l.rect.inset_xy(-2.0, 0.0));
            out[i] = Some(l);
        }
    }
    out
}

/// The line from a terminal to the edge of the symbol.
fn lead(t: Vec2, c: Vec2) -> Rect {
    let along = if (t.x - c.x).abs() > (t.y - c.y).abs() { vec2(c.x, t.y) } else { vec2(t.x, c.y) };
    Rect::from_points(t, t.lerp(along, 0.5))
}

fn wording(part: &Part) -> (String, String) {
    use innards_circuit::model::{BjtKind, DiodeKind};
    let value = match &part.kind {
        PartKind::Ground => return Default::default(),
        PartKind::Rail(_) => return (String::new(), value::text(&part.kind)),
        PartKind::Input { .. } | PartKind::Output { .. } => String::new(),
        PartKind::Npn(BjtKind::Germanium) | PartKind::Pnp(BjtKind::Germanium) | PartKind::Diode(DiodeKind::Germanium) => {
            "Ge".into()
        }
        k => value::text(k),
    };
    (part.label.clone(), value)
}

fn candidates(part: &Part, b: &Rect, name: &str, value: &str, size: f32, p: &mut Painter) -> Vec<Label> {
    let (ns, vs) = (name_style(size), value_style(size));
    let nw = if name.is_empty() { 0.0 } else { p.text_width(name, &ns) + 0.5 };
    let vw = if value.is_empty() { 0.0 } else { p.text_width(value, &vs) + 0.5 };
    let (height, space) = (10.5 * size, 4.0 * size);
    let single = nw == 0.0 || vw == 0.0;
    let one_line = |x: f32, y: f32| {
        let gap = if single { 0.0 } else { space };
        let r = rect(x, y, nw + gap + vw, height);
        let name_at = rect(x, y, nw, height);
        let value_at = rect(x + nw + gap, y, vw, height);
        Label { rect: r, name: name.into(), name_at, value: value.into(), value_at, align: Align::Left }
    };
    let two_lines = |x: f32, y: f32, align: Align| {
        let w = nw.max(vw);
        let r = rect(x, y, w, 2.0 * height);
        let inner = |own: f32, y: f32| match align {
            Align::Left => rect(x, y, own, height),
            Align::Center => rect(x + (w - own) / 2.0, y, own, height),
            Align::Right => rect(x + w - own, y, own, height),
        };
        let (name_at, value_at) = (inner(nw, y), inner(vw, y + height));
        Label { rect: r, name: name.into(), name_at, value: value.into(), value_at, align }
    };
    let total = nw + vw + if single { 0.0 } else { space };
    let widest = nw.max(vw);
    let c = b.center();
    let (above, below) = (b.y - height - 1.5, b.bottom() + 1.5);
    let (right, left) = (b.right() + 4.0, b.x - 4.0);
    let side = |align: Align, dy: f32| {
        let x = if align == Align::Left { right } else { left - if single { total } else { widest } };
        if single { one_line(x, c.y - height / 2.0 + dy) } else { two_lines(x, c.y - height + dy, align) }
    };
    let (l, r) = (side(Align::Right, 0.0), side(Align::Left, 0.0));
    let (t, u) = (one_line(c.x - total / 2.0, above), one_line(c.x - total / 2.0, below));
    if matches!(part.kind, PartKind::Input { .. }) {
        return vec![if part.flip { r } else { l }, t, u];
    }
    if matches!(part.kind, PartKind::Output { .. }) {
        return vec![if part.flip { l } else { r }, t, u];
    }
    if matches!(part.kind, PartKind::Rail(_)) {
        let down = part.place([0, 1])[1] > part.at[1];
        return if down { vec![t, r, l] } else { vec![u, r, l] };
    }
    let mut v = Vec::new();
    let upright = part.terminal_points().iter().map(|t| t[1]).max() > part.terminal_points().iter().map(|t| t[1]).min();
    let wide = matches!(part.kind, PartKind::OpAmp { .. } | PartKind::Ota { .. });
    if wide || !upright || matches!(part.kind, PartKind::Pot { .. } if part.rot.is_multiple_of(2)) {
        v.extend([t, u, r, l]);
        if !single {
            v.push(two_lines(c.x - widest / 2.0, above - height, Align::Center));
            v.push(two_lines(c.x - widest / 2.0, below, Align::Center));
        }
    } else {
        v.extend([r, l]);
        for dy in [-14.0, 14.0, -24.0, 24.0, -36.0, 36.0] {
            v.extend([side(Align::Left, dy), side(Align::Right, dy)]);
        }
        v.extend([t, u]);
    }
    for (x, align) in [(b.right() - 2.0, Align::Left), (b.x + 2.0 - total, Align::Right)] {
        for y in [above, below] {
            let mut l = one_line(x, y);
            l.align = align;
            v.push(l);
        }
    }
    for lift in [height, 2.0 * height, 3.0 * height] {
        v.extend([one_line(c.x - total / 2.0, above - lift), one_line(c.x - total / 2.0, below + lift)]);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_circuit::{CircuitSim, stock};

    fn board(c: &Circuit) -> Board {
        Board::new(c, &mut Painter::new().expect("painter"))
    }

    /// At every meeting point as much flows in as out.
    #[test]
    fn wire_currents_obey_kirchhoff() {
        for s in stock::all() {
            let b = board(&s.circuit);
            let sim = CircuitSim::new(&b.circuit, 48e3, 1).expect("solvable");
            let amps = sim.terminal_currents();
            let sum = |m: &Mix| m.iter().map(|(t, w)| amps[*t] * w).sum::<f32>();
            let flows: Vec<f32> = b.branches.iter().map(|b| sum(&b.flow)).collect();
            let (_, joints) = wires(&b.circuit, &b.nets);
            let top = amps.iter().fold(1e-6f32, |m, a| m.max(a.abs()));
            for j in &joints {
                let wired: f32 = j.ends.iter().map(|(w, leaves)| if *leaves { flows[*w] } else { -flows[*w] }).sum();
                let into_parts: f32 = j.pins.iter().map(|(p, t)| amps[b.offsets[*p] + t]).sum();
                let ground = b.grounds.iter().find(|(p, _)| j.pins.iter().any(|q| q.0 == *p));
                let into_ground = ground.map_or(0.0, |g| sum(&g.1));
                let left = wired + into_parts + into_ground;
                assert!(left.abs() < 2e-3 * top + 1e-9, "{}: {left} of {top} at {:?}", s.key, j.at);
            }
        }
    }

    #[test]
    fn lettering_of_stock_circuits_is_legible() {
        for s in stock::all() {
            let b = board(&s.circuit);
            let labels: Vec<&Label> = b.labels.iter().flatten().collect();
            for (i, l) in labels.iter().enumerate() {
                for m in &labels[..i] {
                    let x = l.rect.intersect(m.rect);
                    assert!(x.w <= 0.5 || x.h <= 0.5, "{}: {} covers {}", s.key, l.name, m.name);
                }
                let crossed = b.branches.iter().flat_map(|b| b.points.windows(2)).any(|w| {
                    let x = Rect::from_points(w[0], w[1]).inset(-0.5).intersect(l.rect.inset(1.0));
                    x.w > 0.0 && x.h > 0.0
                });
                assert!(!crossed, "{}: a wire runs through {} {}", s.key, l.name, l.value);
            }
        }
    }
}
