//! Cables that do what was meant. Plugging an envelope straight into a
//! cutoff, a second sound into a full socket or eight voices into a speaker
//! is nearly always the start of three more steps; these take them.
//! Everything they add is an ordinary part that can be seen and changed, and
//! ⌥ while dropping gives the plain cable.

use std::collections::HashSet;
use std::sync::Arc;

use innards_devices::blocks;
use innards_engine::{Edge, NodeId, NodeKind, Patch, Port, Prim};
use innards_ui::widgets::Unit;

use super::edits;
use crate::parts::nodeface::{Role, input_facts, role};

/// What a cable brought along.
#[derive(Default)]
pub struct Plugged {
    /// Parts that are new, to be given room.
    pub new: Vec<NodeId>,
    /// What happened, for people.
    pub told: Option<String>,
}

/// Where a patch is.
#[derive(Clone, Copy, PartialEq)]
pub struct Site {
    /// The device itself, not something inside it.
    pub root: bool,
    /// Played by keys.
    pub instrument: bool,
}

fn port(node: NodeId, port: usize) -> Port {
    Port { node, port }
}

fn kernel_group(k: &NodeKind) -> Option<(&str, &'static str)> {
    let NodeKind::Prim(Prim::Kernel(k)) = k else { return None };
    Some((&k.kind, k.def()?.group))
}

/// Does this output carry a different signal for every voice?
pub fn many_voices(p: &Patch, from: Port) -> bool {
    fn walk(p: &Patch, ins: &[bool], from: Port, seen: &mut HashSet<Port>) -> bool {
        if !seen.insert(from) {
            return false;
        }
        let Some(n) = p.node(from.node) else { return false };
        let feeds = |i: usize, seen: &mut HashSet<Port>| p.edge_into(port(n.id, i)).is_some_and(|e| walk(p, ins, e.from, seen));
        match &n.kind {
            NodeKind::Input(i) => ins.get(*i).copied().unwrap_or(false),
            NodeKind::Output(_) | NodeKind::Prim(Prim::VoiceSum) => false,
            NodeKind::Prim(x) if x.is_poly_source() => true,
            NodeKind::Prim(_) => (0..n.kind.num_inputs()).any(|i| feeds(i, seen)),
            NodeKind::Sub(s) => {
                let inside: Vec<bool> = (0..s.inputs.len()).map(|i| feeds(i, &mut seen.clone())).collect();
                let out = s.nodes.iter().find(|o| matches!(o.kind, NodeKind::Output(i) if i == from.port));
                out.and_then(|o| s.edge_into(port(o.id, 0))).is_some_and(|e| walk(s, &inside, e.from, &mut HashSet::new()))
            }
        }
    }
    walk(p, &[], from, &mut HashSet::new())
}

/// A sound or a movement between −1 and 1: next to nothing where a frequency
/// is wanted.
fn moves(p: &Patch, from: Port) -> bool {
    let Some(n) = p.node(from.node) else { return false };
    let name = p.output_name(from);
    match &n.kind {
        NodeKind::Prim(Prim::Kernel(_)) => {
            let (kind, group) = kernel_group(&n.kind).unwrap_or(("", ""));
            // What only passes on or measures can be anything.
            !matches!(kind, "slew" | "s&h" | "quantize" | "steps" | "pitch.track" | "sample.read" | "delay" | "env.points" | "dcblock")
                && !group.is_empty()
                && !name.contains("hz")
                && name != "db"
        }
        NodeKind::Prim(Prim::Circuit { .. }) => true,
        NodeKind::Prim(x) => {
            use Prim::*;
            matches!(x, VoiceGate | VoiceVelocity | VoiceRandom | VoiceUnison | VoicePressure | ModWheel | Playing | Sin2Pi | Tanh)
        }
        // Whole voices and filters inside a synth are sounds as well.
        NodeKind::Sub(s) => s.meta.category != blocks::CATEGORY && matches!(name.as_str(), "out" | "left" | "right" | "env"),
        _ => false,
    }
}

/// Does nothing but hold a value: a number, or a knob.
fn still(p: &Patch, from: Port) -> bool {
    matches!(p.node(from.node).map(|n| &n.kind), Some(NodeKind::Prim(Prim::Const(_) | Prim::Param(_))))
}

fn block_of<'a>(p: &'a Patch, id: NodeId, name: &str) -> Option<&'a Arc<Patch>> {
    match p.node(id).map(|n| &n.kind) {
        Some(NodeKind::Sub(s)) if s.meta.category == blocks::CATEGORY && s.name == name => Some(s),
        _ => None,
    }
}

/// Add a block with its values set.
pub fn add_block(p: &mut Patch, name: &str, at: [f32; 2]) -> Option<NodeId> {
    let b = blocks::find(name)?;
    let label = p.fresh_label(name);
    let id = p.add_node(label, NodeKind::Sub(b.patch.clone()), at);
    set_rest(p, id);
    Some(id)
}

/// An open input of a patch reads 0. Blocks know better values.
pub fn set_rest(p: &mut Patch, id: NodeId) {
    let Some(NodeKind::Sub(s)) = p.node(id).map(|n| n.kind.clone()) else { return };
    let Some(b) = blocks::find(&s.name).filter(|_| s.meta.category == blocks::CATEGORY) else { return };
    for (name, v) in b.rest {
        if let Some(i) = s.inputs.iter().position(|n| n == name)
            && p.edge_into(port(id, i)).is_none()
        {
            edits::set_input(p, port(id, i), *v);
        }
    }
}

/// Connect `from` to `to`, with what that needs.
pub fn plug(p: &mut Patch, site: Site, from: Port, to: Port) -> Plugged {
    let mut out = Plugged::default();
    plug_into(p, site, from, to, &mut out);
    both_sides(p, site, from, to, &mut out);
    round(p, from, &mut out);
    out
}

/// A cable that closes a loop needs one sample of time to go round in.
fn round(p: &mut Patch, from: Port, out: &mut Plugged) {
    fn waits(k: &NodeKind) -> bool {
        match k {
            NodeKind::Prim(Prim::Delay1) => true,
            NodeKind::Sub(s) => s.nodes.iter().any(|n| waits(&n.kind)),
            _ => false,
        }
    }
    let at_once = |p: &Patch, e: &Edge| {
        let (mut seen, mut todo) = (HashSet::new(), vec![e.to.node]);
        while let Some(n) = todo.pop() {
            if p.node(n).is_none_or(|n| waits(&n.kind)) || !seen.insert(n) {
                continue;
            }
            if n == e.from.node {
                return true;
            }
            todo.extend(p.edges.iter().filter(|x| x.from.node == n).map(|x| x.to.node));
        }
        false
    };
    let Some(e) = p.edges.iter().copied().find(|e| e.from == from && at_once(p, e)) else { return };
    let label = p.fresh_label("one sample");
    let id = edits::insert(p, e, &label, NodeKind::Prim(Prim::Delay1), [0.0; 2]);
    stand_before(p, id, e.to);
    out.new.push(id);
    // Short enough for one line together.
    let first = out.told.take().and_then(|t| Some(t.split(['.', ',']).next()?.to_string() + ". ")).unwrap_or_default();
    out.told = Some(first + "The loop got one sample of delay.");
}

/// Stand `id` in front of the input it feeds, level with it. What is right
/// of there moves on if that takes more room than there is.
pub(super) fn stand_before(p: &mut Patch, id: NodeId, to: Port) {
    const AIR: f32 = 40.0;
    let face = |p: &Patch, n: NodeId| super::actions::face_of(p, n);
    let (Some(me), Some(q)) = (face(p, id), p.node(to.node).and_then(|n| n.pos)) else { return };
    let input = face(p, to.node).and_then(|f| f.inputs.get(to.port).map(|s| s.at.y)).unwrap_or(0.0);
    let y = q[1] + input - me.outputs.first().map_or(0.0, |s| s.at.y);
    let edge = p.nodes.iter().filter(|n| n.id != id).filter_map(|n| {
        let (at, size) = (n.pos?, face(p, n.id)?.size);
        (at[0] < q[0] - 2.0 && at[1] < y + me.size.y && at[1] + size.y > y).then_some(at[0] + size.x)
    });
    let edge = edge.fold(f32::MIN, f32::max);
    let missing = (me.size.x + 2.0 * AIR - (q[0] - edge)).max(0.0);
    for n in p.nodes.iter_mut().filter(|n| n.id != id) {
        if let Some(at) = &mut n.pos
            && at[0] >= q[0] - 2.0
        {
            at[0] += missing;
        }
    }
    if let Some(n) = p.node_mut(id) {
        n.pos = Some([(q[0] + missing - AIR - me.size.x).round(), y.round()]);
    }
}

/// In the gap between two parts, for something this wide.
fn between(p: &Patch, a: Port, b: Port, wide: f32) -> [f32; 2] {
    let at = |n| p.node(n).and_then(|n| n.pos).unwrap_or_default();
    let (start, end) = (at(a.node), at(b.node));
    let left = start[0] + super::actions::face_of(p, a.node).map_or(0.0, |f| f.size.x);
    let out = super::actions::face_of(p, a.node).and_then(|f| f.outputs.get(a.port).map(|s| s.at.y)).unwrap_or(0.0);
    let x = ((left + end[0] - wide) * 0.5).max(left + 30.0);
    [x.round(), (start[1] + out - 18.0).round()]
}

fn plug_into(p: &mut Patch, site: Site, from: Port, to: Port, out: &mut Plugged) {
    let old = p.edge_into(to).map(|e| e.from);
    let kind = p.node(to.node).map(|n| n.kind.clone());
    let named = matches!(kind, Some(NodeKind::Prim(Prim::Kernel(_) | Prim::Circuit { .. }) | NodeKind::Sub(_)));
    let facts = input_facts(p, to).filter(|_| named);
    let note = matches!(p.node(from.node).map(|n| &n.kind), Some(NodeKind::Prim(Prim::VoiceNote)));
    if let Some((_, Unit::Hz, default, _)) = facts
        && (note || moves(p, from))
    {
        if note {
            if let Some(f) = pitch_source(p, to.node) {
                let _ = p.connect(f, to);
            } else if let Some(id) = add_block(p, blocks::PITCH, [0.0; 2]) {
                let _ = p.connect(port(id, 0), to);
                stand_before(p, id, to);
                out.new.push(id);
            }
            out.told = Some("The key's number was turned into its frequency".into());
            return;
        }
        // Moved already: one more sweep behind the first one, unless that
        // one still has nothing to move it.
        if let Some(o) = old
            && block_of(p, o.node, blocks::SWEEP).is_some()
            && p.edge_into(port(o.node, 1)).is_none()
        {
            let _ = p.connect(from, port(o.node, 1));
            return;
        }
        if let Some(id) = add_block(p, blocks::SWEEP, [0.0; 2]) {
            match old {
                // A value of its own goes along, wherever it came from.
                Some(o) => {
                    p.disconnect(port(id, 0));
                    edits::sweep(p);
                    let _ = p.connect(o, port(id, 0));
                }
                None => edits::set_input(p, port(id, 0), default),
            }
            let _ = p.connect(from, port(id, 1));
            let _ = p.connect(port(id, 0), to);
            stand_before(p, id, to);
            out.new.push(id);
            let what = match p.input_name(to).as_str() {
                "hz" => "frequency".to_string(),
                w => w.to_string(),
            };
            out.told = Some(format!("It moves the {what} by octaves now, up to 3. ⌥ gives a plain cable."));
        }
        return;
    }

    let speaker = matches!(kind, Some(NodeKind::Output(_)));
    let sum = matches!(kind, Some(NodeKind::Prim(Prim::VoiceSum)));
    let sound = speaker || sum || facts.as_ref().is_some_and(|f| role(&p.input_name(to), Some(&f.0), false) == Role::Audio);

    // Voices come together where one sound is wanted.
    let whole = kind.as_ref().and_then(kernel_group).is_some_and(|(k, g)| g == "space" || matches!(k, "echo" | "multitap" | "looper"));
    if site.root && (speaker || whole) && many_voices(p, from) {
        if let Some(o) = old
            && matches!(p.node(o.node).map(|n| &n.kind), Some(NodeKind::Prim(Prim::VoiceSum)))
        {
            return plug_into(p, site, from, port(o.node, 0), out);
        }
        // One that exists already will do.
        let there = p.nodes.iter().find(|n| matches!(n.kind, NodeKind::Prim(Prim::VoiceSum)) && p.edge_into(port(n.id, 0)).is_some_and(|e| e.from == from));
        let id = match there.map(|n| n.id) {
            Some(id) => id,
            None => {
                let at = between(p, from, to, 84.0);
                let label = p.fresh_label("sum voices");
                let id = p.add_node(label, NodeKind::Prim(Prim::VoiceSum), at);
                let _ = p.connect(from, port(id, 0));
                out.new.push(id);
                out.told.get_or_insert("All voices are added together first".into());
                id
            }
        };
        return plug_into(p, site, port(id, 0), to, out);
    }

    if sound
        && let Some(o) = old
        && o != from
        && !still(p, o)
    {
        // A mixer in front has room for it, or gets there.
        if let Some(m) = block_of(p, o.node, blocks::MIXER) {
            let free = (0..m.inputs.len()).find(|i| m.inputs[*i].starts_with("in ") && p.edge_into(port(o.node, *i)).is_none());
            if let Some(i) = free {
                let _ = p.connect(from, port(o.node, i));
                return;
            }
        }
        if let Some(id) = add_block(p, blocks::MIXER, [0.0; 2]) {
            let _ = p.connect(o, port(id, 0));
            let _ = p.connect(from, port(id, 1));
            let _ = p.connect(port(id, 0), to);
            stand_before(p, id, to);
            out.new.push(id);
            out.told = Some("Both are mixed now. ⌥ replaces what was there.".into());
            return;
        }
    }
    let _ = p.connect(from, to);
}

pub(super) fn other_side(name: &str) -> Option<String> {
    match name {
        "left" => Some("right".into()),
        "l" => Some("r".into()),
        _ => name.strip_suffix(" left").map(|s| format!("{s} right")),
    }
}

/// What goes into a left side only belongs on the right as well.
fn both_sides(p: &mut Patch, site: Site, from: Port, to: Port, out: &mut Plugged) {
    let Some(n) = p.node(to.node) else { return };
    let Some(right) = other_side(&p.input_name(to)) else { return };
    let twin = match &n.kind {
        NodeKind::Output(_) => {
            let i = p.outputs.iter().position(|o| *o == right);
            p.nodes.iter().find(|n| matches!(n.kind, NodeKind::Output(k) if Some(k) == i)).map(|n| port(n.id, 0))
        }
        k => (0..k.num_inputs()).map(|i| port(to.node, i)).find(|q| p.input_name(*q) == right),
    };
    let Some(twin) = twin.filter(|t| p.edge_into(*t).is_none()) else { return };
    let partner = other_side(&p.output_name(from)).and_then(|r| {
        let outs = p.node(from.node)?.kind.num_outputs();
        (0..outs).map(|i| port(from.node, i)).find(|q| p.output_name(*q) == r)
    });
    // The same path, voices added and all.
    let from = partner.or_else(|| p.edge_into(to).map(|e| e.from)).unwrap_or(from);
    plug_into(p, site, from, twin, out);
}

/// `id` was put into the cable `e`. Where that was the left half of a pair,
/// the right half goes through it as well.
pub fn both_through(p: &mut Patch, id: NodeId, e: Edge) {
    let twin_in = |p: &Patch, to: Port| -> Option<Port> {
        let n = p.node(to.node)?;
        let right = other_side(&p.input_name(to))?;
        if let NodeKind::Output(_) = n.kind {
            let i = p.outputs.iter().position(|o| *o == right)?;
            return p.nodes.iter().find(|n| matches!(n.kind, NodeKind::Output(k) if k == i)).map(|n| port(n.id, 0));
        }
        (0..n.kind.num_inputs()).map(|i| port(to.node, i)).find(|q| p.input_name(*q) == right)
    };
    let twin_out = |p: &Patch, from: Port| -> Option<Port> {
        let right = other_side(&p.output_name(from))?;
        let n = p.node(from.node)?.kind.num_outputs();
        (0..n).map(|i| port(from.node, i)).find(|q| p.output_name(*q) == right)
    };
    // Only what has two sides itself.
    let Some(new_out) = (0..p.node(id).map_or(0, |n| n.kind.num_outputs())).map(|i| port(id, i)).find(|q| p.output_name(*q) == "right") else { return };
    let source = twin_out(p, e.from).unwrap_or(e.from);
    if let Some(q) = (0..p.node(id).map_or(0, |n| n.kind.num_inputs())).map(|i| port(id, i)).find(|q| p.input_name(*q) == "right")
        && p.edge_into(q).is_none()
    {
        let _ = p.connect(source, q);
    }
    if let Some(t) = twin_in(p, e.to)
        && p.edge_into(t).is_none_or(|x| x.from == source)
    {
        let _ = p.connect(new_out, t);
    }
}

/// Where the value of an input is really set: in front of the sweep, if
/// there is one.
pub fn set_point(p: &Patch, to: Port) -> Port {
    match p.edge_into(to) {
        Some(e) if block_of(p, e.from.node, blocks::SWEEP).is_some() => set_point(p, port(e.from.node, 0)),
        _ => to,
    }
}

/// What a knob for this input would be called.
pub fn purpose(p: &Patch, to: Port) -> String {
    let own = p.input_name(to).to_lowercase();
    let fed = || p.edges.iter().find(|e| e.from.node == to.node).map(|e| purpose(p, e.to));
    if block_of(p, to.node, blocks::SWEEP).is_some() {
        let what = fed().filter(|w| w != "hz").unwrap_or("frequency".into());
        return match own.as_str() {
            "octaves" => format!("{what} sweep"),
            "by" => format!("{what} moved by"),
            _ => what,
        };
    }
    if let Some(m) = block_of(p, to.node, blocks::MIXER)
        && let Some(k) = own.strip_prefix("level ")
        && let Some(i) = m.inputs.iter().position(|n| *n == format!("in {k}"))
        && let Some(n) = p.edge_into(port(to.node, i)).and_then(|e| p.node(e.from.node))
    {
        return format!("{} level", crate::parts::nodeface::name_of(n));
    }
    if matches!(own.as_str(), "level" | "mix" | "time" | "feedback" | "in 1" | "in 2") && matches!(p.node(to.node).map(|n| &n.kind), Some(NodeKind::Prim(Prim::Kernel(_)))) {
        return format!("{} {own}", p.node(to.node).map_or("", |n| n.label.as_str()));
    }
    own
}

/// What already gives this patch the frequency of the key.
fn pitch_source(p: &Patch, but: NodeId) -> Option<Port> {
    let block = p.nodes.iter().find(|n| block_of(p, n.id, blocks::PITCH).is_some()).map(|n| port(n.id, 0));
    let given = || p.nodes.iter().find(|n| matches!(n.kind, NodeKind::Input(i) if p.inputs.get(i).is_some_and(|x| x == "hz"))).map(|n| port(n.id, 0));
    let shared = || {
        p.edges.iter().filter(|e| e.to.node != but && !still(p, e.from)).find_map(|e| {
            let n = p.node(e.to.node)?;
            (sings(&n.kind) && p.input_name(e.to) == "hz").then_some(e.from)
        })
    };
    block.or_else(given).or_else(shared)
}

/// Things that play a note at `hz`.
pub(super) fn sings(k: &NodeKind) -> bool {
    match k {
        NodeKind::Sub(s) => s.name == "tuned loop" && s.meta.category == blocks::CATEGORY,
        k => kernel_group(k).is_some_and(|(k, g)| matches!(g, "oscillator" | "physical" | "voice") && k != "pulse.train"),
    }
}

/// A new part in a synth gets what the keys and the song have for it.
/// `taken` are inputs that something else is meant for.
pub fn feed(p: &mut Patch, site: Site, id: NodeId, taken: Option<usize>) -> Vec<NodeId> {
    let mut new = Vec::new();
    let Some(n) = p.node(id) else { return new };
    let (kind, at) = (n.kind.clone(), n.pos.unwrap_or_default());
    let sings = sings(&kind);
    let block = matches!(&kind, NodeKind::Sub(s) if s.meta.category == blocks::CATEGORY);
    let Some((short, group)) = kernel_group(&kind).or(block.then_some(("", "block"))) else { return new };
    let mut row = 0.0;
    for i in 0..kind.num_inputs() {
        let to = port(id, i);
        if taken == Some(i) || p.edge_into(to).is_some() {
            continue;
        }
        let name = p.input_name(to);
        let keys = site.instrument;
        let struck = matches!(group, "physical" | "sampler") || matches!(short, "adsr" | "ahd" | "env.points");
        let prim = match name.as_str() {
            "hz" if keys && sings => {
                let found = pitch_source(p, id);
                let from = found.or_else(|| {
                    let b = add_block(p, blocks::PITCH, [at[0] - 300.0, at[1]])?;
                    new.push(b);
                    Some(port(b, 0))
                });
                if let Some(f) = from {
                    let _ = p.connect(f, to);
                }
                continue;
            }
            "gate" if keys && group != "dynamics" => Prim::VoiceGate,
            "trig" if keys && struck => Prim::VoiceTrigger,
            "velocity" if keys => Prim::VoiceVelocity,
            "note" if keys => Prim::VoiceNote,
            "beats" if short == "steps" => Prim::Beat,
            _ => continue,
        };
        let same = |n: &innards_engine::Node| match &n.kind {
            NodeKind::Prim(x) => x.name() == prim.name(),
            NodeKind::Input(i) => p.inputs.get(*i) == Some(&name),
            _ => false,
        };
        let from = match p.nodes.iter().find(|n| same(n)).map(|n| n.id) {
            Some(n) => n,
            None => {
                let label = p.fresh_label(&crate::parts::nodeface::title(&NodeKind::Prim(prim.clone())).to_lowercase());
                let n = p.add_node(label, NodeKind::Prim(prim), [at[0] - 170.0, at[1] + 34.0 + row]);
                row += 44.0;
                new.push(n);
                n
            }
        };
        let _ = p.connect(port(from, 0), to);
    }
    new
}

/// The shortest synth there is, ready to be played and changed.
pub fn simple_voice(p: &mut Patch) -> Option<Vec<NodeId>> {
    let site = Site { root: true, instrument: true };
    let speaker = p.nodes.iter().find(|n| matches!(n.kind, NodeKind::Output(0)))?.id;
    let end = p.node(speaker)?.pos.unwrap_or([900.0, 0.0]);
    let at = |x: f32, y: f32| [end[0] + x, end[1] + y];
    let kernel = |k: &str| NodeKind::Prim(Prim::kernel(k));
    let osc = p.add_node("oscillator".into(), kernel("osc"), at(-900.0, -60.0));
    let env = p.add_node("envelope".into(), kernel("adsr"), at(-900.0, 190.0));
    let amp = add_block(p, "amplifier", at(-480.0, -20.0))?;
    let mut new = vec![osc, env, amp];
    new.extend(feed(p, site, osc, None));
    new.extend(feed(p, site, env, None));
    let input = |p: &Patch, id: NodeId, name: &str| (0..8).map(|i| port(id, i)).find(|q| p.input_name(*q) == name);
    let (x, by, level) = (input(p, amp, "in")?, input(p, amp, "by")?, input(p, amp, "level")?);
    edits::set_input(p, level, 0.3);
    p.disconnect(by);
    edits::sweep(p);
    let _ = p.connect(port(osc, 0), x);
    let _ = p.connect(port(env, 0), by);
    new.extend(plug(p, site, port(amp, 0), port(speaker, 0)).new);
    Some(new)
}
