//! A small Rust DSL for building patches in code.
//!
//! The UI will eventually produce the same [`Patch`] structure; this is just
//! the quickest way to author stock devices until then.

use std::collections::HashSet;
use std::sync::Arc;

use crate::graph::{Edge, Node, NodeId, NodeKind, Patch, Port, hash_str};
use crate::prim::Prim;

const NAMED_BIT: u64 = 1 << 63;

/// A handle to one output port inside the patch being built.
#[derive(Copy, Clone, Debug)]
pub struct Sig {
    pub node: NodeId,
    pub port: usize,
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
        self.prim(
            Prim::Param {
                name: name.into(),
                default,
                min,
                max,
            },
            &[],
        )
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
    pub fn voice_sum(&mut self, x: Sig) -> Sig {
        self.prim(Prim::VoiceSum, &[x])
    }
}
