//! The wiring under a faceplate: the real patch, laid out once, drawn
//! faintly with its live signals. Knobs are where they are on the plate, so
//! every one is visibly soldered to what it changes.

use std::collections::{HashMap, HashSet};

use innards_engine::{Node, NodeId, NodeKind, ParamSpec, Patch, Prim, layout, level_key, node_key};
use innards_ui::theme::{self, Hue};
use innards_ui::{Cable, CableKind, Icon, Rect, Ui, Vec2, rect, vec2};

use crate::desk::Desk;

/// Size of a chip.
const CHIP: Vec2 = Vec2 { x: 26.0, y: 18.0 };

/// Signals recorded per plate; the rest of the cables are drawn still.
const LIVE: usize = 14;
const SAMPLES: usize = 160;

pub struct Wiring {
    boxes: Vec<Box_>,
    wires: Vec<Wire>,
    /// Knob → box.
    leads: Vec<(usize, usize)>,
    /// Signals of the wires, the most interesting ones first.
    signals: Vec<(u64, usize)>,
    /// What goes in and out, for the cables between devices.
    pub output: Option<(u64, usize)>,
    pub input: Option<(u64, usize)>,
}

struct Box_ {
    /// In the unit square.
    at: Vec2,
    look: Look,
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Chip(Icon),
    /// Arithmetic.
    Dot,
    /// Edge of the plate.
    Left,
    Right,
}

struct Wire {
    from: usize,
    to: usize,
    /// Index into `signals`.
    signal: usize,
}

fn look(kind: &NodeKind) -> Option<Look> {
    Some(match kind {
        NodeKind::Input(_) => Look::Left,
        NodeKind::Output(_) => Look::Right,
        NodeKind::Prim(Prim::Param(_) | Prim::Const(_)) => return None,
        NodeKind::Prim(Prim::Circuit { .. }) => Look::Chip(Icon::Circuit),
        NodeKind::Prim(Prim::Kernel(k)) => Look::Chip(kernel_icon(&k.kind)),
        NodeKind::Prim(_) => Look::Dot,
        NodeKind::Sub(p) => Look::Chip(sub_icon(p)),
    })
}

/// A picture for a chip by what it does.
pub fn kernel_icon(kind: &str) -> Icon {
    let group = innards_dsp::kernel::find(kind).map_or("", |d| d.group);
    match kind {
        "osc" | "op" | "fm4" | "wavetable" | "additive" | "supersaw" => Icon::Sine,
        "noise" | "chaos" => Icon::Noise,
        "adsr" | "ahd" | "env.points" | "follow" => Icon::Envelope,
        "steps" | "s&h" => Icon::Steps,
        "lfo" => Icon::Sine,
        "singer" | "words" | "cords" | "throat" | "robot" | "autotune" | "harmony" | "vocoder" => Icon::Voice,
        "sampler" | "slicer" | "granular" | "tapedeck" | "convolve" => Icon::Waveform,
        "delay" | "echo" | "multitap" => Icon::Clock,
        _ => match group {
            "filter" => Icon::Automation,
            "dynamics" => Icon::Fader,
            "space" => Icon::Layers,
            "distortion" => Icon::Diode,
            _ => Icon::Chip,
        },
    }
}

fn sub_icon(p: &Patch) -> Icon {
    let chip = p.nodes.iter().find_map(|n| match &n.kind {
        NodeKind::Prim(Prim::Kernel(k)) => Some(kernel_icon(&k.kind)),
        NodeKind::Prim(Prim::Circuit { .. }) => Some(Icon::Circuit),
        _ => None,
    });
    let inner = || p.nodes.iter().any(|n| matches!(n.kind, NodeKind::Sub(_)));
    chip.unwrap_or(if inner() { Icon::Cable } else { Icon::Knob })
}

fn knobs_in(p: &Patch, out: &mut HashSet<String>) {
    for n in &p.nodes {
        match &n.kind {
            NodeKind::Prim(Prim::Param(s)) => {
                out.insert(s.name.clone());
            }
            NodeKind::Sub(c) => knobs_in(c, out),
            _ => {}
        }
    }
}

impl Wiring {
    pub fn of(p: &Patch, specs: &[ParamSpec]) -> Self {
        let shown: Vec<(&Node, Look)> = p.nodes.iter().filter_map(|n| Some((n, look(&n.kind)?))).collect();
        let size = |n: &Node| match look(&n.kind)? {
            Look::Dot => Some([24.0, 24.0]),
            _ => Some([64.0, 40.0]),
        };
        let port = |n: &Node, i: usize, input: bool| {
            let count = if input { n.kind.num_inputs() } else { n.kind.num_outputs() }.max(1) as f32;
            let h = size(n).map_or(0.0, |s| s[1]);
            h * (i as f32 + 0.5) / count
        };
        let placed = shown.iter().all(|(n, _)| n.pos.is_some());
        let auto = if placed { HashMap::new() } else { layout(p, &size, &port) };
        let at = |n: &Node| {
            let pos = if placed { n.pos } else { auto.get(&n.id).copied() }.unwrap_or_default();
            let s = size(n).unwrap_or_default();
            vec2(pos[0] + s[0] * 0.5, pos[1] + s[1] * 0.5)
        };
        let points: Vec<Vec2> = shown.iter().map(|(n, _)| at(n)).collect();
        let span = |f: fn(&Vec2) -> f32| {
            let (a, b) = points.iter().fold((f32::MAX, f32::MIN), |m, p| (m.0.min(f(p)), m.1.max(f(p))));
            (a, (b - a).max(1.0))
        };
        let ((x0, w), (y0, h)) = (span(|p| p.x), span(|p| p.y));
        let boxes: Vec<Box_> = shown
            .iter()
            .zip(&points)
            .map(|((_, look), p)| Box_ { at: vec2((p.x - x0) / w, (p.y - y0) / h), look: *look })
            .collect();
        let index: HashMap<NodeId, usize> = shown.iter().enumerate().map(|(i, (n, _))| (n.id, i)).collect();

        let key = |id| node_key(level_key(&[]), id);
        // Chips have more to tell than sums and products.
        let mut signals: Vec<(u64, usize)> = Vec::new();
        for wanted in [true, false] {
            for e in &p.edges {
                let Some(&i) = index.get(&e.from.node) else { continue };
                let s = (key(e.from.node), e.from.port);
                if (boxes[i].look != Look::Dot) == wanted && !signals.contains(&s) {
                    signals.push(s);
                }
            }
        }
        let mut wires = Vec::new();
        let mut leads = Vec::new();
        let lead = |leads: &mut Vec<(usize, usize)>, name: &str, to: usize| {
            if let Some(k) = specs.iter().position(|s| s.name == name)
                && !leads.contains(&(k, to))
            {
                leads.push((k, to));
            }
        };
        for e in &p.edges {
            let Some(&to) = index.get(&e.to.node) else { continue };
            match (index.get(&e.from.node), p.node(e.from.node).map(|n| &n.kind)) {
                (Some(&from), _) => {
                    let s = (key(e.from.node), e.from.port);
                    if let Some(signal) = signals.iter().position(|q| *q == s) {
                        wires.push(Wire { from, to, signal });
                    }
                }
                (None, Some(NodeKind::Prim(Prim::Param(s)))) => lead(&mut leads, &s.name, to),
                _ => {}
            }
        }
        for (i, (n, _)) in shown.iter().enumerate() {
            if let NodeKind::Sub(c) = &n.kind {
                let mut names = HashSet::new();
                knobs_in(c, &mut names);
                names.iter().for_each(|s| lead(&mut leads, s, i));
            }
        }
        leads.sort_unstable();
        let end = |want: fn(&NodeKind) -> bool| p.nodes.iter().find(|n| want(&n.kind));
        let out = end(|k| matches!(k, NodeKind::Output(0)));
        let out = out.and_then(|n| p.edges.iter().find(|e| e.to.node == n.id));
        Self {
            boxes,
            wires,
            leads,
            signals,
            output: out.map(|e| (key(e.from.node), e.from.port)),
            input: end(|k| matches!(k, NodeKind::Input(0))).map(|n| (key(n.id), 0)),
        }
    }

    /// Where the boxes go on a plate of this size: as the patch is laid out,
    /// but out from behind displays and knobs. Relative to `body`.
    pub fn arrange(&self, body: Vec2, taken: &[Rect]) -> Vec<Vec2> {
        const STEP: f32 = 6.0;
        let area = rect(26.0, 14.0, body.x - 52.0, body.y - 28.0);
        let mut out: Vec<Vec2> = self.boxes.iter().map(|b| area.at(b.at.x, b.at.y)).collect();
        let mut order: Vec<usize> = (0..out.len()).filter(|i| matches!(self.boxes[*i].look, Look::Chip(_))).collect();
        order.sort_by(|a, b| out[*a].x.total_cmp(&out[*b].x));
        order.extend((0..out.len()).filter(|i| self.boxes[*i].look == Look::Dot));
        let mut taken = taken.to_vec();
        for i in order {
            let (w, h) = if self.boxes[i].look == Look::Dot { (7.0, 7.0) } else { (CHIP.x + 4.0, CHIP.y + 4.0) };
            let want = out[i];
            let mut best = (f32::MAX, want);
            for y in 0..=((body.y - h) / STEP) as usize {
                for x in 0..=((body.x - w - 16.0) / STEP) as usize {
                    let c = vec2(8.0 + w * 0.5 + x as f32 * STEP, h * 0.5 + y as f32 * STEP);
                    // Order from left to right tells the story, so moving
                    // up and down is cheaper.
                    let far = (c.x - want.x).abs() * 2.0 + (c.y - want.y).abs();
                    let r = Rect::from_center(c, w, h);
                    if far < best.0 && taken.iter().all(|t| t.intersect(r).is_empty()) {
                        best = (far, c);
                    }
                }
            }
            out[i] = best.1;
            taken.push(Rect::from_center(out[i], w, h));
        }
        out
    }

    /// `at`: from [`Self::arrange`]. `knobs`: where the controls sit on the plate, by index into the
    /// specs. `y` is the height of the jacks.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, ui: &mut Ui, desk: &mut Desk, device: u64, r: Rect, y: f32, at: &[Vec2], knobs: &[Option<Vec2>], hue: Hue) {
        let info: Vec<Option<innards_engine::Signal>> = match desk.studio.device(device) {
            Some(h) => self.signals.iter().map(|s| h.info().signals.get(s).map(|t| t.signal)).collect(),
            None => vec![None; self.signals.len()],
        };
        let place = |i: usize| match self.boxes[i].look {
            Look::Left => vec2(r.x, y),
            Look::Right => vec2(r.right(), y),
            _ => r.min() + at[i],
        };
        let half = |b: &Box_| match b.look {
            Look::Chip(_) => 13.0,
            Look::Dot => 2.5,
            _ => 0.0,
        };
        let hair = ui.p.hair();
        for (k, to) in &self.leads {
            let Some(Some(from)) = knobs.get(*k) else { continue };
            let to = place(*to) - vec2(half(&self.boxes[*to]), 0.0);
            // A quiet lead from the knob: a value, not a sound.
            let bend = vec2((to.x - from.x).abs().max(30.0) * 0.4, 0.0);
            let s = innards_ui::Stroke::new(1.0, theme::BONE_FAINT.alpha(0.8)).dotted(4.0);
            ui.p.bezier(*from, *from + bend, to - bend, to, s);
        }
        let mut samples = [0.0f32; SAMPLES];
        let mut last = usize::MAX;
        let mut loud = false;
        for w in &self.wires {
            if w.signal != last {
                last = w.signal;
                loud = w.signal < LIVE && desk.probe(device, self.signals[w.signal], &mut samples);
                if loud {
                    level(&mut samples);
                }
            }
            let (a, b) = (&self.boxes[w.from], &self.boxes[w.to]);
            let kind = match info[w.signal] {
                Some(innards_engine::Signal::Poly) => CableKind::Poly,
                Some(innards_engine::Signal::Mono) => CableKind::Mono,
                Some(innards_engine::Signal::Const) => CableKind::Constant,
                _ => CableKind::Unused,
            };
            let (from, to) = (place(w.from) + vec2(half(a), 0.0), place(w.to) - vec2(half(b), 0.0));
            let signal: &[f32] = if loud { &samples } else { &[] };
            Cable::new(from, to, hue).kind(kind).signal(signal).reach(260.0).swing(4.0).width(1.0).draw(&mut ui.p);
        }
        for (i, b) in self.boxes.iter().enumerate() {
            let c = place(i);
            match b.look {
                Look::Chip(icon) => {
                    let body = Rect::from_center(c, CHIP.x, CHIP.y);
                    ui.p.plate(body, 3.0, theme::PLATE, hair.max(0.75), theme::BONE_DIM.alpha(0.8));
                    ui.p.icon(icon, c, 11.0, theme::BONE);
                }
                Look::Dot => ui.p.disc(c, 2.5, theme::PLATE, 1.0, theme::BONE_DIM),
                _ => {}
            }
        }
    }
}

/// Bring a signal to about ±1 for drawing: notes and Hertz are as welcome as
/// sound, and quiet still looks quieter than loud.
pub fn level(x: &mut [f32]) {
    let n = x.len().max(1) as f32;
    let mean = x.iter().sum::<f32>() / n;
    let peak = x.iter().fold(0.0f32, |m, v| m.max((v - mean).abs()));
    let k = if peak > 1.0 { 1.0 / peak } else { 1.0 / (0.35 + 0.65 * peak) };
    for v in x {
        *v = (*v - mean) * k;
    }
}
