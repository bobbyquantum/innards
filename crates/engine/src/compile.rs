//! Patch → Program.
//!
//! 1. flatten the hierarchy
//! 2. drop anything that can't reach an output
//! 3. infer each node's domain (mono / poly)
//! 4. fold constants (anything computable from constants alone)
//! 5. find feedback loops (strongly connected components); everything else
//!    runs a block at a time
//! 6. allocate registers, emit steps, build kernels

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use innards_dsp::{BLOCK, KernelSpec, MAX_INPUTS, MAX_OUTPUTS, MakeCtx, SamplePool};

use crate::CompileError;
use crate::chip;
use crate::flatten::{Flat, FlatNode, FlatRef, flatten};
use crate::graph::Patch;
use crate::prim::{ParamSpec, Prim};
use crate::program::{
    GlobalRegs, KernelCall, KernelNode, Lanes, LoopBlock, LoopDelay, LoopKind, LoopOp, Op, Operand,
    ParamBind, Program, StateEntry, Step, VoiceRegs,
};

pub const MAX_VOICES: usize = 32;
pub const PARAM_CAPACITY: usize = 256;
/// Seconds between two repeats that a voice waits for.
const LONGEST_ECHO: f32 = 2.1;
/// The latest tap that can be drawn in a multitap.
const LATEST_TAP: f32 = 8.5;
/// Devices stop computing after this much silence, which must be longer than
/// any gap between echoes.
const DOZE: f32 = 5.0;

#[derive(Clone, Debug)]
pub struct CompileOptions {
    pub sample_rate: f32,
    /// Lanes for poly regions.
    pub voices: usize,
    pub samples: SamplePool,
}

impl CompileOptions {
    pub fn new(sample_rate: f32, voices: usize) -> Self {
        Self { sample_rate, voices, samples: SamplePool::default() }
    }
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
    pub slot: u32,
    pub spec: ParamSpec,
}

/// Where a signal can be observed while running.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tap {
    pub signal: Signal,
    /// Register, if the signal exists at run time.
    pub reg: Option<Operand>,
    /// Value, if constant.
    pub value: f32,
}

/// Facts about a compile that the editor shows.
#[derive(Clone, Debug, Default)]
pub struct CompileInfo {
    /// Keyed by (node key, output port) at every level of the hierarchy.
    pub signals: HashMap<(u64, usize), Tap>,
    pub params: Vec<ParamInfo>,
    /// Kernel and circuit nodes: node key → index.
    pub chips: HashMap<u64, u32>,
    pub instructions: usize,
    pub stateful: usize,
    pub primitives: usize,
    pub folded: usize,
    pub loops: usize,
    pub latency: usize,
    /// Seconds of silence after which nothing more comes by itself.
    pub doze: f32,
}

/// Maps parameter names to stable slots in the device's
/// [`crate::ParamBank`], so a knob keeps its value across recompiles.
#[derive(Default, Debug, Clone)]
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

    pub(crate) fn is_full(&self) -> bool {
        self.by_name.len() >= PARAM_CAPACITY
    }

    pub fn lookup(&self, name: &str) -> Option<u32> {
        self.by_name.get(name).copied()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.by_name.keys().map(|s| s.as_str())
    }
}

/// Chips already running in the previous program: key → (what, lanes).
/// Matching ones aren't rebuilt; the swap moves them over.
pub type Running = HashMap<u64, (Prim, usize)>;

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
        Prim::Mix => Op::Mix,
        Prim::Clamp => Op::Clamp,
        Prim::Floor => Op::Floor,
        Prim::Wrap => Op::Wrap,
        Prim::Abs => Op::Abs,
        Prim::Sqrt => Op::Sqrt,
        Prim::Sin2Pi => Op::Sin2Pi,
        Prim::Tanh => Op::Tanh,
        Prim::Exp2 => Op::Exp2,
        Prim::Log2 => Op::Log2,
        _ => return None,
    })
}

fn is_chip(p: &Prim) -> bool {
    matches!(p, Prim::Kernel(_) | Prim::Circuit { .. })
}

/// Compile without a previous program.
pub fn compile(
    top: &Patch,
    opts: &CompileOptions,
    params: &mut ParamRegistry,
) -> Result<Program, CompileError> {
    compile_with(top, opts, params, &Running::new()).map(|c| c.program)
}

pub struct Compiled {
    pub program: Program,
    pub info: CompileInfo,
    /// The chips of this program, for the next compile.
    pub running: Running,
}

pub fn compile_with(
    top: &Patch,
    opts: &CompileOptions,
    params: &mut ParamRegistry,
    running: &Running,
) -> Result<Compiled, CompileError> {
    let v = opts.voices;
    if v == 0 || v > MAX_VOICES {
        return Err(CompileError(format!("voices must be 1..={MAX_VOICES}")));
    }
    let flat = flatten(top)?;
    if flat.outputs.is_empty() {
        return Err(CompileError("the device has no outputs".into()));
    }
    for n in &flat.nodes {
        if n.inputs.len() > MAX_INPUTS || n.prim.num_outputs() > MAX_OUTPUTS {
            return Err(CompileError(format!("{}: too many ports", n.path)));
        }
    }
    let live = liveness(&flat);
    let poly = domains(&flat, &live)?;
    let folded = fold(&flat, &live, opts.sample_rate);
    let comps = components(&flat, &live, &folded)?;
    Emitter::new(&flat, &live, &poly, &folded, opts).run(comps, params, running)
}

fn liveness(flat: &Flat) -> Vec<bool> {
    let mut live = vec![false; flat.nodes.len()];
    let mut stack: Vec<usize> = flat.outputs.iter().flatten().map(|r| r.node).collect();
    while let Some(i) = stack.pop() {
        if !live[i] {
            live[i] = true;
            stack.extend(flat.nodes[i].inputs.iter().flatten().map(|r| r.node));
        }
    }
    live
}

/// Poly if it's a voice source or any input is poly, except `VoiceSum`.
/// Monotone, so iterate to a fixed point (feedback loops).
fn domains(flat: &Flat, live: &[bool]) -> Result<Vec<bool>, CompileError> {
    let nodes = &flat.nodes;
    let mut poly = vec![false; nodes.len()];
    loop {
        let mut changed = false;
        for (i, nd) in nodes.iter().enumerate().filter(|(i, _)| live[*i]) {
            let p = nd.prim.is_poly_source()
                || (!matches!(nd.prim, Prim::VoiceSum)
                    && nd.inputs.iter().flatten().any(|r| poly[r.node]));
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
        if let Some(r) = o
            && poly[r.node]
        {
            return Err(CompileError(format!(
                "output {k} is polyphonic (fed by {}); sum the voices with a voice.sum first",
                nodes[r.node].path
            )));
        }
    }
    Ok(poly)
}

/// Values of everything computable from constants alone.
fn fold(flat: &Flat, live: &[bool], sample_rate: f32) -> Vec<Option<f32>> {
    let n = flat.nodes.len();
    let mut out = vec![None; n];
    let mut done = vec![false; n];
    // Depth-first with an explicit stack; loops never fold because Delay1
    // doesn't evaluate.
    for root in (0..n).filter(|&i| live[i]) {
        let mut stack = vec![(root, false)];
        while let Some((i, ready)) = stack.pop() {
            if done[i] {
                continue;
            }
            let nd = &flat.nodes[i];
            let foldable = nd.prim.eval(0.0, 0.0, 0.0).is_some();
            if !ready && foldable {
                stack.push((i, true));
                done[i] = false;
                let pending: Vec<usize> =
                    nd.inputs.iter().flatten().map(|r| r.node).filter(|&j| !done[j]).collect();
                // An unfinished input already on the stack means a loop
                // without a delay; scheduling reports that.
                if stack.len() < 4 * n + 8 {
                    stack.extend(pending.into_iter().map(|j| (j, false)));
                }
                continue;
            }
            done[i] = true;
            out[i] = match &nd.prim {
                Prim::Const(x) => Some(*x),
                Prim::SampleRate => Some(sample_rate),
                p if foldable => {
                    let mut x = [0.0f32; 3];
                    let ok = nd.inputs.iter().enumerate().all(|(k, r)| {
                        let val = match r {
                            Some(r) => out[r.node],
                            None => Some(p.input_default(k)),
                        };
                        x[k] = val.unwrap_or(0.0);
                        val.is_some()
                    });
                    if ok { p.eval(x[0], x[1], x[2]) } else { None }
                }
                _ => None,
            };
        }
    }
    out
}

/// Strongly connected components in execution order (Tarjan, iterative).
/// Members of a component are ordered with delays' inputs ignored.
fn components(
    flat: &Flat,
    live: &[bool],
    folded: &[Option<f32>],
) -> Result<Vec<Vec<usize>>, CompileError> {
    let nodes = &flat.nodes;
    let n = nodes.len();
    let deps: Vec<Vec<usize>> = (0..n)
        .map(|i| {
            if !live[i] || folded[i].is_some() {
                return Vec::new();
            }
            nodes[i]
                .inputs
                .iter()
                .flatten()
                .map(|r| r.node)
                .filter(|&j| folded[j].is_none())
                .collect()
        })
        .collect();

    let (mut index, mut low) = (vec![usize::MAX; n], vec![0usize; n]);
    let mut on = vec![false; n];
    let (mut stack, mut next) = (Vec::new(), 0);
    let mut comps: Vec<Vec<usize>> = Vec::new();
    for root in (0..n).filter(|&i| live[i] && folded[i].is_none()) {
        if index[root] != usize::MAX {
            continue;
        }
        let mut work = vec![(root, 0usize)];
        while let Some(&mut (i, ref mut k)) = work.last_mut() {
            if *k == 0 {
                index[i] = next;
                low[i] = next;
                next += 1;
                stack.push(i);
                on[i] = true;
            }
            if let Some(&j) = deps[i].get(*k) {
                *k += 1;
                if index[j] == usize::MAX {
                    work.push((j, 0));
                } else if on[j] {
                    low[i] = low[i].min(index[j]);
                }
                continue;
            }
            work.pop();
            if let Some(&(p, _)) = work.last() {
                low[p] = low[p].min(low[i]);
            }
            if low[i] == index[i] {
                let mut c = Vec::new();
                while let Some(j) = stack.pop() {
                    on[j] = false;
                    c.push(j);
                    if j == i {
                        break;
                    }
                }
                comps.push(c);
            }
        }
    }

    // Order inside each loop; a cycle that avoids every z⁻¹ is an error.
    for c in &mut comps {
        let looped = c.len() > 1 || deps[c[0]].contains(&c[0]);
        if !looped {
            continue;
        }
        c.sort_unstable();
        let inside: HashSet<usize> = c.iter().copied().collect();
        let is_delay = |i: usize| matches!(nodes[i].prim, Prim::Delay1);
        let mut order: Vec<usize> = c.iter().copied().filter(|&i| is_delay(i)).collect();
        let mut placed: HashSet<usize> = order.iter().copied().collect();
        let mut rest: Vec<usize> = c.iter().copied().filter(|&i| !is_delay(i)).collect();
        while !rest.is_empty() {
            let before = rest.len();
            rest.retain(|&i| {
                let ready = deps[i].iter().all(|j| !inside.contains(j) || placed.contains(j));
                if ready {
                    placed.insert(i);
                    order.push(i);
                }
                !ready
            });
            if rest.len() == before {
                let who: Vec<&str> = rest.iter().map(|&i| nodes[i].path.as_str()).take(6).collect();
                return Err(CompileError(format!(
                    "feedback loop without a z⁻¹ delay, involving: {}",
                    who.join(", ")
                )));
            }
        }
        *c = order;
    }
    Ok(comps)
}

struct Emitter<'a> {
    flat: &'a Flat,
    live: &'a [bool],
    poly: &'a [bool],
    folded: &'a [Option<f32>],
    opts: &'a CompileOptions,
    nregs: u32,
    /// (register, value) for constant registers.
    inits: Vec<(u32, f32)>,
    consts: HashMap<u32, u32>,
    node_reg: Vec<u32>,
    steps: Vec<Step>,
    labels: Vec<String>,
    state_layout: Vec<StateEntry>,
    state_len: u32,
    chips: HashMap<u64, u32>,
    kernels: Vec<KernelNode>,
    running: Running,
    max_slots: u32,
    loops: usize,
}

impl<'a> Emitter<'a> {
    fn new(
        flat: &'a Flat,
        live: &'a [bool],
        poly: &'a [bool],
        folded: &'a [Option<f32>],
        opts: &'a CompileOptions,
    ) -> Self {
        Self {
            flat,
            live,
            poly,
            folded,
            opts,
            nregs: 0,
            inits: Vec::new(),
            consts: HashMap::new(),
            node_reg: vec![u32::MAX; flat.nodes.len()],
            steps: Vec::new(),
            labels: Vec::new(),
            state_layout: Vec::new(),
            state_len: 0,
            chips: HashMap::new(),
            kernels: Vec::new(),
            running: Running::new(),
            max_slots: 0,
            loops: 0,
        }
    }

    fn alloc(&mut self, n: usize) -> u32 {
        let r = self.nregs;
        self.nregs += n as u32;
        r
    }

    fn konst(&mut self, x: f32) -> u32 {
        if let Some(&r) = self.consts.get(&x.to_bits()) {
            return r;
        }
        let r = self.alloc(1);
        self.inits.push((r, x));
        self.consts.insert(x.to_bits(), r);
        r
    }

    fn lanes_of(&self, i: usize) -> usize {
        if self.poly[i] { self.opts.voices } else { 1 }
    }

    fn operand_of(&self, r: FlatRef) -> Operand {
        Operand {
            base: self.node_reg[r.node] + (r.port * self.lanes_of(r.node)) as u32,
            stride: self.poly[r.node] as u32,
        }
    }

    fn operand(&mut self, nd: &FlatNode, port: usize) -> Operand {
        match nd.inputs.get(port).copied().flatten() {
            Some(r) if self.folded[r.node].is_none() => self.operand_of(r),
            Some(r) => {
                let x = self.folded[r.node].unwrap_or(0.0);
                Operand { base: self.konst(x), stride: 0 }
            }
            None => Operand { base: self.konst(nd.prim.input_default(port)), stride: 0 },
        }
    }

    fn run(
        mut self,
        comps: Vec<Vec<usize>>,
        params: &mut ParamRegistry,
        running: &Running,
    ) -> Result<Compiled, CompileError> {
        let v = self.opts.voices;
        let flat = self.flat;
        let mut voice_regs = VoiceRegs::default();
        let mut globals = GlobalRegs::default();
        let mut binds: Vec<ParamBind> = Vec::new();
        let mut infos: Vec<ParamInfo> = Vec::new();

        // Sources and registers first, so loops can refer to anything.
        for i in comps.iter().flatten().copied() {
            let nd = &flat.nodes[i];
            self.node_reg[i] = match &nd.prim {
                Prim::Param(spec) => {
                    let slot = params.slot(&spec.name, spec.default)?;
                    match binds.iter().find(|b| b.slot == slot) {
                        Some(b) => b.reg,
                        None => {
                            let reg = self.alloc(1);
                            binds.push(ParamBind { slot, reg, stepped: spec.is_stepped(), last: f32::NAN });
                            infos.push(ParamInfo { slot, spec: spec.clone() });
                            reg
                        }
                    }
                }
                Prim::AudioIn(k) => {
                    let reg = self.alloc(1);
                    globals.audio.push((*k as u32, reg));
                    reg
                }
                Prim::Tempo => *globals.tempo.get_or_insert_with(|| self.alloc(1)),
                Prim::Beat => *globals.beat.get_or_insert_with(|| self.alloc(1)),
                Prim::Playing => *globals.playing.get_or_insert_with(|| self.alloc(1)),
                Prim::ModWheel => *globals.mod_wheel.get_or_insert_with(|| self.alloc(1)),
                Prim::VoiceNote => *voice_regs.note.get_or_insert_with(|| self.alloc(v)),
                Prim::VoiceGate => *voice_regs.gate.get_or_insert_with(|| self.alloc(v)),
                Prim::VoiceVelocity => *voice_regs.velocity.get_or_insert_with(|| self.alloc(v)),
                Prim::VoiceTrigger => *voice_regs.trigger.get_or_insert_with(|| self.alloc(v)),
                Prim::VoiceRandom => *voice_regs.random.get_or_insert_with(|| self.alloc(v)),
                Prim::VoiceUnison => *voice_regs.unison.get_or_insert_with(|| self.alloc(v)),
                Prim::VoicePressure => *voice_regs.pressure.get_or_insert_with(|| self.alloc(v)),
                Prim::VoiceSyllable => *voice_regs.syllable.get_or_insert_with(|| self.alloc(v)),
                Prim::VoiceSlide => *voice_regs.slide.get_or_insert_with(|| self.alloc(v)),
                p => {
                    let n = self.lanes_of(i) * p.num_outputs();
                    self.alloc(n)
                }
            };
            if is_chip(&nd.prim) {
                self.add_chip(i, running);
            }
        }

        for c in &comps {
            let i = c[0];
            let self_loop = flat.nodes[i].inputs.iter().flatten().any(|r| r.node == i);
            if c.len() > 1 || self_loop {
                self.emit_loop(c);
            } else {
                self.emit_block(i);
            }
            if self.labels.len() < self.steps.len() {
                let nd = &flat.nodes[i];
                let what = if c.len() > 1 { format!("loop of {}", c.len()) } else { kind_of(&nd.prim) };
                self.labels.push(format!("{} [{what}]", nd.path));
            }
        }

        let outputs: Vec<u32> = flat
            .outputs
            .iter()
            .map(|o| match o {
                Some(r) => match self.folded[r.node] {
                    Some(x) => self.konst(x),
                    None => self.operand_of(*r).base,
                },
                None => self.konst(0.0),
            })
            .collect();

        let latency = self.latency(&comps);
        let signals = flat.sources.iter().map(|(&k, &r)| (k, self.tap(r))).collect();
        let choke = choke_table(flat, self.live);
        let pause = self.pause();
        let doze = self.doze();
        infos.sort_by_key(|p| p.slot);

        let (steps, labels) = regroup(self.steps, self.labels, self.nregs as usize, v);
        let mut regs = vec![0.0f32; self.nregs as usize * BLOCK];
        for (r, x) in &self.inits {
            regs[*r as usize * BLOCK..(*r as usize + 1) * BLOCK].fill(*x);
        }
        let program = Program {
            generation: 0,
            voices: v,
            mode: Default::default(),
            flat: vec![true; self.nregs as usize],
            plain: false,
            regs,
            state: vec![0.0; self.state_len as usize],
            scratch: vec![0.0; self.max_slots as usize * MAX_VOICES],
            steps,
            kernels: self.kernels,
            params: binds,
            bank: Arc::default(),
            voice_regs,
            globals,
            outputs,
            state_layout: self.state_layout,
            latency,
            pause,
            doze,
            choke,
            lanes: Lanes::default(),
            probing: false,
            labels,
            costs: None,
            migrate_from: u64::MAX,
            migrate_map: Vec::new(),
            migrate_kernels: Vec::new(),
            adopt_kernels: Vec::new(),
        };
        program.validate().map_err(|e| CompileError(format!("internal compiler error: {e}")))?;
        let info = CompileInfo {
            signals,
            params: infos,
            chips: self.chips,
            instructions: program.num_instructions(),
            stateful: program.state_layout.len() + program.kernels.len(),
            primitives: flat.nodes.len(),
            folded: (0..flat.nodes.len())
                .filter(|&i| self.live[i] && self.folded[i].is_some())
                .filter(|&i| prim_op(&flat.nodes[i].prim).is_some())
                .count(),
            loops: self.loops,
            latency,
            doze,
        };
        Ok(Compiled { program, info, running: self.running })
    }

    /// The longest silence, in seconds, after which something may still come
    /// out of a voice: the time between two echoes.
    fn pause(&self) -> f32 {
        let flat = self.flat;
        let tempo = |from: usize| {
            let (mut seen, mut todo) = (HashSet::new(), vec![from]);
            while let Some(i) = todo.pop() {
                if matches!(flat.nodes[i].prim, Prim::Tempo) {
                    return true;
                }
                if seen.insert(i) {
                    todo.extend(flat.nodes[i].inputs.iter().flatten().map(|r| r.node));
                }
            }
            false
        };
        let waits = |i: usize| {
            let Prim::Kernel(k) = &flat.nodes[i].prim else { return 0.0 };
            match k.kind.as_str() {
                "echo" => LONGEST_ECHO,
                "multitap" => LATEST_TAP,
                "looper" => f32::INFINITY,
                "delay" => match flat.nodes[i].inputs.get(1).copied().flatten() {
                    None => flat.nodes[i].prim.input_default(1),
                    Some(r) => match (self.folded[r.node], &flat.nodes[r.node].prim) {
                        (Some(t), _) => t.clamp(0.0, 4.0),
                        (_, Prim::Param(s)) => s.max.clamp(0.0, LONGEST_ECHO),
                        // Worked out from something else: short, as a rule,
                        // unless it keeps time with the song.
                        _ if tempo(r.node) => LONGEST_ECHO,
                        _ => 0.0,
                    },
                },
                _ => 0.0,
            }
        };
        (0..flat.nodes.len()).filter(|&i| self.live[i] && self.poly[i]).map(waits).fold(0.0, f32::max)
    }

    /// How long the whole device has to be silent before it can stop: a loop
    /// comes round again however long it is, and recording one goes on
    /// through rests.
    fn doze(&self) -> f32 {
        let live = self.flat.nodes.iter().zip(self.live).filter(|(_, live)| **live);
        live.fold(DOZE, |doze, (n, _)| match &n.prim {
            Prim::Kernel(k) if k.kind == "looper" => f32::INFINITY,
            Prim::Kernel(k) if k.kind == "multitap" => doze.max(LATEST_TAP + 0.5),
            _ => doze,
        })
    }

    fn tap(&self, r: FlatRef) -> Tap {
        let i = r.node;
        if !self.live[i] {
            return Tap { signal: Signal::Unused, reg: None, value: 0.0 };
        }
        if let Some(x) = self.folded[i] {
            return Tap { signal: Signal::Const, reg: None, value: x };
        }
        Tap {
            signal: if self.poly[i] { Signal::Poly } else { Signal::Mono },
            reg: Some(self.operand_of(r)),
            value: 0.0,
        }
    }

    /// Build (or plan to take over) the native instances of a chip node.
    fn add_chip(&mut self, i: usize, running: &Running) {
        let nd = &self.flat.nodes[i];
        let lanes = self.lanes_of(i);
        let kept = match running.get(&nd.key) {
            Some((p, n)) if *p == nd.prim => *n,
            _ => 0,
        };
        let built = (0..lanes)
            .map(|lane| {
                if lane < kept {
                    return None;
                }
                let ctx = MakeCtx {
                    sample_rate: self.opts.sample_rate,
                    lane,
                    seed: nd.key,
                    samples: &self.opts.samples,
                };
                Some(chip::make(&nd.prim, &ctx))
            })
            .collect();
        self.chips.insert(nd.key, self.kernels.len() as u32);
        self.running.insert(nd.key, (nd.prim.clone(), lanes));
        self.kernels.push(KernelNode { key: nd.key, lanes: built });
    }

    fn emit_block(&mut self, i: usize) {
        let flat = self.flat;
        let nd = &flat.nodes[i];
        let poly = self.poly[i];
        let dst = self.node_reg[i];
        let step = match &nd.prim {
            Prim::Delay1 => {
                let src = self.operand(nd, 0);
                let state = self.add_state(i);
                Step::Delay { state, poly, dst, src }
            }
            Prim::VoiceSum => {
                let src = self.operand(nd, 0);
                if src.stride == 1 {
                    Step::Sum { dst, src }
                } else {
                    // Sum of a mono signal is itself.
                    let zero = Operand { base: self.konst(0.0), stride: 0 };
                    Step::Op { op: Op::Add, poly: false, dst, a: src, b: zero, c: zero }
                }
            }
            p if is_chip(p) => {
                let ins = (0..p.arity()).map(|k| self.operand(nd, k)).collect();
                Step::Kernels(vec![KernelCall {
                    node: self.chips[&nd.key],
                    poly,
                    ins,
                    outs: dst,
                    nouts: p.num_outputs() as u32,
                    lanes: self.lanes_of(i) as u32,
                }])
            }
            p => {
                let Some(op) = prim_op(p) else { return };
                let [a, b, c] = [0, 1, 2].map(|k| self.operand(nd, k));
                Step::Op { op, poly, dst, a, b, c }
            }
        };
        self.steps.push(step);
    }

    fn add_state(&mut self, i: usize) -> u32 {
        let lanes = self.lanes_of(i) as u32;
        let base = self.state_len;
        self.state_len += lanes;
        self.state_layout.push(StateEntry { key: self.flat.nodes[i].key, base, lanes });
        base
    }

    fn emit_loop(&mut self, members: &[usize]) {
        let flat = self.flat;
        self.loops += 1;
        let any_poly = members.iter().any(|&i| self.poly[i]);
        let all_poly = members.iter().all(|&i| self.poly[i]);
        let kind = match (any_poly, all_poly) {
            (false, _) => LoopKind::Mono,
            (_, true) => LoopKind::Poly,
            _ => LoopKind::Mixed,
        };
        let mut b = LoopBlock {
            kind,
            slots: 0,
            consts: Vec::new(),
            loads: Vec::new(),
            delays: Vec::new(),
            ops: Vec::new(),
            stores: Vec::new(),
            views: Vec::new(),
            chained: false,
        };
        let mut slot_of: HashMap<usize, u32> = HashMap::new();
        for &i in members {
            slot_of.insert(i, b.slots);
            b.slots += flat.nodes[i].prim.num_outputs() as u32;
        }
        let mut externals: HashMap<FlatRef, u32> = HashMap::new();
        let mut const_slots: HashMap<u32, u32> = HashMap::new();
        let mut inputs: HashMap<usize, Vec<u32>> = HashMap::new();
        for &i in members {
            let nd = &flat.nodes[i];
            let want = nd.prim.arity().max(3); // plain ops always read 3 slots
            let slots = (0..want)
                .map(|k| {
                    let konst = match nd.inputs.get(k).copied().flatten() {
                        Some(r) => match slot_of.get(&r.node) {
                            Some(s) => return *s + r.port as u32,
                            None => match self.folded[r.node] {
                                Some(x) => x,
                                None => {
                                    return *externals.entry(r).or_insert_with(|| {
                                        let s = b.slots;
                                        b.slots += 1;
                                        b.loads.push((s, self.operand_of(r)));
                                        s
                                    });
                                }
                            },
                        },
                        None => nd.prim.input_default(k),
                    };
                    *const_slots.entry(konst.to_bits()).or_insert_with(|| {
                        let s = b.slots;
                        b.slots += 1;
                        b.consts.push((s, konst));
                        s
                    })
                })
                .collect();
            inputs.insert(i, slots);
        }
        let delay_outs: HashSet<u32> = members
            .iter()
            .filter(|&&i| matches!(flat.nodes[i].prim, Prim::Delay1))
            .map(|i| slot_of[i])
            .collect();
        let of_voices = |r: &Option<FlatRef>| r.is_some_and(|r| self.poly[r.node] && self.folded[r.node].is_none());
        for &i in members {
            let nd = &flat.nodes[i];
            let (dst, ins) = (slot_of[&i], &inputs[&i]);
            match &nd.prim {
                Prim::Delay1 => {
                    let state = self.add_state(i);
                    let tmp = b.slots;
                    b.slots += 1;
                    b.chained |= delay_outs.contains(&ins[0]);
                    b.delays.push(LoopDelay { out: dst, input: ins[0], tmp, state, poly: self.poly[i] });
                }
                Prim::VoiceSum if !of_voices(&nd.inputs[0]) => {
                    // Sum of a mono signal is itself.
                    b.ops.push(LoopOp::Op { op: Op::Add, dst, a: ins[0], b: ins[1], c: ins[2] });
                }
                Prim::VoiceSum => b.ops.push(LoopOp::Sum { dst, src: ins[0] }),
                p if is_chip(p) => b.ops.push(LoopOp::Kernel {
                    node: self.chips[&nd.key],
                    poly: self.poly[i],
                    ins: ins[..p.arity()].to_vec(),
                    dst,
                    nouts: p.num_outputs() as u32,
                }),
                p => {
                    if let Some(op) = prim_op(p) {
                        b.ops.push(LoopOp::Op { op, dst, a: ins[0], b: ins[1], c: ins[2] });
                    }
                }
            }
        }
        let inside: HashSet<usize> = members.iter().copied().collect();
        let mut wanted: HashSet<FlatRef> = flat.outputs.iter().flatten().copied().collect();
        for (i, nd) in flat.nodes.iter().enumerate() {
            if self.live[i] && !inside.contains(&i) {
                wanted.extend(nd.inputs.iter().flatten().copied());
            }
        }
        for &i in members {
            for port in 0..flat.nodes[i].prim.num_outputs() {
                let r = FlatRef { node: i, port };
                let store = (slot_of[&i] + port as u32, self.operand_of(r));
                if wanted.contains(&r) { b.stores.push(store) } else { b.views.push(store) }
            }
        }
        self.max_slots = self.max_slots.max(b.slots);
        self.steps.push(Step::Loop(b));
    }

    /// Longest latency path from any source to an output.
    fn latency(&self, comps: &[Vec<usize>]) -> usize {
        let mut at = vec![0usize; self.flat.nodes.len()];
        for c in comps {
            for &i in c {
                let nd = &self.flat.nodes[i];
                let from = nd.inputs.iter().flatten().map(|r| at[r.node]).max().unwrap_or(0);
                let own = self
                    .chips
                    .get(&nd.key)
                    .map_or(0, |_| chip::latency(&nd.prim, self.opts));
                at[i] = from + own;
            }
        }
        self.flat.outputs.iter().flatten().map(|r| at[r.node]).max().unwrap_or(0)
    }
}

/// Reorder steps, never past one that they depend on, so that kernels of one
/// kind which can run side by side meet in one step.
fn regroup(steps: Vec<Step>, labels: Vec<String>, nregs: usize, voices: usize) -> (Vec<Step>, Vec<String>) {
    let width = |o: &Operand| if o.stride == 0 { 1 } else { voices };
    // First register and how many.
    let span = |dst: u32, poly: bool| (dst as usize, if poly { voices } else { 1 });
    let (mut writer, mut needs) = (vec![usize::MAX; nregs], Vec::new());
    for (i, s) in steps.iter().enumerate() {
        let (ins, outs): (Vec<Operand>, Vec<(usize, usize)>) = match s {
            Step::Op { poly, dst, a, b, c, .. } => (vec![*a, *b, *c], vec![span(*dst, *poly)]),
            Step::Sum { dst, src } => (vec![*src], vec![span(*dst, false)]),
            Step::Delay { poly, dst, src, .. } => (vec![*src], vec![span(*dst, *poly)]),
            Step::Kernels(calls) => (
                calls.iter().flat_map(|k| k.ins.iter().copied()).collect(),
                calls.iter().map(|k| (k.outs as usize, (k.nouts * k.lanes) as usize)).collect(),
            ),
            Step::Loop(l) => (
                l.loads.iter().map(|x| x.1).collect(),
                l.stores.iter().map(|(_, o)| (o.base as usize, width(o))).collect(),
            ),
        };
        // Steps arrive in running order, so all writers are known by now.
        let mut from: Vec<usize> = ins.iter().map(|o| writer[o.base as usize]).filter(|w| *w != usize::MAX).collect();
        from.sort_unstable();
        from.dedup();
        needs.push(from);
        outs.into_iter().for_each(|(from, n)| writer[from..from + n].fill(i));
    }

    let kind = |l: &str| l.rsplit(" [").next().unwrap_or(l).to_string();
    let mut left: Vec<usize> = (0..steps.len()).collect();
    let mut done = vec![false; steps.len()];
    let mut steps: Vec<Option<Step>> = steps.into_iter().map(Some).collect();
    let (mut out, mut names) = (Vec::new(), Vec::new());
    while !left.is_empty() {
        // Everything else first, until only kernels are ready to go.
        let mut kinds: Vec<(String, Vec<usize>)> = Vec::new();
        let before = out.len();
        for &i in &left {
            if !needs[i].iter().all(|j| done[*j]) {
                continue;
            }
            if matches!(steps[i], Some(Step::Kernels(_))) {
                let k = kind(&labels[i]);
                match kinds.iter_mut().find(|x| x.0 == k) {
                    Some(x) => x.1.push(i),
                    None => kinds.push((k, vec![i])),
                }
            } else {
                out.extend(steps[i].take());
                names.push(labels[i].clone());
                done[i] = true;
            }
        }
        if out.len() == before {
            // A stable choice: the biggest group, the earliest of equals.
            let most = kinds.iter().map(|k| k.1.len()).max().unwrap_or(0);
            let Some((_, group)) = kinds.into_iter().find(|k| k.1.len() == most) else { break };
            let mut calls = Vec::new();
            for &i in &group {
                if let Some(Step::Kernels(c)) = steps[i].take() {
                    calls.extend(c);
                }
                done[i] = true;
            }
            let more = if group.len() > 1 { format!("+{} ", group.len() - 1) } else { String::new() };
            names.push(format!("{more}{}", labels[group[0]]));
            out.push(Step::Kernels(calls));
        }
        left.retain(|i| !done[*i]);
    }
    (out, names)
}

/// Short name of what a node does, for profiles.
fn kind_of(p: &Prim) -> String {
    match p {
        Prim::Kernel(k) => k.kind.clone(),
        Prim::Circuit { .. } => "circuit".into(),
        p => format!("{p:?}").to_lowercase(),
    }
}

/// Choke groups come from the zones of sampler kernels.
fn choke_table(flat: &Flat, live: &[bool]) -> Option<Box<[u8; 128]>> {
    let mut t = [0u8; 128];
    for (nd, _) in flat.nodes.iter().zip(live).filter(|(_, l)| **l) {
        if let Prim::Kernel(KernelSpec { config, .. }) = &nd.prim {
            for z in config.zones.iter().filter(|z| z.choke != 0) {
                for k in z.lo..=z.hi.min(127) {
                    t[k as usize] = z.choke;
                }
            }
        }
    }
    t.iter().any(|g| *g != 0).then(|| Box::new(t))
}

/// Work out which delay state carries over from `old` to `new`.
pub fn migration_map(old: &[StateEntry], new: &[StateEntry]) -> Vec<(u32, u32)> {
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
