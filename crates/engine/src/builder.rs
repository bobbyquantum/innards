//! A small Rust DSL for building patches in code.
//!
//! The UI will eventually produce the same [`Patch`] structure; this is just
//! the quickest way to author stock devices until then.

use std::collections::HashSet;
use std::sync::Arc;

use crate::graph::{Edge, Meta, Node, NodeId, NodeKind, Patch, Port, Section, View, hash_str};
use crate::prim::{ParamSpec, Prim};
use innards_dsp::{Config, KernelSpec};

const NAMED_BIT: u64 = 1 << 63;

/// A handle to one output port inside the patch being built.
#[derive(Copy, Clone, Debug)]
pub struct Sig {
    pub node: NodeId,
    pub port: usize,
}

/// A placed native node; pick outputs by name.
#[derive(Clone, Debug)]
pub struct Chip {
    node: NodeId,
    what: String,
    outs: Vec<String>,
}

impl Chip {
    pub fn out(&self, name: &str) -> Sig {
        let port = self
            .outs
            .iter()
            .position(|n| n == name)
            .unwrap_or_else(|| panic!("`{}` has no output `{name}`; it has {:?}", self.what, self.outs));
        Sig { node: self.node, port }
    }
    /// The first output.
    pub fn first(&self) -> Sig {
        Sig { node: self.node, port: 0 }
    }
}

/// An open feedback loop; close it with [`PatchBuilder::close`].
#[must_use = "a feedback loop must be closed"]
pub struct Feedback {
    delay: NodeId,
}

pub struct PatchBuilder {
    patch: Patch,
    next: u64,
    used: HashSet<NodeId>,
}

impl PatchBuilder {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            patch: Patch {
                name: name.into(),
                ..Default::default()
            },
            next: 0,
            used: HashSet::new(),
        }
    }

    pub fn build(self) -> Arc<Patch> {
        Arc::new(self.patch)
    }

    fn auto_id(&mut self) -> NodeId {
        loop {
            let id = NodeId(self.next);
            self.next += 1;
            if !self.used.contains(&id) {
                return id;
            }
        }
    }

    /// IDs derived from a name are stable no matter what else is added to
    /// the patch — use them for anything holding state or a sub-device.
    fn named_id(&mut self, key: &str) -> NodeId {
        let id = NodeId(hash_str(key) | NAMED_BIT);
        assert!(
            !self.used.contains(&id),
            "duplicate node key `{key}` in patch `{}`",
            self.patch.name
        );
        id
    }

    fn add_node(&mut self, id: NodeId, label: String, kind: NodeKind) -> NodeId {
        self.used.insert(id);
        self.patch.nodes.push(Node {
            id,
            label,
            kind,
            pos: None,
            off: false,
        });
        id
    }

    fn connect(&mut self, from: Sig, to: NodeId, port: usize) {
        self.patch.edges.push(Edge {
            from: Port {
                node: from.node,
                port: from.port,
            },
            to: Port { node: to, port },
        });
    }

    // ---- boundary ------------------------------------------------------

    pub fn input(&mut self, name: &str) -> Sig {
        let idx = self.patch.inputs.len();
        self.patch.inputs.push(name.to_string());
        let id = self.named_id(&format!("in:{name}"));
        self.add_node(id, format!("in:{name}"), NodeKind::Input(idx));
        Sig { node: id, port: 0 }
    }

    pub fn output(&mut self, name: &str, sig: Sig) {
        let idx = self.patch.outputs.len();
        self.patch.outputs.push(name.to_string());
        let id = self.named_id(&format!("out:{name}"));
        self.add_node(id, format!("out:{name}"), NodeKind::Output(idx));
        self.connect(sig, id, 0);
    }

    // ---- nodes ---------------------------------------------------------

    pub fn prim(&mut self, prim: Prim, inputs: &[Sig]) -> Sig {
        assert!(
            inputs.len() <= prim.arity(),
            "{} takes {} inputs",
            prim.name(),
            prim.arity()
        );
        let id = self.auto_id();
        let label = format!("{}#{}", prim.name(), id.0);
        self.add_node(id, label, NodeKind::Prim(prim));
        for (i, s) in inputs.iter().enumerate() {
            self.connect(*s, id, i);
        }
        Sig { node: id, port: 0 }
    }

    /// Instantiate a sub-patch. `key` names the instance (stable identity).
    pub fn instance(&mut self, key: &str, patch: &Arc<Patch>, inputs: &[Sig]) -> Vec<Sig> {
        assert!(inputs.len() <= patch.inputs.len());
        let id = self.named_id(key);
        self.add_node(id, key.to_string(), NodeKind::Sub(patch.clone()));
        for (i, s) in inputs.iter().enumerate() {
            self.connect(*s, id, i);
        }
        (0..patch.outputs.len())
            .map(|port| Sig { node: id, port })
            .collect()
    }

    /// Instantiate a single-output sub-patch.
    pub fn instance1(&mut self, key: &str, patch: &Arc<Patch>, inputs: &[Sig]) -> Sig {
        self.instance(key, patch, inputs)[0]
    }

    /// Open a feedback loop: returns last sample's value of whatever you
    /// later pass to [`close`](Self::close).
    pub fn feedback(&mut self, key: &str) -> (Sig, Feedback) {
        let id = self.named_id(key);
        self.add_node(id, key.to_string(), NodeKind::Prim(Prim::Delay1));
        (Sig { node: id, port: 0 }, Feedback { delay: id })
    }

    pub fn close(&mut self, fb: Feedback, sig: Sig) {
        self.connect(sig, fb.delay, 0);
    }

    // ---- convenience ---------------------------------------------------

    pub fn konst(&mut self, v: f32) -> Sig {
        self.prim(Prim::Const(v), &[])
    }
    pub fn param(&mut self, name: &str, default: f32, min: f32, max: f32) -> Sig {
        self.knob(ParamSpec::new(name, default, min, max))
    }

    /// A front-panel control with full presentation details. Asking for the
    /// same name again returns the same node.
    pub fn knob(&mut self, spec: ParamSpec) -> Sig {
        let key = format!("param:{}", spec.name);
        let id = NodeId(hash_str(&key) | NAMED_BIT);
        if !self.used.contains(&id) {
            let label = spec.name.clone();
            self.add_node(id, label, NodeKind::Prim(Prim::Param(spec)));
        }
        Sig { node: id, port: 0 }
    }

    /// Add a named native node, wiring inputs by port name.
    ///
    /// ```ignore
    /// let k = b.kernel("tone", "svf", Config::default(), &[("in", x), ("cutoff", fc)]);
    /// let low = k.out("low");
    /// ```
    pub fn kernel(&mut self, key: &str, kind: &str, config: Config, inputs: &[(&str, Sig)]) -> Chip {
        let spec = KernelSpec { kind: kind.into(), config };
        assert!(spec.def().is_some(), "no kernel kind `{kind}`");
        self.chip(key, Prim::Kernel(spec), inputs)
    }

    /// Add a named circuit node, wiring ports by part label.
    pub fn circuit(
        &mut self,
        key: &str,
        circuit: &Arc<innards_circuit::Circuit>,
        oversample: u32,
        inputs: &[(&str, Sig)],
    ) -> Chip {
        let prim = Prim::Circuit { circuit: circuit.clone(), oversample };
        self.chip(key, prim, inputs)
    }

    fn chip(&mut self, key: &str, prim: Prim, inputs: &[(&str, Sig)]) -> Chip {
        let id = self.named_id(key);
        let (ins, outs) = (prim.input_names(), prim.output_names());
        let what = prim.name();
        self.add_node(id, key.to_string(), NodeKind::Prim(prim));
        for (name, sig) in inputs {
            let port = ins.iter().position(|n| n == name).unwrap_or_else(|| {
                panic!("`{what}` ({key}) has no input `{name}`; it has {ins:?}")
            });
            self.connect(*sig, id, port);
        }
        Chip { node: id, what, outs }
    }

    /// Set the category, blurb and hue.
    pub fn meta(&mut self, category: &str, blurb: &str, hue: f32) {
        let m: &mut Meta = &mut self.patch.meta;
        m.category = category.into();
        m.blurb = blurb.into();
        m.hue = hue;
    }

    /// Append a faceplate section.
    pub fn section(&mut self, title: &str, view: View, params: &[&str], source: Option<&str>) {
        self.patch.meta.sections.push(Section {
            title: title.into(),
            view,
            params: params.iter().map(|s| s.to_string()).collect(),
            source: source.map(String::from),
        });
    }

    /// Voice mode new instances start with.
    pub fn voice_mode(&mut self, mode: crate::voices::VoiceMode) {
        self.patch.meta.voice = Some(mode);
    }

    /// Name a node, so faceplates and people can find it.
    pub fn label(&mut self, sig: Sig, label: &str) -> Sig {
        if let Some(n) = self.patch.node_mut(sig.node) {
            n.label = label.into();
        }
        sig
    }

    pub fn sample_rate(&mut self) -> Sig {
        self.prim(Prim::SampleRate, &[])
    }
    pub fn voice_note(&mut self) -> Sig {
        self.prim(Prim::VoiceNote, &[])
    }
    pub fn voice_gate(&mut self) -> Sig {
        self.prim(Prim::VoiceGate, &[])
    }
    pub fn voice_velocity(&mut self) -> Sig {
        self.prim(Prim::VoiceVelocity, &[])
    }
    pub fn voice_trigger(&mut self) -> Sig {
        self.prim(Prim::VoiceTrigger, &[])
    }
    pub fn add(&mut self, a: Sig, b: Sig) -> Sig {
        self.prim(Prim::Add, &[a, b])
    }
    pub fn sub(&mut self, a: Sig, b: Sig) -> Sig {
        self.prim(Prim::Sub, &[a, b])
    }
    pub fn mul(&mut self, a: Sig, b: Sig) -> Sig {
        self.prim(Prim::Mul, &[a, b])
    }
    pub fn div(&mut self, a: Sig, b: Sig) -> Sig {
        self.prim(Prim::Div, &[a, b])
    }
    pub fn min(&mut self, a: Sig, b: Sig) -> Sig {
        self.prim(Prim::Min, &[a, b])
    }
    pub fn max(&mut self, a: Sig, b: Sig) -> Sig {
        self.prim(Prim::Max, &[a, b])
    }
    pub fn gt(&mut self, a: Sig, b: Sig) -> Sig {
        self.prim(Prim::Gt, &[a, b])
    }
    pub fn select(&mut self, cond: Sig, a: Sig, b: Sig) -> Sig {
        self.prim(Prim::Select, &[cond, a, b])
    }
    pub fn wrap(&mut self, x: Sig) -> Sig {
        self.prim(Prim::Wrap, &[x])
    }
    pub fn sin2pi(&mut self, x: Sig) -> Sig {
        self.prim(Prim::Sin2Pi, &[x])
    }
    pub fn tanh(&mut self, x: Sig) -> Sig {
        self.prim(Prim::Tanh, &[x])
    }
    pub fn exp2(&mut self, x: Sig) -> Sig {
        self.prim(Prim::Exp2, &[x])
    }
    pub fn abs(&mut self, x: Sig) -> Sig {
        self.prim(Prim::Abs, &[x])
    }
    pub fn floor(&mut self, x: Sig) -> Sig {
        self.prim(Prim::Floor, &[x])
    }
    pub fn sqrt(&mut self, x: Sig) -> Sig {
        self.prim(Prim::Sqrt, &[x])
    }
    pub fn log2(&mut self, x: Sig) -> Sig {
        self.prim(Prim::Log2, &[x])
    }
    /// a·(1−t) + b·t
    pub fn mix(&mut self, a: Sig, b: Sig, t: Sig) -> Sig {
        self.prim(Prim::Mix, &[a, b, t])
    }
    pub fn clamp(&mut self, x: Sig, lo: Sig, hi: Sig) -> Sig {
        self.prim(Prim::Clamp, &[x, lo, hi])
    }
    /// x + constant
    pub fn offset(&mut self, x: Sig, k: f32) -> Sig {
        let k = self.konst(k);
        self.add(x, k)
    }
    /// x · constant
    pub fn scale(&mut self, x: Sig, k: f32) -> Sig {
        let k = self.konst(k);
        self.mul(x, k)
    }
    /// Sum of several signals.
    pub fn sum(&mut self, xs: &[Sig]) -> Sig {
        let mut it = xs.iter().copied();
        let first = it.next().expect("sum of nothing");
        it.fold(first, |a, x| self.add(a, x))
    }
    pub fn tempo(&mut self) -> Sig {
        self.prim(Prim::Tempo, &[])
    }
    pub fn beat(&mut self) -> Sig {
        self.prim(Prim::Beat, &[])
    }
    pub fn mod_wheel(&mut self) -> Sig {
        self.prim(Prim::ModWheel, &[])
    }
    pub fn voice_random(&mut self) -> Sig {
        self.prim(Prim::VoiceRandom, &[])
    }
    pub fn voice_unison(&mut self) -> Sig {
        self.prim(Prim::VoiceUnison, &[])
    }
    pub fn voice_pressure(&mut self) -> Sig {
        self.prim(Prim::VoicePressure, &[])
    }
    pub fn voice_syllable(&mut self) -> Sig {
        self.prim(Prim::VoiceSyllable, &[])
    }
    /// Semitones a slide still has to go.
    pub fn voice_slide(&mut self) -> Sig {
        self.prim(Prim::VoiceSlide, &[])
    }
    pub fn voice_sum(&mut self, x: Sig) -> Sig {
        self.prim(Prim::VoiceSum, &[x])
    }
}
