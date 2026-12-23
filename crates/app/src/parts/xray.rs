//! A patch with all its insides laid out at once: every sub-patch is opened
//! in place, one plane further back. For the start screen and small
//! pictures; the patch view has its own layout.

use std::sync::Arc;

use innards_circuit::{Circuit, PartKind};
use innards_engine::{Node, NodeId, NodeKind, Patch, Prim, layout, level_key, node_key};
use innards_ui::{Color, Icon, Painter, Rect, Vec2, rect, theme, vec2};

/// What stands at a place.
#[derive(Clone, Debug)]
pub enum Thing {
    /// The frame of an opened sub-patch.
    Frame(String),
    Chip(Icon),
    /// A knob and its position, 0..1.
    Knob(f32),
    /// Arithmetic and voice sources.
    Dot,
    /// Where cables go through a frame.
    Port,
    Board(Arc<Circuit>),
}

#[derive(Clone, Debug)]
pub struct Part {
    pub thing: Thing,
    pub at: Rect,
    /// 0 is the outermost plane.
    pub plane: u8,
    /// First output, as the engine names it.
    pub signal: (u64, usize),
}

#[derive(Clone, Copy, Debug)]
pub struct Wire {
    pub from: Vec2,
    pub to: Vec2,
    pub plane: u8,
    pub signal: (u64, usize),
}

/// Everything in one coordinate system starting at (0, 0).
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub parts: Vec<Part>,
    pub wires: Vec<Wire>,
    pub size: Vec2,
    /// Heights of the patch's own inputs and outputs.
    pub inputs: Vec<f32>,
    pub outputs: Vec<f32>,
}

/// Units per step of a schematic's grid.
pub const GRID: f32 = 7.0;
const PAD: Vec2 = vec2(26.0, 26.0);

struct Laid {
    size: [f32; 2],
    inside: Option<Plan>,
}

/// Open `p` down to `depth` further levels.
pub fn plan(p: &Patch, depth: u8) -> Plan {
    level(p, &mut Vec::new(), 0, depth)
}

fn level(p: &Patch, path: &mut Vec<NodeId>, plane: u8, depth: u8) -> Plan {
    let laid: Vec<(NodeId, Laid)> = p
        .nodes
        .iter()
        .filter(|n| !matches!(n.kind, NodeKind::Prim(Prim::Const(_))))
        .map(|n| {
            let inside = match &n.kind {
                NodeKind::Sub(s) if depth > 0 => {
                    path.push(n.id);
                    let l = level(s, path, plane + 1, depth - 1);
                    path.pop();
                    Some(l)
                }
                _ => None,
            };
            let size = inside.as_ref().map_or_else(|| size_of(&n.kind), |i| [i.size.x + PAD.x * 2.0, i.size.y + PAD.y * 2.0]);
            (n.id, Laid { size, inside })
        })
        .collect();
    let find = |id: NodeId| laid.iter().find(|l| l.0 == id).map(|l| &l.1);
    let port_y = |n: &Node, port: usize, input: bool| -> f32 {
        let Some(l) = find(n.id) else { return 0.0 };
        if let Some(i) = &l.inside {
            let ys = if input { &i.inputs } else { &i.outputs };
            return PAD.y + ys.get(port).copied().unwrap_or(i.size.y / 2.0);
        }
        let count = if input { n.kind.num_inputs() } else { n.kind.num_outputs() };
        l.size[1] * (port as f32 + 1.0) / (count as f32 + 1.0)
    };
    let places = layout(p, &|n| find(n.id).map(|l| l.size), &port_y);

    let lo = places.values().fold(vec2(f32::MAX, f32::MAX), |m, q| vec2(m.x.min(q[0]), m.y.min(q[1])));
    let mut out = Plan::default();
    let key = level_key(path);
    let at = |id: NodeId| places.get(&id).map(|q| vec2(q[0], q[1]) - lo);
    let ports = |v: &[String]| vec![0.0; v.len()];
    (out.inputs, out.outputs) = (ports(&p.inputs), ports(&p.outputs));
    for n in &p.nodes {
        let (Some(pos), Some(l)) = (at(n.id), find(n.id)) else { continue };
        let r = rect(pos.x, pos.y, l.size[0], l.size[1]);
        out.size = vec2(out.size.x.max(r.right()), out.size.y.max(r.bottom()));
        match n.kind {
            NodeKind::Input(i) if i < out.inputs.len() => out.inputs[i] = r.center().y,
            NodeKind::Output(i) if i < out.outputs.len() => out.outputs[i] = r.center().y,
            _ => {}
        }
        out.parts.push(Part { thing: thing_of(n), at: r, plane, signal: (node_key(key, n.id), 0) });
        if let Some(i) = &l.inside {
            let off = pos + PAD;
            let moved = |q: &Part| Part { at: q.at.translate(off), ..q.clone() };
            out.parts.extend(i.parts.iter().map(moved));
            out.wires.extend(i.wires.iter().map(|w| Wire { from: w.from + off, to: w.to + off, ..*w }));
        }
    }
    for e in &p.edges {
        let ends = (p.node(e.from.node), p.node(e.to.node), at(e.from.node), at(e.to.node));
        let (Some(a), Some(b), Some(pa), Some(pb)) = ends else { continue };
        let from = pa + vec2(find(a.id).map_or(0.0, |l| l.size[0]), port_y(a, e.from.port, false));
        let to = pb + vec2(0.0, port_y(b, e.to.port, true));
        out.wires.push(Wire { from, to, plane, signal: (node_key(key, a.id), e.from.port) });
    }
    out
}

fn size_of(k: &NodeKind) -> [f32; 2] {
    let ports = k.num_inputs().max(k.num_outputs()) as f32;
    match k {
        NodeKind::Prim(Prim::Param(_)) => [26.0, 26.0],
        NodeKind::Prim(Prim::Kernel(_)) => [74.0, (18.0 + 11.0 * ports).max(46.0)],
        NodeKind::Prim(Prim::Circuit { circuit, .. }) => {
            let b = board(circuit);
            [b.w * GRID, b.h * GRID]
        }
        NodeKind::Prim(_) => [16.0, 16.0],
        NodeKind::Sub(_) => [96.0, (24.0 + 11.0 * ports).max(56.0)],
        NodeKind::Input(_) | NodeKind::Output(_) => [8.0, 8.0],
    }
}

/// Extent of a schematic on its grid, with a margin.
pub fn board(c: &Circuit) -> Rect {
    let points = c.parts.iter().flat_map(|p| p.terminal_points()).chain(c.wires.iter().flat_map(|w| w.points.clone()));
    let (mut lo, mut hi) = ([i32::MAX; 2], [i32::MIN; 2]);
    for q in points {
        lo = [lo[0].min(q[0]), lo[1].min(q[1])];
        hi = [hi[0].max(q[0]), hi[1].max(q[1])];
    }
    if lo[0] > hi[0] {
        return rect(0.0, 0.0, 12.0, 8.0);
    }
    rect(lo[0] as f32 - 2.0, lo[1] as f32 - 2.0, (hi[0] - lo[0]) as f32 + 4.0, (hi[1] - lo[1]) as f32 + 4.0)
}

fn thing_of(n: &Node) -> Thing {
    match &n.kind {
        NodeKind::Sub(_) => Thing::Frame(n.label.clone()),
        NodeKind::Input(_) | NodeKind::Output(_) => Thing::Port,
        NodeKind::Prim(Prim::Param(s)) => {
            let span = (s.max - s.min).abs().max(1e-9);
            Thing::Knob(((s.default - s.min) / span).clamp(0.0, 1.0))
        }
        NodeKind::Prim(Prim::Kernel(k)) => Thing::Chip(kernel_icon(&k.kind)),
        NodeKind::Prim(Prim::Circuit { circuit, .. }) => Thing::Board(circuit.clone()),
        NodeKind::Prim(_) => Thing::Dot,
    }
}

/// Icon for a native part by its kind.
pub fn kernel_icon(kind: &str) -> Icon {
    match kind {
        "osc" | "op" | "fm4" | "additive" | "wavetable" | "supersaw" => Icon::Saw,
        "adsr" | "ahd" | "follow" => Icon::Envelope,
        "lfo" => Icon::Sine,
        "noise" | "chaos" | "click" => Icon::Noise,
        "ladder" | "svf" | "acid" | "comb" | "morph" | "formant" | "allpass" => Icon::Fx,
        "eq8" | "eqband" | "tilt" | "crossover" | "dcblock" => Icon::Mixer,
        "steps" | "slicer" | "quantize" | "instep" => Icon::Steps,
        "sampler" | "granular" => Icon::Waveform,
        "piano" | "epiano" | "string" | "modal" | "membrane" | "reed" | "bow" | "flute" => Icon::Piano,
        "singer" | "words" | "cords" | "throat" | "vocoder" | "autotune" | "harmony" | "robot" => Icon::Voice,
        "delay" | "tapedeck" => Icon::Clock,
        "sat" | "clipper" => Icon::Diode,
        _ => Icon::Chip,
    }
}

/// A schematic symbol in thin lines; `place` maps the grid to the screen.
pub fn symbol(p: &mut Painter, part: &innards_circuit::Part, place: &impl Fn(f32, f32) -> Vec2, ink: Color) {
    let ends = part.terminal_points();
    let at = |q: &[i32; 2]| place(q[0] as f32, q[1] as f32);
    let mid = place(part.at[0] as f32, part.at[1] as f32);
    let line = |p: &mut Painter, a: Vec2, b: Vec2| p.line(a, b, (0.9, ink));
    match (&part.kind, &ends[..]) {
        (PartKind::Resistor(_) | PartKind::Rheostat { .. } | PartKind::Pot { .. }, [a, .., b]) => {
            let (a, b) = (at(a), at(b));
            let n = (b - a).perp() * 0.16;
            let zig = [0.0, 0.2, 0.26, 0.38, 0.5, 0.62, 0.74, 0.8, 1.0].map(|t| (t, a.lerp(b, t)));
            let side = [0.0, 0.0, 1.0, -1.0, 1.0, -1.0, 1.0, 0.0, 0.0];
            let pts: Vec<Vec2> = zig.iter().zip(side).map(|((_, q), s)| *q + n * s).collect();
            p.polyline(&pts, (0.9, ink));
        }
        (PartKind::Capacitor(_), [a, b]) => {
            let (a, b) = (at(a), at(b));
            let n = (b - a).perp() * 0.24;
            for (from, t) in [(a, 0.44), (b, 0.56)] {
                let c = a.lerp(b, t);
                line(p, from, c);
                p.line(c - n, c + n, (1.2, ink));
            }
        }
        (PartKind::Diode(_), [a, b]) => {
            let (a, b) = (at(a), at(b));
            let n = (b - a).perp() * 0.2;
            let (u, v) = (a.lerp(b, 0.34), a.lerp(b, 0.66));
            line(p, a, b);
            p.polygon(&[u - n, u + n, v], ink);
            line(p, v - n, v + n);
        }
        (PartKind::Ground, [a]) => {
            let a = at(a);
            line(p, a, mid);
            for (i, w) in [0.9, 0.55, 0.2].iter().enumerate() {
                let y = i as f32 * 0.4;
                let c = [part.at[0] as f32, part.at[1] as f32 + y];
                line(p, place(c[0] - w, c[1]), place(c[0] + w, c[1]));
            }
        }
        _ => {
            for e in &ends {
                line(p, mid, at(e));
            }
            let r = mid.distance(place(part.at[0] as f32 + 0.9, part.at[1] as f32));
            p.disc(mid, r, theme::FILM.alpha(0.8), 0.9, ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_patches_lie_inside_their_frames() {
        let p = crate::fixture::synth();
        let x = plan(&p, 3);
        let (i, frame) = x.parts.iter().enumerate().find(|(_, q)| matches!(q.thing, Thing::Frame(_))).expect("a sub");
        assert_eq!(frame.plane, 0);
        let inside: Vec<_> = x.parts[i + 1..].iter().take_while(|q| q.plane == 1).collect();
        assert!(inside.len() > 4);
        for q in inside {
            assert!(frame.at.union(q.at) == frame.at, "{:?} {:?}", frame.at, q.at);
        }
        assert!(x.parts.iter().all(|q| q.at.right() <= x.size.x + 0.1 && q.at.x >= 0.0));
    }
}
