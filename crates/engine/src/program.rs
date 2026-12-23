//! The compiled, runnable form of a patch.
//!
//! A register holds one [`BLOCK`] of samples. Mono values use one register,
//! poly values one per voice lane, contiguously. Work is a list of
//! [`Step`]s: whole-block operations wherever the graph allows, and
//! [`LoopBlock`]s, run sample by sample, for the parts inside feedback
//! loops. Poly loops pack the sounding voices into SIMD-friendly groups.
//!
//! Only lanes marked active are computed. Everything is preallocated:
//! [`Program::run`] never allocates.

use std::ops::Range;

use innards_dsp::math;
use innards_dsp::{BLOCK, Kernel, MAX_INPUTS, MAX_OUTPUTS};

use crate::compile::MAX_VOICES;
use crate::engine::ParamBank;
use crate::prim::div;

/// Register `base + stride · lane`; stride 0 broadcasts a mono value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Operand {
    pub base: u32,
    pub stride: u32,
}

/// Stateless arithmetic. Unused operands point at a zero register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
    Gt,
    Select,
    Mix,
    Clamp,
    Floor,
    Wrap,
    Abs,
    Sqrt,
    Sin2Pi,
    Tanh,
    Exp2,
    Log2,
}

/// Expands `$go!(function)` for the operation, so each arm gets its own
/// monomorphic, vectorisable loop.
macro_rules! for_op {
    ($op:expr, $go:ident) => {
        match $op {
            Op::Add => $go!(|x: f32, y: f32, _z: f32| x + y),
            Op::Sub => $go!(|x: f32, y: f32, _z: f32| x - y),
            Op::Mul => $go!(|x: f32, y: f32, _z: f32| x * y),
            Op::Div => $go!(|x: f32, y: f32, _z: f32| div(x, y)),
            Op::Min => $go!(|x: f32, y: f32, _z: f32| x.min(y)),
            Op::Max => $go!(|x: f32, y: f32, _z: f32| x.max(y)),
            Op::Gt => $go!(|x: f32, y: f32, _z: f32| (x > y) as u8 as f32),
            Op::Select => $go!(|x: f32, y: f32, z: f32| if x > 0.5 { y } else { z }),
            Op::Mix => $go!(|x: f32, y: f32, z: f32| x + (y - x) * z),
            Op::Clamp => $go!(|x: f32, y: f32, z: f32| x.max(y).min(z)),
            Op::Floor => $go!(|x: f32, _y: f32, _z: f32| x.floor()),
            Op::Wrap => $go!(|x: f32, _y: f32, _z: f32| x - x.floor()),
            Op::Abs => $go!(|x: f32, _y: f32, _z: f32| x.abs()),
            Op::Sqrt => $go!(|x: f32, _y: f32, _z: f32| x.max(0.0).sqrt()),
            Op::Sin2Pi => $go!(|x: f32, _y: f32, _z: f32| math::sin2pi(x)),
            Op::Tanh => $go!(|x: f32, _y: f32, _z: f32| math::tanh(x)),
            Op::Exp2 => $go!(|x: f32, _y: f32, _z: f32| math::exp2(x)),
            Op::Log2 => $go!(|x: f32, _y: f32, _z: f32| math::log2(x)),
        }
    };
}

#[derive(Clone, Debug)]
pub enum Step {
    Op {
        op: Op,
        poly: bool,
        dst: u32,
        a: Operand,
        b: Operand,
        c: Operand,
    },
    /// Sum the active lanes of `src` into `dst`.
    Sum { dst: u32, src: Operand },
    /// z⁻¹ that isn't part of a loop: a one-sample shift.
    Delay {
        state: u32,
        poly: bool,
        dst: u32,
        src: Operand,
    },
    Kernel(KernelCall),
    Loop(LoopBlock),
}

#[derive(Clone, Debug)]
pub struct KernelCall {
    /// Index into the program's kernel nodes.
    pub node: u32,
    pub poly: bool,
    pub ins: Vec<Operand>,
    /// Output `p` of lane `l` is register `outs + p·lanes + l`.
    pub outs: u32,
    pub nouts: u32,
    pub lanes: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopKind {
    Mono,
    Poly,
    /// Voices summed inside the loop (feedback around the whole synth).
    Mixed,
}

/// A feedback loop, run one sample at a time over a small set of slots.
#[derive(Clone, Debug)]
pub struct LoopBlock {
    pub kind: LoopKind,
    pub slots: u32,
    pub consts: Vec<(u32, f32)>,
    /// Registers read every sample.
    pub loads: Vec<(u32, Operand)>,
    pub delays: Vec<LoopDelay>,
    pub ops: Vec<LoopOp>,
    /// Slots other parts of the program need, written back every sample.
    pub stores: Vec<(u32, Operand)>,
    /// The other slots, written back only while someone is looking.
    pub views: Vec<(u32, Operand)>,
    /// Some delay feeds straight from another delay's output, so commits
    /// need a temporary copy.
    pub chained: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct LoopDelay {
    pub out: u32,
    pub input: u32,
    pub tmp: u32,
    pub state: u32,
    pub poly: bool,
}

#[derive(Clone, Debug)]
pub enum LoopOp {
    Op {
        op: Op,
        dst: u32,
        a: u32,
        b: u32,
        c: u32,
    },
    Sum {
        dst: u32,
        src: u32,
    },
    Kernel {
        node: u32,
        poly: bool,
        ins: Vec<u32>,
        dst: u32,
        nouts: u32,
    },
}

/// Where a delay's memory lives, keyed by its stable path key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateEntry {
    pub key: u64,
    pub base: u32,
    pub lanes: u32,
}

/// Registers the voice allocator writes.
#[derive(Clone, Copy, Debug, Default)]
pub struct VoiceRegs {
    pub note: Option<u32>,
    pub gate: Option<u32>,
    pub velocity: Option<u32>,
    pub trigger: Option<u32>,
    pub random: Option<u32>,
    pub unison: Option<u32>,
    pub pressure: Option<u32>,
    pub syllable: Option<u32>,
}

/// Registers the engine fills with global signals.
#[derive(Clone, Debug, Default)]
pub struct GlobalRegs {
    pub tempo: Option<u32>,
    pub beat: Option<u32>,
    pub playing: Option<u32>,
    pub mod_wheel: Option<u32>,
    /// (input index, register)
    pub audio: Vec<(u32, u32)>,
}

/// Where a program's time goes, for profiling tools. The clock counts
/// whatever the tool likes (instructions, cycles, nanoseconds).
pub struct Costs {
    pub clock: fn() -> u64,
    /// Spent in each step so far, the clock's own cost included.
    pub steps: Vec<u64>,
    /// How often each step ran.
    pub runs: u64,
    /// Voices computed, summed over all runs.
    pub voices: u64,
}

pub struct KernelNode {
    pub key: u64,
    /// One instance per lane. `None` only until migration fills it in.
    pub lanes: Vec<Option<Box<dyn Kernel>>>,
}

#[derive(Clone, Copy, Debug)]
pub struct ParamBind {
    pub slot: u32,
    pub reg: u32,
    pub stepped: bool,
    /// Value at the end of the last block; NaN = never loaded.
    pub last: f32,
}

/// Which lanes to compute, and how loud.
#[derive(Clone, Debug)]
pub struct Lanes {
    pub count: usize,
    pub list: [u8; MAX_VOICES],
    /// Per-lane output gain at the start and end of the block (choke fades).
    pub fade: [(f32, f32); MAX_VOICES],
    /// Peak of what each lane sent into voice sums this block.
    pub peak: [f32; MAX_VOICES],
}

impl Default for Lanes {
    fn default() -> Self {
        Self {
            count: 0,
            list: [0; MAX_VOICES],
            fade: [(1.0, 1.0); MAX_VOICES],
            peak: [0.0; MAX_VOICES],
        }
    }
}

pub struct Program {
    pub(crate) generation: u64,
    pub(crate) voices: usize,
    pub(crate) regs: Vec<f32>,
    pub(crate) state: Vec<f32>,
    pub(crate) scratch: Vec<f32>,
    pub(crate) steps: Vec<Step>,
    pub(crate) kernels: Vec<KernelNode>,
    pub(crate) params: Vec<ParamBind>,
    pub(crate) voice_regs: VoiceRegs,
    pub(crate) globals: GlobalRegs,
    pub(crate) outputs: Vec<u32>,
    pub(crate) state_layout: Vec<StateEntry>,
    pub(crate) latency: usize,
    /// Choke group per key; 0 = none.
    pub(crate) choke: Option<Box<[u8; 128]>>,
    pub(crate) lanes: Lanes,
    pub(crate) probing: bool,
    /// What each step computes: path and kind of the node.
    pub(crate) labels: Vec<String>,
    pub(crate) costs: Option<Box<Costs>>,
    /// Copies applied when swapping in over generation `migrate_from`.
    pub(crate) migrate_from: u64,
    pub(crate) migrate_map: Vec<(u32, u32)>,
    pub(crate) migrate_kernels: Vec<(u32, u32)>,
    /// Edited chips: the new one may take over state from the old.
    pub(crate) adopt_kernels: Vec<(u32, u32)>,
}

impl std::fmt::Debug for Program {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Program")
            .field("voices", &self.voices)
            .field("steps", &self.steps)
            .finish_non_exhaustive()
    }
}

#[inline(always)]
fn at(o: Operand, lane: usize) -> usize {
    (o.base as usize + o.stride as usize * lane) * BLOCK
}

/// Disjoint views into the register file.
///
/// The compiler gives every value its own registers (single assignment), so
/// a step's destination never overlaps its sources, and all registers lie
/// inside the file. Both are checked by `Program::validate` at build time.
struct Regs(*mut f32);

impl Regs {
    #[inline(always)]
    unsafe fn read<'a>(&self, start: usize, n: usize) -> &'a [f32] {
        unsafe { std::slice::from_raw_parts(self.0.add(start), n) }
    }
    #[inline(always)]
    unsafe fn write<'a>(&self, start: usize, n: usize) -> &'a mut [f32] {
        unsafe { std::slice::from_raw_parts_mut(self.0.add(start), n) }
    }
}

impl Program {
    pub fn voices(&self) -> usize {
        self.voices
    }
    pub fn num_outputs(&self) -> usize {
        self.outputs.len()
    }
    /// Operations per sample, counting the ones inside loops.
    pub fn num_instructions(&self) -> usize {
        self.steps
            .iter()
            .map(|s| match s {
                Step::Loop(l) => l.ops.len() + l.delays.len(),
                _ => 1,
            })
            .sum()
    }
    pub fn state_layout(&self) -> &[StateEntry] {
        &self.state_layout
    }
    pub fn state(&self) -> &[f32] {
        &self.state
    }
    pub fn latency(&self) -> usize {
        self.latency
    }

    /// Output `i` of the last block.
    #[inline]
    pub fn output(&self, i: usize) -> &[f32] {
        let r = self.outputs[i] as usize * BLOCK;
        &self.regs[r..r + BLOCK]
    }

    pub(crate) fn reg_mut(&mut self, reg: u32) -> &mut [f32] {
        let r = reg as usize * BLOCK;
        &mut self.regs[r..r + BLOCK]
    }
    pub(crate) fn reg(&self, reg: u32) -> &[f32] {
        let r = reg as usize * BLOCK;
        &self.regs[r..r + BLOCK]
    }

    /// Bring parameter registers up to date, gliding continuous ones.
    pub(crate) fn load_params(&mut self, bank: &ParamBank, auto: &[f32], n: usize, glide: f32) {
        for p in &mut self.params {
            let slot = p.slot as usize;
            let a = auto.get(slot).copied().unwrap_or(f32::NAN);
            let target = if a.is_nan() { bank.get(slot) } else { a };
            if target == p.last {
                continue;
            }
            let r = p.reg as usize * BLOCK;
            let reg = &mut self.regs[r..r + BLOCK];
            let near = (target - p.last).abs() <= 1e-4 * target.abs().max(p.last.abs());
            if p.stepped || p.last.is_nan() || near {
                reg.fill(target);
                p.last = target;
                continue;
            }
            let end = p.last + (target - p.last) * glide;
            let inc = (end - p.last) / n as f32;
            for (i, x) in reg.iter_mut().enumerate() {
                *x = p.last + inc * (i + 1).min(n) as f32;
            }
            p.last = end;
        }
    }

    /// Reset delays and kernels (parameters keep their values).
    pub(crate) fn reset(&mut self) {
        self.state.fill(0.0);
        for k in self.kernels.iter_mut().flat_map(|k| k.lanes.iter_mut()).flatten() {
            k.reset();
        }
        for p in &mut self.params {
            p.last = f32::NAN;
        }
    }

    /// Check the invariants [`Regs`] relies on. Host thread, once.
    pub(crate) fn validate(&self) -> Result<(), String> {
        let nregs = self.regs.len() / BLOCK;
        let v = self.voices;
        let span = |poly: bool| if poly { v } else { 1 };
        let src = |o: Operand| -> Result<Range<usize>, String> {
            let r = o.base as usize..o.base as usize + if o.stride == 0 { 1 } else { v };
            if r.end > nregs || o.stride > 1 { Err("operand out of range".into()) } else { Ok(r) }
        };
        let dst = |base: u32, n: usize| -> Result<Range<usize>, String> {
            let r = base as usize..base as usize + n;
            if r.end > nregs { Err("destination out of range".into()) } else { Ok(r) }
        };
        let apart = |d: &Range<usize>, s: &Range<usize>| {
            if d.start < s.end && s.start < d.end { Err("step overwrites its input".to_string()) } else { Ok(()) }
        };
        for step in &self.steps {
            match step {
                Step::Op { poly, dst: d, a, b, c, .. } => {
                    let d = dst(*d, span(*poly))?;
                    for o in [a, b, c] {
                        apart(&d, &src(*o)?)?;
                    }
                }
                Step::Sum { dst: d, src: s } => apart(&dst(*d, 1)?, &src(*s)?)?,
                Step::Delay { poly, dst: d, src: s, state } => {
                    apart(&dst(*d, span(*poly))?, &src(*s)?)?;
                    if *state as usize + span(*poly) > self.state.len() {
                        return Err("delay state out of range".into());
                    }
                }
                Step::Kernel(k) => {
                    let d = dst(k.outs, k.nouts as usize * k.lanes as usize)?;
                    if k.ins.len() > MAX_INPUTS || k.nouts as usize > MAX_OUTPUTS {
                        return Err("too many kernel ports".into());
                    }
                    if k.lanes as usize != span(k.poly) {
                        return Err("kernel lane mismatch".into());
                    }
                    for o in &k.ins {
                        apart(&d, &src(*o)?)?;
                    }
                }
                Step::Loop(l) => {
                    for (_, o) in l.loads.iter().chain(&l.stores).chain(&l.views) {
                        src(*o)?;
                    }
                    if l.slots as usize * MAX_VOICES > self.scratch.len() {
                        return Err("loop scratch too small".into());
                    }
                }
            }
        }
        Ok(())
    }

    /// What each step computes: path and kind of the node.
    pub fn labels(&self) -> &[String] {
        &self.labels
    }

    /// Run `n` frames (`1..=BLOCK`).
    pub(crate) fn run(&mut self, n: usize) {
        debug_assert!((1..=BLOCK).contains(&n));
        self.lanes.peak = [0.0; MAX_VOICES];
        let count = self.steps.len();
        let Some(mut costs) = self.costs.take() else {
            return self.run_steps(0..count, n);
        };
        costs.steps.resize(count, 0);
        costs.runs += 1;
        costs.voices += self.lanes.count as u64;
        for i in 0..count {
            let before = (costs.clock)();
            self.run_steps(i..i + 1, n);
            costs.steps[i] += (costs.clock)() - before;
        }
        self.costs = Some(costs);
    }

    fn run_steps(&mut self, which: Range<usize>, n: usize) {
        let Program { regs, state, scratch, steps, kernels, lanes, probing, .. } = self;
        let r = Regs(regs.as_mut_ptr());
        for step in &steps[which] {
            // SAFETY: `validate` proved that every operand is in range and
            // that destinations don't overlap sources.
            unsafe {
                match step {
                    Step::Op { op, poly, dst, a, b, c } => {
                        if *poly {
                            for &l in &lanes.list[..lanes.count] {
                                let l = l as usize;
                                let d = r.write((*dst as usize + l) * BLOCK, n);
                                block_op(*op, d, r.read(at(*a, l), n), r.read(at(*b, l), n), r.read(at(*c, l), n));
                            }
                        } else {
                            let d = r.write(*dst as usize * BLOCK, n);
                            block_op(*op, d, r.read(at(*a, 0), n), r.read(at(*b, 0), n), r.read(at(*c, 0), n));
                        }
                    }
                    Step::Sum { dst, src } => {
                        sum_lanes(r.write(*dst as usize * BLOCK, n), &r, *src, lanes);
                    }
                    Step::Delay { state: st, poly, dst, src } => {
                        let mut one = |l: usize| {
                            let s = &mut state[*st as usize + l];
                            let d = r.write((*dst as usize + l) * BLOCK, n);
                            let x = r.read(at(*src, l), n);
                            d[0] = *s;
                            d[1..].copy_from_slice(&x[..n - 1]);
                            *s = math::clean(x[n - 1]);
                        };
                        if *poly {
                            lanes.list[..lanes.count].iter().for_each(|&l| one(l as usize));
                        } else {
                            one(0);
                        }
                    }
                    Step::Kernel(k) => {
                        let node = &mut kernels[k.node as usize];
                        if k.poly {
                            for &l in &lanes.list[..lanes.count] {
                                call_kernel(&r, k, node, l as usize, n);
                            }
                        } else {
                            call_kernel(&r, k, node, 0, n);
                        }
                    }
                    Step::Loop(l) => {
                        run_loop(l, &r, state, scratch, kernels, lanes, n, *probing)
                    }
                }
            }
        }
    }
}

#[inline(always)]
fn block_op(op: Op, d: &mut [f32], a: &[f32], b: &[f32], c: &[f32]) {
    let n = d.len();
    let (a, b, c) = (&a[..n], &b[..n], &c[..n]);
    macro_rules! go {
        ($f:expr) => {
            for i in 0..n {
                d[i] = $f(a[i], b[i], c[i]);
            }
        };
    }
    for_op!(op, go)
}

unsafe fn sum_lanes(d: &mut [f32], r: &Regs, src: Operand, lanes: &mut Lanes) {
    let n = d.len();
    d.fill(0.0);
    for &l in &lanes.list[..lanes.count] {
        let l = l as usize;
        let x = unsafe { r.read(at(src, l), n) };
        let mut peak = 0.0f32;
        let (g0, g1) = lanes.fade[l];
        if g0 == 1.0 && g1 == 1.0 {
            for (o, x) in d.iter_mut().zip(x) {
                *o += x;
                peak = peak.max(x.abs());
            }
        } else {
            let inc = (g1 - g0) / n as f32;
            for (i, (o, x)) in d.iter_mut().zip(x).enumerate() {
                *o += x * (g0 + inc * i as f32);
                peak = peak.max(x.abs() * g0);
            }
        }
        lanes.peak[l] = lanes.peak[l].max(peak);
    }
}

unsafe fn call_kernel(r: &Regs, k: &KernelCall, node: &mut KernelNode, lane: usize, n: usize) {
    let out_at = |p: usize| (k.outs as usize + p * k.lanes as usize + lane) * BLOCK;
    let nouts = k.nouts as usize;
    let Some(Some(kernel)) = node.lanes.get_mut(lane) else {
        (0..nouts).for_each(|p| unsafe { r.write(out_at(p), n) }.fill(0.0));
        return;
    };
    let mut ins: [&[f32]; MAX_INPUTS] = [&[]; MAX_INPUTS];
    for (slot, o) in ins.iter_mut().zip(&k.ins) {
        *slot = unsafe { r.read(at(*o, lane), n) };
    }
    let mut outs: [&mut [f32]; MAX_OUTPUTS] = Default::default();
    for (p, slot) in outs.iter_mut().enumerate().take(nouts) {
        *slot = unsafe { r.write(out_at(p), n) };
    }
    kernel.process(&ins[..k.ins.len()], &mut outs[..nouts]);
}

#[allow(clippy::too_many_arguments)]
unsafe fn run_loop(
    l: &LoopBlock,
    r: &Regs,
    state: &mut [f32],
    scratch: &mut [f32],
    kernels: &mut [KernelNode],
    lanes: &mut Lanes,
    n: usize,
    probing: bool,
) {
    unsafe {
        match l.kind {
            LoopKind::Mono => loop_group::<1>(l, r, state, scratch, kernels, &[0], lanes, n, probing),
            LoopKind::Poly => {
                let (count, list) = (lanes.count, lanes.list);
                let mut rest = &list[..count];
                while !rest.is_empty() {
                    let take = rest.len().min(if rest.len() > 4 { 8 } else { 4 });
                    let (group, tail) = rest.split_at(take);
                    if take > 4 {
                        loop_group::<8>(l, r, state, scratch, kernels, group, lanes, n, probing);
                    } else {
                        loop_group::<4>(l, r, state, scratch, kernels, group, lanes, n, probing);
                    }
                    rest = tail;
                }
            }
            LoopKind::Mixed => {
                let (count, list) = (lanes.count, lanes.list);
                loop_group::<MAX_VOICES>(l, r, state, scratch, kernels, &list[..count], lanes, n, probing);
            }
        }
    }
}

/// Run a loop for up to `W` lanes at once. Unused positions repeat the first
/// lane's reads and are never written back.
#[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
unsafe fn loop_group<const W: usize>(
    l: &LoopBlock,
    r: &Regs,
    state: &mut [f32],
    scratch: &mut [f32],
    kernels: &mut [KernelNode],
    group: &[u8],
    lanes: &mut Lanes,
    n: usize,
    probing: bool,
) {
    let views: &[(u32, Operand)] = if probing { &l.views } else { &[] };
    let used = group.len();
    let mut idx = [group.first().map_or(0, |l| *l as usize); W];
    for (i, g) in idx.iter_mut().zip(group) {
        *i = *g as usize;
    }
    let (s, _) = scratch.as_chunks_mut::<W>();
    for &(slot, v) in &l.consts {
        s[slot as usize] = [v; W];
    }
    for d in &l.delays {
        for w in 0..W {
            s[d.out as usize][w] = state[d.state as usize + if d.poly { idx[w] } else { 0 }];
        }
    }
    for f in 0..n {
        for &(slot, o) in &l.loads {
            for w in 0..W {
                s[slot as usize][w] = unsafe { *r.0.add(at(o, idx[w]) + f) };
            }
        }
        for op in &l.ops {
            match op {
                LoopOp::Op { op, dst, a, b, c } => {
                    let (a, b, c) = (s[*a as usize], s[*b as usize], s[*c as usize]);
                    let d = &mut s[*dst as usize];
                    macro_rules! go {
                        ($f:expr) => {
                            for w in 0..W {
                                d[w] = $f(a[w], b[w], c[w]);
                            }
                        };
                    }
                    for_op!(*op, go)
                }
                LoopOp::Sum { dst, src } => {
                    let x = s[*src as usize];
                    let mut sum = 0.0;
                    for w in 0..used {
                        sum += x[w];
                        let p = &mut lanes.peak[idx[w]];
                        *p = p.max(x[w].abs());
                    }
                    s[*dst as usize] = [sum; W];
                }
                LoopOp::Kernel { node, poly, ins, dst, nouts } => {
                    let node = &mut kernels[*node as usize];
                    let times = if *poly { used } else { 1 };
                    for w in 0..times {
                        let lane = if *poly { idx[w] } else { 0 };
                        loop_kernel(s, node, lane, w, ins, *dst as usize, *nouts as usize);
                    }
                    if !*poly {
                        for slot in &mut s[*dst as usize..(*dst + *nouts) as usize] {
                            *slot = [slot[0]; W];
                        }
                    }
                }
            }
        }
        for &(slot, o) in l.stores.iter().chain(views) {
            let count = if o.stride == 0 { 1 } else { used };
            for w in 0..count {
                unsafe { *r.0.add(at(o, idx[w]) + f) = s[slot as usize][w] };
            }
        }
        if l.chained {
            for d in &l.delays {
                s[d.tmp as usize] = s[d.input as usize];
            }
        }
        for d in &l.delays {
            let from = if l.chained { d.tmp } else { d.input };
            let x = s[from as usize];
            let out = &mut s[d.out as usize];
            for w in 0..W {
                // Flush denormals and non-finite values so a blown-up loop
                // can't poison the patch forever.
                let a = x[w].abs();
                out[w] = if a > 1e-20 && a < 1e20 { x[w] } else { 0.0 };
            }
        }
    }
    for d in &l.delays {
        let count = if d.poly { used } else { 1 };
        for w in 0..count {
            state[d.state as usize + if d.poly { idx[w] } else { 0 }] = s[d.out as usize][w];
        }
    }
}

/// Call a kernel for a single frame inside a loop.
fn loop_kernel<const W: usize>(
    s: &mut [[f32; W]],
    node: &mut KernelNode,
    lane: usize,
    w: usize,
    ins: &[u32],
    dst: usize,
    nouts: usize,
) {
    let mut x = [[0.0f32; 1]; MAX_INPUTS];
    for (x, slot) in x.iter_mut().zip(ins) {
        x[0] = s[*slot as usize][w];
    }
    let mut y = [[0.0f32; 1]; MAX_OUTPUTS];
    if let Some(Some(k)) = node.lanes.get_mut(lane) {
        let ir: [&[f32]; MAX_INPUTS] = std::array::from_fn(|i| &x[i][..]);
        let mut or = y.each_mut().map(|v| &mut v[..]);
        k.process(&ir[..ins.len()], &mut or[..nouts]);
    }
    for (p, y) in y.iter().enumerate().take(nouts) {
        s[dst + p][w] = y[0];
    }
}
