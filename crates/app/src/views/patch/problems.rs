//! What the compiler says, in kind words, with a way out.

use std::collections::HashSet;

use innards_engine::{Edge, NodeId, NodeKind, Patch, Prim, find_by_labels, patch_at};
use innards_ui::theme;
use innards_ui::widgets::Button;
use innards_ui::{Align, Icon, Rect, Ui, rect, vec2};

use super::actions::Do;
use super::{Here, Level, PatchView};
use crate::desk::Desk;

pub(super) struct Problem {
    pub text: String,
    /// Nodes of the level being shown.
    pub nodes: HashSet<NodeId>,
    pub fix: Option<(&'static str, Do)>,
    /// It is somewhere else.
    pub elsewhere: Option<Vec<NodeId>>,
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

    pub(super) fn problem_bar(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, here: &Here, l: &mut Level, todo: &mut Vec<Do>) {
        let id = ui.id("problem");
        let problem = desk.studio.error(here.device).map(|e| explain(e, &here.root, here.path));
        let show = ui.animate_bool(id, problem.is_some());
        let Some(p) = problem else { return };
        let small = theme::small().color(theme::BONE_DIM);
        let button = p.fix.as_ref().map(|f| f.0).or(p.elsewhere.is_some().then_some("Show me"));
        let bw = button.map_or(0.0, |b| ui.p.text_width(b, &theme::strong()) + 34.0);
        let tw = ui.p.text_width(&p.text, &theme::body()).min(r.w - bw - 110.0);
        let w = tw + bw + 64.0;
        let q = rect(r.center().x - w * 0.5, r.bottom() - 70.0 + 30.0 * (1.0 - show), w, 52.0);
        ui.opacity(show, |ui| {
            ui.interact(id.with("block"), q, innards_ui::Sense::BLOCK);
            ui.p.plate(q, theme::R_PLATE, theme::PLATE.alpha(0.97), 1.0, theme::WARN);
            ui.p.icon(Icon::Warning, vec2(q.x + 24.0, q.center().y), 18.0, theme::WARN);
            let t = rect(q.x + 46.0, q.y + 9.0, tw + 4.0, 17.0);
            let line = ui.p.ellipsize(&p.text, &theme::body(), t.w);
            ui.p.text_in(t, Align::Left, &line, &theme::body());
            ui.p.text_in(rect(t.x, t.bottom(), t.w, 16.0), Align::Left, "Until then, the last working version keeps playing.", &small);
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
        let _ = l;
    }
}
