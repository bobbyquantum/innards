//! What a faceplate needs to know about a patch, worked out once per patch:
//! knobs, sections, which chip a section looks at, and which knob drives
//! which input of it.

use std::sync::Arc;

use innards_circuit::{Circuit, Netlist};
use innards_devices::{DeviceDef, Preset};
use innards_engine::{NodeId, NodeKind, ParamSpec, Patch, Port, Prim, View, find_by_labels, level_key, node_key, patch_at};
use innards_song::Device;

use super::wiring::Wiring;

pub struct Anatomy {
    pub patch: Arc<Patch>,
    pub specs: Vec<ParamSpec>,
    pub sections: Vec<Section>,
    pub wiring: Wiring,
    /// The stock device this is, or was before it was rewired.
    pub stock: Option<&'static DeviceDef>,
    /// The wiring is no longer the stock one.
    pub rewired: bool,
    pub presets: Vec<Preset>,
}

pub struct Section {
    pub title: String,
    pub view: View,
    /// Indices into [`Anatomy::specs`].
    pub params: Vec<usize>,
    pub source: Option<Source>,
}

/// The node a section looks at.
#[derive(Clone, Debug)]
pub struct Source {
    pub path: Vec<NodeId>,
    pub node: NodeId,
    /// Outputs of the node, for probing.
    pub outs: Vec<(u64, usize)>,
    /// The first chip in there that does the work.
    pub chip: Option<Chip>,
    /// Every chip in there, to find out what kind of signal comes out.
    pub kinds: Vec<String>,
    pub board: Option<Arc<Board>>,
}

#[derive(Clone, Debug)]
pub struct Chip {
    pub key: u64,
    pub kind: String,
    pub path: Vec<NodeId>,
    pub node: NodeId,
}

/// A circuit and who is connected to whom.
#[derive(Debug)]
pub struct Board {
    pub key: u64,
    pub path: Vec<NodeId>,
    pub node: NodeId,
    pub circuit: Arc<Circuit>,
    pub nets: Netlist,
}

/// What arrives at an input.
#[derive(Clone, Debug, PartialEq)]
pub enum Drive {
    /// Straight from this knob.
    Knob(usize),
    Fixed(f32),
    /// Computed on the way: a signal to probe.
    Moving((u64, usize)),
}

impl Anatomy {
    pub fn of(d: &Device) -> Self {
        let patch = d.patch.clone();
        let specs = d.param_specs();
        let index = |n: &String| specs.iter().position(|s| s.name == *n);
        let mut sections: Vec<Section> = patch
            .meta
            .sections
            .iter()
            .map(|s| Section {
                title: s.title.clone(),
                view: s.view,
                params: s.params.iter().filter_map(index).collect(),
                source: s.source.as_ref().and_then(|path| source(&patch, path)),
            })
            .collect();
        // Nothing may be out of reach.
        let stray: Vec<usize> = (0..specs.len()).filter(|i| !sections.iter().any(|s| s.params.contains(i))).collect();
        if !stray.is_empty() {
            let title = if sections.is_empty() { "Knobs" } else { "More" };
            sections.push(Section { title: title.into(), view: View::Knobs, params: stray, source: None });
        }
        for s in &mut sections {
            if s.source.is_none() {
                s.source = guess(&patch, &specs, s);
            }
        }
        // A patch from a file is a copy, so compare what is in it.
        let same = |def: &&DeviceDef| {
            let stock = innards_devices::patch(def.id);
            stock.is_some_and(|p| p.name == patch.name && format!("{p:?}") == format!("{patch:?}"))
        };
        let known = innards_devices::identify(&patch).or_else(|| innards_devices::devices().find(same));
        let stock = known.or_else(|| {
            // Its presets still make sense while the knobs are there.
            let like = |p: Arc<Patch>| {
                let knobs = Device::new(0, p.clone()).param_specs();
                p.name == patch.name && knobs.iter().all(|k| specs.iter().any(|s| s.name == k.name))
            };
            innards_devices::devices().find(|def| innards_devices::patch(def.id).is_some_and(like))
        });
        Self {
            wiring: Wiring::of(&patch, &specs),
            specs,
            sections,
            stock,
            rewired: stock.is_some() && known.is_none(),
            presets: stock.map_or(Vec::new(), |d| (d.presets)()),
            patch,
        }
    }

    pub fn spec(&self, name: &str) -> Option<usize> {
        self.specs.iter().position(|s| s.name == name)
    }

    /// What feeds the input called `port` of a chip.
    pub fn drive(&self, chip: &Chip, port: &str) -> Option<Drive> {
        let i = self.input(chip, port)?;
        Some(drive(&self.patch, &self.specs, &chip.path, chip.node, i))
    }

    /// The knobs among `of` that have a say in an input of a chip.
    pub fn behind(&self, chip: &Chip, port: &str, of: &[usize]) -> Vec<usize> {
        let Some(i) = self.input(chip, port) else { return Vec::new() };
        let has = |k: &usize| depends(&self.patch, &chip.path, chip.node, i, &self.specs[*k].name, &mut 400);
        of.iter().copied().filter(has).collect()
    }

    /// What the knobs alone make of an input of a chip, while nothing plays.
    pub fn at_rest(&self, chip: &Chip, port: &str, knob: &dyn Fn(usize) -> f32) -> Option<f32> {
        let i = self.input(chip, port)?;
        let v = at_rest(&self.patch, &self.specs, &chip.path, chip.node, i, knob, &mut 400);
        Some(v).filter(|v| v.is_finite())
    }

    /// Name of the output of a chip that is listened to most.
    pub fn output(&self, s: &Source) -> Option<String> {
        let chip = s.chip.as_ref()?;
        let NodeKind::Prim(prim) = &patch_at(&self.patch, &chip.path)?.node(chip.node)?.kind else { return None };
        let port = s.outs.iter().find(|o| o.0 == chip.key)?.1;
        prim.output_names().get(port).cloned()
    }

    fn input(&self, chip: &Chip, port: &str) -> Option<usize> {
        let p = patch_at(&self.patch, &chip.path)?;
        let NodeKind::Prim(prim) = &p.node(chip.node)?.kind else { return None };
        prim.input_names().iter().position(|n| n == port)
    }

    pub fn is_instrument(&self) -> bool {
        self.patch.inputs.is_empty()
    }
}

/// The chip a section names. Often a knob next to it has the same name, and
/// that isn't meant; and "glue" also finds the first of "glue left" and
/// "glue right".
pub fn source(root: &Patch, path: &str) -> Option<Source> {
    let (above, last) = path.rsplit_once('/').unwrap_or(("", path));
    let mut at = Vec::new();
    if !above.is_empty() {
        let (up, n) = find_by_labels(root, above)?;
        at = up;
        at.push(n);
    }
    let level = patch_at(root, &at)?;
    let chips = || level.nodes.iter().filter(|n| !matches!(n.kind, NodeKind::Prim(Prim::Param(_))));
    let n = chips().find(|n| n.label == last).or_else(|| chips().find(|n| n.label.starts_with(last)))?;
    source_at(root, at, n.id)
}

fn source_at(root: &Patch, path: Vec<NodeId>, node: NodeId) -> Option<Source> {
    let level = patch_at(root, &path)?;
    let kind = &level.node(node)?.kind;
    // Outputs in use first: nobody hears the others.
    let used = |port: usize| level.edges.iter().any(|e| e.from == Port { node, port });
    let mut outs: Vec<usize> = (0..kind.num_outputs()).collect();
    outs.sort_by_key(|p| !used(*p));
    let key = node_key(level_key(&path), node);
    let (mut chips, mut board) = (Vec::new(), None);
    collect(kind, &path, node, &mut chips, &mut board);
    Some(Source {
        outs: outs.into_iter().map(|p| (key, p)).collect(),
        kinds: chips.iter().map(|c: &Chip| c.kind.clone()).collect(),
        chip: chips.into_iter().next(),
        board: board.map(Arc::new),
        path,
        node,
    })
}

fn collect(kind: &NodeKind, path: &[NodeId], node: NodeId, chips: &mut Vec<Chip>, board: &mut Option<Board>) {
    let key = node_key(level_key(path), node);
    match kind {
        NodeKind::Prim(Prim::Kernel(k)) => {
            chips.push(Chip { key, kind: k.kind.clone(), path: path.to_vec(), node });
        }
        NodeKind::Prim(Prim::Circuit { circuit, .. }) if board.is_none() => {
            let nets = innards_circuit::nets(circuit);
            *board = Some(Board { key, path: path.to_vec(), node, circuit: circuit.clone(), nets });
        }
        NodeKind::Sub(p) => {
            let mut inner = path.to_vec();
            inner.push(node);
            for n in &p.nodes {
                collect(&n.kind, &inner, n.id, chips, board);
            }
        }
        _ => {}
    }
}

/// The chips a picture is made for, by kind.
pub fn shown_by(view: View) -> &'static [&'static str] {
    match view {
        View::Envelope => &["adsr", "ahd"],
        View::Filter => &["ladder", "svf", "acid", "comb", "formant"],
        View::Eq => &["eq8"],
        View::Sample | View::Pads => &["sampler", "slicer", "granular", "tapedeck"],
        View::Steps => &["steps", "env.points"],
        View::Voice => &["throat", "singer"],
        View::Grains => &["granular", "cloud"],
        View::Space => &["plate", "hall", "room", "spring", "shimmer", "convolve", "nonlin"],
        View::Reduction => &["comp", "glue", "limiter", "clipper", "gate", "transient"],
        View::Bands => &["multiband", "spectral.gate", "vocoder"],
        View::Pitch => &["autotune", "harmony"],
        _ => &[],
    }
}

/// Sections don't always name their chip: look for one of the right sort
/// that the section's first knob reaches.
fn guess(root: &Patch, specs: &[ParamSpec], s: &Section) -> Option<Source> {
    let kinds = shown_by(s.view);
    let first = *s.params.first()?;
    let (mut chips, mut board) = (Vec::new(), None);
    for n in &root.nodes {
        collect(&n.kind, &[], n.id, &mut chips, &mut board);
    }
    if s.view == View::Circuit {
        let b = board?;
        return source_at(root, b.path, b.node);
    }
    let fits: Vec<Chip> = chips.into_iter().filter(|c| kinds.contains(&c.kind.as_str())).collect();
    let reached = |c: &&Chip| {
        let arity = patch_at(root, &c.path).and_then(|p| p.node(c.node)).map_or(0, |n| n.kind.num_inputs());
        (0..arity).any(|i| depends(root, &c.path, c.node, i, &specs[first].name, &mut 400))
    };
    let c = fits.iter().find(reached).or(fits.first())?;
    source_at(root, c.path.clone(), c.node)
}

/// Follow a wire backwards to where its signal is made. Returns the level,
/// node and output, or `None` for an unconnected input.
fn origin(root: &Patch, path: &[NodeId], node: NodeId, input: usize) -> Option<(Vec<NodeId>, Port)> {
    let p = patch_at(root, path)?;
    let from = p.edge_into(Port { node, port: input })?.from;
    match &p.node(from.node)?.kind {
        NodeKind::Input(i) => {
            let (last, up) = path.split_last()?;
            origin(root, up, *last, *i)
        }
        NodeKind::Sub(c) => {
            let out = c.nodes.iter().find(|n| matches!(n.kind, NodeKind::Output(o) if o == from.port))?;
            let mut inner = path.to_vec();
            inner.push(from.node);
            origin(root, &inner, out.id, 0)
        }
        _ => Some((path.to_vec(), from)),
    }
}

fn drive(root: &Patch, specs: &[ParamSpec], path: &[NodeId], node: NodeId, input: usize) -> Drive {
    let Some((level, from)) = origin(root, path, node, input) else {
        let kind = patch_at(root, path).and_then(|p| p.node(node)).map(|n| &n.kind);
        return Drive::Fixed(match kind {
            Some(NodeKind::Prim(p)) => p.input_default(input),
            _ => 0.0,
        });
    };
    let kind = patch_at(root, &level).and_then(|p| p.node(from.node)).map(|n| &n.kind);
    match kind {
        Some(NodeKind::Prim(Prim::Param(s))) => match specs.iter().position(|q| q.name == s.name) {
            Some(i) => Drive::Knob(i),
            None => Drive::Fixed(s.default),
        },
        Some(NodeKind::Prim(Prim::Const(v))) => Drive::Fixed(*v),
        _ => Drive::Moving((node_key(level_key(&level), from.node), from.port)),
    }
}

/// Does the knob `name` have a say in this input?
fn depends(root: &Patch, path: &[NodeId], node: NodeId, input: usize, name: &str, budget: &mut u32) -> bool {
    if *budget == 0 {
        return false;
    }
    *budget -= 1;
    let Some((level, from)) = origin(root, path, node, input) else { return false };
    match patch_at(root, &level).and_then(|p| p.node(from.node)).map(|n| &n.kind) {
        Some(NodeKind::Prim(Prim::Param(s))) => s.name == name,
        Some(NodeKind::Prim(p)) => (0..p.arity()).any(|i| depends(root, &level, from.node, i, name, budget)),
        _ => false,
    }
}

/// Chips and envelopes rest at 0, a voice at middle C.
fn at_rest(root: &Patch, specs: &[ParamSpec], path: &[NodeId], node: NodeId, input: usize, knob: &dyn Fn(usize) -> f32, budget: &mut u32) -> f32 {
    if *budget == 0 {
        return f32::NAN;
    }
    *budget -= 1;
    let Some((level, from)) = origin(root, path, node, input) else {
        return match drive(root, specs, path, node, input) {
            Drive::Fixed(v) => v,
            _ => 0.0,
        };
    };
    let Some(NodeKind::Prim(p)) = patch_at(root, &level).and_then(|p| p.node(from.node)).map(|n| &n.kind) else { return 0.0 };
    match p {
        Prim::Const(v) => *v,
        Prim::Param(s) => specs.iter().position(|q| q.name == s.name).map_or(s.default, knob),
        Prim::VoiceNote => 60.0,
        Prim::VoiceVelocity => 0.8,
        Prim::Kernel(_) => 0.0,
        p => {
            let mut x = [0.0; 3];
            for (i, x) in x.iter_mut().enumerate().take(p.arity()) {
                *x = at_rest(root, specs, &level, from.node, i, knob, budget);
            }
            p.eval(x[0], x[1], x[2]).unwrap_or(0.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knobs_are_traced_through_the_hierarchy() {
        let d = Device::new(1, innards_devices::patch("eq").expect("eq"));
        let a = Anatomy::of(&d);
        let chip = a.sections[0].source.as_ref().and_then(|s| s.chip.clone()).expect("chip");
        assert_eq!(chip.kind, "eq8");
        assert_eq!(a.drive(&chip, "gain 3"), a.spec("gain 3").map(Drive::Knob));
        // Inside a sub-patch.
        let d = Device::new(1, innards_devices::patch("channel").expect("channel"));
        let a = Anatomy::of(&d);
        let chip = a.sections[0].source.as_ref().and_then(|s| s.chip.clone()).expect("chip");
        assert_eq!(a.drive(&chip, "low cut"), a.spec("low cut").map(Drive::Knob));
        assert!(matches!(a.drive(&chip, "q 1"), Some(Drive::Fixed(_))));
    }

    #[test]
    fn a_filter_moved_by_other_knobs_is_understood() {
        let a = Anatomy::of(&Device::new(1, innards_devices::patch("clavi").expect("clavi")));
        let s = a.sections.iter().find(|s| s.title == "Wah").expect("wah");
        let src = s.source.as_ref().expect("source");
        let chip = src.chip.as_ref().expect("chip");
        let names = |v: Vec<usize>| v.iter().map(|i| a.specs[*i].name.clone()).collect::<Vec<_>>();
        assert_eq!(names(a.behind(chip, "cutoff", &s.params)), ["wah position"]);
        assert_eq!(names(a.behind(chip, "resonance", &s.params)), ["wah peak"]);
        assert_eq!(a.output(src).as_deref(), Some("band"));
        let hz = |place: f32| a.at_rest(chip, "cutoff", &|i| if a.specs[i].name == "wah position" { place } else { a.specs[i].default });
        let (heel, toe) = (hz(0.0).expect("hz"), hz(1.0).expect("hz"));
        assert!((heel - 330.0).abs() < 2.0 && (toe - 2400.0).abs() < 10.0, "{heel} {toe}");
    }

    #[test]
    fn unnamed_sources_are_found() {
        let a = Anatomy::of(&Device::new(1, crate::fixture::synth()));
        let label = |s: &Section| {
            let s = s.source.as_ref()?;
            Some(patch_at(&a.patch, &s.path)?.node(s.node)?.label.clone())
        };
        let labels: Vec<_> = a.sections.iter().map(label).collect();
        let want = [Some("one"), Some("ladder"), Some("filter envelope"), Some("amp envelope"), None];
        assert_eq!(labels, want.map(|l| l.map(str::to_string)));
    }
}
