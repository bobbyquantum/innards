//! What each key has for itself, and what all of them share.
//!
//! An effect behind a synth hears all keys as one sound. Inside the voice
//! every key has its own copy, which that key's own envelope can open. This
//! moves parts across that line, in both directions, with everything that
//! belongs to them: cables, knobs, automation, settings.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use innards_devices::blocks;
use innards_engine::{Curve, Edge, NodeId, NodeKind, ParamSpec, Patch, Port, Prim, Unit, patch_at, patch_at_mut};
use innards_song::{Project, Target};

use super::connect::{add_block, many_voices, other_side, plug, sings, stand_before};
use super::{actions, connect, edits};
use crate::desk::Desk;
use crate::parts::nodeface::{Role, Scene, input_facts, name_of, role};

/// Something was moved, or why not: for people.
pub type Outcome = Result<String, String>;

type Places = HashMap<NodeId, [f32; 2]>;

fn port(node: NodeId, port: usize) -> Port {
    Port { node, port }
}

/// Where the voices of a synth become one sound.
#[derive(Clone, Debug, PartialEq)]
struct Meeting {
    path: Vec<NodeId>,
    /// `VoiceSum`s: left and right, or one for both.
    left: NodeId,
    right: Option<NodeId>,
}

/// Every knob of a patch, once.
fn knobs(p: &Patch) -> Vec<ParamSpec> {
    innards_song::Device::new(0, Arc::new(p.clone())).param_specs()
}

// ---- looking ------------------------------------------------------------------

fn kernel_kind(k: &NodeKind) -> &str {
    match k {
        NodeKind::Prim(Prim::Kernel(k)) => &k.kind,
        _ => "",
    }
}

/// Is there anything like this in the patch, at any depth?
fn any(p: &Patch, f: &dyn Fn(&NodeKind) -> bool) -> bool {
    p.nodes.iter().any(|n| f(&n.kind) || matches!(&n.kind, NodeKind::Sub(s) if any(s, f)))
}

fn any_in(k: &NodeKind, f: &dyn Fn(&NodeKind) -> bool) -> bool {
    f(k) || matches!(k, NodeKind::Sub(s) if any(s, f))
}

fn has_param(k: &NodeKind, name: &str) -> bool {
    any_in(k, &|k| matches!(k, NodeKind::Prim(Prim::Param(s)) if s.name == name))
}

fn is_sum(k: &NodeKind) -> bool {
    matches!(k, NodeKind::Prim(Prim::VoiceSum))
}

fn is_shape(k: &NodeKind) -> bool {
    matches!(kernel_kind(k), "adsr" | "ahd" | "env.points")
}

/// Gives an envelope for every key, and nothing else.
fn is_envelope(k: &NodeKind) -> bool {
    let more = |k: &NodeKind| match k {
        NodeKind::Prim(Prim::Kernel(x)) => !is_shape(k) && x.def().is_none_or(|d| d.group != "modulation" && d.group != "utility"),
        NodeKind::Prim(Prim::Circuit { .. }) => true,
        _ => false,
    };
    match k {
        NodeKind::Sub(s) => s.inputs.is_empty() && s.outputs.len() == 1 && s.nodes.iter().any(|n| is_shape(&n.kind)) && !any(s, &more),
        k => is_shape(k),
    }
}

/// The name of the socket that a cable ends in, seen from outside.
fn end_name(p: &Patch, to: Port) -> String {
    match p.node(to.node).map(|n| &n.kind) {
        Some(NodeKind::Output(i)) => p.outputs.get(*i).cloned().unwrap_or_default(),
        _ => p.input_name(to),
    }
}

fn is_right(name: &str) -> bool {
    let n = name.to_lowercase();
    n == "right" || n == "r" || n.ends_with(" right")
}

/// The sockets where the sound goes through: left and right, or just one.
fn sides(p: &Patch, id: NodeId, input: bool) -> Vec<Port> {
    let Some(n) = p.node(id) else { return Vec::new() };
    let count = if input { n.kind.num_inputs() } else { n.kind.num_outputs() };
    let name = |q: Port| (if input { p.input_name(q) } else { p.output_name(q) }).to_lowercase();
    let all: Vec<Port> = (0..count).map(|i| port(id, i)).collect();
    // The first pair: a side chain comes later.
    let pair = all.iter().find_map(|q| {
        let r = other_side(&name(*q))?;
        Some(vec![*q, *all.iter().find(|x| name(**x) == r)?])
    });
    if let Some(pair) = pair {
        return pair;
    }
    let sound = |q: &&Port| {
        let n = name(**q);
        if input { n == "in" || role(&n, input_facts(p, **q).map(|f| f.0).as_ref(), false) == Role::Audio } else { true }
    };
    let plain = matches!(&n.kind, NodeKind::Prim(x) if !matches!(x, Prim::Kernel(_) | Prim::Circuit { .. }));
    // Sums and products take anything: the one with the sound in it.
    let carries = |q: &&Port| plain && input && p.edge_into(**q).is_some_and(|e| is_heard(p, e.from.node));
    all.iter().find(sound).or(all.iter().find(carries)).copied().into_iter().collect()
}

/// Is there sound in what comes from here, not just movement?
fn is_heard(p: &Patch, from: NodeId) -> bool {
    let sound = |k: &NodeKind| match k {
        NodeKind::Prim(Prim::Kernel(k)) => k.def().is_some_and(|d| d.group != "modulation" && d.group != "utility"),
        k => matches!(k, NodeKind::Prim(Prim::Circuit { .. })),
    };
    upstream(p, from).into_iter().chain([from]).any(|n| p.node(n).is_some_and(|n| any_in(&n.kind, &sound)))
}

fn reaches(p: &Patch, from: NodeId, to: &dyn Fn(&NodeKind) -> bool) -> bool {
    let (mut seen, mut todo) = (HashSet::new(), vec![from]);
    while let Some(n) = todo.pop() {
        for e in p.edges.iter().filter(|e| e.from.node == n) {
            if seen.insert(e.to.node) {
                if p.node(e.to.node).is_some_and(|n| to(&n.kind)) {
                    return true;
                }
                todo.push(e.to.node);
            }
        }
    }
    false
}

fn sums(p: &Patch, path: &mut Vec<NodeId>, out: &mut Vec<(Vec<NodeId>, NodeId)>) {
    for n in &p.nodes {
        if let NodeKind::Sub(s) = &n.kind {
            path.push(n.id);
            sums(s, path, out);
            path.pop();
        }
        // Gates and notes are added up as well, for other purposes.
        let sound = p.edge_into(port(n.id, 0)).and_then(|e| p.node(e.from.node)).is_some_and(|f| match &f.kind {
            NodeKind::Prim(x) => !x.is_poly_source(),
            k => !is_envelope(k),
        });
        if is_sum(&n.kind) && sound && reaches(p, n.id, &|k| matches!(k, NodeKind::Output(_))) {
            out.push((path.clone(), n.id));
        }
    }
}

/// How much of the voice goes into this sum.
fn weight(p: &Patch, sum: NodeId) -> usize {
    let (mut seen, mut todo) = (HashSet::new(), vec![sum]);
    while let Some(n) = todo.pop() {
        for e in p.edges.iter().filter(|e| e.to.node == n) {
            if seen.insert(e.from.node) {
                todo.push(e.from.node);
            }
        }
    }
    seen.len()
}

/// The end of the voice. The number of other places where voices are added.
fn meeting(root: &Patch) -> Result<(Meeting, usize), String> {
    let mut all = Vec::new();
    sums(root, &mut Vec::new(), &mut all);
    let mut met: Vec<Meeting> = Vec::new();
    for (path, id) in all {
        let Some(p) = patch_at(root, &path) else { continue };
        let source = p.edge_into(port(id, 0)).map(|e| e.from);
        let partner = met.iter_mut().find(|m| {
            if m.path != path || m.right.is_some() {
                return false;
            }
            let other = p.edge_into(port(m.left, 0)).map(|e| e.from);
            let named = |a: Option<Port>, b: Option<Port>| {
                let (Some(a), Some(b)) = (a, b) else { return false };
                a.node == b.node && other_side(&p.output_name(a).to_lowercase()).is_some_and(|r| r == p.output_name(b).to_lowercase())
            };
            let ends = |id: NodeId, right: bool| p.edges.iter().any(|e| e.from.node == id && if right { is_right(&end_name(p, e.to)) } else { other_side(&end_name(p, e.to).to_lowercase()).is_some() });
            named(other, source) || (ends(m.left, false) && ends(id, true) && !ends(m.left, true) && !ends(id, false))
        });
        match partner {
            Some(m) => m.right = Some(id),
            None => met.push(Meeting { path, left: id, right: None }),
        }
    }
    match met.len() {
        0 => Err("This instrument has no voices that could be told apart.".into()),
        1..=3 => {
            let far = |m: &Meeting| patch_at(root, &m.path).map_or(0, |p| weight(p, m.left));
            let best = met.iter().reduce(|a, b| if far(b) > far(a) { b } else { a });
            let from = |m: &Meeting| (m.path.clone(), patch_at(root, &m.path).and_then(|p| p.edge_into(port(m.left, 0))).map(|e| e.from.node));
            // What comes from the same part is the same sound once more.
            best.map(|m| (m.clone(), met.iter().filter(|x| from(x) != from(m)).count())).ok_or_else(String::new)
        }
        n => Err(format!("This instrument is {n} sounds that go separate ways, not one voice. Open its wiring and insert the effect into the cable you mean.")),
    }
}

// ---- cables ---------------------------------------------------------------------

/// Two sounds as one, half of each.
fn halves(p: &mut Patch, a: Port, b: Port, new: &mut Vec<NodeId>) -> Port {
    if a == b {
        return a;
    }
    let Some(id) = add_block(p, blocks::MIXER, [0.0; 2]) else { return a };
    let _ = p.connect(a, port(id, 0));
    let _ = p.connect(b, port(id, 1));
    new.push(id);
    port(id, 0)
}

/// Two outputs that say the same: a pedal with one circuit for both sides.
fn alike(p: &Patch, a: Port, b: Port) -> bool {
    let Some(NodeKind::Sub(s)) = p.node(a.node).map(|n| &n.kind) else { return a == b };
    let from = |q: Port| {
        let end = s.nodes.iter().find(|n| matches!(n.kind, NodeKind::Output(i) if i == q.port))?;
        s.edge_into(port(end.id, 0)).map(|e| e.from)
    };
    a == b || (a.node == b.node && from(a).is_some() && from(a) == from(b))
}

/// Everything that listened to `old` hears `new` instead.
fn hand_over(p: &mut Patch, old: Port, new: Port, but: NodeId) {
    for e in p.edges.iter_mut().filter(|e| e.from == old && e.to.node != but) {
        e.from = new;
    }
}

/// Take a part out of the way of the sound; it keeps its other cables.
fn lift_out(p: &mut Patch, id: NodeId) {
    let (ins, outs) = (sides(p, id, true), sides(p, id, false));
    let sources: Vec<Option<Port>> = ins.iter().map(|i| p.edge_into(*i).map(|e| e.from)).collect();
    let count = p.node(id).map_or(0, |n| n.kind.num_outputs());
    for k in 0..count {
        let out = port(id, k);
        let side = outs.iter().position(|o| *o == out).unwrap_or(0);
        match sources.get(side).or(sources.first()).copied().flatten() {
            Some(s) => hand_over(p, out, s, id),
            None => p.edges.retain(|e| e.from != out),
        }
    }
    p.edges.retain(|e| !ins.contains(&e.to));
}

/// Feed a part through its one or two sides.
fn pour_in(p: &mut Patch, ins: &[Port], l: Port, r: Port, new: &mut Vec<NodeId>) {
    match *ins {
        [a, b] => {
            let _ = p.connect(l, a);
            let _ = p.connect(r, b);
        }
        [a] => {
            let one = halves(p, l, r, new);
            let _ = p.connect(one, a);
        }
        _ => {}
    }
}

/// Put a part that isn't wired yet between the voice and its sum.
fn seat_before(p: &mut Patch, m: &Meeting, id: NodeId, ins: &[Port], new: &mut Vec<NodeId>) -> bool {
    let into = |p: &Patch, s: NodeId| p.edge_into(port(s, 0)).map(|e| e.from);
    let Some(l) = into(p, m.left) else { return false };
    let r = m.right.and_then(|s| into(p, s)).unwrap_or(l);
    pour_in(p, ins, l, r, new);
    let outs = sides(p, id, false);
    let Some(&a) = outs.first() else { return false };
    let b = outs.get(1).copied().filter(|b| !alike(p, a, *b)).unwrap_or(a);
    match m.right {
        Some(s) => {
            let _ = p.connect(a, port(m.left, 0));
            let _ = p.connect(b, port(s, 0));
        }
        None if a == b => {
            let _ = p.connect(a, port(m.left, 0));
        }
        None => {
            let Some(two) = two_ways(p, m.left) else {
                let one = halves(p, a, b, new);
                let _ = p.connect(one, port(m.left, 0));
                return true;
            };
            // One sound became two sides, and so does the way it goes on.
            let label = p.fresh_label("sum right");
            let at = p.node(m.left).and_then(|n| n.pos);
            let s = p.add_node(label, NodeKind::Prim(Prim::VoiceSum), at.unwrap_or_default().map(|x| x + 30.0));
            if at.is_none() {
                unplace(p, s);
            }
            let _ = p.connect(a, port(m.left, 0));
            let _ = p.connect(b, port(s, 0));
            new.push(s);
            let copy = double(p, &two.shared, [0.0, 140.0]);
            let of = |q: Port| if q.node == m.left { port(s, q.port) } else { port(copy.get(&q.node).copied().unwrap_or(q.node), q.port) };
            let into: Vec<Edge> = p.edges.iter().copied().filter(|e| e.from.node == m.left && two.shared.contains(&e.to.node)).collect();
            for e in into {
                let _ = p.connect(of(e.from), of(e.to));
            }
            for e in two.rights {
                let _ = p.connect(of(e.from), e.to);
            }
            for n in copy.values() {
                if at.is_none() {
                    unplace(p, *n);
                } else {
                    actions::step_aside(p, None, *n);
                }
            }
        }
    }
    true
}

/// How one sound goes on until it splits into left and right.
struct TwoWays {
    /// What both sides go through together.
    shared: Vec<NodeId>,
    /// Where the right side begins.
    rights: Vec<Edge>,
}

/// Can what comes after `from` become two sides? Not if it never splits, goes
/// round in a loop, or is a lot of work.
fn two_ways(p: &Patch, from: NodeId) -> Option<TwoWays> {
    let (mut shared, mut rights, mut lefts) = (Vec::new(), Vec::new(), 0);
    let mut todo = vec![from];
    while let Some(n) = todo.pop() {
        for e in p.edges.iter().filter(|e| e.from.node == n) {
            let end = end_name(p, e.to);
            if is_right(&end) {
                rights.push(*e);
            } else if other_side(&end.to_lowercase()).is_some() {
                lefts += 1;
            } else if e.to.node == from || p.is_boundary(e.to.node) {
                return None;
            } else if !shared.contains(&e.to.node) {
                shared.push(e.to.node);
                todo.push(e.to.node);
            }
        }
    }
    let heavy = |k: &NodeKind| matches!(k, NodeKind::Prim(Prim::Circuit { .. })) || is_sum(k);
    let fine = lefts > 0 && !rights.is_empty() && shared.len() <= 8 && !shared.iter().any(|n| p.node(*n).is_none_or(|n| any_in(&n.kind, &heavy)));
    fine.then_some(TwoWays { shared, rights })
}

/// The same parts once more, moved by the same things from outside.
fn double(p: &mut Patch, ids: &[NodeId], by: [f32; 2]) -> HashMap<NodeId, NodeId> {
    let f = p.copy(ids);
    let new = p.paste(&f, by);
    let copy: HashMap<NodeId, NodeId> = f.nodes.iter().map(|n| n.id).zip(new).collect();
    let outside: Vec<Edge> = p.edges.iter().copied().filter(|e| copy.contains_key(&e.to.node) && !copy.contains_key(&e.from.node)).collect();
    for e in outside {
        let _ = p.connect(e.from, port(copy[&e.to.node], e.to.port));
    }
    copy
}

/// Are both sides of this part mixed into one right behind it?
fn folded(p: &Patch, id: NodeId) -> bool {
    let ends = |q: Port| p.edges.iter().filter(move |e| e.from == q).map(|e| e.to.node);
    let outs = sides(p, id, false);
    let [a, b] = outs[..] else { return false };
    ends(a).any(|n| ends(b).any(|x| x == n) && matches!(p.node(n).map(|n| &n.kind), Some(NodeKind::Sub(s)) if s.name == blocks::MIXER))
}

fn unplace(p: &mut Patch, id: NodeId) {
    if let Some(n) = p.node_mut(id) {
        n.pos = None;
    }
}

/// Stock patches have no places written down: then the new parts have none
/// either, and everything is laid out together.
fn find_room(p: &mut Patch, id: NodeId, new: &[NodeId], before: Port) {
    let placed = p.nodes.iter().any(|n| n.pos.is_some() && n.id != id && !new.contains(&n.id));
    if !placed {
        for n in new.iter().chain([&id]) {
            unplace(p, *n);
        }
        return;
    }
    stand_before(p, id, before);
    for n in new {
        let to = p.edges.iter().find(|e| e.from.node == *n).map(|e| e.to);
        if let Some(to) = to.filter(|to| p.node(to.node).is_some_and(|n| n.pos.is_some())) {
            stand_before(p, *n, to);
        }
        actions::step_aside(p, None, *n);
    }
    actions::step_aside(p, None, id);
}

// ---- opened by the key -------------------------------------------------------------

/// The envelope that fits best to open something, or a new one.
fn own_envelope(p: &mut Patch, new: &mut Vec<NodeId>) -> Option<(Port, String)> {
    let fits = |n: &innards_engine::Node| {
        let name = n.label.to_lowercase();
        let has = |l: &[&str]| l.iter().any(|w| name.contains(w));
        match () {
            _ if !is_envelope(&n.kind) || n.off || has(&["pitch", "vibrato", "lfo", "bend", "slide", "glide", "click"]) => None,
            _ if has(&["filter", "sweep", "bright"]) => Some(3),
            _ if has(&["amp", "loud"]) => Some(2),
            _ => Some(1),
        }
    };
    let own = |n: &&innards_engine::Node| many_voices(p, port(n.id, 0));
    let found = p.nodes.iter().filter(own).filter_map(|n| Some((fits(n)?, n))).reduce(|a, b| if b.0 > a.0 { b } else { a });
    if let Some((_, n)) = found {
        return Some((port(n.id, 0), format!("“{}”", name_of(n))));
    }
    // Strings, keys and samples die away by themselves.
    let label = p.fresh_label("envelope");
    let id = p.add_node(label, NodeKind::Prim(Prim::kernel("adsr")), [0.0; 2]);
    for (name, v) in [("attack", 0.004), ("decay", 0.5), ("sustain", 0.2), ("release", 0.3)] {
        if let Some(i) = (0..8).find(|i| p.input_name(port(id, *i)) == name) {
            edits::set_input(p, port(id, i), v);
        }
    }
    new.push(id);
    new.extend(connect::feed(p, connect::Site { root: true, instrument: true }, id, None));
    Some((port(id, 0), "an envelope of its own".into()))
}

/// The knob that opens an effect, best first.
const OPENERS: [&str; 7] = ["cutoff", "pedal", "centre", "center", "frequency", "freq", "wah"];

/// Let something from outside turn a knob up: `knob` + input × `amount`,
/// in octaves where it is a frequency. Works its way down to wherever the
/// knob is. Returns whether there was one.
fn open_up(p: &mut Patch, knob: &ParamSpec, amount: &ParamSpec) -> bool {
    let here: Vec<NodeId> = p.nodes.iter().filter(|n| matches!(&n.kind, NodeKind::Prim(Prim::Param(s)) if s.name == knob.name)).map(|n| n.id).collect();
    let deeper: Vec<NodeId> = p.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Sub(_)) && has_param(&n.kind, &knob.name)).map(|n| n.id).collect();
    if here.is_empty() && deeper.is_empty() {
        return false;
    }
    let name = (1..).map(|i| if i == 1 { "opened by".to_string() } else { format!("opened by {i}") }).find(|n| !p.inputs.contains(n)).unwrap_or_default();
    let door = p.add_input(&name, [0.0; 2]);
    unplace(p, door);
    for id in here {
        let at = p.node(id).and_then(|n| n.pos);
        let hz = knob.unit == Unit::Hz;
        let Some(b) = add_block(p, if hz { blocks::SWEEP } else { "depth" }, at.unwrap_or_default().map(|x| x + 40.0)) else { return false };
        hand_over(p, port(id, 0), port(b, 0), b);
        let dial = p.add_node(amount.name.clone(), NodeKind::Prim(Prim::Param(amount.clone())), at.unwrap_or_default().map(|x| x - 40.0));
        // Both blocks: what, by what, how far.
        for (i, from) in [id, door, dial].into_iter().enumerate() {
            let _ = p.connect(port(from, 0), port(b, i));
        }
        if at.is_none() {
            unplace(p, b);
            unplace(p, dial);
        } else {
            actions::step_aside(p, None, dial);
            actions::step_aside(p, None, b);
        }
    }
    for id in deeper {
        let Some(NodeKind::Sub(s)) = p.node_mut(id).map(|n| &mut n.kind) else { continue };
        let i = s.inputs.len();
        if open_up(Arc::make_mut(s), knob, amount) {
            let _ = p.connect(port(door, 0), port(id, i));
        }
    }
    edits::sweep(p);
    true
}

/// Wire the key's envelope to whatever opens part `id`. Tells the new knob
/// and the one it turns, and what to say.
fn give_envelope(p: &mut Patch, id: NodeId, taken: &HashSet<String>, new: &mut Vec<NodeId>) -> Option<(Option<(String, String)>, String)> {
    let kind = p.node(id)?.kind.clone();
    // It has been in a voice before.
    if let NodeKind::Sub(s) = &kind
        && let Some(i) = s.inputs.iter().position(|n| n.starts_with("opened by"))
    {
        let old = p.edge_into(port(id, i)).map(|e| e.from.node);
        let (env, called) = own_envelope(p, new)?;
        let _ = p.connect(env, port(id, i));
        old.into_iter().for_each(|n| drop_unused(p, n));
        return Some((None, called));
    }
    if let NodeKind::Sub(s) = &kind {
        let specs = knobs(s);
        // Settled names may carry the effect's name in front.
        let fits = |s: &&ParamSpec, w: &str| (s.unit == Unit::Hz || w == "pedal" || w == "wah") && (s.name.to_lowercase() == w || s.name.to_lowercase().ends_with(&format!(" {w}")));
        let knob = OPENERS.iter().find_map(|w| specs.iter().find(|s| fits(s, w)))?.clone();
        let label = p.node(id)?.label.to_lowercase();
        let free = |n: &String| !taken.contains(n) && !specs.iter().any(|s| s.name == *n);
        let name = std::iter::once("by envelope".to_string()).chain(std::iter::once(format!("{label} by envelope"))).chain((2..).map(|i| format!("{label} {i} by envelope"))).find(free)?;
        let doc = format!("How far each key's own envelope moves “{}”: up, or down if negative.", knob.name);
        let amount = if knob.unit == Unit::Hz {
            ParamSpec::new(&name, 2.5, -5.0, 5.0).doc(&format!("{doc} In octaves."))
        } else {
            let span = knob.max - knob.min;
            ParamSpec { curve: Curve::Linear, unit: knob.unit, ..ParamSpec::new(&name, span * 0.5, -span, span).doc(&doc) }
        };
        let i = s.inputs.len();
        let (env, called) = own_envelope(p, new)?;
        if let Some(NodeKind::Sub(s)) = p.node_mut(id).map(|n| &mut n.kind) {
            open_up(Arc::make_mut(s), &knob, &amount);
        }
        let _ = p.connect(env, port(id, i));
        return Some((Some((name, knob.name)), called));
    }
    // A single part: the cable brings the sweep.
    let to = (0..kind.num_inputs()).map(|i| port(id, i)).find(|q| OPENERS.contains(&p.input_name(*q).to_lowercase().as_str()))?;
    if many_voices(p, to) || p.edge_into(to).is_some_and(|e| many_voices(p, e.from)) {
        return None;
    }
    let (env, called) = own_envelope(p, new)?;
    if input_facts(p, to).is_some_and(|f| f.0.max > 1000.0) {
        new.extend(plug(p, connect::Site { root: true, instrument: true }, env, to).new);
    } else {
        let b = add_block(p, "depth", [0.0; 2])?;
        let v = input_facts(p, to).map_or(0.0, |f| f.2);
        match p.edge_into(to).map(|e| e.from) {
            Some(from) => {
                p.disconnect(port(b, 0));
                let _ = p.connect(from, port(b, 0));
            }
            None => edits::set_input(p, port(b, 0), v),
        }
        edits::set_input(p, port(b, 2), 0.5);
        let _ = p.connect(env, port(b, 1));
        let _ = p.connect(port(b, 0), to);
        new.push(b);
    }
    Some((None, called))
}

/// Removes a part that nothing listens to any more, and what was only there
/// for it.
fn drop_unused(p: &mut Patch, from: NodeId) {
    let mut todo = vec![from];
    while let Some(n) = todo.pop() {
        if p.is_boundary(n) || p.node(n).is_none() || p.edges.iter().any(|e| e.from.node == n) {
            continue;
        }
        todo.extend(p.edges.iter().filter(|e| e.to.node == n).map(|e| e.from.node));
        p.remove_node(n);
    }
}

// ---- an effect goes in ----------------------------------------------------------------

/// Rings, hisses or repeats for ever: a key with one of its own never ends.
fn endless(k: &NodeKind) -> Option<&'static str> {
    Some(match kernel_kind(k) {
        "spectral.freeze" => "It holds sounds for ever, so no key would ever end.",
        "looper" => "It repeats what it hears for ever, so no key would ever end.",
        "vinyl" | "tape" | "lofi" => "It hisses by itself, so no key would ever fall silent.",
        _ => return None,
    })
}

/// Why an effect can't go into the voice of the instrument before it.
pub fn obstacle(p: &Project, id: u64) -> Option<String> {
    let (t, d) = p.device(id)?;
    let Some(synth) = t.instrument.as_ref().filter(|i| i.id != id) else {
        return Some("There are no voices on this track: only an instrument has them.".into());
    };
    let say = |why: &str| Some(format!("“{}” can't go into the voice. {why}", d.name));
    if d.patch.inputs.is_empty() || d.patch.outputs.is_empty() {
        return say("No sound goes through it.");
    }
    let kinds = |f: &dyn Fn(&NodeKind) -> bool| any(&d.patch, f);
    if d.patch.inputs.len() > 2 && d.sidechain.is_some() {
        let on = d.params.get("sidechain").copied();
        if on.is_none_or(|v| v > 0.5) {
            let who = d.sidechain.and_then(|s| p.track(s)).map_or("another track".to_string(), |t| format!("“{}”", t.name));
            return say(&format!("It listens to {who}, and a voice hears nothing but itself."));
        }
    }
    if kinds(&|k| is_sum(k) || matches!(k, NodeKind::Prim(x) if x.is_poly_source())) {
        return say("It is about voices itself already.");
    }
    fn first(p: &Patch) -> Option<&'static str> {
        p.nodes.iter().find_map(|n| endless(&n.kind).or_else(|| if let NodeKind::Sub(s) = &n.kind { first(s) } else { None }))
    }
    if let Some(why) = first(&d.patch) {
        return say(why);
    }
    meeting(&synth.patch).err()
}

/// Knobs get the settings they have as their resting place, so that presets
/// of the synth leave the effect as it was; names in use elsewhere are changed.
/// Returns them all by old and new name.
fn own_knobs(q: &mut Patch, set: &std::collections::BTreeMap<String, f32>, label: &str, taken: &HashSet<String>) -> HashMap<String, String> {
    let specs = knobs(q);
    let mut names = HashMap::new();
    let mut used: HashSet<String> = taken.iter().cloned().chain(specs.iter().map(|s| s.name.clone())).collect();
    for s in specs {
        let mut new = s.name.clone();
        if taken.contains(&new) {
            new = (1..).map(|i| if i == 1 { format!("{label} {}", s.name) } else { format!("{label} {i} {}", s.name) }).find(|n| !used.contains(n)).unwrap_or_default();
            used.insert(new.clone());
        }
        let v = set.get(&s.name).copied().unwrap_or(s.default).clamp(s.min, s.max);
        if new != s.name || v != s.default {
            edits::respec(q, &s.name, &ParamSpec { name: new.clone(), default: v, ..s.clone() });
        }
        names.insert(s.name, new);
    }
    names
}

/// A voice hears no other track: close the ears of a side chain.
fn close_side(q: &mut Patch) {
    while q.inputs.len() > 2 {
        let last = q.inputs.len() - 1;
        let Some(n) = q.nodes.iter().find(|n| matches!(n.kind, NodeKind::Input(i) if i == last)).map(|n| n.id) else {
            q.inputs.pop();
            continue;
        };
        actions::remove_port(q, n);
    }
    fn off(p: &mut Patch) {
        for n in &mut p.nodes {
            match &mut n.kind {
                NodeKind::Prim(Prim::Param(s)) if s.name == "sidechain" => n.kind = NodeKind::Prim(Prim::Const(0.0)),
                NodeKind::Sub(s) if any(s, &|k| matches!(k, NodeKind::Prim(Prim::Param(s)) if s.name == "sidechain")) => off(Arc::make_mut(s)),
                _ => {}
            }
        }
    }
    off(q);
    edits::hide_from_front(q, "sidechain");
}

/// The change itself: effect `id` becomes a part of the voice of the
/// instrument on its track.
fn go_in(p: &mut Project, id: u64, places: Option<&Places>) -> Outcome {
    if let Some(why) = obstacle(p, id) {
        return Err(why);
    }
    let gone = || Err("It isn't there any more.".to_string());
    let Some((t, fx)) = p.device(id).map(|(t, d)| (t.id, d.clone())) else { return gone() };
    let Some(track) = p.track(t) else { return gone() };
    let Some(synth) = track.instrument.clone() else { return gone() };
    let at = track.inserts.iter().position(|d| d.id == id).unwrap_or(0);
    let passed = track.inserts[..at].iter().filter(|d| !d.bypass).count();
    let (m, others) = meeting(&synth.patch)?;

    let mut taken = HashSet::new();
    edits::knob_names(&synth.patch, &mut taken);
    let mut inner = (*fx.patch).clone();
    close_side(&mut inner);
    let title = fx.name.replace('/', "·");
    let names = own_knobs(&mut inner, &fx.params, &title.to_lowercase(), &taken);
    let sections = std::mem::take(&mut inner.meta.sections);

    let mut root = synth.patch.clone();
    if let Some(at) = places {
        edits::settle(Arc::make_mut(&mut root), at);
    }
    let Some(q) = patch_at_mut(&mut root, &m.path) else { return gone() };
    let label = q.fresh_label(&title);
    let node = q.add_node(label.clone(), NodeKind::Sub(Arc::new(inner)), [0.0; 2]);
    if let Some(n) = q.node_mut(node) {
        n.off = fx.bypass;
    }
    let mut new = Vec::new();
    let ins = sides(q, node, true);
    if !seat_before(q, &m, node, &ins, &mut new) {
        return Err("Nothing arrives where the voices are added together.".into());
    }
    let opened = give_envelope(q, node, &taken, &mut new);
    find_room(q, node, &new, port(m.left, 0));
    edits::sweep(q);

    // Its front moves to the end of the synth's front.
    let mut place: Vec<String> = Vec::new();
    for i in 0..m.path.len() {
        place.extend(patch_at(&root, &m.path[..i]).and_then(|p| p.node(m.path[i])).map(|n| n.label.clone()));
    }
    place.push(label.clone());
    let place = place.join("/");
    let front = &mut Arc::make_mut(&mut root).meta.sections;
    for mut s in sections {
        s.title = if s.title.to_lowercase() == label.to_lowercase() { label.clone() } else { format!("{label}: {}", s.title) };
        s.source = s.source.map(|x| format!("{place}/{x}"));
        for k in &mut s.params {
            if let Some(n) = names.get(k) {
                *k = n.clone();
            }
        }
        front.push(s);
    }
    if let Some((Some((amount, knob)), _)) = &opened
        && let Some(s) = front.iter_mut().find(|s| s.params.contains(knob))
    {
        let i = s.params.iter().position(|k| k == knob).map_or(0, |i| i + 1);
        s.params.insert(i, amount.clone());
    }

    // Its knobs and what opens it are new to the synth.
    let mut new = HashSet::new();
    edits::knob_names(&root, &mut new);
    actions::forget_knobs(p, synth.id, &new.difference(&taken).cloned().collect());
    let Some(track) = p.track_mut(t) else { return gone() };
    if let Some(d) = &mut track.instrument {
        d.patch = root;
    }
    let links = track.inserts.iter_mut().find(|d| d.id == id).map(|d| std::mem::take(&mut d.links));
    track.inserts.retain(|d| d.id != id);
    if let Some(d) = &mut track.instrument {
        let renamed = links.into_iter().flatten().map(|(n, c)| (names.get(&n).cloned().unwrap_or(n), c));
        d.links.extend(renamed);
    }
    for l in &mut track.automation {
        if let Target::Param { device, name } = &mut l.target
            && *device == id
        {
            *device = synth.id;
            if let Some(n) = names.get(name) {
                *name = n.clone();
            }
        }
    }
    // The switch for a side chain is gone.
    let left: HashSet<String> = p.device(synth.id).map(|d| d.1.param_specs().into_iter().map(|s| s.name).collect()).unwrap_or_default();
    if let Some(track) = p.track_mut(t) {
        track.automation.retain(|l| !matches!(&l.target, Target::Param { device, name } if *device == synth.id && !left.contains(name)));
        track.instrument.iter_mut().for_each(|d| d.links.retain(|name, _| left.contains(name)));
    }

    let mut text = format!("Every key has its own “{label}” now");
    text += &match opened {
        Some((_, env)) => format!(", opened by {env}."),
        None => ".".to_string(),
    };
    let folds = patch_at(&p.device(synth.id).map(|d| d.1.patch.clone()).unwrap_or_default(), &m.path).is_some_and(|q| folded(q, node));
    if folds {
        text += " Its left and right are one sound there, because the voice goes on in mono.";
    }
    if others > 0 {
        let part = patch_at(&synth.patch, &m.path).and_then(|p| {
            let from = p.edge_into(port(m.left, 0))?.from;
            let name = p.output_name(from);
            let n = p.node(from.node)?;
            let told = matches!(n.kind, NodeKind::Sub(_)) && !["out", "left", "right"].contains(&name.as_str());
            told.then_some(name)
        });
        text += &part.map_or(" It is on the main sound only.".to_string(), |s| format!(" It is on “{s}” only."));
    }
    if passed > 0 {
        text += if passed == 1 { " The effect before it comes after it now." } else { " The effects before it come after it now." };
    }
    Ok(text)
}

/// The share of a processor core that an effect takes, measured on a quarter
/// of a second of noise. Every key that sounds will take that much.
fn price(p: &Arc<Patch>) -> f32 {
    use innards_engine::{Clock, CompileOptions, Engine, Host, VoiceMode};
    const N: usize = 1200;
    let made: Result<(Host, Engine), _> = Host::new(p, CompileOptions::new(48_000.0, 1), VoiceMode::default());
    let Ok((_host, mut e)) = made else { return 0.0 };
    let mut seed = 1u32;
    let noise: Vec<f32> = (0..N)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 65_536.0 - 0.5
        })
        .collect();
    let ins: Vec<&[f32]> = p.inputs.iter().map(|_| &noise[..]).collect();
    let mut out = vec![vec![0.0; N]; p.outputs.len()];
    // The quickest block counts: the others had to wait for something else.
    let best = (0..10)
        .map(|_| {
            let mut outs: Vec<&mut [f32]> = out.iter_mut().map(|o| &mut o[..]).collect();
            let t = std::time::Instant::now();
            e.process(&Clock::default(), &ins, &[], &mut outs);
            t.elapsed().as_secs_f32()
        })
        .fold(f32::MAX, f32::min);
    best / (N as f32 / 48_000.0)
}

/// From this share of a core on, it is worth a word.
const HEAVY: f32 = 0.02;

/// Move an effect into the voice of the synth before it, as one undo step.
/// `places` are where its parts are seen, if they are.
pub fn move_in(desk: &mut Desk, id: u64, places: Option<&Places>) -> Option<u64> {
    if let Some(why) = obstacle(&desk.p, id) {
        desk.complain(why);
        return None;
    }
    let synth = desk.p.device(id)?.0.instrument.as_ref()?.id;
    let (name, patch) = desk.p.device(id).map(|d| (d.1.name.clone(), d.1.patch.clone()))?;
    let was = desk.studio.error(synth).is_some();
    let done = desk.edit(&format!("Move {name} into the voice"), |p| go_in(p, id, places));
    let broke = desk.studio.error(synth).is_some() && !was;
    match done {
        Ok(mut text) if !broke => {
            let price = price(&patch);
            if price >= HEAVY {
                text += &format!(" That is a lot of work: about {:.0} % of a processor core for every key that sounds.", price * 100.0);
            }
            desk.sel.device = Some(synth);
            desk.notice(text);
            Some(synth)
        }
        done => {
            desk.undo();
            desk.complain(done.err().unwrap_or_else(|| format!("“{name}” doesn't work inside this voice, so it stays where it was.")));
            None
        }
    }
}

// ---- parts of the same patch ------------------------------------------------------------

fn circles(p: &Patch, id: NodeId) -> bool {
    let (mut seen, mut todo) = (HashSet::new(), vec![id]);
    while let Some(n) = todo.pop() {
        for e in p.edges.iter().filter(|e| e.from.node == n) {
            if e.to.node == id {
                return true;
            }
            if seen.insert(e.to.node) {
                todo.push(e.to.node);
            }
        }
    }
    false
}

/// Everything that has a say in what `id` does.
fn upstream(p: &Patch, id: NodeId) -> HashSet<NodeId> {
    let (mut seen, mut todo) = (HashSet::new(), vec![id]);
    while let Some(n) = todo.pop() {
        for e in p.edges.iter().filter(|e| e.to.node == n) {
            if seen.insert(e.from.node) {
                todo.push(e.from.node);
            }
        }
    }
    seen
}

/// On which side of the sum of all voices is a part? `true`: inside the
/// voice. `None` if it can't be moved across at all.
pub(super) fn inside(root: &Patch, path: &[NodeId], id: NodeId) -> Option<bool> {
    if !root.inputs.is_empty() {
        return None;
    }
    let p = patch_at(root, path)?;
    let n = p.node(id)?;
    if p.is_boundary(id) || is_sum(&n.kind) || sides(p, id, true).is_empty() || sides(p, id, false).is_empty() {
        return None;
    }
    let (m, _) = meeting(root).ok().filter(|m| m.0.path == path)?;
    let ends = |x: NodeId| Some(x) == Some(m.left) || Some(x) == m.right;
    if upstream(p, id).into_iter().any(ends) {
        return Some(false);
    }
    [Some(m.left), m.right].into_iter().flatten().any(|s| upstream(p, s).contains(&id)).then_some(true)
}

/// A part behind the sum goes in front of it: every key gets its own.
pub(super) fn enter(root: &mut Arc<Patch>, id: NodeId) -> Outcome {
    let (m, _) = meeting(root)?;
    let mut taken = HashSet::new();
    edits::knob_names(root, &mut taken);
    let p = patch_at_mut(root, &m.path).ok_or("It isn't there any more.")?;
    let n = p.node(id).ok_or("It isn't there any more.")?;
    let (kind, name) = (n.kind.clone(), name_of(n));
    let no = |why: &str| Err(format!("“{name}” can't go into the voice. {why}"));
    fn first(k: &NodeKind) -> Option<&'static str> {
        endless(k).or_else(|| if let NodeKind::Sub(s) = k { s.nodes.iter().find_map(|n| first(&n.kind)) } else { None })
    }
    if let Some(why) = first(&kind) {
        return no(why);
    }
    if any_in(&kind, &is_sum) {
        return no("It adds voices together itself.");
    }
    if circles(p, id) {
        return no("It is part of a loop that runs through all voices together.");
    }
    let ins = sides(p, id, true);
    lift_out(p, id);
    let mut new = Vec::new();
    if !seat_before(p, &m, id, &ins, &mut new) {
        return no("Nothing arrives where the voices are added together.");
    }
    let opened = give_envelope(p, id, &taken, &mut new);
    find_room(p, id, &new, port(m.left, 0));
    edits::sweep(p);
    if let Some((Some((amount, knob)), _)) = &opened {
        let front = &mut Arc::make_mut(root).meta.sections;
        if let Some(s) = front.iter_mut().find(|s| s.params.contains(knob)) {
            let i = s.params.iter().position(|k| k == knob).map_or(0, |i| i + 1);
            s.params.insert(i, amount.clone());
        }
    }
    let by = opened.map_or(String::new(), |(_, env)| format!(", opened by {env}"));
    Ok(format!("Every key has its own “{name}” now{by}."))
}

/// What there is only one of behind the voices. Gates are shared: one is
/// open as long as any key is held. The rest rests in the middle.
fn share(p: &mut Patch, only: Option<&[NodeId]>, lost: &mut Vec<&'static str>) {
    let ids: Vec<NodeId> = p.nodes.iter().map(|n| n.id).filter(|id| only.is_none_or(|o| o.contains(id))).collect();
    for id in ids {
        let Some(n) = p.node_mut(id) else { continue };
        let at = n.pos;
        let (rest, what) = match &mut n.kind {
            NodeKind::Sub(s) => {
                if any(s, &|k| matches!(k, NodeKind::Prim(x) if x.is_poly_source())) {
                    share(Arc::make_mut(s), None, lost);
                }
                continue;
            }
            NodeKind::Prim(Prim::VoiceGate | Prim::VoiceTrigger) => {
                let sum = p.add_node("any key".into(), NodeKind::Prim(Prim::VoiceSum), at.unwrap_or_default().map(|x| x + 20.0));
                let top = p.add_node("at most one".into(), NodeKind::Prim(Prim::Min), at.unwrap_or_default().map(|x| x + 40.0));
                hand_over(p, port(id, 0), port(top, 0), sum);
                let _ = p.connect(port(id, 0), port(sum, 0));
                let _ = p.connect(port(sum, 0), port(top, 0));
                edits::set_input(p, port(top, 1), 1.0);
                for n in [sum, top] {
                    if at.is_none() {
                        unplace(p, n);
                    } else {
                        actions::step_aside(p, None, n);
                    }
                }
                continue;
            }
            NodeKind::Prim(Prim::VoiceNote) => (60.0, "the key's pitch"),
            NodeKind::Prim(Prim::VoiceVelocity) => (0.8, "how hard a key is struck"),
            NodeKind::Prim(Prim::VoicePressure) => (0.0, "pressure"),
            NodeKind::Prim(Prim::VoiceRandom) => (0.0, "chance"),
            NodeKind::Prim(Prim::VoiceUnison) => (0.0, "unison"),
            NodeKind::Prim(Prim::VoiceSyllable) => (0.0, "syllables"),
            NodeKind::Prim(Prim::VoiceSlide) => (0.0, "slides"),
            _ => continue,
        };
        n.kind = NodeKind::Prim(Prim::Const(rest));
        if !lost.contains(&what) {
            lost.push(what);
        }
    }
}

/// Copies of the parts that move `id`, for all keys together: what comes
/// from a key by itself can't be used behind the voices.
fn share_movers(p: &mut Patch, id: NodeId, but: &[Port], lost: &mut Vec<&'static str>) -> Result<Vec<NodeId>, String> {
    let controls: Vec<Edge> = p.edges.iter().copied().filter(|e| e.to.node == id && !but.contains(&e.to) && many_voices(p, e.from)).collect();
    let mut cone: Vec<NodeId> = Vec::new();
    let mut todo: Vec<NodeId> = controls.iter().map(|e| e.from.node).collect();
    while let Some(n) = todo.pop() {
        if cone.contains(&n) {
            continue;
        }
        if let Some(x) = p.node(n).filter(|x| any_in(&x.kind, &sings)) {
            return Err(format!("“{}” plays into it, and every key has its own.", name_of(x)));
        }
        cone.push(n);
        for e in p.edges.iter().filter(|e| e.to.node == n) {
            let number = matches!(p.node(e.from.node).map(|n| &n.kind), Some(NodeKind::Prim(Prim::Const(_))));
            if number || many_voices(p, e.from) {
                todo.push(e.from.node);
            }
        }
    }
    let copy = double(p, &cone, [0.0, 0.0]);
    let new: Vec<NodeId> = cone.iter().filter_map(|n| copy.get(n).copied()).collect();
    let of = |q: Port| port(copy.get(&q.node).copied().unwrap_or(q.node), q.port);
    for e in controls {
        let _ = p.connect(of(e.from), e.to);
    }
    share(p, Some(&new), lost);
    // The old ones go, unless something else in the voice needs them.
    while let Some(gone) = cone.iter().position(|n| !p.edges.iter().any(|e| e.from.node == *n)) {
        p.remove_node(cone.swap_remove(gone));
    }
    Ok(new)
}

/// Seconds after which a short note has died away, up to `most`.
fn dies_away(p: &Arc<Patch>, most: f32) -> Option<f32> {
    use innards_engine::{Clock, CompileOptions, Engine, Event, Host, Timed};
    const RATE: f32 = 24_000.0;
    const N: usize = 1200;
    let (h, mut e): (Host, Engine) = Host::new(p, CompileOptions::new(RATE, 1), p.meta.voice.unwrap_or_default()).ok()?;
    let mut out = vec![vec![0.0; N]; p.outputs.len()];
    let key = 60;
    let events = [Timed { frame: 0, event: Event::on(key, 0.8) }, Timed { frame: N as u32 - 1, event: Event::off(key) }];
    (0..(most * RATE) as usize / N).find_map(|i| {
        let mut outs: Vec<&mut [f32]> = out.iter_mut().map(|o| &mut o[..]).collect();
        e.process(&Clock::default(), &[], if i == 0 { &events } else { &[] }, &mut outs);
        (i > 0 && h.sounding_voices() == 0).then_some(i as f32 * N as f32 / RATE)
    })
}

/// A part of the voice goes behind the sum: all keys share one.
pub(super) fn leave(root: &mut Arc<Patch>, id: NodeId) -> Outcome {
    let name = patch_at(root, &meeting(root)?.0.path).and_then(|p| p.node(id)).map_or(String::new(), name_of);
    let before = root.clone();
    let text = carry_out(root, id)?;
    // An amplifier is what lets notes end: hear whether they still do.
    match dies_away(&before, 6.0) {
        Some(t) if dies_away(root, t + 3.0).is_none() => {
            Err(format!("“{name}” can't be shared. It ends the notes: without it in the voice, every key would sound for ever."))
        }
        _ => Ok(text),
    }
}

fn carry_out(root: &mut Arc<Patch>, id: NodeId) -> Outcome {
    let (m, _) = meeting(root)?;
    let p = patch_at_mut(root, &m.path).ok_or("It isn't there any more.")?;
    let n = p.node(id).ok_or("It isn't there any more.")?;
    let (kind, name) = (n.kind.clone(), name_of(n));
    let no = |why: &str| Err(format!("“{name}” can't be shared. {why}"));
    let ins = sides(p, id, true);
    if ins.is_empty() || sings(&kind) {
        return no("It makes sound itself; no sound goes through it.");
    }
    if circles(p, id) {
        return no("It is part of a loop inside the voice.");
    }
    // Who listens to the sums, by side.
    let from = |p: &Patch, s: NodeId| p.edges.iter().filter(|e| e.from.node == s).map(|e| e.to).collect::<Vec<Port>>();
    let (mut lefts, mut rights) = (from(p, m.left), m.right.map_or(Vec::new(), |s| from(p, s)));
    if m.right.is_none() {
        (rights, lefts) = lefts.into_iter().partition(|to| is_right(&end_name(p, *to)));
    }
    let old: HashSet<NodeId> = p.nodes.iter().map(|n| n.id).collect();
    lift_out(p, id);
    let mut lost = Vec::new();
    let movers = match share_movers(p, id, &ins, &mut lost) {
        Ok(new) => new,
        Err(why) => return no(&why),
    };
    share(p, Some(&[id]), &mut lost);
    plain_ends(p, &m);

    // Is it the same sound on both sides, one sum is enough.
    let source = |p: &Patch, s: NodeId| p.edge_into(port(s, 0)).map(|e| e.from);
    let right = m.right.filter(|s| source(p, *s) != source(p, m.left));
    if let Some(s) = m.right.filter(|_| right.is_none()) {
        p.remove_node(s);
    }
    let mut new = Vec::new();
    let (l, r) = (port(m.left, 0), port(right.unwrap_or(m.left), 0));
    let outs = sides(p, id, false);
    let Some(&a) = outs.first() else { return no("Nothing comes out of it.") };
    let b = if outs.len() > 1 {
        pour_in(p, &ins, l, r, &mut new);
        outs[1]
    } else if right.is_some() {
        // One for each side.
        let twin = twin(p, id, &ins);
        new.push(twin);
        let _ = p.connect(l, ins[0]);
        let _ = p.connect(r, port(twin, ins[0].port));
        port(twin, a.port)
    } else {
        pour_in(p, &ins, l, r, &mut new);
        a
    };
    let a = if rights.is_empty() && !alike(p, a, b) { halves(p, a, b, &mut new) } else { a };
    for (ends, out) in [(&lefts, a), (&rights, b)] {
        for to in ends {
            let _ = p.connect(out, *to);
        }
    }
    // It stays where it is seen; what comes before it now moves there.
    if p.node(id).is_some_and(|n| n.pos.is_some()) {
        let sums: Vec<(NodeId, Port)> = [m.left, right.unwrap_or(m.left)].iter().zip(&ins).map(|(s, i)| (*s, *i)).collect();
        for (i, (sum, to)) in sums.iter().enumerate() {
            if i == 0 || *sum != sums[0].0 {
                stand_before(p, *sum, *to);
                actions::step_aside(p, None, *sum);
            }
        }
        for n in &new {
            let to = p.edges.iter().find(|e| e.from.node == *n).map(|e| e.to);
            if let Some(to) = to.filter(|_| p.node(*n).is_some_and(|n| matches!(&n.kind, NodeKind::Sub(s) if s.name == blocks::MIXER))) {
                stand_before(p, *n, to);
            }
            actions::step_aside(p, None, *n);
        }
        let movers: Vec<NodeId> = p.nodes.iter().map(|n| n.id).filter(|n| !old.contains(n) && !new.contains(n)).collect();
        gather_below(p, &movers, id);
    } else {
        find_room(p, id, &new, port(m.left, 0));
    }
    edits::sweep(p);
    let mut text = format!("All keys share one “{name}” now.");
    if !movers.is_empty() && lost.is_empty() {
        text += " What opens it starts with every key.";
    }
    if let Some((last, rest)) = lost.split_last() {
        let list = if rest.is_empty() { last.to_string() } else { format!("{} and {last}", rest.join(", ")) };
        text += &format!(" There, {list} can't move it any more.");
    }
    Ok(text)
}

/// Lays new parts out as a group of their own under everything, left of the
/// part they are for.
fn gather_below(p: &mut Patch, ids: &[NodeId], near: NodeId) {
    let f = p.copy(ids);
    let mut group = Patch { nodes: f.nodes, edges: f.edges, ..Patch::default() };
    group.nodes.iter_mut().for_each(|n| n.pos = None);
    let mut at = Places::new();
    let own = Scene::new(&group, &mut at).bounds;
    let tall = |n: &innards_engine::Node| Some(n.pos?[1] + actions::face_of(p, n.id)?.size.y);
    let floor = p.nodes.iter().filter(|n| !ids.contains(&n.id)).filter_map(tall).fold(f32::MIN, f32::max);
    let Some(x) = p.node(near).and_then(|n| n.pos).map(|q| q[0]) else { return };
    let by = [x - 60.0 - own.right(), floor + 60.0 - own.y];
    for id in ids {
        // Numbers without a place are drawn in the part they belong to.
        if let Some(n) = p.node_mut(*id) {
            n.pos = at.get(id).map(|q| [(q[0] + by[0]).round(), (q[1] + by[1]).round()]);
        }
    }
}

/// Another one with the same settings and cables, except for the sound.
fn twin(p: &mut Patch, id: NodeId, ins: &[Port]) -> NodeId {
    let f = p.copy(&[id]);
    let new = p.paste(&f, [0.0, 120.0])[0];
    let controls: Vec<Edge> = p.edges.iter().copied().filter(|e| e.to.node == id && !ins.contains(&e.to)).collect();
    for e in controls {
        let to = port(new, e.to.port);
        match p.node(e.from.node).map(|n| &n.kind) {
            Some(NodeKind::Prim(Prim::Const(v))) => {
                let v = *v;
                edits::set_input(p, to, v);
            }
            _ => {
                let _ = p.connect(e.from, to);
            }
        }
    }
    new
}

/// Two halves of the same sound in front of a sum are that sound.
fn plain_ends(p: &mut Patch, m: &Meeting) {
    let Some(e) = p.edge_into(port(m.left, 0)) else { return };
    let mixer = matches!(p.node(e.from.node).map(|n| &n.kind), Some(NodeKind::Sub(s)) if s.name == blocks::MIXER && s.meta.category == blocks::CATEGORY);
    let into = |i: usize| p.edge_into(port(e.from.node, i)).map(|e| e.from);
    if mixer
        && let (Some(a), Some(b)) = (into(0), into(1))
        && a == b
        && into(2).is_none()
        && into(3).is_none()
    {
        p.remove_node(e.from.node);
        let _ = p.connect(a, port(m.left, 0));
    }
}

/// The effects behind an instrument that could go into its voice.
pub(super) fn behind(p: &Project, synth: u64) -> Vec<(u64, String)> {
    let Some((t, _)) = p.device(synth).filter(|(t, _)| t.instrument.as_ref().is_some_and(|i| i.id == synth)) else { return Vec::new() };
    t.inserts.iter().map(|d| (d.id, d.name.clone())).collect()
}
