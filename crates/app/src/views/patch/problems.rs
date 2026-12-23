//! What the compiler says, in kind words, with a way out.

use std::collections::HashSet;

use innards_engine::{Edge, NodeId, NodeKind, Patch, Port, Prim, find_by_labels, patch_at};
use innards_ui::theme;
use innards_ui::widgets::Button;
use innards_ui::{Align, Icon, Rect, Ui, rect, vec2};

use super::actions::Do;
use super::{Here, PatchView, edits};
use crate::desk::Desk;

pub(super) struct Problem {
    pub text: String,
    /// Nodes of the level being shown.
    pub nodes: HashSet<NodeId>,
    pub fix: Option<(&'static str, Do)>,
    /// It is somewhere else.
    pub elsewhere: Option<Vec<NodeId>>,
}

/// A device that made far too much noise a moment ago.
#[derive(Clone, Copy)]
pub(super) struct Trouble {
    device: u64,
    /// The loudest it got; 0 if it ran away beyond all numbers.
    peak: f32,
    seen: f64,
}

/// How long it is talked about after it has calmed down.
const TALK: f64 = 6.0;

/// How far beyond full scale; 0 stands for beyond all numbers.
fn how_loud(peak: f32) -> String {
    if peak == 0.0 || peak >= 1000.0 {
        "without end".into()
    } else {
        format!("{} too loud", innards_ui::widgets::Unit::Db.format(20.0 * peak.max(1.0).log10()))
    }
}

/// A multiplier that brings this peak back below full scale.
fn down_from(peak: f32) -> f32 {
    10f32.powf((-peak.log10() - 0.5).floor()).max(1e-4)
}

/// The cables that leave the device.
fn way_out(root: &Patch) -> Vec<Edge> {
    root.edges.iter().copied().filter(|e| root.node(e.to.node).is_some_and(|n| matches!(n.kind, NodeKind::Output(_)))).collect()
}

/// What [`held_down`] remembers of a device.
struct Heard {
    /// Its peak, and when it was heard.
    last: Option<(f32, f64)>,
    mended: f64,
}

impl Default for Heard {
    fn default() -> Self {
        Self { last: None, mended: -10.0 }
    }
}

/// The peak of a device that is held down for being far too loud, or was a
/// moment ago; 0 if it grew beyond all numbers. For everywhere else than its
/// wiring, which knows the same.
pub fn held_down(ui: &mut Ui, desk: &Desk, device: u64) -> Option<f32> {
    let id = innards_ui::Id::new(("held down", device));
    let now = ui.time();
    let t = desk.studio.device(device).map(|h| h.trouble()).unwrap_or_default();
    let m = ui.state::<Heard>(id);
    m.last = m.last.filter(|l| now - l.1 < TALK);
    if (t.hot > 0.0 || t.lost) && now >= m.mended + 1.0 {
        m.last = Some((t.hot.max(m.last.map_or(0.0, |l| l.0)), now));
    }
    m.last.map(|l| l.0).filter(|_| desk.studio.error(device).is_none())
}

/// What to say about a device that is held down, and what helps.
pub fn loudness(root: &Patch, peak: f32) -> (String, Option<&'static str>) {
    if looping(root, &mut vec![]).is_some() {
        return (format!("A loop inside grew {}, so it is held down.", how_loud(peak)), Some("Tame the loop"));
    }
    if peak == 0.0 {
        return ("Something inside went beyond all numbers and began again.".into(), None);
    }
    let fix = (!way_out(root).is_empty()).then_some("Turn it down");
    (format!("This is {}, so it is held down.", how_loud(peak)), fix)
}

/// Do what [`loudness`] offers, without looking at the wiring.
pub fn calm(ui: &mut Ui, desk: &mut Desk, device: u64, peak: f32) {
    let Some(mut root) = desk.p.device(device).map(|d| d.1.patch.clone()) else { return };
    let path = looping(&root, &mut vec![]);
    let (what, prim, by) = match path {
        Some(_) => ("Tame the loop", Prim::Tanh, None),
        None => ("Turn it down", Prim::Mul, Some(down_from(peak))),
    };
    let Some(p) = innards_engine::patch_at_mut(&mut root, &path.unwrap_or_default()) else { return };
    let cables = if by.is_some() { way_out(p) } else { back_edges(p) };
    let label = crate::parts::nodeface::title(&NodeKind::Prim(prim.clone())).to_lowercase();
    for e in cables {
        let at = |id: NodeId| p.node(id).and_then(|n| n.pos);
        let middle = at(e.from.node).zip(at(e.to.node)).map(|(a, b)| [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]);
        let id = edits::insert(p, e, &label, NodeKind::Prim(prim.clone()), middle.unwrap_or_default());
        if let Some(by) = by {
            edits::set_input(p, Port { node: id, port: 1 }, by);
        }
        if middle.is_some() {
            super::actions::step_aside(p, None, id);
        } else if let Some(n) = p.node_mut(id) {
            n.pos = None;
        }
    }
    desk.edit(what, |p| {
        if let Some(d) = p.device_mut(device) {
            d.patch = root;
        }
    });
    // It takes a moment to come down.
    let mended = ui.time();
    *ui.state::<Heard>(innards_ui::Id::new(("held down", device))) = Heard { last: None, mended };
}

/// What to say about too much noise, and what would help.
fn too_much(t: Trouble, root: &Patch, path: &[NodeId]) -> Problem {
    let p = patch_at(root, path);
    let mut out = Problem { text: String::new(), nodes: HashSet::new(), fix: None, elsewhere: None };
    let how = how_loud(t.peak);
    let loops = p.map_or(vec![], back_edges);
    if !loops.is_empty() {
        out.text = format!("A loop feeds itself more than it loses: it grew {how}.");
        out.nodes = loops.iter().flat_map(|e| [e.from.node, e.to.node]).collect();
        out.fix = Some(("Tame the loop", Do::Tame(loops, Prim::Tanh, None)));
    } else if let Some(up) = looping(root, &mut vec![]) {
        out.text = format!("A loop feeds itself more than it loses: it grew {how}.");
        out.elsewhere = Some(up);
    } else {
        out.text = if t.peak == 0.0 { "Something was divided or raised beyond all numbers and began again.".into() } else { format!("This is {how}.") };
        let ends = way_out(root);
        if t.peak > 0.0 && path.is_empty() && !ends.is_empty() {
            out.fix = Some(("Turn it down", Do::Tame(ends, Prim::Mul, Some(down_from(t.peak)))));
        } else if !path.is_empty() {
            out.elsewhere = Some(vec![]);
        }
    }
    out
}

/// The cable of a loop where a limit helps most: behind the place where the
/// sound from outside joins it, so that all the rest of the loop is limited.
/// None if there is a limit already.
fn back_edges(p: &Patch) -> Vec<Edge> {
    let all: HashSet<NodeId> = p.nodes.iter().map(|n| n.id).collect();
    let round: Vec<Edge> = p.edges.iter().copied().filter(|e| on_loop(p, e, &all)).collect();
    let is = |id: NodeId, prim: Prim| p.node(id).is_some_and(|n| matches!(&n.kind, NodeKind::Prim(x) if x.name() == prim.name()));
    if round.iter().any(|e| is(e.from.node, Prim::Tanh)) {
        return vec![];
    }
    let joins = |e: &Edge| {
        p.edges.iter().any(|x| {
            let number = p.node(x.from.node).is_some_and(|n| matches!(n.kind, NodeKind::Prim(Prim::Const(_) | Prim::Param(_))));
            x.to.node == e.from.node && !number && !round.contains(x)
        })
    };
    let best = round.iter().find(|e| joins(e)).or_else(|| round.iter().find(|e| is(e.from.node, Prim::Delay1))).or(round.first());
    best.copied().into_iter().collect()
}

/// The first patch inside with a loop in it.
fn looping(p: &Patch, path: &mut Vec<NodeId>) -> Option<Vec<NodeId>> {
    // A loop that runs has a sample of delay in it.
    let waits = p.nodes.iter().any(|n| matches!(n.kind, NodeKind::Prim(Prim::Delay1)));
    if waits && !back_edges(p).is_empty() {
        return Some(path.clone());
    }
    p.nodes.iter().find_map(|n| {
        let NodeKind::Sub(s) = &n.kind else { return None };
        path.push(n.id);
        let found = looping(s, path);
        path.pop();
        found
    })
}

/// Paths of labels as in `/voice/osc`.
fn paths(s: &str) -> Vec<&str> {
    s.split(", ").map(str::trim).filter(|p| p.starts_with('/')).map(|p| p.trim_start_matches('/')).collect()
}

/// Explain a compile error of a device, seen from the patch at `path`.
pub(super) fn explain(error: &str, root: &Patch, path: &[NodeId]) -> Problem {
    let mut out = Problem { text: String::new(), nodes: HashSet::new(), fix: None, elsewhere: None };
    let Some(p) = patch_at(root, path) else { return out };
    // Mark a node by its path, or the sub-patch it is in.
    let mut mark = |labels: &str| {
        let Some((up, id)) = find_by_labels(root, labels) else { return };
        if up == path {
            out.nodes.insert(id);
        } else if up.starts_with(path) {
            out.nodes.insert(up[path.len()]);
            out.elsewhere.get_or_insert(up);
        } else {
            out.elsewhere.get_or_insert(up);
        }
    };
    if error.contains("feedback loop") {
        let list = error.split("involving:").nth(1).unwrap_or("");
        paths(list).into_iter().for_each(&mut mark);
        out.text = "This loop has no time to go round. One sample of delay in it is enough.".into();
        let inside = |e: &&Edge| out.nodes.contains(&e.from.node) && out.nodes.contains(&e.to.node);
        let lines = out.nodes.iter().filter_map(|n| p.node(*n)).any(|n| matches!(&n.kind, NodeKind::Prim(Prim::Kernel(k)) if k.def().is_some_and(|d| d.group == "time")));
        if lines {
            out.text = "A loop needs one sample of delay of its own, even with a delay line in it.".into();
        }
        // Best in the cable that runs backwards.
        let x = |id: NodeId| p.node(id).and_then(|n| n.pos).map_or(0.0, |q| q[0]);
        let back = p.edges.iter().filter(inside).filter(|e| on_loop(p, e, &out.nodes)).max_by(|a, b| {
            (x(a.from.node) - x(a.to.node)).total_cmp(&(x(b.from.node) - x(b.to.node)))
        });
        out.fix = back.map(|e| ("Insert one-sample delay", Do::InsertKind(*e, NodeKind::Prim(Prim::Delay1))));
    } else if error.contains("is polyphonic") {
        let fed = error.split("fed by ").nth(1).and_then(|s| s.split(')').next()).unwrap_or("");
        paths(fed).into_iter().for_each(&mut mark);
        out.text = "Many voices arrive at an output that carries one sound. Add them together first.".into();
        if path.is_empty() {
            let outs: Vec<&Edge> = p
                .edges
                .iter()
                .filter(|e| p.node(e.to.node).is_some_and(|n| matches!(n.kind, NodeKind::Output(_))))
                .collect();
            let bad = outs.iter().find(|e| out.nodes.contains(&e.from.node)).or(outs.first());
            out.fix = bad.map(|e| ("Sum voices", Do::InsertKind(**e, NodeKind::Prim(Prim::VoiceSum))));
            out.elsewhere = None;
        } else {
            out.elsewhere = Some(vec![]);
        }
    } else if error.contains("no outputs") {
        out.text = "Nothing leaves this device: it has no output.".into();
    } else {
        let at = error.split(':').next().unwrap_or("");
        paths(at).into_iter().for_each(&mut mark);
        let mut text = error.to_string();
        if let Some(c) = text.get(..1).map(str::to_uppercase) {
            text.replace_range(..1, &c);
        }
        out.text = text;
    }
    if out.fix.is_some() || out.elsewhere.as_deref() == Some(path) {
        out.elsewhere = None;
    }
    out
}

/// Parts are there, but none of them is heard.
fn unheard(here: &Here) -> Option<Problem> {
    let p = &here.root;
    let speaker = p.nodes.iter().find(|n| matches!(n.kind, NodeKind::Output(0)))?;
    let heard = p.edges.iter().any(|e| p.node(e.to.node).is_some_and(|n| matches!(n.kind, NodeKind::Output(_))));
    if heard || !here.path.is_empty() {
        return None;
    }
    // The last one in the chain that makes or changes sound.
    let end = p.nodes.iter().rev().find(|n| {
        let sound = match &n.kind {
            NodeKind::Prim(Prim::Kernel(k)) => k.def().is_some_and(|d| d.group != "modulation"),
            NodeKind::Prim(Prim::Circuit { .. } | Prim::Mul | Prim::Add | Prim::VoiceSum) => true,
            NodeKind::Sub(s) => s.outputs.iter().any(|o| o == "out" || o == "left"),
            _ => false,
        };
        sound && !p.edges.iter().any(|e| e.from.node == n.id)
    })?;
    let to = Port { node: speaker.id, port: 0 };
    let from = Port { node: end.id, port: 0 };
    let text = format!("Nothing reaches the output yet. {} is the end of the chain.", crate::parts::nodeface::capital(&end.label));
    Some(Problem { text, nodes: HashSet::new(), fix: Some(("Connect it", Do::Connect { from, to, was: None })), elsewhere: None })
}

/// Can the signal get from the end of `e` back to its start?
fn on_loop(p: &Patch, e: &Edge, within: &HashSet<NodeId>) -> bool {
    let mut seen = HashSet::new();
    let mut todo = vec![e.to.node];
    while let Some(n) = todo.pop() {
        if n == e.from.node {
            return true;
        }
        if seen.insert(n) {
            todo.extend(p.edges.iter().filter(|x| x.from.node == n && within.contains(&x.to.node)).map(|x| x.to.node));
        }
    }
    false
}

impl PatchView {
    pub(super) fn faults(&self, desk: &Desk, here: &Here) -> HashSet<NodeId> {
        desk.studio.error(here.device).map_or(HashSet::new(), |e| explain(e, &here.root, here.path).nodes)
    }

    pub(super) fn problem_bar(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, here: &Here, todo: &mut Vec<Do>) {
        let id = ui.id("problem");
        let now = ui.time();
        if let Some(t) = desk.studio.device(here.device).map(|h| h.trouble())
            && (t.hot > 0.0 || t.lost)
        {
            let before = self.trouble.filter(|b| b.device == here.device && now - b.seen < TALK).map_or(0.0, |b| b.peak);
            self.trouble = Some(Trouble { device: here.device, peak: t.hot.max(before), seen: now });
        }
        self.trouble = self.trouble.filter(|t| now - t.seen < TALK);
        let error = desk.studio.error(here.device);
        let loud = self.trouble.filter(|t| error.is_none() && t.device == here.device);
        let problem = error.map(|e| explain(e, &here.root, here.path)).or(loud.map(|t| too_much(t, &here.root, here.path)));
        let comfort = if loud.is_some() { "Your ears are safe: it is held down until it behaves." } else { "Until then, the last working version keeps playing." };
        let problem = problem.or_else(|| unheard(here));
        let calm = error.is_none() && loud.is_none();
        let show = ui.animate_bool(id, problem.is_some());
        let Some(p) = problem else { return };
        let small = theme::small().color(theme::BONE_DIM);
        let button = p.fix.as_ref().map(|f| f.0).or(p.elsewhere.is_some().then_some("Show me"));
        let bw = button.map_or(0.0, |b| ui.p.text_width(b, &theme::strong()) + 34.0);
        let tw = ui.p.text_width(&p.text, &theme::body()).max(ui.p.text_width(comfort, &small)).min(r.w - bw - 110.0);
        if calm {
            // Advice, not an alarm. Notices have the lowest line.
            let tw = ui.p.text_width(&p.text, &small);
            let q = rect(r.center().x - (tw + bw + 24.0) * 0.5, r.bottom() - 112.0, tw + bw + 24.0, 30.0);
            ui.p.text_in(rect(q.x, q.y, tw + 4.0, q.h), Align::Left, &p.text, &small);
            if let (Some(b), Some((_, d))) = (button, &p.fix)
                && Button::new(b).framed().show(ui, rect(q.right() - bw - 8.0, q.y + 2.0, bw, 26.0)).clicked
            {
                todo.push(d.clone());
            }
            return;
        }
        let w = tw + bw + 64.0;
        let q = rect(r.center().x - w * 0.5, r.bottom() - 112.0 + 30.0 * (1.0 - show), w, 52.0);
        ui.opacity(show, |ui| {
            ui.interact(id.with("block"), q, innards_ui::Sense::BLOCK);
            ui.p.plate(q, theme::R_PLATE, theme::PLATE.alpha(0.97), 1.0, theme::WARN);
            ui.p.icon(Icon::Warning, vec2(q.x + 24.0, q.center().y), 18.0, theme::WARN);
            let t = rect(q.x + 46.0, q.y + 9.0, tw + 4.0, 17.0);
            let line = ui.p.ellipsize(&p.text, &theme::body(), t.w);
            ui.p.text_in(t, Align::Left, &line, &theme::body());
            ui.p.text_in(rect(t.x, t.bottom(), t.w, 16.0), Align::Left, comfort, &small);
            if let Some(b) = button {
                let at = rect(q.right() - bw - 12.0, q.y + 12.0, bw, 28.0);
                if Button::new(b).primary().show(ui, at).clicked {
                    match (&p.fix, &p.elsewhere) {
                        (Some((_, d)), _) => todo.push(d.clone()),
                        (_, Some(path)) => todo.push(Do::Dive(path.clone())),
                        _ => {}
                    }
                }
            }
        });
    }
}
