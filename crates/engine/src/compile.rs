//! Patch → Program.
//!
//! 1. flatten the hierarchy
//! 2. drop anything that can't reach an output
//! 3. infer each node's domain (mono / poly)
//! 4. schedule: topological sort, with z⁻¹ as the only allowed cycle breaker
//! 5. fold constants (anything computable from constants alone)
//! 6. allocate registers and emit instructions

use std::collections::HashMap;

use crate::CompileError;
use crate::flatten::{FlatNode, flatten};
use crate::graph::Patch;
use crate::prim::Prim;
use crate::program::{Commit, Instr, Op, Operand, Program, StateEntry, VoiceRegs};

pub const MAX_VOICES: usize = 32;
pub const PARAM_CAPACITY: usize = 256;

#[derive(Clone, Debug)]
pub struct CompileOptions {
    pub sample_rate: f32,
    pub voices: usize,
}

/// What kind of signal a port carries, for display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// Doesn't reach an output.
    Unused,
    /// Folded to a constant at compile time.
    Const,
    Mono,
    Poly,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParamInfo {
    pub name: String,
    pub slot: u32,
    pub default: f32,
    pub min: f32,
    pub max: f32,
}

/// Facts about a compile that the editor shows.
#[derive(Clone, Debug, Default)]
pub struct CompileInfo {
    /// Keyed by (node key, output port) at every level of the hierarchy.
    pub signals: HashMap<(u64, usize), Signal>,
    pub params: Vec<ParamInfo>,
    pub instructions: usize,
    pub stateful: usize,
    pub primitives: usize,
    pub folded: usize,
}

/// Maps parameter names to stable slots in the shared [`crate::ParamBank`],
/// so a knob keeps its value across recompiles.
#[derive(Default, Debug)]
pub struct ParamRegistry {
    by_name: HashMap<String, u32>,
    /// Slots created since last drained, with their defaults.
    pub(crate) fresh: Vec<(u32, f32)>,
}

impl ParamRegistry {
    fn slot(&mut self, name: &str, default: f32) -> Result<u32, CompileError> {
        if let Some(&s) = self.by_name.get(name) {
            return Ok(s);
        }
        let s = self.by_name.len() as u32;
        if s as usize >= PARAM_CAPACITY {
            return Err(CompileError("too many parameters".into()));
        }
        self.by_name.insert(name.to_string(), s);
        self.fresh.push((s, default));
        Ok(s)
    }

    pub fn lookup(&self, name: &str) -> Option<u32> {
        self.by_name.get(name).copied()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.by_name.keys().map(|s| s.as_str())
    }
}

fn prim_op(p: &Prim) -> Option<Op> {
    Some(match p {
        Prim::Add => Op::Add,
        Prim::Sub => Op::Sub,
        Prim::Mul => Op::Mul,
        Prim::Div => Op::Div,
        Prim::Min => Op::Min,
        Prim::Max => Op::Max,
        Prim::Gt => Op::Gt,
        Prim::Select => Op::Select,
        Prim::Floor => Op::Floor,
        Prim::Wrap => Op::Wrap,
        Prim::Abs => Op::Abs,
        Prim::Sin2Pi => Op::Sin2Pi,
        Prim::Tanh => Op::Tanh,
        Prim::Exp2 => Op::Exp2,
        _ => return None,
    })
}

pub fn compile(
    top: &Patch,
    opts: &CompileOptions,
    params: &mut ParamRegistry,
) -> Result<Program, CompileError> {
    compile_with_info(top, opts, params).map(|(p, _)| p)
}

pub fn compile_with_info(
    top: &Patch,
    opts: &CompileOptions,
    params: &mut ParamRegistry,
) -> Result<(Program, CompileInfo), CompileError> {
    let v = opts.voices;
    if v == 0 || v > MAX_VOICES {
        return Err(CompileError(format!("voices must be 1..={MAX_VOICES}")));
    }
    let flat = flatten(top)?;
    if flat.outputs.is_empty() {
        return Err(CompileError("top-level patch has no outputs".into()));
    }
    let nodes = &flat.nodes;
    let n = nodes.len();

    // ---- liveness ------------------------------------------------------
    let mut live = vec![false; n];
    let mut stack: Vec<usize> = flat.outputs.iter().flatten().copied().collect();
    while let Some(i) = stack.pop() {
        if !live[i] {
            live[i] = true;
            stack.extend(nodes[i].inputs.iter().flatten().copied());
        }
    }
    let live_idx: Vec<usize> = (0..n).filter(|&i| live[i]).collect();

    // ---- domain inference ---------------------------------------------
    // poly if it's a voice source, or any input is poly — except VoiceSum,
    // which is always mono. Monotone, so iterate to a fixed point (needed
    // because of feedback loops through z⁻¹).
    let mut poly = vec![false; n];
    loop {
        let mut changed = false;
        for &i in &live_idx {
            let nd = &nodes[i];
            let p = nd.prim.is_poly_source()
                || (!matches!(nd.prim, Prim::VoiceSum)
                    && nd.inputs.iter().flatten().any(|&j| poly[j]));
            if p && !poly[i] {
                poly[i] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for (k, o) in flat.outputs.iter().enumerate() {
        if let Some(i) = o
            && poly[*i]
        {
            return Err(CompileError(format!(
                "output {k} is polyphonic (fed by {}); sum the voices with a voice.sum first",
                nodes[*i].path
            )));
        }
    }

    // ---- scheduling ----------------------------------------------------
    let is_delay = |i: usize| matches!(nodes[i].prim, Prim::Delay1);
    let deps = |i: usize| -> Vec<usize> {
        if is_delay(i) {
            vec![] // reads last sample's state: no same-sample dependency
        } else {
            nodes[i].inputs.iter().flatten().copied().collect()
        }
    };
    let mut indeg = vec![0usize; n];
    let mut users: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &i in &live_idx {
        for j in deps(i) {
            indeg[i] += 1;
            users[j].push(i);
        }
    }
    let mut ready: Vec<usize> = live_idx.iter().copied().filter(|&i| indeg[i] == 0).collect();
    ready.reverse();
    let mut order = Vec::with_capacity(live_idx.len());
    while let Some(i) = ready.pop() {
        order.push(i);
        for &u in users[i].iter().rev() {
            indeg[u] -= 1;
            if indeg[u] == 0 {
                ready.push(u);
            }
        }
    }
    if order.len() != live_idx.len() {
        let stuck: Vec<&str> = live_idx
            .iter()
            .filter(|&&i| indeg[i] > 0)
            .map(|&i| nodes[i].path.as_str())
            .take(8)
            .collect();
        return Err(CompileError(format!(
            "feedback loop without a z⁻¹ delay, involving: {}",
            stuck.join(", ")
        )));
    }

    // ---- constant folding ---------------------------------------------
    let mut folded: Vec<Option<f32>> = vec![None; n];
    for &i in &order {
        let nd = &nodes[i];
        folded[i] = match &nd.prim {
            Prim::Const(x) => Some(*x),
            Prim::SampleRate => Some(opts.sample_rate),
            p if p.eval(0.0, 0.0, 0.0).is_some() => {
                let mut vals = [0.0f32; 3];
                let mut ok = true;
                for (port, val) in vals.iter_mut().enumerate().take(p.arity()) {
                    *val = match nd.inputs[port] {
                        Some(j) => match folded[j] {
                            Some(x) => x,
                            None => {
                                ok = false;
                                break;
                            }
                        },
                        None => p.input_default(port),
                    };
                }
                if ok {
                    p.eval(vals[0], vals[1], vals[2])
                } else {
                    None
                }
            }
            _ => None,
        };
    }

    // ---- register allocation ------------------------------------------
    let mut regs: Vec<f32> = Vec::new();
    let alloc = |regs: &mut Vec<f32>, lanes: usize, init: f32| -> u32 {
        let base = regs.len() as u32;
        regs.extend(std::iter::repeat_n(init, lanes));
        base
    };
    let mut consts: HashMap<u32, u32> = HashMap::new();
    let mut konst = |regs: &mut Vec<f32>, val: f32| -> u32 {
        *consts
            .entry(val.to_bits())
            .or_insert_with(|| alloc(regs, 1, val))
    };

    let lanes_of = |i: usize| if poly[i] { v } else { 1 };
    let mut node_reg = vec![u32::MAX; n];
    let mut voice_regs = VoiceRegs::default();
    let mut param_bind = Vec::new();
    let mut param_info: Vec<ParamInfo> = Vec::new();
    for &i in &order {
        if let Some(x) = folded[i] {
            node_reg[i] = konst(&mut regs, x);
            continue;
        }
        node_reg[i] = match &nodes[i].prim {
            Prim::Param {
                name,
                default,
                min,
                max,
            } => {
                let slot = params.slot(name, *default)?;
                let r = alloc(&mut regs, 1, *default);
                param_bind.push((slot, r));
                if !param_info.iter().any(|p| p.slot == slot) {
                    param_info.push(ParamInfo {
                        name: name.clone(),
                        slot,
                        default: *default,
                        min: *min,
                        max: *max,
                    });
                }
                r
            }
            p @ (Prim::VoiceNote | Prim::VoiceGate | Prim::VoiceVelocity | Prim::VoiceTrigger) => {
                let slot = match p {
                    Prim::VoiceNote => &mut voice_regs.note,
                    Prim::VoiceGate => &mut voice_regs.gate,
                    Prim::VoiceVelocity => &mut voice_regs.velocity,
                    _ => &mut voice_regs.trigger,
                };
                *slot.get_or_insert_with(|| alloc(&mut regs, v, 0.0))
            }
            _ => alloc(&mut regs, lanes_of(i), 0.0),
        };
    }

    let operand = |regs: &mut Vec<f32>,
                   konst: &mut dyn FnMut(&mut Vec<f32>, f32) -> u32,
                   nd: &FlatNode,
                   port: usize|
     -> Operand {
        match nd.inputs.get(port).copied().flatten() {
            Some(j) => Operand {
                base: node_reg[j],
                stride: if poly[j] { 1 } else { 0 },
            },
            None => Operand {
                base: konst(regs, nd.prim.input_default(port)),
                stride: 0,
            },
        }
    };

    // ---- emit ----------------------------------------------------------
    let mut instrs = Vec::new();
    let mut listing = Vec::new();
    let mut commits = Vec::new();
    let mut state_layout = Vec::new();
    let mut state_len = 0u32;
    let dom = |i: usize| if poly[i] { "poly" } else { "mono" };

    // Delay reads first: they depend only on last sample.
    for &i in &order {
        if !is_delay(i) {
            continue;
        }
        let lanes = lanes_of(i) as u32;
        let base = state_len;
        state_len += lanes;
        state_layout.push(StateEntry {
            key: nodes[i].key,
            base,
            lanes,
        });
        let src = operand(&mut regs, &mut konst, &nodes[i], 0);
        instrs.push(Instr {
            op: Op::DelayRead { state: base },
            dst: node_reg[i],
            lanes,
            a: src,
            b: src,
            c: src,
        });
        listing.push(format!("{} {}", dom(i), nodes[i].path));
        commits.push(Commit {
            state: base,
            src,
            lanes,
        });
    }

    let mut folded_count = 0;
    for &i in &order {
        let nd = &nodes[i];
        if folded[i].is_some() {
            if prim_op(&nd.prim).is_some() || matches!(nd.prim, Prim::VoiceSum) {
                folded_count += 1;
            }
            continue;
        }
        let (op, lanes) = match &nd.prim {
            Prim::VoiceSum => {
                let src_poly = nd.inputs[0].is_some_and(|j| poly[j]);
                (
                    Op::VoiceSum {
                        lanes: if src_poly { v as u32 } else { 1 },
                    },
                    1,
                )
            }
            p => match prim_op(p) {
                Some(op) => (op, lanes_of(i) as u32),
                None => continue, // sources and delays: no per-sample instruction
            },
        };
        let a = operand(&mut regs, &mut konst, nd, 0);
        let b = operand(&mut regs, &mut konst, nd, 1);
        let c = operand(&mut regs, &mut konst, nd, 2);
        instrs.push(Instr {
            op,
            dst: node_reg[i],
            lanes,
            a,
            b,
            c,
        });
        listing.push(format!("{} {}", dom(i), nd.path));
    }

    let outputs = flat
        .outputs
        .iter()
        .map(|o| match o {
            Some(i) => node_reg[*i],
            None => konst(&mut regs, 0.0),
        })
        .collect();

    let signals = flat
        .sources
        .iter()
        .map(|(&k, &i)| {
            let s = if !live[i] {
                Signal::Unused
            } else if folded[i].is_some() {
                Signal::Const
            } else if poly[i] {
                Signal::Poly
            } else {
                Signal::Mono
            };
            (k, s)
        })
        .collect();
    param_info.sort_by_key(|p| p.slot);
    let info = CompileInfo {
        signals,
        params: param_info,
        instructions: instrs.len(),
        stateful: state_layout.len(),
        primitives: n,
        folded: folded_count,
    };

    let program = Program {
        generation: 0,
        voices: v,
        regs,
        state: vec![0.0; state_len as usize],
        instrs,
        commits,
        params: param_bind,
        voice_regs,
        outputs,
        state_layout,
        migrate_from: u64::MAX,
        migrate_map: Vec::new(),
        listing,
    };
    Ok((program, info))
}

/// Work out which state carries over from `old` to `new`.
pub fn migration_map(
    old: &[StateEntry],
    new: &[StateEntry],
) -> Vec<(u32, u32)> {
    let old_by_key: HashMap<u64, &StateEntry> = old.iter().map(|e| (e.key, e)).collect();
    let mut map = Vec::new();
    for ne in new {
        let Some(oe) = old_by_key.get(&ne.key) else {
            continue;
        };
        for l in 0..ne.lanes {
            // mono→poly: broadcast; poly→mono: keep voice 0; poly→poly: by lane
            let ol = if oe.lanes == 1 { 0 } else { l.min(oe.lanes - 1) };
            map.push((oe.base + ol, ne.base + l));
        }
    }
    map
}
